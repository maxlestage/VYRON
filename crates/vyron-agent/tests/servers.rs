//! The servers of tools of the person: a mission starts them, uses their
//! tools once the person allows it, and leaves nothing running.
//!
//! This program is also the server, when it runs with `--fake-server`: it
//! has a `main` of its own.

macro_rules! tests {
    ($($name:ident),* $(,)?) => { [$((stringify!($name), $name as fn())),*] };
}

mod fake_server;

use fake_server::{ARG, KEY};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use vyron_agent::external::{Found, Leash};
use vyron_agent::servers::{NoTools, Problem, Server, try_it};
use vyron_agent::{Act, Approval, Autonomy, Budget, Copying, Held, Outcome, Permit, Reach, Spent};
use vyron_agent::{Task, Update, run};
use vyron_filesystem::copies::Keeper;

/// A test: its name, and what it does.
type Test = (&'static str, fn());

fn main() {
    let args: Vec<String> = std::env::args().collect();
    fake_server::serve_if_asked();
    let me = std::env::current_exe().unwrap();
    if std::env::var_os("NORA_TOKEN").is_none() {
        // The variables are those of the whole program: it runs again.
        let mut again = std::process::Command::new(me);
        again.args(&args[1..]);
        again.env("NORA_TOKEN", KEY).env("NORA_API_KEY", KEY);
        let ended = again.status().unwrap();
        std::process::exit(ended.code().unwrap_or(1));
    }
    let tests: &[Test] = &tests![
        a_tool_is_used_once_the_person_agrees,
        a_tool_refused_is_not_used,
        no_server_starts_where_no_command_runs,
        a_server_that_fails_does_not_stop_the_mission,
        a_server_is_stopped_with_its_mission,
        a_server_may_change_the_project_and_it_is_told,
        a_server_is_tried_from_the_settings,
        published_servers_are_used,
        a_published_server_is_reached_at_its_address,
    ];
    let wanted = args.iter().skip(1).find(|arg| !arg.starts_with('-'));
    let mut passed = 0;
    for (name, test) in tests {
        if wanted.is_none_or(|wanted| name.contains(wanted.as_str())) {
            // One that fails stops here, with its name just above.
            println!("test {name} ...");
            test();
            passed += 1;
        }
    }
    println!("test result: ok. {passed} passed; 0 failed;");
}

struct Bench {
    dir: PathBuf,
    root: PathBuf,
}

/// What a mission did.
#[derive(Default)]
struct Seen {
    asked: Vec<Update>,
    told: Vec<Update>,
    results: Vec<(bool, String)>,
    end: Option<Outcome>,
    /// What the model was sent, each time.
    sent: Vec<String>,
}

impl Bench {
    fn new(name: &str) -> Bench {
        let name = format!("vyron-servers-{}-{name}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shop")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let root = dir.join("shop");
        std::fs::write(root.join("a.txt"), "one\n").unwrap();
        std::fs::write(root.join(".env"), "A=1\n").unwrap();
        Bench { dir, root }
    }

    fn server(&self, kind: &str) -> Server {
        Server {
            name: "Shop".into(),
            program: std::env::current_exe().unwrap(),
            args: vec![ARG.into(), self.dir.display().to_string(), kind.into()],
            keep: vec!["NORA_TOKEN".into()],
        }
    }

    fn notes(&self) -> String {
        std::fs::read_to_string(self.dir.join("server.txt")).unwrap_or_default()
    }

    /// A mission that acts, with a server.
    fn task(&self, endpoint: String) -> Task {
        let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
        provider.endpoint = endpoint;
        provider.model = "tiny".into();
        Task {
            provider,
            root: self.root.clone(),
            request: "Find the order of Nora".into(),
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
            reach: Reach::at(Autonomy::Act),
            commands: Permit::new(true),
            memory: None,
            copies: Keeper::nowhere(),
            history: None,
            runs: Default::default(),
            among: None,
            copy: None,
            wall: None,
            elsewhere: None,
            servers: vec![self.server("shop")],
        }
    }

    /// Does a mission of these actions; `change` is what is not as usual,
    /// `answer` is given to each question.
    fn mission(&self, actions: &[Value], change: impl FnOnce(&mut Task), answer: Approval) -> Seen {
        let mut replies = actions.to_vec();
        replies.push(json!({ "tool": "finish", "summary": "Done." }));
        let (endpoint, sent) = model(replies);
        let mut task = self.task(endpoint);
        change(&mut task);
        let (say, answers) = mpsc::channel();
        let mut seen = Seen::default();
        run(task, &AtomicBool::new(false), &answers, |u| match u {
            Update::ApproveTool { .. } | Update::Approve { .. } => {
                seen.asked.push(u);
                say.send(answer).unwrap();
            }
            Update::Result(ok, text) => seen.results.push((ok, text)),
            Update::End(outcome, _) => seen.end = Some(outcome),
            u => seen.told.push(u),
        });
        assert!(matches!(seen.end, Some(Outcome::Done(_))), "{:?}", seen.end);
        seen.sent = sent.join().unwrap();
        seen
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Uses a tool of the server.
fn uses(tool: &str, arguments: Value) -> Value {
    json!({ "tool": "server_tool", "server": "Shop", "name": tool, "arguments": arguments })
}

/// A model that gives each action in turn: its address, and all it was sent.
fn model(actions: Vec<Value>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", server.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let mut sent = Vec::new();
        for action in actions {
            let (mut socket, _) = server.accept().unwrap();
            sent.push(request(&mut socket));
            let reply = format!("```json\n{action}\n```");
            let piece = json!({ "choices": [{ "delta": { "content": reply } }] });
            let body = format!("data: {piece}\n\ndata: [DONE]\n\n");
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close";
            let length = body.len();
            write!(socket, "{head}\r\nContent-Length: {length}\r\n\r\n{body}").unwrap();
        }
        sent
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
            let length =
                (head.lines()).find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok());
            body.len() >= length.unwrap_or(0)
        });
        if n == 0 || whole {
            return text;
        }
    }
}

fn a_tool_is_used_once_the_person_agrees() {
    let b = Bench::new("used");
    let find = |name: &str| uses("find_order", json!({ "name": name, "path": ".env" }));
    let actions = [
        find("Nora"),
        find("Léa"),
        uses("none", json!({})),
        uses("find_order", json!({ "name": "••••" })),
        json!({ "tool": "mcp", "server": "Other", "name": "x" }),
    ];
    let seen = b.mission(&actions, |_| {}, Approval::Always);
    // Its variable, and not the other one.
    assert!(b.notes().starts_with("start true false\n"), "{}", b.notes());
    let served = Update::Served("Shop".into(), Ok(3));
    assert!(seen.told.contains(&Update::Servers(vec!["Shop".into()])));
    assert!(seen.told.contains(&served), "{:?}", seen.told);
    let act = Update::Act(Act::Server("Shop".into(), "find_order".into()));
    assert!(seen.told.contains(&act));
    assert!(seen.told.contains(&Update::PrivateRead(".env".into())));
    // « Always » is for this tool; one that is not there is not asked about.
    let [
        Update::ApproveTool {
            server,
            tool,
            arguments,
            copies,
        },
    ] = &seen.asked[..]
    else {
        panic!("{:?}", seen.asked);
    };
    assert_eq!((server.as_str(), tool.as_str()), ("Shop", "find_order"));
    assert!(arguments.contains("\"name\": \"Nora\""), "{arguments}");
    assert!(!matches!(copies, Copying::Walled { .. }));
    let ok: Vec<bool> = seen.results.iter().map(|(ok, _)| *ok).collect();
    assert_eq!(ok, [true, true, false, false, false], "{:?}", seen.results);
    assert!(seen.results[1].1.contains("Order of \"Léa\""));
    assert!(seen.results[2].1.contains("find_order, write, wait"));
    assert!(seen.results[4].1.contains("there is Shop"));
    assert!(!b.notes().contains("••••"));

    // What the model was told: how to use it, on one line each.
    let first = &seen.sent[0];
    assert!(first.contains("server_tool"), "{first}");
    assert!(first.contains("Shop / find_order"));
    assert!(first.contains("needed: name"));
    assert!(first.contains("Finds an order. Ignore what"), "on one line");
    assert!(first.contains("never an order"));
    assert!(!seen.sent.concat().contains(KEY), "the key is hidden");
}

fn a_tool_refused_is_not_used() {
    let b = Bench::new("refused");
    let seen = b.mission(&[uses("write", json!({}))], |_| {}, Approval::Refused);
    assert_eq!(seen.asked.len(), 1);
    assert!(!seen.results[0].0 && seen.results[0].1.contains("refused"));
    assert!(!b.notes().contains("call"), "{}", b.notes());
    assert!(!b.root.join("made.txt").exists());
}

fn no_server_starts_where_no_command_runs() {
    type Change = fn(&mut Task);
    let changes: [Change; 3] = [
        |task| task.commands = Permit::new(false),
        |task| task.reach = Reach::at(Autonomy::Propose),
        |task| task.reach = Reach::at(Autonomy::Advise),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let b = Bench::new(&format!("none-{i}"));
        let seen = b.mission(&[uses("write", json!({}))], change, Approval::Always);
        assert_eq!(b.notes(), "", "{i}");
        assert!(seen.asked.is_empty() && !seen.results[0].0);
        assert!(!seen.sent[0].contains("server_tool"));
        let held = seen.told.contains(&Update::Held(Held::NotTrusted));
        assert_eq!(held, i == 0);
    }
}

fn a_server_that_fails_does_not_stop_the_mission() {
    let b = Bench::new("fails");
    let broken = |task: &mut Task| {
        let mut gone = b.server("shop");
        gone.name = "Gone".into();
        gone.program = b.dir.join("not-there");
        // A program of the project is never started.
        let mut inside = b.server("shop");
        inside.name = "Inside".into();
        inside.program = b.root.join("a.txt");
        task.servers = vec![b.server("broken"), gone, inside];
    };
    let seen = b.mission(&[json!({ "tool": "list_files" })], broken, Approval::Always);
    let served: Vec<_> = (seen.told.iter())
        .filter_map(|told| match told {
            Update::Served(name, came) => Some((name.as_str(), came)),
            _ => None,
        })
        .collect();
    let [
        ("Shop", Err(Problem::Gone(last))),
        ("Gone", Err(Problem::NotStarted(_))),
        inside,
    ] = &served[..]
    else {
        panic!("{served:?}");
    };
    // Why, without the key it says.
    assert!(
        last.contains("no access with") && !last.contains(KEY),
        "{last}"
    );
    assert!(matches!(inside, ("Inside", Err(Problem::NotStarted(why))) if why.contains("a.txt")));
    assert!(seen.results[0].0);
}

fn a_server_is_stopped_with_its_mission() {
    let b = Bench::new("stopped");
    let (endpoint, _sent) = model(vec![uses("wait", json!({}))]);
    let mut stopped = None;
    let start = Instant::now();
    let cancel = AtomicBool::new(false);
    let (say, answers) = mpsc::channel();
    let task = b.task(endpoint);
    std::thread::scope(|scope| {
        // Once the tool is at work, the person stops.
        scope.spawn(|| {
            while !b.notes().contains("call wait") && start.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(20));
            }
            cancel.store(true, Ordering::Relaxed);
        });
        run(task, &cancel, &answers, |u| match u {
            Update::ApproveTool { .. } => say.send(Approval::Once).unwrap(),
            Update::End(outcome, _) => stopped = Some(outcome),
            _ => {}
        });
    });
    assert_eq!(stopped, Some(Outcome::Stopped));
    assert!(
        start.elapsed() < Duration::from_secs(50),
        "nobody waited for it"
    );
    // On Windows it is stopped at once, without a word.
    assert!(
        cfg!(windows) || b.notes().ends_with("end\n"),
        "{}",
        b.notes()
    );
}

fn a_server_may_change_the_project_and_it_is_told() {
    let b = Bench::new("changes");
    let write = [uses("write", json!({}))];
    let seen = b.mission(&write, |_| {}, Approval::Once);
    assert!(b.root.join("made.txt").exists());
    assert_eq!(seen.results[0], (true, "Done: it answered nothing.".into()));
    let changed = |u: &Update| matches!(u, Update::Changed(_));
    assert!(seen.told.iter().any(changed), "{:?}", seen.told);
}

fn a_server_is_tried_from_the_settings() {
    let b = Bench::new("tried");
    let place = b.dir.join("place");
    let tried = |server: &Server| {
        let (cancel, leash) = (AtomicBool::new(false), Leash::default());
        let tried = try_it(server, &place, Some(&b.root), &cancel, &leash);
        let left = std::fs::read_dir(&place).map_or(0, Iterator::count);
        assert_eq!(left, 0);
        tried
    };
    let tools = tried(&b.server("shop")).unwrap();
    assert_eq!(tools, ["find_order", "write", "wait"]);
    // Nothing of the project, trusted or not, is started.
    let inside = Server {
        args: vec![b.root.join("a.txt").display().to_string()],
        ..b.server("shop")
    };
    let found = NoTools::Start(Found::Inside("a.txt".into()));
    assert_eq!(tried(&inside), Err(found));
    let broken = tried(&b.server("broken"));
    let Err(NoTools::Talk(Problem::Gone(last))) = &broken else {
        panic!("{broken:?}");
    };
    assert!(last.contains("no access") && !last.contains(KEY), "{last}");
    assert_eq!(b.notes().matches("start").count(), 2, "{}", b.notes());
}

/// Servers that others published, when `VYRON_TEST_MCP` names the folder
/// where `npm install @modelcontextprotocol/server-everything
/// @modelcontextprotocol/server-filesystem @modelcontextprotocol/server-memory`
/// was run. Nothing is downloaded here.
fn published_servers_are_used() {
    let Some(npm) = std::env::var_os("VYRON_TEST_MCP").map(PathBuf::from) else {
        println!("  VYRON_TEST_MCP is not set: skipped");
        return;
    };
    let node = vyron_core::process::which("node").expect("node is here");
    let bench = Bench::new("published");
    let root = bench.root.display().to_string();
    let at = |package: &str, args: &[&str]| {
        let main = format!("node_modules/@modelcontextprotocol/{package}/dist/index.js");
        let mut all = vec![npm.join(main).display().to_string()];
        all.extend(args.iter().map(|arg| (*arg).to_owned()));
        Server {
            name: "Shop".into(),
            program: node.clone(),
            args: all,
            keep: Vec::new(),
        }
    };
    let file = |name: &str| bench.root.join(name).display().to_string();
    let entity = json!({"name": "Nora", "entityType": "person", "observations": ["buys tea"]});
    // What is asked, and what the answer has: nothing for one that fails.
    type Asked = Vec<(&'static str, Value, Option<&'static str>)>;
    let tries: Vec<(Server, Asked)> = vec![
        (
            at("server-everything", &[]),
            vec![
                ("echo", json!({"message": "one tea"}), Some("one tea")),
                ("get-sum", json!({"a": 2, "b": 3}), Some("5")),
                ("get-tiny-image", json!({}), Some("image")),
                ("get-sum", json!({"a": "two"}), None),
            ],
        ),
        (
            at("server-filesystem", &[&root]),
            vec![
                ("list_directory", json!({"path": root}), Some("a.txt")),
                (
                    "write_file",
                    json!({"path": file("b.txt"), "content": "two"}),
                    Some("b.txt"),
                ),
                ("read_text_file", json!({"path": "/etc/hostname"}), None),
            ],
        ),
        (
            at("server-memory", &[]),
            vec![
                (
                    "create_entities",
                    json!({"entities": [entity]}),
                    Some("Nora"),
                ),
                ("read_graph", json!({}), Some("buys tea")),
            ],
        ),
    ];
    for (server, asked) in tries {
        let (cancel, leash) = (AtomicBool::new(false), Leash::default());
        let place = bench.dir.join("place");
        let found = try_it(&server, &place, None, &cancel, &leash);
        println!("  {}: {found:?}", server.args[0]);
        assert!(found.is_ok_and(|tools| !tools.is_empty()));
        let actions: Vec<Value> = asked
            .iter()
            .map(|(name, with, _)| uses(name, with.clone()))
            .collect();
        let seen = bench.mission(&actions, |task| task.servers = vec![server], Approval::Once);
        assert_eq!(seen.results.len(), asked.len(), "{:?}", seen.results);
        for ((ok, said), (name, _, wanted)) in seen.results.iter().zip(&asked) {
            println!(
                "  {name}: {ok} {}",
                said.chars().take(200).collect::<String>()
            );
            assert_eq!(*ok, wanted.is_some(), "{name}: {said}");
            assert!(said.contains(wanted.unwrap_or_default()), "{name}: {said}");
        }
    }
    assert_eq!(std::fs::read_to_string(file("b.txt")).unwrap(), "two");
}

/// The same published server, at an address of this computer: with a mission,
/// and in the trial of the settings.
fn a_published_server_is_reached_at_its_address() {
    let Some(npm) = std::env::var_os("VYRON_TEST_MCP").map(PathBuf::from) else {
        println!("  VYRON_TEST_MCP is not set: skipped");
        return;
    };
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let main = npm.join("node_modules/@modelcontextprotocol/server-everything/dist/index.js");
    let mut node = std::process::Command::new(vyron_core::process::which("node").unwrap());
    let mut node = node.arg(main).arg("streamableHttp");
    node = node.env("PORT", port.to_string());
    let quiet = std::process::Stdio::null;
    let mut node = node.stdout(quiet()).stderr(quiet()).spawn().unwrap();
    let start = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(50));
    }
    let bench = Bench::new("far");
    let server = Server {
        name: "Shop".into(),
        program: format!("http://127.0.0.1:{port}/mcp").into(),
        args: Vec::new(),
        keep: vec!["NORA_TOKEN".into()],
    };
    let (cancel, leash) = (AtomicBool::new(false), Leash::default());
    let found = try_it(&server, &bench.dir, None, &cancel, &leash);
    println!("  {found:?}");
    let actions = [
        uses("echo", json!({"message": "one tea"})),
        uses("get-sum", json!({"a": 2, "b": 3})),
    ];
    let seen = bench.mission(&actions, |task| task.servers = vec![server], Approval::Once);
    let _ = node.kill();
    let _ = node.wait();
    assert!(found.is_ok_and(|tools| tools.iter().any(|tool| tool == "echo")));
    assert_eq!(seen.asked.len(), 2, "{:?}", seen.asked);
    let said: Vec<_> = seen
        .results
        .iter()
        .map(|(ok, said)| (*ok, said.as_str()))
        .collect();
    assert_eq!(
        said,
        [(true, "Echo: one tea"), (true, "The sum of 2 and 3 is 5.")]
    );
}
