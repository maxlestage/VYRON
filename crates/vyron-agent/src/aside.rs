//! A copy of the project, for an agent that is a program of its own.
//!
//! Such an agent has the rights of the person, and nothing makes it ask
//! before it writes. So it is not started in the project: it works in a
//! copy, set aside in a folder of VYRON, and what it changed there is
//! compared at the end, to become [changes](Change) the person reviews.
//! The project itself is never written here. The agent of VYRON works in one
//! too, when the person asks for it before a mission.
//!
//! The copy keeps an agent that does its work from changing or reading by
//! accident what is not for it. It is not a wall: a program that wants to
//! harm still has the rights of the person.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{File, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use vyron_filesystem::text::decode;
use vyron_filesystem::{Away, Encoding, Exclude};

use crate::tools::{Change, Proposed, excluded, is_git_folder};

/// What a copy and a comparison hold at most.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// The files copied, and the new ones looked at.
    pub(crate) files: usize,
    /// The bytes of one file.
    pub(crate) file: u64,
    /// The bytes copied.
    pub(crate) copy: u64,
    /// The bytes of all the changes, before and after.
    pub(crate) changes: u64,
}

pub(crate) const LIMITS: Limits = Limits {
    files: vyron_filesystem::project::MAX_FILES,
    file: 64 << 20,
    copy: 2 << 30,
    changes: 256 << 20,
};

/// Why a file, or a folder, stayed on its side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// It is [private](crate::is_private): keys, passwords.
    Private,
    /// Git ignores it.
    Ignored,
    /// Its name is one of those never looked into.
    Excluded,
    /// It is a link, or a link of the project leads to it.
    Link,
    /// It is too large, or there are too many changes already.
    TooLarge,
    /// Its name is not text, or is the one of another file but for the case
    /// or the accents, which the disk does not tell apart.
    Name,
    /// It is a folder of Git itself: its settings, its hooks, its history.
    Git,
    /// It is neither a file nor a folder.
    NotAFile,
    /// It could not be read, or its repository.
    Unreadable,
    /// The agent moved it where nothing comes back from: the project keeps
    /// it.
    Moved,
    /// A tool made it, and makes it again: installed packages, a cache.
    Built,
}

/// A file, or a folder with all it holds, that stayed on its side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    /// Its path, relative to the root, with `/`.
    pub path: String,
    /// Why.
    pub why: Why,
}

/// Why there is no copy, or no comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The person stopped it.
    Cancelled,
    /// The project has too many files.
    TooManyFiles,
    /// The project is too large.
    TooLarge,
    /// The copy is not there any more.
    Gone,
    /// The disk says no.
    Disk(String),
}

impl From<std::io::Error> for Problem {
    fn from(e: std::io::Error) -> Problem {
        Problem::Disk(e.to_string())
    }
}

/// What the agent did in the copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compared {
    /// The changes to review, the files deleted first. Nothing is written.
    pub changes: Vec<Change>,
    /// The files changed on both sides, or made where the project has one
    /// the agent was not given: the project keeps its own.
    pub clashes: Vec<String>,
    /// Those of them made where the project has a file that is only online:
    /// the agent could not see it.
    pub online: Vec<String>,
    /// What the agent left in the copy that does not come back.
    pub left: Vec<Left>,
    /// There were too many new files: some were not looked at.
    pub cut: bool,
}

/// Where the copy of a mission goes.
#[derive(Debug, Clone)]
pub struct Store {
    /// A folder of VYRON, out of the project.
    pub folder: PathBuf,
    /// The files of the project that are only online.
    pub away: Option<Arc<Away>>,
}

/// What the person is told at the end of the work in a copy, besides the
/// changes to review.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Back {
    /// The files that also changed in the project: it keeps its own.
    pub clashes: Vec<String>,
    /// Those of them that are only online: the agent could not see them.
    pub online: Vec<String>,
    /// The files changed out of the folders of the mission, by a command:
    /// they are not proposed.
    pub outside: Vec<String>,
    /// What the agent left in the copy that does not come back.
    pub left: Vec<Left>,
    /// There were too many new files: some were not looked at.
    pub cut: bool,
    /// The files of the project that changed meanwhile, without review: by
    /// the person, another program, or the agent.
    pub meanwhile: Vec<String>,
    /// There were too many files in the project: some new ones were not
    /// looked at.
    pub meanwhile_cut: bool,
    /// The files changed by a command, that another agent has: they are not
    /// proposed.
    pub taken: Vec<String>,
    /// Why the copy, or the project, could not be compared.
    pub problem: Option<Problem>,
}

/// What changed in the project itself: see [`Aside::meanwhile`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meanwhile {
    /// The files and links that are not as they were, or are new.
    pub files: Vec<String>,
    /// There were too many files: some new ones were not looked at.
    pub cut: bool,
}

/// What is known of something that was not read: enough to tell that it is
/// not the same any more, short of its bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Sign {
    /// A file: its size, and when it was last written.
    File(u64, Option<SystemTime>),
    /// A link: where it leads.
    Link(PathBuf),
    Folder,
    /// Neither: a device, for example.
    Other,
}

impl Sign {
    /// The one of what is at `path`, no link followed at its end.
    fn of(path: &Path) -> Option<Sign> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        Some(if meta.is_symlink() {
            Sign::Link(std::fs::read_link(path).unwrap_or_default())
        } else if meta.is_file() {
            Sign::File(meta.len(), meta.modified().ok())
        } else if meta.is_dir() {
            Sign::Folder
        } else {
            Sign::Other
        })
    }
}

/// The copy. It is removed when this is dropped: the agent must be stopped
/// before.
#[derive(Debug)]
pub struct Aside {
    /// Held locked as long as the copy is in use, for [`sweep`].
    _lock: File,
    lock_path: PathBuf,
    /// The folder of the copy, which only the person can open.
    folder: PathBuf,
    root: PathBuf,
    project: PathBuf,
    exclude: Exclude,
    rules: Rules,
    /// The files copied, as they were.
    base: BTreeMap<String, [u8; 32]>,
    /// Files of the project that were not copied, as they were: private
    /// ones, and what Git runs. Only for [`Aside::meanwhile`].
    apart: BTreeMap<String, [u8; 32]>,
    /// The other ones, that were not read: links, files too large. Two names
    /// that are not text can be shown the same. For the same use.
    signs: BTreeSet<(String, Sign)>,
    /// The folders of the project that were repositories.
    repositories: HashSet<String>,
    left: Vec<Left>,
    limits: Limits,
    /// The files of the project that are only online, and how their list
    /// writes the folder of the project.
    away: Option<(Arc<Away>, PathBuf)>,
}

impl Aside {
    /// Copies the project at `project` into a new folder of `place`, which
    /// must not be in it. `exclude` names what is never looked into. Private
    /// files, those Git ignores and links stay out: see [`Aside::left`].
    pub fn make(
        project: &Path,
        place: &Path,
        exclude: &[String],
        cancel: &AtomicBool,
    ) -> Result<Aside, Problem> {
        Aside::make_within(project, place, exclude, cancel, LIMITS)
    }

    /// The same, in the folder of `store`, where the copies nobody uses any
    /// more are removed first.
    pub(crate) fn prepare(
        project: &Path,
        store: &Store,
        exclude: &[String],
        cancel: &AtomicBool,
        limits: Limits,
    ) -> Result<Aside, Problem> {
        let folder = std::path::absolute(&store.folder)?;
        sweep(&folder);
        let mut copy = Aside::make_within(project, &folder, exclude, cancel, limits)?;
        if let Some(away) = &store.away {
            copy.keep_away(away.clone());
        }
        Ok(copy)
    }

    /// What the agent did, once it has stopped: the changes to review, and
    /// what the person is told besides. Whatever the end of the work was,
    /// what was done is shown.
    pub fn bring_back(&self) -> (Vec<Change>, Back) {
        let go = AtomicBool::new(false);
        let mut back = Back::default();
        let mut changes = Vec::new();
        match self.compare(&go) {
            Ok(done) => {
                changes = done.changes;
                back.clashes = done.clashes;
                back.online = done.online;
                back.left = done.left;
                back.cut = done.cut;
            }
            Err(problem) => back.problem = Some(problem),
        }
        match self.meanwhile(&go) {
            Ok(seen) => {
                back.meanwhile = seen.files;
                back.meanwhile_cut = seen.cut;
            }
            Err(problem) => drop(back.problem.get_or_insert(problem)),
        }
        (changes, back)
    }

    pub(crate) fn make_within(
        project: &Path,
        place: &Path,
        exclude: &[String],
        cancel: &AtomicBool,
        limits: Limits,
    ) -> Result<Aside, Problem> {
        let real = project.canonicalize()?;
        if !make_outside(place, Some(&real))? {
            let place = std::path::absolute(place)?;
            let why = format!("{} is in the project", place.display());
            return Err(Problem::Disk(why));
        }
        let (lock, lock_path) = lock_new(place)?;
        let folder = lock_path.with_extension("");
        let name = real.file_name().unwrap_or("project".as_ref());
        let root = folder.join(name);
        let mut aside = Aside {
            _lock: lock,
            lock_path,
            folder,
            root,
            project: project.to_path_buf(),
            exclude: excluded(exclude),
            rules: Rules::default(),
            base: BTreeMap::new(),
            apart: BTreeMap::new(),
            signs: BTreeSet::new(),
            repositories: HashSet::new(),
            left: Vec::new(),
            limits,
            away: None,
        };
        // From here, what is copied goes away with `aside`.
        private_folder(&aside.folder)?;
        std::fs::create_dir(&aside.root)?;
        // Nothing of the project is a repository here: one found later was
        // made by the agent, whose settings would have Git run a program.
        vyron_git::trust::distrust(&aside.folder);
        aside.fill(cancel)?;
        Ok(aside)
    }

    /// Some files of the project are only online: the copy has them not, and
    /// what the agent makes at their place is a clash.
    pub fn keep_away(&mut self, away: Arc<Away>) {
        let folder = away.folder(&self.project);
        self.away = Some((away, folder.unwrap_or_else(|| self.project.clone())));
    }

    /// Whether something made at this path takes the place of what is only
    /// online.
    fn is_online(&self, path: &str) -> bool {
        let Some((away, folder)) = &self.away else {
            return false;
        };
        away.in_the_way(&at(folder, path))
    }

    fn fill(&mut self, cancel: &AtomicBool) -> Result<(), Problem> {
        let found = walk(
            &self.project,
            &self.exclude,
            &mut self.rules,
            true,
            self.limits.files,
            cancel,
        )?;
        if found.cut {
            return Err(Problem::TooManyFiles);
        }
        self.left = found.left;
        let ignored = self.ignored(found.signs.iter().map(|(path, _)| path));
        self.signs = found.signs;
        self.signs.retain(|(path, _)| !ignored.contains(path));
        let aside = self.rules.among(&self.project, &found.files)?;
        let mut total = 0;
        let mut made = String::new();
        for path in found.files {
            stopped(cancel)?;
            let why = if crate::is_private(&path) {
                self.mark(&path);
                Why::Private
            } else if let Some(why) = aside.get(&path) {
                if *why != Why::Ignored {
                    self.sign(&path);
                }
                *why
            } else {
                let from = at(&self.project, &path);
                match read(&from, self.limits.file) {
                    Ok(bytes) => {
                        total += bytes.len() as u64;
                        if total > self.limits.copy {
                            return Err(Problem::TooLarge);
                        }
                        let to = at(&self.root, &path);
                        let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
                        if parent != made {
                            std::fs::create_dir_all(at(&self.root, parent))?;
                            made = parent.to_owned();
                        }
                        match File::create_new(&to) {
                            Ok(mut file) => {
                                file.write_all(&bytes)?;
                                keep_executable(&from, &to);
                                self.base.insert(path, Sha256::digest(&bytes).into());
                                continue;
                            }
                            // `makefile` after `Makefile`, where they are one.
                            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                                self.sign(&path);
                                Why::Name
                            }
                            Err(e) => return Err(e.into()),
                        }
                    }
                    Err(why) => {
                        self.sign(&path);
                        why
                    }
                }
            };
            self.left.push(Left { path, why });
        }
        for path in run_by_git(&self.project, &found.repositories) {
            self.mark(&path);
        }
        self.repositories = found.repositories.into_iter().collect();
        self.left.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(())
    }

    /// Brings in the copy what changed in the project since, when another
    /// agent wrote there: the files this one did not change. Says which, those
    /// deleted too. What it changed itself stays as it wrote it, and is a
    /// clash at the end if the project changed it too.
    pub(crate) fn catch_up(&mut self, cancel: &AtomicBool) -> Result<Vec<String>, Problem> {
        let mut new = Vec::new();
        let most = self.base.len() + self.limits.files;
        let mut rules = self.rules.clone();
        let found = walk(
            &self.project,
            &self.exclude,
            &mut rules,
            false,
            most,
            cancel,
        )?;
        let known: HashSet<&str> = (self.left.iter().map(|l| l.path.as_str()))
            .chain(self.apart.keys().map(String::as_str))
            .collect();
        let there = |path: &String| self.base.contains_key(path) || known.contains(path.as_str());
        let files = found.files.into_iter();
        let asked: Vec<String> = files
            .filter(|path| !there(path) && !crate::is_private(path))
            .collect();
        let aside = self.rules.among(&self.project, &asked)?;
        new.extend(asked.into_iter().filter(|path| !aside.contains_key(path)));
        let mut brought = Vec::new();
        for (path, base) in self.base.clone() {
            stopped(cancel)?;
            let now = match look(&self.project, &path) {
                Look::File => match read(&at(&self.project, &path), self.limits.file) {
                    Ok(bytes) if Sha256::digest(&bytes)[..] == base[..] => continue,
                    Ok(bytes) => Some(bytes),
                    Err(_) => continue,
                },
                Look::Missing | Look::Folder => None,
                Look::Not(_) => continue,
            };
            let to = at(&self.root, &path);
            let its_own = !matches!(look(&self.root, &path), Look::File)
                || !read(&to, self.limits.file)
                    .is_ok_and(|bytes| Sha256::digest(&bytes)[..] == base[..]);
            if its_own {
                continue;
            }
            match now {
                Some(bytes) => {
                    std::fs::write(&to, &bytes)?;
                    self.base
                        .insert(path.clone(), Sha256::digest(&bytes).into());
                }
                None => {
                    std::fs::remove_file(&to)?;
                    self.base.remove(&path);
                }
            }
            brought.push(path);
        }
        // Now that what was deleted is, a folder may take its place.
        for path in new {
            stopped(cancel)?;
            let from = at(&self.project, &path);
            let Ok(bytes) = read(&from, self.limits.file) else {
                continue;
            };
            let to = at(&self.root, &path);
            let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
            // Made by this agent, or in the place of what it made: a clash.
            if parents(&path).any(|p| matches!(look(&self.root, p), Look::File | Look::Not(_)))
                || std::fs::create_dir_all(at(&self.root, parent)).is_err()
            {
                continue;
            }
            let Ok(mut file) = File::create_new(&to) else {
                continue;
            };
            file.write_all(&bytes)?;
            keep_executable(&from, &to);
            self.base
                .insert(path.clone(), Sha256::digest(&bytes).into());
            brought.push(path);
        }
        brought.sort();
        Ok(brought)
    }

    /// Keeps what a file of the project that is not copied is now: a print
    /// of its bytes, not the bytes.
    fn mark(&mut self, path: &str) {
        let bytes = match look(&self.project, path) {
            Look::File => read(&at(&self.project, path), self.limits.file).ok(),
            _ => None,
        };
        match bytes {
            Some(bytes) => {
                let print = Sha256::digest(&bytes).into();
                self.apart.insert(path.to_owned(), print);
            }
            None => self.sign(path),
        }
    }

    /// The same for what is not read.
    fn sign(&mut self, path: &str) {
        if let Some(sign) = Sign::of(&at(&self.project, path)) {
            self.signs.insert((path.to_owned(), sign));
        }
    }

    /// Those Git ignores among links and folders, but for private ones. When
    /// it cannot tell, none: it is only to say what changed.
    fn ignored<'a>(&self, paths: impl Iterator<Item = &'a String>) -> HashSet<String> {
        let of_git = |path: &str| path.split('/').any(is_git_folder);
        let asked: Vec<String> = paths
            .filter(|path| !path.is_empty() && !of_git(path) && !crate::is_private(path))
            .cloned()
            .collect();
        let told = self.rules.among(&self.project, &asked).unwrap_or_default();
        let ignored = told.into_iter().filter(|(_, why)| *why == Why::Ignored);
        ignored.map(|(path, _)| path).collect()
    }

    /// The root of the copy: where the agent is started.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where its commands keep what is not of the project. Not made here.
    pub(crate) fn beside(&self) -> PathBuf {
        let mut name = self.root.file_name().unwrap_or_default().to_owned();
        name.push("-own");
        self.folder.join(name)
    }

    /// How many files were copied.
    pub fn files(&self) -> usize {
        self.base.len()
    }

    /// What was not copied: the agent does not have it.
    pub fn left(&self) -> &[Left] {
        &self.left
    }

    /// Compares the copy with what it was, once the agent has stopped. A
    /// file that also changed in the project since is a clash. Only the
    /// bytes of files count: not their rights, nor empty folders.
    pub fn compare(&self, cancel: &AtomicBool) -> Result<Compared, Problem> {
        if !std::fs::symlink_metadata(&self.root).is_ok_and(|m| m.is_dir()) {
            return Err(Problem::Gone);
        }
        let mut out = Compared::default();
        // The files of the copy come first in the limit: only new ones are
        // past it.
        let most = self.base.len() + self.limits.files;
        let mut rules = self.rules.clone();
        let found = walk(&self.root, &self.exclude, &mut rules, false, most, cancel)?;
        out.cut = found.cut;
        out.left = found.left;
        let mut new: Vec<String> = Vec::new();
        let mut there = HashSet::new();
        for path in found.files {
            if self.base.contains_key(&path) {
                there.insert(path);
            } else {
                new.push(path);
            }
        }
        let respelled = self.respelled(&there, &mut new, &mut out.left);
        let mut weight = 0;
        for (path, base) in &self.base {
            stopped(cancel)?;
            let source = respelled.get(path).unwrap_or(path);
            let verdict = self.compared(path, source, Some(base), &mut weight);
            out.take(path, verdict);
        }
        // By the rules of the project: those of the copy are the agent's.
        // Git does not answer for what is behind a link.
        let asked: Vec<String> = new
            .iter()
            .filter(|f| !matches!(look(&self.project, f), Look::Not(_)))
            .cloned()
            .collect();
        let aside = self.rules.among(&self.project, &asked)?;
        for path in new {
            stopped(cancel)?;
            let verdict = match aside.get(&path) {
                Some(why) => Verdict::Left(*why),
                None => self.compared(&path, &path, None, &mut weight),
            };
            out.take(&path, verdict);
        }
        self.settle(&mut out, cancel)?;
        // The files deleted first: one may become a folder.
        let deleted = |c: &Change| c.proposed == Some(Proposed::Deleted);
        out.changes
            .sort_by(|a, b| (!deleted(a), &a.path).cmp(&(!deleted(b), &b.path)));
        out.clashes.sort();
        out.clashes.dedup();
        out.online.sort();
        out.left.sort_by(|a, b| a.path.cmp(&b.path));
        out.left.dedup();
        Ok(out)
    }

    /// The files of the project itself that are not as they were when it was
    /// copied: changed, made or deleted, by the person, another program, or
    /// an agent that went out of its copy. Private files count, links, and
    /// what Git runs by itself, in each repository; not those Git ignores,
    /// nor what is never looked into. A file that was too large to copy is
    /// told by its size and its date, not by its bytes.
    pub fn meanwhile(&self, cancel: &AtomicBool) -> Result<Meanwhile, Problem> {
        let mut out = BTreeSet::new();
        for (path, base) in self.base.iter().chain(&self.apart) {
            stopped(cancel)?;
            let same = matches!(look(&self.project, path), Look::File)
                && read(&at(&self.project, path), self.limits.file)
                    .is_ok_and(|bytes| Sha256::digest(&bytes)[..] == base[..]);
            if !same {
                out.insert(path.clone());
            }
        }
        let most = self.base.len() + self.limits.files;
        let mut rules = self.rules.clone();
        let mut found = walk(
            &self.project,
            &self.exclude,
            &mut rules,
            false,
            most,
            cancel,
        )?;
        let signed: HashSet<&str> = self.signs.iter().map(|(p, _)| p.as_str()).collect();
        for path in &signed {
            if let Some(sign) = Sign::of(&at(&self.project, path)) {
                found.signs.insert(((*path).to_owned(), sign));
            }
        }
        // A name that is not text is found by looking at all only.
        let unseen = |path: &str| found.cut && path.contains(char::REPLACEMENT_CHARACTER);
        let gone = self.signs.difference(&found.signs).map(|(path, _)| path);
        out.extend(gone.filter(|path| !unseen(path)).cloned());
        let new: BTreeSet<_> = found.signs.difference(&self.signs).cloned().collect();
        let ignored = self.ignored(new.iter().map(|(path, _)| path));
        let new = new.into_iter().map(|(path, _)| path);
        // One known before was not ignored then, whatever the rules say now.
        out.extend(new.filter(|path| signed.contains(path.as_str()) || !ignored.contains(path)));

        let left: HashSet<&str> = self.left.iter().map(|l| l.path.as_str()).collect();
        let new = |path: &String| {
            !self.base.contains_key(path)
                && !self.apart.contains_key(path)
                && !left.contains(path.as_str())
                && !signed.contains(path.as_str())
        };
        // What Git runs is not one of its files: it is not asked. But what is
        // built often holds repositories, in a folder it ignores.
        let known = |folder: &String| self.repositories.contains(folder);
        let ignored = self.ignored(found.repositories.iter().filter(|f| !known(f)));
        found
            .repositories
            .retain(|f| known(f) || !ignored.contains(f));
        let run = run_by_git(&self.project, &found.repositories);
        out.extend(run.into_iter().filter(new));
        let files = found.files.into_iter().filter(new);
        let (private, others): (Vec<_>, Vec<_>) = files.partition(|path| crate::is_private(path));
        let aside = self.rules.among(&self.project, &others)?;
        out.extend(private);
        // Where Git cannot tell, a new file is one.
        let kept = |path: &String| aside.get(path) != Some(&Why::Ignored);
        out.extend(others.into_iter().filter(kept));
        Ok(Meanwhile {
            // The project itself, when it cannot be looked into any more.
            files: (out.into_iter())
                .map(|path| if path.is_empty() { ".".into() } else { path })
                .collect(),
            cut: found.cut,
        })
    }

    /// Takes out of `new` the names that open a file copied: a disk that
    /// does not tell `Cart.rs` from `cart.rs`, on either side. Gives the
    /// files copied whose bytes are now under another name.
    fn respelled(
        &self,
        there: &HashSet<String>,
        new: &mut Vec<String>,
        left: &mut Vec<Left>,
    ) -> HashMap<String, String> {
        let mut in_copy = HashSet::new();
        let mut gone = HashMap::new();
        for path in self.base.keys().filter(|p| !there.contains(*p)) {
            match look(&self.root, path) {
                Look::File => in_copy.extend(identity(&at(&self.root, path))),
                Look::Missing | Look::Folder => {
                    if let Some(id) = identity(&at(&self.project, path)) {
                        gone.insert(id, path);
                    }
                }
                Look::Not(_) => {}
            }
        }
        let mut moved = HashMap::new();
        if in_copy.is_empty() && gone.is_empty() {
            return moved;
        }
        new.retain(|path| {
            let known = identity(&at(&self.root, path)).is_some_and(|id| in_copy.contains(&id));
            let old = match look(&self.project, path) {
                Look::File => identity(&at(&self.project, path)).and_then(|id| gone.get(&id)),
                _ => None,
            };
            if let Some(old) = old {
                moved.insert((*old).clone(), path.clone());
            }
            if known || old.is_some() {
                left.push(Left {
                    path: path.clone(),
                    why: Why::Name,
                });
                return false;
            }
            true
        });
        moved
    }

    /// One file on both sides, against what it was when it was copied; in
    /// the copy, its bytes are at `source`.
    fn compared(
        &self,
        path: &str,
        source: &str,
        base: Option<&[u8; 32]>,
        weight: &mut u64,
    ) -> Verdict {
        let same = |bytes: &[u8]| base.is_some_and(|b| Sha256::digest(bytes)[..] == b[..]);
        let after = match look(&self.root, source) {
            Look::Missing | Look::Folder => None,
            Look::File => match read(&at(&self.root, source), self.limits.file) {
                Ok(bytes) if same(&bytes) => return Verdict::Same,
                Ok(bytes) => Some(bytes),
                Err(why) => return Verdict::Left(why),
            },
            Look::Not(why) => return Verdict::Left(why),
        };
        let before = match look(&self.project, path) {
            Look::Missing | Look::Folder => None,
            Look::File => match read(&at(&self.project, path), self.limits.file) {
                Ok(bytes) => Some(bytes),
                // Grown or closed since: it is not as it was.
                Err(_) => return Verdict::Clash,
            },
            Look::Not(why) => return Verdict::Left(why),
        };
        if after == before {
            return Verdict::Same;
        }
        if before.is_none() && self.is_online(path) {
            return Verdict::Online;
        }
        let untouched = match (&before, base) {
            (Some(bytes), Some(_)) => same(bytes),
            (None, None) => true,
            _ => false,
        };
        if !untouched {
            return Verdict::Clash;
        }
        let size = |b: &Option<Vec<u8>>| b.as_ref().map_or(0, |b| b.len() as u64);
        let heavier = *weight + size(&before) + size(&after);
        if heavier > self.limits.changes {
            return Verdict::Left(Why::TooLarge);
        }
        *weight = heavier;
        let after = match (&before, after) {
            (Some(before), Some(after)) => Some(as_written(before, after)),
            (_, after) => after,
        };
        Verdict::Changed(Change {
            path: path.to_owned(),
            before,
            proposed: Some(after.map_or(Proposed::Deleted, Proposed::Bytes)),
            ..Change::default()
        })
    }

    /// Takes back the changes that would not do without one that is not
    /// proposed: a file cannot take the place of a folder that stays, nor a
    /// folder the one of a file, and what is moved where nothing comes back
    /// from is not deleted.
    fn settle(&self, out: &mut Compared, cancel: &AtomicBool) -> Result<(), Problem> {
        let mut lost = Lost::default();
        loop {
            stopped(cancel)?;
            let deleted = Deleted::of(out);
            let mut clash = HashSet::new();
            for c in out.changes.iter().filter(|c| c.before.is_none()) {
                let blocked = parents(&c.path).any(|p| {
                    matches!(look(&self.project, p), Look::File)
                        && deleted.named(&self.project, p).is_none()
                });
                if blocked {
                    clash.insert(c.path.clone());
                }
                if matches!(look(&self.project, &c.path), Look::Folder) {
                    let mut under = Vec::new();
                    let mut stays = false;
                    let whole =
                        each_file(
                            &self.project,
                            &c.path,
                            cancel,
                            &mut |path, _, _| match deleted.named(&self.project, path) {
                                Some(path) => under.push(path.to_owned()),
                                None => stays = true,
                            },
                        );
                    if stays || !whole {
                        clash.insert(c.path.clone());
                        clash.extend(under);
                    }
                }
            }
            if !clash.is_empty() {
                out.changes.retain(|c| !clash.contains(&c.path));
                out.clashes.extend(clash);
                continue;
            }
            let moved = self.moved(out, &mut lost, cancel);
            stopped(cancel)?;
            if moved.is_empty() {
                return Ok(());
            }
            out.changes.retain(|c| !moved.contains(&c.path));
            out.left.extend(moved.into_iter().map(|path| Left {
                path,
                why: Why::Moved,
            }));
        }
    }

    /// The files deleted whose bytes are in the copy where they do not come
    /// back from, and in no file that does or that stays.
    fn moved(&self, out: &Compared, lost: &mut Lost, cancel: &AtomicBool) -> HashSet<String> {
        let deleted: Vec<(&str, u64)> = out
            .changes
            .iter()
            .filter(|c| c.proposed == Some(Proposed::Deleted))
            .map(|c| {
                (
                    c.path.as_str(),
                    c.before.as_ref().map_or(0, Vec::len) as u64,
                )
            })
            // Empty files are all the same.
            .filter(|(_, size)| *size > 0)
            .collect();
        if deleted.is_empty() {
            return HashSet::new();
        }
        let sizes: HashSet<u64> = deleted.iter().map(|(_, size)| *size).collect();
        for place in out.left.iter().map(|l| &l.path).chain(&out.clashes) {
            // A link of the copy leads out of it; one of the project hides
            // files of the copy, looked at as the others.
            if !lost.seen.insert(place.clone())
                || matches!(look(&self.root, place), Look::Not(Why::Link))
            {
                continue;
            }
            let mut unread = false;
            let whole = each_file(&self.root, place, cancel, &mut |_, full, size| {
                if sizes.contains(&size) {
                    match read(full, self.limits.file) {
                        Ok(bytes) => {
                            lost.bytes.insert(Sha256::digest(&bytes).into());
                        }
                        Err(_) => unread = true,
                    }
                }
            });
            lost.unknown |= unread || !whole;
        }
        // A name that is not text cannot be found again by what is shown.
        lost.unknown |= out.left.iter().any(|l| {
            l.why == Why::Name && std::fs::symlink_metadata(at(&self.root, &l.path)).is_err()
        });
        let changed: HashSet<&str> = out.changes.iter().map(|c| c.path.as_str()).collect();
        let mut kept: HashSet<[u8; 32]> = out
            .changes
            .iter()
            .filter_map(|c| match &c.proposed {
                Some(Proposed::Bytes(b)) => Some(Sha256::digest(b).into()),
                _ => None,
            })
            .collect();
        let mut suspect: Vec<(&str, &[u8; 32])> = deleted
            .iter()
            .filter_map(|(path, _)| Some((*path, self.base.get(*path)?)))
            .filter(|(_, b)| {
                !kept.contains(*b) && (out.cut || lost.unknown || lost.bytes.contains(*b))
            })
            .collect();
        // The same bytes in a file that stays: nothing is lost.
        let wanted: HashSet<&[u8; 32]> = suspect.iter().map(|(_, b)| *b).collect();
        for (path, base) in &self.base {
            if wanted.contains(base)
                && !kept.contains(base)
                && !changed.contains(path.as_str())
                && let Look::File = look(&self.project, path)
                && let Ok(bytes) = read(&at(&self.project, path), self.limits.file)
                && Sha256::digest(&bytes)[..] == base[..]
            {
                kept.insert(*base);
            }
        }
        suspect.retain(|(_, b)| !kept.contains(*b));
        suspect
            .into_iter()
            .map(|(path, _)| path.to_owned())
            .collect()
    }
}

/// The files proposed as deleted.
struct Deleted {
    paths: HashSet<String>,
    /// By their names in lower case, for the disks that do not tell.
    lower: HashMap<String, String>,
}

impl Deleted {
    fn of(out: &Compared) -> Deleted {
        let paths: HashSet<String> = out
            .changes
            .iter()
            .filter(|c| c.proposed == Some(Proposed::Deleted))
            .map(|c| c.path.clone())
            .collect();
        let lower = paths.iter().map(|p| (p.to_lowercase(), p.clone()));
        Deleted {
            lower: lower.collect(),
            paths,
        }
    }

    /// The file deleted that `path` opens in the project, if any.
    fn named(&self, project: &Path, path: &str) -> Option<&str> {
        if let Some(path) = self.paths.get(path) {
            return Some(path);
        }
        let other = self.lower.get(&path.to_lowercase())?;
        let id = identity(&at(project, path));
        (id.is_some() && id == identity(&at(project, other))).then_some(other)
    }
}

/// What is in the copy, where nothing comes back from.
#[derive(Default)]
struct Lost {
    /// The places looked at.
    seen: HashSet<String>,
    /// The files that may be a file deleted.
    bytes: HashSet<[u8; 32]>,
    /// There was too much to look at.
    unknown: bool,
}

impl Compared {
    fn take(&mut self, path: &str, verdict: Verdict) {
        match verdict {
            Verdict::Same => {}
            Verdict::Changed(change) => self.changes.push(change),
            Verdict::Clash => self.clashes.push(path.to_owned()),
            Verdict::Online => {
                self.clashes.push(path.to_owned());
                self.online.push(path.to_owned());
            }
            Verdict::Left(why) => self.left.push(Left {
                path: path.to_owned(),
                why,
            }),
        }
    }
}

/// The new bytes of a file, with the ends of lines it had when they were
/// all the same: a tool that writes them its own way does not change every
/// line. As they are when nothing else changed: it is what was asked for.
fn as_written(before: &[u8], after: Vec<u8>) -> Vec<u8> {
    let (Ok(was), Ok(now)) = (decode(before), decode(&after)) else {
        return after;
    };
    let wide = |e| matches!(e, Encoding::Utf16Le | Encoding::Utf16Be);
    if was.text == now.text || wide(was.encoding) || wide(now.encoding) {
        return after;
    }
    // The bytes, not the text: the encoding is the one of the agent.
    let crlf = |bytes: &[u8]| bytes.windows(2).filter(|w| w == b"\r\n").count();
    let ends = |bytes: &[u8]| bytes.iter().filter(|b| **b == b'\n').count();
    let (all, long) = (ends(before), crlf(before));
    if all == 0 || (long != 0 && long != all) {
        return after;
    }
    let mut out = Vec::with_capacity(after.len());
    for (i, byte) in after.iter().enumerate() {
        match byte {
            b'\r' if after.get(i + 1) == Some(&b'\n') => {}
            b'\n' if long != 0 => out.extend(b"\r\n"),
            _ => out.push(*byte),
        }
    }
    out
}

/// The folders a path is in, the nearest first.
fn parents(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(path.rsplit_once('/'), |(p, _)| p.rsplit_once('/')).map(|(p, _)| p)
}

/// What tells a file from another on this computer, whatever its name.
#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

/// What tells a file from another on this computer, whatever its name: its
/// path, as the disk has it.
#[cfg(not(unix))]
fn identity(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

/// Calls `each` with every file at `path`, a file or a folder, whatever its
/// name: its path as shown, the one on the disk, and its size, none for what
/// is not a file. False when it could not all be seen.
fn each_file(
    root: &Path,
    path: &str,
    cancel: &AtomicBool,
    each: &mut impl FnMut(&str, &Path, u64),
) -> bool {
    let full = at(root, path);
    let Ok(meta) = std::fs::symlink_metadata(&full) else {
        return true;
    };
    let mut places = vec![(path.to_owned(), full, meta)];
    while let Some((shown, full, meta)) = places.pop() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        if !meta.is_dir() {
            each(&shown, &full, if meta.is_file() { meta.len() } else { 0 });
            continue;
        }
        let Ok(inside) = std::fs::read_dir(full) else {
            return false;
        };
        for entry in inside {
            // The size of the entry itself, no link followed.
            let Some((entry, meta)) = entry.ok().and_then(|e| {
                let meta = std::fs::symlink_metadata(e.path()).ok()?;
                Some((e, meta))
            }) else {
                return false;
            };
            let name = entry.file_name();
            places.push((joined(&shown, &name.to_string_lossy()), entry.path(), meta));
        }
    }
    true
}

/// A name in a folder, from their relative paths.
fn joined(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// What Git ignores in the project, by each of its repositories.
#[derive(Debug, Clone, Default)]
struct Rules {
    /// The repositories inside the project, by their folders.
    inner: Vec<String>,
    /// The folders ignored, as Git writes them.
    folders: HashSet<String>,
}

impl Rules {
    /// Takes in a repository of the project.
    fn learn(&mut self, project: &Path, folder: &str) {
        let full = at(project, folder);
        for ignored in vyron_git::ignored_folders(&full) {
            if let Some(path) = ignored.strip_prefix(&full).ok().and_then(slashed) {
                self.folders.insert(joined(folder, &path));
            }
        }
        if !folder.is_empty() {
            self.inner.push(folder.to_owned());
        }
    }

    fn folder(&self, path: &str) -> bool {
        self.folders
            .contains(vyron_git::as_git_writes(path).as_ref())
    }

    /// The files, among `files`, that stay aside: each repository tells for
    /// its own. When the one of the project cannot, there is no copy, rather
    /// than one with what the person keeps out of Git.
    fn among(&self, project: &Path, files: &[String]) -> Result<HashMap<String, Why>, Problem> {
        let mut asked: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for file in files {
            let of = parents(file).find(|p| self.inner.iter().any(|i| i == p));
            let of = of.unwrap_or_default();
            let name = if of.is_empty() {
                file
            } else {
                &file[of.len() + 1..]
            };
            asked.entry(of).or_default().push(name.to_owned());
        }
        let mut aside = HashMap::new();
        for (of, names) in asked {
            match vyron_git::ignored_among(&at(project, of), &names) {
                Ok(ignored) => aside.extend(
                    ignored
                        .into_iter()
                        .map(|name| (joined(of, &name), Why::Ignored)),
                ),
                Err(e) if of.is_empty() => return Err(Problem::Disk(e.to_string())),
                Err(_) => aside.extend(
                    names
                        .into_iter()
                        .map(|name| (joined(of, &name), Why::Unreadable)),
                ),
            }
        }
        Ok(aside)
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        vyron_git::trust::forget(&self.folder);
        if remove(&self.folder) {
            let _ = std::fs::remove_file(&self.lock_path);
        }
    }
}

/// An empty folder of VYRON, for an agent that is only tried: it has nothing
/// of any project. It is removed when this is dropped, with all the agent
/// wrote there: the agent must be stopped before.
#[derive(Debug)]
pub(crate) struct Bare {
    /// Held locked as long as the folder is in use, for [`sweep`].
    _lock: File,
    lock_path: PathBuf,
    folder: PathBuf,
}

impl Bare {
    /// Makes one in `place`. `None` when `place` is in `project`, the folder
    /// open: the agent would work in it.
    pub(crate) fn make(place: &Path, project: Option<&Path>) -> std::io::Result<Option<Bare>> {
        let place = std::path::absolute(place)?;
        // Gone since it was opened, it holds nothing.
        let real = project.map(|p| p.canonicalize().unwrap_or_else(|_| p.to_owned()));
        if !make_outside(&place, real.as_deref())? {
            return Ok(None);
        }
        sweep(&place);
        let (lock, lock_path) = lock_new(&place)?;
        let bare = Bare {
            _lock: lock,
            folder: lock_path.with_extension(""),
            lock_path,
        };
        // From here, it goes away with `bare`.
        private_folder(&bare.folder)?;
        Ok(Some(bare))
    }

    /// The folder.
    pub(crate) fn path(&self) -> &Path {
        &self.folder
    }
}

impl Drop for Bare {
    fn drop(&mut self) {
        if remove(&self.folder) {
            let _ = std::fs::remove_file(&self.lock_path);
        }
    }
}

/// Makes the folder `place`, unless it would be in the project, given as the
/// disk has it: whether it is there. Asked before the place is made, for
/// nothing to be made in the project, and after, for the links.
fn make_outside(place: &Path, project: Option<&Path>) -> std::io::Result<bool> {
    let place = std::path::absolute(place)?;
    let outside = || {
        let there = place.ancestors().find_map(|p| p.canonicalize().ok());
        !(there.zip(project)).is_some_and(|(there, project)| there.starts_with(project))
    };
    if !outside() {
        return Ok(false);
    }
    std::fs::create_dir_all(&place)?;
    Ok(outside())
}

/// Removes the copies that a VYRON stopped short left in `place`, not those
/// in use. How many.
pub fn sweep(place: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(place) else {
        return 0;
    };
    let mut removed = 0;
    for path in entries.filter_map(Result::ok).map(|e| e.path()) {
        if path.extension() != Some(LOCK.as_ref()) {
            continue;
        }
        let Ok(lock) = File::open(&path) else {
            continue;
        };
        if lock.try_lock().is_ok() && remove(&path.with_extension("")) {
            let _ = std::fs::remove_file(&path);
            removed += 1;
        }
    }
    removed
}

/// What came of a file.
enum Verdict {
    Same,
    Changed(Change),
    Clash,
    /// A clash with a file that is only online.
    Online,
    Left(Why),
}

/// The extension of the files that say a copy is in use.
const LOCK: &str = "lock";

/// A new file of `place`, locked, whose name without its extension is free
/// for a folder.
fn lock_new(place: &Path) -> std::io::Result<(File, PathBuf)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // A name is never used twice, the number of the program can be: what is
    // swept by its name is then what was seen.
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |t| t.as_nanos());
    loop {
        let name = format!(
            "{}-{now}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = place.join(format!("{name}.{LOCK}"));
        let file = match File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => continue,
            Err(TryLockError::Error(e)) => {
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        }
        // Another VYRON may have swept it before it was locked.
        if path.exists() && !place.join(&name).exists() {
            return Ok((file, path));
        }
    }
}

/// What makes Git run programs in each of these repositories of the
/// project, by their folders: its settings and its hooks. Not what is out of
/// the project.
fn run_by_git(project: &Path, repositories: &[String]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for repository in repositories {
        let own = joined(repository, ".git");
        let git = match look(project, &own) {
            Look::Folder => own,
            // The one of a submodule is a file that says where it is.
            Look::File => {
                let elsewhere = git_folder(project, &own);
                out.insert(own);
                match elsewhere {
                    Some(folder) => folder,
                    None => continue,
                }
            }
            Look::Not(_) => {
                out.insert(own);
                continue;
            }
            Look::Missing => continue,
        };
        let mut names = vec!["config".to_owned(), "config.worktree".to_owned()];
        let hooks = joined(&git, "hooks");
        match look(project, &hooks) {
            Look::Folder => {
                let inside = std::fs::read_dir(at(project, &hooks));
                names.extend(
                    (inside.into_iter().flatten().flatten())
                        .map(|hook| format!("hooks/{}", hook.file_name().to_string_lossy())),
                );
            }
            Look::Not(_) => names.push("hooks".to_owned()),
            Look::File | Look::Missing => {}
        }
        let paths = names.iter().map(|name| joined(&git, name));
        out.extend(paths.filter(|path| matches!(look(project, path), Look::File | Look::Not(_))));
    }
    out
}

/// The folder a file `.git` leads to, relative to the project; none when it
/// is out of it.
fn git_folder(project: &Path, file: &str) -> Option<String> {
    let full = at(project, file);
    let text = read(&full, 64 << 10).ok()?;
    let text = String::from_utf8(text).ok()?;
    let folder = text.strip_prefix("gitdir:")?.trim();
    let folder = full.parent()?.join(folder).canonicalize().ok()?;
    slashed(folder.strip_prefix(project.canonicalize().ok()?).ok()?)
}

/// Makes a folder only the person can open.
fn private_folder(path: &Path) -> std::io::Result<()> {
    #[allow(unused_mut, reason = "changed on Unix")]
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        make.mode(0o700);
    }
    make.create(path)
}

/// Gives a copied file the right to run, if the original has it.
#[cfg(unix)]
fn keep_executable(from: &Path, to: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::metadata(from).is_ok_and(|m| m.permissions().mode() & 0o100 != 0) {
        let _ = std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o700));
    }
}

#[cfg(not(unix))]
fn keep_executable(_: &Path, _: &Path) {}

/// Removes a folder and all it holds, the folders closed by the agent
/// included; links are removed, not followed. Whether nothing is left.
fn remove(folder: &Path) -> bool {
    let gone = || std::fs::symlink_metadata(folder).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    if std::fs::remove_dir_all(folder).is_ok() || gone() {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut folders = vec![folder.to_path_buf()];
        while let Some(f) = folders.pop() {
            let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o700));
            let inside = std::fs::read_dir(&f).into_iter().flatten().flatten();
            folders.extend(
                inside
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .map(|e| e.path()),
            );
        }
    }
    std::fs::remove_dir_all(folder).is_ok() || gone()
}

/// Stops when the person asks.
fn stopped(cancel: &AtomicBool) -> Result<(), Problem> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Problem::Cancelled);
    }
    Ok(())
}

/// A path relative to `root`, with `/`, on the disk.
fn at(root: &Path, path: &str) -> PathBuf {
    path.split('/')
        .filter(|p| !p.is_empty())
        .fold(root.to_path_buf(), |full, part| full.join(part))
}

/// A relative path with `/`; none if it is not text.
fn slashed(path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path.iter().map(|p| p.to_str()).collect();
    Some(parts?.join("/"))
}

/// The bytes of a file of `most` bytes at most.
fn read(path: &Path, most: u64) -> Result<Vec<u8>, Why> {
    use std::io::Read;
    let file = File::open(path).map_err(|_| Why::Unreadable)?;
    let mut bytes = Vec::new();
    // Not the size it says: it may still grow.
    file.take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Why::Unreadable)?;
    if bytes.len() as u64 > most {
        return Err(Why::TooLarge);
    }
    Ok(bytes)
}

/// What is at a path.
enum Look {
    Missing,
    File,
    Folder,
    Not(Why),
}

/// What is at a path of `root`, no link followed on the way.
fn look(root: &Path, path: &str) -> Look {
    let mut full = root.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        full.push(part);
        let kind = match std::fs::symlink_metadata(&full) {
            Ok(m) => m.file_type(),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Look::Missing;
            }
            Err(_) => return Look::Not(Why::Unreadable),
        };
        if kind.is_symlink() {
            return Look::Not(Why::Link);
        }
        if parts.peek().is_none() {
            if kind.is_file() {
                return Look::File;
            }
            return if kind.is_dir() {
                Look::Folder
            } else {
                Look::Not(Why::NotAFile)
            };
        } else if !kind.is_dir() {
            return Look::Missing;
        }
    }
    Look::Missing
}

/// What a folder holds.
#[derive(Default)]
struct Walk {
    /// The files, by their relative paths, sorted.
    files: Vec<String>,
    left: Vec<Left>,
    /// What tells those left that Git, or their names, do not rule out.
    signs: BTreeSet<(String, Sign)>,
    /// The folders that are repositories.
    repositories: Vec<String>,
    /// There are more files than asked for.
    cut: bool,
}

/// The files under `root`, without what `exclude` names nor the folders the
/// `rules` ignore, no link followed. In the project, `learn` takes in the
/// rules of its repositories on the way.
fn walk(
    root: &Path,
    exclude: &Exclude,
    rules: &mut Rules,
    learn: bool,
    most: usize,
    cancel: &AtomicBool,
) -> Result<Walk, Problem> {
    let mut out = Walk::default();
    let mut folders = vec![String::new()];
    'folders: while let Some(folder) = folders.pop() {
        stopped(cancel)?;
        let inside: Vec<_> = match std::fs::read_dir(at(root, &folder)) {
            Ok(inside) => inside.filter_map(Result::ok).collect(),
            Err(e) if folder.is_empty() => return Err(e.into()),
            Err(_) => {
                out.signs.insert((folder.clone(), Sign::Folder));
                out.left.push(Left {
                    path: folder,
                    why: Why::Unreadable,
                });
                continue;
            }
        };
        let has = |name: &str| inside.iter().any(|e| e.file_name() == name);
        // How Git itself knows its folders: one can have any name.
        if has("HEAD") && has("objects") && has("refs") {
            out.signs.insert((folder.clone(), Sign::Folder));
            out.left.push(Left {
                path: folder,
                why: Why::Git,
            });
            continue;
        }
        // The marks a tool leaves in what it can make again: a virtual
        // environment of Python, and `https://bford.info/cachedir/`.
        if !folder.is_empty() && (has("pyvenv.cfg") || has("CACHEDIR.TAG")) {
            out.left.push(Left {
                path: folder,
                why: Why::Built,
            });
            continue;
        }
        if learn && (folder.is_empty() || has(".git")) {
            rules.learn(root, &folder);
        }
        if has(".git") {
            out.repositories.push(folder.clone());
        }
        for entry in inside {
            let name = entry.file_name();
            if name == ".git" {
                continue;
            }
            let shown = name.to_string_lossy();
            let path = joined(&folder, &shown);
            let kind = entry.file_type();
            let why = match &kind {
                _ if name.to_str().is_none() => Why::Name,
                _ if is_git_folder(&shown) => Why::Git,
                _ if exclude.matches(&shown) => Why::Excluded,
                Err(_) => Why::Unreadable,
                Ok(k) if k.is_symlink() => Why::Link,
                Ok(k) if k.is_dir() && rules.folder(&path) => Why::Ignored,
                Ok(k) if k.is_dir() => {
                    folders.push(path);
                    continue;
                }
                Ok(k) if k.is_file() => {
                    if out.files.len() == most {
                        out.cut = true;
                        break 'folders;
                    }
                    out.files.push(path);
                    continue;
                }
                Ok(_) => Why::NotAFile,
            };
            if !matches!(why, Why::Excluded | Why::Ignored)
                && let Some(sign) = Sign::of(&entry.path())
            {
                out.signs.insert((path.clone(), sign));
            }
            out.left.push(Left { path, why });
        }
    }
    out.files.sort();
    out.left.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::tests::{revert, write};
    use crate::review::{self, Written};
    use std::sync::atomic::AtomicBool;
    use vyron_filesystem::copies::{self, Keeper};

    static GO: AtomicBool = AtomicBool::new(false);

    /// A project and a place for its copies, removed at the end.
    struct Bench {
        dir: PathBuf,
        project: PathBuf,
        place: PathBuf,
    }

    impl Bench {
        fn new(name: &str) -> Bench {
            let dir = std::env::temp_dir()
                .join(format!("vyron-agent-aside-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let project = dir.join("shop");
            std::fs::create_dir_all(&project).unwrap();
            let place = dir.join("copies");
            let bench = Bench {
                dir,
                project,
                place,
            };
            bench.put("src/cart.rs", "one\ntwo\nthree\n");
            bench.put("README.md", "# Shop\r\n");
            bench
        }

        /// A project that is a repository; none where there is no git.
        fn with_git(name: &str) -> Option<Bench> {
            let bench = Bench::new(name);
            vyron_git::available().then(|| {
                vyron_git::init(&bench.project).unwrap();
                bench
            })
        }

        fn put(&self, path: &str, text: &str) {
            put(&self.project, path, text);
        }

        fn copy(&self) -> Aside {
            Aside::make(&self.project, &self.place, &[], &GO).unwrap()
        }

        fn copy_within(&self, limits: Limits) -> Result<Aside, Problem> {
            Aside::make_within(&self.project, &self.place, &[], &GO, limits)
        }

        /// Where the files of the project are kept before they change.
        fn keeper(&self) -> Keeper {
            Keeper::new(self.dir.join(copies::FOLDER), &self.project, "")
        }

        /// What is in the place of the copies.
        fn places(&self) -> usize {
            std::fs::read_dir(&self.place).map_or(0, |d| d.count())
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn put(root: &Path, path: &str, text: &str) {
        let full = at(root, path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }

    fn left(list: &[Left]) -> Vec<(&str, Why)> {
        list.iter().map(|l| (l.path.as_str(), l.why)).collect()
    }

    fn paths(compared: &Compared) -> Vec<&str> {
        compared.changes.iter().map(|c| c.path.as_str()).collect()
    }

    /// Another agent wrote in the project: the copy starts again from it, but
    /// for what this agent changed.
    #[test]
    fn a_copy_catches_up_with_the_project() {
        let Some(b) = Bench::with_git("catch-up") else {
            return;
        };
        b.put(".gitignore", "out/\n");
        b.put("old.txt", "old\n");
        b.put("both.txt", "one\n");
        let mut copy = b.copy();
        assert!(copy.catch_up(&GO).unwrap().is_empty());
        put(copy.root(), "both.txt", "mine\n");
        put(copy.root(), "mine.txt", "mine\n");
        b.put("src/cart.rs", "ONE\ntwo\nthree\n");
        b.put("both.txt", "theirs\n");
        b.put("mine.txt", "theirs\n");
        b.put("web/new.js", "new\n");
        b.put("out/big.bin", "made\n");
        b.put(".env", "KEY=1\n");
        std::fs::remove_file(at(&b.project, "old.txt")).unwrap();
        let brought = copy.catch_up(&GO).unwrap();
        let mut brought: Vec<_> = brought.iter().map(String::as_str).collect();
        brought.sort_unstable();
        assert_eq!(brought, ["old.txt", "src/cart.rs", "web/new.js"]);
        let text = |path: &str| std::fs::read_to_string(at(copy.root(), path)).ok();
        assert_eq!(text("src/cart.rs").as_deref(), Some("ONE\ntwo\nthree\n"));
        assert_eq!(text("web/new.js").as_deref(), Some("new\n"));
        assert_eq!(text("both.txt").as_deref(), Some("mine\n"));
        for path in ["old.txt", "out/big.bin", ".env"] {
            assert_eq!(text(path), None, "{path}");
        }
        // What the others did is not told as the work of this one.
        put(copy.root(), "src/cart.rs", "ONE\ntwo\nTHREE\n");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["src/cart.rs"]);
        let mut clashes = done.clashes.clone();
        clashes.sort_unstable();
        assert_eq!(clashes, ["both.txt", "mine.txt"]);
        assert!(copy.catch_up(&GO).unwrap().is_empty());
    }

    #[test]
    fn what_is_made_where_a_file_is_only_online_is_a_clash() {
        let b = Bench::new("online");
        let files = ["docs/guide.md", "web/a/b.js", "src/tax.rs"].map(PathBuf::from);
        let root = b.project.canonicalize().unwrap();
        let away = Away::new(&root, &files, false, |name| name.into());
        let mut copy = b.copy();
        copy.keep_away(Arc::new(away));
        // Nothing made: what is missing is not told as deleted.
        assert_eq!(copy.compare(&GO).unwrap(), Compared::default());
        put(copy.root(), "docs/guide.md", "mine\n");
        // Where a folder is, and under what is a file.
        put(copy.root(), "web/a", "mine\n");
        put(copy.root(), "src/tax.rs/more.rs", "mine\n");
        // Beside them.
        put(copy.root(), "docs/new.md", "new\n");
        put(copy.root(), "src/cart.rs", "ONE\ntwo\nthree\n");
        let done = copy.compare(&GO).unwrap();
        let online = ["docs/guide.md", "src/tax.rs/more.rs", "web/a"];
        assert_eq!(done.clashes, online);
        assert_eq!(done.online, online);
        assert_eq!(paths(&done), ["docs/new.md", "src/cart.rs"]);

        // Downloaded since: the person's file is there, a clash like others.
        b.put("docs/guide.md", "# Guide\n");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(done.clashes, online);
        assert_eq!(done.online, online[1..]);
    }

    #[test]
    fn the_changes_of_the_copy_are_reviewed_then_written() {
        let b = Bench::new("round");
        b.put("old.txt", "old");
        let copy = b.copy();
        assert_eq!(copy.files(), 3);
        assert_eq!(copy.root().file_name().unwrap(), "shop");
        assert_eq!(copy.compare(&GO).unwrap(), Compared::default());
        put(copy.root(), "src/cart.rs", "ONE\ntwo\nthree\nfour\n");
        put(copy.root(), "src/new/tax.rs", "tax\n");
        std::fs::remove_file(copy.root().join("old.txt")).unwrap();
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["old.txt", "src/cart.rs", "src/new/tax.rs"]);
        assert_eq!((done.clashes.len(), done.left.len()), (0, 0));
        // Nothing is written yet.
        assert!(b.project.join("old.txt").exists());
        assert!(!b.project.join("src/new").exists());
        // One piece of two, then the others whole.
        let written = write(
            &b.project,
            &done.changes[1],
            &[true, false],
            &b.keeper(),
            false,
        )
        .unwrap();
        assert!(matches!(written, Written::Done(_)));
        for i in [0, 2] {
            write(&b.project, &done.changes[i], &[true], &b.keeper(), false).unwrap();
        }
        let now = |p: &str| std::fs::read_to_string(at(&b.project, p)).ok();
        assert_eq!(now("src/cart.rs").unwrap(), "ONE\ntwo\nthree\n");
        assert_eq!(now("src/new/tax.rs").unwrap(), "tax\n");
        assert_eq!(now("old.txt"), None);
        assert_eq!(now("README.md").unwrap(), "# Shop\r\n");
    }

    #[test]
    fn a_file_becomes_a_folder() {
        let b = Bench::new("folder");
        b.put("util", "x");
        let copy = b.copy();
        std::fs::remove_file(copy.root().join("util")).unwrap();
        put(copy.root(), "util/a.rs", "a");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["util", "util/a.rs"]);
        for c in &done.changes {
            write(&b.project, c, &[true], &b.keeper(), false).unwrap();
        }
        assert!(b.project.join("util/a.rs").is_file());
    }

    #[test]
    fn the_copies_of_vyron_are_not_given() {
        let b = Bench::new("store");
        b.put("data/vyron-agent-copies/1/2/1", "KEY=demo");
        let copy = b.copy();
        let store = "data/vyron-agent-copies";
        assert_eq!(left(copy.left()), [(store, Why::Excluded)]);
        assert!(!copy.root().join(store).exists());
    }

    #[test]
    fn what_is_private_or_ignored_is_not_given() {
        let Some(b) = Bench::with_git("private") else {
            return;
        };
        b.put(".gitignore", "*.log\nout/\n");
        b.put(".env", "KEY=demo");
        b.put(".env.example", "KEY=");
        b.put("certs/site.pem", "demo");
        b.put("debug.log", "demo");
        b.put("out/deep/a.js", "a");
        b.put("node_modules/x/index.js", "x");
        let copy = b.copy();
        assert_eq!(
            left(copy.left()),
            [
                (".env", Why::Private),
                ("certs/site.pem", Why::Private),
                ("debug.log", Why::Ignored),
                ("node_modules", Why::Excluded),
                ("out", Why::Ignored),
            ]
        );
        for absent in [".git", ".env", "certs", "debug.log", "out", "node_modules"] {
            assert!(!copy.root().join(absent).exists(), "{absent}");
        }
        assert!(copy.root().join(".env.example").exists());
        // What was kept from the agent is not deleted by it.
        assert_eq!(copy.compare(&GO).unwrap(), Compared::default());
        // It cannot write over it either, nor choose what is ignored.
        put(copy.root(), ".env", "KEY=other");
        put(copy.root(), ".gitignore", "");
        put(copy.root(), "new.log", "log");
        put(copy.root(), "out/b.js", "b");
        put(copy.root(), ".git/hooks/pre-commit", "demo");
        put(copy.root(), "sub/.GIT/config", "demo");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), [".gitignore"]);
        assert_eq!(done.clashes, [".env"]);
        assert_eq!(
            left(&done.left),
            [
                ("new.log", Why::Ignored),
                ("out", Why::Ignored),
                ("sub/.GIT", Why::Git),
            ]
        );
    }

    #[test]
    fn what_a_tool_can_make_again_is_not_given_nor_taken() {
        let b = Bench::new("built");
        b.put("a.txt", "a");
        b.put("env/pyvenv.cfg", "home = /usr/bin");
        b.put("env/bin/activate", "demo");
        let copy = b.copy();
        assert_eq!(left(copy.left()), [("env", Why::Built)]);
        assert!(!copy.root().join("env").exists());
        // What is installed there to run the tests is not proposed.
        put(copy.root(), "env/pyvenv.cfg", "home = /usr/bin");
        put(copy.root(), "env/lib/x.py", "x");
        put(copy.root(), ".ruff_cache/CACHEDIR.TAG", "Signature");
        put(copy.root(), ".ruff_cache/0/a", "a");
        put(copy.root(), "b.txt", "b");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["b.txt"]);
        assert_eq!(done.clashes, [""; 0]);
        assert_eq!(
            left(&done.left),
            [(".ruff_cache", Why::Built), ("env", Why::Built)]
        );
    }

    #[test]
    fn what_changed_on_both_sides_is_a_clash() {
        let b = Bench::new("clash");
        for f in ["both", "same", "mine", "gone", "gone-changed"] {
            b.put(f, "before");
        }
        let copy = b.copy();
        for (path, agent, person) in [
            ("both", "agent", "person"),
            ("same", "alike", "alike"),
            ("made", "agent", "person"),
        ] {
            put(copy.root(), path, agent);
            b.put(path, person);
        }
        b.put("mine", "person");
        for f in ["gone", "gone-changed"] {
            std::fs::remove_file(copy.root().join(f)).unwrap();
        }
        std::fs::remove_file(b.project.join("gone")).unwrap();
        b.put("gone-changed", "person");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), Vec::<&str>::new());
        assert_eq!(done.clashes, ["both", "gone-changed", "made"]);
    }

    /// Accepts all the changes of a copy, in their order.
    fn accept(b: &Bench, done: &Compared) -> Vec<Change> {
        let keeper = b.keeper();
        let write = |c| {
            let all = vec![true; review::pieces(c).len()];
            match write(&b.project, c, &all, &keeper, false) {
                Ok(Written::Done(change)) => change,
                other => panic!("{}: {other:?}", c.path),
            }
        };
        done.changes.iter().map(write).collect()
    }

    #[test]
    fn a_file_and_a_folder_change_places_and_come_back() {
        let b = Bench::new("places");
        b.put("util", "x");
        b.put("lib/deep/a.rs", "a");
        let copy = b.copy();
        std::fs::remove_file(copy.root().join("util")).unwrap();
        put(copy.root(), "util/a.rs", "in util");
        std::fs::remove_dir_all(copy.root().join("lib")).unwrap();
        put(copy.root(), "lib", "one file");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["lib/deep/a.rs", "util", "lib", "util/a.rs"]);
        let written = accept(&b, &done);
        let now = |p: &str| std::fs::read_to_string(at(&b.project, p)).unwrap();
        assert_eq!(
            (now("lib"), now("util/a.rs")),
            ("one file".into(), "in util".into())
        );
        for change in written.iter().rev() {
            revert(&b.project, change, &b.keeper(), false).unwrap();
        }
        assert_eq!(
            (now("util"), now("lib/deep/a.rs")),
            ("x".into(), "a".into())
        );
    }

    #[test]
    fn a_folder_that_stays_keeps_its_files() {
        let b = Bench::new("stays");
        b.put("lib/a.rs", "a");
        b.put("lib/.env", "KEY=demo");
        b.put("doc", "doc");
        let copy = b.copy();
        std::fs::remove_dir_all(copy.root().join("lib")).unwrap();
        put(copy.root(), "lib", "one file");
        // The person changed the file the agent makes a folder of.
        std::fs::remove_file(copy.root().join("doc")).unwrap();
        put(copy.root(), "doc/a.md", "a");
        b.put("doc", "changed");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(done.changes, []);
        assert_eq!(done.clashes, ["doc", "doc/a.md", "lib", "lib/a.rs"]);
    }

    #[test]
    fn what_is_moved_out_of_reach_is_not_deleted() {
        let b = Bench::new("moved");
        b.put("guide.md", "the guide");
        b.put("notes.md", "the notes");
        b.put("empty", "");
        b.put("logo-a.svg", "the logo");
        b.put("logo-b.svg", "the logo");
        let copy = b.copy();
        let mv = |from: &str, to: &str| {
            let to = at(copy.root(), to);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::rename(copy.root().join(from), to).unwrap();
        };
        mv("guide.md", "target/doc/guide.md");
        mv("notes.md", "docs/notes.md");
        mv("empty", "target/empty");
        // One of two that are the same goes to a place left aside.
        mv("logo-a.svg", "target/logo.svg");
        // A copy of what comes back elsewhere is not a loss.
        put(copy.root(), "target/notes.md", "the notes");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(
            paths(&done),
            ["empty", "logo-a.svg", "notes.md", "docs/notes.md"]
        );
        assert_eq!(
            left(&done.left),
            [("guide.md", Why::Moved), ("target", Why::Excluded)]
        );
    }

    /// A folder that is a link in the project, a name that is not text:
    /// nothing comes back from them.
    #[cfg(unix)]
    #[test]
    fn what_is_moved_behind_a_link_or_a_strange_name_is_not_deleted() {
        use std::os::unix::ffi::OsStrExt;
        let b = Bench::new("moved-link");
        std::fs::create_dir_all(b.dir.join("outside")).unwrap();
        std::os::unix::fs::symlink(b.dir.join("outside"), b.project.join("docs")).unwrap();
        let copy = b.copy();
        std::fs::create_dir(copy.root().join("docs")).unwrap();
        std::fs::rename(
            copy.root().join("README.md"),
            copy.root().join("docs/README.md"),
        )
        .unwrap();
        let done = copy.compare(&GO).unwrap();
        assert_eq!(done.changes, []);
        assert_eq!(
            left(&done.left),
            [("README.md", Why::Moved), ("docs/README.md", Why::Link)]
        );
        drop(copy);
        let copy = b.copy();
        let strange = std::ffi::OsStr::from_bytes(b"not\xe9s.md");
        // macOS refuses such a name.
        if std::fs::rename(copy.root().join("README.md"), copy.root().join(strange)).is_ok() {
            let done = copy.compare(&GO).unwrap();
            assert_eq!(done.changes, []);
            assert!(left(&done.left).contains(&("README.md", Why::Moved)));
        }
    }

    #[test]
    fn a_move_past_the_limit_is_not_deleted() {
        let b = Bench::new("moved-limit");
        b.put("art/a.bin", "aaaaaaaaaa");
        b.put("art/b.bin", "bbbbbbbbbb");
        let limits = Limits {
            changes: 35,
            ..LIMITS
        };
        let copy = b.copy_within(limits).unwrap();
        std::fs::rename(copy.root().join("art"), copy.root().join("media")).unwrap();
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["art/a.bin", "media/a.bin"]);
        assert_eq!(
            left(&done.left),
            [("art/b.bin", Why::Moved), ("media/b.bin", Why::TooLarge)]
        );
    }

    #[test]
    fn the_writing_of_a_file_is_kept() {
        let b = Bench::new("writing");
        b.put("a.txt", "one\r\ntwo\r\n");
        b.put("b.txt", "one\r\ntwo\r\n");
        let copy = b.copy();
        put(copy.root(), "a.txt", "ONE\ntwo\n");
        // Only the ends of the lines: what was asked for, then.
        put(copy.root(), "b.txt", "one\ntwo\n");
        accept(&b, &copy.compare(&GO).unwrap());
        let now = |p: &str| std::fs::read_to_string(at(&b.project, p)).unwrap();
        assert_eq!(now("a.txt"), "ONE\r\ntwo\r\n");
        assert_eq!(now("b.txt"), "one\ntwo\n");
        // Ends that were not all the same are not touched.
        let mixed = b"a\r\nb\r\nnew\r\nc\nd\n".to_vec();
        assert_eq!(as_written(b"a\r\nb\r\nc\nd\n", mixed.clone()), mixed);
        // Nor is the encoding the agent chose, with what declares it.
        let utf8 = "charset=utf-8\ncafé\n".as_bytes().to_vec();
        assert_eq!(
            as_written(b"charset=iso-8859-1\ncaf\xe9\n", utf8.clone()),
            utf8
        );
    }

    #[test]
    fn another_spelling_is_not_another_file() {
        let b = Bench::new("spelling");
        let copy = b.copy();
        let from = copy.root().join("README.md");
        std::fs::rename(&from, copy.root().join("Readme.md")).unwrap();
        put(copy.root(), "Readme.md", "# Store\r\n");
        let done = copy.compare(&GO).unwrap();
        if b.project.join("readme.MD").exists() {
            // This disk does not tell them apart: one file, changed once.
            assert_eq!(paths(&done), ["README.md"]);
            assert_eq!(left(&done.left), [("Readme.md", Why::Name)]);
        } else {
            assert_eq!(paths(&done), ["README.md", "Readme.md"]);
        }
        assert_eq!(done.clashes, Vec::<String>::new());
    }

    /// Two names of one file, as a link of the disk makes them, stand for a
    /// disk that does not tell upper case from lower case.
    #[cfg(unix)]
    #[test]
    fn a_name_of_the_same_file_is_not_a_deletion() {
        let b = Bench::new("same-file");
        let copy = b.copy();
        // The disk of a Mac is such a disk already: the name is taken there.
        if !b.project.join("Readme.md").exists() {
            std::fs::hard_link(b.project.join("README.md"), b.project.join("Readme.md")).unwrap();
        }
        std::fs::rename(copy.root().join("README.md"), copy.root().join("Readme.md")).unwrap();
        let done = copy.compare(&GO).unwrap();
        assert_eq!(done.changes, []);
        assert_eq!(left(&done.left), [("Readme.md", Why::Name)]);
        // Changed too: one change, under the name of the project.
        put(copy.root(), "Readme.md", "# Store\r\n");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["README.md"]);
        assert_eq!(done.clashes, Vec::<String>::new());
    }

    #[test]
    fn each_repository_tells_what_it_ignores() {
        if !vyron_git::available() {
            return;
        }
        // The folder opened is not one itself.
        let b = Bench::new("inner");
        std::fs::create_dir_all(b.project.join("api")).unwrap();
        vyron_git::init(&b.project.join("api")).unwrap();
        b.put("api/.gitignore", "local.json\nout/\n");
        b.put("api/.git/info/exclude", "mine.txt\n");
        for f in ["local.json", "mine.txt", "out/a.js", "main.rs"] {
            b.put(&format!("api/{f}"), "x");
        }
        b.put("local.json", "not in the repository");
        // One that git does not read stays aside whole.
        b.put("broken/.git", "gitdir: nowhere\n");
        b.put("broken/a.rs", "a");
        let copy = b.copy();
        assert_eq!(
            left(copy.left()),
            [
                ("api/local.json", Why::Ignored),
                ("api/mine.txt", Why::Ignored),
                ("api/out", Why::Ignored),
                ("broken/a.rs", Why::Unreadable),
            ]
        );
        assert!(copy.root().join("local.json").exists());
        put(copy.root(), "api/local.json", "agent");
        put(copy.root(), "api/new.rs", "new");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(paths(&done), ["api/new.rs"]);
        assert_eq!(left(&done.left), [("api/local.json", Why::Ignored)]);
    }

    #[test]
    fn a_folder_of_git_has_any_name() {
        let b = Bench::new("gitdata");
        for f in ["HEAD", "config", "objects/x", "refs/x"] {
            b.put(&format!("mirror/{f}"), "demo");
        }
        let copy = b.copy();
        assert_eq!(left(copy.left()), [("mirror", Why::Git)]);
        assert!(!copy.root().join("mirror").exists());
    }

    #[cfg(unix)]
    #[test]
    fn no_link_is_followed() {
        use std::os::unix::fs::symlink;
        let b = Bench::new("links");
        put(&b.dir, "outside/secret.txt", "outside");
        let outside = b.dir.join("outside");
        symlink(&outside, b.project.join("shared")).unwrap();
        let copy = b.copy();
        assert_eq!(left(copy.left()), [("shared", Why::Link)]);
        // The agent puts links in the place of files, and a folder in the
        // place of the link of the project.
        std::fs::remove_file(copy.root().join("README.md")).unwrap();
        symlink(outside.join("secret.txt"), copy.root().join("README.md")).unwrap();
        std::fs::remove_dir_all(copy.root().join("src")).unwrap();
        symlink(&outside, copy.root().join("src")).unwrap();
        put(copy.root(), "shared/new.txt", "agent");
        let done = copy.compare(&GO).unwrap();
        assert_eq!(done.changes, []);
        assert_eq!(
            left(&done.left),
            [
                ("README.md", Why::Link),
                ("shared/new.txt", Why::Link),
                ("src", Why::Link),
                ("src/cart.rs", Why::Link),
            ]
        );
        drop(copy);
        assert!(outside.join("secret.txt").exists());
    }

    #[test]
    fn a_link_of_the_project_does_not_stop_git() {
        #[cfg(unix)]
        if let Some(b) = Bench::with_git("link-git") {
            std::os::unix::fs::symlink("src", b.project.join("alias")).unwrap();
            let copy = b.copy();
            put(copy.root(), "alias/new.rs", "agent");
            let done = copy.compare(&GO).unwrap();
            assert_eq!(left(&done.left), [("alias/new.rs", Why::Link)]);
        }
    }

    #[test]
    fn the_limits_hold() {
        let b = Bench::new("limits");
        let few = Limits { files: 1, ..LIMITS };
        assert_eq!(b.copy_within(few).unwrap_err(), Problem::TooManyFiles);
        let light = Limits { copy: 10, ..LIMITS };
        assert_eq!(b.copy_within(light).unwrap_err(), Problem::TooLarge);
        assert_eq!(b.places(), 0, "nothing half copied stays");

        let small = Limits { file: 10, ..LIMITS };
        let copy = b.copy_within(small).unwrap();
        assert_eq!(left(copy.left()), [("src/cart.rs", Why::TooLarge)]);
        put(copy.root(), "big", "more than ten bytes");
        assert_eq!(
            left(&copy.compare(&GO).unwrap().left),
            [("big", Why::TooLarge)]
        );
        drop(copy);

        let two = Limits {
            files: 2,
            changes: 4,
            ..LIMITS
        };
        let copy = b.copy_within(two).unwrap();
        for f in ["a", "b", "c"] {
            put(copy.root(), f, "123");
        }
        let done = copy.compare(&GO).unwrap();
        assert!(done.cut);
        assert_eq!(done.changes.len(), 1);
        assert_eq!(
            left(&done.left),
            [("b", Why::TooLarge), ("c", Why::TooLarge)]
        );
    }

    #[test]
    fn it_stops_when_asked() {
        let b = Bench::new("stop");
        let stop = AtomicBool::new(true);
        let made = Aside::make(&b.project, &b.place, &[], &stop);
        assert_eq!(made.unwrap_err(), Problem::Cancelled);
        assert_eq!(b.places(), 0);
        let copy = b.copy();
        assert_eq!(copy.compare(&stop), Err(Problem::Cancelled));
    }

    #[test]
    fn a_copy_that_is_gone_deletes_nothing() {
        let b = Bench::new("gone");
        let copy = b.copy();
        std::fs::remove_dir_all(copy.root()).unwrap();
        assert_eq!(copy.compare(&GO), Err(Problem::Gone));
    }

    #[test]
    fn the_copy_is_never_in_the_project() {
        let b = Bench::new("inside");
        let made = Aside::make(&b.project, &b.project.join("copies"), &[], &GO);
        assert!(matches!(made, Err(Problem::Disk(_))));
        assert!(!b.project.join("copies").exists());
    }

    #[test]
    fn copies_left_behind_are_swept_not_those_in_use() {
        let b = Bench::new("sweep");
        let copy = b.copy();
        put(&b.place, "7-0/shop/a.txt", "left behind");
        put(&b.place, "7-0.lock", "");
        put(&b.place, "notes/keep.txt", "not a copy");
        assert_eq!(sweep(&b.place), 1);
        assert!(!b.place.join("7-0").exists());
        assert!(!b.place.join("7-0.lock").exists());
        assert!(b.place.join("notes/keep.txt").exists());
        assert!(copy.root().join("README.md").exists());
        drop(copy);
        assert_eq!(b.places(), 1);
        assert_eq!(sweep(&b.dir.join("nowhere")), 0);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_person_opens_the_copy_and_scripts_still_run() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let set = |p: &Path, m| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        };
        let b = Bench::new("rights");
        b.put("run.sh", "exit 0");
        set(&b.project.join("run.sh"), 0o755);
        let copy = b.copy();
        assert_eq!(mode(copy.root().parent().unwrap()), 0o700);
        assert_eq!(mode(&copy.root().join("run.sh")) & 0o100, 0o100);
        assert_eq!(mode(&copy.root().join("README.md")) & 0o100, 0);
        // A folder the agent closed goes away with the rest.
        set(&copy.root().join("src"), 0o000);
        drop(copy);
        assert_eq!(b.places(), 0);
    }

    #[test]
    fn what_changes_in_the_project_meanwhile_is_told() {
        let Some(b) = Bench::with_git("meanwhile") else {
            return;
        };
        b.put(".gitignore", "*.log\n.env\n");
        b.put(".env", "CITY=Lyon");
        b.put("gone.txt", "gone");
        b.put("old.log", "old");
        let copy = b.copy();
        assert_eq!(copy.meanwhile(&GO).unwrap().files, [""; 0]);
        // What the agent does in the copy is not in the project.
        put(copy.root(), "src/cart.rs", "changed");
        assert_eq!(copy.meanwhile(&GO).unwrap().files, [""; 0]);
        // The same size, for nothing but the bytes to tell.
        b.put("src/cart.rs", "one\ntwo\nTHREE\n");
        b.put(".env", "CITY=Metz");
        b.put("new.txt", "new");
        b.put(".git/hooks/pre-commit", "exit 1");
        b.put("sub/.env", "CITY=Nice");
        std::fs::remove_file(b.project.join("gone.txt")).unwrap();
        // Git ignores them: they change all the time.
        b.put("old.log", "older");
        b.put("new.log", "new");
        let expected = [
            ".env",
            ".git/hooks/pre-commit",
            "gone.txt",
            "new.txt",
            "src/cart.rs",
            "sub/.env",
        ];
        assert_eq!(copy.meanwhile(&GO).unwrap().files, expected);
        let stop = AtomicBool::new(true);
        assert_eq!(copy.meanwhile(&stop), Err(Problem::Cancelled));
    }

    #[test]
    fn what_was_not_copied_is_told_when_it_changes() {
        let Some(b) = Bench::with_git("meanwhile-left") else {
            return;
        };
        b.put(".gitignore", "*.db\nout\n");
        b.put("same.bin", "more than ten bytes");
        b.put("big.bin", "more than ten bytes");
        b.put("old.db", "more than ten bytes");
        b.put("tools/.env", "CITY=Lyon, more than ten bytes");
        let small = Limits { file: 10, ..LIMITS };
        let copy = b.copy_within(small).unwrap();
        assert_eq!(copy.meanwhile(&GO).unwrap(), Meanwhile::default());
        b.put("big.bin", "lost");
        b.put("old.db", "lost");
        b.put("tools/.env", "CITY=Metz");
        b.put("new.bin", "this one too is long");
        // The rules of now do not hide what was not ignored.
        b.put(".gitignore", "*.db\nout\nbig.bin\n");
        let expected = [".gitignore", "big.bin", "new.bin", "tools/.env"];
        assert_eq!(copy.meanwhile(&GO).unwrap().files, expected);
        std::fs::remove_file(b.project.join("same.bin")).unwrap();
        let files = copy.meanwhile(&GO).unwrap().files;
        assert!(files.contains(&"same.bin".to_owned()), "{files:?}");
    }

    #[test]
    fn too_many_new_files_in_the_project_are_told() {
        let b = Bench::new("meanwhile-cut");
        let few = Limits { files: 2, ..LIMITS };
        let copy = b.copy_within(few).unwrap();
        for i in 0..3 {
            b.put(&format!("new{i}"), "new");
        }
        let seen = copy.meanwhile(&GO).unwrap();
        assert!(seen.cut);
        assert!(!seen.files.is_empty());
        b.put("README.md", "changed");
        let files = copy.meanwhile(&GO).unwrap().files;
        assert!(files.contains(&"README.md".to_owned()), "{files:?}");
    }

    #[cfg(unix)]
    #[test]
    fn links_made_or_moved_in_the_project_are_told() {
        use std::os::unix::fs::symlink;
        let Some(b) = Bench::with_git("meanwhile-links") else {
            return;
        };
        let link = |to: &str, path: &str| {
            let full = b.project.join(path);
            let _ = std::fs::remove_file(&full);
            symlink(to, full).unwrap();
        };
        b.put(".gitignore", "result*\n.env\n");
        for path in ["same", "moved", "gone", "result"] {
            link("src", path);
        }
        let copy = b.copy();
        assert_eq!(copy.meanwhile(&GO).unwrap().files, [""; 0]);
        link("/etc", "moved");
        link("/etc", "new");
        link("/etc", ".env");
        link("/etc", "README.md");
        link("/etc", ".git/hooks/pre-push");
        std::fs::remove_file(b.project.join("gone")).unwrap();
        // Git ignores them.
        link("/etc", "result");
        link("/etc", "result-dev");
        let expected = [
            ".env",
            ".git/hooks/pre-push",
            "README.md",
            "gone",
            "moved",
            "new",
        ];
        assert_eq!(copy.meanwhile(&GO).unwrap().files, expected);
    }

    #[test]
    fn what_git_runs_is_watched_in_each_repository() {
        if !vyron_git::available() {
            return;
        }
        let b = Bench::new("meanwhile-inner");
        for folder in ["lib", "web/api"] {
            let folder = b.project.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            vyron_git::init(&folder).unwrap();
        }
        b.put("lib/.gitignore", "built/\n");
        // A submodule: its folder of Git is in the one of another.
        b.put("lib/sub/.git", "gitdir: ../.git/modules/sub\n");
        b.put("lib/.git/modules/sub/config", "[core]\n");
        let copy = b.copy();
        assert_eq!(copy.meanwhile(&GO).unwrap().files, [""; 0]);
        b.put("lib/.git/hooks/pre-commit", "exit 1");
        b.put("web/api/.git/config", "[core]\n\tfsmonitor = run\n");
        b.put("lib/.git/modules/sub/config", "[core]\n\tfsmonitor = run\n");
        b.put("lib/.git/modules/sub/hooks/pre-push", "exit 1");
        // One made meanwhile, and one in what Git ignores.
        b.put("new/.git/config", "[core]\n");
        b.put("lib/built/dep/.git/config", "[core]\n");
        let expected = [
            "lib/.git/hooks/pre-commit",
            "lib/.git/modules/sub/config",
            "lib/.git/modules/sub/hooks/pre-push",
            "new/.git/config",
            "web/api/.git/config",
        ];
        assert_eq!(copy.meanwhile(&GO).unwrap().files, expected);
        // Led to another folder, which can hold anything.
        b.put("lib/sub/.git", "gitdir: ../../new/.git\n");
        let files = copy.meanwhile(&GO).unwrap().files;
        assert!(files.contains(&"lib/sub/.git".to_owned()), "{files:?}");
    }

    /// Not a check: the time a real project takes, `VYRON_MEASURE` its folder.
    #[test]
    #[ignore = "a measure"]
    fn measure() {
        let Some(project) = std::env::var_os("VYRON_MEASURE") else {
            return;
        };
        let b = Bench::new("measure");
        let start = std::time::Instant::now();
        let copy = Aside::make(Path::new(&project), &b.place, &[], &GO).unwrap();
        let made = start.elapsed();
        let start = std::time::Instant::now();
        let done = copy.compare(&GO).unwrap();
        println!(
            "{} files copied in {made:?}, {} left; compared in {:?}, {} changes",
            copy.files(),
            copy.left().len(),
            start.elapsed(),
            done.changes.len()
        );
    }
}
