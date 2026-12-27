//! The journal of what the AI did: each agreement and each action is in it,
//! and what is private is not.

use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_journal::{Book, Entry, Search, What, Who};
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench, icons};

type Window = Harness<'static, Workbench>;

const LIB: &str = "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n";

/// A project of one file, open, the model following a script; and the folder
/// where VYRON keeps its files.
fn window(name: &str, replies: Vec<&'static str>) -> (Window, PathBuf, PathBuf) {
    let (dir, data) = (temp(name), temp(&format!("{name}-data")));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), LIB).unwrap();
    let options = Options {
        paths: Some(Paths::under(&data, &data)),
        ..Options::default()
    };
    let mut h = harness(options, vec![]);
    let endpoint = script_server(replies);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.models.insert("custom".into(), "tiny".into());
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("src/lib.rs"));
    settle(&mut h);
    (h, dir, data)
}

fn ask(h: &mut Window, command: CommandId, request: &str) {
    h.state_mut().run(command);
    h.run();
    h.run();
    h.event(Event::Text(request.into()));
    h.run();
    h.key_press(Key::Enter);
}

/// What the journal holds once the window is closed, the oldest first.
fn journal(mut h: Window, data: &Path) -> Vec<Entry> {
    h.state_mut().run(CommandId::Quit);
    h.step();
    drop(h);
    let book = Book::open(&Paths::under(data, data).ai_journal).unwrap();
    assert!(book.check().unwrap().faults.is_empty());
    let search = Search {
        most: 500,
        ..Search::default()
    };
    let lines = book.read(&search).unwrap();
    lines.into_iter().rev().map(|l| l.entry).collect()
}

/// The lines that say this, as `who what on said ok`.
fn told(entries: &[Entry]) -> Vec<String> {
    let of = |e: &Entry| {
        let who = match &e.who {
            Who::Person => "you",
            Who::Agent => "ai",
            Who::External(name) => name,
            Who::Vyron => "vyron",
        };
        format!("{who} {:?} {:?} {:?} {:?}", e.what, e.on, e.said, e.ok)
    };
    entries.iter().map(of).collect()
}

#[track_caller]
fn assert_told(entries: &[Entry], lines: &[&str]) {
    let told = told(entries);
    let mut from = 0;
    for line in lines {
        let found = told[from..].iter().position(|t| t == line);
        from += 1 + found.unwrap_or_else(|| panic!("{line}\nin\n{}", told.join("\n")));
    }
}

#[test]
fn a_mission_is_written_from_its_request_to_what_is_undone() {
    let (mut h, dir, data) = window(
        "journal-mission",
        vec![
            "```json\n{\"tool\":\"read_file\",\"path\":\"src/lib.rs\"}\n```",
            "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```",
            "```json\n{\"tool\":\"run\",\"command\":\"echo checked\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"Fixed add.\"}\n```",
        ],
    );
    // Never in the clear in a file of VYRON.
    let key = ["sk", "-proj-", &"a1B2".repeat(12)].concat();
    ask(&mut h, CommandId::AskAgent, &format!("Fix add, not {key}"));
    wait_for(&mut h, "The agent wants to run this command");
    h.get(by().label_contains("Allow")).scroll_to_me();
    h.run();
    h.get(by().label_contains("Allow")).click();
    wait_for(&mut h, "Files changed: 1");
    h.run();
    h.get(by().label_contains("Undo all")).click();
    h.step();
    settle(&mut h);
    let entries = journal(h, &data);
    assert_told(
        &entries,
        &[
            r#"ai Did "src/lib.rs" "read" None"#,
            r#"ai Did "src/lib.rs" "edit" None"#,
            r#"ai Changed "~ src/lib.rs" "" None"#,
            r#"ai Did "echo checked" "run" None"#,
            r#"ai Question "echo checked" "command" None"#,
            r#"you Answered "echo checked" "once" Some(true)"#,
            // No test ran: it is not told as proved.
            r#"ai Ended "Fixed add." "done" Some(false)"#,
            r#"you Undone "src/lib.rs" "" None"#,
        ],
    );
    let asked = &entries[0];
    assert_eq!((&asked.what, &asked.who), (&What::Asked, &Who::Person));
    assert!(asked.said.starts_with("Fix add, not "), "{}", asked.said);
    assert!(asked.on.ends_with("tiny"), "{}", asked.on);
    // One task, of this project; nothing of what the file holds.
    assert!(!asked.task.is_empty());
    assert!(entries.iter().all(|e| e.task == asked.task));
    // As the disk gives it: on Windows, not as `temp` writes it.
    assert_eq!(Path::new(&asked.project), dir.canonicalize().unwrap());
    let all = told(&entries).join("\n");
    assert!(!all.contains(&key) && !all.contains("a - b"), "{all}");
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn what_is_accepted_and_refused_of_a_proposal_is_written() {
    let (mut h, dir, data) = window(
        "journal-review",
        vec![
            "```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"Fixed.\\n\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"Proposed.\"}\n```",
            "```json\n{\"tool\":\"write_file\",\"path\":\"MORE.md\",\"content\":\"More.\\n\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"Again.\"}\n```",
        ],
    );
    h.state_mut().change_settings(|s| s.ai.agent_review = true);
    ask(&mut h, CommandId::AskAgent, "Write a note");
    wait_for(&mut h, "Nothing is written before you accept");
    let write = format!("{}  Write what is accepted", icons::CHECK);
    h.get_by_label(&write).click_accesskit();
    h.step();
    settle(&mut h);
    assert!(dir.join("NOTES.md").exists());
    ask(&mut h, CommandId::AskAgent, "Write more");
    wait_for(&mut h, "Nothing is written before you accept");
    h.get(by().label_contains("Refuse all")).click_accesskit();
    h.step();
    settle(&mut h);
    let entries = journal(h, &data);
    assert_told(
        &entries,
        &[
            r#"you Accepted "NOTES.md" "" None"#,
            r#"you Refused "MORE.md" "" None"#,
        ],
    );
    // Two requests, two tasks.
    let asked = entries.iter().filter(|e| e.what == What::Asked);
    let tasks: std::collections::BTreeSet<_> = asked.map(|e| &e.task).collect();
    assert_eq!(tasks.len(), 2);
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn a_question_and_a_change_in_the_editor_are_written() {
    let (mut h, dir, data) = window(
        "journal-edit",
        vec![
            "It subtracts.",
            "```rust\npub fn sum(a: i32, b: i32) -> i32 {\n```",
        ],
    );
    ask(&mut h, CommandId::AskAssistant, "What is add?");
    wait_for(&mut h, "It subtracts.");
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select(0, 4);
    h.state_mut().run(CommandId::EditWithAssistant);
    h.run_steps(3);
    h.event(Event::Text("Name it sum".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    let accept = h.state().strings().ai_accept;
    let start = std::time::Instant::now();
    while !(h.query(by().label_contains(accept))).is_some_and(|a| !a.accesskit_node().is_disabled())
    {
        assert!(start.elapsed().as_secs() < 15, "{}", drawn(&h));
        wait(&mut h, 20);
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(3);
    let entries = journal(h, &data);
    let ends = |e: &&Entry| e.what == What::Ended;
    assert_eq!(entries[0].said, "What is add?");
    assert_eq!(entries.iter().find(ends).unwrap().said, "answered");
    assert!(
        entries
            .iter()
            .any(|e| e.what == What::Sent && e.on.contains("lib.rs"))
    );
    assert_told(&entries, &[r#"you Accepted "src/lib.rs" "editor" None"#]);
    // The answer itself is not kept there.
    assert!(!told(&entries).join("\n").contains("It subtracts."));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(data);
}
