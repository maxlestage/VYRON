//! Semantic coloring: the language server says what each name is — a
//! parameter, a field, a type, a function — and the editor colors it so,
//! over the colors of the syntax, which only see how the text is written.
//! Asked when the typing pauses, for the document shown.

use crate::workbench::Workbench;
pub use vyron_editor_view::semantic::*;

impl Workbench {
    /// Asks the colors of the document shown when its text changed and the
    /// typing paused.
    pub(crate) fn semantic_tick(&mut self, ctx: &egui::Context) {
        if !self.config.settings.editor.semantic_highlighting {
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let now = self.now;
        let doc = &self.docs[index];
        if doc.path.is_none() {
            return;
        }
        let version = doc.buffer.version();
        let colors = &doc.view.semantic;
        // On a big file, asked again once the lines shown leave those asked.
        let seen = crate::lsp::covers(colors.window.as_ref(), &doc.view.shown);
        if colors.version.is_some_and(|(v, _)| v == version) && !colors.refresh && seen {
            return;
        }
        if let Some((asked, at)) = colors.asked {
            let since = now - at;
            if colors.waiting && asked == version && since < PATIENCE {
                return;
            }
            let failed = colors.failed;
            let wait = if failed { RETRY } else { PAUSE };
            if since < wait {
                if !failed || colors.refresh || self.lsp_server_starting(index) {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        wait - since + 0.05,
                    ));
                }
                return;
            }
        }
        let Some(asked) = self.lsp_semantic_request(index) else {
            // Nothing to ask: the colors of the syntax are enough.
            let lines = self.docs[index].buffer.rope().len_lines();
            let colors = &mut self.docs[index].view.semantic;
            colors.answered(version, lines, Vec::new(), None);
            colors.asked = Some((version, now));
            colors.refresh = false;
            return;
        };
        let colors = &mut self.docs[index].view.semantic;
        colors.asked = Some((version, now));
        colors.refresh = false;
        colors.waiting = asked;
        colors.failed = !asked;
        if !asked && self.lsp_server_starting(index) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(RETRY + 0.05));
        }
    }
}
