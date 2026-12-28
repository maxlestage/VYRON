//! Language servers in VYRON.
//!
//! The protocol of VS Code (LSP) lets one editor use the analysis of every
//! language: rust-analyzer for Rust, Pyright for Python, clangd for C and
//! C++, gopls for Go… A [`Client`] starts a server, writes to it and reads
//! from it on threads of their own, and hands what came to the interface,
//! which asks again each frame. [`servers`] knows which server goes with
//! which language and how to install it; [`proto`] writes and reads the
//! messages.

mod place;
pub mod proto;
pub mod servers;

pub use place::Place;
pub use serde_json::{Value, json};

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vyron_core::messages::{Frame, frame, read_frame, write_frame};
use vyron_core::process::{self, Tie};
use vyron_platform_core::TaskId;

/// How the error of a request that ran out of time begins.
pub const TIMED_OUT: &str = "no answer within";

/// The number of the error of a request whose text changed while the server
/// worked on it.
const CONTENT_MODIFIED: i64 = -32801;

/// The error a request gets when the server says that the text changed while
/// it worked on it, whatever its words.
pub const TEXT_CHANGED: &str = "the text changed";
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
                Some(e) if e["code"] == CONTENT_MODIFIED => Err(TEXT_CHANGED.to_owned()),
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

/// The command of a server, or of a question about it, in a project: what
/// looks for a version there never downloads one by itself. rustup would,
/// as soon as its `rust-analyzer` starts, hundreds of megabytes unannounced.
fn command(program: &Path, root: &Path) -> Command {
    let mut command = Command::new(program);
    command
        // Often a script of `cmd`, which leaves the folder it does not take.
        .current_dir(process::plain(root))
        .env("RUSTUP_AUTO_INSTALL", "0");
    command
}

/// The same for one that runs in another place, there known by this mark.
fn command_there(
    place: &Place,
    program: &str,
    args: &[&str],
    root: &Path,
    mark: &str,
) -> std::io::Result<Command> {
    let line = [&["exec", program], args].concat().join(" ");
    let env = [("RUSTUP_AUTO_INSTALL".into(), Some("0".into()))];
    let entered = place.room().enter(&line, root, &env, mark);
    let entered = entered.map_err(std::io::Error::other)?;
    let mut words = entered.words.into_iter();
    let mut command = Command::new(words.next().unwrap_or_default());
    command.args(words).current_dir(process::plain(root));
    for (name, value) in entered.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    Ok(command)
}

/// Whether the program of a server runs in a project: it says its version
/// there, rather than that it is missing. Waits for it, ten seconds at most.
pub fn starts(program: &Path, root: &Path) -> bool {
    let mut command = command(program, root);
    command.arg("--version");
    ends_well(command)
}

/// The same for one that runs in another place.
pub fn starts_there(place: &Place, program: &str, root: &Path) -> bool {
    let Ok(mark) = TaskId::random() else {
        return false;
    };
    let mark = mark.to_string();
    let well = command_there(place, program, &["--version"], root, &mark).is_ok_and(ends_well);
    if !well {
        place.room().end(&mark);
    }
    well
}

fn ends_well(mut command: Command) -> bool {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    process::no_window(&mut command);
    let Ok((mut child, _tie)) = process::start(&mut command) else {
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

/// How long a server has to leave before it is stopped.
const GRACE: Duration = Duration::from_secs(1);

/// A language server running.
pub struct Client {
    child: Option<(Child, Tie)>,
    /// Where it runs, when it is not this computer, and its mark there.
    there: Option<(Arc<Place>, String)>,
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
        let mut command = command(program, root);
        command.args(args);
        Self::run(command, None, wake)
    }

    /// Starts one in the other place where the project runs. What it says is
    /// in names of here, and so is what it is told.
    pub fn start_there(
        place: Arc<Place>,
        program: &str,
        args: &[&str],
        root: &Path,
        wake: impl Fn(Duration) + Send + Sync + 'static,
    ) -> std::io::Result<Client> {
        let mark = TaskId::random().map_err(std::io::Error::other)?.to_string();
        let command = command_there(&place, program, args, root, &mark)?;
        Self::run(command, Some((place, mark)), wake)
    }

    fn run(
        mut command: Command,
        there: Option<(Arc<Place>, String)>,
        wake: impl Fn(Duration) + Send + Sync + 'static,
    ) -> std::io::Result<Client> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window, and below the normal priority.
            command.creation_flags(0x0800_0000 | 0x0000_4000);
        }
        let (mut child, tie) = process::start(&mut command)?;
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
        let place = there.as_ref().map(|(place, _)| place.clone());
        std::thread::Builder::new()
            .name("vyron-lsp-write".into())
            .spawn(move || {
                let mut stdin = stdin;
                for out in to_write {
                    let wrote = match out {
                        Out::Ready(bytes) => stdin.write_all(&bytes).and_then(|_| stdin.flush()),
                        Out::Build(build) => {
                            let message = match &place {
                                Some(place) => place.to_there(build()),
                                None => build(),
                            };
                            write_frame(&mut stdin, &message)
                        }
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
        let place = there.as_ref().map(|(place, _)| place.clone());
        std::thread::Builder::new()
            .name("vyron-lsp-read".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let m = match read_frame(&mut reader) {
                        Frame::Message(message) => classify(match &place {
                            Some(place) => place.to_here(message),
                            None => message,
                        }),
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
            child: Some((child, tie)),
            there,
            writer,
            backlog,
            incoming,
            next_id: 1,
            waiting: HashMap::new(),
            closed: false,
        })
    }

    fn send(&self, message: Value) {
        self.push(match self.there {
            None => Out::Ready(frame(&message)),
            Some(_) => Out::Build(Box::new(move || message)),
        });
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
        if let Some((child, tie)) = self.child.take() {
            process::let_go(child, tie, GRACE);
        }
        // Its `docker` can be gone, and it still be there.
        if let Some((place, mark)) = self.there.take() {
            let ending = std::thread::Builder::new().name("vyron-lsp-end".into());
            let _ = ending.spawn(move || {
                std::thread::sleep(GRACE);
                place.room().end(&mark);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_core::messages::read_message;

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
        let e = json!({ "id": 7, "error": { "code": -32801, "message": "any words" } });
        assert_eq!(
            classify(e),
            Some(Incoming::Response {
                id: 7,
                result: Err(TEXT_CHANGED.into())
            })
        );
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
