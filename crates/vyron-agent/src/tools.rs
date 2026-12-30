//! What the agent does in the project: list, read, search, edit, write and
//! delete files, run a command. Every path stays in the project, and every
//! file is kept as it was before its first change, to be undone.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vyron_core::process::{self, Ended, Order, Outputs, Room, Runs, Step, written_for};
use vyron_core::script;
use vyron_core::search::Query;
use vyron_filesystem::copies::{self, Keeper};
use vyron_filesystem::inside::{self, Outside};
use vyron_filesystem::text::decode;
use vyron_filesystem::toolchain;
use vyron_filesystem::{Away, By, Changes, Door, Encoding, Exclude, LineEnding};
use vyron_git::online::Pointer;
use vyron_platform_core::TaskId;
use vyron_security::secrets::DOTS;
use vyron_security::veil::Known;

use crate::aside::Aside;
use crate::behind::{Behind, Start};
use crate::claims::{Claim, Queue, Taken};
use crate::door::Part;
use crate::lookup::{self, Ask, Lookup, Place};
use crate::rule::{Backup, InMission, Kind, Reach, Specialty, Wish};
use crate::semantic::{self, Semantic};
use crate::speed::{self, Moved, Times};
use crate::verdict::{Given, Unchecked, Verdict, Where, Witness};
use crate::{Autonomy, Permit};
use vyron_core::short::ends;
use vyron_understand::symbols::{self, Symbol};

pub use vyron_core::short::shorten;

mod absent;
mod changed;
mod planned;
mod to_lose;
mod uses;
mod work;
mod written;

pub(crate) use changed::Which;
pub(crate) use inside::is_git_folder;
pub use planned::{NotReverted, Planned, revert};
pub(crate) use planned::{is_there, kept_as_private, mode_of, not_written};
pub(crate) use to_lose::{ToLose, is_built};

/// The largest file read, in bytes.
pub(crate) const MAX_READ: u64 = 4 * 1024 * 1024;
/// The most lines a read gives, when no range is asked.
const READ_LINES: usize = 400;
/// The most characters a read gives.
const READ_CHARS: usize = 24_000;
/// The most lines a search gives.
const SEARCH_HITS: usize = 80;
/// The pieces a semantic search shows.
const SEMANTIC_SHOWN: usize = 6;
/// The lines shown of each piece.
const SEMANTIC_LINES: usize = 14;
/// The most pieces the agent has read by the model of embeddings for one
/// question: nobody waits for a whole large project to be, nor pays for it,
/// without having asked.
const SEMANTIC_SENT: usize = 4_000;
/// The most symbols a listing gives.
const SYMBOL_HITS: usize = 80;
/// The most definitions shown with their lines.
const DEFINITIONS_SHOWN: usize = 5;
/// The lines shown from each definition.
const DEFINITION_LINES: usize = 12;
/// The most entries a listing gives.
const LIST_ENTRIES: usize = 300;
/// The most characters of what a command printed.
const OUTPUT_CHARS: usize = 10_000;

/// What the agent proposes for a file, when it writes nothing before the
/// person accepts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proposed {
    /// These bytes.
    Bytes(Vec<u8>),
    /// No file.
    Deleted,
}

/// A file the agent changed: as it was before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    /// The file, relative to the root of the project, with `/`.
    pub path: String,
    /// Its bytes before the first change; none if there was no file, and for
    /// a link or a file that is `lost`.
    pub before: Option<Vec<u8>>,
    /// The permissions it had, on Unix.
    pub mode: Option<u32>,
    /// Where it led, when the agent deleted a link: only the link went.
    pub link: Option<PathBuf>,
    /// There was a file, and its bytes are not here: too large, or not to be
    /// read. It cannot be undone, and it is not a file the agent made.
    pub lost: bool,
    /// What the agent proposes, while the disk has not changed yet: the
    /// person reviews it first. None once it is on the disk.
    pub proposed: Option<Proposed>,
}

impl Change {
    /// Whether the agent made the file: nothing was there.
    pub fn made(&self) -> bool {
        self.before.is_none() && self.link.is_none() && !self.lost
    }

    /// Its text before the first change.
    pub fn before_text(&self) -> Option<String> {
        self.before
            .as_deref()
            .map(|b| decode(b).map_or_else(|_| String::new(), |d| d.text))
    }
}

/// Makes room for a file where a folder is, if there is no file in it: a
/// file that became a folder, then came back.
pub(crate) fn clear(path: &Path) -> std::io::Result<()> {
    fn empty(folder: &Path) -> std::io::Result<bool> {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() || !empty(&entry.path())? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) && empty(path)? {
        std::fs::remove_dir_all(path)?;
    }
    Ok(())
}

/// The bytes of a file, or none when there is no file there. One that is
/// there and cannot be read is an error: taken for no file, it would be
/// written over.
fn bytes_of(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let error = match std::fs::read(path) {
        Ok(bytes) => return Ok(Some(bytes)),
        Err(error) => error,
    };
    match std::fs::symlink_metadata(path) {
        // A folder is no file: see `clear`.
        Ok(there) if there.is_dir() => Ok(None),
        // A link that leads nowhere, among others.
        Ok(_) => Err(error),
        Err(e) if matches!(e.kind(), NotFound | NotADirectory) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A file as it is on the disk: not there, or a print of its bytes. Kept
/// once VYRON wrote it, it tells later whether anybody changed it since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnDisk {
    /// There is no file.
    Gone,
    /// There is one: the SHA-256 of its bytes.
    Bytes([u8; 32]),
}

impl OnDisk {
    /// The file at `path`, now. One that cannot be read is an error, not a
    /// file that is not there.
    pub fn of(path: &Path) -> std::io::Result<OnDisk> {
        Ok(bytes_of(path)?.map_or(OnDisk::Gone, |bytes| OnDisk::of_bytes(&bytes)))
    }

    /// A file that holds these bytes.
    pub fn of_bytes(bytes: &[u8]) -> OnDisk {
        OnDisk::Bytes(Sha256::digest(bytes).into())
    }
}

/// What an agent never looks into: the names of the settings, and those no
/// project wants looked into.
pub(crate) fn excluded(names: &[String]) -> Exclude {
    let mut names = names.to_vec();
    names.extend(
        [
            ".git",
            "target",
            "node_modules",
            ".hg",
            ".svn",
            copies::FOLDER,
        ]
        .map(str::to_owned),
    );
    Exclude::new(&names)
}

/// The project, as the agent sees it.
pub struct Workspace {
    root: PathBuf,
    /// The root as the person opened it: through a link, or by a short name
    /// of Windows. The model may write its paths so.
    opened: PathBuf,
    exclude: Exclude,
    /// The files changed, as they were: in the order of their first change.
    /// Only what was changed, never what was about to.
    originals: BTreeMap<String, (usize, Change)>,
    /// The copies on the disk, made before a file is touched.
    copies: Keeper,
    /// The local history, when it is on: what is written goes there too.
    history: Option<PathBuf>,
    /// What VYRON runs: a command waits there for its turn.
    runs: Runs,
    /// What was written and not told yet.
    written: Changes,
    /// The project, when this is a copy of it: nothing done here changes it.
    copy_of: Option<PathBuf>,
    /// What it takes among the other agents of the project.
    claim: Option<Claim>,
    /// What keeps this copy as the project is.
    keeper: Option<Arc<Mutex<Aside>>>,
    /// What puts up the wall its commands run behind, where there is one.
    behind: Option<Behind>,
    /// Where its commands run, when it is not on this computer.
    elsewhere: Option<Arc<dyn Room>>,
    /// What this copy came without.
    apart: std::collections::HashSet<String>,
    /// The definitions of the project, read at the first question about
    /// them, then kept up to date with the changes of the agent.
    symbols: Option<Vec<Symbol>>,
    /// Which definition uses which, read at the first question too; read
    /// again after a change.
    code: Option<vyron_understand::code::Code>,
    /// The language servers of the editor, when it runs some.
    lookup: Option<Lookup>,
    /// The semantic search, when a model of embeddings is chosen.
    semantic: Option<Semantic>,
    /// What the tools of the project read besides it: the runs of the
    /// tests, the findings of the Dependency Guardian.
    sources: vyron_understand::brief::Sources,
    /// The files that are only online, and how their list writes the root.
    away: Option<(Arc<Away>, PathBuf)>,
    /// The changes wait for the person before they are written: they are
    /// kept here, the bytes of each file, or none for a file deleted.
    staged: Option<BTreeMap<String, Option<Vec<u8>>>>,
    /// How far the mission goes.
    reach: Reach,
    /// Its folders, as the disk calls them; none for the whole project.
    given: Option<Vec<String>>,
    /// What the team wrote down about the project (Project Memory).
    memory: Option<vyron_understand::memory::Memory>,
    /// The files whose entries of the memory were told, with their first
    /// reading.
    told: std::cell::RefCell<std::collections::HashSet<String>>,
    /// The secrets met since the task began: one read in a file is hidden in
    /// what a command prints later.
    known: std::cell::RefCell<Known>,
    /// The first run of each command of the tests, to compare the others
    /// with.
    tested: BTreeMap<String, vyron_understand::test_radar::Run>,
    /// The languages whose version, as the project asks for it, was told.
    versions_told: Vec<toolchain::Kit>,
    /// What is said of the work once it ends.
    seen: Witness,
    /// What was shown of the changes, for an agent that reviews them.
    reviewed: changed::Reviewed,
    /// What the scanner found, for an agent that answers for it.
    alerts: work::Alerted,
    /// The files whose place in the project was looked at.
    placed: std::collections::BTreeSet<String>,
    /// The agents that do the mission one after the other, when there are
    /// several.
    legs: Vec<Reach>,
    /// The one the mission is judged by, when it is not the last, and whether
    /// the last asks for something to be corrected.
    judged: Option<(Specialty, bool)>,
}

/// What a tool says when it may not start anything.
const NO_PERMIT: &str = "Nothing runs here: the person does not trust this project.";

impl Workspace {
    /// The project at `root`; `exclude` names what is never looked into.
    pub fn new(root: &Path, exclude: &[String]) -> Workspace {
        Workspace {
            root: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()),
            opened: root.to_path_buf(),
            exclude: excluded(exclude),
            originals: BTreeMap::new(),
            // Forgotten by whoever starts the task, the person is asked: no
            // file is lost.
            copies: Keeper::nowhere(),
            history: None,
            runs: Runs::default(),
            written: Changes::new(By::Agent),
            copy_of: None,
            claim: None,
            keeper: None,
            behind: None,
            elsewhere: None,
            apart: Default::default(),
            symbols: None,
            code: None,
            lookup: None,
            semantic: None,
            sources: Default::default(),
            away: None,
            staged: None,
            reach: Reach::at(Autonomy::Act),
            given: None,
            memory: None,
            told: Default::default(),
            // A command does not receive the keys of the person, but it can
            // read them in the variables of VYRON itself: they are known from
            // the start.
            known: crate::private_values(root).into(),
            tested: BTreeMap::new(),
            versions_told: Vec::new(),
            seen: Witness::default(),
            reviewed: Default::default(),
            alerts: Default::default(),
            placed: Default::default(),
            legs: Vec::new(),
            judged: None,
        }
    }

    /// This is a copy of the project at `project`, that came without what is
    /// `left`: what is done here is reviewed at the end, and nothing of it is
    /// copied before.
    pub(crate) fn set_copy_of(&mut self, project: &Path, left: impl Iterator<Item = String>) {
        self.apart = left.collect();
        // What the project holds is as secret here.
        self.known
            .borrow_mut()
            .merge(&crate::private_values(project));
        // The model may have read a whole path of it.
        self.opened = project.to_path_buf();
        self.copy_of = Some(project.to_path_buf());
    }

    /// Its part among the other agents of the project.
    pub(crate) fn set_claim(&mut self, claim: Option<Claim>, keeper: Option<Arc<Mutex<Aside>>>) {
        (self.claim, self.keeper) = (claim, keeper);
    }

    /// Takes a file it is about to change: another agent may have it, and is
    /// waited for. When it waited, the files that are not as it read them any
    /// more.
    pub(crate) fn take(
        &mut self,
        rel: &str,
        cancel: &AtomicBool,
        waits: &mut dyn FnMut(Queue),
    ) -> Result<Option<Vec<String>>, String> {
        let Some(claim) = &self.claim else {
            return Ok(None);
        };
        let bytes = |ws: &Workspace| ws.current(&ws.root.join(rel), rel);
        let before = bytes(self);
        match claim.take(rel, cancel, waits) {
            Taken::Now => Ok(None),
            Taken::Stopped => Err("Stopped.".into()),
            Taken::Never(by) => Err(format!(
                "Another agent works on {rel}, and waits for a file that you changed: \"{by}\". You cannot change {rel} in this mission. Do not try again: finish what does not need it, and say in the summary what is left to do."
            )),
            Taken::Later => {
                let mut changed = Vec::new();
                if let Some(keeper) = &self.keeper {
                    let mut keeper = keeper.lock().unwrap_or_else(|e| e.into_inner());
                    changed = keeper.catch_up(cancel).map_err(|_| {
                        format!("Another agent had {rel}, and the copy could not follow what it wrote: do not change it, and say so in the summary.")
                    })?;
                }
                self.forget_symbols();
                if self.keeper.is_none() && bytes(self) != before {
                    changed.push(rel.to_owned());
                }
                Ok(Some(changed))
            }
        }
    }

    /// Takes what a command changed, unless another agent has it.
    pub(crate) fn takes(&self, rel: &str) -> bool {
        self.claim.as_ref().is_none_or(|c| c.takes(rel))
    }

    /// The commands run behind a wall: they see and change nothing but this
    /// copy.
    pub(crate) fn set_behind(&mut self, behind: Behind) {
        self.behind = Some(behind);
    }

    /// Whether they do.
    pub(crate) fn is_walled(&self) -> bool {
        self.behind.is_some()
    }

    /// The commands run there, and not on this computer. For a copy, a place
    /// that has it: that of the project only has the project.
    pub(crate) fn set_elsewhere(&mut self, room: Option<Arc<dyn Room>>) {
        self.elsewhere = room;
    }

    /// No command runs any more: what they wrote is there to be read.
    pub(crate) fn no_more_commands(&mut self) {
        if let Some(room) = self.elsewhere.take().filter(|_| self.is_copy()) {
            room.over();
        }
    }

    /// Whether they do.
    pub(crate) fn is_elsewhere(&self) -> bool {
        self.elsewhere.is_some()
    }

    /// Where a program is, for the commands.
    fn place(&self, program: &str) -> Option<PathBuf> {
        let Some(room) = &self.elsewhere else {
            return script::place(program);
        };
        let asked = format!("command -v {program}");
        let stop = AtomicBool::new(false);
        let found = toolchain::answer(&asked, &self.root, &[], Some(room.clone()), &stop, &|| true);
        found.map(|path| PathBuf::from(path.trim()))
    }

    /// What is said of the programs, where the commands run.
    fn said_of_programs(&self, text: &str) -> String {
        match self.is_elsewhere() {
            true => text.replace("on this computer", "in the container of the project"),
            false => text.to_owned(),
        }
    }

    /// How a command starts here.
    fn start(&self, online: bool) -> Result<Start, String> {
        let behind = self.behind.as_ref();
        let here = || Start {
            room: self.elsewhere.clone(),
            ..Start::default()
        };
        behind.map_or_else(|| Ok(here()), |b| b.start(&self.root, online))
    }

    /// Whether this is a copy of the project.
    pub(crate) fn is_copy(&self) -> bool {
        self.copy_of.is_some()
    }

    /// Whether the project stays as it is until the person agrees: the
    /// changes are proposed, or made in a copy.
    pub(crate) fn is_reviewed(&self) -> bool {
        self.reviewing() || self.is_copy()
    }

    /// Where the files are copied before they are changed or deleted.
    pub fn set_copies(&mut self, copies: Keeper) {
        self.copies = copies;
    }

    /// What the window runs, for a command to wait for its turn.
    pub fn set_runs(&mut self, runs: Runs) {
        self.runs = runs;
    }

    /// What the window runs.
    pub(crate) fn runs(&self) -> &Runs {
        &self.runs
    }

    /// Where the versions of the files are kept, when the person wants it.
    pub fn set_history(&mut self, history: Option<PathBuf>) {
        self.history = history;
    }

    /// What was written since the last time, to be told.
    pub(crate) fn written(&mut self) -> Changes {
        std::mem::replace(&mut self.written, Changes::new(By::Agent))
    }

    /// The copies of the task.
    pub(crate) fn copies(&self) -> &Keeper {
        &self.copies
    }

    /// A text as the model may read it: its secrets hidden, and known from
    /// then on in all the task.
    pub(crate) fn hide(&self, text: &str) -> String {
        self.known.borrow_mut().hide(text, 0..text.len())
    }

    /// The pieces of texts as the model may read them, one after the other:
    /// the secrets are looked for in the whole texts.
    pub(crate) fn hide_parts(&self, parts: &[Part]) -> String {
        for part in parts {
            self.hide(part.whole());
        }
        let mut known = self.known.borrow_mut();
        let shown = parts.iter().map(|p| known.hide(p.whole(), p.piece()));
        shown.collect()
    }

    /// The secrets met so far.
    pub(crate) fn known(&self) -> Known {
        self.known.borrow().clone()
    }

    /// `count` lines of a text from the line `from` (from 0), as the model
    /// may read them: the secrets are looked for in all of it.
    fn hidden_lines(&self, text: &str, from: usize, count: usize) -> Vec<String> {
        let hidden = self.hide(text);
        let lines = hidden.lines().skip(from).take(count);
        lines.map(str::to_owned).collect()
    }

    /// Refuses a text that would put `••••` where a file has a secret: the
    /// model gives back what it was shown.
    fn keeps_secrets(&self, before: &str, after: &str) -> Result<(), String> {
        let dots = |text: &str| text.matches(DOTS).count();
        if dots(after) > dots(before) && self.hide(before) != before {
            return Err(HIDDEN.into());
        }
        Ok(())
    }

    /// `count` lines of a text from the line `from` (from 1), numbered, their
    /// secrets hidden, each cut at `most` characters.
    fn numbered(&self, text: &str, from: usize, count: usize, most: usize) -> String {
        self.hidden_lines(text, from - 1, count)
            .iter()
            .enumerate()
            .map(|(i, l)| format!("{:>5}  {}", from + i, shorten(l, most)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// What the team wrote down about the project: the entries pinned to a
    /// file come with its first reading.
    pub fn set_memory(&mut self, memory: vyron_understand::memory::Memory) {
        self.memory = Some(memory);
    }

    /// The command that runs the tests about a file, or every test when
    /// `path` is empty.
    pub fn test_command(&self, path: &str) -> Result<String, String> {
        let rel = if path.trim().is_empty() || path.trim() == "." {
            None
        } else {
            let (full, rel) = self.resolve(path)?;
            if !full.exists() {
                return Err(format!("{rel} does not exist"));
            }
            Some(rel)
        };
        let place = |program: &str| self.place(program);
        let rel = rel.as_deref();
        let (why, command) = written_for(self.elsewhere.clone(), || {
            let why = rel.and_then(|rel| crate::proof::shell::missing(&self.root, rel));
            (why, crate::proof::command_with(&self.root, rel, &place))
        });
        command.ok_or_else(|| {
            self.said_of_programs(why.unwrap_or("No way to run these tests was found in this project (Cargo, Rythme, Facile, Go, pytest, unittest, Jest, Vitest, bats): use run with the command it uses."))
        })
    }

    /// Why the tests about a file do not run on this computer, when what
    /// [`Workspace::test_command`] gives does without them.
    pub(crate) fn untested(&self, path: &str) -> Option<String> {
        let (_, rel) = self.resolve(path).ok()?;
        let place = |program: &str| self.place(program);
        crate::proof::shell::untested(&self.root, &rel, &place)
            .map(|why| self.said_of_programs(why))
    }

    /// Runs the tests: the run, and what the model is told of it, compared
    /// with the first run of the same command and with what Test Radar
    /// knows. The run joins the history of Test Radar. Refused without the
    /// `permit`, as [`Workspace::run`] is.
    pub(crate) fn run_tests(
        &mut self,
        command: &str,
        online: bool,
        permit: &Permit,
        cancel: &AtomicBool,
    ) -> Result<(vyron_understand::test_radar::Run, String), String> {
        if !permit.may_run() {
            return Err(NO_PERMIT.into());
        }
        self.may_run()?;
        let may = || permit.may_run();
        let (start, limit) = (self.start(online)?, crate::proof::LIMIT);
        let (run, late) = crate::proof::run(start, &self.root, command, &may, cancel, limit);
        self.seen.tested(&run);
        let text = crate::proof::report(&run, self.tested.get(command), &self.sources.runs, late);
        if !run.results.is_empty() && !cancel.load(Ordering::Relaxed) {
            // The checks of a script are no tests to follow from day to day.
            if let Some(tests) = crate::proof::shell::tests_of(&run) {
                // Those of a copy say nothing of the project.
                if let Some(h) = self.sources.history.as_ref().filter(|_| !self.is_copy()) {
                    // Test Radar loses one run: the work goes on without it.
                    let _ = h.add(&tests);
                }
                self.sources.runs.push(tests);
            }
            self.tested
                .entry(command.to_owned())
                .or_insert_with(|| run.clone());
        }
        Ok((run, text))
    }

    /// The version of a language that the project asks for, told once when a
    /// command of this language failed: it may be why. It is only read: to
    /// look for the one that is here would run a program that nobody agreed
    /// to.
    pub(crate) fn version_asked(&mut self, command: &str) -> Option<String> {
        let kit = toolchain::Kit::of_command(command)?;
        if self.versions_told.contains(&kit) {
            return None;
        }
        let needs = toolchain::needs(&self.root, &self.root, kit);
        let need = needs.first()?;
        self.versions_told.push(kit);
        Some(format!(
            "\n\nThe project asks for {} {} ({}). If the failure comes from another version here, \
             tell the person: do not change what the project asks for.",
            kit.name(),
            need.shown(),
            need.file.display()
        ))
    }

    /// Runs the tests once, for VYRON to compare: no model is told of them,
    /// and Test Radar does not keep them. Refused without the `permit`.
    pub(crate) fn run_tests_once(
        &self,
        command: &str,
        permit: &Permit,
        cancel: &AtomicBool,
    ) -> Result<(vyron_understand::test_radar::Run, bool), String> {
        if !permit.may_run() {
            return Err(NO_PERMIT.into());
        }
        let may = || permit.may_run();
        let (start, limit) = (self.start(false)?, crate::proof::LIMIT);
        Ok(crate::proof::run(
            start, &self.root, command, &may, cancel, limit,
        ))
    }

    /// Runs a command several times, and says how long it takes: what it was
    /// before the mission changed a file, too. Refused without the `permit`,
    /// as [`Workspace::run`] is.
    pub(crate) fn measure(
        &mut self,
        command: &str,
        online: bool,
        permit: &Permit,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let started = Instant::now();
        let (mut times, mut printed) = (Vec::new(), String::new());
        while times.len() < speed::RUNS {
            let left = limit.saturating_sub(started.elapsed());
            // The next one would be cut before its end.
            if times.last().is_some_and(|last| *last > left) {
                break;
            }
            let at = Instant::now();
            printed = self
                .run(command, online, permit, left, cancel)
                .map_err(|why| {
                    format!(
                        "Run {} of {} did not end well: nothing is measured.\n{why}",
                        times.len() + 1,
                        speed::RUNS
                    )
                })?;
            times.push(at.elapsed());
        }
        let runs = times.len();
        let Some(found) = Times::of(times).filter(|_| runs >= speed::LEAST) else {
            return Err(format!(
                "It takes too long: {runs} runs in {} s, and it takes {} to compare. Measure something shorter.",
                limit.as_secs(),
                speed::LEAST
            ));
        };
        let speed = self.seen.measured(command, found);
        let compared = match (speed.moved(), &speed.before) {
            (Some(moved), Some(before)) => {
                let said = match moved {
                    Moved::Faster => "Faster",
                    Moved::Slower => "Slower",
                    Moved::Alike => "No difference that can be told from chance",
                };
                format!("Before your changes: {}. {said}.\n", before.told())
            }
            _ if speed.after.is_some() => {
                "It was not measured before your changes: nothing to compare it with.\n".into()
            }
            _ => "This is what it takes before any change.\n".into(),
        };
        Ok(format!(
            "{runs} runs, the one in the middle: {}.\n{compared}The last one printed:\n{printed}",
            found.told()
        ))
    }

    /// A command that is no test is about to run.
    pub(crate) fn command_runs(&mut self) {
        self.seen.ran();
    }

    /// What is proved of these changes, and what is not. Blocks: it reads
    /// the files changed. `said`: what the agent says of its work.
    pub(crate) fn verdict(
        &self,
        changes: &[Change],
        said: Option<&str>,
        cancel: &AtomicBool,
    ) -> Verdict {
        let at = if self.is_copy() {
            Where::Copy
        } else if self.reviewing() {
            Where::Proposed
        } else {
            Where::Project
        };
        let mut verdict = crate::verdict::of(&self.root, at, changes, &self.seen);
        let (judged, again) = self.judged.unwrap_or((self.reach.specialty, false));
        verdict.given = self.given_back(judged, changes, said, cancel);
        if again {
            verdict.unchecked.push(Unchecked::ToCorrect);
        }
        if let Some(Given::Tests(_)) = verdict.given {
            verdict.expects_new_tests();
        }
        if let Some(Given::Documents(_) | Given::Release(_)) = verdict.given {
            // No test says anything of them, written or not.
            verdict
                .unchecked
                .retain(|what| *what != Unchecked::NotWritten);
        }
        let project = self.copy_of.as_deref().unwrap_or(&self.root);
        verdict
            .unchecked
            .extend(crate::verdict::forgotten(project, changes));
        verdict
    }

    /// How far the mission goes. What is out of its reach is refused here,
    /// where the act is done, whatever was asked before.
    pub fn set_reach(&mut self, reach: Reach) {
        let reach = reach.kept_to_its_work(self.is_copy());
        self.staged = (reach.level == Autonomy::Propose).then(BTreeMap::new);
        // As the disk calls them: a link or another case is no way out, nor
        // in. One that leads out of the project gives nothing.
        self.given = (!reach.folders.is_empty()).then(|| {
            reach
                .folders
                .iter()
                .filter_map(|f| self.behind(f))
                .collect()
        });
        self.reach = reach;
    }

    /// The agents that do the mission one after the other.
    pub(crate) fn set_legs(&mut self, legs: Vec<Reach>) {
        self.legs = legs;
    }

    /// Another agent of the mission starts. It finds what those before it
    /// wrote: in the copy, or among what is proposed.
    pub(crate) fn hand_to(&mut self, reach: Reach) {
        let proposed = self.staged.take();
        self.set_reach(reach);
        self.staged = match self.is_copy() {
            true => None,
            false => proposed.or(self.staged.take()),
        };
        self.reviewed = Default::default();
        self.alerts = Default::default();
    }

    /// What the agents of the mission changed so far. Blocks: in a copy, all
    /// its files are looked at.
    pub(crate) fn so_far(&self) -> Vec<Change> {
        let Some(keeper) = &self.keeper else {
            return self.changes();
        };
        let keeper = keeper.lock().unwrap_or_else(|e| e.into_inner());
        let mut changes = keeper.bring_back().0;
        changes.retain(|change| self.comes_back(&change.path));
        changes
    }

    /// What the tests prove so far of these changes.
    pub(crate) fn proof(&self, changes: &[Change]) -> crate::verdict::Proof {
        self.seen.proof(!changes.is_empty())
    }

    /// What VYRON saw of the work of the agent that just ended.
    pub(crate) fn handed(&self, said: &str, cancel: &AtomicBool) -> Option<Given> {
        self.given_back(self.reach.specialty, &self.so_far(), Some(said), cancel)
    }

    /// The mission is judged by the work of this agent; `again` when the last
    /// one asks for something to be corrected.
    pub(crate) fn judge(&mut self, specialty: Specialty, again: bool) {
        self.judged = Some((specialty, again));
    }

    /// Whether the person gave the mission the folder of a file: where it is,
    /// and where what a link leads to is.
    pub(crate) fn is_given(&self, rel: &str) -> bool {
        let Some(given) = &self.given else {
            return true;
        };
        let within = |path: &str| {
            given.iter().any(|folder| {
                let rest = path.strip_prefix(folder.as_str());
                folder.is_empty() || rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
            })
        };
        let (folder, name) = rel.rsplit_once('/').unwrap_or((".", rel));
        let Some(folder) = self.behind(folder) else {
            return false;
        };
        let place = match folder.is_empty() {
            true => name.to_owned(),
            false => format!("{folder}/{name}"),
        };
        within(&place) && self.behind(rel).is_some_and(|real| within(&real))
    }

    /// Whether a file is one of tests, a document, or what a version changes:
    /// by its name, and by the name of what a link leads to.
    fn kind(&self, rel: &str) -> Kind {
        let real = self.behind(rel);
        let named = |is: fn(&Path) -> bool| {
            let real = real.as_ref().is_some_and(|real| is(Path::new(real)));
            is(Path::new(rel)) && real
        };
        Kind {
            test: named(vyron_understand::change::is_test),
            document: named(vyron_understand::change::is_document),
            release: named(vyron_understand::versions::is_of_release),
        }
    }

    /// Whether what changed in a file of the copy goes back to the project,
    /// whatever changed it: a command writes where the mission may not.
    pub(crate) fn comes_back(&self, rel: &str) -> bool {
        let file = InMission {
            given: self.is_given(rel),
            kind: self.kind(rel),
        };
        let wish = Wish::Write(crate::rule::here(), Backup::Reviewed);
        let may = |reach: &Reach| crate::rule::kept_from(reach, file, &wish).is_ok();
        match &self.legs[..] {
            [] => may(&self.reach),
            legs => legs.iter().any(may),
        }
    }

    /// Whether the mission lets a file be changed, or deleted. Else, what the
    /// model is told.
    pub(crate) fn may_change(&self, path: &str, delete: bool) -> Result<(), String> {
        let (_, rel) = self.resolve(path)?;
        let copy = match self.is_reviewed() {
            true => Backup::Reviewed,
            false => Backup::Later,
        };
        let wish = match delete {
            true => Wish::Delete(crate::rule::here(), copy),
            false => Wish::Write(crate::rule::here(), copy),
        };
        let file = InMission {
            given: self.is_given(&rel),
            kind: self.kind(&rel),
        };
        crate::rule::kept_from(&self.reach, file, &wish)
    }

    /// Whether a file can be deleted at all. That of a project of another
    /// computer would only go from its copy here, and come back.
    pub(crate) fn may_delete(&self) -> Result<(), String> {
        match self.sources.elsewhere {
            true => Err("This project is on another computer, where nothing can be taken back: only the person deletes its files. Say which one should go, and go on.".to_owned()),
            false => Ok(()),
        }
    }

    /// Whether the mission lets a program start. Else, what the model is told.
    pub(crate) fn may_run(&self) -> Result<(), String> {
        // Of no file in particular.
        let file = InMission {
            given: true,
            kind: Kind::default(),
        };
        crate::rule::kept_from(&self.reach, file, &crate::rule::a_run())
    }

    /// Refuses a file the copy came without, saying so: the model would take
    /// it for one that does not exist.
    pub(crate) fn may_be_here(&self, path: &str) -> Result<(), String> {
        let (full, rel) = self.resolve(path)?;
        let apart = self.apart.contains(&rel);
        if !apart || full.symlink_metadata().is_ok() {
            return Ok(());
        }
        Err(format!(
            "{} is in the project, but not in this copy: private files, links, and what Git ignores stay out of it. Do not make another one: go on without it.",
            show(&rel)
        ))
    }

    /// Whether the changes wait for the person.
    pub fn reviewing(&self) -> bool {
        self.staged.is_some()
    }

    /// The bytes of a file as the agent sees it: proposed, or on the disk.
    fn current(&self, full: &Path, rel: &str) -> Option<Vec<u8>> {
        match self.staged.as_ref().and_then(|s| s.get(rel)) {
            Some(proposed) => proposed.clone(),
            None => std::fs::read(full).ok(),
        }
    }

    /// Whether a file of the project is there, as the agent sees it.
    pub fn has_file(&self, path: &str) -> bool {
        self.resolve(path)
            .is_ok_and(|(full, rel)| self.exists(&full, &rel))
    }

    /// Whether a file is there, as the agent sees it.
    fn exists(&self, full: &Path, rel: &str) -> bool {
        match self.staged.as_ref().and_then(|s| s.get(rel)) {
            Some(proposed) => proposed.is_some(),
            None => full.exists(),
        }
    }

    /// How far the mission goes by itself.
    pub(crate) fn level(&self) -> Autonomy {
        self.reach.level
    }

    /// Whether a file that is there is read-only by the settings of the person.
    fn is_kept_as_it_is(&self, full: &Path, rel: &str) -> bool {
        let files = self.sources.read_only.as_ref();
        files.is_some_and(|files| files.allows(Path::new(rel))) && self.exists(full, rel)
    }

    /// Puts bytes in a file, or proposes them.
    fn put(&mut self, full: &Path, rel: &str, bytes: Option<Vec<u8>>) -> Result<(), String> {
        self.may_change(rel, bytes.is_none())?;
        if let Some(staged) = &mut self.staged {
            staged.insert(rel.to_owned(), bytes);
            return Ok(());
        }
        let away = self.away.as_ref().map(|(away, _)| away.clone());
        let history = self.history.clone();
        let mut door = Door::of_project(&self.root, By::Agent, history)
            .with_away(away)
            .with_read_only(self.sources.read_only.clone());
        let done = match bytes {
            Some(b) => door.write(full, &b, None),
            None => door.remove(full),
        };
        self.written = door.close();
        done.map_err(|e| e.to_string())
    }

    /// The runs of the tests and the findings on the dependencies, for
    /// [`Workspace::project_fact`].
    pub fn set_sources(&mut self, sources: vyron_understand::brief::Sources) {
        self.away = sources.away.as_ref().map(|away| {
            // The person opened the project, or a folder of it.
            let project = self.copy_of.as_ref().unwrap_or(&self.root);
            let root = away.folder(project);
            (away.clone(), root.unwrap_or_else(|| project.clone()))
        });
        self.sources = sources;
    }

    /// The runs and the findings given.
    pub(crate) fn sources(&self) -> &vyron_understand::brief::Sources {
        &self.sources
    }

    /// What a tool of the project knows (hot spots, experts, imports,
    /// tests, dependencies, history), about the file `path` or, when empty,
    /// the whole project.
    pub fn project_fact(
        &self,
        fact: vyron_understand::brief::Fact,
        path: &str,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        use vyron_understand::brief::Fact;
        let focus = if path.trim().is_empty() || path.trim() == "." {
            None
        } else {
            let (full, rel) = self.resolve(path)?;
            if let Some(why) = self.not_here(&full, &rel) {
                return Err(why);
            }
            if !full.is_file() {
                return Err(format!("{rel} is not a file"));
            }
            Some(PathBuf::from(rel))
        };
        // A copy comes without the history, nor what is only online: of
        // these, the project knows more.
        let of_git = matches!(fact, Fact::Hotspots | Fact::Experts | Fact::History);
        let project = self.copy_of.as_ref();
        let root = project.filter(|_| of_git || self.away.is_some());
        Ok(vyron_understand::brief::gather(
            fact,
            root.unwrap_or(&self.root),
            &self.exclude,
            focus.as_deref(),
            &self.sources,
            cancel,
        ))
    }

    /// Searches by meaning too, with this model of embeddings.
    pub fn set_semantic(&mut self, semantic: Semantic) {
        self.semantic = Some(semantic);
    }

    /// The pieces of code nearest a question by their meaning, under
    /// `path`, with their first lines.
    pub fn semantic_search(
        &mut self,
        query: &str,
        path: &str,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let query = query.trim();
        if query.is_empty() {
            return Err("the question is empty".into());
        }
        if self.semantic.is_none() {
            return Err(
                "no model of embeddings is chosen: use search, symbols or definition".into(),
            );
        }
        let (_, rel) = self.resolve(if path.trim().is_empty() { "." } else { path })?;
        let under = if rel == "." { "" } else { rel.as_str() };
        // The agent reads what is on the disk, as its other tools do.
        let (open, known) = (HashMap::new(), self.known());
        let semantic::Gathered { pieces, left_out } =
            semantic::gather(&self.root, &self.exclude, under, &open, &known, cancel);
        if pieces.is_empty() {
            let none = "No file of code or text to search there.".to_owned();
            return Ok(self.with_left_out(none, path, "searched"));
        }
        let Some(search) = self.semantic.as_mut() else {
            return Err("no model of embeddings is chosen".into());
        };
        search.most_sent = Some(SEMANTIC_SENT);
        let found = search
            .nearest(query, &pieces, SEMANTIC_SHOWN, cancel, &mut |_, _| {})
            .map_err(|e| format!("the model of embeddings failed: {e}"))?;
        let unread = search.unread;
        let mut out = Vec::new();
        for (score, i) in found {
            let p = &pieces[i];
            let lines = Self::text_of(&self.root.join(&p.path))
                .map(|t| {
                    let count = SEMANTIC_LINES.min(p.end + 1 - p.start);
                    self.numbered(&t, p.start, count, 200)
                })
                .unwrap_or_default();
            out.push(format!(
                "{}:{}-{} (nearness {score:.2})\n{lines}",
                p.path, p.start, p.end
            ));
        }
        if unread > 0 {
            out.push(format!(
                "… ({unread} pieces of the {} are not known to the model yet: ask again to go on, or give a path)",
                pieces.len()
            ));
        }
        if left_out {
            out.push(format!(
                "… (only the first {} pieces of the project were searched: give a path)",
                semantic::MOST_PIECES
            ));
        }
        Ok(self.with_left_out(out.join("\n\n"), path, "searched"))
    }

    /// Asks the language servers of the editor first, the index after.
    pub fn set_lookup(&mut self, lookup: Lookup) {
        self.lookup = Some(lookup);
    }

    /// A place a server gave, as a symbol of the project: None out of it.
    fn place_symbol(&self, place: &Place) -> Option<Symbol> {
        let full = place
            .path
            .canonicalize()
            .unwrap_or_else(|_| place.path.clone());
        let rel = full
            .strip_prefix(&self.root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        // The links are followed: the path is the one of the file itself.
        if rel.is_empty()
            || rel.split('/').any(|c| self.exclude.matches(c))
            || !crate::rule::may_read(crate::is_private(&rel))
        {
            return None;
        }
        let text = Self::text_of(&full)
            .and_then(|t| self.hidden_lines(&t, place.line, 1).pop())
            .map(|l| shorten(l.trim(), symbols::SHOWN_LINE))
            .unwrap_or_default();
        Some(Symbol {
            name: place.name.clone(),
            kind: lookup::kind_name(place.kind).to_owned(),
            path: rel,
            line: place.line + 1,
            text,
        })
    }

    /// The symbols the servers know whose name holds `query`; None when
    /// no server answers.
    fn served(&self, query: &str, cancel: &AtomicBool) -> Option<Vec<Symbol>> {
        let places = self
            .lookup
            .as_ref()?
            .ask(Ask::Symbols(query.to_owned()), cancel)?;
        Some(places.iter().filter_map(|p| self.place_symbol(p)).collect())
    }

    /// The root of the project.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The files changed, as they were before, in the order they changed;
    /// when they wait for the person, with what is proposed, and none that
    /// came back as it was.
    pub fn changes(&self) -> Vec<Change> {
        let mut list: Vec<_> = self.originals.iter().collect();
        list.sort_by_key(|(_, (order, _))| *order);
        list.into_iter()
            .filter_map(|(path, (_, original))| {
                let as_before = |after: &Option<Vec<u8>>| match after {
                    Some(_) => *after == original.before,
                    None => original.made(),
                };
                let proposed = match self.staged.as_ref().and_then(|s| s.get(path)) {
                    None if self.reviewing() => return None,
                    None => None,
                    Some(after) if as_before(after) => return None,
                    Some(Some(bytes)) => Some(Proposed::Bytes(bytes.clone())),
                    Some(None) => Some(Proposed::Deleted),
                };
                Some(Change {
                    proposed,
                    ..original.clone()
                })
            })
            .collect()
    }

    /// A path of the project, from what the model wrote: the file, and its
    /// path relative to the root with `/`.
    pub fn resolve(&self, path: &str) -> Result<(PathBuf, String), String> {
        let path = path.trim().trim_matches(['"', '\'', '`']);
        let given = Path::new(path);
        let relative = if given.is_absolute() {
            given
                .strip_prefix(&self.root)
                .or_else(|_| given.strip_prefix(&self.opened))
                .map_err(|_| {
                    format!("{path} is outside the project: give a path relative to its root")
                })?
                .to_path_buf()
        } else {
            given.to_path_buf()
        };
        let (full, relative) = inside::inside(&self.root, &relative).map_err(|why| match why {
            Outside::Above => format!("{path} is outside the project"),
            Outside::Leads => format!("{path} leads outside the project"),
            Outside::Git | Outside::Copies => why.to_string(),
        })?;
        let parts: Vec<_> = relative.iter().map(|p| p.to_string_lossy()).collect();
        Ok((full, parts.join("/")))
    }

    /// The path of a file once the links are followed, relative to the root
    /// with `/`: what a file is, whatever a link or a short name of Windows
    /// calls it. For one that is not there yet, its folder is what counts.
    /// None out of the project.
    pub(crate) fn behind(&self, path: &str) -> Option<String> {
        let (full, _) = self.resolve(path).ok()?;
        let there = full.ancestors().find(|p| p.exists())?;
        let real = there.canonicalize().ok()?;
        let real = real.join(full.strip_prefix(there).ok()?);
        let inside = real.strip_prefix(&self.root).ok()?;
        let parts: Vec<_> = inside.iter().map(|p| p.to_string_lossy()).collect();
        Some(parts.join("/"))
    }

    /// Whether a file, given relative to the root, is
    /// [private](crate::is_private): by its name, or by the name of what a
    /// link leads to.
    fn is_private(&self, rel: &str) -> bool {
        crate::is_private(rel) || self.behind(rel).is_some_and(|p| crate::is_private(&p))
    }

    /// The files and folders under a folder, to a depth.
    pub fn list(&self, path: &str, depth: usize) -> Result<String, String> {
        let (dir, rel) = self.resolve(if path.trim().is_empty() { "." } else { path })?;
        if !self.has_folder(&dir) {
            let why = self.not_here(&dir, &rel);
            return Err(why.unwrap_or_else(|| format!("{} is not a folder", show(&rel))));
        }
        let mut out = Vec::new();
        let mut cut = false;
        self.walk(&dir, 0, depth.clamp(1, 6), &mut out, &mut cut);
        if out.is_empty() {
            return Ok(format!("{} is empty", show(&rel)));
        }
        let mut text = out.join("\n");
        if cut {
            text.push_str(&format!(
                "\n… (more than {LIST_ENTRIES} entries: list a folder inside)"
            ));
        }
        Ok(text)
    }

    /// The text of a file, and how it is written.
    fn read_text(&self, full: &Path, rel: &str) -> Result<(String, Encoding, LineEnding), String> {
        if let Some(proposed) = self.staged.as_ref().and_then(|s| s.get(rel)) {
            let bytes = proposed
                .as_deref()
                .ok_or_else(|| format!("{} does not exist", show(rel)))?;
            let decoded = decode(bytes).map_err(|_| format!("{} is not text", show(rel)))?;
            return Ok((decoded.text, decoded.encoding, decoded.line_ending));
        }
        let meta = std::fs::metadata(full).map_err(|_| {
            let why = self.not_here(full, rel);
            why.unwrap_or_else(|| format!("{} does not exist", show(rel)))
        })?;
        if meta.is_dir() {
            return Err(format!("{} is a folder: list it", show(rel)));
        }
        // A pipe would never end.
        if !meta.is_file() {
            return Err(format!("{} is not an ordinary file", show(rel)));
        }
        if meta.len() > MAX_READ {
            return Err(format!(
                "{} is too large to read ({})",
                show(rel),
                size_of(meta.len())
            ));
        }
        let bytes = std::fs::read(full).map_err(|e| e.to_string())?;
        if let Some(why) = absent::stands_for(&bytes, rel) {
            return Err(why);
        }
        let decoded = decode(&bytes).map_err(|_| format!("{} is not text", show(rel)))?;
        Ok((decoded.text, decoded.encoding, decoded.line_ending))
    }

    /// The lines of a file, numbered from 1.
    pub fn read(
        &self,
        path: &str,
        start: Option<usize>,
        end: Option<usize>,
    ) -> Result<(String, (usize, usize)), String> {
        let (full, rel) = self.resolve(path)?;
        let (text, ..) = self.read_text(&full, &rel)?;
        let total = text.lines().count();
        if total == 0 {
            return Ok((format!("{} is empty", show(&rel)), (0, 0)));
        }
        let first = start.unwrap_or(1).clamp(1, total);
        let last = end.unwrap_or(first + READ_LINES - 1).clamp(first, total);
        let width = last.to_string().len();
        let mut out = String::new();
        let mut shown = first - 1;
        // The secrets a file holds are not for the model.
        let lines = self.hidden_lines(&text, first - 1, last + 1 - first);
        for (i, line) in lines.iter().enumerate() {
            let row = format!("{:>width$}  {line}\n", first + i);
            if out.len() + row.len() > READ_CHARS {
                break;
            }
            out.push_str(&row);
            shown = first + i;
        }
        if shown < total || first > 1 {
            out.push_str(&format!(
                "({}: lines {first}–{shown} of {total}; give start and end for others)\n",
                show(&rel)
            ));
        }
        // What the team wrote down about this file, the first time.
        if let Some(memory) = &self.memory
            && self.told.borrow_mut().insert(rel.clone())
        {
            let about = memory.about_file(&rel);
            if !about.is_empty() {
                out.push_str("\nThe memory of the project, about this file (follow it):\n");
                out.push_str(&about);
            }
        }
        Ok((out, (first, shown)))
    }

    /// The lines of the project that hold a text.
    pub fn search(
        &self,
        query: &str,
        path: &str,
        regex: bool,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        if query.trim().is_empty() {
            return Err("the query is empty".into());
        }
        let mut q = Query::new(query);
        q.regex = regex;
        self.find(&q, path, cancel)
    }

    /// The lines of the project where a name is used, as a whole word and
    /// with its case.
    pub fn references(
        &mut self,
        name: &str,
        path: &str,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("the name is empty".into());
        }
        if let Some(found) = self.served_references(name, path, cancel) {
            return Ok(self.with_left_out(found, path, "searched"));
        }
        let mut q = Query::new(name);
        q.whole_word = true;
        q.case_sensitive = true;
        self.find(&q, path, cancel)
    }

    /// The uses of a name the servers know, under `path`: None when no
    /// server knows the name, or none answers.
    fn served_references(&mut self, name: &str, path: &str, cancel: &AtomicBool) -> Option<String> {
        self.lookup.as_ref()?;
        let name = name.rsplit([':', '.']).next().unwrap_or(name);
        // Where it is defined: the place to ask about.
        let defined = match self
            .served(name, cancel)
            .unwrap_or_default()
            .into_iter()
            .find(|s| s.name == name)
        {
            Some(s) => s,
            None => self.index(cancel).iter().find(|s| s.name == name)?.clone(),
        };
        let full = self.root.join(&defined.path);
        let text = Self::text_of(&full)?;
        let line_text = text.lines().nth(defined.line.checked_sub(1)?)?;
        let column = line_text
            .find(name)
            .map(|b| line_text[..b].encode_utf16().count())?;
        let ask = Ask::References {
            path: full,
            line: defined.line - 1,
            character: column,
        };
        let places = self.lookup.as_ref()?.ask(ask, cancel)?;
        let (_, rel) = self
            .resolve(if path.trim().is_empty() { "." } else { path })
            .ok()?;
        let under =
            |p: &str| rel == "." || rel.is_empty() || p == rel || p.starts_with(&format!("{rel}/"));
        let mut lines: Vec<(String, usize, String)> = places
            .iter()
            .filter_map(|p| self.place_symbol(p))
            .filter(|s| under(&s.path))
            .map(|s| (s.path, s.line, s.text))
            .collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        lines.dedup();
        let count = lines.len();
        let mut out: Vec<String> = lines
            .into_iter()
            .take(SEARCH_HITS)
            .map(|(p, l, t)| format!("{p}:{l}: {t}"))
            .collect();
        if count > SEARCH_HITS {
            out.push(format!("… ({count} uses in all)"));
        }
        Some(out.join("\n"))
    }

    /// The lines that answer a query, in every file under `path`.
    fn find(&self, q: &Query, path: &str, cancel: &AtomicBool) -> Result<String, String> {
        let query = q.text.as_str();
        if let Some(e) = q.error() {
            return Err(format!("the regular expression is wrong: {e}"));
        }
        let (dir, rel) = self.resolve(if path.trim().is_empty() { "." } else { path })?;
        if let Some(why) = self.not_here(&dir, &rel)
            && !self.has_folder(&dir)
        {
            return Err(why);
        }
        let mut left_out = None;
        let files = if dir.is_file() {
            vec![PathBuf::new()]
        } else {
            let files = vyron_filesystem::project::list_files(&dir, &self.exclude, cancel).0;
            left_out = self.left_out(&dir, &files, "searched");
            files
        };
        let left_out = left_out.map_or_else(String::new, |left| format!("\n{left}"));
        let q = &q.ready();
        let mut out = Vec::new();
        let mut count = 0;
        for f in files {
            let full = if f.as_os_str().is_empty() {
                dir.clone()
            } else {
                dir.join(&f)
            };
            let Ok(meta) = std::fs::metadata(&full) else {
                continue;
            };
            if meta.len() > MAX_READ {
                continue;
            }
            let Ok(bytes) = std::fs::read(&full) else {
                continue;
            };
            // What stands for a large file is not its text.
            if Pointer::read(&bytes).is_some() {
                continue;
            }
            let Ok(decoded) = decode(&bytes) else {
                continue;
            };
            let rel = full
                .strip_prefix(&self.root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            // The file as the model may read it, once a line of it is shown.
            let mut hidden: Option<String> = None;
            for m in vyron_filesystem::project::search_text(&decoded.text, q, SEARCH_HITS) {
                count += 1;
                if out.len() < SEARCH_HITS {
                    // A private file is not shown, and secrets are masked:
                    // in the whole line, before it is cut.
                    let shown = if !crate::rule::may_read(self.is_private(&rel)) {
                        "(a private file: read it to see it, with the person's yes)".to_owned()
                    } else {
                        let whole = decoded.text.lines().nth(m.line).unwrap_or_default();
                        let hidden = hidden.get_or_insert_with(|| self.hide(&decoded.text));
                        match hidden.lines().nth(m.line).filter(|l| *l != whole) {
                            Some(l) => shorten(l.trim(), 220),
                            None => m.text.trim().to_owned(),
                        }
                    };
                    out.push(format!("{rel}:{}: {shown}", m.line + 1));
                }
            }
        }
        if out.is_empty() {
            return Ok(format!("No line holds {query:?}.{left_out}"));
        }
        let mut text = out.join("\n");
        if count > out.len() {
            text.push_str(&format!("\n… ({count} lines in all: search more narrowly)"));
        }
        text.push_str(&left_out);
        Ok(text)
    }

    /// The text of a file of the project, if it is text and not too large.
    fn text_of(full: &Path) -> Option<String> {
        semantic::text_of(full)
    }

    /// The definitions of the project, read the first time they are asked.
    fn index(&mut self, cancel: &AtomicBool) -> &[Symbol] {
        if self.symbols.is_none() {
            let files = vyron_filesystem::project::list_files(&self.root, &self.exclude, cancel).0;
            let mut all = Vec::new();
            for f in files {
                let rel = f.to_string_lossy().replace('\\', "/");
                // Links are not listed: the name says what the file is.
                if !symbols::knows(&rel) || !crate::rule::may_read(crate::is_private(&rel)) {
                    continue;
                }
                if let Some(text) = Self::text_of(&self.root.join(&f)) {
                    all.extend(symbols::definitions(&rel, &text));
                }
            }
            self.symbols = Some(all);
        }
        self.symbols.as_deref().unwrap_or_default()
    }

    /// Reads the definitions of a file again, once it changed.
    fn reindex(&mut self, rel: &str) {
        self.code = None;
        let full = self.root.join(rel);
        let may_read = crate::rule::may_read(self.is_private(rel));
        let text = self
            .current(&full, rel)
            .and_then(|b| decode(&b).ok())
            .map(|d| d.text);
        if let Some(index) = &mut self.symbols {
            index.retain(|s| s.path != rel);
            if let Some(text) = text.filter(|_| may_read) {
                index.extend(symbols::definitions(rel, &text));
            }
        }
    }

    /// Forgets the definitions: a command may have changed any file.
    pub fn forget_symbols(&mut self) {
        self.symbols = None;
        self.code = None;
    }

    /// The symbols whose name answers `query`, under `path`; every symbol
    /// of the file when `path` is a file and the query is empty.
    pub fn symbols(
        &mut self,
        query: &str,
        path: &str,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let query = query.trim();
        let path = path.trim();
        let (full, rel) = self.resolve(if path.is_empty() { "." } else { path })?;
        if let Some(why) = self.not_here(&full, &rel)
            && !self.has_folder(&full)
        {
            return Err(why);
        }
        let file = full.is_file();
        if file && !crate::rule::may_read(self.is_private(&rel)) {
            return Err(format!(
                "{} is a private file: read it to see it, with the person's yes",
                show(&rel)
            ));
        }
        if query.is_empty() && !file {
            return Err(
                "give a query (part of a name), or the path of a file to list its symbols".into(),
            );
        }
        if file && !symbols::knows(&rel) {
            return Err(format!(
                "the symbols of {} cannot be read: search it instead",
                show(&rel)
            ));
        }
        let under =
            |p: &str| rel == "." || rel.is_empty() || p == rel || p.starts_with(&format!("{rel}/"));
        if !query.is_empty() {
            let served: Vec<Symbol> = self
                .served(query, cancel)
                .unwrap_or_default()
                .into_iter()
                .filter(|s| under(&s.path))
                .collect();
            if !served.is_empty() {
                let mut found: Vec<(u8, &Symbol)> = served
                    .iter()
                    .map(|s| (symbols::rank(&s.name, query).unwrap_or(4), s))
                    .collect();
                found.sort_by(|a, b| {
                    a.0.cmp(&b.0)
                        .then(a.1.path.cmp(&b.1.path))
                        .then(a.1.line.cmp(&b.1.line))
                });
                let found = Self::show_symbols(&found);
                return Ok(self.with_left_out(found, path, "read"));
            }
        }
        let mut found: Vec<(u8, &Symbol)> = self
            .index(cancel)
            .iter()
            .filter(|s| under(&s.path))
            .filter_map(|s| symbols::rank(&s.name, query).map(|r| (r, s)))
            .collect();
        if found.is_empty() {
            let none =
                format!("No symbol matches {query:?}: try a shorter part of the name, or search.");
            return Ok(self.with_left_out(none, path, "read"));
        }
        if !file {
            found.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then(a.1.path.cmp(&b.1.path))
                    .then(a.1.line.cmp(&b.1.line))
            });
        }
        let found = Self::show_symbols(&found);
        Ok(match file {
            true => found,
            false => self.with_left_out(found, path, "read"),
        })
    }

    /// Symbols, one a line.
    fn show_symbols(found: &[(u8, &Symbol)]) -> String {
        let count = found.len();
        let mut text: Vec<String> = found
            .iter()
            .take(SYMBOL_HITS)
            .map(|(_, s)| format!("{}:{}: {}", s.path, s.line, s.text))
            .collect();
        if count > SYMBOL_HITS {
            text.push(format!("… ({count} symbols in all: ask more narrowly)"));
        }
        text.join("\n")
    }

    /// Where a name is defined, with the first lines of each definition.
    pub fn definition(&mut self, name: &str, cancel: &AtomicBool) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("the name is empty".into());
        }
        // `Parser::parse` or `cart.total`: the last part is the name.
        let name = name.rsplit([':', '.']).next().unwrap_or(name);
        // The servers know the code best; the index, every language.
        let served: Vec<Symbol> = self
            .served(name, cancel)
            .unwrap_or_default()
            .into_iter()
            .filter(|s| symbols::rank(&s.name, name).is_some_and(|r| r <= 1))
            .collect();
        if !served.is_empty() {
            let best = served
                .iter()
                .filter_map(|s| symbols::rank(&s.name, name))
                .min();
            let defs: Vec<Symbol> = served
                .into_iter()
                .filter(|s| symbols::rank(&s.name, name) == best)
                .collect();
            return Ok(self.show_definitions(&defs));
        }
        let index = self.index(cancel);
        let best = index
            .iter()
            .filter_map(|s| symbols::rank(&s.name, name))
            .min();
        let defs: Vec<Symbol> = match best {
            Some(r) if r <= 1 => index
                .iter()
                .filter(|s| symbols::rank(&s.name, name) == Some(r))
                .cloned()
                .collect(),
            _ => {
                let mut close: Vec<&str> = index
                    .iter()
                    .filter(|s| symbols::rank(&s.name, name).is_some())
                    .map(|s| s.name.as_str())
                    .collect();
                close.sort_unstable();
                close.dedup();
                close.truncate(10);
                let none = if close.is_empty() {
                    format!("No definition of {name:?} in the project: search for it instead.")
                } else {
                    format!(
                        "No definition of {name:?}. Close names: {}.",
                        close.join(", ")
                    )
                };
                return Ok(self.with_left_out(none, ".", "read"));
            }
        };
        Ok(self.show_definitions(&defs))
    }

    /// Definitions, with their first lines.
    fn show_definitions(&self, defs: &[Symbol]) -> String {
        let mut out = Vec::new();
        for s in defs.iter().take(DEFINITIONS_SHOWN) {
            let lines = Self::text_of(&self.root.join(&s.path))
                .map(|t| self.numbered(&t, s.line.max(1), DEFINITION_LINES, usize::MAX))
                .unwrap_or_default();
            out.push(format!(
                "{}:{} ({} {})\n{lines}",
                s.path, s.line, s.kind, s.name
            ));
        }
        if defs.len() > DEFINITIONS_SHOWN {
            out.push(format!(
                "… ({} definitions in all; list them with symbols)",
                defs.len()
            ));
        }
        out.join("\n\n")
    }

    /// Runs a command at the root, for `limit` at most: what it printed and
    /// how it ended, an error unless it succeeded. Nothing starts without the
    /// `permit`: whoever adds a tool cannot forget it. The person is asked
    /// before, by the agent. Behind a wall, it has the network of the computer
    /// only when it is `online`.
    pub(crate) fn run(
        &self,
        command: &str,
        online: bool,
        permit: &Permit,
        limit: Duration,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        if !permit.may_run() {
            return Err(NO_PERMIT.into());
        }
        self.may_run()?;
        let id = TaskId::random().map_err(|e| format!("The command could not start: {e}"))?;
        // The keys of the environment are not for the commands of the
        // agent: what they print goes to the model.
        let start = self.start(online)?;
        let mut env: Vec<_> = crate::private_variables()
            .map(|(name, _)| (name, None))
            .chain(start.env)
            .collect();
        for (name, value) in [
            ("CI", "1"),
            ("NO_COLOR", "1"),
            ("TERM", "dumb"),
            ("PAGER", "cat"),
            ("GIT_PAGER", "cat"),
            ("GIT_TERMINAL_PROMPT", "0"),
        ] {
            env.push((name.into(), Some(value.into())));
        }
        let order = Order {
            id,
            command: command.to_owned(),
            through: start.through,
            folder: self.root.clone(),
            room: start.room,
            limit: Some(limit),
            env,
            outputs: Outputs::Apart,
            may: &|| permit.may_run(),
        };
        let mut printed = Printed::default();
        let done = process::run(order, cancel, &mut |step| {
            if let Step::Line(line) = step {
                printed.add(line);
            }
        });
        let head = match done.ended() {
            Ended::Succeeded => "Exit code 0 (success).".to_owned(),
            Ended::Failed(Some(code)) => format!("Exit code {code} (failure)."),
            Ended::Failed(None) => "Ended by a signal.".to_owned(),
            Ended::Stopped => "Stopped.".to_owned(),
            Ended::TimedOut => format!(
                "Stopped after {} s, the limit: a command must end by itself.",
                limit.as_secs()
            ),
            Ended::NotStarted(_) if !permit.may_run() => return Err(NO_PERMIT.into()),
            Ended::NotStarted(why) => return Err(format!("The command could not start: {why}")),
            Ended::Lost => {
                "The system lost it from sight: nobody knows how it ended. Do not take it for a success."
                    .to_owned()
            }
        };
        // The secrets a command prints are not for the model either.
        let printed = printed.shown(OUTPUT_CHARS, |text| self.hide(&plain(text)));
        let mut said = if printed.trim().is_empty() {
            format!("{head}\nIt printed nothing.")
        } else {
            format!("{head}\n{printed}")
        };
        if done.left_behind() {
            if !said.ends_with('\n') {
                said.push('\n');
            }
            said.push_str(LEFT_BEHIND);
        }
        match done.ended() {
            Ended::Succeeded => Ok(said),
            _ => Err(said),
        }
    }
}

/// What a command printed: one that prints without end is not kept whole,
/// but its start, and its end, where it says why it failed.
#[derive(Default)]
struct Printed {
    start: Vec<u8>,
    end: VecDeque<u8>,
    /// How many characters between the two were left out.
    left: usize,
}

impl Printed {
    const START: usize = 1024 * 1024;
    const END: usize = 3 * 1024 * 1024;

    /// A line, or a piece of a very long one.
    fn add(&mut self, line: &[u8]) {
        if self.end.is_empty() && self.start.len() + line.len() <= Self::START {
            self.start.extend_from_slice(line);
            return;
        }
        self.end.extend(line);
        let much = self.end.len().saturating_sub(Self::END);
        // Not the first byte of a character: one of those that follow it.
        let whole = |b: &u8| b & 0xC0 != 0x80;
        self.left += self.end.drain(..much).filter(whole).count();
    }

    /// What is told of it, in `most` characters, once `clean` went over it.
    fn shown(mut self, most: usize, clean: impl Fn(&str) -> String) -> String {
        let end = self.end.make_contiguous();
        if self.left == 0 {
            self.start.extend_from_slice(end);
            return shorten(&clean(&String::from_utf8_lossy(&self.start)), most);
        }
        let start = clean(&String::from_utf8_lossy(&self.start));
        let end = clean(&String::from_utf8_lossy(end));
        let count = start.chars().count() + self.left + end.chars().count();
        ends(&start, &end, count, most)
    }
}

/// What the model is told of a command whose output is still held.
const LEFT_BEHIND: &str =
    "A program it started still runs: what it prints from now on is not read.";

/// A text without the escape sequences of terminals.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\r' {
            continue;
        }
        out.push(c);
    }
    out
}

/// Why a change with `••••` is refused.
const HIDDEN: &str = "•••• stands for a secret of the file, hidden from you: writing it would erase the real value. Use edit_file on the other lines, and leave those out of old and new";

/// Where the lines of `old` are in `text`, the spaces at the ends of lines
/// aside: the byte range, if they are there once.
fn loose_find(text: &str, old: &str) -> Option<std::ops::Range<usize>> {
    let wanted: Vec<&str> = old.trim_matches('\n').lines().map(str::trim_end).collect();
    if wanted.is_empty() {
        return None;
    }
    let mut starts = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        starts.push((at, line));
        at += line.len();
    }
    let mut found = None;
    for i in 0..starts.len() {
        if i + wanted.len() > starts.len() {
            break;
        }
        let same = wanted
            .iter()
            .enumerate()
            .all(|(k, w)| starts[i + k].1.trim_end() == *w);
        if same {
            if found.is_some() {
                return None;
            }
            let (from, _) = starts[i];
            let (last, line) = starts[i + wanted.len() - 1];
            let end = if old.ends_with('\n') {
                last + line.len()
            } else {
                last + line.trim_end_matches(['\n', '\r']).len()
            };
            found = Some(from..end);
        }
    }
    found
}

/// Where the lines of `old` are almost in `text`: the number, from 0, of the
/// first line that is not the same there, and what `old` has in its place.
/// None when no place has most of them, or when two are as near.
fn nearly<'a>(text: &str, old: &'a str) -> Option<(usize, &'a str)> {
    let wanted: Vec<&str> = old.trim_matches('\n').lines().map(str::trim_end).collect();
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    // An empty line is the same everywhere: it says nothing of the place.
    let told = wanted.iter().filter(|w| !w.is_empty()).count();
    let same = |from: usize| {
        let there = wanted.iter().zip(&lines[from..]);
        there.filter(|(w, l)| w == l && !w.is_empty()).count()
    };
    let last = lines.len().checked_sub(wanted.len())?;
    let most = (0..=last).map(same).max()?;
    let mut places = (0..=last).filter(|from| same(*from) == most);
    let from = places.next()?;
    if 2 * most < told || most == 0 || places.next().is_some() {
        return None;
    }
    let apart = (0..wanted.len()).find(|k| wanted[*k] != lines[from + k])?;
    Some((from + apart, wanted[apart]))
}

/// How many lines were added and removed: the common start and end set
/// aside, by the longest common subsequence of the rest.
pub fn counts(before: &str, after: &str) -> (usize, usize) {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let a = &old[start..old.len() - end];
    let b = &new[start..new.len() - end];
    if a.len() * b.len() > 4_000_000 {
        return (b.len(), a.len());
    }
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut prev = 0;
        for (j, y) in b.iter().enumerate() {
            let keep = row[j + 1];
            row[j + 1] = if x == y {
                prev + 1
            } else {
                row[j + 1].max(row[j])
            };
            prev = keep;
        }
    }
    let common = row[b.len()];
    (b.len() - common, a.len() - common)
}

/// A path for the model: `.` for the root.
fn show(rel: &str) -> &str {
    if rel.is_empty() { "." } else { rel }
}

/// A size, for the model: what the tools say is in English.
fn size_of(bytes: u64) -> String {
    vyron_core::i18n::EN.size(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::tests::revert;
    use std::io::Read;
    use std::time::Instant;

    /// Copies beside a project of the tests.
    fn keeper(root: &Path) -> Keeper {
        let store = root.with_extension("data").join(copies::FOLDER);
        let _ = std::fs::remove_dir_all(&store);
        Keeper::new(store, root, "")
    }

    fn project() -> (PathBuf, Workspace) {
        let dir = std::env::temp_dir().join(format!(
            "vyron-agent-tools-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::write(
            dir.join("src/main.rs"),
            "fn main() {\n    let x = 1;   \n    println!(\"{x}\");\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("target/debug/out"), "built").unwrap();
        std::fs::write(dir.join("README.md"), "# Demo\r\nA demo.\r\n").unwrap();
        let mut ws = Workspace::new(&dir, &[]);
        ws.set_copies(keeper(&dir));
        (dir, ws)
    }

    #[cfg(unix)]
    #[test]
    fn undoing_never_writes_through_a_link_out_of_the_project() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("vyron-undo-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("project");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let change = |path: &str| Change {
            path: path.into(),
            before: Some(b"before".to_vec()),
            ..Change::default()
        };
        let text = |path: &Path| std::fs::read_to_string(path).unwrap();
        // A command put links in the place of the files since.
        for theirs in [dir.join("theirs.txt"), root.join(".git/config")] {
            std::fs::write(&theirs, "theirs").unwrap();
            let link = root.join("a.txt");
            let _ = std::fs::remove_file(&link);
            symlink(&theirs, &link).unwrap();
            revert(&root, &change("a.txt"), &keeper(&root), false).unwrap();
            assert_eq!(text(&theirs), "theirs");
            assert_eq!(text(&link), "before");
            assert!(!std::fs::symlink_metadata(&link).unwrap().is_symlink());
        }
        // One that stays in the project is the file the agent changed.
        std::fs::write(root.join("real.txt"), "after").unwrap();
        symlink("real.txt", root.join("link.txt")).unwrap();
        revert(&root, &change("link.txt"), &keeper(&root), false).unwrap();
        assert_eq!(text(&root.join("real.txt")), "before");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_deleted_is_not_a_file_changed() {
        let (dir, _) = project();
        let file = dir.join("src/main.rs");
        let first = OnDisk::of(&file).unwrap();
        assert!(matches!(first, OnDisk::Bytes(_)));
        assert_eq!(OnDisk::of(&file).unwrap(), first);
        std::fs::write(&file, "other").unwrap();
        assert_ne!(OnDisk::of(&file).unwrap(), first);
        std::fs::write(&file, "").unwrap();
        assert_ne!(OnDisk::of(&file).unwrap(), OnDisk::Gone, "empty, but there");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(OnDisk::of(&file).unwrap(), OnDisk::Gone);
        // No file either in the place of a folder, nor under a file.
        assert_eq!(OnDisk::of(&dir.join("src")).unwrap(), OnDisk::Gone);
        let under = dir.join("README.md/a.txt");
        assert_eq!(OnDisk::of(&under).unwrap(), OnDisk::Gone);
        // There, and not to be read: no one said it is gone.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("nowhere", dir.join("link")).unwrap();
            assert!(OnDisk::of(&dir.join("link")).is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paths_stay_in_the_project() {
        let (dir, ws) = project();
        assert_eq!(ws.resolve("./src/../src/main.rs").unwrap().1, "src/main.rs");
        assert!(ws.resolve("../outside").is_err());
        assert!(ws.resolve("/etc/passwd").is_err());
        assert!(ws.resolve(".git/config").is_err());
        // The same folder, as macOS and Windows open it.
        for git in [".GIT", ".Git", ".git.", ".git ", "GIT~1", ".g\u{200c}it"] {
            let hook = format!("{git}/hooks/pre-commit");
            assert!(ws.resolve(&hook).is_err(), "{hook:?}");
        }
        assert!(ws.resolve(".github/workflows/ci.yml").is_ok());
        assert!(ws.resolve(".gitignore").is_ok());
        let inside = dir.canonicalize().unwrap().join("src/main.rs");
        assert_eq!(
            ws.resolve(&inside.to_string_lossy()).unwrap().1,
            "src/main.rs"
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/tmp", dir.join("link")).unwrap();
            assert!(ws.resolve("link/x").is_err());
            // Nor to the .git folder, under another name.
            std::fs::create_dir_all(dir.join(".git/hooks")).unwrap();
            std::os::unix::fs::symlink(".git", dir.join("docs")).unwrap();
            assert!(ws.resolve("docs/hooks/pre-commit").is_err());
            assert!(ws.resolve("docs/config").is_err());
            std::os::unix::fs::symlink("README.md", dir.join("notes")).unwrap();
            assert_eq!(ws.resolve("notes").unwrap().1, "notes");
            assert_eq!(ws.behind("notes").unwrap(), "README.md");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_project_is_listed_read_and_searched() {
        let (dir, ws) = project();
        let list = ws.list(".", 2).unwrap();
        assert!(list.contains("src/\n  main.rs"), "{list}");
        assert!(!list.contains("target"), "{list}");
        let (text, range) = ws.read("src/main.rs", Some(2), Some(3)).unwrap();
        assert!(text.starts_with("2      let x = 1;"), "{text}");
        assert!(text.contains("lines 2–3 of 4"), "{text}");
        assert_eq!(range, (2, 3));
        let found = ws
            .search("println", ".", false, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(found, "src/main.rs:3: println!(\"{x}\");");
        assert!(
            ws.search("built", ".", false, &AtomicBool::new(false))
                .unwrap()
                .starts_with("No line")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same project, of which these files are only online.
    fn in_part(files: &[&str]) -> (PathBuf, Workspace) {
        let (dir, mut ws) = project();
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let away = Away::new(&dir.canonicalize().unwrap(), &files, false, |name| {
            name.into()
        });
        ws.set_sources(vyron_understand::brief::Sources {
            away: Some(Arc::new(away)),
            ..Default::default()
        });
        (dir, ws)
    }

    const ONLINE: [&str; 4] = ["docs/guide.md", "docs/old/a.md", "src/b.rs", "target/c"];

    #[test]
    fn what_is_only_online_is_not_taken_for_missing() {
        let (dir, ws) = in_part(&ONLINE);
        let told = |path: &str| {
            format!(
                "{path} exists in the online project but is not on this computer. Ask the person to download it; do not create it."
            )
        };
        let list = ws.list(".", 2).unwrap();
        for line in [
            "docs/  (online, not downloaded)\n  old/  (online, not downloaded)\n  guide.md  (online, not downloaded)\n",
            "src/\n  b.rs  (online, not downloaded)\n  main.rs  (",
        ] {
            assert!(list.contains(line), "{line} is not in {list}");
        }
        assert!(!list.contains("target"), "never looked into: {list}");
        let docs = ws.list("docs", 1).unwrap();
        assert!(
            docs.contains("guide.md  (online, not downloaded)"),
            "{docs}"
        );

        assert_eq!(
            ws.read("docs/guide.md", None, None),
            Err(told("docs/guide.md"))
        );
        let nowhere = ws.read("docs/none.md", None, None).unwrap_err();
        assert!(!nowhere.contains("online"), "{nowhere}");

        // Every search says what it left out, whether it found something.
        let go = AtomicBool::new(false);
        let left = "3 files of the project are not on this computer and were not searched.";
        for (words, start) in [("println", "src/main.rs:3"), ("nowhere", "No line")] {
            let found = ws.search(words, ".", false, &go).unwrap();
            assert!(found.starts_with(start), "{found}");
            assert!(found.trim_end().ends_with(left), "{found}");
        }
        let found = ws.search("println", "src", false, &go).unwrap();
        let one = "1 file of the project is not on this computer and was not searched.";
        assert!(found.trim_end().ends_with(one), "{found}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_stands_for_a_large_file_is_not_taken_for_it() {
        for review in [false, true] {
            let (dir, mut ws) = project();
            if review {
                ws.set_reach(Reach::at(Autonomy::Propose));
            }
            let film = Pointer::new(&"4d7a".repeat(16), 3 << 20).unwrap();
            std::fs::write(dir.join("film.svg"), film.text()).unwrap();
            let refused = [
                ws.read("film.svg", None, None).unwrap_err(),
                ws.write("film.svg", "mine\n").unwrap_err(),
                ws.edit("film.svg", "size", "mine", false).unwrap_err(),
            ];
            for told in refused {
                let start = "film.svg is a large file kept apart (Git LFS, 3.0 MB)";
                assert!(told.starts_with(start), "{told}");
                assert!(!told.contains("4d7a"), "{told}");
            }
            let go = AtomicBool::new(false);
            let found = ws.search("sha256", ".", false, &go).unwrap();
            assert!(found.starts_with("No line"), "{found}");
            let there = std::fs::read_to_string(dir.join("film.svg")).unwrap();
            assert_eq!(there, film.text());
            let open = HashMap::new();
            let root = dir.canonicalize().unwrap();
            let (all, known) = (Exclude::default(), Known::default());
            let gathered = crate::semantic::gather(&root, &all, "", &open, &known, &go).pieces;
            assert!(!gathered.is_empty());
            assert!(!gathered.iter().any(|p| p.path == "film.svg"));
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn nothing_is_made_in_the_place_of_what_is_only_online() {
        for review in [false, true] {
            let (dir, mut ws) = in_part(&ONLINE);
            if review {
                ws.set_reach(Reach::at(Autonomy::Propose));
            }
            let online = "exists in the online project but is not on this computer";
            for path in ["docs/guide.md", "docs", "docs/guide.md/more.md"] {
                let refused = ws.write(path, "mine\n").unwrap_err();
                assert!(refused.contains(online), "{path}: {refused}");
            }
            let refused = ws.edit("src/b.rs", "a", "b", false).unwrap_err();
            assert!(refused.contains(online), "{refused}");
            let refused = ws.delete("src/b.rs").unwrap_err();
            assert!(refused.contains(online), "{refused}");
            assert!(!dir.join("docs").exists());
            assert!(ws.changes().is_empty());

            // Beside it, and once it is downloaded, the agent works.
            ws.write("src/new.rs", "new\n").unwrap();
            std::fs::write(dir.join("src/b.rs"), "a\n").unwrap();
            ws.edit("src/b.rs", "a", "b", false).unwrap();
            assert_eq!(ws.changes().len(), 2);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn the_agent_knows_from_the_start_what_is_only_online() {
        let (dir, ws) = in_part(&["docs/guide.md"]);
        let told = ws.away_told().unwrap();
        assert!(told.starts_with("1 file of the project is online only"));
        assert!(told.contains("Never create a file in the place of one."));
        let _ = std::fs::remove_dir_all(dir);
        let (dir, ws) = in_part(&[]);
        assert_eq!(ws.away_told(), None);
        assert!(!ws.list(".", 2).unwrap().contains("online"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_memory_about_a_file_comes_with_its_first_reading() {
        use vyron_understand::memory::{Entry, Kind, Memory, Pin};
        let (dir, mut ws) = project();
        let mut memory = Memory::default();
        memory.entries.push(Entry {
            id: 1,
            kind: Kind::Warning,
            title: "x must stay below 10".into(),
            body: String::new(),
            pin: Some(Pin {
                file: "src/main.rs".into(),
                line: 2,
                code: "let x = 1;".into(),
                rest: Default::default(),
            }),
            author: "Nora Petit".into(),
            ..Entry::default()
        });
        ws.set_memory(memory);
        let (text, _) = ws.read("src/main.rs", None, None).unwrap();
        assert!(
            text.ends_with("The memory of the project, about this file (follow it):\n- Warning: x must stay below 10 (src/main.rs:2)\n"),
            "{text}"
        );
        // Once told, not again; another file has nothing to tell.
        let (again, _) = ws.read("src/main.rs", None, None).unwrap();
        assert!(!again.contains("memory"), "{again}");
        let (readme, _) = ws.read("README.md", None, None).unwrap();
        assert!(!readme.contains("memory"), "{readme}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn changes_are_kept_and_undone() {
        let (dir, mut ws) = project();
        // The spaces at the end of a line do not stop an edit.
        let said = ws
            .edit("src/main.rs", "    let x = 1;\n", "    let x = 2;\n", false)
            .unwrap();
        assert_eq!(said, "Edited src/main.rs: +1 −1 lines.");
        assert!(ws.edit("src/main.rs", "nothing", "x", false).is_err());
        ws.edit("src/main.rs", "let x = 2;", "let x = 3;", false)
            .unwrap();
        // The line endings of a file are kept.
        ws.write("README.md", "# Demo\nMore.\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("README.md")).unwrap(),
            "# Demo\r\nMore.\r\n"
        );
        let (_, new) = ws.write("src/lib.rs", "pub fn x() {}\n").unwrap();
        assert!(new);
        ws.delete("src/main.rs").unwrap();
        let changes = ws.changes();
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["src/main.rs", "README.md", "src/lib.rs"]);
        assert!(changes[0].before_text().unwrap().contains("let x = 1;"));
        for c in &changes {
            revert(&dir, c, ws.copies(), false).unwrap();
        }
        assert!(
            std::fs::read_to_string(dir.join("src/main.rs"))
                .unwrap()
                .contains("let x = 1;   \n")
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("README.md")).unwrap(),
            "# Demo\r\nA demo.\r\n"
        );
        assert!(!dir.join("src/lib.rs").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_command_runs_and_is_stopped_at_its_limit() {
        let (dir, ws) = project();
        let cancel = AtomicBool::new(false);
        let Err(out) = ws.run(
            "echo hello && echo oops 1>&2 && exit 3",
            false,
            &Permit::new(true),
            Duration::from_secs(10),
            &cancel,
        ) else {
            panic!("it did not succeed");
        };
        assert!(out.starts_with("Exit code 3 (failure)."), "{out}");
        assert!(out.contains("hello") && out.contains("oops"), "{out}");
        let start = Instant::now();
        let Err(out) = ws.run(
            LONG,
            false,
            &Permit::new(true),
            Duration::from_millis(300),
            &cancel,
        ) else {
            panic!("it did not succeed");
        };
        assert!(out.starts_with("Stopped after"), "{out}");
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_eq!(shorten("abcdefghij", 20), "abcdefghij");
        assert!(shorten(&"x".repeat(100), 10).contains("90 characters left out"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Why a build failed is at its end.
    #[cfg(unix)]
    #[test]
    fn the_end_of_a_very_long_output_is_read() {
        let (dir, ws) = project();
        let Err(out) = ws.run("echo FIRST; yes 'a line of the build, said again' | head -c 9000000; echo; echo LAST; exit 3", false, &Permit::new(true),
            Duration::from_secs(60),
            &AtomicBool::new(false),
        ) else {
            panic!("it did not succeed");
        };
        assert!(out.starts_with("Exit code 3 (failure).\nFIRST\n"), "{out}");
        assert!(out.ends_with("\nLAST\n"), "{out}");
        assert!(out.chars().count() < OUTPUT_CHARS + 200);
        // All that is not shown is counted: 9,000,000 and three short lines.
        let left = 9_000_012 - OUTPUT_CHARS;
        assert!(
            out.contains(&format!("… ({left} characters left out) …")),
            "{out}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_starts_without_the_permit() {
        let (dir, mut ws) = project();
        let cancel = AtomicBool::new(false);
        let permit = Permit::new(true);
        permit.withdraw();
        let Err(out) = ws.run(
            "echo ran > ran",
            false,
            &permit,
            Duration::from_secs(10),
            &cancel,
        ) else {
            panic!("it ran");
        };
        assert_eq!(out, NO_PERMIT);
        assert!(
            ws.run_tests("echo ran > ran", false, &permit, &cancel)
                .is_err()
        );
        assert!(!dir.join("ran").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A shell that starts a program, which holds its output for half a
    /// minute, and waits for it.
    const LONG: &str = if cfg!(windows) {
        "ping -n 30 127.0.0.1 & echo over"
    } else {
        "sleep 30; echo over"
    };

    #[test]
    fn stop_ends_a_command_with_the_program_it_waits_for() {
        let (dir, ws) = project();
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        let Err(out) = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(500));
                cancel.store(true, Ordering::Relaxed);
            });
            ws.run(
                LONG,
                false,
                &Permit::new(true),
                Duration::from_secs(60),
                &cancel,
            )
        }) else {
            panic!("it did not succeed");
        };
        assert!(out.starts_with("Stopped."), "{out}");
        assert!(!out.contains("over"), "{out}");
        // Nothing it started was left behind to hold its output.
        assert!(!out.contains(LEFT_BEHIND), "{out}");
        assert!(start.elapsed() < Duration::from_secs(10));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_program_left_behind_is_not_waited_for() {
        let (dir, ws) = project();
        // The shell ends at once; what it started keeps its output open.
        let command = if cfg!(windows) {
            "start /b ping -n 20 127.0.0.1 & echo started"
        } else {
            "sleep 20 & echo started"
        };
        let start = Instant::now();
        let Ok(out) = ws.run(
            command,
            false,
            &Permit::new(true),
            Duration::from_secs(60),
            &AtomicBool::new(false),
        ) else {
            panic!("it did not succeed");
        };
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            start.elapsed()
        );
        assert!(out.starts_with("Exit code 0 (success)."), "{out}");
        assert!(out.contains("started"), "{out}");
        assert!(out.ends_with(LEFT_BEHIND), "{out}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A project where a name is used much more than it is defined.
    fn shop() -> (PathBuf, Workspace) {
        let (dir, ws) = project();
        std::fs::write(
            dir.join("src/cart.rs"),
            "/// A cart.\npub struct Cart {\n    items: Vec<u32>,\n}\n\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        self.items.iter().sum()\n    }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/shop.rs"),
            "use crate::cart::Cart;\n\n// A Cart, a cart, carts.\nfn pay(cart: &Cart) -> u32 {\n    let carts = 1;\n    cart.total() * carts\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("web.ts"),
            "export function total(items: number[]): number {\n  return items.length;\n}\n",
        )
        .unwrap();
        (dir, ws)
    }

    #[test]
    fn a_definition_is_found_without_the_noise_of_a_search() {
        let (dir, mut ws) = shop();
        let cancel = AtomicBool::new(false);
        // A search finds the word everywhere it is written.
        let searched = ws.search("Cart", "", false, &cancel).unwrap();
        assert!(searched.lines().count() >= 5, "{searched}");
        // The definition is one place, with its first lines.
        let found = ws.definition("Cart", &cancel).unwrap();
        assert!(found.starts_with("src/cart.rs:2 (struct Cart)"), "{found}");
        assert!(found.contains("    items: Vec<u32>,"), "{found}");
        assert!(!found.contains("shop.rs"), "{found}");
        // A path in the name, and two definitions of the same name.
        let found = ws.definition("Cart::total", &cancel).unwrap();
        assert!(found.contains("src/cart.rs:7 (fn total)"), "{found}");
        assert!(found.contains("web.ts:1 (function total)"), "{found}");
        // A name that is not defined: the close ones.
        let found = ws.definition("tot", &cancel).unwrap();
        assert!(found.contains("Close names: total"), "{found}");
        let found = ws.definition("nowhere", &cancel).unwrap();
        assert!(found.starts_with("No definition"), "{found}");
        assert!(ws.definition("  ", &cancel).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn symbols_are_listed_by_name_or_by_file() {
        let (dir, mut ws) = shop();
        let cancel = AtomicBool::new(false);
        let found = ws.symbols("tot", "", &cancel).unwrap();
        assert_eq!(
            found,
            "src/cart.rs:7: pub fn total(&self) -> u32 {\nweb.ts:1: export function total(items: number[]): number {"
        );
        // Under a folder only.
        let found = ws.symbols("total", "src", &cancel).unwrap();
        assert_eq!(found.lines().count(), 1, "{found}");
        // Every symbol of a file, in its order.
        let found = ws.symbols("", "src/cart.rs", &cancel).unwrap();
        let lines: Vec<&str> = found
            .lines()
            .map(|l| l.split(": ").next().unwrap())
            .collect();
        // An impl block is not a definition.
        assert_eq!(lines, ["src/cart.rs:2", "src/cart.rs:7"]);
        assert!(ws.symbols("", "", &cancel).is_err());
        assert!(ws.symbols("", "README.md", &cancel).is_err());
        assert!(
            ws.symbols("zzz", "", &cancel)
                .unwrap()
                .starts_with("No symbol")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn references_are_whole_words_with_their_case() {
        let (dir, mut ws) = shop();
        let cancel = AtomicBool::new(false);
        let found = ws.references("Cart", "src", &cancel).unwrap();
        // Not "cart", "carts" nor "cart.rs".
        assert!(found.contains("src/cart.rs:2:"), "{found}");
        assert!(found.contains("src/shop.rs:1:"), "{found}");
        assert!(found.contains("src/shop.rs:4:"), "{found}");
        assert!(!found.contains("src/shop.rs:5:"), "{found}");
        assert!(!found.contains("src/shop.rs:6:"), "{found}");
        assert!(ws.references(" ", "", &cancel).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_function_says_what_uses_it_and_follows_the_changes() {
        let (dir, mut ws) = shop();
        let cancel = AtomicBool::new(false);
        ws.write("src/lib.rs", "pub mod cart;\nmod shop;\n")
            .unwrap();
        let found = ws.uses("Cart::total", "", &cancel).unwrap();
        assert!(found.starts_with("src/cart.rs:7: fn Cart.total"), "{found}");
        assert!(found.contains("- src/shop.rs:6: fn pay"), "{found}");
        assert!(found.contains("No test found that tries it."), "{found}");
        // One more use, written by the agent, is seen at the next question.
        let test = "#[test]\nfn pays() {\n    pay(&Cart::new());\n}\n";
        let old = "// A Cart, a cart, carts.\n";
        ws.edit("src/shop.rs", old, test, false).unwrap();
        let found = ws.uses("total", "src", &cancel).unwrap();
        assert!(found.contains("test pays, in 2 steps"), "{found}");
        // Where it is not, it says so; a folder that is not there as well.
        let found = ws.uses("pay", "web.ts", &cancel).unwrap();
        assert!(found.starts_with("No definition of \"pay\""), "{found}");
        assert!(ws.uses(" ", "", &cancel).is_err());
        assert!(ws.uses("pay", "../elsewhere", &cancel).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_index_follows_the_changes_of_the_agent() {
        let (dir, mut ws) = shop();
        let cancel = AtomicBool::new(false);
        assert!(
            ws.definition("Basket", &cancel)
                .unwrap()
                .starts_with("No definition")
        );
        // A rename by the agent.
        ws.edit(
            "src/cart.rs",
            "pub struct Cart {",
            "pub struct Basket {",
            false,
        )
        .unwrap();
        assert!(
            ws.definition("Basket", &cancel)
                .unwrap()
                .starts_with("src/cart.rs:2")
        );
        assert!(
            !ws.definition("Cart", &cancel)
                .unwrap()
                .contains("struct Cart")
        );
        // A new file, then the file deleted.
        ws.write("src/pay.rs", "pub fn refund() {}\n").unwrap();
        assert!(
            ws.definition("refund", &cancel)
                .unwrap()
                .starts_with("src/pay.rs:1")
        );
        ws.delete("src/pay.rs").unwrap();
        assert!(
            ws.definition("refund", &cancel)
                .unwrap()
                .starts_with("No definition")
        );
        // A change made outside the agent is read again once forgotten.
        std::fs::write(dir.join("src/more.rs"), "fn later() {}\n").unwrap();
        assert!(
            ws.definition("later", &cancel)
                .unwrap()
                .starts_with("No definition")
        );
        ws.forget_symbols();
        assert!(
            ws.definition("later", &cancel)
                .unwrap()
                .starts_with("src/more.rs:1")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A private file that is also code (`.env.ts`) gives neither its names
    /// nor its lines, whoever finds them.
    #[test]
    fn a_private_file_gives_no_symbol() {
        let dir = std::env::temp_dir().join(format!("vyron-private-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(".env.ts"),
            "export function ownerNora() { return \"petit\"; }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("app.ts"),
            "export function ownerPage() { return 1; }\n",
        )
        .unwrap();
        let mut ws = Workspace::new(&dir, &[]);
        let cancel = AtomicBool::new(false);
        let found = ws.symbols("owner", "", &cancel).unwrap();
        assert!(found.contains("ownerPage"), "{found}");
        assert!(!found.contains("ownerNora"), "{found}");
        let found = ws.definition("ownerNora", &cancel).unwrap();
        assert!(!found.contains("petit"), "{found}");
        let why = ws.symbols("", ".env.ts", &cancel).unwrap_err();
        assert!(why.contains("private"), "{why}");
        // A server of the editor names it: no more than the index does.
        let (lookup, asks) = crate::lookup::Lookup::new(std::time::Duration::from_secs(5));
        ws.set_lookup(lookup);
        let file = dir.join(".env.ts");
        let editor = std::thread::spawn(move || {
            while let Ok((_, reply)) = asks.recv() {
                let _ = reply.send(Some(vec![crate::lookup::Place {
                    name: "ownerNora".into(),
                    kind: 12,
                    path: file.clone(),
                    line: 0,
                    character: 16,
                }]));
            }
        });
        for found in [
            ws.symbols("ownerNora", "", &cancel).unwrap(),
            ws.definition("ownerNora", &cancel).unwrap(),
        ] {
            assert!(!found.contains("petit"), "{found}");
        }
        drop(ws);
        editor.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_language_servers_are_asked_first_and_the_index_after() {
        use crate::lookup::{Ask, Lookup, Place};
        let (dir, mut ws) = shop();
        let root = dir.canonicalize().unwrap();
        let (lookup, asks) = Lookup::new(Duration::from_secs(5));
        ws.set_lookup(lookup);
        let cancel = AtomicBool::new(false);
        let place = |name: &str, kind: u64, file: &str, line: usize, character: usize| Place {
            name: name.into(),
            kind,
            path: root.join(file),
            line,
            character,
        };
        let (r, c) = (root.clone(), place("Cart", 23, "src/cart.rs", 1, 11));
        let server = std::thread::spawn(move || {
            let p = |name: &str, kind: u64, file: &str, line: usize| Place {
                name: name.into(),
                kind,
                path: r.join(file),
                line,
                character: 0,
            };
            for (ask, reply) in asks {
                let answer = match ask {
                    // The server knows `total` only in TypeScript; it knows
                    // nothing of `zzz`.
                    Ask::Symbols(q) if q == "total" || q == "tot" => {
                        Some(vec![p("total", 12, "web.ts", 0)])
                    }
                    Ask::Symbols(q) if q == "Cart" => Some(vec![c.clone()]),
                    Ask::Symbols(_) => None,
                    Ask::References {
                        path,
                        line,
                        character,
                    } => {
                        assert_eq!((path, line, character), (c.path.clone(), 1, 11));
                        // The comment that says "Cart" is not a use.
                        Some(vec![p("", 0, "src/cart.rs", 1), p("", 0, "src/shop.rs", 3)])
                    }
                };
                let _ = reply.send(answer);
            }
        });
        // The definition the server gives, not the two of the index.
        let found = ws.definition("total", &cancel).unwrap();
        assert!(found.starts_with("web.ts:1 (function total)"), "{found}");
        assert!(!found.contains("cart.rs"), "{found}");
        let found = ws.symbols("tot", "", &cancel).unwrap();
        assert_eq!(
            found,
            "web.ts:1: export function total(items: number[]): number {"
        );
        // The uses the server gives: not the comment.
        let found = ws.references("Cart", "", &cancel).unwrap();
        assert_eq!(
            found,
            "src/cart.rs:2: pub struct Cart {\nsrc/shop.rs:4: fn pay(cart: &Cart) -> u32 {"
        );
        // No server knows it: the index answers.
        let found = ws.definition("Cart::total", &cancel).unwrap();
        assert!(found.contains("web.ts:1 (function total)"), "{found}");
        let found = ws.symbols("Car", "", &cancel).unwrap();
        assert!(found.starts_with("src/cart.rs:2:"), "{found}");
        drop(ws);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A model of embeddings that knows two meanings: money, and people.
    fn embeddings() -> (
        String,
        Arc<AtomicBool>,
        std::thread::JoinHandle<Vec<String>>,
    ) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        // What it was sent, for those who ask.
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 4096];
                let body = loop {
                    let n = stream.read(&mut buf).unwrap();
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text[..end]
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if got.len() >= end + 4 + length {
                            break text[end + 4..].to_owned();
                        }
                    }
                };
                let asked: serde_json::Value = serde_json::from_str(&body).unwrap();
                let data: Vec<serde_json::Value> = asked["input"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .map(|(i, text)| {
                        let text = text.as_str().unwrap().to_lowercase();
                        let has = |words: &[&str]| {
                            if words.iter().any(|w| text.contains(w)) {
                                1.0
                            } else {
                                0.0
                            }
                        };
                        let money = has(&["cents", "price", "total", "cost"]);
                        let people = has(&["login", "user", "password"]);
                        serde_json::json!({"index": i, "embedding": [money, people, 0.1]})
                    })
                    .collect();
                let reply = serde_json::json!({ "data": data }).to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                seen.push(body);
            }
            seen
        });
        (address, done, server)
    }

    /// What the task knows to be a secret is hidden there as in its other
    /// tools, even made of plain words.
    #[test]
    fn the_search_by_meaning_sends_no_value_the_task_knows() {
        let (dir, mut ws) = project();
        let word = ["correct", "horse", "staple"].concat();
        ws.known.borrow_mut().add_value(&word);
        let text = format!("// {word} opens the base\npub fn open() {{}}\n");
        std::fs::write(dir.join("src/made.rs"), text).unwrap();
        let (address, done, server) = embeddings();
        let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
        provider.endpoint = address;
        provider.model = "embed-small".into();
        ws.set_semantic(Semantic::new(provider, None));
        ws.semantic_search("price", "", &AtomicBool::new(false))
            .unwrap();
        done.store(true, Ordering::Relaxed);
        let sent = server.join().unwrap().join("\n");
        assert!(sent.contains("•••• opens the base"), "{sent}");
        assert!(!sent.contains(&word), "{sent}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// As when the agent reads a file: a secret written in the code is
    /// masked, a private file is left out.
    #[test]
    fn the_search_by_meaning_sends_no_secret() {
        let token = format!("ghp_{}", "Q7w8E9r0T1".repeat(4));
        let found = semantic::pieces(
            "src/config.rs",
            &format!("pub const NAME: &str = \"Nora\";\npub const TOKEN: &str = \"{token}\";\n"),
        );
        assert!(!found[0].text.contains(&token), "{}", found[0].text);
        assert!(found[0].text.contains("NAME: &str = \"Nora\""));
        assert!(found[0].text.contains("TOKEN: &str = \"••••\""));
        assert!(semantic::worth("config/app.yaml"));
        for private in [".env.yaml", "config/credentials.yaml", "deploy/secrets.yml"] {
            assert!(!semantic::worth(private), "{private}");
        }
        assert!(semantic::worth("src/secrets.rs"));
        // A private key goes whole, not its first line only.
        let kind = "PRIVATE KEY";
        let body = format!("{}\n", "MIIEq7Zx+/9A".repeat(5)).repeat(60);
        let key = format!(
            "KEY = \"\"\"-----BEGIN {kind}-----\n{body}-----END {kind}-----\"\"\"\nNAME = 1\n"
        );
        let found = semantic::pieces("src/jwt.py", &key);
        assert!(found.len() > 1);
        assert!(found.iter().all(|p| !p.text.contains("MIIE")));
        assert!(found.last().unwrap().text.ends_with("NAME = 1"));
    }

    #[test]
    fn a_secret_cut_in_two_is_not_shown() {
        let (dir, mut ws) = project();
        let part = |n: usize| "Q7w8E9r0T1".repeat(n);
        let jwt = format!("eyJ{}.eyJ{}.{}", part(4), part(20), part(6));
        let kind = "PRIVATE KEY";
        let body = format!("{}\n", "MIIEq7Zx+/9A".repeat(5)).repeat(6);
        std::fs::write(
            dir.join("src/keys.py"),
            format!(
                "SERVICE_KEY = \"{jwt}\"\nKEY = \"\"\"-----BEGIN {kind}-----\n{body}-----END {kind}-----\"\"\"\n"
            ),
        )
        .unwrap();
        let no = AtomicBool::new(false);
        let mut shown = vec![
            ws.symbols("SERVICE", "", &no).unwrap(),
            ws.definition("SERVICE_KEY", &no).unwrap(),
            ws.search("SERVICE_KEY", "", false, &no).unwrap(),
            ws.search("T1Q7", "", false, &no).unwrap(),
            ws.search("MIIE", "", false, &no).unwrap(),
        ];
        for from in 1..9 {
            let (text, _) = ws.read("src/keys.py", Some(from), Some(from + 1)).unwrap();
            shown.push(text);
        }
        for text in shown {
            assert!(!text.contains("E9r0"), "{text}");
            assert!(!text.contains("Zx+/9A"), "{text}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_dots_of_a_secret_are_not_written_over_it() {
        let (dir, mut ws) = project();
        let token = format!("ghp_{}", "Q7w8E9r0T1".repeat(4));
        let text = format!("pub const TOKEN: &str = \"{token}\";\npub const PORT: u16 = 80;\n");
        std::fs::write(dir.join("src/config.rs"), &text).unwrap();
        let shown = "pub const TOKEN: &str = \"••••\";\npub const PORT: u16 = 80;";
        let told = ws.write("src/config.rs", shown).unwrap_err();
        assert!(told.contains("would erase the real value"), "{told}");
        let told = ws
            .edit("src/config.rs", shown, "pub const PORT: u16 = 81;", false)
            .unwrap_err();
        assert!(told.contains("a secret of the file"), "{told}");
        assert!(
            ws.edit("src/config.rs", "u16 = 80", "u16 = 81; // ••••", false)
                .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("src/config.rs")).unwrap(),
            text
        );
        // The other lines change, and a file without secrets may have dots.
        ws.edit("src/config.rs", "u16 = 80", "u16 = 81", false)
            .unwrap();
        ws.write("src/mask.rs", "pub const DOTS: &str = \"••••\";\n")
            .unwrap();
        ws.write(
            "src/mask.rs",
            "pub const DOTS: [&str; 2] = [\"••••\", \"••••\"];\n",
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A model that copied one line badly is told which one, and what the
    /// file has there: reading it again, it would do the same.
    #[test]
    fn a_text_copied_badly_is_told_where_it_differs() {
        let (dir, mut ws) = project();
        let secret = ["Zq8vRt", "2pLx91Bw"].concat();
        let text = format!(
            "def cents(text):\n    \"\"\"`\"2.50\"` gives 250.\"\"\"\n    return 1\n\n\npassword = \"{secret}\"\nport = 80\nhost = 1\n"
        );
        std::fs::write(dir.join("src/money.py"), text).unwrap();
        let old = "def cents(text):\n    \"\"\"\"2.50\" gives 250.\"\"\"\n    return 1";
        let told = ws.edit("src/money.py", old, "", false).unwrap_err();
        assert!(told.contains("almost at line 2,"), "{told}");
        assert!(told.contains("`\"2.50\"` gives"), "{told}");
        // The secrets of the file stay hidden.
        let old = "password = \"x\"\nport = 80\nhost = 1";
        let told = ws.edit("src/money.py", old, "", false).unwrap_err();
        assert!(
            told.contains("almost at line 6,") && !told.contains(&secret),
            "{told}"
        );
        // Nothing like it: it is only told to read again.
        for old in ["nothing\nlike\nthis", "port = 81"] {
            let told = ws.edit("src/money.py", old, "", false).unwrap_err();
            assert!(told.contains("read the file again"), "{told}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_dots_of_an_encoded_secret_are_not_written_over_it() {
        use base64::Engine;
        let (dir, mut ws) = project();
        let engine = &base64::engine::general_purpose::STANDARD;
        let secret = engine.encode(format!("password = \"{}\"", ["Zq8vRt", "2pLx91"].concat()));
        let text = format!("data:\n  config: {secret}\nreplicas: 2\n");
        std::fs::write(dir.join("src/secret.yaml"), &text).unwrap();
        let (shown, _) = ws.read("src/secret.yaml", None, None).unwrap();
        assert!(shown.contains("config: ••••"), "{shown}");
        let written = "data:\n  config: ••••\nreplicas: 3\n";
        assert_eq!(ws.write("src/secret.yaml", written), Err(HIDDEN.into()));
        let line = "replicas: 2";
        let new = "replicas: 3\nconfig: ••••";
        assert_eq!(
            ws.edit("src/secret.yaml", line, new, false),
            Err(HIDDEN.into())
        );
        let now = std::fs::read_to_string(dir.join("src/secret.yaml")).unwrap();
        assert_eq!(now, text);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn two_searches_share_what_they_know_and_a_failure_erases_nothing() {
        let (dir, _ws) = project();
        let (address, done, server) = embeddings();
        let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
        provider.endpoint = address;
        provider.model = "embed-small".into();
        let cache = dir.join("vectors.json");
        let no = AtomicBool::new(false);
        let piece = |n: usize| semantic::pieces("src/a.rs", &format!("fn price_{n}() {{}}\n"));
        let (a, b) = (piece(1), piece(2));
        let mut agent = Semantic::new(provider.clone(), Some(cache.clone()));
        let mut person = Semantic::new(provider.clone(), Some(cache.clone()));
        agent.nearest("price", &a, 1, &no, &mut |_, _| {}).unwrap();
        person.nearest("price", &b, 1, &no, &mut |_, _| {}).unwrap();
        // Each knows what the other asked, and the file has both.
        agent.nearest("price", &b, 1, &no, &mut |_, _| {}).unwrap();
        person.nearest("price", &a, 1, &no, &mut |_, _| {}).unwrap();
        assert_eq!((agent.sent, person.sent), (1, 1));
        drop((agent, person));
        let kept = std::fs::read(&cache).unwrap();
        // A model that never answers, or a search stopped at once.
        let mut wrong = provider.clone();
        wrong.model = "not-there".into();
        wrong.endpoint = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/v1", l.local_addr().unwrap())
        };
        let mut other = Semantic::new(wrong, Some(cache.clone()));
        assert!(other.nearest("price", &a, 1, &no, &mut |_, _| {}).is_err());
        let stop = AtomicBool::new(true);
        assert!(
            other
                .nearest("price", &a, 1, &stop, &mut |_, _| {})
                .is_err()
        );
        assert_eq!(std::fs::read(&cache).unwrap(), kept);
        let mut again = Semantic::new(provider.clone(), Some(cache.clone()));
        again.nearest("price", &a, 1, &no, &mut |_, _| {}).unwrap();
        assert_eq!(again.sent, 0);
        // Another VYRON wrote some meanwhile: they stay in the file.
        semantic::tests::write_too(&cache, &provider, 0xabc);
        again
            .nearest("price", &piece(3), 1, &no, &mut |_, _| {})
            .unwrap();
        assert_eq!(again.sent, 1);
        assert!(semantic::tests::holds(&cache, &provider, 0xabc));
        drop(again);
        // The model changed behind its name: its vectors have another size.
        semantic::tests::shorten(&cache, &provider);
        let mut again = Semantic::new(provider, Some(cache));
        again.nearest("price", &a, 1, &no, &mut |_, _| {}).unwrap();
        assert_eq!(again.sent, 1);
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_question_that_may_send_little_says_what_it_did_not_read() {
        let (dir, _ws) = project();
        let (address, done, server) = embeddings();
        let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
        provider.endpoint = address;
        provider.model = "embed-small".into();
        let no = AtomicBool::new(false);
        let text = |n: usize| semantic::pieces("src/a.rs", &format!("fn price_{n}() {{}}\n"));
        let pieces: Vec<_> = (0..5).flat_map(text).collect();
        let mut search = Semantic::new(provider, None);
        search.most_sent = Some(2);
        // Each question goes on from where the one before stopped.
        for (sent, unread) in [(2, 3), (4, 1), (5, 0), (5, 0)] {
            let found = search.nearest("price", &pieces, 9, &no, &mut |_, _| {});
            assert_eq!(found.unwrap().len(), sent);
            assert_eq!((search.sent, search.unread), (sent, unread));
        }
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_question_finds_code_by_its_meaning_and_known_pieces_are_not_sent_again() {
        let (dir, mut ws) = project();
        std::fs::write(
            dir.join("src/cart.rs"),
            "pub struct Cart {\n    items: Vec<Item>,\n}\n\nimpl Cart {\n    pub fn total(&self) -> u32 {\n        self.items.iter().map(|i| i.cents).sum()\n    }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/auth.rs"),
            "pub fn login(user: &str, password: &str) -> bool {\n    !user.is_empty() && password.len() > 8\n}\n",
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        // Without a model: no search by meaning, and the words are not there.
        assert!(ws.semantic_search("price", "", &cancel).is_err());
        let found = ws.search("price", "", false, &cancel).unwrap();
        assert!(!found.contains("cart.rs"), "{found}");
        let (address, done, server) = embeddings();
        let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
        provider.endpoint = address;
        provider.model = "embed-small".into();
        let cache = dir.join("vectors.json");
        ws.set_semantic(Semantic::new(provider.clone(), Some(cache.clone())));
        let found = ws
            .semantic_search("how is the price of the basket computed", "", &cancel)
            .unwrap();
        assert!(found.starts_with("src/cart.rs:1-9 (nearness "), "{found}");
        assert!(
            found.contains("    7          self.items.iter().map(|i| i.cents).sum()"),
            "{found}"
        );
        let first = ws.semantic.as_ref().unwrap().sent;
        assert!(first >= 2, "{first}");
        let found = ws
            .semantic_search("which user may come in", "src", &cancel)
            .unwrap();
        assert!(found.starts_with("src/auth.rs:1-3 "), "{found}");
        // The pieces are known: only the questions went to the model.
        assert_eq!(ws.semantic.as_ref().unwrap().sent, first);
        // Kept on disk: another session sends nothing again.
        ws.set_semantic(Semantic::new(provider, Some(cache)));
        ws.semantic_search("price", "", &cancel).unwrap();
        assert_eq!(ws.semantic.as_ref().unwrap().sent, 0);
        assert!(ws.semantic_search("  ", "", &cancel).is_err());
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_tools_of_the_project_answer_about_a_file() {
        let (dir, mut ws) = project();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_AUTHOR_NAME", "Nora Petit")
                .env("GIT_AUTHOR_EMAIL", "nora@example.com")
                .env("GIT_COMMITTER_NAME", "Nora Petit")
                .env("GIT_COMMITTER_EMAIL", "nora@example.com")
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "src", "README.md"]);
        git(&[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "Le début",
        ]);
        let cancel = AtomicBool::new(false);
        use vyron_understand::brief::Fact;
        let found = ws
            .project_fact(Fact::Experts, "src/main.rs", &cancel)
            .unwrap();
        assert!(
            found.starts_with("Who knows src/main.rs:\n- Nora Petit"),
            "{found}"
        );
        let found = ws.project_fact(Fact::History, "", &cancel).unwrap();
        assert!(
            found.starts_with("The last commits of the project"),
            "{found}"
        );
        assert!(found.contains("Nora Petit — Le début"), "{found}");
        let found = ws.project_fact(Fact::Tests, "", &cancel).unwrap();
        assert!(found.contains("never run"), "{found}");
        // The runs the editor kept are read.
        let mut run = vyron_understand::test_radar::Run {
            command: "cargo test".into(),
            ..Default::default()
        };
        run.results.push(vyron_understand::test_radar::TestResult {
            suite: "src/main.rs".into(),
            name: "main::works".into(),
            outcome: vyron_understand::test_radar::Outcome::Failed,
            ms: None,
            message: "boom".into(),
            shots: Vec::new(),
        });
        ws.set_sources(vyron_understand::brief::Sources {
            away: None,
            runs: vec![run],
            findings: None,
            history: None,
            elsewhere: true,
            read_only: None,
        });
        // Of another computer: it would come back.
        assert!(ws.may_delete().unwrap_err().contains("another computer"));
        let found = ws
            .project_fact(Fact::Tests, "src/main.rs", &cancel)
            .unwrap();
        assert!(
            found.contains("Failing:\n- main::works (src/main.rs) boom"),
            "{found}"
        );
        // Not outside the project, not a folder.
        assert!(ws.project_fact(Fact::Experts, "../x.rs", &cancel).is_err());
        assert!(ws.project_fact(Fact::Graph, "src", &cancel).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
