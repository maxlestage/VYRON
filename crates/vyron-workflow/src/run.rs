//! Goes through the steps of a workflow.

use crate::file::{Act, Check, Step, Workflow};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
    pub may: &'a dyn Fn() -> bool,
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
    /// The person stopped it.
    Stopped,
    /// Its command did not start, and why.
    NotStarted(String),
    /// The system lost its command from sight: nobody knows how it ended.
    Lost,
    /// It was not run: this step, before it, did not pass.
    Skipped(usize),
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
    /// Which run of a command it was; none for a check, or when it did not
    /// run.
    pub id: Option<TaskId>,
    /// How it ended.
    pub how: How,
    /// How long it took.
    pub took: Duration,
}

/// A workflow that is over: what is left of each of its steps, all of them,
/// in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "it may not have passed"]
pub struct Over {
    /// One for each step.
    pub steps: Vec<Left>,
    /// How long it took from the first to the last.
    pub took: Duration,
}

impl Over {
    /// Whether every step passed.
    pub fn passed(&self) -> bool {
        self.steps.iter().all(|left| left.how == How::Passed)
    }

    /// The step that stopped it, when one did.
    pub fn broken(&self) -> Option<usize> {
        self.steps.iter().position(|left| left.how != How::Passed)
    }
}

/// Runs a workflow to its end, or to the first step that does not pass, on
/// this thread, and tells `say` what happens. Set `stop` to stop it, with the
/// command that runs.
pub fn run(workflow: &Workflow, with: &With, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Over {
    let start = Instant::now();
    let mut steps: Vec<Left> = Vec::new();
    let mut broken = None;
    for (at, step) in workflow.steps.iter().enumerate() {
        let left = match broken {
            Some(before) => Left {
                id: None,
                how: How::Skipped(before),
                took: Duration::ZERO,
            },
            None => {
                say(Said::Starts(at));
                let left = one(at, step, with, stop, say);
                say(Said::Ends(at, left.clone()));
                left
            }
        };
        if broken.is_none() && left.how != How::Passed {
            broken = Some(at);
        }
        steps.push(left);
    }
    Over {
        steps,
        took: start.elapsed(),
    }
}

fn one(at: usize, step: &Step, with: &With, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Left {
    match &step.act {
        Act::Command(command) => {
            let id = match TaskId::random() {
                Ok(id) => id,
                Err(e) => {
                    return Left {
                        id: None,
                        how: How::NotStarted(e.to_string()),
                        took: Duration::ZERO,
                    };
                }
            };
            let order = Order {
                id,
                command: command.clone(),
                through: Vec::new(),
                folder: with.root.to_path_buf(),
                limit: None,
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
                how: how(done.ended()),
                took: done.took(),
            }
        }
        Act::Check(check) => {
            let start = Instant::now();
            Left {
                id: None,
                how: look(*check, with, stop),
                took: start.elapsed(),
            }
        }
    }
}

fn how(ended: &Ended) -> How {
    match ended {
        Ended::Succeeded => How::Passed,
        Ended::Failed(code) => How::Failed(*code),
        // It is given no limit.
        Ended::Stopped | Ended::TimedOut => How::Stopped,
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
