//! Several carets.
//!
//! Each edit runs at every caret, from the last to the first, so that what
//! changes at one caret moves only the carets after it; all of it is one
//! step of the history.

use super::*;

/// Moves a position by the length a text gained or lost before it.
pub(super) fn shifted(at: usize, delta: isize) -> usize {
    (at as isize + delta).max(0) as usize
}

impl Buffer {
    /// Every selection, marked `true` for the main one, in the order of the text.
    pub(super) fn tagged(&self) -> Vec<(Selection, bool)> {
        let mut all = vec![(self.selection, true)];
        all.extend(self.extra.iter().map(|s| (*s, false)));
        all.sort_by_key(|(s, _)| (s.range().start, s.range().end));
        all
    }

    /// Takes these selections: those that overlap become one.
    pub(super) fn set_tagged(&mut self, mut all: Vec<(Selection, bool)>) {
        let end = self.rope.len_chars();
        for (s, _) in &mut all {
            s.anchor = s.anchor.min(end);
            s.head = s.head.min(end);
        }
        all.sort_by_key(|(s, _)| (s.range().start, s.range().end));
        let mut merged: Vec<(Selection, bool)> = Vec::with_capacity(all.len());
        for (s, main) in all {
            if let Some((m, m_main)) = merged.last_mut() {
                let (a, b) = (m.range(), s.range());
                if b.start < a.end || b.start == a.start {
                    let (start, stop) = (a.start, a.end.max(b.end));
                    *m = if m.head >= m.anchor {
                        Selection {
                            anchor: start,
                            head: stop,
                        }
                    } else {
                        Selection {
                            anchor: stop,
                            head: start,
                        }
                    };
                    *m_main |= main;
                    continue;
                }
            }
            merged.push((s, main));
        }
        let main = merged
            .iter()
            .position(|(_, m)| *m)
            .unwrap_or(merged.len().saturating_sub(1));
        if merged.is_empty() {
            return;
        }
        self.selection = merged.remove(main).0;
        self.extra = merged.into_iter().map(|(s, _)| s).collect();
    }

    /// Runs an edit at every caret; `f` is given the number of the caret,
    /// in the order of the text. With `by_line`, one caret per line.
    pub(super) fn each(&mut self, by_line: bool, mut f: impl FnMut(&mut Buffer, usize)) {
        if self.extra.is_empty() {
            f(self, 0);
            return;
        }
        let mut all = self.tagged();
        if by_line {
            let mut last_line = None;
            all.retain(|(s, _)| {
                let (first, last) = self.lines_of(*s);
                let keep = last_line.is_none_or(|l| first > l);
                if keep {
                    last_line = Some(last);
                }
                keep
            });
        }
        self.batch = Some(Batch {
            selection: self.selection,
            extra: std::mem::take(&mut self.extra),
            all_empty: all.iter().all(|(s, _)| s.is_empty()),
            remembered: false,
        });
        let mut done: Vec<(Selection, bool)> = Vec::with_capacity(all.len());
        for (k, (s, main)) in all.into_iter().enumerate().rev() {
            let before = self.rope.len_chars() as isize;
            self.selection = s;
            self.extra.clear();
            self.preferred_column = None;
            f(self, k);
            let delta = self.rope.len_chars() as isize - before;
            if delta != 0 {
                for (d, _) in &mut done {
                    d.anchor = shifted(d.anchor, delta);
                    d.head = shifted(d.head, delta);
                }
            }
            done.push((self.selection, main));
        }
        self.batch = None;
        self.preferred_column = None;
        self.set_tagged(done);
    }

    /// Moves every caret.
    pub(super) fn each_move(&mut self, mut f: impl FnMut(&mut Buffer)) {
        if self.extra.is_empty() {
            f(self);
            return;
        }
        let all = self.tagged();
        let mut done = Vec::with_capacity(all.len());
        for (s, main) in all {
            self.selection = s;
            self.extra.clear();
            self.preferred_column = None;
            f(self);
            done.push((self.selection, main));
        }
        self.preferred_column = None;
        self.set_tagged(done);
    }

    /// Back to one caret, the main one. Returns whether there were several.
    pub fn single(&mut self) -> bool {
        let many = !self.extra.is_empty();
        self.extra.clear();
        many
    }

    /// Alt+click: a new caret there, or the caret there goes away.
    pub fn toggle_caret(&mut self, at: usize) {
        let at = at.min(self.rope.len_chars());
        if let Some(i) = self.extra.iter().position(|s| s.is_empty() && s.head == at) {
            self.extra.remove(i);
            return;
        }
        if self.selection.is_empty() && self.selection.head == at {
            if let Some(s) = self.extra.pop() {
                self.selection = s;
            }
            return;
        }
        let mut all: Vec<_> = self.tagged().into_iter().map(|(s, _)| (s, false)).collect();
        all.push((Selection::caret(at), true));
        self.preferred_column = None;
        self.last = Kind::Other;
        self.set_tagged(all);
    }

    /// A new caret on the line above the first caret, or below the last.
    /// Returns whether there was a line.
    pub fn add_caret_line(&mut self, up: bool) -> bool {
        let all = self.selections();
        let edge = if up { all[0] } else { all[all.len() - 1] };
        let (line, column) = self.position_of(edge.head);
        let column = if self.extra.is_empty() {
            *self.preferred_column.get_or_insert(column)
        } else {
            self.preferred_column.unwrap_or(column)
        };
        let target = if up {
            match line.checked_sub(1) {
                Some(l) => l,
                None => return false,
            }
        } else if line + 1 < self.rope.len_lines() {
            line + 1
        } else {
            return false;
        };
        let keep = self.preferred_column;
        let mut tagged: Vec<_> = all.into_iter().map(|s| (s, false)).collect();
        tagged.push((Selection::caret(self.position_at(target, column)), true));
        self.set_tagged(tagged);
        self.preferred_column = keep;
        true
    }

    /// Alt+Shift+drag: a selection on each line, between two columns.
    pub fn select_columns(&mut self, from: (usize, usize), to: (usize, usize)) {
        let (top, bottom) = (from.0.min(to.0), from.0.max(to.0));
        let all = (top..=bottom)
            .map(|line| {
                let s = Selection {
                    anchor: self.position_at(line, from.1),
                    head: self.position_at(line, to.1),
                };
                (s, line == to.0)
            })
            .collect();
        self.extra.clear();
        self.preferred_column = None;
        self.last = Kind::Other;
        self.set_tagged(all);
    }

    /// Mod+Shift+Alt+arrows: grows or shrinks a selection in columns from
    /// the main caret, one line or one column at a time.
    pub fn column_select(&mut self, lines: isize, columns: isize) {
        let held = self
            .column_box
            .take()
            .filter(|b| b.version == self.version && b.gave == self.selections());
        let (anchor, head) = match held {
            Some(b) => (b.anchor, b.head),
            None => (
                self.position_of(self.selection.anchor),
                self.position_of(self.selection.head),
            ),
        };
        let last = self.rope.len_lines() - 1;
        let line = head.0.saturating_add_signed(lines).min(last);
        // No further right than the longest line of the box.
        let (top, bottom) = (anchor.0.min(line), anchor.0.max(line));
        let widest = (top..=bottom)
            .map(|l| self.rope.line_len(l))
            .max()
            .unwrap_or(0)
            .max(anchor.1);
        let head = (line, head.1.saturating_add_signed(columns).min(widest));
        self.select_columns(anchor, head);
        self.column_box = Some(ColumnBox {
            anchor,
            head,
            gave: self.selections(),
            version: self.version,
        });
    }

    /// Shift+Alt+I: a caret at the end of each line of the selections.
    /// Returns how many carets there are then.
    pub fn carets_at_line_ends(&mut self) -> usize {
        let mut all = Vec::new();
        for (s, main) in self.tagged() {
            let (first, last) = self.lines_of(s);
            for line in first..=last {
                let end = self.position_at(line, usize::MAX);
                all.push((Selection::caret(end), main && line == last));
            }
        }
        self.extra.clear();
        self.preferred_column = None;
        self.last = Kind::Other;
        self.set_tagged(all);
        self.caret_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show_all, type_all, with_caret, with_carets};

    #[test]
    fn types_at_every_caret_as_one_step() {
        let mut b = with_carets("a|\nb|\nc|");
        assert_eq!(b.caret_count(), 3);
        type_all(&mut b, "x(");
        assert_eq!(show_all(&b), "ax(|)\nbx(|)\ncx(|)");
        b.backspace();
        b.backspace();
        assert_eq!(show_all(&b), "a|\nb|\nc|");
        b.newline();
        assert_eq!(b.text(), "a\n\nb\n\nc\n");
        b.undo();
        assert_eq!(show_all(&b), "a|\nb|\nc|");
        b.undo();
        assert_eq!(show_all(&b), "ax(|)\nbx(|)\ncx(|)");
        b.undo();
        assert_eq!(
            show_all(&b),
            "a|\nb|\nc|",
            "typing at every caret is one step"
        );
    }

    #[test]
    fn carets_move_together_and_merge() {
        let mut b = with_carets("|ab|c");
        b.move_right(false, false);
        assert_eq!(show_all(&b), "a|bc|");
        b.move_line_start(false);
        assert_eq!(show_all(&b), "|abc", "two carets in one place are one");
        assert_eq!(b.caret_count(), 1);
        let mut b = with_carets("one| two| three");
        b.move_left(true, true);
        assert_eq!(show_all(&b), "[one] [two] three");
        b.toggle_caret(9);
        assert_eq!(b.caret_count(), 3);
        b.toggle_caret(9);
        assert_eq!(b.caret_count(), 2, "Alt+click again takes the caret away");
        assert!(b.single());
        assert_eq!(b.caret_count(), 1);
    }

    #[test]
    fn carets_above_and_below_and_columns() {
        let mut b = with_caret("abc\nab|c\nabc");
        assert!(b.add_caret_line(true));
        assert!(b.add_caret_line(false));
        assert!(!b.add_caret_line(false), "no line below");
        type_all(&mut b, "-");
        assert_eq!(b.text(), "ab-c\nab-c\nab-c");
        let mut b = Buffer::new("one\ntwo\nthree");
        b.select_columns((0, 1), (2, 3));
        assert_eq!(show_all(&b), "o[ne]\nt[wo]\nt[hr]ee");
        b.delete();
        assert_eq!(b.text(), "o\nt\ntee");
    }

    #[test]
    fn line_edits_and_clipboard_with_carets() {
        let mut b = with_carets("a|b\nc|d\ne");
        b.toggle_comment("//");
        assert_eq!(b.text(), "// ab\n// cd\ne");
        let mut b = with_carets("x|x x|x");
        b.toggle_comment("#");
        assert_eq!(b.text(), "# xx xx", "one comment per line");
        let mut b = with_carets("|one\n|two");
        b.move_line_end(true);
        assert_eq!(b.copy(), "one\ntwo");
        b.move_line_start(false);
        b.paste("1\n2\n");
        assert_eq!(b.text(), "1one\n2two", "a line at each caret");
        b.paste("+");
        assert_eq!(b.text(), "1+one\n2+two");
        let mut b = with_carets("ab|c abc|");
        b.backspace_word();
        assert_eq!(b.text(), "c ");
    }

    #[test]
    fn a_box_of_columns_grows_and_shrinks_from_the_keyboard() {
        let mut b = with_caret("ab|cdef\nxy\nabcdef\n");
        b.column_select(1, 0);
        b.column_select(1, 0);
        b.column_select(0, 2);
        // The short line only gets what it has.
        assert_eq!(show_all(&b), "ab[cd]ef\nxy|\nab[cd]ef\n");
        b.column_select(-1, 0);
        assert_eq!(show_all(&b), "ab[cd]ef\nxy|\nabcdef\n");
        b.column_select(0, -2);
        assert_eq!(show_all(&b), "ab|cdef\nxy|\nabcdef\n");
        // Never further right than the longest line, nor below the end.
        b.column_select(9, 99);
        assert_eq!(b.caret_position(), (3, 0));
        assert_eq!(show_all(&b), "ab[cdef]\nxy|\nab[cdef]\n|");
        // Once the carets move, a new box starts from the main one.
        b.set_caret(1, false);
        b.column_select(1, 1);
        assert_eq!(show_all(&b), "a[b]cdef\nx[y]\nabcdef\n");
    }

    #[test]
    fn a_caret_at_the_end_of_each_selected_line() {
        let mut b = Buffer::new("one\ntwo\nthree\nfour");
        b.select(1, 9);
        assert_eq!(b.carets_at_line_ends(), 3);
        assert_eq!(show_all(&b), "one|\ntwo|\nthree|\nfour");
        assert_eq!(b.caret_position(), (2, 5));
        // A selection that stops at the start of a line leaves it.
        b.select(0, 8);
        assert_eq!(b.carets_at_line_ends(), 2);
        type_all(&mut b, ";");
        assert_eq!(b.text(), "one;\ntwo;\nthree\nfour");
    }
}
