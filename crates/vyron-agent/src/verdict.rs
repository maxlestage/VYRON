//! What is proved of a mission once it ended, and what is not. The agent
//! says that its work is done; VYRON says what it saw by itself: the tests
//! it ran, the secrets the changes add, the files that matter most, and
//! what nobody checked.

use crate::proof;
use crate::tools::{Change, Proposed};
use std::collections::BTreeMap;
use std::path::Path;
use vyron_security::secrets::{Secret, is_test_path};
use vyron_understand::change::{Sides, secrets_added};
use vyron_understand::radar::LARGEST;
use vyron_understand::test_radar::{Outcome, Run};

/// What the tests prove of the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// Tests ran after the last change, and all of them pass.
    Passed,
    /// Tests ran after the last change, and some fail.
    Failing,
    /// Tests were started after the last change, and did not get to their
    /// end: they do not build, they were cut, their runner broke.
    Broken,
    /// Tests ran, then files changed: all of them, or some that failed and
    /// did not run again.
    Older,
    /// Files changed, and VYRON saw no test run.
    Missing,
    /// No file changed and no test ran: there is nothing to prove.
    Nothing,
}

impl Proof {
    /// Whether the mission may say that it succeeded: `None` when it changed
    /// nothing.
    pub fn holds(self) -> Option<bool> {
        match self {
            Proof::Passed => Some(true),
            Proof::Nothing => None,
            _ => Some(false),
        }
    }
}

/// Why a file is to be looked at first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitive {
    /// It is [private](crate::is_private): keys, passwords.
    Private,
    /// The project [runs it](crate::runs_code) when it is built or tested.
    Runs,
}

/// What nobody checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unchecked {
    /// The changes are only proposed: no test could run with them.
    NotWritten,
    /// Scripts were read by their shell; no test tried what they do.
    OnlyRead,
    /// These commands of tests did not run again after the last change.
    NotAgain(Vec<String>),
    /// Some tests were skipped: how many.
    Skipped(usize),
    /// These tests ran at first, and are not there any more.
    TestsGone(Vec<String>),
    /// The mission changed these files of tests: what proves it is its own.
    TestsChanged(Vec<String>),
    /// Commands ran after the last tests: how many. They may have changed
    /// something.
    CommandsAfter(usize),
    /// Commands ran in the project itself: how many. What they changed there
    /// is not among the changes shown.
    ByCommands(usize),
    /// No secret could be looked for in these files.
    NotRead(Vec<String>),
}

/// What VYRON says of a mission that ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// What the tests prove.
    pub proof: Proof,
    /// How many files a secret was looked for in.
    pub looked: usize,
    /// The secrets the changes add, their value masked; not those of tests.
    pub secrets: Vec<Secret>,
    /// The files changed that are to be looked at first.
    pub sensitive: Vec<(String, Sensitive)>,
    /// What nobody checked.
    pub unchecked: Vec<Unchecked>,
}

impl Verdict {
    /// Whether there is something to say: not for a mere answer.
    pub fn is_worth_saying(&self) -> bool {
        self.proof != Proof::Nothing || !self.unchecked.is_empty()
    }
}

/// How the last run of a command of tests ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ran {
    Passed,
    Failing,
    Broken,
    /// It ran no test.
    Nothing,
    /// It only read scripts.
    OnlyRead,
}

impl Ran {
    fn of(run: &Run) -> Ran {
        if run.count(Outcome::Failed) > 0 {
            return Ran::Failing;
        }
        if run.stopped || proof::broke(run) {
            return Ran::Broken;
        }
        // One skipped proves nothing.
        let tests = proof::shell::tests_of(run);
        if tests.is_some_and(|t| t.count(Outcome::Passed) > 0) {
            Ran::Passed
        } else if proof::shell::is_checked(run) {
            Ran::OnlyRead
        } else {
            Ran::Nothing
        }
    }
}

/// A command of tests, as VYRON saw it run.
#[derive(Debug, Clone)]
struct Seen {
    last: Ran,
    /// A file changed since.
    older: bool,
    /// The tests of its first run: what tells each one, and its name.
    first: BTreeMap<String, String>,
    /// Those of them its last run does not have.
    gone: Vec<String>,
    skipped: usize,
}

/// What VYRON saw of a mission while it worked.
#[derive(Debug, Clone, Default)]
pub(crate) struct Witness {
    tests: BTreeMap<String, Seen>,
    /// The commands that ran, but for the tests.
    commands: usize,
    /// Those since the last tests.
    after: usize,
}

impl Witness {
    /// A file changed.
    pub(crate) fn changed(&mut self) {
        self.tests.values_mut().for_each(|seen| seen.older = true);
    }

    /// A command ran, and it was no test.
    pub(crate) fn ran(&mut self) {
        self.commands += 1;
        self.after += 1;
    }

    /// Tests ran.
    pub(crate) fn tested(&mut self, run: &Run) {
        self.after = 0;
        let tests = run.results.iter().map(|r| (r.key(), r.name.clone()));
        let now: BTreeMap<String, String> = tests.collect();
        let first = match self.tests.remove(&run.command) {
            Some(seen) if !seen.first.is_empty() => seen.first,
            _ => now.clone(),
        };
        let gone = first.iter().filter(|(key, _)| !now.contains_key(*key));
        let seen = Seen {
            last: Ran::of(run),
            older: false,
            gone: gone.map(|(_, name)| name.clone()).collect(),
            first,
            skipped: run.count(Outcome::Skipped),
        };
        self.tests.insert(run.command.clone(), seen);
    }

    /// What the tests prove, `changed` saying whether a file did.
    fn proof(&self, changed: bool) -> Proof {
        let last = |ran: Ran| self.tests.values().any(|s| !s.older && s.last == ran);
        let told = |ran: Ran| !matches!(ran, Ran::Nothing | Ran::OnlyRead);
        // What failed and was not tried again is not proved by another test.
        let left = || {
            self.tests
                .values()
                .any(|s| s.older && s.last == Ran::Failing)
        };
        if last(Ran::Failing) {
            Proof::Failing
        } else if last(Ran::Broken) {
            Proof::Broken
        } else if last(Ran::Passed) && !left() {
            Proof::Passed
        } else if self.tests.values().any(|s| told(s.last)) {
            Proof::Older
        } else if changed {
            Proof::Missing
        } else {
            Proof::Nothing
        }
    }

    /// What the tests leave aside.
    fn aside(&self, proof: Proof, changes: &[Change]) -> Vec<Unchecked> {
        let mut out = Vec::new();
        let fresh = || self.tests.values().filter(|s| !s.older);
        if proof == Proof::Missing && fresh().any(|s| s.last == Ran::OnlyRead) {
            out.push(Unchecked::OnlyRead);
        }
        if !matches!(proof, Proof::Passed | Proof::Older) {
            return out;
        }
        let older = self.tests.iter().filter(|(_, seen)| seen.older);
        let older: Vec<_> = older.map(|(command, _)| command.clone()).collect();
        if !older.is_empty() {
            out.push(Unchecked::NotAgain(older));
        }
        if proof == Proof::Older {
            return out;
        }
        let skipped = fresh().map(|s| s.skipped).sum();
        if skipped > 0 {
            out.push(Unchecked::Skipped(skipped));
        }
        let gone: Vec<_> = fresh().flat_map(|s| s.gone.clone()).collect();
        if !gone.is_empty() {
            out.push(Unchecked::TestsGone(gone));
        }
        let tests = changes.iter().map(|c| &c.path);
        let tests: Vec<_> = tests
            .filter(|path| is_test_path(Path::new(path)))
            .cloned()
            .collect();
        if !tests.is_empty() {
            out.push(Unchecked::TestsChanged(tests));
        }
        if self.after > 0 {
            out.push(Unchecked::CommandsAfter(self.after));
        }
        out
    }
}

/// Where a mission worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Where {
    /// In the project: its files are as the mission left them.
    Project,
    /// In a copy: its changes hold what it wrote.
    Copy,
    /// Nowhere: it only proposes.
    Proposed,
}

/// What is proved of the changes of a mission. Blocks: it reads the files
/// changed under `root`.
pub(crate) fn of(root: &Path, at: Where, changes: &[Change], witness: &Witness) -> Verdict {
    let proof = witness.proof(!changes.is_empty());
    let mut unchecked = match at {
        Where::Proposed if !changes.is_empty() => vec![Unchecked::NotWritten],
        _ => Vec::new(),
    };
    unchecked.extend(witness.aside(proof, changes));
    if at == Where::Project && witness.commands > 0 {
        unchecked.push(Unchecked::ByCommands(witness.commands));
    }
    let now: Vec<Now> = changes.iter().map(|change| now(root, change)).collect();
    let mut unread: Vec<String> = Vec::new();
    let mut sides = Vec::new();
    for (change, now) in changes.iter().zip(&now) {
        // What it held before is not known: neither is what is new in it.
        if change.lost || matches!(now, Now::Unread) {
            unread.push(change.path.clone());
            continue;
        }
        sides.push(Sides {
            file: Path::new(&change.path),
            before: change.before.as_deref(),
            after: match now {
                Now::Bytes(bytes) => Some(bytes),
                Now::Gone | Now::Unread => None,
            },
        });
    }
    let asked = sides.len();
    let (secrets, not_read) = secrets_added(&sides);
    let looked = asked - not_read.len();
    unread.extend(not_read.iter().map(|path| slashed(path)));
    if !unread.is_empty() {
        unread.sort();
        unchecked.push(Unchecked::NotRead(unread));
    }
    Verdict {
        proof,
        looked,
        secrets,
        sensitive: changes.iter().filter_map(sensitive).collect(),
        unchecked,
    }
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn sensitive(change: &Change) -> Option<(String, Sensitive)> {
    let why = if crate::is_private(&change.path) {
        Sensitive::Private
    } else if crate::runs_code(&change.path) {
        Sensitive::Runs
    } else {
        return None;
    };
    Some((change.path.clone(), why))
}

/// What a file changed holds now.
enum Now {
    Bytes(Vec<u8>),
    Gone,
    /// It is too large, or the disk does not give it.
    Unread,
}

fn now(root: &Path, change: &Change) -> Now {
    match &change.proposed {
        Some(Proposed::Bytes(bytes)) => return Now::Bytes(bytes.clone()),
        Some(Proposed::Deleted) => return Now::Gone,
        None => {}
    }
    let path = root.join(&change.path);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Now::Gone,
        Ok(m) if m.is_file() && m.len() <= LARGEST => {
            std::fs::read(&path).map_or(Now::Unread, Now::Bytes)
        }
        _ => Now::Unread,
    }
}

#[cfg(test)]
mod tests;
