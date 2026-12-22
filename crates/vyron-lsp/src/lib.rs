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

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The largest message read: a longer one is skipped, unread.
pub const MAX_MESSAGE: usize = 128 << 20;
/// Past this length, a server is taken as broken: it is stopped.
const BROKEN_LENGTH: usize = 1 << 30;
/// The longest line of a header, and the most lines in a header.
const MAX_HEADER_LINE: u64 = 4096;
const MAX_HEADER_LINES: usize = 32;
/// How the error of a request that ran out of time begins.
pub const TIMED_OUT: &str = "no answer within";
/// How long a server has to answer a request.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// How long a server has to answer `initialize`: it may read the project.
pub const INIT_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a notification of the server may wait for the window to look
/// at it. A server busy indexing tells its progress hundreds of times a
/// second: woken for each, the window would draw as many frames.
pub const NOTICE_DELAY: Duration = Duration::from_millis(100);
/// How much less a server counts for the system than VYRON (`nice`, from 0
/// to 19): one indexing a whole project, and the builds it starts, leave
/// the processor to the window first.
pub const NICENESS: i32 = 10;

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

/// Writes a message with its header, without making it a text first: its
/// length is counted, then it is written as it is turned into JSON. A
/// message that carries a big file is never held twice in memory.
pub fn write_frame(out: &mut impl Write, message: &Value) -> std::io::Result<()> {
    /// Counts the bytes written to it, and keeps none.
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, message).map_err(std::io::Error::other)?;
    let mut out = std::io::BufWriter::new(out);
    write!(out, "Content-Length: {}\r\n\r\n", count.0)?;
    serde_json::to_writer(&mut out, message).map_err(std::io::Error::other)?;
    out.flush()
}

/// What was read from a stream of messages.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// A message.
    Message(Value),
    /// A body that is not JSON; the number of the request it answers, when
    /// it can be read in it.
    Invalid(Option<i64>),
    /// A message longer than [`MAX_MESSAGE`], skipped without being kept.
    TooLong(usize),
    /// The end of the stream, or a stream that is not the protocol any
    /// more (a header line too long, a length past a gigabyte).
    End,
}

/// Reads one header line, at most [`MAX_HEADER_LINE`] bytes; `None` at the
/// end of the stream or for a line too long.
fn header_line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take(MAX_HEADER_LINE)
        .read_until(b'\n', &mut line)
        .ok()?;
    if read == 0 || !line.ends_with(b"\n") {
        return None;
    }
    Some(String::from_utf8_lossy(&line).trim_end().to_owned())
}

/// The number of the request a broken body answers: the digits after
/// `"id":`, if any.
fn id_in(body: &[u8]) -> Option<i64> {
    let text = String::from_utf8_lossy(&body[..body.len().min(4096)]);
    let at = text.find("\"id\"")? + 4;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

/// Reads one frame: a message, a broken one, or the end. The memory used
/// is bounded, whatever comes.
pub fn read_frame(reader: &mut impl BufRead) -> Frame {
    loop {
        let mut length = None;
        let mut lines = 0;
        loop {
            let Some(line) = header_line(reader) else {
                return Frame::End;
            };
            if line.is_empty() {
                break;
            }
            lines += 1;
            if lines > MAX_HEADER_LINES {
                return Frame::End;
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
        if length > BROKEN_LENGTH {
            return Frame::End;
        }
        if length > MAX_MESSAGE {
            let skipped = std::io::copy(
                &mut reader.by_ref().take(length as u64),
                &mut std::io::sink(),
            );
            return match skipped {
                Ok(n) if n == length as u64 => Frame::TooLong(length),
                _ => Frame::End,
            };
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return Frame::End;
        }
        return match serde_json::from_slice(&body) {
            Ok(v) => Frame::Message(v),
            Err(_) => Frame::Invalid(id_in(&body)),
        };
    }
}

/// Reads one message; `None` at the end of the stream. Broken messages and
/// messages too long are skipped.
pub fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    loop {
        match read_frame(reader) {
            Frame::Message(v) => return Some(v),
            Frame::Invalid(_) | Frame::TooLong(_) => continue,
            Frame::End => return None,
        }
    }
}

/// Sorts a message out. Its parts are moved, not copied: an answer can
/// weigh hundreds of megabytes on a big file.
fn classify(v: Value) -> Option<Incoming> {
    let Value::Object(mut v) = v else {
        return None;
    };
    let method = v.get("method").and_then(Value::as_str).map(str::to_owned);
    let id = v.remove("id").filter(|i| !i.is_null());
    match (method, id) {
        (Some(method), Some(id)) => Some(Incoming::Request {
            id,
            method,
            params: v.remove("params").unwrap_or(Value::Null),
        }),
        (Some(method), None) => Some(Incoming::Notification {
            method,
            params: v.remove("params").unwrap_or(Value::Null),
        }),
        (None, Some(id)) => {
            let id = id.as_i64()?;
            let result = match v.get("error") {
                Some(e) => Err(e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error")
                    .to_owned()),
                None => Ok(v.remove("result").unwrap_or(Value::Null)),
            };
            Some(Incoming::Response { id, result })
        }
        (None, None) => None,
    }
}

/// What goes to the server: bytes ready, or a message to build first, on
/// the thread that writes (a whole document is copied and turned into
/// JSON there, not on the thread of the window).
enum Out {
    Ready(Vec<u8>),
    Build(Box<dyn FnOnce() -> Value + Send>),
}

/// Whether the program of a server runs in a project: it says its version
/// there, rather than that it is missing. Waits for it, ten seconds at most.
pub fn starts(program: &Path, root: &Path) -> bool {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // No console window.
    }
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// A language server running.
pub struct Client {
    child: Option<Child>,
    writer: Sender<Out>,
    /// The messages given and not written yet.
    backlog: Arc<AtomicUsize>,
    incoming: Receiver<Incoming>,
    next_id: i64,
    /// The requests not answered yet: until when, and how long that was.
    waiting: HashMap<i64, (Instant, Duration)>,
    /// The server stopped: nothing more comes.
    closed: bool,
}

/// Lowers the priority of a server just started, before it is asked
/// anything: the threads it starts then, and the programs, inherit it. A
/// VYRON already lower keeps its level; nothing is said if it fails.
#[cfg(unix)]
fn lower_priority(child: &Child) {
    use rustix::process::{Pid, getpriority_process, setpriority_process};
    let pid = Some(Pid::from_child(child));
    let now = getpriority_process(pid).unwrap_or(0);
    if now < NICENESS {
        let _ = setpriority_process(pid, NICENESS);
    }
}

impl Client {
    /// Starts a server in `root`. `wake` is called, from another thread,
    /// when something came, with how long it may wait to be looked at:
    /// nothing for an answer or a request of the server, [`NOTICE_DELAY`]
    /// for a notification.
    pub fn start(
        program: &Path,
        args: &[&str],
        root: &Path,
        wake: impl Fn(Duration) + Send + Sync + 'static,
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
            // No console window, and below the normal priority.
            command.creation_flags(0x0800_0000 | 0x0000_4000);
        }
        let mut child = command.spawn()?;
        #[cfg(unix)]
        lower_priority(&child);
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            return Err(std::io::Error::other("its pipes could not be opened"));
        };
        let wake: Arc<dyn Fn(Duration) + Send + Sync> = Arc::new(wake);

        // Writing: a thread, so that a slow server never stops the window.
        let (writer, to_write) = channel::<Out>();
        let backlog = Arc::new(AtomicUsize::new(0));
        let written = backlog.clone();
        std::thread::Builder::new()
            .name("vyron-lsp-write".into())
            .spawn(move || {
                let mut stdin = stdin;
                for out in to_write {
                    let wrote = match out {
                        Out::Ready(bytes) => stdin.write_all(&bytes).and_then(|_| stdin.flush()),
                        Out::Build(build) => write_frame(&mut stdin, &build()),
                    };
                    let failed = wrote.is_err();
                    written.fetch_sub(1, Ordering::Relaxed);
                    if failed {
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
                loop {
                    let m = match read_frame(&mut reader) {
                        Frame::Message(message) => classify(message),
                        // A broken answer still answers its request.
                        Frame::Invalid(Some(id)) => Some(Incoming::Response {
                            id,
                            result: Err("the answer of the server is not valid JSON".into()),
                        }),
                        Frame::Invalid(None) => None,
                        Frame::TooLong(length) => {
                            let _ = errors.lock().map(|mut e| {
                                e.push_back(format!("a message of {length} bytes was skipped"))
                            });
                            None
                        }
                        Frame::End => break,
                    };
                    if let Some(m) = m {
                        let wait = match m {
                            Incoming::Notification { .. } => NOTICE_DELAY,
                            _ => Duration::ZERO,
                        };
                        if sender.send(m).is_err() {
                            return;
                        }
                        woken(wait);
                    }
                }
                // Let the error output be read to its end.
                std::thread::sleep(std::time::Duration::from_millis(100));
                let last = errors
                    .lock()
                    .map(|e| e.iter().cloned().collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                let _ = sender.send(Incoming::Closed(last));
                woken(Duration::ZERO);
            })?;

        Ok(Client {
            child: Some(child),
            writer,
            backlog,
            incoming,
            next_id: 1,
            waiting: HashMap::new(),
            closed: false,
        })
    }

    fn send(&self, message: Value) {
        self.push(Out::Ready(frame(&message)));
    }

    fn push(&self, out: Out) {
        self.backlog.fetch_add(1, Ordering::Relaxed);
        if self.writer.send(out).is_err() {
            self.backlog.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// How many messages wait to be written to the server: a server that
    /// does not read makes it grow.
    pub fn backlog(&self) -> usize {
        self.backlog.load(Ordering::Relaxed)
    }

    /// Asks something; the answer comes with this number, within
    /// [`TIMEOUT`] ([`INIT_TIMEOUT`] for `initialize`), or else an error.
    pub fn request(&mut self, method: &str, params: Value) -> i64 {
        let within = if method == "initialize" {
            INIT_TIMEOUT
        } else {
            TIMEOUT
        };
        self.request_within(method, params, within)
    }

    /// Asks something, and gives the server `within` to answer: past that,
    /// [`poll`](Self::poll) gives an error for it, and a late answer is
    /// dropped.
    pub fn request_within(&mut self, method: &str, params: Value, within: Duration) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.waiting.insert(id, (Instant::now() + within, within));
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    /// When the first request not answered runs out of time.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.waiting.values().map(|(until, _)| *until).min()
    }

    /// Tells something.
    pub fn notify(&self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Tells something whose details are built on the thread that writes:
    /// for a whole document, copied and turned into JSON there.
    pub fn notify_with(&self, method: &str, params: impl FnOnce() -> Value + Send + 'static) {
        let method = method.to_owned();
        self.push(Out::Build(Box::new(
            move || json!({ "jsonrpc": "2.0", "method": method, "params": params() }),
        )));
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

    /// What came since the last time. Every request gets one answer: the
    /// server's, or an error when its time ran out or the server stopped.
    pub fn poll(&mut self) -> Vec<Incoming> {
        let mut out = Vec::new();
        for m in self.incoming.try_iter() {
            match m {
                // Too late, or never asked: dropped.
                Incoming::Response { id, .. } if self.waiting.remove(&id).is_none() => {}
                Incoming::Closed(why) => {
                    self.closed = true;
                    let mut ids: Vec<i64> = self.waiting.drain().map(|(id, _)| id).collect();
                    ids.sort_unstable();
                    for id in ids {
                        out.push(Incoming::Response {
                            id,
                            result: Err("the server stopped".into()),
                        });
                    }
                    out.push(Incoming::Closed(why));
                }
                m => out.push(m),
            }
        }
        let now = Instant::now();
        let mut late: Vec<(i64, Duration)> = self
            .waiting
            .iter()
            .filter(|(_, (until, _))| *until <= now)
            .map(|(id, (_, within))| (*id, *within))
            .collect();
        late.sort_unstable_by_key(|(id, _)| *id);
        for (id, within) in late {
            self.waiting.remove(&id);
            out.push(Incoming::Response {
                id,
                result: Err(format!("{TIMED_OUT} {:.1} s", within.as_secs_f32())),
            });
        }
        out
    }

    /// The server stopped (its end was given by [`poll`](Self::poll)).
    pub fn is_closed(&self) -> bool {
        self.closed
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
    fn a_frame_written_as_it_goes_is_the_same_as_one_made_first() {
        let m = json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen",
            "params": { "textDocument": { "text": "fn é() {}\n\"Nora Petit\"\t😀" } } });
        let mut written = Vec::new();
        write_frame(&mut written, &m).unwrap();
        assert_eq!(written, frame(&m));
        let mut reader = std::io::Cursor::new(written);
        assert_eq!(read_message(&mut reader), Some(m));
    }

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

    #[test]
    fn broken_frames_are_bounded() {
        let read = |bytes: &[u8]| read_frame(&mut std::io::Cursor::new(bytes.to_vec()));
        // Not JSON: the request it answers is found all the same.
        let body = r#"{"id": 12, "result": [1,"#;
        let broken = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        assert_eq!(read(broken.as_bytes()), Frame::Invalid(Some(12)));
        assert_eq!(read(b"Content-Length: 3\r\n\r\nabc"), Frame::Invalid(None));
        // A length past a gigabyte: the stream is not the protocol any more.
        assert_eq!(read(b"Content-Length: 100000000000\r\n\r\n{"), Frame::End);
        // A header line too long, or too many of them.
        let mut long = vec![b'X'; 10_000];
        long.extend(b"\r\n\r\n");
        assert_eq!(read(&long), Frame::End);
        assert_eq!(read(&b"A: b\r\n".repeat(40)), Frame::End);
        // A message too long is skipped, and the next one is read.
        let mut big = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE + 1).into_bytes();
        big.resize(big.len() + MAX_MESSAGE + 1, b' ');
        big.extend(frame(&json!({ "id": 1 })));
        let mut reader = std::io::Cursor::new(big);
        assert_eq!(read_frame(&mut reader), Frame::TooLong(MAX_MESSAGE + 1));
        assert_eq!(read_frame(&mut reader), Frame::Message(json!({ "id": 1 })));
    }
}
