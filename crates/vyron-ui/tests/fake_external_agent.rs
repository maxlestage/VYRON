//! An agent that is a program of its own, from the request to the changes
//! accepted, in the whole window: the project changes only by what the
//! person accepted, and nothing starts where it should not.
//!
//! This test program is also the agent (see `fake`): it runs without the
//! test harness, so that what it writes is only the protocol.

#[path = "../../vyron-agent/tests/fake/mod.rs"]
mod fake;
#[path = "../../vyron-agent/tests/fake_server/mod.rs"]
mod fake_server;
#[path = "../../vyron-git/tests/online/host.rs"]
#[allow(dead_code)]
mod host;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Locale};
use vyron_journal::{Book, Entry, Search, What, Who};
use vyron_settings::{AutoSave, ExternalAgent, Paths, Settings, State, ToolServer};
use vyron_ui::{Dialogs, Options, Workbench};

type Window = Harness<'static, Workbench>;

/// A name that says whose agent it is, and nobody's.
const AGENT: &str = "Agent of Nora";
/// Another one.
const SECOND: &str = "Agent of the shop";
/// The button that stops the answer: there as long as something is at work.
const STOP: &str = "Stop the answer";
/// With the space after its icon: the box of a file says the same.
const WRITE: &str = "  Write what is accepted";
const START: &str = "Start Agent of Nora";
const KEPT: &str = "Nothing was started. Your request is waiting for you below.";
const CART: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n";

/// Two projects, the folders of VYRON and one for the agent to write what it
/// saw, removed at the end.
struct Bench {
    dir: PathBuf,
    shop: PathBuf,
    other: PathBuf,
    seen: PathBuf,
}

impl Bench {
    /// With an agent that does this when it is asked.
    fn new(turn: Value) -> Bench {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("vyron-ui-external-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let bench = Bench {
            shop: dir.join("shop"),
            other: dir.join("other"),
            seen: dir.join("seen"),
            dir,
        };
        std::fs::create_dir_all(&bench.seen).unwrap();
        bench.put("shop/src/cart.rs", CART);
        bench.put("shop/README.md", "# Shop\n");
        bench.put("other/notes.md", "# Notes\n");
        bench.script(json!({ "turn": turn }));
        bench
    }

    fn put(&self, path: &str, text: &str) {
        let full = self.dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }

    fn text(&self, path: &str) -> String {
        std::fs::read_to_string(self.dir.join(path)).unwrap_or_default()
    }

    /// What the agent does from now on.
    fn script(&self, script: Value) {
        self.put("seen/script.json", &script.to_string());
    }

    /// How many times it was started.
    fn starts(&self) -> usize {
        self.text("seen/starts.txt").lines().count()
    }

    /// The messages it was sent by this method.
    fn received(&self, method: &str) -> Vec<Value> {
        let text = self.text("seen/received.txt");
        let all = text
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap());
        all.filter(|m| m["method"] == method).collect()
    }

    /// The words of the last request it was sent.
    fn prompt(&self) -> String {
        let last = self.received("session/prompt").pop().unwrap();
        let parts = last["params"]["prompt"].as_array().unwrap().clone();
        let parts = parts.iter().filter_map(|p| p["text"].as_str());
        parts.collect::<Vec<_>>().join("\n")
    }

    fn paths(&self) -> Paths {
        Paths::under(&self.dir.join("config"), &self.dir.join("data"))
    }

    /// What the journal of the AI holds by now, the oldest first.
    fn journal(&self) -> Vec<Entry> {
        let search = Search {
            most: 500,
            ..Search::default()
        };
        let lines = Book::open(&self.paths().ai_journal).and_then(|b| b.read(&search));
        let lines = lines.unwrap_or_default().into_iter().rev();
        lines.map(|l| l.entry).collect()
    }

    /// The copies there now.
    fn copies(&self) -> usize {
        std::fs::read_dir(self.paths().agent_copies).map_or(0, Iterator::count)
    }

    /// The agent, as the settings say it.
    fn agent(&self) -> ExternalAgent {
        ExternalAgent {
            name: AGENT.into(),
            program: std::env::current_exe().unwrap().to_str().unwrap().into(),
            args: vec![fake::ARG.into(), self.seen.to_str().unwrap().into()],
            keep: Vec::new(),
            asks: vec!["ask".into()],
            lends: true,
        }
    }

    /// A window on the first project, the agent chosen, its panel open.
    fn open(&self) -> Window {
        self.open_with(|_| {})
    }

    fn open_with(&self, change: impl FnOnce(&mut Options)) -> Window {
        self.window(change, vec![self.agent()], vec2(1400.0, 2400.0))
    }

    /// A window with these agents in the settings, the first one chosen.
    fn window(
        &self,
        change: impl FnOnce(&mut Options),
        agents: Vec<ExternalAgent>,
        size: egui::Vec2,
    ) -> Window {
        let mut options = Options {
            paths: Some(self.paths()),
            folder: Some(self.shop.clone()),
            ..Options::default()
        };
        change(&mut options);
        let mut wb = Workbench::new(options);
        wb.change_settings(|s| {
            s.appearance.locale = Some(Locale::En);
            s.editor.cursor_blink = false;
            // Nobody answers there: no model is asked anything.
            s.ai.provider = "custom".into();
            let nowhere = "http://127.0.0.1:9/v1".to_owned();
            s.ai.addresses.insert("custom".into(), nowhere);
            if s.ai.external.is_empty() {
                s.ai.agent = agents.first().map_or(String::new(), |a| a.name.clone());
                s.ai.external = agents;
            }
        });
        let mut h = Harness::builder()
            .with_size(size)
            .with_step_dt(1.0 / 10.0)
            .with_max_steps(32)
            .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
        h.step();
        h.state_mut().run(CommandId::AskAssistant);
        settle(&mut h, 100);
        // The button of the panel, and not the tasks of an agent.
        let button = |n: &egui_kittest::Node<'_>| {
            let label = n.accesskit_node().label().unwrap_or_default();
            label.ends_with("  Agent")
        };
        let agent = h.query_all(by().label_contains("Agent")).find(button);
        // Not where it is on screen: the models asked for, once there, can
        // move it between the press and the release.
        agent.expect("the button of the agent").click_accesskit();
        settle(&mut h, 100);
        h
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Draws until `done`, for at most twenty seconds.
fn until(h: &mut Window, what: &str, done: impl Fn(&Window) -> bool) {
    let start = Instant::now();
    while !done(h) {
        if start.elapsed() > Duration::from_secs(20) {
            panic!("waited too long: {what}\n{}", texts(h).join("\n"));
        }
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Draws for a while, and at least as many frames as it takes when nothing
/// slows the computer: a panel that opens is then at its place.
fn settle(h: &mut Window, millis: u64) {
    let start = Instant::now();
    let mut frames = 0;
    while start.elapsed() < Duration::from_millis(millis) || frames < millis / 10 {
        h.step();
        frames += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// All that is said on screen.
fn texts(h: &Window) -> Vec<String> {
    let all = h.query_all(by().predicate(|_| true));
    let said = all.filter_map(|n| {
        let node = n.accesskit_node();
        node.label().or(node.value())
    });
    said.filter(|text| !text.trim().is_empty()).collect()
}

fn shows(h: &Window, text: &str) -> bool {
    h.query_all(by().label_contains(text)).next().is_some()
}

/// Clicks what says this, the last one: the turns go down. What it writes is
/// written after.
#[track_caller]
fn click(h: &mut Window, text: &str) {
    // Once it is at its place, and not while something moves it.
    let place = |h: &Window| {
        h.query_all(by().label_contains(text))
            .last()
            .map(|n| n.rect())
    };
    let mut last = place(h);
    for _ in 0..50 {
        h.step();
        let now = place(h);
        if now == last {
            break;
        }
        last = now;
    }
    match h.query_all(by().label_contains(text)).last() {
        Some(node) => node.click(),
        None => panic!("nothing says {text:?}\n{}", texts(h).join("\n")),
    }
    for _ in 0..3 {
        h.step();
    }
    until(h, "the files", |h| !h.state().agent_writes());
}

/// Whether a field holds this text, and no other.
fn field(h: &Window, text: &str) -> bool {
    h.query_all(by().role(Role::MultilineTextInput))
        .any(|n| n.accesskit_node().value().as_deref() == Some(text))
}

/// Types in the question.
fn typed(h: &mut Window, text: &str) {
    h.state_mut().run(CommandId::AskAssistant);
    h.step();
    h.step();
    h.event(Event::Text(text.into()));
    h.step();
}

/// Sends a request: the frame after, it is on its way.
fn ask(h: &mut Window, text: &str) {
    typed(h, text);
    h.key_press(Key::Enter);
    h.step();
}

/// Sends what is in the field, given back.
fn again(h: &mut Window) {
    h.state_mut().run(CommandId::AskAssistant);
    h.step();
    h.step();
    h.key_press(Key::Enter);
    h.step();
}

/// The field of this name: its text is replaced.
#[track_caller]
fn fill_in(h: &mut Window, name: &str, text: &str) {
    let is_field = |n: &egui_kittest::Node<'_>| {
        let role = n.accesskit_node().role();
        matches!(role, Role::TextInput | Role::MultilineTextInput)
    };
    let field = |h: &Window, does: fn(&egui_kittest::Node<'_>)| {
        let field = h.query_all(by().label(name)).find(is_field);
        does(&field.unwrap_or_else(|| panic!("no field {name:?}")));
    };
    // The window of the settings may be less tall than what it holds.
    field(h, |n| n.scroll_to_me());
    settle(h, 300);
    field(h, |n| n.click());
    h.step();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(text.into()));
    h.step();
    h.step();
}

/// Waits until nothing is at work any more.
fn over(h: &mut Window) {
    until(h, "the end", |h| !shows(h, STOP));
    settle(h, 50);
}

/// Asks, and says yes to the agent, for the first time.
fn ask_and_agree(h: &mut Window, text: &str) {
    ask(h, text);
    until(h, "the card", |h| shows(h, START));
    click(h, START);
}

/// The person types this at the start of the document on screen.
fn type_in(h: &mut Window, text: &str) {
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(0, false);
    doc.buffer.insert(text);
}

fn open_file(h: &mut Window, path: PathBuf) {
    h.state_mut().open_path(path.clone());
    until(h, "the file", |h| {
        let doc = h.state().active_document();
        doc.is_some_and(|d| d.path.as_ref() == Some(&path))
    });
}

fn write(path: &str, text: &str) -> Value {
    json!({ "write": path, "text": text })
}

fn say(text: &str) -> Value {
    json!({ "tell": { "sessionUpdate": "agent_message_chunk",
                      "content": { "type": "text", "text": text } } })
}

/// The agent asks to run this, and then does `then`.
fn ask_to_run(line: &str, then: Value) -> Value {
    let options = json!([
        { "optionId": "once", "name": "Once", "kind": "allow_once" },
        { "optionId": "no", "name": "No", "kind": "reject_once" },
    ]);
    let tool = json!({ "toolCallId": "t1", "title": "Tests", "kind": "execute",
                       "rawInput": { "command": line } });
    json!({ "ask": [{ "sessionId": "nora-1", "toolCall": tool, "options": options }],
            "then": then })
}

// ── From the request to the changes ─────────────────────────────────────

fn from_the_request_to_the_changes_accepted() {
    let both = CART.replace("one", "ONE").replace("nine", "NINE");
    let bench = Bench::new(json!([
        say("I look at the basket."),
        ask_to_run("cargo test", json!([write("src/cart.rs", &both)])),
        say("Both ends are done."),
    ]));
    let mut h = bench.open();
    ask(&mut h, "Shout both ends");
    // Before the first time: what it can do, and what it is given.
    until(&mut h, "the card", |h| shows(h, START));
    assert!(shows(&h, "Before starting Agent of Nora"));
    assert!(shows(&h, "The copy protects your project"));
    settle(&mut h, 200);
    assert_eq!(bench.starts(), 0, "nothing starts before the yes");
    assert_eq!(bench.copies(), 0);
    click(&mut h, START);

    until(&mut h, "the question", |h| {
        shows(h, "asks for your permission")
    });
    assert!(shows(&h, "cargo test"));
    settle(&mut h, 200);
    click(&mut h, "Allow this time");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    assert!(shows(&h, "Both ends are done."));
    assert!(shows(&h, "Mode: Ask first"));
    assert_eq!(
        bench.text("shop/src/cart.rs"),
        CART,
        "nothing is written yet"
    );
    assert!(bench.prompt().contains("Shout both ends"));

    // One piece is refused.
    if !shows(&h, "Piece 2 of 2") {
        click(&mut h, "src/cart.rs  ");
    }
    click(&mut h, "Piece 2 of 2");
    click(&mut h, WRITE);
    let accepted = CART.replace("one", "ONE");
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/src/cart.rs"), accepted);
    settle(&mut h, 100);
    click(&mut h, "Undo all");
    until(&mut h, "the undo", |h| shows(h, "undone"));
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    assert_eq!(bench.copies(), 0, "the copy does not outlive its turn");

    // All of it is in the journal, once written there.
    until(&mut h, "the journal", |_| {
        bench
            .journal()
            .last()
            .is_some_and(|e| e.what == What::Undone)
    });
    let entries = bench.journal();
    let agent = Who::External(AGENT.into());
    let steps = [
        (Who::Person, What::Asked, "", None),
        (agent.clone(), What::Question, "cargo test", None),
        (Who::Person, What::Answered, "cargo test", Some(true)),
        (agent.clone(), What::Changed, "src/cart.rs", None),
        (agent, What::Ended, "", None),
        (Who::Person, What::Accepted, "src/cart.rs", None),
        (Who::Person, What::Undone, "src/cart.rs", None),
    ];
    let mut from = 0;
    for (who, what, on, ok) in steps {
        let same = |e: &Entry| e.who == who && e.what == what && e.on.contains(on) && e.ok == ok;
        let found = entries[from..].iter().position(same);
        from += 1 + found.unwrap_or_else(|| panic!("{what:?} {on} in {entries:#?}"));
    }
    assert_eq!(entries[0].said, "Shout both ends");
    assert!(entries.iter().all(|e| e.task == entries[0].task));
}

fn what_vyron_understands_is_lent_unless_the_person_says_no() {
    let call = |tool: &str| {
        json!({ "jsonrpc": "2.0", "id": tool, "method": "tools/call",
            "params": { "name": tool, "arguments": {} } })
    };
    let asks = [call("test_results"), call("dependencies")];
    let bench = Bench::new(json!([{ "server": asks }, say("I looked.")]));
    let lock = "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.1\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";
    bench.put("shop/Cargo.lock", lock);
    bench.put(
        "shop/Cargo.toml",
        "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1.0.1\"\n",
    );
    let mut h = bench.open();
    ask_and_agree(&mut h, "Look at the shop");
    over(&mut h);
    let servers = &bench.received("session/new")[0]["params"]["mcpServers"];
    assert_eq!(servers.as_array().unwrap().len(), 1);
    assert_eq!(servers[0]["name"], "vyron");
    let said = std::fs::read_to_string(bench.seen.join("server.txt")).unwrap();
    assert!(said.contains("serde 1.0.1"), "{said}");
    assert!(said.contains("tests"), "{said}");
    assert!(bench.prompt().contains("The editor lends you tools"));
    // What it reads was beside the copy, and went with it.
    assert_eq!(bench.copies(), 0);
    // The box is off: nothing is lent, and no new agreement is needed.
    bench.script(json!({ "turn": [say("Alone.")] }));
    h.state_mut()
        .change_settings(|s| s.ai.external[0].lends = false);
    ask(&mut h, "Again");
    over(&mut h);
    let new = bench.received("session/new");
    assert_eq!(new.len(), 2);
    assert_eq!(new[1]["params"]["mcpServers"], json!([]));
    assert!(!bench.prompt().contains("The editor lends you tools"));
}

/// A server of tools of the person, that this program is too.
fn tool_server(bench: &Bench, external: bool) -> ToolServer {
    let notes = bench.seen.to_str().unwrap();
    ToolServer {
        name: "Tickets".into(),
        program: std::env::current_exe().unwrap().to_str().unwrap().into(),
        args: vec![fake_server::ARG.into(), notes.into(), "shop".into()],
        keep: vec!["NORA_KEPT".into()],
        on: true,
        external,
    }
}

fn a_server_of_tools_goes_only_to_the_agents_it_was_given_to() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    let t = h.state().strings();
    let server = tool_server(&bench, false);
    h.state_mut()
        .change_settings(|s| s.ai.put_server(None, server));
    ask(&mut h, "Say hello");
    until(&mut h, "the card", |h| shows(h, START));
    assert!(!shows(&h, "Tickets"), "nothing is said of it");
    click(&mut h, START);
    over(&mut h);
    let servers = |i: usize| bench.received("session/new")[i]["params"]["mcpServers"].clone();
    assert_eq!(servers(0).as_array().unwrap().len(), 1);
    // The box is ticked: it is one more program that starts, and a new
    // agreement says it.
    let server = tool_server(&bench, true);
    h.state_mut()
        .change_settings(|s| s.ai.put_server(Some("Tickets"), server));
    ask(&mut h, "Again");
    until(&mut h, "the card", |h| shows(h, t.xa_agree_changed));
    assert!(shows(&h, &t.xa_agree_servers.replace("{}", "Tickets")));
    click(&mut h, START);
    over(&mut h);
    let given = servers(1);
    assert_eq!(given.as_array().unwrap().len(), 2);
    assert_eq!(given[1]["name"], "Tickets");
    let variable = json!([{ "name": "NORA_KEPT", "value": KEPT_VALUE }]);
    assert_eq!(given[1]["env"], variable);
    assert_eq!(bench.text("seen/server.txt"), "", "VYRON did not start it");
}

fn a_server_of_tools_is_added_tried_and_used() {
    let bench = Bench::new(json!([]));
    let mut h = bench.window(|_| {}, Vec::new(), vec2(1400.0, 2400.0));
    let t = h.state().strings();
    new_agent(&mut h);
    let cancel = h.query_all(by().label(t.cancel)).last();
    cancel.expect("the button that gives up").click();
    settle(&mut h, 100);
    reach(&mut h, t.ts_add);
    settle(&mut h, 100);
    let server = tool_server(&bench, false);
    fill_in(&mut h, t.xa_name, &server.name);
    fill_in(&mut h, t.xa_program, &server.program);
    fill_in(&mut h, t.xa_args, &server.args.join("\n"));
    check(&mut h, "It answers. Its tools (3): find_order, write, wait");
    // Its trial used no tool, and it is not running any more.
    let notes = bench.text("seen/server.txt");
    assert!(
        notes.starts_with("start ") && !notes.contains("call"),
        "{notes}"
    );
    save_agent(&mut h);
    settle(&mut h, 100);
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    let server = ToolServer {
        keep: Vec::new(),
        ..server
    };
    assert_eq!(kept.servers, [server]);
    close_settings(&mut h);

    // A mission of the agent of VYRON uses it, once the person agrees.
    let uses = json!({ "tool": "server_tool", "server": "Tickets", "name": "find_order",
        "arguments": { "name": "Nora" } });
    let address = model(vec![
        uses,
        json!({ "tool": "finish", "summary": "All found." }),
    ]);
    h.state_mut().change_settings(|s| {
        s.ai.addresses.insert("custom".into(), address);
        s.ai.models.insert("custom".into(), "tiny".into());
        s.ai.agent_review = false;
    });
    settle(&mut h, 100);
    ask(&mut h, "Find the order of Nora");
    until(&mut h, "the question", |h| {
        shows(h, "“find_order” of Tickets")
    });
    assert!(shows(&h, "Tickets · tools: 3"));
    assert!(shows(&h, "\"name\": \"Nora\""));
    assert!(!bench.text("seen/server.txt").contains("call"));
    click(&mut h, "Allow");
    until(&mut h, "the end", |h| shows(h, "All found."));
    over(&mut h);
    let notes = bench.text("seen/server.txt");
    assert!(
        notes.contains("call find_order {\"name\":\"Nora\"}"),
        "{notes}"
    );
    let journal = bench.journal();
    let used = |e: &Entry| e.what == What::Did && e.on == "find_order (Tickets)";
    assert!(journal.iter().any(used), "{journal:?}");
}

/// A model that gives each action in turn, to whoever does not ask which
/// models there are: its address.
fn model(actions: Vec<Value>) -> String {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", server.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut actions = actions.into_iter();
        for socket in server.incoming() {
            let mut socket = socket.unwrap();
            let (mut all, mut buf) = (Vec::new(), [0u8; 8192]);
            let text = loop {
                let n = socket.read(&mut buf).unwrap_or(0);
                all.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&all).into_owned();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let head = head.to_lowercase();
                    let mut lines = head.lines();
                    let length = lines.find_map(|l| l.strip_prefix("content-length:"));
                    body.len() >= length.map_or(0, |l| l.trim().parse().unwrap())
                });
                if n == 0 || whole {
                    break text;
                }
            };
            let (kind, body) = if text.starts_with("GET ") {
                let models = json!({ "data": [{ "id": "tiny" }] });
                ("application/json", models.to_string())
            } else {
                let action = actions.next().unwrap_or_default();
                let reply = format!("```json\n{action}\n```");
                let piece = json!({ "choices": [{ "delta": { "content": reply } }] });
                let body = format!("data: {piece}\n\ndata: [DONE]\n\n");
                ("text/event-stream", body)
            };
            let length = body.len();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nConnection: close");
            let _ = write!(socket, "{head}\r\nContent-Length: {length}\r\n\r\n{body}");
        }
    });
    address
}

fn who_agreed_before_anything_was_lent_is_asked_again() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    h.state_mut()
        .change_settings(|s| s.ai.external[0].lends = false);
    ask_and_agree(&mut h, "Say hello");
    over(&mut h);
    h.state_mut()
        .change_settings(|s| s.ai.external[0].lends = true);
    let t = h.state().strings();
    ask(&mut h, "Again");
    until(&mut h, "the card", |h| shows(h, t.xa_agree_changed));
    assert!(shows(&h, t.xa_agree_lends));
    assert_eq!(bench.received("session/new").len(), 1);
}

fn what_the_agent_is_given_is_told() {
    let bench = Bench::new(json!([say("Done.")]));
    std::fs::write(bench.shop.join("AGENTS.md"), "Two spaces.\n").unwrap();
    std::fs::write(bench.shop.join(".env"), "SHOP=paper\n").unwrap();
    let mut h = bench.open();
    // The file open is private: its name goes, and nothing of it.
    open_file(&mut h, bench.shop.join(".env"));
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "the answer", |h| shows(h, "Done."));
    until(&mut h, "what was sent", |h| {
        shows(h, "Sent to the AI with your question: 2")
    });
    assert!(bench.prompt().contains("Two spaces.") && !bench.prompt().contains("paper"));
    click(&mut h, "Sent to the AI with your question: 2");
    settle(&mut h, 200);
    let t = vyron_core::i18n::Locale::En.strings();
    assert!(shows(&h, t.sent_rules) && shows(&h, t.sent_private));
}

fn the_sentence_comes_once_for_each_agent() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    ask(&mut h, "Say hello");
    until(&mut h, "the card", |h| shows(h, START));
    click(&mut h, "Cancel");
    assert!(!shows(&h, START));
    assert!(field(&h, "Say hello"));
    again(&mut h);
    until(&mut h, "the card", |h| shows(h, START));

    // The settings change under the card: it is shown again, up to date.
    h.state_mut().change_settings(|s| {
        s.ai.external[0].keep = vec!["NORA_KEY".into()];
    });
    click(&mut h, START);
    settle(&mut h, 200);
    assert!(shows(&h, START));
    assert!(shows(&h, "changed since you last agreed"));
    assert!(h.state().remembered().external_agreed.is_empty());
    assert_eq!(bench.starts(), 0);
    click(&mut h, START);
    until(&mut h, "the answer", |h| shows(h, "Done."));
    over(&mut h);
    assert_eq!(bench.starts(), 1);

    // Then no more, in another window either.
    ask(&mut h, "Say it again");
    until(&mut h, "the second turn", |_| bench.starts() == 2);
    over(&mut h);
    drop(h);
    let mut h = bench.open();
    ask(&mut h, "And again");
    until(&mut h, "the third turn", |_| bench.starts() == 3);
    over(&mut h);

    // Another program does.
    h.state_mut().change_settings(|s| {
        s.ai.external[0].args.push("--fast".into());
    });
    ask(&mut h, "Faster");
    until(&mut h, "the card", |h| shows(h, START));
    assert!(shows(&h, "changed since you last agreed"));
    // A mode is not one.
    click(&mut h, START);
    until(&mut h, "the fourth turn", |_| bench.starts() == 4);
    over(&mut h);
    h.state_mut()
        .change_settings(|s| s.ai.external[0].asks.push("plan".into()));
    ask(&mut h, "Once more");
    until(&mut h, "the fifth turn", |_| bench.starts() == 5);
    over(&mut h);
}

// ── What does not start ─────────────────────────────────────────────────

fn nothing_starts_in_a_folder_not_trusted() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open_with(|o| o.trust_folders = true);
    assert!(h.state().is_restricted());
    ask(&mut h, "Say hello");
    until(&mut h, "the reason", |h| {
        shows(h, "An external agent can run what")
    });
    assert!(shows(&h, KEPT));
    assert!(field(&h, "Say hello"));
    assert!(!shows(&h, START));
    settle(&mut h, 200);
    assert_eq!(bench.starts(), 0);
    // The button of the card: the last one, the explorer has its own.
    let trust = vyron_core::Locale::En
        .strings()
        .command(CommandId::TrustFolder);
    let buttons: Vec<_> = h.query_all(by().label_contains(trust)).collect();
    let right = |n: &egui_kittest::Node<'_>| n.rect().left() > 900.0;
    buttons.into_iter().rfind(right).unwrap().click();
    settle(&mut h, 100);
    assert!(!h.state().is_restricted());
    assert!(!shows(&h, KEPT));
    again(&mut h);
    until(&mut h, "the card", |h| shows(h, START));
    click(&mut h, START);
    until(&mut h, "the answer", |h| shows(h, "Done."));
    assert_eq!(bench.starts(), 1);
}

fn nothing_starts_without_a_folder_nor_without_its_program() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open_with(|o| o.folder = None);
    ask(&mut h, "Say hello");
    until(&mut h, "the reason", |h| shows(h, "Open a folder"));
    assert!(field(&h, "Say hello"));
    h.state_mut().open_folder(bench.shop.clone());
    settle(&mut h, 100);
    assert!(!shows(&h, KEPT), "it was for the window without a project");
    let gone = bench.dir.join("gone").to_str().unwrap().to_owned();
    h.state_mut()
        .change_settings(|s| s.ai.external[0].program = gone);
    again(&mut h);
    until(&mut h, "the reason", |h| shows(h, "cannot be found"));
    assert!(shows(&h, "Open the agent's settings"));
    assert!(field(&h, "Say hello"));
}

fn a_program_of_the_project_is_not_an_agent() {
    let bench = Bench::new(json!([say("Done.")]));
    bench.put("shop/tools/agent", "#!/bin/sh\n");
    let mut h = bench.open();
    let inside = bench.shop.join("tools/agent").to_str().unwrap().to_owned();
    let programs = vec![inside];
    #[cfg(unix)]
    let programs = {
        let link = bench.dir.join("agent-of-nora");
        std::os::unix::fs::symlink(bench.shop.join("tools/agent"), &link).unwrap();
        [programs, vec![link.to_str().unwrap().to_owned()]].concat()
    };
    ask(&mut h, "Say hello");
    until(&mut h, "the card", |h| shows(h, START));
    for program in programs {
        // Changed while its card is there: the card is no way in.
        h.state_mut()
            .change_settings(|s| s.ai.external[0].program = program);
        click(&mut h, START);
        until(&mut h, "the reason", |h| {
            shows(h, "would start with a file")
        });
        assert!(shows(&h, "tools/agent"));
        assert!(field(&h, "Say hello"));
        h.state_mut()
            .change_settings(|s| s.ai.external[0] = bench.agent());
        again(&mut h);
        until(&mut h, "the card", |h| shows(h, START));
    }
    // An argument that is a file of the project neither.
    h.state_mut()
        .change_settings(|s| s.ai.external[0].args.push("README.md".into()));
    click(&mut h, START);
    until(&mut h, "the reason", |h| {
        shows(h, "would start with a file")
    });
    assert!(shows(&h, "README.md"));
    assert_eq!(bench.starts(), 0);
}

/// Sends a request that waits for something, and opens the other project
/// before it is there: nothing starts, and the request is given back. What
/// it waits for can be there at once; the agent has then started, rightly,
/// and the request is sent again.
fn leave_while_it_waits(
    bench: &Bench,
    h: &mut Window,
    text: &str,
    mut before: impl FnMut(&mut Window),
) {
    for _ in 0..50 {
        before(h);
        let (turns, starts) = (h.query_all_by_label(text).count(), bench.starts());
        ask(h, text);
        if h.query_all_by_label(text).count() > turns {
            until(h, "the start", |_| bench.starts() > starts);
            over(h);
            continue;
        }
        h.state_mut().open_folder(bench.other.clone());
        settle(h, 500);
        assert!(field(h, text), "{:?}", texts(h));
        assert_eq!(bench.starts(), starts);
        return;
    }
    panic!("{text:?} never had to wait");
}

fn another_project_opened_before_the_yes_starts_nothing() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    let left = "Your request was not started: its project is no longer open.";
    // The card is shown.
    ask(&mut h, "Say hello");
    until(&mut h, "the card", |h| shows(h, START));
    typed(&mut h, "and goodbye");
    h.state_mut().open_folder(bench.other.clone());
    h.step();
    h.step();
    assert!(shows(&h, left));
    assert!(!shows(&h, START));
    assert!(field(&h, "Say hello\n\nand goodbye"));
    // The project the request is for is the one open when it is sent.
    again(&mut h);
    until(&mut h, "the card", |h| shows(h, START));
    click(&mut h, START);
    until(&mut h, "the answer", |h| shows(h, "Done."));
    over(&mut h);
    assert_eq!(bench.starts(), 1);

    // The files are being saved.
    h.state_mut().open_folder(bench.shop.clone());
    open_file(&mut h, bench.shop.join("src/cart.rs"));
    leave_while_it_waits(&bench, &mut h, "Save, then go", |h| type_in(h, "zero\n"));

    // The tools of the project are asked first.
    h.state_mut().open_folder(bench.shop.clone());
    settle(&mut h, 100);
    typed(&mut h, "");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.step();
    leave_while_it_waits(&bench, &mut h, "What of @hotspots then", |_| {});
}

fn a_project_closed_before_the_yes_starts_nothing() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    ask(&mut h, "Say hello");
    until(&mut h, "the card", |h| shows(h, START));
    h.state_mut().close_folder();
    h.step();
    h.step();
    // No other project is open: it does not say so.
    assert!(shows(&h, "its project is no longer open"));
    assert!(!shows(&h, START));
    assert!(field(&h, "Say hello"));
}

fn trust_given_from_elsewhere_ends_the_card() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open_with(|o| o.trust_folders = true);
    ask(&mut h, "Say hello");
    until(&mut h, "the reason", |h| shows(h, KEPT));
    // From the menu, and not by the button of the card.
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h, 100);
    assert!(!h.state().is_restricted());
    assert!(!shows(&h, KEPT), "it is not true any more");
    assert!(field(&h, "Say hello"));
    // Another reason stays: trust changes nothing to it.
    let gone = bench.dir.join("gone").to_str().unwrap().to_owned();
    h.state_mut()
        .change_settings(|s| s.ai.external[0].program = gone);
    again(&mut h);
    until(&mut h, "the reason", |h| shows(h, "cannot be found"));
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h, 100);
    assert!(shows(&h, "cannot be found"));
}

fn another_project_is_not_told_what_was_said_here() {
    let bench = Bench::new(json!([say("The basket is in cart.rs.")]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Where is the basket");
    until(&mut h, "the answer", |h| shows(h, "The basket is in"));
    over(&mut h);
    ask(&mut h, "And the shelves");
    until(&mut h, "the second turn", |_| bench.starts() == 2);
    over(&mut h);
    let prompt = bench.prompt();
    assert!(prompt.contains("Where is the basket"), "{prompt}");
    assert!(prompt.contains("The basket is in cart.rs."), "{prompt}");
    h.state_mut().open_folder(bench.other.clone());
    settle(&mut h, 100);
    ask(&mut h, "Read the notes");
    until(&mut h, "the third turn", |_| bench.starts() == 3);
    over(&mut h);
    let prompt = bench.prompt();
    assert!(prompt.contains("Read the notes"), "{prompt}");
    assert!(!prompt.contains("basket"), "{prompt}");
    assert!(!prompt.contains("cart.rs"), "{prompt}");
    assert!(!prompt.contains("shelves"), "{prompt}");
}

// ── The files open ──────────────────────────────────────────────────────

fn open_files_are_saved_before_the_copy() {
    // It takes the text of its copy as its answer to the person: a change of
    // another file shows that it was given the text typed.
    let bench = Bench::new(json!([write("src/cart.rs", "ONE\n")]));
    let mut h = bench.open();
    h.state_mut()
        .change_settings(|s| s.files.trim_trailing_whitespace = true);
    let cart = bench.shop.join("src/cart.rs");
    open_file(&mut h, cart.clone());
    type_in(&mut h, "zero   \n");
    h.state_mut().run(CommandId::NewFile);
    h.step();
    type_in(&mut h, "a list");
    let name = h.state().active_document().unwrap().title();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    // As it was typed, not formatted.
    let saved = format!("zero   \n{CART}");
    assert_eq!(bench.text("shop/src/cart.rs"), saved);
    assert!(shows(&h, &format!("not in the copy: {name}")));
    // The agent started from it: nothing is in the way of its change.
    settle(&mut h, 100);
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/src/cart.rs"), "ONE\n");
    // The document follows.
    let docs = h.state().documents();
    let doc = docs.iter().find(|d| d.path.as_ref() == Some(&cart));
    let _ = doc.expect("still open");
    until(&mut h, "the document", |h| {
        let docs = h.state().documents();
        let doc = docs.iter().find(|d| d.path.as_ref() == Some(&cart));
        doc.is_some_and(|d| d.buffer.text() == "ONE\n")
    });
}

fn a_file_that_cannot_be_saved_stops_everything() {
    let bench = Bench::new(json!([say("Done.")]));
    let old = bench.shop.join("menu.txt");
    std::fs::write(&old, b"caf\xe9\nth\xe9\n").unwrap();
    let mut h = bench.open();
    open_file(&mut h, old.clone());
    // Its old encoding has no letter for this: VYRON does not write it.
    type_in(&mut h, "→\n");
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the reason", |h| {
        shows(h, "could not be saved: menu.txt")
    });
    assert!(field(&h, "Shout"));
    settle(&mut h, 200);
    assert_eq!(std::fs::read(&old).unwrap(), b"caf\xe9\nth\xe9\n");
    assert_eq!(bench.starts(), 0);
    assert_eq!(h.state().dirty_count(), 1, "what was typed is still there");
}

fn a_file_changed_on_both_sides_is_not_overwritten() {
    let both = "changed both in VYRON and on the disk: cart.rs";
    // Just before, no frame drawn in between; long before, told already;
    // deleted.
    for when in ["before", "long before", "deleted"] {
        let bench = Bench::new(json!([say("Done.")]));
        let mut h = bench.open();
        ask_and_agree(&mut h, "Say hello");
        until(&mut h, "the answer", |h| shows(h, "Done."));
        over(&mut h);
        let cart = bench.shop.join("src/cart.rs");
        open_file(&mut h, cart.clone());
        type_in(&mut h, "zero\n");
        typed(&mut h, "Shout");
        // Another program writes: another length, as a clock may be coarse.
        if when == "deleted" {
            std::fs::remove_file(&cart).unwrap();
        } else {
            bench.put("shop/src/cart.rs", "of another program\n");
        }
        if when == "long before" {
            let told = "changed on disk";
            until(&mut h, "the message", |h| {
                shows(h, told)
                    || h.state()
                        .message()
                        .is_some_and(|m| m.text.contains("cart.rs"))
            });
        }
        h.key_press(Key::Enter);
        h.step();
        until(&mut h, "the reason", |h| shows(h, both));
        assert!(field(&h, "Shout"));
        settle(&mut h, 200);
        assert_eq!(cart.exists(), when != "deleted");
        if when != "deleted" {
            assert_eq!(bench.text("shop/src/cart.rs"), "of another program\n");
        }
        assert_eq!(bench.starts(), 1);
        assert_eq!(h.state().dirty_count(), 1, "{when}");
    }
}

fn a_text_restored_is_not_saved_over_a_newer_file() {
    let both = "changed both in VYRON and on the disk: cart.rs";
    // What another program does of the file while VYRON is closed.
    for when in ["nothing", "written", "deleted"] {
        let bench = Bench::new(json!([say("Done.")]));
        let cart = bench.shop.join("src/cart.rs");
        let mut h = bench.open();
        open_file(&mut h, cart.clone());
        type_in(&mut h, "zero\n");
        h.state_mut().quit();
        settle(&mut h, 100);
        assert!(h.state().is_closing());
        drop(h);
        assert_eq!(bench.text("shop/src/cart.rs"), CART);
        match when {
            "written" => bench.put("shop/src/cart.rs", "of another program\n"),
            "deleted" => std::fs::remove_file(&cart).unwrap(),
            _ => {}
        }

        let mut h = bench.open();
        until(&mut h, "the text", |h| h.state().dirty_count() == 1);
        ask_and_agree(&mut h, "Shout");
        if when == "nothing" {
            // Nobody else wrote it: it is saved like the others.
            until(&mut h, "the answer", |h| shows(h, "Done."));
            assert_eq!(bench.text("shop/src/cart.rs"), format!("zero\n{CART}"));
            continue;
        }
        until(&mut h, "the reason", |h| shows(h, both));
        settle(&mut h, 200);
        assert!(field(&h, "Shout"));
        assert_eq!(bench.starts(), 0);
        assert_eq!(cart.exists(), when == "written");
        // Nor does what saves without being asked.
        h.state_mut().change_settings(|s| {
            s.files.auto_save = AutoSave::AfterDelay;
            s.files.auto_save_delay_ms = 100;
        });
        settle(&mut h, 500);
        assert_eq!(cart.exists(), when == "written");
        if when == "written" {
            assert_eq!(bench.text("shop/src/cart.rs"), "of another program\n");
        }
        assert_eq!(h.state().dirty_count(), 1, "{when}");
        // The person can.
        h.state_mut().run(CommandId::Save);
        until(&mut h, "the save", |h| h.state().dirty_count() == 0);
        assert_eq!(bench.text("shop/src/cart.rs"), format!("zero\n{CART}"));
    }
}

fn old_changes_wait_while_an_agent_works() {
    let bench = Bench::new(json!([
        write("a.txt", "of the agent\n"),
        write("b.txt", "b\n")
    ]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Make two files");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    settle(&mut h, 100);
    // The second one works until it is allowed something.
    bench.script(json!({ "turn": [ask_to_run("wait", json!([]))] }));
    ask(&mut h, "And now wait");
    until(&mut h, "the question", |h| {
        shows(h, "asks for your permission")
    });
    assert!(!shows(&h, WRITE));
    assert!(shows(&h, "Wait for the agent to finish"));
    assert!(!bench.shop.join("a.txt").exists());
    settle(&mut h, 200);
    click(&mut h, "Refuse");
    until(&mut h, "the end", |h| shows(h, WRITE));
    settle(&mut h, 100);
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/a.txt"), "of the agent\n");
    assert_eq!(bench.text("shop/b.txt"), "b\n");
}

fn a_file_being_typed_in_is_not_written() {
    let bench = Bench::new(json!([write("src/cart.rs", "ONE\n")]));
    let mut h = bench.open();
    let cart = bench.shop.join("src/cart.rs");
    open_file(&mut h, cart);
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    type_in(&mut h, "typed since\n");
    settle(&mut h, 100);
    click(&mut h, WRITE);
    until(&mut h, "the note", |h| {
        shows(h, "has unsaved changes in VYRON")
    });
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    assert_eq!(h.state().dirty_count(), 1);
    assert!(shows(&h, WRITE), "it can be tried again");
    // Undone, as the note says, the change can be written.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.undo();
    settle(&mut h, 100);
    assert_eq!(h.state().dirty_count(), 0);
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/src/cart.rs"), "ONE\n");
}

// ── When it ends in the middle ──────────────────────────────────────────

/// Whether the program the agent started still writes.
fn beats(bench: &Bench) -> bool {
    let before = bench.text("seen/beats.txt").len();
    std::thread::sleep(Duration::from_millis(200));
    bench.text("seen/beats.txt").len() > before
}

/// An agent at work, with a program of its own, waiting for a yes: it
/// already changed a file.
fn at_work() -> Value {
    json!([
        write("src/cart.rs", &CART.replace("one", "ONE")),
        { "start": true },
        ask_to_run("wait", json!([])),
    ])
}

fn a_crash_in_the_middle_keeps_the_changes_made() {
    let bench = Bench::new(json!([
        say("I start with the basket."),
        write("src/cart.rs", &CART.replace("one", "ONE")),
        write("a.txt", "half\n"),
        { "exit": 3 },
        write("b.txt", "never\n"),
    ]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    assert!(shows(&h, "Agent of Nora stopped unexpectedly."));
    assert!(shows(&h, "The work is not finished"));
    assert!(!shows(&h, "Nora was not found"));
    click(&mut h, "Its last messages");
    assert!(shows(&h, "panic: Nora was not found"));
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    assert!(!bench.shop.join("a.txt").exists());
    settle(&mut h, 100);
    // One is accepted, the other is not.
    click(&mut h, "a.txt  ");
    click(&mut h, "Piece 1 of 1");
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/src/cart.rs"), CART.replace("one", "ONE"));
    assert!(!bench.shop.join("a.txt").exists());
    assert_eq!(bench.copies(), 0);

    // Nothing can stay at work: the same can be asked again.
    bench.script(json!({ "turn": [say("All is well.")] }));
    click(&mut h, "Retry");
    until(&mut h, "the second try", |h| shows(h, "All is well."));
    assert!(shows(&h, "stopped unexpectedly"), "its changes stay");
    assert_eq!(bench.starts(), 2);
}

fn a_try_that_left_nothing_gives_its_place() {
    let bench = Bench::new(json!([{ "exit": 3 }]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "the crash", |h| shows(h, "stopped unexpectedly"));
    bench.script(json!({ "turn": [say("All is well.")] }));
    settle(&mut h, 100);
    click(&mut h, "Retry");
    until(&mut h, "the second try", |h| shows(h, "All is well."));
    assert!(!shows(&h, "stopped unexpectedly"));
    assert_eq!(h.query_all(by().label("Say hello")).count(), 1);
}

fn trying_again_is_for_the_agent_of_the_turn() {
    let bench = Bench::new(json!([{ "exit": 3 }]));
    // Another one, which writes what it saw in its own folder.
    let seen = bench.dir.join("other-seen");
    bench.put(
        "other-seen/script.json",
        &json!({ "turn": [say("I am the other one.")] }).to_string(),
    );
    let other = ExternalAgent {
        name: "Second agent".into(),
        args: vec![fake::ARG.into(), seen.to_str().unwrap().into()],
        ..bench.agent()
    };
    let agents = vec![bench.agent(), other];
    let mut h = bench.window(|_| {}, agents, vec2(1400.0, 2400.0));
    let choose = |h: &mut Window, name: &str| {
        h.state_mut().change_settings(|s| s.ai.agent = name.into());
        settle(h, 100);
    };
    // The other one was agreed to: nothing would stop it.
    choose(&mut h, "Second agent");
    ask(&mut h, "Who are you");
    until(&mut h, "the card", |h| shows(h, "Start Second agent"));
    click(&mut h, "Start Second agent");
    until(&mut h, "its answer", |h| shows(h, "I am the other one."));
    over(&mut h);
    let others = || bench.text("other-seen/starts.txt").lines().count();
    assert_eq!(others(), 1);

    choose(&mut h, AGENT);
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "the crash", |h| shows(h, "stopped unexpectedly"));
    settle(&mut h, 100);
    // Whichever is chosen since, that of VYRON or another.
    for (n, chosen) in ["Second agent", ""].into_iter().enumerate() {
        choose(&mut h, chosen);
        click(&mut h, "Retry");
        until(&mut h, "the next try", |_| bench.starts() == n + 2);
        over(&mut h);
        assert!(shows(&h, "stopped unexpectedly"));
        assert!(!shows(&h, "cannot be found"));
        assert_eq!(others(), 1);
    }
    // It is not in the settings any more: that is what is said.
    h.state_mut()
        .change_settings(|s| s.ai.external.retain(|a| a.name != AGENT));
    settle(&mut h, 100);
    click(&mut h, "Retry");
    until(&mut h, "the reason", |h| {
        shows(h, "Agent of Nora is no longer in the list of your agents.")
    });
    assert!(field(&h, "Say hello"));
    assert_eq!((bench.starts(), others()), (3, 1));
}

fn a_private_file_left_out_is_not_asked_about_again() {
    let bench = Bench::new(json!([say("Done.")]));
    bench.put("shop/.env", "CITY=Lyon\n");
    let mut h = bench.open();
    open_file(&mut h, bench.shop.join(".env"));
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "the answer", |h| shows(h, "Done."));
    over(&mut h);
    assert!(!bench.prompt().contains("Lyon"));
    // The model is asked something else, about another file: nothing of the
    // private one is in the conversation.
    open_file(&mut h, bench.shop.join("README.md"));
    click(&mut h, "  Agent");
    ask(&mut h, "What is a shop");
    let t = Locale::En.strings();
    let asked = |h: &Window| shows(h, t.ai_private_title);
    // Nobody answers there: the question went, and says so.
    until(&mut h, "the error", |h| asked(h) || shows(h, "Retry"));
    assert!(!asked(&h), "{:?}", texts(&h));
}

fn stop_keeps_what_was_done() {
    let mut turn = at_work();
    // Nobody is asked: it works on, and listens to nothing.
    turn[2] = json!({ "hang": true });
    let bench = Bench::new(turn);
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "its program", |_| beats(&bench));
    click(&mut h, STOP);
    assert!(shows(&h, "Stopping…"));
    until(&mut h, "the changes", |h| shows(h, WRITE));
    assert!(shows(&h, "Stopped."));
    assert!(shows(&h, "The work is not finished"));
    assert!(!beats(&bench), "nothing is left at work");
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    assert_eq!(bench.copies(), 0);
}

fn stop_during_the_question() {
    let bench = Bench::new(at_work());
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the question", |h| shows(h, "Allow this time"));
    click(&mut h, STOP);
    until(&mut h, "the changes", |h| shows(h, WRITE));
    assert!(!shows(&h, "Allow this time"));
    assert!(!beats(&bench));
    assert!(!bench.received("session/cancel").is_empty(), "it was told");
}

fn stop_during_the_card_gives_the_request_back() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    ask(&mut h, "Say hello");
    until(&mut h, "the card", |h| shows(h, START));
    click(&mut h, STOP);
    assert!(!shows(&h, START));
    assert!(field(&h, "Say hello"));
}

fn sign_in_needed_says_how() {
    let bench = Bench::new(json!([]));
    let error = json!({ "error": { "code": -32000, "message": "Authentication required" } });
    let ways = json!([{ "id": "l", "name": "With a browser" }]);
    let hello = json!({ "protocolVersion": 1, "authMethods": ways });
    bench.script(json!({ "initialize": hello, "new": error, "turn": [] }));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "how to sign in", |h| {
        shows(h, "needs you to sign in")
    });
    assert!(shows(&h, "Ways to sign in: With a browser"));
    assert!(shows(&h, "Open a terminal"));
    assert!(bench.received("session/prompt").is_empty());
    // Signed in, elsewhere.
    bench.script(json!({ "turn": [say("Hello.")] }));
    settle(&mut h, 100);
    click(&mut h, "Retry");
    until(&mut h, "the answer", |h| shows(h, "Hello."));
    assert!(!shows(&h, "needs you to sign in"));
}

// ── An agent that never asks ────────────────────────────────────────────

const NEVER: &str = "is not set to ask before it acts";
const FREELY: &str = "This agent acts without asking.";

fn an_agent_that_never_asks() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    let known = |h: &Window| h.state().settings().ai.external[0].asks.clone();
    h.state_mut()
        .change_settings(|s| s.ai.external[0].asks.clear());
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "its modes", |h| shows(h, NEVER));
    assert!(shows(&h, "Free (current mode)"));
    settle(&mut h, 700);
    assert!(bench.received("session/prompt").is_empty(), "it waits");
    click(&mut h, "Do not continue");
    until(&mut h, "the end", |h| {
        shows(h, "Your request was not sent to")
    });
    over(&mut h);
    assert!(bench.received("session/prompt").is_empty());
    assert!(known(&h).is_empty());

    // A mode it refuses is not kept.
    let no = json!({ "error": { "code": 1, "message": "no" } });
    bench.script(json!({ "mode": no, "turn": [say("Done.")] }));
    ask(&mut h, "Say hello twice");
    until(&mut h, "its modes", |h| shows(h, NEVER));
    settle(&mut h, 700);
    click(&mut h, "Ask first");
    click(&mut h, "Use this mode");
    until(&mut h, "the refusal", |h| {
        shows(h, "could not switch to the mode")
    });
    assert!(shows(&h, "the mode “Ask first”"), "as the person chose it");
    assert!(known(&h).is_empty());
    assert!(bench.received("session/prompt").is_empty());

    // One it takes is used at once, then kept, and named.
    bench.script(json!({ "turn": [say("Hello, hello.")] }));
    ask(&mut h, "Say it once more");
    until(&mut h, "its modes", |h| shows(h, NEVER));
    settle(&mut h, 700);
    click(&mut h, "Ask first");
    click(&mut h, "Use this mode");
    until(&mut h, "the answer", |h| shows(h, "Hello, hello."));
    over(&mut h);
    assert_eq!(known(&h), ["ask"]);
    assert_eq!(bench.received("session/prompt").len(), 1);
    assert!(shows(&h, "Mode: Ask first, chosen by you"));
    // The turn in which it was chosen gave its place.
    assert_eq!(h.query_all(by().label("Say it once more")).count(), 1);
    bench.script(json!({ "turn": [say("Good evening.")] }));
    ask(&mut h, "Say good evening");
    until(&mut h, "the answer", |h| shows(h, "Good evening."));
    over(&mut h);

    // Chosen by mistake, it is chosen again.
    click(&mut h, "Choose another mode");
    assert!(known(&h).is_empty());
    assert!(shows(&h, "VYRON will ask you again at the next launch."));
    ask(&mut h, "Say good night");
    until(&mut h, "its modes", |h| shows(h, NEVER));
    assert_eq!(bench.received("session/prompt").len(), 2);
}

/// It is let work without questions, once.
fn freely(h: &mut Window, text: &str) {
    ask(h, text);
    until(h, "its modes", |h| shows(h, NEVER));
    settle(h, 700);
    click(h, "Continue without questions");
    over(h);
}

fn without_questions_ends_with_the_project() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    h.state_mut()
        .change_settings(|s| s.ai.external[0].asks.clear());
    ask_and_agree(&mut h, "First");
    until(&mut h, "its modes", |h| shows(h, NEVER));
    settle(&mut h, 700);
    click(&mut h, "Continue without questions");
    until(&mut h, "the answer", |h| shows(h, "Done."));
    over(&mut h);
    let sent = |n: usize| assert_eq!(bench.received("session/prompt").len(), n);
    // The next ones of the conversation do not ask.
    ask(&mut h, "Second");
    until(&mut h, "the second turn", |_| bench.starts() == 2);
    over(&mut h);
    sent(2);
    assert!(shows(&h, FREELY), "it is said each time");

    // Another project, even once back.
    h.state_mut().open_folder(bench.other.clone());
    settle(&mut h, 100);
    freely(&mut h, "Third");
    h.state_mut().open_folder(bench.shop.clone());
    settle(&mut h, 100);
    freely(&mut h, "Fourth");
    sent(4);
    // Another conversation.
    click(&mut h, "New conversation");
    freely(&mut h, "Fifth");
    // What it is changed.
    h.state_mut()
        .change_settings(|s| s.ai.external[0].keep.push("NORA_ID".into()));
    ask_and_agree(&mut h, "Sixth");
    until(&mut h, "its modes", |h| shows(h, NEVER));
    sent(5);
}

// ── Leaving ─────────────────────────────────────────────────────────────

const LOST: &str = "The agent's work would be lost";
const STAY: &str = "Go back to the agent";
const GO: &str = "Continue anyway";

/// The person closes the window, by its button.
fn close(h: &mut Window) {
    let root = egui::ViewportId::ROOT;
    let window = h.input_mut().viewports.entry(root).or_default();
    window.events.push(egui::ViewportEvent::Close);
    h.step();
    h.step();
}

fn closing_the_window_leaves_no_program() {
    let bench = Bench::new(at_work());
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the question", |h| shows(h, "Allow this time"));
    assert!(beats(&bench));
    close(&mut h);
    assert!(shows(&h, LOST));
    assert!(shows(&h, "Agent of Nora is still working."));
    assert!(!h.state().is_closing());
    click(&mut h, STAY);
    assert!(!shows(&h, LOST));
    assert!(beats(&bench), "it goes on");
    close(&mut h);
    click(&mut h, GO);
    assert!(h.state().is_closing());
    // Gone before the window, and not after it.
    assert!(!beats(&bench));
    drop(h);
    // What a VYRON stopped short left goes with the next one.
    let left = bench.paths().agent_copies.join("left");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("a.txt"), "a\n").unwrap();
    std::fs::write(left.with_extension("lock"), "").unwrap();
    let mut h = bench.open();
    until(&mut h, "the copies removed", |_| bench.copies() == 0);
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
}

fn leaving_is_asked_first_and_each_time() {
    let bench = Bench::new(json!([write("a.txt", "of the agent\n")]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Make a file");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    over(&mut h);
    // Without a place to keep them, unsaved files are asked about too.
    h.state_mut().run(CommandId::NewFile);
    h.step();
    type_in(&mut h, "a list");
    h.state_mut().change_settings(|s| s.files.hot_exit = false);
    for _ in 0..2 {
        h.state_mut().quit();
        h.step();
        h.step();
        assert!(shows(&h, LOST));
        assert!(shows(&h, "Changes not reviewed yet: 1."));
        click(&mut h, GO);
        assert_eq!(h.state().confirm(), Some(vyron_ui::Confirm::Quit));
        assert!(!h.state().is_closing());
        // Not that way: nothing accepted stays behind.
        click(&mut h, "Cancel");
        assert_eq!(h.state().confirm(), None);
    }
    // Another conversation asks the same.
    click(&mut h, "New conversation");
    assert!(shows(&h, LOST));
    h.key_press(Key::Escape);
    h.step();
    h.step();
    assert!(!shows(&h, LOST));
    assert!(shows(&h, WRITE), "escape stays");
    click(&mut h, "New conversation");
    click(&mut h, GO);
    assert!(!shows(&h, WRITE));
    // Nothing is left to lose of it.
    h.state_mut().quit();
    assert_eq!(h.state().confirm(), Some(vyron_ui::Confirm::Quit));
}

fn another_conversation_stops_the_agent() {
    let bench = Bench::new(at_work());
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the question", |h| shows(h, "Allow this time"));
    click(&mut h, "New conversation");
    click(&mut h, GO);
    assert!(!shows(&h, "Shout"));
    assert!(!beats(&bench));
    until(&mut h, "its copy removed", |_| bench.copies() == 0);
}

fn changes_wait_for_their_project() {
    let bench = Bench::new(at_work());
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the question", |h| shows(h, "Allow this time"));
    h.state_mut().open_folder(bench.other.clone());
    h.step();
    h.step();
    assert!(shows(&h, "Agent of Nora was stopped"));
    over(&mut h);
    assert!(!beats(&bench));
    // Read here, and written nowhere.
    assert!(shows(&h, "These changes are for the project shop"));
    assert!(shows(&h, "src/cart.rs  "));
    assert!(!shows(&h, WRITE));
    assert!(!shows(&h, "Retry"));
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    click(&mut h, "Open this project");
    until(&mut h, "its project", |h| shows(h, WRITE));
    settle(&mut h, 100);
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/src/cart.rs"), CART.replace("one", "ONE"));
    assert!(!bench.other.join("src").exists());
    // Undone there only, too.
    h.state_mut().close_folder();
    h.step();
    h.step();
    assert!(!shows(&h, "Undo all"));
    assert!(shows(&h, "Open this project"));
}

fn what_changed_meanwhile_is_said() {
    let bench = Bench::new(json!([
        write("src/cart.rs", "ONE\n"),
        ask_to_run("wait", json!([])),
    ]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the question", |h| shows(h, "Allow this time"));
    bench.put("shop/src/cart.rs", "of the person\n");
    bench.put("shop/README.md", "# The shop of Nora\n");
    settle(&mut h, 700);
    click(&mut h, "Refuse");
    over(&mut h);
    assert!(shows(&h, "your version is kept: src/cart.rs"));
    assert!(shows(&h, "without review: README.md"));
    assert!(!shows(&h, WRITE));
    assert_eq!(bench.text("shop/src/cart.rs"), "of the person\n");
    assert_eq!(bench.text("shop/README.md"), "# The shop of Nora\n");
}

fn a_deleted_text_is_found_again() {
    let bench = Bench::new(json!([{ "delete": "README.md" }]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "No readme");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    settle(&mut h, 100);
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    let readme = bench.shop.join("README.md");
    assert!(!readme.exists());
    click(&mut h, "New conversation");
    drop(h);
    let kept = vyron_filesystem::history::versions(&bench.paths().history, &readme);
    let last = kept.last().and_then(|v| v.text());
    assert_eq!(last.as_deref(), Some("# Shop\n"));
}

/// Puts back the copy of this file, the last one, from the window of the
/// files the agents touched.
fn put_back(h: &mut Window, file: &str) {
    // On the line of its name, which may be in the explorer too.
    fn button<'h>(h: &'h Window, file: &'h str) -> Option<egui_kittest::Node<'h>> {
        // Its folder comes after it.
        let name = file.rsplit('/').next().unwrap_or(file);
        let names = h.query_all(by().label_contains(name));
        let lines: Vec<_> = names.map(|n| n.rect().y_range()).collect();
        let on = |n: &egui_kittest::Node<'_>| {
            let y = n.rect().center().y;
            lines.iter().any(|line| line.expand(6.0).contains(y))
        };
        h.query_all(by().label("Put back")).find(on)
    }
    until(h, "the copies", |h| button(h, file).is_some());
    settle(h, 100);
    button(h, file).unwrap().click();
    let back = format!("{file} is back.");
    let asks = format!("{file} has changed since. Replace it");
    until(h, "an answer", |h| shows(h, &back) || shows(h, &asks));
    if shows(h, &asks) {
        // What is there now is only replaced after a yes, over the list.
        settle(h, 100);
        let yes = h.query_all(by().label("Put back")).next();
        yes.unwrap().click();
    }
    until(h, "the file back", |h| shows(h, &back));
}

/// What was accepted of an external agent is VYRON's to give back: the
/// conversation gone and VYRON opened again, its copies are where those of
/// its own agent are, text or not.
fn what_was_accepted_is_found_after_a_restart() {
    let logo = b"\x00\xff\xfeVYRON\r\n\x80\x00";
    let bench = Bench::new(json!([
        write("src/cart.rs", "ONE\n"),
        write("new.txt", "new\n"),
        { "delete": "logo.bin" },
        { "delete": "README.md" },
    ]));
    std::fs::write(bench.shop.join("logo.bin"), logo).unwrap();
    let mut h = bench.open();
    // Without its local history either.
    (h.state_mut()).change_settings(|s| s.files.local_history = false);
    ask_and_agree(&mut h, "Tidy the shop");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    settle(&mut h, 100);
    // All of them can be found again: nothing waits for a tick of its own.
    assert!(!shows(&h, "only as long as this conversation is open"));
    click(&mut h, WRITE);
    assert_eq!(bench.text("shop/src/cart.rs"), "ONE\n");
    assert_eq!(bench.text("shop/new.txt"), "new\n");
    assert!(!bench.shop.join("logo.bin").exists());
    assert!(!bench.shop.join("README.md").exists());
    // Undone: what the agent had made and written goes, as it was asked.
    click(&mut h, "Undo all");
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    assert_eq!(std::fs::read(bench.shop.join("logo.bin")).unwrap(), logo);
    assert!(!bench.shop.join("new.txt").exists());

    // Asked again, and accepted: VYRON is closed on it.
    h.state_mut().run(CommandId::AskAssistant);
    h.step();
    ask(&mut h, "Tidy it again");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    settle(&mut h, 100);
    click(&mut h, WRITE);
    assert!(!bench.shop.join("logo.bin").exists());
    click(&mut h, "Find these files again later");
    until(&mut h, "the window", |h| {
        shows(h, "Files the agent touched")
    });
    drop(h);

    let mut h = bench.open();
    h.state_mut().run(CommandId::ShowAgentFiles);
    until(&mut h, "the task", |h| shows(h, "Tidy it again"));
    put_back(&mut h, "logo.bin");
    assert_eq!(std::fs::read(bench.shop.join("logo.bin")).unwrap(), logo);
    put_back(&mut h, "src/cart.rs");
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    assert!(!bench.shop.join("README.md").exists(), "one at a time");
    put_back(&mut h, "README.md");
    assert_eq!(bench.text("shop/README.md"), "# Shop\n");
}

/// Undoing an accepted change is not undoing the work done since; and what
/// VYRON cannot copy, it asks about.
fn what_has_no_copy_is_asked_about() {
    let bench = Bench::new(json!([write("src/cart.rs", "ONE\n")]));
    // A file where the folder of the copies should be.
    let copies = bench.paths().copies;
    std::fs::create_dir_all(copies.parent().unwrap()).unwrap();
    std::fs::write(&copies, "").unwrap();
    let mut h = bench.open();
    ask_and_agree(&mut h, "Shout");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    settle(&mut h, 100);
    click(&mut h, WRITE);
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    assert!(shows(&h, "The copies could not be written"));
    // It still waits for the person: leaving is asked about.
    click(&mut h, "New conversation");
    until(&mut h, "the question", |h| {
        shows(h, Locale::En.strings().xa_leave_title)
    });
    click(&mut h, Locale::En.strings().xa_leave_stay);
    click(&mut h, "Write without a copy");
    assert_eq!(bench.text("shop/src/cart.rs"), "ONE\n");
    click(&mut h, "Undo all");
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
}

/// Clicks what writes, or puts back, and stops at once: what came of it is
/// taken at the next frame.
fn start_writing(h: &mut Window, text: &str) {
    settle(h, 100);
    let last = h.query_all(by().label_contains(text)).last();
    last.expect("the button").click();
    let start = Instant::now();
    while !h.state().agent_writes() {
        assert!(start.elapsed() < Duration::from_secs(60), "never written");
        h.step();
    }
}

/// The person leaves just after the click: what came of it is known first,
/// and nothing accepted is lost without a word.
fn leaving_waits_for_the_files_being_written() {
    for (what, told) in [
        ("written", None),
        ("no copy", Some("Changes not reviewed yet: 1.")),
        ("moved", Some("as you asked: 1.")),
    ] {
        let bench = Bench::new(json!([write("src/cart.rs", "ONE\n")]));
        if what == "no copy" {
            let copies = bench.paths().copies;
            std::fs::create_dir_all(copies.parent().unwrap()).unwrap();
            std::fs::write(&copies, "").unwrap();
        }
        let mut h = bench.open();
        ask_and_agree(&mut h, "Shout");
        until(&mut h, "the changes", |h| shows(h, WRITE));
        if what == "moved" {
            bench.put("shop/src/cart.rs", "of another program\n");
        }
        start_writing(&mut h, WRITE);
        h.state_mut().quit();
        assert!(!h.state().is_closing(), "{what}");
        let Some(told) = told else {
            until(&mut h, "the end", |h| h.state().is_closing());
            assert_eq!(bench.text("shop/src/cart.rs"), "ONE\n");
            continue;
        };
        until(&mut h, "the question", |h| shows(h, LOST));
        assert!(shows(&h, told), "{}", texts(&h).join("\n"));
        assert!(!h.state().is_closing());
        settle(&mut h, 100);
        click(&mut h, STAY);
        assert!(!shows(&h, LOST));
        if what == "moved" {
            // Seen now: it is not asked about again.
            assert_eq!(bench.text("shop/src/cart.rs"), "of another program\n");
            h.state_mut().quit();
            assert!(h.state().is_closing());
        } else {
            assert_eq!(bench.text("shop/src/cart.rs"), CART);
            click(&mut h, "Write without a copy");
            assert_eq!(bench.text("shop/src/cart.rs"), "ONE\n");
        }
    }
}

/// The person types in an open file while it is being written for the agent:
/// what they accepted stays on the disk until they choose.
fn what_is_typed_meanwhile_is_not_saved_over_what_was_accepted() {
    fn focus(h: &mut Window, focused: bool) {
        let root = egui::ViewportId::ROOT;
        let window = h.input_mut().viewports.entry(root).or_default();
        window.focused = Some(focused);
    }
    for how in ["delay", "focus", "by hand", "deleted", "undone"] {
        let does = match how {
            "deleted" => json!([{ "delete": "a.txt" }]),
            _ => json!([write("a.txt", "of the agent\n")]),
        };
        let bench = Bench::new(does);
        bench.put("shop/a.txt", "before\n");
        let mut h = bench.open();
        focus(&mut h, true);
        open_file(&mut h, bench.shop.join("a.txt"));
        ask_and_agree(&mut h, "Shout");
        until(&mut h, "the changes", |h| shows(h, WRITE));
        h.state_mut().change_settings(|s| {
            s.files.auto_save_delay_ms = 0;
            s.files.auto_save = match how {
                "focus" => AutoSave::OnFocusChange,
                "by hand" => AutoSave::Off,
                _ => AutoSave::AfterDelay,
            };
        });
        let button = if how == "undone" {
            settle(&mut h, 100);
            click(&mut h, WRITE);
            "Undo all"
        } else {
            WRITE
        };
        start_writing(&mut h, button);
        type_in(&mut h, "typed ");
        if how == "focus" {
            focus(&mut h, false);
        }
        if how == "by hand" {
            h.state_mut().run(CommandId::Save);
            let said = h.state().message().unwrap().text.clone();
            assert!(said.contains("is being written for the agent"), "{said}");
        }
        let warned = std::cell::Cell::new(false);
        until(&mut h, "the warning", |h| {
            let said = h.state().message().map_or("", |m| m.text.as_str());
            if said.contains("your changes are not saved") || said.contains("was deleted") {
                warned.set(true);
            }
            warned.get() && !h.state().agent_writes()
        });
        settle(&mut h, 300);
        h.state_mut().wait_until_idle();
        let accepted = match how {
            "deleted" => "",
            "undone" => "before\n",
            _ => "of the agent\n",
        };
        assert_eq!(bench.text("shop/a.txt"), accepted, "{how}");
        assert_eq!(bench.shop.join("a.txt").exists(), how != "deleted");
        assert_eq!(h.state().dirty_count(), 1, "{how}");
        // They know: they can save theirs.
        h.state_mut().run(CommandId::Save);
        until(&mut h, "the save", |h| h.state().dirty_count() == 0);
        let typed = bench.text("shop/a.txt");
        assert!(typed.starts_with("typed "), "{how}: {typed}");
    }
}

// ── Online projects ─────────────────────────────────────────────────────

/// A window that opens an online project, not trusted yet, and its folder.
fn online(bench: &Bench, host: &host::Host) -> (Window, PathBuf) {
    // A folder over all that VYRON keeps is trusted: it does not count.
    let mut h = bench.open_with(|o| {
        o.folder = Some(bench.dir.clone());
        o.trust_folders = true;
    });
    h.state_mut().trust_folder();
    settle(&mut h, 100);
    let address = vyron_git::online::Address::for_tests(&host.bare());
    let access = vyron_git::online::Access::Own;
    h.state_mut().open_online(address, "main", access);
    until(&mut h, "the online project", |h| h.state().is_online());
    settle(&mut h, 300);
    let folder = h.state().tree().unwrap().root().to_path_buf();
    h.state_mut().run(CommandId::AskAssistant);
    settle(&mut h, 100);
    (h, folder)
}

fn an_online_project_needs_its_own_trust() {
    let bench = Bench::new(json!([write("src/lib.rs", "pub fn two() {}\n")]));
    let host = host::Host::new("agent", &[("src/lib.rs", b"pub fn one() {}\n")]);
    let (mut h, folder) = online(&bench, &host);
    let lib = folder.join("src/lib.rs");
    let text = || std::fs::read_to_string(&lib).unwrap();
    ask(&mut h, "Make it two");
    until(&mut h, "the reason", |h| {
        shows(h, "This online project is not trusted")
    });
    assert!(!shows(&h, START));
    settle(&mut h, 200);
    assert_eq!(bench.starts(), 0);
    h.state_mut().trust_folder();
    settle(&mut h, 100);
    again(&mut h);
    until(&mut h, "the card", |h| shows(h, START));
    click(&mut h, START);
    until(&mut h, "the changes", |h| shows(h, WRITE));
    over(&mut h);
    assert_eq!(text(), "pub fn one() {}\n");

    // Its project left, then taken by another window: nothing is written.
    h.state_mut().open_folder(bench.other.clone());
    settle(&mut h, 100);
    let mut second = bench.open_with(|o| o.folder = Some(folder.clone()));
    until(&mut second, "the copy held", |h| h.state().is_online());
    settle(&mut second, 500);
    h.state_mut().open_folder(folder.clone());
    settle(&mut h, 500);
    assert!(shows(&h, "This online project is not ready yet"));
    assert!(!shows(&h, WRITE));
    assert_eq!(text(), "pub fn one() {}\n");
    drop(second);
    h.state_mut().open_folder(bench.other.clone());
    settle(&mut h, 100);
    h.state_mut().open_folder(folder.clone());
    until(&mut h, "the copy held again", |h| shows(h, WRITE));
    settle(&mut h, 100);
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(text(), "pub fn two() {}\n");
}

fn an_agent_does_not_make_again_what_is_only_online() {
    let bench = Bench::new(json!([
        write("docs/guide.md", "of the agent\n"),
        write("src/lib.rs", "pub fn two() {}\n"),
    ]));
    let host = host::Host::new(
        "agent-part",
        &[
            ("src/lib.rs", b"pub fn one() {}\n"),
            ("docs/guide.md", b"# Guide\n"),
            ("docs/notes.md", b"# Notes\n"),
        ],
    );
    let mut h = bench.open_with(|o| {
        o.folder = Some(bench.dir.clone());
        o.trust_folders = true;
    });
    h.state_mut().trust_folder();
    settle(&mut h, 100);
    let address = vyron_git::online::Address::for_tests(&host.bare());
    let access = vyron_git::online::Access::Own;
    let folders = [PathBuf::from("src")];
    (h.state_mut()
        .open_online_light(&address, "main", &folders, &access))
    .unwrap();
    until(&mut h, "the online project", |h| h.state().is_online());
    settle(&mut h, 300);
    let folder = h.state().tree().unwrap().root().to_path_buf();
    let guide = folder.join("docs/guide.md");
    assert!(!guide.exists());
    h.state_mut().trust_folder();
    h.state_mut().run(CommandId::AskAssistant);
    settle(&mut h, 100);

    ask(&mut h, "Make it two, and tell it in the guide");
    until(&mut h, "the card", |h| shows(h, START));
    click(&mut h, START);
    until(&mut h, "the changes", |h| shows(h, WRITE));
    over(&mut h);
    let prompt = bench.prompt();
    assert!(
        prompt.contains("2 files of the project are online only: missing from this copy"),
        "{prompt}"
    );
    assert!(shows(
        &h,
        "They exist online, not on this computer: docs/guide.md"
    ));
    // The project has not changed there: it is not said.
    assert!(!shows(&h, "your version is kept"));
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    let lib = std::fs::read_to_string(folder.join("src/lib.rs")).unwrap();
    assert_eq!(lib, "pub fn two() {}\n");
    assert!(!guide.exists(), "never made in the place of the one online");
}

// ── With Neovim ─────────────────────────────────────────────────────────

/// Neovim on the file of the shop, this typed in it and not saved.
fn neovim(h: &mut Window, bench: &Bench, keys: &str) {
    let screen = |h: &Window, text: &str| {
        let screen = h.state().neovim_screen();
        screen.is_some_and(|s| s.contains(text))
    };
    let args = vec!["--clean".into(), "-n".into()];
    h.state_mut().change_settings(|s| s.neovim.args = args);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(h, "Neovim", |h| screen(h, "~"));
    h.state_mut().open_path(bench.shop.join("src/cart.rs"));
    until(h, "its file", |h| screen(h, "seven"));
    settle(h, 200);
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.key_press(Key::Escape);
    h.step();
    h.event(Event::Text(format!("ggO{keys}")));
    h.key_press(Key::Escape);
    until(h, "the typed text", |h| screen(h, keys));
}

fn neovim_saves_first_and_is_asked_after() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let bench = Bench::new(json!([write("a.txt", "of the agent\n")]));
    let mut h = bench.open();
    neovim(&mut h, &bench, "zero");
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    ask_and_agree(&mut h, "Make a file");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    over(&mut h);
    assert_eq!(bench.text("shop/src/cart.rs"), format!("zero\n{CART}"));
    // Asked first, Neovim is not told to go.
    h.state_mut().quit();
    h.step();
    h.step();
    assert!(shows(&h, LOST));
    click(&mut h, STAY);
    settle(&mut h, 500);
    assert!(h.state().neovim_screen().is_some());
    assert!(!h.state().is_closing());
    // Written, Neovim having nothing of it.
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/a.txt"), "of the agent\n");
    // Accepted, it is asked once, and VYRON goes after Neovim.
    bench.script(json!({ "turn": [write("b.txt", "b\n")] }));
    ask(&mut h, "Make another file");
    until(&mut h, "the other changes", |h| shows(h, WRITE));
    over(&mut h);
    h.state_mut().quit();
    h.step();
    h.step();
    assert!(shows(&h, LOST));
    click(&mut h, GO);
    until(&mut h, "the end", |h| h.state().is_closing());
    assert_eq!(h.state().confirm(), None);
}

// ── The agents added, in the settings ───────────────────────────────────

/// A window of files that gives this one.
struct Chosen(PathBuf);

impl Dialogs for Chosen {
    fn open_file(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        Some(self.0.clone())
    }

    fn open_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        None
    }
}

const ADD: &str = "Add an agent…";

/// Opens the form of a new agent, from the panel.
fn new_agent(h: &mut Window) {
    click(h, "Agent: ");
    click(h, ADD);
    until(h, "the form", |h| {
        shows(h, "Its name, or its file") || shows(h, "Advanced")
    });
}

/// Saves the form.
fn save_agent(h: &mut Window) {
    let save = h.query_all(by().label("Save")).last();
    save.expect("the button that saves").scroll_to_me();
    settle(h, 300);
    click(h, "Save");
}

fn an_agent_is_added_without_writing_a_file() {
    let bench = Bench::new(json!([say("Done.")]));
    let program = bench.agent().program;
    let files = Chosen(PathBuf::from(&program));
    let mut h = bench.window(
        |o| o.dialogs = Box::new(files),
        Vec::new(),
        vec2(1400.0, 2400.0),
    );
    // A person who added none sees that of VYRON, and how to add one.
    click(&mut h, "Agent: VYRON's agent");
    assert!(shows(&h, ADD));
    h.key_press(Key::Escape);
    h.step();
    new_agent(&mut h);
    // The keyboard is in the first field.
    h.event(Event::Text(AGENT.into()));
    h.step();
    click(&mut h, "Choose…");
    h.step();
    assert!(shows(&h, &format!("Found: {program}")));
    let args = format!("{}\n{}", fake::ARG, bench.seen.display());
    fill_in(&mut h, "Arguments", &args);
    click(&mut h, "Advanced");
    fill_in(&mut h, "Modes in which it asks before acting", "ask");
    save_agent(&mut h);
    settle(&mut h, 100);
    assert!(!shows(&h, "Advanced"), "the list is back");
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    assert_eq!(kept.external, [bench.agent()]);
    assert_eq!(kept.agent, AGENT, "it is the one chosen");

    // From there to the changes accepted, nothing else is needed.
    h.key_press(Key::Escape);
    let close = h.query_all(by().label("Close window")).last();
    if let Some(close) = close {
        close.click();
    }
    settle(&mut h, 100);
    assert!(shows(&h, "Agent: Agent of Nora"));
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "the answer", |h| shows(h, "Done."));
    over(&mut h);
    assert_eq!(bench.starts(), 1);
}

fn a_key_in_the_arguments_is_refused() {
    let bench = Bench::new(json!([]));
    let mut h = bench.open();
    new_agent(&mut h);
    fill_in(&mut h, "Name", "Another");
    fill_in(&mut h, "Program", &bench.agent().program);
    let key = ["Zq8vRt", "2pLx91"].concat();
    fill_in(&mut h, "Arguments", &format!("--api-key\n{key}"));
    save_agent(&mut h);
    assert!(shows(&h, "An argument looks like a password or a key"));
    settle(&mut h, 100);
    let text = bench.text("config/config.toml");
    assert!(text.contains(AGENT) && !text.contains(&key), "{text}");
    // Corrected, it goes.
    fill_in(&mut h, "Arguments", "--api-key-env\nNORA_KEY");
    assert!(!shows(&h, "An argument looks like a password or a key"));
    save_agent(&mut h);
    settle(&mut h, 100);
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    assert_eq!((kept.external.len(), kept.agent.as_str()), (2, "Another"));
}

fn a_file_of_the_project_is_refused_with_its_name() {
    let bench = Bench::new(json!([]));
    bench.put("shop/tools/agent", "#!/bin/sh\n");
    let mut h = bench.open();
    new_agent(&mut h);
    fill_in(&mut h, "Name", "agent of nora");
    let inside = bench.shop.join("tools").join("agent");
    fill_in(&mut h, "Program", inside.to_str().unwrap());
    fill_in(&mut h, "Arguments", "README.md");
    save_agent(&mut h);
    assert!(shows(&h, "This program is in the open project."));
    assert!(shows(&h, "is a file of the open project: README.md."));
    assert!(shows(&h, "different from the other agents"));
    settle(&mut h, 100);
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    assert_eq!(kept.external, [bench.agent()]);
    click(&mut h, "Cancel");
    assert!(!shows(&h, "This program is in the open project."));
}

fn renaming_and_removing_follow_everywhere() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "the answer", |h| shows(h, "Done."));
    over(&mut h);
    click(&mut h, "Open the agent's settings");
    until(&mut h, "the form", |h| shows(h, "Advanced"));
    fill_in(&mut h, "Name", "Helper");
    save_agent(&mut h);
    settle(&mut h, 100);
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    assert_eq!((kept.external.len(), kept.agent.as_str()), (1, "Helper"));
    assert_eq!(kept.external[0].args, bench.agent().args);
    let state = State::load(&bench.paths().state);
    let agreed: Vec<&String> = state.external_agreed.keys().collect();
    assert_eq!(agreed, ["Helper"], "it is the same program");

    click(&mut h, "Remove");
    assert!(shows(&h, "Remove Helper from VYRON?"));
    click(&mut h, "Remove");
    settle(&mut h, 100);
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    assert_eq!((kept.external.len(), kept.agent.as_str()), (0, ""));
    let state = State::load(&bench.paths().state);
    assert!(state.external_agreed.is_empty());
    assert!(shows(&h, "No agent added."));
    assert!(shows(&h, "Agent: VYRON's agent"));
}

fn what_cannot_start_leads_to_its_form() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    let gone = bench.dir.join("gone").to_str().unwrap().to_owned();
    h.state_mut()
        .change_settings(|s| s.ai.external[0].program = gone);
    ask(&mut h, "Say hello");
    until(&mut h, "the reason", |h| shows(h, "cannot be found"));
    click(&mut h, "Open the agent's settings");
    until(&mut h, "the form", |h| shows(h, "Advanced"));
    fill_in(&mut h, "Program", &bench.agent().program);
    save_agent(&mut h);
    settle(&mut h, 100);
    assert!(!shows(&h, "cannot be found"), "it is not true any more");
    assert!(field(&h, "Say hello"));
    assert_eq!(h.state().settings().ai.external, [bench.agent()]);
}

// ── An agent tried from the settings ────────────────────────────────────

/// With its icon: the text beside it names the button too.
const CHECK: &str = "  Check";
const WORKS: &str = "The program answers: VYRON can work with it.";
const ASKS_TO_SIGN_IN: &str = "needs you to sign in. Choose how:";
const OLD: &str = "You have changed these settings since: check again.";

/// An agent that nobody signed in to, with one way to.
fn signed_out(more: Value) -> Value {
    let ways = json!([{ "id": "key", "name": "With a key", "description": "Reads NORA_KEPT" }]);
    let mut script = json!({
        "signed_out": true,
        "initialize": { "protocolVersion": 1, "authMethods": ways,
                        "agentInfo": { "name": "a friend of Nora" } },
        "turn": [],
    });
    for (name, value) in more.as_object().unwrap() {
        script[name] = value.clone();
    }
    script
}

/// Clicks what says this, brought into view: the settings are less tall than
/// what they hold.
#[track_caller]
fn reach(h: &mut Window, text: &str) {
    let found = h.query_all(by().label_contains(text)).last();
    let found = found.unwrap_or_else(|| panic!("nothing says {text:?}\n{}", texts(h).join("\n")));
    found.scroll_to_me();
    settle(h, 300);
    click(h, text);
}

/// Opens the form of the agent there is, in the settings.
fn edit_agent(h: &mut Window) {
    click(h, "Open the agent's settings");
    until(h, "the form", |h| shows(h, "Advanced"));
}

/// Closes the settings.
fn close_settings(h: &mut Window) {
    let close = h.query_all(by().label("Close window")).last();
    close.expect("the button that closes").click();
    until(h, "the settings closed", |h| !shows(h, "Advanced"));
}

/// Clicks on Check, and waits for this.
#[track_caller]
fn check(h: &mut Window, what: &str) {
    reach(h, CHECK);
    until(h, what, |h| shows(h, what));
    settle(h, 100);
}

/// An agent whose sign-in is never over, with a program of its own at work.
fn waiting() -> Value {
    signed_out(json!({ "signing": [{ "start": true }, { "hang": true }] }))
}

/// Checks this agent, up to where it waits for the person.
fn sign_in_for_long(h: &mut Window, bench: &Bench) {
    check(h, ASKS_TO_SIGN_IN);
    reach(h, "Sign in: With a key");
    until(h, "the agent at work", |_| beats(bench));
    until(h, "the wait", |h| shows(h, "Waiting for you to sign in ("));
}

fn an_agent_is_added_checked_and_does_a_task_without_writing_a_file() {
    let bench = Bench::new(json!([]));
    let change = CART.replace("one", "ONE");
    bench.script(signed_out(
        json!({ "turn": [write("src/cart.rs", &change), say("Done.")] }),
    ));
    let mut h = bench.window(|_| {}, Vec::new(), vec2(1400.0, 1400.0));
    new_agent(&mut h);
    h.event(Event::Text(AGENT.into()));
    h.step();
    fill_in(&mut h, "Program", &bench.agent().program);
    // A wrong argument is said, with the words of the program.
    let wrong = bench.seen.join("nothing-here");
    let wrong = format!("{}\n{}", fake::ARG, wrong.display());
    fill_in(&mut h, "Arguments", &wrong);
    check(&mut h, "The program stopped during the check.");
    reach(&mut h, "Its last messages");
    settle(&mut h, 100);
    assert!(shows(&h, "panicked"));
    assert_eq!(bench.starts(), 0);
    let args = format!("{}\n{}", fake::ARG, bench.seen.display());
    fill_in(&mut h, "Arguments", &args);
    assert!(shows(&h, OLD) && !shows(&h, "The program stopped"));
    reach(&mut h, "Advanced");
    fill_in(&mut h, "Variables it may have", "NORA_KEPT\nNORA_FORGOTTEN");
    check(&mut h, ASKS_TO_SIGN_IN);
    assert!(shows(&h, "It calls itself: a friend of Nora"));
    assert!(shows(&h, "does not see these variables: NORA_FORGOTTEN."));
    assert!(shows(&h, "Reads NORA_KEPT"));
    assert!(bench.received("authenticate").is_empty(), "not by itself");
    reach(&mut h, "Sign in: With a key");
    until(&mut h, "the result", |h| shows(h, WORKS));
    // Out, signing in, and once more: only this tells that it remembers.
    assert_eq!(bench.starts(), 3);
    assert_eq!(bench.received("authenticate").len(), 1);
    reach(&mut h, "Ask first");
    assert!(shows(&h, WORKS), "choosing a mode keeps the result");
    save_agent(&mut h);
    settle(&mut h, 100);
    assert!(!shows(&h, "Advanced"), "the list is back");
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    let agent = ExternalAgent {
        keep: vec!["NORA_KEPT".into(), "NORA_FORGOTTEN".into()],
        ..bench.agent()
    };
    assert_eq!(kept.external, [agent]);
    let text = bench.text("config/config.toml");
    assert!(text.contains("NORA_KEPT") && !text.contains(KEPT_VALUE));

    let close = h.query_all(by().label("Close window")).last();
    close.expect("the button that closes").click();
    settle(&mut h, 100);
    // A check is not an agreement.
    ask_and_agree(&mut h, "Shout the first line");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    over(&mut h);
    assert!(shows(&h, "Mode: Ask first"));
    assert_eq!(bench.text("shop/src/cart.rs"), CART);
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert_eq!(bench.text("shop/src/cart.rs"), change);
    assert_eq!(bench.starts(), 4);
    assert_eq!(bench.received("session/prompt").len(), 1);
    assert_eq!(bench.received("authenticate").len(), 1, "a task never does");
    assert_eq!(bench.copies(), 0);
    let log = LOG.lock().unwrap().clone();
    assert!(log.contains("external agent checked: sign in needed"));
    for private in ["a friend of Nora", "NORA_KEPT", KEPT_VALUE] {
        assert!(!log.contains(private), "{private} in the log");
    }
}

fn a_sign_in_that_is_forgotten_is_said() {
    let bench = Bench::new(json!([]));
    bench.script(signed_out(json!({ "forgets": true })));
    let mut h = bench.open();
    edit_agent(&mut h);
    check(&mut h, ASKS_TO_SIGN_IN);
    reach(&mut h, "Sign in: With a key");
    until(&mut h, "the result", |h| {
        assert!(!shows(h, WORKS), "it would not work");
        shows(h, "but the agent forgets it when it stops")
    });
    assert_eq!(bench.starts(), 3);
    assert!(!shows(&h, "Sign in: With a key"));
    // The terminal is under the settings: they go, what is typed stays.
    fill_in(&mut h, "Name", "Helper");
    h.state_mut()
        .change_settings(|s| s.layout.bottom_panel = false);
    reach(&mut h, "Open a terminal");
    until(&mut h, "the settings closed", |h| !shows(h, "Advanced"));
    assert!(h.state().settings().layout.bottom_panel);
    h.state_mut().run(CommandId::ToggleBottomPanel);
    click(&mut h, "Open the agent's settings");
    until(&mut h, "the form", |h| shows(h, "Advanced"));
    save_agent(&mut h);
    settle(&mut h, 100);
    let kept = Settings::load(&bench.paths(), None).settings.ai;
    assert_eq!(kept.external[0].name, "Helper");
}

/// It opens a session, and refuses the task only: a check goes well, and the
/// person must still be able to sign in from it.
fn a_refused_task_leads_to_signing_in() {
    let bench = Bench::new(json!([]));
    let mut script = signed_out(json!({}));
    script["signed_out"] = json!(false);
    script["prompt"] = json!({ "error": { "code": -32000, "message": "Authentication required" } });
    bench.script(script);
    let mut h = bench.open();
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "how to sign in", |h| {
        shows(h, "Open its settings and click “Check”")
    });
    assert_eq!(bench.received("session/prompt").len(), 1);
    // That of the turn.
    click(&mut h, "Open the agent's settings");
    until(&mut h, "the form", |h| shows(h, "Advanced"));
    check(&mut h, WORKS);
    assert!(bench.received("authenticate").is_empty(), "not by itself");
    reach(&mut h, "Sign in: With a key");
    until(&mut h, "the sign-in", |_| {
        bench.received("authenticate").len() == 1
    });
    until(&mut h, "the result", |h| shows(h, WORKS));
    settle(&mut h, 100);
    // Signed in: the ways are there, folded.
    assert!(shows(&h, "Sign in again, or in another way"));
    assert!(!shows(&h, "Sign in: With a key"));
}

/// The address and the code an agent writes are seen while the person signs
/// in; stopped then, it does not start again.
fn what_the_agent_writes_to_sign_in_is_seen() {
    let bench = Bench::new(json!([]));
    let words = "Open https://example.com/device and type NORA-1234";
    bench.script(signed_out(json!({
        "signing": [{ "words": words }, { "start": true }, { "hang": true }],
    })));
    let mut h = bench.open();
    edit_agent(&mut h);
    sign_in_for_long(&mut h, &bench);
    until(&mut h, "what to do", |h| shows(h, words));
    reach(&mut h, "Stop the check");
    until(&mut h, "the result", |h| shows(h, "Check stopped."));
    settle(&mut h, 200);
    assert_eq!(bench.starts(), 2, "out, and signing in");
    assert!(!beats(&bench));
    assert_eq!(bench.copies(), 0);
    assert!(!LOG.lock().unwrap().contains("NORA-1234"));
}

fn the_settings_of_an_agent_are_never_those_of_another() {
    let bench = Bench::new(json!([]));
    let second = ExternalAgent {
        name: "Second agent".into(),
        ..bench.agent()
    };
    let agents = vec![bench.agent(), second];
    let mut h = bench.window(|_| {}, agents.clone(), vec2(1400.0, 1400.0));
    edit_agent(&mut h);
    assert!(shows(&h, "Edit “Agent of Nora”"));
    check(&mut h, WORKS);
    reach(&mut h, "Free (current mode)");
    close_settings(&mut h);
    // Another one, then a new one: what was started waits for its own.
    click(&mut h, "Agent: Agent of Nora");
    click(&mut h, "Second agent");
    edit_agent(&mut h);
    assert!(shows(&h, "Edit “Second agent”") && !shows(&h, "Edit “Agent"));
    close_settings(&mut h);
    new_agent(&mut h);
    assert!(shows(&h, "New agent") && !shows(&h, "Edit “"));
    h.event(Event::Text("Third agent".into()));
    h.step();
    fill_in(&mut h, "Program", &bench.agent().program);
    save_agent(&mut h);
    settle(&mut h, 100);
    let kept = Settings::load(&bench.paths(), None).settings.ai.external;
    assert_eq!(kept[..2], agents);
    assert_eq!(kept[2].name, "Third agent");
}

fn a_check_in_a_folder_not_trusted() {
    let bench = Bench::new(json!([say("Done.")]));
    // The agent of the settings, and nothing of the folder.
    let mut h = bench.open_with(|o| o.trust_folders = true);
    assert!(h.state().is_restricted());
    edit_agent(&mut h);
    check(&mut h, WORKS);
    assert_eq!(bench.starts(), 1);
    let place = bench.text("seen/places.txt");
    assert!(place.starts_with("0 "), "an empty folder: {place}");
    assert!(!place.contains("shop"), "{place}");
    close_settings(&mut h);
    ask(&mut h, "Say hello");
    until(&mut h, "the refusal", |h| shows(h, KEPT));
    assert_eq!(bench.starts(), 1);
}

fn editing_makes_the_result_old() {
    let bench = Bench::new(json!([]));
    let mut h = bench.open();
    edit_agent(&mut h);
    check(&mut h, WORKS);
    fill_in(&mut h, "Name", "Helper");
    assert!(shows(&h, WORKS) && !shows(&h, OLD));
    let args = format!("{}\n{}\n--more", fake::ARG, bench.seen.display());
    fill_in(&mut h, "Arguments", &args);
    assert!(!shows(&h, WORKS) && shows(&h, OLD));
    // Changed while it works, what comes of it is old too.
    bench.script(waiting());
    sign_in_for_long(&mut h, &bench);
    fill_in(&mut h, "Arguments", &format!("{args}\n--again"));
    reach(&mut h, "Stop the check");
    until(&mut h, "the result", |h| shows(h, OLD));
    assert!(!shows(&h, "Check stopped."));
    assert!(!beats(&bench));
    assert_eq!(bench.copies(), 0);
}

/// Nothing goes on behind settings that nobody sees any more.
fn closing_the_settings_stops_the_check() {
    for way in ["closed", "saved", "cancelled", "quit"] {
        let bench = Bench::new(json!([]));
        bench.script(waiting());
        let mut h = bench.open();
        edit_agent(&mut h);
        sign_in_for_long(&mut h, &bench);
        match way {
            "closed" => close_settings(&mut h),
            "saved" => save_agent(&mut h),
            "cancelled" => reach(&mut h, "Cancel"),
            _ => close(&mut h),
        }
        settle(&mut h, 100);
        assert!(!beats(&bench), "{way}");
        assert_eq!(h.state().is_closing(), way == "quit", "{way}");
        // Its thread removes the folder.
        until(&mut h, "its folder gone", |_| bench.copies() == 0);
        if way == "closed" {
            edit_agent(&mut h);
            assert!(!shows(&h, "Stop the check"));
        }
    }
}

fn the_ending_opens_the_form_of_its_agent() {
    let bench = Bench::new(json!([]));
    bench.script(signed_out(json!({})));
    let second = ExternalAgent {
        name: "Second agent".into(),
        ..bench.agent()
    };
    let agents = vec![second, bench.agent()];
    let mut h = bench.window(|_| {}, agents, vec2(1400.0, 1400.0));
    click(&mut h, "Agent: Second agent");
    click(&mut h, AGENT);
    ask_and_agree(&mut h, "Say hello");
    until(&mut h, "how to sign in", |h| {
        shows(h, "Open its settings and click “Check”")
    });
    // Whichever is chosen since.
    click(&mut h, "Agent: Agent of Nora");
    click(&mut h, "Second agent");
    let settings = |h: &mut Window| {
        // That of the turn: the one of the panel is above it.
        click(h, "Open the agent's settings");
        settle(h, 200);
    };
    let named = |h: &Window| {
        let fields = h.query_all(by().role(Role::TextInput));
        let mut said = fields.filter_map(|n| n.accesskit_node().value());
        said.any(|value| value == AGENT)
    };
    settings(&mut h);
    assert!(shows(&h, "Advanced") && named(&h), "{:?}", texts(&h));
    check(&mut h, ASKS_TO_SIGN_IN);
    reach(&mut h, "Sign in: With a key");
    until(&mut h, "the result", |h| shows(h, WORKS));
    close_settings(&mut h);
    // Taken away since: the list of those there are.
    h.state_mut().change_settings(|s| s.ai.remove_agent(AGENT));
    settings(&mut h);
    assert!(!shows(&h, "Advanced"));
    assert!(shows(&h, ADD));
}

fn the_smallest_window_checks_an_agent() {
    for locale in Locale::ALL {
        let bench = Bench::new(json!([]));
        bench.script(signed_out(json!({})));
        let t = locale.strings();
        let size = vec2(640.0, 420.0);
        let mut h = bench.window(|_| {}, vec![bench.agent()], size);
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        settle(&mut h, 100);
        click(&mut h, t.xa_fix);
        until(&mut h, "the form", |h| shows(h, t.xa_advanced));
        settle(&mut h, 100);
        let cross = h.query_all(by().label("Close window")).last();
        let cross = cross.expect("the button that closes").rect();
        assert!(cross.top() >= 0.0, "in reach: {cross:?}");
        let button = format!("  {}", t.xc_check);
        let see = |h: &mut Window, text: &str| {
            let found = h.query_all(by().label_contains(text)).last();
            found.expect(text).scroll_to_me();
            settle(h, 300);
            assert_eq!(outside(h, size), [""; 0]);
        };
        see(&mut h, t.xc_about);
        assert!(shows(&h, &button), "the sentence is beside the button");
        assert_eq!(bench.starts(), 0, "and there before any click");
        reach(&mut h, &button);
        until(&mut h, "how to sign in", |h| shows(h, t.xc_sign_in));
        settle(&mut h, 300);
        // What came of it is brought into view, from its first words.
        let said = h.query_all(by().label_contains(t.xc_sign_in)).last();
        let said = said.unwrap().rect();
        assert!(said.top() > cross.bottom(), "{said:?}");
        assert!(said.bottom() < size.y - 60.0, "{said:?}");
        see(&mut h, t.xc_sign_in_note);
        let way = t.xc_sign_in_with.replace("{}", "With a key");
        reach(&mut h, &way);
        until(&mut h, "the result", |h| shows(h, t.xc_ok));
        for text in [t.xc_ok_limit, t.xc_modes_about, t.xc_modes_later] {
            see(&mut h, text);
        }
    }
}

// ── The panel ───────────────────────────────────────────────────────────

fn the_panel_is_for_the_agent_chosen() {
    let bench = Bench::new(json!([say("Done.")]));
    let mut h = bench.open();
    assert!(shows(&h, "What should Agent of Nora do in this project?"));
    assert!(shows(&h, "It may send them to its own service."));
    // No provider is asked anything, though another one is there now.
    let provider = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    provider.set_nonblocking(true).unwrap();
    let address = format!("http://{}/v1", provider.local_addr().unwrap());
    h.state_mut().change_settings(|s| {
        s.ai.addresses.insert("custom".into(), address);
    });
    settle(&mut h, 500);
    assert!(provider.accept().is_err(), "a provider was asked");
    // That of VYRON has its model.
    click(&mut h, "Agent: Agent of Nora");
    click(&mut h, "VYRON's agent");
    settle(&mut h, 100);
    assert_eq!(h.state().settings().ai.agent, "");
    assert!(shows(&h, "Agent: VYRON's agent"));
    assert!(!shows(&h, "What should Agent of Nora do"));
    until(&mut h, "the provider asked", |_| provider.accept().is_ok());
    click(&mut h, "Agent: VYRON's agent");
    click(&mut h, AGENT);
    settle(&mut h, 100);
    assert_eq!(h.state().settings().ai.agent, AGENT);
}

fn a_follow_up_knows_what_was_accepted() {
    let bench = Bench::new(json!([
        write("a.txt", "of the agent\n"),
        write("b.txt", "b\n"),
        write("package.json", "{}\n"),
    ]));
    let mut h = bench.open();
    assert!(!shows(&h, "will not be in its next copy"));
    ask_and_agree(&mut h, "Make files");
    until(&mut h, "the changes", |h| shows(h, WRITE));
    over(&mut h);
    assert!(shows(&h, "will not be in its next copy"));
    click(&mut h, "b.txt  ");
    click(&mut h, "Piece 1 of 1");
    click(&mut h, WRITE);
    until(&mut h, "the writing", |h| shows(h, "Undo all"));
    assert!(!bench.shop.join("b.txt").exists());
    assert!(!bench.shop.join("package.json").exists(), "nobody read it");

    bench.script(json!({ "turn": [{ "read": "a.txt" }, say("It is there.")] }));
    ask(&mut h, "Read it again");
    until(&mut h, "the second answer", |h| shows(h, "It is there."));
    over(&mut h);
    let prompt = bench.prompt();
    for told in [
        "Read it again",
        "I accepted your changes to: a.txt.",
        "I refused those to: b.txt.",
        "I have not decided on: package.json.",
    ] {
        assert!(prompt.contains(told), "{told}\n{prompt}");
    }
    assert!(bench.text("seen/read.txt").contains("of the agent"));
}

/// The same mission by two agents, one of which breaks a test: it is seen
/// before anything is written, and the other is the one kept.
fn of_two_solutions_the_one_that_breaks_a_test_is_seen() {
    let add = "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n";
    let tests = "\n#[test]\nfn adds() {\n    assert_eq!(add(2, 3), 5);\n}\n";
    let old = format!("{add}{tests}");
    let good = old.replace("a + b", "b + a");
    let bad = old.replace("a + b", "a - b");
    let bench = Bench::new(json!([write("src/lib.rs", &bad), say("Shorter.")]));
    bench.put("shop/src/lib.rs", &old);
    let manifest =
        "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n";
    bench.put("shop/Cargo.toml", manifest);
    // Another agent, with what it does and what it sees.
    let second = bench.dir.join("seen-second");
    let turn = json!([write("src/lib.rs", &good), say("The other way round.")]);
    bench.put(
        "seen-second/script.json",
        &json!({ "turn": turn }).to_string(),
    );
    let mut other = bench.agent();
    other.name = SECOND.into();
    other.args[1] = second.to_str().unwrap().into();
    let mut h = bench.window(|_| {}, vec![bench.agent(), other], vec2(1400.0, 2400.0));
    assert!(!shows(&h, "Try another solution"));
    ask_and_agree(&mut h, "Make add shorter");
    until(&mut h, "the first one", |h| {
        shows(h, "Try another solution")
    });
    over(&mut h);

    // The same request, to the other agent.
    click(&mut h, "Agent: Agent of Nora");
    click(&mut h, SECOND);
    settle(&mut h, 100);
    click(&mut h, "Try another solution");
    until(&mut h, "the card", |h| shows(h, "Start Agent of the shop"));
    click(&mut h, "Start Agent of the shop");
    until(&mut h, "both", |h| shows(h, "Two solutions"));
    over(&mut h);
    let received = bench.text("seen-second/received.txt");
    assert!(received.contains("Make add shorter"));
    for told in ["Shorter.", "I have not decided"] {
        assert!(!received.contains(told), "it is told of the first: {told}");
    }
    assert_eq!(bench.text("shop/src/lib.rs"), old);
    assert!(!shows(&h, "Try another solution"));
    assert!(shows(&h, "This system has no wall") && shows(&h, "cargo test"));

    click(&mut h, "Run the tests on both");
    // A project is built three times.
    let start = Instant::now();
    while !shows(&h, "Solution 1 breaks: ") {
        assert!(start.elapsed().as_secs() < 180, "{}", texts(&h).join("\n"));
        settle(&mut h, 100);
    }
    assert!(shows(&h, "adds") && !shows(&h, "Solution 2 breaks: "));
    assert!(shows(&h, "1 pass") && shows(&h, "1 fail"));
    assert_eq!(bench.text("shop/src/lib.rs"), old, "nothing is written yet");
    assert!(!bench.shop.join("target").exists(), "nothing runs there");

    click(&mut h, "Keep solution 2");
    until(&mut h, "the one kept", |h| !shows(h, "Two solutions"));
    assert_eq!(bench.text("shop/src/lib.rs"), good);
    settle(&mut h, 100);
    assert!(!shows(&h, WRITE), "the other is refused");
    assert_eq!(bench.copies(), 0);
}

fn a_question_waits_with_the_panel_hidden() {
    let bench = Bench::new(json!([ask_to_run("wait", json!([]))]));
    let mut h = bench.open();
    ask_and_agree(&mut h, "Wait");
    h.state_mut().run(CommandId::ToggleRightSidebar);
    let waits = "Agent of Nora is waiting for your answer.";
    let said = || LOG.lock().unwrap().matches(waits).count();
    let before = said();
    until(&mut h, "the status bar", |h| shows(h, waits));
    // The panel slides away.
    until(&mut h, "no question", |h| !shows(h, "Allow this time"));
    settle(&mut h, 300);
    assert_eq!(said(), before + 1, "once, not at each drawing");
    h.state_mut().run(CommandId::ToggleRightSidebar);
    until(&mut h, "the question", |h| shows(h, "Allow this time"));
    settle(&mut h, 600);
    click(&mut h, "Refuse");
    over(&mut h);
}

/// Each text on screen that sticks out of a window of this size, by its left
/// or its right; what is above or under is scrolled away.
fn outside(h: &Window, size: egui::Vec2) -> Vec<String> {
    let all = h.query_all(by().predicate(|_| true));
    let placed = all.filter(|n| n.accesskit_node().bounding_box().is_some());
    let out = placed.filter(|n| {
        let place = n.rect();
        let node = n.accesskit_node();
        let said = node.label().or(node.value()).unwrap_or_default();
        let seen = place.bottom() > 0.0 && place.top() < size.y;
        let out = place.right() > size.x + 0.5 || place.left() < -0.5;
        !said.trim().is_empty() && seen && out
    });
    out.map(|n| format!("{:?} {:?}", n.accesskit_node().label(), n.rect()))
        .collect()
}

fn the_smallest_window_holds_all_of_it() {
    let bench = Bench::new(at_work());
    for locale in Locale::ALL {
        let t = locale.strings();
        // The smallest the window of VYRON can be.
        let size = vec2(640.0, 420.0);
        let mut h = bench.window(|_| {}, vec![bench.agent()], size);
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        settle(&mut h, 100);
        let agent = t.xa_which.replace("{}", AGENT);
        assert!(shows(&h, &agent), "{:?}", texts(&h));
        assert_eq!(outside(&h, size), [""; 0]);
        ask(&mut h, "Shout");
        let start = t.xa_agree_go.replace("{}", AGENT);
        until(&mut h, "the start", |h| {
            shows(h, &start) || shows(h, t.xa_once)
        });
        if shows(&h, &start) {
            // Under the conversation of before, and in sight all the same.
            settle(&mut h, 100);
            let floor = span(&h, &agent).0;
            assert!(span(&h, &start).1 <= floor, "{:?}", span(&h, &start));
            click(&mut h, &start);
        }
        until(&mut h, "the question", |h| shows(h, t.xa_once));
        settle(&mut h, 200);
        assert_eq!(outside(&h, size), [""; 0]);
        // Leaving.
        h.state_mut().quit();
        settle(&mut h, 100);
        assert!(shows(&h, t.xa_leave_title));
        assert!(shows(&h, t.xa_leave_go) && shows(&h, t.xa_leave_stay));
        assert_eq!(outside(&h, size), [""; 0]);
        click(&mut h, t.xa_leave_go);
        assert!(h.state().is_closing());
    }
}

/// The top and the bottom of what says this.
fn span(h: &Window, text: &str) -> (f32, f32) {
    let found = h.query_all(by().label_contains(text)).last();
    let place = found.expect(text).rect();
    (place.top(), place.bottom())
}

fn the_smallest_window_reviews_the_changes() {
    for locale in Locale::ALL {
        let bench = Bench::new(json!([write("src/cart.rs", &CART.replace("one", "ONE"))]));
        let t = locale.strings();
        let second = ExternalAgent {
            name: "Second agent".into(),
            ..bench.agent()
        };
        let agents = vec![bench.agent(), second];
        let mut h = bench.window(|_| {}, agents, vec2(640.0, 420.0));
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        settle(&mut h, 100);
        let which = |name: &str| t.xa_which.replace("{}", name);
        // The conversation is over this line, and under the header.
        let floor = |h: &Window, name: &str| span(h, &which(name)).0;
        let roof = |h: &Window| span(h, t.ai_new).1;
        let room = floor(&h, AGENT);
        assert!(room - roof(&h) > 120.0, "{room}");
        let reach = |h: &mut Window, text: &str| {
            let found = h.query_all(by().label_contains(text)).last();
            found.expect(text).scroll_to_me();
            settle(h, 300);
        };
        ask(&mut h, "Shout");
        let start = t.xa_agree_go.replace("{}", AGENT);
        until(&mut h, "the card", |h| shows(h, &start));
        reach(&mut h, &start);
        click(&mut h, &start);
        let button = format!("  {}", t.agent_write_accepted);
        until(&mut h, "the changes", |h| shows(h, &button));
        over(&mut h);
        // What is said of the next request takes nothing from the review.
        assert!(shows(&h, t.xa_pending_next));
        assert_eq!(floor(&h, AGENT), room);
        // Nor does what another agent would be given: said where it is seen,
        // even if the person was reading something above.
        reach(&mut h, "Shout");
        click(&mut h, &which(AGENT));
        click(&mut h, "Second agent");
        settle(&mut h, 300);
        assert_eq!(floor(&h, "Second agent"), room);
        let (above, below) = span(&h, t.xa_privacy);
        let top = roof(&h);
        assert!(above > top && below < room, "{top} {above} {below}");
        click(&mut h, &which("Second agent"));
        click(&mut h, AGENT);
        settle(&mut h, 100);

        reach(&mut h, "src/cart.rs  ");
        click(&mut h, "src/cart.rs  ");
        let piece = t.agent_piece.replacen("{}", "1", 2);
        for what in [&piece, &button] {
            reach(&mut h, what);
            let (above, below) = span(&h, what);
            assert!(above > roof(&h) && below < room, "{what}: {above} {below}");
        }
        click(&mut h, &button);
        until(&mut h, "the writing", |h| shows(h, t.agent_revert_all));
        assert_eq!(bench.text("shop/src/cart.rs"), CART.replace("one", "ONE"));
    }
}

// ── What is never written ───────────────────────────────────────────────

/// All that VYRON wrote to its log, with every field.
static LOG: Mutex<String> = Mutex::new(String::new());

/// Keeps the log.
struct Log;

impl tracing::field::Visit for Log {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
        log.push_str(&format!("{}={value:?}\n", field.name()));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        span.record(&mut Log);
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Log);
    }

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut Log);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// The files under this folder that hold one of these texts.
fn holding(dir: &Path, texts: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(holding(&path, texts));
            continue;
        }
        let bytes = std::fs::read(&path).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        for part in texts.iter().filter(|part| text.contains(**part)) {
            found.push(format!("{part} in {}", path.display()));
        }
    }
    found
}

/// The conversation is kept for the next launch, without its secrets, and
/// nothing of it goes anywhere else but the request and the command allowed,
/// in the journal; turned off, there is only the journal.
fn no_secret_and_no_question_is_written_anywhere() {
    for kept in [true, false] {
        what_an_agent_said_is_written_only_there(kept);
    }
}

fn what_an_agent_said_is_written_only_there(kept: bool) {
    // A key as VYRON knows them, and words nothing would hide.
    let key = format!("ghp_{}", "Q7w8E9r0T1".repeat(4));
    let words = |what: &str| ["nora", what, "7431"].join("-");
    let (request, command, last, said) = (
        words("asks"),
        words("runs"),
        words("falls"),
        words("answers"),
    );
    let bench = Bench::new(json!([
        say(&said),
        ask_to_run(&format!("send {command} {key}"), json!([])),
        { "exit": 3, "words": format!("{last} {key}") },
    ]));
    let mut h = bench.open();
    h.state_mut()
        .change_settings(|s| s.ai.keep_conversations = kept);
    ask_and_agree(&mut h, &format!("{request} with {key}"));
    until(&mut h, "the question", |h| shows(h, &command));
    // The question shows all of it, and says nothing to the log.
    assert!(shows(&h, &key));
    settle(&mut h, 600);
    click(&mut h, "Allow this time");
    until(&mut h, "the crash", |h| shows(h, "stopped unexpectedly"));
    click(&mut h, "Its last messages");
    assert!(shows(&h, &last));
    over(&mut h);
    let prompt = bench.prompt();
    assert!(
        prompt.contains(&request) && !prompt.contains(&key),
        "{prompt}"
    );
    close(&mut h);
    assert!(h.state().is_closing());
    drop(h);

    let all = [&key, &request, &command, &last, &said].map(String::as_str);
    assert!(bench.dir.join("config").is_dir() && bench.dir.join("data").is_dir());
    assert_eq!(holding(&bench.dir.join("config"), &all), [""; 0]);
    let conversations = bench.paths().conversations;
    let journal = bench.paths().ai_journal;
    let is_in = |found: &String, folder: &Path| found.contains(&*folder.to_string_lossy());
    let (there, elsewhere): (Vec<_>, Vec<_>) = holding(&bench.dir.join("data"), &all)
        .into_iter()
        .partition(|found| is_in(found, &conversations));
    let (mut written, elsewhere): (Vec<_>, Vec<_>) = elsewhere
        .into_iter()
        .partition(|found| is_in(found, &journal));
    assert_eq!(elsewhere, [""; 0]);
    // The journal says what was asked and what was allowed: neither the key,
    // nor what the agent said.
    written.sort();
    assert_eq!(written.len(), 2, "{written:?}");
    assert!(written[0].starts_with(&request) && written[1].starts_with(&command));
    // What the person asked, and never the key that was in it.
    assert_eq!(there.len(), usize::from(kept), "{there:?}");
    assert!(there.iter().all(|found| found.starts_with(&request)));
    let log = LOG.lock().unwrap().clone();
    assert!(log.contains("external agent ended: crashed"), "{log}");
    for part in all {
        assert!(!log.contains(part), "{part} in the log");
    }
}

/// What the variable given to an agent holds: never to be seen anywhere.
const KEPT_VALUE: &str = "a-value-of-nora-5519";

/// Starts this program again with a variable that an agent is given: it
/// cannot be set in a program that has threads.
fn with_a_variable() {
    if std::env::var_os("NORA_KEPT").is_some() {
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(std::env::args_os().skip(1))
        .env("NORA_KEPT", KEPT_VALUE)
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}

fn main() {
    // The server of the project, as the program of VYRON does.
    if let Some(code) = vyron_ui::lend::instead(std::env::args_os().skip(1)) {
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        return;
    }
    fake::serve_if_asked();
    fake_server::serve_if_asked();
    with_a_variable();
    tracing::subscriber::set_global_default(Log).unwrap();
    let tests: &[(&str, fn())] = &[
        (
            "from_the_request_to_the_changes_accepted",
            from_the_request_to_the_changes_accepted,
        ),
        (
            "what_vyron_understands_is_lent_unless_the_person_says_no",
            what_vyron_understands_is_lent_unless_the_person_says_no,
        ),
        (
            "who_agreed_before_anything_was_lent_is_asked_again",
            who_agreed_before_anything_was_lent_is_asked_again,
        ),
        (
            "what_the_agent_is_given_is_told",
            what_the_agent_is_given_is_told,
        ),
        (
            "the_sentence_comes_once_for_each_agent",
            the_sentence_comes_once_for_each_agent,
        ),
        (
            "nothing_starts_in_a_folder_not_trusted",
            nothing_starts_in_a_folder_not_trusted,
        ),
        (
            "nothing_starts_without_a_folder_nor_without_its_program",
            nothing_starts_without_a_folder_nor_without_its_program,
        ),
        (
            "a_program_of_the_project_is_not_an_agent",
            a_program_of_the_project_is_not_an_agent,
        ),
        (
            "another_project_opened_before_the_yes_starts_nothing",
            another_project_opened_before_the_yes_starts_nothing,
        ),
        (
            "a_project_closed_before_the_yes_starts_nothing",
            a_project_closed_before_the_yes_starts_nothing,
        ),
        (
            "trust_given_from_elsewhere_ends_the_card",
            trust_given_from_elsewhere_ends_the_card,
        ),
        (
            "another_project_is_not_told_what_was_said_here",
            another_project_is_not_told_what_was_said_here,
        ),
        (
            "open_files_are_saved_before_the_copy",
            open_files_are_saved_before_the_copy,
        ),
        (
            "a_file_that_cannot_be_saved_stops_everything",
            a_file_that_cannot_be_saved_stops_everything,
        ),
        (
            "a_file_changed_on_both_sides_is_not_overwritten",
            a_file_changed_on_both_sides_is_not_overwritten,
        ),
        (
            "a_text_restored_is_not_saved_over_a_newer_file",
            a_text_restored_is_not_saved_over_a_newer_file,
        ),
        (
            "old_changes_wait_while_an_agent_works",
            old_changes_wait_while_an_agent_works,
        ),
        (
            "a_file_being_typed_in_is_not_written",
            a_file_being_typed_in_is_not_written,
        ),
        (
            "a_crash_in_the_middle_keeps_the_changes_made",
            a_crash_in_the_middle_keeps_the_changes_made,
        ),
        (
            "a_try_that_left_nothing_gives_its_place",
            a_try_that_left_nothing_gives_its_place,
        ),
        (
            "trying_again_is_for_the_agent_of_the_turn",
            trying_again_is_for_the_agent_of_the_turn,
        ),
        (
            "a_private_file_left_out_is_not_asked_about_again",
            a_private_file_left_out_is_not_asked_about_again,
        ),
        ("stop_keeps_what_was_done", stop_keeps_what_was_done),
        ("stop_during_the_question", stop_during_the_question),
        (
            "stop_during_the_card_gives_the_request_back",
            stop_during_the_card_gives_the_request_back,
        ),
        ("sign_in_needed_says_how", sign_in_needed_says_how),
        ("an_agent_that_never_asks", an_agent_that_never_asks),
        (
            "without_questions_ends_with_the_project",
            without_questions_ends_with_the_project,
        ),
        (
            "closing_the_window_leaves_no_program",
            closing_the_window_leaves_no_program,
        ),
        (
            "leaving_is_asked_first_and_each_time",
            leaving_is_asked_first_and_each_time,
        ),
        (
            "another_conversation_stops_the_agent",
            another_conversation_stops_the_agent,
        ),
        (
            "changes_wait_for_their_project",
            changes_wait_for_their_project,
        ),
        (
            "what_changed_meanwhile_is_said",
            what_changed_meanwhile_is_said,
        ),
        (
            "a_deleted_text_is_found_again",
            a_deleted_text_is_found_again,
        ),
        (
            "what_was_accepted_is_found_after_a_restart",
            what_was_accepted_is_found_after_a_restart,
        ),
        (
            "what_has_no_copy_is_asked_about",
            what_has_no_copy_is_asked_about,
        ),
        (
            "leaving_waits_for_the_files_being_written",
            leaving_waits_for_the_files_being_written,
        ),
        (
            "what_is_typed_meanwhile_is_not_saved_over_what_was_accepted",
            what_is_typed_meanwhile_is_not_saved_over_what_was_accepted,
        ),
        (
            "an_online_project_needs_its_own_trust",
            an_online_project_needs_its_own_trust,
        ),
        (
            "an_agent_does_not_make_again_what_is_only_online",
            an_agent_does_not_make_again_what_is_only_online,
        ),
        (
            "neovim_saves_first_and_is_asked_after",
            neovim_saves_first_and_is_asked_after,
        ),
        (
            "an_agent_is_added_without_writing_a_file",
            an_agent_is_added_without_writing_a_file,
        ),
        (
            "a_key_in_the_arguments_is_refused",
            a_key_in_the_arguments_is_refused,
        ),
        (
            "a_file_of_the_project_is_refused_with_its_name",
            a_file_of_the_project_is_refused_with_its_name,
        ),
        (
            "renaming_and_removing_follow_everywhere",
            renaming_and_removing_follow_everywhere,
        ),
        (
            "what_cannot_start_leads_to_its_form",
            what_cannot_start_leads_to_its_form,
        ),
        (
            "an_agent_is_added_checked_and_does_a_task_without_writing_a_file",
            an_agent_is_added_checked_and_does_a_task_without_writing_a_file,
        ),
        (
            "a_sign_in_that_is_forgotten_is_said",
            a_sign_in_that_is_forgotten_is_said,
        ),
        (
            "a_refused_task_leads_to_signing_in",
            a_refused_task_leads_to_signing_in,
        ),
        (
            "what_the_agent_writes_to_sign_in_is_seen",
            what_the_agent_writes_to_sign_in_is_seen,
        ),
        (
            "the_settings_of_an_agent_are_never_those_of_another",
            the_settings_of_an_agent_are_never_those_of_another,
        ),
        (
            "a_check_in_a_folder_not_trusted",
            a_check_in_a_folder_not_trusted,
        ),
        ("editing_makes_the_result_old", editing_makes_the_result_old),
        (
            "closing_the_settings_stops_the_check",
            closing_the_settings_stops_the_check,
        ),
        (
            "the_ending_opens_the_form_of_its_agent",
            the_ending_opens_the_form_of_its_agent,
        ),
        (
            "a_server_of_tools_goes_only_to_the_agents_it_was_given_to",
            a_server_of_tools_goes_only_to_the_agents_it_was_given_to,
        ),
        (
            "a_server_of_tools_is_added_tried_and_used",
            a_server_of_tools_is_added_tried_and_used,
        ),
        (
            "the_smallest_window_checks_an_agent",
            the_smallest_window_checks_an_agent,
        ),
        (
            "the_panel_is_for_the_agent_chosen",
            the_panel_is_for_the_agent_chosen,
        ),
        (
            "a_follow_up_knows_what_was_accepted",
            a_follow_up_knows_what_was_accepted,
        ),
        (
            "of_two_solutions_the_one_that_breaks_a_test_is_seen",
            of_two_solutions_the_one_that_breaks_a_test_is_seen,
        ),
        (
            "a_question_waits_with_the_panel_hidden",
            a_question_waits_with_the_panel_hidden,
        ),
        (
            "the_smallest_window_holds_all_of_it",
            the_smallest_window_holds_all_of_it,
        ),
        (
            "the_smallest_window_reviews_the_changes",
            the_smallest_window_reviews_the_changes,
        ),
        (
            "no_secret_and_no_question_is_written_anywhere",
            no_secret_and_no_question_is_written_anywhere,
        ),
    ];
    // A name given on the command line runs only the tests that contain it.
    let filter: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let (mut passed, mut failed) = (0, 0);
    for (name, test) in tests {
        if !filter.is_empty() && !filter.iter().any(|f| name.contains(f.as_str())) {
            continue;
        }
        let start = Instant::now();
        match std::panic::catch_unwind(test) {
            Ok(()) => {
                println!(
                    "test {name} ... ok ({:.1} s)",
                    start.elapsed().as_secs_f32()
                );
                passed += 1;
            }
            Err(_) => {
                println!("test {name} ... FAILED");
                failed += 1;
            }
        }
    }
    // The same line as the test harness, for the tools that read it.
    let verdict = if failed > 0 { "FAILED" } else { "ok" };
    println!("test result: {verdict}. {passed} passed; {failed} failed; 0 ignored");
    if failed > 0 {
        std::process::exit(1);
    }
}
