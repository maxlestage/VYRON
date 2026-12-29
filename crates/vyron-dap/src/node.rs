//! The debugger of JavaScript and TypeScript: Node itself. It does not speak
//! the protocol of the debuggers, but that of its inspector: this module
//! stands between them, so that nothing else has to be installed.
//!
//! Node starts with its inspector on a port of this computer, under a name
//! that only its error output tells: whoever knows that name can have the
//! program run anything. The program waits before its first line, the
//! breakpoints are set, and it goes on.
//!
//! What was made from another file, as the output of the compiler of
//! TypeScript, says so in a source map (see `maps`): the breakpoints and the
//! calls are those of the file the person wrote.
//!
//! In the container of a project, that port is one of there: a second Node,
//! started beside the first, hands on what is said.

mod maps;
pub(crate) mod reach;
mod ready;
mod socket;
mod values;

pub(crate) use ready::{numbers, prepare};

use crate::Incoming;
use crate::adapters::Plan;
use crate::attach::Held;
use maps::Map;
use serde_json::{Map as Fields, Value, json};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use vyron_core::process::{self, Here, Sides, Tie};
use vyron_platform_core::TaskId;

/// The one thread that is debugged.
const THREAD: i64 = 1;

/// How many values of a list are read at once.
const MANY: usize = 1000;

/// How long Node has to leave once told.
const GRACE: Duration = Duration::from_secs(2);

/// How long what it wrote last is waited for, once it left: a program it
/// started may hold its output open.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// What lets Node start its program.
const GO: &str = "Runtime.runIfWaitingForDebugger";

/// How long Node has to start it before it is told again.
const AGAIN: Duration = Duration::from_millis(100);

/// Closes the inspector that VYRON had opened, once nobody speaks to it: it
/// waits for that, and the program with it. A session that comes before it
/// is closed keeps it open: see [`reach`]. Whoever came while the program
/// computed is heard first, hence the second wait: an inspector closed on
/// someone, then opened again, now and then takes the program with it.
const LAST: &str = "globalThis.__vyronCloses = setTimeout(() => {\
    globalThis.__vyronCloses = setTimeout(() => {\
        globalThis.__vyronCloses = 'now';\
        process.getBuiltinModule?.('inspector').close();\
        delete globalThis.__vyronCloses; }, 50).unref(); }, 200).unref()";

/// The function by which the breakpoints speak, among what the program can
/// name.
const SAYS: &str = "__vyronSays";

/// What the module gives to each file of `require`, as if they were its own
/// variables.
const GIVEN: [&str; 5] = ["exports", "require", "module", "__filename", "__dirname"];

/// Hands on what is said to the inspector that listens on the port given.
pub(crate) const RELAY: &str = "const s = require('net').connect(+process.argv[1], '127.0.0.1'); \
    process.stdin.pipe(s); s.pipe(process.stdout); \
    s.on('error', () => {}); s.on('close', () => process.stdin.destroy())";

/// The container where the program runs.
struct Away {
    sides: Arc<Sides>,
    /// What its commands are known by there.
    mark: String,
}

impl Away {
    fn of(sides: &Arc<Sides>) -> std::io::Result<Away> {
        Ok(Away {
            sides: sides.clone(),
            mark: TaskId::random().map_err(std::io::Error::other)?.to_string(),
        })
    }

    /// What runs these words there.
    fn command(
        &self,
        words: &[&str],
        folder: &Path,
        env: &[(OsString, Option<OsString>)],
    ) -> std::io::Result<Command> {
        let words = words.iter().map(|w| crate::there::word(w));
        let line = format!("exec {}", words.collect::<Vec<_>>().join(" "));
        self.sides.command(&line, folder, env, &self.mark)
    }

    /// The file of here that an address of there names.
    fn path_of(&self, url: &str) -> Option<PathBuf> {
        let text = text_of(url);
        match text.starts_with('/').then(|| self.sides.here(&text))?? {
            Here::InProject(path) => Some(real(&path)),
            Here::OnShelf(path) => Some(path),
        }
    }

    fn end(&self) {
        self.sides.room().end(&self.mark);
    }

    /// What hands on to what listens on this port there, and its two ends.
    fn relay(&self, port: u16, folder: &Path) -> std::io::Result<(Relay, ChildStdin, ChildStdout)> {
        // What the project asks of every Node is not for this one.
        let env = [("NODE_OPTIONS".into(), None)];
        let port = port.to_string();
        let mut command = self.command(&["node", "-e", RELAY, &port], folder, &env)?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let (mut child, tie) = process::start(&mut command)?;
        let ends = child.stdin.take().zip(child.stdout.take());
        let relay = Relay(Some((child, tie)));
        let (input, output) = ends.ok_or_else(unreached)?;
        Ok((relay, input, output))
    }
}

/// What hands on to an inspector of there: it goes with this.
struct Relay(Option<(Child, Tie)>);

impl Relay {
    /// Lets it hand on what was said last, then calls `after`.
    fn leave(mut self, after: impl FnOnce() + Send + 'static) {
        match self.0.take() {
            Some((child, tie)) => process::let_go_then(child, tie, GRACE, move |_| after()),
            None => after(),
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        if let Some((child, tie)) = self.0.take() {
            process::let_go(child, tie, Duration::ZERO);
        }
    }
}

fn unreached() -> std::io::Error {
    std::io::Error::other("the inspector cannot be reached")
}

/// The path in an address, or the address as it is.
fn text_of(url: &str) -> String {
    match url.strip_prefix("file://") {
        Some(rest) => {
            let rest = rest.split(['?', '#']).next().unwrap_or(rest);
            maps::plain(rest)
        }
        None => url.to_owned(),
    }
}

/// The file of an address, `file:///shop/a%20b.js` or a path; none when it
/// is not a file.
fn path_of(url: &str) -> Option<PathBuf> {
    let text = text_of(url);
    // `/C:/shop/a.js`
    let text = match text.strip_prefix('/') {
        Some(rest) if cfg!(windows) && rest.get(1..2) == Some(":") => rest.replace('/', "\\"),
        _ => text,
    };
    let path = PathBuf::from(text);
    path.is_absolute().then_some(path)
}

/// The expression that finds a file by its path or by its address, whatever
/// letters are written with a `%` there.
fn pattern_of(text: &str, windows: bool) -> String {
    let mut out = String::from("^(?:file:///?)?");
    for (at, c) in text.char_indices() {
        match c {
            '/' | '\\' if windows => out.push_str(r"[\\/]"),
            // `file://` and the first `/` of the path.
            '/' if at == 0 => out.push_str("/?"),
            '/' | '-' | '_' => out.push(c),
            c if c.is_ascii_alphanumeric() => out.push(c),
            c => {
                let mut bytes = [0u8; 4];
                let coded = c.encode_utf8(&mut bytes).bytes();
                let coded: String = coded.map(|b| format!("%{b:02X}")).collect();
                let plain = if c.is_ascii() {
                    format!("\\x{:02x}", c as u32)
                } else {
                    c.to_string()
                };
                out.push_str(&format!("(?:{plain}|{coded})"));
            }
        }
    }
    out.push_str(r"(?:\?.*)?$");
    out
}

/// An address in an expression, as it is written.
fn literal(url: &str) -> String {
    let mut out = String::new();
    for c in url.chars() {
        if c.is_ascii_punctuation() {
            out.push_str(&format!("\\x{:02x}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// What comes to the bridge.
enum Said {
    /// VYRON asks something.
    Asked(Value),
    /// VYRON asks nothing more: the session is over.
    Over,
    /// The inspector is there.
    Listens(String),
    /// What stands before it answered, in the container.
    Reached(std::io::Result<socket::Writer>),
    /// A message of the inspector.
    Node(Value),
    /// The inspector hung up.
    HungUp,
    /// The program wrote something: on which output.
    Wrote(&'static str, String),
    /// One of its outputs is closed.
    Closed,
}

/// What an answer of the inspector is for.
enum For {
    /// Nothing depends on it.
    Nothing,
    /// The answer to this request, as it is.
    Request(Value),
    /// The program started for good.
    Started(Value),
    /// The breakpoint of this number was set, or not.
    Point(i64),
    /// The condition of this breakpoint can be read, or not.
    Readable(i64),
    /// Part of the values that a request waits for.
    Values(i64),
    /// The value of an expression.
    Evaluated(Value),
    /// The breakpoint on the first line of every file.
    Entry,
    /// Where a step comes back to.
    Back,
}

/// A breakpoint.
#[derive(Debug, Clone)]
struct Point {
    /// Its number, for VYRON.
    id: i64,
    /// Its file, as VYRON names it.
    file: PathBuf,
    /// Its line, from 0.
    line: u32,
    condition: String,
    hits: u32,
    says: String,
    /// It has a place in the program.
    placed: bool,
    /// Why it cannot have one.
    why: String,
}

/// The answer to `setBreakpoints` that waits for the inspector.
struct Setting {
    request: Value,
    points: Vec<i64>,
    /// How many answers are still to come.
    left: usize,
}

/// The answer to `variables` that waits for the inspector.
struct Reading {
    request: Value,
    found: Vec<Value>,
    left: usize,
    /// How many values were left out.
    more: usize,
}

/// What has something inside.
#[derive(Clone)]
enum Inside {
    /// The variables of a call: these objects, and these values with them.
    Scope(Vec<Value>, Vec<(&'static str, Value)>),
    /// A value.
    Object(Value),
}

/// A call of the program, where it is stopped.
struct Call {
    name: String,
    file: Option<PathBuf>,
    /// What to say of a place that is no file.
    place: String,
    line: u32,
    column: u32,
    /// What the inspector says of it; none for what led there long ago.
    frame: Option<Value>,
}

/// A script that runs, known by its number.
struct Script {
    url: String,
    path: Option<PathBuf>,
    map: Option<Map>,
}

/// Between VYRON and the inspector.
struct Bridge<T: FnMut(Incoming)> {
    tell: T,
    /// Where to speak to the inspector.
    to: Option<socket::Writer>,
    /// What is debugged runs in a thread that the program starts, and not in
    /// its first one: so do the tests of Vitest.
    beside: bool,
    /// That thread, once it is there.
    thread: Option<String>,
    /// Requests that came before the inspector did.
    early: Vec<Value>,
    calls: HashMap<i64, For>,
    next: i64,
    /// The folder of the project: as the person has it open, and as it is on
    /// the disk.
    folder: (PathBuf, PathBuf),
    /// The files VYRON named, by their place on the disk.
    named: HashMap<PathBuf, PathBuf>,
    scripts: HashMap<String, Script>,
    points: Vec<Point>,
    /// The breakpoint of each one the inspector knows; true for those set by
    /// the name of the file.
    known: HashMap<String, (i64, bool)>,
    settings: Vec<Setting>,
    readings: HashMap<i64, Reading>,
    insides: HashMap<i64, Inside>,
    /// Grows with each number given.
    numbers: i64,
    stack: Vec<Call>,
    /// The numbers of the calls of the stack start here.
    first_call: i64,
    paused: bool,
    /// The person asked for a step, which goes on.
    stepping: bool,
    /// The breakpoint on the first line of every file, see `watch`: it is
    /// wanted there, and its name once it is known.
    entry: (bool, Option<String>),
    /// How many times the program stopped there, for each file.
    entered: HashMap<String, u32>,
    /// The breakpoint whose condition just failed, and why.
    refused: Option<(i64, String)>,
    asked_to_pause: bool,
    /// The program itself, among what the inspector tells of.
    context: Option<String>,
    /// When Node was last told to go.
    told: Option<Instant>,
    /// The program is there, past what Node does first.
    began: bool,
    /// It was told to go, or left by itself.
    over: bool,
    /// The person ends it.
    ends: bool,
    /// The program ran before the session, and goes on after it: whether its
    /// inspector is then closed.
    attached: Option<bool>,
    /// The program runs in the container of its project.
    away: Option<Away>,
    /// What hands on to its inspector there.
    relay: Option<Relay>,
}

/// Starts Node and what stands between it and VYRON. `asked` gives the
/// requests; what comes goes to `tell`, which gives false once nobody
/// listens.
pub(crate) fn start(
    plan: &Plan,
    asked: Receiver<Value>,
    mut tell: impl FnMut(Incoming) + Send + 'static,
) -> std::io::Result<()> {
    if let Some(url) = plan.launch["inspector"].as_str() {
        return join(plan, url.to_owned(), asked, tell);
    }
    let away = plan.there.as_ref().map(Away::of).transpose()?;
    let launch = match &plan.there {
        Some(sides) => {
            let launch = json!({ "arguments": plan.launch });
            crate::names::to_there(sides, launch)["arguments"].take()
        }
        None => plan.launch.clone(),
    };
    let texts = |list: &str| {
        let list = launch[list].as_array().into_iter().flatten();
        list.filter_map(Value::as_str).collect::<Vec<_>>()
    };
    let mut words = vec!["--inspect-brk=127.0.0.1:0", "--inspect-publish-uid=stderr"];
    words.extend(texts("nodeArgs"));
    words.push(launch["program"].as_str().unwrap_or_default());
    words.extend(texts("args"));
    let program = &plan.adapter.program;
    let mut command = match &away {
        Some(away) => {
            let program = program.to_string_lossy();
            words.insert(0, &program);
            away.command(&words, &plan.cwd, &[])?
        }
        None => {
            let mut command = Command::new(program);
            command.args(words).current_dir(process::plain(&plan.cwd));
            command
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process::no_window(&mut command);
    let (mut child, tie) = process::start(&mut command)?;
    let (say, said) = channel();
    let read = (|| {
        let none = || std::io::Error::other("its pipes could not be opened");
        let stdout = child.stdout.take().ok_or_else(none)?;
        let stderr = child.stderr.take().ok_or_else(none)?;
        read_output(stdout, say.clone())?;
        read_errors(stderr, say.clone())?;
        pass_on(asked, say.clone())
    })();
    if let Err(e) = read {
        process::let_go(child, tie, Duration::ZERO);
        return Err(e);
    }
    let cwd = plan.cwd.clone();
    let beside = plan.launch["beside"] == true;
    thread("vyron-node", move || {
        let real = real(&cwd);
        let mut bridge = Bridge::new(&mut tell, (cwd, real), beside);
        bridge.away = away;
        bridge.run(&said, &say, child, tie);
        tell(Incoming::Closed(String::new()));
    })
}

/// The same with a program that runs, whose inspector is at `url`.
fn join(
    plan: &Plan,
    url: String,
    asked: Receiver<Value>,
    mut tell: impl FnMut(Incoming) + Send + 'static,
) -> std::io::Result<()> {
    let (say, said) = channel();
    pass_on(asked, say.clone())?;
    let cwd = plan.cwd.clone();
    let closes = plan.launch["closes"] == true;
    let away = plan.there.as_ref().map(Away::of).transpose()?;
    let held = Held::of(plan);
    thread("vyron-node", move || {
        let real = real(&cwd);
        let mut bridge = Bridge::new(&mut tell, (cwd, real), false);
        bridge.attached = Some(closes);
        // It is past what Node does first.
        bridge.began = true;
        bridge.away = away;
        bridge.follow(&url, &said, &say, held);
        tell(Incoming::Closed(String::new()));
    })
}

/// Hands on what VYRON asks, until it asks nothing more.
fn pass_on(asked: Receiver<Value>, to: Sender<Said>) -> std::io::Result<()> {
    thread("vyron-node-asked", move || {
        for request in asked {
            if to.send(Said::Asked(request)).is_err() {
                return;
            }
        }
        let _ = to.send(Said::Over);
    })
}

fn thread(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(run)
        .map(drop)
}

/// A file as it is on the disk, which is what Node calls it.
fn real(path: &Path) -> PathBuf {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    process::plain(&real)
}

/// Reads what the program writes, as it comes.
fn read_output(mut from: impl Read + Send + 'static, to: Sender<Said>) -> std::io::Result<()> {
    thread("vyron-node-stdout", move || {
        let mut bytes = [0u8; 8192];
        // The start of a letter whose end comes next.
        let mut held: Vec<u8> = Vec::new();
        while let Ok(n @ 1..) = from.read(&mut bytes) {
            held.extend(&bytes[..n]);
            let whole = match std::str::from_utf8(&held) {
                Err(e) if e.error_len().is_none() => e.valid_up_to(),
                _ => held.len(),
            };
            let text = String::from_utf8_lossy(&held[..whole]).into_owned();
            held.drain(..whole);
            if !text.is_empty() && to.send(Said::Wrote("stdout", text)).is_err() {
                return;
            }
        }
        let _ = to.send(Said::Closed);
    })
}

/// Reads its errors, among which Node says where its inspector is.
fn read_errors(from: impl Read + Send + 'static, to: Sender<Said>) -> std::io::Result<()> {
    thread("vyron-node-stderr", move || {
        let mut from = BufReader::new(from);
        let (mut listens, mut line) = (false, Vec::new());
        while let Ok(1..) = from.read_until(b'\n', &mut line) {
            let text = String::from_utf8_lossy(&line).into_owned();
            line.clear();
            let url = text.trim_end().strip_prefix("Debugger listening on ");
            let said = match url {
                Some(url) if !listens => {
                    listens = true;
                    Said::Listens(url.to_owned())
                }
                _ if is_of_inspector(&text) => continue,
                _ => Said::Wrote("stderr", text),
            };
            if to.send(said).is_err() {
                return;
            }
        }
        let _ = to.send(Said::Closed);
    })
}

/// Whether a line is a word of the inspector for whoever debugs by hand.
fn is_of_inspector(line: &str) -> bool {
    let line = line.trim_end();
    line.starts_with("For help, see: https://nodejs.org/")
        || line.starts_with("Debugger ending on ws://")
        || line == "Debugger attached."
        || line == "Waiting for the debugger to disconnect..."
}

/// Tells each message of the inspector, until it hangs up.
fn read(mut reader: socket::Reader, to: &Sender<Said>) {
    while let Some(text) = reader.next() {
        if let Ok(message) = serde_json::from_str(&text)
            && to.send(Said::Node(message)).is_err()
        {
            return;
        }
    }
    let _ = to.send(Said::HungUp);
}

impl<T: FnMut(Incoming)> Bridge<T> {
    fn new(tell: T, folder: (PathBuf, PathBuf), beside: bool) -> Self {
        Bridge {
            tell,
            to: None,
            beside,
            thread: None,
            early: Vec::new(),
            calls: HashMap::new(),
            next: 1,
            folder,
            named: HashMap::new(),
            scripts: HashMap::new(),
            points: Vec::new(),
            known: HashMap::new(),
            settings: Vec::new(),
            readings: HashMap::new(),
            insides: HashMap::new(),
            numbers: 0,
            stack: Vec::new(),
            first_call: 0,
            paused: false,
            stepping: false,
            entry: (false, None),
            entered: HashMap::new(),
            refused: None,
            asked_to_pause: false,
            context: None,
            told: None,
            began: false,
            over: false,
            ends: false,
            attached: None,
            away: None,
            relay: None,
        }
    }

    /// Goes on until the program is gone.
    fn run(mut self, said: &Receiver<Said>, say: &Sender<Said>, mut child: Child, tie: Tie) {
        let mut open = 2;
        let mut left: Option<(i64, Instant)> = None;
        loop {
            let next = said.recv_timeout(Duration::from_millis(50));
            match next {
                Ok(Said::Over) => {
                    self.hang_up();
                    let (away, relay) = (self.away.take(), self.relay.take());
                    process::let_go_then(child, tie, GRACE, move |_| {
                        // What is there can outlive what was started here
                        // for it.
                        if let Some(away) = away {
                            away.end();
                        }
                        drop(relay);
                    });
                    return;
                }
                Ok(Said::Listens(url)) if self.away.is_some() => {
                    if let Err(e) = self.reach(url, say) {
                        self.reached(Err(e));
                    }
                }
                Ok(Said::Listens(url)) => self.connect(&url, say),
                Ok(Said::Reached(writer)) => self.reached(writer),
                Ok(Said::Asked(request)) => self.asked(request),
                Ok(Said::Node(message)) => self.heard(message),
                Ok(Said::HungUp) => self.to = None,
                Ok(Said::Wrote(category, output)) => {
                    self.event("output", json!({ "category": category, "output": output }));
                }
                Ok(Said::Closed) => open -= 1,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.tell_again();
            if std::mem::take(&mut self.ends) && left.is_none() {
                match &self.away {
                    Some(away) => away.end(),
                    None => process::kill_tree(&mut child),
                }
            }
            if left.is_none()
                && let Ok(Some(status)) = child.try_wait()
            {
                left = Some((code(status), Instant::now()));
            }
            if let Some((code, at)) = left
                && (open == 0 || at.elapsed() > LAST_WORDS)
            {
                for request in std::mem::take(&mut self.early) {
                    self.refuse(&request, "Node left");
                }
                self.event("exited", json!({ "exitCode": code }));
                self.event("terminated", json!({}));
                break;
            }
        }
        drop(tie);
        self.to = None;
        if let Some(relay) = self.relay.take() {
            relay.leave(|| ());
        }
    }

    /// Goes on until the program that ran before is let go, or gone.
    fn follow(mut self, url: &str, said: &Receiver<Said>, say: &Sender<Said>, held: Held) {
        // What stands before the inspector there takes a moment to answer.
        let mut comes = self.away.is_some();
        match comes.then(|| self.reach(url.to_owned(), say)) {
            None => self.connect(url, say),
            Some(Ok(())) => {}
            Some(Err(e)) => {
                comes = false;
                self.reached(Err(e));
            }
        }
        while comes || self.to.is_some() {
            match said.recv() {
                Ok(Said::Reached(writer)) => {
                    comes = false;
                    self.reached(writer);
                }
                Ok(Said::Over) | Err(_) if comes => break,
                Ok(Said::Asked(request)) => self.asked(request),
                Ok(Said::Node(message)) => self.heard(message),
                Ok(Said::HungUp) => self.to = None,
                Ok(Said::Over) | Err(_) => self.hang_up(),
                Ok(_) => {}
            }
        }
        for request in std::mem::take(&mut self.early) {
            self.refuse(&request, "Node left");
        }
        if let Some((away, relay)) = self.away.take().zip(self.relay.take()) {
            relay.leave(move || {
                away.end();
                drop(held);
            });
        }
        self.event("terminated", json!({}));
    }

    /// Node forgets that it was told to go when it was not waiting yet, and
    /// then waits for ever: it is told until the program is there.
    fn tell_again(&mut self) {
        if !self.began
            && !self.over
            && self.to.is_some()
            && self.told.is_some_and(|at| at.elapsed() > AGAIN)
        {
            self.told = Some(Instant::now());
            self.call(GO, json!({}), For::Nothing);
        }
    }

    fn event(&mut self, event: &str, body: Value) {
        (self.tell)(Incoming::Event {
            event: event.to_owned(),
            body,
        });
    }

    fn respond(&mut self, request: &Value, result: Result<Value, String>) {
        (self.tell)(Incoming::Response {
            request_seq: request["seq"].as_i64().unwrap_or(0),
            command: request["command"].as_str().unwrap_or_default().to_owned(),
            result,
        });
    }

    fn answer(&mut self, request: &Value, body: Value) {
        self.respond(request, Ok(body));
    }

    fn refuse(&mut self, request: &Value, why: &str) {
        self.respond(request, Err(why.to_owned()));
    }

    /// Reaches the inspector.
    fn connect(&mut self, url: &str, say: &Sender<Said>) {
        let to = say.clone();
        let connected = socket::connect(url).and_then(|(reader, writer)| {
            thread("vyron-node-read", move || read(reader, &to))?;
            Ok(writer)
        });
        self.reached(connected);
    }

    /// The same in the container, by a Node of there. It takes a moment,
    /// during which the session can end: [`Said::Reached`] tells its end.
    fn reach(&mut self, url: String, say: &Sender<Said>) -> std::io::Result<()> {
        let away = self.away.as_ref().ok_or_else(unreached)?;
        let (at, _) = socket::place(&url).ok_or_else(unreached)?;
        let (relay, input, output) = away.relay(at.port(), &self.folder.0)?;
        self.relay = Some(relay);
        let to = say.clone();
        thread("vyron-node-read", move || {
            match socket::through(&url, input, output) {
                Ok((reader, writer)) => {
                    if to.send(Said::Reached(Ok(writer))).is_ok() {
                        read(reader, &to);
                    }
                }
                Err(e) => {
                    let _ = to.send(Said::Reached(Err(e)));
                }
            }
        })
    }

    /// The inspector answers, or cannot be reached.
    fn reached(&mut self, connected: std::io::Result<socket::Writer>) {
        match connected {
            Ok(writer) => self.to = Some(writer),
            Err(e) => {
                for request in std::mem::take(&mut self.early) {
                    self.refuse(&request, &e.to_string());
                }
                return;
            }
        }
        // What the program runs beside itself would wait for a debugger too.
        let beside = json!({ "waitForDebuggerOnStart": self.beside });
        self.call("NodeWorker.enable", beside, For::Nothing);
        if self.beside {
            // Only to know when it ends, and to let it start.
            self.call("Runtime.enable", json!({}), For::Nothing);
            self.call(GO, json!({}), For::Nothing);
            self.told = Some(Instant::now());
        } else {
            self.begin();
        }
    }

    /// What is debugged is there: it waits to be told where to stop.
    fn begin(&mut self) {
        self.told = None;
        self.call("Runtime.enable", json!({}), For::Nothing);
        self.call("Debugger.enable", json!({}), For::Nothing);
        self.call("Runtime.addBinding", json!({ "name": SAYS }), For::Nothing);
        // The inside of Node is not gone through step by step.
        let own = json!({ "patterns": ["^node:"] });
        self.call("Debugger.setBlackboxPatterns", own, For::Nothing);
        let deep = json!({ "maxDepth": 16 });
        self.call("Debugger.setAsyncCallStackDepth", deep, For::Nothing);
        self.event("initialized", json!({}));
        for request in std::mem::take(&mut self.early) {
            self.asked(request);
        }
    }

    /// Asks the inspector something.
    fn call(&mut self, method: &str, params: Value, what: For) {
        let id = self.next;
        self.next += 1;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(thread) = &self.thread
            && !method.starts_with("NodeWorker.")
        {
            let inside = json!({ "sessionId": thread, "message": message.to_string() });
            let method = "NodeWorker.sendMessageToWorker";
            // A number no other call has: its answer is that of nothing.
            message = json!({ "id": -id, "method": method, "params": inside });
        }
        let said = self.to.as_mut().map(|to| to.say(&message.to_string()));
        if matches!(said, Some(Ok(()))) {
            self.calls.insert(id, what);
        } else {
            self.answered(what, Err("Node left".to_owned()));
        }
    }

    /// Node ends its program once nobody listens to its inspector.
    fn hang_up(&mut self) {
        self.over = true;
        if let Some(closes) = self.attached {
            // Nothing of VYRON stays in it.
            let mut last = format!("delete globalThis.{SAYS};");
            if closes {
                last.push_str(LAST);
            }
            let last = json!({ "expression": last, "silent": true });
            self.call("Runtime.evaluate", last, For::Nothing);
        }
        if let Some(mut to) = self.to.take() {
            to.close();
        }
    }

    /// VYRON asks something.
    fn asked(&mut self, request: Value) {
        let command = request["command"].as_str().unwrap_or_default().to_owned();
        let arguments = request["arguments"].clone();
        match command.as_str() {
            "initialize" => {
                let able = json!({
                    "supportsConfigurationDoneRequest": true,
                    "supportsConditionalBreakpoints": true,
                    "supportsHitConditionalBreakpoints": true,
                    "supportsLogPoints": true,
                    "exceptionBreakpointFilters": [
                        { "filter": "raised", "label": "Raised", "default": false },
                        { "filter": "uncaught", "label": "Uncaught", "default": true },
                    ],
                });
                self.answer(&request, able);
            }
            "disconnect" => {
                self.answer(&request, json!({}));
                self.ends = true;
                self.hang_up();
            }
            _ if self.over => self.refuse(&request, "the program ended"),
            _ if self.to.is_none() || (self.beside && self.thread.is_none()) => {
                self.early.push(request);
            }
            "launch" | "attach" => self.answer(&request, json!({})),
            "setBreakpoints" => self.set_points(request),
            "setExceptionBreakpoints" => {
                let filters = arguments["filters"].as_array();
                let has = |name: &str| filters.is_some_and(|f| f.iter().any(|f| f == name));
                let state = match (has("raised"), has("uncaught")) {
                    (true, _) => "all",
                    (_, true) => "uncaught",
                    _ => "none",
                };
                let state = json!({ "state": state });
                self.call(
                    "Debugger.setPauseOnExceptions",
                    state,
                    For::Request(request),
                );
            }
            "configurationDone" => {
                self.call(GO, json!({}), For::Started(request));
                self.told = Some(Instant::now());
            }
            "threads" => {
                let all = json!({ "threads": [{ "id": THREAD, "name": "main" }] });
                self.answer(&request, all);
            }
            "stackTrace" => {
                let stack = self.stack_trace(&arguments);
                self.fetch();
                self.answer(&request, stack);
            }
            "scopes" => {
                let scopes = self.scopes(&arguments);
                self.answer(&request, scopes);
            }
            "variables" => self.variables(request),
            "evaluate" => self.evaluate(request),
            "continue" => self.go("Debugger.resume", request),
            "next" => self.go("Debugger.stepOver", request),
            "stepIn" => self.go("Debugger.stepInto", request),
            "stepOut" => self.go("Debugger.stepOut", request),
            "pause" => {
                self.asked_to_pause = true;
                self.call("Debugger.pause", json!({}), For::Request(request));
            }
            _ => self.refuse(&request, &format!("Node knows no {command}")),
        }
    }

    /// The program goes on, as asked.
    fn go(&mut self, method: &str, request: Value) {
        if !self.paused {
            self.refuse(&request, "the program is not stopped");
            return;
        }
        self.stepping = method != "Debugger.resume";
        if self.stepping {
            // It would stop in the files that the step goes over.
            self.watch_no_more();
        }
        self.leave_stop();
        self.call(method, json!({}), For::Request(request));
    }

    /// The program goes on: it was not the time to stop.
    fn go_on(&mut self) {
        self.leave_stop();
        self.call("Debugger.resume", json!({}), For::Nothing);
    }

    /// Has the program stop on the first line of each file it loads, as long
    /// as a breakpoint has no place: once a file made from another is there,
    /// its breakpoints must be set before it runs. Else, lets it run. Only as
    /// the program starts or goes on: V8 forgets a step under way when the
    /// breakpoints change.
    fn watch(&mut self) {
        let wanted = self.points.iter().any(|p| !p.placed && p.why.is_empty());
        if !wanted {
            self.watch_no_more();
        } else if !self.entry.0 && !self.stepping && !self.paused {
            let mut files = String::from(r"^(?!node:)(?!.*[\\/]node_modules[\\/])");
            // Where the first line is a loop, it would stop each time around.
            for (url, _) in self.entered.iter().filter(|(_, times)| **times > 2) {
                files.push_str(&format!("(?!{}$)", literal(url)));
            }
            self.entry = (true, None);
            let first = json!({ "urlRegex": files, "lineNumber": 0, "columnNumber": 0 });
            self.call("Debugger.setBreakpointByUrl", first, For::Entry);
        }
    }

    fn watch_no_more(&mut self) {
        if let (_, Some(name)) = std::mem::take(&mut self.entry) {
            let gone = json!({ "breakpointId": name });
            self.call("Debugger.removeBreakpoint", gone, For::Nothing);
        }
    }

    /// The program stopped on the first line of a file, where nothing was
    /// asked.
    fn enters(&mut self, script: &str) {
        if let Some(script) = self.scripts.get(script) {
            let times = self.entered.entry(script.url.clone()).or_insert(0);
            *times += 1;
            if *times == 3 {
                self.watch_no_more();
            }
        }
        self.go_on();
    }

    fn leave_stop(&mut self) {
        self.paused = false;
        self.stack.clear();
        self.insides.clear();
        let shown = json!({ "objectGroup": "vyron" });
        self.call("Runtime.releaseObjectGroup", shown, For::Nothing);
        self.watch();
    }

    fn number(&mut self) -> i64 {
        self.numbers += 1;
        self.numbers
    }

    /// The breakpoints of a file, all of them, in the place of those it had.
    fn set_points(&mut self, request: Value) {
        let arguments = &request["arguments"];
        let file = PathBuf::from(arguments["source"]["path"].as_str().unwrap_or_default());
        let on_disk = real(&file);
        self.named.insert(on_disk.clone(), file.clone());
        let (old, others) = std::mem::take(&mut self.points)
            .into_iter()
            .partition::<Vec<_>, _>(|p| p.file == file);
        self.points = others;
        let gone: HashSet<i64> = old.iter().map(|p| p.id).collect();
        let named: Vec<String> = (self.known.iter())
            .filter(|(_, (id, _))| gone.contains(id))
            .map(|(name, _)| name.clone())
            .collect();
        for name in named {
            self.known.remove(&name);
            let gone = json!({ "breakpointId": name });
            self.call("Debugger.removeBreakpoint", gone, For::Nothing);
        }
        let asked = arguments["breakpoints"].as_array().cloned();
        let mut points = Vec::new();
        for asked in asked.unwrap_or_default() {
            let text = |key: &str| asked[key].as_str().unwrap_or_default().to_owned();
            let line = asked["line"].as_u64().unwrap_or(1).saturating_sub(1);
            let mut point = Point {
                id: self.number(),
                file: file.clone(),
                line: u32::try_from(line).unwrap_or(u32::MAX),
                condition: text("condition"),
                hits: text("hitCondition").parse().unwrap_or(0),
                says: text("logMessage"),
                placed: false,
                why: String::new(),
            };
            // The same as before, set again because of another one: what it
            // counts goes on.
            let same = |p: &&Point| {
                (p.line, &p.condition, p.hits) == (point.line, &point.condition, point.hits)
            };
            if let Some(before) = old.iter().find(same) {
                point.id = before.id;
            }
            points.push(point);
        }
        self.settings.push(Setting {
            request,
            points: points.iter().map(|p| p.id).collect(),
            left: points
                .iter()
                .map(|p| 1 + usize::from(!p.condition.is_empty()))
                .sum(),
        });
        self.points.extend(points.iter().cloned());
        let pattern = self.pattern(&file, &on_disk);
        for point in &points {
            if !point.condition.is_empty() {
                let read = json!({
                    "expression": format!("({}\n)", point.condition),
                    "sourceURL": "", "persistScript": false,
                });
                self.call("Runtime.compileScript", read, For::Readable(point.id));
            }
            let place = json!({
                "urlRegex": pattern, "lineNumber": point.line,
                "condition": test_of(point),
            });
            self.call("Debugger.setBreakpointByUrl", place, For::Point(point.id));
        }
        // And in what was made from it, among what is loaded.
        let ids: Vec<i64> = points.iter().map(|p| p.id).collect();
        let made: Vec<String> = self
            .scripts
            .iter()
            .filter(|(_, s)| s.map.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        for script in made {
            self.place_in(&script, Some(&ids));
        }
        self.watch();
        self.settle();
    }

    /// Sets, in a script made from others, the breakpoints of those: all of
    /// them, or only these.
    fn place_in(&mut self, script: &str, only: Option<&[i64]>) {
        let Some(map) = self.scripts.get(script).and_then(|s| s.map.as_ref()) else {
            return;
        };
        let mut places = Vec::new();
        for (index, source) in map.sources.iter().enumerate() {
            let source = real(source);
            for point in &self.points {
                let wanted = only.is_none_or(|only| only.contains(&point.id));
                if wanted
                    && self.named.get(&source) == Some(&point.file)
                    && let Some((line, column)) = map.place_of(index, point.line)
                {
                    places.push((point.id, line, column, test_of(point)));
                }
            }
        }
        for (id, line, column, condition) in places {
            let place = json!({
                "location": { "scriptId": script, "lineNumber": line, "columnNumber": column },
                "condition": condition,
            });
            // It is the answer to nobody: `setBreakpoints` has its own.
            if let Some(setting) = self.settings.iter_mut().find(|s| s.points.contains(&id)) {
                setting.left += 1;
            }
            self.call("Debugger.setBreakpoint", place, For::Point(id));
        }
    }

    /// Answers the settings of breakpoints that are all known.
    fn settle(&mut self) {
        while let Some(at) = self.settings.iter().position(|s| s.left == 0) {
            let setting = self.settings.remove(at);
            let told = |id: &i64| {
                let point = self.points.iter().find(|p| p.id == *id);
                point.map_or(Value::Null, told)
            };
            let body =
                json!({ "breakpoints": setting.points.iter().map(told).collect::<Vec<_>>() });
            self.answer(&setting.request, body);
        }
    }

    /// An answer that the breakpoint `id` waited for.
    fn point_answered(&mut self, id: i64, result: &Result<Value, String>) {
        if let Ok(body) = result
            && let Some(name) = body["breakpointId"].as_str()
        {
            let places = body["locations"].as_array();
            // `setBreakpoint` gives the one place it was put.
            let direct = body["actualLocation"].is_object();
            self.known.insert(name.to_owned(), (id, !direct));
            let placed = places.into_iter().flatten().any(|place| {
                let script = place["scriptId"].as_str().unwrap_or_default();
                !self.is_made(script)
            });
            if direct || placed {
                self.placed(id);
            }
        }
        self.point_known(id);
    }

    fn point_known(&mut self, id: i64) {
        if let Some(setting) = self.settings.iter_mut().find(|s| s.points.contains(&id)) {
            setting.left = setting.left.saturating_sub(1);
        }
        self.settle();
    }

    /// Whether a script was made from another file: its lines are not those
    /// the person sees.
    fn is_made(&self, script: &str) -> bool {
        self.scripts.get(script).is_some_and(|s| s.map.is_some())
    }

    /// A breakpoint has a place: told, unless the answer that will say it is
    /// still to come.
    fn placed(&mut self, id: i64) {
        let waits = self.settings.iter().any(|s| s.points.contains(&id));
        let Some(point) = self.points.iter_mut().find(|p| p.id == id && !p.placed) else {
            return;
        };
        point.placed = true;
        if !waits {
            let body = json!({ "reason": "changed", "breakpoint": told(point) });
            self.event("breakpoint", body);
        }
        self.watch();
    }

    /// The inspector says something.
    fn heard(&mut self, message: Value) {
        if let Some(id) = message["id"].as_i64() {
            let result = match &message["error"]["message"] {
                Value::String(why) => Err(why.clone()),
                _ => Ok(message["result"].clone()),
            };
            if let Some(what) = self.calls.remove(&id) {
                self.answered(what, result);
            }
            return;
        }
        let params = &message["params"];
        match message["method"].as_str().unwrap_or_default() {
            "Debugger.scriptParsed" => self.loaded(params),
            "Debugger.breakpointResolved" => {
                let name = params["breakpointId"].as_str().unwrap_or_default();
                let script = params["location"]["scriptId"].as_str().unwrap_or_default();
                if let Some(&(id, by_name)) = self.known.get(name)
                    && !(by_name && self.is_made(script))
                {
                    self.placed(id);
                }
            }
            "Debugger.paused" => self.stopped(params),
            "Runtime.bindingCalled" if params["name"] == SAYS => {
                self.says(params["payload"].as_str().unwrap_or_default());
            }
            // The first thread, where the tests run.
            "NodeWorker.attachedToWorker" if self.beside && self.thread.is_none() => {
                let name = params["sessionId"].as_str().unwrap_or_default();
                self.thread = Some(name.to_owned());
                self.begin();
            }
            "NodeWorker.receivedMessageFromWorker"
                if params["sessionId"].as_str() == self.thread.as_deref() =>
            {
                let inside = params["message"].as_str().map(serde_json::from_str);
                if let Some(Ok(inside)) = inside {
                    self.heard(inside);
                }
            }
            "NodeWorker.attachedToWorker" => {
                let go = json!({ "id": 1, "method": GO });
                let go = json!({ "sessionId": params["sessionId"], "message": go.to_string() });
                self.call("NodeWorker.sendMessageToWorker", go, For::Nothing);
            }
            "Runtime.executionContextCreated" if self.context.is_none() => {
                let name = params["context"]["uniqueId"].as_str();
                self.context = Some(name.unwrap_or_default().to_owned());
            }
            "Runtime.executionContextDestroyed"
                if params["executionContextUniqueId"].as_str() == self.context.as_deref() =>
            {
                // The program ended: Node waits for this to leave.
                self.hang_up();
            }
            _ => {}
        }
    }

    /// A script is there, and has not run yet.
    fn loaded(&mut self, params: &Value) {
        let url = params["url"].as_str().unwrap_or_default();
        if url.starts_with("node:") {
            return;
        }
        let path = self.path_of(url);
        let named = params["sourceMapURL"].as_str().unwrap_or_default();
        let map = path
            .as_deref()
            .filter(|_| !named.is_empty())
            .and_then(|path| Map::of(path, named, &|url| self.path_of(url)));
        let id = params["scriptId"].as_str().unwrap_or_default().to_owned();
        let is_made = map.is_some();
        let named = path.as_ref().and_then(|path| self.named.get(path));
        let file = named.cloned();
        let script = Script {
            url: url.to_owned(),
            path,
            map,
        };
        self.scripts.insert(id.clone(), script);
        if is_made {
            // One made from a file of the same name, as it was loaded: the
            // lines asked for are not those of what runs.
            let its = |id: &i64| {
                let point = self.points.iter().find(|p| p.id == *id);
                point.is_some_and(|p| Some(&p.file) == file.as_ref())
            };
            let gone: Vec<String> = (self.known.iter())
                .filter(|(_, (id, by_name))| *by_name && its(id))
                .map(|(name, _)| name.clone())
                .collect();
            for name in gone {
                self.known.remove(&name);
                let gone = json!({ "breakpointId": name });
                self.call("Debugger.removeBreakpoint", gone, For::Nothing);
            }
            self.place_in(&id, None);
        }
    }

    /// The file of an address; none when it is not a file.
    fn path_of(&self, url: &str) -> Option<PathBuf> {
        match &self.away {
            Some(away) => away.path_of(url),
            None => path_of(url),
        }
    }

    /// The expression that finds a file, which VYRON names `file`.
    fn pattern(&self, file: &Path, on_disk: &Path) -> String {
        let Some(away) = &self.away else {
            return pattern_of(&on_disk.to_string_lossy(), cfg!(windows));
        };
        // A link of the project leads there to the same place as here.
        let shown = self.shown_in_folder(on_disk);
        let there = away.sides.there(&shown).or_else(|| away.sides.there(file));
        // Not there: no script has this name.
        pattern_of(&there.unwrap_or_else(|| "/dev/null".into()), false)
    }

    /// Brings from the container, to be read, the files of the calls that
    /// are not in the project.
    fn fetch(&self) {
        let Some(away) = &self.away else {
            return;
        };
        let files = self.stack.iter().filter_map(|call| call.file.as_deref());
        let brought = files.filter(|file| away.sides.is_brought(file));
        let names = brought.filter_map(|file| away.sides.there(file));
        away.sides.fetch(names.collect());
    }

    /// The name VYRON gives to a file of the disk.
    fn shown(&self, path: &Path) -> PathBuf {
        if let Some(named) = self.named.get(path) {
            return named.clone();
        }
        self.shown_in_folder(path)
    }

    fn shown_in_folder(&self, path: &Path) -> PathBuf {
        let (folder, on_disk) = &self.folder;
        match path.strip_prefix(on_disk) {
            Ok(rest) => folder.join(rest),
            Err(_) => path.to_path_buf(),
        }
    }

    /// Where a call is, in the file the person wrote.
    fn call_at(&self, name: &str, script: &str, url: &str, line: u32, column: u32) -> Call {
        let known = self.scripts.get(script);
        let made = known.and_then(|s| s.map.as_ref());
        let from = made.and_then(|map| map.source_of(line, column));
        let from = from.filter(|(path, _)| path.is_file());
        let (file, line, column) = match from {
            Some((path, line)) => (Some(self.shown(&real(path))), line, 0),
            None => {
                let path = known
                    .and_then(|s| s.path.clone())
                    .or_else(|| self.path_of(url));
                (path.map(|path| self.shown(&path)), line, column)
            }
        };
        Call {
            name: if name.is_empty() { "(anonymous)" } else { name }.to_owned(),
            file,
            place: url.to_owned(),
            line,
            column,
            frame: None,
        }
    }

    /// The program is stopped: for the person, or for something else.
    fn stopped(&mut self, params: &Value) {
        let number = |value: &Value| value.as_u64().and_then(|n| u32::try_from(n).ok());
        let reason = params["reason"].as_str().unwrap_or_default();
        self.paused = true;
        let empty = Vec::new();
        let frames = params["callFrames"].as_array().unwrap_or(&empty);
        let mut stack: Vec<Call> = frames
            .iter()
            .map(|frame| {
                let at = &frame["location"];
                let mut call = self.call_at(
                    frame["functionName"].as_str().unwrap_or_default(),
                    at["scriptId"].as_str().unwrap_or_default(),
                    frame["url"].as_str().unwrap_or_default(),
                    number(&at["lineNumber"]).unwrap_or(0),
                    number(&at["columnNumber"]).unwrap_or(0),
                );
                call.frame = Some(frame.clone());
                call
            })
            .collect();
        // What led there, before a promise or a timer.
        let mut led = &params["asyncStackTrace"];
        while led.is_object() && stack.len() < 200 {
            for frame in led["callFrames"].as_array().into_iter().flatten() {
                stack.push(self.call_at(
                    frame["functionName"].as_str().unwrap_or_default(),
                    frame["scriptId"].as_str().unwrap_or_default(),
                    frame["url"].as_str().unwrap_or_default(),
                    number(&frame["lineNumber"]).unwrap_or(0),
                    number(&frame["columnNumber"]).unwrap_or(0),
                ));
            }
            led = &led["parent"];
        }
        // The whole of a file is not a function.
        for call in &mut stack {
            let scope = call.frame.as_ref().map(|f| &f["scopeChain"][0]["type"]);
            let is_file = scope.is_some_and(|scope| scope == "module");
            if call.name == "(anonymous)" && is_file {
                call.name = "(module)".into();
            }
        }
        self.first_call = self.numbers + 1;
        self.numbers += stack.len() as i64;
        self.stack = stack;

        let paused = std::mem::take(&mut self.asked_to_pause);
        let mut stop = json!({ "threadId": THREAD, "allThreadsStopped": true });
        if matches!(reason, "exception" | "promiseRejection" | "OOM" | "assert") {
            let thrown = &params["data"];
            let said = thrown["description"].as_str().unwrap_or(reason);
            stop["reason"] = json!("exception");
            stop["text"] = json!(match thrown["subtype"].as_str() {
                Some("error") => values::error(said).to_owned(),
                _ if thrown.is_object() => values::text(thrown),
                _ => said.to_owned(),
            });
            self.stop_here(stop);
            return;
        }

        let script = frames.first().map(|f| &f["location"]["scriptId"]);
        let script = script.and_then(Value::as_str).unwrap_or_default();
        if !self.began && !self.is_of_node(script) {
            self.began = true;
            // What the program starts with the same options would wait for a
            // debugger that never comes. Asked before Node is ready, this
            // blocks it.
            let forget =
                "process.execArgv = process.execArgv.filter(a => !a.startsWith('--inspect'))";
            let forget = json!({ "expression": forget, "silent": true });
            self.call("Runtime.evaluate", forget, For::Nothing);
        }
        let hit: Vec<&str> = (params["hitBreakpoints"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect();
        let point = hit.iter().find_map(|name| {
            let &(id, by_name) = self.known.get(*name)?;
            // In what was made from another file, that line is not the one.
            (!(by_name && self.is_made(script))).then_some(id)
        });
        let stepped = self.stepping;
        if point.is_none() && !stepped && (!hit.is_empty() || reason == "Break on start") {
            // The first line of a file.
            self.enters(script);
            return;
        }
        if point.is_none() && stepped && self.is_of_node(script) {
            self.comes_back(frames);
            return;
        }
        stop["reason"] = json!(match point {
            None if stepped => "step",
            None if paused => "pause",
            // Or the word `debugger` in the program.
            _ => "breakpoint",
        });
        if let Some((id, why)) = self.refused.take()
            && let Some(point) = self
                .points
                .iter()
                .find(|p| Some(p.id) == point && p.id == id)
        {
            stop["refused"] = json!({ "line": point.line + 1, "why": why });
        }
        self.stop_here(stop);
    }

    /// Whether a script is part of Node itself.
    fn is_of_node(&self, script: &str) -> bool {
        !self.scripts.contains_key(script)
    }

    /// A step left a function that Node itself called: it goes on up to what
    /// comes after, in the nearest call that is of the program.
    fn comes_back(&mut self, frames: &[Value]) {
        let of_program = |frame: &&Value| {
            let script = frame["location"]["scriptId"].as_str();
            script.is_some_and(|script| !self.is_of_node(script))
        };
        let Some(frame) = frames.iter().find(of_program) else {
            self.stepping = false;
            self.go_on();
            return;
        };
        let mut after = frame["location"].clone();
        after["columnNumber"] = json!(after["columnNumber"].as_u64().unwrap_or(0) + 1);
        let next = json!({ "start": after, "restrictToFunction": true });
        self.call("Debugger.getPossibleBreakpoints", next, For::Back);
    }

    fn stop_here(&mut self, stop: Value) {
        self.stepping = false;
        self.event("stopped", stop);
    }

    /// A breakpoint has something to say.
    fn says(&mut self, payload: &str) {
        let mut parts = payload.splitn(3, ' ');
        let id = parts.next().and_then(|id| id.parse().ok());
        let (Some(id), Some(what)) = (id, parts.next()) else {
            return;
        };
        let text = parts.next().unwrap_or_default();
        let category = match what {
            "refused" => {
                self.refused = Some((id, text.to_owned()));
                return;
            }
            "says" => "console",
            _ => "stderr",
        };
        let output = json!({ "category": category, "output": format!("{text}\n") });
        self.event("output", output);
    }

    /// What was asked of the inspector has its answer.
    fn answered(&mut self, what: For, result: Result<Value, String>) {
        match what {
            For::Nothing => {}
            For::Request(request) => {
                self.respond(
                    &request,
                    result.map(|_| json!({ "allThreadsContinued": true })),
                );
            }
            For::Started(request) => {
                self.respond(&request, result.map(|_| json!({})));
            }
            For::Point(id) => self.point_answered(id, &result),
            For::Readable(id) => {
                let why = result.as_ref().ok().and_then(refused);
                if let Some(why) = why
                    && let Some(point) = self.points.iter_mut().find(|p| p.id == id)
                {
                    point.why = why;
                }
                self.point_known(id);
            }
            For::Values(id) => self.values_read(id, &result),
            For::Evaluated(request) => {
                let said = result.and_then(|body| match refused(&body) {
                    Some(why) => Err(why),
                    None => Ok(body["result"].clone()),
                });
                let said = said.map(|value| self.told_value("result", &value));
                self.respond(&request, said);
            }
            For::Back if !self.paused => {}
            For::Back => match result {
                Ok(body) if body["locations"][0].is_object() => {
                    let mut next = body["locations"][0].clone();
                    next.as_object_mut().map(|next| next.remove("type"));
                    self.leave_stop();
                    let next = json!({ "location": next });
                    self.call("Debugger.continueToLocation", next, For::Nothing);
                }
                _ => {
                    self.stepping = false;
                    self.go_on();
                }
            },
            For::Entry => {
                let name = result
                    .ok()
                    .and_then(|b| b["breakpointId"].as_str().map(str::to_owned));
                match &mut self.entry {
                    (true, known @ None) => *known = name,
                    // No longer wanted, before it was even there.
                    _ => {
                        let gone = json!({ "breakpointId": name });
                        self.call("Debugger.removeBreakpoint", gone, For::Nothing);
                    }
                }
            }
        }
    }

    fn stack_trace(&self, arguments: &Value) -> Value {
        let count = |key: &str| arguments[key].as_u64().unwrap_or(0) as usize;
        let levels = Some(count("levels")).filter(|n| *n > 0);
        let calls = self.stack.iter().enumerate();
        let calls = calls
            .skip(count("startFrame"))
            .take(levels.unwrap_or(usize::MAX))
            .map(|(at, call)| {
                let source = match &call.file {
                    Some(file) => json!({
                        "name": file.file_name().map(|n| n.to_string_lossy()), "path": file,
                    }),
                    None => json!({ "name": call.place }),
                };
                json!({
                    "id": self.first_call + at as i64, "name": call.name, "source": source,
                    "line": call.line + 1, "column": call.column + 1,
                })
            })
            .collect::<Vec<_>>();
        json!({ "stackFrames": calls, "totalFrames": self.stack.len() })
    }

    /// The call of this number, as the inspector tells it.
    fn frame(&self, id: &Value) -> Option<&Value> {
        let at = usize::try_from(id.as_i64()? - self.first_call).ok()?;
        self.stack.get(at)?.frame.as_ref()
    }

    /// What a call can name: its own variables first, all together, then
    /// those around it.
    fn scopes(&mut self, arguments: &Value) -> Value {
        let Some(frame) = self.frame(&arguments["frameId"]).cloned() else {
            return json!({ "scopes": [] });
        };
        let chain = frame["scopeChain"].as_array().cloned().unwrap_or_default();
        let kind = |scope: &Value| scope["type"].as_str().unwrap_or_default().to_owned();
        let own = chain
            .iter()
            .position(|s| matches!(kind(s).as_str(), "local" | "module"))
            .map_or(0, |at| at + 1);
        let objects = |scopes: &[Value]| scopes.iter().map(|s| s["object"].clone()).collect();
        let mut out = Vec::new();
        if own > 0 {
            let mut with = Vec::new();
            for (name, key) in [("return", "returnValue"), ("this", "this")] {
                let value = &frame[key];
                if value.is_object() && value["type"] != "undefined" {
                    with.push((name, value.clone()));
                }
            }
            let reference = self.keep(Inside::Scope(objects(&chain[..own]), with));
            out.push(
                json!({ "name": "Local", "variablesReference": reference, "expensive": false }),
            );
        }
        for scope in &chain[own..] {
            let kind = kind(scope);
            let mut letters = kind.chars();
            let first = letters.next().map(|c| c.to_ascii_uppercase());
            let name: String = first.into_iter().chain(letters).collect();
            let name = match scope["name"].as_str().filter(|n| !n.is_empty()) {
                Some(of) => format!("{name} ({of})"),
                None => name,
            };
            let reference = self.keep(Inside::Scope(vec![scope["object"].clone()], Vec::new()));
            out.push(json!({
                "name": name, "variablesReference": reference, "expensive": kind == "global",
            }));
        }
        json!({ "scopes": out })
    }

    fn keep(&mut self, inside: Inside) -> i64 {
        let number = self.number();
        self.insides.insert(number, inside);
        number
    }

    /// A value for VYRON: in the field `result`, or `value`.
    fn told_value(&mut self, field: &str, object: &Value) -> Value {
        let has_more = object["objectId"].is_string() && object["type"] == "object";
        let reference = match has_more {
            true => self.keep(Inside::Object(object.clone())),
            false => 0,
        };
        json!({
            field: values::text(object), "type": values::kind(object),
            "variablesReference": reference,
        })
    }

    /// Reads what is in a scope or in a value.
    fn variables(&mut self, request: Value) {
        let reference = request["arguments"]["variablesReference"].as_i64();
        let inside = reference.and_then(|r| self.insides.get(&r)).cloned();
        let (objects, with) = match inside {
            Some(Inside::Scope(objects, with)) => (objects, with),
            Some(Inside::Object(object)) => (vec![object], Vec::new()),
            None => return self.refuse(&request, "the program went on"),
        };
        let mut found = Vec::new();
        for (name, value) in &with {
            let mut told = self.told_value("value", value);
            told["name"] = json!(name);
            found.push(told);
        }
        let id = self.number();
        let mut more = 0;
        let reads: Vec<(&str, Value)> = objects
            .iter()
            .map(|object| match values::length(object) {
                // Only the start of a long list, which may hold millions.
                Some(length) if length > MANY => {
                    more = length - MANY;
                    let start = format!("function() {{ return this.slice(0, {MANY}) }}");
                    let start = json!({
                        "objectId": object["objectId"], "functionDeclaration": start,
                        "objectGroup": "vyron", "silent": true,
                    });
                    ("Runtime.callFunctionOn", start)
                }
                _ => ("Runtime.getProperties", all_of(object)),
            })
            .collect();
        self.readings.insert(
            id,
            Reading {
                request,
                found,
                left: reads.len(),
                more,
            },
        );
        for (method, params) in reads {
            self.call(method, params, For::Values(id));
        }
    }

    /// Part of what a request waits for is read.
    fn values_read(&mut self, id: i64, result: &Result<Value, String>) {
        // The start of a long list: what is in it is asked now.
        if let Ok(body) = result
            && body["result"]["objectId"].is_string()
        {
            let start = all_of(&body["result"]);
            self.call("Runtime.getProperties", start, For::Values(id));
            return;
        }
        let Some(mut reading) = self.readings.remove(&id) else {
            return;
        };
        let said = result.as_ref().ok();
        let list = |key: &str| said.and_then(|b| b[key].as_array()).cloned();
        let mut own = list("result").unwrap_or_default();
        // What a file is given comes after what it makes.
        own.sort_by_key(|p| p["name"].as_str().is_some_and(|name| GIVEN.contains(&name)));
        let inner = list("internalProperties").unwrap_or_default();
        let inner = inner.into_iter().filter(|p| {
            let name = p["name"].as_str().unwrap_or_default();
            matches!(
                name,
                "[[Entries]]" | "[[PromiseState]]" | "[[PromiseResult]]"
            )
        });
        for property in own.into_iter().chain(inner) {
            let name = property["name"].as_str().unwrap_or_default();
            if name == "__proto__" || reading.found.iter().any(|v| v["name"] == name) {
                continue;
            }
            let mut told = match &property["value"] {
                value if value.is_object() => self.told_value("value", value),
                // Known only by running something of the program.
                _ if property["get"].is_object() => {
                    json!({ "value": "ƒ get", "variablesReference": 0 })
                }
                _ => continue,
            };
            told["name"] = json!(name);
            reading.found.push(told);
        }
        reading.left -= 1;
        if reading.left > 0 {
            self.readings.insert(id, reading);
            return;
        }
        if reading.more > 0 {
            let more = format!("+ {}", reading.more);
            reading
                .found
                .push(json!({ "name": "…", "value": more, "variablesReference": 0 }));
        }
        self.answer(&reading.request, json!({ "variables": reading.found }));
    }

    /// The value of what the person types.
    fn evaluate(&mut self, request: Value) {
        let arguments = &request["arguments"];
        let frame = self.frame(&arguments["frameId"]);
        let call = frame.map(|frame| frame["callFrameId"].clone());
        // `{ a: 1 }` is a value, not a block.
        let typed = arguments["expression"].as_str().unwrap_or_default().trim();
        let expression = match typed.starts_with('{') && typed.ends_with('}') {
            true => format!("({typed})"),
            false => typed.to_owned(),
        };
        let mut asked = json!({
            "expression": expression, "objectGroup": "vyron",
            "generatePreview": true, "silent": true,
        });
        let method = match call {
            Some(call) => {
                asked["callFrameId"] = call;
                "Debugger.evaluateOnCallFrame"
            }
            None => "Runtime.evaluate",
        };
        self.call(method, asked, For::Evaluated(request));
    }
}

/// How the program ended, as a number.
fn code(status: std::process::ExitStatus) -> i64 {
    if let Some(code) = status.code() {
        return code.into();
    }
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + i64::from(signal);
    }
    -1
}

/// What to ask to read all that is in a value.
fn all_of(object: &Value) -> Value {
    json!({
        "objectId": object["objectId"], "ownProperties": true, "generatePreview": true,
    })
}

/// Why an expression has no value; none when it has one.
fn refused(body: &Value) -> Option<String> {
    let details = body["exceptionDetails"].as_object()?;
    let details = Value::Object(Fields::clone(details));
    let thrown = &details["exception"];
    let said = match thrown["subtype"].as_str() {
        Some("error") => values::error(thrown["description"].as_str().unwrap_or_default()),
        _ if thrown.is_object() => return Some(values::text(thrown)),
        _ => details["text"].as_str().unwrap_or_default(),
    };
    Some(said.to_owned())
}

/// What the program itself asks at a breakpoint, to know whether to stop:
/// its condition, how many times it was true, what to write. Nothing has to
/// stop for that. A condition that cannot be told stops too: the person must
/// hear why, and Node would take it for false.
fn test_of(point: &Point) -> String {
    let Point {
        id,
        condition,
        hits,
        says,
        ..
    } = point;
    if condition.is_empty() && *hits < 2 && says.is_empty() {
        return String::new();
    }
    let mut out = format!("(() => {{ const {SAYS} = globalThis.{SAYS} ?? (() => {{}});\n");
    if !condition.is_empty() {
        out.push_str(&format!(
            "try {{ if (!({condition}\n)) return false }} \
             catch ({SAYS}Why) {{ {SAYS}(`{id} refused ${{{SAYS}Why}}`); return true }}\n"
        ));
    }
    if *hits > 1 {
        out.push_str(&format!(
            "if (({SAYS}[{id}] = ({SAYS}[{id}] ?? 0) + 1) < {hits}) return false;\n"
        ));
    }
    if !says.is_empty() {
        out.push_str(&format!(
            "try {{ {SAYS}(`{id} says ` + {}) }} \
             catch ({SAYS}Why) {{ {SAYS}(`{id} wrong ${{{SAYS}Why}}`) }}\nreturn false;\n",
            values::template(says)
        ));
    }
    out.push_str("return true })()");
    out
}

/// A breakpoint, for VYRON.
fn told(point: &Point) -> Value {
    let mut told = json!({
        "id": point.id, "verified": point.placed && point.why.is_empty(),
        "line": point.line + 1, "source": { "path": point.file },
    });
    if !point.why.is_empty() {
        told["message"] = json!(point.why);
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn an_address_leads_to_its_file() {
        let of = |url: &str| path_of(url).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(of("/shop/a b.js").as_deref(), Some("/shop/a b.js"));
        assert_eq!(
            of("file:///shop/a%20b%C3%A9.mjs?v=2").as_deref(),
            Some("/shop/a bé.mjs")
        );
        assert_eq!(of("node:internal/main"), None);
        assert_eq!(of("wasm://wasm/0098dfc6"), None);
        assert_eq!(
            pattern_of("/shop/a.b é.js", false),
            r"^(?:file:///?)?/?shop/a(?:\x2e|%2E)b(?:\x20|%20)(?:é|%C3%A9)(?:\x2e|%2E)js(?:\?.*)?$"
        );
    }

    #[cfg(windows)]
    #[test]
    fn an_address_leads_to_its_file() {
        let of = |url: &str| path_of(url).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(of(r"C:\shop\a.js").as_deref(), Some(r"C:\shop\a.js"));
        assert_eq!(
            of("file:///C:/shop/a%20b.mjs").as_deref(),
            Some(r"C:\shop\a b.mjs")
        );
        assert_eq!(of("node:internal/main"), None);
        assert_eq!(
            pattern_of(r"C:\shop\a.js", true),
            r"^(?:file:///?)?C(?:\x3a|%3A)[\\/]shop[\\/]a(?:\x2e|%2E)js(?:\?.*)?$"
        );
    }
}
