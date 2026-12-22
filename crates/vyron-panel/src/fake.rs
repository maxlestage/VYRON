//! A window that does nothing but keep what it was asked: the host of a
//! tool in its tests, with the texts in English.

use crate::ai_job::AiJob;
use crate::host::{AnswerView, CodeView, Host, MarkdownView};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use vyron_core::log::Level;
use vyron_core::{Language, Locale, Strings};

/// The host of the window: a project at `root`, and what it was asked.
#[derive(Default)]
pub struct Fake {
    /// The folder of the project, if one is open.
    pub root: Option<PathBuf>,
    /// The file of the active tab.
    pub active: Option<PathBuf>,
    /// What the tool said, in order.
    pub said: Vec<(Level, String)>,
    /// The files it opened.
    pub opened: Vec<PathBuf>,
    /// What it ran in the terminal: title and command.
    pub terminal: Vec<(String, String)>,
}

impl Host for Fake {
    fn strings(&self) -> &'static Strings {
        Locale::En.strings()
    }
    fn say(&mut self, level: Level, text: String) {
        self.said.push((level, text));
    }
    fn ask_ai(&mut self, _: &str, _: String) -> AiJob {
        unreachable!("no model in these tests")
    }
    fn pick_file(&mut self) -> Option<PathBuf> {
        None
    }
    fn open_scratch(&mut self, _: &str, _: Language) {}
    fn repaint(&self) -> Arc<OnceLock<egui::Context>> {
        Arc::new(OnceLock::new())
    }
    fn answer_view(&self) -> AnswerView {
        unreachable!()
    }
    fn markdown_view(&self) -> MarkdownView {
        unreachable!()
    }
    fn code_view(&self) -> CodeView {
        unreachable!()
    }
    fn root(&self) -> Option<PathBuf> {
        self.root.clone()
    }
    fn active_path(&self) -> Option<PathBuf> {
        self.active.clone()
    }
    fn kept_file(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn journal_paused(&self) -> bool {
        false
    }
    fn set_journal_paused(&mut self, _: bool) {}
    fn excluded(&self) -> Vec<String> {
        Vec::new()
    }
    fn exclude(&self) -> Arc<vyron_filesystem::Exclude> {
        unreachable!()
    }
    fn open_project(&mut self, _: PathBuf) {}
    fn open_file(&mut self, path: PathBuf, _: usize, _: usize) {
        self.opened.push(path);
    }
    fn open_path(&mut self, path: PathBuf) {
        self.opened.push(path);
    }
    fn selected_text(&self) -> Option<String> {
        None
    }
    fn document_text(&self) -> Option<String> {
        None
    }
    fn active_language(&self) -> Option<Language> {
        None
    }
    fn active_title(&self) -> Option<String> {
        None
    }
    fn find_in_file(&mut self, _: String, _: bool, _: bool) {}
    fn focus_editor(&mut self) {}
    fn document_version(&self, _: &Path) -> Option<(u64, u64)> {
        None
    }
    fn document_text_of(&self, _: &Path) -> Option<String> {
        None
    }
    fn replace_document_text(&mut self, _: &Path, _: &str) -> bool {
        false
    }
    fn git_repo(&self) -> Option<vyron_git::Repo> {
        None
    }
    fn ignored_folders(&self) -> fn(&Path) -> Vec<PathBuf> {
        |root| vec![root.join("ignored")]
    }
    fn history_dir(&self) -> Option<PathBuf> {
        None
    }
    fn is_unsaved(&self, _: &Path) -> bool {
        false
    }
    fn reload_from_disk(&mut self, _: &Path) {}
    fn refresh_explorer(&mut self) {}
    fn run_in_terminal(&mut self, title: String, command: String) {
        self.terminal.push((title, command));
    }
    fn send_http_at_caret(&mut self) {}
}
