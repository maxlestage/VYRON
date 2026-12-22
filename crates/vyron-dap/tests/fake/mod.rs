//! A debugger that misbehaves, for the tests: the test program runs itself
//! as this adapter of the Debug Adapter Protocol (see `serve_if_asked`).
//!
//! It is the adapter when it runs with `--fake-dap`, or under the name
//! `fake-dap`. The scenario comes as the argument after `--fake-dap`, or
//! else from the file `fake-dap.txt` in the folder it runs in:
//!
//! - `silent`: reads everything, answers nothing;
//! - `late`: answers each request half a second late;
//! - `hang-launch`: starts, but never answers `launch`;
//! - `hang-stack`: stops at once, but never answers `stackTrace`;
//! - `stale`: stops at once; the call stack of the first stop is answered
//!   only after that of the second, which comes with `next`;
//! - `running`: the program runs; `pause` needs its thread, 7;
//! - `breakpoints`: stops at each breakpoint set, in the order of the
//!   lines, then the program ends;
//! - `empty-locals`: stops at once, outside of the functions: `Locals` is
//!   empty, the variables are in `Globals`.

#![allow(dead_code)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};

/// The argument that makes the test program an adapter.
pub const ARG: &str = "--fake-dap";

/// The thread of the program debugged.
pub const THREAD: i64 = 7;

/// Runs as an adapter when asked to, and then exits; otherwise returns.
pub fn serve_if_asked() {
    let args: Vec<String> = std::env::args().collect();
    let named = std::path::Path::new(&args[0])
        .file_stem()
        .is_some_and(|n| n == "fake-dap");
    let at = args.iter().position(|a| a == ARG);
    if at.is_none() && !named {
        return;
    }
    let scenario = match at.and_then(|i| args.get(i + 1)) {
        Some(s) => s.clone(),
        None => std::fs::read_to_string("fake-dap.txt")
            .unwrap_or_default()
            .trim()
            .to_owned(),
    };
    serve(&scenario);
    std::process::exit(0);
}

fn read(input: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(n) = line.strip_prefix("Content-Length:") {
            length = n.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length?];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

struct Out {
    seq: i64,
}

impl Out {
    fn send(&mut self, mut message: Value) {
        self.seq += 1;
        message["seq"] = json!(self.seq);
        let body = message.to_string();
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
        let _ = out.flush();
    }

    fn answer(&mut self, request: &Value, body: Value) {
        self.send(json!({
            "type": "response", "request_seq": request["seq"], "command": request["command"],
            "success": true, "body": body,
        }));
    }

    fn refuse(&mut self, request: &Value, why: &str) {
        self.send(json!({
            "type": "response", "request_seq": request["seq"], "command": request["command"],
            "success": false, "message": why,
        }));
    }

    fn event(&mut self, event: &str, body: Value) {
        self.send(json!({ "type": "event", "event": event, "body": body }));
    }

    fn stopped(&mut self, reason: &str) {
        self.event("stopped", json!({ "reason": reason, "threadId": THREAD }));
    }
}

/// The call stack of the stop `n`: one frame, of id `n`, at line `2 + 2n`.
fn stack(n: i64) -> Value {
    json!({ "stackFrames": [{
        "id": n, "name": format!("main#{n}"), "line": 2 + 2 * n, "column": 1,
        "source": { "path": std::env::current_dir().unwrap().join("main.c") },
    }], "totalFrames": 1 })
}

fn serve(scenario: &str) {
    let mut input = BufReader::new(std::io::stdin().lock());
    let mut out = Out { seq: 0 };
    let mut stops = 0;
    let mut held: Option<Value> = None;
    // "gdb": the launch asked, answered once the configuration is done.
    let mut launch: Option<Value> = None;
    // The breakpoints set (file, line), and the one stopped at.
    let mut placed_at: Vec<(Value, i64)> = Vec::new();
    let mut at: Option<(Value, i64)> = None;
    while let Some(request) = read(&mut input) {
        let command = request["command"].as_str().unwrap_or_default().to_owned();
        match scenario {
            "silent" => continue,
            "late" => {
                std::thread::sleep(std::time::Duration::from_millis(500));
                out.answer(&request, json!({}));
                continue;
            }
            _ => {}
        }
        match command.as_str() {
            "initialize" => {
                out.answer(
                    &request,
                    json!({ "supportsConfigurationDoneRequest": true }),
                );
                out.event("initialized", json!({}));
            }
            "launch" if scenario == "hang-launch" => {}
            // As GDB 16 and later: the program starts once the
            // configuration is done, and that comes after `launch`.
            "launch" if scenario == "gdb" => launch = Some(request),
            "configurationDone" if scenario == "gdb" && launch.is_none() => {
                out.refuse(&request, "launch or attach not specified");
            }
            "configurationDone" if scenario == "refuse-configuration" => {
                out.refuse(&request, "the breakpoints could not be read");
            }
            "setBreakpoints" => {
                let placed: Vec<Value> = request["arguments"]["breakpoints"]
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .map(|b| json!({ "verified": true, "line": b["line"] }))
                            .collect()
                    })
                    .unwrap_or_default();
                let file = request["arguments"]["source"]["path"].clone();
                placed_at.retain(|(f, _)| *f != file);
                for b in &placed {
                    placed_at.push((file.clone(), b["line"].as_i64().unwrap_or(0)));
                }
                placed_at.sort_by_key(|(_, line)| *line);
                out.answer(&request, json!({ "breakpoints": placed }));
            }
            "configurationDone" | "continue" if scenario == "breakpoints" => {
                let body = if command == "continue" {
                    json!({ "allThreadsContinued": true })
                } else {
                    json!({})
                };
                out.answer(&request, body);
                let after = at.as_ref().map_or(0, |(_, line)| *line);
                at = placed_at.iter().find(|(_, line)| *line > after).cloned();
                if at.is_some() {
                    stops += 1;
                    out.stopped("breakpoint");
                } else {
                    out.event("exited", json!({ "exitCode": 0 }));
                    out.event("terminated", json!({}));
                }
            }
            "stackTrace" if scenario == "breakpoints" => {
                let (file, line) = at.clone().unwrap_or((Value::Null, 1));
                out.answer(
                    &request,
                    json!({ "stackFrames": [{
                        "id": stops, "name": "main", "line": line, "column": 1,
                        "source": { "path": file },
                    }], "totalFrames": 1 }),
                );
            }
            "configurationDone" => {
                out.answer(&request, json!({}));
                if let Some(launch) = launch.take() {
                    out.answer(&launch, json!({}));
                }
                if scenario != "running" {
                    stops += 1;
                    out.stopped("breakpoint");
                }
            }
            "stackTrace" => match scenario {
                "hang-stack" => {}
                // The first is held until the second came.
                "stale" if stops == 1 => held = Some(request),
                "stale" => {
                    out.answer(&request, stack(stops));
                    if let Some(first) = held.take() {
                        out.answer(&first, stack(1));
                    }
                }
                _ => out.answer(&request, stack(stops)),
            },
            "scopes" => {
                let frame = request["arguments"]["frameId"].as_i64().unwrap_or(0);
                if scenario == "empty-locals" {
                    let scope = |name: &str, add: i64, expensive: bool| json!({ "name": name, "variablesReference": frame * 10 + add, "expensive": expensive });
                    out.answer(
                        &request,
                        json!({ "scopes": [scope("Locals", 1, false), scope("Registers", 2, true), scope("Globals", 0, false)] }),
                    );
                    continue;
                }
                out.answer(
                    &request,
                    json!({ "scopes": [{ "name": "Locals", "variablesReference": frame * 10, "expensive": false }] }),
                );
            }
            "variables" => {
                let reference = request["arguments"]["variablesReference"]
                    .as_i64()
                    .unwrap_or(0);
                if reference % 10 == 1 {
                    out.answer(&request, json!({ "variables": [] }));
                    continue;
                }
                out.answer(
                    &request,
                    json!({ "variables": [{ "name": "where", "value": format!("stop{}", reference / 10), "variablesReference": 0 }] }),
                );
            }
            "threads" => out.answer(
                &request,
                json!({ "threads": [{ "id": THREAD, "name": "main" }] }),
            ),
            "pause" => {
                let thread = request["arguments"]["threadId"].as_i64().unwrap_or(0);
                if thread == THREAD {
                    out.answer(&request, json!({}));
                    stops += 1;
                    out.stopped("pause");
                } else {
                    out.refuse(&request, &format!("unknown thread {thread}"));
                }
            }
            "next" | "stepIn" | "stepOut" => {
                out.answer(&request, json!({}));
                stops += 1;
                out.stopped("step");
            }
            "continue" => {
                out.answer(&request, json!({ "allThreadsContinued": true }));
            }
            "disconnect" => {
                out.answer(&request, json!({}));
                return;
            }
            _ => out.answer(&request, json!({})),
        }
    }
}
