//! Lines read as rows of a table — CSV, TSV, or columns lined up with
//! spaces — and lines numbered.

/// What separates the fields of the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Separator {
    /// A character: tab, semicolon, comma or bar.
    Char(char),
    /// Runs of spaces.
    Spaces,
}

/// The separator the rows share: a tab, a semicolon, a comma or a bar in
/// every row that is not blank, else spaces.
pub fn separator(rows: &[String]) -> Separator {
    let filled: Vec<&String> = rows.iter().filter(|r| !r.trim().is_empty()).collect();
    ['\t', ';', ',', '|']
        .into_iter()
        .find(|c| !filled.is_empty() && filled.iter().all(|r| r.contains(*c)))
        .map_or(Separator::Spaces, Separator::Char)
}

/// The fields of a row, as ranges of characters; a separator between
/// double quotes is part of the field.
pub fn fields(row: &str, sep: Separator) -> Vec<std::ops::Range<usize>> {
    let chars: Vec<char> = row.chars().collect();
    let mut out = Vec::new();
    match sep {
        Separator::Char(c) => {
            let mut start = 0;
            let mut quoted = false;
            for (i, ch) in chars.iter().enumerate() {
                if *ch == '"' {
                    quoted = !quoted;
                } else if *ch == c && !quoted {
                    out.push(start..i);
                    start = i + 1;
                }
            }
            out.push(start..chars.len());
        }
        Separator::Spaces => {
            let mut i = 0;
            while i < chars.len() {
                if chars[i].is_whitespace() {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                out.push(start..i);
            }
        }
    }
    out
}

/// The number of the field at `column` of a row: the last field that starts
/// at or before it.
pub fn field_at(row: &str, sep: Separator, column: usize) -> usize {
    fields(row, sep)
        .iter()
        .rposition(|f| f.start <= column)
        .unwrap_or(0)
}

/// Field `k` of a row, trimmed of spaces and quotes; empty when the row
/// has fewer.
pub fn field(row: &str, sep: Separator, k: usize) -> String {
    fields(row, sep)
        .get(k)
        .map(|f| {
            let s: String = row.chars().skip(f.start).take(f.len()).collect();
            s.trim().trim_matches('"').trim().to_owned()
        })
        .unwrap_or_default()
}

/// The fields of a row, trimmed of the spaces around them (their quotes
/// kept).
fn cells(row: &str, sep: Separator) -> Vec<String> {
    fields(row, sep)
        .iter()
        .map(|f| {
            let s: String = row.chars().skip(f.start).take(f.len()).collect();
            s.trim().to_owned()
        })
        .collect()
}

/// The indentation of the first row that is not blank.
fn indentation(rows: &[String]) -> String {
    rows.iter()
        .find(|r| !r.trim().is_empty())
        .map(|r| r.chars().take_while(|c| *c == ' ' || *c == '\t').collect())
        .unwrap_or_default()
}

/// The rows with their columns lined up: after each separator, spaces up
/// to the widest field of the column (two spaces between the columns of a
/// table lined up with spaces). None when no row has two fields.
pub fn aligned(rows: &[String]) -> Option<Vec<String>> {
    let sep = separator(rows);
    let table: Vec<Vec<String>> = rows.iter().map(|r| cells(r, sep)).collect();
    if table.iter().all(|c| c.len() < 2) {
        return None;
    }
    let mut widths: Vec<usize> = Vec::new();
    for row in &table {
        for (i, cell) in row.iter().enumerate() {
            let n = cell.chars().count();
            match widths.get_mut(i) {
                Some(w) => *w = (*w).max(n),
                None => widths.push(n),
            }
        }
    }
    let indent = indentation(rows);
    Some(
        rows.iter()
            .zip(&table)
            .map(|(row, cells)| {
                if row.trim().is_empty() {
                    return row.clone();
                }
                let mut out = indent.clone();
                for (i, cell) in cells.iter().enumerate() {
                    let last = i + 1 == cells.len();
                    let pad = " ".repeat(widths[i] - cell.chars().count());
                    match sep {
                        Separator::Char(c) => {
                            out.push_str(cell);
                            if !last {
                                out.push(c);
                                out.push(' ');
                                out.push_str(&pad);
                            }
                        }
                        Separator::Spaces => {
                            out.push_str(cell);
                            if !last {
                                out.push_str(&pad);
                                out.push_str("  ");
                            }
                        }
                    }
                }
                out
            })
            .collect(),
    )
}

/// The rows with the spaces around their fields taken away: the
/// separator alone between them (one space for a table lined up with
/// spaces). None when no row has two fields.
pub fn shrunk(rows: &[String]) -> Option<Vec<String>> {
    let sep = separator(rows);
    let table: Vec<Vec<String>> = rows.iter().map(|r| cells(r, sep)).collect();
    if table.iter().all(|c| c.len() < 2) {
        return None;
    }
    let indent = indentation(rows);
    let glue = match sep {
        Separator::Char(c) => c.to_string(),
        Separator::Spaces => " ".to_owned(),
    };
    Some(
        rows.iter()
            .zip(&table)
            .map(|(row, cells)| {
                if row.trim().is_empty() {
                    row.clone()
                } else {
                    format!("{indent}{}", cells.join(&glue))
                }
            })
            .collect(),
    )
}

/// The number that starts a line after its indentation, `12.` or `12)`:
/// where it starts, the number, and the mark after it.
fn number_of(line: &str) -> Option<(usize, u64, char, usize)> {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let mark = rest[digits..].chars().next()?;
    if digits == 0 || digits > 9 || !matches!(mark, '.' | ')') {
        return None;
    }
    let after = rest[digits + 1..].chars().next();
    if after.is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let n = rest[..digits].parse().ok()?;
    let spaces = rest[digits + 1..].len() - rest[digits + 1..].trim_start().len();
    Some((indent, n, mark, digits + 1 + spaces))
}

/// The lines numbered `1. `, `2. `… after their indentation; blank lines
/// keep no number. Lines numbered already are numbered again: from the
/// number of the first line, with its mark, when it has one; else from 1.
pub fn numbered(lines: &[String]) -> Vec<String> {
    let first = lines
        .iter()
        .find(|l| !l.trim().is_empty())
        .and_then(|l| number_of(l));
    let (mut n, mark) = first.map_or((1, '.'), |(_, n, mark, _)| (n, mark));
    lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                return line.clone();
            }
            let (indent, body) = match number_of(line) {
                Some((indent, _, _, len)) => (&line[..indent], &line[indent + len..]),
                None => {
                    let indent = line.len() - line.trim_start().len();
                    (&line[..indent], &line[indent..])
                }
            };
            let out = format!("{indent}{n}{mark} {body}");
            n += 1;
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn rows_have_their_separator_and_fields() {
        let csv = rows("nom,ville,âge\n\"Petit, Nora\",Lyon,34");
        let sep = separator(&csv);
        assert_eq!(sep, Separator::Char(','));
        assert_eq!(field(&csv[1], sep, 0), "Petit, Nora");
        assert_eq!(field(&csv[1], sep, 2), "34");
        assert_eq!(field(&csv[1], sep, 7), "");
        assert_eq!(field_at(&csv[1], sep, 15), 1);
        let table = rows("Nora   Lyon   34\nLéa    Paris  9");
        let sep = separator(&table);
        assert_eq!(sep, Separator::Spaces);
        assert_eq!(field_at(&table[0], sep, 9), 1);
        assert_eq!(field(&table[1], sep, 2), "9");
        assert_eq!(separator(&rows("a\tb;c\nd\te")), Separator::Char('\t'));
    }

    #[test]
    fn columns_line_up_and_close_up_again() {
        let csv = rows("client,ville,montant\n\"Petit, Nora\",Lyon,1480.50\nLéa,Paris,9");
        let wide = aligned(&csv).unwrap();
        assert_eq!(
            wide,
            [
                "client,        ville, montant",
                "\"Petit, Nora\", Lyon,  1480.50",
                "Léa,           Paris, 9",
            ]
        );
        // Aligned again: the same; shrunk: as it was.
        assert_eq!(aligned(&wide).unwrap(), wide);
        assert_eq!(shrunk(&wide).unwrap(), csv);
        // A table lined up with spaces, indented, with a blank row.
        let table = rows("  Nora Lyon 34\n\n  Léa Saint-Étienne 9");
        assert_eq!(
            aligned(&table).unwrap(),
            ["  Nora  Lyon           34", "", "  Léa   Saint-Étienne  9"]
        );
        // One field a row: nothing to line up.
        assert_eq!(aligned(&rows("Nora\nLéa")), None);
    }

    #[test]
    fn lines_are_numbered_and_numbered_again() {
        assert_eq!(
            numbered(&rows("Lait\n\n  Pain\nŒufs")),
            ["1. Lait", "", "  2. Pain", "3. Œufs"]
        );
        // Again, from the first number and with its mark.
        assert_eq!(
            numbered(&rows("4) Lait\n9) Pain\nŒufs")),
            ["4) Lait", "5) Pain", "6) Œufs"]
        );
        // A number further down does not count: from 1.
        assert_eq!(numbered(&rows("Lait\n3. Œufs")), ["1. Lait", "2. Œufs"]);
        // A version or a decimal is not a number of a list.
        assert_eq!(numbered(&rows("1.5 kg")), ["1. 1.5 kg"]);
    }
}
