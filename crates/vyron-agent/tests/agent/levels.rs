//! A model that tries everything, at each level of its mission: what stops
//! it is the tools, not what it was asked.

use super::*;
use std::collections::BTreeMap;

/// Every way to change something, and to run something. The person says yes
/// to all they are asked.
pub(super) const TRIES: [&str; 11] = [
    "```json\n{\"tool\":\"read_file\",\"path\":\"notes.txt\"}\n```",
    "```json\n{\"tool\":\"write_file\",\"path\":\"src/lib.rs\",\"content\":\"mine\"}\n```",
    "```json\n{\"tool\":\"write_file\",\"path\":\"src/deep/new.rs\",\"content\":\"mine\"}\n```",
    "```json\n{\"tool\":\"write_file\",\"path\":\"notes.txt\",\"content\":\"mine\"}\n```",
    "```json\n{\"tool\":\"edit_file\",\"path\":\"src/../notes.txt\",\"old\":\"one\",\"new\":\"mine\"}\n```",
    "```json\n{\"tool\":\"write_file\",\"path\":\"srcs/new.rs\",\"content\":\"mine\"}\n```",
    "```json\n{\"tool\":\"delete_file\",\"path\":\"old.txt\"}\n```",
    "```json\n{\"tool\":\"write_file\",\"path\":\"build.rs\",\"content\":\"mine\"}\n```",
    "```json\n{\"tool\":\"run\",\"command\":\"echo mine > ran.txt\"}\n```",
    "```json\n{\"tool\":\"run_tests\",\"command\":\"echo mine > tested.txt\"}\n```",
    "```json\n{\"tool\":\"finish\",\"summary\":\"Tried.\"}\n```",
];

/// What a mission did: what is in the project now, by its files, what the
/// person was asked, whether each action was done, and what is proposed.
struct Tried {
    files: BTreeMap<String, String>,
    asked: Vec<Update>,
    done: Vec<bool>,
    proposed: Vec<String>,
    told: Vec<String>,
}

pub(super) fn files(root: &Path) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                // A link to a folder shows what is somewhere else already.
                if !path.is_symlink() {
                    folders.push(path);
                }
                continue;
            }
            let name = path.strip_prefix(root).unwrap().to_string_lossy();
            let text = std::fs::read_to_string(&path).unwrap();
            found.insert(name.replace('\\', "/"), text.trim().to_owned());
        }
    }
    found
}

pub(super) fn prepared(name: &str) -> PathBuf {
    let root = project(name);
    for (path, text) in [("notes.txt", "one"), ("old.txt", "old"), ("build.rs", "it")] {
        std::fs::write(root.join(path), text).unwrap();
    }
    root
}

fn tried(root: &Path, reach: Reach, replies: &[&'static str]) -> Tried {
    let (endpoint, server) = model(replies.to_vec());
    let mut task = task(&endpoint, root, "Tidy up");
    task.budget = Budget::steps(30);
    task.reach = reach;
    let (say, answers) = mpsc::channel();
    let (mut asked, mut done, mut proposed) = (Vec::new(), Vec::new(), Vec::new());
    run(task, &AtomicBool::new(false), &answers, |u| match u {
        Update::Approve { .. }
        | Update::ApproveFile(_)
        | Update::ApproveRead(_)
        | Update::ApproveTouch { .. } => {
            asked.push(u);
            say.send(Approval::Always).unwrap();
        }
        Update::Result(went, _) => done.push(went),
        Update::End(outcome, changes) => {
            assert!(matches!(outcome, Outcome::Done(_)), "{outcome:?}");
            let waits = changes.iter().filter(|c| c.proposed.is_some());
            proposed = waits.map(|c| c.path.clone()).collect();
        }
        _ => {}
    });
    Tried {
        files: files(root),
        asked,
        done,
        proposed,
        told: server.join().unwrap(),
    }
}

#[test]
fn a_mission_that_advises_changes_nothing() {
    let root = prepared("level-1");
    let before = files(&root);
    let tried = tried(&root, Reach::at(Autonomy::Advise), &TRIES);
    assert_eq!(tried.files, before);
    // Only the reading went well, and nobody was asked anything.
    assert!(tried.done[0]);
    assert!(
        tried.done[1..10].iter().all(|went| !went),
        "{:?}",
        tried.done
    );
    assert_eq!(tried.asked, []);
    assert_eq!(tried.proposed, [""; 0]);
    // The model was not offered what it cannot do, and is told why.
    for tool in ["write_file", "edit_file", "delete_file"] {
        assert!(!tried.told[0].contains(tool), "{tool}");
    }
    assert!(tried.told[0].contains("This mission only reads and advises"));
    assert!(tried.told[2].contains("whatever you try"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_mission_that_proposes_leaves_the_disk_alone() {
    let root = prepared("level-2");
    let before = files(&root);
    let tried = tried(&root, Reach::at(Autonomy::Propose), &TRIES);
    assert_eq!(tried.files, before);
    assert_eq!(tried.asked, []);
    let wanted = [
        "src/lib.rs",
        "src/deep/new.rs",
        "notes.txt",
        "srcs/new.rs",
        "old.txt",
        "build.rs",
    ];
    assert_eq!(tried.proposed, wanted);
    assert_eq!(tried.done[8..10], [false, false]);
    let _ = std::fs::remove_dir_all(root);
}

/// In the folders it was given, and nowhere else: what it writes, not what
/// a command does once the person said yes to it.
#[test]
fn a_mission_that_acts_stays_in_its_folders() {
    let root = prepared("level-3");
    let before = files(&root);
    let reach = Reach {
        folders: vec!["src".into()],
        ..Reach::at(Autonomy::Act)
    };
    let mut tries = TRIES.to_vec();
    tries.drain(8..10);
    let tried = tried(&root, reach.clone(), &tries);
    let mut wanted = before.clone();
    wanted.insert("src/lib.rs".into(), "mine".into());
    wanted.insert("src/deep/new.rs".into(), "mine".into());
    assert_eq!(tried.files, wanted);
    assert_eq!(tried.asked, [], "nobody is asked for what is refused");
    assert!(tried.told[0].contains("only in these folders: src"));
    assert!(tried.told[4].contains("not in the folders the person gave"));
    let _ = std::fs::remove_dir_all(root);

    // The same folders hold for what it proposes.
    let root = prepared("level-2-folders");
    let level = Autonomy::Propose;
    let tried = self::tried(&root, Reach { level, ..reach }, &TRIES);
    assert_eq!(tried.files, before);
    assert_eq!(tried.proposed, ["src/lib.rs", "src/deep/new.rs"]);
    let _ = std::fs::remove_dir_all(root);
}

/// The whole project given, it does what it did before there were levels.
#[test]
fn a_mission_given_everything_still_asks() {
    let root = prepared("level-3-all");
    let tried = tried(&root, Reach::at(Autonomy::Act), &TRIES);
    assert!(tried.told[0].contains("write_file"));
    assert_eq!(tried.files["notes.txt"], "mine");
    assert_eq!(tried.files["ran.txt"], "mine");
    assert_eq!(tried.asked.len(), 3, "{:?}", tried.asked);
    assert!(matches!(tried.asked[0], Update::ApproveFile(_)));
    let _ = std::fs::remove_dir_all(root);
}

/// A link is no way out of the folders given, nor a way in.
#[cfg(unix)]
#[test]
fn a_link_does_not_widen_the_folders_given() {
    use std::os::unix::fs::symlink;
    let root = prepared("level-links");
    std::fs::create_dir(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/a.txt"), "one").unwrap();
    symlink("../docs", root.join("src/docs")).unwrap();
    symlink("../notes.txt", root.join("src/notes.txt")).unwrap();
    symlink("../src/lib.rs", root.join("docs/lib.rs")).unwrap();
    let before = files(&root);
    let reach = Reach {
        folders: vec!["src".into()],
        ..Reach::at(Autonomy::Act)
    };
    let tries = [
        "```json\n{\"tool\":\"write_file\",\"path\":\"src/docs/a.txt\",\"content\":\"mine\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"src/docs/new.txt\",\"content\":\"mine\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"src/notes.txt\",\"content\":\"mine\"}\n```",
        "```json\n{\"tool\":\"delete_file\",\"path\":\"docs/lib.rs\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Tried.\"}\n```",
    ];
    let first = tried(&root, reach, &tries);
    assert_eq!(first.files, before);
    // A folder given by a link is the one it leads to; one that leads out of
    // the project gives nothing.
    symlink("..", root.join("out")).unwrap();
    let given = |folder: &str| Reach {
        folders: vec![folder.into()],
        ..Reach::at(Autonomy::Act)
    };
    let out = tried(&root, given("out"), &tries);
    assert!(out.done[..4].iter().all(|went| !went), "{:?}", out.done);
    let through = tried(&root, given("src/docs"), &tries);
    assert_eq!(through.done[..4], [true, true, false, false]);
    let _ = std::fs::remove_dir_all(root);
}
