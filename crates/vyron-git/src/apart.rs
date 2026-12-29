//! What sets a project apart from its last commit, and a copy of the project
//! as it was at a commit, to make again there what was made then.

use crate::worktree::for_git;
use crate::{GitError, Repo, elsewhere, git, is_id, nothing_downloaded, run, run_in_own, slash};
use std::path::Path;

/// The state of a repository, for what is made from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Apart {
    /// The whole id of the commit checked out; none before the first one.
    pub commit: Option<String>,
    /// The files that are not as in this commit, new ones included, from the
    /// root of the repository, with `/`. Not those Git ignores.
    pub files: Vec<String>,
}

impl Repo {
    /// The commit checked out, and what is not as in it.
    pub fn apart(&self) -> Result<Apart, GitError> {
        let status = self.status()?;
        let new = |path: &Path| path.as_os_str().to_string_lossy().ends_with('/');
        let mut files: Vec<String> = Vec::new();
        let mut folders = Vec::new();
        for file in &status.files {
            // Of a new folder, Git says its name alone.
            match new(&file.path) {
                true => folders.push(file.path.as_os_str().to_string_lossy()),
                false => files.push(slash(&file.path)),
            }
            files.extend(file.from.as_deref().map(slash));
        }
        if !folders.is_empty() {
            files.extend(self.untracked()?.iter().map(|path| slash(path)));
            // A repository of its own, in this one: Git looks no further.
            for name in folders {
                if !files.iter().any(|file| file.starts_with(&*name)) {
                    files.push(name.into_owned());
                }
            }
        }
        files.sort();
        files.dedup();
        Ok(Apart {
            commit: crate::head(&self.root),
            files,
        })
    }

    /// Makes a copy of the project as it was at `commit`, whole, in the new
    /// folder `to`: with its history, and nothing of what is in no commit.
    /// The project does not change, and nothing is downloaded.
    ///
    /// The settings of the project stay behind, and its hooks: only those of
    /// the person run programs there.
    pub fn copy_at(&self, commit: &str, to: &Path) -> Result<(), GitError> {
        if !is_id(commit) || elsewhere::holds(&self.root) {
            return Err(GitError::Failed(format!("{commit} is not here")));
        }
        // All its objects: this commit may be in no branch any more.
        let mut copy = self.command();
        copy.args(["clone", "--quiet", "--local", "--no-checkout"])
            .args(["--template=", "--"])
            .arg(for_git(&self.root))
            .arg(for_git(to));
        // From this disk, and from nowhere else.
        copy.env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "file");
        run(copy)?;
        let mut there = git(to);
        // As the project writes the ends of its lines.
        for name in ["core.autocrlf", "core.eol"] {
            if let Some(value) = self.setting(name) {
                there.args(["-c", &format!("{name}={value}")]);
            }
        }
        there.args(["checkout", "--quiet", "--detach", commit, "--"]);
        run_in_own(nothing_downloaded(there)).map(drop)
    }

    pub(crate) fn setting(&self, name: &str) -> Option<String> {
        let mut c = self.command();
        c.args(["config", "--get", name]);
        let out = run(c).ok()?;
        let value = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (!value.is_empty()).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Shop(PathBuf);

    impl Shop {
        fn new(name: &str) -> Shop {
            let name = format!("vyron-git-apart-{name}-{}", std::process::id());
            let base = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&base);
            let shop = Shop(base);
            std::fs::create_dir_all(shop.root()).unwrap();
            crate::init(&shop.root()).unwrap();
            shop.git(&["config", "core.autocrlf", "false"]);
            shop
        }

        fn root(&self) -> PathBuf {
            self.0.join("shop")
        }

        fn git(&self, args: &[&str]) {
            let mut c = git(&self.root());
            c.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]);
            run(crate::tests::unsigned(c, args)).unwrap();
        }

        fn writes(&self, file: &str, text: &str) {
            let path = self.root().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn commits(&self) -> String {
            self.git(&["add", "."]);
            self.git(&["commit", "-q", "-m", "one"]);
            crate::head(&self.root()).unwrap()
        }

        fn apart(&self) -> Apart {
            Repo::discover(&self.root()).unwrap().apart().unwrap()
        }
    }

    impl Drop for Shop {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_in_no_commit_is_named() {
        let shop = Shop::new("named");
        shop.writes("a.txt", "a");
        let before = Apart {
            commit: None,
            files: vec!["a.txt".into()],
        };
        assert_eq!(shop.apart(), before);
        for name in ["b.txt", "c.txt", "src/été d.txt"] {
            shop.writes(name, name);
        }
        shop.writes(".gitignore", "*.log\n");
        let commit = shop.commits();
        let clean = Apart {
            commit: Some(commit.clone()),
            files: Vec::new(),
        };
        assert_eq!(shop.apart(), clean);
        shop.writes("a.log", "ignored");
        assert_eq!(shop.apart(), clean);
        // Changed, staged, gone, given another name, new in a new folder, and
        // a repository inside.
        shop.writes("a.txt", "other");
        shop.writes("b.txt", "staged");
        shop.git(&["add", "b.txt"]);
        shop.git(&["mv", "c.txt", "e.txt"]);
        std::fs::remove_file(shop.root().join("src/été d.txt")).unwrap();
        shop.writes("new/deep/f.txt", "f");
        std::fs::create_dir_all(shop.root().join("inside")).unwrap();
        crate::init(&shop.root().join("inside")).unwrap();
        shop.writes("inside/g.txt", "g");
        let apart = shop.apart();
        assert_eq!(apart.commit, Some(commit));
        assert_eq!(
            apart.files,
            [
                "a.txt",
                "b.txt",
                "c.txt",
                "e.txt",
                "inside/",
                "new/deep/f.txt",
                "src/été d.txt"
            ]
        );
    }

    #[test]
    fn a_copy_is_the_project_as_it_was_then() {
        let shop = Shop::new("copy");
        let hook = shop.root().join(".git/hooks/post-checkout");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\ntouch ran\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        shop.writes("src/a.txt", "one\n");
        let first = shop.commits();
        shop.writes("src/a.txt", "two\n");
        shop.git(&["add", "."]);
        // The first commit is in no branch any more.
        shop.git(&["commit", "-q", "--amend", "-m", "two"]);
        shop.writes("notes.txt", "in no commit");
        let repo = Repo::discover(&shop.root()).unwrap();
        let before = shop.apart();
        let to = shop.0.join("a copy");
        repo.copy_at(&first, &to).unwrap();
        let read = |name: &str| std::fs::read_to_string(to.join(name)).ok();
        assert_eq!(read("src/a.txt").as_deref(), Some("one\n"));
        assert_eq!((read("notes.txt"), read("ran")), (None, None));
        assert_eq!(crate::head(&to), Some(first.clone()));
        assert_eq!(shop.apart(), before);
        // Not over what is there, nor at what is no commit.
        assert!(repo.copy_at(&first, &to).is_err());
        for bad in ["HEAD", "--all", &"0".repeat(40)] {
            assert!(repo.copy_at(bad, &shop.0.join("other")).is_err(), "{bad}");
        }
    }
}
