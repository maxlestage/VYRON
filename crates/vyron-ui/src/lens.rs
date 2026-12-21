//! Code lenses: what the language server offers at the end of the line of
//! a function — run it, its tests, its references, its implementations.
//! They are asked when the typing pauses, for the document shown; a click
//! does what they say.

use crate::workbench::Workbench;
pub use vyron_editor_view::lens::*;

impl Workbench {
    /// Asks the lenses of the document shown when its text changed and the
    /// typing paused.
    pub(crate) fn lens_tick(&mut self, ctx: &egui::Context) {
        if !self.config.settings.editor.code_lens {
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
        let lenses = &doc.view.lens;
        if lenses.version == Some(version) && !lenses.refresh {
            return;
        }
        if let Some((asked, at)) = lenses.asked {
            let since = now - at;
            if lenses.waiting && asked == version && since < PATIENCE {
                return;
            }
            let failed = lenses.failed;
            let wait = if failed { RETRY } else { PAUSE };
            if since < wait {
                if !failed || self.lsp_server_starting(index) {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        wait - since + 0.05,
                    ));
                }
                return;
            }
        }
        let asked = self.lsp_lens_request(index);
        let lenses = &mut self.docs[index].view.lens;
        lenses.asked = Some((version, now));
        lenses.refresh = false;
        lenses.waiting = asked;
        lenses.failed = !asked;
        if !asked && self.lsp_server_starting(index) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(RETRY + 0.05));
        }
    }
}
