//! Several agents in one project: who has a file, who waits, what each one
//! reads once the other is over, and what happens when one fails.

use super::*;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;
use vyron_agent::aside::{Back, Store};
use vyron_agent::claims::{Claim, Claims, Queue};

/// The longest one of these tests waits.
const SOON: Duration = Duration::from_secs(60);

/// An agent at work on its thread, in its own copy.
struct At {
    said: Receiver<Update>,
    answers: Sender<Approval>,
    cancel: Arc<AtomicBool>,
    model: std::thread::JoinHandle<Vec<String>>,
    /// What the window keeps of it.
    claim: Claim,
    told: Vec<Update>,
}

impl At {
    fn new(root: &Path, claims: &Claims, name: &str, replies: Vec<&'static str>) -> At {
        At::with(root, claims, name, replies, |_| ())
    }

    fn with(
        root: &Path,
        claims: &Claims,
        name: &str,
        replies: Vec<&'static str>,
        set: impl FnOnce(&mut Task),
    ) -> At {
        let (endpoint, model) = model(replies);
        let mut task = task(&endpoint, root, name);
        let claim = claims.join(name);
        task.copy = Some(Store {
            folder: root.with_extension("asides"),
            away: None,
        });
        task.among = Some((claim.clone(), 3));
        set(&mut task);
        let (says, said) = mpsc::channel();
        let (answers, given) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            run(task, &stop, &given, |update| {
                let _ = says.send(update);
            });
        });
        At {
            said,
            answers,
            cancel,
            model,
            claim,
            told: Vec::new(),
        }
    }

    /// Waits for it to say this.
    fn until(&mut self, what: impl Fn(&Update) -> bool) {
        while !self.told.last().is_some_and(&what) {
            let update = self.said.recv_timeout(SOON);
            let update = update.unwrap_or_else(|e| panic!("{e}: {:#?}", self.told));
            self.told.push(update);
        }
    }

    /// Its end: what it proposes, what is told of its copy, and what the
    /// model was sent.
    fn end(mut self) -> (Outcome, Vec<Change>, Back, Verdict, Vec<String>, Claim) {
        self.until(|u| matches!(u, Update::End(..)));
        let Some(Update::End(outcome, changes)) = self.told.pop() else {
            unreachable!()
        };
        let mut told = (Back::default(), None);
        for update in self.told {
            match update {
                Update::Back(back) => told.0 = *back,
                Update::Verdict(verdict) => told.1 = Some(*verdict),
                _ => {}
            }
        }
        let model = self.model.join().unwrap();
        let verdict = told.1.expect("something is said of the work");
        (outcome, changes, told.0, verdict, model, self.claim)
    }
}

fn waits_for_a_file(update: &Update) -> bool {
    matches!(update, Update::Queued(Some(Queue::File { .. })))
}

const FIX: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```";
const NAME: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"fn add\",\"new\":\"fn sum\"}\n```";
const READ: &str = "```json\n{\"tool\":\"read_file\",\"path\":\"src/lib.rs\"}\n```";
const NOTE: &str =
    "```json\n{\"tool\":\"write_file\",\"path\":\"src/note.rs\",\"content\":\"// mine\\n\"}\n```";
const NONE: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";

fn clean(root: PathBuf) {
    for other in ["asides", "data"] {
        let _ = std::fs::remove_dir_all(root.with_extension(other));
    }
    let _ = std::fs::remove_dir_all(root);
}

/// Two missions that want one file go one after the other, and the second
/// starts from what the first left. None is proved without a test.
#[test]
fn two_missions_change_one_file_one_after_the_other() {
    let root = project("together-two");
    let claims = Claims::default();
    let mut first = At::with(&root, &claims, "the sum", vec![FIX, CHECK.1, NONE], |t| {
        t.commands = Permit::new(true);
    });
    // The first one has the file, and asks before its command.
    first.until(|u| matches!(u, Update::Approve { .. }));
    let replies = vec![READ, NAME, READ, NAME, NONE];
    let mut second = At::new(&root, &claims, "the name", replies);
    second.until(waits_for_a_file);
    let Some(Update::Queued(Some(Queue::File { path, by }))) = second.told.last() else {
        unreachable!()
    };
    assert_eq!((path.as_str(), by.as_str()), ("src/lib.rs", "the sum"));
    first.answers.send(Approval::Once).unwrap();
    let (outcome, changes, _, verdict, _, claim) = first.end();
    assert_eq!(outcome, Outcome::Done("Done.".into()));
    assert_eq!(verdict.holds(), Some(false), "no test, no proof");
    // Over, its change still waits for the person: so does the second one.
    assert!(
        second
            .said
            .recv_timeout(Duration::from_millis(400))
            .is_err()
    );
    let keeper = Keeper::new(store(&root), &root, "the sum");
    write_proposal(&root, &changes[0], &[true], &keeper, false).unwrap();
    claim.over([]);
    let (outcome, changes, back, verdict, model, _claim) = second.end();
    assert_eq!(outcome, Outcome::Done("Done.".into()));
    assert_eq!(verdict.holds(), Some(false));
    assert_eq!((back.clashes.len(), back.taken.len()), (0, 0), "{back:?}");
    // What it proposes stands on what the first one wrote.
    let [change] = &changes[..] else {
        panic!("{changes:#?}");
    };
    assert!(change.before_text().unwrap().contains("a + b"));
    let Some(vyron_agent::Proposed::Bytes(bytes)) = &change.proposed else {
        panic!("{change:?}");
    };
    let after = String::from_utf8_lossy(bytes);
    assert!(
        after.contains("fn sum") && after.contains("a + b"),
        "{after}"
    );
    assert!(model[2].contains("Another agent changed this while you waited for src/lib.rs"));
    assert!(model[3].contains("a + b"), "the copy caught up");
    clean(root);
}

/// The one that fails gives its files back at once, with what it did to
/// review; stopped by the person, the one that waits ends too.
#[test]
fn one_that_fails_does_not_stop_the_other() {
    let root = project("together-fail");
    let claims = Claims::default();
    // Its model answers once, then is gone.
    let first = At::new(&root, &claims, "lost", vec![FIX]);
    let (outcome, changes, _, _, _, claim) = first.end();
    assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    assert_eq!(changes.len(), 1);
    // Another file: it does not wait at all.
    let other = At::new(&root, &claims, "the note", vec![NOTE, NONE]);
    let (outcome, changes, ..) = other.end();
    assert_eq!(outcome, Outcome::Done("Done.".into()));
    assert_eq!(changes[0].path, "src/note.rs");
    let mut stopped = At::new(&root, &claims, "stopped", vec![FIX]);
    stopped.until(waits_for_a_file);
    let mut second = At::new(&root, &claims, "the same file", vec![FIX, NONE]);
    second.until(waits_for_a_file);
    stopped
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(stopped.end().0, Outcome::Stopped);
    // The person refuses what the first one did: the file is as it was.
    drop(claim);
    let (outcome, changes, ..) = second.end();
    assert_eq!(outcome, Outcome::Done("Done.".into()));
    assert_eq!(changes.len(), 1);
    clean(root);
}

/// Each one wants the file of the other: one of them does without, is told
/// so, and both end.
#[test]
fn two_missions_never_wait_for_each_other() {
    let root = project("together-circle");
    let claims = Claims::default();
    let mut first = At::new(&root, &claims, "the sum", vec![FIX, CHECK.1, NOTE, NONE]);
    first.until(|u| matches!(u, Update::Approve { .. }));
    let mut second = At::new(&root, &claims, "the note", vec![NOTE, FIX, NONE]);
    second.until(waits_for_a_file);
    first.answers.send(Approval::Once).unwrap();
    let (outcome, changes, _, _, model, claim) = first.end();
    assert_eq!(outcome, Outcome::Done("Done.".into()));
    assert_eq!(changes.len(), 1);
    assert!(
        model[3].contains("Another agent works on src/note.rs"),
        "{}",
        model[3]
    );
    drop(claim);
    let (outcome, changes, ..) = second.end();
    assert_eq!(outcome, Outcome::Done("Done.".into()));
    assert_eq!(changes.len(), 2);
    clean(root);
}

/// A command asks for no file: what it changed in one that another agent
/// has is not proposed, and the person is told.
#[test]
#[cfg(unix)]
fn a_command_does_not_take_the_file_of_another() {
    const ALL: &str = "```json\n{\"tool\":\"run\",\"command\":\"echo x >> src/lib.rs; echo y > src/new.rs\"}\n```";
    let root = project("together-command");
    let claims = Claims::default();
    let has = claims.join("the sum");
    assert!(has.takes("src/lib.rs"));
    let one = At::new(&root, &claims, "all", vec![ALL, NONE]);
    one.answers.send(Approval::Once).unwrap();
    let (_, changes, back, ..) = one.end();
    assert_eq!(back.taken, ["src/lib.rs"]);
    let paths: Vec<_> = changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["src/new.rs"]);
    clean(root);
}

/// One that writes in the project itself waits for the others to end, and
/// the next one for it.
#[test]
fn one_without_a_copy_works_alone() {
    let root = project("together-alone");
    let claims = Claims::default();
    let mut first = At::new(&root, &claims, "aside", vec![CHECK.1, NONE]);
    first.until(|u| matches!(u, Update::Approve { .. }));
    let replies = vec![FIX, CHECK.1, NONE];
    let mut own = At::with(&root, &claims, "in the project", replies, |t| t.copy = None);
    own.until(|u| matches!(u, Update::Queued(Some(Queue::Alone))));
    first.answers.send(Approval::Refused).unwrap();
    let _claim = first.end();
    own.until(|u| matches!(u, Update::Approve { .. }));
    let mut last = At::new(&root, &claims, "after", vec![READ, NONE]);
    last.until(|u| matches!(u, Update::Queued(Some(Queue::Alone))));
    own.answers.send(Approval::Refused).unwrap();
    let _claim = own.end();
    // Its copy is made after, not before: it has what the other wrote.
    let (_, _, _, _, model, _) = last.end();
    assert!(model[1].contains("a + b"));
    clean(root);
}
