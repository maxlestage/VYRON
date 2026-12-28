use super::*;
use crate::Proposed;

/// A project whose tests are a script of the shell, and where its copies go.
struct Bench {
    dir: PathBuf,
    trial: Trial,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn change(path: &str, before: Option<&str>, after: &str) -> Part {
    let change = Change {
        path: path.into(),
        before: before.map(|text| text.as_bytes().to_vec()),
        proposed: Some(Proposed::Bytes(after.as_bytes().to_vec())),
        ..Change::default()
    };
    Part {
        accepted: vec![true; review::pieces(&change).len()],
        change,
    }
}

impl Bench {
    /// `files` are those of the project; the tests are what `tests.sh` says,
    /// in the words of the tests of Rust.
    fn new(name: &str, files: &[(&str, &str)], solutions: [Vec<Part>; 2]) -> Bench {
        let name = format!("vyron-solutions-{}-{name}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("shop");
        std::fs::create_dir_all(&root).unwrap();
        for (path, text) in files {
            std::fs::write(root.join(path), text).unwrap();
        }
        let trial = Trial {
            root,
            exclude: Vec::new(),
            place: Store {
                folder: dir.join("copies"),
                away: None,
            },
            wall: None,
            command: Some("sh tests.sh".into()),
            permit: Permit::new(true),
            solutions,
        };
        Bench { dir, trial }
    }

    fn compare(&self) -> ([Result<Tried, Trouble>; 2], Vec<Doing>) {
        let mut doing = Vec::new();
        let go = AtomicBool::new(false);
        let both = compare(&self.trial, &go, |what| doing.push(what)).unwrap();
        // The project is as it was, and no copy is left.
        let left = std::fs::read_dir(&self.trial.place.folder).unwrap();
        let left = left.filter(|e| e.as_ref().unwrap().path().is_dir());
        assert_eq!(left.count(), 0);
        (both, doing)
    }
}

/// `total` passes while `sum` says 5; `old` always fails.
#[cfg(unix)]
const TESTS: &str = "grep -q 5 sum && echo 'test total ... ok' || echo 'test total ... FAILED'\n[ -f old ] && echo 'test old ... FAILED'\ngrep -q 5 sum && [ ! -f old ]\n";

#[test]
#[cfg(unix)]
fn the_one_that_breaks_a_test_is_told() {
    let sum = |text| change("sum", Some("2+3=5\n"), text);
    let solutions = [
        vec![sum("3+2=5\n"), change("note", None, "well\n")],
        vec![sum("3+2=6\n")],
    ];
    let files = [("sum", "2+3=5\n"), ("tests.sh", TESTS)];
    let bench = Bench::new("breaks", &files, solutions);
    let (both, doing) = bench.compare();
    let [good, bad] = both.map(|tried| tried.unwrap());
    let tests = good.tests.unwrap();
    assert!(tests.passed && tests.broken.is_empty(), "{tests:?}");
    assert_eq!((good.health, good.worse), (0, vec![]));
    let tests = bad.tests.unwrap();
    assert!(!tests.passed);
    assert_eq!((tests.broken, tests.still), (vec!["total".to_owned()], 0));
    assert_eq!(
        tests
            .run
            .count(vyron_understand::test_radar::Outcome::Failed),
        1
    );
    assert!(bad.health < 0, "{}", bad.health);
    assert_eq!(bad.worse, [(health::Kind::Failing, 1)]);
    // The project as it is runs last, only because one fails.
    assert_eq!(
        doing,
        [Doing::Solution(0), Doing::Solution(1), Doing::Project]
    );
    assert_eq!(
        std::fs::read_to_string(bench.trial.root.join("sum")).unwrap(),
        "2+3=5\n"
    );
    assert!(!bench.trial.root.join("note").exists());
}

/// A test that failed before the mission is not laid on a solution.
#[test]
#[cfg(unix)]
fn a_test_that_failed_already_is_not_broken_by_them() {
    let solutions = [
        vec![change("a", None, "a\n")],
        vec![change("b", None, "b\n")],
    ];
    let files = [("sum", "5\n"), ("old", ""), ("tests.sh", TESTS)];
    let (both, _) = Bench::new("already", &files, solutions).compare();
    for tried in both {
        let tried = tried.unwrap();
        let tests = tried.tests.unwrap();
        assert!(!tests.passed && tests.broken.is_empty(), "{tests:?}");
        assert_eq!((tests.still, tried.health), (1, 0));
    }
}

/// The folder of the copy, gone since, is not in what the tests say.
#[test]
#[cfg(unix)]
fn what_the_tests_say_names_the_files_of_the_project() {
    let bench = Bench::new("words", &[], [Vec::new(), Vec::new()]);
    // By its real path too: on macOS, `/tmp` is `/private/tmp`.
    let tests = "echo \"at $PWD/src/a.rs:3\"; echo \"and $(pwd -P)/b.rs\"; exit 1\n";
    std::fs::write(bench.trial.root.join("tests.sh"), tests).unwrap();
    let ([first, _], _) = bench.compare();
    let tail = first.unwrap().tests.unwrap().run.tail;
    assert!(tail.contains("at src/a.rs:3\nand b.rs"), "{tail}");
}

/// When both pass, the project is not tried: it would take as long again.
#[test]
#[cfg(unix)]
fn two_that_pass_are_enough() {
    let solutions = [vec![change("a", None, "a\n")], Vec::new()];
    let files = [("sum", "5\n"), ("tests.sh", TESTS)];
    let (both, doing) = Bench::new("pass", &files, solutions).compare();
    assert!(both.iter().all(|tried| {
        let tests = tried.as_ref().unwrap().tests.as_ref();
        tests.unwrap().passed
    }));
    assert_eq!(doing, [Doing::Solution(0), Doing::Solution(1)]);
}

#[test]
fn a_secret_takes_health_away_even_without_tests() {
    // Made up, in two pieces: no key is kept in this repository.
    let key = format!("KEY = \"{}{}\"\n", "AKIA", "Q3ZTJ7WXN5RLP2VD");
    let solutions = [
        vec![change("pay.py", None, &key)],
        vec![change("pay.py", None, "KEY = 1\n")],
    ];
    let mut bench = Bench::new("secret", &[("a.py", "a = 1\n")], solutions);
    bench.trial.command = None;
    let (both, doing) = bench.compare();
    let [told, clean] = both.map(|tried| tried.unwrap());
    assert!(told.health < 0 && told.tests.is_none() && doing.is_empty());
    assert_eq!(told.worse, [(health::Kind::Secrets, 1)]);
    assert_eq!((clean.health, clean.worse), (0, vec![]));
}

/// A solution made from another state of a file is not tried by halves.
#[test]
fn a_file_changed_since_is_told() {
    let solutions = [
        vec![change("a", Some("one\n"), "two\n")],
        vec![change("b", None, "b\n")],
    ];
    let mut bench = Bench::new("moved", &[("a", "typed since\n")], solutions);
    bench.trial.command = None;
    let ([moved, other], _) = bench.compare();
    assert_eq!(moved.unwrap_err(), Trouble::Moved("a".into()));
    assert!(other.is_ok());
}

/// Nothing runs without the trust of the person, nor once they stop it.
#[test]
fn it_runs_only_with_the_leave_of_the_person() {
    let mut bench = Bench::new("leave", &[("tests.sh", "touch ran\n")], Default::default());
    bench.trial.permit = Permit::new(false);
    let (both, _) = bench.compare();
    assert!(
        both.iter()
            .all(|tried| matches!(tried, Err(Trouble::NotRun(_))))
    );
    let stopped = AtomicBool::new(true);
    assert!(compare(&bench.trial, &stopped, |_| ()).is_none());
}

/// What the person would not write is not tried.
#[test]
fn only_the_pieces_accepted_are_tried() {
    let trial = |accepted: bool| {
        // Made up, in two pieces: no key is kept in this repository.
        let key = format!("KEY = \"{}{}\"\n", "AKIA", "Q3ZTJ7WXN5RLP2VD");
        let mut part = change("pay.py", None, &key);
        part.accepted.fill(accepted);
        let mut bench = Bench::new("pieces", &[("a.py", "a = 1\n")], [vec![part], vec![]]);
        bench.trial.command = None;
        let ([first, _], _) = bench.compare();
        first.unwrap().worse.len()
    };
    assert_eq!((trial(true), trial(false)), (1, 0));
}
