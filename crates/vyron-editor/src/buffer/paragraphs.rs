//! Paragraphs: the lines between two blank ones, moved over, selected,
//! duplicated, sorted, merged.

use super::lines::natural_order;
use super::*;

impl Buffer {
    /// To the blank line that ends the paragraph, below or above: blank
    /// lines in the way are passed first, then the paragraph. With none, to
    /// the end or the start of the text.
    pub fn move_paragraph(&mut self, forward: bool, extend: bool) {
        self.each_move(|b| {
            let at = b.paragraph_edge(b.selection.head, forward);
            b.set_caret(at, extend);
        });
    }

    /// The lines of the paragraph at `line`, the run of lines that are not
    /// blank around it; none on a blank line.
    fn paragraph_at(&self, line: usize) -> Option<(usize, usize)> {
        let blank = |l: usize| self.rope.line(l).trim().is_empty();
        if blank(line) {
            return None;
        }
        let (mut first, mut last) = (line, line);
        while first > 0 && !blank(first - 1) {
            first -= 1;
        }
        while last + 1 < self.rope.len_lines() && !blank(last + 1) {
            last += 1;
        }
        Some((first, last))
    }

    /// The first paragraph met from `line`, going down or up.
    fn paragraph_near(&self, line: usize, down: bool) -> Option<(usize, usize)> {
        let mut l = line;
        loop {
            if let Some(p) = self.paragraph_at(l) {
                return Some(p);
            }
            if down {
                l += 1;
                if l >= self.rope.len_lines() {
                    return None;
                }
            } else {
                l = l.checked_sub(1)?;
            }
        }
    }

    /// Selects the paragraph of each caret, its line break included; on a
    /// blank line, the paragraph below (or above, at the end). Once a
    /// paragraph is selected, the next one joins the selection.
    pub fn select_paragraph(&mut self) {
        self.each_move(|b| {
            let s = b.selection;
            let (line, column) = b.position_of(s.head);
            if s.head > s.anchor && column == 0 {
                if let Some((_, last)) = b.paragraph_near(line, true) {
                    let end = b.next_line_start(last);
                    b.set_caret(end, true);
                }
                return;
            }
            let near = b
                .paragraph_near(line, true)
                .or_else(|| b.paragraph_near(line, false));
            if let Some((first, last)) = near {
                let (start, end) = (b.rope.line_to_char(first), b.next_line_start(last));
                b.set_caret(start, false);
                b.set_caret(end, true);
            }
        });
    }

    /// Copies the paragraph of the caret below it, a blank line between;
    /// the caret goes to the copy. False on a blank line.
    pub fn duplicate_paragraph(&mut self) -> bool {
        if self.refuse() {
            return false;
        }
        let (line, column) = self.caret_position();
        let Some((first, last)) = self.paragraph_at(line) else {
            return false;
        };
        self.extra.clear();
        let block: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let mut out = block.clone();
        out.push(String::new());
        out.extend(block);
        let at = (line + last - first + 2, column);
        self.rewrite_lines(first, last, &out, at, at);
        true
    }

    /// Deletes the paragraph of the caret with the blank lines after it, so
    /// the next paragraph takes its place; the last one takes the blank
    /// lines before it instead. False on a blank line.
    pub fn delete_paragraph(&mut self) -> bool {
        if self.refuse() {
            return false;
        }
        let (line, _) = self.caret_position();
        let Some((first, last)) = self.paragraph_at(line) else {
            return false;
        };
        self.extra.clear();
        let blank = |l: usize| self.rope.line(l).trim().is_empty();
        let lines = self.rope.len_lines();
        let mut next = last + 1;
        while next < lines && blank(next) {
            next += 1;
        }
        let (start, end) = if next < lines {
            (self.rope.line_to_char(first), self.rope.line_to_char(next))
        } else {
            let mut top = first;
            while top > 0 && blank(top - 1) {
                top -= 1;
            }
            if last + 1 < lines {
                // The text ends with a line break: it stays.
                (
                    self.rope.line_to_char(top),
                    self.rope.line_to_char(last + 1),
                )
            } else {
                let start = match top.checked_sub(1) {
                    Some(l) => self.rope.line_to_char(l) + self.rope.line_len(l),
                    None => 0,
                };
                (start, self.rope.len_chars())
            }
        };
        self.remember(Kind::Other);
        self.rope.remove(start, end);
        self.selection = Selection::caret(start);
        self.preferred_column = None;
        true
    }

    /// Sorts the paragraphs of the selection, or of the whole text, by
    /// their text; the blank lines between them stay where they are.
    /// Paragraphs already in that order are sorted the other way. Returns
    /// whether they moved.
    pub fn sort_paragraphs(&mut self) -> bool {
        self.reorder_paragraphs(|paragraphs| {
            let key = |p: &Vec<String>| p.join("\n");
            let mut sorted = paragraphs.to_vec();
            sorted.sort_by(|a, b| natural_order(&key(a), &key(b)));
            if sorted == paragraphs {
                sorted.sort_by(|a, b| natural_order(&key(b), &key(a)));
            }
            sorted
        })
    }

    /// Sorts the paragraphs of the selection, or of the whole text, from
    /// the shortest to the longest, in characters; the blank lines between
    /// them stay where they are. Paragraphs already in that order go from
    /// the longest to the shortest. Returns whether they moved.
    pub fn sort_paragraphs_by_length(&mut self) -> bool {
        self.reorder_paragraphs(|paragraphs| {
            let size =
                |p: &Vec<String>| p.iter().map(|l| l.chars().count()).sum::<usize>() + p.len();
            let mut sorted = paragraphs.to_vec();
            sorted.sort_by_key(size);
            if sorted == paragraphs {
                sorted.sort_by_key(|p| std::cmp::Reverse(size(p)));
            }
            sorted
        })
    }

    /// Puts the paragraphs of the selection, or of the whole text, the
    /// other way round; the blank lines between them stay where they are.
    /// Returns whether they moved.
    pub fn reverse_paragraphs(&mut self) -> bool {
        self.reorder_paragraphs(|paragraphs| paragraphs.iter().rev().cloned().collect())
    }

    /// Puts the paragraphs of the selection, or of the whole text, in a
    /// random order drawn from `seed`, never the one they were in; the
    /// blank lines between them stay where they are. Returns whether they
    /// moved.
    pub fn shuffle_paragraphs(&mut self, seed: u64) -> bool {
        self.reorder_paragraphs(|paragraphs| {
            let mut out = paragraphs.to_vec();
            if paragraphs.iter().all(|p| *p == paragraphs[0]) {
                return out;
            }
            let mut state = seed | 1;
            while out == paragraphs {
                // Fisher–Yates, drawn with xorshift.
                for i in (1..out.len()).rev() {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    out.swap(i, (state % (i as u64 + 1)) as usize);
                }
            }
            out
        })
    }

    /// Writes the paragraphs of the selection, or of the whole text, in
    /// the order `order` gives them; the blank lines between them stay
    /// where they are. Returns whether they moved.
    fn reorder_paragraphs(
        &mut self,
        order: impl FnOnce(&[Vec<String>]) -> Vec<Vec<String>>,
    ) -> bool {
        if self.refuse() {
            return false;
        }
        let (first, last) = self.lines_to_rework();
        let lines: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        // The paragraphs, and the blank lines as they come, in turn.
        let mut blocks: Vec<(bool, Vec<String>)> = Vec::new();
        for l in lines {
            let text = !l.trim().is_empty();
            match blocks.last_mut() {
                Some((t, b)) if *t == text => b.push(l),
                _ => blocks.push((text, vec![l])),
            }
        }
        let paragraphs: Vec<Vec<String>> = blocks
            .iter()
            .filter(|(t, _)| *t)
            .map(|(_, b)| b.clone())
            .collect();
        if paragraphs.len() < 2 {
            return false;
        }
        let ordered = order(&paragraphs);
        if ordered == paragraphs || ordered.len() != paragraphs.len() {
            return false;
        }
        self.extra.clear();
        let mut next = ordered.into_iter();
        let mut out = Vec::new();
        for (text, block) in blocks {
            if text {
                out.extend(next.next().unwrap_or_default());
            } else {
                out.extend(block);
            }
        }
        self.rewrite_and_select(first, last, &out);
        true
    }

    /// Joins the paragraph of the caret with the next one: the blank lines
    /// between them go. False when there is no paragraph below.
    pub fn merge_paragraphs(&mut self) -> bool {
        if self.refuse() {
            return false;
        }
        let (line, _) = self.caret_position();
        let Some((_, last)) = self.paragraph_at(line) else {
            return false;
        };
        let lines = self.rope.len_lines();
        let Some((next, _)) = (last + 1 < lines)
            .then(|| self.paragraph_near(last + 1, true))
            .flatten()
        else {
            return false;
        };
        self.extra.clear();
        let s = self.selection;
        let start = self.next_line_start(last);
        let end = self.rope.line_to_char(next);
        self.remember(Kind::Other);
        self.rope.remove(start, end);
        self.selection = s;
        self.preferred_column = None;
        true
    }

    /// Swaps the paragraph of the caret with the one above or below; the
    /// blank lines between them stay where they are, the caret goes with its
    /// paragraph. False when there is no paragraph there to swap with.
    pub fn swap_paragraph(&mut self, up: bool) -> bool {
        if self.refuse() {
            return false;
        }
        let (line, _) = self.caret_position();
        let Some((first, last)) = self.paragraph_at(line) else {
            return false;
        };
        let other = if up {
            first
                .checked_sub(1)
                .and_then(|l| self.paragraph_near(l, false))
        } else if last + 1 < self.rope.len_lines() {
            self.paragraph_near(last + 1, true)
        } else {
            None
        };
        let Some((o_first, o_last)) = other else {
            return false;
        };
        self.extra.clear();
        let lines = |a: usize, b: usize| (a..=b).map(|l| self.rope.line(l)).collect::<Vec<_>>();
        let (from, to, top, gap, bottom) = if up {
            (
                o_first,
                last,
                (first, last),
                (o_last + 1, first - 1),
                (o_first, o_last),
            )
        } else {
            (
                first,
                o_last,
                (o_first, o_last),
                (last + 1, o_first - 1),
                (first, last),
            )
        };
        let mut out = lines(top.0, top.1);
        out.extend(lines(gap.0, gap.1));
        out.extend(lines(bottom.0, bottom.1));
        // Where the caret's paragraph starts once swapped.
        let start = if up {
            o_first
        } else {
            first + (o_last - o_first + 1) + (gap.1 + 1 - gap.0)
        };
        let s = self.selection;
        let at = |p: (usize, usize)| {
            if (first..=last).contains(&p.0) {
                (start + p.0 - first, p.1)
            } else {
                p
            }
        };
        let (a, h) = (at(self.position_of(s.anchor)), at(self.position_of(s.head)));
        self.rewrite_lines(from, to, &out, a, h);
        true
    }

    fn paragraph_edge(&self, at: usize, forward: bool) -> usize {
        let blank = |l: usize| self.rope.line(l).trim().is_empty();
        let mut l = self.rope.char_to_line(at);
        if forward {
            let lines = self.rope.len_lines();
            while l < lines && blank(l) {
                l += 1;
            }
            while l < lines && !blank(l) {
                l += 1;
            }
            if l >= lines {
                return self.rope.len_chars();
            }
        } else {
            while l > 0 && blank(l) {
                l -= 1;
            }
            while l > 0 && !blank(l) {
                l -= 1;
            }
        }
        self.rope.line_to_char(l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caret_goes_from_paragraph_to_paragraph() {
        // Lines: 0 "Nora", 1 "Petit", 2 "", 3 "  ", 4 "écrit", 5 "", 6 "fin".
        let mut b = Buffer::new("Nora\nPetit\n\n  \nécrit\n\nfin");
        let line = |b: &Buffer| b.caret_position();
        b.set_caret(2, false);
        b.move_paragraph(true, false);
        assert_eq!(line(&b), (2, 0));
        // Blank lines are passed, spaces only included, then the paragraph.
        b.move_paragraph(true, false);
        assert_eq!(line(&b), (5, 0));
        b.move_paragraph(true, false);
        assert_eq!(b.selection().head, b.text().chars().count());
        b.move_paragraph(false, false);
        assert_eq!(line(&b), (5, 0));
        b.move_paragraph(false, false);
        assert_eq!(line(&b), (3, 0));
        b.move_paragraph(false, false);
        assert_eq!(line(&b), (0, 0));
        // Shift: the selection grows to the paragraph's end, every caret.
        b.move_paragraph(true, true);
        assert_eq!(b.selection().range(), 0..11);
    }

    #[test]
    fn a_paragraph_is_selected_and_swapped_with_its_neighbour() {
        let text = "Nora\nPetit\n\nécrit\nun test\n\n\nfin";
        let mut b = Buffer::new(text);
        b.set_caret(b.position_at(4, 2), false);
        b.select_paragraph();
        assert_eq!(b.selected_text(), "écrit\nun test\n");
        // Again: the next paragraph joins, blank lines in between.
        b.select_paragraph();
        assert_eq!(b.selected_text(), "écrit\nun test\n\n\nfin");
        // On a blank line: the paragraph below.
        b.set_caret(b.position_at(2, 0), false);
        b.select_paragraph();
        assert_eq!(b.selected_text(), "écrit\nun test\n");

        // Up: the caret's paragraph and the one above trade places, the
        // caret with its own; the blank line stays between them.
        b.set_caret(b.position_at(4, 2), false);
        assert!(b.swap_paragraph(true));
        assert_eq!(b.text(), "écrit\nun test\n\nNora\nPetit\n\n\nfin");
        assert_eq!(b.caret_position(), (1, 2));
        assert!(!b.swap_paragraph(true));
        // Down, past two blank lines, to the very end.
        assert!(b.swap_paragraph(false));
        assert!(b.swap_paragraph(false));
        assert_eq!(b.text(), "Nora\nPetit\n\nfin\n\n\nécrit\nun test");
        assert_eq!(b.caret_position(), (7, 2));
        assert!(!b.swap_paragraph(false));
        // One step each: undone in two.
        b.undo();
        b.undo();
        assert_eq!(b.text(), "écrit\nun test\n\nNora\nPetit\n\n\nfin");
        b.set_caret(b.position_at(2, 0), false);
        assert!(!b.swap_paragraph(true));
    }

    #[test]
    fn paragraphs_are_sorted_by_length() {
        let mut b = Buffer::new("a longer one\n\nshort\n\ntwo\nlines here\n");
        assert!(b.sort_paragraphs_by_length());
        assert_eq!(b.text(), "short\n\na longer one\n\ntwo\nlines here\n");
        // Already in that order: the longest first.
        b.set_caret(0, false);
        assert!(b.sort_paragraphs_by_length());
        assert_eq!(b.text(), "two\nlines here\n\na longer one\n\nshort\n");
        // Of the same length: nothing moves.
        let mut c = Buffer::new("ab\n\ncd\n");
        assert!(!c.sort_paragraphs_by_length());
    }

    #[test]
    fn paragraphs_are_reversed_and_shuffled() {
        let mut b = Buffer::new("one\n\ntwo\nmore\n\n\nthree\n");
        assert!(b.reverse_paragraphs());
        assert_eq!(b.text(), "three\n\ntwo\nmore\n\n\none\n");
        b.undo();
        assert_eq!(b.text(), "one\n\ntwo\nmore\n\n\nthree\n");
        // Shuffled: never as they were, the blank lines in place.
        for seed in 1..20 {
            let mut c = Buffer::new("one\n\ntwo\nmore\n\n\nthree\n");
            assert!(c.shuffle_paragraphs(seed));
            let text = c.text();
            assert_ne!(text, "one\n\ntwo\nmore\n\n\nthree\n");
            assert!(text.contains("two\nmore\n"), "a paragraph stays whole");
            let blanks: Vec<bool> = text.lines().map(|l| l.is_empty()).collect();
            assert_eq!(blanks.iter().filter(|b| **b).count(), 3);
        }
        // One paragraph, or the same ones: nothing to move.
        let mut d = Buffer::new("one\ntwo\n");
        assert!(!d.reverse_paragraphs());
        assert!(!d.shuffle_paragraphs(7));
        let mut e = Buffer::new("a\n\na\n");
        assert!(!e.shuffle_paragraphs(7));
    }

    #[test]
    fn paragraphs_are_sorted_and_merged() {
        let mut b = Buffer::new("pear\nnut\n\napple\n\n\nfig\n");
        assert!(b.sort_paragraphs());
        assert_eq!(b.text(), "apple\n\nfig\n\n\npear\nnut\n");
        // Already in order: the other way.
        b.set_caret(0, false);
        assert!(b.sort_paragraphs());
        assert_eq!(b.text(), "pear\nnut\n\nfig\n\n\napple\n");
        // Only the selected paragraphs.
        let start = b.text().find("fig").unwrap();
        b.set_caret(start, false);
        b.set_caret(b.text().len(), true);
        assert!(b.sort_paragraphs());
        assert_eq!(b.text(), "pear\nnut\n\napple\n\n\nfig\n");

        // Merged with the next paragraph, the caret where it was.
        b.set_caret(1, false);
        assert!(b.merge_paragraphs());
        assert_eq!(b.text(), "pear\nnut\napple\n\n\nfig\n");
        assert_eq!(b.caret_position(), (0, 1));
        assert!(b.merge_paragraphs());
        assert_eq!(b.text(), "pear\nnut\napple\nfig\n");
        // Nothing below, nothing on a blank line.
        assert!(!b.merge_paragraphs());
        let mut c = Buffer::new("a\n\nb");
        c.set_caret(2, false);
        assert!(!c.merge_paragraphs());
        assert!(c.sort_paragraphs());
        assert_eq!(c.text(), "b\n\na");
    }

    #[test]
    fn a_paragraph_is_duplicated_and_deleted() {
        let mut b = Buffer::new("Nora\nPetit\n\nécrit\nun test\n\n\nfin");
        b.set_caret(b.position_at(4, 2), false);
        assert!(b.duplicate_paragraph());
        assert_eq!(
            b.text(),
            "Nora\nPetit\n\nécrit\nun test\n\nécrit\nun test\n\n\nfin"
        );
        assert_eq!(b.caret_position(), (7, 2));
        b.undo();
        assert_eq!(b.text(), "Nora\nPetit\n\nécrit\nun test\n\n\nfin");
        // Deleted with the blank lines after it: the next one moves up.
        b.set_caret(b.position_at(3, 1), false);
        assert!(b.delete_paragraph());
        assert_eq!(b.text(), "Nora\nPetit\n\nfin");
        assert_eq!(b.caret_position(), (3, 0));
        // The last paragraph takes the blank lines before it.
        assert!(b.delete_paragraph());
        assert_eq!(b.text(), "Nora\nPetit");
        assert!(b.delete_paragraph());
        assert_eq!(b.text(), "");
        assert!(!b.delete_paragraph());
        b.undo();
        assert_eq!(b.text(), "Nora\nPetit");
        // A final line break is kept.
        let mut b = Buffer::new("Nora\n\nfin\n");
        b.set_caret(b.position_at(2, 1), false);
        assert!(b.delete_paragraph());
        assert_eq!(b.text(), "Nora\n");
        // Nothing on a blank line.
        let mut b = Buffer::new("a\n\nb");
        b.set_caret(b.position_at(1, 0), false);
        assert!(!b.duplicate_paragraph());
        assert!(!b.delete_paragraph());
    }
}
