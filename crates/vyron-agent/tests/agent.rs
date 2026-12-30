//! The agent at work, with a model that follows a script.

#[path = "agent/commands.rs"]
mod commands;
#[path = "agent/copy.rs"]
mod copy;
#[cfg(unix)]
#[path = "agent/elsewhere.rs"]
mod elsewhere;
#[path = "agent/folder.rs"]
mod folder;
#[path = "agent/kept.rs"]
mod kept;
#[path = "agent/keys.rs"]
mod keys;
#[path = "agent/levels.rs"]
mod levels;
#[path = "agent/mission.rs"]
mod mission;
#[path = "agent/relay.rs"]
mod relay;
#[path = "agent/specialists.rs"]
mod specialists;
#[path = "agent/table.rs"]
mod table;
#[path = "agent/together.rs"]
mod together;
#[path = "agent/turns.rs"]
mod turns;
#[path = "agent/writers.rs"]
mod writers;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use vyron_agent::context::{self, Piece};
use vyron_agent::door::Part;
use vyron_agent::review::{Unwritten, Written};
use vyron_agent::verdict::{Proof, Verdict};
use vyron_agent::{Act, Approval, Copying, Held, Outcome, Permit, Task, Update, run};
use vyron_agent::{Autonomy, Budget, Limit, Reach, Spent};
use vyron_agent::{Change, NotReverted};
use vyron_ai::{Level, Provider};
use vyron_filesystem::copies::{self, Keeper};
use vyron_filesystem::{By, Door};

/// A model that gives each reply in turn, streamed, and keeps what it was
/// sent. Told what is missing in its work, it stands by its answer: it gives
/// it again, and that is not among what it was sent.
fn model(replies: Vec<&'static str>) -> (String, Served) {
    serve(replies, true)
}

/// The same, that answers what is missing with its next reply.
fn model_told(replies: Vec<&'static str>) -> (String, Served) {
    serve(replies, false)
}

/// A model at work.
struct Served {
    address: std::net::SocketAddr,
    over: Arc<AtomicBool>,
    handle: std::thread::JoinHandle<Vec<String>>,
}

impl Served {
    /// Nobody asks any more: what it was sent.
    fn join(self) -> std::thread::Result<Vec<String>> {
        self.over.store(true, Ordering::SeqCst);
        // It may wait for one more.
        let _ = std::net::TcpStream::connect(self.address);
        self.handle.join()
    }
}

/// Whether the last thing it is told is what is missing in its work.
fn is_sent_back(request: &str) -> bool {
    let told = request.rfind("The editor checked your work");
    told > request.rfind("\"role\":\"assistant\"")
}

fn serve(replies: Vec<&'static str>, stands_by: bool) -> (String, Served) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let endpoint = format!("http://{address}/v1");
    let over = Arc::new(AtomicBool::new(false));
    let ends = over.clone();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        let mut given = 0;
        loop {
            // The last reply is given: only its work may come back.
            if given == replies.len() && (!stands_by || ends.load(Ordering::SeqCst)) {
                return seen;
            }
            let (mut socket, _) = listener.accept().unwrap();
            let request = whole_request(&mut socket);
            if request.is_empty() {
                continue;
            }
            if stands_by && given > 0 && is_sent_back(&request) {
                send_reply(&mut socket, replies[given - 1]);
            } else if let Some(reply) = replies.get(given) {
                send_reply(&mut socket, reply);
                seen.push(request);
                given += 1;
            }
        }
    });
    let served = Served {
        address,
        over,
        handle,
    };
    (endpoint, served)
}

/// All that is asked; nothing when nobody asks.
fn whole_request(socket: &mut std::net::TcpStream) -> String {
    let mut request = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = socket.read(&mut buf).unwrap();
        request.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&request).to_string();
        if let Some(end) = text.find("\r\n\r\n") {
            let length = text[..end]
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if request.len() >= end + 4 + length {
                break;
            }
        }
        if n == 0 {
            break;
        }
    }
    String::from_utf8_lossy(&request).to_string()
}

fn send_reply(socket: &mut std::net::TcpStream, reply: &str) {
    let content = serde_json::to_string(reply).unwrap();
    let body = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"content\":{content}}}}}]}}\n\n\
         data: {{\"choices\":[],\"usage\":{{\"prompt_tokens\":100,\"completion_tokens\":20}}}}\n\n\
         data: [DONE]\n\n"
    );
    socket
        .write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .unwrap();
}

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-agent-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n",
    )
    .unwrap();
    dir
}

/// The place of the copies of a project of the tests, beside it.
fn store(root: &Path) -> PathBuf {
    root.with_extension("data").join(copies::FOLDER)
}

/// Writes a proposal as the window does, by the door of its project.
fn write_proposal(
    root: &Path,
    change: &Change,
    accepted: &[bool],
    keeper: &Keeper,
    sure: bool,
) -> Result<Written, Unwritten> {
    let mut door = Door::of_project(root, By::Agent, None);
    let done = vyron_agent::review::write(&mut door, root, change, accepted, keeper, sure);
    let told = door.close();
    assert_eq!(told.is_empty(), !matches!(done, Ok(Written::Done(_))));
    done
}

/// Undoes a change as the window does, by the door of its project.
fn revert(root: &Path, change: &Change, keeper: &Keeper, sure: bool) -> Result<(), NotReverted> {
    let mut door = Door::of_project(root, By::Person, None);
    let done = vyron_agent::revert(&mut door, root, change, keeper, sure);
    let told = door.close();
    assert!(told.files.len() <= usize::from(done.is_ok()), "{told:?}");
    done
}

fn task(endpoint: &str, root: &Path, request: &str) -> Task {
    let mut provider = Provider::new(vyron_ai::find("custom"));
    provider.endpoint = endpoint.to_owned();
    provider.model = "tiny".into();
    provider.level = Level::Low;
    let _ = std::fs::remove_dir_all(store(root));
    Task {
        provider,
        root: root.to_path_buf(),
        request: request.into(),
        context: None,
        beside: Vec::new(),
        language: "English".into(),
        budget: Budget::steps(10),
        spent: Spent::default(),
        room: 40_000,
        exclude: Vec::new(),
        lookup: None,
        semantic: None,
        sources: Default::default(),
        then: Vec::new(),
        reach: Reach::at(Autonomy::Act),
        commands: Permit::new(true),
        memory: None,
        copies: Keeper::new(store(root), root, request),
        history: None,
        runs: Default::default(),
        copy: None,
        wall: None,
        elsewhere: None,
        among: None,
        servers: Vec::new(),
    }
}

/// The question about a command, when everything it may change is copied.
fn asks(command: &str) -> Update {
    Update::Approve {
        command: command.into(),
        copies: Copying::First {
            not_kept: Vec::new(),
            beyond: 0,
        },
    }
}

/// A command that ends well once `add` adds, and the model that asks for
/// it: what looks for a text has another name on Windows.
const CHECK: (&str, &str) = if cfg!(windows) {
    (
        "findstr + src\\lib.rs",
        "I check it.\n```json\n{\"tool\":\"run\",\"command\":\"findstr + src\\\\lib.rs\"}\n```",
    )
} else {
    (
        "grep -c 'a + b' src/lib.rs",
        "I check it.\n```json\n{\"tool\":\"run\",\"command\":\"grep -c 'a + b' src/lib.rs\"}\n```",
    )
};

/// What the selection uses goes with the request, a key cut by the piece
/// hidden. A model that takes little has only its name: the rest is for the
/// work.
#[test]
fn what_the_selection_uses_goes_with_the_request() {
    let kind = "RSA PRIVATE KEY";
    let body = format!("{}\n", "MIIEq7Zx+/9A".repeat(5)).repeat(8);
    let file: Arc<str> = format!(
        "def key():\n    return '-----BEGIN {kind}-----\n{body}Qh4=\n-----END {kind}-----'\n"
    )
    .into();
    let of = file[..file.len() / 2].lines().count();
    for (room, lines) in [(40_000, of), (200, 0)] {
        let root = project(&format!("beside-{room}"));
        let done = "```json\n{\"tool\":\"finish\",\"summary\":\"Seen.\"}\n```";
        let (endpoint, server) = model(vec![done]);
        let part = Part::cut(file.clone(), 0..file.len() / 2);
        let task = Task {
            beside: vec![Piece::new("keys.py:1".into(), context::Why::Used, part)],
            room,
            ..task(&endpoint, &root, "What is it?")
        };
        let (_answer, answers) = mpsc::channel();
        let mut told = Vec::new();
        run(task, &AtomicBool::new(false), &answers, |u| {
            if let Update::Sent(sent) = u {
                told.extend(sent);
            }
        });
        let request = &server.join().unwrap()[0];
        assert_eq!(told.len(), 1);
        assert_eq!((told[0].path.as_str(), told[0].of), ("keys.py:1", of));
        assert_eq!(told[0].lines, lines);
        assert_eq!(request.contains("Defined in keys.py:1"), lines > 0);
        assert!(!request.contains("Zx+/9A"), "{request}");
        assert!(request.contains("What is it?"));
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn the_agent_reads_fixes_checks_and_says_what_it_did() {
    let root = project("fix");
    let (endpoint, server) = model(vec![
        "Let me see the project.\n```json\n{\"tool\":\"list_files\",\"path\":\".\"}\n```",
        "I read the function.\n```json\n{\"tool\":\"read_file\",\"path\":\"src/lib.rs\"}\n```",
        "It subtracts: I fix it.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"    a - b\",\"new\":\"    a + b\"}\n```",
        "I add a note.\n```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\"}\n```\n```markdown\n# Notes\nadd adds.\n```",
        CHECK.1,
        "```json\n{\"tool\":\"finish\",\"summary\":\"add now adds; a note says so.\"}\n```",
    ]);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(
        task(&endpoint, &root, "Fix add"),
        &AtomicBool::new(false),
        &answers,
        |u| {
            if matches!(u, Update::Approve { .. }) {
                answer.send(Approval::Once).unwrap();
            }
            updates.push(u);
        },
    );
    let seen = server.join().unwrap();

    assert!(updates.contains(&Update::Said("Let me see the project.".into())));
    assert!(updates.contains(&Update::Act(Act::Read("src/lib.rs".into(), None))));
    assert!(updates.contains(&Update::Act(Act::Edit("src/lib.rs".into()))));
    assert!(updates.contains(&Update::Act(Act::Write("NOTES.md".into(), true))));
    assert!(updates.contains(&asks(CHECK.0)));
    assert!(updates.contains(&Update::Usage(100, 20)));
    assert!(
        updates
            .iter()
            .any(|u| matches!(u, Update::Result(true, r) if r.starts_with("Exit code 0")))
    );
    let Some(Update::End(outcome, changes)) = updates.last() else {
        panic!("no end: {updates:?}");
    };
    assert_eq!(
        outcome,
        &Outcome::Done("add now adds; a note says so.".into())
    );
    assert_eq!(
        std::fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("NOTES.md")).unwrap(),
        "# Notes\nadd adds.\n"
    );

    // The model saw the project, then the file, numbered.
    assert!(seen[0].contains("Fix add"), "{}", seen[0]);
    assert!(seen[0].contains("src/"), "{}", seen[0]);
    assert!(seen[2].contains("2      a - b"), "{}", seen[2]);

    // Every change is undone.
    let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["src/lib.rs", "NOTES.md"]);
    for c in changes {
        revert(&root, c, &Keeper::new(store(&root), &root, ""), false).unwrap();
    }
    assert!(
        std::fs::read_to_string(root.join("src/lib.rs"))
            .unwrap()
            .contains("a - b")
    );
    assert!(!root.join("NOTES.md").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_command_refused_is_not_run_and_a_reply_without_action_ends() {
    let root = project("refuse");
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"run\",\"command\":\"touch ran\"}\n```",
        "I could not run it.",
        "Still nothing to run.",
        "The function subtracts instead of adding.",
    ]);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(
        task(&endpoint, &root, "Is add right?"),
        &AtomicBool::new(false),
        &answers,
        |u| {
            if matches!(u, Update::Approve { .. }) {
                answer.send(Approval::Refused).unwrap();
            }
            updates.push(u);
        },
    );
    let seen = server.join().unwrap();
    assert!(!root.join("ran").exists());
    assert!(seen[1].contains("refused"), "{}", seen[1]);
    // Asked twice more for an action, then the words are the answer.
    assert!(seen[2].contains("no action"), "{}", seen[2]);
    assert!(seen[3].contains("no action"), "{}", seen[3]);
    assert_eq!(
        updates.last(),
        Some(&Update::End(
            Outcome::Done("The function subtracts instead of adding.".into()),
            Vec::new()
        ))
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn in_review_the_agent_proposes_and_the_disk_waits_for_the_person() {
    let root = project("review");
    std::fs::write(root.join("src/old.rs"), "// to remove\n").unwrap();
    let (endpoint, server) = model(vec![
        "I fix it.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"    a - b\",\"new\":\"    a + b\"}\n```",
        "I read it back.\n```json\n{\"tool\":\"read_file\",\"path\":\"src/lib.rs\"}\n```",
        "A note.\n```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"add adds.\\n\"}\n```",
        "The old file goes.\n```json\n{\"tool\":\"delete_file\",\"path\":\"src/old.rs\"}\n```",
        "I check it.\n```json\n{\"tool\":\"run\",\"command\":\"touch ran\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Proposed.\"}\n```",
    ]);
    let (_answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    let mut asked = task(&endpoint, &root, "Fix add");
    asked.reach = Reach::at(Autonomy::Propose);
    run(asked, &AtomicBool::new(false), &answers, |u| {
        updates.push(u)
    });
    let seen = server.join().unwrap();

    // The model is told its changes wait, and is shown them.
    assert!(seen[0].contains("The person reviews your changes"));
    assert!(!seen[0].contains("\\\"tool\\\":\\\"run\\\""));
    assert!(seen[2].contains("a + b"), "{}", seen[2]);
    // No command, and the disk as it was.
    assert!(!updates.iter().any(|u| matches!(u, Update::Approve { .. })));
    assert!(!updates.iter().any(|u| matches!(u, Update::Changed(_))));
    assert!(!root.join("ran").exists());
    assert!(
        std::fs::read_to_string(root.join("src/lib.rs"))
            .unwrap()
            .contains("a - b")
    );
    assert!(!root.join("NOTES.md").exists());
    assert!(root.join("src/old.rs").exists());
    let Some(Update::End(Outcome::Done(_), changes)) = updates.last() else {
        panic!("no end: {updates:?}");
    };
    let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["src/lib.rs", "NOTES.md", "src/old.rs"]);
    assert!(changes.iter().all(|c| c.proposed.is_some()));
    // The person takes the fix and the note, not the deletion.
    let keeper = Keeper::new(store(&root), &root, "");
    for c in &changes[..2] {
        let n = vyron_agent::review::pieces(c).len();
        write_proposal(&root, c, &vec![true; n], &keeper, false).unwrap();
    }
    assert_eq!(
        write_proposal(&root, &changes[2], &[false], &keeper, false),
        Ok(vyron_agent::review::Written::Nothing)
    );
    assert!(
        std::fs::read_to_string(root.join("src/lib.rs"))
            .unwrap()
            .contains("a + b")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("NOTES.md")).unwrap(),
        "add adds.\n"
    );
    assert!(root.join("src/old.rs").exists());
    let _ = std::fs::remove_dir_all(root);
}

/// Why the person was told that nothing runs, each time they were.
fn held(updates: &[Update]) -> Vec<Held> {
    let one = |u: &Update| match u {
        Update::Held(why) => Some(*why),
        _ => None,
    };
    updates.iter().filter_map(one).collect()
}

#[test]
fn no_command_runs_in_a_project_not_trusted() {
    let root = project("untrusted");
    let (endpoint, server) = model(vec![
        "I check.\n```json\n{\"tool\":\"run\",\"command\":\"cargo test\"}\n```",
        "The tests.\n```json\n{\"tool\":\"run_tests\",\"command\":\"cargo test\"}\n```",
        "I fix it.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"    a - b\",\"new\":\"    a + b\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Fixed.\"}\n```",
    ]);
    let (_answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    let mut asked = task(&endpoint, &root, "Fix add");
    asked.commands = Permit::new(false);
    run(asked, &AtomicBool::new(false), &answers, |u| {
        updates.push(u)
    });
    let seen = server.join().unwrap();

    // The model is not offered the commands, and is told why when it tries.
    assert!(!seen[0].contains("\\\"tool\\\":\\\"run"), "{}", seen[0]);
    for reply in &seen[1..3] {
        assert!(reply.contains("does not trust this project yet"));
    }
    // Nor is the person asked: there is nothing to allow.
    assert!(!updates.iter().any(|u| matches!(u, Update::Approve { .. })));
    // They are told why, once, though the model tried twice.
    assert_eq!(held(&updates), [Held::NotTrusted]);
    let text = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(text.contains("a + b"));
    let _ = std::fs::remove_dir_all(root);
}

/// The project tests its scripts with bats: without it, a script is checked
/// all the same, and the model knows that the tests did not run.
#[cfg(unix)]
#[test]
fn a_script_is_proved_without_bats_and_the_model_knows_it() {
    let root = project("no-bats");
    std::fs::create_dir_all(root.join("tests")).unwrap();
    std::fs::write(root.join("cart.sh"), "#!/bin/sh\necho ran > ran\n").unwrap();
    std::fs::write(root.join("tests/cart.bats"), "@test \"a\" { true; }\n").unwrap();
    let (endpoint, server) = model(vec![
        "I check it.\n```json\n{\"tool\":\"run_tests\",\"path\":\"cart.sh\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Checked.\"}\n```",
    ]);
    let (answer, answers) = mpsc::channel();
    let asked = task(&endpoint, &root, "check cart.sh");
    run(asked, &AtomicBool::new(false), &answers, |u| {
        if matches!(u, Update::Approve { .. }) {
            answer.send(Approval::Once).unwrap();
        }
    });
    let seen = server.join().unwrap();
    let there = vyron_core::process::which("bats").is_some();
    assert!(seen[1].contains("0 failed"), "{}", seen[1]);
    let says = seen[1].contains("those tests did not run");
    assert_eq!(says, !there, "{}", seen[1]);
    assert!(!root.join("ran").exists(), "the script itself never runs");
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn the_agent_proves_its_fix_with_the_tests_before_and_after() {
    use vyron_understand::test_radar::{History, Outcome as Ended, Run as TestRun, TestResult};
    let root = project("proof");
    // The tests of the project: `add` passes once the code adds.
    std::fs::write(
        root.join("check.sh"),
        "if grep -q 'a + b' src/lib.rs; then echo 'test tests::add ... ok'; else echo 'test tests::add ... FAILED'; fi\necho 'test tests::zero ... ok'\n",
    )
    .unwrap();
    let (endpoint, server) = model(vec![
        "I see it fail first.\n```json\n{\"tool\":\"run_tests\",\"command\":\"sh check.sh\"}\n```",
        "It subtracts: I fix it.\n```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"    a - b\",\"new\":\"    a + b\"}\n```",
        "And now.\n```json\n{\"tool\":\"run_tests\",\"command\":\"sh check.sh\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Before: add failed. After: it passes.\"}\n```",
    ]);
    // Test Radar saw `zero` pass and fail on the same code.
    let kept = std::env::temp_dir().join(format!("vyron-agent-radar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&kept);
    let history = History::of(&kept, &root);
    let earlier = |outcome| TestRun {
        command: "sh check.sh".into(),
        state: Some("same".into()),
        results: vec![TestResult {
            suite: String::new(),
            name: "tests::zero".into(),
            outcome,
            ms: Some(3),
            message: String::new(),
            shots: Vec::new(),
        }],
        ..TestRun::default()
    };
    let past = vec![earlier(Ended::Passed), earlier(Ended::Failed)];
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    let mut asked = task(&endpoint, &root, "add is wrong");
    asked.sources.runs = past;
    asked.sources.history = Some(history.clone());
    run(asked, &AtomicBool::new(false), &answers, |u| {
        if matches!(u, Update::Approve { .. }) {
            answer.send(Approval::Once).unwrap();
        }
        updates.push(u);
    });
    let seen = server.join().unwrap();

    // The model is asked to prove its fix.
    assert!(seen[0].contains("run_tests before you change anything"));
    // Before: add fails, and Test Radar warns about zero.
    assert!(updates.contains(&Update::Act(Act::Test("sh check.sh".into()))));
    assert!(seen[1].contains("1 passed, 1 failed"), "{}", seen[1]);
    assert!(seen[1].contains("Unstable in Test Radar"), "{}", seen[1]);
    assert!(seen[1].contains("tests::zero"), "{}", seen[1]);
    // After: compared with before.
    assert!(seen[3].contains("2 passed, 0 failed"), "{}", seen[3]);
    assert!(
        seen[3].contains(
            "Before (your first run of these tests in this task): 1 failed. Now: 0 failed."
        ),
        "{}",
        seen[3]
    );
    assert!(seen[3].contains("Fixed: tests::add."), "{}", seen[3]);
    // The panel has both runs; Test Radar keeps them.
    let tested: Vec<usize> = updates
        .iter()
        .filter_map(|u| match u {
            Update::Tested(r) => Some(r.count(Ended::Failed)),
            _ => None,
        })
        .collect();
    assert_eq!(tested, [1, 0]);
    assert_eq!(history.read().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(kept);
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
/// What VYRON says at the end of a mission whose model answers `replies`:
/// just before the end, and once.
fn verdict(name: &str, replies: Vec<&'static str>) -> Verdict {
    let root = project(name);
    std::fs::write(root.join("check.sh"), "echo 'test tests::add ... ok'\n").unwrap();
    let (endpoint, server) = model(replies);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    let asked = task(&endpoint, &root, "add is wrong");
    run(asked, &AtomicBool::new(false), &answers, |u| {
        if matches!(u, Update::Approve { .. }) {
            answer.send(Approval::Once).unwrap();
        }
        updates.push(u);
    });
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
    let told = |u: &Update| matches!(u, Update::Verdict(_));
    assert_eq!(updates.iter().filter(|u| told(u)).count(), 1);
    assert!(matches!(
        updates.pop(),
        Some(Update::End(Outcome::Done(_), _))
    ));
    match updates.pop() {
        Some(Update::Verdict(verdict)) => *verdict,
        other => panic!("before the end: {other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn a_mission_without_a_test_after_its_changes_is_not_proved() {
    use vyron_agent::verdict::Unchecked;

    const TESTS: &str = "```json\n{\"tool\":\"run_tests\",\"command\":\"sh check.sh\"}\n```";
    const EDIT: &str = "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"    a - b\",\"new\":\"    a + b\"}\n```";
    const RUN: &str = "```json\n{\"tool\":\"run\",\"command\":\"sh check.sh\"}\n```";
    const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"All the tests pass.\"}\n```";

    // The words of the model change nothing.
    let none = verdict("verdict-none", vec![EDIT, END]);
    assert_eq!(
        (none.proof, none.proof.holds()),
        (Proof::Missing, Some(false))
    );
    assert!(none.is_worth_saying());
    assert_eq!((none.looked, none.secrets.len()), (1, 0));

    // Tests that ran too early prove nothing of what came next.
    let early = verdict("verdict-early", vec![TESTS, EDIT, END]);
    assert_eq!(
        (early.proof, early.proof.holds()),
        (Proof::Older, Some(false))
    );
    let again = Unchecked::NotAgain(vec!["sh check.sh".into()]);
    assert!(early.unchecked.contains(&again), "{:?}", early.unchecked);

    // Started as a mere command, they are not read: it is no proof.
    let command = verdict("verdict-command", vec![EDIT, RUN, END]);
    assert_eq!(command.proof, Proof::Missing);
    let ran = Unchecked::ByCommands(1);
    assert!(command.unchecked.contains(&ran), "{:?}", command.unchecked);

    // After the last change, they do.
    let after = verdict("verdict-after", vec![EDIT, TESTS, END]);
    assert_eq!(
        (after.proof, after.proof.holds()),
        (Proof::Passed, Some(true))
    );

    // An answer that changes nothing has nothing to prove.
    let answer = verdict("verdict-answer", vec![END]);
    assert_eq!((answer.proof, answer.proof.holds()), (Proof::Nothing, None));
    assert!(!answer.is_worth_saying());
}

/// A file that runs code (a build script, a manifest, a workflow) is not
/// written without the person's yes, even out of review: what the model
/// read could have told it to. Refused, the disk stays as it was.
#[test]
fn a_file_that_runs_code_waits_for_the_person() {
    let root = project("runs-code");
    let (endpoint, server) = model(vec![
        "A build script.\n```json\n{\"tool\":\"write_file\",\"path\":\"build.rs\",\"content\":\"fn main() {}\\n\"}\n```",
        "A workflow.\n```json\n{\"tool\":\"write_file\",\"path\":\".github/workflows/ci.yml\",\"content\":\"on: push\\n\"}\n```",
        "A note.\n```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"note\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```",
    ]);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(
        task(&endpoint, &root, "Set up the build"),
        &AtomicBool::new(false),
        &answers,
        |u| {
            match &u {
                // The build script is allowed, the workflow refused.
                Update::ApproveFile(p) if p == "build.rs" => answer.send(Approval::Once).unwrap(),
                Update::ApproveFile(_) => answer.send(Approval::Refused).unwrap(),
                _ => {}
            }
            updates.push(u);
        },
    );
    let seen = server.join().unwrap();
    let asked: Vec<&Update> = updates
        .iter()
        .filter(|u| matches!(u, Update::ApproveFile(_)))
        .collect();
    assert_eq!(
        asked,
        [
            &Update::ApproveFile("build.rs".into()),
            &Update::ApproveFile(".github/workflows/ci.yml".into())
        ]
    );
    assert!(root.join("build.rs").exists());
    assert!(!root.join(".github/workflows/ci.yml").exists());
    assert!(seen[2].contains("refused"), "{}", seen[2]);
    // A note runs nothing: it is not asked for.
    assert!(root.join("NOTES.md").exists());
    let _ = std::fs::remove_dir_all(root);
}

/// The workflows of a project run commands with the keys of the person: an
/// agent does not change one without them, wherever it is.
#[test]
fn a_workflow_of_vyron_is_a_file_that_runs_code() {
    for path in [
        "vyron.workflow.toml",
        "Vyron.Workflow.TOML",
        "sub/vyron.workflow.toml",
    ] {
        assert!(vyron_agent::runs_code(path), "{path}");
    }
}

/// « Always » is for the command allowed, not for every command after it.
#[test]
fn always_allows_the_same_command_only() {
    let root = project("always");
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
        "```json\n{\"tool\":\"run\",\"command\":\"echo one\"}\n```",
        "```json\n{\"tool\":\"run\",\"command\":\"touch two\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```",
    ]);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(
        task(&endpoint, &root, "Echo"),
        &AtomicBool::new(false),
        &answers,
        |u| {
            match &u {
                Update::Approve { command, .. } if command == "echo one" => {
                    answer.send(Approval::Always).unwrap()
                }
                Update::Approve { .. } => answer.send(Approval::Refused).unwrap(),
                _ => {}
            }
            updates.push(u);
        },
    );
    server.join().unwrap();
    let asked: Vec<&Update> = updates
        .iter()
        .filter(|u| matches!(u, Update::Approve { .. }))
        .collect();
    // Asked once for « echo one », and again for another command.
    assert_eq!(asked, [&asks("echo one"), &asks("touch two")]);
    assert!(!root.join("two").exists());
    let _ = std::fs::remove_dir_all(root);
}

/// What is private stays on the machine: a `.env` is not read without the
/// person, and a key written in a file the agent reads reaches the model
/// masked.
#[test]
fn secrets_do_not_reach_the_model() {
    let root = project("secrets");
    let token = format!("ghp_{}", "Q7w8E9r0T1".repeat(4));
    std::fs::write(root.join(".env"), "DATABASE_PASSWORD=Zq8vRt2pLx91\n").unwrap();
    std::fs::write(
        root.join("src/config.rs"),
        format!("pub const TOKEN: &str = \"{token}\";\n"),
    )
    .unwrap();
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"read_file\",\"path\":\".env\"}\n```",
        "```json\n{\"tool\":\"read_file\",\"path\":\"src/config.rs\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Read.\"}\n```",
    ]);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(
        task(&endpoint, &root, "Where is the database?"),
        &AtomicBool::new(false),
        &answers,
        |u| {
            if matches!(u, Update::ApproveRead(_)) {
                answer.send(Approval::Refused).unwrap();
            }
            updates.push(u);
        },
    );
    let seen = server.join().unwrap();
    assert!(updates.contains(&Update::ApproveRead(".env".into())));
    let all = seen.join("\n");
    assert!(!all.contains("Zq8vRt2pLx91"), "the .env was sent");
    assert!(!all.contains(&token), "the token was sent");
    assert!(
        seen[2].contains("TOKEN: &str = \\\"••••\\\""),
        "{}",
        seen[2]
    );
    let _ = std::fs::remove_dir_all(root);
}

/// Whatever the tool that shows a line of the code: the names, the
/// definitions, the uses.
#[test]
fn no_tool_of_the_agent_shows_a_secret_to_the_model() {
    let root = project("secrets-tools");
    let token = format!("ghp_{}", "Q7w8E9r0T1".repeat(4));
    std::fs::write(
        root.join("src/config.rs"),
        format!("pub const TOKEN: &str = \"{token}\";\n"),
    )
    .unwrap();
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"symbols\",\"query\":\"TOKEN\"}\n```",
        "```json\n{\"tool\":\"definition\",\"name\":\"TOKEN\"}\n```",
        "```json\n{\"tool\":\"references\",\"name\":\"TOKEN\"}\n```",
        "```json\n{\"tool\":\"callers\",\"name\":\"TOKEN\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Read.\"}\n```",
    ]);
    let (_answer, answers) = mpsc::channel();
    // The file open in the editor goes with the request.
    let mut asked = task(&endpoint, &root, "Where is the token?");
    asked.context = Some(format!("Open in the editor:\nTOKEN = \"{token}\""));
    run(asked, &AtomicBool::new(false), &answers, |_| {});
    let seen = server.join().unwrap();
    assert!(!seen[0].contains(&token), "the request sent the token");
    // It shows names, never the lines.
    assert!(seen[4].contains("Result of uses (done)"), "{}", seen[4]);
    assert!(
        seen[4].contains("src/config.rs:1: const TOKEN"),
        "{}",
        seen[4]
    );
    assert!(!seen[4].contains(&token), "uses sent the token");
    for (tool, request) in [("symbols", 1), ("definition", 2), ("references", 3)] {
        assert!(!seen[request].contains(&token), "{tool} sent the token");
        assert!(
            seen[request].contains(&format!("Result of {tool} (done)")),
            "{}",
            seen[request]
        );
        assert!(
            seen[request].contains("TOKEN: &str = \\\"••••\\\""),
            "{tool}"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

/// Protects a file, or no longer.
fn protect(file: &Path, yes: bool) {
    let mut allowed = std::fs::metadata(file).unwrap().permissions();
    allowed.set_readonly(yes);
    std::fs::set_permissions(file, allowed).unwrap();
}

/// A file that is read-only is not changed, replaced nor deleted, and the
/// person is not asked for it: the agent is told, and goes on.
#[test]
fn a_protected_file_is_left_as_it_is() {
    for review in [false, true] {
        let root = project(&format!("protected-{review}"));
        let file = root.join("src/lib.rs");
        let before = std::fs::read_to_string(&file).unwrap();
        protect(&file, true);
        let (endpoint, server) = model(vec![
            "```json\n{\"tool\":\"edit_file\",\"path\":\"src/lib.rs\",\"old\":\"a - b\",\"new\":\"a + b\"}\n```",
            "```json\n{\"tool\":\"write_file\",\"path\":\"src/lib.rs\",\"content\":\"other\"}\n```",
            "```json\n{\"tool\":\"delete_file\",\"path\":\"src/lib.rs\"}\n```",
            "```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"lib.rs is protected.\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"src/lib.rs is read-only.\"}\n```",
        ]);
        let task = Task {
            then: Vec::new(),
            reach: Reach::at(if review {
                Autonomy::Propose
            } else {
                Autonomy::Act
            }),
            ..task(&endpoint, &root, "Fix add")
        };
        let (_answer, answers) = mpsc::channel();
        let mut updates = Vec::new();
        run(task, &AtomicBool::new(false), &answers, |u| updates.push(u));
        let seen = server.join().unwrap();
        for request in &seen[1..4] {
            assert!(request.contains("src/lib.rs is read-only"), "{request}");
        }
        let Some(Update::End(_, changes)) = updates.last() else {
            panic!("no end: {updates:?}");
        };
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["NOTES.md"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        protect(&file, false);
        let _ = std::fs::remove_dir_all(root);
    }
}

/// A proposal accepted leaves alone a file protected since. Once it is not,
/// the person can accept it again.
#[test]
fn a_proposal_accepted_does_not_replace_a_protected_file() {
    let root = project("protected-accepted");
    let file = root.join("src/lib.rs");
    let before = std::fs::read(&file).unwrap();
    let change = Change {
        path: "src/lib.rs".into(),
        before: Some(before.clone()),
        proposed: Some(vyron_agent::Proposed::Bytes(b"other".to_vec())),
        ..Change::default()
    };
    let deletion = Change {
        proposed: Some(vyron_agent::Proposed::Deleted),
        ..change.clone()
    };
    let keeper = Keeper::new(store(&root), &root, "");
    protect(&file, true);
    for change in [&change, &deletion] {
        let done = write_proposal(&root, change, &[true], &keeper, false);
        assert_eq!(done, Err(Unwritten::Disk("the file is read-only".into())));
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }
    protect(&file, false);
    let done = write_proposal(&root, &change, &[true], &keeper, false);
    assert!(matches!(done, Ok(Written::Done(_))), "{done:?}");
    assert_eq!(std::fs::read(&file).unwrap(), b"other");
    let _ = std::fs::remove_dir_all(root);
}

/// A link to a protected file can go: what it leads to stays.
#[cfg(unix)]
#[test]
fn a_link_to_a_protected_file_can_be_deleted() {
    let root = project("protected-link");
    let (file, link) = (root.join("src/lib.rs"), root.join("notes"));
    std::os::unix::fs::symlink("src/lib.rs", &link).unwrap();
    protect(&file, true);
    let mut ws = vyron_agent::Workspace::new(&root, &[]);
    ws.set_copies(Keeper::new(store(&root), &root, ""));
    assert!(
        ws.write("notes", "other")
            .unwrap_err()
            .contains("read-only")
    );
    ws.delete("notes").unwrap();
    assert!(!link.is_symlink() && file.is_file());
    protect(&file, false);
    let _ = std::fs::remove_dir_all(root);
}

/// A link gives a private file another name: the person is still asked, and
/// told which file it is.
#[cfg(unix)]
#[test]
fn a_link_does_not_hide_a_private_file() {
    let root = project("secrets-link");
    std::fs::write(root.join(".env"), "DATABASE_PASSWORD=Zq8vRt2pLx91\n").unwrap();
    std::os::unix::fs::symlink(".env", root.join("notes")).unwrap();
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"read_file\",\"path\":\"notes\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Read.\"}\n```",
    ]);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(
        task(&endpoint, &root, "What do the notes say?"),
        &AtomicBool::new(false),
        &answers,
        |u| {
            if matches!(u, Update::ApproveRead(_)) {
                answer.send(Approval::Refused).unwrap();
            }
            updates.push(u);
        },
    );
    let seen = server.join().unwrap();
    assert!(updates.contains(&Update::ApproveRead(".env".into())));
    assert!(!seen.iter().any(|r| r.contains("Zq8vRt2pLx91")));
    let _ = std::fs::remove_dir_all(root);
}

/// Searching a link to a private file does not show what it holds either: only
/// reading it asks the person.
#[cfg(unix)]
#[test]
fn a_search_does_not_see_through_a_link_to_a_private_file() {
    let root = project("search-link");
    std::fs::write(root.join(".env"), "OWNER=nora-petit\n").unwrap();
    std::fs::write(root.join("team.md"), "OWNER is the team\n").unwrap();
    std::os::unix::fs::symlink(".env", root.join("notes.txt")).unwrap();
    std::os::unix::fs::symlink("team.md", root.join("about.txt")).unwrap();
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"search\",\"query\":\"OWNER\",\"path\":\"notes.txt\"}\n```",
        "```json\n{\"tool\":\"references\",\"symbol\":\"OWNER\",\"path\":\"notes.txt\"}\n```",
        "```json\n{\"tool\":\"search\",\"query\":\"OWNER\",\"path\":\"about.txt\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Read.\"}\n```",
    ]);
    let (_answer, answers) = mpsc::channel();
    run(
        task(&endpoint, &root, "Who is the owner?"),
        &AtomicBool::new(false),
        &answers,
        |_| {},
    );
    let seen = server.join().unwrap();
    assert!(!seen.iter().any(|r| r.contains("nora-petit")));
    let last = seen.last().unwrap();
    assert!(last.contains("notes.txt:1: (a private file"), "{last}");
    // A link to an ordinary file is searched as before.
    assert!(last.contains("OWNER is the team"), "{last}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn private_files_and_variables_are_known() {
    use vyron_agent::{is_private, private_variable};
    for p in [
        ".env",
        "config/.env.production",
        "certs/server.pem",
        "deploy/id_ed25519",
        "keys/app.key",
        ".npmrc",
        "http-client.private.env.json",
        "deploy/secrets.yml",
        ".streamlit/secrets.toml",
        "config/credentials.yaml",
        "config/secrets.production.json",
    ] {
        assert!(is_private(p), "{p}");
    }
    for p in [
        ".env.example",
        ".env.sample",
        "src/env.rs",
        "README.md",
        "keyboard.rs",
        "src/secrets.rs",
        "docs/credentials.md",
    ] {
        assert!(!is_private(p), "{p}");
    }
    for v in [
        "OPENAI_API_KEY",
        "GITHUB_TOKEN",
        "AWS_SECRET_ACCESS_KEY",
        "DB_PASSWORD",
        "STRIPE_SECRET",
        "PASSWORD",
        "TOKEN",
        "SECRET",
        "PGPASSWORD",
        "MYSQL_PWD",
        "SMTP_PASS",
        "NORA_PASSPHRASE",
        "nora_apikey",
        "PASS",
        "CREDENTIALS",
        "SECRETS",
        "JWT",
        "NORA_JWT",
        "GITHUB_PAT",
        "NPM_AUTH",
        "SESSION_COOKIE",
        "DB_PASSWORD_PROD",
        "STRIPE_KEY_LIVE",
    ] {
        assert!(private_variable(v), "{v}");
    }
    for v in [
        "PATH",
        "HOME",
        "CARGO_HOME",
        "KEYBOARD_LAYOUT",
        "TOKENIZERS_PARALLELISM",
        "PWD",
        "OLDPWD",
        "SSH_ASKPASS",
        "MAX_TOKENS",
        "PGPASSFILE",
        "SSH_AUTH_SOCK",
        "GIT_ASKPASS",
        "XAUTHORITY",
        "PATH",
        "NODE_PATH",
        "KEY_REPEAT_LIVE",
        "PASSWORD_MIN_LENGTH",
        "RUSTC_BOOTSTRAP_TEST",
        "GIT_CONFIG_KEY_0",
    ] {
        assert!(!private_variable(v), "{v}");
    }
}

/// Known from one step, it is hidden in what the next ones find, where
/// nothing says that it is one.
#[test]
fn a_secret_read_once_is_hidden_from_then_on() {
    let root = project("known");
    let secret = ["Zq8vRt", "2pLx91"].concat();
    std::fs::write(
        root.join("src/config.rs"),
        format!("const PASSWORD: &str = \"{secret}\";\nconnect(\"nora\", \"{secret}\");\n"),
    )
    .unwrap();
    std::fs::write(root.join("src/lib.rs"), format!("// see {secret}\n")).unwrap();
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"read_file\",\"path\":\"src/config.rs\"}\n```",
        "```json\n{\"tool\":\"read_file\",\"path\":\"src/lib.rs\"}\n```",
        "```json\n{\"tool\":\"search\",\"query\":\"see\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Read.\"}\n```",
    ]);
    let (_answer, answers) = mpsc::channel();
    let asked = task(&endpoint, &root, "Where does Nora sign in?");
    run(asked, &AtomicBool::new(false), &answers, |_| {});
    let seen = server.join().unwrap();
    assert_eq!(seen.len(), 4);
    for sent in &seen {
        assert!(!sent.contains(&secret), "{sent}");
    }
    assert!(
        seen[1].contains("connect(\\\"nora\\\", \\\"••••\\\")"),
        "{}",
        seen[1]
    );
    assert!(seen[2].contains("// see ••••"), "{}", seen[2]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_secret_typed_in_the_task_does_not_leave() {
    let root = project("typed");
    let secret = ["Zq8vRt", "2pLx91"].concat();
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"read_file\",\"path\":\"src/lib.rs\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```",
    ]);
    // Written plainly in the project, where nothing says that it is one.
    std::fs::write(root.join("src/lib.rs"), format!("// see {secret}\n")).unwrap();
    let (_answer, answers) = mpsc::channel();
    let request = format!("Sign in with password = \"{secret}\", as Nora does");
    run(
        task(&endpoint, &root, &request),
        &AtomicBool::new(false),
        &answers,
        |_| {},
    );
    let seen = server.join().unwrap();
    assert_eq!(seen.len(), 2);
    for sent in &seen {
        assert!(!sent.contains(&secret), "{sent}");
        assert!(sent.contains("as Nora does"), "{sent}");
    }
    assert!(seen[1].contains("// see ••••"), "{}", seen[1]);
    let _ = std::fs::remove_dir_all(&root);
}

/// Another folder opens, or this one is not trusted any more, while the
/// agent works: a yes given before, or too late, starts nothing.
#[test]
fn a_permit_withdrawn_starts_nothing_more() {
    let root = project("withdrawn");
    let (endpoint, server) = model(vec![
        "I look.\n```json\n{\"tool\":\"run\",\"command\":\"echo 1 >> ran\"}\n```",
        "Again.\n```json\n{\"tool\":\"run\",\"command\":\"echo 1 >> ran\"}\n```",
        "Another.\n```json\n{\"tool\":\"run\",\"command\":\"echo 2 >> late\"}\n```",
        "The tests.\n```json\n{\"tool\":\"run_tests\",\"command\":\"echo 3 >> tests\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"NOTES.md\",\"content\":\"left\\n\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```",
    ]);
    let (answer, answers) = mpsc::channel();
    let asked = task(&endpoint, &root, "Try it");
    let permit = asked.commands.clone();
    let mut updates = Vec::new();
    run(asked, &AtomicBool::new(false), &answers, |u| {
        if let Update::Approve { command, .. } = &u {
            // The folder is left while the person reads the second question.
            if command.contains("late") {
                permit.withdraw();
            }
            answer.send(Approval::Always).unwrap();
        }
        updates.push(u);
    });
    let seen = server.join().unwrap();
    // Allowed for good, the first one ran twice; the others never did.
    let ran = std::fs::read_to_string(root.join("ran")).unwrap();
    assert_eq!(ran.lines().count(), 2);
    assert!(!root.join("late").exists() && !root.join("tests").exists());
    assert_eq!(held(&updates), [Held::Withdrawn]);
    // Nothing was asked for the tests: there was nothing left to allow.
    let questions = updates
        .iter()
        .filter(|u| matches!(u, Update::Approve { .. }));
    assert_eq!(questions.count(), 2);
    for reply in &seen[3..5] {
        assert!(reply.contains("Do not try again"), "{reply}");
    }
    // It still writes what runs nothing.
    assert!(root.join("NOTES.md").exists());
    let _ = std::fs::remove_dir_all(root);
}

/// The question about a command does not outlive the folder: the agent goes
/// on, and an answer that came at the same time is not one for the next.
#[test]
fn a_question_left_with_its_folder_ends_by_itself() {
    let root = project("question");
    let (endpoint, server) = model(vec![
        "```json\n{\"tool\":\"run\",\"command\":\"echo 1 >> ran\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```",
    ]);
    let (_answer, answers) = mpsc::channel();
    let asked = task(&endpoint, &root, "Try it");
    let permit = asked.commands.clone();
    let mut updates = Vec::new();
    run(asked, &AtomicBool::new(false), &answers, |u| {
        if matches!(u, Update::Approve { .. }) {
            permit.withdraw();
        }
        updates.push(u);
    });
    server.join().unwrap();
    assert!(!root.join("ran").exists());
    assert_eq!(held(&updates), [Held::Withdrawn]);
    assert!(matches!(
        updates.last(),
        Some(Update::End(Outcome::Done(_), _))
    ));
    let _ = std::fs::remove_dir_all(root);
}

/// Every file Visual Pipeline reads, whatever the service: the agent asks
/// before it writes, edits or deletes it. The files come from the list Visual
/// Pipeline reads, so a service added there is tested here at once.
#[test]
fn the_agent_asks_for_every_file_visual_pipeline_reads() {
    use vyron_understand::{ci, pipeline};
    let root = project("pipelines");
    let mut files: Vec<String> = Vec::new();
    for service in ci::SERVICES.iter().filter(|s| s.read_as.is_some()) {
        for folder in service.folders {
            files.extend(["ci.yml", "release.yaml"].map(|name| format!("{folder}/{name}")));
        }
        files.extend(service.files.iter().map(|f| f.replace('*', "part")));
    }
    let before = "jobs:\n  nora:\n    script: [true]\n";
    for file in &files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, before).unwrap();
    }
    // All that Visual Pipeline shows is there: nothing is read beside it.
    let read = pipeline::read(&root);
    assert!(read.len() >= 7, "{read:?}");
    for workflow in &read {
        let file = workflow.file.to_string_lossy().replace('\\', "/");
        assert!(files.contains(&file), "{file}");
    }
    let mut replies: Vec<&'static str> = Vec::new();
    for file in &files {
        for call in [
            serde_json::json!({ "tool": "write_file", "path": file, "content": "x\n" }),
            serde_json::json!({ "tool": "edit_file", "path": file, "old": "nora", "new": "x" }),
            serde_json::json!({ "tool": "delete_file", "path": file }),
        ] {
            // The script of the model lives as long as the tests do.
            replies.push(format!("```json\n{call}\n```").leak());
        }
    }
    let steps = replies.len();
    replies.push("```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```");
    let (endpoint, server) = model(replies);
    let (answer, answers) = mpsc::channel();
    let mut asked = Vec::new();
    let mut work = task(&endpoint, &root, "Change the CI");
    work.budget = Budget::steps(steps + 1);
    run(work, &AtomicBool::new(false), &answers, |u| {
        if let Update::ApproveFile(path) = u {
            asked.push(path);
            answer.send(Approval::Refused).unwrap();
        }
    });
    server.join().unwrap();
    let expected: Vec<&String> = files.iter().flat_map(|f| [f; 3]).collect();
    assert_eq!(asked.iter().collect::<Vec<_>>(), expected);
    for file in &files {
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), before);
    }
    let _ = std::fs::remove_dir_all(root);
}

/// What a workflow says it runs in the project is asked about too, and so is
/// a new workflow written through a link to their folder.
#[test]
fn what_leads_to_the_ci_is_asked_about() {
    let root = project("led");
    std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
    std::fs::write(
        root.join(".github/workflows/ci.yml"),
        "jobs:\n  a:\n    steps:\n      - uses: ./tools/deploy\n",
    )
    .unwrap();
    let mut replies = vec![
        "```json\n{\"tool\":\"write_file\",\"path\":\"tools/deploy/index.js\",\"content\":\"x\\n\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"tools/readme.md\",\"content\":\"x\\n\"}\n```",
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(".github/workflows", root.join("notes")).unwrap();
        replies.push(
            "```json\n{\"tool\":\"write_file\",\"path\":\"notes/new.yml\",\"content\":\"x\\n\"}\n```",
        );
    }
    replies.push("```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```");
    let (endpoint, server) = model(replies);
    let (answer, answers) = mpsc::channel();
    let mut asked = Vec::new();
    let work = task(&endpoint, &root, "Deploy");
    run(work, &AtomicBool::new(false), &answers, |u| {
        if let Update::ApproveFile(path) = u {
            asked.push(path);
            answer.send(Approval::Refused).unwrap();
        }
    });
    server.join().unwrap();
    // The link is made on Unix only.
    let expected = ["tools/deploy/index.js", ".github/workflows/new.yml"];
    assert_eq!(asked, expected[..if cfg!(unix) { 2 } else { 1 }]);
    assert!(root.join("tools/readme.md").exists());
    assert!(!root.join("tools/deploy/index.js").exists());
    assert!(!root.join(".github/workflows/new.yml").exists());
    let _ = std::fs::remove_dir_all(root);
}
