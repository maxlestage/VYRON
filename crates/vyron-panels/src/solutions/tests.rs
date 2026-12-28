//! What the person reads of two solutions, and what each button asks.

use super::*;
use crate::changes::{Kept, proposals};
use crate::stage::{Folder, Stage};
use std::path::Path;
use vyron_agent::solutions::Tests;
use vyron_agent::verdict::Verdict;
use vyron_agent::{Change, Proposed};
use vyron_core::i18n::{EN, ES, FR};
use vyron_panel::fake::Fake;
use vyron_understand::test_radar::{Run, TestResult};

/// The answer of a mission that proposes these files, each of `lines` lines.
fn mission(root: &Path, solution: Option<u64>, files: &[(&str, usize)]) -> Turn {
    let changes = files.iter().map(|(path, lines)| Change {
        path: (*path).into(),
        proposed: Some(Proposed::Bytes("line\n".repeat(*lines).into_bytes())),
        ..Change::default()
    });
    let (mut run, _) = crate::agent::tests::task(root);
    run.files = proposals(root, changes.collect(), Kept::Nothing);
    run.outcome = Some(vyron_agent::Outcome::Stopped);
    run.spent.time = Duration::from_secs(75);
    run.verdict = Some(Verdict {
        proof: Proof::Missing,
        looked: 1,
        secrets: Vec::new(),
        sensitive: Vec::new(),
        unchecked: Vec::new(),
        given: None,
    });
    let mut turn = Turn::new(Role::Assistant, String::new(), None);
    turn.model = "tiny".into();
    turn.usage = Some((1_000_000, 0, false));
    turn.run = Some(Box::new(run));
    turn.solution = solution;
    turn
}

fn asked(text: &str) -> Turn {
    Turn::new(Role::User, text.into(), None)
}

fn ran(failed: &[&str]) -> Run {
    let names = ["adds", "takes"];
    let results = names.iter().map(|name| TestResult {
        name: (*name).into(),
        outcome: if failed.contains(name) {
            Outcome::Failed
        } else {
            Outcome::Passed
        },
        suite: String::new(),
        ms: None,
        message: if failed.contains(name) {
            "left: 1, right: 5".into()
        } else {
            String::new()
        },
        shots: Vec::new(),
    });
    Run {
        exit: Some(i32::from(!failed.is_empty())),
        results: results.collect(),
        ..Run::default()
    }
}

fn tried(failed: &[&str], health: i32) -> Result<Tried, Trouble> {
    Ok(Tried {
        tests: Some(Tests {
            run: ran(failed),
            late: false,
            passed: failed.is_empty(),
            broken: failed.iter().map(|name| (*name).to_owned()).collect(),
            still: 0,
        }),
        health,
        worse: Vec::new(),
    })
}

struct Shown {
    turns: Vec<Turn>,
    state: Comparison,
    may: May,
    asked: Vec<Asked>,
}

fn stage(turns: Vec<Turn>, state: Comparison, may: May) -> Stage<Shown> {
    let shown = Shown {
        turns,
        state,
        may,
        asked: Vec::new(),
    };
    Stage::with(Fake::default(), shown, |ui, v, _, t, colors| {
        ui.set_max_width(560.0);
        if let Some(pair) = pair(&v.turns) {
            let price = Price {
                input: 3.0,
                output: 5.0,
            };
            let both = (pair, [Some(price), None]);
            let asked = show(ui, &v.turns, both, &mut v.state, v.may, t, colors);
            v.asked.extend(asked);
        }
        false
    })
}

const MAY: May = May {
    act: true,
    run: true,
};

fn command() -> Comparison {
    Comparison::new(1, Some("cargo test".into()), true)
}

fn two(root: &Path) -> Vec<Turn> {
    vec![
        asked("Fix it"),
        mission(root, Some(1), &[("a.rs", 2)]),
        asked("Fix it"),
        mission(root, Some(1), &[("a.rs", 3), ("b.rs", 4)]),
    ]
}

#[test]
fn both_are_told_side_by_side_before_and_after_the_tests() {
    let folder = Folder::with(&[]);
    let mut shown = stage(two(&folder.0), command(), MAY);
    shown.assert_shows(&[
        "Two solutions",
        "Solution 1",
        "Solution 2",
        "+2 −0",
        "+7 −0",
        "not proved",
        "3.00 $",
        "1,000,000 tokens",
        "behind a wall",
        "cargo test",
    ]);
    shown.assert_hides(&["Health", "breaks"]);
    shown.click("Run the tests on both");
    assert_eq!(shown.view().asked, [Asked::Try]);

    let view = shown.view();
    let ticked = ticked(&view.turns, [1, 3]);
    let both = [tried(&[], 0), tried(&["adds"], -20)];
    view.state.tried = Some((both, ticked));
    shown.draw();
    shown.assert_shows(&[
        "2 pass",
        "1 fail",
        "unchanged",
        "−20 points",
        "Solution 2 breaks: adds",
    ]);
    shown.assert_hides(&["Solution 1 breaks", "Run the tests", "right: 5", "Proof"]);
    shown.click("What the tests of solution 2 say");
    shown.assert_shows(&["adds\nleft: 1, right: 5"]);
    shown.click("Keep solution 1");
    let kept = Asked::Keep { kept: 1, other: 3 };
    assert_eq!(shown.view().asked.last(), Some(&kept));
}

/// Another piece ticked is another solution: what the tests said is old.
#[test]
fn what_was_tried_goes_with_the_pieces_it_was() {
    let folder = Folder::with(&[]);
    let turns = two(&folder.0);
    let mut state = command();
    let mut old = ticked(&turns, [1, 3]);
    old[1][0].1[0] = false;
    state.tried = Some(([tried(&[], 0), tried(&[], 0)], old));
    let shown = stage(turns, state, MAY);
    shown.assert_shows(&["Run the tests on both"]);
    shown.assert_hides(&["2 pass"]);
}

#[test]
fn what_could_not_be_tried_says_why() {
    let folder = Folder::with(&[]);
    let turns = two(&folder.0);
    let mut state = command();
    let moved = Trouble::Moved("a.rs".into());
    let not_run = Trouble::NotRun("no shell".into());
    state.tried = Some(([Err(moved), Err(not_run)], ticked(&turns, [1, 3])));
    stage(turns, state, MAY).assert_shows(&[
        "Solution 1 could not be tried: a.rs changed in the project since.",
        "The tests of solution 2 did not start: no shell",
    ]);
}

/// A folder not trusted runs nothing, and a wall that is not there is said.
#[test]
fn a_folder_not_trusted_runs_no_test() {
    let folder = Folder::with(&[]);
    let held = May { run: false, ..MAY };
    let state = Comparison::new(1, Some("cargo test".into()), false);
    let mut shown = stage(two(&folder.0), state, held);
    shown.assert_shows(&["This system has no wall", "This folder is not trusted"]);
    shown.click("Run the tests on both");
    assert!(shown.view().asked.is_empty());
    // Reading them runs nothing.
    let mut shown = stage(two(&folder.0), Comparison::new(1, None, false), held);
    shown.click("Compare the health of the project");
    assert_eq!(shown.view().asked, [Asked::Try]);
}

#[test]
fn only_two_solutions_that_wait_are_compared() {
    let folder = Folder::with(&[]);
    let root = &folder.0;
    let file = [("a.rs", 1)];
    let first = || mission(root, Some(1), &file);
    let nothing = || mission(root, Some(1), &[]);
    // One alone asks for another, until something else is said.
    let mut turns = vec![asked("Fix it"), mission(root, None, &file)];
    assert_eq!((alone(&turns), pair(&turns)), (Some(1), None));
    turns.push(asked("Why?"));
    turns.push(Turn::new(Role::Assistant, "Because.".into(), None));
    assert_eq!((alone(&turns), pair(&turns)), (None, None));
    // The other came to nothing: a third one can be asked.
    let turns = vec![asked("Fix it"), first(), asked("Fix it"), nothing()];
    assert_eq!((alone(&turns), pair(&turns)), (Some(1), None));
    // Those of two missions are not of the same one.
    let turns = vec![first(), mission(root, Some(2), &file)];
    assert_eq!((alone(&turns), pair(&turns)), (Some(1), None));
    // Refused, or written, a solution does not wait.
    let mut turns = two(root);
    assert_eq!((alone(&turns), pair(&turns)), (None, Some([1, 3])));
    turns[3].run.as_deref_mut().unwrap().refuse_all();
    assert_eq!((alone(&turns), pair(&turns)), (Some(1), None));
    assert!(!is_written(&turns[1]) && !is_written(&turns[3]));
}

/// The three languages say each thing in its own words.
#[test]
fn a_number_has_its_place_in_every_language() {
    for t in [&EN, &FR, &ES] {
        for (text, holes) in [
            (t.so_moved, 2),
            (t.so_not_written, 3),
            (t.so_not_run, 2),
            (t.so_breaks, 2),
            (t.so_adds, 2),
            (t.so_still, 2),
            (t.so_said, 1),
            (t.so_keep, 1),
        ] {
            assert_eq!(text.matches("{}").count(), holes, "{text}");
        }
    }
}
