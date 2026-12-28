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
//!   lines, then the program ends; of what is evaluated there, `yes` and
//!   `no` are true and false, a text is itself, and the rest is refused;
//! - `empty-locals`: stops at once, outside of the functions: `Locals` is
//!   empty, the variables are in `Globals`;
//! - `gdb`: as GDB 16 and later, which start the program at
//!   `configurationDone` and refuse it before `launch`; `gdb-14` starts it
//!   there too, and says nothing when `launch` did not come;
//! - `gdb-runs`: as GDB 15, which starts the program at `launch`: the
//!   end of the configuration sent after it is never answered, nor anything
//!   else then; while the program runs, it hears only `pause`;
//!   `gdb-runs-late` answers `launch` only once it refused something;
//! - `lldb-runs`: as LLDB: asked while the program runs to stop at the
//!   errors, it locks itself and answers nothing more;
//! - `refuse-configuration`: refuses the end of the configuration, having
//!   answered `launch`; `refuse-alone` never answers it; `refuse-both`, as
//!   LLDB, refuses it just after, with the reason;
//! - `no-configured`: the program runs, but `configurationDone` is never
//!   answered;
//! - `crash…`: writes the arguments of the program and the filters asked,
//!   then stops on an error: `crash` names it, and catches some before,
//!   `crash-written` has the program write it in pieces, `crash-info` tells
//!   it only when asked, `crash-signal` as GDB does, by a number to ask;
//!   `crash-no-stack` names nothing, no thread, and has no call stack;
//!   `crash-names-a-signal` has the name of one in its message;
//!   `crash-no-filters` cannot be asked to stop at the errors;
//! - `crash-go…`: a panic of Go as Delve tells it, with little to say of it:
//!   `crash-go` is one of a test, caught and thrown again, `crash-go-long`
//!   comes from a Go that Delve knows less, and is cut; `crash-go-asleep` is
//!   not in a thread, and only the first one has a call stack;
//! - `go-too-old`: Delve refuses to launch what this Go made;
//! - `no-call`: leaves without a word, but one on its error output;
//!   `no-call-old` with what a Delve that cannot call as asked says;
//! - `held`: as GDB asked to hold a program that runs: it is stopped before
//!   the configuration is done, and stays so until `continue`; `held-late`
//!   says so after it. What `disconnect` asks is written in `let-go.txt`;
//! - `left-hanging`, `left-dead`: the program debugged runs, then the
//!   debugger hears nothing more, or is gone; the program writes the file
//!   named by its argument after a while.
//!
//! With `--client-addr=`, it is as Delve: it calls there, and speaks on that
//! connection.

#![allow(dead_code)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};

/// The argument that makes the test program an adapter.
pub const ARG: &str = "--fake-dap";

/// The thread of the program debugged.
pub const THREAD: i64 = 7;

/// The argument that makes the test program one that is debugged: it writes
/// the file named after it, once it ran for a while.
pub const DEBUGGED: &str = "--fake-debugged";

/// The argument that makes the test program one that runs, to be debugged: it
/// does nothing for a minute.
pub const RUNNING: &str = "--fake-running";

/// How long the program debugged runs before it writes.
pub const RUNS: std::time::Duration = std::time::Duration::from_secs(5);

/// Where to read the requests, and to write.
type Ends = (Box<dyn Read>, Box<dyn Write>);

#[cfg(unix)]
fn call(at: &str) -> std::io::Result<Ends> {
    let at = at.strip_prefix("unix:").unwrap_or(at);
    let stream = std::os::unix::net::UnixStream::connect(at)?;
    Ok((Box::new(stream.try_clone()?), Box::new(stream)))
}

#[cfg(not(unix))]
fn call(at: &str) -> std::io::Result<Ends> {
    let stream = std::net::TcpStream::connect(at)?;
    Ok((Box::new(stream.try_clone()?), Box::new(stream)))
}

/// Runs as an adapter when asked to, and then exits; otherwise returns.
pub fn serve_if_asked() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == RUNNING) {
        std::thread::sleep(std::time::Duration::from_secs(60));
        std::process::exit(0);
    }
    if let Some(at) = args.iter().position(|a| a == DEBUGGED) {
        std::thread::sleep(RUNS);
        std::fs::write(&args[at + 1], "still runs").unwrap();
        std::process::exit(0);
    }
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
    if scenario == "no-call" {
        eprintln!("this debugger does not start");
        std::process::exit(1);
    }
    if scenario == "no-call-old" {
        eprintln!("Failed to connect to the DAP client: dial tcp: lookup tcp//tmp/d: unknown port");
        std::process::exit(1);
    }
    let called = args.iter().find_map(|a| a.strip_prefix("--client-addr="));
    let ends: Ends = match called {
        Some(at) => call(at).unwrap(),
        None => (Box::new(std::io::stdin()), Box::new(std::io::stdout())),
    };
    serve(&scenario, ends);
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
    to: Box<dyn Write>,
}

impl Out {
    fn send(&mut self, mut message: Value) {
        self.seq += 1;
        message["seq"] = json!(self.seq);
        let body = message.to_string();
        let _ = write!(self.to, "Content-Length: {}\r\n\r\n{body}", body.len());
        let _ = self.to.flush();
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
    let folder = std::env::current_dir().unwrap();
    let go = folder.join("main.go");
    let file = if go.is_file() {
        go
    } else {
        folder.join("main.c")
    };
    json!({ "stackFrames": [{
        "id": n, "name": format!("main#{n}"), "line": 2 + 2 * n, "column": 1,
        "source": { "path": file },
    }], "totalFrames": 1 })
}

fn serve(scenario: &str, (from, to): Ends) {
    let mut input = BufReader::new(from);
    let mut out = Out { seq: 0, to };
    let mut stops = 0;
    let mut configured = false;
    let mut held: Option<Value> = None;
    // "gdb", "gdb-14": the launch asked, answered once the configuration is done.
    let mut launch: Option<Value> = None;
    // The breakpoints set (file, line), and the one stopped at.
    let mut placed_at: Vec<(Value, i64)> = Vec::new();
    let mut at: Option<(Value, i64)> = None;
    // "gdb-runs", "gdb-runs-late", "lldb-runs": the program was started, and
    // runs.
    let (mut started, mut runs) = (false, false);
    let running = matches!(scenario, "gdb-runs" | "gdb-runs-late" | "lldb-runs");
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
        if running {
            match command.as_str() {
                "configurationDone" if started => loop {
                    // Until VYRON gives up: it closes the pipe, or kills.
                    if read(&mut input).is_none() {
                        return;
                    }
                },
                "configurationDone" if scenario == "lldb-runs" => {
                    runs = true;
                    out.answer(&request, json!({}));
                    out.event("thread", json!({ "reason": "started", "threadId": THREAD }));
                    continue;
                }
                "launch" if scenario != "lldb-runs" => {
                    (started, runs) = (true, true);
                    if scenario == "gdb-runs-late" {
                        // Known later: the program runs already.
                        launch = Some(request.clone());
                    } else {
                        out.answer(&request, json!({}));
                    }
                    out.event("thread", json!({ "reason": "started", "threadId": THREAD }));
                    continue;
                }
                "pause" => {
                    out.answer(&request, json!({}));
                    out.stopped("pause");
                    runs = false;
                    continue;
                }
                "continue" => {
                    let line = "goes on\n";
                    out.event("output", json!({ "category": "stdout", "output": line }));
                    runs = true;
                }
                "setExceptionBreakpoints" | "setBreakpoints" => {
                    let asked = &request["arguments"];
                    let line = if runs {
                        "asked while it runs\n".to_owned()
                    } else if command == "setBreakpoints" {
                        format!("breakpoints {}\n", asked["breakpoints"])
                    } else {
                        format!("filters {}\n", asked["filters"])
                    };
                    out.event("output", json!({ "category": "stdout", "output": line }));
                    // LLDB can lock itself then, and hears nothing more.
                    if runs && scenario == "lldb-runs" && command == "setExceptionBreakpoints" {
                        while read(&mut input).is_some() {}
                        return;
                    }
                }
                _ => {}
            }
            if runs
                && scenario != "lldb-runs"
                && !matches!(command.as_str(), "continue" | "disconnect")
            {
                out.refuse(&request, "notStopped");
                if let Some(asked) = launch.take() {
                    out.answer(&asked, json!({}));
                }
                continue;
            }
        }
        match command.as_str() {
            "initialize" => {
                let mut able = json!({ "supportsConfigurationDoneRequest": true });
                able["supportsCancelRequest"] = json!(matches!(
                    scenario,
                    "gdb" | "gdb-runs" | "gdb-runs-late"
                ));
                if running {
                    able["exceptionBreakpointFilters"] =
                        json!([{ "filter": "throw", "label": "C++ exceptions, when thrown" }]);
                }
                if scenario.starts_with("crash") && scenario != "crash-no-filters" {
                    able["exceptionBreakpointFilters"] = json!([
                        { "filter": "raised", "label": "Raised", "default": false },
                        { "filter": "uncaught", "label": "Uncaught", "default": true },
                    ]);
                }
                able["supportsExceptionInfoRequest"] = json!(scenario == "crash-info");
                out.answer(&request, able);
                out.event("initialized", json!({}));
            }
            "launch" if matches!(scenario, "hang-launch" | "refuse-alone") => {}
            "launch" if scenario == "refuse-both" => launch = Some(request),
            "launch" if scenario == "go-too-old" => out.refuse(
                &request,
                "Failed to launch: Go version go1.24.7 is too old for this version of Delve \
                 (minimum supported version 1.26, suppress this error with \
                 --check-go-version=false)",
            ),
            "launch" if scenario.starts_with("left-") => {
                let mut debugged = std::process::Command::new(std::env::current_exe().unwrap())
                    .arg(DEBUGGED)
                    .arg(request["arguments"]["program"].as_str().unwrap())
                    .spawn()
                    .unwrap();
                out.event("process", json!({ "systemProcessId": debugged.id() }));
                if scenario == "left-dead" {
                    std::process::exit(3);
                }
                // Hears nothing more, for as long as it runs.
                let _ = debugged.wait();
            }
            "evaluate" if scenario.starts_with("crash-go") => {
                let asked = request["arguments"]["expression"].as_str().unwrap_or("");
                let answer = match (scenario, asked) {
                    ("crash-go", "(*msgs).link.repanicked") => "true",
                    ("crash-go", "(*msgs).link.arg.(data)") => "\"no price for the tea\"",
                    ("crash-go-long", "(*msgs).arg.(data)") => "\"no price at all\"",
                    _ => {
                        out.refuse(&request, "Unable to evaluate expression");
                        continue;
                    }
                };
                out.answer(&request, json!({ "result": answer }));
            }
            "stackTrace"
                if scenario == "crash-go-asleep" && request["arguments"]["threadId"] != 1 =>
            {
                out.refuse(&request, "Unable to produce stack trace");
            }
            "launch" if scenario.starts_with("crash") => {
                out.answer(&request, json!({}));
                for arg in request["arguments"]["args"].as_array().into_iter().flatten() {
                    let line = format!("[{}]\n", arg.as_str().unwrap_or("?"));
                    out.event("output", json!({ "category": "stdout", "output": line }));
                }
            }
            "setExceptionBreakpoints" if scenario == "crash-no-filters" => {
                let line = "filters asked of a debugger that has none\n";
                out.event("output", json!({ "category": "stdout", "output": line }));
                out.refuse(&request, "setExceptionBreakpoints is unknown");
            }
            "setExceptionBreakpoints" if scenario.starts_with("crash") => {
                let line = format!("filters {}\n", request["arguments"]["filters"]);
                out.event("output", json!({ "category": "stdout", "output": line }));
                out.answer(&request, json!({}));
            }
            "exceptionInfo" => out.answer(
                &request,
                json!({ "exceptionId": "KeyError", "description": "'total'", "breakMode": "unhandled" }),
            ),
            "evaluate" if scenario == "crash-signal" => {
                out.answer(&request, json!({ "result": "11", "variablesReference": 0 }));
            }
            "configurationDone" if scenario.starts_with("crash") => {
                out.answer(&request, json!({}));
                stops += 1;
                let mut stopped = json!({ "reason": "exception", "threadId": THREAD });
                match scenario {
                    "crash" | "crash-no-filters" => {
                        stopped["text"] = json!("ValueError");
                        stopped["description"] = json!("no price for 'Nora Petit'");
                    }
                    "crash-names-a-signal" => {
                        stopped["text"] = json!("CalledProcessError");
                        stopped["description"] =
                            json!("'./shop' died with <Signals.SIGINT: 2>.");
                    }
                    "crash-signal" => stopped["reason"] = json!("signal"),
                    "crash-no-stack" => stopped = json!({ "reason": "exception" }),
                    "crash-go" => stopped["description"] = json!("panic"),
                    "crash-go-long" => {
                        stopped["description"] = json!("panic");
                        stopped["text"] = json!("\"no price a...");
                    }
                    "crash-go-asleep" => {
                        let line = "Type 'dlv help' for list of commands.\n";
                        out.event("output", json!({ "category": "console", "output": line }));
                        stopped = json!({ "reason": "exception", "description": "fatal error",
                            "text": "\"all goroutines are asleep - deadlock!\"" });
                    }
                    "crash-written" => {
                        stopped["description"] = json!("signal SIGABRT");
                        for piece in [
                            "terminate called after throwing an instance of 'std::out_of",
                            "_range'\r\n",
                        ] {
                            let body = json!({ "category": "stdout", "output": piece });
                            out.event("output", body);
                        }
                    }
                    _ => {}
                }
                out.event("stopped", stopped);
                if scenario == "crash-written" {
                    // What it wrote last comes after the stop, as with GDB.
                    let line = "  what():  no such shelf\r\n";
                    out.event("output", json!({ "category": "stdout", "output": line }));
                }
            }
            "stackTrace" if scenario == "crash-no-stack" => {
                out.answer(&request, json!({ "stackFrames": [], "totalFrames": 0 }));
            }
            // The program starts once the configuration is done, and that
            // comes after `launch`.
            "launch" if matches!(scenario, "gdb" | "gdb-14") => launch = Some(request),
            "configurationDone" if scenario == "gdb-14" && launch.is_none() => {
                out.answer(&request, json!({}));
            }
            "configurationDone" if scenario == "gdb" && launch.is_none() => {
                out.refuse(&request, "launch or attach not specified");
            }
            "configurationDone" if scenario == "no-configured" => {
                out.event(
                    "thread",
                    json!({ "reason": "started", "threadId": THREAD }),
                );
            }
            "configurationDone" if scenario == "refuse-both" => {
                out.refuse(&request, "resume request failed - process already running");
                if let Some(asked) = launch.take() {
                    out.refuse(&asked, "could not find 'lldb-server-22.1.8'");
                }
            }
            "configurationDone" if matches!(scenario, "refuse-configuration" | "refuse-alone") => {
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
            "evaluate" if scenario == "breakpoints" => {
                let asked = request["arguments"]["expression"].as_str().unwrap_or("");
                let answer = match asked {
                    "yes" => "true",
                    "no" => "False",
                    text if text.starts_with('"') => text,
                    _ => {
                        out.refuse(&request, &format!("no name {asked}"));
                        continue;
                    }
                };
                out.answer(&request, json!({ "result": answer }));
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
            "attach" if scenario == "held" => {
                out.answer(&request, json!({}));
                out.stopped("attach");
            }
            "configurationDone" if scenario == "held" => {
                out.answer(&request, json!({}));
                configured = true;
            }
            "configurationDone" if scenario == "held-late" => {
                out.answer(&request, json!({}));
                configured = true;
                out.stopped("attach");
            }
            "continue" if scenario.starts_with("held") && configured => {
                out.answer(&request, json!({ "allThreadsContinued": true }));
                stops += 1;
                out.stopped("breakpoint");
            }
            "disconnect" if scenario.starts_with("held") => {
                out.answer(&request, json!({}));
                let _ = std::fs::write("let-go.txt", request["arguments"].to_string());
                return;
            }
            "configurationDone" => {
                out.answer(&request, json!({}));
                if let Some(launch) = launch.take() {
                    out.answer(&launch, json!({}));
                }
                if !matches!(scenario, "running" | "gdb-runs" | "gdb-runs-late") {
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
