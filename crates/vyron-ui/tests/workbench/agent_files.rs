//! What the agent changed or deleted is found again after VYRON was closed.

use crate::common::*;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench, icons};

/// Not a text: bytes that no encoding would give back.
const LOGO: &[u8] = b"\x00\xff\xfeVYRON\r\n\x80\x00";
#[cfg(unix)]
const MODE: u32 = 0o755;

/// A project with a logo, and the folder where VYRON keeps its files.
fn shop() -> (PathBuf, PathBuf) {
    let dir = temp("agent-files");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let logo = dir.join("data/logo.bin");
    std::fs::write(&logo, LOGO).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&logo, std::fs::Permissions::from_mode(MODE)).unwrap();
    }
    (dir, temp("agent-files-data"))
}

fn open(dir: &Path, data: &Path) -> Harness<'static, Workbench> {
    let options = Options {
        paths: Some(Paths::under(data, data)),
        ..Options::default()
    };
    let mut h = harness(options, vec![]);
    h.state_mut().open_folder(dir.to_path_buf());
    settle(&mut h);
    h
}

/// Asks the agent for something, the model following a script.
fn ask(h: &mut Harness<'static, Workbench>, replies: Vec<&'static str>) {
    let endpoint = script_server(replies);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Tidy up".into()));
    h.run();
    h.key_press(Key::Enter);
}

/// The logo is as it was, its permissions too.
fn assert_back(dir: &Path) {
    let logo = dir.join("data/logo.bin");
    assert_eq!(std::fs::read(&logo).unwrap(), LOGO);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&logo).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, MODE);
    }
}

/// The lists of the copies.
fn lists(data: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![Paths::under(data, data).copies];
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().path())
        {
            if path.is_dir() {
                folders.push(path);
            } else if path.ends_with("entries.jsonl") {
                found.push(path);
            }
        }
    }
    found
}

fn put_back(h: &mut Harness<'static, Workbench>, what: &str) {
    h.state_mut().run(CommandId::ShowAgentFiles);
    settle(h);
    // Its line in the list: the conversation may name the file too.
    h.get_by_label("logo.bin  data");
    h.get_by_label(what);
    // In the conversation, found again too, and in the list.
    assert_eq!(h.query_all_by_label("Tidy up").count(), 2);
    h.get_by_label("Put back").click();
    h.step();
    settle(h);
}

#[test]
fn a_file_the_agent_deleted_is_found_after_vyron_is_closed() {
    let (dir, data) = shop();
    let mut h = open(&dir, &data);
    ask(
        &mut h,
        vec![
            "```json\n{\"tool\":\"delete_file\",\"path\":\"data/logo.bin\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"All tidy.\"}\n```",
        ],
    );
    wait_for(&mut h, "All tidy.");
    // The way to it is under the files of the task.
    h.get_by_label("Find these files again later");
    assert!(!dir.join("data/logo.bin").exists());
    drop(h);

    let mut h = open(&dir, &data);
    put_back(&mut h, "deleted");
    assert_back(&dir);
    // In the window too, which covers the status bar.
    h.get_by_label(&format!("{}  data/logo.bin is back.", icons::INFO));
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(data);
}

/// VYRON stops after the copy and before it notes that the file is deleted:
/// nobody knows who did it, and it is found again all the same.
#[test]
fn a_file_is_found_again_when_vyron_was_stopped_in_the_middle() {
    let (dir, data) = shop();
    let mut h = open(&dir, &data);
    ask(
        &mut h,
        vec![
            "```json\n{\"tool\":\"delete_file\",\"path\":\"data/logo.bin\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"All tidy.\"}\n```",
        ],
    );
    wait_for(&mut h, "All tidy.");
    drop(h);
    // As it was at that moment: the last line is not written yet.
    let lists = lists(&data);
    let [list] = lists.as_slice() else {
        panic!("one task: {lists:?}");
    };
    let text = std::fs::read_to_string(list).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    std::fs::write(list, format!("{}\n", lines[0])).unwrap();

    let mut h = open(&dir, &data);
    put_back(&mut h, "copied before a change");
    assert_back(&dir);
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(data);
}

/// The commands start in a folder `cmd` does not take, on Windows.
#[cfg(unix)]
#[test]
fn what_a_command_deletes_is_told_first_and_found_again() {
    let (dir, data) = shop();
    let mut h = open(&dir, &data);
    ask(
        &mut h,
        vec![
            "```json\n{\"tool\":\"run\",\"command\":\"rm data/logo.bin\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"All tidy.\"}\n```",
        ],
    );
    wait_for(&mut h, "The agent wants to run this command");
    // No Git here: every file of the project is copied, and nothing is left
    // out.
    h.get_by_label_contains("VYRON first keeps a copy");
    assert!(h.query_by_label_contains("Without a copy").is_none());
    assert!(dir.join("data/logo.bin").exists());
    h.get_by_label_contains("Allow").click();
    wait_for(&mut h, "All tidy.");
    assert!(!dir.join("data/logo.bin").exists());
    drop(h);

    let mut h = open(&dir, &data);
    put_back(&mut h, "touched by a command");
    assert_back(&dir);
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(data);
}
