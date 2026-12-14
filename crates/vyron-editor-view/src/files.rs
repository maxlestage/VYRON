//! A file dragged from the explorer.

use std::path::PathBuf;

/// A file or a folder dragged in the explorer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dragged(pub PathBuf);
