//! Work Journal: what was done each day, written down as it happens and
//! kept on this computer: the minutes spent editing each file, the saves,
//! the tasks run, the notes; with the commits of Git, a day, a week, a
//! stand-up made of them.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use vyron_core::safe_file;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A file was changed during that minute.
    Edit,
    /// A file was saved.
    Save,
    /// A task was run.
    Task,
    /// A note was written.
    Note,
}

/// One line of the journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// When: seconds since 1970.
    pub at: i64,
    /// What.
    pub kind: Kind,
    /// The project folder; empty for a file opened alone.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
    /// The file, relative to the project.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// The task run or the note.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl Event {
    /// An event now.
    pub fn now(kind: Kind, project: &str, file: &str, text: &str) -> Event {
        Event {
            at: Timestamp::now().as_second(),
            kind,
            project: project.to_owned(),
            file: file.to_owned(),
            text: text.to_owned(),
        }
    }
}

/// The journal: one file of JSON lines per month, in a folder.
#[derive(Debug, Clone)]
pub struct Journal {
    dir: PathBuf,
}

impl Journal {
    /// The journal kept in `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Journal {
        Journal { dir: dir.into() }
    }

    /// Its folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file of the month of `at`.
    fn file_of(&self, at: i64) -> PathBuf {
        let date = date_of(at, &TimeZone::UTC);
        self.dir
            .join(format!("{:04}-{:02}.jsonl", date.year(), date.month()))
    }

    /// Writes an event at the end of its month, on a line of its own even
    /// when the last one was cut.
    pub fn append(&self, event: &Event) -> std::io::Result<()> {
        let line = serde_json::to_vec(event).map_err(std::io::Error::other)?;
        safe_file::append_line(&self.file_of(event.at), &line)
    }

    /// The events from `from` to `to` (seconds since 1970), oldest first.
    /// Lines that cannot be read are skipped.
    pub fn read(&self, from: i64, to: i64) -> Vec<Event> {
        let mut files = BTreeSet::new();
        let mut month = date_of(from, &TimeZone::UTC).first_of_month();
        let last = date_of(to, &TimeZone::UTC).first_of_month();
        while month <= last {
            files.insert(self.file_of(start_of(month, &TimeZone::UTC)));
            match month.checked_add(1.month()) {
                Ok(next) => month = next,
                Err(_) => break,
            }
        }
        let mut out: Vec<Event> = files
            .iter()
            .filter_map(|f| crate::lines::read::<Event>(f).ok())
            .flatten()
            .filter_map(|line| line.says)
            .filter(|e| e.at >= from && e.at <= to)
            .collect();
        out.sort_by_key(|e| e.at);
        out
    }

    /// Forgets everything.
    pub fn forget(&self) -> std::io::Result<()> {
        match std::fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// The day of `at` (seconds since 1970) where the clock is `tz`.
pub fn date_of(at: i64, tz: &TimeZone) -> Date {
    Timestamp::from_second(at)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(tz.clone())
        .date()
}

/// When `date` begins where the clock is `tz`: seconds since 1970.
pub fn start_of(date: Date, tz: &TimeZone) -> i64 {
    date.to_zoned_datetime(tz.clone())
        .map(|z| z.timestamp().as_second())
        .unwrap_or_default()
}

/// The time of day of `at`, as `09:05`.
pub fn clock(at: i64, tz: &TimeZone) -> String {
    let z = Timestamp::from_second(at)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(tz.clone());
    format!("{:02}:{:02}", z.hour(), z.minute())
}

/// A commit, with its project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// When: seconds since 1970.
    pub at: i64,
    /// The project folder.
    pub project: String,
    /// Its short hash.
    pub hash: String,
    /// The first line of its message.
    pub subject: String,
}

/// The time given to a file in a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTime {
    /// The project folder.
    pub project: String,
    /// The file, relative to the project.
    pub file: String,
    /// The minutes during which it was changed.
    pub minutes: usize,
    /// How many times it was saved.
    pub saves: usize,
}

/// What a day held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    /// The day.
    pub date: Date,
    /// The minutes during which something was changed.
    pub minutes: usize,
    /// The first and the last thing done: seconds since 1970.
    pub span: Option<(i64, i64)>,
    /// The files changed, the longest first.
    pub files: Vec<FileTime>,
    /// The projects and their minutes, the longest first.
    pub projects: Vec<(String, usize)>,
    /// The saves.
    pub saves: usize,
    /// The tasks run: when, and which.
    pub tasks: Vec<(i64, String)>,
    /// The notes: when, and what.
    pub notes: Vec<(i64, String)>,
    /// The commits, the oldest first.
    pub commits: Vec<Commit>,
}

impl Day {
    /// An empty day.
    pub fn empty(date: Date) -> Day {
        Day {
            date,
            minutes: 0,
            span: None,
            files: Vec::new(),
            projects: Vec::new(),
            saves: 0,
            tasks: Vec::new(),
            notes: Vec::new(),
            commits: Vec::new(),
        }
    }

    /// Whether anything was done.
    pub fn is_empty(&self) -> bool {
        self.minutes == 0
            && self.saves == 0
            && self.tasks.is_empty()
            && self.notes.is_empty()
            && self.commits.is_empty()
    }

    /// The tasks, each with how many times it was run, the most first.
    pub fn task_counts(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for (_, t) in &self.tasks {
            *counts.entry(t.as_str()).or_default() += 1;
        }
        let mut out: Vec<(String, usize)> =
            counts.into_iter().map(|(t, n)| (t.to_owned(), n)).collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out
    }
}

/// The days of the events and the commits, where the clock is `tz`.
pub fn days(events: &[Event], commits: &[Commit], tz: &TimeZone) -> BTreeMap<Date, Day> {
    struct Building {
        minutes: BTreeSet<i64>,
        files: HashMap<(String, String), (BTreeSet<i64>, usize)>,
        projects: HashMap<String, BTreeSet<i64>>,
    }
    let mut out: BTreeMap<Date, Day> = BTreeMap::new();
    let mut building: HashMap<Date, Building> = HashMap::new();
    for e in events {
        let date = date_of(e.at, tz);
        let day = out.entry(date).or_insert_with(|| Day::empty(date));
        day.span = Some(match day.span {
            Some((a, b)) => (a.min(e.at), b.max(e.at)),
            None => (e.at, e.at),
        });
        let b = building.entry(date).or_insert_with(|| Building {
            minutes: BTreeSet::new(),
            files: HashMap::new(),
            projects: HashMap::new(),
        });
        let minute = e.at.div_euclid(60);
        match e.kind {
            Kind::Edit | Kind::Save => {
                b.minutes.insert(minute);
                b.projects
                    .entry(e.project.clone())
                    .or_default()
                    .insert(minute);
                let f = b
                    .files
                    .entry((e.project.clone(), e.file.clone()))
                    .or_default();
                f.0.insert(minute);
                if e.kind == Kind::Save {
                    f.1 += 1;
                    day.saves += 1;
                }
            }
            Kind::Task => day.tasks.push((e.at, e.text.clone())),
            Kind::Note => day.notes.push((e.at, e.text.clone())),
        }
    }
    for (date, b) in building {
        // Each date of `building` was made a day of `out` above.
        let Some(day) = out.get_mut(&date) else {
            continue;
        };
        day.minutes = b.minutes.len();
        day.files = b
            .files
            .into_iter()
            .filter(|((_, file), _)| !file.is_empty())
            .map(|((project, file), (minutes, saves))| FileTime {
                project,
                file,
                minutes: minutes.len(),
                saves,
            })
            .collect();
        day.files.sort_by(|a, b| {
            b.minutes
                .cmp(&a.minutes)
                .then(b.saves.cmp(&a.saves))
                .then(a.file.cmp(&b.file))
        });
        day.projects = b.projects.into_iter().map(|(p, m)| (p, m.len())).collect();
        day.projects
            .sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    }
    for c in commits {
        let date = date_of(c.at, tz);
        let day = out.entry(date).or_insert_with(|| Day::empty(date));
        day.span = Some(match day.span {
            Some((a, b)) => (a.min(c.at), b.max(c.at)),
            None => (c.at, c.at),
        });
        day.commits.push(c.clone());
    }
    for day in out.values_mut() {
        // The same commit seen from two worktrees of a repository: once.
        let mut seen = BTreeSet::new();
        day.commits.retain(|c| seen.insert(c.hash.clone()));
        day.commits.sort_by_key(|c| c.at);
    }
    out
}

/// How many days in a row, up to `today` (or up to yesterday when
/// nothing was done today yet), something was done.
pub fn streak(days: &BTreeMap<Date, Day>, today: Date) -> usize {
    let done = |d: &Date| days.get(d).is_some_and(|d| !d.is_empty());
    let mut date = today;
    if !done(&date) {
        match date.yesterday() {
            Ok(y) => date = y,
            Err(_) => return 0,
        }
    }
    let mut n = 0;
    while done(&date) {
        n += 1;
        match date.yesterday() {
            Ok(y) => date = y,
            Err(_) => break,
        }
    }
    n
}

/// The last day before `date` when something was done.
pub fn previous(days: &BTreeMap<Date, Day>, date: Date) -> Option<&Day> {
    days.range(..date)
        .rev()
        .map(|(_, d)| d)
        .find(|d| !d.is_empty())
}

/// The Monday of the week of `date`.
pub fn monday_of(date: Date) -> Date {
    let back = i64::from(date.weekday().to_monday_zero_offset());
    date.checked_sub(back.days()).unwrap_or(date)
}

/// The name of a project as shown: the last part of its folder.
pub fn project_name(project: &str) -> String {
    Path::new(project)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| project.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use std::io::Write;

    fn utc(y: i16, m: i8, d: i8, h: i8, min: i8) -> i64 {
        date(y, m, d)
            .at(h, min, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp()
            .as_second()
    }

    fn event(at: i64, kind: Kind, file: &str, text: &str) -> Event {
        Event {
            at,
            kind,
            project: "/work/shop".into(),
            file: file.into(),
            text: text.into(),
        }
    }

    #[test]
    fn keeps_events_by_month() {
        let dir = std::env::temp_dir().join(format!("vyron-journal-{}", std::process::id()));
        let journal = Journal::new(&dir);
        journal.forget().unwrap();
        let a = event(utc(2026, 11, 30, 23, 59), Kind::Edit, "src/a.rs", "");
        let b = event(utc(2026, 12, 1, 9, 0), Kind::Note, "", "Ask about the API");
        journal.append(&a).unwrap();
        journal.append(&b).unwrap();
        assert!(dir.join("2026-11.jsonl").exists() && dir.join("2026-12.jsonl").exists());
        // A broken line is skipped.
        std::fs::OpenOptions::new()
            .append(true)
            .open(dir.join("2026-12.jsonl"))
            .unwrap()
            .write_all(b"{not json\n")
            .unwrap();
        let all = journal.read(utc(2026, 11, 1, 0, 0), utc(2026, 12, 31, 0, 0));
        assert_eq!(all, [a.clone(), b.clone()]);
        assert_eq!(
            journal.read(utc(2026, 12, 1, 0, 0), utc(2026, 12, 2, 0, 0)),
            [b]
        );
        // Cut in the middle, with a byte that is no text: the month is read,
        // and what comes next too.
        let month = dir.join("2026-12.jsonl");
        let mut bytes = std::fs::read(&month).unwrap();
        bytes.extend_from_slice(b"\xff\xfe\n{\"at\":17");
        std::fs::write(&month, bytes).unwrap();
        let c = event(utc(2026, 12, 3, 9, 0), Kind::Note, "", "After the cut");
        journal.append(&c).unwrap();
        let all = journal.read(utc(2026, 11, 1, 0, 0), utc(2026, 12, 31, 0, 0));
        assert_eq!((all.len(), &all[0], &all[2]), (3, &a, &c));
        let line = std::fs::read_to_string(dir.join("2026-11.jsonl")).unwrap();
        assert!(!line.contains("text"), "empty fields are left out: {line}");
        journal.forget().unwrap();
        assert!(!dir.exists());
        journal.forget().unwrap();
    }

    #[test]
    fn makes_days_of_events_and_commits() {
        let tz = TimeZone::fixed(jiff::tz::offset(1));
        let events = [
            // Paris: 9:00 to 9:02 on the 3rd, one minute counted once.
            event(utc(2026, 12, 3, 8, 0), Kind::Edit, "src/a.rs", ""),
            event(utc(2026, 12, 3, 8, 0) + 30, Kind::Edit, "src/b.rs", ""),
            event(utc(2026, 12, 3, 8, 1), Kind::Edit, "src/a.rs", ""),
            event(utc(2026, 12, 3, 8, 2), Kind::Save, "src/a.rs", ""),
            event(utc(2026, 12, 3, 9, 0), Kind::Task, "", "cargo test"),
            event(utc(2026, 12, 3, 9, 5), Kind::Task, "", "cargo test"),
            event(utc(2026, 12, 3, 9, 6), Kind::Task, "", "cargo build"),
            // 23:30 UTC is already the 4th in Paris.
            event(utc(2026, 12, 3, 23, 30), Kind::Note, "", "Release tomorrow"),
        ];
        let commits = [Commit {
            at: utc(2026, 12, 3, 10, 0),
            project: "/work/shop".into(),
            hash: "a1b2c3d".into(),
            subject: "Fix the login".into(),
        }];
        let days = days(&events, &commits, &tz);
        let third = &days[&date(2026, 12, 3)];
        assert_eq!(third.minutes, 3);
        assert_eq!(third.saves, 1);
        assert_eq!(third.files[0].file, "src/a.rs");
        assert_eq!(third.files[0].minutes, 3);
        assert_eq!(third.files[0].saves, 1);
        assert_eq!(third.files[1].minutes, 1);
        assert_eq!(third.projects, [("/work/shop".to_owned(), 3)]);
        assert_eq!(
            third.task_counts(),
            [("cargo test".to_owned(), 2), ("cargo build".to_owned(), 1)]
        );
        assert_eq!(third.commits[0].subject, "Fix the login");
        assert_eq!(clock(third.span.unwrap().0, &tz), "09:00");
        assert_eq!(clock(third.span.unwrap().1, &tz), "11:00");
        let fourth = &days[&date(2026, 12, 4)];
        assert_eq!(fourth.notes[0].1, "Release tomorrow");
        assert_eq!(fourth.minutes, 0);
        // In a row: the 3rd and the 4th.
        assert_eq!(streak(&days, date(2026, 12, 4)), 2);
        assert_eq!(streak(&days, date(2026, 12, 5)), 2);
        assert_eq!(streak(&days, date(2026, 12, 6)), 0);
        assert_eq!(
            previous(&days, date(2026, 12, 4)).unwrap().date,
            date(2026, 12, 3)
        );
        assert!(previous(&days, date(2026, 12, 3)).is_none());
        assert_eq!(monday_of(date(2026, 12, 6)), date(2026, 11, 30));
        assert_eq!(monday_of(date(2026, 11, 30)), date(2026, 11, 30));
        assert_eq!(start_of(date(2026, 12, 4), &tz), utc(2026, 12, 3, 23, 0));
        assert_eq!(project_name("/work/shop"), "shop");
    }
}
