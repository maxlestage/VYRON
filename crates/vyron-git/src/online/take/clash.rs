//! What is left to settle once the changes of others are here.
//!
//! The conflicts are where Git keeps them, in the index: a command that
//! settles one settles it here too. A text is settled by itself once it is
//! saved without the marks. The others wait for the person to choose: one
//! more letter saved is not a choice.

use super::{ARRIVING, Clash, ClashKind, Disk, Edits, Listed, Move, Seen, Torn, aside_ref};
use crate::Change;
use crate::online::copy::{
    Changed, Copy, Entry, LISTING, Mode, delete_folder, mode_of, read_marks, spelled, to_git,
};
use crate::online::lfs::{Held, is_big};
use crate::online::publish::Review;
use crate::online::{Fault, Sides, Why};
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// The version of a file the person keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Theirs, as it is now.
    Mine,
    /// The one online.
    Online,
}

/// The conflicts of an index: before, mine, online.
type Stages = BTreeMap<Vec<u8>, [Option<Entry>; 3]>;

impl Copy {
    /// What is left to settle after a taking in, in the order of the paths.
    /// The texts saved without the marks are settled first, and are not in
    /// it. Refused, as a review, while something is not finished here.
    pub fn clashes(&self) -> Result<Vec<Clash>, Fault> {
        self.idle()?;
        self.head()?;
        let mut torn = self.unsettled()?;
        let done = self.without_marks(&torn)?;
        // Another Git can be using the index: then it is for the next time.
        if !done.is_empty()
            && self
                .lock_index()
                .and_then(|l| self.mark_settled(l, &done))
                .is_ok()
        {
            torn.retain(|one| !done.contains_key(&one.path));
        }
        let clash = |one: Torn| Clash {
            path: super::told(&one.path),
            kind: one.kind,
        };
        Ok(torn.into_iter().map(clash).collect())
    }

    /// Settles a file: the person chose. One that is replaced or deleted, and
    /// that is not aside yet, is put there first.
    /// [`Fault::Changed`] when there is nothing to settle there any more.
    pub fn choose(&mut self, path: &Path, side: Side) -> Result<(), Fault> {
        self.idle()?;
        self.head()?;
        let (Some(settling), Some(path)) = (self.meta.settling.clone(), to_git(path)) else {
            return Err(Fault::Changed);
        };
        let torn = self.unsettled()?;
        let Some(one) = torn.into_iter().find(|t| t.path == path) else {
            return Err(Fault::Changed);
        };
        // Held to the end: were it held by another, nothing would be done.
        let lock = self.lock_index()?;
        let kept = self.tree(&aside_ref(settling.aside))?.remove(&path);
        let left = self.tree(&settling.result)?.remove(&path);
        // What VYRON wrote, to the byte: another program can have been faster.
        let wrote = self.tree(super::LEFT).unwrap_or_default().remove(&path);
        let [first, mine, online] = one.stages;
        // The gigabytes of a large file are copied nowhere: when nobody else
        // has them, the person has to put them elsewhere first.
        let of_host: Vec<&str> = [&first, &online]
            .into_iter()
            .flatten()
            .map(|entry| entry.id.as_str())
            .collect();
        let only_here = |held: &Held| match held {
            Held::Own => true,
            Held::Whole(id) => side == Side::Online && !of_host.contains(&id.as_str()),
        };
        if self
            .held_at(&self.versions_of(std::slice::from_ref(&path))?)?
            .values()
            .any(only_here)
        {
            return Err(Fault::Both(super::told(&path)));
        }
        // What is to be on the disk, if it is not what is there; and what the
        // project has then.
        let (after, wanted) = match (side, one.kind) {
            (Side::Mine, ClashKind::Lines) => {
                let project = format!("{}^", aside_ref(settling.aside));
                // To the byte, unless that copy is of a later version.
                let same = self.tree(&project)?.get(&path) == mine.as_ref();
                let bytes = match (kept.clone().filter(|_| same), &mine) {
                    (None, Some(mine)) => Some(self.written_alone(&path, mine)?),
                    (kept, _) => kept,
                };
                (Some(bytes), mine)
            }
            (Side::Mine, ClashKind::DeletedHere) => (Some(None), None),
            (Side::Mine, ClashKind::TakenOut) => (None, None),
            (Side::Mine, _) => {
                let mode = left.as_ref().or(mine.as_ref()).map(|e| e.mode);
                let now = self.as_kept(&[(path.clone(), mode)])?.remove(&path);
                (None, now)
            }
            (Side::Online, _) => {
                let bytes = online.as_ref().map(|e| self.written_alone(&path, e));
                (Some(bytes.transpose()?), online)
            }
        };
        if let Some(after) = after {
            let seen = self.scan(std::slice::from_ref(&path), false)?.pop();
            let before = match &seen {
                Some(Seen::There(now, _)) => Some(now.clone()),
                Some(Seen::Nothing) => None,
                _ => return Err(Fault::InTheWay(super::told(&path))),
            };
            if let Some(now) = before.as_ref().filter(|now| after.as_ref() != Some(now)) {
                let mut known = kept.iter().chain(&wrote).chain(&after);
                if !known.any(|e| e.id == now.id) {
                    self.aside_first(std::slice::from_ref(&path))?;
                }
            }
            let step = [Move {
                path: path.clone(),
                before,
                after,
            }];
            self.ready(&step, |_| true)?;
            let done = self.write_files(&step, true, &mut |_| true);
            let _ = delete_folder(&self.git_dir().join(ARRIVING));
            self.sweep_store();
            // Another program just wrote it: it stays as it is.
            if !done?.is_empty() {
                return Err(Fault::Changed);
            }
        }
        // Git ignored it, or was told to not look at it: it leaves only if the
        // person says so.
        let hidden = || self.hidden_in(&aside_ref(settling.aside));
        let unseen = one.kind == ClashKind::Ignored
            || one.kind == ClashKind::DeletedOnline && hidden()?.contains_key(&path);
        if side == Side::Mine && unseen {
            let old = self.meta.clone();
            self.meta.unticked.insert(spelled(&path));
            if let Err(fault) = self.save() {
                self.meta = old;
                return Err(fault);
            }
        }
        self.mark_settled(lock, &Edits::from([(path, wanted)]))
    }

    /// The conflicts of the index of the person.
    pub(in crate::online) fn stages(&self) -> Result<Stages, Fault> {
        let mut stages = Stages::new();
        for (_, stage, path, entry) in read_marks(&self.ask(&LISTING)?) {
            if stage == 0 {
                continue;
            }
            let one = stages.entry(path.to_vec()).or_default();
            if let Some(place) = usize::from(stage)
                .checked_sub(1)
                .and_then(|n| one.get_mut(n))
            {
                *place = Some(entry);
            }
        }
        Ok(stages)
    }

    /// Refuses while a file is in conflict.
    pub(in crate::online) fn all_settled(&self) -> Result<(), Fault> {
        match self.stages()?.into_keys().next() {
            Some(path) => Err(Fault::Blocked(super::told(&path), Why::Conflict)),
            None => Ok(()),
        }
    }

    /// Refuses a review where a file still has marks: `git reset` forgets the
    /// conflicts, and leaves them in the files.
    pub(in crate::online) fn no_marks(&self, review: &Review) -> Result<(), Fault> {
        let Some(settling) = &self.meta.settling else {
            return Ok(());
        };
        let past = review.past().iter().flat_map(|p| &p.files);
        let files = review.files().iter().chain(review.earlier()).chain(past);
        let files = files.filter(|f| f.mode.is_file());
        let files: Vec<(&Changed, &str)> = files
            .filter_map(|f| Some((f, f.after.as_deref()?)))
            .collect();
        let marked = self.marked(files.iter().map(|(_, id)| *id), &settling.sides)?;
        match files.iter().find(|(_, id)| marked.contains(*id)) {
            Some((file, _)) => Err(Fault::Blocked(file.path.clone(), Why::Conflict)),
            None => Ok(()),
        }
    }

    /// The conflicts the last taking in left, whatever is in the files now.
    pub(super) fn unsettled(&self) -> Result<Vec<Torn>, Fault> {
        let Some(settling) = &self.meta.settling else {
            return Ok(Vec::new());
        };
        let mut stages = self.stages()?;
        if stages.is_empty() {
            return Ok(Vec::new());
        }
        // Those of another command, a stash that does not fit for one, are not
        // between the person and the version online: Git tells of them, and
        // VYRON has no side to give them.
        let online = self.tree(super::BASE)?;
        stages.retain(|path, [_, _, theirs]| online.get(path) == theirs.as_ref());
        let strays = self.strays_of(settling.aside);
        let left = self.tree(&settling.result)?;
        let texts = stages.keys().filter_map(|path| left.get(path));
        let texts = texts.filter(|e| e.mode.is_file()).map(|e| e.id.as_str());
        let marked = self.marked(texts, &settling.sides)?;
        let mut listed = Listed::new(self.names()?);
        let mut torn = Vec::new();
        for (path, stages) in stages {
            let there = self.stand(&path, true, &mut listed)?;
            let kind = if there.is_none_or(|meta| meta.is_dir()) {
                ClashKind::DeletedHere
            } else if strays.contains(&path) {
                if stages[0].is_some() {
                    ClashKind::TakenOut
                } else {
                    ClashKind::Ignored
                }
            } else {
                match &stages {
                    [Some(_), Some(_), None] => ClashKind::DeletedOnline,
                    [Some(_), None, Some(_)] => ClashKind::DeletedHere,
                    _ if left.get(&path).is_some_and(|e| marked.contains(&e.id)) => {
                        ClashKind::Lines
                    }
                    _ => ClashKind::Whole,
                }
            };
            torn.push(Torn { path, kind, stages });
        }
        Ok(torn)
    }

    /// The files of the person that Git did not follow, in the work put aside
    /// `number`. None when it is not there any more.
    pub(super) fn strays_of(&self, number: u32) -> HashSet<Vec<u8>> {
        let aside = aside_ref(number);
        let moves = self.moves(&format!("{aside}^"), &aside).unwrap_or_default();
        let new = moves.into_iter().filter(|(_, (was, _))| was.is_none());
        new.map(|(path, _)| path).collect()
    }

    /// Among the texts to settle, those that have no mark left, and what the
    /// project has then.
    fn without_marks(&self, torn: &[Torn]) -> Result<Edits, Fault> {
        let texts = torn.iter().filter(|one| one.kind == ClashKind::Lines);
        let texts: Vec<&Vec<u8>> = texts.map(|one| &one.path).collect();
        let (Some(settling), false) = (&self.meta.settling, texts.is_empty()) else {
            return Ok(Edits::new());
        };
        let left = self.tree(&settling.result)?;
        let asked = |path: &Vec<u8>| (path.clone(), left.get(path).map(|e| e.mode));
        let asked: Vec<(Vec<u8>, Option<Mode>)> = texts.into_iter().map(asked).collect();
        // The marks are looked for in what Git keeps: on the disk, a file can
        // be in an encoding where no line begins with them. One that is not in
        // its encoding any more stays to settle.
        let kept = self.as_kept_each(&asked);
        let marked = self.marked(kept.values().map(|e| e.id.as_str()), &settling.sides)?;
        let clean = kept.into_iter().filter(|(_, e)| !marked.contains(&e.id));
        Ok(clean.map(|(path, entry)| (path, Some(entry))).collect())
    }

    /// The same as [`Copy::as_kept`], without those Git cannot keep: one that
    /// is not in its encoding stops all the others. It is looked for by halves:
    /// in a large project, each call takes long whatever it is asked.
    pub(in crate::online) fn as_kept_each(
        &self,
        files: &[(Vec<u8>, Option<Mode>)],
    ) -> BTreeMap<Vec<u8>, Entry> {
        by_halves(files, |some| self.as_kept(some).ok())
            .into_iter()
            .flatten()
            .collect()
    }

    /// What Git keeps of some files as they are on the disk now, ignored or
    /// not. With each, the kind of file it had: for a disk that does not tell
    /// the right to run, or that holds no link.
    pub(in crate::online) fn as_kept(
        &self,
        files: &[(Vec<u8>, Option<Mode>)],
    ) -> Result<BTreeMap<Vec<u8>, Entry>, Fault> {
        let disk = self.disk()?;
        let mut listed = Listed::new(self.names()?);
        let mut list = Vec::new();
        for (path, had) in files {
            let Some(meta) = self.stand(path, true, &mut listed)? else {
                continue;
            };
            if meta.is_dir() {
                continue;
            }
            list.push(Changed {
                path: super::on_disk(path)?,
                change: Change::Modified,
                mode: disk.kind(mode_of(&meta), *had),
                binary: false,
                blocked: None,
                before: None,
                after: None,
                before_size: None,
                after_size: None,
            });
        }
        let (tree, own) = self.snapshot_apart(&self.review_index().0, "HEAD", &list)?;
        let mut tree = self.tree(&tree)?;
        // Git keeps nothing of a large file the person changed.
        tree.retain(|path, _| !own.contains(path));
        let mut kept = BTreeMap::new();
        for (path, _) in files {
            if let Some(entry) = tree.remove(path) {
                kept.insert(path.clone(), entry);
            }
        }
        Ok(kept)
    }

    /// The bytes that one content has once on the disk, by the rules that are
    /// in the folder now.
    fn written_alone(&self, path: &[u8], entry: &Entry) -> Result<Entry, Fault> {
        if !entry.mode.is_file() {
            return Ok(entry.clone());
        }
        let tree = self.with_rules()?;
        let edits = Edits::from([(path.to_vec(), Some(entry.clone()))]);
        let tree = self.tree_with(Some(&tree), &edits)?;
        let bytes = self.as_written(&tree, &[path.to_vec()])?.pop();
        Ok(Entry {
            mode: entry.mode,
            id: bytes.map_or_else(|| entry.id.clone(), |(_, id)| id),
        })
    }

    /// The version the copy is at, with the rules that are in the folder now.
    pub(super) fn with_rules(&self) -> Result<String, Fault> {
        let mut rules = self.changed()?;
        rules.retain(|c| c.path.file_name().is_some_and(|n| n == ".gitattributes"));
        let rules = super::plain(&rules).0;
        self.snapshot(&self.review_index().0, "HEAD", &rules)
    }

    /// Has the index tell of these files as of any other: what the branch
    /// has, and what is in the project where the disk cannot tell it, for one
    /// that Git ignores or that was taken out. All at once.
    fn mark_settled(&self, lock: IndexLock, wanted: &Edits) -> Result<(), Fault> {
        let index = self.review_index();
        copy_index(&self.git_dir().join("index"), &index.0)?;
        let head = self.tree("HEAD")?;
        let put = |edits: &mut dyn Iterator<Item = (&Vec<u8>, Option<&Entry>)>| {
            let nothing = "0".repeat(self.zeros()?);
            let mut lines = Vec::new();
            for (path, entry) in edits {
                lines.extend(format!("0 {nothing} 0\t").as_bytes());
                lines.extend(path);
                lines.push(0);
                if let Some(entry) = entry {
                    entry.write(0, path, &mut lines);
                }
            }
            self.on_index(&index.0, &["update-index", "-z", "--index-info"], &lines)?;
            // It says no when a file is changed: only the dates matter.
            let _ = self.on_index(&index.0, &["update-index", "-q", "--refresh"], b"");
            Ok::<(), Fault>(())
        };
        put(&mut wanted.keys().map(|path| (path, head.get(path))))?;
        // It is only slower if it fails.
        let large = self.not_texts(&head, wanted.keys());
        let _ = large.and_then(|paths| self.mark_changed(&index.0, &head, &paths));
        let mut changes = self.changed_in(Some(&index.0))?;
        changes.retain(|c| to_git(&c.path).is_some_and(|path| wanted.contains_key(&path)));
        let seen = self.snapshot(&self.review_index().0, "HEAD", &changes)?;
        let seen = self.tree(&seen)?;
        let other = wanted.iter().map(|(path, entry)| (path, entry.as_ref()));
        put(&mut other.filter(|(path, entry)| seen.get(*path) != *entry))?;
        if let Some(settling) = &self.meta.settling {
            // The person hid what they change in it: it is so again.
            let aside = aside_ref(settling.aside);
            let hidden = self.hidden_in(&aside)?;
            self.mark_again(&index.0, &aside, |path| {
                wanted.contains_key(path) && hidden.contains_key(path)
            })?;
        }
        self.step()?;
        lock.put(&index.0)
    }

    /// Changes the index of the person, all at once, its lock being held.
    pub(super) fn change_index(
        &self,
        lock: IndexLock,
        change: impl FnOnce(&Path) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        let index = self.review_index();
        copy_index(&self.git_dir().join("index"), &index.0)?;
        change(&index.0)?;
        // It says no when a file is changed: only the dates matter.
        let _ = self.on_index(&index.0, &["update-index", "-q", "--refresh"], b"");
        lock.put(&index.0)
    }

    /// Refuses while something the last taking in left is to settle: a file in
    /// conflict, or one that still has the marks. For what ends the undoing:
    /// nobody looks for them after it.
    pub(super) fn nothing_to_settle(&self) -> Result<(), Fault> {
        let Some(settling) = &self.meta.settling else {
            return self.all_settled();
        };
        self.clashes()?;
        self.all_settled()?;
        let changes = self.changed()?.into_iter();
        let files = changes.filter(|c| c.change != Change::Deleted && c.mode.is_file());
        // Nobody writes such marks in gigabytes.
        let files = files.filter(|c| !is_big(c, &self.folder().join(&c.path)));
        let files: Vec<_> = files
            .filter_map(|c| Some((to_git(&c.path)?, Some(c.mode))))
            .collect();
        let mut files = self.as_kept_each(&files);
        // And in the commits made by hand.
        for (path, (_, is)) in self.moves(super::BASE, "HEAD")? {
            if let Some(is) = is.filter(|e| e.mode.is_file()) {
                files.entry(path).or_insert(is);
            }
        }
        // One that is not here was not written here.
        let lacks = self.lacks(files.values().map(|e| e.id.as_str()))?;
        files.retain(|_, e| !lacks.contains(&e.id));
        let marked = self.marked(files.values().map(|e| e.id.as_str()), &settling.sides)?;
        match files.iter().find(|(_, e)| marked.contains(&e.id)) {
            Some((path, _)) => Err(Fault::Blocked(super::told(path), Why::Conflict)),
            None => Ok(()),
        }
    }

    /// Those of these contents where a line begins with a mark of a conflict,
    /// with its name. The bare marks are not enough: `=======` underlines
    /// titles in many texts.
    fn marked<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
        sides: &Sides,
    ) -> Result<HashSet<String>, Fault> {
        let ids: HashSet<&str> = ids.collect();
        if ids.is_empty() {
            return Ok(HashSet::new());
        }
        let marks = [
            format!("<<<<<<< {}", sides.mine),
            format!("||||||| {}", sides.before),
            format!(">>>>>>> {}", sides.online),
        ];
        let mut c = self.git();
        c.args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().map_err(|e| Fault::NoGit(e.to_string()))?;
        let done = match (child.stdin.take(), child.stdout.take()) {
            (Some(mut ask), Some(answer)) => {
                let mut answer = BufReader::new(answer);
                let mut found = HashSet::new();
                ids.into_iter()
                    .try_for_each(|id| {
                        // One at a time: neither waits for the other.
                        ask.write_all(format!("{id}\n").as_bytes())?;
                        ask.flush()?;
                        let size = super::blob_size(&mut answer)?;
                        if has_mark(&mut answer.by_ref().take(size), &marks)? {
                            found.insert(id.to_owned());
                        }
                        // The end of the answer.
                        Ok(answer.read_exact(&mut [0])?)
                    })
                    .map(|()| found)
            }
            _ => Err(Fault::Gone),
        };
        if done.is_err() {
            let _ = child.kill();
        }
        let _ = child.wait();
        done
    }

    /// Takes the lock of the index, as any Git does.
    pub(super) fn lock_index(&self) -> Result<IndexLock, Fault> {
        self.free_index();
        let git = self.git_dir();
        let (lock, own) = (git.join("index.lock"), git.join(OWN_LOCK));
        let mut file = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&own)?;
        file.write_all(OWN_WORD)?;
        drop(file);
        let taken = |e: std::io::Error| {
            let _ = std::fs::remove_file(&own);
            // In the words of Git.
            Fault::Git(format!("Unable to create '{}': {e}", lock.display()))
        };
        // A second name for the same file: were VYRON killed now, it would
        // know that lock for its own. Not every disk can.
        match std::fs::hard_link(&own, &lock) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken(e)),
            Err(_) => {
                let mut open = std::fs::File::options();
                let made = open.write(true).create_new(true).open(&lock);
                made.and_then(|mut f| f.write_all(OWN_WORD))
                    .map_err(taken)?;
            }
        }
        Ok(IndexLock { git, filled: false })
    }

    /// Takes away the lock that a VYRON killed in the middle left, never that
    /// of another program.
    pub(super) fn free_index(&self) {
        let git = self.git_dir();
        let (lock, own) = (git.join("index.lock"), git.join(OWN_LOCK));
        if let (Ok(a), Ok(b)) = (std::fs::read(&lock), std::fs::read(&own))
            && a == b
            // Killed before it wrote it, VYRON had no lock yet; and that of
            // another Git is empty at first.
            && !a.is_empty()
        {
            let _ = std::fs::remove_file(&lock);
        }
        let _ = std::fs::remove_file(&own);
    }
}

/// The second name of the lock of VYRON.
pub(super) const OWN_LOCK: &str = "arriving-lock";
/// What is in it, until the new index is.
const OWN_WORD: &[u8] = b"VYRON\n";

/// The index is being changed: no other Git changes it meanwhile, nor makes
/// a commit.
pub(super) struct IndexLock {
    git: PathBuf,
    /// The new index is in it, that has no name yet.
    filled: bool,
}

impl IndexLock {
    /// Puts the index `new` in place of that of the person, as Git does.
    pub(super) fn put(mut self, new: &Path) -> Result<(), Fault> {
        let lock = self.git.join("index.lock");
        let bytes = std::fs::read(new)?;
        let date = std::fs::metadata(new)?.modified()?;
        // Another program can have made it its own since.
        if !self.is_ours() {
            return Err(Fault::Git("another program uses the index".into()));
        }
        self.filled = true;
        // Not made again: it keeps its second name until it has its place.
        let mut file = std::fs::File::options()
            .write(true)
            .truncate(true)
            .open(&lock)?;
        file.write_all(&bytes)?;
        // Git looks again at the files as recent as its index.
        file.set_modified(date)?;
        file.sync_all()?;
        drop(file);
        crate::online::copy::rename(&lock, &self.git.join("index"))?;
        // Gone with its new name: the next one is that of another Git.
        self.filled = false;
        Ok(())
    }

    /// Whether the file is still the one VYRON made.
    fn is_ours(&self) -> bool {
        std::fs::read(self.git.join("index.lock")).is_ok_and(|word| word == OWN_WORD)
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        if self.filled || self.is_ours() {
            let _ = std::fs::remove_file(self.git.join("index.lock"));
        }
        let _ = std::fs::remove_file(self.git.join(OWN_LOCK));
    }
}

impl Disk {
    /// The kind of a file that the disk says to be `now` and that was `had`.
    fn kind(self, now: Mode, had: Option<Mode>) -> Mode {
        match had {
            Some(had) if now.is_file() && had.is_file() && !self.programs => had,
            Some(Mode::Link) if now.is_file() && !self.links => Mode::Link,
            // On such a disk, all the files can look like programs.
            _ if now == Mode::Executable && !self.programs => Mode::File,
            _ => now,
        }
    }
}

/// Copies an index to work on, with its date: Git looks again at the files as
/// recent as it.
pub(super) fn copy_index(from: &Path, to: &Path) -> Result<(), Fault> {
    let date = std::fs::metadata(from)?.modified()?;
    std::fs::write(to, std::fs::read(from)?)?;
    let file = std::fs::File::options().write(true).open(to)?;
    Ok(file.set_modified(date)?)
}

/// What `ask` gives for all of `list`, or for each part of it that it can
/// answer: one alone that it cannot is left out.
fn by_halves<T, R>(list: &[T], mut ask: impl FnMut(&[T]) -> Option<R>) -> Vec<R> {
    let mut found = Vec::new();
    let mut left = vec![list];
    while let Some(some) = left.pop().filter(|some| !some.is_empty()) {
        match ask(some) {
            Some(answer) => found.push(answer),
            None if some.len() > 1 => {
                let (first, second) = some.split_at(some.len() / 2);
                left.extend([second, first]);
            }
            None => {}
        }
    }
    found
}

/// Whether a line begins with one of `marks`. It reads to the end, and keeps
/// no more than the beginning of a line.
fn has_mark(text: &mut impl BufRead, marks: &[String]) -> std::io::Result<bool> {
    let most = marks.iter().map(String::len).max().unwrap_or(0);
    let mut found = false;
    let mut start: Vec<u8> = Vec::with_capacity(most);
    loop {
        let part = text.fill_buf()?;
        if part.is_empty() {
            return Ok(found);
        }
        let read = part.len();
        if found {
            text.consume(read);
            continue;
        }
        for piece in part.split_inclusive(|b| *b == b'\n') {
            let room = most.saturating_sub(start.len()).min(piece.len());
            start.extend(&piece[..room]);
            found |= marks.iter().any(|m| start.starts_with(m.as_bytes()));
            if piece.ends_with(b"\n") {
                start.clear();
            }
        }
        text.consume(read);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn those_that_cannot_be_are_found_by_halves() {
        let ask = |bad: &[u32]| {
            let list: Vec<u32> = (0..1000).collect();
            let mut asked = 0;
            let found = by_halves(&list, |some| {
                asked += 1;
                (!some.iter().any(|n| bad.contains(n))).then(|| some.to_vec())
            });
            let found = found.concat();
            assert_eq!(found.len(), 1000 - bad.len());
            assert!(found.is_sorted() && !found.iter().any(|n| bad.contains(n)));
            asked
        };
        assert_eq!(ask(&[]), 1);
        // Not a thousand times.
        assert!(ask(&[317]) <= 21);
        assert!(ask(&[0, 999]) <= 41);
        assert_eq!(by_halves(&[] as &[u32], |_| Some(())), []);
        assert_eq!(by_halves(&[1], |_| None::<()>), []);
    }
}
