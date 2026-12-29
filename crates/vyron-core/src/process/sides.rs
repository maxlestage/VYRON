//! The two sides of a project that runs in another place: the names of its
//! files here and there, and those of its libraries, brought to be read.

use super::{Entered, Room, plain};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// The most files brought here for one answer: a definition has one, and all
/// the uses of a name can be in hundreds.
const MOST_BROUGHT: usize = 8;

/// This computer, and where the servers and the debugger of a project run.
#[derive(Debug)]
pub struct Sides {
    room: Arc<dyn Room>,
    /// Where the files of there that are not in the project are kept, to be
    /// read here: the source of a library, under its name of there.
    shelf: PathBuf,
    /// What is on the shelf, or could not come.
    brought: Mutex<HashSet<String>>,
    /// Whether the shelf was taken away: nothing comes any more.
    gone: AtomicBool,
}

impl Sides {
    /// What runs in this room; `shelf` is a folder that is not there yet,
    /// taken away with this.
    pub fn new(room: Arc<dyn Room>, shelf: PathBuf) -> Sides {
        Sides {
            room,
            shelf,
            brought: Mutex::default(),
            gone: AtomicBool::new(false),
        }
    }

    /// Where it runs.
    pub fn room(&self) -> &Arc<dyn Room> {
        &self.room
    }

    /// What starts a command there, in this folder of here, known there by
    /// this mark. An error says why it cannot.
    pub fn command(
        &self,
        line: &str,
        folder: &Path,
        env: &[(OsString, Option<OsString>)],
        mark: &str,
    ) -> std::io::Result<Command> {
        let entered = self.room.enter(line, folder, env, mark);
        let Entered { words, env } = entered.map_err(std::io::Error::other)?;
        let mut words = words.into_iter();
        let mut command = Command::new(words.next().unwrap_or_default());
        command.args(words).current_dir(plain(folder));
        for (name, value) in env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        super::no_window(&mut command);
        Ok(command)
    }

    /// Takes the shelf away, whoever still holds it: the thread that reads a
    /// server can outlive the window.
    pub fn clear(&self) {
        self.gone.store(true, Ordering::Release);
        let _ = std::fs::remove_dir_all(&self.shelf);
    }

    /// Whether a file of here is one of there, brought to be read.
    pub fn is_brought(&self, path: &Path) -> bool {
        path.starts_with(&self.shelf)
    }

    /// The name there of a file of here; none for one that is not there.
    pub fn there(&self, path: &Path) -> Option<String> {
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

    /// Where a file named there is here, or will be once brought.
    pub fn here(&self, named: &str) -> Option<Here> {
        if let Some(here) = self.room.here(named) {
            return Some(Here::InProject(here));
        }
        self.on_shelf(named).map(Here::OnShelf)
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

    /// Brings these files of there, each once: waits for them.
    pub fn fetch(&self, away: Vec<String>) {
        let mut brought = self.brought.lock().unwrap_or_else(PoisonError::into_inner);
        let mut new = 0;
        for there in away {
            if new == MOST_BROUGHT || self.gone.load(Ordering::Acquire) {
                break;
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

/// Each has a shelf of its own.
impl PartialEq for Sides {
    fn eq(&self, other: &Sides) -> bool {
        self.shelf == other.shelf
    }
}

impl Eq for Sides {}

impl Drop for Sides {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Where a file named there is here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Here {
    /// It is one of the project.
    InProject(PathBuf),
    /// It is not: it can be read there once it was brought.
    OnShelf(PathBuf),
}

/// A change to it would go nowhere.
fn only_read(path: &Path) {
    if let Ok(about) = std::fs::metadata(path) {
        let mut rights = about.permissions();
        rights.set_readonly(true);
        let _ = std::fs::set_permissions(path, rights);
    }
}
