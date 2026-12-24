//! Bringing the files of a light copy that are away: a folder, some files, or
//! all of them.
//!
//! The order is what keeps a file that was only cut in its way from passing
//! for one the person deleted:
//!
//! 1. the contents are downloaded: nothing else changed yet;
//! 2. what was asked for is written down. The files still have their mark, and
//!    nothing of them can be published;
//! 3. the list of these files is written too: a mark that the person put on
//!    another one is not ours to take away;
//! 4. each file is made whole beside the folder, then put in its place, and
//!    only where there is nothing;
//! 5. then alone its mark goes.
//!
//! Stopped between the last two, a file is here with its mark, and as the
//! project has it: [`Copy::resume`] ends it without a word.
//!
//! What something wrote at the place of an away file is never touched. Its
//! mark goes only when the person asks for that very file: they see both
//! versions from then on, and it is a change as any other.

use super::clash::IndexLock;
use super::{ARRIVING, Copy, Entry, Mode, Move, Tree, clashes_with, told};
use crate::online::copy::{Room, delete_folder, ended, needs_room, spelled, to_git};
use crate::online::parts::{Ids, NOT_HERE, Parts, of_host};
use crate::online::{Access, Fault, OnProgress, Progress, Step};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

/// How many files are written before their marks go: a stop loses no more than
/// the time these took.
const BATCH: usize = 2_000;

/// What the person asks for, relative to the opened folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// A folder, with all that is in it, now and later.
    Folder(PathBuf),
    /// Some files, each for itself. Where something else wrote one, the
    /// version online comes in Git alone, to compare both.
    Files(Vec<PathBuf>),
}

/// What was brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Brought {
    /// The files written here.
    pub files: Vec<PathBuf>,
    /// What was there already, at the place of a file or on its way: it was
    /// not touched.
    pub kept: Vec<PathBuf>,
    /// The files this disk cannot hold beside the others: they are still only
    /// online.
    pub not_held: Vec<PathBuf>,
}

/// The same as [`Wanted`], as Git writes it.
#[derive(Debug, Default)]
struct Asked {
    all: bool,
    folders: HashSet<Vec<u8>>,
    files: HashSet<Vec<u8>>,
}

impl Asked {
    fn of(wanted: &[Wanted]) -> Result<Asked, Fault> {
        let raw = |path: &PathBuf| to_git(path).ok_or_else(|| Fault::BadName(path.clone()));
        let mut asked = Asked::default();
        for one in wanted {
            match one {
                Wanted::Folder(folder) => {
                    asked.folders.insert(raw(folder)?);
                }
                Wanted::Files(files) => {
                    for file in files {
                        asked.files.insert(raw(file)?);
                    }
                }
            }
        }
        Ok(asked)
    }

    fn has(&self, path: &[u8]) -> bool {
        self.is_named(path) || super::above(path).any(|f| self.folders.contains(f))
    }

    /// Whether this very file was asked for.
    fn is_named(&self, path: &[u8]) -> bool {
        self.all || self.files.contains(path)
    }
}

/// What there is to bring.
#[derive(Debug, Default)]
struct Plan {
    /// The files asked for that never were on this computer, as the project
    /// has them.
    files: Tree,
    /// Those of them that lost their mark by a command, with what the index
    /// is to have: they would pass for files the person deleted.
    unmarked: Tree,
    /// Those that are not as the host has them: a commit made by hand.
    redone: HashSet<Vec<u8>>,
    /// The contents they need.
    ids: Ids,
}

impl Copy {
    /// Downloads the contents of some files that are away, and changes nothing
    /// else: [`Copy::bring`] is quick after it. For the copy to be looked at
    /// meanwhile. What `bring` would refuse is refused here, before the wait.
    pub fn download(
        &self,
        wanted: &[Wanted],
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        if !self.is_light() {
            return Ok(());
        }
        self.download_asked(&Asked::of(wanted)?, access, on)
    }

    /// The same for everything: [`Copy::bring_all`] is quick after it.
    pub fn download_all(&self, access: &Access, on: OnProgress) -> Result<(), Fault> {
        if !self.is_light() {
            return Ok(());
        }
        let all = Asked {
            all: true,
            ..Asked::default()
        };
        self.download_asked(&all, access, on)
    }

    fn download_asked(&self, asked: &Asked, access: &Access, on: OnProgress) -> Result<(), Fault> {
        self.may_bring(access, on)?;
        self.fetch_missing(&self.plan(asked)?.ids, access, on)
    }

    /// Refuses while something is to be ended or settled first.
    fn may_bring(&self, access: &Access, on: OnProgress) -> Result<(), Fault> {
        self.idle()?;
        self.head()?;
        self.bring_rules(access, on)?;
        self.nothing_to_settle()
    }

    /// Brings files that are away. Stopped or failed, each file is here whole,
    /// or is still away: the same call goes on from there.
    ///
    /// The last taking in cannot be undone after it: that would take the new
    /// files away again. Refused while something it left is still to settle.
    pub fn bring(
        &mut self,
        wanted: &[Wanted],
        access: &Access,
        on: OnProgress,
    ) -> Result<Brought, Fault> {
        self.bring_asked(&Asked::of(wanted)?, access, on)
    }

    /// Brings everything: the copy is an ordinary one from then on. It stays
    /// [light](Copy::is_light) when something is in the way of a file, or when
    /// the host has lost an old version that is still kept here; all the rest
    /// is here then.
    pub fn bring_all(&mut self, access: &Access, on: OnProgress) -> Result<Brought, Fault> {
        let asked = Asked {
            all: true,
            ..Asked::default()
        };
        let brought = self.bring_asked(&asked, access, on)?;
        if self.is_light() {
            self.make_whole(access, on)?;
        }
        Ok(brought)
    }

    fn bring_asked(
        &mut self,
        asked: &Asked,
        access: &Access,
        on: OnProgress,
    ) -> Result<Brought, Fault> {
        if !self.is_light() {
            return Ok(Brought::default());
        }
        self.may_bring(access, on)?;
        self.fetch_missing(&self.plan(asked)?.ids, access, on)?;

        // Held for no command to change the project meanwhile. It can have
        // been while the contents came: it is all worked out again.
        let lock = self.lock_index()?;
        self.head()?;
        let plan = self.plan(asked)?;
        if !self.lacks(plan.ids.iter().map(String::as_str))?.is_empty() {
            return Err(Fault::Changed);
        }
        let index = self.index()?;
        for path in plan.unmarked.keys().filter(|p| !index.contains_key(*p)) {
            if clashes_with(path, &index) {
                return Err(Fault::InTheWay(told(path)));
            }
        }
        if plan.unmarked.is_empty() {
            drop(lock);
        } else {
            self.mark(lock, &plan.unmarked)?;
        }
        self.step()?;
        self.ask_for(asked, &plan)?;
        self.step()?;
        if !plan.files.is_empty() {
            self.say_bringing(plan.files.keys())?;
        }
        let brought = self
            .step()
            .and_then(|()| self.put_in_place(asked, &plan, on));
        if brought.is_err() {
            // Some can be in their place and still have their mark.
            let _ = self.end_bringing();
        } else {
            self.all_brought();
        }
        brought
    }

    /// What is to be brought, whatever is on the disk. A file under a folder
    /// that was asked for before, and that the person deleted, is not in it.
    fn plan(&self, asked: &Asked) -> Result<Plan, Fault> {
        let index = self.index()?;
        let marked = self.skipped()?;
        let expected = self.expected();
        let host = self.on_the_host()?;
        let head = self.tree("HEAD")?;
        let mut plan = Plan::default();
        let is_file = |e: &Entry| e.mode != Mode::Submodule;
        let away = index
            .iter()
            .filter(|(p, _)| marked.contains(*p) && asked.has(p));
        plan.files
            .extend(away.map(|(path, entry)| (path.clone(), entry.clone())));
        for path in host.held.keys().chain(host.online.keys()) {
            if marked.contains(path) || expected.has(path) || !asked.has(path) {
                continue;
            }
            // Deleted online too: nothing is to come.
            let Some(there) = of_host(path, &head, &host).filter(|e| is_file(e)) else {
                continue;
            };
            let entry = index.get(path).or(head.get(path)).unwrap_or(there);
            if is_file(entry) {
                plan.unmarked.insert(path.clone(), entry.clone());
                plan.files.insert(path.clone(), entry.clone());
            }
        }
        for (path, entry) in &plan.files {
            plan.ids.insert(entry.id.clone());
            let there = of_host(path, &head, &host).filter(|e| is_file(e));
            if there != Some(entry) {
                plan.redone.insert(path.clone());
                plan.ids.extend(there.map(|e| e.id.clone()));
            }
        }
        Ok(plan)
    }

    /// Puts files in the index of the person as those that are away are.
    fn mark(&self, lock: IndexLock, files: &Tree) -> Result<(), Fault> {
        self.change_index(lock, |index| {
            let mut lines = Vec::new();
            for (path, entry) in files {
                entry.write(0, path, &mut lines);
            }
            self.on_index(index, &["update-index", "-z", "--index-info"], &lines)?;
            let paths: Vec<&Vec<u8>> = files.keys().collect();
            let args = ["update-index", "--skip-worktree", "-z", "--stdin"];
            self.on_index(index, &args, &ended(&paths))?;
            Ok(())
        })
    }

    /// Has Git look at these files as at any other.
    fn unmark(&self, lock: IndexLock, paths: &[Vec<u8>]) -> Result<(), Fault> {
        if paths.is_empty() {
            return Ok(());
        }
        self.change_index(lock, |index| {
            let args = ["update-index", "--no-skip-worktree", "-z", "--stdin"];
            self.on_index(index, &args, &ended(paths))?;
            Ok(())
        })
    }

    /// Writes down what was asked for.
    fn ask_for(&mut self, asked: &Asked, plan: &Plan) -> Result<(), Fault> {
        let mut meta = self.meta.clone();
        let parts = meta.parts.get_or_insert_with(Parts::default);
        for folder in &asked.folders {
            parts.add_folder(folder);
        }
        if asked.all {
            let mut paths: BTreeSet<Vec<u8>> = self.index()?.into_keys().collect();
            paths.extend(plan.files.keys().cloned());
            let tops = paths.iter().filter_map(|path| super::above(path).next());
            for folder in tops.collect::<BTreeSet<_>>() {
                parts.add_folder(folder);
            }
        }
        let expected = parts.expected();
        for path in plan.files.keys() {
            if asked.files.contains(path) && !expected.has(path) {
                parts.files.insert(spelled(path));
            }
        }
        if !plan.files.is_empty() {
            // Undoing goes back to the folder as it was, without these.
            meta.settling = None;
        }
        if meta == self.meta {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.meta, meta);
        if let Err(fault) = self.save() {
            self.meta = old;
            return Err(fault);
        }
        // What the last taking in kept is of no use any more.
        self.sweep_taking();
        Ok(())
    }

    /// Writes the files that are to come, a part after the other, each part
    /// losing its marks once it is there.
    fn put_in_place(&self, asked: &Asked, plan: &Plan, on: OnProgress) -> Result<Brought, Fault> {
        let now = self.looked_at(None)?;
        let same = self.as_in_git(&now.unseen)?;
        let mut kept: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut seen: Vec<Vec<u8>> = Vec::new();
        let mut held = BTreeSet::new();
        for one in now.unseen {
            held.insert(one.path.clone());
            if !plan.files.contains_key(&one.path) {
                continue;
            }
            let is_same = same.contains(&one.path) && !plan.redone.contains(&one.path);
            if is_same || asked.is_named(&one.path) {
                seen.push(one.path.clone());
            }
            if !is_same {
                kept.insert(one.path);
            }
        }
        if !seen.is_empty() {
            self.unmark(self.lock_index()?, &seen)?;
            self.step()?;
        }

        let mut brought = Brought::default();
        let names = self.names()?;
        let mut room = Room::new(names);
        if needs_room(names) {
            // Beside those that are here.
            let marked = self.skipped()?;
            let index = self.index()?;
            let here = index.keys().filter(|path| !marked.contains(*path));
            for path in here.chain(&held) {
                room.take(path);
            }
        }
        let mut coming = Vec::new();
        // In the order of Git: of two names that are one here, the first comes.
        let wanted: BTreeSet<Vec<u8>> = now.away.into_iter().chain(now.absent).collect();
        for path in wanted {
            let Some(entry) = plan.files.get(&path) else {
                continue;
            };
            if room.take(&path) {
                coming.push((path, entry.clone()));
            } else {
                brought.not_held.push(told(&path));
            }
        }

        let rules = if coming.is_empty() {
            Tree::new()
        } else {
            let mut rules = self.tree(&self.with_rules()?)?;
            rules.retain(|path, _| path.rsplit(|b| *b == b'/').next() == Some(b".gitattributes"));
            rules
        };
        let total = coming.len().max(1);
        for (n, batch) in coming.chunks(BATCH).enumerate() {
            let mut whole = |now: Progress| {
                let part = usize::from(now.percent.unwrap_or(0)) * batch.len();
                let done = (n * BATCH * 100 + part) / total;
                on(Progress {
                    step: Step::Writing,
                    percent: u8::try_from(done).ok(),
                    received: None,
                })
            };
            if !whole(Progress::of(Step::Writing)) {
                return Err(Fault::Cancelled);
            }
            let left = self.write_batch(batch, &rules, &mut whole)?;
            for (path, _) in batch {
                if left.contains(path) {
                    kept.insert(self.what_is_there(path));
                } else {
                    brought.files.push(told(path));
                }
            }
        }
        brought.kept = kept.iter().map(|path| told(path)).collect();
        Ok(brought)
    }

    /// Writes some files, then has Git look at them. Returns those that could
    /// not take their place: nothing of them changed.
    fn write_batch(
        &self,
        batch: &[(Vec<u8>, Entry)],
        rules: &Tree,
        on: OnProgress,
    ) -> Result<HashSet<Vec<u8>>, Fault> {
        let lock = self.lock_index()?;
        // A command can have changed the project since the last ones.
        let (marked, _) = self.marks_of(None)?;
        let marked: HashMap<Vec<u8>, Entry> = marked.into_iter().collect();
        if batch.iter().any(|(path, e)| marked.get(path) != Some(e)) {
            return Err(Fault::Changed);
        }
        let mut steps = self.as_steps(batch, rules)?;
        self.ready(&steps, |_| true)?;
        let left = self.write_files(&steps, true, on);
        let _ = delete_folder(&self.git_dir().join(ARRIVING));
        let left: HashSet<Vec<u8>> = left?.into_iter().collect();
        self.step()?;
        steps.retain(|step| !left.contains(&step.path));
        let done: Vec<Vec<u8>> = steps.into_iter().map(|step| step.path).collect();
        self.unmark(lock, &done)?;
        self.step()?;
        Ok(left)
    }

    /// The writing of files where there is nothing, with the bytes they have
    /// on the disk.
    fn as_steps(&self, files: &[(Vec<u8>, Entry)], rules: &Tree) -> Result<Vec<Move>, Fault> {
        const RULES: [&str; 5] = ["text", "eol", "crlf", "ident", "working-tree-encoding"];
        let mut wanted: BTreeMap<Vec<u8>, Option<Entry>> = rules
            .iter()
            .map(|(path, entry)| (path.clone(), Some(entry.clone())))
            .collect();
        wanted.extend(files.iter().map(|(p, e)| (p.clone(), Some(e.clone()))));
        let tree = self.tree_with(None, &wanted)?;
        let index = self.review_index();
        self.index_of(&index.0, &tree)?;
        let plain = files.iter().filter(|(_, e)| e.mode.is_file());
        let plain: Vec<Vec<u8>> = plain.map(|(path, _)| path.clone()).collect();
        // The others have the very bytes Git has.
        let ruled = self.attributes(&plain, &RULES, Some(&index.0))?;
        let ruled: BTreeSet<Vec<u8>> = ruled.into_iter().map(|(path, _)| path).collect();
        let ruled: Vec<Vec<u8>> = ruled.into_iter().collect();
        let written: HashMap<Vec<u8>, String> =
            self.as_written(&tree, &ruled)?.into_iter().collect();
        let steps = files.iter().map(|(path, entry)| {
            let id = written.get(path).unwrap_or(&entry.id).clone();
            Move {
                path: path.clone(),
                before: None,
                after: Some(Entry {
                    mode: entry.mode,
                    id,
                }),
            }
        });
        Ok(steps.collect())
    }

    /// What keeps a file from its place: itself, or something else on the way.
    fn what_is_there(&self, path: &[u8]) -> Vec<u8> {
        let is_no_folder = |folder: &&[u8]| {
            let place = self.folder().join(told(folder));
            std::fs::symlink_metadata(place).is_ok_and(|meta| !meta.is_dir())
        };
        let on_the_way = super::above(path).find(is_no_folder);
        on_the_way.unwrap_or(path).to_vec()
    }

    /// Ends what a download cut short left: files that are here as the project
    /// has them, and that still have their mark. The same of those a merge
    /// made by hand wrote. Not of a file that was here already: the person has
    /// told Git to not look at it. Nothing is asked of the host.
    pub(in crate::online) fn end_bringing(&mut self) -> Result<(), Fault> {
        if !self.is_light() {
            return Ok(());
        }
        self.idle()?;
        self.head()?;
        self.end_marks()?;
        self.all_brought();
        Ok(())
    }

    fn end_marks(&mut self) -> Result<(), Fault> {
        let mut unseen = self.looked_at(None)?.unseen;
        let (ours, expected) = (self.being_brought(), self.expected());
        unseen.retain(|one| ours.contains(&one.path) || !expected.has(&one.path));
        if unseen.is_empty() {
            return Ok(());
        }
        let host = self.on_the_host()?;
        let head = self.tree("HEAD")?;
        unseen.retain(|one| of_host(&one.path, &head, &host) == Some(&one.entry));
        let same = self.as_in_git(&unseen)?;
        unseen.retain(|one| same.contains(&one.path));
        if unseen.is_empty() {
            return Ok(());
        }
        // Git has to keep them: one can have been written by a program, and
        // never downloaded.
        let lacks = self.lacks(unseen.iter().map(|one| one.entry.id.as_str()))?;
        for one in unseen.iter().filter(|one| lacks.contains(&one.entry.id)) {
            if one.mode == Mode::Link {
                self.hash_link(&one.place, true)?;
            } else {
                self.hash(std::slice::from_ref(&one.place), true)?;
            }
        }
        let lacks = self.lacks(unseen.iter().map(|one| one.entry.id.as_str()))?;
        unseen.retain(|one| !lacks.contains(&one.entry.id));
        let paths: Vec<Vec<u8>> = unseen.into_iter().map(|one| one.path).collect();
        let old = self.meta.clone();
        if let Some(parts) = &mut self.meta.parts {
            let expected = parts.expected();
            let new = paths.iter().filter(|path| !expected.has(path));
            parts.files.extend(new.map(|path| spelled(path)));
        }
        if self.meta != old
            && let Err(fault) = self.save()
        {
            self.meta = old;
            return Err(fault);
        }
        self.unmark(self.lock_index()?, &paths)
    }

    /// Makes an ordinary copy of a light one that has all its files: the old
    /// versions come too, for nothing to be missing in Git.
    fn make_whole(&mut self, access: &Access, on: OnProgress) -> Result<(), Fault> {
        let now = self.looked_at(None)?;
        if !now.away.is_empty() || !now.unseen.is_empty() {
            return Ok(());
        }
        // The versions the copy was at too: Git still looks at them.
        let old = self.all_missing(&["--all", "--reflog"])?;
        match self.fetch_missing(&old, access, on) {
            // Thrown away there since. Nothing leads to these any more.
            Err(Fault::NotThere) => {
                let kept = self.all_missing(&["--all"])?;
                match self.fetch_missing(&kept, access, on) {
                    // The files are here, and what reads the past is told that
                    // something is missing.
                    Err(Fault::NotThere) => return Ok(()),
                    other => other?,
                }
            }
            other => other?,
        }
        // Were it stopped here, the next opening would make them again.
        for section in [format!("remote.{NOT_HERE}"), format!("protocol.{NOT_HERE}")] {
            self.ask(&["config", "--remove-section", &section])?;
        }
        let parts = self.meta.parts.take();
        if let Err(fault) = self.save() {
            self.meta.parts = parts;
            for (key, value) in self.ground.unset() {
                self.ground.replace(&key, &value)?;
            }
            return Err(fault);
        }
        self.ground.light = false;
        Ok(())
    }

    /// The contents that are not here, of the index and of these versions.
    fn all_missing(&self, versions: &[&str]) -> Result<Ids, Fault> {
        let mut lacks: Ids = self.index()?.into_values().filter_map(contents).collect();
        let args = [&["rev-list", "--objects", "--missing=print"], versions].concat();
        for line in String::from_utf8_lossy(&self.ask(&args)?).lines() {
            lacks.extend(line.strip_prefix('?').map(str::to_owned));
        }
        Ok(lacks)
    }
}

fn contents(entry: Entry) -> Option<String> {
    (entry.mode != Mode::Submodule).then_some(entry.id)
}
