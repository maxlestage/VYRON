//! The history of a document: undo, redo, and whether it is saved.

use super::*;

/// The most steps the history keeps.
const HISTORY: usize = 1000;

impl Buffer {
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

    /// Notes that the text of `version` is the one on the disk, even if it
    /// changed since: undo can then lead away from what is saved.
    pub fn mark_saved_at(&mut self, version: TextVersion) {
        if version == self.version {
            self.mark_saved();
        } else {
            self.saved_version = version;
        }
    }

    /// The version of the text: it changes with every change, and undo gives
    /// it back with the text.
    pub fn version(&self) -> TextVersion {
        self.version
    }

    pub(super) fn remember(&mut self, kind: Kind) {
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
        self.next_version = self.next_version.following();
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::with_caret;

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
    fn a_text_saved_and_changed_meanwhile_is_clean_only_where_it_was_saved() {
        let mut b = Buffer::new("a");
        b.move_doc_end(false);
        b.insert("b");
        let sent = b.version();
        b.undo();
        assert!(!b.is_dirty());
        // The disk has "ab" now.
        b.mark_saved_at(sent);
        assert!(b.is_dirty());
        b.redo();
        assert!(!b.is_dirty());
        // The step under way goes on when it is not what was saved.
        b.insert("c");
        b.insert("d");
        b.mark_saved_at(sent);
        b.insert("e");
        b.undo();
        assert_eq!(b.text(), "ab");
        assert!(!b.is_dirty());
        // It ends when it is.
        b.insert("c");
        b.mark_saved_at(b.version());
        b.insert("d");
        b.undo();
        assert_eq!(b.text(), "abc");
        assert!(!b.is_dirty());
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
}
