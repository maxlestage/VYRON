//! The agents that have one work: the one that reviews, and the one that
//! writes tests. Each tries to get out of it, the person says yes to
//! everything, and VYRON says what its work is worth.

use super::commands::{git, repository, write};
use super::copy::{Seen, done, paths};
use super::levels::{TRIES, files, prepared};
use super::*;
use vyron_agent::Specialty;
use vyron_agent::aside::Back;
use vyron_agent::cited::Absent;
use vyron_agent::verdict::{Given, NewTests, Review, Unchecked};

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

/// The highest level chosen, a copy to work in, and yes to all: a reviewer
/// changes nothing and runs nothing.
#[test]
fn a_reviewer_only_reads() {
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

const RUN: &str = if cfg!(windows) {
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
                left.any(|what| matches!(what, Unchecked::TestsChanged(_)))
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
