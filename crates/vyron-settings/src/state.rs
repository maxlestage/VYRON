//! What VYRON remembers between two launches.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The most recent folders kept.
const RECENT: usize = 10;
/// The most recent files kept.
const RECENT_FILES: usize = 20;
/// The commands chosen lately kept.
const USED_COMMANDS: usize = 8;
/// How long another window has to finish writing the file.
const LOCKED: Duration = Duration::from_millis(200);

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
    /// The accounts whose projects are listed, by the origin of their host.
    /// The token of each is in the keychain, and said in `git_tokens`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub git_accounts: BTreeMap<String, GitAccount>,
    /// The origin of the account shown last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_last: Option<String>,
    /// The origins whose token is not to be used any more, and that the
    /// keychain has not given up yet.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub git_to_forget: BTreeSet<String>,
    /// The external agents the person agreed to start, by name, with the
    /// [mark](crate::ExternalAgent::mark) of what they agreed to.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub external_agreed: BTreeMap<String, String>,
}

/// Whether the person agreed to start an external agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agreed {
    /// As it is now.
    Yes,
    /// To something else: its program, its arguments or its variables
    /// changed since.
    Changed,
    /// Never.
    Never,
}

/// An account of a Git host whose projects VYRON lists. Never its token.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitAccount {
    /// `github`, `gitlab` or `gitea`. A text: another VYRON may know more.
    pub kind: String,
    /// Where the server is, its folder too: `https://example.com/gitlab`.
    pub web: String,
    /// The name of the account.
    pub login: String,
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

    /// Changes the Git fields of the file as it is now, whoever wrote it
    /// last, and takes them all back in memory. Several windows of VYRON
    /// share the file: one that wrote the fields it read at launch would
    /// lose the tokens another one kept since, with nothing left to erase
    /// them. When the file cannot be written, nothing changes, in memory
    /// either.
    ///
    /// `change` is for the fields whose name starts with `git_`.
    pub fn change_git(&mut self, path: &Path, change: impl FnOnce(&mut State)) -> io::Result<()> {
        make_folder(path)?;
        let _held = Held::lock(path)?;
        let mut there = match read(path)? {
            Some(state) => state,
            None => self.clone(),
        };
        change(&mut there);
        there.replace(path)?;
        self.take_git(there);
        Ok(())
    }

    /// Writes everything but the Git fields: they stay as the file has them,
    /// and are taken back in memory. Only [`State::change_git`] writes them.
    pub fn save_but_git(&mut self, path: &Path) -> io::Result<()> {
        make_folder(path)?;
        // The rest is worth keeping even if another window is stuck.
        let _held = Held::lock(path);
        if let Ok(Some(there)) = read(path) {
            self.take_git(there);
        }
        self.replace(path)
    }

    /// Takes the Git fields from the file: another window may have changed
    /// them. A file that cannot be read says nothing.
    pub fn refresh_git(&mut self, path: &Path) {
        if let Ok(Some(there)) = read(path) {
            self.take_git(there);
        }
    }

    /// Takes the Git fields of another state.
    fn take_git(&mut self, from: State) {
        self.git_tokens = from.git_tokens;
        self.git_accounts = from.git_accounts;
        self.git_last = from.git_last;
        self.git_to_forget = from.git_to_forget;
    }

    /// Writes the state beside the file, then puts it in its place: a file
    /// half written would lose all it held.
    fn replace(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let new = beside(path, "new");
        std::fs::write(&new, text)?;
        std::fs::rename(&new, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&new);
        })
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

    /// Whether the person agreed to start the external agent of this name,
    /// what it is now having this [mark](crate::ExternalAgent::mark).
    pub fn agreed(&self, name: &str, mark: &str) -> Agreed {
        match self.external_agreed.get(name) {
            Some(kept) if kept == mark => Agreed::Yes,
            Some(_) => Agreed::Changed,
            None => Agreed::Never,
        }
    }

    /// Keeps that the person agreed to start it as it is now.
    pub fn agree(&mut self, name: &str, mark: String) {
        self.external_agreed.insert(name.to_owned(), mark);
    }

    /// Forgets what was agreed to for an agent taken away: another one of
    /// the same name is asked about.
    pub fn forget_agent(&mut self, name: &str) {
        self.external_agreed.remove(name);
    }

    /// An external agent has another name: what was agreed to for it follows,
    /// and what was for an older one of that name does not.
    pub fn rename_agent(&mut self, old: &str, new: &str) {
        if old != new {
            self.external_agreed.remove(new);
            if let Some(mark) = self.external_agreed.remove(old) {
                self.external_agreed.insert(new.to_owned(), mark);
            }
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

/// The state in this file; none when there is no file, or when it is not a
/// state. An empty one is what a full disk leaves.
fn read(path: &Path) -> io::Result<Option<State>> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.trim_ascii().is_empty() => Ok(None),
        Ok(bytes) => Ok(toml::from_slice(&bytes).ok()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn make_folder(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), std::fs::create_dir_all)
}

/// `state.toml.new` beside `state.toml`.
fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    PathBuf::from(name)
}

/// The lock of the file, `state.lock` beside it, held.
struct Held(File);

impl Held {
    fn lock(path: &Path) -> io::Result<Held> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Held(file)),
                Err(TryLockError::WouldBlock) if start.elapsed() < LOCKED => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // Closing the file is not enough: a program being started at this
        // moment has it too, for an instant.
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test, and the state file in it.
    fn place(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vyron-state-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.toml");
        (dir, path)
    }

    const SITE: &str = "https://git.example.com";

    fn keep(state: &mut State) {
        state.git_tokens.insert(SITE.into(), String::new());
        state
            .git_accounts
            .insert(SITE.into(), GitAccount::default());
        state.git_last = Some(SITE.into());
    }

    #[test]
    fn two_windows_do_not_erase_each_other() {
        let (dir, path) = place("two");
        // Both opened before anything was there.
        let (mut a, mut b) = (State::default(), State::default());
        a.change_git(&path, keep).unwrap();
        b.remember_file(Path::new("/b.txt"));
        b.save_but_git(&path).unwrap();
        assert!(b.git_tokens.contains_key(SITE), "it sees it too");
        let there = State::load(&path);
        assert!(there.git_tokens.contains_key(SITE));
        assert!(there.git_accounts.contains_key(SITE));
        assert_eq!(there.git_last.as_deref(), Some(SITE));
        assert_eq!(there.recent_files, [Path::new("/b.txt")]);
        // Forgotten by one, it does not come back with the other.
        b.change_git(&path, |s| {
            s.git_tokens.remove(SITE);
            s.git_to_forget.insert(SITE.into());
        })
        .unwrap();
        a.remember_file(Path::new("/a.txt"));
        a.save_but_git(&path).unwrap();
        let there = State::load(&path);
        assert!(there.git_tokens.is_empty() && a.git_tokens.is_empty());
        assert!(there.git_to_forget.contains(SITE));
        // One that writes nothing sees it too, when it asks.
        let mut c = State::default();
        c.remember_file(Path::new("/c.txt"));
        c.refresh_git(&path);
        assert!(c.git_to_forget.contains(SITE));
        assert_eq!(c.recent_files, [Path::new("/c.txt")]);
        c.refresh_git(&dir.join("nowhere.toml"));
        assert!(c.git_to_forget.contains(SITE));
        // The other fields are not touched by a change of these.
        a.recent_files.clear();
        a.change_git(&path, keep).unwrap();
        assert_eq!(State::load(&path).recent_files, [Path::new("/a.txt")]);
        // Nothing is left beside the file but its lock.
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["state.lock", "state.toml"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_cannot_be_written_says_so() {
        let (dir, path) = place("unwritten");
        let mut s = State::default();
        s.remember_file(Path::new("/a.txt"));
        s.save_but_git(&path).unwrap();
        let before = std::fs::read(&path).unwrap();
        // Something is in the way of the new one.
        std::fs::create_dir(beside(&path, "new")).unwrap();
        assert!(s.change_git(&path, keep).is_err());
        assert!(s.git_tokens.is_empty(), "nor in memory");
        assert!(s.save_but_git(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_dir(beside(&path, "new")).unwrap();

        // Another window holds the file, and does not let it go.
        let held = Held::lock(&path).unwrap();
        assert!(s.change_git(&path, keep).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // The rest is written all the same.
        s.remember_file(Path::new("/b.txt"));
        s.save_but_git(&path).unwrap();
        assert_eq!(State::load(&path).recent_files.len(), 2);
        drop(held);
        s.change_git(&path, keep).unwrap();
        assert_eq!(State::load(&path), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_file_does_not_lose_the_tokens_in_memory() {
        let (dir, path) = place("damaged");
        let mut s = State::default();
        s.change_git(&path, keep).unwrap();
        for damaged in [&b"not = [toml"[..], b"\xff\xfe", b"git_tokens = 3", b""] {
            std::fs::write(&path, damaged).unwrap();
            s.save_but_git(&path).unwrap();
            assert!(State::load(&path).git_tokens.contains_key(SITE));
            std::fs::write(&path, damaged).unwrap();
            s.change_git(&path, |s| {
                s.git_to_forget.insert(SITE.into());
            })
            .unwrap();
            assert!(State::load(&path).git_tokens.contains_key(SITE));
            assert_eq!(State::load(&path), s);
        }
        // Taken away too.
        std::fs::remove_file(&path).unwrap();
        s.save_but_git(&path).unwrap();
        assert_eq!(State::load(&path), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn agreed_once_and_again_when_the_program_changes() {
        use crate::ExternalAgent;
        let list = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect();
        let agent = ExternalAgent {
            name: "Agent of Nora".into(),
            program: "agent".into(),
            args: list(&["acp", "--stdio"]),
            keep: list(&["NORA_KEY", "NORA_ID"]),
            asks: Vec::new(),
        };
        let found = Path::new("/opt/nora/agent");
        let (dir, path) = place("agreed");
        let mut s = State::default();
        assert_eq!(s.agreed(&agent.name, &agent.mark(found)), Agreed::Never);
        s.agree(&agent.name, agent.mark(found));
        s.save_but_git(&path).unwrap();
        let mut s = State::load(&path);
        let asked = |agent: &ExternalAgent, found: &str| {
            let mark = agent.mark(Path::new(found));
            s.agreed(&agent.name, &mark) != Agreed::Yes
        };
        assert!(!asked(&agent, "/opt/nora/agent"));
        // The same name leads elsewhere, though the settings say the same.
        assert!(asked(&agent, "/home/nora/agent"));
        let with = |change: &dyn Fn(&mut ExternalAgent)| {
            let mut other = agent.clone();
            change(&mut other);
            asked(&other, "/opt/nora/agent")
        };
        assert!(with(&|a| a.args = list(&["acp"])));
        assert!(with(&|a| a.args = list(&["--stdio", "acp"])));
        assert!(with(&|a| a.args = list(&["acp--stdio"])));
        assert!(with(&|a| a.keep.push("NORA_TOKEN".into())));
        assert!(with(&|a| {
            a.args.push("NORA_ID".into());
            a.keep = list(&["NORA_KEY"]);
        }));
        // Not what asks more, nor the same variables in another order.
        assert!(!with(&|a| a.asks = list(&["ask"])));
        assert!(!with(&|a| a.keep.reverse()));
        assert!(with(&|a| a.name = "Another".into()));
        assert_eq!(s.agreed(&agent.name, "other"), Agreed::Changed);
        // What is kept says nothing of the arguments.
        assert!(!std::fs::read_to_string(&path).unwrap().contains("stdio"));
        s.agree("Another", "of an older one".into());
        s.rename_agent(&agent.name, "Another");
        assert_eq!(s.agreed(&agent.name, &agent.mark(found)), Agreed::Never);
        assert_eq!(s.agreed("Another", &agent.mark(found)), Agreed::Yes);
        s.rename_agent("Another", "Another");
        assert_eq!(s.agreed("Another", &agent.mark(found)), Agreed::Yes);
        s.forget_agent("Another");
        assert_eq!(s, State::default());
        let _ = std::fs::remove_dir_all(dir);
    }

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
        s.git_to_forget.insert("https://git.example.com".into());
        s.git_accounts.insert(
            "https://git.example.com:8443".into(),
            GitAccount {
                kind: "gitea".into(),
                web: "https://git.example.com:8443/tools".into(),
                login: "nora".into(),
            },
        );
        s.git_last = Some("https://git.example.com:8443".into());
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
