//! What a tool asks of the window it lives in.

use crate::ai_job::AiJob;
use crate::look::Palette;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use vyron_core::log::Level;
use vyron_core::{Language, Strings};

/// The window of VYRON, as a tool sees it: its texts, its messages, the
/// model of the settings, a file to pick, a new document to open.
pub trait Host {
    /// The texts of the interface, in the language of the settings.
    fn strings(&self) -> &'static Strings;
    /// Says something in the status bar and the log.
    fn say(&mut self, level: Level, text: String);
    /// Asks the model of the settings one question.
    fn ask_ai(&mut self, system: &str, question: String) -> AiJob;
    /// A file the person picks, from the project when one is open.
    fn pick_file(&mut self) -> Option<PathBuf>;
    /// Opens a new document holding this text.
    fn open_scratch(&mut self, text: &str, language: Language);
    /// What wakes the window when work done elsewhere has something to show.
    fn repaint(&self) -> Arc<OnceLock<egui::Context>>;
    /// How the window shows an answer of the model (its Markdown).
    fn answer_view(&self) -> AnswerView;
}

/// Draws an answer of the model.
pub type AnswerView = fn(&mut egui::Ui, &AiJob, &'static Strings, &Palette);
