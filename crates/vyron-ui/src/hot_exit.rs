//! Quitting without losing anything: the documents with changes not saved,
//! those without a file too, are kept aside when the window closes, and
//! come back as they were, still unsaved, at the next launch. Nothing is
//! asked; nothing is written to the files themselves.
//!
//! They are also kept aside while you work, a moment after each change: if
//! VYRON stops on an error, or the computer does, they come back all the same.
//!
//! Each window has its own file, and holds its lock: a window that opens
//! takes the files of those that are closed, never the texts of one still
//! open. A file goes once its texts are in the one of the window that took
//! them, not before.

use crate::document::Document;
use crate::view::Notice;
use crate::workbench::Workbench;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::safe_file::{self, Held};
use vyron_filesystem::{DocumentId, LineEnding, Stamp};
use vyron_panel::task::{Ended, Task};

/// A document kept aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Backup {
    /// Its file; none for a new document.
    pub path: Option<PathBuf>,
    /// The name of a new document.
    pub name: String,
    pub text: String,
    pub line: usize,
    pub column: usize,
    /// Its file as it was when its text was last read or saved: if it is
    /// not that any more, another program wrote it. None if that is not
    /// known, or if it had changed already.
    pub disk: Option<Stamp>,
    /// How its lines end: a file that is gone cannot say it again. None in
    /// what an older VYRON kept.
    pub ending: Option<LineEnding>,
}

impl Backup {
    /// Writes it as a JSON object, its text straight from where it is.
    fn write_json(&self, out: &mut impl Write) -> std::io::Result<()> {
        let fields = json!({
            "path": self.path.as_ref().map(|p| p.to_string_lossy()),
            "name": self.name,
            "line": self.line,
            "column": self.column,
            "disk": self.disk.and_then(Stamp::to_json),
            "ending": self.ending.map(|e| e.to_string()),
        });
        let fields = serde_json::to_string(&fields).map_err(std::io::Error::other)?;
        out.write_all(b"{\"text\":")?;
        serde_json::to_writer(&mut *out, &self.text).map_err(std::io::Error::other)?;
        out.write_all(b",")?;
        // The other fields, without their braces.
        out.write_all(&fields.as_bytes()[1..fields.len() - 1])?;
        out.write_all(b"}")
    }

    fn from_json(v: &Value) -> Option<Backup> {
        let number = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
        Some(Backup {
            path: v.get("path").and_then(Value::as_str).map(PathBuf::from),
            name: v
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            text: v.get("text")?.as_str()?.to_owned(),
            line: number("line"),
            column: number("column"),
            disk: v.get("disk").and_then(Stamp::from_json),
            ending: v.get("ending").and_then(Value::as_str).and_then(|e| {
                let known = [LineEnding::Lf, LineEnding::Crlf];
                known.into_iter().find(|l| l.to_string() == e)
            }),
        })
    }
}

/// The one file of an older VYRON, next to what VYRON remembers. Its lock
/// is that of the names of the others: held while a window makes its own, or
/// takes those of the windows closed.
fn file_of(state: &Path) -> PathBuf {
    state.with_file_name("unsaved.json")
}

/// The files of the windows, open or closed, the last written first; that of
/// an older VYRON too.
fn files(state: &Path) -> Vec<PathBuf> {
    let folder = state.parent().unwrap_or(Path::new("."));
    let names: BTreeSet<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name == "unsaved.json" {
                return Some(entry.path());
            }
            // A lock without its file is what a window that stopped left.
            let rest = name.strip_prefix("unsaved-")?;
            let ours = rest.ends_with(".json") || rest.ends_with(".lock");
            ours.then(|| entry.path().with_extension("json"))
        })
        .collect();
    let mut files: Vec<PathBuf> = names.into_iter().collect();
    let when = |f: &PathBuf| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    files.sort_by_cached_key(|f| std::cmp::Reverse(when(f)));
    files
}

/// What this window keeps aside, and what it took from others.
#[derive(Default)]
pub(crate) struct Aside {
    /// Its file, once there was something to keep.
    own: Option<Own>,
    /// The files whose texts are not yet in its own.
    taken: Vec<Taken>,
    /// The documents that came back, by number, until they are saved or
    /// closed.
    back: HashSet<DocumentId>,
    /// How many of them had changes, last time.
    left: usize,
}

impl Aside {
    /// A document was saved: what is changed in it from now on is not what
    /// came back.
    pub(crate) fn saved(&mut self, document: DocumentId) {
        self.back.remove(&document);
    }
}

/// The file of this window. Its lock is given up when it is dropped.
struct Own {
    file: PathBuf,
    /// None on a disk without locks.
    held: Option<Held>,
}

impl Own {
    /// A name no window has. The lock of the names is held.
    fn new(state: &Path) -> Own {
        static WINDOWS: AtomicU64 = AtomicU64::new(0);
        loop {
            let number = WINDOWS.fetch_add(1, Ordering::Relaxed);
            let name = format!("unsaved-{}-{number}.json", std::process::id());
            let file = state.with_file_name(name);
            // Left by a program that had the same number.
            if file.exists() || file.with_extension("lock").exists() {
                continue;
            }
            match Held::lock(&file, Duration::ZERO) {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                held => {
                    return Own {
                        file,
                        held: held.ok(),
                    };
                }
            }
        }
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        self.held = None;
        if !self.file.exists() {
            let _ = std::fs::remove_file(self.file.with_extension("lock"));
        }
    }
}

/// A file of a window closed, whose texts were read.
struct Taken {
    file: PathBuf,
    held: Option<Held>,
    /// It holds something that is not understood.
    damaged: bool,
}

impl Taken {
    /// Its texts are in the file of this window: it goes. A damaged one is
    /// set aside instead, and the answer is where.
    fn done(self) -> Option<PathBuf> {
        let place = self.damaged.then(|| {
            let _ = safe_file::keep_private(&self.file);
            safe_file::set_aside(&self.file).unwrap_or_else(|_| self.file.clone())
        });
        if place.is_none() {
            match std::fs::remove_file(&self.file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    tracing::warn!("could not remove {}: {e}", self.file.display());
                }
                _ => {}
            }
        }
        let _ = std::fs::remove_file(self.file.with_extension("json.part"));
        if let Some(held) = self.held {
            drop(held);
            let _ = std::fs::remove_file(self.file.with_extension("lock"));
        }
        place
    }
}

/// Writes the documents kept aside, all at once and on the disk: a file half
/// written is never read. Only the person can read it.
fn write(file: &Path, backups: &[Backup]) -> std::io::Result<()> {
    if backups.is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = file.with_extension("json.part");
    let _ = std::fs::remove_file(&part);
    let mut out = std::io::BufWriter::new(safe_file::create(&part, true)?);
    let written = (|| {
        // Written as it goes: the text of a big file is not copied once more
        // into a JSON value, then into a JSON text.
        out.write_all(b"[")?;
        for (i, backup) in backups.iter().enumerate() {
            if i > 0 {
                out.write_all(b",")?;
            }
            backup.write_json(&mut out)?;
        }
        out.write_all(b"]")?;
        let out = out.into_inner().map_err(|e| e.into_error())?;
        out.sync_all()?;
        drop(out);
        safe_file::rename(&part, file)
    })();
    match &written {
        Ok(()) => safe_file::flush_folder(file),
        Err(_) => {
            let _ = std::fs::remove_file(&part);
        }
    }
    written
}

/// The seconds after a change before the documents are kept aside.
pub(crate) const KEEP_AFTER: f64 = 2.0;

/// The seconds more before it is tried again when it failed.
const RETRY_AFTER: f64 = 28.0;

/// The number of each writing, in the order they were asked for.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// For each file, the number of the last writing done.
static WRITTEN: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);

/// The number of a new writing.
fn next_writing() -> u64 {
    ASKED.fetch_add(1, Ordering::SeqCst) + 1
}

/// Writes the documents kept aside, unless a writing asked for later has
/// already been done: one made in the background never undoes a newer one.
fn write_newest(file: &Path, number: u64, backups: &[Backup]) -> std::io::Result<()> {
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    let done = written.get_or_insert_with(HashMap::new);
    if done.get(file).is_some_and(|&n| n > number) {
        return Ok(());
    }
    write(file, backups)?;
    done.insert(file.to_path_buf(), number);
    Ok(())
}

/// What tells the documents with changes apart: which, and at which change;
/// and the texts that wait for their file.
pub(crate) fn signature<'a>(
    docs: impl IntoIterator<Item = &'a Document>,
    waiting: &HashMap<PathBuf, Backup>,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for d in docs {
        d.id.hash(&mut h);
        d.buffer.version().hash(&mut h);
    }
    let mut paths: Vec<&PathBuf> = waiting.keys().collect();
    paths.sort();
    paths.hash(&mut h);
    h.finish()
}

/// Reads the documents of the windows closed, and says in which files they
/// were. Those of a window still open are left to it; that of an older VYRON
/// is read when `old` says no other window reads it. That of a newer VYRON
/// stays in its place under its name, where it looks for it: the last ones
/// are those.
fn take(state: &Path, old: bool) -> (Vec<Backup>, Vec<Taken>, Vec<PathBuf>) {
    let (mut backups, mut taken, mut newer) = (Vec::new(), Vec::new(), Vec::new());
    for file in files(state) {
        let lock = file.with_extension("lock");
        let had_lock = lock.exists();
        let held = if file == file_of(state) {
            if !old {
                continue;
            }
            None
        } else {
            match Held::lock(&file, Duration::ZERO) {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                // On a disk without locks: twice is better than never.
                held => held.ok(),
            }
        };
        let mut this = Taken {
            file,
            held,
            damaged: false,
        };
        match std::fs::read(&this.file) {
            Ok(bytes) => {
                let list = match serde_json::from_slice(&bytes) {
                    Ok(Value::Array(list)) => list,
                    Ok(value) if safe_file::is_newer(&value, 1) => {
                        // Its lock is given up: another window can take it.
                        if this.held.take().is_some() && !had_lock {
                            let _ = std::fs::remove_file(&lock);
                        }
                        newer.push(this.file);
                        continue;
                    }
                    _ => {
                        this.damaged = true;
                        Vec::new()
                    }
                };
                for value in list {
                    match Backup::from_json(&value) {
                        Some(backup) => backups.push(backup),
                        None => this.damaged = true,
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!("could not read {}: {e}", this.file.display());
                this.damaged = true;
            }
        }
        taken.push(this);
    }
    (backups, taken, newer)
}

/// What is kept aside for the files of a folder that is about to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Left {
    /// Nothing that is not on the disk.
    Nothing,
    /// A window that was closed left text for these files.
    Texts(Vec<PathBuf>),
    /// Another window is open, and keeps text for one of them.
    ElsewhereOpen,
    /// Something is there that cannot be read, or understood.
    Unread,
}

/// Looks for texts kept aside for the files under `folder`, which is as the
/// system names it: they come back at the next launch, and there would be no
/// file to put them in. Nothing is changed. `mine` are the files whose texts
/// this window already has.
pub(crate) fn left_under(state: &Path, folder: &Path, mine: &[PathBuf]) -> Left {
    let others = || files(state).into_iter().filter(|f| !mine.contains(f));
    if others().next().is_none() {
        return Left::Nothing;
    }
    // A window that opens is taking the texts of others: they are nowhere to
    // be read for a moment.
    let names = Held::lock(&file_of(state), Duration::from_millis(200));
    if names
        .as_ref()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
    {
        return Left::ElsewhereOpen;
    }
    let mut left = Vec::new();
    for file in others() {
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Left::Unread,
        };
        let list: Option<Vec<Value>> = serde_json::from_slice(&bytes).ok();
        let backups = list.map(|l| l.iter().map(Backup::from_json).collect());
        let Some(backups): Option<Vec<Backup>> = backups.flatten() else {
            return Left::Unread;
        };
        let texts = backups.into_iter().filter_map(|b| {
            let path = b.path?;
            let place = vyron_core::paths::real(&path);
            (place.starts_with(folder) && !is_on_disk(&place, &b.text)).then_some(path)
        });
        let texts: Vec<PathBuf> = texts.collect();
        // The lock of an older VYRON is that of the names.
        let is_open = file != file_of(state)
            && Held::lock(&file, Duration::ZERO)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock);
        if is_open && !texts.is_empty() {
            return Left::ElsewhereOpen;
        }
        left.extend(texts);
    }
    left.sort();
    left.dedup();
    if left.is_empty() {
        Left::Nothing
    } else {
        Left::Texts(left)
    }
}

/// Whether a file holds this text already.
fn is_on_disk(path: &Path, text: &str) -> bool {
    let bytes = std::fs::read(path).unwrap_or_default();
    // An empty text for a file that is not there is one more thing to lose.
    path.is_file()
        && vyron_filesystem::text::decode(&bytes)
            .is_ok_and(|there| !there.lossy && there.text == text.replace("\r\n", "\n"))
}

impl Workbench {
    /// The file of this window, its lock held from now on.
    fn own_file(&mut self) -> Option<PathBuf> {
        let state = self.paths.as_ref().map(|p| &p.state)?;
        let own = self.guard.aside.own.get_or_insert_with(|| {
            let _names = Held::lock(&file_of(state), Duration::from_millis(200));
            Own::new(state)
        });
        Some(own.file.clone())
    }

    /// The files whose texts this window has in its documents, or keeps for
    /// one that is being opened.
    pub(crate) fn unsaved_files(&self) -> Vec<PathBuf> {
        let aside = &self.guard.aside;
        let taken = aside.taken.iter().filter(|t| !t.damaged);
        let own = aside.own.iter().map(|own| &own.file);
        own.chain(taken.map(|t| &t.file)).cloned().collect()
    }

    /// The texts taken from other files are in that of this window: those
    /// files go. The person is told of what was not understood.
    fn taken_kept(&mut self) {
        let t = self.strings();
        for file in std::mem::take(&mut self.guard.aside.taken) {
            if let Some(place) = file.done() {
                self.notice(Notice::with(t.sf_unsaved_lost, place));
            }
        }
    }

    /// On closing, before anything else starts: what is being kept aside is
    /// on the disk, and the next window can take it.
    pub(crate) fn release_unsaved(&mut self) {
        let start = Instant::now();
        while let Some(task) = self.guard.keeping.as_mut()
            && task.poll().is_none()
            && start.elapsed() < Duration::from_secs(10)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.guard.keeping = None;
        self.guard.aside = Aside::default();
    }

    /// Keeps aside the documents with unsaved changes, before quitting.
    /// False when it is turned off or could not be done: then the user is
    /// asked, as before.
    pub(crate) fn keep_unsaved(&mut self) -> bool {
        self.config.settings.files.hot_exit && self.keep_now()
    }

    /// The documents to keep aside: those with changes. When it is turned
    /// off, only those that came back: they were kept, and still are until
    /// they are saved or thrown away.
    fn to_keep(&self) -> impl Iterator<Item = &Document> {
        let all = self.config.settings.files.hot_exit;
        let back = &self.guard.aside.back;
        let docs = self.docs.iter().filter(|d| d.is_dirty());
        docs.filter(move |d| all || back.contains(&d.id))
    }

    /// Writes the documents with changes, and the texts that wait, in the
    /// file of this window. False when it could not be done.
    fn keep_now(&mut self) -> bool {
        let Some(file) = self.own_file() else {
            return false;
        };
        let mut backups: Vec<Backup> = self
            .to_keep()
            .map(|d| {
                let (line, column) = d.buffer.caret_position();
                Backup {
                    path: d.path.clone(),
                    name: d.untitled.clone(),
                    text: d.buffer.text(),
                    line,
                    column,
                    disk: self.guard.disk.known(d.id),
                    ending: Some(d.line_ending),
                }
            })
            .collect();
        backups.extend(self.guard.unsaved.values().cloned());
        match write_newest(&file, next_writing(), &backups) {
            Ok(()) => {
                self.guard.kept = signature(self.to_keep(), &self.guard.unsaved);
                self.taken_kept();
                true
            }
            Err(e) => {
                tracing::warn!("could not keep the unsaved documents: {e}");
                false
            }
        }
    }

    /// While you work: a moment after a change, the documents with changes
    /// are kept aside in the background, and the file goes once they are
    /// all saved.
    pub(crate) fn keep_unsaved_tick(&mut self, ctx: &egui::Context) {
        // The last keeping aside, once it has ended: what went wrong goes
        // to the log, as before.
        if let Some(ended) = self.guard.keeping.as_mut().and_then(Task::poll) {
            self.guard.keeping = None;
            let failed = match ended {
                Ended::Done(Ok(())) => {
                    self.taken_kept();
                    None
                }
                Ended::Done(Err(e)) => Some(e.to_string()),
                Ended::Lost => Some("the writing stopped unexpectedly".to_owned()),
            };
            if let Some(e) = failed {
                tracing::warn!("could not keep the unsaved documents aside: {e}");
                // Tried again in a moment, even with nothing changed: a disk
                // that was full may have room.
                self.guard.kept = !signature(self.to_keep(), &self.guard.unsaved);
                self.guard.keep_since = Some(ctx.input(|i| i.time) + RETRY_AFTER);
            }
        }
        // Closing: what is kept is kept, and may be another window's.
        if self.app.closing || self.paths.is_none() {
            return;
        }
        // One that came back and was saved, or closed, must not come back
        // again over what was written since: its text goes at once.
        let back = &self.guard.aside.back;
        let left = self.docs.iter().filter(|d| back.contains(&d.id));
        let left = left.filter(|d| d.is_dirty()).count();
        let gone = left < std::mem::replace(&mut self.guard.aside.left, left);
        let now = signature(self.to_keep(), &self.guard.unsaved);
        if now == self.guard.kept {
            self.guard.keep_since = None;
            return;
        }
        let time = ctx.input(|i| i.time);
        if gone {
            self.guard.keep_since = Some(time - KEEP_AFTER);
        }
        let since = *self.guard.keep_since.get_or_insert(time);
        if time - since < KEEP_AFTER {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                KEEP_AFTER - (time - since),
            ));
            return;
        }
        // One keeping aside at a time: the next starts when this one ends,
        // which wakes the window.
        if self.guard.keeping.is_some() {
            return;
        }
        let Some(file) = self.own_file() else {
            return;
        };
        self.guard.kept = now;
        self.guard.keep_since = None;
        let number = next_writing();
        let waiting: Vec<Backup> = self.guard.unsaved.values().cloned().collect();
        // The texts are copied in the background: a rope is shared, not copied.
        let pending: Vec<_> = self
            .to_keep()
            .map(|d| {
                let (line, column) = d.buffer.caret_position();
                (
                    d.path.clone(),
                    d.untitled.clone(),
                    d.buffer.rope().clone(),
                    line,
                    column,
                    self.guard.disk.known(d.id),
                    d.line_ending,
                )
            })
            .collect();
        self.guard.keeping = Some(Task::spawn("vyron-hot-exit", &self.repaint, move |_| {
            let backups: Vec<Backup> = pending
                .into_iter()
                .map(|(path, name, rope, line, column, disk, ending)| Backup {
                    path,
                    name,
                    text: rope.text(),
                    line,
                    column,
                    disk,
                    ending: Some(ending),
                })
                .chain(waiting)
                .collect();
            write_newest(&file, number, &backups)
        }));
    }

    /// Quitting with nothing to keep, or without keeping it: what was kept
    /// aside while working goes. Not the texts still waiting for their file:
    /// the person never saw them, and did not choose to lose them.
    pub(crate) fn forget_unsaved(&mut self) {
        let Some(file) = self.guard.aside.own.as_ref().map(|own| own.file.clone()) else {
            return;
        };
        let waiting: Vec<Backup> = self.guard.unsaved.values().cloned().collect();
        match write_newest(&file, next_writing(), &waiting) {
            Ok(()) => self.taken_kept(),
            Err(e) => tracing::warn!("could not remove the documents kept aside: {e}"),
        }
    }

    /// At launch: the documents kept aside come back, unsaved. Those of a
    /// file take its text once it is read.
    pub(crate) fn restore_unsaved(&mut self) -> usize {
        let Some(state) = self.paths.as_ref().map(|p| p.state.clone()) else {
            return 0;
        };
        if files(&state).is_empty() {
            return 0;
        }
        // Two windows that open together do not both take the same.
        let names = Held::lock(&file_of(&state), Duration::from_secs(2));
        let alone = !names
            .as_ref()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock);
        let (backups, taken, newer) = take(&state, alone);
        for file in newer {
            self.tell_newer(&file);
        }
        if taken.is_empty() {
            return 0;
        }
        let count = backups.len();
        for b in backups {
            self.bring_back(b);
        }
        self.guard.aside.taken = taken;
        if self.guard.aside.own.is_none() {
            self.guard.aside.own = Some(Own::new(&state));
        }
        // At once, whatever the settings say: they were kept, and still are.
        if !self.keep_now() {
            let t = self.strings();
            let damaged = self.guard.aside.taken.iter().filter(|f| f.damaged);
            let places: Vec<PathBuf> = damaged.map(|f| f.file.clone()).collect();
            for place in places {
                self.notice(Notice::with(t.sf_unsaved_lost, place));
            }
        }
        drop(names);
        if count > 0 {
            let t = self.strings();
            self.say(Level::Info, fill(t.hot_exit_restored, &[&count]));
        }
        count
    }

    /// A document kept aside comes back; that of a file, once it is read.
    fn bring_back(&mut self, mut b: Backup) {
        let Some(path) = b.path.clone().filter(|p| p.is_file()) else {
            return self.bring_alone(b);
        };
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        b.path = Some(path.clone());
        if self.guard.unsaved.contains_key(&path) {
            return self.bring_alone(b);
        }
        if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
            if self.docs[i].is_dirty() {
                return self.bring_alone(b);
            }
            return self.put_back(i, &b);
        }
        self.guard.unsaved.insert(path.clone(), b);
        if !self.files.opening.contains(&path) {
            self.open_path(path.clone());
        }
        // Shown otherwise, as a picture: its text is never read.
        if !self.files.opening.contains(&path)
            && let Some(b) = self.guard.unsaved.remove(&path)
        {
            self.bring_alone(b);
        }
    }

    /// A document kept aside whose file is gone, or cannot be read as text:
    /// it comes back without it, ready to be saved again.
    pub(crate) fn bring_alone(&mut self, mut b: Backup) {
        if let Some(path) = &b.path {
            let waits = self
                .guard
                .unsaved
                .get(path)
                .map(|there| there.text == b.text);
            let open = self.docs.iter().find(|d| d.is_file(path));
            match waits.or(open.map(|d| d.buffer.text() == b.text)) {
                Some(true) => return,
                // Two windows had changed the same file: one text has the
                // file, the other becomes a new document with its name.
                Some(false) => {
                    b.name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    b.path = None;
                }
                None => {}
            }
        }
        self.files.untitled += 1;
        let id = self.new_id();
        let name = if b.name.is_empty() {
            format!("{}-{}", self.strings().untitled, self.files.untitled)
        } else {
            b.name.clone()
        };
        let mut doc = Document::untitled(id, name);
        doc.buffer.indent = self.indent();
        if let Some(path) = b.path.clone() {
            doc.set_path(path);
        }
        if let Some(ending) = b.ending {
            doc.line_ending = ending;
        }
        self.docs.push(doc);
        self.put_back(self.docs.len() - 1, &b);
        self.come_forward(self.docs.len() - 1);
    }

    /// At launch: when the last session stopped on a panic, its report is
    /// opened and marked read, with a message (and the count of documents
    /// that came back, if any).
    pub(crate) fn report_crash(&mut self, restored: usize) {
        let Some(logs) = self.paths.as_ref().map(|p| p.logs.clone()) else {
            return;
        };
        let Some(report) = vyron_core::crash::pending(&logs) else {
            return;
        };
        let report = vyron_core::crash::mark_read(&report);
        self.open_path(report);
        let t = self.strings();
        let mut text = t.crash_reported.to_string();
        if restored > 0 {
            text.push(' ');
            text.push_str(&fill(t.hot_exit_restored, &[&restored]));
        }
        self.say(Level::Warn, text);
    }

    /// A file just read: the text kept aside for it, if any, goes back.
    pub(crate) fn unsaved_read(&mut self, path: &Path) {
        if let Some(i) = self.docs.iter().position(|d| d.is_file(path))
            && let Some(b) = self.guard.unsaved.remove(path)
        {
            self.put_back(i, &b);
        }
    }

    /// Puts the text kept aside in a document, as a change not saved: it is
    /// one of those that came back. If its file is not the one that text was
    /// typed on, it changed on both sides: nothing saves it but the person.
    fn put_back(&mut self, index: usize, b: &Backup) {
        let doc = &mut self.docs[index];
        if doc.buffer.text() == b.text && doc.path.is_some() {
            return;
        }
        doc.buffer.set_text(&b.text);
        doc.preview = false;
        let at = doc.buffer.position_at(b.line, b.column);
        doc.buffer.set_caret(at, false);
        doc.view.scroll_to_caret = true;
        self.guard.aside.back.insert(doc.id);
        let Some(path) = &doc.path else {
            return;
        };
        let now = Stamp::of(path);
        if b.disk.is_some() && b.disk == now {
            return;
        }
        let (id, name) = (doc.id, doc.title());
        self.guard.disk.both.insert(id);
        // Nor was it typed on the text just read.
        self.guard.disk.read.remove(&id);
        if b.disk.is_some() && now.is_some() {
            let t = self.strings();
            self.say(Level::Warn, fill(t.disk_changed_dirty, &[&name]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(state: &Path, backups: &[Backup]) -> std::io::Result<()> {
        super::write(&file_of(state), backups)
    }

    fn take(state: &Path) -> Vec<Backup> {
        let (backups, taken, _) = super::take(state, true);
        for file in taken {
            assert_eq!(file.done(), None);
        }
        backups
    }

    /// The documents of `tests/kept/1/unsaved.json`.
    fn kept() -> Vec<Backup> {
        vec![
            Backup {
                path: Some(PathBuf::from("/home/nora/shop/src/café.rs")),
                name: String::new(),
                text: "// été\r\nfn a() {}\r\n".into(),
                line: 1,
                column: 3,
                disk: None,
                ending: None,
            },
            Backup {
                path: None,
                name: "Sans titre-2".into(),
                text: "notes \"à garder\"".into(),
                line: 0,
                column: 5,
                disk: None,
                ending: None,
            },
        ]
    }

    #[test]
    fn the_texts_of_a_newer_vyron_stay_in_their_place() {
        let dir = std::env::temp_dir().join(format!("vyron-hot-exit-newer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = dir.join("state.toml");
        let newer = dir.join("unsaved-9-0.json");
        let text = r#"{"version": 2, "texts": ["a poem"]}"#;
        std::fs::write(&newer, text).unwrap();
        super::write(&dir.join("unsaved-1-0.json"), &kept()).unwrap();
        for launch in 0..2 {
            let (backups, taken, left) = super::take(&state, true);
            // Those of this VYRON come back all the same.
            assert_eq!(backups.len(), if launch == 0 { 2 } else { 0 });
            for file in taken {
                assert_eq!(file.done(), None);
            }
            assert_eq!(left, std::slice::from_ref(&newer));
            assert_eq!(std::fs::read_to_string(&newer).unwrap(), text);
            assert!(!newer.with_extension("lock").exists());
        }
        // Nobody knows what it holds: a folder that goes may be in it.
        assert_eq!(left_under(&state, &dir, &[]), Left::Unread);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_text_left_in_a_folder_is_found_without_being_taken() {
        let dir = std::env::temp_dir().join(format!("vyron-hot-exit-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = std::fs::canonicalize(&folder).unwrap();
        let state = dir.join("state.toml");
        assert_eq!(left_under(&state, &folder, &[]), Left::Nothing);
        assert!(!dir.join("unsaved.lock").exists(), "nothing was looked for");
        let backup = |name: &str, text: &str| Backup {
            path: Some(folder.join(name)),
            name: String::new(),
            text: text.into(),
            line: 0,
            column: 0,
            disk: None,
            ending: None,
        };
        // Of an older VYRON, and of a window that was closed.
        let closed = dir.join("unsaved-1-0.json");
        std::fs::write(folder.join("a.rs"), "one\r\ntwo\r\n").unwrap();
        for file in [file_of(&state), closed.clone()] {
            let see = |backups: &[Backup]| {
                super::write(&file, backups).unwrap();
                let bytes = std::fs::read(&file).unwrap();
                let left = left_under(&state, &folder, &[]);
                assert_eq!(std::fs::read(&file).unwrap(), bytes, "it is still there");
                left
            };
            // What the disk has is no loss, nor what is elsewhere.
            let mut near = backup("a.rs", "x");
            near.path = Some(dir.join("project-two/a.rs"));
            let mut alone = backup("a.rs", "x");
            alone.path = None;
            let same = [backup("a.rs", "one\ntwo\n"), near, alone];
            assert_eq!(see(&same), Left::Nothing);
            let texts = [backup("sub/new.rs", ""), backup("a.rs", "one\n")];
            let paths = vec![folder.join("a.rs"), folder.join("sub/new.rs")];
            assert_eq!(see(&texts), Left::Texts(paths));
            assert_eq!(
                left_under(&state, &folder, std::slice::from_ref(&file)),
                Left::Nothing
            );
            if file == closed {
                let open = Held::lock(&file, Duration::ZERO).unwrap();
                assert_eq!(see(&texts), Left::ElsewhereOpen);
                assert_eq!(see(&same), Left::Nothing);
                drop(open);
            }
            for broken in ["[{\"path\":\"/p/a.rs\"}]", "[{\"text\":\"cut", ""] {
                std::fs::write(&file, broken).unwrap();
                assert_eq!(left_under(&state, &folder, &[]), Left::Unread);
            }
            std::fs::remove_file(&file).unwrap();
        }
        // Another window is taking them.
        super::write(&closed, &[]).unwrap();
        std::fs::write(&closed, "[]").unwrap();
        let names = Held::lock(&file_of(&state), Duration::ZERO).unwrap();
        assert_eq!(left_under(&state, &folder, &[]), Left::ElsewhereOpen);
        drop(names);
        assert_eq!(left_under(&state, &folder, &[]), Left::Nothing);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Written by VYRON 0.1.0: what someone did not save must still come back
    /// after an update.
    #[test]
    fn the_documents_an_older_vyron_kept_come_back() {
        let dir = std::env::temp_dir().join(format!("vyron-hot-exit-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = include_bytes!("../tests/kept/1/unsaved.json");
        std::fs::write(dir.join("unsaved.json"), old).unwrap();
        assert_eq!(take(&dir.join("state.toml")), kept());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The text of the disk was read just before, and is not the one it was
    /// typed on: told of again, the file is still one that both changed.
    #[test]
    fn a_text_typed_on_another_version_is_only_saved_by_the_person() {
        use vyron_filesystem::{By, Changes, What};
        let dir = std::env::temp_dir().join(format!("vyron-typed-on-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.canonicalize().unwrap().join("a.txt");
        std::fs::write(&file, "theirs\n").unwrap();
        let mut wb = Workbench::new(crate::Options::default());
        wb.open_path(file.clone());
        wb.wait_until_idle();
        let mut kept = kept().remove(0);
        kept.path = Some(file.clone());
        wb.put_back(0, &kept);
        let id = wb.docs[0].id;
        assert!(wb.guard.disk.both.contains(&id));
        wb.files_changed(Changes::one(By::Agent, file, What::Written));
        assert!(wb.guard.disk.both.contains(&id));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file is gone, so nothing else says how its lines ended: they took
    /// the usual ending of the system, and a file in LF was saved in CRLF.
    #[test]
    fn a_text_whose_file_is_gone_keeps_how_its_lines_end() {
        for ending in [LineEnding::Lf, LineEnding::Crlf] {
            let mut wb = Workbench::new(crate::Options::default());
            let mut kept = kept().remove(0);
            kept.path = Some(std::env::temp_dir().join("vyron-no-such-file.rs"));
            kept.ending = Some(ending);
            let mut json = Vec::new();
            kept.write_json(&mut json).unwrap();
            let read = Backup::from_json(&serde_json::from_slice(&json).unwrap()).unwrap();
            wb.bring_back(read);
            assert_eq!(wb.docs[0].line_ending, ending);
        }
    }

    #[test]
    fn kept_aside_then_read_once() {
        let dir = std::env::temp_dir().join(format!("vyron-hot-exit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = dir.join("state.toml");
        let backups = vec![
            Backup {
                path: Some(PathBuf::from("/p/a.rs")),
                name: String::new(),
                text: "fn a() {}\n".into(),
                line: 0,
                column: 3,
                disk: Some(Stamp::of(&std::env::current_exe().unwrap()).unwrap()),
                ending: Some(LineEnding::Crlf),
            },
            Backup {
                path: None,
                name: "Untitled-2".into(),
                text: "notes".into(),
                line: 0,
                column: 5,
                disk: None,
                ending: None,
            },
        ];
        write(&state, &backups).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(file_of(&state)).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        assert!(!dir.join("unsaved.json.part").exists());
        assert_eq!(take(&state), backups);
        assert!(take(&state).is_empty(), "read once");
        // Nothing to keep: nothing left.
        write(&state, &backups).unwrap();
        write(&state, &[]).unwrap();
        assert!(take(&state).is_empty());
        write(&state, &[]).unwrap();
    }

    #[test]
    fn a_keeping_aside_that_stops_unexpectedly_does_not_stop_the_next() {
        let dir = std::env::temp_dir().join(format!("vyron-hot-exit-lost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = vyron_settings::Paths::under(&dir, &dir);
        let state = paths.state.clone();
        let mut wb = Workbench::new(crate::Options {
            paths: Some(paths),
            ..crate::Options::default()
        });
        wb.run(vyron_core::CommandId::NewFile);
        let doc = wb.docs.last_mut().expect("a new document");
        doc.buffer.insert("notes");
        assert!(doc.is_dirty());
        wb.guard.keeping = Some(Task::spawn(
            "vyron-test-lost-keeping",
            &Default::default(),
            |_| -> std::io::Result<()> { panic!("a bug while keeping aside") },
        ));
        let ctx = egui::Context::default();
        let start = std::time::Instant::now();
        let mut time = 0.0;
        let written = |wb: &Workbench| {
            let own = wb.guard.aside.own.as_ref();
            own.is_some_and(|own| own.file.exists())
        };
        while !written(&wb) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "never kept aside"
            );
            time += 0.5;
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_pass(input, |ctx| wb.keep_unsaved_tick(ctx));
            out.textures_delta.clear();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(take(&state).is_empty(), "the window is still open");
        drop(wb);
        let kept = take(&state);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].text, "notes");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
