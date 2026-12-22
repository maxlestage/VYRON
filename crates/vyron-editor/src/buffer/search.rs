//! Searching from the selection: its next occurrence, or all of them.

use super::*;

impl Buffer {
    /// Where `needle` is in the text, from `from` on, going round at the end,
    /// leaving out what is already selected.
    fn next_occurrence(&self, needle: &[char], from: usize) -> Option<usize> {
        let text: Vec<char> = self.rope.to_string().chars().collect();
        let n = needle.len();
        if n == 0 || n > text.len() {
            return None;
        }
        let taken = self.selections();
        let free = |at: usize| {
            taken
                .iter()
                .all(|s| s.range().end <= at || s.range().start >= at + n)
        };
        let starts = (from..=text.len() - n).chain(0..from.min(text.len() - n + 1));
        starts
            .into_iter()
            .find(|&at| text[at..at + n] == *needle && free(at))
    }

    /// Ctrl+D: selects the word at the caret; once it is selected, adds the
    /// next place of the same text. Returns whether a selection was added.
    pub fn select_next_occurrence(&mut self) -> bool {
        if self.selection.is_empty() {
            self.each_move(|b| {
                let at = b.selection.head;
                b.select_word_at(at);
            });
            return !self.selection.is_empty();
        }
        let needle: Vec<char> = self.selected_text().chars().collect();
        let from = self
            .selections()
            .iter()
            .map(|s| s.range().end)
            .max()
            .unwrap_or(0);
        let Some(at) = self.next_occurrence(&needle, from) else {
            return false;
        };
        let mut all: Vec<_> = self.tagged().into_iter().map(|(s, _)| (s, false)).collect();
        all.push((
            Selection {
                anchor: at,
                head: at + needle.len(),
            },
            true,
        ));
        self.set_tagged(all);
        self.last = Kind::Other;
        true
    }

    /// Selects every place of the selected text (or of the word at the
    /// caret). Returns how many selections there are.
    pub fn select_all_occurrences(&mut self) -> usize {
        if self.selection.is_empty() {
            let at = self.selection.head;
            self.select_word_at(at);
        }
        let needle: Vec<char> = self.selected_text().chars().collect();
        if needle.is_empty() {
            return 1;
        }
        let main = self.selection;
        let text: Vec<char> = self.rope.to_string().chars().collect();
        let n = needle.len();
        let mut all = Vec::new();
        let mut at = 0;
        while at + n <= text.len() {
            if text[at..at + n] == *needle {
                let s = Selection {
                    anchor: at,
                    head: at + n,
                };
                all.push((s, s.range() == main.range()));
                at += n;
            } else {
                at += 1;
            }
        }
        self.set_tagged(all);
        self.caret_count()
    }
}

#[cfg(test)]
mod tests {
    use crate::buffer::testing::{show_all, with_caret};

    #[test]
    fn ctrl_d_adds_the_next_occurrence() {
        let mut b = with_caret("let va|lue = value + values;");
        assert!(b.select_next_occurrence());
        assert_eq!(show_all(&b), "let [value] = value + values;");
        assert!(b.select_next_occurrence());
        assert!(b.select_next_occurrence());
        assert_eq!(show_all(&b), "let [value] = [value] + [value]s;");
        assert!(!b.select_next_occurrence(), "all of them are taken");
        b.insert("v");
        assert_eq!(show_all(&b), "let v| = v| + v|s;");
        let mut b = with_caret("a.|b.a.b");
        assert_eq!(b.select_all_occurrences(), 2);
        b.insert("c");
        assert_eq!(b.text(), "a.c.a.c");
    }
}
