//! Quitting without losing anything: the documents with changes not saved,
//! those without a file too, are kept aside when the window closes, and
//! come back as they were, still unsaved, at the next launch. Nothing is
//! asked; nothing is written to the files themselves.

use crate::document::Document;
use crate::workbench::Workbench;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;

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
}

impl Backup {
    fn to_json(&self) -> Value {
        json!({
            "path": self.path.as_ref().map(|p| p.to_string_lossy()),
            "name": self.name,
            "text": self.text,
            "line": self.line,
            "column": self.column,
        })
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
    let all: Vec<Value> = backups.iter().map(Backup::to_json).collect();
    let json = serde_json::to_string(&all).map_err(std::io::Error::other)?;
    let part = file.with_extension("json.part");
    std::fs::write(&part, json)?;
    std::fs::rename(&part, &file)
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
        if !self.settings.files.hot_exit {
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
                }
            })
            .collect();
        match write(&state, &backups) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("could not keep the unsaved documents: {e}");
                false
            }
        }
    }

    /// At launch: the documents kept aside come back, unsaved. Those of a
    /// file take its text once it is read.
    pub(crate) fn restore_unsaved(&mut self) {
        let Some(state) = self.paths.as_ref().map(|p| p.state.clone()) else {
            return;
        };
        let backups = take(&state);
        if backups.is_empty() {
            return;
        }
        let count = backups.len();
        for b in backups {
            match b.path.clone() {
                Some(path) if path.is_file() => {
                    let path = std::fs::canonicalize(&path).unwrap_or(path);
                    if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
                        put_back(&mut self.docs[i], &b);
                    } else {
                        self.unsaved.insert(path.clone(), b);
                        if !self.opening.contains(&path) {
                            self.open_path(path);
                        }
                    }
                }
                // A file gone since: its document comes back without it
                // on the disk, ready to be saved again.
                path => {
                    self.untitled += 1;
                    let id = self.new_id();
                    let name = if b.name.is_empty() {
                        format!("{}-{}", self.strings().untitled, self.untitled)
                    } else {
                        b.name.clone()
                    };
                    let mut doc = Document::untitled(id, name);
                    doc.buffer.indent = self.indent();
                    if let Some(path) = path {
                        doc.set_path(path);
                    }
                    put_back(&mut doc, &b);
                    self.docs.push(doc);
                    self.activate(self.docs.len() - 1);
                }
            }
        }
        let t = self.strings();
        self.say(Level::Info, fill(t.hot_exit_restored, &[&count]));
    }

    /// A file just read: the text kept aside for it, if any, goes back.
    pub(crate) fn unsaved_read(&mut self, path: &Path) {
        if let Some(b) = self.unsaved.remove(path)
            && let Some(d) = self.docs.iter_mut().find(|d| d.is_file(path))
        {
            put_back(d, &b);
        }
    }
}

/// Puts the text kept aside in a document, as a change not saved.
fn put_back(doc: &mut Document, b: &Backup) {
    if doc.buffer.text() == b.text && doc.path.is_some() {
        return;
    }
    doc.buffer.set_text(&b.text);
    doc.preview = false;
    let at = doc.buffer.position_at(b.line, b.column);
    doc.buffer.set_caret(at, false);
    doc.view.scroll_to_caret = true;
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
            },
            Backup {
                path: None,
                name: "Untitled-2".into(),
                text: "notes".into(),
                line: 0,
                column: 5,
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
}
