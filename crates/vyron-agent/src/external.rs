//! An agent that is a program of its own, at work in the project.
//!
//! [`run`] takes one turn of the conversation: it sets a [copy](crate::aside)
//! of the project aside, starts the agent there, gives it the request,
//! passes on what it says and what it asks, stops it, and compares. What the
//! agent changed comes back as [changes](Change) to review; the project
//! itself is not written. A turn that follows has a new copy, with what the
//! person accepted, and is told what was [said before](Turn).
//!
//! Such a program has the rights of the person, and only its goodwill makes
//! it ask. So it is not started in a folder that is not
//! [trusted](TrustedFolder), it is put in a mode that asks when it has one,
//! and what cannot be prevented is told: that it has none, that it left it,
//! that the project changed meanwhile. A question nobody answers is refused.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use vyron_acp::lines::short;
use vyron_acp::session::{self, Agent, Permission, Server, Session, Tool, method};
use vyron_acp::{
    Client, End, Failure, Incoming, Launch, SIGN_IN_NEEDED, UNKNOWN_METHOD, Value, WRONG_VERSION,
};
use vyron_core::process::unmarked;
use vyron_security::secrets::mask_text;
use vyron_security::unicode;
use vyron_security::veil::{self, Hidden};

use crate::aside::{Aside, Back, LIMITS, Left, Limits, Problem, Store};
use crate::lend::{self, Lending};
use crate::verdict::{self, Verdict, Where, Witness};
use crate::{Approval, Change, Permit};

mod check;

pub(crate) use check::alone;
pub use check::{Check, Checked, Found, TO_SIGN_IN, check};
pub use vyron_acp::session::{Kind, Mode, SignIn, Status, Stop};
pub use vyron_acp::{End as Broken, Leash};

/// How long a person has to answer a question, unless the caller says
/// otherwise: past it, the answer is no.
pub const PATIENCE: Duration = Duration::from_secs(30 * 60);

/// The time an agent has to say who it is.
const TO_PRESENT: Duration = Duration::from_secs(30);
/// The time it has to start a session.
const TO_START: Duration = Duration::from_secs(60);
/// The time it has to change its mode.
const TO_SET_MODE: Duration = Duration::from_secs(10);
/// The time it has to give up once told to: past it, it is stopped.
const TO_GIVE_UP: Duration = Duration::from_secs(3);
/// How often the person is looked to, when the agent says nothing.
const CHECK: Duration = Duration::from_millis(50);
/// The most questions that wait; those past it are answered no.
const MAX_QUESTIONS: usize = 32;
/// The most characters of a question. One that is longer cannot be shown
/// whole, and what was not seen is not allowed.
const MAX_QUESTION: usize = 100_000;
/// The most files of a question, for the same reason.
const MAX_PLACES: usize = 1_000;
/// The most tools shown; those past it are counted.
const MAX_TOOLS: usize = 2_000;
/// The most tools at work at once whose details are kept past those shown,
/// for what they may ask.
const MAX_UNSHOWN: usize = 256;
/// The most tools remembered as let go of.
const MAX_LET_GO: usize = 100_000;
/// The most links followed one after the other, to say where a path leads.
const MAX_LINKS: usize = 40;
/// The most characters shown of what a tool was given.
const MAX_INPUT: usize = 10_000;
/// The most files shown of a tool.
const MAX_PATHS: usize = 100;
/// The most characters of what the agent says and thinks in a turn.
const MAX_WORDS: usize = 1_000_000;
/// The most characters told again of what was said before.
const MAX_BEFORE: usize = 60_000;

/// A project the person trusts: the only one an agent is started for. A
/// folder comes with its [`Permit`], so that it cannot be forgotten; taken
/// back during the turn, the agent is stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedFolder(PathBuf, Permit);

/// The folder is not trusted: no agent starts for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotTrusted;

impl std::fmt::Display for NotTrusted {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the folder is not trusted")
    }
}

impl std::error::Error for NotTrusted {}

impl TrustedFolder {
    /// The project at `root`, if the person trusts it.
    pub fn new(root: PathBuf, permit: Permit) -> Result<TrustedFolder, NotTrusted> {
        if permit.may_run() {
            Ok(TrustedFolder(root, permit))
        } else {
            Err(NotTrusted)
        }
    }

    /// Whether the person still trusts it, as they did when the turn was
    /// asked.
    pub fn may_run(&self) -> bool {
        self.1.may_run()
    }

    /// Its path.
    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// An agent, as the person described it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct External {
    /// Its name, for the person.
    pub name: String,
    /// Its program, by its full path.
    pub program: PathBuf,
    /// The arguments of its program.
    pub args: Vec<String>,
    /// The variables it gets though they hold a secret: its own key, for
    /// example. The other ones that do are kept from it.
    pub keep: Vec<String>,
    /// The modes in which it asks before it acts, by their ids for the
    /// agent, the best one first. In any other one it is not trusted to.
    pub asks: Vec<String>,
}

/// What was said before in the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    /// By the person.
    Person(String),
    /// By the agent.
    Agent(String),
}

/// One turn asked of an external agent.
#[derive(Debug, Clone)]
pub struct ExternalTask {
    /// The agent.
    pub agent: External,
    /// The project.
    pub folder: TrustedFolder,
    /// Where the copy goes.
    pub place: Store,
    /// The names never looked into.
    pub exclude: Vec<String>,
    /// What to do, as the person wrote it.
    pub request: String,
    /// What was said before, the oldest first.
    pub before: Vec<Turn>,
    /// What goes with the request: the selection, the active file. By paths
    /// relative to the project: a full one would lead the agent to it.
    pub context: Option<String>,
    /// The language of the person, in English: "French".
    pub language: String,
    /// How long the person has to answer a question: [`PATIENCE`].
    pub patience: Duration,
    /// What VYRON understands of the project, lent to the agent; none when
    /// the person did not want it.
    pub lends: Option<Lending>,
    /// The servers of tools of the person that it is given, and starts itself.
    pub servers: Vec<crate::servers::Server>,
}

/// The answer of the person to a [`Question`].
///
/// [`Approval::Always`] is for the same request word for word, in this turn:
/// VYRON remembers it and allows it again, once each time. No agent is ever
/// given a permission for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// The [number](Question::number) of the question: an answer that comes
    /// too late is not taken for the one of the next.
    pub question: u64,
    /// What was answered.
    pub approval: Approval,
}

/// Something only the person can decide. One comes at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// Its number, for its [`Answer`].
    pub number: u64,
    /// What it is about.
    pub about: About,
}

/// What a question is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    /// The agent is in no mode in which it is known to ask before it acts:
    /// is it given the request all the same? Nothing was sent to it yet.
    NeverAsks {
        /// The modes it offers: the id is what [`External::asks`] takes, the
        /// name is to show.
        modes: Vec<Mode>,
        /// The id of the one it is in, if it says so.
        current: Option<String>,
    },
    /// The agent asks to do something. If allowed, it does it itself, with
    /// the rights of the person.
    Act(Request),
}

/// What the agent asks to do. All of it is here, in the words of the agent,
/// which may not be true; the characters that cannot be seen, or that pass
/// for others, are written out. Secrets are not masked: what is hidden from
/// the person could be what matters. It is to show, not to keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The kind of thing it does.
    pub kind: Kind,
    /// Its title.
    pub title: String,
    /// What the tool is given, as JSON: the command, for example.
    pub input: Option<String>,
    /// What the agent shows with it: a text, a change.
    pub shown: Option<String>,
    /// The files it is about.
    pub places: Vec<Place>,
    /// Whether it can be allowed.
    pub once: Once,
}

/// A file an agent wants to work on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Its path, relative to the project when it is in the copy; as the
    /// agent gives it when it is not.
    pub path: String,
    /// The file it really is, when a link leads there: to show with the
    /// path, which then says nothing of what is read or written.
    pub leads: Option<String>,
    /// Whether it is in the copy, links followed.
    pub inside: bool,
    /// Whether it is [private](crate::is_private), by its path or by the
    /// file it really is.
    pub private: bool,
}

/// Whether a request can be allowed this one time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Once {
    /// It can.
    Offered,
    /// No: the agent offers only a permission for good, which VYRON does
    /// not give, or several ones that VYRON cannot tell apart.
    NotOffered,
    /// No: it is too long to be shown whole.
    TooLong,
    /// No: the agent does not say what it is, or said it in a message that
    /// was not read, or of a tool that VYRON let go of.
    Unknown,
}

/// A tool the agent uses, as it says it: to show, its secrets masked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Its name for the agent: what comes with the same one replaces it.
    pub id: String,
    /// What it does.
    pub title: String,
    /// The kind of thing it does.
    pub kind: Kind,
    /// Where it is.
    pub status: Status,
    /// What it was given, shortened.
    pub input: Option<String>,
    /// The text it gave, shortened.
    pub detail: Option<String>,
    /// The files it works on, the first ones: relative to the project when
    /// they are in the copy.
    pub paths: Vec<String>,
}

/// What comes from the turn while it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// The copy is made: how many files it has, and what it leaves out.
    Copied(usize, Vec<Left>),
    /// The agent says something.
    Said(String),
    /// The agent thinks something.
    Thought(String),
    /// It uses a tool, or there is more to say of one.
    Tool(Step),
    /// It is in this mode, one of [`External::asks`]: told before the
    /// request is sent, and again when it goes to another one of them.
    Mode(Mode),
    /// It waits for the person.
    Question(Question),
    /// Nobody answered the question of this number in time: it was refused.
    Unanswered(u64),
    /// The turn is over, in every case, and the agent is gone. Nothing comes
    /// after.
    End(Box<Ended>),
}

/// What a turn leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// How it ended.
    pub outcome: Outcome,
    /// What the agent changed in its copy, to [review](crate::review):
    /// nothing is written, whatever the outcome.
    pub changes: Vec<Change>,
    /// What is proved of them: VYRON sees none of the tests of an external
    /// agent. `None` when nothing was started.
    pub verdict: Option<Verdict>,
    /// What else the person is told of the copy.
    pub back: Back,
    /// How many tools it used past those shown.
    pub more_tools: usize,
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The agent ended it: why.
    Answered(Stop),
    /// The person stopped it.
    Stopped,
    /// The person opened another project, or no longer trusts this one: it
    /// was not started, or was stopped at once.
    NotTrusted,
    /// There is no copy, and nothing was started: why.
    NoCopy(Problem),
    /// The program could not be started: why.
    NotStarted(String),
    /// Nobody signed in to the agent: the names of the ways it offers.
    SignInNeeded(Vec<String>),
    /// It speaks another version of the protocol: which. Nothing was sent
    /// to it.
    WrongVersion(i64),
    /// It could not be put in the mode of this name, in which it asks before
    /// it acts: nothing was sent to it.
    ModeNotSet(String),
    /// It went to the mode of this name, in which it is not known to ask, and
    /// was stopped at once.
    ModeLeft(String),
    /// It never asks, and the person did not want it so: nothing was sent
    /// to it.
    NotWanted,
    /// It did not answer in this time.
    Silent(Duration),
    /// It answered with an error: its words, ready to be shown.
    Failed(String),
    /// It stopped by itself, or writes something else than the protocol.
    Crashed {
        /// Why nothing more could come.
        why: Broken,
        /// Its last lines, ready to be shown.
        last: String,
    },
}

/// Does one turn, and sends what comes of it: [`Update::End`] last, always.
///
/// `cancel` stops it: the agent is told, what it waited for is refused, and
/// a few seconds later it is gone. `leash` stops the agent at once, for a
/// window that closes; it serves one turn. When nobody holds the other end of `answers`, all is
/// refused.
pub fn run(
    task: &ExternalTask,
    cancel: &AtomicBool,
    leash: &Leash,
    answers: &Receiver<Answer>,
    send: impl FnMut(Update),
) {
    run_within(task, LIMITS, cancel, leash, answers, send);
}

fn run_within(
    task: &ExternalTask,
    limits: Limits,
    cancel: &AtomicBool,
    leash: &Leash,
    answers: &Receiver<Answer>,
    mut send: impl FnMut(Update),
) {
    let mut ended = Ended {
        outcome: Outcome::Stopped,
        changes: Vec::new(),
        verdict: None,
        back: Back::default(),
        more_tools: 0,
    };
    match prepare(task, limits, cancel) {
        Err(outcome) => ended.outcome = outcome,
        Ok(copy) => {
            send(Update::Copied(copy.files(), copy.left().to_vec()));
            // The agent is gone once this is over: nothing moves any more in
            // the copy.
            (ended.outcome, ended.more_tools) =
                talk(task, &copy, cancel, leash, answers, &mut send);
            (ended.changes, ended.back) = copy.bring_back();
            let seen = Witness::default();
            let mut of = verdict::of(copy.root(), Where::Copy, &ended.changes, &seen);
            let forgotten = verdict::forgotten(task.folder.path(), &ended.changes);
            of.unchecked.extend(forgotten);
            ended.verdict = Some(of);
            // The copy goes away before the end is told.
        }
    }
    send(Update::End(Box::new(ended)));
}

/// Makes the copy, once the program is known to be there.
fn prepare(task: &ExternalTask, limits: Limits, cancel: &AtomicBool) -> Result<Aside, Outcome> {
    if !task.folder.may_run() {
        return Err(Outcome::NotTrusted);
    }
    let program = &task.agent.program;
    if !program.is_absolute() || !program.is_file() {
        let why = format!("{} is not the full path of a program", program.display());
        return Err(Outcome::NotStarted(why));
    }
    let project = task.folder.path();
    Aside::prepare(project, &task.place, &task.exclude, cancel, limits).map_err(|why| match why {
        Problem::Cancelled => Outcome::Stopped,
        why => Outcome::NoCopy(why),
    })
}

/// Starts the agent, does the turn with it, and stops it: how it ended, and
/// how many tools were not shown.
fn talk<S: FnMut(Update)>(
    task: &ExternalTask,
    copy: &Aside,
    cancel: &AtomicBool,
    leash: &Leash,
    answers: &Receiver<Answer>,
    send: S,
) -> (Outcome, usize) {
    let failed = |why: String| (Outcome::NotStarted(mask_text(&why)), 0);
    // As the disk has it: what the agent names is compared with it.
    let root = match copy.root().canonicalize() {
        Ok(root) => root,
        Err(e) => return failed(e.to_string()),
    };
    let Some(folder) = copy.root().to_str() else {
        return failed("the name of the project is not text".into());
    };
    let lent = task.lends.as_ref();
    let lent = lent.and_then(|l| lend::beside(l, task.folder.path(), copy, &task.exclude));
    let launch = launch(&task.agent, copy.root());
    // The copy took its time.
    if !task.folder.may_run() {
        return (Outcome::NotTrusted, 0);
    }
    let client = match Client::start(&launch, leash) {
        Ok(client) => client,
        Err(_) if cancel.load(Ordering::Relaxed) => return (Outcome::Stopped, 0),
        Err(e) => return failed(e.to_string()),
    };
    let start = Start {
        agent: &task.agent,
        folder: Some(&task.folder),
        patience: task.patience,
        root,
        cancel,
        leash,
        answers,
    };
    let mut talk = Talk::new(start, client, send);
    let words = brief(task, lent.is_some());
    let own = task.servers.iter();
    let own = own.filter_map(|server| server.for_agent(task.folder.path()));
    let servers: Vec<Server> = lent.into_iter().chain(own).collect();
    let outcome = match talk.turn(folder, &servers, &words) {
        Ok(stop) => Outcome::Answered(stop),
        // Stopped by its leash, it looks like a crash.
        Err(Outcome::Crashed { .. }) if cancel.load(Ordering::Relaxed) => Outcome::Stopped,
        Err(why) => why,
    };
    talk.give_up(&outcome);
    (outcome, talk.more_tools)
}

/// How an agent is started in this folder: a program with the variables of
/// VYRON, but for the secrets it was not left.
pub(crate) fn launch(agent: &External, folder: &Path) -> Launch {
    Launch {
        program: agent.program.clone(),
        args: agent.args.clone(),
        folder: folder.to_path_buf(),
        without: secret_variables(&agent.keep),
        with: Vec::new(),
        path: None,
    }
}

/// The names of these ways to sign in, ready to be shown.
fn names(ways: &[SignIn]) -> Vec<String> {
    ways.iter().map(|way| safe_line(&way.name)).collect()
}

/// The answer to a request of VYRON, with its number.
type Reply = (i64, Result<Value, Failure>);

/// A question that waits for the person.
struct Waiting {
    question: Question,
    /// What to answer to the agent, if it is the one that asks.
    to: Option<(Value, Permission)>,
    /// When it was shown.
    since: Option<Instant>,
}

/// A tool the agent told of.
struct Known {
    tool: Tool,
    /// Its title and what it shows, whole where [`Tool`] shortens them.
    said: Whole,
    /// What was last said of it to the person.
    step: Option<Step>,
    /// It is one of those shown.
    shown: bool,
    /// All the agent told of it is here. Otherwise it asks for something the
    /// person would not see.
    whole: bool,
}

/// What a question needs whole of a tool: what is past a question is left
/// out, for it cannot be allowed then.
#[derive(Default)]
struct Whole {
    title: Option<String>,
    shown: Option<String>,
}

impl Whole {
    /// Reads it from what the agent says of a tool, or keeps what it said
    /// before.
    fn read(tool: &Value, before: Whole) -> Whole {
        let most = |text: &str| short(text, MAX_QUESTION + 1);
        let content = tool["content"].as_array();
        Whole {
            title: tool["title"].as_str().map(most).or(before.title),
            shown: content.map(|c| most(&shown(c))).or(before.shown),
        }
    }
}

/// Words that come bit by bit. They are passed on whole: a secret cut in two
/// would not be seen.
#[derive(Default)]
struct Words {
    thought: bool,
    message: Option<String>,
    text: String,
}

/// What an agent just started works with.
struct Start<'a> {
    agent: &'a External,
    folder: Option<&'a TrustedFolder>,
    patience: Duration,
    root: PathBuf,
    cancel: &'a AtomicBool,
    leash: &'a Leash,
    answers: &'a Receiver<Answer>,
}

/// An agent at work.
struct Talk<'a, S: FnMut(Update)> {
    agent: &'a External,
    /// The project it works for: it is stopped once the person no longer
    /// trusts it. None when it is only [checked](check()): it has nothing of
    /// any project then.
    folder: Option<&'a TrustedFolder>,
    /// How long the person has to answer a question.
    patience: Duration,
    /// The folder it runs in, the copy for a turn, as the disk has it.
    root: PathBuf,
    cancel: &'a AtomicBool,
    leash: &'a Leash,
    answers: &'a Receiver<Answer>,
    client: Client,
    send: S,
    /// The name of the session.
    session: Option<String>,
    /// The number of the request to do the task, while it is not answered.
    prompt: Option<i64>,
    /// The mode the agent last said it is in.
    mode: Option<String>,
    /// The modes it offers, their names ready to be shown.
    modes: Vec<Mode>,
    /// The mode the person was last told of.
    told_mode: Option<String>,
    /// The agent is in a mode that asks, and is stopped if it leaves it.
    watched: bool,
    /// The number of the last question.
    asked: u64,
    /// The questions, the one that is shown first.
    waiting: VecDeque<Waiting>,
    /// What the person said of an agent that never asks.
    agreed: Option<bool>,
    /// The requests allowed as often as they come.
    always: Vec<Request>,
    tools: HashMap<String, Known>,
    shown_tools: usize,
    more_tools: usize,
    /// The tools whose details are not kept: nothing they ask is allowed.
    let_go: HashSet<String>,
    /// Something was told that is not known, nor of which tool.
    missed: bool,
    words: Words,
    /// The characters the agent may still say.
    room: usize,
}

/// An answer that is not one of the protocol.
fn unread() -> Outcome {
    Outcome::Crashed {
        why: End::NotTheProtocol,
        last: String::new(),
    }
}

impl<'a, S: FnMut(Update)> Talk<'a, S> {
    /// The talk with an agent just started, before anything was said.
    fn new(start: Start<'a>, client: Client, send: S) -> Talk<'a, S> {
        Talk {
            agent: start.agent,
            folder: start.folder,
            patience: start.patience,
            root: start.root,
            cancel: start.cancel,
            leash: start.leash,
            answers: start.answers,
            client,
            send,
            session: None,
            prompt: None,
            mode: None,
            modes: Vec::new(),
            told_mode: None,
            watched: false,
            asked: 0,
            waiting: VecDeque::new(),
            agreed: None,
            always: Vec::new(),
            tools: HashMap::new(),
            shown_tools: 0,
            more_tools: 0,
            let_go: HashSet::new(),
            missed: false,
            words: Words::default(),
            room: MAX_WORDS,
        }
    }

    /// The whole turn, up to the answer of the agent to these words. It never
    /// signs in: that may open a browser or keep a key, and is done only on
    /// a click, by a [check](check()).
    fn turn(&mut self, folder: &str, lent: &[Server], words: &str) -> Result<Stop, Outcome> {
        let agent = self.hello(TO_PRESENT)?;
        let session = self.open(folder, lent, &agent, TO_START)?;
        self.set_mode(&session)?;

        let prompt = session::prompt(&session.id, words);
        let id = self.client.ask(method::PROMPT, prompt, None);
        self.prompt = Some(id);
        let done = match self.answer_to(id) {
            Err(Outcome::SignInNeeded(_)) => {
                return Err(Outcome::SignInNeeded(names(&agent.sign_in)));
            }
            answer => answer?,
        };
        Ok(Stop::read(&done))
    }

    /// Says hello: who the agent is. One that speaks another version is an
    /// end.
    fn hello(&mut self, within: Duration) -> Result<Agent, Outcome> {
        let hello = self.ask(method::INITIALIZE, session::initialize(), Some(within))?;
        let agent = Agent::read(&hello).ok_or_else(unread)?;
        if agent.version != session::VERSION {
            return Err(Outcome::WrongVersion(agent.version));
        }
        Ok(agent)
    }

    /// Opens a session in this folder, with these servers, and takes in its
    /// modes.
    fn open(
        &mut self,
        folder: &str,
        lent: &[Server],
        agent: &Agent,
        within: Duration,
    ) -> Result<Session, Outcome> {
        let new = session::new_session(folder, lent);
        let new = match self.ask(method::NEW_SESSION, new, Some(within)) {
            Err(Outcome::SignInNeeded(_)) => {
                return Err(Outcome::SignInNeeded(names(&agent.sign_in)));
            }
            answer => answer?,
        };
        let session = Session::read(&new).ok_or_else(unread)?;
        self.session = Some(session.id.clone());
        self.take_modes(&session);
        Ok(session)
    }

    /// Takes in the modes the agent offers, ready to be shown, and the one
    /// it is in.
    fn take_modes(&mut self, session: &Session) {
        let modes = session.modes.iter().flat_map(|m| &m.all);
        let modes = modes.map(|m| Mode {
            id: m.id.clone(),
            name: safe_line(&m.name),
            about: m.about.as_deref().map(safe_line),
        });
        self.modes = modes.collect();
        // What it said meanwhile is newer than its first answer.
        let first = session.modes.as_ref().map(|m| m.current.clone());
        self.mode = self.mode.take().or(first);
    }

    /// The first mode that asks among those the agent offers in this session.
    fn asking(&self, session: &Session) -> Option<&'a String> {
        let offered = |mode: &&String| session.set_mode(mode).is_some();
        self.agent.asks.iter().find(offered)
    }

    /// Puts the agent in a mode that asks, or asks the person when it has
    /// none. The request is not sent unless this goes well.
    fn set_mode(&mut self, session: &Session) -> Result<(), Outcome> {
        let Some(mode) = self.asking(session) else {
            return self.agree(About::NeverAsks {
                modes: self.modes.clone(),
                current: self.mode.clone(),
            });
        };
        if self.mode.as_ref() != Some(mode)
            && let Some((method, params)) = session.set_mode(mode)
        {
            self.mode = None;
            let name = self.mode_of(mode).name;
            let not_set = || Outcome::ModeNotSet(name.clone());
            let answer = match self.ask(method, params, Some(TO_SET_MODE)) {
                Err(Outcome::Failed(_) | Outcome::Silent(_)) => return Err(not_set()),
                answer => answer?,
            };
            if !session.is_set(mode, &answer) {
                return Err(not_set());
            }
            // It may have said since that it is in another one.
            if self.mode.get_or_insert_with(|| mode.clone()) != mode {
                return Err(not_set());
            }
        }
        self.watched = true;
        self.tell_mode();
        Ok(())
    }

    /// The mode of this id, by the name the agent gives it: the one the person
    /// chose it by. By its id if the agent never named it.
    fn mode_of(&self, id: &str) -> Mode {
        let mut named = self.modes.iter().filter(|m| !m.name.trim().is_empty());
        let known = named.find(|m| m.id == id).cloned();
        known.unwrap_or_else(|| Mode {
            id: id.to_owned(),
            name: safe_line(&short(id, MAX_INPUT)),
            about: None,
        })
    }

    /// Tells the person of the mode that asks the agent is in, once.
    fn tell_mode(&mut self) {
        let asks = &self.agent.asks;
        let Some(id) = self.mode.as_ref().filter(|mode| asks.contains(mode)) else {
            return;
        };
        if !self.watched || self.told_mode.as_ref() == Some(id) {
            return;
        }
        let mode = self.mode_of(id);
        self.told_mode = Some(mode.id.clone());
        (self.send)(Update::Mode(mode));
    }

    /// Stops the agent if it is no longer in a mode that asks; tells of the
    /// one it is in otherwise.
    fn check_mode(&mut self) -> Result<(), Outcome> {
        let asks = &self.agent.asks;
        match &self.mode {
            Some(mode) if self.watched && !asks.contains(mode) => {
                // Not told and waited for: it could act in the meantime.
                self.leash.kill();
                Err(Outcome::ModeLeft(self.mode_of(mode).name))
            }
            _ => {
                self.tell_mode();
                Ok(())
            }
        }
    }

    /// Asks the person something the agent did not ask.
    fn agree(&mut self, about: About) -> Result<(), Outcome> {
        self.question(about, None);
        loop {
            match self.agreed {
                Some(true) => return Ok(()),
                Some(false) => return Err(Outcome::NotWanted),
                // Nothing else was asked: no answer can come.
                None => drop(self.next()?),
            }
        }
    }

    fn ask(
        &mut self,
        method: &str,
        params: Value,
        within: Option<Duration>,
    ) -> Result<Value, Outcome> {
        let id = self.client.ask(method, params, within);
        self.answer_to(id)
    }

    /// Goes on until the answer to this request.
    fn answer_to(&mut self, id: i64) -> Result<Value, Outcome> {
        self.answer_while(id, || {})
    }

    /// The same, doing this again and again in the meantime.
    fn answer_while(&mut self, id: i64, mut each: impl FnMut()) -> Result<Value, Outcome> {
        loop {
            each();
            let Some((of, result)) = self.next()? else {
                continue;
            };
            if of != id {
                continue;
            }
            if self.prompt == Some(id) {
                self.prompt = None;
            }
            match result {
                Ok(value) => return Ok(value),
                // The end comes next, and says why.
                Err(Failure::Stopped) => {}
                Err(Failure::TimedOut(within)) => return Err(Outcome::Silent(within)),
                Err(Failure::TooLarge) => {
                    return Err(Outcome::Crashed {
                        why: End::TooLarge,
                        last: String::new(),
                    });
                }
                Err(Failure::Refused { code, .. }) if code == SIGN_IN_NEEDED => {
                    return Err(Outcome::SignInNeeded(Vec::new()));
                }
                Err(Failure::Refused {
                    code,
                    message,
                    detail,
                }) => {
                    // Once a session is open, it speaks the version asked for.
                    if code == WRONG_VERSION
                        && self.session.is_none()
                        && let Some(version) = detail.as_deref().and_then(session::spoken)
                    {
                        return Err(Outcome::WrongVersion(version));
                    }
                    let words: Vec<_> = std::iter::once(message).chain(detail).collect();
                    return Err(Outcome::Failed(safe(&words.join("\n"))));
                }
            }
        }
    }

    /// Does the next thing there is to do, waiting for it a moment. Gives
    /// the answers to the requests of VYRON.
    fn next(&mut self) -> Result<Option<Reply>, Outcome> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Outcome::Stopped);
        }
        if self.folder.is_some_and(|folder| !folder.may_run()) {
            return Err(Outcome::NotTrusted);
        }
        self.hear();
        match self.client.next(CHECK) {
            Some(Incoming::Answer { id, result }) => return Ok(Some((id, result))),
            Some(Incoming::Request { id, method, params }) => self.asked(id, &method, &params),
            Some(Incoming::Notice { method, params }) if method == method::UPDATE => {
                self.told(&params)?;
            }
            Some(Incoming::Notice { .. }) => {}
            Some(Incoming::End { why, last }) => {
                let last = safe(&last);
                return Err(Outcome::Crashed { why, last });
            }
            // Nothing came, or nothing will: the end was given before.
            None if self.client.is_ended() => {
                return Err(Outcome::Crashed {
                    why: End::Stopped,
                    last: String::new(),
                });
            }
            None => {}
        }
        Ok(None)
    }

    /// Takes in what the agent tells of its work.
    fn told(&mut self, params: &Value) -> Result<(), Outcome> {
        if params.is_null() {
            // Too heavy to be read: it may have said more of any tool.
            self.missed = true;
            for known in self.tools.values_mut() {
                known.whole = false;
            }
        }
        let Some((session, update)) = session::update(params) else {
            return Ok(());
        };
        // It may tell of the mode before VYRON has read the answer that
        // names the session; the rest is of a session asked for.
        if self.session.as_ref().is_some_and(|own| *own != session) {
            return Ok(());
        }
        match update {
            session::Update::Said { text, message } => self.say(false, message, &text),
            session::Update::Thought(text) => self.say(true, None, &text),
            session::Update::Tool(tool) => {
                self.tool(*tool, &params["update"]);
            }
            session::Update::Mode(mode) => {
                self.mode = Some(mode);
                self.check_mode()?;
            }
            session::Update::Other => {}
        }
        Ok(())
    }

    /// Takes in a piece of what the agent says or thinks.
    fn say(&mut self, thought: bool, message: Option<String>, text: &str) {
        if self.words.thought != thought || self.words.message != message {
            self.flush();
        }
        self.words.thought = thought;
        self.words.message = message;
        if self.room == 0 {
            return;
        }
        let count = text.chars().count();
        self.words.text.push_str(&short(text, self.room));
        self.room = self.room.saturating_sub(count);
    }

    /// Passes on what the agent said so far.
    fn flush(&mut self) {
        let words = std::mem::take(&mut self.words);
        let text = words.text.trim();
        if text.is_empty() {
            return;
        }
        let text = mask_text(text);
        (self.send)(if words.thought {
            Update::Thought(text)
        } else {
            Update::Said(text)
        });
    }

    /// Takes in what the agent tells of a tool; `raw` is all it says.
    fn tool(&mut self, tool: Tool, raw: &Value) {
        let id = tool.id.clone();
        let mut known = match self.tools.remove(&id) {
            Some(mut known) => {
                known.tool.take(tool);
                known
            }
            None if self.let_go.contains(&id) => return,
            None => {
                let new = raw["sessionUpdate"] == "tool_call";
                let shown = self.shown_tools < MAX_TOOLS;
                if shown {
                    self.shown_tools += 1;
                    // What it said before comes before.
                    self.flush();
                } else {
                    self.more_tools += usize::from(new);
                    if self.tools.len() >= MAX_TOOLS + MAX_UNSHOWN {
                        return self.forget(id);
                    }
                }
                Known {
                    tool,
                    said: Whole::default(),
                    step: None,
                    shown,
                    // More of one that was not told of: it was missed.
                    whole: new || !self.missed,
                }
            }
        };
        let over = matches!(known.tool.status, Some(Status::Done | Status::Failed));
        if !known.shown && over {
            return self.forget(id);
        }
        known.said = Whole::read(raw, known.said);
        if known.shown {
            let mut step = self.step(&known.tool);
            if let Some(before) = &known.step {
                step.input = step.input.or_else(|| before.input.clone());
            }
            if known.step.as_ref() != Some(&step) {
                (self.send)(Update::Tool(step.clone()));
                known.step = Some(step);
            }
        }
        if over {
            // It asks nothing any more: a whole file may be in there.
            known.tool.input = None;
            known.said = Whole::default();
            known.whole = false;
        }
        self.tools.insert(id, known);
    }

    /// Keeps of a tool only that its details are not known.
    fn forget(&mut self, id: String) {
        if self.let_go.len() < MAX_LET_GO {
            self.let_go.insert(id);
        } else {
            self.missed = true;
        }
    }

    /// A tool, as it is shown.
    fn step(&self, tool: &Tool) -> Step {
        let input = tool.input.as_ref().map(pretty);
        let paths = tool.paths();
        Step {
            id: tool.id.clone(),
            title: mask_text(&from_the_root(
                &self.root,
                tool.title.as_deref().unwrap_or_default(),
            )),
            kind: tool.kind.unwrap_or(Kind::Other),
            status: tool.status.unwrap_or(Status::Pending),
            input: input.map(|text| short(&mask_text(&text), MAX_INPUT)),
            detail: tool.detail.as_deref().map(mask_text),
            paths: (paths.iter().take(MAX_PATHS))
                .map(|path| {
                    inside(&self.root, path).unwrap_or_else(|| vyron_core::paths::readable(path))
                })
                .collect(),
        }
    }

    /// Answers something the agent asks, or passes it on to the person.
    fn asked(&mut self, id: Value, method: &str, params: &Value) {
        if method != method::PERMISSION {
            // VYRON lends neither its files nor its terminals.
            let why = "VYRON does not offer this";
            return self.client.refuse(id, UNKNOWN_METHOD, why);
        }
        let own =
            |p: &Permission| self.prompt.is_some() && Some(&p.session) == self.session.as_ref();
        let Some(mut permission) = Permission::read(params).filter(own) else {
            return self.client.answer(id, session::cancelled());
        };
        // It often names a tool, having told before what it does.
        let mut said = Whole::read(&params["toolCall"], Whole::default());
        let mut whole = !self.missed && !self.let_go.contains(&permission.tool.id);
        if let Some(known) = self.tools.get(&permission.tool.id) {
            whole = known.whole;
            let mut tool = known.tool.clone();
            tool.take(permission.tool);
            permission.tool = tool;
            said.title = said.title.or_else(|| known.said.title.clone());
            said.shown = said.shown.or_else(|| known.said.shown.clone());
        }
        let paths = permission.tool.paths();
        let may = |p: &PathBuf| crate::rule::may_propose(inside(&self.root, p).is_some());
        let in_copy = !paths.is_empty() && paths.iter().all(may);
        // The review comes after: a question now would be one too many.
        if permission.tool.kind == Some(Kind::Edit)
            && whole
            && in_copy
            && let Some(allow) = permission.allow()
        {
            return self.client.answer(id, allow);
        }
        if self.waiting.len() >= MAX_QUESTIONS {
            return self.client.answer(id, permission.refuse());
        }
        let mut request = request(&self.root, &permission, &paths, &said);
        if !whole && request.once == Once::Offered {
            request.once = Once::Unknown;
        }
        self.flush();
        self.question(About::Act(request), Some((id, permission)));
    }

    /// Adds a question to those that wait.
    fn question(&mut self, about: About, to: Option<(Value, Permission)>) {
        self.asked += 1;
        let question = Question {
            number: self.asked,
            about,
        };
        self.waiting.push_back(Waiting {
            question,
            to,
            since: None,
        });
        self.show();
    }

    /// Shows the first question that waits, once those already allowed are
    /// answered.
    fn show(&mut self) {
        while let Some(first) = self.waiting.front_mut() {
            if first.since.is_some() {
                return;
            }
            let known = matches!(&first.question.about, About::Act(r) if self.always.contains(r));
            if !known {
                first.since = Some(Instant::now());
                return (self.send)(Update::Question(first.question.clone()));
            }
            self.settle(Approval::Once);
        }
    }

    /// Takes in what the person answered.
    fn hear(&mut self) {
        loop {
            let shown = self.waiting.front().map(|w| (w.question.number, w.since));
            match self.answers.try_recv() {
                Ok(answer) => {
                    // Another number: a click that came too late.
                    if shown.is_some_and(|(number, _)| number == answer.question) {
                        self.settle(answer.approval);
                        self.show();
                    }
                }
                Err(TryRecvError::Empty) => {
                    if let Some((number, Some(since))) = shown
                        && since.elapsed() >= self.patience
                    {
                        self.settle(Approval::Refused);
                        (self.send)(Update::Unanswered(number));
                        self.show();
                    }
                    return;
                }
                // Nobody will answer any more.
                Err(TryRecvError::Disconnected) => {
                    while !self.waiting.is_empty() {
                        self.settle(Approval::Refused);
                    }
                    return;
                }
            }
        }
    }

    /// Gives the first question that waits its answer.
    fn settle(&mut self, approval: Approval) {
        let Some(waiting) = self.waiting.pop_front() else {
            return;
        };
        let yes = approval != Approval::Refused;
        let (About::Act(request), Some((id, permission))) = (waiting.question.about, waiting.to)
        else {
            self.agreed = Some(yes);
            return;
        };
        let allow = permission
            .allow()
            .filter(|_| yes && request.once == Once::Offered);
        if allow.is_some() && approval == Approval::Always {
            self.always.push(request);
        }
        let answer = allow.unwrap_or_else(|| permission.refuse());
        self.client.answer(id, answer);
    }

    /// Ends the turn: answers what waits, lets the agent give up what it
    /// does if it still works, and passes on its last words.
    fn give_up(&mut self, why: &Outcome) {
        if let (Some(prompt), Some(session)) = (self.prompt, &self.session)
            && *why == Outcome::Stopped
            && !self.leash.is_stopped()
        {
            self.client.tell(method::CANCEL, session::cancel(session));
            self.answer_all();
            let start = Instant::now();
            // Looked at each time: an agent that still writes always has
            // something to read.
            while let Some(left) = TO_GIVE_UP.checked_sub(start.elapsed()) {
                match self.client.next(left) {
                    Some(Incoming::Answer { id, .. }) if id == prompt => break,
                    Some(Incoming::Answer { .. }) => {}
                    Some(Incoming::Request { id, method, .. }) => {
                        if method == method::PERMISSION {
                            self.client.answer(id, session::cancelled());
                        } else {
                            let why = "The person stopped it";
                            self.client.refuse(id, UNKNOWN_METHOD, why);
                        }
                    }
                    // The mode does not matter any more.
                    Some(Incoming::Notice { method, params }) => {
                        if method == method::UPDATE {
                            self.watched = false;
                            let _ = self.told(&params);
                        }
                    }
                    Some(Incoming::End { .. }) | None => break,
                }
            }
        }
        self.answer_all();
        self.flush();
    }

    /// Tells the agent that nothing it asked will be allowed.
    fn answer_all(&mut self) {
        for (id, _) in self.waiting.drain(..).filter_map(|w| w.to) {
            self.client.answer(id, session::cancelled());
        }
    }
}

/// The title of a step, where the files of the copy are named from its root:
/// the place of the copy would fill the line. Some agents leave the first
/// `/` out. A question is shown as the agent asks it.
fn from_the_root(root: &Path, title: &str) -> String {
    let root = vyron_core::paths::readable(root);
    let mut title = title.to_owned();
    for root in [root.as_str(), root.trim_start_matches('/')] {
        for end in ['/', '\\'] {
            title = title.replace(&format!("{root}{end}"), "");
        }
    }
    title
}

/// A request of an agent, for the person.
fn request(root: &Path, permission: &Permission, paths: &[PathBuf], said: &Whole) -> Request {
    let tool = &permission.tool;
    let mut room = MAX_QUESTION;
    let mut whole = paths.len() <= MAX_PLACES;
    let mut take = |text: &str| {
        let count = text.chars().count();
        whole &= count <= room;
        let taken = revealed(&short(text, room));
        room = room.saturating_sub(count);
        taken
    };
    let title = take(said.title.as_deref().unwrap_or_default());
    let input = tool.input.as_ref().map(|input| take(&pretty(input)));
    let shown = said.shown.as_deref().filter(|text| !text.is_empty());
    let shown = shown.map(&mut take);
    let places = paths.iter().take(MAX_PLACES).map(|path| {
        let given = path.display().to_string();
        let mut private = crate::is_private(&given);
        let (shown, leads, inside) = match inside(root, path) {
            Some(path) => (path, None, true),
            None => (given, leads(root, path), false),
        };
        private |= crate::is_private(leads.as_ref().unwrap_or(&shown));
        Place {
            path: take(&shown),
            leads: leads.map(|path| take(&path)),
            inside,
            private,
        }
    });
    let places: Vec<Place> = places.collect();
    // Its kind alone says nothing: "run a command", which one?
    let blank = |text: &Option<String>| text.as_ref().is_none_or(|t| t.trim().is_empty());
    let empty = match &tool.input {
        Some(Value::Object(fields)) => fields.is_empty(),
        Some(Value::Array(items)) => items.is_empty(),
        _ => blank(&input),
    };
    let unknown = title.trim().is_empty() && empty && blank(&shown) && places.is_empty();
    Request {
        kind: tool.kind.unwrap_or(Kind::Other),
        title,
        input,
        shown,
        places,
        once: if permission.allow().is_none() {
            Once::NotOffered
        } else if unknown {
            Once::Unknown
        } else if whole {
            Once::Offered
        } else {
            Once::TooLong
        },
    }
}

/// What a tool shows, in text.
fn shown(content: &[Value]) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let texts = content.iter().map(|item| match item["type"].as_str() {
        Some("content") if item["content"]["text"].is_string() => text(&item["content"]["text"]),
        Some("diff") => format!(
            "{}\n--- before\n{}\n+++ after\n{}",
            text(&item["path"]),
            text(&item["oldText"]),
            text(&item["newText"])
        ),
        _ => pretty(item),
    });
    texts.collect::<Vec<_>>().join("\n")
}

/// JSON for a person; a text alone, as it is.
fn pretty(value: &Value) -> String {
    match value.as_str() {
        Some(text) => text.to_owned(),
        None => format!("{value:#}"),
    }
}

/// Words of the agent, to be shown as its own: their secrets masked, and what
/// cannot be seen in them written out.
pub(crate) fn safe(text: &str) -> String {
    revealed(&mask_text(text))
}

/// A name or a sentence of the agent, for a line where VYRON speaks too: with
/// line ends, it could look like a sentence of VYRON.
pub(crate) fn safe_line(text: &str) -> String {
    let ends = |c: char| {
        matches!(
            c,
            '\n' | '\u{000B}' | '\u{000C}' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
    };
    let masked = mask_text(text);
    let lines = masked.split(ends).map(str::trim);
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    revealed(&lines.join(" "))
}

/// A text with the characters that cannot be seen written out, and the
/// letters that pass for others marked.
fn revealed(text: &str) -> String {
    let mut lookalikes: HashMap<usize, Vec<usize>> = HashMap::new();
    for (line, column, _, kind) in unicode::check(text) {
        if matches!(kind, unicode::Kind::Lookalike(_)) {
            lookalikes.entry(line).or_default().push(column);
        }
    }
    let lines = text.split('\n').enumerate().map(|(i, line)| {
        let columns = lookalikes.get(&i).map_or(&[][..], Vec::as_slice);
        unicode::marked(line, columns)
    });
    let text = lines.collect::<Vec<_>>().join("\n");
    // Rarer ones, that no text of a command needs: those that mark a letter
    // without a shape of their own, an empty cell, letters of a tag.
    let unseen = |c: char| {
        matches!(c, '\u{034F}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180D}'
            | '\u{2061}'..='\u{2064}' | '\u{206A}'..='\u{206F}' | '\u{2800}'
            | '\u{FE00}'..='\u{FE0F}' | '\u{FFF9}'..='\u{FFFB}'
            | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
    };
    if !text.contains(unseen) {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if unseen(c) {
            out.push_str(&format!("⟦U+{:04X}⟧", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// The path of a file in the copy, relative to it, with `/`. None when it
/// is elsewhere, through a link too, or when it cannot be told: `root` is
/// the copy, as the disk has it.
fn inside(root: &Path, path: &Path) -> Option<String> {
    // The agent may work in a folder of the copy: from where a relative path
    // starts is not known.
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    let full = on_disk(path)?;
    let parts: Option<Vec<&str>> = (full.strip_prefix(root).ok()?.iter())
        .map(|part| part.to_str())
        .collect();
    Some(parts?.join("/")).filter(|path| !path.is_empty())
}

/// The full path a path that is not in the copy leads to, when it is not
/// the one it says. None too when it cannot be told.
fn leads(root: &Path, path: &Path) -> Option<String> {
    // The agent was started in the copy: a relative path most likely starts
    // there.
    let said = root.join(path);
    let full = on_disk(&said)?;
    let full = unmarked(&full);
    (full != unmarked(&said)).then(|| full.display().to_string())
}

/// The path of a file as the disk has it, all links followed, whether the
/// file is there yet or not. None when it cannot be told.
fn on_disk(path: &Path) -> Option<PathBuf> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let missing = |e: &std::io::Error| matches!(e.kind(), NotFound | NotADirectory);
    let mut path = path.to_owned();
    for _ in 0..MAX_LINKS {
        // The part that is there, no link followed yet: one that leads
        // nowhere is there too, and leads somewhere once it is written to.
        let mut there = path.as_path();
        let mut rest: Vec<&OsStr> = Vec::new();
        loop {
            match std::fs::symlink_metadata(there) {
                Ok(_) => break,
                Err(e) if missing(&e) => {
                    rest.push(there.file_name()?);
                    there = there.parent()?;
                }
                Err(_) => return None,
            }
        }
        let mut full = match there.canonicalize() {
            Ok(full) => full,
            // A link to a file that is not there: where it would be made.
            Err(e) if missing(&e) => {
                let folder = there.parent()?.canonicalize().ok()?;
                let mut next = folder.join(std::fs::read_link(there).ok()?);
                next.extend(rest.into_iter().rev());
                path = next;
                continue;
            }
            Err(_) => return None,
        };
        full.extend(rest.into_iter().rev());
        return Some(full);
    }
    None
}

/// The variables of VYRON kept from the agent: those that hold a secret, by
/// their name or by their value, but the ones to `keep`.
pub(crate) fn secret_variables(keep: &[String]) -> Vec<String> {
    let same = |a: &str, b: &str| {
        // Windows does not tell `Path` from `PATH`.
        if cfg!(windows) {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    std::env::vars_os()
        .map(|(name, value)| (name.to_string_lossy().into_owned(), value))
        .filter(|(name, value)| holds_secret(name, &value.to_string_lossy()))
        .map(|(name, _)| name)
        .filter(|name| !keep.iter().any(|kept| same(kept, name)))
        .collect()
}

/// Whether a variable holds a secret. Wider than for the commands of the
/// agent of VYRON: a whole program would send it anywhere, and the caller
/// can name those it needs.
fn holds_secret(name: &str, value: &str) -> bool {
    const PARTS: [&str; 11] = [
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "PASSPHRASE",
        "SECRET",
        "CREDENTIAL",
        "APIKEY",
        "AUTHORIZATION",
        "BEARER",
        "COOKIE",
        "JWT",
    ];
    const ENDS: [&str; 5] = ["PASS", "_PAT", "_AUTH", "_DSN", "_CREDS"];
    let upper = name.to_ascii_uppercase();
    crate::private_variable(name)
        || PARTS.iter().any(|part| upper.contains(part))
        // The program that asks for a password holds none.
        || (ENDS.iter().any(|end| upper.ends_with(end)) && !upper.ends_with("ASKPASS"))
        || upper == "AUTH"
        || holds_password(value)
        || mask_text(value) != value
        || {
            let line = format!("{name}={value}");
            mask_text(&line) != line
        }
}

/// Whether a value gives a password as addresses and connections do, even
/// one too short or too plain to be masked in a text.
fn holds_password(value: &str) -> bool {
    // `scheme://user:password@host`, the user being often left out.
    let in_address = value.split("://").skip(1).any(|rest| {
        let mut parts = rest.split(|c: char| c.is_whitespace() || "/?#\"'".contains(c));
        (parts.next().unwrap_or_default().rsplit_once('@'))
            .and_then(|(who, _)| who.split_once(':'))
            .is_some_and(|(_, password)| !password.is_empty())
    });
    // `user:password@tcp(host)/base`, without a scheme.
    let alone = value.split_once('@').is_some_and(|(who, _)| {
        let plain = |text: &str| !text.is_empty() && !text.contains(['/', '\\', ' ', ':']);
        who.split_once(':')
            .is_some_and(|(user, password)| plain(user) && plain(password))
    });
    // `Server=db;User Id=nora;Password=…`.
    const NAMES: [&str; 6] = [
        "password",
        "passwd",
        "pwd",
        "secret",
        "accountkey",
        "sharedaccesskey",
    ];
    let lower = value.to_lowercase();
    let mut pieces = lower.split('=').peekable();
    let mut named = false;
    while let Some(before) = pieces.next() {
        if let Some(after) = pieces.peek() {
            let given =
                !after.trim_start().is_empty() && !after.trim_start().starts_with([';', '&']);
            named |= given && NAMES.iter().any(|name| before.trim_end().ends_with(name));
        }
    }
    in_address || alone || named
}

/// The first file of the project an agent would start with, by its path in
/// it: its program, or a file one of its arguments names. A folder cannot
/// supply the agent that works on it.
///
/// An argument counts when it leads to a file, or to a folder it names as a
/// path; what follows an `=` in it too. The root itself is not one when it is
/// named from where the agent runs (`.`): that is the copy. By its full path
/// it is the project, which the agent would then write to.
pub fn from_project(agent: &External, root: &Path) -> Option<String> {
    // As it was opened, and as the disk has it.
    let real = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    let under = |path: &Path| {
        let inside = (path.strip_prefix(root)).or_else(|_| path.strip_prefix(&real));
        inside.ok().map(Path::to_owned)
    };
    // As it is written, through the links of its folder, through its own.
    let find = |path: &Path| {
        let plain = !path.components().any(|part| part == Component::ParentDir);
        let written = plain.then(|| path.to_owned());
        let folder = path.parent().and_then(|dir| dir.canonicalize().ok());
        let there = folder
            .zip(path.file_name())
            .map(|(dir, name)| dir.join(name));
        let paths = [written, there, path.canonicalize().ok()];
        paths.iter().flatten().find_map(|path| under(path))
    };
    let shown = |path: &Path| {
        let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
        if parts.is_empty() {
            ".".to_owned()
        } else {
            parts.join("/")
        }
    };
    if let Some(program) = find(&agent.program) {
        return Some(shown(&program));
    }
    let words = agent.args.iter().flat_map(|arg| {
        let value = arg.split_once('=').map(|(_, value)| value);
        [Some(arg.as_str()), value].into_iter().flatten()
    });
    words.filter(|word| !word.is_empty()).find_map(|word| {
        // The agent runs in a copy of the root: its own paths start there.
        let path = root.join(word);
        let is_path = word.contains(std::path::is_separator);
        if !path.is_file() && !(is_path && path.is_dir()) {
            return None;
        }
        let inside = find(&path)?;
        let is_copy = inside.as_os_str().is_empty() && !Path::new(word).is_absolute();
        (!is_copy).then(|| shown(&inside))
    })
}

/// The arguments that look like a key or a password, by their places: they
/// would be written in the settings, which anybody using the computer may
/// read.
pub fn secret_arguments(args: &[String]) -> Vec<usize> {
    let mut found = Vec::new();
    let mut named = false;
    for (i, arg) in args.iter().enumerate() {
        // The value of `--token`, unless another option follows it.
        let value = named && !arg.is_empty() && !arg.starts_with('-');
        named = arg.starts_with('-') && !arg.contains('=') && names_a_secret(arg);
        // `--token=…`, or `NORA_KEY=…` for a program that sets a variable.
        let pieces: Vec<&str> = arg.split('=').collect();
        let given = (pieces.windows(2)).any(|p| !p[1].is_empty() && names_a_secret(p[0]));
        if value || given || holds_password(arg) || mask_text(arg) != *arg {
            found.push(i);
        }
    }
    found
}

/// Whether an option is named after a secret. One that says where the secret
/// is (`--api-key-env`) is not: that is the right way to give it.
fn names_a_secret(option: &str) -> bool {
    let mut name = String::from("_");
    let mut before = '_';
    for c in option.trim_start_matches('-').chars() {
        // `--apiKey` is `--api-key`.
        if c.is_ascii_uppercase() && before.is_ascii_lowercase() {
            name.push('_');
        }
        name.push(if c == '-' { '_' } else { c });
        before = c;
    }
    let upper = name.to_ascii_uppercase();
    // `--auth` says how to sign in, not with what.
    let elsewhere = ["_ENV", "_VAR", "_FILE", "_PATH", "_AUTH"];
    crate::private_variable(&name) && !elsewhere.iter().any(|end| upper.ends_with(end))
}

/// What the agent is told to do.
fn brief(task: &ExternalTask, lent: bool) -> String {
    let mut text = format!(
        "You work in a copy of the project of the person, made for this request: the folder you were started in. Stay in it, with paths in this folder only. The person reviews what you changed in it, and only what they accept is then written to the project.\n\nThe copy has no Git history, and not all the files of the project: those Git ignores (what was built, the dependencies installed), private ones (keys, passwords) and links were left out. Do not look for them elsewhere, and do not make them again unless the request is about them.\n\nAnswer in {}.\n\n",
        task.language
    );
    let missing =
        (task.place.away.as_ref()).map_or(0, |away| away.missing_from(task.folder.path()));
    if missing > 0 {
        let files = match missing {
            1 => "1 file of the project is".to_owned(),
            n => format!("{n} files of the project are"),
        };
        text.push_str(&format!(
            "{files} online only: missing from this copy, not from the project. Never make a file in the place of one: it would not be taken. If the request needs some, say which ones the person must download first.\n\n"
        ));
    }
    if lent {
        text.push_str("The editor lends you tools that only read, those of the server \"vyron\": the health of the project, its tests, its history, what the team wrote down, who knows a file, what uses a function. Ask them before you change what others rely on.\n\n");
    }
    // A secret said in one of these texts is hidden in the others.
    let mut known = veil::Known::default();
    let context = task.context.as_deref().unwrap_or_default();
    let words = task.before.iter().map(|turn| match turn {
        Turn::Person(words) | Turn::Agent(words) => words.as_str(),
    });
    for text in words.chain([context, &task.request]) {
        known.add(text, &Hidden::of(text));
    }
    let mut hide = |text: &str| known.hide(text, 0..text.len());
    let mut before = Vec::new();
    let mut room = MAX_BEFORE;
    for turn in task.before.iter().rev() {
        let (who, words) = match turn {
            Turn::Person(words) => ("The person", words),
            Turn::Agent(words) => ("You", words),
        };
        let said = format!("{who}: {}\n\n", hide(words));
        let count = said.chars().count();
        if count > room {
            before.push("(Earlier words were left out.)\n\n".to_owned());
            break;
        }
        room -= count;
        before.push(said);
    }
    if !before.is_empty() {
        text.push_str("What was said before:\n\n");
        text.extend(before.into_iter().rev());
    }
    if !context.is_empty() {
        text.push_str(&hide(context));
        text.push_str("\n\n");
    }
    text.push_str("Request:\n");
    text.push_str(&hide(&task.request));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for a test, empty, as the disk has it.
    fn folder(name: &str) -> PathBuf {
        let name = format!("vyron-agent-external-{}-{name}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn task(dir: &Path) -> ExternalTask {
        ExternalTask {
            agent: External {
                program: std::env::current_exe().unwrap(),
                // Never started; if it were, it would only list its tests.
                args: vec!["--list".into()],
                ..External::default()
            },
            folder: TrustedFolder::new(dir.join("shop"), Permit::new(true)).unwrap(),
            place: Store {
                folder: dir.join("copies"),
                away: None,
            },
            exclude: Vec::new(),
            request: "Fix the cart".into(),
            before: Vec::new(),
            context: None,
            language: "French".into(),
            patience: PATIENCE,
            lends: None,
            servers: Vec::new(),
        }
    }

    #[test]
    fn a_step_names_the_files_of_the_copy_from_its_root() {
        let (root, there) = match cfg!(windows) {
            true => (r"C:\copies\7\shop", r"C:\copies\7\shop\src\a.py"),
            false => ("/copies/7/shop", "/copies/7/shop/src/a.py"),
        };
        let short = |title: &str| from_the_root(Path::new(root), title);
        let name = if cfg!(windows) {
            r"src\a.py"
        } else {
            "src/a.py"
        };
        assert_eq!(short(there), name);
        assert_eq!(
            short(&format!("Read {there}: 12")),
            format!("Read {name}: 12")
        );
        assert_eq!(short("python3 -m unittest"), "python3 -m unittest");
        if !cfg!(windows) {
            // As one of them writes it.
            assert_eq!(short("copies/7/shop/src/a.py"), "src/a.py");
            assert_eq!(short("/copies/7/shop-2/a.py"), "/copies/7/shop-2/a.py");
        }
    }

    #[test]
    fn the_agent_is_told_what_its_copy_lacks() {
        let dir = folder("told");
        std::fs::create_dir(dir.join("shop")).unwrap();
        let mut task = task(&dir);
        let lacks = "missing from this copy, not from the project";
        assert!(!brief(&task, false).contains(lacks));
        for (files, told) in [
            (
                &["docs/a.md"][..],
                Some("1 file of the project is online only"),
            ),
            (
                &["docs/a.md", "b/c"],
                Some("2 files of the project are online only"),
            ),
            (&[], None),
        ] {
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            let away =
                vyron_filesystem::Away::new(&dir.join("shop"), &files, false, |name| name.into());
            task.place.away = Some(std::sync::Arc::new(away));
            let text = brief(&task, false);
            assert_eq!(text.contains(lacks), told.is_some(), "{text}");
            assert!(told.is_none_or(|told| text.contains(told)), "{text}");
            assert!(text.ends_with("Request:\nFix the cart"), "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_too_large_starts_nothing() {
        let dir = folder("large");
        std::fs::create_dir(dir.join("shop")).unwrap();
        for i in 0..3 {
            std::fs::write(dir.join(format!("shop/{i}.txt")), "text").unwrap();
        }
        let files = Limits { files: 2, ..LIMITS };
        let bytes = Limits { copy: 5, ..LIMITS };
        for (limits, why) in [(files, Problem::TooManyFiles), (bytes, Problem::TooLarge)] {
            let (_say, answers) = std::sync::mpsc::channel();
            let (go, leash) = (AtomicBool::new(false), Leash::default());
            let mut updates = Vec::new();
            run_within(&task(&dir), limits, &go, &leash, &answers, |u| {
                updates.push(u);
            });
            let [Update::End(ended)] = &updates[..] else {
                panic!("{updates:?}");
            };
            assert_eq!(ended.outcome, Outcome::NoCopy(why));
            assert!(!leash.is_stopped(), "nothing was started");
        }
        assert_eq!(std::fs::read_dir(dir.join("copies")).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_in_the_copy_is_looked_at_on_the_disk() {
        let dir = folder("inside");
        let copy = dir.join("copy");
        std::fs::create_dir_all(copy.join("src")).unwrap();
        std::fs::create_dir(dir.join("shop")).unwrap();
        std::fs::write(copy.join("src/a.rs"), "a").unwrap();
        let there = |path: &str| inside(&copy, &copy.join(path));
        assert_eq!(there("src/a.rs").as_deref(), Some("src/a.rs"));
        assert_eq!(there("new/b.rs").as_deref(), Some("new/b.rs"));
        assert_eq!(there(""), None, "the copy is no file");
        assert_eq!(there("../shop/a.rs"), None);
        assert_eq!(there("src/../../shop/a.rs"), None);
        assert_eq!(inside(&copy, Path::new("src/a.rs")), None);
        assert_eq!(inside(&copy, &dir.join("shop/a.rs")), None);
        assert_eq!(inside(&copy, &dir.join("copy2/a.rs")), None);
        assert_eq!(leads(&copy, &dir.join("shop/a.rs")), None);
        assert_eq!(leads(&copy, Path::new("src/a.rs")), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(dir.join("shop"), copy.join("out")).unwrap();
            symlink(dir.join("shop/new.rs"), copy.join("nowhere")).unwrap();
            symlink(copy.join("src"), copy.join("in")).unwrap();
            assert_eq!(there("out/a.rs"), None);
            assert_eq!(there("nowhere"), None, "it would be written there");
            assert_eq!(there("in/a.rs").as_deref(), Some("src/a.rs"));
            // Where they lead is told, the file being there or not.
            let to = |path: &str| leads(&copy, &copy.join(path));
            let shop = |path: &str| Some(dir.join(path).display().to_string());
            assert_eq!(to("out/a.rs"), shop("shop/a.rs"));
            assert_eq!(to("nowhere"), shop("shop/new.rs"));
            assert_eq!(leads(&copy, Path::new("nowhere")), shop("shop/new.rs"));
            symlink("nowhere", copy.join("twice")).unwrap();
            assert_eq!(to("twice"), shop("shop/new.rs"));
            symlink("loop", copy.join("loop")).unwrap();
            assert_eq!((there("loop"), to("loop")), (None, None));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_variable_holds_a_secret_by_its_name_or_its_value() {
        for name in ["NORA_API_KEY", "nora_token", "PGPASSWORD", "GIT_PAT"] {
            assert!(holds_secret(name, "x"), "{name}");
        }
        for name in [
            "DB_PASS",
            "SMTP_PASS",
            "PGPASS",
            "SESSION_COOKIE",
            "NORA_JWT",
        ] {
            assert!(holds_secret(name, "x"), "{name}");
        }
        // Put together here, for no tool to take them for real ones.
        let word = ["hunter2", "horse"].concat();
        for value in [
            format!("redis://:{word}@r"),
            format!("redis://:{word}@r:6379/0"),
            format!("amqp://nora:{word}@q/shop"),
            format!("a://b, smtp://nora:{word}@mail"),
            format!("nora:{word}@tcp(localhost:3306)/shop"),
            format!("Server=db;User Id=n;Password={word};"),
            format!("Server=db;Uid=n;Pwd = {word}"),
            format!("host=db user=nora password={word}"),
        ] {
            assert!(holds_secret("X_PLACE", &value), "{value}");
        }
        for (name, value) in [
            ("PATH", "/usr/bin:/home/nora/.local/bin"),
            ("HOME", "/home/nora"),
            ("LANG", "fr_FR.UTF-8"),
            ("EDITOR", "vi"),
            ("SSH_AUTH_SOCK", "/run/user/1000/agent"),
            ("HTTPS_PROXY", "http://localhost:3128"),
            ("GIT_ASKPASS", "/usr/bin/askpass"),
            ("PWD", "/home/nora/shop"),
            ("SITE", "https://nora@example.com:8443/a?b=c"),
            ("REMOTE", "git@example.com:nora/shop.git"),
            ("SESSION_MANAGER", "local/nora:@/tmp/.ICE-unix/1"),
            ("MANPATH", "/usr/man:/opt/node@18/man"),
            ("OPTIONS", "Server=db;Password=;Timeout=3"),
        ] {
            assert!(!holds_secret(name, value), "{name}");
        }
    }

    #[test]
    fn an_argument_of_the_project_is_not_an_agent() {
        let dir = folder("from_project");
        let shop = dir.join("shop");
        for path in [
            "shop/tools/agent.js",
            "shop/run",
            "apart/agent.js",
            "bin/agent",
        ] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "demo").unwrap();
        }
        let full = |path: &str| dir.join(path).to_str().unwrap().to_owned();
        let agent = |program: &str, args: &[&str]| External {
            program: dir.join(program),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            ..External::default()
        };
        let with = |arg: &str| from_project(&agent("bin/agent", &["--stdio", arg]), &shop);
        let script = Some("tools/agent.js".to_owned());
        assert_eq!(with("tools/agent.js"), script);
        assert_eq!(with("./tools/agent.js"), script);
        assert_eq!(with("tools/../tools/agent.js"), script);
        assert_eq!(with("../shop/tools/agent.js"), script);
        assert_eq!(with(&full("shop/tools/agent.js")), script);
        assert_eq!(with("--load=tools/agent.js"), script);
        assert_eq!(
            with(&format!("--load={}", full("shop/tools/agent.js"))),
            script
        );
        assert_eq!(with("run").as_deref(), Some("run"));
        // A folder, when it is written as a path; not a word that is also
        // the name of one.
        assert_eq!(with("tools/").as_deref(), Some("tools"));
        assert_eq!(with("tools"), None);
        // By its full path, the agent would work in the project itself.
        assert_eq!(with(&full("shop")).as_deref(), Some("."));
        for fine in [
            "acp",
            ".",
            "./",
            "",
            "--root=.",
            "--level=3",
            "tools/none.js",
        ] {
            assert_eq!(with(fine), None, "{fine}");
        }
        assert_eq!(with(&full("apart/agent.js")), None);
        assert_eq!(with("../apart/agent.js"), None);
        // Beside it, with a name that starts the same.
        assert_eq!(with(&full("shop2/agent.js")), None);
        // The program itself.
        let program = |path: &str| from_project(&agent(path, &[]), &shop);
        assert_eq!(program("shop/tools/agent.js"), script);
        assert_eq!(program("bin/agent"), None);
        assert_eq!(program("shop/../bin/agent"), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(full("shop/tools/agent.js"), full("bin/linked")).unwrap();
            symlink(full("bin/agent"), full("shop/tools/out")).unwrap();
            symlink(full("shop"), full("alias")).unwrap();
            assert_eq!(program("bin/linked"), script, "it leads to the project");
            // The project chooses where its own link leads.
            assert_eq!(program("shop/tools/out").as_deref(), Some("tools/out"));
            assert_eq!(program("alias/tools/out").as_deref(), Some("tools/out"));
            assert_eq!(with(&full("bin/linked")), script);
            assert_eq!(with(&full("alias/tools/out")).as_deref(), Some("tools/out"));
            // The project opened through a link.
            let alias = dir.join("alias");
            let real = agent("shop/tools/agent.js", &[]);
            assert_eq!(from_project(&real, &alias), script);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_on_its_own_line_is_refused() {
        let secrets = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            secret_arguments(&args)
        };
        // Put together here, for no tool to take them for real ones.
        let word = ["hunter2", "horse"].concat();
        assert_eq!(secrets(&["--stdio", "--api-key", &word]), [2]);
        assert_eq!(secrets(&["--apiKey", &word, "--stdio"]), [1]);
        assert_eq!(secrets(&["-password", &word]), [1]);
        for one in [
            format!("--token={word}"),
            format!("--nora-secret={word}"),
            format!("NORA_API_KEY={word}"),
            format!("--env=NORA_TOKEN={word}"),
            format!("https://nora:{word}@example.com/agent"),
            ["gh", "p_", &"aB3".repeat(12)].concat(),
        ] {
            assert_eq!(secrets(&["acp", &one]), [1], "{one}");
        }
        for fine in [
            &["--max-tokens", "4000"][..],
            &["--api-key-env", "NORA_KEY"],
            &["--api-key-env=NORA_KEY"],
            &["--token-file", "/home/nora/agent.txt"],
            &["--auth", "browser"],
            &["--token", "--stdio"],
            &["--token"],
            &["--token="],
            &["acp", "--stdio", "--mode=ask", "--level", "3"],
            &["/usr/lib/agent/index.js", "nora@example.com"],
        ] {
            assert_eq!(secrets(fine), [0; 0], "{fine:?}");
        }
    }

    #[test]
    fn a_long_conversation_keeps_its_last_words() {
        let mut task = task(Path::new("nowhere"));
        for i in 0..20 {
            let words = "word ".repeat(1_000);
            task.before
                .push(Turn::Person(format!("question {i}. {words}")));
            task.before.push(Turn::Agent(format!("answer {i}.")));
        }
        let text = brief(&task, false);
        assert!(text.chars().count() < MAX_BEFORE + 2_000);
        let place = |words: &str| text.find(words);
        assert_eq!(place("question 1."), None);
        assert!(place("(Earlier words were left out.)") < place("question 19."));
        assert!(place("question 19.") < place("answer 19."));
        assert!(place("answer 19.") < place("Request:"));
    }
}
