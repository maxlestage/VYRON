//! The copies of what the agent changes or deletes, kept on this computer, to
//! be found again even once VYRON is closed.
//!
//! A copy is written, flushed, read again and listed before the file of the
//! project is touched. It is listed in two lines: "about to", then "done". A
//! change that was refused, that failed or that a cut stopped is not shown as
//! something the agent did.
//!
//! ```text
//! vyron-agent-copies/
//!   <number of the root>/          one project
//!     <ms>-<pid>-<n>/              one task of the agent
//!       run.lock                   held while the task works
//!       run.json                   the project, the request, when
//!       entries.jsonl              two lines for each change
//!       1, 2, 3…                   the bytes, as they were
//!       forget                     to be removed as soon as run.lock is free
//! ```
//!
//! They are the files of the person: nobody else can read them, and no
//! search, tool or model is shown them. The folder is skipped by its name.

use crate::{history, inside};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vyron_core::safe_file::{self, Held};

/// The name of the folder of the copies, that nobody else uses: whatever the
/// project open, what is under it is not looked into.
pub const FOLDER: &str = "vyron-agent-copies";
/// The most bytes of a file: for one more, the person is asked.
pub const LARGEST: u64 = 64 << 20;
/// The most bytes of all the copies.
pub const MOST: u64 = 1 << 30;
/// How many days they are kept.
pub const DAYS: i64 = 30;

const DAY: i64 = 24 * 60 * 60 * 1000;
/// A task younger than this is not removed to make room.
const YOUNG: i64 = 60 * 60 * 1000;
/// The format of the lines.
const VERSION: u64 = 1;
/// How long another window is waited for.
const PATIENCE: Duration = Duration::from_millis(200);
/// The most characters of the request kept.
const REQUEST: usize = 200;

const RUN: &str = "run.json";
const LOCK: &str = "run.lock";
const ENTRIES: &str = "entries.jsonl";
const MARK: &str = "forget";

/// Whether a name is that of the folder of the copies, as the systems that
/// do not tell upper case from lower case open it.
pub fn is_folder(name: &str) -> bool {
    name.trim_end_matches(['.', ' '])
        .eq_ignore_ascii_case(FOLDER)
}

/// Whether a path is that of the copies, or of something in them.
pub fn holds(path: &Path) -> bool {
    path.iter().any(|part| is_folder(&part.to_string_lossy()))
}

/// Why a file is copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    /// The agent is about to change it.
    Change,
    /// The agent is about to delete it.
    Delete,
    /// A command of the agent is about to run.
    Command,
    /// Something else is put back in its place.
    PutBack,
}

/// What was done to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    /// The agent changed it.
    Change,
    /// The agent deleted it.
    Delete,
    /// The agent made it: nothing was there, so there is no copy.
    Make,
    /// A command of the agent changed or deleted it.
    Command,
    /// It was replaced by what was there before.
    PutBack,
}

impl From<Doing> for Did {
    fn from(doing: Doing) -> Did {
        match doing {
            Doing::Change => Did::Change,
            Doing::Delete => Did::Delete,
            Doing::Command => Did::Command,
            Doing::PutBack => Did::PutBack,
        }
    }
}

/// Why a file has no copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotKept {
    /// It is above [`LARGEST`].
    TooLarge,
    /// The copies already take all the room they may.
    Full,
    /// Another program writes it at this moment.
    Changing,
    /// The system does not let it be read: why.
    Unreadable(String),
    /// A folder, a device, a pipe.
    NotAFile,
    /// The copy could not be written: why.
    Disk(String),
    /// VYRON has no folder for its data.
    Nowhere,
}

/// In English, for the model.
impl std::fmt::Display for NotKept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotKept::TooLarge => f.write_str("it is too large"),
            NotKept::Full => f.write_str("the copies already take all their room"),
            NotKept::Changing => f.write_str("another program writes it"),
            NotKept::Unreadable(why) => write!(f, "it cannot be read ({why})"),
            NotKept::NotAFile => f.write_str("it is not an ordinary file"),
            NotKept::Disk(why) => write!(f, "the copy could not be written ({why})"),
            NotKept::Nowhere => f.write_str("there is no place for it"),
        }
    }
}

/// What tells that a file is still the one that was read: its size and its
/// date, and on Unix its number and the date of its state. Of a link, its own
/// and those of what it leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    own: Seen,
    behind: Option<Seen>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    len: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    #[cfg(unix)]
    state: (u64, u64, i64, i64),
}

impl Seen {
    fn of(meta: &Metadata) -> Seen {
        Seen {
            len: meta.len(),
            modified: meta.modified().ok(),
            created: meta.created().ok(),
            #[cfg(unix)]
            state: {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
            },
        }
    }
}

impl Stamp {
    /// The stamp of a file, now; none when nothing is there.
    pub fn of(full: &Path) -> io::Result<Option<Stamp>> {
        let Some(own) = there(std::fs::symlink_metadata(full))? else {
            return Ok(None);
        };
        let behind = if own.is_symlink() {
            there(std::fs::metadata(full))?.map(|m| Seen::of(&m))
        } else {
            None
        };
        Ok(Some(Stamp {
            own: Seen::of(&own),
            behind,
        }))
    }
}

/// What is there, or none: a path under a file has nothing either.
fn there<T>(found: io::Result<T>) -> io::Result<Option<T>> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The copy of a file about to be touched, to give to [`Keeper::did`] or
/// [`Keeper::give_up`]. Neither done nor given up, it stays listed as "about
/// to".
#[must_use]
#[derive(Debug)]
pub struct Copied {
    /// Its number; none when there was nothing to copy.
    n: Option<u64>,
    /// What is done with it, when it is not what it was made for.
    now: Option<Did>,
    /// The file as it was copied, to look at just before it is touched; none
    /// when nothing is there.
    pub stamp: Option<Stamp>,
}

impl Copied {
    /// The copy is of what is replaced by what was there before, whatever it
    /// was made for: a link kept as a link is copied as one that is deleted.
    pub fn for_putting_back(self) -> Copied {
        Copied {
            now: Some(Did::PutBack),
            ..self
        }
    }
}

/// A file a command may change, and that nothing else can give back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToKeep {
    /// Where it is.
    pub full: PathBuf,
    /// Its path in the project, with `/`.
    pub rel: String,
    /// Whether it is private.
    pub private: bool,
}

/// The files a copy was asked for and could not be made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Missed(pub Vec<(String, NotKept)>);

/// The copies of one task. Shared by the thread of the agent and the card
/// that shows its changes.
#[derive(Clone)]
pub struct Keeper(Arc<Mutex<Keeping>>);

/// Never what it holds: requests, names of files.
impl std::fmt::Debug for Keeper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keeper")
    }
}

/// How much is kept: smaller in the tests.
#[derive(Debug, Clone, Copy)]
struct Limits {
    largest: u64,
    most: u64,
}

const LIMITS: Limits = Limits {
    largest: LARGEST,
    most: MOST,
};

struct Keeping {
    /// None: VYRON has no folder for its data.
    store: Option<PathBuf>,
    root: PathBuf,
    /// The root as the person knows it.
    shown: PathBuf,
    request: String,
    limits: Limits,
    /// The folder of the task, once something is copied.
    folder: Option<PathBuf>,
    /// Its lock, while the task works.
    held: Option<Held>,
    /// The number of the last copy.
    last: u64,
    /// The copies listed and not given up, with their size.
    kept: HashMap<u64, u64>,
    /// The bytes of the other tasks, when this one began to write.
    others: u64,
    /// The copies made before a command, for files it did not touch: good
    /// for the next change.
    waiting: HashMap<PathBuf, Waiting>,
    /// How each file was right after the last command that changed it.
    commanded: HashMap<PathBuf, Option<Stamp>>,
    /// The last copy of each file that holds what a command left, and nobody
    /// touched before the next command changed it.
    passing: HashMap<PathBuf, u64>,
    /// What the task left in each file; none for one it deleted.
    left: HashMap<String, Option<(u64, String)>>,
}

struct Waiting {
    n: u64,
    /// Only the link was kept, not what it leads to.
    link: bool,
    stamp: Option<Stamp>,
    /// A command ran since. A program it left behind may change the file
    /// later: the copy then stays, and nobody knows who changed it.
    ran: bool,
    /// It holds what the command before left: not the work of the person,
    /// nor of the agent.
    passing: bool,
}

/// What is where a file should be.
enum Thing {
    Nothing,
    /// A link kept as a link: where it leads.
    Link(PathBuf),
    File,
}

/// A line of `entries.jsonl` about a file, before it is touched.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Before {
    v: u64,
    n: u64,
    at: i64,
    path: String,
    /// The bytes of the path, in hexadecimal, when it is not text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    raw: Option<String>,
    act: Did,
    size: u64,
    #[serde(default)]
    sum: String,
    #[serde(default)]
    mode: Option<u32>,
    #[serde(default)]
    link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link_raw: Option<String>,
    #[serde(default)]
    private: bool,
    /// Whether there is a file of bytes.
    content: bool,
}

/// The line after: it was done, or given up.
#[derive(Debug, Serialize, Deserialize)]
struct After {
    v: u64,
    n: u64,
    /// When. A copy made for a command can serve hours later.
    #[serde(default)]
    at: Option<i64>,
    did: bool,
    /// What was done, when it is not what the copy was made for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    act: Option<Did>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RunFile {
    v: u64,
    root: String,
    #[serde(default)]
    request: String,
    at: i64,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of bytes, in hexadecimal.
fn sum_of(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// A path as text with `/`, and its bytes when the text does not say it.
fn written(path: &Path) -> (String, Option<String>) {
    let parts: Vec<_> = path.iter().map(|p| p.to_string_lossy()).collect();
    let raw = raw_of(path).filter(|_| path.to_str().is_none());
    (parts.join("/"), raw)
}

#[cfg(unix)]
pub(crate) fn raw_of(path: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    Some(hex(path.as_os_str().as_bytes()))
}

#[cfg(not(unix))]
pub(crate) fn raw_of(_path: &Path) -> Option<String> {
    None
}

/// The path of a line: its bytes when it has them.
pub(crate) fn read_path(text: &str, raw: Option<&str>) -> PathBuf {
    #[cfg(unix)]
    if let Some(raw) = raw
        && raw.is_ascii()
    {
        use std::os::unix::ffi::OsStringExt;
        let bytes: Option<Vec<u8>> = (0..raw.len() / 2)
            .map(|i| u8::from_str_radix(&raw[i * 2..i * 2 + 2], 16).ok())
            .collect();
        if let Some(bytes) = bytes {
            return std::ffi::OsString::from_vec(bytes).into();
        }
    }
    let _ = raw;
    PathBuf::from(text)
}

/// A folder with its links followed, whether it is still there or not: the
/// same number is found once it is gone.
fn settled(path: &Path) -> PathBuf {
    for there in path.ancestors() {
        if let Ok(real) = there.canonicalize() {
            return match path.strip_prefix(there) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    path.to_path_buf()
}

/// Makes a folder only the person can look into. An error of the kind
/// `AlreadyExists` when it is there.
fn make_private(folder: &Path) -> io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)
}

/// Adds lines at the end of a file of lines, on the disk before it returns.
fn append(path: &Path, lines: &str) -> io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    safe_file::append_line(path, lines.trim_end().as_bytes())?;
    let file = std::fs::File::options().append(true).open(path)?;
    file.sync_all()
}

fn line_of(line: &impl Serialize) -> io::Result<String> {
    let mut text = serde_json::to_string(line)?;
    text.push('\n');
    Ok(text)
}

fn disk(e: io::Error) -> NotKept {
    NotKept::Disk(e.to_string())
}

impl Keeper {
    /// The copies of a task in the project at `root`. The secrets of the
    /// `request` are already hidden. Nothing is written yet: a task that
    /// changes nothing leaves nothing.
    pub fn new(store: PathBuf, root: &Path, request: &str) -> Keeper {
        Keeper::with(Some(store), root, request, LIMITS)
    }

    /// Without a place to copy to: [`NotKept::Nowhere`] as soon as there is
    /// something to copy.
    pub fn nowhere() -> Keeper {
        Keeper::with(None, Path::new(""), "", LIMITS)
    }

    fn with(store: Option<PathBuf>, root: &Path, request: &str, limits: Limits) -> Keeper {
        Keeper(Arc::new(Mutex::new(Keeping {
            store,
            root: settled(root),
            shown: root.to_path_buf(),
            request: request.chars().take(REQUEST).collect(),
            limits,
            folder: None,
            held: None,
            last: 0,
            kept: HashMap::new(),
            others: 0,
            waiting: HashMap::new(),
            commanded: HashMap::new(),
            passing: HashMap::new(),
            left: HashMap::new(),
        })))
    }

    /// Whether there is a place to copy to: without one, nothing is ever
    /// kept.
    pub fn has_place(&self) -> bool {
        self.lock().store.is_some()
    }

    fn lock(&self) -> MutexGuard<'_, Keeping> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Copies the file at `full`, `rel` in the project, before it is
    /// touched. Nothing there: nothing is lost, and there is nothing to
    /// copy. The caller looks at the stamp again just before it touches the
    /// file.
    pub fn before(
        &self,
        full: &Path,
        rel: &str,
        doing: Doing,
        private: bool,
    ) -> Result<Copied, NotKept> {
        self.lock().before(full, rel, doing, private)
    }

    /// It is done; `now` is what was written, none for a file deleted.
    /// `copied` is none when the person accepted the loss: what was left
    /// there is still known. It never fails: the file is changed already, and
    /// a line that cannot be written leaves the first one, "about to".
    pub fn did(&self, copied: Option<Copied>, rel: &str, now: Option<&[u8]>) {
        self.lock().did(copied, rel, now);
    }

    /// It will not be done: the copy goes.
    pub fn give_up(&self, copied: Copied) {
        if let Some(n) = copied.n {
            self.lock().give_up(&[n]);
        }
    }

    /// Whether what is there now is exactly what this task left.
    pub fn ours(&self, full: &Path, rel: &str) -> bool {
        self.lock().ours(full, rel)
    }

    /// Copies files before a command runs, those it is asked. The same ones,
    /// not touched since, are not copied twice.
    pub fn before_command(&self, files: &[ToKeep], cancel: &AtomicBool) -> Missed {
        self.lock().before_command(files, cancel)
    }

    /// Says "done" for what the command changed. The other copies wait: good
    /// for the next change as long as the file has the same stamp.
    pub fn after_command(&self) {
        self.lock().after_command();
    }

    /// Nothing more to write for now: the copies that wait go, and the lock
    /// of the task. A task that did nothing leaves nothing. What comes after
    /// starts again.
    pub fn rest(&self) {
        self.lock().rest();
    }
}

impl Keeping {
    fn before(
        &mut self,
        full: &Path,
        rel: &str,
        doing: Doing,
        private: bool,
    ) -> Result<Copied, NotKept> {
        // A file another program writes gets three chances.
        for tried in 0..3 {
            if tried > 0 {
                std::thread::sleep(Duration::from_millis(30));
            }
            if let Some(copied) = self.try_before(full, rel, doing, private)? {
                return Ok(copied);
            }
        }
        Err(NotKept::Changing)
    }

    /// One try: none when the file changed while it was read.
    fn try_before(
        &mut self,
        full: &Path,
        rel: &str,
        doing: Doing,
        private: bool,
    ) -> Result<Option<Copied>, NotKept> {
        let unreadable = |e: io::Error| NotKept::Unreadable(e.to_string());
        let stamp = Stamp::of(full).map_err(unreadable)?;
        let thing = self.look(full, doing)?;
        let nothing = |stamp| Copied {
            n: None,
            now: None,
            stamp,
        };
        if matches!(thing, Thing::Nothing) {
            let n = (doing == Doing::Change)
                .then(|| self.made(full, rel, private))
                .flatten();
            return Ok(Some(Copied { n, ..nothing(None) }));
        }
        let link = matches!(thing, Thing::Link(_));
        if let Some(waiting) = self.waiting.get(full).filter(|w| w.link == link) {
            let n = waiting.n;
            if waiting.stamp == stamp {
                if doing == Doing::Command {
                    return Ok(Some(nothing(stamp)));
                }
                self.waiting.remove(full);
                return Ok(Some(Copied {
                    n: Some(n),
                    now: Some(doing.into()),
                    stamp,
                }));
            }
            self.let_go(full);
        }
        if matches!(doing, Doing::Change | Doing::PutBack) && self.ours(full, rel) {
            // Read since the stamp was taken: still the same file, or again.
            let same = Stamp::of(full).ok() == Some(stamp.clone());
            return Ok(same.then(|| nothing(stamp)));
        }
        let Some((n, line)) = self.copy(full, rel, doing.into(), &thing, private)? else {
            return Ok(None);
        };
        self.list(&[(n, line.size)], &line_of(&line).map_err(disk)?)?;
        if Stamp::of(full).ok() != Some(stamp.clone()) {
            self.give_up(&[n]);
            return Ok(None);
        }
        Ok(Some(Copied {
            n: Some(n),
            now: None,
            stamp,
        }))
    }

    /// What is there. Nothing is opened: a pipe would never end.
    fn look(&self, full: &Path, doing: Doing) -> Result<Thing, NotKept> {
        let unreadable = |e: io::Error| NotKept::Unreadable(e.to_string());
        let Some(own) = there(std::fs::symlink_metadata(full)).map_err(unreadable)? else {
            return Ok(Thing::Nothing);
        };
        if own.is_file() {
            return Ok(Thing::File);
        }
        if !own.is_symlink() {
            return Err(NotKept::NotAFile);
        }
        let to = std::fs::read_link(full).map_err(unreadable)?;
        // Deleted, or replaced: only the link goes, not what it leads to.
        if matches!(doing, Doing::Delete | Doing::Command) {
            return Ok(Thing::Link(to));
        }
        match there(std::fs::metadata(full)).map_err(unreadable)? {
            None => Ok(Thing::Link(to)),
            Some(_) if !inside::leads_inside(&self.root, full) => Ok(Thing::Link(to)),
            Some(behind) if behind.is_file() => Ok(Thing::File),
            Some(_) => Err(NotKept::NotAFile),
        }
    }

    /// Whether what is there now is what this task left.
    fn ours(&self, full: &Path, rel: &str) -> bool {
        match self.left.get(rel) {
            None => false,
            Some(None) => matches!(there(std::fs::symlink_metadata(full)), Ok(None)),
            Some(Some((len, sum))) => {
                std::fs::metadata(full).is_ok_and(|m| m.is_file() && m.len() == *len)
                    && std::fs::read(full).is_ok_and(|bytes| sum_of(&bytes) == *sum)
            }
        }
    }

    /// The path of a file in the project, its links followed; of a link kept
    /// as one, its own.
    fn place(&self, full: &Path, rel: &str, link: bool) -> PathBuf {
        let real = match (full.parent(), full.file_name()) {
            (Some(folder), Some(name)) if link => settled(folder).join(name),
            _ => settled(full),
        };
        match real.strip_prefix(&self.root) {
            Ok(rest) if !rest.as_os_str().is_empty() => rest.to_path_buf(),
            _ => PathBuf::from(rel),
        }
    }

    /// The line about a file that has no bytes of its own yet.
    fn line(&self, full: &Path, rel: &str, act: Did, link: Option<&Path>) -> Before {
        let (path, raw) = written(&self.place(full, rel, link.is_some()));
        // As it is written, `/` or not: it is put back the same.
        let link_raw = link.filter(|to| to.to_str().is_none()).and_then(raw_of);
        Before {
            v: VERSION,
            n: self.last,
            at: now_ms(),
            path,
            raw,
            act,
            size: 0,
            sum: String::new(),
            mode: None,
            link: link.map(|to| to.to_string_lossy().into_owned()),
            link_raw,
            private: false,
            content: false,
        }
    }

    /// Lists a file the agent is about to make. It is only to be told: when
    /// it cannot be written, nothing is lost.
    fn made(&mut self, full: &Path, rel: &str, private: bool) -> Option<u64> {
        self.store.as_ref()?;
        let listed = self.open().and_then(|_| {
            self.last += 1;
            let mut line = self.line(full, rel, Did::Make, None);
            line.private = private;
            self.list(&[(line.n, 0)], &line_of(&line).map_err(disk)?)?;
            Ok(line.n)
        });
        listed
            .inspect_err(|why| tracing::warn!(?why, "a new file of the agent is not listed"))
            .ok()
    }

    /// Copies what is there under the next number: the line to list it. None
    /// when it changed while it was read. A failure leaves nothing.
    fn copy(
        &mut self,
        full: &Path,
        rel: &str,
        act: Did,
        thing: &Thing,
        private: bool,
    ) -> Result<Option<(u64, Before)>, NotKept> {
        if self.store.is_none() {
            return Err(NotKept::Nowhere);
        }
        let unreadable = |e: io::Error| NotKept::Unreadable(e.to_string());
        let link = match thing {
            Thing::Link(to) => Some(to.as_path()),
            _ => None,
        };
        let meta = if link.is_some() {
            std::fs::symlink_metadata(full)
        } else {
            std::fs::metadata(full)
        }
        .map_err(unreadable)?;
        if link.is_none() && meta.len() > self.limits.largest {
            return Err(NotKept::TooLarge);
        }
        let folder = self.open()?;
        self.last += 1;
        let n = self.last;
        let mut line = self.line(full, rel, act, link);
        line.private = private;
        if link.is_some() {
            return Ok(Some((n, line)));
        }
        self.room(meta.len())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            line.mode = Some(meta.mode() & 0o7777);
        }
        let part = folder.join(format!("{n}.part"));
        let place = folder.join(n.to_string());
        let copied = copy_bytes(full, &part, meta.len()).and_then(|copied| {
            let Some(sum) = copied else {
                return Ok(None);
            };
            // Read again: what the disk gives back is what counts.
            let bytes = std::fs::read(&part).map_err(disk)?;
            if bytes.len() as u64 != meta.len() || sum_of(&bytes) != sum {
                return Err(NotKept::Disk("the copy is not the file".into()));
            }
            cut_here("copied");
            safe_file::rename(&part, &place).map_err(disk)?;
            Ok(Some(sum))
        });
        match copied {
            Ok(Some(sum)) => {
                line.size = meta.len();
                line.sum = sum;
                line.content = true;
                Ok(Some((n, line)))
            }
            other => {
                let _ = std::fs::remove_file(&part);
                let _ = std::fs::remove_file(&place);
                other.map(|_| None)
            }
        }
    }

    /// Adds the first lines of copies: this is the moment they count. When
    /// it fails, they are removed.
    fn list(&mut self, copies: &[(u64, u64)], lines: &str) -> Result<(), NotKept> {
        let Some(folder) = self.folder.clone() else {
            return Err(NotKept::Nowhere);
        };
        let entries = folder.join(ENTRIES);
        safe_file::flush_folder(&entries);
        cut_here("named");
        self.kept.extend(copies.iter().copied());
        append(&entries, lines).map_err(|e| {
            // A line written and not flushed may be there: it says no.
            let numbers: Vec<u64> = copies.iter().map(|(n, _)| *n).collect();
            self.give_up(&numbers);
            disk(e)
        })?;
        cut_here("listed");
        Ok(())
    }

    fn did(&mut self, copied: Option<Copied>, rel: &str, now: Option<&[u8]>) {
        cut_here("changed");
        let left = now.map(|bytes| (bytes.len() as u64, sum_of(bytes)));
        self.left.insert(rel.to_owned(), left);
        if let Some(copied) = copied
            && let Some(n) = copied.n
        {
            self.after(&[n], true, copied.now);
        }
    }

    fn give_up(&mut self, numbers: &[u64]) {
        if numbers.is_empty() {
            return;
        }
        self.after(numbers, false, None);
        for n in numbers {
            self.kept.remove(n);
            if let Some(folder) = &self.folder {
                let _ = std::fs::remove_file(folder.join(n.to_string()));
            }
        }
    }

    /// Adds the second lines. The copies are good without them.
    fn after(&self, numbers: &[u64], did: bool, act: Option<Did>) {
        let Some(folder) = self.folder.as_ref().filter(|f| f.is_dir()) else {
            return;
        };
        let lines: io::Result<String> = numbers
            .iter()
            .map(|n| {
                line_of(&After {
                    v: VERSION,
                    n: *n,
                    at: Some(now_ms()),
                    did,
                    act,
                })
            })
            .collect();
        if let Err(error) = lines.and_then(|lines| append(&folder.join(ENTRIES), &lines)) {
            tracing::warn!(%error, "the copies of the agent could not say what became of them");
        }
    }

    fn before_command(&mut self, files: &[ToKeep], cancel: &AtomicBool) -> Missed {
        let mut missed = Vec::new();
        // One flush for all the lines: there can be thousands of files.
        let mut lines = String::new();
        let mut copies: Vec<(u64, u64)> = Vec::new();
        let mut made: Vec<(&ToKeep, Waiting)> = Vec::new();
        for file in files {
            if cancel.load(Ordering::Relaxed) {
                missed.push((file.rel.clone(), NotKept::Changing));
                continue;
            }
            match self.for_command(file) {
                Ok(None) => {}
                Ok(Some((waiting, line))) => match line_of(&line) {
                    Ok(text) => {
                        lines.push_str(&text);
                        copies.push((waiting.n, line.size));
                        // Counted at once, for the room of the next ones.
                        self.kept.insert(waiting.n, line.size);
                        made.push((file, waiting));
                    }
                    Err(e) => missed.push((file.rel.clone(), disk(e))),
                },
                Err(why) => missed.push((file.rel.clone(), why)),
            }
        }
        if copies.is_empty() {
            return Missed(missed);
        }
        match self.list(&copies, &lines) {
            Ok(()) => {
                let made = made.into_iter().map(|(f, w)| (f.full.clone(), w));
                self.waiting.extend(made);
            }
            Err(why) => missed.extend(made.iter().map(|(f, _)| (f.rel.clone(), why.clone()))),
        }
        Missed(missed)
    }

    /// The copy of one file before a command, not listed yet; none when there
    /// is nothing to copy.
    fn for_command(&mut self, file: &ToKeep) -> Result<Option<(Waiting, Before)>, NotKept> {
        let unreadable = |e: io::Error| NotKept::Unreadable(e.to_string());
        for tried in 0..3 {
            if tried > 0 {
                std::thread::sleep(Duration::from_millis(30));
            }
            let stamp = Stamp::of(&file.full).map_err(unreadable)?;
            let thing = self.look(&file.full, Doing::Command)?;
            if matches!(thing, Thing::Nothing) {
                return Ok(None);
            }
            if let Some(waiting) = self.waiting.get(&file.full) {
                if waiting.stamp == stamp {
                    return Ok(None);
                }
                self.let_go(&file.full);
            }
            let act = Did::Command;
            let Some((n, line)) = self.copy(&file.full, &file.rel, act, &thing, file.private)?
            else {
                continue;
            };
            if Stamp::of(&file.full).ok() == Some(stamp.clone()) {
                let waiting = Waiting {
                    n,
                    link: line.link.is_some(),
                    passing: self.commanded.get(&file.full) == Some(&stamp),
                    stamp,
                    ran: false,
                };
                return Ok(Some((waiting, line)));
            }
            if let Some(folder) = &self.folder {
                let _ = std::fs::remove_file(folder.join(n.to_string()));
            }
        }
        Err(NotKept::Changing)
    }

    fn after_command(&mut self) {
        cut_here("run");
        let mut numbers = Vec::new();
        let mut between = Vec::new();
        self.waiting.retain(|full, waiting| {
            waiting.ran = true;
            let now = Stamp::of(full).ok();
            if now.as_ref() == Some(&waiting.stamp) {
                return true;
            }
            numbers.push(waiting.n);
            // A test database changes at each command: of what the commands
            // left, the last one is enough, or it would fill all the room.
            // What the person or the agent wrote between two commands stays.
            if waiting.passing {
                between.extend(self.passing.insert(full.clone(), waiting.n));
            }
            match now {
                Some(now) => self.commanded.insert(full.clone(), now),
                None => self.commanded.remove(full),
            };
            false
        });
        numbers.sort_unstable();
        self.after(&numbers, true, None);
        between.sort_unstable();
        self.give_up(&between);
    }

    /// Gives up a copy that waits for a file that changed since. Once a
    /// command ran, it stays, listed as "about to".
    fn let_go(&mut self, full: &Path) {
        if let Some(waiting) = self.waiting.remove(full)
            && !waiting.ran
        {
            self.give_up(&[waiting.n]);
        }
    }

    fn rest(&mut self) {
        let waiting = std::mem::take(&mut self.waiting).into_iter();
        let same = |full: &Path, w: &Waiting| Stamp::of(full).ok() == Some(w.stamp.clone());
        let mut numbers: Vec<u64> = waiting
            .filter(|(full, w)| !w.ran || same(full, w))
            .map(|(_, w)| w.n)
            .collect();
        numbers.sort_unstable();
        self.give_up(&numbers);
        let Some(held) = self.held.take() else {
            return;
        };
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let marked = || folder.join(MARK).exists();
        if self.kept.is_empty() || marked() {
            remove(&folder, held);
        } else {
            drop(held);
            // Asked between the two: whoever asked found it at work.
            if !marked() {
                return;
            }
            if let Ok(held) = Held::lock(&folder.join(RUN), Duration::ZERO) {
                remove(&folder, held);
            }
        }
        self.folder = None;
        self.kept.clear();
    }

    /// The folder of the task, made at the first copy, its lock held.
    fn open(&mut self) -> Result<PathBuf, NotKept> {
        let Some(store) = self.store.clone() else {
            return Err(NotKept::Nowhere);
        };
        if let Some(folder) = &self.folder {
            if self.held.is_some() {
                return Ok(folder.clone());
            }
            // After a rest. It may be gone: asked to be forgotten, or old.
            let run = folder.join(RUN);
            if run.exists()
                && let Ok(held) = Held::lock(&run, PATIENCE)
                && run.exists()
                && !folder.join(MARK).exists()
            {
                let folder = folder.clone();
                self.held = Some(held);
                self.others = size_of(&store).saturating_sub(size_of(&folder));
                return Ok(folder);
            }
            self.folder = None;
            self.kept.clear();
        }
        let project = history::folder(&store, &self.root);
        let start = || -> io::Result<(PathBuf, Held)> {
            if let Some(parent) = store.parent() {
                std::fs::create_dir_all(parent)?;
            }
            for folder in [&store, &project] {
                match make_private(folder) {
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                    made => made?,
                }
            }
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let at = now_ms();
            // One folder for each task: two windows never share one.
            let folder = project.join(format!(
                "{at}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            make_private(&folder)?;
            let held = Held::lock(&folder.join(RUN), PATIENCE)?;
            let run = RunFile {
                v: VERSION,
                root: self.shown.to_string_lossy().into_owned(),
                request: self.request.clone(),
                at,
            };
            for (name, bytes) in [(RUN, serde_json::to_vec(&run)?), (ENTRIES, Vec::new())] {
                let mut file = safe_file::create(&folder.join(name), true)?;
                file.write_all(&bytes)?;
                file.sync_all()?;
            }
            safe_file::flush_folder(&folder.join(RUN));
            safe_file::flush_folder(&folder);
            safe_file::flush_folder(&project);
            Ok((folder, held))
        };
        // Another window may remove the folder of the project, empty, at the
        // moment this one makes its own in it.
        let (folder, held) = start()
            .or_else(|e| match e.kind() {
                ErrorKind::NotFound => start(),
                _ => Err(e),
            })
            .map_err(disk)?;
        self.last = 0;
        self.commanded.clear();
        self.passing.clear();
        self.others = size_of(&store);
        self.held = Some(held);
        self.folder = Some(folder.clone());
        Ok(folder)
    }

    /// Makes room for `size` bytes more.
    fn room(&mut self, size: u64) -> Result<(), NotKept> {
        let own: u64 = self.kept.values().sum();
        let most = self.limits.most;
        if own + size > most {
            return Err(NotKept::Full);
        }
        if self.others + own + size > most
            && let Some(store) = &self.store
        {
            prune(store, now_ms(), most - size);
            let folder = self.folder.as_deref().map_or(0, size_of);
            self.others = size_of(store).saturating_sub(folder);
            if self.others + own + size > most {
                return Err(NotKept::Full);
            }
        }
        Ok(())
    }
}

/// Copies the `len` bytes of a file as it reads them, on the disk before it
/// returns: their sum. None when there are more or fewer.
fn copy_bytes(from: &Path, to: &Path, len: u64) -> Result<Option<String>, NotKept> {
    let unreadable = |e: io::Error| NotKept::Unreadable(e.to_string());
    let mut source = std::fs::File::open(from).map_err(unreadable)?;
    let mut out = safe_file::create(to, true).map_err(disk)?;
    let mut sum = Sha256::new();
    let mut read = 0;
    let mut piece = vec![0; 1 << 20];
    loop {
        let count = match source.read(&mut piece) {
            Ok(0) => break,
            Ok(count) => count,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(unreadable(e)),
        };
        read += count as u64;
        if read > len {
            return Ok(None);
        }
        sum.update(&piece[..count]);
        cut_here("half copied");
        out.write_all(&piece[..count]).map_err(disk)?;
    }
    out.sync_all().map_err(disk)?;
    Ok((read == len).then(|| hex(&sum.finalize())))
}

/// The bytes under a folder, no link followed.
fn size_of(folder: &Path) -> u64 {
    let mut total = 0;
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => folders.push(entry.path()),
                Ok(m) if m.is_file() => total += m.len(),
                _ => {}
            }
        }
    }
    total
}

/// The folders in a folder, no link followed.
fn folders(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

/// The folders of all the tasks, and when each began.
fn all_tasks(store: &Path) -> Vec<(i64, PathBuf)> {
    let mut found: Vec<(i64, PathBuf)> = folders(store)
        .iter()
        .flat_map(|project| folders(project))
        .filter_map(|task| {
            let name = task.file_name()?.to_str()?;
            let at = name.split('-').next()?.parse().ok()?;
            Some((at, task))
        })
        .collect();
    found.sort();
    found
}

/// Removes the folder of a task, whose lock is held. A stop in the middle
/// leaves the mark: the rest goes at the next launch.
fn remove(folder: &Path, held: Held) {
    let mark = folder.join(MARK);
    let _ = std::fs::File::create(&mark);
    // Without this file, nobody takes the folder for one to go on with.
    let _ = std::fs::remove_file(folder.join(RUN));
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if name != LOCK && name != MARK {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    // A folder is not removed on Windows while a file of it is open.
    drop(held);
    let _ = std::fs::remove_file(folder.join(LOCK));
    let _ = std::fs::remove_file(&mark);
    if let Err(error) = std::fs::remove_dir(folder) {
        // What could not go is tried again later.
        let _ = std::fs::File::create(&mark);
        tracing::warn!(%error, "copies of the agent could not be removed");
        return;
    }
    if let Some(project) = folder.parent() {
        // Only when it is empty.
        let _ = std::fs::remove_dir(project);
    }
}

/// The lock of a task that does not work; none for one at work, here or in
/// another window.
fn free(folder: &Path) -> Option<Held> {
    Held::lock(&folder.join(RUN), Duration::ZERO).ok()
}

/// Removes what is to be forgotten, what is older than [`DAYS`], then the
/// oldest until `most` bytes are left; never a task at work, nor one younger
/// than an hour. A task is as old as the last file it touched: one that
/// worked for hours may have deleted a file a moment ago. One window at a
/// time: the others have nothing to do.
fn prune(store: &Path, now: i64, most: u64) {
    if !store.is_dir() {
        return;
    }
    let Ok(_held) = Held::lock(&store.join("prune.json"), Duration::ZERO) else {
        return;
    };
    let mut left = Vec::new();
    for (began, folder) in all_tasks(store) {
        let marked = folder.join(MARK).exists();
        let mut entries = read_entries(&folder);
        // A clock that went back makes nothing older.
        let age = |at: i64| now - at.min(now);
        let last = entries.last(&folder).unwrap_or(began).max(began);
        // A newer VYRON takes care of its own.
        if (entries.newer || matches!(read_run(&folder), Run::Newer)) && !marked {
            continue;
        }
        let Some(held) = free(&folder) else {
            continue;
        };
        if !marked && age(last) <= DAYS * DAY {
            // The first copies of a task that went on for days.
            let too_old = |at: i64| age(at) > DAYS * DAY;
            forget_old(&folder, &mut entries, too_old);
        }
        let nothing = clean(&folder, &entries) && age(last) > YOUNG;
        if marked || age(last) > DAYS * DAY || nothing {
            remove(&folder, held);
        } else if age(last) > YOUNG {
            left.push((last, folder));
        }
    }
    // Those that began first first, when they ended together.
    left.sort_by_key(|(last, _)| *last);
    let mut total = size_of(store);
    for (_, folder) in &left {
        if total <= most {
            break;
        }
        if let Some(held) = free(folder) {
            total = total.saturating_sub(size_of(folder));
            remove(folder, held);
        }
    }
}

/// Gives up the copies of a task that are too old, its lock held: nothing is
/// kept longer than what is told.
fn forget_old(folder: &Path, entries: &mut Entries, too_old: impl Fn(i64) -> bool) {
    let old = |file: &Listed| file.did != Some(false) && too_old(file.last);
    let lines: String = (entries.files.iter())
        .filter(|file| old(file))
        .filter_map(|file| {
            let line = After {
                v: VERSION,
                n: file.line.n,
                at: None,
                did: false,
                act: None,
            };
            line_of(&line).ok()
        })
        .collect();
    if let Err(error) = append(&folder.join(ENTRIES), &lines) {
        tracing::warn!(%error, "the old copies of the agent could not be given up");
        return;
    }
    // Their bytes go with those of all that was given up.
    for file in entries.files.iter_mut().filter(|file| old(file)) {
        file.did = Some(false);
    }
}

/// Removes the bytes nothing lists, left by a stop, from a task whose lock is
/// held. Whether nothing is left to find in it.
fn clean(folder: &Path, entries: &Entries) -> bool {
    let (given_up, wanted): (Vec<_>, Vec<_>) =
        (entries.files.iter()).partition(|file| file.did == Some(false));
    let numbers = |files: Vec<&Listed>| -> HashSet<u64> {
        files.into_iter().map(|file| file.line.n).collect()
    };
    let (given_up, wanted) = (numbers(given_up), numbers(wanted));
    let mut unknown = false;
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let (number, part) = match name.strip_suffix(".part") {
            Some(number) => (number, true),
            None => (name.as_str(), false),
        };
        let Ok(n) = number.parse::<u64>() else {
            continue;
        };
        if part || given_up.contains(&n) {
            let _ = std::fs::remove_file(entry.path());
        } else if !wanted.contains(&n) {
            // A line that cannot be read may be the one of these bytes.
            if entries.bad > 0 {
                unknown = true;
            } else {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    wanted.is_empty() && !unknown && entries.bad == 0
}

enum Run {
    Good(RunFile),
    Newer,
    /// Cut, or gone.
    Bad,
}

fn read_run(folder: &Path) -> Run {
    let bytes = std::fs::read(folder.join(RUN)).unwrap_or_default();
    if newer(&bytes) {
        return Run::Newer;
    }
    serde_json::from_slice(&bytes).map_or(Run::Bad, Run::Good)
}

/// Whether a newer VYRON wrote this object.
fn newer(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Written {
        v: u64,
    }
    serde_json::from_slice::<Written>(bytes).is_ok_and(|w| w.v > VERSION)
}

/// A file of a task.
struct Listed {
    /// The first line.
    line: Before,
    /// What the second one says; none when there is none.
    did: Option<bool>,
    /// When it was last spoken of.
    last: i64,
}

#[derive(Default)]
struct Entries {
    files: Vec<Listed>,
    /// How many lines are not understood.
    bad: usize,
    newer: bool,
}

impl Entries {
    /// When the task in `folder` last touched a file that is still listed.
    fn last(&self, folder: &Path) -> Option<i64> {
        let listed = self.files.iter().filter(|file| file.did != Some(false));
        // A line that cannot be read may be the last one: the date of the
        // file says when it was written.
        let unread = || {
            let written = std::fs::metadata(folder.join(ENTRIES)).ok()?;
            let since = written.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some(since.as_millis() as i64)
        };
        listed
            .map(|file| file.last)
            .chain((self.bad > 0).then(unread).flatten())
            .max()
    }
}

fn read_entries(folder: &Path) -> Entries {
    let mut found = Entries::default();
    let bytes = match there(std::fs::read(folder.join(ENTRIES))) {
        Ok(bytes) => bytes.unwrap_or_default(),
        // Not read is not empty.
        Err(_) => {
            found.bad = 1;
            return found;
        }
    };
    for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        if newer(line) {
            found.newer = true;
        } else if let Ok(before) = serde_json::from_slice::<Before>(line) {
            found.files.push(Listed {
                last: before.at,
                line: before,
                did: None,
            });
        } else if let Ok(after) = serde_json::from_slice::<After>(line) {
            let file = found.files.iter_mut().find(|f| f.line.n == after.n);
            if let Some(file) = file {
                file.did = Some(after.did);
                file.line.act = after.act.unwrap_or(file.line.act);
                file.last = file.last.max(after.at.unwrap_or(file.last));
            }
        } else {
            found.bad += 1;
        }
    }
    found
}

/// A task that left copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskId {
    folder: PathBuf,
}

/// A copy of a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyId {
    task: TaskId,
    n: u64,
}

/// What is kept of a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskKept {
    /// Which one.
    pub id: TaskId,
    /// Its project, as the person knew it; none when it was cut.
    pub root: Option<PathBuf>,
    /// What was asked, its start.
    pub request: String,
    /// When it began, in milliseconds since 1970.
    pub at: i64,
    /// It still works, in this window or another one.
    pub working: bool,
    /// A newer VYRON wrote some of it: nothing of it is to be touched.
    pub newer: bool,
    /// How many of its lines cannot be read.
    pub unread: usize,
    /// The bytes it takes.
    pub size: u64,
    /// Its files, in the order they were touched. Those given up are not
    /// there.
    pub files: Vec<FileKept>,
}

impl TaskKept {
    /// Whether it worked in the project at `root`.
    pub fn is_of(&self, root: &Path) -> bool {
        self.id.folder.parent().and_then(Path::file_name)
            == history::folder(Path::new(""), &settled(root)).file_name()
    }
}

/// What is kept of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileKept {
    /// Which copy.
    pub id: CopyId,
    /// When it was copied, in milliseconds since 1970.
    pub at: i64,
    /// Its path in the project, with `/`, to be shown.
    pub path: String,
    /// The same, to be used.
    pub place: PathBuf,
    /// What was done to it.
    pub act: Did,
    /// Whether it is known to be done. Not known, VYRON stopped in between:
    /// nobody knows whether the agent or the person changed it.
    pub done: bool,
    /// Its size.
    pub size: u64,
    /// The permissions it had, on Unix.
    pub mode: Option<u32>,
    /// Where it led, when it was a link.
    pub link: Option<PathBuf>,
    /// It holds secrets: it is not to be shown where a model can read it.
    pub private: bool,
    /// There are bytes to put back, or a link: not for a file the agent
    /// made.
    pub kept: bool,
    sum: String,
}

/// What a file is now, beside its copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    /// The same.
    Same,
    /// Something else is there.
    Other,
    /// Nothing is there.
    Gone,
}

impl FileKept {
    /// What is there now, in the project at `root`: its size first, then its
    /// bytes. It reads the file: not for the thread of the window.
    pub fn now(&self, root: &Path) -> Now {
        let full = root.join(&self.place);
        let Ok(own) = there(std::fs::symlink_metadata(&full)) else {
            return Now::Other;
        };
        let Some(own) = own else {
            return Now::Gone;
        };
        let same = match &self.link {
            Some(to) => own.is_symlink() && std::fs::read_link(&full).is_ok_and(|now| now == *to),
            None => {
                std::fs::metadata(&full).is_ok_and(|m| m.is_file() && m.len() == self.size)
                    && std::fs::read(&full).is_ok_and(|bytes| sum_of(&bytes) == self.sum)
            }
        };
        if same { Now::Same } else { Now::Other }
    }
}

/// Why a copy was not put back: nothing was touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PutBack {
    /// A newer VYRON made it.
    Newer,
    /// It is gone, or no longer what was copied.
    Damaged,
    /// Its place is not in the project.
    Outside,
    /// What is there now could not be kept.
    NotKept(NotKept),
    /// The file changed at this very moment.
    Changed,
    /// The disk said no: why.
    Disk(String),
}

/// What to forget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forget {
    /// A task.
    Task(TaskId),
    /// All the tasks of the project at this place.
    Project(PathBuf),
    /// Everything.
    All,
}

/// All the copies, to look at them, put one back, or remove them.
#[derive(Debug, Clone)]
pub struct Copies {
    store: PathBuf,
}

impl Copies {
    /// Those of this folder, that may not be there yet.
    pub fn new(store: PathBuf) -> Copies {
        Copies { store }
    }

    /// Whether the system lets them be looked at. None yet is fine.
    pub fn can_be_read(&self) -> bool {
        match std::fs::read_dir(&self.store) {
            Ok(_) => true,
            Err(e) => e.kind() == ErrorKind::NotFound,
        }
    }

    /// The tasks that left copies, the newest first. What is asked to be
    /// forgotten is not there any more.
    pub fn tasks(&self) -> Vec<TaskKept> {
        let tasks = all_tasks(&self.store).into_iter().rev();
        tasks
            .filter(|(_, folder)| !folder.join(MARK).exists())
            .filter_map(|(at, folder)| task(at, folder))
            .collect()
    }

    /// The bytes they take.
    pub fn size(&self) -> u64 {
        size_of(&self.store)
    }

    fn find(&self, id: &CopyId) -> Option<(FileKept, bool)> {
        // Never out of the copies, whatever the number says.
        if !id.task.folder.starts_with(&self.store) {
            return None;
        }
        let task = task(0, id.task.folder.clone())?;
        let newer = task.newer;
        let file = task.files.into_iter().find(|f| f.id == *id)?;
        Some((file, newer))
    }

    /// The bytes of a copy: an error when they are not the ones that were
    /// copied.
    pub fn content(&self, id: &CopyId) -> io::Result<Vec<u8>> {
        let (file, _) = self.find(id).ok_or(ErrorKind::NotFound)?;
        content(&file)
    }

    /// Puts a file back in the project at `root`. What is there now is
    /// copied first with `keep`. Nothing is run: it works in a folder that is
    /// not trusted. Gives the file, to be read again.
    pub fn put_back(&self, id: &CopyId, root: &Path, keep: &Keeper) -> Result<PathBuf, PutBack> {
        let (file, newer) = self.find(id).ok_or(PutBack::Damaged)?;
        if newer {
            return Err(PutBack::Newer);
        }
        let bytes = match file.link {
            Some(_) => Vec::new(),
            None => content(&file).map_err(|_| PutBack::Damaged)?,
        };
        let (full, _) = inside::inside(root, &file.place).map_err(|_| PutBack::Outside)?;
        if file.now(root) == Now::Same {
            return Ok(full);
        }
        // A link takes the place of what is there, a link too.
        let copied = if file.link.is_some() {
            keep.lock().replaced(&full, &file.path, file.private)
        } else {
            keep.before(&full, &file.path, Doing::PutBack, file.private)
        }
        .map_err(PutBack::NotKept)?;
        let write = || -> io::Result<()> {
            if let Some(folder) = full.parent() {
                std::fs::create_dir_all(folder)?;
            }
            match &file.link {
                Some(to) => inside::make_link(to, &full),
                None => inside::write_inside(root, &full, &bytes, file.mode),
            }
        };
        if Stamp::of(&full).ok() != Some(copied.stamp.clone()) {
            keep.give_up(copied);
            return Err(PutBack::Changed);
        }
        if let Err(e) = write() {
            keep.give_up(copied);
            return Err(PutBack::Disk(e.to_string()));
        }
        let now = file.link.is_none().then_some(bytes.as_slice());
        keep.did(Some(copied), &file.path, now);
        Ok(full)
    }

    /// Removes what is too old, or too much, at the time `now` in
    /// milliseconds since 1970. For the launch, on a thread of its own.
    pub fn prune(&self, now: i64) {
        prune(&self.store, now, MOST);
    }

    /// Removes copies for good. Those of a task at work go when it is done:
    /// how many.
    pub fn forget(&self, what: Forget) -> io::Result<usize> {
        let tasks: Vec<PathBuf> = match what {
            Forget::Task(id) => vec![id.folder],
            Forget::Project(root) => folders(&history::folder(&self.store, &settled(&root))),
            Forget::All => all_tasks(&self.store).into_iter().map(|t| t.1).collect(),
        };
        let mut later = 0;
        for folder in tasks {
            if !folder.starts_with(&self.store) || !folder.is_dir() {
                continue;
            }
            if let Some(held) = free(&folder) {
                remove(&folder, held);
                continue;
            }
            std::fs::File::create(folder.join(MARK))?;
            // It may have ended just now, before it could see the mark.
            match free(&folder) {
                Some(held) => remove(&folder, held),
                None => later += 1,
            }
        }
        Ok(later)
    }
}

impl Keeping {
    /// Copies what is there, a link as a link, before something takes its
    /// place.
    fn replaced(&mut self, full: &Path, rel: &str, private: bool) -> Result<Copied, NotKept> {
        let link = std::fs::symlink_metadata(full).is_ok_and(|m| m.is_symlink());
        let doing = if link { Doing::Delete } else { Doing::PutBack };
        let copied = self.before(full, rel, doing, private)?;
        Ok(copied.for_putting_back())
    }
}

/// The bytes of a copy, its size and its sum checked.
fn content(file: &FileKept) -> io::Result<Vec<u8>> {
    if !file.kept || file.link.is_some() {
        return Err(ErrorKind::NotFound.into());
    }
    let place = file.id.task.folder.join(file.id.n.to_string());
    if std::fs::metadata(&place)?.len() != file.size {
        return Err(ErrorKind::InvalidData.into());
    }
    let bytes = std::fs::read(&place)?;
    if sum_of(&bytes) != file.sum {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

/// What is kept of the task in a folder; none when there is nothing to find.
fn task(at: i64, folder: PathBuf) -> Option<TaskKept> {
    let run = read_run(&folder);
    let entries = read_entries(&folder);
    let id = TaskId {
        folder: folder.clone(),
    };
    let files: Vec<FileKept> = entries
        .files
        .into_iter()
        .filter(|file| file.did != Some(false))
        .map(|Listed { line, did, .. }| FileKept {
            id: CopyId {
                task: id.clone(),
                n: line.n,
            },
            at: line.at,
            place: read_path(&line.path, line.raw.as_deref()),
            path: line.path,
            act: line.act,
            done: did == Some(true),
            size: line.size,
            mode: line.mode,
            link: line
                .link
                .as_deref()
                .map(|to| read_path(to, line.link_raw.as_deref())),
            private: line.private,
            kept: line.content || line.link.is_some(),
            sum: line.sum,
        })
        .collect();
    let newer = entries.newer || matches!(run, Run::Newer);
    if files.is_empty() && !newer && entries.bad == 0 {
        return None;
    }
    let working = free(&folder).is_none();
    let (root, request, at) = match run {
        Run::Good(run) => (Some(run.root.into()), run.request, run.at),
        _ => (None, String::new(), at),
    };
    Some(TaskKept {
        id,
        root,
        request,
        at,
        working,
        newer,
        unread: entries.bad,
        size: size_of(&folder),
        files,
    })
}

/// Where a test stops the program.
#[cfg(not(test))]
fn cut_here(_name: &str) {}

#[cfg(test)]
use tests::cut_here;

#[cfg(test)]
mod tests;
