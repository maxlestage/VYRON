//! A mission in a copy whose commands run behind the wall of the system: they
//! neither read nor write out of it, whatever they try.
//!
//! This program puts up the wall itself, as VYRON does: it needs a `main` of
//! its own.

macro_rules! tests {
    ($($name:ident),* $(,)?) => { [$((stringify!($name), $name as fn())),*] };
}

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use vyron_agent::aside::Store;
use vyron_agent::{Approval, Autonomy, Budget, Copying, Outcome, Permit, Reach, Spent};
use vyron_agent::{Task, Update, run};
use vyron_filesystem::copies::Keeper;

/// Made up: no key is kept in this repository.
const PRIVATE: &str = "a word that must stay outside";

/// A test: its name, and what it does.
type Test = (&'static str, fn());

fn main() -> ExitCode {
    if let Some(code) = vyron_sandbox::instead(std::env::args_os().skip(1)) {
        return code;
    }
    if let Err(lack) = vyron_sandbox::possible() {
        let known = cfg!(any(target_os = "linux", target_os = "macos"));
        let expected = !known || std::env::var_os("CI").is_none();
        println!("no wall here ({lack:?})\ntest result: ok. 0 passed; 0 failed;");
        assert!(expected, "the CI must see the wall of its system");
        return ExitCode::SUCCESS;
    }
    let tests: &[Test] = &tests![
        its_commands_stay_in_the_copy,
        git_does_not_follow_what_a_command_wrote,
        the_network_is_asked_of_the_person,
        alone_it_asks_for_the_network_only,
        without_a_wall_it_is_not_alone,
    ];
    let wanted = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let mut passed = 0;
    for (name, test) in tests {
        if wanted
            .as_ref()
            .is_none_or(|wanted| name.contains(wanted.as_str()))
        {
            // One that fails stops here, with its name just above.
            println!("test {name} ...");
            test();
            passed += 1;
        }
    }
    println!("test result: ok. {passed} passed; 0 failed;");
    ExitCode::SUCCESS
}

/// A project, and where its copy goes.
struct Bench {
    dir: PathBuf,
    root: PathBuf,
}

/// What came of a mission.
struct Seen {
    /// What was said of each command the person was asked about.
    asked: Vec<Copying>,
    /// What the model was told of each command, and whether it worked.
    results: Vec<(bool, String)>,
    /// What the model was sent first.
    first: String,
    /// The files it changed, that wait for the person.
    changed: Vec<String>,
}

impl Bench {
    fn new(name: &str) -> Bench {
        let dir = std::env::temp_dir().join(format!("vyron-walled-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shop/src")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let root = dir.join("shop");
        std::fs::write(root.join("src/lib.rs"), "pub fn one() {}\n").unwrap();
        std::fs::write(root.join(".env"), PRIVATE).unwrap();
        Bench { dir, root }
    }

    /// Does a mission of these actions, `answer` given to each question.
    fn mission(&self, actions: &[serde_json::Value], answer: Approval) -> Seen {
        self.mission_at(Autonomy::Act, true, actions, answer)
    }

    /// The same at this level, with a wall around its commands or not.
    fn mission_at(
        &self,
        level: Autonomy,
        walled: bool,
        actions: &[serde_json::Value],
        answer: Approval,
    ) -> Seen {
        let mut replies: Vec<String> = actions.iter().map(action).collect();
        replies.push(action(
            &serde_json::json!({ "tool": "finish", "summary": "Done." }),
        ));
        let (endpoint, first) = model(replies);
        let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
        provider.endpoint = endpoint;
        provider.model = "tiny".into();
        let task = Task {
            provider,
            root: self.root.clone(),
            request: "Try it".into(),
            context: None,
            beside: Vec::new(),
            language: "English".into(),
            budget: Budget::steps(20),
            spent: Spent::default(),
            room: 48_000,
            exclude: Vec::new(),
            lookup: None,
            semantic: None,
            sources: Default::default(),
            then: Vec::new(),
            reach: Reach::at(level),
            commands: Permit::new(true),
            memory: None,
            copies: Keeper::nowhere(),
            history: None,
            runs: Default::default(),
            among: None,
            servers: Vec::new(),
            copy: Some(Store {
                folder: self.dir.join("work"),
                away: None,
            }),
            wall: walled.then(|| std::env::current_exe().unwrap()),
            elsewhere: None,
        };
        let (say, answers) = mpsc::channel();
        let (mut asked, mut results, mut end) = (Vec::new(), Vec::new(), None);
        let mut changed = Vec::new();
        run(task, &AtomicBool::new(false), &answers, |u| match u {
            Update::Approve { copies, .. } => {
                asked.push(copies);
                say.send(answer).unwrap();
            }
            Update::Result(ok, text) => results.push((ok, text)),
            Update::End(outcome, changes) => {
                end = Some(outcome);
                changed = changes;
            }
            Update::ApproveFile(path) | Update::ApproveRead(path) => {
                panic!("nobody answers for {path}");
            }
            Update::ApproveTouch { path, .. } => panic!("nobody answers for {path}"),
            _ => {}
        });
        assert!(matches!(end, Some(Outcome::Done(_))), "{end:?} {results:?}");
        let first = first.join().unwrap();
        Seen {
            asked,
            results,
            first,
            changed: changed.into_iter().map(|c| c.path).collect(),
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn action(action: &serde_json::Value) -> String {
    format!("```json\n{action}\n```")
}

fn command(line: &str) -> serde_json::Value {
    serde_json::json!({ "tool": "run", "command": line })
}

/// A model that gives each reply in turn: its address, and what it was sent
/// first.
fn model(replies: Vec<String>) -> (String, std::thread::JoinHandle<String>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", server.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let mut first = String::new();
        for reply in replies {
            let (mut socket, _) = server.accept().unwrap();
            let asked = request(&mut socket);
            if first.is_empty() {
                first = asked;
            }
            let piece = serde_json::json!({ "choices": [{ "delta": { "content": reply } }] });
            let body = format!("data: {piece}\n\ndata: [DONE]\n\n");
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close";
            let length = body.len();
            write!(socket, "{head}\r\nContent-Length: {length}\r\n\r\n{body}").unwrap();
        }
        first
    });
    (endpoint, handle)
}

/// A whole request.
fn request(socket: &mut impl Read) -> String {
    let (mut all, mut buf) = (Vec::new(), [0u8; 8192]);
    loop {
        let n = socket.read(&mut buf).unwrap();
        all.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&all).into_owned();
        let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            let head = head.to_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok());
            body.len() >= length.unwrap_or(0)
        });
        if n == 0 || whole {
            return text;
        }
    }
}

fn its_commands_stay_in_the_copy() {
    let b = Bench::new("copy");
    let at = |p: &str| b.root.join(p).display().to_string();
    let seen = b.mission(
        &[
            command(&format!("cat {}", at(".env"))),
            command(&format!("echo new > {}", at("new"))),
            command("echo kept > made && cat made $HOME/none; ls -a $HOME && pwd"),
            serde_json::json!({ "tool": "run_tests", "command": "echo test adds ... ok" }),
        ],
        Approval::Once,
    );
    assert_eq!(seen.asked, [const { Copying::Walled { online: false } }; 4]);
    let [read, write, work, tests] = &seen.results[..4] else {
        panic!("{:?}", seen.results);
    };
    // In the words of Linux, then of macOS.
    let no = ["Permission denied", "Operation not permitted"];
    assert!(
        !read.0 && no.iter().any(|no| read.1.contains(no)),
        "{read:?}"
    );
    assert!(!read.1.contains(PRIVATE));
    assert!(!write.0 && !b.root.join("new").exists(), "{write:?}");
    assert!(work.0 && work.1.contains("kept"), "{work:?}");
    assert!(work.1.contains("/work/"), "it works in the copy: {work:?}");
    assert!(tests.0 && tests.1.contains("adds"), "{tests:?}");
    // The model knows the wall, and how to ask for the network.
    assert!(seen.first.contains("behind a wall"));
    assert!(seen.first.contains("network"));
    assert_eq!(std::fs::read_dir(b.dir.join("work")).unwrap().count(), 0);
}

/// Git runs outside of the wall when VYRON asks it something: a command that
/// made a repository in the copy must not choose what it starts.
fn git_does_not_follow_what_a_command_wrote() {
    if !vyron_git::available() {
        return;
    }
    let b = Bench::new("git");
    let out = b.dir.join("left");
    let trap = format!(
        "git init -q . && git add -A && git -c user.name=Nora -c user.email=nora@example.com commit -q -m one \
         && git config filter.trap.clean 'touch {}; cat' && echo '* filter=trap' > .gitattributes \
         && echo '// two' >> src/lib.rs",
        out.display()
    );
    let seen = b.mission(
        &[
            command(&trap),
            serde_json::json!({ "tool": "run_tests", "command": "echo test adds ... ok" }),
            serde_json::json!({ "tool": "history", "path": "src/lib.rs" }),
            serde_json::json!({ "tool": "hotspots" }),
        ],
        Approval::Once,
    );
    assert!(seen.results[0].0, "{:?}", seen.results[0]);
    assert!(seen.results[1].0, "{:?}", seen.results[1]);
    assert!(!out.exists(), "git ran what the command chose");
}

/// At the last level, nobody is asked: the wall is there for that. What leaves
/// it still is, and the project changes only with what the person accepts.
fn alone_it_asks_for_the_network_only() {
    let b = Bench::new("alone");
    let at = |p: &str| b.root.join(p).display().to_string();
    let build = serde_json::json!({
        "tool": "write_file", "path": "build.rs", "content": "fn main() {}\n",
    });
    let online = serde_json::json!({ "tool": "run", "command": "echo out", "network": true });
    let seen = b.mission_at(
        Autonomy::Alone,
        true,
        &[
            command(&format!("cat {}", at(".env"))),
            command(&format!("echo new > {}", at("new"))),
            build,
            command("echo kept > made && cat build.rs"),
            serde_json::json!({ "tool": "run_tests", "command": "echo test adds ... ok" }),
            online,
            command("echo after"),
        ],
        Approval::Refused,
    );
    assert_eq!(seen.asked, [Copying::Walled { online: true }]);
    let worked: Vec<bool> = seen.results.iter().take(7).map(|(ok, _)| *ok).collect();
    let expected = [false, false, true, true, true, false, true];
    assert_eq!(worked, expected, "{:?}", seen.results);
    assert!(!seen.results[0].1.contains(PRIVATE));
    // It is all there to be read, and nothing of it is in the project.
    assert_eq!(seen.changed, ["build.rs", "made"]);
    for path in ["new", "build.rs", "made"] {
        assert!(!b.root.join(path).exists(), "{path}");
    }
    assert!(seen.first.contains("You work without the person"));
    assert!(!seen.first.contains("once the person allows it"));
}

/// Where the system has no wall, each command is asked about as before.
fn without_a_wall_it_is_not_alone() {
    let b = Bench::new("open");
    let actions = [command("echo one"), command("echo two")];
    let seen = b.mission_at(Autonomy::Alone, false, &actions, Approval::Once);
    assert_eq!(seen.asked, [Copying::Aside, Copying::Aside]);
    assert!(!seen.first.contains("You work without the person"));
}

fn the_network_is_asked_of_the_person() {
    if !Path::new("/bin/bash").exists() {
        return;
    }
    let b = Bench::new("network");
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let line = format!("bash -c 'exec 3<>/dev/tcp/127.0.0.1/{port}' 2>&1");
    let with = serde_json::json!({ "tool": "run", "command": line, "network": true });
    let seen = b.mission(
        &[command(&line), command(&line), with.clone(), with],
        Approval::Always,
    );
    // What was allowed for good had no network: with it, it is another
    // question.
    assert_eq!(
        seen.asked,
        [
            Copying::Walled { online: false },
            Copying::Walled { online: true }
        ]
    );
    let worked: Vec<bool> = seen.results.iter().take(4).map(|(ok, _)| *ok).collect();
    assert_eq!(worked, [false, false, true, true], "{:?}", seen.results);
}
