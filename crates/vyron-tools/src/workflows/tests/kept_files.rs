//! What the steps make, kept and shown.

use super::*;
use vyron_artifacts::Shelf;

/// A build that copies `source`, once with a second file.
fn text() -> String {
    let copy = if cfg!(windows) { "copy /y" } else { "cp" };
    format!(
        "format = 1\n[[workflow]]\nid = \"release\"\nname = \"Release\"\n\
         [[workflow.step]]\nid = \"build\"\nname = \"Build it\"\n\
         run = '{copy} source app'\nkeep = [\"app\", \"notes*\"]\n\
         [[workflow.step]]\nid = \"publish\"\nrun = \"echo published\"\n"
    )
}

/// A project, the place of VYRON, and its window.
struct Shop {
    kept: Folder,
    folder: Folder,
    stage: Stage<WorkflowsState>,
}

impl Shop {
    fn new() -> Shop {
        let kept = Folder::with(&[]);
        let folder = Folder::with(&[(FILE, &text()), ("source", "one"), ("notes.txt", "n")]);
        let mut host = Fake::on(&folder.0);
        host.kept = Some(kept.0.clone());
        let stage = Stage::<WorkflowsState>::open(host);
        Shop {
            kept,
            folder,
            stage,
        }
    }

    /// Builds this.
    fn builds(&mut self, source: &str) {
        std::fs::write(self.folder.0.join("source"), source).unwrap();
        run(&mut self.stage);
        self.calm();
    }

    fn calm(&mut self) {
        self.stage.wait(|p| {
            let busy = p.view.shelf.as_ref().is_some_and(shelf::Page::is_busy);
            !p.view.running() && p.view.kept.is_calm() && !busy
        });
        self.stage.draw();
    }

    fn clicks(&mut self, what: &str) {
        self.stage.click(what);
        self.calm();
    }

    fn shelf(&self) -> (PathBuf, Shelf) {
        let project = vyron_panel::fake::project_in(&self.kept.0, &self.folder.0);
        let at = project.file(&self.kept.0.join("artifacts"), "");
        (at.clone(), Shelf::new(at))
    }
}

#[test]
fn what_a_step_makes_is_kept_shown_and_compared() {
    let mut shop = Shop::new();
    shop.stage.assert_shows(&["keeps app, notes*"]);
    shop.clicks("Files kept");
    shop.stage.assert_shows(&["Nothing is kept yet."]);
    shop.clicks(&format!("{}  Back", vyron_panel::icons::CHEVRON_LEFT));
    shop.builds("one");
    shop.stage.assert_shows(&[" · files kept"]);
    std::fs::write(shop.folder.0.join("notes-2.txt"), "more").unwrap();
    std::fs::remove_file(shop.folder.0.join("notes.txt")).unwrap();
    shop.builds("twice");
    // From the step that made them, to these.
    shop.stage.click("Build it");
    shop.stage.draw();
    shop.clicks("See the files kept");
    shop.stage.assert_shows(&[
        "Versions: 2 · ",
        "Build it · ",
        "Files: 2 · 9 B",
        "Compared with",
        "changed · 3 B → 5 B",
        "new · 4 B",
        "gone · 1 B",
    ]);
    // The same size, and yet another version.
    shop.clicks(&format!("{}  Back", vyron_panel::icons::CHEVRON_LEFT));
    shop.builds("again");
    shop.clicks("Files kept");
    shop.stage
        .assert_shows(&["Versions: 3 · ", "content changed · 5 B"]);
    // Without a folder of its own, VYRON keeps nothing, and says it.
    let folder = Folder::with(&[(FILE, &text()), ("source", "one"), ("notes.txt", "n")]);
    let mut stage = Stage::<WorkflowsState>::open(Fake::on(&folder.0));
    run(&mut stage);
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
    stage.assert_shows(&[
        "files not kept: VYRON has no folder of its own on this computer",
        "Its command passed, but what it made is not kept",
        "not run",
    ]);
}

/// The file of the roadmap: a file that was changed is refused.
#[test]
fn a_copy_is_what_was_made_or_nothing() {
    let mut shop = Shop::new();
    shop.builds("one");
    shop.clicks("Files kept");
    shop.clicks("Check");
    shop.stage.assert_shows(&[
        "Sound: it is exactly what was made.",
        "In the project, the same: 2 · different: 0 · not there: 0",
    ]);
    std::fs::write(shop.folder.0.join("app"), "by hand").unwrap();
    shop.clicks("Check");
    shop.stage
        .assert_shows(&["In the project, the same: 1 · different: 1 · not there: 0"]);
    let to = shop.kept.0.join("copy");
    shop.stage.host().save = Some(to.clone());
    shop.clicks("Save a copy…");
    shop.stage.assert_shows(&["Copy checked and saved: "]);
    assert_eq!(std::fs::read_to_string(to.join("app")).unwrap(), "one");
    shop.clicks("Save a copy…");
    shop.stage
        .assert_shows(&["is there already: choose another name."]);
    // Someone changes what is kept.
    let (at, shelf) = shop.shelf();
    let version = shelf.all().0.remove(0);
    let app = version.files.iter().find(|f| f.path == "app").unwrap();
    std::fs::write(at.join("files").join(&app.print), "two").unwrap();
    let refused = "Refused: what is kept of “app” is no longer what was made.";
    shop.clicks("Check");
    shop.stage.assert_shows(&[refused]);
    let to = shop.kept.0.join("other");
    shop.stage.host().save = Some(to.clone());
    shop.clicks("Save a copy…");
    shop.stage.assert_shows(&[refused]);
    assert!(!to.exists());
    // Or what is said of it.
    let file = at.join(format!("{}.json", version.id));
    let said = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, said.replace("notes.txt", "other.txt")).unwrap();
    shop.clicks(&format!("{}  Back", vyron_panel::icons::CHEVRON_LEFT));
    shop.clicks("Files kept");
    shop.stage.assert_shows(&[
        "Versions changed outside VYRON, refused: 1",
        "Nothing is kept yet.",
    ]);
    shop.clicks("Delete them");
    shop.stage.assert_hides(&["Versions changed outside VYRON"]);
}

/// And a cleaning never takes one the person keeps.
#[test]
fn a_cleaning_leaves_what_the_person_keeps() {
    let mut shop = Shop::new();
    for source in ["one", "two", "three"] {
        shop.builds(source);
    }
    let first = shop.shelf().1.all().0.last().unwrap().id;
    shop.clicks("Files kept");
    let page = shop.stage.view().shelf.as_mut().unwrap();
    page.look(first);
    shop.stage.draw();
    shop.clicks("Keep this version");
    shop.stage.assert_shows(&["kept by you · "]);
    // Kept, it cannot be deleted either.
    shop.stage.click("Delete");
    shop.stage.draw();
    shop.stage.assert_hides(&["Delete this version?"]);
    shop.stage.click("Clean up");
    shop.stage.draw();
    shop.stage
        .assert_shows(&["Leave only the last version of each step"]);
    shop.stage.click("Cancel");
    shop.stage.draw();
    assert_eq!(shop.shelf().1.all().0.len(), 3);
    shop.stage.click("Clean up");
    shop.stage.draw();
    shop.clicks("Clean up");
    shop.stage.assert_shows(&[
        "Versions deleted: 1 · room given back: 3 B",
        "Versions: 2 · ",
    ]);
    let left = shop.shelf().1.all().0;
    assert!(left.iter().any(|v| v.id == first && v.held));
    // The other one goes when the person says so.
    shop.stage.click("Delete");
    shop.stage.draw();
    shop.stage
        .assert_shows(&["Delete this version? It cannot be found again."]);
    shop.clicks("Delete");
    let left: Vec<_> = shop.shelf().1.all().0.iter().map(|v| v.id).collect();
    assert_eq!(left, [first]);
    shop.stage
        .assert_hides(&["This version is not there any more."]);
}

/// It says where it comes from, and is made again to see: the project is not
/// touched.
#[test]
fn a_version_is_made_again_from_where_it_says_it_comes() {
    let mut shop = Shop::new();
    shop.builds("none");
    shop.clicks("Files kept");
    shop.stage.assert_shows(&[
        "Where this version comes from",
        "Unknown commit: outside a Git repository",
        "• Build it : ",
    ]);
    // Nothing to make it again from.
    shop.clicks("Make again to compare");
    shop.stage.assert_hides(&["Made again from its card"]);
    let root = shop.folder.0.clone();
    let git = |args: &[&str]| {
        let mut run = std::process::Command::new("git");
        vyron_core::process::no_window(&mut run);
        let run = run
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .current_dir(&root)
            .output();
        assert!(run.unwrap().status.success(), "{args:?}");
    };
    std::fs::write(root.join("source"), "one").unwrap();
    git(&["init", "-q"]);
    git(&["config", "core.autocrlf", "false"]);
    git(&["add", "source", "notes.txt", FILE]);
    git(&["commit", "-q", "-m", "one"]);
    let back = format!("{}  Back", vyron_panel::icons::CHEVRON_LEFT);
    shop.clicks(&back);
    shop.builds("one");
    shop.clicks("Files kept");
    shop.stage.assert_shows(&[", with no other change"]);
    std::fs::write(root.join("source"), "later").unwrap();
    shop.clicks("Make again to compare");
    shop.stage
        .assert_shows(&["Made again from its card: exactly the same."]);
    assert_eq!(std::fs::read(root.join("source")).unwrap(), b"later");
    assert_eq!(shop.shelf().1.all().0.len(), 2);
    // Of a file in no commit, it says so, and what differs.
    shop.clicks(&back);
    shop.builds("changed");
    shop.clicks("Files kept");
    shop.stage
        .assert_shows(&["plus files that are not saved in it (1): source"]);
    shop.clicks("Make again to compare");
    shop.stage.assert_shows(&[
        "Made again from its card: different.",
        "app : changed · 7 B → 3 B",
        "these files were not saved in the commit (1): source",
    ]);
    // Not while the person has not trusted the folder.
    shop.stage.host().held = vec![root.clone()];
    shop.stage.host().said.clear();
    shop.clicks("Make again to compare");
    let trust = shop.stage.host().strings().trust_first;
    assert!(shop.stage.host().said.iter().any(|said| said.1 == trust));
}
