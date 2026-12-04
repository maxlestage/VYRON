//! A document being edited: its text, its selection, and the history of its
//! changes.

use crate::rope::Rope;
use std::ops::Range;

/// A selection: from `anchor` (where it started) to `head` (where the caret
/// is). Both are character positions; equal, it is only a caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    /// Where the selection started.
    pub anchor: usize,
    /// Where the caret is.
    pub head: usize,
}

impl Selection {
    /// A caret, with nothing selected.
    pub fn caret(at: usize) -> Selection {
        Selection {
            anchor: at,
            head: at,
        }
    }

    /// The selected characters, in order.
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// How the text is indented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indent {
    /// The width of a tab stop.
    pub tab_size: usize,
    /// Spaces instead of tab characters.
    pub insert_spaces: bool,
}

impl Default for Indent {
    fn default() -> Self {
        Indent {
            tab_size: 4,
            insert_spaces: true,
        }
    }
}

/// What the last change was, to group typing into one step of the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typing,
    Deleting,
    Other,
}

#[derive(Debug, Clone)]
struct Step {
    rope: Rope,
    selection: Selection,
    version: u64,
}

/// The kind of a character, to move and select by words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Punctuation,
}

fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punctuation
    }
}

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

/// The most steps the history keeps.
const HISTORY: usize = 1000;

/// A document being edited.
#[derive(Debug, Clone)]
pub struct Buffer {
    rope: Rope,
    selection: Selection,
    /// The column the caret goes back to when moving up and down.
    preferred_column: Option<usize>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    last: Kind,
    version: u64,
    next_version: u64,
    saved_version: u64,
    /// How the text is indented.
    pub indent: Indent,
}

impl Default for Buffer {
    fn default() -> Self {
        Buffer::new("")
    }
}

impl Buffer {
    /// A document holding `text`, with the caret at the start.
    pub fn new(text: &str) -> Buffer {
        Buffer {
            rope: Rope::from(text),
            selection: Selection::caret(0),
            preferred_column: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last: Kind::Other,
            version: 0,
            next_version: 1,
            saved_version: 0,
            indent: Indent::default(),
        }
    }

    /// The text.
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// The selection.
    pub fn selection(&self) -> Selection {
        self.selection
    }

    /// The whole text, as a string.
    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Whether the text changed since it was last saved.
    pub fn is_dirty(&self) -> bool {
        self.version != self.saved_version
    }

    /// Notes that the text, as it is now, was saved.
    pub fn mark_saved(&mut self) {
        self.saved_version = self.version;
        // What is typed next is a new step: undo can come back to the saved text.
        self.last = Kind::Other;
    }

    /// A number that changes with every change of the text.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The line and the column (in characters) of the caret, from 0.
    pub fn caret_position(&self) -> (usize, usize) {
        self.position_of(self.selection.head)
    }

    /// The line and the column (in characters) of a position, from 0.
    pub fn position_of(&self, at: usize) -> (usize, usize) {
        let line = self.rope.char_to_line(at);
        (line, at - self.rope.line_to_char(line))
    }

    /// The position at a line and a column, both clamped.
    pub fn position_at(&self, line: usize, column: usize) -> usize {
        let line = line.min(self.rope.len_lines() - 1);
        self.rope.line_to_char(line) + column.min(self.rope.line_len(line))
    }

    /// The selected text.
    pub fn selected_text(&self) -> String {
        let r = self.selection.range();
        self.rope.slice(r.start, r.end)
    }

    // ── History ─────────────────────────────────────────────────────────

    fn remember(&mut self, kind: Kind) {
        let grouped = kind != Kind::Other && kind == self.last && self.selection.is_empty();
        if !grouped {
            self.undo.push(Step {
                rope: self.rope.clone(),
                selection: self.selection,
                version: self.version,
            });
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last = kind;
        self.version = self.next_version;
        self.next_version += 1;
    }

    /// Goes back one step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        self.redo.push(Step {
            rope: std::mem::replace(&mut self.rope, step.rope),
            selection: self.selection,
            version: self.version,
        });
        self.selection = step.selection;
        self.version = step.version;
        self.last = Kind::Other;
        self.preferred_column = None;
        true
    }

    /// Goes forward one step that was undone. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        self.undo.push(Step {
            rope: std::mem::replace(&mut self.rope, step.rope),
            selection: self.selection,
            version: self.version,
        });
        self.selection = step.selection;
        self.version = step.version;
        self.last = Kind::Other;
        self.preferred_column = None;
        true
    }

    /// Whether there is a step to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether there is a step to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Replaces the whole text (for example after reading the file again),
    /// as one step of the history.
    pub fn set_text(&mut self, text: &str) {
        self.remember(Kind::Other);
        self.rope = Rope::from(text);
        let end = self.rope.len_chars();
        self.selection = Selection::caret(self.selection.head.min(end));
    }

    // ── Editing ─────────────────────────────────────────────────────────

    fn replace_selection(&mut self, text: &str) {
        let r = self.selection.range();
        self.rope.remove(r.start, r.end);
        self.rope.insert(r.start, text);
        self.selection = Selection::caret(r.start + text.chars().count());
        self.preferred_column = None;
    }

    /// Types text: it takes the place of the selection.
    pub fn insert(&mut self, text: &str) {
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
    pub fn type_char(&mut self, c: char) {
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
        self.insert(&c.to_string());
    }

    /// One level of indentation.
    fn indent_unit(&self) -> String {
        if self.indent.insert_spaces {
            " ".repeat(self.indent.tab_size.max(1))
        } else {
            "\t".to_owned()
        }
    }

    /// Starts a new line, indented like the current one; one level deeper
    /// after an opening bracket, and between two brackets of a pair the
    /// closing one goes to a line of its own.
    pub fn newline(&mut self) {
        let r = self.selection.range();
        let (line, column) = self.position_of(r.start);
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
            None => self.replace_selection(&format!("\n{indentation}")),
        }
    }

    /// Removes the selection, or the character before the caret. In the
    /// indentation, with spaces, it goes back to the previous tab stop.
    pub fn backspace(&mut self) {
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
    pub fn delete(&mut self) {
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
    fn selected_lines(&self) -> (usize, usize) {
        let r = self.selection.range();
        let first = self.rope.char_to_line(r.start);
        let mut last = self.rope.char_to_line(r.end);
        // A selection that ends at the start of a line does not take that line.
        if last > first && self.rope.line_to_char(last) == r.end {
            last -= 1;
        }
        (first, last)
    }

    /// Tab: indents the selected lines, or inserts an indentation at the caret.
    pub fn indent(&mut self) {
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
    pub fn outdent(&mut self) {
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
    pub fn cut(&mut self) -> String {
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
    pub fn copy(&self) -> String {
        if self.selection.is_empty() {
            let line = self.rope.char_to_line(self.selection.head);
            let mut text = self.rope.line(line);
            text.push('\n');
            text
        } else {
            self.selected_text()
        }
    }

    // ── Lines ───────────────────────────────────────────────────────────

    /// Where the line after `line` starts, or the end of the text.
    fn next_line_start(&self, line: usize) -> usize {
        if line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(line + 1)
        } else {
            self.rope.len_chars()
        }
    }

    /// Writes `lines` in place of the lines `first..=last`, as one step, and
    /// puts the selection at the given lines and columns.
    fn rewrite_lines(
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

    /// Comments the selected lines with `prefix` (`//`, `#`…), or removes
    /// the comment when every one of them has it. Blank lines are left alone.
    pub fn toggle_comment(&mut self, prefix: &str) {
        let (first, last) = self.selected_lines();
        let lines: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let blank = |l: &String| l.trim().is_empty();
        let indent_of = |l: &String| l.chars().take_while(|c| *c == ' ' || *c == '\t').count();
        let Some(column) = lines.iter().filter(|l| !blank(l)).map(indent_of).min() else {
            return;
        };
        let uncomment = lines
            .iter()
            .filter(|l| !blank(l))
            .all(|l| l.trim_start().starts_with(prefix));
        let plen = prefix.chars().count();
        // For each line: where its text moved, and by how much.
        let mut shifts: Vec<Option<(usize, isize)>> = Vec::new();
        let mut out = Vec::new();
        for l in &lines {
            if blank(l) {
                out.push(l.clone());
                shifts.push(None);
                continue;
            }
            let chars: Vec<char> = l.chars().collect();
            if uncomment {
                let at = indent_of(l);
                let space = chars.get(at + plen) == Some(&' ');
                let removed = plen + usize::from(space);
                let mut c = chars.clone();
                c.drain(at..at + removed);
                out.push(c.into_iter().collect());
                shifts.push(Some((at, -(removed as isize))));
            } else {
                let mut c = chars.clone();
                let insert: Vec<char> = format!("{prefix} ").chars().collect();
                c.splice(column..column, insert);
                out.push(c.into_iter().collect());
                shifts.push(Some((column, plen as isize + 1)));
            }
        }
        let place = |(line, col): (usize, usize)| {
            let shifted = match shifts.get(line.wrapping_sub(first)).copied().flatten() {
                Some((at, d)) if col >= at => {
                    if d >= 0 {
                        col + d as usize
                    } else {
                        at.max(col.saturating_sub(d.unsigned_abs()))
                    }
                }
                _ => col,
            };
            (line, shifted)
        };
        let s = self.selection;
        let (anchor, head) = (
            place(self.position_of(s.anchor)),
            place(self.position_of(s.head)),
        );
        self.rewrite_lines(first, last, &out, anchor, head);
    }

    /// Copies the selected lines below them; the selection follows the copy.
    pub fn duplicate_lines(&mut self) {
        let (first, last) = self.selected_lines();
        let block: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let mut out = block.clone();
        out.extend(block);
        let n = last - first + 1;
        let s = self.selection;
        let (a, h) = (self.position_of(s.anchor), self.position_of(s.head));
        self.rewrite_lines(first, last, &out, (a.0 + n, a.1), (h.0 + n, h.1));
    }

    /// Moves the selected lines one line up or down. Returns whether they moved.
    pub fn move_lines(&mut self, up: bool) -> bool {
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
    pub fn delete_lines(&mut self) {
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

    /// Puts `with` in place of each range (sorted, apart), as one step.
    /// The caret ends after the last replacement.
    pub fn replace_ranges(&mut self, ranges: &[Range<usize>], with: &str) {
        if ranges.is_empty() {
            return;
        }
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
        let last = ranges.last().expect("not empty");
        self.selection = Selection::caret((last.end as isize + shift) as usize);
        self.preferred_column = None;
    }

    // ── Moving ──────────────────────────────────────────────────────────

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
        self.move_to(at, extend);
        self.preferred_column = None;
    }

    /// Selects from `anchor` to `head`.
    pub fn select(&mut self, anchor: usize, head: usize) {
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
    pub fn move_left(&mut self, extend: bool, word: bool) {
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
    pub fn move_right(&mut self, extend: bool, word: bool) {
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
    pub fn move_up(&mut self, extend: bool, lines: usize) {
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
    pub fn move_down(&mut self, extend: bool, lines: usize) {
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
    pub fn move_line_start(&mut self, extend: bool) {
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
    pub fn move_line_end(&mut self, extend: bool) {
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

    fn word_start_before(&self, at: usize) -> usize {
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

    fn word_end_after(&self, at: usize) -> usize {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_caret(text: &str) -> Buffer {
        // `|` marks the caret.
        let at = text.chars().position(|c| c == '|').expect("a caret");
        let mut b = Buffer::new(&text.replacen('|', "", 1));
        b.set_caret(at, false);
        b
    }

    fn show(b: &Buffer) -> String {
        let mut t: Vec<char> = b.text().chars().collect();
        let s = b.selection();
        if s.is_empty() {
            t.insert(s.head, '|');
        } else {
            let r = s.range();
            t.insert(r.end, ']');
            t.insert(r.start, '[');
        }
        t.into_iter().collect()
    }

    #[test]
    fn typing_is_one_step_of_history() {
        let mut b = Buffer::new("");
        for c in "hello".chars() {
            b.insert(&c.to_string());
        }
        b.insert(" ");
        for c in "world".chars() {
            b.insert(&c.to_string());
        }
        assert_eq!(b.text(), "hello world");
        assert!(b.is_dirty());
        b.undo();
        assert_eq!(b.text(), "hello ");
        b.undo();
        b.undo();
        assert_eq!(b.text(), "");
        assert!(!b.is_dirty());
        b.redo();
        assert_eq!(b.text(), "hello");
        assert!(b.is_dirty());
    }

    #[test]
    fn saving_and_undoing_back_to_it_is_clean() {
        let mut b = Buffer::new("a");
        b.move_doc_end(false);
        b.insert("b");
        b.mark_saved();
        assert!(!b.is_dirty());
        b.insert("!");
        assert!(b.is_dirty());
        b.undo();
        assert!(!b.is_dirty());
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
    fn cut_and_copy_take_the_line_when_nothing_is_selected() {
        let mut b = with_caret("one\ntw|o\nthree");
        assert_eq!(b.copy(), "two\n");
        assert_eq!(b.cut(), "two\n");
        assert_eq!(b.text(), "one\nthree");
    }

    #[test]
    fn double_click_selects_a_word() {
        let mut b = Buffer::new("call(some_value, 2)");
        b.select_word_at(7);
        assert_eq!(b.selected_text(), "some_value");
        b.select_line(0);
        assert_eq!(b.selected_text(), "call(some_value, 2)");
    }

    fn type_all(b: &mut Buffer, text: &str) {
        for c in text.chars() {
            b.type_char(c);
        }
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
    fn comments_and_uncomments_lines() {
        let mut b = with_caret("fn a() {\n    let x = 1;|\n\n    y();\n}");
        b.select(9, b.text().len() - 2);
        b.toggle_comment("//");
        assert_eq!(b.text(), "fn a() {\n    // let x = 1;\n\n    // y();\n}");
        b.toggle_comment("//");
        assert_eq!(b.text(), "fn a() {\n    let x = 1;\n\n    y();\n}");
        let mut b = with_caret("x = |1");
        b.toggle_comment("#");
        assert_eq!(show(&b), "# x = |1");
        b.toggle_comment("#");
        assert_eq!(show(&b), "x = |1");
        b.undo();
        assert_eq!(b.text(), "# x = 1");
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
    fn replaces_ranges_in_one_step() {
        let mut b = Buffer::new("a.a.a");
        b.replace_ranges(&[0..1, 2..3, 4..5], "xy");
        assert_eq!(show(&b), "xy.xy.xy|");
        b.undo();
        assert_eq!(b.text(), "a.a.a");
    }
}
