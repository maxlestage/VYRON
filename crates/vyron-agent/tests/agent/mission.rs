//! What a mission may spend is held by VYRON, whatever the model does; and
//! stopping one stops all it started.

use super::*;
use serde_json::json;

const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";

fn act(call: serde_json::Value) -> &'static str {
    Box::leak(format!("```json\n{call}\n```").into_boxed_str())
}

fn write(path: &str) -> &'static str {
    act(json!({"tool": "write_file", "path": path, "content": "x\n"}))
}

fn read() -> &'static str {
    act(json!({"tool": "read_file", "path": "src/lib.rs"}))
}

/// Does `replies` in the project within `budget`, the person answering
/// `go_on` at each limit and yes to the rest. What was said, and how many
/// times the model was asked.
fn within(
    root: &Path,
    budget: Budget,
    replies: Vec<&'static str>,
    go_on: Approval,
) -> (Vec<Update>, usize) {
    let (endpoint, server) = model(replies);
    let mut task = task(&endpoint, root, "Work");
    task.budget = budget;
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(task, &AtomicBool::new(false), &answers, |u| {
        match &u {
            Update::Reached(_) => answer.send(go_on).unwrap(),
            Update::Approve { .. } => answer.send(Approval::Once).unwrap(),
            _ => {}
        }
        updates.push(u);
    });
    (updates, server.join().unwrap().len())
}

fn reached(updates: &[Update]) -> Vec<Limit> {
    let limits = updates.iter().filter_map(|u| match u {
        Update::Reached(limit) => Some(*limit),
        _ => None,
    });
    limits.collect()
}

fn outcome(updates: &[Update]) -> &Outcome {
    match updates.last() {
        Some(Update::End(outcome, _)) => outcome,
        other => panic!("no end: {other:?}"),
    }
}

fn spent(updates: &[Update]) -> (Spent, Budget) {
    let last = updates.iter().rev().find_map(|u| match u {
        Update::Spent(spent, budget) => Some((*spent, *budget)),
        _ => None,
    });
    last.unwrap()
}

/// The model of these tests counts 120 tokens a reply.
#[test]
fn a_limit_reached_ends_the_mission_or_gives_as_much_again() {
    let none = Budget::steps(20);
    let steps = Budget { steps: 2, ..none };
    let tokens = Budget {
        tokens: 200,
        ..none
    };
    for (budget, limit) in [(steps, Limit::Steps), (tokens, Limit::Tokens)] {
        let root = project(&format!("limit-{limit:?}"));
        // Refused: the model is not asked a third time.
        let (told, asked) = within(&root, budget, vec![read(); 2], Approval::Refused);
        assert_eq!((reached(&told), asked), (vec![limit], 2));
        assert_eq!(outcome(&told), &Outcome::Reached(limit));
        assert_eq!((spent(&told).0.steps, spent(&told).0.tokens), (2, 240));
        // Lifted: twice as far, then asked again.
        let mut replies = vec![read(); 4];
        replies.push(END);
        let (told, asked) = within(&root, budget, replies, Approval::Once);
        assert_eq!((reached(&told), asked), (vec![limit; 2], 5));
        assert_eq!(outcome(&told), &Outcome::Done("Done.".into()));
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn a_mission_changes_no_more_files_than_it_may() {
    let budget = Budget {
        files: 2,
        ..Budget::steps(20)
    };
    let root = project("limit-files");
    // The same one again is not another one.
    let replies = vec![write("a.md"), write("b.md"), write("a.md"), write("c.md")];
    let (told, _) = within(&root, budget, replies, Approval::Refused);
    assert_eq!(reached(&told), [Limit::Files]);
    assert_eq!(outcome(&told), &Outcome::Reached(Limit::Files));
    assert_eq!(spent(&told).0.files, 2);
    let there = ["a.md", "b.md", "c.md"].map(|f| root.join(f).exists());
    assert_eq!(there, [true, true, false]);
    // What it did stays to review.
    let Some(Update::End(_, changes)) = told.last() else {
        panic!("no end");
    };
    assert_eq!(changes.len(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_mission_runs_no_more_commands_than_it_may() {
    let budget = Budget {
        commands: 1,
        ..Budget::steps(20)
    };
    let root = project("limit-commands");
    let asks = |command: &str| act(json!({"tool": "run", "command": command}));
    let replies = vec![asks("echo one> one.txt"), asks("echo two> two.txt")];
    let (told, _) = within(&root, budget, replies, Approval::Refused);
    assert_eq!(reached(&told), [Limit::Commands]);
    assert_eq!(outcome(&told), &Outcome::Reached(Limit::Commands));
    // The second is not even asked about.
    let questions = told.iter().filter(|u| matches!(u, Update::Approve { .. }));
    assert_eq!(questions.count(), 1);
    assert!(root.join("one.txt").exists() && !root.join("two.txt").exists());
    let _ = std::fs::remove_dir_all(root);
}

/// A model that goes round is told so: that it asks the same again, and that
/// half of its steps are gone. After a change, reading again is right.
#[test]
fn one_that_goes_round_is_told() {
    let root = project("round");
    let list = || act(json!({"tool": "list_files", "path": "."}));
    let replies = vec![read(), list(), read(), write("one.txt"), read(), END];
    let (endpoint, server) = model(replies);
    let mut task = task(&endpoint, &root, "Work");
    task.budget = Budget::steps(8);
    let (_answer, answers) = mpsc::channel();
    let mut told = Vec::new();
    run(task, &AtomicBool::new(false), &answers, |u| told.push(u));
    let asked = server.join().unwrap();
    assert_eq!(asked.len(), 6);
    let times = |n: usize, what: &str| asked[n].matches(what).count();
    let same = "You already asked exactly this";
    assert_eq!([times(2, same), times(3, same), times(5, same)], [0, 1, 1]);
    let half = "Half of your steps are gone, 4 are left";
    assert_eq!([times(3, half), times(4, half), times(5, half)], [0, 1, 1]);
    let _ = std::fs::remove_dir_all(root);
}

/// `...` is no answer: all it found would be lost. It is asked for words
/// once, and what it says then is taken, whatever it is.
#[test]
fn an_end_without_words_is_asked_again_once() {
    let end = |summary: &str| act(json!({"tool": "finish", "summary": summary}));
    for (replies, steps, wanted, asked) in [
        (vec![read(), end("..."), END], 9, "Done.", 3),
        (vec![end("…"), end(" ")], 9, "", 2),
        // Nothing is left to ask with.
        (vec![end("...")], 1, "", 1),
    ] {
        let root = project("no-words");
        let (endpoint, server) = model(replies);
        let mut task = task(&endpoint, &root, "Work");
        task.budget = Budget::steps(steps);
        let (_answer, answers) = mpsc::channel();
        let mut told = Vec::new();
        run(task, &AtomicBool::new(false), &answers, |u| told.push(u));
        let heard = server.join().unwrap();
        assert_eq!(heard.len(), asked);
        assert_eq!(outcome(&told), &Outcome::Done(wanted.into()));
        let again = heard[asked - 1].contains("Your summary says nothing");
        assert_eq!(again, asked > 1);
        let _ = std::fs::remove_dir_all(root);
    }
}

/// Before its last reply, a model is told that it is the last: what it found
/// would be lost with one more tool.
#[test]
fn the_last_reply_is_told_to_be_the_last() {
    let root = project("last-reply");
    let list = || act(json!({"tool": "list_files", "path": "."}));
    let (endpoint, server) = model(vec![read(), list(), END]);
    let mut task = task(&endpoint, &root, "Work");
    task.budget = Budget::steps(3);
    let (_answer, answers) = mpsc::channel();
    let mut told = Vec::new();
    run(task, &AtomicBool::new(false), &answers, |u| told.push(u));
    let asked = server.join().unwrap();
    let last = "One reply is left: make it finish";
    let times = |n: usize| asked[n].matches(last).count();
    assert_eq!([times(0), times(1), times(2)], [0, 0, 1]);
    assert!(asked[1].contains("2 steps left: finish soon"));
    assert!(matches!(outcome(&told), Outcome::Done(_)));
    let _ = std::fs::remove_dir_all(root);
}

/// A mission taken up again has what was left of it, not all of it again.
#[test]
fn what_was_spent_before_counts() {
    let root = project("limit-again");
    let (endpoint, server) = model(vec![read()]);
    let mut task = task(&endpoint, &root, "Work");
    task.budget = Budget::steps(3);
    task.spent = Spent {
        steps: 2,
        tokens: 500,
        ..Spent::default()
    };
    let (answer, answers) = mpsc::channel();
    answer.send(Approval::Refused).unwrap();
    let mut told = Vec::new();
    run(task, &AtomicBool::new(false), &answers, |u| told.push(u));
    assert_eq!(server.join().unwrap().len(), 1);
    assert!(told.contains(&Update::Step(3)));
    assert_eq!(outcome(&told), &Outcome::Reached(Limit::Steps));
    assert_eq!((spent(&told).0.steps, spent(&told).0.tokens), (3, 620));
    let _ = std::fs::remove_dir_all(root);
}

/// The command starts a program behind it, which would write a file later:
/// stopped, neither goes on.
#[cfg(unix)]
#[test]
fn stopping_a_mission_stops_all_it_started() {
    use std::time::{Duration, Instant};

    let root = project("stop-all");
    let command = "(sleep 2; echo late > late.txt) & echo $! > child.txt; sleep 60";
    let (endpoint, _server) = model(vec![act(json!({"tool": "run", "command": command}))]);
    let task = task(&endpoint, &root, "Work");
    let (answer, answers) = mpsc::channel();
    let cancel = AtomicBool::new(false);
    let began = Instant::now();
    let mut last = None;
    std::thread::scope(|s| {
        s.spawn(|| {
            let child = root.join("child.txt");
            while !std::fs::read_to_string(&child).is_ok_and(|t| t.ends_with('\n')) {
                assert!(began.elapsed() < Duration::from_secs(30), "never started");
                std::thread::sleep(Duration::from_millis(20));
            }
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        run(task, &cancel, &answers, |u| {
            if matches!(u, Update::Approve { .. }) {
                answer.send(Approval::Once).unwrap();
            }
            last = Some(u);
        });
    });
    assert!(matches!(last, Some(Update::End(Outcome::Stopped, _))));
    std::thread::sleep(Duration::from_millis(2500));
    assert!(!root.join("late.txt").exists(), "what it started went on");
    let _ = std::fs::remove_dir_all(root);
}
