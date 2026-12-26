//! What a work did to the files, told once, when it is over.

use crate::DocumentId;
use std::path::{Path, PathBuf};

/// Who wrote. It is only a fact to show: no right, and nothing of what is
/// read again, comes from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum By {
    /// The person: a save, the explorer, what they put back.
    Person,
    /// A model, as it works or once the person accepted.
    Agent,
    /// A tool of VYRON.
    Tool,
    /// Git, or the folder of an online project.
    Git,
}

/// What happened to a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// It was not there.
    Created,
    /// It was there, with another content.
    Written,
    /// It is not there any more.
    Deleted,
    /// It was at another place.
    Moved {
        /// This place.
        from: PathBuf,
    },
}

/// A file, or a folder with all that is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Its path, as the disk names it.
    pub path: PathBuf,
    /// What happened to it.
    pub what: What,
}

/// What a work did.
#[must_use = "nobody knows of these files until they are told"]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    /// Who did it.
    pub by: By,
    /// The files and folders that are known, in the order it was done.
    pub files: Vec<Change>,
    /// Folders where anything may have changed, and nobody knows what.
    pub under: Vec<PathBuf>,
    /// The document the text comes from: it has it already.
    pub document: Option<DocumentId>,
}

impl Changes {
    /// Nothing yet.
    pub fn new(by: By) -> Changes {
        Changes {
            by,
            files: Vec::new(),
            under: Vec::new(),
            document: None,
        }
    }

    /// One file.
    pub fn one(by: By, path: impl Into<PathBuf>, what: What) -> Changes {
        let mut changes = Changes::new(by);
        changes.note(path, what);
        changes
    }

    /// Anything, in this folder.
    pub fn anything_in(by: By, folder: impl Into<PathBuf>) -> Changes {
        let mut changes = Changes::new(by);
        changes.under.push(folder.into());
        changes
    }

    /// Whether nothing was done.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.under.is_empty()
    }

    /// Adds what was just done. A file is told once, as it ended.
    pub fn note(&mut self, path: impl Into<PathBuf>, what: What) {
        let path = path.into();
        let before = self.files.iter().rposition(|c| c.path == path);
        let what = match (before.map(|i| &self.files[i].what), what) {
            // Moved here, then written: both are to be known.
            (Some(What::Moved { .. }), what) => {
                self.files.push(Change { path, what });
                return;
            }
            (Some(What::Created), What::Written) => What::Created,
            (Some(What::Deleted), What::Created) => What::Written,
            (_, what) => what,
        };
        if let Some(i) = before {
            self.files.remove(i);
        }
        self.files.push(Change { path, what });
    }

    /// Adds what came after, of the same origin; given back when it is of
    /// another one, or comes from a document.
    pub fn join(&mut self, after: Changes) -> Result<(), Changes> {
        if self.by != after.by || self.document != after.document {
            return Err(after);
        }
        for change in after.files {
            self.note(change.path, change.what);
        }
        for folder in after.under {
            if !self.under.contains(&folder) {
                self.under.push(folder);
            }
        }
        Ok(())
    }

    /// The files and folders known, each with the place it left.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().flat_map(|c| {
            let left = match &c.what {
                What::Moved { from } => Some(from.as_path()),
                _ => None,
            };
            left.into_iter().chain([c.path.as_path()])
        })
    }

    /// Whether `path` is one of the files known, or in one of the folders.
    pub fn names(&self, path: &Path) -> bool {
        self.paths().any(|known| path.starts_with(known))
    }

    /// Whether anything may have happened to `path`.
    pub fn may_reach(&self, path: &Path) -> bool {
        self.under.iter().any(|folder| path.starts_with(folder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whats(changes: &Changes) -> Vec<(&str, &What)> {
        let files = changes.files.iter();
        files.map(|c| (c.path.to_str().unwrap(), &c.what)).collect()
    }

    #[test]
    fn a_file_is_told_once_as_it_ended() {
        let mut changes = Changes::new(By::Agent);
        assert!(changes.is_empty());
        changes.note("a", What::Written);
        changes.note("b", What::Created);
        changes.note("a", What::Written);
        changes.note("b", What::Written);
        changes.note("c", What::Deleted);
        changes.note("c", What::Created);
        changes.note("d", What::Created);
        changes.note("d", What::Deleted);
        let expected = [
            ("a", &What::Written),
            ("b", &What::Created),
            ("c", &What::Written),
            ("d", &What::Deleted),
        ];
        assert_eq!(whats(&changes), expected);
    }

    #[test]
    fn a_file_moved_then_written_is_both() {
        let moved = || What::Moved { from: "a".into() };
        let mut changes = Changes::one(By::Person, "b", moved());
        changes.note("b", What::Written);
        assert_eq!(whats(&changes), [("b", &moved()), ("b", &What::Written)]);
    }

    #[test]
    fn only_what_has_one_origin_is_joined() {
        let mut changes = Changes::one(By::Agent, "a", What::Created);
        let more = Changes::one(By::Agent, "a", What::Written);
        assert_eq!(changes.join(more), Ok(()));
        for _ in 0..2 {
            let more = Changes::anything_in(By::Agent, "shop");
            assert_eq!(changes.join(more), Ok(()));
        }
        assert_eq!(whats(&changes), [("a", &What::Created)]);
        assert_eq!(changes.under, [PathBuf::from("shop")]);
        let git = Changes::anything_in(By::Git, "shop");
        assert_eq!(changes.join(git.clone()), Err(git));
        let mut saved = Changes::one(By::Agent, "a", What::Written);
        saved.document = Some(crate::DocumentIds::default().give());
        assert_eq!(changes.join(saved.clone()), Err(saved));
    }

    #[test]
    fn a_folder_goes_with_what_is_in_it() {
        let gone = Changes::one(By::Person, "shop/old", What::Deleted);
        assert!(gone.names(Path::new("shop/old/cart.rs")));
        assert!(!gone.names(Path::new("shop/older.rs")));
        assert!(!gone.may_reach(Path::new("shop/old/cart.rs")));
        let git = Changes::anything_in(By::Git, "shop");
        assert!(git.may_reach(Path::new("shop/cart.rs")) && !git.names(Path::new("shop/cart.rs")));
    }
}
