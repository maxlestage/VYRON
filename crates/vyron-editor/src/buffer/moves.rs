//! Moving the carets, and selecting: characters, words, lines.

use super::*;

/// The kind of a character, to move and select by words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    Space,
    Word,
    Punctuation,
}

pub(super) fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punctuation
    }
}

impl Buffer {
    fn move_to(&mut self, at: usize, extend: bool) {
        let at = at.min(self.rope.len_chars());
        self.selection = if extend {
            Selection {
                anchor: self.selection.anchor,
                head: at,
            }
        } else {
            Selection::caret(at)
        };
        self.last = Kind::Other;
    }

    /// Puts the caret at a position, or extends the selection to it.
    pub fn set_caret(&mut self, at: usize, extend: bool) {
        self.extra.clear();
        self.move_to(at, extend);
        self.preferred_column = None;
    }

    /// Selects from `anchor` to `head`.
    pub fn select(&mut self, anchor: usize, head: usize) {
        self.extra.clear();
        let end = self.rope.len_chars();
        self.selection = Selection {
            anchor: anchor.min(end),
            head: head.min(end),
        };
        self.preferred_column = None;
        self.last = Kind::Other;
    }

    /// Selects the whole text.
    pub fn select_all(&mut self) {
        self.select(0, self.rope.len_chars());
    }

    /// Moves one character, or one word, to the left.
    fn move_left_one(&mut self, extend: bool, word: bool) {
        let s = self.selection;
        let at = if !extend && !s.is_empty() && !word {
            s.range().start
        } else if word {
            self.word_start_before(s.head)
        } else {
            s.head.saturating_sub(1)
        };
        self.set_caret(at, extend);
    }

    /// Moves one character, or one word, to the right.
    fn move_right_one(&mut self, extend: bool, word: bool) {
        let s = self.selection;
        let at = if !extend && !s.is_empty() && !word {
            s.range().end
        } else if word {
            self.word_end_after(s.head)
        } else {
            s.head + 1
        };
        self.set_caret(at, extend);
    }

    /// Moves up `lines` lines, keeping the column.
    fn move_up_one(&mut self, extend: bool, lines: usize) {
        let (line, column) = self.caret_position();
        let column = *self.preferred_column.get_or_insert(column);
        let at = if line == 0 {
            0
        } else {
            self.position_at(line.saturating_sub(lines), column)
        };
        self.move_to(at, extend);
    }

    /// Moves down `lines` lines, keeping the column.
    fn move_down_one(&mut self, extend: bool, lines: usize) {
        let (line, column) = self.caret_position();
        let column = *self.preferred_column.get_or_insert(column);
        let last = self.rope.len_lines() - 1;
        let at = if line == last {
            self.rope.len_chars()
        } else {
            self.position_at((line + lines).min(last), column)
        };
        self.move_to(at, extend);
    }

    /// Home: the first character that is not a space, then the start of the line.
    fn move_line_start_one(&mut self, extend: bool) {
        let (line, column) = self.caret_position();
        let indent = self
            .rope
            .line(line)
            .chars()
            .take_while(|c| c.is_whitespace())
            .count();
        let target = if column == indent { 0 } else { indent };
        self.set_caret(self.rope.line_to_char(line) + target, extend);
    }

    /// End: the end of the line.
    fn move_line_end_one(&mut self, extend: bool) {
        let (line, _) = self.caret_position();
        self.set_caret(
            self.rope.line_to_char(line) + self.rope.line_len(line),
            extend,
        );
    }

    /// The start of the text.
    pub fn move_doc_start(&mut self, extend: bool) {
        self.set_caret(0, extend);
    }

    /// The end of the text.
    pub fn move_doc_end(&mut self, extend: bool) {
        self.set_caret(self.rope.len_chars(), extend);
    }

    pub(super) fn word_start_before(&self, at: usize) -> usize {
        let mut at = at;
        while at > 0 && self.rope.char_at(at - 1).is_some_and(char::is_whitespace) {
            at -= 1;
        }
        if let Some(c) = at.checked_sub(1).and_then(|i| self.rope.char_at(i)) {
            let k = class(c);
            while at > 0 && self.rope.char_at(at - 1).is_some_and(|c| class(c) == k) {
                at -= 1;
            }
        }
        at
    }

    pub(super) fn word_end_after(&self, at: usize) -> usize {
        let len = self.rope.len_chars();
        let mut at = at;
        while at < len && self.rope.char_at(at).is_some_and(char::is_whitespace) {
            at += 1;
        }
        if let Some(c) = self.rope.char_at(at) {
            let k = class(c);
            while at < len && self.rope.char_at(at).is_some_and(|c| class(c) == k) {
                at += 1;
            }
        }
        at
    }

    /// The start of the part of a word before a position: `fooBar|`
    /// gives `foo|Bar`, `HTTPServer|` gives `HTTP|Server`, `a_b|` gives
    /// `a_|b`. Outside words, as a word.
    pub(super) fn subword_start_before(&self, at: usize) -> usize {
        let c = |i: usize| self.rope.char_at(i).unwrap_or(' ');
        let mut at = at;
        while at > 0 && (c(at - 1).is_whitespace() || c(at - 1) == '_') {
            at -= 1;
        }
        if at == 0 {
            return 0;
        }
        let last = c(at - 1);
        if !last.is_alphanumeric() {
            return self.word_start_before(at);
        }
        let same = |x: char| {
            if last.is_lowercase() {
                x.is_lowercase()
            } else if last.is_uppercase() {
                x.is_uppercase()
            } else if last.is_numeric() {
                x.is_numeric()
            } else {
                x.is_alphanumeric() && !x.is_uppercase() && !x.is_lowercase() && !x.is_numeric()
            }
        };
        while at > 0 && same(c(at - 1)) {
            at -= 1;
        }
        // The capital that starts `Bar`.
        if last.is_lowercase() && at > 0 && c(at - 1).is_uppercase() {
            at -= 1;
        }
        at
    }

    /// The end of the part of a word after a position: `|fooBar` gives
    /// `foo|Bar`, `|HTTPServer` gives `HTTP|Server`.
    pub(super) fn subword_end_after(&self, at: usize) -> usize {
        let len = self.rope.len_chars();
        let c = |i: usize| self.rope.char_at(i).unwrap_or(' ');
        let mut at = at;
        while at < len && (c(at).is_whitespace() || c(at) == '_') {
            at += 1;
        }
        if at == len {
            return len;
        }
        let first = c(at);
        if !first.is_alphanumeric() {
            return self.word_end_after(at);
        }
        let start = at;
        at += 1;
        if first.is_uppercase() {
            if at < len && c(at).is_uppercase() {
                while at < len && c(at).is_uppercase() {
                    at += 1;
                }
                // `HTTPServer`: the `S` begins the next part.
                if at < len && c(at).is_lowercase() && at - 1 > start {
                    at -= 1;
                }
                return at;
            }
            while at < len && c(at).is_lowercase() {
                at += 1;
            }
            return at;
        }
        let same = |x: char| {
            if first.is_lowercase() {
                x.is_lowercase()
            } else if first.is_numeric() {
                x.is_numeric()
            } else {
                x.is_alphanumeric() && !x.is_uppercase() && !x.is_lowercase() && !x.is_numeric()
            }
        };
        while at < len && same(c(at)) {
            at += 1;
        }
        at
    }

    /// Selects the word at a position (a double click).
    pub fn select_word_at(&mut self, at: usize) {
        let len = self.rope.len_chars();
        let at = at.min(len);
        let probe = if at == len { at.saturating_sub(1) } else { at };
        let Some(c) = self.rope.char_at(probe) else {
            return;
        };
        let k = class(c);
        let mut start = probe;
        while start > 0 && self.rope.char_at(start - 1).is_some_and(|c| class(c) == k) {
            start -= 1;
        }
        let mut end = probe + 1;
        while end < len && self.rope.char_at(end).is_some_and(|c| class(c) == k) {
            end += 1;
        }
        self.select(start, end);
    }

    /// Each selection grows to its whole lines, with their line breaks; a
    /// selection of whole lines already takes the next line too, so that
    /// asking again goes down line by line.
    pub fn select_lines(&mut self) {
        let len = self.rope.len_chars();
        let lines = self.rope.len_lines();
        let mut all = Vec::new();
        for (s, main) in self.tagged() {
            let r = s.range();
            let first = self.rope.char_to_line(r.start);
            let start = self.rope.line_to_char(first);
            let end_line = self.rope.char_to_line(r.end);
            let at_line_start = r.end > r.start && self.rope.line_to_char(end_line) == r.end;
            // The last line the selection touches.
            let mut last = if at_line_start {
                end_line - 1
            } else {
                end_line
            };
            if at_line_start && r.start == start {
                last += 1;
            }
            let end = if last + 1 < lines {
                self.rope.line_to_char(last + 1)
            } else {
                len
            };
            all.push((
                Selection {
                    anchor: start,
                    head: end,
                },
                main,
            ));
        }
        self.extra.clear();
        self.preferred_column = None;
        self.last = Kind::Other;
        self.set_tagged(all);
    }

    /// Selects a whole line, with its line break (a triple click).
    pub fn select_line(&mut self, line: usize) {
        let start = self.rope.line_to_char(line);
        let end = if line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(line + 1)
        } else {
            self.rope.len_chars()
        };
        self.select(start, end);
    }

    /// Moves one character, or one word, to the left.
    pub fn move_left(&mut self, extend: bool, word: bool) {
        self.each_move(|b| b.move_left_one(extend, word));
    }

    /// Moves one character, or one word, to the right.
    pub fn move_right(&mut self, extend: bool, word: bool) {
        self.each_move(|b| b.move_right_one(extend, word));
    }

    /// Moves to the start of the part of a word on the left: in
    /// `parseHttpRequest` or `parse_http_request`, one part at a time.
    pub fn move_subword_left(&mut self, extend: bool) {
        self.each_move(|b| {
            let at = b.subword_start_before(b.selection.head);
            b.set_caret(at, extend);
        });
    }

    /// Moves to the end of the part of a word on the right.
    pub fn move_subword_right(&mut self, extend: bool) {
        self.each_move(|b| {
            let at = b.subword_end_after(b.selection.head);
            b.set_caret(at, extend);
        });
    }

    /// Moves up `lines` lines, keeping the column.
    pub fn move_up(&mut self, extend: bool, lines: usize) {
        self.each_move(|b| b.move_up_one(extend, lines));
    }

    /// Moves down `lines` lines, keeping the column.
    pub fn move_down(&mut self, extend: bool, lines: usize) {
        self.each_move(|b| b.move_down_one(extend, lines));
    }

    /// Home: the first character that is not a space, then the start of the line.
    pub fn move_line_start(&mut self, extend: bool) {
        self.each_move(|b| b.move_line_start_one(extend));
    }

    /// End: the end of the line.
    pub fn move_line_end(&mut self, extend: bool) {
        self.each_move(|b| b.move_line_end_one(extend));
    }

    /// Grows the selection one step: the word, the inside of a string, the
    /// string, the inside of brackets, the brackets, the line, the whole
    /// text. With several carets, each grows.
    pub fn expand_selection(&mut self) {
        if self
            .grown
            .last()
            .is_none_or(|(_, _, after)| *after != self.selection)
        {
            self.grown.clear();
        }
        let text: Vec<char> = self.rope.chunks().flat_map(str::chars).collect();
        let grow = |s: Selection| {
            crate::grow::grow(&text, s.range()).map(|r| Selection {
                anchor: r.start,
                head: r.end,
            })
        };
        let Some(main) = grow(self.selection) else {
            return;
        };
        let extra: Vec<Selection> = self.extra.iter().map(|s| grow(*s).unwrap_or(*s)).collect();
        self.grown.push((self.selection, self.extra.clone(), main));
        self.selection = main;
        self.extra = extra;
        self.preferred_column = None;
    }

    /// Takes the selection back one step it grew; nothing if it did not.
    pub fn shrink_selection(&mut self) {
        match self.grown.pop() {
            Some((before, extra, after)) if after == self.selection => {
                self.selection = before;
                self.extra = extra;
                self.preferred_column = None;
            }
            _ => self.grown.clear(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show, with_caret};

    #[test]
    fn moves_by_parts_of_words() {
        let mut b = with_caret("|parseHTTPRequest(user_id2, x)");
        let mut stops = Vec::new();
        for _ in 0..8 {
            b.move_subword_right(false);
            stops.push(show(&b));
        }
        assert_eq!(
            stops,
            [
                "parse|HTTPRequest(user_id2, x)",
                "parseHTTP|Request(user_id2, x)",
                "parseHTTPRequest|(user_id2, x)",
                "parseHTTPRequest(|user_id2, x)",
                "parseHTTPRequest(user|_id2, x)",
                "parseHTTPRequest(user_id|2, x)",
                "parseHTTPRequest(user_id2|, x)",
                "parseHTTPRequest(user_id2,| x)",
            ]
        );
        let mut b = with_caret("parseHTTPRequest(user_id2|");
        let mut stops = Vec::new();
        for _ in 0..6 {
            b.move_subword_left(false);
            stops.push(show(&b));
        }
        assert_eq!(
            stops,
            [
                "parseHTTPRequest(user_id|2",
                "parseHTTPRequest(user_|id2",
                "parseHTTPRequest(|user_id2",
                "parseHTTPRequest|(user_id2",
                "parseHTTP|Request(user_id2",
                "parse|HTTPRequest(user_id2",
            ]
        );
        b.move_subword_left(true);
        assert_eq!(show(&b), "[parse]HTTPRequest(user_id2");
    }

    #[test]
    fn moves_by_words_and_lines() {
        let mut b = with_caret("let |value = compute(x);");
        b.move_right(false, true);
        assert_eq!(show(&b), "let value| = compute(x);");
        b.move_right(true, true);
        assert_eq!(show(&b), "let value[ =] compute(x);");
        b.move_left(false, true);
        assert_eq!(show(&b), "let value |= compute(x);");

        let mut b = with_caret("long line here|\nab\nanother long line");
        b.move_down(false, 1);
        assert_eq!(b.caret_position(), (1, 2));
        b.move_down(false, 1);
        assert_eq!(b.caret_position(), (2, 14), "keeps the column it wanted");
        b.move_down(false, 1);
        assert_eq!(b.caret_position(), (2, 17), "the last line goes to its end");
    }

    #[test]
    fn home_goes_to_the_code_then_to_the_start() {
        let mut b = with_caret("    let x|;");
        b.move_line_start(false);
        assert_eq!(show(&b), "    |let x;");
        b.move_line_start(false);
        assert_eq!(show(&b), "|    let x;");
    }

    #[test]
    fn double_click_selects_a_word() {
        let mut b = Buffer::new("call(some_value, 2)");
        b.select_word_at(7);
        assert_eq!(b.selected_text(), "some_value");
        b.select_line(0);
        assert_eq!(b.selected_text(), "call(some_value, 2)");
    }

    #[test]
    fn whole_lines_are_selected_one_more_each_time() {
        let mut b = Buffer::new("one\ntwo\nthree");
        b.set_caret(1, false);
        b.select_lines();
        assert_eq!(b.selected_text(), "one\n");
        b.select_lines();
        assert_eq!(b.selected_text(), "one\ntwo\n");
        b.select_lines();
        assert_eq!(b.selected_text(), "one\ntwo\nthree");
        // At the end of the text: nothing more to take.
        b.select_lines();
        assert_eq!(b.selected_text(), "one\ntwo\nthree");
        // A selection inside two lines takes both, whole.
        b.select(2, 5);
        b.select_lines();
        assert_eq!(b.selected_text(), "one\ntwo\n");
    }
}
