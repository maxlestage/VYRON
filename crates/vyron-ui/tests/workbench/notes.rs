//! Project Memory between several people: answers, what is settled, what is
//! new, and what two branches wrote apart.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_ui::workbench::{Options, Workbench};
use vyron_understand::memory::{self, Entry, Kind, Memory, Reply};

type Window = Harness<'static, Workbench>;

fn entry(id: u64, title: &str, author: &str) -> Entry {
    Entry {
        id,
        kind: Kind::Note,
        title: title.into(),
        author: author.into(),
        time: 1_700_000_000,
        ..Entry::default()
    }
}

/// Writes the memory of a project as Git would: whole, and at once.
fn write(root: &Path, entries: Vec<Entry>) {
    let memory = Memory {
        entries,
        ..Memory::default()
    };
    std::fs::create_dir_all(root.join(".vyron")).unwrap();
    let text = serde_json::to_string_pretty(&memory).unwrap() + "\n";
    std::fs::write(memory::path(root), text).unwrap();
}

fn read(root: &Path) -> Memory {
    Memory::load(root).unwrap()
}

fn opened(dir: &Path) -> Window {
    let mut h = harness(Options::default(), vec![Some(dir.to_path_buf())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h
}

fn click(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    h.run();
    h.run();
}

/// The same, when it asks something of Git: the window turns its wheel until
/// the answer is there.
fn click_and_wait(h: &mut Window, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

#[test]
fn a_note_is_answered_settled_and_opened_again() {
    let dir = temp("notes-answered");
    write(&dir, vec![entry(1, "Prices in cents", "Ada")]);
    let mut h = opened(&dir);
    h.state_mut().run(CommandId::ShowMemory);
    h.run();
    h.run();
    click(&mut h, "Reply");
    // Nothing typed: nothing to add.
    let add = h.get_by_label("Add the reply");
    assert!(add.accesskit_node().is_disabled());
    h.event(egui::Event::Text("Since May.".into()));
    h.run();
    click(&mut h, "Add the reply");
    let there = read(&dir);
    assert_eq!(there.entries[0].replies.len(), 1);
    assert_eq!(there.entries[0].replies[0].text, "Since May.");
    h.get_by_value("Since May.");
    // The search finds what was answered.
    h.state_mut().understand.memory.search = "may".into();
    h.run();
    h.get_by_value("Prices in cents");
    h.state_mut().understand.memory.search = "june".into();
    h.run();
    assert!(h.query_by_value("Prices in cents").is_none());
    h.state_mut().understand.memory.search.clear();
    h.run();

    click(&mut h, "Settle");
    assert!(read(&dir).entries[0].settled.is_some());
    assert!(
        h.query_by_value("Prices in cents").is_none(),
        "out of the list"
    );
    click(&mut h, "Settled 1");
    h.get_by_value("Prices in cents");
    click(&mut h, "Open again");
    let there = read(&dir);
    assert_eq!(there.entries[0].settled, None);
    assert_eq!(there.entries[0].replies.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What was there when the project was first opened is not new. What comes
/// after is said once, and marked until the window is closed.
#[test]
fn what_the_others_wrote_since_is_said() {
    let dir = temp("notes-new");
    write(&dir, vec![entry(1, "Old", "Ada")]);
    let mut h = opened(&dir);
    assert!(h.state().understand.memory.news.is_empty());
    let mut old = entry(1, "Old", "Ada");
    old.replies.push(Reply {
        id: 2,
        text: "Really?".into(),
        author: "Grace".into(),
        ..Reply::default()
    });
    write(&dir, vec![old.clone(), entry(3, "From Ada", "Ada")]);
    std::thread::sleep(std::time::Duration::from_millis(2100));
    h.run();
    h.run();
    h.get_by_label_contains("2 new notes from your team");
    h.state_mut().run(CommandId::ShowMemory);
    h.run();
    h.run();
    assert_eq!(h.get_all_by_value("New").count(), 2);
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(!h.state().understand.memory.open);
    h.state_mut().run(CommandId::ShowMemory);
    h.run();
    h.run();
    assert_eq!(h.query_all_by_value("New").count(), 0, "read once");
    // What the person writes is not news.
    h.key_press(egui::Key::Escape);
    h.run();
    h.state_mut().run(CommandId::ShowMemory);
    h.run();
    h.run();
    h.get_all_by_label("Reply").next().unwrap().click();
    h.run();
    h.event(egui::Event::Text("Mine".into()));
    h.run();
    click(&mut h, "Add the reply");
    assert!(h.state().understand.memory.news.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

fn git(dir: &Path, args: &[&str]) -> bool {
    let mut git = std::process::Command::new("git");
    vyron_core::process::no_window(&mut git);
    git.args(["-c", "user.name=Nora Petit"]);
    git.args(["-c", "user.email=nora@example.com"]);
    git.args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
    let done = git.args(args).current_dir(dir).output();
    done.is_ok_and(|out| out.status.success())
}

/// A repository whose two branches both wrote in the memory; it is on main,
/// and `other` is to be merged.
fn two_branches(name: &str, also: bool) -> PathBuf {
    let dir = temp(name);
    assert!(git(&dir, &["init", "-q", "-b", "main"]));
    // Git writes the name of the merge itself.
    assert!(git(&dir, &["config", "user.name", "Nora Petit"]));
    assert!(git(&dir, &["config", "user.email", "nora@example.com"]));
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    write(&dir, vec![entry(1, "Start", "Ada")]);
    let commit = |text: &str| {
        assert!(git(&dir, &["add", "-A"]));
        assert!(git(&dir, &["commit", "-qm", text]));
    };
    commit("Start");
    assert!(git(&dir, &["checkout", "-qb", "other"]));
    write(
        &dir,
        vec![entry(1, "Start", "Ada"), entry(2, "Theirs", "Ada")],
    );
    if also {
        std::fs::write(dir.join("a.txt"), "theirs\n").unwrap();
    }
    commit("Theirs");
    assert!(git(&dir, &["checkout", "-q", "main"]));
    write(
        &dir,
        vec![entry(1, "Start", "Ada"), entry(3, "Ours", "Nora Petit")],
    );
    if also {
        std::fs::write(dir.join("a.txt"), "ours\n").unwrap();
    }
    commit("Ours");
    dir
}

fn titles(root: &Path) -> Vec<String> {
    read(root).entries.iter().map(|e| e.title.clone()).collect()
}

#[test]
fn a_merge_keeps_the_notes_of_both_branches() {
    let dir = two_branches("notes-merged", false);
    assert!(!git(&dir, &["merge", "-q", "other"]), "a conflict");
    let mut h = opened(&dir);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    until(&mut h, "put together", |w| {
        w.understand.memory.memory.entries.len() == 3
    });
    assert_eq!(titles(&dir), ["Start", "Theirs", "Ours"]);
    // Nothing is left to solve: the merge can be ended.
    assert!(git(&dir, &["commit", "-qm", "Merged"]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only the memory is put together: the code is for the person. And a side
/// that cannot be read leaves the conflict as Git made it.
#[test]
fn what_is_not_the_memory_stays_in_conflict() {
    let dir = two_branches("notes-and-code", true);
    assert!(!git(&dir, &["merge", "-q", "other"]), "a conflict");
    let mut h = opened(&dir);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    until(&mut h, "put together", |w| {
        w.understand.memory.memory.entries.len() == 3
    });
    let code = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert!(code.contains("<<<<<<<"), "{code}");
    assert!(!git(&dir, &["commit", "-qm", "Merged"]));
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);

    let dir = two_branches("notes-broken", false);
    assert!(git(&dir, &["checkout", "-q", "other"]));
    std::fs::write(memory::path(&dir), "{ broken\n").unwrap();
    assert!(git(&dir, &["commit", "-qam", "Broken"]));
    assert!(git(&dir, &["checkout", "-q", "main"]));
    assert!(!git(&dir, &["merge", "-q", "other"]), "a conflict");
    let left = std::fs::read_to_string(memory::path(&dir)).unwrap();
    let mut h = opened(&dir);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    wait(&mut h, 300);
    settle(&mut h);
    let now = std::fs::read_to_string(memory::path(&dir)).unwrap();
    assert_eq!(now, left);
    assert!(h.state().understand.memory.error.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Something to do is a note with a person: shown apart, and done rather than
/// settled. A VYRON that does not know it keeps it.
#[test]
fn a_note_is_something_to_do_for_someone() {
    let dir = temp("notes-to-do");
    write(&dir, vec![entry(1, "Prices in cents", "Ada")]);
    let mut h = opened(&dir);
    h.state_mut().run(CommandId::ShowMemory);
    h.run();
    h.run();
    click(&mut h, &format!("{}  New entry", vyron_ui::icons::ADD));
    h.event(egui::Event::Text("Call the bank".into()));
    h.run();
    click(&mut h, "To do");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "To do")
        .click();
    h.run();
    h.run();
    click(&mut h, "Ada");
    click(&mut h, "Save");
    let there = read(&dir);
    assert_eq!(there.entries[1].title, "Call the bank");
    assert_eq!(there.entries[1].task.as_ref().unwrap().who, "Ada");
    assert_eq!(there.entries[1].kind, Kind::Note, "an older VYRON reads it");
    h.get_by_label("To do · Ada");
    click(&mut h, &format!("{} To do 1", vyron_ui::icons::CHECK));
    assert!(h.query_by_value("Prices in cents").is_none());
    click(&mut h, "It is done");
    assert!(read(&dir).entries[1].settled.is_some());
    assert!(h.query_by_label("To do · Ada").is_none());
}

/// What became of a decision is read in the commits: whoever has the project
/// has it, even once the entry is gone.
#[test]
fn the_past_of_a_decision_is_in_the_commits() {
    let dir = temp("notes-past");
    write(
        &dir,
        vec![
            entry(1, "Prices in cents", "Ada"),
            entry(2, "No cookies", "Nora"),
        ],
    );
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "What we agreed"]);
    write(&dir, vec![entry(1, "Prices in euros", "Ada")]);
    git(&dir, &["commit", "-q", "-am", "The bank wants euros"]);
    let mut h = opened(&dir);
    h.state_mut().run(CommandId::ShowMemory);
    settle(&mut h);
    assert!(h.query_by_label("No cookies").is_none());
    let history = format!("{} History", vyron_ui::icons::HISTORY);
    click_and_wait(&mut h, &history);
    h.get_by_label("Before: Prices in cents");
    assert_eq!(
        h.query_all_by_label("No cookies").count(),
        2,
        "written, then taken out"
    );
    h.get_by_label("Taken out");
    click(&mut h, &history);
    // That of one entry, then all of it again.
    click_and_wait(&mut h, "History of this entry");
    h.get_by_label("Before: Prices in cents");
    assert!(h.query_by_label("Taken out").is_none());
    click(&mut h, "The whole history");
    h.get_by_label("Taken out");
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a folder not trusted, Git does not run: it is said, and the past is
/// there once the person trusts it.
#[test]
fn the_past_waits_for_the_folder_to_be_trusted() {
    let dir = std::fs::canonicalize(temp("notes-past-held")).unwrap();
    write(&dir, vec![entry(1, "Prices in cents", "Ada")]);
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "What we agreed"]);
    let options = Options {
        trust_folders: true,
        ..Options::default()
    };
    let mut h = harness(options, vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowMemory);
    settle(&mut h);
    click_and_wait(&mut h, &format!("{} History", vyron_ui::icons::HISTORY));
    h.get_by_label_contains("VYRON does not run Git in it");
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    h.get_by_label("Written");
    let _ = std::fs::remove_dir_all(&dir);
}
