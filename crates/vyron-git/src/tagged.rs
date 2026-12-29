//! A version of the project put in Git: the commit of the files that say it,
//! its tag, then both sent together.

use crate::{GitError, Repo, named_remotes, run, slash};
use std::path::PathBuf;

/// Where a version goes when it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Going {
    /// The remote: `origin`.
    pub remote: String,
    /// The branch there.
    pub branch: String,
    /// Whether the branch checked out follows it already.
    follows: bool,
}

impl Repo {
    /// Whether the project has a tag of this name.
    pub fn has_tag(&self, name: &str) -> bool {
        let mut c = self.command();
        c.args(["show-ref", "--verify", "--quiet"]);
        c.arg(format!("refs/tags/{name}"));
        run(c).is_ok()
    }

    /// The whole id of the commit this tag is on.
    pub fn commit_of_tag(&self, name: &str) -> Option<String> {
        let mut c = self.command();
        c.args(["rev-parse", "--verify", "--quiet"]);
        c.arg(format!("refs/tags/{name}^{{commit}}"));
        let said = run(c).ok()?.stdout;
        let commit = String::from_utf8_lossy(&said).trim().to_owned();
        (!commit.is_empty()).then_some(commit)
    }

    /// Whether Git takes this name for a tag.
    pub fn may_be_a_tag(&self, name: &str) -> bool {
        let mut c = self.command();
        c.arg("check-ref-format");
        c.arg(format!("refs/tags/{name}"));
        // An option of Git is not a name of anything.
        !name.starts_with('-') && run(c).is_ok()
    }

    /// Makes a commit of these files as they are on the disk, and of nothing
    /// else: what is staged of the others stays staged. Gives its short name.
    pub fn commit_only(&self, paths: &[PathBuf], message: &str) -> Result<String, GitError> {
        // A file Git does not know yet cannot be named in a commit.
        self.with_paths(&["add", "--intent-to-add"], paths)?;
        let mut c = self.command();
        c.args([
            "--literal-pathspecs",
            "commit",
            "--only",
            "-m",
            message,
            "--",
        ]);
        for path in paths {
            c.arg(slash(path));
        }
        run(c)?;
        let mut c = self.command();
        c.args(["rev-parse", "--short", "HEAD"]);
        let told = run(c)?.stdout;
        Ok(String::from_utf8_lossy(&told).trim().to_owned())
    }

    /// Puts a tag with this text on the last commit. The titles of Markdown
    /// stay: Git would take them for comments.
    pub fn add_tag(&self, name: &str, text: &str) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["tag", "--annotate", "--cleanup=whitespace", "-m", text]);
        c.args(["--", name]);
        run(c).map(|_| ())
    }

    /// Where the branch checked out goes: where it is followed, else to the
    /// first remote under the same name. None without a remote, or when no
    /// branch is checked out.
    pub fn going(&self) -> Option<Going> {
        let told = |args: &[&str]| {
            let out = self.output(args).ok()?;
            let text = String::from_utf8_lossy(&out).trim().to_owned();
            (!text.is_empty()).then_some(text)
        };
        let branch = told(&["symbolic-ref", "--quiet", "--short", "HEAD"])?;
        let set = |key: &str| told(&["config", &format!("branch.{branch}.{key}")]);
        let there = set("merge").and_then(|m| Some(m.strip_prefix("refs/heads/")?.to_owned()));
        let remotes = told(&["remote"])?;
        // `.` is this repository: a branch may follow another one of here.
        let followed = set("remote").filter(|r| named_remotes(&remotes).any(|n| n == r));
        if let (Some(remote), Some(branch)) = (followed, there) {
            return Some(Going {
                remote,
                branch,
                follows: true,
            });
        }
        let remote = named_remotes(&remotes).next()?.to_owned();
        Some(Going {
            remote,
            branch,
            follows: false,
        })
    }

    /// Sends the branch checked out and this tag: both, or none of them.
    pub fn send_tagged(&self, to: &Going, tag: &str) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["push", "--atomic"]);
        if !to.follows {
            c.arg("--set-upstream");
        }
        c.args(["--", &to.remote]);
        c.arg(format!("HEAD:refs/heads/{}", to.branch));
        c.arg(format!("refs/tags/{tag}:refs/tags/{tag}"));
        run(c).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn git(dir: &Path, args: &[&str]) -> String {
        let mut command = std::process::Command::new("git");
        crate::no_window(&mut command);
        let out = command.current_dir(dir).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// A repository on `main` with two files, and an empty one where it is
    /// sent; none without git here.
    fn project(name: &str) -> Option<(PathBuf, Repo)> {
        if !crate::available() {
            return None;
        }
        let dir = std::env::temp_dir().join(format!("vyron-tg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let here = dir.join("here");
        std::fs::create_dir_all(&here).unwrap();
        git(&dir, &["init", "-q", "--bare", "there.git"]);
        git(&here, &["-c", "init.defaultBranch=main", "init", "-q"]);
        for (key, value) in [
            ("user.name", "Nora Petit"),
            ("user.email", "nora@example.com"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(&here, &["config", key, value]);
        }
        git(&here, &["remote", "add", "origin", "../there.git"]);
        let repo = Repo::discover(&here).unwrap();
        for file in ["VERSION", "work.txt"] {
            std::fs::write(here.join(file), "1.0.0\n").unwrap();
        }
        repo.stage_all().unwrap();
        repo.commit("first", false).unwrap();
        Some((dir, repo))
    }

    #[test]
    fn a_version_is_committed_alone_tagged_then_sent_whole() {
        let Some((dir, repo)) = project("sent") else {
            return;
        };
        let here = dir.join("here");
        for (file, text) in [
            ("VERSION", "1.1.0\n"),
            ("[notes].md", "new\n"),
            ("work.txt", "not over\n"),
        ] {
            std::fs::write(here.join(file), text).unwrap();
        }
        repo.stage(&["work.txt".into()]).unwrap();
        let files = ["VERSION".into(), "[notes].md".into()];
        let made = repo.commit_only(&files, "Version 1.1.0").unwrap();
        assert_eq!(made, git(&here, &["rev-parse", "--short", "HEAD"]));
        let told = git(&here, &["show", "--format=", "--name-only", "HEAD"]);
        assert_eq!(told, "VERSION\n[notes].md");
        // What was ready for another commit still is.
        assert_eq!(git(&here, &["status", "--porcelain"]), "M  work.txt");

        assert!(!repo.has_tag("v1.1.0") && repo.may_be_a_tag("v1.1.0"));
        for no in ["v1 1", "-d", "v..1", ""] {
            assert!(!repo.may_be_a_tag(no), "{no:?}");
        }
        repo.add_tag("v1.1.0", "v1.1.0\n\n## Added\n\n- A list")
            .unwrap();
        assert!(repo.has_tag("v1.1.0"));
        // The commit, not the tag that has its own text.
        let commit = git(&here, &["rev-parse", "HEAD"]);
        assert_eq!(repo.commit_of_tag("v1.1.0"), Some(commit));
        assert_eq!(repo.commit_of_tag("v9.9.9"), None);
        assert!(repo.add_tag("v1.1.0", "again").is_err());
        let text = git(&here, &["tag", "-l", "--format=%(contents)", "v1.1.0"]);
        assert!(text.contains("## Added"), "{text}");

        let to = repo.going().unwrap();
        assert_eq!((&*to.remote, &*to.branch), ("origin", "main"));
        repo.send_tagged(&to, "v1.1.0").unwrap();
        let there = dir.join("there.git");
        let names = git(&there, &["for-each-ref", "--format=%(refname)"]);
        assert_eq!(names, "refs/heads/main\nrefs/tags/v1.1.0");
        assert!(repo.going().unwrap().follows);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_is_sent_when_the_branch_is_behind() {
        let Some((dir, repo)) = project("behind") else {
            return;
        };
        let (here, there) = (dir.join("here"), dir.join("there.git"));
        // The branch goes under the name it follows.
        git(&here, &["push", "-q", "-u", "origin", "main:stable"]);
        let to = repo.going().unwrap();
        assert_eq!((&*to.branch, to.follows), ("stable", true));
        let commit = |text: &str| {
            std::fs::write(here.join("VERSION"), text).unwrap();
            repo.commit_only(&["VERSION".into()], text).unwrap();
        };
        commit("theirs");
        git(&here, &["push", "-q", "origin", "HEAD:stable"]);
        git(&here, &["reset", "-q", "--hard", "HEAD~1"]);
        commit("ours");
        repo.add_tag("v2", "v2").unwrap();
        assert!(repo.send_tagged(&to, "v2").is_err());
        let names = git(&there, &["for-each-ref", "--format=%(refname)"]);
        assert_eq!(names, "refs/heads/stable");
        git(&here, &["checkout", "-q", "--detach"]);
        assert_eq!(repo.going(), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
