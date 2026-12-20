//! The folders git must not be run in: those the person has not trusted
//! yet. Their `.git/config` could make git run a program of theirs
//! (`core.fsmonitor`, a filter driver, a `textconv`) as soon as VYRON asks
//! for the status, the history or a blame. While a folder is in this list,
//! [`Repo::discover`](crate::Repo::discover) finds no repository there and
//! runs nothing.
//!
//! The list is of the folders refused, not of those allowed: what no one
//! asked about (a tool, a test) runs as before.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

static UNTRUSTED: RwLock<Vec<PathBuf>> = RwLock::new(Vec::new());

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Git is not run in `folder` nor in what it holds, until [`trust`].
pub fn distrust(folder: &Path) {
    let folder = canonical(folder);
    if let Ok(mut list) = UNTRUSTED.write()
        && !list.contains(&folder)
    {
        list.push(folder);
    }
}

/// Git may run in `folder` again.
pub fn trust(folder: &Path) {
    let folder = canonical(folder);
    if let Ok(mut list) = UNTRUSTED.write() {
        list.retain(|f| *f != folder);
    }
}

/// Whether git may run in `dir`: it is in no folder not trusted.
pub fn allowed(dir: &Path) -> bool {
    let dir = canonical(dir);
    UNTRUSTED
        .read()
        .map(|list| !list.iter().any(|f| dir.starts_with(f)))
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_not_trusted_has_no_repository_until_it_is() {
        let dir = std::env::temp_dir().join(format!("vyron-git-trust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let ok = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return; // No git here.
        }
        assert!(crate::Repo::discover(&dir).is_some());
        distrust(&dir);
        assert!(!allowed(&dir.join("src")));
        assert!(crate::Repo::discover(&dir).is_none());
        assert!(crate::Repo::discover(&dir.join("src")).is_none());
        // A folder beside it is not concerned.
        let other = std::env::temp_dir();
        assert!(allowed(&other));
        // Nor does any of its calls that take a folder.
        assert!(crate::user_name(&dir).is_none());
        assert!(crate::worktree::state(&dir).is_err());
        trust(&dir);
        assert!(crate::Repo::discover(&dir).is_some());
        assert!(crate::worktree::state(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
