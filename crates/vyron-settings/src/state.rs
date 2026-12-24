//! What VYRON remembers between two launches.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::safe_file::{self, Found, Held, How, Parsed};

/// The most recent folders kept.
const RECENT: usize = 10;
/// The most recent files kept.
const RECENT_FILES: usize = 20;
/// The commands chosen lately kept.
const USED_COMMANDS: usize = 8;
/// How long another window has to finish writing the file.
const LOCKED: Duration = Duration::from_millis(200);
/// The first line of the file, and the last one: a file cut at the end of a
/// line still reads, with the tabs and the trust gone. For an older VYRON
/// they are comments.
const HEAD: &str = "# VYRON: this file ends with the line \"# end\".";
const END: &str = "# end";
/// The highest `version` read here. None is written yet.
const VERSION: i64 = 1;
/// It lists the folders and the searches of the person: only for them.
const HOW: How = How {
    private: true,
    previous: true,
};

/// How the state was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    /// As it was written, or there was none yet.
    Fine,
    /// The file was damaged or gone: this is the copy before it.
    FromPrevious,
    /// Neither can be read: the state is empty. Where the damaged file is
    /// now; none when it could not be moved.
    Lost(Option<PathBuf>),
    /// A newer VYRON wrote it: it is left as it is.
    Newer,
    /// The system does not let it be read: it is left as it is.
    Unreadable,
}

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
    /// The Git hosts whose token is in the keychain, by the key of
    /// [`git_id`](crate::git_id), as in the three fields after, with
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
    /// The file is not to be written over: a newer VYRON wrote it, or it
    /// could not be read. What changes lasts until VYRON closes.
    #[serde(skip)]
    pub held: bool,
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
    /// Reads the state; an empty one when there is none that can be read.
    pub fn load(path: &Path) -> State {
        State::open(path).0
    }

    /// Reads the state, and says how it went. A damaged file is set aside,
    /// and the copy before it is read in its place.
    pub fn open(path: &Path) -> (State, Loaded) {
        let _held = hold(path);
        let empty = |held| State {
            held,
            ..State::default()
        };
        match safe_file::read(path, HOW, parse) {
            Found::Missing => (State::default(), Loaded::Fine),
            Found::Good(state) => (state, Loaded::Fine),
            Found::Previous(state) => (state, Loaded::FromPrevious),
            Found::Damaged(aside) => {
                // Not a first launch: no folder is trusted by itself.
                let state = State {
                    trusted_folders: Some(Vec::new()),
                    ..State::default()
                };
                (state, Loaded::Lost(aside))
            }
            Found::Newer => (empty(true), Loaded::Newer),
            Found::Unreadable(_) => (empty(true), Loaded::Unreadable),
        }
    }

    /// Writes the state, whatever the file holds.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.replace(path, false)
    }

    /// Changes the Git fields of the file as it is now, whoever wrote it
    /// last, and takes them all back in memory. Several windows of VYRON
    /// share the file: one that wrote the fields it read at launch would
    /// lose the tokens another one kept since, with nothing left to erase
    /// them. When the file cannot be written, nothing changes, in memory
    /// either: the error is of the kind `Unsupported` when a newer VYRON
    /// wrote it.
    ///
    /// `change` is for the fields whose name starts with `git_`.
    pub fn change_git(&mut self, path: &Path, change: impl FnOnce(&mut State)) -> io::Result<()> {
        if self.held {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let _held = Held::lock(path, LOCKED)?;
        let mut there = match read(path)? {
            There::Now(state) => state,
            // The tabs and the folders in memory are newer than its own.
            There::Before(state) => {
                let mut mine = self.clone();
                mine.take_git(state);
                mine
            }
            There::Nothing => self.clone(),
        };
        change(&mut there);
        // In the copy before too: a cut must not bring back a token
        // forgotten, nor lose the name of one the keychain still has.
        there.replace(path, true)?;
        self.take_git(there);
        Ok(())
    }

    /// Writes everything but the Git fields: they stay as the file has them,
    /// and are taken back in memory. Only [`State::change_git`] writes them.
    /// A file that is not to be written over is left as it is.
    pub fn save_but_git(&mut self, path: &Path) -> io::Result<()> {
        if self.held {
            return Ok(());
        }
        // The rest is worth keeping even if another window is stuck.
        let _held = Held::lock(path, LOCKED);
        let mut taken_back = false;
        match read(path)? {
            There::Now(there) | There::Before(there) => {
                taken_back = self.takes_back(&there);
                self.take_git(there);
            }
            There::Nothing => {}
        }
        self.replace(path, taken_back)
    }

    /// Whether something the person had allowed in `there` no longer is: the
    /// copy before must not allow it again after a cut.
    fn takes_back(&self, there: &State) -> bool {
        let mine = self.trusted_folders.as_deref().unwrap_or_default();
        let mut theirs = there.trusted_folders.iter().flatten();
        // An agent taken away, or agreed to as it is now: what was agreed to
        // before no longer holds.
        let mut agreed = there.external_agreed.iter();
        theirs.any(|folder| !mine.contains(folder))
            || agreed.any(|(name, mark)| self.agreed(name, mark) != Agreed::Yes)
    }

    /// Takes the Git fields from the file: another window may have changed
    /// them. A file that cannot be read says nothing.
    pub fn refresh_git(&mut self, path: &Path) {
        let _held = hold(path);
        if let Ok(There::Now(there) | There::Before(there)) = read(path) {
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

    /// Writes the state; in the copy before the file too, with `both`.
    fn replace(&self, path: &Path, both: bool) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let text = format!("{HEAD}\n{text}{END}\n");
        if both {
            safe_file::write_both(path, text.as_bytes(), HOW)
        } else {
            let good = |there: &[u8]| matches!(parse(there), Parsed::Good(_));
            safe_file::write(path, text.as_bytes(), HOW, good)
        }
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

    /// Forgets a folder that VYRON took away, and all that was in it: what
    /// was opened there, and the trust in it.
    pub fn forget_folder(&mut self, folder: &Path) {
        let is_out = |path: &Path| !path.starts_with(folder);
        self.recent_folders.retain(|f| is_out(f));
        self.recent_files.retain(|f| is_out(f));
        self.sessions
            .retain(|s| s.folder.as_deref().is_none_or(is_out));
        for session in &mut self.sessions {
            session.closed.retain(|f| is_out(&f.path));
        }
        if self.reopen.as_deref().is_some_and(|f| !is_out(f)) {
            self.reopen = None;
        }
        if let Some(trusted) = &mut self.trusted_folders {
            trusted.retain(|f| is_out(f));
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

/// What is there when the state is to be written.
enum There {
    /// The file.
    Now(State),
    /// The copy before it only.
    Before(State),
    /// Neither: only what is in memory is known.
    Nothing,
}

/// The state there. An error means that the file is not to be written over.
fn read(path: &Path) -> io::Result<There> {
    match safe_file::read(path, HOW, parse) {
        Found::Good(state) => Ok(There::Now(state)),
        Found::Previous(state) => Ok(There::Before(state)),
        Found::Missing | Found::Damaged(Some(_)) => Ok(There::Nothing),
        Found::Damaged(None) => Err(io::Error::other(format!(
            "{} is damaged and cannot be moved",
            path.display()
        ))),
        Found::Newer => Err(io::ErrorKind::Unsupported.into()),
        Found::Unreadable(e) => Err(e),
    }
}

/// The lock for the time of a reading: a damaged file is moved then, and not
/// the one another window would just have put in its place. No file, no lock.
fn hold(path: &Path) -> Option<Held> {
    path.exists()
        .then(|| Held::lock(path, LOCKED).ok())
        .flatten()
}

/// Reads the text of a state file.
fn parse(bytes: &[u8]) -> Parsed<State> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Parsed::Bad;
    };
    // Written before there was such a line: good if it reads.
    let whole = text.lines().next() != Some(HEAD) || text.lines().next_back() == Some(END);
    let Some(table) = whole.then(|| text.parse::<toml::Table>().ok()).flatten() else {
        return Parsed::Bad;
    };
    let version = table.get("version").and_then(toml::Value::as_integer);
    if version.is_some_and(|v| v > VERSION) {
        return Parsed::Newer;
    }
    // A state always holds something: an empty one was cut.
    if table.is_empty() {
        return Parsed::Bad;
    }
    table.try_into().map_or(Parsed::Bad, Parsed::Good)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_core::safe_file::{beside, previous_of};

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
        // Nothing is left beside the file but its lock and the copy before.
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["state.lock", "state.toml", "state.toml.previous"]);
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
        s.remember_file(Path::new("/c.txt"));
        assert!(s.save_but_git(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_dir(beside(&path, "new")).unwrap();

        // Another window holds the file, and does not let it go.
        let held = Held::lock(&path, LOCKED).unwrap();
        assert!(s.change_git(&path, keep).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // The rest is written all the same.
        s.remember_file(Path::new("/b.txt"));
        s.save_but_git(&path).unwrap();
        assert_eq!(State::load(&path).recent_files.len(), 3);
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
    fn a_folder_taken_away_leaves_nothing_behind() {
        let (dir, path) = place("taken-away");
        let gone = Path::new("/data/online/app-1a2b3c4d/app");
        let near = Path::new("/data/online/app-1a2b3c4d/app-two");
        let mut s = State {
            reopen: Some(gone.join("web")),
            ..State::default()
        };
        for folder in [gone, &gone.join("web"), near] {
            s.remember_folder(folder);
            s.remember_file(&folder.join("a.rs"));
            s.trust(folder);
            s.remember_session(Session {
                folder: Some(folder.into()),
                ..Session::default()
            });
        }
        // Files of it opened alone, and closed since.
        s.remember_session(Session {
            closed: [gone, near]
                .map(|f| ClosedFile {
                    path: f.join("a.rs"),
                    ..ClosedFile::default()
                })
                .into(),
            ..Session::default()
        });
        s.save_but_git(&path).unwrap();
        s.forget_folder(gone);
        assert_eq!(s.reopen, None);
        assert_eq!(s.recent_folders, [near]);
        assert_eq!(s.recent_files, [near.join("a.rs")]);
        assert_eq!(s.trusted_folders.as_deref(), Some(&[near.into()][..]));
        let folders: Vec<_> = s.sessions.iter().map(|s| s.folder.as_deref()).collect();
        assert_eq!(folders, [None, Some(near)]);
        assert_eq!(s.sessions[0].closed.len(), 1);
        // The trust does not come back with the copy before.
        s.save_but_git(&path).unwrap();
        cut(&path);
        let (there, how) = State::open(&path);
        assert_eq!(how, Loaded::FromPrevious);
        assert!(!there.trusts(gone) && there.trusts(near));
        // Nothing is asked of a state that never had a folder.
        let mut s = State::default();
        s.forget_folder(gone);
        assert_eq!(s, State::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_back_what_it_writes() {
        let (dir, path) = place("back");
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
        // No folder is trusted by itself after that.
        let empty = State {
            trusted_folders: Some(vec![]),
            ..State::default()
        };
        assert_eq!(State::load(&path), empty);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Cuts the file in the middle, as a computer that stops does.
    fn cut(path: &Path) {
        let bytes = std::fs::read(path).unwrap();
        std::fs::write(path, &bytes[..bytes.len() / 2]).unwrap();
    }

    /// A state with folders, in the file, and the same one with a file more
    /// after it: there is a copy before.
    fn written(path: &Path) -> State {
        let mut s = State::default();
        s.remember_folder(Path::new("/p/a"));
        s.remember_folder(Path::new("/p/b"));
        s.trust(Path::new("/p/a"));
        s.trust(Path::new("/p/b"));
        s.remember_session(Session {
            folder: Some("/p/a".into()),
            ..Session::default()
        });
        s.save_but_git(path).unwrap();
        s.remember_file(Path::new("/p/a/x.rs"));
        s.save_but_git(path).unwrap();
        s
    }

    #[test]
    fn a_file_cut_anywhere_loses_no_folder() {
        let (dir, path) = place("cut");
        let s = written(&path);
        let whole = std::fs::read(&path).unwrap();
        for len in 0..whole.len() {
            std::fs::write(&path, &whole[..len]).unwrap();
            let (there, how) = State::open(&path);
            assert_eq!(there.recent_folders, s.recent_folders, "{len}");
            assert_eq!(there.trusted_folders, s.trusted_folders, "{len}");
            assert_eq!(there.sessions, s.sessions, "{len}");
            // Only the last end of line may miss without anything lost.
            let fine = len == whole.len() - 1;
            assert_eq!(how == Loaded::Fine, fine, "{len}: {how:?}");
            assert_eq!(there.recent_files.len(), usize::from(fine), "{len}");
        }
        // The next save puts it right.
        std::fs::write(&path, b"").unwrap();
        let (mut there, _) = State::open(&path);
        there.remember_file(Path::new("/p/b/y.rs"));
        there.save_but_git(&path).unwrap();
        assert_eq!(State::open(&path), (there, Loaded::Fine));
        // Written by the VYRON before this one, without the two lines.
        let old = toml::to_string_pretty(&s).unwrap();
        std::fs::write(&path, old).unwrap();
        assert_eq!(State::open(&path), (s, Loaded::Fine));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_of_a_newer_vyron_or_one_not_readable_is_left_alone() {
        let (dir, path) = place("newer");
        written(&path);
        let newer = "version = 2\nrecent_folders = { other = 1 }\n";
        std::fs::write(&path, newer).unwrap();
        let (mut s, how) = State::open(&path);
        assert_eq!(how, Loaded::Newer, "and not the copy before");
        assert!(s.held && s.recent_folders.is_empty());
        s.remember_folder(Path::new("/p/c"));
        s.save_but_git(&path).unwrap();
        let e = s.change_git(&path, keep).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Unsupported);
        assert!(s.git_tokens.is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
        // Written while this one was open.
        let mut open = State::default();
        open.remember_folder(Path::new("/p/c"));
        assert!(open.save_but_git(&path).is_err());
        assert!(open.change_git(&path, keep).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
        // Version 1 is this one.
        std::fs::write(&path, "version = 1\njournal_paused = true\n").unwrap();
        assert!(State::load(&path).journal_paused);
        // Something that cannot be read: a folder is that everywhere.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let (mut s, how) = State::open(&path);
        assert_eq!(how, Loaded::Unreadable);
        s.save_but_git(&path).unwrap();
        assert!(path.is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folder_no_longer_trusted_stays_so_after_a_cut() {
        let (dir, path) = place("distrust");
        let mut s = written(&path);
        assert!(s.distrust(Path::new("/p/a")));
        s.save_but_git(&path).unwrap();
        cut(&path);
        let (there, how) = State::open(&path);
        assert_eq!(how, Loaded::FromPrevious);
        assert!(!there.trusts(Path::new("/p/a")));
        assert!(there.trusts(Path::new("/p/b")));
        // Taken back while the file was damaged.
        let mut s = there;
        s.save_but_git(&path).unwrap();
        cut(&path);
        assert!(s.distrust(Path::new("/p/b")));
        s.save_but_git(&path).unwrap();
        cut(&path);
        assert!(!State::load(&path).trusts(Path::new("/p/b")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_agreement_taken_back_stays_so_after_a_cut() {
        let (dir, path) = place("agreement");
        let mut s = written(&path);
        for name in ["Agent of Nora", "Other"] {
            s.agree(name, "first".into());
        }
        s.save_but_git(&path).unwrap();
        // Taken away; the other one is agreed to as it is now.
        s.forget_agent("Agent of Nora");
        s.agree("Other", "second".into());
        s.save_but_git(&path).unwrap();
        cut(&path);
        let (mut there, how) = State::open(&path);
        assert_eq!(how, Loaded::FromPrevious);
        assert_eq!(there.agreed("Agent of Nora", "first"), Agreed::Never);
        assert_eq!(there.agreed("Other", "first"), Agreed::Changed);
        assert_eq!(there.agreed("Other", "second"), Agreed::Yes);
        // Renamed while the file was damaged: its old name says nothing.
        there.save_but_git(&path).unwrap();
        cut(&path);
        there.rename_agent("Other", "New");
        there.save_but_git(&path).unwrap();
        cut(&path);
        let there = State::load(&path);
        assert_eq!(there.agreed("Other", "second"), Agreed::Never);
        assert_eq!(there.agreed("New", "second"), Agreed::Yes);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn with_nothing_left_to_read_no_folder_is_trusted() {
        let (dir, path) = place("lost");
        written(&path);
        cut(&path);
        std::fs::write(previous_of(&path), "").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let (mut s, how) = State::open(&path);
        let Loaded::Lost(Some(aside)) = how else {
            panic!("{how:?}");
        };
        assert_eq!(std::fs::read(aside).unwrap(), bytes);
        s.remember_folder(Path::new("/p/a"));
        assert!(!s.trust_known_folders());
        assert!(!s.trusts(Path::new("/p/a")));
        s.save_but_git(&path).unwrap();
        assert_eq!(State::open(&path), (s, Loaded::Fine));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_token_survives_a_cut_and_a_forgotten_one_does_not_come_back() {
        let (dir, path) = place("tokens");
        let mut s = written(&path);
        s.change_git(&path, keep).unwrap();
        // Damaged once the token is kept, whoever writes next.
        cut(&path);
        s.remember_file(Path::new("/later.txt"));
        s.save_but_git(&path).unwrap();
        assert!(s.git_tokens.contains_key(SITE));
        assert_eq!(State::load(&path), s);
        cut(&path);
        s.remember_file(Path::new("/last.txt"));
        s.change_git(&path, |s| s.git_last = None).unwrap();
        assert!(s.git_tokens.contains_key(SITE));
        assert_eq!(s.recent_files[0], Path::new("/last.txt"));
        assert_eq!(State::load(&path), s);

        // A window that never saw the token does not write it away.
        let mut other = State::default();
        other.remember_file(Path::new("/other.txt"));
        cut(&path);
        other.save_but_git(&path).unwrap();
        assert!(State::load(&path).git_tokens.contains_key(SITE));

        s.change_git(&path, |s| {
            s.git_tokens.remove(SITE);
            s.git_to_forget.insert(SITE.into());
        })
        .unwrap();
        cut(&path);
        let there = State::load(&path);
        assert!(there.git_tokens.is_empty());
        assert!(there.git_to_forget.contains(SITE));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_person_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path) = place("private");
        let mut s = written(&path);
        s.change_git(&path, keep).unwrap();
        for file in [path.clone(), previous_of(&path)] {
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{}", file.display());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
