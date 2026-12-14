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

impl Indent {
    /// How a text is indented, read from its first lines: tabs or spaces,
    /// and how many spaces a level. Nothing when the text does not say (no
    /// line indented); `fallback` gives what the text leaves open (the
    /// width of a tab when it is indented with tabs).
    pub fn detect(text: &str, fallback: Indent) -> Option<Indent> {
        let mut tabs = 0usize;
        let mut spaced = 0usize;
        // How often each step between a line and a more indented one.
        let mut steps = [0usize; 9];
        let mut previous = 0usize;
        let mut in_string = false;
        for line in text.lines().take(2000) {
            // Lines inside a multi-line string say nothing.
            if line.matches("\"\"\"").count() % 2 == 1 || line.matches("```").count() % 2 == 1 {
                in_string = !in_string;
                continue;
            }
            if in_string || line.trim().is_empty() {
                continue;
            }
            if line.starts_with('\t') {
                tabs += 1;
                previous = 0;
                continue;
            }
            let width = line.len() - line.trim_start_matches(' ').len();
            let rest = &line[width..];
            // ` * ` inside a block comment is one space off on purpose.
            if rest.starts_with('*') && width % 2 == 1 {
                continue;
            }
            if width > 0 {
                spaced += 1;
            }
            if width > previous && width - previous <= 8 {
                steps[width - previous] += 1;
            }
            previous = width;
        }
        if tabs == 0 && spaced == 0 {
            return None;
        }
        if tabs > spaced {
            return Some(Indent {
                tab_size: fallback.tab_size,
                insert_spaces: false,
            });
        }
        // The most frequent step; 2, 4 and 8 first when they tie.
        let best = [2usize, 4, 8, 3, 6, 5, 7, 1]
            .into_iter()
            .max_by_key(|&n| (steps[n], std::cmp::Reverse(n == 1)))
            .filter(|&n| steps[n] > 0)?;
        Some(Indent {
            tab_size: best,
            insert_spaces: true,
        })
    }
}

/// What the last change was, to group typing into one step of the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typing,
    Deleting,
    /// A value changed again and again in its place (a colour picked):
    /// one step, from where it starts.
    Retouch(usize),
    Other,
}

#[derive(Debug, Clone)]
struct Step {
    rope: Rope,
    selection: Selection,
    extra: Vec<Selection>,
    version: u64,
}

/// An edit made at every caret: it is one step of the history.
#[derive(Debug, Clone)]
struct Batch {
    selection: Selection,
    extra: Vec<Selection>,
    all_empty: bool,
    remembered: bool,
}

/// Moves a position by the length a text gained or lost before it.
fn shifted(at: usize, delta: isize) -> usize {
    (at as isize + delta).max(0) as usize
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

/// A text written backwards, character by character.
fn reversed(text: &str) -> String {
    text.chars().rev().collect()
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
    /// The main selection: the one the view follows.
    selection: Selection,
    /// The other selections, when there are several carets.
    extra: Vec<Selection>,
    batch: Option<Batch>,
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
    /// Whether a new line goes on the list of the line before (Markdown):
    /// `- `, `1. `, `- [ ] `, `> `.
    pub lists: bool,
    /// Whether text of several lines pasted takes the indentation of the
    /// place it goes to, its own steps kept.
    pub indent_paste: bool,
    /// The selections grown one step at a time, each with the one before
    /// it: to shrink back.
    grown: Vec<(Selection, Vec<Selection>, Selection)>,
    /// The selection in columns made from the keyboard, while it holds.
    column_box: Option<ColumnBox>,
    /// Read only: every change is refused, the carets still move.
    read_only: bool,
    /// A change was refused since the last time it was asked.
    refused: bool,
}

/// A selection in columns made from the keyboard: its corners (line and
/// column), and what it gave, to know it is still the one on screen.
#[derive(Debug, Clone)]
struct ColumnBox {
    anchor: (usize, usize),
    head: (usize, usize),
    gave: Vec<Selection>,
    version: u64,
}

impl Default for Buffer {
    fn default() -> Self {
        Buffer::new("")
    }
}

/// What `Buffer::rewrite_at_carets` asks: from the characters of a line,
/// the column of the caret and the columns selected, the columns to
/// replace and their new text.
pub type LineRewrite<'a> =
    dyn Fn(&[char], usize, Option<(usize, usize)>) -> Option<(usize, usize, String)> + 'a;

impl Buffer {
    /// A document holding `text`, with the caret at the start.
    pub fn new(text: &str) -> Buffer {
        Buffer {
            rope: Rope::from(text),
            selection: Selection::caret(0),
            extra: Vec::new(),
            batch: None,
            preferred_column: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last: Kind::Other,
            version: 0,
            next_version: 1,
            saved_version: 0,
            indent: Indent::default(),
            lists: false,
            indent_paste: false,
            grown: Vec::new(),
            column_box: None,
            read_only: false,
            refused: false,
        }
    }

    /// Whether every change is refused.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Refuses every change, or allows them again.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
        self.refused = false;
    }

    /// Whether a change was refused since the last call.
    pub fn take_refused(&mut self) -> bool {
        std::mem::take(&mut self.refused)
    }

    /// Whether a change must be refused: the buffer is read only.
    fn refuse(&mut self) -> bool {
        if self.read_only {
            self.refused = true;
        }
        self.read_only
    }

    /// The text.
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// The main selection: the one the view follows.
    pub fn selection(&self) -> Selection {
        self.selection
    }

    /// Every selection, the main one included, in the order of the text.
    pub fn selections(&self) -> Vec<Selection> {
        self.tagged().into_iter().map(|(s, _)| s).collect()
    }

    /// Every selection, the main one first: to put them back later.
    pub fn carets(&self) -> (Selection, Vec<Selection>) {
        (self.selection, self.extra.clone())
    }

    /// Puts back selections taken with `carets`, kept within the text.
    pub fn set_carets(&mut self, main: Selection, extra: Vec<Selection>) {
        let mut all = vec![(main, true)];
        all.extend(extra.into_iter().map(|s| (s, false)));
        self.set_tagged(all);
        self.preferred_column = None;
    }

    /// How many carets there are.
    pub fn caret_count(&self) -> usize {
        self.extra.len() + 1
    }

    /// The whole text, as a string.
    pub fn text(&self) -> String {
        self.rope.text()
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
        let (selection, extra, all_empty) = match &mut self.batch {
            // One step for the edit at every caret.
            Some(b) if b.remembered => {
                self.last = kind;
                return;
            }
            Some(b) => {
                b.remembered = true;
                (b.selection, b.extra.clone(), b.all_empty)
            }
            None => (
                self.selection,
                self.extra.clone(),
                self.selection.is_empty() && self.extra.iter().all(Selection::is_empty),
            ),
        };
        let grouped = kind != Kind::Other && kind == self.last && all_empty;
        if !grouped {
            self.undo.push(Step {
                rope: self.rope.clone(),
                selection,
                extra,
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
        if self.refuse() {
            return false;
        }
        let Some(step) = self.undo.pop() else {
            return false;
        };
        self.redo.push(Step {
            rope: std::mem::replace(&mut self.rope, step.rope),
            selection: self.selection,
            extra: std::mem::replace(&mut self.extra, step.extra),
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
        if self.refuse() {
            return false;
        }
        let Some(step) = self.redo.pop() else {
            return false;
        };
        self.undo.push(Step {
            rope: std::mem::replace(&mut self.rope, step.rope),
            selection: self.selection,
            extra: std::mem::replace(&mut self.extra, step.extra),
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
        if self.refuse() {
            return;
        }
        self.load(text);
    }

    /// Replaces the whole text with the file's, read only or not, as one
    /// step of the history.
    pub fn load(&mut self, text: &str) {
        self.remember(Kind::Other);
        self.rope = Rope::from(text);
        let end = self.rope.len_chars();
        self.selection = Selection::caret(self.selection.head.min(end));
        self.extra.clear();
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
    fn newline_one(&mut self) {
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
    fn selected_lines(&self) -> (usize, usize) {
        self.lines_of(self.selection)
    }

    /// The lines a selection touches, first and last.
    fn lines_of(&self, selection: Selection) -> (usize, usize) {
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
    fn toggle_comment_one(&mut self, prefix: &str) {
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
    fn duplicate_lines_one(&mut self) {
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
    fn lines_to_rework(&self) -> (usize, usize) {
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
    fn rewrite_and_select(&mut self, first: usize, last: usize, out: &[String]) {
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

    /// Puts the selection, or the word of the caret, in capitals or not;
    /// what was changed stays selected.
    fn change_case_one(&mut self, upper: bool) {
        if upper {
            self.recase_one(str::to_uppercase);
        } else {
            self.recase_one(str::to_lowercase);
        }
    }

    /// Writes the selection, or the word of the caret, again through `f`.
    fn recase_one(&mut self, f: fn(&str) -> String) {
        if self.selection.is_empty() {
            let head = self.selection.head;
            let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            // A caret just after a word takes that word.
            let at = if !word(self.rope.char_at(head))
                && head > 0
                && word(self.rope.char_at(head - 1))
            {
                head - 1
            } else {
                head
            };
            let extra = std::mem::take(&mut self.extra);
            self.select_word_at(at);
            self.extra = extra;
            if self.selection.is_empty() {
                return;
            }
        }
        let r = self.selection.range();
        let text = self.rope.slice(r.start, r.end);
        let new = f(&text);
        if new == text {
            return;
        }
        self.put_in_selection(&new);
    }

    /// Writes `new` in place of the selection, which then holds it, the
    /// same way round.
    fn put_in_selection(&mut self, new: &str) {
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
        self.next_version += 1;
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

    /// The start of the part of a word before a position: `fooBar|`
    /// gives `foo|Bar`, `HTTPServer|` gives `HTTP|Server`, `a_b|` gives
    /// `a_|b`. Outside words, as a word.
    fn subword_start_before(&self, at: usize) -> usize {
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
    fn subword_end_after(&self, at: usize) -> usize {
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

// ── Several carets ──────────────────────────────────────────────────────
//
// Each edit runs at every caret, from the last to the first, so that what
// changes at one caret moves only the carets after it; all of it is one
// step of the history.

impl Buffer {
    /// Every selection, marked `true` for the main one, in the order of the text.
    fn tagged(&self) -> Vec<(Selection, bool)> {
        let mut all = vec![(self.selection, true)];
        all.extend(self.extra.iter().map(|s| (*s, false)));
        all.sort_by_key(|(s, _)| (s.range().start, s.range().end));
        all
    }

    /// Takes these selections: those that overlap become one.
    fn set_tagged(&mut self, mut all: Vec<(Selection, bool)>) {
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
    fn each(&mut self, by_line: bool, mut f: impl FnMut(&mut Buffer, usize)) {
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
    fn each_move(&mut self, mut f: impl FnMut(&mut Buffer)) {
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

    // ── Edits, at every caret ───────────────────────────────────────────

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

    /// Comments the selected lines with `prefix` (`//`, `#`…), or removes
    /// the comment when every one of them has it. Blank lines are left alone.
    pub fn toggle_comment(&mut self, prefix: &str) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.toggle_comment_one(prefix));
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

    /// The first letter of each word in capitals, the others small.
    pub fn title_case(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(title));
    }

    /// Each selection (or the word of each caret) written as sentences: a
    /// capital at the start and after `.`, `!` or `?` followed by a space,
    /// small letters elsewhere.
    pub fn sentence_case(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(sentence));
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

    /// Each name of the selections (or the word of each caret) written in
    /// the case of code asked: `snake_case`, `camelCase`, `PascalCase`,
    /// `kebab-case` or `CONSTANT_CASE`.
    pub fn code_case(&mut self, case: Case) {
        if self.refuse() {
            return;
        }
        let f: fn(&str) -> String = match case {
            Case::Snake => |t| recase_names(t, |w| join_words(w, "_", false, false)),
            Case::Camel => |t| recase_names(t, |w| join_words(w, "", true, false)),
            Case::Pascal => |t| recase_names(t, |w| join_words(w, "", true, true)),
            Case::Kebab => |t| recase_names(t, |w| join_words(w, "-", false, false)),
            Case::Constant => {
                |t| recase_names(t, |w| join_words(w, "_", false, false).to_uppercase())
            }
        };
        self.each(false, |b, _| b.recase_one(f));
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

    /// Puts each selection (or the line of each caret) between `open` and
    /// `close`, or takes them away when it is between them already.
    pub fn toggle_block_comment(&mut self, open: &str, close: &str) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.toggle_block_comment_one(open, close));
    }

    fn toggle_block_comment_one(&mut self, open: &str, close: &str) {
        let (o, c) = (open.chars().count(), close.chars().count());
        let mut r = self.selection.range();
        if r.is_empty() {
            // The line, without its indentation and its spaces at the end.
            let line = self.rope.char_to_line(r.start);
            let start = self.rope.line_to_char(line);
            let text: Vec<char> = self.rope.line(line).chars().collect();
            let from = text.iter().take_while(|c| c.is_whitespace()).count();
            let to = text.len() - text.iter().rev().take_while(|c| c.is_whitespace()).count();
            if from >= to {
                return;
            }
            r = start + from..start + to;
        }
        let text = self.rope.slice(r.start, r.end);
        let len = self.rope.len_chars();
        // The comment in the selection, or just around it.
        let inside =
            text.starts_with(open) && text.ends_with(close) && text.chars().count() >= o + c;
        let around = |gap: usize| {
            r.start >= o + gap
                && r.end + gap + c <= len
                && self.rope.slice(r.start - o - gap, r.start)
                    == format!("{open}{}", " ".repeat(gap))
                && self.rope.slice(r.end, r.end + gap + c) == format!("{}{close}", " ".repeat(gap))
        };
        let (start, end, new) = if inside {
            let mut body: String = text
                .chars()
                .skip(o)
                .take(text.chars().count() - o - c)
                .collect();
            if body.starts_with(' ') && body.ends_with(' ') && body.len() >= 2 {
                body = body[1..body.len() - 1].to_owned();
            }
            (r.start, r.end, body)
        } else if around(1) {
            (r.start - o - 1, r.end + 1 + c, text)
        } else if around(0) {
            (r.start - o, r.end + c, text)
        } else {
            let pad = o + 1;
            let new = format!("{open} {text} {close}");
            self.remember(Kind::Other);
            self.rope.remove(r.start, r.end);
            self.rope.insert(r.start, &new);
            let n = text.chars().count();
            self.selection = Selection {
                anchor: r.start + pad,
                head: r.start + pad + n,
            };
            self.preferred_column = None;
            return;
        };
        self.remember(Kind::Other);
        self.rope.remove(start, end);
        self.rope.insert(start, &new);
        let n = new.chars().count();
        self.selection = Selection {
            anchor: start,
            head: start + n,
        };
        self.preferred_column = None;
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

    /// Writes each selection, or the word of each caret, backwards:
    /// `Nora` becomes `aroN`.
    pub fn reverse_text(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(reversed));
    }

    /// Inverts the case of each selection, or of the word of each caret:
    /// `Nora Petit` becomes `nORA pETIT`.
    pub fn swap_case(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(swap_case));
    }

    /// The selections, or the words of the carets, without accents:
    /// `Élodie, garçon, œuvre` becomes `Elodie, garcon, oeuvre`.
    pub fn remove_accents(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(without_accents));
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

    /// Capitals (or small letters) for the selections, or the words of the
    /// carets.
    pub fn change_case(&mut self, upper: bool) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.change_case_one(upper));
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

    // ── Moves, of every caret ───────────────────────────────────────────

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

/// The text with its Latin letters stripped of their accents, and the
/// letters made of two written in two: `æ` → `ae`, `ß` → `ss`. The case
/// stays: `Œuvre` → `OEuvre`.
fn without_accents(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let plain = match lower {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' | 'đ' | 'ð' => "d",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ǐ' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ǒ' => "o",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ǔ' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            'æ' => "ae",
            'œ' => "oe",
            'ß' => "ss",
            'þ' => "th",
            _ => {
                out.push(c);
                continue;
            }
        };
        if c.is_uppercase() {
            out.push_str(&plain.to_uppercase());
        } else {
            out.push_str(plain);
        }
    }
    out
}

/// Each letter in the other case; `ß` and the like keep their form.
fn swap_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_lowercase() {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The first letter of each word in capitals, the others small: an
/// apostrophe stays inside its word (`l'été` → `L'été`).
fn title(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if in_word {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            in_word = true;
        } else {
            out.push(c);
            in_word = in_word && matches!(c, '\'' | '’');
        }
    }
    out
}

/// Text written as sentences: a capital at the start and after the end of
/// a sentence (`.`, `!`, `?` or `…` and a space), small letters elsewhere.
fn sentence(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    let mut ended = false;
    for c in text.chars() {
        if c.is_alphabetic() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
            ended = false;
        } else {
            if matches!(c, '.' | '!' | '?' | '…') {
                ended = true;
            } else if c.is_whitespace() {
                start |= ended;
            } else {
                // A figure, a quote: the sentence goes on (`3.5`, `"Oui`).
                start &= !c.is_alphanumeric();
                ended = false;
            }
            out.push(c);
        }
    }
    out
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

/// The cases of the names of code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// `total_price`
    Snake,
    /// `totalPrice`
    Camel,
    /// `TotalPrice`
    Pascal,
    /// `total-price`
    Kebab,
    /// `TOTAL_PRICE`
    Constant,
}

/// The words of a name: `parseHTTPRequest_v2` is `parse`, `HTTP`,
/// `Request`, `v2`.
fn name_words(name: &[char]) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, &c) in name.iter().enumerate() {
        if c == '_' || c == '-' {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            continue;
        }
        if !word.is_empty() && c.is_uppercase() {
            let before = name[i - 1];
            let next_small = name.get(i + 1).is_some_and(|n| n.is_lowercase());
            if before.is_lowercase() || before.is_numeric() || before.is_uppercase() && next_small {
                words.push(std::mem::take(&mut word));
            }
        }
        word.push(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Words joined by `sep`, in small letters; with `capitals`, each word
/// after the first (or every word, with `first_too`) starting with a
/// capital.
fn join_words(words: &[String], sep: &str, capitals: bool, first_too: bool) -> String {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let small = w.to_lowercase();
            if capitals && (i > 0 || first_too) {
                let mut chars = small.chars();
                chars
                    .next()
                    .map(|c| c.to_uppercase().chain(chars).collect())
                    .unwrap_or_default()
            } else {
                small
            }
        })
        .collect::<Vec<String>>()
        .join(sep)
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

fn recase_names(text: &str, join: fn(&[String]) -> String) -> String {
    let c: Vec<char> = text.chars().collect();
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        if !part(c[i]) {
            out.push(c[i]);
            i += 1;
            continue;
        }
        // A `-` between two letters or digits is in the name (`kebab-case`).
        let mut j = i;
        while j < c.len()
            && (part(c[j])
                || c[j] == '-'
                    && j > i
                    && c[j - 1].is_alphanumeric()
                    && c.get(j + 1).is_some_and(|n| n.is_alphanumeric()))
        {
            j += 1;
        }
        let name = &c[i..j];
        let lead = name.iter().take_while(|c| **c == '_').count();
        let trail = name[lead..].iter().rev().take_while(|c| **c == '_').count();
        let core = &name[lead..name.len() - trail];
        out.extend(&name[..lead]);
        if !core.is_empty() {
            out.push_str(&join(&name_words(core)));
        }
        out.extend(&name[name.len() - trail..]);
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn names_change_case() {
        let case = |text: &str, case: Case| {
            let mut b = Buffer::new(text);
            b.select_all();
            b.code_case(case);
            b.text()
        };
        let text = "parseHTTPRequest_v2 total_price(_private, user-name) MAX_SIZE";
        assert_eq!(
            case(text, Case::Snake),
            "parse_http_request_v2 total_price(_private, user_name) max_size"
        );
        assert_eq!(
            case(text, Case::Camel),
            "parseHttpRequestV2 totalPrice(_private, userName) maxSize"
        );
        assert_eq!(
            case(text, Case::Pascal),
            "ParseHttpRequestV2 TotalPrice(_Private, UserName) MaxSize"
        );
        assert_eq!(
            case(text, Case::Kebab),
            "parse-http-request-v2 total-price(_private, user-name) max-size"
        );
        assert_eq!(
            case(text, Case::Constant),
            "PARSE_HTTP_REQUEST_V2 TOTAL_PRICE(_PRIVATE, USER_NAME) MAX_SIZE"
        );
        // A minus between spaces stays; with the caret, the word under it.
        assert_eq!(case("a - b", Case::Pascal), "A - B");
        let mut b = with_caret("let nora|Petit = 1;");
        b.code_case(Case::Snake);
        assert_eq!(b.text(), "let nora_petit = 1;");
    }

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
    fn reads_how_a_text_is_indented() {
        let fallback = Indent::default();
        let two = "{\n  \"a\": {\n    \"b\": 1\n  },\n  \"c\": [\n    1\n  ]\n}\n";
        assert_eq!(
            Indent::detect(two, fallback),
            Some(Indent {
                tab_size: 2,
                insert_spaces: true
            })
        );
        let four = "fn main() {\n    if x {\n        y();\n    }\n}\n";
        assert_eq!(Indent::detect(four, fallback).map(|i| i.tab_size), Some(4));
        let tabs = "fn main() {\n\tif x {\n\t\ty();\n\t}\n}\n";
        assert_eq!(
            Indent::detect(tabs, fallback),
            Some(Indent {
                tab_size: 4,
                insert_spaces: false
            })
        );
        // Nothing indented: nothing to say.
        assert_eq!(Indent::detect("{\"a\":1,\"b\":[1,2]}", fallback), None);
        assert_eq!(Indent::detect("", fallback), None);
        // The stars of a block comment do not count.
        let doc = "/**\n * Doc.\n * More.\n */\nfn a() {\n  b();\n}\n";
        assert_eq!(Indent::detect(doc, fallback).map(|i| i.tab_size), Some(2));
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

    #[test]
    fn removes_accents_and_transposes() {
        let mut b = with_caret("Élodie mange une crème brûlée|");
        b.select_all();
        b.remove_accents();
        assert_eq!(b.text(), "Elodie mange une creme brulee");
        // The word of the caret; the case stays, the letters of two are two.
        let mut b = with_caret("let Œuv|re = \"straße\";");
        b.remove_accents();
        assert_eq!(b.text(), "let OEuvre = \"straße\";");
        assert_eq!(
            without_accents("Ñandú, garçon, Łódź, æ, ß"),
            "Nandu, garcon, Lodz, ae, ss"
        );
        // Around the caret, then the last two at the end of the line.
        let mut b = with_caret("fn|uction");
        b.transpose_characters();
        assert_eq!(show(&b), "fun|ction");
        let mut b = with_caret("teh|\nnext");
        b.transpose_characters();
        assert_eq!(show(&b), "the|\nnext");
        // At the start of a line, or with a selection: nothing.
        let mut b = with_caret("ab\n|cd");
        b.transpose_characters();
        assert_eq!(show(&b), "ab\n|cd");
        // Each caret on its own.
        let mut b = with_carets("ab|c\nxy|z");
        b.transpose_characters();
        assert_eq!(b.text(), "acb\nxzy");
        b.undo();
        assert_eq!(b.text(), "abc\nxyz");
    }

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
    fn block_comments_come_and_go() {
        let mut b = with_caret("  let a| = 1;  ");
        b.toggle_block_comment("/*", "*/");
        assert_eq!(
            show(&b),
            "  /* [let a = 1;] */  ",
            "the line, when nothing is selected"
        );
        b.toggle_block_comment("/*", "*/");
        assert_eq!(show(&b), "  [let a = 1;]  ");
        let mut b = Buffer::new("<p>x</p>");
        b.select_all();
        b.toggle_block_comment("<!--", "-->");
        assert_eq!(show(&b), "<!-- [<p>x</p>] -->");
        // The comment selected with its marks.
        b.select_all();
        b.toggle_block_comment("<!--", "-->");
        assert_eq!(show(&b), "[<p>x</p>]");
    }

    #[test]
    fn changes_case() {
        let mut b = with_caret("let hel|lo = 1;");
        b.change_case(true);
        assert_eq!(show(&b), "let [HELLO] = 1;", "the word of the caret");
        b.change_case(false);
        assert_eq!(show(&b), "let [hello] = 1;");
        let mut b = Buffer::new("straße");
        b.select_all();
        b.change_case(true);
        assert_eq!(
            show(&b),
            "[STRASSE]",
            "the selection follows the new length"
        );
        // Every caret.
        let mut b = with_carets("ab| c|d e");
        b.change_case(true);
        assert_eq!(b.text(), "AB CD e");
        b.undo();
        assert_eq!(b.text(), "ab cd e", "one step for every caret");
    }

    #[test]
    fn trims_the_ends_of_lines() {
        let mut b = with_caret("a  \n\tb|\t\nc");
        assert_eq!(b.trim_trailing_whitespace(), 2);
        assert_eq!(show(&b), "a\n\tb|\nc");
        assert_eq!(Buffer::new("x\ny").trim_trailing_whitespace(), 0);
    }

    #[test]
    fn replaces_ranges_in_one_step() {
        let mut b = Buffer::new("a.a.a");
        b.replace_ranges(&[0..1, 2..3, 4..5], "xy");
        assert_eq!(show(&b), "xy.xy.xy|");
        b.undo();
        assert_eq!(b.text(), "a.a.a");
    }
    fn with_carets(text: &str) -> Buffer {
        // Each `|` is a caret.
        let mut b = Buffer::new(&text.replace('|', ""));
        let mut at = Vec::new();
        for (i, c) in text.chars().enumerate() {
            if c == '|' {
                at.push(i - at.len());
            }
        }
        b.set_caret(at[0], false);
        for a in &at[1..] {
            b.toggle_caret(*a);
        }
        b
    }

    fn show_all(b: &Buffer) -> String {
        let mut t: Vec<char> = b.text().chars().collect();
        for s in b.selections().iter().rev() {
            if s.is_empty() {
                t.insert(s.head, '|');
            } else {
                let r = s.range();
                t.insert(r.end, ']');
                t.insert(r.start, '[');
            }
        }
        t.into_iter().collect()
    }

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
    fn a_read_only_buffer_refuses_every_change_but_lets_the_carets_move() {
        let mut b = with_caret("one| two");
        b.insert("!");
        b.set_read_only(true);
        assert!(!b.take_refused());
        let version = b.version();
        b.type_char('x');
        b.paste("pasted");
        b.backspace();
        b.newline();
        b.delete_lines();
        b.sort_lines(false);
        b.set_text("other");
        assert!(!b.undo());
        assert!(!b.step_numbers(1));
        assert_eq!(b.text(), "one! two");
        assert_eq!(b.version(), version);
        assert!(b.take_refused());
        assert!(!b.take_refused(), "said once");
        // Cut copies, and leaves the text.
        b.select(0, 3);
        assert_eq!(b.cut(), "one");
        assert_eq!(b.text(), "one! two");
        // The carets move, the file read again comes in.
        b.move_line_end(false);
        assert_eq!(b.caret_position(), (0, 8));
        b.load("read again");
        assert_eq!(b.text(), "read again");
        // Editable again.
        b.set_read_only(false);
        b.move_line_end(false);
        b.insert("!");
        assert_eq!(b.text(), "read again!");
    }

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

    #[test]
    fn text_is_written_as_sentences() {
        assert_eq!(
            sentence("hello NORA. how are you? FINE… thanks!"),
            "Hello nora. How are you? Fine… Thanks!"
        );
        // A figure or a point without a space does not end a sentence.
        assert_eq!(
            sentence("3 APPLES, 2.5 kg. e.g.fine"),
            "3 apples, 2.5 kg. E.g.fine"
        );
        assert_eq!(sentence("\"oui\", dit-elle."), "\"Oui\", dit-elle.");
        let mut b = Buffer::new("NORA PETIT. NORA@EXAMPLE.COM");
        b.select_all();
        b.sentence_case();
        assert_eq!(b.text(), "Nora petit. Nora@example.com");
        b.undo();
        assert_eq!(b.text(), "NORA PETIT. NORA@EXAMPLE.COM");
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
