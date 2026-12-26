use super::*;
use crate::stage::{self, Folder, Stage};
use std::fs;
use vyron_filesystem::copies::{Doing, FOLDER};
use vyron_panel::fake::Fake;

/// A project, the copies of what the agent did in it, beside it.
struct Bench {
    project: Folder,
    data: Folder,
}

impl Bench {
    fn new(files: &[(&str, &str)]) -> Bench {
        Bench {
            project: Folder::with(files),
            data: Folder::with(&[]),
        }
    }

    fn store(&self) -> PathBuf {
        self.data.0.join(FOLDER)
    }

    fn at(&self, path: &str) -> PathBuf {
        self.project.0.join(path)
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.at(path)).ok()
    }

    fn agent(&self, request: &str) -> Keeper {
        Keeper::new(self.store(), &self.project.0, request)
    }

    /// Does this to a file as the agent does, stopped before it is known to
    /// be done when `done` is false.
    fn touch(&self, keep: &Keeper, path: &str, doing: Doing, done: bool) {
        let full = self.at(path);
        let private = path == ".env";
        let copied = keep.before(&full, path, doing, private).unwrap();
        let now = (doing == Doing::Change).then_some("changed by the agent");
        match now {
            Some(text) => fs::write(&full, text).unwrap(),
            None => fs::remove_file(&full).unwrap(),
        }
        if done {
            keep.did(Some(copied), path, now.map(str::as_bytes));
        }
    }

    fn open(&self) -> Stage<AgentFilesState> {
        self.open_in(Some(self.project.0.clone()))
    }

    fn open_in(&self, root: Option<PathBuf>) -> Stage<AgentFilesState> {
        let host = Fake {
            root,
            copies: Some(self.store()),
            ..Fake::default()
        };
        let mut stage = Stage::open(host);
        settle(&mut stage);
        stage
    }
}

fn settle(stage: &mut Stage<AgentFilesState>) {
    stage.wait(|p| !p.view.is_busy());
}

/// What was said last.
fn said(stage: &mut Stage<AgentFilesState>) -> String {
    stage
        .host()
        .said
        .last()
        .map(|s| s.1.clone())
        .unwrap_or_default()
}

#[test]
fn a_file_deleted_is_put_back_from_the_window() {
    let bench = Bench::new(&[("src/shop.rs", "fn shop() {}\n")]);
    let keep = bench.agent("Remove the old shop");
    bench.touch(&keep, "src/shop.rs", Doing::Delete, true);
    keep.rest();
    let mut stage = bench.open();
    stage.assert_shows(&[
        "Remove the old shop",
        "shop.rs  src",
        "deleted",
        "13 B",
        "just now",
    ]);
    stage.click("Put back");
    settle(&mut stage);
    // It can write in the window, which covers the status bar.
    stage.assert_shows(&["src/shop.rs is back."]);
    assert_eq!(bench.read("src/shop.rs").unwrap(), "fn shop() {}\n");
    assert_eq!(stage.host().reloaded, [bench.at("src/shop.rs")]);
    // As it was: nothing is left to be found again, and it did happen.
    stage.assert_shows(&["Every file the agent touched is as it was before."]);
    stage.assert_hides(&["The agent has not changed"]);
}

#[test]
fn copies_that_cannot_be_read_are_not_said_to_be_none() {
    let bench = Bench::new(&[]);
    // A file stands where they should be.
    fs::write(bench.store(), "").unwrap();
    let stage = bench.open();
    stage.assert_shows(&["VYRON could not read these copies."]);
    stage.assert_hides(&["The agent has not changed"]);
    // A reading that stops on an error, after a good one.
    let bench = Bench::new(&[]);
    let mut stage = bench.open();
    stage.assert_shows(&["The agent has not changed"]);
    let repaint = Default::default();
    let lost = Task::spawn("vyron-test-lost", &repaint, |_: &task::Worker<()>| {
        std::panic::resume_unwind(Box::new("stopped"))
    });
    stage.view().reading = Some(lost);
    settle(&mut stage);
    stage.assert_shows(&["VYRON could not read these copies."]);
}

#[test]
fn a_folder_of_windows_is_shown_as_the_person_knows_it() {
    let bench = Bench::new(&[("a.txt", "mine")]);
    let keep = bench.agent("Remove it");
    bench.touch(&keep, "a.txt", Doing::Delete, true);
    keep.rest();
    let other = Folder::with(&[]);
    let mut stage = bench.open_in(Some(other.0.clone()));
    let blocks = stage.view().blocks.as_mut().unwrap();
    blocks[0].task.root = Some(r"\\?\C:\Users\Nora\shop".into());
    stage.click("Other folders");
    stage.click("Put back");
    stage.assert_shows(&[r"This copy comes from C:\Users\Nora\shop"]);
    stage.assert_hides(&[r"\\?\"]);
}

#[test]
fn nothing_yet_says_so() {
    let bench = Bench::new(&[]);
    let stage = bench.open();
    stage.assert_shows(&["Files the agent touched", "The agent has not changed"]);
    stage.assert_hides(&["Space used", "Delete these copies", "This folder"]);
    // Without a folder for the data of VYRON, neither.
    let stage = Stage::<AgentFilesState>::open(Fake::on(&bench.project.0));
    stage.assert_shows(&["The agent has not changed"]);
}

#[test]
fn only_what_is_not_as_it_was_is_shown() {
    let names = ["same", "changed", "gone", "maybe", "back"];
    let files = names.map(|n| (n, "mine"));
    let bench = Bench::new(&files);
    let keep = bench.agent("Tidy up");
    for name in ["same", "changed"] {
        bench.touch(&keep, name, Doing::Change, true);
    }
    fs::write(bench.at("same"), "mine").unwrap();
    bench.touch(&keep, "gone", Doing::Delete, true);
    // Made by the agent, then removed by the person; and one that is there.
    for name in ["made", "made-too"] {
        let copied = keep.before(&bench.at(name), name, Doing::Change, false);
        fs::write(bench.at(name), "new").unwrap();
        keep.did(Some(copied.unwrap()), name, Some(b"new"));
    }
    fs::remove_file(bench.at("made")).unwrap();
    let list = |stage: &Stage<AgentFilesState>| {
        let mut seen: Vec<String> = stage.texts();
        seen.retain(|t| names.contains(&t.as_str()) || t.starts_with("made"));
        seen.sort_unstable();
        seen
    };
    // Stopped before it is known to be done: `back` is there all the same.
    bench.touch(&keep, "maybe", Doing::Delete, false);
    let copied = keep.before(&bench.at("back"), "back", Doing::Change, false);
    // At work, what is about to be done is not told.
    let stage = bench.open();
    let shown = [
        "changed",
        "changed",
        "gone",
        "made by the agent",
        "made-too",
    ];
    assert_eq!(list(&stage), shown);
    drop(copied);
    drop(keep);
    let stage = bench.open();
    let mut shown = shown.to_vec();
    shown.push("maybe");
    assert_eq!(list(&stage), shown);
    stage.assert_shows(&["copied before a change"]);
}

#[test]
fn the_search_finds_a_file_or_a_whole_task() {
    let bench = Bench::new(&[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")]);
    for (request, files) in [
        ("Clean the shop", &["a.txt", "b.txt"][..]),
        ("Other", &["c.txt"]),
    ] {
        let keep = bench.agent(request);
        for file in files {
            bench.touch(&keep, file, Doing::Delete, true);
        }
        keep.rest();
    }
    let mut stage = bench.open();
    stage.assert_shows(&["Clean the shop", "a.txt", "b.txt", "Other", "c.txt"]);
    stage.write("Search for a file", "B.TX");
    stage.assert_shows(&["Clean the shop", "b.txt"]);
    // What is about all the copies is not offered for a part of them.
    stage.assert_hides(&["a.txt", "Other", "c.txt", "Delete these copies"]);
    stage.write("B.TX", "shop");
    stage.assert_shows(&["a.txt", "b.txt"]);
    stage.assert_hides(&["c.txt"]);
    stage.write("shop", "nothing like it");
    stage.assert_shows(&["No results"]);
}

#[test]
fn what_is_there_now_is_replaced_after_a_yes_and_kept_too() {
    let bench = Bench::new(&[("a.txt", "mine")]);
    let keep = bench.agent("Change it");
    bench.touch(&keep, "a.txt", Doing::Change, true);
    keep.rest();
    fs::write(bench.at("a.txt"), "my new work").unwrap();
    let mut stage = bench.open();
    let ask = "a.txt has changed since. Replace it with the copy?";
    stage.click("Put back");
    settle(&mut stage);
    stage.assert_shows(&[ask]);
    stage.click("Cancel");
    stage.assert_hides(&[ask]);
    assert_eq!(bench.read("a.txt").unwrap(), "my new work");
    stage.click("Put back");
    settle(&mut stage);
    // The first is the one of the question.
    stage.click("Put back");
    settle(&mut stage);
    assert_eq!(bench.read("a.txt").unwrap(), "mine");
    // What was replaced can come back in its turn.
    stage.assert_shows(&["a.txt is back.", "replaced when going back"]);
    stage.click("Look");
    settle(&mut stage);
    assert_eq!(stage.host().scratch, ["my new work"]);
    assert!(
        !stage.view().is_open(),
        "the text is shown behind the window"
    );
}

#[test]
fn unsaved_changes_and_no_folder_stop_it() {
    let bench = Bench::new(&[("a.txt", "mine")]);
    let keep = bench.agent("Change it");
    bench.touch(&keep, "a.txt", Doing::Change, true);
    keep.rest();
    let mut stage = bench.open();
    stage.host().unsaved = vec![bench.at("a.txt")];
    stage.click("Put back");
    assert_eq!(
        said(&mut stage),
        "a.txt has unsaved changes. Save them or close it first."
    );
    assert_eq!(bench.read("a.txt").unwrap(), "changed by the agent");
    let mut stage = bench.open_in(None);
    stage.click("Put back");
    let text = "First open the folder to put this file back in.";
    assert_eq!(said(&mut stage), text);
}

#[test]
fn a_copy_of_another_folder_asks_first() {
    let bench = Bench::new(&[("sub/a.txt", "mine")]);
    let keep = bench.agent("Remove it");
    bench.touch(&keep, "sub/a.txt", Doing::Delete, true);
    keep.rest();
    let other = Folder::with(&[]);
    let mut stage = bench.open_in(Some(other.0.clone()));
    stage.assert_shows(&["The agent has not changed or deleted anything here yet."]);
    stage.assert_hides(&["a.txt"]);
    stage.click("Other folders");
    // As a person writes it: the disk of Windows adds `\\?\`.
    let from = readable(&bench.project.0);
    stage.assert_shows(&["a.txt  sub", from.as_str()]);
    stage.click("Put back");
    stage.assert_shows(&["This copy comes from ", &from]);
    assert!(!other.0.join("sub").exists());
    stage.click("Put back");
    settle(&mut stage);
    assert_eq!(
        fs::read_to_string(other.0.join("sub/a.txt")).unwrap(),
        "mine"
    );
    assert!(!bench.at("sub/a.txt").exists());
}

#[test]
fn a_line_that_leads_out_writes_nothing() {
    let bench = Bench::new(&[("a.txt", "mine")]);
    let keep = bench.agent("Remove it");
    bench.touch(&keep, "a.txt", Doing::Delete, true);
    keep.rest();
    drop(keep);
    let mut folders = vec![bench.store()];
    while let Some(folder) = folders.pop() {
        for path in fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.ends_with("entries.jsonl") {
                let text = fs::read_to_string(&path).unwrap();
                fs::write(&path, text.replace("a.txt", "../x")).unwrap();
            }
        }
    }
    let mut stage = bench.open();
    stage.click("Put back");
    settle(&mut stage);
    assert_eq!(
        said(&mut stage),
        "../x is not in this folder: use “Save elsewhere”."
    );
    assert!(!bench.at("../x").exists());
    // Elsewhere, where the person says.
    let to = bench.data.0.join("saved.txt");
    stage.host().save = Some(to.clone());
    stage.click("Save elsewhere…");
    settle(&mut stage);
    assert_eq!(fs::read_to_string(to).unwrap(), "mine");
}

#[test]
fn a_private_file_is_not_shown_in_a_tab() {
    let bench = Bench::new(&[(".env", "A=1"), ("logo.bin", "\0\0")]);
    let keep = bench.agent("Remove them");
    bench.touch(&keep, ".env", Doing::Delete, true);
    let stage = bench.open();
    stage.assert_shows(&[".env", "Put back", "Save elsewhere…"]);
    stage.assert_hides(&["Look"]);
    // What is not text says so.
    bench.touch(&keep, "logo.bin", Doing::Delete, true);
    let mut stage = bench.open();
    stage.click("Look");
    settle(&mut stage);
    assert!(said(&mut stage).contains("looks like a binary file"));
    assert!(stage.view().is_open() && stage.host().scratch.is_empty());
}

#[test]
fn copies_are_deleted_after_a_yes() {
    let bench = Bench::new(&[("a.txt", "a"), ("b.txt", "b")]);
    let keep = bench.agent("Remove a");
    bench.touch(&keep, "a.txt", Doing::Delete, true);
    keep.rest();
    let at_work = bench.agent("Remove b");
    bench.touch(&at_work, "b.txt", Doing::Delete, true);
    let mut stage = bench.open();
    stage.assert_shows(&["Space used: "]);
    stage.click("Delete these copies");
    stage.assert_shows(&["These files can no longer be found again."]);
    stage.click("Cancel");
    assert_eq!(Copies::new(bench.store()).tasks().len(), 2);
    stage.click("Delete these copies");
    // The button of the question comes first.
    stage.click("Delete these copies");
    settle(&mut stage);
    stage.assert_shows(&["The agent is still working"]);
    stage.assert_hides(&["a.txt", "b.txt"]);
    assert!(Copies::new(bench.store()).tasks().is_empty());
}

#[test]
fn copies_of_a_newer_vyron_are_left_alone() {
    let bench = Bench::new(&[("a.txt", "a")]);
    let keep = bench.agent("Remove a");
    bench.touch(&keep, "a.txt", Doing::Delete, true);
    keep.rest();
    let mut stage = bench.open();
    let blocks = stage.view().blocks.as_mut().unwrap();
    blocks[0].task.newer = true;
    stage.draw();
    stage.assert_shows(&["Copies made by a newer VYRON: update this one."]);
    stage.assert_hides(&["Put back", "a.txt"]);
}

#[test]
fn a_question_ends_with_its_project_even_when_it_comes_late() {
    let bench = Bench::new(&[("src/shop.rs", "fn shop() {}\n")]);
    let keep = bench.agent("Remove the old shop");
    bench.touch(&keep, "src/shop.rs", Doing::Delete, true);
    keep.rest();
    // Something else is there: it asks before.
    fs::write(bench.at("src/shop.rs"), "fn other() {}\n").unwrap();
    let second = Folder::with(&[]);
    let mut stage = bench.open();
    stage.click("Put back");
    settle(&mut stage);
    let Some(Question::Replace(picked)) = stage.view().question.clone() else {
        panic!("it asks");
    };
    stage.goes_to(Some(&second.0));
    assert!(stage.view().question.is_none());
    settle(&mut stage);
    // It was still looking at the file when the project was left.
    let (job, held) = stage::held(Done::Looked(picked, Now::Other));
    stage.view().working = Some(job);
    held.go();
    settle(&mut stage);
    assert!(stage.view().question.is_none());
    assert_eq!(bench.read("src/shop.rs").unwrap(), "fn other() {}\n");
}

/// A work that stops in the middle leaves a file that nobody can tell of: the
/// window looks at all of the project.
#[test]
fn a_file_put_back_by_a_work_that_was_lost_is_looked_for() {
    let bench = Bench::new(&[("a.txt", "mine")]);
    let mut stage = bench.open();
    let root = bench.project.0.clone();
    let ended = |_: &task::Worker<()>| -> Done { panic!("a bug in the work") };
    stage.view().putting = Some(root.clone());
    stage.view().working = Some(Task::spawn("vyron-test-lost", &Default::default(), ended));
    stage.wait(|p| p.view.working.is_none());
    let told = Changes::anything_in(By::Person, root);
    assert_eq!(stage.host().changes, [told]);
}
