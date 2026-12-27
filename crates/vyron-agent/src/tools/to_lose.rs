//! What a command could change and nothing could give back. Git gives back
//! what it has; the other files are copied before the command runs, and what
//! is not copied is told to the person, before they say yes.

use super::planned::gone;
use super::{Workspace, kept_as_private};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::copies::{self, LARGEST, ToKeep};
use vyron_filesystem::inside::is_git_folder;
use vyron_git::{Losable, Repo};

/// The most bytes copied before a command.
const BYTES: u64 = 256 << 20;
/// The most files copied before a command.
const FILES: usize = 2_000;
/// The most files looked at where Git cannot be asked.
const LOOKED_AT: usize = 200_000;

/// The folders a build makes again: nobody misses them, and they never make
/// a question come back.
const BUILT: [&str; 11] = [
    "target",
    "node_modules",
    "build",
    "dist",
    "out",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    ".next",
    ".cache",
];

/// Whether a build makes this folder again, by the last part of its path.
pub(crate) fn is_built(path: &str) -> bool {
    path.strip_suffix('/')
        .is_some_and(|p| BUILT.contains(&p.rsplit('/').next().unwrap_or(p)))
}

/// What a command could lose.
#[derive(Debug, Default)]
pub(crate) struct ToLose {
    /// The files to copy, the smallest first.
    pub keep: Vec<ToKeep>,
    /// What is not copied: whole folders, with a `/` at their end, and files
    /// that are too large.
    pub named: BTreeSet<String>,
    /// How many files are left out: too many of them, or too many bytes.
    pub beyond: usize,
    /// Nothing can be copied, or nobody knows what is there.
    pub unknown: bool,
    /// The command runs in a copy of the project.
    pub in_copy: bool,
}

impl ToLose {
    /// What is not copied, the data of the person before what a build makes
    /// again.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.named.iter().cloned().collect();
        names.sort_by_key(|n| is_built(n));
        names
    }
}

impl Workspace {
    /// What a command could change in the project and nothing could give
    /// back, now.
    pub(crate) fn to_lose(&self, cancel: &AtomicBool) -> ToLose {
        self.to_lose_within(cancel, FILES, BYTES)
    }

    fn to_lose_within(&self, cancel: &AtomicBool, most: usize, bytes: u64) -> ToLose {
        let mut found = ToLose {
            in_copy: self.is_copy(),
            ..ToLose::default()
        };
        if found.in_copy {
            return found;
        }
        // A folder that cannot be read is not an empty one.
        if !self.copies.has_place() || std::fs::read_dir(&self.root).is_err() {
            found.unknown = true;
            return found;
        }
        let asked = Repo::discover(&self.root)
            .and_then(|repo| repo.losable(&self.root, cancel).ok().flatten());
        // No Git, a repository not trusted yet, one that says nothing of
        // this folder: every file is looked at instead.
        let Losable { files, folders } = asked.unwrap_or_else(|| self.all_files(cancel));
        for folder in folders.iter().filter(|f| !copies::holds(f)) {
            found.named.insert(format!("{}/", told(folder)));
        }
        let mut sized = Vec::new();
        for path in files.into_iter().filter(|f| !copies::holds(f)) {
            let full = self.root.join(&path);
            let meta = match std::fs::symlink_metadata(&full) {
                Ok(meta) => meta,
                // Deleted already.
                Err(e) if gone(&e) => continue,
                // It cannot be copied either: the copy will say so.
                Err(_) => {
                    sized.push((0, path));
                    continue;
                }
            };
            if meta.is_dir() {
                found.named.insert(format!("{}/", told(&path)));
            } else if meta.is_symlink() {
                sized.push((0, path));
            } else if meta.is_file() && meta.len() > LARGEST {
                found.named.insert(told(&path));
            } else if meta.is_file() {
                sized.push((meta.len(), path));
            }
            // A pipe or a device holds nothing.
        }
        sized.sort();
        let mut total = 0;
        for (size, path) in sized {
            total += size;
            if found.keep.len() >= most || total > bytes {
                found.beyond += 1;
                continue;
            }
            let rel = told(&path);
            found.keep.push(ToKeep {
                full: self.root.join(&path),
                private: kept_as_private(&self.root, &rel),
                rel,
            });
        }
        found
    }

    /// Every file of the project, and the folders nobody looks into, when
    /// Git says nothing.
    fn all_files(&self, cancel: &AtomicBool) -> Losable {
        let mut found = Losable::default();
        let mut folders = vec![PathBuf::new()];
        while let Some(folder) = folders.pop() {
            if cancel.load(Ordering::Relaxed) || found.files.len() >= LOOKED_AT {
                // Told as a folder nobody looked into.
                found.folders.insert(folder);
                continue;
            }
            let Ok(entries) = std::fs::read_dir(self.root.join(&folder)) else {
                found.folders.insert(folder);
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let path = folder.join(&name);
                let name = name.to_string_lossy();
                let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
                if is_git_folder(&name) || copies::is_folder(&name) {
                    continue;
                }
                if !is_dir {
                    found.files.insert(path);
                } else if self.exclude.matches(&name) {
                    found.folders.insert(path);
                } else {
                    folders.push(path);
                }
            }
        }
        found
    }
}

/// A path for the person, with `/`.
fn told(path: &Path) -> String {
    let parts: Vec<_> = path.iter().map(|p| p.to_string_lossy()).collect();
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_filesystem::copies::Keeper;

    static NO: AtomicBool = AtomicBool::new(false);

    /// A project with no repository, and its copies beside it.
    fn project(name: &str, files: &[&str]) -> (PathBuf, Workspace) {
        let dir = std::env::temp_dir().join(format!("vyron-to-lose-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("project");
        std::fs::create_dir_all(&root).unwrap();
        for (i, file) in files.iter().enumerate() {
            let full = root.join(file);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            // Each one longer than the one before.
            std::fs::write(full, "x".repeat(i + 1)).unwrap();
        }
        // Git does not run here, whatever holds the folder of the tests.
        vyron_git::trust::distrust(&root);
        let mut ws = Workspace::new(&root, &[]);
        ws.set_copies(Keeper::new(dir.join(copies::FOLDER), &root, ""));
        (dir, ws)
    }

    fn kept(found: &ToLose) -> Vec<&str> {
        found.keep.iter().map(|k| k.rel.as_str()).collect()
    }

    #[test]
    fn without_git_every_file_is_kept_but_what_a_build_makes() {
        let files = [
            "notes.txt",
            ".env",
            "app/a.js",
            "app/node_modules/x/index.js",
            "target/debug/out",
            ".git/config",
            "vyron-agent-copies/1/2/3",
        ];
        let (dir, ws) = project("all", &files);
        let found = ws.to_lose(&NO);
        assert_eq!(kept(&found), ["notes.txt", ".env", "app/a.js"]);
        assert!(found.keep[1].private && !found.keep[0].private);
        assert_eq!(found.names(), ["app/node_modules/", "target/"]);
        assert!(found.beyond == 0 && !found.unknown);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_smallest_files_are_kept_and_the_others_counted() {
        let (dir, ws) = project("limits", &["a", "b", "c", "d"]);
        let found = ws.to_lose_within(&NO, 3, 1 << 20);
        assert_eq!((kept(&found), found.beyond), (vec!["a", "b", "c"], 1));
        let found = ws.to_lose_within(&NO, 100, 3);
        assert_eq!((kept(&found), found.beyond), (vec!["a", "b"], 2));
        // One too large for a copy is named, not only counted.
        let large = std::fs::File::create(ws.root().join("large.bin")).unwrap();
        large.set_len(LARGEST + 1).unwrap();
        let found = ws.to_lose(&NO);
        assert_eq!(found.names(), ["large.bin"]);
        assert_eq!(found.beyond, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn without_a_place_nothing_can_be_told() {
        let (dir, mut ws) = project("nowhere", &["a"]);
        ws.set_copies(Keeper::nowhere());
        assert!(ws.to_lose(&NO).unknown);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_a_build_makes_is_told_by_its_name() {
        assert!(is_built("target/") && is_built("app/node_modules/"));
        assert!(!is_built("data/") && !is_built("target") && !is_built("my-target/"));
        let found = ToLose {
            named: ["build/", "config/", "a/node_modules/", "zoo.bin"]
                .map(String::from)
                .into(),
            ..ToLose::default()
        };
        assert_eq!(
            found.names(),
            ["config/", "zoo.bin", "a/node_modules/", "build/"]
        );
    }
}
