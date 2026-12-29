//! Which function of the project costs its time, and which one holds its
//! memory: a program is recorded by a tool everybody knows — samply for the
//! time, heaptrack for the memory — and what it saw is told by function and by
//! line of the project.
//!
//! What the code of others costs is charged to the function of the project
//! that called it: a slow sort is the business of who sorts. A program of
//! Cargo is built apart for this, as fast as the one that is given to people,
//! with only the lines of its code to be read: what Cargo built before stays.

use crate::code;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};
use vyron_core::process::{self, Ended, Order, Outputs, Step};
use vyron_platform_core::TaskId;

mod memory;
mod time;

/// What is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    /// The time of the processor, in microseconds.
    Time,
    /// The memory held when the program holds the most, in bytes.
    Memory,
}

impl What {
    /// The program that records it.
    pub fn recorder(self) -> &'static str {
        match self {
            What::Time => "samply",
            What::Memory => "heaptrack",
        }
    }

    /// Whether its recorder exists for this system.
    pub fn is_seen_here(self) -> bool {
        self == What::Time || cfg!(target_os = "linux")
    }
}

/// A function of the project, and what it costs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// Its name, with that of what it belongs to.
    pub name: String,
    /// Its file, from the folder of the project.
    pub file: PathBuf,
    /// Its first line, from 1.
    pub line: usize,
    /// What it costs itself, with the code of others that it calls.
    pub own: u64,
    /// The same, with the functions of the project it calls.
    pub with: u64,
    /// Its lines that cost the most, the most first.
    pub lines: Vec<Line>,
}

/// A line of a function, and what it costs with all it calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Which one in its file, from 1.
    pub line: usize,
    /// What it costs.
    pub cost: u64,
    /// What is written there.
    pub text: String,
}

/// The lines told of a function.
const LINES: usize = 6;

impl Function {
    /// Its line that costs the most; its first one when none is known.
    pub fn worst_line(&self) -> usize {
        self.lines.first().map_or(self.line, |line| line.line)
    }
}

/// What a program costs, function by function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Costs {
    /// What was looked for.
    pub what: What,
    /// All it costs.
    pub total: u64,
    /// What no function of the project asked for.
    pub outside: u64,
    /// Its functions, the one that costs the most itself first.
    pub functions: Vec<Function>,
}

/// Why there is nothing to tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// What records it is not installed.
    Missing(What),
    /// Nothing records it on this system.
    NotHere,
    /// This command builds or checks: it runs no program of the project.
    RunsNothing,
    /// The command is made of several, or sets variables.
    NotOneProgram,
    /// The program does not build.
    NotBuilt,
    /// Linux does not let programs be recorded, at this level.
    Refused(String),
    /// Nothing seen comes from the project: without the lines of its code, or
    /// too short.
    NothingSeen,
    /// On macOS, what records it did not catch the program as it started, and
    /// gave up. Nothing is wrong with the program: another try does it, most
    /// often.
    NotCaught,
    /// It was stopped.
    Stopped,
    /// Something else failed, and what.
    Failed(String),
}

/// Where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// The program is being built.
    Building,
    /// It runs, and is recorded.
    Running,
    /// What was recorded is being read.
    Reading,
    /// A line that was written.
    Output(String),
}

/// The words of a command, each with where it is. None when it is more than
/// one program and its words: another command after it, variables before it,
/// something a shell would replace.
fn words(command: &str) -> Option<Vec<(usize, usize)>> {
    let mut words = Vec::new();
    let mut start = None;
    let mut quote = None;
    for (at, c) in command.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '$' | '`' | '%') | (None, '$' | '`' | '%') => return None,
            (Some(_), _) => {}
            (None, '&' | '|' | ';' | '<' | '>' | '(' | ')' | '\n') => return None,
            (None, c) if c.is_whitespace() => {
                words.extend(start.take().map(|start| (start, at)));
                continue;
            }
            (None, '"' | '\'') => quote = Some(c),
            (None, _) => {}
        }
        start = start.or(Some(at));
    }
    words.extend(start.map(|start| (start, command.len())));
    let first = words.first().map(|(from, to)| &command[*from..*to])?;
    (quote.is_none() && !first.contains('=')).then_some(words)
}

/// The options of Cargo that take the word after them.
const TAKES_ONE: &[&str] = &[
    "-p",
    "--package",
    "--exclude",
    "--bin",
    "--example",
    "--test",
    "--bench",
    "-F",
    "--features",
    "--target",
    "--target-dir",
    "--manifest-path",
    "-j",
    "--jobs",
    "--color",
    "--config",
    "--message-format",
    "-Z",
    "-C",
    "--lockfile-path",
];

/// A command to record: what builds the program first, when Cargo does, then
/// what runs it.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    build: Option<String>,
    run: String,
    /// Cargo runs it: its programs are started by what it is told.
    cargo: bool,
}

/// How a command is recorded; `config` is the file Cargo is given, as a word.
fn plan(command: &str, config: &str) -> Result<Plan, Problem> {
    let command = command.trim();
    let places = words(command).ok_or(Problem::NotOneProgram)?;
    let word = |at: usize| places.get(at).map(|(from, to)| &command[*from..*to]);
    if word(0) != Some("cargo") {
        return Ok(Plan {
            build: None,
            run: command.to_owned(),
            cargo: false,
        });
    }
    let toolchain = word(1).filter(|word| word.starts_with('+'));
    let at = if toolchain.is_some() { 2 } else { 1 };
    let (builds, runs) = match word(at) {
        Some("run" | "r") => ("build", "run"),
        Some("test" | "t") => ("test --no-run", "test"),
        Some("bench") => ("bench --no-run", "bench"),
        _ => return Err(Problem::RunsNothing),
    };
    let mut options = Vec::new();
    let mut rest = at + 1;
    while let Some(option) = word(rest).filter(|w| w.starts_with('-') && *w != "--") {
        rest += 1;
        match option {
            // It has a profile of its own.
            "--release" | "-r" => {}
            "--profile" => rest += 1,
            _ if option.starts_with("--profile=") => {}
            _ => {
                options.push(option);
                if TAKES_ONE.contains(&option) {
                    options.extend(word(rest));
                    rest += 1;
                }
            }
        }
    }
    let cargo = match toolchain {
        Some(toolchain) => format!("cargo {toolchain}"),
        None => "cargo".to_owned(),
    };
    let mut told = format!("--config {config} --profile {PROFILE}");
    for option in options {
        told = format!("{told} {option}");
    }
    // What is left is for the program, or the name of a test.
    let left = places.get(rest).map_or("", |(from, _)| &command[*from..]);
    let named = builds != "build" && !left.is_empty() && !left.starts_with("--");
    // Options may come after the name of the test too.
    if named && left.split_whitespace().any(|w| w.starts_with("--profile")) {
        return Err(Problem::NotOneProgram);
    }
    let left = match named {
        true => left.replacen(" --release", "", 1),
        false => left.to_owned(),
    };
    Ok(Plan {
        build: Some(format!("{cargo} {builds} {told}")),
        run: format!("{cargo} {runs} {told} {left}")
            .trim_end()
            .to_owned(),
        cargo: true,
    })
}

/// The profile of Cargo a program is recorded with: a folder of its own beside
/// `debug` and `release`.
const PROFILE: &str = "vyron";

/// The file Cargo is given: how it builds, and what starts its programs.
fn cargo_config(runner: &[String]) -> String {
    let mut text = format!(
        "[profile.{PROFILE}]\ninherits = \"release\"\ndebug = \"line-tables-only\"\nstrip = false\n"
    );
    if !runner.is_empty() {
        let words: Vec<String> = runner.iter().map(|w| format!("{w:?}")).collect();
        let runner = words.join(", ");
        text.push_str(&format!("\n[target.'cfg(all())']\nrunner = [{runner}]\n"));
    }
    text
}

/// A path as a word of a command, in the shell of this system.
fn word_of(path: &Path) -> String {
    let path = path.to_string_lossy();
    match cfg!(windows) {
        true => format!("\"{path}\""),
        false => vyron_core::script::quote(&path),
    }
}

/// The folder a recording is written in, gone with it.
struct Scratch(PathBuf);

/// How long one that VYRON left behind, closed at once, is kept.
const LEFT_FOR: Duration = Duration::from_secs(24 * 3600);

impl Scratch {
    fn new(within: &Path) -> std::io::Result<Scratch> {
        std::fs::create_dir_all(within)?;
        for left in std::fs::read_dir(within)?.flatten() {
            let since = left.metadata().and_then(|m| m.modified());
            let since = since.map(|at| SystemTime::now().duration_since(at));
            if since.is_ok_and(|age| age.is_ok_and(|age| age > LEFT_FOR)) {
                let _ = std::fs::remove_dir_all(left.path());
            }
        }
        let id = TaskId::random().map_err(std::io::Error::other)?;
        let folder = within.join(id.to_string());
        std::fs::create_dir(&folder)?;
        Ok(Scratch(folder))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What is needed to run something for a recording.
struct Runner<'a> {
    dir: &'a Path,
    may: &'a dyn Fn() -> bool,
    stop: &'a AtomicBool,
}

/// The lines kept to tell why something failed.
const LAST: usize = 12;

impl Runner<'_> {
    /// Runs a command to its end: how it ended, and its last lines.
    fn run(
        &self,
        command: String,
        env: Vec<(std::ffi::OsString, Option<std::ffi::OsString>)>,
        say: &mut dyn FnMut(Said),
    ) -> Result<(Ended, Vec<String>), Problem> {
        let order = Order {
            id: TaskId::random().map_err(|e| Problem::Failed(e.to_string()))?,
            command,
            through: Vec::new(),
            folder: self.dir.to_path_buf(),
            room: None,
            limit: None,
            env,
            outputs: Outputs::Apart,
            may: self.may,
        };
        let mut last: Vec<String> = Vec::new();
        let done = process::run(order, self.stop, &mut |step| {
            if let Step::Line(line) = step {
                let line = crate::observatory::shown(&String::from_utf8_lossy(line));
                if last.len() == LAST {
                    last.remove(0);
                }
                last.push(line.clone());
                say(Said::Output(line));
            }
        });
        match done.ended() {
            Ended::Stopped | Ended::TimedOut => Err(Problem::Stopped),
            Ended::NotStarted(why) => Err(Problem::Failed(why.clone())),
            ended => Ok((ended.clone(), last)),
        }
    }
}

/// Runs `command` in `dir` while it is recorded, to its end, on the thread
/// that calls it, and tells what the functions of the project cost. What is
/// recorded waits in a folder of its own in `within`, and goes at the end.
/// `may` is asked again just before each thing that starts.
pub fn record(
    command: &str,
    what: What,
    (dir, within): (&Path, &Path),
    may: &dyn Fn() -> bool,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Said),
) -> Result<Costs, Problem> {
    if !what.is_seen_here() {
        return Err(Problem::NotHere);
    }
    let failed = |e: std::io::Error| Problem::Failed(e.to_string());
    // Told before anything is asked of the system.
    plan(command, "")?;
    let recorder = process::which(what.recorder()).ok_or(Problem::Missing(what))?;
    let scratch = Scratch::new(within).map_err(failed)?;
    let config = scratch.file("cargo.toml");
    let plan = plan(command, &word_of(&config))?;
    let through = memory::recorded_by(&recorder, &scratch);
    let runner = match what {
        What::Memory => through.as_slice(),
        What::Time => &[],
    };
    std::fs::write(&config, cargo_config(runner)).map_err(failed)?;
    let runs = Runner { dir, may, stop };
    if let Some(build) = plan.build {
        say(Said::Building);
        let (ended, _) = runs.run(build, Vec::new(), say)?;
        if ended != Ended::Succeeded {
            return Err(Problem::NotBuilt);
        }
    }
    say(Said::Running);
    match what {
        What::Time => time::record(&recorder, &plan.run, &scratch, &runs, say),
        What::Memory => {
            let line = match plan.cargo {
                true => plan.run,
                false => {
                    let through: Vec<String> =
                        through.iter().map(|w| word_of(Path::new(w))).collect();
                    format!("{} {}", through.join(" "), plan.run)
                }
            };
            memory::record(line, &scratch, &runs, say)
        }
    }
}

/// A place in the code, as a recorder tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    function: String,
    file: Option<String>,
    line: usize,
}

/// Adds up what each function of the project costs.
struct Tally<'a> {
    root: &'a Path,
    /// The same folder, without its links: a compiler may write either.
    real: PathBuf,
    texts: HashMap<PathBuf, Option<String>>,
    files: HashMap<String, Option<PathBuf>>,
    /// Which function each place is in.
    places: HashMap<(PathBuf, usize), usize>,
    named: HashMap<(PathBuf, usize), usize>,
    /// Which function what a compiler gives no line to is in, by its name.
    lineless: HashMap<(PathBuf, String), usize>,
    functions: Vec<Function>,
    /// What each line of each function costs.
    lines: Vec<BTreeMap<usize, u64>>,
    total: u64,
    outside: u64,
}

impl<'a> Tally<'a> {
    fn new(root: &'a Path) -> Tally<'a> {
        let real = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        Tally {
            root,
            real: process::unmarked(&real).into_owned(),
            texts: HashMap::new(),
            files: HashMap::new(),
            places: HashMap::new(),
            named: HashMap::new(),
            lineless: HashMap::new(),
            functions: Vec::new(),
            lines: Vec::new(),
            total: 0,
            outside: 0,
        }
    }

    /// The file of the project a recorder names, from its folder.
    fn file(&mut self, named: &str) -> Option<PathBuf> {
        if let Some(known) = self.files.get(named) {
            return known.clone();
        }
        let path = process::unmarked(Path::new(named));
        let inside = |path: &Path| {
            let rel = path.strip_prefix(self.root);
            let rel = rel.or_else(|_| path.strip_prefix(&self.real)).ok()?;
            self.root.join(rel).is_file().then(|| rel.to_path_buf())
        };
        let found = match path.is_absolute() {
            true => inside(&path),
            // From where its compiler ran: this folder, or one above it when
            // it is a part of a workspace.
            false => self
                .root
                .ancestors()
                .find_map(|dir| inside(&dir.join(&path))),
        };
        self.files.insert(named.to_owned(), found.clone());
        found
    }

    /// The function of the project a place is in, and its line.
    fn found(&mut self, place: &Place) -> Option<(usize, usize)> {
        let file = self.file(place.file.as_deref()?)?;
        let line = place.line;
        // The line 0 is that of no line: it says nothing of the function.
        let bare = short(&place.function);
        let (known, lineless) = match line {
            0 => {
                let key = (file.clone(), bare.to_owned());
                (self.lineless.get(&key).copied(), Some(key))
            }
            _ => (self.places.get(&(file.clone(), line)).copied(), None),
        };
        if let Some(at) = known {
            return Some((at, line));
        }
        let path = self.root.join(&file);
        let text = self.texts.entry(file.clone());
        let text = text.or_insert_with(|| std::fs::read_to_string(path).ok());
        let written = text.as_ref().and_then(|text| match line {
            0 => code::written_as(&file, text, bare),
            _ => code::written_at(&file, text, line),
        });
        let (name, first) = written.unwrap_or_else(|| (bare.to_owned(), line.max(1)));
        let at = *self.named.entry((file.clone(), first)).or_insert_with(|| {
            self.lines.push(BTreeMap::new());
            self.functions.push(Function {
                name,
                file: file.clone(),
                line: first,
                own: 0,
                with: 0,
                lines: Vec::new(),
            });
            self.functions.len() - 1
        });
        match lineless {
            Some(key) => self.lineless.insert(key, at),
            None => self.places.insert((file, line), at),
        };
        Some((at, line))
    }

    /// Adds what a stack of calls costs, the one that was running first.
    fn add<'p>(&mut self, stack: impl Iterator<Item = &'p Place>, cost: u64) {
        self.total += cost;
        let mut seen: Vec<usize> = Vec::new();
        for place in stack {
            let Some((at, line)) = self.found(place) else {
                continue;
            };
            // One that calls itself is counted once.
            if seen.contains(&at) {
                continue;
            }
            let function = &mut self.functions[at];
            if seen.is_empty() {
                function.own += cost;
            }
            function.with += cost;
            if line > 0 {
                *self.lines[at].entry(line).or_default() += cost;
            }
            seen.push(at);
        }
        if seen.is_empty() {
            self.outside += cost;
        }
    }

    /// The lines of a function that cost the most, with what is written there.
    fn worst(&self, file: &Path, lines: &BTreeMap<usize, u64>) -> Vec<Line> {
        let text = self.texts.get(file).and_then(Option::as_deref);
        let text = text.unwrap_or_default();
        let mut lines: Vec<(usize, u64)> = lines.iter().map(|(at, cost)| (*at, *cost)).collect();
        // Those that cost the same stay in the order of the file.
        lines.sort_by_key(|(_, cost)| std::cmp::Reverse(*cost));
        lines.truncate(LINES);
        let told = lines.into_iter().map(|(line, cost)| Line {
            line,
            cost,
            text: text
                .lines()
                .nth(line - 1)
                .unwrap_or_default()
                .trim()
                .to_owned(),
        });
        told.collect()
    }

    fn costs(mut self, what: What) -> Result<Costs, Problem> {
        for at in 0..self.functions.len() {
            self.functions[at].lines = self.worst(&self.functions[at].file, &self.lines[at]);
        }
        self.functions.retain(|f| f.with > 0);
        if self.functions.is_empty() {
            return Err(Problem::NothingSeen);
        }
        (self.functions).sort_by(|a, b| (b.own, b.with, &a.name).cmp(&(a.own, a.with, &b.name)));
        Ok(Costs {
            what,
            total: self.total,
            outside: self.outside,
            functions: self.functions,
        })
    }
}

/// The end of the name of a function, without what it was made for:
/// `a::b::c::<d>` gives `b::c`.
fn short(name: &str) -> &str {
    let bare = name.split(['<', '(']).next().unwrap_or(name);
    let bare = bare.trim_end_matches("::");
    if bare.is_empty() {
        return name;
    }
    let mut parts = bare.rmatch_indices("::");
    parts.next();
    parts.next().map_or(bare, |(at, _)| &bare[at + 2..])
}

#[cfg(test)]
mod tests;
