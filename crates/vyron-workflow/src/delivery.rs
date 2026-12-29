//! What was put where: the deliveries of a project, kept on this computer.
//!
//! A workflow that says its [`Target`](crate::Target) puts the project
//! somewhere others see it. What went there, from which commit and how it
//! ended is written before its first step and after its last one: a VYRON
//! that is killed half-way leaves a delivery without an end, never one that
//! looks done.

use crate::file::Target;
use crate::history::now;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::safe_file::{self, Held};
use vyron_git::Repo;
use vyron_platform_core::TaskId;

/// The format of the file.
const VERSION: u32 = 1;
/// The name of the file, beside the runs of the project.
const NAME: &str = "deliveries.json";
/// The most deliveries kept for a project: the oldest are forgotten.
const MOST: usize = 500;
/// How long another window that writes is waited for.
const WAIT: Duration = Duration::from_secs(5);

/// What of the project goes: its commit, and what is in no commit.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Source {
    /// The commit checked out; none without Git.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The first line of its message.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    /// The last tag on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// How many files are not as in this commit.
    #[serde(default)]
    pub apart: usize,
}

impl Source {
    /// The project as it is now.
    pub fn of(root: &Path) -> Source {
        let Some(repo) = Repo::discover(root) else {
            return Source::default();
        };
        let Some(commit) = repo.head() else {
            return Source::default();
        };
        let line = |args: &[&str]| {
            let said = repo.output(args).unwrap_or_default();
            let said = String::from_utf8_lossy(&said).into_owned();
            said.lines().next().map(|line| line.trim().to_owned())
        };
        let version = line(&["tag", "--sort=-creatordate", "--points-at", &commit]);
        Source {
            subject: line(&["log", "-1", "--format=%s", &commit]).unwrap_or_default(),
            version: version.filter(|tag| !tag.is_empty()),
            apart: repo.status().map_or(0, |status| status.files.len()),
            commit: Some(commit),
        }
    }

    /// The first letters of its commit, as Git shows them.
    pub fn short(&self) -> Option<&str> {
        let commit = self.commit.as_deref()?;
        Some(commit.get(..8).unwrap_or(commit))
    }

    /// What the steps are told of it, and of where it goes, in variables that
    /// are always there: empty when it is not known.
    pub fn told(&self, target: &Target) -> Vec<(String, String)> {
        let of = |text: &Option<String>| text.clone().unwrap_or_default();
        [
            ("VYRON_TARGET", target.name.clone()),
            ("VYRON_COMMIT", of(&self.commit)),
            ("VYRON_VERSION", of(&self.version)),
        ]
        .map(|(name, value)| (name.to_owned(), value))
        .into()
    }
}

/// How a delivery stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    /// All its steps passed.
    Done,
    /// A step failed.
    Failed,
    /// The person stopped it.
    Stopped,
    /// It goes on, in this window or in another one.
    #[serde(skip)]
    Goes,
    /// VYRON was closed meanwhile: nobody knows what is there.
    #[serde(skip)]
    Cut,
}

/// A delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    /// What names it.
    pub id: String,
    /// The name of its target.
    pub target: String,
    /// What was to go there.
    pub source: Source,
    /// Whether it went back to what had been there.
    pub back: bool,
    /// When it started, in milliseconds since 1970.
    pub at: i64,
    /// How long it took, once it is over.
    pub took: Option<Duration>,
    /// How it stands.
    pub ended: Ended,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    version: u32,
    /// The last one at the end.
    deliveries: Vec<One>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct One {
    id: String,
    target: String,
    source: Source,
    #[serde(default)]
    back: bool,
    at: i64,
    /// When it ended, and how; none until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    over: Option<End>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct End {
    at: i64,
    how: Ended,
}

/// The deliveries of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deliveries(PathBuf);

/// A delivery that goes on. While it is held, no other window delivers to the
/// same target.
#[derive(Debug)]
pub struct Open {
    all: Deliveries,
    id: String,
    _held: Held,
}

impl Deliveries {
    /// Those kept in the folder of the runs of a project, that need not be
    /// there.
    pub fn new(folder: PathBuf) -> Deliveries {
        Deliveries(folder)
    }

    fn file(&self) -> PathBuf {
        self.0.join(NAME)
    }

    /// What says that something goes on to this target. By numbers: its name
    /// is what the person wants.
    fn way(&self, target: &str) -> PathBuf {
        let name: String = target.bytes().map(|b| format!("{b:02x}")).collect();
        self.0.join(format!("to-{name}"))
    }

    fn read(&self) -> io::Result<Kept> {
        let bytes = match std::fs::read(self.file()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Kept::default()),
            Err(e) => return Err(e),
        };
        let there = serde_json::from_slice(&bytes).unwrap_or_default();
        if safe_file::is_newer(&there, VERSION) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// All of them, the last first; an error when they cannot be read, which
    /// is not the same as none.
    pub fn all(&self) -> io::Result<Vec<Delivery>> {
        let kept = self.read()?.deliveries;
        let mut all: Vec<Delivery> = kept.into_iter().rev().map(Delivery::from).collect();
        // Only the last one to a target can go on.
        for at in 0..all.len() {
            let target = &all[at].target;
            let last = !all[..at].iter().any(|one| one.target == *target);
            if all[at].ended == Ended::Cut && last && self.goes(target) {
                all[at].ended = Ended::Goes;
            }
        }
        Ok(all)
    }

    /// Whether a VYRON delivers to this target now.
    fn goes(&self, target: &str) -> bool {
        let way = self.way(target);
        way.with_extension("lock").exists()
            && Held::lock(&way, Duration::ZERO)
                .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
    }

    /// Notes that this goes to a target now. An error of the kind
    /// `WouldBlock` when another window delivers there.
    pub fn start(&self, target: &Target, source: &Source, back: bool) -> io::Result<Open> {
        let held = Held::lock(&self.way(&target.name), Duration::ZERO)?;
        let id = TaskId::random()?.to_string();
        let one = One {
            id: id.clone(),
            target: target.name.clone(),
            source: source.clone(),
            back,
            at: now(),
            over: None,
        };
        self.change(|all| all.push(one))?;
        Ok(Open {
            all: self.clone(),
            id,
            _held: held,
        })
    }

    /// Forgets all of them, but those that go on.
    pub fn erase(&self) -> io::Result<()> {
        let goes: Vec<String> = self.all()?.into_iter().filter_map(Delivery::goes).collect();
        self.change(|all| all.retain(|one| goes.contains(&one.id)))
    }

    fn change(&self, change: impl FnOnce(&mut Vec<One>)) -> io::Result<()> {
        let file = self.file();
        let _held = Held::lock(&file, WAIT)?;
        let mut kept = self.read()?;
        change(&mut kept.deliveries);
        let old = kept.deliveries.len().saturating_sub(MOST);
        kept.deliveries.drain(..old);
        kept.version = VERSION;
        let how = safe_file::How {
            private: true,
            previous: false,
        };
        safe_file::write(&file, &serde_json::to_vec_pretty(&kept)?, how, |_| false)
    }
}

impl Open {
    /// Notes how it ended.
    pub fn over(self, how: Ended) -> io::Result<()> {
        let end = End { at: now(), how };
        self.all.change(|all| {
            if let Some(one) = all.iter_mut().find(|one| one.id == self.id) {
                one.over = Some(end);
            }
        })
    }
}

impl From<One> for Delivery {
    fn from(one: One) -> Delivery {
        let took = |end: &End| u64::try_from(end.at - one.at).unwrap_or_default();
        Delivery {
            took: one.over.as_ref().map(took).map(Duration::from_millis),
            ended: one.over.map_or(Ended::Cut, |end| end.how),
            id: one.id,
            target: one.target,
            source: one.source,
            back: one.back,
            at: one.at,
        }
    }
}

impl Delivery {
    fn goes(self) -> Option<String> {
        (self.ended == Ended::Goes).then_some(self.id)
    }
}

/// What a target holds, as far as this computer knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct There<'a> {
    /// The last delivery that went to its end.
    pub done: Option<&'a Delivery>,
    /// One after it that did not: what is there now is not sure.
    pub doubt: Option<&'a Delivery>,
}

impl<'a> There<'a> {
    /// What this target holds, by the deliveries, the last first.
    pub fn of(all: &'a [Delivery], target: &str) -> There<'a> {
        let its = || all.iter().filter(|one| one.target == target);
        let done = its().find(|one| one.ended == Ended::Done);
        let last = its().next().filter(|one| one.ended != Ended::Done);
        There { done, doubt: last }
    }
}
