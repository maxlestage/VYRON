//! The Data Viewer: CSV, TSV, JSON and JSON Lines files read as a table
//! (or, for JSON that is not one, as a tree), with what each column holds:
//! its kind, how filled it is, its range, its most frequent values.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;

/// The most bytes read.
pub const MOST_BYTES: u64 = 64 * 1024 * 1024;
/// The most rows kept.
pub const MOST_ROWS: usize = 1_000_000;

/// What a column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Nothing.
    Empty,
    /// `true`, `false`, `yes`, `no`.
    Bool,
    /// Whole numbers.
    Integer,
    /// Numbers.
    Number,
    /// Dates: `2024-05-01`, maybe with a time.
    Date,
    /// Anything else.
    Text,
}

impl Kind {
    /// Whether it sorts as numbers.
    pub fn numeric(self) -> bool {
        matches!(self, Kind::Integer | Kind::Number)
    }
}

/// A number, as a cell may write it: `1 234,5` and `1,234.5` too.
pub fn number(cell: &str) -> Option<f64> {
    let c = cell.trim();
    if c.is_empty() {
        return None;
    }
    if let Ok(n) = c.parse::<f64>() {
        return n.is_finite().then_some(n);
    }
    // Thousands separators and a decimal comma.
    let no_spaces: String = c
        .chars()
        .filter(|ch| !matches!(ch, ' ' | '\u{a0}' | '\u{202f}' | '_'))
        .collect();
    let commas = no_spaces.matches(',').count();
    let dots = no_spaces.matches('.').count();
    let normal = match (commas, dots) {
        (1, 0) => no_spaces.replace(',', "."),
        (_, 1) if commas > 0 && no_spaces.rfind('.') > no_spaces.rfind(',') => {
            no_spaces.replace(',', "")
        }
        (0, _) => no_spaces,
        _ => return None,
    };
    normal.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Whether a cell is a date: `YYYY-MM-DD`, maybe followed by a time.
fn is_date(cell: &str) -> bool {
    let b = cell.trim().as_bytes();
    b.len() >= 10
        && b[..4].iter().all(u8::is_ascii_digit)
        && matches!(b[4], b'-' | b'/')
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b[4]
        && b[8..10].iter().all(u8::is_ascii_digit)
        && (b.len() == 10 || matches!(b[10], b'T' | b' '))
}

/// Whether a cell is a boolean.
fn is_bool(cell: &str) -> bool {
    matches!(
        cell.trim().to_ascii_lowercase().as_str(),
        "true" | "false" | "yes" | "no"
    )
}

/// What a column of cells holds.
pub fn kind<'a>(cells: impl Iterator<Item = &'a str>) -> Kind {
    let mut kind = Kind::Empty;
    for cell in cells {
        let c = cell.trim();
        if c.is_empty() {
            continue;
        }
        let this = if c.parse::<i64>().is_ok() {
            Kind::Integer
        } else if number(c).is_some() {
            Kind::Number
        } else if is_bool(c) {
            Kind::Bool
        } else if is_date(c) {
            Kind::Date
        } else {
            return Kind::Text;
        };
        kind = match (kind, this) {
            (Kind::Empty, t) => t,
            (a, b) if a == b => a,
            (Kind::Integer, Kind::Number) | (Kind::Number, Kind::Integer) => Kind::Number,
            _ => return Kind::Text,
        };
    }
    kind
}

/// What a column holds, counted.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: Kind,
    /// The cells not empty.
    pub filled: usize,
    /// The different values (at most [`MOST_DISTINCT`], then more).
    pub distinct: usize,
    /// The smallest and largest number, for numbers.
    pub range: Option<(f64, f64)>,
    /// The mean, for numbers.
    pub mean: Option<f64>,
    /// The most frequent values and how many times, at most five.
    pub top: Vec<(String, usize)>,
    /// How many numbers fall in each of 20 slices of the range.
    pub spread: Vec<usize>,
}

/// The most distinct values counted.
pub const MOST_DISTINCT: usize = 100_000;

/// A table: its columns and its rows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    /// The names of its columns.
    pub columns: Vec<String>,
    /// Its rows, as many cells as columns.
    pub rows: Vec<Vec<String>>,
    /// The separator, for CSV.
    pub separator: Option<char>,
    /// The kind of each column.
    pub kinds: Vec<Kind>,
}

impl Table {
    /// Makes a table, its rows made as wide as its columns.
    pub fn new(columns: Vec<String>, mut rows: Vec<Vec<String>>, separator: Option<char>) -> Table {
        let width = rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(columns.len());
        let mut columns = columns;
        for i in columns.len()..width {
            columns.push(format!("#{}", i + 1));
        }
        for row in &mut rows {
            row.resize(width, String::new());
        }
        let kinds = (0..width)
            .map(|c| kind(rows.iter().map(|r| r[c].as_str())))
            .collect();
        Table {
            columns,
            rows,
            separator,
            kinds,
        }
    }

    /// What column `c` holds.
    pub fn column(&self, c: usize) -> Column {
        let kind = self.kinds.get(c).copied().unwrap_or(Kind::Empty);
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut filled = 0;
        let mut numbers = Vec::new();
        for row in &self.rows {
            let cell = row.get(c).map_or("", |s| s.trim());
            if cell.is_empty() {
                continue;
            }
            filled += 1;
            if counts.len() < MOST_DISTINCT || counts.contains_key(cell) {
                *counts.entry(cell).or_default() += 1;
            }
            if kind.numeric()
                && let Some(n) = number(cell)
            {
                numbers.push(n);
            }
        }
        let mut top: Vec<(String, usize)> =
            counts.iter().map(|(k, &v)| (k.to_string(), v)).collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        top.truncate(5);
        let range = numbers
            .iter()
            .copied()
            .fold(None, |r: Option<(f64, f64)>, n| {
                Some(r.map_or((n, n), |(lo, hi)| (lo.min(n), hi.max(n))))
            });
        let mean =
            (!numbers.is_empty()).then(|| numbers.iter().sum::<f64>() / numbers.len() as f64);
        let mut spread = Vec::new();
        if let Some((lo, hi)) = range {
            spread = vec![0; 20];
            for n in &numbers {
                let k = if hi > lo {
                    (((n - lo) / (hi - lo)) * 20.0) as usize
                } else {
                    0
                };
                spread[k.min(19)] += 1;
            }
        }
        Column {
            name: self.columns.get(c).cloned().unwrap_or_default(),
            kind,
            filled,
            distinct: counts.len(),
            range,
            mean,
            top,
            spread,
        }
    }

    /// The rows whose cells hold `text` (any case), as indexes.
    pub fn filter(&self, text: &str) -> Vec<usize> {
        let needle = text.trim().to_lowercase();
        (0..self.rows.len())
            .filter(|&r| {
                needle.is_empty()
                    || self.rows[r]
                        .iter()
                        .any(|c| c.to_lowercase().contains(&needle))
            })
            .collect()
    }

    /// Sorts `rows` by column `c`: as numbers when it holds numbers, the
    /// empty cells last.
    pub fn sort(&self, rows: &mut [usize], c: usize, descending: bool) {
        let numeric = self.kinds.get(c).is_some_and(|k| k.numeric());
        let cell = |r: usize| self.rows[r].get(c).map_or("", |s| s.trim());
        rows.sort_by(|&a, &b| {
            let (x, y) = (cell(a), cell(b));
            let order = match (x.is_empty(), y.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => return Ordering::Greater,
                (false, true) => return Ordering::Less,
                _ if numeric => number(x)
                    .unwrap_or(f64::NAN)
                    .total_cmp(&number(y).unwrap_or(f64::NAN)),
                _ => natural(x, y),
            };
            if descending { order.reverse() } else { order }
        });
    }
}

/// Text compared with its numbers as numbers: `item2` before `item10`.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(d) = x.next_if(char::is_ascii_digit) {
                    n.push(d);
                }
                let mut m = String::new();
                while let Some(d) = y.next_if(char::is_ascii_digit) {
                    m.push(d);
                }
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then(n.cmp(m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                let o = p.to_lowercase().cmp(q.to_lowercase()).then(p.cmp(&q));
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The separator of a CSV text: the one that splits its first lines into
/// the same number of cells, the most.
pub fn separator(text: &str) -> char {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(20)
        .collect();
    let mut best = (',', 0usize);
    for sep in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| split_line(l, sep).len()).collect();
        let Some(&first) = counts.first() else {
            continue;
        };
        if first > 1 && counts.iter().all(|&c| c == first) && first > best.1 {
            best = (sep, first);
        }
    }
    if best.1 > 0 {
        return best.0;
    }
    // No agreement: the one found most in the first line.
    let first = lines.first().copied().unwrap_or("");
    [',', ';', '\t', '|']
        .into_iter()
        .max_by_key(|&s| first.matches(s).count())
        .unwrap_or(',')
}

/// The cells of one line (no quoted line breaks).
fn split_line(line: &str, sep: char) -> Vec<String> {
    parse_csv(line, sep).into_iter().next().unwrap_or_default()
}

/// Reads CSV: cells between `sep`, quoted with `"` (`""` for a quote),
/// line breaks allowed inside quotes.
pub fn parse_csv(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut cell)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                if !(row.len() == 1 && row[0].is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
                any = false;
                if rows.len() >= MOST_ROWS {
                    return rows;
                }
            }
            c => cell.push(c),
        }
    }
    if any {
        row.push(cell);
        if !(row.len() == 1 && row[0].is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// Whether the first row names the columns: its cells are text where the
/// column below holds numbers or dates, or they are all different words.
fn has_header(rows: &[Vec<String>]) -> bool {
    let Some(first) = rows.first() else {
        return false;
    };
    if rows.len() < 2 {
        return true;
    }
    let rest = &rows[1..rows.len().min(200)];
    let mut differs = false;
    for (c, name) in first.iter().enumerate() {
        let below = kind(rest.iter().map(|r| r.get(c).map_or("", String::as_str)));
        let own = kind(std::iter::once(name.as_str()));
        if below != Kind::Text && below != Kind::Empty && own == Kind::Text {
            differs = true;
        }
        if own != Kind::Text && own != Kind::Empty {
            return false;
        }
    }
    differs || {
        let mut names: Vec<&str> = first.iter().map(String::as_str).collect();
        names.sort_unstable();
        names.dedup();
        names.len() == first.len()
    }
}

/// Makes a table of a CSV text.
pub fn csv_table(text: &str, sep: Option<char>) -> Table {
    let sep = sep.unwrap_or_else(|| separator(text));
    let mut rows = parse_csv(text, sep);
    let columns = if has_header(&rows) && !rows.is_empty() {
        rows.remove(0)
    } else {
        Vec::new()
    };
    Table::new(columns, rows, Some(sep))
}

/// A JSON value written in a cell.
fn cell(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Makes a table of JSON, when it is one: an array of objects (their keys
/// are the columns), of arrays, or of values.
pub fn json_table(value: &serde_json::Value) -> Option<Table> {
    let items = value.as_array()?;
    if items.is_empty() {
        return None;
    }
    if items.iter().all(serde_json::Value::is_object) {
        let mut columns: Vec<String> = Vec::new();
        for item in items {
            for key in item.as_object()?.keys() {
                if !columns.contains(key) {
                    columns.push(key.clone());
                }
            }
        }
        let rows = items
            .iter()
            .take(MOST_ROWS)
            .filter_map(serde_json::Value::as_object)
            .map(|map| {
                columns
                    .iter()
                    .map(|k| map.get(k).map(cell).unwrap_or_default())
                    .collect()
            })
            .collect();
        return Some(Table::new(columns, rows, None));
    }
    if items.iter().all(serde_json::Value::is_array) {
        let rows = items
            .iter()
            .take(MOST_ROWS)
            .filter_map(serde_json::Value::as_array)
            .map(|r| r.iter().map(cell).collect())
            .collect();
        return Some(Table::new(Vec::new(), rows, None));
    }
    if items.iter().all(|v| !v.is_object() && !v.is_array()) {
        let rows = items
            .iter()
            .take(MOST_ROWS)
            .map(|v| vec![cell(v)])
            .collect();
        return Some(Table::new(vec!["value".into()], rows, None));
    }
    None
}

/// What a data file holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    /// A table.
    Table(Table),
    /// JSON that is not a table: a tree.
    Tree(serde_json::Value),
}

/// Whether a file is data the viewer reads, by its name.
pub fn is_data(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("csv" | "tsv" | "tab" | "psv" | "json" | "jsonl" | "ndjson" | "geojson")
    )
}

/// Reads data from a text, knowing the name of its file.
pub fn parse(text: &str, path: &Path) -> Result<Data, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "json" | "geojson" => {
            let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
            // GeoJSON: its features, their properties.
            if let Some(features) = value.get("features").and_then(|f| f.as_array()) {
                let props: Vec<serde_json::Value> = features
                    .iter()
                    .filter_map(|f| f.get("properties").cloned())
                    .collect();
                if let Some(t) = json_table(&serde_json::Value::Array(props)) {
                    return Ok(Data::Table(t));
                }
            }
            Ok(json_table(&value).map_or(Data::Tree(value), Data::Table))
        }
        "jsonl" | "ndjson" => {
            let mut items = Vec::new();
            for (i, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let v: serde_json::Value =
                    serde_json::from_str(line).map_err(|e| format!("{}: {e}", i + 1))?;
                items.push(v);
                if items.len() >= MOST_ROWS {
                    break;
                }
            }
            let value = serde_json::Value::Array(items);
            Ok(json_table(&value).map_or(Data::Tree(value), Data::Table))
        }
        "tsv" | "tab" => Ok(Data::Table(csv_table(text, Some('\t')))),
        "psv" => Ok(Data::Table(csv_table(text, Some('|')))),
        _ => Ok(Data::Table(csv_table(text, None))),
    }
}

/// Reads a data file: [`MOST_BYTES`] at most.
pub fn read(path: &Path) -> Result<Data, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MOST_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    parse(&String::from_utf8_lossy(&bytes), path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_as_people_write_them() {
        assert_eq!(number("42"), Some(42.0));
        assert_eq!(number(" -3.5 "), Some(-3.5));
        assert_eq!(number("1 234,5"), Some(1234.5));
        assert_eq!(number("1,234.5"), Some(1234.5));
        assert_eq!(number("2,75"), Some(2.75));
        assert_eq!(number("1,2,3"), None);
        assert_eq!(number("abc"), None);
        assert_eq!(number("inf"), None);
        assert_eq!(kind(["1", "2", ""].into_iter()), Kind::Integer);
        assert_eq!(kind(["1", "2.5"].into_iter()), Kind::Number);
        assert_eq!(
            kind(["2024-05-01", "2024-05-02 10:00"].into_iter()),
            Kind::Date
        );
        assert_eq!(kind(["yes", "No"].into_iter()), Kind::Bool);
        assert_eq!(kind(["1", "x"].into_iter()), Kind::Text);
        assert_eq!(kind(["", " "].into_iter()), Kind::Empty);
    }

    #[test]
    fn reads_csv() {
        let text = "\u{feff}name;city;age\r\n\"Lovelace; Ada\";London;36\n\"Bob \"\"B\"\"\";\"Pa\nris\";\n";
        assert_eq!(separator(text), ';');
        let t = csv_table(text, None);
        assert_eq!(t.columns, ["name", "city", "age"]);
        assert_eq!(t.rows[0], ["Lovelace; Ada", "London", "36"]);
        assert_eq!(t.rows[1], ["Bob \"B\"", "Pa\nris", ""]);
        assert_eq!(t.kinds, [Kind::Text, Kind::Text, Kind::Integer]);
        // No header: numbers on the first line.
        let t = csv_table("1,2\n3,4\n", None);
        assert_eq!(t.columns, ["#1", "#2"]);
        assert_eq!(t.rows.len(), 2);
        // Ragged rows are padded.
        let t = csv_table("a,b\n1\n2,3,4\n", None);
        assert_eq!(t.columns, ["a", "b", "#3"]);
        assert_eq!(t.rows[0], ["1", "", ""]);
        assert_eq!(separator("a\tb\tc\n1\t2\t3\n"), '\t');
    }

    #[test]
    fn counts_what_a_column_holds() {
        let t = csv_table("item,price\nitem10,5\nitem2,15\nitem1,\nitem2,10\n", None);
        let price = t.column(1);
        assert_eq!(price.kind, Kind::Integer);
        assert_eq!((price.filled, price.distinct), (3, 3));
        assert_eq!(price.range, Some((5.0, 15.0)));
        assert_eq!(price.mean, Some(10.0));
        assert_eq!(price.spread.iter().sum::<usize>(), 3);
        let item = t.column(0);
        assert_eq!(item.top[0], ("item2".to_owned(), 2));
        let mut rows: Vec<usize> = (0..t.rows.len()).collect();
        t.sort(&mut rows, 0, false);
        assert_eq!(rows, [2, 1, 3, 0]);
        t.sort(&mut rows, 1, true);
        // Numbers, largest first; the empty cell last.
        assert_eq!(rows, [1, 3, 0, 2]);
        assert_eq!(t.filter("ITEM1"), [0, 2]);
        assert_eq!(natural("a2", "a10"), Ordering::Less);
    }

    #[test]
    fn reads_json_as_a_table_or_a_tree() {
        let t = json_table(&serde_json::json!([
            {"id": 1, "name": "Ada", "tags": ["x"]},
            {"id": 2, "email": null, "name": "Bob"}
        ]))
        .unwrap();
        assert_eq!(t.columns, ["id", "name", "tags", "email"]);
        assert_eq!(t.rows[0], ["1", "Ada", "[\"x\"]", ""]);
        assert_eq!(t.kinds[0], Kind::Integer);
        let p = Path::new("a.json");
        assert!(matches!(parse("{\"a\": {\"b\": 1}}", p), Ok(Data::Tree(_))));
        assert!(parse("{oops", p).is_err());
        let lines = "{\"level\":\"info\",\"n\":1}\n\n{\"level\":\"warn\",\"n\":2}\n";
        let Ok(Data::Table(t)) = parse(lines, Path::new("a.jsonl")) else {
            panic!("a table");
        };
        assert_eq!(t.rows.len(), 2);
        let geo = r#"{"type":"FeatureCollection","features":[{"properties":{"city":"Lyon"}}]}"#;
        let Ok(Data::Table(t)) = parse(geo, Path::new("a.geojson")) else {
            panic!("a table");
        };
        assert_eq!(t.rows[0], ["Lyon"]);
        assert!(is_data(Path::new("x.CSV")) && !is_data(Path::new("x.rs")));
    }
}
