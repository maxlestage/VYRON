//! The builds of a project, whatever its languages: what each one said is
//! wrong and where, how long it took, and what changed since the one before
//! (Build Center). They are kept from one session to the next.

use crate::lines::{self, Line};
use crate::observatory::shown;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_core::process::{self, Ended, Order, Outputs, Room, Step};
use vyron_filesystem::projects::Project;
use vyron_platform_core::TaskId;
use vyron_security::veil::Known;

mod read;
#[cfg(test)]
mod tests;

pub use read::Reader;

/// The most builds kept.
pub const MOST_BUILDS: usize = 60;

/// How much a problem weighs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Weight {
    /// The build cannot end well with it.
    Error,
    /// The build ends all the same.
    Warning,
}

/// Something a build said is wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// How much it weighs.
    pub weight: Weight,
    /// Its name for the tool: `E0308`, `TS2322`. Empty when it has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// What is wrong, as the tool says it.
    pub message: String,
    /// Its file, from the root of the project with `/`, or as the tool wrote
    /// it when it is not one of the project. Empty when it said none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// Its line, from 1; 0 when the tool said none.
    #[serde(default)]
    pub line: usize,
    /// Its column, from 1; 0 when the tool said none.
    #[serde(default)]
    pub column: usize,
}

impl Problem {
    /// What makes it the same from one build to the next: its line moves when
    /// what is above it changes.
    fn key(&self) -> (Weight, &str, &str, &str) {
        (self.weight, &self.code, &self.message, &self.file)
    }

    /// Its file on the disk, when it is one of the project.
    pub fn path(&self, root: &Path) -> Option<PathBuf> {
        let file = Path::new(&self.file);
        let names = |part| matches!(part, std::path::Component::Normal(_));
        let inside = !self.file.is_empty() && self.line > 0 && file.components().all(names);
        let path = root.join(file);
        (inside && path.is_file()).then_some(path)
    }
}

/// A build that is over.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Build {
    /// When it ended, in seconds since 1970.
    pub at: i64,
    /// What was built, as it is shown: `cargo: build`.
    pub title: String,
    /// What ran.
    pub command: String,
    /// How long it took, in milliseconds.
    pub took: u64,
    /// Its exit code; none when a signal ended it.
    pub exit: Option<i32>,
    /// What it said is wrong, in its order, errors first.
    #[serde(default)]
    pub problems: Vec<Problem>,
    /// How many more it said, that are not kept.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: usize,
    /// Its last lines, when it failed and said nothing that has a place.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tail: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Build {
    /// Whether it ended well.
    pub fn ok(&self) -> bool {
        self.exit == Some(0)
    }

    /// How many problems of this weight are kept.
    pub fn count(&self, weight: Weight) -> usize {
        self.problems.iter().filter(|p| p.weight == weight).count()
    }

    /// Without its secrets: a tool may print the key it was given.
    fn masked(mut self) -> Build {
        let build = &mut self;
        let mut known = Known::default();
        let mut hide = |text: &mut String| {
            if !text.is_empty() {
                *text = known.hide(text, 0..text.len());
            }
        };
        hide(&mut build.title);
        hide(&mut build.command);
        hide(&mut build.tail);
        for problem in &mut build.problems {
            hide(&mut problem.message);
        }
        self
    }
}

/// What is built: how it is shown, the line that does it from the root of the
/// project, and the folders it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// `cargo: build`.
    pub title: String,
    /// `cargo build`, or `cd api && cargo build`.
    pub command: String,
    /// The project.
    pub root: PathBuf,
    /// The folder of the project inside it that is built, or its root.
    pub folder: PathBuf,
}

impl Asked {
    /// The build whose whole output is `text`, that ran elsewhere.
    pub fn read(&self, text: &str, exit: Option<i32>, took: Duration) -> Build {
        let mut reader = Reader::default();
        text.lines().for_each(|line| reader.line(line));
        self.over(reader, exit, took)
    }

    fn over(&self, reader: Reader, exit: Option<i32>, took: Duration) -> Build {
        let (problems, more, tail) = reader.finish(&self.folder, &self.root, exit == Some(0));
        Build {
            at: jiff::Timestamp::now().as_second(),
            title: self.title.clone(),
            command: self.command.clone(),
            took: took.as_millis().try_into().unwrap_or(u64::MAX),
            exit,
            problems,
            more,
            tail,
        }
        .masked()
    }
}

/// Builds what is `asked` on the thread that calls, on this computer or in a
/// `room`; `may` is asked once more
/// just before it starts. `say` is given each line, and how many errors there
/// are until then. None when it was stopped; an error when nothing ran, and
/// why.
pub fn build(
    asked: &Asked,
    room: Option<Arc<dyn Room>>,
    may: &dyn Fn() -> bool,
    stop: &AtomicBool,
    say: &mut dyn FnMut(String, usize),
) -> Result<Option<Build>, String> {
    let order = Order {
        id: TaskId::random().map_err(|e| e.to_string())?,
        command: asked.command.clone(),
        through: Vec::new(),
        folder: asked.root.clone(),
        room,
        limit: None,
        env: Vec::new(),
        // In their order: some say what is wrong on one, where on the
        // other.
        outputs: Outputs::Together,
        may,
    };
    let mut reader = Reader::default();
    let done = process::run(order, stop, &mut |step| {
        if let Step::Line(line) = step {
            let line = shown(&String::from_utf8_lossy(line));
            reader.line(&line);
            say(line, reader.errors());
        }
    });
    let exit = match done.ended() {
        Ended::NotStarted(why) => return Err(why.clone()),
        Ended::Stopped | Ended::TimedOut => return Ok(None),
        Ended::Succeeded => Some(0),
        Ended::Failed(code) => *code,
        Ended::Lost => None,
    };
    Ok(Some(asked.over(reader, exit, done.took())))
}

/// What changed from a build to the next one of the same task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    /// How long the one before took, in milliseconds.
    pub took: u64,
    /// Whether the one before ended well.
    pub was_ok: bool,
    /// The problems that were not there, by their place in the build.
    pub new: Vec<usize>,
    /// How many errors are no longer said.
    pub gone: usize,
}

/// What changed in the build `at` since the one before it that ran the same
/// task; none when it is the first.
pub fn change(builds: &[Build], at: usize) -> Option<Change> {
    let now = builds.get(at)?;
    let before = builds[..at].iter().rfind(|b| b.title == now.title)?;
    let mut left: HashMap<_, usize> = HashMap::new();
    for problem in &before.problems {
        *left.entry(problem.key()).or_default() += 1;
    }
    let mut new = Vec::new();
    for (i, problem) in now.problems.iter().enumerate() {
        match left.get_mut(&problem.key()) {
            Some(n) if *n > 0 => *n -= 1,
            _ => new.push(i),
        }
    }
    let errors = left.iter().filter(|(key, _)| key.0 == Weight::Error);
    Some(Change {
        took: before.took,
        was_ok: before.ok(),
        new,
        gone: errors.map(|(_, n)| n).sum(),
    })
}

/// The builds kept for a project, one per line of a file.
#[derive(Debug, Clone)]
pub struct History {
    file: PathBuf,
}

impl History {
    /// The history of a project, in a folder of VYRON.
    pub fn of(dir: &Path, project: &Project) -> History {
        History {
            file: project.file(dir, ".jsonl"),
        }
    }

    /// The builds, oldest first. An error when the file cannot be read: it is
    /// then never written over.
    pub fn read(&self) -> io::Result<Vec<Build>> {
        let lines = lines::read(&self.file)?;
        Ok(lines.into_iter().filter_map(|line| line.says).collect())
    }

    /// Adds a build, and forgets the oldest beyond
    /// [`MOST_BUILDS`]. A line of a newer VYRON stays.
    pub fn add(&self, build: &Build) -> io::Result<()> {
        let mut builds = lines::read::<Build>(&self.file)?;
        builds.push(Line::new(build.clone())?);
        lines::write(&self.file, &builds, MOST_BUILDS)
    }

    /// Forgets every build.
    pub fn clear(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}
