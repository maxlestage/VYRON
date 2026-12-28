//! An agent that misbehaves does not hold VYRON back, and leaves nothing
//! behind: every request gets an answer, then comes the end.
//!
//! This test program is also the agent (`fake::serve_if_asked`): it runs
//! without the test harness, so that what it writes is only the protocol.

mod fake;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vyron_acp::session::{self, method};
use vyron_acp::tools::{Problem, Tools};
use vyron_acp::{Client, End, Failure, Incoming, Launch, Leash, UNKNOWN_METHOD, Value, json};

/// A folder of its own for a test, removed at its end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "vyron-acp-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder.canonicalize().unwrap())
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn launch(scenario: &str, folder: &Path) -> Launch {
    Launch {
        program: std::env::current_exe().unwrap(),
        args: vec![fake::ARG.into(), scenario.into()],
        folder: folder.into(),
        ..Launch::default()
    }
}

/// The folder comes first: it is removed last, once the agent is gone.
fn start(scenario: &str) -> (Folder, Client, Leash) {
    let folder = Folder::new();
    let leash = Leash::default();
    let client = Client::start(&launch(scenario, &folder.0), &leash).unwrap();
    (folder, client, leash)
}

const LONG: Duration = Duration::from_secs(20);

/// The next thing that comes, which is expected.
fn next(client: &mut Client) -> Incoming {
    client.next(LONG).expect("something comes")
}

/// Asks something, and gives its answer: nothing else is expected before.
fn ask(client: &mut Client, method: &str, params: Value) -> Result<Value, Failure> {
    let asked = client.ask(method, params, Some(LONG));
    match next(client) {
        Incoming::Answer { id, result } if id == asked => result,
        other => panic!("{other:?}"),
    }
}

/// Expects the end, and nothing after; gives the last lines.
fn ends(client: &mut Client, expected: End) -> String {
    let Incoming::End { why, last } = next(client) else {
        panic!("not the end");
    };
    assert_eq!(why, expected, "{last}");
    assert!(client.is_ended());
    let start = Instant::now();
    assert_eq!(client.next(LONG), None);
    assert!(start.elapsed() < LONG / 2, "nothing more is waited for");
    last
}

/// Whether the program an agent started still works.
fn beats(folder: &Folder) -> bool {
    let before = folder.read("beats.txt").len();
    assert!(before > 0, "it worked once");
    std::thread::sleep(Duration::from_millis(400));
    folder.read("beats.txt").len() > before
}

fn a_whole_task_goes_through() {
    let (folder, mut client, leash) = start("ok");
    let result = ask(&mut client, method::INITIALIZE, session::initialize()).unwrap();
    assert_eq!(session::Agent::read(&result).unwrap().version, 1);
    let here = session::new_session(&folder.0.to_string_lossy(), &[]);
    let result = ask(&mut client, method::NEW_SESSION, here).unwrap();
    let session = session::Session::read(&result).unwrap();
    let (method, params) = session.set_mode("ask").unwrap();
    let result = ask(&mut client, method, params).unwrap();
    assert!(session.is_set("ask", &result));

    // No time for a task: it waits for what a person allows.
    let task = session::prompt(&session.id, "Fix the tests\nof Nora");
    let prompt = client.ask(method::PROMPT, task, None);
    let mut told = Vec::new();
    let (id, permission) = loop {
        match next(&mut client) {
            Incoming::Notice { method, params } => {
                assert_eq!(method, method::UPDATE);
                told.push(session::update(&params).unwrap().1);
            }
            Incoming::Request { id, method, params } => {
                assert_eq!(method, method::PERMISSION);
                break (id, session::Permission::read(&params).unwrap());
            }
            other => panic!("{other:?}"),
        }
    };
    let [
        session::Update::Said { text, .. },
        session::Update::Tool(tool),
    ] = &told[..]
    else {
        panic!("{told:?}");
    };
    assert_eq!(text, "I run the tests.");
    assert_eq!(tool.id, permission.tool.id);
    assert_eq!(tool.input, Some(json!({ "command": "cargo test" })));
    assert_eq!(client.next(Duration::from_millis(300)), None, "it waits");
    client.answer(id, permission.allow().unwrap());
    let Incoming::Answer { id, result } = next(&mut client) else {
        panic!("not an answer");
    };
    assert_eq!(id, prompt);
    let stop = session::Stop::read(&result.unwrap());
    assert_eq!(stop, session::Stop::Done);

    // Its input closed, it stops by itself, before it would be stopped.
    let start = Instant::now();
    drop(client);
    assert!(start.elapsed() < Duration::from_millis(900));
    assert!(leash.is_stopped());
    // One message a line, whatever the text.
    let received = folder.read("received.txt");
    let received: Vec<Value> = received
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(received.len(), 5);
    let sent = &received[3]["params"]["prompt"][0]["text"];
    assert_eq!(sent, "Fix the tests\nof Nora");
}

fn an_agent_that_does_not_answer_is_given_up() {
    let (_folder, mut client, _) = start("hang");
    let within = Duration::from_millis(300);
    let asked = client.ask(method::INITIALIZE, session::initialize(), Some(within));
    let start = Instant::now();
    let result = Err(Failure::TimedOut(within));
    assert_eq!(next(&mut client), Incoming::Answer { id: asked, result });
    assert!(start.elapsed() >= Duration::from_millis(250));
    assert!(start.elapsed() < Duration::from_secs(5));
}

fn an_answer_after_its_time_is_dropped() {
    let (_folder, mut client, _) = start("late");
    let within = Duration::from_millis(200);
    let asked = client.ask(method::INITIALIZE, session::initialize(), Some(within));
    // It came in the meantime, too late all the same: looking at it late
    // does not make it come in time.
    std::thread::sleep(Duration::from_millis(1_500));
    let result = Err(Failure::TimedOut(within));
    assert_eq!(next(&mut client), Incoming::Answer { id: asked, result });
    assert_eq!(client.next(Duration::from_millis(300)), None);
    assert!(!client.is_ended());
}

fn an_answer_in_time_counts_even_looked_at_late() {
    let (_folder, mut client, _) = start("ok");
    let within = Duration::from_secs(2);
    let asked = client.ask(method::INITIALIZE, session::initialize(), Some(within));
    std::thread::sleep(Duration::from_millis(2_300));
    let Incoming::Answer { id, result } = next(&mut client) else {
        panic!("not an answer");
    };
    assert_eq!(id, asked);
    assert!(result.is_ok(), "{result:?}");
}

fn an_answer_without_its_number_is_for_the_only_request() {
    // Two wait: it could be for either.
    let (_folder, mut client, _) = start("unreadable");
    client.ask("nora/unanswered", json!({}), None);
    client.ask(method::INITIALIZE, session::initialize(), None);
    assert_eq!(client.next(Duration::from_millis(500)), None);
    let (_folder, mut client, _) = start("unreadable");
    let answer = ask(&mut client, method::INITIALIZE, session::initialize());
    let Err(Failure::Refused { code, message, .. }) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!((code, message.as_str()), (-32700, "what?"));
}

fn a_greeting_is_not_the_end() {
    let (_folder, mut client, _) = start("greeting");
    let result = ask(&mut client, method::INITIALIZE, session::initialize());
    assert_eq!(result.unwrap()["protocolVersion"], 1);
}

fn a_program_that_is_no_agent_is_given_up() {
    let (_folder, mut client, leash) = start("log");
    let last = ends(&mut client, End::NotTheProtocol);
    assert!(last.ends_with("[info] still not the protocol"));
    assert_eq!(last.lines().count(), 40);
    let start = Instant::now();
    drop(client);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(leash.is_stopped());
}

/// It wrote its answer, then stopped: the answer counts, however short the
/// looks at what came.
fn the_last_answer_of_an_agent_is_not_lost() {
    for round in 0..10 {
        let (_folder, mut client, _) = start("last-words");
        let asked = client.ask(method::PROMPT, json!({}), None);
        let start = Instant::now();
        let result = loop {
            assert!(start.elapsed() < LONG);
            if let Some(Incoming::Answer { id, result }) = client.next(Duration::ZERO) {
                assert_eq!(id, asked);
                break result;
            }
        };
        assert_eq!(result, Ok(json!("done")), "round {round}");
        ends(&mut client, End::Stopped);
    }
}

fn an_agent_that_asks_without_end_and_reads_nothing_is_stopped() {
    let (_folder, mut client, leash) = start("beggar");
    let no = "no".repeat(100_000);
    // 64 MiB of them wait at most; then come those it asked before.
    let mut refused = 0;
    loop {
        match next(&mut client) {
            Incoming::Request { id, .. } => client.refuse(id, UNKNOWN_METHOD, &no),
            Incoming::End { .. } => break,
            other => panic!("{other:?}"),
        }
        refused += 1;
        assert!(refused < 1_000 || leash.is_stopped(), "{refused} wait");
    }
    assert!(leash.is_stopped());
}

fn a_request_vyron_does_not_know_is_refused() {
    let (folder, client, _) = start("ok");
    client.refuse(json!("x"), UNKNOWN_METHOD, "no");
    drop(client);
    // On Windows, an agent let go may have had no time to read.
    if cfg!(unix) {
        let received: Value = serde_json::from_str(&folder.read("received.txt")).unwrap();
        let error = json!({ "code": -32601, "message": "no" });
        let expected = json!({ "jsonrpc": "2.0", "id": "x", "error": error });
        assert_eq!(received, expected);
    }
}

fn a_line_without_end_is_given_up() {
    let (_folder, mut client, _) = start("huge-line");
    let asked = client.ask(method::PROMPT, json!({}), None);
    let result = Err(Failure::Stopped);
    assert_eq!(next(&mut client), Incoming::Answer { id: asked, result });
    ends(&mut client, End::TooLarge);
}

fn a_crash_answers_what_waits_and_gives_its_last_words() {
    let (_folder, mut client, _) = start("crash");
    let first = client.ask(method::INITIALIZE, session::initialize(), Some(LONG));
    let second = client.ask(method::PROMPT, json!({}), None);
    for id in [first, second] {
        let result = Err(Failure::Stopped);
        assert_eq!(next(&mut client), Incoming::Answer { id, result });
    }
    let last = ends(&mut client, End::Stopped);
    assert!(
        last.ends_with("line 99\npanic: Nora was not found"),
        "{last}"
    );
    assert_eq!(last.lines().count(), 40);
    // What is asked after the end is answered too.
    let id = client.ask(method::PROMPT, json!({}), None);
    let result = Err(Failure::Stopped);
    assert_eq!(client.next(LONG), Some(Incoming::Answer { id, result }));
}

/// The output of a dead agent stays open as long as a program it started
/// holds it: the task would never end.
fn an_agent_that_dies_is_noticed_though_its_output_stays_open() {
    let (folder, mut client, _) = start("crash-with-another");
    let asked = client.ask(method::PROMPT, json!({}), None);
    let start = Instant::now();
    let result = Err(Failure::Stopped);
    assert_eq!(next(&mut client), Incoming::Answer { id: asked, result });
    assert!(start.elapsed() < Duration::from_secs(5));
    let last = ends(&mut client, End::Stopped);
    assert!(last.ends_with("panic: Nora was not found"), "{last}");
    // What it left behind goes with the client. On Windows, nothing leads
    // to it any more once the agent is dead.
    if cfg!(unix) {
        assert!(beats(&folder));
        drop(client);
        assert!(!beats(&folder), "a program was left behind");
    }
}

/// The same, and that program writes on it, as one that shows its progress.
fn an_agent_that_dies_is_noticed_though_something_writes_for_it() {
    let (_folder, mut client, _) = start("crash-with-dots");
    let asked = client.ask(method::PROMPT, json!({}), None);
    let start = Instant::now();
    let result = Err(Failure::Stopped);
    assert_eq!(next(&mut client), Incoming::Answer { id: asked, result });
    assert!(start.elapsed() < Duration::from_secs(10));
    ends(&mut client, End::Stopped);
}

fn the_last_words_of_an_agent_are_waited_for() {
    let (_folder, mut client, _) = start("late-words");
    let last = ends(&mut client, End::NotTheProtocol);
    assert!(last.ends_with("panic: Nora was not found"), "{last}");
}

/// It closed its input, and stays: it will never do what it is asked.
#[cfg(unix)]
fn an_agent_that_can_be_told_nothing_is_the_end() {
    let folder = Folder::new();
    let closed = r#"exec 0<&-; echo '{"method":"closed"}'; exec sleep 60"#;
    let launch = Launch {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), closed.into()],
        folder: folder.0.clone(),
        ..Launch::default()
    };
    let mut client = Client::start(&launch, &Leash::default()).unwrap();
    assert!(matches!(next(&mut client), Incoming::Notice { .. }));
    let asked = client.ask(method::PROMPT, json!({}), None);
    let result = Err(Failure::Stopped);
    assert_eq!(next(&mut client), Incoming::Answer { id: asked, result });
    ends(&mut client, End::Stopped);
}

/// Nothing leads a program of Windows to close its input this way.
#[cfg(windows)]
fn an_agent_that_can_be_told_nothing_is_the_end() {}

/// What it read no longer waits: a long talk is not an agent that is deaf.
fn an_agent_that_reads_can_be_told_a_lot() {
    let (_folder, mut client, _) = start("ok");
    let text = "x".repeat(1 << 20);
    for round in 0..80 {
        client.tell("words", json!(text));
        let result = ask(&mut client, method::INITIALIZE, session::initialize());
        assert!(result.is_ok(), "round {round}: {result:?}");
    }
}

fn what_an_agent_started_stops_with_it() {
    let (folder, mut client, leash) = start("with-another");
    ask(&mut client, method::INITIALIZE, session::initialize()).unwrap();
    assert!(beats(&folder));
    // At once, from another thread, as the window does.
    let window = std::thread::spawn(move || leash.kill());
    ends(&mut client, End::Stopped);
    window.join().unwrap();
    assert!(!beats(&folder), "a program was left behind");
}

fn an_agent_that_stays_is_stopped() {
    let (_folder, mut client, leash) = start("stubborn");
    ask(&mut client, method::INITIALIZE, session::initialize()).unwrap();
    let start = Instant::now();
    drop(client);
    assert!(leash.is_stopped());
    let took = start.elapsed();
    // Except on Windows, where what it started would no longer be found.
    let time = took >= Duration::from_millis(900);
    assert!(time || cfg!(windows), "it had time: {took:?}");
    assert!(took < Duration::from_secs(10), "{took:?}");
}

fn an_agent_that_does_not_read_holds_nobody_back() {
    let (_folder, mut client, _) = start("deaf");
    let start = Instant::now();
    let text = "x".repeat(1 << 20);
    for _ in 0..8 {
        client.tell("words", json!(text));
    }
    assert_eq!(client.next(Duration::ZERO), None);
    drop(client);
    assert!(start.elapsed() < Duration::from_secs(10));
}

fn a_flood_waits_and_nothing_is_lost() {
    let (_folder, mut client, _) = start("flood");
    // More than what may wait: the agent is held back in the meantime.
    std::thread::sleep(Duration::from_millis(300));
    for i in 0..5_000 {
        let Incoming::Notice { params, .. } = next(&mut client) else {
            panic!("not a notice");
        };
        assert_eq!(params, i);
    }
    // Dropped in the middle of another, it stops all the same.
    let (_folder, client, _) = start("flood");
    let start = Instant::now();
    drop(client);
    assert!(start.elapsed() < Duration::from_secs(5));
}

fn a_leash_pulled_before_the_start_starts_nothing() {
    let folder = Folder::new();
    let leash = Leash::default();
    assert!(!leash.is_stopped());
    leash.kill();
    for _ in 0..20 {
        assert!(Client::start(&launch("stubborn", &folder.0), &leash).is_err());
    }
    // Nor does one that serves, whose agent goes on, or that already did.
    let (_other, mut client, leash) = start("ok");
    assert!(Client::start(&launch("ok", &folder.0), &leash).is_err());
    ask(&mut client, method::INITIALIZE, session::initialize()).unwrap();
    assert!(!leash.is_stopped());
    drop(client);
    assert!(Client::start(&launch("ok", &folder.0), &leash).is_err());
    // None of them ran, not even for a moment.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(folder.read("starts.txt"), "");
}

fn an_agent_gets_only_the_variables_meant_for_it() {
    let folder = Folder::new();
    let mut launch = launch("variables", &folder.0);
    launch.without = vec!["NORA_API_KEY".into(), "NORA_AGENT".into()];
    launch.with = vec![("NORA_AGENT".into(), "asks".into())];
    let mut client = Client::start(&launch, &Leash::default()).unwrap();
    let Incoming::Notice { params, .. } = next(&mut client) else {
        panic!("not a notice");
    };
    let there = params["folder"].as_str().unwrap();
    assert_eq!(Path::new(there).canonicalize().unwrap(), folder.0);
    // As programs write it, on Windows too.
    let here = there.to_owned();
    assert!(!here.starts_with(r"\\?\"));
    let got = |name: &str| params["variables"][name].as_str();
    assert_eq!(got("NORA_CITY"), Some("Lyon"), "the others are kept");
    assert_eq!(got("NORA_API_KEY"), None);
    assert_eq!(got("NORA_AGENT"), Some("asks"));
    // Nothing leads back to where VYRON is.
    assert_eq!(got("PWD"), Some(here.as_str()));
    assert_eq!(got("OLDPWD"), None);
    for name in GIT {
        assert_eq!(got(name), None, "{name}");
    }
    let above = Path::new(&here).parent().unwrap().to_str();
    assert_eq!(got("GIT_CEILING_DIRECTORIES"), above);
    // Its programs come first from beside it, and never from the folder.
    let path = params["variables"].as_object().unwrap().iter();
    let path = path.filter(|(name, _)| name.eq_ignore_ascii_case("path"));
    let path: Vec<_> = path.map(|(_, value)| value.as_str().unwrap()).collect();
    let path: Vec<PathBuf> = std::env::split_paths(path[0]).collect();
    let beside = std::env::current_exe().unwrap();
    assert_eq!(path[0], beside.parent().unwrap());
    assert!(path.iter().all(|p| p.is_absolute()), "{path:?}");
    // Opened from the desktop, VYRON lacks some that a terminal has.
    for folder in vyron_core::process::usual_folders() {
        assert!(path.contains(&folder), "{folder:?}");
    }
}

/// What would lead Git to the repository VYRON was started from.
const GIT: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_NAMESPACE",
];

/// Runs the program again with these variables, set before any thread is.
fn with_variables() {
    if std::env::var_os("NORA_CITY").is_some() {
        return;
    }
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    path.push(if cfg!(windows) { ";.;bin" } else { ":.::bin" });
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(std::env::args_os().skip(1))
        .env("NORA_CITY", "Lyon")
        .env("NORA_API_KEY", "not for the agent")
        .env("NORA_AGENT", "free")
        .envs(GIT.map(|name| (name, "elsewhere")))
        .env("OLDPWD", "elsewhere")
        .env("PATH", path)
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}

macro_rules! tests {
    ($($name:ident),* $(,)?) => { vec![$((stringify!($name), $name as fn())),*] };
}

/// Opens the server of this scenario.
fn open(scenario: &str) -> (Folder, Result<Tools, Problem>) {
    let folder = Folder::new();
    let tools = Tools::open(&launch(scenario, &folder.0), &Leash::default(), &|| false);
    (folder, tools)
}

fn a_server_gives_its_tools_whichever_way_it_opens() {
    for scenario in ["tools", "tools-alone"] {
        let (folder, server) = open(scenario);
        let mut server = server.unwrap();
        let names: Vec<_> = server.tools().iter().map(|t| t.name.as_str()).collect();
        // The first one of a name, and none that is not a name.
        assert_eq!(names, ["find_order", "ask", "slow"], "{scenario}");
        assert_eq!(server.tools()[0].about, "Finds an order of Nora");
        assert_eq!(server.tools()[0].takes["type"], "object");
        assert_eq!(server.tools()[2].about, "Waits");

        let mut call = |tool: &str, arguments| server.call(tool, &arguments, LONG, &|| false);
        let found = call("find_order", json!({ "id": 12 })).unwrap();
        // What is not a text is only named.
        assert_eq!(found.text, "Order 12\n[image]\n[resource_link: shop://12]");
        assert!(!found.failed);
        assert!(call("find_order", json!({ "id": 0 })).unwrap().failed);
        assert_eq!(call("numbers", json!({})).unwrap().text, "{\"n\":3}");
        // It asks for the model of the person, which is not lent; it is there.
        assert_eq!(call("ask", json!({})).unwrap().text, "{} false");
        let refused = call("none", json!({})).unwrap_err();
        assert_eq!(refused, Problem::Refused("Unknown tool".into()));
        drop(server);
        let told = folder.read("received.txt");
        assert_eq!(
            told.contains("notifications/initialized"),
            scenario == "tools"
        );
    }
}

fn a_server_that_fails_says_why_and_holds_nobody() {
    let (_folder, closed) = open("tools-closed");
    let Err(why) = closed else { panic!("open") };
    assert_eq!(why, Problem::Refused("no token for Nora".into()));
    let (_folder, old) = open("tools-old");
    assert_eq!(old.err(), Some(Problem::OtherVersion));
    let (_folder, gone) = open("crash");
    let Some(Problem::Gone(last)) = gone.err() else {
        panic!("not gone");
    };
    assert!(last.contains("Nora was not found"), "{last}");
    let nothing = Launch {
        program: std::env::temp_dir().join("no-such-program"),
        ..launch("tools", &std::env::temp_dir())
    };
    let nothing = Tools::open(&nothing, &Leash::default(), &|| false);
    assert!(matches!(nothing.err(), Some(Problem::NotStarted(_))));

    let (folder, server) = open("tools");
    let mut server = server.unwrap();
    let soon = Duration::from_millis(300);
    let slow = server.call("slow", &json!({}), soon, &|| false);
    assert_eq!(slow, Err(Problem::TooLong(soon)));
    // It is told, and still answers.
    let found = server.call("find_order", &json!({ "id": 1 }), LONG, &|| false);
    assert!(found.unwrap().text.starts_with("Order 1"));
    assert!(
        folder
            .read("received.txt")
            .contains("notifications/cancelled")
    );
    let gone = server.call("crash", &json!({}), LONG, &|| false);
    assert!(matches!(gone, Err(Problem::Gone(last)) if last.contains("Nora")));
    // Once more: it is still gone, and nothing waits.
    let start = Instant::now();
    let gone = server.call("find_order", &json!({ "id": 1 }), LONG, &|| false);
    assert!(matches!(gone, Err(Problem::Gone(_))));
    assert!(start.elapsed() < LONG / 2);
}

fn a_server_is_left_at_once_when_the_person_stops() {
    let folder = Folder::new();
    let start = Instant::now();
    let stop = || start.elapsed() > Duration::from_millis(300);
    let hung = Tools::open(&launch("tools-hang", &folder.0), &Leash::default(), &stop);
    assert_eq!(hung.err(), Some(Problem::Stopped));
    assert!(start.elapsed() < LONG / 2);
}

fn main() {
    fake::serve_if_asked();
    with_variables();
    let tests: Vec<(&str, fn())> = tests![
        a_whole_task_goes_through,
        an_agent_that_does_not_answer_is_given_up,
        an_answer_after_its_time_is_dropped,
        an_answer_in_time_counts_even_looked_at_late,
        an_answer_without_its_number_is_for_the_only_request,
        a_greeting_is_not_the_end,
        a_program_that_is_no_agent_is_given_up,
        a_line_without_end_is_given_up,
        the_last_answer_of_an_agent_is_not_lost,
        an_agent_that_asks_without_end_and_reads_nothing_is_stopped,
        a_request_vyron_does_not_know_is_refused,
        a_crash_answers_what_waits_and_gives_its_last_words,
        an_agent_that_dies_is_noticed_though_its_output_stays_open,
        an_agent_that_dies_is_noticed_though_something_writes_for_it,
        the_last_words_of_an_agent_are_waited_for,
        an_agent_that_can_be_told_nothing_is_the_end,
        an_agent_that_reads_can_be_told_a_lot,
        what_an_agent_started_stops_with_it,
        an_agent_that_stays_is_stopped,
        an_agent_that_does_not_read_holds_nobody_back,
        a_flood_waits_and_nothing_is_lost,
        a_leash_pulled_before_the_start_starts_nothing,
        an_agent_gets_only_the_variables_meant_for_it,
        a_server_gives_its_tools_whichever_way_it_opens,
        a_server_that_fails_says_why_and_holds_nobody,
        a_server_is_left_at_once_when_the_person_stops,
    ];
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
            println!(
                "test {name} ... ok ({:.1} s)",
                start.elapsed().as_secs_f32()
            );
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
