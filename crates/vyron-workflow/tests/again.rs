//! What is kept says where it comes from, and is made again from there.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use vyron_artifacts::{Origin, Other, Shelf, Version, What, compare};
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Again, Answers, Doing, FILE, How, Keys, Remade, Unmade, With, again, read, run,
};

struct Shop(PathBuf);

const COPY: &str = if cfg!(windows) { "copy /y" } else { "cp" };

/// A workflow with these steps.
fn text(steps: &[&str]) -> String {
    let mut text = "format = 1\n[[workflow]]\nid = \"release\"\n".to_owned();
    for step in steps {
        text += &format!("[[workflow.step]]\n{step}\n");
    }
    text
}

fn build() -> String {
    format!("id = \"build\"\nrun = '{COPY} source app'\nkeep = [\"app\"]")
}

impl Shop {
    /// In a folder of its repository, when it is given one.
    fn new(name: &str, steps: &[&str]) -> Shop {
        let base = std::env::temp_dir().join(format!("vyron-wfa-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("shop")).unwrap();
        let shop = Shop(base);
        shop.git(&["init", "-q"]);
        shop.git(&["config", "core.autocrlf", "false"]);
        shop.writes(FILE, &text(steps));
        shop.writes("source", "one");
        shop.commits();
        shop
    }

    fn root(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn shelf(&self) -> Shelf {
        Shelf::new(self.0.join("kept"))
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    fn commits(&self) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "-m", "one"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn writes(&self, file: &str, text: &str) {
        std::fs::write(self.root().join(file), text).unwrap();
    }

    /// Runs the workflow; the version its last step kept.
    fn builds(&self) -> Version {
        self.builds_in("")
    }

    fn builds_in(&self, folder: &str) -> Version {
        let root = self.root().join(folder);
        let text = std::fs::read_to_string(root.join(FILE)).unwrap();
        let workflow = read(&text, &[]).unwrap().remove(0);
        let answers = Answers::default();
        let keys = Keys::from_iter([("KEY".to_owned(), "a value".to_owned())]);
        let with = With {
            root: &root,
            exclude: &Exclude::default(),
            may: &|| true,
            keys: &keys,
            answers: Some(&answers),
            passed: None,
            shelf: Some(&self.shelf()),
            wall: None,
            room: None,
            checks: None,
            told: &[],
        };
        let go = AtomicBool::new(false);
        let over = run(&workflow, &with, &go, &mut |said| {
            if let vyron_workflow::Said::Asks(at) = said {
                answers.person_says(at, true);
            }
        });
        assert!(over.passed(), "{over:?}");
        let id = over.steps.last().unwrap().kept;
        let mut all = self.shelf().all().0.into_iter();
        all.find(|v| Some(v.id) == id).unwrap()
    }

    fn again(&self, version: &Version, before: bool) -> (Result<Remade, Unmade>, Vec<Doing>) {
        self.again_in("", version, before)
    }

    fn again_in(
        &self,
        folder: &str,
        version: &Version,
        before: bool,
    ) -> (Result<Remade, Unmade>, Vec<Doing>) {
        let mut said = Vec::new();
        let what = Again {
            version,
            shelf: &self.shelf(),
            root: &self.root().join(folder),
            exclude: &Exclude::default(),
            may: &|| true,
            wall: None,
            before,
        };
        let state = self.git(&["status", "--porcelain"]);
        let done = again(&what, &AtomicBool::new(false), &mut |doing| {
            said.push(doing)
        });
        // Nothing is left of it, and the project did not change.
        assert!(!self.shelf().aside().exists());
        assert_eq!(self.git(&["status", "--porcelain"]), state);
        (done, said)
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn origin(version: &Version) -> &Origin {
    version.last().origin.as_ref().unwrap()
}

#[test]
fn it_says_its_commit_its_commands_and_what_was_in_no_commit() {
    let get = "id = \"get\"\nrun = \"git --version && echo got\"";
    let shop = Shop::new("says", &[get, &build()]);
    let commit = shop.git(&["rev-parse", "HEAD"]);
    let version = shop.builds();
    let from = origin(&version);
    assert_eq!(from.commit.as_deref(), Some(&*commit));
    // What it makes is not a file someone forgot.
    assert!((from.unsaved.is_empty(), from.unsaved_in_all) == (true, 0));
    let commands: Vec<_> = from.commands.iter().map(|ran| &*ran.step).collect();
    assert_eq!(commands, ["get", "build"]);
    assert_eq!(from.commands[1].command, format!("{COPY} source app"));
    assert!(from.system.starts_with(std::env::consts::OS));
    // Not run to know what it is, but known.
    let git = from.tools.iter().find(|tool| tool.name == "git").unwrap();
    assert!(git.version.as_ref().unwrap().starts_with("sha256 "));
    shop.writes("source", "two");
    shop.writes("notes", "new");
    let version = shop.builds();
    assert_eq!(origin(&version).unsaved, ["notes", "source"]);
    // Outside of a repository, the rest is said.
    std::fs::remove_dir_all(shop.root().join(".git")).unwrap();
    shop.writes("source", "three");
    let version = shop.builds();
    let from = origin(&version);
    assert_eq!((&from.commit, from.unsaved_in_all), (&None, 0));
    assert_eq!(from.commands.len(), 2);
}

/// The proof of the roadmap, its first half.
#[test]
fn made_again_from_its_commit_it_is_the_same() {
    let shop = Shop::new("same", &[&build()]);
    let version = shop.builds();
    // The project went on since.
    shop.writes("source", "two");
    shop.writes(FILE, &text(&["id = \"build\"\nrun = \"exit 1\""]));
    shop.commits();
    shop.writes("source", "three");
    let (done, said) = shop.again(&version, false);
    let done = done.unwrap();
    assert_eq!(done.version.id, version.id);
    assert_eq!((done.others, done.more), (Vec::new(), false));
    assert_eq!(said[..2], [Doing::Copies, Doing::Step("build".into())]);
    // Nothing was added to what is kept.
    assert_eq!(shop.shelf().all().0, [version]);
}

/// The proof of the roadmap, its second half.
#[test]
fn what_differs_is_told_with_what_was_not_the_same() {
    let shop = Shop::new("differs", &[&build()]);
    shop.writes("source", "changed");
    let version = shop.builds();
    let done = shop.again(&version, false).0.unwrap();
    assert_ne!(done.version.id, version.id);
    let what = compare(&version, &done.version).remove(0).what;
    assert_eq!(what, What::Changed(7, 3));
    assert_eq!(done.others, [Other::Unsaved(1)]);
    // The command was not the one of the commit either.
    let other = build()
        .replace("source app", FILE)
        .replace("run = '", "run = 'echo x> app && ");
    let other = other.replace(&format!("&& {COPY} {FILE}"), "&& echo made");
    shop.writes(FILE, &text(&[&other]));
    let version = shop.builds();
    let others = shop.again(&version, false).0.unwrap().others;
    assert_eq!(others[0], Other::Unsaved(2));
    assert!(matches!(&others[1], Other::Command(step, Some(_), Some(_)) if step == "build"));
}

#[test]
fn a_step_that_needs_the_others_has_them() {
    let steps = [
        "id = \"look\"\nrun = \"exit 0\"\nfiles = [\"source\"]".to_owned(),
        "id = \"key\"\nrun = \"exit 0\"\nkeys = [\"KEY\"]".to_owned(),
        "id = \"asks\"\nrun = \"exit 0\"\nask = \"Publish?\"".to_owned(),
        format!("id = \"first\"\nrun = '{COPY} source middle'"),
        build().replace("source app", "middle app"),
    ];
    let steps: Vec<&str> = steps.iter().map(String::as_str).collect();
    let shop = Shop::new("needs", &steps);
    let version = shop.builds();
    std::fs::remove_file(shop.root().join("middle")).unwrap();
    let steps_of = |said: Vec<Doing>| -> Vec<String> {
        let steps = said.into_iter().filter_map(|doing| match doing {
            Doing::Step(name) => Some(name),
            Doing::Copies | Doing::Line(_) => None,
        });
        steps.collect()
    };
    // Alone it fails: the others are done too, but those that make nothing,
    // or that only the person starts.
    let (done, said) = shop.again(&version, false);
    let done = done.unwrap();
    assert_eq!((done.version.id, done.more), (version.id, false));
    assert_eq!(steps_of(said), ["build", "first", "build"]);
    let (done, said) = shop.again(&version, true);
    assert_eq!(done.unwrap().version.id, version.id);
    assert_eq!(steps_of(said), ["first", "build"]);
}

#[test]
fn what_cannot_be_made_again_says_why() {
    let shop = Shop::new("cannot", &[&build()]);
    let version = shop.builds();
    let why = |shop: &Shop, version: &Version| shop.again(version, false).0.unwrap_err();
    // It was not made as this file says, or it is not to be done alone.
    let fails = build().replace("source", "missing");
    let asks = format!("{}\nask = \"Sign?\"", build());
    let key = format!("{}\nkeys = [\"KEY\"]", build());
    for (steps, expected) in [
        (
            vec!["id = \"other\"\nrun = \"exit 0\""],
            Unmade::NoStep("build".into()),
        ),
        (vec![&*asks], Unmade::Asks),
        (vec![&*key], Unmade::Key("KEY".into())),
        (
            vec![&*fails],
            Unmade::Broke("build".into(), How::Failed(Some(1))),
        ),
    ] {
        shop.writes(FILE, &text(&steps));
        let commit = shop.commits();
        let mut version = version.clone();
        version.made[0].origin.as_mut().unwrap().commit = Some(commit);
        assert_eq!(why(&shop, &version), expected);
    }
    shop.writes(FILE, "format = 1\nwhat = 2\n");
    let mut other = version.clone();
    let from = other.made[0].origin.as_mut().unwrap();
    from.commit = Some(shop.commits());
    assert!(matches!(why(&shop, &other), Unmade::Faulty(_)));
    shop.git(&["rm", "-q", FILE]);
    let from = other.made[0].origin.as_mut().unwrap();
    from.commit = Some(shop.commits());
    assert_eq!(why(&shop, &other), Unmade::NoFile);
    let gone = "0".repeat(40);
    other.made[0].origin.as_mut().unwrap().commit = Some(gone.clone());
    assert_eq!(why(&shop, &other), Unmade::Gone(gone));
    other.made[0].origin = None;
    assert_eq!(why(&shop, &other), Unmade::NoCommit);
    // Stopped, or taken by another window: nothing is left, nothing is taken.
    let what = Again {
        version: &version,
        shelf: &shop.shelf(),
        root: &shop.root(),
        exclude: &Exclude::default(),
        may: &|| true,
        wall: None,
        before: false,
    };
    let stopped = again(&what, &AtomicBool::new(true), &mut |_| {});
    assert_eq!(stopped, Err(Unmade::Stopped));
    let held = shop.shelf().holds_aside().unwrap();
    let busy = again(&what, &AtomicBool::new(false), &mut |_| {});
    assert_eq!(busy, Err(Unmade::Busy));
    drop(held);
    assert!(again(&what, &AtomicBool::new(false), &mut |_| {}).is_ok());
}

/// A project that is a folder of a larger repository.
#[test]
fn a_folder_of_a_repository_is_made_again_in_its_place() {
    let shop = Shop::new("inside", &[&build()]);
    let inside = shop.root().join("web/shop");
    std::fs::create_dir_all(&inside).unwrap();
    let above = format!("id = \"build\"\nrun = '{COPY} \"../../source\" app'\nkeep = [\"app\"]");
    let above = if cfg!(windows) {
        above.replace("../../", "..\\..\\")
    } else {
        above
    };
    std::fs::write(inside.join(FILE), text(&[&above])).unwrap();
    shop.commits();
    std::fs::write(inside.join("note"), "new").unwrap();
    shop.writes("beside", "new");
    let version = shop.builds_in("web/shop");
    assert_eq!(origin(&version).unsaved, ["beside", "note"]);
    let done = shop.again_in("web/shop", &version, false).0.unwrap();
    assert_eq!(done.version.id, version.id);
}
