//! Typing: letters and pairs, new lines, what is deleted, the indentation,
//! the clipboard.

use super::*;

/// The pairs that close by themselves: what opens, and what closes.
/// The single quote is left out: it is also an apostrophe and a lifetime.
const PAIRS: [(char, char); 5] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('`', '`')];

/// What closes `open`, if it opens a pair.
fn closer(open: char) -> Option<char> {
    PAIRS.iter().find(|(o, _)| *o == open).map(|(_, c)| *c)
}

/// Whether a pair may be closed before this character: at the end of a
/// line, before a space, or before what ends an expression.
fn closes_before(next: Option<char>) -> bool {
    match next {
        None => true,
        Some(c) => c.is_whitespace() || matches!(c, ')' | ']' | '}' | ',' | ';' | ':' | '.'),
    }
}

impl Buffer {
    pub(super) fn replace_selection(&mut self, text: &str) {
        let r = self.selection.range();
        self.rope.remove(r.start, r.end);
        self.rope.insert(r.start, text);
        self.selection = Selection::caret(r.start + text.chars().count());
        self.preferred_column = None;
    }

    /// Types text: it takes the place of the selection.
    fn insert_one(&mut self, text: &str) {
        if text.is_empty() && self.selection.is_empty() {
            return;
        }
        let typing = text.chars().count() == 1 && !text.chars().any(char::is_whitespace);
        self.remember(if typing { Kind::Typing } else { Kind::Other });
        self.replace_selection(text);
    }

    /// Types one character, closing the pairs: `(` gives `()` with the
    /// caret inside, a selection is wrapped in the pair, and typing what
    /// closes just before the same character steps over it.
    fn type_char_one(&mut self, c: char) {
        let at = self.selection.head;
        let next = self.rope.char_at(at);
        let prev = at.checked_sub(1).and_then(|p| self.rope.char_at(p));
        let quote = matches!(c, '"' | '`');
        let closes = PAIRS.iter().any(|(_, close)| *close == c);
        if self.selection.is_empty() && closes && next == Some(c) {
            // Step over it, as if it had been typed.
            self.selection = Selection::caret(at + 1);
            self.preferred_column = None;
            self.last = Kind::Typing;
            return;
        }
        if let Some(close) = closer(c) {
            if !self.selection.is_empty() {
                let r = self.selection.range();
                let inner = self.rope.slice(r.start, r.end);
                self.remember(Kind::Other);
                self.rope.remove(r.start, r.end);
                self.rope.insert(r.start, &format!("{c}{inner}{close}"));
                let len = inner.chars().count();
                self.selection = Selection {
                    anchor: r.start + 1,
                    head: r.start + 1 + len,
                };
                self.preferred_column = None;
                return;
            }
            let after_word = prev.is_some_and(|p| p.is_alphanumeric() || p == '_' || p == c);
            if closes_before(next) && !(quote && after_word) {
                self.remember(Kind::Typing);
                self.rope.insert(at, &format!("{c}{close}"));
                self.selection = Selection::caret(at + 1);
                self.preferred_column = None;
                return;
            }
        }
        self.insert_one(&c.to_string());
    }

    /// One level of indentation.
    pub fn indent_unit(&self) -> String {
        if self.indent.insert_spaces {
            " ".repeat(self.indent.tab_size.max(1))
        } else {
            "\t".to_owned()
        }
    }

    /// Starts a new line, indented like the current one; one level deeper
    /// after an opening bracket, and between two brackets of a pair the
    /// closing one goes to a line of its own.
    pub(super) fn newline_one(&mut self) {
        let r = self.selection.range();
        let (line, column) = self.position_of(r.start);
        if self.lists && r.is_empty() {
            let text = self.rope.line(line);
            let before: String = text.chars().take(column).collect();
            if let Some(item) = crate::lists::item(&before) {
                self.remember(Kind::Other);
                let rest_empty = text.chars().skip(column).all(char::is_whitespace);
                if item.empty && rest_empty {
                    // An empty item ends the list: its marker goes.
                    let start = self.rope.line_to_char(line);
                    self.selection = Selection {
                        anchor: start + item.indent.chars().count(),
                        head: r.start,
                    };
                    self.replace_selection("");
                } else {
                    self.replace_selection(&format!("\n{}", item.next));
                }
                return;
            }
        }
        let indentation: String = self
            .rope
            .line(line)
            .chars()
            .take(column)
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let prev = r.start.checked_sub(1).and_then(|p| self.rope.char_at(p));
        let next = self.rope.char_at(r.end);
        let opens = prev.filter(|p| matches!(p, '(' | '[' | '{'));
        let word = self.shell && opens.is_none() && {
            let before: String = self.rope.line(line).chars().take(column).collect();
            opens_in_shell(&before)
        };
        self.remember(Kind::Other);
        match opens {
            Some(open) => {
                let deeper = format!("{indentation}{}", self.indent_unit());
                if next.is_some() && next == closer(open) {
                    self.replace_selection(&format!("\n{deeper}\n{indentation}"));
                    let back = indentation.chars().count() + 1;
                    self.selection = Selection::caret(self.selection.head - back);
                } else {
                    self.replace_selection(&format!("\n{deeper}"));
                }
            }
            None if word => {
                let deeper = format!("{indentation}{}", self.indent_unit());
                self.replace_selection(&format!("\n{deeper}"));
            }
            None => self.replace_selection(&format!("\n{indentation}")),
        }
    }

    /// Removes the selection, or the character before the caret. In the
    /// indentation, with spaces, it goes back to the previous tab stop.
    fn backspace_one(&mut self) {
        if !self.selection.is_empty() {
            self.remember(Kind::Other);
            self.replace_selection("");
            return;
        }
        let at = self.selection.head;
        if at == 0 {
            return;
        }
        // Between the two characters of an empty pair: both go.
        let prev = self.rope.char_at(at - 1);
        if prev.and_then(closer).is_some() && self.rope.char_at(at) == prev.and_then(closer) {
            self.remember(Kind::Deleting);
            self.rope.remove(at - 1, at + 1);
            self.selection = Selection::caret(at - 1);
            self.preferred_column = None;
            return;
        }
        let (line, column) = self.position_of(at);
        let before: String = self.rope.line(line).chars().take(column).collect();
        let count = if self.indent.insert_spaces && column > 0 && before.chars().all(|c| c == ' ') {
            let size = self.indent.tab_size.max(1);
            let back = column % size;
            if back == 0 { size } else { back }
        } else {
            1
        };
        self.remember(Kind::Deleting);
        self.rope.remove(at - count, at);
        self.selection = Selection::caret(at - count);
        self.preferred_column = None;
    }

    /// Removes the selection, or the character after the caret.
    fn delete_one(&mut self) {
        if !self.selection.is_empty() {
            self.remember(Kind::Other);
            self.replace_selection("");
            return;
        }
        let at = self.selection.head;
        if at >= self.rope.len_chars() {
            return;
        }
        self.remember(Kind::Deleting);
        self.rope.remove(at, at + 1);
        self.preferred_column = None;
    }

    /// The selected lines, first and last.
    pub(super) fn selected_lines(&self) -> (usize, usize) {
        self.lines_of(self.selection)
    }

    /// The lines a selection touches, first and last.
    pub(super) fn lines_of(&self, selection: Selection) -> (usize, usize) {
        let r = selection.range();
        let first = self.rope.char_to_line(r.start);
        let mut last = self.rope.char_to_line(r.end);
        // A selection that ends at the start of a line does not take that line.
        if last > first && self.rope.line_to_char(last) == r.end {
            last -= 1;
        }
        (first, last)
    }

    /// Tab: indents the selected lines, or inserts an indentation at the caret.
    fn indent_one(&mut self) {
        let (first, last) = self.selected_lines();
        let unit = if self.indent.insert_spaces {
            " ".repeat(self.indent.tab_size.max(1))
        } else {
            "\t".to_owned()
        };
        if self.selection.is_empty() || first == last && !self.spans_whole_line(first) {
            let text = if self.indent.insert_spaces {
                let size = self.indent.tab_size.max(1);
                let (_, column) = self.position_of(self.selection.range().start);
                " ".repeat(size - column % size)
            } else {
                unit
            };
            self.remember(Kind::Other);
            self.replace_selection(&text);
            return;
        }
        self.remember(Kind::Other);
        let added = unit.chars().count();
        let s = self.selection;
        let (anchor, head) = (self.position_of(s.anchor), self.position_of(s.head));
        for line in first..=last {
            let start = self.rope.line_to_char(line);
            self.rope.insert(start, &unit);
        }
        let place = |this: &Self, (line, column): (usize, usize)| {
            let indented = (first..=last).contains(&line) && column > 0;
            this.position_at(line, if indented { column + added } else { column })
        };
        self.selection = Selection {
            anchor: place(self, anchor),
            head: place(self, head),
        };
    }

    fn spans_whole_line(&self, line: usize) -> bool {
        let r = self.selection.range();
        r.start == self.rope.line_to_char(line) && r.end - r.start >= self.rope.line_len(line)
    }

    /// Shift+Tab: removes one level of indentation from the selected lines.
    fn outdent_one(&mut self) {
        let (first, last) = self.selected_lines();
        let size = self.indent.tab_size.max(1);
        let mut removed = Vec::new();
        for line in first..=last {
            let text = self.rope.line(line);
            let n = if text.starts_with('\t') {
                1
            } else {
                text.chars().take(size).take_while(|c| *c == ' ').count()
            };
            removed.push((line, n));
        }
        if removed.iter().all(|(_, n)| *n == 0) {
            return;
        }
        self.remember(Kind::Other);
        let s = self.selection;
        let mut anchor = s.anchor;
        let mut head = s.head;
        for (line, n) in removed.into_iter().rev() {
            let start = self.rope.line_to_char(line);
            self.rope.remove(start, start + n);
            for pos in [&mut anchor, &mut head] {
                if *pos > start {
                    *pos -= (*pos - start).min(n);
                }
            }
        }
        self.selection = Selection { anchor, head };
    }

    /// Removes the selected text and gives it back; with nothing selected,
    /// removes the whole line.
    fn cut_one(&mut self) -> String {
        if self.selection.is_empty() {
            let line = self.rope.char_to_line(self.selection.head);
            let start = self.rope.line_to_char(line);
            let end = if line + 1 < self.rope.len_lines() {
                self.rope.line_to_char(line + 1)
            } else {
                self.rope.len_chars()
            };
            let text = self.rope.slice(start, end);
            self.remember(Kind::Other);
            self.rope.remove(start, end);
            self.selection = Selection::caret(start.min(self.rope.len_chars()));
            return text;
        }
        let text = self.selected_text();
        self.remember(Kind::Other);
        self.replace_selection("");
        text
    }

    /// The text to copy: the selection, or the whole line when nothing is selected.
    fn copy_one(&self) -> String {
        if self.selection.is_empty() {
            let line = self.rope.char_to_line(self.selection.head);
            let mut text = self.rope.line(line);
            text.push('\n');
            text
        } else {
            self.selected_text()
        }
    }

    /// Types text: it takes the place of each selection.
    pub fn insert(&mut self, text: &str) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.insert_one(text));
    }

    /// Types one character, closing the pairs: `(` gives `()` with the
    /// caret inside, a selection is wrapped in the pair, and typing what
    /// closes just before the same character steps over it.
    pub fn type_char(&mut self, c: char) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.type_char_one(c));
    }

    /// Pastes: with as many lines as carets, one line at each caret.
    pub fn paste(&mut self, text: &str) {
        if self.refuse() {
            return;
        }
        let lines: Vec<&str> = text
            .strip_suffix('\n')
            .unwrap_or(text)
            .split('\n')
            .collect();
        if !self.extra.is_empty() && lines.len() == self.caret_count() {
            self.each(false, |b, k| b.insert_one(lines[k]));
        } else if self.indent_paste {
            self.each(false, |b, _| {
                let fitted = b.fit_indent(text);
                b.insert_one(&fitted);
            });
        } else {
            self.insert(text);
        }
    }

    /// Text of several lines, its indentation moved to that of the place
    /// it goes: the least indented line takes the indentation there, the
    /// others keep their steps from it. Whole lines pasted at the start of
    /// a line stay as they are.
    fn fit_indent(&self, text: &str) -> String {
        let lines: Vec<&str> = text.split('\n').collect();
        if lines.len() < 2 {
            return text.to_owned();
        }
        let tab = self.indent.tab_size.max(1);
        let width = |s: &str| {
            s.chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .fold(0, |w, c| {
                    if c == '\t' {
                        (w / tab + 1) * tab
                    } else {
                        w + 1
                    }
                })
        };
        let lead = |s: &str| s.len() - s.trim_start_matches([' ', '\t']).len();
        let start = self.selection.range().start;
        let line = self.rope.char_to_line(start);
        let line_start = self.rope.line_to_char(line);
        let before = self.rope.slice(line_start, start);
        let at_indent = before.chars().all(|c| c == ' ' || c == '\t');
        if before.is_empty() && text.ends_with('\n') {
            return text.to_owned();
        }
        // The first line may have been copied from its middle: when it has
        // no indentation of its own, the others alone say where the steps
        // start.
        let first_counts = lead(lines[0]) > 0;
        let base = lines
            .iter()
            .enumerate()
            .filter(|(i, l)| (*i > 0 || first_counts) && !l.trim().is_empty())
            .map(|(_, l)| width(l))
            .min();
        let Some(base) = base else {
            return text.to_owned();
        };
        let here: String = if at_indent {
            before.clone()
        } else {
            let whole = self.rope.line(line);
            whole[..lead(&whole)].to_owned()
        };
        let step = |extra: usize| {
            if self.indent.insert_spaces {
                " ".repeat(extra)
            } else {
                format!("{}{}", "\t".repeat(extra / tab), " ".repeat(extra % tab))
            }
        };
        let mut out = Vec::with_capacity(lines.len());
        for (i, l) in lines.iter().enumerate() {
            if i == 0 {
                if at_indent && first_counts {
                    // The caret already stands at the indentation.
                    let extra = width(l).saturating_sub(base);
                    out.push(format!("{}{}", step(extra), &l[lead(l)..]));
                } else {
                    out.push((*l).to_owned());
                }
            } else if l.trim().is_empty() {
                out.push(String::new());
            } else {
                let extra = width(l).saturating_sub(base);
                out.push(format!("{here}{}{}", step(extra), &l[lead(l)..]));
            }
        }
        out.join("\n")
    }

    /// Starts a new line, indented like the current one; one level deeper
    /// after an opening bracket, and between two brackets of a pair the
    /// closing one goes to a line of its own.
    pub fn newline(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.newline_one());
    }

    /// Removes the selection, or the character before the caret. In the
    /// indentation, with spaces, it goes back to the previous tab stop.
    pub fn backspace(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.backspace_one());
    }

    /// Removes the selection, or the character after the caret.
    pub fn delete(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.delete_one());
    }

    /// Removes the selection, or the word before the caret.
    pub fn backspace_word(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                let at = b.word_start_before(b.selection.head);
                b.selection.anchor = at;
            }
            b.backspace_one();
        });
    }

    /// Removes the selection, or the part of a word before the caret:
    /// `parseHttp|` leaves `parse|`.
    pub fn backspace_subword(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                let at = b.subword_start_before(b.selection.head);
                b.selection.anchor = at;
            }
            b.backspace_one();
        });
    }

    /// Removes the selection, or the part of a word after the caret.
    pub fn delete_subword(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                let at = b.subword_end_after(b.selection.head);
                b.selection.anchor = at;
            }
            b.delete_one();
        });
    }

    /// Removes the selection, or the word after the caret.
    pub fn delete_word(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                let at = b.word_end_after(b.selection.head);
                b.selection.anchor = at;
            }
            b.delete_one();
        });
    }

    /// Removes the selection, or the line before the caret: back to the
    /// indentation, or from there to the start of the line. At the start of
    /// a line, joins it to the line before.
    pub fn delete_to_line_start(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                let (line, column) = b.caret_position();
                let indent = b
                    .rope
                    .line(line)
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .count();
                let target = if column > indent { indent } else { 0 };
                if column > 0 {
                    b.selection.anchor = b.rope.line_to_char(line) + target;
                }
            }
            b.backspace_one();
        });
    }

    /// Removes the selection, or the line after the caret. At the end of a
    /// line, joins the next line to it.
    pub fn delete_to_line_end(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| {
            if b.selection.is_empty() {
                let (line, column) = b.caret_position();
                let len = b.rope.line_len(line);
                if column < len {
                    b.selection.anchor = b.rope.line_to_char(line) + len;
                }
            }
            b.delete_one();
        });
    }

    /// Tab: indents the selected lines, or inserts an indentation at the caret.
    pub fn indent(&mut self) {
        if self.refuse() {
            return;
        }
        let lines = self.selections().iter().any(|s| !s.is_empty());
        self.each(lines, |b, _| b.indent_one());
    }

    /// Shift+Tab: removes one level of indentation from the selected lines.
    pub fn outdent(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.outdent_one());
    }

    /// The text to copy: the selections, one per line, or the whole lines
    /// of the carets when nothing is selected.
    pub fn copy(&self) -> String {
        if self.extra.is_empty() {
            return self.copy_one();
        }
        let all = self.selections();
        if all.iter().all(Selection::is_empty) {
            all.iter()
                .map(|s| {
                    let line = self.rope.char_to_line(s.head);
                    format!("{}\n", self.rope.line(line))
                })
                .collect()
        } else {
            all.iter()
                .map(|s| self.rope.slice(s.range().start, s.range().end))
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    /// Removes the selected text and gives it back; with nothing selected,
    /// removes the whole line.
    pub fn cut(&mut self) -> String {
        if self.refuse() {
            return self.copy();
        }
        let text = self.copy();
        let lines = self.selections().iter().all(Selection::is_empty);
        self.each(lines, |b, _| {
            b.cut_one();
        });
        text
    }
}

/// Whether a line of a shell ends with a word that opens a block: `then`,
/// `do` and `else` where a command starts, or the `in` of a `case`. What is
/// quoted and the comments do not count.
fn opens_in_shell(line: &str) -> bool {
    let mut quote = None;
    let mut escaped = false;
    // The last word, whether a command starts there, and its first word.
    let (mut word, mut starts, mut first) = (String::new(), true, None);
    let mut spaced = true;
    for c in line.chars() {
        let plain = quote.is_none() && !escaped;
        if plain && c == '#' && spaced {
            break;
        }
        if plain && (c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(')) {
            // A word is ended by the next one, or by what ends a command.
            if !c.is_whitespace() {
                word.clear();
                (starts, first) = (true, None);
            }
            spaced = true;
            continue;
        }
        if spaced {
            if !word.is_empty() {
                // `else if`, `do while`: a command follows these words.
                starts = matches!(word.as_str(), "then" | "do" | "else" | "{" | "!");
                let word = std::mem::take(&mut word);
                if !starts {
                    first.get_or_insert(word);
                }
            }
            spaced = false;
        }
        word.push(c);
        if escaped {
            escaped = false;
        } else if c == '\\' && quote != Some('\'') {
            escaped = true;
        } else if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && matches!(c, '"' | '\'') {
            quote = Some(c);
        }
    }
    match word.as_str() {
        "then" | "do" | "else" => starts,
        "in" => first.is_some_and(|first| first == "case"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show, type_all, with_caret, with_carets};

    #[test]
    fn newline_goes_on_with_a_markdown_list() {
        let enter = |text: &str| {
            let mut b = with_caret(text);
            b.lists = true;
            b.newline();
            show(&b)
        };
        assert_eq!(enter("- milk|"), "- milk\n- |");
        assert_eq!(enter("  1. one|\nnext"), "  1. one\n  2. |\nnext");
        assert_eq!(enter("- [x] done|"), "- [x] done\n- [ ] |");
        // An empty item ends the list.
        assert_eq!(enter("- a\n- |"), "- a\n|");
        assert_eq!(enter("  - |"), "  |");
        // Not a list, or the caret in the marker: as before.
        assert_eq!(enter("text|"), "text\n|");
        let mut b = with_caret("- milk|");
        b.newline();
        assert_eq!(show(&b), "- milk\n|");
        // Undone in one step.
        let mut b = with_caret("- milk|");
        b.lists = true;
        b.newline();
        b.undo();
        assert_eq!(b.text(), "- milk");
    }

    #[test]
    fn newline_goes_deeper_after_the_words_of_a_shell() {
        let enter = |text: &str| {
            let mut b = with_caret(text);
            b.shell = true;
            b.newline();
            show(&b)
        };
        for opens in [
            "if a; then|",
            "then|",
            "for x in a b; do|",
            "do  |",
            "else|",
            "case $1 in|",
            "case \"a # b\" in|",
            "if a; then # why|",
            "ls & while read -r l; do|",
            "if a; then case b in|",
            "a; case b in|",
            "total() {|",
        ] {
            let text = opens.replace('|', "");
            assert_eq!(enter(opens), format!("{text}\n    |"));
        }
        assert_eq!(enter("  else|\nfi"), "  else\n      |\nfi");
        // Words that open nothing.
        for flat in [
            "echo do|",
            "# if a; then|",
            "echo a # b; then|",
            "for x in|",
            "echo 'a; do|",
            "undo|",
            "x=a\\;do|",
            "done|",
        ] {
            let text = flat.replace('|', "");
            assert_eq!(enter(flat), format!("{text}\n|"));
        }
        let mut b = with_caret("else|");
        b.newline();
        assert_eq!(show(&b), "else\n|", "another language");
    }

    #[test]
    fn newline_keeps_the_indentation() {
        let mut b = with_caret("fn main() {\n    let x = 1;|\n}");
        b.newline();
        assert_eq!(show(&b), "fn main() {\n    let x = 1;\n    |\n}");
    }

    #[test]
    fn tab_and_backspace_follow_tab_stops() {
        let mut b = with_caret("ab|");
        b.indent();
        assert_eq!(show(&b), "ab  |");
        let mut b = with_caret("|x");
        b.indent();
        b.indent();
        assert_eq!(show(&b), "        |x");
        b.backspace();
        assert_eq!(show(&b), "    |x");
        let mut b = with_caret("      |x");
        b.backspace();
        assert_eq!(show(&b), "    |x");
    }

    #[test]
    fn indent_and_outdent_selected_lines() {
        let mut b = Buffer::new("a\nb\nc");
        b.select(0, 3);
        b.indent();
        assert_eq!(b.text(), "    a\n    b\nc");
        b.outdent();
        assert_eq!(b.text(), "a\nb\nc");
        b.outdent();
        assert_eq!(b.text(), "a\nb\nc");
    }

    #[test]
    fn pasted_lines_take_the_indentation_of_their_place() {
        let fit = |text: &str, pasted: &str| {
            let mut b = with_caret(text);
            b.indent_paste = true;
            b.paste(pasted);
            show(&b)
        };
        // Copied whole, from a deeper block, into a shallower one.
        assert_eq!(
            fit(
                "fn a() {\n    |\n}",
                "        if x {\n            y();\n        }"
            ),
            "fn a() {\n    if x {\n        y();\n    }|\n}"
        );
        // Copied from the middle of its first line.
        assert_eq!(
            fit("fn a() {\n        |\n}", "if x {\n    y();\n}"),
            "fn a() {\n        if x {\n            y();\n        }|\n}"
        );
        // After code on the line: the others follow the line.
        assert_eq!(
            fit("    let v = |", "vec![\n        1,\n    ]"),
            "    let v = vec![\n        1,\n    ]|"
        );
        // Whole lines at the start of a line: as they are.
        assert_eq!(fit("|x", "    a\n    b\n"), "    a\n    b\n|x");
        // One line: as it is; empty lines stay empty.
        assert_eq!(fit("  |", "  y"), "    y|");
        assert_eq!(
            fit("\t|", "  a\n\n    b"),
            "\ta\n\n\t  b|",
            "spaces in a file of spaces"
        );
    }

    #[test]
    fn cut_and_copy_take_the_line_when_nothing_is_selected() {
        let mut b = with_caret("one\ntw|o\nthree");
        assert_eq!(b.copy(), "two\n");
        assert_eq!(b.cut(), "two\n");
        assert_eq!(b.text(), "one\nthree");
    }

    #[test]
    fn pairs_close_by_themselves() {
        let mut b = with_caret("|");
        type_all(&mut b, "f(");
        assert_eq!(show(&b), "f(|)");
        type_all(&mut b, "a[0");
        assert_eq!(show(&b), "f(a[0|])");
        type_all(&mut b, "])");
        assert_eq!(show(&b), "f(a[0])|", "what closes steps over");
        type_all(&mut b, " \"hi");
        assert_eq!(show(&b), "f(a[0]) \"hi|\"");
        type_all(&mut b, "\"");
        assert_eq!(show(&b), "f(a[0]) \"hi\"|");
        b.undo();
        assert_eq!(b.text(), "f(a[0]) ", "each word is one step");
        b.undo();
        b.undo();
        assert_eq!(b.text(), "", "pairs included");
    }

    #[test]
    fn pairs_wait_where_they_would_be_in_the_way() {
        let mut b = with_caret("|word");
        b.type_char('(');
        assert_eq!(show(&b), "(|word", "not before a word");
        let mut b = with_caret("don|");
        type_all(&mut b, "'t say \"");
        assert_eq!(show(&b), "don't say \"|\"", "no pair for an apostrophe");
        let mut b = with_caret("say|");
        b.type_char('"');
        assert_eq!(show(&b), "say\"|", "no pair for a quote after a word");
    }

    #[test]
    fn a_selection_is_wrapped() {
        let mut b = Buffer::new("x + y");
        b.select(0, 5);
        b.type_char('(');
        assert_eq!(show(&b), "([x + y])");
        b.type_char('"');
        assert_eq!(show(&b), "(\"[x + y]\")");
    }

    #[test]
    fn backspace_takes_an_empty_pair() {
        let mut b = with_caret("call(|)");
        b.backspace();
        assert_eq!(show(&b), "call|");
        let mut b = with_caret("call(|x)");
        b.backspace();
        assert_eq!(show(&b), "call|x)");
    }

    #[test]
    fn enter_between_braces_opens_a_block() {
        let mut b = with_caret("    fn main() {|}");
        b.newline();
        assert_eq!(show(&b), "    fn main() {\n        |\n    }");
        let mut b = with_caret("if x {|");
        b.newline();
        assert_eq!(show(&b), "if x {\n    |");
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut b = Buffer::new("hello world");
        b.select(6, 11);
        b.insert("VYRON");
        assert_eq!(show(&b), "hello VYRON|");
        b.undo();
        assert_eq!(show(&b), "hello [world]");
    }

    #[test]
    fn removes_parts_of_words() {
        let mut b = with_caret("let parseHttp|Request = 1;");
        b.backspace_subword();
        assert_eq!(show(&b), "let parse|Request = 1;");
        b.delete_subword();
        assert_eq!(show(&b), "let parse| = 1;");
        b.undo();
        assert_eq!(b.text(), "let parseRequest = 1;");
    }

    #[test]
    fn removes_up_to_the_edges_of_the_line() {
        // Back to the indentation, then to the start, then the line break.
        let mut b = with_caret("fn a() {\n    let x = |1;\n}");
        b.delete_to_line_start();
        assert_eq!(show(&b), "fn a() {\n    |1;\n}");
        b.delete_to_line_start();
        assert_eq!(show(&b), "fn a() {\n|1;\n}");
        b.delete_to_line_start();
        assert_eq!(show(&b), "fn a() {|1;\n}");
        // To the end, then the line break.
        let mut b = with_caret("let |x = 1;\nnext");
        b.delete_to_line_end();
        assert_eq!(show(&b), "let |\nnext");
        b.undo();
        assert_eq!(b.text(), "let x = 1;\nnext");
        b.delete_to_line_end();
        b.delete_to_line_end();
        assert_eq!(show(&b), "let |next");
        // Each caret works on its own line.
        let mut b = with_carets("a|bc\nd|ef");
        b.delete_to_line_end();
        assert_eq!(b.text(), "a\nd");
        // At the very start and the very end: nothing to do.
        let mut b = with_caret("|x");
        b.delete_to_line_start();
        assert_eq!(show(&b), "|x");
        let mut b = with_caret("x|");
        b.delete_to_line_end();
        assert_eq!(show(&b), "x|");
    }
}
