//! The other places of the symbol under the caret, as the language server
//! knows them: the same variable and not a word of a comment or a string
//! that happens to be spelled the same, the places it is given a value
//! told apart. Asked when the caret rests; while there is no answer, the
//! editor marks the words spelled the same.

use crate::workbench::Workbench;
pub use vyron_editor_view::symbol_marks::*;

impl Workbench {
    /// Asks the places of the symbol under the caret of the document shown
    /// once the caret rests.
    pub(crate) fn symbol_marks_tick(&mut self, ctx: &egui::Context) {
        if !self.config.settings.editor.highlight_occurrences {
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
        let ready = self.language.lsp.ready;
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
