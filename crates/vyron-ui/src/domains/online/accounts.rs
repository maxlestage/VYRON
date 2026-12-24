//! The accounts of the person on their Git servers, and the list of their
//! projects: where they are, the token that opens them, and what the server
//! gives, page by page.
//!
//! The engine is [`vyron_forge`], always asked in a task. The token is the
//! one VYRON has for the host, given here or for a project: there is one for
//! each host, or for each organization or collection of Azure DevOps, and it
//! is kept, used and forgotten in the same way.

use super::words::{Trouble, forge_kind, git_kind, needs};
use super::{Accepted, Chosen, Online, Pass, TokenField, Used, Way, host};
use crate::workbench::Workbench;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use vyron_forge as forge;
use vyron_forge::Forge;
use vyron_git::online::{Address, Fault, Kind};
use vyron_panel::task::{Ended, Task, Worker};
use vyron_settings::{GitAccount, Keys, State};

/// The public sites one click away. Without any of them, only the buttons
/// are missing.
pub(crate) const SITES: &[&str] = &[
    "github.com",
    "gitlab.com",
    "gitea.com",
    "bitbucket.org",
    "dev.azure.com",
];

/// How long a list read before is shown without being read again, in
/// seconds.
const FRESH: f64 = 600.0;

/// How long after the last letter the server is searched, in seconds.
const PAUSE: f64 = 0.5;

/// The least letters the server is searched for by itself.
const LETTERS: usize = 2;

/// What the window that opens a project shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Screen {
    /// The address of a project.
    #[default]
    Address,
    /// Which site to connect.
    Site,
    /// The software of a server that does not tell it.
    Kind,
    /// The token of an account.
    Token,
    /// The projects of an account.
    Projects,
    /// The accounts, to see their projects or to forget them.
    Accounts,
}

/// The accounts, and what is typed to connect one.
#[derive(Default)]
pub(crate) struct Accounts {
    pub screen: Screen,
    /// The field of the screen takes the keyboard.
    pub focus: bool,
    /// The address of the site, as it is typed.
    pub site: String,
    /// The server found there.
    pub place: Option<Place>,
    /// The address of the server as it is typed, when it is asked: a page was
    /// given, for a site that does not tell its software. That of a collection
    /// on Azure DevOps.
    pub server: Option<String>,
    /// The software the person chose: `Some(None)` is another one.
    pub chosen: Option<Option<forge::Kind>>,
    /// The token being typed.
    pub token: String,
    /// It is not to be kept in the keychain.
    pub forget: bool,
    /// The token known cannot list: another one is needed.
    pub lacks: bool,
    /// What went wrong while connecting.
    pub trouble: Option<Trouble>,
    /// The key of the account to be forgotten, once confirmed.
    pub asked: Option<String>,
    /// What was forgotten, to be read.
    pub said: Option<String>,
    /// The projects of the account shown.
    pub list: Listing,
    /// By key, the accounts of this session only: their token is not
    /// kept.
    visiting: BTreeMap<String, GitAccount>,
    /// The accounts read from the server, by key, with the token
    /// used now, and what that token may do. For the others, the name written
    /// may be that of another.
    checked: HashMap<String, Option<forge::Rights>>,
    /// By key, until when the server asked to wait.
    waits: HashMap<String, f64>,
    looking: Option<Looking>,
    connecting: Option<Connecting>,
}

/// A server, and its software once known.
#[derive(Clone)]
pub(crate) struct Place {
    pub address: forge::Address,
    pub kind: Option<forge::Kind>,
}

/// An account VYRON can list the projects of.
#[derive(Clone)]
pub(crate) struct Account {
    pub key: String,
    pub address: forge::Address,
    pub kind: forge::Kind,
    pub login: String,
}

/// The site whose software is being found out.
struct Looking {
    typed: forge::Address,
    /// The person already said that the token VYRON has serves.
    known: bool,
    task: Task<Result<Option<(forge::Address, forge::Kind)>, forge::Fault>>,
}

/// What a task that uses a token waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Doing {
    /// The keychain, that can wait for the person.
    Keychain,
    Server,
}

/// An account being connected.
struct Connecting {
    place: Place,
    /// With the token VYRON has, and not the one typed.
    known: bool,
    turn: u64,
    doing: Doing,
    task: Task<Tried, Doing>,
}

/// What connecting gave.
struct Tried {
    /// The token read from the keychain: it is not asked again.
    read: Option<Pass>,
    found: Result<Connected, Trouble>,
}

/// An account the server knows, that lists its projects.
struct Connected {
    used: Used,
    /// Where it is: above what was given, when that was only a part of it.
    address: forge::Address,
    account: forge::Account,
    rights: Option<forge::Rights>,
    /// The start of the list; its fault, when it is a passing one.
    first: Result<forge::Page, forge::Fault>,
    forge: Arc<dyn Forge>,
}

/// The projects of an account.
#[derive(Default)]
pub(crate) struct Listing {
    /// The key of the account; none before one is shown.
    pub key: Option<String>,
    forge: Option<Arc<dyn Forge>>,
    pub rights: Option<forge::Rights>,
    /// The words searched, as they are typed.
    pub find: String,
    /// The row chosen with the keyboard.
    pub selected: usize,
    /// How far the list is scrolled.
    pub scroll: f32,
    /// What went wrong; what was read before stays.
    pub trouble: Option<Trouble>,
    /// What was being read when it did.
    failed: Option<Wanted>,
    /// The projects, without any words.
    all: Loaded,
    /// The answer of the server to these words.
    found: Option<(String, Loaded)>,
    /// The words asked last.
    searched: String,
    typed_at: f64,
    /// When the first page was read.
    read_at: Option<f64>,
    job: Option<Reading>,
    /// What to read once the task has stopped: the last asked wins.
    wanted: Option<Wanted>,
    /// The projects shown, and what they were chosen with.
    rows: Vec<Row>,
    rows_of: Option<(String, u64)>,
    /// How many times the projects changed.
    version: u64,
}

/// Where a project shown is.
#[derive(Clone, Copy)]
enum Row {
    All(usize),
    Found(usize),
}

/// The projects read so far.
#[derive(Default)]
struct Loaded {
    projects: Vec<forge::Project>,
    /// Their paths: one that moved up comes twice.
    paths: HashSet<String>,
    next: Option<forge::Cursor>,
    incomplete: bool,
}

/// A part of the list to read.
#[derive(Clone)]
struct Wanted {
    find: String,
    after: Option<forge::Cursor>,
}

/// A part being read.
struct Reading {
    wanted: Wanted,
    turn: u64,
    since: f64,
    doing: Doing,
    task: Task<Listed, Doing>,
}

/// What reading gave.
struct Listed {
    /// The token read from the keychain: it is not asked again.
    read: Option<Pass>,
    forge: Option<Arc<dyn Forge>>,
    /// Whose token it is, when it was asked.
    who: Option<(forge::Account, Option<forge::Rights>)>,
    page: Result<forge::Page, Trouble>,
}

/// What is under the projects shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum More {
    /// The list goes on.
    List,
    /// The search can go further.
    Search,
}

/// A host VYRON has something of, in the list of the accounts.
pub(crate) struct Site {
    pub key: String,
    pub account: Option<Account>,
    /// Its projects can be listed.
    pub lists: bool,
    /// Its token is in the keychain, and not only in memory.
    pub kept: bool,
    /// A token is used; else there is only one left to erase.
    pub used: bool,
    /// The keychain is being asked.
    pub writing: bool,
    /// An erased token is still in the keychain.
    pub left: bool,
    /// The page of its tokens.
    pub page: Option<String>,
}

impl Place {
    /// The site, to show: `example.com/gitlab`.
    pub fn name(&self) -> String {
        name(&self.address)
    }
}

/// The site, to show: `example.com/gitlab`.
fn name(address: &forge::Address) -> String {
    host(&address.web()).to_owned()
}

impl Account {
    /// The account the state has for `key`. One whose address is not that
    /// of its key is not used: a file changed by hand must not send a
    /// token elsewhere.
    fn read(key: &str, account: &GitAccount) -> Option<Account> {
        let kind = forge::Kind::from_id(&account.kind)?;
        let address = seen_as(forge::Address::parse(&account.web).ok()?, kind);
        (address.account() == key).then(|| Account {
            key: key.to_owned(),
            address,
            kind,
            login: account.login.clone(),
        })
    }

    /// The site, to show.
    pub fn site(&self) -> String {
        name(&self.address)
    }

    /// The account and its site: `nora · github.com`.
    pub fn name(&self) -> String {
        format!("{} · {}", self.login, self.site())
    }

    fn place(&self) -> Place {
        Place {
            address: self.address.clone(),
            kind: Some(self.kind),
        }
    }
}

/// The address to ask for, for a server of this software with that page: it
/// is to be corrected, since nothing tells the folder of a server from what a
/// page of it has there. None when there is nothing to ask.
fn asked_at(page: &forge::Address, kind: Option<forge::Kind>) -> Option<String> {
    match kind {
        Some(forge::Kind::Azure) => Some(page.collection().web()),
        // Its pages have folders of their own: what comes before them is the
        // server. It is asked in any case, since it is often in a folder.
        Some(forge::Kind::BitbucketServer) => Some(page.bitbucket_server().web()),
        _ => page.has_folder().then(|| page.origin().to_owned()),
    }
}

/// The address of a server, once its software is known: a token of Azure
/// DevOps is for a collection of its server, and not for all of it.
fn seen_as(address: forge::Address, kind: forge::Kind) -> forge::Address {
    match kind {
        forge::Kind::Azure => address.collection(),
        _ => address,
    }
}

/// The software of the server of an account, when its address tells it: that
/// of a public site, or that of a collection of Azure DevOps Server.
fn told_by_key(address: &forge::Address) -> Option<forge::Kind> {
    let collection = address.account() != address.origin();
    forge::Kind::known(address).or(collection.then_some(forge::Kind::Azure))
}

/// What the state keeps of an account.
fn written(address: &forge::Address, kind: forge::Kind, account: &forge::Account) -> GitAccount {
    GitAccount {
        kind: kind.id().to_owned(),
        web: address.web(),
        login: account.login.clone(),
        ..GitAccount::default()
    }
}

/// The address Git takes for a project of this account. None when the two
/// ways of reading it differ: the token is then sent nowhere.
fn git_address(
    site: &forge::Address,
    kind: forge::Kind,
    project: &forge::Project,
) -> Option<Address> {
    // The software is told: the name of a host can make one think of another.
    let address = Address::parse_as(&project.clone, Some(git_kind(kind))).ok()?;
    let here = format!("{}/", site.origin());
    let same = address.account() == site.account()
        && address.url() == project.clone
        && project.clone.starts_with(&here);
    same.then_some(address)
}

/// A server asked with this token, for a task.
fn signed_in(
    place: &forge::Address,
    kind: forge::Kind,
    pass: &Pass,
) -> Result<Arc<dyn Forge>, Trouble> {
    let token = forge::Token::new(&pass.text).map_err(|_| Trouble::BadToken)?;
    let forge = forge::connect(kind, place, &token).map_err(|fault| said_by(place, kind, fault))?;
    Ok(Arc::from(forge))
}

/// What the server at `address` answered instead.
fn said_by(address: &forge::Address, kind: forge::Kind, fault: forge::Fault) -> Trouble {
    Trouble::Forge {
        fault,
        host: name(address),
        kind: Some(kind),
    }
}

/// Connects an account, for a task: who it is, what its token may do, and
/// the start of the list. Nothing is written: a token is only kept once the
/// server took it.
fn connect(way: Way, place: &Place, kind: forge::Kind, keys: &Keys, w: &Worker<Doing>) -> Tried {
    let mut read = None;
    let found = (|| {
        if matches!(way, Way::Kept(_)) {
            w.send(Doing::Keychain);
        }
        let (pass, used) = way.pass(place.address.account(), keys)?;
        if let Used::Read(pass) = &used {
            read = Some(pass.clone());
        }
        w.send(Doing::Server);
        let pass = pass.ok_or(Trouble::Forgotten)?;
        let mut address = place.address.clone();
        let mut forge = signed_in(&address, kind, &pass)?;
        let who = |forge: &dyn Forge, address: &forge::Address| {
            forge.who().map_err(|fault| said_by(address, kind, fault))
        };
        let mut account = who(&*forge, &address)?;
        // The page of a project, given for that of its collection. On the
        // same server, the token is for the whole of it.
        if let Some(whole) = forge.whole() {
            address = whole;
            forge = signed_in(&address, kind, &pass)?;
            account = who(&*forge, &address)?;
        }
        let rights = forge.rights().ok();
        let first = forge.projects("", None, &|| !w.stopped());
        // A token that cannot list is of no use here. Anything else passes.
        if let Err(fault @ forge::Fault::MissingRight { .. }) = first {
            return Err(said_by(&address, kind, fault));
        }
        Ok(Connected {
            used,
            address,
            account,
            rights,
            first,
            forge,
        })
    })();
    Tried { read, found }
}

impl Loaded {
    fn new(page: forge::Page) -> Loaded {
        let mut loaded = Loaded::default();
        loaded.add(page);
        loaded
    }

    /// Adds the page that follows, without what is already here.
    fn add(&mut self, page: forge::Page) {
        for project in page.projects {
            if self.paths.insert(project.path.clone()) {
                self.projects.push(project);
            }
        }
        self.next = page.next;
        self.incomplete |= page.incomplete;
    }
}

impl Listing {
    fn of(key: &str) -> Listing {
        Listing {
            key: Some(key.to_owned()),
            ..Listing::default()
        }
    }

    /// Whether a part of the list is being read, or about to be.
    fn is_busy(&self) -> bool {
        self.job.is_some() || self.wanted.is_some()
    }

    /// The words searched.
    pub fn words(&self) -> &str {
        self.find.trim()
    }

    /// Whether the list is being read: some words are searched, or none.
    pub fn reading(&self) -> Option<More> {
        let job = self.job.as_ref()?;
        let wanted = self.wanted.as_ref().unwrap_or(&job.wanted);
        Some(if wanted.find.is_empty() {
            More::List
        } else {
            More::Search
        })
    }

    /// What the reading waits for.
    pub fn doing(&self) -> Doing {
        self.job.as_ref().map_or(Doing::Server, |job| job.doing)
    }

    /// Whether the person asked it to stop.
    pub fn stopping(&self) -> bool {
        self.wanted.is_none() && self.job.as_ref().is_some_and(|job| job.task.stopping())
    }

    /// Whether a search has lasted long enough to say why.
    pub fn is_slow(&self, now: f64) -> bool {
        self.job.as_ref().is_some_and(|job| now - job.since > 3.0)
    }

    /// Stops the search; what it found stays.
    pub fn stop(&mut self) {
        self.wanted = None;
        if let Some(job) = &self.job {
            job.task.stop();
        }
    }

    /// Whether the first page came.
    pub fn is_read(&self) -> bool {
        self.read_at.is_some()
    }

    /// The words changed.
    pub fn typed(&mut self, now: f64) {
        self.typed_at = now;
        self.selected = 0;
        self.scroll = 0.0;
        // Without a list, words change nothing to what went wrong.
        if self.is_read() {
            self.trouble = None;
            self.failed = None;
        }
    }

    /// Whether the list is being read from its start: a search waits for it.
    fn is_starting(&self) -> bool {
        let now = self.job.as_ref().map(|job| &job.wanted);
        self.wanted
            .as_ref()
            .or(now)
            .is_some_and(|w| w.find.is_empty() && w.after.is_none())
    }

    /// Whether the server is to be searched for what is typed: what is here
    /// does not tell all.
    fn wants_search(&self) -> bool {
        self.is_read()
            && !self.is_starting()
            && self.all.next.is_some()
            && self.searched != self.words()
            && self.words().chars().count() >= LETTERS
    }

    /// The answer of the server to the words typed.
    fn answer(&self) -> Option<&Loaded> {
        let (words, loaded) = self.found.as_ref()?;
        (words == self.words()).then_some(loaded)
    }

    /// Whether more can be read for what is typed.
    pub fn more(&self) -> Option<More> {
        let next = self.all.next?;
        if self.words().is_empty() {
            return Some(More::List);
        }
        // Not searched yet: the rest of the list may have it.
        let goes_on = self.answer().map_or(Some(next), |found| found.next);
        goes_on.map(|_| More::Search)
    }

    /// Whether some projects are known to be missing.
    pub fn is_incomplete(&self) -> bool {
        let found = self.answer().is_some_and(|found| found.incomplete);
        self.all.incomplete || found
    }

    /// How many projects are shown: those that have the words, in the order
    /// of the server.
    pub fn len(&mut self) -> usize {
        let now = (self.words().to_owned(), self.version);
        if self.rows_of.as_ref() != Some(&now) {
            let find = &now.0;
            let has = |p: &forge::Project| find.is_empty() || p.has(find);
            let all = self.all.projects.iter().enumerate();
            let mut rows: Vec<Row> = all
                .filter(|(_, p)| has(p))
                .map(|(i, _)| Row::All(i))
                .collect();
            // What is found further comes after what was already here.
            if let Some((_, found)) = self.found.as_ref().filter(|_| !find.is_empty()) {
                let found = found.projects.iter().enumerate();
                rows.extend(
                    found
                        .filter(|(_, p)| !self.all.paths.contains(&p.path) && has(p))
                        .map(|(i, _)| Row::Found(i)),
                );
            }
            self.rows = rows;
            self.rows_of = Some(now);
        }
        self.rows.len()
    }

    /// The project of a row of [`Listing::len`].
    pub fn project(&self, row: usize) -> Option<&forge::Project> {
        match *self.rows.get(row)? {
            Row::All(i) => self.all.projects.get(i),
            Row::Found(i) => self.found.as_ref()?.1.projects.get(i),
        }
    }

    /// Takes a part of the list.
    fn take(&mut self, wanted: Wanted, page: forge::Page, now: f64) {
        self.version += 1;
        match (wanted.find.is_empty(), wanted.after) {
            (true, None) => {
                self.all = Loaded::new(page);
                self.read_at = Some(now);
            }
            (true, Some(_)) => self.all.add(page),
            (false, None) => self.found = Some((wanted.find, Loaded::new(page))),
            (false, Some(_)) => {
                if let Some((words, found)) = &mut self.found
                    && *words == wanted.find
                {
                    found.add(page);
                }
            }
        }
    }
}

impl Accounts {
    /// Whether something of theirs is being done.
    pub(super) fn is_busy(&self) -> bool {
        self.looking.is_some() || self.connecting.is_some() || self.list.is_busy()
    }

    /// The site whose software is being found out.
    pub fn looking(&self) -> Option<String> {
        self.looking.as_ref().map(|looking| name(&looking.typed))
    }

    /// The site an account is being connected to, and what is waited for.
    pub fn connecting(&self) -> Option<(String, Doing)> {
        let connecting = self.connecting.as_ref()?;
        Some((connecting.place.name(), connecting.doing))
    }

    /// Stops what is being asked to connect: it wrote nothing.
    pub fn stop(&mut self) {
        self.looking = None;
        self.connecting = None;
    }

    /// Shows another screen.
    pub fn show(&mut self, screen: Screen) {
        self.stop();
        self.screen = screen;
        self.focus = true;
        self.trouble = None;
        self.asked = None;
        self.said = None;
        self.lacks = false;
        self.token.clear();
    }

    /// The window is closed: what is being asked is not wanted any more. The
    /// list read before stays.
    pub fn close(&mut self) {
        let screen = self.screen;
        self.show(screen);
        self.no_place();
        self.forget = false;
        self.list.job = None;
        self.list.wanted = None;
        self.list.find.clear();
        self.list.searched.clear();
        self.list.found = None;
        self.list.selected = 0;
        self.list.scroll = 0.0;
        self.list.version += 1;
        // It was about what was asked then.
        self.list.trouble = None;
        self.list.failed = None;
    }

    /// The server found is not the one wanted: nothing is known of the site.
    fn no_place(&mut self) {
        self.place = None;
        self.server = None;
        self.chosen = None;
    }

    /// The software of the server that does not tell it. The address asked
    /// for is the one this software needs, unless the person wrote another.
    pub fn choose(&mut self, kind: Option<forge::Kind>) {
        let before = self.chosen.flatten();
        self.chosen = Some(kind);
        if let Some(place) = &self.place
            && self.server == asked_at(&place.address, before)
        {
            self.server = asked_at(&place.address, kind);
        }
    }

    /// Whether what is said of a server that does not tell its software is
    /// enough to go on.
    pub fn is_told(&self) -> bool {
        let server = self.server.as_ref();
        self.chosen.is_some() && server.is_none_or(|s| !s.trim().is_empty())
    }

    /// Until when the server asked to wait, in seconds from now.
    pub fn wait_left(&self, key: &str, now: f64) -> Option<f64> {
        let left = self.waits.get(key)? - now;
        (left > 0.0).then_some(left)
    }

    /// Remembers that the server asked to wait.
    fn note(&mut self, key: &str, trouble: &Trouble, now: f64) {
        if let Trouble::Forge {
            fault: forge::Fault::TooMany { wait },
            ..
        } = trouble
        {
            let until = now + wait.as_secs_f64();
            self.waits.insert(key.to_owned(), until);
        }
    }

    /// The token of this host is another one: whose it is, and what it shows,
    /// are to be asked again.
    pub(super) fn another_token(&mut self, key: &str) {
        self.checked.remove(key);
        self.waits.remove(key);
        if self.list.key.as_deref() == Some(key) {
            self.list = Listing::of(key);
        }
    }

    /// The account of this host is in the state now.
    pub(super) fn kept(&mut self, key: &str) {
        self.visiting.remove(key);
    }

    /// The account of this host is for this session.
    pub(super) fn visits(&mut self, key: &str, account: GitAccount) {
        self.visiting.insert(key.to_owned(), account);
    }

    /// The account of this host, when it is for this session.
    pub(super) fn visiting(&self, key: &str) -> Option<&GitAccount> {
        self.visiting.get(key)
    }

    /// Nothing is left here of this host.
    pub(super) fn forget(&mut self, key: &str) {
        self.another_token(key);
        self.visiting.remove(key);
        self.asked = None;
        if self.list.key.as_deref() == Some(key) {
            self.list = Listing::default();
            if self.screen == Screen::Projects {
                self.show(Screen::Accounts);
            }
        }
        if self
            .connecting
            .as_ref()
            .is_some_and(|c| c.place.address.account() == key)
        {
            self.connecting = None;
        }
        if self
            .place
            .as_ref()
            .is_some_and(|p| p.address.account() == key)
        {
            self.token.clear();
            self.lacks = false;
        }
    }
}

impl Online {
    /// Whether the server is about to be searched for what is typed.
    pub(super) fn search_waits(&self) -> bool {
        let accounts = &self.accounts;
        self.opening.open
            && self.opening.remote.is_none()
            && accounts.screen == Screen::Projects
            && accounts.list.wants_search()
    }

    /// Whether the projects are shown and were never read, with nothing under
    /// way that would: another token was given in another window.
    pub(super) fn list_waits(&self) -> bool {
        let list = &self.accounts.list;
        self.opening.open
            && self.opening.remote.is_none()
            && !self.opening.working()
            && self.accounts.screen == Screen::Projects
            && !(list.is_read() || list.is_busy() || list.trouble.is_some())
    }

    /// The account of this host.
    pub(crate) fn account(&self, key: &str, state: &State) -> Option<Account> {
        let account = self.accounts.visiting(key);
        Account::read(key, account.or_else(|| state.git_accounts.get(key))?)
    }

    /// The accounts whose projects can be shown now, by their host.
    pub(crate) fn listed(&self, state: &State) -> Vec<Account> {
        let kept = state.git_accounts.keys();
        let keys: BTreeSet<&String> = kept.chain(self.accounts.visiting.keys()).collect();
        keys.into_iter()
            .filter(|key| self.known_token(key, state).is_some())
            .filter_map(|key| self.account(key, state))
            .collect()
    }

    /// Whether this server, that does not tell its software, is said to be
    /// Bitbucket Data Center: by its name, or by the person before.
    fn is_bitbucket_server(&self, page: &forge::Address, state: &State) -> bool {
        let known = self.known_kind(page.account(), state);
        known.or_else(|| Kind::of_host(page.host())) == Some(Kind::BitbucketServer)
    }

    /// Where the server of Bitbucket Data Center of this host is, that its
    /// key does not say: under the folder its account has, or that of a
    /// project opened by its address.
    fn bitbucket_server(&self, key: &str, state: &State) -> Option<forge::Address> {
        if let Some(account) = self.account(key, state) {
            let ours = account.kind == forge::Kind::BitbucketServer;
            return ours.then_some(account.address);
        }
        let mut known = self.places.iter().map(|place| &place.known.address);
        let project = known.find(|a| a.account() == key)?;
        if project.kind() != Kind::BitbucketServer {
            return None;
        }
        // `projects/KEY/repos/app` comes after the server, or `users/…`.
        let page = project.page()?;
        let server = forge::Address::parse(page.rsplitn(5, '/').nth(4)?).ok()?;
        (server.account() == key).then_some(server)
    }

    /// Whether the server of this page is an Azure DevOps Server, that tells
    /// nothing to a stranger: no other software has such a page, or the
    /// person said it before.
    fn is_azure(&self, page: &forge::Address, state: &State) -> bool {
        // Only there is a token for a part of the server: its keys tell.
        let here = format!("{}/", page.origin());
        let known = self.places.iter().map(|place| &place.known.address);
        let mut known = known.filter(|a| a.kind() == Kind::Azure);
        page.web().contains("/_git/")
            || self.keys(state).iter().any(|key| key.starts_with(&here))
            || known.any(|a| a.account().starts_with(&here))
    }

    /// The collection of an account VYRON has, that this address is in: a
    /// project of it, given for a collection. Its token serves.
    fn collection_of(&self, address: &forge::Address, state: &State) -> Option<forge::Address> {
        let kept = state.git_accounts.keys();
        let above = |key: &&String| address.account().starts_with(&format!("{key}/"));
        let keys = kept.chain(self.accounts.visiting.keys()).filter(above);
        let key = keys.max_by_key(|key| key.len())?;
        let account = self.account(key, state)?;
        (account.kind == forge::Kind::Azure).then_some(account.address)
    }

    /// The keys of all that VYRON has a token of, or still has to erase one
    /// of.
    fn keys<'a>(&'a self, state: &'a State) -> BTreeSet<&'a String> {
        state
            .git_accounts
            .keys()
            .chain(self.accounts.visiting.keys())
            .chain(state.git_tokens.keys())
            .chain(self.tokens.keys())
            .chain(&state.git_to_forget)
            .collect()
    }

    /// The hosts VYRON has a token of, or still has to erase one of.
    pub(crate) fn sites(&self, state: &State) -> Vec<Site> {
        let site = |key: &String| {
            let account = self.account(key, state);
            let whole = forge::Address::of_account(key);
            // One kept before the accounts of a site were told apart is
            // shown, and serves no more.
            let is_whole = whole.is_some();
            let address = whole.or_else(|| forge::Address::parse(key).ok());
            let known = self.known_kind(key, state);
            let named = address.as_ref().and_then(told_by_key);
            let kind = named.or_else(|| forge_kind(known?));
            let at = account.as_ref().map(|a| a.address.clone());
            let at = at.or_else(|| self.bitbucket_server(key, state)).or(address);
            Site {
                lists: account.is_some() || is_whole,
                kept: super::kept_token(key, state).is_some(),
                used: account.is_some() || self.known_token(key, state).is_some(),
                writing: self.vault.concerns(key),
                left: state.git_to_forget.contains(key),
                page: at.zip(kind).map(|(at, kind)| forge::tokens_page(kind, &at)),
                key: key.clone(),
                account,
            }
        };
        self.keys(state).into_iter().map(site).collect()
    }
}

impl Workbench {
    // ── Which screen ────────────────────────────────────────────────────

    /// The window opens: on the projects when an account is there, else on
    /// the address. What was under way stays.
    pub(super) fn online_first_screen(&mut self) {
        let opening = &self.online.opening;
        if opening.remote.is_some() || opening.working() {
            return;
        }
        match self.online_account_shown() {
            Some(key) => self.online_projects(&key),
            None => self.online.accounts.show(Screen::Address),
        }
    }

    /// The account shown last, or the first one.
    fn online_account_shown(&self) -> Option<String> {
        let accounts = self.online.listed(&self.state);
        let here = |key: &&String| accounts.iter().any(|a| a.key == **key);
        let last = self.online.accounts.list.key.as_ref().filter(here);
        let last = last.or_else(|| self.state.git_last.as_ref().filter(here));
        last.cloned()
            .or_else(|| accounts.first().map(|a| a.key.clone()))
    }

    /// Goes to the projects: those of an account, or first the site to
    /// connect.
    pub(crate) fn online_choose_from(&mut self) {
        match self.online_account_shown() {
            Some(key) => self.online_projects(&key),
            None => self.online_other_site(),
        }
    }

    /// Asks for another site.
    pub(crate) fn online_other_site(&mut self) {
        let accounts = &mut self.online.accounts;
        accounts.show(Screen::Site);
        accounts.site.clear();
        accounts.place = None;
    }

    /// Leaves the software of a server, for the site.
    pub(crate) fn online_site_back(&mut self) {
        let accounts = &mut self.online.accounts;
        accounts.show(Screen::Site);
        accounts.no_place();
    }

    /// Goes to the address of a project; what was typed for a site serves
    /// when it is one.
    pub(crate) fn online_by_address(&mut self) {
        let accounts = &mut self.online.accounts;
        let typed = std::mem::take(&mut accounts.site);
        accounts.show(Screen::Address);
        let opening = &mut self.online.opening;
        opening.changed();
        opening.focus = true;
        if Address::parse(&typed).is_ok() {
            opening.address = typed;
        }
    }

    /// Asks for the token of an account of this server.
    fn online_ask_token(&mut self, place: Place, trouble: Option<Trouble>) {
        let accounts = &mut self.online.accounts;
        accounts.show(Screen::Token);
        accounts.lacks = matches!(
            trouble,
            Some(Trouble::Forge {
                fault: forge::Fault::MissingRight { .. },
                ..
            })
        );
        accounts.trouble = trouble.filter(|_| !accounts.lacks);
        accounts.place = Some(place);
    }

    /// Asks for another token for the account shown.
    pub(crate) fn online_another_token(&mut self) {
        let key = self.online.accounts.list.key.clone();
        let account = key.and_then(|key| self.online.account(&key, &self.state));
        if let Some(account) = account {
            // It stays there: one can come back without another token.
            let trouble = self.online.accounts.list.trouble.clone();
            self.online_ask_token(account.place(), trouble);
        }
    }

    /// Leaves the screen of the token. The list is not read again: when its
    /// token was refused, it would lead here again.
    pub(crate) fn online_token_back(&mut self) {
        let place = self.online.accounts.place.take();
        let key = place.map(|place| place.address.account().to_owned());
        let listed = self.online.listed(&self.state);
        let here = |key: &String| listed.iter().any(|a| a.key == *key);
        let list = &self.online.accounts.list;
        let screen = if key.is_none() || key != list.key {
            Screen::Site
        } else if list.is_read() && key.as_ref().is_some_and(here) {
            Screen::Projects
        } else if self.online.sites(&self.state).is_empty() {
            Screen::Site
        } else {
            // From there one sees another account, or forgets this one.
            Screen::Accounts
        };
        self.online.accounts.show(screen);
    }

    // ── The site ────────────────────────────────────────────────────────

    /// Finds the server at the address typed.
    pub(crate) fn online_site(&mut self) {
        let accounts = &mut self.online.accounts;
        accounts.stop();
        accounts.trouble = None;
        accounts.place = None;
        let address = match forge::Address::parse(&accounts.site) {
            Ok(address) => address,
            Err(fault) => {
                // What is missing is typed after what is there.
                accounts.focus = fault == forge::Fault::NoOrganization;
                accounts.trouble = Some(Trouble::Forge {
                    fault,
                    host: String::new(),
                    kind: None,
                });
                return;
            }
        };
        if let Some(kind) = forge::Kind::known(&address) {
            self.online_placed(address, kind);
            return;
        }
        if self.online.is_azure(&address, &self.state) {
            self.online_unknown(address);
            self.online.accounts.choose(Some(forge::Kind::Azure));
            return;
        }
        let page = address.clone();
        let look = move |_: &Worker<()>| forge::locate(&page);
        self.online.accounts.looking = Some(Looking {
            typed: address,
            known: false,
            task: Task::spawn("vyron-online-site", &self.repaint, look),
        });
    }

    /// Goes to the site of this name, one click away.
    pub(crate) fn online_take_site(&mut self, site: &str) {
        self.online.accounts.site = match forge::Address::parse(site) {
            // Its organization is to be written after it.
            Err(forge::Fault::NoOrganization) => format!("https://{site}/"),
            _ => site.to_owned(),
        };
        self.online_site();
    }

    /// The server at this address does not tell its software: the person
    /// does.
    fn online_unknown(&mut self, page: forge::Address) {
        let accounts = &mut self.online.accounts;
        accounts.show(Screen::Kind);
        accounts.chosen = None;
        // A folder of the server, or a project of it: nothing tells.
        accounts.server = asked_at(&page, None);
        accounts.place = Some(Place {
            address: page,
            kind: None,
        });
    }

    /// The server is known. The person chooses whether the token VYRON has
    /// for it serves, or another one.
    fn online_placed(&mut self, address: forge::Address, kind: forge::Kind) {
        let known = self.online.known_token(address.account(), &self.state);
        let place = Place {
            address,
            kind: Some(kind),
        };
        if known.is_some() {
            let accounts = &mut self.online.accounts;
            accounts.show(Screen::Site);
            accounts.place = Some(place);
        } else {
            self.online_ask_token(place, None);
        }
    }

    /// Tries the token VYRON has, when the server was found and has one.
    fn online_try_known(&mut self) {
        let accounts = &self.online.accounts;
        if accounts.place.is_some() && accounts.screen == Screen::Site {
            self.online_connect(true);
        }
    }

    /// Goes on with the token VYRON has for the server found.
    pub(crate) fn online_use_token(&mut self) {
        let Some(place) = &self.online.accounts.place else {
            return;
        };
        let key = place.address.account().to_owned();
        let account = self.online.account(&key, &self.state);
        if account.is_some_and(|a| a.address == place.address && Some(a.kind) == place.kind) {
            self.online_projects(&key);
        } else {
            self.online_connect(true);
        }
    }

    /// Goes on with another token than the one VYRON has.
    pub(crate) fn online_give_another(&mut self) {
        if let Some(place) = self.online.accounts.place.clone() {
            self.online_ask_token(place, None);
        }
    }

    /// Goes on with the software the person chose.
    pub(crate) fn online_kind(&mut self) {
        let accounts = &mut self.online.accounts;
        let (Some(Some(kind)), Some(place)) = (accounts.chosen, &accounts.place) else {
            return;
        };
        let mut address = place.address.clone();
        if let Some(server) = &accounts.server {
            address = match forge::Address::parse(server) {
                Ok(typed) if typed.origin() == address.origin() => typed,
                Ok(_) => {
                    // Another server: it may tell what it is.
                    accounts.site.clone_from(server);
                    accounts.show(Screen::Site);
                    self.online_site();
                    return;
                }
                Err(fault) => {
                    accounts.trouble = Some(Trouble::Forge {
                        fault,
                        host: String::new(),
                        kind: None,
                    });
                    return;
                }
            };
        }
        let address = match kind {
            // What a browser shows is a page of it, as in the first field.
            forge::Kind::BitbucketServer => address.bitbucket_server(),
            _ => seen_as(address, kind),
        };
        let known = self.online.collection_of(&address, &self.state);
        self.online_placed(known.unwrap_or(address), kind);
    }

    /// Goes to the server a site sends to. The token is typed again: none
    /// goes by itself to a second server.
    pub(crate) fn online_moved(&mut self, to: String) {
        let accounts = &mut self.online.accounts;
        accounts.show(Screen::Site);
        accounts.place = None;
        accounts.site = to;
    }

    // ── Connecting ──────────────────────────────────────────────────────

    /// Connects an account, with the token typed or with the one `known`.
    pub(crate) fn online_connect(&mut self, known: bool) {
        let accounts = &mut self.online.accounts;
        let Some(place) = accounts.place.clone() else {
            return;
        };
        let key = place.address.account().to_owned();
        let waits = accounts.wait_left(&key, self.now).is_some();
        let Some(kind) = place
            .kind
            .filter(|_| accounts.connecting.is_none() && !waits)
        else {
            return;
        };
        accounts.trouble = None;
        accounts.lacks = false;
        let way = if known {
            self.online.known_token(&key, &self.state)
        } else if forge::Token::new(&accounts.token).is_ok() {
            Some(Way::Typed {
                pass: Pass {
                    user: String::new(),
                    text: accounts.token.trim().into(),
                },
                keep: !accounts.forget,
            })
        } else {
            // It never leaves.
            accounts.trouble = Some(Trouble::BadToken);
            accounts.token.clear();
            accounts.focus = true;
            return;
        };
        let Some(way) = way else {
            self.online_ask_token(place, Some(Trouble::Forgotten));
            return;
        };
        let turn = self.online_turn();
        let keys = self.config.keys.clone();
        let at = place.clone();
        let work = move |w: &Worker<Doing>| connect(way, &at, kind, &keys, w);
        self.online.accounts.connecting = Some(Connecting {
            place,
            known,
            turn,
            doing: Doing::Server,
            task: Task::spawn("vyron-online-connect", &self.repaint, work),
        });
    }

    /// The account of this host is that one: in the state when its token is
    /// kept, else for this session.
    pub(super) fn online_know(&mut self, key: &str, account: Option<GitAccount>) {
        let Some(account) = account else {
            return;
        };
        let kept = super::kept_token(key, &self.state).is_some();
        let known = |s: &mut State| {
            s.git_accounts.insert(key.to_owned(), account.clone());
        };
        let there = self.state.git_accounts.get(key);
        if there.is_some_and(|there| there.is_same(&account))
            || (kept && self.online_change_git(known))
        {
            self.online.accounts.kept(key);
        } else {
            self.online.accounts.visits(key, account);
        }
    }

    // ── The list ────────────────────────────────────────────────────────

    /// Shows the projects of an account, read again when they are old.
    pub(crate) fn online_projects(&mut self, key: &str) {
        let Some(account) = self.online.account(key, &self.state) else {
            // A token given for a project: its server may list too.
            let server = self.online.bitbucket_server(key, &self.state);
            let accounts = &mut self.online.accounts;
            accounts.show(Screen::Site);
            accounts.site = server.map_or_else(|| key.to_owned(), |server| server.web());
            let address = forge::Address::of_account(key);
            match address.map(|address| (told_by_key(&address), address)) {
                // The key says more than an address one types.
                Some((Some(kind), address)) => self.online_placed(address, kind),
                _ => self.online_site(),
            }
            match &mut self.online.accounts.looking {
                Some(looking) => looking.known = true,
                None => self.online_try_known(),
            }
            return;
        };
        if self.online.known_token(key, &self.state).is_none() {
            self.online_ask_token(account.place(), None);
            return;
        }
        self.online.opening.trouble = None;
        let accounts = &mut self.online.accounts;
        accounts.show(Screen::Projects);
        if accounts.list.key.as_deref() != Some(key) {
            accounts.list = Listing::of(key);
            // It was asked with the account, once.
            accounts.list.rights = accounts.checked.get(key).cloned().flatten();
        }
        let read_at = accounts.list.read_at;
        self.online_shown_last(key);
        if read_at.is_none_or(|at| self.now - at > FRESH) {
            self.online_read_again();
        }
    }

    /// The window opens on this account the next time.
    fn online_shown_last(&mut self, key: &str) {
        let last = Some(key.to_owned());
        if self.state.git_accounts.contains_key(key) && self.state.git_last != last {
            // Not worth a message when it cannot be written.
            self.online_change_git(|s| s.git_last.clone_from(&last));
        }
    }

    /// Reads the list again from its start.
    pub(crate) fn online_read_again(&mut self) {
        let list = &mut self.online.accounts.list;
        list.found = None;
        list.searched.clear();
        list.version += 1;
        self.online_read(Wanted {
            find: String::new(),
            after: None,
        });
    }

    /// Reads what follows: the next part of the list, or of the search.
    pub(crate) fn online_more(&mut self) {
        let list = &self.online.accounts.list;
        let after = match list.more() {
            Some(More::List) => list.all.next,
            Some(More::Search) => match list.answer() {
                Some(found) => found.next,
                None => {
                    self.online_search();
                    return;
                }
            },
            None => return,
        };
        let find = list.words().to_owned();
        self.online_read(Wanted { find, after });
    }

    /// Searches the server for the words typed.
    pub(crate) fn online_search(&mut self) {
        let list = &mut self.online.accounts.list;
        let find = list.words().to_owned();
        if find.is_empty() {
            return;
        }
        list.searched.clone_from(&find);
        self.online_read(Wanted { find, after: None });
    }

    /// Reads a part of the list, one at a time: the one being read stops,
    /// and the last asked comes next.
    fn online_read(&mut self, wanted: Wanted) {
        // What went wrong with a project was before this.
        self.online.opening.trouble = None;
        let accounts = &mut self.online.accounts;
        let list = &mut accounts.list;
        if let Some(job) = &list.job {
            job.task.stop();
            list.wanted = Some(wanted);
            return;
        }
        let Some(key) = list.key.clone() else {
            return;
        };
        let Some(account) = self.online.account(&key, &self.state) else {
            return;
        };
        let accounts = &mut self.online.accounts;
        if let Some(left) = accounts.wait_left(&key, self.now) {
            // The server is not asked before it said.
            let wait = Duration::from_secs_f64(left);
            let fault = forge::Fault::TooMany { wait };
            accounts.list.trouble = Some(said_by(&account.address, account.kind, fault));
            accounts.list.failed = Some(wanted);
            return;
        }
        accounts.list.trouble = None;
        accounts.list.failed = None;
        let check = !accounts.checked.contains_key(&key);
        let known = accounts.list.forge.clone();
        let Some(way) = self.online.known_token(&key, &self.state) else {
            self.online_ask_token(account.place(), Some(Trouble::Forgotten));
            return;
        };
        let turn = self.online_turn();
        let keys = self.config.keys.clone();
        let doing = if known.is_none() && matches!(way, Way::Kept(_)) {
            Doing::Keychain
        } else {
            Doing::Server
        };
        let part = wanted.clone();
        let read = move |w: &Worker<Doing>| {
            let mut listed = Listed {
                read: None,
                forge: known,
                who: None,
                page: Err(Trouble::Lost),
            };
            listed.page = list_part(&mut listed, way, &account, check, &part, &keys, w);
            listed
        };
        self.online.accounts.list.job = Some(Reading {
            wanted,
            turn,
            since: self.now,
            doing,
            task: Task::spawn("vyron-online-projects", &self.repaint, read),
        });
    }

    /// Reads again the part that could not be.
    pub(crate) fn online_try_again(&mut self) {
        match self.online.accounts.list.failed.take() {
            Some(wanted) => self.online_read(wanted),
            None => self.online_read_again(),
        }
    }

    /// Asks for the branches of the project of a row.
    pub(crate) fn online_choose(&mut self, row: usize) {
        let accounts = &mut self.online.accounts;
        let Some(key) = accounts.list.key.clone() else {
            return;
        };
        let Some(project) = accounts.list.project(row).cloned() else {
            return;
        };
        accounts.list.selected = row;
        accounts.list.trouble = None;
        self.online.opening.trouble = None;
        let Some(account) = self.online.account(&key, &self.state) else {
            return;
        };
        let accounts = &mut self.online.accounts;
        if project.files == forge::Files::Empty {
            accounts.list.trouble = Some(Trouble::Fault(Fault::Empty));
            return;
        }
        let Some(address) = git_address(&account.address, account.kind, &project) else {
            accounts.list.trouble = Some(Trouble::Address);
            return;
        };
        let waits = accounts.wait_left(&key, self.now).is_some();
        let chosen = Chosen {
            path: project.path,
            archived: project.archived,
            files: project.files,
            needs: needs(account.kind),
            forge: accounts.list.forge.clone().filter(|_| !waits),
            host: account.site(),
            kind: account.kind,
        };
        let Some(way) = self.online.known_token(&key, &self.state) else {
            self.online_ask_token(account.place(), Some(Trouble::Forgotten));
            return;
        };
        self.online_ask(address, way, Some(chosen));
    }

    // ── What the tasks give ─────────────────────────────────────────────

    /// Takes what the tasks found, and searches after a pause.
    pub(super) fn online_accounts_poll(&mut self) {
        self.online_site_poll();
        self.online_connect_poll();
        self.online_list_poll();
        self.online_list_there();
        if !self.online.search_waits() {
            return;
        }
        let left = self.online.accounts.list.typed_at + PAUSE - self.now;
        if left <= 0.0 {
            self.online_search();
        } else if let Some(ctx) = self.repaint.get() {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        }
    }

    /// The projects shown are those of an account that is still there, and
    /// they are read.
    fn online_list_there(&mut self) {
        let opening = &self.online.opening;
        let shown = opening.open && opening.remote.is_none() && !opening.working();
        if !shown || self.online.accounts.screen != Screen::Projects {
            return;
        }
        let key = self.online.accounts.list.key.as_ref();
        let accounts = self.online.listed(&self.state);
        if !accounts.iter().any(|a| Some(&a.key) == key) {
            // Another window forgot it.
            self.online.accounts.show(Screen::Accounts);
        } else if self.online.list_waits() {
            self.online_read_again();
        }
    }

    fn online_site_poll(&mut self) {
        let accounts = &mut self.online.accounts;
        let Some(ended) = accounts.looking.as_mut().and_then(|l| l.task.poll()) else {
            return;
        };
        let Some(Looking { typed, known, .. }) = accounts.looking.take() else {
            return;
        };
        match ended {
            Ended::Done(Ok(Some((address, kind)))) => {
                self.online_placed(address, kind);
                if known {
                    self.online_try_known();
                }
            }
            Ended::Done(Ok(None)) => {
                let told = self.online.is_bitbucket_server(&typed, &self.state);
                // Its folder is known, and maybe only its name was typed.
                let bare = told && !typed.bitbucket_server().has_folder();
                let server = self.online.bitbucket_server(typed.account(), &self.state);
                self.online_unknown(server.filter(|_| bare).unwrap_or(typed));
                if told {
                    // It is chosen: there is only to go on.
                    let kind = forge::Kind::BitbucketServer;
                    self.online.accounts.choose(Some(kind));
                }
            }
            Ended::Done(Err(fault)) => {
                accounts.trouble = Some(Trouble::Forge {
                    fault,
                    host: name(&typed),
                    kind: None,
                });
            }
            Ended::Lost => accounts.trouble = Some(Trouble::Lost),
        }
    }

    fn online_connect_poll(&mut self) {
        let now = self.now;
        let accounts = &mut self.online.accounts;
        let Some(connecting) = &mut accounts.connecting else {
            return;
        };
        if let Some(doing) = connecting.task.items().pop() {
            connecting.doing = doing;
        }
        let Some(ended) = connecting.task.poll() else {
            return;
        };
        let Some(Connecting {
            place, known, turn, ..
        }) = accounts.connecting.take()
        else {
            return;
        };
        let key = place.address.account().to_owned();
        let tried = match ended {
            Ended::Done(tried) => tried,
            Ended::Lost => Tried {
                read: None,
                found: Err(Trouble::Lost),
            },
        };
        let found = match tried.found {
            Ok(found) => found,
            Err(trouble) => {
                accounts.note(&key, &trouble, now);
                self.online_read_kept(&key, turn, tried.read);
                self.online_not_connected(place, known, turn, trouble);
                return;
            }
        };
        let Some(kind) = place.kind else {
            return;
        };
        let address = found.address;
        let key = address.account().to_owned();
        let took = self.online_accept(Accepted {
            key: key.clone(),
            turn,
            used: found.used,
            account: Some(written(&address, kind, &found.account)),
        });
        if !took {
            // Another order was given since.
            return;
        }
        let accounts = &mut self.online.accounts;
        accounts.show(Screen::Projects);
        accounts.forget = false;
        accounts.place = None;
        accounts.site.clear();
        accounts.checked.insert(key.clone(), found.rights.clone());
        // What was said of the token before is over.
        self.online.opening.trouble = None;
        let mut list = Listing::of(&key);
        list.forge = Some(found.forge);
        list.rights = found.rights;
        accounts.list = list;
        let first = Wanted {
            find: String::new(),
            after: None,
        };
        let page = found.first.map_err(|fault| said_by(&address, kind, fault));
        if let Some(account) = self.online.account(&key, &self.state) {
            self.online_take_page(&account, first, page);
        }
        self.online_shown_last(&key);
        if let Some(ctx) = self.repaint.get() {
            TokenField::Account.empty(ctx);
        }
    }

    /// The token read from the keychain is held: it is not asked again,
    /// whatever the server said.
    fn online_read_kept(&mut self, key: &str, turn: u64, read: Option<Pass>) {
        if let Some(pass) = read {
            self.online_accept(Accepted {
                key: key.to_owned(),
                turn,
                used: Used::Read(pass),
                account: None,
            });
        }
    }

    /// An account could not be connected: nothing was kept, and a token
    /// known before stays.
    fn online_not_connected(&mut self, place: Place, known: bool, turn: u64, trouble: Trouble) {
        if trouble == Trouble::Forgotten {
            self.online_token_gone(place.address.account(), turn);
        }
        if known && trouble.is_sign_in() && trouble != Trouble::Locked {
            self.online_ask_token(place, Some(trouble));
            return;
        }
        let accounts = &mut self.online.accounts;
        if matches!(
            trouble,
            Trouble::Forge {
                fault: forge::Fault::BadToken,
                ..
            }
        ) {
            // The next one is pasted in an empty field.
            accounts.token.clear();
            accounts.focus = true;
        }
        accounts.trouble = Some(trouble);
    }

    fn online_list_poll(&mut self) {
        let now = self.now;
        let list = &mut self.online.accounts.list;
        let Some(job) = &mut list.job else {
            return;
        };
        if let Some(doing) = job.task.items().pop() {
            job.doing = doing;
        }
        let Some(ended) = job.task.poll() else {
            return;
        };
        let (Some(job), Some(key)) = (list.job.take(), list.key.clone()) else {
            return;
        };
        let next = list.wanted.take();
        let Ended::Done(listed) = ended else {
            list.trouble = Some(Trouble::Lost);
            return;
        };
        if self.online_is_old(&key, job.turn) {
            return;
        }
        self.online_read_kept(&key, job.turn, listed.read);
        let accounts = &mut self.online.accounts;
        if let Some(forge) = listed.forge {
            accounts.list.forge = Some(forge);
        }
        if let Some((who, rights)) = listed.who {
            accounts.checked.insert(key.clone(), rights.clone());
            accounts.list.rights = rights;
            // The token can be that of another account since.
            if let Some(account) = self.online.account(&key, &self.state) {
                let account = written(&account.address, account.kind, &who);
                self.online_know(&key, Some(account));
            }
        }
        let Some(account) = self.online.account(&key, &self.state) else {
            return;
        };
        if matches!(listed.page, Err(Trouble::Forgotten)) {
            self.online_token_gone(&key, job.turn);
        }
        // Words that are not looked for any more.
        let stale = next.is_some() && !job.wanted.find.is_empty();
        if !stale {
            self.online_take_page(&account, job.wanted, listed.page);
        } else if let Err(trouble) = &listed.page {
            let accounts = &mut self.online.accounts;
            accounts.note(&key, trouble, now);
        }
        // A refusal of the token led to another screen.
        if let Some(next) = next
            && self.online.accounts.screen == Screen::Projects
        {
            self.online_read(next);
        }
    }

    /// Puts a part of the list with the others, or says what went wrong.
    fn online_take_page(
        &mut self,
        account: &Account,
        wanted: Wanted,
        page: Result<forge::Page, Trouble>,
    ) {
        let now = self.now;
        let accounts = &mut self.online.accounts;
        let (trouble, failed) = match page {
            Ok(mut page) => {
                // A search found something, then the server refused the rest.
                let Some(fault) = page.stopped.take() else {
                    accounts.list.take(wanted, page, now);
                    return;
                };
                let rest = Wanted {
                    find: wanted.find.clone(),
                    after: page.next,
                };
                accounts.list.take(wanted, page, now);
                (said_by(&account.address, account.kind, fault), rest)
            }
            Err(trouble) => (trouble, wanted),
        };
        accounts.note(&account.key, &trouble, now);
        let other = matches!(
            trouble,
            Trouble::Forgotten
                | Trouble::NoKeychain
                | Trouble::BadToken
                | Trouble::Forge {
                    fault: forge::Fault::MissingRight { .. },
                    ..
                }
        );
        // Also under the list, for the one who comes back to it.
        accounts.list.trouble = Some(trouble.clone());
        accounts.list.failed = Some(failed);
        if other && accounts.screen == Screen::Projects {
            // Only another token helps.
            self.online_ask_token(account.place(), Some(trouble));
        }
    }
}

/// Reads a part of the list, for a task: whose token it is first, when it is
/// not known.
fn list_part(
    listed: &mut Listed,
    way: Way,
    account: &Account,
    check: bool,
    part: &Wanted,
    keys: &Keys,
    w: &Worker<Doing>,
) -> Result<forge::Page, Trouble> {
    let said = |fault| said_by(&account.address, account.kind, fault);
    let forge = match &listed.forge {
        Some(forge) => forge.clone(),
        None => {
            let (pass, used) = way.pass(&account.key, keys)?;
            if let Used::Read(pass) = used {
                listed.read = Some(pass);
            }
            w.send(Doing::Server);
            let pass = pass.ok_or(Trouble::Forgotten)?;
            signed_in(&account.address, account.kind, &pass)?
        }
    };
    if check {
        let who = forge.who().map_err(said)?;
        listed.who = Some((who, forge.rights().ok()));
    }
    listed.forge = Some(forge.clone());
    let page = forge.projects(&part.find, part.after, &|| !w.stopped());
    page.map_err(said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// The projects of these paths, as the list of a server on this computer
    /// gives them, and then said to be on `site`.
    fn projects(site: &forge::Address, paths: &[&str]) -> Vec<forge::Project> {
        let entry = |path: &&str| {
            format!(r#"{{"path_with_namespace":"{path}","visibility":"public","archived":false}}"#)
        };
        let entries: Vec<String> = paths.iter().map(entry).collect();
        let body = format!("[{}]", entries.join(","));
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let here = format!("http://{}", door.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut line, _) = door.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && line.read(&mut byte).unwrap() == 1 {
                head.push(byte[0]);
            }
            let length = body.len();
            write!(
                line,
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            )
            .unwrap();
        });
        let here = forge::Address::parse(&here).unwrap();
        let token = forge::Token::new(&"made-up-".repeat(3)).unwrap();
        let forge = forge::connect(forge::Kind::GitLab, &here, &token).unwrap();
        let mut found = forge.projects("", None, &|| true).unwrap().projects;
        server.join().unwrap();
        for project in &mut found {
            project.web = format!("{}/{}", site.web(), project.path);
            project.clone = format!("{}.git", project.web);
        }
        found
    }

    fn project(site: &forge::Address, path: &str) -> forge::Project {
        projects(site, &[path]).remove(0)
    }

    #[test]
    fn the_address_for_git_is_that_of_the_server() {
        use forge::Kind as K;
        for (site, kind, path) in [
            ("github.com", K::GitHub, "nora/app"),
            ("https://nora.ghe.com/org/app", K::GitHub, "nora/app"),
            ("https://git.example.com:8443", K::GitHub, "nora/app"),
            ("gitlab.com", K::GitLab, "team/group/inside/app"),
            ("https://example.com/gitlab", K::GitLab, "team/group/app"),
            ("https://[::1]:3000", K::Gitea, "nora/app"),
            // A name that makes one think of another software.
            ("https://gitea.example.com/tools", K::Gitea, "nora/app"),
            ("https://github.example.com", K::Gitea, "nora/app"),
            ("bitbucket.org", K::Bitbucket, "nora/app"),
            (
                "https://bitbucket.example.com:7990",
                K::BitbucketServer,
                "WEB/app",
            ),
            // A folder with a space and an accent.
            (
                "https://example.com/%C3%A9quipe%20web",
                K::GitLab,
                "nora/app",
            ),
        ] {
            let site = forge::Address::parse(site).unwrap();
            let project = project(&site, path);
            let address = git_address(&site, kind, &project).expect(path);
            assert_eq!(address.url(), project.clone);
            assert_eq!(address.account(), site.account());
            assert!(address.url().starts_with(site.origin()));
            assert_eq!(forge_kind(address.kind()), Some(kind));
        }
        // GitHub has no folder: Git would be sent elsewhere.
        let site = forge::Address::parse("https://example.com/github").unwrap();
        assert!(git_address(&site, K::GitHub, &project(&site, "nora/app")).is_none());
        // Nor does a project lead to another server.
        let mut other = project(&site, "nora/app");
        other.clone = "https://other.example.com/nora/app.git".to_owned();
        assert!(git_address(&site, K::Gitea, &other).is_none());
    }

    #[test]
    fn a_project_of_a_server_of_bitbucket_is_under_its_folder() {
        let server = "https://git.example.com/bitbucket";
        let site = forge::Address::parse(server).unwrap();
        let mut project = project(&site, "WEB/app");
        let mut at = |clone: String| {
            project.clone = clone;
            git_address(&site, forge::Kind::BitbucketServer, &project)
        };
        // One of a team, and one of a person.
        for path in ["scm/WEB/app.git", "scm/~nora/app.git"] {
            let clone = format!("{server}/{path}");
            let address = at(clone.clone()).expect(path);
            assert_eq!(address.url(), clone);
            assert_eq!(address.kind(), Kind::BitbucketServer);
            // Git and the list have the same token.
            assert_eq!(address.account(), site.account());
        }
        let hers = at(format!("{server}/scm/~nora/app.git")).unwrap();
        assert_eq!(hers.page(), Some(format!("{server}/users/nora/repos/app")));
        for wrong in [
            "https://other.example.com/bitbucket/scm/WEB/app.git",
            "https://git.example.com:7990/bitbucket/scm/WEB/app.git",
            "http://git.example.com/bitbucket/scm/WEB/app.git",
        ] {
            assert!(at(wrong.to_owned()).is_none(), "{wrong}");
        }
    }

    #[test]
    fn the_address_asked_for_is_that_of_the_server_and_not_of_a_page() {
        use forge::Kind as K;
        let asked = |page: &str, kind| {
            let page = forge::Address::parse(page).unwrap();
            asked_at(&page, kind)
        };
        let server = "https://git.example.com/bitbucket";
        for page in [
            "",
            "/projects/WEB/repos/app",
            "/users/nora/repos/app",
            "/scm/WEB/app.git",
        ] {
            let of_bitbucket = asked(&format!("{server}{page}"), Some(K::BitbucketServer));
            assert_eq!(of_bitbucket.as_deref(), Some(server), "{page}");
        }
        // Without a folder it is asked too: there may be one to add.
        let origin = "https://git.example.com";
        let alone = asked(origin, Some(K::BitbucketServer));
        assert_eq!(alone.as_deref(), Some(origin));
        assert_eq!(asked(origin, Some(K::GitLab)), None);
        assert_eq!(asked(origin, None), None);
    }

    #[test]
    fn an_account_whose_address_is_not_its_key_is_not_used() {
        let written = |kind: &str, web: &str| GitAccount {
            kind: kind.to_owned(),
            web: web.to_owned(),
            login: "nora".to_owned(),
            ..GitAccount::default()
        };
        let key = "https://git.example.com";
        let read = |kind: &str, web: &str| Account::read(key, &written(kind, web));
        assert!(read("gitlab", "https://git.example.com").is_some());
        assert!(read("gitlab", "https://git.example.com/gitlab").is_some());
        // A file changed by hand sends the token nowhere.
        for web in [
            "https://other.example.com",
            "https://git.example.com:8443",
            "https://git.example.com@other.example.com",
            "http://git.example.com",
            "",
        ] {
            assert!(read("gitlab", web).is_none(), "{web}");
        }
        assert!(read("of tomorrow", "https://git.example.com").is_none());
    }

    #[test]
    fn an_organization_of_azure_is_an_account_of_its_own() {
        let nora = "https://dev.azure.com/nora";
        let read = |key: &str, web: &str| {
            let account = GitAccount {
                kind: "gitlab".to_owned(),
                web: web.to_owned(),
                login: "nora".to_owned(),
                ..GitAccount::default()
            };
            Account::read(key, &account)
        };
        for web in [nora, "https://nora.visualstudio.com"] {
            let account = read(nora, web).unwrap();
            assert_eq!(account.site(), "dev.azure.com/nora");
        }
        // Neither for another one, nor under the keys of before.
        assert!(read(nora, "https://dev.azure.com/other").is_none());
        for key in ["https://dev.azure.com", "https://nora.visualstudio.com"] {
            assert!(read(key, nora).is_none(), "{key}");
            assert!(read(key, key).is_none(), "{key}");
        }
        // Nor does a project lead to another one, or to another server.
        let site = forge::Address::parse(nora).unwrap();
        let mut project = project(&site, "Web/app");
        assert!(git_address(&site, forge::Kind::GitLab, &project).is_some());
        for clone in [
            "https://dev.azure.com/other/Web/app.git",
            "https://nora.visualstudio.com/Web/app.git",
        ] {
            project.clone = clone.to_owned();
            assert!(git_address(&site, forge::Kind::GitLab, &project).is_none());
        }
    }

    #[test]
    fn a_collection_of_a_server_is_an_account_of_its_own() {
        let written = |kind: &str, web: &str| GitAccount {
            kind: kind.to_owned(),
            web: web.to_owned(),
            login: "nora".to_owned(),
            ..GitAccount::default()
        };
        let web = "https://azure.example.com/tfs/Nora%20Petit";
        let key = web.to_lowercase();
        let account = Account::read(&key, &written("azure", web)).unwrap();
        assert_eq!(account.site(), "azure.example.com/tfs/Nora%20Petit");
        // Neither for another one, nor for the whole server.
        for other in [
            "https://azure.example.com/tfs/other",
            "https://azure.example.com",
        ] {
            assert!(Account::read(other, &written("azure", web)).is_none());
        }
        // Another software keeps the key of its server, whatever its folder.
        let server = "https://azure.example.com";
        assert!(Account::read(server, &written("gitlab", web)).is_some());
        assert!(Account::read(&key, &written("gitlab", web)).is_none());
        // Its projects are under it, and those of another are refused.
        let mut project = project(&account.address, "Web/app");
        let mut at = |clone: String| {
            project.clone = clone;
            git_address(&account.address, forge::Kind::Azure, &project)
        };
        let address = at(format!("{web}/Web/_git/app")).unwrap();
        assert_eq!(address.account(), key);
        for clone in [
            "https://azure.example.com/tfs/other/Web/_git/app",
            "https://azure.example.com/Web/_git/app",
        ] {
            assert!(at(clone.to_owned()).is_none(), "{clone}");
        }
    }

    #[test]
    fn a_project_of_azure_is_at_its_page() {
        let site = forge::Address::parse("https://dev.azure.com/nora").unwrap();
        let mut project = project(&site, "Web/app");
        let mut at = |clone: &str| {
            project.clone = clone.to_owned();
            git_address(&site, forge::Kind::Azure, &project)
        };
        let clone = "https://dev.azure.com/nora/%C3%89quipe%20web/_git/mon%20app";
        let address = at(clone).unwrap();
        assert_eq!((address.url(), address.kind()), (clone, Kind::Azure));
        assert_eq!(address.account(), site.account());
        for wrong in [
            "https://dev.azure.com/other/Web/_git/app",
            "https://nora.visualstudio.com/Web/_git/app",
            "https://dev.azure.com/nora/Web/app",
            // A name that ends so is not one Git can be given here.
            "https://dev.azure.com/nora/Web/_git/app.git",
        ] {
            assert!(at(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn a_project_that_moved_up_is_shown_once() {
        let site = forge::Address::parse("github.com").unwrap();
        let page = |paths: &[&str]| forge::Page {
            projects: projects(&site, paths),
            next: None,
            incomplete: false,
            stopped: None,
        };
        let all = |find: &str| Wanted {
            find: find.to_owned(),
            after: None,
        };
        let mut list = Listing::default();
        list.take(all(""), page(&["nora/app", "nora/app", "team/map"]), 1.0);
        assert_eq!(list.len(), 2);
        // What the server finds comes after, without what is here already.
        list.find = "map".to_owned();
        list.typed(2.0);
        assert_eq!(list.len(), 1);
        list.take(all("map"), page(&["nora/map", "team/map"]), 3.0);
        assert_eq!(list.len(), 2);
        assert_eq!(list.project(0).unwrap().path, "team/map");
        assert_eq!(list.project(1).unwrap().path, "nora/map");
        assert!(list.project(2).is_none());
    }
}
