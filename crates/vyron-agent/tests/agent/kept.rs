//! What the agent changes or deletes is copied first; the person is asked
//! when it cannot be, and nothing is touched before the answer.

use super::*;
use std::sync::atomic::Ordering;
use vyron_agent::{Why, Workspace};
use vyron_filesystem::copies::{Copies, FileKept, LARGEST, NotKept};
use vyron_filesystem::history::{self, Origin};
use vyron_filesystem::{Changes, What};

const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";
const DELETE_NOTES: &str = "```json\n{\"tool\":\"delete_file\",\"path\":\"notes.txt\"}\n```";
const DELETE_ENV: &str = "```json\n{\"tool\":\"delete_file\",\"path\":\".env\"}\n```";

/// What came of a task.
struct Seen {
    updates: Vec<Update>,
    /// What the model was sent, at each step.
    sent: Vec<String>,
}

impl Seen {
    fn asked(&self) -> Vec<(&str, bool, &Why)> {
        let touch = |u| match u {
            &Update::ApproveTouch {
                ref path,
                delete,
                ref why,
            } => Some((path.as_str(), delete, why)),
            _ => None,
        };
        self.updates.iter().filter_map(touch).collect()
    }

    fn changes(&self) -> &[Change] {
        match self.updates.last() {
            Some(Update::End(_, changes)) => changes,
            other => panic!("no end: {other:?}"),
        }
    }
}

/// Runs a task, `answer` being what is said to each question about a file.
fn work(task: Task, replies: Vec<&'static str>, answer: impl Fn(&About) -> Approval) -> Seen {
    let mut task = task;
    let (endpoint, server) = model(replies);
    task.provider.endpoint = endpoint;
    let (yes, answers) = mpsc::channel();
    let about = About {
        root: task.root.clone(),
        stop: std::sync::Arc::new(AtomicBool::new(false)),
    };
    let mut updates = Vec::new();
    run(task, &about.stop.clone(), &answers, |u| {
        if matches!(u, Update::ApproveTouch { .. }) {
            yes.send(answer(&about)).unwrap();
        }
        if matches!(u, Update::Approve { .. }) {
            yes.send(Approval::Once).unwrap();
        }
        updates.push(u);
    });
    let sent = server.join().unwrap();
    Seen { updates, sent }
}

/// What an answer may touch.
struct About {
    root: PathBuf,
    stop: std::sync::Arc<AtomicBool>,
}

fn at(root: &Path) -> Task {
    task("", root, "Tidy up")
}

/// A task whose copies cannot be written: a file is where they should go.
fn without_store(root: &Path) -> Task {
    let mut task = at(root);
    let blocked = root.with_extension("blocked");
    std::fs::write(&blocked, "").unwrap();
    task.copies = Keeper::new(blocked.join(copies::FOLDER), root, "");
    task
}

/// The files copied for this project, the last one first or not: one task.
pub(super) fn kept(root: &Path) -> Vec<FileKept> {
    let tasks = Copies::new(store(root)).tasks();
    tasks.into_iter().flat_map(|t| t.files).collect()
}

pub(super) fn names(root: &Path) -> Vec<String> {
    kept(root).into_iter().map(|f| f.path).collect()
}

/// Every file under a folder.
fn files_under(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files
}

/// Whether the store holds these bytes, listed or not.
fn holds(root: &Path, bytes: &str) -> bool {
    let has = |p: &PathBuf| std::fs::read(p).is_ok_and(|b| b == bytes.as_bytes());
    files_under(&store(root)).iter().any(has)
}

pub(super) fn read(root: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(root.join(name)).ok()
}

pub(super) fn clean(root: &Path) {
    for path in [root.to_path_buf(), root.with_extension("data")] {
        let _ = std::fs::remove_dir_all(path);
    }
    let _ = std::fs::remove_file(root.with_extension("blocked"));
}

#[test]
fn what_is_changed_or_deleted_is_copied_without_a_question() {
    let root = project("kept");
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    let replies = vec![
        "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```",
        DELETE_NOTES,
        END,
    ];
    let seen = work(at(&root), replies, |_| panic!("asked"));
    assert_eq!(read(&root, "notes.txt"), None);
    let mut list = kept(&root);
    list.sort_by(|a, b| a.path.cmp(&b.path));
    let copy = |i: usize| {
        let content = Copies::new(store(&root)).content(&list[i].id);
        String::from_utf8(content.unwrap()).unwrap()
    };
    assert_eq!(names(&root).len(), 2);
    assert_eq!(
        (list[0].path.as_str(), copy(0).as_str()),
        ("notes.txt", "mine\n")
    );
    assert!(copy(1).contains("a - b"));
    // The model knows that a copy is kept, and is not told more.
    assert!(seen.sent[0].contains("VYRON keeps a copy first."));
    assert_eq!(seen.changes().len(), 2);
    clean(&root);
}

#[test]
fn what_was_not_done_is_not_shown_nor_kept() {
    let root = project("not-done");
    std::fs::write(root.join("twice.txt"), "x\nx\n").unwrap();
    std::fs::write(root.join(".env"), "CITY=Lyon\n").unwrap();
    let token = format!("ghp_{}", "Q7w8E9r0T1".repeat(4));
    let code = format!("pub const TOKEN: &str = \"{token}\";\n");
    std::fs::write(root.join("src/config.rs"), &code).unwrap();
    let replies = vec![
        "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"nowhere\",\"new\":\"x\"}\n```",
        "```json\n{\"tool\":\"edit_file\",\"path\":\"twice.txt\",\"old\":\"x\",\"new\":\"y\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"src/config.rs\",\"content\":\"pub const TOKEN: &str = \\\"••••\\\";\\n\"}\n```",
        DELETE_ENV,
        END,
    ];
    let seen = work(at(&root), replies, |_| Approval::Refused);
    assert_eq!(seen.changes(), []);
    assert_eq!(names(&root), [""; 0]);
    assert!(!holds(&root, "CITY=Lyon\n"), "a copy was left");
    assert_eq!(read(&root, ".env").as_deref(), Some("CITY=Lyon\n"));
    assert_eq!(read(&root, "src/config.rs"), Some(code));
    assert_eq!(seen.asked(), [(".env", true, &Why::Private)]);
    let told = ".env was not deleted: the person refused, or no copy of it could be kept.";
    assert!(seen.sent[4].contains(told), "{}", seen.sent[4]);
    // A refusal is the result of its own action, not of the one before.
    let act = |u: &Update| *u == Update::Act(Act::Delete(".env".into()));
    let from = seen.updates.iter().position(act).unwrap();
    let after = &seen.updates[from..];
    let results = after.iter().filter(|u| matches!(u, Update::Result(..)));
    assert_eq!(results.count(), 1);
    clean(&root);
}

#[test]
fn a_file_with_no_copy_waits_for_the_person() {
    let root = project("no-copy");
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    let seen = work(without_store(&root), vec![DELETE_NOTES, END], |_| {
        Approval::Refused
    });
    assert_eq!(read(&root, "notes.txt").as_deref(), Some("mine\n"));
    assert!(matches!(
        seen.asked()[..],
        [("notes.txt", true, Why::NotKept(NotKept::Disk(_)))]
    ));
    assert!(seen.sent[1].contains("notes.txt was not deleted"));
    assert_eq!(seen.changes(), []);

    // Accepted: it goes, and is undone from memory while VYRON is open.
    // « Always » is only once.
    std::fs::write(root.join("more.txt"), "too\n").unwrap();
    let task = without_store(&root);
    let copies = task.copies.clone();
    let replies = vec![
        DELETE_NOTES,
        "```json\n{\"tool\":\"write_file\",\"path\":\"more.txt\",\"content\":\"new\\n\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"made.txt\",\"content\":\"new\\n\"}\n```",
        END,
    ];
    let seen = work(task, replies, |_| Approval::Always);
    assert_eq!(read(&root, "notes.txt"), None);
    assert_eq!(read(&root, "more.txt").as_deref(), Some("new\n"));
    let asked: Vec<_> = seen.asked().iter().map(|a| (a.0, a.1)).collect();
    // Nothing is lost by making a file: it is not asked.
    assert_eq!(asked, [("notes.txt", true), ("more.txt", false)]);
    for c in seen.changes() {
        revert(&root, c, &copies, false).unwrap();
    }
    assert_eq!(read(&root, "notes.txt").as_deref(), Some("mine\n"));
    assert_eq!(read(&root, "more.txt").as_deref(), Some("too\n"));
    assert_eq!(read(&root, "made.txt"), None);
    clean(&root);
}

#[test]
fn with_nowhere_to_copy_to_a_new_file_asks_nothing() {
    let root = project("nowhere");
    let mut task = at(&root);
    task.copies = Keeper::nowhere();
    let write =
        "```json\n{\"tool\":\"write_file\",\"path\":\"new/a.txt\",\"content\":\"a\\n\"}\n```";
    work(task, vec![write, write, END], |_| panic!("asked"));
    assert_eq!(read(&root, "new/a.txt").as_deref(), Some("a\n"));
    clean(&root);
}

#[test]
fn a_file_too_large_is_lost_once_accepted_and_undo_leaves_all() {
    let root = project("too-large");
    let big = root.join("notes.txt");
    let file = std::fs::File::create(&big).unwrap();
    file.set_len(LARGEST + 1).unwrap();
    drop(file);
    let seen = work(at(&root), vec![DELETE_NOTES, END], |_| Approval::Refused);
    assert_eq!(
        seen.asked(),
        [("notes.txt", true, &Why::NotKept(NotKept::TooLarge))]
    );
    assert!(big.exists());

    let replies = vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"notes.txt\",\"content\":\"small\\n\"}\n```",
        END,
    ];
    let task = at(&root);
    let copies = task.copies.clone();
    let seen = work(task, replies, |_| Approval::Once);
    let [change] = seen.changes() else {
        panic!("{:?}", seen.changes());
    };
    assert!(change.lost && !change.made());
    let undone = revert(&root, change, &copies, true);
    assert_eq!(undone, Err(NotReverted::Lost));
    assert_eq!(read(&root, "notes.txt").as_deref(), Some("small\n"));
    clean(&root);
}

#[test]
fn stopped_during_the_question_nothing_is_touched() {
    let root = project("stopped");
    std::fs::write(root.join(".env"), "CITY=Lyon\n").unwrap();
    // The stop comes first: the answer is not looked at.
    let (endpoint, server) = model(vec![DELETE_ENV]);
    let mut task = at(&root);
    task.provider.endpoint = endpoint;
    let (_yes, answers) = mpsc::channel();
    let stop = AtomicBool::new(false);
    let mut updates = Vec::new();
    run(task, &stop, &answers, |u| {
        if matches!(u, Update::ApproveTouch { .. }) {
            stop.store(true, Ordering::Relaxed);
        }
        updates.push(u);
    });
    server.join().unwrap();
    assert_eq!(updates.last(), Some(&Update::End(Outcome::Stopped, vec![])));
    assert!(root.join(".env").exists());
    assert!(!holds(&root, "CITY=Lyon\n"), "a copy was left");
    clean(&root);
}

#[test]
fn a_file_changed_during_the_question_is_left_alone() {
    let root = project("meanwhile");
    std::fs::write(root.join(".env"), "CITY=Lyon\n").unwrap();
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    let seen = work(at(&root), vec![DELETE_ENV, END], |about| {
        std::fs::write(about.root.join(".env"), "CITY=Paris\n").unwrap();
        Approval::Once
    });
    assert_eq!(read(&root, ".env").as_deref(), Some("CITY=Paris\n"));
    let told = ".env changed on the disk meanwhile: read it again before you change it.";
    assert!(seen.sent[1].contains(told), "{}", seen.sent[1]);
    assert_eq!(seen.changes(), []);
    assert_eq!(names(&root), [""; 0]);

    // The same when there is no copy to compare with.
    let task = without_store(&root);
    let seen = work(task, vec![DELETE_NOTES, END], |about| {
        std::fs::write(about.root.join("notes.txt"), "mine, longer\n").unwrap();
        Approval::Once
    });
    assert_eq!(read(&root, "notes.txt").as_deref(), Some("mine, longer\n"));
    assert_eq!(seen.changes(), []);
    clean(&root);
}

#[test]
fn a_private_file_is_deleted_only_with_a_yes_each_time() {
    let root = project("private");
    std::fs::write(root.join(".env"), "CITY=Lyon\n").unwrap();
    std::fs::write(root.join(".env.local"), "CITY=Lyon\n").unwrap();
    let replies = vec![
        DELETE_ENV,
        "```json\n{\"tool\":\"delete_file\",\"path\":\".env.local\"}\n```",
        END,
    ];
    let seen = work(at(&root), replies, |_| Approval::Always);
    let asked = [
        (".env", true, &Why::Private),
        (".env.local", true, &Why::Private),
    ];
    assert_eq!(seen.asked(), asked);
    assert!(!root.join(".env").exists());
    let list = kept(&root);
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|f| f.private));
    clean(&root);
}

#[cfg(unix)]
#[test]
fn a_link_is_deleted_alone_and_asks_for_the_private_file_it_leads_to() {
    use std::os::unix::fs::symlink;
    let root = project("links");
    std::fs::write(root.join(".env"), "CITY=Lyon\n").unwrap();
    symlink(".env", root.join("notes.txt")).unwrap();
    symlink("src", root.join("code")).unwrap();
    let task = at(&root);
    let copies = task.copies.clone();
    let replies = vec![
        DELETE_NOTES,
        "```json\n{\"tool\":\"delete_file\",\"path\":\"code\"}\n```",
        END,
    ];
    let seen = work(task, replies, |_| Approval::Once);
    assert_eq!(seen.asked(), [("notes.txt → .env", true, &Why::Private)]);
    assert_eq!(read(&root, ".env").as_deref(), Some("CITY=Lyon\n"));
    assert!(root.join("src/lib.rs").exists());
    for name in ["notes.txt", "code"] {
        assert!(std::fs::symlink_metadata(root.join(name)).is_err());
    }
    for c in seen.changes() {
        revert(&root, c, &copies, false).unwrap();
    }
    let to = |name: &str| std::fs::read_link(root.join(name)).unwrap();
    assert_eq!(to("notes.txt"), Path::new(".env"));
    assert_eq!(to("code"), Path::new("src"));
    clean(&root);
}

/// Deleted, then a file made in its place: what the link leads to is not
/// written, now or once accepted.
#[cfg(unix)]
#[test]
fn a_file_made_in_the_place_of_a_link_leaves_what_it_leads_to() {
    for review in [false, true] {
        let root = project("instead-of-link");
        std::fs::write(root.join("target.txt"), "mine\n").unwrap();
        std::os::unix::fs::symlink("target.txt", root.join("notes.txt")).unwrap();
        let mut task = at(&root);
        if review {
            task.reach = Reach::at(Autonomy::Propose);
        }
        let copies = task.copies.clone();
        let write =
            "```json\n{\"tool\":\"write_file\",\"path\":\"notes.txt\",\"content\":\"new\\n\"}\n```";
        let seen = work(task, vec![DELETE_NOTES, write, END], |_| panic!("asked"));
        let mut change = seen.changes()[0].clone();
        if review {
            let done = write_proposal(&root, &change, &[true], &copies, false);
            let Ok(vyron_agent::review::Written::Done(written)) = done else {
                panic!("{done:?}");
            };
            change = written;
        }
        assert_eq!(read(&root, "notes.txt").as_deref(), Some("new\n"));
        assert_eq!(read(&root, "target.txt").as_deref(), Some("mine\n"));
        revert(&root, &change, &copies, false).unwrap();
        let to = std::fs::read_link(root.join("notes.txt")).unwrap();
        assert_eq!(to, Path::new("target.txt"));
        assert_eq!(read(&root, "target.txt").as_deref(), Some("mine\n"));
        clean(&root);
    }
}

/// The file cannot be written: the link is still there, and accepting again
/// gives the same answer.
#[cfg(unix)]
#[test]
fn a_link_whose_file_cannot_be_written_stays() {
    let root = project("link-stays");
    // The name fits, not that of the file written beside it.
    let name = "n".repeat(240);
    std::fs::write(root.join("target.txt"), "mine\n").unwrap();
    std::os::unix::fs::symlink("target.txt", root.join(&name)).unwrap();
    let change = Change {
        path: name.clone(),
        link: Some("target.txt".into()),
        proposed: Some(vyron_agent::Proposed::Bytes(b"new\n".to_vec())),
        ..Change::default()
    };
    let copies = at(&root).copies;
    let mut said = Vec::new();
    for _ in 0..2 {
        let done = write_proposal(&root, &change, &[true], &copies, false);
        said.push(done.unwrap_err());
        let to = std::fs::read_link(root.join(&name)).unwrap();
        assert_eq!(to, Path::new("target.txt"));
        assert_eq!(read(&root, "target.txt").as_deref(), Some("mine\n"));
        assert!(kept(&root).is_empty(), "nothing was lost");
    }
    assert_eq!(said[0], said[1]);
    clean(&root);
}

/// It was taken for a file the agent made, and undoing deleted it.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_deleted_by_an_undo() {
    use std::os::unix::fs::PermissionsExt;
    let root = project("unreadable");
    let path = root.join("notes.txt");
    std::fs::write(&path, "mine\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o200)).unwrap();
    if std::fs::read(&path).is_ok() {
        // The administrator reads everything.
        return clean(&root);
    }
    let replies = vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"notes.txt\",\"content\":\"new\\n\"}\n```",
        END,
    ];
    let task = at(&root);
    let copies = task.copies.clone();
    let seen = work(task, replies, |_| Approval::Once);
    assert!(matches!(
        seen.asked()[..],
        [("notes.txt", false, Why::NotKept(NotKept::Unreadable(_)))]
    ));
    let undone = revert(&root, &seen.changes()[0], &copies, true);
    assert_eq!(undone, Err(NotReverted::Lost));
    assert!(path.exists());
    clean(&root);
}

#[test]
fn undoing_keeps_what_the_person_wrote_since() {
    let root = project("undo-over");
    let edit = "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```";
    let before = read(&root, "src/lib.rs");
    let task = at(&root);
    let copies = task.copies.clone();
    let seen = work(task, vec![edit, END], |_| panic!("asked"));
    std::fs::write(root.join("src/lib.rs"), "of the person\n").unwrap();
    revert(&root, &seen.changes()[0], &copies, false).unwrap();
    assert_eq!(read(&root, "src/lib.rs"), before);
    let there = Copies::new(store(&root));
    let texts: Vec<Vec<u8>> = (kept(&root).iter())
        .filter_map(|f| there.content(&f.id).ok())
        .collect();
    assert!(texts.contains(&b"of the person\n".to_vec()));

    // No copy possible: nothing is touched, unless the person is sure.
    let task = without_store(&root);
    let copies = task.copies.clone();
    let seen = work(task, vec![edit, END], |_| Approval::Once);
    let change = &seen.changes()[0];
    std::fs::write(root.join("src/lib.rs"), "of the person\n").unwrap();
    let undone = revert(&root, change, &copies, false);
    assert!(matches!(undone, Err(NotReverted::NotKept(_))), "{undone:?}");
    assert_eq!(
        read(&root, "src/lib.rs").as_deref(),
        Some("of the person\n")
    );
    revert(&root, change, &copies, true).unwrap();
    assert_eq!(read(&root, "src/lib.rs"), before);
    clean(&root);
}

#[test]
fn in_review_nothing_is_kept_before_the_person_accepts() {
    let root = project("review-kept");
    std::fs::write(root.join(".env"), "CITY=Lyon\n").unwrap();
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    let mut task = at(&root);
    task.reach = Reach::at(Autonomy::Propose);
    let copies = task.copies.clone();
    let seen = work(task, vec![DELETE_NOTES, DELETE_ENV, END], |_| {
        panic!("asked")
    });
    assert_eq!(names(&root), [""; 0]);
    assert!(!holds(&root, "CITY=Lyon\n") && !holds(&root, "mine\n"));
    assert!(root.join("notes.txt").exists());
    for c in seen.changes() {
        write_proposal(&root, c, &[true], &copies, false).unwrap();
    }
    let mut names = names(&root);
    names.sort();
    assert_eq!(names, [".env", "notes.txt"]);
    assert!(!root.join("notes.txt").exists());
    clean(&root);
}

/// The person opens the folder of the data of VYRON as a project: what is
/// kept there, private files too, is not for the model.
#[test]
fn the_copies_are_not_for_the_model() {
    let root = project("store-inside");
    let place = root.join("data").join(copies::FOLDER);
    let secret = "plain words of nobody";
    let env = format!("PASSWORD={secret}\nfn hidden_name() {{}}\n");
    std::fs::write(root.join(".env"), &env).unwrap();
    let mut ws = Workspace::new(&root, &[]);
    ws.set_copies(Keeper::new(place.clone(), &root, ""));
    ws.delete(".env").unwrap();
    let files = files_under(&place);
    let copied = |p: &&PathBuf| std::fs::read_to_string(p).is_ok_and(|t| t == env);
    let copy = files.iter().find(copied).expect("no copy");

    let relative = copy.strip_prefix(&root).unwrap();
    for path in [relative, copy] {
        let path = path.to_string_lossy();
        let refused = ws.read(&path, None, None).unwrap_err();
        assert_eq!(refused, "the copies of VYRON are not for the agent");
        assert!(ws.write(&path, "x").is_err());
        assert!(ws.delete(&path).is_err());
    }
    let stop = AtomicBool::new(false);
    let mut shown = String::new();
    shown.push_str(&ws.list(".", 6).unwrap_or_else(|e| e));
    shown.push_str(&ws.list("data", 6).unwrap_or_else(|e| e));
    shown.push_str(
        &ws.search("words of nobody", ".", false, &stop)
            .unwrap_or_else(|e| e),
    );
    shown.push_str(&ws.symbols("hidden_name", ".", &stop).unwrap_or_else(|e| e));
    for word in [copies::FOLDER, secret, "fn hidden_name"] {
        assert!(!shown.contains(word), "{word}: {shown}");
    }
    let listed = vyron_agent::semantic::gather(
        &root,
        &vyron_filesystem::Exclude::new::<&str>(&[]),
        "",
        &Default::default(),
        &Default::default(),
        &stop,
    );
    let texts = format!(
        "{:?}",
        listed.pieces.iter().map(|p| &p.path).collect::<Vec<_>>()
    );
    assert!(!texts.contains(copies::FOLDER), "{texts}");
    clean(&root);
}

/// The project was opened through a link: a path written so is one of it, and
/// what is closed to the model stays closed.
#[cfg(unix)]
#[test]
fn a_path_is_read_as_the_project_was_opened() {
    let root = project("opened");
    let link = root.with_extension("link");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&root, &link).unwrap();
    let ws = Workspace::new(&link, &[]);
    let read = |path: PathBuf| ws.read(&path.to_string_lossy(), None, None);
    assert!(read(link.join("src/lib.rs")).unwrap().0.contains("a - b"));
    let real = root.canonicalize().unwrap();
    assert!(read(real.join("src/lib.rs")).unwrap().0.contains("a - b"));
    let beside = root.with_extension("beside.txt");
    std::fs::write(&beside, "mine\n").unwrap();
    for path in [
        beside.clone(),
        link.join("../").join(beside.file_name().unwrap()),
        link.join(".git/config"),
    ] {
        assert!(read(path.clone()).is_err(), "{path:?}");
    }
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&beside);
    clean(&root);
}

/// Its versions are kept as those of the agent, with what was there before;
/// and the window knows of each file, whatever the command it ran gave.
#[test]
fn what_is_written_is_told_and_kept_as_the_agents() {
    let root = project("told");
    let versions = root.with_extension("data").join("history");
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    let mut task = at(&root);
    task.history = Some(versions.clone());
    let replies = vec![
        "```json\n{\"tool\":\"edit_file\",\"path\":\"notes.txt\",\"old\":\"mine\",\"new\":\"ours\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"docs/new.txt\",\"content\":\"new\\n\"}\n```",
        DELETE_NOTES,
        "```json\n{\"tool\":\"run\",\"command\":\"exit 3\"}\n```",
        END,
    ];
    let seen = work(task, replies, |_| Approval::Once);
    let told = |u: &Update| match u {
        Update::Changed(changes) => Some(changes.clone()),
        _ => None,
    };
    let told: Vec<Changes> = seen.updates.iter().filter_map(told).collect();
    let place = root.canonicalize().unwrap();
    let one = |name: &str, what| Changes::one(By::Agent, place.join(name), what);
    let expected = [
        one("notes.txt", What::Written),
        one("docs/new.txt", What::Created),
        one("notes.txt", What::Deleted),
        Changes::anything_in(By::Agent, &place),
    ];
    assert_eq!(told, expected);
    let kept = |name: &str| -> Vec<(Origin, String)> {
        let versions = history::versions(&versions, &place.join(name));
        let held = |v: &history::Version| (v.origin, v.text().unwrap());
        versions.iter().map(held).collect()
    };
    let version = |origin, text: &str| (origin, text.to_owned());
    assert_eq!(
        kept("notes.txt"),
        [
            version(Origin::Before, "mine\n"),
            version(Origin::Agent, "ours\n")
        ]
    );
    assert_eq!(kept("docs/new.txt"), [version(Origin::Agent, "new\n")]);
    clean(&root);
}

/// The history keeps no byte of a private file, whatever its name, nor by the
/// way of a link.
#[test]
fn what_is_private_is_not_kept_for_the_agent() {
    let root = project("private-history");
    let versions = root.with_extension("data").join("history");
    let secret = "CITY=Lyon\n";
    for name in ["old.env", "id_rsa"] {
        std::fs::write(root.join(name), secret).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink("old.env", root.join("list.txt")).unwrap();
    let keeper = Keeper::new(store(&root), &root, "");
    let mut files = vec!["old.env", "id_rsa", ".env", ".envrc", "prod.env"];
    if cfg!(unix) {
        files.push("list.txt");
    }
    for name in &files {
        let path = root.join(name);
        let text = format!("CITY=Paris\nFROM={name}\n");
        let change = Change {
            path: (*name).into(),
            before: std::fs::read(&path).ok(),
            proposed: Some(vyron_agent::Proposed::Bytes(text.clone().into())),
            ..Change::default()
        };
        let mut door = Door::of_project(&root, By::Agent, Some(versions.clone()));
        let all = vec![true; vyron_agent::review::pieces(&change).len()];
        vyron_agent::review::write(&mut door, &root, &change, &all, &keeper, true).unwrap();
        assert_eq!(door.close().files.len(), 1, "{name}");
        assert_eq!(read(&root, name).as_deref(), Some(&*text));
    }
    // Then by its tools.
    let mut task = at(&root);
    task.history = Some(versions.clone());
    let replies = vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"new/.env\",\"content\":\"CITY=Nice\\n\"}\n```",
        DELETE_ENV,
        END,
    ];
    let seen = work(task, replies, |_| Approval::Once);
    assert!(read(&root, ".env").is_none(), "{:?}", seen.updates);
    assert_eq!(read(&root, "new/.env").as_deref(), Some("CITY=Nice\n"));
    let bytes = files_under(&versions);
    assert_eq!(bytes, Vec::<PathBuf>::new());
    clean(&root);
}
