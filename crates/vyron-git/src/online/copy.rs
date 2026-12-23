//! The light copy of an online project: opening it, coming back to it, what
//! changed in it, and taking it away.
//!
//! In the folder the caller gives, each copy has:
//!
//! ```text
//! app-1a2b3c4d.lock      held by the window that uses the copy
//! app-1a2b3c4d/
//!     online.toml        where it comes from
//!     vyron-git/         the folder of Git, without the history
//!     app/               the opened folder
//! ```

use super::access::{armed, clean, fault, is_commit, long, ready};
use super::address::Address;
use super::{Access, Fault, Kind, OnProgress, Step, Why, branches};
use crate::{Change, run_in_own as run, run_in_own_with_input as run_with_input};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// The folder of Git, in that of the copy.
const GIT: &str = "vyron-git";
/// What the copy knows of itself.
const META: &str = "online.toml";
/// The format of [`META`].
const VERSION: u32 = 1;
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

/// The work of a copy that the host does not have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unpublished {
    /// The files changed.
    pub files: Vec<PathBuf>,
    /// The commits made here by hand, put aside ones included.
    pub commits: usize,
    /// It is not known whether the last publication arrived.
    pub pending: bool,
    /// The folders of other repositories that hold something: VYRON does not
    /// look in them, and cannot tell whether it is anywhere else.
    pub inside: Vec<PathBuf>,
    /// The files and folders Git ignores: they were never to be published,
    /// but they go away with the copy too. So does what Git keeps of the
    /// other repositories, whose folders are here too.
    pub ignored: Vec<PathBuf>,
}

impl Unpublished {
    /// Nothing would be lost, what Git ignores apart.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.commits == 0 && !self.pending && self.inside.is_empty()
    }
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
        let sound = pending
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

    fn address(&self) -> Result<Address, Fault> {
        Address::stored(&self.url, self.kind, self.local).ok_or(Fault::Gone)
    }
}

/// Where Git works for a copy: from the folder that holds both its own and
/// the opened one, so that nothing in the opened folder tells it what to do.
#[derive(Debug, Clone)]
struct Ground {
    dir: PathBuf,
    folder: String,
    odd_names: bool,
}

impl Ground {
    fn git(&self) -> Command {
        let mut c = crate::git(&self.dir);
        clean(&mut c);
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(self.dir.join(GIT).join(NO_HOOKS));
        c.arg("-c").arg(hooks);
        if self.odd_names {
            // These names are read and given back, never written on the disk.
            c.args(["-c", "core.protectNTFS=false"]);
        }
        c.arg(format!("--git-dir={GIT}"))
            .arg(format!("--work-tree={}", self.folder))
            .arg("--literal-pathspecs");
        c
    }

    /// What Git prints for `args`.
    fn ask(&self, args: &[&str]) -> Result<Vec<u8>, Fault> {
        let mut c = self.git();
        c.args(args);
        Ok(run(c)?.stdout)
    }

    /// One line of it, or an empty one.
    fn line(&self, args: &[&str]) -> Result<String, Fault> {
        let out = self.ask(args)?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), Fault> {
        self.ask(&["config", key, value]).map(|_| ())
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

    /// Brings the last commit of a branch, and it alone, under the name
    /// `to`. Always so: without a depth, Git would bring all the history of
    /// a branch merged since.
    fn fetch(
        &self,
        address: &Address,
        branch: &str,
        to: &str,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        let mut c = armed(self.git(), address, access)?;
        c.args(["fetch", "--progress", "--depth", "1", "--no-tags"])
            .args(["--no-recurse-submodules", "--no-write-fetch-head"])
            .args(["--no-auto-maintenance", "--", address.url()])
            .arg(format!("+refs/heads/{branch}:{to}"));
        let said = long(c, access, Step::Asking, on)?;
        if said.ok {
            return Ok(());
        }
        if said.err.contains("couldn't find remote ref") {
            return Err(Fault::NoBranch(branch.to_owned()));
        }
        Err(fault(&said.err))
    }
}

/// What the disk does to names.
#[derive(Debug, Clone, Copy)]
struct Names {
    /// `README` and `readme` are one file.
    one_case: bool,
    /// The rules of Windows.
    windows: bool,
}

/// An online project on the disk. While it exists, no other window can open
/// the same copy.
#[derive(Debug)]
pub struct Copy {
    ground: Ground,
    address: Address,
    pub(super) meta: Meta,
    /// The programs files would be given to, which are not run.
    filters: Vec<String>,
    lock_path: PathBuf,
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

    fn open_with(
        root: &Path,
        address: &Address,
        branch: &str,
        access: &Access,
        names: Option<Names>,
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
        };
        let sha256 = commit.len() == 64;
        let filters = prepare(&ground, &address, branch, sha256)?;
        let tracking = format!("refs/remotes/origin/{branch}");
        ground.fetch(&address, branch, &tracking, access, on)?;
        // The branch may have moved since the list: what came is the base.
        let commit = ground.line(&["rev-parse", "--verify", &tracking])?;
        ground.ask(&["update-ref", &format!("refs/heads/{branch}"), &commit])?;
        ground.ask(&["update-ref", BASE, &commit])?;
        fill(&mut ground, names, access, on)?;
        let meta = Meta {
            version: VERSION,
            url: address.url().to_owned(),
            kind: address.kind(),
            branch: branch.to_owned(),
            default_branch: remote.default,
            folder: ground.folder.clone(),
            odd_names: ground.odd_names,
            local: address.url().starts_with("file://"),
            pending: None,
        };
        meta.write(&making.dir)?;
        rename(&making.dir, &dir)?;
        making.done = true;
        ground.dir = dir;
        Ok(Copy {
            ground,
            address,
            meta,
            filters,
            lock_path: making.lock_path.clone(),
            _lock: lock,
        })
    }

    /// Opens a copy made before, from its folder. Nothing is asked of the
    /// host. When a publication was cut short, [`Copy::is_pending`] says so:
    /// [settle](Copy::settle) it.
    pub fn resume(dir: &Path) -> Result<Copy, Fault> {
        ready()?;
        let dir = std::path::absolute(dir)?;
        if !dir.join(META).is_file() {
            return Err(Fault::Gone);
        }
        let lock_path = beside(&dir, LOCK);
        let lock = lock(&lock_path)?;
        let meta = Meta::read(&dir)?;
        let address = meta.address()?;
        let ground = Ground {
            dir,
            folder: meta.folder.clone(),
            odd_names: meta.odd_names,
        };
        let folder = ground.dir.join(&ground.folder);
        if !folder.is_dir() || !ground.dir.join(GIT).join("HEAD").is_file() {
            return Err(Fault::Gone);
        }
        // The person may have lost it with a command: Git finds its folder
        // again. One that is there is theirs.
        if std::fs::symlink_metadata(folder.join(".git")).is_err() {
            std::fs::write(folder.join(".git"), pointer())?;
        }
        // What a review cut short left.
        for entry in std::fs::read_dir(ground.dir.join(GIT))?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(REVIEW) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let (filters, missing) = ground.quiet_filters();
        for (key, value) in missing {
            ground.set(&key, &value)?;
        }
        Ok(Copy {
            ground,
            address,
            meta,
            filters,
            lock_path,
            _lock: lock,
        })
    }

    /// The copies in `root`, used by a window or not.
    pub fn list(root: &Path) -> Vec<Known> {
        let mut found: Vec<Known> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|dir| dir.extension().is_none_or(|e| e != PARTIAL))
            .filter_map(|dir| {
                let meta = Meta::read(&dir).ok()?;
                Some(Known {
                    folder: dir.join(&meta.folder),
                    address: meta.address().ok()?,
                    branch: meta.branch,
                    dir,
                })
            })
            .collect();
        found.sort_by(|a, b| a.dir.cmp(&b.dir));
        found
    }

    /// Takes away what a VYRON stopped in the middle left in `root`: copies
    /// never finished, never one that is.
    pub fn sweep(root: &Path) {
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != PARTIAL) {
                continue;
            }
            let lock_path = path.with_extension(LOCK);
            if let Ok(held) = lock(&lock_path) {
                let _ = delete_folder(&path);
                if !path.with_extension("").exists() {
                    let _ = std::fs::remove_file(&lock_path);
                }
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
        let out = self.ground.ask(&[
            "status",
            "--porcelain=v2",
            "-z",
            "-uall",
            "--no-renames",
            "--ignore-submodules=all",
        ])?;
        let root = self.folder();
        let mut found: BTreeMap<PathBuf, Changed> = BTreeMap::new();
        let same = self.same_bytes(&out);
        for entry in out.split(|b| *b == 0).filter(|e| !e.is_empty()) {
            if same.contains(entry) {
                continue;
            }
            if let Some(changed) = read_status(entry, &root) {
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
        Ok(list)
    }

    /// Those of the entries of `git status` whose file is, byte for byte, the
    /// one that came. Git calls it changed when a rule of `.gitattributes`
    /// says that its lines end otherwise: nobody touched it.
    fn same_bytes<'a>(&self, status: &'a [u8]) -> HashSet<&'a [u8]> {
        let (mut entries, mut input) = (Vec::new(), Vec::new());
        for entry in status.split(|b| *b == 0) {
            // `1 .M N... mH mI mW hH hI path`
            let parts: Vec<&[u8]> = entry.splitn(9, |b| *b == b' ').collect();
            let [b"1", b".M", _, _, was, is, _, id, path] = parts[..] else {
                continue;
            };
            // Git reads one name in each line.
            if was == is && was.starts_with(b"100") && !path.contains(&b'\n') {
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
    /// the index `within`.
    pub(super) fn block(&self, list: &mut [Changed], within: Option<&Path>) -> Result<(), Fault> {
        let paths: Vec<Vec<u8>> = list
            .iter()
            // One deleted sends nothing.
            .filter(|c| c.change != Change::Deleted && c.mode != Mode::Link)
            .filter_map(|c| to_git(&c.path))
            .collect();
        let filters = self.filtered(&paths, within)?;
        for c in list {
            if c.blocked.is_none() && c.change != Change::Deleted {
                c.blocked = to_git(&c.path).and_then(|p| filters.get(&p).copied());
            }
        }
        Ok(())
    }

    /// Those of `paths` that a program would change on their way.
    fn filtered(
        &self,
        paths: &[Vec<u8>],
        within: Option<&Path>,
    ) -> Result<BTreeMap<Vec<u8>, Why>, Fault> {
        let mut found = BTreeMap::new();
        if paths.is_empty() {
            return Ok(found);
        }
        let mut c = self.ground.git();
        if let Some(index) = within {
            c.env("GIT_INDEX_FILE", index);
        }
        c.args(["check-attr", "-z", "--stdin"]);
        if within.is_some() {
            c.arg("--cached");
        }
        c.arg("filter");
        let out = run_with_input(c, &ended(paths))?.stdout;
        let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
        for [path, _, name] in fields.as_chunks::<3>().0 {
            let name = String::from_utf8_lossy(name);
            let why = match name.as_ref() {
                "lfs" => Why::Lfs,
                // Without its program, Git would send it as it is: what is
                // meant to be encrypted would leave in clear.
                n if self.filters.iter().any(|f| f == n) || n.contains("crypt") => Why::Filter,
                _ => continue,
            };
            found.insert(path.to_vec(), why);
        }
        Ok(found)
    }

    /// What in the project is not an ordinary file, for the person to know.
    pub fn special(&self) -> Result<Special, Fault> {
        let out = self.ground.ask(&["ls-files", "-s", "-t", "-z"])?;
        let mut special = Special::default();
        let mut files = Vec::new();
        for entry in out.split(|b| *b == 0) {
            // `H 100644 <hash> 0\t<path>`
            let Some(tab) = entry.iter().position(|b| *b == b'\t') else {
                continue;
            };
            let head = String::from_utf8_lossy(&entry[..tab]);
            let path = &entry[tab + 1..];
            if head.starts_with("S ") {
                special.absent.extend(from_git(path));
            } else if head[1..].trim_start().starts_with("160000") {
                special.submodules.extend(from_git(path));
            } else {
                files.push(path.to_vec());
            }
        }
        let filtered = self.filtered(&files, None)?;
        special.lfs = filtered
            .iter()
            .filter(|(_, why)| **why == Why::Lfs)
            .filter_map(|(path, _)| from_git(path))
            .collect();
        Ok(special)
    }

    /// The content [`Changed`] names.
    pub fn content(&self, id: &str) -> Result<Vec<u8>, Fault> {
        if !is_commit(id) {
            return Err(Fault::Gone);
        }
        self.ground.ask(&["cat-file", "blob", id])
    }

    /// The work the host does not have.
    pub fn unpublished(&self) -> Result<Unpublished, Fault> {
        let files = self.changed()?.into_iter().map(|c| c.path).collect();
        let stash = self.ground.ask(&["rev-parse", "-q", "--verify", STASH]);
        let mut args = vec!["rev-list", "--count", "--branches", "--tags"];
        // None on a branch just begun, without a commit.
        if self
            .ground
            .ask(&["rev-parse", "-q", "--verify", "HEAD"])
            .is_ok()
        {
            args.push("HEAD");
        }
        if stash.is_ok() {
            args.push(STASH);
        }
        args.extend(["--not", BASE, "--remotes=origin"]);
        let commits = self.ground.line(&args)?;
        let out = self
            .ground
            .ask(&["status", "--porcelain=v2", "-z", "--ignored"])?;
        let mut ignored: Vec<PathBuf> = out
            .split(|b| *b == 0)
            .filter_map(|e| from_git(e.strip_prefix(b"! ")?))
            .collect();
        let inside = self.filled_submodules()?;
        ignored.extend(self.kept_submodules());
        Ok(Unpublished {
            files,
            commits: commits.parse().map_err(|_| Fault::Gone)?,
            pending: self.is_pending(),
            inside,
            ignored,
        })
    }

    /// The folders of the submodules that are not empty any more. Git is not
    /// asked what is in them: their settings are not those of VYRON, and
    /// could have it run something.
    fn filled_submodules(&self) -> Result<Vec<PathBuf>, Fault> {
        let out = self.ground.ask(&["ls-files", "-s", "-z"])?;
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
    fn kept_submodules(&self) -> Vec<PathBuf> {
        let top = self.ground.dir.join(GIT).join("modules");
        let (mut found, mut left) = (Vec::new(), vec![top.clone()]);
        while let Some(dir) = left.pop() {
            if dir != top && dir.join("HEAD").is_file() {
                found.extend(dir.strip_prefix(&top).ok().map(Path::to_path_buf));
                continue;
            }
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    left.push(entry.path());
                }
            }
        }
        found.sort();
        found
    }

    /// Takes the copy away from this computer; the host keeps the project.
    /// Refused with [`Fault::Unpublished`] while there is work that is
    /// nowhere else, and then nothing is touched: resume the copy.
    pub fn remove(self) -> Result<(), Fault> {
        if !self.unpublished()?.is_empty() {
            return Err(Fault::Unpublished);
        }
        // First under the name of what is not whole: if a file is in use,
        // either nothing happens, or the rest is swept later.
        let gone = beside(&self.ground.dir, PARTIAL);
        delete_folder(&gone)?;
        rename(&self.ground.dir, &gone).map_err(|fault| match fault {
            // It has its folder in the copy, or a file of it open.
            Fault::Disk(e) if cfg!(windows) => Fault::Used(e),
            fault => fault,
        })?;
        let removed = delete_folder(&gone);
        if removed.is_ok() {
            let _ = std::fs::remove_file(&self.lock_path);
        }
        removed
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

    pub(super) fn save(&self) -> Result<(), Fault> {
        self.meta.write(&self.ground.dir)
    }

    pub(super) fn fetch(
        &self,
        branch: &str,
        to: &str,
        access: &Access,
        on: OnProgress,
    ) -> Result<(), Fault> {
        self.ground.fetch(&self.address, branch, to, access, on)
    }

    /// A new index for a review: removed when dropped.
    pub(super) fn review_index(&self) -> ReviewIndex {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ReviewIndex(self.ground.dir.join(GIT).join(format!("{REVIEW}{n}")))
    }

    /// Whether Git is in the middle of something here.
    pub(super) fn is_busy(&self) -> bool {
        const MARKS: &[&str] = &[
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-merge",
            "rebase-apply",
        ];
        let git = self.ground.dir.join(GIT);
        MARKS.iter().any(|m| git.join(m).exists())
    }
}

const STASH: &str = "refs/stash";
const REVIEW: &str = "review-index-";
const PARTIAL: &str = "partial";
const LOCK: &str = "lock";

/// The index of a review, apart from that of the person.
pub(super) struct ReviewIndex(pub(super) PathBuf);

impl Drop for ReviewIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let mut lock = self.0.clone().into_os_string();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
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
fn beside(dir: &Path, ending: &str) -> PathBuf {
    let mut name = dir.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    PathBuf::from(name)
}

/// The lock of a copy, held.
#[derive(Debug)]
struct Held(File);

impl Drop for Held {
    fn drop(&mut self) {
        // Closing the file is not enough: a program being started at this
        // moment has it too, for an instant.
        let _ = self.0.unlock();
    }
}

/// Opens and holds the lock of a copy.
fn lock(path: &Path) -> Result<Held, Fault> {
    loop {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Fault::InUse),
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
        // Another window may have removed it just before it was held.
        if path.exists() {
            return Ok(Held(file));
        }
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
    let mut n = 1;
    loop {
        let dir = root.join(match n {
            1 => format!("{name}-{id}"),
            n => format!("{name}-{id}-{n}"),
        });
        n += 1;
        // A copy that was published elsewhere since keeps its first name.
        if dir.exists() {
            continue;
        }
        let path = beside(&dir, LOCK);
        let lock = lock(&path)?;
        if !dir.exists() {
            return Ok((dir, lock, path));
        }
    }
}

/// The name of the opened folder: that of the project, as every system can
/// write it, and none that the copy uses.
fn folder_name(name: &str) -> String {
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
    names: Option<Names>,
    access: &Access,
    on: OnProgress,
) -> Result<(), Fault> {
    let names = match names {
        Some(names) => names,
        None => Names {
            // Git looked at the disk when it made its folder.
            one_case: ground.line(&[
                "config",
                "--type=bool",
                "--default=false",
                "core.ignorecase",
            ])? == "true",
            windows: cfg!(windows),
        },
    };
    if names.one_case || names.windows {
        let out = ground.ask(&["ls-tree", "-r", "-z", "--name-only", "HEAD"])?;
        let paths: Vec<&[u8]> = out.split(|b| *b == 0).filter(|p| !p.is_empty()).collect();
        if cfg!(windows)
            && let Some(path) = paths.iter().find(|p| has_drive(p))
        {
            let name = String::from_utf8_lossy(path).into_owned();
            return Err(Fault::BadName(name.into()));
        }
        let (absent, odd) = not_written(&paths, names);
        if !absent.is_empty() {
            ground.odd_names = odd;
            ground.ask(&["read-tree", "HEAD"])?;
            let mut c = ground.git();
            c.args(["update-index", "--skip-worktree", "-z", "--stdin"]);
            run_with_input(c, &ended(&absent))?;
        }
    }
    let mut c = ground.git();
    c.args(["read-tree", "--reset", "-u", "-v", "HEAD"]);
    let said = long(c, access, Step::Writing, on)?;
    if said.ok {
        Ok(())
    } else {
        Err(fault(&said.err))
    }
}

/// The paths this disk cannot hold beside the others, and whether one of
/// them has a name it cannot write at all.
fn not_written(paths: &[&[u8]], names: Names) -> (Vec<Vec<u8>>, bool) {
    let mut files: HashSet<String> = HashSet::new();
    let mut folders: HashSet<String> = HashSet::new();
    let (mut absent, mut odd) = (Vec::new(), false);
    for path in paths {
        let text = String::from_utf8_lossy(path);
        if names.windows
            && (std::str::from_utf8(path).is_err() || text.split('/').any(odd_on_windows))
        {
            odd = true;
            absent.push(path.to_vec());
            continue;
        }
        if !names.one_case {
            continue;
        }
        let name = crate::as_git_writes(&text).to_lowercase();
        let above: Vec<&str> = name.match_indices('/').map(|(i, _)| &name[..i]).collect();
        let taken = files.contains(&name)
            || folders.contains(&name)
            || above.iter().any(|f| files.contains(*f));
        if taken {
            absent.push(path.to_vec());
            continue;
        }
        for folder in above {
            if !folders.contains(folder) {
                folders.insert(folder.to_owned());
            }
        }
        files.insert(name);
    }
    (absent, odd)
}

/// Whether a path begins as one of Windows with its drive, `a:b`. Git takes
/// none there, not even to leave it aside.
fn has_drive(path: &[u8]) -> bool {
    matches!(path, [drive, b':', ..] if drive.is_ascii_alphabetic())
}

/// Whether Windows cannot write a name, or reads it as another one.
fn odd_on_windows(name: &str) -> bool {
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
            let (_, raw) = fields(10)?;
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

fn mode_of(meta: &std::fs::Metadata) -> Mode {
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
fn is_binary(path: &Path) -> bool {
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
        Some(std::str::from_utf8(raw).ok()?.split('/').collect())
    }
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

/// The paths, each ended by a zero.
pub(super) fn ended(paths: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for path in paths {
        out.extend(path);
        out.push(0);
    }
    out
}

/// Renames, with a little patience on Windows, where another program can
/// hold a file for a moment.
fn rename(from: &Path, to: &Path) -> Result<(), Fault> {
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
fn delete_folder(folder: &Path) -> Result<(), Fault> {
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
fn writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
#[allow(
    clippy::permissions_set_readonly_false,
    reason = "outside Unix, it is that of the file alone"
)]
fn writable(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut permissions = meta.permissions();
        permissions.set_readonly(false);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{Sent, Target};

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
        // A folder of this computer, without the mark of the tests.
        let mut local = meta;
        local.url = "file:///srv/app.git".into();
        assert_eq!(local.address(), Err(Fault::Gone));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Makes, without writing them on the disk, files whose names it may
    /// refuse.
    fn host_with(dir: &Path, names: &[&str]) {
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
        let absent: Vec<String> = copy
            .special()
            .unwrap()
            .absent
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            absent,
            [names[1], "aux.txt", "d/foo", "folder/in", "readme"]
        );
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
        copy.remove().unwrap();
        delete_folder(&dir).unwrap();
    }
}
