//! Rewrap: a comment or a paragraph of prose laid out again to a width
//! (the first ruler, or 80), its prefix kept on each line — the
//! indentation, `//`, `#`, `>` of a quote, or the bullet of a list item.

use crate::workbench::Workbench;
use vyron_core::log::Level;

/// The width when no ruler is set.
pub const DEFAULT_WIDTH: usize = 80;

/// How the lines are read.
#[derive(Debug, Clone, Copy)]
pub struct Rules<'a> {
    /// The width to wrap to, the prefix counted.
    pub width: usize,
    pub tab_size: usize,
    /// The marker of a line comment of the language: `//`, `#`, `--`…
    pub comment: Option<&'a str>,
    /// Prose (Markdown, text): any line wraps, not only comments.
    pub prose: bool,
}

/// A line read: the prefix that stays, the bullet that starts an item,
/// and the text.
#[derive(Debug, Clone, PartialEq)]
struct Read<'l> {
    /// The indentation and the comment marker or quote, with its space.
    prefix: &'l str,
    /// `- `, `* `, `1. `: the start of a list item.
    bullet: &'l str,
    text: &'l str,
}

/// Reads a line; None when it cannot be wrapped (code, a heading, a
/// fence, a table) or holds no text.
fn read<'l>(line: &'l str, rules: &Rules) -> Option<Read<'l>> {
    let indent = line.len() - line.trim_start().len();
    let mut at = indent;
    let rest = &line[at..];
    let mut commented = false;
    if let Some(c) = rules.comment
        && rest.starts_with(c)
    {
        at += c.len();
        // `///`, `//!`, `##`: the marker of a doc comment.
        let last = c.chars().last().unwrap_or(' ');
        if let Some(n) = line[at..].chars().next()
            && (n == last || n == '!')
        {
            at += n.len_utf8();
        }
        commented = true;
    } else if rules.prose {
        while line[at..].starts_with('>') {
            at += 1;
            if line[at..].starts_with(' ') {
                at += 1;
            }
        }
    } else {
        return None;
    }
    if commented && line[at..].starts_with(' ') {
        at += 1;
    }
    let text = &line[at..];
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if rules.prose && !commented {
        let block = ["#", "```", "~~~", "|", "<!--", "---", "==="];
        if block.iter().any(|b| trimmed.starts_with(b)) || line.starts_with("    ") {
            return None;
        }
    }
    let bullet_len = bullet(text);
    Some(Read {
        prefix: &line[..at],
        bullet: &text[..bullet_len],
        text: text[bullet_len..].trim_end(),
    })
}

/// How long the bullet of a list item at the start of the text is.
fn bullet(text: &str) -> usize {
    let b = text.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        let task = text[2..].starts_with("[ ] ")
            || text[2..].starts_with("[x] ")
            || text[2..].starts_with("[X] ");
        return if task { 6 } else { 2 };
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits)
        && b.len() > digits + 1
        && matches!(b[digits], b'.' | b')')
        && b[digits + 1] == b' '
    {
        return digits + 2;
    }
    0
}

/// The width of a prefix on screen, tabs to their stops.
fn width_of(text: &str, tab: usize) -> usize {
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

/// Whether line `next` goes on the paragraph started by `first`.
fn continues(first: &Read, next: &Read) -> bool {
    if !next.bullet.is_empty() {
        return false;
    }
    if next.prefix == first.prefix {
        return true;
    }
    // The lines of an item, indented under its text.
    !first.bullet.is_empty()
        && next.prefix.len() > first.prefix.len()
        && next.prefix.starts_with(first.prefix.trim_end())
        && next.prefix[first.prefix.len()..].trim().is_empty()
}

/// The paragraphs of some lines: (first, last) of each, in order.
fn paragraphs(lines: &[&str], rules: &Rules) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(first) = read(lines[i], rules) else {
            i += 1;
            continue;
        };
        let mut last = i;
        while last + 1 < lines.len()
            && read(lines[last + 1], rules).is_some_and(|r| continues(&first, &r))
        {
            last += 1;
        }
        out.push((i, last));
        i = last + 1;
    }
    out
}

/// One paragraph laid out again.
fn wrap(lines: &[&str], rules: &Rules) -> Vec<String> {
    let Some(first) = lines.first().and_then(|l| read(l, rules)) else {
        return lines.iter().map(|l| (*l).to_owned()).collect();
    };
    let words: Vec<&str> = lines
        .iter()
        .filter_map(|l| read(l, rules))
        .flat_map(|r| r.text.split_whitespace())
        .collect();
    let lead = format!("{}{}", first.prefix, first.bullet);
    let hang = format!(
        "{}{}",
        first.prefix,
        " ".repeat(first.bullet.chars().count())
    );
    let mut out: Vec<String> = Vec::new();
    let mut line = lead.clone();
    let mut empty = true;
    for word in words {
        let w = width_of(&line, rules.tab_size.max(1));
        if !empty && w + 1 + word.chars().count() > rules.width {
            out.push(std::mem::replace(&mut line, hang.clone()));
            empty = true;
        }
        if !empty {
            line.push(' ');
        }
        line.push_str(word);
        empty = false;
    }
    out.push(line);
    out
}

/// The lines laid out again: each paragraph among them wrapped, the
/// others as they were. None when there is nothing to wrap.
pub fn rewrap(lines: &[&str], rules: &Rules) -> Option<Vec<String>> {
    let found = paragraphs(lines, rules);
    if found.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 0;
    for (first, last) in found {
        out.extend(lines[i..first].iter().map(|l| (*l).to_owned()));
        out.extend(wrap(&lines[first..=last], rules));
        i = last + 1;
    }
    out.extend(lines[i..].iter().map(|l| (*l).to_owned()));
    Some(out)
}

/// The paragraph around line `at`: its first and last lines.
pub fn paragraph_at(lines: &[&str], at: usize, rules: &Rules) -> Option<(usize, usize)> {
    paragraphs(lines, rules)
        .into_iter()
        .find(|(first, last)| (*first..=*last).contains(&at))
}

impl Workbench {
    /// Wraps the selected lines, or the paragraph of the caret, again.
    pub(crate) fn rewrap(&mut self) {
        let t = self.strings();
        let width = self
            .config
            .settings
            .editor
            .rulers
            .first()
            .copied()
            .filter(|w| *w >= 20)
            .unwrap_or(DEFAULT_WIDTH);
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let rules = Rules {
            width,
            tab_size: d.buffer.indent.tab_size,
            comment: d.language.line_comment(),
            prose: crate::word_count::counts(d.language),
        };
        let text = d.buffer.rope().text();
        // The lines as read, and without the `\r` of Windows endings.
        let raw: Vec<&str> = text.split('\n').collect();
        let lines: Vec<&str> = raw
            .iter()
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        let s = d.buffer.selection();
        let rope = d.buffer.rope();
        let (a, b) = (rope.char_to_line(s.anchor), rope.char_to_line(s.head));
        let (mut first, mut last) = (a.min(b), a.max(b));
        // A selection that ends at the start of a line leaves it out.
        if last > first && rope.line_to_char(last) == s.range().end {
            last -= 1;
        }
        if s.is_empty() {
            match paragraph_at(&lines, first, &rules) {
                Some(p) => (first, last) = p,
                None => {
                    self.say(Level::Info, t.rewrap_nothing.to_owned());
                    return;
                }
            }
        }
        let crlf = raw[first].ends_with('\r');
        let Some(out) = rewrap(&lines[first..=last], &rules) else {
            self.say(Level::Info, t.rewrap_nothing.to_owned());
            return;
        };
        let new = out.join(if crlf { "\r\n" } else { "\n" });
        // Where the lines start and end in the text (their last `\r` left).
        let start: usize = raw[..first].iter().map(|l| l.chars().count() + 1).sum();
        let end = start
            + raw[first..last]
                .iter()
                .map(|l| l.chars().count() + 1)
                .sum::<usize>()
            + lines[last].chars().count();
        let old = rope.slice(start, end);
        if old == new {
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

    fn rules(width: usize, comment: Option<&'static str>, prose: bool) -> Rules<'static> {
        Rules {
            width,
            tab_size: 4,
            comment,
            prose,
        }
    }

    fn run(text: &str, r: &Rules) -> String {
        let lines: Vec<&str> = text.split('\n').collect();
        rewrap(&lines, r).map(|l| l.join("\n")).unwrap_or_default()
    }

    #[test]
    fn comments_keep_their_marker_and_indentation() {
        let r = rules(32, Some("//"), false);
        let text = "    // Nora Petit writes a long comment\n    // that goes on.\n    let x = 1;";
        assert_eq!(
            run(text, &r),
            "    // Nora Petit writes a long\n    // comment that goes on.\n    let x = 1;"
        );
        // Doc comments, and short lines joined.
        let text = "/// One\n/// two\n/// three.";
        assert_eq!(run(text, &r), "/// One two three.");
        // Code alone: nothing to wrap.
        assert_eq!(run("let x = 1;", &r), "");
    }

    #[test]
    fn prose_quotes_and_list_items() {
        let r = rules(24, None, true);
        let text = "# Title\n\nA paragraph of prose that is long.\n\n> quoted words that go on and on\n- an item of a list that is long\n- next";
        assert_eq!(
            run(text, &r),
            "# Title\n\nA paragraph of prose\nthat is long.\n\n> quoted words that go\n> on and on\n- an item of a list that\n  is long\n- next"
        );
    }

    #[test]
    fn the_paragraph_of_a_line_and_its_item_lines() {
        let r = rules(80, Some("#"), false);
        let lines = ["x = 1", "# one", "# two", "#", "# three"];
        assert_eq!(paragraph_at(&lines, 2, &r), Some((1, 2)));
        assert_eq!(paragraph_at(&lines, 0, &r), None);
        assert_eq!(paragraph_at(&lines, 3, &r), None);
        let r = rules(80, None, true);
        let lines = ["1. first", "   more", "2. second"];
        assert_eq!(paragraph_at(&lines, 1, &r), Some((0, 1)));
        assert_eq!(paragraph_at(&lines, 2, &r), Some((2, 2)));
        assert_eq!(
            run("1. first\n   more\n2. second", &r),
            "1. first more\n2. second"
        );
        // A long word alone on its line.
        let r = rules(10, None, true);
        assert_eq!(
            run("a https://example.com/long b", &r),
            "a\nhttps://example.com/long\nb"
        );
    }
}
