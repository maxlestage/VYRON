//! A document being edited: its text, its selection, and the history of its
//! changes.
//!
//! Here is what it holds; what it does is in one module for each family.

mod carets;
mod case;
mod comments;
mod history;
mod lines;
mod moves;
mod paragraphs;
mod replace;
mod search;
#[cfg(test)]
mod testing;
mod typing;
mod version;
mod words;

pub use case::{Case, without_accents};
pub use lines::natural_order;
pub use replace::LineRewrite;
pub use version::TextVersion;

use std::ops::Range;

use crate::rope::Rope;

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
    version: TextVersion,
}

/// An edit made at every caret: it is one step of the history.
#[derive(Debug, Clone)]
struct Batch {
    selection: Selection,
    extra: Vec<Selection>,
    all_empty: bool,
    remembered: bool,
}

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
    version: TextVersion,
    next_version: TextVersion,
    saved_version: TextVersion,
    /// How the text is indented.
    pub indent: Indent,
    /// Whether a new line goes on the list of the line before (Markdown):
    /// `- `, `1. `, `- [ ] `, `> `.
    pub lists: bool,
    /// Whether a new line goes one level deeper after the words that open a
    /// block in a script of a shell.
    pub shell: bool,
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
    version: TextVersion,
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
            extra: Vec::new(),
            batch: None,
            preferred_column: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last: Kind::Other,
            version: TextVersion::default(),
            next_version: TextVersion::default().following(),
            saved_version: TextVersion::default(),
            indent: Indent::default(),
            lists: false,
            shell: false,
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
