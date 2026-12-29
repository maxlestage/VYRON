//! What a step makes is kept once it passed, and nothing goes on without it.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use vyron_artifacts::{Shelf, Stands, Version};
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Act, Book, Files, How, Keys, Left, Step, Unkept, With, Workflow, Wrong, read, run,
};

struct Shop(PathBuf);

impl Shop {
    fn new(name: &str) -> Shop {
        let root = std::env::temp_dir().join(format!("vyron-wfk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("shop")).unwrap();
        Shop(root)
    }

    fn root(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn shelf(&self) -> Shelf {
        Shelf::new(self.0.join("kept"))
    }

    fn writes(&self, file: &str, text: &str) {
        std::fs::write(self.root().join(file), text).unwrap();
    }

    fn runs(&self, steps: &[Step]) -> Vec<Left> {
        self.runs_with(steps, Some(&self.shelf()), &mut |_| {})
    }

    /// Runs these steps as the window does, and keeps the run.
    fn runs_with(
        &self,
        steps: &[Step],
        shelf: Option<&Shelf>,
        each: &mut dyn FnMut(&vyron_workflow::Said),
    ) -> Vec<Left> {
        let workflow = Workflow {
            id: "release".into(),
            name: "Release".into(),
            line: 1,
            steps: steps.to_vec(),
            at_once: Some(1),
            start: Vec::new(),
            target: None,
            goes_back: false,
        };
        let mut pen = Book::new(self.0.join("runs")).start(&workflow).unwrap();
        let passed = pen.passed();
        let with = With {
            root: &self.root(),
            exclude: &Exclude::default(),
            may: &|| true,
            keys: &Keys::default(),
            answers: None,
            passed: Some(&passed),
            shelf,
            wall: None,
            room: None,
            checks: None,
            told: &[],
        };
        let mut over = run(&workflow, &with, &AtomicBool::new(false), &mut |said| {
            each(&said);
            pen.hear(&said);
        });
        pen.over(&mut over).unwrap();
        over.steps
    }

    /// The versions kept, the last made first.
    fn versions(&self) -> Vec<Version> {
        let (all, damaged) = self.shelf().all();
        assert_eq!(damaged, 0);
        all
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn files(names: &[&str]) -> Files {
    Files::new(names.iter().map(|name| (*name).to_owned()).collect())
}

/// Copies a file of the project: a build, on every system.
fn build() -> Step {
    let copy = if cfg!(windows) { "copy /y" } else { "cp" };
    Step {
        keep: files(&["app*", "!app.log"]),
        ..Step::new("build", Act::Command(format!("{copy} source app")))
    }
}

fn after(step: &str) -> Step {
    Step {
        needs: vec![0],
        ..Step::new(step, Act::Command(format!("echo {step}")))
    }
}

#[test]
fn each_build_is_a_version_that_the_next_one_does_not_take_away() {
    let shop = Shop::new("each");
    shop.writes("app.log", "not of the build");
    let mut ids = Vec::new();
    for text in ["one", "two", "one"] {
        shop.writes("source", text);
        let left = shop.runs(&[build(), after("publish")]);
        assert_eq!(left[0].how, How::Passed, "{left:?}");
        assert_eq!(left[1].kept, None);
        ids.push(left[0].kept.unwrap());
    }
    // The same content is the same version, made twice.
    assert_eq!(ids[0], ids[2]);
    let all = shop.versions();
    let made: Vec<_> = all.iter().map(|v| (v.id, v.made.len())).collect();
    assert_eq!(made, [(ids[0], 2), (ids[1], 1)]);
    let paths: Vec<&str> = all[0].files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["app"]);
    let last = all[0].last();
    assert_eq!((&*last.workflow, &*last.step), ("release", "build"));
    // What the first build made is not in the project when the second is.
    let to = shop.0.join("given");
    let go = AtomicBool::new(false);
    shop.shelf().give(&all[1], &to, &go).unwrap();
    assert_eq!(std::fs::read_to_string(to).unwrap(), "two");
    let stands = Shelf::stands(&all[1], &shop.root(), &go).unwrap();
    assert_eq!(stands, [Stands::Other]);
    // The history says which one it was.
    let past = Book::new(shop.0.join("runs")).all();
    let kept = past.iter().map(|p| p.steps[0].left.as_ref().unwrap().kept);
    assert_eq!(
        kept.collect::<Vec<_>>(),
        [Some(ids[2]), Some(ids[1]), Some(ids[0])]
    );
}

/// Before the next step starts, that may write over it.
#[test]
fn it_is_kept_before_anything_else_starts() {
    let shop = Shop::new("before");
    shop.writes("source", "one");
    let shelf = shop.shelf();
    let mut then = None;
    shop.runs_with(&[build(), after("clean")], Some(&shelf), &mut |said| {
        if matches!(said, vyron_workflow::Said::Starts(1)) {
            then = Some(shelf.all().0.len());
        }
    });
    assert_eq!(then, Some(1));
}

#[test]
fn what_cannot_be_kept_stops_what_comes_after() {
    let shop = Shop::new("cannot");
    shop.writes("source", "one");
    let gone = Step {
        keep: files(&["app", "app.sig"]),
        ..build()
    };
    let left = shop.runs(&[gone.clone(), after("publish")]);
    let why = How::Unkept(Unkept::Nothing("app.sig".into()));
    assert_eq!((&left[0].how, left[0].kept), (&why, None));
    assert_eq!(left[1].how, How::Skipped(0));
    assert!(shop.versions().is_empty());
    // Read again from the history, it says the same.
    let past = Book::new(shop.0.join("runs")).all();
    assert_eq!(past[0].steps[0].left.as_ref().unwrap().how, why);
    assert!(!past[0].can_resume());
    // Nothing is kept on this computer.
    let left = shop.runs_with(&[build(), after("publish")], None, &mut |_| {});
    assert_eq!(left[0].how, How::Unkept(Unkept::NoPlace));
    // A build that fails keeps nothing, and says only that.
    let fails = Step {
        act: Act::Command("exit 3".into()),
        ..gone
    };
    let left = shop.runs(&[fails]);
    assert_eq!(left[0].how, How::Failed(Some(3)));
}

/// A link may lead to a file of the person.
#[cfg(unix)]
#[test]
fn a_link_is_not_kept() {
    let shop = Shop::new("link");
    let key = shop.0.join("key");
    std::fs::write(&key, "of the person").unwrap();
    let step = Step {
        keep: files(&["app"]),
        ..Step::new("build", Act::Command("ln -s ../key app".into()))
    };
    let left = shop.runs(&[step]);
    assert_eq!(left[0].how, How::Unkept(Unkept::Unread("app".into())));
    assert!(shop.versions().is_empty());
}

#[test]
fn a_step_that_is_not_done_again_still_has_its_version() {
    let shop = Shop::new("again");
    let app = shop.root().join("app");
    shop.writes("source", "one");
    let step = Step {
        files: files(&["source"]),
        ..build()
    };
    let steps = [step];
    let how = |shop: &Shop| {
        let left = shop.runs(&steps).remove(0);
        (matches!(left.how, How::Unchanged(_)), left.kept)
    };
    let (_, first) = how(&shop);
    assert!(first.is_some());
    for _ in 0..3 {
        assert_eq!(how(&shop), (true, first));
    }
    // It was made once.
    assert_eq!(shop.versions()[0].made.len(), 1);
    // Forgotten by the person, it is there again.
    shop.shelf().forget(first.unwrap()).unwrap();
    assert_eq!(how(&shop), (true, first));
    assert_eq!(shop.versions().len(), 1);
    // Changed or gone since: it is made again, not kept as it is.
    std::fs::write(&app, "by hand").unwrap();
    assert_eq!(how(&shop), (false, first));
    std::fs::remove_file(&app).unwrap();
    assert_eq!(how(&shop), (false, first));
    assert_eq!(shop.versions().len(), 1);
}

#[test]
fn the_file_says_what_to_keep() {
    let text = |more: &str| {
        format!("format = 1\n[[workflow]]\nid = \"w\"\n[[workflow.step]]\nid = \"a\"\n{more}\n")
    };
    let one = |more: &str| read(&text(more), &[]).unwrap().remove(0).steps.remove(0);
    let step = one("run = \"x\"\nkeep = [\"dist\", \"!dist/tmp\"]");
    assert_eq!(step.keep, files(&["dist", "!dist/tmp"]));
    // With a key, as to sign, or once the person agreed: it is only kept.
    let step = one("run = \"x\"\nkeep = [\"dist\"]\nask = \"Sign?\"\nkeys = [\"KEY\"]");
    assert!(!step.keep.is_empty());
    for (more, wrong) in [
        (
            "check = \"secrets\"\nkeep = [\"a\"]",
            Wrong::OnlyCommand("keep"),
        ),
        (
            "run = \"x\"\nkeep = [\"../a\"]",
            Wrong::BadValue(
                "keep",
                "../a".into(),
                "src, *.toml, **/*.rs, !target…".into(),
            ),
        ),
    ] {
        let faults = read(&text(more), &[]).unwrap_err();
        assert_eq!((faults[0].line, &faults[0].what), (7, &wrong));
    }
}
