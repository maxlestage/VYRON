//! What was changed here goes to the other computer.
//!
//! A file is first written here, as any other, and noted as waiting. It is
//! then sent beside its place there, under another name, and put in its place
//! in one go: whenever the connection ends, the file there is the old one or
//! the new one. It stops waiting only once it is there.
//!
//! Before that, what is there is read again and compared with what the person
//! started from: the work of somebody else is never written over without a
//! word. SFTP cannot replace a file only if it did not change: between the
//! last look and the replacement, the time of one answer stays.

use super::{Known, LARGEST, Mirror, Trouble, path_there, sum};
use crate::wire::{Attr, Fault, Kind, Text, Wire};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_core::safe_file::Held;
use vyron_filesystem::{copies, inside, is_private};
use vyron_platform_core::ProjectId;

/// How the name of a file begins until it is in its place there.
const PIECE: &str = ".vyron-send-";
/// The lock of who sends: one window at a time.
const SENDING: &str = "sending";
/// How long another window that sends is waited for.
const WAIT: Duration = Duration::from_millis(200);
/// The permissions of a new file there, as most systems give them.
const NEW: u32 = 0o644;

/// A file that waits to be sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Wait {
    /// Where it was being written there, beside its place: to be removed when
    /// the connection ended before it was put there.
    piece: Option<String>,
    /// It was being written in its place, the person having agreed: what is
    /// there can be a part of it.
    over: bool,
}

/// What is at the place of a file there, when it is not what the person
/// started from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// Nothing any more.
    Gone,
    /// Something else, whose SHA-256 this is.
    Other(String),
}

/// What the person agreed to for one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Agreed {
    /// To write over this version, and no other one.
    pub over: Option<Seen>,
    /// To write in the place of the file itself: a cut would leave a part of
    /// it there, until it is sent again.
    pub in_place: bool,
    /// To follow a link that leads out of the folder.
    pub outside: bool,
}

/// What became of a file that waited.
#[derive(Debug)]
pub enum Went {
    /// It is there, as it is here.
    There,
    /// It is not there that the person left it: they are to be asked.
    Moved(Seen),
    /// Only a link that leads out of the folder has this name.
    Leads,
    /// It cannot be replaced in one go there.
    InPlace,
    /// It was not sent, and this is why.
    Failed(Fault),
    /// The file here could not be read.
    Refused(io::Error),
}

/// What was sent, up to where it stopped.
#[derive(Debug)]
pub struct Sent {
    /// What became of each file.
    pub files: Vec<(String, Went)>,
    /// Why the others were not sent. They still wait.
    pub stopped: Option<Trouble>,
}

/// Where a file goes there.
pub(super) struct Target {
    /// Its path, no link in it.
    path: Vec<u8>,
    /// What is there; none for a new file.
    there: Option<Text>,
}

/// Whether a name there is that of a file on its way.
pub(super) fn is_piece(name: &[u8]) -> bool {
    name.starts_with(PIECE.as_bytes())
}

/// What stops the work, or only this file.
fn one(fault: Fault) -> Result<Went, Trouble> {
    match fault.stops() {
        true => Err(Trouble::There(fault)),
        false => Ok(Went::Failed(fault)),
    }
}

/// The folder of a path there.
pub(super) fn folder_of(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|b| *b == b'/') {
        None | Some(0) => b"/",
        Some(at) => &path[..at],
    }
}

impl Mirror {
    /// Notes the files that differ from what came, among these: they wait to
    /// be sent. Gives how many of these wait.
    pub fn changed(&self, files: &[PathBuf]) -> Result<usize, Trouble> {
        let names: Vec<String> = files.iter().filter_map(|f| self.name_of(f)).collect();
        if names.is_empty() {
            return Ok(0);
        }
        let _held = self.held()?;
        let mut kept = self.kept()?;
        let before = kept.waits.len();
        let mut waiting = 0;
        for name in names {
            if kept.waits.contains_key(&name) {
                waiting += 1;
                continue;
            }
            // Not a folder, nor what was deleted meanwhile.
            let Ok(bytes) = std::fs::read(self.path(&name)) else {
                continue;
            };
            let new = sum(&bytes);
            if kept.files.get(&name).is_none_or(|known| known.sum != new) {
                waiting += 1;
                kept.waits.insert(name, Wait::default());
            }
        }
        if kept.waits.len() != before {
            self.write(&kept)?;
        }
        Ok(waiting)
    }

    /// Looks at every file here for those that changed: VYRON can have
    /// stopped between a save and its note. Gives how many files wait.
    pub fn gather(&self) -> Result<usize, Trouble> {
        let mut files = Vec::new();
        let mut folders = vec![self.files.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder)? {
                let entry = entry?;
                // A link is neither: nothing here makes one.
                let kind = entry.file_type()?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if kind.is_dir() && !inside::is_git_folder(&name) && !copies::is_folder(&name) {
                    folders.push(entry.path());
                } else if kind.is_file() {
                    files.push(entry.path());
                }
            }
        }
        self.changed(&files)?;
        Ok(self.kept()?.waits.len())
    }

    /// The files that wait to be sent.
    pub fn waiting(&self) -> Result<Vec<String>, Trouble> {
        Ok(self.kept()?.waits.into_keys().collect())
    }

    /// Sends the files that wait. `agreed` says what the person agreed to for
    /// a file; one that needs more keeps waiting. With none, it is left where
    /// it is, and nothing is asked about it.
    pub fn send(
        &self,
        wire: &mut Wire,
        agreed: impl Fn(&str) -> Option<Agreed>,
        stop: &AtomicBool,
    ) -> Sent {
        let mut files = Vec::new();
        let stopped = self.send_all(wire, &agreed, &mut files, stop).err();
        Sent { files, stopped }
    }

    /// Gives up what was changed here: the one there may be brought over it.
    pub fn give_up(&self, file: &str) -> Result<(), Trouble> {
        let bytes = std::fs::read(self.path(file))?;
        self.change(|kept| {
            let known = kept.files.entry(file.to_owned()).or_insert(Known {
                size: 0,
                time: 0,
                mode: NEW,
                sum: String::new(),
            });
            known.sum = sum(&bytes);
            kept.waits.remove(file);
        })
    }

    /// The path of a file here in the folder, as the list writes it; none for
    /// what is never sent.
    pub(super) fn name_of(&self, file: &Path) -> Option<String> {
        let within = file.strip_prefix(&self.files).ok()?;
        let mut name = String::new();
        for part in within.components() {
            let Component::Normal(part) = part else {
                return None;
            };
            if !name.is_empty() {
                name.push('/');
            }
            name.push_str(part.to_str()?);
        }
        self.is_plain(&name).then_some(name)
    }

    /// One window at a time changes what is there.
    pub(super) fn sending(&self) -> Result<Held, Trouble> {
        Held::lock(&self.dir.join(SENDING), WAIT).map_err(|e| match e.kind() {
            io::ErrorKind::WouldBlock => Trouble::Busy,
            _ => Trouble::Here(e),
        })
    }

    fn send_all(
        &self,
        wire: &mut Wire,
        agreed: &dyn Fn(&str) -> Option<Agreed>,
        files: &mut Vec<(String, Went)>,
        stop: &AtomicBool,
    ) -> Result<(), Trouble> {
        let _sending = self.sending()?;
        let kept = self.kept()?;
        for (file, wait) in &kept.waits {
            if let Some(piece) = &wait.piece {
                // Of a connection that ended: it is ours, by its name.
                match wire.remove(piece.as_bytes(), stop) {
                    Err(fault) if fault.stops() => return Err(fault.into()),
                    // It never was there, or was put in its place.
                    _ => self.wait(file, |wait| wait.piece = None)?,
                }
            }
        }
        for (file, wait) in &kept.waits {
            let Some(agreed) = agreed(file) else {
                continue;
            };
            let known = kept.files.get(file);
            let went = self.send_one(wire, file, wait, known, &agreed, stop)?;
            files.push((file.clone(), went));
        }
        Ok(())
    }

    fn send_one(
        &self,
        wire: &mut Wire,
        file: &str,
        wait: &Wait,
        known: Option<&Known>,
        agreed: &Agreed,
        stop: &AtomicBool,
    ) -> Result<Went, Trouble> {
        if !self.is_plain(file) {
            return Ok(Went::Leads);
        }
        let bytes = match std::fs::read(self.path(file)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // Nothing to send any more.
                self.change(|kept| drop(kept.waits.remove(file)))?;
                return Ok(Went::There);
            }
            Err(e) => return Ok(Went::Refused(e)),
        };
        let new = sum(&bytes);
        let target = match self.target(wire, file, agreed.outside, stop) {
            Ok(Some(target)) => target,
            Ok(None) => return Ok(Went::Leads),
            Err(fault) => return one(fault),
        };
        let seen = match &target.there {
            Some(text) => Seen::Other(sum(&text.bytes)),
            None => Seen::Gone,
        };
        let expected = match (&seen, known) {
            // It was sent, and the answer never came.
            (Seen::Other(there), _) if *there == new => {
                let attr = target.there.map(|t| t.attr);
                return self.settle(file, new, attr);
            }
            (Seen::Other(there), Some(known)) => *there == known.sum,
            (Seen::Gone, None) => true,
            (Seen::Other(_), None) | (Seen::Gone, Some(_)) => false,
        };
        // What a cut left of this very text.
        let ours =
            wait.over && (target.there.as_ref()).is_some_and(|t| bytes.starts_with(&t.bytes));
        if !expected && !ours && agreed.over.as_ref() != Some(&seen) {
            return Ok(Went::Moved(seen));
        }
        let sent = self.write_there(wire, file, &target, &bytes, agreed.in_place || ours, stop);
        match sent? {
            Ok(None) => self.settle(file, new, Some(self.after(wire, &target, stop)?)),
            Ok(Some(went)) => Ok(went),
            Err(fault) => one(fault),
        }
    }

    /// What is there once it was sent.
    fn after(&self, wire: &mut Wire, target: &Target, stop: &AtomicBool) -> Result<Attr, Trouble> {
        Ok(wire.look(&target.path, false, stop)?)
    }

    /// Where this file goes, and what is there now; none when a link leads it
    /// out of the folder.
    fn target(
        &self,
        wire: &mut Wire,
        file: &str,
        outside: bool,
        stop: &AtomicBool,
    ) -> Result<Option<Target>, Fault> {
        let path = path_there(self.address.folder(), file);
        match wire.look(&path, false, stop) {
            Ok(_) => {}
            Err(Fault::Missing) => return self.new_target(wire, &path, stop),
            Err(fault) => return Err(fault),
        }
        // A folder on the way can have become a link too.
        let path = wire.real(&path, stop)?;
        if !outside && !self.is_inside(&path) {
            return Ok(None);
        }
        let attr = match wire.look(&path, false, stop) {
            // A link to nothing.
            Err(Fault::Missing) => return Ok(Some(Target { path, there: None })),
            attr => attr?,
        };
        if attr.kind != Kind::File {
            return Err(Fault::NotFile);
        }
        let text = wire.read(&path, LARGEST, stop)?;
        let there = Some(text);
        Ok(Some(Target { path, there }))
    }

    /// Where a new file goes: the folders on its way are made.
    pub(super) fn new_target(
        &self,
        wire: &mut Wire,
        path: &[u8],
        stop: &AtomicBool,
    ) -> Result<Option<Target>, Fault> {
        let mut missing = Vec::new();
        let mut folder = folder_of(path);
        // Up to the one that is there: the folder that was opened, at most.
        let root = path_there(self.address.folder(), "");
        let real = loop {
            match wire.look(folder, true, stop) {
                Ok(attr) if attr.kind == Kind::Folder => break wire.real(folder, stop)?,
                Ok(_) => return Err(Fault::NotFile),
                Err(Fault::Missing) if folder.len() > root.len() => {
                    missing.push(folder);
                    folder = folder_of(folder);
                }
                Err(fault) => return Err(fault),
            }
        };
        if real != root && !self.is_inside(&real) {
            return Ok(None);
        }
        for folder in missing.iter().rev() {
            match wire.make_folder(folder, stop) {
                // Somebody else made it: the file says whether it serves.
                Ok(()) | Err(Fault::Failed(_)) => {}
                Err(fault) => return Err(fault),
            }
        }
        let path = path.to_vec();
        Ok(Some(Target { path, there: None }))
    }

    /// Writes a text there. The inner answer is that of the other computer:
    /// nothing when it is done, or what is to be asked.
    #[allow(clippy::type_complexity)]
    fn write_there(
        &self,
        wire: &mut Wire,
        file: &str,
        target: &Target,
        bytes: &[u8],
        in_place: bool,
        stop: &AtomicBool,
    ) -> Result<Result<Option<Went>, Fault>, Trouble> {
        let mode = match &target.there {
            Some(text) => text.attr.mode,
            None => self.new_mode(file),
        };
        if target.there.is_some() {
            // Its folder may let it be replaced when the file itself says no.
            if let Err(fault) = wire.may_write(&target.path, stop) {
                return Ok(Err(fault));
            }
            if in_place {
                self.wait(file, |wait| wait.over = true)?;
                return Ok(wire.write_over(&target.path, bytes, stop).map(|()| None));
            }
            if !wire.replaces() {
                return Ok(Ok(Some(Went::InPlace)));
            }
        }
        let mut piece = folder_of(&target.path).to_vec();
        if !piece.ends_with(b"/") {
            piece.push(b'/');
        }
        piece.extend(format!("{PIECE}{}", ProjectId::random()?).bytes());
        let Ok(name) = String::from_utf8(piece.clone()) else {
            return Ok(Err(Fault::Failed("a folder whose name is no text".into())));
        };
        // Before it is there: a cut leaves nothing nobody knows of.
        self.wait(file, |wait| wait.piece = Some(name))?;
        let put = self.put(wire, target, &piece, bytes, mode, stop);
        match &put {
            Err(fault) if fault.stops() => return Ok(put),
            Ok(None) => {}
            _ => match wire.remove(&piece, stop) {
                Err(fault) if fault.stops() => return Ok(Err(fault)),
                _ => {}
            },
        }
        self.wait(file, |wait| wait.piece = None)?;
        Ok(put)
    }

    /// Sends the text beside its place, looks once more at what is there, and
    /// puts it in its place.
    fn put(
        &self,
        wire: &mut Wire,
        target: &Target,
        piece: &[u8],
        bytes: &[u8],
        mode: u32,
        stop: &AtomicBool,
    ) -> Result<Option<Went>, Fault> {
        match wire.create(piece, bytes, mode, stop) {
            // The account may write in the file, and not in its folder.
            Err(Fault::Denied) if target.there.is_some() => return Ok(Some(Went::InPlace)),
            done => done?,
        }
        match (&target.there, wire.look(&target.path, false, stop)) {
            (Some(before), Ok(now)) if now == before.attr => {
                wire.replace(piece, &target.path, stop)?;
                Ok(None)
            }
            // It does not take the place of what came meanwhile.
            (None, Err(Fault::Missing)) => {
                wire.rename(piece, &target.path, stop)?;
                Ok(None)
            }
            (_, Err(Fault::Missing)) => Ok(Some(Went::Moved(Seen::Gone))),
            (_, Ok(now)) if now.kind == Kind::File => {
                let text = wire.read(&target.path, LARGEST, stop)?;
                Ok(Some(Went::Moved(Seen::Other(sum(&text.bytes)))))
            }
            (_, Ok(_)) => Err(Fault::NotFile),
            (_, Err(fault)) => Err(fault),
        }
    }

    /// The permissions of a new file there: those of a private file, or what
    /// can be run here.
    fn new_mode(&self, file: &str) -> u32 {
        if is_private(&file.to_lowercase()) {
            return 0o600;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(self.path(file));
            if meta.is_ok_and(|m| m.permissions().mode() & 0o100 != 0) {
                return NEW | 0o111;
            }
        }
        NEW
    }

    /// Whether a path of the other computer, without links, is in the folder
    /// and not in its Git repository.
    pub(super) fn is_inside(&self, path: &[u8]) -> bool {
        let folder = format!("{}/", self.address.folder().trim_end_matches('/'));
        path.strip_prefix(folder.as_bytes()).is_some_and(|rest| {
            let mut names = rest.split(|b| *b == b'/');
            !names.any(|n| n == b".." || inside::is_git_folder(&String::from_utf8_lossy(n)))
        })
    }

    /// The file is there: it does not wait any more, unless the person
    /// changed it meanwhile.
    fn settle(&self, file: &str, new: String, attr: Option<Attr>) -> Result<Went, Trouble> {
        let here = std::fs::read(self.path(file)).map(|bytes| sum(&bytes));
        let same = here.is_ok_and(|here| here == new);
        self.change(|kept| {
            if let Some(attr) = attr {
                let known = Known {
                    size: attr.size,
                    time: attr.time,
                    mode: attr.mode,
                    sum: new,
                };
                kept.files.insert(file.to_owned(), known);
            }
            match kept.waits.get_mut(file) {
                Some(wait) if !same => *wait = Wait::default(),
                _ => drop(kept.waits.remove(file)),
            }
        })?;
        Ok(Went::There)
    }

    /// Changes what is known of a file that waits.
    fn wait(&self, file: &str, change: impl FnOnce(&mut Wait)) -> Result<(), Trouble> {
        self.change(|kept| change(kept.waits.entry(file.to_owned()).or_default()))
    }
}

#[cfg(test)]
mod tests;
