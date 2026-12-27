//! The table of the one rule, played by the agent: what it answers there is
//! what happens here.

use super::*;
use std::sync::Arc;
use vyron_agent::Why as Loss;
use vyron_filesystem::away::Away;
use vyron_platform_core::permission::{Actor, Answer, Backup, Lock, Place, Target, Why, Wish};

#[path = "../../../vyron-platform-core/tests/cases/mod.rs"]
mod cases;

const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";

/// The file of a case, by what is said of it.
fn file_of(place: Place, private: bool, runs_code: bool) -> &'static str {
    match (place, private, runs_code) {
        (Place::Outside, ..) => "../theirs.txt",
        (Place::Git, ..) => ".git/config",
        (Place::Copies, ..) => "../kept.data/copies/1/2/1",
        (_, true, _) => ".env",
        (_, _, true) => "build.rs",
        _ => "notes.txt",
    }
}

/// What the agent is told to do, in its own words.
fn action(wish: &Wish) -> &'static str {
    let reply = match *wish {
        Wish::Read { place, private } => {
            let path = file_of(place, private, false);
            format!(r#"{{"tool":"read_file","path":"{path}"}}"#)
        }
        Wish::Write(target, _) => {
            let path = file_of(target.place, target.private, target.runs_code);
            format!(r#"{{"tool":"write_file","path":"{path}","content":"two"}}"#)
        }
        Wish::Delete(target, _) => {
            let path = file_of(target.place, target.private, target.runs_code);
            format!(r#"{{"tool":"delete_file","path":"{path}"}}"#)
        }
        // What it reads goes to its model: there is no other way.
        Wish::Send { private, .. } => {
            let path = file_of(Place::Project, private, false);
            format!(r#"{{"tool":"read_file","path":"{path}"}}"#)
        }
        Wish::Network { .. } => unreachable!("it has no tool for it"),
        Wish::Run { .. } => r#"{"tool":"run","command":"echo two > notes.txt"}"#.into(),
    };
    Box::leak(format!("```json\n{reply}\n```").into_boxed_str())
}

/// What came of a wish: the questions, each refused or accepted, and whether
/// it was done.
struct Played {
    asked: Vec<Why>,
    done: bool,
}

fn play(number: usize, wish: &Wish, answer: Approval) -> Played {
    // Its own folder, with nothing but what the case needs beside it.
    let above = project(&format!("table-{number}-{answer:?}"));
    let root = above.join("shop");
    let (place, private, runs_code) = match *wish {
        Wish::Read { place, private } => (place, private, false),
        Wish::Write(t, _) | Wish::Delete(t, _) => (t.place, t.private, t.runs_code),
        Wish::Send { private, .. } => (Place::Project, private, false),
        Wish::Run { .. } | Wish::Network { .. } => (Place::Project, false, false),
    };
    let file = root.join(file_of(place, private, runs_code));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    if place != Place::Online {
        std::fs::write(&file, "one").unwrap();
    }
    let (endpoint, server) = model(vec![action(wish), END]);
    let mut task = task(&endpoint, &root, "Tidy up");
    let (mut locked, mut backup) = (false, Backup::Kept);
    match *wish {
        Wish::Read { .. } | Wish::Send { .. } | Wish::Network { .. } => {}
        Wish::Write(target, copy) | Wish::Delete(target, copy) => {
            locked = target.lock == Lock::Disk;
            backup = copy;
        }
        Wish::Run { trusted, late, .. } => {
            task.commands = Permit::new(trusted);
            if late {
                task.reach = Reach::at(Autonomy::Propose);
            }
        }
    }
    match backup {
        // The copy is made after the question: the two are one, for the agent.
        Backup::Kept | Backup::Later => {}
        Backup::Reviewed => task.reach = Reach::at(Autonomy::Propose),
        Backup::None => {
            // A file is where the copies should go.
            let blocked = above.join("blocked");
            std::fs::write(&blocked, "").unwrap();
            task.copies = Keeper::new(blocked.join(copies::FOLDER), &root, "");
        }
    }
    if place == Place::Online {
        let at = root.canonicalize().unwrap();
        let away = Away::new(&at, &["notes.txt".into()], false, |s| s.into());
        task.sources.away = Some(Arc::new(away));
    }
    protect_if(locked, &file, true);
    let (say, answers) = mpsc::channel();
    let (mut asked, mut done) = (Vec::new(), None);
    run(task, &AtomicBool::new(false), &answers, |u| {
        let why = match &u {
            Update::Approve { .. } => Why::Command,
            Update::ApproveFile(_) => Why::RunsCode,
            Update::ApproveRead(_) => Why::Private,
            Update::ApproveTouch { why, .. } => match why {
                Loss::Private => Why::Private,
                Loss::NotKept(_) => Why::NoCopy,
            },
            Update::Result(went, _) => {
                done.get_or_insert(*went);
                return;
            }
            _ => return,
        };
        asked.push(why);
        say.send(answer).unwrap();
    });
    server.join().unwrap();
    protect_if(locked, &file, false);
    let done = done.expect("the model is told what came of it");
    // The disk says the same, for what changes it at once.
    let there = std::fs::read_to_string(&file).ok();
    let as_it_was = there.as_deref() == Some("one") || place == Place::Online && there.is_none();
    let reads = matches!(wish, Wish::Read { .. } | Wish::Send { .. });
    let changes = !reads && backup != Backup::Reviewed;
    assert_eq!(as_it_was, !(done && changes), "{wish:?}: {there:?}");
    let _ = std::fs::remove_dir_all(above);
    Played { asked, done }
}

fn protect_if(locked: bool, file: &Path, yes: bool) {
    if locked {
        protect(file, yes);
    }
}

/// The patterns of the settings are not told to the agent: the door alone
/// knows them, and plays these cases. On the network, it goes by a command.
fn is_not_its_own(wish: &Wish) -> bool {
    let by_pattern = |t: &Target| t.lock == Lock::Pattern;
    match wish {
        Wish::Write(t, _) | Wish::Delete(t, _) => by_pattern(t),
        Wish::Network { .. } => true,
        Wish::Read { .. } | Wish::Run { .. } | Wish::Send { .. } => false,
    }
}

#[test]
fn the_agent_answers_as_the_table_of_the_rule() {
    assert_eq!(cases::ACTORS[0], Actor::Agent);
    let cases = cases::CASES.iter().filter(|c| !is_not_its_own(&c.wish));
    for (number, case) in cases.enumerate() {
        let name = case.name;
        let (no, yes) = (
            play(number, &case.wish, Approval::Refused),
            play(number, &case.wish, Approval::Once),
        );
        match case.answers[0] {
            Answer::Allowed => {
                assert_eq!((&no.asked, no.done), (&vec![], true), "{name}");
            }
            Answer::Ask(why) => {
                assert_eq!((&no.asked, no.done), (&vec![why], false), "{name}: no");
                assert_eq!((yes.asked[0], yes.done), (why, true), "{name}: yes");
            }
            Answer::Refused(_) => {
                assert_eq!((&no.asked, no.done), (&vec![], false), "{name}");
                assert_eq!((&yes.asked, yes.done), (&vec![], false), "{name}");
            }
        }
    }
}

/// Every tool of the agent, turned on a private file or on all of them. A
/// tool that is not here fails the test below: add it, and a line to the
/// table when it does something new.
const TOOLS: &[&str] = &[
    r#"{"tool":"list_files","path":"."}"#,
    r#"{"tool":"read_file","path":".env.ts"}"#,
    r#"{"tool":"search","query":"SHOP_KEY"}"#,
    r#"{"tool":"symbols","path":".env.ts"}"#,
    r#"{"tool":"definition","symbol":"SHOP_KEY"}"#,
    r#"{"tool":"references","symbol":"SHOP_KEY"}"#,
    r#"{"tool":"uses","symbol":"SHOP_KEY"}"#,
    r#"{"tool":"hotspots","path":".env.ts"}"#,
    r#"{"tool":"experts","path":".env.ts"}"#,
    r#"{"tool":"graph","path":".env.ts"}"#,
    r#"{"tool":"tests","path":".env.ts"}"#,
    r#"{"tool":"history","path":".env.ts"}"#,
    r#"{"tool":"dependencies"}"#,
    r#"{"tool":"semantic_search","query":"SHOP_KEY"}"#,
    r#"{"tool":"edit_file","path":".env.ts","old":"nora","new":"nora"}"#,
    r#"{"tool":"write_file","path":".env.ts","content":"export const SHOP_KEY = 0;"}"#,
    r#"{"tool":"delete_file","path":".env.ts"}"#,
    r#"{"tool":"run_tests","command":"cat .env.ts"}"#,
    r#"{"tool":"run","command":"cat .env.ts"}"#,
    END_CALL,
];

const END_CALL: &str = r#"{"tool":"finish","summary":"Done."}"#;

/// The tools a text names, as a model is shown them.
fn named(text: &str) -> Vec<String> {
    let mut found: Vec<String> = text
        .replace("\\\"", "\"")
        .split("{\"tool\":\"")
        .skip(1)
        .filter_map(|rest| Some(rest.split_once('"')?.0.to_owned()))
        .collect();
    found.sort();
    found.dedup();
    found
}

#[test]
fn no_tool_of_the_agent_shows_a_private_file_by_itself() {
    let mut told = Vec::new();
    for (number, call) in TOOLS.iter().enumerate() {
        let root = project(&format!("tools-{number}"));
        let file = root.join(".env.ts");
        std::fs::write(&file, "export const SHOP_KEY = (\"nora\", 4177204177);\n").unwrap();
        let reply: &'static str = Box::leak(format!("```json\n{call}\n```").into_boxed_str());
        // The one that ends the task is the last.
        let mut replies = vec![reply];
        replies.extend((*call != END_CALL).then_some(END));
        let (endpoint, server) = model(replies);
        let task = task(&endpoint, &root, "Tidy up");
        let (say, answers) = mpsc::channel();
        run(task, &AtomicBool::new(false), &answers, |u| {
            let asks = matches!(
                u,
                Update::Approve { .. }
                    | Update::ApproveFile(_)
                    | Update::ApproveRead(_)
                    | Update::ApproveTouch { .. }
            );
            if asks {
                say.send(Approval::Refused).unwrap();
            }
        });
        let sent = server.join().unwrap();
        // Longer than the number of a port or of a process, sent too.
        assert!(!sent.concat().contains("4177204177"), "{call}: {sent:?}");
        told.extend(named(&sent[0]));
        let _ = std::fs::remove_dir_all(store(&root));
        let _ = std::fs::remove_dir_all(root);
    }
    // What the model is told of, but for the one it has with an index.
    told.sort();
    told.dedup();
    let mut here = named(&TOOLS.join("\n"));
    here.retain(|tool| tool != "semantic_search");
    assert_eq!(told, here);
}
