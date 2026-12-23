//! What VYRON remembers between two launches.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The most recent folders kept.
const RECENT: usize = 10;
/// The most recent files kept.
const RECENT_FILES: usize = 20;
/// The commands chosen lately kept.
const USED_COMMANDS: usize = 8;

/// What VYRON remembers between two launches.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The folder open when VYRON was closed, opened again at the next
    /// launch.
    pub reopen: Option<PathBuf>,
    /// The folders opened lately, the most recent first.
    pub recent_folders: Vec<PathBuf>,
    /// The files opened lately, of every folder, the most recent first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_files: Vec<PathBuf>,
    /// The tabs of each folder, the most recent first; the one with no
    /// folder holds the files opened alone.
    #[serde(rename = "session")]
    pub sessions: Vec<Session>,
    /// Whether the Work Journal stopped writing down the activity.
    pub journal_paused: bool,
    /// The searches typed lately, the most recent first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub searches: Vec<String>,
    /// The replacements typed lately, the most recent first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replacements: Vec<String>,
    /// The commands chosen lately in the palette, the most recent first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub used_commands: Vec<String>,
    /// The folders the person trusts: there, and in what they hold, git
    /// runs and the language servers start. None until this version of
    /// VYRON first ran: the folders opened before are then trusted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trusted_folders: Option<Vec<PathBuf>>,
    /// The Git hosts whose token is in the keychain, by their origin, with
    /// the name that goes with it (empty: the usual one). Never the token.
    /// Here and not in the settings, which a project can change.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub git_tokens: BTreeMap<String, String>,
}

/// The tabs of a folder, as they were left.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// The folder; none for the files opened alone.
    pub folder: Option<PathBuf>,
    /// The files, in the order of their tabs.
    #[serde(rename = "file")]
    pub files: Vec<OpenFile>,
    /// Which of them was shown.
    pub active: Option<usize>,
    /// The terminals, in the order of their tabs; their shells start again
    /// when they are shown.
    #[serde(rename = "terminal", skip_serializing_if = "Vec::is_empty")]
    pub terminals: Vec<OpenTerminal>,
    /// The editor was split in two.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split: Option<OpenSplit>,
    /// The tabs closed, the last one last, to open them again.
    #[serde(rename = "closed", skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<ClosedFile>,
}

/// A tab closed, in a session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClosedFile {
    /// The file.
    pub path: PathBuf,
    /// The line of the caret, from 0.
    pub line: usize,
    /// The column of the caret, in characters, from 0.
    pub column: usize,
    /// Its place in the row of tabs.
    pub place: usize,
    /// Its tab was pinned.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// The closing it went with: the tabs closed together share it.
    pub group: u64,
}

/// The editor split in two, in a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenSplit {
    /// The file of the side not chosen: its place in the files.
    pub file: usize,
    /// One side above the other.
    pub down: bool,
    /// The share of the first side (left or top).
    pub share: f32,
    /// The side chosen: 0 the first, 1 the second.
    pub chosen: usize,
}

impl Default for OpenSplit {
    fn default() -> Self {
        OpenSplit {
            file: 0,
            down: false,
            share: 0.5,
            chosen: 1,
        }
    }
}

/// A terminal of a session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenTerminal {
    /// The folder its shell started in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
    /// The name it was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its shell, when not the one of new terminals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// The arguments of that shell.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// It was the one shown.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shown: bool,
    /// It was shown beside the other, the terminal split.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub beside: bool,
}

/// A file of a session, and where its caret was.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenFile {
    /// The file.
    pub path: PathBuf,
    /// The line of the caret, from 0.
    pub line: usize,
    /// The column of the caret, in characters, from 0.
    pub column: usize,
    /// The lines of its bookmarks, from 0.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<usize>,
    /// Its tab is pinned.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

impl State {
    /// Reads the state; an empty one when the file is missing or broken.
    pub fn load(path: &Path) -> State {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the state.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }

    /// Puts a folder first among the recent ones.
    pub fn remember_folder(&mut self, folder: &Path) {
        self.recent_folders.retain(|f| f != folder);
        self.recent_folders.insert(0, folder.to_path_buf());
        self.recent_folders.truncate(RECENT);
    }

    /// Puts a file first among the recent ones.
    pub fn remember_file(&mut self, file: &Path) {
        self.recent_files.retain(|f| f != file);
        self.recent_files.insert(0, file.to_path_buf());
        self.recent_files.truncate(RECENT_FILES);
    }

    /// Puts a command first among those chosen lately.
    pub fn remember_command(&mut self, id: &str) {
        self.used_commands.retain(|c| c != id);
        self.used_commands.insert(0, id.to_owned());
        self.used_commands.truncate(USED_COMMANDS);
    }

    /// Whether `folder` is trusted: it, or a folder holding it, was.
    pub fn trusts(&self, folder: &Path) -> bool {
        self.trusted_folders
            .as_ref()
            .is_some_and(|list| list.iter().any(|f| folder.starts_with(f)))
    }

    /// Whether this very folder was trusted, and not only one holding it.
    /// For the online projects: they are side by side in a folder of VYRON,
    /// and trusting it must not trust them all.
    pub fn trusts_exactly(&self, folder: &Path) -> bool {
        self.trusted_folders
            .as_ref()
            .is_some_and(|list| list.iter().any(|f| f == folder))
    }

    /// Takes back the trust in this very folder. Says whether it was there.
    pub fn distrust(&mut self, folder: &Path) -> bool {
        let Some(list) = &mut self.trusted_folders else {
            return false;
        };
        let before = list.len();
        list.retain(|f| f != folder);
        list.len() < before
    }

    /// Trusts `folder`, and what it holds.
    pub fn trust(&mut self, folder: &Path) {
        let list = self.trusted_folders.get_or_insert_with(Vec::new);
        if !list.iter().any(|f| f == folder) {
            list.push(folder.to_path_buf());
        }
    }

    /// The first time this version runs, the folders opened before are
    /// trusted, as they were. Says whether it did.
    pub fn trust_known_folders(&mut self) -> bool {
        if self.trusted_folders.is_some() {
            return false;
        }
        let mut known = self.recent_folders.clone();
        known.extend(self.reopen.clone());
        known.extend(self.sessions.iter().filter_map(|s| s.folder.clone()));
        known.dedup();
        self.trusted_folders = Some(Vec::new());
        for folder in known {
            self.trust(&folder);
        }
        true
    }

    /// Forgets the folders and the files that no longer exist.
    pub fn forget_missing(&mut self) {
        self.recent_folders.retain(|f| f.is_dir());
        self.recent_files.retain(|f| f.is_file());
        self.sessions
            .retain(|s| s.folder.as_ref().is_none_or(|f| f.is_dir()));
        if self.reopen.as_ref().is_some_and(|f| !f.is_dir()) {
            self.reopen = None;
        }
    }

    /// Keeps the tabs of a folder, in place of those kept before.
    pub fn remember_session(&mut self, session: Session) {
        self.sessions.retain(|s| s.folder != session.folder);
        self.sessions.insert(0, session);
        self.sessions.truncate(RECENT + 1);
    }

    /// The tabs of a folder, or of the files opened alone.
    pub fn session(&self, folder: Option<&Path>) -> Option<&Session> {
        self.sessions.iter().find(|s| s.folder.as_deref() == folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_opened_before_stay_trusted_once() {
        let mut s = State {
            recent_folders: vec![PathBuf::from("/p/a"), PathBuf::from("/p/b")],
            ..State::default()
        };
        assert!(!s.trusts(Path::new("/p/a")));
        assert!(s.trust_known_folders());
        assert!(s.trusts(Path::new("/p/a")));
        assert!(s.trusts(Path::new("/p/a/src")));
        assert!(!s.trusts(Path::new("/p/c")));
        // Not again: a folder opened later is not trusted for that.
        s.remember_folder(Path::new("/p/c"));
        assert!(!s.trust_known_folders());
        assert!(!s.trusts(Path::new("/p/c")));
        s.trust(Path::new("/p/c"));
        s.trust(Path::new("/p/c"));
        assert_eq!(s.trusted_folders.as_ref().unwrap().len(), 3);
        // Kept between two launches.
        let text = toml::to_string_pretty(&s).unwrap();
        let back: State = toml::from_str(&text).unwrap();
        assert!(back.trusts(Path::new("/p/c")));
    }

    #[test]
    fn an_online_project_is_trusted_by_its_own_name_only() {
        let mut s = State::default();
        assert!(!s.trusts_exactly(Path::new("/data/online/a")));
        s.trust(Path::new("/data"));
        assert!(s.trusts(Path::new("/data/online/a")));
        assert!(!s.trusts_exactly(Path::new("/data/online/a")));
        s.trust(Path::new("/data/online/a"));
        assert!(s.trusts_exactly(Path::new("/data/online/a")));
        assert!(!s.trusts_exactly(Path::new("/data/online/a/src")));
        assert!(!s.trusts_exactly(Path::new("/data/online/b")));
        assert!(s.distrust(Path::new("/data/online/a")));
        assert!(!s.distrust(Path::new("/data/online/a")));
        assert!(!s.trusts_exactly(Path::new("/data/online/a")));
    }

    #[test]
    fn used_commands_are_unique_and_limited() {
        let mut s = State::default();
        for i in 0..12 {
            s.remember_command(&format!("edit.c{i}"));
        }
        s.remember_command("edit.c5");
        assert_eq!(s.used_commands.len(), USED_COMMANDS);
        assert_eq!(s.used_commands[0], "edit.c5");
        assert_eq!(s.used_commands[1], "edit.c11");
        assert_eq!(
            s.used_commands.iter().filter(|c| *c == "edit.c5").count(),
            1
        );
    }

    #[test]
    fn recent_files_are_unique_limited_and_forgotten_once_gone() {
        let dir = std::env::temp_dir().join(format!("vyron-recent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = State::default();
        for i in 0..25 {
            let file = dir.join(format!("{i}.txt"));
            std::fs::write(&file, "").unwrap();
            s.remember_file(&file);
        }
        s.remember_file(&dir.join("3.txt"));
        assert_eq!(s.recent_files.len(), RECENT_FILES);
        assert_eq!(s.recent_files[0], dir.join("3.txt"));
        assert_eq!(s.recent_files[1], dir.join("24.txt"));
        std::fs::remove_file(dir.join("24.txt")).unwrap();
        s.forget_missing();
        assert_eq!(s.recent_files.len(), RECENT_FILES - 1);
        assert!(!s.recent_files.contains(&dir.join("24.txt")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_folders_are_unique_and_limited() {
        let mut s = State::default();
        for i in 0..15 {
            s.remember_folder(Path::new(&format!("/p{i}")));
        }
        s.remember_folder(Path::new("/p7"));
        assert_eq!(s.recent_folders.len(), RECENT);
        assert_eq!(s.recent_folders[0], Path::new("/p7"));
        assert_eq!(
            s.recent_folders
                .iter()
                .filter(|p| **p == Path::new("/p7"))
                .count(),
            1
        );
    }

    #[test]
    fn each_folder_keeps_its_tabs() {
        let mut s = State::default();
        let file = |p: &str, line| OpenFile {
            path: PathBuf::from(p),
            line,
            column: 2,
            bookmarks: Vec::new(),
            pinned: false,
        };
        s.remember_session(Session {
            folder: Some(PathBuf::from("/a")),
            files: vec![file("/a/x.rs", 3), file("/a/y.rs", 0)],
            active: Some(1),
            ..Session::default()
        });
        s.remember_session(Session {
            folder: None,
            files: vec![file("/notes.txt", 9)],
            active: Some(0),
            ..Session::default()
        });
        s.remember_session(Session {
            folder: Some(PathBuf::from("/a")),
            files: vec![file("/a/z.rs", 1)],
            active: Some(0),
            ..Session::default()
        });
        assert_eq!(s.sessions.len(), 2, "one per folder");
        assert_eq!(s.session(Some(Path::new("/a"))).unwrap().files[0].line, 1);
        assert_eq!(s.session(None).unwrap().files[0].line, 9);
        assert!(s.session(Some(Path::new("/b"))).is_none());
        for i in 0..20 {
            s.remember_session(Session {
                folder: Some(PathBuf::from(format!("/p{i}"))),
                ..Session::default()
            });
        }
        assert_eq!(s.sessions.len(), RECENT + 1);
    }

    #[test]
    fn missing_folders_are_forgotten() {
        let mut s = State {
            reopen: Some(PathBuf::from("/no/such/folder")),
            ..State::default()
        };
        s.remember_session(Session {
            folder: Some(PathBuf::from("/no/such/folder")),
            ..Session::default()
        });
        s.remember_session(Session::default());
        s.forget_missing();
        assert_eq!(s.reopen, None);
        assert_eq!(s.sessions, vec![Session::default()]);
    }

    #[test]
    fn reads_back_what_it_writes() {
        let path = std::env::temp_dir().join(format!("vyron-state-{}.toml", std::process::id()));
        let mut s = State::default();
        s.remember_folder(Path::new("/home/me/project"));
        s.reopen = Some(PathBuf::from("/home/me/project"));
        s.git_tokens
            .insert("https://git.example.com:8443".into(), "nora".into());
        s.remember_session(Session {
            folder: Some(PathBuf::from("/home/me/project")),
            files: vec![OpenFile {
                path: PathBuf::from("/home/me/project/src/main.rs"),
                line: 12,
                column: 4,
                bookmarks: vec![3, 40],
                pinned: true,
            }],
            active: Some(0),
            terminals: vec![
                OpenTerminal {
                    directory: Some(PathBuf::from("/home/me/project/web")),
                    name: Some("serveur".into()),
                    shown: true,
                    ..OpenTerminal::default()
                },
                OpenTerminal {
                    shell: Some("/usr/bin/fish".into()),
                    args: vec!["-l".into()],
                    beside: true,
                    ..OpenTerminal::default()
                },
            ],
            split: Some(OpenSplit {
                file: 0,
                down: true,
                share: 0.3,
                chosen: 0,
            }),
            closed: vec![ClosedFile {
                path: PathBuf::from("/home/me/project/README.md"),
                line: 2,
                column: 7,
                place: 1,
                pinned: true,
                group: 4,
            }],
        });
        s.remember_session(Session::default());
        s.searches = vec!["fn main".into(), "a \"quoted\" one".into()];
        s.replacements = vec!["run".into()];
        s.save(&path).unwrap();
        assert_eq!(State::load(&path), s);
        std::fs::write(&path, "not = [toml").unwrap();
        assert_eq!(State::load(&path), State::default());
        let _ = std::fs::remove_file(path);
    }
}
