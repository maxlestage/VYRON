//! One job: the project at its commit in a new folder, the workflow it names,
//! and what comes of it.

use crate::settings::Project;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_artifacts::Shelf;
use vyron_collaboration::wire::{Given, NotRun, WorkState, WorkStep};
use vyron_core::process::{self, Ended, Order, Outputs, Step};
use vyron_filesystem::{Exclude, tasks};
use vyron_platform_core::TaskId;
use vyron_workflow::{Act, FILE, How, Keys, Left, Over, Said, With, Workflow};

/// How long Git may take to bring the project.
const BRINGS: Duration = Duration::from_secs(30 * 60);
/// How much of what the steps write is kept, in letters: the end.
const MOST_LINES: usize = 150_000;

/// How a job goes: what the server is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Where it is.
    pub state: WorkState,
    /// Its steps.
    pub steps: Vec<WorkStep>,
    /// The end of what they wrote.
    pub lines: String,
    /// Why it did not run.
    pub why: Option<NotRun>,
}

impl Default for Report {
    fn default() -> Report {
        Report {
            state: WorkState::Runs,
            steps: Vec::new(),
            lines: String::new(),
            why: None,
        }
    }
}

impl Report {
    fn line(&mut self, line: &str) {
        self.lines.push_str(line.trim_end_matches(['\r', '\n']));
        self.lines.push('\n');
        // Not at each line: a program may write without end.
        if self.lines.len() > 2 * MOST_LINES {
            let mut from = self.lines.len() - MOST_LINES;
            while !self.lines.is_char_boundary(from) {
                from += 1;
            }
            let from = self.lines[from..]
                .find('\n')
                .map_or(from, |at| from + at + 1);
            self.lines.drain(..from);
        }
    }
}

/// Where a job works.
pub struct Site<'a> {
    /// The folder of the worker.
    pub folder: &'a Path,
    /// The program that puts up a wall around a step, where there is one.
    pub wall: Option<&'a Path>,
}

impl Site<'_> {
    /// Where the project of a job is.
    pub fn work(&self, given: &Given) -> PathBuf {
        self.folder.join("work").join(given.job.to_string())
    }

    /// Where what its workflow makes is kept.
    pub fn shelf(&self, given: &Given) -> Shelf {
        let shelf = self.folder.join("made").join(given.workspace.to_string());
        Shelf::new(shelf)
    }

    /// What a cut left behind.
    pub fn clean(&self) {
        let _ = std::fs::remove_dir_all(self.folder.join("work"));
    }
}

/// Runs Git there, without anything to ask to anyone. What it wrote is only
/// said to have failed: an address may have a password in it.
fn git(root: &Path, args: &[&str], stop: &AtomicBool, tick: &mut dyn FnMut()) -> bool {
    let Ok(id) = TaskId::random() else {
        return false;
    };
    let mut through: Vec<OsString> = vec!["git".into()];
    // Nothing of what is brought runs by itself.
    through.extend(["-c", "core.hooksPath=/dev/null"].map(OsString::from));
    through.extend(args.iter().map(OsString::from));
    let given = |name: &str, value: &str| (name.into(), Some(value.into()));
    let order = Order {
        id,
        command: String::new(),
        through,
        folder: root.to_path_buf(),
        room: None,
        limit: Some(BRINGS),
        env: vec![
            given("GIT_TERMINAL_PROMPT", "0"),
            given("GIT_ALLOW_PROTOCOL", "file:git:http:https:ssh"),
        ],
        outputs: Outputs::Together,
        may: &|| true,
    };
    let done = process::run(order, stop, &mut |step| {
        if step == Step::Tick {
            tick();
        }
    });
    matches!(done.ended(), Ended::Succeeded)
}

/// Brings the project at this commit in a new folder, and nothing else of it
/// when the server of Git lets one ask for a commit alone.
fn brings(
    root: &Path,
    given: &Given,
    stop: &AtomicBool,
    tick: &mut dyn FnMut(),
) -> Result<(), NotRun> {
    std::fs::create_dir_all(root).map_err(|_| NotRun::Settings)?;
    let mut git = |args: &[&str]| git(root, args, stop, tick);
    let commit = given.commit.as_str();
    let alone = ["fetch", "-q", "--no-tags", "--depth", "1", "origin", commit];
    let whole = [
        "fetch",
        "-q",
        "--no-tags",
        "origin",
        "+refs/heads/*:refs/heads/*",
    ];
    let there = git(&["init", "-q", "-b", "worker"])
        && git(&["remote", "add", "origin", "--", &given.remote])
        && (git(&alone) || git(&whole));
    if !there {
        return Err(NotRun::Unreached);
    }
    match git(&["checkout", "-q", "--detach", commit]) {
        true => Ok(()),
        false => Err(NotRun::Unpushed),
    }
}

/// The workflow to run, as the project has it at this commit.
fn workflow(root: &Path, id: &str) -> Result<Workflow, NotRun> {
    let text = std::fs::read_to_string(root.join(FILE)).map_err(|_| NotRun::NoFile)?;
    let all = vyron_workflow::read(&text, &tasks::detect(root).0).map_err(|_| NotRun::Faulty)?;
    let found = all.into_iter().find(|one| one.id == id);
    let found = found.ok_or(NotRun::Unknown)?;
    // Where it goes is decided by a person, before their screen.
    match found.target.is_some() || found.goes_back {
        true => Err(NotRun::Delivers),
        false => Ok(found),
    }
}

fn state(how: &How) -> WorkState {
    match how {
        How::Passed | How::Unchanged(_) => WorkState::Done,
        How::Stopped | How::Refused | How::Skipped(_) | How::Aside(_) => WorkState::Stopped,
        _ => WorkState::Failed,
    }
}

/// Why a step did not pass, when its lines do not say it.
fn why(left: &Left) -> Option<String> {
    Some(match &left.how {
        How::Refused => "it waits for an agreement: nobody is there to give it".into(),
        How::NoKey(name) => format!("its key {name} is not in worker.toml"),
        How::NoWall(_) | How::NoWallThere => "this computer has no wall for it".into(),
        How::Unable(_) => "it needs an extension, and a worker has none".into(),
        How::TimedOut(limit) => format!("it was stopped after {} s", limit.as_secs()),
        How::Unkept(_) => "what it made could not be kept".into(),
        How::NotStarted(why) => why.clone(),
        How::Lost => "nobody knows how it ended".into(),
        _ => return None,
    })
}

/// Runs a job, and tells `say` how it goes as it does: it answers whether it
/// goes on.
pub fn run(
    site: &Site,
    given: &Given,
    project: &Project,
    stop: &AtomicBool,
    say: &mut dyn FnMut(&Report, bool),
) -> (Report, Option<Over>) {
    let root = site.work(given);
    let mut report = Report::default();
    let brought = brings(&root, given, stop, &mut || say(&report, false));
    let workflow = brought.and_then(|()| workflow(&root, &given.workflow));
    let workflow = match workflow {
        Ok(workflow) => workflow,
        Err(why) => {
            report.state = match stop.load(Ordering::Relaxed) {
                true => WorkState::Stopped,
                false => WorkState::Failed,
            };
            report.why = Some(why);
            return (report, None);
        }
    };
    let step = |step: &vyron_workflow::Step| WorkStep {
        name: step.name.clone(),
        state: WorkState::Waits,
    };
    report.steps = workflow.steps.iter().map(step).collect();
    let keys: Keys = project.keys.clone().into_iter().collect();
    let shelf = site.shelf(given);
    let with = With {
        root: &root,
        exclude: &Exclude::default(),
        may: &|| !stop.load(Ordering::Relaxed),
        keys: &keys,
        answers: None,
        passed: None,
        shelf: Some(&shelf),
        wall: site.wall,
        room: None,
        checks: None,
        told: &[("CI".to_owned(), "true".to_owned())],
    };
    let over = vyron_workflow::run(&workflow, &with, stop, &mut |said| {
        let name = |at: usize| workflow.steps[at].name.as_str();
        let moved = !matches!(said, Said::Line(..) | Said::Goes(_));
        match said {
            Said::Asks(_) | Said::Goes(_) => {}
            Said::Starts(at) => {
                report.steps[at].state = WorkState::Runs;
                report.line(&format!("── {}", name(at)));
                if let Act::Command(command) = &workflow.steps[at].act {
                    report.line(&format!("$ {command}"));
                }
            }
            Said::Line(at, line) => match workflow.steps.len() {
                1 => report.line(&line),
                // Several go at once: each line says whose it is.
                _ => report.line(&format!("{} │ {line}", workflow.steps[at].id)),
            },
            Said::Again(at, time) => report.line(&format!("── {} ({time})", name(at))),
            Said::Ends(at, left) => {
                report.steps[at].state = state(&left.how);
                if let Some(why) = why(&left) {
                    report.line(&format!("── {}: {why}", name(at)));
                }
            }
        }
        say(&report, moved);
    });
    report.state = match over.broken {
        None => WorkState::Done,
        Some(_) if stop.load(Ordering::Relaxed) => WorkState::Stopped,
        Some(_) => WorkState::Failed,
    };
    (report, Some(over))
}
