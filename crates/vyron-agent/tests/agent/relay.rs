//! One mission done by several agents, one after the other: each finds what
//! those before did, none goes out of its work, and nothing is written in the
//! project before the person accepts it.

use super::copy::{Seen, done, paths};
use super::levels::{files, prepared};
use super::*;
use vyron_agent::verdict::{Given, Unchecked};
use vyron_agent::{Handed, Specialty};

const PLAN: &str =
    "```json\n{\"tool\":\"finish\",\"summary\":\"Change `src/lib.rs:2`, then write a test.\"}\n```";
const FIX: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```";
const NEW: &str = "```json\n{\"tool\":\"write_file\",\"path\":\"src/twice.rs\",\"content\":\"pub fn twice() {}\\n\"}\n```";
const DONE: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"The sum is right now.\"}\n```";
const LOOK: &str = "```json\n{\"tool\":\"changes\"}\n```";
const AGAIN: &str = "```json\n{\"tool\":\"finish\",\"again\":true,\"summary\":\"- `src/lib.rs:1`: twice is missing.\"}\n```";
const GOOD: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Nothing to say.\"}\n```";
/// What only reads tries to change all the same.
const TRY: &str =
    "```json\n{\"tool\":\"write_file\",\"path\":\"src/mine.rs\",\"content\":\"x\"}\n```";
const RUN: &str = "```json\n{\"tool\":\"run\",\"command\":\"echo out > src/out.rs\"}\n```";

const TEAM: [Specialty; 3] = [
    Specialty::Architect,
    Specialty::Developer,
    Specialty::Review,
];

fn team(root: &Path, level: Autonomy, replies: Vec<&'static str>) -> Seen {
    let before = files(root);
    done(root, &before, replies, Approval::Always, |task| {
        task.reach = Reach {
            level,
            ..Reach::of(TEAM[0])
        };
        task.then = TEAM[1..].to_vec();
        if level != Autonomy::Act {
            task.copy = None;
        }
    })
}

fn turns(seen: &Seen) -> Vec<Specialty> {
    let turns = seen.told.iter().filter_map(|update| match update {
        Update::Turn(specialty) => Some(*specialty),
        _ => None,
    });
    turns.collect()
}

fn handed(seen: &Seen) -> Vec<&Handed> {
    let handed = seen.told.iter().filter_map(|update| match update {
        Update::Handed(handed) => Some(&**handed),
        _ => None,
    });
    handed.collect()
}

fn verdict(seen: &Seen) -> &Verdict {
    let mut told = seen.told.iter();
    let verdict = told.find_map(|update| match update {
        Update::Verdict(verdict) => Some(&**verdict),
        _ => None,
    });
    verdict.unwrap()
}

/// The plan reaches the one that writes, and what it wrote the one that
/// reviews, who sends it back once.
#[test]
fn the_work_goes_from_one_to_the_next_and_back_once() {
    let root = prepared("relay");
    let replies = vec![
        PLAN, FIX, DONE, LOOK, AGAIN, // it goes back
        NEW, DONE, LOOK, GOOD,
    ];
    let seen = team(&root, Autonomy::Act, replies);
    use Specialty::{Architect, Developer, Review};
    let all = [Architect, Developer, Review, Developer, Review];
    assert_eq!(turns(&seen), all);
    assert!(seen.model[1].contains("Change `src/lib.rs:2`"), "the plan");
    assert!(!seen.model[1].contains("\\\"again\\\":true"));
    assert!(seen.model[3].contains("Under review. Changed by the agents before you"));
    assert!(seen.model[3].contains("\\\"again\\\":true"));
    let changes = &seen.model[4];
    assert!(
        changes.contains("-    a - b") && changes.contains("+    a + b"),
        "{changes}"
    );
    assert!(seen.model[5].contains("twice is missing"), "what is asked");
    assert!(
        seen.model[8].contains("+pub fn twice() {}"),
        "it looks again"
    );
    // Each is told by itself, with what VYRON saw of it.
    let handed = handed(&seen);
    assert_eq!(handed.len(), 5);
    assert!(matches!(&handed[0].given, Some(Given::Plan(plan)) if plan.files == 1));
    assert!(
        matches!(&handed[2].given, Some(Given::Review(r)) if r.files == 1 && r.unread.is_empty())
    );
    assert!(
        matches!(&handed[4].given, Some(Given::Review(r)) if r.files == 2 && r.unread.is_empty())
    );
    assert_eq!(paths(&seen.changes), ["src/lib.rs", "src/twice.rs"]);
    assert!(matches!(&seen.outcome, Outcome::Done(said) if said == "Nothing to say."));
    // The whole is judged as the work of the one that wrote.
    let verdict = verdict(&seen);
    assert!(matches!(verdict.given, Some(Given::Tests(_))));
    assert!(!verdict.unchecked.contains(&Unchecked::ToCorrect));
    let _ = std::fs::remove_dir_all(root);
}

/// Two that never agree do not go on for ever, and the person knows.
#[test]
fn what_is_still_asked_at_the_end_is_told() {
    let root = prepared("relay-again");
    let replies = vec![PLAN, FIX, DONE, LOOK, AGAIN, DONE, LOOK, AGAIN];
    let seen = team(&root, Autonomy::Act, replies);
    assert_eq!(turns(&seen).len(), 5);
    let verdict = verdict(&seen);
    assert!(verdict.unchecked.contains(&Unchecked::ToCorrect));
    assert_eq!(verdict.holds(), Some(false));
    let _ = std::fs::remove_dir_all(root);
}

/// Those that only read write nothing, though another of the mission does:
/// neither a file nor a command of theirs goes through.
#[test]
fn each_keeps_to_its_own_work() {
    let root = prepared("relay-kept");
    let replies = vec![TRY, RUN, PLAN, FIX, DONE, TRY, RUN, GOOD];
    let seen = team(&root, Autonomy::Act, replies);
    let went: Vec<bool> = (seen.told.iter())
        .filter_map(|update| match update {
            Update::Result(well, _) => Some(*well),
            _ => None,
        })
        .collect();
    assert_eq!(went, [false, false, true, false, false]);
    assert_eq!(paths(&seen.changes), ["src/lib.rs"]);
    let _ = std::fs::remove_dir_all(root);
}

/// At the level that proposes, without a copy: what one proposes, the next
/// one reads, and the disk does not change.
#[test]
fn what_is_proposed_is_read_by_the_next() {
    let root = prepared("relay-proposes");
    let replies = vec![PLAN, FIX, RUN, DONE, LOOK, GOOD];
    let seen = team(&root, Autonomy::Propose, replies);
    assert_eq!(turns(&seen), TEAM);
    assert!(seen.model[5].contains("+    a + b"), "{}", seen.model[5]);
    assert_eq!(paths(&seen.changes), ["src/lib.rs"]);
    assert!(seen.changes[0].proposed.is_some());
    let asked = |u: &Update| matches!(u, Update::Approve { .. });
    assert!(!seen.told.iter().any(asked), "nothing runs");
    let _ = std::fs::remove_dir_all(root);
}

/// Stopped on the way, by a limit: what was done is shown, and nobody works
/// after.
#[test]
fn a_limit_ends_the_whole_mission() {
    let root = prepared("relay-limit");
    let before = files(&root);
    let seen = done(&root, &before, vec![PLAN, FIX], Approval::Refused, |task| {
        task.reach = Reach {
            level: Autonomy::Act,
            ..Reach::of(TEAM[0])
        };
        task.then = TEAM[1..].to_vec();
        task.budget = Budget::steps(2);
    });
    assert_eq!(turns(&seen).len(), 2);
    assert_eq!(seen.outcome, Outcome::Reached(Limit::Steps));
    assert_eq!(paths(&seen.changes), ["src/lib.rs"]);
    let _ = std::fs::remove_dir_all(root);
}
