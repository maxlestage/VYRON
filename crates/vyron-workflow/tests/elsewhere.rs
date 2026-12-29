//! The commands of a workflow run in another place than this computer, when the
//! project has one: its container.
#![cfg(unix)]

#[path = "../../vyron-core/tests/elsewhere/mod.rs"]
mod place;

use place::Elsewhere;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_artifacts::Shelf;
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Again, Book, FILE, How, Keys, Over, Said, Unmade, With, Workflow, again, read, run,
};

struct Shop {
    base: PathBuf,
    elsewhere: Arc<Elsewhere>,
}

impl Shop {
    fn new(name: &str) -> Shop {
        let base = std::env::temp_dir().join(format!("vyron-wfe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("shop")).unwrap();
        // On macOS, the folder of the tests is reached by a link, and a
        // project is opened by its real name.
        let base = base.canonicalize().unwrap();
        let elsewhere = Arc::new(Elsewhere::of(&base.join("shop"), &base));
        Shop { base, elsewhere }
    }

    fn root(&self) -> PathBuf {
        self.base.join("shop")
    }

    fn shelf(&self) -> Shelf {
        Shelf::new(self.base.join("kept"))
    }

    /// Runs a workflow with these steps, there or here, and what it said.
    fn runs(&self, steps: &str, there: bool) -> (Over, Vec<String>) {
        let text = format!("format = 1\n[[workflow]]\nid = \"all\"\n{steps}");
        std::fs::write(self.root().join(FILE), &text).unwrap();
        let workflow: Workflow = read(&text, &[]).unwrap().remove(0);
        let mut pen = Book::new(self.base.join("runs")).start(&workflow).unwrap();
        let passed = pen.passed();
        let with = With {
            root: &self.root(),
            exclude: &Exclude::default(),
            may: &|| true,
            keys: &Keys::default(),
            answers: None,
            passed: Some(&passed),
            shelf: Some(&self.shelf()),
            wall: Some(Path::new("/nothing/puts/up/a/wall")),
            room: there.then(|| self.elsewhere.clone() as _),
            checks: None,
            told: &[],
        };
        let mut lines = Vec::new();
        let mut over = run(&workflow, &with, &AtomicBool::new(false), &mut |said| {
            pen.hear(&said);
            if let Said::Line(_, line) = said {
                lines.push(line.trim_end().to_owned());
            }
        });
        pen.over(&mut over).unwrap();
        (over, lines)
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn the_commands_run_there_and_name_the_files_of_here() {
    let shop = Shop::new("runs");
    let steps = "[[workflow.step]]\nid = \"where\"\n\
                 run = 'echo \"$ELSEWHERE $PWD/a.py:1\"; echo made > made.txt'\n";
    let (over, lines) = shop.runs(steps, true);
    assert!(over.passed(), "{over:?}");
    let here = shop.root();
    assert_eq!(lines, [format!("yes {}/a.py:1", here.display())]);
    assert!(here.join("made.txt").exists());
    let (_, lines) = shop.runs(steps, false);
    assert_eq!(lines, [format!(" {}/a.py:1", here.display())]);
}

#[test]
fn a_step_done_here_is_not_done_there() {
    let shop = Shop::new("twice");
    std::fs::write(shop.root().join("a.py"), "1").unwrap();
    let steps = "[[workflow.step]]\nid = \"tests\"\nrun = 'echo ok'\nfiles = [\"a.py\"]\n";
    let how = |there| shop.runs(steps, there).0.steps.remove(0).how;
    assert_eq!(how(false), How::Passed);
    assert!(matches!(how(false), How::Unchanged(_)));
    assert_eq!(how(true), How::Passed, "its programs are others");
    assert!(matches!(how(true), How::Unchanged(_)));
}

#[test]
fn a_step_that_wants_a_wall_does_not_run_there() {
    let shop = Shop::new("wall");
    let steps = "[[workflow.step]]\nid = \"tests\"\nrun = 'echo no > ran.txt'\nwrites = []\n";
    let (over, _) = shop.runs(steps, true);
    assert_eq!(over.steps[0].how, How::NoWallThere);
    assert!(!over.passed() && !shop.root().join("ran.txt").exists());
    assert!(shop.elsewhere.asked.lock().unwrap().is_empty());
}

#[test]
fn what_is_made_there_says_so_and_is_not_made_again_here() {
    let shop = Shop::new("made");
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(shop.root());
        assert!(git.output().unwrap().status.success());
    };
    git(&["init", "-q"]);
    git(&["commit", "-q", "--allow-empty", "-m", "one"]);
    let steps = "[[workflow.step]]\nid = \"build\"\n\
                 run = 'python3 --version; vyron-nobody; echo app > app'\nkeep = [\"app\"]\n";
    let (over, _) = shop.runs(steps, true);
    assert!(over.passed(), "{over:?}");
    let version = shop.shelf().all().0.remove(0);
    let origin = version.last().origin.clone().unwrap();
    assert_eq!(origin.system, "container of-the-tests");
    let nobody = origin.tools.iter().find(|tool| tool.name == "vyron-nobody");
    assert_eq!(nobody.unwrap().version, None);
    // The version of a tool is asked where it ran.
    let asked = shop.elsewhere.asked.lock().unwrap();
    assert!(
        asked.contains(&"run python3 --version".to_owned()),
        "{asked:?}"
    );
    let what = Again {
        version: &version,
        shelf: &shop.shelf(),
        root: &shop.root(),
        exclude: &Exclude::default(),
        may: &|| true,
        wall: None,
        before: false,
    };
    let made = again(&what, &AtomicBool::new(false), &mut |_| {});
    assert_eq!(made, Err(Unmade::Elsewhere));
}
