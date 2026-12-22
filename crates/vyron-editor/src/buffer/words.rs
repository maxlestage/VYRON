//! Words and what surrounds them: transposed, sorted, reversed, in
//! brackets or in a tag; and the numbers, one more or one less.

use super::lines::natural_order;
use super::moves::{Class, class};
use super::*;

impl Buffer {
    /// Adds `by` to the number at each caret, or to the next one on its
    /// line: `9` becomes `10`, `-1` becomes `0`, `007` becomes `008`.
    /// Returns whether a number changed.
    pub fn step_numbers(&mut self, by: i64) -> bool {
        if self.refuse() {
            return false;
        }
        let mut changed = false;
        self.each(false, |b, _| changed |= b.step_number_one(by));
        changed
    }

    fn step_number_one(&mut self, by: i64) -> bool {
        let at = self.selection.range().start;
        let line = self.rope.char_to_line(at);
        let start = self.rope.line_to_char(line);
        let text: Vec<char> = self.rope.line(line).chars().collect();
        let Some((from, to)) = number_near(&text, at - start) else {
            return false;
        };
        let old: String = text[from..to].iter().collect();
        let Some(new) = stepped(&old, by) else {
            return false;
        };
        self.remember(Kind::Other);
        let (from, to) = (start + from, start + to);
        self.rope.remove(from, to);
        self.rope.insert(from, &new);
        let end = from + new.chars().count();
        self.selection = if self.selection.is_empty() {
            Selection::caret(end)
        } else {
            Selection {
                anchor: from,
                head: end,
            }
        };
        self.preferred_column = None;
        true
    }

    /// The words of each selection, or of the line of each caret, sorted in
    /// natural order, and the other way when they already are. Between
    /// commas, each item is a word (`New York, Lyon`); the spaces and the
    /// line breaks between them stay where they are.
    pub fn sort_words(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.sort_words_one());
    }

    fn sort_words_one(&mut self) {
        if self.selection.is_empty() {
            let l = self.rope.char_to_line(self.selection.head);
            let start = self.rope.line_to_char(l);
            let line = self.rope.line(l);
            let indent = line.chars().take_while(|c| c.is_whitespace()).count();
            let len = line.trim_end().chars().count();
            if len <= indent {
                return;
            }
            self.selection = Selection {
                anchor: start + indent,
                head: start + len,
            };
        }
        let r = self.selection.range();
        let text = self.rope.slice(r.start, r.end);
        if let Some(new) = sorted_words(&text)
            && new != text
        {
            self.put_in_selection(&new);
        }
    }

    /// Writes each selection, or the word of each caret, backwards:
    /// `Nora` becomes `aroN`.
    pub fn reverse_text(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(reversed));
    }

    /// Takes away the closest brackets or quotes around each caret or
    /// selection and keeps what they hold: `f((a| + b))` gives
    /// `f(a| + b)`, `"Nora|"` gives `Nora|`. Returns how many pairs went.
    pub fn remove_brackets(&mut self) -> usize {
        if self.refuse() {
            return 0;
        }
        let mut removed = 0;
        self.each(false, |b, _| {
            let text: Vec<char> = b.rope.chunks().flat_map(str::chars).collect();
            let Some(r) = crate::grow::enclosing(&text, b.selection.range()) else {
                return;
            };
            b.remember(Kind::Other);
            b.rope.remove(r.end - 1, r.end);
            b.rope.remove(r.start, r.start + 1);
            let moved = |p: usize| p - usize::from(p > r.start) - usize::from(p >= r.end);
            b.selection = Selection {
                anchor: moved(b.selection.anchor),
                head: moved(b.selection.head),
            };
            removed += 1;
        });
        removed
    }

    /// Wraps each selection in a tag: `<tag>` before it, `</tag>` after,
    /// with both names selected to type another one. A selection within a
    /// line is wrapped where it is; a caret, or a selection of several
    /// lines, has its whole lines wrapped, the tags on lines of their own
    /// and the lines one level deeper. Returns how many were wrapped.
    pub fn wrap_with_tag(&mut self, tag: &str) -> usize {
        if self.refuse() || tag.is_empty() {
            return 0;
        }
        let unit = self.indent_unit();
        let n = tag.chars().count();
        // Each edit: its range, its new text, where the two names start in
        // it, and whether it holds the main selection.
        let mut edits: Vec<(Range<usize>, String, [usize; 2], bool)> = Vec::new();
        for (s, main) in self.tagged() {
            let r = s.range();
            let (first, _) = self.position_of(r.start);
            let (mut last, end_column) = self.position_of(r.end);
            let edit = if !s.is_empty() && first == last {
                let inner = self.rope.slice(r.start, r.end);
                let out = format!("<{tag}>{inner}</{tag}>");
                let closing = 2 + n + inner.chars().count() + 2;
                (r, out, [1, closing], main)
            } else {
                if last > first && end_column == 0 {
                    last -= 1;
                }
                let lines: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
                let indent: String = lines[0]
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                let mut out = format!("{indent}<{tag}>\n");
                for line in &lines {
                    if !line.trim().is_empty() {
                        out.push_str(&unit);
                        out.push_str(line);
                    }
                    out.push('\n');
                }
                let closing = out.chars().count() + indent.chars().count() + 2;
                out.push_str(&format!("{indent}</{tag}>"));
                let start = self.rope.line_to_char(first);
                let end = self.position_at(last, usize::MAX);
                (start..end, out, [indent.chars().count() + 1, closing], main)
            };
            // Two carets on the same lines: wrapped once.
            if edits.last().is_some_and(|e| edit.0.start < e.0.end) {
                if main && let Some(last) = edits.last_mut() {
                    last.3 = true;
                }
                continue;
            }
            edits.push(edit);
        }
        if edits.is_empty() {
            return 0;
        }
        self.remember(Kind::Other);
        let count = edits.len();
        let mut done: Vec<(Selection, bool)> = Vec::new();
        for (r, out, names, main) in edits.into_iter().rev() {
            let delta = out.chars().count() as isize - r.len() as isize;
            for (d, _) in &mut done {
                d.anchor = (d.anchor as isize + delta) as usize;
                d.head = (d.head as isize + delta) as usize;
            }
            self.rope.remove(r.start, r.end);
            self.rope.insert(r.start, &out);
            for (k, at) in names.into_iter().enumerate() {
                let at = r.start + at;
                done.push((
                    Selection {
                        anchor: at,
                        head: at + n,
                    },
                    main && k == 0,
                ));
            }
        }
        self.extra.clear();
        self.set_tagged(done);
        self.preferred_column = None;
        count
    }

    /// Swaps the characters on each side of each caret, which moves on by
    /// one: `ab|c` gives `acb|`. At the end of a line, the last two swap.
    pub fn transpose_characters(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.transpose_one());
    }

    /// Whether a character of the text is part of a word (letters,
    /// digits, the underscore).
    fn is_word_char(&self, at: usize) -> bool {
        self.rope
            .char_at(at)
            .is_some_and(|c| class(c) == Class::Word)
    }

    /// Swaps the word of each caret with the one after it, the caret then
    /// standing after the pair, so that asking again walks on. A caret
    /// between words takes the two that follow it.
    pub fn transpose_words(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.transpose_words_one());
    }

    fn transpose_words_one(&mut self) {
        if !self.selection.is_empty() {
            return;
        }
        let len = self.rope.len_chars();
        let at = self.selection.head;
        // The first word: the one the caret is in or just after, else the
        // next one to the right.
        let (s1, e1) = if at > 0 && self.is_word_char(at - 1) {
            let mut s = at;
            while s > 0 && self.is_word_char(s - 1) {
                s -= 1;
            }
            let mut e = at;
            while e < len && self.is_word_char(e) {
                e += 1;
            }
            (s, e)
        } else {
            let mut s = at;
            while s < len && !self.is_word_char(s) {
                s += 1;
            }
            if s >= len {
                return;
            }
            let mut e = s;
            while e < len && self.is_word_char(e) {
                e += 1;
            }
            (s, e)
        };
        // The next word, after the gap.
        let mut s2 = e1;
        while s2 < len && !self.is_word_char(s2) {
            s2 += 1;
        }
        if s2 >= len {
            return;
        }
        let mut e2 = s2;
        while e2 < len && self.is_word_char(e2) {
            e2 += 1;
        }
        let w1 = self.rope.slice(s1, e1);
        let gap = self.rope.slice(e1, s2);
        let w2 = self.rope.slice(s2, e2);
        let swapped = format!("{w2}{gap}{w1}");
        self.remember(Kind::Other);
        self.selection = Selection {
            anchor: s1,
            head: e2,
        };
        self.replace_selection(&swapped);
    }

    fn transpose_one(&mut self) {
        if !self.selection.is_empty() {
            return;
        }
        let at = self.selection.head;
        let (line, column) = self.position_of(at);
        let len = self.rope.line_len(line);
        if len < 2 || column == 0 {
            return;
        }
        let first = if column >= len { at - 2 } else { at - 1 };
        let (Some(a), Some(b)) = (self.rope.char_at(first), self.rope.char_at(first + 1)) else {
            return;
        };
        self.remember(Kind::Other);
        self.selection = Selection {
            anchor: first,
            head: first + 2,
        };
        self.replace_selection(&format!("{b}{a}"));
    }
}

/// A text written backwards, character by character.
fn reversed(text: &str) -> String {
    text.chars().rev().collect()
}

/// The words of a text sorted in natural order, or the other way when they
/// already are; the separators stay in place. With a comma, the items
/// between the commas are the words, their spaces around them kept. None
/// with fewer than two words.
fn sorted_words(text: &str) -> Option<String> {
    // The words, and the text around each of them: before the first, then
    // after each one.
    let mut words: Vec<String> = Vec::new();
    let mut gaps: Vec<String> = Vec::new();
    if text.contains(',') {
        let mut glue = String::new();
        for (i, item) in text.split(',').enumerate() {
            if i > 0 {
                glue.push(',');
            }
            let core = item.trim();
            if core.is_empty() {
                glue.push_str(item);
                continue;
            }
            let lead = item.len() - item.trim_start().len();
            glue.push_str(&item[..lead]);
            gaps.push(std::mem::take(&mut glue));
            words.push(core.to_owned());
            glue.push_str(&item[lead + core.len()..]);
        }
        gaps.push(glue);
    } else {
        let mut gap = String::new();
        let mut word = String::new();
        for c in text.chars() {
            if c.is_whitespace() {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                gap.push(c);
            } else {
                if word.is_empty() {
                    gaps.push(std::mem::take(&mut gap));
                }
                word.push(c);
            }
        }
        if !word.is_empty() {
            words.push(word);
        }
        gaps.push(gap);
    }
    if words.len() < 2 {
        return None;
    }
    if words.is_sorted_by(|a, b| natural_order(a, b).is_le()) {
        words.sort_by(|a, b| natural_order(b, a));
    } else {
        words.sort_by(|a, b| natural_order(a, b));
    }
    let mut out = gaps[0].clone();
    for (word, gap) in words.iter().zip(&gaps[1..]) {
        out.push_str(word);
        out.push_str(gap);
    }
    Some(out)
}

/// Each name of a text written again by `join`, from its words; the
/// underscores around a name (`_private`, `__init__`) and all else stay.
/// The number at `at` in a line (or just before it, or the first after
/// it), with its sign: where it starts and ends.
fn number_near(line: &[char], at: usize) -> Option<(usize, usize)> {
    let digit = |i: usize| line.get(i).is_some_and(char::is_ascii_digit);
    let mut from = if digit(at) {
        at
    } else if at > 0 && digit(at - 1) {
        at - 1
    } else {
        (at..line.len()).find(|&i| digit(i))?
    };
    while from > 0 && digit(from - 1) {
        from -= 1;
    }
    let mut to = from;
    while digit(to) {
        to += 1;
    }
    // `-1` and `= -1`, but not the `-` of `a-1` or of `f(x)-1`.
    if from > 0 && line[from - 1] == '-' {
        let before = from.checked_sub(2).map(|i| line[i]);
        if !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | ')' | ']')) {
            from -= 1;
        }
    }
    Some((from, to))
}

/// A number plus `by`, as wide as it was when it starts with zeros.
fn stepped(old: &str, by: i64) -> Option<String> {
    let (negative, digits) = match old.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, old),
    };
    let value: i128 = digits.parse().ok()?;
    let value = if negative { -value } else { value };
    let new = value.checked_add(i128::from(by))?;
    let width = if digits.len() > 1 && digits.starts_with('0') {
        digits.len()
    } else {
        0
    };
    let sign = if new < 0 { "-" } else { "" };
    Some(format!("{sign}{:0width$}", new.unsigned_abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show, show_all, with_caret, with_carets};

    #[test]
    fn removes_the_brackets_around_the_caret() {
        let mut b = with_caret("f((a| + b));");
        assert_eq!(b.remove_brackets(), 1);
        assert_eq!(show(&b), "f(a| + b);");
        b.remove_brackets();
        assert_eq!(show(&b), "fa| + b;");
        // Nothing around: nothing.
        assert_eq!(b.remove_brackets(), 0);
        // Quotes, a selection, brackets over lines, at the inside edges.
        let mut b = with_caret("say(\"Nora Petit|\")");
        b.remove_brackets();
        assert_eq!(show(&b), "say(Nora Petit|)");
        let mut b = with_caret("x = [1, |2]");
        b.select(5, 9);
        b.remove_brackets();
        // The selection stays on what it held: `[` and `]` show it.
        assert_eq!(show(&b), "x = [1, 2]");
        assert_eq!(b.text(), "x = 1, 2");
        let mut b = with_caret("if a {\n    go();|\n}");
        b.remove_brackets();
        assert_eq!(b.text(), "if a \n    go();\n");
        // Each caret on its own, one step of undo.
        let mut b = with_carets("[a|] (b|)");
        assert_eq!(b.remove_brackets(), 2);
        assert_eq!(b.text(), "a b");
        b.undo();
        assert_eq!(b.text(), "[a] (b)");
    }

    #[test]
    fn wraps_with_a_tag() {
        // Within a line: where it is, both names selected.
        let mut b = with_caret("<p>Bonjour Nora|</p>");
        b.select(11, 15);
        assert_eq!(b.wrap_with_tag("div"), 1);
        assert_eq!(b.text(), "<p>Bonjour <div>Nora</div></p>");
        let names: Vec<String> = b
            .selections()
            .iter()
            .map(|s| b.rope().slice(s.range().start, s.range().end))
            .collect();
        assert_eq!(names, ["div", "div"]);
        // Typing changes both.
        b.insert("strong");
        assert_eq!(b.text(), "<p>Bonjour <strong>Nora</strong></p>");
        b.undo();
        b.undo();
        assert_eq!(b.text(), "<p>Bonjour Nora</p>");
        // A caret: its line, one level deeper, the tags on their own lines.
        let mut b = with_caret("<ul>\n    <li>Un|</li>\n</ul>");
        b.wrap_with_tag("div");
        assert_eq!(
            b.text(),
            "<ul>\n    <div>\n        <li>Un</li>\n    </div>\n</ul>"
        );
        assert_eq!(b.caret_count(), 2);
        // Lines selected down to the start of the next one; blank lines stay blank.
        let mut b = with_caret("|a\n\nb\nc");
        b.select(0, 5);
        b.wrap_with_tag("section");
        assert_eq!(b.text(), "<section>\n    a\n\n    b\n</section>\nc");
    }

    #[test]
    fn numbers_go_up_and_down_at_every_caret() {
        let mut b = with_caret("width: |9px; at -1");
        assert!(b.step_numbers(1));
        assert_eq!(show(&b), "width: 10|px; at -1");
        // The next number of the line, with its sign.
        b.set_caret(12, false);
        assert!(b.step_numbers(1));
        assert_eq!(b.text(), "width: 10px; at 0");
        assert!(b.step_numbers(-5));
        assert_eq!(b.text(), "width: 10px; at -5");
        // Zeros in front keep the width; a minus between names is not a sign.
        let mut b = with_carets("id |007\nv|a-1\nnone|");
        assert!(b.step_numbers(1));
        assert_eq!(show_all(&b), "id 008|\nva-2|\nnone|");
        b.undo();
        assert_eq!(b.text(), "id 007\nva-1\nnone");
        // Nothing to count: nothing changes.
        let mut b = with_caret("no number| here");
        assert!(!b.step_numbers(1));
        assert_eq!(stepped("170141183460469231731687303715884105727", 1), None);
    }

    #[test]
    fn words_are_sorted_with_their_separators_in_place() {
        assert_eq!(sorted_words("pear apple  fig").unwrap(), "apple fig  pear");
        assert_eq!(sorted_words("apple fig pear").unwrap(), "pear fig apple");
        assert_eq!(
            sorted_words("Lyon, New York,Paris , Brest,").unwrap(),
            "Brest, Lyon,New York , Paris,"
        );
        assert_eq!(
            sorted_words("file10 file2 File1").unwrap(),
            "File1 file2 file10"
        );
        assert_eq!(sorted_words("alone"), None);
        assert_eq!(sorted_words("one,"), None);
        // Without a selection: the line of the caret, its indentation kept.
        let mut b = Buffer::new("x\n    gamma beta alpha  \ny\n");
        b.set_caret(4, false);
        b.sort_words();
        assert_eq!(b.text(), "x\n    alpha beta gamma  \ny\n");
        b.undo();
        assert_eq!(b.text(), "x\n    gamma beta alpha  \ny\n");
        // A blank line: nothing to do.
        let mut c = Buffer::new("\n  \n");
        c.set_caret(1, false);
        c.sort_words();
        assert_eq!(c.text(), "\n  \n");
    }

    #[test]
    fn text_is_reversed_in_the_selection_or_the_word() {
        let mut b = Buffer::new("Nora Petit");
        b.select(5, 10);
        b.reverse_text();
        assert_eq!(b.text(), "Nora titeP");
        // Nothing selected: the word of the caret.
        b.set_caret(2, false);
        b.reverse_text();
        assert_eq!(b.text(), "aroN titeP");
        b.undo();
        assert_eq!(b.text(), "Nora titeP");
    }

    #[test]
    fn words_are_transposed_and_the_caret_walks_on() {
        let mut b = Buffer::new("alpha beta gamma");
        // The caret inside the first word swaps it with the next.
        b.set_caret(2, false);
        b.transpose_words();
        assert_eq!(b.text(), "beta alpha gamma");
        // The caret now stands after the moved pair; again walks on.
        b.transpose_words();
        assert_eq!(b.text(), "beta gamma alpha");
        b.undo();
        assert_eq!(b.text(), "beta alpha gamma");
        // Punctuation between the words is left where it is.
        let mut c = Buffer::new("one, two");
        c.set_caret(0, false);
        c.transpose_words();
        assert_eq!(c.text(), "two, one");
        // No word after: nothing happens.
        let mut d = Buffer::new("last");
        d.set_caret(4, false);
        d.transpose_words();
        assert_eq!(d.text(), "last");
    }
}
