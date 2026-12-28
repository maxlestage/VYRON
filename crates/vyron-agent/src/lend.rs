//! What VYRON understands of a project, lent to an agent that is a program
//! of its own: the health of the project, its tests, what the team wrote
//! down, who knows what, what uses what.
//!
//! Such an agent takes tools from the servers it is told of, in the Model
//! Context Protocol (MCP). [`Lent::write`] puts beside its
//! [copy](crate::aside) what there is to know, and the agent starts VYRON
//! itself as such a server ([`instead`]), that answers on its pipes and
//! ends with it.
//!
//! The tools only read: none writes, runs a command or gives a private file,
//! and the secrets are hidden as they are for the agent of VYRON. They look
//! at the copy, where the agent works, but for what only the project knows:
//! its history, its health.

use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vyron_acp::lines::{Line, MAX_LINE, read_line, short};
use vyron_acp::session::Server;
use vyron_understand::brief::{self, Fact, Found, RUNS_READ, Sources};
use vyron_understand::memory::{Focus, Memory};
use vyron_understand::test_radar::Run;

use crate::Workspace;
use crate::aside::Aside;

/// The argument that makes this program the server of a project.
const ARG: &str = "--project-server";
/// The name of the server, for the agent.
const NAME: &str = "vyron";
/// The file beside the copy.
const FILE: &str = "lent.json";
/// The version of the protocol where each request says all it needs.
const VERSION: &str = "2026-07-28";
/// Those that begin with a greeting, the last one first.
const BEFORE: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The key of the version in a request.
const SAYS_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
/// The most characters of an answer.
const MOST: usize = 24_000;
/// How long the list of the tools stays good: it does not change.
const GOOD_FOR: u64 = 3_600_000;

/// What is lent, and by which program.
#[derive(Debug, Clone, Default)]
pub struct Lending {
    /// VYRON, by its full path: the agent starts it.
    pub program: PathBuf,
    /// The runs of the tests, the findings on the dependencies.
    pub sources: Sources,
}

/// What the server reads as it starts.
#[derive(Serialize, Deserialize)]
struct Lent {
    /// The project itself.
    project: PathBuf,
    /// Its copy, where the agent works.
    copy: PathBuf,
    /// The names never looked into.
    exclude: Vec<String>,
    /// What the copy came without.
    left: Vec<String>,
    /// Whether Git may be asked about the project, from this computer.
    git: bool,
    /// How many files of the project are only online.
    online: usize,
    /// The last runs of the tests.
    runs: Vec<Run>,
    /// What the check of the dependencies found.
    found: Option<Found>,
}

/// This program, by a path another one can start it by.
pub fn program() -> PathBuf {
    let own = std::env::current_exe().unwrap_or_default();
    // An update took its place since it started: it is still there for the
    // system, and speaks as it was written.
    let kept = PathBuf::from(format!("/proc/{}/exe", std::process::id()));
    match cfg!(target_os = "linux") && !own.is_file() && kept.exists() {
        true => kept,
        false => own,
    }
}

/// Puts beside the copy what is lent of `project`, and says how the agent
/// starts the server. None when it cannot: the agent works without.
pub(crate) fn beside(
    lending: &Lending,
    project: &Path,
    copy: &Aside,
    exclude: &[String],
) -> Option<Server> {
    if !lending.program.is_absolute() || !lending.program.is_file() {
        return None;
    }
    let sources = &lending.sources;
    // Git on another computer, or that VYRON alone knows how to ask, or that
    // the person refused: a program apart would say that there is none.
    let git = !sources.elsewhere
        && sources.away.is_none()
        && vyron_git::trust::allowed(project)
        && vyron_git::trust::held_repository(project).is_none();
    let runs = &sources.runs[sources.runs.len().saturating_sub(RUNS_READ)..];
    let lent = Lent {
        project: std::path::absolute(project).ok()?,
        copy: copy.root().to_path_buf(),
        exclude: exclude.to_vec(),
        left: copy.left().iter().map(|l| l.path.clone()).collect(),
        git,
        online: (sources.away.as_ref()).map_or(0, |away| away.missing_from(project)),
        runs: runs.to_vec(),
        found: sources.findings.as_ref().map(Found::of),
    };
    // In the folder of the copy, not in what is compared; it goes away with
    // it.
    let file = copy.root().with_file_name(FILE);
    let text = serde_json::to_vec(&lent).ok()?;
    std::fs::write(&file, text).ok()?;
    Some(Server {
        name: NAME.to_owned(),
        program: lending.program.to_str()?.to_owned(),
        args: vec![ARG.to_owned(), file.to_str()?.to_owned()],
        variables: Vec::new(),
    })
}

/// When an agent started this program as the server of a project, answers it
/// until it leaves: to be called before anything else. None when this
/// program is the editor.
pub fn instead(mut arguments: impl Iterator<Item = std::ffi::OsString>) -> Option<ExitCode> {
    if arguments.next()? != ARG {
        return None;
    }
    let read = |file: std::ffi::OsString| {
        let text = std::fs::read(file).ok()?;
        serde_json::from_slice::<Lent>(&text).ok()
    };
    let Some(lent) = arguments.next().and_then(read) else {
        eprintln!("What VYRON lends of this project is gone.");
        return Some(ExitCode::FAILURE);
    };
    // The person refused it, or it cannot be asked from here.
    if !lent.git {
        vyron_git::trust::distrust(&lent.project);
    }
    serve(Shop::of(lent));
    Some(ExitCode::SUCCESS)
}

/// Answers until nobody asks any more.
fn serve(mut shop: Shop) {
    let cancel = Arc::new(AtomicBool::new(false));
    // The request that is answered: told to give it up, it is stopped.
    let now: Arc<Mutex<Option<Value>>> = Arc::default();
    let (asks, asked) = channel();
    let (stop, at) = (cancel.clone(), now.clone());
    let reading = std::thread::Builder::new()
        .name("vyron-lend".into())
        .spawn(move || {
            let mut input = BufReader::new(std::io::stdin());
            loop {
                match read_line(&mut input, MAX_LINE) {
                    Line::Message(message, _) => {
                        if message["method"] == "notifications/cancelled" {
                            let at = at.lock().unwrap_or_else(PoisonError::into_inner);
                            if at.as_ref() == Some(&message["params"]["requestId"]) {
                                stop.store(true, Ordering::Relaxed);
                            }
                        } else if asks.send(message).is_err() {
                            return;
                        }
                    }
                    Line::Text(_) | Line::Heavy(..) => {
                        if asks.send(Value::Null).is_err() {
                            return;
                        }
                    }
                    _ => break,
                }
            }
            // Nobody is there for the answer.
            stop.store(true, Ordering::Relaxed);
        });
    if reading.is_err() {
        return;
    }
    for message in asked {
        *now.lock().unwrap_or_else(PoisonError::into_inner) = message.get("id").cloned();
        let answer = shop.answer(&message, &cancel);
        *now.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // Told of this one, or that nobody is there: then nothing is left to
        // answer either.
        let given_up = cancel.swap(false, Ordering::Relaxed);
        if let Some(answer) = answer.filter(|_| !given_up) {
            let mut out = std::io::stdout().lock();
            let line = format!("{answer}\n");
            if out.write_all(line.as_bytes()).is_err() || out.flush().is_err() {
                return;
            }
        }
    }
}

/// A tool, as the agent is told of it.
struct Tool {
    name: &'static str,
    title: &'static str,
    about: &'static str,
    /// What it takes: its name, what it is, whether it must be given.
    takes: &'static [(&'static str, &'static str, bool)],
    /// It is about the history of the project.
    git: bool,
}

const PATH: (&str, &str, bool) = (
    "path",
    "A file, relative to the folder you work in. Without it, the whole project.",
    false,
);
const UNDER: (&str, &str, bool) = (
    "path",
    "Only under this folder, or in this file, relative to the folder you work in.",
    false,
);

const TOOLS: &[Tool] = &[
    Tool {
        name: "project_health",
        title: "Health of the project",
        about: "What VYRON would look at first in this project, the most serious first: secrets left in the code, dependencies with known flaws, failing or unstable tests, files nobody knows any more. With a score from 0 to 100. It is the project as it was before your changes.",
        takes: &[],
        git: true,
    },
    Tool {
        name: "team_notes",
        title: "What the team wrote down",
        about: "The decisions, warnings and notes the team keeps about this project. Follow the decisions and the warnings. With a path, those about this file come first.",
        takes: &[PATH],
        git: false,
    },
    Tool {
        name: "test_results",
        title: "Results of the tests",
        about: "What the last runs of the tests gave in this project before your changes: those that fail, those that pass and fail on the same code.",
        takes: &[PATH],
        git: false,
    },
    Tool {
        name: "find_symbols",
        title: "Find a definition by a part of its name",
        about: "The functions, types and constants whose name holds these letters, with their files and lines.",
        takes: &[("query", "A part of the name.", true), UNDER],
        git: false,
    },
    Tool {
        name: "definition",
        title: "Definition of a name",
        about: "Where a name is defined, with the first lines of each definition.",
        takes: &[("name", "The whole name.", true)],
        git: false,
    },
    Tool {
        name: "references",
        title: "References to a name",
        about: "The lines where a name is used.",
        takes: &[("name", "The whole name.", true), UNDER],
        git: false,
    },
    Tool {
        name: "used_by",
        title: "What uses a function",
        about: "The functions that use a definition, the tests that try it, and what it uses itself: what a change of it can break.",
        takes: &[("name", "The whole name.", true), UNDER],
        git: false,
    },
    Tool {
        name: "imports",
        title: "Imports of a file",
        about: "The files that use a file and those it uses, or the ones most used in the project.",
        takes: &[PATH],
        git: false,
    },
    Tool {
        name: "dependencies",
        title: "Dependencies",
        about: "The packages the project uses, those that are late, and their known flaws.",
        takes: &[],
        git: false,
    },
    Tool {
        name: "hotspots",
        title: "Files that change the most",
        about: "The files that change often and are large, where a mistake is the most likely, or how often one file changes.",
        takes: &[PATH],
        git: true,
    },
    Tool {
        name: "experts",
        title: "Who knows the code",
        about: "Who wrote and changed a file, or the files only one person knows.",
        takes: &[PATH],
        git: true,
    },
    Tool {
        name: "history",
        title: "Last commits",
        about: "The last commits of the project, or of one file: the copy you work in has no history.",
        takes: &[PATH],
        git: true,
    },
];

impl Tool {
    fn told(&self) -> Value {
        let property = |(name, about, _): &(&str, &str, bool)| {
            let is = json!({ "type": "string", "description": about });
            ((*name).to_owned(), is)
        };
        let needed = self.takes.iter().filter(|t| t.2).map(|t| t.0);
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.about,
            "inputSchema": {
                "type": "object",
                "properties": self.takes.iter().map(property).collect::<serde_json::Map<_, _>>(),
                "required": needed.collect::<Vec<_>>(),
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        })
    }
}

/// Why a request has no answer: a code, words, what goes with them.
type Refused = (i64, String, Value);

/// The project, and what answers about it.
struct Shop {
    ws: Workspace,
    lent: Lent,
}

impl Shop {
    fn of(mut lent: Lent) -> Shop {
        let mut ws = Workspace::new(&lent.copy, &lent.exclude);
        let left = std::mem::take(&mut lent.left);
        ws.set_copy_of(&lent.project, left.into_iter());
        ws.set_sources(Sources {
            runs: std::mem::take(&mut lent.runs),
            findings: lent.found.take().map(Found::findings),
            ..Sources::default()
        });
        Shop { ws, lent }
    }

    /// The tools there are for this project.
    fn tools(&self) -> impl Iterator<Item = &'static Tool> {
        let git = self.lent.git;
        TOOLS.iter().filter(move |tool| git || !tool.git)
    }

    /// The answer to a message; none to what asks for nothing.
    fn answer(&mut self, message: &Value, cancel: &AtomicBool) -> Option<Value> {
        let reply = |id: &Value, done: Result<Value, Refused>| match done {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message, data)) => {
                let mut error = json!({ "code": code, "message": message });
                if !data.is_null() {
                    error["data"] = data;
                }
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        };
        let Some(method) = message["method"].as_str() else {
            // An answer to nothing that was asked is not one more question.
            let wrong = (-32600, "This is no request.".to_owned(), Value::Null);
            let asks = message.get("result").or(message.get("error")).is_none();
            return asks.then(|| reply(&Value::Null, Err(wrong)));
        };
        let id = message.get("id").filter(|id| !id.is_null())?;
        let done = self.does(method, &message["params"], cancel);
        Some(reply(id, done))
    }

    fn does(
        &mut self,
        method: &str,
        params: &Value,
        cancel: &AtomicBool,
    ) -> Result<Value, Refused> {
        let is = json!({ "name": NAME, "title": "VYRON", "version": env!("CARGO_PKG_VERSION") });
        // It opens the conversation of the versions before.
        if method == "initialize" {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let speaks = BEFORE.iter().find(|v| **v == asked).unwrap_or(&BEFORE[0]);
            return Ok(json!({
                "protocolVersion": speaks,
                "capabilities": { "tools": {} },
                "serverInfo": is,
                "instructions": self.instructions(),
            }));
        }
        let meta = &params["_meta"];
        let version = meta[SAYS_VERSION].as_str();
        if let Some(asked) = version
            && asked != VERSION
            && !BEFORE.contains(&asked)
        {
            let data = json!({ "supported": spoken(), "requested": asked });
            return Err((-32022, "Unsupported protocol version".into(), data));
        }
        let modern = version == Some(VERSION);
        let mut result = match method {
            "ping" if !modern => return Ok(json!({})),
            "server/discover" => json!({
                "supportedVersions": spoken(),
                "capabilities": { "tools": {} },
                "instructions": self.instructions(),
                "ttlMs": GOOD_FOR,
                "cacheScope": "private",
            }),
            "tools/list" => {
                let tools: Vec<_> = self.tools().map(Tool::told).collect();
                match modern {
                    true => json!({ "tools": tools, "ttlMs": GOOD_FOR, "cacheScope": "private" }),
                    false => json!({ "tools": tools }),
                }
            }
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default();
                let Some(tool) = self.tools().find(|t| t.name == name) else {
                    let name = short(name, 100);
                    return Err((-32602, format!("Unknown tool: {name}"), Value::Null));
                };
                let (text, wrong) = match self.use_tool(tool, &params["arguments"], cancel) {
                    Ok(text) => (text, false),
                    Err(why) => (why, true),
                };
                // Whatever the tool, the secrets it shows are not for the
                // agent.
                let text = cut(self.ws.hide(&text));
                json!({ "content": [{ "type": "text", "text": text }], "isError": wrong })
            }
            _ => {
                let method = short(method, 100);
                return Err((-32601, format!("Method not found: {method}"), Value::Null));
            }
        };
        if modern || method == "server/discover" {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": is });
        }
        Ok(result)
    }

    /// What the agent is told of the server.
    fn instructions(&self) -> String {
        "What the editor VYRON understands of the project you work on. All of it only reads. Ask it before you change code that others rely on, and follow what the team wrote down.".into()
    }

    fn use_tool(
        &mut self,
        tool: &Tool,
        given: &Value,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        for (name, _, needed) in tool.takes {
            let value = &given[*name];
            if !value.is_string() && (*needed || !value.is_null()) {
                return Err(format!("{} needs \"{name}\", a text.", tool.name));
            }
        }
        let text = |name: &str| given[name].as_str().unwrap_or_default();
        let path = text("path");
        // The agent changes its files by itself, and says nothing of it.
        self.ws.forget_symbols();
        let ws = &mut self.ws;
        match tool.name {
            "project_health" => Ok(self.health(cancel)),
            "team_notes" => self.notes(path),
            "find_symbols" => ws.symbols(text("query"), path, cancel),
            "definition" => ws.definition(text("name"), cancel),
            "references" => ws.references(text("name"), path, cancel),
            "used_by" => ws.uses(text("name"), path, cancel),
            name => {
                let fact = match name {
                    "test_results" => Fact::Tests,
                    "imports" => Fact::Graph,
                    "dependencies" => Fact::Dependencies,
                    "hotspots" => Fact::Hotspots,
                    "experts" => Fact::Experts,
                    _ => Fact::History,
                };
                let told = ws.project_fact(fact, path, cancel)?;
                Ok(match (fact, self.lent.online) {
                    (Fact::Tests, _) | (_, 0) => told,
                    (_, 1) => format!(
                        "{told}\n1 file of the project is only online: this says nothing of it."
                    ),
                    (_, n) => format!(
                        "{told}\n{n} files of the project are only online: this says nothing of them."
                    ),
                })
            }
        }
    }

    /// The health of the project itself, that has a history.
    fn health(&self, cancel: &AtomicBool) -> String {
        let sources = self.ws.sources();
        let health = vyron_understand::health::scan(
            &self.lent.project,
            &crate::tools::excluded(&self.lent.exclude),
            sources.findings.clone(),
            None,
            sources.runs.clone(),
            cancel,
        );
        brief::health(&health)
    }

    /// What the team wrote down, as it is now in the project.
    fn notes(&self, path: &str) -> Result<String, String> {
        let memory = Memory::load(&self.lent.project)
            .map_err(|why| format!("What the team wrote down cannot be read: {why}"))?;
        let told = match path.trim() {
            "" | "." => memory.brief(MOST),
            path => {
                let (_, rel) = self.ws.resolve(path)?;
                let focus = Focus {
                    files: vec![rel],
                    ..Focus::default()
                };
                memory.brief_for(MOST, &focus)
            }
        };
        Ok(match told.is_empty() {
            true => "The team wrote nothing down about this.".into(),
            false => told,
        })
    }
}

/// All the versions the server speaks, the last one first.
fn spoken() -> Vec<&'static str> {
    std::iter::once(VERSION).chain(BEFORE).collect()
}

/// A text of [`MOST`] characters at most, that says when it was cut.
fn cut(text: String) -> String {
    match text.char_indices().nth(MOST) {
        Some((at, _)) => format!(
            "{}\n… (cut here: ask about one file or one folder)",
            &text[..at]
        ),
        None => text,
    }
}
