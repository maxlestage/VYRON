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
        Wish::Run { .. } => (Place::Project, false, false),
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
        Wish::Read { .. } => {}
        Wish::Write(target, copy) | Wish::Delete(target, copy) => {
            locked = target.lock == Lock::Disk;
            backup = copy;
        }
        Wish::Run { trusted, late, .. } => {
            task.commands = Permit::new(trusted);
            task.review = late;
        }
    }
    match backup {
        // The copy is made after the question: the two are one, for the agent.
        Backup::Kept | Backup::Later => {}
        Backup::Reviewed => task.review = true,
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
    let changes = !matches!(wish, Wish::Read { .. }) && backup != Backup::Reviewed;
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
/// knows them, and plays these cases.
fn is_for_the_door(wish: &Wish) -> bool {
    let by_pattern = |t: &Target| t.lock == Lock::Pattern;
    matches!(wish, Wish::Write(t, _) | Wish::Delete(t, _) if by_pattern(t))
}

#[test]
fn the_agent_answers_as_the_table_of_the_rule() {
    assert_eq!(cases::ACTORS[0], Actor::Agent);
    let cases = cases::CASES.iter().filter(|c| !is_for_the_door(&c.wish));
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
