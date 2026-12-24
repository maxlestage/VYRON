//! Worktrees: more than one branch of a repository checked out at once,
//! each in its own folder (`git worktree`) — the ground of Parallel
//! Workspaces.

use crate::{GitError, Repo, git, run};
use std::path::{Path, PathBuf};

/// A working tree of the repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Worktree {
    /// Its folder.
    pub path: PathBuf,
    /// The commit checked out.
    pub head: Option<String>,
    /// The branch checked out, without `refs/heads/`; none when detached.
    pub branch: Option<String>,
    /// The first one: that of the repository itself.
    pub main: bool,
    /// Bare: no files.
    pub bare: bool,
    /// Why it is locked, when it is (may be empty).
    pub locked: Option<String>,
    /// Why git would remove it: its folder is gone.
    pub prunable: Option<String>,
}

impl Worktree {
    /// Its name: the branch, or the short commit when detached.
    pub fn name(&self) -> String {
        match (&self.branch, &self.head) {
            (Some(b), _) => b.clone(),
            (None, Some(h)) => h.chars().take(8).collect(),
            _ => self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }
}

/// Reads `git worktree list --porcelain`.
pub fn parse(text: &str) -> Vec<Worktree> {
    let mut list = Vec::new();
    let mut current: Option<Worktree> = None;
    for line in text.lines() {
        if line.is_empty() {
            list.extend(current.take());
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            list.extend(current.take());
            current = Some(Worktree {
                path: from_git(value, cfg!(windows)),
                ..Worktree::default()
            });
            continue;
        }
        let Some(w) = current.as_mut() else {
            continue;
        };
        match key {
            "HEAD" => w.head = Some(value.to_owned()),
            "branch" => {
                w.branch = Some(
                    value
                        .strip_prefix("refs/heads/")
                        .unwrap_or(value)
                        .to_owned(),
                )
            }
            "bare" => w.bare = true,
            "locked" => w.locked = Some(value.to_owned()),
            "prunable" => w.prunable = Some(value.to_owned()),
            _ => {}
        }
    }
    list.extend(current);
    if let Some(first) = list.first_mut() {
        first.main = true;
    }
    list
}

/// Where a worktree is, as it stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    /// Files changed, staged or not, and new.
    pub changed: usize,
    /// Commits ahead of the branch it follows.
    pub ahead: usize,
    /// Commits behind it.
    pub behind: usize,
    /// Whether it follows a branch.
    pub upstream: bool,
    /// The subject of its last commit.
    pub subject: String,
    /// When that commit was made, in seconds.
    pub when: i64,
}

/// Reads `git status --porcelain=v2 --branch`.
pub fn parse_status(text: &str) -> State {
    let mut state = State::default();
    for line in text.lines() {
        if let Some(ab) = line.strip_prefix("# branch.ab ") {
            let mut parts = ab.split(' ');
            let take = |p: Option<&str>| {
                p.map(|s| s.trim_start_matches(['+', '-']))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0)
            };
            state.ahead = take(parts.next());
            state.behind = take(parts.next());
        } else if line.starts_with("# branch.upstream ") {
            state.upstream = true;
        } else if !line.starts_with('#') && !line.is_empty() {
            state.changed += 1;
        }
    }
    state
}

/// The state of the worktree at `path`.
pub fn state(path: &Path) -> Result<State, GitError> {
    let mut c = git(path);
    c.args([
        "status",
        "--porcelain=v2",
        "--branch",
        "--untracked-files=normal",
    ]);
    let out = run(c)?;
    let mut state = parse_status(&String::from_utf8_lossy(&out.stdout));
    let mut c = git(path);
    c.args(["log", "-1", "--format=%ct%x00%s"]);
    if let Ok(out) = run(c) {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some((when, subject)) = text.trim_end().split_once('\0') {
            state.when = when.parse().unwrap_or(0);
            state.subject = subject.to_owned();
        }
    }
    Ok(state)
}

/// A folder name from a branch: `feature/login` gives `feature-login`.
pub fn slug(branch: &str) -> String {
    let mut out = String::new();
    for c in branch.chars() {
        if c.is_alphanumeric() || c == '.' || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches(['-', '.']).to_owned()
}

/// Where a new worktree for `branch` goes: next to the repository,
/// `vyron-feature-login` for `vyron`, numbered when the name is taken.
pub fn suggested_path(main: &Path, branch: &str) -> PathBuf {
    let parent = main.parent().unwrap_or(main);
    let name = main
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "worktree".into());
    let slug = slug(branch);
    let base = if slug.is_empty() {
        name
    } else {
        format!("{name}-{slug}")
    };
    let mut path = parent.join(&base);
    let mut n = 2;
    while path.exists() {
        path = parent.join(format!("{base}-{n}"));
        n += 1;
    }
    path
}

/// A path Git wrote: on Windows it puts `/` between the names, and the paths
/// made from it would have both separators.
fn from_git(path: &str, windows: bool) -> PathBuf {
    if windows {
        return path.replace('/', r"\").into();
    }
    path.into()
}

/// A path as Git takes it to make a folder: on Windows, without the `\\?\` of
/// the paths of the disk, from which it cannot make one. The rest of VYRON
/// has `plain` of `vyron-core` for this, which this crate does not depend on.
pub(crate) fn for_git(path: &Path) -> PathBuf {
    if cfg!(windows)
        && let Some(path) = path.to_str().and_then(without_mark)
    {
        return path.into();
    }
    path.to_path_buf()
}

/// The path of a drive or of a share without its mark, when it has one. Too
/// long, or with a reserved name, Git refuses it with the mark or without.
fn without_mark(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    if let Some(share) = rest.strip_prefix(r"UNC\") {
        return Some(format!(r"\\{share}"));
    }
    let drive = matches!(rest.as_bytes(), [d, b':', b'\\', ..] if d.is_ascii_alphabetic());
    drive.then(|| rest.to_owned())
}

impl Repo {
    /// The worktrees of the repository, its own first.
    pub fn worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        let mut c = self.command();
        c.args(["worktree", "list", "--porcelain"]);
        let out = run(c)?;
        Ok(parse(&String::from_utf8_lossy(&out.stdout)))
    }

    /// Checks out `branch` in a new worktree at `path`: an existing branch,
    /// or a new one made from `base` (the commit checked out when none).
    pub fn add_worktree(
        &self,
        path: &Path,
        branch: &str,
        new: bool,
        base: Option<&str>,
    ) -> Result<(), GitError> {
        let path = for_git(path);
        let mut c = self.command();
        c.args(["worktree", "add"]);
        if new {
            c.arg("-b").arg(branch).arg(path);
            if let Some(base) = base {
                c.arg(base);
            }
        } else {
            c.arg(path).arg(branch);
        }
        run(c).map(|_| ())
    }

    /// Removes a worktree: its folder, and git forgets it. `force` removes
    /// it with its changes.
    pub fn remove_worktree(&self, path: &Path, force: bool) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["worktree", "remove"]);
        if force {
            c.arg("--force");
        }
        c.arg(for_git(path));
        run(c).map(|_| ())
    }

    /// Forgets the worktrees whose folder is gone.
    pub fn prune_worktrees(&self) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["worktree", "prune"]);
        run(c).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list_of_worktrees() {
        let text = "worktree /src/app\nHEAD 1111111111111111111111111111111111111111\nbranch refs/heads/main\n\n\
                    worktree /src/app-login\nHEAD 2222222222222222222222222222222222222222\nbranch refs/heads/feature/login\nlocked on a USB key\n\n\
                    worktree /src/app-try\nHEAD 3333333333333333333333333333333333333333\ndetached\nprunable gitdir file points to non-existent location\n";
        let list = parse(text);
        assert_eq!(list.len(), 3);
        assert!(list[0].main && !list[1].main);
        assert_eq!(list[0].name(), "main");
        assert_eq!(list[1].branch.as_deref(), Some("feature/login"));
        assert_eq!(list[1].locked.as_deref(), Some("on a USB key"));
        assert_eq!(list[2].branch, None);
        assert_eq!(list[2].name(), "33333333");
        assert!(list[2].prunable.is_some());
        assert_eq!(list[2].path, Path::new("/src/app-try"));
    }

    #[test]
    fn a_path_of_git_has_the_separators_of_the_system() {
        let is = |path: &str, windows| from_git(path, windows).display().to_string();
        assert_eq!(is("C:/src/app-login", true), r"C:\src\app-login");
        assert_eq!(is("//disk/src/app", true), r"\\disk\src\app");
        // Elsewhere `\` can be in a name.
        assert_eq!(is(r"/src/my\app", false), r"/src/my\app");
    }

    #[test]
    fn reads_the_state_of_a_worktree() {
        let text = "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n\
                    1 .M N... 100644 100644 100644 a b src/main.rs\n? notes.txt\n";
        let s = parse_status(text);
        assert_eq!((s.changed, s.ahead, s.behind, s.upstream), (2, 2, 1, true));
        assert_eq!(parse_status("# branch.head main\n"), State::default());
    }

    #[test]
    fn names_the_folder_of_a_new_worktree() {
        assert_eq!(slug("feature/login"), "feature-login");
        assert_eq!(slug("fix: the bug!"), "fix-the-bug");
        let dir = std::env::temp_dir().join(format!("vyron-wt-{}", std::process::id()));
        let main = dir.join("app");
        std::fs::create_dir_all(&main).unwrap();
        assert_eq!(
            suggested_path(&main, "feature/login"),
            dir.join("app-feature-login")
        );
        std::fs::create_dir_all(dir.join("app-feature-login")).unwrap();
        assert_eq!(
            suggested_path(&main, "feature/login"),
            dir.join("app-feature-login-2")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn makes_and_removes_worktrees() {
        if !crate::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-wt-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let main = dir.join("app");
        std::fs::create_dir_all(&main).unwrap();
        crate::init(&main).unwrap();
        let sh = |args: &[&str]| {
            let mut c = git(&main);
            c.args(["-c", "user.name=T", "-c", "user.email=t@example.com"]);
            c.args(args);
            run(c).unwrap();
        };
        std::fs::write(main.join("a.txt"), "a").unwrap();
        sh(&["add", "."]);
        sh(&["commit", "-qm", "First"]);
        let repo = Repo::discover(&main).unwrap();
        let path = suggested_path(repo.root(), "feature/x");
        repo.add_worktree(&path, "feature/x", true, None).unwrap();
        let list = repo.worktrees().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].branch.as_deref(), Some("feature/x"));
        // Its own state: a change there is not one here.
        std::fs::write(path.join("b.txt"), "b").unwrap();
        assert_eq!(state(&path).unwrap().changed, 1);
        let here = state(repo.root()).unwrap();
        assert_eq!(here.changed, 0);
        assert_eq!(here.subject, "First");
        // Changed: removed only by force.
        assert!(repo.remove_worktree(&path, false).is_err());
        repo.remove_worktree(&path, true).unwrap();
        assert_eq!(repo.worktrees().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_worktree_is_made_beside_a_folder_as_the_disk_names_it() {
        if !crate::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vyron-wt-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let main = dir.join("app").canonicalize().unwrap();
        crate::init(&main).unwrap();
        let mut c = git(&main);
        c.args(["-c", "user.name=T", "-c", "user.email=t@example.com"]);
        c.args(["commit", "-q", "--allow-empty", "-m", "First"]);
        run(c).unwrap();
        let repo = Repo::discover(&main).unwrap();
        let path = suggested_path(&main, "x");
        repo.add_worktree(&path, "x", true, None).unwrap();
        assert!(path.join(".git").is_file());
        repo.remove_worktree(&path, false).unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn git_reads_the_paths_without_the_mark_of_windows() {
        let usual = |path| without_mark(path);
        assert_eq!(usual(r"\\?\C:\a\b").as_deref(), Some(r"C:\a\b"));
        assert_eq!(usual(r"\\?\UNC\srv\x").as_deref(), Some(r"\\srv\x"));
        assert_eq!(usual(r"\\?\Volume{1}\a"), None);
        assert_eq!(usual(r"C:\a"), None);
        assert_eq!(usual("/home/nora/shop"), None);
    }
}
