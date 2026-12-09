//! What goes around a text: the brackets or quotes taken away, a tag put
//! around it or taken away, the other tag of a pair.

use std::ops::Range;

use vyron_core::log::Level;
use vyron_core::tags::{Element, element_around, matching_tag};

use crate::workbench::Workbench;

impl Workbench {
    /// Takes away the closest brackets or quotes around each caret.
    pub(crate) fn remove_brackets(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        if d.buffer.is_read_only() {
            return;
        }
        if d.buffer.remove_brackets() > 0 {
            d.view.scroll_to_caret = true;
        } else {
            self.say(Level::Info, t.brackets_nothing.to_owned());
        }
    }

    /// Wraps each selection, or the line of each caret, in a `div` whose
    /// two names are selected, to type the one wanted.
    pub(crate) fn wrap_with_tag(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        if d.buffer.wrap_with_tag("div") > 0 {
            d.view.scroll_to_caret = true;
            self.say(Level::Info, t.tag_wrapped.to_owned());
        }
    }

    /// Takes away the two tags of the element around the caret.
    pub(crate) fn remove_tag(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let html = crate::emmet::tag_kind(d.language, d.path.as_deref()).unwrap_or(true);
        let text = d.buffer.text();
        let at = byte_of(&text, d.buffer.selection().head);
        let Some(e) = element_around(&text, at, html) else {
            self.say(Level::Info, t.tag_nothing.to_owned());
            return;
        };
        let (range, out) = unwrapped(&text, &e, &d.buffer.indent_unit());
        let start = text[..range.start].chars().count();
        let end = start + text[range].chars().count();
        d.buffer.select(start, end);
        d.buffer.rewrite_selections(&|_| Some(out.clone()));
        let lead = out.chars().take_while(|c| c.is_whitespace()).count();
        d.buffer.set_caret(start + lead, false);
        d.view.scroll_to_caret = true;
    }

    /// Moves the caret to the other tag of the pair.
    pub(crate) fn go_to_matching_tag(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let html = crate::emmet::tag_kind(d.language, d.path.as_deref()).unwrap_or(true);
        let text = d.buffer.text();
        let at = byte_of(&text, d.buffer.selection().head);
        match matching_tag(&text, at, html) {
            Some(to) => {
                d.buffer.set_caret(text[..to].chars().count(), false);
                d.view.scroll_to_caret = true;
            }
            None => self.say(Level::Info, t.tag_nothing.to_owned()),
        }
    }
}

/// The byte of `text` where the character `at` starts.
fn byte_of(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |(i, _)| i)
}

/// One level of indentation less.
fn dedent<'a>(line: &'a str, unit: &str) -> &'a str {
    if let Some(rest) = line.strip_prefix(unit) {
        return rest;
    }
    if let Some(rest) = line.strip_prefix('\t') {
        return rest;
    }
    let spaces = line.len() - line.trim_start_matches(' ').len();
    &line[spaces.min(unit.len().max(1))..]
}

/// The lines that hold an element once its tags are gone: their bytes in
/// `text`, and what takes their place. Tags alone on their lines go with
/// their lines, and what was between them comes back one level.
fn unwrapped(text: &str, e: &Element, unit: &str) -> (Range<usize>, String) {
    let start = text[..e.open.start].rfind('\n').map_or(0, |i| i + 1);
    let mut end = text[e.close.end..]
        .find('\n')
        .map_or(text.len(), |i| e.close.end + i);
    let before = &text[start..e.open.start];
    let middle = &text[e.open.end..e.close.start];
    let after = &text[e.close.end..end];
    let blank = |s: &str| s.chars().all(|c| c == ' ' || c == '\t');
    if let (Some(first), Some(last)) = (middle.find('\n'), middle.rfind('\n'))
        && blank(before)
        && blank(&middle[..first])
        && blank(&middle[last + 1..])
        && blank(after)
    {
        if first == last {
            // Nothing between the tags: their lines go.
            if text[end..].starts_with('\n') {
                end += 1;
            }
            return (start..end, String::new());
        }
        let lines: Vec<&str> = middle[first + 1..last]
            .split('\n')
            .map(|l| dedent(l, unit))
            .collect();
        return (start..end, lines.join("\n"));
    }
    (start..end, format!("{before}{middle}{after}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unwrap_at(text: &str, word: &str) -> String {
        let at = text.find(word).unwrap();
        let e = element_around(text, at, true).unwrap();
        let (range, out) = unwrapped(text, &e, "    ");
        format!("{}{out}{}", &text[..range.start], &text[range.end..])
    }

    #[test]
    fn the_tags_go_and_their_lines_with_them() {
        // Tags on their own lines: the lines between come back one level.
        let text =
            "<main>\n    <div>\n        <p>Nora</p>\n\n        <p>Petit</p>\n    </div>\n</main>";
        assert_eq!(
            unwrap_at(text, "Petit"),
            text.replace("<p>Petit</p>", "Petit")
        );
        assert_eq!(unwrap_at(text, "<p>"), text.replace("<p>Nora</p>", "Nora"));
        let at = text.find("<div").unwrap() + 2;
        let e = element_around(text, at, true).unwrap();
        let (range, out) = unwrapped(text, &e, "    ");
        let done = format!("{}{out}{}", &text[..range.start], &text[range.end..]);
        assert_eq!(done, "<main>\n    <p>Nora</p>\n\n    <p>Petit</p>\n</main>");
        // Within a line: only the tags.
        assert_eq!(unwrap_at("a <b>Nora</b> c", "Nora"), "a Nora c");
        // Nothing between: their lines go.
        assert_eq!(unwrap_at("x\n<div>\n</div>\ny", "div"), "x\ny");
        assert_eq!(dedent("\tx", "    "), "x");
        assert_eq!(dedent("  x", "    "), "x");
    }
}
