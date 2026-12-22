//! Whole lines: duplicated, moved, sorted, joined, numbered, cleaned.

use super::*;

/// The order of people: letters without minding their case, numbers by
/// their value (`file2` before `file10`), then the exact text.
pub fn natural_order(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(c);
                        it.next();
                    }
                    n
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (m0, n0) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let order = m0.len().cmp(&n0.len()).then_with(|| m0.cmp(n0));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                let order = c.to_lowercase().cmp(d.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The first number of a line, with its sign and decimals, as a value: a
/// minus right before the digits counts only at the start of a word, so
/// that `item-3` reads 3 and `x = -3` reads −3. `None` for a line with no
/// digit, which then sorts after the numbered ones.
fn first_number(line: &str) -> Option<f64> {
    let cs: Vec<char> = line.chars().collect();
    let n = cs.len();
    let mut i = 0;
    while i < n {
        if cs[i].is_ascii_digit() {
            let mut start = i;
            if start > 0 && cs[start - 1] == '-' && (start == 1 || cs[start - 2].is_whitespace()) {
                start -= 1;
            }
            let mut end = i;
            while end < n && cs[end].is_ascii_digit() {
                end += 1;
            }
            if end + 1 < n && cs[end] == '.' && cs[end + 1].is_ascii_digit() {
                end += 1;
                while end < n && cs[end].is_ascii_digit() {
                    end += 1;
                }
            }
            return cs[start..end].iter().collect::<String>().parse().ok();
        }
        i += 1;
    }
    None
}

impl Buffer {
    /// Where the line after `line` starts, or the end of the text.
    pub(super) fn next_line_start(&self, line: usize) -> usize {
        if line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(line + 1)
        } else {
            self.rope.len_chars()
        }
    }

    /// Writes `lines` in place of the lines `first..=last`, as one step, and
    /// puts the selection at the given lines and columns.
    pub(super) fn rewrite_lines(
        &mut self,
        first: usize,
        last: usize,
        lines: &[String],
        anchor: (usize, usize),
        head: (usize, usize),
    ) {
        self.remember(Kind::Other);
        let start = self.rope.line_to_char(first);
        let end = self.rope.line_to_char(last) + self.rope.line_len(last);
        self.rope.remove(start, end);
        self.rope.insert(start, &lines.join("\n"));
        self.selection = Selection {
            anchor: self.position_at(anchor.0, anchor.1),
            head: self.position_at(head.0, head.1),
        };
        self.preferred_column = None;
    }

    /// Copies the selected lines below them; the selection follows the copy.
    pub(super) fn duplicate_lines_one(&mut self) {
        let (first, last) = self.selected_lines();
        let block: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let mut out = block.clone();
        out.extend(block);
        let n = last - first + 1;
        let s = self.selection;
        let (a, h) = (self.position_of(s.anchor), self.position_of(s.head));
        self.rewrite_lines(first, last, &out, (a.0 + n, a.1), (h.0 + n, h.1));
    }

    /// The lines an edit of lines works on: those of the selection, or the
    /// whole text for a single caret with nothing selected.
    pub(super) fn lines_to_rework(&self) -> (usize, usize) {
        if self.selection.is_empty() && self.batch.is_none() {
            // The empty line after the last line break is not a line of
            // the text: sorted, it would climb to the top.
            let mut last = self.rope.len_lines() - 1;
            if last > 0 && self.rope.line_len(last) == 0 {
                last -= 1;
            }
            (0, last)
        } else {
            self.selected_lines()
        }
    }

    /// Writes lines in place of `first..=last`, and selects them.
    pub(super) fn rewrite_and_select(&mut self, first: usize, last: usize, out: &[String]) {
        let end = (
            first + out.len().max(1) - 1,
            out.last().map_or(0, |l| l.chars().count()),
        );
        self.rewrite_lines(first, last, out, (first, 0), end);
    }

    /// Sorts lines by the first number each one holds, smallest first;
    /// the lines with no number keep their order at the end.
    fn sort_lines_by_number_one(&mut self) {
        let (first, last) = self.lines_to_rework();
        let mut out: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        out.sort_by(|a, b| match (first_number(a), first_number(b)) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => natural_order(a, b),
        });
        self.rewrite_and_select(first, last, &out);
    }

    /// Sorts lines, case and accents aside first, then as written.
    fn sort_lines_one(&mut self, descending: bool) {
        let (first, last) = self.lines_to_rework();
        let mut out: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        out.sort_by(|a, b| {
            let order = natural_order(a, b);
            if descending { order.reverse() } else { order }
        });
        self.rewrite_and_select(first, last, &out);
    }

    /// Sorts the rows of a table by the column of the caret: numbers by
    /// their value, words without minding their case. With nothing
    /// selected, the first row of a CSV or TSV is its header and stays on
    /// top. Rows already in that order are sorted the other way. Returns
    /// whether they moved.
    fn sort_by_column_one(&mut self) -> bool {
        use crate::columns::{Separator, field, field_at, separator};
        let whole = self.selection.is_empty() && self.batch.is_none();
        let (mut first, last) = self.lines_to_rework();
        let rows: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let sep = separator(&rows);
        let (line, column) = self.position_of(self.selection.head);
        let k = field_at(&self.rope.line(line), sep, column);
        let mut rows = rows;
        if whole && matches!(sep, Separator::Char(_)) && rows.len() > 1 {
            rows.remove(0);
            first += 1;
        }
        let key = |r: &String| field(r, sep, k);
        let mut out = rows.clone();
        out.sort_by(|a, b| natural_order(&key(a), &key(b)));
        if out == rows {
            out.sort_by(|a, b| natural_order(&key(b), &key(a)));
        }
        if out == rows {
            return false;
        }
        self.rewrite_and_select(first, last, &out);
        true
    }

    /// Lines up the columns of the rows, or closes them up again. Returns
    /// whether there were columns.
    fn columns_one(&mut self, align: bool) -> bool {
        let (first, last) = self.lines_to_rework();
        let rows: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let out = if align {
            crate::columns::aligned(&rows)
        } else {
            crate::columns::shrunk(&rows)
        };
        let Some(out) = out else {
            return false;
        };
        if out != rows {
            self.rewrite_and_select(first, last, &out);
        }
        true
    }

    /// The lines to make a table of: the selected lines, else the lines
    /// that are not blank around the caret.
    fn block_to_rework(&self) -> (usize, usize) {
        if !self.selection.is_empty() || self.batch.is_some() {
            return self.selected_lines();
        }
        let at = self.rope.char_to_line(self.selection.head);
        let blank = |l: usize| self.rope.line(l).trim().is_empty();
        let mut first = at;
        while first > 0 && !blank(first - 1) {
            first -= 1;
        }
        let mut last = at;
        while last + 1 < self.rope.len_lines() && !blank(last + 1) {
            last += 1;
        }
        (first, last)
    }

    /// Makes a Markdown table of CSV rows, or CSV of a Markdown table.
    /// Returns whether there was something to convert.
    fn convert_table_one(&mut self, to_markdown: bool) -> bool {
        let (first, last) = self.block_to_rework();
        let rows: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let out = if to_markdown {
            crate::columns::markdown_table(&rows)
        } else {
            crate::columns::csv_of_markdown(&rows)
        };
        let Some(out) = out else {
            return false;
        };
        self.rewrite_and_select(first, last, &out);
        true
    }

    /// Numbers the lines: `1. `, `2. `… after their indentation, or again
    /// when they are numbered already.
    fn number_lines_one(&mut self) {
        let (first, last) = self.lines_to_rework();
        let lines: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let out = crate::columns::numbered(&lines);
        if out != lines {
            self.rewrite_and_select(first, last, &out);
        }
    }

    /// The lines, shortest first (or last); lines as long keep their order.
    fn sort_lines_by_length_one(&mut self, descending: bool) {
        let (first, last) = self.lines_to_rework();
        let mut out: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        out.sort_by(|a, b| {
            let order = a.chars().count().cmp(&b.chars().count());
            if descending { order.reverse() } else { order }
        });
        self.rewrite_and_select(first, last, &out);
    }

    /// The lines, last first.
    /// Puts the lines in an order drawn from `seed`, different from the
    /// one they had when the lines are not all the same.
    fn shuffle_lines_one(&mut self, seed: u64) {
        let (first, last) = self.lines_to_rework();
        let lines: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        if lines.iter().all(|l| *l == lines[0]) {
            return;
        }
        let mut state = seed | 1;
        let mut out = lines.clone();
        while out == lines {
            // Fisher–Yates, drawn with xorshift.
            for i in (1..out.len()).rev() {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                out.swap(i, (state % (i as u64 + 1)) as usize);
            }
        }
        self.rewrite_and_select(first, last, &out);
    }

    fn reverse_lines_one(&mut self) {
        let (first, last) = self.lines_to_rework();
        let out: Vec<String> = (first..=last).rev().map(|l| self.rope.line(l)).collect();
        self.rewrite_and_select(first, last, &out);
    }

    /// Removes the lines already seen above, keeping the order.
    /// Removes the blank lines (empty, or only spaces and tabs) of the
    /// selected lines, or of the whole text.
    fn remove_blank_lines_one(&mut self) {
        let (first, last) = self.lines_to_rework();
        let lines: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let out: Vec<String> = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .cloned()
            .collect();
        if out.len() == lines.len() {
            return;
        }
        self.rewrite_and_select(first, last, &out);
    }

    fn unique_lines_one(&mut self) {
        let (first, last) = self.lines_to_rework();
        let mut seen = std::collections::HashSet::new();
        let out: Vec<String> = (first..=last)
            .map(|l| self.rope.line(l))
            .filter(|l| seen.insert(l.clone()))
            .collect();
        self.rewrite_and_select(first, last, &out);
    }

    /// Joins the selected lines, or the line of the caret with the next one,
    /// with one space; the caret goes where the last two met.
    fn join_lines_one(&mut self) {
        let (first, mut last) = self.selected_lines();
        if first == last {
            if last + 1 >= self.rope.len_lines() {
                return;
            }
            last += 1;
        }
        let mut joined = self.rope.line(first).trim_end().to_owned();
        let mut at = joined.chars().count();
        for l in first + 1..=last {
            let next = self.rope.line(l);
            let next = next.trim();
            at = joined.chars().count();
            if !next.is_empty() && !joined.is_empty() {
                joined.push(' ');
            }
            joined.push_str(next);
        }
        self.rewrite_lines(first, last, &[joined], (first, at), (first, at));
    }

    /// Moves the selected lines one line up or down. Returns whether they moved.
    pub fn move_lines(&mut self, up: bool) -> bool {
        if self.refuse() {
            return false;
        }
        self.extra.clear();
        let (first, last) = self.selected_lines();
        if up && first == 0 || !up && last + 1 >= self.rope.len_lines() {
            return false;
        }
        let block: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let s = self.selection;
        let (a, h) = (self.position_of(s.anchor), self.position_of(s.head));
        if up {
            let mut out = block;
            out.push(self.rope.line(first - 1));
            self.rewrite_lines(first - 1, last, &out, (a.0 - 1, a.1), (h.0 - 1, h.1));
        } else {
            let mut out = vec![self.rope.line(last + 1)];
            out.extend(block);
            self.rewrite_lines(first, last + 1, &out, (a.0 + 1, a.1), (h.0 + 1, h.1));
        }
        true
    }

    /// Removes the selected lines, line breaks included.
    fn delete_lines_one(&mut self) {
        let (first, last) = self.selected_lines();
        let (_, column) = self.caret_position();
        let mut start = self.rope.line_to_char(first);
        let end = self.next_line_start(last);
        if end == self.rope.len_chars() && first > 0 && last + 1 >= self.rope.len_lines() {
            // The last line: take the line break before it instead.
            start -= 1;
        }
        self.remember(Kind::Other);
        self.rope.remove(start, end);
        let line = first.min(self.rope.len_lines() - 1);
        self.selection = Selection::caret(self.position_at(line, column));
        self.preferred_column = None;
    }

    /// Copies the selected lines below them; the selection follows the copy.
    pub fn duplicate_lines(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.duplicate_lines_one());
    }

    /// Copies the selected lines above them (the selection stays on the
    /// copy, above) or below them (it follows the copy, below).
    pub fn copy_lines(&mut self, up: bool) {
        if self.refuse() {
            return;
        }
        if !up {
            return self.duplicate_lines();
        }
        self.each(true, |b, _| {
            let (first, last) = b.selected_lines();
            let block: Vec<String> = (first..=last).map(|l| b.rope.line(l)).collect();
            let mut out = block.clone();
            out.extend(block);
            let s = b.selection;
            let (a, h) = (b.position_of(s.anchor), b.position_of(s.head));
            b.rewrite_lines(first, last, &out, a, h);
        });
    }

    /// A new line below the line of each caret (or above it), whatever the
    /// caret's place in its line: the caret goes there, indented.
    pub fn insert_line(&mut self, above: bool) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            let line = b.rope.char_to_line(b.selection.head);
            if above {
                let indentation: String = b
                    .rope
                    .line(line)
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                let start = b.rope.line_to_char(line);
                b.remember(Kind::Other);
                b.rope.insert(start, &format!("{indentation}\n"));
                b.selection = Selection::caret(start + indentation.chars().count());
                b.preferred_column = None;
            } else {
                let end = b.rope.line_to_char(line) + b.rope.line(line).chars().count();
                b.selection = Selection::caret(end);
                b.newline_one();
            }
        });
    }

    /// The indentation of every line made of spaces only, or of tabs and
    /// the spaces left over; new lines are indented the same way from then
    /// on. Returns how many lines changed.
    pub fn convert_indentation(&mut self, spaces: bool) -> usize {
        if self.refuse() {
            return 0;
        }
        let tab = self.indent.tab_size.max(1);
        let mut edits = Vec::new();
        for l in 0..self.rope.len_lines() {
            let line = self.rope.line(l);
            let lead: Vec<char> = line
                .chars()
                .take_while(|c| matches!(c, ' ' | '\t'))
                .collect();
            if lead.is_empty() {
                continue;
            }
            let mut width = 0;
            for &c in &lead {
                width += if c == '\t' { tab - width % tab } else { 1 };
            }
            let new = if spaces {
                " ".repeat(width)
            } else {
                "\t".repeat(width / tab) + &" ".repeat(width % tab)
            };
            if new.chars().ne(lead.iter().copied()) {
                let start = self.rope.line_to_char(l);
                edits.push((start..start + lead.len(), new));
            }
        }
        self.apply_edits(&edits);
        self.indent.insert_spaces = spaces;
        edits.len()
    }

    /// Removes the selected lines, line breaks included.
    pub fn delete_lines(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.delete_lines_one());
    }

    /// Sorts the selected lines, or every line when nothing is selected.
    pub fn sort_lines(&mut self, descending: bool) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.sort_lines_one(descending));
    }

    /// Sorts the rows of a table by the column of the caret, in the
    /// selection or everywhere; again, the other way. Returns whether the
    /// rows moved.
    pub fn sort_by_column(&mut self) -> bool {
        if self.refuse() {
            return false;
        }
        let mut moved = false;
        self.each(true, |b, _| moved |= b.sort_by_column_one());
        moved
    }

    /// Lines up the columns of a CSV, a TSV or a table, in the selection
    /// or everywhere; with `align` false, closes them up again. Returns
    /// whether there were columns.
    pub fn columns(&mut self, align: bool) -> bool {
        if self.refuse() {
            return false;
        }
        let mut found = false;
        self.each(true, |b, _| found |= b.columns_one(align));
        found
    }

    /// Makes a Markdown table of the selected CSV, TSV or columns, or of
    /// the rows around the caret; with `to_markdown` false, makes CSV of
    /// a Markdown table. Returns whether there was something to convert.
    pub fn convert_table(&mut self, to_markdown: bool) -> bool {
        if self.refuse() {
            return false;
        }
        let mut found = false;
        self.each(true, |b, _| found |= b.convert_table_one(to_markdown));
        found
    }

    /// Numbers the selected lines, or every line, `1. `, `2. `…
    pub fn number_lines(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.number_lines_one());
    }

    /// Sorts the lines by their length, in the selection or everywhere.
    pub fn sort_lines_by_length(&mut self, descending: bool) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.sort_lines_by_length_one(descending));
    }

    /// Sorts the lines by the first number each one holds, in the
    /// selection or everywhere.
    pub fn sort_lines_by_number(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.sort_lines_by_number_one());
    }

    /// Puts the lines in a random order drawn from `seed`, in the selection
    /// or everywhere.
    pub fn shuffle_lines(&mut self, seed: u64) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, k| {
            b.shuffle_lines_one(seed.wrapping_add(k as u64))
        });
    }

    /// Puts the lines in the reverse order, in the selection or everywhere.
    pub fn reverse_lines(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.reverse_lines_one());
    }

    /// Removes the lines seen above them, in the selection or everywhere.
    pub fn unique_lines(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.unique_lines_one());
    }

    /// Joins the selected lines, or the line of each caret with the next.
    pub fn join_lines(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.join_lines_one());
    }

    /// Removes the blank lines of each selection, or of the whole text.
    pub fn remove_blank_lines(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.remove_blank_lines_one());
    }

    /// Collapses the blank lines at the very end of the text to a single
    /// final line break, leaving a text with no final break alone. Returns
    /// whether anything changed.
    pub fn trim_final_newlines(&mut self) -> bool {
        if self.refuse() {
            return false;
        }
        let len = self.rope.len_chars();
        let mut end = len;
        while end > 0 && matches!(self.rope.char_at(end - 1), Some('\n' | '\r')) {
            end -= 1;
        }
        // Keep one line break after the last real content.
        let keep = usize::from(end > 0 && end < len);
        let cut = (end + keep).min(len);
        if cut >= len {
            return false;
        }
        self.extra.clear();
        self.remember(Kind::Other);
        self.rope.remove(cut, len);
        let head = self.selection.head.min(self.rope.len_chars());
        self.selection = Selection::caret(head);
        self.preferred_column = None;
        true
    }

    /// Removes the spaces and tabs at the end of every line; the caret stays
    /// with its text. Returns how many lines changed.
    pub fn trim_trailing_whitespace(&mut self) -> usize {
        if self.refuse() {
            return 0;
        }
        let mut edits = Vec::new();
        for l in 0..self.rope.len_lines() {
            let line = self.rope.line(l);
            let kept = line.trim_end_matches([' ', '\t']).chars().count();
            let len = line.chars().count();
            if kept < len {
                let start = self.rope.line_to_char(l);
                edits.push((start + kept..start + len, String::new()));
            }
        }
        self.apply_edits(&edits);
        edits.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show, with_caret};

    #[test]
    fn indentation_becomes_spaces_or_tabs() {
        let mut b = Buffer::new("fn a() {\n\tif x {\n\t  \ty();\n\t}\n}\n");
        b.indent.tab_size = 4;
        assert_eq!(b.convert_indentation(true), 3);
        assert_eq!(b.text(), "fn a() {\n    if x {\n        y();\n    }\n}\n");
        assert!(b.indent.insert_spaces);
        let mut b = Buffer::new("a\n      b\n    c\n");
        assert_eq!(b.convert_indentation(false), 2);
        assert_eq!(b.text(), "a\n\t  b\n\tc\n");
        assert!(!b.indent.insert_spaces);
        b.undo();
        assert_eq!(b.text(), "a\n      b\n    c\n");
    }

    #[test]
    fn duplicates_moves_and_deletes_lines() {
        let mut b = with_caret("a\nb|\nc");
        b.duplicate_lines();
        assert_eq!(show(&b), "a\nb\nb|\nc");
        let mut b = with_caret("a\nb|\nc");
        assert!(b.move_lines(true));
        assert_eq!(show(&b), "b|\na\nc");
        assert!(!b.move_lines(true), "already at the top");
        assert!(b.move_lines(false));
        assert!(b.move_lines(false));
        assert_eq!(show(&b), "a\nc\nb|");
        assert!(!b.move_lines(false));
        b.delete_lines();
        assert_eq!(show(&b), "a\nc|");
        // The caret keeps its column, as far as the line goes.
        let mut b = with_caret("a|\nbc");
        b.delete_lines();
        assert_eq!(show(&b), "b|c");
        b.undo();
        assert_eq!(b.text(), "a\nbc");
    }

    #[test]
    fn sorts_and_cleans_lines() {
        // Nothing selected: every line.
        let mut b = with_caret("pear\nApple|\nbanana\napple");
        b.sort_lines(false);
        assert_eq!(b.text(), "Apple\napple\nbanana\npear");
        b.sort_lines(true);
        assert_eq!(b.text(), "pear\nbanana\napple\nApple");
        b.undo();
        assert_eq!(b.text(), "Apple\napple\nbanana\npear");
        // Only the selected lines.
        let mut b = Buffer::new("z\nc\nb\na");
        b.select(2, 7);
        b.sort_lines(false);
        assert_eq!(show(&b), "z\n[a\nb\nc]");
        let mut b = with_caret("a|\nb\na\nc\nb");
        b.unique_lines();
        assert_eq!(b.text(), "a\nb\nc");
        // Blank lines removed, spaces and tabs included; the last line
        // break stays.
        let mut b = with_caret("a|\n\n  \nb\n\t\nc\n");
        b.remove_blank_lines();
        assert_eq!(b.text(), "a\nb\nc\n");
        b.undo();
        assert_eq!(b.text(), "a\n\n  \nb\n\t\nc\n");
        // Only in the selected lines.
        let mut b = Buffer::new("a\n\nb\n\nc");
        b.select(0, 3);
        b.remove_blank_lines();
        assert_eq!(b.text(), "a\nb\n\nc");
        // The case inverted, in the selection or the word of the caret.
        let mut b = Buffer::new("Nora Petit, ÉTÉ");
        b.select(0, 10);
        b.swap_case();
        assert_eq!(show(&b), "[nORA pETIT], ÉTÉ");
        let mut b = with_caret("say ÉTÉ|");
        b.swap_case();
        assert_eq!(b.text(), "say été");
        // Numbers by their value.
        let mut b = with_caret("file10|\nfile2\nFile1\nfile02b\nnote");
        b.sort_lines(false);
        assert_eq!(b.text(), "File1\nfile2\nfile02b\nfile10\nnote");
        b.sort_lines_by_length(false);
        assert_eq!(b.text(), "note\nFile1\nfile2\nfile10\nfile02b");
        b.sort_lines_by_length(true);
        assert_eq!(b.text(), "file02b\nfile10\nFile1\nfile2\nnote");
        b.reverse_lines();
        assert_eq!(b.text(), "note\nfile2\nFile1\nfile10\nfile02b");
        // The final line break stays at the end.
        let mut b = with_caret("b|\na\n");
        b.sort_lines(false);
        assert_eq!(b.text(), "a\nb\n");
    }

    #[test]
    fn sorts_by_the_column_of_the_caret() {
        // The caret in the age: the header stays, ages by their value.
        let mut b = with_caret("nom,ville,âge\nNora,Lyon,34\nLéa,Paris,9|\nZoé,Nantes,120\n");
        assert!(b.sort_by_column());
        assert_eq!(
            b.text(),
            "nom,ville,âge\nLéa,Paris,9\nNora,Lyon,34\nZoé,Nantes,120\n"
        );
        // Again: the other way.
        b.set_caret(b.text().find("34").unwrap(), false);
        b.sort_by_column();
        assert_eq!(
            b.text(),
            "nom,ville,âge\nZoé,Nantes,120\nNora,Lyon,34\nLéa,Paris,9\n"
        );
        // By the town, in a selection of rows lined up with spaces: the
        // caret at the end of the selection, in the second column.
        let mut b = with_caret("Nora  Lyon\nLéa   Paris\nZoé   Annecy|");
        let all = b.text().chars().count();
        b.select(0, all);
        b.sort_by_column();
        assert_eq!(b.text(), "Zoé   Annecy\nNora  Lyon\nLéa   Paris");
    }

    #[test]
    fn numbers_lines() {
        let mut b = with_caret("Lait\nPain|\n");
        b.number_lines();
        assert_eq!(b.text(), "1. Lait\n2. Pain\n");
        b.undo();
        assert_eq!(b.text(), "Lait\nPain\n");
    }

    #[test]
    fn title_case_lines_copied_up_and_new_lines() {
        let mut b = Buffer::new("l'été DE nora petit");
        b.select_all();
        b.title_case();
        assert_eq!(show(&b), "[L'été De Nora Petit]");
        let mut b = with_caret("a\n  b|c\nd");
        b.copy_lines(true);
        assert_eq!(
            show(&b),
            "a\n  b|c\n  bc\nd",
            "the caret stays on the copy above"
        );
        b.copy_lines(false);
        assert_eq!(show(&b), "a\n  bc\n  b|c\n  bc\nd");
        let mut b = with_caret("fn a() {\n    x|y\n}");
        b.insert_line(false);
        assert_eq!(show(&b), "fn a() {\n    xy\n    |\n}");
        let mut b = with_caret("fn a() {\n    x|y\n}");
        b.insert_line(true);
        assert_eq!(show(&b), "fn a() {\n    |\n    xy\n}");
        b.undo();
        assert_eq!(b.text(), "fn a() {\n    xy\n}");
    }

    #[test]
    fn shuffles_lines() {
        let text = "a\nb\nc\nd\ne\n";
        for seed in 0..50 {
            let mut b = with_caret(&format!("|{text}"));
            b.shuffle_lines(seed);
            let shuffled = b.text();
            assert_ne!(shuffled, text, "seed {seed}");
            assert!(shuffled.ends_with('\n'));
            let mut got: Vec<&str> = shuffled.lines().collect();
            got.sort();
            assert_eq!(got, ["a", "b", "c", "d", "e"]);
        }
        // Lines all the same: nothing to do.
        let mut b = with_caret("x\nx|");
        b.shuffle_lines(7);
        assert_eq!(b.text(), "x\nx");
    }

    #[test]
    fn joins_lines() {
        let mut b = with_caret("let a =|\n    1 +\n    2;\nnext");
        b.join_lines();
        assert_eq!(show(&b), "let a =| 1 +\n    2;\nnext");
        let mut b = Buffer::new("a\n  b\n\n  c\nd");
        b.select(0, 9);
        b.join_lines();
        assert_eq!(show(&b), "a b| c\nd");
        let mut b = with_caret("last|");
        b.join_lines();
        assert_eq!(b.text(), "last", "nothing below");
    }

    #[test]
    fn trims_the_ends_of_lines() {
        let mut b = with_caret("a  \n\tb|\t\nc");
        assert_eq!(b.trim_trailing_whitespace(), 2);
        assert_eq!(show(&b), "a\n\tb|\nc");
        assert_eq!(Buffer::new("x\ny").trim_trailing_whitespace(), 0);
    }

    #[test]
    fn the_first_number_of_a_line() {
        assert_eq!(first_number("item 10"), Some(10.0));
        assert_eq!(first_number("v1.2.3"), Some(1.2));
        assert_eq!(first_number("x = -3 end"), Some(-3.0));
        assert_eq!(first_number("item-3"), Some(3.0));
        assert_eq!(first_number("nothing here"), None);
        assert_eq!(first_number("-0.5 then 9"), Some(-0.5));
    }

    #[test]
    fn lines_are_sorted_by_their_first_number() {
        let mut b = Buffer::new("item 10\nitem 2\nnote\nitem 1\n");
        b.select_all();
        b.sort_lines_by_number();
        assert_eq!(b.text(), "item 1\nitem 2\nitem 10\nnote\n");
        b.undo();
        assert_eq!(b.text(), "item 10\nitem 2\nnote\nitem 1\n");
    }

    #[test]
    fn the_blank_lines_at_the_end_are_cleaned() {
        let mut b = Buffer::new("a\nb\n\n\n\n");
        assert!(b.trim_final_newlines());
        assert_eq!(b.text(), "a\nb\n");
        // Already clean: nothing changes.
        assert!(!b.trim_final_newlines());
        // No final line break: left alone.
        let mut c = Buffer::new("a\nb");
        assert!(!c.trim_final_newlines());
        assert_eq!(c.text(), "a\nb");
        // Only blank lines: emptied.
        let mut d = Buffer::new("\n\n\n");
        assert!(d.trim_final_newlines());
        assert_eq!(d.text(), "");
    }
}
