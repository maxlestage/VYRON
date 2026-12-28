//! A workflow runs to its end, or to its first failure.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_filesystem::Exclude;
use vyron_workflow::{Act, Check, How, Over, Said, Step, With, Workflow, run};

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
        id: format!("s{at}"),
        name: format!("s{at}"),
        act,
        needs: at.checked_sub(1).into_iter().collect(),
        line: at + 1,
    };
    Workflow {
        id: "w".into(),
        name: "w".into(),
        line: 1,
        steps: acts.into_iter().enumerate().map(step).collect(),
    }
}

fn command(text: &str) -> Act {
    Act::Command(text.to_owned())
}

fn go(root: &Path, acts: Vec<Act>, stop: &AtomicBool) -> (Over, Vec<Said>) {
    let with = With {
        root,
        exclude: &Exclude::default(),
        may: &|| true,
    };
    let mut said = Vec::new();
    let over = run(&workflow(acts), &with, stop, &mut |one| said.push(one));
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
    assert_eq!(over.broken(), None);
    let short: Vec<String> = said
        .iter()
        .filter_map(|said| match said {
            Said::Starts(at) => Some(format!("{at} starts")),
            Said::Line(at, line) => Some(format!("{at} {}", line.trim())),
            Said::Goes(_) => None,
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
    assert_eq!(over.broken(), Some(1));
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
    assert_eq!((found[0].line, found[0].rule), (2, "hardcoded_secret"));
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

#[test]
fn it_stops_with_the_command_that_runs() {
    let folder = Folder::new("stop");
    let stop = AtomicBool::new(false);
    let long = if cfg!(windows) {
        "echo on & ping -n 60 127.0.0.1"
    } else {
        "echo on; sleep 60"
    };
    let with = With {
        root: &folder.0,
        exclude: &Exclude::default(),
        may: &|| true,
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
    };
    let chain = workflow(vec![command("echo never > never.txt")]);
    let over = run(&chain, &with, &AtomicBool::new(false), &mut |_| {});
    assert!(matches!(over.steps[0].how, How::NotStarted(_)), "{over:?}");
    assert!(!folder.0.join("never.txt").exists());
}
