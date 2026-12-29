//! What VYRON and the server say to each other: JSON, under `/v1`.
//!
//! A field that one of the two does not know is left out without a word: a
//! newer one can say more. What changes the meaning of something said takes
//! another version, and another path.

use serde::{Deserialize, Serialize};
use vyron_platform_core::{ArtifactId, DeviceId, JobId, PersonId, ServerId, TeamId, WorkspaceId};

/// The version of what is said here: that of the paths.
pub const VERSION: u32 = 1;

/// The largest document a server keeps, in bytes.
pub const MOST_DOCUMENT: usize = 2 * 1024 * 1024;

/// The longest name of a person, a computer, a team or a workspace.
pub const MOST_NAME: usize = 80;

/// The most files kept as one.
pub const MOST_PIECES: usize = 1000;

/// The largest file kept, in bytes.
pub const MOST_PIECE: u64 = 2 * 1024 * 1024 * 1024;

/// How long a presence is believed without a word, in seconds.
pub const PRESENT_FOR: i64 = 60;

/// An identity as it is written.
mod text {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use std::fmt::Display;
    use std::str::FromStr;

    pub fn serialize<T: Display, S: Serializer>(id: &T, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(id)
    }

    pub fn deserialize<'a, T: FromStr, D: Deserializer<'a>>(from: D) -> Result<T, D::Error> {
        let text = String::deserialize(from)?;
        text.parse()
            .map_err(|_| D::Error::custom("not an identity"))
    }
}

/// `GET /v1/hello`: who the server is, for anyone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Its identity, that every signature names.
    #[serde(with = "text")]
    pub server: ServerId,
    /// The name its owner gave it.
    pub name: String,
    /// [`VERSION`].
    pub api: u32,
}

/// `POST /v1/join`: a person comes, or brings another computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Join {
    /// What they were given.
    pub invitation: String,
    /// Their name; that of the invitation stays when it is for a computer.
    pub name: String,
    /// The name of the computer.
    pub device: String,
    /// The public half of its key.
    pub key: String,
    /// [`crate::proof::to_join`], signed.
    pub signature: String,
}

/// Who came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Joined {
    /// The person.
    #[serde(with = "text")]
    pub person: PersonId,
    /// Their computer.
    #[serde(with = "text")]
    pub device: DeviceId,
}

/// `POST /v1/draw`: a computer is about to open a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draw {
    /// Which.
    #[serde(with = "text")]
    pub device: DeviceId,
}

/// What the server drew, to be signed within a minute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drawn {
    /// It.
    pub drawn: String,
}

/// `POST /v1/session`: it is signed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Open {
    /// The computer.
    #[serde(with = "text")]
    pub device: DeviceId,
    /// What was drawn.
    pub drawn: String,
    /// [`crate::proof::to_open`], signed.
    pub signature: String,
}

/// A session: what goes in `Authorization: Bearer` from then on.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// The secret of the session.
    pub token: String,
    /// Until when, in seconds since 1970.
    pub until: i64,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Session(until {})", self.until)
    }
}

/// What someone is in a team.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// A program that runs the workflows it is given, and sees nothing else.
    Worker,
    /// They read.
    Guest,
    /// They read and write.
    Member,
    /// They also decide who is there.
    Owner,
}

/// What someone may do with a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Nothing: it is as if it were not there.
    None,
    /// They read it, and say they are there.
    Read,
    /// They write in it.
    Write,
}

/// `GET /v1/me`: the person, and what they reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    /// Who they are.
    #[serde(with = "text")]
    pub person: PersonId,
    /// Their name.
    pub name: String,
    /// The computer that asks.
    #[serde(with = "text")]
    pub device: DeviceId,
    /// All of theirs.
    pub devices: Vec<Device>,
    /// Their teams.
    pub teams: Vec<Mine>,
}

/// One of the computers of a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Which.
    #[serde(with = "text")]
    pub device: DeviceId,
    /// Its name.
    pub name: String,
    /// When it came, in seconds since 1970.
    pub since: i64,
    /// When it last opened a session.
    pub seen: i64,
}

/// A team of the person, and what they reach in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mine {
    /// Which.
    #[serde(with = "text")]
    pub team: TeamId,
    /// Its name.
    pub name: String,
    /// What they are in it.
    pub role: Role,
    /// The workspaces they reach.
    pub workspaces: Vec<Workspace>,
}

/// What a team works on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// Which.
    #[serde(with = "text")]
    pub workspace: WorkspaceId,
    /// Its name.
    pub name: String,
    /// The address Git has of it, when it was said: how a window finds the
    /// workspace of the project it has open. Without a name nor a password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// What the person may do.
    pub access: Access,
}

/// `POST /v1/teams` and `POST /v1/teams/{team}/workspaces`: something is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Make {
    /// Its name.
    pub name: String,
    /// The address Git has of a workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
}

/// `PUT /v1/workspaces/{workspace}/address`: where the project is for Git
/// now, without who opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    /// The address.
    pub remote: String,
}

/// The identity of what was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    /// It.
    pub id: String,
}

/// `GET /v1/teams/{team}`: who is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Team {
    /// Which.
    #[serde(with = "text")]
    pub team: TeamId,
    /// Its name.
    pub name: String,
    /// Its people.
    pub people: Vec<Person>,
}

/// Someone in a team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// Who.
    #[serde(with = "text")]
    pub person: PersonId,
    /// Their name.
    pub name: String,
    /// What they are in it.
    pub role: Role,
}

/// `POST /v1/teams/{team}/invitations`: someone is invited as this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    /// What they will be.
    pub role: Role,
}

/// An invitation: whoever has it comes in, once.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    /// What is given to them.
    pub invitation: String,
    /// Until when it is good, in seconds since 1970.
    pub until: i64,
}

impl std::fmt::Debug for Invitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invitation(until {})", self.until)
    }
}

/// `POST /v1/me/console`: a code to come in the console of the server, at
/// `/console`, in any browser.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code {
    /// What is typed there, once.
    pub code: String,
    /// Until when it is good, in seconds since 1970.
    pub until: i64,
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Code(until {})", self.until)
    }
}

/// `PUT /v1/teams/{team}/people/{person}`: what someone is from now on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetRole {
    /// It.
    pub role: Role,
}

/// `PUT /v1/workspaces/{workspace}/people/{person}`: what someone may do with
/// this one, whatever they are in the team; none: what their role says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetAccess {
    /// It.
    pub access: Option<Access>,
}

/// `GET /v1/workspaces/{workspace}/documents/{name}`: something the team keeps
/// together, that each window puts together by its own rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// How many times it was written: 0 when it never was.
    pub written: u64,
    /// What it holds; nothing when it never was written.
    pub text: String,
    /// Who wrote it last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When, in seconds since 1970.
    #[serde(default)]
    pub at: i64,
}

/// `PUT` on the same path: written over what was read, and nothing
/// else. When someone wrote meanwhile, the server refuses with
/// [`Refusal::Changed`]: the window reads again, puts both together, and
/// writes that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Write {
    /// How many times it had been written when it was read.
    pub over: u64,
    /// What it holds now.
    pub text: String,
}

/// It was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    /// How many times, with this one.
    pub written: u64,
}

/// Something that happened in a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Its number: they grow, on one server.
    pub number: u64,
    /// Where.
    #[serde(with = "text")]
    pub workspace: WorkspaceId,
    /// Who did it: their name then.
    pub by: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// What.
    #[serde(flatten)]
    pub what: Happened,
}

/// `POST /v1/workspaces/{workspace}/artifacts`: files a project made are kept
/// for the team. Said a first time, the server answers which contents it
/// awaits; once they are sent, said again, and they are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keep {
    /// What they are, all together. Whoever takes them checks it.
    #[serde(with = "text")]
    pub id: ArtifactId,
    /// Each of them.
    pub files: Vec<Piece>,
    /// Where they come from, as VYRON writes it: the server only keeps it.
    pub made: String,
}

/// One of these files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// Where it was in the project, from its root, with `/`.
    pub path: String,
    /// The SHA-256 of what it holds, in hexadecimal digits.
    pub print: String,
    /// Its size in bytes.
    pub size: u64,
    /// Whether it can be run.
    #[serde(default)]
    pub runs: bool,
}

/// What the server awaits: each goes to
/// `PUT /v1/workspaces/{workspace}/contents/{print}`, as it is. Nothing: the
/// files are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Awaited {
    /// Their prints.
    pub missing: Vec<String>,
}

/// `GET /v1/workspaces/{workspace}/artifacts`: the files the team keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifacts {
    /// The last that came first.
    pub artifacts: Vec<Artifact>,
}

/// Files kept for the team. What each holds is at
/// `GET /v1/workspaces/{workspace}/contents/{print}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// What they are, all together.
    #[serde(with = "text")]
    pub id: ArtifactId,
    /// Each of them.
    pub files: Vec<Piece>,
    /// Where they come from, as VYRON wrote it.
    pub made: String,
    /// Who sent them.
    pub by: String,
    /// When, in seconds since 1970.
    pub at: i64,
}

/// `POST /v1/workspaces/{workspace}/jobs`: a workflow is to be run by a worker
/// of the team, on this commit. The project is taken at the address the
/// workspace has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskJob {
    /// The id of the workflow, in `vyron.workflow.toml` at this commit.
    pub workflow: String,
    /// The whole name of the commit.
    pub commit: String,
    /// The branch it is seen on, to be shown.
    pub branch: String,
}

/// `GET /v1/workspaces/{workspace}/jobs`: what the workers did, and do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jobs {
    /// The last ones first.
    pub jobs: Vec<Job>,
    /// How many workers the team has.
    pub workers: usize,
}

/// A workflow given to the workers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// Which.
    #[serde(with = "text")]
    pub job: JobId,
    /// The id of the workflow.
    pub workflow: String,
    /// The commit.
    pub commit: String,
    /// The branch.
    pub branch: String,
    /// Who asked for it.
    pub by: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// Where it is.
    pub state: WorkState,
    /// The name of the worker that has it.
    pub worker: String,
    /// Its steps, once it runs.
    pub steps: Vec<WorkStep>,
    /// Why it did not run, or not to its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<NotRun>,
    /// The end of what it wrote, when it is asked for alone.
    #[serde(default)]
    pub lines: String,
}

/// `POST /v1/jobs`, by a worker: what it is given, or nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    /// Which.
    #[serde(with = "text")]
    pub job: JobId,
    /// Of which workspace.
    #[serde(with = "text")]
    pub workspace: WorkspaceId,
    /// The name of the workspace.
    pub name: String,
    /// Where to take the project.
    pub remote: String,
    /// The id of the workflow.
    pub workflow: String,
    /// The commit.
    pub commit: String,
}

/// `PUT /v1/jobs/{job}`, by the worker that has it: how it goes. Said again
/// before two minutes are over, or the job is lost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TellJob {
    /// Where it is.
    pub state: WorkState,
    /// Its steps.
    pub steps: Vec<WorkStep>,
    /// The end of what it wrote.
    pub lines: String,
    /// Why it did not run, or not to its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<NotRun>,
}

/// Why a job did not run, or not to its end, when no step says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotRun {
    /// Its worker does not speak any more.
    Gone,
    /// No worker took it.
    Nobody,
    /// The owner of the worker did not name this project.
    Stranger,
    /// The settings of the worker cannot be read.
    Settings,
    /// The project could not be brought from its Git address.
    Unreached,
    /// This commit is not there: nobody pushed it.
    Unpushed,
    /// The project has no file of workflows at this commit.
    NoFile,
    /// That file has faults.
    Faulty,
    /// It has no workflow of this name.
    Unknown,
    /// It puts the project somewhere: a person starts it.
    Delivers,
    /// It ran, and what it made could not be sent.
    Unsent,
    /// Something a newer worker says.
    #[serde(other)]
    Other,
}

/// Whether it goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoesOn {
    /// Someone stopped it.
    pub stop: bool,
}

/// What can happen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "lowercase")]
pub enum Happened {
    /// A document was written.
    Wrote {
        /// Its name.
        document: String,
        /// How many times it was written, with this one.
        written: u64,
    },
    /// Someone came in the team.
    Came,
    /// Someone left it, or was taken out.
    Left {
        /// Their name.
        who: String,
    },
    /// Files were kept for the team.
    Kept {
        /// Which.
        #[serde(with = "text")]
        id: ArtifactId,
        /// How many.
        files: usize,
    },
    /// A workflow was given to the workers, or it moved.
    Job {
        /// Which.
        #[serde(with = "text")]
        job: JobId,
    },
    /// The project has another Git address.
    Moved,
    /// Files were taken away.
    Dropped {
        /// Which.
        #[serde(with = "text")]
        id: ArtifactId,
    },
    /// Something a newer server tells, not known here.
    #[serde(other)]
    Other,
}

/// `GET /v1/workspaces/{workspace}/events?after=12`: what happened since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Events {
    /// The oldest first.
    pub events: Vec<Event>,
    /// Whether there are more.
    pub more: bool,
}

/// What a window says on `GET /v1/live`, a WebSocket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "lowercase")]
pub enum Say {
    /// What happens in this workspace is to be told, from after this number
    /// on: what was missed comes first.
    Watch {
        /// Which.
        #[serde(with = "text")]
        workspace: WorkspaceId,
        /// The last number heard; 0 to hear only what comes, from the number
        /// that [`Tell::Watching`] says.
        after: u64,
    },
    /// The person is there. Said again before [`PRESENT_FOR`] is over.
    Here {
        /// Where.
        #[serde(with = "text")]
        workspace: WorkspaceId,
        /// The file they look at, from the root of the project; none when they
        /// do not say it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
    },
    /// They closed the project.
    Away {
        /// Which.
        #[serde(with = "text")]
        workspace: WorkspaceId,
    },
    /// What goes on in this window, all of it, for the person alone: their
    /// console shows it. Said only when they want it.
    Works {
        /// Each work.
        works: Vec<Work>,
    },
    /// Something a newer window says, not known here.
    #[serde(other)]
    Other,
}

/// The most works a window tells.
pub const MOST_WORKS: usize = 20;

/// Something that goes on in a window: an agent, a workflow, a pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    /// Which, in this window.
    pub id: String,
    /// What it is.
    pub kind: WorkKind,
    /// What was asked, or its name.
    pub title: String,
    /// The name of the project.
    pub project: String,
    /// Where it is.
    pub state: WorkState,
    /// In a line: what it does now, or what came of it.
    #[serde(default)]
    pub said: String,
    /// Since when, in seconds since 1970.
    pub since: i64,
    /// Whether it can be stopped from afar.
    #[serde(default)]
    pub stops: bool,
    /// Its steps, when it has some.
    #[serde(default)]
    pub steps: Vec<WorkStep>,
    /// What it changed, or would change.
    #[serde(default)]
    pub changes: Vec<WorkChange>,
    /// What it asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<Asked>,
}

/// What a work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkKind {
    /// An agent, at a mission.
    Agent,
    /// A workflow of the project.
    Workflow,
    /// A pipeline of the site that has the code.
    Pipeline,
    /// Something a newer window has.
    #[serde(other)]
    Other,
}

/// Where a work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkState {
    /// It waits for its turn.
    Waits,
    /// It runs.
    Runs,
    /// It waits for the person.
    Asks,
    /// It ended well.
    Done,
    /// It failed.
    Failed,
    /// It was stopped, or left out.
    Stopped,
    /// Something a newer window has.
    #[serde(other)]
    Other,
}

/// A step of a work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkStep {
    /// Its name.
    pub name: String,
    /// Where it is.
    pub state: WorkState,
}

/// A file that a work changed, or would change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkChange {
    /// Its path in the project.
    pub path: String,
    /// How many lines come.
    pub added: usize,
    /// How many go.
    pub removed: usize,
    /// The lines around what changes, each after its sign; empty when they
    /// are too many, or not to be shown.
    #[serde(default)]
    pub lines: String,
}

/// What a work asks the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// Its number: an answer that comes late is not taken for the next one.
    pub number: u64,
    /// To do what.
    pub to: AsksTo,
    /// What exactly: the command, the file.
    pub what: String,
    /// Whether yes can be said from afar. No always can.
    pub yes: bool,
}

/// What a work asks to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AsksTo {
    /// To run a command.
    Run,
    /// To use a tool of a server of the person.
    Use,
    /// To change a file.
    Change,
    /// To delete one.
    Delete,
    /// To read a private one.
    Read,
    /// To go on past its limit.
    Spend,
    /// To do a step of a workflow.
    Step,
    /// Something else.
    #[serde(other)]
    Other,
}

/// What the server tells there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tell", rename_all = "lowercase")]
pub enum Tell {
    /// The first word on a workspace that is watched: all that happened after
    /// this number is told from now on. What happened before is seen by
    /// looking at what is there, once this is heard.
    Watching {
        /// Which.
        #[serde(with = "text")]
        workspace: WorkspaceId,
        /// The number.
        after: u64,
    },
    /// Something happened.
    Event(Event),
    /// Who is there now, all of them.
    Present {
        /// Where.
        #[serde(with = "text")]
        workspace: WorkspaceId,
        /// Who.
        people: Vec<Present>,
    },
    /// The person answers from their console. The window looks at it as if
    /// anyone had said it: it says yes only to what it lets be done from afar.
    Answer {
        /// Which work, by the name the window gave it.
        work: String,
        /// The number of what it asked.
        number: u64,
        /// What they say.
        yes: bool,
    },
    /// The person stops a work from their console.
    Stop {
        /// Which.
        work: String,
    },
    /// This workspace is not one the person reaches, or not any more.
    Closed {
        /// Which.
        #[serde(with = "text")]
        workspace: WorkspaceId,
    },
    /// Something a newer server tells, not known here.
    #[serde(other)]
    Other,
}

/// Someone who is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Present {
    /// Who.
    #[serde(with = "text")]
    pub person: PersonId,
    /// Their name.
    pub name: String,
    /// The file they look at, when they say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// Why the server does not do it: the body of an error, `{"why": "changed"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "lowercase")]
pub enum Refusal {
    /// There is no session, or it is over: the computer opens another one.
    Session,
    /// It is not there, or the person does not reach it: the server does not
    /// say which.
    Missing,
    /// The person sees it, and may not do this.
    Forbidden,
    /// Someone wrote meanwhile.
    Changed {
        /// How many times it was written now.
        written: u64,
    },
    /// It cannot be read, or is too long.
    Unreadable,
    /// The invitation was used, is over, or never was.
    Invitation,
    /// It would leave a team without an owner.
    Last,
    /// There is no room left for files: some have to go first.
    Full,
    /// Too many questions: to be asked again later.
    Busy,
    /// Something is wrong in the server; its log says what.
    Broken,
    /// Something a newer server says, not known here.
    #[serde(other)]
    Other,
}

impl Refusal {
    /// The status it goes with.
    pub fn status(self) -> u16 {
        match self {
            Refusal::Session => 401,
            Refusal::Forbidden => 403,
            Refusal::Missing => 404,
            Refusal::Changed { .. } | Refusal::Last => 409,
            Refusal::Invitation => 410,
            Refusal::Unreadable => 422,
            Refusal::Busy => 429,
            Refusal::Broken | Refusal::Other => 500,
            Refusal::Full => 507,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a newer one says is heard, or set aside: never an error.
    #[test]
    fn a_newer_word_does_not_break_the_talk() {
        let text = r#"{"tell":"dance","steps":3}"#;
        assert_eq!(serde_json::from_str::<Tell>(text).unwrap(), Tell::Other);
        let text = r#"{"say":"sing","song":"a"}"#;
        assert_eq!(serde_json::from_str::<Say>(text).unwrap(), Say::Other);
        let text = r#"{"why":"moon","phase":1}"#;
        assert_eq!(
            serde_json::from_str::<Refusal>(text).unwrap(),
            Refusal::Other
        );
        let workspace = WorkspaceId::random().unwrap();
        let text = format!(
            r#"{{"number":3,"workspace":"{workspace}","by":"Nora","at":1,"what":"flew","over":"x"}}"#
        );
        let event: Event = serde_json::from_str(&text).unwrap();
        assert_eq!((event.number, event.what), (3, Happened::Other));
    }

    #[test]
    fn it_reads_what_it_writes() {
        let workspace = WorkspaceId::random().unwrap();
        let event = Event {
            number: 7,
            workspace,
            by: "Nora".into(),
            at: 5,
            what: Happened::Wrote {
                document: "notes".into(),
                written: 2,
            },
        };
        let text = serde_json::to_string(&Tell::Event(event.clone())).unwrap();
        assert!(text.contains(r#""tell":"event""#), "{text}");
        assert_eq!(
            serde_json::from_str::<Tell>(&text).unwrap(),
            Tell::Event(event)
        );
        let say = Say::Watch {
            workspace,
            after: 4,
        };
        let text = serde_json::to_string(&say).unwrap();
        assert_eq!(serde_json::from_str::<Say>(&text).unwrap(), say);
        // An identity of another kind is not read as one.
        let wrong = text.replace("\"w-", "\"t-");
        assert!(serde_json::from_str::<Say>(&wrong).is_err());
        let refused = Refusal::Changed { written: 9 };
        let text = serde_json::to_string(&refused).unwrap();
        assert_eq!(text, r#"{"why":"changed","written":9}"#);
        assert_eq!(serde_json::from_str::<Refusal>(&text).unwrap(), refused);
    }

    /// Nothing that is a secret is shown by mistake, in a log for example.
    #[test]
    fn a_secret_is_not_shown() {
        let session = Session {
            token: "very-secret".into(),
            until: 5,
        };
        let invitation = Invitation {
            invitation: "very-secret".into(),
            until: 5,
        };
        assert!(!format!("{session:?}{invitation:?}").contains("secret"));
    }
}
