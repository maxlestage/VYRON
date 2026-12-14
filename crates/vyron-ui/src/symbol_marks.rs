//! The other places of the symbol under the caret, as the language server
//! knows them: the same variable and not a word of a comment or a string
//! that happens to be spelled the same, the places it is given a value
//! told apart. Asked when the caret rests; while there is no answer, the
//! editor marks the words spelled the same.

use crate::workbench::Workbench;
use std::sync::Arc;

/// How long the caret rests before asking.
const PAUSE: f64 = 0.25;
/// How long an answer is awaited before asking again.
const PATIENCE: f64 = 10.0;

/// A place of the symbol, on one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// The line, from 0.
    pub line: usize,
    /// Its first character in the line.
    pub start: usize,
    /// The character after it.
    pub end: usize,
    /// The symbol is given a value there.
    pub write: bool,
}

/// Where the caret is: the version of the text and the character.
type Key = (u64, usize);

/// The places of the symbol under the caret of a document.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    /// The places, in the order of the text.
    pub list: Arc<Vec<Mark>>,
    /// Where the caret was when they were worked out.
    pub(crate) answered_for: Option<Key>,
    /// Where the caret came to rest, and when.
    seen: Option<(Key, f64)>,
    /// Where the caret was when they were last asked, and when.
    asked: Option<(Key, f64)>,
    /// An answer is awaited.
    pub(crate) waiting: bool,
    /// No server could answer when they were asked, with the count of the
    /// servers ready then: asked again once one more is.
    no_server: Option<u64>,
}

impl Marks {
    /// The places to show for the caret at `caret` (its line and column
    /// too) in the version `version` of the text: None when the server has
    /// not said, or found nothing there.
    pub fn at(
        &self,
        version: u64,
        caret: usize,
        line: usize,
        column: usize,
    ) -> Option<&Arc<Vec<Mark>>> {
        let (v, at) = self.answered_for?;
        if v != version || self.list.is_empty() {
            return None;
        }
        // Still on the same symbol: its places stay.
        let on = at == caret
            || self
                .list
                .iter()
                .any(|m| m.line == line && m.start <= column && column <= m.end);
        on.then_some(&self.list)
    }

    /// The answer for a place of the caret.
    pub(crate) fn answered(&mut self, version: u64, caret: usize, list: Vec<Mark>) {
        self.list = Arc::new(list);
        self.answered_for = Some((version, caret));
        self.waiting = false;
    }

    /// The places of a line.
    pub fn of_line(list: &[Mark], line: usize) -> impl Iterator<Item = &Mark> {
        let from = list.partition_point(|m| m.line < line);
        list[from..].iter().take_while(move |m| m.line == line)
    }
}

impl Workbench {
    /// Asks the places of the symbol under the caret of the document shown
    /// once the caret rests.
    pub(crate) fn symbol_marks_tick(&mut self, ctx: &egui::Context) {
        if !self.settings.editor.highlight_occurrences {
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let now = self.now;
        let doc = &self.docs[index];
        if doc.path.is_none() || doc.buffer.caret_count() > 1 {
            return;
        }
        let selection = doc.buffer.selection();
        if selection.anchor != selection.head {
            return;
        }
        let version = doc.buffer.version();
        let caret = selection.head;
        let key = (version, caret);
        let (line, column) = doc.buffer.caret_position();
        let marks = &doc.view.symbol_marks;
        if marks.answered_for == Some(key) || marks.at(version, caret, line, column).is_some() {
            return;
        }
        let rested = match marks.seen {
            Some((k, at)) if k == key => now - at,
            _ => {
                self.docs[index].view.symbol_marks.seen = Some((key, now));
                0.0
            }
        };
        if rested < PAUSE {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(PAUSE - rested + 0.02));
            return;
        }
        let ready = self.lsp.ready;
        let marks = &self.docs[index].view.symbol_marks;
        if let Some((k, at)) = marks.asked
            && k == key
            && (!marks.waiting || now - at < PATIENCE)
            && marks.no_server.is_none_or(|r| r == ready)
        {
            // Asked already: awaited, or no server could answer (and none
            // became ready since).
            return;
        }
        let asked = self.lsp_symbol_marks_request(index);
        let marks = &mut self.docs[index].view.symbol_marks;
        marks.asked = Some((key, now));
        marks.waiting = asked;
        marks.no_server = (!asked).then_some(ready);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(line: usize, start: usize, end: usize) -> Mark {
        Mark {
            line,
            start,
            end,
            write: false,
        }
    }

    #[test]
    fn the_places_stay_while_the_caret_is_on_the_symbol() {
        let mut m = Marks::default();
        assert!(m.at(1, 10, 0, 10).is_none());
        m.answered(1, 10, vec![mark(0, 8, 13), mark(2, 4, 9), mark(2, 12, 17)]);
        assert_eq!(m.at(1, 10, 0, 10).map(|l| l.len()), Some(3));
        // Further along the same name, or at its end.
        assert!(m.at(1, 13, 0, 13).is_some());
        assert!(m.at(1, 44, 2, 15).is_some());
        // Elsewhere, or once the text changed.
        assert!(m.at(1, 20, 0, 20).is_none());
        assert!(m.at(2, 10, 0, 10).is_none());
        assert_eq!(Marks::of_line(&m.list, 2).count(), 2);
        assert_eq!(Marks::of_line(&m.list, 1).count(), 0);
        // Nothing found: the words spelled the same are shown instead.
        m.answered(1, 10, Vec::new());
        assert!(m.at(1, 10, 0, 10).is_none());
    }
}
