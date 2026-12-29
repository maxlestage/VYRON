//! A step whose files did not change is not done again; in doubt, it is.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Act, Book, Doubt, Files, How, Keys, Left, Seen, Step, When, With, Workflow, Wrong, read, run,
};

struct Shop(PathBuf);

impl Shop {
    fn new(name: &str) -> Shop {
        let root = std::env::temp_dir().join(format!("vyron-wfu-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let shop = Shop(root);
        shop.writes("src/cart.py", "TOTAL = 1\n");
        shop.writes("src/deep/price.py", "PRICE = 2\n");
        shop.writes("docs/guide.md", "# Cart\n");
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

    /// Runs these steps as the window does, and keeps the run.
    fn runs(&self, steps: &[Step]) -> Vec<Left> {
        self.runs_with(steps, true)
    }

    fn runs_with(&self, steps: &[Step], unless_same: bool) -> Vec<Left> {
        let workflow = Workflow {
            id: "w".into(),
            name: "All".into(),
            line: 1,
            steps: steps.to_vec(),
            at_once: Some(1),
            start: Vec::new(),
            target: None,
            goes_back: false,
        };
        let mut pen = self.book().start(&workflow).unwrap();
        let passed = unless_same.then(|| pen.passed());
        let with = With {
            root: &self.root(),
            exclude: &Exclude::default(),
            may: &|| true,
            keys: &Keys::default(),
            answers: None,
            passed: passed.as_ref(),
            shelf: None,
            wall: None,
            room: None,
            checks: None,
            told: &[],
        };
        let mut over = run(&workflow, &with, &AtomicBool::new(false), &mut |said| {
            pen.hear(&said)
        });
        pen.over(&mut over).unwrap();
        over.steps
    }

    /// The steps that these runs did, by their name.
    fn did(&self, steps: &[Step]) -> Vec<String> {
        let left = self.runs(steps);
        let done = steps.iter().zip(&left).filter(|(_, left)| {
            let same = matches!(left.how, How::Unchanged(_));
            assert!(same || left.how == How::Passed, "{left:?}");
            assert_eq!(left.tries, u32::from(!same));
            !same
        });
        done.map(|(step, _)| step.id.clone()).collect()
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

/// A step that reads these files.
fn step(id: &str, reads: &[&str]) -> Step {
    Step {
        files: files(reads),
        ..Step::new(id, Act::Command(format!("echo {id}")))
    }
}

fn three() -> [Step; 3] {
    [
        step("tests", &["src"]),
        step("prices", &["src/deep/*.py"]),
        step("guide", &["docs/**/*.md"]),
    ]
}

#[test]
fn one_file_that_changes_runs_the_steps_that_read_it_and_no_other() {
    let shop = Shop::new("one");
    assert_eq!(shop.did(&three()), ["tests", "prices", "guide"]);
    assert!(shop.did(&three()).is_empty());
    assert!(
        shop.did(&three()).is_empty(),
        "again after one that did nothing"
    );
    shop.writes("src/cart.py", "TOTAL = 3\n");
    assert_eq!(shop.did(&three()), ["tests"]);
    shop.writes("src/deep/price.py", "PRICE = 3\n");
    assert_eq!(shop.did(&three()), ["tests", "prices"]);
    shop.writes("docs/guide.md", "# Basket\n");
    assert_eq!(shop.did(&three()), ["guide"]);
    // One that no step names.
    shop.writes("notes.txt", "x");
    assert!(shop.did(&three()).is_empty());
    // One more, one less, and the same under another name.
    shop.writes("src/new.py", "");
    assert_eq!(shop.did(&three()), ["tests"]);
    let root = shop.root();
    std::fs::rename(root.join("src/new.py"), root.join("src/old.py")).unwrap();
    assert_eq!(shop.did(&three()), ["tests"]);
    // As it was before: it passed like that.
    std::fs::rename(root.join("src/old.py"), root.join("src/new.py")).unwrap();
    assert!(shop.did(&three()).is_empty());
}

#[test]
fn what_is_not_the_same_step_is_done_again() {
    let shop = Shop::new("command");
    let mut one = step("tests", &["src"]);
    assert_eq!(shop.did(&[one.clone()]), ["tests"]);
    assert!(shop.did(&[one.clone()]).is_empty());
    one.act = Act::Command("echo other".into());
    assert_eq!(shop.did(&[one.clone()]), ["tests"], "its command");
    one.files = files(&["src", "docs"]);
    assert_eq!(shop.did(&[one.clone()]), ["tests"], "its files");
    assert!(shop.did(&[one.clone()]).is_empty());
    // It says that all is to be done.
    let left = shop.runs_with(&[one.clone()], false);
    assert_eq!(left[0].how, How::Passed);
    // Nothing is known of what passed.
    shop.book().erase().unwrap();
    assert_eq!(shop.did(&[one]), ["tests"]);
    // One that names no file.
    let always = step("always", &[]);
    assert_eq!(shop.did(std::slice::from_ref(&always)), ["always"]);
    assert_eq!(shop.did(&[always]), ["always"]);
}

#[test]
fn a_step_that_failed_is_done_again() {
    let shop = Shop::new("failed");
    let test = |code: &str| Step {
        // The same command: what it says is out of the project, as a server.
        files: files(&["src"]),
        ..Step::new("tests", Act::Command(code.into()))
    };
    let shell = if cfg!(windows) {
        "if exist ..\\broken exit 3"
    } else {
        "test ! -e ../broken || exit 3"
    };
    let one = [test(shell)];
    let broken = shop.0.join("broken");
    std::fs::write(&broken, "").unwrap();
    assert_eq!(shop.runs(&one)[0].how, How::Failed(Some(3)));
    assert_eq!(shop.runs(&one)[0].how, How::Failed(Some(3)));
    std::fs::remove_file(&broken).unwrap();
    assert_eq!(shop.runs(&one)[0].how, How::Passed);
    assert!(matches!(shop.runs(&one)[0].how, How::Unchanged(_)));
    // Done again on purpose, it fails: it had passed with these files, and
    // that does not count any more.
    std::fs::write(&broken, "").unwrap();
    assert_eq!(shop.runs_with(&one, false)[0].how, How::Failed(Some(3)));
    assert_eq!(shop.runs(&one)[0].how, How::Failed(Some(3)));
}

#[test]
fn what_it_made_has_to_be_there_as_it_left_it() {
    let shop = Shop::new("makes");
    let copy = if cfg!(windows) {
        "(if not exist out mkdir out) && copy /y src\\cart.py out\\cart.txt"
    } else {
        "mkdir -p out && cp src/cart.py out/cart.txt"
    };
    let build = [Step {
        // Its files hold what it makes: that is not what it reads.
        files: files(&[".", "!docs"]),
        makes: files(&["out"]),
        ..Step::new("build", Act::Command(copy.into()))
    }];
    assert_eq!(shop.did(&build), ["build"]);
    assert!(shop.did(&build).is_empty());
    shop.writes("out/cart.txt", "someone else");
    assert_eq!(shop.did(&build), ["build"]);
    assert!(shop.did(&build).is_empty());
    std::fs::remove_dir_all(shop.root().join("out")).unwrap();
    assert_eq!(shop.did(&build), ["build"]);
    // One that does not make what it says.
    let mut wrong = build;
    wrong[0].makes = files(&["dist"]);
    let left = shop.runs(&wrong);
    assert_eq!(left[0].how, How::Passed);
    assert_eq!(left[0].seen, Seen::Doubt(Doubt::Nothing("dist".into())));
    assert_eq!(shop.did(&wrong), ["build"]);
}

#[test]
fn in_doubt_a_step_is_done_again() {
    let shop = Shop::new("doubt");
    let twice = |one: Step, doubt: Doubt| {
        for _ in 0..2 {
            let left = shop.runs(std::slice::from_ref(&one));
            assert_eq!(left[0].how, How::Passed);
            assert_eq!(left[0].seen, Seen::Doubt(doubt.clone()));
        }
    };
    // A name with a fault: nobody would see that nothing is looked at.
    twice(step("a", &["src", "scr"]), Doubt::Nothing("scr".into()));
    // Its files change while it runs: which ones did it read?
    let mut moves = step("b", &["src"]);
    moves.act = Act::Command("echo x>> src/log.txt".into());
    if cfg!(windows) {
        moves.act = Act::Command("echo x>> src\\log.txt".into());
    }
    twice(moves, Doubt::Moved);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc", shop.root().join("src/away")).unwrap();
        twice(step("c", &["src"]), Doubt::Unread("src/away".into()));
        // Left out, it does no harm.
        let but = [step("d", &["src", "!src/away"])];
        assert_eq!(shop.did(&but), ["d"]);
        assert!(shop.did(&but).is_empty());
    }
}

/// What Python makes beside its files does not run its tests twice.
#[test]
fn what_python_makes_again_by_itself_is_left_out() {
    let shop = Shop::new("python");
    let mut tests = step("tests", &["src"]);
    let made = "src/__pycache__/cart.pyc";
    shop.writes(made, "0");
    tests.act = Act::Command(match cfg!(windows) {
        true => "echo x>> src\\__pycache__\\cart.pyc".into(),
        false => format!("echo x>> {made}"),
    });
    assert_eq!(shop.did(&[tests.clone()]), ["tests"]);
    assert!(shop.did(&[tests]).is_empty());
}

fn faults(step: &str) -> Vec<Wrong> {
    let text =
        format!("format = 1\n[[workflow]]\nid = \"w\"\n[[workflow.step]]\nid = \"a\"\n{step}\n");
    let faults = read(&text, &[]).err().unwrap_or_default();
    faults.into_iter().map(|fault| fault.what).collect()
}

#[test]
fn the_file_says_what_a_step_reads_and_what_is_wrong_in_it() {
    let text = "format = 1\n[[workflow]]\nid = \"w\"\n[[workflow.step]]\nid = \"a\"\nrun = \"x\"\nfiles = [\"src\", \"!src/old\"]\nmakes = [\"out\"]\n";
    let all = read(text, &[]).unwrap();
    let one = &all[0].steps[0];
    assert_eq!(
        (&one.files, one.when),
        (&files(&["src", "!src/old"]), When::Passed)
    );
    assert_eq!(one.makes, files(&["out"]));
    for (step, wrong) in [
        (
            "run = \"x\"\nfiles = [\"a\"]\nask = \"Sure?\"",
            Wrong::EachTime("ask"),
        ),
        (
            "run = \"x\"\nfiles = [\"a\"]\nkeys = [\"K\"]",
            Wrong::EachTime("keys"),
        ),
        (
            "run = \"x\"\nfiles = [\"a\"]\nwhen = \"always\"",
            Wrong::EachTime("when"),
        ),
        (
            "check = \"secrets\"\nfiles = [\"a\"]",
            Wrong::OnlyCommand("files"),
        ),
        (
            "run = \"x\"\nmakes = [\"a\"]",
            Wrong::Missing("files".into()),
        ),
    ] {
        assert_eq!(faults(step), [wrong], "{step}");
    }
    for bad in ["../key", "/etc/passwd", "a\\\\b", "", "!a"] {
        let found = faults(&format!("run = \"x\"\nfiles = [\"{bad}\"]"));
        assert!(
            matches!(&found[..], [Wrong::BadValue("files", ..)]),
            "{bad}: {found:?}"
        );
    }
}

/// Sixty files changed one at a time: each is seen.
#[test]
fn no_change_is_missed() {
    let shop = Shop::new("each");
    let name = |i: usize| format!("src/m{}/f{i}.py", i % 7);
    for i in 0..60 {
        shop.writes(&name(i), "a");
    }
    let one = [step("tests", &["src/**/*.py"])];
    assert_eq!(shop.did(&one), ["tests"]);
    for i in 0..60 {
        // The same size, and most of them within the same second.
        shop.writes(&name(i), "b");
        assert_eq!(shop.did(&one), ["tests"], "{i}");
    }
    assert!(shop.did(&one).is_empty());
}

/// Makes the runs kept older by these days, as if they had been made then.
fn days_go_by(shop: &Shop, days: i64) {
    for entry in std::fs::read_dir(shop.0.join("runs")).unwrap() {
        let file = entry.unwrap().path();
        let mut text = std::fs::read_to_string(&file).unwrap();
        for word in ["\"at\":", "\"unchanged\":"] {
            let mut parts = text.split(word);
            let mut older = parts.next().unwrap().to_owned();
            for part in parts {
                let end = part.find(|c: char| !c.is_ascii_digit()).unwrap();
                let at: i64 = part[..end].parse().unwrap();
                older += &format!("{word}{}{}", at - days * 24 * 3_600_000, &part[end..]);
            }
            text = older;
        }
        std::fs::write(file, text).unwrap();
    }
}

#[test]
fn a_step_is_done_again_after_seven_days_whatever_was_seen_since() {
    let shop = Shop::new("days");
    let steps = [step("tests", &["src"])];
    assert_eq!(shop.did(&steps), ["tests"]);
    days_go_by(&shop, 6);
    // It is the time it passed that counts, not the last one it was seen.
    assert!(shop.did(&steps).is_empty());
    days_go_by(&shop, 2);
    assert_eq!(shop.did(&steps), ["tests"]);
    // The clock was set back: nothing is known of that time.
    days_go_by(&shop, -3);
    assert_eq!(shop.did(&steps), ["tests"]);
}

#[cfg(unix)]
#[test]
fn a_file_that_may_run_or_not_any_more_is_not_the_same() {
    use std::os::unix::fs::PermissionsExt;
    let shop = Shop::new("may-run");
    let steps = [step("tests", &["src"])];
    let mode = |mode| {
        let file = shop.root().join("src/cart.py");
        std::fs::set_permissions(file, PermissionsExt::from_mode(mode)).unwrap();
    };
    mode(0o644);
    assert_eq!(shop.did(&steps), ["tests"]);
    mode(0o755);
    assert_eq!(shop.did(&steps), ["tests"]);
    mode(0o644);
    assert!(shop.did(&steps).is_empty());
}
