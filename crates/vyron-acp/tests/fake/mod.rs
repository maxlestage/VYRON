//! An agent that behaves, or misbehaves, for the tests: the test program
//! runs itself as this agent (see `serve_if_asked`).
//!
//! It is the agent when it runs with `--fake-acp` and a scenario. It writes
//! in the folder it runs in: `starts.txt` gets a line for every start, and
//! `received.txt` every message it was sent.

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::time::Duration;

/// The argument that makes the test program an agent.
pub const ARG: &str = "--fake-acp";

/// Runs as an agent when asked to, and then exits; otherwise returns.
pub fn serve_if_asked() {
    let args: Vec<String> = std::env::args().collect();
    let Some(at) = args.iter().position(|a| a == ARG) else {
        return;
    };
    let scenario = args.get(at + 1).cloned().unwrap_or_default();
    if scenario == "dots" {
        // It writes, for a minute, a line without end.
        for _ in 0..1_200 {
            say(".");
            std::thread::sleep(Duration::from_millis(50));
        }
        std::process::exit(0);
    }
    if scenario == "beat" {
        // What an agent started, which would go on for a minute.
        for _ in 0..3_000 {
            note("beats.txt", ".");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::process::exit(0);
    }
    note("starts.txt", &scenario);
    serve(&scenario);
    std::process::exit(0);
}

/// Adds a line to a file of the folder.
fn note(file: &str, line: &str) {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file);
    let _ = writeln!(file.expect("the folder can be written"), "{line}");
}

/// Nobody listens any more: an agent that writes without end would go on.
fn send(message: &Value) {
    say(&format!("{message}\n"));
}

fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    if out
        .write_all(text.as_bytes())
        .and_then(|_| out.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}

fn update(update: Value) {
    let params = json!({ "sessionId": "nora-1", "update": update });
    send(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": params }));
}

/// Starts a second program that keeps the pipes of this one open, and
/// outlives it: nobody waits for it.
#[allow(clippy::zombie_processes)]
fn start_program(scenario: &str) {
    let me = std::env::current_exe().unwrap();
    let mut command = std::process::Command::new(me);
    let _ = command.args([ARG, scenario]).spawn().unwrap();
}

fn start_another() {
    start_program("beat");
    while !std::path::Path::new("beats.txt").exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn serve(scenario: &str) {
    match scenario {
        // It never reads what it is sent.
        "deaf" => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
        "greeting" => println!("Welcome, Nora\n\nnew version available"),
        "log" => loop {
            say("[info] still not the protocol\n");
        },
        "huge-line" => {
            let part = "x".repeat(1 << 20);
            print!("{{\"text\":\"");
            for _ in 0..20 {
                print!("{part}");
            }
            println!("\"}}");
        }
        "crash" | "crash-with-another" => {
            if scenario == "crash-with-another" {
                start_another();
            }
            for i in 0..100 {
                eprintln!("line {i}");
            }
            eprintln!("panic: Nora was not found");
            // Once something was asked.
            let _ = std::io::stdin().lock().read_line(&mut String::new());
            std::process::exit(3);
        }
        "flood" => {
            for i in 0..5_000 {
                send(&json!({ "jsonrpc": "2.0", "method": "count", "params": i }));
            }
        }
        // Gone, but not what it started, which writes on its output.
        "crash-with-dots" => {
            start_program("dots");
            let _ = std::io::stdin().lock().read_line(&mut String::new());
            std::process::exit(3);
        }
        // Why it stops comes a little after its last line.
        "late-words" => {
            say(&"no message\n".repeat(200));
            std::thread::sleep(Duration::from_millis(50));
            eprintln!("panic: Nora was not found");
            std::process::exit(3);
        }
        // It asks without end, and reads no answer.
        "beggar" => loop {
            send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "please" }));
        },
        // Its last answer, after many words, and it is gone.
        "last-words" => {
            let _ = std::io::stdin().lock().read_line(&mut String::new());
            for i in 0..400 {
                send(&json!({ "jsonrpc": "2.0", "method": "count", "params": i }));
            }
            send(&json!({ "jsonrpc": "2.0", "id": 1, "result": "done" }));
            std::process::exit(0);
        }
        "with-another" => start_another(),
        "variables" => {
            let all: serde_json::Map<String, Value> = std::env::vars()
                .map(|(name, value)| (name, Value::from(value)))
                .collect();
            let here = std::env::current_dir().unwrap();
            let params = json!({ "variables": all, "folder": here });
            send(&json!({ "jsonrpc": "2.0", "method": "variables", "params": params }));
        }
        _ => {}
    }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        if line.len() < 100_000 {
            note("received.txt", &line);
        }
        let message = serde_json::from_str(&line).unwrap();
        match scenario.starts_with("tools") {
            true => receive_as_server(scenario, &message),
            false => receive(scenario, &message),
        }
    }
    if scenario == "stubborn" {
        // Its input closed, and it stays.
        std::thread::sleep(Duration::from_secs(60));
    }
}

fn receive(scenario: &str, message: &Value) {
    let answer = |result: Value| {
        send(&json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }));
    };
    match message["method"].as_str() {
        Some("initialize") => match scenario {
            "hang" => {}
            "late" => {
                std::thread::sleep(Duration::from_millis(600));
                answer(json!({ "protocolVersion": 1 }));
            }
            "unreadable" => send(&json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": "what?" },
            })),
            _ => answer(json!({
                "protocolVersion": if scenario == "version-2" { 2 } else { 1 },
                "agentInfo": { "name": "fake", "version": "1.0.0" },
            })),
        },
        Some("session/new") => answer(json!({
            "sessionId": "nora-1",
            "modes": {
                "currentModeId": "free",
                "availableModes": [{ "id": "free", "name": "Free" }, { "id": "ask", "name": "Ask" }],
            },
        })),
        Some("session/set_mode") => answer(json!({})),
        // The answer to a prompt waits for that to the permission asked.
        Some("session/prompt") => {
            note("prompt.txt", &message["id"].to_string());
            update(json!({
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "I run the tests." },
            }));
            update(json!({
                "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Tests",
                "kind": "execute", "rawInput": { "command": "cargo test" },
            }));
            send(&json!({
                "jsonrpc": "2.0", "id": "ask-1", "method": "session/request_permission",
                "params": {
                    "sessionId": "nora-1",
                    "toolCall": { "toolCallId": "t1" },
                    "options": [
                        { "optionId": "a", "name": "Always", "kind": "allow_always" },
                        { "optionId": "o", "name": "Once", "kind": "allow_once" },
                        { "optionId": "n", "name": "No", "kind": "reject_once" },
                    ],
                },
            }));
        }
        None if message["id"] == "ask-1" => {
            let allowed = message["result"]["outcome"]["optionId"] == "o";
            let id = std::fs::read_to_string("prompt.txt").unwrap();
            let id: i64 = id.trim().parse().unwrap();
            let reason = if allowed { "end_turn" } else { "cancelled" };
            send(&json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": reason } }));
        }
        _ => {}
    }
}

/// A server of tools, not an agent: how it opens, then its tools.
fn receive_as_server(scenario: &str, message: &Value) {
    let answer = |result: Value| {
        send(&json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }));
    };
    let refuse = |code: i64, text: &str| {
        let error = json!({ "code": code, "message": text });
        send(&json!({ "jsonrpc": "2.0", "id": message["id"], "error": error }));
    };
    let alone = scenario == "tools-alone";
    let params = &message["params"];
    let version = &params["_meta"]["io.modelcontextprotocol/protocolVersion"];
    match message["method"].as_str() {
        Some("initialize") => match scenario {
            "tools-alone" => refuse(-32601, "unknown method"),
            "tools-closed" => refuse(-32603, "no token for Nora"),
            "tools-old" => answer(json!({ "protocolVersion": "2023-01-01" })),
            "tools-hang" => {}
            _ => answer(json!({
                "protocolVersion": "2025-06-18",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "shop", "version": "1" },
            })),
        },
        Some("server/discover") if alone && version == "2026-07-28" => {
            answer(json!({ "supportedVersions": ["2026-07-28"], "capabilities": { "tools": {} } }));
        }
        _ if message["id"].is_null() => {}
        // Each request says its version, or none does.
        Some(_) if alone != version.is_string() => refuse(-32602, "which version?"),
        // The answer to what it asked in the middle of a call.
        None => {
            let known = message["error"]["code"] == -32601;
            let id = message["id"].as_str().unwrap_or_default();
            match id {
                "please" => send(&json!({ "jsonrpc": "2.0", "id": "ping", "method": "ping" })),
                _ => {
                    let call = std::fs::read_to_string("call.txt").unwrap();
                    let id: i64 = call.trim().parse().unwrap();
                    let text = format!("{} {known}", message["result"]);
                    let content = json!([{ "type": "text", "text": text }]);
                    send(&json!({ "jsonrpc": "2.0", "id": id, "result": { "content": content } }));
                }
            }
        }
        Some("tools/list") if params["cursor"] == "2" => answer(json!({ "tools": [
            { "name": "slow", "title": "Waits" },
            { "name": "find_order", "description": "Another of the same name" },
            { "name": "not a name" },
            { "description": "Without a name" },
        ] })),
        Some("tools/list") => answer(json!({
            "tools": [{
                "name": "find_order",
                "description": "Finds an order of Nora",
                "inputSchema": { "type": "object", "properties": { "id": { "type": "integer" } } },
            }, { "name": "ask", "description": "Asks before it answers" }],
            "nextCursor": "2",
        })),
        Some("tools/call") => match params["name"].as_str() {
            Some("find_order") => answer(json!({
                "content": [
                    { "type": "text", "text": format!("Order {}", params["arguments"]["id"]) },
                    { "type": "image", "data": "aGk=", "mimeType": "image/png" },
                    { "type": "resource_link", "uri": "shop://12", "name": "12" },
                ],
                "isError": params["arguments"]["id"] == 0,
            })),
            Some("ask") => {
                note("call.txt", &message["id"].to_string());
                let id = json!("please");
                send(&json!({ "jsonrpc": "2.0", "id": id, "method": "sampling/createMessage" }));
            }
            Some("numbers") => answer(json!({ "content": [], "structuredContent": { "n": 3 } })),
            Some("crash") => {
                eprintln!("panic: Nora was not found");
                std::process::exit(3);
            }
            Some("slow") => {}
            _ => refuse(-32602, "Unknown tool"),
        },
        Some(_) => refuse(-32601, "unknown method"),
    }
}
