//! An external agent that follows a script, for the tests: the test program
//! runs itself as this agent (see `serve_if_asked`).
//!
//! It is the agent when it runs with `--fake-agent` and a folder, out of
//! the project. It reads what to do from `script.json` there, and writes
//! `starts.txt`, a line for every start, and `received.txt`, every message
//! it was sent; `places.txt` has, for every start, how much there was in the
//! folder it runs in, then that folder.
//!
//! The script answers `initialize`, `authenticate`, `new` and `mode` (`null`:
//! a usual answer; with `error`: an error; `late` is a step, or a list of
//! them, done just before `mode`, and `signing` before `authenticate`).
//! With `signed_out`, it opens no session until `authenticate` went well:
//! `signed.txt` then remembers it for its next starts, unless it `forgets`.
//! Then it does each step of `turn`:
//! - `{"tell": update}` tells something of the session;
//! - `{"ask": [params]}` asks for all these permissions, then waits for the
//!   answers; `then` is done once for each that is allowed;
//! - `{"request": method, "params": …}` asks for something else, and waits;
//! - `{"write": path, "text": …}`, `{"delete": path}`, where it runs;
//! - `{"variables": true}` writes the names of its variables to
//!   `variables.txt`;
//! - `{"start": true}` starts a program that writes to `beats.txt`;
//! - `{"flood": update}` tells the same without end, a number in the place
//!   of `$N`, and does not listen; `{"flood_answers": true}` answers what was
//!   never asked, without end;
//! - `{"heavy": update}` tells it with more in it than VYRON reads;
//! - `{"link": path, "to": …}` makes a link, in the place of another one;
//! - `{"read": path}` writes the text of a file where it runs to `read.txt`;
//! - `{"words": text}` writes this for a person, besides its messages;
//! - `{"server": [messages]}` starts the first server it was told of, gives it
//!   these messages, and writes each answer in `server.txt`;
//! - `{"until": file}` waits for this file to be in its folder;
//! - `{"hang": true}` reads nothing more, `{"exit": code}` crashes, with
//!   `words` as its last ones.
//!
//! `$COPY` in the script is the folder it runs in.

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The argument that makes the test program an agent.
pub const ARG: &str = "--fake-agent";
/// The argument that makes it a program an agent started.
const BEAT: &str = "--fake-beat";

/// Runs as an agent when asked to, and then exits; otherwise returns.
pub fn serve_if_asked() {
    let args: Vec<String> = std::env::args().collect();
    let after = |arg: &str| {
        let at = args.iter().position(|a| a == arg)?;
        args.get(at + 1).map(PathBuf::from)
    };
    if let Some(folder) = after(BEAT) {
        // It would go on for a minute.
        for _ in 0..3_000 {
            note(&folder, "beats.txt", ".");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::process::exit(0);
    }
    if let Some(folder) = after(ARG) {
        let script = std::fs::read_to_string(folder.join("script.json")).unwrap();
        let here = std::env::current_dir().unwrap();
        let holds = std::fs::read_dir(&here).unwrap().count();
        let place = format!("{holds} {}", here.display());
        note(&folder, "places.txt", &place);
        // In a text of JSON, where a path of Windows is written otherwise.
        let here = json!(here.to_str().unwrap()).to_string();
        let script = script.replace("$COPY", here.trim_matches('"'));
        let script = serde_json::from_str(&script).unwrap();
        note(&folder, "starts.txt", "started");
        let mut agent = Agent {
            folder,
            script,
            asked: 0,
            cancelled: false,
            signed: false,
            servers: Value::Null,
        };
        agent.serve();
        std::process::exit(0);
    }
}

fn note(folder: &Path, file: &str, line: &str) {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join(file));
    writeln!(file.unwrap(), "{line}").unwrap();
}

fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    let line = format!("{message}\n");
    if out
        .write_all(line.as_bytes())
        .and_then(|_| out.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}

/// Writes lines for a minute, much longer than a test: whoever reads them
/// stops it before.
fn flood(line: impl Fn(u64) -> String) {
    let start = std::time::Instant::now();
    let mut out = std::io::stdout().lock();
    for n in 0.. {
        if writeln!(out, "{}", line(n)).is_err() || start.elapsed() > Duration::from_secs(60) {
            std::process::exit(1);
        }
    }
}

struct Agent {
    folder: PathBuf,
    script: Value,
    asked: usize,
    cancelled: bool,
    /// Somebody signed in since it started.
    signed: bool,
    /// The servers it was told of.
    servers: Value,
}

impl Agent {
    /// The next message; its end once nobody writes to it any more.
    fn read(&mut self) -> Value {
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
            std::process::exit(0);
        }
        note(&self.folder, "received.txt", line.trim_end());
        let message: Value = serde_json::from_str(&line).unwrap();
        self.cancelled |= message["method"] == "session/cancel";
        message
    }

    fn serve(&mut self) {
        loop {
            let message = self.read();
            let usual = match message["method"].as_str() {
                Some("initialize") => ("initialize", json!({ "protocolVersion": 1 })),
                Some("authenticate") => {
                    self.steps("signing");
                    ("authenticate", json!({}))
                }
                Some("session/new") => {
                    self.servers = message["params"]["mcpServers"].clone();
                    (
                        "new",
                        json!({
                            "sessionId": "nora-1",
                            "modes": {
                                "currentModeId": "free",
                                "availableModes": [
                                    { "id": "free", "name": "Free" }, { "id": "ask", "name": "Ask first" },
                                ],
                            },
                        }),
                    )
                }
                Some("session/set_mode" | "session/set_config_option") => {
                    self.steps("late");
                    ("mode", json!({}))
                }
                Some("session/prompt") => {
                    for step in self.script["turn"].as_array().unwrap().clone() {
                        self.step(&step);
                    }
                    let reason = if self.cancelled {
                        "cancelled"
                    } else {
                        "end_turn"
                    };
                    ("prompt", json!({ "stopReason": reason }))
                }
                _ => continue,
            };
            let mut answer = json!({ "jsonrpc": "2.0", "id": message["id"] });
            let given = &self.script[usual.0];
            let is = |name: &str| self.script[name] == true;
            let remembered = self.folder.join("signed.txt");
            if usual.0 == "authenticate" && !given["error"].is_object() {
                self.signed = true;
                if !is("forgets") {
                    std::fs::write(&remembered, "").unwrap();
                }
            }
            if usual.0 == "new" && is("signed_out") && !self.signed && !remembered.exists() {
                answer["error"] = json!({ "code": -32000, "message": "Authentication required" });
            } else if given["error"].is_object() {
                answer["error"] = given["error"].clone();
            } else if given.is_null() {
                answer["result"] = usual.1;
            } else {
                answer["result"] = given.clone();
            }
            send(&answer);
        }
    }

    /// Does what this part of the script says: a step, a list of them, or
    /// nothing.
    fn steps(&mut self, part: &str) {
        let steps = match self.script[part].clone() {
            Value::Null => Vec::new(),
            Value::Array(steps) => steps,
            step => vec![step],
        };
        for step in &steps {
            self.step(step);
        }
    }

    fn step(&mut self, step: &Value) {
        if self.cancelled {
            return;
        }
        let path = |name: &str| step[name].as_str().map(PathBuf::from);
        if !step["tell"].is_null() {
            let params = json!({ "sessionId": "nora-1", "update": step["tell"] });
            send(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": params }));
        } else if let Some(all) = step["ask"].as_array() {
            let method = "session/request_permission";
            let mut waiting: Vec<Value> = all.iter().map(|p| self.ask(method, p)).collect();
            while !waiting.is_empty() {
                let answer = self.read();
                waiting.retain(|id| *id != answer["id"]);
                if answer["result"]["outcome"]["optionId"] == "once" {
                    for then in step["then"].as_array().into_iter().flatten() {
                        self.step(then);
                    }
                }
            }
        } else if let Some(method) = step["request"].as_str() {
            let id = self.ask(method, &step["params"]);
            while self.read()["id"] != id {}
        } else if let Some(path) = path("write") {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder).unwrap();
            }
            std::fs::write(path, step["text"].as_str().unwrap()).unwrap();
        } else if let Some(path) = path("read") {
            let text = std::fs::read_to_string(path).unwrap();
            note(&self.folder, "read.txt", &text);
        } else if let Some(path) = path("delete") {
            std::fs::remove_file(path).unwrap();
        } else if step["start"] == true {
            self.start_another();
        } else if step["variables"] == true {
            for (name, _) in std::env::vars_os() {
                note(&self.folder, "variables.txt", &name.to_string_lossy());
            }
        } else if !step["flood"].is_null() {
            let params = json!({ "sessionId": "nora-1", "update": step["flood"] });
            let text = json!({ "jsonrpc": "2.0", "method": "session/update", "params": params });
            let text = text.to_string();
            flood(|n| text.replace("$N", &n.to_string()));
        } else if step["flood_answers"] == true {
            flood(|n| json!({ "jsonrpc": "2.0", "id": n + 1_000, "result": {} }).to_string());
        } else if !step["heavy"].is_null() {
            let mut params = json!({ "sessionId": "nora-1", "update": step["heavy"] });
            params["update"]["rawOutput"] = json!(vec![0; 250_000]);
            send(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": params }));
        } else if let Some(path) = path("link") {
            let _ = std::fs::remove_file(&path);
            #[cfg(unix)]
            std::os::unix::fs::symlink(step["to"].as_str().unwrap(), path).unwrap();
        } else if step["hang"] == true {
            std::thread::sleep(Duration::from_secs(60));
        } else if let Some(code) = step["exit"].as_i64() {
            let words = step["words"].as_str();
            eprintln!("panic: {}", words.unwrap_or("Nora was not found"));
            std::process::exit(code as i32);
        } else if let Some(words) = step["words"].as_str() {
            eprintln!("{words}");
        } else if let Some(messages) = step["server"].as_array() {
            self.ask_server(messages);
        } else if let Some(file) = step["until"].as_str() {
            // For a minute, much longer than a test.
            for _ in 0..6_000 {
                if self.folder.join(file).exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        } else {
            panic!("{step}");
        }
    }

    /// Asks something; gives the name of the request.
    fn ask(&mut self, method: &str, params: &Value) -> Value {
        self.asked += 1;
        let id = json!(format!("ask-{}", self.asked));
        send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    /// Starts its first server, and asks it these things, one after the
    /// other.
    fn ask_server(&self, messages: &[Value]) {
        let server = &self.servers[0];
        let args = server["args"].as_array().unwrap().iter();
        let mut started = std::process::Command::new(server["command"].as_str().unwrap())
            .args(args.map(|a| a.as_str().unwrap()))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut to = started.stdin.take().unwrap();
        let mut from = std::io::BufReader::new(started.stdout.take().unwrap());
        for message in messages {
            writeln!(to, "{message}").unwrap();
            if !message["id"].is_null() {
                let mut line = String::new();
                from.read_line(&mut line).unwrap();
                note(&self.folder, "server.txt", line.trim_end());
            }
        }
        // It leaves once nobody asks it anything.
        drop(to);
        let status = started.wait().unwrap();
        note(
            &self.folder,
            "server.txt",
            &json!(status.success()).to_string(),
        );
    }

    /// Starts a program that outlives it: nobody waits for it.
    #[allow(clippy::zombie_processes)]
    fn start_another(&self) {
        let me = std::env::current_exe().unwrap();
        let mut command = std::process::Command::new(me);
        command.arg(BEAT).arg(&self.folder);
        // Windows keeps the folder a program runs in: not the copy.
        command.current_dir(&self.folder);
        command.stdin(std::process::Stdio::null()).spawn().unwrap();
        while !self.folder.join("beats.txt").exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
