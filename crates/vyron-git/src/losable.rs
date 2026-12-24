//! What Git could not give back in a folder, were a program to change or
//! delete it: the files changed, the new ones, the ignored ones, and those
//! Git was told not to look at. Asked before a command of the agent runs.

use crate::{GitError, Repo, git, trusted};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// How long Git may take for one question.
const LIMIT: Duration = Duration::from_secs(5);
/// How long it may take for all of them: a project can hold many others.
const IN_ALL: Duration = Duration::from_secs(12);
/// How deep the submodules are looked into.
const DEEPEST: usize = 3;

/// What Git could not give back, relative to the folder asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Losable {
    /// The files, one by one.
    pub files: BTreeSet<PathBuf>,
    /// The folders Git does not look into: ignored whole, or repositories of
    /// their own. Nobody knows what they hold.
    pub folders: BTreeSet<PathBuf>,
}

impl Repo {
    /// What Git could not give back under `dir`. None when the repository
    /// ignores `dir` itself: it says nothing of what is in it. An error when
    /// Git takes too long, or once `cancel` is set. It waits: not for the
    /// thread of the window.
    pub fn losable(&self, dir: &Path, cancel: &AtomicBool) -> Result<Option<Losable>, GitError> {
        let mut found = Losable::default();
        let asking = Asking {
            until: Instant::now() + IN_ALL,
            cancel,
        };
        let known = asking.look(self, dir, Path::new(""), 0, &mut found)?;
        Ok(known.then_some(found))
    }
}

struct Asking<'a> {
    until: Instant,
    cancel: &'a AtomicBool,
}

impl Asking<'_> {
    /// Adds what is under `dir`, which is at `under` for whoever asks.
    /// Whether the repository says something of it.
    fn look(
        &self,
        repo: &Repo,
        dir: &Path,
        under: &Path,
        depth: usize,
        found: &mut Losable,
    ) -> Result<bool, GitError> {
        let home = repo.relative(dir).unwrap_or_default();
        let mut status = git(dir);
        // Given one by one: the settings of the repository could hide files
        // without a word.
        status.args([
            "status",
            "--porcelain=v1",
            "-z",
            "--ignored=matching",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=none",
            "--",
            ".",
        ]);
        let mut files = Vec::new();
        for entry in entries(&self.ask(status)?) {
            // Two letters, a space, the path from the top of the repository.
            let Some(path) = entry.get(3..) else {
                continue;
            };
            let folder = path.ends_with(b"/");
            let path = path_of(path.strip_suffix(b"/").unwrap_or(path));
            if folder && home.starts_with(&path) {
                return Ok(false);
            }
            let Ok(path) = path.strip_prefix(&home) else {
                continue;
            };
            if folder {
                found.folders.insert(under.join(path));
            } else {
                files.push(path.to_path_buf());
            }
        }
        let mut listed = git(dir);
        listed.args(["ls-files", "-v", "-s", "-z", "--full-name", "--", "."]);
        let mut others = BTreeSet::new();
        for entry in entries(&self.ask(listed)?) {
            // `H 100644 <hash> 0<tab>path`.
            let Some(tab) = entry.iter().position(|b| *b == b'\t') else {
                continue;
            };
            let (told, path) = (&entry[..tab], path_of(&entry[tab + 1..]));
            let Ok(path) = path.strip_prefix(&home) else {
                continue;
            };
            if told.get(2..8) == Some(b"160000") {
                others.insert(path.to_path_buf());
            } else if told[0].is_ascii_lowercase() || told[0] == b'S' {
                // Git was told not to look at it (`--assume-unchanged`,
                // `--skip-worktree`): its status never says it changed.
                files.push(path.to_path_buf());
            }
        }
        files.retain(|f| !others.contains(f));
        found.files.extend(files.iter().map(|f| under.join(f)));
        // The projects inside this one, even those Git calls clean: it does
        // not say what they ignore.
        for path in others {
            let inner = dir.join(&path);
            let Ok(there) = std::fs::canonicalize(&inner) else {
                continue;
            };
            // A folder nobody filled yet is not a repository.
            if !inner.join(".git").exists() {
                if std::fs::read_dir(&inner).is_ok_and(|mut d| d.next().is_some()) {
                    found.folders.insert(under.join(&path));
                }
                continue;
            }
            let place = under.join(&path);
            let known = Repo::discover(&inner)
                .filter(|r| depth < DEEPEST && r.root() == there)
                .map(|r| self.look(&r, &there, &place, depth + 1, found));
            if !matches!(known, Some(Ok(true))) {
                self.go_on()?;
                found.folders.insert(place);
            }
        }
        Ok(true)
    }

    fn go_on(&self) -> Result<(), GitError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(GitError::Failed("stopped".into()));
        }
        Ok(())
    }

    /// What Git prints, read as it comes. It is stopped once it takes too
    /// long.
    fn ask(&self, mut command: Command) -> Result<Vec<u8>, GitError> {
        trusted(&command)?;
        self.go_on()?;
        let until = self.until.min(Instant::now() + LIMIT);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| GitError::Missing(e.to_string()))?;
        let failed = |e: std::io::Error| GitError::Failed(e.to_string());
        let (sender, receiver) = channel();
        if let Some(mut pipe) = child.stdout.take() {
            let reading = std::thread::Builder::new()
                .name("vyron-git-losable".into())
                .spawn(move || {
                    let mut bytes = Vec::new();
                    let read = pipe.read_to_end(&mut bytes).map(|_| bytes);
                    let _ = sender.send(read);
                });
            if let Err(e) = reading {
                stop(&mut child);
                return Err(failed(e));
            }
        }
        let out = loop {
            match receiver.recv_timeout(Duration::from_millis(20)) {
                Ok(read) => break read,
                Err(RecvTimeoutError::Disconnected) => {
                    break Err(std::io::Error::other("nothing was read"));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() > until || self.cancel.load(Ordering::Relaxed) {
                break Err(std::io::ErrorKind::TimedOut.into());
            }
        };
        let out = match out {
            Ok(out) => out,
            Err(e) => {
                stop(&mut child);
                return Err(failed(e));
            }
        };
        // It said everything: it ends now.
        let status = child.wait().map_err(failed)?;
        if status.success() {
            Ok(out)
        } else {
            Err(GitError::Failed("git could not say".into()))
        }
    }
}

/// Stops Git, and on Unix what it started.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let Some(group) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The entries of a list that ends each with a zero.
fn entries(out: &[u8]) -> impl Iterator<Item = &[u8]> {
    out.split(|b| *b == 0).filter(|e| !e.is_empty())
}

/// A path as Git writes it: to the byte on Unix, where a name is not always
/// text.
fn path_of(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    PathBuf::from(String::from_utf8_lossy(bytes).as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    static NO: AtomicBool = AtomicBool::new(false);

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn run(dir: &Path, args: &[&str]) {
        let mut c = git(dir);
        c.args([
            "-c",
            "user.name=Nora Petit",
            "-c",
            "user.email=nora@example.com",
            "-c",
            "protocol.file.allow=always",
        ]);
        let out = c.args(args).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{args:?}: {said}");
    }

    /// A repository with a commit of these files.
    fn repository(name: &str, files: &[(&str, &str)]) -> Option<PathBuf> {
        if !crate::available() {
            return None;
        }
        let dir = std::env::temp_dir().join(format!("vyron-losable-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        run(&dir, &["init", "-q"]);
        for (path, text) in files {
            write(&dir.join(path), text);
        }
        run(&dir, &["add", "."]);
        run(&dir, &["commit", "-q", "-m", "first"]);
        Some(dir.canonicalize().unwrap())
    }

    fn ask(dir: &Path) -> Option<(Vec<String>, Vec<String>)> {
        let repo = Repo::discover(dir).unwrap();
        let found = repo.losable(dir, &NO).unwrap()?;
        let texts = |set: BTreeSet<PathBuf>| {
            let text = |p: &PathBuf| p.to_string_lossy().replace('\\', "/");
            set.iter().map(text).collect()
        };
        Some((texts(found.files), texts(found.folders)))
    }

    #[test]
    fn what_git_has_is_not_named_and_the_rest_is() {
        let rules = "build/\n.env\ndata/*\n*.log\n";
        let files = [
            (".gitignore", rules),
            ("src/a.rs", "a"),
            ("src/same.rs", "same"),
            ("old.rs", "old"),
            ("conf/local.yml", "mine: no"),
            ("conf/kept.yml", "mine: no"),
        ];
        let Some(dir) = repository("all", &files) else {
            return; // No git here.
        };
        write(&dir.join("src/a.rs"), "changed");
        std::fs::remove_file(dir.join("old.rs")).unwrap();
        for new in ["src/new.rs", "été/é.txt", ".env", "data/x.csv", "a.log"] {
            write(&dir.join(new), "mine");
        }
        write(&dir.join("build/real/out.txt"), "built");
        run(
            &dir,
            &["update-index", "--assume-unchanged", "conf/local.yml"],
        );
        run(&dir, &["update-index", "--skip-worktree", "conf/kept.yml"]);
        // Settings that hide the new files hide nothing here.
        run(&dir, &["config", "status.showUntrackedFiles", "no"]);
        run(&dir, &["init", "-q", "inside"]);
        write(&dir.join("inside/b.txt"), "b");
        let (files, folders) = ask(&dir).unwrap();
        let mut expected = [
            ".env",
            "a.log",
            "conf/kept.yml",
            "conf/local.yml",
            "data/x.csv",
            // Gone already: whoever copies sees that nothing is there.
            "old.rs",
            "src/a.rs",
            "src/new.rs",
            "été/é.txt",
        ]
        .to_vec();
        expected.sort_unstable();
        assert_eq!(files, expected);
        assert_eq!(folders, ["build", "inside"]);
        // From a folder of it, the paths are those of this folder.
        let (files, folders) = ask(&dir.join("src")).unwrap();
        assert_eq!(files, ["a.rs", "new.rs"]);
        assert!(folders.is_empty());
        // Nothing is known of what is ignored.
        assert_eq!(ask(&dir.join("build")), None);
        assert_eq!(ask(&dir.join("build/real")), None);
        let stopped = Repo::discover(&dir)
            .unwrap()
            .losable(&dir, &AtomicBool::new(true));
        assert!(stopped.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_projects_inside_are_looked_into() {
        let Some(inner) = repository("inner", &[("lib.c", "c"), (".gitignore", ".env\n")]) else {
            return;
        };
        let dir = repository("outer", &[("a.txt", "a")]).unwrap();
        // With the mark of the disk of Windows, Git takes it for the name of
        // another computer.
        let from = crate::worktree::for_git(&inner);
        let from = from.to_string_lossy().into_owned();
        for name in ["one", "two"] {
            run(&dir, &["submodule", "add", "-q", &from, name]);
        }
        run(
            &dir,
            &["config", "-f", ".gitmodules", "submodule.one.ignore", "all"],
        );
        run(&dir, &["commit", "-q", "-am", "two projects inside"]);
        write(&dir.join("one/lib.c"), "changed");
        write(&dir.join("one/new.c"), "new");
        // Git calls this one clean.
        write(&dir.join("two/.env"), "mine");
        let (files, folders) = ask(&dir).unwrap();
        assert_eq!(files, ["one/lib.c", "one/new.c", "two/.env"]);
        assert!(folders.is_empty(), "{folders:?}");
        for dir in [inner, dir] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_not_text_is_given_to_the_byte() {
        let Some(dir) = repository("bytes", &[("a.txt", "a")]) else {
            return;
        };
        let name = path_of(b"caf\xe9.txt");
        write(&dir.join(&name), "mine");
        let found = Repo::discover(&dir).unwrap().losable(&dir, &NO).unwrap();
        assert_eq!(found.unwrap().files, BTreeSet::from([name]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
