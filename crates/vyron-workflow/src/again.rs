//! Makes again what was kept, from where it says it comes: the project as it
//! was at its commit, in a folder aside, and the same step of the same
//! workflow. The project itself does not change.
//!
//! The same files prove where they come from. Others, or none, say what was
//! not the same: what was in no commit, another command, another tool.

use crate::file::{Act, FILE, Fault, Step, When, Workflow, read};
use crate::keys::Keys;
use crate::origin::is_elsewhere;
use crate::run::{How, Said, With, run};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_artifacts::{Made, Origin, Other, Shelf, Version, differs};
use vyron_filesystem::{Exclude, tasks};
use vyron_git::Repo;

/// What is to be made again, and with what.
pub struct Again<'a> {
    /// What was kept.
    pub version: &'a Version,
    /// Where it was: its folder aside is used, and emptied.
    pub shelf: &'a Shelf,
    /// The project, that may be elsewhere in its history by now.
    pub root: &'a Path,
    /// The files the person leaves out.
    pub exclude: &'a Exclude,
    /// Whether it may still run: asked again before each command.
    pub may: &'a (dyn Fn() -> bool + Sync),
    /// The program of VYRON, that puts up the wall around a step.
    pub wall: Option<&'a Path>,
    /// Whether the steps before it are done again too. Without, they are only
    /// when it fails alone.
    pub before: bool,
}

/// What happens as it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doing {
    /// The project is copied as it was.
    Copies,
    /// This step starts, by its name.
    Step(String),
    /// It wrote this.
    Line(String),
}

/// What came out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remade {
    /// The files made now. The same ones have the same name:
    /// [`Version::id`].
    pub version: Version,
    /// What was not the same around them.
    pub others: Vec<Other>,
    /// Whether steps before it could be done again too, and were not.
    pub more: bool,
}

/// Why nothing was made again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unmade {
    /// It was told to stop.
    Stopped,
    /// No commit is known for it.
    NoCommit,
    /// This commit is not on this computer any more.
    Gone(String),
    /// Another window does the same for this project.
    Busy,
    /// The project could not be copied as it was, and why.
    NoCopy(String),
    /// There was no file of the workflows in this commit, or it cannot be
    /// read.
    NoFile,
    /// What was wrong in it, first.
    Faulty(Fault),
    /// This step was not in it, or kept nothing.
    NoStep(String),
    /// It was made elsewhere than on this computer, where the folder aside is
    /// not.
    Elsewhere,
    /// It waits for an agreement: it may do more than files.
    Asks,
    /// It asks for this key, and what a key signs is never the same twice.
    Key(String),
    /// This step, by its name, did not pass there.
    Broke(String, How),
}

/// Makes the files of a version again, and compares nothing: that is
/// [`vyron_artifacts::compare`]. The person asked for it: the commands are
/// those of a commit of the project they trust.
pub fn again(
    what: &Again,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Doing),
) -> Result<Remade, Unmade> {
    let from = |made: &Made| {
        let origin = made.origin.clone()?;
        Some((made.clone(), origin.commit.clone()?, origin))
    };
    let known = what.version.made.iter().rev().find_map(from);
    let (made, commit, origin) = known.ok_or(Unmade::NoCommit)?;
    if is_elsewhere(&origin) {
        return Err(Unmade::Elsewhere);
    }
    let repo = Repo::discover(what.root).ok_or(Unmade::NoCommit)?;
    if !vyron_git::has_commit(what.root, &commit) {
        return Err(Unmade::Gone(commit));
    }
    let _held = what.shelf.holds_aside().map_err(|e| match e.kind() {
        io::ErrorKind::WouldBlock => Unmade::Busy,
        _ => Unmade::NoCopy(e.to_string()),
    })?;
    let aside = Aside(what.shelf.aside());
    let place = Place {
        repo: &repo,
        root: what.root,
        commit: &commit,
        aside: &aside.0,
    };
    let project = place.copies(stop, tell)?;
    let (workflow, at) = step_of(&project, &made)?;
    let step = &workflow.steps[at];
    if step.ask.is_some() {
        return Err(Unmade::Asks);
    }
    if let Some(key) = step.keys.first() {
        return Err(Unmade::Key(key.clone()));
    }
    let before = before(&workflow, at);
    let alone = part(&workflow, &[], at);
    let all = part(&workflow, &before, at);
    let first = if what.before { &all } else { &alone };
    let mut done = goes(what, &project, first, stop, tell);
    let mut more = !what.before && !before.is_empty();
    if more && matches!(done, Err(Unmade::Broke(_, How::Failed(_)))) {
        // It needs what the others make. From nothing again: it may have left
        // some files there.
        let project = place.copies(stop, tell)?;
        done = goes(what, &project, &all, stop, tell);
        more = false;
    }
    let (version, now) = done?;
    Ok(Remade {
        others: differs(&origin, &now),
        version,
        more,
    })
}

/// The folder aside: gone with this.
struct Aside(PathBuf);

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Where the project is copied, as it was at a commit.
struct Place<'a> {
    repo: &'a Repo,
    root: &'a Path,
    commit: &'a str,
    aside: &'a Path,
}

impl Place<'_> {
    /// Copies it, over what was there: where the project is in the copy.
    fn copies(&self, stop: &AtomicBool, tell: &mut dyn FnMut(Doing)) -> Result<PathBuf, Unmade> {
        if stop.load(Ordering::Relaxed) {
            return Err(Unmade::Stopped);
        }
        tell(Doing::Copies);
        let failed = |e: io::Error| Unmade::NoCopy(e.to_string());
        match std::fs::remove_dir_all(self.aside) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(failed(e)),
            _ => {}
        }
        std::fs::create_dir_all(self.aside).map_err(failed)?;
        // Under its own name: some tools write it in what they make.
        let name = self.repo.root().file_name();
        let to = self.aside.join(name.unwrap_or("project".as_ref()));
        let copied = self.repo.copy_at(self.commit, &to);
        copied.map_err(|e| Unmade::NoCopy(e.to_string()))?;
        // The project may be a folder of its repository.
        let inside = self.repo.relative(self.root).unwrap_or_default();
        Ok(match inside.as_os_str().is_empty() {
            true => to,
            false => to.join(inside),
        })
    }
}

/// The step that made something, in the file of this project.
fn step_of(project: &Path, made: &Made) -> Result<(Workflow, usize), Unmade> {
    let text = std::fs::read_to_string(project.join(FILE)).map_err(|_| Unmade::NoFile)?;
    let tasks = tasks::detect(project).0;
    let workflows = read(&text, &tasks).map_err(|faults| {
        let first = faults.into_iter().next();
        first.map_or(Unmade::NoFile, Unmade::Faulty)
    })?;
    let none = || Unmade::NoStep(made.step.clone());
    let mut workflows = workflows.into_iter();
    let workflow = workflows.find(|w| w.id == made.workflow).ok_or_else(none)?;
    let its = |step: &Step| step.id == made.step && !step.keep.is_empty();
    let at = workflow.steps.iter().position(its).ok_or_else(none)?;
    Ok((workflow, at))
}

/// The steps a step needs, near or far, that may make something it reads.
/// None that waits for the person or asks for a key: it may publish.
fn before(workflow: &Workflow, at: usize) -> Vec<usize> {
    let mut left = workflow.steps[at].needs.clone();
    let mut all = Vec::new();
    while let Some(one) = left.pop() {
        if !all.contains(&one) {
            all.push(one);
            left.extend(&workflow.steps[one].needs);
        }
    }
    all.retain(|one| {
        let step = &workflow.steps[*one];
        let elsewhere = !step.on.is_empty() && !step.on.iter().any(|system| system.is_here());
        let walled = step.inside.as_ref().is_some_and(|i| !i.writes.is_empty());
        // One that says all it reads, and nothing it makes, makes nothing.
        let makes = !step.makes.is_empty() || !step.keep.is_empty() || walled;
        matches!(step.act, Act::Command(_))
            && step.ask.is_none()
            && step.keys.is_empty()
            && step.when == When::Passed
            && !elsewhere
            && (step.files.is_empty() || makes)
    });
    all.sort_unstable();
    all
}

/// A workflow of these steps and this one, that wait for each other as they
/// did.
fn part(workflow: &Workflow, before: &[usize], at: usize) -> Workflow {
    let these: Vec<usize> = before.iter().copied().chain([at]).collect();
    let steps = these.iter().map(|one| {
        let mut step = workflow.steps[*one].clone();
        // Through those that are left out too.
        let mut left = std::mem::take(&mut step.needs);
        let mut seen = Vec::new();
        while let Some(need) = left.pop() {
            if seen.contains(&need) {
                continue;
            }
            seen.push(need);
            match these.iter().position(|other| *other == need) {
                Some(place) => step.needs.push(place),
                None => left.extend(&workflow.steps[need].needs),
            }
        }
        step.needs.sort_unstable();
        step
    });
    Workflow {
        steps: steps.collect(),
        ..workflow.clone()
    }
}

/// Runs these steps in the copy: what the last one made, and where it comes
/// from.
fn goes(
    what: &Again,
    project: &Path,
    workflow: &Workflow,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(Doing),
) -> Result<(Version, Origin), Unmade> {
    let shelf = Shelf::new(what.shelf.aside().join("made again"));
    let with = With {
        root: project,
        exclude: what.exclude,
        may: what.may,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: Some(&shelf),
        wall: what.wall,
        // Only commands make something.
        room: None,
        checks: None,
        told: &[],
    };
    let over = run(workflow, &with, stop, &mut |said| match said {
        Said::Starts(at) => tell(Doing::Step(workflow.steps[at].name.clone())),
        Said::Line(_, line) => tell(Doing::Line(line)),
        Said::Asks(_) | Said::Goes(_) | Said::Again(..) | Said::Ends(..) => {}
    });
    if let Some(at) = over.broken {
        return Err(match &over.steps[at].how {
            How::Stopped => Unmade::Stopped,
            how => Unmade::Broke(workflow.steps[at].name.clone(), how.clone()),
        });
    }
    let kept = over.steps.last().and_then(|left| left.kept);
    let version = shelf.all().0.into_iter().find(|v| Some(v.id) == kept);
    let made = version.and_then(|version| {
        let origin = version.last().origin.clone()?;
        Some((version, origin))
    });
    made.ok_or_else(|| Unmade::NoCopy("nothing was kept".into()))
}
