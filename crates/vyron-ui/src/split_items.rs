//! Split into Lines: a list written on one line — arguments, items of an
//! array, values separated by commas, semicolons, pipes or tabs — put one
//! item per line, the way Join Lines undoes. The separators inside strings
//! and inside nested brackets stay where they are.

use vyron_core::log::Level;

use crate::workbench::Workbench;

/// The separators looked for, the first one winning a tie.
const SEPARATORS: [char; 4] = [',', ';', '|', '\t'];

/// The items of `text` at its own level: the separator found most often
/// outside strings and nested brackets, the items trimmed, and whether the
/// text ends with a separator. None when there is no separator, or a single
/// item.
pub fn items(text: &[char]) -> Option<(char, Vec<String>, bool)> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut found: Vec<(usize, char)> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if let Some(q) = quote {
            if c == '\\' {
                i += 1;
            } else if c == q {
                quote = None;
            }
        } else {
            match c {
                '"' | '`' => quote = Some(c),
                // An apostrophe inside a word (`l'été`) is not a quote.
                '\'' if i == 0 || !text[i - 1].is_alphanumeric() => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                c if depth == 0 && SEPARATORS.contains(&c) => found.push((i, c)),
                _ => {}
            }
        }
        i += 1;
    }
    let sep = SEPARATORS
        .iter()
        .copied()
        .max_by_key(|s| {
            let n = found.iter().filter(|(_, c)| c == s).count();
            // The earlier separator wins a tie.
            (n, std::cmp::Reverse(SEPARATORS.iter().position(|x| x == s)))
        })
        .filter(|s| found.iter().any(|(_, c)| c == s))?;
    let mut out = Vec::new();
    let mut from = 0;
    for &(at, c) in &found {
        if c == sep {
            out.push(text[from..at].iter().collect::<String>().trim().to_owned());
            from = at + 1;
        }
    }
    let rest: String = text[from..].iter().collect::<String>().trim().to_owned();
    let trailing = rest.is_empty();
    if !trailing {
        out.push(rest);
    }
    (out.len() > 1).then_some((sep, out, trailing))
}

/// The items one per line: each line but the first starts with `indent`,
/// and keeps its separator at its end (a tab is not written).
pub fn lines(sep: char, items: &[String], trailing: bool, indent: &str) -> String {
    let sep = if sep == '\t' {
        String::new()
    } else {
        sep.to_string()
    };
    let last = items.len() - 1;
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            if i < last || trailing {
                format!("{item}{sep}")
            } else {
                item.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(&format!("\n{indent}"))
}

/// What to write in place of a piece of `line`: the selection split; or,
/// with a caret, the inside of the innermost brackets around it that hold
/// a list (`f(a, b)` becomes `f(` + one item per line + `)`); or the whole
/// line. `unit` is one level of indentation.
pub fn split(
    line: &[char],
    at: usize,
    selected: Option<(usize, usize)>,
    unit: &str,
) -> Option<(usize, usize, String)> {
    let indent: String = line
        .iter()
        .take_while(|c| **c == ' ' || **c == '\t')
        .collect();
    let width = indent.chars().count();
    if let Some((from, to)) = selected {
        let (sep, found, trailing) = items(&line[from..to])?;
        let deeper = line[..from].iter().any(|c| !c.is_whitespace());
        let indent = if deeper {
            format!("{indent}{unit}")
        } else {
            indent
        };
        return Some((from, to, lines(sep, &found, trailing, &indent)));
    }
    for (open, close) in brackets_around(line, at) {
        if let Some((sep, found, trailing)) = items(&line[open + 1..close]) {
            let inner = format!("{indent}{unit}");
            let text = format!(
                "\n{inner}{}\n{indent}",
                lines(sep, &found, trailing, &inner)
            );
            return Some((open + 1, close, text));
        }
    }
    let end = line.len() - line.iter().rev().take_while(|c| c.is_whitespace()).count();
    let (sep, found, trailing) = items(&line[width..end.max(width)])?;
    Some((width, end, lines(sep, &found, trailing, &indent)))
}

/// The pairs of brackets of `line` that hold column `at`, innermost
/// first; brackets inside strings do not count.
fn brackets_around(line: &[char], at: usize) -> Vec<(usize, usize)> {
    let mut open: Vec<usize> = Vec::new();
    let mut pairs = Vec::new();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < line.len() {
        let c = line[i];
        if let Some(q) = quote {
            if c == '\\' {
                i += 1;
            } else if c == q {
                quote = None;
            }
        } else {
            match c {
                '"' | '`' => quote = Some(c),
                '\'' if i == 0 || !line[i - 1].is_alphanumeric() => quote = Some(c),
                '(' | '[' | '{' => open.push(i),
                ')' | ']' | '}' => {
                    if let Some(o) = open.pop()
                        && o < at
                        && at <= i
                    {
                        pairs.push((o, i));
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    // Closed in order, the innermost pair comes first.
    pairs
}

impl Workbench {
    /// Splits the list at each caret, one item per line.
    pub(crate) fn split_into_lines(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let unit = d.buffer.indent_unit();
        let n = d
            .buffer
            .rewrite_at_carets(&|line, at, selected| split(line, at, selected, &unit));
        if n > 0 {
            d.view.scroll_to_caret = true;
        } else {
            self.say(Level::Info, t.split_nothing.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn run(line: &str, at: usize, selected: Option<(usize, usize)>) -> Option<String> {
        let line = chars(line);
        let (from, to, new) = split(&line, at, selected, "    ")?;
        let mut out: String = line[..from].iter().collect();
        out.push_str(&new);
        out.extend(&line[to..]);
        Some(out)
    }

    #[test]
    fn the_arguments_around_the_caret_go_one_per_line() {
        let line = "    send(nora, \"a, b\", f(x, y));";
        let at = line.find("nora").unwrap();
        assert_eq!(
            run(line, at, None).unwrap(),
            "    send(\n        nora,\n        \"a, b\",\n        f(x, y)\n    );"
        );
        // Inside the nested call, its own arguments.
        let at = line.find("x,").unwrap();
        assert_eq!(
            run(line, at, None).unwrap(),
            "    send(nora, \"a, b\", f(\n        x,\n        y\n    ));"
        );
    }

    #[test]
    fn a_line_of_values_splits_at_its_separator() {
        assert_eq!(run("a;b;c", 0, None).unwrap(), "a;\nb;\nc");
        assert_eq!(run("  x | y | z  ", 3, None).unwrap(), "  x|\n  y|\n  z  ");
        assert_eq!(run("un\tdeux\ttrois", 0, None).unwrap(), "un\ndeux\ntrois");
        // A trailing separator stays; an apostrophe is not a quote.
        assert_eq!(run("l'été, l'hiver,", 0, None).unwrap(), "l'été,\nl'hiver,");
        assert_eq!(run("rien à couper", 0, None), None);
        assert_eq!(run("f(a)", 2, None), None);
    }

    #[test]
    fn a_selection_is_split_alone() {
        let line = "let v = [1, 2, 3];";
        let from = line.find('1').unwrap();
        let to = line.find(']').unwrap();
        assert_eq!(
            run(line, to, Some((from, to))).unwrap(),
            "let v = [1,\n    2,\n    3];"
        );
        // From the indentation, the items keep it.
        assert_eq!(run("  a, b", 6, Some((2, 6))).unwrap(), "  a,\n  b");
    }
}
