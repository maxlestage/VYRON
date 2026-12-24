//! Large files kept apart (Git LFS).
//!
//! Git only has a small text for such a file, its [`Pointer`]: the name and
//! the size of a content that the host keeps elsewhere. The filters of a copy
//! are switched off, so that text is what stands in the opened folder until
//! the person asks for the file. Then the content takes its place.
//!
//! From there on, the file is not what Git has. It must not seem changed for
//! that, and its gigabytes must never go into Git. So one rule holds in all
//! this module: a file whose size and SHA-256 are those of its pointer *is*
//! that pointer, whatever `.gitattributes` says now. The one the person wrote
//! something else in is theirs: it is told as changed, it is not published,
//! and no taking in copies it or writes over it.
//!
//! In the folder of Git, `vyron-large/tmp` has what is being received, and
//! `vyron-large/objects` the contents that left the folder during a taking in,
//! until it ends. Not under `lfs`: a `git lfs` of the person keeps there what
//! may be nowhere else, and these folders are emptied.

use super::copy::{Copy, Entry, Mode, ReviewIndex, ended, from_git, next, rename};
use super::take::{Contents, Listed, Stamp, Tree, Versions, on_disk, told};
use super::{Fault, OnProgress, Progress, Step};
use crate::worktree::for_git;
use crate::{run_in_own as run, run_in_own_with_input as run_with_input};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, FileTimes, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// A pointer is shorter than that, says the format.
const MOST: u64 = 1024;
/// No pointer is shorter: a text of fewer bytes is not even read.
const LEAST: u64 = 120;
/// The first line of a pointer.
const VERSION: &str = "version https://git-lfs.github.com/spec/v1";
/// How much is read at once.
const PART: usize = 256 * 1024;
/// The folder of all this, in that of Git.
const LARGE: &str = "vyron-large";
/// A new file under the rule of the large ones is not copied into Git from
/// this size on.
const BIG: u64 = 1 << 20;

/// The small text that stands for a large file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointer {
    /// The SHA-256 of the content, in small letters.
    oid: String,
    /// How many bytes it has.
    size: u64,
    /// The lines of the programs that change the content on its way.
    programs: Vec<String>,
}

impl Pointer {
    /// How much of a file is enough to know whether it is one.
    pub const MOST: u64 = MOST;

    /// Whether a file of so many bytes can be one: no other is to be read.
    pub fn fits(len: u64) -> bool {
        (LEAST..MOST).contains(&len)
    }

    /// The pointer that stands in the place of a file on the disk, if one
    /// does. A file that cannot be read is none.
    pub fn at(path: &Path) -> Option<Pointer> {
        pointer_at(path, &std::fs::metadata(path).ok()?)
    }

    /// The pointer to a content of this SHA-256, in small letters; none when
    /// it is not one.
    pub fn new(oid: &str, size: u64) -> Option<Pointer> {
        is_sum(oid).then(|| Pointer {
            oid: oid.to_owned(),
            size,
            programs: Vec::new(),
        })
    }

    /// Reads one. None for any other text: a file is never taken for a pointer
    /// for having the beginning of one. The ends of lines can be those of
    /// Windows, that Git may have written so.
    pub fn read(text: &[u8]) -> Option<Pointer> {
        if text.len() as u64 >= MOST {
            return None;
        }
        let text = std::str::from_utf8(text).ok()?;
        let mut lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
        let mut lines = lines.by_ref().map(|l| l.strip_suffix('\r').unwrap_or(l));
        if lines.next()? != VERSION {
            return None;
        }
        let (mut oid, mut size, mut programs) = (None, None, Vec::new());
        let mut last = "";
        for line in lines {
            let (key, value) = line.split_once(' ')?;
            // Each once, in the order of the alphabet.
            if key <= last {
                return None;
            }
            last = key;
            match key {
                "oid" => oid = Some(value.strip_prefix("sha256:").filter(|o| is_sum(o))?),
                "size" => size = Some(whole_number(value)?),
                _ if key.starts_with("ext-") => programs.push(line.to_owned()),
                _ => return None,
            }
        }
        Some(Pointer {
            oid: oid?.to_owned(),
            size: size?,
            programs,
        })
    }

    /// The text of it, as it goes in a project.
    pub fn text(&self) -> String {
        let mut text = format!("{VERSION}\n");
        for line in &self.programs {
            text.push_str(line);
            text.push('\n');
        }
        text.push_str(&format!("oid sha256:{}\nsize {}\n", self.oid, self.size));
        text
    }

    /// The SHA-256 of the content: its name on the host.
    pub fn oid(&self) -> &str {
        &self.oid
    }

    /// How many bytes the content has.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Whether a program must transform what the host has. VYRON runs none, so
    /// it does not download such a file.
    pub fn needs_program(&self) -> bool {
        !self.programs.is_empty()
    }
}

/// Whether a text is a SHA-256 as Git LFS writes it.
fn is_sum(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A number with nothing around it, nor before it.
fn whole_number(text: &str) -> Option<u64> {
    let plain = text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    plain.then(|| text.parse().ok()).flatten()
}

/// What a file of the project is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileKind {
    /// One as any other.
    Ordinary,
    /// A large file that is not here: what is on the disk only stands for it.
    /// It is neither the file nor an empty one.
    Pointer(Pointer),
    /// A large file that is here, as the project has it or changed since.
    Full,
}

/// The large files of a project, as they were when [`Copy::large_files`] was
/// asked. A window asks it in a task, and looks here while it draws: nothing
/// is read then.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LargeFiles {
    /// Without a pointer, it is full.
    files: BTreeMap<PathBuf, Option<Pointer>>,
}

impl LargeFiles {
    /// What is at a path, relative to the opened folder.
    pub fn kind(&self, path: &Path) -> FileKind {
        match self.files.get(path) {
            None => FileKind::Ordinary,
            Some(None) => FileKind::Full,
            Some(Some(pointer)) => FileKind::Pointer(pointer.clone()),
        }
    }

    /// Those that are not here, in the order of their paths.
    pub fn to_download(&self) -> impl Iterator<Item = (&Path, &Pointer)> {
        let files = self.files.iter();
        files.filter_map(|(path, pointer)| Some((path.as_path(), pointer.as_ref()?)))
    }

    /// Whether the project has none.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// What a copy remembers of large files, not to read them again.
#[derive(Debug, Default)]
pub(super) struct Memory {
    /// What contents of Git are, by their names: a pointer or not.
    pointers: Mutex<HashMap<String, Option<Pointer>>>,
    /// The SHA-256 of files, as they were at a date.
    sums: Mutex<HashMap<PathBuf, (Stamp, String)>>,
}

/// What stands where the project has a pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Held {
    /// The very content of a pointer: the name Git has for that one.
    Whole(String),
    /// Something else, that is neither that content nor a pointer.
    Own,
}

/// What a `git status` tells of large files.
#[derive(Default)]
pub(super) struct Told<'a> {
    /// The entries of files that only hold their content.
    pub(super) same: HashSet<&'a [u8]>,
    /// Those whose bytes are known already.
    pub(super) known: HashSet<&'a [u8]>,
    /// The files whose content came, that Git takes for changed.
    pub(super) again: Vec<Mark>,
}

/// A file that is the content of its pointer, as it was when it was looked at:
/// Git may be told that it did not change, as long as it is still so.
pub(super) struct Mark {
    pub(super) path: Vec<u8>,
    pub(super) pointer: Pointer,
    pub(super) stamp: Stamp,
}

impl Copy {
    /// The large files of the project, and whether each is here. It asks Git
    /// and reads the disk: not to be called while drawing.
    pub fn large_files(&self) -> Result<LargeFiles, Fault> {
        let mut files = BTreeMap::new();
        let mut listed = Listed::new(self.names()?);
        for path in self.pointed(&self.index()?, &self.tree("HEAD")?)? {
            let there = self.stand(&path, true, &mut listed)?;
            let (Some(meta), Some(name)) = (there, from_git(&path)) else {
                continue;
            };
            if meta.is_file() {
                files.insert(name, pointer_at(&self.folder().join(told(&path)), &meta));
            }
        }
        Ok(LargeFiles { files })
    }

    /// The paths where one of these trees has a pointer.
    fn pointed(&self, one: &Tree, other: &Tree) -> Result<Vec<Vec<u8>>, Fault> {
        let files = one.iter().chain(other).filter(|(_, e)| e.mode.is_file());
        let files: Vec<_> = files.collect();
        let pointers = self.pointers(files.iter().map(|(_, e)| e.id.as_str()))?;
        let mut paths: Vec<Vec<u8>> = files
            .into_iter()
            .filter(|(_, e)| pointers.contains_key(&e.id))
            .map(|(path, _)| path.clone())
            .collect();
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    /// What is to be downloaded for a file of the project.
    /// [`Fault::NeedsProgram`] when a program would have to transform it, and
    /// [`Fault::ChangedMeanwhile`] when what is there is no pointer of the
    /// project, or not any more.
    pub fn large_file(&self, path: &Path) -> Result<Pointer, Fault> {
        self.waiting(path).map(|(_, _, pointer)| pointer)
    }

    /// The place of a file that is not here yet, its text and what it says.
    fn waiting(&self, path: &Path) -> Result<(PathBuf, Vec<u8>, Pointer), Fault> {
        let other = || Fault::ChangedMeanwhile(path.to_path_buf());
        let raw = super::copy::to_git(path).ok_or_else(other)?;
        let mut listed = Listed::new(self.names()?);
        let there = self.stand(&raw, true, &mut listed)?.ok_or_else(other)?;
        let place = self.folder().join(on_disk(&raw)?);
        if !there.is_file() || there.len() >= MOST {
            return Err(other());
        }
        let text = std::fs::read(&place)?;
        let pointer = Pointer::read(&text).ok_or_else(other)?;
        // A text that only looks like one is a file of the person.
        let versions = self.versions_of(std::slice::from_ref(&raw))?;
        let ids = versions.get(&raw).into_iter().flat_map(Contents::all);
        let known = self.pointers(ids.map(String::as_str))?;
        if !known.values().any(|one| *one == pointer) && !self.has_somewhere(&pointer)? {
            return Err(other());
        }
        if pointer.needs_program() {
            return Err(Fault::NeedsProgram);
        }
        Ok((place, text, pointer))
    }

    /// Whether the project has this pointer, at any path: the person can have
    /// moved or copied the file here before its content came.
    fn has_somewhere(&self, pointer: &Pointer) -> Result<bool, Fault> {
        let (index, head) = (self.index()?, self.tree("HEAD")?);
        let files = index.iter().chain(&head).filter(|(_, e)| e.mode.is_file());
        let pointers = self.pointers(files.map(|(_, e)| e.id.as_str()))?;
        Ok(pointers.values().any(|one| one == pointer))
    }

    /// Puts the content of a large file in the place of its pointer. It is
    /// written apart first, and only takes its place once its size and its
    /// SHA-256 are those the project tells: [`Fault::Wrong`] otherwise. The
    /// file is then as the project has it: nothing seems changed. Stopped or
    /// failed, nothing is left of it, and the pointer is where it was.
    ///
    /// An error of `content` is told as one of the network, without its words:
    /// they could name an address that is signed.
    pub fn put_large(
        &mut self,
        path: &Path,
        content: &mut dyn Read,
        on: OnProgress,
    ) -> Result<(), Fault> {
        if let Some(halfway) = self.halfway() {
            return Err(Fault::Halfway(halfway));
        }
        let (place, text, pointer) = self.waiting(path)?;
        let new = self.new_large()?;
        let file = File::options().write(true).create_new(true).open(&new.0)?;
        receive(content, &file, &pointer, on)?;
        self.step()?;
        file.sync_all().map_err(|e| no_room(e, &pointer))?;
        drop(file);
        let Some(stamp) = put_over(&new.0, &place, &text)? else {
            return Err(Fault::ChangedMeanwhile(path.to_path_buf()));
        };
        self.remember(&place, &pointer, &stamp);
        self.step()?;
        if let Some(path) = super::copy::to_git(path) {
            self.mark_here(vec![Mark {
                path,
                pointer,
                stamp,
            }]);
        }
        self.step()
    }

    /// Those of these contents of Git that are pointers. One that is not on
    /// this computer is not told.
    pub(super) fn pointers<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
    ) -> Result<HashMap<String, Pointer>, Fault> {
        let ids: HashSet<&str> = ids.collect();
        let mut found = HashMap::new();
        let mut unknown = Vec::new();
        if let Ok(known) = self.large.pointers.lock() {
            for id in ids {
                match known.get(id) {
                    Some(Some(pointer)) => drop(found.insert(id.to_owned(), pointer.clone())),
                    Some(None) => {}
                    None => unknown.push(id),
                }
            }
        }
        if unknown.is_empty() {
            return Ok(found);
        }
        let lacks = self.lacks(unknown.iter().copied())?;
        unknown.retain(|id| !lacks.contains(*id));
        let sizes = self.sizes_of(unknown.iter().copied())?;
        let small = sizes.iter().filter(|(_, size)| Pointer::fits(**size));
        let small: Vec<&str> = small.map(|(id, _)| id.as_str()).collect();
        let mut read = self.small_texts(&small)?;
        if let Ok(mut known) = self.large.pointers.lock() {
            for id in sizes.keys() {
                let pointer = read.remove(id).as_deref().and_then(Pointer::read);
                if let Some(pointer) = &pointer {
                    found.insert(id.clone(), pointer.clone());
                }
                known.insert(id.clone(), pointer);
            }
        }
        Ok(found)
    }

    /// The contents of some small files of Git, that are here.
    fn small_texts(&self, ids: &[&str]) -> Result<HashMap<String, Vec<u8>>, Fault> {
        let mut texts = HashMap::new();
        for some in ids.chunks(4096) {
            let input: String = some.iter().map(|id| format!("{id}\n")).collect();
            let mut c = self.git();
            c.args(["cat-file", "--batch"]);
            let out = run_with_input(c, input.as_bytes())?.stdout;
            let mut rest = &out[..];
            // `<hash> blob <size>`, a line for the content, and its end.
            while let Some(end) = rest.iter().position(|b| *b == b'\n') {
                let head = String::from_utf8_lossy(&rest[..end]).into_owned();
                rest = &rest[end + 1..];
                let mut words = head.split(' ');
                let (id, size) = (words.next(), words.nth(1));
                let (Some(id), Some(Ok(size))) = (id, size.map(str::parse::<usize>)) else {
                    continue;
                };
                let (Some(text), Some(after)) = (rest.get(..size), rest.get(size + 1..)) else {
                    break;
                };
                texts.insert(id.to_owned(), text.to_vec());
                rest = after;
            }
        }
        Ok(texts)
    }

    /// What a file holds where the project has one of the pointers `ids`, the
    /// first of them that it is. None when it is the text of a pointer, or
    /// when none of these is one.
    pub(super) fn large_at<'a>(
        &self,
        place: &Path,
        meta: &Metadata,
        ids: impl IntoIterator<Item = &'a String>,
        pointers: &HashMap<String, Pointer>,
    ) -> Result<Option<Held>, Fault> {
        let ids = ids.into_iter();
        let known: Vec<_> = ids.filter_map(|id| Some((id, pointers.get(id)?))).collect();
        if known.is_empty() || !meta.is_file() || pointer_at(place, meta).is_some() {
            return Ok(None);
        }
        for (id, pointer) in known {
            if pointer.size == meta.len() && self.sum(place, meta)? == pointer.oid {
                return Ok(Some(Held::Whole(id.clone())));
            }
        }
        Ok(Some(Held::Own))
    }

    /// Those of `paths` too large to go in Git, and that the rules of the
    /// project keep apart: new ones, or whose pointer is not on this computer.
    /// One the project has as any other file stays as such, and
    /// [`Copy::held_as_large`] tells of one that has a pointer.
    pub(super) fn too_large(
        &self,
        paths: &[Vec<u8>],
        versions: &Versions,
    ) -> Result<HashSet<Vec<u8>>, Fault> {
        let is_big = |path: &&Vec<u8>| {
            let meta = std::fs::symlink_metadata(self.folder().join(told(path)));
            meta.is_ok_and(|meta| meta.is_file() && meta.len() > BIG)
        };
        let big: Vec<Vec<u8>> = paths.iter().filter(is_big).cloned().collect();
        if big.is_empty() {
            return Ok(HashSet::new());
        }
        let mut apart = self.filtered(&big, None)?;
        apart.retain(|_, why| *why == super::Why::Lfs);
        let known = |path: &Vec<u8>| versions.get(path).into_iter().flat_map(Contents::all);
        let ids: Vec<&str> = apart.keys().flat_map(known).map(String::as_str).collect();
        let lacks = self.lacks(ids.iter().copied())?;
        let mut apart: HashSet<Vec<u8>> = apart.into_keys().collect();
        apart.retain(|path| known(path).all(|id| lacks.contains(id)));
        Ok(apart)
    }

    /// The SHA-256 of a file, read again only when it was written since.
    fn sum(&self, place: &Path, meta: &Metadata) -> Result<String, Fault> {
        let stamp = Stamp::of(meta);
        if let Ok(sums) = self.large.sums.lock()
            && let Some((then, sum)) = sums.get(place)
            && *then == stamp
        {
            return Ok(sum.clone());
        }
        let settled = is_settled(meta);
        let mut hash = Sha256::new();
        let mut file = File::open(place)?;
        let mut part = vec![0; PART];
        loop {
            match file.read(&mut part) {
                Ok(0) => break,
                Ok(n) => hash.update(&part[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
        let sum = in_letters(hash);
        if settled && let Ok(mut sums) = self.large.sums.lock() {
            sums.insert(place.to_path_buf(), (stamp, sum.clone()));
        }
        Ok(sum)
    }

    /// Remembers what was just checked.
    fn remember(&self, place: &Path, pointer: &Pointer, stamp: &Stamp) {
        if let Ok(mut sums) = self.large.sums.lock() {
            let known = (stamp.clone(), pointer.oid.clone());
            sums.insert(place.to_path_buf(), known);
        }
    }

    /// What `git status` tells of large files: it takes for a change the
    /// content that came in the place of a pointer. The pointer is that of the
    /// commit or that of the index, whatever the rules of the project say now.
    pub(super) fn told_large<'a>(&self, status: &'a [u8]) -> Result<Told<'a>, Fault> {
        let mut told = Told::default();
        let mut entries = Vec::new();
        for entry in status.split(|b| *b == 0) {
            // `1 XY sub mH mI mW hH hI path`
            let parts: Vec<&[u8]> = entry.splitn(9, |b| *b == b' ').collect();
            let [b"1", state, _, was, staged, now, head, index, path] = parts[..] else {
                continue;
            };
            if now.starts_with(b"100") {
                let id = |id: &[u8]| String::from_utf8_lossy(id).into_owned();
                let same_kind = was == now;
                // Marked again, one whose rights changed would have them
                // staged.
                let dirty = !state.ends_with(b".") && staged == now;
                entries.push((entry, same_kind, dirty, [id(head), id(index)], path));
            }
        }
        let ids = entries.iter().flat_map(|(_, _, _, ids, _)| ids);
        let ids = ids.filter(|id| id.bytes().any(|b| b != b'0'));
        let pointers = self.pointers(ids.map(String::as_str))?;
        if pointers.is_empty() {
            return Ok(told);
        }
        for (entry, same_kind, dirty, ids, path) in entries {
            let Ok(place) = on_disk(path).map(|path| self.folder().join(path)) else {
                continue;
            };
            let Ok(meta) = std::fs::symlink_metadata(&place) else {
                continue;
            };
            // One that cannot be read is as Git says.
            let held = self
                .large_at(&place, &meta, &ids, &pointers)
                .unwrap_or(None);
            if held.is_some() {
                told.known.insert(entry);
            }
            if let Some(Held::Whole(id)) = held {
                let [head, index] = &ids;
                if id == *head && same_kind {
                    told.same.insert(entry);
                }
                // The date is that of before its bytes were read.
                if id == *index
                    && dirty
                    && is_settled(&meta)
                    && let Some(pointer) = pointers.get(&id)
                {
                    told.again.push(Mark {
                        path: path.to_vec(),
                        pointer: pointer.clone(),
                        stamp: Stamp::of(&meta),
                    });
                }
            }
        }
        Ok(told)
    }

    /// Has an index hold these files, as they are in the folder `files`, as
    /// unchanged,
    /// their content being that of the pointer it has for them: the caller made
    /// sure of it. The content is not read.
    ///
    /// Git gives a file to a program, and keeps what this one answers: here,
    /// the pointer that it has already. The settings of the copy have such
    /// programs switched off, and one of them would even have Git keep the
    /// whole content. So it is run from an empty repository beside the copy,
    /// that knows nothing of these settings nor of those of the person, and
    /// that has this rule for all files whatever the project says.
    pub(super) fn mark_whole(
        &self,
        index: &Path,
        files: &Path,
        paths: &[Vec<u8>],
    ) -> Result<(), Fault> {
        if paths.is_empty() {
            return Ok(());
        }
        let folder = self.asking()?;
        std::fs::create_dir_all(folder.0.join("info"))?;
        let rule = "* filter=lfs -text -ident !eol !working-tree-encoding\n";
        std::fs::write(folder.0.join("info/attributes"), rule)?;
        let asks = |some: &[Vec<u8>]| {
            let mut c = self.git_asking(&folder);
            c.env("GIT_INDEX_FILE", for_git(index))
                .env(
                    "GIT_OBJECT_DIRECTORY",
                    for_git(&self.git_dir().join("objects")),
                )
                .env("GIT_WORK_TREE", for_git(files))
                .env("HOME", &folder.0)
                .env("XDG_CONFIG_HOME", &folder.0)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env_remove("GIT_CONFIG_GLOBAL")
                .env_remove("GIT_CONFIG_SYSTEM")
                .args(["-c", "core.bare=false"])
                .args(["-c", "filter.lfs.required=true"])
                .args(["-c", "filter.lfs.clean=git cat-file blob :0:%f"])
                .args(["update-index", "-z", "--stdin"]);
            run_with_input(c, &ended(some)).map(|_| ())
        };
        if asks(paths).is_err() {
            // One of them stops all the others.
            for path in paths {
                let _ = asks(std::slice::from_ref(path));
            }
        }
        Ok(())
    }

    /// The files of `index` that Git finds changed there, without the
    /// others that are marked.
    pub(super) fn differ_in(&self, index: &Path) -> Result<HashSet<Vec<u8>>, Fault> {
        let mut c = self.git();
        c.env("GIT_INDEX_FILE", for_git(index))
            .args(["diff-files", "--name-only", "-z", "--no-renames"])
            .arg("--ignore-submodules=all");
        let out = run(c)?.stdout;
        let paths = out.split(|b| *b == 0).filter(|path| !path.is_empty());
        Ok(paths.map(<[u8]>::to_vec).collect())
    }

    /// Where a content that left the folder is kept until a taking in ends.
    pub(super) fn stored(&self, pointer: &Pointer) -> PathBuf {
        let (a, b) = (&pointer.oid[..2], &pointer.oid[2..4]);
        self.store().join(a).join(b).join(&pointer.oid)
    }

    pub(super) fn store(&self) -> PathBuf {
        self.git_dir().join(LARGE).join("objects")
    }

    /// Takes away what a download cut short left.
    pub(super) fn sweep_large(&self) {
        let _ = super::copy::delete_folder(&self.git_dir().join(LARGE).join("tmp"));
    }

    /// Whether the content of a pointer is kept.
    pub(super) fn is_kept(&self, pointer: &Pointer) -> bool {
        std::fs::symlink_metadata(self.stored(pointer))
            .is_ok_and(|meta| meta.is_file() && meta.len() == pointer.size)
    }

    /// Puts a content that is kept back in the place of its pointer, once
    /// checked. None, and nothing changes, when there is none or when it
    /// cannot be. `again`: another file needs it too, and this one gets a copy.
    pub(super) fn put_back_large(&self, path: &[u8], again: bool) -> Option<Mark> {
        let put = || -> Result<Option<Mark>, Fault> {
            let mut listed = Listed::new(self.names()?);
            let Some(meta) = self.stand(path, true, &mut listed)? else {
                return Ok(None);
            };
            let place = self.folder().join(on_disk(path)?);
            let Some(pointer) = pointer_at(&place, &meta) else {
                return Ok(None);
            };
            if !self.is_kept(&pointer) {
                return Ok(None);
            }
            let kept = self.stored(&pointer);
            let text = std::fs::read(&place)?;
            let stamp = if again {
                let new = self.new_large()?;
                let file = File::options().write(true).create_new(true).open(&new.0)?;
                receive(&mut File::open(&kept)?, &file, &pointer, &mut |_| true)?;
                file.sync_all()?;
                drop(file);
                put_over(&new.0, &place, &text)?
            } else {
                let there = std::fs::symlink_metadata(&kept)?;
                if self.sum(&kept, &there)? != pointer.oid {
                    return Ok(None);
                }
                let stamp = put_over(&kept, &place, &text)?;
                if stamp.is_some() {
                    // It still tells that the content was here.
                    let _ = File::options().write(true).create_new(true).open(&kept);
                }
                stamp
            };
            Ok(stamp.map(|stamp| {
                self.remember(&place, &pointer, &stamp);
                Mark {
                    path: path.to_vec(),
                    pointer,
                    stamp,
                }
            }))
        };
        put().unwrap_or(None)
    }

    /// A new file to write a content in, beside the folder.
    fn new_large(&self) -> Result<ReviewIndex, Fault> {
        let folder = self.git_dir().join(LARGE).join("tmp");
        std::fs::create_dir_all(&folder)?;
        let name = format!("{}-{}", std::process::id(), next());
        Ok(ReviewIndex(folder.join(name)))
    }

    /// The pointer whose content a file is, when Git was told that it is this
    /// one of its contents: none for the text of the pointer itself.
    pub(super) fn whole_at(&self, entry: &Entry, place: &Path) -> Result<Option<Pointer>, Fault> {
        if !entry.mode.is_file() {
            return Ok(None);
        }
        let pointer = self.pointers(std::iter::once(entry.id.as_str()))?;
        let Some(pointer) = pointer.into_values().next() else {
            return Ok(None);
        };
        let Ok(meta) = std::fs::symlink_metadata(place) else {
            return Ok(None);
        };
        let is_text = !meta.is_file() || pointer_at(place, &meta).is_some();
        Ok((!is_text).then_some(pointer))
    }
}

/// Whether a new file is one that Git LFS would keep apart, and too large to
/// be copied into Git.
pub(super) fn is_big(changed: &super::Changed, place: &Path) -> bool {
    changed.blocked == Some(super::Why::Lfs)
        && changed.change == crate::Change::Added
        && matches!(changed.mode, Mode::File | Mode::Executable)
        && std::fs::symlink_metadata(place).is_ok_and(|meta| meta.len() > BIG)
}

/// The pointer that a file is the text of.
fn pointer_at(place: &Path, meta: &Metadata) -> Option<Pointer> {
    if !meta.is_file() || !Pointer::fits(meta.len()) {
        return None;
    }
    Pointer::read(&std::fs::read(place).ok()?)
}

/// Writes a content as it comes, and checks it. It stops at the first byte too
/// many: the host may send without end.
fn receive(
    content: &mut dyn Read,
    mut to: &File,
    pointer: &Pointer,
    on: OnProgress,
) -> Result<(), Fault> {
    use std::io::Write;
    let mut hash = Sha256::new();
    let mut part = vec![0; PART];
    let mut done: u64 = 0;
    loop {
        let percent = u128::from(done) * 100 / u128::from(pointer.size.max(1));
        let now = Progress {
            step: Step::Receiving,
            percent: u8::try_from(percent).ok(),
            received: Some(done),
        };
        if !on(now) {
            return Err(Fault::Cancelled);
        }
        let read = match content.read(&mut part) {
            Ok(0) => break,
            Ok(n) => &part[..n],
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Fault::Network(e.kind().to_string())),
        };
        done += read.len() as u64;
        if done > pointer.size {
            return Err(Fault::Wrong);
        }
        hash.update(read);
        to.write_all(read).map_err(|e| no_room(e, pointer))?;
    }
    if done != pointer.size || in_letters(hash) != pointer.oid {
        return Err(Fault::Wrong);
    }
    Ok(())
}

/// What the disk said while a large file was written.
fn no_room(e: std::io::Error, pointer: &Pointer) -> Fault {
    use std::io::ErrorKind::{QuotaExceeded, StorageFull};
    match e.kind() {
        StorageFull | QuotaExceeded => Fault::NoRoom(pointer.size),
        _ => e.into(),
    }
}

/// Whether a file was last written long enough ago. One just written can be
/// written again within the same tick of the clock: nothing would tell it.
pub(super) fn is_settled(meta: &Metadata) -> bool {
    let settled = |date: SystemTime| date.elapsed().is_ok_and(|age| age.as_secs() >= 3);
    meta.modified().is_ok_and(settled)
}

fn in_letters(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Puts a content over the text `text` of its pointer, with the rights of this
/// one. It tells the content as it is there; none when something else is there
/// now: it stays.
fn put_over(from: &Path, place: &Path, text: &[u8]) -> Result<Option<Stamp>, Fault> {
    let rights = match std::fs::symlink_metadata(place) {
        Ok(meta) => meta.permissions(),
        // Moved or deleted since.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if let Ok(file) = File::options().write(true).open(from) {
        // Git looks again at the files as recent as its index. The date is
        // that of the content: it is no other for being a little earlier.
        let date = SystemTime::now() - Duration::from_secs(10);
        let _ = file.set_times(FileTimes::new().set_modified(date));
    }
    if cfg!(unix) {
        std::fs::set_permissions(from, rights.clone())?;
    }
    let put = std::fs::symlink_metadata(from)?;
    // Looked at last: a program may have written there since.
    let is_still = || {
        let there = std::fs::symlink_metadata(place).is_ok_and(|meta| meta.is_file());
        there && std::fs::read(place).is_ok_and(|now| now == text)
    };
    if !is_still() {
        return Ok(None);
    }
    let locked = !cfg!(unix) && rights.readonly();
    if locked {
        // Windows would not replace it.
        super::copy::writable(place);
    }
    let done = rename(from, place);
    if locked {
        let _ = std::fs::set_permissions(place, rights);
    }
    done?;
    #[cfg(unix)]
    if let Some(folder) = place.parent()
        && let Ok(folder) = File::open(folder)
    {
        let _ = folder.sync_all();
    }
    // A program may have written there already: it is not the content then.
    let now = std::fs::symlink_metadata(place).map(|meta| Stamp::of(&meta));
    let put = Stamp::of(&put);
    Ok(Some(
        now.ok().filter(|now| now.is_moved(&put)).unwrap_or(put),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk that is always full.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_is_told_with_the_room_it_needs() {
        let full = File::options().write(true).open("/dev/full").unwrap();
        let content = vec![7; 3 * PART];
        let mut hash = Sha256::new();
        hash.update(&content);
        let pointer = Pointer::new(&in_letters(hash), content.len() as u64).unwrap();
        let answer = receive(&mut &content[..], &full, &pointer, &mut |_| true);
        assert_eq!(answer, Err(Fault::NoRoom(content.len() as u64)));
    }

    const SUM: &str = "4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393";

    #[test]
    fn a_pointer_is_known_by_its_text() {
        let usual = format!("{VERSION}\noid sha256:{SUM}\nsize 12345\n");
        let program = format!("ext-0-foo sha256:{SUM}");
        let with = |lines: &str| format!("{VERSION}\n{lines}");
        for (text, size, needs) in [
            (usual.clone(), 12345, false),
            // Git can have written the ends of lines of Windows.
            (usual.replace('\n', "\r\n"), 12345, false),
            (usual.trim_end().to_owned(), 12345, false),
            (with(&format!("oid sha256:{SUM}\nsize 0\n")), 0, false),
            (
                with(&format!("oid sha256:{SUM}\nsize {}\n", u64::MAX)),
                u64::MAX,
                false,
            ),
            (
                with(&format!("{program}\noid sha256:{SUM}\nsize 7\n")),
                7,
                true,
            ),
            (
                with(&format!(
                    "{program}\next-1-bar sha256:{SUM}\noid sha256:{SUM}\nsize 7\n"
                )),
                7,
                true,
            ),
        ] {
            let read = Pointer::read(text.as_bytes()).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((read.oid(), read.size()), (SUM, size), "{text}");
            assert_eq!(read.needs_program(), needs, "{text}");
            // Written again, it is the same.
            let plain = text.replace('\r', "");
            assert_eq!(read.text().trim_end(), plain.trim_end());
            assert_eq!(Pointer::read(read.text().as_bytes()), Some(read));
        }
        assert_eq!(Pointer::new(SUM, 12345).unwrap().text(), usual);
        assert_eq!(Pointer::new("4d7a", 1), None);
    }

    #[test]
    fn a_pointer_is_found_at_a_place() {
        let dir = std::env::temp_dir().join(format!("vyron-pointer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (one, other) = (dir.join("film.bin"), dir.join("notes.txt"));
        let pointer = Pointer::new(SUM, 12345).unwrap();
        std::fs::write(&one, pointer.text()).unwrap();
        std::fs::write(&other, "-".repeat(pointer.text().len())).unwrap();
        assert!(Pointer::fits(pointer.text().len() as u64));
        assert_eq!(Pointer::at(&one), Some(pointer));
        for path in [&other, &dir, &dir.join("none")] {
            assert_eq!(Pointer::at(path), None, "{path:?}");
        }
        assert!(!Pointer::fits(0));
        assert!(!Pointer::fits(Pointer::MOST));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn any_other_text_is_a_file_as_any_other() {
        let usual = format!("{VERSION}\noid sha256:{SUM}\nsize 12345\n");
        let with = |lines: &str| format!("{VERSION}\n{lines}");
        let long = "1".repeat(1024);
        for text in [
            String::new(),
            "size 12345\n".to_owned(),
            VERSION.to_owned(),
            // Another version of the format, or none.
            usual.replace("v1", "v2"),
            usual.replacen("version ", "", 1),
            format!("\n{usual}"),
            format!("\u{feff}{usual}"),
            // One key is missing, is there twice, or is not in its place.
            with(&format!("oid sha256:{SUM}\n")),
            with("size 12345\n"),
            with(&format!("size 12345\noid sha256:{SUM}\n")),
            with(&format!("oid sha256:{SUM}\noid sha256:{SUM}\nsize 1\n")),
            with(&format!("oid sha256:{SUM}\nsize 1\nsize 2\n")),
            with(&format!("oid sha256:{SUM}\next-0-a b\nsize 1\n")),
            // One that nobody knows.
            with(&format!("name film\noid sha256:{SUM}\nsize 1\n")),
            with(&format!("oid sha256:{SUM}\nsize 1\nzone x\n")),
            // Another hash, or not one.
            usual.replace("sha256:", "sha512:"),
            usual.replace("sha256:", ""),
            usual.replace("4d7a", "4D7A"),
            usual.replace("4d7a", "4d7"),
            usual.replace("4d7a", "zzzz"),
            // Not a number of bytes.
            usual.replace("12345", "-1"),
            usual.replace("12345", "+1"),
            usual.replace("12345", "012"),
            usual.replace("12345", " 12"),
            usual.replace("12345", "12 "),
            usual.replace("12345", "1e3"),
            usual.replace("12345", ""),
            usual.replace("12345", "18446744073709551616"),
            // Something comes after.
            format!("{usual}\n"),
            format!("{usual}and more\n"),
            // Too long for one.
            with(&format!("ext-0-a {long}\noid sha256:{SUM}\nsize 1\n")),
        ] {
            assert_eq!(Pointer::read(text.as_bytes()), None, "{text}");
        }
        let mut bytes = usual.into_bytes();
        bytes[60] = 0xff;
        assert_eq!(Pointer::read(&bytes), None);
    }

    #[test]
    fn a_window_knows_what_a_file_is_without_the_disk() {
        let pointer = Pointer::new(SUM, 9).unwrap();
        let files = [("a.bin", Some(pointer.clone())), ("b.bin", None)];
        let files = files.map(|(name, pointer)| (PathBuf::from(name), pointer));
        let large = LargeFiles {
            files: files.into_iter().collect(),
        };
        let kind = |name: &str| large.kind(Path::new(name));
        assert_eq!(kind("a.bin"), FileKind::Pointer(pointer.clone()));
        assert_eq!(kind("b.bin"), FileKind::Full);
        assert_eq!(kind("c.bin"), FileKind::Ordinary);
        let left: Vec<_> = large.to_download().collect();
        assert_eq!(left, [(Path::new("a.bin"), &pointer)]);
    }
}
