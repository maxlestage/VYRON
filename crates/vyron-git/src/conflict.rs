//! The conflicts a merge, a rebase or a cherry-pick left in a file:
//!
//! ```text
//! <<<<<<< HEAD
//! what this branch has (current)
//! ||||||| base          (only with merge.conflictStyle = diff3 or zdiff3)
//! what both had before
//! =======
//! what comes in (incoming)
//! >>>>>>> feature
//! ```
//!
//! Found line by line, and resolved by keeping one side, both, or the base.

/// A conflict: the lines of its markers, counted from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The line of `<<<<<<<`.
    pub start: usize,
    /// The line of `|||||||`, when the base is written.
    pub base: Option<usize>,
    /// The line of `=======`.
    pub middle: usize,
    /// The line of `>>>>>>>`.
    pub end: usize,
    /// What follows `<<<<<<<`: the branch or commit of the current side.
    pub current: String,
    /// What follows `>>>>>>>`: the branch or commit coming in.
    pub incoming: String,
}

/// What a conflict is resolved with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The current side (HEAD).
    Current,
    /// The side coming in.
    Incoming,
    /// Both, the current side first.
    Both,
    /// What both sides had before, when the file shows it.
    Base,
}

/// The name after a marker of seven characters, if the line is one.
fn marker<'a>(line: &'a str, mark: &str) -> Option<&'a str> {
    let line = line.trim_end_matches(['\n', '\r']);
    let rest = line.strip_prefix(mark)?;
    // Eight `<` is not a marker; a name is after a space.
    if rest.starts_with(&mark[..1]) {
        return None;
    }
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some(rest.trim())
}

/// The conflicts of a text, in order. A marker that does not close is not
/// a conflict.
pub fn find(text: &str) -> Vec<Conflict> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(current) = marker(lines[i], "<<<<<<<") else {
            i += 1;
            continue;
        };
        let start = i;
        let mut base = None;
        let mut middle = None;
        let mut closed = None;
        let mut j = i + 1;
        while j < lines.len() {
            let line = lines[j];
            if marker(line, "<<<<<<<").is_some() {
                break;
            }
            if middle.is_none() {
                if base.is_none() && marker(line, "|||||||").is_some() {
                    base = Some(j);
                } else if line.trim_end_matches(['\n', '\r']) == "=======" {
                    middle = Some(j);
                }
            } else if let Some(name) = marker(line, ">>>>>>>") {
                closed = Some((j, name.to_owned()));
                break;
            }
            j += 1;
        }
        match (middle, closed) {
            (Some(middle), Some((end, incoming))) => {
                found.push(Conflict {
                    start,
                    base,
                    middle,
                    end,
                    current: current.to_owned(),
                    incoming,
                });
                i = end + 1;
            }
            _ => i = j.max(i + 1),
        }
    }
    found
}

/// The lines a conflict is replaced with, each with its end of line.
pub fn resolution(text: &str, c: &Conflict, keep: Keep) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let part = |from: usize, to: usize| -> String {
        lines
            .get(from..to.min(lines.len()))
            .map(|l| l.concat())
            .unwrap_or_default()
    };
    let current = part(c.start + 1, c.base.unwrap_or(c.middle));
    let incoming = part(c.middle + 1, c.end);
    match keep {
        Keep::Current => current,
        Keep::Incoming => incoming,
        Keep::Both => {
            let mut both = current;
            if !both.is_empty() && !both.ends_with('\n') {
                both.push('\n');
            }
            both.push_str(&incoming);
            both
        }
        Keep::Base => c.base.map(|b| part(b + 1, c.middle)).unwrap_or_default(),
    }
}

/// The text with a conflict resolved.
pub fn resolve(text: &str, c: &Conflict, keep: Keep) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out: String = lines[..c.start.min(lines.len())].concat();
    out.push_str(&resolution(text, c, keep));
    if let Some(after) = lines.get(c.end + 1..) {
        out.push_str(&after.concat());
    }
    out
}

/// The conflict the line is in, else the next one after it, else the first.
pub fn at_or_after(conflicts: &[Conflict], line: usize) -> Option<usize> {
    conflicts
        .iter()
        .position(|c| line <= c.end)
        .or_else(|| (!conflicts.is_empty()).then_some(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "fn main() {\n\
<<<<<<< HEAD\n    greet(\"Nora\");\n=======\n    greet(\"world\");\n    log();\n>>>>>>> feature/hello\n\
}\n\
<<<<<<< ours\nA\n||||||| base\nO\n=======\nB\n>>>>>>> theirs\n";

    #[test]
    fn conflicts_are_found_with_their_names() {
        let c = find(TEXT);
        assert_eq!(c.len(), 2);
        assert_eq!(
            c[0],
            Conflict {
                start: 1,
                base: None,
                middle: 3,
                end: 6,
                current: "HEAD".into(),
                incoming: "feature/hello".into(),
            }
        );
        assert_eq!(
            (c[1].start, c[1].base, c[1].middle, c[1].end),
            (8, Some(10), 12, 14)
        );
    }

    #[test]
    fn a_side_both_or_the_base_is_kept() {
        let c = find(TEXT);
        assert_eq!(
            resolution(TEXT, &c[0], Keep::Current),
            "    greet(\"Nora\");\n"
        );
        assert_eq!(
            resolution(TEXT, &c[0], Keep::Incoming),
            "    greet(\"world\");\n    log();\n"
        );
        assert_eq!(resolution(TEXT, &c[1], Keep::Current), "A\n");
        assert_eq!(resolution(TEXT, &c[1], Keep::Base), "O\n");
        assert_eq!(resolution(TEXT, &c[1], Keep::Both), "A\nB\n");
        let once = resolve(TEXT, &c[0], Keep::Incoming);
        assert!(
            once.starts_with("fn main() {\n    greet(\"world\");\n    log();\n}\n<<<<<<< ours")
        );
        let left = find(&once);
        assert_eq!(left.len(), 1);
        let done = resolve(&once, &left[0], Keep::Both);
        assert_eq!(
            done,
            "fn main() {\n    greet(\"world\");\n    log();\n}\nA\nB\n"
        );
        assert!(find(&done).is_empty());
    }

    #[test]
    fn what_only_looks_like_a_marker_is_left() {
        assert!(find("<<<<<<<< eight\n=======\n>>>>>>> x\n").is_empty());
        assert!(find("<<<<<<< open\nno end\n").is_empty());
        assert!(find("a\n=======\nb\n").is_empty());
        // Windows ends of line.
        let c = find("<<<<<<< HEAD\r\na\r\n=======\r\nb\r\n>>>>>>> x\r\n");
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].incoming, "x");
    }

    #[test]
    fn the_conflict_of_a_line() {
        let c = find(TEXT);
        assert_eq!(at_or_after(&c, 0), Some(0));
        assert_eq!(at_or_after(&c, 4), Some(0));
        assert_eq!(at_or_after(&c, 7), Some(1));
        assert_eq!(at_or_after(&c, 20), Some(0));
        assert_eq!(at_or_after(&[], 3), None);
    }
}
