//! Quitting without losing anything: the documents with changes not saved,
//! those without a file too, are kept aside when the window closes, and
//! come back as they were, still unsaved, at the next launch. Nothing is
//! asked; nothing is written to the files themselves.
//!
//! They are also kept aside while you work, a moment after each change: if
//! VYRON stops on an error, or the computer does, they come back all the same.

use crate::disk::Stamp;
use crate::document::Document;
use crate::workbench::Workbench;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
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
        })
    }
}

/// Where the documents are kept aside, next to what VYRON remembers.
fn file_of(state: &Path) -> PathBuf {
    state.with_file_name("unsaved.json")
}

/// Writes the documents kept aside, all at once: a file half written is
/// never read.
pub(crate) fn write(state: &Path, backups: &[Backup]) -> std::io::Result<()> {
    let file = file_of(state);
    if backups.is_empty() {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = file.with_extension("json.part");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?);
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
    out.into_inner().map_err(|e| e.into_error())?;
    std::fs::rename(&part, &file)
}

/// The seconds after a change before the documents are kept aside.
pub(crate) const KEEP_AFTER: f64 = 2.0;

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
fn write_newest(state: &Path, number: u64, backups: &[Backup]) -> std::io::Result<()> {
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    let done = written.get_or_insert_with(HashMap::new);
    if done.get(state).is_some_and(|&n| n > number) {
        return Ok(());
    }
    write(state, backups)?;
    done.insert(state.to_path_buf(), number);
    Ok(())
}

/// What tells the documents with changes apart: which, and at which change.
pub(crate) fn signature(docs: &[Document]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for d in docs.iter().filter(|d| d.is_dirty()) {
        d.id.hash(&mut h);
        d.buffer.version().hash(&mut h);
    }
    h.finish()
}

/// Takes the documents kept aside: they are read once.
pub(crate) fn take(state: &Path) -> Vec<Backup> {
    let file = file_of(state);
    let Ok(json) = std::fs::read_to_string(&file) else {
        return Vec::new();
    };
    let backups = serde_json::from_str::<Vec<Value>>(&json)
        .unwrap_or_default()
        .iter()
        .filter_map(Backup::from_json)
        .collect();
    let _ = std::fs::remove_file(&file);
    backups
}

impl Workbench {
    /// Keeps aside the documents with unsaved changes, before quitting.
    /// False when it is turned off or could not be done: then the user is
    /// asked, as before.
    pub(crate) fn keep_unsaved(&mut self) -> bool {
        if !self.config.settings.files.hot_exit {
            return false;
        }
        let Some(state) = self.paths.as_ref().map(|p| p.state.clone()) else {
            return false;
        };
        let backups: Vec<Backup> = self
            .docs
            .iter()
            .filter(|d| d.is_dirty())
            .map(|d| {
                let (line, column) = d.buffer.caret_position();
                Backup {
                    path: d.path.clone(),
                    name: d.untitled.clone(),
                    text: d.buffer.text(),
                    line,
                    column,
                    disk: self.guard.disk.known(d.id),
                }
            })
            .collect();
        self.guard.kept = signature(&self.docs);
        match write_newest(&state, next_writing(), &backups) {
            Ok(()) => true,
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
            match ended {
                Ended::Done(Ok(())) => {}
                Ended::Done(Err(e)) => {
                    tracing::warn!("could not keep the unsaved documents aside: {e}")
                }
                Ended::Lost => tracing::warn!(
                    "could not keep the unsaved documents aside: the writing stopped unexpectedly"
                ),
            }
        }
        if !self.config.settings.files.hot_exit {
            return;
        }
        let Some(state) = self.paths.as_ref().map(|p| p.state.clone()) else {
            return;
        };
        let now = signature(&self.docs);
        if now == self.guard.kept {
            self.guard.keep_since = None;
            return;
        }
        let time = ctx.input(|i| i.time);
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
        self.guard.kept = now;
        self.guard.keep_since = None;
        let number = next_writing();
        // The texts are copied in the background: a rope is shared, not copied.
        let pending: Vec<_> = self
            .docs
            .iter()
            .filter(|d| d.is_dirty())
            .map(|d| {
                let (line, column) = d.buffer.caret_position();
                (
                    d.path.clone(),
                    d.untitled.clone(),
                    d.buffer.rope().clone(),
                    line,
                    column,
                    self.guard.disk.known(d.id),
                )
            })
            .collect();
        self.guard.keeping = Some(Task::spawn("vyron-hot-exit", &self.repaint, move |_| {
            let backups: Vec<Backup> = pending
                .into_iter()
                .map(|(path, name, rope, line, column, disk)| Backup {
                    path,
                    name,
                    text: rope.text(),
                    line,
                    column,
                    disk,
                })
                .collect();
            write_newest(&state, number, &backups)
        }));
    }

    /// Quitting with nothing to keep, or without keeping it: what was kept
    /// aside while working goes.
    pub(crate) fn forget_unsaved(&mut self) {
        if let Some(state) = self.paths.as_ref().map(|p| p.state.clone())
            && let Err(e) = write_newest(&state, next_writing(), &[])
        {
            tracing::warn!("could not remove the documents kept aside: {e}");
        }
    }

    /// At launch: the documents kept aside come back, unsaved. Those of a
    /// file take its text once it is read.
    pub(crate) fn restore_unsaved(&mut self) -> usize {
        let Some(state) = self.paths.as_ref().map(|p| p.state.clone()) else {
            return 0;
        };
        let backups = take(&state);
        if backups.is_empty() {
            return 0;
        }
        let count = backups.len();
        for b in backups {
            match b.path.clone() {
                Some(path) if path.is_file() => {
                    let path = std::fs::canonicalize(&path).unwrap_or(path);
                    if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
                        self.put_back(i, &b);
                    } else {
                        self.guard.unsaved.insert(path.clone(), b);
                        if !self.files.opening.contains(&path) {
                            self.open_path(path);
                        }
                    }
                }
                // A file gone since: its document comes back without it
                // on the disk, ready to be saved again.
                path => {
                    self.files.untitled += 1;
                    let id = self.new_id();
                    let name = if b.name.is_empty() {
                        format!("{}-{}", self.strings().untitled, self.files.untitled)
                    } else {
                        b.name.clone()
                    };
                    let mut doc = Document::untitled(id, name);
                    doc.buffer.indent = self.indent();
                    if let Some(path) = path {
                        doc.set_path(path);
                    }
                    self.docs.push(doc);
                    self.put_back(self.docs.len() - 1, &b);
                    self.activate(self.docs.len() - 1);
                }
            }
        }
        let t = self.strings();
        self.say(Level::Info, fill(t.hot_exit_restored, &[&count]));
        count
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
        if let Some(b) = self.guard.unsaved.remove(path)
            && let Some(i) = self.docs.iter().position(|d| d.is_file(path))
        {
            self.put_back(i, &b);
        }
    }

    /// Puts the text kept aside in a document, as a change not saved. If its
    /// file is not the one that text was typed on, it changed on both sides:
    /// nothing saves it but the person.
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
        let Some(path) = &doc.path else {
            return;
        };
        let now = Stamp::of(path);
        if b.disk.is_some() && b.disk == now {
            return;
        }
        let (id, name) = (doc.id, doc.title());
        self.guard.disk.both.insert(id);
        if b.disk.is_some() && now.is_some() {
            let t = self.strings();
            self.say(Level::Warn, fill(t.disk_changed_dirty, &[&name]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            },
            Backup {
                path: None,
                name: "Untitled-2".into(),
                text: "notes".into(),
                line: 0,
                column: 5,
                disk: None,
            },
        ];
        write(&state, &backups).unwrap();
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
        while !file_of(&state).exists() {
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
        let kept = take(&state);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].text, "notes");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
