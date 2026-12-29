//! The projects of another computer, by `ssh`: a folder there is opened here
//! as any other, a file comes when it is opened, and what is saved goes back.
//!
//! The engine is [`vyron_ssh`]. Here is what the window asks of it, always in
//! a task: the network never keeps the interface waiting. One connection does
//! one thing at a time; when it falls, everything goes on here, and what was
//! saved leaves once it is back.
//!
//! Nothing of such a folder runs on this computer: its files are not all
//! here, and it is not where the project works.

mod daily;
mod git;
mod line;
mod programs;
mod terminals;
pub(crate) mod words;

use crate::workbench::Workbench;
pub(crate) use daily::{Forget, UNUSED_DAYS};
pub(crate) use git::GitIs;
use git::GitThere;
use line::{Arrived, Back, Did, Doing, Job, Line, Way};
pub(crate) use line::{Asked, Cannot, Connecting};
use programs::Programs;
pub(crate) use programs::SearchThere;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
pub(crate) use terminals::Held;
use vyron_core::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::Away;
use vyron_filesystem::projects::ProjectId;
use vyron_panel::task::{Ended, Task, Writes};
use vyron_platform_core::{By, Changes};
use vyron_ssh::mirror::{Agreed, Came, Copy, Inside, List, Seen, Trouble, Went};
use vyron_ssh::{Address, Mirror, Ssh, Why};

/// How long after a connection fell it is tried again, each time.
const AGAIN: [f64; 5] = [1.0, 2.0, 5.0, 15.0, 30.0];
/// How often a connection at rest is looked at.
const LOOK: f64 = 2.0;
/// How long the window waits for the last files to leave, once it closes.
const LAST: Duration = Duration::from_secs(10);
/// How often a copy that is open says so.
const DAY: f64 = 24.0 * 3600.0;
/// The files brought at once: one that is opened does not wait for more.
const TOGETHER: usize = 32;

/// An answer of the person, kept until VYRON closes, for this computer and
/// this very question.
struct Kept {
    computer: String,
    question: String,
    answer: vyron_ssh::ask::Secret,
}

/// What VYRON knows of the other computers.
#[derive(Default)]
pub struct Remotes {
    /// The window that opens a folder.
    pub(crate) opening: Opening,
    project: Option<Project>,
    /// Which `ssh`, when it is not that of the system.
    ssh: Option<Ssh>,
    /// Where the copies are, as the disk names it.
    base: Option<PathBuf>,
    /// The copies here.
    places: Vec<Copy>,
    kept: Vec<Kept>,
    /// The copies too old to stay, on their way out.
    old: Option<Task<Vec<Copy>>>,
    /// A folder that was just read, about to be opened.
    arrived: Option<Arrived>,
    /// What was saved in projects closed since, on its way.
    parting: Vec<Job>,
    /// The Git of those, that ends a command.
    git_parting: Vec<Arc<GitThere>>,
    /// When the window began to wait for it, to close.
    closing: Option<Instant>,
    /// The person knows that something stays here, and closes.
    told: bool,
}

/// The window that opens a folder of another computer.
#[derive(Default)]
pub(crate) struct Opening {
    pub(crate) open: bool,
    pub(crate) focus: bool,
    pub(crate) address: String,
    /// The computers of the settings of `ssh`.
    pub(crate) hosts: Vec<String>,
    pub(crate) connecting: Option<Connecting>,
    pub(crate) trouble: Option<(Address, Cannot)>,
    /// A copy the person wants to forget.
    pub(crate) forget: Option<Forget>,
}

/// A file the person opened, that is on its way.
struct Wanted {
    name: String,
    path: PathBuf,
    preview: bool,
}

/// The project open, when it is on another computer.
pub(crate) struct Project {
    mirror: Arc<Mirror>,
    list: Option<Arc<List>>,
    away: Option<Arc<Away>>,
    /// The connection, while nothing uses it.
    line: Option<Line>,
    job: Option<Job>,
    connecting: Option<Connecting>,
    /// Why there is no connection.
    trouble: Option<Cannot>,
    tries: usize,
    again_at: Option<f64>,
    looked: f64,
    /// It fell, and was not back since.
    fell: bool,
    /// The files to bring, in their order.
    bring: Vec<String>,
    /// How many were asked for together, and how many came.
    asked: usize,
    came: usize,
    wanted: Vec<Wanted>,
    to_note: Vec<PathBuf>,
    noting: Option<Task<Option<Vec<String>>>>,
    /// What waits was read before the end of another work.
    recount: bool,
    waiting: BTreeSet<String>,
    /// Those that wait for the person.
    stuck: BTreeMap<String, Went>,
    agreed: BTreeMap<String, Agreed>,
    /// Those the person saved: told once they are there.
    loud: BTreeSet<String>,
    compare: Option<String>,
    /// The names to change there, in their order.
    names: VecDeque<Doing>,
    /// When to look again at what changes there, and the open files that come
    /// next.
    news_at: f64,
    turn: usize,
    /// The files that changed there, to bring again; and how those that were
    /// asked for were then: their size and their time.
    renew: Vec<String>,
    seen: BTreeMap<String, (u64, u32)>,
    /// When it was last noted that it is open.
    touched: Option<f64>,
    /// The other windows leave the copy where it is.
    _inside: Option<Inside>,
    /// Another window sends its files: until then.
    busy_until: f64,
    /// The window about it.
    pub(crate) window: bool,
    /// It opened alone, for a question of `ssh`: it closes alone too.
    window_asks: bool,
    /// What the programs there do for VYRON.
    pub(crate) programs: Programs,
}

/// How a project of another computer is, in a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    Connecting,
    Connected,
    Sending(usize),
    Bringing(usize, usize),
    Lost,
}

impl Project {
    fn new(mirror: Arc<Mirror>, now: f64) -> Project {
        let list = mirror.last_list().map(Arc::new);
        let away = list.as_ref().and_then(|list| mirror.away(list).ok());
        Project {
            away: away.map(Arc::new),
            list,
            line: None,
            job: None,
            connecting: None,
            trouble: None,
            tries: 0,
            again_at: None,
            looked: now,
            fell: false,
            bring: Vec::new(),
            asked: 0,
            came: 0,
            wanted: Vec::new(),
            to_note: Vec::new(),
            noting: None,
            recount: false,
            waiting: BTreeSet::new(),
            stuck: BTreeMap::new(),
            agreed: BTreeMap::new(),
            loud: BTreeSet::new(),
            compare: None,
            names: VecDeque::new(),
            news_at: 0.0,
            turn: 0,
            renew: Vec::new(),
            seen: BTreeMap::new(),
            touched: None,
            _inside: mirror.enter().ok(),
            busy_until: 0.0,
            window: false,
            window_asks: false,
            programs: Programs::default(),
            mirror,
        }
    }

    /// The folder of its files here.
    pub(crate) fn folder(&self) -> &Path {
        self.mirror.folder()
    }

    /// Where it comes from.
    pub(crate) fn address(&self) -> &Address {
        self.mirror.address()
    }

    /// The other computer, as the person names it.
    pub(crate) fn computer(&self) -> &str {
        self.address().host()
    }

    /// Which of its files are only there, once known.
    pub(crate) fn away(&self) -> Option<&Arc<Away>> {
        self.away.as_ref()
    }

    pub(crate) fn list(&self) -> Option<&List> {
        self.list.as_deref()
    }

    pub(crate) fn connecting(&mut self) -> Option<&mut Connecting> {
        self.connecting.as_mut()
    }

    /// Closes the window that opened alone for a question, once none is left.
    /// True when it did.
    fn asked_enough(&mut self) -> bool {
        let files = self.connecting.as_ref().is_some_and(|c| c.asked.is_some());
        let programs = &mut self.programs;
        if files || programs.asking().is_some() || programs.asking_terminal().is_some() {
            return false;
        }
        let closes = std::mem::take(&mut self.window_asks) && self.window;
        self.window &= !closes;
        closes
    }

    pub(crate) fn trouble(&self) -> Option<&Cannot> {
        self.trouble.as_ref()
    }

    /// How many files are not there yet.
    pub(crate) fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Those that wait for the person, and why.
    pub(crate) fn stuck(&self) -> &BTreeMap<String, Went> {
        &self.stuck
    }

    /// Those that only wait for their turn, or for the connection.
    pub(crate) fn others(&self) -> impl Iterator<Item = &String> {
        let turn = |file: &&String| !self.stuck.contains_key(*file);
        self.waiting.iter().filter(turn)
    }

    /// The files the person opened, that are on their way.
    pub(crate) fn is_wanted(&self) -> bool {
        !self.wanted.is_empty()
    }

    pub(crate) fn is_connected(&self) -> bool {
        self.line.is_some() || self.job.is_some()
    }

    /// Whether there is no connection, even while one is tried again.
    pub(crate) fn is_cut(&self) -> bool {
        self.state() == State::Lost || self.fell && !self.is_connected()
    }

    pub(crate) fn state(&self) -> State {
        match self.job.as_ref().map(|job| &job.doing) {
            Some(Doing::Sending) => State::Sending(self.sendable().max(1)),
            _ if self.asked > 0 && self.is_connected() => State::Bringing(self.came, self.asked),
            _ if self.is_connected() => State::Connected,
            _ if self.connecting.is_some() => State::Connecting,
            _ => State::Lost,
        }
    }

    /// How many files can leave without the person.
    fn sendable(&self) -> usize {
        let free =
            |file: &&String| !self.stuck.contains_key(*file) || self.agreed.contains_key(*file);
        self.waiting.iter().filter(free).count()
    }

    /// Whether something that was saved is still on its way.
    fn is_leaving(&self) -> bool {
        let noted = self.to_note.is_empty() && self.noting.is_none();
        !noted || self.is_connected() && (self.sendable() > 0 || self.is_changing_names())
    }

    /// Whether nothing is being counted, and nothing is asked of the
    /// connection.
    #[cfg(test)]
    pub(crate) fn is_quiet(&self) -> bool {
        let noted = self.noting.is_none() && self.to_note.is_empty() && !self.recount;
        noted && self.touched.is_some() && self.connecting.is_none() && self.job.is_none()
    }

    /// Whether a name there is about to change, or changing.
    fn is_changing_names(&self) -> bool {
        let job = self.job.as_ref();
        !self.names.is_empty() || job.is_some_and(|job| job.doing.changes_names())
    }

    /// Whether nothing else is asked of the connection.
    fn is_at_rest(&self) -> bool {
        let asked = !self.bring.is_empty() || !self.renew.is_empty() || !self.names.is_empty();
        self.line.is_some() && self.list.is_some() && self.compare.is_none() && !asked
    }

    /// The next work of the connection, if it is free. Nothing comes again
    /// while the person is asked about a file.
    fn next(&mut self, now: f64, is_asked: bool) -> Option<Doing> {
        self.line.as_ref()?;
        if let Some(file) = self.compare.take() {
            return Some(Doing::Reading(file));
        }
        // Git changes the files there: what is here goes and comes after.
        if self.programs.git.is_acting() {
            return None;
        }
        if !self.bring.is_empty() && self.list.is_some() {
            let some = self.bring.len().min(TOGETHER);
            let files = self.bring.drain(..some).collect();
            return Some(Doing::Bringing(files, self.bring.is_empty()));
        }
        // What waits is known once everything is noted.
        let noted = self.noting.is_none() && self.to_note.is_empty() && !self.recount;
        if !noted {
            return None;
        }
        if self.sendable() > 0 {
            return (now >= self.busy_until).then_some(Doing::Sending);
        }
        // What was saved is there: its name may change.
        if self.list.is_some()
            && let Some(doing) = self.names.pop_front()
        {
            return Some(doing);
        }
        if is_asked {
            return None;
        }
        let some = self.renew.len().min(TOGETHER);
        let files: Vec<String> = self.renew.drain(..some).collect();
        (!files.is_empty()).then_some(Doing::Renewing(files))
    }

    /// Asks for files, the first ones being those of the person.
    fn ask_for(&mut self, files: Vec<String>, first: bool) {
        let new: Vec<String> = files
            .into_iter()
            .filter(|file| !self.bring.contains(file))
            .collect();
        self.asked += new.len();
        let at = if first { 0 } else { self.bring.len() };
        self.bring.splice(at..at, new);
    }

    /// There is no connection any more.
    fn fall(&mut self, why: Cannot, now: f64) {
        self.line = None;
        self.renew.clear();
        self.seen.clear();
        self.news_at = 0.0;
        (self.asked, self.came) = (self.bring.len(), 0);
        self.again_at = why.is_tried_again().then(|| {
            let after = AGAIN[self.tries.min(AGAIN.len() - 1)];
            now + after
        });
        self.tries += 1;
        self.trouble = Some(why);
    }
}

impl Remotes {
    /// The project open, when it is on another computer.
    pub(crate) fn project(&self) -> Option<&Project> {
        self.project.as_ref()
    }

    pub(crate) fn project_mut(&mut self) -> Option<&mut Project> {
        self.project.as_mut()
    }

    /// The copies here, the last opened first.
    pub(crate) fn places(&self) -> &[Copy] {
        &self.places
    }

    fn place_of(&self, path: &Path) -> Option<&Copy> {
        self.places.iter().find(|p| path.starts_with(&p.folder))
    }

    /// Whether `folder` is where the copies are kept, or in it.
    pub(crate) fn holds(&self, folder: &Path) -> bool {
        self.base.as_ref().is_some_and(|b| folder.starts_with(b))
    }

    /// Connects with this `ssh`, and not with that of the system.
    pub fn connect_with(&mut self, ssh: Ssh) {
        self.ssh = Some(ssh);
    }
}

impl Workbench {
    /// Runs a command of the other computers; false when it is not one.
    pub(crate) fn run_ssh(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::OpenSshFolder => {
                self.ssh_places();
                let home = directories::UserDirs::new();
                let hosts = home.map(|dirs| vyron_ssh::hosts(dirs.home_dir()));
                let opening = &mut self.ssh.opening;
                opening.hosts = hosts.unwrap_or_default();
                (opening.open, opening.focus) = (true, true);
            }
            CommandId::ShowSshFolder => match self.ssh.project_mut() {
                Some(p) => (p.window, p.window_asks) = (true, false),
                None => self.say(Level::Info, self.strings().ss_none_open.to_owned()),
            },
            _ => return false,
        }
        true
    }

    // ── The copies ──────────────────────────────────────────────────────

    /// At launch: nothing runs in the copies, whatever file of theirs is
    /// opened first.
    /// `folder` is about to be opened.
    pub(crate) fn ssh_start(&mut self, folder: Option<PathBuf>) {
        self.ssh_places();
        self.ssh_forget_old(folder);
    }

    /// Reads again which copies are here.
    fn ssh_places(&mut self) {
        let Some(root) = self.paths.as_ref().map(|p| &p.remote) else {
            return;
        };
        self.ssh.base = std::fs::canonicalize(root).ok();
        let Some(base) = &self.ssh.base else {
            return;
        };
        vyron_git::trust::distrust(base);
        self.ssh.places = vyron_ssh::mirror::copies(base);
    }

    /// Whether `folder` is where the copies are kept, or in it.
    pub(crate) fn is_ssh_folder(&self, folder: &Path) -> bool {
        self.ssh.holds(folder)
    }

    /// Whether the project open is on another computer.
    pub fn is_ssh(&self) -> bool {
        self.ssh.project.is_some()
    }

    /// Whether the project open is not all on this computer because it is on
    /// another one; what is said of a file that is not here follows.
    pub(crate) fn only_elsewhere(&self) -> &'static str {
        let t = self.strings();
        if self.is_ssh() {
            t.ss_only_there
        } else {
            t.oa_only_online
        }
    }

    /// The folder to open for `folder`: the files, when it is the folder that
    /// keeps them.
    pub(crate) fn ssh_folder(&self, folder: PathBuf) -> PathBuf {
        let kept = |p: &&Copy| p.folder.parent().and_then(Path::parent) == Some(&folder);
        match self.ssh.places.iter().find(kept) {
            Some(place) => place.folder.clone(),
            None => folder,
        }
    }

    /// Why nothing of the project open runs, when it is on another computer.
    pub(crate) fn ssh_runs_nothing(&self) -> Option<String> {
        let p = self.ssh.project()?;
        Some(fill(self.strings().ss_no_run, &[&p.computer()]))
    }

    /// The names to show for a folder of another computer.
    pub(crate) fn ssh_names(&self, path: &Path) -> Option<(String, String)> {
        let place = self.ssh.place_of(path)?;
        let rel = path.strip_prefix(&place.folder).ok()?;
        let name = if rel.as_os_str().is_empty() {
            place.folder.file_name()?
        } else {
            rel.file_name()?
        };
        Some((
            name.to_string_lossy().into_owned(),
            place.address.to_string(),
        ))
    }

    /// The name of the project open, with its computer.
    pub(crate) fn ssh_label(&self) -> Option<String> {
        let p = self.ssh.project()?;
        let name = p.folder().file_name()?.to_string_lossy();
        Some(format!("{name} · {}", p.computer()))
    }

    /// The identity of the project open in this folder: the same wherever
    /// its copy is.
    pub(crate) fn ssh_id(&self, folder: &Path) -> Option<ProjectId> {
        let project = self.ssh.project();
        project
            .filter(|p| p.folder() == folder)
            .map(|p| p.mirror.id())
    }

    /// A folder is about to be opened: whether it is one of another computer.
    /// Its connection is made then.
    pub(crate) fn ssh_enter(&mut self, folder: &Path) -> bool {
        let arrived = self.ssh.arrived.take();
        let place = self.ssh.place_of(folder).cloned();
        let same = |p: &Project| place.as_ref().is_some_and(|c| c.folder == p.folder());
        if self.ssh.project().is_some_and(same) && arrived.is_none() {
            return true;
        }
        self.ssh_leave();
        let Some(place) = place else {
            // Beside them, nothing runs either.
            return self.is_ssh_folder(folder);
        };
        if let Some(arrived) = arrived.filter(|a| a.mirror.folder() == place.folder) {
            let mut project = Project::new(arrived.mirror.clone(), self.now);
            (project.list, project.away) = (Some(arrived.list), Some(arrived.away));
            project.waiting = arrived.waiting.into_iter().collect();
            project.line = Some(arrived.line);
            self.ssh.project = Some(project);
            self.files_changed(arrived.changes);
            return true;
        }
        if let Some(mirror) = Mirror::again(&place, vyron_git::as_git_writes) {
            self.ssh.project = Some(Project::new(Arc::new(mirror), self.now));
            self.ssh_connect(Way::Asked);
        }
        true
    }

    /// The folder is closed. What was saved in it goes on its way, when the
    /// connection is there; else it stays here, and the person is told.
    pub(crate) fn ssh_leave(&mut self) {
        let Some(mut p) = self.ssh.project.take() else {
            return;
        };
        self.ssh_git_leave(&mut p);
        if let Some(job) = p
            .job
            .take_if(|job| matches!(job.doing, Doing::Sending) || job.doing.changes_names())
        {
            self.ssh.parting.push(job);
        } else if let Some(line) = p.line.take()
            && p.sendable() > 0
        {
            let job = self.ssh_work(&p, line, Doing::Sending);
            self.ssh.parting.push(job);
        } else if p.waiting() > 0 {
            let text = self.ssh_kept_here(&p);
            self.say(Level::Warn, text);
        }
    }

    /// That files wait here, and when they leave.
    pub(crate) fn ssh_kept_here(&self, p: &Project) -> String {
        let t = self.strings();
        match p.waiting() {
            1 => fill(t.ss_kept_one, &[&p.computer()]),
            n => fill(t.ss_kept, &[&t.count(n), &p.computer()]),
        }
    }

    // ── The connection ──────────────────────────────────────────────────

    /// The `ssh` to use.
    fn ssh_program(&self) -> Option<Ssh> {
        self.ssh.ssh.clone().or_else(Ssh::found)
    }

    /// The window asks for the folder that was typed.
    pub(crate) fn ssh_open(&mut self, address: Address) {
        let opening = &mut self.ssh.opening;
        opening.trouble = None;
        if opening.connecting.is_some() {
            return;
        }
        // One that is here already is opened at once, whatever the network.
        let place = self.ssh.places.iter().find(|p| p.address == address);
        if let Some(folder) = place.map(|p| p.folder.clone()) {
            self.ssh_open_copy(folder);
            return;
        }
        let going = self.ssh_begin(address.clone(), None, Way::Asked);
        let opening = &mut self.ssh.opening;
        match going {
            Ok(connecting) => opening.connecting = Some(connecting),
            Err(cannot) => opening.trouble = Some((address, cannot)),
        }
    }

    /// Opens a copy that is here.
    pub(crate) fn ssh_open_copy(&mut self, folder: PathBuf) {
        self.ssh.opening.open = false;
        self.open_folder(folder);
    }

    fn ssh_begin(
        &self,
        address: Address,
        known: Option<Arc<Mirror>>,
        way: Way,
    ) -> Result<Connecting, Cannot> {
        let ssh = self.ssh_program().ok_or(Cannot::NoProgram)?;
        let shelf = self.paths.as_ref().map(|p| p.remote.clone());
        let shelf = shelf.ok_or(Cannot::NoProgram)?;
        let exclude = (*self.explorer.exclude).clone();
        let work = line::Work {
            ssh,
            shelf,
            known,
            exclude,
        };
        let wake = self.waker();
        Connecting::begin(work, address, way, &self.repaint, wake)
    }

    /// Makes the connection of the project open.
    fn ssh_connect(&mut self, way: Way) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        p.again_at = None;
        let (address, mirror) = (p.address().clone(), p.mirror.clone());
        let going = self.ssh_begin(address, Some(mirror), way);
        let now = self.now;
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        match going {
            Ok(connecting) => {
                p.connecting = Some(connecting);
            }
            Err(cannot) => p.fall(cannot, now),
        }
    }

    /// The person asks for the connection again.
    pub(crate) fn ssh_retry(&mut self) {
        if let Some(p) = &mut self.ssh.project
            && !p.is_connected()
        {
            // What did not leave for a reason of the disk or of the account
            // may leave now.
            p.stuck
                .retain(|_, went| !matches!(went, Went::Failed(_) | Went::Refused(_)));
            p.connecting = None;
            p.tries = 0;
            self.ssh_connect(Way::Asked);
        }
    }

    // ── What is only there ──────────────────────────────────────────────

    /// Whether a file about to be opened is only there: it is asked for, and
    /// opens once it is here.
    pub(crate) fn ssh_gate(&mut self, path: &Path) -> bool {
        let Some(p) = &self.ssh.project else {
            return false;
        };
        if path.symlink_metadata().is_ok() {
            return false;
        }
        // Its document is still there, with changes of the person.
        if self.docs.iter().any(|d| d.is_file(path)) {
            return false;
        }
        let Some(away) = p.away() else {
            return false;
        };
        let place = crate::domains::online::parts::placed(path);
        let Some(at) = away.named(&place) else {
            if away.count_under(&place) > 0 {
                self.online_reveal(&place);
                return true;
            }
            return false;
        };
        let Some(name) = p.mirror.name(&at) else {
            return false;
        };
        let (computer, connected) = (p.computer().to_owned(), p.is_connected());
        let preview = self.files.preview_wanted.as_deref() == Some(path);
        let t = self.strings();
        if let Some(p) = &mut self.ssh.project {
            if preview {
                p.wanted.retain(|wanted| !wanted.preview);
            }
            match p.wanted.iter_mut().find(|wanted| wanted.name == name) {
                Some(wanted) => wanted.preview &= preview,
                None => p.wanted.push(Wanted {
                    name: name.clone(),
                    path: path.to_path_buf(),
                    preview,
                }),
            }
            p.ask_for(vec![name.clone()], true);
        }
        if connected {
            self.say(Level::Info, fill(t.ss_coming, &[&name, &computer]));
        } else {
            self.say(Level::Warn, fill(t.ss_not_now, &[&name, &computer]));
        }
        true
    }

    /// Brings a file, or all that a folder holds.
    pub(crate) fn ssh_bring(&mut self, paths: &[PathBuf]) {
        let Some(p) = &self.ssh.project else {
            return;
        };
        let Some(away) = p.away() else {
            return;
        };
        let mut files: Vec<String> = Vec::new();
        for path in paths {
            let under = away.files_under(path);
            let one = away.contains(path).then(|| path.clone());
            files.extend(under.chain(one).filter_map(|f| p.mirror.name(&f)));
        }
        files.sort();
        files.dedup();
        // The disk counts first.
        files.retain(|file| p.mirror.path(file).symlink_metadata().is_err());
        let (computer, connected) = (p.computer().to_owned(), p.is_connected());
        if let Some(p) = &mut self.ssh.project
            && !files.is_empty()
        {
            p.ask_for(files, false);
            if !connected {
                let t = self.strings();
                self.say(Level::Warn, fill(t.ss_later, &[&computer]));
            }
        }
    }

    // ── What is saved ───────────────────────────────────────────────────

    /// Files were written here: those of the project open go there.
    pub(crate) fn ssh_follow(&mut self, changes: &Changes) {
        // What just came is there already.
        if matches!(changes.by, By::Git) {
            return;
        }
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let folder = p.folder().to_path_buf();
        let written = changes.files.iter().map(|change| &change.path);
        let ours = written.filter(|path| path.starts_with(&folder)).cloned();
        p.to_note.extend(ours);
        if changes
            .under
            .iter()
            .any(|f| folder.starts_with(f) || f.starts_with(&folder))
        {
            p.recount = true;
        }
    }

    /// What is said once a file is saved here; none for another project.
    pub(crate) fn ssh_saved(&mut self, path: &Path, title: &str) -> Option<String> {
        let t = self.strings();
        let p = self.ssh.project.as_mut()?;
        let name = p.mirror.name(path)?;
        let connected = p.is_connected();
        p.loud.insert(name);
        let text = if connected {
            t.ss_saved
        } else {
            t.ss_saved_here
        };
        Some(fill(text, &[&title, &p.computer()]))
    }

    /// Writes down which files wait, on a thread: the disk may be slow, and
    /// another window hold what is written.
    fn ssh_note(&mut self) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let sending = matches!(p.job.as_ref().map(|j| &j.doing), Some(Doing::Sending));
        // Once a day at least: a copy that is used is not forgotten.
        let touch = p.touched.is_none_or(|at| self.now - at > DAY);
        if p.noting.is_some() || !touch && p.to_note.is_empty() && (!p.recount || sending) {
            return;
        }
        if touch {
            p.touched = Some(self.now);
        }
        let files = std::mem::take(&mut p.to_note);
        let whole = std::mem::take(&mut p.recount) && files.is_empty();
        for file in files.iter().filter_map(|file| p.mirror.name(file)) {
            // It is another text now: it is tried again.
            p.stuck.remove(&file);
        }
        let mirror = p.mirror.clone();
        // Told now: the window that closes waits for it.
        let writes = Writes::begin_in(p.folder());
        let work = move |_: &vyron_panel::task::Worker<()>| {
            let _writes = writes;
            if touch && let Err(trouble) = mirror.touch() {
                tracing::warn!("that a copy is used could not be noted: {trouble:?}");
            }
            let noted = match whole {
                true => mirror.gather(),
                false => mirror.changed(&files),
            };
            match noted.and_then(|_| mirror.waiting()) {
                Ok(waiting) => Some(waiting),
                Err(trouble) => {
                    tracing::warn!("what was saved could not be noted: {trouble:?}");
                    None
                }
            }
        };
        p.noting = Some(Task::spawn("vyron-ssh-note", &self.repaint, work));
    }

    // ── The answers of the person ───────────────────────────────────────

    /// Reads the text there, to compare it with the one here.
    pub(crate) fn ssh_compare(&mut self, file: &str) {
        if let Some(p) = &mut self.ssh.project {
            p.compare = Some(file.to_owned());
        }
    }

    /// Sends the one here all the same: over this version, in place, or by
    /// the link.
    pub(crate) fn ssh_send_anyway(&mut self, file: &str) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let agreed = p.agreed.entry(file.to_owned()).or_default();
        match p.stuck.get(file) {
            Some(Went::Moved(seen)) => agreed.over = Some(seen.clone()),
            Some(Went::InPlace) => agreed.in_place = true,
            Some(Went::Leads) => agreed.outside = true,
            _ => {}
        }
        p.loud.insert(file.to_owned());
    }

    /// Takes the one there, in place of the one here.
    pub(crate) fn ssh_take_theirs(&mut self, file: &str) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        if let Err(trouble) = p.mirror.give_up(file) {
            tracing::warn!("{file} could not be given up: {trouble:?}");
            let text = fill(self.strings().ss_not_taken, &[&file]);
            self.say(Level::Error, text);
            return;
        }
        p.waiting.remove(file);
        let gone = matches!(p.stuck.remove(file), Some(Went::Moved(Seen::Gone)));
        p.agreed.remove(file);
        if !gone {
            p.ask_for(vec![file.to_owned()], true);
        }
    }

    // ── What the tasks give ─────────────────────────────────────────────

    /// Takes what the tasks found, and starts the next one.
    pub(crate) fn ssh_poll(&mut self) {
        self.ssh_forget_poll();
        self.ssh_opening_poll();
        self.ssh.parting.retain_mut(|job| job.task.poll().is_none());
        self.ssh_connecting_poll();
        self.ssh_noting_poll();
        self.ssh_job_poll();
        self.ssh_programs_poll();
        self.ssh_git_poll();
        self.ssh_terminals_poll();
        self.ssh_look();
        self.ssh_next();
        if let Some(since) = self.ssh.closing {
            let going = self.ssh_is_leaving() && since.elapsed() < LAST;
            if !going {
                self.ssh.closing = None;
                self.ssh.told = self.ssh_is_leaving();
                // What was typed since is looked after as usual.
                self.quit();
            } else {
                self.waker_after()(Duration::from_millis(100));
            }
        }
    }

    fn ssh_opening_poll(&mut self) {
        let Some(mut connecting) = self.ssh.opening.connecting.take() else {
            return;
        };
        let Some(ended) = connecting.follow(&mut self.ssh.kept) else {
            self.ssh.opening.connecting = Some(connecting);
            return;
        };
        match ended {
            Ok(arrived) => {
                let folder = arrived.mirror.folder().to_path_buf();
                self.ssh_places();
                self.ssh.arrived = Some(arrived);
                self.ssh.opening.open = false;
                self.open_folder(folder);
                // Refused: something else is at work.
                self.ssh.arrived = None;
            }
            Err(Cannot::Why(Why::Stopped)) => {}
            Err(cannot) => {
                let address = connecting.address.clone();
                self.ssh.opening.trouble = Some((address, cannot));
            }
        }
    }

    fn ssh_connecting_poll(&mut self) {
        let now = self.now;
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let Some(connecting) = &mut p.connecting else {
            return;
        };
        let ended = connecting.follow(&mut self.ssh.kept);
        if let Some(waiting) = connecting.waiting.take() {
            p.waiting.extend(waiting);
        }
        if connecting.asked.is_some() && connecting.way == Way::Asked {
            // The person started it: they are to answer.
            p.window_asks |= !p.window;
            p.window = true;
        }
        let Some(ended) = ended else {
            return;
        };
        p.connecting = None;
        match ended {
            Ok(arrived) => {
                let n = p.sendable();
                let back = std::mem::take(&mut p.fell);
                let computer = p.computer().to_owned();
                p.line = Some(arrived.line);
                p.waiting = arrived.waiting.into_iter().collect();
                (p.trouble, p.tries, p.again_at) = (None, 0, None);
                p.programs.git.again();
                p.looked = now;
                p.list = Some(arrived.list);
                p.news_at = now;
                if std::mem::take(&mut p.window_asks) && p.window {
                    p.window = false;
                    let text = fill(self.strings().ss_connected, &[&computer]);
                    self.say(Level::Info, text);
                }
                self.ssh_listed(arrived.away);
                self.files_changed(arrived.changes);
                self.check_disk_soon();
                if back {
                    let t = self.strings();
                    let text = match n {
                        0 => fill(t.ss_back, &[&computer]),
                        1 => fill(t.ss_back_one, &[&computer]),
                        n => fill(t.ss_back_files, &[&computer, &t.count(n)]),
                    };
                    self.say(Level::Info, text);
                }
            }
            Err(cannot) => {
                let said = p.fell && cannot.is_tried_again();
                let stopped = matches!(cannot, Cannot::Why(Why::Stopped));
                p.fall(cannot, now);
                if !said && !stopped {
                    self.ssh_say_fallen();
                }
            }
        }
    }

    /// Says once that there is no connection, and what it means.
    fn ssh_say_fallen(&mut self) {
        let t = self.strings();
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let was_there = !std::mem::replace(&mut p.fell, true) && p.tries == 1;
        let (computer, n) = (p.computer().to_owned(), p.waiting());
        let text = match &p.trouble {
            Some(cannot) if !cannot.is_tried_again() => cannot.text(&computer, t),
            _ if !was_there => fill(t.ss_offline, &[&computer]),
            _ if n == 0 => fill(t.ss_lost, &[&computer]),
            _ if n == 1 => fill(t.ss_lost_one, &[&computer]),
            _ => fill(t.ss_lost_files, &[&computer, &t.count(n)]),
        };
        self.say(Level::Warn, text);
    }

    /// The list of what is only there.
    fn ssh_listed(&mut self, away: Arc<Away>) {
        if let Some(p) = &mut self.ssh.project {
            p.away = Some(away);
        }
        self.refresh_explorer();
        self.nvim_check_away();
        self.editing.md_links.checked.clear();
    }

    fn ssh_noting_poll(&mut self) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let Some(ended) = p.noting.as_mut().and_then(Task::poll) else {
            return;
        };
        p.noting = None;
        if let Ended::Done(Some(waiting)) = ended {
            if matches!(p.job.as_ref().map(|j| &j.doing), Some(Doing::Sending)) {
                // Some may have left since it was read.
                p.waiting.extend(waiting);
                p.recount = true;
            } else {
                p.waiting = waiting.into_iter().collect();
                let waiting = &p.waiting;
                p.stuck.retain(|file, _| waiting.contains(file));
                p.agreed.retain(|file, _| waiting.contains(file));
            }
        }
    }

    fn ssh_job_poll(&mut self) {
        let now = self.now;
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let Some(ended) = p.job.as_mut().and_then(|job| job.task.poll()) else {
            return;
        };
        let job = p.job.take();
        let Ended::Done(Back { line, did, lists }) = ended else {
            p.fall(Cannot::Lost, now);
            return;
        };
        let doing = job.map(|job| job.doing);
        let fell = match line {
            Ok(line) => {
                p.line = Some(line);
                p.looked = now;
                None
            }
            Err(cannot) => Some(cannot),
        };
        let name = doing.as_ref().is_some_and(Doing::changes_names);
        if let (Some(cannot), false) = (&fell, p.names.is_empty() && !name) {
            // What was asked is not done later: the person may be elsewhere.
            tracing::warn!("names are left as they are: {cannot:?}");
            p.names.clear();
        }
        // What was asked about them is asked to the list of before.
        let after = match lists {
            Some((list, away)) if name => Some((list, away)),
            Some((list, away)) => {
                p.list = Some(list);
                self.ssh_listed(away);
                None
            }
            None => None,
        };
        match did {
            Did::Brought(brought) if matches!(doing, Some(Doing::Renewing(_))) => {
                self.ssh_renewed(brought);
            }
            Did::Looked(look, news) => self.ssh_looked(&look, news),
            Did::Renamed(rename, done, changes) => self.ssh_renamed(&rename, done, changes),
            Did::Deleted(path, done, changes) => self.ssh_deleted(&path, done, changes),
            Did::Brought(brought) => self.ssh_brought(brought, doing, fell.is_some()),
            Did::Sent(sent, waiting) => self.ssh_sent(sent, waiting),
            Did::Read(file, read) => self.ssh_read(&file, read),
        }
        if let Some((list, away)) = after {
            if let Some(p) = &mut self.ssh.project {
                p.list = Some(list);
            }
            self.ssh_listed(away);
        }
        if let Some(cannot) = fell {
            if let Some(p) = &mut self.ssh.project {
                p.fall(cannot, now);
            }
            self.ssh_say_fallen();
        }
    }

    fn ssh_brought(
        &mut self,
        brought: vyron_ssh::mirror::Brought,
        doing: Option<Doing>,
        fell: bool,
    ) {
        let t = self.strings();
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let computer = p.computer().to_owned();
        p.came += brought.files.len();
        if fell && let Some(Doing::Bringing(files, _)) = doing {
            // The others are asked again once it is back.
            let came = |file: &String| brought.files.iter().any(|(f, _)| f == file);
            let rest: Vec<String> = files.into_iter().filter(|f| !came(f)).collect();
            p.bring.splice(0..0, rest);
        }
        let mut opens = Vec::new();
        let mut failed = Vec::new();
        for (file, came) in brought.files {
            let wanted = p.wanted.iter().position(|w| w.name == file);
            let wanted = wanted.map(|at| p.wanted.remove(at));
            match words::not_come(&came, t) {
                None => opens.extend(wanted),
                Some(why) => failed.push(fill(t.ss_not_come, &[&file, &why])),
            }
            if let Came::Refused(error) = came {
                tracing::warn!("{file} could not be written here: {error}");
            }
        }
        let over = p.bring.is_empty() && !fell;
        let asked = p.asked;
        if over {
            (p.asked, p.came) = (0, 0);
        }
        if let Some(trouble) = brought.stopped.filter(|_| !fell) {
            failed.push(Cannot::Trouble(trouble).text(&computer, t));
        }
        self.files_changed(brought.changes);
        self.refresh_explorer();
        match failed.first() {
            Some(first) => self.say(Level::Warn, first.clone()),
            None if over && asked > 1 && opens.is_empty() => {
                let text = fill(t.ss_came, &[&t.count(asked), &computer]);
                self.say(Level::Info, text);
            }
            // The message that it was coming goes.
            None if over => self.message = None,
            None => {}
        }
        for wanted in opens {
            if wanted.preview {
                self.files.preview_wanted = Some(wanted.path.clone());
                self.open_path(wanted.path);
            } else {
                self.open_path_kept(wanted.path);
            }
        }
    }

    fn ssh_sent(&mut self, sent: vyron_ssh::mirror::Sent, waiting: Option<Vec<String>>) {
        let t = self.strings();
        let now = self.now;
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let computer = p.computer().to_owned();
        let mut there = Vec::new();
        let mut stuck = Vec::new();
        for (file, went) in sent.files {
            p.agreed.remove(&file);
            let loud = p.loud.remove(&file);
            if matches!(went, Went::There) {
                p.waiting.remove(&file);
                p.stuck.remove(&file);
                if loud {
                    there.push(file);
                }
                continue;
            }
            if loud {
                stuck.push(words::stuck(&file, &went, &computer, t));
            }
            p.stuck.insert(file, went);
        }
        if let Some(waiting) = waiting {
            p.waiting = waiting.into_iter().collect();
        }
        // Git there sees what arrived.
        self.git.state.stale = true;
        // Something may have been saved since.
        p.recount |= p.noting.is_some();
        match sent.stopped {
            Some(Trouble::Busy) => p.busy_until = now + LOOK,
            Some(trouble @ (Trouble::Here(_) | Trouble::Newer | Trouble::Other)) => {
                tracing::warn!("the files could not be sent: {trouble:?}");
                p.busy_until = now + AGAIN[AGAIN.len() - 1];
                stuck.push(Cannot::Trouble(trouble).text(&computer, t));
            }
            _ => {}
        }
        if let Some(first) = stuck.first() {
            p.window |= !p.stuck.is_empty();
            let text = first.clone();
            self.say(Level::Warn, text);
        } else if let [file] = &there[..] {
            self.say(Level::Info, fill(t.ss_there, &[&computer, file]));
        } else if !there.is_empty() {
            let n = t.count(there.len());
            self.say(Level::Info, fill(t.ss_there_files, &[&computer, &n]));
        }
    }

    /// The text there came, to be compared.
    fn ssh_read(&mut self, file: &str, read: Result<Option<Vec<u8>>, vyron_ssh::Fault>) {
        let t = self.strings();
        let Some(p) = self.ssh.project() else {
            return;
        };
        let (computer, path) = (p.computer().to_owned(), p.mirror.path(file));
        match read {
            Ok(Some(bytes)) => {
                let theirs = String::from_utf8_lossy(&bytes);
                let name = fill(t.ss_name_there, &[&file, &computer]);
                self.compare_with_text(&path, (name, &theirs));
            }
            Ok(None) => self.say(Level::Warn, fill(t.ss_leads, &[&file, &computer])),
            Err(fault) => {
                let why = words::fault(&fault, t);
                self.say(Level::Warn, fill(t.ss_not_come, &[&file, &why]));
            }
        }
    }

    /// Looks whether the connection at rest is still there.
    fn ssh_look(&mut self) {
        let now = self.now;
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        if now - p.looked < LOOK {
            return;
        }
        p.looked = now;
        let Some(line) = &mut p.line else {
            return;
        };
        if line.is_over() {
            p.fall(Cannot::Lost, now);
            self.ssh_say_fallen();
        }
    }

    /// Starts the next work of the project open.
    fn ssh_next(&mut self) {
        self.ssh_note();
        let now = self.now;
        // Another file may have been opened since: it is looked at soon.
        let next = self.ssh.project.as_mut().filter(|p| p.job.is_none());
        // Who is asked whether to delete a file has seen it as it is here.
        let is_asked = self.explorer.trashing.is_some();
        let next = next.and_then(|p| p.next(now, is_asked));
        let next = next.or_else(|| match is_asked {
            true => None,
            false => self.ssh_to_look_at(),
        });
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        if p.job.is_none()
            && let Some(doing) = next
            && let Some(line) = p.line.take()
            && let Some(p) = &self.ssh.project
        {
            let job = self.ssh_work(p, line, doing);
            if let Some(p) = &mut self.ssh.project {
                p.job = Some(job);
            }
        }
        let after = self.waker_after();
        let Some(p) = &self.ssh.project else {
            return;
        };
        if let Some(at) = p.again_at.filter(|_| p.connecting.is_none()) {
            if now >= at {
                self.ssh_connect(Way::Quiet);
            } else {
                after(Duration::from_secs_f64(at - now));
            }
        } else if p.line.is_some() {
            after(Duration::from_secs_f64(LOOK));
        }
    }

    fn ssh_work(&self, p: &Project, line: Line, doing: Doing) -> Job {
        let stuck: BTreeSet<String> = p.stuck.keys().cloned().collect();
        let agreed = p.agreed.clone();
        let list = p.list.clone();
        let agrees = move |file: &str| match agreed.get(file) {
            None if stuck.contains(file) => None,
            agreed => Some(agreed.cloned().unwrap_or_default()),
        };
        Job::begin(p.mirror.clone(), list, line, doing, agrees, &self.repaint)
    }

    // ── The window closes ───────────────────────────────────────────────

    /// Whether what was saved is still leaving.
    fn ssh_is_leaving(&self) -> bool {
        !self.ssh.parting.is_empty() || self.ssh.project().is_some_and(Project::is_leaving)
    }

    /// Whether the window has to wait before it closes, and says so: for the
    /// files that are leaving, a few seconds; then for the person to know
    /// which ones stay here.
    pub(crate) fn ssh_holds_closing(&mut self) -> bool {
        if std::mem::take(&mut self.ssh.told) {
            return false;
        }
        if self.ssh_is_leaving() {
            if self.ssh.closing.take().is_some() {
                // Asked twice: it goes. They are kept here.
                return false;
            }
            self.ssh.closing = Some(Instant::now());
            self.say(Level::Info, self.strings().ss_closing.to_owned());
            self.waker()();
            return true;
        }
        match self.ssh.project_mut() {
            Some(p) if p.waiting() > 0 => {
                p.window = true;
                self.ssh.told = true;
                let text = match self.ssh.project() {
                    Some(p) => self.ssh_kept_here(p),
                    None => return false,
                };
                self.say(Level::Warn, text);
                true
            }
            _ => false,
        }
    }

    /// Whether the window was about to close when it showed what stays here.
    pub(crate) fn ssh_was_closing(&self) -> bool {
        self.ssh.told
    }

    /// The person looked at it, and goes on.
    pub(crate) fn ssh_stays_open(&mut self) {
        self.ssh.told = false;
    }
}
