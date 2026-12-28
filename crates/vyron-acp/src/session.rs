//! The messages of a session, written and read: version 1 of the protocol.
//!
//! What an agent sends is read leniently, as the protocol asks: what is not
//! known is skipped. What decides whether an agent may act is not: a mode
//! is set only once the agent says so.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::lines::short;
use crate::{Value, json};

/// The version of the protocol spoken here.
pub const VERSION: i64 = 1;

/// The methods asked or told to an agent, and those it uses.
pub mod method {
    /// The first thing asked: [`initialize`](super::initialize).
    pub const INITIALIZE: &str = "initialize";
    /// Signs in to the agent: [`authenticate`](super::authenticate).
    pub const AUTHENTICATE: &str = "authenticate";
    /// Starts a session: [`new_session`](super::new_session).
    pub const NEW_SESSION: &str = "session/new";
    /// Gives a task: [`prompt`](super::prompt).
    pub const PROMPT: &str = "session/prompt";
    /// Told to give up the task: [`cancel`](super::cancel).
    pub const CANCEL: &str = "session/cancel";
    /// What the agent tells of its work: [`update`](super::update).
    pub const UPDATE: &str = "session/update";
    /// What the agent asks before it acts:
    /// [`Permission::read`](super::Permission::read).
    pub const PERMISSION: &str = "session/request_permission";
}

/// The longest title kept, in characters.
const MAX_TITLE: usize = 300;
/// The longest text kept of what a tool gave, in characters.
const MAX_DETAIL: usize = 10_000;

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// The details of `initialize`. VYRON offers neither its files nor its
/// terminals: the agent has the folder it is started in.
pub fn initialize() -> Value {
    json!({
        "protocolVersion": VERSION,
        "clientCapabilities": {},
        "clientInfo": { "name": "vyron", "title": "VYRON", "version": env!("CARGO_PKG_VERSION") },
    })
}

/// A way to sign in to an agent, that the agent does itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    /// Its name for the agent, for [`authenticate`].
    pub id: String,
    /// Its name for a person.
    pub name: String,
    /// What it is, in the words of the agent.
    pub about: Option<String>,
}

impl SignIn {
    /// Reads a way; `None` if VYRON cannot ask for it: it has no name, or it
    /// is of a kind that VYRON did not say it knows. One that has no kind is
    /// done by the agent.
    fn read(way: &Value) -> Option<SignIn> {
        let kind = &way["type"];
        if !kind.is_null() && kind != "agent" {
            return None;
        }
        let name = way["name"].as_str().filter(|name| !name.trim().is_empty());
        Some(SignIn {
            id: text(&way["id"])?,
            name: short(name?, MAX_TITLE),
            about: about(way),
        })
    }
}

/// What an agent says of a way to sign in, or of a mode.
fn about(value: &Value) -> Option<String> {
    let said = value["description"].as_str()?;
    (!said.trim().is_empty()).then(|| short(said, MAX_TITLE))
}

/// The details of `authenticate`: sign in, by this [way](SignIn::id).
pub fn authenticate(way: &str) -> Value {
    json!({ "methodId": way })
}

/// The highest version an agent speaks, from the detail of its error
/// [`WRONG_VERSION`](crate::WRONG_VERSION). `None` if it does not say, or if
/// it speaks [`VERSION`]: the error is about something else then.
pub fn spoken(detail: &str) -> Option<i64> {
    let detail: Value = serde_json::from_str(detail).ok()?;
    let versions = list(&detail["supported"]).iter();
    let versions: Option<Vec<i64>> = versions.map(Value::as_i64).collect();
    let versions = versions.filter(|all| !all.contains(&VERSION))?;
    versions.into_iter().max()
}

/// What an agent says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The version it speaks: another than [`VERSION`], and there is
    /// nothing more to say to it.
    pub version: i64,
    /// Its name, if it gives one.
    pub name: Option<String>,
    /// The ways to sign in to it that VYRON can ask for.
    pub sign_in: Vec<SignIn>,
}

impl Agent {
    /// Reads the answer to [`initialize`]; `None` if it gives no version.
    pub fn read(result: &Value) -> Option<Agent> {
        let info = &result["agentInfo"];
        let name = text(&info["title"]).or_else(|| text(&info["name"]));
        Some(Agent {
            version: result["protocolVersion"].as_i64()?,
            name: name.map(|n| short(&n, MAX_TITLE)),
            sign_in: list(&result["authMethods"])
                .iter()
                .filter_map(SignIn::read)
                .collect(),
        })
    }
}

/// A program the agent starts, which gives it tools: it speaks the Model
/// Context Protocol on its pipes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Its name, for the agent and for a person.
    pub name: String,
    /// The program, by its full path.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// The variables it is given, with what they hold.
    pub variables: Vec<(String, String)>,
}

/// The details of `session/new`: a session in this folder, by its full path,
/// with these servers.
pub fn new_session(folder: &str, servers: &[Server]) -> Value {
    let servers = servers.iter().map(|server| {
        let given = server.variables.iter();
        let given = given.map(|(name, value)| json!({ "name": name, "value": value }));
        json!({
            "name": server.name,
            "command": server.program,
            "args": server.args,
            "env": given.collect::<Vec<_>>(),
        })
    });
    json!({ "cwd": folder, "mcpServers": servers.collect::<Vec<_>>() })
}

/// A way an agent works: asking before it acts, or not, for example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    /// Its name for the agent.
    pub id: String,
    /// Its name for a person.
    pub name: String,
    /// What it does there, in the words of the agent.
    pub about: Option<String>,
}

/// The ways an agent can work, and the one it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modes {
    /// The one it is in.
    pub current: String,
    /// All of them.
    pub all: Vec<Mode>,
    /// The option of the session that holds them; `None` for an agent that
    /// has modes of the older kind.
    option: Option<String>,
}

impl Modes {
    /// Reads the modes from the options of a session.
    fn of_options(options: &Value) -> Option<Modes> {
        let option = list(options)
            .iter()
            .find(|o| o["category"] == "mode" && o["currentValue"].is_string())?;
        // Values, or groups of values.
        let all = list(&option["options"])
            .iter()
            .flat_map(|o| match o.get("options") {
                Some(group) => list(group),
                None => std::slice::from_ref(o),
            })
            .filter_map(|o| Mode::read(&o["value"], o))
            .collect();
        Some(Modes {
            current: text(&option["currentValue"])?,
            all,
            option: Some(text(&option["id"])?),
        })
    }

    /// Reads the modes of the older kind.
    fn of_modes(modes: &Value) -> Option<Modes> {
        Some(Modes {
            current: text(&modes["currentModeId"])?,
            all: list(&modes["availableModes"])
                .iter()
                .filter_map(|m| Mode::read(&m["id"], m))
                .collect(),
            option: None,
        })
    }
}

impl Mode {
    fn read(id: &Value, mode: &Value) -> Option<Mode> {
        let id = text(id)?;
        let name = mode["name"].as_str().unwrap_or(&id);
        Some(Mode {
            name: short(name, MAX_TITLE),
            about: about(mode),
            id,
        })
    }
}

/// A session just started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// Its name for the agent.
    pub id: String,
    /// How the agent can work in it, if it says so.
    pub modes: Option<Modes>,
}

impl Session {
    /// Reads the answer to `session/new`; `None` if it names no session.
    pub fn read(result: &Value) -> Option<Session> {
        Some(Session {
            id: text(&result["sessionId"])?,
            // An agent that has both kinds means the options.
            modes: Modes::of_options(&result["configOptions"])
                .or_else(|| Modes::of_modes(&result["modes"])),
        })
    }

    /// What to ask, a method and its details, for the agent to work in this
    /// mode; `None` if it has no such mode.
    pub fn set_mode(&self, mode: &str) -> Option<(&'static str, Value)> {
        let modes = self.modes.as_ref()?;
        modes.all.iter().find(|m| m.id == mode)?;
        Some(match &modes.option {
            Some(option) => (
                "session/set_config_option",
                json!({ "sessionId": self.id, "configId": option, "value": mode }),
            ),
            None => (
                "session/set_mode",
                json!({ "sessionId": self.id, "modeId": mode }),
            ),
        })
    }

    /// Whether the answer to [`set_mode`](Self::set_mode) says that the
    /// agent is in this mode. An option comes back with its value, which
    /// may be another one; a mode of the older kind is set, or refused with
    /// an error.
    pub fn is_set(&self, mode: &str, result: &Value) -> bool {
        match self.modes.as_ref().map(|m| &m.option) {
            Some(Some(option)) => Modes::of_options(&result["configOptions"])
                .is_some_and(|m| m.current == mode && m.option.as_ref() == Some(option)),
            Some(None) => true,
            None => false,
        }
    }
}

/// The details of `session/prompt`: a task, in words.
pub fn prompt(session: &str, text: &str) -> Value {
    json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] })
}

/// The details of `session/cancel`. The task ends when its prompt is
/// answered; until then, what the agent asks is answered [`cancelled`].
pub fn cancel(session: &str) -> Value {
    json!({ "sessionId": session })
}

/// Why an agent ended a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// It is done.
    Done,
    /// It wrote all it could.
    TooLong,
    /// It asked its model as often as it could.
    TooManySteps,
    /// It would not do it.
    Refused,
    /// It was told to stop.
    Cancelled,
    /// Another reason, in its words.
    Other(String),
}

impl Stop {
    /// Reads the answer to `session/prompt`.
    pub fn read(result: &Value) -> Stop {
        match result["stopReason"].as_str().unwrap_or_default() {
            "end_turn" => Stop::Done,
            "max_tokens" => Stop::TooLong,
            "max_turn_requests" => Stop::TooManySteps,
            "refusal" => Stop::Refused,
            "cancelled" => Stop::Cancelled,
            other => Stop::Other(short(other, MAX_TITLE)),
        }
    }
}

/// What a tool of an agent does, as the agent says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Reads.
    Read,
    /// Changes a file.
    Edit,
    /// Deletes.
    Delete,
    /// Moves or renames.
    Move,
    /// Searches.
    Search,
    /// Runs a command.
    Execute,
    /// Thinks.
    Think,
    /// Gets something from the network.
    Fetch,
    /// Works in another mode from now on.
    SwitchMode,
    /// Something else, or not said.
    Other,
}

/// Where a tool of an agent is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// It did not start: it may wait to be allowed.
    Pending,
    /// It works.
    Running,
    /// It is done.
    Done,
    /// It did not manage.
    Failed,
}

/// A tool an agent uses. The agent tells of it bit by bit: what it did not
/// say, or not yet, is `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    /// Its name for the agent.
    pub id: String,
    /// What it does, in the words of the agent: not always the whole truth.
    pub title: Option<String>,
    /// What it does.
    pub kind: Option<Kind>,
    /// Where it is.
    pub status: Option<Status>,
    /// What it was given: the command it runs, for example.
    pub input: Option<Value>,
    /// The text it gave, shortened.
    pub detail: Option<String>,
    /// The files it said it works on.
    places: Option<Vec<PathBuf>>,
    /// The files whose changes it shows.
    changed: Option<Vec<PathBuf>>,
}

impl Tool {
    /// Reads a tool, new or changed; `None` if it has no name.
    pub fn read(tool: &Value) -> Option<Tool> {
        let paths = |items: &[Value]| -> Vec<PathBuf> {
            let paths = items.iter().filter_map(|i| i["path"].as_str());
            paths.map(PathBuf::from).collect()
        };
        let content = tool["content"].as_array();
        Some(Tool {
            id: text(&tool["toolCallId"])?,
            title: tool["title"].as_str().map(|t| short(t, MAX_TITLE)),
            kind: tool["kind"].as_str().map(|kind| match kind {
                "read" => Kind::Read,
                "edit" => Kind::Edit,
                "delete" => Kind::Delete,
                "move" => Kind::Move,
                "search" => Kind::Search,
                "execute" => Kind::Execute,
                "think" => Kind::Think,
                "fetch" => Kind::Fetch,
                "switch_mode" => Kind::SwitchMode,
                _ => Kind::Other,
            }),
            status: tool["status"].as_str().and_then(|status| match status {
                "pending" => Some(Status::Pending),
                "in_progress" => Some(Status::Running),
                "completed" => Some(Status::Done),
                "failed" => Some(Status::Failed),
                _ => None,
            }),
            input: Some(tool["rawInput"].clone()).filter(|input| !input.is_null()),
            detail: content.map(|content| {
                let texts = content.iter().filter_map(|c| c["content"]["text"].as_str());
                short(&texts.collect::<Vec<_>>().join("\n"), MAX_DETAIL)
            }),
            places: tool["locations"].as_array().map(|places| paths(places)),
            changed: content.map(|content| {
                let diffs = content.iter().filter(|c| c["type"] == "diff");
                paths(&diffs.cloned().collect::<Vec<_>>())
            }),
        })
    }

    /// Takes in what the agent says next of the same tool.
    pub fn take(&mut self, next: Tool) {
        fn newer<T>(old: &mut Option<T>, new: Option<T>) {
            if new.is_some() {
                *old = new;
            }
        }
        newer(&mut self.title, next.title);
        newer(&mut self.kind, next.kind);
        newer(&mut self.status, next.status);
        newer(&mut self.input, next.input);
        newer(&mut self.detail, next.detail);
        newer(&mut self.places, next.places);
        newer(&mut self.changed, next.changed);
    }

    /// The files it works on, as far as the agent said: each once.
    pub fn paths(&self) -> Vec<PathBuf> {
        let all = [&self.places, &self.changed]
            .into_iter()
            .flatten()
            .flatten();
        let mut seen = HashSet::new();
        all.filter(|path| seen.insert(*path)).cloned().collect()
    }
}

/// What an agent tells of its work.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// A piece of what it says.
    Said {
        /// The words.
        text: String,
        /// The message they belong to, if the agent names it.
        message: Option<String>,
    },
    /// A piece of what it thinks.
    Thought(String),
    /// A tool it uses, or [more](Tool::take) of one it named before.
    Tool(Box<Tool>),
    /// The mode it works in from now on.
    Mode(String),
    /// Something else.
    Other,
}

/// Reads the details of `session/update`: the session, and what is told of
/// it. `None` if it names no session.
pub fn update(params: &Value) -> Option<(String, Update)> {
    let session = text(&params["sessionId"])?;
    let update = &params["update"];
    let words = || text(&update["content"]["text"]);
    let read = match update["sessionUpdate"].as_str().unwrap_or_default() {
        "agent_message_chunk" => words().map(|text| Update::Said {
            text,
            message: update["messageId"].as_str().map(str::to_owned),
        }),
        "agent_thought_chunk" => words().map(Update::Thought),
        "tool_call" | "tool_call_update" => {
            Tool::read(update).map(|tool| Update::Tool(Box::new(tool)))
        }
        "current_mode_update" => text(&update["currentModeId"]).map(Update::Mode),
        "config_option_update" => {
            Modes::of_options(&update["configOptions"]).map(|modes| Update::Mode(modes.current))
        }
        _ => None,
    };
    Some((session, read.unwrap_or(Update::Other)))
}

/// What an agent asks before it acts.
#[derive(Debug, Clone, PartialEq)]
pub struct Permission {
    /// The session it asks for.
    pub session: String,
    /// The tool, with what the agent says of it here: sometimes only its
    /// name, the rest having come [before](Tool::take).
    pub tool: Tool,
    /// The answers that allow or refuse this one time.
    allow: Option<String>,
    refuse: Option<String>,
}

impl Permission {
    /// Reads the details of `session/request_permission`; `None` if it
    /// names no session or no tool.
    pub fn read(params: &Value) -> Option<Permission> {
        let options = list(&params["options"]);
        let all = |kind: &'static str| options.iter().filter(move |o| o["kind"] == kind);
        let one = |kind| text(&all(kind).next()?["optionId"]);
        // One answer for "once" and "always" would not be only once.
        let only = |id: &String| {
            let same = options.iter().filter(|o| o["optionId"] == id.as_str());
            same.count() == 1
        };
        Some(Permission {
            session: text(&params["sessionId"])?,
            tool: Tool::read(&params["toolCall"])?,
            // Several ways to allow it once are not the same: one of them can
            // let the agent work without asking from then on.
            allow: one("allow_once").filter(|id| only(id) && all("allow_once").count() == 1),
            refuse: one("reject_once").filter(only),
        })
    }

    /// The answer that allows it this one time; `None` if the agent offers
    /// only a permission for good, whose reach it would decide alone, or
    /// several ways to allow it, which only a person can tell apart.
    pub fn allow(&self) -> Option<Value> {
        self.allow.as_deref().map(selected)
    }

    /// The answer that refuses it this one time. An agent that does not
    /// offer it is told that the request is cancelled.
    pub fn refuse(&self) -> Value {
        self.refuse.as_deref().map_or_else(cancelled, selected)
    }
}

fn selected(option: &str) -> Value {
    json!({ "outcome": { "outcome": "selected", "optionId": option } })
}

/// The answer to all that an agent still asks once its task is cancelled.
pub fn cancelled() -> Value {
    json!({ "outcome": { "outcome": "cancelled" } })
}
