//! The places the carets were, to go back to them (`Mod+U`) and forth
//! again (`Mod+Shift+U`): a caret added by `Mod+D` too many, a click
//! somewhere else, a jump.

use vyron_editor::{Buffer, Selection, TextVersion};

/// The places kept, at most.
const KEPT: usize = 100;

/// The carets of a document: the main one, and the others.
type Carets = (Selection, Vec<Selection>);

/// The places of the carets of a document while its text does not change.
#[derive(Debug, Clone, Default)]
pub struct CaretHistory {
    /// The carets seen last, and the version of the text then.
    last: Option<(Carets, TextVersion)>,
    /// Where they were, the latest last.
    back: Vec<Carets>,
    /// Where they were before going back.
    ahead: Vec<Carets>,
}

impl CaretHistory {
    /// Looks at the carets after a frame: when they moved, where they were
    /// is kept. A change of the text starts again from nothing (the undo of
    /// the text takes the carets with it).
    pub fn note(&mut self, buffer: &Buffer) {
        let now = buffer.carets();
        let version = buffer.version();
        match self.last.take() {
            Some((_, v)) if v != version => {
                self.back.clear();
                self.ahead.clear();
            }
            Some((was, _)) if was != now => {
                self.back.push(was);
                if self.back.len() > KEPT {
                    self.back.remove(0);
                }
                self.ahead.clear();
            }
            _ => {}
        }
        self.last = Some((now, version));
    }

    /// Puts the carets back where they were; whether they were somewhere.
    pub fn undo(&mut self, buffer: &mut Buffer) -> bool {
        self.step(buffer, true)
    }

    /// Goes forth again after `undo`; whether there was somewhere to go.
    pub fn redo(&mut self, buffer: &mut Buffer) -> bool {
        self.step(buffer, false)
    }

    fn step(&mut self, buffer: &mut Buffer, back: bool) -> bool {
        let (from, to) = if back {
            (&mut self.back, &mut self.ahead)
        } else {
            (&mut self.ahead, &mut self.back)
        };
        let Some((main, extra)) = from.pop() else {
            return false;
        };
        to.push(buffer.carets());
        buffer.set_carets(main, extra);
        self.last = Some((buffer.carets(), buffer.version()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carets_go_back_and_forth() {
        let mut b = Buffer::new("one two one two");
        let mut h = CaretHistory::default();
        h.note(&b);
        b.set_carets(Selection::caret(4), Vec::new());
        h.note(&b);
        b.set_carets(Selection::caret(4), vec![Selection::caret(12)]);
        h.note(&b);
        assert!(h.undo(&mut b));
        assert_eq!(b.caret_count(), 1);
        assert_eq!(b.selection().head, 4);
        assert!(h.undo(&mut b));
        assert_eq!(b.selection().head, 0);
        assert!(!h.undo(&mut b));
        h.note(&b);
        assert!(h.redo(&mut b));
        assert!(h.redo(&mut b));
        assert_eq!(b.caret_count(), 2);
        assert!(!h.redo(&mut b));
    }

    #[test]
    fn a_change_of_the_text_starts_again() {
        let mut b = Buffer::new("abc");
        let mut h = CaretHistory::default();
        h.note(&b);
        b.set_carets(Selection::caret(2), Vec::new());
        h.note(&b);
        b.insert("x");
        h.note(&b);
        assert!(!h.undo(&mut b));
    }
}
