//! Which commit the program is built from: the one the CI gives in
//! variables, else the one Git has checked out when the sources are its
//! repository, else none (the sources of an archive).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The variable that gives the whole hash of the commit.
pub const COMMIT: &str = "VYRON_COMMIT";
/// The variable that gives its date, `YYYY-MM-DD`.
pub const DATE: &str = "VYRON_COMMIT_DATE";

/// A commit and its date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// The whole hash.
    pub commit: String,
    /// The day it was made, `YYYY-MM-DD`: never the day of the build, so
    /// that the same sources give the same program.
    pub date: String,
    /// Whether the variables gave it. Read from Git, the sources may hold
    /// changes that the commit does not have.
    pub given: bool,
}

/// The commit of the sources in `root`. `variable` reads a variable of the
/// environment. A variable that is not what it should be is an error: a
/// program must not say it is something else than what it is.
pub fn of(
    root: &Path,
    variable: impl Fn(&str) -> Option<String>,
) -> Result<Option<Origin>, String> {
    let read = |name| {
        variable(name)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let (commit, date) = match (read(COMMIT), read(DATE)) {
        (None, None) => return Ok(from_git(root)),
        (Some(commit), Some(date)) => (commit, date),
        _ => return Err(format!("{COMMIT} and {DATE} go together")),
    };
    if !is_commit(&commit) {
        return Err(format!("{COMMIT}: {commit} is not the hash of a commit"));
    }
    if !is_date(&date) {
        return Err(format!("{DATE}: {date} is not a date (YYYY-MM-DD)"));
    }
    Ok(Some(Origin {
        commit,
        date,
        given: true,
    }))
}

/// The commit Git has checked out in `root`, if `root` is the top of a
/// repository: an archive unpacked inside another project is not that
/// project.
fn from_git(root: &Path) -> Option<Origin> {
    if !is_top(root) {
        return None;
    }
    let said = git(
        root,
        &["log", "-1", "--no-show-signature", "--format=%H %cs"],
    )?;
    let (commit, date) = said.split_once(' ')?;
    (is_commit(commit) && is_date(date)).then(|| Origin {
        commit: commit.to_owned(),
        date: date.to_owned(),
        given: false,
    })
}

/// The files Git changes when another commit is checked out: the build
/// looks at them again, and at nothing else. Only those that are there:
/// one that is missing would start the build again each time.
pub fn watched(root: &Path) -> Vec<PathBuf> {
    if !is_top(root) {
        return Vec::new();
    }
    let path = |name: &str| {
        let said = git(root, &["rev-parse", "--git-path", name])?;
        Some(root.join(said))
    };
    let mut files: Vec<PathBuf> = ["HEAD", "packed-refs", "reftable/tables.list"]
        .iter()
        .filter_map(|name| path(name))
        .filter(|p| p.exists())
        .collect();
    // The branch. Without a file of its own (it is in `packed-refs`), the
    // folder the file will come in.
    if let Some(branch) = git(root, &["symbolic-ref", "-q", "HEAD"]).and_then(|name| path(&name)) {
        files.extend(
            branch
                .ancestors()
                .take_while(|p| !p.ends_with(".git"))
                .find(|p| p.exists())
                .map(Path::to_path_buf),
        );
    }
    files
}

/// Whether `root` is the top of a repository of Git.
fn is_top(root: &Path) -> bool {
    git(root, &["rev-parse", "--show-prefix"]).is_some_and(|prefix| prefix.is_empty())
}

/// What Git answers in `root`, without the end of its last line; nothing
/// when it fails or is not installed.
fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(root).args(args);
    // A build started by a hook of another repository would read that one.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_PREFIX"] {
        command.env_remove(name);
    }
    let out = command.output().ok().filter(|out| out.status.success())?;
    Some(String::from_utf8(out.stdout).ok()?.trim_end().to_owned())
}

/// Whether a text is the whole hash of a commit (SHA-1 or SHA-256).
fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether a text is written `YYYY-MM-DD`.
fn is_date(text: &str) -> bool {
    text.len() == 10
        && text.bytes().enumerate().all(|(at, b)| match at {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}
