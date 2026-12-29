//! What the person reads of what is proved.

use super::*;
use crate::changes::{Kept, proposals};
use crate::stage::Stage;
use vyron_agent::cited::Absent;
use vyron_agent::speed::Times;
use vyron_agent::verdict::{Alerts, Documents, NewTests, Plan, Repair, Review};
use vyron_agent::{Change, Proposed};
use vyron_core::i18n::{EN, ES, FR};
use vyron_panel::fake::Fake;
use vyron_security::secrets::What;

fn verdict(proof: Proof) -> Verdict {
    Verdict {
        proof,
        looked: 2,
        secrets: Vec::new(),
        sensitive: Vec::new(),
        unchecked: Vec::new(),
        given: None,
    }
}

fn secret(file: &str, line: usize, sure: bool) -> Secret {
    Secret {
        what: What::PasswordInClear,
        service: "",
        file: file.into(),
        line,
        column: 0,
        preview: "aB3d…".into(),
        mark: line as u64,
        in_git: true,
        sure,
        in_test: false,
    }
}

type Shown = (Verdict, bool, Vec<FileChange>);

fn stage(verdict: Verdict, done: bool, files: Vec<FileChange>) -> Stage<Shown> {
    let shown = (verdict, done, files);
    Stage::with(
        Fake::default(),
        shown,
        |ui, (v, done, files), _, t, colors| {
            show(ui, v, *done, files, t, colors);
            false
        },
    )
}

#[test]
fn only_what_the_tests_prove_is_told_as_proved() {
    let proofs = [
        (Proof::Passed, "Done · proved by the tests"),
        (Proof::Failing, "Done · some tests fail"),
        (Proof::Broken, "Done · not proved: the tests did not get"),
        (
            Proof::Older,
            "Done · not proved: files changed after the tests",
        ),
        (Proof::Missing, "Done · not proved: VYRON saw no test run"),
    ];
    let colors = Fake::colors();
    for (proof, says) in proofs {
        let shown = stage(verdict(proof), true, Vec::new());
        shown.assert_shows(&[says, "No secret added (files looked into: 2)"]);
        shown.assert_hides(&["Not checked", "To read first"]);
        // A success has its sign and its colour; nothing else has them.
        let success = (icons::CHECK, colors.success);
        assert_eq!(
            look(&verdict(proof), true, &colors) == success,
            proof == Proof::Passed
        );
        assert_ne!(
            look(&verdict(proof), false, &colors),
            success,
            "stopped before its end"
        );
        // The three languages tell the proofs apart.
        for t in [&EN, &FR, &ES] {
            let same = |p: &(Proof, &str)| {
                title(&verdict(p.0), true, t) == title(&verdict(proof), true, t)
            };
            assert_eq!(proofs.iter().filter(|p| same(p)).count(), 1);
        }
    }
    stage(verdict(Proof::Passed), false, Vec::new())
        .assert_shows(&["Unfinished · proved by the tests"]);
}

#[test]
fn an_answer_without_a_change_says_nothing() {
    let mut answer = verdict(Proof::Nothing);
    answer.looked = 0;
    stage(answer.clone(), true, Vec::new()).assert_hides(&["Done", "secret"]);
    // Commands may have changed something all the same.
    answer.unchecked = vec![Unchecked::ByCommands(3)];
    stage(answer, true, Vec::new()).assert_shows(&[
        "Done · no file changed by the agent",
        "Commands run in the project: 3.",
    ]);
}

#[test]
fn secrets_and_what_nobody_checked_are_told() {
    let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
    let mut told = verdict(Proof::Passed);
    told.secrets = vec![
        secret("src/pay.rs", 4, true),
        secret("src/pay.rs", 9, false),
    ];
    told.sensitive = vec![
        (".env".into(), Sensitive::Private),
        ("build.rs".into(), Sensitive::Runs),
    ];
    told.unchecked = vec![
        Unchecked::NotWritten,
        Unchecked::OnlyRead,
        Unchecked::NotAgain(list(&["a", "b", "c", "d", "e"])),
        Unchecked::Skipped(4),
        Unchecked::TestsGone(list(&["adds"])),
        Unchecked::TestsChanged(list(&["tests/add.rs"])),
        Unchecked::TestsAdded(list(&["tests/sum.rs"])),
        Unchecked::CommandsAfter(1),
        Unchecked::ByCommands(2),
        Unchecked::NotRead(list(&["logo.png"])),
        Unchecked::Usual(list(&["en.toml"])),
    ];
    let shown = stage(told, true, Vec::new());
    shown.assert_shows(&[
        "Secrets added: 2. Take them out",
        "src/pay.rs:5 · aB3d…",
        "src/pay.rs:10 · aB3d… · to check",
        "To read first",
        ".env · private file",
        "build.rs · runs when the project is built or tested",
        "Not checked",
        "The changes are only proposed: no test could try them.",
        "The scripts were read, not tried.",
        "Tests not run again after the last change: a, b, c +2",
        "Tests skipped: 4",
        "Tests gone along the way: adds",
        "The agent changed the tests themselves: tests/add.rs",
        "Tests written by the agent, for you to read: tests/sum.rs",
        "Commands run after the last tests: 1",
        "Commands run in the project: 2.",
        "Secrets not looked for in: logo.png",
        "Usually change with these files, and did not: en.toml",
    ]);
    shown.assert_hides(&["No secret added"]);
}

fn proposed(paths: [&str; 2]) -> Vec<FileChange> {
    let changes = paths.map(|path| Change {
        path: path.into(),
        proposed: Some(Proposed::Bytes(b"two\n".to_vec())),
        ..Change::default()
    });
    let root = std::env::temp_dir().join("vyron-verdict-nowhere");
    proposals(&root, changes.to_vec(), Kept::Text)
}

/// The tests tried all the changes together: with some refused, they do not
/// prove what is left.
#[test]
fn a_change_refused_is_not_covered_by_the_proof() {
    const PART: &str = "The proof is of all the changes together";
    let files = proposed(["a.txt", "b.txt"]);
    let mut shown = stage(verdict(Proof::Passed), true, files);
    shown.assert_hides(&[PART]);
    shown.view().2[0].refuse();
    shown.draw();
    shown.assert_shows(&["Not checked", PART]);
    // Nothing was proved: there is nothing to take back.
    shown.view().0.proof = Proof::Missing;
    shown.draw();
    shown.assert_hides(&[PART]);
}

/// What the person refused or undid is not there any more: its secret is not
/// to be taken out.
#[test]
fn nothing_is_said_of_what_is_gone() {
    let mut told = verdict(Proof::Missing);
    told.secrets = vec![secret("src/pay.rs", 4, true)];
    told.sensitive = vec![("build.rs".into(), Sensitive::Runs)];
    let files = proposed(["src/pay.rs", "build.rs"]);
    let mut shown = stage(told, true, files);
    shown.assert_shows(&["src/pay.rs:5", "build.rs · runs when"]);
    shown.view().2[0].refuse();
    shown.draw();
    shown.assert_shows(&["not proved", "build.rs · runs when"]);
    shown.assert_hides(&["src/pay.rs", "Secrets added", "No secret added"]);
    shown.view().2[1].refuse();
    shown.draw();
    shown.assert_hides(&["not proved", "build.rs"]);
}

/// A review tells how far it went, and is never a success of the code.
#[test]
fn a_review_tells_what_it_did_not_read() {
    let reviewed = |review: Review| Verdict {
        given: Some(Given::Review(review)),
        looked: 0,
        ..verdict(Proof::Nothing)
    };
    let whole = Review {
        files: 3,
        places: 2,
        ..Review::default()
    };
    let part = Review {
        unread: vec!["src/cart.rs".into()],
        absent: vec![Absent::File("src/gone.rs".into())],
        ..whole.clone()
    };
    stage(reviewed(whole.clone()), true, Vec::new()).assert_shows(&[
        "Done · all that changed was reviewed",
        "Changed files read whole: 3 of 3",
        "Places named, all found: 2",
    ]);
    stage(reviewed(part), true, Vec::new()).assert_shows(&[
        "Done · review to check",
        "Changed files read whole: 2 of 3",
        "Not read whole: src/cart.rs",
        "Places named: 2, not found: 1",
    ]);
    let none = stage(reviewed(Review::default()), true, Vec::new());
    none.assert_shows(&["Done · no change to review"]);
    none.assert_hides(&["Changed files", "Places", "No secret"]);
    let colors = Fake::colors();
    let (_, color) = look(&reviewed(whole), true, &colors);
    assert_ne!(color, colors.success);
}

/// A plan and the answers to the alerts say what they left out, and are never
/// a success of the code.
#[test]
fn a_plan_and_the_alerts_tell_what_was_left_out() {
    let answered = |given: Given| Verdict {
        given: Some(given),
        looked: 0,
        ..verdict(Proof::Nothing)
    };
    let names = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let plan = Plan {
        files: 2,
        new: names(&["src/tax.rs"]),
        places: 3,
        ..Plan::default()
    };
    let part = Plan {
        unseen: names(&["src/cart.rs"]),
        ..plan.clone()
    };
    let alerts = Alerts {
        asked: 2,
        more: 4,
        places: 2,
        ..Alerts::default()
    };
    let left = Alerts {
        unanswered: names(&["app.py:7"]),
        ..alerts.clone()
    };
    for (given, shows) in [
        (
            Given::Plan(plan),
            &[
                "Done · each file of the plan was placed in the project",
                "Files of the plan, with what uses them looked at: 2 of 2",
                "Files to make: 1 (src/tax.rs)",
                "Places named, all found: 2",
            ][..],
        ),
        (
            Given::Plan(part),
            &["Done · plan to check", "1 of 2", "Not placed: src/cart.rs"],
        ),
        (
            Given::Plan(Plan::default()),
            &["Done · no file of the project named"],
        ),
        (
            Given::Alerts(alerts),
            &[
                "Done · each alert has its answer",
                "with an answer: 2 of 2",
                "Less grave alerts, left aside: 4",
            ],
        ),
        (
            Given::Alerts(left),
            &["Done · answers to check", "Without an answer: app.py:7"],
        ),
        (
            Given::Alerts(Alerts::default()),
            &["Done · Security Scanner found nothing"],
        ),
    ] {
        let told = answered(given);
        let colors = Fake::colors();
        assert_ne!(look(&told, true, &colors).1, colors.success);
        stage(told, true, Vec::new()).assert_shows(shows);
    }
}

/// Documents and a version say what is not right in them, never that the
/// tests miss, and that nothing is published.
#[test]
fn documents_and_a_version_tell_what_is_wrong() {
    let wrote = |given: Given| Verdict {
        given: Some(given),
        ..verdict(Proof::Missing)
    };
    let documents = Documents {
        files: 2,
        places: 3,
        ..Documents::default()
    };
    let wrong = Documents {
        absent: vec![Absent::File("src/never.rs".into())],
        links: vec!["docs/a.md → b.md".into()],
        ..documents.clone()
    };
    let release = Release {
        from: Some("1.2.0".into()),
        to: Some("1.3.0".into()),
        told: true,
        ..Release::default()
    };
    let part = Release {
        left: vec!["web/package.json".into()],
        told: false,
        back: true,
        ..release.clone()
    };
    for (given, shows) in [
        (
            Given::Documents(documents),
            &[
                "Done · what the documents name is there",
                "Documents written: 2",
                "Places named, all found: 3",
            ][..],
        ),
        (
            Given::Documents(wrong),
            &[
                "Done · documents to check",
                "Places named: 3, not found: 1",
                "Links that lead to no file: 1 (docs/a.md → b.md)",
            ],
        ),
        (
            Given::Documents(Documents::default()),
            &["Done · no document written"],
        ),
        (
            Given::Release(release),
            &[
                "Done · version ready to publish",
                "Version 1.3.0, after 1.2.0",
                "Nothing is published",
            ],
        ),
        (
            Given::Release(part),
            &[
                "Done · version to check",
                "Still say the old number: web/package.json",
                "No document changed tells of this version.",
                "does not come after",
            ],
        ),
        (
            Given::Release(Release::default()),
            &["Done · no new version prepared"],
        ),
    ] {
        let told = wrote(given);
        let colors = Fake::colors();
        assert_ne!(look(&told, true, &colors).1, colors.success);
        let shown = stage(told, true, Vec::new());
        shown.assert_shows(shows);
        shown.assert_hides(&["not proved", "saw no test"]);
    }
}

/// What VYRON timed says whether it is faster, not the tests that pass.
#[test]
fn a_command_is_shown_faster_only_when_it_is() {
    let times = |ms: u64| Times {
        median: Duration::from_millis(ms),
        least: Duration::from_millis(ms - 10),
        most: Duration::from_millis(ms + 10),
    };
    let timed = |after: Option<u64>| {
        let speed = Speed {
            command: "python bench.py".into(),
            before: Some(times(2_400)),
            after: after.map(times),
        };
        Verdict {
            given: Some(Given::Speed(vec![speed])),
            ..verdict(Proof::Passed)
        }
    };
    let colors = Fake::colors();
    let good = timed(Some(320));
    assert_eq!(look(&good, true, &colors).1, colors.success);
    stage(good, true, Vec::new()).assert_shows(&[
        "Done · proved by the tests",
        "Faster: python bench.py, 2.40 s before, 320 ms after",
    ]);
    for (after, shows) in [
        (Some(2_405), "No clear difference: python bench.py"),
        (
            Some(3_000),
            "Slower: python bench.py, 2.40 s before, 3.00 s",
        ),
        (None, "Not measured before and after: python bench.py"),
    ] {
        let told = timed(after);
        assert_eq!(look(&told, true, &colors).1, colors.warning);
        stage(told, true, Vec::new()).assert_shows(&["not proved: nothing measured faster", shows]);
    }
}

/// Tests that pass prove nothing of one that was to repair, and saw none
/// failing before.
#[test]
fn a_repair_shows_the_test_that_failed() {
    let repaired = |proof: Proof, fixed: &[&str], failing: &[&str]| Verdict {
        given: Some(Given::Repair(Repair {
            fixed: fixed.iter().map(|n| (*n).to_owned()).collect(),
            failing: failing.iter().map(|n| (*n).to_owned()).collect(),
        })),
        ..verdict(proof)
    };
    let colors = Fake::colors();
    let good = repaired(Proof::Passed, &["total"], &[]);
    assert_eq!(look(&good, true, &colors).1, colors.success);
    stage(good, true, Vec::new()).assert_shows(&[
        "Done · proved by the tests",
        "Tests failing before, passing since the fix: 1 (total)",
    ]);
    let none = repaired(Proof::Passed, &[], &[]);
    assert_eq!(look(&none, true, &colors).1, colors.warning);
    stage(none, true, Vec::new()).assert_shows(&["no test seen failing, then passing"]);
    stage(
        repaired(Proof::Failing, &["total"], &["tax"]),
        true,
        Vec::new(),
    )
    .assert_shows(&["some tests fail", "Tests still failing: 1 (tax)"]);
}

/// Tests that pass prove nothing of one that wrote none.
#[test]
fn an_agent_that_writes_tests_shows_new_ones() {
    let wrote = |proof: Proof, tests: NewTests| Verdict {
        given: Some(Given::Tests(tests)),
        ..verdict(proof)
    };
    let names = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let passed = NewTests {
        passed: names(&["limits", "empty"]),
        ..NewTests::default()
    };
    let unknown = NewTests {
        unknown: names(&["cargo test"]),
        ..NewTests::default()
    };
    let failed = NewTests {
        failed: names(&["errors"]),
        ..passed.clone()
    };
    let colors = Fake::colors();
    assert_eq!(
        look(&wrote(Proof::Passed, passed.clone()), true, &colors).1,
        colors.success
    );
    stage(wrote(Proof::Passed, passed), true, Vec::new()).assert_shows(&[
        "Done · proved by the tests",
        "New tests passing: 2 (limits, empty)",
    ]);
    for none in [unknown, NewTests::default()] {
        let says = "not proved: no new test seen passing";
        stage(wrote(Proof::Passed, none), true, Vec::new()).assert_shows(&[says]);
    }
    stage(wrote(Proof::Failing, failed), true, Vec::new())
        .assert_shows(&["some tests fail", "New tests failing: 1 (errors)"]);
}
