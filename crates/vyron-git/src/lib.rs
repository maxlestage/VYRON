//! Git in VYRON.
//!
//! VYRON asks the `git` of the system, as most editors do: the user's own
//! configuration, hooks, credentials and signing apply, and nothing is
//! reimplemented that could disagree with it. Every call here waits for
//! git; the interface makes them on a thread of their own.

pub mod apart;
pub mod authorship;
pub mod blame;
pub mod branches;
pub mod change;
pub mod conflict;
pub mod diff;
pub mod elsewhere;
pub mod history;
pub mod losable;
pub mod online;
pub mod sequence;
pub mod signing;
pub mod tagged;
pub mod trust;
mod versions;
pub mod worktree;

pub use blame::{Blame, Commit};
pub use diff::{DiffLine, Hunk, HunkKind, diff_lines, take_blocks, unified};
pub use losable::Losable;

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub use versions::Version;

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

/// The most new files whose date is read to know whether they changed.
const MOST_LOOKED_AT: usize = 5_000;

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
    /// What git is in the middle of: a merge, a rebase…
    pub operation: Option<sequence::Operation>,
    /// Another number when anything changed since: the commit, what is
    /// staged, the content of a changed file or of a new one, the branches
    /// this one may be compared with.
    pub stamp: u64,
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

/// The bytes of a text, or why it cannot be written.
pub type Written = Result<Vec<u8>, String>;

/// How the letters of a file are written, for those who change what Git has
/// of it: this crate reads no encoding. A refusal is said to the person.
pub struct Form<'a> {
    /// The text of these bytes, its ends of lines as they are.
    pub read: &'a dyn Fn(&[u8]) -> Result<String, String>,
    /// The bytes of this text, written as those given are.
    pub write: &'a dyn Fn(&str, &[u8]) -> Written,
    /// Whether the lines of a new file end as those of Windows.
    pub crlf: bool,
}

/// A line of a text: how it ends does not make it another one.
#[derive(Debug, Clone)]
struct Line<'a> {
    text: &'a str,
    /// Whether it ends as those of Windows do; the one a text ends with has
    /// no end, nor have the lines of the editor.
    crlf: Option<bool>,
}

impl PartialEq for Line<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl<'a> Line<'a> {
    fn all(text: &'a str) -> Vec<Line<'a>> {
        let windows = text.contains('\r');
        let mut lines: Vec<Line> = text
            .split('\n')
            .map(|l| match l.strip_suffix('\r') {
                Some(text) => Line {
                    text,
                    crlf: Some(true),
                },
                None => Line {
                    text: l,
                    crlf: windows.then_some(false),
                },
            })
            .collect();
        if let Some(last) = lines.last_mut() {
            last.crlf = None;
        }
        lines
    }

    /// The text of these lines; `crlf` is for those that do not say.
    fn join(lines: &[Line], crlf: bool) -> String {
        let mut out = String::new();
        for (i, line) in lines.iter().enumerate() {
            out.push_str(line.text);
            if i + 1 < lines.len() {
                let windows = line.crlf.unwrap_or(crlf);
                out.push_str(if windows { "\r\n" } else { "\n" });
            }
        }
        out
    }
}

/// A git command for `dir`, as VYRON runs them: never the file system
/// monitor of the repository, never a prompt. `None` while `dir` is in a
/// folder not trusted yet, or in a repository that is not: there, nothing
/// runs git.
pub fn command(dir: &Path) -> Option<Command> {
    trust::wanting(dir).is_none().then(|| git(dir))
}

/// No console window flashes at each call, on Windows.
fn no_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

fn git(dir: &Path) -> Command {
    let mut c = Command::new("git");
    // VYRON never needs the file system monitor of a repository, which
    // its configuration can point to any program.
    c.args(["-c", "core.fsmonitor=false"]);
    c.current_dir(dir)
        // Never wait for a password nobody can type.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(std::process::Stdio::null());
    no_window(&mut c);
    c
}

/// Refuses a command that would run in a folder not trusted yet.
fn trusted(command: &Command) -> Result<(), GitError> {
    match command.get_current_dir().and_then(trust::wanting) {
        Some(folder) => Err(GitError::Failed(format!(
            "{} is not trusted yet",
            folder.display()
        ))),
        None => Ok(()),
    }
}

fn run(command: Command) -> Result<Output, GitError> {
    if let Some(answer) = elsewhere::answer(&command, None) {
        return answer.and_then(well);
    }
    trusted(&command)?;
    run_in_own(command)
}

/// Runs git in a folder that VYRON made and that holds no repository of
/// the person. The list of the folders not trusted does not count there: a
/// folder above it can be in it, the home of the person for one.
fn run_in_own(mut command: Command) -> Result<Output, GitError> {
    let out = command
        .output()
        .map_err(|e| GitError::Missing(e.to_string()))?;
    well(out)
}

/// What git did, when it went well; what it said, when it did not.
fn well(out: Output) -> Result<Output, GitError> {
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

/// Runs git with `input` on its standard input.
fn run_with_input(command: Command, input: &[u8]) -> Result<Output, GitError> {
    let out = fed(command, input)?;
    if out.status.success() {
        Ok(out)
    } else {
        Err(failure(&out))
    }
}

/// The same in a folder of VYRON, as [`run_in_own`].
fn run_in_own_with_input(command: Command, input: &[u8]) -> Result<Output, GitError> {
    let out = feed(command, input)?;
    if out.status.success() {
        Ok(out)
    } else {
        Err(failure(&out))
    }
}

/// What git said against it.
fn failure(out: &Output) -> GitError {
    GitError::Failed(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Runs git with `input` on its standard input, however it ends. An error
/// when it ended well, or with 1, without having read everything.
fn fed(command: Command, input: &[u8]) -> Result<Output, GitError> {
    if let Some(answer) = elsewhere::answer(&command, Some(input)) {
        return answer;
    }
    trusted(&command)?;
    feed(command, input)
}

fn feed(mut command: Command, input: &[u8]) -> Result<Output, GitError> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| GitError::Missing(e.to_string()))?;
    let stdin = child.stdin.take();
    // Written on the side: git answers before it has read everything, and
    // both would wait for the other once the pipes are full.
    let (sent, out) = std::thread::scope(|s| {
        let sending = std::thread::Builder::new()
            .name("vyron-git-input".into())
            .spawn_scoped(s, move || stdin.map_or(Ok(()), |mut i| i.write_all(input)));
        let out = child.wait_with_output();
        let sent = sending.and_then(|s| {
            s.join()
                .unwrap_or_else(|_| Err(std::io::Error::other("the input was not sent")))
        });
        (sent, out)
    });
    let out = out.map_err(|e| GitError::Failed(e.to_string()))?;
    if matches!(out.status.code(), Some(0 | 1)) {
        sent.map_err(|e| GitError::Failed(e.to_string()))?;
    }
    Ok(out)
}

/// Whether git can be run on this computer.
pub fn available() -> bool {
    no_window(&mut Command::new("git"))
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

/// The name the person signs their commits with, in `dir`: `user.name`
/// of the configuration of git. None when it is not set.
pub fn user_name(dir: &Path) -> Option<String> {
    let mut c = git(dir);
    c.args(["config", "user.name"]);
    let out = run(c).ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// The commit checked out in `dir`; none when it is in no repository, or in
/// one without a commit.
pub fn head(dir: &Path) -> Option<String> {
    let mut c = git(dir);
    c.args(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]);
    let out = run(c).ok().filter(|out| out.status.success())?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    is_id(&id).then_some(id)
}

/// Whether the repository of `dir` has this commit on the disk: one that is
/// only online is not asked for.
pub fn has_commit(dir: &Path, id: &str) -> bool {
    if !is_id(id) {
        return false;
    }
    let mut c = git(dir);
    c.args(["cat-file", "-e", &format!("{id}^{{commit}}")]);
    run(nothing_downloaded(c)).is_ok_and(|out| out.status.success())
}

/// A command that fails rather than download what the project lacks.
fn nothing_downloaded(mut command: Command) -> Command {
    command
        .env("GIT_NO_LAZY_FETCH", "1")
        // For a git that does not know the line above.
        .env("GIT_ALLOW_PROTOCOL", "none");
    command
}

/// Whether a text is the whole id of an object, and nothing git would read
/// another way.
fn is_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The folders under `dir` that Git ignores as folders, as
/// [`Repo::ignored_folders`] gives them; none outside a repository.
pub fn ignored_folders(dir: &Path) -> Vec<PathBuf> {
    Repo::discover(dir)
        .map(|r| r.ignored_folders(dir))
        .unwrap_or_default()
}

/// A path as Git writes it: on macOS, where a name can be stored with its
/// accents apart from their letters, they are put together.
pub fn as_git_writes(path: &str) -> Cow<'_, str> {
    #[cfg(target_os = "macos")]
    if !path.is_ascii() {
        use unicode_normalization::UnicodeNormalization;
        return Cow::Owned(path.nfc().collect());
    }
    Cow::Borrowed(path)
}

/// The files, among `files`, that Git ignores: paths relative to `dir`,
/// with `/`. Not those Git tracks, even if a rule names them. None outside
/// a repository, nor when the repository ignores `dir` itself, which is
/// still looked in; an error when `dir` is in a repository and Git cannot
/// tell. A repository inside `dir` has its own rules: ask it for its files.
/// No file may be behind a link.
pub fn ignored_among(dir: &Path, files: &[String]) -> Result<HashSet<String>, GitError> {
    if files.is_empty() {
        return Ok(HashSet::new());
    }
    let Some(repo) = Repo::discover(dir) else {
        if dir.ancestors().any(|d| d.join(".git").exists()) {
            return Err(GitError::Failed(format!(
                "the repository of {} could not be read",
                dir.display()
            )));
        }
        return Ok(HashSet::new());
    };
    // Not asked at its top, which it cannot ignore: `*` names it too.
    if std::fs::canonicalize(dir).is_ok_and(|d| d != repo.root) {
        let mut c = git(dir);
        c.args(["check-ignore", "-q", "--no-index", "."]);
        let out = fed(c, &[])?;
        match out.status.code() {
            Some(0) => return Ok(HashSet::new()),
            Some(1) => {}
            _ => return Err(failure(&out)),
        }
    }
    let mut c = git(dir);
    // The index is not used: with it, Git refuses the files of submodules.
    c.args(["check-ignore", "--no-index", "--stdin", "-z"]);
    // `./`, for a name that starts with `:` to stay a name.
    let input: String = files
        .iter()
        .map(|f| format!("./{}\0", as_git_writes(f)))
        .collect();
    let out = fed(c, input.as_bytes())?;
    match out.status.code() {
        Some(0) => {}
        // Nothing is ignored, whatever Git warns of.
        Some(1) => return Ok(HashSet::new()),
        _ => return Err(failure(&out)),
    }
    let told = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut ignored: HashSet<&str> = told
        .split('\0')
        .filter_map(|p| p.strip_prefix("./"))
        .collect();
    let mut c = git(dir);
    c.args(["ls-files", "--recurse-submodules", "-z"]);
    let tracked = String::from_utf8_lossy(&run(c)?.stdout).into_owned();
    for path in tracked.split('\0') {
        ignored.remove(as_git_writes(path).as_ref());
    }
    Ok(files
        .iter()
        .filter(|f| ignored.contains(as_git_writes(f).as_ref()))
        .cloned()
        .collect())
}

/// The address the person signs their commits with, in `dir`:
/// `user.email` of the configuration of git. None when it is not set.
pub fn user_email(dir: &Path) -> Option<String> {
    let mut c = git(dir);
    c.args(["config", "user.email"]);
    let out = run(c).ok()?;
    let email = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!email.is_empty()).then_some(email)
}

/// A commit of the person, briefly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyCommit {
    /// When it was made: seconds since 1970.
    pub when: i64,
    /// Its short hash.
    pub hash: String,
    /// The first line of its message.
    pub subject: String,
}

/// Reads `git log --format=%at%x1f%h%x1f%s`.
fn parse_commits(text: &str) -> Vec<MyCommit> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\x1f');
            let when = parts.next()?.trim().parse().ok()?;
            let hash = parts.next()?.to_owned();
            let subject = parts.next().unwrap_or_default().to_owned();
            Some(MyCommit {
                when,
                hash,
                subject,
            })
        })
        .collect()
}

/// A repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    root: PathBuf,
}

/// `text` with what a basic regular expression of git would read as
/// special escaped.
fn regex_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if ".[]*^$\\+?(){}|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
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
        if elsewhere::holds(dir) {
            return elsewhere::repository(dir).ok().flatten();
        }
        // A folder not trusted yet: git is not even asked.
        if trust::wanting(dir).is_some() {
            return None;
        }
        let mut c = git(dir);
        c.args(["rev-parse", "--show-toplevel"]);
        let out = run(c).ok()?;
        let root = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if root.is_empty() {
            return None;
        }
        let root = PathBuf::from(root);
        // Of a folder trusted alone, in a repository that is not: it is the
        // configuration of the repository that git would follow.
        if !trust::allowed(&root) {
            return None;
        }
        Some(Repo {
            root: std::fs::canonicalize(&root).unwrap_or(root),
        })
    }

    /// The root of the working tree.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `path` relative to the root, if it is inside.
    ///
    /// The root is the folder of the disk, its links followed and, on
    /// Windows, with the mark `\\?\`. A path that comes there by a link, or
    /// written as people write it, is of the repository too.
    pub fn relative(&self, path: &Path) -> Option<PathBuf> {
        if let Ok(rel) = path.strip_prefix(&self.root) {
            return Some(rel.to_path_buf());
        }
        // Where a relative path begins is not known here.
        if !path.is_absolute() {
            return None;
        }
        // The nearest folder there is: a deleted file keeps its place. The
        // name itself is not followed: of a link, it is the link that is asked.
        let (folder, real) = path
            .ancestors()
            .skip(1)
            .find_map(|f| Some((f, std::fs::canonicalize(f).ok()?)))?;
        let whole = real.join(path.strip_prefix(folder).ok()?);
        whole.strip_prefix(&self.root).ok().map(Path::to_path_buf)
    }

    fn command(&self) -> Command {
        git(&self.root)
    }

    /// The branch, and every file that differs from the last commit.
    pub fn status(&self) -> Result<Status, GitError> {
        let mut c = self.command();
        c.args(["status", "--porcelain=v2", "--branch", "-z"]);
        let out = run(c)?;
        let mut status = parse_status(&String::from_utf8_lossy(&out.stdout));
        status.operation = self.operation();
        status.stamp = self.stamp(&out.stdout, &status);
        Ok(status)
    }

    /// The number of a status: what git said (with the commit and what is
    /// staged, by their hashes), when each changed file was written, and
    /// where the main branches are.
    fn stamp(&self, said: &[u8], status: &Status) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        said.hash(&mut h);
        self.bases().hash(&mut h);
        let mut look = |path: &Path| {
            if let Ok(meta) = std::fs::symlink_metadata(self.root.join(path)) {
                meta.len().hash(&mut h);
                meta.modified().ok().hash(&mut h);
            }
        };
        let mut folder = false;
        let elsewhere = elsewhere::holds(&self.root);
        for f in status.unstaged() {
            if !elsewhere {
                look(&f.path);
            }
            folder |= f.path.as_os_str().to_string_lossy().ends_with('/');
        }
        if folder {
            // Git names a new folder alone, not what is in it.
            let new = self.untracked().unwrap_or_default();
            for path in new.iter().take(MOST_LOOKED_AT).filter(|_| !elsewhere) {
                look(path);
            }
            new.hash(&mut h);
        }
        if elsewhere && status.unstaged().next().is_some() {
            // The files are not here, and git there sees their dates.
            let mut c = self.command();
            c.args(["diff", "--no-color", "--no-ext-diff", "--no-textconv"]);
            run(c).map(|o| o.stdout).unwrap_or_default().hash(&mut h);
        }
        h.finish()
    }

    /// The same as [`Repo::head_bytes`], for a file known to be in UTF-8:
    /// what is not is lost.
    pub fn head_text(&self, path: &Path) -> Option<String> {
        self.head_bytes(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// What a file is in the last commit, or `None` if it is not there. Its
    /// letters may not be in UTF-8: they are read as those of the file are.
    pub fn head_bytes(&self, path: &Path) -> Option<Vec<u8>> {
        self.bytes_at("HEAD", &slash(&self.relative(path)?))
    }

    /// What Git does to a file is asked by its attributes: the value of the
    /// one named, for this file.
    pub fn attribute(&self, path: &Path, name: &str) -> Option<String> {
        let rel = slash(&self.relative(path)?);
        let mut c = self.command();
        c.args(["check-attr", "-z", name, "--", &rel]);
        let out = run(c).ok()?;
        let value = out.stdout.split(|b| *b == 0).nth(2)?;
        match String::from_utf8_lossy(value).as_ref() {
            "" | "unspecified" | "unset" => None,
            value => Some(value.to_owned()),
        }
    }

    /// Whether the last commit has this file, and its text is not on this
    /// computer: [`Repo::head_text`] gives none, and the file is not new. Nothing is
    /// asked of the host of an online project.
    pub fn lacks_head_text(&self, path: &Path) -> bool {
        let Some(rel) = self.relative(path) else {
            return false;
        };
        let mut c = self.command();
        // A name, and not a pattern.
        c.args(["--literal-pathspecs", "ls-tree", "HEAD", "--"])
            .arg(slash(&rel));
        let in_commit = run(c).is_ok_and(|out| {
            // The mode, the kind, the content.
            let kind = out.stdout.split(|b| *b == b' ').nth(1);
            kind == Some(b"blob")
        });
        in_commit && self.head_bytes(path).is_none()
    }

    fn with_paths(&self, args: &[&str], paths: &[PathBuf]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut c = self.command();
        // These are names, not patterns: `:a` is a file, and `[id].js` is not
        // `i.js` too.
        c.arg("--literal-pathspecs").args(args).arg("--");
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

    /// The same as [`Repo::index_bytes`], for a file known to be in UTF-8:
    /// what is not is lost.
    pub fn index_text(&self, path: &Path) -> Option<String> {
        self.index_bytes(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// What a file is as it is staged, or `None` if it is not.
    pub fn index_bytes(&self, path: &Path) -> Option<Vec<u8>> {
        self.bytes_at("", &slash(&self.relative(path)?))
    }

    /// Stages the changes of `text` (the file as it is in the editor) that
    /// touch `lines`, and only them: the rest of the file stays as it is
    /// staged, byte for byte. Returns whether there was something to stage
    /// there. `form` says how the file is written.
    pub fn stage_lines(
        &self,
        path: &Path,
        text: &str,
        lines: std::ops::Range<usize>,
        form: &Form,
    ) -> Result<bool, GitError> {
        let rel = self
            .relative(path)
            .ok_or_else(|| GitError::Failed(path.display().to_string()))?;
        let staged = self.index_bytes(path);
        let bytes = staged.as_deref().unwrap_or_default();
        let base = (form.read)(bytes).map_err(GitError::Failed)?;
        let old = if staged.is_none() {
            Vec::new()
        } else {
            Line::all(&base)
        };
        let Some(lines) = take_blocks(&old, &Line::all(text), lines) else {
            return Ok(false);
        };
        let crlf = if staged.is_some() {
            // As most of the lines there.
            base.matches("\r\n").count() * 2 > base.matches('\n').count()
        } else {
            form.crlf
        };
        let joined = Line::join(&lines, crlf);
        let joined = (form.write)(&joined, bytes).map_err(GitError::Failed)?;
        // Its mode stays: an executable stays one.
        let mut c = self.command();
        c.args(["ls-files", "-s", "--", &slash(&rel)]);
        let mode = run(c)
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .split_whitespace()
                    .next()
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "100644".to_owned());
        let mut c = self.command();
        c.args(["hash-object", "-w", "--stdin"]);
        if staged.is_some() {
            // Made of what is staged: as Git keeps it already.
            c.arg("--no-filters");
        } else {
            c.args(["--path", &slash(&rel)]);
        }
        let out = run_with_input(c, &joined)?;
        let hash = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let mut c = self.command();
        c.args([
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("{mode},{hash},{}", slash(&rel)),
        ]);
        run(c).map(|_| true)
    }

    /// The three versions of a file that a merge left in conflict: what both
    /// had, what is here, and what comes. None for one that is not there.
    pub fn sides(&self, path: &Path) -> Option<[Option<Vec<u8>>; 3]> {
        let rel = slash(&self.relative(path)?);
        Some([":1", ":2", ":3"].map(|stage| self.bytes_at(stage, &rel)))
    }

    /// Solves the conflict of a file with this content: it is staged, and Git
    /// writes it.
    pub fn solve(&self, path: &Path, content: &[u8]) -> Result<(), GitError> {
        let rel = self
            .relative(path)
            .map(|rel| slash(&rel))
            .ok_or_else(|| GitError::Failed(path.display().to_string()))?;
        let mut c = self.command();
        c.args(["hash-object", "-w", "--stdin", "--no-filters"]);
        let out = run_with_input(c, content)?;
        let hash = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let mut c = self.command();
        let entry = format!("100644,{hash},{rel}");
        c.args(["update-index", "--add", "--cacheinfo", &entry]);
        run(c)?;
        let mut c = self.command();
        c.args(["checkout-index", "-f", "--", &rel]);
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

    /// Who wrote each line of a file at the last commit; `None` for a file
    /// that is not in it.
    pub fn blame(&self, path: &Path) -> Option<Blame> {
        let rel = self.relative(path)?;
        let mut c = self.command();
        c.args(["blame", "--porcelain", "HEAD", "--", &slash(&rel)]);
        let out = run(c).ok()?;
        Some(blame::parse(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Who wrote each line of a file as it is on the disk: the lines not
    /// committed yet have the commit `0000…`. `None` for a file Git does
    /// not know.
    pub fn blame_worktree(&self, path: &Path) -> Option<Blame> {
        let rel = self.relative(path)?;
        let mut c = self.command();
        c.args(["blame", "--porcelain", "--", &slash(&rel)]);
        let out = run(c).ok()?;
        Some(blame::parse(&String::from_utf8_lossy(&out.stdout)))
    }

    /// The files in Git, relative to the root.
    pub fn tracked(&self) -> std::collections::HashSet<PathBuf> {
        let mut c = self.command();
        c.args(["ls-files", "-z"]);
        run(c)
            .map(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .split('\0')
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// How many commits changed each file in the last `days` days (paths
    /// relative to the root, as they were named then).
    pub fn churn(&self, days: u32) -> std::collections::HashMap<PathBuf, usize> {
        self.churn_of(&[&format!("--since={days}.days")])
    }

    /// The same for the commits `which` asks for.
    fn churn_of(&self, which: &[&str]) -> std::collections::HashMap<PathBuf, usize> {
        let mut c = self.command();
        c.arg("log")
            .args(which)
            .args(["--no-renames", "--name-only", "--format=", "-z"]);
        let mut map = std::collections::HashMap::new();
        if let Ok(out) = run(c) {
            for p in String::from_utf8_lossy(&out.stdout)
                .split(['\0', '\n'])
                .filter(|p| !p.is_empty())
            {
                *map.entry(PathBuf::from(p)).or_insert(0) += 1;
            }
        }
        map
    }

    /// The folders under `dir` that Git ignores as folders (`out/`,
    /// `node_modules/` in `.gitignore`…), whole, as `dir` joined with their
    /// path; not the folders inside them, nor a folder whose files are each
    /// ignored (`*.db`): what is in it may still be wanted.
    pub fn ignored_folders(&self, dir: &Path) -> Vec<PathBuf> {
        // Run from `dir`: Git gives the paths from there.
        let mut c = git(dir);
        c.args([
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ]);
        let Ok(out) = run(c) else {
            return Vec::new();
        };
        let listed = String::from_utf8_lossy(&out.stdout).into_owned();
        let folders: Vec<&str> = listed
            .split('\0')
            // `./` when `dir` itself is ignored: it is still looked in.
            .filter(|p| p.ends_with('/') && *p != "./")
            .collect();
        if folders.is_empty() {
            return Vec::new();
        }
        // Git lists a folder whose files are all ignored too: keep only
        // those a rule ignores as a folder.
        let mut c = git(dir);
        c.args(["check-ignore", "--stdin", "-z"]);
        let Ok(out) = run_with_input(c, folders.join("\0").as_bytes()) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .split('\0')
            .filter_map(|p| p.strip_suffix('/'))
            .filter(|p| !p.is_empty())
            .map(|p| dir.join(p))
            .collect()
    }

    /// Whether Git ignores `path` (by `.gitignore` or the like).
    pub fn is_ignored(&self, path: &Path) -> bool {
        let rel = self.relative(path).unwrap_or_else(|| path.to_path_buf());
        let mut c = self.command();
        c.args(["check-ignore", "-q", "--no-index", "--"])
            .arg(slash(&rel));
        run(c).is_ok()
    }

    /// The commits that changed a file, the newest first, following it
    /// through its renames: at most `limit`.
    pub fn file_log(&self, path: &Path, limit: usize) -> Vec<FileCommit> {
        let Some(rel) = self.relative(path) else {
            return Vec::new();
        };
        let mut c = self.command();
        c.args([
            "log",
            "--follow",
            "--no-color",
            "--date=format:%z",
            "--format=%x1e%H%x1f%an%x1f%ae%x1f%at%x1f%ad%x1f%s",
            "--name-only",
            &format!("-n{limit}"),
            "--",
            &slash(&rel),
        ]);
        match run(c) {
            Ok(out) => parse_file_log(&String::from_utf8_lossy(&out.stdout)),
            Err(_) => Vec::new(),
        }
    }

    /// The commits that changed some lines of a file, from 1, the newest
    /// first: at most `limit`. The lines are those of the file on the disk:
    /// what is not in a commit yet has no past. Nothing is downloaded: an
    /// error when the project does not have what it takes.
    pub fn lines_log(
        &self,
        path: &Path,
        lines: std::ops::RangeInclusive<usize>,
        limit: usize,
    ) -> Result<Vec<Commit>, GitError> {
        let missing = || GitError::Failed(format!("{} cannot be read", path.display()));
        let rel = slash(&self.relative(path).ok_or_else(missing)?);
        let mut c = self.command();
        c.args(["ls-tree", "--name-only", "HEAD", "--", &rel]);
        if run(c)?.stdout.is_empty() {
            return Ok(Vec::new());
        }
        let mut c = self.command();
        c.args(["show", &format!("HEAD:{rel}")]);
        let committed = run(nothing_downloaded(c))?.stdout;
        let committed = String::from_utf8_lossy(&committed);
        let now = std::fs::read(path).map_err(|_| missing())?;
        let now = String::from_utf8_lossy(&now);
        let (old, new): (Vec<&str>, Vec<&str>) =
            (committed.lines().collect(), now.lines().collect());
        let hunks = diff_lines(&old, &new);
        let was = |line: &usize| blame::old_line(&hunks, line.checked_sub(1)?);
        let mut kept = lines.clone().filter_map(|line| was(&line));
        let Some(first) = kept.next() else {
            return Ok(Vec::new());
        };
        let last = kept.next_back().unwrap_or(first);
        let mut c = self.command();
        c.args([
            "log",
            "--no-color",
            "--no-patch",
            "--no-ext-diff",
            "--no-textconv",
            "--date=format:%z",
            "--format=%x1e%H%x1f%an%x1f%ae%x1f%at%x1f%ad%x1f%s",
            &format!("-n{limit}"),
            &format!("-L{},{}:{rel}", first + 1, last + 1),
        ]);
        let out = run(nothing_downloaded(c))?;
        let said = String::from_utf8_lossy(&out.stdout);
        Ok(said
            .split('\x1e')
            .filter_map(|record| parse_commit(record.lines().next()?))
            .collect())
    }

    /// Whether only the last commits are here, as in a project taken without
    /// its history.
    pub fn is_shallow(&self) -> bool {
        let mut c = self.command();
        c.args(["rev-parse", "--is-shallow-repository"]);
        run(c).is_ok_and(|out| out.stdout.starts_with(b"true"))
    }

    /// The commits of every branch made by `email` since `since` (seconds
    /// since 1970), the newest first; merges left out.
    pub fn commits_by(&self, email: &str, since: i64) -> Vec<MyCommit> {
        let mut c = self.command();
        c.args([
            "log",
            "--all",
            "--no-merges",
            "--no-color",
            "--format=%at%x1f%h%x1f%s",
            "-n2000",
        ])
        .arg(format!("--since=@{since}"))
        .arg(format!("--author=<{}>", regex_escape(email)));
        match run(c) {
            Ok(out) => parse_commits(&String::from_utf8_lossy(&out.stdout)),
            Err(_) => Vec::new(),
        }
    }

    /// What a file is at a commit (its path as that commit has it).
    pub fn bytes_at(&self, hash: &str, path: &str) -> Option<Vec<u8>> {
        let mut c = self.command();
        c.args(["show", &format!("{hash}:{path}")]);
        Some(run(c).ok()?.stdout)
    }

    /// The message of the last commit, to amend it.
    pub fn last_message(&self) -> Option<String> {
        let mut c = self.command();
        c.args(["log", "-1", "--format=%B"]);
        let out = run(c).ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
    }

    /// Whether a branch of a remote has this commit, as far as was last read:
    /// someone else can then take it from there.
    pub fn is_on_a_remote(&self, commit: &str) -> bool {
        let mut c = self.command();
        c.args(["for-each-ref", "--count=1", "--contains", commit]);
        c.args(["--format=%(refname)", "refs/remotes"]);
        run(c).is_ok_and(|out| !out.stdout.is_empty())
    }

    /// The address of a remote: `origin` → `git@github.com:owner/repo.git`.
    pub fn remote_url(&self, name: &str) -> Option<String> {
        let mut c = self.command();
        c.args(["remote", "get-url", name]);
        let out = run(c).ok()?;
        let url = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (!url.is_empty()).then_some(url)
    }

    /// The tags, the newest first.
    pub fn tags(&self) -> Vec<String> {
        let mut c = self.command();
        c.args(["tag", "--sort=-creatordate", "--merged", "HEAD"]);
        let Ok(out) = run(c) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// What `git <args>` prints, for the readings that need git's own
    /// words (object sizes, the trees of the history…).
    pub fn output(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let mut c = self.command();
        c.args(args);
        run(c).map(|o| o.stdout)
    }

    /// The changes as Git itself writes them, whatever the configuration of
    /// the person: a program that shows them its own way (`diff.external`), or
    /// that reads a file for Git (`textconv`, which opens encrypted ones),
    /// does not run. What is made of these lines counts on their form.
    pub fn changes(&self, args: &[&str]) -> Result<String, GitError> {
        let mut c = self.command();
        c.args(["-c", "core.quotePath=false", "diff", "--no-color"])
            .args(["--no-ext-diff", "--no-textconv", "--submodule=short"])
            .args(["--src-prefix=a/", "--dst-prefix=b/"])
            .args(args);
        run(c).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    }

    /// The new files that Git does not know yet, those it ignores left out,
    /// one on each line.
    pub fn new_files(&self) -> Result<String, GitError> {
        let mut c = self.command();
        c.args(["-c", "core.quotePath=false", "ls-files"])
            .args(["--others", "--exclude-standard"]);
        run(c).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    }

    /// Packs the loose objects and drops what nothing points to any more
    /// (`git gc`); returns what git said.
    pub fn gc(&self) -> Result<String, GitError> {
        let mut c = self.command();
        c.args(["gc", "--quiet"]);
        let out = run(c)?;
        Ok(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }

    /// The commits after `since` up to HEAD (all of them when `None`),
    /// the newest first, merges left out.
    pub fn log_since(&self, since: Option<&str>, limit: usize) -> Vec<LogCommit> {
        let mut c = self.command();
        c.args([
            "log",
            "--no-merges",
            &format!("-n{limit}"),
            "--format=%H%x1f%h%x1f%an%x1f%at%x1f%s%x1f%b%x1e",
        ]);
        match since {
            Some(r) => c.arg(format!("{r}..HEAD")),
            None => c.arg("HEAD"),
        };
        let Ok(out) = run(c) else {
            return Vec::new();
        };
        parse_log(&String::from_utf8_lossy(&out.stdout))
    }

    /// The branch checked out; None on a detached HEAD.
    pub fn current_branch(&self) -> Option<String> {
        let mut c = self.command();
        c.args(["symbolic-ref", "--quiet", "--short", "HEAD"]);
        let out = run(c).ok()?;
        let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (!name.is_empty()).then_some(name)
    }
}

/// A commit that changed a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    /// The commit.
    pub commit: Commit,
    /// The path of the file in that commit, relative to the root, with `/`.
    pub path: String,
}

/// Reads `git log --name-only` in the format of [`Repo::file_log`].
fn parse_file_log(text: &str) -> Vec<FileCommit> {
    text.split('\x1e')
        .filter_map(|record| {
            let mut lines = record.lines();
            let commit = parse_commit(lines.next()?)?;
            let path = lines.map(str::trim).find(|l| !l.is_empty())?.to_owned();
            Some(FileCommit { commit, path })
        })
        .collect()
}

/// Reads a commit written `hash, author, address, time, zone, summary`.
fn parse_commit(line: &str) -> Option<Commit> {
    let f: Vec<&str> = line.split('\x1f').collect();
    if f.len() < 6 {
        return None;
    }
    Some(Commit {
        hash: f[0].to_owned(),
        author: f[1].to_owned(),
        email: f[2].to_owned(),
        time: f[3].parse().unwrap_or(0),
        zone: f[4].to_owned(),
        summary: f[5..].join("\x1f"),
    })
}

/// A branch, here or on a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// `main`, or `origin/feature` for a branch of a remote.
    pub name: String,
    /// It is the one checked out.
    pub current: bool,
    /// It is a branch of a remote.
    pub remote: bool,
    /// The branch it follows, for a local one.
    pub upstream: Option<String>,
    /// When its last commit was made, in seconds.
    pub when: i64,
}

/// A commit of the history, with its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogCommit {
    /// Its hash.
    pub hash: String,
    /// Its short hash.
    pub short: String,
    /// Who wrote it.
    pub author: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// The first line of its message.
    pub subject: String,
    /// The rest of its message.
    pub body: String,
}

/// Reads `git log --format=%H%x1f%h%x1f%an%x1f%at%x1f%s%x1f%b%x1e`.
pub fn parse_log(text: &str) -> Vec<LogCommit> {
    text.split('\x1e')
        .filter_map(|record| {
            let mut f = record.trim_start_matches('\n').split('\x1f');
            let hash = f.next()?.trim().to_owned();
            if hash.is_empty() {
                return None;
            }
            Some(LogCommit {
                hash,
                short: f.next()?.to_owned(),
                author: f.next()?.to_owned(),
                at: f.next()?.parse().ok()?,
                subject: f.next()?.to_owned(),
                body: f.next().unwrap_or_default().trim().to_owned(),
            })
        })
        .collect()
}

/// Whether git would take `name` as the name of a new branch. Checked here,
/// without git, as the name is typed.
pub fn valid_branch_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name.contains("/.")
        && name != "@"
        && !name
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
}

/// The last line git wrote, on either stream: what to tell.
fn last_line(out: &Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    let std = String::from_utf8_lossy(&out.stdout);
    std.lines()
        .chain(err.lines())
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default()
        .to_owned()
}

impl Repo {
    /// The branches, the one checked out first, then the others here from
    /// the most recent; then those of the remotes that have no branch here
    /// following them.
    pub fn branches(&self) -> Result<Vec<Branch>, GitError> {
        let mut list = self.every_branch()?;
        let followed: Vec<String> = list.iter().filter_map(|b| b.upstream.clone()).collect();
        list.retain(|b| !b.remote || !followed.contains(&b.name));
        Ok(list)
    }

    /// The same, with every branch of the remotes: the one here that follows
    /// it may be older.
    pub fn every_branch(&self) -> Result<Vec<Branch>, GitError> {
        let mut c = self.command();
        c.args([
            "for-each-ref",
            "--format=%(refname)%00%(HEAD)%00%(upstream:short)%00%(committerdate:unix)",
            "refs/heads",
            "refs/remotes",
        ]);
        let out = run(c)?;
        let mut list: Vec<Branch> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let mut f = line.split('\0');
                let refname = f.next()?;
                let current = f.next()? == "*";
                let upstream = Some(f.next()?.to_owned()).filter(|u| !u.is_empty());
                let when = f.next()?.parse().unwrap_or(0);
                let (name, remote) = match refname.strip_prefix("refs/heads/") {
                    Some(n) => (n, false),
                    None => (refname.strip_prefix("refs/remotes/")?, true),
                };
                // `origin/HEAD` only says which branch of the remote is its main one.
                if remote && name.ends_with("/HEAD") {
                    return None;
                }
                Some(Branch {
                    name: name.to_owned(),
                    current,
                    remote,
                    upstream,
                    when,
                })
            })
            .collect();
        list.sort_by_key(|b| std::cmp::Reverse((b.current, !b.remote, b.when)));
        Ok(list)
    }

    /// Checks a branch out. For a branch of a remote, a branch of the same
    /// name is made here, following it.
    pub fn switch(&self, branch: &Branch) -> Result<(), GitError> {
        let mut c = self.command();
        if branch.remote {
            c.args(["switch", "--track", &branch.name]);
        } else {
            c.args(["switch", &branch.name]);
        }
        run(c).map(|_| ())
    }

    /// Makes a new branch from the commit checked out, and checks it out.
    pub fn create_branch(&self, name: &str) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["switch", "-c", name]);
        run(c).map(|_| ())
    }

    /// Reads what changed on the remotes, without touching the files.
    pub fn fetch(&self) -> Result<String, GitError> {
        let mut c = self.command();
        c.args(["fetch", "--all", "--prune"]);
        run(c).map(|o| last_line(&o))
    }

    /// Brings the commits of the branch followed, as git is set up to
    /// (merge or rebase).
    pub fn pull(&self) -> Result<String, GitError> {
        let mut c = self.command();
        c.arg("pull");
        run(c).map(|o| last_line(&o))
    }

    /// Sends the commits of the branch. A branch that follows nothing yet
    /// is sent to the first remote, and follows it from then on.
    pub fn push(&self) -> Result<String, GitError> {
        let status = self.status()?;
        let mut c = self.command();
        c.arg("push");
        if status.upstream.is_none() {
            let mut r = self.command();
            r.arg("remote");
            let remotes = run(r)?;
            let remotes = String::from_utf8_lossy(&remotes.stdout);
            let Some(remote) = named_remotes(&remotes).next() else {
                return Err(GitError::Failed("no remote".into()));
            };
            c.args(["--set-upstream", remote, "HEAD"]);
        }
        run(c).map(|o| last_line(&o))
    }
}

/// The remotes that `git remote` tells, one on each line, but for the one that
/// a light copy has so that nothing is ever asked of it.
pub fn named_remotes(told: &str) -> impl Iterator<Item = &str> {
    let names = told.lines().map(str::trim);
    names.filter(|name| !name.is_empty() && *name != online::parts::NOT_HERE)
}

/// Changes put aside with `git stash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    /// Its place in the list: 0 is the last one put aside.
    pub index: usize,
    /// The commit that keeps it, to know it again after the list moves.
    pub hash: String,
    /// What it was called, or git's own words ("WIP on main: 1a2b3c Fix").
    pub message: String,
    /// The branch it was made on.
    pub branch: Option<String>,
    /// When it was made, in seconds since 1970.
    pub time: i64,
}

impl Stash {
    /// `stash@{n}`, as git names it.
    pub fn name(&self) -> String {
        format!("stash@{{{}}}", self.index)
    }
}

/// Reads `git stash list --format=%gd%x1f%H%x1f%ct%x1f%gs`.
pub fn parse_stashes(text: &str) -> Vec<Stash> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.split('\x1f');
            let name = f.next()?;
            let index = name
                .strip_prefix("stash@{")?
                .strip_suffix('}')?
                .parse()
                .ok()?;
            let hash = f.next()?.to_owned();
            let time = f.next()?.parse().unwrap_or(0);
            let subject = f.next().unwrap_or("");
            // "On main: message", or "WIP on main: 1a2b3c subject".
            let (branch, message) = match subject.split_once(": ") {
                Some((head, rest)) => {
                    let branch = head
                        .strip_prefix("WIP on ")
                        .or_else(|| head.strip_prefix("On "))
                        .filter(|b| *b != "(no branch)")
                        .map(str::to_owned);
                    let message = if head.starts_with("WIP on ") {
                        subject.to_owned()
                    } else {
                        rest.to_owned()
                    };
                    (branch, message)
                }
                None => (None, subject.to_owned()),
            };
            Some(Stash {
                index,
                hash,
                message,
                branch,
                time,
            })
        })
        .collect()
}

/// Reads `--name-status -z`: each file with its letter (M, A, D, R…).
fn name_status(text: &str) -> Vec<(char, PathBuf)> {
    let mut fields = text.split('\0').filter(|f| !f.is_empty());
    let mut files = Vec::new();
    while let Some(code) = fields.next() {
        let letter = code.chars().next().unwrap_or('M');
        // A rename or a copy names the file before, then after.
        if matches!(letter, 'R' | 'C') {
            fields.next();
        }
        if let Some(path) = fields.next() {
            files.push((letter, PathBuf::from(path)));
        }
    }
    files
}

/// What `git stash` said when there was nothing to put aside.
const NOTHING_TO_STASH: &str = "No local changes to save";

impl Repo {
    /// The changes put aside, the last one first.
    pub fn stashes(&self) -> Result<Vec<Stash>, GitError> {
        let mut c = self.command();
        c.args(["stash", "list", "--format=%gd%x1f%H%x1f%ct%x1f%gs"]);
        let out = run(c)?;
        Ok(parse_stashes(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Puts the changes aside, the new files too when `untracked`; the
    /// working tree is then as at the last commit. Returns false when there
    /// was nothing to put aside.
    pub fn stash_push(&self, message: &str, untracked: bool) -> Result<bool, GitError> {
        let mut c = self.command();
        c.args(["stash", "push"]);
        if untracked {
            c.arg("--include-untracked");
        }
        if !message.trim().is_empty() {
            c.args(["--message", message.trim()]);
        }
        let out = run(c)?;
        let said = String::from_utf8_lossy(&out.stdout);
        Ok(!said.contains(NOTHING_TO_STASH))
    }

    /// Puts the changes of a stash back in the working tree, and forgets
    /// it when `drop` (`git stash pop`). The stash is named by its commit,
    /// so that another one put aside meanwhile is not taken instead.
    pub fn stash_apply(&self, stash: &Stash, drop: bool) -> Result<(), GitError> {
        self.check_stash(stash)?;
        let mut c = self.command();
        c.args(["stash", if drop { "pop" } else { "apply" }, &stash.name()]);
        run(c).map(|_| ())
    }

    /// Forgets a stash.
    pub fn stash_drop(&self, stash: &Stash) -> Result<(), GitError> {
        self.check_stash(stash)?;
        let mut c = self.command();
        c.args(["stash", "drop", &stash.name()]);
        run(c).map(|_| ())
    }

    /// The files a stash changes, with their letter (M, A, D…), the new
    /// files it keeps included.
    pub fn stash_files(&self, stash: &Stash) -> Vec<(char, PathBuf)> {
        let read = |untracked: bool| -> Option<Vec<(char, PathBuf)>> {
            let mut c = self.command();
            c.args(["stash", "show", "--name-status", "-z"]);
            if untracked {
                c.arg("--include-untracked");
            }
            c.arg(&stash.hash);
            let out = run(c).ok()?;
            Some(name_status(&String::from_utf8_lossy(&out.stdout)))
        };
        // `--include-untracked` came with git 2.32.
        read(true).or_else(|| read(false)).unwrap_or_default()
    }

    /// The stash is still at its place in the list.
    fn check_stash(&self, stash: &Stash) -> Result<(), GitError> {
        let now = self.stashes()?;
        if now
            .iter()
            .any(|s| s.index == stash.index && s.hash == stash.hash)
        {
            Ok(())
        } else {
            Err(GitError::Failed(format!("{} has moved", stash.name())))
        }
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

    /// Stages lines of a file in UTF-8.
    fn stage(
        repo: &Repo,
        path: &Path,
        text: &str,
        lines: std::ops::Range<usize>,
    ) -> Result<bool, GitError> {
        let form = Form {
            read: &|bytes| Ok(String::from_utf8(bytes.to_vec()).unwrap()),
            write: &|text, _| Ok(text.as_bytes().to_vec()),
            crlf: false,
        };
        repo.stage_lines(path, text, lines, &form)
    }

    #[test]
    fn reads_commits_briefly() {
        let text = "1764950400\x1fa1b2c3d\x1fFix the login\n1764864000\x1fe4f5a6b\x1fAdd a | pipe\nnot a commit\n";
        let commits = parse_commits(text);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].when, 1_764_950_400);
        assert_eq!(commits[0].hash, "a1b2c3d");
        assert_eq!(commits[1].subject, "Add a | pipe");
        assert_eq!(regex_escape("a.b+c@x.io"), "a\\.b\\+c@x\\.io");
    }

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
    fn lists_the_folders_git_ignores_whole() {
        if !available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-git-ignored-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["out/deep/er", "src", "logs"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        init(&dir).unwrap();
        std::fs::write(dir.join(".gitignore"), "out/\n*.log\n").unwrap();
        std::fs::write(dir.join("out/deep/er/x.js"), "x").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("logs/a.log"), "a").unwrap();
        let repo = Repo::discover(&dir).unwrap();
        // The folder, not what is inside; `logs/` holds only ignored files,
        // but no rule ignores the folder itself: it is not given.
        assert_eq!(repo.ignored_folders(&dir), [dir.join("out")]);
        assert_eq!(ignored_folders(&dir), [dir.join("out")]);
        // From a folder inside: only what is under it, from there.
        assert_eq!(
            repo.ignored_folders(&dir.join("out")),
            Vec::<PathBuf>::new()
        );
        assert_eq!(
            repo.ignored_folders(&dir.join("src")),
            Vec::<PathBuf>::new()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_the_commit_there_and_whether_it_has_another() {
        if !available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-git-head-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        assert_eq!(head(&dir), None, "no repository");
        init(&dir).unwrap();
        assert_eq!(head(&dir), None, "no commit");
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        let ran = |args: &[&str]| {
            let mut c = git(&dir);
            c.args(["-c", "user.name=Nora Petit"]);
            c.args(["-c", "user.email=nora@example.com"]);
            c.args(args);
            let out = run(c).unwrap();
            assert!(out.status.success(), "{args:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        ran(&["add", "."]);
        ran(&["commit", "-q", "-m", "First"]);
        let first = head(&dir).unwrap();
        assert_eq!(first, ran(&["rev-parse", "HEAD"]));
        assert_eq!(head(&dir.join("src")), Some(first.clone()));
        assert!(has_commit(&dir, &first));
        // A file is not a commit; nor is a text git would understand.
        let file = ran(&["rev-parse", "HEAD:src/main.rs"]);
        for other in [&file, &"1".repeat(40), "HEAD", "--help", ""] {
            assert!(!has_commit(&dir, other), "{other}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tells_the_files_git_ignores() {
        if !available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-git-among-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let ask = |files: &[&str]| {
            let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
            let mut found: Vec<String> = ignored_among(&dir, &files)?.into_iter().collect();
            found.sort();
            Ok::<_, GitError>(found)
        };
        let none: [&str; 0] = [];
        std::fs::write(dir.join(".gitignore"), "*.log\n").unwrap();
        assert_eq!(ask(&["a.log"]).unwrap(), none, "no repository");
        init(&dir).unwrap();
        for f in ["kept.log", "a.log", "src/main.rs"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let mut c = git(&dir);
        c.args(["add", "-f", "kept.log"]);
        run(c).unwrap();
        // A file that is not there, a name with the signs of git, one that
        // git tracks although a rule names it.
        assert_eq!(
            ask(&[
                "a.log",
                "kept.log",
                "src/main.rs",
                "src/new.log",
                ":(x)b.log"
            ])
            .unwrap(),
            [":(x)b.log", "a.log", "src/new.log"]
        );
        assert_eq!(ask(&["src/main.rs"]).unwrap(), none);
        assert_eq!(ask(&[]).unwrap(), none);
        // More than the pipes hold, both ways.
        let many: Vec<String> = (0..20_000).map(|i| format!("src/some/{i}.log")).collect();
        assert_eq!(ignored_among(&dir, &many).unwrap().len(), many.len());
        // A folder its repository ignores is still looked in.
        std::fs::write(dir.join(".gitignore"), "src\n").unwrap();
        let inside = ["main.rs".to_owned()];
        assert_eq!(
            ignored_among(&dir.join("src"), &inside).unwrap(),
            HashSet::new()
        );
        // Everything ignored but what is named.
        std::fs::write(dir.join(".gitignore"), "*\n!*/\n!*.rs\n").unwrap();
        assert_eq!(ask(&["dump.sql", "src/main.rs"]).unwrap(), ["dump.sql"]);
        // A warning is not a failure.
        #[cfg(unix)]
        {
            std::fs::remove_file(dir.join(".gitignore")).unwrap();
            std::os::unix::fs::symlink("rules", dir.join(".gitignore")).unwrap();
            std::fs::write(dir.join("rules"), "*.log\n").unwrap();
            assert_eq!(ask(&["src/main.rs"]).unwrap(), none);
        }
        // Accents apart from their letters, as macOS may store them.
        #[cfg(target_os = "macos")]
        {
            std::fs::remove_file(dir.join(".gitignore")).unwrap();
            std::fs::write(dir.join(".gitignore"), "cl\u{e9}s.txt\n").unwrap();
            assert_eq!(ask(&["cle\u{301}s.txt"]).unwrap(), ["cle\u{301}s.txt"]);
        }
        // A repository git does not read is not one that ignores nothing.
        trust::distrust(&dir);
        assert!(ask(&["a.log"]).is_err());
        trust::trust(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A page of a web project is often named `[id].js`, which is also a
    /// pattern: `i.js` must not be staged with it, still less lose its text.
    #[test]
    fn a_name_is_not_a_pattern() {
        if !available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-git-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        init(&dir).unwrap();
        let repo = Repo::discover(&dir).unwrap();
        let mut names = vec!["[id].js"];
        // Windows has no such name.
        if cfg!(unix) {
            names.push(":a");
        }
        let write = |text: &str| {
            for name in names.iter().chain(&["i.js"]) {
                std::fs::write(dir.join(name), text).unwrap();
            }
        };
        let own: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        let staged = || {
            let status = repo.status().unwrap();
            let mut staged: Vec<PathBuf> = status.staged().map(|f| f.path.clone()).collect();
            staged.sort_by_key(|path| own.iter().position(|p| p == path));
            staged
        };
        write("one");
        repo.stage(&own).unwrap();
        assert_eq!(staged(), own);
        repo.stage(&["i.js".into()]).unwrap();
        repo.unstage(&own, true).unwrap();
        assert_eq!(staged(), [PathBuf::from("i.js")]);
        repo.stage(&own).unwrap();
        write("two");
        repo.discard(&own).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        for name in &names {
            assert_eq!(read(name), "one", "{name}");
        }
        assert_eq!(read("i.js"), "two");
        let _ = std::fs::remove_dir_all(&dir);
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
        keep_ends_of_lines(repo.root());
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
        let blame = repo.blame(&file).unwrap();
        assert_eq!(blame.lines, [0, 0]);
        assert_eq!(blame.commits[0].author, "Test");
        assert_eq!(blame.commits[0].email, "test@example.com");
        assert_eq!(blame.commits[0].summary, "first");
        assert!(repo.blame(&repo.root().join("nowhere.txt")).is_none());
        std::fs::write(&file, "one\n2\n").unwrap();
        let s = repo.status().unwrap();
        assert_eq!(s.files[0].unstaged, Some(Change::Modified));
        repo.discard(&[PathBuf::from("a.txt")]).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\n");
        assert!(repo.status().unwrap().files.is_empty());
        // One change staged, the other left out.
        let edited = "ONE\ntwo\nthree\n";
        std::fs::write(&file, edited).unwrap();
        assert!(stage(&repo, &file, edited, 0..1).unwrap());
        assert_eq!(repo.index_text(&file).as_deref(), Some("ONE\ntwo\n"));
        assert!(!stage(&repo, &file, edited, 1..2).unwrap(), "nothing there");
        assert!(stage(&repo, &file, edited, 2..3).unwrap());
        assert_eq!(repo.index_text(&file).as_deref(), Some(edited));
        // A file not yet followed is staged as it is.
        let fresh = repo.root().join("new.txt");
        std::fs::write(&fresh, "hello\n").unwrap();
        assert!(stage(&repo, &fresh, "hello\n", 0..1).unwrap());
        assert_eq!(repo.index_text(&fresh).as_deref(), Some("hello\n"));
        repo.unstage(&[PathBuf::from("a.txt"), PathBuf::from("new.txt")], false)
            .unwrap();
        std::fs::remove_file(&fresh).unwrap();
        repo.discard(&[PathBuf::from("a.txt")]).unwrap();
        assert!(repo.status().unwrap().files.is_empty());
        // The history of a file, through a rename.
        let commit = |message: &str| {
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
                "-a",
                "-m",
                message,
            ]);
            run(c).unwrap();
        };
        std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
        commit("second");
        let mut c = repo.command();
        c.args(["mv", "a.txt", "b.txt"]);
        run(c).unwrap();
        commit("renamed");
        let moved = repo.root().join("b.txt");
        let log = repo.file_log(&moved, 50);
        let summaries: Vec<&str> = log.iter().map(|c| c.commit.summary.as_str()).collect();
        assert_eq!(summaries, ["renamed", "second", "first"]);
        assert_eq!(log[0].path, "b.txt");
        assert_eq!(log[2].path, "a.txt");
        assert_eq!(log[2].commit.author, "Test");
        assert_eq!(log[2].commit.zone.len(), 5);
        assert_eq!(
            repo.bytes_at(&log[2].commit.hash, &log[2].path).as_deref(),
            Some(&b"one\ntwo\n"[..])
        );
        assert_eq!(repo.file_log(&moved, 1).len(), 1);
        assert!(repo.file_log(&repo.root().join("nowhere"), 9).is_empty());
        // Its lines alone, and those not in a commit yet have no past.
        std::fs::write(&moved, "new\none\ntwo\nthree\nmore\n").unwrap();
        let past = |lines| -> Vec<String> {
            let log = repo.lines_log(&moved, lines, 9).unwrap();
            log.into_iter().map(|c| c.summary).collect()
        };
        assert_eq!(past(4..=4), ["second"]);
        assert_eq!(past(2..=3), ["first"]);
        assert_eq!(past(1..=5), ["second", "first"]);
        assert!(past(1..=1).is_empty());
        assert!(past(5..=5).is_empty());
        std::fs::write(repo.root().join("c.txt"), "one\n").unwrap();
        let new = repo.lines_log(&repo.root().join("c.txt"), 1..=1, 9);
        assert!(new.unwrap().is_empty());
        assert!(!repo.is_shallow());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_log_of_a_file() {
        let text = "\x1eabc\x1fAda\x1fada@example.com\x1f1700000000\x1f+0100\x1fFix: a\x1fb\n\nsrc/new.rs\n\
                    \x1edef\x1fBob\x1fbob@example.com\x1f1600000000\x1f-0500\x1fStart\n\nsrc/old.rs\n";
        let log = parse_file_log(text);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].commit.summary, "Fix: a\x1fb");
        assert_eq!(log[0].path, "src/new.rs");
        assert_eq!(log[1].commit.time, 1_600_000_000);
        assert_eq!(log[1].commit.zone, "-0500");
        assert_eq!(log[1].path, "src/old.rs");
    }

    #[test]
    fn branch_names() {
        for good in ["main", "feature/login", "fix-12", "v1.2", "été"] {
            assert!(valid_branch_name(good), "{good}");
        }
        for bad in [
            "", "-x", "/a", "a/", "a..b", "a b", "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b",
            "x.lock", "a//b", "a@{1}", "@", ".hidden", "a/.b", "end.",
        ] {
            assert!(!valid_branch_name(bad), "{bad}");
        }
    }

    /// A command with these words, whose commits nobody signs.
    pub(crate) fn unsigned(mut command: Command, args: &[&str]) -> Command {
        command.args(["-c", "commit.gpgsign=false"]).args(args);
        command
    }

    /// Runs git in `dir`, as someone with a name.
    fn git_in(dir: &Path, args: &[&str]) -> String {
        let mut c = git(dir);
        c.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args);
        last_line(&run(c).unwrap())
    }

    /// Files come back as they were committed: Git for Windows writes the
    /// ends of lines of Windows unless told otherwise. What it does then has
    /// its own test, `a_repository_that_writes_the_ends_of_lines_of_windows`.
    fn keep_ends_of_lines(dir: &Path) {
        git_in(dir, &["config", "core.autocrlf", "false"]);
    }

    #[test]
    fn a_path_written_otherwise_is_of_the_repository() {
        if !available() {
            return;
        }
        let base = std::env::temp_dir().join(format!("vyron-git-ways-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("real/src")).unwrap();
        init(&base.join("real")).unwrap();
        // By a link; on Windows, where only some may make one, as people
        // write it, without the mark of the paths of the disk.
        #[cfg(unix)]
        let way = {
            std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
            base.join("link")
        };
        #[cfg(not(unix))]
        let way = base.join("real");
        let repo = Repo::discover(&way).unwrap();
        assert_ne!(repo.root(), way);
        std::fs::write(way.join("src/a.txt"), "one\n").unwrap();
        git_in(&way, &["add", "."]);
        git_in(&way, &["commit", "-q", "-m", "first"]);
        let rel = |path: &str| repo.relative(&way.join(path));
        assert_eq!(rel("src/a.txt"), Some("src/a.txt".into()));
        assert!(repo.blame(&way.join("src/a.txt")).is_some());
        // Deleted with its folder, it keeps its place.
        std::fs::remove_dir_all(way.join("src")).unwrap();
        assert_eq!(rel("src/a.txt"), Some("src/a.txt".into()));
        assert!(repo.head_text(&way.join("src/a.txt")).is_some());
        // Next to it is not in it.
        assert_eq!(repo.relative(&base.join("other.txt")), None);
        assert_eq!(repo.relative(Path::new("src/a.txt")), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_repository_that_writes_the_ends_of_lines_of_windows() {
        if !available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-git-crlf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        init(&dir).unwrap();
        let repo = Repo::discover(&dir).unwrap();
        // What Git for Windows does when nothing is told to it.
        git_in(repo.root(), &["config", "core.autocrlf", "true"]);
        let file = repo.root().join("a.txt");
        let read = || std::fs::read_to_string(&file).unwrap();
        // The editor holds `\n` alone, whatever the file has.
        let held = |text: &str| text.replace("\r\n", "\n");
        let margin = |head: &str| {
            let text = held(&read());
            let old: Vec<&str> = head.split('\n').collect();
            let new: Vec<&str> = text.split('\n').collect();
            diff_lines(&old, &new)
        };
        let written = "one\r\ntwo\r\nthree\r\n";
        std::fs::write(&file, written).unwrap();
        repo.stage_all().unwrap();
        git_in(repo.root(), &["commit", "-q", "-m", "first"]);
        // Taken out again by Git: nothing changed, in the list nor the margin.
        std::fs::remove_file(&file).unwrap();
        repo.discard(&["a.txt".into()]).unwrap();
        assert_eq!(read(), written);
        assert!(repo.status().unwrap().files.is_empty());
        let head = repo.head_text(&file).unwrap();
        assert_eq!(head, "one\ntwo\nthree\n");
        assert_eq!(margin(&head), []);
        // Two lines changed, one staged: it is stored as the others are.
        let edited = "ONE\r\ntwo\r\nTHREE\r\n";
        std::fs::write(&file, edited).unwrap();
        assert_eq!(margin(&head).len(), 2);
        assert!(stage(&repo, &file, &held(edited), 0..1).unwrap());
        assert_eq!(repo.index_text(&file).as_deref(), Some("ONE\ntwo\nthree\n"));
        // Given back: what is staged, with the ends of lines of Windows.
        repo.discard(&["a.txt".into()]).unwrap();
        assert_eq!(read(), "ONE\r\ntwo\r\nthree\r\n");
        // A new file, staged by its lines.
        let new = repo.root().join("new.txt");
        std::fs::write(&new, "x\r\ny\r\n").unwrap();
        assert!(stage(&repo, &new, "x\ny\n", 0..2).unwrap());
        assert_eq!(repo.index_text(&new).as_deref(), Some("x\ny\n"));
        assert!(repo.status().unwrap().unstaged().next().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_stashes() {
        let text = "stash@{0}\x1fa1b2\x1f1764950400\x1fOn main: half a login page\n\
stash@{1}\x1fc3d4\x1f1764864000\x1fWIP on fix: 9f8e7d6 Fix the parser\n\
stash@{2}\x1fe5f6\x1f1764777600\x1fOn (no branch): detached\n\
garbage\n";
        let list = parse_stashes(text);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].message, "half a login page");
        assert_eq!(list[0].branch.as_deref(), Some("main"));
        assert_eq!(list[1].message, "WIP on fix: 9f8e7d6 Fix the parser");
        assert_eq!(list[1].branch.as_deref(), Some("fix"));
        assert_eq!(list[1].name(), "stash@{1}");
        assert_eq!(list[2].branch, None);
        assert_eq!(list[2].time, 1_764_777_600);
    }

    #[test]
    fn changes_are_put_aside_and_back() {
        if !available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-git-stash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        init(&dir).unwrap();
        let repo = Repo::discover(&dir).unwrap();
        for (k, v) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git_in(repo.root(), &["config", k, v]);
        }
        keep_ends_of_lines(repo.root());
        std::fs::write(repo.root().join("a.txt"), "one\n").unwrap();
        repo.stage_all().unwrap();
        repo.commit("first", false).unwrap();
        assert!(!repo.stash_push("", true).unwrap(), "nothing to put aside");
        assert!(repo.stashes().unwrap().is_empty());

        std::fs::write(repo.root().join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(repo.root().join("new.txt"), "new\n").unwrap();
        assert!(repo.stash_push("half done", true).unwrap());
        assert!(repo.status().unwrap().files.is_empty(), "clean again");
        std::fs::write(repo.root().join("a.txt"), "zero\none\n").unwrap();
        assert!(repo.stash_push("", false).unwrap());
        let list = repo.stashes().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].message.starts_with("WIP on "));
        assert_eq!(list[1].message, "half done");
        let mut files = repo.stash_files(&list[1]);
        files.sort();
        assert_eq!(
            files,
            [
                ('A', PathBuf::from("new.txt")),
                ('M', PathBuf::from("a.txt"))
            ]
        );

        // The list moved: the old name of a stash is refused.
        repo.stash_drop(&list[0]).unwrap();
        assert!(repo.stash_apply(&list[1], true).is_err());
        let list = repo.stashes().unwrap();
        repo.stash_apply(&list[0], false).unwrap();
        assert_eq!(
            std::fs::read_to_string(repo.root().join("a.txt")).unwrap(),
            "one\ntwo\n"
        );
        assert!(repo.root().join("new.txt").exists());
        assert_eq!(repo.stashes().unwrap().len(), 1, "applied, kept");
        repo.discard(&[PathBuf::from("a.txt")]).unwrap();
        std::fs::remove_file(repo.root().join("new.txt")).unwrap();
        repo.stash_apply(&list[0], true).unwrap();
        assert!(repo.stashes().unwrap().is_empty(), "popped");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn branches_go_and_come_back() {
        if !available() {
            return;
        }
        let base = std::env::temp_dir().join(format!("vyron-git-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        // A remote, and two clones of it.
        git_in(&base, &["init", "-q", "--bare", "remote.git"]);
        let clone = |name: &str| {
            let config = "core.autocrlf=false";
            git_in(&base, &["clone", "-q", "-c", config, "remote.git", name]);
        };
        clone("one");
        let one = Repo::discover(&base.join("one")).unwrap();
        for (k, v) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git_in(one.root(), &["config", k, v]);
        }
        std::fs::write(one.root().join("a.txt"), "a\n").unwrap();
        one.stage_all().unwrap();
        one.commit("first", false).unwrap();
        // Nothing followed yet: the branch goes to the remote, and follows it.
        one.push().unwrap();
        assert!(one.status().unwrap().upstream.is_some());
        let main = one.status().unwrap().branch.unwrap();

        one.create_branch("feature").unwrap();
        assert_eq!(one.status().unwrap().branch.as_deref(), Some("feature"));
        assert!(one.create_branch("feature").is_err(), "already there");
        one.push().unwrap();

        clone("two");
        let two = Repo::discover(&base.join("two")).unwrap();
        let names = |r: &Repo| -> Vec<(String, bool, bool)> {
            r.branches()
                .unwrap()
                .into_iter()
                .map(|b| (b.name, b.current, b.remote))
                .collect()
        };
        // `origin/main` is followed by `main`: only `origin/feature` is left.
        assert_eq!(
            names(&two),
            [
                (main.clone(), true, false),
                ("origin/feature".into(), false, true)
            ]
        );
        let feature = two.branches().unwrap().remove(1);
        two.switch(&feature).unwrap();
        assert_eq!(two.status().unwrap().branch.as_deref(), Some("feature"));
        assert_eq!(names(&two)[0], ("feature".into(), true, false));
        let back = two
            .branches()
            .unwrap()
            .into_iter()
            .find(|b| b.name == main)
            .unwrap();
        two.switch(&back).unwrap();

        // A commit from one, fetched then pulled into two.
        one.switch(
            &one.branches()
                .unwrap()
                .into_iter()
                .find(|b| b.name == main)
                .unwrap(),
        )
        .unwrap();
        std::fs::write(one.root().join("a.txt"), "a\nb\n").unwrap();
        one.stage_all().unwrap();
        one.commit("second", false).unwrap();
        one.push().unwrap();
        two.fetch().unwrap();
        assert_eq!(two.status().unwrap().behind, 1);
        two.pull().unwrap();
        assert_eq!(
            std::fs::read_to_string(two.root().join("a.txt")).unwrap(),
            "a\nb\n"
        );
        assert_eq!(two.status().unwrap().behind, 0);
        let _ = std::fs::remove_dir_all(&base);
    }
}
