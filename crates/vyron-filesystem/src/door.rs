//! The one way to write in a project. A [`Door`] checks where a file goes,
//! writes it, keeps its versions in the local history, and gives what was
//! done, to be told once: nobody has to know who shows these files.
//!
//! What it does is made of [`io`], [`inside`], [`ops`] and [`history`].

use crate::away::Away;
use crate::history::{self, Origin};
use crate::inside::{self, Outside, inside};
use crate::ops::NotTrashed;
use crate::stamp::Stamp;
use crate::text::{self, Encoding, LineEnding};
use crate::{PathFilter, io, ops, private};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use vyron_core::paths::real;
use vyron_platform_core::permission::{Actor, Backup, Lock, Place, Target, Wish, refusal};
use vyron_platform_core::{By, Changes, What};

/// Where one work writes, a file or many: open it, write, close it, and tell
/// what [`Door::close`] gives.
///
/// Each thing done is noted at once, and each error comes back: a work that
/// stops half way still says what it did.
#[must_use = "a door writes, then is closed to tell what was done"]
pub struct Door {
    /// The project nothing leaves; none where the person chose the place.
    root: Option<PathBuf>,
    /// The local history, when it is on.
    history: Option<PathBuf>,
    /// The files of the project that are only online.
    away: Option<Arc<Away>>,
    /// The files the person keeps from being changed, by their place in the
    /// project.
    read_only: Option<PathFilter>,
    /// Whether each file waits for the disk.
    wait: bool,
    /// What the disk said of the last file written.
    stamp: Option<Stamp>,
    changes: Changes,
}

impl Door {
    /// In the project at `root`: nothing is written out of it, nor in its
    /// `.git`, nor in the copies of VYRON. Where the text was not saved by the
    /// person, what a file held is kept too.
    pub fn of_project(root: impl Into<PathBuf>, by: By, history: Option<PathBuf>) -> Door {
        Door {
            root: Some(real(&root.into())),
            history,
            away: None,
            read_only: None,
            wait: true,
            stamp: None,
            changes: Changes::new(by),
        }
    }

    /// Where the person chose, wherever it is. It is never for a text that
    /// comes from a model: who may open one is listed by the rule of the
    /// sources (`one_door_to_write`).
    pub fn of_person(history: Option<PathBuf>) -> Door {
        Door {
            root: None,
            history,
            away: None,
            read_only: None,
            wait: true,
            stamp: None,
            changes: Changes::new(By::Person),
        }
    }

    /// For the many files of a gesture in the code, that the person waits for:
    /// each is whole, and none waits for the disk.
    pub fn in_batch(mut self) -> Door {
        self.wait = false;
        self
    }

    /// Nothing is made in the place of these files, that are only online.
    pub fn with_away(mut self, away: Option<Arc<Away>>) -> Door {
        self.away = away;
        self
    }

    /// The person asks that these files are not changed: an agent or a tool
    /// leaves them, as those the disk protects.
    pub fn with_read_only(mut self, files: Option<PathFilter>) -> Door {
        self.read_only = files;
        self
    }

    /// Writes a text, with the encoding and the line endings of its file. One
    /// whose lines have their own ending already goes with [`LineEnding::Lf`].
    pub fn save(
        &mut self,
        path: &Path,
        text: &str,
        encoding: Encoding,
        ending: LineEnding,
    ) -> Result<()> {
        // Another letter would take its place; the person is asked before.
        if self.changes.by == By::Tool && text::unwritable(text, encoding).is_some() {
            return Err(Error::other("its encoding cannot write this text"));
        }
        let bytes = text::encode(text, encoding, ending);
        self.put(path, &bytes, None, Some(text))
    }

    /// Writes a file, and in a project makes the folders on its way; on Unix,
    /// `mode` gives it these permissions from its first moment.
    pub fn write(&mut self, path: &Path, bytes: &[u8], mode: Option<u32>) -> Result<()> {
        self.put(path, bytes, mode, None)
    }

    /// Makes a file, and the folders on its way; not where something is.
    pub fn create(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        let file = self.place(path)?;
        self.free(&file)?;
        // Empty first, by the system: two works never make the same file.
        ops::create_file(&file)?;
        if let Err(e) = self.put_bytes(&file, bytes, None) {
            let _ = inside::remove(&file);
            return Err(e);
        }
        if self.keeps(path) {
            self.keep_written(&file, bytes);
        }
        self.changes.note(file, What::Created);
        Ok(())
    }

    /// Makes a folder, and those on its way.
    pub fn folder(&mut self, path: &Path) -> Result<()> {
        let folder = self.place(path)?;
        if folder.is_dir() {
            return Ok(());
        }
        let away = self.away.as_ref();
        if away.is_some_and(|a| a.is_no_folder(&listed(a, &folder))) {
            return Err(only_online());
        }
        ops::create_folder(&folder)?;
        self.changes.note(folder, What::Created);
        Ok(())
    }

    /// Deletes a file, or a link and never what it leads to. Not one that is
    /// protected, for an agent or a tool: it could then make it again.
    pub fn remove(&mut self, path: &Path) -> Result<()> {
        let path = self.itself(path)?;
        if !path.is_symlink() {
            self.may(&path, Wish::Delete)?;
        }
        if self.keeps(&path) {
            self.keep_before(&path);
        }
        inside::remove(&path)?;
        self.changes.note(path, What::Deleted);
        Ok(())
    }

    /// Gives a file, a folder or a link another name.
    pub fn rename(&mut self, from: &Path, to: &Path) -> Result<()> {
        let (from, to) = (self.itself(from)?, self.itself(to)?);
        self.free(&to)?;
        ops::rename(&from, &to)?;
        self.changes.note(to, What::Moved { from });
        Ok(())
    }

    /// Copies a file, or a folder and all it holds, where nothing is. `done`
    /// counts the files, `stop` ends it.
    pub fn copy(
        &mut self,
        from: &Path,
        to: &Path,
        done: &AtomicUsize,
        stop: &AtomicBool,
    ) -> Result<()> {
        let to = self.itself(to)?;
        self.free(&to)?;
        let was_there = is_there(&to);
        let copied = ops::copy_all(from, &to, done, stop);
        // What was copied before a stop is removed, when the disk lets it.
        if !was_there && is_there(&to) {
            self.changes.note(to, What::Created);
        }
        copied
    }

    /// Puts a file or a folder in the trash of the system.
    pub fn trash(&mut self, path: &Path) -> std::result::Result<(), NotTrashed> {
        let path = self.itself(path).map_err(|e| NotTrashed {
            why: e.to_string(),
            copy: None,
        })?;
        let done = ops::to_trash(&path);
        if done.is_ok() || !is_there(&path) {
            self.changes.note(path, What::Deleted);
        }
        done
    }

    /// Deletes a file or a folder for good, where there is no trash. For the
    /// person only, who was asked: an agent or a tool never does it.
    pub fn delete_for_good(&mut self, path: &Path) -> Result<()> {
        let path = self.itself(path)?;
        if self.changes.by != By::Person {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        let done = ops::delete_for_good(&path);
        if done.is_ok() || !is_there(&path) {
            self.changes.note(path, What::Deleted);
        }
        done
    }

    /// Makes a link to `target`, in the place of what is there.
    pub fn link(&mut self, target: &Path, path: &Path) -> Result<()> {
        let path = self.itself(path)?;
        self.free(&path)?;
        let what = written(&path);
        if self.keeps(&path) {
            self.keep_before(&path);
        }
        make_way(&path)?;
        inside::make_link(target, &path)?;
        self.changes.note(path, what);
        Ok(())
    }

    /// Puts a file in the place of a link that leads to `target`, which is
    /// left alone; `mode` as for [`Door::write`].
    pub fn replace_link(
        &mut self,
        path: &Path,
        target: &Path,
        bytes: &[u8],
        mode: Option<u32>,
    ) -> Result<()> {
        let path = self.itself(path)?;
        // Before: what it leads to can be private.
        let keeps = self.keeps(&path);
        inside::replace_link(&path, target, bytes, mode)?;
        if keeps {
            self.keep_written(&path, bytes);
        }
        self.changes.note(path, What::Written);
        Ok(())
    }

    /// What the disk said of the last file written, as it was put in its
    /// place: what another program writes just after is not taken for it.
    pub fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }

    /// Ends the work, and gives what it did.
    pub fn close(mut self) -> Changes {
        std::mem::replace(&mut self.changes, Changes::new(By::Person))
    }

    /// Writes these bytes. The history keeps `text`, when they are one.
    fn put(
        &mut self,
        path: &Path,
        bytes: &[u8],
        mode: Option<u32>,
        text: Option<&str>,
    ) -> Result<()> {
        // Before: once it is there, a file named by a link has another path.
        let file = self.place(path)?;
        self.free(&file)?;
        self.may(&file, Wish::Write)?;
        if matches!(self.changes.by, By::Tool | By::Agent) {
            may_be_written(&file)?;
        }
        let (what, keeps) = (written(&file), self.keeps(path));
        if keeps {
            self.keep_before(&file);
        }
        self.put_bytes(&file, bytes, mode)?;
        match text {
            // As the other versions, whatever the lines end with.
            Some(text) if keeps && text.contains("\r\n") => {
                self.keep(&file, &text.replace("\r\n", "\n"), self.origin());
            }
            Some(text) if keeps => self.keep(&file, text, self.origin()),
            None if keeps => self.keep_written(&file, bytes),
            _ => {}
        }
        self.changes.note(file, what);
        Ok(())
    }

    fn put_bytes(&mut self, file: &Path, bytes: &[u8], mode: Option<u32>) -> Result<()> {
        self.stamp = match &self.root {
            Some(root) => {
                make_way(file)?;
                inside::write_waiting(root, file, bytes, mode, self.wait)?
            }
            None => io::write_waiting(file, bytes, mode, self.wait)?,
        };
        Ok(())
    }

    /// The path of what is written, as the disk names it: a link is followed,
    /// as the documents do. Refused when it is out of the project.
    fn place(&self, path: &Path) -> Result<PathBuf> {
        Ok(real(&self.check(path)?))
    }

    /// The path of a name itself: what a link leads to is not what is deleted
    /// or renamed.
    fn itself(&self, path: &Path) -> Result<PathBuf> {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(Error::other("the path names no file"));
        };
        if self.root.is_some() && inside::is_git_folder(&name.to_string_lossy()) {
            return Err(Error::other(Outside::Git));
        }
        let path = self.place(folder)?.join(name);
        if self.root.is_some() && crate::copies::holds(&path) {
            return Err(Error::other(Outside::Copies));
        }
        Ok(path)
    }

    /// The path without `.` nor `..`, once it is known to be in the project.
    fn check(&self, path: &Path) -> Result<PathBuf> {
        let Some(root) = &self.root else {
            return Ok(path.to_path_buf());
        };
        // The project, or the file, can be named by the way of a link.
        let there = real(path);
        let relative = path
            .strip_prefix(root)
            .or_else(|_| there.strip_prefix(root));
        let relative = relative.map_err(|_| Error::other(Outside::Above))?;
        let (full, _) = inside(root, relative).map_err(Error::other)?;
        Ok(full)
    }

    /// Refuses to make something in the place of a file that is only online.
    fn free(&self, path: &Path) -> Result<()> {
        let away = self.away.as_ref();
        match away.is_some_and(|a| !is_there(path) && a.in_the_way(&listed(a, path))) {
            true => Err(only_online()),
            false => Ok(()),
        }
    }

    /// Refuses what the [one rule](vyron_platform_core::permission) refuses to
    /// who works here. What it asks the person was asked before the door.
    fn may(&self, file: &Path, wish: fn(Target, Backup) -> Wish) -> Result<()> {
        let who = match self.changes.by {
            By::Agent => Actor::Agent,
            By::Tool => Actor::Tool,
            By::Person | By::Git => return Ok(()),
        };
        let lock = self.lock(file);
        let target = Target {
            place: Place::Project,
            lock,
            private: false,
            runs_code: false,
        };
        match (refusal(who, &wish(target, Backup::Kept)), lock) {
            (None, _) => Ok(()),
            (_, Lock::Pattern) => Err(Error::other("it is read-only in VYRON")),
            _ => Err(protected()),
        }
    }

    /// Who keeps a file that is there from being changed.
    fn lock(&self, file: &Path) -> Lock {
        let root = self.root.as_deref().unwrap_or(Path::new(""));
        let place = file.strip_prefix(root).unwrap_or(file);
        let kept = || (self.read_only.as_ref()).is_some_and(|files| files.allows(place));
        match is_protected(file) {
            true => Lock::Disk,
            false if kept() && is_there(file) => Lock::Pattern,
            false => Lock::Free,
        }
    }

    /// Whose version the history shows for what is written.
    fn origin(&self) -> Origin {
        match self.changes.by {
            By::Person => Origin::Saved,
            By::Agent => Origin::Agent,
            By::Tool | By::Git => Origin::Tool,
        }
    }

    /// Whether the versions of a file are kept. Those of a private one are
    /// not, unless the person saves it. It is asked before the file is
    /// written: a link to a private file is private too.
    fn keeps(&self, path: &Path) -> bool {
        self.history.is_some() && (self.root.is_none() || !private::stays_out(path))
    }

    /// Keeps what a file holds, before it goes. Where the person chose, only
    /// the documents they save are kept.
    fn keep_before(&self, file: &Path) {
        let is_file = std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file());
        if self.root.is_none() || !is_file {
            return;
        }
        // The largest kept, in the widest encoding.
        let most = 4 * history::LARGEST as u64;
        let bytes = io::read_bytes(file, most).ok();
        if let Some(text) = bytes.and_then(|bytes| history::text_to_keep(&bytes)) {
            self.keep(file, &text, Origin::Before);
        }
    }

    fn keep_written(&self, file: &Path, bytes: &[u8]) {
        if self.root.is_some()
            && let Some(text) = history::text_to_keep(bytes)
        {
            self.keep(file, &text, self.origin());
        }
    }

    fn keep(&self, file: &Path, text: &str, origin: Origin) {
        let Some(history) = &self.history else {
            return;
        };
        let kept = match self.wait {
            true => history::record(history, file, text, origin),
            false => history::record_soon(history, file, text, origin),
        };
        if let Err(e) = kept {
            tracing::warn!("local history of {}: {e}", file.display());
        }
    }
}

impl Drop for Door {
    /// A door left by a `?` would have written without telling anybody.
    fn drop(&mut self) {
        if self.changes.is_empty() {
            return;
        }
        let count = self.changes.files.len();
        tracing::error!("{count} files were written and not told");
        debug_assert!(
            std::thread::panicking(),
            "a door was not closed: {:?}",
            self.changes
        );
    }
}

/// Whether a file is there that the person, or the system, protects: it is
/// read-only on the disk.
pub fn is_protected(file: &Path) -> bool {
    (file.metadata()).is_ok_and(|there| there.is_file() && there.permissions().readonly())
}

/// Said in the language of the person by `Strings::plain`.
fn protected() -> Error {
    Error::new(ErrorKind::PermissionDenied, "the file is read-only")
}

/// Refuses a file that the system keeps from this person: another one would
/// take its place all the same. A tool or an agent then says its name.
fn may_be_written(file: &Path) -> Result<()> {
    // Allowed to somebody, and perhaps not to this person.
    if file.is_file() {
        std::fs::OpenOptions::new().write(true).open(file)?;
    }
    Ok(())
}

/// Makes the folders on the way of a file.
fn make_way(file: &Path) -> Result<()> {
    match file.parent().filter(|folder| !folder.is_dir()) {
        Some(folder) => ops::create_folder(folder),
        None => Ok(()),
    }
}

/// A path as the list of an online project writes it: the person may have
/// opened its folder by the way of a link.
fn listed(away: &Away, path: &Path) -> PathBuf {
    let written = || {
        let there = path.ancestors().find(|p| p.is_dir())?;
        Some(away.folder(there)?.join(path.strip_prefix(there).ok()?))
    };
    match away.covers(path) {
        true => path.to_path_buf(),
        false => written().unwrap_or_else(|| path.to_path_buf()),
    }
}

/// Whether something has this name, a link to nothing too.
fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// What a file is once it was written.
fn written(path: &Path) -> What {
    match is_there(path) {
        true => What::Written,
        false => What::Created,
    }
}

fn only_online() -> Error {
    let why = "a file that is only online has this name";
    Error::new(ErrorKind::AlreadyExists, why)
}

#[cfg(test)]
mod tests;
