//! What the commands of a project took, kept from one session to the next
//! with the state the code was in, and what became slower from one state to
//! another (Performance Observatory). The ordinary noise of a computer, that
//! never takes twice the same time, is no change.

use crate::lines::{self, Line};
use crate::observatory::Summary;
use crate::test_radar;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use vyron_filesystem::projects::Project;
use vyron_security::veil::Known;

/// The most runs kept of a project.
pub const MOST_RUNS: usize = 1000;

/// How many runs of a state are needed to compare it with another: with them,
/// a command slowed down by a fifth is found nine times in ten.
pub const NEEDED: usize = 7;

/// The most runs of a state that are looked at, the last ones.
const LOOKED_AT: usize = 10;

/// What is told from chance is less often than this the work of chance. A
/// change must also be worth a word, which makes it far rarer.
const CHANCE: f64 = 0.025;

/// What is smaller, in hundredths, is told by nobody: another day, another
/// program that runs, are enough for it.
const LEAST_PART: u64 = 10;

/// Nor is this, in microseconds.
const LEAST_TIME: u64 = 5_000;

/// Nor this, in bytes.
const LEAST_MEMORY: u64 = 1 << 20;

/// What a run that ended well took.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    /// When it ended, in seconds since 1970.
    pub at: i64,
    /// What ran, without its secrets.
    pub command: String,
    /// The state of the code, as [`test_radar::code_state`] tells it. Empty
    /// when it cannot be told: such a run is compared with none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub state: String,
    /// How long it took, in microseconds.
    pub time: u64,
    /// The most memory it held, in bytes; 0 when it was too short to be seen.
    #[serde(default)]
    pub memory: u64,
    /// The person said that how it is now is meant: what was before its state
    /// is no longer compared.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub meant: bool,
    /// Whether it ran in the container of the project: its tools are others,
    /// and nothing there is compared with what ran on this computer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub contained: bool,
}

/// A command as it is kept: it may hold a key.
pub fn named(command: &str) -> String {
    Known::default().hide(command, 0..command.len())
}

impl Taken {
    /// What a run took, that ends now.
    pub fn new(command: &str, state: Option<String>, summary: &Summary) -> Taken {
        Taken {
            at: jiff::Timestamp::now().as_second(),
            command: named(command),
            state: state.unwrap_or_default(),
            time: summary.wall.as_micros().try_into().unwrap_or(u64::MAX),
            memory: summary.peak_memory,
            meant: false,
            contained: false,
        }
    }
}

/// The state of the code in `root`; none when Git cannot tell it.
pub fn state(root: &Path) -> Option<String> {
    test_radar::code_state(root)
}

/// Whether nobody changed the code from a state to another: what a command
/// makes, that Git does not ignore, is no change of the code.
pub fn same_code(before: &str, now: &str) -> bool {
    before.split(':').take(2).eq(now.split(':').take(2))
}

/// A state of the code, and what a command took in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// The state, as [`Taken::state`].
    pub state: String,
    /// When it last ran in it, in seconds since 1970.
    pub at: i64,
    /// How many times it ran in it.
    pub runs: usize,
    /// The times of the runs that count, in microseconds, the shortest first.
    pub times: Vec<u64>,
    /// The memory of those that were seen, in bytes, the least first.
    pub memory: Vec<u64>,
}

impl State {
    /// Its commit, as short as Git shows it.
    pub fn commit(&self) -> &str {
        let commit = self.state.split(':').next().unwrap_or_default();
        commit.get(..7).unwrap_or(commit)
    }

    /// Whether it had changes that no commit holds.
    pub fn changed(&self) -> bool {
        let mut parts = self.state.split(':').skip(1);
        let none = format!("{:016x}", test_radar::fnv(&[]));
        parts.next().is_some_and(|diff| diff != none) || parts.next().is_some()
    }

    /// Whether it ran enough to be compared.
    pub fn enough(&self) -> bool {
        self.times.len() >= NEEDED
    }

    /// The runs still to be made before it can be: the first one, that may
    /// compile or fill the caches, does not count.
    pub fn missing(&self) -> usize {
        let first = usize::from(self.runs == 0);
        NEEDED.saturating_sub(self.times.len()) + first
    }
}

/// The one in the middle, of what is sorted.
pub fn middle(sorted: &[u64]) -> Option<u64> {
    sorted.get(sorted.len() / 2).copied()
}

/// The states a command ran in, the one it last ran in last. Those before the
/// one the person said is meant are left out, and so are the runs whose state
/// is not known.
pub fn states(all: &[Taken], command: &str) -> Vec<State> {
    let command = named(command);
    let mut by_state: Vec<(Vec<&Taken>, bool)> = Vec::new();
    for run in all.iter().filter(|r| r.command == command) {
        if run.state.is_empty() {
            continue;
        }
        let at = by_state
            .iter()
            .position(|(runs, _)| runs[0].state == run.state);
        let (mut runs, meant) = at.map(|at| by_state.remove(at)).unwrap_or_default();
        runs.push(run);
        by_state.push((runs, meant || run.meant));
    }
    let from = by_state.iter().rposition(|(_, meant)| *meant);
    let kept = by_state.into_iter().skip(from.unwrap_or(0));
    kept.map(|(runs, _)| {
        let counted = &runs[1..];
        let counted = &counted[counted.len().saturating_sub(LOOKED_AT)..];
        let sorted = |value: fn(&Taken) -> u64| {
            let values = counted.iter().map(|r| value(r)).filter(|v| *v > 0);
            let mut values: Vec<u64> = values.collect();
            values.sort_unstable();
            values
        };
        State {
            state: runs[0].state.clone(),
            at: runs.last().map_or(0, |r| r.at),
            runs: runs.len(),
            times: sorted(|r| r.time.max(1)),
            memory: sorted(|r| r.memory),
        }
    })
    .collect()
}

/// The last run of a command.
pub fn last_of<'a>(all: &'a mut [Taken], command: &str) -> Option<&'a mut Taken> {
    let command = named(command);
    all.iter_mut().rev().find(|run| run.command == command)
}

/// What is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// How long it takes.
    Time,
    /// The most memory it holds.
    Memory,
}

impl What {
    fn of(self, state: &State) -> &[u64] {
        match self {
            What::Time => &state.times,
            What::Memory => &state.memory,
        }
    }

    /// The least change worth a word.
    fn least(self) -> u64 {
        match self {
            What::Time => LEAST_TIME,
            What::Memory => LEAST_MEMORY,
        }
    }
}

/// What a command takes that it did not take before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Which figure.
    pub what: What,
    /// The state it is compared with, by its place among the states.
    pub since: usize,
    /// The one in the middle, then.
    pub before: u64,
    /// And now.
    pub now: u64,
}

impl Change {
    /// By how much, in hundredths of what it was.
    pub fn part(&self) -> i64 {
        let (before, now) = (self.before.max(1) as f64, self.now as f64);
        ((now - before) / before * 100.0).round() as i64
    }

    /// Whether it takes more.
    pub fn is_worse(&self) -> bool {
        self.now > self.before
    }
}

/// What is known of the last state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compared {
    /// It did not run enough: so many runs are missing.
    TooFew(usize),
    /// No other state ran enough.
    Alone,
    /// Compared with the state at this place, nothing changed that can be
    /// told from chance.
    Alike(usize),
    /// What changed, the worst first.
    Changed(Vec<Change>),
}

/// Compares the last state with the one before it and, when it takes no more
/// than that one, with the best of all: what grows a little each time is seen
/// too. None when there is no state.
pub fn compare(states: &[State]) -> Option<Compared> {
    let (now, before) = states.split_last()?;
    if !now.enough() {
        return Some(Compared::TooFew(now.missing()));
    }
    let Some(last) = before.iter().rposition(State::enough) else {
        return Some(Compared::Alone);
    };
    let found = [What::Time, What::Memory].into_iter().filter_map(|what| {
        let from = |since: usize| changed(what, since, &before[since], now);
        let since_last = from(last);
        if since_last.as_ref().is_some_and(Change::is_worse) {
            return since_last;
        }
        let enough = before.iter().enumerate().filter(|(_, s)| s.enough());
        let best = enough.min_by_key(|(_, s)| middle(what.of(s)).unwrap_or(u64::MAX));
        let since_best = best.and_then(|(at, _)| from(at));
        since_best.filter(Change::is_worse).or(since_last)
    });
    let mut found: Vec<Change> = found.collect();
    found.sort_by_key(|change| std::cmp::Reverse(change.part()));
    Some(match found.is_empty() {
        true => Compared::Alike(last),
        false => Compared::Changed(found),
    })
}

/// What changed of a figure, when it is neither chance nor next to nothing.
fn changed(what: What, since: usize, before: &State, now: &State) -> Option<Change> {
    let (a, b) = (what.of(before), what.of(now));
    if a.len() < NEEDED || b.len() < NEEDED {
        return None;
    }
    let change = Change {
        what,
        since,
        before: middle(a)?,
        now: middle(b)?,
    };
    let gap = change.now.abs_diff(change.before);
    let small = gap < what.least() || gap * 100 < change.before * LEAST_PART;
    let sure = match change.is_worse() {
        true => above(a, b),
        false => above(b, a),
    };
    (!small && sure).then_some(change)
}

/// Whether the values of `high` are above those of `low` more than chance
/// does (the test of Mann and Whitney): it says nothing of how they are
/// spread, and one run that lasted is not enough.
fn above(low: &[u64], high: &[u64]) -> bool {
    let pairs = high.iter().flat_map(|h| low.iter().map(move |l| (h, l)));
    // Two that are equal are half a pair each way.
    let halves: usize = pairs
        .map(|(h, l)| 1 + usize::from(h > l) - usize::from(h < l))
        .sum();
    let ways = ways(low.len(), high.len());
    let as_much: f64 = ways[halves / 2..].iter().sum();
    as_much <= CHANCE * ways.iter().sum::<f64>()
}

/// In how many orders `n` values and `m` others can be, by how many pairs
/// have the second above the first.
fn ways(n: usize, m: usize) -> Vec<f64> {
    // Of each number of the first ones, with the second ones so far.
    let mut rows: Vec<Vec<f64>> = (0..=n).map(|_| vec![1.0]).collect();
    for second in 1..=m {
        for first in 1..=n {
            // The highest is one of the second: it is above all the first.
            // Or it is one of the first, above nothing that counts.
            let mut row = vec![0.0; first * second + 1];
            for (pairs, ways) in rows[first].iter().enumerate() {
                row[pairs + first] += ways;
            }
            for (pairs, ways) in rows[first - 1].iter().enumerate() {
                row[pairs] += ways;
            }
            rows[first] = row;
        }
    }
    rows.swap_remove(n)
}

/// The runs kept for a project, one per line of a file.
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

    /// The runs, oldest first. An error when the file cannot be read: it is
    /// then never written over.
    pub fn read(&self) -> io::Result<Vec<Taken>> {
        let lines = lines::read(&self.file)?;
        Ok(lines.into_iter().filter_map(|line| line.says).collect())
    }

    /// Adds a run, and forgets the oldest beyond [`MOST_RUNS`]. A line of a
    /// newer VYRON stays.
    pub fn add(&self, run: Taken) -> io::Result<()> {
        self.write(|runs| {
            runs.push(Line::new(run)?);
            Ok(())
        })
    }

    /// How a command is now is meant: what it took before the last state it
    /// ran in is no longer compared, where it ran: in the container or not.
    pub fn meant(&self, command: &str, contained: bool) -> io::Result<()> {
        let command = named(command);
        let same = |r: &Taken| r.command == command && r.contained == contained;
        self.write(|runs| {
            let of = |line: &Line<Taken>| line.says.clone().filter(same);
            if let Some((line, run)) = runs.iter_mut().rev().find_map(|l| of(l).map(|r| (l, r))) {
                *line = Line::new(Taken { meant: true, ..run })?;
            }
            Ok(())
        })
    }

    fn write(
        &self,
        change: impl FnOnce(&mut Vec<Line<Taken>>) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut runs = lines::read(&self.file)?;
        change(&mut runs)?;
        lines::write(&self.file, &runs, MOST_RUNS)
    }

    /// Forgets every run.
    pub fn clear(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// What the commits these states were in say they do, by their short name.
pub fn subjects(root: &Path, all: &[Taken]) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let Some(repo) = vyron_git::Repo::discover(root) else {
        return found;
    };
    for commit in repo.log_since(None, LOOKED_FOR) {
        let known = |r: &&Taken| !r.state.is_empty() && commit.hash.starts_with(state_commit(r));
        if let Some(run) = all.iter().find(known) {
            let short = state_commit(run);
            let short = short.get(..7).unwrap_or(short).to_owned();
            found.insert(short, commit.subject.clone());
        }
    }
    found
}

/// The last commits whose words are read.
const LOOKED_FOR: usize = 500;

fn state_commit(run: &Taken) -> &str {
    run.state.split(':').next().unwrap_or_default()
}

#[cfg(test)]
mod tests;
