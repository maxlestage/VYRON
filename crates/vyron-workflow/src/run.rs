//! Goes through the steps of a workflow.

use crate::file::{Act, Check, Step, When, Workflow};
use crate::history::{self, Passed};
use crate::keys::Keys;
use crate::origin;
use crate::print::{self, Doubt, Print};
use crate::walled;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use vyron_artifacts::{ArtifactId, MOST_FILES, MOST_ONE, Made, Making, Origin, Shelf, Trouble};
use vyron_core::checks::{Checked, Checks};
use vyron_core::process::{self, Ended, Order, Outputs, Room};
use vyron_filesystem::Exclude;
use vyron_platform_core::TaskId;
use vyron_sandbox::Lack;
use vyron_security::security::{self, Severity};
use vyron_understand::graph;
use vyron_understand::rules::{self, Rules};

/// The most places a check names: past that, its window says the rest.
const MOST_FOUND: usize = 50;

/// The most files a command of an extension is given: it is run on each.
const MOST_GIVEN: usize = 5_000;

/// What a run needs besides the workflow.
pub struct With<'a> {
    /// The project.
    pub root: &'a Path,
    /// The files the person leaves out, for the checks.
    pub exclude: &'a Exclude,
    /// Whether it may still run: asked again before each command.
    pub may: &'a (dyn Fn() -> bool + Sync),
    /// The keys the person gave for the steps that ask for some.
    pub keys: &'a Keys,
    /// Where the person answers to the steps that wait for an agreement;
    /// with none, nobody is there to agree, and they are refused.
    pub answers: Option<&'a Answers>,
    /// What passed already: a step whose files are still the same is not done
    /// again. With none, all are.
    pub passed: Option<&'a Passed>,
    /// Where what the steps make is kept; none when VYRON keeps nothing, and
    /// a step that keeps something does not pass.
    pub shelf: Option<&'a Shelf>,
    /// The program of VYRON, that puts up the wall around a step; none where
    /// there is no wall, and such a step is not run.
    pub wall: Option<&'a Path>,
    /// Another place than this computer where the commands run.
    pub room: Option<Arc<dyn Room>>,
    /// The extensions of the person; none where there are none, and a step
    /// that needs one does not pass.
    pub checks: Option<&'a dyn Checks>,
    /// What each command is told, by the name of a variable: seen by all, and
    /// hidden nowhere.
    pub told: &'a [(String, String)],
}

/// What the person answers to the steps that wait for an agreement. A clone
/// is the same: one is for the window, the other for what runs.
#[derive(Debug, Clone, Default)]
pub struct Answers(Arc<Mutex<HashMap<usize, bool>>>);

impl Answers {
    /// The person agrees, or not, that this step starts. To be called from
    /// the click of a person and from nowhere else: `only_the_click_of_the_person_agrees_for_a_step` of
    /// `vyron-core` looks at who does.
    pub fn person_says(&self, step: usize, yes: bool) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // The first answer counts: the step may have started from it.
        all.entry(step).or_insert(yes);
    }

    fn take(&self, step: usize) -> Option<bool> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&step)
    }
}

/// What happens as it goes. A step is named by its place in
/// [`Workflow::steps`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// A step waits for the person to agree: [`Answers::person_says`].
    Asks(usize),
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
    /// Nothing it reads changed since it passed, at that time, in
    /// milliseconds since 1970: it was not done again.
    Unchanged(i64),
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
    /// The person did not agree that it starts.
    Refused,
    /// It asks for this key, that was not given.
    NoKey(String),
    /// It works behind a wall, and there is none on this computer.
    NoWall(Lack),
    /// It works behind a wall, and the commands run elsewhere than on this
    /// computer: VYRON puts up none there.
    NoWallThere,
    /// Its command passed, but what it made could not be kept, and why.
    Unkept(Unkept),
    /// The extension it needs did not run, or not to its end, and why.
    Unable(Unable),
    /// Its command did not start, and why.
    NotStarted(String),
    /// The system lost its command from sight: nobody knows how it ended.
    Lost,
    /// It was not run: this step did not pass.
    Skipped(usize),
    /// It had nothing to do this time, and stops nobody.
    Aside(Aside),
}

/// Why what a step made is not kept. The steps after it would work with
/// nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unkept {
    /// It made nothing with this name.
    Nothing(String),
    /// This cannot be read, or is no plain file.
    Unread(PathBuf),
    /// This changed while it was copied: another program writes in it.
    Moved(PathBuf),
    /// It made more files than this, or more than these bytes.
    TooMuch(usize, u64),
    /// VYRON keeps nothing on this computer.
    NoPlace,
    /// The disk refused.
    Disk(String),
}

/// Why the command of an extension says nothing of the files of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unable {
    /// There are no extensions here.
    Nobody,
    /// The step names files, and none has this name.
    Nothing(String),
    /// This cannot be read, or is a link.
    Unread(PathBuf),
    /// They are more than this.
    TooMuch(usize),
    /// What VYRON says of it, in the language of the person.
    Said(String),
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
            How::Passed | How::Unchanged(_) | How::Aside(_) => true,
            How::Failed(_)
            | How::Found(..)
            | How::NotAll
            | How::TimedOut(_)
            | How::Stopped
            | How::Refused
            | How::NoKey(_)
            | How::NoWall(_)
            | How::NoWallThere
            | How::Unkept(_)
            | How::Unable(_)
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
    /// What is wrong there.
    pub why: Why,
}

/// What is wrong at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// What this rule says: `vyron_security::security::rule`.
    Rule(&'static str),
    /// What an extension said.
    Said(String),
    /// The file uses this one, against a rule of the project: why it is one.
    Uses(PathBuf, String),
    /// A rule names this place, where no file is.
    Nowhere(String),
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
    /// What is known of its files.
    pub seen: Seen,
    /// What was kept of what it made.
    pub kept: Option<ArtifactId>,
}

/// What is known of the files of a step, once it is over.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Seen {
    /// Nothing: it names none, or did not run.
    #[default]
    Nothing,
    /// What they were.
    Print(Print),
    /// Not enough: it will be done again.
    Doubt(Doubt),
}

impl Left {
    /// What is left of a step that ran no command.
    pub fn nothing(how: How) -> Left {
        Left {
            id: None,
            how,
            took: Duration::ZERO,
            tries: 0,
            seen: Seen::Nothing,
            kept: None,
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

/// How often the answer of the person is looked for.
const ANSWER: Duration = Duration::from_millis(50);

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
    let at_once = at_once(workflow);
    let mut way = Way {
        steps: &workflow.steps,
        agreed: vec![false; workflow.steps.len()],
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
                    Next::Ask => {
                        way.states[at] = State::Asks {
                            cut: matches!(way.states[at], State::Cut),
                        };
                        // An answer comes after its question.
                        let _ = with.answers.and_then(|answers| answers.take(at));
                        say(Said::Asks(at));
                        continue;
                    }
                    Next::Run => {
                        say(Said::Starts(at));
                        way.states[at] = State::Runs;
                        let tell = tell.clone();
                        let step = &workflow.steps[at];
                        let led = way.led(at);
                        let started = std::thread::Builder::new()
                            .name("vyron-workflow-step".into())
                            .spawn_scoped(scope, move || {
                                let mut word = Word {
                                    at,
                                    tell,
                                    kept: false,
                                };
                                let keeps = !step.keep.is_empty();
                                let ground = keeps.then(|| origin::ground(with.root)).flatten();
                                let left = one(at, step, with, stop, &mut |said| word.say(said));
                                let from =
                                    |stop: &AtomicBool| origin::origin(&led, with, ground, stop);
                                let left = shelved(left, step, &workflow.id, with, stop, from);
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
            if way.answered(with.answers, stop.load(Ordering::Relaxed), say) {
                continue;
            }
            let asks = way.asks();
            if !way.runs() && asks.is_none() {
                break;
            }
            let word = match asks {
                None => heard.recv().map_err(RecvTimeoutError::from),
                Some(_) => heard.recv_timeout(ANSWER),
            };
            match (word, asks) {
                (Ok(Said::Ends(at, left)), _) => way.ends(at, left, say),
                (Ok(said), _) => say(said),
                // The time to look at what may stop it.
                (Err(RecvTimeoutError::Timeout), Some(at)) => say(Said::Goes(at)),
                (Err(RecvTimeoutError::Timeout), None) => {}
                // `tell` is there: it does not come.
                (Err(RecvTimeoutError::Disconnected), _) => break,
            }
        }
    });
    let steps = way.states.into_iter().map(|state| match state {
        State::Over(left) => left,
        State::Waits | State::Cut | State::Asks { .. } | State::Runs => Left::nothing(How::Lost),
    });
    Over {
        steps: steps.collect(),
        broken: way.broken,
        took: start.elapsed(),
    }
}

/// How many steps of a workflow run at the same time on this computer.
pub(crate) fn at_once(workflow: &Workflow) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    workflow.at_once.unwrap_or(cores.clamp(1, AT_ONCE))
}

/// Where the steps are.
struct Way<'a> {
    steps: &'a [Step],
    states: Vec<State>,
    /// Those the person agreed to.
    agreed: Vec<bool>,
    /// The first that did not pass.
    broken: Option<usize>,
}

enum State {
    Waits,
    /// It waits, and its turn came already, before its run was cut.
    Cut,
    /// It waits for the person to agree. `cut`: it was [`State::Cut`].
    Asks {
        cut: bool,
    },
    Runs,
    Over(Left),
}

/// What to do with a step whose turn came.
enum Next {
    Run,
    Ask,
    Leave(How),
}

impl<'a> Way<'a> {
    fn runs(&self) -> bool {
        self.states.iter().any(|s| matches!(s, State::Runs))
    }

    /// This step, after those that passed before it and that it needs, near or
    /// far.
    fn led(&self, at: usize) -> Vec<&'a Step> {
        let mut led = vec![false; self.steps.len()];
        let mut left = vec![at];
        while let Some(one) = left.pop() {
            if !std::mem::replace(&mut led[one], true) {
                left.extend(&self.steps[one].needs);
            }
        }
        let ran = |one: usize| match &self.states[one] {
            State::Over(left) => matches!(left.how, How::Passed | How::Unchanged(_)),
            State::Waits | State::Cut | State::Asks { .. } | State::Runs => one == at,
        };
        let steps = self.steps.iter().enumerate();
        let led = steps.filter(|(one, _)| led[*one] && ran(*one));
        led.map(|(_, step)| step).collect()
    }

    /// The first step that waits for the person.
    fn asks(&self) -> Option<usize> {
        let asks = |state: &State| matches!(state, State::Asks { .. });
        self.states.iter().position(asks)
    }

    /// Looks at what the person answered; whether something changed. A
    /// question is withdrawn once its step has nothing to do any more.
    fn answered(
        &mut self,
        answers: Option<&Answers>,
        stopped: bool,
        say: &mut dyn FnMut(Said),
    ) -> bool {
        for at in 0..self.states.len() {
            let State::Asks { cut } = self.states[at] else {
                continue;
            };
            if stopped {
                self.ends(at, Left::nothing(How::Stopped), say);
                return true;
            }
            self.states[at] = if cut { State::Cut } else { State::Waits };
            if let Next::Leave(how) = self.turn(at, stopped) {
                self.ends(at, Left::nothing(how), say);
                return true;
            }
            match answers.map_or(Some(false), |answers| answers.take(at)) {
                None => self.states[at] = State::Asks { cut },
                Some(true) => {
                    self.agreed[at] = true;
                    return true;
                }
                Some(false) => {
                    self.ends(at, Left::nothing(How::Refused), say);
                    return true;
                }
            }
        }
        false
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
        // One that is left, or that waits for the person, takes no room.
        all.find(|(_, next)| running < at_once || !matches!(next, Next::Run))
    }

    /// What becomes of a step, now that those it needs are over.
    fn turn(&self, at: usize, stopped: bool) -> Next {
        let asks = self.steps[at].ask.is_some() && !self.agreed[at] && !stopped;
        match self.may(at, stopped) {
            Next::Run if asks => Next::Ask,
            next => next,
        }
    }

    /// What becomes of it but for the agreement of the person.
    fn may(&self, at: usize, stopped: bool) -> Next {
        let step = &self.steps[at];
        if !step.is_here() {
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
            State::Waits | State::Cut | State::Asks { .. } | State::Runs => false,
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

/// One step, unless nothing changed since it passed.
fn one(at: usize, step: &Step, with: &With, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Left {
    let start = Instant::now();
    let before = print::read(step, with, stop);
    if stop.load(Ordering::Relaxed) {
        return Left::nothing(How::Stopped);
    }
    let known = match (&before, with.passed) {
        (Some(Ok(read)), Some(passed)) => passed.of(read),
        _ => None,
    };
    if let Some((when, print)) = known
        && print::made(step, with.root, stop).is_some_and(|made| made.as_ref() == Ok(&print.made))
    {
        return Left {
            took: start.elapsed(),
            seen: Seen::Print(print),
            ..Left::nothing(How::Unchanged(when))
        };
    }
    let mut left = tried(at, step, with, stop, say);
    left.seen = match before {
        None => Seen::Nothing,
        Some(Err(doubt)) => Seen::Doubt(doubt),
        Some(Ok(read)) if left.how == How::Passed => {
            let after = print::read(step, with, stop);
            match after.zip(print::made(step, with.root, stop)) {
                // It is being stopped: nothing is kept of it.
                None => Seen::Nothing,
                Some((Ok(after), _)) if after != read => Seen::Doubt(Doubt::Moved),
                Some((Ok(_), Ok(made))) => Seen::Print(Print { read, made }),
                Some((Err(doubt), _) | (_, Err(doubt))) => Seen::Doubt(doubt),
            }
        }
        // It passed before with these files, and does not any more.
        Some(Ok(read)) => Seen::Print(Print {
            read,
            made: String::new(),
        }),
    };
    left
}

/// Keeps what a step made, once it passed, before anything else starts.
///
/// `from` says where that comes from.
fn shelved(
    left: Left,
    step: &Step,
    workflow: &str,
    with: &With,
    stop: &AtomicBool,
    from: impl FnOnce(&AtomicBool) -> Origin,
) -> Left {
    if step.keep.is_empty() {
        return left;
    }
    let made = |at: i64, origin: Option<Origin>| Made {
        at,
        workflow: workflow.to_owned(),
        step: step.id.clone(),
        origin,
    };
    let made = match left.how {
        // The project may be at another commit since.
        How::Unchanged(at) => Making::Since(made(at, None)),
        How::Passed => Making::Now(made(history::now(), Some(from(stop)))),
        _ => return left,
    };
    let how = match shelve(step, made, with, stop) {
        Ok(kept) => {
            return Left {
                kept: Some(kept),
                ..left
            };
        }
        Err(None) => How::Stopped,
        Err(Some(why)) => How::Unkept(why),
    };
    Left { how, ..left }
}

/// None: it was told to stop.
fn shelve(
    step: &Step,
    made: Making,
    with: &With,
    stop: &AtomicBool,
) -> Result<ArtifactId, Option<Unkept>> {
    let shelf = with.shelf.ok_or(Unkept::NoPlace)?;
    let files = print::kept(step, with.root, stop).ok_or(None)?;
    let files = files.map_err(|doubt| match doubt {
        Doubt::Nothing(name) => Unkept::Nothing(name),
        Doubt::Unread(path) => Unkept::Unread(path),
        // Nothing is read yet: it cannot have moved.
        Doubt::TooMuch | Doubt::Moved => Unkept::TooMuch(MOST_FILES, MOST_ONE),
    })?;
    match shelf.keep(with.root, &files, made, stop) {
        Ok(kept) => Ok(kept.version.id),
        Err(Trouble::Stopped) => Err(None),
        Err(Trouble::Unread(path)) => Err(Some(Unkept::Unread(path))),
        Err(Trouble::Moved(path)) => Err(Some(Unkept::Moved(path))),
        Err(Trouble::TooMuch(files, bytes)) => Err(Some(Unkept::TooMuch(files, bytes))),
        Err(Trouble::Disk(e)) => Err(Some(Unkept::Disk(e.to_string()))),
        // Of a version that is kept already: not here.
        Err(Trouble::Altered(_) | Trouble::Gone(_) | Trouble::NotThere | Trouble::Held) => {
            Err(Some(Unkept::NoPlace))
        }
    }
}

/// One step, tried as many times as it says.
fn tried(
    at: usize,
    step: &Step,
    with: &With,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Said),
) -> Left {
    let start = Instant::now();
    let command = match &step.act {
        Act::Command(command) => command,
        Act::Check(_) | Act::Extension(_) => {
            let how = match &step.act {
                Act::Extension(command) => asked(command, step, with, stop, &mut |text| {
                    for line in text.lines() {
                        say(Said::Line(at, line.to_owned()));
                    }
                }),
                Act::Check(check) => look(*check, with, stop),
                Act::Command(_) => How::Lost,
            };
            return Left {
                took: start.elapsed(),
                ..Left::nothing(how)
            };
        }
    };
    if let Some(name) = with.keys.lacks(&step.keys) {
        return Left::nothing(How::NoKey(name.clone()));
    }
    let mut tries = 1;
    loop {
        let mut left = once(at, command, step, with, stop, say);
        (left.tries, left.took) = (
            tries,
            if tries > 1 {
                start.elapsed()
            } else {
                left.took
            },
        );
        // Only what failed is worth another try: what was stopped, what could
        // not start or what nobody saw the end of is not.
        let again = matches!(left.how, How::Failed(_) | How::TimedOut(_));
        if !again || tries >= step.tries {
            return left;
        }
        if !waited(tries, stop) {
            left.how = How::Stopped;
            return left;
        }
        tries += 1;
        say(Said::Again(at, tries));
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
    step: &Step,
    with: &With,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Said),
) -> Left {
    let id = match TaskId::random() {
        Ok(id) => id,
        Err(e) => return Left::nothing(How::NotStarted(e.to_string())),
    };
    // By the environment: a command line is seen by every program.
    let key = |name: &String| (name.into(), with.keys.get(name).map(Into::into));
    let mut veil = with.keys.veil();
    let walled = match (&step.inside, with.wall) {
        (None, _) => None,
        (Some(_), _) if with.room.is_some() => return Left::nothing(How::NoWallThere),
        // Never without: it is why the file says so.
        (Some(_), None) => {
            let lack = vyron_sandbox::possible().err().unwrap_or(Lack::System);
            return Left::nothing(How::NoWall(lack));
        }
        (Some(inside), Some(vyron)) => match walled::start(step, inside, with.root, vyron, stop) {
            Ok(Some(start)) => Some(start),
            Ok(None) => return Left::nothing(How::Stopped),
            Err(e) => return Left::nothing(How::NotStarted(e.to_string())),
        },
    };
    // Its home goes away once it is over.
    let (mut through, mut env) = (Vec::new(), Vec::new());
    if let Some(start) = &walled {
        through.clone_from(&start.through);
        env.clone_from(&start.env);
    }
    let told = with.told.iter();
    env.extend(told.map(|(name, value)| (name.into(), Some(value.into()))));
    // After: a key of the same name is the one the person gave.
    env.extend(step.keys.iter().map(key));
    let order = Order {
        id,
        command: command.to_owned(),
        through,
        folder: with.root.to_path_buf(),
        room: with.room.clone(),
        limit: step.limit,
        env,
        outputs: Outputs::Together,
        may: with.may,
    };
    let done = process::run(order, stop, &mut |step| match step {
        process::Step::Line(line) => {
            if let Some(line) = veil.hides(line) {
                say(Said::Line(at, line));
            }
        }
        process::Step::Started(_) | process::Step::Tick => say(Said::Goes(at)),
    });
    if let Some(line) = veil.rest() {
        say(Said::Line(at, line));
    }
    Left {
        id: Some(done.id()),
        how: how(done.ended(), step.limit),
        took: done.took(),
        tries: 1,
        seen: Seen::Nothing,
        kept: None,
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

/// Whether the project keeps the rules of its architecture.
fn keeps(with: &With, stop: &AtomicBool) -> How {
    let rules = match Rules::load(with.root) {
        Ok(Some(rules)) => rules,
        Ok(None) => return How::Unable(Unable::Nothing(rules::FILE.to_owned())),
        Err(_) => return How::Unable(Unable::Unread(rules::FILE.into())),
    };
    let judged = rules.check(with.root, &graph::build(with.root, with.exclude, stop));
    if stop.load(Ordering::Relaxed) {
        return How::Stopped;
    }
    let mut found: Vec<Found> = Vec::new();
    for broken in judged.broken.iter().take(MOST_FOUND) {
        found.push(Found {
            file: broken.from.clone(),
            line: broken.line.unwrap_or(1),
            why: Why::Uses(broken.to.clone(), rules.all[broken.rule].why.clone()),
        });
    }
    // A rule about a folder that is gone keeps nothing any more.
    found.extend(judged.nowhere.iter().map(|(_, place)| Found {
        file: rules::FILE.into(),
        line: 1,
        why: Why::Nowhere(place.clone()),
    }));
    let all = judged.broken.len() + judged.nowhere.len();
    found.truncate(MOST_FOUND);
    match all {
        0 => How::Passed,
        _ => How::Found(found, all),
    }
}

/// Looks at the files. The tests are left aside: their secrets are made up.
fn look(check: Check, with: &With, stop: &AtomicBool) -> How {
    if check == Check::Architecture {
        return keeps(with, stop);
    }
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
                Check::Architecture => false,
            }
    };
    let found: Vec<Found> = report
        .findings
        .iter()
        .filter(wrong)
        .map(|f| Found {
            file: f.file.clone(),
            line: f.line + 1,
            why: Why::Rule(f.rule.id),
        })
        .collect();
    let all = found.len();
    if all == 0 {
        return if report.cut { How::NotAll } else { How::Passed };
    }
    How::Found(found.into_iter().take(MOST_FOUND).collect(), all)
}

/// Asks an extension what is wrong in the files a step names.
fn asked(
    command: &str,
    step: &Step,
    with: &With,
    stop: &AtomicBool,
    say: &mut dyn FnMut(String),
) -> How {
    let Some(checks) = with.checks else {
        return How::Unable(Unable::Nobody);
    };
    let files = match step.files.is_empty() {
        true => None,
        false => match print::given(step, with.root, stop) {
            None => return How::Stopped,
            Some(Ok(files)) if files.len() > MOST_GIVEN => {
                return How::Unable(Unable::TooMuch(MOST_GIVEN));
            }
            Some(Ok(files)) => Some(files),
            Some(Err(Doubt::Nothing(name))) => return How::Unable(Unable::Nothing(name)),
            Some(Err(Doubt::Unread(path))) => return How::Unable(Unable::Unread(path)),
            Some(Err(Doubt::TooMuch | Doubt::Moved)) => {
                return How::Unable(Unable::TooMuch(MOST_GIVEN));
            }
        },
    };
    // The project may be another's since: asked as before each command.
    if !(with.may)() {
        return How::Stopped;
    }
    match checks.check(command, files.as_deref(), stop, say) {
        Checked::Stopped => How::Stopped,
        Checked::Unable(why) => How::Unable(Unable::Said(why)),
        Checked::Over(found) if found.is_empty() => How::Passed,
        Checked::Over(found) => {
            let all = found.len();
            let first = found.into_iter().take(MOST_FOUND).map(|problem| Found {
                file: problem.file,
                line: problem.line,
                why: Why::Said(problem.what),
            });
            How::Found(first.collect(), all)
        }
    }
}

/// The rule of the keys and passwords written in the code.
const SECRET: &str = "hardcoded_secret";
