//! The window as the tools in their own crates see it ([`Host`]), and the
//! tools it holds.

use crate::look::Palette;
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use vyron_core::log::Level;
use vyron_core::{Language, Strings};
use vyron_filesystem::Exclude;
use vyron_panel::ai_job::AiJob;
use vyron_panel::host::{AnswerView, CodeView, Host, MarkdownView};
use vyron_panel::tool::Tool;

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

    fn markdown_view(&self) -> MarkdownView {
        markdown
    }

    fn code_view(&self) -> CodeView {
        crate::markdown::code_job
    }

    fn root(&self) -> Option<PathBuf> {
        self.tree.as_ref().map(|t| t.root().to_path_buf())
    }

    fn active_path(&self) -> Option<PathBuf> {
        self.active_document().and_then(|d| d.path.clone())
    }

    fn selected_text(&self) -> Option<String> {
        let text = self.active_document()?.buffer.selected_text();
        (!text.is_empty()).then_some(text)
    }

    fn document_text(&self) -> Option<String> {
        Some(self.active_document()?.buffer.text())
    }

    fn active_language(&self) -> Option<Language> {
        Some(self.active_document()?.language)
    }

    fn active_title(&self) -> Option<String> {
        Some(self.active_document()?.title())
    }

    fn find_in_file(&mut self, query: String, regex: bool, case_sensitive: bool) {
        self.open_find(false);
        if let Some(find) = self.find.as_mut() {
            find.query = query;
            find.regex = regex;
            find.whole_word = false;
            find.case_sensitive = case_sensitive;
        }
    }

    fn focus_editor(&mut self) {
        self.focus_editor = true;
    }

    fn document_version(&self, path: &Path) -> Option<(u64, u64)> {
        let d = self.docs.iter().find(|d| d.path.as_deref() == Some(path))?;
        Some((d.id, d.buffer.version()))
    }

    fn document_text_of(&self, path: &Path) -> Option<String> {
        let d = self.docs.iter().find(|d| d.path.as_deref() == Some(path))?;
        Some(d.buffer.text())
    }

    fn replace_document_text(&mut self, path: &Path, text: &str) -> bool {
        let Some(i) = self
            .docs
            .iter()
            .position(|d| d.path.as_deref() == Some(path))
        else {
            return false;
        };
        self.docs[i].buffer.set_text(text);
        self.activate(i);
        true
    }

    fn git_repo(&self) -> Option<vyron_git::Repo> {
        self.git.repo.clone()
    }

    fn history_dir(&self) -> Option<PathBuf> {
        self.paths
            .as_ref()
            .filter(|_| self.settings.files.local_history)
            .map(|p| p.history.clone())
    }

    fn kept_file(&self, name: &str) -> Option<PathBuf> {
        Some(self.paths.as_ref()?.state.with_file_name(name))
    }

    fn journal_paused(&self) -> bool {
        self.state.journal_paused
    }

    fn set_journal_paused(&mut self, paused: bool) {
        self.state.journal_paused = paused;
        self.save_state();
    }

    fn excluded(&self) -> Vec<String> {
        self.settings.files.exclude.clone()
    }

    fn exclude(&self) -> Arc<Exclude> {
        self.exclude.clone()
    }

    fn open_project(&mut self, folder: PathBuf) {
        Workbench::open_folder(self, folder);
    }

    fn open_file(&mut self, path: PathBuf, line: usize, column: usize) {
        self.open_at(path, line, column);
    }

    fn open_path(&mut self, path: PathBuf) {
        Workbench::open_path(self, path);
    }

    fn is_unsaved(&self, path: &Path) -> bool {
        self.docs
            .iter()
            .any(|d| d.path.as_deref() == Some(path) && d.buffer.is_dirty())
    }

    fn reload_from_disk(&mut self, path: &Path) {
        Workbench::reload_from_disk(self, path);
    }

    fn refresh_explorer(&mut self) {
        Workbench::refresh_explorer(self);
    }

    fn run_in_terminal(&mut self, title: String, command: String) {
        self.terminal_task(title, command);
    }

    fn send_http_at_caret(&mut self) {
        Workbench::send_http_at_caret(self);
    }
}

/// Markdown, as the window draws it.
fn markdown(ui: &mut egui::Ui, text: &str, t: &'static Strings, colors: &Palette) {
    let blocks = crate::markdown::parse(text);
    crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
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

impl Workbench {
    /// Opens a new document with a text.
    pub(crate) fn open_scratch(&mut self, text: &str, language: Language) {
        self.new_document();
        if let Some(d) = self.active_document_mut() {
            d.buffer.set_text(text);
            d.language = language;
        }
        self.focus_editor = true;
    }

    /// Opens Database Studio and looks for the project's databases.
    pub(crate) fn show_database_studio(&mut self) {
        let mut state = std::mem::take(&mut self.database);
        state.show(self);
        self.database = state;
    }

    /// Opens the Model Studio, with the files of the project.
    pub(crate) fn show_model_studio(&mut self) {
        let mut state = std::mem::take(&mut self.model_studio);
        state.show(self);
        self.model_studio = state;
    }

    /// Opens Game Studio and reads the project.
    pub(crate) fn show_game_studio(&mut self) {
        let mut state = std::mem::take(&mut self.game_studio);
        state.show(self);
        self.game_studio = state;
    }
}

/// The window of Game Studio.
pub(crate) fn game_studio_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.game_studio.open {
        return;
    }
    let mut state = std::mem::take(&mut wb.game_studio);
    let closed = crate::game_studio::window(&mut state, wb, ctx, t, colors);
    wb.game_studio = state;
    if closed {
        wb.focus_editor = true;
    }
}

/// The window of the Model Studio.
pub(crate) fn model_studio_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.model_studio.open {
        return;
    }
    let mut state = std::mem::take(&mut wb.model_studio);
    let closed = crate::model_studio::window(&mut state, wb, ctx, t, colors);
    wb.model_studio = state;
    if closed {
        wb.focus_editor = true;
    }
}

/// The window of Database Studio.
pub(crate) fn database_studio_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.database.open {
        return;
    }
    let mut state = std::mem::take(&mut wb.database);
    let closed = crate::database_studio::window(&mut state, wb, ctx, t, colors);
    wb.database = state;
    if closed {
        wb.focus_editor = true;
    }
}

impl Workbench {
    /// Opens a tool of its own window.
    pub(crate) fn show_tool<T: Tool>(&mut self, pick: fn(&mut Workbench) -> &mut T) {
        // Its state is taken out while it works: the window is its host.
        let mut state = std::mem::take(pick(self));
        state.show(self);
        *pick(self) = state;
    }

    /// Asks a tool to do something, the window as its host.
    pub(crate) fn with_tool<T: Default>(
        &mut self,
        pick: fn(&mut Workbench) -> &mut T,
        act: impl FnOnce(&mut T, &mut dyn Host),
    ) {
        let mut state = std::mem::take(pick(self));
        act(&mut state, self);
        *pick(self) = state;
    }

    /// Takes what the work of a tool found.
    pub(crate) fn poll_tool<T: Tool>(&mut self, pick: fn(&mut Workbench) -> &mut T) {
        let mut state = std::mem::take(pick(self));
        state.poll(self);
        *pick(self) = state;
    }
}

/// The window of a tool, when it is open.
pub(crate) fn tool_window<T: Tool>(
    wb: &mut Workbench,
    pick: fn(&mut Workbench) -> &mut T,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !pick(wb).is_open() {
        return;
    }
    let mut state = std::mem::take(pick(wb));
    let closed = state.window(wb, ctx, t, colors);
    *pick(wb) = state;
    if closed {
        wb.focus_editor = true;
    }
}
