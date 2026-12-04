//! The folders of a project, as the explorer shows them.
//!
//! A folder is read when it is opened, not before: opening a project with
//! millions of files costs as much as opening a small one.

use crate::exclude::Exclude;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A file or a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// Its path.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub is_dir: bool,
    /// The files nested under this one (see [`crate::nesting`]).
    pub children: Vec<Entry>,
}

/// The content of a folder: folders first, then files, by name.
pub fn read_dir_sorted(dir: &Path, exclude: &Exclude) -> std::io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if exclude.matches(&name) {
                return None;
            }
            let path = e.path();
            // A link to a folder is shown as a folder.
            let is_dir = std::fs::metadata(&path)
                .map(|m| m.is_dir())
                .unwrap_or(false);
            Some(Entry {
                name,
                path,
                is_dir,
                children: Vec::new(),
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| natural_key(&a.name).cmp(&natural_key(&b.name)))
    });
    Ok(entries)
}

/// Sorts names as people do: `file2` before `file10`, case aside.
fn natural_key(name: &str) -> Vec<(u8, String)> {
    let mut key = Vec::new();
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut digits = c.to_string();
            while let Some(d) = chars.next_if(char::is_ascii_digit) {
                digits.push(d);
            }
            let trimmed = digits.trim_start_matches('0');
            key.push((0, format!("{:0>20}", trimmed)));
        } else {
            key.push((1, c.to_lowercase().collect()));
        }
    }
    key
}

/// The state of a folder in the explorer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Folder {
    /// Being read.
    Loading,
    /// Read.
    Loaded(Vec<Entry>),
    /// Could not be read.
    Failed(String),
}

/// The tree of a project: which folders are open, and what they hold.
#[derive(Debug, Clone)]
pub struct FileTree {
    root: PathBuf,
    folders: HashMap<PathBuf, Folder>,
    open: HashSet<PathBuf>,
    /// Files whose nested children are shown the other way round from the default.
    flipped: HashSet<PathBuf>,
}

impl FileTree {
    /// The tree of a project; its root is open.
    pub fn new(root: PathBuf) -> FileTree {
        let mut open = HashSet::new();
        open.insert(root.clone());
        FileTree {
            root,
            folders: HashMap::new(),
            open,
            flipped: HashSet::new(),
        }
    }

    /// The folder of the project.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The name of the project: the name of its folder.
    pub fn name(&self) -> String {
        self.root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.display().to_string())
    }

    /// What a folder holds, as far as it is known.
    pub fn folder(&self, dir: &Path) -> Option<&Folder> {
        self.folders.get(dir)
    }

    /// Whether a folder is open.
    pub fn is_open(&self, dir: &Path) -> bool {
        self.open.contains(dir)
    }

    /// Opens or closes a folder. Returns the folder to read, if it was never read.
    pub fn toggle(&mut self, dir: &Path) -> Option<PathBuf> {
        if !self.open.remove(dir) {
            self.open.insert(dir.to_path_buf());
            return self.needs_reading(dir);
        }
        None
    }

    /// Whether the files nested under a file are shown; `expand` is the default.
    pub fn nest_is_open(&self, file: &Path, expand: bool) -> bool {
        expand != self.flipped.contains(file)
    }

    /// Shows or hides the files nested under a file.
    pub fn toggle_nest(&mut self, file: &Path) {
        if !self.flipped.remove(file) {
            self.flipped.insert(file.to_path_buf());
        }
    }

    /// Closes every folder but the root.
    pub fn collapse_all(&mut self) {
        self.open.retain(|d| *d == self.root);
        self.flipped.clear();
    }

    /// The folder to read, if it is open and was never read; marks it as being read.
    pub fn needs_reading(&mut self, dir: &Path) -> Option<PathBuf> {
        if self.open.contains(dir) && !self.folders.contains_key(dir) {
            self.folders.insert(dir.to_path_buf(), Folder::Loading);
            return Some(dir.to_path_buf());
        }
        None
    }

    /// The open folders, to read them again (refresh).
    pub fn refresh(&mut self) -> Vec<PathBuf> {
        let open: Vec<PathBuf> = self.open.iter().cloned().collect();
        self.folders.clear();
        for dir in &open {
            self.folders.insert(dir.clone(), Folder::Loading);
        }
        open
    }

    /// Whether a folder is being read.
    pub fn is_loading(&self) -> bool {
        self.folders.values().any(|f| *f == Folder::Loading)
    }

    /// A folder to read again (its content changed), if it was read.
    pub fn reload(&mut self, dir: &Path) -> Option<PathBuf> {
        let folder = self.folders.get_mut(dir)?;
        *folder = Folder::Loading;
        Some(dir.to_path_buf())
    }

    /// Stores what a folder holds, read by the worker.
    pub fn set_folder(&mut self, dir: PathBuf, result: Result<Vec<Entry>, String>) {
        self.folders.insert(
            dir,
            match result {
                Ok(entries) => Folder::Loaded(entries),
                Err(e) => Folder::Failed(e),
            },
        );
    }

    /// Opens the folders down to a path, to show it. Returns the folders to read.
    pub fn reveal(&mut self, path: &Path) -> Vec<PathBuf> {
        let mut to_read = Vec::new();
        let mut dir = path.parent();
        let mut chain = Vec::new();
        while let Some(d) = dir {
            if !d.starts_with(&self.root) {
                break;
            }
            chain.push(d.to_path_buf());
            dir = d.parent();
        }
        for d in chain.into_iter().rev() {
            self.open.insert(d.clone());
            to_read.extend(self.needs_reading(&d));
        }
        to_read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_first_and_natural_order() {
        let dir = std::env::temp_dir().join(format!("vyron-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["src", "target", "Docs"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["file10.rs", "file2.rs", "Cargo.toml", "build.log"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let entries = read_dir_sorted(&dir, &Exclude::new(&["target", "*.log"])).unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            ["Docs", "src", "Cargo.toml", "file2.rs", "file10.rs"]
        );
        assert!(entries[0].is_dir && !entries[2].is_dir);
    }

    #[test]
    fn folders_are_read_once_when_opened() {
        let root = PathBuf::from("/p");
        let mut tree = FileTree::new(root.clone());
        assert_eq!(tree.needs_reading(&root), Some(root.clone()));
        assert_eq!(tree.needs_reading(&root), None, "already being read");
        let src = root.join("src");
        assert_eq!(tree.toggle(&src), Some(src.clone()));
        tree.set_folder(src.clone(), Ok(vec![]));
        assert_eq!(tree.toggle(&src), None, "closing reads nothing");
        assert_eq!(tree.toggle(&src), None, "already read");
        assert!(tree.is_open(&src));
        tree.collapse_all();
        assert!(!tree.is_open(&src) && tree.is_open(&root));
        let deep = root.join("a/b/c.rs");
        let read = tree.reveal(&deep);
        assert_eq!(read, [root.join("a"), root.join("a/b")]);
        assert_eq!(tree.name(), "p");
        assert!(tree.is_loading());
        tree.set_folder(root.join("a"), Ok(vec![]));
        assert_eq!(tree.reload(&root.join("a")), Some(root.join("a")));
        assert_eq!(tree.reload(&root.join("never")), None);
    }
}
