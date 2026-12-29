//! What VYRON understands of the project is lent to the agent, that starts
//! the server itself: for reading, and without what is private.

use super::*;
use vyron_agent::lend::Lending;
use vyron_understand::brief::Sources;
use vyron_understand::test_radar::{Outcome as Came, Run, TestResult};

const LAST: &str = "2026-07-28";

/// What a request of the last version says with it.
fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": LAST,
        "io.modelcontextprotocol/clientCapabilities": {},
    })
}

fn call(tool: &str, given: Value) -> Value {
    let params = json!({ "name": tool, "arguments": given, "_meta": meta() });
    json!({ "jsonrpc": "2.0", "id": tool, "method": "tools/call", "params": params })
}

/// A project with a history, tests and notes.
fn shop() -> Bench {
    let bench = Bench::new();
    let cart = "pub fn total(items: &[u32]) -> u32 {\n    items.iter().sum()\n}\n";
    bench.put("src/cart.rs", cart);
    let pay = "use crate::cart::total;\npub fn pay() -> u32 {\n    total(&[1])\n}\n";
    bench.put("src/pay.rs", pay);
    bench.put("src/lib.rs", "pub mod cart;\npub mod pay;\n");
    bench.put(
        "Cargo.toml",
        "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1.0.1\"\n",
    );
    let notes = json!({ "version": 1, "entries": [
        { "id": 1, "kind": "decision", "title": "Prices in cents", "body": "Never a float.",
          "author": "Nora Petit", "time": 1 },
    ] });
    bench.put(".vyron/memory.json", &notes.to_string());
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "-A", "-f"],
        &["commit", "-q", "-m", "Open the shop"],
    ] {
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        let done = git
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            // Nothing goes on in the repository once the command has ended.
            .args(["-c", "commit.gpgsign=false", "-c", "gc.auto=0"])
            .args(["-c", "maintenance.auto=false"])
            .args(args)
            .current_dir(&bench.project)
            .status();
        assert!(done.unwrap().success());
    }
    bench
}

fn lending() -> Lending {
    let failed = TestResult {
        suite: "shop".into(),
        name: "cart::empty".into(),
        outcome: Came::Failed,
        ms: None,
        message: String::new(),
        shots: Vec::new(),
    };
    let run = Run {
        command: "cargo test".into(),
        results: vec![failed],
        ..Run::default()
    };
    Lending {
        program: std::env::current_exe().unwrap(),
        sources: Sources {
            runs: vec![run],
            ..Sources::default()
        },
    }
}

/// What the agent was answered by the server, and whether it left well.
fn answers(bench: &Bench) -> (Vec<Value>, bool) {
    let text = bench.read("server.txt");
    let mut all: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let left = all.pop() == Some(json!(true));
    (all, left)
}

fn text(answer: &Value) -> &str {
    answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{answer}"))
}

/// Lends the project to an agent that asks these things.
fn asked(bench: &Bench, lending: Lending, steps: Value) -> (Vec<Value>, bool) {
    let script = json!({ "turn": steps });
    let mut task = bench.task(&script);
    task.lends = Some(lending);
    let before = bench.bytes();
    let seen = turn_of(bench, &task, |_, _, _| None);
    assert_eq!(seen.ended.outcome, DONE);
    assert_eq!(bench.bytes(), before, "nothing of the project is written");
    answers(bench)
}

fn an_agent_asks_what_vyron_understands_of_the_project() {
    let bench = shop();
    let steps = json!([
        // What it changes in its copy is what the server sees.
        { "write": "src/gift.rs", "text": "pub fn gift() -> u32 {\n    crate::cart::total(&[0])\n}\n" },
        { "server": [
            { "jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": { "_meta": meta() } },
            { "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": { "_meta": meta() } },
            call("project_health", json!({})),
            call("team_notes", json!({ "path": "src/cart.rs" })),
            call("test_results", json!({})),
            call("find_symbols", json!({ "query": "gif" })),
            call("definition", json!({ "name": "total" })),
            call("references", json!({ "name": "total" })),
            call("used_by", json!({ "name": "total" })),
            call("imports", json!({ "path": "src/cart.rs" })),
            call("dependencies", json!({})),
            call("hotspots", json!({})),
            call("experts", json!({ "path": "src/cart.rs" })),
            call("history", json!({})),
        ] },
    ]);
    let (all, left) = asked(&bench, lending(), steps);
    assert!(left, "it leaves with the agent");
    assert_eq!(all[0]["result"]["supportedVersions"][0], LAST);
    assert_eq!(all[0]["result"]["resultType"], "complete");
    let tools = all[1]["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    let tried: Vec<_> = all[2..].iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(names, tried, "each one is tried");
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    let expected = [
        "Tests that failed in the last run (1): shop › cart::empty",
        "Prices in cents",
        "cart::empty",
        "src/gift.rs:1: pub fn gift()",
        "src/cart.rs:1",
        "src/pay.rs:3",
        "gift",
        "src/pay.rs",
        "serde 1.0.1",
        "src/cart.rs",
        "Nora Petit",
        "Open the shop",
    ];
    for (answer, expected) in all[2..].iter().zip(expected) {
        assert_eq!(answer["result"]["isError"], false, "{answer}");
        assert!(text(answer).contains(expected), "{expected}: {answer}");
    }
    // It is told that they are there.
    let received = bench.received();
    let prompt = received.last().unwrap()["params"]["prompt"][0]["text"].to_string();
    assert!(prompt.contains("The editor lends you tools"), "{prompt}");
}

fn an_older_client_greets_first_and_mistakes_are_told() {
    let bench = shop();
    let hello = |version: &str| {
        json!({ "jsonrpc": "2.0", "id": version, "method": "initialize",
            "params": { "protocolVersion": version, "capabilities": {},
                "clientInfo": { "name": "agent", "version": "1" } } })
    };
    let old = |id: u64, method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    let odd = json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "1900-01-01" } });
    let steps = json!([{ "server": [
        hello("2025-06-18"),
        hello("2023-01-01"),
        { "jsonrpc": "2.0", "method": "notifications/initialized" },
        old(1, "ping", json!({})),
        old(2, "tools/list", json!({})),
        old(3, "tools/call", json!({ "name": "team_notes" })),
        old(4, "tools/call", json!({ "name": "write_file", "arguments": { "path": "a" } })),
        old(5, "tools/call", json!({ "name": "definition", "arguments": { "name": 3 } })),
        old(6, "tools/call", json!({ "name": "imports", "arguments": { "path": "../other" } })),
        old(7, "resources/list", json!({})),
        old(8, "tools/list", odd),
    ] }]);
    let (all, left) = asked(&bench, lending(), steps);
    assert!(left);
    assert_eq!(all[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(all[0]["result"]["serverInfo"]["name"], "vyron");
    assert_eq!(all[1]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(all[2]["result"], json!({}));
    let list = &all[3]["result"];
    assert_eq!(list["tools"].as_array().unwrap().len(), 12);
    assert!(list["resultType"].is_null() && list["ttlMs"].is_null());
    assert!(text(&all[4]).contains("Prices in cents"));
    assert_eq!(all[5]["error"]["code"], -32602);
    assert_eq!(all[6]["result"]["isError"], true);
    assert!(text(&all[6]).contains("needs \"name\""));
    assert_eq!(all[7]["result"]["isError"], true);
    assert_eq!(all[8]["error"]["code"], -32601);
    assert_eq!(all[9]["error"]["code"], -32022);
    assert_eq!(all[9]["error"]["data"]["supported"][0], LAST);
}

fn what_is_lent_gives_no_secret_and_no_private_file() {
    let bench = shop();
    let token = format!("ghp_{}", "aB3dE5fG7hJ9".repeat(3));
    let notes = json!({ "version": 1, "entries": [
        { "id": 1, "kind": "note", "title": "The key", "body": format!("It is {token}"),
          "author": "Nora Petit", "time": 1 },
    ] });
    bench.put(".vyron/memory.json", &notes.to_string());
    bench.put(
        "src/keys.rs",
        &format!("pub const KEY: &str = \"{token}\";\n"),
    );
    let steps = json!([{ "server": [
        call("team_notes", json!({})),
        call("project_health", json!({})),
        call("definition", json!({ "name": "KEY" })),
        call("history", json!({ "path": ".env" })),
        call("imports", json!({ "path": ".env" })),
    ] }]);
    let (all, _) = asked(&bench, lending(), steps);
    assert!(!bench.read("server.txt").contains(&token), "{all:?}");
    assert!(text(&all[0]).contains("The key"));
    assert!(text(&all[1]).contains("src/keys.rs:1"), "{}", all[1]);
    assert!(text(&all[2]).contains("src/keys.rs:1"), "{}", all[2]);
    assert!(!bench.read("server.txt").contains("Lyon"));
}

/// Git cannot be asked of a project of another computer, by a program apart:
/// nothing false is said.
fn no_history_is_lent_where_git_is_not_here() {
    let bench = shop();
    let mut lending = lending();
    lending.sources.elsewhere = true;
    let steps = json!([{ "server": [
        { "jsonrpc": "2.0", "id": 1, "method": "tools/list" },
        call("history", json!({})),
        call("definition", json!({ "name": "total" })),
    ] }]);
    let (all, _) = asked(&bench, lending, steps);
    let tools = all[0]["result"]["tools"].to_string();
    for name in ["history", "hotspots", "experts", "project_health"] {
        assert!(!tools.contains(&format!("\"name\":\"{name}\"")), "{name}");
    }
    assert_eq!(all[1]["error"]["code"], -32602);
    assert!(text(&all[2]).contains("src/cart.rs:1"));
}

fn an_agent_works_without_when_it_cannot_be_lent() {
    let bench = Bench::new();
    let mut task = bench.task(&json!({ "turn": [] }));
    let gone = Lending {
        program: bench.dir.join("gone"),
        ..Lending::default()
    };
    for lends in [None, Some(gone)] {
        task.lends = lends;
        let seen = turn_of(&bench, &task, |_, _, _| None);
        assert_eq!(seen.ended.outcome, DONE);
        let received = bench.received();
        let new = received.iter().rev().find(|m| m["method"] == "session/new");
        assert_eq!(new.unwrap()["params"]["mcpServers"], json!([]));
        assert!(!received.last().unwrap().to_string().contains("lends you"));
    }
}

pub fn tests() -> Vec<(&'static str, fn())> {
    tests![
        an_agent_asks_what_vyron_understands_of_the_project,
        an_older_client_greets_first_and_mistakes_are_told,
        what_is_lent_gives_no_secret_and_no_private_file,
        no_history_is_lent_where_git_is_not_here,
        an_agent_works_without_when_it_cannot_be_lent,
    ]
}
