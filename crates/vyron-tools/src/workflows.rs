//! Workflows: format, analysis, search for secrets, tests and build of the
//! project in one gesture, as its file says (`vyron_workflow`).
//!
//! What is wrong in the file is shown with its line, and nothing starts. A
//! workflow going on is not stopped when the person goes to another project:
//! it is found again with what it said. The runs are kept, and one that was
//! cut goes on from where it was.

mod adding;
mod alone;
mod changing;
mod delivering;
mod drawing;
mod given;
mod learning;
mod past;
pub(crate) mod shelf;
mod view;
mod whole;

pub(crate) use past::when;
pub(crate) use view::ended;
pub use vyron_workflow::Start;

use crate::measured::{AWAY, Away};
use crate::rewrite::{rewrite_file, text_in};
use crate::team::{WorkState, WorkStep};
use past::{Kept, Seen};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::checks::Checks;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::{Place, Room, Who, written_for};
use vyron_filesystem::projects::Known;
use vyron_filesystem::{Exclude, tasks};
use vyron_panel::host::{Host, Versions};
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Repaint, Task};
use vyron_panel::tool::Tool;
use vyron_understand::observatory::{duration, shown};
use vyron_workflow::{
    Act, Answers, Before, Book, FILE, Fault, How, Keys, Left, Over, Pen, Said, Sheet, System, Was,
    With, Workflow, read, starter,
};

/// How many lines of a step are kept: the last ones say why it failed.
const LINES: usize = 5_000;

/// How often what a workflow says is given to the window.
const EVERY: Duration = Duration::from_millis(100);

/// The largest file read: a longer one was not written by a person.
const LARGEST: u64 = 1024 * 1024;

/// What the file of the project says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Page {
    /// No folder is open.
    #[default]
    NoFolder,
    /// There is no file: a first one, that the person can have.
    First(String),
    /// It could not be read, and why.
    Unreadable(String),
    /// What is wrong in it.
    Faults(Vec<Fault>),
    /// Its workflows.
    Read(Vec<Workflow>),
}

/// A step, as it goes.
#[derive(Debug, Default)]
struct Shown {
    started: Option<Instant>,
    left: Option<Left>,
    output: VecDeque<String>,
    /// Whether its first lines are not kept.
    cut: bool,
    /// Whether the end of VYRON cut it.
    interrupted: bool,
    /// Whether it waits for the person to agree.
    asks: bool,
}

impl Shown {
    fn writes(&mut self, line: String) {
        if self.output.len() == LINES {
            self.output.pop_front();
            self.cut = true;
        }
        self.output.push_back(line);
    }
}

/// What a workflow gives at its end.
#[derive(Debug)]
enum Given {
    /// It ran.
    Ran(Ran),
    /// It was to put the project somewhere, and nothing started.
    Not(delivering::Not),
}

/// What a workflow that ran gives.
#[derive(Debug)]
struct Ran {
    /// What is left of its steps.
    over: Over,
    /// Who ran something meanwhile.
    beside: Vec<Who>,
    /// Why it could not be kept.
    unkept: Option<String>,
    /// Why its end could not be noted, when it put the project somewhere.
    unended: Option<String>,
}

/// Where a run is kept.
enum Record {
    /// With those of this project, once it is known; nowhere without a
    /// folder.
    New(Option<PathBuf>, Known),
    /// Where it was before it was cut.
    On(Pen, Before),
}

/// A workflow that runs, or that ran.
struct Going {
    workflow: Workflow,
    steps: Vec<Shown>,
    started: Instant,
    /// Until it is over.
    task: Option<Task<Given, Vec<Said>>>,
    over: Option<(Over, Vec<Who>)>,
    /// Since when its project is left.
    left: Option<Instant>,
    /// Where the person answers to its steps.
    answers: Answers,
    /// Why nothing went where it was to put the project.
    not: Option<String>,
}

/// What of a workflow the person wants to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// What may not pass any more: a step whose files are the same is not done
    /// again.
    Changed,
    /// All its steps.
    All,
    /// What is left of its last run, that was cut.
    Left,
}

/// The commands of a workflow that this computer runs, from the root of the
/// project.
fn commands(workflow: &Workflow) -> Vec<(PathBuf, String)> {
    let here = |on: &[System]| on.is_empty() || on.iter().any(|system| system.is_here());
    let steps = workflow.steps.iter().filter(|step| here(&step.on));
    let commands = steps.filter_map(|step| match &step.act {
        Act::Command(command) => Some((PathBuf::new(), command.clone())),
        Act::Check(_) | Act::Extension(_) => None,
    });
    commands.collect()
}

/// A workflow about to run.
struct Wish {
    workflow: Workflow,
    part: Part,
    /// Its keys, once the person gave them; until then they are looked for.
    keys: Option<Keys>,
    /// Whether it starts by itself: the window is closed.
    alone: bool,
}

/// The window of the workflows.
#[derive(Default)]
pub struct WorkflowsState {
    /// Whether it is open.
    pub open: bool,
    /// What the file says.
    pub page: Page,
    /// The id of the workflow chosen: the first one until then.
    pub chosen: Option<String>,
    /// The step whose output is shown: the one that runs until then.
    pub step: Option<usize>,
    /// Whether its steps are in a list, rather than drawn.
    pub listed: bool,
    /// What to say over the steps, and whether it is a warning.
    note: Option<(Level, String)>,
    root: Option<PathBuf>,
    going: Option<Going>,
    /// What starts once the versions of the languages are known.
    held: Option<(Part, Option<(Workflow, Keys)>)>,
    kept: Kept,
    /// The keys of the workflow about to run, when it asks for some.
    given: Option<given::Page>,
    /// The files that were kept, when they are looked at.
    shelf: Option<shelf::Page>,
    /// The question before the project goes somewhere.
    deliver: Option<delivering::Page>,
    /// What the person agreed to, until it goes.
    sending: Option<delivering::Sending>,
    /// The step that is being changed, or added.
    changing: Option<changing::Form>,
    /// The workflow that is being changed as a whole.
    whole: Option<whole::Form>,
    /// The deliveries ready to be added, when they are looked at.
    adding: Option<adding::Page>,
    /// What the runs teach of the workflow shown.
    learnt: Option<learning::Its>,
    /// What the file held before each change made here, and after it.
    undone: Vec<(String, String)>,
    /// Those that are to start by themselves.
    waits: alone::Waits,
    /// Those of the projects left.
    elsewhere: HashMap<PathBuf, Going>,
}

/// A workflow that runs, or that just ran, for the console of the person.
pub struct AtWork {
    /// When it started: which one it is.
    pub started: Instant,
    /// Its name.
    pub name: String,
    /// The project.
    pub root: PathBuf,
    /// Where it is.
    pub state: WorkState,
    /// Its name and how it goes, in a line.
    pub said: String,
    /// Its steps.
    pub steps: Vec<WorkStep>,
    /// The step that waits for the person, what it asks, and whether yes can
    /// be said from afar: not when it puts the project somewhere.
    pub asks: Option<(usize, String, bool)>,
}

impl WorkflowsState {
    /// The one that runs, or that ran, for the project shown.
    pub fn at_work(&self, t: &Strings) -> Option<AtWork> {
        let (going, root) = (self.going.as_ref()?, self.root.clone()?);
        let state = |step: &Shown| match (&step.left, step.asks, step.started) {
            (Some(left), ..) => match &left.how {
                How::Passed | How::Unchanged(_) => WorkState::Done,
                How::Stopped | How::Refused | How::Skipped(_) | How::Aside(_) => WorkState::Stopped,
                _ => WorkState::Failed,
            },
            (None, true, _) => WorkState::Asks,
            (None, false, Some(_)) if going.running() => WorkState::Runs,
            (None, false, _) if going.running() => WorkState::Waits,
            _ => WorkState::Stopped,
        };
        let steps = going.workflow.steps.iter().zip(&going.steps);
        let steps = steps.map(|(step, shown)| WorkStep {
            name: step.name.clone(),
            state: state(shown),
        });
        let steps: Vec<WorkStep> = steps.collect();
        let asks = going.steps.iter().position(|step| step.asks);
        let asks = asks.filter(|_| going.running()).map(|at| {
            let step = &going.workflow.steps[at];
            let question = step.ask.clone().unwrap_or_default();
            let what = format!("{question}\n{}\n{}", step.name, view::does(step, t));
            (at, what, going.workflow.target.is_none())
        });
        let whole = match &going.over {
            _ if going.running() => WorkState::Runs,
            Some((over, _)) => over.broken.map_or(WorkState::Done, |at| steps[at].state),
            None => WorkState::Stopped,
        };
        Some(AtWork {
            started: going.started,
            name: going.workflow.name.clone(),
            root,
            state: whole,
            said: String::new(),
            steps,
            asks,
        })
    }

    /// The answer of the person to a step, from their console.
    pub fn answer_from_afar(&mut self, step: usize, yes: bool) {
        self.answers(step, yes);
    }

    /// The person stops the one that started then, from their console.
    pub fn stop_from_afar(&mut self, started: Instant) {
        let going = self.going.as_ref().filter(|going| going.started == started);
        if let Some(task) = going.and_then(|going| going.task.as_ref()) {
            task.stop();
        }
    }

    /// Whether one runs for the project shown.
    pub fn running(&self) -> bool {
        self.going.as_ref().is_some_and(Going::running)
    }

    /// How the last one ended, once it is over.
    pub fn over(&self) -> Option<&Over> {
        let going = self.going.as_ref()?;
        going.over.as_ref().map(|(over, _)| over)
    }

    /// The workflow chosen, or the first one.
    fn workflow(&self) -> Option<&Workflow> {
        let Page::Read(all) = &self.page else {
            return None;
        };
        let chosen = self.chosen.as_ref();
        let found = chosen.and_then(|id| all.iter().find(|w| w.id == *id));
        found.or(all.first())
    }

    /// Opens it on a step of a workflow, by their ids.
    pub fn show_step(&mut self, host: &mut dyn Host, workflow: &str, step: &str) {
        self.show(host);
        self.chosen = Some(workflow.to_owned());
        let steps = self.workflow().map_or(&[][..], |w| &w.steps);
        self.step = steps.iter().position(|s| s.id == step);
    }

    /// Opens it on files that a step made, by the id of their version.
    pub fn show_kept(&mut self, host: &mut dyn Host, version: &str) {
        self.show(host);
        if let Some(root) = &self.root {
            let place = shelf::place(host, root);
            let page = shelf::Page::open(version.parse().ok(), place, host);
            self.shelf = Some(page);
        }
    }

    /// Reads the file of the project as it is on the disk.
    fn look(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        self.note = None;
        self.page = match &self.root {
            None => Page::NoFolder,
            Some(root) => {
                for_its_place(host, root, || page(root, &|inside| host.is_held(inside), t))
            }
        };
        let unsaved = |root: &PathBuf| host.is_unsaved(&root.join(FILE));
        if self.root.as_ref().is_some_and(unsaved) {
            self.note = Some((Level::Warn, t.wf_unsaved.to_owned()));
        }
        self.kept.seen = Seen::Now;
        self.given = None;
        self.shelf = None;
        self.deliver = None;
        self.adding = None;
        // What was typed stays while it is about the same file.
        if let (Some(form), Some(root)) = (&self.changing, &self.root)
            && text_in(&root.join(FILE)).as_ref() != Some(&form.text)
        {
            self.changing = None;
        }
        if let (Some(form), Some(root)) = (&self.whole, &self.root)
            && text_in(&root.join(FILE)).as_ref() != Some(&form.text)
        {
            self.whole = None;
        }
    }

    /// Opens the form of one more workflow, and of its first step.
    fn one_more(&mut self, host: &mut dyn Host) {
        let Some((text, tasks)) = self.as_seen(host) else {
            return self.moved(host);
        };
        let commands = self.root.as_ref().and_then(|root| host.checks(root));
        let commands = commands.map(|checks| checks.all()).unwrap_or_default();
        let form = changing::Form::first((text, tasks, commands), host.strings());
        self.changing = Some(form);
    }

    /// Opens the form of a step, or of one `more` after it; or of the step as
    /// it could be: `better`.
    fn change(&mut self, host: &mut dyn Host, step: usize, more: bool, better: Option<Sheet>) {
        let t = host.strings();
        let (Some(root), Some(workflow)) = (&self.root, self.workflow()) else {
            return;
        };
        let held = |inside: &Path| host.is_held(inside);
        let tasks = for_its_place(host, root, || tasks_of(root, &held));
        let text = text_in(&root.join(FILE)).unwrap_or_default();
        // What is changed is what the person sees.
        let same = read(&text, &tasks).is_ok_and(|all| self.page == Page::Read(all));
        let commands = host.checks(root).map(|checks| checks.all());
        let commands = commands.unwrap_or_default();
        let form = same.then(|| {
            let workflow = workflow.clone();
            let mut form = changing::Form::new((text, tasks, commands), workflow, step, more, t)?;
            if let Some(better) = better {
                form.propose(better, t);
            }
            Some(form)
        });
        match form.flatten() {
            Some(form) => self.changing = Some(form),
            None => self.moved(host),
        }
    }

    /// The file is not the one that was shown any more.
    fn moved(&mut self, host: &mut dyn Host) {
        (self.changing, self.whole) = (None, None);
        self.undone.clear();
        self.look(host);
        self.note = Some((Level::Warn, host.strings().wf_c_moved.to_owned()));
    }

    /// Writes what the person changed in the form; or takes its step away.
    fn write_step(&mut self, host: &mut dyn Host, remove: bool) {
        let t = host.strings();
        let (Some(root), Some(mut form)) = (self.root.clone(), self.changing.take()) else {
            return;
        };
        if let Some(what) = form.whole() {
            match form.done_whole(&what) {
                Err(why) => {
                    form.note = changing::refused(why, t);
                    self.changing = Some(form);
                }
                Ok((text, id)) => match self.puts(host, &root, &form.text, &text) {
                    Some(true) => self.is_written(host, (form.text, text), id),
                    Some(false) => self.moved(host),
                    None => {
                        form.note = vec![fill(t.wf_c_unwritten, &[&FILE])];
                        self.changing = Some(form);
                    }
                },
            }
            return;
        }
        let what = match remove {
            true => form.removal(),
            false => Some(form.change()),
        };
        let Some(what) = what else {
            return;
        };
        match form.done(what) {
            Err(why) => {
                form.note = changing::refused(why, t);
                self.changing = Some(form);
            }
            Ok(done) => match self.puts(host, &root, &form.text, &done.text) {
                Some(true) => {
                    self.undone.push((form.text, done.text));
                    self.look(host);
                    let steps = self.workflow().map_or(&[][..], |w| &w.steps);
                    let its = |step: &vyron_workflow::Step| Some(&step.id) == done.step.as_ref();
                    self.step = steps.iter().position(its);
                    self.note = Some((Level::Info, fill(t.wf_c_written, &[&FILE])));
                }
                Some(false) => self.moved(host),
                None => {
                    form.note = vec![fill(t.wf_c_unwritten, &[&FILE])];
                    self.changing = Some(form);
                }
            },
        }
    }

    /// Puts back what the file held before the last change made here.
    fn undo(&mut self, host: &mut dyn Host) {
        let (Some(root), Some((before, after))) = (self.root.clone(), self.undone.pop()) else {
            return;
        };
        match self.puts(host, &root, &after, &before) {
            Some(true) => {
                self.step = None;
                self.look(host);
                let said = host.strings().wf_c_back.to_owned();
                self.note = Some((Level::Info, said));
            }
            Some(false) => self.moved(host),
            None => self.undone.push((before, after)),
        }
    }

    /// Writes the file in place of this text; whether it held it. Nothing
    /// when it could not be written: the window said why.
    fn puts(&self, host: &mut dyn Host, root: &Path, old: &str, new: &str) -> Option<bool> {
        if text_in(&root.join(FILE)).as_deref() != Some(old) {
            return Some(false);
        }
        let change = |held: &str| match held == old {
            true => new.to_owned(),
            // By another hand, just now.
            false => held.to_owned(),
        };
        let written = rewrite_file(host, root, Path::new(FILE), change);
        written.then(|| text_in(&root.join(FILE)).as_deref() == Some(new))
    }

    /// Writes the first file of the project, the one that is shown.
    fn create(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let (Some(root), Page::First(text)) = (&self.root, &self.page) else {
            return;
        };
        let path = root.join(FILE);
        if host.keeps_from_writing(&path) {
            return;
        }
        let mut door = host.door(root);
        // Never in the place of one written meanwhile.
        let done = door.create(&path, text.as_bytes());
        host.changed(door.close());
        self.look(host);
        match done {
            Ok(()) => self.note = Some((Level::Info, fill(t.wf_created, &[&FILE]))),
            Err(e) => {
                let why = t.plain(&e.to_string());
                host.say(Level::Error, fill(t.file_error, &[&FILE, &why]));
            }
        }
    }

    /// Runs the workflow chosen, or this `part` of it. `given`: the keys the person gives to this
    /// workflow; without them, they are looked for first.
    fn start(&mut self, host: &mut dyn Host, part: Part, given: Option<(Workflow, Keys)>) {
        let t = host.strings();
        if self.root.is_none() || self.running() {
            return;
        }
        // What runs is what the person saw, and what the disk holds.
        let seen = std::mem::take(&mut self.page);
        self.look(host);
        if self.page != seen {
            self.note = Some((Level::Warn, t.wf_changed.to_owned()));
            return;
        }
        let Some(workflow) = self.workflow().cloned() else {
            return;
        };
        if let Some(root) = self.root.clone() {
            self.held = None;
            match host.versions(&root, &commands(&workflow)) {
                Versions::Good => {}
                Versions::Wait => {
                    self.held = Some((part, given));
                    return;
                }
                Versions::No => {
                    self.sending = None;
                    return;
                }
            }
        }
        let keys = match given {
            // Given to these commands, and to no other.
            Some((to, keys)) if to == workflow => Some(keys),
            _ => None,
        };
        self.begin(
            host,
            Wish {
                workflow,
                part,
                keys,
                alone: false,
            },
        );
    }

    /// Runs this workflow, if nothing keeps it from running.
    fn begin(&mut self, host: &mut dyn Host, wish: Wish) {
        let t = host.strings();
        let Some(root) = self.root.clone().filter(|_| !self.running()) else {
            return;
        };
        let Wish {
            workflow,
            part,
            keys,
            alone,
        } = wish;
        // Its commands are those of the project.
        if !host.may_run(&root) {
            self.sending = None;
            return;
        }
        // What puts the project somewhere goes from its question only, and as
        // it was shown there.
        let sending = self.sending.take().filter(|s| s.workflow == workflow);
        if sending.is_none() && (workflow.target.is_some() || workflow.goes_back) {
            return;
        }
        if let Some(why) = t.no_shell_in(&root) {
            match alone {
                true => self.says_once(host, why),
                false => self.note = Some((Level::Error, why)),
            }
            return;
        }
        let keys = match keys {
            _ if !given::needs(&workflow) => Keys::default(),
            Some(keys) => keys,
            None => {
                self.sending = sending;
                self.look_at_keys(host, workflow, part, true);
                if let Some(page) = &mut self.given {
                    page.alone = alone;
                }
                return;
            }
        };
        let mut steps: Vec<Shown> = workflow.steps.iter().map(|_| Shown::default()).collect();
        let record = if part == Part::Left {
            let (Some(book), Some(past)) = (self.kept.book(), self.kept.cut(&workflow)) else {
                return;
            };
            match book.resume(past) {
                Ok((pen, before)) => {
                    for (at, step) in Going::of(past).steps.into_iter().enumerate() {
                        if matches!(before.steps.get(at), Some(Was::Over(_))) {
                            steps[at] = step;
                        }
                    }
                    let file = past.file().to_path_buf();
                    self.kept.goes_on(file);
                    Record::On(pen, before)
                }
                Err(e) => {
                    let why = match e.kind() {
                        std::io::ErrorKind::WouldBlock => t.wf_taken.to_owned(),
                        _ => fill(t.wf_unkept, &[&t.plain(&e.to_string())]),
                    };
                    self.kept.read(&root, host);
                    self.note = Some((Level::Warn, why));
                    return;
                }
            }
        } else {
            Record::New(host.kept_file("workflows"), host.project_now(&root))
        };
        let keeps = workflow.steps.iter().any(|step| !step.keep.is_empty());
        let shelf = keeps.then(|| shelf::place(host, &root)).flatten();
        let place = host.runs().enter(Who::Workflow, &root);
        let exclude = Exclude::clone(&host.exclude());
        let answers = Answers::default();
        let checks = host.checks(&root);
        let room = host.rooms().and_then(|rooms| rooms.room(&root));
        let task = go(
            workflow.clone(),
            root,
            exclude,
            (place, record, part),
            (keys, answers.clone(), shelf, sending),
            (host.wall(), checks, room),
            &host.repaint(),
        );
        self.step = None;
        self.chosen = Some(workflow.id.clone());
        self.going = Some(Going {
            workflow,
            steps,
            started: Instant::now(),
            task: Some(task),
            over: None,
            left: None,
            answers,
            not: None,
        });
    }

    /// Reads the keys of a workflow, to show them, or to run it at once when
    /// nothing has to be asked.
    fn look_at_keys(&mut self, host: &mut dyn Host, workflow: Workflow, part: Part, run: bool) {
        let Some(root) = &self.root else {
            return;
        };
        let place = (host.workflow_keys(), host.project_now(root));
        let page = given::Page::new(workflow, part, run, place, &host.repaint());
        self.given = Some(page);
    }

    /// Takes what the keychain answered; the workflow starts once its keys
    /// are given.
    fn poll_keys(&mut self, host: &mut dyn Host) {
        let Some(came) = self.given.as_mut().and_then(given::Page::poll) else {
            return;
        };
        let alone = self.given.as_ref().is_some_and(|page| page.alone);
        let (keys, kept) = match came {
            given::Came::Given(keys, kept) => (keys, kept),
            given::Came::Asks if !alone => return,
            // Nobody is there to answer.
            given::Came::Asks => {
                if let Some(page) = self.given.take() {
                    let text = fill(host.strings().wf_alone_key, &[&page.workflow.name]);
                    self.says_once(host, text);
                }
                return;
            }
        };
        let Some(page) = self.given.take() else {
            return;
        };
        if alone {
            let wish = Wish {
                workflow: page.workflow,
                part: Part::Changed,
                keys: Some(keys),
                alone,
            };
            return self.begin(host, wish);
        }
        if !kept {
            host.say(Level::Warn, host.strings().wf_key_unkept.to_owned());
        }
        self.start(host, page.part, Some((page.workflow, keys)));
    }

    /// The person lets the workflow they see start by itself, or not any more.
    fn let_start(&mut self, host: &mut dyn Host, yes: bool) {
        let going = self.going.as_ref().filter(|g| g.running());
        let seen = going.map(|g| &g.workflow).or_else(|| self.workflow());
        let (Some(root), Some(workflow)) = (self.root.clone(), seen.cloned()) else {
            return;
        };
        if yes && !host.may_run(&root) {
            return;
        }
        self.kept.let_start(&root, host, workflow, yes);
    }

    /// The answer of the person to a step that waits for it, by their click.
    fn answers(&mut self, step: usize, yes: bool) {
        let Some(going) = self.going.as_mut().filter(|g| g.running()) else {
            return;
        };
        if let Some(shown) = going.steps.get_mut(step).filter(|s| s.asks) {
            shown.asks = false;
            going.answers.person_says(step, yes);
        }
    }

    /// Takes what goes on in the projects left, and stops it after `most`.
    fn poll_away(&mut self, host: &mut dyn Host, most: Duration) {
        let t = host.strings();
        for (project, going) in &mut self.elsewhere {
            let too_long = going.away(project).and_then(|a| a.too_long(most, t));
            if let Some((level, text)) = too_long {
                host.say(level, text);
            }
            going.listen(project, host);
        }
        // It was said, and there is nothing to find again.
        self.elsewhere.retain(|_, going| going.not.is_none());
    }
}

/// Makes commands for where the workflows of this project run now.
fn for_its_place<T>(host: &dyn Host, root: &Path, write: impl FnOnce() -> T) -> T {
    let room = host.rooms().and_then(|rooms| rooms.room(root));
    written_for(room, write)
}

/// The tasks of a project, but those of a project inside that is `held`, not
/// trusted with this one.
fn tasks_of(root: &Path, held: &dyn Fn(&Path) -> bool) -> Vec<tasks::Task> {
    let mut tasks = tasks::detect(root).0;
    tasks.retain(|task| task.folder.as_os_str().is_empty() || !held(&root.join(&task.folder)));
    tasks
}

/// What the file of a project says now.
pub(crate) fn page(root: &Path, held: &dyn Fn(&Path) -> bool, t: &Strings) -> Page {
    let path = root.join(FILE);
    let tasks = tasks_of(root, held);
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Page::First(starter(&tasks, t));
        }
        Err(e) => return Page::Unreadable(t.plain(&e.to_string())),
    };
    let mut text = String::new();
    match file.take(LARGEST + 1).read_to_string(&mut text) {
        Ok(_) if text.len() as u64 > LARGEST => {
            Page::Unreadable(fill(t.wf_too_many, &[&t.size(LARGEST)]))
        }
        Ok(_) => read(&text, &tasks).map_or_else(Page::Faults, Page::Read),
        Err(e) => Page::Unreadable(t.plain(&e.to_string())),
    }
}

/// What is around the steps: what puts up a wall, the extensions, and another
/// place than this computer.
type Around = (
    Option<PathBuf>,
    Option<Arc<dyn Checks>>,
    Option<Arc<dyn Room>>,
);

/// What a run is given: its keys, the answers of the person, where it keeps
/// files, and what it puts somewhere.
type Things = (
    Keys,
    Answers,
    Option<shelf::Place>,
    Option<delivering::Sending>,
);

/// Runs a workflow in the background. The person asked for it just before.
fn go(
    workflow: Workflow,
    root: PathBuf,
    exclude: Exclude,
    (place, record, part): (Place, Record, Part),
    (keys, answers, shelf, sending): Things,
    (wall, checks, room): Around,
    repaint: &Repaint,
) -> Task<Given, Vec<Said>> {
    Task::spawn("vyron-workflow", repaint, move |w| {
        let mut open = None;
        let (pen, before) = match record {
            Record::On(pen, before) => (Ok(Some(pen)), before),
            Record::New(dir, project) => {
                let project = dir.and_then(|dir| Some(project.wait()?.file(&dir, "")));
                if let Some(sending) = &sending {
                    match sending.goes(&root, project.clone()) {
                        Ok(noted) => open = noted,
                        Err(why) => return Given::Not(why),
                    }
                }
                let pen = project.map(|dir| Book::new(dir).start(&workflow));
                (pen.transpose(), Before::default())
            }
        };
        let told = sending.map_or_else(Vec::new, |sending| sending.told());
        let (mut pen, unkept) = match pen {
            Ok(pen) => (pen, None),
            Err(e) => (None, Some(e)),
        };
        let passed = pen.as_ref().filter(|_| part != Part::All).map(Pen::passed);
        let shelf = shelf.and_then(shelf::shelf);
        let with = With {
            root: &root,
            exclude: &exclude,
            may: &|| !place.told_to_stop(),
            keys: &keys,
            answers: Some(&answers),
            passed: passed.as_ref(),
            shelf: shelf.as_ref(),
            wall: wall.as_deref(),
            room,
            checks: checks.as_deref(),
            told: &told,
        };
        let mut all = Vec::new();
        let mut given = Instant::now();
        let mut over =
            vyron_workflow::go_on(&workflow, &with, before, w.stop_flag(), &mut |said| {
                // Before anything else starts.
                if let Some(pen) = &mut pen {
                    pen.hear(&said);
                }
                if place.told_to_stop() {
                    w.stop_flag().store(true, Ordering::Relaxed);
                }
                if !matches!(said, Said::Goes(_)) {
                    all.push(said);
                }
                if !all.is_empty() && given.elapsed() >= EVERY {
                    w.send(std::mem::take(&mut all));
                    given = Instant::now();
                }
            });
        w.send(all);
        let kept = pen.map_or(Ok(()), |pen| pen.over(&mut over));
        let ended = open.map_or(Ok(()), |open| open.over(delivering::ended(&over)));
        Given::Ran(Ran {
            over,
            beside: place.beside(),
            unkept: unkept.or(kept.err()).map(|e| e.to_string()),
            unended: ended.err().map(|e| e.to_string()),
        })
    })
}

impl Going {
    fn running(&self) -> bool {
        self.task.is_some()
    }

    /// Whether the person, or their folder, stopped it.
    fn was_stopped(&self) -> bool {
        let broken = self.over.as_ref().and_then(|(over, _)| {
            let at = over.broken?;
            over.steps.get(at)
        });
        broken.is_some_and(|left| matches!(left.how, How::Stopped | How::Refused))
    }

    fn away<'a>(&'a self, project: &'a PathBuf) -> Option<Away<'a, Given, Vec<Said>>> {
        Some(Away {
            project,
            command: &self.workflow.name,
            run: self.task.as_ref()?,
            since: self.left?,
        })
    }

    /// The step that waits for the person, the one that broke it, the last one
    /// that runs, or the last one that
    /// ran.
    fn at(&self) -> usize {
        let broken = self.over.as_ref().and_then(|(over, _)| over.broken);
        let started = |s: &Shown| s.started.is_some();
        if let Some(asks) = self.steps.iter().position(|s| s.asks) {
            return asks;
        }
        let runs = |s: &Shown| started(s) && s.left.is_none();
        broken
            .or_else(|| self.steps.iter().rposition(runs))
            .or_else(|| self.steps.iter().rposition(started))
            .unwrap_or_default()
    }

    /// Takes what it said; tells the window when it is over.
    fn listen(&mut self, root: &Path, host: &mut dyn Host) {
        let Some(task) = &mut self.task else {
            return;
        };
        // Asked before the last words are taken: none comes after.
        let ended = task.poll();
        let t = host.strings();
        for said in task.items().into_iter().flatten() {
            if let Said::Asks(at) = said {
                let step = self.workflow.steps.get(at).map_or("", |step| &step.name);
                let text = fill(t.wf_asks_now, &[&self.workflow.name, &step]);
                host.say(Level::Info, text);
            }
            self.hear(said, t);
        }
        let Some(ended) = ended else {
            return;
        };
        self.task = None;
        let name = &self.workflow.name;
        let said = match ended {
            Ended::Done(Given::Not(why)) => {
                let why = why.said(t);
                self.not = Some(why.clone());
                Some((Level::Warn, why))
            }
            Ended::Done(Given::Ran(Ran {
                over,
                beside,
                unkept,
                unended,
            })) => {
                if let Some(why) = unended {
                    delivering::unended(host, &why);
                }
                if let Some(why) = unkept {
                    host.say(Level::Warn, fill(t.wf_unkept, &[&t.plain(&why)]));
                }
                for (step, left) in self.steps.iter_mut().zip(&over.steps) {
                    step.left = Some(left.clone());
                }
                let said = match over.broken {
                    None => Some((
                        Level::Info,
                        fill(t.wf_done, &[name, &duration(t, over.took)]),
                    )),
                    // The person knows.
                    Some(at) if matches!(over.steps[at].how, How::Stopped | How::Refused) => None,
                    Some(at) => {
                        let step = &self.workflow.steps[at].name;
                        Some((Level::Warn, fill(t.wf_broken, &[name, step])))
                    }
                };
                self.over = Some((over, beside));
                said
            }
            Ended::Lost => {
                // What did not say its end is not shown as going on.
                for step in self.steps.iter_mut().filter(|s| s.left.is_none()) {
                    step.left = Some(Left::nothing(How::Lost));
                }
                Some((Level::Error, fill(t.task_lost, &[&t.wf_title])))
            }
        };
        host.run_over(root, said);
    }

    fn hear(&mut self, said: Said, t: &Strings) {
        let (Said::Asks(at)
        | Said::Starts(at)
        | Said::Line(at, _)
        | Said::Goes(at)
        | Said::Again(at, _)
        | Said::Ends(at, _)) = &said;
        let most = self.workflow.steps.get(*at).map_or(1, |step| step.tries);
        let Some(step) = self.steps.get_mut(*at) else {
            return;
        };
        match said {
            Said::Asks(_) => step.asks = true,
            Said::Starts(_) => step.started = Some(Instant::now()),
            Said::Line(_, line) => step.writes(shown(&line)),
            Said::Again(_, tried) => step.writes(fill(t.wf_again, &[&tried, &most])),
            Said::Goes(_) => {}
            Said::Ends(_, left) => {
                step.asks = false;
                step.left = Some(left);
            }
        }
    }
}

impl Tool for WorkflowsState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        let root = host.root();
        self.poll(host);
        self.open = true;
        self.enter(root);
        // What was said may be looked at now.
        self.waits.forget_said();
        self.look(host);
        if let Some(root) = &self.root {
            self.kept.read(root, host);
        }
    }

    fn at_work(&self, _t: &'static Strings) -> Option<String> {
        let going = self.going.as_ref().filter(|g| g.running())?;
        Some(going.workflow.name.clone())
    }

    fn away(&self, left: &Path) -> Option<String> {
        let going = self.elsewhere.get(left).filter(|g| g.running())?;
        Some(going.workflow.name.clone())
    }

    fn leave(&mut self, host: &mut dyn Host, left: &Path) {
        self.leave_with(host.goes_on(left));
    }

    fn close(&mut self) {
        *self = Self {
            elsewhere: std::mem::take(&mut self.elsewhere),
            ..Self::default()
        };
    }

    fn poll(&mut self, host: &mut dyn Host) {
        if let Some((part, given)) = self.held.take() {
            self.start(host, part, given);
        }
        if let (Some(root), Some(going)) = (&self.root, &mut self.going) {
            let ran = going.running();
            going.listen(root, host);
            if ran && !going.running() {
                self.kept.read(root, host);
                if let Some(page) = &mut self.shelf {
                    let place = shelf::place(host, root);
                    page.read(place, host);
                }
                if going.was_stopped() {
                    self.waits_no_more();
                }
            }
        }
        if let Some(why) = self.going.as_mut().and_then(|going| going.not.take()) {
            self.going = None;
            // The same question, on what there is now.
            if self.open && self.workflow().is_some_and(|w| w.target.is_some()) {
                self.asks_to_send(host, None);
            }
            match &mut self.deliver {
                Some(page) => page.note = Some(why),
                None => self.note = Some((Level::Warn, why)),
            }
        }
        if let Some(page) = &mut self.deliver {
            page.poll(host);
        }
        self.kept.poll(host);
        if let Some(page) = &mut self.shelf {
            page.poll(host);
        }
        self.poll_keys(host);
        self.poll_away(host, AWAY);
        self.poll_alone(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        view::window(self, host, ctx, t, colors)
    }
}

impl WorkflowsState {
    /// This project is the one the window is about; what goes on for it since
    /// it was left is found again.
    fn enter(&mut self, root: Option<PathBuf>) {
        if self.root == root {
            return;
        }
        let waits = std::mem::take(&mut self.waits);
        self.leave_with(false);
        self.waits = waits;
        self.going = root.as_ref().and_then(|root| self.elsewhere.remove(root));
        if let Some(going) = &mut self.going {
            going.left = None;
            self.chosen = Some(going.workflow.id.clone());
        }
        self.root = root;
    }

    /// Lets go of the project: what runs for it is stopped unless it `goes_on`.
    fn leave_with(&mut self, goes_on: bool) {
        // Let go of, it stops.
        let going = self.going.take().filter(|g| goes_on && g.running());
        if let (Some(mut going), Some(root)) = (going, self.root.take()) {
            going.left = Some(Instant::now());
            self.elsewhere.insert(root, going);
        }
        self.root = None;
        self.held = None;
        self.page = Page::default();
        self.chosen = None;
        self.step = None;
        self.note = None;
        self.kept = Kept::default();
        self.given = None;
        self.shelf = None;
        self.deliver = None;
        self.sending = None;
        self.changing = None;
        self.learnt = None;
        self.undone.clear();
        self.waits = alone::Waits::default();
    }
}

#[cfg(test)]
mod tests;
