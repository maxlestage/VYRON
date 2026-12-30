//! What a project wrote in [`FILE`], checked whole before anything runs: each
//! fault with its line.

use crate::print::Files;
use serde::Deserialize;
use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;
use toml::Spanned;
use vyron_core::Strings;
use vyron_core::checks;
use vyron_core::i18n::fill;
use vyron_filesystem::tasks::Task;

/// The file of the workflows, at the root of the project.
pub const FILE: &str = "vyron.workflow.toml";

/// The format this VYRON writes and reads. An older one stays readable.
pub const FORMAT: i64 = 1;

/// The most workflows of a file, and the most steps of one: past that, it was
/// not written by a person.
const MOST: usize = 100;

/// The most tries of a step: past that, it is the step that is wrong.
const MOST_TRIES: i64 = 10;

/// The most steps that run at the same time.
const MOST_AT_ONCE: i64 = 16;

/// The most keys a step is given.
const MOST_KEYS: usize = 20;

/// The most names of files of a step.
const MOST_NAMES: usize = 100;

/// Steps, and what each of them waits for.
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
    /// How many steps may run at the same time, when the file says it.
    pub at_once: Option<usize>,
    /// What starts it by itself, once the person agreed.
    pub start: Vec<Start>,
    /// Where it puts the project, when it does.
    pub target: Option<Target>,
    /// Whether another one names it to go back: it is not run by itself.
    pub goes_back: bool,
}

/// Where a workflow puts the project, for others to see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Its name for the person: `production`.
    pub name: String,
    /// Where to see what is there.
    pub address: Option<String>,
    /// The id of the workflow that puts back there what it held before.
    pub back: Option<String>,
}

/// The longest name of a target, in characters.
const LONGEST: usize = 60;

/// What the person does that can start a workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Start {
    /// They save a file of the project.
    Save,
    /// They commit.
    Commit,
}

impl Start {
    /// Each of them.
    pub const ALL: [Start; 2] = [Start::Save, Start::Commit];

    /// How the file says it.
    pub fn word(self) -> &'static str {
        match self {
            Start::Save => "save",
            Start::Commit => "commit",
        }
    }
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
    /// The steps that have to be over before, by their place in
    /// [`Workflow::steps`].
    pub needs: Vec<usize>,
    /// Whether it wants them to have passed.
    pub when: When,
    /// The systems it is for: all of them when empty.
    pub on: Vec<System>,
    /// The longest one try of its command lasts.
    pub limit: Option<Duration>,
    /// How many times its command is tried at most, from 1.
    pub tries: u32,
    /// What the person has to agree to before it starts.
    pub ask: Option<String>,
    /// The keys its command is given, by the name of their variable. Their
    /// value is nowhere in the file.
    pub keys: Vec<String>,
    /// All that its command reads: while they are the same, it is not run
    /// again. With none, it always is.
    pub files: Files,
    /// What its command makes: it runs again when that is gone, or not as it
    /// left it.
    pub makes: Files,
    /// What its command makes, that is kept once it passed: a version of its
    /// own in the [`vyron_artifacts::Shelf`] of the project.
    pub keep: Files,
    /// The wall its command works behind; none when it runs as any program of
    /// the person.
    pub inside: Option<Inside>,
    /// The line of the file it starts at, from 1.
    pub line: usize,
}

/// A step behind a wall: it reads the project but for its private files, none
/// of those of the person, and writes only where it is said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    /// The folders of the project it writes in, from its root.
    pub writes: Vec<String>,
    /// Whether it reaches the Internet.
    pub internet: bool,
}

impl Inside {
    /// Whether a step can be let to write there: a folder of the project, by
    /// its name. Neither its root nor what Git and VYRON run by themselves,
    /// from which a command would come out of the wall later.
    fn is_place(text: &str) -> bool {
        let part = |part: &str| {
            !part.is_empty()
                && !part.starts_with(' ')
                && !part.ends_with([' ', '.'])
                && ![".git", ".vyron"].contains(&&*part.to_ascii_lowercase())
        };
        let text = text.strip_suffix('/').unwrap_or(text);
        text.split('/').all(part) && !text.contains(['\\', ':', '*', '?', '!', '~', '\0'])
    }
}

/// What a step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Runs this command, at the root of the project.
    Command(String),
    /// Looks at the files, without running anything.
    Check(Check),
    /// Runs this command of an extension of the person, that finds what is
    /// wrong: `nora.names/check`. On each of the files the step names, or once
    /// on none.
    Extension(String),
}

impl Step {
    /// A step that only does this, after nobody.
    pub fn new(id: &str, act: Act) -> Step {
        Step {
            id: id.to_owned(),
            name: id.to_owned(),
            act,
            needs: Vec::new(),
            when: When::Passed,
            on: Vec::new(),
            limit: None,
            tries: 1,
            ask: None,
            keys: Vec::new(),
            files: Files::default(),
            makes: Files::default(),
            keep: Files::default(),
            inside: None,
            line: 1,
        }
    }

    /// Whether it is for the system VYRON runs on now.
    pub fn is_here(&self) -> bool {
        self.on.is_empty() || self.on.iter().any(|system| system.is_here())
    }
}

/// When a step runs, once those it needs are over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// If nothing failed.
    Passed,
    /// If one it needs, near or far, did not pass.
    Failed,
    /// In any case.
    Always,
}

impl When {
    /// All of them.
    pub const ALL: [When; 3] = [When::Passed, When::Failed, When::Always];

    /// Its name in the file.
    pub fn word(self) -> &'static str {
        match self {
            When::Passed => "passed",
            When::Failed => "failed",
            When::Always => "always",
        }
    }
}

/// A system VYRON runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// Linux.
    Linux,
    /// macOS.
    MacOs,
    /// Windows.
    Windows,
}

impl System {
    /// All of them.
    pub const ALL: [System; 3] = [System::Linux, System::MacOs, System::Windows];

    /// Its name in the file, the one Rust gives it.
    pub fn word(self) -> &'static str {
        match self {
            System::Linux => "linux",
            System::MacOs => "macos",
            System::Windows => "windows",
        }
    }

    /// Its name for the person.
    pub fn name(self) -> &'static str {
        match self {
            System::Linux => "Linux",
            System::MacOs => "macOS",
            System::Windows => "Windows",
        }
    }

    /// Whether VYRON runs on it now.
    pub fn is_here(self) -> bool {
        self.word() == std::env::consts::OS
    }
}

/// What VYRON checks by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// No key nor password written in the files.
    Secrets,
    /// That, and no grave security problem.
    Security,
    /// The project keeps the rules it gives its own architecture.
    Architecture,
}

impl Check {
    /// All of them.
    pub const ALL: [Check; 3] = [Check::Secrets, Check::Security, Check::Architecture];

    /// Its name in the file.
    pub fn word(self) -> &'static str {
        match self {
            Check::Secrets => "secrets",
            Check::Security => "security",
            Check::Architecture => "architecture",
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
    /// A step that says neither `run`, `task`, `check` nor `extension`, or
    /// several.
    NotOneAct(String),
    /// A task the project does not have.
    NoTask(String),
    /// A check VYRON does not know.
    NoCheck(String),
    /// What cannot be the name of a command of an extension.
    BadExtension(String),
    /// A step needs one that is not there.
    NoNeed(String),
    /// A value that a word cannot have: the word, the value, and what it can
    /// have.
    BadValue(&'static str, String, String),
    /// A word that says how to run a command, in a step that runs none.
    OnlyCommand(&'static str),
    /// A word of a step that is done each time, whatever its files are.
    EachTime(&'static str),
    /// A name a variable cannot have.
    BadKey(String),
    /// A step that waits for a failure, and for no step.
    WaitsNobody(String),
    /// Steps that wait for each other: the first one again at the end.
    Circle(Vec<String>),
    /// A workflow that puts the project somewhere, and starts by itself.
    NeverAlone,
    /// A workflow to go back with that cannot be one.
    BadBack(String),
}

impl Fault {
    /// It in words, with its line.
    pub fn said(&self, t: &Strings) -> String {
        fill(t.wf_line, &[&self.line, &self.what.said(t)])
    }
}

impl Wrong {
    /// It in words.
    pub fn said(&self, t: &Strings) -> String {
        match self {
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
            Wrong::BadExtension(name) => fill(t.wf_bad_extension, &[name]),
            Wrong::NoNeed(id) => fill(t.wf_no_need, &[id]),
            Wrong::BadValue(word, value, can) => fill(t.wf_bad_value, &[value, word, can]),
            Wrong::OnlyCommand(word) => fill(t.wf_only_command, &[word]),
            Wrong::EachTime(word) => fill(t.wf_each_time, &[word]),
            Wrong::BadKey(name) => fill(t.wf_bad_key, &[name]),
            Wrong::WaitsNobody(id) => fill(t.wf_waits_nobody, &[id]),
            Wrong::Circle(ids) => fill(t.wf_circle, &[&ids.join(" → ")]),
            Wrong::NeverAlone => t.wf_never_alone.to_owned(),
            Wrong::BadBack(id) => fill(t.wf_bad_back, &[id]),
        }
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
    at_once: Option<Spanned<i64>>,
    #[serde(default)]
    start: Vec<Spanned<String>>,
    target: Option<Spanned<String>>,
    address: Option<Spanned<String>>,
    back: Option<Spanned<String>>,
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
    extension: Option<Spanned<String>>,
    /// Without it, the step just before; with an empty list, none.
    needs: Option<Vec<Spanned<String>>>,
    when: Option<Spanned<String>>,
    #[serde(default)]
    on: Vec<Spanned<String>>,
    limit: Option<Spanned<String>>,
    tries: Option<Spanned<i64>>,
    ask: Option<Spanned<String>>,
    #[serde(default)]
    keys: Vec<Spanned<String>>,
    #[serde(default)]
    files: Vec<Spanned<String>>,
    #[serde(default)]
    makes: Vec<Spanned<String>>,
    #[serde(default)]
    keep: Vec<Spanned<String>>,
    /// Said, even empty, it puts the step behind a wall.
    writes: Option<Spanned<Vec<Spanned<String>>>>,
    internet: Option<Spanned<bool>>,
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
    let mut found: Vec<Workflow> = Vec::new();
    let backs: Vec<Spanned<String>> = written
        .workflow
        .iter()
        .filter_map(|workflow| workflow.back.clone())
        .collect();
    for workflow in written.workflow {
        if ids.len() == MOST {
            reader.fault(&workflow.id.span(), Wrong::TooMany(MOST));
            break;
        }
        reader.id(&workflow.id, &mut ids);
        found.extend(reader.workflow(workflow));
    }
    for back in &backs {
        // One that is there with a fault of its own is told for that fault.
        let id = back.get_ref();
        match found.iter_mut().find(|w| w.id == *id) {
            Some(one) if one.target.is_none() && one.start.is_empty() => one.goes_back = true,
            None if ids.contains_key(id) => {}
            _ => reader.fault(&back.span(), Wrong::BadBack(id.clone())),
        }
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

/// No text.
const NONE: &Vec<Spanned<String>> = &Vec::new();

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
        let at_once = self.number("at_once", written.at_once.as_ref(), MOST_AT_ONCE);
        let mut start = Vec::new();
        for word in &written.start {
            let known = self.one_of("start", word, &Start::ALL, Start::word);
            start.extend(known.filter(|known| !start.contains(known)));
        }
        let target = self.target(&written);
        if let Some(word) = written.start.first().filter(|_| written.target.is_some()) {
            self.fault(&word.span(), Wrong::NeverAlone);
        }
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
            at_once: at_once.map(|n| n as usize),
            start,
            target,
            // Known once all of them are read.
            goes_back: false,
        })
    }

    /// Where a workflow puts the project: its name, what shows it, and what
    /// goes back.
    fn target(&mut self, written: &WrittenWorkflow) -> Option<Target> {
        let (address, back) = (&written.address, &written.back);
        let Some(name) = &written.target else {
            for word in [address, back].into_iter().flatten() {
                self.fault(&word.span(), Wrong::Missing("target".to_owned()));
            }
            return None;
        };
        let text = name.get_ref().trim();
        let long = text.chars().count() > LONGEST;
        if text.is_empty() || long || text.contains(char::is_control) {
            let can = "production, staging…".to_owned();
            let wrong = Wrong::BadValue("target", name.get_ref().clone(), can);
            self.fault(&name.span(), wrong);
        }
        if let Some(said) = address.as_ref().filter(|said| !is_address(said.get_ref())) {
            let can = "https://…".to_owned();
            let wrong = Wrong::BadValue("address", said.get_ref().clone(), can);
            self.fault(&said.span(), wrong);
        }
        Some(Target {
            name: text.to_owned(),
            address: address.as_ref().map(|said| said.get_ref().clone()),
            back: back.as_ref().map(|said| said.get_ref().clone()),
        })
    }

    /// A number from 1 to `most`.
    fn number(
        &mut self,
        word: &'static str,
        said: Option<&Spanned<i64>>,
        most: i64,
    ) -> Option<u32> {
        let said = said?;
        let number = *said.get_ref();
        if (1..=most).contains(&number) {
            return u32::try_from(number).ok();
        }
        let can = format!("1 – {most}");
        self.fault(&said.span(), Wrong::BadValue(word, number.to_string(), can));
        None
    }

    /// Names of files of the project.
    fn files(&mut self, word: &'static str, said: Vec<Spanned<String>>) -> Files {
        if let Some(more) = said.get(MOST_NAMES) {
            self.fault(&more.span(), Wrong::TooMany(MOST_NAMES));
            return Files::default();
        }
        let can = || "src, *.toml, **/*.rs, !target…".to_owned();
        let only_but = said.iter().all(|text| text.get_ref().starts_with('!'));
        for (at, text) in said.iter().enumerate() {
            if !Files::is_one(text.get_ref()) || (only_but && at == 0) {
                let wrong = Wrong::BadValue(word, text.get_ref().clone(), can());
                self.fault(&text.span(), wrong);
            }
        }
        Files::new(said.into_iter().map(Spanned::into_inner).collect())
    }

    /// Folders of the project to write in.
    fn places(&mut self, said: Vec<Spanned<String>>) -> Vec<String> {
        if let Some(more) = said.get(MOST_NAMES) {
            self.fault(&more.span(), Wrong::TooMany(MOST_NAMES));
            return Vec::new();
        }
        for text in said.iter().filter(|text| !Inside::is_place(text.get_ref())) {
            let can = "target, dist, build/out…".to_owned();
            let wrong = Wrong::BadValue("writes", text.get_ref().clone(), can);
            self.fault(&text.span(), wrong);
        }
        said.into_iter().map(Spanned::into_inner).collect()
    }

    /// One of the values a word can have.
    fn one_of<T: Copy>(
        &mut self,
        word: &'static str,
        said: &Spanned<String>,
        all: &[T],
        name: impl Fn(T) -> &'static str,
    ) -> Option<T> {
        let found = all.iter().find(|one| name(**one) == said.get_ref());
        if found.is_none() {
            let can: Vec<&str> = all.iter().map(|one| name(*one)).collect();
            let wrong = Wrong::BadValue(word, said.get_ref().clone(), can.join(", "));
            self.fault(&said.span(), wrong);
        }
        found.copied()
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
        let when = written.when.as_ref();
        let when = when.and_then(|word| self.one_of("when", word, &When::ALL, When::word));
        let when = when.unwrap_or(When::Passed);
        if when == When::Failed
            && needs.is_empty()
            && written.needs.as_ref().is_none_or(Vec::is_empty)
        {
            self.fault(&written.id.span(), Wrong::WaitsNobody(id.clone()));
        }
        let mut on = Vec::new();
        for word in &written.on {
            on.extend(self.one_of("on", word, &System::ALL, System::word));
        }
        let limit = written.limit.as_ref().and_then(|said| {
            let limit = span(said.get_ref());
            if limit.is_none() {
                let can = "30s, 10m, 2h… (≤ 24h)".to_owned();
                let wrong = Wrong::BadValue("limit", said.get_ref().clone(), can);
                self.fault(&said.span(), wrong);
            }
            limit
        });
        let tries = self.number("tries", written.tries.as_ref(), MOST_TRIES);
        if written.check.is_some() || written.extension.is_some() {
            let limit = written.limit.as_ref().map(|said| ("limit", said.span()));
            let tries = written.tries.as_ref().map(|said| ("tries", said.span()));
            let lists = [
                ("keys", &written.keys),
                // Those a command of an extension looks at.
                (
                    "files",
                    match &written.extension {
                        Some(_) => NONE,
                        None => &written.files,
                    },
                ),
                ("makes", &written.makes),
                ("keep", &written.keep),
            ];
            let lists = lists
                .into_iter()
                .filter_map(|(word, all)| Some((word, all.first()?.span())));
            let writes = written.writes.as_ref().map(|said| ("writes", said.span()));
            let lists = lists.chain(writes);
            for (word, at) in limit.into_iter().chain(tries).chain(lists) {
                self.fault(&at, Wrong::OnlyCommand(word));
            }
        }
        // Once its files are the same, it would not agree, publish or repair.
        if let Some(files) = written.files.first() {
            let word = if written.ask.is_some() {
                Some("ask")
            } else if !written.keys.is_empty() {
                Some("keys")
            } else {
                (when != When::Passed).then_some("when")
            };
            if let Some(word) = word {
                self.fault(&files.span(), Wrong::EachTime(word));
            }
        } else if let Some(makes) = written.makes.first() {
            self.fault(&makes.span(), Wrong::Missing("files".to_owned()));
        }
        let files = self.files("files", written.files);
        let makes = self.files("makes", written.makes);
        let keep = self.files("keep", written.keep);
        if let Some(internet) = written
            .internet
            .as_ref()
            .filter(|_| written.writes.is_none())
        {
            self.fault(&internet.span(), Wrong::Missing("writes".to_owned()));
        }
        let internet = written.internet.is_some_and(Spanned::into_inner);
        let inside = written.writes.map(|said| Inside {
            writes: self.places(said.into_inner()),
            internet,
        });
        let ask = written.ask.map(|said| {
            let text = said.get_ref().trim().to_owned();
            if text.is_empty() {
                self.fault(&said.span(), Wrong::Missing("ask".to_owned()));
            }
            text
        });
        let mut keys: Vec<String> = Vec::new();
        for said in &written.keys {
            let name = said.get_ref();
            // Windows does not tell the capitals apart in these names.
            if !is_variable(name) || keys.iter().any(|k| k.eq_ignore_ascii_case(name)) {
                self.fault(&said.span(), Wrong::BadKey(name.clone()));
            } else if keys.len() == MOST_KEYS {
                self.fault(&said.span(), Wrong::TooMany(MOST_KEYS));
                break;
            }
            keys.push(name.clone());
        }
        // Each fault of the step is told, not the first one only.
        let act = match (written.run, written.task, written.check, written.extension) {
            (Some(run), None, None, None) if !run.get_ref().trim().is_empty() => {
                Some(Act::Command(run.into_inner()))
            }
            (None, Some(task), None, None) => {
                let title = task.get_ref();
                let known = self.tasks.iter().find(|t| t.title() == *title);
                if known.is_none() {
                    self.fault(&task.span(), Wrong::NoTask(title.clone()));
                }
                known.map(|t| Act::Command(t.line()))
            }
            (None, None, Some(check), None) => {
                let word = check.get_ref();
                let known = Check::ALL.into_iter().find(|c| c.word() == word);
                if known.is_none() {
                    self.fault(&check.span(), Wrong::NoCheck(word.clone()));
                }
                known.map(Act::Check)
            }
            (None, None, None, Some(extension)) => {
                let name = extension.get_ref();
                if checks::named(name).is_none() {
                    self.fault(&extension.span(), Wrong::BadExtension(name.clone()));
                }
                // Whether it is there is said when it runs: it depends on the
                // person, not on the project.
                Some(Act::Extension(name.clone()))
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
            when,
            on,
            limit,
            tries: tries.unwrap_or(1),
            ask,
            keys,
            files,
            makes,
            keep,
            inside,
            line: self.place.line(&written.id.span()),
        }
    }
}

/// Whether this leads to a page, with no name nor password in it.
fn is_address(text: &str) -> bool {
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    let host = rest.and_then(|rest| rest.split(['/', '?', '#']).next());
    host.is_some_and(|host| !host.is_empty() && !host.contains('@'))
        && text.len() <= 2_000
        && !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Whether a variable can have this name on every system: letters without
/// accent, digits and `_`, no digit first.
fn is_variable(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    name.len() <= 100
        && name.chars().all(plain)
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && !name.is_empty()
}

/// A time as a person writes it: a whole number, then `s`, `m` or `h`. At
/// most a day.
fn span(text: &str) -> Option<Duration> {
    let (number, one) = [("s", 1), ("m", 60), ("h", 3600)]
        .into_iter()
        .find_map(|(unit, one)| Some((text.strip_suffix(unit)?, one)))?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds = number.parse::<u64>().ok()?.checked_mul(one)?;
    (1..=24 * 3600)
        .contains(&seconds)
        .then(|| Duration::from_secs(seconds))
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
