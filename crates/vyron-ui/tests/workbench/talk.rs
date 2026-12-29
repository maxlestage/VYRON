//! The conversation with the assistant, found again at the next launch.

use crate::common::*;
use egui::{Event, Key};
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_ui::Options;

pub(crate) type Window = egui_kittest::Harness<'static, vyron_ui::Workbench>;

/// A launch of VYRON whose data is in `data`, on the project in `dir`.
pub(crate) fn launch(data: &Path, dir: &Path, endpoint: &str) -> Window {
    let options = Options {
        paths: Some(vyron_settings::Paths::under(data, data)),
        ..Options::default()
    };
    let mut h = harness(options, vec![]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint.into());
    });
    h.state_mut().open_folder(dir.to_path_buf());
    settle(&mut h);
    h
}

pub(crate) fn ask(h: &mut Window, command: CommandId, question: &str) {
    h.state_mut().run(command);
    h.run_steps(3);
    h.event(Event::Text(question.into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
}

pub(crate) fn shows(h: &Window, text: &str) -> bool {
    let label = egui_kittest::kittest::by().label_contains(text);
    h.query_all(label).next().is_some()
}

/// The conversations on the disk, and what they say.
fn kept(data: &Path) -> Vec<(PathBuf, String)> {
    let folder = vyron_settings::Paths::under(data, data).conversations;
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let files = entries.map(|e| e.path());
    files
        .filter(|f| f.extension().is_some_and(|e| e == "json"))
        .map(|f| (f.clone(), std::fs::read_to_string(&f).unwrap_or_default()))
        .collect()
}

/// Draws frames until what is on the disk is as `is` says.
pub(crate) fn wait_for_disk(
    h: &mut Window,
    data: &Path,
    is: impl Fn(&[(PathBuf, String)]) -> bool,
) {
    let start = std::time::Instant::now();
    while !is(&kept(data)) {
        let late = start.elapsed() > std::time::Duration::from_secs(15);
        assert!(!late, "never so on the disk: {:?}", kept(data));
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

pub(crate) fn project(name: &str) -> PathBuf {
    let dir = temp(name);
    std::fs::write(dir.join("notes.txt"), "one\n").unwrap();
    dir
}

/// VYRON ends in the middle of a mission: it is there at the next launch,
/// with what was done, and goes on from it.
#[test]
fn a_mission_cut_by_the_end_of_vyron_is_resumed() {
    let (data, dir) = (temp("talk-data"), project("talk-mission"));
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"first.txt\",\"content\":\"done\\n\"}\n```",
        "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
    ]);
    let mut h = launch(&data, &dir, &endpoint);
    ask(&mut h, CommandId::AskAgent, "Write the two files");
    wait_for(&mut h, "The agent wants to run this command");
    // In the list of the files changed: the action names it before.
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| {
            let text: String = text.split_whitespace().collect();
            text.contains("\"files\":[\"first.txt\"]")
        })
    });
    // It ends at once, with nothing told to the window.
    drop(h);

    let (endpoint, seen) = script_server_asked(vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"second.txt\",\"content\":\"done\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Both are written.\"}\n```",
    ]);
    let mut h = launch(&data, &dir, &endpoint);
    // It is shown with nothing asked.
    wait_for(&mut h, "This mission was interrupted");
    assert!(shows(&h, "Write the two files"));
    assert!(shows(&h, "Files changed: first.txt"));
    // The panel asks which models there are, and nothing else.
    let questions = || {
        let seen = seen.lock().unwrap();
        let questions = seen.iter().filter(|text| text.starts_with("POST"));
        questions.cloned().collect::<Vec<_>>()
    };
    assert!(questions().is_empty(), "{:?}", questions());
    settle(&mut h);
    h.get_by_label("Resume").click();
    wait_for(&mut h, "Both are written.");
    let first = questions().remove(0);
    for part in [
        "Write the two files",
        "This task was interrupted",
        "The files you had changed: first.txt.",
    ] {
        assert!(first.contains(part), "{part} is not in {first}");
    }
    assert!(dir.join("second.txt").exists());
    settle(&mut h);
    assert!(!shows(&h, "This mission was interrupted"));
    // Finished, it is told, and not offered again.
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter()
            .any(|(_, text)| text.contains("Both are written."))
    });
    drop(h);
    let mut h = launch(&data, &dir, &endpoint);
    h.state_mut().run(CommandId::AskAssistant);
    wait_for(&mut h, "Both are written.");
    assert!(!shows(&h, "Resume"));
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// The one that writes tests is the one that goes on with them: any other
/// would change the rest of the project.
#[test]
fn a_mission_is_resumed_by_the_same_agent() {
    let (data, dir) = (temp("talk-data"), project("talk-same-agent"));
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
    ]);
    let mut h = launch(&data, &dir, &endpoint);
    h.state_mut().run(CommandId::AskAgent);
    settle(&mut h);
    crate::ai::be(&mut h, "General", "Tests");
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| text.contains("interrupted"))
    });
    drop(h);
    let (endpoint, seen) = script_server_asked(vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"notes.txt\",\"content\":\"two\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"No test to write.\"}\n```",
    ]);
    let mut h = launch(&data, &dir, &endpoint);
    wait_for(&mut h, "This mission was interrupted");
    settle(&mut h);
    h.get_by_label("Resume").click();
    wait_for(&mut h, "No test to write.");
    {
        let seen = seen.lock().unwrap();
        let mut asked = seen.iter().filter(|text| text.starts_with("POST"));
        assert!(
            asked
                .next()
                .unwrap()
                .contains("Your work here is to write tests")
        );
    }
    let notes = std::fs::read_to_string(dir.join("notes.txt")).unwrap();
    assert_eq!(notes, "one\n");
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// Several agents were at work: they all start again, from the first one,
/// for what they did went away with their copy.
#[test]
fn a_mission_of_several_agents_is_resumed_by_all() {
    let (data, dir) = (temp("talk-data"), project("talk-relay"));
    let plan = "```json\n{\"tool\":\"finish\",\"summary\":\"Say one, then two.\"}\n```";
    let endpoint = script_server(vec![
        plan,
        "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
    ]);
    let mut h = launch(&data, &dir, &endpoint);
    h.state_mut().run(CommandId::AskAgent);
    settle(&mut h);
    h.get_by_label("Add an agent after").click();
    settle(&mut h);
    h.get_by_label("Advised team").click();
    settle(&mut h);
    h.event(egui::Event::Text("Say one".into()));
    h.run();
    h.key_press(Key::Enter);
    wait_for(&mut h, "The agent wants to run this command");
    wait_for_disk(&mut h, &data, |kept| {
        let told = |text: &str| text.contains("interrupted") && text.contains("\"then\"");
        kept.iter().any(|(_, text)| told(text))
    });
    drop(h);
    let done = "```json\n{\"tool\":\"finish\",\"summary\":\"All said.\"}\n```";
    let (endpoint, seen) = script_server_asked(vec![plan, done, done]);
    let mut h = launch(&data, &dir, &endpoint);
    wait_for(&mut h, "This mission was interrupted");
    settle(&mut h);
    h.get_by_label("Resume").click();
    until(&mut h, "all of them", |_| {
        let seen = seen.lock().unwrap();
        seen.iter().filter(|text| text.starts_with("POST")).count() == 3
    });
    let seen = seen.lock().unwrap();
    let asked: Vec<_> = seen.iter().filter(|r| r.starts_with("POST")).collect();
    assert!(asked[0].contains("You are number 1 of 3"));
    assert!(asked[0].contains("Do the task again from its start"));
    assert!(asked[1].contains("Say one, then two."));
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// Given up, a mission is not offered again.
#[test]
fn a_mission_given_up_is_not_offered_again() {
    let (data, dir) = (temp("talk-data"), project("talk-given-up"));
    let endpoint = script_server(vec![
        "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
    ]);
    let mut h = launch(&data, &dir, &endpoint);
    ask(&mut h, CommandId::AskAgent, "Say one");
    wait_for(&mut h, "The agent wants to run this command");
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| text.contains("interrupted"))
    });
    drop(h);
    let mut h = launch(&data, &dir, &endpoint);
    wait_for(&mut h, "This mission was interrupted");
    settle(&mut h);
    h.get_by_label("Give up").click();
    h.run_steps(2);
    assert!(!shows(&h, "This mission was interrupted"));
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| text.contains("stopped"))
    });
    drop(h);
    let mut h = launch(&data, &dir, &endpoint);
    h.state_mut().run(CommandId::AskAssistant);
    wait_for(&mut h, "Say one");
    assert!(!shows(&h, "This mission was interrupted"));
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// Each project has its conversation; a new one erases it from the disk, and
/// no secret is ever written there.
#[test]
fn each_project_has_its_conversation_until_a_new_one() {
    let data = temp("talk-data");
    let (one, two) = (project("talk-one"), project("talk-two"));
    let (endpoint, _) = model_server("It is written in the notes.");
    let key = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8rS1tU4vW7xY0zA1bC2");
    let mut h = launch(&data, &one, &endpoint);
    ask(&mut h, CommandId::AskAssistant, &format!("Where is {key}"));
    wait_for(&mut h, "It is written in the notes.");
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter()
            .any(|(_, text)| text.contains("in the notes") && text.contains("Where is"))
    });
    // The other project starts with nothing.
    h.state_mut().open_folder(two.clone());
    settle(&mut h);
    assert!(!shows(&h, "It is written in the notes."));
    ask(&mut h, CommandId::AskAssistant, "And the second");
    wait_for(&mut h, "It is written in the notes.");
    wait_for_disk(&mut h, &data, |kept| kept.len() == 2);
    // Back in the first, it is there, once.
    h.state_mut().open_folder(one.clone());
    settle(&mut h);
    assert!(shows(&h, "Where is") && !shows(&h, "And the second"));
    h.state_mut().open_folder(one.clone());
    settle(&mut h);
    let said = egui_kittest::kittest::by().label_contains("Where is");
    assert_eq!(h.query_all(said).count(), 1);
    for (_, text) in kept(&data) {
        assert!(!text.contains(&key), "{text}");
    }
    drop(h);

    let mut h = launch(&data, &one, &endpoint);
    h.state_mut().run(CommandId::AskAssistant);
    wait_for(&mut h, "Where is");
    settle(&mut h);
    h.get_by_label(vyron_core::i18n::EN.ai_new).click();
    h.run_steps(2);
    assert!(!shows(&h, "Where is"));
    let left = kept(&data);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].1.contains("And the second"));
    drop(h);
    for dir in [one, two, data] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Turned off, nothing is written, and what was kept is erased.
#[test]
fn turned_off_no_conversation_is_kept() {
    let (data, dir) = (temp("talk-data"), project("talk-off"));
    let (endpoint, _) = model_server("It is written in the notes.");
    let mut h = launch(&data, &dir, &endpoint);
    ask(&mut h, CommandId::AskAssistant, "Where is it");
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| text.contains("in the notes"))
    });
    h.state_mut()
        .change_settings(|s| s.ai.keep_conversations = false);
    h.state_mut().wait_until_idle();
    drop(h);
    let mut h = launch(&data, &dir, &endpoint);
    wait_for_disk(&mut h, &data, |kept| kept.is_empty());
    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(3);
    assert!(!shows(&h, "Where is it"));
    ask(&mut h, CommandId::AskAssistant, "Still there");
    wait_for(&mut h, "It is written in the notes.");
    settle(&mut h);
    assert!(kept(&data).is_empty());
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// Two windows on the same project: the second neither shows nor writes the
/// conversation of the first.
#[test]
fn a_second_window_leaves_the_conversation_of_the_first() {
    let (data, dir) = (temp("talk-data"), project("talk-windows"));
    let (endpoint, _) = model_server("It is written in the notes.");
    let mut first = launch(&data, &dir, &endpoint);
    ask(&mut first, CommandId::AskAssistant, "Asked in the first");
    wait_for_disk(&mut first, &data, |kept| {
        kept.iter().any(|(_, text)| text.contains("in the notes"))
    });
    let before = kept(&data);
    let mut second = launch(&data, &dir, &endpoint);
    second.state_mut().run(CommandId::AskAssistant);
    second.run_steps(3);
    assert!(!shows(&second, "Asked in the first"));
    ask(&mut second, CommandId::AskAssistant, "Asked in the second");
    wait_for(&mut second, "It is written in the notes.");
    settle(&mut second);
    drop(second);
    assert_eq!(kept(&data), before);
    drop(first);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// The conversation of a newer VYRON is left as it is, and one that is
/// damaged is set aside: the person is told of both.
#[test]
fn a_conversation_that_is_not_read_is_not_lost() {
    use vyron_core::i18n::EN;
    let (data, dir) = (temp("talk-data"), project("talk-newer"));
    let (endpoint, _) = model_server("It is written in the notes.");
    let mut h = launch(&data, &dir, &endpoint);
    ask(&mut h, CommandId::AskAssistant, "Where is it");
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| text.contains("in the notes"))
    });
    drop(h);
    let file = kept(&data).remove(0).0;
    let newer = r#"{"version": 3, "said": {"planet": "earth"}}"#;
    std::fs::write(&file, newer).unwrap();
    let mut h = launch(&data, &dir, &endpoint);
    wait_for(&mut h, crate::kept::sentence(EN.sf_kept_newer));
    ask(&mut h, CommandId::AskAssistant, "Still there");
    wait_for(&mut h, "It is written in the notes.");
    settle(&mut h);
    drop(h);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);

    std::fs::write(&file, r#"{"version": 1, "sa"#).unwrap();
    let mut h = launch(&data, &dir, &endpoint);
    wait_for(&mut h, crate::kept::sentence(EN.talk_lost));
    drop(h);
    assert!(vyron_core::safe_file::last_aside(&file).is_some());
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// A question sent before the conversation is read goes after it: nothing
/// that was kept is lost.
#[test]
fn a_question_asked_at_once_goes_after_what_was_kept() {
    let (data, one, two) = (temp("talk-data"), project("talk-a"), project("talk-b"));
    let (endpoint, _) = model_server("It is written in the notes.");
    let mut h = launch(&data, &one, &endpoint);
    ask(&mut h, CommandId::AskAssistant, "The first question");
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| text.contains("in the notes"))
    });
    drop(h);
    let mut h = launch(&data, &two, &endpoint);
    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(3);
    h.event(Event::Text("The second question".into()));
    h.run_steps(2);
    // The project opens and the question leaves in the same frame.
    h.state_mut().open_folder(one.clone());
    h.key_press(Key::Enter);
    wait_for_disk(&mut h, &data, |kept| {
        kept.iter().any(|(_, text)| {
            let first = text.find("The first question");
            let second = text.find("The second question");
            first.is_some() && first < second
        })
    });
    assert!(shows(&h, "The first question") && shows(&h, "The second question"));
    drop(h);
    for dir in [one, two, data] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
