//! The folders whose repository is on another computer: git runs there, and
//! never here. What this crate asks of git goes through one place, that looks
//! here first; a folder that is not in this list is one of this computer.
//!
//! Who puts a folder in it has the yes of the person for the programs of the
//! other computer in this very folder. What may be asked is a list too: what
//! is not in it is not asked, so that a command added one day changes nothing
//! there before someone thought of it.

use crate::{GitError, Repo};
use std::cell::Cell;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Output};
use std::sync::{Arc, RwLock};

/// What git is asked, there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// Where, from the folder of the list, with `/`; empty for itself.
    pub folder: String,
    /// The words after `git`.
    pub words: Vec<String>,
    /// The variables of this command: ours, never one from elsewhere.
    pub variables: Vec<(&'static str, String)>,
    /// What it reads.
    pub input: Option<Vec<u8>>,
    /// Whether it may change something there; false for what only reads.
    pub writes: bool,
}

/// What git did there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// Zero when all went well.
    pub code: i32,
    /// What it wrote.
    pub out: Vec<u8>,
    /// What it said of what went wrong.
    pub said: String,
}

/// Another computer, that runs git in a folder of its own.
pub trait There: Send + Sync {
    /// Runs git, and waits for its end.
    fn git(&self, asked: Asked) -> Result<Answer, GitError>;

    /// The lines of these files of a folder there, each after the name of its
    /// file and `:`; those that are not there are left out.
    fn lines(&self, folder: &str, files: &[&str]) -> Result<String, GitError>;
}

/// What the work of this thread may ask of the git of another computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    Nothing,
    Reads,
    Changes,
}

thread_local! {
    static REACH: Cell<Reach> = const { Cell::new(Reach::Nothing) };
}

/// The reach of this thread, until it is dropped.
struct Reaches(Reach);

impl Reaches {
    fn new(reach: Reach) -> Reaches {
        Reaches(REACH.replace(reach))
    }
}

impl Drop for Reaches {
    fn drop(&mut self) {
        REACH.set(self.0);
    }
}

/// Runs `work`, that may read the repositories of other computers. Outside
/// such a work, a folder of the list is one that nobody trusted: no tool
/// reaches the network without saying so, and the thread that draws the
/// window never waits for it.
pub fn reading<T>(work: impl FnOnce() -> T) -> T {
    let _reaches = Reaches::new(Reach::Reads);
    work()
}

/// The same for what the person asked for, that changes something there.
pub fn changing<T>(work: impl FnOnce() -> T) -> T {
    let _reaches = Reaches::new(Reach::Changes);
    work()
}

type Place = (PathBuf, Arc<dyn There>);

static PLACES: RwLock<Vec<Place>> = RwLock::new(Vec::new());

/// The variables a command may have there.
const VARIABLES: [&str; 5] = [
    "GIT_TERMINAL_PROMPT",
    "GIT_OPTIONAL_LOCKS",
    "GIT_NO_LAZY_FETCH",
    "GIT_ALLOW_PROTOCOL",
    "GIT_EDITOR",
];

/// The commands that read, whatever their words, but for those of
/// [`NEVER`].
const READS: [&str; 14] = [
    "blame",
    "cat-file",
    "check-attr",
    "check-ignore",
    "diff",
    "for-each-ref",
    "log",
    "ls-files",
    "ls-tree",
    "merge-base",
    "rev-list",
    "rev-parse",
    "show",
    "status",
];

/// Words that write a file, or run a program, in a command that reads.
const NEVER: [&str; 4] = ["--output", "--ext-diff", "--textconv", "--filters"];

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The repository of `folder` is there from now on.
pub fn set(folder: &Path, there: Arc<dyn There>) {
    let folder = canonical(folder);
    if let Ok(mut places) = PLACES.write() {
        places.retain(|(f, _)| *f != folder);
        places.push((folder, there));
    }
}

/// This computer is not asked any more. The folder may have another way to
/// it since: that one stays.
pub fn remove(there: &Arc<dyn There>) {
    if let Ok(mut places) = PLACES.write() {
        places.retain(|(_, t)| !Arc::ptr_eq(t, there));
    }
}

/// Whether the repository of `dir` is on another computer, that this work
/// may ask.
pub(crate) fn holds(dir: &Path) -> bool {
    place(dir).is_some()
}

/// The computer that has `dir`, the folder it is in, and where it is from
/// that one; none when this work may not ask it.
pub(crate) fn place(dir: &Path) -> Option<(Arc<dyn There>, PathBuf, String)> {
    if REACH.get() == Reach::Nothing {
        return None;
    }
    // The usual case costs nothing: there is no such folder.
    if PLACES.read().ok()?.is_empty() {
        return None;
    }
    // A folder that is only there has its place too: its nearest one here is
    // looked for.
    let near = dir.ancestors().find(|d| d.exists())?;
    let whole = canonical(near).join(dir.strip_prefix(near).ok()?);
    let places = PLACES.read().ok()?;
    let (folder, there) = places
        .iter()
        .filter(|(f, _)| whole.starts_with(f))
        .max_by_key(|(f, _)| f.components().count())?;
    let inside = whole.strip_prefix(folder).ok()?;
    let mut parts = Vec::new();
    for part in inside.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_str()?),
            _ => return None,
        }
    }
    Some((there.clone(), folder.clone(), parts.join("/")))
}

/// Whether these words change something there; none when they are not to be
/// asked.
fn writes(words: &[&str]) -> Option<bool> {
    let mut rest = words;
    let name = loop {
        match rest {
            // A setting is one of ours; none of them names a program.
            ["-c", setting, after @ ..] => {
                if !matches!(*setting, "core.fsmonitor=false" | "core.quotePath=false") {
                    return None;
                }
                rest = after;
            }
            ["--literal-pathspecs", after @ ..] => rest = after,
            [name, after @ ..] => {
                rest = after;
                break *name;
            }
            [] => return None,
        }
    };
    let options = rest.iter().take_while(|word| **word != "--");
    if options.clone().any(|word| {
        let word = word.split('=').next().unwrap_or(word);
        NEVER.contains(&word)
    }) {
        return None;
    }
    let reads = match (name, rest) {
        (name, _) if READS.contains(&name) => true,
        ("config", ["user.name" | "user.email"]) => true,
        ("remote", [] | ["get-url", _]) => true,
        ("symbolic-ref", ["--quiet", "--short", _]) => true,
        ("stash", ["list" | "show", ..]) => true,
        ("branch", ["-r", "--contains", _]) => true,
        ("tag", _) => options.clone().any(|word| *word == "--merged"),
        _ => false,
    };
    let changes = matches!(
        (name, rest),
        ("add", ["-A", ..])
            | ("rm", ["--cached", "-r", "-q", "--", ..])
            | ("restore", ["--staged", "--", ..] | ["--", ..])
            | ("update-index", ["--add", "--cacheinfo", _])
            | ("hash-object", ["-w", "--stdin", ..])
            | ("commit", ["-m", ..] | ["--no-edit"] | ["--amend", ..])
            | ("switch", [_] | ["-c", _] | ["-c", _, _] | ["--track", _])
            | ("fetch", ["--all", "--prune"])
            | ("pull" | "push", [])
            | ("push", ["--set-upstream", _, "HEAD"])
            | ("stash", ["push" | "pop" | "apply" | "drop", ..])
            | ("revert", ["--no-edit", _])
            | ("cherry-pick", [_])
            | ("merge", ["-m", _, _])
            | ("branch", ["-D", "--", _])
            | (
                "merge" | "revert" | "rebase",
                ["--continue" | "--skip" | "--abort"]
            )
    );
    (reads || changes).then_some(changes)
}

pub(crate) fn refused() -> GitError {
    GitError::Failed("this cannot be asked of the git of another computer yet".into())
}

/// The answer of the other computer, when the folder of this command is one of
/// its own; none for a folder of this one.
pub(crate) fn answer(command: &Command, input: Option<&[u8]>) -> Option<Result<Output, GitError>> {
    let (there, _, folder) = place(command.get_current_dir()?)?;
    Some(ask(&*there, folder, command, input))
}

fn ask(
    there: &dyn There,
    folder: String,
    command: &Command,
    input: Option<&[u8]>,
) -> Result<Output, GitError> {
    let words: Option<Vec<&str>> = command.get_args().map(OsStr::to_str).collect();
    let words = words.ok_or_else(refused)?;
    let writes = writes(&words).ok_or_else(refused)?;
    if command.get_program() != "git" || writes && REACH.get() != Reach::Changes {
        return Err(refused());
    }
    let mut variables = Vec::new();
    for (name, value) in command.get_envs() {
        let name = VARIABLES.iter().find(|n| name == **n);
        let value = value.and_then(OsStr::to_str);
        let (Some(name), Some(value)) = (name, value) else {
            return Err(refused());
        };
        variables.push((*name, value.to_owned()));
    }
    let answer = there.git(Asked {
        folder,
        words: words.into_iter().map(str::to_owned).collect(),
        variables,
        input: input.map(<[u8]>::to_vec),
        writes,
    })?;
    Ok(Output {
        status: status(answer.code),
        stdout: answer.out,
        stderr: answer.said.into_bytes(),
    })
}

#[cfg(unix)]
fn status(code: i32) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    ExitStatus::from_raw((code & 0xff) << 8)
}

#[cfg(windows)]
fn status(code: i32) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    ExitStatus::from_raw((code & 0xff) as u32)
}

/// The repository `dir` is in, there; its folder is the one here. An error
/// when git does not say: it may refuse a folder that is not of the account.
/// None when it begins above the folder of the list: its files have no place
/// here.
pub fn repository(dir: &Path) -> Result<Option<Repo>, GitError> {
    let Some((_, folder, inside)) = place(dir) else {
        return Ok(None);
    };
    let mut c = crate::git(dir);
    c.args(["rev-parse", "--show-prefix"]);
    let out = crate::run(c)?;
    let prefix = String::from_utf8(out.stdout).unwrap_or_default();
    let prefix = prefix.trim_end_matches(['\n', '\r']).trim_end_matches('/');
    let top = match prefix {
        "" => Some(inside.as_str()),
        prefix if inside == prefix => Some(""),
        prefix => inside
            .strip_suffix(prefix)
            .and_then(|top| top.strip_suffix('/')),
    };
    let root = top.map(|top| match top {
        "" => folder,
        top => folder.join(top.split('/').collect::<PathBuf>()),
    });
    Ok(root.map(|root| Repo { root }))
}

#[cfg(test)]
mod tests;
