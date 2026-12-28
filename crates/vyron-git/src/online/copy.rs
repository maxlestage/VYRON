//! The light copy of an online project: opening it, coming back to it, and
//! what changed in it. What keeps it here, and taking it away, are in
//! [`leave`](super::leave).
//!
//! In the folder the caller gives, each copy has:
//!
//! ```text
//! app-1a2b3c4d.lock      held by the window that uses the copy
//! app-1a2b3c4d.visit     held by those that only have something in it open
//! app-1a2b3c4d/
//!     online.toml        where it comes from
//!     vyron-git/         the folder of Git, without the history
//!     app/               the opened folder
//! ```
//!
//! No name of a copy has a dot: what follows one is the ending of something
//! that goes with it.

use super::access::{Said, armed, clean, fault, is_commit, list, long, ready};
use super::address::Address;
use super::known::{DISK, Learned};
use super::leave::{
    LEAVING, LEFT, VISIT, forget_lock, forget_visit, is_gone, is_marked_cut, restore,
};
use super::lfs::Memory;
use super::parts::{Parts, WANTED};
use super::take::told;
use super::{Access, Fault, Kind, OnProgress, Sides, Step, Why, branches};
use crate::worktree::for_git;
use crate::{Change, run_in_own as run, run_in_own_with_input as run_with_input};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// The folder of Git, in that of the copy.
pub(super) const GIT: &str = "vyron-git";
/// What the copy knows of itself.
pub(super) const META: &str = "online.toml";
/// The newest format of [`META`] this VYRON reads.
const VERSION: u32 = 3;
/// The one written as long as nothing asks for a newer one: an older VYRON
/// opens the copy too.
const FIRST_VERSION: u32 = 1;
/// The one of a copy that something of the person waits in.
const WORK_VERSION: u32 = 2;
/// The one of a light copy: an older VYRON would take the files that were not
/// downloaded for names that the disk cannot hold.
const PARTS_VERSION: u32 = 3;
/// An empty folder, given to Git as that of the hooks.
const NO_HOOKS: &str = "no-hooks";
/// Where the commit being published is kept.
pub(super) const PENDING: &str = "refs/vyron/pending";
/// The commit the copy started from, that the host has.
pub(super) const BASE: &str = "refs/vyron/base";

/// What a file is for Git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// A file.
    File,
    /// A file that can be run.
    Executable,
    /// A link: its content is where it leads.
    Link,
    /// Another repository.
    Submodule,
}

impl Mode {
    pub(super) fn read(text: &str) -> Option<Mode> {
        Some(match text {
            "100755" => Mode::Executable,
            "120000" => Mode::Link,
            "160000" => Mode::Submodule,
            "000000" => return None,
            _ => Mode::File,
        })
    }

    /// As Git writes it.
    fn digits(self) -> &'static str {
        match self {
            Mode::File => "100644",
            Mode::Executable => "100755",
            Mode::Link => "120000",
            Mode::Submodule => "160000",
        }
    }

    /// Whether it is a file, that can be run or not.
    pub(super) fn is_file(self) -> bool {
        matches!(self, Mode::File | Mode::Executable)
    }
}

/// What a tree or an index of Git has under a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) mode: Mode,
    /// Its content.
    pub(super) id: String,
}

impl Entry {
    /// The same content, of another kind.
    pub(super) fn with(&self, mode: Mode) -> Entry {
        Entry {
            mode,
            id: self.id.clone(),
        }
    }

    /// Adds it to what `git update-index -z --index-info` reads.
    pub(super) fn write(&self, stage: u8, path: &[u8], out: &mut Vec<u8>) {
        let head = format!("{} {} {stage}\t", self.mode.digits(), self.id);
        out.extend(head.as_bytes());
        out.extend(path);
        out.push(0);
    }
}

/// Reads `git ls-tree -r -z`: the path, and what is there.
pub(super) fn read_tree(out: &[u8]) -> impl Iterator<Item = (&[u8], Entry)> {
    out.split(|b| *b == 0).filter_map(|entry| {
        // `100644 blob <hash>\t<path>`
        let tab = entry.iter().position(|b| *b == b'\t')?;
        let head = String::from_utf8_lossy(&entry[..tab]);
        let mut head = head.split(' ');
        let mode = Mode::read(head.next()?)?;
        let id = head.nth(1)?.to_owned();
        Some((&entry[tab + 1..], Entry { mode, id }))
    })
}

/// Reads `git ls-files -s -z`: the stage, the path and what is there. The
/// stage is 0 but in a conflict.
pub(super) fn read_index(out: &[u8]) -> impl Iterator<Item = (u8, &[u8], Entry)> {
    out.split(|b| *b == 0).filter_map(|entry| {
        // `100644 <hash> 0\t<path>`
        let tab = entry.iter().position(|b| *b == b'\t')?;
        let head = String::from_utf8_lossy(&entry[..tab]);
        let mut head = head.split(' ');
        let mode = Mode::read(head.next()?)?;
        let id = head.next()?.to_owned();
        Some((
            head.next()?.parse().ok()?,
            &entry[tab + 1..],
            Entry { mode, id },
        ))
    })
}

/// All that an index says, for [`read_marks`]: those who look at it in turn ask
/// in this one form, for Git to be started once.
pub(super) const LISTING: [&str; 4] = ["ls-files", "-s", "-v", "-z"];

/// Reads [`LISTING`]: the letter of the file, then as [`read_index`]. It is a
/// small one for `--assume-unchanged`.
pub(super) fn read_marks(out: &[u8]) -> impl Iterator<Item = (u8, u8, &[u8], Entry)> {
    out.split(|b| *b == 0).filter_map(|line| {
        // `H 100644 <hash> 0\t<path>`
        let [tag, b' ', rest @ ..] = line else {
            return None;
        };
        let (stage, path, entry) = read_index(rest).next()?;
        Some((*tag, stage, path, entry))
    })
}

/// Whether Git was told by this letter to not look for the file on the disk
/// (`--skip-worktree`).
pub(super) fn is_skipped(tag: u8) -> bool {
    tag.eq_ignore_ascii_case(&b's')
}

/// A file that is not as the host has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// The file, relative to the opened folder.
    pub path: PathBuf,
    /// Added, modified, deleted, of another kind, or in conflict.
    pub change: Change,
    /// What it is now; what it was, for a file deleted.
    pub mode: Mode,
    /// It is not text.
    pub binary: bool,
    /// Why it cannot be published, if it cannot.
    pub blocked: Option<Why>,
    /// Its content before, for [`Copy::content`]; none for a new file.
    pub before: Option<String>,
    /// Its content after, once frozen in a review; none before, or for a
    /// file deleted.
    pub after: Option<String>,
    /// Its size before, in bytes, in a review.
    pub before_size: Option<u64>,
    /// Its size after, in bytes; none for a file deleted.
    pub after_size: Option<u64>,
}

/// What is not an ordinary file in the project.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Special {
    /// The other repositories it points to: their folders are empty.
    pub submodules: Vec<PathBuf>,
    /// The files kept by Git LFS: what is there only points to them.
    pub lfs: Vec<PathBuf>,
    /// The files this system cannot write, or that have the name of another
    /// one but for the case. They stay as they are on the host.
    pub absent: Vec<PathBuf>,
}

/// A copy found on the disk, not opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// Its folder, for [`Copy::resume`].
    pub dir: PathBuf,
    /// The folder to open.
    pub folder: PathBuf,
    /// Where the project is.
    pub address: Address,
    /// The branch it is on.
    pub branch: String,
    /// What others changed is half brought in: [`Copy::resume`] writes the
    /// rest of the files.
    pub halfway: bool,
    /// Some of its files are only online: [`Copy::is_light`].
    pub light: bool,
}

/// What stands where the copies are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnDisk {
    /// Its folder.
    pub dir: PathBuf,
    /// The copy, or why VYRON cannot use it: [`Fault::Gone`] when it cannot
    /// read what the copy says of itself, [`Fault::Newer`] when a newer VYRON
    /// made it, [`Fault::LeftAside`] while it is being taken away,
    /// [`Fault::HalfTrashed`] when VYRON was stopped while the Trash of the
    /// system took it: what is missing is there.
    pub state: Result<Known, Fault>,
}

/// A publication started, until its end is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Pending {
    /// The commit sent.
    pub(super) commit: String,
    /// The one the branch was at on the host; for a new branch, the one the
    /// copy started from.
    pub(super) parent: String,
    /// The branch it is sent to.
    pub(super) branch: String,
    /// The branch is a new one.
    pub(super) new: bool,
    /// The host has it: only the copy is still to follow.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) arrived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Meta {
    version: u32,
    url: String,
    kind: Kind,
    pub(super) branch: String,
    default_branch: String,
    folder: String,
    /// Names this system cannot write are in the project.
    #[serde(default, skip_serializing_if = "is_false")]
    odd_names: bool,
    /// Opened by a test, from a folder.
    #[serde(default, skip_serializing_if = "is_false")]
    local: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) pending: Option<Pending>,
    /// What others changed is being brought in: written before the first
    /// file is touched, for it to be finished after a stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) taking: Option<Taking>,
    /// It was brought in, and can be undone until the next publication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) settling: Option<Settling>,
    /// The work put aside that is nowhere else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) loose: Vec<Loose>,
    /// The files not to publish unless the person says so: one Git ignored,
    /// or was told to not look at, until VYRON changed that. As [`spelled`]
    /// writes them.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) unticked: BTreeSet<String>,
    /// What was asked for, of a light copy. None: the copy is whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) parts: Option<Parts>,
}

/// The journal of a taking in, or of a putting back. Names of Git alone, no
/// path: one can be anything but text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Taking {
    /// The commit the copy was at.
    pub(super) was: String,
    /// The one of the host it had started from.
    pub(super) base: String,
    /// The commit it goes to.
    pub(super) to: String,
    /// The one of the host it starts from then.
    pub(super) to_base: String,
    /// The commit both sides started from.
    pub(super) before: String,
    /// The commit of the host that is brought in.
    pub(super) online: String,
    /// The work put aside: the folder before, to the byte.
    pub(super) aside: u32,
    /// The tree of the project after, as Git keeps it.
    pub(super) result: String,
    /// The tree of the folder after, to the byte.
    pub(super) written: String,
    /// The branch of the copy.
    pub(super) branch: String,
    /// The one it goes to: another only when its own is gone online.
    pub(super) to_branch: String,
    /// Nothing the copy started from was found on that other branch.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) apart: bool,
    /// For a putting back, the work put aside that comes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) target: Option<u32>,
    /// It goes forth again, to what was brought in: cut, it is undone as a
    /// taking in is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) forth: bool,
    /// The names written beside the marks.
    pub(super) sides: Sides,
    /// For a putting back in a light copy, what was asked for then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) asked: Option<Parts>,
    /// For a putting back, what can be undone once it is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) then: Option<Settling>,
}

/// What was brought in, while it can be undone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Settling {
    /// The work put aside that undoing brings back.
    pub(super) aside: u32,
    /// The commit the copy was at then.
    pub(super) was: String,
    /// The one of the host it had started from.
    pub(super) base: String,
    /// The branch it was on.
    pub(super) branch: String,
    /// The commit VYRON left the copy at.
    pub(super) at: String,
    /// The tree of the project as VYRON left it.
    pub(super) result: String,
    /// Undoing goes forth again, not back.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) forth: bool,
    /// The work at `aside` has something of the person that is nowhere else,
    /// even if they let go of it since.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) aside_alone: bool,
    /// The same of what VYRON left here: it came back from such a copy. Put
    /// aside again as it was, it is once more nowhere else.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) alone: bool,
    /// The names written beside the marks.
    pub(super) sides: Sides,
    /// What was asked for of a light copy, as it was where undoing goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) asked: Option<Parts>,
}

/// Work put aside that is nowhere else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Loose {
    /// Its number.
    pub(super) aside: u32,
    /// The commit it is shown against.
    pub(super) against: String,
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "the form serde asks")]
fn is_false(b: &bool) -> bool {
    !b
}

impl Meta {
    fn read(dir: &Path) -> Result<Meta, Fault> {
        #[derive(Deserialize)]
        struct Format {
            version: u32,
        }
        let text = std::fs::read_to_string(dir.join(META)).map_err(|_| Fault::Gone)?;
        let format: Format = toml::from_str(&text).map_err(|_| Fault::Gone)?;
        if format.version > VERSION {
            return Err(Fault::Newer);
        }
        let meta: Meta = toml::from_str(&text).map_err(|_| Fault::Gone)?;
        // They become paths and arguments of Git.
        let pending = meta.pending.as_ref().is_none_or(|p| {
            is_commit(&p.commit) && is_commit(&p.parent) && crate::valid_branch_name(&p.branch)
        });
        let settled = |s: &Settling| {
            let ids = [&s.was, &s.base, &s.at, &s.result];
            ids.iter().all(|id| is_commit(id))
                && crate::valid_branch_name(&s.branch)
                && s.asked.as_ref().is_none_or(Parts::is_sound)
        };
        let taking = meta.taking.as_ref().is_none_or(|t| {
            let ids = [
                &t.was, &t.base, &t.to, &t.to_base, &t.before, &t.online, &t.result, &t.written,
            ];
            ids.iter().all(|id| is_commit(id))
                && crate::valid_branch_name(&t.branch)
                && crate::valid_branch_name(&t.to_branch)
                && t.asked.as_ref().is_none_or(Parts::is_sound)
                && t.then.as_ref().is_none_or(settled)
        });
        let settling = meta.settling.as_ref().is_none_or(settled);
        let sound = pending
            && taking
            && settling
            && meta.loose.iter().all(|l| is_commit(&l.against))
            && meta.unticked.iter().all(|path| unspelled(path).is_some())
            && meta.parts.as_ref().is_none_or(Parts::is_sound)
            && meta.folder == folder_name(&meta.folder)
            && crate::valid_branch_name(&meta.branch)
            && crate::valid_branch_name(&meta.default_branch);
        if sound { Ok(meta) } else { Err(Fault::Gone) }
    }

    /// Written whole or not at all.
    fn write(&self, dir: &Path) -> Result<(), Fault> {
        use std::io::Write;
        let text = toml::to_string(self).map_err(|e| Fault::Disk(e.to_string()))?;
        let new = dir.join(format!("{META}.new"));
        let mut file = File::create(&new)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        rename(&new, &dir.join(META))
    }

    /// The oldest format that says all there is: a VYRON that does not know
    /// of files half written must not open the copy as if nothing was, nor
    /// one that does not know of files that were not downloaded.
    fn format(&self) -> u32 {
        // First: a light copy can also have work waiting in it.
        if self.parts.is_some() {
            return PARTS_VERSION;
        }
        let plain = self.taking.is_none() && self.settling.is_none();
        if plain && self.loose.is_empty() && self.unticked.is_empty() {
            FIRST_VERSION
        } else {
            WORK_VERSION
        }
    }

    fn address(&self) -> Result<Address, Fault> {
        Address::stored(&self.url, self.kind, self.local).ok_or(Fault::Gone)
    }
}

/// Where Git works for a copy: from the folder that holds both its own and
/// the opened one, so that nothing in the opened folder tells it what to do.
#[derive(Debug, Clone)]
pub(super) struct Ground {
    pub(super) dir: PathBuf,
    pub(super) folder: String,
    pub(super) odd_names: bool,
    /// Settings that the copy should have, given to each command: it is only
    /// [looked at](Copy::peek), and nothing is written in it.
    given: Vec<(String, String)>,
    /// Some of the files were not downloaded: see [`parts`](super::parts).
    pub(super) light: bool,
    /// What Git need not be asked again.
    pub(super) learned: Learned,
}

impl Ground {
    pub(super) fn git(&self) -> Command {
        self.learned.count();
        let mut c = crate::git(&self.dir);
        clean(&mut c);
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(for_git(&self.dir.join(GIT).join(NO_HOOKS)));
        c.arg("-c").arg(hooks);
        if self.odd_names {
            // These names are read and given back, never written on the disk.
            c.args(["-c", "core.protectNTFS=false"]);
        }
        let mut dir = OsString::from("--git-dir=");
        if self.light {
            // From a short path, Git loses sight of what it has once it is in
            // the opened folder, for a moment: as something can be missing in
            // such a copy, it would believe that everything is.
            dir.push(for_git(&self.dir.join(GIT)));
        } else {
            dir.push(GIT);
        }
        c.arg(dir)
            .arg(format!("--work-tree={}", self.folder))
            .arg("--literal-pathspecs");
        if !self.given.is_empty() {
            // Not `-c`: a name can have a `=`.
            c.env("GIT_CONFIG_COUNT", self.given.len().to_string());
            for (i, (key, value)) in self.given.iter().enumerate() {
                c.env(format!("GIT_CONFIG_KEY_{i}"), key)
                    .env(format!("GIT_CONFIG_VALUE_{i}"), value);
            }
        }
        c
    }

    /// What Git prints for `args`.
    pub(super) fn ask(&self, args: &[&str]) -> Result<Vec<u8>, Fault> {
        if let Some(answer) = self.known(args) {
            return Ok(answer);
        }
        self.learn(args, |args| {
            let mut c = self.git();
            c.args(args);
            Ok(run(c)?.stdout)
        })
    }

    /// One line of it, or an empty one.
    fn line(&self, args: &[&str]) -> Result<String, Fault> {
        let out = self.ask(args)?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), Fault> {
        self.ask(&["config", key, value]).map(|_| ())
    }

    /// The same, for one that the copy can have more than once.
    pub(super) fn replace(&self, key: &str, value: &str) -> Result<(), Fault> {
        self.ask(&["config", "--replace-all", key, value])
            .map(|_| ())
    }

    /// Adds settings to those of the copy, all at once: a new copy has many,
    /// and starting Git for each is slow on Windows.
    fn add_settings(&self, settings: &[(String, String)]) -> Result<(), Fault> {
        use std::io::Write;
        let mut text = String::new();
        for (key, value) in settings {
            text.push_str(&setting(key, value));
        }
        let path = self.dir.join(GIT).join("config");
        let mut file = File::options().append(true).open(path)?;
        file.write_all(text.as_bytes())?;
        Ok(())
    }

    /// Has Git do nothing for the programs that files are given to on their
    /// way (`filter=…` in `.gitattributes`): the project chooses among those
    /// the person has. Returns their names, and the settings that are still
    /// to be made for it.
    fn quiet_filters(&self) -> (Vec<String>, Vec<(String, String)>) {
        let mut c = self.git();
        c.args(["config", "-z", "--get-regexp", r"^filter\."]);
        // It ends with 1 when there is none.
        let text = run(c).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let mut found: BTreeMap<String, String> = BTreeMap::new();
        for entry in text.unwrap_or_default().split('\0') {
            let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
            found.insert(key.to_owned(), value.to_owned());
        }
        let mut names = vec!["lfs".to_owned()];
        for key in found.keys() {
            if let Some((name, _)) = key
                .strip_prefix("filter.")
                .and_then(|rest| rest.rsplit_once('.'))
                && !names.iter().any(|n| n == name)
            {
                names.push(name.to_owned());
            }
        }
        let mut missing = Vec::new();
        for name in &names {
            for (part, off) in [
                ("clean", ""),
                ("smudge", ""),
                ("process", ""),
                ("required", "false"),
            ] {
                let key = format!("filter.{name}.{part}");
                if found.get(&key).is_none_or(|v| v != off) {
                    missing.push((key, off.to_owned()));
                }
            }
        }
        (names, missing)
    }

    /// Brings a branch under the name `to`. `alone`: its last commit and
    /// nothing before it, as without a depth Git would bring all the history
    /// of a branch merged since. A copy that has all its history would lose
    /// it that way: there, the new commits come with their parents.
    fn fetch(
        &self,
        address: &Address,
        branch: &str,
        to: &str,
        alone: bool,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        let depth: &[&str] = if alone { &["--depth", "1"] } else { &[] };
        let from = format!("refs/heads/{branch}");
        let said = self.bring(address, &from, to, depth, access, on)?;
        if said.ok {
            return Ok(());
        }
        if said.err.contains(NO_SUCH_REF) {
            return Err(no_branch(address, branch, access, on));
        }
        Err(fault(&said.err, address))
    }

    /// Asks the host for `from`, a name or a commit, and puts it under the
    /// name `to`. `depth`: how much of the past comes with it. In a light
    /// copy, the contents of the files stay on the host.
    pub(super) fn bring(
        &self,
        address: &Address,
        from: &str,
        to: &str,
        depth: &[&str],
        access: &Access,
        on: OnProgress,
    ) -> Result<Said, Fault> {
        let mut c = armed(self.git(), address, access)?;
        c.args(["fetch", "--progress", "--no-tags"])
            .args(depth)
            .args(["--no-recurse-submodules", "--no-write-fetch-head"])
            .arg("--no-auto-maintenance");
        let to = format!("+{from}:{to}");
        if self.light {
            return self.bring_light(c, address, &to, access, on);
        }
        c.args(["--", address.url()]).arg(to);
        long(c, access, Step::Asking, on).inspect_err(|e| {
            if *e == Fault::Cancelled {
                self.sweep_fetch();
            }
        })
    }

    /// Takes away what a fetch killed in the middle leaves: its lock would
    /// stop every later one, and what it had received is of no use.
    pub(super) fn sweep_fetch(&self) {
        let git = self.dir.join(GIT);
        let _ = std::fs::remove_file(git.join("shallow.lock"));
        let packs = std::fs::read_dir(git.join("objects/pack"));
        for entry in packs.into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with("tmp_") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Takes away the locks of names and settings that a Git killed with the
    /// computer leaves: they would stop everything that comes after. Git holds
    /// one for less than a second; one that is younger than a minute can be of
    /// a command of the person. That of the index is not one of them: a commit
    /// holds it while its message is written.
    fn sweep_locks(&self) {
        let git = self.dir.join(GIT);
        let mut found: Vec<PathBuf> = ["HEAD.lock", "config.lock", "packed-refs.lock"]
            .map(|name| git.join(name))
            .to_vec();
        let mut folders = vec![git.join("refs")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    folders.push(entry.path());
                } else if entry.path().extension().is_some_and(|e| e == "lock") {
                    found.push(entry.path());
                }
            }
        }
        for lock in found {
            let date = std::fs::symlink_metadata(&lock).and_then(|m| m.modified());
            let age = date.ok().and_then(|d| d.elapsed().ok());
            if age.is_some_and(|age| age > OLD_LOCK) {
                let _ = std::fs::remove_file(lock);
            }
        }
    }

    /// Writes the files of the last commit on the disk, but for those that are
    /// marked in the index.
    pub(super) fn write_out(
        &self,
        address: &Address,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        let mut c = self.git();
        c.args(["read-tree", "--reset", "-u", "-v", "HEAD"]);
        let said = long(c, access, Step::Writing, on)?;
        if said.ok {
            Ok(())
        } else {
            Err(fault(&said.err, address))
        }
    }

    /// The index of the person.
    pub(super) fn index(&self) -> PathBuf {
        self.dir.join(GIT).join("index")
    }

    /// A new file in the folder of Git, whose name begins with `start`:
    /// removed when dropped.
    pub(super) fn passing(&self, start: &str) -> ReviewIndex {
        ReviewIndex(self.dir.join(GIT).join(format!("{start}{}", next())))
    }

    /// What the disk does to names, as Git saw it when it made its folder.
    pub(super) fn names(&self) -> Result<Names, Fault> {
        Ok(Names {
            one_case: self.disk_does("core.ignorecase", false)?,
            windows: cfg!(windows),
        })
    }

    /// What a setting says of the disk, all of them being asked at once.
    pub(super) fn disk_does(&self, key: &str, otherwise: bool) -> Result<bool, Fault> {
        // It ends with 1 when there is none.
        let args = ["config", "-z", "--type=bool", "--get-regexp", DISK];
        let out = match self.ask(&args) {
            Err(Fault::Git(said)) if said.trim().is_empty() => Vec::new(),
            other => other?,
        };
        let out = String::from_utf8_lossy(&out);
        let mut said = out.split('\0').filter_map(|entry| entry.split_once('\n'));
        // The last one counts.
        let said = said.rfind(|(k, _)| *k == key);
        Ok(said.map_or(otherwise, |(_, value)| value == "true"))
    }
}

/// How Git says that the host has no branch of this name.
pub(super) const NO_SUCH_REF: &str = "couldn't find remote ref";

/// Why a branch was not found. Git says the same of a web page: the host is
/// asked what it has.
pub(super) fn no_branch(address: &Address, branch: &str, access: &Access, on: OnProgress) -> Fault {
    match list(address, access, on) {
        Ok(remote) if remote.commit(branch).is_some() => Fault::Page,
        Ok(_) | Err(Fault::Empty) => Fault::NoBranch(branch.to_owned()),
        Err(fault) => fault,
    }
}

/// From this age on, nobody holds a lock of Git any more.
const OLD_LOCK: std::time::Duration = std::time::Duration::from_secs(60);

/// What the disk does to names.
#[derive(Debug, Clone, Copy)]
pub(super) struct Names {
    /// `README` and `readme` are one file.
    pub(super) one_case: bool,
    /// The rules of Windows.
    pub(super) windows: bool,
}

/// An online project on the disk. While it exists, no other window can open
/// the same copy.
#[derive(Debug)]
pub struct Copy {
    pub(super) ground: Ground,
    address: Address,
    pub(super) meta: Meta,
    /// The programs files would be given to, which are not run.
    filters: Vec<String>,
    /// What the disk does to names, when a test says it.
    names: Option<Names>,
    /// For the tests: how many steps a taking in still does before it is cut,
    /// 0 for all of them.
    pub(super) cut: AtomicU32,
    /// For the tests: called at each [moment](super::leave) of a removal,
    /// with the folder as it is named then.
    pub(super) moment: Option<fn(u32, &Path)>,
    pub(super) lock_path: PathBuf,
    /// Only looked at: not even the marks of the index change.
    pub(super) looks: bool,
    /// What is known of large files.
    pub(super) large: Memory,
    /// Held as long as the copy is in use.
    _lock: Held,
}

impl Copy {
    /// Brings the files of a branch, without the history, in a new folder of
    /// `root`. Stopped or failed, it leaves nothing. The answer
    /// [`Fault::Already`] gives the copy to [resume](Copy::resume).
    ///
    /// The caller opens [`Copy::folder`] as one not trusted yet: the engine
    /// works all the same.
    pub fn open(
        root: &Path,
        address: &Address,
        branch: &str,
        access: &Access,
        on: OnProgress,
    ) -> Result<Copy, Fault> {
        Copy::open_with(root, address, branch, access, None, on)
    }

    pub(super) fn open_with(
        root: &Path,
        address: &Address,
        branch: &str,
        access: &Access,
        names: Option<Names>,
        on: OnProgress,
    ) -> Result<Copy, Fault> {
        Copy::open_parts(root, address, branch, access, names, None, on)
    }

    /// The same. With `parts`, only the files these ask for are downloaded.
    pub(super) fn open_parts(
        root: &Path,
        address: &Address,
        branch: &str,
        access: &Access,
        names: Option<Names>,
        parts: Option<Parts>,
        on: OnProgress,
    ) -> Result<Copy, Fault> {
        if !crate::valid_branch_name(branch) {
            return Err(Fault::BadBranch(branch.to_owned()));
        }
        let remote = branches(address, access, on)?;
        let commit = remote
            .commit(branch)
            .ok_or_else(|| Fault::NoBranch(branch.to_owned()))?;
        let address = remote.address.clone();
        let root = std::path::absolute(root)?;
        std::fs::create_dir_all(&root)?;
        // One whose removal was cut has the work of the person.
        restore(&root);
        if let Some(known) = Copy::list(&root)
            .into_iter()
            .find(|k| k.address.url() == address.url() && k.branch == branch)
        {
            return Err(Fault::Already(known.dir));
        }
        let (dir, lock, lock_path) = free_place(&root, &address, branch)?;
        // The work is done under another name: a copy is whole, or is not.
        let mut making = Making {
            dir: beside(&dir, PARTIAL),
            lock_path,
            done: false,
        };
        delete_folder(&making.dir)?;
        private_folder(&making.dir)?;
        let mut ground = Ground {
            dir: making.dir.clone(),
            folder: folder_name(address.name()),
            odd_names: false,
            given: Vec::new(),
            light: parts.is_some(),
            learned: Learned::default(),
        };
        let sha256 = commit.len() == 64;
        let filters = prepare(&ground, &address, branch, sha256)?;
        let tracking = format!("refs/remotes/origin/{branch}");
        ground.fetch(&address, branch, &tracking, true, access, on)?;
        // The branch may have moved since the list: what came is the base.
        let commit = ground.line(&["rev-parse", "--verify", &tracking])?;
        ground.ask(&["update-ref", &format!("refs/heads/{branch}"), &commit])?;
        ground.ask(&["update-ref", BASE, &commit])?;
        match &parts {
            Some(parts) => ground.fill_parts(&address, parts, names, access, on)?,
            None => fill(&mut ground, &address, names, access, on)?,
        }
        let mut meta = Meta {
            version: FIRST_VERSION,
            url: address.url().to_owned(),
            kind: address.kind(),
            branch: branch.to_owned(),
            default_branch: remote.default,
            folder: ground.folder.clone(),
            odd_names: ground.odd_names,
            local: address.url().starts_with("file://"),
            pending: None,
            taking: None,
            settling: None,
            loose: Vec::new(),
            unticked: BTreeSet::new(),
            parts,
        };
        meta.version = meta.format();
        meta.write(&making.dir)?;
        rename(&making.dir, &dir)?;
        making.done = true;
        ground.dir = dir;
        Ok(Copy {
            ground,
            address,
            meta,
            filters,
            names,
            cut: AtomicU32::new(0),
            moment: None,
            lock_path: making.lock_path.clone(),
            looks: false,
            large: Memory::default(),
            _lock: lock,
        })
    }

    /// Opens a copy made before, from its folder. Nothing is asked of the
    /// host. When a publication was cut short, [`Copy::is_pending`] says so:
    /// [settle](Copy::settle) it. When a taking in was, it is ended here.
    pub fn resume(dir: &Path) -> Result<Copy, Fault> {
        let mut copy = Copy::hold_as_is(dir)?;
        let ground = &copy.ground;
        let folder = ground.dir.join(&ground.folder);
        // The person may have lost it with a command: Git finds its folder
        // again. One that is there is theirs.
        if std::fs::symlink_metadata(folder.join(".git")).is_err() {
            std::fs::write(folder.join(".git"), pointer())?;
        }
        // What a review, a fetch or a taking in cut short left.
        for entry in std::fs::read_dir(ground.dir.join(GIT))?.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(REVIEW) || name.starts_with(WANTED) {
                let _ = std::fs::remove_file(entry.path());
            } else if name.starts_with(WORK) {
                let _ = delete_folder(&entry.path());
            }
        }
        for entry in std::fs::read_dir(&ground.dir)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(ASKED) {
                let _ = delete_folder(&entry.path());
            }
        }
        copy.sweep_large();
        ground.sweep_fetch();
        ground.sweep_locks();
        let (filters, missing) = ground.quiet_filters();
        for (key, value) in missing {
            ground.set(&key, &value)?;
        }
        // Before anything reads what the project holds: what is not here must
        // be an error, not a question to the host.
        for (key, value) in ground.unset() {
            ground.replace(&key, &value)?;
        }
        copy.filters = filters;
        if copy.meta.taking.is_some() {
            // Cut in the middle. If it cannot be ended now, the copy opens
            // all the same, and `halfway` says it.
            let _ = copy.finish_taking();
        } else {
            copy.sweep_taking();
        }
        // The same of a download. Until it can be, such a file is only told as
        // one that nobody saw.
        let _ = copy.end_bringing();
        Ok(copy)
    }

    /// Holds a copy only to look at it: nothing is swept, ended or written.
    /// The person may be using their own Git in it at this moment, and the
    /// locks and the half received files of theirs are not ours to take away.
    /// One whose taking in was cut stays [halfway](Copy::halfway).
    pub fn peek(dir: &Path) -> Result<Copy, Fault> {
        let mut copy = Copy::hold_as_is(dir)?;
        let (filters, missing) = copy.ground.quiet_filters();
        copy.filters = filters;
        let light = copy.ground.unset();
        copy.ground.given = missing;
        copy.ground.given.extend(light);
        copy.looks = true;
        Ok(copy)
    }

    /// Takes the lock of a copy and reads what it says of itself.
    fn hold_as_is(dir: &Path) -> Result<Copy, Fault> {
        ready()?;
        let dir = std::path::absolute(dir)?;
        if !dir.join(META).is_file() {
            return Err(Fault::Gone);
        }
        let lock_path = beside(&dir, LOCK);
        let lock = lock(&lock_path)?;
        let meta = Meta::read(&dir)?;
        let address = meta.address()?;
        if !is_whole(&dir, &meta.folder) {
            return Err(Fault::Gone);
        }
        if is_marked_cut(&dir) {
            return Err(Fault::HalfTrashed(String::new(), dir));
        }
        Ok(Copy {
            ground: Ground {
                dir,
                folder: meta.folder.clone(),
                odd_names: meta.odd_names,
                given: Vec::new(),
                light: meta.parts.is_some(),
                learned: Learned::default(),
            },
            address,
            meta,
            filters: Vec::new(),
            names: None,
            cut: AtomicU32::new(0),
            moment: None,
            lock_path,
            looks: false,
            large: Memory::default(),
            _lock: lock,
        })
    }

    /// The copies in `root` that can be opened, used by a window or not.
    pub fn list(root: &Path) -> Vec<Known> {
        let found = Copy::found(root).into_iter();
        found.filter_map(|on_disk| on_disk.state.ok()).collect()
    }

    /// Every copy in `root`, those VYRON cannot use included: the person is
    /// to know that they are here. One that never was whole is not told, nor
    /// a folder that is not one of VYRON.
    pub fn found(root: &Path) -> Vec<OnDisk> {
        let mut found: Vec<OnDisk> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|dir| !ends(dir, PARTIAL))
            .filter(|dir| {
                // What is left of one the Trash only took a part of has
                // nothing else to be known by.
                let is_left = || dir.is_dir() && !is_gone(&beside(dir, LEFT));
                dir.join(META).exists() || dir.join(GIT).is_dir() || is_left()
            })
            .map(|dir| OnDisk {
                state: if ends(&dir, LEAVING) {
                    Err(Fault::LeftAside(dir.clone()))
                } else {
                    known(&dir).and_then(|known| match is_marked_cut(&dir) {
                        true => Err(Fault::HalfTrashed(String::new(), dir.clone())),
                        false => Ok(known),
                    })
                },
                dir,
            })
            .collect();
        found.sort_by(|a, b| a.dir.cmp(&b.dir));
        found
    }

    /// Whether a window has this copy, or is taking it away: a folder told by
    /// [`Fault::LeftAside`] is then in good hands.
    pub fn is_in_use(dir: &Path) -> bool {
        let place = if ends(dir, LEAVING) {
            dir.with_extension("")
        } else {
            dir.to_path_buf()
        };
        let path = beside(&place, LOCK);
        // Looked at first: no lock is made for nothing.
        path.exists() && lock(&path).is_err_and(|fault| fault == Fault::InUse)
    }

    /// Puts in order what a VYRON stopped in the middle left in `root`. A
    /// copy it was taking away is put back in its place; one that never was
    /// whole, or that is all online, is deleted.
    pub fn sweep(root: &Path) {
        restore(root);
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let path = entry.path();
            if ends(&path, VISIT) {
                forget_visit(&path.with_extension(""));
            }
            if !ends(&path, PARTIAL) {
                continue;
            }
            let lock_path = path.with_extension(LOCK);
            if let Ok(held) = lock(&lock_path) {
                let _ = delete_folder(&path);
                forget_lock(&path.with_extension(""));
                drop(held);
            }
        }
    }

    /// The folder of the copy, for [`Copy::resume`]. It is not to be shown.
    pub fn dir(&self) -> &Path {
        &self.ground.dir
    }

    /// The folder to open: the files of the project.
    pub fn folder(&self) -> PathBuf {
        self.ground.dir.join(&self.ground.folder)
    }

    /// Where the project is.
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// The branch the copy is on.
    pub fn branch(&self) -> &str {
        &self.meta.branch
    }

    /// The branch the host opens first.
    pub fn default_branch(&self) -> &str {
        &self.meta.default_branch
    }

    /// Whether it is not known yet if the last publication arrived.
    pub fn is_pending(&self) -> bool {
        self.meta.pending.is_some()
    }

    /// The branch the last publication was sent to, while it is not known if
    /// it arrived.
    pub fn pending_branch(&self) -> Option<&str> {
        self.meta.pending.as_ref().map(|p| p.branch.as_str())
    }

    /// The name and the address the commits are signed with, `Nora Petit
    /// <nora@example.com>`; none when Git does not know them.
    pub fn identity(&self) -> Option<String> {
        let text = self.ground.line(&["var", "GIT_AUTHOR_IDENT"]).ok()?;
        // Then the date.
        let end = text.rfind('>')?;
        Some(text[..=end].to_owned())
    }

    /// Sets the name and the address for the commits of this copy alone.
    pub fn set_identity(&self, name: &str, email: &str) -> Result<(), Fault> {
        let good = |t: &str| !t.trim().is_empty() && !t.contains(['<', '>', '\n', '\0']);
        if !good(name) || !good(email) {
            return Err(Fault::NoIdentity);
        }
        self.ground.set("user.name", name.trim())?;
        self.ground.set("user.email", email.trim())
    }

    /// The files that are not as the host has them, in the order of their
    /// paths, new ones included; not those Git ignores.
    pub fn changed(&self) -> Result<Vec<Changed>, Fault> {
        self.changed_in(None)
    }

    /// The same as an index `within` would tell it, in place of that of the
    /// person.
    pub(super) fn changed_in(&self, within: Option<&Path>) -> Result<Vec<Changed>, Fault> {
        let mut c = self.ground.git();
        if let Some(index) = within {
            c.env("GIT_INDEX_FILE", for_git(index));
        }
        c.args(["status", "--porcelain=v2", "-z", "-uall"])
            .args(["--no-renames", "--ignore-submodules=all"]);
        let out = run(c)?.stdout;
        let root = self.folder();
        let mut found: BTreeMap<PathBuf, Changed> = BTreeMap::new();
        let large = self.told_large(&out)?;
        let same = self.same_bytes(&out, &large.known);
        let programs = self.tells_programs()?;
        for entry in out.split(|b| *b == 0).filter(|e| !e.is_empty()) {
            if same.contains(entry) || large.same.contains(entry) {
                continue;
            }
            if let Some(mut changed) = read_status(entry, &root) {
                // On such a disk, all the files can look like programs.
                if !programs && entry[0] == b'?' && changed.mode == Mode::Executable {
                    changed.mode = Mode::File;
                }
                // Out of Git and still there: said twice, it is one file.
                // Said once, Git ignores it from now on, and the person
                // took it out of the project.
                let known = found.remove(&changed.path);
                let one = match known {
                    Some(mut old) => {
                        old.change = Change::Modified;
                        old.mode = changed.mode;
                        old.blocked = old.blocked.or(changed.blocked);
                        old
                    }
                    None => changed,
                };
                found.insert(one.path.clone(), one);
            }
        }
        if self.is_light() {
            self.tell_unseen(&mut found, within)?;
        }
        let mut list: Vec<Changed> = found.into_values().collect();
        self.block(&mut list, None)?;
        for c in &mut list {
            if c.change == Change::Deleted {
                continue;
            }
            let path = root.join(&c.path);
            c.after_size = std::fs::symlink_metadata(&path).ok().map(|m| m.len());
            c.binary = matches!(c.mode, Mode::File | Mode::Executable) && is_binary(&path);
        }
        if within.is_none() {
            // For the next look to cost nothing.
            self.mark_here(large.again);
        }
        Ok(list)
    }

    /// Whether the disk tells which files are programs.
    pub(super) fn tells_programs(&self) -> Result<bool, Fault> {
        self.ground.disk_does("core.filemode", true)
    }

    /// Those of the entries of `git status` whose file is, byte for byte, the
    /// one that came. Git calls it changed when a rule of `.gitattributes`
    /// says that its lines end otherwise: nobody touched it. Those `known`
    /// were looked at already.
    fn same_bytes<'a>(&self, status: &'a [u8], known: &HashSet<&'a [u8]>) -> HashSet<&'a [u8]> {
        let (mut entries, mut input) = (Vec::new(), Vec::new());
        let entries_left = status.split(|b| *b == 0).filter(|e| !known.contains(e));
        for entry in entries_left {
            // `1 .M N... mH mI mW hH hI path`
            let parts: Vec<&[u8]> = entry.splitn(9, |b| *b == b' ').collect();
            let [b"1", b".M", _, _, was, is, _, id, path] = parts[..] else {
                continue;
            };
            // One of another size is not the same: it is not read for nothing.
            let is_other = || {
                let size = self.ground.learned.size(&String::from_utf8_lossy(id));
                let now = std::fs::symlink_metadata(self.folder().join(told(path)));
                size.zip(now.ok())
                    .is_some_and(|(size, now)| size != now.len())
            };
            // Git reads one name in each line.
            if was == is && was.starts_with(b"100") && !path.contains(&b'\n') && !is_other() {
                input.extend(self.ground.folder.as_bytes());
                input.push(b'/');
                input.extend(path);
                input.push(b'\n');
                entries.push((entry, id));
            }
        }
        if entries.is_empty() {
            return HashSet::new();
        }
        let mut c = self.ground.git();
        c.args(["hash-object", "--no-filters", "--stdin-paths"]);
        // A file gone since, or unreadable: then all are as Git said.
        let Ok(out) = run_with_input(c, &input) else {
            return HashSet::new();
        };
        let ids: Vec<&[u8]> = out.stdout.split(|b| *b == b'\n').collect();
        entries
            .iter()
            .zip(ids)
            .filter(|((_, id), now)| id == now)
            .map(|((entry, _), _)| *entry)
            .collect()
    }

    /// Marks the files that must not be published because a program changes
    /// them on their way to Git. The rules are those of the folder, or of
    /// the index `within`. One that was a large file is not published either,
    /// whatever the rules say now: its gigabytes would leave as those of any
    /// other file.
    pub(super) fn block(&self, list: &mut [Changed], within: Option<&Path>) -> Result<(), Fault> {
        let paths: Vec<Vec<u8>> = list
            .iter()
            // One deleted sends nothing.
            .filter(|c| c.change != Change::Deleted && c.mode != Mode::Link)
            .filter_map(|c| to_git(&c.path))
            .collect();
        let filters = self.filtered(&paths, within)?;
        let sends = |c: &&Changed| c.change != Change::Deleted && c.mode.is_file();
        let before = list
            .iter()
            .filter(sends)
            .filter_map(|c| c.before.as_deref());
        let large = self.pointers(before)?;
        for c in list {
            if c.blocked.is_none() && c.change != Change::Deleted {
                c.blocked = to_git(&c.path).and_then(|p| filters.get(&p).copied());
                let was_large = c.before.as_ref().is_some_and(|id| large.contains_key(id));
                if c.blocked.is_none() && was_large && c.mode.is_file() {
                    c.blocked = Some(Why::Lfs);
                }
            }
        }
        Ok(())
    }

    /// Those of `paths` that a program would change on their way.
    pub(super) fn filtered(
        &self,
        paths: &[Vec<u8>],
        within: Option<&Path>,
    ) -> Result<BTreeMap<Vec<u8>, Why>, Fault> {
        let mut found = BTreeMap::new();
        for (path, name) in self.attributes(paths, &["filter"], within)? {
            let why = match name.as_ref() {
                "lfs" => Why::Lfs,
                // Without its program, Git would send it as it is: what is
                // meant to be encrypted would leave in clear.
                n if self.filters.iter().any(|f| f == n) || n.contains("crypt") => Why::Filter,
                _ => continue,
            };
            found.insert(path, why);
        }
        Ok(found)
    }

    /// What `.gitattributes` says of `paths`, for each of `names` it speaks
    /// of. The rules are those of the folder, or of the index `within`.
    pub(super) fn attributes(
        &self,
        paths: &[Vec<u8>],
        names: &[&str],
        within: Option<&Path>,
    ) -> Result<Vec<(Vec<u8>, String)>, Fault> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut c = self.ground.git();
        if let Some(index) = within {
            c.env("GIT_INDEX_FILE", for_git(index));
        }
        c.args(["check-attr", "-z", "--stdin"]);
        if within.is_some() {
            c.arg("--cached");
        }
        c.args(names);
        let out = run_with_input(c, &ended(paths))?.stdout;
        let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
        let said = fields.as_chunks::<3>().0.iter();
        Ok(said
            .filter(|[_, _, value]| *value != b"unspecified")
            .map(|[path, _, value]| (path.to_vec(), String::from_utf8_lossy(value).into_owned()))
            .collect())
    }

    /// What in the project is not an ordinary file, for the person to know.
    pub fn special(&self) -> Result<Special, Fault> {
        let out = self.ground.ask(&LISTING)?;
        let mut special = Special::default();
        let mut files = Vec::new();
        for (tag, _, path, entry) in read_marks(&out) {
            if is_skipped(tag) {
                // In a light copy, most of these are only away.
                if !self.is_light() {
                    special.absent.extend(from_git(path));
                }
            } else if entry.mode == Mode::Submodule {
                special.submodules.extend(from_git(path));
            } else {
                files.push(path.to_vec());
            }
        }
        let not_held = self.names_not_held()?;
        special
            .absent
            .extend(not_held.iter().map(|path| told(path)));
        let filtered = self.filtered(&files, None)?;
        special.lfs = filtered
            .iter()
            .filter(|(_, why)| **why == Why::Lfs)
            .filter_map(|(path, _)| from_git(path))
            .collect();
        Ok(special)
    }

    /// The content [`Changed`] names. [`Fault::Away`] when it is not on this
    /// computer.
    pub fn content(&self, id: &str) -> Result<Vec<u8>, Fault> {
        if !is_commit(id) {
            return Err(Fault::Gone);
        }
        self.is_here(id)?;
        self.ground.ask(&["cat-file", "blob", id])
    }

    /// The files that are not to be published unless the person says so: Git
    /// ignored them here, or was told to not look at them, until what others
    /// changed came. One published is not told any more.
    pub fn unticked(&self) -> Vec<PathBuf> {
        let paths = self.meta.unticked.iter().filter_map(|p| unspelled(p));
        paths.filter_map(|path| from_git(&path)).collect()
    }

    /// A Git command for this copy, for what is not told here.
    pub(super) fn git(&self) -> Command {
        self.ground.git()
    }

    pub(super) fn ask(&self, args: &[&str]) -> Result<Vec<u8>, Fault> {
        self.ground.ask(args)
    }

    pub(super) fn line(&self, args: &[&str]) -> Result<String, Fault> {
        self.ground.line(args)
    }

    pub(super) fn set(&self, key: &str, value: &str) -> Result<(), Fault> {
        self.ground.set(key, value)
    }

    pub(super) fn sweep_locks(&self) {
        self.ground.sweep_locks();
    }

    pub(super) fn save(&mut self) -> Result<(), Fault> {
        self.meta.version = self.meta.format();
        self.meta.write(&self.ground.dir)
    }

    pub(super) fn fetch(
        &self,
        branch: &str,
        to: &str,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        let alone = !self.has_history()?;
        self.ground
            .fetch(&self.address, branch, to, alone, access, on)
    }

    /// Whether a commit is here with all its files, or with all their names in
    /// a light copy. A fetch stopped in the middle can leave one without them.
    pub(super) fn has_whole(&self, commit: &str) -> bool {
        if self.is_light() {
            return self.ground.has_folders(commit);
        }
        self.ask(&["rev-list", "--objects", "--quiet", "--no-walk", commit])
            .is_ok()
    }

    /// Runs Git on an index that is not the one of the person.
    pub(super) fn on_index(
        &self,
        index: &Path,
        args: &[&str],
        input: &[u8],
    ) -> Result<Vec<u8>, Fault> {
        let mut c = self.git();
        c.env("GIT_INDEX_FILE", for_git(index)).args(args);
        Ok(run_with_input(c, input)?.stdout)
    }

    /// What the disk does to names.
    pub(super) fn names(&self) -> Result<Names, Fault> {
        self.names.map_or_else(|| self.ground.names(), Ok)
    }

    /// Has Git take the names Windows cannot write, that stay off the disk.
    pub(super) fn allow_odd_names(&mut self) {
        self.ground.odd_names = true;
        self.meta.odd_names = true;
    }

    /// A new index for a review: removed when dropped.
    pub(super) fn review_index(&self) -> ReviewIndex {
        self.ground.passing(REVIEW)
    }

    /// The folder of Git.
    pub(super) fn git_dir(&self) -> PathBuf {
        self.ground.dir.join(GIT)
    }

    /// A new folder to put files together in.
    pub(super) fn work(&self) -> Result<Passing, Fault> {
        let folder = Passing(self.git_dir().join(format!("{WORK}{}", next())));
        delete_folder(&folder.0)?;
        std::fs::create_dir(&folder.0)?;
        Ok(folder)
    }

    /// A new repository that knows nothing, beside that of the copy, to ask
    /// the host in: [`Copy::git_asking`] works there.
    pub(super) fn asking(&self) -> Result<Passing, Fault> {
        let folder = Passing(self.ground.dir.join(format!("{ASKED}{}", next())));
        delete_folder(&folder.0)?;
        // By hand: it is asked for often, and `git init` takes a while.
        let sha256 = self.line(&["rev-parse", "--verify", BASE])?.len() == 64;
        for part in ["objects", "refs"] {
            std::fs::create_dir_all(folder.0.join(part))?;
        }
        std::fs::write(folder.0.join("HEAD"), "ref: refs/heads/main\n")?;
        let mut settings = setting("core.bare", "true");
        settings += &setting(
            "core.repositoryformatversion",
            if sha256 { "1" } else { "0" },
        );
        if sha256 {
            settings += &setting("extensions.objectformat", "sha256");
        }
        std::fs::write(folder.0.join("config"), settings)?;
        Ok(folder)
    }

    /// Git in a repository made by [`Copy::asking`], that runs nothing
    /// either.
    pub(super) fn git_asking(&self, folder: &Passing) -> Command {
        self.ground.learned.count();
        let mut c = crate::git(&self.ground.dir);
        clean(&mut c);
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(for_git(&self.git_dir().join(NO_HOOKS)));
        let mut dir = OsString::from("--git-dir=");
        dir.push(for_git(&folder.0));
        c.arg("-c").arg(hooks).args(["-c", "gc.auto=0"]).arg(dir);
        c
    }

    /// Whether Git is in the middle of something here.
    pub(super) fn is_busy(&self) -> bool {
        let git = self.ground.dir.join(GIT);
        BUSY.iter().any(|m| git.join(m).exists())
    }
}

/// What Git has in its folder while it is in the middle of something.
pub(super) const BUSY: [&str; 5] = [
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "rebase-merge",
    "rebase-apply",
];

/// A number no other passing file of this VYRON has.
pub(super) fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

const REVIEW: &str = "review-index-";
/// The folder of the files being put together, in that of Git.
const WORK: &str = "take-";
/// The repository the history of a branch is asked in, thrown away after.
pub(super) const ASKED: &str = "vyron-asked-";
/// The ending of a copy that is not whole, or is all online: it is deleted
/// whenever it is found.
pub(super) const PARTIAL: &str = "partial";
pub(super) const LOCK: &str = "lock";

/// The index of a review, apart from that of the person; or another file for
/// a moment.
pub(super) struct ReviewIndex(pub(super) PathBuf);

impl Drop for ReviewIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let mut lock = self.0.clone().into_os_string();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
    }
}

/// A folder for a moment: removed when dropped.
pub(super) struct Passing(pub(super) PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = delete_folder(&self.0);
    }
}

/// A copy being made: what is there goes away unless it is done.
struct Making {
    dir: PathBuf,
    lock_path: PathBuf,
    done: bool,
}

impl Drop for Making {
    fn drop(&mut self) {
        if !self.done {
            let _ = delete_folder(&self.dir);
            let _ = std::fs::remove_file(&self.lock_path);
        }
    }
}

/// What goes with the folder of a copy: `app-1a2b3c4d.lock`.
pub(super) fn beside(dir: &Path, ending: &str) -> PathBuf {
    let mut name = dir.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    PathBuf::from(name)
}

/// Whether a path has the ending of [`beside`].
pub(super) fn ends(path: &Path, ending: &str) -> bool {
    path.extension().is_some_and(|e| e == ending)
}

/// Whether a copy still has its folder of Git, and `folder`, the opened one:
/// without them there is nothing to resume.
fn is_whole(dir: &Path, folder: &str) -> bool {
    dir.join(folder).is_dir() && dir.join(GIT).join("HEAD").is_file()
}

/// What a copy says of itself.
pub(super) fn known(dir: &Path) -> Result<Known, Fault> {
    let meta = Meta::read(dir)?;
    if !is_whole(dir, &meta.folder) {
        return Err(Fault::Gone);
    }
    Ok(Known {
        folder: dir.join(&meta.folder),
        address: meta.address()?,
        branch: meta.branch,
        halfway: meta.taking.is_some(),
        light: meta.parts.is_some(),
        dir: dir.to_path_buf(),
    })
}

/// The lock of a copy, held.
#[derive(Debug)]
pub(super) struct Held(File);

impl Drop for Held {
    fn drop(&mut self) {
        // Closing the file is not enough: a program being started at this
        // moment has it too, for an instant.
        let _ = self.0.unlock();
    }
}

/// Opens and holds the lock of a copy.
pub(super) fn lock(path: &Path) -> Result<Held, Fault> {
    hold(path, false)
}

/// Opens a lock and holds it: alone, or with all those that share it.
pub(super) fn hold(path: &Path, shared: bool) -> Result<Held, Fault> {
    loop {
        let file = File::options()
            .create(true)
            .truncate(false)
            // Some disks only share a lock on a file open to be read.
            .read(true)
            .write(true)
            .open(path)?;
        let held = if shared {
            file.try_lock_shared()
        } else {
            file.try_lock()
        };
        match held {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Fault::InUse),
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
        // Another window may have removed it just before it was held.
        if is_at(&file, path) {
            return Ok(Held(file));
        }
    }
}

/// Whether an open file is still the one at this path.
fn is_at(file: &File, path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let id = |meta: std::fs::Metadata| (meta.dev(), meta.ino());
        let there = std::fs::metadata(path).map(id).ok();
        there.is_some() && there == file.metadata().map(id).ok()
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        path.exists()
    }
}

/// A folder for a new copy, and its lock held.
fn free_place(
    root: &Path,
    address: &Address,
    branch: &str,
) -> Result<(PathBuf, Held, PathBuf), Fault> {
    let digest = Sha256::digest(format!("{}\n{branch}", address.url()));
    let id: String = digest[..4].iter().map(|b| format!("{b:02x}")).collect();
    // Dots stay out: what follows one is an ending here.
    let name = folder_name(address.name()).replace('.', "_");
    free_from(&root.join(format!("{name}-{id}")))
}

/// The first place from `first` on that is free for a copy, `app-1a2b3c4d`,
/// `app-1a2b3c4d-2`…, and its lock held. The name of a copy taken away is
/// not free: what other windows and the state file still say of it would be
/// believed of the new one.
pub(super) fn free_from(first: &Path) -> Result<(PathBuf, Held, PathBuf), Fault> {
    let taken = |dir: &Path| {
        let names = [dir.to_path_buf(), beside(dir, LEAVING), beside(dir, LEFT)];
        names.iter().any(|name| !is_gone(name))
    };
    let mut n = 1;
    loop {
        let dir = match n {
            1 => first.to_path_buf(),
            n => {
                let mut name = first.as_os_str().to_owned();
                name.push(format!("-{n}"));
                PathBuf::from(name)
            }
        };
        n += 1;
        // A copy that was published elsewhere since keeps its first name.
        if taken(&dir) {
            continue;
        }
        let path = beside(&dir, LOCK);
        let lock = lock(&path)?;
        if !taken(&dir) {
            return Ok((dir, lock, path));
        }
    }
}

/// The name of the opened folder: that of the project, as every system can
/// write it, and none that the copy uses.
pub(super) fn folder_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            c if c.is_control() || "<>:\"/\\|?*".contains(c) => '-',
            c => c,
        })
        .take(60)
        .collect();
    out.truncate(out.trim_end_matches(['.', ' ']).len());
    if out.trim_start().is_empty() {
        out = "project".into();
    }
    let taken = [GIT, META, ".git"]
        .iter()
        .any(|t| out.eq_ignore_ascii_case(t));
    if taken || odd_on_windows(&out) {
        out.insert(0, '_');
    }
    out
}

fn pointer() -> String {
    // Relative: the whole can be moved.
    format!("gitdir: ../{GIT}\n")
}

/// A folder only the person can look in.
fn private_folder(path: &Path) -> std::io::Result<()> {
    #[allow(unused_mut, reason = "changed on Unix")]
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(path)
}

/// Makes the folder of Git, set so that it runs nothing and changes nothing
/// in the files. Returns the names of the programs put aside.
fn prepare(
    ground: &Ground,
    address: &Address,
    branch: &str,
    sha256: bool,
) -> Result<Vec<String>, Fault> {
    let folder = ground.dir.join(&ground.folder);
    let git = ground.dir.join(GIT);
    std::fs::create_dir(&folder)?;
    let mut c = crate::git(&ground.dir);
    clean(&mut c);
    let format = if sha256 { "sha256" } else { "sha1" };
    // No template: it could bring hooks.
    c.args(["init", "-q", "--template=", "--separate-git-dir", GIT])
        .arg(format!("--object-format={format}"))
        .arg(format!("--initial-branch={branch}"))
        .args(["--", &ground.folder]);
    run(c)?;
    std::fs::write(folder.join(".git"), pointer())?;
    std::fs::create_dir(git.join(NO_HOOKS))?;
    let no_hooks = format!("../{GIT}/{NO_HOOKS}");
    let fetched = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
    let merge = format!("refs/heads/{branch}");
    let mut settings: Vec<(String, String)> = [
        ("core.hooksPath", no_hooks.as_str()),
        ("core.fsmonitor", "false"),
        ("core.autocrlf", "false"),
        ("core.safecrlf", "false"),
        ("core.longpaths", "true"),
        ("core.sparseCheckout", "false"),
        ("gc.auto", "0"),
        ("maintenance.auto", "false"),
        ("submodule.recurse", "false"),
        ("fetch.recurseSubmodules", "false"),
        ("push.followTags", "false"),
        ("push.recurseSubmodules", "no"),
        // Better no name than one made up from that of the computer.
        ("user.useConfigOnly", "true"),
        ("remote.origin.url", address.url()),
        ("remote.origin.fetch", &fetched),
        ("remote.origin.tagOpt", "--no-tags"),
        (&format!("branch.{branch}.remote"), "origin"),
        (&format!("branch.{branch}.merge"), &merge),
    ]
    .iter()
    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
    .collect();
    let (filters, missing) = ground.quiet_filters();
    settings.extend(missing);
    settings.extend(ground.unset());
    ground.add_settings(&settings)?;
    Ok(filters)
}

/// A setting as the file of Git has it: `core.autocrlf`, or with a name in
/// the middle, `branch.fix/a.remote`.
fn setting(key: &str, value: &str) -> String {
    let quoted = |t: &str| {
        let t = t.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{}\"", t.replace('\n', "\\n"))
    };
    let (section, rest) = key.split_once('.').unwrap_or((key, ""));
    let (middle, name) = match rest.rsplit_once('.') {
        Some((middle, name)) => (format!(" {}", quoted(middle)), name),
        None => (String::new(), rest),
    };
    format!("[{section}{middle}]\n\t{name} = {}\n", quoted(value))
}

/// Writes the files of the commit on the disk, but for those it cannot hold.
fn fill(
    ground: &mut Ground,
    address: &Address,
    names: Option<Names>,
    access: &Access,
    on: OnProgress,
) -> Result<(), Fault> {
    let names = match names {
        Some(names) => names,
        None => ground.names()?,
    };
    if needs_room(names) {
        let out = ground.ask(&["ls-tree", "-r", "-z", "--name-only", "HEAD"])?;
        let paths: Vec<&[u8]> = out.split(|b| *b == 0).filter(|p| !p.is_empty()).collect();
        can_name(&paths)?;
        let (absent, odd) = not_written(&paths, names);
        if !absent.is_empty() {
            ground.odd_names = odd;
            ground.ask(&["read-tree", "HEAD"])?;
            let mut c = ground.git();
            c.args(["update-index", "--skip-worktree", "-z", "--stdin"]);
            run_with_input(c, &ended(&absent))?;
        }
    }
    ground.write_out(address, access, on)
}

/// Whether this disk can lack the place for some names.
pub(super) fn needs_room(names: Names) -> bool {
    names.one_case || names.windows
}

/// Refuses a project with a name that Git itself cannot take here.
pub(super) fn can_name(paths: &[&[u8]]) -> Result<(), Fault> {
    if cfg!(windows)
        && let Some(path) = paths.iter().find(|p| has_drive(p))
    {
        let name = String::from_utf8_lossy(path).into_owned();
        return Err(Fault::BadName(name.into()));
    }
    Ok(())
}

/// The names a disk holds, to know whether it can hold one more.
pub(super) struct Room {
    names: Names,
    files: HashSet<String>,
    folders: HashSet<String>,
}

impl Room {
    pub(super) fn new(names: Names) -> Room {
        Room {
            names,
            files: HashSet::new(),
            folders: HashSet::new(),
        }
    }

    /// Whether this disk cannot write a name at all.
    pub(super) fn is_odd(&self, path: &[u8]) -> bool {
        self.names.windows
            && std::str::from_utf8(path).map_or(true, |p| p.split('/').any(odd_on_windows))
    }

    /// The name as such a disk compares it, if there is a place for it.
    fn place(&self, path: &[u8]) -> Option<String> {
        let name = crate::as_git_writes(&String::from_utf8_lossy(path)).to_lowercase();
        let taken = self.files.contains(&name)
            || self.folders.contains(&name)
            || folders_of(&name).any(|folder| self.files.contains(folder));
        (!taken).then_some(name)
    }

    /// Whether the disk can hold a file beside those it has.
    pub(super) fn can_hold(&self, path: &[u8]) -> bool {
        !self.is_odd(path) && (!self.names.one_case || self.place(path).is_some())
    }

    /// Puts a file there. False when the disk cannot hold it.
    pub(super) fn take(&mut self, path: &[u8]) -> bool {
        if self.is_odd(path) {
            return false;
        }
        if !self.names.one_case {
            return true;
        }
        let Some(name) = self.place(path) else {
            return false;
        };
        for folder in folders_of(&name) {
            if !self.folders.contains(folder) {
                self.folders.insert(folder.to_owned());
            }
        }
        self.files.insert(name);
        true
    }
}

fn folders_of(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(|(i, _)| &name[..i])
}

/// The paths this disk cannot hold beside the others, and whether one of
/// them has a name it cannot write at all.
pub(super) fn not_written(paths: &[&[u8]], names: Names) -> (Vec<Vec<u8>>, bool) {
    let mut room = Room::new(names);
    let (mut absent, mut odd) = (Vec::new(), false);
    for path in paths {
        if !room.take(path) {
            odd |= room.is_odd(path);
            absent.push(path.to_vec());
        }
    }
    (absent, odd)
}

/// Whether a path begins as one of Windows with its drive, `a:b`. Git takes
/// none there, not even to leave it aside.
pub(super) fn has_drive(path: &[u8]) -> bool {
    matches!(path, [drive, b':', ..] if drive.is_ascii_alphabetic())
}

/// Whether Windows cannot write a name, or reads it as another one.
pub(super) fn odd_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_lowercase();
    let port = |start: &str| {
        stem.strip_prefix(start)
            .is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
    };
    let device = matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    );
    // `GIT~1` is the short name of `.git`.
    let short_git = stem
        .strip_prefix("git~")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    device
        || port("com")
        || port("lpt")
        || short_git
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"\\|?*".contains(c))
}

/// Reads an entry of `git status --porcelain=v2 -z`.
fn read_status(entry: &[u8], root: &Path) -> Option<Changed> {
    // The path is last, whatever it holds.
    let fields = |n: usize| -> Option<(Vec<String>, &[u8])> {
        let mut parts = entry.splitn(n + 1, |b| *b == b' ');
        let head = parts
            .by_ref()
            .take(n)
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect();
        Some((head, parts.next()?))
    };
    let mut changed = Changed {
        path: PathBuf::new(),
        change: Change::Modified,
        mode: Mode::File,
        binary: false,
        blocked: None,
        before: None,
        after: None,
        before_size: None,
        after_size: None,
    };
    let raw = match entry.first()? {
        b'?' => {
            let raw = entry.strip_prefix(b"? ")?;
            changed.change = Change::Added;
            if raw.ends_with(b"/") {
                changed.blocked = Some(Why::Repository);
            }
            raw
        }
        b'1' => {
            // `1 XY sub mH mI mW hH hI path`
            let (head, raw) = fields(8)?;
            let (staged, now) = (head[1].chars().next()?, head[1].chars().nth(1)?);
            let known = Mode::read(&head[3]);
            changed.before = known.map(|_| head[6].clone());
            changed.change = match (staged, now) {
                // Added then removed: the host never had it.
                ('A', 'D') => return None,
                ('A', _) | ('.', 'A') => Change::Added,
                (_, 'D') | ('D', _) => Change::Deleted,
                ('T', _) | (_, 'T') => Change::TypeChanged,
                _ => Change::Modified,
            };
            changed.mode = Mode::read(&head[5]).or(known)?;
            if known == Some(Mode::Submodule) || changed.mode == Mode::Submodule {
                changed.blocked = Some(Why::Submodule);
            }
            raw
        }
        b'u' => {
            // `u XY sub m1 m2 m3 mW h1 h2 h3 path`
            let (head, raw) = fields(10)?;
            changed.mode = Mode::read(&head[6]).unwrap_or(Mode::File);
            changed.change = Change::Conflict;
            changed.blocked = Some(Why::Conflict);
            raw
        }
        _ => return None,
    };
    match from_git(raw) {
        Some(path) => changed.path = path,
        None => {
            changed.path = PathBuf::from(String::from_utf8_lossy(raw).into_owned());
            changed.blocked = Some(Why::Name);
        }
    }
    if entry[0] == b'?'
        && let Ok(meta) = std::fs::symlink_metadata(root.join(&changed.path))
    {
        changed.mode = mode_of(&meta);
    }
    Some(changed)
}

pub(super) fn mode_of(meta: &std::fs::Metadata) -> Mode {
    if meta.is_symlink() {
        return Mode::Link;
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o100 != 0 {
        return Mode::Executable;
    }
    Mode::File
}

/// Whether a file is not text, as Git tells it: from its beginning.
pub(super) fn is_binary(path: &Path) -> bool {
    use std::io::Read;
    let mut start = Vec::new();
    File::open(path)
        .and_then(|f| f.take(8_000).read_to_end(&mut start))
        .is_ok()
        && start.contains(&0)
}

/// A path as Git gives it.
pub(super) fn from_git(raw: &[u8]) -> Option<PathBuf> {
    let raw = raw.strip_suffix(b"/").unwrap_or(raw);
    if raw.is_empty() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(raw)))
    }
    #[cfg(not(unix))]
    {
        Some(windows_path(std::str::from_utf8(raw).ok()?).into())
    }
}

/// A path of the project, with the separators of Windows. Put together as a
/// text: `docs` joined with `b:c` would be `b:c`, a place of another disk.
#[cfg(any(not(unix), test))]
fn windows_path(path: &str) -> String {
    let names: Vec<&str> = path.split('/').filter(|name| !name.is_empty()).collect();
    names.join("\\")
}

/// A path as Git takes it; none when it is not one inside the project.
pub(super) fn to_git(path: &Path) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for part in path.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        if !out.is_empty() {
            out.push(b'/');
        }
        #[cfg(unix)]
        out.extend(std::os::unix::ffi::OsStrExt::as_bytes(part));
        #[cfg(not(unix))]
        out.extend(part.to_str()?.as_bytes());
    }
    (!out.is_empty()).then_some(out)
}

/// A path in a text, whatever its bytes: `%` and those that are no text are
/// written `%25`.
pub(super) fn spelled(path: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for part in path.utf8_chunks() {
        out.push_str(&part.valid().replace('%', "%25"));
        for byte in part.invalid() {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The path [`spelled`] wrote; none when it did not.
pub(super) fn unspelled(text: &str) -> Option<Vec<u8>> {
    let mut parts = text.split('%');
    let mut path = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let code = part.get(..2)?;
        path.push(u8::from_str_radix(code, 16).ok()?);
        path.extend(part.as_bytes().get(2..)?);
    }
    (!path.is_empty()).then_some(path)
}

/// The paths, each ended by a zero.
pub(super) fn ended<P: AsRef<[u8]>>(paths: &[P]) -> Vec<u8> {
    let mut out = Vec::new();
    for path in paths {
        out.extend(path.as_ref());
        out.push(0);
    }
    out
}

/// Renames, with a little patience on Windows, where another program can
/// hold a file for a moment.
pub(super) fn rename(from: &Path, to: &Path) -> Result<(), Fault> {
    let mut left = if cfg!(windows) { 20 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if left == 0 => return Err(e.into()),
            Err(_) => left -= 1,
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Removes a folder and all it holds, if it is there. Git makes its files
/// read-only, which stops Windows; a read-only folder stops the others.
pub(super) fn delete_folder(folder: &Path) -> Result<(), Fault> {
    let gone = || std::fs::symlink_metadata(folder).is_err();
    if gone() || std::fs::remove_dir_all(folder).is_ok() || gone() {
        return Ok(());
    }
    let mut folders = vec![folder.to_path_buf()];
    while let Some(f) = folders.pop() {
        writable(&f);
        for entry in std::fs::read_dir(&f).into_iter().flatten().flatten() {
            // A link is not followed.
            match entry.file_type() {
                Ok(t) if t.is_dir() => folders.push(entry.path()),
                Ok(t) if t.is_file() && cfg!(windows) => writable(&entry.path()),
                _ => {}
            }
        }
    }
    let mut left = if cfg!(windows) { 20 } else { 1 };
    loop {
        match std::fs::remove_dir_all(folder) {
            Ok(()) => return Ok(()),
            Err(_) if gone() => return Ok(()),
            Err(e) if left == 0 => return Err(e.into()),
            Err(_) => left -= 1,
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(unix)]
pub(super) fn writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
#[allow(
    clippy::permissions_set_readonly_false,
    reason = "outside Unix, it is that of the file alone"
)]
pub(super) fn writable(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut permissions = meta.permissions();
        permissions.set_readonly(false);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::online::{Sent, Target};

    /// Where Git would work for a copy that is in `dir`.
    pub(in crate::online) fn ground_in(dir: &Path) -> Ground {
        Ground {
            dir: dir.to_owned(),
            folder: "app".into(),
            odd_names: false,
            given: Vec::new(),
            light: false,
            learned: Learned::default(),
        }
    }

    #[test]
    fn a_folder_has_the_name_of_the_project_on_every_system() {
        for (name, folder) in [
            ("app", "app"),
            ("app.js", "app.js"),
            (".github", ".github"),
            ("git", "git"),
            ("Vyron-Git", "_Vyron-Git"),
            (".git", "_.git"),
            ("online.toml", "_online.toml"),
            ("aux", "_aux"),
            ("a:b?", "a-b-"),
            ("end. .", "end"),
            ("...", "project"),
        ] {
            assert_eq!(folder_name(name), folder, "{name}");
            // Read back from the copy, it is checked the same way.
            assert_eq!(folder_name(folder), folder, "{name}");
        }
        assert_eq!(folder_name(&"x".repeat(300)).len(), 60);
    }

    #[test]
    fn names_that_windows_cannot_write() {
        for name in [
            "aux", "AUX.txt", "com1", "Lpt9.md", "nul .txt", "a:b", "a?", "end.", "end ", "git~1",
            "GIT~2", "a\\b", "a\u{1}",
        ] {
            assert!(odd_on_windows(name), "{name}");
        }
        for name in [
            "auxiliary",
            "com",
            "com10",
            "console.rs",
            "a b",
            "git",
            "git~",
            "\u{e9}",
        ] {
            assert!(!odd_on_windows(name), "{name}");
        }
    }

    #[test]
    fn a_name_that_begins_with_a_drive_is_told() {
        for name in ["a:b", "C:/x", "z:"] {
            assert!(has_drive(name.as_bytes()), "{name}");
        }
        for name in ["ab:c", "d/a:b", "1:2", "a", ""] {
            assert!(!has_drive(name.as_bytes()), "{name}");
        }
    }

    #[test]
    fn a_name_like_a_drive_keeps_its_folder_on_windows() {
        assert_eq!(windows_path("docs/b:c"), r"docs\b:c");
        assert_eq!(windows_path("docs/a/b.txt"), r"docs\a\b.txt");
        assert_eq!(windows_path("root"), "root");
        // Whatever the system, its folder is still the first of its names.
        let path = from_git(b"docs/b:c").unwrap();
        assert_eq!(path.components().count(), 2);
        assert!(path.starts_with("docs"), "{}", path.display());
    }

    #[test]
    fn a_setting_is_written_as_git_reads_it() {
        assert_eq!(setting("gc.auto", "0"), "[gc]\n\tauto = \"0\"\n");
        assert_eq!(
            setting("branch.fix/a.b.remote", "a \\ \"b\"; #c"),
            "[branch \"fix/a.b\"]\n\tremote = \"a \\\\ \\\"b\\\"; #c\"\n"
        );
    }

    #[test]
    fn what_the_copy_keeps_is_not_believed_blindly() {
        let dir = std::env::temp_dir().join(format!("vyron-meta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta = Meta {
            version: VERSION,
            url: "https://git.example.com/nora/app.git".into(),
            kind: Kind::Other,
            branch: "main".into(),
            default_branch: "main".into(),
            folder: "app".into(),
            odd_names: false,
            local: false,
            pending: None,
            taking: None,
            settling: None,
            loose: Vec::new(),
            unticked: BTreeSet::new(),
            parts: None,
        };
        meta.write(&dir).unwrap();
        assert_eq!(Meta::read(&dir), Ok(meta.clone()));
        let mut bad = meta.clone();
        bad.folder = "../../home".into();
        bad.write(&dir).unwrap();
        assert_eq!(Meta::read(&dir), Err(Fault::Gone));
        let mut bad = meta.clone();
        bad.branch = "--upload-pack=x y".into();
        bad.write(&dir).unwrap();
        assert_eq!(Meta::read(&dir), Err(Fault::Gone));
        let mut newer = meta.clone();
        newer.version = VERSION + 1;
        newer.write(&dir).unwrap();
        assert_eq!(Meta::read(&dir), Err(Fault::Newer));
        // What is half done, or only here: an older VYRON must say no.
        assert_eq!(meta.format(), FIRST_VERSION);
        let id = "a1".repeat(20);
        let sides = Sides {
            mine: "your version".into(),
            before: "before".into(),
            online: "online".into(),
        };
        let taking = Taking {
            was: id.clone(),
            base: id.clone(),
            to: id.clone(),
            to_base: id.clone(),
            before: id.clone(),
            online: id.clone(),
            aside: 3,
            result: id.clone(),
            written: id.clone(),
            branch: "fix".into(),
            to_branch: "main".into(),
            apart: true,
            target: None,
            forth: false,
            sides: sides.clone(),
            asked: Some(Parts::default()),
            then: None,
        };
        let settling = Settling {
            aside: 3,
            was: id.clone(),
            base: id.clone(),
            branch: "fix".into(),
            at: id.clone(),
            result: id.clone(),
            forth: true,
            sides,
            aside_alone: true,
            alone: false,
            asked: Some(Parts::default()),
        };
        let loose = Loose {
            aside: 2,
            against: id.clone(),
        };
        let mut half = meta.clone();
        half.unticked.insert("a.txt".into());
        assert_eq!(half.format(), WORK_VERSION);
        let mut half = meta.clone();
        half.taking = Some(taking);
        assert_eq!(half.format(), WORK_VERSION);
        half.taking.as_mut().unwrap().then = Some(settling.clone());
        half.settling = Some(settling);
        half.loose = vec![loose.clone(), loose];
        half.unticked = BTreeSet::from([spelled(b"50%25 \xff.txt"), "é.txt".into()]);
        half.write(&dir).unwrap();
        assert_eq!(Meta::read(&dir), Ok(half.clone()));
        type Spoil = fn(&mut Meta);
        let spoil: [Spoil; 11] = [
            |m| m.taking.as_mut().unwrap().to = "--all".into(),
            |m| m.taking.as_mut().unwrap().written = "HEAD".into(),
            |m| m.taking.as_mut().unwrap().to_branch = "-x".into(),
            |m| {
                let taking = m.taking.as_mut().unwrap();
                taking.then.as_mut().unwrap().was = "HEAD".into();
            },
            |m| m.settling.as_mut().unwrap().at = "HEAD".into(),
            |m| m.settling.as_mut().unwrap().result = String::new(),
            |m| m.settling.as_mut().unwrap().branch = "a..b".into(),
            |m| m.loose[1].against = "main".into(),
            |m| {
                let asked = m.taking.as_mut().unwrap().asked.as_mut().unwrap();
                asked.files.insert("../a".into());
            },
            |m| {
                let asked = m.settling.as_mut().unwrap().asked.as_mut().unwrap();
                asked.folders.insert("/a".into());
            },
            |m| {
                m.unticked.insert("50%".into());
            },
        ];
        for spoil in spoil {
            let mut bad = half.clone();
            spoil(&mut bad);
            bad.write(&dir).unwrap();
            assert_eq!(Meta::read(&dir), Err(Fault::Gone));
        }
        // A folder of this computer, without the mark of the tests.
        let mut local = meta;
        local.url = "file:///srv/app.git".into();
        assert_eq!(local.address(), Err(Fault::Gone));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_path_is_written_whatever_its_bytes() {
        for path in [
            &b"src/lib.rs"[..],
            b"100%.txt",
            b"%41",
            b"\xff\xe9 \n",
            "é".as_bytes(),
        ] {
            assert_eq!(unspelled(&spelled(path)).as_deref(), Some(path));
        }
        assert_eq!(spelled("é%\u{fffd}".as_bytes()), "é%25\u{fffd}");
        for text in ["", "%", "%4", "%zz", "a%é"] {
            assert_eq!(unspelled(text), None, "{text}");
        }
    }

    /// Makes, without writing them on the disk, files whose names it may
    /// refuse.
    pub(in crate::online) fn host_with(dir: &Path, names: &[&str]) {
        let git = |args: &[&str], input: &str| {
            let mut c = crate::git(dir);
            clean(&mut c);
            c.args([
                "-c",
                "core.protectNTFS=false",
                "-c",
                "core.ignoreCase=false",
            ])
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(args);
            let out = run_with_input(c, input.as_bytes()).unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        std::fs::create_dir_all(dir).unwrap();
        git(&["init", "-q", "--bare", "-b", "main"], "");
        let mut entries = String::new();
        for name in names {
            let id = git(&["hash-object", "-w", "--stdin"], &format!("{name}\n"));
            entries.push_str(&format!("100644 {id}\t{name}\0"));
        }
        git(&["update-index", "-z", "--index-info"], &entries);
        let tree = git(&["write-tree"], "");
        let commit = git(&["commit-tree", &tree], "Names");
        git(&["update-ref", "refs/heads/main", &commit], "");
    }

    #[test]
    fn the_names_a_disk_cannot_hold_stay_on_the_host() {
        let dir = std::env::temp_dir().join(format!("vyron-names-{}", std::process::id()));
        let _ = delete_folder(&dir);
        let host = dir.join("app.git");
        let names = [
            "README",
            // Git takes no name that begins with a drive on Windows.
            if cfg!(windows) { "ab:c" } else { "a:b" },
            "aux.txt",
            "d/Foo",
            "d/foo",
            "file",
            "file2",
            "folder/in",
            "readme",
            "FOLDER",
        ];
        host_with(&host, &names);
        let address = Address::for_tests(&host);
        let windows = Names {
            one_case: true,
            windows: true,
        };
        let mut go = |_: crate::online::Progress| true;
        let mut copy = Copy::open_with(
            &dir.join("place"),
            &address,
            "main",
            &Access::Own,
            Some(windows),
            &mut go,
        )
        .unwrap();
        copy.set_identity("Nora Petit", "nora@example.com").unwrap();
        // In the order of Git, the first one of a name is kept.
        // Compared as paths: Windows writes them with its own mark.
        let absent = copy.special().unwrap().absent;
        let wanted = [names[1], "aux.txt", "d/foo", "folder/in", "readme"];
        assert_eq!(absent, wanted.map(PathBuf::from));
        assert!(copy.folder().join("d/Foo").is_file());
        assert!(!copy.folder().join("aux.txt").exists());
        // Not here, but not deleted.
        assert_eq!(copy.changed().unwrap(), []);
        std::fs::write(copy.folder().join("file"), "changed\n").unwrap();
        let review = copy
            .review(&["file".into()], &[], "A file", Target::New("fix".into()))
            .unwrap();
        assert_eq!(review.files().len(), 1);
        let sent = copy.publish(review.confirm(), &Access::Own, &mut go);
        assert!(matches!(sent, Sent::Done(_)), "{sent:?}");
        assert_eq!(copy.changed().unwrap(), []);
        let mut c = crate::git(&host);
        clean(&mut c);
        c.args(["diff", "--name-only", "main", "fix"]);
        let out = run(c).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "file\n");
        // And the same once it is opened again.
        let place = copy.dir().to_path_buf();
        drop(copy);
        let copy = Copy::resume(&place).unwrap();
        assert_eq!(copy.changed().unwrap(), []);
        assert_eq!(copy.special().unwrap().absent.len(), 5);
        // Those that are not here are no work of the person either.
        assert_eq!(
            copy.unpublished().unwrap().hidden,
            <[PathBuf; 0]>::default()
        );
        let removed = copy.remove(None, true, &mut |_| Err("no Trash here".into()));
        assert_eq!(removed, Ok(crate::online::Removed::Deleted));
        delete_folder(&dir).unwrap();
    }
}
