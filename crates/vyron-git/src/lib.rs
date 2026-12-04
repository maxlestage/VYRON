//! Git in VYRON.
//!
//! VYRON asks the `git` of the system, as most editors do: the user's own
//! configuration, hooks, credentials and signing apply, and nothing is
//! reimplemented that could disagree with it. Every call here waits for
//! git; the interface makes them on a thread of their own.

pub mod diff;

pub use diff::{DiffLine, Hunk, HunkKind, diff_lines, unified};

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// What happened to a file, on one side (the index or the working tree).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Change {
    /// Changed.
    Modified,
    /// New, and known to git.
    Added,
    /// Removed.
    Deleted,
    /// Renamed.
    Renamed,
    /// Copied.
    Copied,
    /// Its kind changed (a file became a link…).
    TypeChanged,
    /// Not known to git.
    Untracked,
    /// In conflict, after a merge.
    Conflict,
}

impl Change {
    fn from_code(c: char) -> Option<Change> {
        Some(match c {
            'M' => Change::Modified,
            'A' => Change::Added,
            'D' => Change::Deleted,
            'R' => Change::Renamed,
            'C' => Change::Copied,
            'T' => Change::TypeChanged,
            'U' => Change::Conflict,
            _ => return None,
        })
    }

    /// The letter shown next to the file: M, A, D, R, U…
    pub fn letter(self) -> char {
        match self {
            Change::Modified => 'M',
            Change::Added => 'A',
            Change::Deleted => 'D',
            Change::Renamed => 'R',
            Change::Copied => 'C',
            Change::TypeChanged => 'T',
            Change::Untracked => 'U',
            Change::Conflict => '!',
        }
    }
}

/// A file that differs from the last commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    /// The file, relative to the root of the repository.
    pub path: PathBuf,
    /// Its name before a rename.
    pub from: Option<PathBuf>,
    /// What is staged for the next commit.
    pub staged: Option<Change>,
    /// What is changed in the working tree and not staged.
    pub unstaged: Option<Change>,
}

impl FileStatus {
    /// The change to show for the file: the one in the working tree, or
    /// else the staged one.
    pub fn change(&self) -> Option<Change> {
        self.unstaged.or(self.staged)
    }
}

/// The state of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// The branch, or `None` when detached.
    pub branch: Option<String>,
    /// The short name of the commit checked out, when detached.
    pub commit: Option<String>,
    /// The branch it follows, if any.
    pub upstream: Option<String>,
    /// Commits here and not there.
    pub ahead: usize,
    /// Commits there and not here.
    pub behind: usize,
    /// Whether there is no commit yet.
    pub unborn: bool,
    /// The files that changed, in the order of their paths.
    pub files: Vec<FileStatus>,
}

impl Status {
    /// The files with something staged.
    pub fn staged(&self) -> impl Iterator<Item = &FileStatus> {
        self.files.iter().filter(|f| f.staged.is_some())
    }

    /// The files with something not staged (new files included).
    pub fn unstaged(&self) -> impl Iterator<Item = &FileStatus> {
        self.files.iter().filter(|f| f.unstaged.is_some())
    }
}

/// What went wrong when asking git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// Git is not installed, or cannot be run.
    Missing(String),
    /// Git answered with an error: its message.
    Failed(String),
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GitError::Missing(e) => write!(f, "git cannot be run: {e}"),
            GitError::Failed(e) => f.write_str(e.trim()),
        }
    }
}

impl std::error::Error for GitError {}

fn git(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.current_dir(dir)
        // Never wait for a password nobody can type.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing for each call.
        c.creation_flags(0x0800_0000);
    }
    c
}

fn run(mut command: Command) -> Result<Output, GitError> {
    let out = command
        .output()
        .map_err(|e| GitError::Missing(e.to_string()))?;
    if out.status.success() {
        Ok(out)
    } else {
        let mut message = String::from_utf8_lossy(&out.stderr).into_owned();
        if message.trim().is_empty() {
            message = String::from_utf8_lossy(&out.stdout).into_owned();
        }
        Err(GitError::Failed(message))
    }
}

/// Whether git can be run on this computer.
pub fn available() -> bool {
    Command::new("git")
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Makes `dir` a new repository.
pub fn init(dir: &Path) -> Result<(), GitError> {
    let mut c = git(dir);
    c.args(["init", "-q"]);
    run(c).map(|_| ())
}

/// A repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    root: PathBuf,
}

/// A path as git writes it: relative, with `/`.
fn slash(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

impl Repo {
    /// The repository `dir` is in, if any.
    pub fn discover(dir: &Path) -> Option<Repo> {
        let mut c = git(dir);
        c.args(["rev-parse", "--show-toplevel"]);
        let out = run(c).ok()?;
        let root = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if root.is_empty() {
            return None;
        }
        let root = PathBuf::from(root);
        Some(Repo {
            root: std::fs::canonicalize(&root).unwrap_or(root),
        })
    }

    /// The root of the working tree.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `path` relative to the root, if it is inside.
    pub fn relative(&self, path: &Path) -> Option<PathBuf> {
        path.strip_prefix(&self.root).ok().map(Path::to_path_buf)
    }

    fn command(&self) -> Command {
        git(&self.root)
    }

    /// The branch, and every file that differs from the last commit.
    pub fn status(&self) -> Result<Status, GitError> {
        let mut c = self.command();
        c.args(["status", "--porcelain=v2", "--branch", "-z"]);
        let out = run(c)?;
        Ok(parse_status(&String::from_utf8_lossy(&out.stdout)))
    }

    /// The text of a file in the last commit, or `None` if it is not in it.
    pub fn head_text(&self, path: &Path) -> Option<String> {
        let rel = self.relative(path)?;
        let mut c = self.command();
        c.args(["show", &format!("HEAD:{}", slash(&rel))]);
        let out = run(c).ok()?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn with_paths(&self, args: &[&str], paths: &[PathBuf]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut c = self.command();
        c.args(args).arg("--");
        for p in paths {
            c.arg(slash(p));
        }
        run(c).map(|_| ())
    }

    /// Stages files (paths relative to the root) for the next commit.
    pub fn stage(&self, paths: &[PathBuf]) -> Result<(), GitError> {
        self.with_paths(&["add", "-A"], paths)
    }

    /// Stages every change.
    pub fn stage_all(&self) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["add", "-A"]);
        run(c).map(|_| ())
    }

    /// Takes files out of the next commit; their changes stay in the files.
    pub fn unstage(&self, paths: &[PathBuf], unborn: bool) -> Result<(), GitError> {
        if unborn {
            self.with_paths(&["rm", "--cached", "-r", "-q"], paths)
        } else {
            self.with_paths(&["restore", "--staged"], paths)
        }
    }

    /// Gives files back their staged content: the changes not staged are lost.
    pub fn discard(&self, paths: &[PathBuf]) -> Result<(), GitError> {
        self.with_paths(&["restore"], paths)
    }

    /// Makes a commit of what is staged. Returns git's summary of it.
    pub fn commit(&self, message: &str, amend: bool) -> Result<String, GitError> {
        let mut c = self.command();
        c.args(["commit", "-m", message]);
        if amend {
            c.arg("--amend");
        }
        let out = run(c)?;
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned())
    }

    /// The message of the last commit, to amend it.
    pub fn last_message(&self) -> Option<String> {
        let mut c = self.command();
        c.args(["log", "-1", "--format=%B"]);
        let out = run(c).ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
    }
}

/// Reads `git status --porcelain=v2 --branch -z`.
fn parse_status(text: &str) -> Status {
    let mut status = Status::default();
    let mut records = text.split('\0').filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        let mut fields = record.splitn(2, ' ');
        let (kind, rest) = (fields.next().unwrap_or(""), fields.next().unwrap_or(""));
        match kind {
            "#" => {
                let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
                match key {
                    "branch.oid" => {
                        status.unborn = value == "(initial)";
                        if !status.unborn {
                            status.commit = Some(value.chars().take(7).collect());
                        }
                    }
                    "branch.head" if value != "(detached)" => {
                        status.branch = Some(value.to_owned());
                    }
                    "branch.upstream" => status.upstream = Some(value.to_owned()),
                    "branch.ab" => {
                        for part in value.split(' ') {
                            if let Some(n) = part.strip_prefix('+') {
                                status.ahead = n.parse().unwrap_or(0);
                            } else if let Some(n) = part.strip_prefix('-') {
                                status.behind = n.parse().unwrap_or(0);
                            }
                        }
                    }
                    _ => {}
                }
            }
            "1" | "2" | "u" => {
                // Fields before the path: 7 for "1", 8 for "2", 9 for "u".
                let before = match kind {
                    "1" => 7,
                    "2" => 8,
                    _ => 9,
                };
                let parts: Vec<&str> = rest.splitn(before + 1, ' ').collect();
                let xy: Vec<char> = parts.first().unwrap_or(&"..").chars().collect();
                let path = parts.get(before).copied().unwrap_or("");
                let from = (kind == "2")
                    .then(|| records.next().map(PathBuf::from))
                    .flatten();
                let (staged, unstaged) = if kind == "u" {
                    (None, Some(Change::Conflict))
                } else {
                    (
                        xy.first().copied().and_then(Change::from_code),
                        xy.get(1).copied().and_then(Change::from_code),
                    )
                };
                status.files.push(FileStatus {
                    path: PathBuf::from(path),
                    from,
                    staged,
                    unstaged,
                });
            }
            "?" => status.files.push(FileStatus {
                path: PathBuf::from(rest),
                from: None,
                staged: None,
                unstaged: Some(Change::Untracked),
            }),
            _ => {}
        }
    }
    status.files.sort_by(|a, b| a.path.cmp(&b.path));
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_status() {
        let text = "# branch.oid 1234567890abcdef\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 aaa bbb src/main.rs\0\
1 A. N... 000000 100644 100644 000 ccc new file.rs\0\
2 R. N... 100644 100644 100644 ddd eee R100 docs/new.md\0docs/old.md\0\
u UU N... 100644 100644 100644 100644 f g h both.rs\0\
? notes.txt\0";
        let s = parse_status(text);
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert_eq!((s.ahead, s.behind), (2, 1));
        assert!(!s.unborn);
        assert_eq!(s.files.len(), 5);
        let get = |p: &str| s.files.iter().find(|f| f.path == Path::new(p)).unwrap();
        assert_eq!(get("src/main.rs").unstaged, Some(Change::Modified));
        assert_eq!(get("src/main.rs").staged, None);
        assert_eq!(get("new file.rs").staged, Some(Change::Added));
        assert_eq!(get("docs/new.md").from, Some(PathBuf::from("docs/old.md")));
        assert_eq!(get("both.rs").change(), Some(Change::Conflict));
        assert_eq!(get("notes.txt").change(), Some(Change::Untracked));
        assert_eq!(s.staged().count(), 2);
        assert_eq!(s.unstaged().count(), 3);
    }

    #[test]
    fn works_with_a_real_repository() {
        if !available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        init(&dir).unwrap();
        let repo = Repo::discover(&dir).unwrap();
        let file = repo.root().join("a.txt");
        std::fs::write(&file, "one\ntwo\n").unwrap();
        let s = repo.status().unwrap();
        assert!(s.unborn);
        assert_eq!(s.files[0].change(), Some(Change::Untracked));
        repo.stage(&[PathBuf::from("a.txt")]).unwrap();
        assert_eq!(repo.status().unwrap().files[0].staged, Some(Change::Added));
        repo.unstage(&[PathBuf::from("a.txt")], true).unwrap();
        assert_eq!(repo.status().unwrap().staged().count(), 0);
        repo.stage_all().unwrap();
        let mut c = repo.command();
        c.args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "first",
        ]);
        run(c).unwrap();
        assert_eq!(repo.head_text(&file).as_deref(), Some("one\ntwo\n"));
        assert_eq!(repo.last_message().as_deref(), Some("first"));
        std::fs::write(&file, "one\n2\n").unwrap();
        let s = repo.status().unwrap();
        assert_eq!(s.files[0].unstaged, Some(Change::Modified));
        repo.discard(&[PathBuf::from("a.txt")]).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\n");
        assert!(repo.status().unwrap().files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
