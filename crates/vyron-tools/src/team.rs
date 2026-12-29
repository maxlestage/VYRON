//! Team: the server of the person's team, when it has one. Who is there, the
//! project they share, and its notes, put together as they are written.
//!
//! Nothing here is needed to work alone. A project is shared only once the
//! person says so, and the file they look at is told only if they want it.

mod files;
mod jobs;
mod notes;
mod page;
#[cfg(test)]
mod tests;

use files::Files;
use jobs::Jobs;
use notes::Notes;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};
use vyron_collaboration::client::{Account, Client, Place, Trouble};
use vyron_collaboration::live::{Heard, Live};
use vyron_collaboration::proof::DeviceKey;
pub use vyron_collaboration::remote::same_remote;
use vyron_collaboration::wire::{
    self, Access, Code, Event, Happened, Invitation, Me, Mine, Present, Refusal, Role, Tell,
    Workspace,
};
pub use vyron_collaboration::wire::{
    Asked, AsksTo, MOST_WORKS, Work, WorkChange, WorkKind, WorkState, WorkStep,
};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Task};
use vyron_panel::tool::Tool;
use vyron_platform_core::{DeviceId, PersonId, TeamId, WorkspaceId};
use vyron_settings::{Drawer, NotKept, Safe, TEAM, TeamPlace};

/// How often the file looked at is told, at most.
const TOLD: Duration = Duration::from_secs(1);

/// What the person types to join.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Coming {
    /// The address of the server.
    pub web: String,
    /// The invitation they were given.
    pub invitation: String,
    /// Their name.
    pub name: String,
    /// The name of this computer.
    pub device: String,
}

/// How the talk with the server is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Talk {
    /// It was not asked for yet, or is being opened.
    #[default]
    Opening,
    /// It is open.
    Open,
    /// It is cut, and tried again by itself.
    Cut,
    /// It is over, and is not tried again: why.
    Over(Trouble),
}

/// What the person answers from their console, to what goes on here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromAfar {
    /// They answer the question of this number, of this work.
    Answer {
        /// Which work.
        work: String,
        /// The number of the question.
        number: u64,
        /// What they say.
        yes: bool,
    },
    /// They stop this work.
    Stop {
        /// Which.
        work: String,
    },
}

/// Something the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Doing {
    Join(Coming),
    MakeTeam(String),
    Share { team: TeamId, name: String },
    Invite(TeamId, Role),
    InviteDevice,
    Console,
    SetRole(TeamId, PersonId, Role),
    TakeOut(TeamId, PersonId),
    ForgetDevice(DeviceId),
    Leave,
}

/// What came of it.
enum Done {
    Joined(Box<Account>),
    Shared(WorkspaceId),
    Invited(Invitation),
    Code(Code),
    Nothing,
}

/// What was read of the server.
struct Read {
    me: Me,
    teams: Vec<wire::Team>,
}

/// The Team window, and the talk that goes on behind it.
#[derive(Default)]
pub struct TeamState {
    /// Whether the window is open.
    pub open: bool,
    /// The place of the person on their server, when they joined one.
    pub place: Option<TeamPlace>,
    /// How the talk is.
    pub talk: Talk,
    /// What is typed to join.
    pub coming: Coming,
    /// The name of a team to make.
    pub team_name: String,
    /// The person, and what they reach.
    pub me: Option<Me>,
    /// Who is in their teams.
    pub teams: Vec<wire::Team>,
    /// Who is on the project now, all of them.
    pub present: Vec<Present>,
    /// The invitation just made.
    pub invitation: Option<Invitation>,
    /// The code of the console just asked for.
    pub code: Option<Code>,
    /// Why the last thing asked was not done.
    pub trouble: Option<String>,
    /// What is asked once more before it is done.
    question: Option<Doing>,
    /// The project the talk is about.
    project: Option<(PathBuf, WorkspaceId)>,
    notes: Notes,
    files: Files,
    jobs: Jobs,
    /// The invitation just made is for a worker.
    for_a_worker: bool,
    file: Option<PathBuf>,
    looked: bool,
    client: Option<Client>,
    live: Option<(Live, Receiver<Heard>)>,
    waking: Option<Task<Result<Client, Trouble>>>,
    reading: Option<Task<Result<Read, Trouble>>>,
    doing: Option<(Doing, Task<Result<Done, Trouble>>)>,
    told: Option<(Instant, Option<String>)>,
    /// What goes on here, as the server was told.
    works: Vec<Work>,
    /// What the person answered from their console, until it is done.
    afar: Vec<FromAfar>,
}

/// What a trouble is, for the person.
pub fn trouble_text(trouble: Trouble, host: &str, t: &'static Strings) -> String {
    match trouble {
        Trouble::Unreachable => fill(t.eq_unreachable, &[&host]),
        Trouble::NotOne => fill(t.eq_not_one, &[&host]),
        Trouble::BadAddress => t.eq_bad_address.to_owned(),
        Trouble::InClear => t.eq_in_clear.to_owned(),
        Trouble::Another => fill(t.eq_another, &[&host]),
        Trouble::Key => t.eq_no_key.to_owned(),
        Trouble::Refused(why) => match why {
            Refusal::Invitation => t.eq_bad_invitation.to_owned(),
            Refusal::Session => fill(t.eq_out, &[&host]),
            Refusal::Missing => t.eq_missing.to_owned(),
            Refusal::Forbidden => t.eq_forbidden.to_owned(),
            Refusal::Last => t.eq_last.to_owned(),
            Refusal::Busy => fill(t.eq_busy, &[&host]),
            Refusal::Full => fill(t.eq_full, &[&host]),
            Refusal::Unreadable => t.eq_unreadable.to_owned(),
            Refusal::Changed { .. } | Refusal::Broken | Refusal::Other => {
                fill(t.eq_broken, &[&host])
            }
        },
    }
}

/// The key of this computer on a server, from the keychain.
fn key(drawer: &Drawer, server: &str) -> Result<DeviceKey, Trouble> {
    match drawer.read(server) {
        Safe::Found(secret) => DeviceKey::read(&secret).map_err(|_| Trouble::Key),
        _ => Err(Trouble::Key),
    }
}

/// An address of Git without who opens it: that is all a server is given.
fn without_who(remote: &str) -> Option<String> {
    let Some((scheme, rest)) = remote.split_once("://") else {
        let there = |text: &String| !text.starts_with('/') && text.contains(':');
        // `C:\\shop` is a folder too.
        return Some(remote.to_owned()).filter(|text| there(text) && !text.contains('\\'));
    };
    if scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit('@').next().unwrap_or(host);
    Some(format!("{scheme}://{host}/{path}"))
}

impl TeamState {
    fn kept(host: &dyn Host) -> Option<PathBuf> {
        host.kept_file(TEAM)
    }

    /// Looks once, when VYRON starts, whether the person joined a server; then
    /// at each moment follows the project and the talk.
    fn follow(&mut self, host: &mut dyn Host) {
        if !std::mem::replace(&mut self.looked, true) {
            self.place = TeamState::kept(host).and_then(|path| TeamPlace::load(&path));
            self.wake(host);
        }
        self.take(host);
        self.at_project(host);
        self.tell_the_file(host);
        // What the person may do there is known first.
        let access = self.workspace().map(|shared| shared.access);
        if let (Some(client), Some((_, workspace)), Some(access)) =
            (&self.client, &self.project, access)
        {
            let at = (*workspace, TeamState::kept(host));
            let writes = access == Access::Write;
            if let Some(trouble) = self.notes.follow(host, client, at, writes) {
                let t = host.strings();
                let text = trouble_text(trouble, client.place().host(), t);
                host.say(Level::Warn, fill(t.eq_notes_kept, &[&text]));
            }
            self.files.follow(host, client, *workspace, self.open);
            self.jobs.follow(host, client, *workspace, self.open);
        }
    }

    /// Makes what asks the server: it can wait for the keychain.
    fn wake(&mut self, host: &dyn Host) {
        let Some(place) = self.place.clone() else {
            return;
        };
        let drawer = host.team_keys();
        self.talk = Talk::Opening;
        self.waking = Some(Task::spawn("vyron-team-key", &host.repaint(), move |_| {
            let id = |text: &str| text.to_owned();
            let account = Account {
                server: id(&place.server).parse().map_err(|_| Trouble::Key)?,
                person: id(&place.person).parse().map_err(|_| Trouble::Key)?,
                device: id(&place.device).parse().map_err(|_| Trouble::Key)?,
                web: place.web,
                called: place.called,
            };
            Client::new(account, key(&drawer, &place.server)?)
        }));
    }

    /// Opens the talk that lasts, and reads who is who.
    fn begin(&mut self, host: &dyn Host, client: Client) {
        let (tell, told) = channel();
        let repaint = host.repaint();
        let live = Live::start(client.clone(), move |heard| {
            let kept = tell.send(heard).is_ok();
            if let Some(ctx) = repaint.get() {
                ctx.request_repaint();
            }
            kept
        });
        self.live = live.ok().map(|live| (live, told));
        self.works = Vec::new();
        self.client = Some(client);
        self.project = None;
        self.read(host);
    }

    /// Reads who the person is there, and their teams.
    fn read(&mut self, host: &dyn Host) {
        let Some(client) = self.client.clone() else {
            return;
        };
        self.reading = Some(Task::spawn("vyron-team-read", &host.repaint(), move |_| {
            let me = client.me()?;
            let teams = me.teams.iter().map(|mine| client.team(mine.team));
            let teams = teams.collect::<Result<_, _>>()?;
            Ok(Read { me, teams })
        }));
    }

    /// Takes what came, of the tasks and of the talk.
    fn take(&mut self, host: &mut dyn Host) {
        if let Some(ended) = self.waking.as_mut().and_then(Task::poll) {
            self.waking = None;
            match ended {
                Ended::Done(Ok(client)) => self.begin(host, client),
                Ended::Done(Err(trouble)) => self.talk = Talk::Over(trouble),
                Ended::Lost => self.talk = Talk::Over(Trouble::Key),
            }
        }
        if let Some(ended) = self.reading.as_mut().and_then(Task::poll) {
            self.reading = None;
            if let Ended::Done(Ok(read)) = ended {
                self.me = Some(read.me);
                self.teams = read.teams;
            }
        }
        let mut heard = Vec::new();
        let mut gone = false;
        if let Some((_, told)) = &self.live {
            loop {
                match told.try_recv() {
                    Ok(one) => heard.push(one),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        for one in heard {
            self.hear(host, one);
        }
        if gone {
            self.live = None;
        }
        if let Some(ended) = self.doing.as_mut().and_then(|(_, task)| task.poll())
            && let Some((doing, _)) = self.doing.take()
        {
            let done = match ended {
                Ended::Done(done) => done,
                Ended::Lost => Err(Trouble::Refused(Refusal::Broken)),
            };
            self.is_done(host, doing, done);
        }
    }

    fn hear(&mut self, host: &mut dyn Host, heard: Heard) {
        let shared = self.project.as_ref().map(|(_, workspace)| *workspace);
        match heard {
            Heard::Open => {
                self.talk = Talk::Open;
                // Teams and rights may have changed meanwhile, or were never
                // read: VYRON started without a connection.
                self.read(host);
                self.notes.back();
            }
            Heard::Cut(..) => {
                self.talk = Talk::Cut;
                self.present.clear();
            }
            Heard::Over(trouble) => {
                self.talk = Talk::Over(trouble);
                self.present.clear();
                let (t, server) = (host.strings(), self.host_name());
                host.say(Level::Warn, trouble_text(trouble, &server, t));
            }
            Heard::Told(Tell::Present { workspace, people }) if Some(workspace) == shared => {
                self.present = people;
            }
            // What happened before is seen by looking, and only now: what comes
            // after is told.
            Heard::Told(Tell::Watching { workspace, .. }) if Some(workspace) == shared => {
                self.read(host);
                self.notes.look();
                self.files.changed();
                self.jobs.changed();
            }
            Heard::Told(Tell::Closed { workspace }) if Some(workspace) == shared => {
                self.present.clear();
                self.read(host);
                let t = host.strings();
                host.say(Level::Warn, t.eq_closed.to_owned());
                self.stop_sharing(host);
            }
            Heard::Told(Tell::Answer { work, number, yes }) => {
                // The server took it as done: it is told what is so.
                self.works.clear();
                self.afar.push(FromAfar::Answer { work, number, yes });
            }
            Heard::Told(Tell::Stop { work }) => self.afar.push(FromAfar::Stop { work }),
            Heard::Told(Tell::Event(event)) if Some(event.workspace) == shared => {
                self.happened(host, event);
            }
            Heard::Told(_) => {}
        }
    }

    fn happened(&mut self, host: &mut dyn Host, event: Event) {
        match &event.what {
            Happened::Wrote { document, written } if document == notes::NAME => {
                self.notes.written(*written);
            }
            Happened::Came | Happened::Left { .. } => {
                self.read(host);
                // It may be a worker.
                self.jobs.changed();
            }
            Happened::Kept { .. } | Happened::Dropped { .. } => self.files.changed(),
            Happened::Job { .. } => self.jobs.changed(),
            Happened::Moved => self.read(host),
            Happened::Wrote { .. } | Happened::Other => {}
        }
        if let (Some(path), Some((root, _))) = (TeamState::kept(host), &self.project) {
            let change = |place: &mut TeamPlace| place.heard(root, event.number);
            if let Ok(place) = TeamPlace::change(&path, change) {
                self.place = place;
            }
        }
    }

    /// The talk follows the project that is open, when it is shared.
    fn at_project(&mut self, host: &dyn Host) {
        let root = host.root();
        let place = self.place.as_ref();
        let shared = root.as_ref().zip(place).and_then(|(root, place)| {
            let shared = place.of(root)?;
            let workspace: WorkspaceId = shared.workspace.parse().ok()?;
            Some(((root.clone(), workspace), shared.heard))
        });
        let now = shared.as_ref().map(|(project, _)| project);
        if now == self.project.as_ref() || self.live.is_none() {
            return;
        }
        let Some((live, _)) = &self.live else { return };
        if let Some((_, before)) = self.project.take() {
            live.leave(before);
        }
        self.present.clear();
        self.told = None;
        self.notes = Notes::default();
        self.files = Files::default();
        self.jobs = Jobs::default();
        if let Some((project, heard)) = shared {
            live.watch(project.1, heard);
            self.project = Some(project);
        }
    }

    /// Says that the person is there, at the file they look at if they want
    /// it told.
    fn tell_the_file(&mut self, host: &dyn Host) {
        let (Some((live, _)), Some((root, workspace))) = (&self.live, &self.project) else {
            return;
        };
        let shows = self.place.as_ref().is_some_and(|place| place.shows_file);
        let active = host.active_path();
        // Not at each image: the path is written again when it changes.
        if self.told.is_some() && active == self.file && shows == self.shows() {
            return;
        }
        if self
            .told
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < TOLD)
        {
            return;
        }
        let file = active.as_deref().filter(|_| shows).and_then(|path| {
            let inside = path.strip_prefix(root).ok()?;
            // What keeps secrets is not named to others.
            Some(inside.to_string_lossy().replace('\\', "/"))
                .filter(|name| !vyron_filesystem::is_private(name))
        });
        self.file = active;
        let same = matches!(&self.told, Some((_, told)) if *told == file);
        self.told = Some((Instant::now(), file.clone()));
        if !same {
            live.here(*workspace, file);
        }
    }

    /// Whether the last thing told had a file in it, or could have.
    fn shows(&self) -> bool {
        let told = self.told.as_ref().is_some_and(|(_, file)| file.is_some());
        told || self.file.is_none() && self.place.as_ref().is_some_and(|p| p.shows_file)
    }

    /// Whether the person may write in the project they share.
    fn writes(&self) -> bool {
        self.workspace().is_some_and(|w| w.access == Access::Write)
    }

    /// The workspace of the project open.
    pub fn workspace(&self) -> Option<&Workspace> {
        let (_, shared) = self.project.as_ref()?;
        let teams = self.me.iter().flat_map(|me| &me.teams);
        let mut all = teams.flat_map(|team| &team.workspaces);
        all.find(|one| one.workspace == *shared)
    }

    /// The others who are on the project now.
    pub fn others(&self) -> impl Iterator<Item = &Present> {
        let me = self.client.as_ref().map(|client| client.account().person);
        self.present
            .iter()
            .filter(move |one| Some(one.person) != me)
    }

    /// Whether what goes on here is for the console of the person: they said
    /// so, and there is a server.
    pub fn tells_work(&self) -> bool {
        self.live.is_some() && self.place.as_ref().is_some_and(|place| place.shows_work)
    }

    /// Tells the server what goes on here, when it changed.
    pub fn tell_work(&mut self, mut works: Vec<Work>) {
        works.truncate(MOST_WORKS);
        if let Some((live, _)) = self.live.as_ref().filter(|_| works != self.works) {
            live.works(works.clone());
            self.works = works;
        }
    }

    /// What the person answered from their console since the last time.
    pub fn heard_from_afar(&mut self) -> Vec<FromAfar> {
        std::mem::take(&mut self.afar)
    }

    /// Lets their console show what goes on here, or not any more.
    fn show_work(&mut self, host: &dyn Host, shows: bool) {
        let Some(path) = TeamState::kept(host) else {
            return;
        };
        if let Ok(place) = TeamPlace::change(&path, |place| place.shows_work = shows) {
            self.place = place;
        }
        if !shows {
            self.tell_work(Vec::new());
            self.afar.clear();
        }
    }

    /// The names of those of the teams of the person.
    pub fn people(&self) -> impl Iterator<Item = String> {
        let people = self.teams.iter().flat_map(|team| &team.people);
        // A worker does what it is given, and has nothing to do by itself.
        let people = people.filter(|one| one.role != Role::Worker);
        people.map(|one| one.name.clone())
    }

    /// Whether the files of the project were read, and nothing is at work on
    /// them.
    pub fn files_ready(&self) -> bool {
        self.files.is_ready()
    }

    /// Whether what the workers do was read, and nothing is asked of them.
    pub fn jobs_ready(&self) -> bool {
        self.jobs.is_ready()
    }

    /// Where the jobs are, the last one first.
    pub fn job_states(&self) -> Vec<WorkState> {
        self.jobs.states()
    }

    /// How many groups of files the team keeps.
    pub fn team_files(&self) -> usize {
        self.files.team.as_ref().map_or(0, Vec::len)
    }

    /// The name of the server, to say what it answered.
    fn host_name(&self) -> String {
        let web = self.place.as_ref().map(|place| place.web.as_str());
        let web = web.unwrap_or(&self.coming.web);
        Place::parse(web).map_or_else(|_| web.to_owned(), |place| place.host().to_owned())
    }

    /// The workspaces that are this project, by the address Git has of it.
    fn matching(&self, remote: Option<&str>) -> Vec<(&Mine, &Workspace)> {
        let Some(remote) = remote else {
            return Vec::new();
        };
        let teams = self.me.iter().flat_map(|me| &me.teams);
        let all = teams.flat_map(|team| team.workspaces.iter().map(move |one| (team, one)));
        all.filter(|(_, one)| {
            let there = one.remote.as_deref();
            there.is_some_and(|there| same_remote(there, remote))
        })
        .collect()
    }

    /// Shares the project open in this workspace.
    fn share(&mut self, host: &mut dyn Host, workspace: Option<WorkspaceId>) {
        let (Some(root), Some(path)) = (host.root(), TeamState::kept(host)) else {
            return;
        };
        let workspace = workspace.map(|workspace| workspace.to_string());
        let change = |place: &mut TeamPlace| place.share(&root, workspace.as_deref());
        match TeamPlace::change(&path, change) {
            Ok(place) => self.place = place,
            Err(e) => self.trouble = Some(host.strings().plain(&e.to_string())),
        }
    }

    fn stop_sharing(&mut self, host: &mut dyn Host) {
        self.share(host, None);
        self.present.clear();
    }

    /// Says, or not, which file the person looks at.
    fn show_file(&mut self, host: &dyn Host, shows: bool) {
        let Some(path) = TeamState::kept(host) else {
            return;
        };
        if let Ok(place) = TeamPlace::change(&path, |place| place.shows_file = shows) {
            self.place = place;
            self.file = None;
            self.told = self
                .told
                .take()
                .map(|(_, file)| (Instant::now() - TOLD, file));
        }
    }

    /// Asks the server for something, once.
    fn ask(&mut self, host: &mut dyn Host, doing: Doing) {
        if self.doing.is_some() {
            return;
        }
        self.trouble = None;
        self.question = None;
        self.invitation = None;
        self.code = None;
        let (client, drawer) = (self.client.clone(), host.team_keys());
        let remote = host.git_repo().and_then(|repo| repo.remote_url("origin"));
        let what = doing.clone();
        let task = Task::spawn("vyron-team-ask", &host.repaint(), move |_| {
            if let Doing::Join(coming) = &what {
                return join(coming, &drawer);
            }
            let client = client.ok_or(Trouble::Key)?;
            match what {
                Doing::Join(_) => Ok(Done::Nothing),
                Doing::MakeTeam(name) => client.make_team(&name).map(|_| Done::Nothing),
                Doing::Share { team, name } => {
                    let remote = remote.as_deref().and_then(without_who);
                    let made = client.make_workspace(team, &name, remote.as_deref());
                    made.map(Done::Shared)
                }
                Doing::Invite(team, role) => client.invite(team, role).map(Done::Invited),
                Doing::InviteDevice => client.invite_device().map(Done::Invited),
                Doing::Console => client.console_code().map(Done::Code),
                Doing::SetRole(team, person, role) => {
                    client.set_role(team, person, role).map(|()| Done::Nothing)
                }
                Doing::TakeOut(team, person) => {
                    client.take_out(team, person).map(|()| Done::Nothing)
                }
                Doing::ForgetDevice(device) => client.forget_device(device).map(|()| Done::Nothing),
                Doing::Leave => {
                    let account = client.account();
                    // A server that is gone for good does not keep the person.
                    let _ = client.forget_device(account.device);
                    let _ = drawer.keep(&account.server.to_string(), None);
                    Ok(Done::Nothing)
                }
            }
        });
        self.doing = Some((doing, task));
    }

    fn is_done(&mut self, host: &mut dyn Host, doing: Doing, done: Result<Done, Trouble>) {
        let t = host.strings();
        let done = match done {
            Ok(done) => done,
            Err(trouble) => {
                self.trouble = Some(trouble_text(trouble, &self.host_name(), t));
                return;
            }
        };
        match (doing, done) {
            (Doing::Join(_), Done::Joined(account)) => {
                let a = &account;
                let (server, person) = (a.server.to_string(), a.person.to_string());
                let device = a.device.to_string();
                let place = TeamPlace::new(&a.web, &server, &a.called, &person, &device);
                if let Some(path) = TeamState::kept(host)
                    && let Err(e) = place.save(&path)
                {
                    self.trouble = Some(fill(t.eq_not_kept, &[&t.plain(&e.to_string())]));
                }
                self.coming = Coming::default();
                self.place = Some(place);
                self.wake(host);
            }
            (Doing::Leave, _) => {
                if let Some(path) = TeamState::kept(host)
                    && let Err(e) = TeamPlace::forget(&path)
                {
                    host.say(Level::Warn, t.plain(&e.to_string()));
                }
                *self = TeamState {
                    open: self.open,
                    looked: true,
                    ..TeamState::default()
                };
            }
            (_, Done::Shared(workspace)) => {
                self.share(host, Some(workspace));
                self.read(host);
            }
            (doing, Done::Invited(invitation)) => {
                self.for_a_worker = matches!(doing, Doing::Invite(_, Role::Worker));
                self.invitation = Some(invitation);
            }
            (_, Done::Code(code)) => self.code = Some(code),
            (doing, _) => {
                if matches!(doing, Doing::MakeTeam(_)) {
                    self.team_name.clear();
                }
                self.read(host);
            }
        }
    }
}

/// Joins a server with a new key, that is kept before anything else: without
/// it, the place of the person would be lost as soon as it is taken.
fn join(coming: &Coming, drawer: &Drawer) -> Result<Done, Trouble> {
    let place = Place::parse(&coming.web)?;
    let server = place.hello()?.server.to_string();
    let key = DeviceKey::new().map_err(|_| Trouble::Key)?;
    match drawer.keep(&server, Some(key.secret())) {
        Ok(()) => {}
        Err(NotKept::Locked | NotKept::NoKeychain) => return Err(Trouble::Key),
    }
    match place.join(&coming.invitation, &coming.name, &coming.device, &key) {
        Ok(account) => Ok(Done::Joined(Box::new(account))),
        Err(trouble) => {
            let _ = drawer.keep(&server, None);
            Err(trouble)
        }
    }
}

impl Tool for TeamState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.open = true;
        if self.place.is_none() {
            let root = host.root();
            let name = root.as_deref().filter(|root| !host.is_held(root));
            let name = name.and_then(vyron_git::user_name).unwrap_or_default();
            if self.coming.name.is_empty() {
                self.coming.name = name;
            }
            if self.coming.device.is_empty() {
                self.coming.device = sysinfo::System::host_name().unwrap_or_default();
            }
        }
        self.files.changed();
        self.jobs.changed();
        self.read(host);
    }

    /// The talk goes on: it follows the next project by itself.
    fn leave(&mut self, _host: &mut dyn Host, _left: &Path) {
        self.trouble = None;
        self.question = None;
    }

    /// Only the window closes.
    fn close(&mut self) {
        self.open = false;
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.follow(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        page::window(self, host, ctx, t, colors)
    }
}
