//! Branches brought together and taken away: what a merge brings, and what
//! would be lost with a branch.

use crate::sequence::Operation;
use crate::{Branch, Change, GitError, Repo, run};

/// How a merge ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merged {
    /// The branch checked out had everything already.
    Nothing,
    /// It has these many commits more.
    Brought(usize),
    /// It stopped on files changed on both sides: [`Repo::operation`] says
    /// so until it is finished or given up.
    Stopped,
}

/// What is known of a branch before it is deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    /// Its name.
    pub name: String,
    /// Its last commit.
    pub tip: String,
    /// How many of its commits are in no other branch, nor tag.
    pub lone: usize,
    /// The first lines of their messages, the last ones first: some of them.
    pub subjects: Vec<String>,
    /// The branch of a remote it follows, when it is still there.
    pub stays: Option<String>,
    /// The other folder where it is checked out: git keeps it then.
    pub held: Option<String>,
}

/// How many messages are told.
const TOLD: &str = "-n5";

impl Branch {
    /// Its whole name, which nothing else has: not a tag, nor an option.
    fn whole(&self) -> String {
        let folder = if self.remote { "remotes" } else { "heads" };
        format!("refs/{folder}/{}", self.name)
    }
}

impl Repo {
    fn told(&self, args: &[&str]) -> Result<String, GitError> {
        let out = self.output(args)?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    /// Brings the commits of `branch` in the one checked out, in a new commit
    /// when both went their own way.
    pub fn merge(&self, branch: &Branch) -> Result<Merged, GitError> {
        let whole = branch.whole();
        let brought = self.told(&["rev-list", "--count", &format!("HEAD..{whole}")])?;
        let brought = brought.parse().unwrap_or(0);
        if brought == 0 {
            return Ok(Merged::Nothing);
        }
        let mut c = self.command();
        c.args(["merge", "-m", &self.words(branch), &whole]);
        let Err(why) = run(c) else {
            return Ok(Merged::Brought(brought));
        };
        let conflicts = |status: &crate::Status| {
            let mut files = status.files.iter();
            files.any(|f| f.change() == Some(Change::Conflict))
        };
        let stopped = self.operation() == Some(Operation::Merge)
            && self.status().is_ok_and(|status| conflicts(&status));
        if stopped {
            Ok(Merged::Stopped)
        } else {
            Err(why)
        }
    }

    /// The message of a merge, in the words of git: it would write the whole
    /// name.
    fn words(&self, branch: &Branch) -> String {
        let kind = match branch.remote {
            true => "remote-tracking branch",
            false => "branch",
        };
        let into = match self.current_branch() {
            Some(here) if here != "main" && here != "master" => format!(" into {here}"),
            _ => String::new(),
        };
        format!("Merge {kind} '{}'{into}", branch.name)
    }

    /// What would go with the branch `name` of this computer.
    pub fn leaving(&self, name: &str) -> Result<Leaving, GitError> {
        let whole = format!("refs/heads/{name}");
        let format =
            "--format=%(objectname)%00%(worktreepath)%00%(upstream:short)%00%(upstream:track)";
        let told = self.told(&["for-each-ref", format, &whole])?;
        let mut parts = told.lines().next().unwrap_or_default().split('\0');
        let mut part = || parts.next().unwrap_or_default().to_owned();
        let (tip, held, stays, track) = (part(), part(), part(), part());
        if tip.is_empty() {
            return Err(GitError::Failed(format!("no branch {name}")));
        }
        let but = format!("--exclude={name}");
        let elsewhere = [
            &tip,
            "--not",
            "HEAD",
            &but,
            "--branches",
            "--remotes",
            "--tags",
        ];
        let asked = |first: &[&'static str]| self.told(&[first, &elsewhere[..]].concat());
        let lone = asked(&["rev-list", "--count"])?.parse().unwrap_or(0);
        let subjects = if lone == 0 {
            Vec::new()
        } else {
            let told = asked(&["log", TOLD, "--format=%s"])?;
            told.lines().map(str::to_owned).collect()
        };
        Ok(Leaving {
            name: name.to_owned(),
            tip,
            lone,
            subjects,
            stays: Some(stays).filter(|s| !s.is_empty() && track != "[gone]"),
            held: Some(held).filter(|h| !h.is_empty()),
        })
    }

    /// Deletes a branch of this computer, as it was when it was looked at:
    /// false, and nothing done, when it has other commits since. The branch
    /// of the remote stays.
    pub fn delete_branch(&self, branch: &Leaving) -> Result<bool, GitError> {
        let whole = format!("refs/heads/{}", branch.name);
        if self.told(&["rev-parse", "--verify", "--quiet", &whole])? != branch.tip {
            return Ok(false);
        }
        let mut c = self.command();
        c.args(["branch", "-D", "--", &branch.name]);
        run(c).map(|_| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn git(dir: &Path, args: &[&str]) {
        let mut command = std::process::Command::new("git");
        crate::no_window(&mut command);
        let out = command.current_dir(dir).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }

    /// A repository on `main`, with a first commit; none without git here.
    fn project(name: &str) -> Option<(PathBuf, Repo)> {
        if !crate::available() {
            return None;
        }
        let dir = std::env::temp_dir().join(format!("vyron-br-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["-c", "init.defaultBranch=main", "init", "-q"]);
        for (key, value) in [
            ("user.name", "Nora Petit"),
            ("user.email", "nora@example.com"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(&dir, &["config", key, value]);
        }
        let repo = Repo::discover(&dir).unwrap();
        commit(&repo, "a.txt", "one\n", "first");
        Some((dir, repo))
    }

    fn commit(repo: &Repo, file: &str, text: &str, message: &str) {
        std::fs::write(repo.root().join(file), text).unwrap();
        repo.stage_all().unwrap();
        repo.commit(message, false).unwrap();
    }

    fn branch(repo: &Repo, name: &str) -> Branch {
        let mut all = repo.every_branch().unwrap().into_iter();
        all.find(|b| b.name == name).unwrap()
    }

    #[test]
    fn a_branch_comes_in_the_one_checked_out() {
        let Some((dir, repo)) = project("merge") else {
            return;
        };
        let main = branch(&repo, "main");
        repo.create_branch("feature/list").unwrap();
        commit(&repo, "b.txt", "b\n", "a list");
        commit(&repo, "b.txt", "b\nc\n", "a longer list");
        // A tag of the same name is not what is merged.
        git(&dir, &["tag", "feature/list", "main"]);
        repo.switch(&main).unwrap();
        let feature = branch(&repo, "feature/list");
        assert_eq!(repo.merge(&feature).unwrap(), Merged::Brought(2));
        assert_eq!(repo.merge(&feature).unwrap(), Merged::Nothing);
        assert!(dir.join("b.txt").exists());

        // Each went its own way: a commit brings them together.
        repo.switch(&feature).unwrap();
        commit(&repo, "c.txt", "c\n", "another file");
        repo.switch(&main).unwrap();
        commit(&repo, "d.txt", "d\n", "here too");
        assert_eq!(repo.merge(&feature).unwrap(), Merged::Brought(1));
        assert_eq!(
            repo.told(&["log", "-1", "--format=%s"]).unwrap(),
            "Merge branch 'feature/list'"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_merge_stops_at_a_conflict_or_is_refused_whole() {
        let Some((dir, repo)) = project("stops") else {
            return;
        };
        let main = branch(&repo, "main");
        repo.create_branch("other").unwrap();
        commit(&repo, "a.txt", "two\n", "two");
        repo.switch(&main).unwrap();
        let other = branch(&repo, "other");

        // A change not committed would be lost: git refuses, and nothing began.
        std::fs::write(dir.join("a.txt"), "mine\n").unwrap();
        let why = repo.merge(&other).unwrap_err().to_string();
        assert!(why.contains("a.txt"), "{why}");
        assert_eq!(repo.operation(), None);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "mine\n"
        );

        repo.stage_all().unwrap();
        repo.commit("mine", false).unwrap();
        assert_eq!(repo.merge(&other).unwrap(), Merged::Stopped);
        assert_eq!(repo.operation(), Some(Operation::Merge));
        repo.operation_abort(Operation::Merge).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "mine\n"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_goes_with_a_branch_is_told_before() {
        let Some((dir, repo)) = project("leaves") else {
            return;
        };
        let main = branch(&repo, "main");
        repo.create_branch("safe").unwrap();
        repo.create_branch("lone").unwrap();
        for n in 1..=7 {
            commit(&repo, "a.txt", &format!("{n}\n"), &format!("step {n}"));
        }
        repo.switch(&main).unwrap();
        let safe = repo.leaving("safe").unwrap();
        assert_eq!((safe.lone, safe.subjects.len()), (0, 0));
        assert_eq!((&safe.stays, &safe.held), (&None, &None));
        assert!(repo.delete_branch(&safe).unwrap());

        let lone = repo.leaving("lone").unwrap();
        assert_eq!(lone.lone, 7);
        assert_eq!(
            lone.subjects,
            ["step 7", "step 6", "step 5", "step 4", "step 3"]
        );
        // A tag keeps them.
        git(&dir, &["tag", "v1", "lone"]);
        assert_eq!(repo.leaving("lone").unwrap().lone, 0);
        git(&dir, &["tag", "-d", "v1"]);

        // Another commit since the question: it stays.
        repo.switch(&branch(&repo, "lone")).unwrap();
        commit(&repo, "a.txt", "8\n", "step 8");
        repo.switch(&main).unwrap();
        assert!(!repo.delete_branch(&lone).unwrap());
        assert!(repo.delete_branch(&repo.leaving("lone").unwrap()).unwrap());
        let left = repo.branches().unwrap();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(repo.leaving("lone").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_branch_open_elsewhere_says_where() {
        let Some((dir, repo)) = project("held") else {
            return;
        };
        let other = dir.join("other-folder");
        let path = other.to_string_lossy().into_owned();
        git(&dir, &["worktree", "add", "-q", "-b", "there", &path]);
        let held = repo.leaving("there").unwrap();
        assert!(held.held.as_ref().unwrap().ends_with("other-folder"));
        assert!(repo.delete_branch(&held).is_err(), "git keeps it");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_branch_of_the_remote_stays() {
        let Some((dir, repo)) = project("remote") else {
            return;
        };
        let far = dir.join("far.git");
        let far = far.to_string_lossy().into_owned();
        git(&dir, &["init", "-q", "--bare", &far]);
        git(&dir, &["remote", "add", "origin", &far]);
        let main = branch(&repo, "main");
        repo.create_branch("feature").unwrap();
        commit(&repo, "b.txt", "b\n", "sent");
        repo.push().unwrap();
        repo.switch(&main).unwrap();
        let feature = repo.leaving("feature").unwrap();
        assert_eq!(feature.lone, 0, "it is on the remote");
        assert_eq!(feature.stays.as_deref(), Some("origin/feature"));
        assert!(repo.delete_branch(&feature).unwrap());
        // It can still be merged, from there.
        let there = branch(&repo, "origin/feature");
        assert!(there.remote);
        assert_eq!(repo.merge(&there).unwrap(), Merged::Brought(1));
        let _ = std::fs::remove_dir_all(dir);
    }
}
