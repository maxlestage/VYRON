//! One way to run a program and to know how it ended: whatever happens, the
//! run comes to an end, and says which one.
//!
//! No window and no thread to follow: [`run`] works on the thread that calls
//! it, and tells what happens as it goes. Those that call it have asked the
//! person before.

use super::{Entered, Output, Room, Tie, closing};
use crate::process;
use std::ffi::OsString;
use std::fs::File;
use std::io::{PipeReader, pipe};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime};
use vyron_platform_core::TaskId;

/// How often a program that runs is looked at.
const LOOK: Duration = Duration::from_millis(20);

/// Once the program ended, how long nothing comes before it is no longer
/// listened to: one it left behind may hold its output open.
const QUIET: Duration = Duration::from_secs(1);

/// How long it is listened to at most then: what is left behind may write
/// for ever.
const LAST_WORDS: Duration = Duration::from_secs(5);

/// How long a program that was stopped has to go: one the system does not let
/// go is not waited for.
const TO_GO: Duration = Duration::from_secs(5);

/// What was read and not said yet, at most, in bytes.
const MOST_WAITING: usize = 256 * 1024;

/// What to run, and how.
pub struct Order<'a> {
    /// Which run it is.
    pub id: TaskId,
    /// The command, as a person would type it. Empty: what is in `through`
    /// runs alone, its arguments as they are, without a shell.
    pub command: String,
    /// A program and its first arguments, that starts the shell in its turn:
    /// one that puts up a wall around it, or the program itself without a
    /// command. None: the shell is started here.
    pub through: Vec<OsString>,
    /// Where it runs.
    pub folder: PathBuf,
    /// Another place than this computer to run it in; the lines it writes
    /// then name the files of here. Nothing goes `through` a wall of here to
    /// get there.
    pub room: Option<Arc<dyn Room>>,
    /// The longest it runs, from its start.
    pub limit: Option<Duration>,
    /// The variables it is given besides those of VYRON; none for one it does
    /// not receive. They may hold a secret: never shown nor kept.
    pub env: Vec<(OsString, Option<OsString>)>,
    /// How its two outputs are read.
    pub outputs: Outputs,
    /// Whether it may still start: asked again just before, for the question
    /// asked to the person can be old by then.
    pub may: &'a dyn Fn() -> bool,
}

/// How the two outputs of a program are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outputs {
    /// Each by its own pipe: a line of one never cuts a line of the other.
    Apart,
    /// By the same pipe: the lines keep the order they were written in.
    Together,
}

/// How a run ended. To be read without a `_`: a new end is then answered
/// wherever one is read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "it may not be a success"]
pub enum Ended {
    /// By itself, with the code 0.
    Succeeded,
    /// By itself, with another code, or by a signal, which has none.
    Failed(Option<i32>),
    /// It was asked to stop.
    Stopped,
    /// It reached its limit, and was stopped.
    TimedOut,
    /// Nothing ran, and why.
    NotStarted(String),
    /// The system lost it from sight: it is over, and nobody knows how.
    Lost,
}

impl Ended {
    /// The only place a success comes from: the code 0.
    fn of(status: ExitStatus) -> Ended {
        Ended::with(status.code())
    }

    /// How a program that ended by itself with this code did, for a terminal,
    /// which starts its own.
    pub fn with(code: Option<i32>) -> Ended {
        match code {
            Some(0) => Ended::Succeeded,
            code => Ended::Failed(code),
        }
    }
}

/// A run that is over. Only [`run`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "it says how the program ended"]
pub struct Done {
    id: TaskId,
    at: SystemTime,
    took: Duration,
    ended: Ended,
    behind: bool,
}

impl Done {
    /// Which run it was.
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// When it started.
    pub fn at(&self) -> SystemTime {
        self.at
    }

    /// How long the program ran.
    pub fn took(&self) -> Duration {
        self.took
    }

    /// How it ended.
    pub fn ended(&self) -> &Ended {
        &self.ended
    }

    /// Whether something still held its output once it was over: a program it
    /// left behind, and what that one writes is not read.
    pub fn left_behind(&self) -> bool {
        self.behind
    }
}

/// What happens while a program runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    /// It started, with this number.
    Started(u32),
    /// A line it wrote, as [`Output::read`] gives it.
    Line(&'a [u8]),
    /// It still runs: said several times a second.
    Tick,
}

/// Runs a command to its end, on this thread, and tells `say` what happens.
///
/// It ends by itself, when `stop` is set or when its limit comes: then, it is
/// stopped with all it started, but for what moved to a session of its own
/// and whose parent is gone: nothing tells any more where it comes from. What
/// a command that ended by itself leaves behind goes on, a server for
/// example, and is not waited for.
pub fn run(order: Order, stop: &AtomicBool, say: &mut dyn FnMut(Step)) -> Done {
    follow(order, Stdio::null(), stop, say)
}

/// The same, for a program that reads this file as its input. Not for one
/// that runs elsewhere.
pub fn run_on(input: File, order: Order, stop: &AtomicBool, say: &mut dyn FnMut(Step)) -> Done {
    follow(order, input.into(), stop, say)
}

fn follow(order: Order, input: Stdio, stop: &AtomicBool, say: &mut dyn FnMut(Step)) -> Done {
    let at = SystemTime::now();
    let room = order.room.clone();
    let mut say = |step: Step| match (&room, step) {
        (Some(room), Step::Line(line)) => say(Step::Line(&room.text_here(line))),
        (_, step) => say(step),
    };
    let (ended, took, behind) = match begin(&order, input, stop) {
        Ok(program) => {
            let over = program.follow(order.limit, stop, &mut say);
            if let (Some(room), Ended::Stopped | Ended::TimedOut) = (&room, &over.0) {
                room.end(&order.id.to_string());
            }
            over
        }
        Err(ended) => (ended, Duration::ZERO, false),
    };
    Done {
        id: order.id,
        at,
        took,
        ended,
        behind,
    }
}

/// A program without a shell: no character of its arguments is read.
fn alone(program: &OsString, args: &[OsString], folder: &Path) -> Command {
    let mut command = Command::new(program);
    process::no_window(&mut command)
        .args(args)
        .current_dir(process::plain(folder));
    command
}

/// The same program, started by another one, in the same folder.
fn started_by(program: &OsString, args: &[OsString], of: &Command) -> Command {
    let mut command = Command::new(program);
    process::no_window(&mut command)
        .args(args)
        .arg(of.get_program())
        .args(of.get_args());
    if let Some(folder) = of.get_current_dir() {
        command.current_dir(folder);
    }
    command
}

/// What starts the command of this order there, or why it cannot.
fn enter(order: &Order, room: &dyn Room) -> Result<Entered, String> {
    if !order.through.is_empty() {
        return Err("a command cannot be held in a wall there. Nothing was run.".into());
    }
    let mark = order.id.to_string();
    room.enter(&order.command, &order.folder, &order.env, &mark)
}

/// Starts the program, or says why nothing started.
fn begin(order: &Order, input: Stdio, stop: &AtomicBool) -> Result<Program, Ended> {
    let why = |e: std::io::Error| Ended::NotStarted(e.to_string());
    let entered = order.room.as_deref().map(|room| enter(order, room));
    let entered = entered.transpose().map_err(Ended::NotStarted)?;
    let way = entered.as_ref().map_or(&order.through, |way| &way.words);
    let mut shell = match way.split_first() {
        Some((program, args)) if entered.is_some() || order.command.is_empty() => {
            alone(program, args, &order.folder)
        }
        through => {
            let shell = process::shell(&order.command, &order.folder).map_err(why)?;
            match through {
                Some((program, args)) => started_by(program, args, &shell),
                None => shell,
            }
        }
    };
    shell.stdin(input);
    // Opened from the desktop, VYRON may not know the folders of Cargo or of
    // Rythme.
    if let Some(path) = process::wide_path() {
        shell.env("PATH", path);
    }
    for (name, value) in entered.as_ref().map_or(&order.env, |way| &way.env) {
        match value {
            Some(value) => shell.env(name, value),
            None => shell.env_remove(name),
        };
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut shell, 0);
    // Listened to before it starts: on a computer that cannot start a thread,
    // it does not run unread.
    let lines = Lines::of(&mut shell, order.outputs).map_err(why)?;
    if stop.load(Ordering::Relaxed) {
        return Err(Ended::Stopped);
    }
    if !(order.may)() {
        let taken_back = "the permission to run it was taken back. Nothing was run.";
        return Err(Ended::NotStarted(taken_back.into()));
    }
    let (child, tie) = process::start(&mut shell).map_err(why)?;
    // The ends of the pipes that VYRON gave it are closed with `shell`: its
    // output ends when it does.
    Ok(Program {
        child,
        _tie: tie,
        start: Instant::now(),
        over: false,
        lines,
    })
}

/// A program that runs. Dropped before its end, because what follows it
/// failed, it is stopped: it would go on without anybody to know.
struct Program {
    child: Child,
    _tie: Tie,
    start: Instant,
    /// Nothing is left to stop.
    over: bool,
    lines: Lines,
}

impl Program {
    /// Follows it to its end, and tells how long it ran and whether its
    /// output is still held.
    fn follow(
        mut self,
        limit: Option<Duration>,
        stop: &AtomicBool,
        say: &mut dyn FnMut(Step),
    ) -> (Ended, Duration, bool) {
        say(Step::Started(self.child.id()));
        let mut next = Instant::now();
        let mut open = true;
        let (ended, took) = loop {
            if !open || Instant::now() >= next {
                if let Some(ended) = self.look(limit, stop) {
                    break (ended, self.start.elapsed());
                }
                say(Step::Tick);
                next = Instant::now() + LOOK;
            }
            if open {
                open = self.lines.next(say) != Heard::End;
            } else {
                // It closed its outputs, and goes on.
                std::thread::sleep(LOOK);
            }
        };
        // What it wrote last may still be on its way.
        let end = Instant::now();
        let mut heard = end;
        while open && heard.elapsed() < QUIET && end.elapsed() < LAST_WORDS {
            match self.lines.next(say) {
                Heard::Line => heard = Instant::now(),
                Heard::Nothing => {}
                Heard::End => open = false,
            }
        }
        self.lines.leave(say);
        (ended, took, open)
    }

    /// Whether it is over, and how: stopped when it has to be.
    fn look(&mut self, limit: Option<Duration>, stop: &AtomicBool) -> Option<Ended> {
        // First: one that ended by itself just before was not stopped.
        let ended = match self.child.try_wait() {
            Ok(Some(status)) => Ended::of(status),
            Err(_) => Ended::Lost,
            Ok(None) if stop.load(Ordering::Relaxed) => {
                self.stop();
                Ended::Stopped
            }
            Ok(None) if limit.is_some_and(|limit| self.start.elapsed() >= limit) => {
                self.stop();
                Ended::TimedOut
            }
            Ok(None) => return None,
        };
        self.over = true;
        Some(ended)
    }

    /// Stops it with all it started.
    fn stop(&mut self) {
        closing::stop(&[self.child.id()]);
        let _ = self.child.kill();
        let asked = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) && asked.elapsed() < TO_GO {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        if !self.over {
            self.stop();
        }
    }
}

/// The lines a program writes, on their way from the threads that read them.
struct Lines {
    outputs: Vec<Output>,
    said: Receiver<Vec<u8>>,
    between: Arc<Between>,
}

/// What there is between the threads that read and the one that listens.
#[derive(Default)]
struct Between {
    /// How many bytes were read and not said yet.
    waiting: AtomicUsize,
    /// Nobody listens any more.
    left: AtomicBool,
}

/// What came of waiting for a line.
#[derive(PartialEq, Eq)]
enum Heard {
    Line,
    Nothing,
    End,
}

impl Lines {
    /// Gives its outputs to a command that will start, and reads them.
    fn of(shell: &mut Command, outputs: Outputs) -> std::io::Result<Lines> {
        let (sender, said) = channel();
        let mut lines = Lines {
            outputs: Vec::new(),
            said,
            between: Arc::default(),
        };
        let (out, to) = pipe()?;
        match outputs {
            Outputs::Together => {
                shell.stdout(to.try_clone()?).stderr(to);
                lines.read("vyron-run-output", out, sender)?;
            }
            Outputs::Apart => {
                let (errors, errors_to) = pipe()?;
                shell.stdout(to).stderr(errors_to);
                lines.read("vyron-run-stdout", out, sender.clone())?;
                lines.read("vyron-run-stderr", errors, sender)?;
            }
        }
        Ok(lines)
    }

    fn read(
        &mut self,
        name: &str,
        from: PipeReader,
        sender: Sender<Vec<u8>>,
    ) -> std::io::Result<()> {
        let between = self.between.clone();
        let output = Output::read(name, from, move |line| {
            // Its pipe fills up meanwhile, and the program waits: one that
            // writes without end does not fill the memory.
            while between.waiting.load(Ordering::Relaxed) > MOST_WAITING
                && !between.left.load(Ordering::Relaxed)
            {
                std::thread::sleep(Duration::from_millis(1));
            }
            between.waiting.fetch_add(line.len(), Ordering::Relaxed);
            // Sent even when nobody listens any more: `leave` takes it.
            sender.send(line.to_vec()).is_ok() && !between.left.load(Ordering::Relaxed)
        })?;
        self.outputs.push(output);
        Ok(())
    }

    /// Says the next line, waiting a moment for it.
    fn next(&self, say: &mut dyn FnMut(Step)) -> Heard {
        match self.said.recv_timeout(LOOK) {
            Ok(line) => {
                self.between
                    .waiting
                    .fetch_sub(line.len(), Ordering::Relaxed);
                say(Step::Line(&line));
                Heard::Line
            }
            Err(RecvTimeoutError::Timeout) => Heard::Nothing,
            Err(RecvTimeoutError::Disconnected) => Heard::End,
        }
    }

    /// Stops listening, and says what came until then: the lines, then those
    /// left without a line break.
    fn leave(&mut self, say: &mut dyn FnMut(Step)) {
        self.between.left.store(true, Ordering::Relaxed);
        let outputs = std::mem::take(&mut self.outputs);
        let last: Vec<_> = outputs.into_iter().filter_map(Output::leave).collect();
        for line in self.said.try_iter().chain(last) {
            say(Step::Line(&line));
        }
    }
}

impl Drop for Lines {
    /// No thread waits for room when what listened to it failed.
    fn drop(&mut self) {
        self.between.left.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests;
