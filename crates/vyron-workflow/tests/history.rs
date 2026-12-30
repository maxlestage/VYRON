//! The runs of a project are kept, and one that was cut goes on.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Act, Before, Book, Check, How, Keys, Over, Past, Said, Stands, Step, System, When, With,
    Workflow, go_on,
};

/// Where the VYRON that is killed works, and after how many events.
const KILLED: &str = "VYRON_TEST_KILLED";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let root = std::env::temp_dir().join(format!("vyron-wfh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("shop")).unwrap();
        Folder(root)
    }

    fn shop(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn book(&self) -> Book {
        Book::new(self.0.join("runs"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A step that notes that it ran, and ends with this code.
fn step(id: &str, needs: &[usize], code: u8) -> Step {
    let act = Act::Command(format!("echo {id}>> {id}.ran&& exit {code}"));
    Step {
        needs: needs.to_vec(),
        ..Step::new(id, act)
    }
}

fn workflow(steps: Vec<Step>) -> Workflow {
    Workflow {
        id: "w".into(),
        name: "All".into(),
        line: 1,
        steps,
        at_once: Some(3),
        start: Vec::new(),
        target: None,
        goes_back: false,
    }
}

/// Some of everything: steps together, one that fails, those that ask for a
/// failure, one for no system, a check.
fn rich() -> Workflow {
    let elsewhere = System::ALL.into_iter().find(|s| !s.is_here()).unwrap();
    workflow(vec![
        step("format", &[], 0),
        Step {
            needs: vec![0],
            ..Step::new("secrets", Act::Check(Check::Secrets))
        },
        Step {
            on: vec![elsewhere],
            ..step("sign", &[0], 0)
        },
        step("tests", &[1, 2], 3),
        step("build", &[3], 0),
        Step {
            when: When::Failed,
            ..step("tell", &[4], 0)
        },
        Step {
            when: When::Always,
            ..step("clean", &[5], 0)
        },
    ])
}

/// Runs a workflow and keeps it; `each` hears each thing before and after it
/// is written.
fn runs(folder: &Folder, workflow: &Workflow, stop: &AtomicBool, each: &mut dyn FnMut()) -> Over {
    let pen = folder.book().start(workflow).unwrap();
    goes(folder, workflow, (pen, Before::default()), stop, each)
}

fn goes(
    folder: &Folder,
    workflow: &Workflow,
    (mut pen, before): (vyron_workflow::Pen, Before),
    stop: &AtomicBool,
    each: &mut dyn FnMut(),
) -> Over {
    let with = With {
        root: &folder.shop(),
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
    let mut over = go_on(workflow, &with, before, stop, &mut |said| {
        let kept = matches!(said, Said::Starts(_) | Said::Ends(..));
        if kept {
            each();
        }
        pen.hear(&said);
        if kept {
            each();
        }
    });
    each();
    pen.over(&mut over).unwrap();
    over
}

fn resumes(folder: &Folder, past: &Past) -> Over {
    let given = folder.book().resume(past).unwrap();
    let never = AtomicBool::new(false);
    goes(folder, &past.workflow, given, &never, &mut || {})
}

fn hows(over: &Over) -> Vec<&How> {
    over.steps.iter().map(|left| &left.how).collect()
}

/// How many times a step ran.
fn ran(root: &Path, id: &str) -> usize {
    std::fs::read_to_string(root.join(format!("{id}.ran"))).map_or(0, |text| text.lines().count())
}

/// The VYRON that is killed: it does nothing in an ordinary run of the tests.
#[test]
fn one_that_is_killed() {
    let Ok(plan) = std::env::var(KILLED) else {
        return;
    };
    let (after, root) = plan.split_once(' ').unwrap();
    let mut left: usize = after.parse().unwrap();
    // Forgotten: the folder is that of the test that started this one.
    let folder = std::mem::ManuallyDrop::new(Folder(root.into()));
    let _ = runs(&folder, &rich(), &AtomicBool::new(false), &mut || {
        if left == 0 {
            std::process::exit(9);
        }
        left -= 1;
    });
}

#[test]
fn killed_anywhere_it_goes_on_to_the_same_end() {
    let straight = Folder::new("straight");
    let whole = runs(&straight, &rich(), &AtomicBool::new(false), &mut || {});
    assert_eq!(whole.broken, Some(3));
    let ids: Vec<String> = rich().steps.into_iter().map(|s| s.id).collect();
    let mut cuts = 0;
    for after in 0.. {
        let folder = Folder::new("killed");
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["one_that_is_killed", "--exact"])
            .env(KILLED, format!("{after} {}", folder.0.display()))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        let all = folder.book().all();
        let [past] = all.as_slice() else {
            panic!("{after}: {all:?}");
        };
        if status.success() {
            // It was not killed: all the places were tried.
            assert_eq!(past.stands, Stands::Over);
            break;
        }
        assert_eq!(status.code(), Some(9), "{after}");
        cuts += 1;
        // What was over when it was killed.
        let done: Vec<bool> = past.steps.iter().map(|s| s.left.is_some()).collect();
        if past.stands == Stands::Over {
            assert!(done.iter().all(|done| *done), "{after}");
            assert_eq!(hows(&past.over().unwrap()), hows(&whole), "{after}");
            continue;
        }
        assert_eq!(past.stands, Stands::Interrupted, "{after}");
        assert!(past.can_resume(), "{after}");
        let over = resumes(&folder, past);
        assert_eq!(hows(&over), hows(&whole), "{after}");
        assert_eq!(over.broken, whole.broken, "{after}");
        let kept = &folder.book().all()[0];
        assert_eq!(kept.stands, Stands::Over, "{after}");
        assert_eq!(hows(&kept.over().unwrap()), hows(&whole), "{after}");
        for (id, done) in ids.iter().zip(done) {
            let (times, once) = (ran(&folder.shop(), id), ran(&straight.shop(), id));
            // What was over is not done again; what was cut is.
            assert!(
                times == once || !done && times <= 2,
                "{after}: {id} {times}"
            );
        }
    }
    // The start and the end of the five that run, the end of the two that
    // do not, each before and after it is written, and the end of all.
    assert_eq!(cuts, 25);
}

#[test]
fn what_the_person_stopped_goes_on_too() {
    let folder = Folder::new("stopped");
    let slow = if cfg!(windows) {
        "if exist go (echo went) else (echo going& ping -n 60 127.0.0.1 >NUL)"
    } else {
        "if [ -e go ]; then echo went; else echo going; sleep 60; fi"
    };
    let steps = vec![
        step("a", &[], 0),
        Step {
            needs: vec![0],
            ..Step::new("slow", Act::Command(slow.into()))
        },
        step("end", &[1], 0),
    ];
    let (stop, all) = (AtomicBool::new(false), workflow(steps));
    let mut told = 0;
    let over = runs(&folder, &all, &stop, &mut || {
        told += 1;
        // The second one has started.
        if told == 6 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(over.steps[1].how, How::Stopped);
    let past = folder.book().all().remove(0);
    assert_eq!(past.stands, Stands::Over);
    assert!(past.can_resume());
    assert_eq!(past.cut_at(), Some(1));
    std::fs::write(folder.shop().join("go"), "").unwrap();
    let over = resumes(&folder, &past);
    assert!(over.passed(), "{over:?}");
    assert_eq!(ran(&folder.shop(), "a"), 1);
    let past = folder.book().all().remove(0);
    assert!(!past.can_resume());
    assert_eq!(past.steps[1].said, ["went"]);
    // One run, not two.
    assert_eq!(folder.book().all().len(), 1);
}

/// What breaks a rule of the architecture comes back as it was told, its
/// file and its reason apart: the window says it in the language of today.
#[test]
fn a_broken_rule_comes_back_as_it_was() {
    let folder = Folder::new("rules");
    let writes = |path: &str, text: &str| {
        let path = folder.0.join("shop").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    writes("ui/window.py", "from base.table import rows\n");
    writes("base/table.py", "rows = []\n");
    let rule =
        "format = 1\n[[rule]]\nfrom = [\"ui\"]\nnever = [\"base\", \"gone\"]\nwhy = \"No.\"\n";
    writes(".vyron/architecture.toml", rule);
    let all = workflow(vec![Step::new("a", Act::Check(Check::Architecture))]);
    let over = runs(&folder, &all, &AtomicBool::new(false), &mut || {});
    assert!(matches!(over.steps[0].how, How::Found(_, 2)), "{over:?}");
    let past = folder.book().all().remove(0);
    assert_eq!(
        past.steps[0].left.as_ref().map(|left| &left.how),
        Some(&over.steps[0].how)
    );
}

#[test]
fn the_last_lines_are_kept_without_their_secrets() {
    let folder = Folder::new("said");
    // Made here: no secret is written in the code.
    let key = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    let many = if cfg!(windows) {
        format!("(for /L %i in (1,1,300) do @echo line %i)& echo token={key}")
    } else {
        format!("for i in $(seq 300); do echo line $i; done; echo token={key}")
    };
    let all = workflow(vec![Step::new("a", Act::Command(many))]);
    let _ = runs(&folder, &all, &AtomicBool::new(false), &mut || {});
    let past = folder.book().all().remove(0);
    let step = &past.steps[0];
    assert!(step.cut);
    assert_eq!(step.said.len(), 200);
    assert_eq!(step.said[0].trim(), "line 102");
    let last = step.said.last().unwrap();
    assert!(last.starts_with("token=") && !last.contains(&key), "{last}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in std::fs::read_dir(folder.0.join("runs")).unwrap() {
            let mode = file.unwrap().metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "others can read it");
        }
    }
}

#[test]
fn one_that_runs_is_let_alone() {
    let folder = Folder::new("alone");
    let all = workflow(vec![step("a", &[], 0)]);
    let book = folder.book();
    let pen = book.start(&all).unwrap();
    let past = book.all().remove(0);
    assert_eq!(past.stands, Stands::Runs);
    assert!(!past.can_resume());
    let refused = book.resume(&past).map(|_| ()).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(book.erase().unwrap(), 0);
    drop(pen);
    // Its VYRON is gone: seen by two windows, one of them goes on with it.
    let past = book.all().remove(0);
    assert_eq!(past.stands, Stands::Interrupted);
    assert_eq!(past.cut_at(), Some(0));
    assert!(resumes(&folder, &past).passed());
    let refused = book.resume(&past).map(|_| ()).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(ran(&folder.shop(), "a"), 1);
    assert_eq!(book.erase().unwrap(), 1);
    assert!(book.all().is_empty());
    let left = std::fs::read_dir(folder.0.join("runs")).unwrap().count();
    assert_eq!(left, 0);
}

#[test]
fn only_the_last_ones_are_kept_and_those_of_a_newer_vyron_are_not_touched() {
    let folder = Folder::new("many");
    let all = workflow(vec![]);
    let newer = folder.0.join("runs/0000000000001-newer.jsonl");
    std::fs::create_dir_all(newer.parent().unwrap()).unwrap();
    let text = "{\"run\":{\"v\":2,\"planet\":\"earth\"}}\n";
    std::fs::write(&newer, text).unwrap();
    for _ in 0..53 {
        let _ = runs(&folder, &all, &AtomicBool::new(false), &mut || {});
    }
    let there = folder.book().all();
    // The newer one takes no place, for it is the oldest.
    assert_eq!(there.len(), 50);
    assert!(there.is_sorted_by_key(|past| std::cmp::Reverse(past.at)));
    assert_eq!(std::fs::read_to_string(&newer).unwrap(), text);
}

#[test]
fn a_file_changed_since_is_told_and_another_workflow_is_not_the_same() {
    let folder = Folder::new("changed");
    let all = workflow(vec![step("a", &[], 0)]);
    drop(folder.book().start(&all).unwrap());
    let past = folder.book().all().remove(0);
    let never = AtomicBool::new(false);
    let changed = || past.changed_since(&folder.shop(), &Exclude::default(), &never);
    assert_eq!(changed(), None);
    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(folder.shop().join("cart.py"), "x = 1\n").unwrap();
    assert_eq!(changed(), Some("cart.py".into()));
    let mut moved = all.clone();
    (moved.line, moved.steps[0].line) = (12, 14);
    assert!(past.is_of(&moved));
    moved.steps[0].tries = 2;
    assert!(!past.is_of(&moved));
}

#[test]
fn what_was_agreed_to_is_asked_again_once_cut() {
    let folder = Folder::new("agreed");
    let all = workflow(vec![
        step("a", &[], 0),
        Step {
            ask: Some("Publish?".into()),
            keys: vec!["TOKEN".into()],
            ..step("b", &[0], 0)
        },
    ]);
    // Nobody is there: refused, and the key would have been missing.
    let over = runs(&folder, &all, &AtomicBool::new(false), &mut || {});
    assert_eq!(over.steps[1].how, How::Refused);
    let past = folder.book().all().remove(0);
    assert_eq!(past.workflow.steps[1].ask, all.steps[1].ask);
    assert_eq!(past.workflow.steps[1].keys, all.steps[1].keys);
    assert_eq!(past.over().unwrap().steps[1].how, How::Refused);
    assert!(past.can_resume(), "the person can change their mind");
    assert_eq!(past.cut_at(), Some(1));
    let over = resumes(&folder, &past);
    assert_eq!(over.steps[1].how, How::Refused, "asked again");
    assert_eq!((ran(&folder.shop(), "a"), ran(&folder.shop(), "b")), (1, 0));
}
