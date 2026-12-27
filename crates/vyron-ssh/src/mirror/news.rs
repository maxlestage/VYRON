//! What changes there while the folder is open here: the folders the person
//! looks at are listed again, and the files they have open looked at.
//!
//! A file that came and is not there any more goes from here too, when
//! nothing of it was changed here. One that was changed stays: it is asked
//! about when it is sent.

use super::names::folder_in;
use super::{Disk, List, MOST, Mirror, Trouble, path_there, sort_out, sum, under};
use crate::wire::{Attr, Fault, Kind, Wire};
use std::collections::{BTreeSet, HashSet};
use std::io;
use std::sync::atomic::AtomicBool;
use vyron_filesystem::{By, Changes, Door, Exclude};

/// The names read of folders that were not known, in one look: beyond, they
/// are seen at the next connection.
const NEW: usize = 5_000;

/// What to look at.
#[derive(Debug, Clone, Default)]
pub struct Look {
    /// The folders the person sees, the one that was opened being empty.
    pub folders: Vec<String>,
    /// The files they have open.
    pub files: Vec<String>,
}

/// What was found.
#[derive(Debug)]
pub struct News {
    /// The list, when it is another one.
    pub list: Option<List>,
    /// The files that are not as they came, as they are now.
    pub changed: Vec<(String, Attr)>,
    /// What went away here, to be told.
    pub changes: Changes,
}

/// The folders known to hold nothing that is shown: they are not read again
/// at each look.
pub type Empty = HashSet<String>;

impl Mirror {
    /// Looks again at what the person has in front of them.
    pub fn news(
        &self,
        wire: &mut Wire,
        list: &List,
        exclude: &Exclude,
        look: &Look,
        empty: &mut Empty,
        stop: &AtomicBool,
    ) -> Result<News, Trouble> {
        let new = self.list_again(wire, list, exclude, &look.folders, empty, stop)?;
        self.news_in(wire, list, new, &look.files, stop)
    }

    /// Looks again at everything: a program there may have changed any file.
    pub fn all_news(
        &self,
        wire: &mut Wire,
        list: &List,
        exclude: &Exclude,
        stop: &AtomicBool,
    ) -> Result<News, Trouble> {
        let new = self.list(wire, exclude, stop)?;
        let files: Vec<String> = self.kept()?.files.into_keys().collect();
        self.news_in(wire, list, new, &files, stop)
    }

    /// What this new list says, and these files.
    fn news_in(
        &self,
        wire: &mut Wire,
        list: &List,
        new: List,
        files: &[String],
        stop: &AtomicBool,
    ) -> Result<News, Trouble> {
        let known = self.kept()?.files;
        // Those the list lost, and those that are open.
        let shown: HashSet<&String> = new.files.iter().collect();
        let lost = list.files.iter().filter(|file| !shown.contains(file));
        let mut away: Vec<String> = lost
            .filter(|file| known.contains_key(*file))
            .cloned()
            .collect();
        let mut changed = Vec::new();
        for file in files {
            let Some(known) = known.get(file).filter(|_| self.is_plain(file)) else {
                continue;
            };
            let path = path_there(self.address.folder(), file);
            match wire.look(&path, true, stop) {
                Ok(now) if now.kind != Kind::File => {}
                Ok(now) if (now.size, now.time) == (known.size, known.time) => {}
                Ok(now) => changed.push((file.clone(), now)),
                Err(Fault::Missing) => away.push(file.clone()),
                Err(fault) if fault.stops() => return Err(fault.into()),
                Err(_) => {}
            }
        }
        away.sort_unstable();
        away.dedup();
        let (changes, gone) = self.follow_gone(wire, &away, stop)?;
        let new = match gone.is_empty() {
            true => new,
            false => new.without(&gone),
        };
        let list = (new != *list).then_some(new);
        if let Some(list) = &list {
            self.keep_list(list)?;
        }
        Ok(News {
            list,
            changed,
            changes,
        })
    }

    /// The files that came, and that the list of a new connection does not
    /// have any more: they go from here when nothing of them was changed.
    pub fn follow_list(
        &self,
        wire: &mut Wire,
        list: &List,
        stop: &AtomicBool,
    ) -> Result<Changes, Trouble> {
        let shown: HashSet<&String> = list.files.iter().collect();
        let known = self.kept()?.files.into_keys();
        let away: Vec<String> = known.filter(|file| !shown.contains(file)).collect();
        Ok(self.follow_gone(wire, &away, stop)?.0)
    }

    /// Takes away the files here that are not there any more, among these:
    /// one can also be hidden, or in a folder that is closed. Gives those that
    /// are gone there.
    fn follow_gone(
        &self,
        wire: &mut Wire,
        files: &[String],
        stop: &AtomicBool,
    ) -> Result<(Changes, Vec<String>), Trouble> {
        let mut door = Door::of_project(&self.files, By::Git, None);
        let mut gone = Vec::new();
        for file in files {
            match wire.look(&path_there(self.address.folder(), file), false, stop) {
                Err(Fault::Missing) => gone.push(file.clone()),
                Err(fault) if fault.stops() => return Err(fault.into()),
                _ => {}
            }
        }
        if gone.is_empty() {
            return Ok((door.close(), gone));
        }
        let kept = self.kept()?;
        let mut forgotten = Vec::new();
        for file in &gone {
            let Some(known) = kept.files.get(file) else {
                continue;
            };
            let here = self.path(file);
            let same = match std::fs::read(&here) {
                Ok(bytes) => sum(&bytes) == known.sum,
                Err(e) => e.kind() == io::ErrorKind::NotFound,
            };
            if !same || kept.waits.contains_key(file) {
                continue;
            }
            match door.remove(&here) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    tracing::warn!("{file} could not go from here: {e}");
                }
                _ => forgotten.push(file.clone()),
            }
        }
        self.gone(&forgotten)?;
        Ok((door.close(), gone))
    }

    /// The list once these folders were read again.
    fn list_again(
        &self,
        wire: &mut Wire,
        list: &List,
        exclude: &Exclude,
        folders: &[String],
        empty: &mut Empty,
        stop: &AtomicBool,
    ) -> Result<List, Trouble> {
        let mut known: BTreeSet<&str> = BTreeSet::new();
        for file in &list.files {
            let mut folder = folder_in(file);
            while known.insert(folder) && !folder.is_empty() {
                folder = folder_in(folder);
            }
        }
        known.extend(list.closed.iter().map(|folder| &**folder));
        let mut new = list.clone();
        let mut left = MOST.saturating_sub(list.files.len());
        let mut row: Vec<String> = folders.to_vec();
        row.retain(|folder| folder.is_empty() || self.is_plain(folder));
        row.sort_unstable();
        row.dedup();
        let mut first = true;
        while !row.is_empty() {
            let there = |folder: &String| path_there(self.address.folder(), folder);
            let paths: Vec<Vec<u8>> = row.iter().map(there).collect();
            let most = if first { MOST } else { left.min(NEW) };
            let found = match wire.list(&paths, most, stop) {
                Ok(found) => found,
                // Too much of what is new: it waits for the next connection.
                Err(Fault::TooMuch) => return Ok(if first { list.clone() } else { new }),
                Err(fault) => return Err(fault.into()),
            };
            let mut next = Vec::new();
            for (folder, entries) in row.iter().zip(found) {
                match entries {
                    Ok(entries) => {
                        left = left.saturating_sub(entries.len());
                        let within = read(folder, entries, exclude, self.disk);
                        let nothing = within.list.files.is_empty() && within.folders.is_empty();
                        if nothing && !folder.is_empty() {
                            empty.insert(folder.clone());
                        }
                        let news = within.folders.iter().filter(|sub| {
                            let seen = known.contains(&***sub) || empty.contains(*sub);
                            !seen && !row.contains(sub)
                        });
                        next.extend(news.cloned());
                        replace(&mut new, folder, within);
                    }
                    Err(Fault::Missing) if !folder.is_empty() => vanish(&mut new, folder),
                    Err(_) => {}
                }
            }
            (row, first) = (next, false);
        }
        new.files.sort_unstable();
        new.links.sort_unstable();
        Ok(new)
    }
}

/// What a folder holds, without what is under its folders.
struct Within {
    list: List,
    folders: Vec<String>,
}

fn read(folder: &str, entries: Vec<crate::wire::Entry>, exclude: &Exclude, disk: Disk) -> Within {
    let mut within = Within {
        list: List::default(),
        folders: Vec::new(),
    };
    sort_out(
        folder,
        entries,
        exclude,
        disk,
        &mut within.list,
        &mut within.folders,
    );
    within
}

/// Puts what a folder holds now in the place of what it held.
fn replace(list: &mut List, folder: &str, within: Within) {
    let subs: HashSet<&str> = within.folders.iter().map(|sub| &**sub).collect();
    // Right in it, or under a folder of it that is not there any more.
    let stays = |path: &str| {
        let rest = match folder {
            "" => path,
            folder => match under(path, folder) {
                Some(rest) => rest.trim_start_matches('/'),
                None => return true,
            },
        };
        let Some((sub, _)) = rest.split_once('/') else {
            return false;
        };
        let end = path.len() - rest.len() + sub.len();
        subs.contains(&path[..end])
    };
    list.files.retain(|file| stays(file));
    list.links.retain(|file| stays(file));
    list.odd.retain(|shown| stays(&shown.path));
    list.closed
        .retain(|closed| stays(closed) || subs.contains(&**closed));
    let new = within.list;
    list.files.extend(new.files);
    list.links.extend(new.links);
    list.odd.extend(new.odd);
    if folder.is_empty() {
        list.git = new.git;
    }
}

/// Takes a folder away, with all that it held.
fn vanish(list: &mut List, folder: &str) {
    list.files.retain(|file| under(file, folder).is_none());
    list.links.retain(|file| under(file, folder).is_none());
    list.odd
        .retain(|shown| under(&shown.path, folder).is_none());
    list.closed.retain(|path| under(path, folder).is_none());
}
