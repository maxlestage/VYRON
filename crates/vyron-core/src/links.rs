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
    if let Some(found) = url_at(line, column) {
        return Some(found);
    }
    let chars: Vec<char> = line.chars().collect();
    path_at(&chars, column)
}

/// The web addresses of a text, in bytes, without the punctuation that ends
/// the sentence they are in.
pub fn addresses(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("http") {
        let start = from + found;
        from = start + "http".len();
        let rest = &text[start..];
        let Some(scheme) = ["https://", "http://"]
            .into_iter()
            .find(|s| rest.starts_with(s))
        else {
            continue;
        };
        let mut address = &rest[..rest.find(|c| !url_char(c)).unwrap_or(rest.len())];
        // Punctuation after an address ends the sentence, and a bracket
        // closes what was opened before it.
        while let Some(last) = address.chars().last() {
            let closes = |o: char, c: char| {
                last == c && address.matches(o).count() < address.matches(c).count()
            };
            if !matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '*')
                && !closes('(', ')')
                && !closes('[', ']')
            {
                break;
            }
            address = &address[..address.len() - last.len_utf8()];
        }
        if address.len() > scheme.len() {
            out.push(start..start + address.len());
            from = start + address.len();
        }
    }
    out
}

/// Whether a link leads to a page or to an e-mail, which the browser opens;
/// any other scheme starts a program of the computer: a document must not.
pub fn on_web(link: &str) -> bool {
    link.split_once(':').is_some_and(|(scheme, rest)| {
        let is = |s: &str| scheme.eq_ignore_ascii_case(s);
        is("mailto") || (is("https") || is("http")) && rest.starts_with("//")
    })
}

/// Reads the `%20` and the like of an address or a path.
pub fn decoded(path: &str) -> String {
    let bytes = path.as_bytes();
    let digit = |i: usize| bytes.get(i).and_then(|b| char::from(*b).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (byte, ..) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| path.to_owned())
}

fn url_at(line: &str, column: usize) -> Option<(Range<usize>, Link)> {
    addresses(line).into_iter().find_map(|r| {
        let start = line[..r.start].chars().count();
        let end = start + line[r.clone()].chars().count();
        (start..end)
            .contains(&column)
            .then(|| (start..end, Link::Url(line[r].to_owned())))
    })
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
    fn only_a_page_and_an_email_leave_vyron() {
        for good in [
            "https://example.com",
            "HTTP://a.b",
            "mailto:nora@example.com",
        ] {
            assert!(on_web(good), "{good}");
        }
        for bad in [
            "file:///C:/a.exe",
            "vscode://a",
            "javascript:alert(1)",
            "https:a",
            "//a/b",
            "a.md",
        ] {
            assert!(!on_web(bad), "{bad}");
        }
        assert_eq!(decoded("caf%C3%A9%20a%2"), "café a%2");
        assert_eq!(decoded("100%é"), "100%é");
        assert_eq!(decoded("%FF"), "%FF", "not a text");
        let text = "https://a.b, http:// and (http://c.d/é).";
        let found: Vec<&str> = addresses(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["https://a.b", "http://c.d/é"]);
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
