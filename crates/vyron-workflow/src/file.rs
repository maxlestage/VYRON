//! What a project wrote in [`FILE`], checked whole before anything runs: each
//! fault with its line.

use serde::Deserialize;
use std::collections::HashMap;
use std::ops::Range;
use toml::Spanned;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::tasks::Task;

/// The file of the workflows, at the root of the project.
pub const FILE: &str = "vyron.workflow.toml";

/// The format this VYRON writes and reads. An older one stays readable.
pub const FORMAT: i64 = 1;

/// The most workflows of a file, and the most steps of one: past that, it was
/// not written by a person.
const MOST: usize = 100;

/// A chain of steps, in the order they run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workflow {
    /// What names it in the file and in a command.
    pub id: String,
    /// Its name for the person: the id when it has none.
    pub name: String,
    /// The line of the file it starts at, from 1.
    pub line: usize,
    /// Each after all those it needs.
    pub steps: Vec<Step>,
}

/// One step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// What names it in its workflow.
    pub id: String,
    /// Its name for the person: the id when it has none.
    pub name: String,
    /// What it does.
    pub act: Act,
    /// The steps that have to succeed before, by their place in
    /// [`Workflow::steps`].
    pub needs: Vec<usize>,
    /// The line of the file it starts at, from 1.
    pub line: usize,
}

/// What a step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Runs this command, at the root of the project.
    Command(String),
    /// Looks at the files, without running anything.
    Check(Check),
}

/// What VYRON checks by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// No key nor password written in the files.
    Secrets,
    /// That, and no grave security problem.
    Security,
}

impl Check {
    /// All of them.
    pub const ALL: [Check; 2] = [Check::Secrets, Check::Security];

    /// Its name in the file.
    pub fn word(self) -> &'static str {
        match self {
            Check::Secrets => "secrets",
            Check::Security => "security",
        }
    }
}

/// A fault of the file, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// Its line, from 1.
    pub line: usize,
    /// What is wrong.
    pub what: Wrong,
}

/// What can be wrong in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// It cannot be read: what the reader of TOML says.
    Unreadable(String),
    /// A word that is not known at that place, and those that are.
    NoWord(String, Vec<String>),
    /// A word that has to be there.
    Missing(String),
    /// It says no format, or one that is not known here.
    Format(Option<i64>),
    /// Nothing is in it.
    Empty,
    /// A workflow without a step.
    NoStep(String),
    /// More workflows, or more steps, than a person writes.
    TooMany(usize),
    /// An id with something else than letters without accent, digits, `-` and
    /// `_`.
    BadId(String),
    /// An id given twice.
    SameId(String),
    /// A step that says neither `run`, `task` nor `check`, or several.
    NotOneAct(String),
    /// A task the project does not have.
    NoTask(String),
    /// A check VYRON does not know.
    NoCheck(String),
    /// A step needs one that is not there.
    NoNeed(String),
    /// Steps that wait for each other: the first one again at the end.
    Circle(Vec<String>),
}

impl Fault {
    /// It in words, with its line.
    pub fn said(&self, t: &Strings) -> String {
        let what = match &self.what {
            Wrong::Unreadable(why) => fill(t.wf_unreadable, &[why]),
            Wrong::NoWord(word, known) => fill(t.wf_no_word, &[word, &known.join(", ")]),
            Wrong::Missing(word) => fill(t.wf_missing, &[word]),
            Wrong::Format(None) => fill(t.wf_no_format, &[&FORMAT]),
            Wrong::Format(Some(format)) => fill(t.wf_format, &[format, &FORMAT]),
            Wrong::Empty => t.wf_empty.to_owned(),
            Wrong::NoStep(id) => fill(t.wf_no_step, &[id]),
            Wrong::TooMany(most) => fill(t.wf_too_many, &[most]),
            Wrong::BadId(id) => fill(t.wf_bad_id, &[id]),
            Wrong::SameId(id) => fill(t.wf_same_id, &[id]),
            Wrong::NotOneAct(id) => fill(t.wf_not_one_act, &[id]),
            Wrong::NoTask(name) => fill(t.wf_no_task, &[name]),
            Wrong::NoCheck(word) => {
                let all = Check::ALL.map(Check::word).join(", ");
                fill(t.wf_no_check, &[word, &all])
            }
            Wrong::NoNeed(id) => fill(t.wf_no_need, &[id]),
            Wrong::Circle(ids) => fill(t.wf_circle, &[&ids.join(" → ")]),
        };
        fill(t.wf_line, &[&self.line, &what])
    }
}

/// Read first and alone: a file of a later VYRON may hold what this one does
/// not know, and is told as such.
#[derive(Deserialize)]
struct Head {
    format: Option<Spanned<i64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(rename = "format")]
    _format: i64,
    #[serde(default)]
    workflow: Vec<WrittenWorkflow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenWorkflow {
    id: Spanned<String>,
    name: Option<String>,
    #[serde(default)]
    step: Vec<WrittenStep>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenStep {
    id: Spanned<String>,
    name: Option<String>,
    run: Option<Spanned<String>>,
    task: Option<Spanned<String>>,
    check: Option<Spanned<String>>,
    /// Without it, the step just before; with an empty list, none.
    needs: Option<Vec<Spanned<String>>>,
}

/// The workflows of a file, or all that is wrong in it. `tasks`: those of the
/// project, that a step can name by their title.
pub fn read(text: &str, tasks: &[Task]) -> Result<Vec<Workflow>, Vec<Fault>> {
    let place = Place(text);
    let unreadable = |e: toml::de::Error| {
        let line = e.span().map_or(1, |span| place.line(&span));
        let what = told(e.message());
        vec![Fault { line, what }]
    };
    let head: Head = toml::from_str(text).map_err(unreadable)?;
    match head.format {
        Some(format) if *format.get_ref() == FORMAT => {}
        other => {
            let line = other.as_ref().map_or(1, |f| place.line(&f.span()));
            let what = Wrong::Format(other.map(Spanned::into_inner));
            return Err(vec![Fault { line, what }]);
        }
    }
    let written: Written = toml::from_str(text).map_err(unreadable)?;
    let mut faults = Vec::new();
    if written.workflow.is_empty() {
        faults.push(Fault {
            line: 1,
            what: Wrong::Empty,
        });
    }
    let mut reader = Reader {
        place,
        tasks,
        faults,
    };
    let mut ids = HashMap::new();
    let mut found = Vec::new();
    for workflow in written.workflow {
        if ids.len() == MOST {
            reader.fault(&workflow.id.span(), Wrong::TooMany(MOST));
            break;
        }
        reader.id(&workflow.id, &mut ids);
        found.extend(reader.workflow(workflow));
    }
    if reader.faults.is_empty() {
        return Ok(found);
    }
    reader.faults.sort_by_key(|fault| fault.line);
    Err(reader.faults)
}

/// What the reader of TOML says, as a fault: the two that are frequent have
/// their own words, in the language of the person.
fn told(message: &str) -> Wrong {
    // Between backquotes: the word in cause first, then those that are known.
    let mut words = message.split('`').skip(1).step_by(2).map(str::to_owned);
    let word = if message.starts_with("unknown field `") {
        words
            .next()
            .map(|word| Wrong::NoWord(word, words.collect()))
    } else if message.starts_with("missing field `") {
        words.next().map(Wrong::Missing)
    } else {
        None
    };
    word.unwrap_or_else(|| Wrong::Unreadable(message.to_owned()))
}

/// Where things are in the text.
#[derive(Clone, Copy)]
struct Place<'a>(&'a str);

impl Place<'_> {
    /// The line something starts at, from 1.
    fn line(&self, span: &Range<usize>) -> usize {
        let before = &self.0.as_bytes()[..span.start.min(self.0.len())];
        before.iter().filter(|b| **b == b'\n').count() + 1
    }
}

struct Reader<'a> {
    place: Place<'a>,
    tasks: &'a [Task],
    faults: Vec<Fault>,
}

impl Reader<'_> {
    fn fault(&mut self, span: &Range<usize>, what: Wrong) {
        let line = self.place.line(span);
        self.faults.push(Fault { line, what });
    }

    /// Notes an id, which names one thing only.
    fn id(&mut self, id: &Spanned<String>, ids: &mut HashMap<String, usize>) {
        let name = id.get_ref();
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
        if name.is_empty() || !name.chars().all(plain) {
            self.fault(&id.span(), Wrong::BadId(name.clone()));
        }
        let place = ids.len();
        if ids.contains_key(name) {
            self.fault(&id.span(), Wrong::SameId(name.clone()));
        }
        // The first one keeps the name; the place is counted all the same.
        ids.entry(name.clone()).or_insert(place);
    }

    /// A workflow, its steps in the order they run; none when that order
    /// cannot be told.
    fn workflow(&mut self, written: WrittenWorkflow) -> Option<Workflow> {
        let id = written.id.get_ref().clone();
        let line = self.place.line(&written.id.span());
        if written.step.is_empty() {
            self.fault(&written.id.span(), Wrong::NoStep(id));
            return None;
        }
        if written.step.len() > MOST {
            self.fault(&written.step[MOST].id.span(), Wrong::TooMany(MOST));
            return None;
        }
        let before = self.faults.len();
        let mut ids = HashMap::new();
        for step in &written.step {
            self.id(&step.id, &mut ids);
        }
        if self.faults.len() > before {
            // The names lie: what is said of the links would too.
            return None;
        }
        let mut steps = Vec::new();
        for (at, step) in written.step.into_iter().enumerate() {
            steps.push(self.step(at, step, &ids));
        }
        let order = match order(&steps) {
            Ok(order) => order,
            Err(circle) => {
                // Its line: the one of the step that comes first in the file.
                let line = circle
                    .iter()
                    .map(|at| steps[*at].line)
                    .min()
                    .unwrap_or(line);
                let names = circle.iter().chain(circle.first());
                let names = names.map(|at| steps[*at].id.clone()).collect();
                self.faults.push(Fault {
                    line,
                    what: Wrong::Circle(names),
                });
                return None;
            }
        };
        let mut place = vec![0; steps.len()];
        for (new, old) in order.iter().enumerate() {
            place[*old] = new;
        }
        let steps = order.iter().map(|old| {
            let mut step = steps[*old].clone();
            step.needs = step.needs.iter().map(|need| place[*need]).collect();
            step
        });
        Some(Workflow {
            name: written.name.unwrap_or_else(|| id.clone()),
            id,
            line,
            steps: steps.collect(),
        })
    }

    fn step(&mut self, at: usize, written: WrittenStep, ids: &HashMap<String, usize>) -> Step {
        let id = written.id.get_ref().clone();
        let mut needs = Vec::new();
        match &written.needs {
            None => needs.extend(at.checked_sub(1)),
            Some(named) => {
                for need in named {
                    match ids.get(need.get_ref()) {
                        Some(place) if needs.contains(place) => {}
                        Some(place) => needs.push(*place),
                        None => self.fault(&need.span(), Wrong::NoNeed(need.get_ref().clone())),
                    }
                }
            }
        }
        // Each fault of the step is told, not the first one only.
        let act = match (written.run, written.task, written.check) {
            (Some(run), None, None) if !run.get_ref().trim().is_empty() => {
                Some(Act::Command(run.into_inner()))
            }
            (None, Some(task), None) => {
                let title = task.get_ref();
                let known = self.tasks.iter().find(|t| t.title() == *title);
                if known.is_none() {
                    self.fault(&task.span(), Wrong::NoTask(title.clone()));
                }
                known.map(|t| Act::Command(t.command.clone()))
            }
            (None, None, Some(check)) => {
                let word = check.get_ref();
                let known = Check::ALL.into_iter().find(|c| c.word() == word);
                if known.is_none() {
                    self.fault(&check.span(), Wrong::NoCheck(word.clone()));
                }
                known.map(Act::Check)
            }
            _ => {
                self.fault(&written.id.span(), Wrong::NotOneAct(id.clone()));
                None
            }
        };
        Step {
            name: written.name.unwrap_or_else(|| id.clone()),
            id,
            // Never run: a file with a fault gives nothing.
            act: act.unwrap_or(Act::Command(String::new())),
            needs,
            line: self.place.line(&written.id.span()),
        }
    }
}

/// The steps in an order where each comes after those it needs, that of the
/// file as far as it can be; or those that wait for each other.
fn order(steps: &[Step]) -> Result<Vec<usize>, Vec<usize>> {
    let mut order: Vec<usize> = Vec::new();
    while order.len() < steps.len() {
        let ready = |at: &usize| {
            let needs = &steps[*at].needs;
            !order.contains(at) && needs.iter().all(|need| order.contains(need))
        };
        match (0..steps.len()).find(ready) {
            Some(at) => order.push(at),
            None => return Err(circle(steps, &order)),
        }
    }
    Ok(order)
}

/// Steps that wait for each other, each before the one it needs. `done`: those
/// that wait for nobody; there is at least one other.
fn circle(steps: &[Step], done: &[usize]) -> Vec<usize> {
    let waits = |at: &usize| !done.contains(at);
    // Each that waits needs one that waits: followed long enough, the way
    // comes back on itself.
    let mut way: Vec<usize> = (0..steps.len()).find(waits).into_iter().collect();
    while let Some(next) = way
        .last()
        .and_then(|at| steps[*at].needs.iter().copied().find(waits))
    {
        if let Some(from) = way.iter().position(|at| *at == next) {
            return way.split_off(from);
        }
        way.push(next);
    }
    way
}
