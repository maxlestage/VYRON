//! What the agent starts waits until VYRON runs nothing else in the project.

use super::*;
use std::sync::atomic::Ordering;
use vyron_core::process::{Runs, Who};

fn act(tool: &str, command: &str) -> &'static str {
    let call = serde_json::json!({"tool": tool, "command": command});
    Box::leak(format!("```json\n{call}\n```").into_boxed_str())
}

const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";

/// Does these actions, each allowed; `see` is told of what happens as it
/// does. What it said, and what the model was sent.
fn work(
    name: &str,
    actions: &[&'static str],
    cancel: &AtomicBool,
    see: &mut dyn FnMut(&Path, &Runs, &Permit, &Update),
) -> (Vec<Update>, Vec<String>) {
    let root = project(name);
    let mut replies = actions.to_vec();
    replies.push(END);
    let (endpoint, server) = model(replies);
    let runs = Runs::default();
    let mut asked = task(&endpoint, &root, "Look");
    asked.runs = runs.clone();
    let permit = asked.commands.clone();
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(asked, cancel, &answers, |u| {
        if matches!(u, Update::Approve { .. }) {
            answer.send(Approval::Once).unwrap();
        }
        see(&root, &runs, &permit, &u);
        updates.push(u);
    });
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(store(&root));
    // Stopped, it asks nothing more of the model: that one still listens.
    let seen = match updates.last() {
        Some(Update::End(Outcome::Stopped, _)) => Vec::new(),
        _ => server.join().unwrap(),
    };
    (updates, seen)
}

fn result(updates: &[Update]) -> (bool, &str) {
    let one = |u: &'_ Update| matches!(u, Update::Result(..));
    match updates.iter().find(|u| one(u)) {
        Some(Update::Result(ok, text)) => (*ok, text),
        _ => panic!("no result: {updates:?}"),
    }
}

/// Test Radar runs when the command is allowed, and ends once the person was
/// told that the agent waits. Meanwhile it wrote a file of the project.
#[test]
fn a_command_and_the_tests_wait_for_test_radar() {
    let shows = if cfg!(windows) { "type" } else { "cat" };
    for tool in ["run", "run_tests"] {
        let mut going = None;
        let mut told = Vec::new();
        let command = format!("{shows} data.txt");
        let (updates, seen) = work(
            &format!("turn-{tool}"),
            &[act(tool, &command)],
            &AtomicBool::new(false),
            &mut |root, runs, _, update| match update {
                Update::Approve { .. } => {
                    std::fs::write(root.join("data.txt"), "before").unwrap();
                    going = Some(runs.enter(Who::TestRadar, root));
                }
                Update::Waits(who) => {
                    told.push(*who);
                    if who.is_some() {
                        std::fs::write(root.join("data.txt"), "after").unwrap();
                        going = None;
                    }
                }
                Update::Result(..) => {
                    // The last text it had is the one that is copied.
                    let copies = std::fs::read_dir(store(root)).unwrap().flatten();
                    let kept = |dir: PathBuf| holds(&dir, "after") && !holds(&dir, "before");
                    assert!(copies.into_iter().any(|d| kept(d.path())), "{tool}");
                }
                _ => {}
            },
        );
        assert_eq!(told, [Some(Who::TestRadar), None], "{tool}");
        let (ok, text) = result(&updates);
        assert_eq!(ok, tool == "run", "{text}");
        assert!(text.contains("after"), "{text}");
        let waited = "It waited 0 s before it started: Test Radar was running in this project.";
        assert!(text.contains(waited), "{text}");
        // It was over by then: it slowed nothing down.
        assert!(!text.contains("at the same time"), "{text}");
        assert!(seen[1].contains(waited), "{}", seen[1]);
    }
}

/// Whether a file under a folder holds this text, and nothing else.
fn holds(dir: &Path, text: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|e| {
        let path = e.path();
        if path.is_dir() {
            return holds(&path, text);
        }
        std::fs::read(&path).is_ok_and(|b| b == text.as_bytes())
    })
}

#[test]
fn stopping_or_leaving_ends_the_wait_and_nothing_runs() {
    for left in [false, true] {
        let cancel = AtomicBool::new(false);
        let mut going = None;
        let (updates, seen) = work(
            if left { "turn-left" } else { "turn-stopped" },
            &[act("run", "echo ran > ran")],
            &cancel,
            &mut |root, runs, permit, update| match update {
                Update::Approve { .. } => going = Some(runs.enter(Who::BuildFlow, root)),
                Update::Waits(Some(_)) if left => permit.withdraw(),
                Update::Waits(Some(_)) => cancel.store(true, Ordering::Relaxed),
                Update::End(..) => assert!(!root.join("ran").exists()),
                _ => {}
            },
        );
        assert!(updates.contains(&Update::Waits(Some(Who::BuildFlow))));
        assert!(!updates.contains(&Update::Waits(None)));
        if left {
            assert_eq!(held(&updates), [Held::Withdrawn]);
            assert!(seen[1].contains("opened another project"), "{}", seen[1]);
        } else {
            assert!(matches!(
                updates.last(),
                Some(Update::End(Outcome::Stopped, _))
            ));
        }
        // Its place was never taken: nobody ran beside.
        assert_eq!(going.unwrap().beside(), []);
    }
}

/// The person starts something while a command of the agent runs: only one
/// that fails says so.
#[test]
fn what_ran_beside_a_failure_is_told() {
    for (command, says) in [("exit 3", true), ("echo fine", false)] {
        let mut going = None;
        let mut other = std::env::temp_dir();
        other.push("vyron-agent-turn-other");
        let (updates, _) = work(
            if says { "turn-fails" } else { "turn-fine" },
            &[act("run", command)],
            &AtomicBool::new(false),
            // In another folder: it is not waited for.
            &mut |_, runs, _, update| {
                if matches!(update, Update::Approve { .. }) {
                    going = Some(runs.enter(Who::Observatory, &other));
                }
            },
        );
        let (_, text) = result(&updates);
        let told = "Performance Observatory was running at the same time";
        assert_eq!(text.contains(told), says, "{text}");
        assert!(!text.contains("It waited"), "{text}");
    }
}
