//! Model Studio: a data set made to train a model, checked before hours of
//! training are spent on it — the shape of its examples (conversations,
//! prompt and completion, instructions, plain text, a table with a label),
//! how many tokens it holds, the lines that are broken, empty, repeated,
//! too long or out of order, the personal data left in it, how its labels
//! are balanced, and the examples a validation set shares with it.

use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

/// The shape of the examples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// `{"messages": [{"role": …, "content": …}, …]}` (OpenAI, Hugging
    /// Face, Ollama, Mistral).
    Chat,
    /// `{"prompt": …, "completion": …}`.
    PromptCompletion,
    /// `{"instruction": …, "input": …, "output": …}` (Alpaca).
    Instruction,
    /// `{"text": …}`: text to continue.
    Text,
    /// Rows of a table, with the column of their label if one looks like it.
    Table {
        /// The column of the label.
        label: Option<String>,
    },
    /// Not one of these.
    Unknown,
}

impl Shape {
    /// Its name.
    pub fn name(&self) -> &'static str {
        match self {
            Shape::Chat => "chat (messages)",
            Shape::PromptCompletion => "prompt / completion",
            Shape::Instruction => "instruction / input / output",
            Shape::Text => "text",
            Shape::Table { .. } => "table",
            Shape::Unknown => "?",
        }
    }
}

/// What can be wrong with an example.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fault {
    /// Not JSON.
    Invalid,
    /// JSON, but not of the shape of the others.
    OtherShape,
    /// Nothing to learn: an empty text or answer.
    Empty,
    /// The same as an example before.
    Duplicate,
    /// A role that is not `system`, `user`, `assistant` or `tool`.
    BadRole,
    /// A conversation that does not end with an answer of the assistant.
    NoAnswer,
    /// Two messages of the same role in a row, or a system message that is
    /// not the first.
    Order,
    /// Longer than the context chosen: cut when training.
    TooLong,
    /// A row of a table without a label.
    NoLabel,
}

/// Personal data that should not be learned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Personal {
    /// An e-mail address.
    Email,
    /// A phone number.
    Phone,
    /// A payment card number (its check digit right).
    Card,
    /// An IBAN.
    Iban,
    /// An API key or a token (as Code Radar finds them).
    Secret,
}

/// What was found in a data set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The shape of its examples.
    pub shape: Option<Shape>,
    /// How many examples.
    pub examples: usize,
    /// Tokens, about four characters each: all of them, the most in one
    /// example, the mean.
    pub tokens: usize,
    /// The most tokens in one example.
    pub longest: usize,
    /// The number of examples by size: up to 128, 512, 2048, 8192 tokens,
    /// and more.
    pub sizes: [usize; 5],
    /// The lines (from 1) of each fault.
    pub faults: BTreeMap<Fault, Vec<usize>>,
    /// The lines (from 1) holding each kind of personal data.
    pub personal: BTreeMap<Personal, Vec<usize>>,
    /// The labels and how many examples have each, the most first.
    pub labels: Vec<(String, usize)>,
    /// How many conversations have several turns.
    pub multi_turn: usize,
    /// How many examples have a system message.
    pub with_system: usize,
    /// How many examples have a fault.
    pub faulty: usize,
}

impl Report {
    /// The mean of tokens in an example.
    pub fn mean(&self) -> usize {
        self.tokens.checked_div(self.examples).unwrap_or(0)
    }

    /// Whether its labels are unbalanced: the rarest under a tenth of the
    /// most frequent.
    pub fn unbalanced(&self) -> bool {
        match (self.labels.first(), self.labels.last()) {
            (Some(a), Some(b)) if self.labels.len() > 1 => b.1 * 10 < a.1,
            _ => false,
        }
    }

    /// How many examples have a fault (several may be on one line).
    pub fn faulty(&self) -> usize {
        self.faulty
    }
}

/// Tokens in a text, about: a token is four characters of English, a bit
/// fewer of other languages and of code.
pub fn tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

fn size_class(tokens: usize) -> usize {
    match tokens {
        0..=128 => 0,
        129..=512 => 1,
        513..=2048 => 2,
        2049..=8192 => 3,
        _ => 4,
    }
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    vyron_core::pattern::fixed(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
});
static PHONE: LazyLock<Regex> =
    LazyLock::new(|| vyron_core::pattern::fixed(r"(?:\+|\b0|\(0)\d[\d .()-]{7,18}\d"));
static CARD: LazyLock<Regex> =
    LazyLock::new(|| vyron_core::pattern::fixed(r"\b(?:\d[ -]?){13,19}\b"));
static IBAN: LazyLock<Regex> = LazyLock::new(|| {
    vyron_core::pattern::fixed(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,3})?\b")
});

fn luhn(digits: &str) -> bool {
    let d: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&d.len()) || d.iter().all(|&x| x == d[0]) {
        return false;
    }
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| {
            if i % 2 == 1 {
                let y = x * 2;
                if y > 9 { y - 9 } else { y }
            } else {
                x
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// The kinds of personal data in a text.
pub fn personal(text: &str) -> Vec<Personal> {
    let mut out = Vec::new();
    if EMAIL.is_match(text) {
        out.push(Personal::Email);
    }
    if CARD.find_iter(text).any(|m| luhn(m.as_str())) {
        out.push(Personal::Card);
    }
    let ibans: Vec<std::ops::Range<usize>> = IBAN.find_iter(text).map(|m| m.range()).collect();
    if PHONE.find_iter(text).any(|m| {
        if ibans.iter().any(|r| r.start < m.end() && m.start() < r.end) {
            return false;
        }
        let digits = m.as_str().chars().filter(char::is_ascii_digit).count();
        (9..=15).contains(&digits) && !luhn(m.as_str())
    }) {
        out.push(Personal::Phone);
    }
    if !ibans.is_empty() {
        out.push(Personal::Iban);
    }
    if text
        .lines()
        .any(|l| !vyron_security::secrets::find(l).is_empty())
    {
        out.push(Personal::Secret);
    }
    out
}

/// The text of a value, strings joined.
fn text_of(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        serde_json::Value::Array(a) => a.iter().map(text_of).collect::<Vec<_>>().join("\n"),
        serde_json::Value::Object(o) => {
            // A part of a message: {"type": "text", "text": …}.
            o.get("text")
                .or_else(|| o.get("content"))
                .map(text_of)
                .unwrap_or_default()
        }
        other => other.to_string(),
    }
}

fn shape_of(v: &serde_json::Value) -> Shape {
    let Some(o) = v.as_object() else {
        return Shape::Unknown;
    };
    if o.get("messages")
        .or_else(|| o.get("conversations"))
        .is_some_and(|m| m.is_array())
    {
        Shape::Chat
    } else if o.contains_key("prompt")
        && (o.contains_key("completion") || o.contains_key("response"))
    {
        Shape::PromptCompletion
    } else if o.contains_key("instruction")
        && (o.contains_key("output") || o.contains_key("response"))
    {
        Shape::Instruction
    } else if o.contains_key("text") {
        Shape::Text
    } else if o.contains_key("label") || o.contains_key("labels") {
        Shape::Table {
            label: Some(
                if o.contains_key("label") {
                    "label"
                } else {
                    "labels"
                }
                .to_owned(),
            ),
        }
    } else {
        Shape::Unknown
    }
}

/// The role of a message, in the words of OpenAI (ShareGPT says `from`,
/// `human`, `gpt`).
fn role(m: &serde_json::Value) -> String {
    let r = m
        .get("role")
        .or_else(|| m.get("from"))
        .and_then(|r| r.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match r.as_str() {
        "human" => "user".to_owned(),
        "gpt" | "model" | "bot" => "assistant".to_owned(),
        _ => r,
    }
}

/// Checks one example: its text, and its faults.
fn example(v: &serde_json::Value, shape: &Shape, report: &mut Report) -> (String, Vec<Fault>) {
    let mut faults = Vec::new();
    let text;
    match shape {
        Shape::Chat => {
            let list = v
                .get("messages")
                .or_else(|| v.get("conversations"))
                .and_then(|m| m.as_array())
                .cloned()
                .unwrap_or_default();
            let roles: Vec<String> = list.iter().map(role).collect();
            if roles.iter().any(|r| {
                !matches!(
                    r.as_str(),
                    "system" | "user" | "assistant" | "tool" | "developer"
                )
            }) {
                faults.push(Fault::BadRole);
            }
            if roles.last().map(String::as_str) != Some("assistant") {
                faults.push(Fault::NoAnswer);
            }
            let order = roles.iter().enumerate().any(|(i, r)| {
                (r == "system" && i > 0)
                    || (i > 0 && r != "tool" && roles[i - 1] == *r && r != "system")
            });
            if order {
                faults.push(Fault::Order);
            }
            if roles.first().map(String::as_str) == Some("system") {
                report.with_system += 1;
            }
            if roles.iter().filter(|r| *r == "assistant").count() > 1 {
                report.multi_turn += 1;
            }
            let answers_empty = list.iter().filter(|m| role(m) == "assistant").any(|m| {
                text_of(
                    m.get("content")
                        .or_else(|| m.get("value"))
                        .unwrap_or(&serde_json::Value::Null),
                )
                .trim()
                .is_empty()
            });
            if list.is_empty() || answers_empty {
                faults.push(Fault::Empty);
            }
            text = list
                .iter()
                .map(|m| {
                    text_of(
                        m.get("content")
                            .or_else(|| m.get("value"))
                            .unwrap_or(&serde_json::Value::Null),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
        Shape::PromptCompletion => {
            let answer = text_of(
                v.get("completion")
                    .or_else(|| v.get("response"))
                    .unwrap_or(&serde_json::Value::Null),
            );
            if answer.trim().is_empty() {
                faults.push(Fault::Empty);
            }
            text = format!("{}\n{answer}", text_of(&v["prompt"]));
        }
        Shape::Instruction => {
            let answer = text_of(
                v.get("output")
                    .or_else(|| v.get("response"))
                    .unwrap_or(&serde_json::Value::Null),
            );
            if answer.trim().is_empty() {
                faults.push(Fault::Empty);
            }
            text = format!(
                "{}\n{}\n{answer}",
                text_of(&v["instruction"]),
                text_of(&v["input"])
            );
        }
        Shape::Text => {
            text = text_of(&v["text"]);
            if text.trim().is_empty() {
                faults.push(Fault::Empty);
            }
        }
        Shape::Table { label } => {
            let l = label
                .as_deref()
                .and_then(|l| v.get(l))
                .map(text_of)
                .unwrap_or_default();
            if l.trim().is_empty() {
                faults.push(Fault::NoLabel);
            } else {
                *report_label(report, &l) += 1;
            }
            text = v
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(k, _)| Some(k.as_str()) != label.as_deref())
                        .map(|(_, v)| text_of(v))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
        }
        Shape::Unknown => text = v.to_string(),
    }
    (text, faults)
}

fn report_label<'a>(report: &'a mut Report, label: &str) -> &'a mut usize {
    if let Some(i) = report.labels.iter().position(|(l, _)| l == label) {
        &mut report.labels[i].1
    } else {
        report.labels.push((label.to_owned(), 0));
        let n = report.labels.len() - 1;
        &mut report.labels[n].1
    }
}

/// Adds an example to the report.
fn count(
    report: &mut Report,
    line: usize,
    text: &str,
    faults: Vec<Fault>,
    seen: &mut HashSet<u64>,
    context: usize,
) {
    let mut faults = faults;
    let n = tokens(text);
    report.examples += 1;
    report.tokens += n;
    report.longest = report.longest.max(n);
    report.sizes[size_class(n)] += 1;
    if context > 0 && n > context {
        faults.push(Fault::TooLong);
    }
    if !seen.insert(fingerprint(text)) && !text.trim().is_empty() {
        faults.push(Fault::Duplicate);
    }
    report.faulty += usize::from(!faults.is_empty());
    for f in faults {
        report.faults.entry(f).or_default().push(line);
    }
    for p in personal(text) {
        report.personal.entry(p).or_default().push(line);
    }
}

/// The same text, whatever its case and spaces.
fn fingerprint(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for w in text.split_whitespace() {
        w.to_lowercase().hash(&mut h);
    }
    h.finish()
}

/// The examples of a JSON array, each with the line it starts on; `None`
/// when the array cannot be read to its end.
fn array_items(text: &str) -> Option<Vec<(usize, serde_json::Value)>> {
    // What is read next, and its line.
    let (mut rest, mut line) = (text, 1);
    let skip_blank = |rest: &mut &str, line: &mut usize| {
        let next = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        *line += rest[..rest.len() - next.len()].matches('\n').count();
        *rest = next;
    };
    let mut items = Vec::new();
    skip_blank(&mut rest, &mut line);
    rest = rest.strip_prefix('[')?;
    skip_blank(&mut rest, &mut line);
    if !rest.starts_with(']') {
        loop {
            let mut values = serde_json::Deserializer::from_str(rest).into_iter();
            let value = values.next()?.ok()?;
            let (read, after) = rest.split_at(values.byte_offset());
            items.push((line, value));
            line += read.matches('\n').count();
            rest = after;
            skip_blank(&mut rest, &mut line);
            let Some(next) = rest.strip_prefix(',') else {
                break;
            };
            rest = next;
            skip_blank(&mut rest, &mut line);
        }
    }
    rest = rest.strip_prefix(']')?;
    skip_blank(&mut rest, &mut line);
    rest.is_empty().then_some(items)
}

/// The examples of a JSON array or of JSON Lines, each with the line it
/// starts on, or why it cannot be read.
fn json_items(text: &str) -> Vec<(usize, Result<serde_json::Value, String>)> {
    if text.trim_start().starts_with('[') {
        if let Some(items) = array_items(text) {
            return items.into_iter().map(|(i, v)| (i, Ok(v))).collect();
        }
        // Where it breaks.
        return match serde_json::from_str::<serde_json::Value>(text) {
            Ok(_) => Vec::new(),
            Err(e) => vec![(e.line(), Err(e.to_string()))],
        };
    }
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| (i + 1, serde_json::from_str(l).map_err(|e| e.to_string())))
        .collect()
}

/// Checks a data set: JSON Lines, a JSON array, or CSV / TSV. `context`:
/// the most tokens an example may hold (0: no limit).
pub fn analyse(text: &str, path: &Path, context: usize) -> Report {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut report = Report::default();
    let mut seen = HashSet::new();
    if matches!(ext.as_str(), "csv" | "tsv") {
        let rows = vyron_core::csv::parse_csv_lines(text, vyron_core::csv::separator(text));
        let Some(((_, head), rows)) = rows.split_first() else {
            return report;
        };
        let label = head.iter().position(|h| {
            matches!(
                h.trim().to_ascii_lowercase().as_str(),
                "label" | "labels" | "target" | "class" | "category" | "y" | "sentiment"
            )
        });
        report.shape = Some(Shape::Table {
            label: label.map(|i| head[i].trim().to_owned()),
        });
        for (line, row) in rows {
            let mut faults = Vec::new();
            if let Some(i) = label {
                let l = row.get(i).map(|s| s.trim()).unwrap_or("");
                if l.is_empty() {
                    faults.push(Fault::NoLabel);
                } else {
                    *report_label(&mut report, l) += 1;
                }
            }
            let cells: Vec<&str> = row
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != label)
                .map(|(_, c)| c.as_str())
                .collect();
            let joined = cells.join(" ");
            if joined.trim().is_empty() {
                faults.push(Fault::Empty);
            }
            count(&mut report, *line, &joined, faults, &mut seen, context);
        }
    } else {
        // JSON Lines, or one array.
        let items = json_items(text);
        // The shape most examples have.
        let mut shapes: HashMap<String, (Shape, usize)> = HashMap::new();
        for (_, v) in &items {
            if let Ok(v) = v {
                let s = shape_of(v);
                shapes.entry(format!("{s:?}")).or_insert((s, 0)).1 += 1;
            }
        }
        let shape = shapes
            .into_values()
            .max_by_key(|(s, n)| (*n, *s != Shape::Unknown))
            .map(|(s, _)| s)
            .unwrap_or(Shape::Unknown);
        report.shape = Some(shape.clone());
        for (line, v) in items {
            match v {
                Err(_) => {
                    report.faulty += 1;
                    report.faults.entry(Fault::Invalid).or_default().push(line);
                }
                Ok(v) => {
                    let (text, faults) = if shape_of(&v) == shape {
                        example(&v, &shape, &mut report)
                    } else {
                        (text_of_all(&v), vec![Fault::OtherShape])
                    };
                    count(&mut report, line, &text, faults, &mut seen, context);
                }
            }
        }
    }
    report
        .labels
        .sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    report
}

/// The examples of `other` (a validation or test set) also in `train`:
/// what the model would be marked on having already seen. Their lines in
/// `other`, from 1.
pub fn overlap(train: &str, train_path: &Path, other: &str, other_path: &Path) -> Vec<usize> {
    let set = |text: &str, path: &Path| -> Vec<(usize, u64)> {
        let csv = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("tsv"));
        if csv {
            vyron_core::csv::parse_csv_lines(text, vyron_core::csv::separator(text))
                .iter()
                .skip(1)
                .map(|(line, r)| (*line, fingerprint(&r.join(" "))))
                .collect()
        } else {
            // What cannot be read is no example.
            json_items(text)
                .into_iter()
                .filter_map(|(line, v)| Some((line, fingerprint(&text_of_all(&v.ok()?)))))
                .collect()
        }
    };
    let seen: HashSet<u64> = set(train, train_path).into_iter().map(|(_, h)| h).collect();
    set(other, other_path)
        .into_iter()
        .filter(|(_, h)| seen.contains(h))
        .map(|(l, _)| l)
        .collect()
}

fn text_of_all(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Object(o) => o.values().map(text_of_all).collect::<Vec<_>>().join(" "),
        serde_json::Value::Array(a) => a.iter().map(text_of_all).collect::<Vec<_>>().join(" "),
        other => text_of(other),
    }
}

/// The validation or test set beside a training set (`train.jsonl` →
/// `valid.jsonl`, `val.jsonl`, `test.jsonl`, `eval.jsonl`…).
pub fn sibling(path: &Path) -> Option<std::path::PathBuf> {
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    let at = lower.find("train")?;
    for other in ["valid", "validation", "val", "test", "eval", "dev"] {
        let candidate = format!("{}{other}{}", &name[..at], &name[at + 5..]);
        let p = path.with_file_name(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Whether a file may be a data set.
pub fn is_dataset(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "jsonl" | "ndjson" | "json" | "csv" | "tsv"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_a_set_of_conversations() {
        let text = [
            r#"{"messages":[{"role":"system","content":"Be brief."},{"role":"user","content":"Hi"},{"role":"assistant","content":"Hello!"}]}"#,
            r#"{"messages":[{"role":"user","content":"Hi"},{"role":"assistant","content":"Hello!"}]}"#,
            r#"{"messages":[{"role":"user","content":"Mail nora@example.com"}]}"#,
            r#"{"messages":[{"role":"user","content":"a"},{"role":"user","content":"b"},{"role":"assistant","content":""}]}"#,
            r#"{"messages":[{"role":"customer","content":"x"},{"role":"assistant","content":"y"}]}"#,
            "{broken",
            "",
            r#"{"prompt":"p","completion":"c"}"#,
        ]
        .join("\n");
        let r = analyse(&text, Path::new("train.jsonl"), 0);
        assert_eq!(r.shape, Some(Shape::Chat));
        assert_eq!(r.examples, 6);
        assert_eq!(r.faults[&Fault::Invalid], [6]);
        assert_eq!(r.faults[&Fault::NoAnswer], [3]);
        assert_eq!(r.faults[&Fault::Order], [4]);
        assert_eq!(r.faults[&Fault::Empty], [4]);
        assert_eq!(r.faults[&Fault::BadRole], [5]);
        assert_eq!(r.faults[&Fault::OtherShape], [8]);
        // The second has no system message: a different text.
        assert!(!r.faults.contains_key(&Fault::Duplicate));
        assert_eq!(r.personal[&Personal::Email], [3]);
        assert_eq!(r.with_system, 1);
        assert!(r.faulty() >= 5);
        let long = analyse(&text, Path::new("train.jsonl"), 2);
        assert!(long.faults[&Fault::TooLong].contains(&1));
    }

    #[test]
    fn checks_a_table_with_labels() {
        let mut text = String::from("text,label\n");
        for i in 0..30 {
            text.push_str(&format!("good movie {i},pos\n"));
        }
        text.push_str("bad movie,neg\nbad movie,neg\nno label here,\n");
        let r = analyse(&text, Path::new("reviews.csv"), 0);
        assert_eq!(
            r.shape,
            Some(Shape::Table {
                label: Some("label".into())
            })
        );
        assert_eq!(r.labels, [("pos".to_owned(), 30), ("neg".to_owned(), 2)]);
        assert!(r.unbalanced());
        assert_eq!(r.faults[&Fault::Duplicate], [33]);
        assert_eq!(r.faults[&Fault::NoLabel], [34]);
    }

    #[test]
    fn finds_personal_data_and_shared_examples() {
        assert_eq!(personal("card 4111 1111 1111 1111 ok"), [Personal::Card]);
        assert_eq!(personal("call +33 6 12 34 56 78"), [Personal::Phone]);
        assert_eq!(
            personal("FR76 3000 6000 0112 3456 7890 189"),
            [Personal::Iban]
        );
        assert!(personal("version 1.2.3 of 2024-05-01").is_empty());
        let train = "{\"text\":\"a b\"}\n{\"text\":\"c\"}\n";
        let valid = "{\"text\":\"A  b\"}\n{\"text\":\"d\"}\n";
        assert_eq!(
            overlap(train, Path::new("t.jsonl"), valid, Path::new("v.jsonl")),
            [1]
        );
        assert_eq!(tokens("abcdefgh"), 2);
    }

    #[test]
    fn finds_the_validation_set_beside() {
        let dir = std::env::temp_dir().join(format!("vyron-mldata-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("train.jsonl"), "").unwrap();
        std::fs::write(dir.join("valid.jsonl"), "").unwrap();
        assert_eq!(
            sibling(&dir.join("train.jsonl")),
            Some(dir.join("valid.jsonl"))
        );
        assert_eq!(sibling(&dir.join("valid.jsonl")), None);
    }

    #[test]
    fn the_examples_of_two_json_arrays_are_compared_not_their_lines() {
        let (t, v) = (Path::new("train.json"), Path::new("valid.json"));
        let train = "[\n  {\n    \"text\": \"one\"\n  },\n  {\n    \"text\": \"two\"\n  }\n]\n";
        let valid = "[\n  {\n    \"text\": \"three\"\n  }\n]\n";
        assert_eq!(overlap(train, t, valid, v), Vec::<usize>::new());
        // The same example, written on one line in the other file.
        let valid = "[\n  {\"text\": \"three\"},\n  {\"text\": \"Two\"}\n]\n";
        assert_eq!(overlap(train, t, valid, v), [3]);
    }

    #[test]
    fn faults_are_at_the_line_where_their_example_starts() {
        let json = "\n[\n  {\n    \"text\": \"one\"\n  }, {\"text\": \"\"},\n\n  {\n    \"text\": \"\"\n  }\n]\n";
        let r = analyse(json, Path::new("train.json"), 0);
        assert_eq!(r.faults[&Fault::Empty], [5, 7]);
        // One long line: as many faulty examples, all on it.
        let json = r#"[{"text": "a"}, {"text": ""}, {"text": " "}]"#;
        let r = analyse(json, Path::new("train.json"), 0);
        assert_eq!(r.faults[&Fault::Empty], [1, 1]);
        assert_eq!((r.examples, r.faulty()), (3, 2));
        // An array cut short: the line where it breaks.
        let r = analyse("[\n{\"text\": \"a\"},\n{\"text\":", Path::new("t.json"), 0);
        assert_eq!(r.faults[&Fault::Invalid], [3]);
        // A cell on two lines, then a blank line.
        let csv = "text,label\r\n\"one\r\ntwo\",a\r\n\r\nx,\r\n";
        let r = analyse(csv, Path::new("train.csv"), 0);
        assert_eq!(r.faults[&Fault::NoLabel], [5]);
        let valid = "text,label\n\"new\nrow\",a\nx,\n";
        assert_eq!(
            overlap(csv, Path::new("train.csv"), valid, Path::new("valid.csv")),
            [4]
        );
    }
}
