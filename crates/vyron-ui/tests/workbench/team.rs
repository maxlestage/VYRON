//! Several agents at once: each goes on beside the conversation shown, and
//! the list says who works, who waits and what is ready to be read.

use crate::common::*;
use crate::talk::{Window, ask, launch, project, shows, wait_for_disk};
use egui_kittest::kittest::{NodeT, Queryable};
use vyron_core::CommandId;

const FIRST: &str =
    "```json\n{\"tool\":\"edit_file\",\"path\":\"notes.txt\",\"old\":\"one\",\"new\":\"two\"}\n```";
const SECOND: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"notes.txt\",\"old\":\"\\n\",\"new\":\" lines\\n\"}\n```";
const OTHER: &str =
    "```json\n{\"tool\":\"write_file\",\"path\":\"other.txt\",\"content\":\"new\\n\"}\n```";
const DONE: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"It is written.\"}\n```";

/// How many results the model has in this request, and the one it answers.
fn results(request: &str) -> usize {
    request.matches("Result of ").count()
}

/// A model for three missions, told apart by what they are asked.
fn model() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    model_that_says(|request| {
        let asked = |what: &str| request.contains(&format!("Request:\\n{what}"));
        match results(request) {
            0 if asked("Say two") => FIRST,
            0 | 1 if asked("Say lines") => SECOND,
            0 if asked("Another file") => OTHER,
            0 if asked("Break") => "```json\n{\"tool\":\"list_files\",\"path\":\"gone\"}\n```",
            _ => DONE,
        }
    })
}

/// Draws until this is so.
#[track_caller]
fn soon(h: &mut Window, what: impl Fn(&Window) -> bool) {
    let start = std::time::Instant::now();
    while !what(h) {
        assert!(start.elapsed().as_secs() < 20, "never so: {}", drawn(h));
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn propose(h: &mut Window) {
    h.state_mut().change_settings(|s| s.ai.agent_review = true);
}

fn new_conversation(h: &mut Window) {
    h.get_by_label("New conversation").click();
    settle(h);
}

/// Shows a conversation of the list.
fn open(h: &mut Window, about: &str) {
    let row =
        |n: &egui_kittest::Node<'_>| n.accesskit_node().role() == egui::accesskit::Role::Button;
    let label = egui_kittest::kittest::by().label(about);
    let node = h.query_all(label).find(row);
    node.unwrap_or_else(|| panic!("no row {about}")).click();
    settle(h);
}

/// Accepts what the agent shown proposes.
fn write(h: &mut Window) {
    let label = format!("{}  Write what is accepted", vyron_ui::icons::CHECK);
    h.get_by_label(&label).click_accesskit();
    h.step();
}

/// Two missions that want one file go one after the other, a third one does
/// not wait, and none is said done without a proof.
#[test]
fn two_agents_that_want_one_file_go_one_after_the_other() {
    let (data, dir) = (temp("team-data"), project("team-two"));
    let (endpoint, _seen) = model();
    let mut h = launch(&data, &dir, &endpoint);
    propose(&mut h);
    ask(&mut h, CommandId::AskAgent, "Say two");
    soon(&mut h, |h| shows(h, "Write what is accepted"));
    assert!(!shows(&h, "To review (1)"), "one conversation: no list");
    // Its changes wait for the person: it goes beside, nothing is lost.
    new_conversation(&mut h);
    assert!(!h.state().is_closing());
    soon(&mut h, |h| shows(h, "To review (1) · Not proved"));
    ask(&mut h, CommandId::AskAgent, "Say lines");
    soon(&mut h, |h| {
        shows(h, "Waits for notes.txt, taken by “Say two”")
    });
    new_conversation(&mut h);
    // The keyboard is there already.
    h.event(egui::Event::Text("Another file".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    // This one has its own file: it is over while the second one waits.
    soon(&mut h, |h| {
        let label = egui_kittest::kittest::by().label_contains("To review (1)");
        h.query_all(label).count() == 2
    });
    assert!(shows(&h, "Waits for notes.txt, taken by “Say two”"));
    let read = || std::fs::read_to_string(dir.join("notes.txt")).unwrap();
    assert_eq!(read(), "one\n");
    open(&mut h, "Say two");
    write(&mut h);
    soon(&mut h, |h| !shows(h, "Waits for notes.txt"));
    assert_eq!(read(), "two\n");
    // The second one starts from what the first one wrote.
    open(&mut h, "Say lines");
    soon(&mut h, |h| shows(h, "Write what is accepted"));
    write(&mut h);
    soon(&mut h, |_| read() == "two lines\n");
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// What is typed while an agent works goes to another one; each is stopped
/// alone, and what is over is taken off the list.
#[test]
fn a_task_typed_while_an_agent_works_goes_to_another() {
    let (data, dir) = (temp("team-also-data"), project("team-also"));
    let (endpoint, _seen) = model_that_says(|request| {
        let first = request.contains("Request:\\nWait for me");
        match first && results(request) == 0 {
            true => "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
            false => DONE,
        }
    });
    let mut h = launch(&data, &dir, &endpoint);
    h.state_mut().change_settings(|s| s.ai.agent_copy = true);
    ask(&mut h, CommandId::AskAgent, "Wait for me");
    soon(&mut h, |h| shows(h, "The agent wants to run this command"));
    let also = "Give it to another agent, at the same time";
    assert!(h.query_by_label(also).is_none(), "nothing is typed");
    h.state_mut().run(CommandId::AskAgent);
    h.run_steps(3);
    h.event(egui::Event::Text("Be quick".into()));
    h.run_steps(2);
    h.get_by_label(also).click();
    settle(&mut h);
    soon(&mut h, |h| shows(h, "It is written."));
    soon(&mut h, |h| shows(h, "Waits for you"));
    h.get_by_label("Stop “Wait for me”").click();
    settle(&mut h);
    soon(&mut h, |h| shows(h, "Stopped"));
    h.get_by_label("Remove “Wait for me” from the list").click();
    settle(&mut h);
    // The last message of the window still names it.
    assert!(h.query_by_label("Wait for me").is_none());
    assert!(shows(&h, "It is written."));
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// VYRON ends while an agent works beside: its conversation is in the list
/// at the next launch, interrupted, and the one shown is there too.
#[test]
fn the_agents_beside_are_found_again() {
    let (data, dir) = (temp("team-kept-data"), project("team-kept"));
    let (endpoint, _seen) =
        model_that_says(|request| match request.contains("Request:\\nWait for me") {
            true => "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
            false => DONE,
        });
    let mut h = launch(&data, &dir, &endpoint);
    h.state_mut().change_settings(|s| s.ai.agent_copy = true);
    ask(&mut h, CommandId::AskAgent, "Wait for me");
    soon(&mut h, |h| shows(h, "The agent wants to run this command"));
    new_conversation(&mut h);
    ask(&mut h, CommandId::AskAgent, "Be quick");
    soon(&mut h, |h| shows(h, "It is written."));
    wait_for_disk(&mut h, &data, |kept| {
        let all = |text: &str| text.contains("Wait for me") && text.contains("It is written.");
        kept.iter().any(|(_, text)| all(text))
    });
    drop(h);
    let mut h = launch(&data, &dir, &endpoint);
    soon(&mut h, |h| shows(h, "Interrupted"));
    assert!(shows(&h, "It is written."));
    open(&mut h, "Wait for me");
    soon(&mut h, |h| shows(h, "This mission was interrupted"));
    assert!(shows(&h, "Be quick"), "the other one is in the list");
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}

/// Project Graph says where the agents of the project are, beside what is
/// wrong there; what is asked about it is answered with its elements.
#[test]
fn the_graph_shows_the_agents_and_answers_about_them() {
    let (data, dir) = (temp("team-graph-data"), project("team-graph"));
    let pack = "import os\n\n\ndef pack(name):\n    os.system(\"tar cf \" + name)\n";
    std::fs::write(dir.join("pack.py"), pack).unwrap();
    std::fs::write(
        dir.join("shop.py"),
        "from pack import pack\n\npack(\"a\")\n",
    )
    .unwrap();
    const EDIT: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"pack.py\",\"old\":\"tar cf\",\"new\":\"tar czf\"}\n```";
    let (endpoint, seen) = model_that_says(|request| {
        if request.contains("The question: ") {
            return "pack.py [1] runs a shell [4] while an agent changes it [5].";
        }
        match results(request) {
            0 => EDIT,
            _ => DONE,
        }
    });
    let mut h = launch(&data, &dir, &endpoint);
    propose(&mut h);
    ask(&mut h, CommandId::AskAgent, "Pack smaller");
    soon(&mut h, |h| shows(h, "Write what is accepted"));
    // Another conversation is shown: the agent is found from the graph.
    new_conversation(&mut h);
    assert!(!shows(&h, "Write what is accepted"));
    h.state_mut().run(CommandId::ShowGraph);
    soon(&mut h, |h| shows(h, "Agents here (1)"));
    soon(&mut h, |h| shows(h, "Command run through a shell"));
    soon(&mut h, |h| shows(h, "pack.py:5"));
    h.get_by_label("Command run through a shell").hover();
    h.run_steps(2);
    let place = |h: &Window| h.query_all_by_label("pack.py").count();
    assert!(place(&h) > 0, "where the agent is: {}", drawn(&h));
    h.query_all_by_label("pack.py").last().unwrap().click();
    settle(&mut h);
    soon(&mut h, |h| shows(h, "High · line 5"));
    assert!(shows(&h, "Agents here (1)"));
    let hint = |n: &egui_kittest::Node<'_>| {
        n.accesskit_node().placeholder() == Some("Ask the AI about pack.py…")
    };
    let field = h.query_all_by_role(egui::accesskit::Role::TextInput);
    field.into_iter().find(hint).expect("the question").focus();
    h.run_steps(2);
    h.event(egui::Event::Text("What is wrong here?".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    soon(&mut h, |h| shows(h, "Cited in the answer (3)"));
    assert!(shows(&h, "See the text sent to the AI"));
    let asked = seen.lock().unwrap().last().unwrap().clone();
    for said in [
        "[1] pack.py",
        "] Command run through a shell",
        "] Pack smaller",
    ] {
        assert!(asked.contains(said), "{said}: {asked}");
    }
    // Its conversation is one click away.
    h.get_by_label("[5] Pack smaller: To review (1) · Not proved")
        .click();
    settle(&mut h);
    soon(&mut h, |h| shows(h, "Write what is accepted"));
    drop(h);
    let _ = (std::fs::remove_dir_all(dir), std::fs::remove_dir_all(data));
}
