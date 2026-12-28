//! Inlay hints: what the language server worked out, written in grey in
//! the text — the type of a variable, the names of the parameters of a
//! call. They are asked when the typing pauses, for the document shown.

use crate::workbench::Workbench;
pub use vyron_editor_view::inlay::*;

impl Workbench {
    /// Asks the hints of the document shown when its text changed and the
    /// typing paused.
    pub(crate) fn inlay_tick(&mut self, ctx: &egui::Context) {
        if !self.config.settings.editor.inlay_hints {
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
        let hints = &doc.view.inlay;
        // On a big file, asked again once the lines shown leave those asked.
        let seen = crate::lsp::covers(hints.window.as_ref(), &doc.view.shown);
        if hints.version == Some(version) && !hints.refresh && seen {
            return;
        }
        if let Some((asked, at)) = hints.asked {
            let since = now - at;
            if hints.waiting && asked == version && since < PATIENCE {
                return;
            }
            let failed = hints.failed;
            let wait = if failed { RETRY } else { PAUSE };
            if since < wait {
                if !failed || hints.refresh || self.lsp_server_starting(index) {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        wait - since + 0.05,
                    ));
                }
                return;
            }
        }
        let asked = self.lsp_inlay_request(index);
        let hints = &mut self.docs[index].view.inlay;
        hints.asked = Some((version, now));
        hints.refresh = false;
        hints.waiting = asked;
        hints.failed = !asked;
        if !asked && self.lsp_server_starting(index) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(RETRY + 0.05));
        }
    }
}
