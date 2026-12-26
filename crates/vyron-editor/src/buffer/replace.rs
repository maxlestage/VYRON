//! Replacing ranges of the text: found by a search, given by a language
//! server, dragged, or written again at every caret.

use super::*;

/// What `Buffer::rewrite_at_carets` asks: from the characters of a line,
/// the column of the caret and the columns selected, the columns to
/// replace and their new text.
pub type LineRewrite<'a> =
    dyn Fn(&[char], usize, Option<(usize, usize)>) -> Option<(usize, usize, String)> + 'a;

impl Buffer {
    /// Writes `new` in place of the selection, which then holds it, the
    /// same way round.
    pub(super) fn put_in_selection(&mut self, new: &str) {
        let r = self.selection.range();
        self.remember(Kind::Other);
        self.rope.remove(r.start, r.end);
        self.rope.insert(r.start, new);
        let end = r.start + new.chars().count();
        let backwards = self.selection.head < self.selection.anchor;
        self.selection = if backwards {
            Selection {
                anchor: end,
                head: r.start,
            }
        } else {
            Selection {
                anchor: r.start,
                head: end,
            }
        };
        self.preferred_column = None;
    }

    /// Writes, at each caret (in place of its selection, if any), the text
    /// `f` gives for it, the carets in the order of the text; the carets
    /// end after what was written. One step of the history. Returns how
    /// many carets wrote something.
    pub fn put_each(&mut self, f: &mut dyn FnMut() -> String) -> usize {
        if self.refuse() {
            return 0;
        }
        // Asked first in the order of the text: `each` goes from the end.
        let count = self.selections().len();
        let mut texts: Vec<String> = (0..count).map(|_| f()).collect();
        let mut written = 0;
        self.each(false, |b, _| {
            let Some(text) = texts.pop() else {
                return;
            };
            if text.is_empty() {
                return;
            }
            b.put_in_selection(&text);
            let end = b.selection.range().end;
            b.selection = Selection {
                anchor: end,
                head: end,
            };
            written += 1;
        });
        written
    }

    /// At each caret, the piece of its line that `f` finds is written
    /// again: `f` gets the characters of the line, the column of the caret
    /// and the columns selected (when the selection holds in the line), and
    /// gives the columns to replace and their new text, or None. A caret
    /// stays at its place in the piece, a selection covers the new text.
    /// One step of the history. Returns how many carets changed something.
    pub fn rewrite_at_carets(&mut self, f: &LineRewrite<'_>) -> usize {
        if self.refuse() {
            return 0;
        }
        let mut changed = 0;
        self.each(false, |b, _| {
            let head = b.selection.head;
            let line = b.rope.char_to_line(head);
            let start = b.rope.line_to_char(line);
            let chars: Vec<char> = b.rope.line(line).chars().collect();
            let r = b.selection.range();
            let selected =
                (!b.selection.is_empty() && r.start >= start && r.end <= start + chars.len())
                    .then(|| (r.start - start, r.end - start));
            let Some((from, to, new)) = f(&chars, head - start, selected) else {
                return;
            };
            let caret = b.selection.is_empty();
            b.selection = Selection {
                anchor: start + from,
                head: start + to,
            };
            b.put_in_selection(&new);
            if caret {
                let len = new.chars().count();
                let at = (head - start).saturating_sub(from).min(len);
                b.selection = Selection::caret(start + from + at);
            }
            changed += 1;
        });
        changed
    }

    /// Each selection written again through `f`, which may leave it as it
    /// is (None); empty selections stay. One step of the history. Returns
    /// how many selections changed.
    pub fn rewrite_selections(&mut self, f: &dyn Fn(&str) -> Option<String>) -> usize {
        if self.refuse() {
            return 0;
        }
        let mut changed = 0;
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                return;
            }
            let r = b.selection.range();
            let text = b.rope.slice(r.start, r.end);
            if let Some(new) = f(&text)
                && new != text
            {
                b.put_in_selection(&new);
                changed += 1;
            }
        });
        changed
    }

    /// Puts `with` in place of each range (sorted, apart), as one step.
    /// The caret ends after the last replacement.
    pub fn replace_ranges(&mut self, ranges: &[Range<usize>], with: &str) {
        if self.refuse() {
            return;
        }
        if ranges.is_empty() {
            return;
        }
        self.extra.clear();
        self.remember(Kind::Other);
        let len = with.chars().count();
        let mut shift: isize = 0;
        for r in ranges {
            let start = (r.start as isize + shift) as usize;
            let end = (r.end as isize + shift) as usize;
            self.rope.remove(start, end);
            self.rope.insert(start, with);
            shift += len as isize - (r.end - r.start) as isize;
        }
        if let Some(last) = ranges.last() {
            self.selection = Selection::caret((last.end as isize + shift) as usize);
        }
        self.preferred_column = None;
    }

    /// Applies edits made elsewhere (a language server renaming, formatting):
    /// each range of the text as it is now gets its own text, as one step.
    /// The caret stays with the text around it.
    pub fn apply_edits(&mut self, edits: &[(Range<usize>, String)]) {
        if self.refuse() {
            return;
        }
        self.apply_edits_as(edits, Kind::Other);
    }

    /// Writes `text` in place of `range`, again and again as a value is
    /// chosen (a colour being picked): the changes at the same place are
    /// one step of the history.
    pub fn retouch(&mut self, range: Range<usize>, text: &str) {
        if self.refuse() {
            return;
        }
        let start = range.start;
        self.apply_edits_as(&[(range, text.to_owned())], Kind::Retouch(start));
    }

    fn apply_edits_as(&mut self, edits: &[(Range<usize>, String)], kind: Kind) {
        if edits.is_empty() {
            return;
        }
        let mut edits = edits.to_vec();
        edits.sort_by_key(|(r, _)| (r.start, r.end));
        self.extra.clear();
        self.remember(kind);
        let caret = self.selection.head;
        let mut shift: isize = 0;
        let mut inside = None;
        let len = self.rope.len_chars();
        for (r, text) in &edits {
            let end = r.end.min(len);
            let start = r.start.min(end);
            let added = text.chars().count();
            if end <= caret && !(start == end && start == caret) {
                shift += added as isize - (end - start) as isize;
            } else if start < caret && caret < end {
                inside = Some((start as isize + shift) as usize + added);
            }
        }
        for (r, text) in edits.iter().rev() {
            let end = r.end.min(len);
            let start = r.start.min(end);
            self.rope.remove(start, end);
            self.rope.insert(start, text);
        }
        let at = inside.unwrap_or((caret as isize + shift).max(0) as usize);
        self.selection = Selection::caret(at.min(self.rope.len_chars()));
        self.preferred_column = None;
    }

    /// Changes a range as part of the last step of the history: a change
    /// that follows the one just typed (the closing tag renamed with the
    /// opening one), undone with it. The caret stays with the text around
    /// it.
    pub fn amend(&mut self, range: Range<usize>, text: &str) {
        if self.refuse() {
            return;
        }
        let len = self.rope.len_chars();
        let end = range.end.min(len);
        let start = range.start.min(end);
        self.rope.remove(start, end);
        self.rope.insert(start, text);
        let added = text.chars().count() as isize - (end - start) as isize;
        let moved = |at: usize| {
            if at >= end {
                (at as isize + added).max(start as isize) as usize
            } else {
                at.min(start)
            }
        };
        self.selection = Selection {
            anchor: moved(self.selection.anchor),
            head: moved(self.selection.head),
        };
        self.extra.clear();
        self.redo.clear();
        self.version = self.next_version;
        self.next_version = self.next_version.following();
    }

    /// Moves the text of `range` to `to`, or copies it there, as one step:
    /// a selection dragged with the mouse. The text is selected at its new
    /// place. Nothing happens when `to` is inside the range (or at its
    /// edges, for a move); returns whether the text changed.
    pub fn move_text(&mut self, range: Range<usize>, to: usize, copy: bool) -> bool {
        if self.refuse() {
            return false;
        }
        let len = self.rope.len_chars();
        let end = range.end.min(len);
        let start = range.start.min(end);
        let to = to.min(len);
        if start == end || start < to && to < end || !copy && (to == start || to == end) {
            return false;
        }
        let text = self.rope.slice(start, end);
        let n = end - start;
        self.extra.clear();
        self.remember(Kind::Other);
        let at = if copy {
            self.rope.insert(to, &text);
            to
        } else if to > end {
            self.rope.insert(to, &text);
            self.rope.remove(start, end);
            to - n
        } else {
            self.rope.remove(start, end);
            self.rope.insert(to, &text);
            to
        };
        self.selection = Selection {
            anchor: at,
            head: at + n,
        };
        self.preferred_column = None;
        true
    }

    /// Replaces a range, as typing does (a completion that was accepted),
    /// and puts the caret `caret` characters into the new text.
    pub fn replace_with_caret(&mut self, range: Range<usize>, text: &str, caret: usize) {
        if self.refuse() {
            return;
        }
        self.extra.clear();
        self.remember(Kind::Other);
        let len = self.rope.len_chars();
        let end = range.end.min(len);
        let start = range.start.min(end);
        self.rope.remove(start, end);
        self.rope.insert(start, text);
        let at = start + caret.min(text.chars().count());
        self.selection = Selection::caret(at);
        self.preferred_column = None;
    }

    /// Each selection written once more right after itself, the copy then
    /// selected; a caret with nothing selected duplicates its line.
    pub fn duplicate_selection(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                b.duplicate_lines_one();
                return;
            }
            let r = b.selection.range();
            let text = b.rope.slice(r.start, r.end);
            b.remember(Kind::Other);
            b.rope.insert(r.end, &text);
            b.selection = Selection {
                anchor: r.end,
                head: r.end + text.chars().count(),
            };
            b.preferred_column = None;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show, with_caret};

    #[test]
    fn text_dragged_moves_or_copies_in_one_step() {
        let mut b = Buffer::new("one two three");
        assert!(b.move_text(4..8, 13, false));
        assert_eq!(b.text(), "one threetwo ");
        assert_eq!(b.selection().range(), 9..13);
        b.undo();
        assert_eq!(b.text(), "one two three");
        assert!(b.move_text(8..13, 0, false));
        assert_eq!(b.text(), "threeone two ");
        assert_eq!(b.selection().range(), 0..5);
        b.undo();
        assert!(b.move_text(0..3, 3, true));
        assert_eq!(b.text(), "oneone two three");
        b.undo();
        assert!(!b.move_text(0..7, 3, false));
        assert!(!b.move_text(0..3, 3, false));
        assert_eq!(b.text(), "one two three");
    }

    #[test]
    fn a_value_retouched_is_one_step() {
        let mut b = with_caret("color: |#1e90ff;");
        for c in ["#1e90fe", "#2090fe", "rgb(32, 144, 254)"] {
            let start = 7;
            let end = b.text().find(';').unwrap();
            b.retouch(start..end, c);
        }
        assert_eq!(b.text(), "color: rgb(32, 144, 254);");
        b.undo();
        assert_eq!(b.text(), "color: #1e90ff;");
    }

    #[test]
    fn each_caret_gets_its_own_text_in_order() {
        let mut b = with_caret("a|\nb\nc");
        b.add_caret_line(false);
        b.add_caret_line(false);
        let mut n = 0;
        let written = b.put_each(&mut || {
            n += 1;
            n.to_string()
        });
        assert_eq!(written, 3);
        assert_eq!(b.text(), "a1\nb2\nc3");
        b.undo();
        assert_eq!(b.text(), "a\nb\nc", "one step");
        let mut b = Buffer::new("old text");
        b.select(0, 3);
        b.put_each(&mut || "new".into());
        assert_eq!(show(&b), "new| text");
    }

    #[test]
    fn selections_are_written_again_in_one_step() {
        let mut b = Buffer::new("ab x ab y ab");
        b.select(0, 2);
        b.select_all_occurrences();
        let n = b.rewrite_selections(&|t| (t == "ab").then(|| format!("<{t}>")));
        assert_eq!(n, 3);
        assert_eq!(b.text(), "<ab> x <ab> y <ab>");
        assert_eq!(b.caret_count(), 3);
        b.undo();
        assert_eq!(b.text(), "ab x ab y ab", "one step");
        // Nothing selected, or nothing to change: nothing done.
        let mut b = with_caret("a|b");
        assert_eq!(b.rewrite_selections(&|t| Some(t.to_uppercase())), 0);
        b.select_all();
        assert_eq!(b.rewrite_selections(&|_| None), 0);
        assert_eq!(b.text(), "ab");
        b.set_read_only(true);
        assert_eq!(b.rewrite_selections(&|t| Some(t.to_uppercase())), 0);
        assert_eq!(b.text(), "ab");
    }

    #[test]
    fn replaces_ranges_in_one_step() {
        let mut b = Buffer::new("a.a.a");
        b.replace_ranges(&[0..1, 2..3, 4..5], "xy");
        assert_eq!(show(&b), "xy.xy.xy|");
        b.undo();
        assert_eq!(b.text(), "a.a.a");
    }

    #[test]
    fn edits_from_elsewhere() {
        // "let a = 1; a + a" with every `a` renamed to `total`.
        let mut b = Buffer::new("let a = 1; a + a");
        b.set_caret(15, false); // before the last `a`
        b.apply_edits(&[
            (15..16, "total".into()),
            (4..5, "total".into()),
            (11..12, "total".into()),
        ]);
        assert_eq!(b.text(), "let total = 1; total + total");
        assert_eq!(
            b.selection().head,
            23,
            "the caret stays before the same word"
        );
        assert!(b.undo());
        assert_eq!(b.text(), "let a = 1; a + a", "one step");
        // A caret inside a replaced range goes to its end.
        let mut b = Buffer::new("abcdef");
        b.set_caret(3, false);
        b.apply_edits(&[(2..4, "XYZ".into())]);
        assert_eq!(b.text(), "abXYZef");
        assert_eq!(b.selection().head, 5);
        // A completion: `pri|` becomes `println!(|)`.
        let mut b = Buffer::new("pri");
        b.set_caret(3, false);
        b.replace_with_caret(0..3, "println!()", 9);
        assert_eq!(b.text(), "println!()");
        assert_eq!(b.selection().head, 9);
    }

    #[test]
    fn a_selection_is_duplicated_after_itself() {
        let mut b = Buffer::new("Nora Petit");
        b.select(0, 4);
        b.duplicate_selection();
        assert_eq!(b.text(), "NoraNora Petit");
        assert_eq!(b.selected_text(), "Nora");
        assert_eq!(b.selection().range(), 4..8);
        b.undo();
        assert_eq!(b.text(), "Nora Petit");
        // Nothing selected: the line.
        let mut c = Buffer::new("a\nb\n");
        c.set_caret(0, false);
        c.duplicate_selection();
        assert_eq!(c.text(), "a\na\nb\n");
    }
}
