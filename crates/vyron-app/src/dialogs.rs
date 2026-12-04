//! The dialogs of the system, to open and save files.

use std::path::{Path, PathBuf};
use vyron_ui::Dialogs;

/// The open and save dialogs of the system.
pub struct SystemDialogs;

fn dialog(folder: Option<&Path>) -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new();
    match folder {
        Some(f) => dialog.set_directory(f),
        None => dialog,
    }
}

impl Dialogs for SystemDialogs {
    fn open_file(&mut self, folder: Option<&Path>) -> Option<PathBuf> {
        dialog(folder).pick_file()
    }

    fn open_folder(&mut self, folder: Option<&Path>) -> Option<PathBuf> {
        dialog(folder).pick_folder()
    }

    fn save_file(&mut self, folder: Option<&Path>, name: &str) -> Option<PathBuf> {
        dialog(folder).set_file_name(name).save_file()
    }
}
