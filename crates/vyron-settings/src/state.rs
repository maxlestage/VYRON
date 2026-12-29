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
/// The `version` written, and the highest one read here. It goes up only when
/// a VYRON of before would misunderstand the file. A file without it was
/// written last by an older one, which drops what it does not know.
const VERSION: i64 = 1;
/// It lists the folders and the searches of the person: only for them.
const HOW: How = How {
    private: true,
    previous: true,
};

/// The fields of a file that this VYRON does not know: a newer one wrote them.
/// They are written back as they are, and nothing is decided from them. Never
/// give the file a date of TOML: one that is not known comes back as a text.
pub type Unknown = toml::Table;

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

/// What the copy before the file says of the folders trusted, when the file
/// itself says nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustBefore {
    /// There is no such copy, and there never was a file to set aside.
    NoCopy,
    /// It says nothing either, or cannot be read.
    Silent,
    /// These were.
    Trusted(Vec<PathBuf>),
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
    /// The folders of each project whose files a mission of the agent may
    /// change, by the root of the project: relative to it, with `/`. A
    /// project that is not here is given whole. Read from the file and
    /// written in it as the Git fields are: a window that was open before
    /// must not give back the whole project.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub agent_folders: BTreeMap<String, Vec<String>>,
    /// The folders of other computers where the person lets VYRON run
    /// programs, by address (`computer:/folder`): each one alone, and not
    /// those it holds. Read and written as the Git fields are.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub commands_there: BTreeSet<String>,
    /// The projects built in Release rather than in Debug, by their root.
    /// Read and written as the Git fields are.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub release_folders: BTreeSet<String>,
    /// What was already read of the memory of each project, by its root: the
    /// numbers of its entries and of their replies. A project that is not
    /// here was never opened: all it holds counts as read. Read and written
    /// as the Git fields are.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub notes_read: BTreeMap<String, Vec<u64>>,
    /// The external agents the person agreed to start, by name, with the
    /// [mark](crate::ExternalAgent::mark) of what they agreed to.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub external_agreed: BTreeMap<String, String>,
    /// The commands given a shortcut that VYRON does not know, and that the
    /// person was told: not at each launch, as nothing is wrong.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unknown_shortcuts: Vec<String>,
    /// The file is not to be written over: a newer VYRON wrote it, or it
    /// could not be read. What changes lasts until VYRON closes.
    #[serde(skip)]
    pub held: bool,
    /// What this VYRON does not know.
    #[serde(flatten)]
    pub rest: Unknown,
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
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitAccount {
    /// `github`, `gitlab` or `gitea`. A text: another VYRON may know more.
    pub kind: String,
    /// Where the server is, its folder too: `https://example.com/gitlab`.
    pub web: String,
    /// The name of the account.
    pub login: String,
    /// What this VYRON does not know.
    #[serde(flatten)]
    pub rest: Unknown,
}

impl GitAccount {
    /// Whether it is that account, whatever a newer VYRON wrote of it.
    pub fn is_same(&self, other: &GitAccount) -> bool {
        (&self.kind, &self.web, &self.login) == (&other.kind, &other.web, &other.login)
    }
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
    /// What this VYRON does not know.
    #[serde(flatten)]
    pub rest: Unknown,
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
    /// What this VYRON does not know.
    #[serde(flatten)]
    pub rest: Unknown,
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
    /// What this VYRON does not know.
    #[serde(flatten)]
    pub rest: Unknown,
}

impl Default for OpenSplit {
    fn default() -> Self {
        OpenSplit {
            file: 0,
            down: false,
            share: 0.5,
            chosen: 1,
            rest: Unknown::new(),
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
    /// What this VYRON does not know.
    #[serde(flatten)]
    pub rest: Unknown,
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
    /// What this VYRON does not know.
    #[serde(flatten)]
    pub rest: Unknown,
}

/// Takes the unknown fields of `from`. With `all`, they are then the same;
/// otherwise only those that are missing come.
fn take(rest: &mut Unknown, from: &Unknown, all: bool) {
    if all {
        rest.clone_from(from);
        return;
    }
    for (key, value) in from {
        if !rest.contains_key(key) {
            rest.insert(key.clone(), value.clone());
        }
    }
}

impl Session {
    /// Takes the unknown fields of the same tabs, kept elsewhere: those of the
    /// session, and of what both have.
    fn take_rest(&mut self, from: &Session, all: bool) {
        take(&mut self.rest, &from.rest, all);
        for file in &mut self.files {
            if let Some(same) = from.files.iter().find(|f| f.path == file.path) {
                take(&mut file.rest, &same.rest, all);
            }
        }
        for (i, terminal) in self.terminals.iter_mut().enumerate() {
            let is_same = |other: &&OpenTerminal| {
                (&other.directory, &other.name, &other.shell)
                    == (&terminal.directory, &terminal.name, &terminal.shell)
            };
            // At the same place first: two can be alike.
            let there = from.terminals.get(i).filter(is_same);
            if let Some(same) = there.or_else(|| from.terminals.iter().find(is_same)) {
                take(&mut terminal.rest, &same.rest, all);
            }
        }
        if let (Some(split), Some(same)) = (&mut self.split, &from.split) {
            take(&mut split.rest, &same.rest, all);
        }
        for tab in &mut self.closed {
            let is_same =
                |other: &&ClosedFile| (&other.path, other.group) == (&tab.path, tab.group);
            if let Some(same) = from.closed.iter().find(is_same) {
                take(&mut tab.rest, &same.rest, all);
            }
        }
    }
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
        // Lost, and stopped before the first save since: still lost.
        let found = match look(path) {
            Found::Missing if State::trust_before(path) != TrustBefore::NoCopy => {
                Found::Damaged(safe_file::last_aside(path))
            }
            found => found,
        };
        match found {
            Found::Missing => (State::default(), Loaded::Fine),
            Found::Good(read) => (read.state, Loaded::Fine),
            Found::Previous(read) => (read.state, Loaded::FromPrevious),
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

    /// What the copy before the file says of the folders trusted. For a file
    /// that does not say it: a VYRON that knew no trust wrote it. That one
    /// touches no copy, however many times it saves; and a trust taken back is
    /// in none, as both files are written then.
    pub fn trust_before(path: &Path) -> TrustBefore {
        match safe_file::peek(&safe_file::previous_of(path), parse) {
            Ok(None) if safe_file::last_aside(path).is_none() => TrustBefore::NoCopy,
            Ok(Some(Parsed::Good(before))) => match before.state.trusted_folders {
                Some(folders) => TrustBefore::Trusted(folders),
                None => TrustBefore::Silent,
            },
            _ => TrustBefore::Silent,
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
    /// `change` is for the fields whose name starts with `git_`, and for
    /// `agent_folders`.
    pub fn change_git(&mut self, path: &Path, change: impl FnOnce(&mut State)) -> io::Result<()> {
        if self.held {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let _held = Held::lock(path, LOCKED)?;
        let there = self.fill_in(read(path)?);
        let mut there = match there {
            // A VYRON that knows no trust wrote it: what is in memory says
            // more, and the copy before must keep the trust too.
            There::Now(there)
                if there.state.trusted_folders.is_some() || self.trusted_folders.is_none() =>
            {
                there.state
            }
            // The tabs and the folders in memory are newer than its own.
            There::Now(there) | There::Before(there) => {
                let mut mine = self.clone();
                mine.take_rest(&there.state, !there.older);
                mine.take_git(there.state);
                mine
            }
            There::Nothing => self.clone(),
        };
        let accounts = there.git_accounts.clone();
        change(&mut there);
        there.take_accounts_rest(&accounts, false);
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
        let there = self.fill_in(read(path)?);
        // What an older VYRON wrote is not to become the copy before: after
        // the next one that passes, nothing would say what both dropped.
        let passed = matches!(&there, There::Now(there) if there.older);
        let both = match there {
            There::Now(there) | There::Before(there) => {
                let both = passed || self.takes_back(&there.state);
                // Another window may have changed them, as the Git fields.
                self.take_rest(&there.state, !there.older);
                self.take_git(there.state);
                both
            }
            // From the first save on, the copy before says who is trusted.
            There::Nothing => self.trusted_folders.is_some(),
        };
        self.replace(path, both)
    }

    /// What is there, once what an older VYRON dropped from it is put back:
    /// it is still in the memory of this window.
    fn fill_in(&self, mut there: There) -> There {
        if let There::Now(read) = &mut there
            && read.older
        {
            if !read.whole_git {
                read.state.recover_git(self);
            }
            read.state.take_rest(self, false);
            if read.state.agent_folders.is_empty() {
                read.state.agent_folders.clone_from(&self.agent_folders);
            }
        }
        there
    }

    /// Puts back the Git fields that an older VYRON dropped, as it did not know
    /// them: all of them before 23 December 2026, then, for two hours, all but
    /// the tokens.
    fn recover_git(&mut self, before: &State) {
        // One of these: it knew them all, and what is not there was forgotten.
        if !self.git_accounts.is_empty()
            || self.git_last.is_some()
            || !self.git_to_forget.is_empty()
            || !self.external_agreed.is_empty()
        {
            return;
        }
        // Nothing tells the last token forgotten from one that was not known.
        // It comes back: when the keychain has it no more, the first use says
        // so, and it goes. The other way, nobody could erase it any more.
        if self.git_tokens.is_empty() {
            self.take_git(before.clone());
            return;
        }
        // First what is not to be used. The account only with its token, and
        // not when another one was given since.
        self.git_to_forget.clone_from(&before.git_to_forget);
        let same = |key: &String| {
            let now = self.git_tokens.get(key);
            now.is_some() && now == before.git_tokens.get(key)
        };
        let accounts = before.git_accounts.iter().filter(|(key, _)| same(key));
        self.git_accounts = accounts.map(|(k, a)| (k.clone(), a.clone())).collect();
        let last = before.git_last.clone();
        self.git_last = last.filter(|key| self.git_accounts.contains_key(key));
    }

    /// Takes the unknown fields of another state, at each level.
    fn take_rest(&mut self, from: &State, all: bool) {
        take(&mut self.rest, &from.rest, all);
        for session in &mut self.sessions {
            if let Some(same) = from.session(session.folder.as_deref()) {
                session.take_rest(same, all);
            }
        }
        self.take_accounts_rest(&from.git_accounts, all);
    }

    fn take_accounts_rest(&mut self, from: &BTreeMap<String, GitAccount>, all: bool) {
        for (key, account) in &mut self.git_accounts {
            // Of another account of the same host, they would be wrong.
            if let Some(same) = from.get(key).filter(|a| a.is_same(account)) {
                take(&mut account.rest, &same.rest, all);
            }
        }
    }

    /// Whether something the person had allowed in `there` no longer is: the
    /// copy before must not allow it again after a cut.
    fn takes_back(&self, there: &State) -> bool {
        // It does not say who was trusted: what was taken back since cannot
        // be told, and a copy without the list would lose it for good.
        if there.trusted_folders.is_none() && self.trusted_folders.is_some() {
            return true;
        }
        // The activity written down again would not be wanted either.
        if self.journal_paused && !there.journal_paused {
            return true;
        }
        if !there.commands_there.is_subset(&self.commands_there) {
            return true;
        }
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
        if let Ok(there) = read(path)
            && let There::Now(there) | There::Before(there) = self.fill_in(there)
        {
            self.take_git(there.state);
        }
    }

    /// Takes the Git fields of another state.
    fn take_git(&mut self, from: State) {
        self.git_tokens = from.git_tokens;
        self.git_accounts = from.git_accounts;
        self.git_last = from.git_last;
        self.git_to_forget = from.git_to_forget;
        self.agent_folders = from.agent_folders;
        self.commands_there = from.commands_there;
        self.release_folders = from.release_folders;
        self.notes_read = from.notes_read;
    }

    /// The folders of a project whose files a mission may change; none when
    /// it was given whole.
    pub fn agent_folders(&self, project: &Path) -> &[String] {
        let folders = self.agent_folders.get(&*project.to_string_lossy());
        folders.map_or(&[], Vec::as_slice)
    }

    /// What was read of the memory of a project; none when it was never
    /// opened.
    pub fn notes_read(&self, project: &Path) -> Option<&[u64]> {
        let read = self.notes_read.get(&*project.to_string_lossy())?;
        Some(read)
    }

    /// Keeps what was read of the memory of a project. For
    /// [`State::change_git`].
    pub fn read_notes(&mut self, project: &Path, ids: Vec<u64>) {
        let project = project.to_string_lossy().into_owned();
        self.notes_read.insert(project, ids);
    }

    /// Whether a project is built in Release.
    pub fn is_release(&self, project: &Path) -> bool {
        self.release_folders.contains(&*project.to_string_lossy())
    }

    /// Builds a project in Release, or in Debug again. For
    /// [`State::change_git`].
    pub fn set_release(&mut self, project: &Path, release: bool) {
        let project = project.to_string_lossy();
        if release {
            self.release_folders.insert(project.into_owned());
        } else {
            self.release_folders.remove(&*project);
        }
    }

    /// Gives a mission these folders of a project, or all of it when there
    /// are none. For [`State::change_git`].
    pub fn give_agent(&mut self, project: &Path, folders: &[String]) {
        let project = project.to_string_lossy();
        if folders.is_empty() {
            self.agent_folders.remove(&*project);
        } else {
            self.agent_folders
                .insert(project.into_owned(), folders.to_vec());
        }
    }

    /// Writes the state; in the copy before the file too, with `both`.
    fn replace(&self, path: &Path, both: bool) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let text = format!("{HEAD}\nversion = {VERSION}\n{text}{END}\n");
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
            // They agreed to more.
            Some(kept) if kept.strip_suffix(crate::settings::LENT) == Some(mark) => Agreed::Yes,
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

    /// The first time a VYRON that knows the trust runs, the folders opened
    /// before are trusted, as they were. Says whether it did. Only when there
    /// is no trace of another one: see [`State::trust_before`].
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
        self.agent_folders.retain(|f, _| is_out(Path::new(f)));
        self.notes_read.retain(|f, _| is_out(Path::new(f)));
    }

    /// Keeps the tabs of a folder, in place of those kept before.
    pub fn remember_session(&mut self, mut session: Session) {
        if let Some(last) = self.session(session.folder.as_deref()) {
            session.take_rest(last, false);
        }
        self.sessions.retain(|s| s.folder != session.folder);
        self.sessions.insert(0, session);
        self.sessions.truncate(RECENT + 1);
    }

    /// The tabs of a folder, or of the files opened alone.
    pub fn session(&self, folder: Option<&Path>) -> Option<&Session> {
        self.sessions.iter().find(|s| s.folder.as_deref() == folder)
    }
}

/// A state as it was read.
#[derive(Debug, Clone, PartialEq)]
struct Read {
    state: State,
    /// It has no version: an older VYRON wrote it, and dropped what it did not
    /// know.
    older: bool,
    /// The one that wrote it knew all the Git fields: what is not there was
    /// forgotten, or never was.
    whole_git: bool,
}

/// What is there when the state is to be written.
enum There {
    /// The file.
    Now(Read),
    /// The copy before it only.
    Before(Read),
    /// Neither: only what is in memory is known.
    Nothing,
}

/// Reads the file, or the copy before it. What an older VYRON dropped from the
/// file comes back from that copy: the tokens of the keychain can then still
/// be forgotten. The folders trusted do not here (see
/// [`State::trust_before`]), and the external agents never: they are asked
/// about again.
///
/// When that copy is needed and the system does not let it be read, the file
/// is not to be written over either: the copy would be, with what it alone
/// still says.
fn look(path: &Path) -> Found<Read> {
    let mut found = safe_file::read(path, HOW, parse);
    let needed = match &found {
        Found::Good(now) if !now.older => return found,
        Found::Good(now) => !now.whole_git,
        Found::Missing => true,
        _ => return found,
    };
    let before = match safe_file::peek(&safe_file::previous_of(path), parse) {
        Err(e) if needed => return Found::Unreadable(e),
        Ok(Some(Parsed::Good(before))) => before,
        _ => return found,
    };
    if let Found::Good(now) = &mut found {
        let no_trust = now.state.trusted_folders.is_none();
        // Those that wrote in place knew less than any that keeps a copy: it
        // is the last one that says all of Git.
        if !now.whole_git && (before.whole_git || no_trust) {
            now.state.recover_git(&before.state);
            now.whole_git = before.whole_git;
        }
        // Two files without a version, and the trust in the first one: nothing
        // tells an older VYRON from the one that wrote no version yet.
        if !before.older || no_trust {
            now.state.take_rest(&before.state, false);
        }
    }
    found
}

/// The state there. An error means that the file is not to be written over.
fn read(path: &Path) -> io::Result<There> {
    match look(path) {
        Found::Good(read) => Ok(There::Now(read)),
        // Older than what is in memory: it only adds to it.
        Found::Previous(state) => Ok(There::Before(Read {
            older: true,
            ..state
        })),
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
fn parse(bytes: &[u8]) -> Parsed<Read> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Parsed::Bad;
    };
    // Written before there was such a line: good if it reads.
    let whole = text.lines().next() != Some(HEAD) || text.lines().next_back() == Some(END);
    let Some(mut table) = whole.then(|| text.parse::<toml::Table>().ok()).flatten() else {
        return Parsed::Bad;
    };
    // Taken out: it is not an unknown field.
    let version = table.remove("version");
    let version = version.as_ref().and_then(toml::Value::as_integer);
    if version.is_some_and(|v| v > VERSION) {
        return Parsed::Newer;
    }
    // A state always holds something: an empty one was cut.
    if table.is_empty() {
        return Parsed::Bad;
    }
    table.try_into().map_or(Parsed::Bad, |state| {
        Parsed::Good(Read {
            state,
            older: version.is_none(),
            whole_git: version.is_some() || text.lines().next() == Some(HEAD),
        })
    })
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

    /// The profile is of one project, and known of all the windows.
    #[test]
    fn a_project_is_built_in_release_until_it_is_said_otherwise() {
        let (dir, path) = place("release-folders");
        let (shop, other) = (Path::new("/srv/shop"), Path::new("/srv/other"));
        let (mut a, mut b) = (State::default(), State::default());
        a.change_git(&path, |s| s.set_release(shop, true)).unwrap();
        b.save_but_git(&path).unwrap();
        assert!(b.is_release(shop) && !b.is_release(other));
        assert!(State::load(&path).is_release(shop));
        b.change_git(&path, |s| s.set_release(shop, false)).unwrap();
        a.save_but_git(&path).unwrap();
        assert!(!a.is_release(shop));
        // Nothing is written for the usual case.
        let kept = std::fs::read_to_string(&path).unwrap();
        assert!(!kept.contains("release_folders"), "{kept}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What may run on another computer is known of all the windows, and a
    /// yes that was taken back does not come again after a cut.
    #[test]
    fn a_yes_for_another_computer_is_for_that_folder_and_can_be_taken_back() {
        let (dir, path) = place("commands-there");
        let (shop, inside) = ("workshop:/srv/shop", "workshop:/srv/shop/src");
        let (mut a, mut b) = (State::default(), State::default());
        a.change_git(&path, |s| {
            s.commands_there.insert(shop.into());
        })
        .unwrap();
        b.save_but_git(&path).unwrap();
        assert!(b.commands_there.contains(shop) && !b.commands_there.contains(inside));
        b.change_git(&path, |s| s.commands_there.clear()).unwrap();
        a.save_but_git(&path).unwrap();
        assert!(a.commands_there.is_empty());
        std::fs::write(&path, "recent").unwrap();
        assert!(State::load(&path).commands_there.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The folders given to the agent stay as chosen, whatever a window
    /// opened before, or an older VYRON, writes.
    #[test]
    fn the_folders_given_to_the_agent_are_not_widened() {
        let (dir, path) = place("agent-folders");
        let (shop, other) = (Path::new("/p/shop"), Path::new("/p/other"));
        let (mut a, mut b) = (State::default(), State::default());
        let only = |s: &mut State| s.give_agent(shop, &["src".into()]);
        a.change_git(&path, only).unwrap();
        assert_eq!(a.agent_folders(shop), ["src"]);
        // The other window did not know: it saves, and knows.
        b.remember_folder(other);
        b.save_but_git(&path).unwrap();
        assert_eq!(b.agent_folders(shop), ["src"]);
        assert_eq!(State::load(&path).agent_folders(shop), ["src"]);
        assert_eq!(State::load(&path).agent_folders(other), [""; 0]);
        // Cut in the middle, the copy before says the same.
        std::fs::write(&path, "recent").unwrap();
        assert_eq!(State::load(&path).agent_folders(shop), ["src"]);
        // An older VYRON that does not know the field drops it: what is in
        // memory puts it back.
        a.save_but_git(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut older = text.parse::<toml::Table>().unwrap();
        older.remove("version");
        older.remove("agent_folders");
        let older = toml::to_string_pretty(&older).unwrap();
        std::fs::write(&path, format!("{HEAD}\n{older}{END}\n")).unwrap();
        a.save_but_git(&path).unwrap();
        assert_eq!(State::load(&path).agent_folders(shop), ["src"]);
        // The whole project, given again; and a project that goes away.
        a.change_git(&path, |s| s.give_agent(shop, &[])).unwrap();
        assert!(State::load(&path).agent_folders.is_empty());
        a.change_git(&path, only).unwrap();
        a.forget_folder(Path::new("/p"));
        assert!(a.agent_folders.is_empty());
        let _ = std::fs::remove_dir_all(dir);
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
            lends: true,
        };
        let found = Path::new("/opt/nora/agent");
        let (dir, path) = place("agreed");
        let mut s = State::default();
        assert_eq!(
            s.agreed(&agent.name, &agent.mark(found, &[])),
            Agreed::Never
        );
        s.agree(&agent.name, agent.mark(found, &[]));
        s.save_but_git(&path).unwrap();
        let mut s = State::load(&path);
        let asked = |agent: &ExternalAgent, found: &str| {
            let mark = agent.mark(Path::new(found), &[]);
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
        // Not what asks more or lends less, nor the same variables in
        // another order.
        assert!(!with(&|a| a.asks = list(&["ask"])));
        assert!(!with(&|a| a.lends = false));
        // One more program that it starts is another agreement.
        let server = crate::ToolServer {
            name: "Shop".into(),
            ..Default::default()
        };
        let given = agent.mark(Path::new(found), &[server]);
        assert_eq!(s.agreed(&agent.name, &given), Agreed::Changed);
        assert!(!with(&|a| a.keep.reverse()));
        assert!(with(&|a| a.name = "Another".into()));
        assert_eq!(s.agreed(&agent.name, "other"), Agreed::Changed);
        // Lending is asked for to who agreed without it.
        let alone = ExternalAgent {
            lends: false,
            ..agent.clone()
        };
        let mut before = State::default();
        before.agree(&agent.name, alone.mark(found, &[]));
        assert_eq!(
            before.agreed(&agent.name, &alone.mark(found, &[])),
            Agreed::Yes
        );
        let now = before.agreed(&agent.name, &agent.mark(found, &[]));
        assert_eq!(now, Agreed::Changed);
        // What is kept says nothing of the arguments.
        assert!(!std::fs::read_to_string(&path).unwrap().contains("stdio"));
        s.agree("Another", "of an older one".into());
        s.rename_agent(&agent.name, "Another");
        assert_eq!(
            s.agreed(&agent.name, &agent.mark(found, &[])),
            Agreed::Never
        );
        assert_eq!(s.agreed("Another", &agent.mark(found, &[])), Agreed::Yes);
        s.rename_agent("Another", "Another");
        assert_eq!(s.agreed("Another", &agent.mark(found, &[])), Agreed::Yes);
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
            ..OpenFile::default()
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
                rest: Unknown::new(),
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
                rest: Unknown::new(),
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
                rest: Unknown::new(),
            }),
            closed: vec![ClosedFile {
                path: PathBuf::from("/home/me/project/README.md"),
                line: 2,
                column: 7,
                place: 1,
                pinned: true,
                group: 4,
                rest: Unknown::new(),
            }],
            rest: Unknown::new(),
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

    /// A state written by a VYRON that knows more, at each level.
    const KNOWS_MORE: &str = r#"version = 1
journal_paused = false
recent_folders = ["/p/a", "/p/b"]
trusted_folders = ["/p/a"]
mood = "calm"

[[session]]
folder = "/p/a"
active = 0
zoom = 1.5

[[session.file]]
path = "/p/a/x.rs"
line = 1
column = 0
folds = [3, 9]

[[session.terminal]]
name = "server"
color = "blue"

[session.split]
file = 0
down = true
share = 0.5
chosen = 0
linked = true

[[session.closed]]
path = "/p/a/y.rs"
line = 0
column = 0
place = 1
group = 4
why = "limit"

[[session]]
folder = "/p/b"
zoom = 2.0

[git_accounts."https://git.example.com"]
kind = "gitea"
web = "https://git.example.com"
login = "nora"
team = "shop"

[later]
deep = { deeper = [1, 2] }
"#;

    /// Fails unless the file has all that this VYRON does not know.
    #[track_caller]
    fn knows_more(path: &Path) {
        let read = |text: &str| text.parse::<toml::Table>().unwrap();
        let there = read(&std::fs::read_to_string(path).unwrap());
        let wanted = read(KNOWS_MORE);
        for key in ["mood", "later"] {
            assert_eq!(there.get(key), wanted.get(key), "{key}");
        }
        let session = |table: &toml::Table, folder: &str| {
            let list = table["session"].as_array().unwrap();
            let is_it = |s: &&toml::Value| s["folder"].as_str() == Some(folder);
            list.iter().find(is_it).unwrap().clone()
        };
        let [mine, theirs] = [&there, &wanted].map(|table| session(table, "/p/a"));
        assert_eq!(mine.get("zoom"), theirs.get("zoom"));
        assert_eq!(mine["split"].get("linked"), theirs["split"].get("linked"));
        for (list, key) in [("file", "folds"), ("terminal", "color"), ("closed", "why")] {
            assert_eq!(mine[list][0].get(key), theirs[list][0].get(key), "{key}");
        }
        let other = session(&there, "/p/b");
        assert_eq!(other.get("zoom"), session(&wanted, "/p/b").get("zoom"));
        let accounts = &there["git_accounts"];
        assert_eq!(
            accounts[SITE].get("team"),
            wanted["git_accounts"][SITE].get("team")
        );
    }

    #[test]
    fn what_this_vyron_does_not_know_is_kept() {
        let (dir, path) = place("knows-more");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, KNOWS_MORE).unwrap();
        let (mut s, how) = State::open(&path);
        assert_eq!(how, Loaded::Fine);
        // Twice: the copy before follows.
        for file in ["/p/a/1.rs", "/p/a/2.rs"] {
            s.remember_file(Path::new(file));
            s.save_but_git(&path).unwrap();
            knows_more(&path);
        }
        knows_more(&previous_of(&path));
        s.change_git(&path, |s| {
            s.git_last = Some(SITE.into());
            // Written anew, as when the person signs in again.
            let account = GitAccount {
                kind: "gitea".into(),
                web: SITE.into(),
                login: "nora".into(),
                ..GitAccount::default()
            };
            s.git_accounts.insert(SITE.into(), account);
        })
        .unwrap();
        knows_more(&path);
        // The tabs of a folder open again are a new list of the same ones.
        let last = s.session(Some(Path::new("/p/a"))).unwrap().clone();
        let now = Session {
            folder: last.folder.clone(),
            files: vec![
                OpenFile {
                    path: "/p/a/x.rs".into(),
                    line: 7,
                    ..OpenFile::default()
                },
                OpenFile {
                    path: "/p/a/z.rs".into(),
                    ..OpenFile::default()
                },
            ],
            terminals: vec![OpenTerminal {
                name: Some("server".into()),
                ..OpenTerminal::default()
            }],
            split: Some(OpenSplit::default()),
            closed: vec![ClosedFile {
                path: "/p/a/y.rs".into(),
                group: 4,
                ..ClosedFile::default()
            }],
            ..Session::default()
        };
        s.remember_session(now);
        s.save_but_git(&path).unwrap();
        knows_more(&path);
        assert_eq!(State::load(&path), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An older VYRON, and what it does when it saves.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Older {
        /// Before 20 December 2026: it knows no trust, and writes in place.
        BeforeTrust,
        /// Until 23 December: it knows the trust, nothing of Git, and writes in
        /// place.
        BeforeGit,
        /// For two hours of that day: of Git, it knows the tokens only.
        BeforeAccounts,
        /// The same evening: it knows all of Git, and still writes in place.
        BeforeCopy,
        /// Until the version was written: it knows all, keeps the copy before,
        /// and drops what is new.
        BeforeVersion,
        /// None did this: it knows no trust, and keeps the copy before.
        Turns,
    }

    impl Older {
        fn saves(self, path: &Path, change: impl FnOnce(&mut toml::Table)) {
            let before = std::fs::read_to_string(path).unwrap();
            let mut table = before.parse::<toml::Table>().unwrap();
            let git = ["git_accounts", "git_last", "git_to_forget", "git_tokens"];
            let dropped = match self {
                Older::BeforeVersion | Older::BeforeCopy => vec![],
                Older::BeforeAccounts => [&git[..3], &["external_agreed"]].concat(),
                Older::BeforeGit => [&git[..], &["external_agreed"]].concat(),
                _ => [&git[..], &["external_agreed", "trusted_folders"]].concat(),
            };
            for key in dropped.into_iter().chain(["version", "mood", "later"]) {
                table.remove(key);
            }
            change(&mut table);
            if matches!(self, Older::BeforeVersion | Older::Turns) {
                std::fs::write(previous_of(path), before).unwrap();
            }
            let mut text = toml::to_string_pretty(&table).unwrap();
            if self == Older::BeforeVersion {
                text = format!("{HEAD}\n{text}{END}\n");
            }
            std::fs::write(path, text).unwrap();
        }

        /// Saves several times, with something new each time.
        fn saves_often(self, path: &Path, times: i64) {
            for n in 0..times {
                self.saves(path, |t| {
                    t.insert("searches".into(), vec![n.to_string()].into());
                });
            }
        }
    }

    fn trusted(folders: &[&str]) -> TrustBefore {
        TrustBefore::Trusted(folders.iter().map(PathBuf::from).collect())
    }

    #[test]
    fn what_an_older_vyron_dropped_comes_back_from_the_copy_before() {
        for times in 1..=3 {
            let (dir, path) = place("older");
            let mut s = written(&path);
            s.agree("Agent of Nora", "mark".into());
            s.rest.insert("mood".into(), "calm".into());
            s.save(&path).unwrap();
            s.change_git(&path, keep).unwrap();
            Older::BeforeTrust.saves_often(&path, times);
            let (mut there, how) = State::open(&path);
            assert_eq!(how, Loaded::Fine);
            // Not by itself: the folders refused have their say.
            assert_eq!(there.trusted_folders, None, "{times}");
            assert_eq!(State::trust_before(&path), trusted(&["/p/a", "/p/b"]));
            assert_eq!(there.git_tokens, s.git_tokens);
            assert_eq!(there.git_accounts, s.git_accounts);
            assert_eq!(there.git_last, s.git_last);
            assert_eq!(there.rest, s.rest);
            // Asked about again.
            assert_eq!(there.agreed("Agent of Nora", "mark"), Agreed::Never);
            // What the older one wrote stays.
            assert_eq!(there.searches, [(times - 1).to_string()]);
            // Written again, it is whole, and so is the copy.
            there.trusted_folders = Some(vec!["/p/a".into()]);
            there.save_but_git(&path).unwrap();
            assert_eq!(State::open(&path), (there.clone(), Loaded::Fine));
            assert!(there.external_agreed.is_empty());
            assert_eq!(State::trust_before(&path), trusted(&["/p/a"]));
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_trust_taken_back_does_not_come_back_through_an_older_vyron() {
        for times in 1..=3 {
            // Taken back, then the older one saves.
            let (dir, path) = place("older-back");
            let mut s = written(&path);
            s.distrust(Path::new("/p/a"));
            s.save_but_git(&path).unwrap();
            Older::BeforeTrust.saves_often(&path, times);
            assert_eq!(State::trust_before(&path), trusted(&["/p/b"]), "{times}");
            // Taken back while the file, written by the older one, does not
            // say it was given; and the older one, still open, saves again.
            s.distrust(Path::new("/p/b"));
            s.save_but_git(&path).unwrap();
            assert_eq!(State::trust_before(&path), trusted(&[]));
            Older::BeforeTrust.saves_often(&path, times);
            assert_eq!(State::trust_before(&path), trusted(&[]));
            let _ = std::fs::remove_dir_all(dir);

            // By an older one that knows the trust: it writes both files. Then
            // one that does not.
            let (dir, path) = place("older-both");
            written(&path);
            Older::BeforeVersion.saves(&path, |t| {
                t.insert("trusted_folders".into(), vec!["/p/b"].into());
            });
            std::fs::copy(&path, previous_of(&path)).unwrap();
            Older::BeforeVersion.saves_often(&path, times);
            Older::BeforeTrust.saves_often(&path, times);
            assert_eq!(State::trust_before(&path), trusted(&["/p/b"]));
            let _ = std::fs::remove_dir_all(dir);

            // One that would keep the copy before without knowing the trust:
            // the second save loses it, and nothing is trusted.
            let (dir, path) = place("older-turns");
            written(&path);
            Older::Turns.saves_often(&path, times);
            let wanted = match times {
                1 => trusted(&["/p/a", "/p/b"]),
                _ => TrustBefore::Silent,
            };
            assert_eq!(State::trust_before(&path), wanted, "{times}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn only_a_first_launch_has_no_copy_before() {
        let (dir, path) = place("first");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(State::trust_before(&path), TrustBefore::NoCopy);
        std::fs::write(&path, "recent_folders = [\"/p/a\"]\n").unwrap();
        assert_eq!(State::trust_before(&path), TrustBefore::NoCopy);
        // From the first save on, the copy says it.
        let mut s = State::load(&path);
        assert!(s.trust_known_folders());
        s.save_but_git(&path).unwrap();
        assert_eq!(State::trust_before(&path), trusted(&["/p/a"]));
        // A copy that cannot be read, or of a newer VYRON, is one.
        for copy in [
            "",
            "not = [toml",
            "version = 2\n",
            "journal_paused = true\n",
        ] {
            std::fs::write(previous_of(&path), copy).unwrap();
            assert_eq!(State::trust_before(&path), TrustBefore::Silent, "{copy}");
        }
        // Gone too, but a damaged file was set aside once.
        std::fs::remove_file(previous_of(&path)).unwrap();
        std::fs::write(beside(&path, "damaged-1"), "x").unwrap();
        assert_eq!(State::trust_before(&path), TrustBefore::Silent);
        let _ = std::fs::remove_dir_all(dir);

        // With nothing there at all: the first save writes the copy as well.
        let (dir, path) = place("first-new");
        let mut s = State::default();
        s.trust_known_folders();
        s.save_but_git(&path).unwrap();
        assert_eq!(State::trust_before(&path), trusted(&[]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_window_open_beside_an_older_vyron_loses_nothing() {
        let (dir, path) = place("older-beside");
        let mut s = written(&path);
        s.agree("Agent of Nora", "mark".into());
        s.rest.insert("mood".into(), "calm".into());
        s.save(&path).unwrap();
        s.change_git(&path, keep).unwrap();
        for times in 1..=3 {
            // Whichever way this window writes next.
            Older::BeforeTrust.saves_often(&path, times);
            s.remember_file(Path::new("/p/a/z.rs"));
            s.save_but_git(&path).unwrap();
            assert_eq!(State::load(&path), s, "{times}");
            assert_eq!(State::trust_before(&path), trusted(&["/p/a", "/p/b"]));
            Older::BeforeTrust.saves_often(&path, times);
            s.change_git(&path, |s| s.git_last = None).unwrap();
            assert!(s.git_tokens.contains_key(SITE));
            assert_eq!(State::load(&path), s, "{times}");
            assert_eq!(State::trust_before(&path), trusted(&["/p/a", "/p/b"]));
            Older::BeforeTrust.saves_often(&path, times);
            s.refresh_git(&path);
            assert!(s.git_tokens.contains_key(SITE));
        }
        // Even with the copy before gone.
        Older::BeforeTrust.saves_often(&path, 1);
        std::fs::remove_file(previous_of(&path)).unwrap();
        s.change_git(&path, |s| s.git_last = Some(SITE.into()))
            .unwrap();
        assert_eq!(State::load(&path), s);
        assert_eq!(s.trusted_folders.as_ref().unwrap().len(), 2);
        assert!(s.git_tokens.contains_key(SITE) && !s.rest.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn one_that_knows_the_trust_drops_only_what_is_new() {
        // Its copy before still has it, after one save.
        let (dir, path) = place("older-new");
        let mut s = written(&path);
        s.rest.insert("mood".into(), "calm".into());
        s.save(&path).unwrap();
        s.change_git(&path, keep).unwrap();
        Older::BeforeVersion.saves(&path, |t| {
            t.insert("trusted_folders".into(), vec!["/p/b"].into());
        });
        let there = State::load(&path);
        assert_eq!(there.rest, s.rest);
        // It knows who is trusted.
        assert_eq!(there.trusted_folders, Some(vec!["/p/b".into()]));
        // A window open since before has it still, after more.
        Older::BeforeVersion.saves_often(&path, 3);
        assert!(State::load(&path).rest.is_empty());
        s.save_but_git(&path).unwrap();
        assert_eq!(State::load(&path).rest["mood"].as_str(), Some("calm"));
        // It forgot a token: this window does not bring it back.
        Older::BeforeVersion.saves(&path, |t| t.retain(|key, _| !key.starts_with("git_")));
        std::fs::copy(&path, previous_of(&path)).unwrap();
        assert!(State::load(&path).git_tokens.is_empty());
        s.save_but_git(&path).unwrap();
        assert!(s.git_tokens.is_empty());
        let _ = std::fs::remove_dir_all(dir);

        // The Git fields came after the trust.
        let (dir, path) = place("older-git");
        let mut s = written(&path);
        s.change_git(&path, keep).unwrap();
        Older::BeforeGit.saves_often(&path, 3);
        let there = State::load(&path);
        assert_eq!(there.git_tokens, s.git_tokens);
        assert_eq!(there.git_accounts, s.git_accounts);
        assert_eq!(there.trusted_folders, s.trusted_folders);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The person forgets the account; the keychain does not give it up yet.
    fn forget(state: &mut State) {
        state.git_to_forget.insert(SITE.into());
        state.git_accounts.remove(SITE);
        state.git_last = None;
    }

    /// The keychain gave it up.
    fn given_up(state: &mut State) {
        state.git_tokens.remove(SITE);
        state.git_to_forget.remove(SITE);
    }

    #[test]
    fn a_token_to_forget_stays_so_after_one_that_knows_only_the_tokens() {
        for times in 1..=3 {
            let (dir, path) = place("older-tokens");
            let mut s = written(&path);
            s.change_git(&path, keep).unwrap();
            s.change_git(&path, forget).unwrap();
            let is_so = |s: &State| {
                assert!(s.git_to_forget.contains(SITE), "{times}");
                assert!(s.git_tokens.contains_key(SITE), "it is still to erase");
                assert!(s.git_accounts.is_empty() && s.git_last.is_none());
            };
            Older::BeforeAccounts.saves_often(&path, times);
            // A window open since before, then a new one that saves, and the
            // older one once more: its file must not be the copy before.
            s.refresh_git(&path);
            is_so(&s);
            let mut there = State::load(&path);
            is_so(&there);
            there.remember_file(Path::new("/later.txt"));
            there.save_but_git(&path).unwrap();
            Older::BeforeAccounts.saves_often(&path, times);
            is_so(&State::load(&path));
            // Without the copy, the window open still knows.
            std::fs::remove_file(previous_of(&path)).unwrap();
            s.save_but_git(&path).unwrap();
            is_so(&s);
            assert_eq!(State::load(&path), s);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn the_accounts_come_back_after_one_that_knows_only_the_tokens() {
        const OTHER: &str = "https://other.example.com";
        let (dir, path) = place("older-accounts");
        let mut s = written(&path);
        s.change_git(&path, |s| {
            keep(s);
            s.git_tokens.insert(OTHER.into(), String::new());
            s.git_accounts.insert(OTHER.into(), GitAccount::default());
        })
        .unwrap();
        Older::BeforeAccounts.saves_often(&path, 2);
        let there = State::load(&path);
        assert_eq!(there.git_accounts, s.git_accounts);
        assert_eq!(there.git_last, s.git_last);
        // It forgot one token, and was given another one for the other host:
        // nobody knows whose it is.
        Older::BeforeAccounts.saves(&path, |t| {
            let tokens = t["git_tokens"].as_table_mut().unwrap();
            tokens.remove(SITE);
            tokens.insert(OTHER.into(), "nora".into());
        });
        for there in [State::load(&path), {
            s.refresh_git(&path);
            s.clone()
        }] {
            assert_eq!(there.git_tokens.keys().collect::<Vec<_>>(), [OTHER]);
            assert_eq!(there.git_tokens[OTHER], "nora");
            assert!(there.git_accounts.is_empty() && there.git_last.is_none());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_account_forgotten_in_an_older_vyron_that_knows_them_stays_so() {
        // `true`: the keychain gave it up at once. Something else it wrote
        // says that it knew: another account, or an agent agreed to.
        for (erased, with) in [(false, ""), (true, "git_accounts"), (true, "agreed")] {
            let (dir, path) = place("older-forgot");
            let mut s = written(&path);
            s.change_git(&path, |s| {
                keep(s);
                if with == "git_accounts" {
                    s.git_accounts
                        .insert("https://other.example.com".into(), GitAccount::default());
                }
            })
            .unwrap();
            if with == "agreed" {
                s.agree("Agent of Nora", "mark".into());
                s.save_but_git(&path).unwrap();
            }
            Older::BeforeCopy.saves(&path, |t| {
                let mut state: State = t.clone().try_into().unwrap();
                forget(&mut state);
                if erased {
                    given_up(&mut state);
                }
                *t = toml::Table::try_from(state).unwrap();
            });
            let is_so = |s: &State| {
                assert!(!s.git_accounts.contains_key(SITE), "{erased} {with}");
                assert_eq!(s.git_last, None);
                assert_eq!(s.git_tokens.contains_key(SITE), !erased);
                assert_eq!(s.git_to_forget.contains(SITE), !erased);
            };
            is_so(&State::load(&path));
            s.save_but_git(&path).unwrap();
            is_so(&s);
            is_so(&State::load(&path));
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn an_account_forgotten_does_not_come_back_from_another_window() {
        for older in [Older::BeforeTrust, Older::BeforeGit, Older::BeforeAccounts] {
            for way in 0..3 {
                let (dir, path) = place("older-window");
                let mut a = written(&path);
                a.change_git(&path, keep).unwrap();
                let mut b = State::load(&path);
                b.change_git(&path, forget).unwrap();
                b.change_git(&path, given_up).unwrap();
                older.saves_often(&path, 2);
                match way {
                    0 => a.refresh_git(&path),
                    1 => a.save_but_git(&path).unwrap(),
                    _ => a.change_git(&path, |_| {}).unwrap(),
                }
                for state in [&a, &State::load(&path)] {
                    assert!(state.git_tokens.is_empty(), "{older:?} {way}");
                    assert!(state.git_accounts.is_empty() && state.git_last.is_none());
                }
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    #[test]
    fn a_copy_before_that_is_not_readable_is_not_written_over() {
        for gone in [false, true] {
            let (dir, path) = place("older-closed");
            let mut open = written(&path);
            Older::BeforeTrust.saves_often(&path, 1);
            let previous = previous_of(&path);
            let kept = std::fs::read(&previous).unwrap();
            // A folder is that on every system.
            std::fs::remove_file(&previous).unwrap();
            std::fs::create_dir(&previous).unwrap();
            if gone {
                std::fs::remove_file(&path).unwrap();
            }
            let old = std::fs::read(&path).ok();
            let (mut s, how) = State::open(&path);
            assert_eq!(how, Loaded::Unreadable, "{gone}");
            assert!(s.held);
            s.save_but_git(&path).unwrap();
            assert!(open.save_but_git(&path).is_err());
            assert!(open.change_git(&path, keep).is_err());
            assert_eq!(std::fs::read(&path).ok(), old);
            assert!(previous.is_dir());
            // Readable again, it says who was trusted.
            std::fs::remove_dir(&previous).unwrap();
            std::fs::write(&previous, kept).unwrap();
            assert_ne!(State::open(&path).1, Loaded::Unreadable);
            assert_eq!(State::trust_before(&path), trusted(&["/p/a", "/p/b"]));
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn stopped_before_a_lost_state_is_written_again_it_is_still_lost() {
        let (dir, path) = place("lost-twice");
        written(&path);
        cut(&path);
        std::fs::write(previous_of(&path), "").unwrap();
        let (_, first) = State::open(&path);
        assert!(matches!(first, Loaded::Lost(Some(_))), "{first:?}");
        // Nothing was saved since: the file is not there any more.
        assert!(!path.exists());
        let (mut s, again) = State::open(&path);
        assert_eq!(again, first);
        assert_eq!(s.trusted_folders, Some(Vec::new()));
        s.save_but_git(&path).unwrap();
        assert_eq!(State::open(&path), (s, Loaded::Fine));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stopped_while_it_comes_back_the_next_launch_finds_the_same() {
        let (dir, path) = place("older-cut");
        written(&path);
        Older::BeforeTrust.saves_often(&path, 2);
        let old = std::fs::read(&path).unwrap();
        let wanted = (State::load(&path), State::trust_before(&path));
        assert_eq!(wanted.1, trusted(&["/p/a", "/p/b"]));
        let same = || (State::load(&path), State::trust_before(&path)) == wanted;
        // The new files half written.
        for name in ["new", "previous.new"] {
            std::fs::write(beside(&path, name), &old[..old.len() / 2]).unwrap();
        }
        assert!(same());
        // The copy before replaced, and not the file.
        let mut there = wanted.0.clone();
        there.trusted_folders = Some(vec!["/p/a".into(), "/p/b".into()]);
        there.save_but_git(&path).unwrap();
        std::fs::write(&path, &old).unwrap();
        assert!(same());
        // The file itself cut: the copy is whole.
        cut(&path);
        let (read, how) = State::open(&path);
        assert_eq!((read, how), (there, Loaded::FromPrevious));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copy_before_that_cannot_be_written_still_says_who_is_trusted() {
        let (dir, path) = place("older-stuck");
        let mut s = written(&path);
        Older::BeforeTrust.saves_often(&path, 2);
        let old = std::fs::read(&path).unwrap();
        // A folder in its place: no system writes there.
        std::fs::create_dir(beside(&path, "previous.new")).unwrap();
        assert!(s.save_but_git(&path).is_err());
        assert!(s.change_git(&path, keep).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert_eq!(State::trust_before(&path), trusted(&["/p/a", "/p/b"]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_window_takes_what_a_newer_one_changed_and_it_does_not_know() {
        let (dir, path) = place("newer-beside");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, KNOWS_MORE).unwrap();
        let mut s = State::load(&path);
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text.replace("\"calm\"", "\"happy\"");
        let text = text.replace("zoom = 1.5\n", "");
        std::fs::write(&path, text.replace("[3, 9]", "[4]")).unwrap();
        s.remember_file(Path::new("/p/a/1.rs"));
        s.save_but_git(&path).unwrap();
        let there = State::load(&path);
        assert_eq!(there, s);
        assert_eq!(there.rest["mood"].as_str(), Some("happy"));
        // Taken away by the newer one, it stays so.
        let session = there.session(Some(Path::new("/p/a"))).unwrap();
        assert!(session.rest.is_empty());
        assert_eq!(session.files[0].rest["folds"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_journal_paused_stays_so_after_a_cut() {
        let (dir, path) = place("paused");
        let mut s = written(&path);
        s.journal_paused = true;
        s.save_but_git(&path).unwrap();
        cut(&path);
        let (there, how) = State::open(&path);
        assert_eq!(how, Loaded::FromPrevious);
        assert!(there.journal_paused);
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
