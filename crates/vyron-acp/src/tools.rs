//! Tools given by a server of the Model Context Protocol (MCP): a program of
//! the person, that VYRON starts and speaks with on its pipes, or one reached
//! another way ([`Way`]).
//!
//! What it says of its tools is written by somebody else: it is shown and
//! passed on as a text, and nothing is decided from it.

use std::time::{Duration, Instant};

use crate::lines::short;
use crate::{Client, Failure, Incoming, Launch, Leash, UNKNOWN_METHOD, Value, json};

/// The version whose conversation opens with `initialize`: the last one.
const OPENED: &str = "2025-11-25";
/// The versions of that kind VYRON understands: all give tools the same way.
const OLDER: [&str; 4] = [OPENED, "2025-06-18", "2025-03-26", "2024-11-05"];
/// The version whose requests each say what they are.
pub const ALONE: &str = "2026-07-28";
/// Where such a request says its version.
pub const ITS_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

/// How long a server has to open, and to say its tools: a first start may
/// download what it needs.
const TIME_TO_OPEN: Duration = Duration::from_secs(60);
/// How often who waits looks whether it is to stop.
const LOOK: Duration = Duration::from_millis(50);
/// The most tools read of a server.
pub const MOST_TOOLS: usize = 200;
/// The most parts its list comes in.
const MOST_PAGES: usize = 20;
/// The longest name of a tool, in characters: longer, it is not one.
const LONGEST_NAME: usize = 128;
/// The longest text kept of what a server says of a tool, in characters.
const MOST_ABOUT: usize = 1_000;
/// The longest answer kept, in characters.
const MOST_ANSWER: usize = 100_000;

/// A tool of a server.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    /// Its name, for the server.
    pub name: String,
    /// What it does, in the words of the server.
    pub about: String,
    /// What it takes: a JSON schema.
    pub takes: Value,
}

impl Tool {
    /// Reads one; `None` for what has no usable name.
    fn read(tool: &Value) -> Option<Tool> {
        let name = tool["name"].as_str()?;
        let plain = !name.is_empty()
            && name.chars().count() <= LONGEST_NAME
            && !name.chars().any(|c| c.is_control() || c.is_whitespace());
        let about = tool["description"].as_str().or(tool["title"].as_str());
        plain.then(|| Tool {
            name: name.to_owned(),
            about: short(about.unwrap_or_default().trim(), MOST_ABOUT),
            takes: tool["inputSchema"].clone(),
        })
    }
}

/// Why a server gives no tool, or a tool no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// It did not start: why.
    NotStarted(String),
    /// It is somewhere else, and could not be reached or does not answer as
    /// such a server: why.
    Unreachable(String),
    /// It wants a key, or not this one.
    NeedsKey,
    /// It stopped, or writes something else than the protocol. What it wrote
    /// last, that may hold a secret.
    Gone(String),
    /// It speaks none of the versions known here.
    OtherVersion,
    /// It took more than this time.
    TooLong(Duration),
    /// It refused: what it says, that may hold a secret.
    Refused(String),
    /// Its answer is too large to be read.
    TooLarge,
    /// The person stopped it.
    Stopped,
}

/// What a tool answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// Its text. It may hold a secret.
    pub text: String,
    /// The tool says that it failed.
    pub failed: bool,
}

/// Whether who waits is to stop there.
pub type Stop<'a> = &'a dyn Fn() -> bool;

/// How a server is spoken with.
pub trait Way: Send {
    /// Asks something, and waits `within` at most for what it is answered.
    fn ask(
        &mut self,
        method: &str,
        params: Value,
        within: Duration,
        stop: Stop,
    ) -> Result<Result<Value, Failure>, Problem>;

    /// Tells something that has no answer.
    fn tell(&mut self, method: &str, params: Value);

    /// What it wrote last beside its answers, that may hold a secret.
    fn words(&self) -> String {
        String::new()
    }
}

/// A server that runs. Dropped, it is stopped with all it started: see
/// [`Client`].
pub struct Tools {
    way: Box<dyn Way>,
    /// Each request says the version, and who asks.
    alone: bool,
    tools: Vec<Tool>,
}

/// What it asks that is not a tool is refused with this.
pub const REFUSED: &str = "not offered by VYRON";

impl Way for Client {
    fn ask(
        &mut self,
        method: &str,
        params: Value,
        within: Duration,
        stop: Stop,
    ) -> Result<Result<Value, Failure>, Problem> {
        // The time is counted here too: what it tells meanwhile is no answer.
        let until = Instant::now() + within;
        let asked = Client::ask(self, method, params, Some(within));
        loop {
            if stop() {
                let about = json!({ "requestId": asked, "reason": "stopped by the person" });
                Client::tell(self, "notifications/cancelled", about);
                return Err(Problem::Stopped);
            }
            match self.next(LOOK) {
                Some(Incoming::Answer { id, result }) if id == asked => {
                    if matches!(result, Err(Failure::TimedOut(_))) {
                        let about = json!({ "requestId": asked, "reason": "too long" });
                        Client::tell(self, "notifications/cancelled", about);
                    }
                    return Ok(result);
                }
                Some(Incoming::Request { id, method, .. }) => match method.as_str() {
                    "ping" => self.answer(id, json!({})),
                    // Neither the folders of the person, nor their model, nor
                    // a question to them: nothing was said to be offered.
                    _ => self.refuse(id, UNKNOWN_METHOD, REFUSED),
                },
                Some(Incoming::End { last, .. }) => return Err(Problem::Gone(last)),
                Some(_) | None => {}
            }
            if Instant::now() >= until + LOOK * 4 {
                return Err(Problem::TooLong(within));
            }
        }
    }

    fn tell(&mut self, method: &str, params: Value) {
        Client::tell(self, method, params);
    }

    fn words(&self) -> String {
        Client::words(self).text()
    }
}

impl Tools {
    /// Starts a server held by `leash`, and asks for its tools.
    pub fn open(launch: &Launch, leash: &Leash, stop: Stop) -> Result<Tools, Problem> {
        let client = Client::start(launch, leash).map_err(|e| match stop() {
            true => Problem::Stopped,
            false => Problem::NotStarted(e.to_string()),
        })?;
        Tools::over(Box::new(client), stop)
    }

    /// Speaks with a server that is there, and asks for its tools.
    pub fn over(way: Box<dyn Way>, stop: Stop) -> Result<Tools, Problem> {
        let mut server = Tools {
            way,
            alone: false,
            tools: Vec::new(),
        };
        server.greet(stop)?;
        server.read_tools(stop)?;
        Ok(server)
    }

    /// The tools it has, in its order.
    pub fn tools(&self) -> &[Tool] {
        &self.tools
    }

    /// Uses a tool, with these arguments, and waits `within` at most for its
    /// answer.
    pub fn call(
        &mut self,
        tool: &str,
        arguments: &Value,
        within: Duration,
        stop: Stop,
    ) -> Result<Answer, Problem> {
        let params = json!({ "name": tool, "arguments": arguments });
        let result = self.ask("tools/call", params, within, stop)?;
        Ok(Answer::read(&result))
    }

    /// Agrees on a version: most servers wait for `initialize`, and those
    /// that have no conversation to open say they do not know it.
    fn greet(&mut self, stop: Stop) -> Result<(), Problem> {
        let hello = json!({
            "protocolVersion": OPENED,
            "capabilities": {},
            "clientInfo": who(),
        });
        let said = self.answer_to("initialize", hello, TIME_TO_OPEN, stop)?;
        match said {
            Ok(said) => {
                let version = said["protocolVersion"].as_str().unwrap_or_default();
                if !OLDER.contains(&version) {
                    return Err(Problem::OtherVersion);
                }
                self.way.tell("notifications/initialized", json!({}));
                Ok(())
            }
            Err(refused @ Failure::Refused { .. }) => {
                self.alone = true;
                let said = self.answer_to("server/discover", json!({}), TIME_TO_OPEN, stop)?;
                let versions = match said {
                    Ok(said) => said["supportedVersions"].clone(),
                    // It knows neither: why it refused first is what counts.
                    Err(Failure::Refused { .. }) => return Err(self.problem(refused)),
                    Err(why) => return Err(self.problem(why)),
                };
                match versions
                    .as_array()
                    .is_some_and(|all| all.iter().any(|v| v == ALONE))
                {
                    true => Ok(()),
                    false => Err(Problem::OtherVersion),
                }
            }
            Err(why) => Err(self.problem(why)),
        }
    }

    /// Reads the list of its tools, in all its parts.
    fn read_tools(&mut self, stop: Stop) -> Result<(), Problem> {
        let mut params = json!({});
        for _ in 0..MOST_PAGES {
            let part = self.ask("tools/list", params, TIME_TO_OPEN, stop)?;
            let tools = part["tools"].as_array().into_iter().flatten();
            for tool in tools.filter_map(Tool::read) {
                // Two of the same name: the first one, as it would answer.
                if !self.tools.iter().any(|known| known.name == tool.name) {
                    self.tools.push(tool);
                }
            }
            let next = part["nextCursor"].as_str().unwrap_or_default();
            if next.is_empty() || self.tools.len() >= MOST_TOOLS {
                break;
            }
            params = json!({ "cursor": next });
        }
        self.tools.truncate(MOST_TOOLS);
        Ok(())
    }

    /// Asks something, and waits for what it is answered.
    fn ask(
        &mut self,
        method: &str,
        params: Value,
        within: Duration,
        stop: Stop,
    ) -> Result<Value, Problem> {
        let answer = self.answer_to(method, params, within, stop)?;
        answer.map_err(|why| self.problem(why))
    }

    fn answer_to(
        &mut self,
        method: &str,
        mut params: Value,
        within: Duration,
        stop: Stop,
    ) -> Result<Result<Value, Failure>, Problem> {
        if self.alone {
            params["_meta"] = json!({
                ITS_VERSION: ALONE,
                "io.modelcontextprotocol/clientInfo": who(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        self.way.ask(method, params, within, stop)
    }

    /// What a failure is, for who asked.
    fn problem(&self, why: Failure) -> Problem {
        match why {
            Failure::Refused {
                message, detail, ..
            } => Problem::Refused(match detail {
                Some(detail) if message.is_empty() => detail,
                Some(detail) => format!("{message}: {detail}"),
                None => message,
            }),
            Failure::TooLarge => Problem::TooLarge,
            Failure::TimedOut(within) => Problem::TooLong(within),
            Failure::Stopped => Problem::Gone(self.way.words()),
        }
    }
}

impl Answer {
    /// Reads the result of a call: its texts, one after the other, and a word
    /// for each thing that is not a text.
    fn read(result: &Value) -> Answer {
        let mut parts: Vec<String> = Vec::new();
        for part in result["content"].as_array().into_iter().flatten() {
            let kind = part["type"].as_str().unwrap_or("?");
            let inside = &part["resource"];
            let text = part["text"].as_str().or(inside["text"].as_str());
            parts.push(match text {
                Some(text) => text.to_owned(),
                None => {
                    let of = part["uri"].as_str().or(inside["uri"].as_str());
                    match of {
                        Some(of) => format!("[{kind}: {of}]"),
                        None => format!("[{kind}]"),
                    }
                }
            });
        }
        // Some give what a program reads, and no text.
        let read = &result["structuredContent"];
        if parts.is_empty() && !read.is_null() {
            parts.push(read.to_string());
        }
        Answer {
            text: short(&parts.join("\n"), MOST_ANSWER),
            failed: result["isError"] == true,
        }
    }
}

/// Who asks.
fn who() -> Value {
    json!({ "name": "vyron", "title": "VYRON", "version": env!("CARGO_PKG_VERSION") })
}
