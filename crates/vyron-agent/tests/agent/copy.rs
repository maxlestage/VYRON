//! A mission that works in a copy of the project: the project stays as it
//! is, to the byte, until the person accepts what is brought back.

use super::levels::files;
use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use vyron_agent::aside::{Back, Problem, Store};

/// What a mission in a copy told.
pub(super) struct Seen {
    pub(super) told: Vec<Update>,
    pub(super) back: Option<Back>,
    pub(super) changes: Vec<Change>,
    pub(super) outcome: Outcome,
    pub(super) model: Vec<String>,
}

/// The place of the copies, beside the project.
fn place(root: &Path) -> PathBuf {
    root.with_extension("work")
}

/// Does the mission, `answer` given to every question. The project is looked
/// at each time something is told: it must be `before`, always.
pub(super) fn done(
    root: &Path,
    before: &BTreeMap<String, String>,
    replies: Vec<&'static str>,
    answer: Approval,
    change: impl FnOnce(&mut Task),
) -> Seen {
    let (endpoint, server) = model(replies);
    let mut task = task(&endpoint, root, "Fix the sum");
    task.budget = Budget::steps(20);
    task.copy = Some(Store {
        folder: place(root),
        away: None,
    });
    change(&mut task);
    let (say, answers) = mpsc::channel();
    let mut seen = Seen {
        told: Vec::new(),
        back: None,
        changes: Vec::new(),
        outcome: Outcome::Stopped,
        model: Vec::new(),
    };
    run(task, &AtomicBool::new(false), &answers, |u| {
        assert_eq!(&files(root), before, "after {u:?}");
        match u {
            Update::Approve { .. }
            | Update::ApproveFile(_)
            | Update::ApproveRead(_)
            | Update::ApproveTouch { .. } => {
                say.send(answer).unwrap();
                seen.told.push(u);
            }
            // At a limit, the person ends it there.
            Update::Reached(_) => say.send(Approval::Refused).unwrap(),
            Update::Back(back) => seen.back = Some(*back),
            Update::End(outcome, changes) => {
                seen.outcome = outcome;
                seen.changes = changes;
            }
            u => seen.told.push(u),
        }
    });
    seen.model = server.join().unwrap();
    // The copy is gone with the mission.
    let kept = std::fs::read_dir(place(root)).map_or(0, |inside| {
        inside
            .filter(|e| e.as_ref().unwrap().path().is_dir())
            .count()
    });
    assert_eq!(kept, 0);
    seen
}

pub(super) fn paths(changes: &[Change]) -> Vec<&str> {
    changes.iter().map(|c| c.path.as_str()).collect()
}

const FIX: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```";
const NEW: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"src/deep/twice.rs\",\"content\":\"pub fn twice() {}\\n\"}\n```";
const DELETE: &str = "```json\n{\"tool\":\"delete_file\",\"path\":\"old.txt\"}\n```";
const INSTALL: &str = "```json\n{\"tool\":\"run\",\"command\":\"mkdir node_modules && echo one > node_modules/dep.txt\"}\n```";
const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Fixed.\"}\n```";
/// Tests that pass only with the packages installed and the sum fixed.
const TEST: &str = if cfg!(windows) {
    "```json\n{\"tool\":\"run_tests\",\"command\":\"findstr one node_modules\\\\dep.txt && findstr + src\\\\lib.rs && echo test adds ... ok\"}\n```"
} else {
    "```json\n{\"tool\":\"run_tests\",\"command\":\"grep one node_modules/dep.txt && grep 'a + b' src/lib.rs && echo test adds ... ok\"}\n```"
};

/// A project with old packages installed, a private file and one to delete.
fn prepared(name: &str) -> PathBuf {
    let root = project(name);
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    for (path, text) in [
        (".gitignore", "node_modules/\n"),
        ("node_modules/old.txt", "zero"),
        ("old.txt", "old"),
        (".env", "COLOR=blue\n"),
    ] {
        std::fs::write(root.join(path), text).unwrap();
    }
    root
}

fn clean(root: PathBuf) {
    let _ = std::fs::remove_dir_all(place(&root));
    let _ = std::fs::remove_dir_all(store(&root));
    let _ = std::fs::remove_dir_all(root);
}

/// The whole of it: several files, packages installed, tests run, and not a
/// byte of the project changed before the person agrees.
#[test]
fn a_mission_in_a_copy_leaves_the_project_as_it_is() {
    let root = prepared("copy-whole");
    let before = files(&root);
    let replies = vec![FIX, NEW, DELETE, INSTALL, TEST, END];
    let seen = done(&root, &before, replies, Approval::Once, |_| {});
    assert!(matches!(&seen.outcome, Outcome::Done(s) if s == "Fixed."));
    let results = seen.told.iter().filter_map(|u| match u {
        Update::Result(ok, text) => Some((*ok, text.as_str())),
        _ => None,
    });
    for (ok, text) in results {
        assert!(ok, "{text}");
    }
    let tested = seen.told.iter().find_map(|u| match u {
        Update::Tested(run) => Some(run.results.len()),
        _ => None,
    });
    assert_eq!(tested, Some(1));
    // Each command was asked about, and nothing is said of copies: there is
    // nothing to lose.
    let asked = seen.told.iter().filter_map(|u| match u {
        Update::Approve { copies, .. } => Some(copies.clone()),
        _ => None,
    });
    let asked: Vec<Copying> = asked.collect();
    assert_eq!(asked, [Copying::Aside, Copying::Aside]);
    // The window is not told that the project changed.
    assert!(!seen.told.iter().any(|u| matches!(u, Update::Changed(_))));
    let made = seen.told.iter().filter_map(|u| match u {
        Update::InCopy(path) => Some(path.as_str()),
        _ => None,
    });
    let made: Vec<&str> = made.collect();
    assert_eq!(made, ["src/lib.rs", "src/deep/twice.rs", "old.txt"]);
    // What comes back is proposed; the packages stay behind, and it is said.
    assert_eq!(
        paths(&seen.changes),
        ["old.txt", "src/deep/twice.rs", "src/lib.rs"]
    );
    assert!(seen.changes.iter().all(|c| c.proposed.is_some()));
    let back = seen.back.unwrap();
    let stayed: Vec<&str> = back.left.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(stayed, ["node_modules"]);
    assert_eq!(
        (back.problem, back.outside, back.meanwhile),
        (None, vec![], vec![])
    );
    // The model knows where it works.
    assert!(seen.model[0].contains("You work in a copy of the project"));

    // Accepted, it is in the project; nothing else is.
    let keeper = Keeper::new(store(&root), &root, "Fix the sum");
    for change in &seen.changes {
        let hunks = [true; 4];
        write_proposal(&root, change, &hunks, &keeper, false).unwrap();
    }
    let mut wanted = before;
    wanted.remove("old.txt");
    wanted.insert("src/deep/twice.rs".into(), "pub fn twice() {}".into());
    let fixed = "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}";
    wanted.insert("src/lib.rs".into(), fixed.into());
    assert_eq!(files(&root), wanted);
    clean(root);
}

/// Stopped by its limit, or failed: what was done is still shown.
#[test]
fn a_mission_ended_early_shows_what_it_did() {
    let root = prepared("copy-early");
    let before = files(&root);
    let seen = done(&root, &before, vec![FIX], Approval::Refused, |task| {
        task.budget = Budget::steps(1);
    });
    assert_eq!(seen.outcome, Outcome::Reached(Limit::Steps));
    assert_eq!(paths(&seen.changes), ["src/lib.rs"]);
    clean(root);
}

/// What a command changes out of the folders of the mission is told, and
/// does not come back.
#[test]
fn what_is_out_of_the_folders_stays_in_the_copy() {
    let root = prepared("copy-folders");
    let before = files(&root);
    let run = "```json\n{\"tool\":\"run\",\"command\":\"echo mine > notes.txt && echo mine > src/made.txt\"}\n```";
    let replies = vec![FIX, DELETE, run, END];
    let seen = done(&root, &before, replies, Approval::Once, |task| {
        task.reach.folders = vec!["src".into()];
    });
    assert_eq!(paths(&seen.changes), ["src/lib.rs", "src/made.txt"]);
    assert_eq!(seen.back.unwrap().outside, ["notes.txt"]);
    clean(root);
}

/// A private file stays out of the copy: the model is told that it exists,
/// nobody is asked for it, and none is made in its place.
#[test]
fn a_private_file_is_not_in_the_copy() {
    let root = prepared("copy-private");
    let before = files(&root);
    let read = "```json\n{\"tool\":\"read_file\",\"path\":\".env\"}\n```";
    let write =
        "```json\n{\"tool\":\"write_file\",\"path\":\".env\",\"content\":\"COLOR=red\"}\n```";
    let replies = vec![read, write, END];
    let seen = done(&root, &before, replies, Approval::Once, |_| {});
    let results = seen.told.iter().filter_map(|u| match u {
        Update::Result(ok, text) => Some((*ok, text.contains("but not in this copy"))),
        _ => None,
    });
    let results: Vec<_> = results.collect();
    assert_eq!(results, [(false, true), (false, true)]);
    assert!(
        !seen
            .told
            .iter()
            .any(|u| matches!(u, Update::ApproveRead(_) | Update::ApproveTouch { .. }))
    );
    assert_eq!(paths(&seen.changes), [""; 0]);
    clean(root);
}

/// The person changes the same file meanwhile: theirs stays.
#[test]
fn a_file_changed_meanwhile_stays_as_the_person_left_it() {
    let root = prepared("copy-clash");
    let (endpoint, server) = model(vec![FIX, END]);
    let mut task = task(&endpoint, &root, "Fix the sum");
    task.copy = Some(Store {
        folder: place(&root),
        away: None,
    });
    let (mut back, mut changes) = (None, None);
    let (_say, answers) = mpsc::channel();
    run(task, &AtomicBool::new(false), &answers, |u| match u {
        Update::InCopy(_) => std::fs::write(root.join("src/lib.rs"), "mine").unwrap(),
        Update::Back(b) => back = Some(b),
        Update::End(_, c) => changes = Some(c),
        _ => {}
    });
    server.join().unwrap();
    assert_eq!(back.unwrap().clashes, ["src/lib.rs"]);
    assert_eq!(changes.unwrap(), []);
    assert_eq!(std::fs::read(root.join("src/lib.rs")).unwrap(), b"mine");
    clean(root);
}

/// Without a copy nothing starts: the project is never used in its place.
#[test]
fn without_a_copy_nothing_starts() {
    let root = prepared("copy-none");
    let before = files(&root);
    let seen = done(&root, &before, vec![], Approval::Once, |task| {
        // A copy inside of the project would copy itself.
        task.copy.as_mut().unwrap().folder = root.join("work");
    });
    assert!(
        matches!(seen.outcome, Outcome::NoCopy(_)),
        "{:?}",
        seen.outcome
    );
    assert!(!matches!(seen.outcome, Outcome::NoCopy(Problem::Cancelled)));
    // Stopped before it is made: stopped, that is all.
    let (endpoint, server) = model(vec![]);
    let mut task = task(&endpoint, &root, "Fix the sum");
    task.copy = Some(Store {
        folder: place(&root),
        away: None,
    });
    let stop = AtomicBool::new(false);
    stop.store(true, Ordering::Relaxed);
    let mut outcome = None;
    run(task, &stop, &mpsc::channel().1, |u| {
        if let Update::End(o, _) = u {
            outcome = Some(o);
        }
    });
    assert_eq!(outcome, Some(Outcome::Stopped));
    server.join().unwrap();
    clean(root);
}

/// A mission that only proposes changes nothing: it needs no copy.
#[test]
fn only_a_mission_that_acts_makes_a_copy() {
    let root = prepared("copy-level");
    let before = files(&root);
    let seen = done(&root, &before, vec![FIX, END], Approval::Once, |task| {
        task.reach = Reach::at(Autonomy::Propose);
    });
    assert!(!seen.told.iter().any(|u| matches!(u, Update::Copied(..))));
    assert_eq!(paths(&seen.changes), ["src/lib.rs"]);
    clean(root);
}
