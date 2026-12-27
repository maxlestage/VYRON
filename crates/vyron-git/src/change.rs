//! A change as a whole: the files the next commit would hold, or those a
//! branch changed since it left another one, with their texts before and
//! after — the ground of what VYRON says of a change.

use crate::authorship::{self, Contribution};
use crate::{GitError, Repo, run, slash, trusted};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The branches a branch usually leaves from, when the remote does not
/// say its own.
const USUAL: &[&str] = &["main", "master", "trunk", "develop"];

/// A file of a change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangedFile {
    /// Relative to the repository; after the change.
    pub path: PathBuf,
    /// Its name before, when it was renamed.
    pub from: Option<PathBuf>,
    /// The lines added (none counted for a binary file).
    pub added: usize,
    /// The lines removed.
    pub removed: usize,
    /// Its lines were not counted: git does not know it yet.
    pub new: bool,
}

/// What a file is on a side of a change; nothing is said of one that is
/// not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content<'a> {
    /// There, but too large, or not a file: not read.
    NotRead,
    /// Its bytes.
    Text(&'a [u8]),
}

/// Where the texts of one side of a change are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Side {
    /// Nowhere: there is no commit yet.
    Nothing,
    /// In a commit.
    Commit(String),
    /// In what is staged.
    Index,
    /// In the files themselves.
    Files,
}

/// A change: its files, and its two sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeSet {
    /// The files that differ, in the order of their paths.
    pub files: Vec<ChangedFile>,
    /// Before it.
    pub before: Side,
    /// After it.
    pub after: Side,
}

/// Where a branch left another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fork {
    /// The other branch: `origin/main`.
    pub from: String,
    /// The last commit they share.
    pub commit: String,
    /// The commits made since.
    pub commits: usize,
}

/// Reads `git diff --numstat -M -z`.
fn parse_numstat(text: &str) -> Vec<ChangedFile> {
    let mut out = Vec::new();
    let mut records = text.split('\0');
    while let Some(record) = records.next() {
        let mut parts = record.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // A renamed file has its two names after, each in its record.
        let (path, from) = if path.is_empty() {
            let (Some(from), Some(to)) = (records.next(), records.next()) else {
                break;
            };
            (to, Some(PathBuf::from(from)))
        } else {
            (path, None)
        };
        out.push(ChangedFile {
            path: PathBuf::from(path),
            from,
            added: added.parse().unwrap_or(0),
            removed: removed.parse().unwrap_or(0),
            new: false,
        });
    }
    out
}

/// Runs a git that answers while it is asked: `input` is written aside,
/// so that neither waits for the other for ever. `read` reads the answer
/// as it comes; what it leaves is not waited for.
fn ask<T>(
    mut command: Command,
    input: Vec<u8>,
    read: impl FnOnce(&mut dyn BufRead) -> T,
) -> Result<T, GitError> {
    if let Some(answer) = crate::elsewhere::answer(&command, Some(&input)) {
        return answer.map(|out| read(&mut out.stdout.as_slice()));
    }
    trusted(&command)?;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| GitError::Missing(e.to_string()))?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let answer = std::thread::scope(|s| {
        if let Some(mut stdin) = stdin {
            s.spawn(move || {
                // Git gone, there is nobody to ask: its answer says it.
                let _ = stdin.write_all(&input);
            });
        }
        // Dropped at the end of the reading: git then stops, and the
        // writer with it.
        stdout.map(|out| read(&mut BufReader::new(out)))
    });
    let _ = child.wait();
    answer.ok_or_else(|| GitError::Failed("no answer".into()))
}

/// The refs a branch may be compared with.
fn bases() -> Vec<String> {
    let usual = USUAL.iter().flat_map(|b| {
        [
            format!("refs/remotes/origin/{b}"),
            format!("refs/heads/{b}"),
        ]
    });
    std::iter::once("refs/remotes/origin/HEAD".to_owned())
        .chain(usual)
        .collect()
}

impl Repo {
    /// The commit checked out, if there is one.
    pub fn head(&self) -> Option<String> {
        self.word(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
    }

    /// The first line git answers, if it answers one.
    fn word(&self, args: &[&str]) -> Option<String> {
        let out = self.output(args).ok()?;
        let text = String::from_utf8_lossy(&out);
        let line = text.lines().next().unwrap_or_default().trim();
        (!line.is_empty()).then(|| line.to_owned())
    }

    fn numstat(&self, args: &[&str]) -> Result<Vec<ChangedFile>, GitError> {
        let mut c = self.command();
        c.args(["diff", "--numstat", "-M", "-z", "--no-color"])
            .args(["--no-ext-diff", "--no-textconv"])
            .args(args)
            .arg("--");
        let out = run(c)?;
        Ok(parse_numstat(&String::from_utf8_lossy(&out.stdout)))
    }

    /// What the next commit would hold: what is `staged`, or else every
    /// change, new files included, as VYRON commits it. A file in
    /// conflict is not staged yet: it is left out of what is.
    pub fn next_commit(&self, staged: bool) -> Result<ChangeSet, GitError> {
        let head = self.head();
        let before = head.clone().map_or(Side::Nothing, Side::Commit);
        if staged {
            return Ok(ChangeSet {
                files: self.numstat(&["--cached", "--diff-filter=u"])?,
                before,
                after: Side::Index,
            });
        }
        let mut files = match &head {
            Some(head) => self.numstat(&[head])?,
            None => Vec::new(),
        };
        for path in self.untracked()? {
            files.push(ChangedFile {
                path,
                new: true,
                ..ChangedFile::default()
            });
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(ChangeSet {
            files,
            before,
            after: Side::Files,
        })
    }

    /// Where the branch checked out left the branch it comes from: the
    /// one the remote gives first (`origin/HEAD`), or else a `main` or a
    /// `master`; for that branch itself, the one it follows on the remote.
    /// `None` when it has no commit of its own.
    pub fn fork(&self) -> Option<Fork> {
        let here = self.current_branch();
        let head = self.head()?;
        let main = self.word(&[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ]);
        let known = |name: &str| {
            self.word(&["rev-parse", "--verify", "--quiet", "--end-of-options", name])
                .is_some()
        };
        // The branch may be gone from the remote since.
        let from = main.filter(|b| known(b)).or_else(|| {
            USUAL
                .iter()
                .flat_map(|b| [format!("origin/{b}"), (*b).to_owned()])
                .find(|b| known(b))
        });
        let is_here = |from: &str| {
            here.as_deref()
                .is_some_and(|h| from == h || from.strip_prefix("origin/") == Some(h))
        };
        let from = match from {
            Some(from) if !is_here(&from) => from,
            _ => self.word(&[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ])?,
        };
        let commit = self.word(&["merge-base", &from, &head])?;
        let commits = self
            .word(&["rev-list", "--count", &format!("{commit}..{head}")])?
            .parse()
            .ok()?;
        (commits > 0).then_some(Fork {
            from,
            commit,
            commits,
        })
    }

    /// What the branch changed since `fork`, its commits only.
    pub fn since_fork(&self, fork: &Fork) -> Result<ChangeSet, GitError> {
        let head = self
            .head()
            .ok_or_else(|| GitError::Failed("no commit yet".into()))?;
        Ok(ChangeSet {
            files: self.numstat(&[&fork.commit, &head])?,
            before: Side::Commit(fork.commit.clone()),
            after: Side::Commit(head),
        })
    }

    /// A file of the working tree; not through a link, whose content git
    /// does not follow.
    fn file_content(&self, path: &Path, largest: u64) -> Option<Option<Vec<u8>>> {
        let path = self.root().join(path);
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > largest {
            return Some(None);
        }
        Some(std::fs::read(&path).ok())
    }

    /// Gives the content of each of `paths` on a side, one after the
    /// other, with its place in `paths`: only one is held at a time. One
    /// larger than what `largest` says of it is there but not read.
    /// Blocks.
    pub fn read_contents(
        &self,
        side: &Side,
        paths: &[PathBuf],
        largest: &dyn Fn(&Path) -> u64,
        each: &mut dyn FnMut(usize, Content<'_>),
    ) -> Result<(), GitError> {
        let start = match side {
            Side::Nothing => return Ok(()),
            Side::Files => {
                // One that is only on the other computer is there.
                let elsewhere = crate::elsewhere::holds(self.root());
                for (i, path) in paths.iter().enumerate() {
                    match self.file_content(path, largest(path)) {
                        None if elsewhere => each(i, Content::NotRead),
                        None => {}
                        Some(None) => each(i, Content::NotRead),
                        Some(Some(bytes)) => each(i, Content::Text(&bytes)),
                    }
                }
                return Ok(());
            }
            Side::Commit(commit) => format!("{commit}:"),
            Side::Index => ":".to_owned(),
        };
        // What each one is, and its size; then the texts.
        let names: Vec<(usize, String)> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| (i, format!("{start}{}\n", slash(p))))
            // Asked one per line: no such name can be asked.
            .filter(|(_, n)| n.matches('\n').count() == 1)
            .collect();
        if names.is_empty() {
            return Ok(());
        }
        let asked: String = names.iter().map(|(_, n)| n.as_str()).collect();
        let mut c = self.command();
        c.args([
            "cat-file",
            "--batch-check=%(objecttype) %(objectsize) %(objectname)",
        ]);
        let answer = ask(c, asked.into_bytes(), |out| {
            let mut answer = Vec::new();
            out.read_to_end(&mut answer).map(|_| answer)
        })?
        .map_err(|e| GitError::Failed(e.to_string()))?;
        let mut wanted: Vec<(usize, usize)> = Vec::new();
        let mut objects = String::new();
        for ((i, _), line) in names.iter().zip(String::from_utf8_lossy(&answer).lines()) {
            let mut parts = line.split(' ');
            if parts.next() != Some("blob") {
                continue;
            }
            let size = parts.next().and_then(|s| s.parse::<u64>().ok());
            match (size, parts.next()) {
                (Some(size), Some(name)) if size <= largest(&paths[*i]) => {
                    wanted.push((*i, size as usize));
                    objects.push_str(name);
                    objects.push('\n');
                }
                _ => each(*i, Content::NotRead),
            }
        }
        if wanted.is_empty() {
            return Ok(());
        }
        let mut c = self.command();
        c.args(["cat-file", "--batch=%(objecttype)"]);
        ask(c, objects.into_bytes(), |out| -> std::io::Result<()> {
            let (mut line, mut bytes) = (Vec::new(), Vec::new());
            for (i, size) in wanted {
                // Each: a line, the content, an end of line.
                line.clear();
                out.read_until(b'\n', &mut line)?;
                bytes.resize(size + 1, 0);
                out.read_exact(&mut bytes)?;
                each(i, Content::Text(&bytes[..size]));
            }
            Ok(())
        })?
        .map_err(|e| GitError::Failed(e.to_string()))
    }

    /// The files git does not know, those it ignores left out.
    pub(crate) fn untracked(&self) -> Result<Vec<PathBuf>, GitError> {
        let mut c = self.command();
        c.args(["ls-files", "--others", "--exclude-standard", "-z"]);
        Ok(String::from_utf8_lossy(&run(c)?.stdout)
            .split('\0')
            // A repository inside this one is a folder.
            .filter(|p| !p.is_empty() && !p.ends_with('/'))
            .map(PathBuf::from)
            .collect())
    }

    /// Where the branches another one leaves from are now: what
    /// [`Repo::fork`] answers changes with them.
    pub(crate) fn bases(&self) -> Vec<u8> {
        let mut c = self.command();
        c.args(["for-each-ref", "--format=%(refname) %(objectname)"])
            .args(bases());
        run(c).map(|o| o.stdout).unwrap_or_default()
    }

    /// The commit being merged into the one checked out, if a merge is
    /// under way.
    pub fn merging(&self) -> Option<String> {
        self.word(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD^{commit}"])
    }

    /// Whether the last commit is a merge.
    pub fn last_is_merge(&self) -> bool {
        self.word(&["rev-parse", "--verify", "--quiet", "HEAD^2"])
            .is_some()
    }

    /// The commits up to `head`, the newest first, at most `limit`, as
    /// [`Repo::contributions`] reads them; none before the first commit.
    pub fn contributions_to(
        &self,
        head: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Contribution>, GitError> {
        match head {
            Some(head) => self.contributions_of(&[&format!("-n{limit}"), head]),
            None => Ok(Vec::new()),
        }
    }

    /// The commits `to` has and `from` has not, the newest first, at most
    /// `limit`, as [`Repo::contributions`] reads them.
    pub fn contributions_between(
        &self,
        from: &str,
        to: &str,
        limit: usize,
    ) -> Result<Vec<Contribution>, GitError> {
        self.contributions_of(&[&format!("-n{limit}"), &format!("{from}..{to}")])
    }

    /// How many of the commits `to` has and `from` has not, of the last
    /// `days` days, changed each file, as [`Repo::churn`] counts them.
    pub fn churn_between(&self, from: &str, to: &str, days: u32) -> HashMap<PathBuf, usize> {
        self.churn_of(&[&format!("--since={days}.days"), &format!("{from}..{to}")])
    }

    /// The files the last commit changed.
    pub fn files_of_last_commit(&self) -> HashSet<PathBuf> {
        self.churn_of(&["-1"]).into_keys().collect()
    }

    /// The name and the e-mail the next commit would be signed with, as
    /// the history gives them (after `.mailmap`); `None` when git does not
    /// know them.
    pub fn identity(&self) -> Option<(String, String)> {
        // `Nora Petit <nora@example.com> 1700000000 +0100`
        let line = self.word(&["var", "GIT_AUTHOR_IDENT"])?;
        let person = &line[..=line.rfind('>')?];
        let mapped = self
            .word(&["check-mailmap", person])
            .unwrap_or_else(|| person.to_owned());
        authorship::person(&mapped).or_else(|| authorship::person(person))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test, removed after it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(std::fs::canonicalize(&dir).unwrap())
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn git(&self, args: &[&str]) {
            let out = crate::git(&self.0)
                .args([
                    "-c",
                    "user.name=Nora Petit",
                    "-c",
                    "user.email=nora@example.com",
                ])
                .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
        }

        fn commit(&self, message: &str) {
            self.git(&["commit", "-q", "-m", message]);
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The content of each of `paths`; `None` for one not there or not read.
    fn contents(repo: &Repo, side: &Side, paths: &[PathBuf]) -> Vec<Option<Vec<u8>>> {
        let mut out = vec![None; paths.len()];
        repo.read_contents(side, paths, &|_| 1 << 20, &mut |i, c| {
            if let Content::Text(bytes) = c {
                out[i] = Some(bytes.to_vec());
            }
        })
        .unwrap();
        out
    }

    fn files(set: &ChangeSet) -> Vec<(String, usize, usize)> {
        set.files
            .iter()
            .map(|f| (slash(&f.path), f.added, f.removed))
            .collect()
    }

    #[test]
    fn reads_the_files_of_a_diff() {
        let list = parse_numstat("3\t1\tsrc/a b.rs\0-\t-\tlogo.png\x001\t0\t\0old.rs\0new.rs\0");
        assert_eq!(list.len(), 3);
        assert_eq!((list[0].added, list[0].removed), (3, 1));
        assert_eq!(list[0].path, Path::new("src/a b.rs"));
        assert_eq!((list[1].added, list[1].removed), (0, 0));
        assert_eq!(list[2].from.as_deref(), Some(Path::new("old.rs")));
        assert_eq!(list[2].path, Path::new("new.rs"));
        assert!(parse_numstat("").is_empty());
    }

    #[test]
    fn the_next_commit_is_what_is_staged_or_else_everything() {
        let dir = Folder::new("change-next");
        dir.write("a.rs", "one\n");
        // Nothing committed yet: everything is new.
        dir.git(&["init", "-q", "-b", "main"]);
        let repo = Repo::discover(&dir.0).unwrap();
        let first = repo.next_commit(false).unwrap();
        assert_eq!(files(&first), [("a.rs".into(), 0, 0)]);
        assert!(first.files[0].new);
        assert_eq!(first.before, Side::Nothing);
        assert_eq!(contents(&repo, &first.before, &["a.rs".into()]), [None]);
        dir.git(&["add", "-A"]);
        assert_eq!(
            files(&repo.next_commit(true).unwrap()),
            [("a.rs".into(), 1, 0)]
        );
        dir.commit("first");

        // Staged, then changed again, with a new file aside.
        dir.write("a.rs", "one\ntwo\n");
        dir.git(&["add", "a.rs"]);
        dir.write("a.rs", "one\ntwo\nthree\n");
        dir.write("new é.rs", "x\ny");
        let staged = repo.next_commit(true).unwrap();
        assert_eq!(files(&staged), [("a.rs".into(), 1, 0)]);
        let text = |side: &Side, name: &str| {
            let found = contents(&repo, side, &[name.into()]).remove(0);
            found.map(|b| String::from_utf8(b).unwrap())
        };
        assert_eq!(text(&staged.before, "a.rs").as_deref(), Some("one\n"));
        assert_eq!(text(&staged.after, "a.rs").as_deref(), Some("one\ntwo\n"));
        assert_eq!(text(&staged.after, "new é.rs"), None);
        let all = repo.next_commit(false).unwrap();
        assert_eq!(
            files(&all),
            [("a.rs".into(), 2, 0), ("new é.rs".into(), 0, 0)]
        );
        assert_eq!(
            text(&all.after, "a.rs").as_deref(),
            Some("one\ntwo\nthree\n")
        );
        assert_eq!(text(&all.after, "new é.rs").as_deref(), Some("x\ny"));
        // Reading it staged nothing.
        assert_eq!(files(&repo.next_commit(true).unwrap()), files(&staged));
    }

    #[test]
    fn many_contents_come_in_the_order_asked() {
        let dir = Folder::new("change-contents");
        // More than what a pipe holds, both ways.
        let name = |i: usize| format!("a-rather-long-folder-name/{i:05}-{}.txt", "x".repeat(60));
        for i in 0..1_500 {
            dir.write(&name(i), &format!("{i}\n").repeat(40));
        }
        dir.git(&["init", "-q", "-b", "main"]);
        dir.git(&["add", "-A"]);
        dir.commit("all");
        let repo = Repo::discover(&dir.0).unwrap();
        let mut asked: Vec<PathBuf> = (0..1_500).rev().map(|i| name(i).into()).collect();
        asked.insert(3, "nowhere.txt".into());
        asked.insert(5, "a-rather-long-folder-name".into());
        asked.insert(7, "with\na line.txt".into());
        let head = Side::Commit(repo.head().unwrap());
        let found = contents(&repo, &head, &asked);
        assert_eq!(found.len(), asked.len());
        for (path, content) in asked.iter().zip(&found) {
            let expected = std::fs::read(dir.0.join(path)).ok();
            assert_eq!(content, &expected, "{}", path.display());
        }
        // One too large is there, and not read; one not there is not said.
        let (path, size) = (PathBuf::from(name(1_499)), 40 * 5);
        for side in [&head, &Side::Files, &Side::Index] {
            let asked = [path.clone(), "nowhere.txt".into()];
            let mut said = Vec::new();
            let mut each = |i, c: Content<'_>| said.push((i, c == Content::NotRead));
            repo.read_contents(side, &asked, &|_| size - 1, &mut each)
                .unwrap();
            repo.read_contents(side, &asked, &|_| size, &mut each)
                .unwrap();
            assert_eq!(said, [(0, true), (0, false)]);
        }
    }

    #[test]
    fn a_branch_is_read_since_it_left_the_main_one() {
        let dir = Folder::new("change-fork");
        dir.write("a.rs", "one\n");
        dir.write("old.rs", "a\nb\nc\nd\ne\nf\n");
        dir.git(&["init", "-q", "-b", "main"]);
        dir.git(&["add", "-A"]);
        dir.commit("first");
        let repo = Repo::discover(&dir.0).unwrap();
        // The main branch, followed by none: no fork.
        assert_eq!(repo.fork(), None);
        dir.git(&["switch", "-q", "-c", "cart"]);
        assert_eq!(repo.fork(), None, "no commit of its own yet");
        dir.write("a.rs", "one\ntwo\n");
        dir.git(&["add", "-A"]);
        dir.commit("two");
        dir.git(&["mv", "old.rs", "new.rs"]);
        dir.commit("a better name");
        // The main branch goes on: not a change of this one.
        dir.git(&["switch", "-q", "main"]);
        dir.write("main.rs", "x\n");
        dir.git(&["add", "-A"]);
        dir.commit("aside");
        dir.git(&["switch", "-q", "cart"]);
        // Nor is what is not committed.
        dir.write("a.rs", "changed\n");

        let fork = repo.fork().unwrap();
        assert_eq!((fork.from.as_str(), fork.commits), ("main", 2));
        let set = repo.since_fork(&fork).unwrap();
        assert_eq!(
            files(&set),
            [("a.rs".into(), 1, 0), ("new.rs".into(), 0, 0)]
        );
        assert_eq!(set.files[1].from.as_deref(), Some(Path::new("old.rs")));
        let after = contents(&repo, &set.after, &["a.rs".into()]);
        assert_eq!(after, [Some(b"one\ntwo\n".to_vec())]);
        assert_eq!(
            repo.contributions_between(&fork.commit, "HEAD", 10)
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            repo.churn_between(&fork.commit, "HEAD", 90)[Path::new("a.rs")],
            1
        );
        assert!(repo.files_of_last_commit().contains(Path::new("new.rs")));
    }

    #[test]
    fn a_main_branch_renamed_on_the_remote_is_still_found() {
        let dir = Folder::new("change-renamed");
        dir.write("a.rs", "one\n");
        dir.git(&["init", "-q", "-b", "cart"]);
        dir.git(&["add", "-A"]);
        dir.commit("first");
        dir.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        // It still says `master`, which is gone.
        dir.git(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/master",
        ]);
        dir.write("a.rs", "two\n");
        dir.git(&["add", "-A"]);
        dir.commit("second");
        let repo = Repo::discover(&dir.0).unwrap();
        let fork = repo.fork().unwrap();
        assert_eq!((fork.from.as_str(), fork.commits), ("origin/main", 1));
        // The remote moves: another number, though nothing changed here.
        let stamp = repo.status().unwrap().stamp;
        assert_eq!(repo.status().unwrap().stamp, stamp);
        dir.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        assert_ne!(repo.status().unwrap().stamp, stamp);
    }

    #[test]
    fn a_file_changed_deep_in_a_new_folder_is_noticed() {
        let dir = Folder::new("change-deep");
        dir.write("a.rs", "one\n");
        dir.git(&["init", "-q", "-b", "main"]);
        dir.git(&["add", "-A"]);
        dir.commit("first");
        dir.write("pay/src/key.rs", "one\n");
        let repo = Repo::discover(&dir.0).unwrap();
        let first = repo.status().unwrap();
        assert_eq!(first.files.len(), 1, "git names the folder alone");
        dir.write("pay/src/key.rs", "another\n");
        let second = repo.status().unwrap();
        assert_eq!(first.files, second.files);
        assert_ne!(first.stamp, second.stamp);
        assert_eq!(repo.status().unwrap().stamp, second.stamp);
    }

    #[test]
    fn a_file_in_conflict_is_not_staged() {
        let dir = Folder::new("change-conflict");
        dir.write("a.rs", "one\n");
        dir.git(&["init", "-q", "-b", "main"]);
        dir.git(&["add", "-A"]);
        dir.commit("first");
        dir.git(&["switch", "-q", "-c", "cart"]);
        dir.write("a.rs", "theirs\n");
        dir.write("b.rs", "b\n");
        dir.git(&["add", "-A"]);
        dir.commit("theirs");
        dir.git(&["switch", "-q", "main"]);
        dir.write("a.rs", "ours\n");
        dir.git(&["add", "-A"]);
        dir.commit("ours");
        let repo = Repo::discover(&dir.0).unwrap();
        assert_eq!(repo.merging(), None);
        let merge = crate::git(&dir.0)
            .args(["-c", "user.name=N", "-c", "user.email=n@example.com"])
            .args(["merge", "-q", "cart"])
            .output()
            .unwrap();
        assert!(!merge.status.success());
        let staged = repo.next_commit(true).unwrap();
        assert_eq!(files(&staged), [("b.rs".into(), 1, 0)]);
        assert!(repo.merging().is_some());
        assert!(!repo.last_is_merge());
        dir.write("a.rs", "both\n");
        dir.git(&["add", "-A"]);
        dir.commit("merge");
        assert!(repo.last_is_merge());
        assert_eq!(repo.merging(), None);
    }

    #[test]
    fn the_next_commit_is_signed_as_the_history_says() {
        let dir = Folder::new("change-identity");
        dir.write(
            ".mailmap",
            "Nora Petit <nora@example.com> <old@example.com>\n",
        );
        dir.git(&["init", "-q", "-b", "main"]);
        dir.git(&["config", "user.name", "nora"]);
        dir.git(&["config", "user.email", "old@example.com"]);
        let repo = Repo::discover(&dir.0).unwrap();
        // What the environment of the tests signs with comes first.
        if std::env::var_os("GIT_AUTHOR_EMAIL").is_none() {
            assert_eq!(
                repo.identity(),
                Some(("Nora Petit".into(), "nora@example.com".into()))
            );
        }
    }
}
