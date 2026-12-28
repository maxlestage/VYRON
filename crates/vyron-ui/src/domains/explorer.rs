//! The explorer: the tree of the folder, what it hides and nests, the
//! files being named, copied, cut or trashed, the keyboard in it, and its
//! commands.

use crate::workbench::{LeftView, Workbench};
use std::path::PathBuf;
use std::sync::Arc;
use vyron_core::CommandId;
use vyron_filesystem::{Exclude, FileTree, Nesting};

/// What the explorer keeps.
#[derive(Default)]
pub struct Explorer {
    /// The tree of the folder open, once read.
    pub(crate) tree: Option<FileTree>,
    /// The files the explorer and the searches leave out.
    pub(crate) exclude: Arc<Exclude>,
    /// The files shown under another one (`Cargo.lock` under `Cargo.toml`).
    pub(crate) nesting: Arc<Nesting>,
    /// The window that asks for the name of a new file, a new folder, a rename.
    pub(crate) naming: Option<crate::files::NameBox>,
    /// A file or a folder copied or cut in the explorer.
    pub(crate) file_clip: Option<crate::files::FileClip>,
    /// The explorer at the keyboard: its row, its rows.
    pub(crate) keys: crate::explorer_keys::ExplorerKeys,
    /// What is about to go to the trash, once confirmed.
    pub(crate) trashing: Option<PathBuf>,
    /// What the trash refused, while the person is asked what to do.
    pub(crate) refused: Option<crate::files::Refused>,
    /// Copies and trashings running on threads of their own.
    pub(crate) file_jobs: Vec<crate::files::FileJob>,
}

impl Workbench {
    /// Runs a command of the explorer; false when it is not one.
    pub(crate) fn run_explorer(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ShowExplorer => {
                self.layout.left = LeftView::Explorer;
                if !self.config.settings.layout.left_sidebar {
                    self.change_settings(|s| s.layout.left_sidebar = true);
                }
                // The keyboard goes there, on the file being edited.
                if self.explorer.tree.is_some()
                    && let Some(ctx) = self.repaint.get().cloned()
                {
                    let here = self.active_document().and_then(|d| d.path.clone());
                    self.focus_explorer(&ctx, here.or(self.explorer.keys.cursor.clone()));
                }
            }
            CommandId::RefreshExplorer => self.refresh_explorer(),
            _ => return false,
        }
        true
    }
}
