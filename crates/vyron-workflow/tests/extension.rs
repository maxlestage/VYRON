//! A step done by a command of an extension: it fails, stops and goes on as
//! the others, and it is not done again when nothing changed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_core::checks::{Checked, Checks, Problem};
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Act, Before, Book, Doubt, Files, Found, How, Keys, Over, Pen, Said, Seen, Step, Unable, Why,
    With, Workflow, go_on,
};

const COMMAND: &str = "nora.names/check";

/// An extension that finds the lines that say `bad`.
#[derive(Default)]
struct Names {
    /// What tells its version; none for one that is always run.
    print: Mutex<Option<String>>,
    /// The files it was given, each time.
    given: Mutex<Vec<Option<Vec<String>>>>,
    /// It stops itself, as the person would.
    stops: bool,
    /// It is not there.
    absent: AtomicBool,
    root: PathBuf,
}

impl Checks for Names {
    fn all(&self) -> Vec<(String, String)> {
        vec![(COMMAND.into(), "Names · Check".into())]
    }

    fn print(&self, _: &str) -> Option<String> {
        self.print.lock().unwrap().clone()
    }

    fn check(
        &self,
        command: &str,
        files: Option<&[PathBuf]>,
        stop: &AtomicBool,
        say: &mut dyn FnMut(String),
    ) -> Checked {
        assert_eq!(command, COMMAND);
        if self.absent.load(Ordering::SeqCst) {
            return Checked::Unable("not installed".into());
        }
        let name = |file: &PathBuf| file.display().to_string().replace('\\', "/");
        let named = files.map(|files| files.iter().map(name).collect());
        self.given.lock().unwrap().push(named);
        say("one\ntwo".into());
        if self.stops {
            stop.store(true, Ordering::SeqCst);
            return Checked::Stopped;
        }
        let mut found = Vec::new();
        for file in files.unwrap_or_default() {
            let text = std::fs::read_to_string(self.root.join(file)).unwrap();
            let bad = text.lines().enumerate().filter(|(_, l)| l.contains("bad"));
            found.extend(bad.map(|(at, line)| Problem {
                file: file.clone(),
                line: at + 1,
                what: format!("a name: {line}"),
            }));
        }
        Checked::Over(found)
    }
}

struct Shop(PathBuf);

impl Shop {
    fn new(name: &str) -> Shop {
        let root = std::env::temp_dir().join(format!("vyron-wfx-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let shop = Shop(root);
        shop.writes("src/a.py", "good\n");
        shop.writes("src/b.py", "good\nbad = 1\n");
        shop
    }

    fn root(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn writes(&self, file: &str, text: &str) {
        let file = self.root().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn book(&self) -> Book {
        Book::new(self.0.join("runs"))
    }

    fn names(&self) -> Names {
        Names {
            print: Mutex::new(Some("1.0.0".into())),
            root: self.root(),
            ..Names::default()
        }
    }

    fn runs(&self, workflow: &Workflow, checks: Option<&dyn Checks>) -> (Over, Vec<String>) {
        let pen = self.book().start(workflow).unwrap();
        self.goes(workflow, (pen, Before::default()), checks)
    }

    fn goes(
        &self,
        workflow: &Workflow,
        (mut pen, before): (Pen, Before),
        checks: Option<&dyn Checks>,
    ) -> (Over, Vec<String>) {
        let passed = pen.passed();
        let with = With {
            root: &self.root(),
            exclude: &Exclude::default(),
            may: &|| true,
            keys: &Keys::default(),
            answers: None,
            passed: Some(&passed),
            shelf: None,
            wall: None,
            room: None,
            checks,
            told: &[],
        };
        let mut lines = Vec::new();
        let stop = AtomicBool::new(false);
        let mut over = go_on(workflow, &with, before, &stop, &mut |said| {
            pen.hear(&said);
            if let Said::Line(_, line) = said {
                lines.push(line);
            }
        });
        pen.over(&mut over).unwrap();
        (over, lines)
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The names looked at in these files, then a step that waits for it.
fn workflow(files: &[&str]) -> Workflow {
    let files = files.iter().map(|name| (*name).to_owned()).collect();
    Workflow {
        id: "w".into(),
        name: "All".into(),
        line: 1,
        steps: vec![
            Step {
                files: Files::new(files),
                ..Step::new("names", Act::Extension(COMMAND.into()))
            },
            Step {
                needs: vec![0],
                ..Step::new("after", Act::Command("echo after>> after.ran".into()))
            },
        ],
        at_once: None,
        start: Vec::new(),
        target: None,
        goes_back: false,
    }
}

fn ran(root: &Path) -> usize {
    std::fs::read_to_string(root.join("after.ran")).map_or(0, |text| text.lines().count())
}

#[test]
fn what_it_finds_makes_the_step_fail_and_is_kept_without_its_secrets() {
    let shop = Shop::new("fails");
    let names = shop.names();
    let key = format!("ghp_{}", "a1B2".repeat(9));
    shop.writes("src/b.py", &format!("good\nbad = \"{key}\"\n"));
    let all = workflow(&["src/*.py"]);
    let (over, lines) = shop.runs(&all, Some(&names));
    let one = Found {
        file: PathBuf::from("src").join("b.py"),
        line: 2,
        why: Why::Said(format!("a name: bad = \"{key}\"")),
    };
    assert_eq!(over.steps[0].how, How::Found(vec![one], 1));
    assert_eq!(over.steps[1].how, How::Skipped(0));
    assert_eq!(ran(&shop.root()), 0);
    assert_eq!(lines, ["one", "two"], "a line each");
    let given = names.given.lock().unwrap().clone();
    assert_eq!(given, [Some(vec!["src/a.py".into(), "src/b.py".into()])]);

    let past = shop.book().all().remove(0);
    let left = past.steps[0].left.as_ref().unwrap();
    let How::Found(found, 1) = &left.how else {
        panic!("{left:?}")
    };
    let Why::Said(said) = &found[0].why else {
        panic!("{found:?}")
    };
    assert!(said.starts_with("a name") && !said.contains(&key), "{said}");
    assert_eq!(past.workflow.steps[0].act, all.steps[0].act);
    assert!(!past.can_resume(), "it was looked at to its end");
}

#[test]
fn it_is_done_again_only_when_a_file_or_the_extension_changed() {
    let shop = Shop::new("same");
    shop.writes("src/b.py", "good\n");
    let names = shop.names();
    let all = workflow(&["src"]);
    let how = || shop.runs(&all, Some(&names)).0.steps[0].how.clone();
    assert_eq!(how(), How::Passed);
    assert!(matches!(how(), How::Unchanged(_)));
    *names.print.lock().unwrap() = Some("1.1.0".into());
    assert_eq!(how(), How::Passed, "another version may find more");
    assert!(matches!(how(), How::Unchanged(_)));
    shop.writes("src/b.py", "fine\n");
    assert_eq!(how(), How::Passed);
    // One that reads more than these files is never spared.
    *names.print.lock().unwrap() = None;
    assert_eq!(how(), How::Passed);
    assert_eq!(how(), How::Passed);
    assert_eq!(names.given.lock().unwrap().len(), 5);
}

#[test]
fn stopped_or_not_installed_it_goes_on_later() {
    let shop = Shop::new("later");
    shop.writes("src/b.py", "good\n");
    let all = workflow(&["src"]);
    let stops = Names {
        stops: true,
        ..shop.names()
    };
    let (over, _) = shop.runs(&all, Some(&stops));
    assert_eq!(over.steps[0].how, How::Stopped);

    let names = shop.names();
    names.absent.store(true, Ordering::SeqCst);
    let resumes = |checks: &dyn Checks| {
        let past = shop.book().all().remove(0);
        assert!(past.can_resume());
        let given = shop.book().resume(&past).unwrap();
        shop.goes(&past.workflow, given, Some(checks)).0
    };
    let over = resumes(&names);
    let why = Unable::Said("not installed".into());
    assert_eq!(over.steps[0].how, How::Unable(why));
    assert_eq!(ran(&shop.root()), 0);

    names.absent.store(false, Ordering::SeqCst);
    let over = resumes(&names);
    assert_eq!(over.steps[0].how, How::Passed);
    assert_eq!(over.steps[1].how, How::Passed);
    assert_eq!(ran(&shop.root()), 1);
}

#[test]
fn it_never_passes_without_having_looked() {
    let shop = Shop::new("never");
    let names = shop.names();
    let left = |files: &[&str], checks| shop.runs(&workflow(files), checks).0.steps[0].clone();
    let nobody = left(&["src"], None);
    assert_eq!(nobody.how, How::Unable(Unable::Nobody));
    let nothing = left(&["lib/*.py"], Some(&names as &dyn Checks));
    let why = Unable::Nothing("lib/*.py".into());
    assert_eq!(nothing.how, How::Unable(why));
    assert_eq!(nothing.seen, Seen::Doubt(Doubt::Nothing("lib/*.py".into())));
    assert!(names.given.lock().unwrap().is_empty());
    // Without files, it is run once, on none.
    assert_eq!(left(&[], Some(&names)).how, How::Passed);
    assert_eq!(*names.given.lock().unwrap(), [None]);
}
