//! Links written in code: a web address, or the path of a file, with its
//! line and column as compilers and tests write them (`src/main.rs:12:5`).
//! Control+click follows them.

use std::ops::Range;

/// A link found in a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// A web address.
    Url(String),
    /// The path of a file, as written, with a line and a column from 1.
    Path {
        /// The path, as written.
        path: String,
        /// The line, from 1, when one is written after it.
        line: Option<usize>,
        /// The column, from 1, when one is written after it.
        column: Option<usize>,
    },
}

/// Whether a character can be in a web address.
fn url_char(c: char) -> bool {
    !c.is_whitespace()
        && !matches!(
            c,
            '"' | '\'' | '<' | '>' | '`' | '{' | '}' | '|' | '\\' | '^'
        )
}

/// Whether a character can be in a path.
fn path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '/' | '\\' | '.' | '_' | '-' | '~' | '+' | '@')
}

/// The link at a column of a line (in characters), and where it is.
pub fn link_at(line: &str, column: usize) -> Option<(Range<usize>, Link)> {
    let chars: Vec<char> = line.chars().collect();
    if let Some(found) = url_at(&chars, column) {
        return Some(found);
    }
    path_at(&chars, column)
}

fn url_at(chars: &[char], column: usize) -> Option<(Range<usize>, Link)> {
    let text: String = chars.iter().collect();
    for scheme in ["https://", "http://"] {
        let mut from = 0;
        while let Some(found) = text[from..].find(scheme) {
            let byte = from + found;
            from = byte + scheme.len();
            let start = text[..byte].chars().count();
            let mut end = start;
            while end < chars.len() && url_char(chars[end]) {
                end += 1;
            }
            // Punctuation after an address ends the sentence, and a bracket
            // closes what was opened before it.
            while let Some(&last) = chars[start..end].last() {
                let opened = |o: char, c: char| {
                    chars[start..end].iter().filter(|x| **x == o).count()
                        < chars[start..end].iter().filter(|x| **x == c).count()
                };
                let cut = matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '*')
                    || last == ')' && opened('(', ')')
                    || last == ']' && opened('[', ']');
                if !cut {
                    break;
                }
                end -= 1;
            }
            if end - start > scheme.len() && start <= column && column < end {
                let url: String = chars[start..end].iter().collect();
                return Some((start..end, Link::Url(url)));
            }
        }
    }
    None
}

fn path_at(chars: &[char], column: usize) -> Option<(Range<usize>, Link)> {
    if column >= chars.len() || !path_char(chars[column]) && chars[column] != ':' {
        return None;
    }
    let mut start = column.min(chars.len());
    while start > 0 && path_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = start;
    while end < chars.len() && path_char(chars[end]) {
        end += 1;
    }
    let path: String = chars[start..end].iter().collect();
    let path = path.trim_end_matches('.').to_owned();
    let path_end = start + path.chars().count();
    // A path has a folder or an extension, and is not a number.
    let has_dir = path.contains('/') || path.contains('\\');
    let has_ext = path.rsplit_once('.').is_some_and(|(a, e)| {
        !a.is_empty() && !e.is_empty() && e.chars().all(char::is_alphanumeric)
    });
    if !has_dir && !has_ext || path.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    // `:12`, `:12:5`, or `(12,5)` after it.
    let number = |at: usize| -> Option<(usize, usize)> {
        let mut e = at;
        while e < chars.len() && chars[e].is_ascii_digit() {
            e += 1;
        }
        let n: String = chars[at..e].iter().collect();
        n.parse().ok().map(|n| (n, e))
    };
    let mut end = path_end;
    let (mut line, mut col) = (None, None);
    if chars.get(end) == Some(&':') {
        if let Some((l, e)) = number(end + 1) {
            line = Some(l);
            end = e;
            if chars.get(end) == Some(&':')
                && let Some((c, e)) = number(end + 1)
            {
                col = Some(c);
                end = e;
            }
        }
    } else if chars.get(end) == Some(&'(')
        && let Some((l, e)) = number(end + 1)
    {
        line = Some(l);
        let mut e = e;
        if chars.get(e) == Some(&',')
            && let Some((c, e2)) = number(e + 1)
        {
            col = Some(c);
            e = e2;
        }
        if chars.get(e) == Some(&')') {
            end = e + 1;
        }
    }
    if column >= end {
        return None;
    }
    Some((
        start..end,
        Link::Path {
            path,
            line,
            column: col,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: &str, needle: &str) -> Option<(String, Link)> {
        let column = line[..line.find(needle).unwrap()].chars().count();
        link_at(line, column).map(|(r, l)| (line.chars().skip(r.start).take(r.len()).collect(), l))
    }

    #[test]
    fn web_addresses() {
        let line = "// See https://example.com/docs/(a)_b?x=1#top. And (http://example.org/x).";
        assert_eq!(
            at(line, "example.com"),
            Some((
                "https://example.com/docs/(a)_b?x=1#top".to_owned(),
                Link::Url("https://example.com/docs/(a)_b?x=1#top".to_owned())
            ))
        );
        assert_eq!(
            at(line, "example.org").map(|x| x.0),
            Some("http://example.org/x".to_owned())
        );
        assert_eq!(at(line, "See"), None);
        assert_eq!(
            at("let u = \"https://é.fr/ça\";", "https").map(|x| x.0),
            Some("https://é.fr/ça".to_owned())
        );
    }

    #[test]
    fn paths_with_their_line() {
        let line = "error: at src/main.rs:12:5, then lib.rs(40,2) and ./docs/guide.md";
        assert_eq!(
            at(line, "main"),
            Some((
                "src/main.rs:12:5".to_owned(),
                Link::Path {
                    path: "src/main.rs".to_owned(),
                    line: Some(12),
                    column: Some(5)
                }
            ))
        );
        assert_eq!(
            at(line, "lib.rs").map(|x| x.1),
            Some(Link::Path {
                path: "lib.rs".to_owned(),
                line: Some(40),
                column: Some(2)
            })
        );
        assert_eq!(
            at(line, "./docs").map(|x| x.1),
            Some(Link::Path {
                path: "./docs/guide.md".to_owned(),
                line: None,
                column: None
            })
        );
        // Words, numbers and calls are not paths.
        assert_eq!(at(line, "error"), None);
        assert_eq!(at("let x = 1.5;", "1.5"), None);
        assert_eq!(
            at("total.len()", "total").map(|x| x.0),
            Some("total.len".to_owned())
        );
        assert_eq!(at("a b", "b"), None);
    }
}
