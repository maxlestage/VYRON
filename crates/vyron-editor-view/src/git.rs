//! What Git says of a document: its base, its changed blocks, its blame.

use std::sync::Arc;
use vyron_editor::TextVersion;
use vyron_git::Hunk;

/// What the text of a file was at the last commit.
#[derive(Debug, Clone, Default)]
pub enum Base {
    /// Not known: no repository, or an ignored file.
    #[default]
    Unknown,
    /// The file is new: every line is added.
    New,
    /// Its lines at the last commit.
    Head(Arc<Vec<String>>),
}

/// The changes of a document against the last commit.
#[derive(Debug, Clone, Default)]
pub struct DocGit {
    /// The text at the last commit.
    pub base: Base,
    /// The commit `base` was read at.
    pub commit: Option<String>,
    /// The blocks of lines that changed.
    pub hunks: Arc<Vec<Hunk>>,
    /// Who wrote each line of the last commit.
    pub blame: Option<Arc<vyron_git::Blame>>,
    /// The version of the text the blocks were found for.
    pub version: Option<TextVersion>,
    /// The block whose card is open, from a click in the margin.
    pub open: Option<usize>,
    /// Where its card shows, on the screen.
    pub card_at: egui::Pos2,
}
