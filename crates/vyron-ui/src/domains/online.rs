//! The online projects: opened by their address without cloning them,
//! changed here as any folder, and published to their host once reviewed.
//!
//! The engine is [`vyron_git::online`]. Here is what the windows ask of it,
//! always in a task: Git, the network and the keychain never keep the
//! interface waiting. The copy of the project open is held as long as the
//! project is, so that no other window publishes from it.

pub(crate) mod accounts;
pub mod publish;
pub(crate) mod take;
mod vault;
pub mod words;

use crate::workbench::Workbench;
use accounts::Accounts;
use publish::Publishing;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};
use take::{Held, Next, Parting};
use vault::Queue;
pub(crate) use vault::host;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{CommandId, Strings};
use vyron_forge as forge;
use vyron_git::online::{
    Access, Address, Agreed, BadAddress, Clash, Copy, Fault, Halfway, Kind, Known, Progress,
    Remote, Removed, Secret, Special, Unpublished, branches,
};
use vyron_panel::task::{Ended, Task, Worker};
use vyron_settings::{GitAccount, Keys, Safe, State, git_id};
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
    /// The tokens of this session, by origin: the only place where they are
    /// in memory, and never written.
    tokens: HashMap<String, Pass>,
    /// The origins the person signed in to last as their own Git does.
    own: HashSet<String>,
    /// The window that opens a project.
    pub(crate) opening: Opening,
    /// The accounts, and the list of their projects, in that window.
    pub(crate) accounts: Accounts,
    /// What a VYRON stopped in the middle left is taken away.
    sweeping: Option<Task<()>>,
    /// What still writes in a project that is not open any more.
    parting: Vec<Parting>,
    /// The number of the last task that signs in, or of the last order the
    /// person gave about a token.
    turn: u64,
    /// By origin, the number of the last order: a token given, or forgotten.
    /// What an older task brings changes nothing.
    last: HashMap<String, u64>,
    /// What is to be written in the keychain, one after the other.
    vault: Queue,
    /// The origins whose token the keychain was asked to give up again.
    tried: HashSet<String>,
    /// Something true of the hosts could not be written: what is in memory is
    /// more recent than the state file.
    ahead: bool,
    /// The token of this origin is to be forgotten: asked while drawing, and
    /// done after, when everything is back in its place.
    pub(crate) forget_wanted: Option<String>,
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
    /// What the person asked for: the window comes once it is held.
    wanted: Option<Next>,
    /// The documents held while its files are written.
    held: Option<Held>,
    looking: Option<Task<Result<Seen, Fault>>>,
    /// The work that is only here, once looked for.
    pub(crate) unpublished: Option<Unpublished>,
    /// How many files are left to settle since the changes of others are
    /// here.
    pub(crate) to_settle: usize,
    /// Bringing them in was cut short.
    pub(crate) halfway: Option<Halfway>,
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
    clashes: Vec<Clash>,
    halfway: Option<Halfway>,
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

/// The fields a token is typed in: two windows can be shown together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenField {
    /// In the window that opens a project.
    Opening,
    /// In the one that publishes.
    Publishing,
    /// Where an account is connected.
    Account,
}

impl TokenField {
    const ALL: [TokenField; 3] = [
        TokenField::Opening,
        TokenField::Publishing,
        TokenField::Account,
    ];

    pub fn id(self) -> egui::Id {
        egui::Id::unique(match self {
            TokenField::Opening => "vyron-online-token-field",
            TokenField::Publishing => "vyron-online-publish-token-field",
            TokenField::Account => "vyron-online-account-token-field",
        })
    }

    /// Forgets what it held, to undo.
    pub fn empty(self, ctx: &egui::Context) {
        egui::text_edit::TextEditState::default().store(ctx, self.id());
    }
}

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
                token: online.usual_way(address.origin(), state).is_token(),
                forget: self.forget,
                origin: address.origin().to_owned(),
                ..SignIn::default()
            };
        }
    }

    /// The way chosen; none while the token is missing.
    pub fn way(&self, address: &Address, online: &Online, state: &State) -> Option<Way> {
        if address.is_ssh() || !self.token {
            return Some(Way::Own);
        }
        if !self.text.trim().is_empty() {
            return Some(Way::Typed {
                pass: Pass {
                    user: self.user.trim().to_owned(),
                    text: self.text.trim().into(),
                },
                keep: !self.forget,
            });
        }
        if self.other {
            return None;
        }
        online.known_token(address.origin(), state)
    }

    /// Empties the field when it is for this origin.
    fn clear(&mut self, origin: &str) {
        if self.origin == origin {
            self.text.clear();
            self.other = false;
        }
    }
}

/// A token of this session, and the name that goes with it (empty: the usual
/// one). No `Debug`: it would show in a message.
#[derive(Clone)]
pub(crate) struct Pass {
    pub user: String,
    pub text: Arc<str>,
}

/// How to sign in, for a task: the keychain is read there.
#[derive(Clone)]
pub(crate) enum Way {
    /// As the person's own Git signs in.
    Own,
    /// With the token held for this host.
    Held(Pass),
    /// With the token of the keychain, and the name that goes with it.
    Kept(String),
    /// With a token just typed.
    Typed { pass: Pass, keep: bool },
}

/// What a task signed in with.
pub(crate) enum Used {
    Own,
    Held,
    /// The token of the keychain: it is not asked again in this session.
    Read(Pass),
    /// The token just typed, and whether it is to be kept.
    Given {
        pass: Pass,
        keep: bool,
    },
}

/// A sign-in the host accepted, to be used again.
pub(crate) struct Accepted {
    origin: String,
    /// The number of the task.
    turn: u64,
    used: Used,
    /// Whose token it is, when the server was asked.
    account: Option<GitAccount>,
}

impl Accepted {
    /// The host of `address` accepted what the task `turn` signed in with. A
    /// token to be kept is so only now: a wrong one never is.
    pub fn new(address: &Address, turn: u64, used: Used) -> Accepted {
        Accepted {
            origin: address.origin().to_owned(),
            turn,
            used,
            account: None,
        }
    }
}

impl Pass {
    /// What Git is given for the project of `address`.
    fn access(&self, address: &Address) -> Result<Access, Trouble> {
        let secret = Secret::new(&self.text).ok_or(Trouble::BadToken)?;
        Ok(Access::token(address, Some(&self.user), secret)?)
    }
}

impl Way {
    /// Whether it is with a token.
    pub fn is_token(&self) -> bool {
        !matches!(self, Way::Own)
    }

    /// What Git is given for the project of `address`, and what was used. It
    /// can wait for the keychain.
    pub fn access(self, address: &Address, keys: &Keys) -> Result<(Access, Used), Trouble> {
        let (pass, used) = self.pass(address.origin(), keys)?;
        let access = match pass {
            Some(pass) => pass.access(address)?,
            None => Access::Own,
        };
        Ok((access, used))
    }

    /// The token for this host, none for the sign-in of Git, and what was
    /// used. It can wait for the keychain.
    fn pass(self, origin: &str, keys: &Keys) -> Result<(Option<Pass>, Used), Trouble> {
        Ok(match self {
            Way::Own => (None, Used::Own),
            Way::Held(pass) => (Some(pass), Used::Held),
            Way::Typed { pass, keep } => (Some(pass.clone()), Used::Given { pass, keep }),
            Way::Kept(user) => match keys.read_safe(&git_id(origin)) {
                Safe::Found(text) => {
                    let text = text.into();
                    let pass = Pass { user, text };
                    (Some(pass.clone()), Used::Read(pass))
                }
                Safe::Absent => return Err(Trouble::Forgotten),
                Safe::NoKeychain => return Err(Trouble::NoKeychain),
                Safe::Locked => return Err(Trouble::Locked),
            },
        })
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
    /// The branches, once the host gave them.
    pub remote: Option<Remote>,
    /// What was asked last, and whether it was with a token: never which.
    asked: Option<(Address, bool)>,
    /// The project, when it was chosen in the list of an account.
    pub from: Option<Chosen>,
    /// The branch to open.
    pub branch: String,
    /// The filter of the branches.
    pub find: String,
    /// How far the list of the branches is scrolled.
    pub scroll: f32,
    /// The project is already on this computer.
    pub already: Option<Already>,
    /// What went wrong.
    pub trouble: Option<Trouble>,
    /// Where the work is.
    pub progress: Option<Progress>,
    job: Option<Task<Answer, Progress>>,
    /// The number of that task.
    turn: u64,
}

/// A project chosen in the list of an account.
#[derive(Clone)]
pub(crate) struct Chosen {
    /// Its path on the server.
    path: String,
    /// Nothing can be published on it.
    pub archived: bool,
    /// The server said nothing of its code: the account may not read it.
    closed: bool,
    /// The rights its token takes.
    needs: String,
    /// The account, to ask whether its token is still good; none while its
    /// server asks to wait.
    forge: Option<Arc<dyn forge::Forge>>,
    host: String,
    kind: forge::Kind,
}

impl Chosen {
    /// What a refusal of Git says of a project the list shows. The list can
    /// be a few minutes old: the server is asked whether it still knows the
    /// token, before anything is blamed.
    fn explained(&self, trouble: Trouble) -> Trouble {
        let Trouble::Fault(fault @ (Fault::SignIn | Fault::Forbidden | Fault::NotFound)) = &trouble
        else {
            return trouble;
        };
        let Some(who) = self.forge.as_ref().map(|forge| forge.who()) else {
            return trouble;
        };
        match who {
            // Another token of this account would not help.
            Ok(_) if self.closed => Trouble::Closed,
            // Some servers answer so to a token without the right.
            Ok(_) if *fault == Fault::NotFound => {
                Trouble::Gone(self.path.clone(), self.needs.clone())
            }
            Ok(_) => Trouble::Git(self.needs.clone()),
            Err(fault @ forge::Fault::BadToken) => Trouble::Forge {
                fault,
                host: self.host.clone(),
                kind: Some(self.kind),
            },
            Err(_) => trouble,
        }
    }
}

/// A copy found where a new one was to be made.
pub(crate) struct Already {
    dir: PathBuf,
    /// The branch it is on.
    pub branch: String,
    /// What goes to the Trash with it: to be confirmed.
    pub also: Option<Agreed>,
}

/// A copy to be taken again from the online version.
struct Again {
    dir: PathBuf,
    /// The copy as this window had it: a task that looks at it, or reads a
    /// file, still holds it for a moment once the project is closed.
    ours: Weak<Mutex<Copy>>,
    /// What the person saw, and agreed to let go to the Trash; anything else
    /// is told first.
    agreed: Option<Agreed>,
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
    /// What would go to the Trash with the one there.
    Asks(PathBuf, Agreed),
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

    /// The address the task works on.
    pub fn asked_address(&self) -> Option<&Address> {
        self.asked.as_ref().map(|(address, _)| address)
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
        self.from = None;
        self.already = None;
        self.trouble = None;
    }
}

/// The name that goes with the token the keychain has for a host. One that
/// is to be forgotten is not used any more, even if it is still there.
pub(crate) fn kept_token<'a>(origin: &str, state: &'a State) -> Option<&'a String> {
    let kept = state.git_tokens.get(origin)?;
    (!state.git_to_forget.contains(origin)).then_some(kept)
}

/// What keeps a copy from being taken away, if anything does.
fn kept_by(work: &Unpublished) -> Option<Trouble> {
    // Publishing would not change these commits: the tags are what to look at.
    if work.files.is_empty() && !work.pending && !work.tagged.is_empty() {
        let tags: Vec<PathBuf> = work.tagged.iter().map(PathBuf::from).collect();
        return Some(Trouble::Tagged(words::list(&tags)));
    }
    if !work.files.is_empty() || work.commits > 0 || work.pending {
        return Some(Trouble::Work);
    }
    if work.unfinished {
        return Some(Fault::Unfinished.into());
    }
    if !work.hidden.is_empty() {
        return Some(Trouble::Hidden(words::list(&work.hidden)));
    }
    if !work.inside.is_empty() {
        return Some(Trouble::Inside(words::list(&work.inside)));
    }
    if !work.elsewhere.is_empty() {
        return Some(Trouble::Elsewhere(words::list(&work.elsewhere)));
    }
    (work.aside > 0).then_some(Trouble::Aside)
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
fn resume(dir: &Path, stopped: &dyn Fn() -> bool) -> Result<Copy, Fault> {
    let start = Instant::now();
    loop {
        match Copy::resume(dir) {
            Err(Fault::InUse) if start.elapsed() < Duration::from_secs(3) && !stopped() => {
                std::thread::sleep(Duration::from_millis(100));
            }
            answer => return answer,
        }
    }
}

/// The same for a copy this window just let go of. What its own tasks still do
/// with it ends by itself, however long Git takes in a large project: it is
/// waited for, and never taken for another window.
fn resume_ours(
    dir: &Path,
    ours: &Weak<Mutex<Copy>>,
    stopped: &dyn Fn() -> bool,
) -> Result<Copy, Fault> {
    while ours.strong_count() > 0 {
        if stopped() {
            return Err(Fault::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    resume(dir, stopped)
}

impl Online {
    /// Whether something of theirs is being done.
    pub(crate) fn is_busy(&self) -> bool {
        self.opening.working()
            || self.forget_wanted.is_some()
            || self.vault.is_busy()
            || self.accounts.is_busy()
            || !self.parting.is_empty()
            || self.search_waits()
            || self.list_waits()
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
        match self.tokens.get(origin) {
            Some(pass) => Some(Way::Held(pass.clone())),
            None => kept_token(origin, state).cloned().map(Way::Kept),
        }
    }

    /// How to sign in to a host when the person is not asked.
    pub(crate) fn usual_way(&self, origin: &str, state: &State) -> Way {
        let known = self.known_token(origin, state);
        known
            .filter(|_| !self.own.contains(origin))
            .unwrap_or(Way::Own)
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

    /// The software of this host, as its account says it, or as the person
    /// gave it before.
    pub(crate) fn known_kind(&self, origin: &str, state: &State) -> Option<Kind> {
        if let Some(account) = self.account(origin, state) {
            return Some(words::git_kind(account.kind));
        }
        self.places
            .iter()
            .map(|p| &p.known.address)
            .find(|a| a.origin() == origin)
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
                // Another window may have changed them.
                self.online_refresh_git();
                self.online_forget_again();
                self.online_first_screen();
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
        self.online_distrust();
        self.online.sweeping = Some(Task::spawn(
            "vyron-online-sweep",
            &self.repaint,
            move |_| {
                Copy::sweep(&root);
            },
        ));
    }

    /// Nothing is run in the projects here that were not trusted.
    fn online_distrust(&self) {
        for place in &self.online.places {
            if !self.state.trusts_exactly(&place.folder) {
                vyron_git::trust::distrust(&place.folder);
            }
        }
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
            self.online_let_go();
            return None;
        }
        let Some(place) = self.online.place_of(folder) else {
            self.online_let_go();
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
            wanted: None,
            held: None,
            looking: None,
            unpublished: None,
            to_settle: 0,
            halfway: None,
            special: Special::default(),
            stale: true,
            looked: self.now,
            publishing: Publishing::default(),
            dir: dir.clone(),
        };
        // The one before lets go of its copy first: it can be the same.
        self.online_let_go();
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
        // A bringing in that was cut writes the rest of its files then.
        let place = self
            .online
            .places
            .iter()
            .find(|place| place.known.dir == dir);
        if place.is_some_and(|place| place.known.halfway) {
            p.held = Some(Held::of(&p.folder));
        }
        let work = move |w: &Worker<()>| resume(&dir, &|| w.stopped());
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
        self.online_let_go();
    }

    /// The folder to trust for the online project open.
    pub(crate) fn online_trusts(&self) -> Option<PathBuf> {
        self.online.project.as_ref().map(|p| p.folder.clone())
    }

    /// Whether the project open is an online one.
    pub fn is_online(&self) -> bool {
        self.online.project.is_some()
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
        self.online_ask(address, way, None);
    }

    /// Asks the host for the branches of a project; `from` is where it was
    /// chosen, when its address was not typed.
    fn online_ask(&mut self, address: Address, way: Way, from: Option<Chosen>) {
        if self.online.opening.working() {
            return;
        }
        let keys = self.config.keys.clone();
        let turn = self.online_turn();
        let opening = &mut self.online.opening;
        opening.changed();
        opening.progress = None;
        opening.turn = turn;
        opening.asked = Some((address.clone(), way.is_token()));
        opening.from = from.clone();
        opening.job = Some(Task::spawn(
            "vyron-online-branches",
            &self.repaint,
            move |w: &Worker<Progress>| {
                let ask = || -> Result<(Remote, Accepted), Trouble> {
                    let (access, used) = way.access(&address, &keys)?;
                    let remote = branches(&address, &access, &mut |p| {
                        w.send(p);
                        !w.stopped()
                    })?;
                    Ok((remote, Accepted::new(&address, turn, used)))
                };
                match ask() {
                    Ok((remote, accepted)) => Answer {
                        found: Ok(Found::Branches(remote)),
                        accepted: Some(accepted),
                    },
                    Err(e) => Answer {
                        found: Err(match &from {
                            Some(chosen) => chosen.explained(e),
                            None => e,
                        }),
                        accepted: None,
                    },
                }
            },
        ));
    }

    /// Opens the project of an address, on the branch it names, or on the
    /// first one: as the window does once the branch is chosen. A token is
    /// the one VYRON knows for this host.
    #[doc(hidden)]
    pub fn open_online(&mut self, address: Address, branch: &str, access: Access) {
        let with_token = matches!(access, Access::Token(_));
        self.online.opening.asked = Some((address, with_token));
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
        let Some((address, with_token)) = opening.asked.clone().filter(|_| !opening.working())
        else {
            return;
        };
        let way = if with_token {
            // Accepted a moment ago: the keychain is not asked again.
            self.online.known_token(address.origin(), &self.state)
        } else {
            Some(Way::Own)
        };
        let Some(way) = way else {
            // Another window took it away since.
            let opening = &mut self.online.opening;
            opening.changed();
            opening.sign_in.other = true;
            opening.trouble = Some(Trouble::Forgotten);
            return;
        };
        let branch = opening.branch.clone();
        let keys = self.config.keys.clone();
        let turn = self.online_turn();
        let opening = &mut self.online.opening;
        opening.trouble = None;
        opening.progress = None;
        opening.turn = turn;
        // The copy here keeps its buttons: it stays if this fails.
        if again.is_none() {
            opening.already = None;
        }
        opening.job = Some(Task::spawn(
            "vyron-online-open",
            &self.repaint,
            move |w: &Worker<Progress>| {
                let open = || -> Result<Found, Trouble> {
                    let (access, _) = way.access(&address, &keys)?;
                    if let Some(Again {
                        dir,
                        ours,
                        agreed,
                        unsaved,
                    }) = again
                    {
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
                        let copy = resume_ours(&dir, &ours, &|| w.stopped())?;
                        // Looked at here for its reasons to be told one by
                        // one; the removal looks again by itself.
                        if let Some(trouble) = kept_by(&copy.all_unpublished()?) {
                            return Err(trouble);
                        }
                        let mut trash = |path: &Path| vyron_filesystem::ops::to_trash(path);
                        match copy.remove(agreed.as_ref(), true, &mut trash)? {
                            Removed::Ask(also) => return Ok(Found::Asks(dir, also)),
                            Removed::Deleted | Removed::InTrash(_) => {}
                        }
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
        self.online.accounts.close();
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
    /// here; refused when it has work not published. `sure`: what was shown
    /// can go to the Trash with it.
    pub(crate) fn online_again(&mut self, sure: bool) {
        let Some(already) = &self.online.opening.already else {
            return;
        };
        let dir = already.dir.clone();
        let agreed = already.also.clone().filter(|_| sure);
        self.online_places();
        let mut unsaved = None;
        let mut ours = Weak::new();
        if let Some(folder) = self.online.folder_of(&dir) {
            let open = self.online.project.as_ref().filter(|p| p.dir == dir);
            let is_open = open.is_some();
            if let Some(copy) = open.and_then(|p| p.copy.as_ref()) {
                ours = Arc::downgrade(copy);
            }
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
        self.online_bring(Some(Again {
            dir,
            ours,
            agreed,
            unsaved,
        }));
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

    /// The documents under `folder` with changes not on the disk yet. The
    /// cells of a notebook reach its text a moment after they are typed: they
    /// are written in it first.
    fn online_unsaved(&mut self, folder: &Path) -> Vec<usize> {
        for i in 0..self.docs.len() {
            let path = self.docs[i].path.as_ref();
            if path.is_some_and(|p| self.is_under(p, folder)) {
                self.notebook_flush(i);
            }
        }
        let mine = |p: &PathBuf| self.is_under(p, folder);
        (0..self.docs.len())
            .filter(|i| {
                let d = &self.docs[*i];
                d.is_dirty() && d.path.as_ref().is_some_and(mine)
            })
            .collect()
    }

    // ── What the tasks give ─────────────────────────────────────────────

    /// Takes what the tasks found, and starts the next look.
    pub(crate) fn online_poll(&mut self) {
        if let Some(task) = &mut self.online.sweeping
            && task.poll().is_some()
        {
            self.online.sweeping = None;
            // One whose removal was cut is there again.
            self.online_places();
            self.online_distrust();
        }
        if let Some(origin) = self.online.forget_wanted.take() {
            self.online_forget(&origin);
        }
        self.online_vault_poll();
        self.online_accounts_poll();
        self.online_opening_poll();
        self.online_parting_poll();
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
                opening.scroll = 0.0;
                opening.focus = true;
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
                    also: None,
                });
            }
            Ok(Found::Asks(dir, also)) => {
                opening.already = Some(Already {
                    dir,
                    branch: opening.branch.clone(),
                    also: Some(also),
                });
            }
            Err(e) => {
                let forgotten = e == Trouble::Forgotten;
                opening.sign_in.other |= forgotten || e == Trouble::NoKeychain;
                opening.trouble = Some(e);
                let turn = opening.turn;
                let asked = opening.asked.as_ref();
                if let Some((address, _)) = asked.filter(|_| forgotten) {
                    let origin = address.origin().to_owned();
                    self.online_token_gone(&origin, turn);
                }
            }
        }
    }

    /// A project came: its folder is opened as any other.
    fn online_opened(&mut self, copy: Copy) {
        let folder = copy.folder();
        let name = copy.address().full_name();
        self.online.opening = Opening::default();
        self.online.accounts.close();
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
        let mut begin = None;
        let mut free = None;
        if let Some(ended) = p.resuming.as_mut().and_then(Task::poll) {
            p.resuming = None;
            free = p.held.take();
            let wanted = p.wanted.take();
            match ended {
                Ended::Done(Ok(copy)) => {
                    copy.branch().clone_into(&mut p.branch);
                    p.publishing.pending = copy.pending_branch().map(str::to_owned);
                    p.halfway = copy.halfway();
                    settle = copy.is_pending();
                    begin = wanted;
                    p.copy = Some(Arc::new(Mutex::new(copy)));
                }
                Ended::Done(Err(fault)) => p.trouble = Some(fault.into()),
                Ended::Lost => p.trouble = Some(Trouble::Lost),
            }
            let halfway = p.halfway.map(|h| Trouble::Fault(Fault::Halfway(h)));
            if let Some(trouble) = p.trouble.as_ref().or(halfway.as_ref()) {
                let text = trouble.text(self.config.settings.locale().strings());
                self.say(Level::Warn, text);
            }
        }
        match free {
            Some(held) => self.online_free(held),
            None => self.online_hold_documents(),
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
                    p.to_settle = seen.clashes.len();
                    p.halfway = seen.halfway;
                    // A command, or the editor, can have settled some.
                    if !p.publishing.is_busy() {
                        p.publishing.clashes = seen.clashes;
                        p.publishing.halfway = seen.halfway;
                    }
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
                let mut copy = held(&copy);
                Ok(Seen {
                    // What keeps them from being known is told when it
                    // matters.
                    clashes: copy.clashes().unwrap_or_default(),
                    halfway: copy.halfway(),
                    unpublished: copy.unpublished()?,
                    special: first.then(|| copy.special()).transpose()?,
                })
            }));
        }
        if settle {
            self.online_settle();
        }
        if let Some(next) = begin {
            self.online_begin(next);
        }
    }
}

/// A host for the tests, in a folder of this computer.
#[cfg(test)]
#[path = "../../../vyron-git/tests/online/host.rs"]
#[allow(dead_code)]
mod test_host;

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
        work.hidden = vec!["my.conf".into()];
        let files = "my.conf".to_owned();
        assert_eq!(kept_by(&work), Some(Trouble::Hidden(files)));
        work.commits = 1;
        assert_eq!(kept_by(&work), Some(Trouble::Work));
        let work = Unpublished {
            aside: 1,
            ..Unpublished::default()
        };
        assert_eq!(kept_by(&work), Some(Trouble::Aside));
        let work = Unpublished {
            elsewhere: vec!["/work/hot".into()],
            aside: 1,
            ..Unpublished::default()
        };
        let folder = "/work/hot".to_owned();
        assert_eq!(kept_by(&work), Some(Trouble::Elsewhere(folder)));
        let mut work = Unpublished {
            unfinished: true,
            ..Unpublished::default()
        };
        assert_eq!(kept_by(&work), Some(Fault::Unfinished.into()));
        // Not to be published: they may be the versions of the host.
        work.commits = 2;
        work.tagged = vec!["v1.0".into(), "v1.1".into()];
        let tags = "v1.0, v1.1".to_owned();
        assert_eq!(kept_by(&work), Some(Trouble::Tagged(tags)));
        work.files = vec!["a.txt".into()];
        assert_eq!(kept_by(&work), Some(Trouble::Work));
        // What the person decides of is asked, not refused.
        let work = Unpublished {
            ignored: vec!["debug.log".into()],
            ..Unpublished::default()
        };
        assert_eq!(kept_by(&work), None);
    }

    /// Lets the window take what its tasks give, until this.
    fn until(wb: &mut Workbench, what: &str, ok: impl Fn(&Workbench) -> bool) {
        let start = Instant::now();
        while !ok(wb) {
            assert!(start.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(5));
            wb.poll();
        }
    }

    #[test]
    fn a_look_still_at_work_is_not_taken_for_another_window() {
        let host = test_host::Host::new("own-look", &[("a.txt", b"one\n")]);
        let place = test_host::Folder::new("own-look");
        let mut wb = Workbench::new(crate::Options {
            paths: Some(vyron_settings::Paths::under(
                &place.0.join("config"),
                &place.0.join("data"),
            )),
            ..crate::Options::default()
        });
        let address = Address::for_tests(&host.bare());
        wb.open_online(address.clone(), "main", Access::Own);
        until(&mut wb, "the project opens", |wb| {
            wb.is_online() && !wb.online.is_busy()
        });
        host.change("New", &[("new.txt", Some(b"new\n"))]);
        // As when the person asks for it again and it is already here.
        let project = wb.online.project().unwrap();
        let (dir, folder) = (project.dir.clone(), project.folder.clone());
        // What a task that counts the changes holds, Git being slow.
        let look = project.copy().unwrap();
        wb.online.opening = Opening {
            open: true,
            asked: Some((address, false)),
            branch: "main".to_owned(),
            already: Some(Already {
                dir,
                branch: "main".to_owned(),
                also: None,
            }),
            ..Opening::default()
        };
        wb.online_again(false);
        assert!(wb.online.opening.working());
        // Longer than another window is waited for.
        let start = Instant::now();
        until(&mut wb, "the look ends", |wb| {
            !wb.online.opening.working() || start.elapsed() > Duration::from_secs(4)
        });
        assert_eq!(wb.online.opening.trouble, None);
        drop(look);
        until(&mut wb, "the project is here again", |wb| {
            !wb.online.opening.working()
        });
        assert_eq!(wb.online.opening.trouble, None);
        assert!(wb.is_online());
        assert!(folder.join("new.txt").is_file());
    }
}
