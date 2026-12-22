//! Filter lines with the search: keep only the lines where the search of
//! the file finds something, or remove them — the errors of a log, the
//! lines of a list that mention a name. The options of the search count
//! (case, whole word, regular expression, in the selection).

use crate::workbench::Workbench;
use std::collections::BTreeSet;
use vyron_core::i18n::fill;
use vyron_core::log::Level;

/// The text of lines `first..=last` once filtered, and how many were kept.
///
/// `lines` are without their `\n` (nor `\r`); `found` holds the lines
/// with a match. The lines are joined with `newline`.
pub fn filtered(
    lines: &[&str],
    first: usize,
    last: usize,
    found: &BTreeSet<usize>,
    keep: bool,
    newline: &str,
) -> (String, usize) {
    let kept: Vec<&str> = (first..=last)
        .filter(|i| found.contains(i) == keep)
        .map(|i| lines[i])
        .collect();
    (kept.join(newline), kept.len())
}

impl Workbench {
    /// Keeps the lines where the search finds something (`keep`), or
    /// removes them, as one step of the history.
    pub(crate) fn filter_lines(&mut self, keep: bool) {
        let t = self.strings();
        let Some(index) = self.active else {
            return;
        };
        // The open search, or the last one when the bar is closed.
        let find = match (
            self.navigation.find.as_mut(),
            self.navigation.find_last.as_mut(),
        ) {
            (Some(f), _) | (None, Some(f)) if !f.query.is_empty() => f,
            _ => {
                self.say(Level::Info, t.filter_no_search.to_owned());
                return;
            }
        };
        let doc = &mut self.docs[index];
        let matches = find.matches(doc);
        let scope = find.scope_in(doc);
        let rope = doc.buffer.rope();
        let found: BTreeSet<usize> = matches.iter().map(|m| rope.char_to_line(m.start)).collect();
        let text = rope.text();
        let raw: Vec<&str> = text.split('\n').collect();
        let lines: Vec<&str> = raw
            .iter()
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        // The lines searched: those of the selection searched, or all of
        // them but the empty one after the last `\n`.
        let (first, last) = match &scope {
            Some(s) => {
                let a = rope.char_to_line(s.start);
                let mut b = rope.char_to_line(s.end);
                if b > a && rope.line_to_char(b) == s.end {
                    b -= 1;
                }
                (a, b)
            }
            None => {
                let mut last = raw.len() - 1;
                if last > 0 && raw[last].is_empty() {
                    last -= 1;
                }
                (0, last)
            }
        };
        let total = last + 1 - first;
        let crlf = raw[first].ends_with('\r');
        let (new, kept) = filtered(
            &lines,
            first,
            last,
            &found,
            keep,
            if crlf { "\r\n" } else { "\n" },
        );
        // Nothing found: nothing kept nor removed, never an emptied file.
        if kept == total || !(first..=last).any(|i| found.contains(&i)) {
            self.say(Level::Info, t.filter_nothing.to_owned());
            return;
        }
        let mut start: usize = raw[..first].iter().map(|l| l.chars().count() + 1).sum();
        let mut end = start
            + raw[first..last]
                .iter()
                .map(|l| l.chars().count() + 1)
                .sum::<usize>()
            + lines[last].chars().count();
        if kept == 0 {
            // No line left: their line break goes too.
            let len = rope.len_chars();
            if end < len {
                end = (end + if crlf { 2 } else { 1 }).min(len);
            } else if start > 0 {
                start -= if raw[first - 1].ends_with('\r') { 2 } else { 1 };
            }
        }
        doc.buffer.replace_with_caret(start..end, &new, 0);
        doc.view.scroll_to_caret = true;
        let said = fill(t.filter_done, &[&kept, &(total - kept)]);
        self.say(Level::Info, said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_found_are_kept_or_removed() {
        let lines = ["ok", "ERROR one", "ok", "ERROR two"];
        let found: BTreeSet<usize> = [1, 3].into();
        assert_eq!(
            filtered(&lines, 0, 3, &found, true, "\n"),
            ("ERROR one\nERROR two".to_owned(), 2)
        );
        assert_eq!(
            filtered(&lines, 0, 3, &found, false, "\n"),
            ("ok\nok".to_owned(), 2)
        );
        // Only the lines between first and last are looked at.
        assert_eq!(
            filtered(&lines, 1, 2, &found, false, "\r\n"),
            ("ok".to_owned(), 1)
        );
    }
}
