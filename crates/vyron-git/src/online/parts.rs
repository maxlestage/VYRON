//! A light copy: one of a very large project, of which only the files asked
//! for were downloaded.
//!
//! All the names are here, and the contents of some. A file is *away* when it
//! is in the project and not on this computer. An *unseen* file is one that
//! something wrote on the disk at the place of an away one: a program, a
//! command of the person.
//!
//! What keeps an away file from being lost, or from passing for an empty one:
//!
//! - Nothing is ever written in its place: no empty file, no text that says
//!   what it is. It has the mark of Git that says to not look for it on the
//!   disk (`--skip-worktree`), and is not told as deleted.
//! - A content that is missing is an error, in VYRON and in the terminal. An
//!   ordinary partial clone would ask the host for it without a word, in the
//!   middle of any command. Here the only remote Git may ask is one that can
//!   never answer: [`NOT_HERE`], whose name says why. VYRON downloads what was
//!   asked for, and nothing else.
//! - [`Parts`] says what was asked for. Whether the content is here does not
//!   tell it: two files with the same bytes share one, and all the empty files
//!   of a project are the same.
//! - What the host has and that was never on this computer is neither changed
//!   nor deleted by a publication: [`Why::Unseen`].

use super::access::{Until, armed, fault, long_until};
use super::copy::{
    BASE, Changed, Copy, Entry, Ground, LISTING, Mode, Names, Room, can_name, ended, from_git,
    is_skipped, mode_of, needs_room, odd_on_windows, read_marks, read_tree, spelled, to_git,
    unspelled,
};
use super::known::SIZES;
use super::lfs::Held;
use super::take::{Tree, above, folded, is_absent, told};
use super::{Access, Address, Fault, OnProgress, Progress, Step, Why};
use crate::worktree::for_git;
use crate::{Change, run_in_own_with_input as run_with_input};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::Metadata;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The remote a light copy has for the contents that are not here. Git shows
/// its name when it misses one: `transport 'vyron-file-not-downloaded' not
/// allowed`.
pub const NOT_HERE: &str = "vyron-file-not-downloaded";

/// What Git says when the host sends everything, whatever was asked.
pub(super) const NO_FILTER: &str = "filtering not recognized by server";
/// The files without their contents.
const FILTER: &str = "--filter=blob:none";
/// How many contents are asked for at once: those that came stay after a stop.
const BATCH: usize = 2_000;
/// Up to how many contents are looked for one by one: Git reads its folders
/// again for each that is missing, and it takes less time than to list all it
/// has only while they are few.
const FEW: usize = 500;
/// The files Git reads its rules in, wherever they are.
const RULES: [&[u8]; 2] = [b".gitattributes", b".gitignore"];
/// The beginning of the name of a list of contents to ask for.
pub(super) const WANTED: &str = "wanted-";
/// The files being brought, until each has lost its mark: in the folder of
/// Git, each path followed by a zero.
const BRINGING: &str = "bringing";

/// What was asked for: the rest of the project is away. Each path is as
/// [`spelled`] writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Parts {
    /// The folders, with all that is in them, now and later.
    #[serde(default)]
    pub(super) folders: BTreeSet<String>,
    /// The files that are in none of these. One that was deleted here can be
    /// told from one that never came by its line alone.
    #[serde(default)]
    pub(super) files: BTreeSet<String>,
}

impl Parts {
    /// Asks for some folders, relative to the opened one.
    fn of(folders: &[PathBuf]) -> Result<Parts, Fault> {
        let spell = |folder: &PathBuf| {
            let path = to_git(folder).ok_or_else(|| Fault::BadName(folder.clone()))?;
            Ok(spelled(&path))
        };
        Ok(Parts {
            folders: folders.iter().map(spell).collect::<Result<_, Fault>>()?,
            files: BTreeSet::new(),
        })
    }

    /// Whether each is a path inside the project.
    pub(super) fn is_sound(&self) -> bool {
        self.folders.iter().chain(&self.files).all(|text| {
            unspelled(text).is_some_and(|path| {
                path.split(|b| *b == b'/')
                    .all(|name| !matches!(name, b"" | b"." | b".."))
            })
        })
    }

    /// Asks for a folder too, with all that is in it.
    pub(super) fn add_folder(&mut self, folder: &[u8]) {
        let expected = self.expected();
        if expected.folders.contains(folder) || above(folder).any(|f| expected.folders.contains(f))
        {
            return;
        }
        // Said by the folder from now on.
        let out = |text: &String| {
            unspelled(text).is_none_or(|path| !above(&path).any(|above| above == folder))
        };
        self.folders.retain(out);
        self.files.retain(out);
        self.folders.insert(spelled(folder));
    }

    pub(super) fn expected(&self) -> Expected {
        let paths = |texts: &BTreeSet<String>| texts.iter().filter_map(|t| unspelled(t)).collect();
        Expected {
            folders: paths(&self.folders),
            files: paths(&self.files),
        }
    }
}

/// The files that were asked for, to look many up.
#[derive(Debug, Default)]
pub(super) struct Expected {
    folders: HashSet<Vec<u8>>,
    files: HashSet<Vec<u8>>,
}

impl Expected {
    /// Whether a file was asked for. Those at the root always are.
    pub(super) fn has(&self, path: &[u8]) -> bool {
        !path.contains(&b'/')
            || self.files.contains(path)
            || above(path).any(|folder| self.folders.contains(folder))
    }
}

/// The settings that have Git ask nobody for what is missing.
fn settings() -> [(String, &'static str); 6] {
    // `NOT_HERE`, then what has Git look for a program of this name.
    let url = "vyron-file-not-downloaded::";
    let remote = |name: &str| format!("remote.{NOT_HERE}.{name}");
    [
        ("core.repositoryformatversion".to_owned(), "1"),
        (remote("url"), url),
        (remote("promisor"), "true"),
        // Git writes it by itself otherwise, the first time it misses one.
        (remote("partialclonefilter"), "blob:none"),
        (remote("skipfetchall"), "true"),
        (format!("protocol.{NOT_HERE}.allow"), "never"),
    ]
}

/// Gives a command more settings than those it has in its environment.
pub(super) fn give(command: &mut Command, settings: &[(String, &str)]) {
    const COUNT: &str = "GIT_CONFIG_COUNT";
    let had = command.get_envs().find(|(name, _)| *name == COUNT);
    let had = had.and_then(|(_, value)| value?.to_str()?.parse().ok());
    let had: usize = had.unwrap_or(0);
    command.env(COUNT, (had + settings.len()).to_string());
    for (i, (key, value)) in (had..).zip(settings) {
        command
            .env(format!("GIT_CONFIG_KEY_{i}"), key)
            .env(format!("GIT_CONFIG_VALUE_{i}"), value);
    }
}

/// Has a push ask the host what it has before it sends. It only looks at where
/// the branches are otherwise: once others published, none is at the version a
/// light copy started from, and Git would send that one whole, with what never
/// came here. A Git older than 2.32 does not know the first of these.
pub(super) fn ask_first(command: &mut Command) {
    let settings = [
        ("push.negotiate".to_owned(), "true"),
        ("protocol.version".to_owned(), "2"),
    ];
    give(command, &settings);
}

/// Has a fetch, and it alone, take the host for one that keeps what it does
/// not send. Without both, Git would write it in the settings of the copy, and
/// ask that host by itself from then on.
fn promise(command: &mut Command, address: &Address) {
    let url = address.url();
    let settings = [
        (format!("remote.{url}.promisor"), "true"),
        (format!("remote.{url}.partialclonefilter"), "blob:none"),
        // The one where a content can be asked for by its name.
        ("protocol.version".to_owned(), "2"),
    ];
    give(command, &settings);
}

impl Ground {
    /// The settings of a light copy that it does not have, to be made. None in
    /// a whole one.
    pub(super) fn unset(&self) -> Vec<(String, String)> {
        if !self.light {
            return Vec::new();
        }
        let names = format!(r"^(core\.repositoryformatversion$|(remote|protocol)\.{NOT_HERE}\.)");
        // It ends with 1 when there is none.
        let out = self.ask(&["config", "-z", "--get-regexp", &names]);
        let out = String::from_utf8_lossy(&out.unwrap_or_default()).into_owned();
        // The last one counts.
        let found: HashMap<&str, &str> = out
            .split('\0')
            .filter_map(|entry| entry.split_once('\n'))
            .collect();
        settings()
            .into_iter()
            .filter(|(key, value)| found.get(key.as_str()) != Some(value))
            .map(|(key, value)| (key, value.to_owned()))
            .collect()
    }

    /// Runs a fetch, the filter still to be said, of `what` or of what the
    /// command reads.
    fn fetch_light(
        &self,
        mut command: Command,
        address: &Address,
        what: &[&str],
        access: &Access,
        on: OnProgress,
    ) -> Result<super::access::Said, Fault> {
        promise(&mut command, address);
        command.args([FILTER, "--", address.url()]).args(what);
        let said = long_until(command, access, Step::Asking, on, Until::Words(NO_FILTER));
        if matches!(said, Ok(None) | Err(Fault::Cancelled)) {
            self.sweep_fetch();
        }
        let said = said?.ok_or(Fault::NoFilter)?;
        // It knows filters, and not this one.
        if !said.ok && said.err.contains("filter 'blob:none' not supported") {
            return Err(Fault::NoFilter);
        }
        Ok(said)
    }

    /// The end of [`Ground::bring`]: the names come, and no content.
    pub(super) fn bring_light(
        &self,
        command: Command,
        address: &Address,
        what: &str,
        access: &Access,
        on: OnProgress,
    ) -> Result<super::access::Said, Fault> {
        self.fetch_light(command, address, &[what], access, on)
    }

    /// Downloads contents by their names. After a stop, those that came are
    /// here to stay, and can be asked for again.
    pub(super) fn fetch_blobs(
        &self,
        address: &Address,
        ids: &BTreeSet<&str>,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        let all: Vec<&str> = ids.iter().copied().collect();
        // What the parts before this one weighed.
        let mut before = 0;
        for (n, batch) in all.chunks(BATCH).enumerate() {
            // Too many for the arguments of a command.
            let list = self.passing(WANTED);
            let mut file = std::fs::File::create(&list.0)?;
            file.write_all(batch.join("\n").as_bytes())?;
            file.write_all(b"\n")?;
            drop(file);
            let mut c = armed(self.git(), address, access)?;
            // The host is not told what is here: it would leave out what goes
            // with it, and that is missing.
            give(&mut c, &[("fetch.negotiationAlgorithm".to_owned(), "noop")]);
            c.args(["fetch", "--progress", "--no-tags", "--stdin"])
                .args(["--no-recurse-submodules", "--no-write-fetch-head"])
                .arg("--no-auto-maintenance")
                .stdin(std::fs::File::open(&list.0)?);
            let mut came = 0;
            let mut whole = |now: Progress| {
                came = now.received.unwrap_or(came);
                let part = usize::from(now.percent.unwrap_or(0)) * batch.len();
                let part = if now.step == Step::Receiving { part } else { 0 };
                let done = (n * BATCH * 100 + part) / all.len();
                on(Progress {
                    step: Step::Receiving,
                    percent: u8::try_from(done).ok(),
                    received: Some(before + came).filter(|n| *n > 0),
                })
            };
            let said = self.fetch_light(c, address, &[], access, &mut whole)?;
            before += came;
            if !said.ok {
                return Err(if said.err.contains("unadvertised object") {
                    Fault::NoPieces
                } else if said.err.contains("not our ref") {
                    Fault::NotThere
                } else {
                    fault(&said.err, address)
                });
            }
        }
        Ok(())
    }

    /// Makes `index` the index of a commit or of a tree, whatever it was. In a
    /// light copy, no content is looked for.
    pub(super) fn index_of(&self, index: &Path, tree: &str) -> Result<(), Fault> {
        self.index_without(index, tree, &[])
    }

    /// The same, but for the files `gone`.
    pub(super) fn index_without(
        &self,
        index: &Path,
        tree: &str,
        gone: &[Vec<u8>],
    ) -> Result<(), Fault> {
        let on_index = |args: &[&str], input: &[u8]| -> Result<(), Fault> {
            let mut c = self.git();
            c.env("GIT_INDEX_FILE", for_git(index)).args(args);
            run_with_input(c, input)?;
            Ok(())
        };
        if !self.light {
            on_index(&["read-tree", tree], b"")?;
            if gone.is_empty() {
                return Ok(());
            }
            let args = ["update-index", "--force-remove", "-z", "--stdin"];
            return on_index(&args, &ended(gone));
        }
        // Names are added to an index, and the old ones would stay in it.
        if let Err(e) = std::fs::remove_file(index)
            && !is_absent(&e)
        {
            return Err(e.into());
        }
        let mut list = self.ask(&["ls-tree", "-r", "-z", tree])?;
        if !gone.is_empty() {
            let gone: HashSet<&[u8]> = gone.iter().map(Vec::as_slice).collect();
            let is_gone = |line: &&[u8]| {
                let path = line.splitn(2, |b| *b == b'\t').nth(1);
                path.is_some_and(|path| gone.contains(path.strip_suffix(&[0]).unwrap_or(path)))
            };
            let lines = list.split_inclusive(|b| *b == 0);
            list = lines
                .filter(|line| !is_gone(line))
                .flatten()
                .copied()
                .collect();
        }
        if list.is_empty() {
            return Ok(());
        }
        on_index(&["update-index", "-z", "--index-info"], &list)
    }

    /// Those of some contents that are not here. Git lists what it has, and
    /// looks for nothing: any question about one that is missing would have it
    /// ask a remote, or read all its folders again for each.
    pub(super) fn missing<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
    ) -> Result<HashSet<String>, Fault> {
        let mut missing: HashSet<&str> = ids.collect();
        if missing.is_empty() {
            return Ok(HashSet::new());
        }
        let mut c = self.git();
        c.args(["cat-file", "--batch-all-objects", "--unordered"])
            .arg("--batch-check=%(objectname)")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().map_err(|e| Fault::NoGit(e.to_string()))?;
        let mut line = String::new();
        // With all its history, a large project has millions: they are not
        // kept.
        let read = child.stdout.take().map_or(Err(Fault::Gone), |out| {
            let mut out = BufReader::new(out);
            while !missing.is_empty() && out.read_line(&mut line)? > 0 {
                missing.remove(line.trim_end());
                line.clear();
            }
            Ok(())
        });
        let enough = missing.is_empty() || read.is_err();
        if enough {
            let _ = child.kill();
        }
        let ended = child.wait()?;
        read?;
        if !enough && !ended.success() {
            // Cut in the middle, it would tell as missing what is here.
            return Err(Fault::Git("git cat-file did not list everything".into()));
        }
        Ok(missing.into_iter().map(str::to_owned).collect())
    }

    /// Whether a commit is here with all its folders, whatever it has of their
    /// files.
    pub(super) fn has_folders(&self, commit: &str) -> bool {
        let mut args = vec!["rev-list", "--objects", "--missing=print", "--no-walk"];
        args.extend(["--quiet", FILTER, commit]);
        self.ask(&args).is_ok_and(|missing| missing.is_empty())
    }

    /// Whether a content is here.
    fn has(&self, id: &str) -> bool {
        // Without this last word on what is missing, it would be asked for.
        let args = ["rev-list", "--objects", "--missing=print", "--no-walk"];
        let out = self.ask(&[&args[..], &["--quiet", id]].concat());
        // Some versions of Git say no, the others name it.
        out.is_ok_and(|missing| missing.is_empty())
    }

    /// Writes the files of the commit that were asked for, once they are
    /// downloaded, and marks the others.
    pub(super) fn fill_parts(
        &mut self,
        address: &Address,
        parts: &Parts,
        names: Option<Names>,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        let names = match names {
            Some(names) => names,
            None => self.names()?,
        };
        let out = self.ask(&["ls-tree", "-r", "-z", "HEAD"])?;
        let mut files: Vec<(&[u8], Entry, bool)> = read_tree(&out)
            .map(|(path, entry)| (path, entry, true))
            .collect();
        let expected = parts.expected();
        for (path, entry, comes) in &mut files {
            // Another project is an empty folder, as in a whole copy.
            *comes = entry.mode == Mode::Submodule || expected.has(path);
        }
        if needs_room(names) {
            can_name(&files.iter().map(|(path, ..)| *path).collect::<Vec<_>>())?;
            let mut room = Room::new(names);
            for (path, _, comes) in &mut files {
                // Those that stay away are in the index all the same.
                self.odd_names |= room.is_odd(path);
                *comes = *comes && room.take(path);
            }
        }
        self.index_of(&self.index(), "HEAD")?;
        let wanted: BTreeSet<&str> = files
            .iter()
            .filter(|(path, entry, comes)| {
                entry.mode != Mode::Submodule && (*comes || is_rules(path))
            })
            .map(|(_, entry, _)| entry.id.as_str())
            .collect();
        self.fetch_blobs(address, &wanted, access, on)?;
        let away = files.iter().filter(|(_, _, comes)| !comes);
        let away: Vec<Vec<u8>> = away.map(|(path, ..)| path.to_vec()).collect();
        if !away.is_empty() {
            let mut c = self.git();
            c.args(["update-index", "--skip-worktree", "-z", "--stdin"]);
            run_with_input(c, &ended(&away))?;
        }
        self.write_out(address, access, on)
    }
}

/// What the host has at a path, as far as this copy goes: `online` when a
/// command brought that version, else what the copy holds of it.
pub(super) fn of_host<'a>(path: &[u8], head: &Tree, host: &'a OnHost) -> Option<&'a Entry> {
    let there = host.online.get(path);
    if head.get(path) == there {
        there
    } else {
        host.held.get(path)
    }
}

/// Whether Git reads its rules in this file: it stops without it, wherever it
/// is. Those of a folder that is away stay in Git, not on the disk.
pub(super) fn is_rules(path: &[u8]) -> bool {
    let name = path.rsplit(|b| *b == b'/').next().unwrap_or(path);
    RULES.contains(&name)
}

/// Contents, by their names.
pub(super) type Ids = BTreeSet<String>;

/// The files of an index: those that are marked, then the others.
pub(super) type Marks = (Vec<(Vec<u8>, Entry)>, Vec<Vec<u8>>);

/// The files marked, by what is at their place.
#[derive(Debug, Default)]
pub(super) struct Marked {
    /// Not on this computer.
    pub(super) away: Vec<Vec<u8>>,
    /// There all the same: something wrote them.
    pub(super) unseen: Vec<Unseen>,
    /// Those this disk cannot hold beside the files that are here.
    pub(super) absent: Vec<Vec<u8>>,
}

/// A file at the place of an away one.
#[derive(Debug)]
pub(super) struct Unseen {
    pub(super) path: Vec<u8>,
    /// What the project has there.
    pub(super) entry: Entry,
    /// Where it is: on some disks, its name can be written otherwise.
    pub(super) place: PathBuf,
    /// What it is now.
    pub(super) mode: Mode,
}

/// The versions of the host that a light copy knows of.
pub(super) struct OnHost {
    /// The last one that what is here follows: see [`Copy::held`].
    pub(super) held: Tree,
    /// The last one a command brought. It can be further, and nothing here
    /// tells then that the person has any of it: they may only have fetched.
    pub(super) online: Tree,
}

/// What the host has, for a review to know what never was on this computer.
pub(super) struct Theirs {
    /// The commit of [`OnHost::held`].
    pub(super) held: String,
    host: OnHost,
    marked: HashSet<Vec<u8>>,
    expected: Expected,
}

/// A folder of the project, and how much of it is on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSize {
    /// Relative to the opened folder; empty for that one.
    pub path: PathBuf,
    /// How many files it has, those of its own folders too.
    pub files: usize,
    /// How many of them are only online.
    pub away: usize,
}

impl Copy {
    /// Opens a project of which only some files are downloaded: those at the
    /// root and those of `folders`, relative to the opened one. All the names
    /// come: [`Copy::away`] tells the others. As [`Copy::open`] otherwise.
    pub fn open_light(
        root: &Path,
        address: &Address,
        branch: &str,
        folders: &[PathBuf],
        access: &Access,
        on: OnProgress,
    ) -> Result<Copy, Fault> {
        let parts = Parts::of(folders)?;
        Copy::open_parts(root, address, branch, access, None, Some(parts), on)
    }

    /// Whether only some of the files were downloaded.
    pub fn is_light(&self) -> bool {
        self.ground.light
    }

    /// The files of the project that are not on this computer, in the order of
    /// Git: they are neither empty nor deleted. None in a whole copy.
    pub fn away(&self) -> Result<Vec<PathBuf>, Fault> {
        Ok(self.looked_at(None)?.away.iter().map(|p| told(p)).collect())
    }

    /// The folders of the project, in the order of Git, that of the root
    /// first with an empty path: how many files each has, those of its own
    /// folders too, and how many of them are not on this computer. The files
    /// this disk cannot hold, and the other repositories, are not counted.
    pub fn folders(&self) -> Result<Vec<FolderSize>, Fault> {
        let marked = self.looked_at(None)?;
        let away: HashSet<&Vec<u8>> = marked.away.iter().collect();
        let absent: HashSet<&Vec<u8>> = marked.absent.iter().collect();
        let mut found: BTreeMap<Vec<u8>, (usize, usize)> = BTreeMap::new();
        found.insert(Vec::new(), (0, 0));
        for (path, entry) in &self.index()? {
            if entry.mode == Mode::Submodule || absent.contains(path) {
                continue;
            }
            let is_away = usize::from(away.contains(path));
            for folder in std::iter::once(&b""[..]).chain(above(path)) {
                // Most of the files share their folders: they are not written
                // down again.
                if let Some((files, there)) = found.get_mut(folder) {
                    *files += 1;
                    *there += is_away;
                } else {
                    found.insert(folder.to_vec(), (1, is_away));
                }
            }
        }
        let found = found.into_iter().map(|(path, (files, away))| FolderSize {
            path: told(&path),
            files,
            away,
        });
        Ok(found.collect())
    }

    /// The files that something wrote at the place of those that are not here.
    /// Nobody saw their version online.
    pub fn unseen(&self) -> Result<Vec<PathBuf>, Fault> {
        let marked = self.looked_at(None)?;
        Ok(marked.unseen.iter().map(|one| told(&one.path)).collect())
    }

    /// Whether this disk takes two names for one when only their capitals
    /// differ: a list of [these files](Copy::away) is then searched so.
    pub fn one_case(&self) -> Result<bool, Fault> {
        Ok(self.names()?.one_case)
    }

    /// The files this disk cannot hold beside those that are here. In a light
    /// copy alone: a whole one has no other marks.
    pub(super) fn names_not_held(&self) -> Result<Vec<Vec<u8>>, Fault> {
        Ok(self.looked_at(None)?.absent)
    }

    /// Those marked with nothing at their place, whatever the reason.
    pub(super) fn not_there(&self) -> Result<HashSet<Vec<u8>>, Fault> {
        let marked = self.looked_at(None)?;
        Ok(marked.away.into_iter().chain(marked.absent).collect())
    }

    /// Those of some files of the project that stay online when they arrive
    /// there: nobody asked for them, and nothing is at their place. None in a
    /// whole copy.
    pub(super) fn stay_away<'a>(
        &self,
        paths: impl Iterator<Item = &'a Vec<u8>>,
    ) -> Result<HashSet<Vec<u8>>, Fault> {
        let mut stay = HashSet::new();
        if !self.is_light() {
            return Ok(stay);
        }
        let expected = self.expected();
        let mut walk = Walk::new(self.folder(), self.names()?);
        for path in paths.filter(|path| !expected.has(path)) {
            if walk.at(path)?.is_none_or(|(_, meta)| meta.is_dir()) {
                stay.insert(path.clone());
            }
        }
        Ok(stay)
    }

    /// The contents of a light copy that bringing in the version `tip` reads,
    /// `before` being what both sides started from; and those it can do
    /// without. For the files that stay online, none is needed.
    pub(super) fn read_by_taking(&self, before: &str, tip: &str) -> Result<[Ids; 2], Fault> {
        let (mut must, mut may) = (Ids::new(), Ids::new());
        // By the rules of that version, wherever they are.
        must.extend(self.rules_of(self.tree(tip)?));
        let theirs = self.moves(before, tip)?;
        let (before, head) = (self.tree(before)?, self.tree("HEAD")?);
        let (marked, _) = self.marks_of(None)?;
        let marked: HashMap<Vec<u8>, Entry> = marked.into_iter().collect();
        let stay = self.stay_away(theirs.keys().chain(marked.keys()))?;
        let ids = |entry: Option<&Entry>| {
            let file = entry.filter(|e| e.mode != Mode::Submodule);
            file.map(|e| e.id.clone())
        };
        for (path, (was, is)) in &theirs {
            let mine = marked.get(path);
            let nobody = mine == was.as_ref() || mine == is.as_ref();
            if stay.contains(path) && nobody && (mine.is_none() || mine == head.get(path)) {
                continue;
            }
            // Changed by a command of the person, here or not.
            must.extend(ids(is.as_ref()));
            must.extend(ids(mine.filter(|_| stay.contains(path))));
            may.extend(ids(was.as_ref()));
        }
        for (path, mine) in &marked {
            // The same: it is a change from now on, and has to be seen.
            let differs = before.get(path) != Some(mine);
            if differs && !theirs.contains_key(path) && stay.contains(path) {
                must.extend(ids(Some(mine)));
            }
        }
        Ok([must, may])
    }

    /// The contents of the files of rules of a tree.
    fn rules_of(&self, tree: Tree) -> impl Iterator<Item = String> + use<> {
        let rules = tree.into_iter().filter(|(path, _)| is_rules(path));
        rules
            .filter(|(_, e)| e.mode != Mode::Submodule)
            .map(|(_, e)| e.id)
    }

    /// Downloads the rules of the project that are not here, wherever they
    /// are: a merge made by hand can have moved some, and nothing can be told
    /// of the files without them.
    pub(super) fn bring_rules(&self, access: &Access, on: OnProgress) -> Result<(), Fault> {
        if !self.is_light() {
            return Ok(());
        }
        let rules: Ids = self.rules_of(self.index()?).collect();
        self.fetch_missing(&rules, access, on)
    }

    /// Downloads those of these contents that are not here.
    pub(super) fn fetch_missing(
        &self,
        ids: &Ids,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        let lacks = self.lacks(ids.iter().map(String::as_str))?;
        let lacks: BTreeSet<&str> = lacks.iter().map(String::as_str).collect();
        self.ground.fetch_blobs(self.address(), &lacks, access, on)
    }

    /// Those of these contents that are not here: none in a whole copy.
    pub(super) fn lacks<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
    ) -> Result<HashSet<String>, Fault> {
        if !self.is_light() {
            return Ok(HashSet::new());
        }
        let learned = self.ground.here();
        let ids: HashSet<&str> = ids.filter(|id| learned.size(id).is_none()).collect();
        if ids.len() > FEW {
            return self.ground.missing(ids.into_iter());
        }
        let is_known = |id: &&str| self.ground.still_lacks(id);
        let (known, ids): (HashSet<&str>, HashSet<&str>) = ids.into_iter().partition(is_known);
        let mut lacks: HashSet<String> = known.into_iter().map(str::to_owned).collect();
        if ids.is_empty() {
            return Ok(lacks);
        }
        // Asked in a repository that only has the contents of this one: it
        // knows no remote, and says what is missing without looking for it.
        let folder = self.asking()?;
        let mut c = self.git_asking(&folder);
        c.env(
            "GIT_OBJECT_DIRECTORY",
            for_git(&self.git_dir().join("objects")),
        )
        // Their size too: it is what is asked next of those that are here.
        .args(["cat-file", SIZES]);
        let input: String = ids.iter().map(|id| format!("{id}\n")).collect();
        // `<hash> <size>`, or `<hash> missing`.
        let here = learned.sizes(&run_with_input(c, input.as_bytes())?.stdout);
        let new = ids.into_iter().filter(|id| !here.contains_key(*id));
        let new: Vec<String> = new.map(str::to_owned).collect();
        learned.miss(new.iter());
        lacks.extend(new);
        Ok(lacks)
    }

    /// Those of some files that something is at the place of, and whose
    /// version in the project is not here. Git stops when it has to read it,
    /// and it can have to: to tell whether a text has the ends of lines it
    /// had. None in a whole copy.
    pub(super) fn unreadable<'a>(
        &self,
        files: impl Iterator<Item = (&'a Vec<u8>, &'a Entry)>,
    ) -> Result<Vec<Vec<u8>>, Fault> {
        if !self.is_light() {
            return Ok(Vec::new());
        }
        let mut files: Vec<_> = files.filter(|(_, e)| e.mode != Mode::Submodule).collect();
        let lacks = self.lacks(files.iter().map(|(_, e)| e.id.as_str()))?;
        files.retain(|(_, e)| lacks.contains(&e.id));
        let mut walk = Walk::new(self.folder(), self.names()?);
        let mut unread = Vec::new();
        for (path, _) in files {
            if walk.at(path)?.is_some_and(|(_, meta)| !meta.is_dir()) {
                unread.push(path.clone());
            }
        }
        Ok(unread)
    }

    /// Writes down the files about to be written, with those a stop left
    /// there. Without it, one that the person told Git to not look at would
    /// seem to be one that was cut in its way.
    pub(super) fn say_bringing<'a>(
        &self,
        paths: impl Iterator<Item = &'a Vec<u8>>,
    ) -> Result<(), Fault> {
        let mut all = self.being_brought();
        all.extend(paths.cloned());
        let all: Vec<Vec<u8>> = all.into_iter().collect();
        let mut file = std::fs::File::create(self.git_dir().join(BRINGING))?;
        file.write_all(&ended(&all))?;
        // On the disk before the first of them.
        Ok(file.sync_all()?)
    }

    /// The files a download was writing when it stopped.
    pub(super) fn being_brought(&self) -> BTreeSet<Vec<u8>> {
        let list = std::fs::read(self.git_dir().join(BRINGING)).unwrap_or_default();
        // One whose name was cut was not written.
        let whole = list.split_inclusive(|b| *b == 0);
        whole
            .filter_map(|path| path.strip_suffix(&[0]))
            .map(<[u8]>::to_vec)
            .collect()
    }

    /// Each file that was brought has lost its mark.
    pub(super) fn all_brought(&self) {
        let _ = std::fs::remove_file(self.git_dir().join(BRINGING));
    }

    /// Has what was asked for follow a taking in, or its undoing. `here`: the
    /// files it wrote, or left to settle; `to` and `result`: what the copy
    /// starts from now, and the project.
    pub(super) fn parts_after<'a>(
        parts: &mut Parts,
        here: impl Iterator<Item = &'a Vec<u8>>,
        to: &Tree,
        result: &Tree,
    ) {
        let expected = parts.expected();
        for path in here.filter(|path| is_file_of(to, path) && !expected.has(path)) {
            parts.files.insert(spelled(path));
        }
        // Gone, or moved elsewhere. Not one the person deleted: it is still in
        // what the copy starts from.
        parts.files.retain(|text| {
            unspelled(text).is_some_and(|p| to.contains_key(&p) || result.contains_key(&p))
        });
    }

    /// The version that both sides of a light copy started from, when it is
    /// not the one it was opened at: a command of the person can have merged a
    /// later one. Without it, what others changed twice in a file nobody has
    /// here would seem to be changed on both sides.
    pub(super) fn merged_by_hand(&self, base: &str) -> Option<String> {
        if !self.is_light() {
            return None;
        }
        // Not the last one the host has: it can have been fetched and nothing
        // more.
        let there = self
            .line(&["merge-base", "HEAD", &self.known_online()])
            .ok()?;
        (there != base && self.is_behind(base, &there)).then_some(there)
    }

    /// The last version of the host that what is here follows: what the copy
    /// started from, or what was merged since. In a whole copy, always the
    /// first.
    pub(super) fn held(&self) -> Result<String, Fault> {
        let base = self.line(&["rev-parse", "--verify", BASE])?;
        Ok(self.merged_by_hand(&base).unwrap_or(base))
    }

    /// The name of the last version known of the branch of the copy.
    fn known_online(&self) -> String {
        format!("refs/remotes/origin/{}", self.branch())
    }

    /// Of the commits a merge joins, the versions of the host. What it has as
    /// one of them came from there, and is no work of the person.
    pub(super) fn joined_from_host(&self, parents: &str) -> Result<Vec<Tree>, Fault> {
        let parents: Vec<&str> = parents.split(' ').filter(|p| !p.is_empty()).collect();
        if !self.is_light() || parents.len() < 2 {
            return Ok(Vec::new());
        }
        let online = self.known_online();
        let of_host = parents.into_iter();
        let of_host = of_host.filter(|p| self.is_behind(p, &online) || self.is_behind(p, BASE));
        of_host.map(|parent| self.tree(parent)).collect()
    }

    pub(super) fn index_of(&self, index: &Path, tree: &str) -> Result<(), Fault> {
        self.ground.index_of(index, tree)
    }

    /// The tree of an index. In a whole copy, a content that is missing is a
    /// damage, and Git says no.
    pub(super) fn tree_of(&self, index: &Path) -> Result<String, Fault> {
        let mut args = vec!["write-tree"];
        if self.is_light() {
            args.push("--missing-ok");
        }
        let out = self.on_index(index, &args, b"")?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    /// Refuses a content that is not here, in a light copy: reading it would
    /// have Git look for it, and one version of Git can then end without a
    /// word.
    pub(super) fn is_here(&self, id: &str) -> Result<(), Fault> {
        if self.is_light() && !self.ground.has(id) {
            return Err(Fault::Away);
        }
        Ok(())
    }

    /// The files marked in the index of the person, or in `within`, and the
    /// others.
    pub(super) fn marks_of(&self, within: Option<&Path>) -> Result<Marks, Fault> {
        let out = match within {
            Some(index) => self.on_index(index, &LISTING, b"")?,
            None => self.ask(&LISTING)?,
        };
        let (mut marked, mut others) = (Vec::new(), Vec::new());
        for (tag, _, path, entry) in read_marks(&out) {
            if is_skipped(tag) {
                marked.push((path.to_vec(), entry));
            } else {
                others.push(path.to_vec());
            }
        }
        Ok((marked, others))
    }

    /// Looks at the place of each file that is marked. There can be hundreds
    /// of thousands: nothing is asked of the disk under a folder that is not
    /// there.
    pub(super) fn looked_at(&self, within: Option<&Path>) -> Result<Marked, Fault> {
        let mut found = Marked::default();
        if !self.is_light() {
            return Ok(found);
        }
        let (marked, others) = self.marks_of(within)?;
        if marked.is_empty() {
            return Ok(found);
        }
        let names = self.names()?;
        let mut room = Room::new(names);
        // On a disk where `README` and `readme` are one file, what is there is
        // the one that is not marked.
        let mut shown = HashSet::new();
        if needs_room(names) {
            for path in &others {
                room.take(path);
            }
        }
        if names.one_case {
            shown.extend(others.iter().map(|path| folded(path)));
        }
        let mut walk = Walk::new(self.folder(), names);
        for (path, entry) in marked {
            let there = if names.one_case && shown.contains(&folded(&path)) {
                None
            } else {
                walk.at(&path)?.filter(|(_, meta)| !meta.is_dir())
            };
            match there {
                Some((place, meta)) => found.unseen.push(Unseen {
                    path,
                    entry,
                    place,
                    mode: mode_of(&meta),
                }),
                None if room.can_hold(&path) => found.away.push(path),
                None => found.absent.push(path),
            }
        }
        Ok(found)
    }

    /// Adds to what is changed the files that nobody saw, and blocks those
    /// that must not leave: what Git tells is not enough, as it does not look
    /// at what is marked.
    pub(super) fn tell_unseen(
        &self,
        found: &mut BTreeMap<PathBuf, Changed>,
        within: Option<&Path>,
    ) -> Result<(), Fault> {
        let marked = self.looked_at(within)?;
        // As they are online: nobody changed them.
        let same = self.as_in_git(&marked.unseen)?;
        for one in marked.unseen.iter().filter(|u| !same.contains(&u.path)) {
            let path = told(&one.path);
            let is_file = one.mode.is_file() == one.entry.mode.is_file();
            let changed = Changed {
                path: path.clone(),
                change: if is_file {
                    Change::Modified
                } else {
                    Change::TypeChanged
                },
                mode: one.mode,
                binary: false,
                blocked: Some(Why::Unseen),
                before: Some(one.entry.id.clone()),
                after: None,
                before_size: None,
                after_size: None,
            };
            found.insert(path, changed);
        }
        let near = Near::new(&marked, self.names()?);
        let expected = self.expected();
        let mut unsure = Vec::new();
        for changed in found.values_mut().filter(|c| c.blocked.is_none()) {
            let Some(path) = to_git(&changed.path) else {
                continue;
            };
            // Git would let go of all that is under the name it takes.
            if changed.change == Change::Added && near.is_in_the_way(&path) {
                changed.blocked = Some(Why::Name);
            } else if !expected.has(&path) {
                unsure.push((path, changed));
            }
        }
        if unsure.is_empty() {
            return Ok(());
        }
        // Made here, or taken out of the index by hand. One of the same name
        // that is online since changes nothing to it: bringing in what others
        // did shows both.
        let held = self.tree(&self.held()?)?;
        for (path, changed) in unsure {
            if is_file_of(&held, &path) {
                changed.blocked = Some(Why::Unseen);
            }
        }
        Ok(())
    }

    /// Those that are as the project has them: byte for byte, or once the
    /// rules on the ends of lines and the like are followed.
    pub(super) fn as_in_git(&self, unseen: &[Unseen]) -> Result<HashSet<Vec<u8>>, Fault> {
        let mut same = HashSet::new();
        if unseen.is_empty() {
            return Ok(same);
        }
        let disk = self.disk()?;
        let mut ruled = Vec::new();
        for (one, id) in unseen.iter().zip(self.ids_of(unseen)) {
            let kinds = match (one.mode, one.entry.mode) {
                (now, was) if now == was => true,
                (now, was) if now.is_file() && was.is_file() => !disk.programs,
                (now, Mode::Link) => now.is_file() && !disk.links,
                _ => false,
            };
            if kinds && id.as_ref() == Some(&one.entry.id) {
                same.insert(one.path.clone());
            } else if kinds && one.mode.is_file() && id.is_some() {
                ruled.push((one.path.clone(), Some(one.entry.mode)));
            }
        }
        let kept = self.as_kept_each(&ruled);
        let entries = unseen.iter().map(|one| (&one.path, &one.entry));
        let clean = entries.filter(|(path, entry)| kept.get(*path) == Some(*entry));
        same.extend(clean.map(|(path, _)| path.clone()));
        Ok(same)
    }

    /// What Git would call the bytes of each; none for one that cannot be read.
    pub(super) fn ids_of(&self, unseen: &[Unseen]) -> Vec<Option<String>> {
        // A large file that is here in full counts as its pointer.
        let ids = unseen.iter().map(|one| one.entry.id.as_str());
        let pointers = self.pointers(ids).unwrap_or_default();
        let large: Vec<Option<Held>> = unseen
            .iter()
            .map(|one| {
                let meta = std::fs::symlink_metadata(&one.place).ok()?;
                let held = self.large_at(&one.place, &meta, [&one.entry.id], &pointers);
                held.unwrap_or(None)
            })
            .collect();
        let files = unseen.iter().zip(&large);
        let files = files.filter(|(one, large)| one.mode != Mode::Link && large.is_none());
        let files: Vec<PathBuf> = files.map(|(one, _)| one.place.clone()).collect();
        // A program can have written many: all at once, or one after the other
        // when one cannot be read.
        let mut ids = match self.hash(&files, false) {
            Ok(ids) => ids.into_iter().map(Some).collect(),
            Err(_) => files
                .iter()
                .map(|file| self.hash(std::slice::from_ref(file), false).ok()?.pop())
                .collect::<Vec<_>>(),
        }
        .into_iter();
        unseen
            .iter()
            .zip(large)
            .map(|(one, large)| match (large, one.mode) {
                (Some(Held::Whole(id)), _) => Some(id),
                (Some(Held::Own), _) => None,
                (None, Mode::Link) => self.hash_link(&one.place, false).ok(),
                _ => ids.next().flatten(),
            })
            .collect()
    }

    /// The files marked in the index of the person. None in a whole copy.
    pub(super) fn skipped(&self) -> Result<HashSet<Vec<u8>>, Fault> {
        if !self.is_light() {
            return Ok(HashSet::new());
        }
        let (marked, _) = self.marks_of(None)?;
        Ok(marked.into_iter().map(|(path, _)| path).collect())
    }

    /// The contents these files name, before and after, that are not here.
    pub(super) fn missing(&self, files: &[Changed]) -> Result<HashSet<String>, Fault> {
        let files = files.iter().filter(|f| f.mode != Mode::Submodule);
        let ids = files.flat_map(|f| f.before.iter().chain(&f.after));
        self.lacks(ids.map(String::as_str))
    }

    pub(super) fn expected(&self) -> Expected {
        let parts = self.meta.parts.as_ref();
        parts.map(Parts::expected).unwrap_or_default()
    }

    /// The versions of the branch of the copy that are known here.
    pub(super) fn on_the_host(&self) -> Result<OnHost, Fault> {
        self.known_from(&self.held()?)
    }

    /// The same, `held` being the commit of the first one.
    fn known_from(&self, held: &str) -> Result<OnHost, Fault> {
        let name = format!("{}^{{commit}}", self.known_online());
        let there = self.line(&["rev-parse", "-q", "--verify", &name]);
        let tree = self.tree(held)?;
        let online = match there {
            Ok(commit) if commit != held => self.tree(&commit)?,
            // Someone can have deleted that name.
            _ => tree.clone(),
        };
        Ok(OnHost { held: tree, online })
    }

    /// What a review of a light copy checks the files with. None for a whole
    /// one, that publishes as it is.
    pub(super) fn theirs(&self) -> Result<Option<Theirs>, Fault> {
        if !self.is_light() {
            return Ok(None);
        }
        let held = self.held()?;
        Ok(Some(Theirs {
            host: self.known_from(&held)?,
            held,
            marked: self.skipped()?,
            expected: self.expected(),
        }))
    }

    /// Looks, in the trees themselves, that a publication changes nothing but
    /// what was chosen. It costs little, and nothing leaves without it.
    pub(super) fn only_chosen(
        &self,
        parent: &str,
        tree: &str,
        changes: &[Changed],
    ) -> Result<(), Fault> {
        let chosen: HashMap<Vec<u8>, bool> = changes
            .iter()
            .filter_map(|c| Some((to_git(&c.path)?, c.change == Change::Deleted)))
            .collect();
        let moves = self.moves(parent, tree)?;
        let as_chosen = |(path, (_, is)): (&Vec<u8>, &(Option<Entry>, Option<Entry>))| {
            chosen.get(path) == Some(&is.is_none())
        };
        let mut gone = chosen.iter().filter(|(_, deleted)| **deleted);
        if moves.iter().all(as_chosen) && gone.all(|(path, _)| moves.contains_key(path)) {
            Ok(())
        } else {
            Err(Fault::Changed)
        }
    }

    /// Has what was asked for follow what was just published, from `parent` to
    /// `commit`: a file made here is one that is here, one deleted is not
    /// expected any more.
    pub(super) fn parts_follow(&mut self, parent: &str, commit: &str) -> Result<(), Fault> {
        if !self.is_light() {
            return Ok(());
        }
        let moves = self.moves(parent, commit)?;
        // A merge made by hand can bring files that are still away.
        let marked = self.skipped()?;
        let expected = self.expected();
        let Some(parts) = &mut self.meta.parts else {
            return Ok(());
        };
        for (path, (_, is)) in &moves {
            match is {
                None => {
                    parts.files.remove(&spelled(path));
                }
                Some(entry)
                    if entry.mode != Mode::Submodule
                        && !expected.has(path)
                        && !marked.contains(path) =>
                {
                    parts.files.insert(spelled(path));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// Two trees with only the files of `list` whose contents are here, before
    /// and after: what counts the lines reads them all.
    pub(super) fn trees_here(
        &self,
        list: &[Changed],
        lacks: &HashSet<String>,
    ) -> Result<(String, String), Fault> {
        let is_lost = |id: &Option<String>| id.as_ref().is_some_and(|id| lacks.contains(id));
        let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
        for one in list {
            let Some(path) = to_git(&one.path) else {
                continue;
            };
            if one.mode == Mode::Submodule || is_lost(&one.before) || is_lost(&one.after) {
                continue;
            }
            let entry = |id: &Option<String>| {
                let id = id.clone()?;
                Some(Some(Entry { mode: one.mode, id }))
            };
            before.extend(entry(&one.before).map(|e| (path.clone(), e)));
            after.extend(entry(&one.after).map(|e| (path, e)));
        }
        Ok((
            self.tree_with(None, &before)?,
            self.tree_with(None, &after)?,
        ))
    }
}

pub(super) fn is_file_of(tree: &Tree, path: &[u8]) -> bool {
    tree.get(path).is_some_and(|e| e.mode != Mode::Submodule)
}

impl Theirs {
    /// Blocks, among files that a publication would change on the host, those
    /// that never were on this computer. `lacks`: the contents that are not
    /// here; `joined`: the versions of the host that were merged there.
    pub(super) fn block(&self, files: &mut [Changed], lacks: &HashSet<String>, joined: &[Tree]) {
        for file in files {
            let Some(path) = to_git(&file.path) else {
                // A name this system cannot give never came.
                file.blocked = Some(Why::Unseen);
                continue;
            };
            if !is_file_of(&self.host.held, &path) {
                // Made here.
                continue;
            }
            let now = file.after.as_ref().map(|id| (file.mode, id));
            let is_as_in = |tree: &Tree| tree.get(&path).map(|e| (e.mode, &e.id)) == now;
            if is_as_in(&self.host.online) || joined.iter().any(is_as_in) {
                // It came from the host as it is: a merge made by hand.
                continue;
            }
            let before = file.before.as_ref();
            if self.marked.contains(&path)
                || !self.expected.has(&path)
                || before.is_some_and(|id| lacks.contains(id))
            {
                file.blocked = Some(Why::Unseen);
            }
        }
    }
}

/// The names that are marked, to find those that another one would take the
/// place of.
struct Near {
    one_case: bool,
    /// In their order.
    names: Vec<Vec<u8>>,
}

impl Near {
    fn new(marked: &Marked, names: Names) -> Near {
        let one_case = names.one_case;
        let unseen = marked.unseen.iter().map(|one| &one.path);
        let all = marked.away.iter().chain(&marked.absent).chain(unseen);
        let mut names: Vec<Vec<u8>> = all.map(|path| Near::spell(path, one_case)).collect();
        names.sort_unstable();
        Near { one_case, names }
    }

    fn spell(path: &[u8], one_case: bool) -> Vec<u8> {
        if one_case {
            folded(path).into_bytes()
        } else {
            path.to_vec()
        }
    }

    /// Whether a file of this name would be above some of them, or under one;
    /// or be one of them, but for the case.
    fn is_in_the_way(&self, path: &[u8]) -> bool {
        let path = Near::spell(path, self.one_case);
        let has = |name: &[u8]| {
            let found = self.names.binary_search_by(|n| n.as_slice().cmp(name));
            found.is_ok()
        };
        let mut under = path.clone();
        under.push(b'/');
        let next = self.names.partition_point(|n| *n < under);
        self.names.get(next).is_some_and(|n| n.starts_with(&under))
            || above(&path).any(has)
            || self.one_case && has(&path)
    }
}

/// What a folder of the disk holds.
enum Inside {
    /// It is not there, or it is no folder: nothing of the project is under
    /// it.
    Nothing,
    /// Where it is, and the names in it, each as the disk compares it.
    Names(PathBuf, HashMap<String, Vec<OsString>>),
    /// Where it is: it cannot be listed.
    Unread(PathBuf),
}

/// Looks at many paths of the opened folder, no link being followed on the
/// way. Each folder is read once.
struct Walk {
    root: PathBuf,
    one_case: bool,
    folders: HashMap<Vec<u8>, Inside>,
}

impl Walk {
    fn new(root: PathBuf, names: Names) -> Walk {
        Walk {
            root,
            one_case: names.one_case,
            folders: HashMap::new(),
        }
    }

    /// A name as the disk tells it from the others.
    fn key(&self, name: &str) -> String {
        let name = crate::as_git_writes(name);
        if self.one_case {
            name.to_lowercase()
        } else {
            name.into_owned()
        }
    }

    /// What is at a path, and where: under that very name if there is one,
    /// else under one that the disk takes for the same.
    fn at(&mut self, path: &[u8]) -> Result<Option<(PathBuf, Metadata)>, Fault> {
        let (folder, name) = split(path);
        if !self.folders.contains_key(folder) {
            let mut known: &[u8] = b"";
            for folder in std::iter::once(&b""[..]).chain(above(path)) {
                if !self.folders.contains_key(folder) {
                    let inside = if folder.is_empty() {
                        self.read(self.root.clone())?
                    } else {
                        match self.find(known, split(folder).1)? {
                            Some((place, meta)) if meta.is_dir() => self.read(place)?,
                            _ => Inside::Nothing,
                        }
                    };
                    self.folders.insert(folder.to_vec(), inside);
                }
                known = folder;
            }
        }
        self.find(folder, name)
    }

    fn read(&self, folder: PathBuf) -> Result<Inside, Fault> {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if is_absent(&e) => return Ok(Inside::Nothing),
            Err(_) => return Ok(Inside::Unread(folder)),
        };
        let mut names: HashMap<String, Vec<OsString>> = HashMap::new();
        for entry in entries {
            // Not known to the end: a file could seem to not be there.
            let Ok(entry) = entry else {
                return Ok(Inside::Unread(folder));
            };
            let name = entry.file_name();
            let key = self.key(&name.to_string_lossy());
            names.entry(key).or_default().push(name);
        }
        Ok(Inside::Names(folder, names))
    }

    /// What has this name in a folder already read.
    fn find(&self, folder: &[u8], name: &[u8]) -> Result<Option<(PathBuf, Metadata)>, Fault> {
        let text = String::from_utf8_lossy(name);
        // Windows would answer for something else, or refuse the question.
        // And a name this system cannot give is not there.
        let own = from_git(name).filter(|_| !cfg!(windows) || !odd_on_windows(&text));
        let Some(own) = own else {
            return Ok(None);
        };
        let place = match self.folders.get(folder) {
            None | Some(Inside::Nothing) => return Ok(None),
            Some(Inside::Unread(folder)) => folder.join(own),
            Some(Inside::Names(folder, names)) => {
                let Some(alike) = names.get(&self.key(&text)) else {
                    return Ok(None);
                };
                let first = alike.first().filter(|_| self.one_case);
                match first {
                    Some(first) if !alike.iter().any(|n| *n == *own) => folder.join(first),
                    _ => folder.join(own),
                }
            }
        };
        match std::fs::symlink_metadata(&place) {
            Ok(meta) => Ok(Some((place, meta))),
            Err(e) if is_absent(&e) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

/// The folder a path is in, empty for the root, and its last name.
fn split(path: &[u8]) -> (&[u8], &[u8]) {
    match path.iter().rposition(|b| *b == b'/') {
        Some(end) => (&path[..end], &path[end + 1..]),
        None => (b"", path),
    }
}

#[cfg(test)]
mod tests {
    use super::super::copy::tests::host_with;
    use super::*;

    fn go(_: Progress) -> bool {
        true
    }

    struct Place(PathBuf);

    impl Place {
        /// A host with these files.
        fn new(name: &str, names: &[&str]) -> Place {
            let dir = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            host_with(&dir.join("app.git"), names);
            let place = Place(dir);
            let mut c = crate::git(&place.0.join("app.git"));
            super::super::access::clean(&mut c);
            c.args(["config", "uploadpack.allowFilter", "true"]);
            assert!(c.output().unwrap().status.success());
            place
        }

        fn address(&self) -> Address {
            Address::for_tests(&self.0.join("app.git"))
        }

        fn open(&self, folders: &[&str], names: Option<Names>) -> Copy {
            let folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
            let parts = Parts::of(&folders).unwrap();
            let (root, address) = (self.0.join("place"), self.address());
            let own = Access::Own;
            Copy::open_parts(&root, &address, "main", &own, names, Some(parts), &mut go).unwrap()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn what_was_asked_for_is_known_by_its_path() {
        let of = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
        let parts = Parts {
            folders: of(&["src/app", "50%25"]),
            files: of(&["docs/one.md"]),
        };
        assert!(parts.is_sound());
        let expected = parts.expected();
        for here in [
            "root.txt",
            "src/app/a.rs",
            "src/app/deep/b.rs",
            "50%/c",
            "docs/one.md",
        ] {
            assert!(expected.has(here.as_bytes()), "{here}");
        }
        for away in ["src/a.rs", "src/apple/a.rs", "docs/two.md", "app/a.rs"] {
            assert!(!expected.has(away.as_bytes()), "{away}");
        }
        for bad in ["", "/a", "a/", "a//b", "..", "a/../b", "./a", "%2"] {
            let parts = Parts {
                folders: of(&[bad]),
                ..Parts::default()
            };
            assert!(!parts.is_sound(), "{bad}");
        }
    }

    #[test]
    fn the_remote_that_never_answers_is_not_told() {
        let told = format!("{NOT_HERE}\nupstream\n\n");
        let names: Vec<&str> = crate::named_remotes(&told).collect();
        assert_eq!(names, ["upstream"]);
        assert_eq!(crate::named_remotes(NOT_HERE).next(), None);
        let url = &settings()[1];
        assert_eq!(url.1, format!("{NOT_HERE}::"));
    }

    #[test]
    fn contents_come_when_they_are_asked_for_and_not_before() {
        let place = Place::new("pieces", &["app/a", "docs/a", "docs/b", "root"]);
        let copy = place.open(&["app"], None);
        let id = |path: &str| copy.line(&["rev-parse", &format!("HEAD:{path}")]).unwrap();
        let (one, two) = (id("docs/a"), id("docs/b"));
        let here = id("app/a");
        let both = HashSet::from([one.clone(), two.clone()]);
        let missing = || {
            let all = copy.tree("HEAD").unwrap();
            let ids = all.values().map(|entry| entry.id.as_str());
            copy.ground.missing(ids).unwrap()
        };
        assert_eq!(missing(), both);
        // Whether they are few, asked one by one, or many.
        let many: Vec<String> = (0..FEW).map(|n| format!("{n:040x}")).collect();
        for more in [&many[..0], &many[..]] {
            let ids = [&one, &two, &here].into_iter().chain(more);
            let lacks = copy.lacks(ids.map(String::as_str)).unwrap();
            let wanted: HashSet<String> = both.iter().chain(more).cloned().collect();
            assert_eq!(lacks, wanted);
        }
        assert!(copy.has_whole("HEAD"));
        assert!(!copy.has_whole(&"1".repeat(40)));
        assert_eq!(copy.is_here(&here), Ok(()));
        assert_eq!(copy.is_here(&one), Err(Fault::Away));

        let bring = |ids: &[&str]| {
            let ids = ids.iter().copied().collect();
            let (address, own) = (place.address(), Access::Own);
            copy.ground.fetch_blobs(&address, &ids, &own, &mut go)
        };
        // One the host does not have: the others can be asked for again.
        let unknown = "1".repeat(40);
        assert_eq!(bring(&[&one, &unknown]), Err(Fault::NotThere));
        assert_eq!(bring(&[&one]), Ok(()));
        assert_eq!(copy.content(&one).unwrap(), b"docs/a\n");
        assert_eq!(missing(), HashSet::from([two]));
        assert_eq!(bring(&[]), Ok(()));
        // Nothing of it stays, nor in the settings.
        let git = copy.git_dir();
        let left = std::fs::read_dir(&git).unwrap().flatten();
        let left: Vec<_> = left.map(|e| e.file_name()).collect();
        assert!(!left.iter().any(|n| n.to_string_lossy().starts_with(WANTED)));
        assert_eq!(copy.ground.unset(), []);
        let config = std::fs::read_to_string(git.join("config")).unwrap();
        assert_eq!(config.matches("promisor").count(), 1);
    }

    #[test]
    fn an_index_is_the_one_of_a_version_and_of_nothing_before() {
        let place = Place::new("index", &["app/a", "docs/a", "docs/b", "root"]);
        let copy = place.open(&["app"], None);
        let index = copy.review_index();
        let tree = copy.line(&["rev-parse", "HEAD^{tree}"]).unwrap();
        let docs = copy.line(&["rev-parse", "HEAD:docs"]).unwrap();
        copy.index_of(&index.0, "HEAD").unwrap();
        assert_eq!(copy.tree_of(&index.0), Ok(tree));
        // No name of the one before stays.
        copy.index_of(&index.0, &docs).unwrap();
        assert_eq!(copy.tree_of(&index.0), Ok(docs));
    }

    #[test]
    fn names_the_disk_cannot_hold_are_not_away() {
        let names = ["app/Foo", "app/foo", "docs/Bar", "docs/bar", "aux.txt", "x"];
        let place = Place::new("not-held", &names);
        let windows = Names {
            one_case: true,
            windows: true,
        };
        let copy = place.open(&["app"], Some(windows));
        assert_eq!(copy.changed().unwrap(), []);
        assert_eq!(copy.away().unwrap(), paths(&["docs/Bar", "docs/bar"]));
        let absent = copy.special().unwrap().absent;
        assert_eq!(absent, paths(&["app/foo", "aux.txt"]));
        assert_eq!(copy.unseen().unwrap(), paths(&[]));

        // On such a disk, one written with another case is at that place.
        std::fs::create_dir(copy.folder().join("Docs")).unwrap();
        std::fs::write(copy.folder().join("Docs/BAR"), "mine\n").unwrap();
        assert!(!copy.unseen().unwrap().is_empty());
        let changed = copy.changed().unwrap();
        assert!(changed.iter().all(|c| c.blocked.is_some()), "{changed:?}");
        std::fs::remove_dir_all(copy.folder().join("Docs")).unwrap();
        std::fs::write(copy.folder().join("DOCS"), "mine\n").unwrap();
        let changed = copy.changed().unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].blocked, Some(Why::Name));
        // The one that is here in place of another can change.
        std::fs::remove_file(copy.folder().join("DOCS")).unwrap();
        std::fs::write(copy.folder().join("app/Foo"), "mine\n").unwrap();
        let changed = copy.changed().unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].blocked, None);
    }

    #[test]
    fn what_the_disk_cannot_hold_does_not_come() {
        let names = ["app/a", "docs/Bar", "docs/aux.c", "docs/bar", "docs/x"];
        let place = Place::new("not-held-later", &names);
        let windows = Names {
            one_case: true,
            windows: true,
        };
        let mut copy = place.open(&["app"], Some(windows));
        let docs = [super::super::Wanted::Folder("docs".into())];
        let brought = copy.bring(&docs, &Access::Own, &mut go).unwrap();
        assert_eq!(brought.files, paths(&["docs/Bar", "docs/x"]));
        assert_eq!(brought.not_held, paths(&["docs/aux.c", "docs/bar"]));
        assert_eq!(copy.changed().unwrap(), []);
        assert_eq!(copy.away().unwrap(), paths(&[]));
        let absent = copy.special().unwrap().absent;
        assert_eq!(absent, paths(&["docs/aux.c", "docs/bar"]));
        // They are no reason to stay a light copy, and keep their marks.
        copy.bring_all(&Access::Own, &mut go).unwrap();
        assert!(!copy.is_light());
        assert_eq!(copy.changed().unwrap(), []);
        assert_eq!(copy.special().unwrap().absent, absent);
    }

    #[test]
    fn a_name_windows_cannot_write_can_come_in_an_away_folder() {
        let place = Place::new("odd-later", &["app/a", "docs/a", "root"]);
        let windows = Names {
            one_case: true,
            windows: true,
        };
        let mut copy = place.open(&["app"], Some(windows));
        assert!(!copy.ground.odd_names);
        // Others add them, none of which is to be here.
        let names = ["app/a", "app/b", "docs/a", "docs/aux.txt", "docs/b:c"];
        let again = place.0.join("again.git");
        host_with(&again, &names);
        let host = |args: &[&str]| {
            let mut c = crate::git(&place.0.join("app.git"));
            super::super::access::clean(&mut c);
            c.args(["-c", "user.name=Nora Petit"])
                .args(["-c", "user.email=nora@example.com"])
                .args(args);
            let out = c.output().unwrap();
            assert!(out.status.success(), "{args:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        host(&["fetch", "-q", &again.to_string_lossy(), "main"]);
        let tree = "FETCH_HEAD^{tree}";
        let commit = host(&["commit-tree", "-m", "More", "-p", "main", tree]);
        host(&["update-ref", "refs/heads/main", &commit]);

        let look = copy.look(None, &Access::Own, &mut go).unwrap();
        let super::super::Look::New(incoming) = look else {
            panic!("{look:?}");
        };
        let sides = super::super::Sides {
            mine: "your version".into(),
            before: "before".into(),
            online: "online".into(),
        };
        let taken = copy.take(incoming, &sides, &mut go).unwrap();
        assert_eq!(taken.files, paths(&["app/b", "root"]));
        // Git has to be told that it can hold them, now and once it is opened
        // again: on Windows, it takes them in no index otherwise.
        assert!(copy.ground.odd_names);
        assert_eq!(copy.changed().unwrap(), []);
        let mut hidden = copy.away().unwrap();
        hidden.extend(copy.special().unwrap().absent);
        assert_eq!(hidden, paths(&["docs/a", "docs/aux.txt", "docs/b:c"]));
        let dir = copy.dir().to_path_buf();
        drop(copy);
        assert!(Copy::resume(&dir).unwrap().ground.odd_names);
    }

    #[test]
    fn a_version_that_is_not_here_stops_no_text() {
        // Git finds out by itself which files are texts: it reads the version
        // it has of each.
        let names = ["app/a", "docs/a", "docs/b", "docs/c"];
        let place = Place::new("texts", &names);
        let copy = place.open(&["app"], None);
        std::fs::write(copy.folder().join(".gitattributes"), "* text=auto\n").unwrap();
        std::fs::create_dir(copy.folder().join("docs")).unwrap();
        let files = [("docs/a", "docs/a\r\n"), ("docs/b", "mine\n")];
        for (path, text) in files {
            std::fs::write(copy.folder().join(path), text).unwrap();
        }
        let asked = files.map(|(path, _)| (path.as_bytes().to_vec(), Some(Mode::File)));
        // All at once: one by one, each takes the time of a whole index.
        let kept = copy.as_kept(&asked).unwrap();
        let tree = copy.tree("HEAD").unwrap();
        let (a, b) = (b"docs/a".to_vec(), b"docs/b".to_vec());
        assert_eq!(kept.get(&a), tree.get(&a));
        assert!(kept.contains_key(&b) && kept.get(&b) != tree.get(&b));
        assert_eq!(copy.unseen().unwrap(), paths(&["docs/a", "docs/b"]));
        let told = copy.changed().unwrap();
        let told: Vec<&Path> = told.iter().map(|c| c.path.as_path()).collect();
        assert_eq!(told, [Path::new(".gitattributes"), Path::new("docs/b")]);
    }

    #[test]
    fn a_folder_asked_for_says_it_for_what_is_in_it() {
        let of = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
        let mut parts = Parts {
            folders: of(&["docs/en", "docs-old", "app"]),
            files: of(&["docs/one", "docs-old2", "lib/a"]),
        };
        parts.add_folder(b"docs");
        assert_eq!(parts.folders, of(&["app", "docs", "docs-old"]));
        assert_eq!(parts.files, of(&["docs-old2", "lib/a"]));
        let before = parts.clone();
        parts.add_folder(b"docs/fr");
        parts.add_folder(b"docs");
        assert_eq!(parts, before);
    }

    #[test]
    fn nothing_leaves_but_what_was_chosen() {
        let place = Place::new("chosen", &["app/a", "app/b", "docs/a", "root"]);
        let copy = place.open(&["app"], None);
        std::fs::remove_file(copy.folder().join("app/a")).unwrap();
        std::fs::write(copy.folder().join("root"), "mine\n").unwrap();
        let changes = copy.changed().unwrap();
        assert_eq!(changes.len(), 2);
        let index = copy.review_index();
        let tree = copy.snapshot(&index.0, "HEAD", &changes).unwrap();
        assert_eq!(copy.only_chosen("HEAD", &tree, &changes), Ok(()));
        // One more, one less, or another one.
        for some in [&changes[..1], &changes[1..], &[]] {
            let answer = copy.only_chosen("HEAD", &tree, some);
            assert_eq!(answer, Err(Fault::Changed));
        }
        let same = copy.only_chosen("HEAD", "HEAD^{tree}", &changes);
        assert_eq!(same, Err(Fault::Changed));
        let docs = copy.line(&["rev-parse", "HEAD:docs"]).unwrap();
        let answer = copy.only_chosen("HEAD", &docs, &changes);
        assert_eq!(answer, Err(Fault::Changed));
    }
}
