//! Large files that are here in full, while what others changed is brought in.
//!
//! Such a file counts as its [pointer](crate::online::lfs): nothing touches it
//! unless that one moved. When it did, the old content does not go at once. It
//! is kept beside, under its SHA-256, until all is ended: a taking in that is
//! undone, or a file that only got another name, finds it again. Then it goes,
//! as it came from the host.

use super::{Entry, IndexLock, Listed, Mode, Move, Stamp, Tree, aside_ref, is_absent, told};
use crate::online::Fault;
use crate::online::copy::{Copy, LISTING, delete_folder, read_index, read_marks, rename};
use crate::online::lfs::{Held, Mark, Pointer, is_settled};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// For the tests: the moment told once the bytes of large files were read,
/// before Git is told that they did not change.
const MARKING: u32 = 10;

/// For some files, the contents that the project has or had there.
pub(in crate::online) type Versions = HashMap<Vec<u8>, Contents>;

/// The contents that a file had, by the names Git has for them.
#[derive(Default)]
pub(in crate::online) struct Contents {
    /// Those of the project, of a conflict, and of what is being brought in.
    project: Vec<String>,
    /// That of the index alone: a `git add` by hand puts there whatever is on
    /// the disk.
    staged: Vec<String>,
    /// What the last taking in put aside, to the byte.
    aside: Vec<String>,
}

impl Contents {
    /// Those a file has before and after something that is done to it.
    pub(super) fn of_project(ids: impl Iterator<Item = String>) -> Contents {
        Contents {
            project: ids.collect(),
            ..Contents::default()
        }
    }

    /// Those that can say what the file is: the work put aside only tells what
    /// is kept already.
    pub(in crate::online) fn all(&self) -> impl Iterator<Item = &String> {
        self.project.iter().chain(&self.staged)
    }
}

impl Copy {
    /// The contents that the commit, the index and what is being brought in
    /// have for some files: each can be a pointer that the file is.
    pub(in crate::online) fn versions_of(&self, paths: &[Vec<u8>]) -> Result<Versions, Fault> {
        let mut versions = Versions::new();
        if paths.is_empty() {
            return Ok(versions);
        }
        let wanted: HashSet<&[u8]> = paths.iter().map(Vec::as_slice).collect();
        let mut add = |path: &[u8], id: String, staged: bool| {
            if wanted.contains(path) {
                let known = versions.entry(path.to_vec()).or_default();
                if !known.all().any(|one| *one == id) {
                    match staged {
                        true => known.staged.push(id),
                        false => known.project.push(id),
                    }
                }
            }
        };
        for (path, entry) in self.tree("HEAD")? {
            add(&path, entry.id, false);
        }
        let index = self.ask(&LISTING)?;
        for (_, _, path, entry) in read_marks(&index).filter(|(_, stage, ..)| *stage != 0) {
            add(path, entry.id, false);
        }
        if let Some(taking) = &self.meta.taking {
            for tree in [&format!("{}^", aside_ref(taking.aside)), &taking.written] {
                for (path, entry) in self.tree(tree).unwrap_or_default() {
                    add(&path, entry.id, false);
                }
            }
        }
        for (_, _, path, entry) in read_marks(&index).filter(|(_, stage, ..)| *stage == 0) {
            add(path, entry.id, true);
        }
        let any_large = |versions: &Versions| {
            let ids = versions.values().flat_map(Contents::all);
            let pointers = self.pointers(ids.map(String::as_str));
            pointers.map(|pointers| !pointers.is_empty())
        };
        if let Some(settling) = &self.meta.settling
            && any_large(&versions)?
        {
            for (path, entry) in self.tree(&aside_ref(settling.aside)).unwrap_or_default() {
                if let Some(known) = versions.get_mut(&path) {
                    known.aside.push(entry.id);
                }
            }
        }
        Ok(versions)
    }

    /// What a file is, when it is a large one and not the text of its pointer.
    /// None for one that Git can have as any other: the project had it so in
    /// one of the versions being put together, or what it holds was put aside.
    pub(super) fn held_as_large(
        &self,
        place: &Path,
        meta: &Metadata,
        known: &Contents,
        pointers: &HashMap<String, Pointer>,
    ) -> Result<Option<Held>, Fault> {
        let held = self.large_at(place, meta, known.all(), pointers)?;
        if held != Some(Held::Own) {
            return Ok(held);
        }
        let plain = known.project.iter().map(String::as_str);
        let plain: Vec<&str> = plain.filter(|id| !pointers.contains_key(*id)).collect();
        // Of one that is not on this computer, nobody knows.
        let lacks = self.lacks(plain.iter().copied())?;
        if plain.iter().any(|id| !lacks.contains(*id)) {
            return Ok(None);
        }
        // It is only read when it can be the same.
        let sizes = self.sizes_of(known.aside.iter().map(String::as_str))?;
        if !sizes.values().any(|size| *size == meta.len()) {
            return Ok(held);
        }
        let now = self.hash(&[place.to_path_buf()], false)?;
        let is_aside = now.iter().any(|id| known.aside.contains(id));
        Ok(held.filter(|_| !is_aside))
    }

    /// What each of these files is, of those [`Copy::held_as_large`] tells of.
    pub(in crate::online) fn held_at(
        &self,
        versions: &Versions,
    ) -> Result<HashMap<Vec<u8>, Held>, Fault> {
        let mut found = HashMap::new();
        let ids = versions.values().flat_map(Contents::all);
        let pointers = self.pointers(ids.map(String::as_str))?;
        if pointers.is_empty() {
            return Ok(found);
        }
        for (path, known) in versions {
            let place = self.folder().join(told(path));
            let Ok(meta) = std::fs::symlink_metadata(&place) else {
                continue;
            };
            if let Some(held) = self.held_as_large(&place, &meta, known, &pointers)? {
                found.insert(path.clone(), held);
            }
        }
        Ok(found)
    }

    /// Keeps the content of a file that another one is about to replace. It
    /// does not leave its place where the disk can give it a second name.
    pub(super) fn keep_large(&self, place: &Path, pointer: &Pointer) -> Result<(), Fault> {
        let kept = self.room_for(pointer)?;
        match std::fs::hard_link(place, &kept) {
            Ok(()) => Ok(()),
            // Kept before a stop.
            Err(_) if self.is_kept(pointer) => Ok(()),
            // Stopped just after, nothing is at its place: it is known by what
            // is kept.
            Err(_) => rename(place, &kept),
        }
    }

    /// The same of one that is deleted.
    pub(super) fn keep_large_apart(&self, place: &Path, pointer: &Pointer) -> Result<(), Fault> {
        rename(place, &self.room_for(pointer)?)
    }

    fn room_for(&self, pointer: &Pointer) -> Result<PathBuf, Fault> {
        let kept = self.stored(pointer);
        if let Some(folder) = kept.parent() {
            std::fs::create_dir_all(folder)?;
        }
        Ok(kept)
    }

    /// Whether a file that is not there left its place a moment before a stop.
    pub(super) fn has_left(&self, step: &Move) -> Result<bool, Fault> {
        let Some(before) = &step.before else {
            return Ok(false);
        };
        let pointers = self.pointers(std::iter::once(before.id.as_str()))?;
        Ok(pointers.values().any(|one| self.stored(one).is_file()))
    }

    /// Puts back the contents that are kept and that a file just written
    /// stands for: it only changed its name, or the taking in was undone.
    pub(super) fn put_back_kept(&self, steps: &[Move], left: &[Vec<u8>]) -> Result<(), Fault> {
        if !self.store().is_dir() {
            return Ok(());
        }
        let comes = |step: &&Move| !left.contains(&step.path);
        let comes = steps.iter().filter(comes);
        let comes = comes.filter_map(|step| Some((&step.path, step.after.as_ref()?)));
        let comes: Vec<(&Vec<u8>, &Entry)> = comes.collect();
        let pointers = self.pointers(comes.iter().map(|(_, entry)| entry.id.as_str()))?;
        let comes = comes.into_iter();
        let comes = comes.filter_map(|(path, entry)| Some((path, pointers.get(&entry.id)?)));
        let comes: Vec<_> = comes.filter(|(_, one)| self.is_kept(one)).collect();
        // Several can have the same content. The last one takes it, unless one
        // that stays where it is can have it under a second name.
        let mut more: HashMap<&str, usize> = HashMap::new();
        for (_, pointer) in &comes {
            *more.entry(pointer.oid()).or_default() += 1;
        }
        for (path, pointer) in comes {
            let more = more.entry(pointer.oid()).or_default();
            *more -= 1;
            let again = *more > 0 || !left.is_empty();
            if self.put_back_large(path, again).is_some() {
                self.step()?;
            }
        }
        Ok(())
    }

    /// Those of the files just written that are to be downloaded, and that
    /// were here in full: they have another version now, or their content
    /// could not follow them.
    pub(super) fn to_download(&self, steps: &[Move], left: &[Vec<u8>]) -> Vec<PathBuf> {
        let entries = steps.iter().flat_map(|step| [&step.before, &step.after]);
        let ids = entries.flatten().map(|entry| entry.id.as_str());
        let pointers = self.pointers(ids).unwrap_or_default();
        // What is kept, even as an empty file, was in the folder.
        let was_kept = |pointer: &Pointer| self.stored(pointer).is_file();
        let is_new = |step: &&Move| {
            let Some(after) = step.after.as_ref().and_then(|e| pointers.get(&e.id)) else {
                return false;
            };
            let was_here = step.before.as_ref().is_some_and(|before| {
                let pointer = pointers.get(&before.id);
                pointer.map_or(before.mode.is_file(), was_kept)
            });
            let place = self.folder().join(told(&step.path));
            let is_text = || std::fs::metadata(place).is_ok_and(|meta| meta.len() < 1024);
            (was_here || was_kept(after)) && !left.contains(&step.path) && is_text()
        };
        let new = steps.iter().filter(is_new);
        new.map(|step| told(&step.path)).collect()
    }

    /// Lets go of the contents that are kept, once nothing is being brought
    /// in: they came from the host. One that files still stand for, and that is
    /// nowhere else in the folder, takes its place first.
    pub(in crate::online) fn sweep_store(&self) {
        let store = self.store();
        if std::fs::symlink_metadata(&store).is_err_and(|e| is_absent(&e)) {
            return;
        }
        let index = self.index().unwrap_or_default();
        let ids = index.values().map(|entry| entry.id.as_str());
        let mut pointers = self.pointers(ids).unwrap_or_default();
        pointers.retain(|_, one| self.is_kept(one));
        let mut wait: BTreeMap<&str, Vec<&Vec<u8>>> = BTreeMap::new();
        let mut here: HashSet<&str> = HashSet::new();
        for (path, entry) in &index {
            if let Some(pointer) = pointers.get(&entry.id) {
                let there = std::fs::symlink_metadata(self.folder().join(told(path)));
                if there.is_ok_and(|meta| meta.is_file() && meta.len() == pointer.size()) {
                    here.insert(pointer.oid());
                }
                wait.entry(pointer.oid()).or_default().push(path);
            }
        }
        let mut back = Vec::new();
        for (_, paths) in wait.into_iter().filter(|(oid, _)| !here.contains(oid)) {
            for (n, path) in paths.iter().enumerate() {
                back.extend(self.put_back_large(path, n + 1 < paths.len()));
            }
        }
        self.mark_here(back);
        let _ = delete_folder(&store);
    }

    /// Has Git know as unchanged some files whose content is that of their
    /// pointer, when the index of the person has this one. Else it would read
    /// them again each time. Nothing is said when it cannot be: Git would tell
    /// them as changed, and VYRON looks for itself.
    pub(in crate::online) fn mark_here(&self, mut marks: Vec<Mark>) {
        let git = self.git_dir();
        // Held by another Git, or by the taking in that asks what changed.
        let is_held = || {
            let names = ["index.lock", super::clash::OWN_LOCK];
            names.iter().any(|name| {
                !std::fs::symlink_metadata(git.join(name)).is_err_and(|e| is_absent(&e))
            })
        };
        if marks.is_empty() || self.looks || is_held() {
            return;
        }
        let mark = |lock: IndexLock| -> Result<(), Fault> {
            let index = self.review_index();
            super::clash::copy_index(&git.join("index"), &index.0)?;
            // It can be another one since the files were looked at.
            let out = self.on_index(&index.0, &["ls-files", "-s", "-z"], b"")?;
            let entries = read_index(&out).filter(|(stage, _, _)| *stage == 0);
            let ids: HashMap<&[u8], String> = entries.map(|(_, p, e)| (p, e.id)).collect();
            let wanted = marks.iter().filter_map(|mark| ids.get(&mark.path[..]));
            let pointers = self.pointers(wanted.map(String::as_str))?;
            marks.retain(|mark| {
                let id = ids.get(&mark.path[..]);
                id.and_then(|id| pointers.get(id)) == Some(&mark.pointer)
            });
            let asked = marks.len();
            if self.mark_unmoved(&index.0, marks)?.len() == asked {
                return Ok(());
            }
            lock.put(&index.0)
        };
        let _ = self.lock_index().and_then(mark);
    }

    /// Marks in an index the files that are still as they were when they were
    /// looked at, and returns the others. One written meanwhile would be taken
    /// for its pointer from then on, whatever it holds: nothing would ever tell
    /// that the person changed it.
    fn mark_unmoved(&self, index: &Path, mut marks: Vec<Mark>) -> Result<Vec<Vec<u8>>, Fault> {
        let mut moved = Vec::new();
        if marks.is_empty() {
            return Ok(moved);
        }
        self.tell(MARKING);
        let mut drop_moved = |marks: &mut Vec<Mark>| {
            let before = marks.len();
            marks.retain(|mark| {
                let now = std::fs::symlink_metadata(self.folder().join(told(&mark.path)));
                let still = now.is_ok_and(|now| Stamp::of(&now) == mark.stamp);
                if !still {
                    moved.push(mark.path.clone());
                }
                still
            });
            marks.len() < before
        };
        drop_moved(&mut marks);
        while !marks.is_empty() {
            // On another index: this one never has a mark that is not sure.
            let new = self.review_index();
            super::clash::copy_index(index, &new.0)?;
            let paths: Vec<Vec<u8>> = marks.iter().map(|mark| mark.path.clone()).collect();
            self.mark_whole(&new.0, &self.folder(), &paths)?;
            // Git took the size and the date they have now: looked at after
            // it, they are those of the content that was read.
            if !drop_moved(&mut marks) {
                rename(&new.0, index)?;
                break;
            }
        }
        Ok(moved)
    }

    /// The same in an index just made of the version `tree`, that knows
    /// nothing of the disk: Git would read each of them, whole. The old index
    /// tells which did not change.
    pub(super) fn mark_large(&self, index: &Path, tree: &Tree) -> Result<(), Fault> {
        let files = tree.iter().filter(|(_, entry)| entry.mode.is_file());
        let pointers = self.pointers(files.clone().map(|(_, e)| e.id.as_str()))?;
        if pointers.is_empty() {
            return Ok(());
        }
        let mut listed = Listed::new(self.names()?);
        let mut there = Vec::new();
        for (path, entry) in files {
            let Some(pointer) = pointers.get(&entry.id) else {
                continue;
            };
            let Some(meta) = self.stand(path, true, &mut listed)? else {
                continue;
            };
            let place = self.folder().join(told(path));
            if self.whole_at(entry, &place)?.is_some() {
                let settled = is_settled(&meta);
                there.push((path, entry, pointer, place, meta, settled));
            }
        }
        // Asked once their dates are known: one written since then has another.
        let old = self.index()?;
        let mut unsure = self.differ_in(&self.git_dir().join("index"))?;
        unsure.extend(self.marks(&HashSet::new())?.into_iter().flatten());
        let (mut whole, mut others) = (Vec::new(), Vec::new());
        for (path, entry, pointer, place, meta, settled) in there {
            let known = old.get(path).is_some_and(|e| e.id == entry.id) && !unsure.contains(path);
            // One that cannot be read is as Git says.
            let held = || self.large_at(&place, &meta, [&entry.id], &pointers);
            if settled && (known || matches!(held(), Ok(Some(Held::Whole(_))))) {
                whole.push(Mark {
                    path: path.clone(),
                    pointer: pointer.clone(),
                    stamp: Stamp::of(&meta),
                });
            } else {
                others.push(path.clone());
            }
        }
        let asked: Vec<Vec<u8>> = whole.iter().map(|mark| mark.path.clone()).collect();
        others.extend(self.mark_unmoved(index, whole).unwrap_or(asked));
        self.mark_changed(index, tree, &others)
    }

    /// Has an index just made tell at once that some large files are not as it
    /// has them. It knows no size for them, and Git would read them whole each
    /// time to find out.
    ///
    /// They are given the size and the date of a file of one byte, in a folder
    /// that goes away. No change is hidden: a file that would have all this is
    /// read.
    pub(super) fn mark_changed(
        &self,
        index: &Path,
        tree: &Tree,
        paths: &[Vec<u8>],
    ) -> Result<(), Fault> {
        if paths.is_empty() {
            return Ok(());
        }
        let work = self.work()?;
        let date = SystemTime::now() - Duration::from_secs(24 * 3600);
        for path in paths {
            let place = work.0.join(super::on_disk(path)?);
            if let Some(folder) = place.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(&place, b"?")?;
            // Its right to run is that of the index.
            if tree.get(path).is_some_and(|e| e.mode == Mode::Executable) {
                let_run(&place)?;
            }
            let file = std::fs::File::options().write(true).open(&place)?;
            file.set_modified(date)?;
        }
        self.mark_whole(index, &work.0, paths)
    }

    /// Those of some files that a version has as large ones, and that are here
    /// in full, or are something else of the person.
    pub(super) fn not_texts<'a>(
        &self,
        tree: &Tree,
        paths: impl Iterator<Item = &'a Vec<u8>>,
    ) -> Result<Vec<Vec<u8>>, Fault> {
        let mut found = Vec::new();
        for path in paths {
            if let Some(entry) = tree.get(path)
                && self
                    .whole_at(entry, &self.folder().join(told(path)))?
                    .is_some()
            {
                found.push(path.clone());
            }
        }
        Ok(found)
    }
}

/// Gives a file the right to run.
#[cfg(unix)]
fn let_run(place: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(place, std::fs::Permissions::from_mode(0o755))
}

/// Windows has no such right: Git goes by its index there.
#[cfg(not(unix))]
fn let_run(_place: &Path) -> std::io::Result<()> {
    Ok(())
}
