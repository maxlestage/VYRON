//! Language servers in VYRON.
//!
//! The protocol of VS Code (LSP) lets one editor use the analysis of every
//! language: rust-analyzer for Rust, Pyright for Python, clangd for C and
//! C++, gopls for Go… A [`Client`] starts a server, writes to it and reads
//! from it on threads of their own, and hands what came to the interface,
//! which asks again each frame. [`servers`] knows which server goes with
//! which language and how to install it; [`proto`] writes and reads the
//! messages.

pub mod proto;
pub mod servers;

pub use serde_json::{Value, json};

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// What came from a server.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// The answer to a request of VYRON.
    Response {
        /// The number of the request.
        id: i64,
        /// The result, or the message of the error.
        result: Result<Value, String>,
    },
    /// Something the server tells.
    Notification {
        /// What.
        method: String,
        /// Its details.
        params: Value,
    },
    /// Something the server asks.
    Request {
        /// Its number, to answer.
        id: Value,
        /// What.
        method: String,
        /// Its details.
        params: Value,
    },
    /// The server stopped; the last lines it wrote on its error output.
    Closed(String),
}

/// One message, with its header.
pub fn frame(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// Reads one message; `None` at the end of the stream.
pub fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    loop {
        let mut length = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse::<usize>().ok();
            }
        }
        let Some(length) = length else {
            continue; // A header without a length: skipped.
        };
        let mut body = vec![0; length];
        reader.read_exact(&mut body).ok()?;
        match serde_json::from_slice(&body) {
            Ok(v) => return Some(v),
            Err(_) => continue,
        }
    }
}

fn classify(v: Value) -> Option<Incoming> {
    let method = v.get("method").and_then(Value::as_str).map(str::to_owned);
    let id = v.get("id").cloned().filter(|i| !i.is_null());
    match (method, id) {
        (Some(method), Some(id)) => Some(Incoming::Request {
            id,
            method,
            params: v.get("params").cloned().unwrap_or(Value::Null),
        }),
        (Some(method), None) => Some(Incoming::Notification {
            method,
            params: v.get("params").cloned().unwrap_or(Value::Null),
        }),
        (None, Some(id)) => {
            let id = id.as_i64()?;
            let result = match v.get("error") {
                Some(e) => Err(e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error")
                    .to_owned()),
                None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
            };
            Some(Incoming::Response { id, result })
        }
        (None, None) => None,
    }
}

/// A language server running.
pub struct Client {
    child: Option<Child>,
    writer: Sender<Vec<u8>>,
    incoming: Receiver<Incoming>,
    next_id: i64,
}

impl Client {
    /// Starts a server in `root`. `wake` is called, from another thread,
    /// when something came.
    pub fn start(
        program: &Path,
        args: &[&str],
        root: &Path,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Client> {
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(root)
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

        // Writing: a thread, so that a slow server never stops the window.
        let (writer, to_write) = channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("vyron-lsp-write".into())
            .spawn(move || {
                let mut stdin = stdin;
                for bytes in to_write {
                    if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                        break;
                    }
                }
            })?;

        // The error output: its last lines, to say why a server stopped.
        let errors = Arc::new(Mutex::new(VecDeque::<String>::new()));
        let kept = errors.clone();
        std::thread::Builder::new()
            .name("vyron-lsp-stderr".into())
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

        // Reading.
        let (sender, incoming) = channel();
        let woken = wake.clone();
        std::thread::Builder::new()
            .name("vyron-lsp-read".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Some(message) = read_message(&mut reader) {
                    if let Some(m) = classify(message) {
                        if sender.send(m).is_err() {
                            return;
                        }
                        woken();
                    }
                }
                // Let the error output be read to its end.
                std::thread::sleep(std::time::Duration::from_millis(100));
                let last = errors
                    .lock()
                    .map(|e| e.iter().cloned().collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                let _ = sender.send(Incoming::Closed(last));
                woken();
            })?;

        Ok(Client {
            child: Some(child),
            writer,
            incoming,
            next_id: 1,
        })
    }

    fn send(&self, message: Value) {
        let _ = self.writer.send(frame(&message));
    }

    /// Asks something; the answer comes with this number.
    pub fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    /// Tells something.
    pub fn notify(&self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Answers a request of the server.
    pub fn respond(&self, id: Value, result: Value) {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    /// Answers a request of the server with an error.
    pub fn respond_error(&self, id: Value, code: i64, message: &str) {
        self.send(json!({
            "jsonrpc": "2.0", "id": id,
            "error": { "code": code, "message": message },
        }));
    }

    /// Gives up a request.
    pub fn cancel(&self, id: i64) {
        self.notify("$/cancelRequest", json!({ "id": id }));
    }

    /// What came since the last time.
    pub fn poll(&self) -> Vec<Incoming> {
        self.incoming.try_iter().collect()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Politely, then firmly.
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": "shutdown", "params": null }));
        self.notify("exit", Value::Null);
        let Some(mut child) = self.child.take() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("vyron-lsp-stop".into())
            .spawn(move || {
                for _ in 0..20 {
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
    fn frames_go_and_come_back() {
        let a = json!({ "jsonrpc": "2.0", "id": 1, "result": { "é": [1, 2] } });
        let b = json!({ "jsonrpc": "2.0", "method": "window/logMessage", "params": { "message": "hi" } });
        let mut bytes = frame(&a);
        bytes.extend(b"Content-Type: application/vscode-jsonrpc\r\n");
        bytes.extend(frame(&b));
        let mut reader = std::io::Cursor::new(bytes);
        assert_eq!(read_message(&mut reader), Some(a.clone()));
        assert_eq!(read_message(&mut reader), Some(b.clone()));
        assert_eq!(read_message(&mut reader), None);
        assert_eq!(
            classify(a),
            Some(Incoming::Response {
                id: 1,
                result: Ok(json!({ "é": [1, 2] }))
            })
        );
        assert!(matches!(classify(b), Some(Incoming::Notification { .. })));
        let e = json!({ "id": 7, "error": { "code": -32601, "message": "no" } });
        assert_eq!(
            classify(e),
            Some(Incoming::Response {
                id: 7,
                result: Err("no".into())
            })
        );
        let r = json!({ "id": "x", "method": "workspace/configuration", "params": {} });
        assert!(matches!(classify(r), Some(Incoming::Request { .. })));
    }
}
