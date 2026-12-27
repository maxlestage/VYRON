//! The folders git must not be run in: those the person has not trusted
//! yet. Their `.git/config` could make git run a program of theirs
//! (`core.fsmonitor`, a filter driver, a `textconv`) as soon as VYRON asks
//! for the status, the history or a blame. While a folder is in this list,
//! [`Repo::discover`](crate::Repo::discover) finds no repository there and
//! runs nothing.
//!
//! The list holds what the person said of each folder, yes or no: of those
//! that hold a place, the nearest one answers. What no one asked about (a
//! tool, a test) runs as before.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

static ANSWERS: RwLock<Vec<(PathBuf, bool)>> = RwLock::new(Vec::new());

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn answer(folder: &Path, trusted: bool) {
    let folder = canonical(folder);
    if let Ok(mut list) = ANSWERS.write() {
        list.retain(|(f, _)| *f != folder);
        list.push((folder, trusted));
    }
}

/// Git is not run in `folder` nor in what it holds, until [`trust`].
pub fn distrust(folder: &Path) {
    answer(folder, false);
}

/// Git may run in `folder` again, and in what it holds, but for the folders
/// inside refused for themselves.
pub fn trust(folder: &Path) {
    answer(folder, true);
}

/// The folder is gone: what was said of it is forgotten, for another one of
/// the same name.
pub fn forget(folder: &Path) {
    // Before it goes away, or after: its name may lead there by a link.
    let real = canonical(folder);
    if let Ok(mut list) = ANSWERS.write() {
        list.retain(|(f, _)| *f != real && f != folder);
    }
}

/// Whether git may run in `dir`: the nearest folder that holds it and that
/// the person answered about is trusted, or there is none.
pub fn allowed(dir: &Path) -> bool {
    let dir = canonical(dir);
    let Ok(list) = ANSWERS.read() else {
        return true;
    };
    list.iter()
        .filter(|(f, _)| dir.starts_with(f))
        .max_by_key(|(f, _)| f.components().count())
        .is_none_or(|(_, trusted)| *trusted)
}

/// The repository `dir` is in, when git does not run in `dir` only because
/// of it: `dir` was trusted alone, and git would follow the configuration of
/// the whole repository, which was refused. Git is not asked.
pub fn held_repository(dir: &Path) -> Option<PathBuf> {
    if !allowed(dir) {
        return None;
    }
    let dir = canonical(dir);
    let root = dir.ancestors().find(|f| f.join(".git").exists())?;
    (!allowed(root)).then(|| root.to_path_buf())
}

/// The repository `dir` is in, when git does not run there before the person
/// trusts it: because of `dir`, or of the repository alone. Git is not asked.
pub fn waiting_repository(dir: &Path) -> Option<PathBuf> {
    if allowed(dir) {
        return held_repository(dir);
    }
    let dir = canonical(dir);
    let root = dir.ancestors().find(|f| f.join(".git").exists());
    root.map(Path::to_path_buf)
}

/// The folder to trust before git runs in `dir`; none when it may.
pub(crate) fn wanting(dir: &Path) -> Option<PathBuf> {
    if allowed(dir) {
        held_repository(dir)
    } else {
        Some(dir.to_path_buf())
    }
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
        // A folder of it trusted alone does not make its configuration run.
        distrust(&dir);
        trust(&dir.join("src"));
        assert!(allowed(&dir.join("src")) && !allowed(&dir));
        let src = dir.join("src");
        assert!(crate::Repo::discover(&src).is_none());
        // It is told from a folder in no repository, and none is made in it.
        assert_eq!(held_repository(&src), Some(canonical(&dir)));
        assert_eq!(held_repository(&dir), None, "refused for itself");
        assert!(crate::init(&src).is_err() && !src.join(".git").exists());
        assert!(crate::command(&src).is_none());
        trust(&dir);
        assert_eq!(held_repository(&src), None);
        assert!(crate::Repo::discover(&src).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
