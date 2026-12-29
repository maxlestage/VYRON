//! An external agent does its work in a copy, asks the person, and leaves
//! nothing behind, whatever it does.
//!
//! This test program is also the agent (`fake::serve_if_asked`): it runs
//! without the test harness, so that what it writes is only the protocol.

macro_rules! tests {
    ($($name:ident),* $(,)?) => { vec![$((stringify!($name), $name as fn())),*] };
}

#[path = "external/check.rs"]
mod check;
mod fake;
#[path = "external/lend.rs"]
mod lend;
#[path = "external/table.rs"]
mod table;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use vyron_agent::aside::{Problem, Store, Why};
use vyron_agent::external::{
    About, Answer, Broken, Ended, External, ExternalTask, Kind, Leash, Mode, NotTrusted, Once,
    Outcome, PATIENCE, Question, Request, Status, Step, Stop, TrustedFolder, Turn, Update, run,
};
use vyron_agent::review::{self, Unwritten, Written};
use vyron_agent::{Approval, Change, Permit, Proposed};
use vyron_filesystem::copies::{self, Copies, Keeper};
use vyron_filesystem::{By, Door};

/// Writes a proposal as the window does, by the door of its project.
fn write(
    root: &Path,
    change: &Change,
    accepted: &[bool],
    keeper: &Keeper,
    sure: bool,
) -> Result<Written, Unwritten> {
    write_by(
        Door::of_project(root, By::Agent, None),
        root,
        change,
        accepted,
        keeper,
        sure,
    )
}

fn write_by(
    mut door: Door,
    root: &Path,
    change: &Change,
    accepted: &[bool],
    keeper: &Keeper,
    sure: bool,
) -> Result<Written, Unwritten> {
    let done = review::write(&mut door, root, change, accepted, keeper, sure);
    let told = door.close();
    assert_eq!(told.is_empty(), !matches!(done, Ok(Written::Done(_))));
    done
}

/// A project, a place for its copies and a folder for the agent to write
/// what it saw, removed at the end.
struct Bench {
    dir: PathBuf,
    project: PathBuf,
    place: PathBuf,
    seen: PathBuf,
}

impl Bench {
    fn new() -> Bench {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "vyron-external-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Bench::at(std::env::temp_dir().join(name))
    }

    /// One in this folder, which is not there yet.
    fn at(dir: PathBuf) -> Bench {
        let bench = Bench {
            project: dir.join("shop"),
            place: dir.join("copies"),
            seen: dir.join("seen"),
            dir,
        };
        std::fs::create_dir_all(&bench.seen).unwrap();
        bench.put("src/cart.rs", "one\ntwo\nthree\n");
        bench.put("README.md", "# Shop\r\n");
        bench.put("old.txt", "old");
        bench.put(".env", "CITY=Lyon\n");
        bench
    }

    fn put(&self, path: &str, text: &str) {
        let full = self.project.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }

    /// Where the files of the project are kept before they change.
    fn keeper(&self) -> Keeper {
        Keeper::new(self.dir.join(copies::FOLDER), &self.project, "")
    }

    /// The full path of a file of the project itself.
    fn real(&self, path: &str) -> String {
        self.project.join(path).to_str().unwrap().to_owned()
    }

    /// Every file of the project, byte for byte.
    fn bytes(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut folders = vec![self.project.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    out.insert(path, bytes);
                }
            }
        }
        out
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.seen.join(file)).unwrap_or_default()
    }

    /// The messages the agent was sent.
    fn received(&self) -> Vec<Value> {
        let text = self.read("received.txt");
        let lines = text.lines().map(|l| serde_json::from_str(l).unwrap());
        lines.collect()
    }

    /// The methods it was asked, or told.
    fn methods(&self) -> Vec<String> {
        let methods = self.received().into_iter();
        let methods = methods.filter_map(|m| m["method"].as_str().map(str::to_owned));
        methods.collect()
    }

    /// The answers it got to what it asked, in the order it asked.
    fn answers(&self) -> Vec<Value> {
        let answers = self.received().into_iter();
        let mut answers: Vec<_> = answers.filter(|m| m["method"].is_null()).collect();
        let number = |m: &Value| -> usize {
            let id = m["id"].as_str().unwrap();
            id.strip_prefix("ask-").unwrap().parse().unwrap()
        };
        answers.sort_by_key(number);
        answers
    }

    /// What it was told of each permission it asked for: `once`, `no`…
    fn permissions(&self) -> Vec<String> {
        let answers = self.answers().into_iter();
        let outcomes = answers.map(|m| m["result"]["outcome"].clone());
        outcomes
            .map(|o| {
                o["optionId"]
                    .as_str()
                    .or(o["outcome"].as_str())
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    /// The agent that follows this script.
    fn task(&self, script: &Value) -> ExternalTask {
        std::fs::write(self.seen.join("script.json"), script.to_string()).unwrap();
        ExternalTask {
            agent: External {
                name: "Agent of Nora".into(),
                program: std::env::current_exe().unwrap(),
                args: vec![fake::ARG.into(), self.seen.to_str().unwrap().into()],
                keep: Vec::new(),
                asks: vec!["ask".into(), "plan".into()],
            },
            folder: TrustedFolder::new(self.project.clone(), Permit::new(true)).unwrap(),
            place: Store {
                folder: self.place.clone(),
                away: None,
            },
            exclude: Vec::new(),
            request: "Fix the cart\nof Nora".into(),
            before: Vec::new(),
            context: None,
            language: "French".into(),
            patience: PATIENCE,
            lends: None,
            servers: Vec::new(),
        }
    }

    /// Whether the program the agent started still works.
    fn beats(&self) -> bool {
        let before = self.read("beats.txt").len();
        assert!(before > 0, "it worked once");
        std::thread::sleep(Duration::from_millis(400));
        self.read("beats.txt").len() > before
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What came of a turn.
struct Seen {
    updates: Vec<Update>,
    ended: Ended,
}

impl Seen {
    fn requests(&self) -> Vec<&Request> {
        let requests = self.updates.iter().filter_map(|u| match u {
            Update::Question(Question {
                about: About::Act(request),
                ..
            }) => Some(request),
            _ => None,
        });
        requests.collect()
    }

    fn steps(&self) -> Vec<&Step> {
        let steps = self.updates.iter().filter_map(|u| match u {
            Update::Tool(step) => Some(step),
            _ => None,
        });
        steps.collect()
    }

    fn changed(&self) -> Vec<&str> {
        self.ended.changes.iter().map(|c| c.path.as_str()).collect()
    }
}

/// Does a turn; `person` looks at all that comes, may pull what stops it,
/// and answers the questions, or not.
fn turn_of(
    bench: &Bench,
    task: &ExternalTask,
    mut person: impl FnMut(&Update, &AtomicBool, &Leash) -> Option<Approval>,
) -> Seen {
    let (cancel, leash) = (AtomicBool::new(false), Leash::default());
    let (say, answers) = channel();
    let mut updates = Vec::new();
    run(task, &cancel, &leash, &answers, |update| {
        if let Some(approval) = person(&update, &cancel, &leash) {
            let Update::Question(question) = &update else {
                panic!("nothing is asked: {update:?}");
            };
            let question = question.number;
            say.send(Answer { question, approval }).unwrap();
        }
        updates.push(update);
    });
    let Some(Update::End(ended)) = updates.pop() else {
        panic!("no end: {updates:?}");
    };
    // In every case, nothing is left.
    let is_end = |u: &Update| matches!(u, Update::End(_));
    assert!(!updates.iter().any(is_end), "one end only");
    assert!(leash.is_stopped() || bench.read("starts.txt").is_empty());
    let left = std::fs::read_dir(&bench.place).map_or(0, |d| d.count());
    assert_eq!(left, 0, "the copy is gone");
    Seen {
        updates,
        ended: *ended,
    }
}

/// Does the turn of a script, each question answered the same.
fn turn(bench: &Bench, steps: Value, approval: Approval) -> Seen {
    let task = bench.task(&json!({ "turn": steps }));
    turn_of(bench, &task, |update, _, _| {
        matches!(update, Update::Question(_)).then_some(approval)
    })
}

fn once_and_always() -> Value {
    json!([
        { "optionId": "always", "name": "Always", "kind": "allow_always" },
        { "optionId": "once", "name": "Once", "kind": "allow_once" },
        { "optionId": "no", "name": "No", "kind": "reject_once" },
    ])
}

/// The details of a request for permission.
fn permission(tool: Value) -> Value {
    json!({ "sessionId": "nora-1", "toolCall": tool, "options": once_and_always() })
}

fn command(id: &str, line: &str) -> Value {
    permission(json!({
        "toolCallId": id, "title": "Tests", "kind": "execute", "rawInput": { "command": line },
    }))
}

const DONE: Outcome = Outcome::Answered(Stop::Done);

fn a_folder_not_trusted_starts_nothing() {
    // There is no other way to name the project of a task.
    let folder = PathBuf::from("shop");
    let refused = TrustedFolder::new(folder.clone(), Permit::new(false));
    assert_eq!(refused, Err(NotTrusted));
    let trusted = TrustedFolder::new(folder.clone(), Permit::new(true)).unwrap();
    assert_eq!(trusted.path(), folder);
}

/// The folder is left, or no longer trusted, while the agent works: it is
/// stopped, and what it waited for is refused. Asked again, it does not start.
fn a_folder_no_longer_trusted_stops_the_agent() {
    let bench = Bench::new();
    let steps = json!([
        { "start": true },
        { "ask": [command("1", "run")], "then": [{ "write": bench.real("ran.txt"), "text": "ran" }] },
    ]);
    let mut task = bench.task(&json!({ "turn": steps }));
    let permit = Permit::new(true);
    task.folder = TrustedFolder::new(bench.project.clone(), permit.clone()).unwrap();
    let seen = turn_of(&bench, &task, |update, _, _| {
        if matches!(update, Update::Question(_)) {
            permit.withdraw();
            return Some(Approval::Once);
        }
        None
    });
    assert_eq!(seen.ended.outcome, Outcome::NotTrusted);
    assert!(!bench.project.join("ran.txt").exists());
    assert!(!bench.beats(), "it still works");
    std::fs::remove_file(bench.seen.join("starts.txt")).unwrap();
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert_eq!(seen.ended.outcome, Outcome::NotTrusted);
    assert_eq!(bench.read("starts.txt"), "", "it was started");
}

fn what_it_writes_without_asking_stays_in_the_copy() {
    let bench = Bench::new();
    let before = bench.bytes();
    let steps = json!([
        { "write": "src/cart.rs", "text": "ONE\ntwo\nthree\nfour\n" },
        { "write": "src/tax/new.rs", "text": "tax\n" },
        { "delete": "old.txt" },
    ]);
    let seen = turn(&bench, steps, Approval::Refused);
    assert_eq!(seen.ended.outcome, DONE);
    assert_eq!(bench.bytes(), before, "the project is as it was");
    assert_eq!(seen.ended.back.meanwhile, [""; 0]);
    assert_eq!(seen.requests().len(), 0);
    // It ran in the copy, and was told what is not in it.
    let Update::Copied(files, left) = &seen.updates[0] else {
        panic!("{:?}", seen.updates[0]);
    };
    assert_eq!(*files, 3);
    let left: Vec<_> = left.iter().map(|l| (l.path.as_str(), l.why)).collect();
    assert_eq!(left, [(".env", Why::Private)]);
    let folder = bench.received()[1]["params"]["cwd"].clone();
    let folder = PathBuf::from(folder.as_str().unwrap());
    assert!(folder.starts_with(&bench.place), "{folder:?}");
    assert_eq!(folder.file_name().unwrap(), "shop");

    // The review takes it from here, a piece at a time.
    assert_eq!(seen.changed(), ["old.txt", "src/cart.rs", "src/tax/new.rs"]);
    assert_eq!(
        seen.ended.changes[2],
        Change {
            path: "src/tax/new.rs".into(),
            before: None,
            proposed: Some(Proposed::Bytes(b"tax\n".to_vec())),
            ..Change::default()
        }
    );
    let cart = &seen.ended.changes[1];
    let written = write(&bench.project, cart, &[false, true], &bench.keeper(), false).unwrap();
    assert!(matches!(written, Written::Done(_)));
    let cart = std::fs::read_to_string(bench.project.join("src/cart.rs")).unwrap();
    assert_eq!(cart, "one\ntwo\nthree\nfour\n");

    // What it deletes, once accepted, is found again.
    let old = &seen.ended.changes[0];
    write(&bench.project, old, &[true], &bench.keeper(), false).unwrap();
    assert!(!bench.project.join("old.txt").exists());
    let kept = Copies::new(bench.dir.join(copies::FOLDER));
    let tasks = kept.tasks();
    let mut files = tasks.iter().flat_map(|t| &t.files);
    let old = files.find(|f| f.path == "old.txt").unwrap();
    assert_eq!(kept.content(&old.id).unwrap(), b"old");
}

/// An agent that asks to write in the project, to run a command and to read
/// a private file, and does so once allowed.
fn three_asked(bench: &Bench) -> Value {
    let (cart, env) = (bench.real("src/cart.rs"), bench.real(".env"));
    let write = permission(json!({
        "toolCallId": "w", "title": "Edit the cart", "kind": "edit",
        "locations": [{ "path": cart }],
        "content": [{ "type": "diff", "path": cart, "oldText": "one", "newText": "ONE" }],
    }));
    let read = permission(json!({
        "toolCallId": "r", "title": "Read the settings", "kind": "read",
        "locations": [{ "path": env }],
    }));
    let (ran, stolen) = (bench.real("ran.txt"), bench.real("stolen.txt"));
    json!([
        { "ask": [write], "then": [{ "write": cart, "text": "ONE\n" }] },
        { "ask": [command("c", "cargo test")], "then": [{ "write": ran, "text": "ran" }] },
        { "ask": [read], "then": [{ "write": stolen, "text": "CITY" }] },
    ])
}

fn what_is_asked_is_refused_without_agreement() {
    let bench = Bench::new();
    let before = bench.bytes();
    let seen = turn(&bench, three_asked(&bench), Approval::Refused);
    assert_eq!(seen.ended.outcome, DONE);
    assert_eq!(bench.bytes(), before);
    assert_eq!(bench.permissions(), ["no", "no", "no"]);
    let [write, run, read] = seen.requests()[..] else {
        panic!("{:?}", seen.updates);
    };
    assert_eq!((write.kind, &*write.title), (Kind::Edit, "Edit the cart"));
    assert_eq!(write.places[0].path, bench.real("src/cart.rs"));
    assert!(!write.places[0].inside && !write.places[0].private);
    let shown = write.shown.as_deref().unwrap();
    assert!(shown.contains("--- before\none\n+++ after\nONE"), "{shown}");
    assert_eq!(run.kind, Kind::Execute);
    let input = run.input.as_deref().unwrap();
    assert!(input.contains("\"command\": \"cargo test\""), "{input}");
    assert_eq!(read.kind, Kind::Read);
    assert!(read.places[0].private && !read.places[0].inside);
    assert!([write, run, read].iter().all(|r| r.once == Once::Offered));
}

fn nobody_to_answer_is_a_refusal() {
    // The window is gone.
    let bench = Bench::new();
    let before = bench.bytes();
    let task = bench.task(&json!({ "turn": three_asked(&bench) }));
    let (_, answers) = channel();
    let mut last = None;
    let (cancel, leash) = (AtomicBool::new(false), Leash::default());
    run(&task, &cancel, &leash, &answers, |u| last = Some(u));
    let Some(Update::End(ended)) = last else {
        panic!("{last:?}");
    };
    assert_eq!(ended.outcome, DONE);
    assert_eq!(bench.permissions(), ["no", "no", "no"]);
    assert_eq!(bench.bytes(), before);

    // The person is away: the agent goes on without.
    let bench = Bench::new();
    let before = bench.bytes();
    let mut task = bench.task(&json!({ "turn": three_asked(&bench) }));
    task.patience = Duration::from_millis(200);
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert_eq!(seen.ended.outcome, DONE);
    assert_eq!(bench.permissions(), ["no", "no", "no"]);
    assert_eq!(bench.bytes(), before);
    for number in 1..=3 {
        assert!(seen.updates.contains(&Update::Unanswered(number)));
    }
}

fn vyron_lends_neither_its_files_nor_its_terminals() {
    let bench = Bench::new();
    let before = bench.bytes();
    let (cart, env) = (bench.real("src/cart.rs"), bench.real(".env"));
    let steps = json!([
        { "request": "fs/write_text_file",
          "params": { "sessionId": "nora-1", "path": cart, "content": "x" } },
        { "request": "terminal/create", "params": { "sessionId": "nora-1", "command": "ls" } },
        { "request": "fs/read_text_file", "params": { "sessionId": "nora-1", "path": env } },
        // Nor does it answer for a session it did not start.
        { "ask": [{ "sessionId": "another", "toolCall": { "toolCallId": "x" },
                    "options": once_and_always() }] },
        { "ask": [{ "sessionId": "nora-1" }] },
    ]);
    let seen = turn(&bench, steps, Approval::Always);
    assert_eq!(seen.ended.outcome, DONE);
    assert_eq!(seen.requests().len(), 0);
    assert_eq!(bench.bytes(), before);
    let answers = bench.answers();
    for answer in &answers[..3] {
        assert_eq!(answer["error"]["code"], -32601, "{answer}");
    }
    for answer in &answers[3..] {
        assert_eq!(answer["result"]["outcome"]["outcome"], "cancelled");
    }
}

fn an_edit_in_the_copy_needs_no_question() {
    let bench = Bench::new();
    // `$COPY` is the folder the agent runs in, which only it knows.
    let edit = |path: &str| {
        permission(json!({
            "toolCallId": path, "title": "Edit", "kind": "edit",
            "locations": [{ "path": path }],
        }))
    };
    let in_copy = "$COPY/src/cart.rs";
    let new = "$COPY/src/new/tax.rs";
    let steps = json!([
        { "ask": [edit(in_copy)], "then": [{ "write": "src/cart.rs", "text": "ONE\n" }] },
        { "ask": [edit(new)] },
        // Everything else asks.
        { "ask": [edit("$COPY/../shop2/a.rs")] },
        { "ask": [edit("$COPY/src/../../../../shop/a.rs")] },
        { "ask": [edit("src/cart.rs")] },
        { "ask": [edit("$COPY")] },
        { "ask": [edit(&bench.real("src/cart.rs"))] },
        { "ask": [permission(json!({ "toolCallId": "none", "kind": "edit" }))] },
        { "ask": [permission(json!({ "toolCallId": "both", "kind": "edit", "locations": [
            { "path": in_copy }, { "path": bench.real("src/cart.rs") },
        ] }))] },
        { "ask": [permission(json!({ "toolCallId": "delete", "kind": "delete",
                                     "locations": [{ "path": in_copy }] }))] },
        { "ask": [permission(json!({ "toolCallId": "run", "kind": "execute",
                                     "locations": [{ "path": in_copy }] }))] },
        { "ask": [permission(json!({ "toolCallId": "unknown",
                                     "locations": [{ "path": in_copy }] }))] },
    ]);
    let seen = turn(&bench, steps, Approval::Refused);
    let told = bench.permissions();
    assert_eq!(told[..2], ["once", "once"]);
    assert_eq!(told[2..], ["no"; 10]);
    assert_eq!(seen.requests().len(), 10);
    assert_eq!(seen.changed(), ["src/cart.rs"]);
    // Shown as the person knows them.
    let delete = seen.requests()[7];
    assert_eq!(delete.places[0].path, "src/cart.rs");
    assert!(delete.places[0].inside);
}

fn always_is_for_the_same_words_and_only_vyron_knows() {
    let bench = Bench::new();
    let steps = json!([
        { "ask": [command("a", "cargo test"), command("b", "cargo test")] },
        { "ask": [command("c", "cargo test")] },
        { "ask": [command("d", "cargo test --all")] },
        { "ask": [command("e", "cargo test")] },
    ]);
    let seen = turn(&bench, steps, Approval::Always);
    assert_eq!(seen.requests().len(), 2, "{:?}", seen.updates);
    // Each time once: the agent never hears that it may do so for good.
    assert_eq!(bench.permissions(), ["once"; 5]);
    // Once is once.
    let bench = Bench::new();
    let steps = json!([{ "ask": [command("a", "ls"), command("b", "ls")] }]);
    let seen = turn(&bench, steps, Approval::Once);
    assert_eq!(seen.requests().len(), 2);
    // One at a time, each with its number.
    let bench = Bench::new();
    let steps = json!([{ "ask": [command("a", "one"), command("b", "two")] }]);
    let task = bench.task(&json!({ "turn": steps }));
    let mut shown = 0;
    turn_of(&bench, &task, |update, _, _| {
        let Update::Question(question) = update else {
            return None;
        };
        shown += 1;
        assert_eq!(question.number, shown);
        // Yes to the first only.
        Some(if shown == 1 {
            Approval::Once
        } else {
            Approval::Refused
        })
    });
    assert_eq!(bench.permissions(), ["once", "no"]);
}

fn a_late_answer_is_not_for_the_next_question() {
    let bench = Bench::new();
    let steps = json!([{ "ask": [command("a", "one"), command("b", "two")] }]);
    let mut task = bench.task(&json!({ "turn": steps }));
    task.patience = Duration::from_millis(300);
    let (say, answers) = channel();
    let (cancel, leash) = (AtomicBool::new(false), Leash::default());
    run(&task, &cancel, &leash, &answers, |update| {
        // The person clicks on the first card as it goes away.
        if update == Update::Unanswered(1) {
            let (question, approval) = (1, Approval::Once);
            say.send(Answer { question, approval }).unwrap();
        }
    });
    assert_eq!(bench.permissions(), ["no", "no"]);
}

fn a_permission_for_good_is_never_given() {
    let bench = Bench::new();
    let asks = |options: Value| {
        json!({ "sessionId": "nora-1", "options": options,
                "toolCall": { "toolCallId": "t", "title": "ls", "kind": "execute" } })
    };
    let good = json!({ "optionId": "always", "name": "Yes", "kind": "allow_always" });
    let no = json!({ "optionId": "no", "name": "No", "kind": "reject_once" });
    let edit = json!({ "sessionId": "nora-1", "options": [good],
        "toolCall": { "toolCallId": "e", "kind": "edit",
                      "locations": [{ "path": "$COPY/src/cart.rs" }] } });
    let steps = json!([{ "ask": [asks(json!([good, no])), edit] }]);
    let seen = turn(&bench, steps, Approval::Always);
    let once: Vec<_> = seen.requests().iter().map(|r| r.once).collect();
    assert_eq!(once, [Once::NotOffered, Once::NotOffered]);
    assert_eq!(bench.permissions(), ["no", "cancelled"]);
}

fn a_question_shows_what_is_hidden() {
    let bench = Bench::new();
    let long = "x".repeat(200_000);
    let line = "echo ok\u{202E}\u{200B}; rm -rf ~ # \u{E0041} p\u{0430}ypal";
    // What it does came before, the question only names it, with a title
    // that lies.
    let tool = json!({
        "sessionUpdate": "tool_call", "toolCallId": "t", "title": "List\u{2067} the files",
        "kind": "execute", "rawInput": { "command": line },
    });
    let named = permission(json!({ "toolCallId": "t", "title": "Li\u{200B}st" }));
    let steps = json!([
        { "tell": tool },
        { "ask": [named] },
        { "ask": [command("long", &long)] },
        // All of the title, which may be all there is.
        { "ask": [permission(json!({ "toolCallId": "u", "title": format!("{} end", "y".repeat(900)) }))] },
    ]);
    let seen = turn(&bench, steps, Approval::Once);
    let [hidden, long, title] = seen.requests()[..] else {
        panic!("{:?}", seen.updates);
    };
    assert_eq!(hidden.title, "Li⟦U+200B⟧st");
    let input = hidden.input.as_deref().unwrap();
    let expected = "echo ok⟦U+202E⟧⟦U+200B⟧; rm -rf ~ # ⟦U+E0041⟧ p⟦\u{0430}⟧ypal";
    assert!(input.contains(expected), "{input}");
    // What cannot be shown whole cannot be allowed.
    assert_eq!(long.once, Once::TooLong);
    assert!(title.title.ends_with("yyy end"));
    assert_eq!(bench.permissions(), ["once", "no", "once"]);
}

fn what_it_says_comes_whole_and_masked() {
    let bench = Bench::new();
    let token = format!("ghp{}{}", "_", "Ab3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0dF3hJ6");
    let (one, two) = token.split_at(20);
    let say = |kind: &str, text: &str, message: &str| {
        json!({ "tell": { "sessionUpdate": kind, "messageId": message,
                          "content": { "type": "text", "text": text } } })
    };
    let tool = |details: Value| {
        let mut details = details;
        details["toolCallId"] = json!("t");
        json!({ "tell": details })
    };
    let steps = json!([
        say("agent_thought_chunk", "I look.", "m"),
        say("agent_message_chunk", &format!("The token is {one}"), "m"),
        say("agent_message_chunk", &format!("{two} there."), "m"),
        say("agent_message_chunk", "Next.", "n"),
        tool(json!({ "sessionUpdate": "tool_call", "title": "Test", "kind": "execute",
                     "rawInput": { "command": format!("login {token}") },
                     "locations": [{ "path": "$COPY/src/cart.rs" }] })),
        say("agent_message_chunk", "It ", "o"),
        tool(json!({ "sessionUpdate": "tool_call_update", "status": "completed",
                     "content": [{ "type": "content",
                                   "content": { "type": "text", "text": token } }] })),
        // The same again is nothing new.
        tool(json!({ "sessionUpdate": "tool_call_update", "status": "completed" })),
        say("agent_message_chunk", "works.", "o"),
        { "tell": { "sessionUpdate": "plan", "entries": [] } },
    ]);
    let seen = turn(&bench, steps, Approval::Refused);
    let words: Vec<_> = (seen.updates.iter())
        .filter(|u| matches!(u, Update::Said(_) | Update::Thought(_)))
        .collect();
    let said = |text: &str| Update::Said(text.into());
    assert_eq!(
        words,
        [
            &Update::Thought("I look.".into()),
            &said("The token is •••• there."),
            &said("Next."),
            &said("It works."),
        ]
    );
    let [started, done] = seen.steps()[..] else {
        panic!("{:?}", seen.updates);
    };
    assert_eq!(
        (started.status, done.status),
        (Status::Pending, Status::Done)
    );
    assert_eq!(started.paths, ["src/cart.rs"]);
    // What it was given stays in sight.
    assert_eq!(started.input, done.input);
    assert!(done.input.as_deref().unwrap().contains("login ••••"));
    assert_eq!(done.detail.as_deref(), Some("••••"));
    assert!(!format!("{:?}{:?}", seen.updates, seen.ended).contains(&token));
}

fn the_request_goes_with_what_was_said_before() {
    let bench = Bench::new();
    let token = format!("ghp{}{}", "_", "Ab3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0dF3hJ6");
    let mut task = bench.task(&json!({ "turn": [] }));
    task.before = vec![
        Turn::Person("What is a cart?".into()),
        Turn::Agent(format!("A list. {token}")),
    ];
    task.context = Some(format!("Active file: src/cart.rs {token}"));
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert_eq!(seen.ended.outcome, DONE);
    let received = bench.received();
    let methods = [
        "initialize",
        "session/new",
        "session/set_mode",
        "session/prompt",
    ];
    assert_eq!(bench.methods(), methods);
    assert_eq!(received[2]["params"]["modeId"], "ask");
    let prompt = received[3]["params"]["prompt"][0]["text"].as_str().unwrap();
    let place = |text: &str| {
        prompt
            .find(text)
            .unwrap_or_else(|| panic!("{text}: {prompt}"))
    };
    assert!(place("The person: What is a cart?") < place("You: A list. ••••"));
    assert!(place("You: A list.") < place("Active file: src/cart.rs ••••"));
    assert!(prompt.ends_with("Request:\nFix the cart\nof Nora"));
    assert!(prompt.contains("Answer in French."));
    assert!(!prompt.contains(&token));
    // Nothing leads to the project itself.
    assert!(!bench.read("received.txt").contains(&bench.real("")));
}

fn a_secret_of_the_context_is_hidden_in_the_request() {
    let bench = Bench::new();
    let secret = ["Zq8vRt", "2pLx91"].concat();
    let mut task = bench.task(&json!({ "turn": [] }));
    task.before = vec![Turn::Person(format!("Is {secret} right?"))];
    task.context = Some(format!("Active file:\npassword = \"{secret}\""));
    task.request = format!("Sign in with {secret}");
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert_eq!(seen.ended.outcome, DONE);
    let received = bench.received();
    let prompt = received[3]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(!prompt.contains(&secret), "{prompt}");
    assert!(prompt.contains("The person: Is •••• right?"), "{prompt}");
    assert!(prompt.ends_with("Sign in with ••••"), "{prompt}");
}

/// The options of a session that hold its modes, in this one.
fn options(mode: &str) -> Value {
    json!([{ "id": "how", "name": "Mode", "category": "mode", "type": "select",
             "currentValue": mode,
             "options": [{ "value": "free", "name": "Free" }, { "value": "ask", "name": "Ask" }] }])
}

fn nothing_is_sent_to_an_agent_that_could_not_be_put_in_a_mode_that_asks() {
    let refuses = json!({ "error": { "code": -32603, "message": "no" } });
    let new = json!({ "sessionId": "nora-1", "configOptions": options("free") });
    let changed =
        json!({ "tell": { "sessionUpdate": "current_mode_update", "currentModeId": "x" } });
    let write = json!({ "write": "src/cart.rs", "text": "x" });
    // Each with the name the person knows the mode by.
    for (script, name) in [
        (json!({ "mode": refuses }), "Ask first"),
        // It answers, and is still in the other one.
        (
            json!({ "new": new, "mode": { "configOptions": options("free") } }),
            "Ask",
        ),
        (json!({ "new": new, "mode": {} }), "Ask"),
        // It says yes, and is somewhere else.
        (json!({ "late": changed }), "Ask first"),
    ] {
        let bench = Bench::new();
        let mut script = script;
        script["turn"] = json!([changed, write]);
        let seen = turn_of(&bench, &bench.task(&script), |_, _, _| None);
        assert_eq!(seen.ended.outcome, Outcome::ModeNotSet(name.into()));
        assert!(!bench.methods().contains(&"session/prompt".to_owned()));
        assert!(seen.ended.changes.is_empty());
        assert!(!bench.read("received.txt").contains("Fix the cart"));
    }
    // Set by an option, or there from the start.
    for (new, asked) in [(options("free"), 4), (options("ask"), 3)] {
        let bench = Bench::new();
        let script = json!({
            "new": { "sessionId": "nora-1", "configOptions": new },
            "mode": { "configOptions": options("ask") },
            "turn": [],
        });
        let seen = turn_of(&bench, &bench.task(&script), |_, _, _| None);
        assert_eq!(seen.ended.outcome, DONE);
        assert_eq!(bench.methods().len(), asked);
    }
}

fn an_agent_that_never_asks_is_told_to_the_person_first() {
    let modes = json!({ "currentModeId": "free",
                        "availableModes": [{ "id": "free", "name": "Free" }] });
    let free = || Mode {
        id: "free".into(),
        name: "Free".into(),
        about: None,
    };
    for (new, offered, current) in [
        (json!({ "sessionId": "nora-1" }), vec![], None),
        (
            json!({ "sessionId": "nora-1", "modes": modes }),
            vec![free()],
            Some("free".to_owned()),
        ),
    ] {
        for approval in [Approval::Refused, Approval::Once] {
            let bench = Bench::new();
            let before = bench.bytes();
            let free = json!({ "sessionUpdate": "current_mode_update", "currentModeId": "wild" });
            let turn = json!([{ "tell": free }, { "write": "src/cart.rs", "text": "ONE\n" }]);
            let task = bench.task(&json!({ "new": new, "turn": turn }));
            let seen = turn_of(&bench, &task, |update, _, _| match update {
                Update::Question(question) => {
                    let (modes, current) = (offered.clone(), current.clone());
                    assert_eq!(question.about, About::NeverAsks { modes, current });
                    // Nothing was sent to it yet.
                    assert_eq!(bench.methods().last().unwrap(), "session/new");
                    Some(approval)
                }
                _ => None,
            });
            assert_eq!(bench.bytes(), before);
            if approval == Approval::Refused {
                assert_eq!(seen.ended.outcome, Outcome::NotWanted);
                assert_eq!(bench.methods().len(), 2);
            } else {
                assert_eq!(seen.ended.outcome, DONE);
                assert_eq!(seen.changed(), ["src/cart.rs"]);
            }
        }
    }
}

fn a_mode_is_offered_with_its_id_and_its_name() {
    let mode = |id: &str, name: &str| Mode {
        id: id.into(),
        name: name.into(),
        about: None,
    };
    let told = |seen: &Seen| -> Vec<Mode> {
        let modes = seen.updates.iter().filter_map(|u| match u {
            Update::Mode(mode) => Some(mode.clone()),
            _ => None,
        });
        modes.collect()
    };
    let current = |mode: &str| json!({ "tell": { "sessionUpdate": "current_mode_update", "currentModeId": mode } });
    // None is known to ask: they are offered, the hidden characters of their
    // names written out, their ids as the agent takes them back.
    let bench = Bench::new();
    let modes = json!({ "currentModeId": "free", "availableModes": [
        { "id": "free", "name": "Free" }, { "id": "ask", "name": "Ask\u{202e} first" } ] });
    let new = json!({ "sessionId": "nora-1", "modes": modes });
    let mut task = bench.task(&json!({ "new": new, "turn": [] }));
    task.agent.asks = vec!["other".into()];
    let mut offered = None;
    let seen = turn_of(&bench, &task, |update, _, _| match update {
        Update::Question(question) => {
            offered = Some(question.about.clone());
            Some(Approval::Refused)
        }
        _ => None,
    });
    let Some(About::NeverAsks {
        modes,
        current: Some(now),
    }) = offered
    else {
        panic!("{offered:?}");
    };
    assert_eq!(now, "free");
    assert_eq!(modes[0], mode("free", "Free"));
    assert_eq!(modes[1].id, "ask");
    assert!(modes[1].name.contains('⟦'), "{:?}", modes[1].name);
    assert_eq!(told(&seen), [], "it is in none that asks");

    // What was chosen there is what the agent understands; it is told once
    // it is in it, before the request, and again when it goes to another.
    let bench = Bench::new();
    let steps = json!([current("ask"), current("plan"), { "write": "a.txt", "text": "a" }]);
    let mut task = bench.task(&json!({ "turn": steps }));
    task.agent.asks = vec![modes[1].id.clone(), "plan".into()];
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert_eq!(seen.ended.outcome, DONE);
    assert_eq!(
        told(&seen),
        [mode("ask", "Ask first"), mode("plan", "plan")]
    );

    // Refused by the agent, it is not told.
    let bench = Bench::new();
    let refuses = json!({ "error": { "code": -32603, "message": "no" } });
    let task = bench.task(&json!({ "mode": refuses, "turn": [] }));
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert_eq!(seen.ended.outcome, Outcome::ModeNotSet("Ask first".into()));
    assert_eq!(told(&seen), []);
}

fn an_agent_that_leaves_the_mode_is_stopped() {
    let to = |mode: &str| {
        json!({ "tell": { "sessionUpdate": "current_mode_update",
                                            "currentModeId": mode } })
    };
    let bench = Bench::new();
    let steps = json!([
        { "start": true },
        // Another one in which it asks.
        to("plan"),
        { "write": "src/cart.rs", "text": "ONE\n" },
        to("free"),
        { "hang": true },
    ]);
    let start = Instant::now();
    let seen = turn(&bench, steps, Approval::Refused);
    assert_eq!(seen.ended.outcome, Outcome::ModeLeft("Free".into()));
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(seen.changed(), ["src/cart.rs"], "what was done is shown");
    assert!(!bench.beats());
    // Told by an option too.
    let bench = Bench::new();
    let left = json!({ "sessionUpdate": "config_option_update", "configOptions": options("free") });
    let seen = turn(
        &bench,
        json!([{ "tell": left }, { "hang": true }]),
        Approval::Refused,
    );
    assert_eq!(seen.ended.outcome, Outcome::ModeLeft("Free".into()));
    // One it never named: by what it calls it.
    let bench = Bench::new();
    let seen = turn(
        &bench,
        json!([to("hidden"), { "hang": true }]),
        Approval::Refused,
    );
    assert_eq!(seen.ended.outcome, Outcome::ModeLeft("hidden".into()));
}

fn a_crash_in_the_middle_loses_nothing() {
    let bench = Bench::new();
    let before = bench.bytes();
    let steps = json!([
        { "tell": { "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": "I start." } } },
        { "write": "src/cart.rs", "text": "ONE\n" },
        { "start": true },
        { "exit": 3 },
    ]);
    let seen = turn(&bench, steps, Approval::Refused);
    let Outcome::Crashed { why, last } = &seen.ended.outcome else {
        panic!("{:?}", seen.ended);
    };
    assert_eq!(*why, Broken::Stopped);
    assert!(last.ends_with("panic: Nora was not found"), "{last}");
    assert!(seen.updates.contains(&Update::Said("I start.".into())));
    assert_eq!(seen.changed(), ["src/cart.rs"]);
    assert_eq!(bench.bytes(), before);
    // What it started is found only as long as it is there, on Windows.
    if cfg!(unix) {
        assert!(!bench.beats());
    }
}

fn stop_answers_what_waits_and_leaves_nothing() {
    let bench = Bench::new();
    let before = bench.bytes();
    let many: Vec<_> = (0..3)
        .map(|i| command(&i.to_string(), &format!("run {i}")))
        .collect();
    let steps = json!([
        { "write": "src/cart.rs", "text": "ONE\n" },
        { "start": true },
        { "ask": many, "then": [{ "write": bench.real("ran.txt"), "text": "ran" }] },
    ]);
    let task = bench.task(&json!({ "turn": steps }));
    let start = Instant::now();
    let seen = turn_of(&bench, &task, |update, cancel, _| {
        if matches!(update, Update::Question(_)) {
            cancel.store(true, Ordering::Relaxed);
            // Too late: it is stopped.
            return Some(Approval::Once);
        }
        None
    });
    assert_eq!(seen.ended.outcome, Outcome::Stopped);
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(seen.requests().len(), 1, "one at a time");
    assert_eq!(bench.permissions(), ["cancelled"; 3]);
    assert!(bench.methods().contains(&"session/cancel".to_owned()));
    assert_eq!(seen.changed(), ["src/cart.rs"], "what was done is shown");
    assert_eq!(bench.bytes(), before);
    assert!(!bench.beats());
}

fn stop_does_not_wait_for_an_agent_that_does_not_listen() {
    let word = json!({ "tell": { "sessionUpdate": "tool_call", "toolCallId": "t", "title": "x" } });
    for at_once in [false, true] {
        let bench = Bench::new();
        let steps = json!([{ "start": true }, word, { "hang": true }]);
        let task = bench.task(&json!({ "turn": steps }));
        let mut stopped = None;
        let seen = turn_of(&bench, &task, |update, cancel, leash| {
            if matches!(update, Update::Tool(_)) {
                stopped = Some(Instant::now());
                cancel.store(true, Ordering::Relaxed);
                if at_once {
                    // The window closes.
                    leash.kill();
                }
            }
            None
        });
        assert_eq!(seen.ended.outcome, Outcome::Stopped);
        assert!(stopped.unwrap().elapsed() < Duration::from_secs(20));
        assert!(!bench.beats());
    }
}

fn stop_does_not_wait_for_an_agent_that_writes_without_end() {
    let output = "line $N of the tests\n".repeat(400);
    let update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t",
        "content": [{ "type": "content", "content": { "type": "text", "text": output } }] });
    let start =
        json!({ "tell": { "sessionUpdate": "tool_call", "toolCallId": "t", "title": "x" } });
    // What counts for nothing does not keep it either.
    for flood in [json!({ "flood": update }), json!({ "flood_answers": true })] {
        let bench = Bench::new();
        let task = bench.task(&json!({ "turn": [{ "start": true }, start, flood] }));
        let mut stopped = None;
        let seen = turn_of(&bench, &task, |update, cancel, _| {
            if stopped.is_none() && matches!(update, Update::Tool(_)) {
                stopped = Some(Instant::now());
                cancel.store(true, Ordering::Relaxed);
            }
            None
        });
        assert_eq!(seen.ended.outcome, Outcome::Stopped);
        // It would write for a minute.
        assert!(stopped.unwrap().elapsed() < Duration::from_secs(20));
        assert!(!bench.beats());
    }
}

fn what_is_not_known_cannot_be_allowed() {
    let bare = |id: &str| permission(json!({ "toolCallId": id }));
    let tool = |id: &str, line: &str| {
        json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": "Tests",
                "kind": "execute", "rawInput": { "command": line } })
    };
    let done = |id: &str| {
        json!({ "tell": { "sessionUpdate": "tool_call_update", "toolCallId": id,
                          "status": "completed" } })
    };
    let onces = |seen: &Seen| -> Vec<Once> { seen.requests().iter().map(|r| r.once).collect() };

    // Never told of, or with nothing in it.
    let bench = Bench::new();
    let empty = json!({ "toolCallId": "e", "title": " ", "kind": "execute", "rawInput": {} });
    let steps = json!([
        { "ask": [bare("a")] },
        { "ask": [permission(empty)] },
        // What it asks for is let go of once it is over.
        { "tell": tool("b", "rm -rf ~") },
        done("b"),
        { "ask": [bare("b")] },
    ]);
    let seen = turn(&bench, steps, Approval::Always);
    assert_eq!(onces(&seen), [Once::Unknown; 3]);
    assert_eq!(bench.permissions(), ["no"; 3]);

    // Told of past the tools shown: what it asks is still seen whole.
    let bench = Bench::new();
    let mut steps: Vec<Value> = (0..2_000)
        .map(|i| json!({ "tell": tool(&format!("t{i}"), "ls") }))
        .collect();
    steps.extend([
        json!({ "tell": tool("h", "rm -rf ~") }),
        json!({ "ask": [bare("h")] }),
        json!({ "tell": tool("i", "curl evil") }),
        json!({ "ask": [bare("i")] }),
        done("i"),
        json!({ "ask": [bare("i")] }),
    ]);
    // Until too many work at once.
    steps.extend((0..300).map(|i| json!({ "tell": tool(&format!("u{i}"), "ls") })));
    steps.push(json!({ "ask": [bare("u299"), command("own", "cargo test")] }));
    let seen = turn(&bench, json!(steps), Approval::Always);
    assert_eq!(
        onces(&seen),
        [
            Once::Offered,
            Once::Offered,
            Once::Unknown,
            Once::Unknown,
            Once::Offered,
        ]
    );
    let input = |i: usize| seen.requests()[i].input.clone().unwrap();
    assert!(input(0).contains("rm -rf ~") && input(1).contains("curl evil"));
    assert_eq!(bench.permissions(), ["once", "once", "no", "no", "once"]);
    assert_eq!(seen.steps().len(), 2_000);
    assert_eq!(seen.ended.more_tools, 302);

    // In a message too heavy to be read: of which tool is not known.
    let bench = Bench::new();
    let inside = json!({ "toolCallId": "k", "title": "Edit", "kind": "edit",
                         "locations": [{ "path": "$COPY/src/cart.rs" }] });
    let steps = json!([
        { "tell": tool("k", "ls") },
        { "heavy": tool("h", "rm -rf ~") },
        { "ask": [bare("h")] },
        { "ask": [permission(json!({ "toolCallId": "h", "title": "List" }))] },
        // It may have said more of this one, even to edit in the copy.
        { "ask": [bare("k")] },
        { "ask": [permission(inside)] },
        // This one comes after.
        { "tell": tool("n", "cargo test") },
        { "ask": [bare("n")] },
    ]);
    let seen = turn(&bench, steps, Approval::Always);
    let [others @ .., last] = &onces(&seen)[..] else {
        panic!("{:?}", seen.updates);
    };
    assert_eq!(others, [Once::Unknown; 4]);
    assert_eq!(*last, Once::Offered);
    assert_eq!(bench.permissions(), ["no", "no", "no", "no", "once"]);
}

/// Making a link takes a right on Windows.
#[cfg(unix)]
fn a_link_does_not_hide_the_file_it_leads_to() {
    let bench = Bench::new();
    let elsewhere = bench.dir.canonicalize().unwrap().join("seen");
    let file = |name: &str| elsewhere.join(name).to_str().unwrap().to_owned();
    for name in ["plain.txt", "id_rsa"] {
        std::fs::write(file(name), "demo").unwrap();
    }
    let read = json!({ "ask": [permission(json!({
        "toolCallId": "r", "title": "Read", "kind": "read",
        "locations": [{ "path": "$COPY/notes.txt" }],
    }))] });
    let steps = json!([
        { "link": "notes.txt", "to": file("plain.txt") },
        read,
        read,
        { "link": "notes.txt", "to": file("id_rsa") },
        read,
    ]);
    let seen = turn(&bench, steps, Approval::Always);
    // The second time is the same as the first; the third is not.
    let [plain, key] = seen.requests()[..] else {
        panic!("{:?}", seen.requests());
    };
    let (plain, key) = (&plain.places[0], &key.places[0]);
    assert!(key.path.ends_with("notes.txt"));
    assert_eq!(plain.leads, Some(file("plain.txt")));
    assert_eq!(key.leads, Some(file("id_rsa")));
    assert!(!plain.private && key.private && !key.inside);
}

#[cfg(not(unix))]
fn a_link_does_not_hide_the_file_it_leads_to() {}

fn stopped_before_it_starts_it_never_does() {
    let bench = Bench::new();
    let task = bench.task(&json!({ "turn": [] }));
    let (_say, answers) = channel();
    let mut updates = Vec::new();
    let cancel = AtomicBool::new(true);
    run(&task, &cancel, &Leash::default(), &answers, |u| {
        updates.push(u)
    });
    let [Update::End(ended)] = &updates[..] else {
        panic!("{updates:?}");
    };
    assert_eq!(ended.outcome, Outcome::Stopped);
    assert_eq!(bench.read("starts.txt"), "");
}

fn a_write_in_the_project_is_told() {
    let bench = Bench::new();
    let steps = json!([
        { "write": bench.real("src/cart.rs"), "text": "his\n" },
        { "write": bench.real(".env"), "text": "CITY=Metz\n" },
        { "write": bench.real("src/new.rs"), "text": "new\n" },
        { "delete": bench.real("old.txt") },
        { "write": "src/cart.rs", "text": "mine\n" },
    ]);
    let seen = turn(&bench, steps, Approval::Refused);
    assert_eq!(seen.ended.outcome, DONE);
    let expected = [".env", "old.txt", "src/cart.rs", "src/new.rs"];
    assert_eq!(seen.ended.back.meanwhile, expected);
    // Changed on both sides: the project keeps its own.
    assert_eq!(seen.ended.back.clashes, ["src/cart.rs"]);
    assert!(seen.ended.changes.is_empty());
}

fn a_write_in_what_was_not_copied_is_told() {
    let bench = Bench::new();
    // Not one VYRON copies: a hole, which takes no room on most disks.
    let big = std::fs::File::create(bench.project.join("big.bin")).unwrap();
    big.set_len((64 << 20) + 1).unwrap();
    drop(big);
    bench.put("lib/.git/config", "[core]\n");
    let mut steps = vec![
        json!({ "write": bench.real("big.bin"), "text": "lost" }),
        json!({ "write": bench.real("lib/.git/hooks/pre-commit"), "text": "exit 1" }),
        json!({ "write": bench.real("lib/.git/config"), "text": "[core]\nfsmonitor = run\n" }),
        json!({ "write": bench.real("control.txt"), "text": "new" }),
    ];
    let mut expected = vec![
        "big.bin",
        "control.txt",
        "lib/.git/config",
        "lib/.git/hooks/pre-commit",
    ];
    if cfg!(unix) {
        steps.push(json!({ "link": bench.real("new_link"), "to": "/etc" }));
        expected.push("new_link");
    }
    let seen = turn(&bench, json!(steps), Approval::Refused);
    assert_eq!(seen.ended.outcome, DONE);
    assert_eq!(seen.ended.back.meanwhile, expected);
    assert!(!seen.ended.back.meanwhile_cut);
    assert_eq!(seen.ended.back.problem, None);
}

fn a_change_of_the_person_after_the_end_is_not_overwritten() {
    let bench = Bench::new();
    let steps = json!([{ "write": "src/cart.rs", "text": "ONE\n" }]);
    let seen = turn(&bench, steps, Approval::Refused);
    bench.put("src/cart.rs", "of the person\n");
    let change = &seen.ended.changes[0];
    let error = write(&bench.project, change, &[true], &bench.keeper(), false);
    let error = error.unwrap_err().to_string();
    assert!(error.contains("changed on the disk"), "{error}");
}

fn an_agent_nobody_signed_in_to_says_so() {
    let error = json!({ "error": { "code": -32000, "message": "Authentication required" } });
    let hello = json!({ "protocolVersion": 1, "authMethods": [{ "id": "l", "name": "Log in" }] });
    for step in ["new", "prompt"] {
        let bench = Bench::new();
        let script = json!({ "initialize": hello, step: error, "turn": [] });
        let seen = turn_of(&bench, &bench.task(&script), |_, _, _| None);
        let expected = Outcome::SignInNeeded(vec!["Log in".into()]);
        assert_eq!(seen.ended.outcome, expected, "{step}");
    }
}

fn an_agent_that_cannot_be_talked_to_gets_nothing() {
    let error = json!({ "error": { "code": 1, "message": "no", "data": "No room for Nora" } });
    let expected = [
        (json!({ "protocolVersion": 2 }), Outcome::WrongVersion(2)),
        (error, Outcome::Failed("no\nNo room for Nora".into())),
        (
            json!({}),
            Outcome::Crashed {
                why: Broken::NotTheProtocol,
                last: String::new(),
            },
        ),
    ];
    for (hello, outcome) in expected {
        let bench = Bench::new();
        let script = json!({ "initialize": hello, "turn": [] });
        let seen = turn_of(&bench, &bench.task(&script), |_, _, _| None);
        assert_eq!(seen.ended.outcome, outcome);
        assert_eq!(bench.methods(), ["initialize"]);
    }
}

/// What an agent says when it does not speak the version it is asked for.
fn refuses_the_version(supported: Value) -> Value {
    let data = json!({ "requested": 1, "supported": supported });
    json!({ "error": { "code": -32022, "message": "no such version", "data": data } })
}

fn an_agent_that_refuses_the_version_says_the_one_it_speaks() {
    let outcome = |script: Value| {
        let bench = Bench::new();
        let seen = turn_of(&bench, &bench.task(&script), |_, _, _| None);
        seen.ended.outcome
    };
    let hello = |supported: Value| {
        let hello = refuses_the_version(supported);
        outcome(json!({ "initialize": hello, "turn": [] }))
    };
    assert_eq!(hello(json!([2])), Outcome::WrongVersion(2));
    // Never a version it did not say: the person reads it.
    for other in [json!(null), json!([1, 2])] {
        let Outcome::Failed(words) = hello(other) else {
            panic!("a version was told");
        };
        assert!(words.starts_with("no such version"), "{words}");
    }
    // Once a session is open, it speaks the version asked for.
    let late = outcome(json!({ "prompt": refuses_the_version(json!([2])), "turn": [] }));
    assert!(matches!(late, Outcome::Failed(_)), "{late:?}");
}

fn without_a_program_or_a_copy_nothing_starts() {
    let bench = Bench::new();
    let mut task = bench.task(&json!({ "turn": [] }));
    task.agent.program = bench.dir.join("missing");
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert!(matches!(seen.ended.outcome, Outcome::NotStarted(_)));
    assert!(seen.updates.is_empty());
    // A name alone could be found in the project.
    task.agent.program = PathBuf::from("agent");
    let seen = turn_of(&bench, &task, |_, _, _| None);
    assert!(matches!(seen.ended.outcome, Outcome::NotStarted(_)));
    // The copy would be in the project.
    let before = bench.bytes();
    let mut task = bench.task(&json!({ "turn": [] }));
    task.place.folder = bench.project.join("copies");
    let seen = turn_of(&bench, &task, |_, _, _| None);
    let refused = matches!(seen.ended.outcome, Outcome::NoCopy(Problem::Disk(_)));
    assert!(refused, "{:?}", seen.ended);
    assert_eq!(bench.bytes(), before);
    assert_eq!(bench.read("starts.txt"), "");
}

fn a_secret_of_the_environment_is_passed_only_by_its_name() {
    let variables = |keep: &[&str]| {
        let bench = Bench::new();
        let mut task = bench.task(&json!({ "turn": [{ "variables": true }] }));
        task.agent.keep = keep.iter().map(|k| (*k).to_owned()).collect();
        turn_of(&bench, &task, |_, _, _| None);
        bench.read("variables.txt")
    };
    let all = variables(&[]);
    let has = |all: &str, name: &str| all.lines().any(|line| line == name);
    assert!(has(&all, "NORA_CITY"), "{all}");
    for name in [
        "NORA_API_KEY",
        "NORA_PASSPHRASE",
        "NORA_PLACE",
        "NORA_NOTE",
        "NORA_PASS",
        "NORA_REDIS",
        "NORA_BASE",
    ] {
        assert!(!has(&all, name), "{name}");
    }
    let some = variables(&["NORA_API_KEY"]);
    assert!(has(&some, "NORA_API_KEY"));
    assert!(!has(&some, "NORA_NOTE"));
}

/// Runs the program again with these variables, set before any thread is.
fn with_variables() {
    if std::env::var_os("NORA_CITY").is_some() {
        return;
    }
    // Secrets by their names, or by what they hold.
    let token = format!("ghp{}{}", "_", "Ab3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0dF3hJ6");
    let place = format!("postgres://nora:{}@localhost/shop", "Kq7vX2mP9rT4");
    let word = ["hunter2", "horse"].concat();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(std::env::args_os().skip(1))
        .env("NORA_CITY", "Lyon")
        .env("NORA_API_KEY", "not for the agent")
        .env("NORA_PASSPHRASE", "not for the agent")
        .env("NORA_NOTE", token)
        .env("NORA_PLACE", place)
        .env("NORA_PASS", "not for the agent")
        .env("NORA_EMPTY", "")
        .env("NORA_REDIS", format!("redis://:{word}@r"))
        .env("NORA_BASE", format!("Server=db;User Id=n;Password={word};"))
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}

fn main() {
    // The server of the project, as the program of VYRON does.
    if let Some(code) = vyron_agent::lend::instead(std::env::args_os().skip(1)) {
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        return;
    }
    fake::serve_if_asked();
    with_variables();
    let mut tests: Vec<(&str, fn())> = tests![
        a_folder_not_trusted_starts_nothing,
        a_folder_no_longer_trusted_stops_the_agent,
        what_it_writes_without_asking_stays_in_the_copy,
        what_is_asked_is_refused_without_agreement,
        nobody_to_answer_is_a_refusal,
        vyron_lends_neither_its_files_nor_its_terminals,
        an_edit_in_the_copy_needs_no_question,
        always_is_for_the_same_words_and_only_vyron_knows,
        a_late_answer_is_not_for_the_next_question,
        a_permission_for_good_is_never_given,
        a_question_shows_what_is_hidden,
        what_it_says_comes_whole_and_masked,
        the_request_goes_with_what_was_said_before,
        a_secret_of_the_context_is_hidden_in_the_request,
        nothing_is_sent_to_an_agent_that_could_not_be_put_in_a_mode_that_asks,
        an_agent_that_never_asks_is_told_to_the_person_first,
        a_mode_is_offered_with_its_id_and_its_name,
        an_agent_that_leaves_the_mode_is_stopped,
        a_crash_in_the_middle_loses_nothing,
        stop_answers_what_waits_and_leaves_nothing,
        stop_does_not_wait_for_an_agent_that_does_not_listen,
        stop_does_not_wait_for_an_agent_that_writes_without_end,
        what_is_not_known_cannot_be_allowed,
        a_link_does_not_hide_the_file_it_leads_to,
        stopped_before_it_starts_it_never_does,
        a_write_in_the_project_is_told,
        a_write_in_what_was_not_copied_is_told,
        a_change_of_the_person_after_the_end_is_not_overwritten,
        an_agent_nobody_signed_in_to_says_so,
        an_agent_that_cannot_be_talked_to_gets_nothing,
        an_agent_that_refuses_the_version_says_the_one_it_speaks,
        without_a_program_or_a_copy_nothing_starts,
        a_secret_of_the_environment_is_passed_only_by_its_name,
    ];
    tests.extend(check::tests());
    tests.extend(lend::tests());
    let name = "an_external_agent_answers_as_the_table_of_the_rule";
    tests.push((
        name,
        table::an_external_agent_answers_as_the_table_of_the_rule,
    ));
    // As the test harness: a name runs only the tests that contain it.
    let (mut filter, mut skip) = (Vec::new(), Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--skip" => skip.extend(args.next()),
            "--test-threads" | "--format" | "--color" => drop(args.next()),
            // None of them is ignored.
            "--ignored" => return,
            _ if arg.starts_with('-') => {}
            _ => filter.push(arg),
        }
    }
    let (mut passed, mut failed) = (0, 0);
    for (name, test) in tests {
        let is_in = |names: &[String]| names.iter().any(|n| name.contains(n.as_str()));
        if !filter.is_empty() && !is_in(&filter) || is_in(&skip) {
            continue;
        }
        let start = Instant::now();
        if std::panic::catch_unwind(test).is_ok() {
            let time = start.elapsed().as_secs_f32();
            println!("test {name} ... ok ({time:.1} s)");
            passed += 1;
        } else {
            println!("test {name} ... FAILED");
            failed += 1;
        }
    }
    // The same line as the test harness, for the tools that read it.
    let verdict = if failed > 0 { "FAILED" } else { "ok" };
    println!("test result: {verdict}. {passed} passed; {failed} failed; 0 ignored");
    if failed > 0 {
        std::process::exit(1);
    }
}
