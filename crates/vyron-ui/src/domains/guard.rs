//! What keeps the work safe: the changes kept aside while working and
//! after a quit, the saving without being asked, and the files as last
//! seen on the disk.

use crate::workbench::Workbench;
use std::collections::HashMap;
use std::path::PathBuf;
use vyron_core::CommandId;

/// What keeps the work safe.
pub struct Guard {
    /// The documents with changes last kept aside (`hot_exit::signature`).
    pub(crate) kept: u64,
    /// Since when they differ from what was kept aside.
    pub(crate) keep_since: Option<f64>,
    /// The documents with changes being kept aside, in the background.
    pub(crate) keeping: Option<vyron_panel::task::Task<std::io::Result<()>>>,
    /// The file they are in, and those of the windows closed.
    pub(crate) aside: crate::hot_exit::Aside,
    /// Texts kept aside at the last quit, waiting for their file to be read.
    pub(crate) unsaved: HashMap<PathBuf, crate::hot_exit::Backup>,
    /// Saving without being asked.
    pub(crate) auto_save: crate::autosave::AutoSaveState,
    /// The files open, as last seen on the disk.
    pub(crate) disk: crate::disk::DiskState,
}

impl Default for Guard {
    fn default() -> Self {
        Self {
            kept: crate::hot_exit::signature([], &HashMap::new()),
            keep_since: None,
            keeping: None,
            aside: Default::default(),
            unsaved: HashMap::new(),
            auto_save: Default::default(),
            disk: Default::default(),
        }
    }
}

impl Workbench {
    /// Runs a command of what keeps the work safe; false when it is not one.
    pub(crate) fn run_guard(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ToggleAutoSave => self.toggle_auto_save(),
            _ => return false,
        }
        true
    }
}
