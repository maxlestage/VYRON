//! Agents that are programs of their own, in VYRON.
//!
//! The Agent Client Protocol (ACP) lets an editor work with any agent that
//! speaks it: the editor starts the agent, writes to it and reads from it,
//! one JSON message a line. A [`Client`] does that and nothing more:
//! [`session`] writes and reads the messages, and whoever holds the client
//! decides what to answer.
//!
//! An agent is a program with the rights of the person: the protocol lets
//! it ask before it acts, and nothing makes it ask. What it may touch is
//! chosen by where it is started, not here.
//!
//! The servers of the Model Context Protocol (MCP), that give tools to the
//! agents, are programs of the same kind: [`tools`] speaks with them.

pub mod lines;
mod queue;
pub mod session;
pub mod tools;

pub use serde_json::{Value, json};

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lines::{Head, Line, MAX_LINE, read_line, read_text};
use queue::{Next, Queue};

/// The code of the error of an agent nobody signed in to.
pub const SIGN_IN_NEEDED: i64 = -32000;
/// The code of the error of an agent that does not speak the version asked
/// for: [`session::spoken`] reads which ones it does.
pub const WRONG_VERSION: i64 = -32022;
/// The code that answers a request VYRON does not know.
pub const UNKNOWN_METHOD: i64 = -32601;

/// How long an agent has to stop by itself once nothing more comes to it.
const TIME_TO_STOP: Duration = Duration::from_secs(1);
/// How often a silent agent is checked to be still there.
const CHECK: Duration = Duration::from_millis(200);
/// The most lines in a row that are not messages before the agent is taken
/// as something else: a greeting is fine, a log is not.
const MAX_NOISE: usize = 100;
/// The last lines of text kept, to say why an agent stopped.
const KEPT_LINES: usize = 40;
/// How long what a stopped agent wrote is waited for, at most, when a
/// program it left behind still writes.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// The most bytes that wait for an agent that does not read them.
const MAX_UNREAD: usize = 64 << 20;

/// What to start, and where.
#[derive(Debug, Clone, Default)]
pub struct Launch {
    /// The program, by its full path: a name alone could be found in the
    /// project.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
    /// The folder it works in, by its full path.
    pub folder: PathBuf,
    /// The variables of VYRON the agent does not get.
    pub without: Vec<String>,
    /// The variables it gets besides.
    pub with: Vec<(String, String)>,
    /// Its `PATH`, when it is not the [usual one](path_for).
    pub path: Option<OsString>,
}

/// Why a request has no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The agent answered with an error.
    Refused {
        /// What it is, for a program.
        code: i64,
        /// What it is, for a person: a text of the agent.
        message: String,
        /// The cause, when the agent gives it apart. It may hold a secret,
        /// as [`Incoming::End::last`].
        detail: Option<String>,
    },
    /// The answer has more than [`lines::MAX_MARKS`]: it was not read.
    TooLarge,
    /// No answer came within this time.
    TimedOut(Duration),
    /// The agent stopped before it answered.
    Stopped,
}

/// Why nothing more comes from an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// It stopped, closed its output, or can be told nothing any more.
    Stopped,
    /// It wrote a line past [`lines::MAX_LINE`].
    TooLarge,
    /// It writes something else than the protocol.
    NotTheProtocol,
}

/// What came from an agent.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// The answer to a request of VYRON.
    Answer {
        /// The number of the request.
        id: i64,
        /// What it answered.
        result: Result<Value, Failure>,
    },
    /// Something the agent asks, to [answer](Client::answer).
    Request {
        /// Its number, or its name.
        id: Value,
        /// What.
        method: String,
        /// Its details; null if they have more than [`lines::MAX_MARKS`].
        params: Value,
    },
    /// Something the agent tells.
    Notice {
        /// What.
        method: String,
        /// Its details; null if they have more than [`lines::MAX_MARKS`].
        params: Value,
    },
    /// Nothing more comes. Every request was answered before.
    End {
        /// Why.
        why: End,
        /// The last lines of text of the agent. They may hold a secret:
        /// to mask before they are shown or kept.
        last: String,
    },
}

/// Sorts a message out; `None` for an object that is not one.
fn classify(message: Value) -> Option<Came> {
    let Value::Object(mut message) = message else {
        return None;
    };
    let id = message.remove("id");
    let params = message.remove("params").unwrap_or(Value::Null);
    match (message.remove("method"), id) {
        // Even without a number, a request waits for its answer.
        (Some(Value::String(method)), Some(id)) => {
            Some(Came::Other(Incoming::Request { id, method, params }))
        }
        (Some(Value::String(method)), None) => {
            Some(Came::Other(Incoming::Notice { method, params }))
        }
        (None, Some(id)) => {
            let result = match (message.remove("error"), message.remove("result")) {
                (None | Some(Value::Null), Some(result)) => Ok(result),
                (None | Some(Value::Null), None) => return None,
                (Some(error), _) => Err(refused(&error)),
            };
            if let Some(id) = id.as_i64() {
                return Some(Came::Answer(Some(id), result));
            }
            // A message the agent could not read is refused without its
            // number. Any other answer without one says nothing.
            const UNREAD: [i64; 2] = [-32700, -32600];
            let unread =
                matches!(&result, Err(Failure::Refused { code, .. }) if UNREAD.contains(code));
            (id.is_null() && unread).then_some(Came::Answer(None, result))
        }
        _ => None,
    }
}

/// Sorts out a message whose details were not read.
fn classify_head(head: Head) -> Option<Came> {
    let params = Value::Null;
    match (head.method, head.id) {
        (Some(method), Some(id)) => Some(Came::Other(Incoming::Request { id, method, params })),
        (Some(method), None) => Some(Came::Other(Incoming::Notice { method, params })),
        (None, id) => Some(Came::Answer(Some(id?.as_i64()?), Err(Failure::TooLarge))),
    }
}

/// Reads the error of an answer.
fn refused(error: &Value) -> Failure {
    const MAX: usize = 2_000;
    // The libraries of the protocol say "Internal error", and give what the
    // agent said beside it.
    let data = &error["data"];
    let detail = match data.as_str().or_else(|| data["details"].as_str()) {
        Some(text) => text.to_owned(),
        None if data.is_null() => String::new(),
        None => data.to_string(),
    };
    Failure::Refused {
        code: error["code"].as_i64().unwrap_or_default(),
        message: lines::short(error["message"].as_str().unwrap_or_default(), MAX),
        detail: (!detail.is_empty()).then(|| lines::short(&detail, MAX)),
    }
}

/// What the thread that reads hands over.
enum Came {
    /// An answer: to a request, or to one the agent could not read.
    Answer(Option<i64>, Result<Value, Failure>),
    Other(Incoming),
    End(End),
}

/// The program held by a [`Leash`].
#[derive(Default)]
enum Held {
    /// Not started yet.
    #[default]
    Nothing,
    Running(Child),
    /// Stopped, or never to start.
    Stopped,
}

/// Holds an agent from outside: any thread can stop it at once, with all
/// it started, even before it starts.
#[derive(Clone, Default)]
pub struct Leash(Arc<Mutex<Held>>);

impl Leash {
    /// Stops the agent now, and waits until it is gone. One not started
    /// yet never will be.
    ///
    /// A program the agent moved to a group of its own is not found: it
    /// goes on, and as long as it holds the output of the agent, two threads
    /// of VYRON wait for it. On Windows, what outlives an agent that stopped
    /// by itself is not found either.
    pub fn kill(&self) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Held::Running(child) = &mut *held {
            #[cfg(unix)]
            let group = rustix::process::Pid::from_child(child);
            vyron_core::process::kill_tree(child);
            // What the agent started takes a moment to go, and could still
            // write in the meantime.
            #[cfg(unix)]
            for _ in 0..500 {
                if rustix::process::test_kill_process_group(group).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        *held = Held::Stopped;
    }

    /// Whether the agent runs no more.
    pub fn is_stopped(&self) -> bool {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match &mut *held {
            Held::Nothing => false,
            Held::Running(child) => has_ended(child),
            Held::Stopped => true,
        }
    }

    /// Starts a program and takes hold of it, unless the leash was already
    /// used: whoever pulls it meanwhile waits, and finds the program.
    fn start(&self, command: &mut Command) -> std::io::Result<Pipes> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(*held, Held::Nothing) {
            return Err(std::io::Error::other("it was stopped before it started"));
        }
        let mut child = command.spawn()?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        *held = Held::Running(child);
        Ok(pipes)
    }
}

/// The input, the output and the error output of a program.
type Pipes = (Option<ChildStdin>, Option<ChildStdout>, Option<ChildStderr>);

/// Whether a program ended. It is only looked at, not reaped: its number
/// stays its own until [`Leash::kill`] stops the group it led.
#[cfg(unix)]
fn has_ended(child: &mut Child) -> bool {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
    let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    !matches!(waitid(WaitId::Pid(Pid::from_child(child)), look), Ok(None))
}

/// Whether a program ended.
#[cfg(not(unix))]
fn has_ended(child: &mut Child) -> bool {
    !matches!(child.try_wait(), Ok(None))
}

/// The variables that would lead Git, in the folder of the agent, to
/// another repository.
const GIT_PLACES: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_NAMESPACE",
];

/// The `PATH` an agent gets. The program finds beside it what it was
/// installed with (Node.js for a script of npm), then what a terminal would
/// find; never in the folder it works in, where a relative path would lead.
pub fn path_for(program: &Path) -> std::io::Result<OsString> {
    let wide = vyron_core::process::wide_path().unwrap_or_default();
    let folders = (program.parent().map(PathBuf::from).into_iter())
        .chain(std::env::split_paths(&wide))
        .filter(|folder| folder.is_absolute());
    let unusable = "its folder cannot be used";
    std::env::join_paths(folders)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, unusable))
}

/// The command that starts an agent.
fn command(launch: &Launch) -> std::io::Result<Command> {
    let invalid = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, what);
    if !launch.program.is_absolute() || !launch.folder.is_absolute() {
        return Err(invalid("the program and the folder need a full path"));
    }
    let here = vyron_core::process::plain(&launch.folder);
    let mut command = Command::new(&launch.program);
    command.args(&launch.args).current_dir(&here);
    for name in &launch.without {
        command.env_remove(name);
    }
    command.envs(launch.with.iter().map(|(name, value)| (name, value)));
    let path = match &launch.path {
        Some(path) => path.clone(),
        None => path_for(&launch.program)?,
    };
    command.env("PATH", path);
    // The shell that started VYRON left where it was.
    command.env("PWD", &here).env_remove("OLDPWD");
    // Git does not look for a repository above the folder.
    for name in GIT_PLACES {
        command.env_remove(name);
    }
    if let Some(above) = here.parent() {
        command.env("GIT_CEILING_DIRECTORIES", above);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // At the head of a group of its own: all of it can be stopped.
        command.process_group(0);
    }
    vyron_core::process::no_window(&mut command);
    Ok(command)
}

/// The last lines of text of an agent.
type Last = Arc<Mutex<VecDeque<String>>>;

fn keep(last: &Last, line: String) {
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    if last.len() == KEPT_LINES {
        last.pop_front();
    }
    last.push_back(line);
}

/// The last lines of text of an agent, as they come: it may say there what a
/// person has to do. They may hold a secret, as [`Incoming::End::last`]. They
/// can still be read once the agent is gone.
#[derive(Clone)]
pub struct Words(Last);

impl Words {
    /// What it wrote last, up to now.
    pub fn text(&self) -> String {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        last.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

/// Reads the messages until the end, and says why it is the end.
fn read_messages(out: &mut impl BufRead, queue: &Queue<Came>, last: &Last) -> End {
    let mut noise = 0;
    loop {
        let came = match read_line(out, MAX_LINE) {
            Line::Message(message, weight) => classify(message).map(|came| (came, weight)),
            Line::Heavy(head, weight) => classify_head(head).map(|came| (came, weight)),
            Line::Text(text) => {
                keep(last, text);
                None
            }
            Line::TooLarge => return End::TooLarge,
            Line::End => return End::Stopped,
        };
        if let Some((came, weight)) = came {
            queue.push(came, weight);
            noise = 0;
            continue;
        }
        noise += 1;
        if noise > MAX_NOISE {
            return End::NotTheProtocol;
        }
    }
}

/// The output of an agent, which knows since when it waits for more.
struct Output<R> {
    pipe: R,
    /// `None` while what came is worked on.
    idle: Idle,
}

type Idle = Arc<Mutex<Option<Instant>>>;

impl<R: Read> Read for Output<R> {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let set = |since| *self.idle.lock().unwrap_or_else(PoisonError::into_inner) = since;
        set(Some(Instant::now()));
        let read = self.pipe.read(bytes);
        set(None);
        read
    }
}

fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .map(drop)
}

/// The time given to a request.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Limit {
    asked: Instant,
    until: Instant,
    /// As it was given.
    within: Duration,
}

/// An agent running. Dropped, it is stopped with all it started, and gone
/// once the drop is over, a second or so later: not for the thread of the
/// window, which has the [`Leash`].
pub struct Client {
    leash: Leash,
    /// Taken away to close the input of the agent.
    writer: Option<Sender<Vec<u8>>>,
    /// The bytes given to the writer, and not written yet.
    unread: Arc<AtomicUsize>,
    queue: Arc<Queue<Came>>,
    last: Last,
    next_id: i64,
    /// The requests not answered yet, and their time if they have one.
    waiting: HashMap<i64, Option<Limit>>,
    /// What is to hand over before anything new.
    ready: VecDeque<Incoming>,
    /// Since when the thread that reads has nothing to read.
    idle: Idle,
    /// When the agent was first seen stopped: what it wrote may still come.
    stopped: Option<Instant>,
    /// Nothing can be written to the agent any more: it closed its input.
    deaf: Arc<AtomicBool>,
    /// When the last message was taken in.
    taken: Option<Instant>,
    ended: bool,
}

impl Client {
    /// Starts an agent, held by `leash`: one already used starts nothing.
    pub fn start(launch: &Launch, leash: &Leash) -> std::io::Result<Client> {
        let mut command = command(launch)?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let pipes = leash.start(&mut command)?;
        // From here, whatever fails, the agent is stopped with the client.
        let (writer, to_write) = channel::<Vec<u8>>();
        let client = Client::of(leash, writer);
        let (Some(mut stdin), Some(stdout), Some(stderr)) = pipes else {
            return Err(std::io::Error::other("its pipes could not be opened"));
        };

        // A thread to write: an agent that does not read stops nobody.
        let (unread, deaf) = (client.unread.clone(), client.deaf.clone());
        thread("vyron-acp-write", move || {
            for line in to_write {
                if stdin.write_all(&line).and_then(|_| stdin.flush()).is_err() {
                    deaf.store(true, Ordering::Relaxed);
                    break;
                }
                unread.fetch_sub(line.len(), Ordering::Relaxed);
            }
        })?;

        let last = client.last.clone();
        // Held by the thread, and dropped with it.
        let (told, all_told) = channel::<()>();
        thread("vyron-acp-stderr", move || {
            let _told = told;
            let mut errors = BufReader::new(stderr);
            while let Some(line) = read_text(&mut errors) {
                if !line.is_empty() {
                    keep(&last, line);
                }
            }
        })?;

        let (queue, last) = (client.queue.clone(), client.last.clone());
        let idle = client.idle.clone();
        thread("vyron-acp-read", move || {
            let mut out = BufReader::new(Output { pipe: stdout, idle });
            let why = read_messages(&mut out, &queue, &last);
            // Nothing of what it still writes counts, but its output stays
            // open: closed, it could stop it in the middle of something.
            // Its last words come first, if they come soon.
            let _ = all_told.recv_timeout(CHECK);
            queue.push(Came::End(why), 0);
            let _ = std::io::copy(&mut out, &mut std::io::sink());
        })?;
        Ok(client)
    }

    /// The client of an agent, before anything was said.
    fn of(leash: &Leash, writer: Sender<Vec<u8>>) -> Client {
        Client {
            leash: leash.clone(),
            writer: Some(writer),
            unread: Arc::default(),
            queue: Arc::new(Queue::new()),
            last: Last::default(),
            next_id: 1,
            waiting: HashMap::new(),
            ready: VecDeque::new(),
            idle: Idle::default(),
            stopped: None,
            deaf: Arc::default(),
            taken: None,
            ended: false,
        }
    }

    fn send(&self, message: &Value) {
        if let Some(writer) = &self.writer {
            // JSON on one line: a line end inside a text is written `\n`.
            let mut line = message.to_string().into_bytes();
            line.push(b'\n');
            // An agent that asks without end and reads no answer would fill
            // the memory: it is stopped, and that is told as any end.
            let before = self.unread.fetch_add(line.len(), Ordering::Relaxed);
            if before > 0 && before + line.len() > MAX_UNREAD {
                return self.leash.kill();
            }
            // One that cannot be written: it is the end, which is told.
            let _ = writer.send(line);
        }
    }

    /// Asks something; the answer comes with this number, or an error
    /// `within` that time. Without a time, the agent takes the one it
    /// needs: a whole task, that a person may have to allow.
    pub fn ask(&mut self, method: &str, params: Value, within: Option<Duration>) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        if self.ended {
            let result = Err(Failure::Stopped);
            // Before the end, if it was not handed over yet.
            let told = !matches!(self.ready.back(), Some(Incoming::End { .. }));
            let at = self.ready.len() - usize::from(!told);
            self.ready.insert(at, Incoming::Answer { id, result });
            return id;
        }
        // A time past what the clock can count is no limit.
        let asked = Instant::now();
        let limit = within.and_then(|within| {
            let until = asked.checked_add(within)?;
            Some(Limit {
                asked,
                until,
                within,
            })
        });
        self.waiting.insert(id, limit);
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    /// Tells something.
    pub fn tell(&self, method: &str, params: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Answers a request of the agent.
    pub fn answer(&self, id: Value, result: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    /// Answers a request of the agent with an error.
    pub fn refuse(&self, id: Value, code: i64, message: &str) {
        self.send(&json!({
            "jsonrpc": "2.0", "id": id,
            "error": { "code": code, "message": message },
        }));
    }

    /// What came next, waiting for it `within` at most. Every request gets
    /// one answer, then comes one [`Incoming::End`], and nothing after.
    pub fn next(&mut self, within: Duration) -> Option<Incoming> {
        let until = Instant::now().checked_add(within);
        loop {
            if let Some(next) = self.ready.pop_front() {
                return Some(next);
            }
            if self.ended {
                return None;
            }
            let now = Instant::now();
            let first = self.waiting.values().flatten().map(|limit| limit.until);
            let wake = first.chain(until).fold(now + CHECK, Instant::min);
            match self.queue.pop(wake.saturating_duration_since(now)) {
                Some(next) => {
                    self.take(next);
                    // An agent that writes without end what counts for
                    // nothing does not keep who waits past that time.
                    let over = until.is_some_and(|until| Instant::now() >= until);
                    if self.ready.is_empty() && over {
                        return None;
                    }
                }
                None => {
                    self.time_out(Instant::now());
                    if self.is_left() {
                        // What came since the queue was seen empty.
                        match self.queue.pop(Duration::ZERO) {
                            Some(next) => self.take(next),
                            None => self.end(End::Stopped),
                        }
                    }
                    let over = until.is_some_and(|until| Instant::now() >= until);
                    if self.ready.is_empty() && over {
                        return None;
                    }
                }
            }
        }
    }

    /// Whether the agent stopped, or can be told nothing any more, and all
    /// it wrote was read. A program it left behind can hold its output open:
    /// its end would never be read.
    fn is_left(&mut self) -> bool {
        if self.stopped.is_none() && (self.leash.is_stopped() || self.deaf.load(Ordering::Relaxed))
        {
            self.stopped = Some(Instant::now());
        }
        let Some(stopped) = self.stopped else {
            return false;
        };
        let idle = *self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        // That program can also write, without end and nothing that counts:
        // what the agent wrote came long before.
        let quiet = self.taken.map_or(stopped, |taken| taken.max(stopped));
        stopped.elapsed() >= CHECK
            && (idle.is_some_and(|idle| idle.elapsed() >= CHECK) || quiet.elapsed() >= LAST_WORDS)
    }

    /// Takes in what came.
    fn take(&mut self, next: Next<Came>) {
        self.taken = Some(Instant::now());
        self.time_out(next.came);
        // What VYRON held back is not the time of the agent.
        let room = next.came + next.held;
        for limit in self.waiting.values_mut().flatten() {
            let held = room.saturating_duration_since(next.came.max(limit.asked));
            limit.until = limit.until.checked_add(held).unwrap_or(limit.until);
        }
        self.sort(next.item);
    }

    /// What it writes besides its messages.
    pub fn words(&self) -> Words {
        Words(self.last.clone())
    }

    /// Whether the end came: nothing more will.
    pub fn is_ended(&self) -> bool {
        self.ended
    }

    /// Puts what came in the order it is handed over.
    fn sort(&mut self, came: Came) {
        match came {
            Came::Answer(id, result) => {
                // An agent that could not read a request answers without
                // its number: plain only when a single one waits.
                let id = id.or_else(|| match self.waiting.len() {
                    1 => self.waiting.keys().next().copied(),
                    _ => None,
                });
                // Too late, or never asked: dropped.
                if let Some(id) = id.filter(|id| self.waiting.remove(id).is_some()) {
                    self.ready.push_back(Incoming::Answer { id, result });
                }
            }
            Came::Other(incoming) => self.ready.push_back(incoming),
            Came::End(why) => self.end(why),
        }
    }

    /// Gives up the requests not answered at `now`.
    fn time_out(&mut self, now: Instant) {
        let late = |limit: &Option<Limit>| limit.filter(|limit| limit.until <= now);
        let mut ids: Vec<(i64, Duration)> = (self.waiting.iter())
            .filter_map(|(id, limit)| late(limit).map(|limit| (*id, limit.within)))
            .collect();
        ids.sort_unstable();
        for (id, within) in ids {
            self.waiting.remove(&id);
            let result = Err(Failure::TimedOut(within));
            self.ready.push_back(Incoming::Answer { id, result });
        }
    }

    /// Answers all that waits, then says it is the end.
    fn end(&mut self, why: End) {
        self.ended = true;
        let mut ids: Vec<i64> = self.waiting.drain().map(|(id, _)| id).collect();
        ids.sort_unstable();
        for id in ids {
            let result = Err(Failure::Stopped);
            self.ready.push_back(Incoming::Answer { id, result });
        }
        let last = self.words().text();
        self.ready.push_back(Incoming::End { why, last });
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.queue.abandon();
        // On Windows, what an agent started is found only as long as the
        // agent is there: it cannot be left to stop by itself.
        if cfg!(windows) {
            self.leash.kill();
        }
        // As the protocol says: its input closes, and it stops. Then what
        // is left of it is stopped, itself or what it started.
        drop(self.writer.take());
        let until = Instant::now() + TIME_TO_STOP;
        while !self.leash.is_stopped() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        self.leash.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(message: Value) -> Option<Incoming> {
        match classify(message)? {
            Came::Other(incoming) => Some(incoming),
            Came::Answer(id, result) => Some(Incoming::Answer { id: id?, result }),
            Came::End(_) => None,
        }
    }

    #[test]
    fn messages_are_sorted_out() {
        // The number of a request of the agent comes back as it was.
        for id in [json!(5), json!("five"), json!(null)] {
            let request = json!({ "jsonrpc": "2.0", "id": id, "method": "m", "params": [1] });
            let method = "m".to_owned();
            let params = json!([1]);
            assert_eq!(
                sorted(request),
                Some(Incoming::Request { id, method, params })
            );
        }
        assert_eq!(
            sorted(json!({ "method": "m" })),
            Some(Incoming::Notice {
                method: "m".into(),
                params: Value::Null
            })
        );
        let answer = |result| Some(Incoming::Answer { id: 1, result });
        let refused = |code, message: &str, detail: Option<&str>| {
            let (message, detail) = (message.to_owned(), detail.map(str::to_owned));
            answer(Err(Failure::Refused {
                code,
                message,
                detail,
            }))
        };
        // A result can be nothing; an error keeps its code.
        assert_eq!(
            sorted(json!({ "id": 1, "result": null })),
            answer(Ok(Value::Null))
        );
        assert_eq!(
            sorted(json!({ "id": 1, "result": {}, "error": null })),
            answer(Ok(json!({})))
        );
        assert_eq!(
            sorted(json!({ "id": 1, "error": { "code": -32000, "message": "Sign in" } })),
            refused(SIGN_IN_NEEDED, "Sign in", None)
        );
        // An error wins over a result, and gives its cause as the libraries
        // of the protocol write it.
        for (data, detail) in [
            (json!({ "details": "no network" }), Some("no network")),
            (json!("no network"), Some("no network")),
            (json!({ "code": 7 }), Some("{\"code\":7}")),
            (json!(null), None),
        ] {
            let error = json!({ "code": -32603, "message": "Internal error", "data": data });
            assert_eq!(
                sorted(json!({ "id": 1, "error": error, "result": {} })),
                refused(-32603, "Internal error", detail)
            );
        }
        for not_one in [
            json!({}),
            json!({ "id": 1 }),
            json!({ "level": "info", "message": "ready" }),
            json!({ "id": 1, "method": 3 }),
        ] {
            assert_eq!(sorted(not_one), None);
        }
    }

    #[test]
    fn only_an_unread_message_is_answered_without_a_number() {
        let came = |message| matches!(classify(message), Some(Came::Answer(None, Err(_))));
        assert!(came(json!({ "id": null, "error": { "code": -32700 } })));
        assert!(came(json!({ "id": null, "error": { "code": -32600 } })));
        // It does not know what it was told, a cancellation for example:
        // the task goes on.
        for other in [
            json!({ "id": null, "error": { "code": UNKNOWN_METHOD } }),
            json!({ "id": null, "result": {} }),
            json!({ "id": "1", "error": { "code": -32700 } }),
        ] {
            assert!(classify(other).is_none());
        }
    }

    #[test]
    fn a_log_is_no_agent() {
        let end = |lines: &str| {
            let mut out = std::io::Cursor::new(lines);
            read_messages(&mut out, &Queue::new(), &Last::default())
        };
        for noise in ["ready\n", "{\"level\":\"info\"}\n"] {
            let few = noise.repeat(MAX_NOISE);
            assert_eq!(end(&few), End::Stopped);
            assert_eq!(end(&format!("{few}{noise}")), End::NotTheProtocol);
            // An agent that also talks to itself is an agent.
            let message = "{\"method\":\"m\"}\n";
            assert_eq!(end(&format!("{few}{message}{few}")), End::Stopped);
        }
    }

    #[test]
    fn a_heavy_message_loses_only_its_details() {
        let heavy = |start: &str| {
            let numbers = "0,".repeat(lines::MAX_MARKS);
            format!("{{{start}\"params\":[{numbers}0]}}\n")
        };
        let lines = [
            heavy("\"method\":\"told\","),
            heavy("\"id\":\"x\",\"method\":\"asked\","),
            // Neither one nor the other.
            heavy(""),
            heavy("\"id\":\"x\","),
            heavy("\"id\":7,"),
            "{\"method\":\"next\"}\n".into(),
        ];
        let mut client = alone();
        let mut out = std::io::Cursor::new(lines.concat());
        let end = read_messages(&mut out, &client.queue, &client.last);
        assert_eq!(end, End::Stopped);
        client.waiting.insert(7, None);
        let params = Value::Null;
        let told = |method: &str| Incoming::Notice {
            method: method.into(),
            params: Value::Null,
        };
        let (id, method) = (json!("x"), "asked".to_owned());
        let result = Err(Failure::TooLarge);
        for expected in [
            told("told"),
            Incoming::Request { id, method, params },
            Incoming::Answer { id: 7, result },
            told("next"),
        ] {
            assert_eq!(client.next(Duration::ZERO), Some(expected));
        }
        // An answer to nothing VYRON asked is not for what waits.
        let (id, method) = (Some(json!("x")), None);
        assert!(classify_head(Head { id, method }).is_none());
    }

    /// A client whose agent never was, to play its part by hand.
    fn alone() -> Client {
        let leash = Leash::default();
        leash.kill();
        Client::of(&leash, channel().0)
    }

    fn answer(client: &Client, id: i64) {
        client.queue.push(Came::Answer(Some(id), Ok(json!(id))), 0);
    }

    #[test]
    fn a_stopped_agent_ends_once_all_it_wrote_is_read() {
        let long_ago = Instant::now().checked_sub(CHECK * 2);
        let set = |client: &Client, idle| *client.idle.lock().unwrap() = idle;
        let mut client = alone();
        let id = client.ask("m", json!({}), None);
        // It thought for long, and stopped just after its last look: what it
        // wrote may still come.
        set(&client, long_ago);
        assert_eq!(client.next(Duration::ZERO), None);
        client.stopped = long_ago;
        // The other thread still works on what it read.
        set(&client, None);
        assert_eq!(client.next(CHECK * 2), None);
        // It waits, but for too little time to be sure.
        set(&client, Some(Instant::now()));
        assert_eq!(client.next(Duration::ZERO), None);
        // It gave something: that comes first.
        set(&client, long_ago);
        answer(&client, id);
        let result = Ok(json!(id));
        assert_eq!(
            client.next(Duration::ZERO),
            Some(Incoming::Answer { id, result })
        );
        let end = client.next(Duration::ZERO);
        assert!(matches!(end, Some(Incoming::End { .. })), "{end:?}");
    }

    #[test]
    fn a_stopped_agent_ends_though_something_is_still_written() {
        let mut client = alone();
        let start = Instant::now();
        client.stopped = start.checked_sub(LAST_WORDS);
        // A message came a moment ago: others may follow.
        client.taken = Some(start);
        *client.idle.lock().unwrap() = None;
        assert_eq!(client.next(CHECK), None);
        let end = client.next(LAST_WORDS * 2);
        assert!(matches!(end, Some(Incoming::End { .. })), "{end:?}");
        assert!(start.elapsed() >= LAST_WORDS);
    }

    #[test]
    fn answers_to_nothing_do_not_keep_who_waits() {
        let mut client = alone();
        let start = Instant::now();
        let without_end = Duration::from_secs(10);
        // Several, for something to wait at all times.
        for _ in 0..8 {
            let queue = client.queue.clone();
            thread("vyron-acp-test", move || {
                while start.elapsed() < without_end {
                    queue.push(Came::Answer(Some(99), Ok(Value::Null)), 0);
                }
            })
            .unwrap();
        }
        assert_eq!(client.next(CHECK), None);
        assert!(start.elapsed() < without_end / 2);
    }

    #[test]
    fn nothing_comes_after_the_end() {
        let mut client = alone();
        let first = client.ask("m", json!({}), None);
        let second = client.ask("m", json!({}), None);
        client.end(End::Stopped);
        let mut order = Vec::new();
        let mut asked = None;
        while let Some(next) = client.next(Duration::ZERO) {
            // Asked while the end is handed over.
            asked = asked.or_else(|| Some(client.ask("m", json!({}), None)));
            order.push(match next {
                Incoming::Answer { id, .. } => Some(id),
                _ => None,
            });
        }
        assert_eq!(order, [Some(first), Some(second), asked, None]);
        // Later, there is only the answer.
        let id = client.ask("m", json!({}), None);
        let result = Err(Failure::Stopped);
        let answer = Some(Incoming::Answer { id, result });
        assert_eq!(client.next(Duration::ZERO), answer);
        assert_eq!(client.next(Duration::ZERO), None);
    }

    #[test]
    fn a_dropped_client_lets_go_of_the_thread_that_reads() {
        let client = alone();
        let queue = client.queue.clone();
        let (done, is_done) = channel();
        thread("vyron-acp-test", move || {
            for _ in 0..=queue::MAX_WAITING {
                queue.push(Came::End(End::Stopped), 0);
            }
            done.send(()).unwrap();
        })
        .unwrap();
        // One too many: it waits.
        assert!(is_done.recv_timeout(CHECK).is_err());
        drop(client);
        assert!(is_done.recv_timeout(Duration::from_secs(20)).is_ok());
    }

    #[test]
    fn a_time_without_limit_is_one() {
        let mut client = alone();
        let forever = client.ask("m", json!({}), None);
        let long = client.ask("m", json!({}), Some(Duration::MAX));
        assert_eq!(client.waiting[&forever], None);
        assert_eq!(client.waiting[&long], None);
        answer(&client, long);
        let next = client.next(Duration::MAX);
        assert!(matches!(next, Some(Incoming::Answer { id, .. }) if id == long));
    }

    #[test]
    fn an_agent_held_back_is_not_late() {
        let mut client = alone();
        let within = Duration::from_millis(100);
        let id = client.ask("m", json!({}), Some(within));
        let now = Instant::now();
        let notice = Incoming::Notice {
            method: "m".into(),
            params: Value::Null,
        };
        // It waited a second for room: what is behind it came that much
        // later than it was written.
        let next = |item, came, held| Next { item, came, held };
        let second = Duration::from_secs(1);
        // Asked half a second later: only the rest of that time counts.
        let late = Limit {
            asked: now + second / 2,
            until: now + second,
            within: second / 2,
        };
        client.waiting.insert(99, Some(late));
        client.take(next(Came::Other(notice), now, second));
        assert_eq!(client.waiting[&99].unwrap().until, now + second * 3 / 2);
        let read = Came::Answer(Some(id), Ok(Value::Null));
        client.take(next(read, now + second, Duration::ZERO));
        let result = Ok(Value::Null);
        assert_eq!(
            client.ready.pop_back(),
            Some(Incoming::Answer { id, result })
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_number_of_a_stopped_agent_stays_its_own_until_it_is_let_go() {
        use rustix::process::{Pid, test_kill_process};
        let leash = Leash::default();
        leash.start(&mut Command::new("true")).unwrap();
        let pid = match &*leash.0.lock().unwrap() {
            Held::Running(child) => Pid::from_child(child),
            _ => panic!("not running"),
        };
        while !leash.is_stopped() {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Reaped, its number could be that of another program, and what is
        // stopped by this number would be that one.
        assert!(leash.is_stopped() && test_kill_process(pid).is_ok());
        leash.kill();
        assert!(test_kill_process(pid).is_err());
    }

    #[test]
    fn a_canonical_path_of_windows_is_given_as_usual() {
        for (given, expected) in [
            (r"\\?\C:\Nora\app", r"C:\Nora\app"),
            (r"\\?\UNC\host\share\app", r"\\host\share\app"),
            (r"C:\Nora", r"C:\Nora"),
        ] {
            let expected = if cfg!(windows) { expected } else { given };
            assert_eq!(
                vyron_core::process::plain(std::path::Path::new(given)),
                std::path::Path::new(expected)
            );
        }
    }

    #[test]
    fn an_agent_needs_full_paths() {
        let here = std::env::temp_dir();
        for (program, folder) in [
            (PathBuf::from("agent"), here.clone()),
            (PathBuf::from("./agent"), here.clone()),
            (here.join("agent"), PathBuf::from("project")),
        ] {
            let launch = Launch {
                program,
                folder,
                ..Launch::default()
            };
            let error = Client::start(&launch, &Leash::default()).err().unwrap();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        }
    }
}
