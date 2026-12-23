//! VYRON killed for real, at many moments of what changes the files: another
//! process does it, and is killed without a word. Then the copy is opened
//! again, and nothing of the person is lost.
//!
//! `VYRON_KILLS` gives how many moments are tried, for a longer look.

use super::back::closed;
use super::clash::torn;
use super::take::{State, all_sorts, copy_gone, look, sides, sorts_bench, state, take, write};
use super::*;
use std::collections::BTreeSet;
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
    let _ = child.kill();
    child.wait().unwrap();
}

/// Has a file look as if it had been there for long.
pub fn grow_old(file: &Path) {
    let open = std::fs::File::options().write(true).open(file).unwrap();
    let old = SystemTime::now() - Duration::from_secs(300);
    open.set_modified(old).unwrap();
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
    let mut folders = vec![dir.join("vyron-git")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else if entry.path().extension().is_some_and(|e| e == "lock") {
                grow_old(&entry.path());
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
