//! A file or a folder there gets another name, or goes away: the person
//! asked for it, and it is done there first. The copy follows once it is.
//!
//! Only what the list shows is touched. What the person never saw, because
//! it is hidden or came since, stays there, with its folder.

use super::send::folder_of;
use super::{Known, List, Mirror, Trouble, path_there, under};
use crate::wire::{Fault, Wire};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Why a file or a folder there was left as it was.
#[derive(Debug)]
pub enum Kept {
    /// This file was changed there since it came.
    Changed(String),
    /// This file was changed here, and is not there yet.
    Waits(String),
    /// Something has the new name there.
    Taken,
    /// It is not in the folder any more: a link leads out of it.
    Leads,
    /// Nothing has this name there.
    Gone,
    /// The other computer said no, and this is why.
    Failed(Fault),
}

/// What was deleted there.
#[derive(Debug, Default)]
pub struct Removed {
    /// The files that are not there any more.
    pub files: Vec<String>,
    /// How many could not be deleted, and why the first one was not.
    pub failed: Option<(usize, Fault)>,
    /// The folder is still there: it holds what the list does not show.
    pub folder_stays: bool,
}

/// What stops the work, or only says no.
fn no<T>(fault: Fault) -> Result<Result<T, Kept>, Trouble> {
    match fault.stops() {
        true => Err(Trouble::There(fault)),
        false => Ok(Err(Kept::Failed(fault))),
    }
}

impl List {
    /// The files at or under this path.
    pub fn under<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a String> {
        self.files.iter().filter(move |f| under(f, path).is_some())
    }

    /// The list once these files are not there any more.
    pub fn without(&self, gone: &[String]) -> List {
        let gone: BTreeSet<&String> = gone.iter().collect();
        let mut list = self.clone();
        list.files.retain(|file| !gone.contains(file));
        list.links.retain(|file| !gone.contains(file));
        list
    }

    /// The list once what was at `from` is at `to`.
    pub fn renamed(&self, from: &str, to: &str) -> List {
        let mut list = self.clone();
        let moved = |names: &mut Vec<String>| {
            for name in names.iter_mut() {
                if let Some(rest) = under(name, from) {
                    *name = format!("{to}{rest}");
                }
            }
            names.sort_unstable();
        };
        moved(&mut list.files);
        moved(&mut list.links);
        moved(&mut list.closed);
        for shown in &mut list.odd {
            if let Some(rest) = under(&shown.path, from) {
                shown.path = format!("{to}{rest}");
            }
        }
        list
    }

    /// The list with these files too.
    pub fn with(&self, new: &[String]) -> List {
        let mut list = self.clone();
        list.files.extend(new.iter().cloned());
        list.files.sort_unstable();
        list.files.dedup();
        list
    }
}

impl Mirror {
    /// Gives a file or a folder there another name, where nothing is, then
    /// `here` does the same on this computer: a stop between both leaves
    /// nothing that would be sent again. [`Kept::Gone`] when it is only here.
    pub fn rename(
        &self,
        wire: &mut Wire,
        from: &str,
        to: &str,
        here: impl FnOnce() -> io::Result<()>,
        stop: &AtomicBool,
    ) -> Result<Result<(), Kept>, Trouble> {
        if !self.is_plain(from) || !self.is_plain(to) {
            return Ok(Err(Kept::Leads));
        }
        let _sending = self.sending()?;
        let kept = self.kept()?;
        if let Some(file) = kept.waits.keys().find(|file| under(file, from).is_some()) {
            return Ok(Err(Kept::Waits(file.clone())));
        }
        let root = self.address.folder();
        let (old, new) = (path_there(root, from), path_there(root, to));
        match self.is_held(wire, folder_of(&old), stop) {
            Ok(true) => {}
            Ok(false) => return Ok(Err(Kept::Leads)),
            Err(Fault::Missing) => return Ok(Err(Kept::Gone)),
            Err(fault) => return no(fault),
        }
        match wire.look(&old, false, stop) {
            Ok(_) => {}
            Err(Fault::Missing) => return Ok(Err(Kept::Gone)),
            Err(fault) => return no(fault),
        }
        match wire.look(&new, false, stop) {
            Err(Fault::Missing) => {}
            Ok(_) => return Ok(Err(Kept::Taken)),
            Err(fault) => return no(fault),
        }
        match self.new_target(wire, &new, stop) {
            Ok(Some(_)) => {}
            Ok(None) => return Ok(Err(Kept::Leads)),
            Err(fault) => return no(fault),
        }
        if let Err(fault) = wire.rename(&old, &new, stop) {
            return no(fault);
        }
        here()?;
        self.change(|kept| {
            let files = std::mem::take(&mut kept.files);
            let moved = files.into_iter().map(|(file, known)| {
                let name = under(&file, from).map(|rest| format!("{to}{rest}"));
                (name.unwrap_or(file), known)
            });
            kept.files = moved.collect();
        })?;
        Ok(Ok(()))
    }

    /// Deletes a file there, or the files of a folder that the list shows,
    /// then the folders that are left empty. Nothing is, when one of them was
    /// changed there since it came. The files here are still to go, and then
    /// to be forgotten ([`Mirror::gone`]).
    pub fn remove(
        &self,
        wire: &mut Wire,
        list: &List,
        path: &str,
        done: &AtomicUsize,
        stop: &AtomicBool,
    ) -> Result<Result<Removed, Kept>, Trouble> {
        if !self.is_plain(path) {
            return Ok(Err(Kept::Leads));
        }
        let _sending = self.sending()?;
        let known = self.kept()?.files;
        let mut names: BTreeSet<&String> = list.under(path).collect();
        names.extend(known.keys().filter(|file| under(file, path).is_some()));
        if names.is_empty() {
            return Ok(Err(Kept::Gone));
        }
        let folders: BTreeSet<&str> = names.iter().map(|name| folder_in(name)).collect();
        for folder in &folders {
            match self.is_held(wire, &path_there(self.address.folder(), folder), stop) {
                Ok(true) => {}
                Ok(false) => return Ok(Err(Kept::Leads)),
                // Deleted there already.
                Err(Fault::Missing) => {}
                Err(fault) => return no(fault),
            }
        }
        match self.changed_there(wire, list, &names, &known, stop) {
            Ok(None) => {}
            Ok(Some(file)) => return Ok(Err(Kept::Changed(file))),
            Err(fault) => return no(fault),
        }
        let mut removed = Removed::default();
        for name in names {
            match wire.remove(&path_there(self.address.folder(), name), stop) {
                Ok(()) | Err(Fault::Missing) => removed.files.push(name.clone()),
                // What went is told all the same: the rest is still there.
                Err(fault) if fault.stops() => {
                    removed.failed = Some((1, fault));
                    return Ok(Ok(removed));
                }
                Err(fault) => {
                    let failed = removed.failed.get_or_insert((0, fault));
                    failed.0 += 1;
                }
            }
            done.fetch_add(1, Ordering::Relaxed);
        }
        // The deepest first. None above the one that was asked for.
        let mut empty: BTreeSet<&str> = BTreeSet::new();
        for mut folder in folders {
            while under(folder, path).is_some() && empty.insert(folder) {
                folder = folder_in(folder);
            }
        }
        for folder in empty.iter().rev() {
            match wire.remove_folder(&path_there(self.address.folder(), folder), stop) {
                Ok(()) | Err(Fault::Missing) => {}
                Err(fault) if fault.stops() => {
                    removed.failed.get_or_insert((0, fault));
                    break;
                }
                Err(_) => removed.folder_stays |= *folder == path,
            }
        }
        Ok(Ok(removed))
    }

    /// These files are neither there nor here any more.
    pub fn gone(&self, files: &[String]) -> Result<(), Trouble> {
        self.change(|kept| {
            for file in files {
                kept.files.remove(file);
                kept.waits.remove(file);
            }
        })
    }

    /// Whether a folder there is the one of the copy, or in it, its links
    /// followed.
    pub(super) fn is_held(
        &self,
        wire: &mut Wire,
        folder: &[u8],
        stop: &AtomicBool,
    ) -> Result<bool, Fault> {
        let real = wire.real(folder, stop)?;
        // Some give a path to what is not there.
        wire.look(&real, true, stop)?;
        Ok(real == path_there(self.address.folder(), "") || self.is_inside(&real))
    }

    /// The first of these files that is not as it came.
    fn changed_there(
        &self,
        wire: &mut Wire,
        list: &List,
        names: &BTreeSet<&String>,
        known: &BTreeMap<String, Known>,
        stop: &AtomicBool,
    ) -> Result<Option<String>, Fault> {
        for name in names {
            // Of a link, only the link goes.
            if list.links.binary_search(name).is_ok() {
                continue;
            }
            let Some(known) = known.get(*name) else {
                continue;
            };
            match wire.look(&path_there(self.address.folder(), name), false, stop) {
                Ok(now) if (now.size, now.time) == (known.size, known.time) => {}
                Ok(_) => return Ok(Some((*name).clone())),
                Err(Fault::Missing) => {}
                Err(fault) => return Err(fault),
            }
        }
        Ok(None)
    }
}

/// The folder of a path of the list: the one that was opened is empty.
pub(super) fn folder_in(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(folder, _)| folder)
}
