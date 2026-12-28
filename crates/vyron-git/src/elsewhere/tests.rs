use super::*;
use crate::{Change, Repo, trust};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Another computer, that is another folder of this one.
struct Beside {
    folder: PathBuf,
    asked: Mutex<Vec<Asked>>,
}

impl There for Beside {
    fn git(&self, asked: Asked) -> Result<Answer, GitError> {
        self.asked.lock().unwrap().push(asked.clone());
        let folder = self.folder.join(&asked.folder);
        if !folder.is_dir() {
            return Err(GitError::Failed("no such folder".into()));
        }
        let mut c = crate::git(&folder);
        c.args(&asked.words).envs(asked.variables);
        let out = match &asked.input {
            Some(input) => crate::feed(c, input)?,
            None => crate::no_window(&mut c).output().unwrap(),
        };
        Ok(Answer {
            code: out.status.code().unwrap(),
            out: out.stdout,
            said: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    fn lines(&self, folder: &str, files: &[&str]) -> Result<String, GitError> {
        let mut out = String::new();
        for file in files {
            let text = std::fs::read_to_string(Path::new(folder).join(file));
            for line in text.unwrap_or_default().lines() {
                out.push_str(&format!("{file}:{line}\n"));
            }
        }
        Ok(out)
    }
}

/// A repository there, the folder of its files here, and who answers.
struct Bench {
    dir: PathBuf,
    here: PathBuf,
    there: PathBuf,
    beside: Arc<Beside>,
}

impl Bench {
    /// None without a git here.
    fn new() -> Option<Bench> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("vyron-git-elsewhere-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("here")).unwrap();
        std::fs::create_dir_all(dir.join("there")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let (here, there) = (dir.join("here"), dir.join("there"));
        // As the copies of the other computers are.
        trust::distrust(&here);
        let beside = Arc::new(Beside {
            folder: there.clone(),
            asked: Mutex::default(),
        });
        let bench = Bench {
            dir,
            here,
            there,
            beside,
        };
        if !crate::available() {
            return None;
        }
        bench.git(&["init", "-q", "-b", "main"]);
        Some(bench)
    }

    fn git(&self, words: &[&str]) {
        let mut c = crate::git(&self.there);
        c.args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(words);
        crate::run(c).unwrap();
    }

    fn put(&self, file: &str, text: &str) {
        let path = self.there.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// The repository, for a test that may read and change it.
    fn open(&self) -> Repo {
        set(&self.here, self.beside.clone());
        Repo::discover(&self.here).unwrap()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let there: Arc<dyn There> = self.beside.clone();
        remove(&there);
        trust::forget(&self.here);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn what_git_says_there_is_read_here() {
    let _reaches = Reaches::new(Reach::Changes);
    let Some(b) = Bench::new() else { return };
    b.put("src/shop.py", "one\ntwo\n");
    b.git(&["add", "-A"]);
    b.git(&["commit", "-q", "-m", "The shop"]);
    b.put("src/shop.py", "one\ntwo\nthree\n");
    b.put("new.txt", "new\n");
    assert!(Repo::discover(&b.here).is_none(), "nobody answers yet");
    let repo = b.open();
    assert_eq!(repo.root(), b.here);
    let status = repo.status().unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    let changed = status.files.iter().map(|f| (f.path.clone(), f.change()));
    assert_eq!(
        changed.collect::<Vec<_>>(),
        [
            ("new.txt".into(), Some(Change::Untracked)),
            ("src/shop.py".into(), Some(Change::Modified)),
        ]
    );
    // The file is not here at all: its text of the last commit is.
    let shop = b.here.join("src/shop.py");
    assert_eq!(repo.head_text(&shop).unwrap(), "one\ntwo\n");
    let blame = repo.blame(&shop).unwrap();
    assert_eq!(blame.commit_of(&[], 1).unwrap().author, "Nora Petit");
    assert_eq!(repo.history(10, true).unwrap()[0].subject, "The shop");
    // What changes there changes the number of the status.
    b.put("src/shop.py", "one\ntwo\nfour!\n");
    assert_ne!(repo.status().unwrap().stamp, status.stamp);
    let again = repo.status().unwrap();
    assert_eq!(repo.status().unwrap().stamp, again.stamp);
    // No git ran in the folder of here.
    assert!(b.here.read_dir().unwrap().next().is_none());
}

#[test]
fn a_repository_inside_is_found_and_one_above_is_not() {
    let _reaches = Reaches::new(Reach::Changes);
    let Some(b) = Bench::new() else { return };
    b.put("part/a.txt", "a\n");
    b.put("sub/deep/a.txt", "a\n");
    let mut c = crate::git(&b.there.join("sub"));
    c.args(["init", "-q"]);
    crate::run(c).unwrap();
    b.open();
    let of = |dir: &str| Repo::discover(&b.here.join(dir)).map(|r| r.root().to_path_buf());
    assert_eq!(of("part"), Some(b.here.clone()));
    assert_eq!(of("sub/deep"), Some(b.here.join("sub")));
    assert_eq!(of("not/there"), None);
    // The folder open is in the repository, and is not its top.
    let part = b.dir.join("part-here");
    std::fs::create_dir_all(&part).unwrap();
    let beside: Arc<dyn There> = Arc::new(Beside {
        folder: b.there.join("part"),
        asked: Mutex::default(),
    });
    set(&part, beside.clone());
    assert!(Repo::discover(&part).is_none());
    remove(&beside);
}

#[test]
fn what_git_stopped_at_there_is_known() {
    let _reaches = Reaches::new(Reach::Changes);
    let Some(b) = Bench::new() else { return };
    b.put("a.txt", "one\n");
    b.git(&["add", "-A"]);
    b.git(&["commit", "-q", "-m", "one"]);
    let repo = b.open();
    assert_eq!(repo.status().unwrap().operation, None);
    let git = b.there.join(".git");
    std::fs::write(git.join("MERGE_HEAD"), "0\n").unwrap();
    assert_eq!(repo.operation(), Some(crate::sequence::Operation::Merge));
    std::fs::create_dir(git.join("rebase-merge")).unwrap();
    std::fs::write(git.join("rebase-merge/head-name"), "main\n").unwrap();
    std::fs::write(git.join("rebase-merge/msgnum"), "2\n").unwrap();
    std::fs::write(git.join("rebase-merge/end"), "5\n").unwrap();
    let rebase = crate::sequence::Operation::Rebase { done: 2, total: 5 };
    assert_eq!(repo.operation(), Some(rebase));
}

#[test]
fn only_what_is_known_is_asked_there() {
    let _reaches = Reaches::new(Reach::Changes);
    let Some(b) = Bench::new() else { return };
    b.put("a.txt", "one\n");
    let repo = b.open();
    let before = b.beside.asked.lock().unwrap().len();
    let refused: [&[&str]; 15] = [
        &["branch", "-D", "main"],
        &["branch", "-M", "main"],
        &["merge", "main"],
        &["merge", "-m", "x", "--strategy=ours", "main"],
        &["tag", "v1"],
        &["symbolic-ref", "HEAD", "refs/heads/x"],
        &["diff", "--output=/tmp/x"],
        &["log", "--ext-diff"],
        &["-c", "core.pager=x", "log"],
        &["remote", "add", "o", "x"],
        &["config", "user.name", "x"],
        &["push", "--force"],
        &["worktree", "list"],
        &["reset", "--hard"],
        &["gc"],
    ];
    for words in refused {
        assert!(repo.output(words).is_err(), "{words:?}");
    }
    assert!(crate::init(&b.here).is_err());
    assert!(repo.rebase_interactive(None, &[]).is_err());
    assert_eq!(b.beside.asked.lock().unwrap().len(), before);
    // A name is not an option.
    assert!(repo.output(&["ls-files", "--", "--output"]).is_ok());
    // Those that run git by themselves have nothing to run there.
    assert!(crate::command(&b.here).is_none());
}

#[test]
fn what_is_done_every_day_is_done_there() {
    let _reaches = Reaches::new(Reach::Changes);
    let Some(b) = Bench::new() else { return };
    b.put("a.txt", "one\n");
    b.git(&["config", "user.name", "Nora Petit"]);
    b.git(&["config", "user.email", "nora@example.com"]);
    b.git(&["config", "commit.gpgsign", "false"]);
    b.git(&["config", "core.autocrlf", "false"]);
    let repo = b.open();
    let writes = |b: &Bench| b.beside.asked.lock().unwrap().iter().any(|a| a.writes);
    repo.status().unwrap();
    repo.history(5, false).ok();
    assert!(!writes(&b));
    repo.stage(&["a.txt".into()]).unwrap();
    assert!(writes(&b));
    repo.unstage(&["a.txt".into()], true).unwrap();
    repo.stage_all().unwrap();
    repo.commit("It's « one »", false).unwrap();
    assert_eq!(repo.commit_message("HEAD").unwrap().trim(), "It's « one »");
    repo.create_branch("price").unwrap();
    b.put("a.txt", "two\n");
    assert!(repo.stash_push("later", false).unwrap());
    let stash = repo.stashes().unwrap().remove(0);
    assert_eq!(repo.stash_files(&stash), [('M', "a.txt".into())]);
    repo.stash_apply(&stash, true).unwrap();
    repo.discard(&["a.txt".into()]).unwrap();
    let text = std::fs::read_to_string(b.there.join("a.txt")).unwrap();
    assert_eq!(text, "one\n");
    // The two branches change the same line: git stops, and goes on once the
    // file there has no marker any more, whatever the one here says.
    b.put("a.txt", "price\n");
    repo.stage_all().unwrap();
    repo.commit("price", false).unwrap();
    let price = repo.head().unwrap();
    let main = repo.branches().unwrap();
    let main = main.iter().find(|branch| branch.name == "main").unwrap();
    repo.switch(main).unwrap();
    b.put("a.txt", "main\n");
    repo.stage_all().unwrap();
    repo.commit("main", false).unwrap();
    assert!(repo.cherry_pick(&price).is_err());
    let op = repo.operation().unwrap();
    std::fs::write(b.here.join("a.txt"), "solved\n").unwrap();
    let still = repo.operation_continue(op).unwrap_err();
    assert_eq!(still.to_string(), "conflict: a.txt");
    b.put("a.txt", "solved\n");
    repo.operation_continue(op).unwrap();
    assert_eq!(repo.operation(), None);
    assert!(repo.status().unwrap().files.is_empty());
}

#[test]
fn nothing_reaches_it_without_saying_so() {
    let Some(b) = Bench::new() else { return };
    b.put("a.txt", "one\n");
    let repo = changing(|| b.open());
    let before = b.beside.asked.lock().unwrap().len();
    let count = || b.beside.asked.lock().unwrap().len();
    // As the window, or a tool: this folder is one that nobody trusted.
    assert!(Repo::discover(&b.here).is_none() && repo.status().is_err());
    // Another thread says it for itself.
    let there = reading(|| std::thread::scope(|s| s.spawn(|| repo.status()).join().unwrap()));
    assert!(there.is_err());
    // Who reads changes nothing.
    assert!(reading(|| repo.stage_all()).is_err());
    assert_eq!(count(), before);
    assert_eq!(reading(|| repo.status()).unwrap().files.len(), 1);
    changing(|| repo.stage_all()).unwrap();
    assert!(repo.status().is_err());
}
