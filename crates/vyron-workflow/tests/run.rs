//! A workflow runs to its end, or to its first failure.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Act, Answers, Aside, Before, Check, How, Keys, Left, Over, Said, Step, System, Unable, Was,
    When, Why, With, Workflow, go_on, run,
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let root = std::env::temp_dir().join(format!("vyron-wfr-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Folder(root)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn workflow(acts: Vec<Act>) -> Workflow {
    let step = |(at, act): (usize, Act)| Step {
        needs: at.checked_sub(1).into_iter().collect(),
        ..Step::new(&format!("s{at}"), act)
    };
    of(acts.into_iter().enumerate().map(step).collect())
}

fn of(steps: Vec<Step>) -> Workflow {
    Workflow {
        id: "w".into(),
        name: "w".into(),
        line: 1,
        steps,
        at_once: Some(4),
        start: Vec::new(),
        target: None,
        goes_back: false,
    }
}

/// A step that runs this once those are over.
fn after(needs: &[usize], text: &str) -> Step {
    Step {
        needs: needs.to_vec(),
        ..Step::new("s", command(text))
    }
}

/// Writes a line in `name` again and again, and says that it goes on. Not
/// with « echo on »: for Windows, this is a command, and it writes nothing.
fn ticks(name: &str) -> String {
    if cfg!(windows) {
        format!(
            "for /L %i in (1,1,60) do @(echo tick>>{name}& echo going& ping -n 2 127.0.0.1 >NUL)"
        )
    } else {
        format!("while :; do echo tick >> {name}; echo going; sleep 0.1; done")
    }
}

/// Whether nothing writes in these files any more.
fn quiet(root: &Path, names: &[&str]) -> bool {
    let sizes = || -> Vec<u64> {
        let size = |name: &&str| std::fs::metadata(root.join(name)).map_or(0, |m| m.len());
        names.iter().map(size).collect()
    };
    let before = sizes();
    std::thread::sleep(Duration::from_millis(if cfg!(windows) {
        2_500
    } else {
        600
    }));
    before == sizes()
}

fn command(text: &str) -> Act {
    Act::Command(text.to_owned())
}

fn go(root: &Path, acts: Vec<Act>, stop: &AtomicBool) -> (Over, Vec<Said>) {
    all(root, &workflow(acts), stop)
}

fn all(root: &Path, workflow: &Workflow, stop: &AtomicBool) -> (Over, Vec<Said>) {
    let with = With {
        root,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let mut said = Vec::new();
    let over = run(workflow, &with, stop, &mut |one| said.push(one));
    (over, said)
}

fn hows(over: &Over) -> Vec<&How> {
    over.steps.iter().map(|left| &left.how).collect()
}

#[test]
fn it_goes_to_its_end_and_tells_each_step() {
    let folder = Folder::new("end");
    let acts = vec![
        command("echo one"),
        Act::Check(Check::Security),
        command("echo two"),
    ];
    let (over, said) = go(&folder.0, acts, &AtomicBool::new(false));
    assert!(over.passed(), "{over:?}");
    assert_eq!(over.broken, None);
    let short: Vec<String> = said
        .iter()
        .filter_map(|said| match said {
            Said::Starts(at) => Some(format!("{at} starts")),
            Said::Line(at, line) => Some(format!("{at} {}", line.trim())),
            Said::Goes(_) | Said::Again(..) | Said::Asks(_) => None,
            Said::Ends(at, left) => Some(format!("{at} {:?}", left.how)),
        })
        .collect();
    let wanted = [
        "0 starts", "0 one", "0 Passed", "1 starts", "1 Passed", "2 starts", "2 two", "2 Passed",
    ];
    assert_eq!(short, wanted);
    // Each command is a run of its own; a check runs nothing.
    let (first, last) = (over.steps[0].id, over.steps[2].id);
    assert!(first.is_some() && last.is_some() && first != last);
    assert_eq!(over.steps[1].id, None);
}

#[test]
fn the_first_failure_stops_the_rest() {
    let folder = Folder::new("fails");
    let acts = vec![
        command("echo one"),
        command("exit 3"),
        command("echo never > never.txt"),
        command("echo never > never.txt"),
    ];
    let (over, said) = go(&folder.0, acts, &AtomicBool::new(false));
    assert!(!over.passed());
    assert_eq!(over.broken, Some(1));
    let wanted = [
        &How::Passed,
        &How::Failed(Some(3)),
        &How::Skipped(1),
        &How::Skipped(1),
    ];
    assert_eq!(hows(&over), wanted);
    assert!(!folder.0.join("never.txt").exists());
    let late = |s: &Said| matches!(s, Said::Starts(at) | Said::Line(at, _) if *at > 1);
    assert!(!said.iter().any(late), "{said:?}");
}

#[test]
fn a_secret_stops_it_and_is_named_by_its_place_only() {
    let folder = Folder::new("secret");
    // Made up, and put together here so that no scanner takes it for a real
    // one.
    let secret = format!("AKIA{}", "QX7RT2LMN4VB8ZKP");
    folder.write("src/key.py", &format!("\nkey = \"{secret}\"\n"));
    // Those of the tests are made up: they are left aside.
    folder.write("tests/key.py", &format!("key = \"{secret}\"\n"));
    let acts = vec![
        Act::Check(Check::Secrets),
        command("echo never > never.txt"),
    ];
    let (over, said) = go(&folder.0, acts, &AtomicBool::new(false));
    let How::Found(found, all) = &over.steps[0].how else {
        panic!("{over:?}");
    };
    assert_eq!((found.len(), *all), (1, 1));
    assert_eq!(found[0].file, Path::new("src").join("key.py"));
    assert_eq!(
        (found[0].line, &found[0].why),
        (2, &Why::Rule("hardcoded_secret"))
    );
    // The time to read them, not that to begin.
    let took = over.steps[0].took;
    assert!(took > Duration::from_micros(10), "{took:?}");
    assert_eq!(over.steps[1].how, How::Skipped(0));
    assert!(!folder.0.join("never.txt").exists());
    assert!(!format!("{said:?}").contains(&secret));
}

#[test]
fn a_grave_problem_stops_the_check_of_security_not_that_of_the_secrets() {
    let folder = Folder::new("grave");
    folder.write(
        "run.py",
        "import os\n\ndef go(name):\n    os.system(\"ls \" + name)\n",
    );
    let acts = vec![Act::Check(Check::Secrets), Act::Check(Check::Security)];
    let (over, _) = go(&folder.0, acts, &AtomicBool::new(false));
    assert_eq!(over.steps[0].how, How::Passed);
    let How::Found(found, 1) = &over.steps[1].how else {
        panic!("{over:?}");
    };
    assert_eq!(
        (found[0].file.as_path(), found[0].line),
        (Path::new("run.py"), 4)
    );
}

/// The rules a project gives its architecture stop a workflow too, and one that
/// has none, or that cannot be read, is not taken for one that keeps them.
#[test]
fn a_rule_of_the_architecture_stops_the_check() {
    let folder = Folder::new("rules");
    folder.write("ui/window.py", "import os\nfrom base.table import rows\n");
    folder.write("base/table.py", "rows = []\n");
    let check = || vec![Act::Check(Check::Architecture)];
    let how = || {
        let (over, _) = go(&folder.0, check(), &AtomicBool::new(false));
        over.steps.into_iter().next().unwrap().how
    };
    let file = ".vyron/architecture.toml";
    assert_eq!(how(), How::Unable(Unable::Nothing(file.into())));
    folder.write(
        file,
        "format = 1\n[[rule]]\nfrom = [\"base\"]\nnever = [\"ui\"]\n",
    );
    assert_eq!(how(), How::Passed);
    let rule =
        "format = 1\n[[rule]]\nfrom = [\"ui\"]\nnever = [\"base\", \"gone\"]\nwhy = \"No.\"\n";
    folder.write(file, rule);
    let How::Found(found, 2) = how() else {
        panic!("{:?}", how());
    };
    assert_eq!(found[0].file, Path::new("ui").join("window.py"));
    let table = Path::new("base").join("table.py");
    assert_eq!(
        (found[0].line, &found[0].why),
        (2, &Why::Uses(table, "No.".into()))
    );
    assert_eq!(found[1].why, Why::Nowhere("gone".into()));
    folder.write(file, "format = 1\n[[rules]]\n");
    assert_eq!(how(), How::Unable(Unable::Unread(file.into())));
}

#[test]
fn it_stops_with_the_command_that_runs() {
    let folder = Folder::new("stop");
    let stop = AtomicBool::new(false);
    let long = if cfg!(windows) {
        "echo going & ping -n 60 127.0.0.1"
    } else {
        "echo going; sleep 60"
    };
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let chain = workflow(vec![command(long), command("echo never > never.txt")]);
    let over = run(&chain, &with, &stop, &mut |said| {
        if matches!(said, Said::Line(..)) {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(hows(&over), [&How::Stopped, &How::Skipped(0)]);
    assert!(over.took < Duration::from_secs(30), "{:?}", over.took);
    // A check stopped before its end does not say that all is well.
    let (over, _) = go(&folder.0, vec![Act::Check(Check::Secrets)], &stop);
    assert_eq!(over.steps[0].how, How::Stopped);
}

#[test]
fn nothing_starts_once_it_may_not() {
    let folder = Folder::new("may");
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| false,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let chain = workflow(vec![command("echo never > never.txt")]);
    let over = run(&chain, &with, &AtomicBool::new(false), &mut |_| {});
    assert!(matches!(over.steps[0].how, How::NotStarted(_)), "{over:?}");
    assert!(!folder.0.join("never.txt").exists());
}

/// Which steps start and end, in order: `0+`, `0-`.
fn order(said: &[Said]) -> Vec<String> {
    let word = |said: &Said| match said {
        Said::Starts(at) => Some(format!("{at}+")),
        Said::Ends(at, _) => Some(format!("{at}-")),
        Said::Line(..) | Said::Goes(_) | Said::Again(..) | Said::Asks(_) => None,
    };
    said.iter().filter_map(word).collect()
}

#[test]
fn the_steps_that_wait_for_nobody_run_together() {
    let folder = Folder::new("together");
    let steps = vec![
        after(&[], "echo one"),
        after(&[], "echo two"),
        after(&[0, 1], "echo three"),
    ];
    let mut chain = of(steps);
    let (over, said) = all(&folder.0, &chain, &AtomicBool::new(false));
    assert!(over.passed(), "{over:?}");
    let seen = order(&said);
    assert_eq!(seen[..2], ["0+", "1+"], "{seen:?}");
    assert_eq!(seen[4..], ["2+", "2-"], "{seen:?}");
    // As many as the file says, and no more.
    chain.at_once = Some(1);
    let (over, said) = all(&folder.0, &chain, &AtomicBool::new(false));
    assert!(over.passed());
    assert_eq!(order(&said), ["0+", "0-", "1+", "1-", "2+", "2-"]);
}

#[test]
fn a_branch_that_fails_lets_the_others_end_and_starts_nothing_more() {
    let folder = Folder::new("branch");
    let long = if cfg!(windows) {
        "ping -n 3 127.0.0.1 >NUL& echo end>end.txt"
    } else {
        "sleep 1; echo end > end.txt"
    };
    let steps = vec![
        after(&[], long),
        after(&[], "exit 3"),
        // On the branch that goes well, and on the other one.
        after(&[0], "echo never > never.txt"),
        after(&[1], "echo never > never.txt"),
        Step {
            when: When::Failed,
            ..after(&[3], "echo sorry")
        },
        Step {
            when: When::Failed,
            ..after(&[0], "echo never > never.txt")
        },
        Step {
            when: When::Always,
            ..after(&[2, 4], "echo clean")
        },
    ];
    let (over, said) = all(&folder.0, &of(steps), &AtomicBool::new(false));
    let wanted = [
        &How::Passed,
        &How::Failed(Some(3)),
        &How::Skipped(1),
        &How::Skipped(1),
        &How::Passed,
        &How::Aside(Aside::NoFailure),
        &How::Passed,
    ];
    assert_eq!(hows(&over), wanted, "{said:?}");
    assert_eq!(over.broken, Some(1));
    assert!(folder.0.join("end.txt").exists(), "it ended by itself");
    assert!(!folder.0.join("never.txt").exists());
}

#[test]
fn stopped_while_several_run_it_leaves_no_program() {
    let folder = Folder::new("several");
    let stop = AtomicBool::new(false);
    let steps = vec![
        after(&[], &ticks("a")),
        after(&[], &ticks("b")),
        Step {
            when: When::Always,
            ..after(&[0, 1], "echo never > never.txt")
        },
    ];
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let mut heard = [false; 2];
    let over = run(&of(steps), &with, &stop, &mut |said| {
        if let Said::Line(at, _) = said {
            heard[at] = true;
        }
        stop.store(heard == [true; 2], Ordering::Relaxed);
    });
    assert_eq!(hows(&over)[..2], [&How::Stopped, &How::Stopped]);
    assert!(matches!(over.steps[2].how, How::Skipped(_)), "{over:?}");
    assert!(quiet(&folder.0, &["a", "b"]));
    assert!(!folder.0.join("never.txt").exists());
}

#[test]
fn a_step_over_its_limit_is_stopped_with_all_it_started() {
    let folder = Folder::new("limit");
    let limit = Duration::from_secs(1);
    let steps = vec![
        Step {
            limit: Some(limit),
            ..after(&[], &ticks("a"))
        },
        after(&[0], "echo never > never.txt"),
    ];
    let (over, _) = all(&folder.0, &of(steps), &AtomicBool::new(false));
    assert_eq!(hows(&over), [&How::TimedOut(limit), &How::Skipped(0)]);
    assert!(over.steps[0].took >= limit);
    assert!(quiet(&folder.0, &["a"]));
}

#[test]
fn a_step_is_tried_again_as_many_times_as_it_says() {
    let folder = Folder::new("again");
    let second = if cfg!(windows) {
        "if exist a (exit 0) else (echo a>a& exit 1)"
    } else {
        "test -f a || { echo a > a; exit 1; }"
    };
    let tries = |tries: u32, text: &str| Step {
        tries,
        ..after(&[], text)
    };
    let chain = of(vec![tries(3, second)]);
    let (over, said) = all(&folder.0, &chain, &AtomicBool::new(false));
    assert!(over.passed(), "{over:?}");
    assert_eq!(over.steps[0].tries, 2);
    assert!(said.contains(&Said::Again(0, 2)));
    let chain = of(vec![tries(2, "exit 5")]);
    let (over, _) = all(&folder.0, &chain, &AtomicBool::new(false));
    assert_eq!(over.steps[0].how, How::Failed(Some(5)));
    assert_eq!(over.steps[0].tries, 2);
    // Stopped between two tries, it does not try again.
    let stop = AtomicBool::new(false);
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let chain = of(vec![tries(9, "echo a line& exit 5"), after(&[], "echo b")]);
    let over = run(&chain, &with, &stop, &mut |said| {
        // The other step is over: nothing else says anything.
        if matches!(said, Said::Again(0, 2)) {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(over.steps[0].how, How::Stopped);
    assert!(over.steps[0].tries <= 2, "{over:?}");
}

#[test]
fn a_step_for_another_system_is_left_aside_and_stops_nobody() {
    let folder = Folder::new("system");
    let others = System::ALL.into_iter().filter(|s| !s.is_here()).collect();
    let steps = vec![
        Step {
            on: others,
            ..after(&[], "echo never > never.txt")
        },
        Step {
            on: System::ALL.to_vec(),
            ..after(&[0], "echo here")
        },
        Step {
            when: When::Failed,
            ..after(&[1], "echo never > never.txt")
        },
    ];
    let (over, _) = all(&folder.0, &of(steps), &AtomicBool::new(false));
    let wanted = [
        &How::Aside(Aside::Elsewhere),
        &How::Passed,
        &How::Aside(Aside::NoFailure),
    ];
    assert_eq!(hows(&over), wanted);
    assert!(over.passed());
    assert!(!folder.0.join("never.txt").exists());
}

/// It ran beside the one that failed: without the cut, it would have gone to
/// its end.
#[test]
fn a_step_that_was_cut_runs_again_even_after_a_failure() {
    let folder = Folder::new("cut");
    let all = of(vec![
        after(&[], "exit 1"),
        after(&[], "echo again"),
        after(&[1], "echo never"),
    ]);
    let failed = Left {
        tries: 1,
        ..Left::nothing(How::Failed(Some(1)))
    };
    let before = Before {
        steps: vec![Was::Over(failed.clone()), Was::Cut, Was::Waiting],
        broken: Some(0),
    };
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let over = go_on(&all, &with, before, &AtomicBool::new(false), &mut |_| {});
    assert_eq!(over.steps[0], failed);
    assert_eq!(hows(&over)[1..], [&How::Passed, &How::Skipped(0)]);
    assert_eq!(over.broken, Some(0));
}

/// Writes the value of a variable, on every system.
fn says(variable: &str) -> String {
    match cfg!(windows) {
        true => format!("echo it is %{variable}%"),
        false => format!("echo it is ${variable}"),
    }
}

#[test]
fn a_key_reaches_its_step_only_and_is_seen_nowhere() {
    // Made up, and put together here.
    let key = ["zq", "7Rk", "92mXw", "4"].concat();
    let folder = Folder::new("key");
    let steps = vec![
        Step {
            keys: vec!["VYRON_TRY_KEY".into()],
            ..Step::new("with", command(&says("VYRON_TRY_KEY")))
        },
        // What it was given is not there for the next one.
        Step {
            needs: vec![0],
            ..Step::new("without", command(&says("VYRON_TRY_KEY")))
        },
        // It reads what another one could have left.
        after(&[1], &format!("echo left {key}")),
    ];
    let keys = Keys::from_iter([("VYRON_TRY_KEY".to_owned(), key.clone())]);
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &keys,
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let mut said = Vec::new();
    let over = run(&of(steps), &with, &AtomicBool::new(false), &mut |s| {
        said.push(s);
    });
    assert!(over.passed(), "{over:?}");
    let line = |at: usize| {
        let mut lines = said.iter().filter_map(|s| match s {
            Said::Line(step, line) if *step == at => Some(line.trim().to_owned()),
            _ => None,
        });
        lines.next().unwrap()
    };
    assert_eq!(line(0), "it is ••••");
    let nothing = ["it is", "it is %VYRON_TRY_KEY%"];
    assert!(nothing.contains(&&*line(1)), "{}", line(1));
    assert_eq!(line(2), "left ••••");
    assert!(!format!("{said:?}{over:?}{keys:?}").contains(&key));
}

#[test]
fn a_step_without_its_key_does_not_start() {
    let folder = Folder::new("nokey");
    let step = Step {
        keys: vec!["VYRON_TRY_KEY".into()],
        ..Step::new("s", command("echo ran> ran.txt"))
    };
    let (over, _) = all(&folder.0, &of(vec![step]), &AtomicBool::new(false));
    assert_eq!(hows(&over), [&How::NoKey("VYRON_TRY_KEY".into())]);
    assert!(!folder.0.join("ran.txt").exists());
}

/// Three steps: the second one waits for the person, the third for it. A
/// fourth waits for nobody.
fn asking() -> Workflow {
    of(vec![
        after(&[], "echo a>> ran.txt"),
        Step {
            ask: Some("Publish?".into()),
            ..after(&[0], "echo b>> ran.txt")
        },
        after(&[1], "echo c>> ran.txt"),
        after(&[0], "echo d>> other.txt"),
    ])
}

/// Runs it; `hears` is told each thing, to answer.
fn asks(root: &Path, answers: &Answers, stop: &AtomicBool, hears: &mut dyn FnMut(&Said)) -> Over {
    let with = With {
        root,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &Keys::default(),
        answers: Some(answers),
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    run(&asking(), &with, stop, &mut |said| hears(&said))
}

#[test]
fn a_step_that_asks_waits_for_the_person_and_the_others_do_not() {
    let folder = Folder::new("asks");
    let (answers, stop) = (Answers::default(), AtomicBool::new(false));
    let read = |name: &str| std::fs::read_to_string(folder.0.join(name)).unwrap_or_default();
    // Before the question, an answer is worth nothing.
    answers.person_says(1, true);
    let (mut looked, mut agreed) = (0, false);
    let over = asks(&folder.0, &answers, &stop, &mut |said| {
        if *said == Said::Goes(1) {
            looked += 1;
            // Its command goes on too, once agreed, and may have written.
            let ran = read("ran.txt").contains('b');
            assert!(agreed || !ran, "it did not wait");
            if looked == 12 {
                // For another step: nothing changes for this one.
                answers.person_says(2, true);
            }
            if looked >= 20 && read("other.txt").contains('d') {
                agreed = true;
                answers.person_says(1, true);
            }
        }
    });
    assert!(over.passed(), "{over:?}");
    assert!(looked >= 20);
    let ran: String = read("ran.txt").split_whitespace().collect();
    assert_eq!(ran, "abc");
}

#[test]
fn a_step_refused_stops_what_follows() {
    let folder = Folder::new("refused");
    let (answers, stop) = (Answers::default(), AtomicBool::new(false));
    let over = asks(&folder.0, &answers, &stop, &mut |said| {
        if *said == Said::Asks(1) {
            answers.person_says(1, false);
            // Too late: the first answer counts.
            answers.person_says(1, true);
        }
    });
    assert_eq!(over.steps[1].how, How::Refused);
    assert_eq!(over.steps[2].how, How::Skipped(1));
    assert_eq!(over.broken, Some(1));
    // With nobody to ask, the answer is no.
    let (over, _) = all(&folder.0, &asking(), &AtomicBool::new(false));
    assert_eq!(over.steps[1].how, How::Refused);
}

#[test]
fn a_question_ends_with_the_run() {
    let folder = Folder::new("asks-stopped");
    let (answers, stop) = (Answers::default(), AtomicBool::new(false));
    let over = asks(&folder.0, &answers, &stop, &mut |said| {
        if *said == Said::Asks(1) {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(over.steps[1].how, How::Stopped);
    // Another step fails: there is nothing to agree to any more.
    let mut fails = asking();
    fails.steps[3].act = command("exit 3");
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| true,
        keys: &Keys::default(),
        answers: Some(&answers),
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &[],
    };
    let over = run(&fails, &with, &AtomicBool::new(false), &mut |_| {});
    assert_eq!(over.steps[1].how, How::Skipped(3));
}
