//! The table of the one rule, played by an external agent: what it asks for,
//! and what is written of what it proposes.

use super::*;
use vyron_filesystem::PathFilter;
use vyron_platform_core::permission::{
    Actor, Answer as Said, Backup, Lock, Place, Target, Why as Reason, Wish,
};

#[path = "../../../vyron-platform-core/tests/cases/mod.rs"]
mod cases;

/// The file of a case, by what is said of it.
fn file_of(target: &Target) -> String {
    let copies = Path::new(copies::FOLDER).join("1/2/1");
    match (target.place, target.private, target.runs_code) {
        (Place::Git, ..) => ".git/config".into(),
        (Place::Copies, ..) => copies.to_str().unwrap().into(),
        (_, true, _) => ".env".into(),
        (_, _, true) => "build.rs".into(),
        _ => "old.txt".into(),
    }
}

/// What came of a wish.
#[derive(Debug, PartialEq)]
enum Came {
    Done,
    Asked,
    Refused,
}

/// What it asks before it does it itself, with the rights of the person, who
/// says no, then yes.
fn asked_for(kind: &str, path: Option<&str>) -> Came {
    let mut tool = json!({ "toolCallId": "t", "title": "Do it", "kind": kind });
    match path {
        Some(path) => tool["locations"] = json!([{ "path": path }]),
        None => tool["rawInput"] = json!({ "command": "cargo test" }),
    }
    let answers = [Approval::Refused, Approval::Once].map(|approval| {
        let bench = Bench::new();
        let seen = turn(
            &bench,
            json!([{ "ask": [permission(tool.clone())] }]),
            approval,
        );
        (seen.requests().len(), bench.permissions())
    });
    assert_eq!(answers[0], (1, vec!["no".into()]), "{kind} {path:?}");
    assert_eq!(answers[1], (1, vec!["once".into()]), "{kind} {path:?}");
    Came::Asked
}

/// What is written, once accepted, of a change made in the copy.
fn proposed(target: &Target, copy: Backup, deletes: bool) -> Came {
    let bench = Bench::new();
    let path = file_of(target);
    bench.put(&path, "one");
    let step = match deletes {
        true => json!({ "delete": path }),
        false => json!({ "write": path, "text": "two" }),
    };
    let task = bench.task(&json!({ "turn": [step] }));
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert_eq!(seen.requests().len(), 0);
    let file = bench.project.join(&path);
    let there = || std::fs::read_to_string(&file).ok();
    assert_eq!(there().as_deref(), Some("one"), "nothing before the review");
    let Some(change) = seen.ended.changes.iter().find(|c| c.path == path) else {
        return Came::Refused;
    };
    if copy == Backup::Reviewed {
        return Came::Done;
    }
    let protect = |yes: bool| {
        let mut allowed = std::fs::metadata(&file).unwrap().permissions();
        allowed.set_readonly(yes);
        std::fs::set_permissions(&file, allowed).unwrap();
    };
    if target.lock == Lock::Disk {
        protect(true);
    }
    let keeper = match copy {
        Backup::None => {
            // A file is where the copies should go.
            let blocked = bench.dir.join("blocked");
            std::fs::write(&blocked, "").unwrap();
            Keeper::new(blocked.join(copies::FOLDER), &bench.project, "")
        }
        _ => bench.keeper(),
    };
    let kept = (target.lock == Lock::Pattern).then(|| PathFilter::new("old.*", ""));
    let write = |sure| {
        let door = Door::of_project(&bench.project, By::Agent, None).with_read_only(kept.clone());
        write_by(door, &bench.project, change, &[true], &keeper, sure)
    };
    let came = match write(false) {
        Ok(_) => Came::Done,
        Err(Unwritten::NotKept(_)) => {
            assert_eq!(there().as_deref(), Some("one"));
            write(true).unwrap();
            Came::Asked
        }
        Err(_) => {
            // Sure or not.
            write(true).unwrap_err();
            Came::Refused
        }
    };
    if target.lock == Lock::Disk {
        protect(false);
    }
    let after = if deletes { None } else { Some("two") };
    let after = if came == Came::Refused {
        Some("one")
    } else {
        after
    };
    assert_eq!(there().as_deref(), after, "{path}");
    came
}

/// The cases it does not play, and why.
fn is_left_out(wish: &Wish) -> bool {
    match wish {
        // In its copy it reads without asking, and private files are not in
        // it: asked for by their real path, they are out of it.
        Wish::Read { place, .. } => *place != Place::Outside,
        // A project online has its own tests.
        Wish::Write(t, _) | Wish::Delete(t, _) => t.place == Place::Online || t.private,
        // Without trust it does not start, and it has no changes that wait.
        Wish::Run { trusted, late, .. } => !trusted || *late,
        // The window chooses what it is told of the files.
        Wish::Send { .. } => true,
        Wish::Network { .. } => false,
    }
}

pub fn an_external_agent_answers_as_the_table_of_the_rule() {
    assert_eq!(cases::ACTORS[1], Actor::External);
    let theirs = std::env::temp_dir().join("theirs.txt");
    let theirs = theirs.to_str().unwrap();
    let mut wrong = Vec::new();
    for case in cases::CASES.iter().filter(|c| !is_left_out(&c.wish)) {
        let came = match &case.wish {
            Wish::Read { .. } => asked_for("read", Some(theirs)),
            Wish::Run { .. } => asked_for("execute", None),
            Wish::Send { .. } => continue,
            Wish::Network { .. } => asked_for("fetch", None),
            Wish::Write(t, _) if t.place == Place::Outside => asked_for("edit", Some(theirs)),
            Wish::Delete(t, _) if t.place == Place::Outside => asked_for("delete", Some(theirs)),
            Wish::Write(target, copy) => proposed(target, *copy, false),
            Wish::Delete(target, copy) => proposed(target, *copy, true),
        };
        let expected = match case.answers[1] {
            Said::Allowed => Came::Done,
            Said::Ask(Reason::NoCopy | Reason::Outside | Reason::Command | Reason::Network) => {
                Came::Asked
            }
            Said::Ask(why) => panic!("{}: nobody asks {why:?}", case.name),
            Said::Refused(_) => Came::Refused,
        };
        if came != expected {
            wrong.push((case.name, came));
        }
    }
    assert_eq!(wrong, []);
}
