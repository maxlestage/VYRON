//! A language server that runs in the container of its project: the files it
//! names are under other names here.
//!
//! What goes to it and what comes back is said again with the names of the
//! other side. A text of a document is never touched: its columns count.

use crate::Value;
use crate::proto;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use vyron_core::process::Room;

/// The most files brought here for one answer: a definition has one, and all
/// the uses of a name can be in hundreds.
const MOST_BROUGHT: usize = 8;

/// The place of a project where its servers run.
#[derive(Debug)]
pub struct Place {
    room: Arc<dyn Room>,
    /// Where the files of there that are not in the project are kept, to be
    /// read here: the source of a library, under its name of there.
    shelf: PathBuf,
    /// What is on the shelf, or could not come.
    brought: Mutex<HashSet<String>>,
    /// Whether the shelf was taken away: nothing comes any more.
    gone: AtomicBool,
}

/// What a text is, by its name in a message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Text {
    /// Of a document, or what the server alone understands: left alone.
    Whole,
    /// For a person, where a name can be anywhere.
    Said,
    /// Anything else: a name, when it is one from its first letter.
    Name,
}

impl Text {
    fn of(key: &str) -> Text {
        match key {
            "text" | "newText" | "insertText" | "data" => Text::Whole,
            "message" | "value" | "contents" | "documentation" | "detail" | "title" => Text::Said,
            _ => Text::Name,
        }
    }
}

impl Place {
    /// The servers of the projects of this room; `shelf` is a folder that is
    /// not there yet, taken away with the place.
    pub fn new(room: Arc<dyn Room>, shelf: PathBuf) -> Place {
        Place {
            room,
            shelf,
            brought: Mutex::default(),
            gone: AtomicBool::new(false),
        }
    }

    /// Where they run.
    pub fn room(&self) -> &Arc<dyn Room> {
        &self.room
    }

    /// Takes the shelf away, whoever still has this place: the thread that
    /// reads a server can outlive the window.
    pub fn clear(&self) {
        self.gone.store(true, Ordering::Release);
        let _ = std::fs::remove_dir_all(&self.shelf);
    }

    /// Whether a file of here is one of there, brought to be read.
    pub fn is_brought(&self, path: &Path) -> bool {
        path.starts_with(&self.shelf)
    }

    /// A message for the server.
    pub(crate) fn to_there(&self, mut message: Value) -> Value {
        if message["method"] == "initialize" {
            // It would stop at once, with no such program there.
            message["params"]["processId"] = Value::Null;
        }
        each(&mut message, Text::Name, &|text, kind| match kind {
            Text::Whole => None,
            _ if text.starts_with("file://") => {
                Some(uri_there(&self.name_there(&proto::path(text)?)?))
            }
            _ if Path::new(text).is_absolute() => self.name_there(Path::new(text)),
            _ => None,
        });
        message
    }

    /// A message of the server. The files of there it leads to are brought:
    /// this waits for them.
    pub(crate) fn to_here(&self, mut message: Value) -> Value {
        let away = Mutex::new(Vec::new());
        each(&mut message, Text::Name, &|text, kind| {
            if kind == Text::Whole {
                return None;
            }
            if kind == Text::Said {
                let said = self.room.text_here(text.as_bytes());
                return String::from_utf8(said).ok().filter(|said| said != text);
            }
            if !text.starts_with("file://") {
                let here = self.room.here(text)?;
                return Some(here.to_string_lossy().into_owned());
            }
            // Not a path of here: Windows would read it in its own way.
            let there = name_of(text)?;
            let here = match self.room.here(&there) {
                Some(here) => here,
                None => {
                    let on_shelf = self.on_shelf(&there)?;
                    let mut away = away.lock().unwrap_or_else(PoisonError::into_inner);
                    away.push(there);
                    on_shelf
                }
            };
            Some(proto::uri(&here))
        });
        // What is wrong in a file nobody opened, or a search in all there is,
        // is not a reason to bring it.
        if message.get("method").is_none() {
            let away = away.into_inner().unwrap_or_else(PoisonError::into_inner);
            self.fetch(away);
        }
        message
    }

    /// The name there of a file of here.
    fn name_there(&self, path: &Path) -> Option<String> {
        let Ok(on_shelf) = path.strip_prefix(&self.shelf) else {
            return self.room.there(path);
        };
        let names = on_shelf.iter().map(|name| name.to_str());
        Some(
            names
                .collect::<Option<Vec<_>>>()?
                .iter()
                .fold(String::new(), |mut there, name| {
                    there.push('/');
                    there.push_str(name);
                    there
                }),
        )
    }

    /// Where a file of there is kept here.
    fn on_shelf(&self, there: &str) -> Option<PathBuf> {
        let mut path = self.shelf.clone();
        for name in there.strip_prefix('/')?.split('/') {
            // A name of there can be a way out here.
            if matches!(name, "" | "." | "..") || name.contains(['\\', ':']) {
                return None;
            }
            path.push(name);
        }
        Some(path)
    }

    fn fetch(&self, away: Vec<String>) {
        let mut brought = self.brought.lock().unwrap_or_else(PoisonError::into_inner);
        let mut new = 0;
        for there in away {
            if new == MOST_BROUGHT || self.gone.load(Ordering::Acquire) {
                return;
            }
            let Some(here) = self.on_shelf(&there) else {
                continue;
            };
            if !brought.insert(there.clone()) {
                continue;
            }
            new += 1;
            let folder = here.parent().map(std::fs::create_dir_all);
            // What does not come is a file that is not there, once opened.
            if matches!(folder, Some(Ok(()))) && self.room.copy(&there, &here).is_ok() {
                only_read(&here);
            }
        }
        // It went away while something was coming.
        if self.gone.load(Ordering::Acquire) {
            self.clear();
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.clear();
    }
}

/// A change to it would go nowhere.
fn only_read(path: &Path) {
    if let Ok(about) = std::fs::metadata(path) {
        let mut rights = about.permissions();
        rights.set_readonly(true);
        let _ = std::fs::set_permissions(path, rights);
    }
}

/// Gives each text of a message its new words, those that have some; the
/// names of an object that are addresses too.
fn each(value: &mut Value, kind: Text, change: &dyn Fn(&str, Text) -> Option<String>) {
    match value {
        Value::String(text) => {
            if let Some(new) = change(text, kind) {
                *text = new;
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|one| each(one, kind, change)),
        Value::Object(object) => {
            for (key, one) in object.iter_mut() {
                match Text::of(key) {
                    Text::Whole => {}
                    // Inside what is said, all is.
                    Text::Name if kind == Text::Said => each(one, kind, change),
                    kind => each(one, kind, change),
                }
            }
            let named = object.keys().filter(|key| key.starts_with("file://"));
            for key in named.cloned().collect::<Vec<_>>() {
                if let Some(new) = change(&key, Text::Name)
                    && let Some(one) = object.remove(&key)
                {
                    object.insert(new, one);
                }
            }
        }
        _ => {}
    }
}

/// The name of a file of there, from its address.
fn name_of(uri: &str) -> Option<String> {
    let path = proto::decoded(uri)?;
    path.starts_with('/').then_some(path)
}

/// The address of a file of there.
fn uri_there(name: &str) -> String {
    format!("file://{}", proto::encoded(name))
}
