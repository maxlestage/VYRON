//! What git is in the middle of — a merge, a rebase, a cherry-pick, a
//! revert stopped on a conflict — and how to go on, skip or give up; and
//! the interactive rebase: commits reordered, reworded, squashed, dropped.

use crate::{GitError, Repo, run, slash};
use std::path::{Path, PathBuf};

/// Something git started and has not finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// A merge waits for its conflicts to be solved.
    Merge,
    /// A rebase stopped at step `done` of `total`.
    Rebase {
        /// The steps done, the one stopped at included.
        done: usize,
        /// All the steps.
        total: usize,
    },
    /// A cherry-pick stopped on a conflict.
    CherryPick,
    /// A revert stopped on a conflict.
    Revert,
}

impl Operation {
    /// The git command that goes on with it.
    fn command(self) -> &'static str {
        match self {
            Operation::Merge => "merge",
            Operation::Rebase { .. } => "rebase",
            Operation::CherryPick => "cherry-pick",
            Operation::Revert => "revert",
        }
    }

    /// Whether the commit where it stopped can be skipped (a merge has none).
    pub fn can_skip(self) -> bool {
        !matches!(self, Operation::Merge)
    }
}

/// What to do with a commit in an interactive rebase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Keep it as it is.
    Pick,
    /// Keep it, with this message.
    Reword(String),
    /// Melt it into the commit before, the two messages together.
    Squash,
    /// Melt it into the commit before, its message dropped.
    Fixup,
    /// Leave it out.
    Drop,
}

/// A commit of an interactive rebase and what to do with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Its full hash.
    pub hash: String,
    /// What to do with it.
    pub action: Action,
}

/// Why a plan of an interactive rebase cannot be run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// No commit is kept.
    Empty,
    /// The first commit kept is to be melted into one before it.
    MeltsFirst,
    /// A new message is empty.
    NoMessage,
}

/// `text` quoted for the shell git runs its editors and `exec` lines in.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The todo list git follows, the oldest commit first; the new messages are
/// read from the files `message(i)` gives for step `i`.
pub fn todo(steps: &[Step], message: impl Fn(usize) -> PathBuf) -> Result<String, PlanError> {
    let kept: Vec<&Step> = steps.iter().filter(|s| s.action != Action::Drop).collect();
    match kept.first() {
        None => return Err(PlanError::Empty),
        Some(s) if matches!(s.action, Action::Squash | Action::Fixup) => {
            return Err(PlanError::MeltsFirst);
        }
        _ => {}
    }
    let mut out = String::new();
    for (i, s) in steps.iter().enumerate() {
        match &s.action {
            Action::Pick => out.push_str(&format!("pick {}\n", s.hash)),
            Action::Reword(text) => {
                if text.trim().is_empty() {
                    return Err(PlanError::NoMessage);
                }
                out.push_str(&format!("pick {}\n", s.hash));
                out.push_str(&format!(
                    "exec git commit --amend --only --allow-empty --no-verify -F {}\n",
                    quote(&forward(&message(i)))
                ));
            }
            Action::Squash => out.push_str(&format!("squash {}\n", s.hash)),
            Action::Fixup => out.push_str(&format!("fixup {}\n", s.hash)),
            Action::Drop => out.push_str(&format!("drop {}\n", s.hash)),
        }
    }
    Ok(out)
}

impl Repo {
    /// The folder git keeps its own files in (`.git`, or elsewhere for a
    /// worktree).
    pub fn git_dir(&self) -> Option<PathBuf> {
        let mut c = self.command();
        c.args(["rev-parse", "--absolute-git-dir"]);
        let out = run(c).ok()?;
        let dir = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (!dir.is_empty()).then(|| PathBuf::from(dir))
    }

    /// What git is in the middle of, if anything.
    pub fn operation(&self) -> Option<Operation> {
        let dir = self.git_dir()?;
        match crate::elsewhere::place(self.root()) {
            Some((there, ..)) => operation_there(&*there, &dir),
            None => operation_in(&dir),
        }
    }

    /// Goes on with what git stopped: the files solved in the editor (no
    /// conflict marker left) are staged first; a file still in conflict
    /// stops it, and is returned.
    pub fn operation_continue(&self, op: Operation) -> Result<(), GitError> {
        let status = self.status()?;
        let mut solved = Vec::new();
        for f in &status.files {
            if f.staged != Some(crate::Change::Conflict)
                && f.unstaged != Some(crate::Change::Conflict)
            {
                continue;
            }
            let marked = match crate::elsewhere::place(&self.root) {
                Some((there, ..)) => self.has_markers_there(&*there, &slash(&f.path))?,
                None => {
                    let text = std::fs::read_to_string(self.root.join(&f.path));
                    has_markers(&text.unwrap_or_default())
                }
            };
            if marked {
                return Err(GitError::Failed(format!("conflict: {}", slash(&f.path))));
            }
            solved.push(f.path.clone());
        }
        if !solved.is_empty() {
            self.stage(&solved)?;
        }
        let mut c = self.command();
        // The message git prepared is kept as it is.
        c.env("GIT_EDITOR", "true");
        if op == Operation::Merge {
            c.args(["commit", "--no-edit"]);
        } else {
            c.args([op.command(), "--continue"]);
        }
        run(c).map(|_| ())
    }

    /// Whether a file of the other computer still has the markers of a
    /// conflict: the one here may be older.
    fn has_markers_there(
        &self,
        there: &dyn crate::elsewhere::There,
        file: &str,
    ) -> Result<bool, GitError> {
        let top = self.output(&["rev-parse", "--show-toplevel"])?;
        let top = String::from_utf8_lossy(&top);
        let said = there.lines(top.trim_end_matches(['\n', '\r']), &[file])?;
        let name = format!("{file}:");
        let lines: Vec<&str> = said
            .lines()
            .filter_map(|line| line.strip_prefix(&name))
            .collect();
        Ok(has_markers(&lines.join("\n")))
    }

    /// Leaves out the commit where git stopped, and goes on.
    pub fn operation_skip(&self, op: Operation) -> Result<(), GitError> {
        let mut c = self.command();
        c.env("GIT_EDITOR", "true");
        c.args([op.command(), "--skip"]);
        run(c).map(|_| ())
    }

    /// Gives up: everything goes back as it was before it started.
    pub fn operation_abort(&self, op: Operation) -> Result<(), GitError> {
        let mut c = self.command();
        c.args([op.command(), "--abort"]);
        run(c).map(|_| ())
    }

    /// The commits from HEAD back to `from` (included) on the first-parent
    /// line, the oldest first, and the commit they sit on (`None`: `from`
    /// is the first commit). `None` when `from` is not on that line, or a
    /// merge is among them.
    pub fn rebase_range(&self, from: &str) -> Option<(Vec<String>, Option<String>)> {
        let mut c = self.command();
        c.args(["rev-list", "--first-parent", "--parents", "HEAD"]);
        let out = run(c).ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut picked = Vec::new();
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let hash = words.next()?.to_owned();
            let parents: Vec<&str> = words.collect();
            if parents.len() > 1 {
                return None;
            }
            let base = parents.first().map(|p| (*p).to_owned());
            let found = hash == from;
            picked.push(hash);
            if found {
                picked.reverse();
                return Some((picked, base));
            }
        }
        None
    }

    /// Runs an interactive rebase of the commits on `base` (`None`: from
    /// the first commit) as `steps` say. A conflict stops it half way: the
    /// error says so, and [`Repo::operation`] tells what is left.
    pub fn rebase_interactive(&self, base: Option<&str>, steps: &[Step]) -> Result<(), GitError> {
        if crate::elsewhere::holds(&self.root) {
            // Its list of steps would be a file of this computer.
            return Err(crate::elsewhere::refused());
        }
        let dir = self
            .git_dir()
            .ok_or_else(|| GitError::Failed("no git folder".into()))?;
        let message = |i: usize| dir.join(format!("vyron-message-{i}"));
        let todo = todo(steps, message).map_err(|e| GitError::Failed(format!("{e:?}")))?;
        for (i, s) in steps.iter().enumerate() {
            if let Action::Reword(text) = &s.action {
                std::fs::write(message(i), text).map_err(|e| GitError::Failed(e.to_string()))?;
            }
        }
        let list = dir.join("vyron-todo");
        std::fs::write(&list, todo).map_err(|e| GitError::Failed(e.to_string()))?;
        let mut c = self.command();
        c.env(
            "GIT_SEQUENCE_EDITOR",
            format!("cp {}", quote(&forward(&list))),
        )
        // Squashed messages are kept together as git writes them.
        .env("GIT_EDITOR", "true")
        .args(["rebase", "-i", "--no-autosquash"]);
        match base {
            Some(b) => c.arg(b),
            None => c.arg("--root"),
        };
        let result = run(c).map(|_| ());
        let _ = std::fs::remove_file(&list);
        result
    }
}

/// A whole path with `/` between its parts, as the shell of git reads it on
/// every system.
fn forward(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Whether `text` still has the markers of a conflict.
fn has_markers(text: &str) -> bool {
    text.lines()
        .any(|l| l.starts_with("<<<<<<< ") || l == "=======" || l.starts_with(">>>>>>> "))
}

/// What git is in the middle of in the git folder `dir`.
pub fn operation_in(dir: &Path) -> Option<Operation> {
    let number = |p: PathBuf| -> usize {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0)
    };
    let merge = dir.join("rebase-merge");
    if merge.is_dir() {
        return Some(Operation::Rebase {
            done: number(merge.join("msgnum")),
            total: number(merge.join("end")),
        });
    }
    let apply = dir.join("rebase-apply");
    if apply.is_dir() {
        return Some(Operation::Rebase {
            done: number(apply.join("next")),
            total: number(apply.join("last")),
        });
    }
    if dir.join("MERGE_HEAD").exists() {
        return Some(Operation::Merge);
    }
    if dir.join("CHERRY_PICK_HEAD").exists() {
        return Some(Operation::CherryPick);
    }
    if dir.join("REVERT_HEAD").exists() {
        return Some(Operation::Revert);
    }
    None
}

/// The same in a git folder of another computer.
fn operation_there(there: &dyn crate::elsewhere::There, dir: &Path) -> Option<Operation> {
    let (merge, apply) = ("rebase-merge", "rebase-apply");
    let files = [
        "rebase-merge/head-name",
        "rebase-merge/msgnum",
        "rebase-merge/end",
        "rebase-apply/next",
        "rebase-apply/last",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
    ];
    let said = there.lines(dir.to_str()?, &files).ok()?;
    let is = |name: &str| said.lines().any(|line| line.starts_with(name));
    let number = |name: &str| -> usize {
        let line = said.lines().find_map(|line| line.strip_prefix(name));
        line.and_then(|n| n.strip_prefix(':')?.trim().parse().ok())
            .unwrap_or(0)
    };
    if is(merge) {
        return Some(Operation::Rebase {
            done: number("rebase-merge/msgnum"),
            total: number("rebase-merge/end"),
        });
    }
    if is(apply) {
        return Some(Operation::Rebase {
            done: number("rebase-apply/next"),
            total: number("rebase-apply/last"),
        });
    }
    let all = [
        ("MERGE_HEAD", Operation::Merge),
        ("CHERRY_PICK_HEAD", Operation::CherryPick),
        ("REVERT_HEAD", Operation::Revert),
    ];
    all.into_iter().find(|(f, _)| is(f)).map(|(_, op)| op)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(hash: &str, action: Action) -> Step {
        Step {
            hash: hash.into(),
            action,
        }
    }

    #[test]
    fn the_todo_list_says_what_to_do() {
        let steps = [
            step("aaa", Action::Pick),
            step("bbb", Action::Reword("New words".into())),
            step("ccc", Action::Squash),
            step("ddd", Action::Fixup),
            step("eee", Action::Drop),
        ];
        let todo = todo(&steps, |i| PathBuf::from(format!("/g/m-{i}"))).unwrap();
        assert_eq!(
            todo,
            "pick aaa\npick bbb\n\
             exec git commit --amend --only --allow-empty --no-verify -F '/g/m-1'\n\
             squash ccc\nfixup ddd\ndrop eee\n"
        );
        let first = [step("aaa", Action::Drop), step("bbb", Action::Fixup)];
        assert_eq!(todo_of(&first), Err(PlanError::MeltsFirst));
        assert_eq!(todo_of(&[step("aaa", Action::Drop)]), Err(PlanError::Empty));
        let empty = [step("aaa", Action::Reword(" ".into()))];
        assert_eq!(todo_of(&empty), Err(PlanError::NoMessage));
        assert_eq!(quote("it's"), r"'it'\''s'");
    }

    /// A repository with a commit for each of `files`, in order.
    fn repo_with(name: &str, files: &[(&str, &str, &str)]) -> Option<(Repo, Vec<String>)> {
        if !crate::available() {
            return None;
        }
        let dir = std::env::temp_dir().join(format!("vyron-seq-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::init(&dir).unwrap();
        let repo = Repo::discover(&dir).unwrap();
        for (k, v) in [
            ("user.name", "Nora Petit"),
            ("user.email", "nora@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            run(git_args(&repo, &["config", k, v])).unwrap();
        }
        let mut hashes = Vec::new();
        for (file, text, message) in files {
            std::fs::write(repo.root().join(file), text).unwrap();
            repo.stage_all().unwrap();
            repo.commit(message, false).unwrap();
            hashes.push(head(&repo));
        }
        Some((repo, hashes))
    }

    fn git_args(repo: &Repo, args: &[&str]) -> std::process::Command {
        let mut c = repo.command();
        c.args(args);
        c
    }

    fn head(repo: &Repo) -> String {
        let out = run(git_args(repo, &["rev-parse", "HEAD"])).unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn subjects(repo: &Repo) -> Vec<String> {
        let out = run(git_args(repo, &["log", "--format=%s"])).unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn commits_are_reordered_reworded_melted_and_dropped() {
        let Some((repo, h)) = repo_with(
            "rebase",
            &[
                ("a.txt", "a\n", "first"),
                ("b.txt", "b\n", "second"),
                ("c.txt", "c\n", "third"),
                ("d.txt", "d\n", "fourth"),
                ("e.txt", "e\n", "fifth"),
            ],
        ) else {
            return;
        };
        let (range, base) = repo.rebase_range(&h[1]).unwrap();
        assert_eq!(range, h[1..].to_vec());
        assert_eq!(base.as_deref(), Some(h[0].as_str()));
        let (all, root) = repo.rebase_range(&h[0]).unwrap();
        assert_eq!((all.len(), root), (5, None));

        let steps = [
            step(&h[3], Action::Reword("fourth, said better".into())),
            step(&h[1], Action::Pick),
            step(&h[2], Action::Fixup),
            step(&h[4], Action::Drop),
        ];
        repo.rebase_interactive(Some(&h[0]), &steps).unwrap();
        assert_eq!(subjects(&repo), ["second", "fourth, said better", "first"]);
        assert!(repo.root().join("c.txt").exists(), "melted, not lost");
        assert!(!repo.root().join("e.txt").exists(), "dropped");
        assert_eq!(repo.operation(), None);
    }

    #[test]
    fn a_conflict_stops_and_is_continued_or_given_up() {
        let Some((repo, h)) = repo_with(
            "conflict",
            &[
                ("a.txt", "one\n", "first"),
                ("a.txt", "two\n", "second"),
                ("a.txt", "three\n", "third"),
            ],
        ) else {
            return;
        };
        // Swapped, the two changes of the same line meet.
        let steps = [step(&h[2], Action::Pick), step(&h[1], Action::Pick)];
        assert!(repo.rebase_interactive(Some(&h[0]), &steps).is_err());
        let op = repo.operation().unwrap();
        assert_eq!(op, Operation::Rebase { done: 1, total: 2 });
        assert_eq!(repo.status().unwrap().operation, Some(op));
        // Markers left: not yet.
        let err = repo.operation_continue(op).unwrap_err();
        assert_eq!(err, GitError::Failed("conflict: a.txt".into()));

        repo.operation_abort(op).unwrap();
        assert_eq!(repo.operation(), None);
        assert_eq!(head(&repo), h[2], "back as it was");

        assert!(repo.rebase_interactive(Some(&h[0]), &steps).is_err());
        std::fs::write(repo.root().join("a.txt"), "three\n").unwrap();
        // The next step meets the same line again, and stops there.
        assert!(repo.operation_continue(op).is_err());
        let op = repo.operation().unwrap();
        assert_eq!(op, Operation::Rebase { done: 2, total: 2 });
        std::fs::write(repo.root().join("a.txt"), "two\n").unwrap();
        repo.operation_continue(op).unwrap();
        assert_eq!(repo.operation(), None);
        assert_eq!(subjects(&repo), ["second", "third", "first"]);
    }

    /// Git reads a name that starts with `:` as one of its patterns, unless
    /// it is told not to. Windows has no such name.
    #[cfg(unix)]
    #[test]
    fn a_solved_file_is_staged_whatever_its_name() {
        let Some((repo, h)) = repo_with(
            "names",
            &[
                (":a", "one\n", "first"),
                (":a", "two\n", "second"),
                (":a", "three\n", "third"),
            ],
        ) else {
            return;
        };
        let steps = [step(&h[2], Action::Pick)];
        assert!(repo.rebase_interactive(Some(&h[0]), &steps).is_err());
        let op = repo.operation().unwrap();
        std::fs::write(repo.root().join(":a"), "three\n").unwrap();
        repo.operation_continue(op).unwrap();
        assert_eq!(repo.operation(), None);
        assert_eq!(subjects(&repo), ["third", "first"]);
        let _ = std::fs::remove_dir_all(repo.root());
    }

    fn todo_of(steps: &[Step]) -> Result<String, PlanError> {
        todo(steps, |_| PathBuf::from("m"))
    }

    #[test]
    fn markers_left_are_seen() {
        assert!(has_markers("a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> x\n"));
        assert!(!has_markers("a\n== not a marker\n"));
    }
}
