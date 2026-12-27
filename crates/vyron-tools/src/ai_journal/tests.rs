use super::*;
use crate::stage::{Folder, Stage};
use std::time::Duration;
use vyron_journal::Writer;
use vyron_panel::fake::Fake;

/// A journal with two tasks of the project `shop`, and one of `bank`.
fn journal(data: &Folder) -> PathBuf {
    let folder = data.0.join("ai-journal");
    let writer = Writer::start(folder.clone()).unwrap();
    let task = |id: &str, project: &str, request: &str| {
        let scribe = writer.scribe().of(id, Who::Agent).at(project, "");
        scribe.person(What::Asked, "tiny", request);
        scribe
    };
    let old = task("1", "/shop", "Count the pears");
    old.agent(What::Did, "src/pears.rs", "read");
    old.agent(What::Ended, "Counted", "done");
    task("2", "/bank", "Look at the accounts");
    let new = task("3", "/shop", "Remove the old cart");
    new.agent(What::Question, "make clean", "command");
    new.answered(true, "make clean", "always");
    new.agent(What::Did, "make clean", "run");
    new.came(false, "no such target");
    new.came(false, "Exit code 2 (failure).");
    new.agent(What::Changed, "- src/cart.rs\n~ src/lib.rs", "");
    new.agent(What::Ended, "", "stopped");
    assert!(writer.settle(Duration::from_secs(20)));
    folder
}

fn open(folder: &Path, root: Option<&str>) -> Stage<AiJournalState> {
    let host = Fake {
        root: root.map(PathBuf::from),
        ai_journal: Some(folder.to_path_buf()),
        ..Fake::default()
    };
    let mut stage: Stage<AiJournalState> = Stage::open(host);
    stage.wait(|p| !p.view.is_busy());
    stage
}

#[test]
fn the_tasks_of_the_project_are_shown_the_newest_open() {
    let data = Folder::with(&[]);
    let folder = journal(&data);
    let mut stage = open(&folder, Some("/shop"));
    let warning = icons::WARNING;
    stage.assert_shows(&[
        "Remove the old cart",
        "Asks for your agreement · Run make clean",
        "You said yes, for the next times too · make clean",
        "Failed: no such target",
        "Failed (code 2)",
        "Changed · - src/cart.rs, ~ src/lib.rs",
        "Count the pears",
        "Nothing was changed (lines checked: 12)",
    ]);
    // The older one is closed, and that of another project is not there.
    stage.assert_hides(&["Read src/pears.rs", "Look at the accounts", warning]);
    stage.click(&format!("{}  Count the pears", icons::CHEVRON_RIGHT));
    stage.assert_shows(&["Read src/pears.rs", "Done · Counted"]);
    stage.click("All projects");
    stage.wait(|p| !p.view.is_busy());
    stage.assert_shows(&["Look at the accounts"]);
}

/// A mission done says whether its tests prove it, open or closed.
#[test]
fn a_mission_done_is_told_with_its_proof() {
    let data = Folder::with(&[]);
    let folder = data.0.join("ai-journal");
    let writer = Writer::start(folder.clone()).unwrap();
    for (id, proved) in [("1", Some(true)), ("2", Some(false)), ("3", None)] {
        let scribe = writer.scribe().of(id, Who::Agent).at("/shop", "");
        scribe.person(What::Asked, "tiny", format!("Task {id}"));
        scribe.ended("The summary", "done", proved);
    }
    assert!(writer.settle(Duration::from_secs(20)));
    let mut stage = open(&folder, Some("/shop"));
    // The newest is open; the others say it on their line.
    stage.assert_shows(&[
        "Done · The summary",
        "Done, not proved by the tests",
        "Done, proved by the tests",
    ]);
    stage.click(&format!("{}  Task 2", icons::CHEVRON_RIGHT));
    stage.assert_shows(&["Done, not proved by the tests · The summary"]);
}

#[test]
fn a_word_brings_the_whole_task() {
    let data = Folder::with(&[]);
    let folder = journal(&data);
    let mut stage = open(&folder, Some("/shop"));
    stage.view().search = "PEARS.rs".into();
    stage.wait(|p| p.view.sought == "PEARS.rs" && !p.view.is_busy());
    stage.assert_shows(&["Count the pears", "Read src/pears.rs", "Done · Counted"]);
    stage.assert_hides(&["Remove the old cart"]);
}

#[test]
fn a_line_changed_afterwards_is_said() {
    let data = Folder::with(&[]);
    let folder = journal(&data);
    let base = rusqlite::Connection::open(folder.join("journal.sqlite")).unwrap();
    let change = "UPDATE line SET said = 'no' WHERE what = 'answered'";
    assert_eq!(base.execute(change, []).unwrap(), 1);
    let which = "SELECT n FROM line WHERE what = 'answered'";
    let n: i64 = base.query_row(which, [], |r| r.get(0)).unwrap();
    drop(base);
    let stage = open(&folder, Some("/shop"));
    stage.assert_shows(&["changed outside VYRON", "is not the one that was written"]);
    // It is found in the list, and so is its task.
    stage.assert_shows(&[
        &format!("{}  {n} · You said yes · make clean", icons::WARNING),
        &format!("{}  Remove the old cart", icons::WARNING),
    ]);
    stage.assert_hides(&["Nothing was changed"]);
}

#[test]
fn it_is_erased_after_a_yes_only() {
    let data = Folder::with(&[]);
    let folder = journal(&data);
    let mut stage = open(&folder, Some("/shop"));
    stage.click(&format!("{}  Erase all", icons::TRASH));
    stage.assert_shows(&["Erase the whole journal, of all the projects?"]);
    stage.click("Cancel");
    stage.assert_shows(&["Remove the old cart"]);
    stage.click(&format!("{}  Erase all", icons::TRASH));
    stage.click("Erase all");
    stage.wait(|p| !p.view.is_busy());
    stage.assert_shows(&["Journal erased: 12 lines."]);
    stage.assert_hides(&["Remove the old cart"]);
    // The line that says it is of no project.
    stage.click("All projects");
    stage.wait(|p| !p.view.is_busy());
    stage.assert_shows(&["You erased the journal (12 lines)"]);
    assert_eq!(Book::open(&folder).unwrap().check().unwrap().lines, 1);
}

#[test]
fn a_damaged_file_is_set_aside_and_told() {
    let data = Folder::with(&[]);
    let folder = journal(&data);
    std::fs::write(folder.join("journal.sqlite"), "not a base").unwrap();
    let stage = open(&folder, None);
    stage.assert_shows(&["The AI Journal was damaged", "Damaged file, kept aside"]);
}

#[test]
fn nothing_is_made_while_there_is_no_journal() {
    let data = Folder::with(&[]);
    let folder = data.0.join("ai-journal");
    let stage = open(&folder, Some("/shop"));
    stage.assert_shows(&["No agent has worked here yet."]);
    stage.assert_hides(&["Erase all"]);
    assert!(!folder.exists());
}

#[test]
fn every_action_of_the_agent_has_its_words() {
    use vyron_core::Locale;
    for locale in Locale::ALL {
        let t = locale.strings();
        assert!(t.aj_actions.iter().all(|a| a.contains("{}")), "{locale:?}");
        assert!(action("run", "make", t).1.ends_with("make"));
    }
}
