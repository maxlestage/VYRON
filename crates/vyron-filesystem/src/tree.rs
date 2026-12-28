//! The folders of a project, as the explorer shows them.
//!
//! A folder is read when it is opened, not before: opening a project with
//! millions of files costs as much as opening a small one.

use crate::away::Away;
use crate::exclude::Exclude;
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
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
    /// Whether it is only online: in the project, not on this computer.
    pub away: bool,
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
                away: false,
                children: Vec::new(),
            })
        })
        .collect();
    sort(&mut entries);
    Ok(entries)
}

/// [`read_dir_sorted`], with what the folder holds that is only online. What
/// is on the disk comes first: of one name, only that is shown. A folder that
/// is only online is not an error.
pub fn read_dir_with(dir: &Path, exclude: &Exclude, away: &Away) -> std::io::Result<Vec<Entry>> {
    let mut online = away.children(dir);
    online.retain(|e| !exclude.matches(&e.name));
    let mut entries = match read_dir_sorted(dir, exclude) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound && away.count_under(dir) > 0 => Vec::new(),
        Err(e) => return Err(e),
    };
    if online.is_empty() {
        return Ok(entries);
    }
    let key = |e: &Entry| e.path.file_name().map(|name| away.name_key(name));
    let here: HashSet<_> = entries.iter().map(key).collect();
    entries.extend(online.into_iter().filter(|e| !here.contains(&key(e))));
    sort(&mut entries);
    Ok(entries)
}

/// Folders first, then files, by name.
fn sort(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|e| (!e.is_dir, natural_key(&e.name)));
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
    /// Being read for the first time.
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
    /// Those being read. One that was read before still says what it held:
    /// its rows, and a menu open on one of them, do not go away meanwhile.
    reading: HashSet<PathBuf>,
    open: HashSet<PathBuf>,
    /// Files whose nested children are shown the other way round from the default.
    flipped: HashSet<PathBuf>,
    /// Folders opened as part of a chain of single folders, still being
    /// read: once read, the folder alone inside opens too.
    cascading: HashSet<PathBuf>,
}

impl FileTree {
    /// The tree of a project; its root is open.
    pub fn new(root: PathBuf) -> FileTree {
        let mut open = HashSet::new();
        open.insert(root.clone());
        FileTree {
            root,
            folders: HashMap::new(),
            reading: HashSet::new(),
            open,
            flipped: HashSet::new(),
            cascading: HashSet::new(),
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

    /// What was read of a file or a folder, by its path.
    pub fn entry(&self, path: &Path) -> Option<&Entry> {
        let Some(Folder::Loaded(entries)) = self.folders.get(path.parent()?) else {
            return None;
        };
        entries.iter().find(|e| e.path == path)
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

    /// The folder alone inside `dir`, when `dir` was read and holds
    /// nothing else: shown on the same row as `dir` (compact folders).
    fn only_folder(&self, dir: &Path) -> Option<&Entry> {
        match self.folders.get(dir) {
            Some(Folder::Loaded(entries)) if entries.len() == 1 && entries[0].is_dir => {
                Some(&entries[0])
            }
            _ => None,
        }
    }

    /// The chain of single folders that starts at `dir`: `dir`, the folder
    /// alone inside it, the one alone inside that one… One row of the
    /// explorer, `src/main/java`. The root never joins a chain.
    pub fn chain(&self, dir: &Path) -> Vec<PathBuf> {
        let mut chain = vec![dir.to_path_buf()];
        if dir == self.root {
            return chain;
        }
        let mut at = dir;
        while let Some(next) = self.only_folder(at) {
            chain.push(next.path.clone());
            at = &next.path;
        }
        chain
    }

    /// The whole chain of single folders `dir` belongs to.
    pub fn chain_of(&self, dir: &Path) -> Vec<PathBuf> {
        let mut head = dir;
        while let Some(parent) = head.parent() {
            if parent == self.root
                || !parent.starts_with(&self.root)
                || self.only_folder(parent).is_none_or(|e| e.path != head)
            {
                break;
            }
            head = parent;
        }
        self.chain(head)
    }

    /// Opens or closes a chain of single folders as one: `dir` is any of
    /// them. Returns the folders to read.
    pub fn toggle_chain(&mut self, dir: &Path) -> Vec<PathBuf> {
        let chain = self.chain_of(dir);
        let last = chain.last().cloned().unwrap_or_else(|| dir.to_path_buf());
        if self.open.contains(&last) {
            for d in &chain {
                self.open.remove(d);
                self.cascading.remove(d);
            }
            return Vec::new();
        }
        self.open_chain(&chain[0])
    }

    /// Opens `dir` and the single folders inside it, as far as they are
    /// known; the first one never read is read, and goes on once it is.
    fn open_chain(&mut self, dir: &Path) -> Vec<PathBuf> {
        let mut at = dir.to_path_buf();
        loop {
            self.open.insert(at.clone());
            if let Some(read) = self.needs_reading(&at) {
                self.cascading.insert(at);
                return vec![read];
            }
            if self.folders.get(&at) == Some(&Folder::Loading) {
                self.cascading.insert(at);
                return Vec::new();
            }
            match self.only_folder(&at) {
                Some(next) if at != self.root => at = next.path.clone(),
                _ => return Vec::new(),
            }
        }
    }

    /// After a folder was read: if it was opened with its chain and holds a
    /// single folder, that one opens too. Returns the folders to read.
    pub fn after_read(&mut self, dir: &Path) -> Vec<PathBuf> {
        if !self.cascading.remove(dir) || !self.open.contains(dir) {
            return Vec::new();
        }
        match self.only_folder(dir) {
            Some(next) => {
                let next = next.path.clone();
                self.open_chain(&next)
            }
            None => Vec::new(),
        }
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
        self.cascading.clear();
    }

    /// The folder to read, if it is open and was never read; marks it as being read.
    pub fn needs_reading(&mut self, dir: &Path) -> Option<PathBuf> {
        if self.open.contains(dir) && !self.folders.contains_key(dir) {
            self.folders.insert(dir.to_path_buf(), Folder::Loading);
            self.reading.insert(dir.to_path_buf());
            return Some(dir.to_path_buf());
        }
        None
    }

    /// The open folders, to read them again (refresh).
    pub fn refresh(&mut self) -> Vec<PathBuf> {
        let open: Vec<PathBuf> = self.open.iter().cloned().collect();
        self.folders.retain(|dir, _| self.open.contains(dir));
        for dir in &open {
            self.folders.entry(dir.clone()).or_insert(Folder::Loading);
        }
        self.reading = self.open.clone();
        open
    }

    /// The folders read, or being read.
    pub fn read_folders(&self) -> impl Iterator<Item = &Path> {
        self.folders.keys().map(PathBuf::as_path)
    }

    /// Whether a folder is being read.
    pub fn is_loading(&self) -> bool {
        !self.reading.is_empty()
    }

    /// A folder to read again (its content changed), if it was read.
    pub fn reload(&mut self, dir: &Path) -> Option<PathBuf> {
        self.folders.get(dir)?;
        self.reading.insert(dir.to_path_buf());
        Some(dir.to_path_buf())
    }

    /// Stores what a folder holds, read by the worker.
    pub fn set_folder(&mut self, dir: PathBuf, result: Result<Vec<Entry>, String>) {
        self.reading.remove(&dir);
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

    fn dir_entry(path: &Path) -> Entry {
        Entry {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            path: path.to_path_buf(),
            is_dir: true,
            away: false,
            children: Vec::new(),
        }
    }

    #[test]
    fn single_folders_make_one_chain_opened_and_closed_together() {
        let root = PathBuf::from("/p");
        let (src, main, java, lib) = (
            root.join("src"),
            root.join("src/main"),
            root.join("src/main/java"),
            root.join("lib"),
        );
        let mut tree = FileTree::new(root.clone());
        tree.set_folder(root.clone(), Ok(vec![dir_entry(&src), dir_entry(&lib)]));
        // The root never joins a chain, even when it holds a single folder.
        assert_eq!(tree.chain(&root), vec![root.clone()]);
        assert_eq!(tree.chain(&src), vec![src.clone()]);
        // Opening src reads it; holding only main, main opens and is read…
        assert_eq!(tree.toggle_chain(&src), vec![src.clone()]);
        tree.set_folder(src.clone(), Ok(vec![dir_entry(&main)]));
        assert_eq!(tree.after_read(&src), vec![main.clone()]);
        tree.set_folder(main.clone(), Ok(vec![dir_entry(&java)]));
        assert_eq!(tree.after_read(&main), vec![java.clone()]);
        let file = Entry {
            name: "App.java".into(),
            path: java.join("App.java"),
            is_dir: false,
            away: false,
            children: Vec::new(),
        };
        tree.set_folder(java.clone(), Ok(vec![file]));
        assert!(tree.after_read(&java).is_empty());
        assert_eq!(
            tree.chain(&src),
            vec![src.clone(), main.clone(), java.clone()]
        );
        assert_eq!(tree.chain_of(&main), tree.chain(&src));
        assert_eq!(tree.chain_of(&java), tree.chain(&src));
        assert!(tree.is_open(&src) && tree.is_open(&main) && tree.is_open(&java));
        // Closed from any of them, all close; opened again, all open at once.
        assert!(tree.toggle_chain(&java).is_empty());
        assert!(!tree.is_open(&src) && !tree.is_open(&main) && !tree.is_open(&java));
        assert!(tree.toggle_chain(&src).is_empty());
        assert!(tree.is_open(&src) && tree.is_open(&main) && tree.is_open(&java));
        // A folder read again for another reason does not open anything.
        assert!(tree.after_read(&lib).is_empty());
        assert!(!tree.is_open(&lib));
    }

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
    fn what_is_only_online_is_among_the_rest() {
        let dir = std::env::temp_dir().join(format!("vyron-tree-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("file10.rs"), "").unwrap();
        std::fs::write(dir.join("here.md"), "").unwrap();
        let files = ["src/a.rs", "docs/a.md", "file2.rs", "here.md", "gone.log"];
        let files = files.map(PathBuf::from);
        let away = Away::new(&dir, &files, false, |s| s.into());
        let read = |at: &Path| {
            let read = read_dir_with(at, &Exclude::new(&["*.log"]), &away);
            let shown = read.map(|e| e.into_iter().map(|e| (e.name, e.is_dir, e.away)));
            shown.map(Iterator::collect::<Vec<_>>)
        };
        let row = |name: &str, is_dir, away| (name.to_owned(), is_dir, away);
        let rows = [
            row("docs", true, true),
            row("src", true, false),
            row("file2.rs", false, true),
            row("file10.rs", false, false),
            // Something is there: it is shown as it is.
            row("here.md", false, false),
        ];
        assert_eq!(read(&dir).unwrap(), rows);
        assert_eq!(read(&dir.join("src")).unwrap(), [row("a.rs", false, true)]);
        // A folder that is only online is read as the others.
        assert_eq!(read(&dir.join("docs")).unwrap(), [row("a.md", false, true)]);
        assert!(read(&dir.join("nowhere")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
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

    #[test]
    fn a_folder_read_again_still_says_what_it_held() {
        let root = PathBuf::from("/p");
        let (src, lib) = (root.join("src"), root.join("lib"));
        let mut tree = FileTree::new(root.clone());
        tree.set_folder(root.clone(), Ok(vec![dir_entry(&lib), dir_entry(&src)]));
        assert_eq!(tree.toggle(&lib), Some(lib.clone()));
        tree.set_folder(lib.clone(), Ok(vec![]));
        assert_eq!(tree.toggle(&lib), None);
        assert_eq!(tree.toggle(&src), Some(src.clone()));
        assert_eq!(tree.folder(&src), Some(&Folder::Loading), "never read");

        // Refreshed: the open ones, those closed are read when they open.
        let mut read = tree.refresh();
        read.sort();
        assert_eq!(read, [root.clone(), src.clone()]);
        assert!(tree.is_loading() && tree.entry(&src).is_some());
        assert_eq!(tree.folder(&lib), None);
        tree.set_folder(root.clone(), Ok(vec![dir_entry(&src)]));
        assert!(tree.is_loading() && tree.entry(&lib).is_none());
        tree.set_folder(src.clone(), Ok(vec![]));
        assert!(!tree.is_loading());

        // One of them.
        assert_eq!(tree.reload(&root), Some(root.clone()));
        assert!(tree.is_loading() && tree.entry(&src).is_some());
        tree.set_folder(root.clone(), Err("gone".into()));
        assert!(!tree.is_loading() && tree.entry(&src).is_none());
    }
}
