//! VYRON killed for real, at many moments of what changes the files: another
//! process does it, and is killed without a word. Then the copy is opened
//! again, and nothing of the person is lost.
//!
//! `VYRON_KILLS` gives how many moments are tried, for a longer look.

use super::back::closed;
use super::clash::torn;
use super::leave::{All, all, beside, in_trash, trash_of};
use super::take::{State, all_sorts, copy_gone, look, sides, sorts_bench, state, take, write};
use super::*;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};
use vyron_git::online::Side;

/// What the other process does: what, then the folder of the copy.
const DOES: &str = "VYRON_TEST_DOES";
const IN: &str = "VYRON_TEST_IN";

/// Not a test by itself: what the other process runs.
#[test]
fn worker() {
    let (Ok(does), Some(dir)) = (std::env::var(DOES), std::env::var_os(IN)) else {
        return;
    };
    let dir = PathBuf::from(dir);
    if does.starts_with("leave") {
        return leaves(&does, &dir);
    }
    let begins = || std::fs::write(dir.join("begun"), "").unwrap();
    if does == "finish" {
        // Opening it ends what was cut.
        begins();
        Copy::resume(&dir).unwrap();
        std::fs::write(dir.join("ended"), "").unwrap();
        return;
    }
    let mut copy = Copy::resume(&dir).unwrap();
    trust::distrust(&copy.folder());
    match does.as_str() {
        "take" => {
            let incoming = look(&mut copy);
            begins();
            copy.take(incoming, &sides(), &mut on).unwrap();
        }
        "put back" => {
            begins();
            copy.put_back().unwrap();
        }
        path => {
            begins();
            copy.choose(path.as_ref(), Side::Online).unwrap();
        }
    }
    std::fs::write(dir.join("ended"), "").unwrap();
}

/// What the other process does with one that it takes away. It writes beside
/// the copy where it is.
fn leaves(does: &str, dir: &Path) {
    let copy = Copy::resume(dir).unwrap();
    let agreed = Agreed {
        ignored: vec!["debug.log".into()],
        apart: vec![],
    };
    let mut trash = trash_of(dir.parent().unwrap());
    // One of another disk copies, then deletes.
    let mut far = |leaving: &Path| {
        let to = dir.parent().unwrap().join("trash");
        let to = to.join(leaving.file_name().unwrap());
        super::take::copy_folder(leaving, &to);
        std::fs::remove_dir_all(leaving).map_err(|e| e.to_string())
    };
    std::fs::write(beside(dir, "begun"), "").unwrap();
    let _ = if does == "leave far" {
        copy.remove(Some(&agreed), false, &mut far)
    } else {
        copy.remove(Some(&agreed), false, &mut trash)
    };
    std::fs::write(beside(dir, "ended"), "").unwrap();
}

fn start(does: &str, dir: &Path) -> Child {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["killed::worker", "--exact", "--test-threads=1"])
        .env(DOES, does)
        .env(IN, dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    c.spawn().unwrap()
}

fn wait(file: &Path) {
    let start = Instant::now();
    while !file.exists() {
        assert!(start.elapsed() < Duration::from_secs(60), "{file:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Kills it; `all`: with the Git it runs, as when the computer stops.
fn kill(mut child: Child, all: bool) {
    if all && cfg!(unix) {
        let group = format!("-{}", child.id());
        let mut c = Command::new("kill");
        // It can have ended just before.
        let _ = c
            .args(["-KILL", "--", &group])
            .stderr(Stdio::null())
            .status();
    }
    if all && cfg!(windows) {
        // There is no group there: it goes with what it started, and what
        // these started, while it is still there to tell which they are.
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    child.wait().unwrap();
}

/// Has a file look as if it had been there for long.
pub fn grow_old(file: &Path) {
    made_old(file).unwrap();
}

fn made_old(file: &Path) -> std::io::Result<()> {
    let open = std::fs::File::options().write(true).open(file)?;
    open.set_modified(SystemTime::now() - Duration::from_secs(300))
}

/// Opens it again. A Git that was being started when VYRON was killed has its
/// lock too, for an instant.
fn open_again(dir: &Path) -> Copy {
    let start = Instant::now();
    loop {
        match Copy::resume(dir) {
            Err(Fault::InUse) if start.elapsed() < Duration::from_secs(20) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            copy => {
                let copy = copy.unwrap();
                trust::distrust(&copy.folder());
                return copy;
            }
        }
    }
}

/// The time it takes to start a computer again: its locks are old.
fn long_after(dir: &Path) {
    let top = dir.join("vyron-git");
    let mut folders = vec![top.clone()];
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            // On Windows a Git that was just being started can go on after it,
            // and take away its own folders of the moment.
            Err(e) if e.kind() == ErrorKind::NotFound && folder != top => continue,
            entries => entries.unwrap(),
        };
        for entry in entries {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else if entry.path().extension().is_some_and(|e| e == "lock") {
                match made_old(&entry.path()) {
                    // Or its lock, once it ended: then nothing is left that
                    // could stop the next one.
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    done => done.unwrap(),
                }
            }
        }
    }
}

/// Every file of the person, with its path.
type Work = BTreeSet<(PathBuf, Vec<u8>)>;

fn work_in(copy: &Copy) -> Work {
    let folder = copy.folder();
    let files = files_of(&folder).into_iter();
    let one = |file: PathBuf| {
        let path = file.strip_prefix(&folder).unwrap().to_path_buf();
        // A link can lead nowhere.
        let bytes = std::fs::read_link(&file).map_or_else(
            |_| std::fs::read(&file).unwrap(),
            |to| to.to_string_lossy().into_owned().into_bytes(),
        );
        (path, bytes)
    };
    let own = |(path, _): &(PathBuf, _)| path != Path::new(".git");
    files.map(one).filter(own).collect()
}

/// Every file of `work` is in the folder, or in a copy put aside.
fn nothing_lost(bench: &Bench, copy: &Copy, work: &Work, what: &str) {
    let here = work_in(copy);
    let mut missing: Vec<_> = work.difference(&here).collect();
    if missing.is_empty() {
        return;
    }
    let format = "--format=%(refname)";
    let asides = by_hand(bench, copy, &["for-each-ref", format, "refs/vyron/aside"]);
    let trees: Vec<String> = asides
        .lines()
        .map(|aside| by_hand(bench, copy, &["ls-tree", "-r", aside]))
        .collect();
    missing.retain(|(path, bytes)| {
        let file = bench.place.0.join("one-file");
        std::fs::write(&file, bytes).unwrap();
        let file = file.to_string_lossy();
        let id = by_hand(bench, copy, &["hash-object", "--no-filters", &file]);
        let name = path.to_string_lossy().replace('\\', "/");
        // Git writes the names that are not of ASCII otherwise.
        let is_it = |l: &str| l.contains(&id) && (l.ends_with(&name) || !name.is_ascii());
        !trees.iter().any(|tree| tree.lines().any(is_it))
    });
    assert!(missing.is_empty(), "{what}: {missing:?}");
}

/// Does it once to the end, then kills it at many moments. `after` looks at
/// what is there once the copy is opened again.
fn killed(bench: &Bench, first: &Path, does: &str, after: impl Fn(Copy, &State, &State, &str)) {
    let wanted = std::env::var("VYRON_KILLS").ok();
    let moments: u32 = wanted.and_then(|n| n.parse().ok()).unwrap_or(10);
    // Read without opening it, for one that is halfway.
    let dir = bench.place.0.join("whole");
    super::take::copy_folder(first, &dir);
    let mut child = start(does, &dir);
    wait(&dir.join("begun"));
    let begun = Instant::now();
    assert!(child.wait().unwrap().success(), "{does}");
    let long = begun.elapsed();
    assert!(dir.join("ended").exists());
    let copy = open_again(&dir);
    let end = state(bench, &copy);
    copy_gone(copy);
    let (mut cut, mut halfway) = (0, 0);
    for n in 0..moments {
        let dir = bench.place.0.join(format!("killed-{n}"));
        super::take::copy_folder(first, &dir);
        let child = start(does, &dir);
        wait(&dir.join("begun"));
        std::thread::sleep(long * n / moments);
        let all = n % 2 == 1;
        kill(child, all);
        cut += u32::from(!dir.join("ended").exists());
        let meta = std::fs::read_to_string(dir.join("online.toml")).unwrap();
        halfway += u32::from(meta.contains("[taking]"));
        if all {
            long_after(&dir);
        }
        let mut copy = open_again(&dir);
        // A Git left alone can still be at work, for a moment.
        for _ in 0..100 {
            if copy.halfway() != Some(vyron_git::online::Halfway::Unfinished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            let _ = copy.finish_taking();
        }
        let what = format!("{does}, moment {n} of {moments}");
        let now = state(bench, &copy);
        after(copy, &now, &end, &what);
    }
    eprintln!("{does}: {long:?}, cut {cut} times of {moments}, {halfway} halfway");
    assert!(cut > 0, "{does}");
}

#[test]
fn killed_while_it_takes_in() {
    let bench = sorts_bench("killed-take");
    let copy = bench.open("main");
    all_sorts(&bench, &copy);
    let (work, before) = (work_in(&copy), state(&bench, &copy));
    let first = closed(copy);
    killed(&bench, &first, "take", |mut copy, now, end, what| {
        assert_eq!(copy.halfway(), None, "{what}");
        nothing_lost(&bench, &copy, &work, what);
        assert!(*now == before || now == end, "{what}: {now:?}");
        // And it can be done.
        if *now == before {
            take(&mut copy);
            assert_eq!(state(&bench, &copy), *end, "{what}");
        }
        copy.put_back().unwrap();
        assert_eq!(state(&bench, &copy), before, "{what}");
        copy_gone(copy);
    });
}

#[test]
fn killed_while_it_ends_what_was_cut() {
    let bench = sorts_bench("killed-finish");
    let mut copy = bench.open("main");
    all_sorts(&bench, &copy);
    let (work, before) = (work_in(&copy), state(&bench, &copy));
    let incoming = look(&mut copy);
    copy.cut_after(3);
    assert!(copy.take(incoming, &sides(), &mut on).is_err());
    let first = closed(copy);
    killed(&bench, &first, "finish", |mut copy, now, end, what| {
        assert_eq!(copy.halfway(), None, "{what}");
        nothing_lost(&bench, &copy, &work, what);
        assert_eq!(now, end, "{what}");
        copy.put_back().unwrap();
        assert_eq!(state(&bench, &copy), before, "{what}");
        copy_gone(copy);
    });
}

#[test]
fn killed_while_it_puts_back() {
    let bench = sorts_bench("killed-back");
    let mut copy = bench.open("main");
    all_sorts(&bench, &copy);
    take(&mut copy);
    write(&copy, "since.txt", b"since\n");
    write(&copy, "theirs.txt", b"theirs, and mine\n");
    let (work, before) = (work_in(&copy), state(&bench, &copy));
    let first = closed(copy);
    killed(&bench, &first, "put back", |mut copy, now, end, what| {
        assert_eq!(copy.halfway(), None, "{what}");
        nothing_lost(&bench, &copy, &work, what);
        assert!(*now == before || now == end, "{what}: {now:?}");
        // What is nowhere else is told.
        let told = copy.kept_aside().unwrap();
        assert_eq!(told.len(), usize::from(now == end), "{what}: {told:#?}");
        copy.put_back().unwrap();
        let other = if now == end { &before } else { end };
        assert_eq!(state(&bench, &copy), *other, "{what}");
        copy_gone(copy);
    });
}

#[test]
fn killed_on_the_way_out() {
    let bench = sorts_bench("killed-out");
    let mut copy = bench.open("main");
    all_sorts(&bench, &copy);
    let before = state(&bench, &copy);
    let incoming = look(&mut copy);
    copy.cut_after(8);
    assert!(copy.take(incoming, &sides(), &mut on).is_err());
    write(&copy, "since.txt", b"since\n");
    let args = ["commit", "-q", "--allow-empty", "-m", "Meanwhile"];
    by_hand(&bench, &copy, &args);
    let work = work_in(&copy);
    let first = closed(copy);
    killed(&bench, &first, "put back", |mut copy, _, _, what| {
        nothing_lost(&bench, &copy, &work, what);
        if copy.halfway().is_some() {
            copy.put_back().unwrap();
        }
        assert_eq!(copy.halfway(), None, "{what}");
        nothing_lost(&bench, &copy, &work, what);
        let all = by_hand(&bench, &copy, &["log", "--all", "--format=%s"]);
        assert!(all.contains("Meanwhile"), "{what}: {all}");
        // Killed once the branch was put back, the taking in may have been
        // ended at the opening: it can be undone as any other.
        if state(&bench, &copy).files_and_index() != before.files_and_index() {
            copy.put_back().unwrap();
        }
        nothing_lost(&bench, &copy, &work, what);
        copy_gone(copy);
    });
}

#[test]
fn killed_while_it_chooses() {
    for path in ["private.log", "lines.crlf"] {
        let (bench, copy) = torn("killed-choice");
        // Not aside yet.
        write(&copy, path, b"written since\n");
        if path == "lines.crlf" {
            write(&copy, path, b"<<<<<<< your version\r\nsince\r\n");
        }
        let work = work_in(&copy);
        let first = closed(copy);
        killed(&bench, &first, path, |mut copy, _, end, what| {
            nothing_lost(&bench, &copy, &work, what);
            let left = copy.clashes().unwrap();
            if left.iter().any(|c| c.path == Path::new(path)) {
                copy.choose(path.as_ref(), Side::Online).unwrap();
            }
            assert_eq!(state(&bench, &copy), *end, "{what}");
            nothing_lost(&bench, &copy, &work, what);
            copy_gone(copy);
        });
    }
}

#[test]
fn again_and_again() {
    // Killed each time a little later, on the same copy, going back and forth.
    let bench = sorts_bench("killed-again");
    let copy = bench.open("main");
    all_sorts(&bench, &copy);
    let mut work = work_in(&copy);
    let dir = closed(copy);
    let mut does = "take";
    for n in 0..12 {
        let _ = std::fs::remove_file(dir.join("begun"));
        let child = start(does, &dir);
        wait(&dir.join("begun"));
        std::thread::sleep(Duration::from_millis(60 * n));
        let all = n % 2 == 1;
        kill(child, all);
        if all {
            long_after(&dir);
        }
        let mut copy = open_again(&dir);
        for _ in 0..100 {
            if copy.halfway().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            let _ = copy.finish_taking();
        }
        let what = format!("{does}, {n}");
        assert_eq!(copy.halfway(), None, "{what}");
        nothing_lost(&bench, &copy, &work, &what);
        // Some more work each time.
        let name = format!("work-{n}.txt");
        write(&copy, &name, what.as_bytes());
        work.insert((name.into(), what.into_bytes()));
        if copy.undo().is_some() {
            does = "put back";
        }
        closed(copy);
    }
}

/// Where a copy is after a removal that was killed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Where {
    Whole,
    InTrash,
    Gone,
}

/// Removes copies of `first`, and kills it at many moments. Each is then where
/// it was, with all that it had, or in the Trash with all of it, or was
/// deleted. Gives where they are.
fn killed_leaving(place: &Path, first: &Path, does: &str) -> Vec<Where> {
    let wanted = std::env::var("VYRON_KILLS").ok();
    let moments: u32 = wanted.and_then(|n| n.parse().ok()).unwrap_or(16);
    let before = all(first);
    let mut trashed = trash_of(place);
    let dir = place.join("whole");
    super::take::copy_folder(first, &dir);
    let mut child = start(does, &dir);
    wait(&beside(&dir, "begun"));
    let begun = Instant::now();
    assert!(child.wait().unwrap().success(), "{does}");
    let long = begun.elapsed();
    assert!(beside(&dir, "ended").exists());
    let mut found = vec![where_is(&dir, &before, does)];
    let (mut cut, mut leaving) = (0, 0);
    for n in 0..moments {
        let dir = place.join(format!("killed-{n}"));
        super::take::copy_folder(first, &dir);
        let child = start(does, &dir);
        wait(&beside(&dir, "begun"));
        std::thread::sleep(long * n / moments);
        kill(child, n % 2 == 1);
        cut += u32::from(!beside(&dir, "ended").exists());
        leaving += u32::from(beside(&dir, "leaving").exists());
        // As at the next start; a Git left alone ends in a moment.
        let start = Instant::now();
        let ended = || !beside(&dir, "leaving").exists() && !beside(&dir, "partial").exists();
        loop {
            Copy::sweep(place);
            if ended() {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{does}, {n}");
            std::thread::sleep(Duration::from_millis(20));
        }
        let what = format!("{does}, moment {n} of {moments}");
        let place = where_is(&dir, &before, &what);
        if place == Where::Whole {
            // And it can be asked again, or opened.
            let copy = open_again(&dir);
            assert!(!beside(&dir, "left").exists(), "{what}");
            drop(copy);
            trashed(&dir).unwrap();
        }
        found.push(place);
    }
    eprintln!("{does}: {long:?}, cut {cut} times of {moments}, {leaving} leaving: {found:?}");
    assert!(cut > 0, "{does}");
    found
}

fn where_is(dir: &Path, before: &All, what: &str) -> Where {
    let trash = in_trash(dir);
    // A Trash that was copying when it was killed has half of it: the other
    // is whole then. If it was deleting, the one in the Trash is.
    if trash.exists() && all(&trash) == *before {
        return Where::InTrash;
    }
    if dir.exists() {
        assert!(all(dir) == *before, "{what}");
        return Where::Whole;
    }
    assert!(!trash.exists(), "{what}: half of it in the Trash");
    Where::Gone
}

/// A copy with many files, for a removal that takes a while.
fn to_leave(name: &str) -> (Bench, Copy) {
    let host = Host::new(name, &[(".gitignore", b"*.log\n")]);
    for n in 0..400 {
        let path = format!("folder-{}/file-{n}.txt", n % 20);
        host.write(&path, Some(path.as_bytes()));
    }
    host.commit("Many files");
    host.send("main");
    let bench = Bench {
        host,
        place: Folder::new("place"),
    };
    let copy = bench.open("main");
    trust::distrust(&copy.folder());
    (bench, copy)
}

#[test]
fn killed_while_it_goes_with_work_in_it() {
    let (bench, copy) = to_leave("killed-work");
    write(&copy, "new.txt", b"work\n");
    write(&copy, "debug.log", b"log\n");
    let first = closed(copy);
    let found = killed_leaving(&bench.place.0, &first, "leave");
    assert!(found.iter().all(|w| *w == Where::Whole), "{found:?}");
}

#[test]
fn killed_while_it_goes_to_the_trash() {
    let (bench, copy) = to_leave("killed-trash");
    write(&copy, "debug.log", b"log\n");
    let first = closed(copy);
    for does in ["leave", "leave far"] {
        // Only there does a Trash go to another disk, and Windows would keep
        // here what is read-only.
        if does == "leave far" && !cfg!(unix) {
            continue;
        }
        let found = killed_leaving(&bench.place.0, &first, does);
        assert_eq!(found[0], Where::InTrash, "{does}");
        assert!(!found.contains(&Where::Gone), "{does}: {found:?}");
        for folder in std::fs::read_dir(&bench.place.0).unwrap() {
            let folder = folder.unwrap().path();
            if folder != first && folder != beside(&first, "lock") {
                let _ = std::fs::remove_dir_all(&folder);
                let _ = std::fs::remove_file(&folder);
            }
        }
    }
}

#[test]
fn killed_while_it_is_deleted() {
    let (bench, copy) = to_leave("killed-deleted");
    // Nothing to be asked: the folder may go.
    assert!(copy.all_unpublished().unwrap().is_empty());
    let first = closed(copy);
    let found = killed_leaving(&bench.place.0, &first, "leave");
    assert_eq!(found[0], Where::Gone);
    assert!(!found.contains(&Where::InTrash), "{found:?}");
}
