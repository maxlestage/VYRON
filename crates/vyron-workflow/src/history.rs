//! The runs of the workflows of a project, kept on this computer: how each
//! step ended, and its last lines.
//!
//! A run is a file of lines, one for each thing that happened, written at
//! once. Read again in their order, they say where the run was: VYRON closed
//! or killed half-way, [`Book::resume`] gives what is left to do. One that
//! runs holds a lock, that the system takes back when its VYRON is gone.

use crate::file::{Act, Check, Inside, Step, System, When, Workflow};
use crate::print::{Files, Print};
use crate::run::{Aside, Before, Found, How, Left, Over, Said, Seen, Unable, Unkept, Was, Why};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};
use vyron_core::safe_file::{self, Held};
use vyron_filesystem::Exclude;
use vyron_filesystem::project::list_files;
use vyron_platform_core::TaskId;
use vyron_sandbox::Lack;
use vyron_security::{secrets, security};

/// The format of the files.
const VERSION: u32 = 1;
/// The most runs kept for a project: the oldest are forgotten.
const RUNS: usize = 50;
/// The most lines kept of a step, the last ones.
const LINES: usize = 200;
/// The longest line kept, in characters.
const WIDE: usize = 1_000;

/// How long a step that passed is not done again: what it depends on besides
/// its files, a tool or a server, changes in the end.
const LASTS: Duration = Duration::from_secs(7 * 24 * 3600);

/// A line of the file of a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line {
    /// The first one: what runs.
    Run(Head),
    /// A step starts.
    Starts { step: usize, at: i64 },
    /// A step is over.
    Ends(Box<End>),
    /// What was cut goes on.
    Resumes { at: i64 },
    /// All is over. How long it ran in all, in milliseconds.
    Over { at: i64, took: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Head {
    v: u32,
    at: i64,
    workflow: WorkflowKept,
}

/// A workflow as it was when it ran. Its lines in the file are not kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct WorkflowKept {
    pub(crate) id: String,
    name: String,
    at_once: Option<usize>,
    steps: Vec<StepKept>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct StepKept {
    id: String,
    name: String,
    /// Its command, or
    run: Option<String>,
    /// … its check.
    check: Option<String>,
    /// … or its command of an extension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extension: Option<String>,
    needs: Vec<usize>,
    when: String,
    on: Vec<String>,
    limit: Option<Duration>,
    tries: u32,
    #[serde(default)]
    ask: Option<String>,
    /// The names of its keys: their values are kept nowhere here.
    #[serde(default)]
    keys: Vec<String>,
    /// The files it names, as they are written.
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    makes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keep: Vec<String>,
    /// The folders it writes in from behind its wall; none without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    writes: Option<Vec<String>>,
    #[serde(default)]
    internet: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct End {
    step: usize,
    at: i64,
    how: HowKept,
    took: Duration,
    tries: u32,
    /// Which run of a command it was.
    id: Option<String>,
    /// Its last lines, their secrets masked.
    said: Vec<String>,
    /// Whether it said more before.
    cut: bool,
    /// What it read and what it made, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    print: Option<PrintKept>,
    /// Which version was kept of what it made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kept: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PrintKept {
    read: String,
    made: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
// `Unchanged` holds the date it passed at.
enum HowKept {
    Passed,
    Unchanged(i64),
    Failed(Option<i32>),
    Found { first: Vec<FoundKept>, all: usize },
    NotAll,
    TimedOut(Duration),
    Stopped,
    Refused,
    NoKey(String),
    NoWall(LackKept),
    NoWallThere,
    Unkept(UnkeptKept),
    Unable(UnableKept),
    NotStarted(String),
    Lost,
    Skipped(usize),
    Elsewhere,
    NoFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LackKept {
    System,
    Kernel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum UnkeptKept {
    Nothing(String),
    Unread(PathBuf),
    Moved(PathBuf),
    TooMuch(usize, u64),
    NoPlace,
    Disk(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum UnableKept {
    Nobody,
    Nothing(String),
    Unread(PathBuf),
    TooMuch(usize),
    Said(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct FoundKept {
    file: PathBuf,
    line: usize,
    /// The rule that found it, or nothing:
    rule: String,
    /// … what an extension said, its secrets masked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    said: Option<String>,
    /// … the file used against a rule of the project, with why in `said`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    uses: Option<PathBuf>,
    /// … the place a rule of the project names, where no file is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nowhere: Option<String>,
}

impl From<&Workflow> for WorkflowKept {
    fn from(w: &Workflow) -> WorkflowKept {
        let step = |step: &Step| {
            let (run, check, extension) = match &step.act {
                Act::Command(command) => (Some(command.clone()), None, None),
                Act::Check(check) => (None, Some(check.word().to_owned()), None),
                Act::Extension(command) => (None, None, Some(command.clone())),
            };
            StepKept {
                id: step.id.clone(),
                name: step.name.clone(),
                run,
                check,
                extension,
                needs: step.needs.clone(),
                when: step.when.word().to_owned(),
                on: step.on.iter().map(|on| on.word().to_owned()).collect(),
                limit: step.limit,
                tries: step.tries,
                ask: step.ask.clone(),
                keys: step.keys.clone(),
                files: step.files.written().to_vec(),
                makes: step.makes.written().to_vec(),
                keep: step.keep.written().to_vec(),
                writes: step.inside.as_ref().map(|inside| inside.writes.clone()),
                internet: step.inside.as_ref().is_some_and(|inside| inside.internet),
            }
        };
        WorkflowKept {
            id: w.id.clone(),
            name: w.name.clone(),
            at_once: w.at_once,
            steps: w.steps.iter().map(step).collect(),
        }
    }
}

impl WorkflowKept {
    /// The workflow; none when it has something this VYRON does not know.
    fn read(self) -> Option<Workflow> {
        let all = self.steps.len();
        let step = |(at, step): (usize, StepKept)| {
            let act = match (step.run, step.check, step.extension) {
                (Some(command), None, None) => Act::Command(command),
                (None, Some(word), None) => {
                    Act::Check(Check::ALL.into_iter().find(|c| c.word() == word)?)
                }
                (None, None, Some(command)) => Act::Extension(command),
                _ => return None,
            };
            let on = |word: &String| System::ALL.into_iter().find(|on| on.word() == word);
            Some(Step {
                id: step.id,
                name: step.name,
                act,
                needs: step
                    .needs
                    .iter()
                    .all(|n| *n < all && *n != at)
                    .then_some(step.needs)?,
                when: When::ALL.into_iter().find(|w| w.word() == step.when)?,
                on: step.on.iter().map(on).collect::<Option<_>>()?,
                limit: step.limit,
                tries: step.tries,
                ask: step.ask,
                keys: step.keys,
                files: Files::new(step.files),
                makes: Files::new(step.makes),
                keep: Files::new(step.keep),
                inside: step.writes.map(|writes| Inside {
                    writes,
                    internet: step.internet,
                }),
                line: 1,
            })
        };
        Some(Workflow {
            id: self.id,
            name: self.name,
            line: 1,
            steps: self
                .steps
                .into_iter()
                .enumerate()
                .map(step)
                .collect::<Option<_>>()?,
            at_once: self.at_once,
            // Of its file, not of a run.
            start: Vec::new(),
            target: None,
            goes_back: false,
        })
    }
}

impl From<&How> for HowKept {
    fn from(how: &How) -> HowKept {
        let found = |found: &Found| {
            let mut kept = FoundKept {
                file: found.file.clone(),
                line: found.line,
                rule: String::new(),
                said: None,
                uses: None,
                nowhere: None,
            };
            match &found.why {
                Why::Rule(rule) => kept.rule = (*rule).to_owned(),
                Why::Said(said) => kept.said = Some(secrets::mask_text(said)),
                Why::Uses(to, why) => {
                    kept.uses = Some(to.clone());
                    kept.said = Some(secrets::mask_text(why));
                }
                Why::Nowhere(place) => kept.nowhere = Some(place.clone()),
            }
            kept
        };
        match how {
            How::Passed => HowKept::Passed,
            How::Unchanged(at) => HowKept::Unchanged(*at),
            How::Failed(code) => HowKept::Failed(*code),
            How::Found(first, all) => HowKept::Found {
                first: first.iter().map(found).collect(),
                all: *all,
            },
            How::NotAll => HowKept::NotAll,
            How::TimedOut(limit) => HowKept::TimedOut(*limit),
            How::Stopped => HowKept::Stopped,
            How::Refused => HowKept::Refused,
            How::NoKey(name) => HowKept::NoKey(name.clone()),
            How::NoWall(Lack::System) => HowKept::NoWall(LackKept::System),
            How::NoWall(Lack::Kernel) => HowKept::NoWall(LackKept::Kernel),
            How::NoWallThere => HowKept::NoWallThere,
            How::Unkept(why) => HowKept::Unkept(match why.clone() {
                Unkept::Nothing(name) => UnkeptKept::Nothing(name),
                Unkept::Unread(path) => UnkeptKept::Unread(path),
                Unkept::Moved(path) => UnkeptKept::Moved(path),
                Unkept::TooMuch(files, bytes) => UnkeptKept::TooMuch(files, bytes),
                Unkept::NoPlace => UnkeptKept::NoPlace,
                Unkept::Disk(why) => UnkeptKept::Disk(why),
            }),
            How::Unable(why) => HowKept::Unable(match why.clone() {
                Unable::Nobody => UnableKept::Nobody,
                Unable::Nothing(name) => UnableKept::Nothing(name),
                Unable::Unread(path) => UnableKept::Unread(path),
                Unable::TooMuch(files) => UnableKept::TooMuch(files),
                Unable::Said(why) => UnableKept::Said(secrets::mask_text(&why)),
            }),
            How::NotStarted(why) => HowKept::NotStarted(why.clone()),
            How::Lost => HowKept::Lost,
            How::Skipped(at) => HowKept::Skipped(*at),
            How::Aside(Aside::Elsewhere) => HowKept::Elsewhere,
            How::Aside(Aside::NoFailure) => HowKept::NoFailure,
        }
    }
}

impl HowKept {
    fn read(self) -> How {
        // A rule that is gone names nothing any more; its place is counted.
        let found = |found: FoundKept| {
            Some(Found {
                file: found.file,
                line: found.line,
                why: match (found.uses, found.nowhere, found.said) {
                    (Some(to), _, why) => Why::Uses(to, why.unwrap_or_default()),
                    (None, Some(place), _) => Why::Nowhere(place),
                    (None, None, Some(said)) => Why::Said(said),
                    (None, None, None) => Why::Rule(security::rule(&found.rule)?.id),
                },
            })
        };
        match self {
            HowKept::Passed => How::Passed,
            HowKept::Unchanged(at) => How::Unchanged(at),
            HowKept::Failed(code) => How::Failed(code),
            HowKept::Found { first, all } => {
                How::Found(first.into_iter().filter_map(found).collect(), all)
            }
            HowKept::NotAll => How::NotAll,
            HowKept::TimedOut(limit) => How::TimedOut(limit),
            HowKept::Stopped => How::Stopped,
            HowKept::Refused => How::Refused,
            HowKept::NoKey(name) => How::NoKey(name),
            HowKept::NoWall(LackKept::System) => How::NoWall(Lack::System),
            HowKept::Unkept(why) => How::Unkept(match why {
                UnkeptKept::Nothing(name) => Unkept::Nothing(name),
                UnkeptKept::Unread(path) => Unkept::Unread(path),
                UnkeptKept::Moved(path) => Unkept::Moved(path),
                UnkeptKept::TooMuch(files, bytes) => Unkept::TooMuch(files, bytes),
                UnkeptKept::NoPlace => Unkept::NoPlace,
                UnkeptKept::Disk(why) => Unkept::Disk(why),
            }),
            HowKept::NoWall(LackKept::Kernel) => How::NoWall(Lack::Kernel),
            HowKept::NoWallThere => How::NoWallThere,
            HowKept::Unable(why) => How::Unable(match why {
                UnableKept::Nobody => Unable::Nobody,
                UnableKept::Nothing(name) => Unable::Nothing(name),
                UnableKept::Unread(path) => Unable::Unread(path),
                UnableKept::TooMuch(files) => Unable::TooMuch(files),
                UnableKept::Said(why) => Unable::Said(why),
            }),
            HowKept::NotStarted(why) => How::NotStarted(why),
            HowKept::Lost => How::Lost,
            HowKept::Skipped(at) => How::Skipped(at),
            HowKept::Elsewhere => How::Aside(Aside::Elsewhere),
            HowKept::NoFailure => How::Aside(Aside::NoFailure),
        }
    }
}

/// A step of a run that was kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastStep {
    /// Whether it started.
    pub started: bool,
    /// What is left of it, once it was over.
    pub left: Option<Left>,
    /// Its last lines, their secrets masked.
    pub said: Vec<String>,
    /// Whether it said more before.
    pub cut: bool,
}

/// Where a run that was kept is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// A VYRON runs it now.
    Runs,
    /// The VYRON that ran it is gone, and it was not over.
    Interrupted,
    /// It is over.
    Over,
}

/// A run that was kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    file: PathBuf,
    /// When it started, in milliseconds since 1970.
    pub at: i64,
    /// When the last thing happened.
    pub last: i64,
    /// What ran.
    pub workflow: Workflow,
    /// Its steps.
    pub steps: Vec<PastStep>,
    /// The first step, in time, that did not pass.
    pub broken: Option<usize>,
    /// How long it ran, without the time between two parts.
    pub took: Duration,
    /// Where it is.
    pub stands: Stands,
}

impl Past {
    /// The file it is kept in: what names it.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// What came of it, once it is over.
    pub fn over(&self) -> Option<Over> {
        let steps: Option<Vec<Left>> = self.steps.iter().map(|step| step.left.clone()).collect();
        Some(Over {
            steps: steps.filter(|_| self.stands == Stands::Over)?,
            broken: self.broken,
            took: self.took,
        })
    }

    /// Whether what is left of it can be done: it was cut by the end of
    /// VYRON or by the person, who can also agree now to what they refused,
    /// give the key that was not there, and install the extension.
    pub fn can_resume(&self) -> bool {
        let stopped = |step: &PastStep| {
            let how = step.left.as_ref().map(|left| &left.how);
            matches!(
                how,
                Some(How::Stopped | How::Refused | How::NoKey(_) | How::Unable(_))
            )
        };
        match self.stands {
            Stands::Runs => false,
            Stands::Interrupted => true,
            Stands::Over => self.steps.iter().any(stopped),
        }
    }

    /// The step it was at: the first one that was cut, or did not start.
    pub fn cut_at(&self) -> Option<usize> {
        let before = self.before();
        let cut = before.steps.iter().position(|was| *was == Was::Cut);
        cut.or_else(|| before.steps.iter().position(|was| *was == Was::Waiting))
    }

    /// Whether this workflow is the one that ran, wherever it is in its file.
    pub fn is_of(&self, workflow: &Workflow) -> bool {
        WorkflowKept::from(&self.workflow) == WorkflowKept::from(workflow)
    }

    /// Where it was when it was cut.
    fn before(&self) -> Before {
        let steps = self.steps.iter().map(|step| match &step.left {
            None if step.started => Was::Cut,
            None => Was::Waiting,
            Some(left) => match left.how {
                How::Stopped => Was::Cut,
                // Looked at again: it depends on the others only.
                How::Skipped(_) | How::Aside(_) => Was::Waiting,
                // None started, or not to its end.
                How::Refused | How::NoKey(_) | How::Unable(_) => Was::Waiting,
                How::Passed
                | How::Unchanged(_)
                | How::Failed(_)
                | How::Found(..)
                | How::NotAll
                | How::TimedOut(_)
                | How::NoWall(_)
                | How::NoWallThere
                | How::Unkept(_)
                | How::NotStarted(_)
                | How::Lost => Was::Over(left.clone()),
            },
        });
        let steps: Vec<Was> = steps.collect();
        let kept = |at: &usize| matches!(steps[*at], Was::Over(_));
        Before {
            broken: self.broken.filter(kept),
            steps,
        }
    }

    /// A file of the project that changed since it was cut, if there is one:
    /// what had passed may no longer.
    pub fn changed_since(
        &self,
        root: &Path,
        exclude: &Exclude,
        stop: &AtomicBool,
    ) -> Option<PathBuf> {
        let last = SystemTime::UNIX_EPOCH + Duration::from_millis(u64::try_from(self.last).ok()?);
        let after = |file: &PathBuf| {
            let meta = std::fs::metadata(root.join(file)).and_then(|m| m.modified());
            meta.is_ok_and(|changed| changed > last)
        };
        list_files(root, exclude, stop).0.into_iter().find(after)
    }
}

/// How each step that names its files ended the last time, by what it read
/// then.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Passed(HashMap<String, Last>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Last {
    /// When it was over.
    at: i64,
    /// Since when it passes, and what it made; none when it failed.
    passed: Option<(i64, String)>,
}

impl Passed {
    fn hear(&mut self, end: End) {
        let Some(PrintKept { read, made }) = end.print else {
            return;
        };
        if self.0.get(&read).is_some_and(|last| last.at > end.at) {
            return;
        }
        let since = match end.how {
            HowKept::Passed => Some(end.at),
            HowKept::Unchanged(at) => Some(at),
            _ => None,
        };
        let last = Last {
            at: end.at,
            passed: since.map(|since| (since, made)),
        };
        self.0.insert(read, last);
    }

    /// When the step that reads this passed, and what it made, if the last
    /// time is not too far.
    pub(crate) fn of(&self, read: &str) -> Option<(i64, Print)> {
        let (at, made) = self.0.get(read)?.passed.clone()?;
        // A time to come: the clock was set back, and says nothing.
        let ago = u64::try_from(now().checked_sub(at)?).ok()?;
        (Duration::from_millis(ago) < LASTS).then(|| {
            let read = read.to_owned();
            (at, Print { read, made })
        })
    }
}

/// The runs of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book(PathBuf);

impl Book {
    /// Those kept in this folder, that need not be there.
    pub fn new(folder: PathBuf) -> Book {
        Book(folder)
    }

    /// The runs that can be read, the last first. Those of a newer VYRON are
    /// left as they are.
    pub fn all(&self) -> Vec<Past> {
        let files = self.files();
        files.iter().filter_map(|file| read(file)).collect()
    }

    /// The steps that passed, by what they read.
    pub fn passed(&self) -> Passed {
        let mut passed = Passed::default();
        for file in self.files() {
            let Ok(text) = std::fs::read(&file) else {
                continue;
            };
            let mut lines = text.split(|b| *b == b'\n');
            let head = lines.next().map(serde_json::from_slice);
            if !matches!(head, Some(Ok(Line::Run(head))) if head.v == VERSION) {
                continue;
            }
            for line in lines {
                if let Ok(Line::Ends(end)) = serde_json::from_slice(line) {
                    passed.hear(*end);
                }
            }
        }
        passed
    }

    /// The files of the runs, the last first: their names start with their
    /// time.
    fn files(&self) -> Vec<PathBuf> {
        let there = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut files: Vec<PathBuf> = there
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
            .collect();
        files.sort();
        files.reverse();
        files
    }

    /// Keeps a run that starts now, and forgets the oldest.
    pub fn start(&self, workflow: &Workflow) -> io::Result<Pen> {
        let id = TaskId::random()?.to_string();
        let at = now();
        let file = self.0.join(format!("{at:013}-{}.jsonl", &id[..8]));
        let held = Held::lock(&file, Duration::ZERO)?;
        drop(safe_file::create(&file, true)?);
        let head = Line::Run(Head {
            v: VERSION,
            at,
            workflow: workflow.into(),
        });
        write(&file, &head)?;
        for old in self.files().iter().skip(RUNS) {
            // One that cannot be read may be of a newer VYRON, and one that
            // runs is not old.
            if read(old).is_some_and(|past| past.stands != Stands::Runs) {
                forget(old)?;
            }
        }
        Ok(Pen::new(file, held, workflow.steps.len(), Duration::ZERO))
    }

    /// Goes on with a run that was cut: what to write in, and where it was.
    /// An error of the kind `WouldBlock` when another window has it.
    pub fn resume(&self, past: &Past) -> io::Result<(Pen, Before)> {
        let held = Held::lock(&past.file, Duration::ZERO)?;
        // Another window may have ended it meanwhile.
        let now_there = replay(&past.file).ok_or(io::ErrorKind::NotFound)?;
        if now_there.last != past.last || !now_there.can_resume() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        write(&past.file, &Line::Resumes { at: now() })?;
        let before = now_there.before();
        let pen = Pen::new(past.file.clone(), held, past.steps.len(), now_there.took);
        Ok((pen, before))
    }

    /// Forgets all the runs, but those that go on. How many were forgotten.
    pub fn erase(&self) -> io::Result<usize> {
        let mut count = 0;
        for file in self.files() {
            if runs(&file) {
                continue;
            }
            forget(&file)?;
            count += 1;
        }
        Ok(count)
    }
}

/// Writes what happens in a run, as it happens.
pub struct Pen {
    file: PathBuf,
    /// Says that this run goes on.
    held: Held,
    said: Vec<(VecDeque<String>, bool)>,
    before: Duration,
    trouble: Option<io::Error>,
}

impl Pen {
    fn new(file: PathBuf, held: Held, steps: usize, before: Duration) -> Pen {
        Pen {
            file,
            held,
            said: vec![Default::default(); steps],
            before,
            trouble: None,
        }
    }

    /// The steps that passed in the runs kept with this one.
    pub fn passed(&self) -> Passed {
        let folder = self.file.parent().unwrap_or(Path::new(""));
        Book::new(folder.to_path_buf()).passed()
    }

    /// Writes this, if it is to be kept. To be told before anything else
    /// starts: what is not written is done again.
    pub fn hear(&mut self, said: &Said) {
        let line = match said {
            Said::Line(at, line) => {
                if let Some((lines, cut)) = self.said.get_mut(*at) {
                    if lines.len() == LINES {
                        lines.pop_front();
                        *cut = true;
                    }
                    let line = line.trim_end_matches(['\r', '\n']);
                    lines.push_back(line.chars().take(WIDE).collect());
                }
                return;
            }
            // Asked again if it is cut there.
            Said::Goes(_) | Said::Again(..) | Said::Asks(_) => return,
            Said::Starts(step) => Line::Starts {
                step: *step,
                at: now(),
            },
            Said::Ends(step, left) => {
                let (lines, cut) = self
                    .said
                    .get_mut(*step)
                    .map(std::mem::take)
                    .unwrap_or_default();
                // Together: a key can take several lines.
                let text = secrets::mask_text(&Vec::from(lines).join("\n"));
                Line::Ends(Box::new(End {
                    step: *step,
                    at: now(),
                    how: (&left.how).into(),
                    took: left.took,
                    tries: left.tries,
                    id: left.id.map(|id| id.to_string()),
                    said: text.lines().map(str::to_owned).collect(),
                    cut,
                    print: match &left.seen {
                        Seen::Print(Print { read, made }) => Some(PrintKept {
                            read: read.clone(),
                            made: made.clone(),
                        }),
                        Seen::Nothing | Seen::Doubt(_) => None,
                    },
                    kept: left.kept.map(|id| id.to_string()),
                }))
            }
        };
        self.write(&line);
    }

    /// Writes that all is over. The first thing that could not be written, if
    /// there is one: the run is not less good for it.
    pub fn over(mut self, over: &mut Over) -> io::Result<()> {
        over.took += self.before;
        self.write(&Line::Over {
            at: now(),
            took: u64::try_from(over.took.as_millis()).unwrap_or(u64::MAX),
        });
        drop(self.held);
        let _ = std::fs::remove_file(self.file.with_extension("lock"));
        self.trouble.map_or(Ok(()), Err)
    }

    fn write(&mut self, line: &Line) {
        if self.trouble.is_none() {
            self.trouble = write(&self.file, line).err();
        }
    }
}

pub(crate) fn now() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn write(file: &Path, line: &Line) -> io::Result<()> {
    let text = serde_json::to_vec(line).map_err(io::Error::other)?;
    safe_file::append_line(file, &text)
}

fn forget(file: &Path) -> io::Result<()> {
    std::fs::remove_file(file)?;
    let _ = std::fs::remove_file(file.with_extension("lock"));
    Ok(())
}

/// Whether a VYRON runs it now.
fn runs(file: &Path) -> bool {
    file.with_extension("lock").exists()
        && Held::lock(file, Duration::ZERO).is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
}

/// The run of this file, and where it is.
fn read(file: &Path) -> Option<Past> {
    let mut past = replay(file)?;
    if past.stands == Stands::Interrupted && runs(file) {
        past.stands = Stands::Runs;
    }
    Some(past)
}

/// Goes through what happened again. A line that is not understood, cut by
/// the end of VYRON, did not happen: what it told is done again.
fn replay(file: &Path) -> Option<Past> {
    let text = std::fs::read(file).ok()?;
    let mut lines = text
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<Line>(line).ok());
    let Some(Line::Run(head)) = lines.next() else {
        return None;
    };
    if head.v != VERSION {
        return None;
    }
    let workflow = head.workflow.read()?;
    let mut past = Past {
        file: file.to_path_buf(),
        at: head.at,
        last: head.at,
        steps: vec![PastStep::default(); workflow.steps.len()],
        workflow,
        broken: None,
        took: Duration::ZERO,
        stands: Stands::Interrupted,
    };
    // Since when it runs, and how long it had run before.
    let (mut since, mut before) = (head.at, Duration::ZERO);
    let between = |from: i64, to: i64| Duration::from_millis(to.saturating_sub(from).max(0) as u64);
    for line in lines {
        match line {
            Line::Run(_) => return None,
            Line::Starts { step, at } => {
                past.last = at;
                let step = past.steps.get_mut(step)?;
                *step = PastStep {
                    started: true,
                    ..PastStep::default()
                };
            }
            Line::Ends(end) => {
                past.last = end.at;
                let how = end.how.read();
                if past.broken.is_none() && !how.is_fine() {
                    past.broken = Some(end.step);
                }
                let step = past.steps.get_mut(end.step)?;
                step.said = end.said;
                step.cut = end.cut;
                step.left = Some(Left {
                    id: None,
                    how,
                    took: end.took,
                    tries: end.tries,
                    seen: end.print.map_or(Seen::Nothing, |PrintKept { read, made }| {
                        Seen::Print(Print { read, made })
                    }),
                    kept: end.kept.and_then(|id| id.parse().ok()),
                });
            }
            Line::Resumes { at } => {
                before = past.took;
                (since, past.last) = (at, at);
                past.stands = Stands::Interrupted;
                let was = past.before();
                past.broken = was.broken;
                for (step, was) in past.steps.iter_mut().zip(was.steps) {
                    match was {
                        Was::Over(_) => {}
                        Was::Cut => {
                            *step = PastStep {
                                started: true,
                                ..PastStep::default()
                            }
                        }
                        Was::Waiting => *step = PastStep::default(),
                    }
                }
            }
            Line::Over { at, took } => {
                past.last = at;
                past.took = Duration::from_millis(took);
                past.stands = Stands::Over;
                continue;
            }
        }
        past.took = before + between(since, past.last);
    }
    // Only its last line is missing: there is nothing left to do.
    if past.steps.iter().all(|step| step.left.is_some()) {
        past.stands = Stands::Over;
    }
    Some(past)
}
