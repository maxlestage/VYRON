use super::*;
use vyron_understand::test_radar::TestResult;

const PLACE: &str = "/nowhere";

fn run(command: &str, results: &[(&str, Outcome)], exit: i32) -> Run {
    let results = results.iter().map(|(name, outcome)| TestResult {
        suite: String::new(),
        name: (*name).into(),
        outcome: *outcome,
        ms: None,
        message: String::new(),
        shots: Vec::new(),
    });
    Run {
        command: command.into(),
        results: results.collect(),
        exit: Some(exit),
        ..Run::default()
    }
}

fn passes(command: &str) -> Run {
    run(command, &[("adds", Outcome::Passed)], 0)
}

fn fails(command: &str) -> Run {
    run(command, &[("adds", Outcome::Failed)], 1)
}

/// A change proposed, from this text to that one.
fn change(path: &str, before: &str, after: &str) -> Change {
    Change {
        path: path.into(),
        before: Some(before.into()),
        proposed: Some(Proposed::Bytes(after.into())),
        ..Change::default()
    }
}

fn told(witness: &Witness, changes: &[Change]) -> Verdict {
    of(Path::new(PLACE), Where::Copy, changes, witness)
}

fn proof(witness: &Witness) -> Proof {
    told(witness, &[change("a.py", "1", "2")]).proof
}

/// The rule of the whole module: without a test that ran after the last
/// change, and passed, nothing is proved.
#[test]
fn only_tests_run_after_the_last_change_prove_it() {
    let mut seen = Witness::default();
    assert_eq!(told(&seen, &[]).proof, Proof::Nothing);
    assert!(!told(&seen, &[]).is_worth_saying());
    assert_eq!(proof(&seen), Proof::Missing);
    // A command that is no test proves nothing, even one that succeeds.
    seen.ran();
    assert_eq!(proof(&seen), Proof::Missing);
    seen.tested(&fails("pytest"));
    assert_eq!(proof(&seen), Proof::Failing);
    seen.changed(false);
    assert_eq!(proof(&seen), Proof::Older);
    seen.tested(&passes("pytest"));
    assert_eq!(proof(&seen), Proof::Passed);
    seen.changed(false);
    assert_eq!(proof(&seen), Proof::Older);
    let held = [Proof::Passed, Proof::Older, Proof::Missing, Proof::Nothing];
    let held = held.map(Proof::holds);
    assert_eq!(held, [Some(true), Some(false), Some(false), None]);
}

#[test]
fn what_did_not_get_to_its_end_proves_nothing() {
    let after = |run: Run| {
        let mut seen = Witness::default();
        seen.tested(&run);
        proof(&seen)
    };
    assert_eq!(after(run("cargo test", &[], 101)), Proof::Broken);
    let cut = Run {
        stopped: true,
        exit: None,
        ..passes("cargo test")
    };
    assert_eq!(after(cut), Proof::Broken);
    // It built, and there was no test, or all were skipped.
    assert_eq!(after(run("cargo test", &[], 0)), Proof::Missing);
    let skipped = run("pytest", &[("adds", Outcome::Skipped)], 0);
    assert_eq!(after(skipped), Proof::Missing);
    // One command that passes does not hide another that fails.
    let mut seen = Witness::default();
    seen.tested(&fails("pytest a"));
    seen.tested(&passes("pytest b"));
    assert_eq!(proof(&seen), Proof::Failing);
}

#[test]
fn a_script_only_read_is_not_a_script_tried() {
    let mut seen = Witness::default();
    let read = "bash -n run.sh";
    seen.tested(&run(read, &[(read, Outcome::Passed)], 0));
    let told = told(&seen, &[change("run.sh", "ls", "ls -a")]);
    assert_eq!(told.proof, Proof::Missing);
    assert_eq!(told.unchecked, [Unchecked::OnlyRead]);
    assert_eq!(told.sensitive, [("run.sh".into(), Sensitive::Runs)]);
}

#[test]
fn what_the_tests_leave_aside_is_said() {
    let mut seen = Witness::default();
    seen.tested(&passes("pytest other"));
    let both = [("adds", Outcome::Failed), ("hides", Outcome::Failed)];
    seen.tested(&run("pytest", &both, 1));
    seen.changed(false);
    let now = [("adds", Outcome::Passed), ("later", Outcome::Skipped)];
    seen.tested(&run("pytest", &now, 0));
    seen.ran();
    let changes = [
        change("cart.py", "1", "2"),
        change("tests/test_cart.py", "1", "2"),
        Change {
            before: None,
            ..change("tests/test_price.py", "", "2")
        },
    ];
    let copy = told(&seen, &changes);
    assert_eq!(copy.proof, Proof::Passed);
    let [again, skipped, gone, changed, added, after] = &copy.unchecked[..] else {
        panic!("{:?}", copy.unchecked);
    };
    assert_eq!(*again, Unchecked::NotAgain(vec!["pytest other".into()]));
    assert_eq!(*skipped, Unchecked::Skipped(1));
    assert_eq!(*gone, Unchecked::TestsGone(vec!["hides".into()]));
    let tests = vec!["tests/test_cart.py".to_owned()];
    assert_eq!(*changed, Unchecked::TestsChanged(tests));
    // One that it only added weakens none of those that were there.
    let tests = vec!["tests/test_price.py".to_owned()];
    assert_eq!(*added, Unchecked::TestsAdded(tests));
    assert_eq!(*after, Unchecked::CommandsAfter(1));
    // In the project, what a command changed is not in the list.
    let here = of(Path::new(PLACE), Where::Project, &changes, &seen);
    assert_eq!(here.unchecked.last(), Some(&Unchecked::ByCommands(1)));
}

#[test]
fn what_is_only_proposed_was_tried_by_nobody() {
    let changes = [change("cart.py", "1", "2")];
    let seen = Witness::default();
    let told = of(Path::new(PLACE), Where::Proposed, &changes, &seen);
    assert_eq!(told.proof, Proof::Missing);
    assert_eq!(told.unchecked, [Unchecked::NotWritten]);
}

#[test]
fn the_secrets_added_are_found_and_what_was_not_read_is_said() {
    let key = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8rS1tU4vW7xY0zA1bC2");
    let line = format!("token = \"{key}\"\n");
    let other = line.replace("aB3d", "zZ9y");
    let image = Change {
        proposed: Some(Proposed::Bytes(vec![0, 1, 2])),
        ..change("logo.png", "", "")
    };
    let lost = Change {
        before: None,
        lost: true,
        ..change("big.py", "", &line)
    };
    let changes = [
        change("pay.py", "\n", &format!("\n{line}")),
        // It was there before: it only moved.
        change("old.py", &other, &format!("\n{other}")),
        image,
        lost,
        change(".env", "A=1", "A=2"),
    ];
    let told = told(&Witness::default(), &changes);
    assert_eq!(told.secrets.len(), 1, "{:?}", told.secrets);
    assert_eq!(
        (told.secrets[0].file.as_path(), told.secrets[0].line),
        (Path::new("pay.py"), 1)
    );
    assert!(!told.secrets[0].preview.contains(&key));
    assert_eq!(told.looked, 3);
    let unread = ["big.py", "logo.png"].map(str::to_owned).to_vec();
    assert_eq!(told.unchecked, [Unchecked::NotRead(unread)]);
    assert_eq!(told.sensitive, [(".env".into(), Sensitive::Private)]);
}

/// Written in the project, a file is read as it is there.
#[test]
fn what_is_on_the_disk_is_read() {
    let dir = std::env::temp_dir().join(format!("vyron-verdict-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let key = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8rS1tU4vW7xY0zA1bC2");
    std::fs::write(dir.join("pay.py"), format!("token = \"{key}\"\n")).unwrap();
    let on_disk = |path: &str| Change {
        path: path.into(),
        ..Change::default()
    };
    let changes = [on_disk("pay.py"), on_disk("removed.py")];
    let told = of(&dir, Where::Project, &changes, &Witness::default());
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!((told.secrets.len(), told.looked), (1, 2));
}

/// A test is repaired when it was seen failing, then passing once the code had
/// changed: not when only the test did, nor when it passes by chance.
#[test]
fn a_repair_is_a_test_seen_failing_then_passing() {
    let names = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let repair = |fixed: &[&str], failing: &[&str]| Repair {
        fixed: names(fixed),
        failing: names(failing),
    };
    let mut seen = Witness::default();
    seen.tested(&passes("pytest"));
    assert_eq!(seen.repair(), Repair::default());
    seen.tested(&fails("pytest"));
    assert_eq!(seen.repair(), repair(&[], &["adds"]));
    // Only its test changed.
    seen.changed(true);
    assert_eq!(seen.repair(), Repair::default(), "nothing was tried since");
    seen.tested(&passes("pytest"));
    assert_eq!(seen.repair(), Repair::default());
    // The code changed, in more than one go.
    seen.tested(&fails("pytest"));
    seen.changed(false);
    seen.tested(&fails("pytest"));
    seen.changed(false);
    seen.changed(true);
    seen.tested(&passes("pytest"));
    assert_eq!(seen.repair(), repair(&["adds"], &[]));
    // Another command says nothing of it, and it stays repaired after.
    seen.tested(&passes("pytest"));
    seen.tested(&fails("pytest other.py"));
    assert_eq!(seen.repair(), repair(&["adds"], &["adds"]));
    let mut told = told(&seen, &[change("a.py", "1", "2")]);
    told.given = Some(Given::Repair(seen.repair()));
    assert_eq!(told.holds(), Some(false));
    // It fails again.
    seen.changed(false);
    seen.tested(&fails("pytest"));
    assert_eq!(seen.repair(), repair(&[], &["adds"]));
}
