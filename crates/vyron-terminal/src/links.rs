//! What can be opened in the text of a terminal: an address, or the place of
//! a file as compilers write it (`src/main.rs:12:5`).

/// Something to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// A web address.
    Url(String),
    /// A file, with a line and a column when they were written (from 1).
    File {
        /// The path as it was written: relative to the folder of the shell,
        /// or absolute.
        path: String,
        /// The line.
        line: Option<usize>,
        /// The column.
        column: Option<usize>,
    },
}

/// Characters around a link that are not part of it.
fn edge(c: char) -> bool {
    matches!(
        c,
        '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '\'' | '"' | '`' | ',' | ';' | '.' | ':'
    )
}

/// What an address leads to: a file of this computer is opened here, never
/// given to the system, which would start a program.
pub fn of_address(address: &str) -> Option<Link> {
    let of = |scheme: &str| {
        let start = address.get(..scheme.len())?;
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| &address[scheme.len()..])
    };
    if of("https://").or_else(|| of("http://")).is_some() {
        return Some(Link::Url(address.to_owned()));
    }
    // `file://nora-pc/home/nora/a.txt`: the name of the computer is left out.
    let rest = of("file://")?;
    let path = decoded(&rest[rest.find('/')?..]);
    let bytes = path.as_bytes();
    let drive = bytes.len() > 2 && bytes[1].is_ascii_alphabetic() && bytes[2] == b':';
    Some(Link::File {
        path: path[usize::from(drive)..].to_owned(),
        line: None,
        column: None,
    })
}

/// Reads the `%20` and the like of an address.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let digit = |i: usize| bytes.get(i).and_then(|b| char::from(*b).to_digit(16));
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if let (b'%', Some(a), Some(b)) = (bytes[i], digit(i + 1), digit(i + 2)) {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// The link under column `at` of a line (columns counted in characters).
pub fn at(line: &str, at: usize) -> Option<Link> {
    let chars: Vec<char> = line.chars().collect();
    if at >= chars.len() || chars[at].is_whitespace() {
        return None;
    }
    let mut start = at;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    let mut end = at + 1;
    while end < chars.len() && !chars[end].is_whitespace() {
        end += 1;
    }
    while start < end && edge(chars[start]) {
        start += 1;
    }
    while end > start && edge(chars[end - 1]) {
        // `a.cs(14,3)` keeps the parenthesis that closes one of its own.
        if chars[end - 1] == ')' {
            let opened = chars[start..end].iter().filter(|c| **c == '(').count();
            let closed = chars[start..end].iter().filter(|c| **c == ')').count();
            if opened >= closed {
                break;
            }
        }
        end -= 1;
    }
    if start >= end || at < start || at >= end {
        return None;
    }
    let word: String = chars[start..end].iter().collect();
    for scheme in ["https://", "http://", "file://"] {
        if let Some(i) = word.find(scheme) {
            // `href="https://a.b">` ends at its quote.
            let address = word[i..]
                .split(['"', '\'', '<', '>', '`', '|', '\\', '^', '{', '}'])
                .next()
                .unwrap_or_default();
            let address = address.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            return of_address(address);
        }
    }
    // `path:line:column`, `path:line`, or `path(line,column)` (MSBuild).
    let (path, line, column) = if let Some(open) = word.rfind('(')
        && word.ends_with(')')
    {
        let inside = &word[open + 1..word.len() - 1];
        let mut parts = inside.split(',');
        let line = parts.next().and_then(|x| x.trim().parse().ok());
        let column = parts.next().and_then(|x| x.trim().parse().ok());
        if line.is_some() {
            (&word[..open], line, column)
        } else {
            (word.as_str(), None, None)
        }
    } else {
        let mut rest = word.as_str();
        let mut numbers = Vec::new();
        while numbers.len() < 2
            && let Some(i) = rest.rfind(':')
            && let Ok(n) = rest[i + 1..].parse::<usize>()
        {
            numbers.push(n);
            rest = &rest[..i];
        }
        numbers.reverse();
        (rest, numbers.first().copied(), numbers.get(1).copied())
    };
    // A file has a dot or a slash: `make` alone is not one.
    let looks_like_file = path.contains('/')
        || path.contains('\\')
        || (path.contains('.') && !path.starts_with('.') && !path.ends_with('.'));
    if path.is_empty() || !looks_like_file {
        return None;
    }
    Some(Link::File {
        path: path.to_owned(),
        line,
        column,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, line: Option<usize>, column: Option<usize>) -> Option<Link> {
        Some(Link::File {
            path: path.into(),
            line,
            column,
        })
    }

    #[test]
    fn compiler_places() {
        let l = "  --> src/main.rs:12:5";
        assert_eq!(at(l, 10), file("src/main.rs", Some(12), Some(5)));
        assert_eq!(at(l, 2), None);
        assert_eq!(
            at("error in lib.rs:7, stop", 10),
            file("lib.rs", Some(7), None)
        );
        assert_eq!(
            at("C:\\x\\a.cs(14,3): error", 4),
            file("C:\\x\\a.cs", Some(14), Some(3))
        );
        assert_eq!(at("see (README.md).", 6), file("README.md", None, None));
        assert_eq!(at("run make now", 5), None);
    }

    #[test]
    fn addresses() {
        assert_eq!(
            at("open <https://vyron.dev/docs>.", 12),
            Some(Link::Url("https://vyron.dev/docs".into()))
        );
        assert_eq!(
            at("<a href=\"https://vyron.dev/a?b=c\">", 20),
            Some(Link::Url("https://vyron.dev/a?b=c".into()))
        );
        // Given to the system, this one would start.
        assert_eq!(
            at("see file:///C:/Nora%20Petit/a.exe", 10),
            file("C:/Nora Petit/a.exe", None, None)
        );
        assert_eq!(
            of_address("file://nora-pc/home/nora/a%C3%A9.txt"),
            file("/home/nora/aé.txt", None, None)
        );
        for other in ["zoom-help://a", "javascript:a", "file://", "mailto:a@b.c"] {
            assert_eq!(of_address(other), None, "{other}");
        }
    }
}
