//! Two solutions of the same mission, tried one after the other: each in a
//! copy of the project of its own, where its changes are made and the tests
//! run. The project itself is never written, and neither solution sees the
//! other.
//!
//! A test that fails may have failed before: only then are the tests of the
//! project as it is run too, to tell what a solution breaks from what was
//! broken.

use crate::aside::{Aside, LIMITS, Problem, Store};
use crate::behind::Behind;
use crate::proof;
use crate::review::{self, Unwritten, Written};
use crate::tools::excluded;
use crate::{Change, Permit, Workspace};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::copies::Keeper;
use vyron_filesystem::{By, Changes, Door};
use vyron_understand::health::{self, Files, Health};
use vyron_understand::test_radar::Run;

/// What is tried.
#[derive(Debug, Clone)]
pub struct Trial {
    /// The project.
    pub root: PathBuf,
    /// The names never looked into.
    pub exclude: Vec<String>,
    /// Where the copies go.
    pub place: Store,
    /// The program that puts up the wall around the tests, where there is
    /// one.
    pub wall: Option<PathBuf>,
    /// The command of the tests; none when the project has none that is
    /// known.
    pub command: Option<String>,
    /// The leave to run what the project holds.
    pub permit: Permit,
    /// The changes of each solution.
    pub solutions: [Vec<Part>; 2],
}

/// A change of a solution, as the person would write it: which of its
/// [pieces](review::pieces) they accept.
#[derive(Debug, Clone)]
pub struct Part {
    /// The change.
    pub change: Change,
    /// Its pieces accepted.
    pub accepted: Vec<bool>,
}

/// What is told as it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    /// The tests of this solution, from 0.
    Solution(usize),
    /// Those of the project as it is.
    Project,
}

/// Why a solution could not be tried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The project could not be copied.
    NoCopy(Problem),
    /// This file changed in the project since the solution was made.
    Moved(String),
    /// This file could not be written in the copy, and why.
    NotWritten(String, String),
    /// The tests did not start: why.
    NotRun(String),
}

/// What came of a solution.
#[derive(Debug, Clone)]
pub struct Tried {
    /// The tests, when the project has some.
    pub tests: Option<Tests>,
    /// The points of health it adds to the project, or takes away.
    pub health: i32,
    /// What it adds to do in the project: the kind, and how many.
    pub worse: Vec<(health::Kind, usize)>,
}

/// The tests of a solution.
#[derive(Debug, Clone)]
pub struct Tests {
    /// How they went.
    pub run: Run,
    /// They took too long, and were stopped.
    pub late: bool,
    /// They all pass.
    pub passed: bool,
    /// Those that pass in the project as it is, or are not there, and fail
    /// with the solution.
    pub broken: Vec<String>,
    /// How many failed already.
    pub still: usize,
}

/// A copy of the project, a solution made in it or not.
struct Copy {
    aside: Aside,
    files: Files,
    /// What was written there. Nothing shows this copy: nobody is told.
    _made: Changes,
}

impl Copy {
    fn of(trial: &Trial, changes: &[Part], cancel: &AtomicBool) -> Result<Copy, Trouble> {
        let aside = Aside::prepare(&trial.root, &trial.place, &trial.exclude, cancel, LIMITS);
        let aside = aside.map_err(Trouble::NoCopy)?;
        let made = make(aside.root(), changes)?;
        let files = Files::read(aside.root(), &excluded(&trial.exclude), cancel);
        Ok(Copy {
            aside,
            files,
            _made: made,
        })
    }

    /// Runs the tests in it, behind the wall where there is one.
    fn tests(
        &self,
        trial: &Trial,
        command: &str,
        cancel: &AtomicBool,
    ) -> Result<(Run, bool), Trouble> {
        let mut ws = Workspace::new(self.aside.root(), &trial.exclude);
        let left = self.aside.left().iter().map(|l| l.path.clone());
        ws.set_copy_of(&trial.root, left);
        if let Some(vyron) = &trial.wall {
            ws.set_behind(Behind {
                vyron: vyron.clone(),
                own: self.aside.beside(),
            });
        }
        let ran = ws.run_tests_once(command, &trial.permit, cancel);
        let (mut run, late) = ran.map_err(Trouble::NotRun)?;
        // A file is told as in the project: the copy will not be there.
        // By its real path first, which may end with the other: on macOS,
        // `/var` is `/private/var`.
        let copy = self.aside.root();
        let real = copy.canonicalize().unwrap_or_else(|_| copy.to_path_buf());
        let names = [vyron_core::process::plain(&real), copy.to_path_buf()]
            .map(|folder| format!("{}{MAIN_SEPARATOR}", folder.display()));
        let said = run.results.iter_mut().map(|result| &mut result.message);
        for text in said.chain([&mut run.tail]) {
            for name in &names {
                *text = text.replace(name, "");
            }
        }
        Ok((run, late))
    }

    fn health(&self, tests: Option<&Run>) -> Health {
        self.files.health(tests)
    }
}

/// Makes the changes of a solution in the copy at `root`: all of them, or it
/// is not that solution that is tried. What it wrote there comes back.
fn make(root: &Path, changes: &[Part]) -> Result<Changes, Trouble> {
    let mut door = Door::of_project(root, By::Agent, None);
    // What it replaces is in the project.
    let keeper = Keeper::nowhere();
    let made = changes.iter().try_for_each(|part| {
        let change = &part.change;
        match review::write(&mut door, root, change, &part.accepted, &keeper, true) {
            Ok(Written::Done(_) | Written::Nothing) => Ok(()),
            Err(Unwritten::Moved) => Err(Trouble::Moved(change.path.clone())),
            Err(why) => Err(Trouble::NotWritten(change.path.clone(), why.to_string())),
        }
    });
    let told = door.close();
    made.map(|()| told)
}

/// Tries both solutions, `doing` told as it goes. None when the person
/// stopped it. Blocks, for as long as the tests take.
pub fn compare(
    trial: &Trial,
    cancel: &AtomicBool,
    mut doing: impl FnMut(Doing),
) -> Option<[Result<Tried, Trouble>; 2]> {
    let command = trial.command.as_deref();
    let project = Copy::of(trial, &[], cancel);
    let mut one = |place: usize| {
        let copy = Copy::of(trial, &trial.solutions[place], cancel)?;
        let ran = match command {
            Some(command) => {
                doing(Doing::Solution(place));
                Some(copy.tests(trial, command, cancel)?)
            }
            None => None,
        };
        // The copy goes away here, before the next one is made.
        Ok((copy.files, ran))
    };
    let ran = [one(0), one(1)];
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let project = match project {
        Ok(project) => project,
        Err(why) => return Some([Err(why.clone()), Err(why)]),
    };
    let fails = ran.iter().flatten().any(|(_, ran)| {
        let run = ran.as_ref().map(|(run, _)| run);
        run.is_some_and(|run| !proof::passed(run))
    });
    // Those that fail with a solution may fail without it.
    let before = match command.filter(|_| fails) {
        Some(command) => {
            doing(Doing::Project);
            project.tests(trial, command, cancel).ok()
        }
        None => None,
    };
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let before = before.map(|(run, _)| run);
    let was = project.health(before.as_ref());
    Some(ran.map(|ran| {
        let (files, ran) = ran?;
        let now = files.health(ran.as_ref().map(|(run, _)| run));
        Ok(Tried {
            health: i32::from(now.score) - i32::from(was.score),
            worse: worse(&was, &now),
            tests: ran.map(|(run, late)| told(run, late, before.as_ref())),
        })
    }))
}

/// What a run says, against that of the project as it is.
fn told(run: Run, late: bool, before: Option<&Run>) -> Tests {
    let compared = before.map(|before| proof::compare(before, &run));
    let compared = compared.unwrap_or_default();
    Tests {
        passed: proof::passed(&run),
        broken: compared.broke,
        still: compared.still.len(),
        run,
        late,
    }
}

/// What there is more of to do in a project than there was.
fn worse(was: &Health, now: &Health) -> Vec<(health::Kind, usize)> {
    let count = |health: &Health, kind| {
        let mut steps = health.steps.iter();
        steps.find(|s| s.kind == kind).map_or(0, |s| s.count)
    };
    let more = now.steps.iter().filter_map(|step| {
        let more = step.count.checked_sub(count(was, step.kind))?;
        (more > 0).then_some((step.kind, more))
    });
    more.collect()
}

#[cfg(test)]
mod tests;
