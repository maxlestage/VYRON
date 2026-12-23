//! The debugger of VYRON.
//!
//! The Debug Adapter Protocol (DAP) lets one editor drive the debugger of
//! every language: lldb-dap or gdb for Rust, C and C++, debugpy for Python,
//! `rythme dap` for Rythme. A [`Session`] starts an adapter, writes to it and reads
//! from it on threads of their own, and hands what came to the interface,
//! which asks again each frame. [`adapters`] knows which adapter goes with
//! which language, how to start it, and how to build the program to debug;
//! [`arguments`] cuts what the person types for that program, and
//! [`faults`] says which error it stopped on.
//!
//! The messages are framed as those of the language servers: a
//! `Content-Length` header, then JSON.

pub mod adapters;
pub mod arguments;
pub mod faults;

pub use serde_json::{Value, json};

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vyron_core::messages::{frame, read_message};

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
    /// A request of VYRON had no answer in time; a late answer is dropped.
    TimedOut {
        /// The number of the request.
        request_seq: i64,
        /// What was asked.
        command: String,
        /// How long VYRON waited.
        after: Duration,
    },
    /// The adapter stopped; the last lines it wrote on its error output.
    Closed(String),
}

/// How long an answer may take: a step, the call stack, a value.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// How long starting may take: the adapter, then the program, loads.
pub const START_TIMEOUT: Duration = Duration::from_secs(60);

/// How long `command` may take to be answered.
fn timeout_of(command: &str) -> Duration {
    match command {
        "initialize" | "launch" | "attach" | "configurationDone" => START_TIMEOUT,
        _ => TIMEOUT,
    }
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
    /// The requests waiting for their answer: what, and until when.
    waiting: HashMap<i64, (String, Instant, Duration)>,
    /// Every request waits this long, when set (tests).
    timeout: Option<Duration>,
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
            .current_dir(vyron_core::process::plain(cwd))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        vyron_core::process::no_window(&mut command);
        let mut child = command.spawn()?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            return Err(std::io::Error::other("its pipes could not be opened"));
        };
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
            waiting: HashMap::new(),
            timeout: None,
        })
    }

    /// Asks something; the answer comes with this number, or
    /// [`Incoming::TimedOut`] when it takes too long.
    pub fn request(&mut self, command: &str, arguments: Value) -> i64 {
        let within = self.timeout.unwrap_or_else(|| timeout_of(command));
        self.request_within(command, arguments, within)
    }

    /// Asks something, and waits at most `within` for the answer.
    pub fn request_within(&mut self, command: &str, arguments: Value, within: Duration) -> i64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        let message = json!({
            "seq": seq, "type": "request", "command": command, "arguments": arguments,
        });
        let _ = self.writer.send(frame(&message));
        self.waiting
            .insert(seq, (command.to_owned(), Instant::now() + within, within));
        seq
    }

    /// Every request waits `within` for its answer, whatever it asks.
    pub fn set_timeout(&mut self, within: Duration) {
        self.timeout = Some(within);
    }

    /// When the next request runs out of time, if one waits.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.waiting.values().map(|(_, at, _)| *at).min()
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

    /// What came since the last time, and the requests that ran out of
    /// time. An answer that comes after its request ran out is dropped.
    pub fn poll(&mut self) -> Vec<Incoming> {
        let came: Vec<Incoming> = self.incoming.try_iter().collect();
        let mut out: Vec<Incoming> = came.into_iter().filter_map(|m| self.keep(m)).collect();
        out.extend(self.expired());
        out
    }

    /// Waits for what comes next, at most `timeout` (tests, scripts).
    pub fn wait(&mut self, timeout: Duration) -> Option<Incoming> {
        let until = Instant::now() + timeout;
        loop {
            if let Some(late) = self.expired().into_iter().next() {
                return Some(late);
            }
            let now = Instant::now();
            if now >= until {
                return None;
            }
            let next = self.next_deadline().map_or(until, |d| d.min(until));
            match self
                .incoming
                .recv_timeout(next.saturating_duration_since(now))
            {
                Ok(m) => {
                    if let Some(m) = self.keep(m) {
                        return Some(m);
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// A message, unless it answers a request that no longer waits.
    fn keep(&mut self, m: Incoming) -> Option<Incoming> {
        match &m {
            Incoming::Response { request_seq, .. } => self.waiting.remove(request_seq).map(|_| m),
            _ => Some(m),
        }
    }

    /// The requests that ran out of time, which then no longer wait.
    fn expired(&mut self) -> Vec<Incoming> {
        let now = Instant::now();
        let mut late: Vec<i64> = self
            .waiting
            .iter()
            .filter(|(_, (_, at, _))| *at <= now)
            .map(|(seq, _)| *seq)
            .collect();
        late.sort_unstable();
        late.into_iter()
            .filter_map(|seq| {
                let (command, _, after) = self.waiting.remove(&seq)?;
                Some(Incoming::TimedOut {
                    request_seq: seq,
                    command,
                    after,
                })
            })
            .collect()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Politely, then firmly: the program debugged goes with it.
        let message = json!({
            "seq": self.next_seq, "type": "request", "command": "disconnect",
            "arguments": { "terminateDebuggee": true },
        });
        let _ = self.writer.send(frame(&message));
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
