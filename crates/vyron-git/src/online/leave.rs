//! What keeps a copy on this computer, and taking it away.
//!
//! Work that is not published is never removed. When VYRON does not know, it
//! refuses, and says why.
//!
//! A copy is taken away in this order, so that a stop at any moment loses
//! nothing:
//!
//! 1. it is renamed `app-1a2b3c4d.leaving`: a program that uses its path
//!    does not find it any more, and cannot write in it behind the look that
//!    comes;
//! 2. everything in it is looked at. Work that is only here, or something
//!    that could not be read, and it gets its name back;
//! 3. a file, `app-1a2b3c4d.left`, says that this name is not to be used
//!    again. It is empty but while the Trash has the copy: then it lists all
//!    that was in it;
//! 4. all of it is online: it is renamed `app-1a2b3c4d.partial`, which may be
//!    deleted whenever it is found, and deleted. Something was never
//!    published, and the person agreed to let it go: the whole goes to the
//!    Trash of the system.
//!
//! A Trash on another disk copies the whole, then deletes it here. When it
//! cannot end that, what is left is put back and told as such: it is not the
//! project any more. Stopped there, the list of `.left` tells the next start
//! that something is missing.
//!
//! One found under the name of the first step is put back, never deleted:
//! [`restore`].
//!
//! Before all this, nobody else is in it. The window that has the project
//! open holds its lock; one that only shows a file of it, or has a terminal
//! in it, holds a [`Visit`].

use super::Fault;
use super::access::is_commit;
use super::copy::{
    ASKED, BASE, BUSY, Copy, Entry, GIT, Held, LOCK, META, Mode, PARTIAL, beside, delete_folder,
    ends, free_from, from_git, hold, known, lock, mode_of, odd_on_windows, read_index, rename,
};
use super::lfs::Held as Large;
use super::take::{Listed, folded, is_absent, told};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The ending of a copy being taken away, while it is not known whether it
/// can go.
pub(super) const LEAVING: &str = "leaving";
/// The ending of the empty file that says that a name was used.
pub(super) const LEFT: &str = "left";
/// The ending of the lock of those that are in a copy without its project
/// being open there.
pub(super) const VISIT: &str = "visit";

/// Someone is in a copy: a window that shows a document of it, or where a
/// terminal or an agent works in it. Held as long as it lives, whether the
/// project is open there too or not.
#[derive(Debug)]
pub struct Visit(#[allow(dead_code, reason = "held, and let go when dropped")] Held);

impl Visit {
    /// Comes in the copy of this folder, with the others that are there: it
    /// is not taken away as long as this is held. [`Fault::InUse`] while it
    /// is being taken away, or changed by one that is [alone](Visit::alone).
    pub fn shared(dir: &Path) -> Result<Visit, Fault> {
        Visit::enter(dir, true)
    }

    /// Comes in with nobody else there, and keeps the others out: to change
    /// the files behind their back, or to take them away.
    pub fn alone(dir: &Path) -> Result<Visit, Fault> {
        Visit::enter(dir, false)
    }

    fn enter(dir: &Path, shared: bool) -> Result<Visit, Fault> {
        let dir = std::path::absolute(dir)?;
        // Looked at first, for no lock to be made beside nothing; then once
        // it is held, for the copy can have gone meanwhile.
        if is_gone(&dir) {
            return Err(Fault::Gone);
        }
        let held = hold(&beside(&dir, VISIT), shared)?;
        if is_gone(&dir) {
            return Err(Fault::Gone);
        }
        Ok(Visit(held))
    }
}

/// The work of a copy that the host does not have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unpublished {
    /// The files changed.
    pub files: Vec<PathBuf>,
    /// The commits made here by hand, put aside ones included.
    pub commits: usize,
    /// How many of these commits only a tag leads to: they are kept like the
    /// others, but nobody said they were made here, and none of them is
    /// published.
    pub by_tags: usize,
    /// The tags that lead to all of these commits, when nothing else does.
    /// Often the versions of the host, brought by `git fetch --tags`: VYRON
    /// cannot tell without asking it.
    pub tagged: Vec<String>,
    /// Git is in the middle of a rebase, a merge or the like. What it still
    /// has to do can be in its own files alone: the commits of a rebase, the
    /// patches of `git am`.
    pub unfinished: bool,
    /// It is not known whether the last publication arrived.
    pub pending: bool,
    /// The folders of other repositories that hold something: VYRON does not
    /// look in them, and cannot tell whether it is anywhere else.
    pub inside: Vec<PathBuf>,
    /// The files and folders Git ignores: they were never to be published,
    /// but they go away with the copy too. So does what Git keeps of the
    /// other repositories, whose folders are here too.
    pub ignored: Vec<PathBuf>,
    /// How many copies put aside hold work that is nowhere else:
    /// [`Copy::kept_aside`]. The others are older states of what is here.
    pub aside: usize,
    /// Changed on the disk, but Git was told not to look. Those that were
    /// never seen in a light copy are with the `files`.
    pub hidden: Vec<PathBuf>,
    /// The other folders where work goes on with this copy (`git worktree`).
    pub elsewhere: Vec<PathBuf>,
    /// What is only here and is never published from VYRON.
    pub apart: Vec<Apart>,
}

/// Something that is only here, and that VYRON does not publish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Apart {
    /// A tag, `v1.2`: VYRON brings none, so it was made here.
    Tag(String),
    /// Notes of Git, `refs/notes/commits`.
    Notes(String),
    /// A file staged, then deleted from the folder: only the index has it.
    Staged(PathBuf),
    /// What is beside the opened folder, in that of the copy.
    Beside(PathBuf),
}

impl Unpublished {
    /// The commits to say were made here: those only a tag leads to are most
    /// often the versions of the host.
    pub fn made_here(&self) -> usize {
        self.commits.saturating_sub(self.by_tags)
    }

    /// Nothing would be lost, but for what Git ignores and what is
    /// [apart](Unpublished::apart): the person decides of these.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
            && self.commits == 0
            && !self.unfinished
            && !self.pending
            && self.inside.is_empty()
            && self.aside == 0
            && self.hidden.is_empty()
            && self.elsewhere.is_empty()
    }
}

/// What the person saw, and agreed to let go with a copy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Agreed {
    /// [`Unpublished::ignored`].
    pub ignored: Vec<PathBuf>,
    /// [`Unpublished::apart`].
    pub apart: Vec<Apart>,
}

impl Agreed {
    /// Whether there is nothing to agree to.
    pub fn is_empty(&self) -> bool {
        self.ignored.is_empty() && self.apart.is_empty()
    }

    /// Whether all of `now` was seen: itself, or a folder it is in.
    fn covers(&self, now: &Agreed) -> bool {
        let seen = |path: &PathBuf| self.ignored.iter().any(|known| path.starts_with(known));
        now.ignored.iter().all(seen) && now.apart.iter().all(|one| self.apart.contains(one))
    }
}

/// How [`Copy::remove`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removed {
    /// Nothing of it is left here: all of it is online.
    Deleted,
    /// It is in the Trash of the system, under a name that begins with this
    /// one.
    InTrash(String),
    /// Nothing was changed: these would go too, and the person did not agree
    /// to all of them.
    Ask(Agreed),
}

impl Copy {
    /// The work the host does not have. Git passes over a folder it cannot
    /// read: before anything is removed, [`Copy::all_unpublished`] is the one
    /// to ask.
    pub fn unpublished(&self) -> Result<Unpublished, Fault> {
        let mut files: Vec<PathBuf> = self.changed()?.into_iter().map(|c| c.path).collect();
        let commits = self.commits_here(true)?;
        let by_tags = match commits {
            0 => 0,
            _ => commits.saturating_sub(self.commits_here(false)?),
        };
        let tagged = if by_tags > 0 && by_tags == commits {
            self.tags_only_here()?
        } else {
            Vec::new()
        };
        let mut c = self.git();
        c.args(["status", "--porcelain=v2", "-z", "--ignored"])
            // Said here: with the setting that hides the files Git does not
            // know, it would not tell the ignored ones either.
            .args(["--untracked-files=normal", "--no-renames"])
            // Nothing is run in the other repositories.
            .arg("--ignore-submodules=dirty");
        let status = crate::run_in_own(c)?.stdout;
        let entries = || status.split(|b| *b == 0);
        for path in entries().filter_map(staged_version) {
            if !files.contains(&path) {
                files.push(path);
            }
        }
        // A name that is no text is told all the same.
        let mut ignored: Vec<PathBuf> = entries()
            .filter_map(|e| e.strip_prefix(b"! "))
            .map(|path| told(path.strip_suffix(b"/").unwrap_or(path)))
            .collect();
        ignored.extend(self.kept_submodules()?);
        Ok(Unpublished {
            files,
            commits,
            by_tags,
            tagged,
            unfinished: in_the_middle(&self.git_dir()),
            pending: self.is_pending(),
            inside: self.filled_submodules()?,
            ignored,
            aside: self.meta.loose.len(),
            hidden: self.hidden()?,
            elsewhere: self.elsewhere()?,
            apart: self.apart(entries())?,
        })
    }

    /// The same, once every folder of the project was read. One that cannot
    /// be is a [`Fault::Unread`]: Git says nothing of it, and nobody knows
    /// what it holds.
    pub fn all_unpublished(&self) -> Result<Unpublished, Fault> {
        let repositories = self.repositories()?;
        let mut work = self.unpublished()?;
        for repository in repositories {
            // What is ignored is told, and goes to the Trash whole.
            let mut known = work.ignored.iter().chain(&work.inside);
            if !known.any(|folder| repository.starts_with(folder)) {
                work.inside.push(repository);
            }
        }
        Ok(work)
    }

    /// How many commits were made here, whatever leads to them: a branch,
    /// the stash, a tag, no branch at all, or another folder of `git
    /// worktree`. What was fetched by hand from another host is not work.
    /// `tags`: those that only a tag leads to are counted too.
    fn commits_here(&self, tags: bool) -> Result<usize, Fault> {
        let mut args: Vec<String> = [
            "rev-list",
            "--count",
            // VYRON keeps its own there, and tells of them otherwise.
            "--exclude=refs/vyron/*",
            // Told apart: they are not commits of the project.
            "--exclude=refs/notes/*",
            "--exclude=refs/remotes/*",
        ]
        .map(str::to_owned)
        .to_vec();
        if !tags {
            args.push("--exclude=refs/tags/*".to_owned());
        }
        args.push("--all".to_owned());
        args.extend(self.stashed_by_git()?);
        args.extend(["--not", BASE, "--remotes=origin"].map(str::to_owned));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.line(&args)?.parse().map_err(|_| Fault::Gone)
    }

    /// The tags that lead to a commit that is not known to be online.
    fn tags_only_here(&self) -> Result<Vec<String>, Fault> {
        let online = self.ask(&["for-each-ref", "--format=%(refname)", "refs/remotes/origin"])?;
        let mut args = ["for-each-ref", "--format=%(refname)", "--no-merged", BASE]
            .map(str::to_owned)
            .to_vec();
        for name in String::from_utf8_lossy(&online).lines() {
            args.push(format!("--no-merged={name}"));
        }
        args.push("refs/tags".to_owned());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let tags = self.ask(&args)?;
        let tags = String::from_utf8_lossy(&tags);
        let names = tags.lines().filter_map(|t| t.strip_prefix("refs/tags/"));
        Ok(names.map(str::to_owned).collect())
    }

    /// What a rebase or a merge in the middle put aside by itself: no name
    /// leads to it.
    fn stashed_by_git(&self) -> Result<Vec<String>, Fault> {
        let mut found = Vec::new();
        for name in [
            "rebase-merge/autostash",
            "rebase-apply/autostash",
            "MERGE_AUTOSTASH",
        ] {
            let path = self.git_dir().join(name);
            match std::fs::read_to_string(&path) {
                Ok(id) if is_commit(id.trim()) => found.push(id.trim().to_owned()),
                Err(e) if is_absent(&e) => {}
                _ => return Err(self.unread(&path)),
            }
        }
        Ok(found)
    }

    /// The files changed that Git was told not to look at
    /// (`--assume-unchanged`, `--skip-worktree`). When there is no such mark,
    /// as usual, this is one question to Git.
    fn hidden(&self) -> Result<Vec<PathBuf>, Fault> {
        // `H 100644 <hash> 0\t<path>`: the letter is a small one, or `S`.
        let out = self.ask(&["ls-files", "-s", "-v", "-z"])?;
        let entries = || {
            out.split(|b| *b == 0).filter_map(|entry| match entry {
                [tag, b' ', rest @ ..] => Some((*tag, rest)),
                _ => None,
            })
        };
        let is_marked = |tag: u8| tag.is_ascii_lowercase() || tag == b'S';
        // Of a light copy, those that are there all the same are told with
        // what is changed.
        let away = self.skipped()?;
        let marked: Vec<(u8, &[u8], Entry)> = entries()
            .filter(|(tag, _)| is_marked(*tag))
            .filter_map(|(tag, rest)| {
                let (_, path, entry) = read_index(rest).next()?;
                // The other repositories are told by what their folder holds.
                let is_told = entry.mode == Mode::Submodule || away.contains(path);
                (!is_told).then_some((tag, path, entry))
            })
            .collect();
        if marked.is_empty() {
            return Ok(Vec::new());
        }
        let (names, disk) = (self.names()?, self.disk()?);
        // On a disk where `README` and `readme` are one file, the one that is
        // not marked tells of both.
        let mut shown: HashSet<String> = HashSet::new();
        if names.one_case {
            let others = entries().filter(|(tag, _)| !is_marked(*tag));
            let paths = others.filter_map(|(_, rest)| Some(read_index(rest).next()?.1));
            shown.extend(paths.map(folded));
        }
        let has_no_name = |path: &[u8]| {
            names.windows
                && std::str::from_utf8(path).map_or(true, |p| p.split('/').any(odd_on_windows))
        };
        let mut listed = Listed::new(names);
        let mut hidden = Vec::new();
        let mut unsure = Vec::new();
        for (tag, path, entry) in marked {
            // VYRON marks so the files this disk could not hold: under such a
            // name, there is nothing, or another file.
            let by_vyron = tag == b'S';
            if by_vyron && (has_no_name(path) || shown.contains(&folded(path))) {
                continue;
            }
            let same = match self.stand(path, true, &mut listed) {
                Ok(None) if by_vyron => true,
                Ok(Some(meta)) if meta.is_symlink() => {
                    let place = self.folder().join(told(path));
                    entry.mode == Mode::Link
                        && self.hash_link(&place, false).is_ok_and(|id| id == entry.id)
                }
                Ok(Some(meta)) if meta.is_file() => {
                    let as_link = entry.mode == Mode::Link && !disk.links;
                    let runs = !disk.programs || mode_of(&meta) == entry.mode;
                    if as_link || entry.mode.is_file() && runs {
                        // Its bytes are to be read.
                        unsure.push((path.to_vec(), entry));
                        continue;
                    }
                    false
                }
                // Deleted, a folder in its place, or it cannot be read.
                _ => false,
            };
            if !same {
                hidden.push(told(path));
            }
        }
        hidden.extend(self.not_as_kept(unsure));
        hidden.sort();
        Ok(hidden)
    }

    /// Those of some files whose content is not the one the index has, be it
    /// by the rules of the project or byte for byte. One that cannot be read
    /// is among them.
    fn not_as_kept(&self, mut files: Vec<(Vec<u8>, Entry)>) -> Vec<PathBuf> {
        let folder = self.folder();
        // A large file that is here in full is as the index has it.
        let ids = files.iter().map(|(_, entry)| entry.id.as_str());
        let pointers = self.pointers(ids).unwrap_or_default();
        let mut own = Vec::new();
        files.retain(|(path, entry)| {
            let place = folder.join(told(path));
            let Ok(meta) = std::fs::symlink_metadata(&place) else {
                return true;
            };
            let held = self.large_at(&place, &meta, [&entry.id], &pointers);
            if matches!(held, Ok(Some(Large::Own)) | Err(_)) {
                own.push(told(path));
            }
            matches!(held, Ok(None))
        });
        let places: Vec<PathBuf> = files.iter().map(|(p, _)| folder.join(told(p))).collect();
        let ids: Vec<Option<String>> = match self.hash(&places, false) {
            Ok(ids) => ids.into_iter().map(Some).collect(),
            // One of them stops all the others.
            Err(_) => places
                .iter()
                .map(|place| self.hash(std::slice::from_ref(place), false).ok()?.pop())
                .collect(),
        };
        let differ: Vec<(Vec<u8>, Entry)> = files
            .into_iter()
            .zip(ids)
            .filter(|((_, entry), id)| id.as_ref() != Some(&entry.id))
            .map(|(file, _)| file)
            .collect();
        let asked: Vec<_> = differ
            .iter()
            .map(|(path, entry)| (path.clone(), Some(entry.mode)))
            .collect();
        let kept = self.as_kept_each(&asked);
        differ
            .into_iter()
            .filter(|(path, entry)| kept.get(path).is_none_or(|now| now.id != entry.id))
            .map(|(path, _)| told(&path))
            .chain(own)
            .collect()
    }

    /// The folders `git worktree` made for this copy, that are there or that
    /// may be: Git tells nothing of the files changed in them.
    fn elsewhere(&self) -> Result<Vec<PathBuf>, Fault> {
        let top = self.git_dir().join("worktrees");
        let entries = match std::fs::read_dir(&top) {
            Ok(entries) => entries,
            Err(e) if is_absent(&e) => return Ok(Vec::new()),
            Err(_) => return Err(self.unread(&top)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let own = entry.map_err(|_| self.unread(&top))?.path();
            // The `.git` of the other folder; relative to here with a recent
            // Git.
            let Ok(text) = std::fs::read(own.join("gitdir")) else {
                found.push(self.short(&own));
                continue;
            };
            let to = written_by_git(text.trim_ascii_end());
            let folder = to.parent().unwrap_or(&to);
            let places = [Some(own.join(folder)), self.where_it_is_now(folder)];
            let there = places.iter().flatten().any(|place| !is_gone(place));
            // `git worktree lock` says that it is on a disk that comes and
            // goes. What Git was in the middle of there is still here.
            if there || !is_gone(&own.join("locked")) || in_the_middle(&own) {
                found.push(folder.to_path_buf());
            }
        }
        found.sort();
        Ok(found)
    }

    /// Where a folder of this copy is, when `path` names it by the usual name
    /// of the copy: it has another one while it is taken away. The name alone
    /// is compared: what comes before it can be written in many ways.
    fn where_it_is_now(&self, path: &Path) -> Option<PathBuf> {
        let usual = self.lock_path.file_stem()?;
        let mut parts = path.components();
        parts.find(|part| part.as_os_str() == usual)?;
        Some(self.dir().join(parts.as_path()))
    }

    /// What is only here and that VYRON never publishes. `status`: the
    /// entries of `git status`.
    fn apart<'a>(&self, status: impl Iterator<Item = &'a [u8]>) -> Result<Vec<Apart>, Fault> {
        let refs = self.ask(&[
            "for-each-ref",
            "--format=%(refname)",
            "refs/tags",
            "refs/notes",
        ])?;
        let refs = String::from_utf8_lossy(&refs);
        let mut found: Vec<Apart> = refs
            .lines()
            .map(|name| match name.strip_prefix("refs/tags/") {
                Some(tag) => Apart::Tag(tag.to_owned()),
                None => Apart::Notes(name.to_owned()),
            })
            .collect();
        for entry in status {
            // `1 AD N... mH mI mW hH hI path`: added, then not there.
            if entry.starts_with(b"1 AD ") {
                let path = entry.splitn(9, |b| *b == b' ').nth(8);
                found.extend(path.map(|path| Apart::Staged(told(path))));
            }
        }
        let new_meta = format!("{META}.new");
        let own = [GIT, META, &new_meta, &self.ground.folder];
        let unread = |_| self.unread(self.dir());
        let mut beside = Vec::new();
        for entry in std::fs::read_dir(self.dir()).map_err(unread)? {
            let name = entry.map_err(unread)?.file_name();
            let is_own = |text: &str| own.contains(&text) || text.starts_with(ASKED);
            if !name.to_str().is_some_and(is_own) {
                beside.push(PathBuf::from(name));
            }
        }
        beside.sort();
        found.extend(beside.into_iter().map(Apart::Beside));
        Ok(found)
    }

    /// The folders of the submodules that are not empty any more. Git is not
    /// asked what is in them: their settings are not those of VYRON, and
    /// could have it run something.
    pub(super) fn filled_submodules(&self) -> Result<Vec<PathBuf>, Fault> {
        let out = self.ask(&["ls-files", "-s", "-z"])?;
        let root = self.folder();
        Ok(out
            .split(|b| *b == 0)
            .filter(|e| e.starts_with(b"160000 "))
            .filter_map(|e| from_git(e.splitn(2, |b| *b == b'\t').nth(1)?))
            .filter(|path| match std::fs::read_dir(root.join(path)) {
                Ok(mut entries) => entries.next().is_some(),
                // A folder that cannot be read may hold something.
                Err(e) => e.kind() != std::io::ErrorKind::NotFound,
            })
            .collect())
    }

    /// The repositories Git keeps for the submodules, by their names: their
    /// commits stay there even when their folders were emptied.
    fn kept_submodules(&self) -> Result<Vec<PathBuf>, Fault> {
        let top = self.git_dir().join("modules");
        let (mut found, mut left) = (Vec::new(), vec![top.clone()]);
        while let Some(dir) = left.pop() {
            if dir != top && dir.join("HEAD").is_file() {
                found.extend(dir.strip_prefix(&top).ok().map(Path::to_path_buf));
                continue;
            }
            for (path, is_folder) in self.read_folder(&dir)? {
                if is_folder {
                    left.push(path);
                }
            }
        }
        found.sort();
        Ok(found)
    }

    /// Reads every folder of the project, links not followed, and tells the
    /// repositories that are inside: Git never says a word of a `.git`, not
    /// even of one in the opened folder itself, and it can have commits.
    fn repositories(&self) -> Result<Vec<PathBuf>, Fault> {
        let root = self.folder();
        let mut found = Vec::new();
        let mut left = vec![root.clone()];
        while let Some(dir) = left.pop() {
            for (path, is_folder) in self.read_folder(&dir)? {
                if !is_folder {
                    continue;
                }
                let name = path.file_name().unwrap_or_default();
                if name.eq_ignore_ascii_case(".git") && !self.read_folder(&path)?.is_empty() {
                    found.extend(path.strip_prefix(&root).ok().map(Path::to_path_buf));
                }
                left.push(path);
            }
        }
        found.sort();
        Ok(found)
    }

    /// What is in a folder, and whether each is a folder too. One that is not
    /// there any more is empty; one that cannot be read is a fault.
    fn read_folder(&self, dir: &Path) -> Result<Vec<(PathBuf, bool)>, Fault> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if is_absent(&e) => return Ok(Vec::new()),
            Err(_) => return Err(self.unread(dir)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|_| self.unread(dir))?;
            match entry.file_type() {
                Ok(kind) => found.push((entry.path(), kind.is_dir())),
                Err(e) if is_absent(&e) => {}
                Err(_) => return Err(self.unread(&entry.path())),
            }
        }
        Ok(found)
    }

    fn unread(&self, path: &Path) -> Fault {
        Fault::Unread(self.short(path))
    }

    /// A path of the copy, from its folder: `app/src`.
    fn short(&self, path: &Path) -> PathBuf {
        path.strip_prefix(self.dir()).unwrap_or(path).to_path_buf()
    }

    /// Takes the copy away from this computer; the host keeps the project.
    ///
    /// Refused with [`Fault::InUse`] while there is a [`Visit`] in it, with
    /// [`Fault::Unpublished`] while there is work that is nowhere else, with
    /// [`Fault::Unfinished`] while Git is in the middle of something, and
    /// with another fault when it is not known: then it is
    /// where it was, as it was, but after [`Fault::LeftAside`] and
    /// [`Fault::HalfTrashed`]. `agreed` is
    /// what the person agreed to let go; anything more is asked first, by
    /// [`Removed::Ask`]. With something of that kind the whole copy is given
    /// to `trash`, which puts a folder in the Trash of the system; without,
    /// all of it is online, and it is deleted.
    ///
    /// `again`: the same project comes back at once, in the same folder.
    pub fn remove(
        mut self,
        agreed: Option<&Agreed>,
        again: bool,
        trash: &mut dyn FnMut(&Path) -> Result<(), String>,
    ) -> Result<Removed, Fault> {
        if self.meta.taking.is_some() {
            return Err(Fault::Unpublished);
        }
        let place = self.dir().to_path_buf();
        // Held to the end: nobody comes in meanwhile.
        let alone = Visit::alone(&place)?;
        let leaving = beside(&place, LEAVING);
        if !is_gone(&leaving) {
            // It can hold work: never deleted to make room.
            return Err(Fault::LeftAside(leaving));
        }
        rename(&place, &leaving).map_err(|fault| match fault {
            // It has its folder in the copy, or a file of it open.
            Fault::Disk(e) if cfg!(windows) => Fault::Used(e),
            fault => fault,
        })?;
        self.ground.dir.clone_from(&leaving);
        self.tell(1);
        let answer = self.let_go(&place, agreed, again, trash);
        if matches!(answer, Ok(Removed::Deleted | Removed::InTrash(_))) {
            drop(alone);
            forget_visit(&place);
            forget_lock(&place);
            return answer;
        }
        match (put_back(&leaving, &place), answer) {
            (Ok(()), answer) => answer,
            // It is not whole: that is what the person must know.
            (Err(_), Err(Fault::HalfTrashed(why, _))) => Err(Fault::HalfTrashed(why, leaving)),
            (Err(aside), _) => Err(aside),
        }
    }

    /// Looks at the copy under the name it has while it is taken away, then
    /// lets it go. After a fault or a question, it is still there, whole, but
    /// after [`Fault::HalfTrashed`].
    fn let_go(
        &self,
        place: &Path,
        agreed: Option<&Agreed>,
        again: bool,
        trash: &mut dyn FnMut(&Path) -> Result<(), String>,
    ) -> Result<Removed, Fault> {
        let leaving = self.dir();
        let mut work = self.all_unpublished()?;
        self.tell(2);
        if !work.is_empty() {
            work.unfinished = false;
            let unfinished = work.is_empty();
            return Err(if unfinished {
                Fault::Unfinished
            } else {
                Fault::Unpublished
            });
        }
        let also = Agreed {
            ignored: work.ignored,
            apart: work.apart,
        };
        if !also.is_empty() && !agreed.is_some_and(|a| a.covers(&also)) {
            return Ok(Removed::Ask(also));
        }
        if !again {
            std::fs::File::create(beside(place, LEFT))?.sync_all()?;
        }
        self.tell(3);
        if also.is_empty() {
            let gone = beside(place, PARTIAL);
            delete_folder(&gone)?;
            rename(leaving, &gone)?;
            self.tell(4);
            // Stopped in the middle, or a file in use: the next sweep ends
            // it.
            let _ = delete_folder(&gone);
            return Ok(Removed::Deleted);
        }
        let before = under(leaving);
        // Stopped while the Trash empties it, what is left would pass for the
        // project, with files deleted by the person.
        let mark = beside(place, LEFT);
        write_list(&mark, leaving, &before)?;
        let opened = open_up(&before);
        let said = trash(leaving);
        if is_gone(leaving) {
            // Only the Trash was given it, whatever it said.
            if again {
                let _ = std::fs::remove_file(&mark);
            } else {
                let _ = std::fs::File::create(&mark);
            }
            let name = place.file_name().unwrap_or_default();
            return Ok(Removed::InTrash(name.to_string_lossy().into_owned()));
        }
        for (folder, rights) in opened.into_iter().rev() {
            let _ = std::fs::set_permissions(folder, rights);
        }
        let why = said.err().unwrap_or_else(|| "it is still there".to_owned());
        // Each path is looked for: a program that writes here meanwhile would
        // make up for the number of those that are gone.
        Err(if before.iter().any(|path| is_gone(path)) {
            Fault::HalfTrashed(why, place.to_path_buf())
        } else {
            Fault::Untrashed(why)
        })
    }

    /// For the tests: has `does` called at each moment of the removal, with
    /// the folder of the copy as it is named then: 1 once it has its other
    /// name, 2 once it was looked at, 3 before it goes, 4 before it is
    /// deleted. And 10 each time Git is about to be told that large files did
    /// not change.
    #[doc(hidden)]
    pub fn at_each_moment(&mut self, does: fn(u32, &Path)) {
        self.moment = Some(does);
    }

    pub(super) fn tell(&self, moment: u32) {
        if let Some(does) = self.moment {
            does(moment, self.dir());
        }
    }
}

/// The folder of another repository whose version was staged, in an entry of
/// `git status`: [`Copy::changed`] does not tell it.
fn staged_version(entry: &[u8]) -> Option<PathBuf> {
    // `1 XY sub mH mI mW hH hI path`
    let parts: Vec<&[u8]> = entry.splitn(9, |b| *b == b' ').collect();
    let [b"1", [staged, _], _, was, is, _, _, _, path] = parts[..] else {
        return None;
    };
    let is_other = was == b"160000" || is == b"160000";
    (*staged != b'.' && is_other).then(|| told(path))
}

/// A path of the disk that Git wrote in one of its files.
fn written_by_git(text: &[u8]) -> PathBuf {
    #[cfg(unix)]
    let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(text).into();
    #[cfg(not(unix))]
    let path = String::from_utf8_lossy(text).into_owned().into();
    path
}

/// Whether nothing at all is at a path. What cannot be known is not gone.
pub(super) fn is_gone(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|e| is_absent(&e))
}

/// Whether Git is in the middle of something, by what is in its folder. A
/// commit made there by hand ends one step, and not what comes after it:
/// `sequencer` has the rest. A bisection has the commit it began from.
fn in_the_middle(git: &Path) -> bool {
    let mut marks = BUSY.iter().chain(&["sequencer", "BISECT_START"]);
    marks.any(|mark| !is_gone(&git.join(mark)))
}

/// All the files and folders under a folder, each after the one it is in.
fn under(folder: &Path) -> Vec<PathBuf> {
    let (mut found, mut left) = (Vec::new(), vec![folder.to_path_buf()]);
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                left.push(entry.path());
            }
            found.push(entry.path());
        }
    }
    found
}

/// Writes in the mark of a name all that is in a copy given to the Trash. A
/// name of the disk never has a zero: one ends each.
fn write_list(mark: &Path, folder: &Path, all: &[PathBuf]) -> Result<(), Fault> {
    use std::io::Write;
    let mut text = Vec::new();
    for path in all.iter().filter_map(|p| p.strip_prefix(folder).ok()) {
        text.extend_from_slice(path.as_os_str().as_encoded_bytes());
        text.push(0);
    }
    let mut file = std::fs::File::create(mark)?;
    file.write_all(&text)?;
    file.sync_all()?;
    Ok(())
}

/// Whether something of the list in a mark is not in this folder any more:
/// the Trash was deleting it when VYRON was stopped. A list not written to
/// the end is that of a copy the Trash was not given.
fn lacks(folder: &Path, list: &[u8]) -> bool {
    let whole = list.iter().rposition(|b| *b == 0).unwrap_or(0);
    let mut names = list[..whole].split(|b| *b == 0).filter(|n| !n.is_empty());
    if whole == 0 {
        return false;
    }
    let all = under(folder);
    let here: HashSet<&[u8]> = all
        .iter()
        .filter_map(|p| p.strip_prefix(folder).ok())
        .map(|p| p.as_os_str().as_encoded_bytes())
        .collect();
    names.any(|name| !here.contains(name))
}

/// Whether what stands at this place is what a Trash that was stopped left
/// of a copy: [`restore`] keeps the list then, and only then.
pub(super) fn is_marked_cut(place: &Path) -> bool {
    std::fs::metadata(beside(place, LEFT)).is_ok_and(|meta| meta.len() > 0)
}

/// Makes the folders that nobody can write in like the others: a Trash that
/// copies to another disk could not empty them, and would stop halfway. Gives
/// those that changed, with the rights they had.
#[cfg(unix)]
fn open_up(paths: &[PathBuf]) -> Vec<(PathBuf, std::fs::Permissions)> {
    use std::os::unix::fs::PermissionsExt;
    let mut changed = Vec::new();
    for folder in paths {
        let Ok(meta) = std::fs::symlink_metadata(folder) else {
            continue;
        };
        let mode = meta.permissions().mode();
        if !meta.is_dir() || mode & 0o700 == 0o700 {
            continue;
        }
        let rights = std::fs::Permissions::from_mode(mode | 0o700);
        // One of another user stays as it is: the Trash says what it can do.
        if std::fs::set_permissions(folder, rights).is_ok() {
            changed.push((folder.clone(), meta.permissions()));
        }
    }
    changed
}

/// The Trash of Windows moves a folder whatever is in it.
#[cfg(not(unix))]
fn open_up(_: &[PathBuf]) -> Vec<(PathBuf, std::fs::Permissions)> {
    Vec::new()
}

/// Gives a copy its place, that is free for others again if it was not. What
/// is not a whole copy any more keeps its mark, for [`Copy::found`] to tell
/// of it.
fn put_back(leaving: &Path, place: &Path) -> Result<(), Fault> {
    rename(leaving, place).map_err(|_| Fault::LeftAside(leaving.to_path_buf()))?;
    if known(place) != Err(Fault::Gone) {
        let _ = std::fs::remove_file(beside(place, LEFT));
    }
    Ok(())
}

/// Removes the lock of the visitors of a place, once there is no copy there
/// and nobody holds it.
pub(super) fn forget_visit(place: &Path) {
    let is_empty = || is_gone(place) && is_gone(&beside(place, LEAVING));
    let path = beside(place, VISIT);
    if is_empty()
        && !is_gone(&path)
        && let Ok(held) = hold(&path, false)
    {
        if is_empty() {
            let _ = std::fs::remove_file(&path);
        }
        drop(held);
    }
}

/// Removes the lock of a place, held by the caller, once nothing of a copy
/// is left there.
pub(super) fn forget_lock(place: &Path) {
    let names = [
        place.to_path_buf(),
        beside(place, LEAVING),
        beside(place, PARTIAL),
    ];
    if names.iter().all(|name| is_gone(name)) {
        let _ = std::fs::remove_file(beside(place, LOCK));
    }
}

/// Takes away the mark of a copy that stands whole at its place: VYRON was
/// stopped just before it could, or the person put back what was missing.
fn forget_list(place: &Path) {
    if is_marked_cut(place)
        && known(place) != Err(Fault::Gone)
        && let Ok(held) = lock(&beside(place, LOCK))
    {
        if is_gone(&beside(place, LEAVING)) && !is_gone(place) && !is_cut(place, place) {
            let _ = std::fs::remove_file(beside(place, LEFT));
        }
        drop(held);
    }
}

/// Whether the Trash was emptying this folder, whose place it was, when
/// VYRON was stopped.
fn is_cut(leaving: &Path, place: &Path) -> bool {
    // One that cannot be read is told as cut: nobody knows.
    match std::fs::read(beside(place, LEFT)) {
        Ok(list) => lacks(leaving, &list),
        Err(e) => !is_absent(&e),
    }
}

/// Puts back the copies of `root` whose removal was cut before they could
/// go, and those the person took out of the Trash: each is renamed, never
/// deleted. When its place was taken since, it gets the next one.
pub(super) fn restore(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let leaving = entry.path();
        if ends(&leaving, LEFT) {
            forget_list(&leaving.with_extension(""));
            continue;
        }
        if !ends(&leaving, LEAVING) || !leaving.is_dir() {
            continue;
        }
        let place = leaving.with_extension("");
        // Held: another window is taking it away at this moment.
        let Ok(held) = lock(&beside(&place, LOCK)) else {
            continue;
        };
        if is_gone(&leaving) {
            // It just did.
            forget_lock(&place);
        } else if is_gone(&place) {
            if is_cut(&leaving, &place) {
                // The mark stays, with its list.
                let _ = rename(&leaving, &place);
            } else {
                let _ = put_back(&leaving, &place);
            }
        } else if let Ok((other, other_held, _)) = free_from(&place) {
            // The list goes with what it is about: what is at the usual
            // place may be the rest of another one.
            let mark = beside(&place, LEFT);
            let back = if is_cut(&leaving, &place) {
                let copied = std::fs::copy(&mark, beside(&other, LEFT));
                copied
                    .map_err(Fault::from)
                    .and_then(|_| rename(&leaving, &other))
            } else {
                put_back(&leaving, &other)
            };
            if back.is_err() {
                let _ = std::fs::remove_file(beside(&other, LEFT));
                forget_lock(&other);
            }
            drop(other_held);
        }
        drop(held);
    }
}
