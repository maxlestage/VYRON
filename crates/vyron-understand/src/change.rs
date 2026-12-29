//! A change understood before it is committed, or before its branch is
//! merged: the hot spots it touches, the files nobody around knows any
//! more or that one other person knows, the tests that use its files, the
//! secrets it adds, the files that usually change with its own
//! ([`crate::habits`]), and what the score of the project would become.
//!
//! The project is read once, then each side of the change is put in place
//! of the files it touches: both scores are those of [`crate::health`],
//! with the same rules. The dependencies and the results of the tests are
//! those of now on both sides.

use crate::covered::{Covered, Lines, Mark};
use crate::graph::Graph;
use crate::habits::{self, Usual};
use crate::health::{self, DAYS, Found, HOT_COMMITS, Health, Kind, Step};
use crate::hotspots::{self, FileHeat, Hotspots};
use crate::knowledge::{self, ALONE, FileKnowledge, Knowledge, MOST_COMMITS};
use crate::last_check::{LastCheck, made_of};
use crate::radar::{self, Radar};
use crate::test_radar::Run;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_deps::Findings;
use vyron_filesystem::exclude::Exclude;
use vyron_git::authorship::Contribution;
use vyron_git::change::{ChangedFile, Content, Fork, Side};
use vyron_git::{GitError, Repo};
use vyron_security::secrets::{Secret, is_test_path};

/// The most files of a change read.
pub const MOST_FILES: usize = 2_000;
/// The largest file of code read, in bytes.
const LARGEST_CODE: u64 = 8 * 1024 * 1024;
/// The most people named for a file.
const MOST_NAMES: usize = 3;

/// What is to be understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The next commit: what is staged, or else every change.
    Commit {
        /// Something is staged.
        staged: bool,
        /// It replaces the last commit.
        amend: bool,
    },
    /// The commits of the branch since it left the main one.
    Branch,
}

/// Who knows a file, when it says something to whoever changes it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Known {
    /// Nothing to say: a new file, one several people know, one the
    /// person knows.
    #[default]
    Fine,
    /// Only this other person knows it.
    Alone(String),
    /// Nobody still around does: those who knew it.
    Lost(Vec<String>),
}

/// The tests of a file, found by reading the code: they use it, or bear
/// its name. What they run in it is not measured.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Tests {
    /// Not looked for: a test itself, a file removed, a style sheet…
    #[default]
    NotAsked,
    /// None was found.
    Nothing,
    /// Its own tests are in it, and these files test it.
    Found {
        /// Whether it holds tests.
        own: bool,
        /// The files of tests, relative to the root.
        files: Vec<PathBuf>,
    },
}

/// A file of code of the change.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Touched {
    /// Relative to the root.
    pub file: PathBuf,
    /// The lines added.
    pub added: usize,
    /// The lines removed.
    pub removed: usize,
    /// The change removes it.
    pub gone: bool,
    /// The commits that changed it in the last [`DAYS`] days.
    pub commits: usize,
    /// Its lines.
    pub lines: usize,
    /// It changes often: a hot spot.
    pub hot: bool,
    /// Who knows it.
    pub known: Known,
    /// Its tests.
    pub tests: Tests,
    /// What they run of the lines added, when it was measured.
    pub ran: Option<Ran>,
}

/// What the tests run of the lines a change adds to a file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ran {
    /// Those none of them runs, from 1.
    pub never: Vec<usize>,
    /// How many of the others one of them does.
    pub tried: usize,
}

impl Touched {
    /// How much it is to be looked at, the most first.
    fn weight(&self) -> u32 {
        let lost = matches!(self.known, Known::Lost(_));
        let alone = matches!(self.known, Known::Alone(_));
        let bare = self.tests == Tests::Nothing
            || self.ran.as_ref().is_some_and(|ran| !ran.never.is_empty());
        u32::from(lost) * 8 + u32::from(self.hot) * 4 + u32::from(bare) * 2 + u32::from(alone)
    }

    /// Whether there is something to say of it.
    pub fn stands_out(&self) -> bool {
        self.weight() > 0
    }
}

/// A change understood.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Understood {
    /// Its files of code, those to look at first.
    pub files: Vec<Touched>,
    /// Its other files: documents, data, images.
    pub others: usize,
    /// The lines added, all files counted.
    pub added: usize,
    /// The lines removed.
    pub removed: usize,
    /// The secrets it adds, their value masked; not those of tests.
    pub secrets: Vec<Secret>,
    /// The files that usually change with its own, and do not here.
    pub usual: Vec<Usual>,
    /// The health of the project without it.
    pub before: Health,
    /// The health of the project with it.
    pub after: Health,
    /// It is too large: only its first [`MOST_FILES`] files were read.
    pub cut: bool,
}

impl Understood {
    /// How many files it touches.
    pub fn count(&self) -> usize {
        self.files.len() + self.others
    }

    /// What it would add to do in the project.
    pub fn new_steps(&self) -> impl Iterator<Item = &Step> {
        let before: HashSet<Kind> = self.before.steps.iter().map(|s| s.kind).collect();
        self.after
            .steps
            .iter()
            .filter(move |s| !before.contains(&s.kind))
    }

    /// What it would settle.
    pub fn settled(&self) -> impl Iterator<Item = &Step> {
        let after: HashSet<Kind> = self.after.steps.iter().map(|s| s.kind).collect();
        self.before
            .steps
            .iter()
            .filter(move |s| !after.contains(&s.kind))
    }
}

/// The commits of the project up to one of them. Reading them is most of
/// the time of a reading, and they never change: they are kept from one
/// to the next.
#[derive(Debug, Default)]
pub struct History {
    head: Option<String>,
    /// The names git gave its people with (`.mailmap`).
    names: Vec<u8>,
    commits: Vec<Contribution>,
}

impl History {
    /// The commits up to `head`. Those of another commit, `kept`, are
    /// completed with what differs: a commit made or a branch switched
    /// does not read them all again.
    fn at(
        repo: &Repo,
        head: Option<&str>,
        kept: Option<Arc<History>>,
    ) -> Result<Arc<History>, GitError> {
        let names = std::fs::read(repo.root().join(".mailmap")).unwrap_or_default();
        let kept = kept.filter(|k| k.names == names);
        if let (Some(kept), Some(head)) = (&kept, head) {
            if kept.head.as_deref() == Some(head) {
                return Ok(kept.clone());
            }
            if let Some(commits) = kept.moved_to(repo, head) {
                return Ok(Arc::new(History {
                    head: Some(head.to_owned()),
                    names,
                    commits,
                }));
            }
        }
        Ok(Arc::new(History {
            head: head.map(str::to_owned),
            names,
            commits: repo.contributions_to(head, MOST_COMMITS)?,
        }))
    }

    /// The commits up to `head`, from these; `None` when they do not say
    /// it for sure.
    fn moved_to(&self, repo: &Repo, head: &str) -> Option<Vec<Contribution>> {
        let here = self.head.as_deref()?;
        // Cut at the most commits read, they do not tell what comes back.
        if self.commits.len() >= MOST_COMMITS {
            return None;
        }
        let between = |a, b| repo.contributions_between(a, b, MOST_COMMITS).ok();
        let gone = between(head, here)?;
        let mut commits = between(here, head)?;
        // More than what is read at once: read as it always is.
        if self.commits.len() + commits.len() >= MOST_COMMITS + gone.len() {
            return None;
        }
        let left = self.commits.len().checked_sub(gone.len())?;
        let new = commits.len();
        commits.extend(without(&self.commits, gone).cloned());
        // One not found: its author bears another name since.
        (commits.len() == new + left).then_some(commits)
    }
}

/// What VYRON knows besides, the same on both sides of the change.
#[derive(Debug, Clone, Default)]
pub struct Around {
    /// What the Dependency Guardian found in this session.
    pub findings: Option<Findings>,
    /// Its last check kept.
    pub last: Option<LastCheck>,
    /// The runs of the tests, oldest first.
    pub runs: Vec<Run>,
    /// The lines they ran, when they were last measured.
    pub covered: Option<Arc<Covered>>,
}

/// What a reading gives.
#[derive(Debug, Clone, Default)]
pub struct Reading {
    /// Where the branch left the main one, when it has commits of its own.
    pub fork: Option<Fork>,
    /// The change, when there is one.
    pub change: Option<Understood>,
    /// The files changed that were left out: outside the project, in the
    /// rest of its repository, or hidden by the settings.
    pub outside: usize,
    /// To give to the next reading.
    pub history: Arc<History>,
}

/// One side of the change: what is in its files.
#[derive(Default)]
struct Texts {
    /// The files that are there, read or not.
    there: HashSet<PathBuf>,
    /// The lines of each one read.
    lines: HashMap<PathBuf, usize>,
    secrets: Vec<Secret>,
    /// The files that hold tests of their own.
    tested: HashSet<PathBuf>,
    /// The files of code, and their lines.
    code: Vec<(PathBuf, usize)>,
    /// The texts of the files whose lines were measured.
    whole: HashMap<PathBuf, String>,
}

impl Texts {
    fn add(&mut self, rel: &Path, content: Content<'_>, measured: bool) {
        self.there.insert(rel.to_path_buf());
        let Content::Text(bytes) = content else {
            return;
        };
        if measured {
            let text = String::from_utf8_lossy(bytes).into_owned();
            self.whole.insert(rel.to_path_buf(), text);
        }
        self.lines.insert(rel.to_path_buf(), lines_of(bytes));
        if has_own_tests(rel, bytes) {
            self.tested.insert(rel.to_path_buf());
        }
        if let Some((_, secrets)) = radar::read_file(rel, bytes) {
            self.secrets
                .extend(secrets.into_iter().map(|s| Secret { in_git: true, ..s }));
        }
        if let Some(lines) = hotspots::lines_in(rel, bytes) {
            self.code.push((rel.to_path_buf(), lines));
        }
    }

    fn lines_of_code(&self, rel: &Path) -> Option<usize> {
        self.code.iter().find(|(p, _)| p == rel).map(|(_, n)| *n)
    }
}

/// What the tests run of the lines that `new` adds to `old`. None when the
/// measure says nothing of them: they were written since.
fn ran(lines: &Lines, old: &str, new: &str) -> Option<Ran> {
    let marks = lines.now(new);
    let of = |text| -> Vec<&str> { str::lines(text).collect() };
    let mut ran = Ran::default();
    for hunk in vyron_git::diff_lines(&of(old), &of(new)) {
        for line in hunk.new {
            match marks.get(line).copied().flatten() {
                Some(Mark::Tried) => ran.tried += 1,
                Some(Mark::Never) => ran.never.push(line + 1),
                None => {}
            }
        }
    }
    (ran != Ran::default()).then_some(ran)
}

/// Whether a file of code holds its own tests, as Rust and Rythme do.
fn has_own_tests(rel: &Path, bytes: &[u8]) -> bool {
    let start = match rel.extension().and_then(|e| e.to_str()) {
        Some("rs") => "#[cfg(test)]",
        Some("ry") => "test ",
        _ => return false,
    };
    String::from_utf8_lossy(bytes)
        .lines()
        .any(|l| l.trim_start().starts_with(start))
}

/// The lines of a file; none for a binary one.
fn lines_of(bytes: &[u8]) -> usize {
    if bytes.contains(&0) {
        return 0;
    }
    bytes.iter().filter(|&&b| b == b'\n').count()
        + usize::from(bytes.last().is_some_and(|&b| b != b'\n'))
}

/// The largest file read: beyond what each tool reads of it, it is only
/// there.
fn largest(path: &Path) -> u64 {
    if hotspots::is_code(path) {
        LARGEST_CODE
    } else {
        radar::LARGEST
    }
}

/// The part of a change inside the project: a file that comes from
/// elsewhere is new there, one that leaves is removed. `here` gives the
/// name in the project of a file of the repository, if it is in it.
fn inside(files: &[ChangedFile], here: &dyn Fn(&Path) -> Option<PathBuf>) -> Vec<ChangedFile> {
    files
        .iter()
        .filter_map(|f| {
            let from = f.from.as_ref().filter(|p| here(p).is_some());
            match (here(&f.path), from) {
                (Some(_), from) => Some(ChangedFile {
                    from: from.cloned(),
                    new: f.new || (f.from.is_some() && from.is_none()),
                    ..f.clone()
                }),
                // Its lines go with it: see where they are counted.
                (None, Some(from)) => Some(ChangedFile {
                    path: from.clone(),
                    new: true,
                    ..ChangedFile::default()
                }),
                (None, None) => None,
            }
        })
        .collect()
}

/// Reads the project at `root` and the change `scope` asks for. The
/// history `kept` from a reading before is used again when the commit
/// checked out is the same. Blocks: Git can take seconds on a long
/// history. `None` when it was told to stop.
pub fn read(
    root: &Path,
    exclude: &Exclude,
    scope: Scope,
    around: Around,
    kept: Option<Arc<History>>,
    cancel: &AtomicBool,
) -> Result<Option<Reading>, GitError> {
    let Some(repo) = Repo::discover(root) else {
        return Ok(Some(Reading::default()));
    };
    let fork = repo.fork();
    let head = repo.head();
    let set = match (scope, &fork) {
        (Scope::Commit { staged, .. }, _) => Some(repo.next_commit(staged)?),
        (Scope::Branch, Some(fork)) => Some(repo.since_fork(fork)?),
        (Scope::Branch, None) => None,
    };
    let nothing = |fork, outside| {
        Ok(Some(Reading {
            fork,
            change: None,
            outside,
            history: kept.clone().unwrap_or_default(),
        }))
    };
    let Some(set) = set else {
        return nothing(fork, 0);
    };
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }

    // The files of the project, their names in it.
    let prefix = crate::inside(root, repo.root());
    let here = |p: &Path| -> Option<PathBuf> {
        let rel = p.strip_prefix(&prefix).ok()?;
        let excluded = rel
            .components()
            .any(|c| exclude.matches(&c.as_os_str().to_string_lossy()));
        (!excluded).then(|| rel.to_path_buf())
    };
    let mut changed = inside(&set.files, &here);
    let outside = set.files.len() - changed.len();
    if changed.is_empty() {
        return nothing(fork, outside);
    }
    let count = changed.len();
    let mut added: usize = changed.iter().map(|f| f.added).sum();
    let mut removed: usize = changed.iter().map(|f| f.removed).sum();
    let cut = count > MOST_FILES;
    changed.truncate(MOST_FILES);
    let covered = around.covered.clone().unwrap_or_default();
    let measured: HashSet<PathBuf> = changed
        .iter()
        .filter(|f| here(&f.path).is_some_and(|rel| covered.of(&rel).is_some()))
        .flat_map(|f| f.from.iter().chain([&f.path]).filter_map(|p| here(p)))
        .collect();
    let side = |in_repo: &[PathBuf], at: &Side| -> Result<Texts, GitError> {
        let (asked, names): (Vec<PathBuf>, Vec<PathBuf>) = in_repo
            .iter()
            .filter_map(|p| Some((p.clone(), here(p)?)))
            .unzip();
        let mut out = Texts::default();
        repo.read_contents(at, &asked, &largest, &mut |i, content| {
            out.add(&names[i], content, measured.contains(&names[i]));
        })?;
        Ok(out)
    };
    let old_names: Vec<PathBuf> = changed
        .iter()
        .map(|f| f.from.clone().unwrap_or_else(|| f.path.clone()))
        .collect();
    let new_names: Vec<PathBuf> = changed.iter().map(|f| f.path.clone()).collect();
    let old = side(&old_names, &set.before)?;
    let new = side(&new_names, &set.after)?;
    // Those git did not count, or counted for a file that comes from
    // elsewhere or leaves.
    for f in changed.iter_mut().filter(|f| f.new) {
        let lines = |side: &Texts| {
            let rel = here(&f.path)?;
            side.lines.get(&rel).copied()
        };
        let (comes, goes) = (lines(&new).unwrap_or(0), lines(&old).unwrap_or(0));
        added = added - f.added + comes;
        removed = removed - f.removed + goes;
        (f.added, f.removed) = (comes, goes);
    }
    let touched: HashSet<PathBuf> = old_names
        .iter()
        .chain(&new_names)
        .filter_map(|p| here(p))
        .collect();

    // What is changed on the disk and is not in this change is read as it
    // was committed: neither side holds it.
    let mut aside: HashSet<PathBuf> = HashSet::new();
    let mut rest: Vec<PathBuf> = Vec::new();
    if !matches!(scope, Scope::Commit { staged: false, .. }) {
        for f in repo.next_commit(false)?.files {
            for p in f.from.iter().chain([&f.path]) {
                let Some(rel) = here(p) else {
                    continue;
                };
                if f.new {
                    aside.insert(rel);
                } else if !touched.contains(&rel) {
                    rest.push(p.clone());
                    aside.insert(rel);
                }
            }
        }
    }
    let committed = head.clone().map_or(Side::Nothing, Side::Commit);
    let rest = side(&rest, &committed)?;
    // Nor does either hold these: they are only on the disk.
    let only_here: HashSet<PathBuf> = aside.difference(&rest.there).cloned().collect();

    // The project as it is.
    let (mut radar, mut code, churn, history, dependencies, graph) = std::thread::scope(|s| {
        let radar = s.spawn(|| radar::read(root, exclude, cancel));
        let code = s.spawn(|| {
            let (files, _) = vyron_filesystem::project::list_files(root, exclude, cancel);
            hotspots::code_files(files, root, cancel)
        });
        let churn = s.spawn(|| repo.churn(DAYS));
        let history = s.spawn(|| History::at(&repo, head.as_deref(), kept));
        let graph = s.spawn(|| crate::graph::build(root, exclude, cancel));
        let dependencies = vyron_deps::scan::scan(root);
        (
            radar.join().unwrap_or_default(),
            code.join().unwrap_or_default(),
            churn.join().unwrap_or_default(),
            history.join().unwrap_or_else(|_| Ok(Arc::default())),
            dependencies,
            graph.join().unwrap_or_default(),
        )
    });
    let history = history?;
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let now = jiff::Timestamp::now().as_second();
    radar.secrets.retain(|s| !aside.contains(&s.file));
    radar.secrets.extend(rest.secrets);
    code.retain(|(p, _)| !aside.contains(p));
    code.extend(rest.code);

    // What the commits of the change count for, on each side.
    let mine = repo.identity();
    let mut old_churn = churn.clone();
    let mut new_churn = churn.clone();
    let (mut taken, mut given) = (Vec::new(), Vec::new());
    match (scope, &fork) {
        (Scope::Branch, Some(fork)) => {
            for (p, n) in repo.churn_between(&fork.commit, "HEAD", DAYS) {
                if let Some(all) = old_churn.get_mut(&p) {
                    *all -= n.min(*all);
                }
            }
            taken = repo.contributions_between(&fork.commit, "HEAD", MOST_COMMITS)?;
        }
        // The history counts no file of a merge, but the commits it brings.
        (Scope::Commit { amend: true, .. }, _) if repo.last_is_merge() => {}
        (Scope::Commit { amend, .. }, _) => {
            if let Some(other) = repo.merging().filter(|_| !amend) {
                for (p, n) in repo.churn_between("HEAD", &other, DAYS) {
                    *new_churn.entry(p).or_default() += n;
                }
                given = repo.contributions_between("HEAD", &other, MOST_COMMITS)?;
            } else {
                // Replacing the last commit does not change its files once
                // more, and leaves it to whoever wrote it.
                let (already, last) = if amend {
                    let last = repo.contributions_to(head.as_deref(), 1)?.pop();
                    (repo.files_of_last_commit(), last)
                } else {
                    (HashSet::new(), None)
                };
                for f in &changed {
                    for p in f.from.iter().chain([&f.path]) {
                        if !already.contains(p) {
                            *new_churn.entry(p.clone()).or_default() += 1;
                        }
                    }
                }
                let by = last
                    .map(|c| (c.name, c.email, c.when))
                    .or_else(|| mine.clone().map(|(name, email)| (name, email, now)));
                given.extend(by.map(|by| next(by, &changed, &new, &here)));
            }
        }
        (Scope::Branch, None) => {}
    }

    let usual = usual(
        &repo,
        scope,
        &changed,
        without(&history.commits, taken.clone()),
        &here,
        &aside,
    );

    let whole = made_of(root, &dependencies);
    let last = around.last.as_ref();
    let findings = last
        .and_then(|l| l.read(&dependencies, &whole, now))
        .map(|(found, _)| found)
        .or(around.findings);
    let place = Place {
        radar: &radar,
        code: &code,
        prefix: &prefix,
        now,
    };
    let before_commits = without(&history.commits, taken);
    let (radar, hotspots, knowledge) = place.side(&touched, &old, &old_churn, before_commits);
    let mut found = Found {
        radar,
        hotspots,
        knowledge,
        dependencies,
        whole,
        findings,
        runs: around.runs,
    };
    let before = health::assess(&found);
    let known = found.knowledge;
    let after_commits = history.commits.iter().chain(&given);
    // A file git is told to forget and to ignore is still in the project.
    let replaced: HashSet<PathBuf> = touched
        .iter()
        .filter(|p| new.there.contains(*p) || aside.contains(*p))
        .cloned()
        .collect();
    (found.radar, found.hotspots, found.knowledge) =
        place.side(&replaced, &new, &new_churn, after_commits);
    let after = health::assess(&found);

    // Each file.
    let me = mine.map(|(_, email)| email.to_lowercase());
    let tests = TestsByFile::of(&graph, &code, &only_here);
    let mut files: Vec<Touched> = Vec::new();
    for f in &changed {
        let Some(rel) = here(&f.path) else {
            continue;
        };
        let old_rel = f.from.as_deref().and_then(here);
        let old_rel = old_rel.as_deref().unwrap_or(&rel);
        let (was, is) = (old.lines_of_code(old_rel), new.lines_of_code(&rel));
        if was.or(is).is_none() {
            continue;
        }
        let gone = !new.there.contains(&rel);
        let commits = f
            .from
            .iter()
            .chain([&f.path])
            .filter_map(|p| churn.get(p))
            .sum();
        let empty = String::new();
        let old_text = old.whole.get(old_rel).unwrap_or(&empty);
        let lines = covered.of(&rel).zip(new.whole.get(&rel));
        files.push(Touched {
            ran: lines
                .filter(|_| !is_test(&rel))
                .and_then(|(lines, text)| ran(lines, old_text, text)),
            added: f.added,
            removed: f.removed,
            gone,
            commits,
            // Emptied, it has none left.
            lines: is.or(was.filter(|_| gone)).unwrap_or(0),
            hot: commits >= HOT_COMMITS,
            known: known
                .file(old_rel)
                .map(|k| who(&known, k, me.as_deref()))
                .unwrap_or_default(),
            tests: if is.is_some() {
                tests.tests_of(&rel, new.tested.contains(&rel))
            } else {
                Tests::NotAsked
            },
            file: rel,
        });
    }
    let others = changed.len() - files.len();
    files.sort_by(|a, b| {
        b.weight()
            .cmp(&a.weight())
            .then((b.added + b.removed).cmp(&(a.added + a.removed)))
            .then(a.file.cmp(&b.file))
    });
    Ok(Some(Reading {
        change: Some(Understood {
            others,
            added,
            removed,
            secrets: added_secrets(&old.secrets, new.secrets),
            usual,
            files,
            before,
            after,
            cut,
        }),
        fork,
        outside,
        history,
    }))
}

/// The files that usually change with those `changed`, from the commits
/// before them. One changed on the disk is in `aside`.
fn usual<'a>(
    repo: &Repo,
    scope: Scope,
    changed: &[ChangedFile],
    commits: impl Iterator<Item = &'a Contribution>,
    here: &dyn Fn(&Path) -> Option<PathBuf>,
    aside: &HashSet<PathBuf>,
) -> Vec<Usual> {
    let mut names: HashSet<PathBuf> = changed
        .iter()
        .flat_map(|f| f.from.iter().chain([&f.path]).cloned())
        .collect();
    let mut replaced = 0;
    if let Scope::Commit { amend, .. } = scope {
        // A merge brings what others did: nothing is forgotten there.
        if repo.merging().is_some() {
            return Vec::new();
        }
        // The commit replaced is no habit yet, and its files are still
        // in the one to come.
        if amend && !repo.last_is_merge() {
            replaced = 1;
            names.extend(repo.files_of_last_commit());
        }
    }
    let commits = commits
        .skip(replaced)
        .filter(|c| c.files.iter().any(|(p, ..)| here(p).is_some()));
    let there = |p: &Path| here(p).is_some() && repo.root().join(p).is_file();
    habits::missing(commits, &names, &there)
        .into_iter()
        .filter_map(|u| {
            let file = here(&u.file)?;
            Some(Usual {
                waiting: aside.contains(&file),
                with: here(&u.with)?,
                file,
                ..u
            })
        })
        .collect()
}

/// The next commit, as the history will tell it.
fn next(
    (name, email, when): (String, String, i64),
    files: &[ChangedFile],
    after: &Texts,
    here: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Contribution {
    let lines = |p: &Path| after.lines_of_code(&here(p)?);
    let files = files
        .iter()
        // The history does not follow names: a file renamed is all new.
        .map(|f| match f.from {
            Some(_) => (f.path.clone(), lines(&f.path).unwrap_or(f.added), 0),
            None => (f.path.clone(), f.added, f.removed),
        })
        .collect();
    Contribution {
        name,
        email,
        when,
        files,
    }
}

/// The commits of `all` but those `taken`, each once.
fn without(
    all: &[Contribution],
    mut taken: Vec<Contribution>,
) -> impl Iterator<Item = &Contribution> {
    all.iter().filter(
        move |c| match taken.iter().position(|t| t.when == c.when && t == *c) {
            Some(i) => {
                taken.swap_remove(i);
                false
            }
            None => true,
        },
    )
}

/// A file of a change that Git was not asked about, on both of its sides;
/// `None` where it is not there.
#[derive(Debug, Clone, Copy)]
pub struct Sides<'a> {
    /// Relative to the root.
    pub file: &'a Path,
    /// What it held.
    pub before: Option<&'a [u8]>,
    /// What it holds.
    pub after: Option<&'a [u8]>,
}

/// The secrets a change adds, those of tests left out, and the files that
/// none could be looked for in: images, files too large, or written by
/// tools.
pub fn secrets_added(files: &[Sides<'_>]) -> (Vec<Secret>, Vec<PathBuf>) {
    let (mut old, mut new, mut unread) = (Vec::new(), Vec::new(), Vec::new());
    for side in files {
        let read = |bytes| radar::read_file(side.file, bytes).map(|(_, secrets)| secrets);
        old.extend(side.before.and_then(read).unwrap_or_default());
        match side.after.map(read) {
            Some(Some(secrets)) => new.extend(secrets),
            Some(None) => unread.push(side.file.to_path_buf()),
            None => {}
        }
    }
    (added_secrets(&old, new), unread)
}

/// The secrets of `new` that were not in `old`, those of tests left out.
/// One that only moved, in its file or to another, is not new.
fn added_secrets(old: &[Secret], new: Vec<Secret>) -> Vec<Secret> {
    let mut known: Vec<(u64, bool)> = old.iter().map(|s| (s.mark, s.in_test)).collect();
    let mut out: Vec<Secret> = new
        .into_iter()
        .filter(|s| !s.in_test)
        .filter(|s| match known.iter().position(|k| *k == (s.mark, false)) {
            Some(i) => {
                known.swap_remove(i);
                false
            }
            None => true,
        })
        .collect();
    out.sort_by_key(|s| (!s.sure, s.file.clone(), s.line));
    out
}

/// What is said of who knows a file.
fn who(k: &Knowledge, file: &FileKnowledge, me: Option<&str>) -> Known {
    let name = |i: usize| k.people.get(i).map(|p| p.name.clone());
    if k.lost(file) {
        return Known::Lost(
            file.shares
                .iter()
                .filter_map(|s| name(s.0))
                .take(MOST_NAMES)
                .collect(),
        );
    }
    let mine = |i: usize| {
        k.people
            .get(i)
            .is_some_and(|p| Some(p.email.to_lowercase().as_str()) == me)
    };
    match file.owner() {
        Some(owner) if file.top() >= ALONE && !mine(owner) && k.active_count() >= 2 => {
            name(owner).map(Known::Alone).unwrap_or_default()
        }
        _ => Known::Fine,
    }
}

/// The project, whose touched files are replaced by those of a side.
struct Place<'a> {
    radar: &'a Radar,
    code: &'a [(PathBuf, usize)],
    prefix: &'a Path,
    now: i64,
}

impl Place<'_> {
    fn side<'c>(
        &self,
        touched: &HashSet<PathBuf>,
        texts: &Texts,
        churn: &HashMap<PathBuf, usize>,
        commits: impl Iterator<Item = &'c Contribution>,
    ) -> (Radar, Hotspots, Knowledge) {
        let radar = Radar {
            markers: Vec::new(),
            secrets: self
                .radar
                .secrets
                .iter()
                .filter(|s| !touched.contains(&s.file))
                .chain(&texts.secrets)
                .cloned()
                .collect(),
            files: self.radar.files,
            cut: self.radar.cut,
        };
        let code: Vec<(PathBuf, usize)> = self
            .code
            .iter()
            .filter(|(p, _)| !touched.contains(p))
            .chain(&texts.code)
            .cloned()
            .collect();
        let hotspots = Hotspots::of(
            code.iter()
                .map(|(file, lines)| FileHeat {
                    file: file.clone(),
                    lines: *lines,
                    commits: churn.get(&self.prefix.join(file)).copied().unwrap_or(0),
                })
                .collect(),
            DAYS,
        );
        let knowledge = knowledge::build(commits, code, self.prefix, self.now);
        (radar, hotspots, knowledge)
    }
}

// ── The tests of a file ─────────────────────────────────────────────────

/// The code no test is expected for: styles, pages, scripts. Those a script
/// has for bats are said all the same.
const NOT_TESTED: &[&str] = &[
    "css", "scss", "sass", "less", "html", "sql", "sh", "bash", "zsh", "ksh", "ps1", "tf",
];

/// The names many files bear: alike, they say nothing.
const COMMON: &[&str] = &["index", "mod", "lib", "main", "__init__", "tests", "test"];

/// Whether a file is one of tests, by its name.
pub fn is_test(rel: &Path) -> bool {
    let stem = rel.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    // In Rust `test_radar.rs` is a file like another: its folder says it.
    if stem.starts_with("test_") && rel.extension().is_some_and(|e| e == "rs") {
        return is_test_path(&rel.with_file_name("x.rs"));
    }
    is_test_path(rel)
        || rel.extension().is_some_and(|e| e == "bats")
        || matches!(stem, "test" | "tests" | "conftest")
        || by_class(stem).is_some_and(|_| is_class_language(rel))
}

/// Whether a file is a document, for people to read: by its extension, by the
/// name the documents of a project have, or as a plain text of its `docs`.
pub fn is_document(rel: &Path) -> bool {
    let name = rel.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    let known = [
        "readme",
        "changelog",
        "changes",
        "history",
        "news",
        "notice",
    ];
    let known = known.contains(&&*name) || matches!(&*name, "license" | "authors" | "contributing");
    let (_, end) = name.rsplit_once('.').unwrap_or(("", ""));
    match end {
        "md" | "markdown" | "mdx" | "rst" | "adoc" | "asciidoc" | "org" | "tex" => true,
        "txt" => {
            let mut folders = rel.iter().rev().skip(1);
            folders.any(|f| f.eq_ignore_ascii_case("docs") || f.eq_ignore_ascii_case("doc"))
        }
        _ => known,
    }
}

/// The languages whose tests are called `CartTest` or `CartTests`.
fn is_class_language(rel: &Path) -> bool {
    rel.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e,
            "java" | "kt" | "cs" | "swift" | "php" | "scala" | "groovy"
        )
    })
}

/// `CartTest` → `Cart`.
fn by_class(stem: &str) -> Option<&str> {
    ["Tests", "Test", "Spec"]
        .iter()
        .find_map(|end| stem.strip_suffix(end))
        .filter(|s| !s.is_empty())
}

/// The name of what a test tests: `cart` for `cart_test.go`,
/// `test_cart.py`, `cart.spec.ts`, `CartTest.java`, `tests/cart.rs`.
fn subject(rel: &Path) -> String {
    let stem = rel.file_stem().and_then(|n| n.to_str()).unwrap_or_default();
    let stem = stem
        .strip_suffix(".test")
        .or_else(|| stem.strip_suffix(".spec"))
        .or_else(|| stem.strip_suffix("_test"))
        .or_else(|| stem.strip_suffix("_spec"))
        .or_else(|| stem.strip_prefix("test_"))
        .or_else(|| by_class(stem).filter(|_| is_class_language(rel)))
        .unwrap_or(stem);
    stem.to_owned()
}

/// Whether a file of the tests holds tests, and not what they are given to
/// read or share: in Python the name says it.
fn runs(rel: &Path) -> bool {
    const GIVEN: &[&str] = &["fixtures", "__fixtures__", "testdata"];
    let given = rel
        .components()
        .any(|c| GIVEN.iter().any(|g| c.as_os_str() == *g));
    let stem = rel.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let python = rel.extension().is_some_and(|e| e == "py");
    !given
        && (!python
            || stem.starts_with("test_")
            || stem.ends_with("_test")
            || matches!(stem, "test" | "tests"))
}

/// The family of a language: a test in TypeScript can test JavaScript.
fn family(rel: &Path) -> &str {
    match rel.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "vue" | "svelte" => "js",
        "c" | "h" | "cc" | "cpp" | "hpp" => "c",
        "kt" | "kts" | "java" => "java",
        "sh" | "bash" | "zsh" | "ksh" | "bats" => "sh",
        other => other,
    }
}

/// How many folders two files share.
fn shared(a: &Path, b: &Path) -> usize {
    a.components()
        .zip(b.components())
        .take_while(|(a, b)| a == b)
        .count()
}

/// The tests of the project, by the file they test.
struct TestsByFile {
    tests: HashMap<PathBuf, Vec<PathBuf>>,
}

impl TestsByFile {
    /// The tests `graph` and `code` tell, but those of `left_out`.
    fn of(graph: &Graph, code: &[(PathBuf, usize)], left_out: &HashSet<PathBuf>) -> TestsByFile {
        let mut tests: BTreeMap<PathBuf, HashSet<PathBuf>> = BTreeMap::new();
        let file = |i: usize| graph.nodes[i].file.as_path();
        let all: Vec<bool> = graph.nodes.iter().map(|n| is_test(&n.file)).collect();
        // The files a test uses.
        for &(a, b) in &graph.edges {
            if all[a] && !all[b] && runs(file(a)) && !left_out.contains(file(a)) {
                let of = tests.entry(file(b).to_path_buf()).or_default();
                of.insert(file(a).to_path_buf());
            }
        }
        // The files a test bears the name of: the nearest ones.
        let (named, others): (Vec<&Path>, Vec<&Path>) = code
            .iter()
            .map(|(p, _)| p.as_path())
            .partition(|p| is_test(p));
        let mut by_name: HashMap<(&str, &str), Vec<&Path>> = HashMap::new();
        for f in others {
            let stem = f.file_stem().and_then(|s| s.to_str());
            if let Some(stem) = stem.filter(|s| !COMMON.contains(s)) {
                by_name.entry((family(f), stem)).or_default().push(f);
            }
        }
        for test in named.iter().filter(|t| runs(t)) {
            let subject = subject(test);
            let Some(files) = by_name.get(&(family(test), subject.as_str())) else {
                continue;
            };
            let nearest = files.iter().map(|f| shared(f, test)).max();
            for f in files {
                if Some(shared(f, test)) == nearest {
                    let of = tests.entry(f.to_path_buf()).or_default();
                    of.insert(test.to_path_buf());
                }
            }
        }
        // In Go the tests of a folder are those of all its files.
        let go = |p: &&&Path| p.extension().is_some_and(|e| e == "go");
        let mut by_folder: HashMap<Option<&Path>, Vec<&Path>> = HashMap::new();
        for test in named.iter().filter(go).filter(|t| runs(t)) {
            by_folder.entry(test.parent()).or_default().push(test);
        }
        for f in code.iter().map(|(p, _)| p.as_path()) {
            if go(&&f)
                && !is_test(f)
                && !tests.contains_key(f)
                && let Some(found) = by_folder.get(&f.parent())
            {
                tests.insert(
                    f.to_path_buf(),
                    found.iter().map(|t| t.to_path_buf()).collect(),
                );
            }
        }
        TestsByFile {
            tests: tests
                .into_iter()
                .map(|(f, t)| {
                    let mut t: Vec<PathBuf> = t.into_iter().collect();
                    t.sort();
                    (f, t)
                })
                .collect(),
        }
    }

    /// The tests of a file; `own` when it holds some.
    fn tests_of(&self, rel: &Path, own: bool) -> Tests {
        let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or_default();
        if is_test(rel) {
            return Tests::NotAsked;
        }
        let files = self.tests.get(rel).cloned().unwrap_or_default();
        if NOT_TESTED.contains(&ext) && (files.is_empty() || family(rel) != "sh") {
            return Tests::NotAsked;
        }
        if own || !files.is_empty() {
            Tests::Found { own, files }
        } else {
            Tests::Nothing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project in Git, removed after its test.
    struct Project(PathBuf);

    const NORA: (&str, &str) = ("Nora Petit", "nora@example.com");
    const ADA: (&str, &str) = ("Ada", "ada@example.com");
    const BOB: (&str, &str) = ("Bob", "bob@example.com");

    impl Project {
        fn new(name: &str) -> Project {
            let dir = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let p = Project(std::fs::canonicalize(&dir).unwrap());
            p.git(&["init", "-q", "-b", "main"], NORA, 0);
            p.git(&["config", "user.name", NORA.0], NORA, 0);
            p.git(&["config", "user.email", NORA.1], NORA, 0);
            p.git(&["config", "commit.gpgsign", "false"], NORA, 0);
            p.git(&["config", "core.autocrlf", "false"], NORA, 0);
            p
        }

        fn git(&self, args: &[&str], who: (&str, &str), days: i64) {
            let when = jiff::Timestamp::now().as_second() - days * 86_400;
            let out = vyron_git::command(&self.0)
                .unwrap()
                .args(args)
                .env("GIT_AUTHOR_NAME", who.0)
                .env("GIT_AUTHOR_EMAIL", who.1)
                .env("GIT_AUTHOR_DATE", format!("{when} +0000"))
                .env("GIT_COMMITTER_NAME", who.0)
                .env("GIT_COMMITTER_EMAIL", who.1)
                .env("GIT_COMMITTER_DATE", format!("{when} +0000"))
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        /// Commits everything, `days` ago.
        fn commit(&self, who: (&str, &str), days: i64) {
            self.git(&["add", "-A"], who, days);
            self.git(&["commit", "-q", "-m", "a commit"], who, days);
        }

        fn read(&self, scope: Scope) -> Reading {
            self.read_in("", scope)
        }

        fn read_in(&self, folder: &str, scope: Scope) -> Reading {
            let no = AtomicBool::new(false);
            let root = self.0.join(folder);
            read(
                &root,
                &Exclude::default(),
                scope,
                Around::default(),
                None,
                &no,
            )
            .unwrap()
            .unwrap()
        }

        /// The health the project has now, as its screen gives it.
        fn health(&self) -> (u8, Vec<Step>) {
            let no = AtomicBool::new(false);
            let h = health::scan(&self.0, &Exclude::default(), None, None, Vec::new(), &no);
            (h.score, h.steps)
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const ALL: Scope = Scope::Commit {
        staged: false,
        amend: false,
    };

    fn lines(n: usize, word: &str) -> String {
        (0..n).map(|i| format!("{word} {i}\n")).collect()
    }

    /// Bob is gone and knew `src/old.rs`; Ada alone knows `src/ada.rs`;
    /// `src/cart.rs` changes often and has a test.
    fn team(name: &str) -> Project {
        let p = Project::new(name);
        p.write("src/old.rs", &lines(80, "// old"));
        p.write("README.md", "Shop\n");
        p.commit(BOB, 400);
        p.write("src/ada.rs", &lines(60, "// ada"));
        p.write("tests/cart_test.rs", "// the tests of the cart\n");
        p.commit(ADA, 40);
        for i in 0..10 {
            p.write("src/cart.rs", &lines(320 + i, "// cart"));
            p.commit(if i % 2 == 0 { NORA } else { ADA }, 30 - i as i64);
        }
        p
    }

    fn score(h: &Health) -> (u8, Vec<Step>) {
        (h.score, h.steps.clone())
    }

    fn get<'a>(u: &'a Understood, file: &str) -> &'a Touched {
        u.files.iter().find(|f| f.file == Path::new(file)).unwrap()
    }

    #[test]
    fn says_what_the_next_commit_touches_and_what_the_score_becomes() {
        let p = team("change-commit");
        let before = p.health();
        assert_eq!(p.read(ALL).change, None, "nothing changed yet");
        p.write("src/old.rs", &lines(83, "// old"));
        p.write("src/ada.rs", &lines(61, "// ada"));
        p.write("src/cart.rs", &lines(340, "// cart"));
        p.write("README.md", "Shop\nOpen\n");
        // vyron:allow-secret would hide it: written in two parts instead.
        let key = format!("let k = \"AKIA{}\";\n", "Z7Q2M4K9W1X8B3N6");
        p.write("src/pay.rs", &key);

        let c = p.read(ALL).change.unwrap();
        assert_eq!((c.files.len(), c.others, c.count()), (4, 1, 5));
        assert_eq!((c.added, c.removed), (3 + 1 + 11 + 1 + 1, 0));
        // Those to look at first come first.
        assert_eq!(c.files[0].file, Path::new("src/old.rs"));
        assert_eq!(c.files[0].known, Known::Lost(vec!["Bob".into()]));
        assert_eq!(c.files[0].tests, Tests::Nothing);
        let cart = get(&c, "src/cart.rs");
        assert!(cart.hot);
        assert_eq!((cart.commits, cart.lines), (10, 340));
        assert_eq!(cart.known, Known::Fine);
        assert_eq!(
            cart.tests,
            Tests::Found {
                own: false,
                files: vec!["tests/cart_test.rs".into()]
            }
        );
        assert_eq!(get(&c, "src/ada.rs").known, Known::Alone("Ada".into()));
        assert_eq!(get(&c, "src/pay.rs").known, Known::Fine);
        assert_eq!(c.secrets.len(), 1);
        assert_eq!(c.secrets[0].file, Path::new("src/pay.rs"));
        assert!(!c.secrets[0].preview.contains("M4K9W1X8"));

        // The scores are those of the screen, before and once committed.
        assert_eq!(score(&c.before), before);
        assert!(c.new_steps().any(|s| s.kind == Kind::Secrets));
        assert!(c.after.score < c.before.score);
        p.commit(NORA, 0);
        assert_eq!(score(&c.after), p.health());
        // The history kept is used again only for the same commit.
        assert_eq!(p.read(ALL).change, None);
    }

    #[test]
    fn a_change_can_settle_things_too() {
        let p = Project::new("change-settle");
        let key = format!("let k = \"AKIA{}\";\n", "Z7Q2M4K9W1X8B3N6");
        p.write("src/pay.rs", &key);
        p.write("src/gone.rs", &lines(5, "// x"));
        p.write("src/name.rs", &lines(30, "// name"));
        p.commit(NORA, 3);
        // The secret only moves: not a new one.
        p.write("src/pay.rs", &format!("// moved\n{key}"));
        let c = p.read(ALL).change.unwrap();
        assert_eq!(c.secrets, []);
        assert_eq!(c.before.score, c.after.score);
        p.write("src/pay.rs", "// from the environment\n");
        std::fs::remove_file(p.0.join("src/gone.rs")).unwrap();
        p.git(&["mv", "src/name.rs", "src/title.rs"], NORA, 0);
        p.git(&["add", "-A"], NORA, 0);
        let staged = Scope::Commit {
            staged: true,
            amend: false,
        };
        let c = p.read(staged).change.unwrap();
        assert_eq!(
            c.settled().map(|s| s.kind).collect::<Vec<_>>(),
            [Kind::Secrets]
        );
        assert_eq!(c.after.score, c.before.score + 25);
        assert!(get(&c, "src/gone.rs").gone);
        assert_eq!(get(&c, "src/gone.rs").tests, Tests::NotAsked);
        // Renamed, it keeps what was known of it.
        assert_eq!(get(&c, "src/title.rs").commits, 1);
        assert!(!get(&c, "src/title.rs").gone);
        assert!(!c.files.iter().any(|f| f.file.ends_with("name.rs")));
        p.commit(NORA, 0);
        assert_eq!(score(&c.after), p.health());
    }

    #[test]
    fn only_what_is_staged_counts_when_something_is() {
        let p = team("change-staged");
        p.write("src/cart.rs", &lines(335, "// cart"));
        p.git(&["add", "-A"], NORA, 0);
        p.write("src/cart.rs", &lines(900, "// cart"));
        p.write("src/old.rs", "// not staged\n");
        let scope = |amend| Scope::Commit {
            staged: true,
            amend,
        };
        let c = p.read(scope(false)).change.unwrap();
        assert_eq!(c.count(), 1);
        assert_eq!((c.files[0].lines, c.files[0].added), (335, 6));
        let commits = |h: &Health, file: &str| {
            let spot = h.spots.iter().find(|s| s.file == file).unwrap();
            spot.commits
        };
        assert_eq!(commits(&c.before, "src/cart.rs"), 10);
        assert_eq!(commits(&c.after, "src/cart.rs"), 11);
        // Replacing the last commit, it does not change once more.
        let c = p.read(scope(true)).change.unwrap();
        assert_eq!(commits(&c.after, "src/cart.rs"), 10);
    }

    #[test]
    fn a_file_that_usually_goes_along_is_missed() {
        let p = Project::new("change-usual");
        for i in 0..8 {
            p.write("app/fr.toml", &lines(5 + i, "fr"));
            p.write("app/en.toml", &lines(5 + i, "en"));
            p.write("other/es.toml", &lines(5 + i, "es"));
            p.commit(NORA, 30 - i as i64);
        }
        p.write("app/fr.toml", &lines(40, "fr"));
        let named = |r: Reading| -> Vec<(String, usize, usize, bool)> {
            let all = r.change.unwrap().usual;
            all.into_iter()
                .map(|u| {
                    let file = u.file.to_str().unwrap().replace('\\', "/");
                    (file, u.times, u.of, u.waiting)
                })
                .collect()
        };
        let one = |f: &str, n, waiting| (f.to_owned(), n, n, waiting);
        assert_eq!(
            named(p.read(ALL)),
            [one("app/en.toml", 8, false), one("other/es.toml", 8, false)]
        );
        // Of the folder opened only, by its name there.
        assert_eq!(named(p.read_in("app", ALL)), [one("en.toml", 8, false)]);
        // Changed, but not in what is about to be committed.
        p.git(&["add", "-A"], NORA, 0);
        p.write("app/en.toml", &lines(40, "en"));
        let staged = Scope::Commit {
            staged: true,
            amend: false,
        };
        assert_eq!(
            named(p.read(staged)),
            [one("app/en.toml", 8, true), one("other/es.toml", 8, false)]
        );
        // The commit it replaces does not count, and its files are there.
        p.write("app/en.toml", &lines(41, "en"));
        p.commit(NORA, 0);
        p.write("app/fr.toml", &lines(41, "fr"));
        let amend = Scope::Commit {
            staged: false,
            amend: true,
        };
        assert_eq!(named(p.read(amend)), [one("other/es.toml", 8, false)]);
        // A file removed for good is not asked for.
        p.git(&["rm", "-q", "other/es.toml"], NORA, 0);
        p.commit(NORA, 0);
        p.write("app/fr.toml", &lines(42, "fr"));
        assert_eq!(named(p.read(ALL)), []);
    }

    #[test]
    fn a_branch_is_compared_with_where_it_left() {
        let p = team("change-branch");
        let before = p.health();
        assert_eq!(p.read(Scope::Branch).fork, None);
        p.git(&["switch", "-q", "-c", "old"], NORA, 0);
        for i in 0..5 {
            p.write("src/old.rs", &lines(200 + i * 50, "// rewritten"));
            p.commit(if i % 2 == 0 { NORA } else { ADA }, 5 - i as i64);
        }
        let r = p.read(Scope::Branch);
        let fork = r.fork.unwrap();
        assert_eq!((fork.from.as_str(), fork.commits), ("main", 5));
        let c = r.change.unwrap();
        assert_eq!(c.files.len(), 1);
        // Hot by this branch alone, and known by nobody before it.
        assert!(c.files[0].hot);
        assert_eq!(c.files[0].known, Known::Lost(vec!["Bob".into()]));
        assert_eq!(score(&c.before), before);
        assert_eq!(score(&c.after), p.health());
        assert_eq!(
            c.settled().map(|s| s.kind).collect::<Vec<_>>(),
            [Kind::Lost]
        );
        // The next commit is another change.
        assert_eq!(p.read(ALL).change, None);
        assert!(p.read(ALL).fork.is_some());
    }

    const STAGED: Scope = Scope::Commit {
        staged: true,
        amend: false,
    };

    #[test]
    fn a_new_secret_that_starts_like_an_old_one_is_said() {
        let p = Project::new("change-alike");
        let live = |end: &str| format!("let k = \"sk_live_{end}\";\n");
        let key = |body: &str| {
            let kind = "PRIVATE KEY";
            format!("-----BEGIN {kind}-----\n{body}\n-----END {kind}-----\n")
        };
        p.write("src/pay.rs", &live("4eC39HqLyjWDarjtT1zdp7dc"));
        p.write("key.pem", &key("MIIEvQIBADANBgkqhkiG9w0BAQEFAASC"));
        p.commit(NORA, 3);
        p.write("src/pay.rs", &live("9zB71KmQwRtYv5NcXs2Lp8Gh"));
        p.write("key.pem", &key("MIIEvAIBADANBgkqhkiG9w0BAQEFAASD"));
        let c = p.read(ALL).change.unwrap();
        let found: Vec<_> = c.secrets.iter().map(|s| s.file.clone()).collect();
        assert_eq!(found, [Path::new("key.pem"), Path::new("src/pay.rs")]);
        // Moved whole to other files, they are not new.
        p.write("src/pay.rs", "// from the environment\n");
        p.write("src/keys.rs", &live("4eC39HqLyjWDarjtT1zdp7dc"));
        std::fs::remove_file(p.0.join("key.pem")).unwrap();
        p.write("old.pem", &key("MIIEvQIBADANBgkqhkiG9w0BAQEFAASC"));
        assert_eq!(p.read(ALL).change.unwrap().secrets, []);
        // Nor is one whose neighbours change: its certificate, renewed.
        let with = |after: &str| format!("{}{after}\n", key("MIGHAgEAMBMGByqGSM49AgEGCCqGSM49"));
        let line = |after: &str| {
            let one = key("MC4CAQAwBQYDK2VwBCIEIFx9LwQzR7").replace('\n', "\\n");
            format!("{{\"key\": \"{one}\", \"mail\": \"{after}\"}}\n")
        };
        p.write("deploy.pem", &with("first"));
        p.write("account.json", &line("first"));
        p.commit(NORA, 0);
        p.write("deploy.pem", &with("second"));
        p.write("account.json", &line("second"));
        let c = p.read(ALL).change.unwrap();
        assert_eq!((c.count(), c.secrets), (2, vec![]));
    }

    #[test]
    fn a_test_that_is_not_in_the_change_is_not_said() {
        let p = Project::new("change-left-out");
        p.write("src/cart.py", "a = 1\n");
        p.write("src/shop.rs", "// shop\n");
        p.commit(NORA, 3);
        p.write("src/cart.py", "a = 2\n");
        p.write("src/shop.rs", "// the shop\n");
        p.git(&["add", "-A"], NORA, 0);
        p.write("tests/test_all.py", "import cart\n");
        p.write("src/shop.rs", "// the shop\n#[cfg(test)]\nmod tests {}\n");
        let c = p.read(STAGED).change.unwrap();
        assert_eq!(get(&c, "src/cart.py").tests, Tests::Nothing);
        assert_eq!(get(&c, "src/shop.rs").tests, Tests::Nothing);
        p.git(&["add", "-A"], NORA, 0);
        let c = p.read(STAGED).change.unwrap();
        let found = |own, files: &[&str]| Tests::Found {
            own,
            files: files.iter().map(PathBuf::from).collect(),
        };
        assert_eq!(
            get(&c, "src/cart.py").tests,
            found(false, &["tests/test_all.py"])
        );
        assert_eq!(get(&c, "src/shop.rs").tests, found(true, &[]));
    }

    #[test]
    fn a_line_added_that_no_test_runs_is_told() {
        let p = Project::new("change-lines");
        p.write("shop.py", "def adds():\n    return 1\n");
        p.commit(NORA, 3);
        let text = "import os\n\ndef adds():\n    return 1\n\ndef takes():\n    return 2\n";
        p.write("shop.py", text);
        p.write("tests/test_shop.py", "import shop\nshop.adds()\n");
        // The second one is never called.
        let shop = [(1, true), (3, true), (4, true), (6, true), (7, false)];
        let tests = [(1, true), (2, false)];
        let measured = |last: &[(usize, bool)]| {
            let shop = Lines::new(text, &last.iter().copied().collect());
            let tests = Lines::new("import shop\nshop.adds()\n", &tests.into());
            let files = [("shop.py", shop), ("tests/test_shop.py", tests)];
            let files = files.map(|(file, lines)| (file.to_owned(), lines));
            Some(Arc::new(Covered {
                files: files.into(),
                ..Covered::default()
            }))
        };
        let change = |covered| {
            let around = Around {
                covered,
                ..Around::default()
            };
            let (none, no) = (Exclude::default(), AtomicBool::new(false));
            let read = read(&p.0, &none, ALL, around, None, &no).unwrap();
            read.unwrap().change.unwrap()
        };
        let told = |never: &[usize], tried| {
            Some(Ran {
                never: never.to_vec(),
                tried,
            })
        };
        assert_eq!(get(&change(None), "shop.py").ran, None);
        let c = change(measured(&shop));
        assert_eq!(get(&c, "shop.py").ran, told(&[7], 2), "not the old ones");
        assert_eq!(get(&c, "tests/test_shop.py").ran, None);
        assert_eq!(get(&c, "shop.py").weight(), 2);
        let c = change(measured(&shop[..4]));
        assert_eq!(get(&c, "shop.py").ran, told(&[], 2));
        // Written again since the measure: nothing is known of it.
        p.write("shop.py", &text.replace("return 2", "return 3"));
        let c = change(measured(&shop));
        assert_eq!(get(&c, "shop.py").ran, told(&[], 2));
    }

    #[test]
    fn a_merge_under_way_brings_the_commits_of_the_other_branch() {
        let p = team("change-merge");
        p.git(&["switch", "-q", "-c", "side", "HEAD~2"], NORA, 0);
        for i in 0..4 {
            p.write("src/side.rs", &lines(300 + i, "// side"));
            p.commit(ADA, 200 - i as i64);
        }
        p.git(&["switch", "-q", "main"], NORA, 0);
        p.git(&["merge", "-q", "--no-commit", "side"], NORA, 0);
        let c = p.read(STAGED).change.unwrap();
        // Written by Ada, not by who merges.
        p.commit(NORA, 0);
        assert_eq!(score(&c.after), p.health());
        // Nor by who completes the merge.
        p.write("README.md", "Shop\nOpen\n");
        p.write("src/side.rs", &lines(310, "// side"));
        p.git(&["add", "-A"], NORA, 0);
        let amend = Scope::Commit {
            staged: true,
            amend: true,
        };
        let c = p.read(amend).change.unwrap();
        p.git(&["commit", "-q", "--amend", "--no-edit"], NORA, 0);
        assert_eq!(score(&c.after), p.health());
    }

    #[test]
    fn what_is_not_in_the_change_is_read_as_committed() {
        let p = team("change-aside");
        let clean = p.health();
        p.git(&["switch", "-q", "-c", "cart"], NORA, 0);
        p.write("src/new.rs", "// new\n");
        p.commit(NORA, 0);
        let branch = p.health();
        let key = format!("let k = \"AKIA{}\";\n", "Z7Q2M4K9W1X8B3N6");
        p.write("src/pay.rs", &key);
        p.write("src/cart.rs", &format!("{}{key}", lines(900, "// cart")));
        let c = p.read(Scope::Branch).change.unwrap();
        assert_eq!(score(&c.before), clean);
        assert_eq!(score(&c.after), branch, "a secret not committed");
        // The next commit starts from where the branch ends.
        assert_eq!(score(&p.read(ALL).change.unwrap().before), branch);
        p.write("src/other.rs", "// other\n");
        p.git(&["add", "src/other.rs"], NORA, 0);
        let c = p.read(STAGED).change.unwrap();
        assert_eq!(c.count(), 1);
        assert_eq!(score(&c.before), branch);
        assert!(c.after.steps.iter().all(|s| s.kind != Kind::Secrets));
    }

    #[test]
    fn a_file_git_forgets_but_that_stays_settles_nothing() {
        let p = Project::new("change-forgotten");
        let key = format!("k = \"AKIA{}\"\n", "Z7Q2M4K9W1X8B3N6");
        p.write("config.py", &key);
        p.write("src/a.py", "a = 1\n");
        p.commit(NORA, 3);
        p.write(".gitignore", "config.py\n");
        p.git(&["rm", "-q", "--cached", "config.py"], NORA, 0);
        p.git(&["add", "-A"], NORA, 0);
        let c = p.read(STAGED).change.unwrap();
        assert!(get(&c, "config.py").gone);
        assert_eq!(c.settled().count(), 0);
        p.git(&["commit", "-q", "-m", "forget"], NORA, 0);
        assert_eq!(c.after.score, p.health().0);
    }

    #[test]
    fn a_file_emptied_or_become_a_text_is_not_removed() {
        let p = Project::new("change-emptied");
        p.write("src/a.py", "a = 1\n");
        p.write("src/b.py", &lines(30, "# b"));
        p.commit(NORA, 3);
        p.write("src/a.py", "");
        p.git(&["mv", "src/b.py", "src/b.txt"], NORA, 0);
        p.git(&["add", "-A"], NORA, 0);
        let c = p.read(STAGED).change.unwrap();
        for file in ["src/a.py", "src/b.txt"] {
            let f = get(&c, file);
            assert!(!f.gone, "{file}");
            assert_eq!((f.lines, &f.tests), (0, &Tests::NotAsked), "{file}");
        }
    }

    #[test]
    fn the_rest_of_the_repository_does_not_hide_the_project() {
        let p = Project::new("change-many");
        p.write("web/cart.py", "a = 1\n");
        p.write("web/away.py", &lines(30, "# away"));
        p.commit(NORA, 3);
        for i in 0..MOST_FILES + 1 {
            p.write(&format!("api/{i}.txt"), "x\n");
        }
        let r = p.read_in("web", ALL);
        assert_eq!((r.change, r.outside), (None, MOST_FILES + 1));
        p.write("web/cart.py", "a = 2\nb = 3\n");
        let r = p.read_in("web", ALL);
        let c = r.change.unwrap();
        assert_eq!((c.count(), c.cut, r.outside), (1, false, MOST_FILES + 1));
        // Moved out of the project, a file is removed from it.
        p.git(&["mv", "web/away.py", "api/away.py"], NORA, 0);
        let c = p.read_in("web", STAGED).change.unwrap();
        let away = get(&c, "away.py");
        assert_eq!((away.gone, away.added, away.removed), (true, 0, 30));
        assert_eq!((c.added, c.removed), (0, 30));
        // The whole repository is cut, and says it.
        let c = p.read(ALL).change.unwrap();
        assert!(c.cut);
        assert_eq!(c.count(), MOST_FILES);
    }

    #[test]
    fn names_given_to_people_since_are_read_again() {
        let p = team("change-mailmap");
        p.write("src/cart.rs", "// short\n");
        let no = AtomicBool::new(false);
        let ask = |kept| {
            read(&p.0, &Exclude::default(), ALL, Around::default(), kept, &no)
                .unwrap()
                .unwrap()
        };
        let first = ask(None);
        p.write(
            ".mailmap",
            "Nora Petit <nora@example.com> <ada@example.com>\n",
        );
        // Committed or not.
        let second = ask(Some(first.history.clone()));
        p.commit(NORA, 0);
        p.write("src/cart.rs", "// shorter\n");
        let third = ask(Some(first.history.clone()));
        for reading in [second, third] {
            let ada = |c: &&Contribution| c.email == "ada@example.com";
            assert!(first.history.commits.iter().any(|c| ada(&c)));
            assert!(!reading.history.commits.iter().any(|c| ada(&c)));
        }
    }

    #[test]
    fn a_project_in_a_folder_of_its_repository_is_read_alone() {
        let p = Project::new("change-folder");
        p.write("shop/src/cart.py", "a = 1\n");
        p.write("other/x.py", "b = 1\n");
        p.commit(NORA, 3);
        p.write("other/x.py", "b = 2\n");
        assert_eq!(p.read_in("shop", ALL).change, None);
        p.write("shop/src/cart.py", "a = 2\n");
        p.write("shop/src/test_cart.py", "import cart\n");
        let c = p.read_in("shop", ALL).change.unwrap();
        assert_eq!((c.count(), c.added, c.removed), (2, 2, 1));
        let cart = get(&c, "src/cart.py");
        assert_eq!(cart.commits, 1);
        assert!(matches!(&cart.tests, Tests::Found { own: false, files } if files.len() == 1));
        assert_eq!(get(&c, "src/test_cart.py").tests, Tests::NotAsked);
    }

    #[test]
    fn the_history_is_kept_for_the_same_commit() {
        let p = team("change-kept");
        let no = AtomicBool::new(false);
        let ask = |kept| {
            read(&p.0, &Exclude::default(), ALL, Around::default(), kept, &no)
                .unwrap()
                .unwrap()
        };
        p.write("src/cart.rs", "// short\n");
        let first = ask(None);
        let again = ask(Some(first.history.clone()));
        assert!(Arc::ptr_eq(&first.history, &again.history));
        assert_eq!(
            score(&first.change.unwrap().after),
            score(&again.change.unwrap().after)
        );
        p.commit(NORA, 0);
        p.write("src/cart.rs", "// shorter\n");
        let later = ask(Some(again.history.clone()));
        assert!(!Arc::ptr_eq(&later.history, &again.history));
        // Completed, it is what reading it whole gives; back too.
        let sorted = |h: &History| {
            let mut all: Vec<String> = h.commits.iter().map(|c| format!("{c:?}")).collect();
            all.sort();
            (h.head.clone(), all)
        };
        assert_eq!(later.history.commits.len(), again.history.commits.len() + 1);
        assert_eq!(sorted(&later.history), sorted(&ask(None).history));
        p.git(&["stash", "-q"], NORA, 0);
        p.git(&["switch", "-q", "-c", "aside", "HEAD~3"], NORA, 0);
        p.write("src/old.rs", "// aside\n");
        p.commit(ADA, 0);
        p.write("src/old.rs", "// again\n");
        let aside = ask(Some(later.history.clone()));
        assert_eq!(sorted(&aside.history), sorted(&ask(None).history));
        // A name changed since: read whole, not guessed.
        p.write(".mailmap", "Ada Lovelace <ada@example.com>\n");
        p.git(&["switch", "-q", "-f", "main"], NORA, 0);
        let renamed = ask(Some(aside.history.clone()));
        if let Some(change) = &renamed.change {
            assert!(change.count() > 0);
        }
        assert_eq!(sorted(&renamed.history), sorted(&ask(None).history));
        // Told to stop, it says nothing.
        let stop = AtomicBool::new(true);
        let none = read(
            &p.0,
            &Exclude::default(),
            ALL,
            Around::default(),
            None,
            &stop,
        );
        assert!(none.unwrap().is_none());
    }

    #[test]
    fn a_test_is_found_by_what_it_uses_or_by_its_name() {
        let code: Vec<(PathBuf, usize)> = [
            "a/src/config.ts",
            "a/tests/config.test.ts",
            "b/src/config.ts",
            "b/src/index.ts",
            "b/tests/index.test.ts",
            "java/Cart.java",
            "java/CartTest.java",
            "java/Latest.java",
            "java/La.java",
            "go/cart.go",
            "go/cart_test.go",
            "go/total.go",
            "go/alone/x.go",
            "ng/cart.ts",
            "ng/cart.service.ts",
            "ng/cart.service.spec.ts",
            "py/utils.py",
            "py/tests/utils.py",
            "js/config.js",
            "js/tests/fixtures/config.js",
            "js/shop.js",
            "js/__tests__/shop.js",
            "rust/src/radar.rs",
            "rust/src/test_radar.rs",
            "rust/tests/test_radar.rs",
            "sh/cart.sh",
            "sh/till.sh",
            "sh/tests/cart.bats",
        ]
        .iter()
        .map(|f| (PathBuf::from(f), 1))
        .collect();
        let graph = Graph {
            left_out: 0,
            nodes: ["b/src/index.ts", "b/tests/index.test.ts", "b/src/config.ts"]
                .iter()
                .map(|f| crate::graph::Node {
                    file: f.into(),
                    lines: 1,
                })
                .collect(),
            edges: vec![(1, 0), (0, 2)],
        };
        let t = TestsByFile::of(&graph, &code, &HashSet::new());
        let of = |f: &str| match t.tests_of(Path::new(f), false) {
            Tests::Found { own: false, files } => files[0].to_string_lossy().into_owned(),
            other => format!("{other:?}"),
        };
        assert_eq!(of("a/src/config.ts"), "a/tests/config.test.ts");
        // The test of the other package is not its own; nor is a file that
        // is not a test and uses it.
        assert_eq!(of("b/src/config.ts"), "Nothing");
        assert_eq!(of("b/src/index.ts"), "b/tests/index.test.ts");
        assert_eq!(of("java/Cart.java"), "java/CartTest.java");
        assert_eq!(of("java/La.java"), "Nothing");
        assert_eq!(of("go/cart.go"), "go/cart_test.go");
        assert_eq!(of("go/cart_test.go"), "NotAsked");
        // In Go, a test is that of its whole folder.
        assert_eq!(of("go/total.go"), "go/cart_test.go");
        assert_eq!(of("go/alone/x.go"), "Nothing");
        assert_eq!(of("ng/cart.service.ts"), "ng/cart.service.spec.ts");
        assert_eq!(of("ng/cart.ts"), "Nothing");
        // What the tests share or read is not a test.
        assert_eq!(of("py/utils.py"), "Nothing");
        assert_eq!(of("js/config.js"), "Nothing");
        assert_eq!(of("js/shop.js"), "js/__tests__/shop.js");
        assert_eq!(of("site/page.css"), "NotAsked");
        assert_eq!(of("rust/src/radar.rs"), "rust/tests/test_radar.rs");
        assert_eq!(of("rust/src/test_radar.rs"), "Nothing");
        // A script is not asked for tests, but those it has are said.
        assert_eq!(of("sh/cart.sh"), "sh/tests/cart.bats");
        assert_eq!(of("sh/till.sh"), "NotAsked");
        assert_eq!(of("sh/tests/cart.bats"), "NotAsked");
    }
}
