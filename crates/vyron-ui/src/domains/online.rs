//! The online projects: opened by their address without cloning them,
//! changed here as any folder, and published to their host once reviewed.
//!
//! The engine is [`vyron_git::online`]. Here is what the windows ask of it,
//! always in a task: Git, the network and the keychain never keep the
//! interface waiting. The copy of the project open is held as long as the
//! project is, so that no other window publishes from it.

pub mod publish;
pub mod words;

use crate::workbench::Workbench;
use publish::Publishing;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{CommandId, Strings};
use vyron_git::online::{
    Access, Address, BadAddress, Copy, Fault, Kind, Known, Progress, Remote, Secret, Special,
    Unpublished, branches,
};
use vyron_panel::task::{Ended, Task, Worker};
use vyron_settings::{Keys, NotKept, Safe, State, git_id};
use words::Trouble;

/// How long between two looks at what is not published, in seconds: a
/// command of the terminal changes files too.
const LOOK_EVERY: f64 = 15.0;

/// How long Neovim has to say what it has not saved.
const NEOVIM_ANSWERS: Duration = Duration::from_secs(5);

/// The copy of a project, shared with the task that works on it. The
/// interface never waits for it: only the tasks do.
pub(crate) type Shared = Arc<Mutex<Copy>>;

/// The copy, for a task.
pub(crate) fn held(copy: &Shared) -> MutexGuard<'_, Copy> {
    copy.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the online projects keep.
#[derive(Default)]
pub struct Online {
    /// Where the copies are, as the system names it.
    base: Option<PathBuf>,
    /// The copies on this computer.
    places: Vec<Place>,
    /// The one open.
    project: Option<Project>,
    /// The copy just opened, for the folder about to be.
    arrived: Option<Copy>,
    /// How the person signed in to each host in this session: never written.
    access: HashMap<String, Access>,
    /// The window that opens a project.
    pub(crate) opening: Opening,
    /// What a VYRON stopped in the middle left is taken away.
    sweeping: Option<Task<()>>,
    /// The token of a host is taken out of the keychain.
    forgetting: Option<(String, Task<Result<(), NotKept>>)>,
}

/// A copy on this computer.
struct Place {
    known: Known,
    /// Its opened folder, as the system names it.
    folder: PathBuf,
}

/// The online project open.
pub(crate) struct Project {
    /// The folder of the copy.
    dir: PathBuf,
    /// The opened folder, as the system names it.
    folder: PathBuf,
    /// Where the project is.
    pub(crate) address: Address,
    /// The branch it is on.
    pub(crate) branch: String,
    /// The copy, once it is held.
    copy: Option<Shared>,
    /// Why it cannot be held, or looked at.
    pub(crate) trouble: Option<Trouble>,
    resuming: Option<Task<Result<Copy, Fault>>>,
    /// The person asked to publish: the window comes once it is held.
    wanted: bool,
    looking: Option<Task<Result<Seen, Fault>>>,
    /// The work that is only here, once looked for.
    pub(crate) unpublished: Option<Unpublished>,
    /// What VYRON does not handle in it.
    pub(crate) special: Special,
    /// Something changed since the last look.
    stale: bool,
    looked: f64,
    /// Its window.
    pub(crate) publishing: Publishing,
}

/// What a look at the copy finds.
struct Seen {
    unpublished: Unpublished,
    /// Looked for once: it takes longer.
    special: Option<Special>,
}

impl Project {
    /// The project and its branch, `nora/app · main`: never the folder.
    pub(crate) fn label(&self) -> String {
        format!("{} · {}", self.address.full_name(), self.branch)
    }

    /// The host and the project, `github.com/nora/app`.
    pub(crate) fn full_address(&self) -> String {
        full_address(&self.address)
    }

    /// How many files are not published, once known.
    pub(crate) fn count(&self) -> usize {
        self.unpublished.as_ref().map_or(0, |u| u.files.len())
    }

    /// The copy, when it can be worked on.
    pub(crate) fn copy(&self) -> Option<Shared> {
        self.copy.clone()
    }
}

/// The host and the project, `github.com/nora/app`.
pub(crate) fn full_address(address: &Address) -> String {
    if address.host().is_empty() {
        address.full_name()
    } else {
        format!("{}/{}", address.host(), address.full_name())
    }
}

/// So many files not published.
pub(crate) fn count_text(count: usize, t: &'static Strings) -> String {
    match count {
        1 => t.ol_unpublished_one.to_owned(),
        n => fill(t.ol_unpublished, &[&n]),
    }
}

// ── Signing in ──────────────────────────────────────────────────────────

/// The choice of how to sign in, as a window shows it.
#[derive(Default)]
pub(crate) struct SignIn {
    /// A token, and not the sign-in of Git.
    pub token: bool,
    /// The token being typed.
    pub text: String,
    /// The name that goes with it, when the host asks for one.
    pub user: String,
    /// Not to be kept in the keychain.
    pub forget: bool,
    /// Another token is given in place of the one known.
    pub other: bool,
    /// The host all this is for.
    origin: String,
}

impl SignIn {
    /// Follows the address: what was typed for a host is never sent to
    /// another one.
    pub fn follow(&mut self, address: &Address, online: &Online, state: &State) {
        if self.origin != address.origin() {
            *self = SignIn {
                token: online.known_token(address.origin(), state).is_some(),
                forget: self.forget,
                origin: address.origin().to_owned(),
                ..SignIn::default()
            };
        }
    }

    /// The way chosen; none while the token is missing.
    pub fn way(&self, address: &Address, online: &Online, state: &State) -> Option<Way> {
        if address.is_ssh() || !self.token {
            return Some(Way::Given(Access::Own));
        }
        if !self.text.trim().is_empty() {
            return Some(Way::Typed {
                text: self.text.clone(),
                user: self.user.trim().to_owned(),
                keep: !self.forget,
            });
        }
        if self.other {
            return None;
        }
        online.known_token(address.origin(), state)
    }
}

/// How to sign in, for a task: the keychain is read there.
#[derive(Clone)]
pub(crate) enum Way {
    /// As before in this session, or as Git does.
    Given(Access),
    /// With the token of the keychain, and the name that goes with it.
    Kept(String),
    /// With a token just typed.
    Typed {
        text: String,
        user: String,
        keep: bool,
    },
}

/// A sign-in the host accepted, to be used again.
pub(crate) struct Accepted {
    origin: String,
    access: Access,
    /// The name that goes with the token, when it was to be kept, and
    /// whether it is.
    kept: Option<(String, Result<(), NotKept>)>,
}

impl Way {
    /// The access itself. It can wait for the keychain.
    pub fn access(&self, address: &Address, keys: &Keys) -> Result<Access, Trouble> {
        let (text, user) = match self {
            Way::Given(access) => return Ok(access.clone()),
            Way::Typed { text, user, .. } => (text.clone(), user),
            Way::Kept(user) => match keys.read_safe(&git_id(address.origin())) {
                Safe::Found(text) => (text, user),
                Safe::Absent | Safe::NoKeychain => return Err(Trouble::Forgotten),
                Safe::Locked => return Err(Trouble::Locked),
            },
        };
        let secret = Secret::new(&text).ok_or(Trouble::BadToken)?;
        Ok(Access::token(address, Some(user), secret)?)
    }

    /// The host accepted `access`: a token to be kept goes to the keychain,
    /// and only now, so that a wrong one never does.
    pub fn accepted(&self, address: &Address, access: Access, keys: &Keys) -> Accepted {
        let kept = match self {
            Way::Typed {
                text,
                user,
                keep: true,
            } => {
                let id = git_id(address.origin());
                Some((user.clone(), keys.keep_safe(&id, Some(text))))
            }
            _ => None,
        };
        Accepted {
            origin: address.origin().to_owned(),
            access,
            kept,
        }
    }
}

// ── Opening ─────────────────────────────────────────────────────────────

/// The window that opens a project by its address.
#[derive(Default)]
pub(crate) struct Opening {
    /// Whether it is shown.
    pub open: bool,
    /// The field of the address takes the keyboard.
    pub focus: bool,
    /// What is typed in it.
    pub address: String,
    /// The software of the host, when the person said it.
    pub kind: Option<Kind>,
    /// How to sign in.
    pub sign_in: SignIn,
    /// The branches, once the host gave them, and what they were asked with.
    pub remote: Option<Remote>,
    asked: Option<(Address, Way)>,
    /// The branch to open.
    pub branch: String,
    /// The filter of the branches.
    pub find: String,
    /// The project is already on this computer.
    pub already: Option<Already>,
    /// What went wrong.
    pub trouble: Option<Trouble>,
    /// Where the work is.
    pub progress: Option<Progress>,
    job: Option<Task<Answer, Progress>>,
}

/// A copy found where a new one was to be made.
pub(crate) struct Already {
    dir: PathBuf,
    /// The branch it is on.
    pub branch: String,
    /// What Git ignores in it, that would be lost: to be confirmed.
    pub ignored: Option<Vec<PathBuf>>,
}

/// A copy to be taken again from the online version.
struct Again {
    dir: PathBuf,
    /// The files Git ignores can go; else they are told first.
    sure: bool,
    /// What Neovim has not saved in it.
    unsaved: Option<vyron_nvim::Unsaved>,
}

/// What a task of this window gives.
struct Answer {
    found: Result<Found, Trouble>,
    accepted: Option<Accepted>,
}

enum Found {
    Branches(Remote),
    Copy(Box<Copy>),
    Already(PathBuf),
    /// What would be lost.
    Ignored(PathBuf, Vec<PathBuf>),
}

impl Opening {
    /// Whether a task runs.
    pub fn working(&self) -> bool {
        self.job.is_some()
    }

    /// Whether it was asked to stop.
    pub fn stopping(&self) -> bool {
        self.job.as_ref().is_some_and(Task::stopping)
    }

    /// Asks the task to stop.
    pub fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop();
        }
    }

    /// The address typed.
    pub fn parsed(&self) -> Result<Address, BadAddress> {
        let address = Address::parse(&self.address)?;
        // A software told by the name of the host is not a choice.
        match self.kind {
            Some(kind) if Kind::of_host(address.host()).is_none() => {
                Address::parse_as(&self.address, Some(kind))
            }
            _ => Ok(address),
        }
    }

    /// Forgets the branches: what they were asked with changed.
    pub fn changed(&mut self) {
        self.remote = None;
        self.asked = None;
        self.already = None;
        self.trouble = None;
    }
}

/// What keeps a copy from being taken away, if anything does.
fn kept_by(work: &Unpublished) -> Option<Trouble> {
    if !work.files.is_empty() || work.commits > 0 || work.pending {
        return Some(Trouble::Work);
    }
    (!work.inside.is_empty()).then(|| Trouble::Inside(words::list(&work.inside)))
}

/// Opens a copy, for a task.
fn open_copy(
    root: &Path,
    address: &Address,
    branch: &str,
    access: &Access,
    w: &Worker<Progress>,
) -> Result<Found, Trouble> {
    let on = &mut |p| {
        w.send(p);
        !w.stopped()
    };
    match Copy::open(root, address, branch, access, on) {
        Ok(copy) => Ok(Found::Copy(Box::new(copy))),
        Err(Fault::Already(dir)) => Ok(Found::Already(dir)),
        Err(e) => Err(e.into()),
    }
}

/// Opens a copy made before, for a task. The window that had it may be
/// letting it go.
fn resume(dir: &Path, w: &Worker<()>) -> Result<Copy, Fault> {
    let start = Instant::now();
    loop {
        match Copy::resume(dir) {
            Err(Fault::InUse) if start.elapsed() < Duration::from_secs(3) && !w.stopped() => {
                std::thread::sleep(Duration::from_millis(100));
            }
            answer => return answer,
        }
    }
}

impl Online {
    /// Whether something of theirs is being done.
    pub(crate) fn is_busy(&self) -> bool {
        self.opening.working()
            || self.forgetting.is_some()
            || self.project.as_ref().is_some_and(|p| {
                p.resuming.is_some()
                    || p.looking.is_some()
                    || p.stale && p.copy.is_some()
                    || p.publishing.is_busy()
            })
    }

    /// The project open, when it is an online one.
    pub(crate) fn project(&self) -> Option<&Project> {
        self.project.as_ref()
    }

    /// The project open, when it is an online one.
    pub(crate) fn project_mut(&mut self) -> Option<&mut Project> {
        self.project.as_mut()
    }

    /// The token known for a host: that of this session, else that of the
    /// keychain.
    pub(crate) fn known_token(&self, origin: &str, state: &State) -> Option<Way> {
        match self.access.get(origin) {
            Some(access @ Access::Token(_)) => Some(Way::Given(access.clone())),
            _ => state.git_tokens.get(origin).cloned().map(Way::Kept),
        }
    }

    /// How to sign in to a host when the person is not asked.
    pub(crate) fn usual_way(&self, origin: &str, state: &State) -> Way {
        match self.access.get(origin) {
            Some(access) => Way::Given(access.clone()),
            None => match state.git_tokens.get(origin) {
                Some(user) => Way::Kept(user.clone()),
                None => Way::Given(Access::Own),
            },
        }
    }

    /// The copy `path` is in.
    fn place_of(&self, path: &Path) -> Option<&Place> {
        self.places.iter().find(|p| path.starts_with(&p.folder))
    }

    /// The folder of a copy, known by where the copy is.
    fn folder_of(&self, dir: &Path) -> Option<PathBuf> {
        let place = self.places.iter().find(|p| p.known.dir == dir)?;
        Some(place.folder.clone())
    }

    /// The software the person gave for this host before.
    pub(crate) fn known_kind(&self, address: &Address) -> Option<Kind> {
        self.places
            .iter()
            .map(|p| &p.known.address)
            .find(|a| a.origin() == address.origin())
            .map(Address::kind)
    }
}

impl Workbench {
    /// Runs a command of the online projects; false when it is not one.
    pub(crate) fn run_online(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::OpenOnlineProject => {
                let opening = &mut self.online.opening;
                opening.open = true;
                opening.focus = true;
            }
            CommandId::PublishOnline => self.online_publish(None),
            _ => return false,
        }
        true
    }

    // ── The copies ──────────────────────────────────────────────────────

    /// At launch: which projects are here, none of which runs anything until
    /// it is trusted, whatever file of theirs is opened first.
    pub(crate) fn online_start(&mut self) {
        let Some(root) = self.paths.as_ref().map(|p| p.online.clone()) else {
            return;
        };
        if !root.is_dir() {
            return;
        }
        self.online_places();
        for place in &self.online.places {
            if !self.state.trusts_exactly(&place.folder) {
                vyron_git::trust::distrust(&place.folder);
            }
        }
        self.online.sweeping = Some(Task::spawn(
            "vyron-online-sweep",
            &self.repaint,
            move |_| {
                Copy::sweep(&root);
            },
        ));
    }

    /// Reads again which projects are here.
    fn online_places(&mut self) {
        let Some(root) = self.paths.as_ref().map(|p| &p.online) else {
            return;
        };
        self.online.base = std::fs::canonicalize(root).ok();
        self.online.places = Copy::list(root)
            .into_iter()
            .map(|known| Place {
                folder: std::fs::canonicalize(&known.folder)
                    .unwrap_or_else(|_| known.folder.clone()),
                known,
            })
            .collect();
    }

    /// The folder of the online project `path` is in, to be trusted by its
    /// own name.
    pub(crate) fn online_place(&self, path: &Path) -> Option<&Path> {
        self.online.place_of(path).map(|p| p.folder.as_path())
    }

    /// The name of the online project `path` is in, `nora/app · main`.
    pub(crate) fn online_label(&self, path: &Path) -> Option<String> {
        let known = &self.online.place_of(path)?.known;
        Some(format!("{} · {}", known.address.full_name(), known.branch))
    }

    /// Whether `folder` is where the online projects are kept, or in it.
    fn is_online_folder(&self, folder: &Path) -> bool {
        self.online
            .base
            .as_ref()
            .is_some_and(|b| folder.starts_with(b))
    }

    /// The folder to open for `folder`: the project, when it is the folder
    /// that keeps its copy.
    pub(crate) fn online_folder(&self, folder: PathBuf) -> PathBuf {
        let kept = |p: &&Place| p.folder.parent() == Some(&folder);
        match self.online.places.iter().find(kept) {
            Some(place) => place.folder.clone(),
            None => folder,
        }
    }

    /// A folder is about to be opened. For an online project, or anything
    /// kept beside them, the folder to trust by its own name; its copy is
    /// then held. None for the other folders.
    pub(crate) fn online_enter(&mut self, folder: &Path) -> Option<PathBuf> {
        if !self.is_online_folder(folder) {
            self.online.project = None;
            return None;
        }
        let Some(place) = self.online.place_of(folder) else {
            self.online.project = None;
            return Some(folder.to_path_buf());
        };
        let trusted = place.folder.clone();
        let dir = place.known.dir.clone();
        let (address, branch) = (place.known.address.clone(), place.known.branch.clone());
        let arrived = self.online.arrived.take();
        if let Some(p) = &self.online.project
            && p.dir == dir
            && arrived.is_none()
        {
            if p.copy.is_none() {
                self.online_hold();
            }
            return Some(trusted);
        }
        let mut project = Project {
            folder: trusted.clone(),
            address,
            branch,
            copy: None,
            trouble: None,
            resuming: None,
            wanted: false,
            looking: None,
            unpublished: None,
            special: Special::default(),
            stale: true,
            looked: self.now,
            publishing: Publishing::default(),
            dir: dir.clone(),
        };
        // The one before lets go of its copy first: it can be the same.
        self.online.project = None;
        project.copy = arrived
            .filter(|c| c.dir() == dir)
            .map(|copy| Arc::new(Mutex::new(copy)));
        let here = project.copy.is_some();
        self.online.project = Some(project);
        if !here {
            self.online_hold();
        }
        Some(trusted)
    }

    /// Takes hold of the copy of the project open, or tries again: what kept
    /// it from being held can be over, as another window that was closed.
    pub(crate) fn online_hold(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        if p.copy.is_some() || p.resuming.is_some() {
            return;
        }
        p.trouble = None;
        let dir = p.dir.clone();
        let work = move |w: &Worker<()>| resume(&dir, w);
        p.resuming = Some(Task::spawn("vyron-online-resume", &self.repaint, work));
    }

    /// Tries again what the card of the project says was not possible.
    pub(crate) fn online_retry(&mut self) {
        self.online_hold();
        if let Some(p) = &mut self.online.project {
            p.trouble = None;
        }
        self.online_look();
    }

    /// The folder is closed: another window can have the copy.
    pub(crate) fn online_leave(&mut self) {
        self.online.project = None;
    }

    /// The folder to trust for the online project open.
    pub(crate) fn online_trusts(&self) -> Option<PathBuf> {
        self.online.project.as_ref().map(|p| p.folder.clone())
    }

    /// Whether the project open is an online one.
    pub fn is_online(&self) -> bool {
        self.online.project.is_some()
    }

    /// Whether what an online project holds may not run: the agent has no
    /// commands then.
    pub(crate) fn online_restricted(&self) -> bool {
        self.app.restricted && self.is_online()
    }

    /// Something may have changed in the project: its unpublished files are
    /// counted again.
    pub(crate) fn online_look(&mut self) {
        if let Some(p) = &mut self.online.project {
            p.stale = true;
        }
    }

    /// Says no to a command that would change the history or the branch of
    /// an online project, and what to do; false for the other folders.
    pub(crate) fn online_refuses(&mut self, why: fn(&'static Strings) -> &'static str) -> bool {
        if !self.is_online() {
            return false;
        }
        let t = self.strings();
        self.say(Level::Warn, why(t).to_owned());
        true
    }

    // ── What is shown in place of the folders ───────────────────────────

    /// The name of the project open: that of its folder, or for an online
    /// one `nora/app · main`.
    pub(crate) fn project_name(&self) -> Option<String> {
        match &self.online.project {
            Some(p) => Some(p.label()),
            None => self.explorer.tree.as_ref().map(|t| t.name()),
        }
    }

    /// The same with how many files are not published, for the title of the
    /// window.
    pub(crate) fn project_title(&self) -> Option<String> {
        let name = self.project_name()?;
        Some(match self.online.project.as_ref().map(Project::count) {
            Some(n) if n > 0 => format!("{name} · {}", count_text(n, self.strings())),
            _ => name,
        })
    }

    /// A name and a place to show for a folder or a file: what they are on
    /// their host for an online project, whose folder means nothing.
    pub(crate) fn shown_names(&self, path: &Path) -> (String, String) {
        if let Some(place) = self.online.place_of(path) {
            let address = &place.known.address;
            let label = format!("{} · {}", address.full_name(), place.known.branch);
            return match path.strip_prefix(&place.folder) {
                Ok(rel) if !rel.as_os_str().is_empty() => {
                    let name = rel.file_name().unwrap_or(rel.as_os_str());
                    let place = match rel.parent() {
                        Some(dir) if !dir.as_os_str().is_empty() => {
                            format!("{label} · {}", words::shown(dir))
                        }
                        _ => label,
                    };
                    (name.to_string_lossy().into_owned(), place)
                }
                _ => (label, address.host().to_owned()),
            };
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let parent = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        (name, parent)
    }

    /// A path to show: `nora/app · main · src/lib.rs` in an online project,
    /// the whole path elsewhere.
    pub(crate) fn shown_path(&self, path: &Path) -> String {
        let Some(place) = self.online.place_of(path) else {
            return path.display().to_string();
        };
        let address = &place.known.address;
        let label = format!("{} · {}", address.full_name(), place.known.branch);
        match path.strip_prefix(&place.folder) {
            Ok(rel) if !rel.as_os_str().is_empty() => format!("{label} · {}", words::shown(rel)),
            _ => label,
        }
    }

    // ── Opening ─────────────────────────────────────────────────────────

    /// Asks the host for the branches of the address typed.
    pub(crate) fn online_ask_branches(&mut self) {
        let Ok(address) = self.online.opening.parsed() else {
            return;
        };
        let sign_in = &self.online.opening.sign_in;
        let Some(way) = sign_in.way(&address, &self.online, &self.state) else {
            return;
        };
        self.online_ask(address, way);
    }

    fn online_ask(&mut self, address: Address, way: Way) {
        if self.online.opening.working() {
            return;
        }
        let keys = self.config.keys.clone();
        let opening = &mut self.online.opening;
        opening.changed();
        opening.progress = None;
        opening.asked = Some((address.clone(), way.clone()));
        opening.job = Some(Task::spawn(
            "vyron-online-branches",
            &self.repaint,
            move |w: &Worker<Progress>| {
                let ask = || -> Result<(Remote, Accepted), Trouble> {
                    let access = way.access(&address, &keys)?;
                    let remote = branches(&address, &access, &mut |p| {
                        w.send(p);
                        !w.stopped()
                    })?;
                    Ok((remote, way.accepted(&address, access, &keys)))
                };
                match ask() {
                    Ok((remote, accepted)) => Answer {
                        found: Ok(Found::Branches(remote)),
                        accepted: Some(accepted),
                    },
                    Err(e) => Answer {
                        found: Err(e),
                        accepted: None,
                    },
                }
            },
        ));
    }

    /// Opens the project of an address, on the branch it names, or on the
    /// first one: as the window does once the branch is chosen.
    #[doc(hidden)]
    pub fn open_online(&mut self, address: Address, branch: &str, access: Access) {
        self.online.opening.asked = Some((address, Way::Given(access)));
        branch.clone_into(&mut self.online.opening.branch);
        self.online_open_branch();
    }

    /// Opens the branch chosen.
    pub(crate) fn online_open_branch(&mut self) {
        self.online_bring(None);
    }

    /// Opens the branch chosen; with `again`, in place of the copy there.
    fn online_bring(&mut self, again: Option<Again>) {
        let Some(root) = self.paths.as_ref().map(|p| p.online.clone()) else {
            return;
        };
        let opening = &self.online.opening;
        let Some((address, way)) = opening.asked.clone().filter(|_| !opening.working()) else {
            return;
        };
        // Accepted a moment ago: the keychain is not asked again.
        let way = match self.online.access.get(address.origin()) {
            Some(access) => Way::Given(access.clone()),
            None => way,
        };
        let branch = opening.branch.clone();
        let keys = self.config.keys.clone();
        let opening = &mut self.online.opening;
        opening.trouble = None;
        opening.progress = None;
        // The copy here keeps its buttons: it stays if this fails.
        if again.is_none() {
            opening.already = None;
        }
        opening.job = Some(Task::spawn(
            "vyron-online-open",
            &self.repaint,
            move |w: &Worker<Progress>| {
                let open = || -> Result<Found, Trouble> {
                    let access = way.access(&address, &keys)?;
                    if let Some(Again { dir, sure, unsaved }) = again {
                        if let Some(unsaved) = unsaved
                            && unsaved.wait(NEOVIM_ANSWERS).is_none_or(|n| !n.is_empty())
                        {
                            return Err(Trouble::Open);
                        }
                        // The host first: with no answer, nothing is lost.
                        let remote = branches(&address, &access, &mut |p| {
                            w.send(p);
                            !w.stopped()
                        })?;
                        if !remote.branches.contains(&branch) {
                            return Err(Fault::NoBranch(branch.clone()).into());
                        }
                        let copy = Copy::resume(&dir)?;
                        let work = copy.unpublished()?;
                        if let Some(trouble) = kept_by(&work) {
                            return Err(trouble);
                        }
                        if !work.ignored.is_empty() && !sure {
                            return Ok(Found::Ignored(dir, work.ignored));
                        }
                        copy.remove()?;
                    }
                    open_copy(&root, &address, &branch, &access, w)
                };
                Answer {
                    found: open(),
                    accepted: None,
                }
            },
        ));
    }

    /// Goes on with the copy already here.
    pub(crate) fn online_resume(&mut self) {
        let Some(already) = self.online.opening.already.take() else {
            return;
        };
        self.online.opening = Opening::default();
        self.online_places();
        let folder = self.online.folder_of(&already.dir);
        if self
            .online
            .project
            .as_ref()
            .is_some_and(|p| p.dir == already.dir)
        {
            // The one open: nothing more to do, once it is held.
            self.online_hold();
        } else if let Some(folder) = folder {
            self.open_folder(folder);
        }
    }

    /// Starts again from the online version, in place of the copy already
    /// here; refused when it has work not published. `sure`: the files Git
    /// ignores can go.
    pub(crate) fn online_again(&mut self, sure: bool) {
        let Some(already) = &self.online.opening.already else {
            return;
        };
        let dir = already.dir.clone();
        self.online_places();
        let mut unsaved = None;
        if let Some(folder) = self.online.folder_of(&dir) {
            let open = self.online.project.as_ref().filter(|p| p.dir == dir);
            let is_open = open.is_some();
            let work = open.and_then(|p| kept_by(p.unpublished.as_ref()?));
            // Its documents can be open without it.
            let trouble = if work.is_some() {
                work
            } else if !self.online_unsaved(&folder).is_empty() {
                Some(Trouble::Open)
            } else if self.online_terminal(&folder) {
                Some(Trouble::Terminal)
            } else {
                None
            };
            if trouble.is_some() {
                self.online.opening.trouble = trouble;
                return;
            }
            unsaved = self.nvim_unsaved(&folder, false);
            // Its tabs would show files that are not there any more.
            let mine = |p: &PathBuf| self.is_under(p, &folder);
            let tabs = self
                .docs
                .iter()
                .filter(|d| d.path.as_ref().is_some_and(mine))
                .map(|d| d.id)
                .collect();
            self.close_many(tabs);
            if is_open {
                self.stop_debugging();
                self.close_folder();
            }
            // Windows does not let a folder go while a program is in it.
            self.lsp_stop();
            if let Some(base) = self.online.base.clone() {
                self.nvim_cd(&base);
            }
        }
        self.online_bring(Some(Again { dir, sure, unsaved }));
    }

    /// Whether a file is under `folder`, which is as the system names it: a
    /// document can be known by another way that leads there.
    fn is_under(&self, path: &Path, folder: &Path) -> bool {
        path.starts_with(folder)
            || std::fs::canonicalize(path).is_ok_and(|path| path.starts_with(folder))
    }

    /// Whether a terminal still at work is in `folder`.
    fn online_terminal(&self, folder: &Path) -> bool {
        self.running.terminal.tabs.iter().any(|tab| {
            let Some(session) = tab.session.as_ref().filter(|s| s.exited().is_none()) else {
                return false;
            };
            let places = [session.directory(), tab.directory.as_ref()];
            places
                .into_iter()
                .flatten()
                .any(|d| self.is_under(d, folder))
        })
    }

    /// The documents under `folder` with changes not on the disk yet.
    fn online_unsaved(&self, folder: &Path) -> Vec<usize> {
        let mine = |p: &PathBuf| self.is_under(p, folder);
        (0..self.docs.len())
            .filter(|i| {
                let d = &self.docs[*i];
                d.is_dirty() && d.path.as_ref().is_some_and(mine)
            })
            .collect()
    }

    /// The host accepted a sign-in: it is used again, and says so when the
    /// keychain did not take the token.
    pub(crate) fn online_accept(&mut self, accepted: Accepted) {
        let Accepted {
            origin,
            access,
            kept,
        } = accepted;
        self.online.access.insert(origin.clone(), access);
        match kept {
            Some((user, Ok(()))) => {
                self.state.git_tokens.insert(origin, user);
                self.save_state();
            }
            Some((_, Err(why))) => {
                let t = self.strings();
                let text = match why {
                    NotKept::Locked => t.ol_not_kept,
                    NotKept::NoKeychain => t.ol_no_keychain,
                };
                self.say(Level::Warn, text.to_owned());
            }
            None => {}
        }
    }

    /// Forgets the token of a host, here and in the keychain. It is said to
    /// be forgotten only once it is.
    pub(crate) fn online_forget_token(&mut self, origin: &str) {
        if self.online.forgetting.is_some() {
            return;
        }
        self.online.access.remove(origin);
        if !self.state.git_tokens.contains_key(origin) {
            let t = self.strings();
            self.say(Level::Info, t.ol_token_forgotten.to_owned());
            return;
        }
        let (keys, id) = (self.config.keys.clone(), git_id(origin));
        let work = move |_: &Worker<()>| keys.keep_safe(&id, None);
        let task = Task::spawn("vyron-online-forget", &self.repaint, work);
        self.online.forgetting = Some((origin.to_owned(), task));
    }

    /// What the keychain answered: a token it still holds stays known, to be
    /// forgotten later.
    fn online_forget_poll(&mut self) {
        let Some((origin, task)) = &mut self.online.forgetting else {
            return;
        };
        let Some(ended) = task.poll() else {
            return;
        };
        let origin = std::mem::take(origin);
        self.online.forgetting = None;
        let t = self.strings();
        match ended {
            // Without a keychain, there is nothing in it.
            Ended::Done(Ok(()) | Err(NotKept::NoKeychain)) => {
                self.state.git_tokens.remove(&origin);
                self.save_state();
                self.say(Level::Info, t.ol_token_forgotten.to_owned());
            }
            Ended::Done(Err(NotKept::Locked)) | Ended::Lost => {
                self.say(Level::Warn, t.ol_forget_locked.to_owned());
            }
        }
    }

    // ── What the tasks give ─────────────────────────────────────────────

    /// Takes what the tasks found, and starts the next look.
    pub(crate) fn online_poll(&mut self) {
        if let Some(task) = &mut self.online.sweeping
            && task.poll().is_some()
        {
            self.online.sweeping = None;
        }
        self.online_forget_poll();
        self.online_opening_poll();
        self.online_project_poll();
        self.online_publish_poll();
    }

    /// Counts again from time to time while the window has the focus.
    pub(crate) fn online_tick(&mut self, focused: bool) {
        let now = self.now;
        if let Some(p) = &mut self.online.project
            && focused
            && now - p.looked > LOOK_EVERY
        {
            p.stale = true;
        }
    }

    fn online_opening_poll(&mut self) {
        let opening = &mut self.online.opening;
        let Some(job) = &mut opening.job else {
            return;
        };
        if let Some(p) = job.items().pop() {
            opening.progress = Some(p);
        }
        let Some(ended) = job.poll() else {
            return;
        };
        let stopped = opening.stopping();
        opening.job = None;
        opening.progress = None;
        // Taken away, then stopped: there is nothing left to resume.
        opening.already = opening.already.take().filter(|a| a.dir.is_dir());
        let Ended::Done(answer) = ended else {
            opening.trouble = Some(Trouble::Lost);
            return;
        };
        if let Some(accepted) = answer.accepted {
            self.online_accept(accepted);
        }
        if stopped && !self.online.opening.open {
            // The window was closed: what comes now is not wanted any more.
            return;
        }
        let opening = &mut self.online.opening;
        match answer.found {
            Ok(Found::Branches(remote)) => {
                let named = opening.asked.as_ref().and_then(|(address, _)| {
                    let known = address.branch(&remote.branches)?;
                    Some(known.to_owned())
                });
                opening.branch = named.unwrap_or_else(|| remote.default.clone());
                opening.find.clear();
                opening.remote = Some(remote);
                // It is in memory for the session: not in a field any more.
                opening.sign_in.text.clear();
                opening.sign_in.other = false;
            }
            Ok(Found::Copy(copy)) => self.online_opened(*copy),
            Ok(Found::Already(dir)) => {
                opening.already = Some(Already {
                    dir,
                    branch: opening.branch.clone(),
                    ignored: None,
                });
            }
            Ok(Found::Ignored(dir, ignored)) => {
                opening.already = Some(Already {
                    dir,
                    branch: opening.branch.clone(),
                    ignored: Some(ignored),
                });
            }
            Err(e) => {
                if e == Trouble::Forgotten
                    && let Some((address, _)) = &opening.asked
                {
                    self.state.git_tokens.remove(address.origin());
                    opening.sign_in.other = true;
                }
                opening.trouble = Some(e);
            }
        }
    }

    /// A project came: its folder is opened as any other.
    fn online_opened(&mut self, copy: Copy) {
        let folder = copy.folder();
        let name = copy.address().full_name();
        self.online.opening = Opening::default();
        self.online_places();
        self.online.arrived = Some(copy);
        self.open_folder(folder);
        self.online.arrived = None;
        let t = self.strings();
        self.say(Level::Info, fill(t.ol_opened, &[&name]));
    }

    fn online_project_poll(&mut self) {
        let now = self.now;
        let Some(p) = &mut self.online.project else {
            return;
        };
        let mut settle = false;
        let mut publish = false;
        if let Some(ended) = p.resuming.as_mut().and_then(Task::poll) {
            p.resuming = None;
            let wanted = std::mem::take(&mut p.wanted);
            match ended {
                Ended::Done(Ok(copy)) => {
                    copy.branch().clone_into(&mut p.branch);
                    p.publishing.pending = copy.pending_branch().map(str::to_owned);
                    settle = copy.is_pending();
                    publish = wanted;
                    p.copy = Some(Arc::new(Mutex::new(copy)));
                }
                Ended::Done(Err(fault)) => p.trouble = Some(fault.into()),
                Ended::Lost => p.trouble = Some(Trouble::Lost),
            }
            if let Some(trouble) = &p.trouble {
                let text = trouble.text(self.config.settings.locale().strings());
                self.say(Level::Warn, text);
            }
        }
        let Some(p) = &mut self.online.project else {
            return;
        };
        if let Some(ended) = p.looking.as_mut().and_then(Task::poll) {
            p.looking = None;
            match ended {
                Ended::Done(Ok(seen)) => {
                    p.trouble = None;
                    p.unpublished = Some(seen.unpublished);
                    if let Some(special) = seen.special {
                        p.special = special;
                    }
                }
                // The card says it: what is not published is not known.
                Ended::Done(Err(fault)) => {
                    tracing::warn!("online project: {fault}");
                    p.trouble = Some(fault.into());
                }
                Ended::Lost => p.trouble = Some(Trouble::Lost),
            }
        }
        // Not while something is sent: the copy is held for all that time.
        if p.stale
            && p.looking.is_none()
            && !p.publishing.is_busy()
            && let Some(copy) = p.copy.clone()
        {
            p.stale = false;
            p.looked = now;
            let first = p.unpublished.is_none();
            p.looking = Some(Task::spawn("vyron-online-look", &self.repaint, move |_| {
                let copy = held(&copy);
                Ok(Seen {
                    unpublished: copy.unpublished()?,
                    special: first.then(|| copy.special()).transpose()?,
                })
            }));
        }
        if settle {
            self.online_settle();
        }
        if publish {
            self.online_publish(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_keeps_a_copy_is_told_by_its_name() {
        let mut work = Unpublished::default();
        assert_eq!(kept_by(&work), None);
        work.inside = vec!["vendor/lib".into(), "vendor/other".into()];
        let folders = "vendor/lib, vendor/other".to_owned();
        assert_eq!(kept_by(&work), Some(Trouble::Inside(folders)));
        work.commits = 1;
        assert_eq!(kept_by(&work), Some(Trouble::Work));
    }
}
