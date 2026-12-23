//! CSV read as rows of cells: what the tables of Data Viewer and the data
//! sets and training runs of Model Studio are read with.

/// The most rows kept.
pub const MOST_ROWS: usize = 1_000_000;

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
    let rows = parse_csv_lines(text, sep);
    rows.into_iter().map(|(_, row)| row).collect()
}

/// The same, each row with the line it starts on, from 1: a cell may hold
/// several lines, and blank lines are not rows.
pub fn parse_csv_lines(text: &str, sep: char) -> Vec<(usize, Vec<String>)> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut any = false;
    let (mut line, mut start) = (1, 1);
    while let Some(c) = chars.next() {
        any = true;
        if c == '\n' {
            line += 1;
        }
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
                    rows.push((start, std::mem::take(&mut row)));
                } else {
                    row.clear();
                }
                start = line;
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
            rows.push((start, row));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_separator_is_the_one_the_lines_agree_on() {
        assert_eq!(separator("a,b,c\n1,2,3\n"), ',');
        assert_eq!(separator("nom;ville\nNora Petit;Lyon\n"), ';');
        assert_eq!(separator("a\tb\n1\t2\n"), '\t');
        assert_eq!(separator("a|b|c\n1|2|3\n"), '|');
        // A comma in a quoted cell does not count for a column.
        assert_eq!(separator("\"Petit, Nora\";12\n\"Martin, Alex\";9\n"), ';');
        // The lines do not agree: the one the first line holds most.
        assert_eq!(separator("a;b;c,d\n1\n"), ';');
    }

    #[test]
    fn cells_are_read_with_their_quotes_and_line_breaks() {
        let rows = parse_csv(
            "\u{feff}nom,mot\r\n\"Petit, Nora\",\"dit \"\"oui\"\"\"\n\n\"deux\nlignes\",fin",
            ',',
        );
        assert_eq!(
            rows,
            [
                vec!["nom".to_owned(), "mot".to_owned()],
                vec!["Petit, Nora".to_owned(), "dit \"oui\"".to_owned()],
                vec!["deux\nlignes".to_owned(), "fin".to_owned()],
            ]
        );
        assert!(parse_csv("", ',').is_empty());
    }

    #[test]
    fn a_row_is_at_the_line_where_it_starts() {
        let text = "a,b\r\n\"1\r\n2\",x\r\n\r\n3,\"4\n\"\n5,6";
        let rows = parse_csv_lines(text, ',');
        let lines: Vec<usize> = rows.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [1, 2, 5, 7]);
    }
}
