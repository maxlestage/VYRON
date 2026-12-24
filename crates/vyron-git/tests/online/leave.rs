//! Taking a copy away: never with work that is not published, whatever kind
//! of work it is and whatever moment it stops at.

use super::back::closed;
use super::take::{copy_folder, state, write};
use super::*;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use vyron_git::online::{Apart, Unpublished, Visit};

/// Everything in the folder of a copy, the objects of Git apart: it may keep
/// more of them.
pub type All = BTreeMap<PathBuf, Vec<u8>>;

pub fn all(dir: &Path) -> All {
    let files = files_of(dir).into_iter();
    let one = |file: PathBuf| {
        let path = file.strip_prefix(dir).unwrap().to_path_buf();
        let bytes = std::fs::read_link(&file).map_or_else(
            |_| std::fs::read(&file).unwrap_or_default(),
            |to| to.to_string_lossy().into_owned().into_bytes(),
        );
        (path, bytes)
    };
    let kept = |(path, _): &(PathBuf, _)| !path.starts_with("vyron-git/objects");
    files.map(one).filter(kept).collect()
}

/// A Trash of a test: a folder beside the copies.
pub fn trash_of(root: &Path) -> impl FnMut(&Path) -> Result<(), String> {
    let trash = root.join("trash");
    std::fs::create_dir_all(&trash).unwrap();
    move |dir: &Path| {
        let to = trash.join(dir.file_name().unwrap());
        std::fs::rename(dir, to).map_err(|e| e.to_string())
    }
}

/// Where the copy that was in `dir` is in that Trash.
pub fn in_trash(dir: &Path) -> PathBuf {
    let mut name = dir.file_name().unwrap().to_owned();
    name.push(".leaving");
    dir.parent().unwrap().join("trash").join(name)
}

/// `app-1a2b3c4d.lock`
pub fn beside(dir: &Path, ending: &str) -> PathBuf {
    let mut name = dir.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    name.into()
}

fn no_trash(dir: &Path) -> Result<(), String> {
    panic!("to the Trash: {}", dir.display())
}

fn bench(name: &str) -> Bench {
    Bench::new(
        name,
        &[
            ("a.txt", b"a\n"),
            ("b.txt", b"b\n"),
            ("src/lib.rs", b"// lib\n"),
            (".gitignore", b"*.log\nout/\n.wt/\n"),
        ],
    )
}

/// What makes the work, and what tells it.
type Case = (&'static str, fn(&Bench, &Copy), fn(&Unpublished) -> bool);

fn commit_in(bench: &Bench, folder: &Path) {
    std::fs::write(folder.join("theirs.txt"), "work\n").unwrap();
    let run = |args: &[&str]| told(&bench.host.home.0, folder, args);
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "Work"]);
}

/// Git given something it cannot do to the end: it stops in the middle.
fn stops(bench: &Bench, folder: &Path, args: &[&str], input: &str) {
    use std::io::Write;
    let mut child = super::host::git(&bench.host.home.0, folder)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    assert!(!child.wait().unwrap().success(), "{args:?} did not stop");
}

/// Commits on no branch that all change the same line, for the later ones not
/// to apply on the online version. It is given back.
fn commits_apart(bench: &Bench, folder: &Path, count: usize) -> String {
    let run = |args: &[&str]| told(&bench.host.home.0, folder, args);
    let online = run(&["rev-parse", "HEAD"]);
    run(&["checkout", "-q", "--detach"]);
    for n in 0..count {
        std::fs::write(folder.join("a.txt"), format!("mine {n}\n")).unwrap();
        run(&["commit", "-q", "-a", "-m", "Mine"]);
    }
    online
}

/// A rebase that stopped on its first commit, whose conflict was settled for
/// now with the online version: nothing is changed, and only the files of the
/// rebase name the work.
fn rebase_stopped(bench: &Bench, folder: &Path) {
    let online = commits_apart(bench, folder, 2);
    stops(bench, folder, &["rebase", "--onto", &online, "HEAD~1"], "");
    let run = |args: &[&str]| told(&bench.host.home.0, folder, args);
    run(&["checkout", "-q", "--ours", "a.txt"]);
    run(&["add", "a.txt"]);
    assert_eq!(run(&["rev-parse", "HEAD"]), online);
}

/// What Git is in the middle of, when no file and no name tells of the work.
const UNFINISHED: &[Case] = &[
    (
        "a rebase that stopped",
        |bench, copy| rebase_stopped(bench, &copy.folder()),
        |work| work.unfinished,
    ),
    (
        "patches that do not apply",
        |bench, copy| {
            let folder = copy.folder();
            commits_apart(bench, &folder, 2);
            let patch = by_hand(bench, copy, &["format-patch", "-1", "--stdout"]);
            by_hand(bench, copy, &["checkout", "-q", "main"]);
            stops(bench, &folder, &["am"], &(patch + "\n"));
        },
        |work| work.unfinished,
    ),
    (
        "commits picked one after the other, the first one given up",
        |bench, copy| {
            let folder = copy.folder();
            commits_apart(bench, &folder, 4);
            let last = by_hand(bench, copy, &["rev-parse", "HEAD"]);
            by_hand(bench, copy, &["checkout", "-q", "main"]);
            let range = format!("{last}~3..{last}");
            stops(bench, &folder, &["cherry-pick", &range], "");
            by_hand(bench, copy, &["reset", "-q"]);
            by_hand(bench, copy, &["checkout", "-q", "--", "a.txt"]);
        },
        |work| work.unfinished,
    ),
    (
        "a search for a bad commit, begun from one on no branch",
        |bench, copy| {
            commits_apart(bench, &copy.folder(), 1);
            by_hand(bench, copy, &["bisect", "start"]);
            by_hand(bench, copy, &["checkout", "-q", "main"]);
        },
        |work| work.unfinished,
    ),
];

const CASES: &[Case] = &[
    (
        "a file changed",
        |_, copy| write(copy, "a.txt", b"work\n"),
        |work| work.files == [Path::new("a.txt")],
    ),
    (
        "a new file",
        |_, copy| write(copy, "src/new.rs", b"work\n"),
        |work| work.files == [Path::new("src/new.rs")],
    ),
    (
        "a file deleted",
        |_, copy| std::fs::remove_file(copy.folder().join("a.txt")).unwrap(),
        |work| work.files == [Path::new("a.txt")],
    ),
    (
        "a file staged",
        |bench, copy| {
            write(copy, "a.txt", b"work\n");
            by_hand(bench, copy, &["add", "a.txt"]);
        },
        |work| work.files == [Path::new("a.txt")],
    ),
    (
        "changes staged, and the file as it was",
        |bench, copy| {
            write(copy, "a.txt", b"work\n");
            by_hand(bench, copy, &["add", "a.txt"]);
            write(copy, "a.txt", b"a\n");
        },
        |work| work.files == [Path::new("a.txt")],
    ),
    (
        "the stash",
        |bench, copy| {
            write(copy, "a.txt", b"work\n");
            by_hand(bench, copy, &["stash", "-q"]);
        },
        |work| work.files.is_empty() && work.commits > 0,
    ),
    (
        "an older stash",
        |bench, copy| {
            for text in ["one\n", "two\n"] {
                write(copy, "a.txt", text.as_bytes());
                by_hand(bench, copy, &["stash", "-q"]);
            }
        },
        |work| work.files.is_empty() && work.commits > 0,
    ),
    (
        "what a rebase put aside",
        |bench, copy| {
            write(copy, "a.txt", b"work\n");
            let id = by_hand(bench, copy, &["stash", "create"]);
            write(copy, "a.txt", b"a\n");
            let folder = copy.dir().join("vyron-git/rebase-merge");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("autostash"), id + "\n").unwrap();
        },
        |work| work.files.is_empty() && work.commits > 0,
    ),
    (
        "a commit on another branch",
        |bench, copy| {
            by_hand(bench, copy, &["switch", "-q", "-c", "side"]);
            commit_in(bench, &copy.folder());
            by_hand(bench, copy, &["switch", "-q", "main"]);
        },
        |work| work.files.is_empty() && work.commits == 1,
    ),
    (
        "a commit on no branch",
        |bench, copy| {
            by_hand(bench, copy, &["switch", "-q", "--detach"]);
            commit_in(bench, &copy.folder());
        },
        |work| work.files.is_empty() && work.commits == 1,
    ),
    (
        "a commit under a tag alone",
        |bench, copy| {
            by_hand(bench, copy, &["switch", "-q", "--detach"]);
            commit_in(bench, &copy.folder());
            by_hand(bench, copy, &["tag", "kept"]);
            by_hand(bench, copy, &["switch", "-q", "main"]);
        },
        |work| work.files.is_empty() && work.commits == 1,
    ),
    (
        "a commit under a name of another kind",
        |bench, copy| {
            by_hand(bench, copy, &["switch", "-q", "--detach"]);
            commit_in(bench, &copy.folder());
            by_hand(bench, copy, &["update-ref", "refs/mine/one", "HEAD"]);
            by_hand(bench, copy, &["switch", "-q", "main"]);
        },
        |work| work.files.is_empty() && work.commits == 1,
    ),
    (
        "a commit of a worktree that is gone",
        |bench, copy| {
            let folder = bench.place.0.join("gone");
            let place = folder.to_str().unwrap();
            by_hand(
                bench,
                copy,
                &["worktree", "add", "-q", "--detach", place, "HEAD"],
            );
            commit_in(bench, &folder);
            std::fs::remove_dir_all(&folder).unwrap();
        },
        |work| work.elsewhere.is_empty() && work.commits == 1,
    ),
    (
        "a rebase that stopped in a worktree that is gone",
        |bench, copy| {
            let folder = bench.place.0.join("gone-too");
            let place = folder.to_str().unwrap();
            by_hand(bench, copy, &["worktree", "add", "-q", "--detach", place]);
            rebase_stopped(bench, &folder);
            std::fs::remove_dir_all(&folder).unwrap();
        },
        |work| work.commits == 0 && work.elsewhere.len() == 1,
    ),
    (
        "a file changed in a worktree beside the opened folder",
        |bench, copy| {
            by_hand(bench, copy, &["worktree", "add", "-q", "../hot"]);
            std::fs::write(copy.dir().join("hot/a.txt"), "work\n").unwrap();
        },
        |work| work.elsewhere.len() == 1 && work.elsewhere[0].ends_with("hot"),
    ),
    (
        "a file changed in a worktree inside, that Git ignores",
        |bench, copy| {
            by_hand(bench, copy, &["worktree", "add", "-q", "-b", "hot", ".wt"]);
            std::fs::write(copy.folder().join(".wt/a.txt"), "work\n").unwrap();
        },
        |work| work.elsewhere.len() == 1 && work.elsewhere[0].ends_with("app/.wt"),
    ),
    (
        "a file changed in a worktree anywhere else",
        |bench, copy| {
            let folder = bench.place.0.join("else");
            let place = folder.to_str().unwrap();
            by_hand(bench, copy, &["worktree", "add", "-q", place]);
            std::fs::write(folder.join("a.txt"), "work\n").unwrap();
        },
        |work| work.elsewhere.len() == 1 && work.elsewhere[0].ends_with("else"),
    ),
    (
        "a worktree on a disk that is not there",
        |bench, copy| {
            let folder = bench.place.0.join("key");
            let place = folder.to_str().unwrap();
            by_hand(bench, copy, &["worktree", "add", "-q", place]);
            by_hand(bench, copy, &["worktree", "lock", place]);
            std::fs::remove_dir_all(folder).unwrap();
        },
        |work| work.elsewhere.len() == 1,
    ),
    (
        "a file changed that Git takes as unchanged",
        |bench, copy| {
            by_hand(
                bench,
                copy,
                &["update-index", "--assume-unchanged", "a.txt"],
            );
            write(copy, "a.txt", b"work\n");
        },
        |work| work.files.is_empty() && work.hidden == [Path::new("a.txt")],
    ),
    (
        "a file changed that Git skips",
        |bench, copy| {
            by_hand(
                bench,
                copy,
                &["update-index", "--skip-worktree", "src/lib.rs"],
            );
            write(copy, "src/lib.rs", b"work\n");
        },
        |work| work.files.is_empty() && work.hidden == [Path::new("src/lib.rs")],
    ),
    (
        "a file deleted that Git takes as unchanged",
        |bench, copy| {
            by_hand(
                bench,
                copy,
                &["update-index", "--assume-unchanged", "a.txt"],
            );
            std::fs::remove_file(copy.folder().join("a.txt")).unwrap();
        },
        |work| work.files.is_empty() && work.hidden == [Path::new("a.txt")],
    ),
    (
        "a version of another project, staged",
        |bench, copy| {
            let entry = format!("160000,{},vendor/lib", "2".repeat(40));
            by_hand(
                bench,
                copy,
                &["update-index", "--add", "--cacheinfo", &entry],
            );
        },
        |work| work.files == [Path::new("vendor/lib")],
    ),
    (
        "a repository begun in a folder of the project",
        |bench, copy| {
            let src = copy.folder().join("src");
            told(&bench.host.home.0, &src, &["init", "-q"]);
            commit_in(bench, &src);
            std::fs::remove_file(src.join("theirs.txt")).unwrap();
        },
        |work| work.files.is_empty() && work.inside == [Path::new("src/.git")],
    ),
    (
        "a repository begun in place of that of the copy",
        |bench, copy| {
            let folder = copy.folder();
            std::fs::remove_file(folder.join(".git")).unwrap();
            told(&bench.host.home.0, &folder, &["init", "-q"]);
            commit_in(bench, &folder);
            std::fs::remove_file(folder.join("theirs.txt")).unwrap();
        },
        |work| work.files.is_empty() && work.inside == [Path::new(".git")],
    ),
];

#[test]
fn nothing_that_is_only_here_is_removed() {
    all_stay("table", CASES, &Fault::Unpublished);
}

#[test]
fn what_git_has_not_finished_is_not_removed() {
    all_stay("unfinished", UNFINISHED, &Fault::Unfinished);
}

/// Each of these keeps its copy, whole, and is told with this fault.
fn all_stay(name: &str, cases: &[Case], fault: &Fault) {
    let bench = bench(name);
    let first = closed(bench.open("main"));
    for (n, (what, make, tells)) in cases.iter().enumerate() {
        let dir = bench.place.0.join(format!("case-{n}"));
        copy_folder(&first, &dir);
        let copy = Copy::resume(&dir).unwrap();
        trust::distrust(&copy.folder());
        make(&bench, &copy);
        let work = copy.all_unpublished().unwrap();
        assert!(!work.is_empty() && tells(&work), "{what}: {work:#?}");
        // Nor when the person agreed to let go of what is told apart.
        let agreed = Agreed {
            ignored: work.ignored.clone(),
            apart: work.apart.clone(),
        };
        // The one with a repository of its own answers for it.
        let refs = |copy: &Copy| {
            let own = copy.folder().join(".git").is_dir();
            (!own).then(|| by_hand(&bench, copy, &["show-ref", "--head"]))
        };
        let (before, names) = (all(&dir), refs(&copy));
        drop(copy);
        for agreed in [None, Some(&agreed)] {
            let copy = Copy::resume(&dir).unwrap();
            let answer = copy.remove(agreed, false, &mut no_trash);
            assert_eq!(answer.as_ref(), Err(fault), "{what}");
            assert!(all(&dir) == before, "{what}");
            for ending in ["leaving", "partial", "left"] {
                assert!(!beside(&dir, ending).exists(), "{what}: {ending}");
            }
        }
        let copy = Copy::resume(&dir).unwrap();
        assert_eq!(refs(&copy), names, "{what}");
        assert_eq!(copy.all_unpublished().unwrap(), work, "{what}");
        if let [other] = &work.elsewhere[..]
            && other.exists()
        {
            let changes = told(&bench.host.home.0, other, &["status", "--short"]);
            assert_eq!(changes, " M a.txt", "{what}");
        }
    }
}

#[test]
fn a_publication_nobody_knows_the_end_of_keeps_the_copy() {
    let bench = bench("pending");
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"work\n");
    let review = copy
        .review(&["a.txt".into()], &[], "A", new("cut"))
        .unwrap();
    let sent = copy.publish(review.confirm(), &Access::Own, &mut |_| false);
    assert_eq!(sent, Sent::Unsure(Some(Fault::Cancelled)));
    // The files as they are online: only the doubt is left.
    by_hand(&bench, &copy, &["checkout", "-q", "--", "."]);
    let work = copy.unpublished().unwrap();
    assert!(work.pending && work.files.is_empty(), "{work:#?}");
    let dir = closed(copy);
    let before = all(&dir);
    assert_eq!(
        removed(Copy::resume(&dir).unwrap()),
        Err(Fault::Unpublished)
    );
    assert!(all(&dir) == before);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_keeps_the_copy() {
    use std::os::unix::fs::PermissionsExt;
    let bench = bench("unread");
    let copy = bench.open("main");
    write(&copy, "locked/work.txt", b"work\n");
    let locked = copy.folder().join("locked");
    let mode = |mode| {
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(0o000);
    if std::fs::read_dir(&locked).is_ok() {
        mode(0o700);
        eprintln!("this user reads everything: not tested");
        return;
    }
    // Git says nothing of it.
    assert!(copy.unpublished().unwrap().files.is_empty());
    let dir = closed(copy);
    let answer = removed(Copy::resume(&dir).unwrap());
    assert_eq!(answer, Err(Fault::Unread("app/locked".into())));
    mode(0o700);
    assert_eq!(std::fs::read(locked.join("work.txt")).unwrap(), b"work\n");
    let copy = Copy::resume(&dir).unwrap();
    assert_eq!(removed(copy), Err(Fault::Unpublished));
}

#[test]
fn a_mark_alone_or_the_ends_of_lines_are_no_work() {
    let bench = Bench::new(
        "marks",
        &[
            (".gitattributes", b"*.bat text eol=crlf\n"),
            ("a.txt", b"a\n"),
            ("run.bat", b"echo\n"),
            ("two\u{e9}.txt", b"2\n"),
        ],
    );
    let copy = bench.open("main");
    for (mark, path) in [
        ("--assume-unchanged", "a.txt"),
        ("--skip-worktree", "run.bat"),
        ("--assume-unchanged", "two\u{e9}.txt"),
    ] {
        by_hand(&bench, &copy, &["update-index", mark, path]);
    }
    assert_eq!(read_bytes(&copy, "run.bat"), b"echo\r\n");
    assert_eq!(copy.unpublished().unwrap(), Unpublished::default());
    // Its bytes are those Git keeps, not those it writes.
    write(&copy, "run.bat", b"echo\n");
    assert_eq!(copy.unpublished().unwrap(), Unpublished::default());
    write(&copy, "run.bat", b"echo 2\r\n");
    write(&copy, "two\u{e9}.txt", b"3\n");
    let hidden = copy.unpublished().unwrap().hidden;
    assert_eq!(hidden, [Path::new("run.bat"), Path::new("two\u{e9}.txt")]);
    // One that is skipped can be away.
    std::fs::remove_file(copy.folder().join("run.bat")).unwrap();
    write(&copy, "two\u{e9}.txt", b"2\n");
    assert!(copy.unpublished().unwrap().is_empty());
    removed(copy).unwrap();
}

fn read_bytes(copy: &Copy, path: &str) -> Vec<u8> {
    std::fs::read(copy.folder().join(path)).unwrap()
}

#[cfg(unix)]
#[test]
fn a_link_or_a_right_changed_under_a_mark_is_told() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let host = Host::new("mark-links", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    symlink("a.txt", host.work().join("link")).unwrap();
    host.commit("A link");
    host.send("main");
    let bench = Bench {
        host,
        place: Folder::new("place"),
    };
    let copy = bench.open("main");
    let args = ["update-index", "--assume-unchanged", "link", "a.txt"];
    by_hand(&bench, &copy, &args);
    assert!(copy.unpublished().unwrap().is_empty());
    let link = copy.folder().join("link");
    std::fs::remove_file(&link).unwrap();
    symlink("b.txt", &link).unwrap();
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(copy.folder().join("a.txt"), mode).unwrap();
    let hidden = copy.unpublished().unwrap().hidden;
    assert_eq!(hidden, [Path::new("a.txt"), Path::new("link")]);
}

#[test]
fn what_another_host_has_is_not_work() {
    let bench = bench("fork");
    let copy = bench.open("main");
    let fork = Host::new("the-fork", &[("fork.txt", b"theirs\n")]);
    let url = fork.bare();
    let url = url.to_str().unwrap();
    by_hand(&bench, &copy, &["remote", "add", "fork", url]);
    by_hand(&bench, &copy, &["fetch", "-q", "--no-tags", "fork"]);
    assert!(copy.unpublished().unwrap().is_empty());
    // A branch here on it is: nobody knows whether it was changed.
    by_hand(&bench, &copy, &["branch", "-q", "mine", "fork/main"]);
    assert_eq!(copy.unpublished().unwrap().commits, 2);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
}

#[test]
fn the_tags_of_the_host_are_told_by_their_names() {
    let bench = bench("host-tags");
    let host = &bench.host;
    // On a commit before the one of the copy, and on another branch.
    let first = host.says(&["rev-parse", "main~1"]);
    host.says(&["tag", "v1.0", &first]);
    let tree = host.says(&["rev-parse", "main^{tree}"]);
    let release = ["commit-tree", "-p", &first, "-m", "Release", &tree];
    let release = host.says(&release);
    host.says(&["tag", "v1.1", &release]);
    host.says(&["tag", "v2.0", "main"]);
    let copy = bench.open("main");
    assert_eq!(copy.all_unpublished().unwrap(), Unpublished::default());
    by_hand(&bench, &copy, &["fetch", "-q", "--tags", "origin"]);
    let work = copy.all_unpublished().unwrap();
    // The one on the version of the copy brings nothing.
    assert_eq!(work.tagged, ["v1.0", "v1.1"], "{work:#?}");
    assert!(work.commits > 0 && work.files.is_empty());
    assert_eq!(work.made_here(), 0, "{work:#?}");
    assert_eq!(work.apart.len(), 3);
    // With a commit made here too, there is something to publish.
    commit_in(&bench, &copy.folder());
    let work = copy.unpublished().unwrap();
    assert!(work.commits > 0 && work.tagged.is_empty(), "{work:#?}");
    assert_eq!(work.made_here(), 1, "{work:#?}");
    by_hand(&bench, &copy, &["reset", "-q", "--hard", "HEAD~1"]);
    let dir = closed(copy);
    let answer = removed(Copy::resume(&dir).unwrap());
    assert_eq!(answer, Err(Fault::Unpublished));
    // As the window says to do.
    let copy = Copy::resume(&dir).unwrap();
    by_hand(&bench, &copy, &["tag", "-d", "v1.0", "v1.1", "v2.0"]);
    assert_eq!(copy.all_unpublished().unwrap(), Unpublished::default());
    removed(copy).unwrap();
}

#[test]
fn what_git_ignores_is_told_then_goes_to_the_trash() {
    let bench = bench("ignored");
    let copy = bench.open("main");
    write(&copy, "debug.log", b"log\n");
    write(&copy, "out/one/two.bin", b"2\n");
    let agreed = Agreed {
        ignored: vec!["debug.log".into(), "out".into()],
        apart: vec![],
    };
    // Whatever the person chose to be told by Git.
    for setting in ["normal", "no", "all"] {
        let args = ["config", "status.showUntrackedFiles", setting];
        by_hand(&bench, &copy, &args);
        assert_eq!(copy.unpublished().unwrap().ignored, agreed.ignored);
    }
    let dir = closed(copy);
    let before = all(&dir);
    let remove = |agreed| {
        let mut trash = trash_of(&bench.place.0);
        Copy::resume(&dir)
            .unwrap()
            .remove(agreed, false, &mut trash)
    };
    let part = Agreed {
        ignored: vec!["debug.log".into()],
        apart: vec![],
    };
    for less in [None, Some(&part)] {
        assert_eq!(remove(less), Ok(Removed::Ask(agreed.clone())));
        assert!(all(&dir) == before);
        assert!(!beside(&dir, "left").exists());
    }
    let name = dir.file_name().unwrap().to_str().unwrap().to_owned();
    assert_eq!(remove(Some(&agreed)), Ok(Removed::InTrash(name)));
    assert!(!dir.exists() && !beside(&dir, "lock").exists());
    assert!(all(&in_trash(&dir)) == before);

    // Taken out of the Trash, it is a project again.
    std::fs::rename(in_trash(&dir), beside(&dir, "leaving")).unwrap();
    Copy::sweep(&bench.place.0);
    assert!(!beside(&dir, "left").exists());
    let copy = Copy::resume(&dir).unwrap();
    assert_eq!(copy.unpublished().unwrap().ignored, agreed.ignored);
    assert!(all(&dir) == before);
}

#[test]
fn a_file_that_appears_after_the_yes_is_asked_about() {
    let bench = bench("appears");
    let copy = bench.open("main");
    write(&copy, "out/one.bin", b"1\n");
    write(&copy, "a.log", b"a\n");
    let dir = closed(copy);
    let mut trash = trash_of(&bench.place.0);
    let copy = Copy::resume(&dir).unwrap();
    let Removed::Ask(agreed) = copy.remove(None, false, &mut trash).unwrap() else {
        panic!("not asked");
    };
    let copy = Copy::resume(&dir).unwrap();
    write(&copy, "b.log", b"b\n");
    // What is in a folder seen whole is not asked about again.
    write(&copy, "out/two.bin", b"2\n");
    let Removed::Ask(more) = copy.remove(Some(&agreed), false, &mut trash).unwrap() else {
        panic!("not asked");
    };
    let paths = ["a.log", "b.log", "out"].map(PathBuf::from);
    assert_eq!(more.ignored, paths);
    assert!(dir.join("app/b.log").is_file());
    let copy = Copy::resume(&dir).unwrap();
    let answer = copy.remove(Some(&more), false, &mut trash).unwrap();
    assert!(matches!(answer, Removed::InTrash(_)), "{answer:?}");
    assert!(in_trash(&dir).join("app/out/two.bin").is_file());
}

#[test]
fn what_is_only_here_is_told() {
    let bench = bench("apart");
    let copy = bench.open("main");
    by_hand(&bench, &copy, &["tag", "v1.2"]);
    by_hand(&bench, &copy, &["tag", "-a", "-m", "Told", "v2/last"]);
    by_hand(&bench, &copy, &["notes", "add", "-m", "A note"]);
    write(&copy, "sub/staged.txt", b"only in the index\n");
    by_hand(&bench, &copy, &["add", "sub/staged.txt"]);
    std::fs::remove_dir_all(copy.folder().join("sub")).unwrap();
    std::fs::write(copy.dir().join("todo.txt"), "mine\n").unwrap();
    assert!(copy.unpublished().unwrap().is_empty());
    let wanted = [
        Apart::Notes("refs/notes/commits".into()),
        Apart::Tag("v1.2".into()),
        Apart::Tag("v2/last".into()),
        Apart::Staged("sub/staged.txt".into()),
        Apart::Beside("todo.txt".into()),
    ];
    let dir = closed(copy);
    let before = all(&dir);
    let mut trash = trash_of(&bench.place.0);
    let copy = Copy::resume(&dir).unwrap();
    let Removed::Ask(agreed) = copy.remove(None, false, &mut trash).unwrap() else {
        panic!("not asked");
    };
    assert_eq!((&agreed.apart[..], agreed.ignored.len()), (&wanted[..], 0));
    // Each one of them is asked about.
    for n in 0..wanted.len() {
        let mut less = agreed.clone();
        less.apart.remove(n);
        let copy = Copy::resume(&dir).unwrap();
        let answer = copy.remove(Some(&less), false, &mut trash);
        assert_eq!(answer, Ok(Removed::Ask(agreed.clone())));
    }
    let copy = Copy::resume(&dir).unwrap();
    let answer = copy.remove(Some(&agreed), false, &mut trash).unwrap();
    assert!(matches!(answer, Removed::InTrash(_)), "{answer:?}");
    assert!(all(&in_trash(&dir)) == before);
}

#[test]
fn a_trash_that_refuses_changes_nothing() {
    let bench = bench("refuses");
    let copy = bench.open("main");
    write(&copy, "debug.log", b"log\n");
    let dir = closed(copy);
    let before = all(&dir);
    let agreed = Agreed {
        ignored: vec!["debug.log".into()],
        apart: vec![],
    };
    type Trash = fn(&Path) -> Result<(), String>;
    let trashes: [(Trash, Fault); 3] = [
        (
            |_| Err("too large".into()),
            Fault::Untrashed("too large".into()),
        ),
        // It says it did.
        (|_| Ok(()), Fault::Untrashed("it is still there".into())),
        // Stopped while it deletes what it copied: not whole any more.
        (
            |dir| {
                std::fs::remove_file(dir.join("app/debug.log")).unwrap();
                Err("in use".into())
            },
            Fault::HalfTrashed("in use".into(), dir.clone()),
        ),
    ];
    for (mut trash, fault) in trashes {
        let whole = matches!(fault, Fault::Untrashed(_));
        let copy = Copy::resume(&dir).unwrap();
        let answer = copy.remove(Some(&agreed), false, &mut trash);
        assert_eq!(answer, Err(fault));
        assert!(!whole || all(&dir) == before);
        assert!(!beside(&dir, "left").exists() && !beside(&dir, "leaving").exists());
    }
    // One that took it, and complains.
    write(&Copy::resume(&dir).unwrap(), "debug.log", b"log\n");
    let mut trash = trash_of(&bench.place.0);
    let mut complains = |dir: &Path| {
        trash(dir).unwrap();
        Err("no information written".to_owned())
    };
    let copy = Copy::resume(&dir).unwrap();
    let answer = copy.remove(Some(&agreed), false, &mut complains).unwrap();
    assert!(matches!(answer, Removed::InTrash(_)), "{answer:?}");
}

/// A Trash of another disk: it copies all, then deletes what it can.
fn far_trash(root: &Path, deletes: fn(&Path)) -> impl FnMut(&Path) -> Result<(), String> {
    let trash = root.join("trash");
    std::fs::create_dir_all(&trash).unwrap();
    move |dir: &Path| {
        copy_folder(dir, &trash.join(dir.file_name().unwrap()));
        deletes(dir);
        Err("Permission denied".into())
    }
}

#[test]
fn what_a_trash_leaves_halfway_is_not_taken_for_the_project() {
    let bench = bench("half-trashed");
    let place = &bench.place.0;
    let copy = bench.open("main");
    write(&copy, "out/db", b"mine\n");
    write(&copy, "out/mod/kept.txt", b"kept\n");
    let dir = closed(copy);
    let before = all(&dir);
    let agreed = Agreed {
        ignored: vec!["out".into()],
        apart: vec![],
    };
    // It cannot delete one folder; another program writes there meanwhile, as
    // many files as are gone.
    let mut trash = far_trash(place, |dir| {
        std::fs::remove_dir_all(dir.join("vyron-git")).unwrap();
        std::fs::remove_file(dir.join("online.toml")).unwrap();
        std::fs::remove_file(dir.join("app/out/db")).unwrap();
        for n in 0..500 {
            std::fs::write(dir.join(format!("app/out/new-{n}")), "").unwrap();
        }
    });
    let copy = Copy::resume(&dir).unwrap();
    let answer = copy.remove(Some(&agreed), false, &mut trash);
    let fault = Fault::HalfTrashed("Permission denied".into(), dir.clone());
    assert_eq!(answer, Err(fault));
    // The whole one is in the Trash; the rest is here, and is told.
    assert!(all(&in_trash(&dir)) == before);
    assert!(dir.join("app/out/mod/kept.txt").is_file());
    let told = || {
        let found = Copy::found(place);
        found.into_iter().find(|one| one.dir == dir).unwrap().state
    };
    for _ in 0..2 {
        assert_eq!(told(), Err(Fault::Gone));
        // The next start changes nothing to it.
        Copy::sweep(place);
    }
    assert!(Copy::list(place).is_empty());
    // The project is opened again beside it.
    let copy = bench.open("main");
    assert_ne!(copy.dir(), dir);
    drop(copy);
    // Stopped there before it could be said: the same.
    let leaving = beside(&dir, "leaving");
    std::fs::rename(&dir, &leaving).unwrap();
    Copy::sweep(place);
    assert!(!leaving.exists());
    assert_eq!(told(), Err(Fault::Gone));
    // Taken out of the Trash, it is a project again.
    std::fs::rename(in_trash(&dir), &leaving).unwrap();
    Copy::sweep(place);
    let list = Copy::list(place);
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|one| all(&one.dir) == before));
}

/// VYRON stopped while the Trash of another disk deletes here what it copied.
#[test]
fn what_a_trash_cut_halfway_left_is_not_taken_for_the_project() {
    let bench = bench("cut-trash");
    let place = &bench.place.0;
    let copy = bench.open("main");
    write(&copy, "debug.log", b"log\n");
    let dir = closed(copy);
    let before = all(&dir);
    let agreed = Agreed {
        ignored: vec!["debug.log".into()],
        apart: vec![],
    };
    let cut = |deletes: fn(&Path)| {
        let copy = Copy::resume(&dir).unwrap();
        let mut trash = far_trash(place, deletes);
        let mut stopped = |dir: &Path| -> Result<(), String> {
            trash(dir).unwrap_err();
            panic!("stopped by the test")
        };
        let answer = catch_unwind(AssertUnwindSafe(|| {
            copy.remove(Some(&agreed), false, &mut stopped)
        }));
        assert!(answer.is_err() && !dir.exists());
        Copy::sweep(place);
    };
    let told = || {
        let found = Copy::found(place);
        found.into_iter().find(|one| one.dir == dir).unwrap().state
    };
    // It was still copying: nothing is missing here.
    cut(|_| {});
    assert!(all(&dir) == before);
    assert!(!beside(&dir, "left").exists());
    std::fs::remove_dir_all(in_trash(&dir)).unwrap();

    // It had begun to delete: two files of the project look deleted by hand.
    cut(|dir| {
        std::fs::remove_file(dir.join("app/a.txt")).unwrap();
        std::fs::remove_file(dir.join("app/src/lib.rs")).unwrap();
    });
    let fault = Fault::HalfTrashed(String::new(), dir.clone());
    for _ in 0..2 {
        assert_eq!(told(), Err(fault.clone()));
        assert_eq!(Copy::resume(&dir).err(), Some(fault.clone()));
        assert!(Copy::list(place).is_empty());
        Copy::sweep(place);
    }
    // The same project is opened again beside it.
    let again = closed(bench.open("main"));
    assert_ne!(again, dir);
    std::fs::remove_dir_all(again).unwrap();
    // Taken out of the Trash, it is a project again; the rest is still told.
    std::fs::rename(in_trash(&dir), beside(&dir, "leaving")).unwrap();
    Copy::sweep(place);
    let list = Copy::list(place);
    assert_eq!(list.len(), 1);
    assert!(all(&list[0].dir) == before);
    assert_eq!(told(), Err(fault));
    // What was missing put back, so is the rest.
    let whole = list[0].dir.join("app");
    for file in ["a.txt", "src/lib.rs"] {
        std::fs::copy(whole.join(file), dir.join("app").join(file)).unwrap();
    }
    Copy::sweep(place);
    assert!(told().is_ok() && !beside(&dir, "left").exists());
    drop(Copy::resume(&dir).unwrap());
}

/// The person can be using their own Git in a copy that is only looked at.
#[test]
fn looking_at_a_copy_changes_nothing_in_it() {
    let bench = bench("peek");
    let copy = bench.open("main");
    write(&copy, "new.txt", b"mine\n");
    let dir = closed(copy);
    let git = dir.join("vyron-git");
    std::fs::write(git.join("shallow.lock"), "theirs\n").unwrap();
    std::fs::create_dir_all(git.join("objects/pack")).unwrap();
    std::fs::write(git.join("objects/pack/tmp_pack_theirs"), "half\n").unwrap();
    std::fs::remove_file(dir.join("app/.git")).unwrap();
    // A program of theirs that VYRON does not run, set since.
    let ran = dir.join("ran");
    let run = |args: &[&str]| told(&bench.host.home.0, &git, args);
    let clean = format!("touch '{}' && cat", ran.display());
    run(&["--git-dir=.", "config", "filter.a=b.clean", &clean]);
    std::fs::write(dir.join("app/.gitattributes"), "*.txt filter=a=b\n").unwrap();
    // The same size: Git reads it to know whether it changed.
    std::fs::write(dir.join("app/a.txt"), "z\n").unwrap();
    let before = all(&dir);
    let copy = Copy::peek(&dir).unwrap();
    let work = copy.all_unpublished().unwrap();
    assert!(work.files.contains(&"new.txt".into()), "{work:?}");
    assert!(work.files.contains(&"a.txt".into()), "{work:?}");
    assert_eq!(copy.has_history(), Ok(false));
    assert_eq!(Copy::peek(&dir).err(), Some(Fault::InUse));
    drop(copy);
    assert!(all(&dir) == before);
    assert!(git.join("objects/pack/tmp_pack_theirs").is_file());
    // Opening it to work in it takes away what a killed Git left.
    drop(Copy::resume(&dir).unwrap());
    assert!(!git.join("shallow.lock").exists());
}

#[test]
fn a_copy_that_lost_its_repository_does_not_keep_its_place() {
    let bench = bench("no-repository");
    let place = &bench.place.0;
    let dir = closed(bench.open("main"));
    std::fs::remove_dir_all(dir.join("vyron-git")).unwrap();
    // It cannot be resumed: it is not said to be the project.
    assert_eq!(Copy::resume(&dir).err(), Some(Fault::Gone));
    assert_eq!(Copy::found(place)[0].state, Err(Fault::Gone));
    assert_ne!(bench.open("main").dir(), dir);
    assert!(dir.join("app/a.txt").is_file());
}

#[cfg(unix)]
#[test]
fn a_folder_nobody_can_write_in_does_not_stop_a_trash_halfway() {
    use std::os::unix::fs::PermissionsExt;
    let bench = bench("read-only");
    let copy = bench.open("main");
    write(&copy, "out/mod/deep/kept.txt", b"kept\n");
    let folders = ["app/out/mod/deep", "app/out/mod"];
    let dir = closed(copy);
    for folder in folders {
        let mode = std::fs::Permissions::from_mode(0o555);
        std::fs::set_permissions(dir.join(folder), mode).unwrap();
    }
    let modes = |dir: &Path| {
        folders.map(|folder| {
            let meta = std::fs::metadata(dir.join(folder)).unwrap();
            meta.permissions().mode() & 0o777
        })
    };
    let agreed = Agreed {
        ignored: vec!["out".into()],
        apart: vec![],
    };
    // Whoever runs the test, what counts is that they could be emptied.
    let mut seen = Vec::new();
    let mut refuses = |leaving: &Path| {
        seen.push(modes(leaving));
        Err("too large".to_owned())
    };
    let copy = Copy::resume(&dir).unwrap();
    let answer = copy.remove(Some(&agreed), false, &mut refuses);
    assert_eq!(answer, Err(Fault::Untrashed("too large".into())));
    assert_eq!(seen, [[0o755; 2]]);
    // Refused, they are as the person had them.
    assert_eq!(modes(&dir), [0o555; 2]);
    let copy = Copy::resume(&dir).unwrap();
    let mut takes = |leaving: &Path| std::fs::remove_dir_all(leaving).map_err(|e| e.to_string());
    let answer = copy.remove(Some(&agreed), false, &mut takes);
    assert!(matches!(answer, Ok(Removed::InTrash(_))), "{answer:?}");
}

#[test]
fn a_write_during_the_look_is_not_lost() {
    let bench = bench("late");
    let mut copy = bench.open("main");
    copy.at_each_moment(|moment, dir| {
        if moment == 1 {
            assert!(dir.extension().is_some_and(|e| e == "leaving"));
            std::fs::write(dir.join("app/late.txt"), "late\n").unwrap();
        }
    });
    let dir = copy.dir().to_path_buf();
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    let copy = Copy::resume(&dir).unwrap();
    assert_eq!(read_bytes(&copy, "late.txt"), b"late\n");
    assert_eq!(read_bytes(&copy, "a.txt"), b"a\n");
}

/// Stops a removal as if the computer had, at one moment.
fn stop_at<const N: u32>(moment: u32, _: &Path) {
    assert!(moment != N, "stopped by the test");
}

#[test]
fn a_removal_cut_is_put_back() {
    let bench = bench("cut-leave");
    let place = &bench.place.0;
    let copy = bench.open("main");
    let nothing = closed(copy);
    let with_work = place.join("work");
    copy_folder(&nothing, &with_work);
    let copy = Copy::resume(&with_work).unwrap();
    write(&copy, "new.txt", b"work\n");
    let with_work = closed(copy);
    let with_log = place.join("log");
    copy_folder(&nothing, &with_log);
    let copy = Copy::resume(&with_log).unwrap();
    write(&copy, "debug.log", b"log\n");
    let with_log = closed(copy);
    let agreed = Agreed {
        ignored: vec!["debug.log".into()],
        apart: vec![],
    };
    let stops = [stop_at::<1>, stop_at::<2>, stop_at::<3>, stop_at::<4>];
    for (n, stop) in (1..).zip(stops) {
        for first in [&nothing, &with_work, &with_log] {
            let name = first.file_name().unwrap().to_string_lossy();
            let dir = place.join(format!("cut-{n}-{name}"));
            copy_folder(first, &dir);
            let before = all(&dir);
            let mut copy = Copy::resume(&dir).unwrap();
            copy.at_each_moment(stop);
            let mut trash = |_: &Path| -> Result<(), String> { panic!("stopped by the test") };
            let cut = catch_unwind(AssertUnwindSafe(|| {
                copy.remove(Some(&agreed), false, &mut trash)
            }));
            let what = format!("{first:?} at {n}");
            if first == &with_work && n > 2 {
                assert!(matches!(cut, Ok(Err(Fault::Unpublished))), "{what}");
            } else {
                assert!(cut.is_err() && !dir.exists(), "{what}");
            }
            let gone = first == &nothing && n == 4;
            assert_eq!(beside(&dir, "partial").exists(), gone, "{what}");
            Copy::sweep(place);
            assert!(!beside(&dir, "leaving").exists(), "{what}");
            assert!(!beside(&dir, "partial").exists(), "{what}");
            // Its name is not used again once it went, and only then.
            assert_eq!(beside(&dir, "left").exists(), gone, "{what}");
            assert_eq!(beside(&dir, "lock").exists(), !gone, "{what}");
            if gone {
                assert!(!dir.exists(), "{what}");
            } else {
                assert!(all(&dir) == before, "{what}");
                drop(Copy::resume(&dir).unwrap());
            }
        }
    }
}

#[test]
fn one_that_was_leaving_is_never_deleted_to_make_room() {
    let bench = bench("place-taken");
    let place = &bench.place.0;
    let copy = bench.open("main");
    write(&copy, "new.txt", b"the first\n");
    let dir = closed(copy);
    let leaving = beside(&dir, "leaving");
    std::fs::rename(&dir, &leaving).unwrap();

    // While another window is taking it away, nothing moves.
    let lock = std::fs::File::create(beside(&dir, "lock")).unwrap();
    lock.try_lock().unwrap();
    Copy::sweep(place);
    assert!(leaving.is_dir() && !dir.exists());
    let found = Copy::found(place);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].state, Err(Fault::LeftAside(leaving.clone())));
    assert_eq!(Copy::list(place), []);
    assert!(Copy::is_in_use(&leaving));
    lock.unlock().unwrap();
    drop(lock);
    assert!(!Copy::is_in_use(&leaving));

    // Opening it again finds it.
    let open = || Copy::open(place, &bench.address(), "main", &Access::Own, &mut on);
    assert_eq!(open().err(), Some(Fault::Already(dir.clone())));
    assert!(!leaving.exists());

    // Its place taken, it gets the next one, and both work.
    copy_folder(&dir, &leaving);
    write(&Copy::resume(&dir).unwrap(), "new.txt", b"the second\n");
    let answer = removed(Copy::resume(&dir).unwrap());
    assert_eq!(answer, Err(Fault::LeftAside(leaving.clone())));
    assert!(dir.is_dir() && leaving.is_dir());
    Copy::sweep(place);
    let mut next = dir.clone().into_os_string();
    next.push("-2");
    let next = PathBuf::from(next);
    for (dir, text) in [
        (&dir, b"the second\n".to_vec()),
        (&next, b"the first\n".to_vec()),
    ] {
        let copy = Copy::resume(dir).unwrap();
        assert_eq!(read_bytes(&copy, "new.txt"), text);
    }
    assert!(!leaving.exists());
    assert_eq!(Copy::list(place).len(), 2);
}

#[test]
fn one_whose_place_is_taken_meanwhile_is_told_and_comes_back() {
    let bench = bench("no-way-back");
    let mut copy = bench.open("main");
    write(&copy, "new.txt", b"work\n");
    let dir = copy.dir().to_path_buf();
    // A program that writes at the path it knows.
    copy.at_each_moment(|moment, dir| {
        if moment == 1 {
            let old = dir.with_extension("").join("app");
            std::fs::create_dir_all(&old).unwrap();
            std::fs::write(old.join("theirs.txt"), "theirs\n").unwrap();
        }
    });
    let leaving = beside(&dir, "leaving");
    assert_eq!(removed(copy), Err(Fault::LeftAside(leaving.clone())));
    assert!(leaving.join("app/new.txt").is_file());
    Copy::sweep(&bench.place.0);
    let list = Copy::list(&bench.place.0);
    assert_eq!(list.len(), 1);
    let copy = Copy::resume(&list[0].dir).unwrap();
    assert_eq!(read_bytes(&copy, "new.txt"), b"work\n");
    assert!(dir.join("app/theirs.txt").is_file());
}

#[test]
fn a_name_is_not_used_again_after_a_removal() {
    let bench = bench("names");
    let copy = bench.open("main");
    let first = copy.dir().to_path_buf();
    removed(copy).unwrap();
    let copy = bench.open("main");
    assert_eq!(copy.dir(), first, "the same project comes back at once");
    let answer = copy.remove(None, false, &mut no_trash);
    assert_eq!(answer, Ok(Removed::Deleted));
    assert!(!first.exists() && !beside(&first, "lock").exists());
    let copy = bench.open("main");
    let second = copy.dir().to_path_buf();
    assert_ne!(second, first);
    removed(copy).unwrap();
    assert_eq!(bench.open("main").dir(), second);
}

#[test]
fn copies_that_cannot_be_read_are_listed() {
    let bench = bench("listed");
    let place = &bench.place.0;
    let good = closed(bench.open("main"));
    let broken = place.join("broken");
    copy_folder(&good, &broken);
    std::fs::write(broken.join("online.toml"), "not this").unwrap();
    let bare = place.join("without");
    copy_folder(&good, &bare);
    std::fs::remove_file(bare.join("online.toml")).unwrap();
    let newer = place.join("newer");
    copy_folder(&good, &newer);
    std::fs::write(newer.join("online.toml"), "version = 4000\n").unwrap();
    std::fs::create_dir_all(place.join("of-the-person/app")).unwrap();
    std::fs::create_dir_all(place.join("half.partial/vyron-git")).unwrap();
    let found = Copy::found(place);
    let state = |dir: &Path| {
        let one = found.iter().find(|one| one.dir == dir).unwrap();
        one.state.as_ref().map(|known| known.dir.clone())
    };
    assert_eq!(found.len(), 4);
    assert_eq!(state(&good), Ok(good.clone()));
    assert_eq!(state(&broken), Err(&Fault::Gone));
    assert_eq!(state(&bare), Err(&Fault::Gone));
    assert_eq!(state(&newer), Err(&Fault::Newer));
    assert_eq!(Copy::list(place).len(), 1);
    // Sweeping leaves them there.
    Copy::sweep(place);
    assert!(broken.is_dir() && bare.is_dir() && newer.is_dir());
    assert!(place.join("of-the-person/app").is_dir());
}

#[test]
fn a_copy_that_goes_leaves_its_project_online() {
    let bench = bench("still-online");
    let copy = bench.open("main");
    let before = state(&bench, &copy);
    let host = bench.host.says(&["show-ref"]);
    removed(copy).unwrap();
    assert_eq!(bench.host.says(&["show-ref"]), host);
    assert_eq!(state(&bench, &bench.open("main")), before);
}

/// Where the other process comes in.
const VISITS: &str = "VYRON_TEST_VISITS";

/// Not a test by itself: another window that shows a file of a copy, until
/// nobody writes to it any more.
#[test]
fn visitor() {
    use std::io::Read;
    let Some(dir) = std::env::var_os(VISITS) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let _visit = Visit::shared(&dir).unwrap();
    std::fs::write(beside(&dir, "came"), "").unwrap();
    let _ = std::io::stdin().read(&mut [0]);
}

/// Another process in the copy, once it is there.
fn visitor_in(dir: &Path) -> Child {
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["leave::visitor", "--exact", "--test-threads=1"])
        .env(VISITS, dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !beside(dir, "came").exists() {
        assert!(start.elapsed() < Duration::from_secs(60), "it never came");
        std::thread::sleep(Duration::from_millis(2));
    }
    child
}

#[test]
fn a_visitor_keeps_the_copy() {
    let bench = bench("visitors");
    let dir = closed(bench.open("main"));
    let before = all(&dir);
    let stays = |who: &str| {
        let answer = removed(Copy::resume(&dir).unwrap());
        assert_eq!(answer, Err(Fault::InUse), "{who}");
        assert!(all(&dir) == before, "{who}");
        assert!(!beside(&dir, "leaving").exists(), "{who}");
    };
    // Several at once, and it goes only after the last one.
    let first = Visit::shared(&dir).unwrap();
    let second = Visit::shared(&dir).unwrap();
    stays("two");
    drop(first);
    stays("one");
    drop(second);
    // Another VYRON, that closes or is killed.
    for killed in [false, true] {
        let mut other = visitor_in(&dir);
        stays("another process");
        if killed {
            other.kill().unwrap();
        } else {
            drop(other.stdin.take());
        }
        other.wait().unwrap();
        std::fs::remove_file(beside(&dir, "came")).unwrap();
    }
    assert_eq!(removed(Copy::resume(&dir).unwrap()), Ok(()));
    for ending in ["lock", "visit", "leaving", "partial"] {
        assert!(!beside(&dir, ending).exists(), "{ending}");
    }
    // Nothing is made beside a copy that is gone.
    assert_eq!(Visit::shared(&dir).err(), Some(Fault::Gone));
    assert!(!beside(&dir, "visit").exists());
}

#[test]
fn an_update_from_the_list_waits_for_visitors() {
    let bench = bench("alone");
    let dir = closed(bench.open("main"));
    let visit = Visit::shared(&dir).unwrap();
    assert_eq!(Visit::alone(&dir).err(), Some(Fault::InUse));
    drop(visit);
    let alone = Visit::alone(&dir).unwrap();
    assert_eq!(Visit::shared(&dir).err(), Some(Fault::InUse));
    assert_eq!(Visit::alone(&dir).err(), Some(Fault::InUse));
    // It is not the lock of the copy: its files can be changed meanwhile.
    drop(Copy::resume(&dir).unwrap());
    drop(alone);
    drop(Visit::shared(&dir).unwrap());
}

#[test]
fn nobody_comes_in_a_copy_that_leaves() {
    let bench = bench("comes-late");
    let mut copy = bench.open("main");
    write(&copy, "debug.log", b"log\n");
    let dir = copy.dir().to_path_buf();
    copy.at_each_moment(|_, leaving| {
        let dir = leaving.with_extension("");
        assert_eq!(Visit::shared(&dir).err(), Some(Fault::Gone));
        // Even under a name that came back meanwhile.
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Visit::shared(&dir).err(), Some(Fault::InUse));
        std::fs::remove_dir(&dir).unwrap();
    });
    let answer = copy.remove(None, false, &mut no_trash).unwrap();
    assert!(matches!(answer, Removed::Ask(_)), "{answer:?}");
    // Back in its place, one can.
    drop(Visit::shared(&dir).unwrap());
}

#[test]
fn a_lock_of_visitors_without_a_copy_is_swept() {
    let bench = bench("swept-visit");
    let place = &bench.place.0;
    let dir = closed(bench.open("main"));
    drop(Visit::shared(&dir).unwrap());
    let old = place.join("gone-1a2b3c4d.visit");
    std::fs::write(&old, "").unwrap();
    let held = place.join("held-1a2b3c4d.visit");
    let other = std::fs::File::create(&held).unwrap();
    other.try_lock_shared().unwrap();
    // One cut while it was leaving is put back, with its own.
    let cut = place.join("cut-1a2b3c4d");
    copy_folder(&dir, &beside(&cut, "leaving"));
    std::fs::write(beside(&cut, "visit"), "").unwrap();
    Copy::sweep(place);
    assert!(!old.exists() && held.exists());
    assert!(beside(&dir, "visit").exists() && dir.is_dir());
    assert!(beside(&cut, "visit").exists() && cut.is_dir());
}
