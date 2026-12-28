//! What changed from a version to another.

use crate::version::{Piece, Version};
use std::collections::BTreeMap;

/// A file that is not the same in two versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Its path in the project.
    pub path: String,
    /// What happened to it.
    pub what: What,
}

/// What happened to a file, with its sizes in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// It was not there.
    Added(u64),
    /// It is not there any more.
    Gone(u64),
    /// Its content changed: its size before, and now.
    Changed(u64, u64),
    /// Its content is the same, but it can be run now, or not any more.
    Runs(bool),
}

/// The files that changed from `old` to `new`, by their path.
pub fn compare(old: &Version, new: &Version) -> Vec<Difference> {
    let by_path = |version: &Version| -> BTreeMap<String, Piece> {
        let files = version.files.iter().cloned();
        files.map(|file| (file.path.clone(), file)).collect()
    };
    let (old, mut new) = (by_path(old), by_path(new));
    let mut all = BTreeMap::new();
    for (path, was) in old {
        let what = match new.remove(&path) {
            None => What::Gone(was.size),
            Some(is) if is.print != was.print => What::Changed(was.size, is.size),
            Some(is) if is.runs != was.runs => What::Runs(is.runs),
            Some(_) => continue,
        };
        all.insert(path, what);
    }
    all.extend(
        new.into_iter()
            .map(|(path, is)| (path, What::Added(is.size))),
    );
    all.into_iter()
        .map(|(path, what)| Difference { path, what })
        .collect()
}
