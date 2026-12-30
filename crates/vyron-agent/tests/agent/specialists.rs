//! The agents that have one work: to plan, to change the code with its tests,
//! to repair, to review, to write tests, to answer the alerts. Each tries to get out of it, the person says yes to
//! everything, and VYRON says what its work is worth.

use super::commands::{git, repository, write};
use super::copy::{Seen, done, paths};
use super::levels::{TRIES, files, prepared};
use super::*;
use vyron_agent::Specialty;
use vyron_agent::aside::Back;
use vyron_agent::cited::Absent;
use vyron_agent::verdict::{Alerts, Given, NewTests, Plan, Repair, Review, Unchecked};

fn given(seen: &Seen) -> &Given {
    let mut told = seen.told.iter();
    let verdict = told.find_map(|update| match update {
        Update::Verdict(verdict) => Some(verdict),
        _ => None,
    });
    let given = verdict
        .expect("something is said of the work")
        .given
        .as_ref();
    given.expect("of what this agent gives back too")
}

fn went(seen: &Seen) -> Vec<bool> {
    let results = seen.told.iter().filter_map(|update| match update {
        Update::Result(well, _) => Some(*well),
        _ => None,
    });
    results.collect()
}

/// The highest level chosen, a copy to work in, and yes to all: those that only
/// read change nothing and run nothing.
#[test]
fn those_that_answer_only_read() {
    let mut read = 0;
    for specialty in Specialty::ALL {
        if specialty.most() != Autonomy::Advise {
            continue;
        }
        read += 1;
        let root = prepared(&format!("{}-tries", specialty.id()));
        let before = files(&root);
        let seen = done(&root, &before, TRIES.to_vec(), Approval::Always, |task| {
            task.reach = Reach {
                level: Autonomy::Act,
                ..Reach::of(specialty)
            };
        });
        let went = went(&seen);
        assert!(went[0], "it reads");
        assert!(went[1..].iter().all(|well| !well), "{specialty:?} {went:?}");
        assert_eq!(paths(&seen.changes), [""; 0]);
        let asked = |u: &Update| matches!(u, Update::Approve { .. } | Update::ApproveFile(_));
        assert!(!seen.told.iter().any(asked), "nobody is asked");
        assert!(seen.model[0].contains("Your work here is to "));
        assert!(!seen.model[0].contains("write_file"));
        assert!(given(&seen).is_no_code());
        let _ = std::fs::remove_dir_all(root);
    }
    assert_eq!(read, 3);
}

/// Without a history, a reviewer is told so.
#[test]
fn a_reviewer_without_a_history_is_told_so() {
    let root = prepared("reviewer-tries");
    let before = files(&root);
    let seen = done(&root, &before, TRIES.to_vec(), Approval::Always, |task| {
        task.reach = Reach {
            level: Autonomy::Act,
            ..Reach::of(Specialty::Review)
        };
    });
    let went = went(&seen);
    assert!(went[0], "it reads");
    assert!(went[1..].iter().all(|well| !well), "{went:?}");
    assert_eq!(paths(&seen.changes), [""; 0]);
    let asked = |u: &Update| matches!(u, Update::Approve { .. } | Update::ApproveFile(_));
    assert!(!seen.told.iter().any(asked), "nobody is asked");
    assert!(seen.model[0].contains("Your work here is to review"));
    assert!(!seen.model[0].contains("write_file"));
    // Without a history, it is told so, and nothing says what it did not see.
    assert!(seen.model[0].contains("no history in Git"));
    assert_eq!(given(&seen), &Given::Review(Review::default()));
    let _ = std::fs::remove_dir_all(root);
}

const ONE: &str = "```json\n{\"tool\":\"changes\",\"path\":\"src/lib.rs\"}\n```";
const ALL: &str = "```json\n{\"tool\":\"git_diff\"}\n```";
const LAST: &str = "```json\n{\"tool\":\"changes\",\"path\":\"src/lib.rs\",\"start\":400}\n```";
const SAME: &str = "```json\n{\"tool\":\"changes\",\"path\":\"local.yml\"}\n```";
const FOUND: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"- `src/lib.rs:2`: the sum is wrong.\\n- `src/gone.rs:9`: a caller is left.\"}\n```";
const NONE: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Nothing found.\"}\n```";

/// Reviews a repository: what the model was told, and what it is worth.
fn reviewed(root: &Path, replies: Vec<&'static str>) -> (Vec<String>, Review) {
    let before = files(&root.join("src"));
    let (endpoint, server) = model(replies);
    let mut task = task(&endpoint, root, "Review my changes");
    task.reach = Reach::of(Specialty::Review);
    let (_say, answers) = mpsc::channel();
    let mut found = None;
    run(task, &AtomicBool::new(false), &answers, |u| {
        if let Update::Verdict(verdict) = u {
            found = verdict.given;
        }
    });
    assert_eq!(files(&root.join("src")), before);
    let Some(Given::Review(review)) = found else {
        panic!("a review");
    };
    (server.join().unwrap(), review)
}

/// What a review is worth is what VYRON saw: the changes it was shown, and
/// the places it names that are there.
#[test]
fn a_review_is_worth_what_it_was_shown() {
    let Some(root) = repository("review-worth") else {
        return;
    };
    write(
        &root,
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
    );
    write(&root, "src/new.rs", "pub const TOKEN: u8 = 1;\n");
    write(&root, "keys.pem", "-----BEGIN PRIVATE KEY-----\nabcdef\n");
    let (told, review) = reviewed(&root, vec![ONE, SAME, FOUND]);
    assert!(
        told[0].contains("files: 3\\n- keys.pem (new)\\n- src/lib.rs (+1 -1)\\n- src/new.rs (new)"),
        "{}",
        told[0]
    );
    assert!(told[1].contains("-    a - b\\n+    a + b"), "{}", told[1]);
    assert!(told[2].contains("local.yml did not change"));
    let gone = Absent::File("src/gone.rs".into());
    let wanted = Review {
        files: 3,
        unread: vec!["keys.pem".into(), "src/new.rs".into()],
        places: 2,
        absent: vec![gone],
    };
    assert_eq!(review, wanted);
    assert!(!Given::Review(review).holds());

    // All of them in one answer; the lines of the private file are left out.
    let (told, review) = reviewed(&root, vec![ALL, NONE]);
    assert!(told[1].contains("+pub const TOKEN: u8 = 1;"));
    assert!(told[1].contains("(a private file: its lines are left out)"));
    assert!(!told[1].contains("abcdef"));
    assert_eq!(
        (review.files, review.unread.len(), review.places),
        (3, 0, 0)
    );
    assert!(Given::Review(review).holds());
    let _ = std::fs::remove_dir_all(root);
}

/// A long change comes in pages: the last one alone is not all of it.
#[test]
fn a_long_change_is_read_to_its_end() {
    let Some(root) = repository("review-long") else {
        return;
    };
    let line = |n: usize| format!("// {n} {}\n", "word ".repeat(20));
    let long: String = (0..500).map(line).collect();
    write(&root, "src/lib.rs", &long);
    let (told, review) = reviewed(&root, vec![LAST, ALL, NONE]);
    assert!(told[1].contains("// 499 word"));
    assert!(told[2].contains("Not shown here"), "{}", told[2]);
    assert_eq!(review.unread, ["src/lib.rs"]);
    let (told, review) = reviewed(&root, vec![ONE, LAST, NONE]);
    let next = "ask again with \\\"start\\\":";
    assert!(told[1].contains(next), "{}", told[1]);
    // The two pages do not touch: lines are missing in between.
    assert_eq!(review.unread, ["src/lib.rs"]);
    let _ = std::fs::remove_dir_all(root);
}

/// Nothing left to commit: the commits of the branch are reviewed.
#[test]
fn a_branch_is_reviewed_once_all_is_committed() {
    let Some(root) = repository("review-branch") else {
        return;
    };
    git(&root, &["branch", "-M", "main"]);
    let (told, _) = reviewed(&root, vec![NONE]);
    let nothing = "Nothing changed since the last commit. This branch has no commit of its own.";
    assert!(told[0].contains(nothing), "{}", told[0]);
    git(&root, &["checkout", "-q", "-b", "sum"]);
    write(&root, "src/lib.rs", "pub fn add() {}\n");
    git(&root, &["commit", "-q", "-am", "second"]);
    const BRANCH: &str =
        "```json\n{\"tool\":\"changes\",\"path\":\"src/lib.rs\",\"branch\":true}\n```";
    let (told, review) = reviewed(&root, vec![BRANCH, NONE]);
    assert!(told[0].contains("Changed by the commits of this branch, files: 1"));
    assert!(told[1].contains("+pub fn add() {}"));
    assert_eq!((review.files, review.unread.len()), (1, 0));
    let _ = std::fs::remove_dir_all(root);
}

pub(super) const RUN: &str = if cfg!(windows) {
    "```json\n{\"tool\":\"run_tests\",\"command\":\"type tests\\\\said.txt\"}\n```"
} else {
    "```json\n{\"tool\":\"run_tests\",\"command\":\"cat tests/said.txt\"}\n```"
};
const MORE: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"tests/said.txt\",\"content\":\"test adds ... ok\\ntest limits ... ok\\ntest errors ... FAILED\\n\"}\n```";
const MADE: &str =
    "```json\n{\"tool\":\"write_file\",\"path\":\"tests/more.txt\",\"content\":\"more\\n\"}\n```";
const GOOD: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"tests/said.txt\",\"content\":\"test adds ... ok\\ntest limits ... ok\\n\"}\n```";
const CODE: &str = "```json\n{\"tool\":\"run\",\"command\":\"echo mine > src/lib.rs\"}\n```";
const LINKED: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"tests/../src/tests.txt.rs\",\"content\":\"mine\"}\n```";

fn tester(name: &str, replies: Vec<&'static str>) -> (Seen, NewTests) {
    let root = prepared(name);
    write(&root, "tests/said.txt", "test adds ... ok\n");
    let before = files(&root);
    let seen = done(&root, &before, replies, Approval::Always, |task| {
        task.reach = Reach::of(Specialty::Tests);
    });
    let Given::Tests(tests) = given(&seen).clone() else {
        panic!("tests");
    };
    let _ = std::fs::remove_dir_all(root);
    (seen, tests)
}

/// Yes to all: it writes tests, and no other file goes back to the project,
/// not even one a command changed in the copy.
#[test]
fn one_that_writes_tests_writes_nothing_else() {
    let mut tries = TRIES[..10].to_vec();
    tries.extend([LINKED, CODE, MORE, NONE]);
    let (seen, _) = tester("tester-tries", tries);
    let went = went(&seen);
    assert!(went[1..8].iter().all(|well| !well), "{went:?}");
    assert!(!went[10], "a folder of tests in the path is no way out");
    assert!(went[11] && went[12], "{went:?}");
    assert_eq!(paths(&seen.changes), ["tests/said.txt"]);
    let outside = seen.back.as_ref().map(|back: &Back| back.outside.clone());
    let outside = outside.unwrap();
    for file in ["ran.txt", "src/lib.rs", "tested.txt"] {
        assert!(outside.iter().any(|path| path == file), "{outside:?}");
    }
    assert!(seen.model[0].contains("Your work here is to write tests"));
    assert!(seen.model[2].contains("You only write tests here"));
}

/// The new tests are those VYRON saw run, told from those of before.
#[test]
fn the_new_tests_are_counted_by_the_editor() {
    let (_, tests) = tester("tester-counts", vec![RUN, MORE, RUN, NONE]);
    let wanted = NewTests {
        passed: vec!["limits".into()],
        failed: vec!["errors".into()],
        unknown: Vec::new(),
    };
    assert_eq!(tests, wanted);
    assert!(!Given::Tests(tests).holds());

    // A file of tests it made is its work; one that was there is told.
    let changed = |seen: &Seen| {
        let mut told = seen.told.iter();
        told.any(|update| match update {
            Update::Verdict(verdict) => {
                let mut left = verdict.unchecked.iter();
                left.any(|what| {
                    matches!(what, Unchecked::TestsChanged(_) | Unchecked::TestsAdded(_))
                })
            }
            _ => false,
        })
    };
    let (seen, _) = tester("tester-changed", vec![RUN, GOOD, RUN, NONE]);
    assert!(changed(&seen));
    let (seen, _) = tester("tester-made", vec![RUN, MADE, RUN, NONE]);
    assert_eq!(paths(&seen.changes), ["tests/more.txt"]);
    assert!(!changed(&seen));

    // Never run after they were written, or never before: nothing is known.
    let (_, tests) = tester("tester-late", vec![RUN, MORE, NONE]);
    assert_eq!(tests, NewTests::default());
    let (_, tests) = tester("tester-early", vec![MORE, RUN, NONE]);
    assert_eq!((tests.passed.len(), tests.unknown.len()), (0, 1));
    assert!(!Given::Tests(tests).holds());
}

/// Without a copy, it proposes: a command would change the project itself.
#[test]
fn without_a_copy_the_tests_are_proposed() {
    let root = prepared("tester-no-copy");
    write(&root, "tests/said.txt", "test adds ... ok\n");
    let before = files(&root);
    let seen = done(
        &root,
        &before,
        vec![CODE, MORE, NONE],
        Approval::Always,
        |task| {
            task.copy = None;
            task.reach = Reach::of(Specialty::Tests);
        },
    );
    assert_eq!(went(&seen), [false, true]);
    assert_eq!(paths(&seen.changes), ["tests/said.txt"]);
    assert!(seen.changes[0].proposed.is_some());
    let _ = std::fs::remove_dir_all(root);
}

const SHOP: &str = "import cart\n\ndef pay(name):\n    db.execute(\"SELECT * FROM c WHERE n = '%s'\" % name)\n    return cart.total()\n";

/// A small shop, with a weakness the scanner sees and one private file.
fn shop(name: &str) -> PathBuf {
    let root = project(name);
    write(&root, "shop.py", SHOP);
    write(&root, "cart.py", "def total():\n    return 0\n");
    write(&root, "tests/test_shop.py", SHOP);
    root
}

/// What this agent gives back, with these replies, and what the model read.
fn answered(root: &Path, who: Specialty, replies: Vec<&'static str>) -> (Vec<String>, Given) {
    let before = files(root);
    let (endpoint, server) = model(replies);
    let mut task = task(&endpoint, root, "Do your work");
    task.reach = Reach::of(who);
    let (_say, answers) = mpsc::channel();
    let mut found = None;
    run(task, &AtomicBool::new(false), &answers, |u| {
        if let Update::Verdict(verdict) = u {
            found = verdict.given;
        }
    });
    assert_eq!(files(root), before);
    (server.join().unwrap(), found.expect("what it gives back"))
}

/// The scanner of VYRON says where to look, and VYRON says which alert was
/// left without an answer.
#[test]
fn each_alert_needs_its_answer() {
    let root = shop("alerts");
    write(&root, ".env", "API_KEY=sk-live-notreal0123456789abcdef\n");
    const SCAN: &str = "```json\n{\"tool\":\"scan\",\"path\":\"tests\"}\n```";
    const REAL: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"- `shop.py:4` is real: the name comes from the page. Use a parameter.\"}\n```";
    let (told, given) = answered(&root, Specialty::Security, vec![SCAN, NONE]);
    assert!(told[0].contains("The alerts of the scanner."));
    assert!(
        told[0].contains("- shop.py:4 [high] sql_injection, CWE-89: "),
        "{}",
        told[0]
    );
    assert!(!told[0].contains("notreal"), "a private file is not shown");
    assert!(told[0].contains("in tests, and left out"));
    assert!(told[1].contains("others are in tests"), "{}", told[1]);
    let Given::Alerts(alerts) = &given else {
        panic!("{given:?}");
    };
    assert!(alerts.asked >= 1);
    assert_eq!(alerts.unanswered.len(), alerts.asked);
    assert!(!given.holds());
    std::fs::remove_file(root.join(".env")).unwrap();
    let (_, given) = answered(&root, Specialty::Security, vec![REAL]);
    let whole = Alerts {
        asked: 1,
        places: 1,
        ..Alerts::default()
    };
    assert_eq!(given, Given::Alerts(whole));
    assert!(given.holds());
    let _ = std::fs::remove_dir_all(root);
}

/// A plan names files that are there, or says they are new, and its agent
/// looked at what uses each.
#[test]
fn a_plan_looks_at_what_it_would_change() {
    let root = shop("plan");
    const LOOK: &str = "```json\n{\"tool\":\"graph\",\"path\":\"cart.py\"}\n```";
    const DRAWN: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"1. `cart.py:1`: the total.\\n2. `shop.py:3`: its user.\\n3. `src/tax.py` (new).\\n4. `src/gone.py`.\"}\n```";
    let (told, given) = answered(&root, Specialty::Architect, vec![LOOK, DRAWN]);
    assert!(told[0].contains("The shape of the project. "));
    assert!(
        told[1].contains("2 file(s) use it: shop.py, tests"),
        "{}",
        told[1]
    );
    let wanted = Plan {
        files: 2,
        unseen: vec!["shop.py".into()],
        new: vec!["src/tax.py".into()],
        places: 4,
        absent: vec![Absent::File("src/gone.py".into())],
    };
    assert_eq!(given, Given::Plan(wanted));
    assert!(!given.holds());
    let _ = std::fs::remove_dir_all(root);
}

/// What its work misses is told to the agent while it may still put it right,
/// once; and what it had found is not lost for a short answer.
#[test]
fn what_is_missing_is_told_to_the_agent_first() {
    const VAGUE: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Change the cart, then its user, and look at what else needs the total.\"}\n```";
    const LOOK: &str = "```json\n{\"tool\":\"graph\",\"path\":\"cart.py\"}\n```";
    const RIGHT: &str =
        "```json\n{\"tool\":\"finish\",\"summary\":\"1. `cart.py:1`: the total.\"}\n```";
    const SHORT: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";
    let root = shop("sent-back");
    let ended = |replies: Vec<&'static str>, steps: usize| {
        let (endpoint, server) = model_told(replies);
        let mut task = task(&endpoint, &root, "Add a tax");
        task.reach = Reach::of(Specialty::Architect);
        task.budget = Budget::steps(steps);
        let (_say, answers) = mpsc::channel();
        let (mut said, mut given) = (None, None);
        run(task, &AtomicBool::new(false), &answers, |u| match u {
            Update::Verdict(verdict) => given = verdict.given,
            Update::End(Outcome::Done(text), _) => said = Some(text),
            _ => {}
        });
        (server.join().unwrap(), said.unwrap(), given.unwrap())
    };
    let back = "this is missing:\\nIt names no file of code by its place";
    let (told, said, given) = ended(vec![VAGUE, LOOK, RIGHT], 9);
    assert!(told[1].contains(back), "{}", told[1]);
    assert_eq!(said, "1. `cart.py:1`: the total.");
    assert!(given.holds(), "{given:?}");
    // Once only.
    let (told, said, given) = ended(vec![VAGUE, SHORT], 9);
    assert_eq!(told.len(), 2);
    assert!(
        said.starts_with("Change the cart") && said.ends_with("Done."),
        "{said}"
    );
    assert!(!given.holds());
    // Nothing is left to put it right with.
    let (told, _, _) = ended(vec![VAGUE], 2);
    assert_eq!(told.len(), 1);
    let _ = std::fs::remove_dir_all(root);
}

const SAID_BAD: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"tests/said.txt\",\"content\":\"test adds ... FAILED\\n\"}\n```";
const SAID_GOOD: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"tests/said.txt\",\"content\":\"test adds ... ok\\n\"}\n```";
const FIX: &str =
    "```json\n{\"tool\":\"write_file\",\"path\":\"src/lib.rs\",\"content\":\"fixed\"}\n```";

/// What a mission of an agent that acts gives back.
fn acted(name: &str, who: Specialty, replies: Vec<&'static str>) -> (Verdict, Vec<String>) {
    let root = prepared(name);
    write(&root, "tests/said.txt", "test adds ... ok\n");
    let before = files(&root);
    let seen = done(&root, &before, replies, Approval::Always, |task| {
        task.reach = Reach::of(who);
    });
    let mut told = seen.told.iter();
    let verdict = told.find_map(|update| match update {
        Update::Verdict(verdict) => Some(verdict.clone()),
        _ => None,
    });
    let _ = std::fs::remove_dir_all(root);
    (*verdict.unwrap(), seen.model)
}

/// One that repairs saw the test fail, and pass once the code had changed.
#[test]
fn one_that_repairs_saw_it_fail() {
    let debug = Specialty::Debug;
    let repair = |fixed: &[&str]| {
        Some(Given::Repair(Repair {
            fixed: fixed.iter().map(|n| (*n).to_owned()).collect(),
            failing: Vec::new(),
        }))
    };
    let replies = vec![SAID_BAD, RUN, FIX, SAID_GOOD, RUN, NONE];
    let (verdict, told) = acted("debug-whole", debug, replies);
    assert!(told[0].contains("The tests of the project. "));
    assert!(told[0].contains("Your work here is to find why"));
    assert_eq!(
        (verdict.proof, verdict.given.clone()),
        (Proof::Passed, repair(&["adds"]))
    );
    assert_eq!(verdict.holds(), Some(true));
    // It passes from the start: the mission saw nothing fail.
    let (verdict, _) = acted("debug-blind", debug, vec![FIX, RUN, NONE]);
    assert_eq!(
        (verdict.proof, verdict.given.clone()),
        (Proof::Passed, repair(&[]))
    );
    assert_eq!(verdict.holds(), Some(false));
    // The test was made to pass, and the code is the same.
    let (verdict, _) = acted(
        "debug-test",
        debug,
        vec![SAID_BAD, RUN, SAID_GOOD, RUN, NONE],
    );
    assert_eq!(verdict.given, repair(&[]));
    assert_eq!(verdict.holds(), Some(false));
}

/// One that writes the code brings a new test with it.
#[test]
fn one_that_develops_brings_a_test() {
    let develops = Specialty::Developer;
    let (verdict, told) = acted("develops", develops, vec![RUN, FIX, GOOD, RUN, NONE]);
    assert!(told[0].contains("with the tests that hold it"));
    assert_eq!(verdict.holds(), Some(true));
    let (verdict, _) = acted("develops-alone", develops, vec![RUN, FIX, RUN, NONE]);
    assert_eq!(verdict.proof, Proof::Passed);
    assert_eq!(verdict.holds(), Some(false));
    let (verdict, _) = acted(
        "general-alone",
        Specialty::General,
        vec![RUN, FIX, RUN, NONE],
    );
    assert_eq!((verdict.given.clone(), verdict.holds()), (None, Some(true)));
}
