//! Goes through the steps of a workflow.

use crate::file::{Act, Check, Step, When, Workflow};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};
use vyron_core::process::{self, Ended, Order, Outputs};
use vyron_filesystem::Exclude;
use vyron_platform_core::TaskId;
use vyron_security::security::{self, Severity};

/// The most places a check names: past that, its window says the rest.
const MOST_FOUND: usize = 50;

/// What a run needs besides the workflow.
pub struct With<'a> {
    /// The project.
    pub root: &'a Path,
    /// The files the person leaves out, for the checks.
    pub exclude: &'a Exclude,
    /// Whether it may still run: asked again before each command.
    pub may: &'a (dyn Fn() -> bool + Sync),
}

/// What happens as it goes. A step is named by its place in
/// [`Workflow::steps`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// A step starts.
    Starts(usize),
    /// A line written by its command.
    Line(usize, String),
    /// Its command goes on, a few times each second: the time to look at what
    /// may stop it.
    Goes(usize),
    /// Its command failed, and is tried again: which try it is, from 2.
    Again(usize, u32),
    /// A step is over.
    Ends(usize, Left),
}

/// How a step ended. To be read without a `_`, as [`Ended`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// Its command ended by itself with the code 0, or its check found
    /// nothing.
    Passed,
    /// Its command failed, with this code when it has one.
    Failed(Option<i32>),
    /// Its check found something: the first places, and how many in all.
    Found(Vec<Found>, usize),
    /// Its check found nothing, but the project has too many files: some were
    /// not read.
    NotAll,
    /// It lasted longer than this, its limit, and was stopped.
    TimedOut(Duration),
    /// The person stopped it.
    Stopped,
    /// Its command did not start, and why.
    NotStarted(String),
    /// The system lost its command from sight: nobody knows how it ended.
    Lost,
    /// It was not run: this step did not pass.
    Skipped(usize),
    /// It had nothing to do this time, and stops nobody.
    Aside(Aside),
}

/// Why a step is left aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aside {
    /// It is for another system.
    Elsewhere,
    /// It waits for a failure, and there was none before it.
    NoFailure,
}

impl How {
    /// Whether the steps after it may run.
    pub(crate) fn is_fine(&self) -> bool {
        match self {
            How::Passed | How::Aside(_) => true,
            How::Failed(_)
            | How::Found(..)
            | How::NotAll
            | How::TimedOut(_)
            | How::Stopped
            | How::NotStarted(_)
            | How::Lost
            | How::Skipped(_) => false,
        }
    }
}

/// A place a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The file, from the root.
    pub file: PathBuf,
    /// The line, from 1.
    pub line: usize,
    /// The rule that found it: `vyron_security::security::rule`.
    pub rule: &'static str,
}

/// What is left of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    /// Which run of a command it was, the last one when it was tried several
    /// times; none for a check, or when it did not
    /// run.
    pub id: Option<TaskId>,
    /// How it ended.
    pub how: How,
    /// How long it took, with all its tries.
    pub took: Duration,
    /// How many times its command was tried; 0 when none ran.
    pub tries: u32,
}

impl Left {
    /// What is left of a step that ran no command.
    pub fn nothing(how: How) -> Left {
        Left {
            id: None,
            how,
            took: Duration::ZERO,
            tries: 0,
        }
    }
}

/// A workflow that is over: what is left of each of its steps, all of them,
/// in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "it may not have passed"]
pub struct Over {
    /// One for each step.
    pub steps: Vec<Left>,
    /// The first step, in time, that did not pass.
    pub broken: Option<usize>,
    /// How long it took from the first to the last.
    pub took: Duration,
}

impl Over {
    /// Whether each step passed, but for those left aside.
    pub fn passed(&self) -> bool {
        self.broken.is_none()
    }
}

/// How many steps run at the same time when the file does not say it: fewer
/// on a small computer.
const AT_ONCE: usize = 4;

/// How many things said may wait to be heard: a command that writes without
/// end waits too, and does not fill the memory.
const WAITING: usize = 256;

/// Runs a workflow to its end and tells `say` what happens, on this thread.
///
/// The steps that wait for nobody run at the same time. Once one does not
/// pass, no other starts but those that ask for it (`when`); those that
/// already run go to their end, for what they say is worth it. Set `stop` to
/// stop all the commands that run: nothing starts after them.
pub fn run(workflow: &Workflow, with: &With, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Over {
    go_on(workflow, with, Before::default(), stop, say)
}

/// Where a run was when it was cut.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Before {
    /// One for each step; those that are not there did not start.
    pub steps: Vec<Was>,
    /// The first step, in time, that did not pass.
    pub broken: Option<usize>,
}

/// Where a step was when its run was cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Was {
    /// Its turn had not come.
    Waiting,
    /// It ran: it has to run again.
    Cut,
    /// It was over, and stays so.
    Over(Left),
}

/// Does what [`run`] does, from where a run was cut: what was over is not
/// done again, and what is left ends as if nothing had cut it.
pub fn go_on(
    workflow: &Workflow,
    with: &With,
    before: Before,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Said),
) -> Over {
    let start = Instant::now();
    let mut was = before.steps.into_iter();
    let states = workflow.steps.iter().map(|_| match was.next() {
        None | Some(Was::Waiting) => State::Waits,
        Some(Was::Cut) => State::Cut,
        Some(Was::Over(left)) => State::Over(left),
    });
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let at_once = workflow.at_once.unwrap_or(cores.clamp(1, AT_ONCE));
    let mut way = Way {
        steps: &workflow.steps,
        states: states.collect(),
        broken: before.broken,
    };
    std::thread::scope(|scope| {
        let (tell, heard) = sync_channel(WAITING);
        let _stops = StopsIfItFails(stop);
        loop {
            while let Some((at, next)) = way.next(at_once, stop.load(Ordering::Relaxed)) {
                let how = match next {
                    Next::Leave(how) => how,
                    Next::Run => {
                        say(Said::Starts(at));
                        way.states[at] = State::Runs;
                        let tell = tell.clone();
                        let step = &workflow.steps[at];
                        let started = std::thread::Builder::new()
                            .name("vyron-workflow-step".into())
                            .spawn_scoped(scope, move || {
                                let mut word = Word {
                                    at,
                                    tell,
                                    kept: false,
                                };
                                let left = one(at, step, with, stop, &mut |said| word.say(said));
                                word.kept = true;
                                word.say(Said::Ends(at, left));
                            });
                        match started {
                            Ok(_) => continue,
                            Err(e) => How::NotStarted(e.to_string()),
                        }
                    }
                };
                way.ends(at, Left::nothing(how), say);
            }
            if !way.runs() {
                break;
            }
            match heard.recv() {
                Ok(Said::Ends(at, left)) => way.ends(at, left, say),
                Ok(said) => say(said),
                // `tell` is there: it does not come.
                Err(_) => break,
            }
        }
    });
    let steps = way.states.into_iter().map(|state| match state {
        State::Over(left) => left,
        State::Waits | State::Cut | State::Runs => Left::nothing(How::Lost),
    });
    Over {
        steps: steps.collect(),
        broken: way.broken,
        took: start.elapsed(),
    }
}

/// Where the steps are.
struct Way<'a> {
    steps: &'a [Step],
    states: Vec<State>,
    /// The first that did not pass.
    broken: Option<usize>,
}

enum State {
    Waits,
    /// It waits, and its turn came already, before its run was cut.
    Cut,
    Runs,
    Over(Left),
}

/// What to do with a step whose turn came.
enum Next {
    Run,
    Leave(How),
}

impl Way<'_> {
    fn runs(&self) -> bool {
        self.states.iter().any(|s| matches!(s, State::Runs))
    }

    /// The next step whose turn came: those it needs are over, and there is
    /// room for it.
    fn next(&self, at_once: usize, stopped: bool) -> Option<(usize, Next)> {
        let running = self.states.iter();
        let running = running.filter(|s| matches!(s, State::Runs)).count();
        let ready = (0..self.steps.len()).filter(|at| {
            let over = |need: &usize| matches!(self.states[*need], State::Over(_));
            let waits = matches!(self.states[*at], State::Waits | State::Cut);
            waits && self.steps[*at].needs.iter().all(over)
        });
        let mut all = ready.map(|at| (at, self.turn(at, stopped)));
        // One that is left takes no room.
        all.find(|(_, next)| running < at_once || matches!(next, Next::Leave(_)))
    }

    /// What becomes of a step, now that those it needs are over.
    fn turn(&self, at: usize, stopped: bool) -> Next {
        let step = &self.steps[at];
        if !step.on.is_empty() && !step.on.iter().any(|system| system.is_here()) {
            return Next::Leave(How::Aside(Aside::Elsewhere));
        }
        let Some(broken) = self.broken else {
            return match step.when {
                When::Passed | When::Always => Next::Run,
                When::Failed => Next::Leave(How::Aside(Aside::NoFailure)),
            };
        };
        if stopped {
            return Next::Leave(How::Skipped(broken));
        }
        // It ran already when the other failed.
        if matches!(self.states[at], State::Cut) {
            return Next::Run;
        }
        let failed = |need: &usize| match &self.states[*need] {
            State::Over(left) => !left.how.is_fine(),
            State::Waits | State::Cut | State::Runs => false,
        };
        match step.when {
            When::Always => Next::Run,
            When::Passed => Next::Leave(How::Skipped(broken)),
            When::Failed if step.needs.iter().any(failed) => Next::Run,
            // Something failed elsewhere.
            When::Failed => Next::Leave(How::Aside(Aside::NoFailure)),
        }
    }

    fn ends(&mut self, at: usize, left: Left, say: &mut dyn FnMut(Said)) {
        if self.broken.is_none() && !left.how.is_fine() {
            self.broken = Some(at);
        }
        say(Said::Ends(at, left.clone()));
        self.states[at] = State::Over(left);
    }
}

/// What a step tells the thread that listens. Dropped before its end, because
/// what runs it failed, it says that the step is lost: nobody waits for ever.
struct Word {
    at: usize,
    tell: SyncSender<Said>,
    /// Its end is told.
    kept: bool,
}

impl Word {
    fn say(&self, said: Said) {
        // Nobody listens any more: everything is being stopped.
        let _ = self.tell.send(said);
    }
}

impl Drop for Word {
    fn drop(&mut self) {
        if !self.kept {
            self.say(Said::Ends(self.at, Left::nothing(How::Lost)));
        }
    }
}

/// Stops the commands when the thread that listens to them fails: they would
/// go on without anybody to know.
struct StopsIfItFails<'a>(&'a AtomicBool);

impl Drop for StopsIfItFails<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(true, Ordering::Relaxed);
        }
    }
}

/// One step, tried as many times as it says.
fn one(at: usize, step: &Step, with: &With, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Left {
    let start = Instant::now();
    let command = match &step.act {
        Act::Command(command) => command,
        Act::Check(check) => {
            return Left {
                took: start.elapsed(),
                ..Left::nothing(look(*check, with, stop))
            };
        }
    };
    let mut tried = 1;
    loop {
        let mut left = once(at, command, step.limit, with, stop, say);
        (left.tries, left.took) = (
            tried,
            if tried > 1 {
                start.elapsed()
            } else {
                left.took
            },
        );
        // Only what failed is worth another try: what was stopped, what could
        // not start or what nobody saw the end of is not.
        let again = matches!(left.how, How::Failed(_) | How::TimedOut(_));
        if !again || tried >= step.tries {
            return left;
        }
        if !waited(tried, stop) {
            left.how = How::Stopped;
            return left;
        }
        tried += 1;
        say(Said::Again(at, tried));
    }
}

/// Waits before another try, a little longer each time: a server that did not
/// answer has the time to come back. Not when `stop` is set meanwhile.
fn waited(tried: u32, stop: &AtomicBool) -> bool {
    let end = Instant::now() + Duration::from_secs(1 << (tried - 1).min(5));
    while Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    !stop.load(Ordering::Relaxed)
}

fn once(
    at: usize,
    command: &str,
    limit: Option<Duration>,
    with: &With,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Said),
) -> Left {
    let id = match TaskId::random() {
        Ok(id) => id,
        Err(e) => return Left::nothing(How::NotStarted(e.to_string())),
    };
    let order = Order {
        id,
        command: command.to_owned(),
        through: Vec::new(),
        folder: with.root.to_path_buf(),
        limit,
        env: Vec::new(),
        outputs: Outputs::Together,
        may: with.may,
    };
    let done = process::run(order, stop, &mut |step| match step {
        process::Step::Line(line) => {
            say(Said::Line(at, String::from_utf8_lossy(line).into_owned()));
        }
        process::Step::Started(_) | process::Step::Tick => say(Said::Goes(at)),
    });
    Left {
        id: Some(done.id()),
        how: how(done.ended(), limit),
        took: done.took(),
        tries: 1,
    }
}

fn how(ended: &Ended, limit: Option<Duration>) -> How {
    match ended {
        Ended::Succeeded => How::Passed,
        Ended::Failed(code) => How::Failed(*code),
        Ended::Stopped => How::Stopped,
        Ended::TimedOut => How::TimedOut(limit.unwrap_or_default()),
        Ended::NotStarted(why) => How::NotStarted(why.clone()),
        Ended::Lost => How::Lost,
    }
}

/// Looks at the files. The tests are left aside: their secrets are made up.
fn look(check: Check, with: &With, stop: &AtomicBool) -> How {
    let report = security::scan(with.root, with.exclude, stop);
    // Before what it found: stopped half-way, it did not look at everything.
    if stop.load(Ordering::Relaxed) {
        return How::Stopped;
    }
    let wrong = |f: &&security::Finding| {
        let secret = f.rule.id == SECRET;
        !f.in_tests
            && match check {
                Check::Secrets => secret,
                Check::Security => secret || f.rule.severity == Severity::High,
            }
    };
    let found: Vec<Found> = report
        .findings
        .iter()
        .filter(wrong)
        .map(|f| Found {
            file: f.file.clone(),
            line: f.line + 1,
            rule: f.rule.id,
        })
        .collect();
    let all = found.len();
    if all == 0 {
        return if report.cut { How::NotAll } else { How::Passed };
    }
    How::Found(found.into_iter().take(MOST_FOUND).collect(), all)
}

/// The rule of the keys and passwords written in the code.
const SECRET: &str = "hardcoded_secret";
