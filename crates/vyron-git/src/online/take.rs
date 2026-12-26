//! Bringing in what others changed online.
//!
//! VYRON does it itself, file by file, from three trees: what both sides
//! started from, the project of the person now, and the one online. The copy
//! has no history, so a merge of Git would see every file as added twice.
//! After it, the copy starts from the version online, and the work of the
//! person is unpublished changes on top.
//!
//! Nothing of the person can be lost, whatever moment it stops at:
//!
//! 1. the folder is copied aside first, to the byte, under
//!    `refs/vyron/aside/<n>`. If that fails, nothing else happens;
//! 2. everything is worked out before one file is touched;
//! 3. the index is held, for no commit to begin meanwhile. What is to be done
//!    is written down, then each file is compared by its
//!    bytes just before it is replaced, whole, by a rename. One that is not
//!    as expected stays as it is. After a stop, each file says by itself
//!    where it is, and [`Copy::finish_taking`] ends the same.
//!
//! Git never writes in the opened folder here: it deletes what is in its way
//! without a word.
//!
//! For the work put aside `n`: `n` is the folder, to the byte; `n^` is the
//! project, as Git keeps it; `n^^` is the commit the copy was at, with those
//! made by hand; `n^2`, if there is one, has what only the index held, in a
//! folder for each stage: `0/` for what was staged and then changed, `1/` to
//! `3/` for the conflicts; and in `a/` and `s/` the files that Git was told to
//! not look at, as it would keep them. A path in `n` and not in `n^` is a file of the
//! person that Git does not follow.
//!
//! A large file that is here in full counts as the text the project has for
//! it: see [`large`]. One that the person changed is not copied aside, it can
//! have gigabytes: if it would have to change, nothing is done.

use super::access::{Until, armed, is_commit, long_until};
use super::copy::{
    BASE, Changed, Copy, Entry, LISTING, Loose, Mode, Names, Room, Settling, Taking, delete_folder,
    from_git, has_drive, is_binary, is_skipped, mode_of, not_written, odd_on_windows, read_index,
    read_marks, read_tree, rename, spelled, to_git,
};
use super::lfs::Held;
use super::parts::NO_FILTER;
use super::publish::in_the_way;
use super::{Access, Fault, OnProgress, Progress, Step, Why};
use crate::worktree::for_git;
use crate::{Change, run_in_own as run, run_in_own_with_input as run_with_input};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{File, Metadata};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

mod back;
mod bring;
mod clash;
mod large;

pub use back::{Back, Kept, Undo};
pub use bring::{Brought, Wanted};
use clash::IndexLock;
pub use clash::Side;
pub(super) use large::{Contents, Versions};

/// The last version seen online.
const ONLINE: &str = "refs/vyron/online";
/// The same, in the repository the history is asked in.
const ASKED: &str = "refs/vyron/asked";
/// The work put aside, under its numbers.
const ASIDE: &str = "refs/vyron/aside";
/// The trees the journal names: a cleaning by hand would take away what no
/// name leads to.
const LEFT: &str = "refs/vyron/left";
/// Where the files to write wait, in the folder of Git.
const ARRIVING: &str = "arriving";
/// The index that takes the place of that of the person.
const ARRIVING_INDEX: &str = "arriving-index";
/// The most commits told.
const MOST_COMMITS: usize = 50;
/// The marks that tell Git to not look at a file: the folder that has them in
/// the work put aside, and how they are given.
const MARKS: [(u8, &str); 2] = [(b'a', "--assume-unchanged"), (b's', "--skip-worktree")];
/// How far back a branch is looked at, one after the other.
const DEPTHS: [u32; 3] = [200, 2_000, 20_000];
/// How long the host is asked how its branch moved.
const PATIENCE: Duration = Duration::from_secs(30);
/// The largest text whose lines are put together.
const MOST_JOINED: u64 = 20 << 20;
/// How many copies of the work are kept aside, those that are nowhere else
/// apart.
const MOST_ASIDE: usize = 10;
/// How many times it is worked out again when files change meanwhile.
const TRIES: usize = 3;

/// The names written beside the marks of a conflict: letters of ASCII only,
/// as the file can be in any encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sides {
    /// The version of the person.
    pub mine: String,
    /// What both started from.
    pub before: String,
    /// The version online.
    pub online: String,
}

/// How the branch online follows what the copy started from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// It only moved forward.
    Follows,
    /// Some of what was there was removed or redone.
    Rewritten,
    /// It could not be asked.
    Unknown,
    /// Another branch than that of the copy, where nothing the copy started
    /// from was found.
    Apart,
}

/// A commit that came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrived {
    /// Who made it.
    pub author: String,
    /// When, in seconds since 1970.
    pub time: i64,
    /// The first line of its message.
    pub subject: String,
}

/// What is online and not here. Nothing was changed yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    /// Of which copy.
    dir: PathBuf,
    /// The commit of the host.
    tip: String,
    /// The one the copy had started from when it was looked for.
    base: String,
    /// The one both sides started from.
    before: String,
    /// The branch it comes from: that of the copy, or the first one of the
    /// project when that of the copy is gone.
    pub branch: String,
    /// How it follows what the copy started from.
    pub how: How,
    /// Known only when the branch follows: the newest first, 50 at most.
    pub commits: Vec<Arrived>,
    /// How many others there are.
    pub more: usize,
    /// What differs there from what both sides started from.
    pub files: Vec<(PathBuf, Change)>,
}

impl Incoming {
    /// For the tests: the same, for a copy of the folder it was looked for in.
    #[doc(hidden)]
    #[must_use]
    pub fn copied_to(&self, dir: &Path) -> Incoming {
        Incoming {
            dir: dir.to_path_buf(),
            ..self.clone()
        }
    }
}

/// What [`Copy::look`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// The copy has the latest version.
    Nothing,
    /// There is something new.
    New(Incoming),
    /// The branch is not on the host any more.
    Gone,
}

/// What was brought in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// The branch the copy is on.
    pub branch: String,
    /// The branch the copy left, its own being gone online.
    pub left: Option<String>,
    /// Some of what was published on it is now among the changes.
    pub left_work: bool,
    /// The commits that came, as in [`Incoming`].
    pub commits: Vec<Arrived>,
    /// How many others there are.
    pub more: usize,
    /// The files written or deleted here.
    pub files: Vec<PathBuf>,
    /// Those where both sides were put together without a conflict.
    pub joined: Vec<PathBuf>,
    /// Those the person has to choose for.
    pub clashes: Vec<Clash>,
    /// The titles of the commits made by hand, that are changes again: the
    /// oldest first.
    pub by_hand: Vec<String>,
    /// The other projects whose version was changed by hand: it stays here.
    pub submodules: Vec<PathBuf>,
    /// The files that were here, and that others moved where nothing was
    /// downloaded, in a light copy: their new places. They are only online
    /// now.
    pub now_away: Vec<PathBuf>,
    /// The files that were here in full, and of which only the small text is:
    /// others gave them a new version, or keep them apart from now on, and
    /// that content is still to be downloaded.
    pub to_download: Vec<PathBuf>,
}

/// A file both sides changed, to choose for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clash {
    /// The file, relative to the opened folder.
    pub path: PathBuf,
    /// Why, and what is on the disk.
    pub kind: ClashKind,
}

/// Why a file cannot be put together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClashKind {
    /// The same lines changed: the file has both, with marks.
    Lines,
    /// Its lines cannot be put together: that of the person is there.
    Whole,
    /// Changed here, deleted online: that of the person is there.
    DeletedOnline,
    /// Deleted here, changed online: the one online is there.
    DeletedHere,
    /// Taken out of the project here and still there, changed online.
    TakenOut,
    /// Git ignores it here, and there is one online now.
    Ignored,
}

/// Bringing in, or putting back, was cut short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halfway {
    /// [`Copy::finish_taking`] ends it.
    Unfinished,
    /// A command changed the branch since: only [`Copy::put_back`] is sure.
    Moved,
}

/// What two trees have under the paths where they differ.
pub(super) type Moves = BTreeMap<Vec<u8>, (Option<Entry>, Option<Entry>)>;
/// What to put under some paths of a tree; none to take it away.
type Edits = BTreeMap<Vec<u8>, Option<Entry>>;
pub(super) type Tree = BTreeMap<Vec<u8>, Entry>;
/// The conflicts, with the stages of Git: before, mine, online.
type Conflicts = BTreeMap<Vec<u8>, (ClashKind, [Option<Entry>; 3])>;

/// What a branch of the host has of the commits looked for.
enum Found {
    At {
        commit: String,
        commits: Vec<Arrived>,
        more: usize,
    },
    Nowhere,
    Unknown,
}

/// The work put aside.
struct Aside {
    number: u32,
    /// The commit the copy was at.
    head: String,
    /// The tree of the project.
    mine: String,
    /// What is in it.
    tree: Tree,
    /// The tree of the folder, to the byte.
    kept: String,
    /// The files of the person Git does not follow, where others arrive.
    strays: Tree,
    /// The folders Git was not asked about.
    left_out: Vec<Vec<u8>>,
    /// The paths of the project that are not on the disk.
    absent: HashSet<Vec<u8>>,
    /// Those Git was told to not look at and that were changed: `mine` does
    /// not say it, and here is what Git would keep of them.
    hidden: Tree,
    /// The large files the person changed: they are not in it.
    own: HashSet<Vec<u8>>,
    /// What was changed when it was made.
    changes: Vec<Changed>,
    /// A change is staged, and the file is as if it was not: it is in the
    /// index alone, that is about to be made again.
    staged_alone: bool,
}

/// The index made.
struct Indexed {
    /// The project as it is left.
    result: String,
    /// What is to settle.
    clashes: Vec<Clash>,
    /// All that only the index had is in it.
    whole: bool,
    /// The files Git ignored until now, that the person never saw as changes.
    uncovered: Vec<Vec<u8>>,
}

/// How writing the files ended.
struct Ended {
    /// Those written or deleted.
    files: Vec<PathBuf>,
    /// Those another program wrote since: they stay as they are.
    left: Vec<Vec<u8>>,
    clashes: Vec<Clash>,
    /// [`Taken::to_download`].
    to_download: Vec<PathBuf>,
}

/// A conflict.
struct Torn {
    path: Vec<u8>,
    kind: ClashKind,
    /// Before, mine, online: the stages of Git.
    stages: [Option<Entry>; 3],
}

/// Both sides put together.
struct Weighed {
    /// Where the project is not that of the person any more.
    edits: Edits,
    joined: Vec<Vec<u8>>,
    torn: Vec<Torn>,
    submodules: Vec<Vec<u8>>,
}

/// The three trees to put together, and what is on the disk besides.
struct Three<'a> {
    before: &'a str,
    /// The tree `mine`, and what is in it.
    mine: &'a str,
    tree: &'a Tree,
    online: &'a str,
    strays: &'a Tree,
}

/// All that is known before the first file is touched.
struct Worked {
    weighed: Weighed,
    result: String,
    written: String,
    /// [`Taken::now_away`].
    now_away: Vec<PathBuf>,
}

/// A file to write or to delete.
struct Move {
    path: Vec<u8>,
    before: Option<Entry>,
    after: Option<Entry>,
}

/// What the disk holds besides the bytes.
#[derive(Clone, Copy)]
pub(super) struct Disk {
    pub(super) programs: bool,
    pub(super) links: bool,
}

/// When a file was last written, as much as the system tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stamp {
    size: u64,
    modified: Option<SystemTime>,
    more: (i64, i64, u64),
}

/// What is at a path of the opened folder.
enum Seen {
    Nothing,
    There(Entry, Stamp),
    /// A large file that the person changed: its bytes stay out of Git, and
    /// it is as nothing that VYRON knows.
    Own(Stamp),
    /// A folder, or what is neither a file nor a link; or a file whose name
    /// is another one but for the case.
    Taken,
}

/// Where the branch is, while files are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Before,
    After,
    Moved,
}

/// The names in the folders of the disk, when it can give one for another.
pub(super) struct Listed {
    needed: bool,
    folders: HashMap<PathBuf, HashSet<String>>,
}

impl Copy {
    /// Asks the host what is new; touches neither the files nor the branch.
    /// With `from`, looks at another branch than that of the copy: for when
    /// its own is gone. In a light copy, the contents to bring in come too:
    /// those of the files that are here, or that were asked for.
    pub fn look(
        &mut self,
        from: Option<&str>,
        access: &Access,
        on: OnProgress,
    ) -> Result<Look, Fault> {
        self.idle()?;
        let head = self.head()?;
        self.bring_rules(access, on)?;
        let branch = from.unwrap_or(&self.meta.branch).to_owned();
        if !crate::valid_branch_name(&branch) {
            return Err(Fault::BadBranch(branch));
        }
        let elsewhere = branch != self.meta.branch;
        let Some(there) = self.on_host(&branch, access, on)? else {
            return Ok(Look::Gone);
        };
        let base = self.line(&["rev-parse", "--verify", BASE])?;
        // Someone can have merged it by hand, with the history.
        let merged = || self.is_behind(BASE, &there) && self.is_behind(&there, &head);
        if !elsewhere && (there == base || merged()) {
            return Ok(Look::Nothing);
        }
        let tip = if self.has_whole(&there) {
            // Not brought again: at this depth, Git would forget what comes
            // before it.
            self.ground.point(ONLINE, &there)?;
            there
        } else {
            // Git tells the host what these names lead to, for it to be left
            // out: this one can lead to what is not whole.
            self.ground.forget(ONLINE)?;
            match self.fetch(&branch, ONLINE, access, on) {
                // Deleted since the list.
                Err(Fault::NoBranch(_)) => return Ok(Look::Gone),
                other => other?,
            }
            // It may have moved since the list: what came is the one.
            self.line(&["rev-parse", "--verify", ONLINE])?
        };
        let wanted: Vec<String> = if elsewhere {
            // What was published on a branch now gone: from its last commit
            // back to the one of the other branch it was made on.
            let out = self.line(&["rev-list", "--topo-order", BASE])?;
            out.lines().map(str::to_owned).collect()
        } else {
            let merged = self.merged_by_hand(&base).into_iter();
            merged.chain([base.clone()]).collect()
        };
        let found = self.history(&branch, &tip, &wanted, access, on)?;
        let (how, before, commits, more) = match found {
            Found::At {
                commit,
                commits,
                more,
            } => (How::Follows, commit, commits, more),
            _ if elsewhere => (How::Apart, base.clone(), Vec::new(), 0),
            Found::Nowhere => (How::Rewritten, base.clone(), Vec::new(), 0),
            Found::Unknown => (How::Unknown, base.clone(), Vec::new(), 0),
        };
        if self.is_light() {
            let [must, may] = self.read_by_taking(&before, &tip)?;
            let all = must.union(&may).cloned().collect();
            match self.fetch_missing(&all, access, on) {
                // The host may have thrown away what came before: then such a
                // file is not put together, and both its versions are shown.
                Err(Fault::NotThere) => self.fetch_missing(&must, access, on)?,
                other => other?,
            }
        }
        let files = self
            .moves(&before, &tip)?
            .iter()
            .map(|(path, (was, is))| (told(path), change(was.as_ref(), is.as_ref())))
            .collect();
        Ok(Look::New(Incoming {
            dir: self.dir().to_path_buf(),
            tip,
            base,
            before,
            branch,
            how,
            commits,
            more,
            files,
        }))
    }

    /// The first of `wanted` that is in the branch `branch` of the host, and
    /// what was made there since. A copy without the history cannot tell a
    /// branch that moved forward from one that was rewritten: the commits
    /// alone, without a file, are asked in a repository thrown away after.
    fn history(
        &self,
        branch: &str,
        tip: &str,
        wanted: &[String],
        access: &Access,
        on: OnProgress,
    ) -> Result<Found, Fault> {
        const FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%at%x1f%s";
        // A tip that is cut itself would seem to be a branch redone.
        if self.is_whole(&[tip, BASE])? {
            let out = self.ask(&["rev-list", FORMAT, tip])?;
            return Ok(since(&out, tip, wanted).unwrap_or(Found::Nowhere));
        }
        let folder = self.asking()?;
        let start = Instant::now();
        for depth in DEPTHS {
            let mut c = armed(self.git_asking(&folder), self.address(), access)?;
            c.args(["fetch", "--progress", "--no-tags", "--no-write-fetch-head"])
                .args(["--no-auto-maintenance", "--filter=tree:0"])
                .arg(format!("--depth={depth}"))
                .args(["--", self.address().url()])
                .arg(format!("+refs/heads/{branch}:{ASKED}"));
            let mut late = false;
            let mut until = |p: Progress| {
                late = start.elapsed() > PATIENCE;
                !late && on(p)
            };
            // Without this filter, all the files of these commits would come.
            let refused = Until::Words(NO_FILTER);
            let said = long_until(c, access, Step::Asking, &mut until, refused);
            match said {
                Err(Fault::Cancelled) if late => return Ok(Found::Unknown),
                Ok(Some(said)) if said.ok => {}
                // The version online is here: this is only for the person to
                // know how it follows.
                Ok(Some(said)) => match super::access::fault(&said.err, self.address()) {
                    fault @ Fault::Network(_) => return Err(fault),
                    _ => return Ok(Found::Unknown),
                },
                Ok(None) => return Ok(Found::Unknown),
                Err(fault) => return Err(fault),
            }
            // Only this: about a commit it does not have, Git would go back
            // to the network by itself.
            let mut c = self.git_asking(&folder);
            c.args(["rev-list", FORMAT, ASKED]);
            if let Some(found) = since(&run(c)?.stdout, tip, wanted) {
                return Ok(found);
            }
            let cut = std::fs::metadata(folder.0.join("shallow"));
            if cut.map_or(0, |m| m.len()) == 0 {
                return Ok(Found::Nowhere);
            }
        }
        Ok(Found::Unknown)
    }

    /// Brings in what [`Copy::look`] found. Nothing is asked of the host, and
    /// it can be stopped until the first file is written, never after.
    pub fn take(
        &mut self,
        incoming: Incoming,
        sides: &Sides,
        on: OnProgress,
    ) -> Result<Taken, Fault> {
        for _ in 0..TRIES {
            if let Some(taken) = self.take_once(&incoming, sides, on)? {
                return Ok(taken);
            }
        }
        // Another program does not stop writing.
        Err(Fault::Changed)
    }

    /// None when another program wrote while it was worked out: nothing was
    /// changed.
    fn take_once(
        &mut self,
        incoming: &Incoming,
        sides: &Sides,
        on: OnProgress,
    ) -> Result<Option<Taken>, Fault> {
        self.idle()?;
        let was = self.head()?;
        let base = self.line(&["rev-parse", "--verify", BASE])?;
        let tip = incoming.tip.as_str();
        if incoming.dir != self.dir() || incoming.base != base || !self.has_whole(tip) {
            return Err(Fault::Changed);
        }
        if self.is_light() {
            // More was asked for since: it is looked at again.
            let [must, _] = self.read_by_taking(&incoming.before, tip)?;
            if !self.lacks(must.iter().map(String::as_str))?.is_empty() {
                return Err(Fault::Changed);
            }
        }
        let branch = self.meta.branch.clone();
        if incoming.branch != branch {
            let locals = self.locals()?;
            let names = locals.iter().map(|(name, _)| name);
            if let Some(taken) = in_the_way(names, &incoming.branch) {
                return Err(Fault::BranchTaken(taken.to_owned()));
            }
        }
        self.all_settled()?;
        let names = self.names()?;
        let theirs = self.moves(&incoming.before, tip)?;
        let touched = self.places(&theirs, tip, names)?;
        go_on(on, Step::Joining)?;
        let aside = self.aside_first(&touched)?;
        self.step()?;
        let worked = self.work_out(&aside, incoming, sides, names, on);
        // Held from now to the end: a commit made while the files are written
        // would take back what the others did.
        let ready = worked.and_then(|worked| Ok((worked, self.lock_index()?)));
        let (worked, lock) = match ready {
            Ok(ready) if self.changed()? == aside.changes => ready,
            // Nothing was touched: the work is where it was.
            other => {
                self.forget_number(aside.number);
                return other.map(|_| None);
            }
        };
        self.step()?;
        let taking = Taking {
            was: was.clone(),
            base: base.clone(),
            to: tip.to_owned(),
            to_base: tip.to_owned(),
            before: incoming.before.clone(),
            online: tip.to_owned(),
            aside: aside.number,
            result: worked.result.clone(),
            written: worked.written.clone(),
            branch: branch.clone(),
            to_branch: incoming.branch.clone(),
            apart: incoming.how == How::Apart,
            target: None,
            forth: false,
            sides: sides.clone(),
            asked: None,
            then: None,
        };
        let by_hand = self.line(&[
            "log",
            "--reverse",
            "--no-show-signature",
            "--format=%s",
            &format!("{base}..{was}"),
        ])?;
        let left = (incoming.branch != branch).then_some(branch);
        let left_work = left.is_some() && self.left_work(incoming, &worked.result)?;
        let loose = aside.staged_alone.then_some(Loose {
            aside: aside.number,
            against: base,
        });
        self.begin(taking, loose)?;
        let mut weighed = worked.weighed;
        // They stay as they are, to settle.
        weighed.joined.retain(|p| !aside.hidden.contains_key(p));
        let taken = Taken {
            branch: incoming.branch.clone(),
            left,
            left_work,
            commits: incoming.commits.clone(),
            more: incoming.more,
            files: Vec::new(),
            joined: weighed.joined.iter().map(|p| told(p)).collect(),
            clashes: Vec::new(),
            by_hand: by_hand.lines().map(str::to_owned).collect(),
            submodules: weighed.submodules.iter().map(|p| told(p)).collect(),
            now_away: worked.now_away,
            to_download: Vec::new(),
        };
        let ended = self.end_taking(Some(weighed.torn), Some(lock), on)?;
        Ok(Some(Taken {
            files: ended.files,
            clashes: ended.clashes,
            to_download: ended.to_download,
            ..taken
        }))
    }

    /// Whether some of what was published on the branch now gone is not in
    /// the one that takes its place.
    fn left_work(&self, incoming: &Incoming, result: &str) -> Result<bool, Fault> {
        let published = self.moves(&incoming.before, &incoming.base)?;
        let more = self.moves(&incoming.tip, result)?;
        Ok(published.keys().any(|path| more.contains_key(path)))
    }

    /// Checks that each file that arrives finds its place, or one that this
    /// frees. Returns those that arrive; not those that stay online.
    fn places(&mut self, theirs: &Moves, tip: &str, names: Names) -> Result<Vec<Vec<u8>>, Fault> {
        let arrives = |entry: &Option<Entry>| {
            let kind = entry.as_ref().map(|e| e.mode);
            kind.is_some_and(|mode| mode != Mode::Submodule)
        };
        let touched = theirs.iter().filter(|(_, (_, is))| arrives(is));
        let mut touched: Vec<Vec<u8>> = touched.map(|(path, _)| path.clone()).collect();
        if cfg!(windows)
            && let Some(path) = touched.iter().find(|p| has_drive(p))
        {
            // Not even for one that stays online: Git takes no such name.
            return Err(Fault::BadName(told(path)));
        }
        let stay = self.stay_away(touched.iter())?;
        touched.retain(|path| !stay.contains(path));
        let index = self.index()?;
        let goes: HashSet<Vec<u8>> = theirs
            .iter()
            .filter(|(path, (_, is))| !arrives(is) && index.contains_key(*path))
            .map(|(path, _)| path.clone())
            .collect();
        let mut off = HashSet::new();
        if names.one_case || names.windows {
            let absent = self.absent()?;
            let here = index.keys().filter(|p| !goes.contains(*p));
            let here = here.filter(|p| !absent.contains(*p)).map(Vec::as_slice);
            let coming = self.tree(tip)?;
            // Those that stay online too: they are in the index all the same.
            let room = Room::new(names);
            let odd = coming.keys().any(|path| room.is_odd(path));
            let stay = self.stay_away(coming.keys())?;
            let coming = coming.keys().filter(|p| !stay.contains(*p));
            (off, _) = left_off(here.collect(), coming.map(Vec::as_slice), names);
            if odd {
                self.allow_odd_names();
            }
        }
        let paths = touched.iter().filter(|p| !off.contains(*p));
        self.room(paths, &goes, names)?;
        Ok(touched)
    }

    /// Refuses when something VYRON will not replace stands where a file must
    /// go: another kind of thing on the way, or a folder that holds more than
    /// the files `goes`, those that leave.
    fn room<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a Vec<u8>>,
        goes: &HashSet<Vec<u8>>,
        names: Names,
    ) -> Result<(), Fault> {
        let root = self.folder();
        let mut listed = Listed::new(names);
        let mut open: HashSet<&[u8]> = HashSet::new();
        'paths: for path in paths {
            let taken = || Fault::InTheWay(told(path));
            for folder in above(path) {
                if open.contains(folder) {
                    continue;
                }
                match std::fs::symlink_metadata(root.join(on_disk(folder)?)) {
                    Ok(meta) if meta.is_dir() => {
                        open.insert(folder);
                    }
                    // Nothing can be under it.
                    Ok(_) if goes.contains(folder) => continue 'paths,
                    Ok(_) => return Err(taken()),
                    Err(e) if is_absent(&e) => continue 'paths,
                    Err(e) => return Err(e.into()),
                }
            }
            let place = root.join(on_disk(path)?);
            let meta = match std::fs::symlink_metadata(&place) {
                Ok(meta) => meta,
                Err(e) if is_absent(&e) => continue,
                Err(e) => return Err(e.into()),
            };
            if !meta.is_dir() {
                // On a disk that ignores the case, it can be another file.
                if !listed.has(&place) {
                    let own = |other: &&Vec<u8>| folded(other) == folded(path);
                    if !goes.iter().any(|other| own(&other)) {
                        return Err(taken());
                    }
                }
                continue;
            }
            let mut folders = vec![(place, path.clone())];
            while let Some((folder, raw)) = folders.pop() {
                for entry in std::fs::read_dir(folder)? {
                    let entry = entry?;
                    let mut raw = raw.clone();
                    raw.push(b'/');
                    raw.extend(to_git(Path::new(&entry.file_name())).ok_or_else(taken)?);
                    if entry.file_type()?.is_dir() {
                        folders.push((entry.path(), raw));
                    } else if !goes.contains(&raw) {
                        return Err(taken());
                    }
                }
            }
        }
        Ok(())
    }

    /// Leaves out of `ruled` the large files that Git knows to be as the
    /// project has them, for their gigabytes not to be read each time.
    fn leave_clean_large(
        &self,
        ruled: &mut Vec<Vec<u8>>,
        tree: &Tree,
        changes: &[Changed],
        marks: &[BTreeSet<Vec<u8>>; 2],
    ) -> Result<(), Fault> {
        let entries: HashMap<&Vec<u8>, &Entry> = ruled
            .iter()
            .filter_map(|path| tree.get_key_value(path))
            .collect();
        let pointers = self.pointers(entries.values().map(|e| e.id.as_str()))?;
        if pointers.is_empty() {
            return Ok(());
        }
        let changed: HashSet<Vec<u8>> = changes.iter().filter_map(|c| to_git(&c.path)).collect();
        let mut clean = HashSet::new();
        for (path, entry) in entries {
            if pointers.contains_key(&entry.id)
                && !changed.contains(path)
                && !marks.iter().any(|marked| marked.contains(path))
                && self
                    .whole_at(entry, &self.folder().join(on_disk(path)?))?
                    .is_some()
            {
                clean.insert(path.clone());
            }
        }
        ruled.retain(|path| !clean.contains(path));
        Ok(())
    }

    /// The same as [`Copy::put_aside`]; when it cannot be, nothing else is to
    /// be done.
    fn aside_first(&self, touched: &[Vec<u8>]) -> Result<Aside, Fault> {
        self.put_aside(touched).map_err(|e| match e {
            Fault::Disk(why) | Fault::Used(why) | Fault::Git(why) => Fault::Unkept(why),
            other => Fault::Unkept(other.to_string()),
        })
    }

    /// Copies the work of the person aside. `touched`: where files arrive,
    /// for those Git does not follow to be in it too.
    fn put_aside(&self, touched: &[Vec<u8>]) -> Result<Aside, Fault> {
        let changes = self.changed()?;
        let (plain, left_out) = plain(&changes);
        let index = self.index()?;
        let head = self.line(&["rev-parse", "--verify", "HEAD^{commit}"])?;
        let (project, mut own) = self.snapshot_apart(&self.review_index().0, &head, &plain)?;
        // Git does not tell the versions of the other projects that were
        // changed: they are those of the index.
        let mut tree = self.tree(&project)?;
        let mut edits = Edits::new();
        let is_submodule = |e: &Entry| e.mode == Mode::Submodule;
        for (path, entry) in index.iter().filter(|(_, e)| is_submodule(e)) {
            if tree.get(path).is_none_or(is_submodule) && tree.get(path) != Some(entry) {
                edits.insert(path.clone(), Some(entry.clone()));
            }
        }
        for (path, _) in tree.iter().filter(|(_, e)| is_submodule(e)) {
            if !index.contains_key(path) {
                edits.insert(path.clone(), None);
            }
        }
        // Still to settle, one that Git ignored or that was taken out is not
        // in the project either.
        let meta = &self.meta;
        let last = meta.settling.as_ref().map(|s| s.aside);
        let last = last
            .into_iter()
            .chain(meta.taking.as_ref().map(|t| t.aside));
        let known: HashSet<Vec<u8>> = last.flat_map(|n| self.strays_of(n)).collect();
        let torn = self.stages()?.into_keys();
        let torn: Vec<Vec<u8>> = torn.filter(|path| known.contains(path)).collect();
        edits.extend(torn.iter().map(|path| (path.clone(), None)));
        let mine = self.tree_with(Some(&project), &edits)?;
        edit(&mut tree, edits);

        let absent = self.absent()?;
        let mut listed = Listed::new(self.names()?);
        let mut read: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut outside: BTreeSet<Vec<u8>> = BTreeSet::new();
        for path in touched.iter().chain(&torn) {
            if absent.contains(path)
                || own.contains(path)
                || tree.contains_key(path)
                || left_out.iter().any(|f| is_in(path, f))
            {
                continue;
            }
            if let Some(meta) = self.stand(path, true, &mut listed)?
                && !meta.is_dir()
            {
                outside.insert(path.clone());
            }
        }
        // Those whose bytes can be other than what Git keeps: just changed,
        // or under a rule.
        read.extend(plain.iter().filter_map(|c| to_git(&c.path)));
        let files = tree.iter().filter(|(_, e)| e.mode.is_file());
        // There can be a great many that are not here.
        let files = files.filter(|(path, _)| !absent.contains(*path));
        let files: Vec<Vec<u8>> = files.map(|(path, _)| path.clone()).collect();
        const RULES: [&str; 5] = ["text", "eol", "crlf", "ident", "working-tree-encoding"];
        let mut ruled: Vec<Vec<u8>> = self
            .attributes(&files, &RULES, None)?
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        let marks = self.marks(&absent)?;
        self.leave_clean_large(&mut ruled, &tree, &changes, &marks)?;
        read.extend(ruled);
        read.extend(marks.iter().flatten().cloned());
        read.retain(|p| tree.get(p).is_some_and(|e| e.mode != Mode::Submodule));
        read.extend(outside.iter().cloned());
        read.retain(|p| !absent.contains(p));
        let read: Vec<Vec<u8>> = read.into_iter().collect();
        let mut edits = Edits::new();
        let mut strays = Tree::new();
        for (path, seen) in read.iter().zip(self.scan(&read, true)?) {
            if let Seen::Own(_) = seen {
                own.insert(path.clone());
                continue;
            }
            let Seen::There(now, _) = seen else {
                // Gone since it was told: it is found again after.
                edits.insert(path.clone(), None);
                continue;
            };
            match tree.get(path) {
                Some(entry) if entry.id == now.id => {}
                Some(entry) => {
                    let mode = entry.mode;
                    edits.insert(path.clone(), Some(now.with(mode)));
                }
                None => {
                    strays.insert(path.clone(), now.clone());
                    edits.insert(path.clone(), Some(now));
                }
            }
        }
        let (marked, hidden) = self.under_marks(&marks, &tree, &edits);
        edits.extend(absent.iter().map(|path| (path.clone(), None)));
        let kept = self.tree_with(Some(&mine), &edits)?;

        // Also the branches of the copy, when a command put it elsewhere.
        let mut branches = vec![&meta.branch];
        branches.extend(meta.taking.iter().flat_map(|t| [&t.branch, &t.to_branch]));
        let mut parents = vec![head.clone()];
        branches.sort_unstable();
        for name in branches {
            if let Some(id) = self.local(name)?.filter(|id| !parents.contains(id)) {
                parents.push(id);
            }
        }
        let first = self.keep(&mine, &parents)?;
        let mut parents = vec![first];
        let (staged, staged_alone) = self.only_staged(&head, &mine, &tree, marked)?;
        if let Some(staged) = staged {
            parents.push(self.keep(&staged, &[])?);
        }
        let commit = self.keep(&kept, &parents)?;
        // On the disk before it can be needed.
        self.secure(&[&commit], &[&head])?;
        let numbers = self.asides()?;
        let number = numbers.last().map_or(1, |n| n + 1);
        let nothing = "0".repeat(commit.len());
        self.ask(&["update-ref", &aside_ref(number), &commit, &nothing])?;
        self.secure_names(&[&aside_ref(number)])?;
        self.sweep_asides(&numbers);
        Ok(Aside {
            number,
            head,
            mine,
            tree,
            kept,
            strays,
            left_out,
            absent,
            hidden,
            own,
            changes,
            staged_alone,
        })
    }

    /// A tree with what only the index has: its conflicts, and what was
    /// staged and is neither in the commit nor in the project any more; and
    /// the files `marked`. None when there is nothing. And whether some of it is of a file that is as
    /// in the commit: nothing else tells that it was changed.
    fn only_staged(
        &self,
        head: &str,
        mine: &str,
        tree: &Tree,
        marked: Edits,
    ) -> Result<(Option<String>, bool), Fault> {
        let changed = self.moves(head, mine)?;
        let mut edits = marked;
        let mut alone = false;
        for (_, stage, path, entry) in read_marks(&self.ask(&LISTING)?) {
            let known = tree.get(path) == Some(&entry)
                || matches!(changed.get(path), Some((Some(was), _)) if *was == entry);
            if stage == 0 && known {
                continue;
            }
            alone |= stage == 0 && !changed.contains_key(path);
            let mut place = format!("{stage}/").into_bytes();
            place.extend(path);
            edits.insert(place, Some(entry));
        }
        if edits.is_empty() {
            return Ok((None, false));
        }
        Ok((Some(self.tree_with(None, &edits)?), alone))
    }

    /// What only the index had, in some work put aside: what was staged.
    fn staged(&self, aside: &str) -> Result<Tree, Fault> {
        Ok(self.only_in_index(aside)?.remove(&0).unwrap_or_default())
    }

    /// The same, for each stage.
    fn only_in_index(&self, aside: &str) -> Result<BTreeMap<u8, Tree>, Fault> {
        let mut stages: BTreeMap<u8, Tree> = BTreeMap::new();
        for (path, entry) in self.beside_project(aside)? {
            if let [stage @ b'0'..=b'3', b'/', path @ ..] = &path[..] {
                let tree = stages.entry(stage - b'0').or_default();
                tree.insert(path.to_vec(), entry);
            }
        }
        Ok(stages)
    }

    /// What some work put aside has besides the project and the folder.
    fn beside_project(&self, aside: &str) -> Result<Tree, Fault> {
        // Most often, there is none.
        let parents = self.line(&["rev-parse", &format!("{aside}^@")]);
        match parents.unwrap_or_default().lines().nth(1) {
            Some(other) => self.tree(other),
            None => Ok(Tree::new()),
        }
    }

    /// The files there that Git was told to not look at, in the order of
    /// [`MARKS`]. `absent` has the same mark for another reason.
    fn marks(&self, absent: &HashSet<Vec<u8>>) -> Result<[BTreeSet<Vec<u8>>; 2], Fault> {
        let mut marks = [BTreeSet::new(), BTreeSet::new()];
        for (tag, _, path, _) in read_marks(&self.ask(&LISTING)?) {
            if absent.contains(path) {
                continue;
            }
            if tag.is_ascii_lowercase() {
                marks[0].insert(path.to_vec());
            }
            if is_skipped(tag) {
                marks[1].insert(path.to_vec());
            }
        }
        Ok(marks)
    }

    /// What to keep of the files marked, in the folder of each mark, and those
    /// that were changed all the same. `bytes`: where the disk has something
    /// else than the project `tree`.
    fn under_marks(
        &self,
        marks: &[BTreeSet<Vec<u8>>; 2],
        tree: &Tree,
        bytes: &Edits,
    ) -> (Edits, Tree) {
        let unsure: BTreeSet<&Vec<u8>> = marks.iter().flatten().collect();
        let unsure = unsure.into_iter().filter_map(|path| {
            let now = bytes.get(path)?.as_ref()?;
            Some((path.clone(), (tree.get(path)?, now)))
        });
        let unsure: BTreeMap<Vec<u8>, (&Entry, &Entry)> = unsure.collect();
        // Other bytes can be the same for Git, under a rule.
        let asked = unsure.iter().map(|(p, (e, _))| (p.clone(), Some(e.mode)));
        let clean = self.as_kept_each(&asked.collect::<Vec<_>>());
        let mut hidden = Tree::new();
        for (path, (was, now)) in unsure {
            let is = clean.get(&path).unwrap_or(now);
            if is != was {
                hidden.insert(path, is.clone());
            }
        }
        let mut marked = Edits::new();
        for ((folder, _), paths) in MARKS.iter().zip(marks) {
            for path in paths {
                if let Some(entry) = hidden.get(path).or_else(|| tree.get(path)) {
                    let mut place = vec![*folder, b'/'];
                    place.extend(path);
                    marked.insert(place, Some(entry.clone()));
                }
            }
        }
        (marked, hidden)
    }

    /// The files marked in some work put aside, in the order of [`MARKS`].
    fn marked_in(&self, aside: &str) -> Result<[Tree; 2], Fault> {
        let mut marks = [Tree::new(), Tree::new()];
        for (path, entry) in self.beside_project(aside)? {
            for ((folder, _), tree) in MARKS.iter().zip(&mut marks) {
                if let Some(path) = path.strip_prefix(&[*folder, b'/']) {
                    tree.insert(path.to_vec(), entry.clone());
                }
            }
        }
        Ok(marks)
    }

    /// Those of them that were changed, as Git would keep them.
    fn hidden_in(&self, aside: &str) -> Result<Tree, Fault> {
        let [mut hidden, other] = self.marked_in(aside)?;
        hidden.extend(other);
        if !hidden.is_empty() {
            let mine = self.tree(&format!("{aside}^"))?;
            hidden.retain(|path, entry| mine.get(path) != Some(entry));
        }
        Ok(hidden)
    }

    /// Marks again, in `index`, the files marked in some work put aside, but
    /// for those the person has to know of.
    fn mark_again(
        &self,
        index: &Path,
        aside: &str,
        hides: impl Fn(&Vec<u8>) -> bool,
    ) -> Result<(), Fault> {
        let marks = self.marked_in(aside)?;
        if marks.iter().all(Tree::is_empty) {
            return Ok(());
        }
        let out = self.on_index(index, &["ls-files", "-s", "-z"], b"")?;
        let there: HashSet<&[u8]> = read_index(&out)
            .filter(|(stage, _, _)| *stage == 0)
            .map(|(_, path, _)| path)
            .collect();
        for ((_, mark), tree) in MARKS.iter().zip(marks) {
            let paths = tree.into_keys();
            let paths = paths.filter(|path| there.contains(&path[..]) && hides(path));
            let paths: Vec<Vec<u8>> = paths.collect();
            if !paths.is_empty() {
                let args = ["update-index", mark, "-z", "--stdin"];
                self.on_index(index, &args, &super::copy::ended(&paths))?;
            }
        }
        Ok(())
    }

    /// Makes a commit that never leaves this computer. Nobody signs it: the
    /// person may not have told who they are.
    fn keep(&self, tree: &str, parents: &[String]) -> Result<String, Fault> {
        let mut c = self.git();
        for who in ["AUTHOR", "COMMITTER"] {
            c.env(format!("GIT_{who}_NAME"), "VYRON")
                .env(format!("GIT_{who}_EMAIL"), "vyron@localhost");
        }
        c.args(["commit-tree", tree]);
        for parent in parents {
            c.args(["-p", parent]);
        }
        c.args(["-m", "Kept aside by VYRON"]);
        self.id(&run(c)?.stdout)
    }

    /// Has the disk hold what these commits and trees name, but for what
    /// `known` has: Git does not wait for the disk after each file it keeps,
    /// and a power cut would leave empty ones. It does for a pack.
    fn secure(&self, wanted: &[&str], known: &[&str]) -> Result<(), Fault> {
        let mut c = self.git();
        c.args(["rev-list", "--objects"]);
        if self.is_light() {
            // Those that are only online are told with a `?`, and left out.
            c.arg("--missing=print");
        }
        c.args(wanted);
        for commit in known {
            c.args([format!("^{commit}"), format!("^{commit}^{{tree}}")]);
        }
        let mut list = run(c)?.stdout;
        if self.is_light() {
            let lines = list.split_inclusive(|b| *b == b'\n');
            list = lines
                .filter(|l| !l.starts_with(b"?"))
                .flatten()
                .copied()
                .collect();
        }
        // A commit that is known has its files all the same.
        for id in wanted {
            list.extend(id.as_bytes());
            list.push(b'\n');
        }
        let mut c = self.git();
        c.args(["pack-objects", "-q", "--window=0"])
            .arg(for_git(&self.git_dir().join("objects/pack/pack")));
        run_with_input(c, &list)?;
        Ok(())
    }

    /// Has the disk hold where these names lead: not every Git does.
    fn secure_names(&self, names: &[&str]) -> Result<(), Fault> {
        for name in names {
            let file = self.git_dir().join(name);
            match File::options().write(true).open(&file) {
                Ok(open) => open.sync_all()?,
                // Kept with others in one file, that Git secures.
                Err(e) if is_absent(&e) => continue,
                Err(e) => return Err(e.into()),
            }
            #[cfg(unix)]
            if let Some(folder) = file.parent() {
                File::open(folder)?.sync_all()?;
            }
        }
        Ok(())
    }

    /// The numbers of the work put aside, the oldest first.
    fn asides(&self) -> Result<Vec<u32>, Fault> {
        let names = match self.ground.names_in(ASIDE) {
            Some(names) => names,
            None => {
                let args = ["for-each-ref", "--format=%(refname:lstrip=3)", ASIDE];
                self.line(&args)?.lines().map(str::to_owned).collect()
            }
        };
        let mut numbers: Vec<u32> = names.iter().filter_map(|n| n.parse().ok()).collect();
        numbers.sort_unstable();
        Ok(numbers)
    }

    /// Lets go of the oldest, never of one that is needed.
    fn sweep_asides(&self, numbers: &[u32]) {
        let meta = &self.meta;
        let needed: Vec<u32> = [
            meta.taking.as_ref().map(|t| t.aside),
            meta.taking.as_ref().and_then(|t| t.target),
            meta.taking
                .as_ref()
                .and_then(|t| Some(t.then.as_ref()?.aside)),
            meta.settling.as_ref().map(|s| s.aside),
        ]
        .into_iter()
        .flatten()
        .chain(meta.loose.iter().map(|l| l.aside))
        .collect();
        // With the one just made.
        let most = (numbers.len() + 1).saturating_sub(MOST_ASIDE);
        for number in &numbers[..most] {
            if !needed.contains(number) {
                self.forget_number(*number);
            }
        }
    }

    fn forget_number(&self, number: u32) {
        let _ = self.ground.forget(&aside_ref(number));
    }

    /// Works everything out: the three trees, and the files to write, ready
    /// beside the folder. A disk that is full is told here.
    fn work_out(
        &self,
        aside: &Aside,
        incoming: &Incoming,
        sides: &Sides,
        names: Names,
        on: OnProgress,
    ) -> Result<Worked, Fault> {
        let three = Three {
            before: &incoming.before,
            mine: &aside.mine,
            tree: &aside.tree,
            online: &incoming.tip,
            strays: &aside.strays,
        };
        let weighed = self.weigh(&three, sides, names, on)?;
        go_on(on, Step::Joining)?;
        // Looked for in the names: an index has already lost one of a file
        // and a folder that have the same.
        let mut project = aside.tree.clone();
        edit(&mut project, weighed.edits.clone());
        let mut all: BTreeSet<&[u8]> = project.keys().map(Vec::as_slice).collect();
        all.extend(aside.strays.keys().map(Vec::as_slice));
        for (path, after) in &weighed.edits {
            if after.is_none() || aside.tree.contains_key(path) {
                continue;
            }
            let mut under = path.clone();
            under.push(b'/');
            let holds = all.range(&under[..]..).next();
            let holds = holds.is_some_and(|p| p.starts_with(&under));
            if holds || above(path).any(|f| all.contains(f)) {
                return Err(Fault::InTheWay(told(path)));
            }
        }
        let stay = self.stay_online(aside, &project, &weighed, &incoming.tip)?;
        let mut off = self.off(aside, &project, &incoming.before, names, &stay)?;
        let result = self.tree_with(Some(&aside.mine), &weighed.edits)?;
        // What is to be on the disk: also what had no place there until now.
        let mut news = Vec::new();
        let mut edits = Edits::new();
        let freed = aside.absent.iter().filter(|p| project.contains_key(*p));
        let freed = freed.filter(|p| !weighed.edits.contains_key(*p) && !stay.contains(*p));
        off.extend(stay.iter().cloned());
        // A file changed that Git was told to not look at is not written over:
        // it is a conflict, once the index is made.
        let edited = weighed.edits.keys();
        let edited = edited.filter(|p| !aside.hidden.contains_key(*p));
        for path in edited.chain(freed) {
            match project.get(path).filter(|_| !off.contains(path)) {
                Some(entry) if entry.mode.is_file() => news.push(path.clone()),
                // A link is what Git keeps of it.
                other => {
                    edits.insert(path.clone(), other.cloned());
                }
            }
        }
        let coming = news.iter().chain(edits.keys());
        let coming = coming.filter(|path| !off.contains(*path));
        let coming = coming.filter_map(|path| project.get(path));
        let coming = coming.filter(|e| e.mode != Mode::Submodule);
        if !self.lacks(coming.map(|e| e.id.as_str()))?.is_empty() {
            return Err(Fault::Changed);
        }
        for (path, bytes) in self.as_written(&result, &news)? {
            let entry = project.get(&path).map(|e| e.with(e.mode));
            edits.insert(path, entry.map(|e| Entry { id: bytes, ..e }));
        }
        let written = self.tree_with(Some(&aside.kept), &edits)?;
        let steps = self.steps(&aside.kept, &written)?;
        aside.leaves_own(&steps)?;
        let mut folders = aside.left_out.clone();
        let filled = self.filled_submodules()?;
        folders.extend(filled.iter().filter_map(|p| to_git(p)));
        for step in &steps {
            // Another repository is there: VYRON does not write in it.
            if folders.iter().any(|f| is_in(&step.path, f)) {
                return Err(Fault::InTheWay(told(&step.path)));
            }
        }
        go_on(on, Step::Joining)?;
        self.secure(
            &[&incoming.tip, &result, &written],
            &[&incoming.base, &aside_ref(aside.number)],
        )?;
        self.ready(&steps, |_| true)?;
        let now_away = if stay.is_empty() {
            Vec::new()
        } else {
            let theirs = self.moves(&incoming.before, &incoming.tip)?;
            let gone = steps.iter().filter(|s| s.after.is_none());
            moved_to(&theirs, gone.map(|s| &s.path).collect(), &stay)
        };
        Ok(Worked {
            now_away,
            weighed,
            result,
            written,
        })
    }

    /// The files of `project` that stay online once it is brought in: those
    /// nobody has here and nobody asked for, and those whose download was cut
    /// before. What is to settle comes, and what is not as it is online: the
    /// person has to see it.
    fn stay_online(
        &self,
        aside: &Aside,
        project: &Tree,
        weighed: &Weighed,
        tip: &str,
    ) -> Result<HashSet<Vec<u8>>, Fault> {
        if !self.is_light() {
            return Ok(HashSet::new());
        }
        let online = self.tree(tip)?;
        let expected = self.expected();
        let torn: HashSet<&Vec<u8>> = weighed.torn.iter().map(|one| &one.path).collect();
        let is_away = |path: &Vec<u8>| {
            // A download that was cut is not ended here, unless the file moved.
            aside.absent.contains(path)
                && (!expected.has(path) || !weighed.edits.contains_key(path))
                || !aside.tree.contains_key(path) && !expected.has(path)
        };
        let stay = project.iter().filter(|(path, entry)| {
            entry.mode != Mode::Submodule
                && is_away(path)
                && !aside.strays.contains_key(*path)
                && !torn.contains(path)
                && online.get(*path) == Some(*entry)
        });
        Ok(stay.map(|(path, _)| path.clone()).collect())
    }

    /// The paths of `project` that have no place on this disk beside the
    /// others. Refused when a file of the person is what takes the place.
    /// Those that `stay` online take none.
    fn off(
        &self,
        aside: &Aside,
        project: &Tree,
        before: &str,
        names: Names,
        stay: &HashSet<Vec<u8>>,
    ) -> Result<HashSet<Vec<u8>>, Fault> {
        if !names.one_case && !names.windows {
            return Ok(HashSet::new());
        }
        let on_disk = |p: &&Vec<u8>| project.contains_key(*p) && !aside.absent.contains(*p);
        let here: Vec<&[u8]> = aside
            .tree
            .keys()
            .filter(on_disk)
            .chain(aside.strays.keys())
            .map(Vec::as_slice)
            .collect();
        let coming = || {
            let comes = project.keys().filter(|p| !stay.contains(*p));
            comes.map(Vec::as_slice)
        };
        let (off, _) = left_off(here.clone(), coming(), names);
        let own = self.moves(before, &aside.mine)?;
        let theirs = here
            .into_iter()
            .filter(|p| !own.contains_key(*p) && !aside.strays.contains_key(*p));
        let others = coming().filter(|p| !own.contains_key(*p));
        let (alone, _) = left_off(theirs.collect(), others, names);
        let taken = |p: &&Vec<u8>| !aside.absent.contains(*p) && !alone.contains(*p);
        match off.iter().find(taken) {
            Some(path) => Err(Fault::InTheWay(told(path))),
            None => Ok(off),
        }
    }

    /// Puts both sides together, each file apart. It gives the same each time
    /// it is asked the same.
    fn weigh(
        &self,
        three: &Three,
        sides: &Sides,
        names: Names,
        on: OnProgress,
    ) -> Result<Weighed, Fault> {
        let mut theirs = self.moves(three.before, three.online)?;
        let mut out = Weighed {
            edits: Edits::new(),
            joined: Vec::new(),
            torn: Vec::new(),
            submodules: Vec::new(),
        };
        // On a disk that ignores the case, a file whose name only changes by
        // it is one file with a new name: what the person did to it follows.
        let mut renamed: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
        if names.one_case {
            for (new, old) in same_but_case(&theirs) {
                if three.tree.contains_key(&new) {
                    continue;
                }
                if let Some((was, _)) = theirs.remove(&old)
                    && let Some(at) = theirs.get_mut(&new)
                {
                    at.0 = was;
                    if three.tree.contains_key(&old) {
                        out.edits.insert(old.clone(), None);
                    }
                    renamed.insert(new, old);
                }
            }
        }
        let mut both = Vec::new();
        for (path, (before, online)) in theirs {
            let is_submodule = |e: &Option<Entry>| {
                let mode = e.as_ref().map(|e| e.mode);
                mode == Some(Mode::Submodule)
            };
            let mine = three.tree.get(renamed.get(&path).unwrap_or(&path)).cloned();
            let settle = |out: &mut Weighed, entry: &Option<Entry>| {
                if three.tree.get(&path) != entry.as_ref() {
                    out.edits.insert(path.clone(), entry.clone());
                }
            };
            if let Some(stray) = three.strays.get(&path) {
                if online.is_some() {
                    let kind = if before.is_some() {
                        ClashKind::TakenOut
                    } else {
                        ClashKind::Ignored
                    };
                    let stages = [before, Some(stray.clone()), online];
                    out.torn.push(Torn { path, kind, stages });
                }
            } else if mine == before {
                settle(&mut out, &online);
            } else if mine == online || before == online {
                settle(&mut out, &mine);
            } else if [&before, &mine, &online].into_iter().any(is_submodule) {
                settle(&mut out, &mine);
                out.submodules.push(path);
            } else if mine.is_none() {
                settle(&mut out, &online);
                let kind = ClashKind::DeletedHere;
                let stages = [before, None, online];
                out.torn.push(Torn { path, kind, stages });
            } else if online.is_none() {
                settle(&mut out, &mine);
                let kind = ClashKind::DeletedOnline;
                let stages = [before, mine, None];
                out.torn.push(Torn { path, kind, stages });
            } else {
                settle(&mut out, &mine);
                both.push((path, [before, mine, online]));
            }
        }
        // The versions of the other projects the person changed, that nobody
        // changed online: they stay too.
        for (path, (was, is)) in self.moves(three.before, three.mine)? {
            let mode = is.or(was).map(|e| e.mode);
            if mode == Some(Mode::Submodule) && !out.submodules.contains(&path) {
                out.submodules.push(path);
            }
        }
        self.join(both, three, sides, on, &mut out)?;
        out.torn.sort_by(|a, b| a.path.cmp(&b.path));
        out.submodules.sort();
        Ok(out)
    }

    /// Puts together the lines of the files both sides changed.
    fn join(
        &self,
        both: Vec<(Vec<u8>, [Option<Entry>; 3])>,
        three: &Three,
        sides: &Sides,
        on: OnProgress,
        out: &mut Weighed,
    ) -> Result<(), Fault> {
        if both.is_empty() {
            return Ok(());
        }
        let whole = self.whole(&both, three)?;
        let work = self.work()?;
        let place = |n: usize, side: usize| work.0.join(format!("{n}-{side}"));
        let mut parts = Vec::new();
        for (n, (path, stages)) in both.iter().enumerate() {
            if whole.contains(path) {
                continue;
            }
            for (side, entry) in stages.iter().enumerate() {
                match entry {
                    Some(entry) => parts.push((entry.with(Mode::File), place(n, side))),
                    // Added on both sides: over nothing.
                    None => drop(File::create(place(n, side))?),
                }
            }
        }
        self.bring_out(&parts, false, |_| true)?;
        let mut made = Vec::new();
        for (n, (path, stages)) in both.into_iter().enumerate() {
            go_on(on, Step::Joining)?;
            let [before, Some(mine), Some(online)] = &stages else {
                continue;
            };
            let mode = match before {
                Some(before) if mine.mode == before.mode => online.mode,
                _ => mine.mode,
            };
            let same = |a: &Entry| before.as_ref().is_some_and(|b| b.id == a.id);
            let text = !whole.contains(&path) && !(0..3).any(|side| is_binary(&place(n, side)));
            let kind = if mine.id == online.id || same(online) {
                out.edits.insert(path, Some(mine.with(mode)));
                continue;
            } else if same(mine) && online.mode.is_file() && mine.mode.is_file() {
                out.edits.insert(path, Some(online.with(mode)));
                continue;
            } else if text {
                let mut c = self.git();
                c.args(["merge-file", "-q", "-p", "--diff3"]);
                for name in [&sides.mine, &sides.before, &sides.online] {
                    c.args(["-L", name]);
                }
                // The person first, then what was before.
                c.args([place(n, 1), place(n, 0), place(n, 2)]);
                let said = c.output().map_err(|e| Fault::NoGit(e.to_string()))?;
                match said.status.code() {
                    Some(code @ 0..=127) => {
                        let file = place(n, 3);
                        std::fs::write(&file, said.stdout)?;
                        made.push((path.clone(), mode, file));
                        if code == 0 {
                            out.joined.push(path);
                            continue;
                        }
                        ClashKind::Lines
                    }
                    _ => ClashKind::Whole,
                }
            } else {
                ClashKind::Whole
            };
            out.torn.push(Torn { path, kind, stages });
        }
        let files: Vec<PathBuf> = made.iter().map(|(_, _, file)| file.clone()).collect();
        for ((path, mode, _), id) in made.into_iter().zip(self.hash(&files, true)?) {
            out.edits.insert(path, Some(Entry { mode, id }));
        }
        Ok(())
    }

    /// Those of the files whose lines must not be put together: a link, a
    /// file too large, one that a program would change, or that the project
    /// says to be no text.
    fn whole(
        &self,
        both: &[(Vec<u8>, [Option<Entry>; 3])],
        three: &Three,
    ) -> Result<HashSet<Vec<u8>>, Fault> {
        let mut whole = HashSet::new();
        let ids = || both.iter().flat_map(|(_, s)| s.iter().flatten());
        let ids = || ids().map(|e| e.id.as_str());
        // What both started from can be gone from the host.
        let lacks = self.lacks(ids())?;
        let sizes = self.sizes_of(ids().filter(|id| !lacks.contains(*id)))?;
        for (path, stages) in both {
            let apart = |e: &Entry| {
                let size = sizes.get(&e.id).copied();
                !e.mode.is_file() || size.is_none_or(|size| size > MOST_JOINED)
            };
            if stages.iter().flatten().any(apart) {
                whole.insert(path.clone());
            }
        }
        let paths: Vec<Vec<u8>> = both.iter().map(|(path, _)| path.clone()).collect();
        // By the rules of both sides.
        for tree in [three.mine, three.online] {
            let index = self.review_index();
            self.index_of(&index.0, tree)?;
            whole.extend(self.filtered(&paths, Some(&index.0))?.into_keys());
            let merges = self.attributes(&paths, &["merge"], Some(&index.0))?;
            let never = |how: &str| how == "unset" || how == "binary";
            let merges = merges.into_iter().filter(|(_, how)| never(how));
            whole.extend(merges.map(|(path, _)| path));
        }
        Ok(whole)
    }

    /// The bytes that some files of a tree have once on the disk: as an
    /// opening would write them, by the rules of that tree.
    fn as_written(&self, tree: &str, paths: &[Vec<u8>]) -> Result<Vec<(Vec<u8>, String)>, Fault> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let work = self.work()?;
        let index = self.review_index();
        self.index_of(&index.0, tree)?;
        // Git writes in this empty folder, never in the opened one. The last
        // one named counts.
        let mut c = self.git();
        let mut folder = std::ffi::OsString::from("--work-tree=");
        folder.push(for_git(&work.0));
        c.env("GIT_INDEX_FILE", for_git(&index.0))
            .arg(folder)
            .args(["checkout-index", "-f", "-q", "-z", "--stdin"]);
        run_with_input(c, &super::copy::ended(paths))?;
        let files: Result<Vec<PathBuf>, Fault> = paths
            .iter()
            .map(|path| Ok(work.0.join(on_disk(path)?)))
            .collect();
        let ids = self.hash(&files?, true)?;
        Ok(paths.iter().cloned().zip(ids).collect())
    }

    /// The files to write and to delete, between two states of the folder.
    fn steps(&self, kept: &str, written: &str) -> Result<Vec<Move>, Fault> {
        // Another project is a folder: VYRON writes nothing of it.
        let file = |e: Option<Entry>| e.filter(|e| e.mode != Mode::Submodule);
        let moves = self.moves(kept, written)?.into_iter();
        Ok(moves
            .map(|(path, (before, after))| Move {
                path,
                before: file(before),
                after: file(after),
            })
            .filter(|step| step.before.is_some() || step.after.is_some())
            .collect())
    }

    /// Makes the files to write, whole, beside the folder: each has the
    /// number of its step.
    fn ready(&self, steps: &[Move], needed: impl Fn(usize) -> bool) -> Result<(), Fault> {
        let folder = self.git_dir().join(ARRIVING);
        delete_folder(&folder)?;
        std::fs::create_dir(&folder)?;
        let files: Vec<(Entry, PathBuf)> = steps
            .iter()
            .enumerate()
            .filter(|(n, _)| needed(*n))
            .filter_map(|(n, step)| Some((step.after.clone()?, folder.join(n.to_string()))))
            .collect();
        let links = self.disk()?.links;
        self.bring_out(&files, true, |_| links)
    }

    /// Writes contents of Git in files, to the byte. `sure`: waits for the
    /// disk. `links`: whether a link is made as one.
    fn bring_out(
        &self,
        files: &[(Entry, PathBuf)],
        sure: bool,
        links: impl Fn(&Entry) -> bool,
    ) -> Result<(), Fault> {
        if files.is_empty() {
            return Ok(());
        }
        let mut c = self.git();
        c.args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().map_err(|e| Fault::NoGit(e.to_string()))?;
        let done = match (child.stdin.take(), child.stdout.take()) {
            (Some(mut ask), Some(answer)) => {
                let mut answer = BufReader::new(answer);
                files.iter().try_for_each(|(entry, to)| {
                    // One at a time: neither waits for the other.
                    ask.write_all(format!("{}\n", entry.id).as_bytes())?;
                    ask.flush()?;
                    bring_one(&mut answer, entry, to, sure, links(entry))
                })
            }
            _ => Err(Fault::Gone),
        };
        if done.is_err() {
            let _ = child.kill();
        }
        let _ = child.wait();
        done
    }

    /// Writes down what is about to be done, then moves the branch. The index
    /// is held. If it cannot be, nothing was changed. `loose`: the work just put aside, when
    /// it is to be nowhere else.
    fn begin(&mut self, taking: Taking, loose: Option<Loose>) -> Result<(), Fault> {
        let last = self.meta.settling.iter().chain(&taking.then);
        let trees = last.map(|s| s.result.as_str()).chain([&*taking.result]);
        let trees: BTreeSet<&str> = trees.collect();
        self.keep_left(&taking.written, trees, taking.aside)?;
        let old = self.meta.clone();
        self.meta.taking = Some(taking.clone());
        self.meta.loose.retain(|one| one.aside != taking.aside);
        self.meta.loose.extend(loose);
        if let Err(fault) = self.save() {
            self.meta = old;
            return Err(fault);
        }
        self.step()
            .map_err(|_| Fault::Halfway(Halfway::Unfinished))?;
        let Err(fault) = self.turn(&taking) else {
            return Ok(());
        };
        match self.standing(&taking) {
            // It is done all the same.
            Ok(Standing::After) => Ok(()),
            Ok(standing) => {
                let new = std::mem::replace(&mut self.meta, old);
                if self.save().is_err() {
                    // Still written there: it must not be forgotten here.
                    self.meta = new;
                    return Err(Fault::Halfway(Halfway::Unfinished));
                }
                let _ = delete_folder(&self.git_dir().join(ARRIVING));
                if !self.meta.loose.iter().any(|l| l.aside == taking.aside) {
                    self.forget_number(taking.aside);
                }
                Err(match standing {
                    Standing::Moved => Fault::Changed,
                    _ => fault,
                })
            }
            Err(_) => Err(Fault::Halfway(Halfway::Unfinished)),
        }
    }

    /// Has a name lead to these trees, in place of those before.
    fn keep_left<'a>(
        &self,
        written: &str,
        trees: impl IntoIterator<Item = &'a str>,
        aside: u32,
    ) -> Result<(), Fault> {
        let parents: Result<Vec<String>, Fault> =
            trees.into_iter().map(|tree| self.keep(tree, &[])).collect();
        let commit = self.keep(written, &parents?)?;
        self.secure(&[&commit], &[&aside_ref(aside)])?;
        self.ask(&["update-ref", LEFT, &commit])?;
        self.secure_names(&[LEFT])
    }

    /// Whether the last taking in was cut short, and what can be done.
    pub fn halfway(&self) -> Option<Halfway> {
        let taking = self.meta.taking.as_ref()?;
        Some(match self.standing(taking) {
            Ok(Standing::Moved) => Halfway::Moved,
            _ => Halfway::Unfinished,
        })
    }

    /// Ends what was cut short. Returns the files written or deleted by this
    /// taking in; none when nothing was cut.
    pub fn finish_taking(&mut self) -> Result<Vec<PathBuf>, Fault> {
        if self.meta.taking.is_none() {
            return Ok(Vec::new());
        }
        self.end_taking(None, None, &mut |_| true)
            .map(|ended| ended.files)
    }

    /// Goes from the journal to the end. `torn`: the conflicts, when they
    /// were just worked out, and the files are ready. `lock`: that of the
    /// index, when it is held already.
    fn end_taking(
        &mut self,
        torn: Option<Vec<Torn>>,
        lock: Option<IndexLock>,
        on: OnProgress,
    ) -> Result<Ended, Fault> {
        match self.try_end(torn, lock, on) {
            Ok(done) => Ok(done),
            Err(fault @ Fault::Halfway(_)) => Err(fault),
            // The journal stays: whatever it was, it can be tried again.
            Err(_) => Err(self.still_halfway()),
        }
    }

    /// What is told when it is not ended.
    fn still_halfway(&self) -> Fault {
        Fault::Halfway(self.halfway().unwrap_or(Halfway::Unfinished))
    }

    fn try_end(
        &mut self,
        torn: Option<Vec<Torn>>,
        lock: Option<IndexLock>,
        on: OnProgress,
    ) -> Result<Ended, Fault> {
        let Some(taking) = self.meta.taking.clone() else {
            return Err(Fault::Nothing);
        };
        self.sweep_locks();
        let lock = match lock {
            Some(lock) => lock,
            None => self.lock_index()?,
        };
        match self.standing(&taking)? {
            // Some files can be old: a commit made then would put them back
            // over those of the others.
            Standing::Moved => return Err(Fault::Halfway(Halfway::Moved)),
            Standing::Before => self.turn(&taking)?,
            Standing::After => {}
        }
        self.step()?;
        self.follow(&taking)?;
        let steps = self.steps(&aside_ref(taking.aside), &taking.written)?;
        let left = self.write_files(&steps, torn.is_some(), on)?;
        let to_download = self.to_download(&steps, &left);
        let index = self.write_index(&taking, torn, &left, lock)?;
        self.step()?;
        if index.result != taking.result {
            // With what another program wrote meanwhile.
            let trees = [&*taking.result, &*index.result];
            self.keep_left(&taking.written, trees, taking.aside)?;
        }
        let mut meta = self.meta.clone();
        meta.taking = None;
        meta.branch.clone_from(&taking.to_branch);
        let uncovered = index.uncovered.iter();
        meta.unticked.extend(uncovered.map(|path| spelled(path)));
        let asked = meta.parts.clone();
        if let (Some(parts), Some(then)) = (&mut meta.parts, taking.asked) {
            // Undone, it is as it was asked for then: what others deleted was
            // let go of, and can be there again, or be one the person deleted.
            *parts = then;
        } else if let Some(parts) = &mut meta.parts {
            let stays: HashSet<&Vec<u8>> = left.iter().collect();
            let came = steps.iter().filter(|s| s.after.is_some());
            let came = came.map(|s| &s.path).filter(|path| !stays.contains(path));
            let torn: Vec<Vec<u8>> = index
                .clashes
                .iter()
                .filter_map(|clash| to_git(&clash.path))
                .collect();
            let (to, result) = (self.tree(&taking.to)?, self.tree(&index.result)?);
            Copy::parts_after(parts, came.chain(&torn), &to, &result);
        }
        if let Some(target) = taking.target {
            // It is here again, unless some of it found no place.
            let is_loose = meta.loose.iter().any(|l| l.aside == target);
            if left.is_empty() && index.whole {
                meta.loose.retain(|l| l.aside != target);
            } else if !is_loose {
                meta.loose.push(Loose {
                    aside: target,
                    against: taking.to_base,
                });
            }
            meta.settling = taking.then;
        } else {
            let is_loose = meta.loose.iter().any(|l| l.aside == taking.aside);
            let alone = is_loose || taking.apart;
            if taking.apart && !is_loose {
                // It may hold what was published on the branch now gone, and
                // is nowhere else.
                meta.loose.push(Loose {
                    aside: taking.aside,
                    against: taking.to.clone(),
                });
            }
            meta.settling = Some(Settling {
                aside: taking.aside,
                was: taking.was,
                base: taking.base,
                branch: taking.branch,
                at: taking.to,
                result: index.result,
                forth: false,
                sides: taking.sides,
                aside_alone: alone,
                // What another program wrote is of nobody else.
                alone: !left.is_empty(),
                asked,
            });
        }
        let old = std::mem::replace(&mut self.meta, meta);
        if let Err(fault) = self.save() {
            self.meta = old;
            return Err(fault);
        }
        self.sweep_taking();
        // What was made sure of on the way is there twice.
        let _ = self.ask(&["prune-packed", "-q"]);
        let stays: HashSet<&Vec<u8>> = left.iter().collect();
        let done = steps.iter().filter(|s| !stays.contains(&s.path));
        Ok(Ended {
            files: done.map(|s| told(&s.path)).collect(),
            clashes: index.clashes,
            left,
            to_download,
        })
    }

    /// Takes away what is of no use once nothing is being brought in.
    pub(super) fn sweep_taking(&self) {
        let git = self.git_dir();
        self.free_index();
        let _ = delete_folder(&git.join(ARRIVING));
        let _ = std::fs::remove_file(git.join(ARRIVING_INDEX));
        let _ = std::fs::remove_file(git.join(format!("{ARRIVING_INDEX}.lock")));
        let _ = self.ground.forget(ONLINE);
        if self.meta.settling.is_none() {
            let _ = self.ground.forget(LEFT);
        }
        self.sweep_store();
    }

    /// The commit a branch of the copy is at, if it is there.
    fn local(&self, branch: &str) -> Result<Option<String>, Fault> {
        let name = format!("refs/heads/{branch}");
        if let Some(at) = self.ground.at(&name) {
            return Ok(Some(at));
        }
        if self.ground.lacks_name(&name) {
            return Ok(None);
        }
        let locals = self.locals()?;
        Ok(locals.into_iter().find(|(n, _)| n == branch).map(|l| l.1))
    }

    /// Where the branch is, between before and after.
    fn standing(&self, taking: &Taking) -> Result<Standing, Fault> {
        let on = self.on();
        let at = self.local(&taking.branch)?;
        let was = at.as_ref() == Some(&taking.was);
        if taking.branch == taking.to_branch {
            return Ok(match at {
                _ if on != taking.branch => Standing::Moved,
                Some(at) if at == taking.to => Standing::After,
                _ if was => Standing::Before,
                _ => Standing::Moved,
            });
        }
        let to = self.local(&taking.to_branch)?;
        Ok(match to {
            Some(to)
                if to == taking.to && (on == taking.to_branch || on == taking.branch && was) =>
            {
                Standing::After
            }
            None if on == taking.branch && was => Standing::Before,
            _ => Standing::Moved,
        })
    }

    /// Moves the branch and what it is compared to, all or nothing.
    fn turn(&self, taking: &Taking) -> Result<(), Fault> {
        let base = self.line(&["rev-parse", "--verify", BASE])?;
        if base != taking.base && base != taking.to_base {
            return Err(Fault::Changed);
        }
        let here = format!("refs/heads/{}", taking.to_branch);
        let there = format!("refs/remotes/origin/{}", taking.to_branch);
        let (to, to_base) = (&taking.to, &taking.to_base);
        let first = if taking.branch == taking.to_branch {
            format!("update {here} {to} {}", taking.was)
        } else {
            format!("create {here} {to}")
        };
        let text = format!("{first}\nupdate {BASE} {to_base} {base}\nupdate {there} {to_base}\n");
        let mut c = self.git();
        c.args(["update-ref", "--stdin"]);
        run_with_input(c, text.as_bytes())?;
        Ok(())
    }

    /// The rest of what [`Copy::turn`] began. Done again, it is the same.
    fn follow(&self, taking: &Taking) -> Result<(), Fault> {
        // A stop in the middle can have moved one and not the others.
        let there = format!("refs/remotes/origin/{}", taking.to_branch);
        self.ground.point(BASE, &taking.to_base)?;
        self.ground.point(&there, &taking.to_base)?;
        let here = format!("refs/heads/{}", taking.to_branch);
        self.secure_names(&[BASE, &here])?;
        if taking.branch == taking.to_branch {
            // The one that was cut may have named the other branch.
            return match taking.target {
                Some(_) => self.set_branch(&taking.to_branch),
                None => Ok(()),
            };
        }
        self.ask(&["symbolic-ref", "HEAD", &here])?;
        self.secure_names(&["HEAD"])?;
        self.step()?;
        // The work of the old branch is aside; a commit made on it since then
        // keeps it.
        if self.local(&taking.branch)?.as_ref() == Some(&taking.was) {
            let old = format!("refs/heads/{}", taking.branch);
            self.ask(&["update-ref", "-d", &old, &taking.was])?;
        }
        self.step()?;
        let old = format!("refs/remotes/origin/{}", taking.branch);
        let _ = self.ground.forget(&old);
        self.set_branch(&taking.to_branch)?;
        self.step()
    }

    /// Writes and deletes the files. Returns those that another program wrote
    /// since: they stay as they are. `ready`: the files to write are there.
    fn write_files(
        &self,
        steps: &[Move],
        ready: bool,
        on: OnProgress,
    ) -> Result<Vec<Vec<u8>>, Fault> {
        let disk = self.disk()?;
        let root = self.folder();
        let arriving = self.git_dir().join(ARRIVING);
        let mut listed = Listed::new(self.names()?);
        let paths: Vec<Vec<u8>> = steps.iter().map(|s| s.path.clone()).collect();
        let seen = self.scan_for(steps, &paths, &mut listed)?;
        let (gone, coming): (Vec<usize>, Vec<usize>) =
            (0..steps.len()).partition(|n| steps[*n].after.is_none());
        if !ready {
            let done = |n: usize| disk.is_as(&seen[n], steps[n].after.as_ref());
            self.ready(steps, |n| !done(n))?;
        }
        let mut left = Vec::new();
        let total = steps.len().max(1);
        // Those deleted first: a file can take the place of a folder.
        for (done, n) in gone.into_iter().chain(coming).enumerate() {
            // It is told, and not asked: halfway is the one place to not
            // stop at.
            let percent = u8::try_from(done * 100 / total).ok();
            on(Progress {
                step: Step::Writing,
                percent,
                received: None,
            });
            let step = &steps[n];
            let again;
            let mut now = &seen[n];
            if !self.is_still(&step.path, now)? {
                // The names on the disk change as this goes on.
                listed.folders.clear();
                again = self.scan_for(std::slice::from_ref(step), &paths[n..=n], &mut listed)?;
                let Some(first) = again.first() else {
                    return Err(Fault::Gone);
                };
                now = first;
            }
            let place = root.join(on_disk(&step.path)?);
            // A file to delete whose place a folder has is gone: after a stop,
            // the files that take its place can be there.
            let gone = step.after.is_none() && matches!(now, Seen::Taken);
            if gone || disk.is_as(now, step.after.as_ref()) {
                if step.after.is_none() {
                    self.leave_empty(&step.path)?;
                }
                continue;
            }
            let as_before = disk.is_as(now, step.before.as_ref())
                || step.before.is_none() && matches!(now, Seen::Taken) && empty(&place)?
                || matches!(now, Seen::Nothing) && self.has_left(step)?;
            if !as_before {
                left.push(step.path.clone());
                continue;
            }
            let large = match (now, &step.before) {
                (Seen::There(..), Some(before)) => self.whole_at(before, &place)?,
                _ => None,
            };
            if step.after.is_none() {
                match &large {
                    Some(pointer) => self.keep_large_apart(&place, pointer)?,
                    None => remove(&place)?,
                }
                self.step()?;
                self.leave_empty(&step.path)?;
            } else if self.way(&step.path)? {
                let from = arriving.join(n.to_string());
                if let Some(pointer) = &large {
                    self.keep_large(&place, pointer)?;
                    self.step()?;
                }
                if step.before.is_some() {
                    rename(&from, &place)?;
                } else if !put_new(&from, &place)? {
                    left.push(step.path.clone());
                    continue;
                }
            } else {
                left.push(step.path.clone());
                continue;
            }
            self.step()?;
        }
        self.put_back_kept(steps, &left)?;
        self.settle_names(steps);
        Ok(left)
    }

    /// Has the disk hold the new names before the journal goes: not every
    /// system keeps the order.
    fn settle_names(&self, steps: &[Move]) {
        if cfg!(unix) {
            let mut folders: BTreeSet<&[u8]> = BTreeSet::from([&b""[..]]);
            folders.extend(steps.iter().flat_map(|step| above(&step.path)));
            for folder in folders {
                // Some are gone with their files.
                let folder = from_git(folder).unwrap_or_default();
                if let Ok(folder) = File::open(self.folder().join(folder)) {
                    let _ = folder.sync_all();
                }
            }
        }
    }

    /// What is on the disk for each step. To delete a file, its whole name
    /// must be the one on the disk: the same with another case is the new
    /// file. To write one, its folder can be the old one.
    fn scan_for(
        &self,
        steps: &[Move],
        paths: &[Vec<u8>],
        listed: &mut Listed,
    ) -> Result<Vec<Seen>, Fault> {
        let whole: Vec<bool> = steps.iter().map(|s| s.after.is_none()).collect();
        // What it is to be counts first: then it is done.
        let versions = steps.iter().map(|step| {
            let both = step.after.iter().chain(&step.before);
            let both = both.map(|e| e.id.clone());
            (step.path.clone(), Contents::of_project(both))
        });
        let versions: Versions = versions.collect();
        self.scan_with(paths, |n| whole[n], listed, false, &versions)
    }

    /// What is at `paths`, by the bytes. `keep`: Git keeps them.
    fn scan(&self, paths: &[Vec<u8>], keep: bool) -> Result<Vec<Seen>, Fault> {
        let mut listed = Listed::new(self.names()?);
        let versions = self.versions_of(paths)?;
        self.scan_with(paths, |_| true, &mut listed, keep, &versions)
    }

    fn scan_with(
        &self,
        paths: &[Vec<u8>],
        whole: impl Fn(usize) -> bool,
        listed: &mut Listed,
        keep: bool,
        versions: &Versions,
    ) -> Result<Vec<Seen>, Fault> {
        let root = self.folder();
        let ids = versions.values().flat_map(Contents::all);
        let pointers = self.pointers(ids.map(String::as_str))?;
        let apart = if keep {
            self.too_large(paths, versions)?
        } else {
            HashSet::new()
        };
        let mut seen = Vec::with_capacity(paths.len());
        let (mut files, mut places) = (Vec::new(), Vec::new());
        for (n, path) in paths.iter().enumerate() {
            let place = root.join(on_disk(path)?);
            let Some(meta) = self.stand(path, whole(n), listed)? else {
                // To write one, a file that differs by the case is in the way.
                let other = !whole(n) && self.stand_any(path)?;
                seen.push(if other { Seen::Taken } else { Seen::Nothing });
                continue;
            };
            let mode = mode_of(&meta);
            if mode == Mode::Link {
                let id = self.hash_link(&place, keep)?;
                seen.push(Seen::There(Entry { mode, id }, Stamp::of(&meta)));
            } else if let Some(held) = match versions.get(path) {
                Some(known) => self.held_as_large(&place, &meta, known, &pointers)?,
                None => None,
            } {
                // Not one byte of it goes in Git.
                let stamp = Stamp::of(&meta);
                seen.push(match held {
                    Held::Whole(id) => Seen::There(Entry { mode, id }, stamp),
                    Held::Own => Seen::Own(stamp),
                });
            } else if apart.contains(path) {
                seen.push(Seen::Own(Stamp::of(&meta)));
            } else if meta.is_file() {
                // Its content is read after the date: a change meanwhile
                // shows.
                files.push(place);
                places.push(n);
                let id = String::new();
                seen.push(Seen::There(Entry { mode, id }, Stamp::of(&meta)));
            } else {
                seen.push(Seen::Taken);
            }
        }
        for (n, id) in places.into_iter().zip(self.hash(&files, keep)?) {
            if let Seen::There(entry, _) = &mut seen[n] {
                entry.id = id;
            }
        }
        Ok(seen)
    }

    /// Whether what was seen at a path is still there, by its size and date.
    fn is_still(&self, path: &[u8], seen: &Seen) -> Result<bool, Fault> {
        let mut any = Listed {
            needed: false,
            folders: HashMap::new(),
        };
        let now = self.stand(path, false, &mut any)?;
        Ok(match (seen, now) {
            (Seen::There(_, stamp) | Seen::Own(stamp), Some(meta)) => Stamp::of(&meta) == *stamp,
            (Seen::Nothing, None) => true,
            _ => false,
        })
    }

    /// What is at a path under that very name, no link being followed on the
    /// way. `whole`: the names of its folders count too.
    pub(super) fn stand(
        &self,
        path: &[u8],
        whole: bool,
        listed: &mut Listed,
    ) -> Result<Option<Metadata>, Fault> {
        // Windows would answer for something else, a device or the file of a
        // shorter name, or refuse the question: such a name never comes here.
        let odd = |name: &[u8]| odd_on_windows(&String::from_utf8_lossy(name));
        if cfg!(windows) && path.split(|b| *b == b'/').any(odd) {
            return Ok(None);
        }
        let root = self.folder();
        for folder in above(path) {
            let folder = root.join(on_disk(folder)?);
            match std::fs::symlink_metadata(&folder) {
                Ok(meta) if meta.is_dir() && (!whole || listed.has(&folder)) => {}
                Ok(_) => return Ok(None),
                Err(e) if is_absent(&e) => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        }
        let place = root.join(on_disk(path)?);
        match std::fs::symlink_metadata(&place) {
            Ok(meta) => Ok(listed.has(&place).then_some(meta)),
            Err(e) if is_absent(&e) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Whether anything answers to that name, whatever its case.
    fn stand_any(&self, path: &[u8]) -> Result<bool, Fault> {
        let mut any = Listed {
            needed: false,
            folders: HashMap::new(),
        };
        Ok(self.stand(path, false, &mut any)?.is_some())
    }

    /// Makes the folders above a path. False when something else is there, a
    /// link included: it could lead out of the project.
    fn way(&self, path: &[u8]) -> Result<bool, Fault> {
        let root = self.folder();
        for folder in above(path) {
            let folder = root.join(on_disk(folder)?);
            match std::fs::symlink_metadata(&folder) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => return Ok(false),
                Err(e) if is_absent(&e) => std::fs::create_dir(&folder)?,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(true)
    }

    /// Takes away the folders a deleted file leaves empty.
    fn leave_empty(&self, path: &[u8]) -> Result<(), Fault> {
        let root = self.folder();
        let folders: Vec<&[u8]> = above(path).collect();
        for (n, folder) in folders.iter().enumerate().rev() {
            // None of those above is a link.
            let mut way = folders[..=n].iter();
            let real = way.all(|f| {
                let place = on_disk(f).map(|f| std::fs::symlink_metadata(root.join(f)));
                matches!(place, Ok(Ok(meta)) if meta.is_dir())
            });
            if real && std::fs::remove_dir(root.join(on_disk(folder)?)).is_err() {
                break;
            }
        }
        Ok(())
    }

    /// Makes the index: that of the version brought in, with what the disk
    /// cannot tell by itself, and the conflicts.
    fn write_index(
        &self,
        taking: &Taking,
        torn: Option<Vec<Torn>>,
        left: &[Vec<u8>],
        lock: IndexLock,
    ) -> Result<Indexed, Fault> {
        let new = self.git_dir().join(ARRIVING_INDEX);
        let _ = std::fs::remove_file(&new);
        let _ = std::fs::remove_file(self.git_dir().join(format!("{ARRIVING_INDEX}.lock")));
        let to = taking.to.as_str();
        self.index_of(&new, to)?;
        // What has no place on this disk is not deleted.
        let mut absent = Vec::new();
        let is_in_it = self.tree(to)?;
        for (path, (was, is)) in self.moves(&taking.result, &taking.written)? {
            let file = was.is_some_and(|e| e.mode != Mode::Submodule);
            if file && is.is_none() && is_in_it.contains_key(&path) {
                absent.push(path);
            }
        }
        // Nor is one that something wrote where the version online is not here:
        // Git would stop at it to read that one. With its mark, it is told as
        // what nobody saw, and what it holds is looked at all the same.
        let known: HashSet<&Vec<u8>> = absent.iter().collect();
        let others = is_in_it.iter().filter(|(path, _)| !known.contains(path));
        let unread = self.unreadable(others)?;
        absent.extend(unread);
        if !absent.is_empty() {
            let args = ["update-index", "--skip-worktree", "-z", "--stdin"];
            self.on_index(&new, &args, &super::copy::ended(&absent))?;
        }
        // It would be read whole otherwise. It is only told later if it fails.
        let _ = self.mark_large(&new, &is_in_it);
        // It says no when a file is changed: only the dates matter.
        let _ = self.on_index(&new, &["update-index", "-q", "--refresh"], b"");
        // As Git would see it now, and as it is: where they differ, the disk
        // does not tell. A file taken out of the project and still there, one
        // added though ignored, a right to run, another project.
        let changes = self.changed_in(Some(&new))?;
        let seen = self.snapshot(&self.review_index().0, to, &plain(&changes).0)?;
        let mut uncovered = Vec::new();
        let (result, mut conflicts, torn, mut staged) = if let Some(target) = taking.target {
            // It has its own conflicts. A file another program wrote is only
            // told: Git tells of it as it is.
            let mut had = self.only_in_index(&aside_ref(target))?;
            let staged = had.remove(&0).unwrap_or_default();
            let torn = in_conflict(&had);
            (taking.result.clone(), Conflicts::new(), torn, staged)
        } else {
            // Those changed that Git was told to not look at stayed too.
            let aside = aside_ref(taking.aside);
            let hidden = self.hidden_in(&aside)?;
            let mut stayed = left.to_vec();
            if !hidden.is_empty() {
                let moved = self.moves(&format!("{aside}^"), &taking.result)?;
                let moved = hidden.into_keys().filter(|p| moved.contains_key(p));
                stayed.extend(moved.filter(|p| !left.contains(p)));
            }
            let (result, conflicts) = self.left_alone(taking, &seen, &stayed)?;
            let torn = match torn {
                Some(torn) => torn,
                None => self.torn(taking)?,
            };
            (result, conflicts, torn, Tree::new())
        };
        for one in torn {
            conflicts.entry(one.path).or_insert((one.kind, one.stages));
        }
        let mut lines = Vec::new();
        let nothing = "0".repeat(to.len());
        let remove = |path: &[u8], lines: &mut Vec<u8>| {
            lines.extend(format!("0 {nothing} 0\t").as_bytes());
            lines.extend(path);
            lines.push(0);
        };
        let had = self.index()?;
        let comes = taking.target.is_none();
        let mut covered = Edits::new();
        for (path, (was, is)) in self.moves(&seen, &result)? {
            let as_it_is = taking.target.is_some() && left.contains(&path);
            if conflicts.contains_key(&path) || as_it_is {
                continue;
            }
            let known = is_in_it.contains_key(&path);
            match is {
                // A file of the person that Git did not follow yet, and
                // ignores from now on: it is not forced in. What was in the
                // index stays there, also when this is done again.
                Some(_) if comes && was.is_none() && !known && !had.contains_key(&path) => {
                    covered.insert(path, None);
                }
                Some(entry) => entry.write(0, &path, &mut lines),
                None => {
                    remove(&path, &mut lines);
                    if !known && !left.contains(&path) {
                        uncovered.push(path);
                    }
                }
            }
        }
        let result = if covered.is_empty() {
            result
        } else {
            self.tree_with(Some(&result), &covered)?
        };
        for (path, (_, stages)) in &conflicts {
            remove(path, &mut lines);
            for (stage, entry) in (1..).zip(stages) {
                if let Some(entry) = entry {
                    entry.write(stage, path, &mut lines);
                }
            }
        }
        // What was only staged is so again: nothing else holds it.
        let mut whole = true;
        if !staged.is_empty() {
            let project = self.tree(&result)?;
            staged.retain(|path, _| {
                // The index would lose one of a file and a folder that have
                // the same name.
                let room = !conflicts.contains_key(path) && !clashes_with(path, &project);
                whole &= room;
                room
            });
            for (path, entry) in &staged {
                entry.write(0, path, &mut lines);
            }
        }
        if !lines.is_empty() {
            self.on_index(&new, &["update-index", "-z", "--index-info"], &lines)?;
            let _ = self.on_index(&new, &["update-index", "-q", "--refresh"], b"");
        }
        let marked = aside_ref(taking.target.unwrap_or(taking.aside));
        self.mark_again(&new, &marked, |path| {
            !conflicts.contains_key(path) && !left.contains(path)
        })?;
        self.step()?;
        // A command can move the branch without the index: this one would
        // then tell of its work as of a change that takes it back.
        if self.standing(taking)? != Standing::After {
            return Err(Fault::Halfway(Halfway::Moved));
        }
        lock.put(&new)?;
        let clashes = conflicts
            .into_iter()
            .map(|(path, (kind, _))| Clash {
                path: told(&path),
                kind,
            })
            .collect();
        Ok(Indexed {
            result,
            clashes,
            whole,
            uncovered,
        })
    }

    /// The conflicts of a taking in, worked out again after a stop.
    fn torn(&self, taking: &Taking) -> Result<Vec<Torn>, Fault> {
        let aside = aside_ref(taking.aside);
        let mine = self.line(&["rev-parse", "--verify", &format!("{aside}^^{{tree}}")])?;
        let tree = self.tree(&mine)?;
        let mut strays = self.tree(&aside)?;
        strays.retain(|path, _| !tree.contains_key(path));
        let three = Three {
            before: &taking.before,
            mine: &mine,
            tree: &tree,
            online: &taking.online,
            strays: &strays,
        };
        let weighed = self.weigh(&three, &taking.sides, self.names()?, &mut |_| true)?;
        Ok(weighed.torn)
    }

    /// The files another program wrote meanwhile: what the project is with
    /// them, and the conflicts they make with what was to be written.
    fn left_alone(
        &self,
        taking: &Taking,
        seen: &str,
        left: &[Vec<u8>],
    ) -> Result<(String, Conflicts), Fault> {
        let mut conflicts = Conflicts::new();
        if left.is_empty() {
            return Ok((taking.result.clone(), conflicts));
        }
        let (seen, result) = (self.tree(seen)?, self.tree(&taking.result)?);
        let (before, online) = (self.tree(&taking.before)?, self.tree(&taking.online)?);
        let mut edits = Edits::new();
        for (path, bytes) in left.iter().zip(self.scan(left, true)?) {
            if let Seen::Own(_) = bytes {
                // It is told as a change that cannot be published.
                continue;
            }
            let mine = match (seen.get(path), bytes) {
                // Git may ignore it: then it has not seen it.
                (known, Seen::There(bytes, _)) => Some(known.cloned().unwrap_or(bytes)),
                _ => None,
            };
            if mine.is_some() && mine.as_ref() == result.get(path) {
                // The same content, written otherwise.
                continue;
            }
            edits.insert(path.clone(), mine.clone());
            let stages = [before.get(path).cloned(), mine, online.get(path).cloned()];
            let kind = match &stages {
                [_, None, None] => continue,
                [_, None, _] => ClashKind::DeletedHere,
                [Some(_), _, None] => ClashKind::DeletedOnline,
                _ => ClashKind::Whole,
            };
            conflicts.insert(path.clone(), (kind, stages));
        }
        let result = self.tree_with(Some(&taking.result), &edits)?;
        Ok((result, conflicts))
    }

    /// What the index of the person has, its conflicts apart.
    pub(super) fn index(&self) -> Result<Tree, Fault> {
        let out = self.ask(&LISTING)?;
        Ok(read_marks(&out)
            .filter(|(_, stage, ..)| *stage == 0)
            .map(|(_, _, path, entry)| (path.to_vec(), entry))
            .collect())
    }

    /// The paths of the project that this disk could not hold. A command can
    /// mark a file the same way while it is there: it counts as any other.
    fn absent(&self) -> Result<HashSet<Vec<u8>>, Fault> {
        if self.is_light() {
            return self.not_there();
        }
        let out = self.ask(&LISTING)?;
        let mut listed = Listed::new(self.names()?);
        let mut absent = HashSet::new();
        for (_, _, path, _) in read_marks(&out).filter(|(tag, ..)| is_skipped(*tag)) {
            // A name this system cannot even give is not there.
            if from_git(path).is_none() || self.stand(path, true, &mut listed)?.is_none() {
                absent.insert(path.to_vec());
            }
        }
        Ok(absent)
    }

    /// Every file of a commit or of a tree.
    pub(super) fn tree(&self, tree: &str) -> Result<Tree, Fault> {
        let out = self.ask(&["ls-tree", "-r", "-z", tree])?;
        let entries = read_tree(&out).map(|(path, entry)| (path.to_vec(), entry));
        Ok(entries.collect())
    }

    /// Where two commits, or trees, differ.
    pub(super) fn moves(&self, from: &str, to: &str) -> Result<Moves, Fault> {
        let raw = self.ask(&["diff-tree", "-r", "-z", "--raw", "--no-renames", from, to])?;
        let mut fields = raw.split(|b| *b == 0);
        let mut moves = Moves::new();
        while let (Some(head), Some(path)) = (fields.next(), fields.next()) {
            // `:100644 100755 <hash> <hash> M`
            let head = String::from_utf8_lossy(head);
            let head: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
            let [was, is, before, after, _] = head[..] else {
                continue;
            };
            let entry = |mode: &str, id: &str| {
                let id = id.to_owned();
                Mode::read(mode).map(|mode| Entry { mode, id })
            };
            moves.insert(path.to_vec(), (entry(was, before), entry(is, after)));
        }
        Ok(moves)
    }

    /// The tree `from`, or an empty one, with some of its paths changed.
    /// Those that go leave first. The caller looked that no file has the name
    /// of a folder: Git would keep one of the two. An id is that of a tree, a
    /// commit being told by a name.
    pub(super) fn tree_with(&self, from: Option<&str>, edits: &Edits) -> Result<String, Fault> {
        if let Some(from) = from.filter(|from| edits.is_empty() && is_commit(from)) {
            return Ok(from.to_owned());
        }
        let index = self.review_index();
        let mut lines = Vec::new();
        match from {
            // All at once: this index is made of names anyway.
            Some(from) if self.is_light() => lines = self.ask(&["ls-tree", "-r", "-z", from])?,
            Some(from) => self.index_of(&index.0, from)?,
            None => {}
        }
        let mut later = Vec::new();
        let nothing = "0".repeat(self.zeros()?);
        for (path, entry) in edits {
            match entry {
                Some(entry) => entry.write(0, path, &mut later),
                None => {
                    lines.extend(format!("0 {nothing} 0\t").as_bytes());
                    lines.extend(path);
                    lines.push(0);
                }
            }
        }
        lines.extend(later);
        self.on_index(&index.0, &["update-index", "-z", "--index-info"], &lines)?;
        self.id(self.tree_of(&index.0)?.as_bytes())
    }

    /// How long the names of Git are here.
    fn zeros(&self) -> Result<usize, Fault> {
        Ok(self.line(&["rev-parse", "--verify", BASE])?.len())
    }

    /// The name Git gave to what it was asked to make.
    fn id(&self, out: &[u8]) -> Result<String, Fault> {
        let id = String::from_utf8_lossy(out).trim().to_owned();
        if is_commit(&id) {
            Ok(id)
        } else {
            Err(Fault::Git(id))
        }
    }

    /// The names Git gives to the bytes of some files, whatever the rules
    /// say. `keep`: it keeps them too.
    pub(super) fn hash(&self, files: &[PathBuf], keep: bool) -> Result<Vec<String>, Fault> {
        let asks = || {
            let mut c = self.git();
            c.args(["hash-object", "--no-filters"]);
            if keep {
                c.arg("-w");
            }
            c
        };
        // Git reads one name in each line, from the folder of the copy.
        let raw = |file: &Path| to_git(file.strip_prefix(self.dir()).ok()?);
        let mut input = Vec::new();
        let mut alone = false;
        for file in files {
            match raw(file).filter(|p| !p.contains(&b'\n')) {
                Some(path) => {
                    input.extend(path);
                    input.push(b'\n');
                }
                None => alone = true,
            }
        }
        if !alone {
            if files.is_empty() {
                return Ok(Vec::new());
            }
            let mut c = asks();
            c.arg("--stdin-paths");
            if let Ok(out) = run_with_input(c, &input) {
                let ids = String::from_utf8_lossy(&out.stdout);
                let ids: Vec<String> = ids.lines().map(str::to_owned).collect();
                if ids.len() == files.len() && ids.iter().all(|id| is_commit(id)) {
                    return Ok(ids);
                }
            }
        }
        // One of them stops all the others: each is asked apart.
        files
            .iter()
            .map(|file| {
                let mut c = asks();
                c.arg("--stdin").stdin(File::open(file)?);
                self.id(&run(c)?.stdout)
            })
            .collect()
    }

    /// The name of the content of a link: where it leads.
    pub(super) fn hash_link(&self, link: &Path, keep: bool) -> Result<String, Fault> {
        let to = std::fs::read_link(link)?;
        #[cfg(unix)]
        let to = std::os::unix::ffi::OsStrExt::as_bytes(to.as_os_str()).to_vec();
        #[cfg(not(unix))]
        let to = to.to_string_lossy().replace('\\', "/").into_bytes();
        let mut c = self.git();
        c.args(["hash-object", "--no-filters", "--stdin"]);
        if keep {
            c.arg("-w");
        }
        self.id(&run_with_input(c, &to)?.stdout)
    }

    pub(super) fn disk(&self) -> Result<Disk, Fault> {
        Ok(Disk {
            programs: self.tells_programs()?,
            links: self.ground.disk_does("core.symlinks", true)?,
        })
    }

    /// For the tests: the `n`th step from now fails, as if the computer had
    /// stopped there.
    #[doc(hidden)]
    pub fn cut_after(&mut self, n: u32) {
        self.cut.store(n, Ordering::Relaxed);
    }

    /// For the tests: how many Gits were started for this copy.
    #[doc(hidden)]
    pub fn gits(&self) -> u32 {
        self.ground.learned.counted()
    }

    /// Something was just done that a stop would leave so.
    pub(super) fn step(&self) -> Result<(), Fault> {
        match self.cut.load(Ordering::Relaxed) {
            0 => Ok(()),
            n => {
                self.cut.store(n - 1, Ordering::Relaxed);
                if n > 1 {
                    return Ok(());
                }
                Err(Fault::Git("cut by a test".into()))
            }
        }
    }
}

impl Aside {
    /// Refuses to write over a large file the person changed, or to delete it:
    /// nothing else has it.
    fn leaves_own(&self, steps: &[Move]) -> Result<(), Fault> {
        match steps.iter().find(|step| self.own.contains(&step.path)) {
            Some(step) => Err(Fault::Both(told(&step.path))),
            None => Ok(()),
        }
    }
}

impl Disk {
    /// Whether what is on the disk is what was to be there.
    fn is_as(self, seen: &Seen, entry: Option<&Entry>) -> bool {
        match (seen, entry) {
            (Seen::Nothing, None) => true,
            (Seen::There(now, _), Some(entry)) => {
                now.id == entry.id
                    && match (now.mode, entry.mode) {
                        (now, wanted) if now == wanted => true,
                        (now, wanted) if now.is_file() && wanted.is_file() => !self.programs,
                        (now, Mode::Link) => now.is_file() && !self.links,
                        _ => false,
                    }
            }
            _ => false,
        }
    }
}

impl Stamp {
    pub(super) fn of(meta: &Metadata) -> Stamp {
        #[cfg(unix)]
        let more = {
            use std::os::unix::fs::MetadataExt;
            (meta.ctime(), meta.ctime_nsec(), meta.ino())
        };
        #[cfg(not(unix))]
        let more = (0, 0, 0);
        Stamp {
            size: meta.len(),
            modified: meta.modified().ok(),
            more,
        }
    }
}

impl Stamp {
    /// Whether it is that of a file which only got another name.
    pub(super) fn is_moved(&self, from: &Stamp) -> bool {
        let same = |stamp: &Stamp| (stamp.size, stamp.modified, stamp.more.2);
        same(self) == same(from)
    }
}

impl Listed {
    pub(super) fn new(names: Names) -> Listed {
        Listed {
            needed: names.one_case,
            folders: HashMap::new(),
        }
    }

    /// Whether what is at `place` has that very name.
    fn has(&mut self, place: &Path) -> bool {
        if !self.needed {
            return true;
        }
        let (Some(folder), Some(name)) = (place.parent(), place.file_name()) else {
            return false;
        };
        let written = |name: &std::ffi::OsStr| {
            let name = name.to_string_lossy();
            crate::as_git_writes(&name).into_owned()
        };
        if !self.folders.contains_key(folder) {
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
            let names = entries.map(|e| written(&e.file_name())).collect();
            self.folders.insert(folder.to_path_buf(), names);
        }
        let names = self.folders.get(folder);
        names.is_some_and(|names| names.contains(&written(name)))
    }
}

/// Asks whether to go on, while nothing was changed.
fn go_on(on: OnProgress, step: Step) -> Result<(), Fault> {
    if on(Progress::of(step)) {
        Ok(())
    } else {
        Err(Fault::Cancelled)
    }
}

fn aside_ref(number: u32) -> String {
    format!("{ASIDE}/{number}")
}

/// Whether a file of a tree has the name of a folder above `path`, or is in a
/// folder of that name.
fn clashes_with(path: &[u8], tree: &Tree) -> bool {
    let mut under = path.to_vec();
    under.push(b'/');
    let holds = |(p, _): (&Vec<u8>, _)| p.starts_with(&under);
    let next = tree.range(under.clone()..).next();
    next.is_some_and(holds) || above(path).any(|f| tree.contains_key(f))
}

/// The conflicts, from what each stage of an index had.
fn in_conflict(stages: &BTreeMap<u8, Tree>) -> Vec<Torn> {
    let mut torn: BTreeMap<&Vec<u8>, [Option<Entry>; 3]> = BTreeMap::new();
    for (stage, tree) in stages {
        for (path, entry) in tree {
            let place = usize::from(*stage).wrapping_sub(1);
            if let Some(place) = torn.entry(path).or_default().get_mut(place) {
                *place = Some(entry.clone());
            }
        }
    }
    let one = |(path, stages): (&Vec<u8>, [Option<Entry>; 3])| Torn {
        path: path.clone(),
        // Found again when it is asked for.
        kind: ClashKind::Whole,
        stages,
    };
    torn.into_iter().map(one).collect()
}

/// A path to show.
pub(super) fn told(path: &[u8]) -> PathBuf {
    from_git(path).unwrap_or_else(|| String::from_utf8_lossy(path).into_owned().into())
}

/// A path of the project on the disk, relative to the opened folder.
pub(super) fn on_disk(path: &[u8]) -> Result<PathBuf, Fault> {
    from_git(path).ok_or_else(|| Fault::BadName(told(path)))
}

/// The folders above a path, the outermost first.
pub(super) fn above(path: &[u8]) -> impl Iterator<Item = &[u8]> {
    let ends = path.iter().enumerate().filter(|(_, b)| **b == b'/');
    ends.map(|(end, _)| &path[..end])
}

/// Whether a path is `folder`, or in it.
fn is_in(path: &[u8], folder: &[u8]) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(b"/"))
}

/// A path as a disk that ignores the case tells it from the others.
pub(super) fn folded(path: &[u8]) -> String {
    crate::as_git_writes(&String::from_utf8_lossy(path)).to_lowercase()
}

pub(super) fn is_absent(e: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// How a file differs.
fn change(was: Option<&Entry>, is: Option<&Entry>) -> Change {
    match (was, is) {
        (None, _) => Change::Added,
        (_, None) => Change::Deleted,
        (Some(a), Some(b)) if a.mode != b.mode && !(a.mode.is_file() && b.mode.is_file()) => {
            Change::TypeChanged
        }
        _ => Change::Modified,
    }
}

/// Where files that left went, among those that stay online: it is known by
/// their content, or by their name too when several have the same.
fn moved_to(theirs: &Moves, gone: Vec<&Vec<u8>>, stay: &HashSet<Vec<u8>>) -> Vec<PathBuf> {
    let mut new: HashMap<&str, Vec<&Vec<u8>>> = HashMap::new();
    for (path, (was, is)) in theirs {
        if let (None, Some(is), true) = (was, is, stay.contains(path)) {
            new.entry(&is.id).or_default().push(path);
        }
    }
    let name = |path: &[u8]| path.rsplit(|b| *b == b'/').next().map(<[u8]>::to_vec);
    let mut found = BTreeSet::new();
    for path in gone {
        let Some((Some(was), None)) = theirs.get(path) else {
            continue;
        };
        let alike = new.get(was.id.as_str()).map_or(&[][..], Vec::as_slice);
        let same_name = alike.iter().find(|p| name(p) == name(path));
        let alone = alike.first().filter(|_| alike.len() == 1);
        found.extend(same_name.or(alone).map(|p| told(p)));
    }
    found.into_iter().collect()
}

/// Changes the paths of a tree already read.
fn edit(tree: &mut Tree, edits: Edits) {
    for (path, entry) in edits {
        match entry {
            Some(entry) => tree.insert(path, entry),
            None => tree.remove(&path),
        };
    }
}

/// Those of the changes Git can keep, and the paths of the others: another
/// repository, or a name this system cannot give.
fn plain(changes: &[Changed]) -> (Vec<Changed>, Vec<Vec<u8>>) {
    let kept = |c: &&Changed| {
        !matches!(
            c.blocked,
            Some(Why::Repository | Why::Submodule | Why::Name)
        )
    };
    let (plain, other): (Vec<&Changed>, Vec<&Changed>) = changes.iter().partition(kept);
    (
        plain.into_iter().cloned().collect(),
        other.iter().filter_map(|c| to_git(&c.path)).collect(),
    )
}

/// Those of `coming` this disk cannot hold beside `here`, that is on it; and
/// whether one of them has a name it cannot write at all.
fn left_off<'a>(
    here: Vec<&'a [u8]>,
    coming: impl Iterator<Item = &'a [u8]>,
    names: Names,
) -> (HashSet<Vec<u8>>, bool) {
    let there: HashSet<&[u8]> = here.iter().copied().collect();
    let mut all = here;
    all.extend(coming.filter(|p| !there.contains(p)));
    let (off, odd) = not_written(&all, names);
    (off.into_iter().collect(), odd)
}

/// The files that only change the case of their name: the new one, the old.
fn same_but_case(moves: &Moves) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut gone: HashMap<String, Option<&Vec<u8>>> = HashMap::new();
    for (path, (_, is)) in moves {
        if is.is_none() {
            // Two that leave: it is not known which one it was.
            gone.entry(folded(path))
                .and_modify(|p| *p = None)
                .or_insert(Some(path));
        }
    }
    let mut pairs = Vec::new();
    for (path, (was, _)) in moves {
        if was.is_none()
            && let Some(Some(old)) = gone.remove(&folded(path))
        {
            pairs.push((path.clone(), old.clone()));
        }
    }
    pairs
}

/// Reads `git rev-list --format=%H%x1f%P%x1f%an%x1f%at%x1f%s`: the first of
/// `wanted` that `tip` follows, and the commits made since. None when there
/// is none.
fn since(out: &[u8], tip: &str, wanted: &[String]) -> Option<Found> {
    let text = String::from_utf8_lossy(out);
    let mut all: Vec<(&str, &str, Arrived)> = Vec::new();
    for line in text.lines() {
        // Each comes after a line `commit <hash>`.
        let fields: Vec<&str> = line.splitn(5, '\u{1f}').collect();
        let [id, parents, author, time, subject] = fields[..] else {
            continue;
        };
        let arrived = Arrived {
            author: author.to_owned(),
            time: time.parse().unwrap_or(0),
            subject: subject.to_owned(),
        };
        all.push((id, parents, arrived));
    }
    let parents: HashMap<&str, &str> = all.iter().map(|(id, p, _)| (*id, *p)).collect();
    if !parents.contains_key(tip) {
        // The branch was moved again since it was brought.
        return Some(Found::Unknown);
    }
    let up_to = |id: &str| {
        let mut found: HashSet<&str> = HashSet::new();
        let first = parents.get_key_value(id);
        let mut left: Vec<&str> = first.map(|(id, _)| *id).into_iter().collect();
        while let Some(id) = left.pop() {
            if found.insert(id)
                && let Some(parents) = parents.get(id)
            {
                left.extend(parents.split(' ').filter(|p| !p.is_empty()));
            }
        }
        found
    };
    let there = up_to(tip);
    let commit = wanted.iter().find(|id| there.contains(id.as_str()))?;
    let old = up_to(commit);
    let mut commits: Vec<Arrived> = all
        .iter()
        .filter(|(id, _, _)| there.contains(id) && !old.contains(id))
        .map(|(_, _, arrived)| arrived.clone())
        .collect();
    let more = commits.len().saturating_sub(MOST_COMMITS);
    commits.truncate(MOST_COMMITS);
    Some(Found::At {
        commit: commit.clone(),
        commits,
        more,
    })
}

/// Reads the first line of an answer of `git cat-file --batch`: the size of
/// the content that follows.
fn blob_size(answer: &mut impl BufRead) -> Result<u64, Fault> {
    // `<hash> blob <size>`, or `<hash> missing`.
    let mut head = String::new();
    answer.read_line(&mut head)?;
    let size = head.trim_end().rsplit_once(" blob ").map(|(_, size)| size);
    size.and_then(|s| s.parse().ok())
        .ok_or_else(|| Fault::Git(head.trim_end().to_owned()))
}

/// Reads one answer of `git cat-file --batch`, and writes it in a new file.
fn bring_one(
    answer: &mut impl BufRead,
    entry: &Entry,
    to: &Path,
    sure: bool,
    link: bool,
) -> Result<(), Fault> {
    let size = blob_size(answer)?;
    let mut content = answer.by_ref().take(size);
    if entry.mode == Mode::Link && link {
        let mut target = Vec::new();
        content.read_to_end(&mut target)?;
        make_link(&target, to)?;
    } else {
        let mut file = File::options().write(true).create_new(true).open(to)?;
        if std::io::copy(&mut content, &mut file)? != size {
            return Err(Fault::Gone);
        }
        #[cfg(unix)]
        if entry.mode == Mode::Executable {
            use std::os::unix::fs::PermissionsExt;
            // Those who can read it can run it, as Git does.
            let mode = file.metadata()?.permissions().mode();
            let mode = mode | (mode & 0o444) >> 2;
            file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        }
        if sure {
            file.sync_all()?;
        }
    }
    // The end of the answer.
    answer.read_exact(&mut [0])?;
    Ok(())
}

#[cfg(unix)]
fn make_link(target: &[u8], link: &Path) -> std::io::Result<()> {
    let target = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(target);
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn make_link(target: &[u8], link: &Path) -> std::io::Result<()> {
    // Where the person let Git make links, there are few to folders, that
    // Windows wants told apart: it is found out once it is in its place.
    let target = String::from_utf8_lossy(target).replace('/', "\\");
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(not(any(unix, windows)))]
fn make_link(_: &[u8], _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Deletes a file or a link.
fn remove(place: &Path) -> Result<(), Fault> {
    match std::fs::remove_file(place) {
        Err(e) if is_absent(&e) => Ok(()),
        // A link to a folder is a folder for Windows.
        Err(e) if cfg!(windows) => std::fs::remove_dir(place).map_err(|_| e.into()),
        done => Ok(done?),
    }
}

/// Takes away a folder that only holds folders. False, and nothing is lost,
/// when something is in it or when it is no folder.
fn empty(place: &Path) -> Result<bool, Fault> {
    if !std::fs::symlink_metadata(place).is_ok_and(|m| m.is_dir()) {
        return Ok(false);
    }
    let mut folders = vec![place.to_path_buf()];
    let mut next = 0;
    while let Some(folder) = folders.get(next).cloned() {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                return Ok(false);
            }
            folders.push(entry.path());
        }
        next += 1;
    }
    // Those inside first; none goes if something came in it meanwhile.
    Ok(folders.iter().rev().all(|f| std::fs::remove_dir(f).is_ok()))
}

/// Puts a file where there is none. False when there is one now: it stays.
fn put_new(from: &Path, place: &Path) -> Result<bool, Fault> {
    let is_file = std::fs::symlink_metadata(from)?.is_file();
    if is_file {
        // Unlike a renaming, it never replaces.
        match std::fs::hard_link(from, place) {
            Ok(()) => return Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
            // Not every disk can.
            Err(_) => {}
        }
    }
    if std::fs::symlink_metadata(place).is_ok() {
        return Ok(false);
    }
    rename(from, place)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::super::address::Address;
    use super::*;

    /// A host and a copy of it, where the disk does what `names` says.
    struct Bench {
        dir: PathBuf,
        copy: Option<Copy>,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            self.copy = None;
            let _ = delete_folder(&self.dir);
        }
    }

    impl Bench {
        fn new(name: &str, names: Names, files: &[(&str, &str)]) -> Bench {
            let dir = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
            let _ = delete_folder(&dir);
            std::fs::create_dir_all(dir.join("app.git")).unwrap();
            let mut bench = Bench { dir, copy: None };
            bench.git(&["init", "-q", "--bare", "-b", "main"], "");
            bench.git(&["config", "uploadpack.allowFilter", "true"], "");
            bench.publish(files);
            let copy = Copy::open_with(
                &bench.dir.join("place"),
                &Address::for_tests(&bench.dir.join("app.git")),
                "main",
                &Access::Own,
                Some(names),
                &mut |_| true,
            );
            bench.copy = Some(copy.unwrap());
            bench
        }

        /// Git at the host.
        fn git(&self, args: &[&str], input: &str) -> String {
            let mut c = crate::git(&self.dir.join("app.git"));
            super::super::access::clean(&mut c);
            c.args(["-c", "core.protectNTFS=false"])
                .args(["-c", "core.ignoreCase=false"])
                .args(["-c", "user.name=Nora Petit"])
                .args(["-c", "user.email=nora@example.com"])
                .args(args);
            let out = run_with_input(c, input.as_bytes()).unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        }

        /// The project has these files online now, and no other. They are not
        /// written on this disk, that may refuse their names.
        fn publish(&self, files: &[(&str, &str)]) {
            self.git(&["read-tree", "--empty"], "");
            let mut entries = String::new();
            for (path, content) in files {
                let id = self.git(&["hash-object", "-w", "--stdin"], content);
                entries.push_str(&format!("100644 {id}\t{path}\0"));
            }
            self.git(&["update-index", "-z", "--index-info"], &entries);
            let tree = self.git(&["write-tree"], "");
            let past = self.git(&["for-each-ref", "--format=%(objectname)"], "");
            let mut args = vec!["commit-tree", &tree, "-m", "Files"];
            if !past.is_empty() {
                args.extend(["-p", &past]);
            }
            let commit = self.git(&args, "");
            self.git(&["update-ref", "refs/heads/main", &commit], "");
        }

        fn copy(&mut self) -> &mut Copy {
            self.copy.as_mut().unwrap()
        }

        fn write(&mut self, path: &str, content: &str) {
            std::fs::write(self.copy().folder().join(path), content).unwrap();
        }

        /// Takes in, cut after `n` steps, then ended.
        fn take(&mut self, n: u32) -> Result<Option<Taken>, Fault> {
            let copy = self.copy();
            let found = copy.look(None, &Access::Own, &mut |_| true).unwrap();
            let Look::New(incoming) = found else {
                panic!("{found:?}");
            };
            let sides = Sides {
                mine: "mine".into(),
                before: "before".into(),
                online: "online".into(),
            };
            copy.cut_after(n);
            match copy.take(incoming, &sides, &mut |_| true) {
                Ok(taken) => Ok(Some(taken)),
                Err(Fault::Halfway(_)) => {
                    // Not opened again: this disk is not the one told.
                    copy.finish_taking().unwrap();
                    assert_eq!(copy.halfway(), None);
                    Ok(None)
                }
                Err(fault) => Err(fault),
            }
        }

        /// The files of the folder, with what they hold.
        fn files(&mut self) -> Vec<(String, String)> {
            let mut found: Vec<(String, String)> = std::fs::read_dir(self.copy().folder())
                .unwrap()
                .map(|e| e.unwrap())
                .filter(|e| e.file_name() != ".git")
                .map(|e| {
                    let content = std::fs::read_to_string(e.path()).unwrap_or_default();
                    (e.file_name().to_string_lossy().into_owned(), content)
                })
                .collect();
            found.sort();
            found
        }

        fn changed(&mut self) -> Vec<(PathBuf, Change)> {
            let changed = self.copy().changed().unwrap();
            changed.into_iter().map(|c| (c.path, c.change)).collect()
        }
    }

    const ONE_CASE: Names = Names {
        one_case: true,
        windows: false,
    };

    fn ten(first: &str, last: &str) -> String {
        format!("{first}\n2\n3\n4\n5\n6\n7\n8\n9\n{last}\n")
    }

    #[test]
    fn a_name_that_only_changes_its_case_is_one_file() {
        let owned = |name: &str, content: &str| (name.to_owned(), content.to_owned());
        for (mine, theirs) in [("1", "10"), ("1", "theirs"), ("mine", "theirs")] {
            for cut in 0.. {
                let mut bench = Bench::new("case", ONE_CASE, &[("Doc.md", &ten("1", "10"))]);
                bench.write("Doc.md", &ten(mine, "10"));
                bench.publish(&[("doc.md", &ten("1", theirs))]);
                let Ok(answer) = bench.take(cut) else {
                    // Cut before anything was touched.
                    assert_eq!(bench.files(), [owned("Doc.md", &ten(mine, "10"))]);
                    continue;
                };
                assert_eq!(
                    bench.files(),
                    [owned("doc.md", &ten(mine, theirs))],
                    "{cut}"
                );
                let changed = bench.changed();
                if mine == "1" {
                    assert_eq!(changed, [], "{cut}");
                } else {
                    assert_eq!(changed, [("doc.md".into(), Change::Modified)], "{cut}");
                }
                if cut > 0
                    && let Some(taken) = answer
                {
                    assert_eq!(taken.clashes, []);
                    break;
                }
            }
        }
    }

    #[test]
    fn the_names_that_have_no_place_stay_on_the_host() {
        let names = Names {
            one_case: true,
            windows: true,
        };
        let start = [("a.txt", "a\n"), ("Keep", "keep\n")];
        let mut bench = Bench::new("odd", names, &start);
        bench.write("a.txt", "mine\n");
        // Git takes no name that begins with a drive on Windows.
        let odd = if cfg!(windows) { "ab:c" } else { "a:b" };
        let online = [
            ("a.txt", "a\n"),
            ("Keep", "keep\n"),
            ("keep", "another\n"),
            ("aux.txt", "aux\n"),
            (odd, "odd\n"),
            ("nul.txt", "a device\n"),
            ("what?.txt", "a mark\n"),
            ("con/in", "in a device\n"),
            ("new.txt", "new\n"),
        ];
        bench.publish(&online);
        let taken = bench.take(0).unwrap().unwrap();
        assert_eq!(taken.files, [Path::new("new.txt")]);
        let owned = |(name, content): (&str, &str)| (name.to_owned(), content.to_owned());
        let wanted = [
            ("Keep", "keep\n"),
            ("a.txt", "mine\n"),
            ("new.txt", "new\n"),
        ];
        assert_eq!(bench.files(), wanted.map(owned));
        // Not here, and not deleted.
        assert_eq!(bench.changed(), [("a.txt".into(), Change::Modified)]);
        let absent = |bench: &mut Bench| {
            let special = bench.copy().special().unwrap();
            let mut absent = special.absent;
            absent.sort();
            absent
        };
        let mut wanted =
            [odd, "aux.txt", "con/in", "keep", "nul.txt", "what?.txt"].map(PathBuf::from);
        wanted.sort();
        assert_eq!(absent(&mut bench), wanted);

        // The one that had the place goes: the other can come.
        let left = online.iter().filter(|(name, _)| *name != "Keep");
        bench.publish(&left.copied().collect::<Vec<_>>());
        bench.take(0).unwrap().unwrap();
        let wanted = [
            ("a.txt", "mine\n"),
            ("keep", "another\n"),
            ("new.txt", "new\n"),
        ];
        assert_eq!(bench.files(), wanted.map(owned));
        assert_eq!(bench.changed(), [("a.txt".into(), Change::Modified)]);
        assert_eq!(absent(&mut bench).len(), 5);
    }

    #[test]
    fn a_file_of_the_person_keeps_its_name() {
        // Theirs would be the same file on such a disk.
        let start = [("a.txt", "a\n")];
        let mut bench = Bench::new("own-name", ONE_CASE, &start);
        bench.write("Notes", "private\n");
        bench.publish(&[("a.txt", "a\n"), ("notes", "theirs\n")]);
        let files = bench.files();
        assert_eq!(bench.take(0), Err(Fault::InTheWay("notes".into())));
        assert_eq!(bench.files(), files);
        assert_eq!(bench.copy().halfway(), None);
    }

    #[test]
    fn the_commits_that_came_are_those_not_before_the_one_known() {
        // d is the merge of c and x; c follows b; x, older, is its own.
        let line = |id: &str, parents: &str| {
            format!("commit {id}\n{id}\x1f{parents}\x1fNora Petit\x1f1700000000\x1fThe {id}\x1f1\n")
        };
        let text = line("d", "c x") + &line("c", "b") + &line("b", "a") + &line("x", "a");
        let titles = |tip: &str, wanted: &[&str]| {
            let wanted: Vec<String> = wanted.iter().map(|w| (*w).to_owned()).collect();
            match since(text.as_bytes(), tip, &wanted) {
                Some(Found::At {
                    commit, commits, ..
                }) => {
                    let titles: Vec<String> = commits.into_iter().map(|c| c.subject).collect();
                    Some((commit, titles.join(",")))
                }
                _ => None,
            }
        };
        let found = |id: &str, titles: &str| Some((id.to_owned(), titles.to_owned()));
        // A title can hold what separates them.
        assert_eq!(
            titles("d", &["b"]),
            found("b", "The d\x1f1,The c\x1f1,The x\x1f1")
        );
        assert_eq!(titles("d", &["d"]), found("d", ""));
        // The first one wanted, not the first one there.
        assert_eq!(
            titles("d", &["gone", "c", "d"]),
            found("c", "The d\x1f1,The x\x1f1")
        );
        assert_eq!(titles("d", &["gone"]), None);
        // Others can have come since, and one can be in another part.
        assert_eq!(titles("c", &["b"]), found("b", "The c\u{1f}1"));
        assert_eq!(titles("c", &["x"]), None);
        let moved = since(text.as_bytes(), "gone", &["b".to_owned()]);
        assert!(matches!(moved, Some(Found::Unknown)));
    }
}
