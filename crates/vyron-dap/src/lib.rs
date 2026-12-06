//! The debugger of VYRON.
//!
//! The Debug Adapter Protocol (DAP) lets one editor drive the debugger of
//! every language: lldb-dap or gdb for Rust, C and C++, debugpy for Python,
//! Delve for Go. A [`Session`] starts an adapter, writes to it and reads
//! from it on threads of their own, and hands what came to the interface,
//! which asks again each frame. [`adapters`] knows which adapter goes with
//! which language, how to start it, and how to build the program to debug.
//!
//! The messages are framed as those of the language servers: a
//! `Content-Length` header, then JSON.

pub mod adapters;

pub use serde_json::{Value, json};

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use vyron_lsp::{frame, read_message};

/// What came from an adapter.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// The answer to a request of VYRON.
    Response {
        /// The number of the request.
        request_seq: i64,
        /// What was asked.
        command: String,
        /// The body of the answer, or why it failed.
        result: Result<Value, String>,
    },
    /// Something the adapter tells: stopped, output, terminated…
    Event {
        /// What.
        event: String,
        /// Its details.
        body: Value,
    },
    /// Something the adapter asks of VYRON.
    Request {
        /// Its number, to answer.
        seq: i64,
        /// What.
        command: String,
        /// Its details.
        arguments: Value,
    },
    /// The adapter stopped; the last lines it wrote on its error output.
    Closed(String),
}

/// What a message of an adapter is.
pub fn classify(v: &Value) -> Option<Incoming> {
    let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    match v.get("type").and_then(Value::as_str)? {
        "response" => {
            let success = v.get("success").and_then(Value::as_bool).unwrap_or(false);
            let body = v.get("body").cloned().unwrap_or(Value::Null);
            let result = if success {
                Ok(body)
            } else {
                // The adapter's own words when it has them.
                let detail = body
                    .get("error")
                    .and_then(|e| e.get("format"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                Err(detail
                    .or_else(|| text("message"))
                    .unwrap_or_else(|| "failed".to_owned()))
            };
            Some(Incoming::Response {
                request_seq: v.get("request_seq")?.as_i64()?,
                command: text("command").unwrap_or_default(),
                result,
            })
        }
        "event" => Some(Incoming::Event {
            event: text("event")?,
            body: v.get("body").cloned().unwrap_or(Value::Null),
        }),
        "request" => Some(Incoming::Request {
            seq: v.get("seq")?.as_i64()?,
            command: text("command")?,
            arguments: v.get("arguments").cloned().unwrap_or(Value::Null),
        }),
        _ => None,
    }
}

/// An adapter running.
pub struct Session {
    child: Option<Child>,
    writer: Sender<Vec<u8>>,
    incoming: Receiver<Incoming>,
    next_seq: i64,
}

impl Session {
    /// Starts an adapter in `cwd`. `wake` is called, from another thread,
    /// when something came.
    pub fn start(
        program: &Path,
        args: &[String],
        cwd: &Path,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Session> {
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // No console window.
        }
        let mut child = command.spawn()?;
        let stdin = child.stdin.take().expect("piped");
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);

        let (writer, to_write) = channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("vyron-dap-write".into())
            .spawn(move || {
                let mut stdin = stdin;
                for bytes in to_write {
                    if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                        break;
                    }
                }
            })?;

        let errors = Arc::new(Mutex::new(VecDeque::<String>::new()));
        let kept = errors.clone();
        std::thread::Builder::new()
            .name("vyron-dap-stderr".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Ok(mut e) = kept.lock() {
                        e.push_back(line);
                        if e.len() > 40 {
                            e.pop_front();
                        }
                    }
                }
            })?;

        let (sender, incoming) = channel();
        let woken = wake.clone();
        std::thread::Builder::new()
            .name("vyron-dap-read".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Some(message) = read_message(&mut reader) {
                    if let Some(m) = classify(&message) {
                        if sender.send(m).is_err() {
                            return;
                        }
                        woken();
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
                let last = errors
                    .lock()
                    .map(|e| e.iter().cloned().collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                let _ = sender.send(Incoming::Closed(last));
                woken();
            })?;

        Ok(Session {
            child: Some(child),
            writer,
            incoming,
            next_seq: 1,
        })
    }

    /// Asks something; the answer comes with this number.
    pub fn request(&mut self, command: &str, arguments: Value) -> i64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        let message = json!({
            "seq": seq, "type": "request", "command": command, "arguments": arguments,
        });
        let _ = self.writer.send(frame(&message));
        seq
    }

    /// Answers a request of the adapter.
    pub fn respond(&mut self, request_seq: i64, command: &str, success: bool, body: Value) {
        let seq = self.next_seq;
        self.next_seq += 1;
        let message = json!({
            "seq": seq, "type": "response", "request_seq": request_seq,
            "command": command, "success": success, "body": body,
        });
        let _ = self.writer.send(frame(&message));
    }

    /// What came since the last time.
    pub fn poll(&self) -> Vec<Incoming> {
        self.incoming.try_iter().collect()
    }

    /// Waits for what comes next, at most `timeout` (tests, scripts).
    pub fn wait(&self, timeout: std::time::Duration) -> Option<Incoming> {
        self.incoming.recv_timeout(timeout).ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Politely, then firmly: the program debugged goes with it.
        self.request("disconnect", json!({ "terminateDebuggee": true }));
        let Some(mut child) = self.child.take() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("vyron-dap-stop".into())
            .spawn(move || {
                for _ in 0..40 {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_of_an_adapter() {
        let ok = json!({
            "seq": 3, "type": "response", "request_seq": 1, "command": "initialize",
            "success": true, "body": { "supportsConfigurationDoneRequest": true },
        });
        assert_eq!(
            classify(&ok),
            Some(Incoming::Response {
                request_seq: 1,
                command: "initialize".into(),
                result: Ok(json!({ "supportsConfigurationDoneRequest": true })),
            })
        );
        let failed = json!({
            "seq": 4, "type": "response", "request_seq": 2, "command": "launch",
            "success": false, "message": "launch failed",
            "body": { "error": { "id": 1, "format": "no such file: ./a.out" } },
        });
        assert_eq!(
            classify(&failed),
            Some(Incoming::Response {
                request_seq: 2,
                command: "launch".into(),
                result: Err("no such file: ./a.out".into()),
            })
        );
        let bare = json!({
            "seq": 5, "type": "response", "request_seq": 3, "command": "next",
            "success": false, "message": "not stopped",
        });
        assert!(matches!(
            classify(&bare),
            Some(Incoming::Response { result: Err(e), .. }) if e == "not stopped"
        ));
        let stopped = json!({
            "seq": 6, "type": "event", "event": "stopped",
            "body": { "reason": "breakpoint", "threadId": 1 },
        });
        assert!(matches!(
            classify(&stopped),
            Some(Incoming::Event { event, body }) if event == "stopped" && body["threadId"] == 1
        ));
        let reverse = json!({
            "seq": 7, "type": "request", "command": "runInTerminal", "arguments": {},
        });
        assert!(matches!(
            classify(&reverse),
            Some(Incoming::Request { seq: 7, .. })
        ));
        assert_eq!(classify(&json!({ "type": "other" })), None);
    }
}
