//! What each extension did with the permissions it was given.
//!
//! VYRON writes it, not the extension: a file read, a message shown, a request
//! sent is counted where VYRON does it. Beside the folder of the extensions,
//! `extensions-used/` has a folder for each, whose file has a number, a date and the last
//! thing concerned for each permission; never what was read, written or sent.
//! It goes with the extension.

use crate::kept::{self, Found, Held};
use crate::manifest::Permission;
use crate::panel::clean;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The most letters kept of what a permission was last used on.
const MOST_LAST: usize = 200;

/// How often what a runner did is written, while it goes on: a step of a
/// workflow runs a command on thousands of files.
const OFTEN: Duration = Duration::from_secs(2);

/// What was done with a permission.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Use {
    /// How many times it was used.
    pub times: u64,
    /// The last time, in seconds since 1970; 0 for never.
    pub at: u64,
    /// What it was last used on: a file, an address. Empty when there is
    /// nothing to name.
    pub last: String,
    /// How many times something was asked for and refused.
    pub refused: u64,
}

/// What an extension did with each permission.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Uses {
    /// Since when it is counted, in seconds since 1970; 0 when nothing was.
    pub since: u64,
    /// By the word of each permission in a manifest.
    permissions: BTreeMap<String, Use>,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    rest: toml::Table,
}

impl Uses {
    /// What was done with a permission, if anything was.
    pub fn of(&self, permission: Permission) -> Option<&Use> {
        self.permissions.get(permission.key())
    }

    /// How many times something was asked for and refused, all together.
    pub fn refused(&self) -> u64 {
        self.permissions.values().map(|u| u.refused).sum()
    }

    fn is_empty(&self) -> bool {
        self.permissions.is_empty()
    }

    fn entry(&mut self, permission: Permission) -> &mut Use {
        let key = permission.key().to_owned();
        self.permissions.entry(key).or_default()
    }

    /// A permission was used, on this.
    pub(crate) fn did(&mut self, permission: Permission, on: &str) {
        let now = now();
        let used = self.entry(permission);
        used.times += 1;
        used.at = now;
        used.last = clean(on, false).chars().take(MOST_LAST).collect();
    }

    /// Something was asked for that is not allowed.
    pub(crate) fn refuse(&mut self, permission: Permission) {
        self.entry(permission).refused += 1;
    }

    /// Adds what was done later.
    fn add(&mut self, later: Uses) {
        for (key, new) in later.permissions {
            let used = self.permissions.entry(key).or_default();
            used.times = used.times.saturating_add(new.times);
            used.refused = used.refused.saturating_add(new.refused);
            if new.times > 0 {
                (used.at, used.last) = (new.at, new.last);
            }
        }
    }
}

/// This moment, in seconds since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// The file of an extension, beside the folder of them all.
fn file(extensions: &Path, id: &str) -> PathBuf {
    let mut name = extensions.file_name().unwrap_or_default().to_owned();
    name.push("-used");
    extensions.with_file_name(name).join(id).join("used.toml")
}

fn parse(bytes: &[u8]) -> Option<Uses> {
    toml::from_slice(bytes).ok()
}

/// What an extension did so far.
pub(crate) fn read(extensions: &Path, id: &str) -> Uses {
    match kept::read(&file(extensions, id), parse) {
        Found::Good(uses) | Found::Previous(uses) => uses,
        _ => Uses::default(),
    }
}

/// Forgets what an extension did.
pub(crate) fn erase(extensions: &Path, id: &str) -> std::io::Result<()> {
    let file = file(extensions, id);
    match std::fs::remove_dir_all(file.parent().unwrap_or(&file)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// What a runner does, until it is written.
#[derive(Debug)]
pub(crate) struct Ledger {
    file: PathBuf,
    /// The folder of the extension, as long as it is installed.
    owner: PathBuf,
    /// What is not written yet, and when something last was.
    waiting: Mutex<(Uses, Option<Instant>)>,
}

impl Ledger {
    /// That of an extension installed in `owner`, itself in the folder of all
    /// the extensions.
    pub(crate) fn of(extensions: &Path, owner: &Path, id: &str) -> Ledger {
        Ledger {
            file: file(extensions, id),
            owner: owner.to_path_buf(),
            waiting: Mutex::default(),
        }
    }

    /// Adds what a command did, and writes it now and then.
    pub(crate) fn add(&self, uses: Uses) {
        if uses.is_empty() {
            return;
        }
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        waiting.0.add(uses);
        if waiting.1.is_none_or(|last| last.elapsed() >= OFTEN) {
            self.write(std::mem::take(&mut waiting.0));
            waiting.1 = Some(Instant::now());
        }
    }

    /// Adds to the file as it is now: another window has it too. A computer
    /// that cannot write it loses a count, and the command goes on.
    fn write(&self, uses: Uses) {
        // Removed while it ran, it leaves nothing behind.
        if uses.is_empty() || !self.owner.is_dir() {
            return;
        }
        let folder = self.file.parent().unwrap_or(Path::new("."));
        if crate::storage::create(folder).is_err() {
            return;
        }
        let _held = Held::lock(&self.file);
        let mut all = match kept::read(&self.file, parse) {
            Found::Good(all) | Found::Previous(all) => all,
            Found::Missing | Found::Damaged => Uses::default(),
            Found::Newer | Found::Unreadable(_) => return,
        };
        if all.since == 0 {
            all.since = now();
        }
        all.add(uses);
        if let Ok(text) = toml::to_string(&all) {
            let _ = kept::write(&self.file, text.as_bytes());
        }
    }
}

impl Drop for Ledger {
    fn drop(&mut self) {
        let waiting = self.waiting.get_mut().unwrap_or_else(|e| e.into_inner());
        let uses = std::mem::take(&mut waiting.0);
        self.write(uses);
    }
}
