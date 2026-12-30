//! What is proved of a mission once it ended, and what is not. The agent
//! says that its work is done; VYRON says what it saw by itself: the tests
//! it ran, the secrets the changes add, the files that matter most, and
//! what nobody checked.

use crate::cited::Absent;
use crate::proof;
use crate::speed::{Moved, Speed, Times, Watch};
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
    /// The mission changed these files of tests, there before it: what
    /// proves it is its own.
    TestsChanged(Vec<String>),
    /// The mission made these files of tests: nobody else says that they try
    /// the right thing.
    TestsAdded(Vec<String>),
    /// Commands ran after the last tests: how many. They may have changed
    /// something.
    CommandsAfter(usize),
    /// Commands ran in the project itself: how many. What they changed there
    /// is not among the changes shown.
    ByCommands(usize),
    /// No secret could be looked for in these files.
    NotRead(Vec<String>),
    /// These files usually change with those of the mission, and did not:
    /// what the last commits say, not a rule.
    Usual(Vec<String>),
    /// The last agent of the mission asks for something to be corrected, and
    /// nobody did it after.
    ToCorrect,
}

/// What an agent that has one work gives back, as VYRON saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Given {
    /// It reviewed the changes.
    Review(Review),
    /// It wrote tests, alone or with the code they try.
    Tests(NewTests),
    /// It corrected what failed.
    Repair(Repair),
    /// It said how to make a change.
    Plan(Plan),
    /// It went through the alerts of the scanner.
    Alerts(Alerts),
    /// It made commands faster: each of those it measured.
    Speed(Vec<Speed>),
    /// It wrote documents.
    Documents(Documents),
    /// It prepared a version.
    Release(Release),
}

/// What a review is worth.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Review {
    /// How many files changed; none when nothing did, or without a history.
    pub files: usize,
    /// Those whose changes it was not shown whole.
    pub unread: Vec<String>,
    /// How many places its answer names.
    pub places: usize,
    /// Those that are not there.
    pub absent: Vec<Absent>,
}

/// The tests that were not there before the mission.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewTests {
    /// They were seen passing after the last change.
    pub passed: Vec<String>,
    /// They were seen failing.
    pub failed: Vec<String>,
    /// Some cannot be told from those of before: these commands ran for the
    /// first time once files had changed.
    pub unknown: Vec<String>,
}

/// The tests that failed during the mission.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repair {
    /// They were seen failing, then passing once the code had changed: a
    /// file that is not one of tests.
    pub fixed: Vec<String>,
    /// They were still failing the last time they ran.
    pub failing: Vec<String>,
}

/// What a plan is worth.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// How many files of code it names, that are there.
    pub files: usize,
    /// Those whose place in the project was never looked at: what uses them
    /// is not known.
    pub unseen: Vec<String>,
    /// The files it would make.
    pub new: Vec<String>,
    /// How many places it names.
    pub places: usize,
    /// Those that are not there, nor said to be new.
    pub absent: Vec<Absent>,
}

/// What the answers to the alerts of the scanner are worth.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Alerts {
    /// How many places it was given to answer for, the gravest first.
    pub asked: usize,
    /// Those its answer does not name.
    pub unanswered: Vec<String>,
    /// How many more there are, less grave, that it was not given.
    pub more: usize,
    /// How many places its answer names.
    pub places: usize,
    /// Those that are not there.
    pub absent: Vec<Absent>,
}

/// What the documents of a mission are worth. Only what it wrote itself
/// counts: what was already wrong is not of its doing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Documents {
    /// How many it wrote.
    pub files: usize,
    /// How many places of the project they name.
    pub places: usize,
    /// Those that are not there.
    pub absent: Vec<Absent>,
    /// The links that lead to no file: « docs/a.md → b.md ».
    pub links: Vec<String>,
}

/// What a version that was prepared is worth.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Release {
    /// The last one, by the tags of Git or else by the files.
    pub from: Option<String>,
    /// The new one, by the files that say it or else by the title of a
    /// document.
    pub to: Option<String>,
    /// It does not come after the last one.
    pub back: bool,
    /// The files that still say the old one.
    pub left: Vec<String>,
    /// A document it changed names the new one.
    pub told: bool,
}

/// How many names are told of what an agent left out.
const MOST_LACKING: usize = 8;

impl Given {
    /// Whether it is what was expected: a review of all the changes, a plan
    /// that looked at what it would touch, an answer to each alert, documents,
    /// that name only what is there; at least one new test, one repaired, one
    /// command faster, and none that fails or is slower; a version that is
    /// the same everywhere, and told.
    pub fn holds(&self) -> bool {
        match self {
            Given::Review(review) => review.unread.is_empty() && review.absent.is_empty(),
            Given::Tests(tests) => !tests.passed.is_empty() && tests.failed.is_empty(),
            Given::Repair(repair) => !repair.fixed.is_empty() && repair.failing.is_empty(),
            Given::Plan(plan) => {
                let some = plan.files > 0 || !plan.new.is_empty();
                some && plan.unseen.is_empty() && plan.absent.is_empty()
            }
            Given::Alerts(alerts) => alerts.unanswered.is_empty() && alerts.absent.is_empty(),
            Given::Speed(all) => {
                let any = |moved| all.iter().any(|speed| speed.moved() == Some(moved));
                any(Moved::Faster) && !any(Moved::Slower)
            }
            Given::Documents(written) => {
                written.files > 0 && written.absent.is_empty() && written.links.is_empty()
            }
            Given::Release(release) => {
                release.to.is_some() && !release.back && release.left.is_empty() && release.told
            }
        }
    }

    /// What is missing for it to be what was expected, told to the agent that
    /// gives it while it may still put it right: none when nothing is.
    /// `runs`: it can run tests and commands. A test left failing is not
    /// missing anything: the code may be what is wrong.
    pub(crate) fn lacks(&self, runs: bool) -> Option<String> {
        let mut all: Vec<String> = Vec::new();
        let mut say = |wrong: bool, what: &str| {
            if wrong {
                all.push(what.to_owned());
            }
        };
        let mut lists: Vec<(&str, Vec<String>)> = Vec::new();
        let gone = |absent: &[Absent]| absent.iter().map(Absent::said).collect();
        const GONE: &str = "These places are not in the project";
        match self {
            Given::Review(review) => {
                lists.push(("You did not read all the changes of", review.unread.clone()));
                lists.push((GONE, gone(&review.absent)));
            }
            Given::Plan(plan) => {
                let some = plan.files > 0 || !plan.new.is_empty();
                say(
                    !some,
                    "It names no file of code by its place: write one line for each file to change, `path:line`, what changes there, and what uses it.",
                );
                lists.push((
                    "You did not ask the graph tool what uses",
                    plan.unseen.clone(),
                ));
                lists.push((
                    "These places are not in the project; after the path of a file to make, write (new)",
                    gone(&plan.absent),
                ));
            }
            Given::Alerts(alerts) => {
                lists.push((
                    "These alerts have no line of their own",
                    alerts.unanswered.clone(),
                ));
                lists.push((GONE, gone(&alerts.absent)));
            }
            Given::Tests(tests) => {
                let none = tests.passed.is_empty() && tests.failed.is_empty();
                say(
                    runs && none && tests.unknown.is_empty(),
                    "No new test was seen to run: write it, and run the tests with the command you ran before you changed anything.",
                );
            }
            Given::Repair(repair) => say(
                runs && repair.fixed.is_empty() && repair.failing.is_empty(),
                "No test was seen to fail, then to pass once the code had changed: write the one that fails without your correction, and run it both ways.",
            ),
            Given::Speed(speeds) => say(
                runs && !speeds.iter().any(|speed| speed.moved().is_some()),
                "Nothing was measured both before and after a change: measure the same command again.",
            ),
            Given::Documents(written) => {
                say(written.files == 0, "No document was written.");
                lists.push((GONE, gone(&written.absent)));
                lists.push(("These links lead to no file", written.links.clone()));
            }
            Given::Release(release) => {
                say(release.to.is_none(), "No file says a new version.");
                say(
                    release.back,
                    "The new number does not come after the last one.",
                );
                lists.push(("These files still say the old number", release.left.clone()));
                say(
                    release.to.is_some() && !release.told,
                    "No document you changed names the new version.",
                );
            }
        }
        for (what, names) in lists.iter().filter(|(_, names)| !names.is_empty()) {
            let more = names.len().saturating_sub(MOST_LACKING);
            let some = names.iter().take(MOST_LACKING).map(String::as_str);
            let some = some.collect::<Vec<_>>().join(", ");
            all.push(match more {
                0 => format!("{what}: {some}."),
                more => format!("{what}: {some}, and {more} more."),
            });
        }
        (!all.is_empty()).then(|| all.join("\n"))
    }

    /// How many places it names that are not there.
    pub(crate) fn absent(&self) -> usize {
        match self {
            Given::Review(review) => review.absent.len(),
            Given::Plan(plan) => plan.absent.len(),
            Given::Alerts(alerts) => alerts.absent.len(),
            Given::Documents(written) => written.absent.len(),
            Given::Tests(_) | Given::Repair(_) | Given::Speed(_) | Given::Release(_) => 0,
        }
    }

    /// Whether it changes no code: an answer, documents, a version. The tests
    /// prove nothing of it.
    pub fn is_no_code(&self) -> bool {
        match self {
            Given::Review(_)
            | Given::Plan(_)
            | Given::Alerts(_)
            | Given::Documents(_)
            | Given::Release(_) => true,
            Given::Tests(_) | Given::Repair(_) | Given::Speed(_) => false,
        }
    }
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
    /// What came of an agent that has one work.
    pub given: Option<Given>,
}

impl Verdict {
    /// Whether the mission may say that it succeeded: `None` when there is
    /// nothing to prove. One that was to write tests has to have written some,
    /// one that was to repair, to have repaired something, and one that was to
    /// make something faster, to have made it so. Nor when another agent of
    /// the mission asks for something to be corrected.
    pub fn holds(&self) -> Option<bool> {
        let given = match &self.given {
            // No test says anything of it, whatever it wrote.
            Some(given) if given.is_no_code() => return None,
            given => given.as_ref().is_none_or(Given::holds),
        };
        let asked = self.unchecked.contains(&Unchecked::ToCorrect);
        self.proof.holds().map(|proved| proved && given && !asked)
    }

    /// The files of tests it made are its work, and nothing to warn of; those
    /// that were there before still are.
    pub(crate) fn expects_new_tests(&mut self) {
        (self.unchecked).retain(|what| !matches!(what, Unchecked::TestsAdded(_)));
    }

    /// Whether there is something to say: not for a mere answer.
    pub fn is_worth_saying(&self) -> bool {
        self.proof != Proof::Nothing || !self.unchecked.is_empty() || self.given.is_some()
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
    /// Its first run was before any change: what is new since is known.
    from_before: bool,
    /// The tests of its last run its first one does not have: whether each
    /// passed; those skipped are left out.
    new: Vec<(String, bool)>,
}

/// A test seen failing.
#[derive(Debug, Clone)]
struct Failed {
    name: String,
    /// The code changed since it failed for the last time.
    code: bool,
    /// It passed since, after a change of the code.
    fixed: bool,
}

/// What VYRON saw of a mission while it worked.
#[derive(Debug, Clone, Default)]
pub(crate) struct Witness {
    tests: BTreeMap<String, Seen>,
    /// The commands that ran, but for the tests.
    commands: usize,
    /// Those since the last tests.
    after: usize,
    /// A file changed since the start.
    touched: bool,
    /// The tests seen failing, by the command and what tells each one.
    failed: BTreeMap<(String, String), Failed>,
    speeds: Watch,
}

impl Witness {
    /// A file changed; `test` when it is one of tests.
    pub(crate) fn changed(&mut self, test: bool) {
        self.touched = true;
        self.speeds.changed();
        self.tests.values_mut().for_each(|seen| seen.older = true);
        if !test {
            self.failed.values_mut().for_each(|test| test.code = true);
        }
    }

    /// A command ran, and it was no test.
    pub(crate) fn ran(&mut self) {
        self.commands += 1;
        self.after += 1;
    }

    /// A command was measured: how it is now.
    pub(crate) fn measured(&mut self, command: &str, times: Times) -> &Speed {
        self.speeds.add(command, times, self.touched)
    }

    pub(crate) fn speeds(&self) -> Vec<Speed> {
        self.speeds.all()
    }

    /// Tests ran.
    pub(crate) fn tested(&mut self, run: &Run) {
        self.after = 0;
        self.compare(run);
        let tests = run.results.iter().map(|r| (r.key(), r.name.clone()));
        let now: BTreeMap<String, String> = tests.collect();
        let last = Ran::of(run);
        let (first, from_before) = match self.tests.remove(&run.command) {
            Some(seen) if seen.from_before || !seen.first.is_empty() => {
                (seen.first, seen.from_before)
            }
            // One that broke says nothing of the tests that are there.
            _ => (now.clone(), !self.touched && last != Ran::Broken),
        };
        let new = run.results.iter().filter(|r| !first.contains_key(&r.key()));
        let new = new.filter(|r| r.outcome != Outcome::Skipped);
        let new = new.map(|r| (r.name.clone(), r.outcome == Outcome::Passed));
        let new = new.collect();
        let gone = first.iter().filter(|(key, _)| !now.contains_key(*key));
        let seen = Seen {
            last,
            older: false,
            gone: gone.map(|(_, name)| name.clone()).collect(),
            first,
            skipped: run.count(Outcome::Skipped),
            from_before,
            new,
        };
        self.tests.insert(run.command.clone(), seen);
    }

    /// What became of the tests that failed.
    fn compare(&mut self, run: &Run) {
        for result in &run.results {
            let key = (run.command.clone(), result.key());
            match result.outcome {
                Outcome::Failed => {
                    let failed = Failed {
                        name: result.name.clone(),
                        code: false,
                        fixed: false,
                    };
                    self.failed.insert(key, failed);
                }
                Outcome::Passed => match self.failed.get_mut(&key) {
                    Some(test) if test.code || test.fixed => test.fixed = true,
                    // It passes with the same code, or with another test.
                    Some(_) => {
                        self.failed.remove(&key);
                    }
                    None => {}
                },
                Outcome::Skipped => {}
            }
        }
    }

    /// The tests seen failing, that pass since the code changed, and those
    /// that still fail: told once the last change was tried.
    pub(crate) fn repair(&self) -> Repair {
        let mut out = Repair::default();
        for ((command, _), test) in &self.failed {
            if self.tests.get(command).is_none_or(|seen| seen.older) {
                continue;
            }
            let list = match test.fixed {
                true => &mut out.fixed,
                false => &mut out.failing,
            };
            if !list.contains(&test.name) {
                list.push(test.name.clone());
            }
        }
        out
    }

    /// The tests that are new since the start, in the runs after the last
    /// change.
    pub(crate) fn new_tests(&self) -> NewTests {
        let mut out = NewTests::default();
        for (command, seen) in self.tests.iter().filter(|(_, seen)| !seen.older) {
            if !seen.from_before {
                out.unknown.push(command.clone());
                continue;
            }
            for (name, passed) in &seen.new {
                let list = match passed {
                    true => &mut out.passed,
                    false => &mut out.failed,
                };
                // Two commands can run the same one.
                if !list.contains(name) {
                    list.push(name.clone());
                }
            }
        }
        out
    }

    /// What the tests prove, `changed` saying whether a file did.
    pub(crate) fn proof(&self, changed: bool) -> Proof {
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
        let tests = |made: bool| -> Vec<String> {
            let of_tests = |c: &&Change| c.made() == made && is_test_path(Path::new(&c.path));
            (changes.iter().filter(of_tests))
                .map(|c| c.path.clone())
                .collect()
        };
        let (changed, added) = (tests(false), tests(true));
        if !changed.is_empty() {
            out.push(Unchecked::TestsChanged(changed));
        }
        if !added.is_empty() {
            out.push(Unchecked::TestsAdded(added));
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
        given: None,
    }
}

/// What the mission may have forgotten in `project`: see
/// [`vyron_understand::habits`]. Blocks: Git reads its last commits.
pub(crate) fn forgotten(project: &Path, changes: &[Change]) -> Option<Unchecked> {
    let changed: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    let usual = vyron_understand::habits::left_out(project, &changed);
    let files: Vec<String> = usual.iter().map(|u| slashed(&u.file)).collect();
    (!files.is_empty()).then_some(Unchecked::Usual(files))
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
