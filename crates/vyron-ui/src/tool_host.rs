//! The window as the tools in their own crates see it ([`Host`]), and the
//! tools it holds.

use crate::look::Palette;
use crate::workbench::Workbench;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use vyron_core::log::Level;
use vyron_core::{Language, Strings};
use vyron_panel::ai_job::AiJob;
use vyron_panel::host::{AnswerView, Host};

impl Host for Workbench {
    fn strings(&self) -> &'static Strings {
        Workbench::strings(self)
    }

    fn say(&mut self, level: Level, text: String) {
        Workbench::say(self, level, text);
    }

    fn ask_ai(&mut self, system: &str, question: String) -> AiJob {
        Workbench::ask_ai(self, system, question)
    }

    fn pick_file(&mut self) -> Option<PathBuf> {
        let folder = self.tree.as_ref().map(|t| t.root().to_path_buf());
        self.dialogs.open_file(folder.as_deref())
    }

    fn open_scratch(&mut self, text: &str, language: Language) {
        Workbench::open_scratch(self, text, language);
    }

    fn repaint(&self) -> Arc<OnceLock<egui::Context>> {
        self.repaint.clone()
    }

    fn answer_view(&self) -> AnswerView {
        crate::ai_tools::answer
    }
}

impl Workbench {
    /// Opens the Security Toolkit.
    pub(crate) fn show_security_toolkit(&mut self) {
        self.security_toolkit.show(&self.security_lab.url);
    }

    /// Takes what the tools of the Security Toolkit found.
    pub(crate) fn security_toolkit_poll(&mut self) {
        // Its state is taken out while it works: the window is its host.
        let mut state = std::mem::take(&mut self.security_toolkit);
        state.poll(self);
        self.security_toolkit = state;
    }
}

/// The window of the Security Toolkit.
pub(crate) fn security_toolkit_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.security_toolkit.open {
        return;
    }
    let mut state = std::mem::take(&mut wb.security_toolkit);
    let closed = crate::security_toolkit::window(&mut state, wb, ctx, t, colors);
    wb.security_toolkit = state;
    if closed {
        wb.focus_editor = true;
    }
}
