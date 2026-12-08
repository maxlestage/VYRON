//! Align: lines lined up on their `=`, `=>`, `:=` or `:`, so that the
//! values of a block of assignments, a table of options or a list of keys
//! start in the same column.

use crate::workbench::Workbench;
use vyron_core::log::Level;

/// What the lines can be aligned on, tried in this order.
const SEPARATORS: [Sep; 4] = [Sep::Arrow, Sep::Walrus, Sep::Assign, Sep::Colon];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sep {
    /// `=>`: the arms of a match, the pairs of a PHP array.
    Arrow,
    /// `:=`: Go, Pascal.
    Walrus,
    /// `=`, `+=`, `<<=`…, not `==`, `!=`, `<=` or `>=`.
    Assign,
    /// `:` of a key, not `::`.
    Colon,
}

impl Sep {
    /// Whether the padding goes after the separator: `key:  value`.
    fn after(self) -> bool {
        self == Sep::Colon
    }
}

/// Where the separator of a line is, in bytes, outside strings.
fn find(line: &str, sep: Sep) -> Option<(usize, usize)> {
    let b = line.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'`' {
            quote = Some(c);
            i += 1;
            continue;
        }
        // A comment: what follows is not aligned on.
        if line[i..].starts_with("//") || (c == b'#' && i > 0 && b[i - 1] == b' ') {
            return None;
        }
        let prev = if i > 0 { b[i - 1] } else { b' ' };
        let next = b.get(i + 1).copied().unwrap_or(b' ');
        match sep {
            Sep::Arrow if c == b'=' && next == b'>' && prev != b'=' => return Some((i, i + 2)),
            Sep::Walrus if c == b':' && next == b'=' => return Some((i, i + 2)),
            Sep::Assign if c == b'=' && next != b'=' && next != b'>' && prev != b'=' => {
                // The operator before `=`: `+=`, `<<=`, `??=`…
                let mut start = i;
                while start > 0 && b"+-*/%&|^<>!?.~:".contains(&b[start - 1]) {
                    start -= 1;
                }
                let op = &line[start..i];
                if matches!(op, "!" | "<" | ">" | ":") {
                    // A comparison, or `:=` (aligned on its own).
                    i += 1;
                    continue;
                }
                return Some((start, i + 1));
            }
            Sep::Colon if c == b':' && next != b':' && prev != b':' && next != b'=' => {
                // A key starts the line: not the `:` of a URL or a time.
                if next == b'/' || (prev.is_ascii_digit() && next.is_ascii_digit()) {
                    return None;
                }
                return Some((i, i + 1));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The width of text on screen, tabs to their stops.
fn width(text: &str, tab: usize) -> usize {
    let mut w = 0;
    for c in text.chars() {
        w = if c == '\t' {
            (w / tab + 1) * tab
        } else {
            w + 1
        };
    }
    w
}

/// The separator most lines have (at least two), the first in order on a tie.
fn choose(lines: &[&str]) -> Option<Sep> {
    let mut best: Option<(Sep, usize)> = None;
    for sep in SEPARATORS {
        let n = lines.iter().filter(|l| find(l, sep).is_some()).count();
        if n >= 2 && best.is_none_or(|(_, m)| n > m) {
            best = Some((sep, n));
        }
    }
    best.map(|(s, _)| s)
}

/// The lines aligned on `sep`; those without it stay as they are.
fn align_on(lines: &[&str], sep: Sep, tab: usize) -> Vec<String> {
    struct Part<'l> {
        left: &'l str,
        op: &'l str,
        right: &'l str,
    }
    let parts: Vec<Option<Part>> = lines
        .iter()
        .map(|l| {
            find(l, sep).map(|(s, e)| Part {
                left: l[..s].trim_end(),
                op: &l[s..e],
                right: l[e..].trim_start(),
            })
        })
        .collect();
    let lead = |p: &Part| {
        if sep.after() {
            width(p.left, tab) + p.op.chars().count()
        } else {
            width(p.left, tab)
        }
    };
    let left_max = parts.iter().flatten().map(lead).max().unwrap_or(0);
    let op_max = parts
        .iter()
        .flatten()
        .map(|p| p.op.chars().count())
        .max()
        .unwrap_or(0);
    lines
        .iter()
        .zip(&parts)
        .map(|(line, part)| {
            let Some(p) = part else {
                return (*line).to_owned();
            };
            let mut out = p.left.to_owned();
            if sep.after() {
                out.push_str(p.op);
                let pad = left_max - lead(p);
                if !p.right.is_empty() {
                    out.push_str(&" ".repeat(pad + 1));
                    out.push_str(p.right);
                }
            } else {
                // Operators of different lengths end in the same column:
                // `x  += 1` and `yy  = 2`.
                let pad = left_max - lead(p) + op_max - p.op.chars().count();
                out.push_str(&" ".repeat(pad + 1));
                out.push_str(p.op);
                if !p.right.is_empty() {
                    out.push(' ');
                    out.push_str(p.right);
                }
            }
            out
        })
        .collect()
}

/// The lines aligned, or None when there is nothing to align on.
pub fn align(lines: &[&str], tab: usize) -> Option<Vec<String>> {
    let sep = choose(lines)?;
    Some(align_on(lines, sep, tab))
}

/// The block around line `at` to align: the lines next to it that have the
/// same separator and the same indentation.
fn block_at(lines: &[&str], at: usize) -> Option<(usize, usize)> {
    let line = lines.get(at)?;
    let sep = SEPARATORS.into_iter().find(|s| find(line, *s).is_some())?;
    let indent = |l: &str| l.len() - l.trim_start().len();
    let same = |l: &str| {
        !l.trim().is_empty() && find(l, sep).is_some() && l[..indent(l)] == line[..indent(line)]
    };
    let mut first = at;
    while first > 0 && same(lines[first - 1]) {
        first -= 1;
    }
    let mut last = at;
    while last + 1 < lines.len() && same(lines[last + 1]) {
        last += 1;
    }
    (last > first).then_some((first, last))
}

impl Workbench {
    /// Aligns the selected lines, or the block of the caret, on their
    /// `=`, `=>`, `:=` or `:`.
    pub(crate) fn align_lines(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let tab = d.buffer.indent.tab_size.max(1);
        let text = d.buffer.rope().to_string();
        let raw: Vec<&str> = text.split('\n').collect();
        let lines: Vec<&str> = raw
            .iter()
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        let s = d.buffer.selection();
        let rope = d.buffer.rope();
        let (a, b) = (rope.char_to_line(s.anchor), rope.char_to_line(s.head));
        let (mut first, mut last) = (a.min(b), a.max(b));
        if last > first && rope.line_to_char(last) == s.range().end {
            last -= 1;
        }
        if first == last {
            match block_at(&lines, first) {
                Some(p) => (first, last) = p,
                None => {
                    self.say(Level::Info, t.align_nothing.to_owned());
                    return;
                }
            }
        }
        let Some(out) = align(&lines[first..=last], tab) else {
            self.say(Level::Info, t.align_nothing.to_owned());
            return;
        };
        let crlf = raw[first].ends_with('\r');
        let new = out.join(if crlf { "\r\n" } else { "\n" });
        let start: usize = raw[..first].iter().map(|l| l.chars().count() + 1).sum();
        let end = start
            + raw[first..last]
                .iter()
                .map(|l| l.chars().count() + 1)
                .sum::<usize>()
            + lines[last].chars().count();
        if rope.slice(start, end) == new {
            self.say(Level::Info, t.align_already.to_owned());
            return;
        }
        let caret = new.chars().count();
        d.buffer.replace_with_caret(start..end, &new, caret);
        d.view.scroll_to_caret = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> String {
        let lines: Vec<&str> = text.split('\n').collect();
        align(&lines, 4).map(|l| l.join("\n")).unwrap_or_default()
    }

    #[test]
    fn assignments_line_up_on_their_operator() {
        assert_eq!(
            run("let name = \"Nora Petit\";\nlet email = \"nora@example.com\";\nlet n += 1;"),
            "let name   = \"Nora Petit\";\nlet email  = \"nora@example.com\";\nlet n     += 1;"
        );
        // Comparisons and `==` are not assignments.
        assert_eq!(run("if a == b\nif c <= d"), "");
        // A line without the operator stays as it is.
        assert_eq!(run("a = 1\n// note\nbbb = 2"), "a   = 1\n// note\nbbb = 2");
    }

    #[test]
    fn keys_keep_their_colon_and_values_line_up() {
        assert_eq!(
            run("name: Nora Petit\nemail: nora@example.com\nsite: https://example.com"),
            "name:  Nora Petit\nemail: nora@example.com\nsite:  https://example.com"
        );
        assert_eq!(
            run("  \"a\": 1,\n  \"long\": 2"),
            "  \"a\":    1,\n  \"long\": 2"
        );
        // `::` is a path, not a key.
        assert_eq!(run("use a::b;\nuse c::d;"), "");
    }

    #[test]
    fn arrows_win_over_the_assignments_inside() {
        assert_eq!(
            run("Some(x) => x,\nNone => y = 0,"),
            "Some(x) => x,\nNone    => y = 0,"
        );
        assert_eq!(run("a := 1\nlong := 2"), "a    := 1\nlong := 2");
        // Inside a string, an `=` is text.
        assert_eq!(run("s = \"a=b\"\nlong = 1"), "s    = \"a=b\"\nlong = 1");
    }

    #[test]
    fn the_block_of_the_caret() {
        let lines = ["fn f() {", "    a = 1;", "    bb = 2;", "", "    c = 3;"];
        assert_eq!(block_at(&lines, 1), Some((1, 2)));
        assert_eq!(block_at(&lines, 4), None);
        assert_eq!(block_at(&lines, 0), None);
    }
}
