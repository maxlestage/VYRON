//! What Project Graph shows of how the project is made: its slow functions,
//! the steps and the jobs that try, build or check an element, and the files
//! that come out of them.

use super::around::{Around, Spot};
use super::functions::Asked;
use crate::pipeline::pretty;
use crate::workflows::{self, Page, ended, when};
use egui::{Label, RichText, Ui};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_artifacts::{Shelf, Version};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::projects::Known;
use vyron_panel::host::{Host, Slow, Window};
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_understand::graph::Graph;
use vyron_understand::makers::{About, Does, Packages, of_commands};
use vyron_understand::pipeline;
use vyron_workflow::{Act, Book, How};

/// How many rows a list has at most.
const ROWS: usize = 12;
/// How many files of a version are named.
const FILES: usize = 4;
/// From this part of all, a function marks its file in the drawing.
pub(super) const MARKED: f32 = 5.0;

/// A step of a workflow of the project, or a job of its CI.
#[derive(Debug, Clone)]
pub struct Maker {
    /// Its name.
    pub name: String,
    /// The workflow it is of.
    pub within: String,
    /// How it ended last here, and when.
    last: Option<(How, i64)>,
    /// The files kept of it: which version, when, each with its size.
    kept: Option<Kept>,
    /// Whether files come out of it.
    makes: bool,
    /// The files it gives, as its CI names them.
    pub gives: Vec<String>,
    /// Its place in its own window.
    to: Window,
}

/// The last version kept of what a step makes.
#[derive(Debug, Clone)]
struct Kept {
    id: String,
    at: i64,
    files: Vec<(String, u64)>,
}

impl Kept {
    fn of(version: &Version, at: i64) -> Kept {
        let files = version.files.iter();
        Kept {
            id: version.id.to_string(),
            at,
            files: files.map(|f| (f.path.clone(), f.size)).collect(),
        }
    }
}

/// How the project is made.
#[derive(Debug, Default)]
pub struct Making {
    /// Its steps, then its jobs.
    pub makers: Vec<Maker>,
    /// What each does with each file and with each folder.
    of: HashMap<PathBuf, BTreeMap<usize, Does>>,
    /// What it does best, for the whole project.
    best: BTreeMap<usize, Does>,
    /// The file of its workflows cannot be read.
    faults: bool,
}

/// What is needed to read it, off the window.
pub(super) struct Sources {
    root: PathBuf,
    held: bool,
    known: Known,
    /// Where the runs and the files kept are.
    runs: Option<PathBuf>,
    shelf: Option<PathBuf>,
    t: &'static Strings,
}

impl Sources {
    pub(super) fn of(root: &Path, host: &mut dyn Host) -> Sources {
        Sources {
            root: root.to_path_buf(),
            held: host.is_held(root),
            known: host.project_now(root),
            runs: host.kept_file("workflows"),
            shelf: host.kept_file("artifacts"),
            t: host.strings(),
        }
    }

    /// Reads it; runs nothing.
    pub(super) fn read(self, graph: &Graph, stop: &AtomicBool) -> Making {
        let steps = self.steps();
        let faults = steps.is_none();
        let mut found = steps.unwrap_or_default();
        for workflow in pipeline::read(&self.root) {
            jobs(&workflow, &mut found);
        }
        let packages = Packages::of(&self.root, graph);
        let mut making = Making {
            faults,
            ..Making::default()
        };
        for (maker, abouts) in found {
            let at = making.makers.len();
            let mut any = false;
            for node in &graph.nodes {
                if stop.load(Ordering::Relaxed) {
                    return Making::default();
                }
                let covers = abouts.iter().filter(|a| a.covers(&node.file, &packages));
                let Some(does) = covers.map(|a| a.does).min() else {
                    continue;
                };
                any = true;
                let folder = node.file.parent().map(Path::to_path_buf);
                for place in folder.into_iter().chain([node.file.clone()]) {
                    let of = making.of.entry(place).or_default();
                    let known = of.entry(at).or_insert(does);
                    *known = does.min(*known);
                }
                let best = making.best.entry(at).or_insert(does);
                *best = does.min(*best);
            }
            // What makes files out of what VYRON cannot tell, as a script, is
            // said for the whole project.
            if !any && maker.makes {
                making.best.insert(at, Does::Builds);
            }
            if any || maker.makes {
                making.makers.push(maker);
            }
        }
        making
    }

    /// The steps of the workflows of the project, each with what its command
    /// is about. None when their file cannot be read.
    fn steps(&self) -> Option<Vec<(Maker, Vec<About>)>> {
        let all = match workflows::page(&self.root, &|_| self.held, self.t) {
            Page::Read(all) => all,
            Page::NoFolder | Page::First(_) => return Some(Vec::new()),
            Page::Unreadable(_) | Page::Faults(_) => return None,
        };
        let project = self.known.wait();
        let mut last: HashMap<(String, String), (How, i64)> = HashMap::new();
        if let (Some(dir), Some(project)) = (&self.runs, &project) {
            // The last first.
            for past in Book::new(project.file(dir, "")).all() {
                for (step, went) in past.workflow.steps.iter().zip(past.steps) {
                    if let Some(left) = went.left {
                        let of = (past.workflow.id.clone(), step.id.clone());
                        last.entry(of).or_insert((left.how, past.at));
                    }
                }
            }
        }
        let mut kept: HashMap<(String, String), Kept> = HashMap::new();
        if let (Some(dir), Some(project)) = (&self.shelf, &project) {
            for version in Shelf::new(project.file(dir, "")).all().0 {
                for made in &version.made {
                    let of = (made.workflow.clone(), made.step.clone());
                    if kept.get(&of).is_none_or(|before| before.at < made.at) {
                        kept.insert(of, Kept::of(&version, made.at));
                    }
                }
            }
        }
        let mut found = Vec::new();
        for workflow in &all {
            let one = |step: &vyron_workflow::Step| Read {
                id: step.id.clone(),
                needs: step
                    .needs
                    .iter()
                    .map(|&at| workflow.steps[at].id.clone())
                    .collect(),
                abouts: match &step.act {
                    Act::Command(command) => of_commands(command, ""),
                    Act::Check(_) | Act::Extension(_) => Vec::new(),
                },
                makes: !step.keep.is_empty(),
            };
            let read: Vec<Read> = workflow.steps.iter().map(one).collect();
            for (step, abouts) in workflow.steps.iter().zip(inherited(&read)) {
                let of = (workflow.id.clone(), step.id.clone());
                let maker = Maker {
                    name: step.name.clone(),
                    within: workflow.name.clone(),
                    last: last.remove(&of),
                    kept: kept.remove(&of),
                    makes: !step.keep.is_empty(),
                    gives: Vec::new(),
                    to: Window::Step {
                        workflow: of.0,
                        step: of.1,
                    },
                };
                found.push((maker, abouts));
            }
        }
        Some(found)
    }
}

/// The jobs of a file of the CI.
fn jobs(workflow: &pipeline::Workflow, found: &mut Vec<(Maker, Vec<About>)>) {
    let one = |job: &pipeline::Job| Read {
        id: job.id.clone(),
        needs: job.needs.clone(),
        abouts: job
            .steps
            .iter()
            .filter_map(|step| Some((step.run.as_ref()?, step.within.as_deref())))
            .flat_map(|(run, within)| of_commands(run, within.unwrap_or_default()))
            .collect(),
        makes: !job.gives.is_empty(),
    };
    let read: Vec<Read> = workflow.jobs.iter().map(one).collect();
    for (job, abouts) in workflow.jobs.iter().zip(inherited(&read)) {
        let maker = Maker {
            name: pretty(&job.name),
            within: workflow.name.clone(),
            last: None,
            kept: None,
            makes: !job.gives.is_empty(),
            gives: job.gives.clone(),
            to: Window::Job {
                file: workflow.file.clone(),
                job: job.id.clone(),
            },
        };
        found.push((maker, abouts));
    }
}

/// A step or a job, as its commands were read.
struct Read {
    id: String,
    needs: Vec<String>,
    abouts: Vec<About>,
    /// Whether files come out of it.
    makes: bool,
}

/// What each is about. One that makes files out of what others built, as an
/// installer, is about what they are about.
fn inherited(read: &[Read]) -> Vec<Vec<About>> {
    let builds = |one: &Read| one.abouts.iter().any(|a| a.does == Does::Builds);
    let from = |one: &Read| {
        if !one.makes || builds(one) {
            return one.abouts.clone();
        }
        let mut seen = vec![one.id.as_str()];
        let mut next: Vec<&str> = one.needs.iter().map(String::as_str).collect();
        let mut found = one.abouts.clone();
        while let Some(id) = next.pop() {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let Some(before) = read.iter().find(|r| r.id == id) else {
                continue;
            };
            match builds(before) {
                true => {
                    let its = before.abouts.iter().filter(|a| a.does == Does::Builds);
                    found.extend(its.cloned());
                }
                false => next.extend(before.needs.iter().map(String::as_str)),
            }
        }
        found
    };
    read.iter().map(from).collect()
}

impl Making {
    /// What tries, builds or checks what is there: what builds it first.
    pub(super) fn there(&self, spot: &Spot) -> Vec<(&Maker, Does)> {
        let all = match spot {
            Spot::Project => Some(&self.best),
            Spot::Folder(place) | Spot::File(place, _) => self.of.get(place),
        };
        let mut found: Vec<(&Maker, Does)> = all
            .into_iter()
            .flatten()
            .filter_map(|(at, does)| Some((self.makers.get(*at)?, *does)))
            .collect();
        // Then what files were kept of, and what gives some.
        found.sort_by_key(|(maker, does)| (*does, maker.kept.is_none(), maker.gives.is_empty()));
        found
    }
}

impl Maker {
    /// What a click on it shows.
    pub(super) fn window(&self) -> Window {
        self.to.clone()
    }

    /// What it does and where, how it ended last.
    pub(super) fn said(&self, does: Does, t: &Strings) -> String {
        let does = match does {
            Does::Builds => t.pg_builds,
            Does::Tries => t.pg_tries,
            Does::Checks => t.pg_checks,
        };
        let mut said = format!("{does} · {}", self.within);
        if let Some((how, at)) = &self.last {
            said = format!("{said} · {} · {}", ended(how, t), when(*at, t));
        }
        said
    }

    /// The files that come out of it.
    pub(super) fn out(&self) -> Vec<String> {
        match &self.kept {
            Some(kept) => kept.files.iter().map(|(path, _)| path.clone()).collect(),
            None => self.gives.clone(),
        }
    }
}

/// What a function measured costs, in a line.
pub(super) fn cost(slow: &Slow, t: &Strings) -> String {
    let said = match slow.memory {
        true => t.pg_slow_memory,
        false => t.pg_slow_time,
    };
    fill(said, &[&slow.share, &slow.command])
}

/// The slow functions found there; nothing when there is none.
pub(super) fn slow(
    ui: &mut Ui,
    around: &Around,
    spot: &Spot,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let small = |text: String| RichText::new(text).size(11.0).color(colors.text_muted);
    let here: Vec<&Slow> = around.slow(spot).collect();
    if here.is_empty() {
        // Said once, where nothing is chosen.
        if around.slow.is_empty() && matches!(spot, Spot::Project) {
            ui.add_space(6.0);
            ui.add(Label::new(small(t.pg_slow_none.to_owned())).wrap());
        }
        return None;
    }
    let mut asked = None;
    ui.add_space(6.0);
    let title = fill(t.pg_slow, &[&here.len()]);
    ui.label(RichText::new(title).color(colors.warning).strong());
    for one in here.iter().take(ROWS) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            ui.label(RichText::new(icons::FLAME).size(12.0).color(colors.warning));
            if ui.link(RichText::new(&one.name).size(12.0)).clicked() {
                asked = Some(Asked::Open(one.file.clone(), one.line));
            }
        });
        let place = match spot {
            Spot::File(..) => fill(t.pg_line, &[&one.line]),
            _ => format!("{}:{}", one.file.display(), one.line),
        };
        let said = format!("{} · {place}", cost(one, t));
        ui.add(Label::new(small(said)).wrap());
    }
    more(ui, here.len(), t, colors);
    asked
}

/// What tries, builds or checks what is there, and what comes out of it.
pub(super) fn makers(
    ui: &mut Ui,
    around: &Around,
    spot: &Spot,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let making = around.making.as_ref()?;
    if making.faults {
        ui.add_space(6.0);
        let said = fill(t.pg_makers_faults, &[&vyron_workflow::FILE]);
        ui.add(Label::new(RichText::new(said).size(12.0).color(colors.warning)).wrap());
    }
    // A project without any says it once.
    if making.makers.is_empty() && !matches!(spot, Spot::Project) {
        return None;
    }
    ui.add_space(6.0);
    let small = |text: String| RichText::new(text).size(11.0).color(colors.text_muted);
    let here = making.there(spot);
    if here.is_empty() {
        let said = RichText::new(t.pg_makers_none).size(12.0);
        ui.add(Label::new(said.color(colors.text_muted)).wrap());
        return None;
    }
    let mut asked = None;
    let title = fill(t.pg_makers, &[&here.len()]);
    ui.label(RichText::new(title).color(colors.accent).strong());
    for (maker, does) in here.iter().take(ROWS) {
        if ui.link(RichText::new(&maker.name).size(12.0)).clicked() {
            asked = Some(Asked::Window(maker.window()));
        }
        ui.add(Label::new(small(maker.said(*does, t))).wrap());
        if let Some(kept) = &maker.kept {
            for (path, size) in kept.files.iter().take(FILES) {
                let name = path.rsplit('/').next().unwrap_or(path);
                let said = format!("{} {name} · {}", icons::FILE, t.size(*size));
                let link = ui.link(RichText::new(said).size(11.0));
                if link
                    .on_hover_text(format!("{path} · {}", when(kept.at, t)))
                    .clicked()
                {
                    asked = Some(Asked::Window(Window::Kept(kept.id.clone())));
                }
            }
            if kept.files.len() > FILES {
                let left = kept.files.len() - FILES;
                ui.label(small(fill(t.pg_more, &[&left])));
            }
        }
        if !maker.gives.is_empty() {
            let said = fill(t.pg_gives, &[&maker.gives.join(", ")]);
            ui.add(Label::new(small(said)).wrap());
        }
    }
    more(ui, here.len(), t, colors);
    asked
}

fn more(ui: &mut Ui, all: usize, t: &Strings, colors: &Palette) {
    if all > ROWS {
        let said = RichText::new(fill(t.pg_more, &[&(all - ROWS)])).size(12.0);
        ui.label(said.color(colors.text_muted));
    }
}

#[cfg(test)]
mod tests;
