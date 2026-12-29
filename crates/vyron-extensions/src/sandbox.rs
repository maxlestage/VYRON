//! Where an extension runs: a Wasmtime sandbox.
//!
//! A module has no access to anything but what VYRON hands it: no file,
//! no network, no clock, no process. It is given a budget of work, of
//! time and of memory, and a fresh instance for every command, which
//! forgets everything once it has answered.
//!
//! What a module exports, version 1.0 of the interface ([`crate::api::MODULE`]):
//!
//! - `memory`;
//! - `vyron_api() -> i32`, optional: the version of the interface it was
//!   made for, the major version in the 16 high bits, the minor one in
//!   the 16 low bits; 1.0 when it has none. It must be the version its
//!   manifest says.
//! - `vyron_alloc(len: i32) -> i32`: room for `len` bytes, where VYRON
//!   writes what it gives;
//! - `vyron_run(ptr: i32, len: i32) -> i64`: runs a command; it is given
//!   the [`Request`] in JSON at `ptr`, and answers a [`Reply`] in JSON,
//!   its address in the 32 high bits, its length in the 32 low bits, 0
//!   for nothing to do.
//!
//! What it may import, from the module `vyron`:
//!
//! - `log(ptr: i32, len: i32)`: a line for the log of VYRON;
//! - `read_file(ptr: i32, len: i32) -> i64`: a file of the project, by
//!   its path in the project, with the permission
//!   [`Permission::ProjectRead`]; its content as `vyron_run` answers, or
//!   a negative [`READ_REFUSED`], [`READ_NOT_FOUND`], [`READ_TOO_BIG`];
//! - since version 1.2, with the permission [`Permission::Storage`], what it
//!   keeps ([`crate::storage`]), `place` being 0 for every project and 1 for
//!   the one open: `kept_get(place: i32, ptr: i32, len: i32) -> i64`, the text
//!   of this name as `read_file` answers; `kept_set(place: i32, ptr: i32,
//!   len: i32, text: i32, text_len: i32) -> i64` and `kept_forget(place: i32,
//!   ptr: i32, len: i32) -> i64`, 0 once done; `kept_names(place: i32) ->
//!   i64`, the names, a line each. Each answers a negative number when it
//!   cannot: [`KEPT_REFUSED`], [`KEPT_NOTHING`], [`KEPT_NO_PROJECT`],
//!   [`KEPT_FULL`], [`KEPT_BAD_NAME`]. What a command changed is written once
//!   it succeeded;
//! - since version 1.4, with the permission [`Permission::Panel`], what it
//!   shows beside the code: `panel_show(ptr: i32, len: i32) -> i64`, its panel
//!   in JSON ([`crate::panel`]), shown once the command succeeded, the last
//!   one if it says several; `panel_field(ptr: i32, len: i32) -> i64`, what
//!   the field of this name holds, and `panel_pressed() -> i64`, what was
//!   clicked, both as `read_file` answers. Each answers a negative number when
//!   it cannot: [`PANEL_REFUSED`], [`PANEL_NOTHING`], [`PANEL_TOO_BIG`];
//! - since version 1.5, `problem(path: i32, path_len: i32, line: i32, ptr: i32,
//!   len: i32)`: something wrong at this line, from 1, of this file of the
//!   project, or of the document when the path is empty ([`Problem`]);
//! - since version 1.9, `problem_at(path: i32, path_len: i32, line: i32, from:
//!   i32, to: i32, kind: i32, ptr: i32, len: i32)`: the same, about the
//!   characters of the line from `from`, counted from 1, up to `to`, which is
//!   not one of them, 0 and 0 for the whole line; `kind` is 1 for an error, 2
//!   for a warning, 3 for what is only to know ([`Kind`]); and, with the
//!   permission [`Permission::ProjectRead`], `list_files() -> i64`: the files
//!   of the project, a path each line, but those that keep secrets, 20,000 at
//!   most ([`MOST_FILES`]), as `read_file` answers;
//! - since version 1.6, with the permission [`Permission::Service`],
//!   `service_call(ptr: i32, len: i32) -> i64`: a request to its service
//!   ([`crate::service`]), in JSON: `{"method": "GET", "path": "…", "body":
//!   "…", "type": "…"}`, all of them texts, `path` alone needed. It answers in
//!   JSON as `read_file` does: `{"status": "200", "type": "…", "body": "…"}`,
//!   or `{"error": "…"}`, for the person; or a negative [`SERVICE_REFUSED`],
//!   [`SERVICE_TOO_BIG`].
//!
//! An extension written in Rythme has no module of its own: that of VYRON,
//! the interpreter of the language, is given its program with each command
//! ([`crate::rythme`]), within the same limits and with the same permissions.

use crate::api::{API, Api, FIRST, GO, PANELS, PLACES, PROBLEMS, SERVICE, STORAGE};
use crate::go;
use crate::manifest::{Manifest, Permission, api_mismatch};
use crate::panel::{MOST_PANEL, Panel, Pressed};
use crate::rythme;
use crate::service::{Answer as Answered, Call, Line, MOST_CALL, Talk};
use crate::storage::{
    Drawer, KEPT_BAD_NAME, KEPT_FULL, KEPT_NO_PROJECT, KEPT_NOTHING, KEPT_REFUSED, MOST_KEPT,
    MOST_NAME, Place, Unkept, Visit,
};
use crate::used::Uses;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use vyron_filesystem::project::list_files;
use vyron_filesystem::{Exclude, is_private};
use vyron_platform_core::permission::{Actor, Wish, refusal};
use wasmtime::{
    Caller, Config, Engine, Extern, Linker, Module, Store, StoreLimits, StoreLimitsBuilder, Trap,
    UpdateDeadline,
};

/// The work a command may do, counted in instructions, the same on every
/// computer: about a tenth of a second.
pub const FUEL: u64 = 1_000_000_000;
/// The time a command may take, whatever it spends it on: its work, or
/// what it asks VYRON to do (read files…), which its budget of work does
/// not count. It does not pass while its service answers, which has a limit of
/// its own ([`crate::service::WAITS`]).
pub const TIME: Duration = Duration::from_secs(3);
/// How often the time of a command is looked at.
const TICK: Duration = Duration::from_millis(50);
/// The memory a command may use.
pub const MEMORY: usize = 64 << 20;
/// The most elements its tables may hold: a table grows outside the
/// memory counted above.
pub const TABLE_ELEMENTS: usize = 10_000;
/// The most problems a command may say, and the longest text of one, in bytes:
/// what comes after is left out.
pub const MOST_PROBLEMS: usize = 200;
/// See [`MOST_PROBLEMS`].
pub const MOST_PROBLEM: usize = 1_000;
/// The most files of the project a command is told: those the nearest to its
/// root.
pub const MOST_FILES: usize = 20_000;
/// The most a command may answer, and a file it may read.
pub const MOST_BYTES: usize = 8 << 20;
/// The most lines a command may log.
pub const MOST_LOGS: usize = 200;

/// `read_file` without the permission.
pub const READ_REFUSED: i64 = -1;
/// `read_file` of a file that is not in the project.
pub const READ_NOT_FOUND: i64 = -2;
/// `read_file` of a file larger than [`MOST_BYTES`].
pub const READ_TOO_BIG: i64 = -3;

/// `panel_show`, `panel_field`… without the permission.
pub const PANEL_REFUSED: i64 = -1;
/// `panel_field` of a name no field has, or `panel_pressed` when the command
/// was not run from the panel.
pub const PANEL_NOTHING: i64 = -2;
/// `panel_show` of more than [`MOST_PANEL`].
pub const PANEL_TOO_BIG: i64 = -3;

/// `service_call` without the permission.
pub const SERVICE_REFUSED: i64 = -1;
/// `service_call` of more than [`MOST_CALL`].
pub const SERVICE_TOO_BIG: i64 = -2;

/// What a module may import from `vyron`.
const OFFERED: [&str; 2] = ["log", "read_file"];
/// The same, since the version of the interface that keeps something.
const KEEPS: [&str; 4] = ["kept_get", "kept_set", "kept_forget", "kept_names"];
/// The same, since the version of the interface that shows a panel.
const SHOWS: [&str; 3] = ["panel_show", "panel_field", "panel_pressed"];
/// The same, since the version of the interface that finds something wrong.
const FINDS: [&str; 1] = ["problem"];
/// The same, since the version of the interface that says exact places.
const PLACED: [&str; 2] = ["problem_at", "list_files"];
/// The same, since the version of the interface that talks to a service.
const TALKS: [&str; 1] = ["service_call"];

/// What a command is run on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Request {
    /// The command, by its id in the manifest.
    pub command: String,
    /// The language of the document: `rust`, `python`… empty for none.
    pub language: String,
    /// The language of the interface: `en`, `fr`, `es`.
    pub locale: String,
    /// The selected text, or the word at the caret, with
    /// [`Permission::EditorRead`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
    /// The whole document, with [`Permission::EditorRead`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The path of the document in the project, with
    /// [`Permission::EditorRead`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// What was clicked in its panel, and what the fields hold: none when the
    /// command was not run from it. Asked for by the module, not sent.
    #[serde(skip)]
    pub pressed: Option<Pressed>,
}

/// What a command answers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Reply {
    /// The text to put in place of the selection, or at the caret.
    pub replace_selection: Option<String>,
    /// A message to show.
    pub notify: Option<String>,
    /// The panel to show, with [`Permission::Panel`]: said by `panel_show`,
    /// not in the answer.
    #[serde(skip)]
    pub panel: Option<Panel>,
    /// What it found wrong: said by `problem`, not in the answer.
    #[serde(skip)]
    pub problems: Vec<Problem>,
}

/// Something a command found wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The file, as the extension says it: that of the document when it is
    /// empty.
    pub path: String,
    /// The line, from 1.
    pub line: usize,
    /// The first character of the line it is about, from 1, and the one after
    /// the last: 0 and 0 for the whole line.
    pub from: usize,
    /// See `from`.
    pub to: usize,
    /// How serious it is.
    pub kind: Kind,
    /// What is wrong.
    pub what: String,
}

/// How serious what a command finds is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// It has to be corrected.
    Error,
    /// Something to look at, as all that says nothing of it.
    #[default]
    Warning,
    /// Only to know: a step of a workflow passes with it.
    Info,
}

impl Kind {
    /// The number a module says it by; anything else is a warning.
    fn said(number: u32) -> Kind {
        match number {
            1 => Kind::Error,
            3 => Kind::Info,
            _ => Kind::Warning,
        }
    }
}

/// What a module is sent: a request, and for that of Rythme the program and
/// the name of its file.
#[derive(Serialize)]
struct Sent<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    program: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    main: Option<&'a str>,
    #[serde(flatten)]
    request: &'a Request,
}

/// What the module of Rythme answers: a reply, or what is wrong in the
/// program.
#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    error: Option<String>,
    #[serde(flatten)]
    reply: Reply,
}

/// What came of a command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Its answer.
    pub reply: Reply,
    /// What it logged.
    pub logs: Vec<String>,
}

/// Why a command did not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// It worked longer than [`FUEL`] or [`TIME`] allow.
    TooLong,
    /// It asked for more memory than [`MEMORY`].
    TooMuchMemory,
    /// It answered something it has no permission for.
    Refused(Permission),
    /// It is not a module VYRON can run: what is wrong.
    Invalid(String),
    /// It stopped on an error: which.
    Crashed(String),
    /// Its program, in Rythme, has an error, or says why it did nothing:
    /// where and what, in the language of the request.
    Program(String),
    /// What it keeps could not be read or written: why. Nothing of what it
    /// did is taken.
    Kept(String),
    /// The panel it describes is not one: what is wrong.
    Panel(String),
    /// It talks to a service, and the document keeps secrets: it is not given
    /// to it.
    Secret,
    /// Its files changed since it was installed.
    Modified,
    /// Its module was made for a version of the interface that is not the
    /// one its manifest says, or that this VYRON does not run.
    Api {
        /// What its module says.
        module: Api,
        /// What its manifest says.
        manifest: Api,
    },
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::TooLong => f.write_str("it worked too long"),
            RunError::TooMuchMemory => f.write_str("it asked for too much memory"),
            RunError::Refused(p) => write!(f, "it has no permission {}", p.key()),
            RunError::Invalid(e) => write!(f, "invalid module: {e}"),
            RunError::Crashed(e) => write!(f, "it stopped: {e}"),
            RunError::Program(e) => f.write_str(e),
            RunError::Kept(e) => write!(f, "what it keeps: {e}"),
            RunError::Panel(e) => write!(f, "its panel: {e}"),
            RunError::Secret => {
                f.write_str("it talks to a service: a file that keeps secrets is not given to it")
            }
            RunError::Modified => f.write_str("it was modified since it was installed"),
            RunError::Api { module, manifest } if module != manifest => write!(
                f,
                "its module was made for extension API {module}, its manifest says {manifest}"
            ),
            RunError::Api { module, .. } => api_mismatch(f, *module),
        }
    }
}

/// The engine every extension is compiled and run with.
#[derive(Clone)]
pub struct Sandbox {
    engine: Engine,
    /// What runs the extensions written in Rythme, compiled for the first
    /// one: it takes seconds and tens of megabytes, once for all of them.
    rythme: Arc<OnceLock<Result<Module, RunError>>>,
    /// The language an error of a program is told in at install, English
    /// when it is empty: a command gives its own.
    locale: String,
}

/// What a command has beside its request.
#[derive(Default)]
pub(crate) struct Means {
    /// Where it keeps something.
    pub drawer: Option<Drawer>,
    /// How it talks to its service: nothing leaves without it.
    pub talk: Option<Talk>,
    /// Whether it only looks: what it would change is not changed.
    pub looks: bool,
    /// What the list of the files of the project leaves out.
    pub exclude: Exclude,
}

/// What came of a command that ran.
pub(crate) struct Ran {
    pub reply: Result<Reply, RunError>,
    pub logs: Vec<String>,
    /// What it did with its permissions, even when it failed.
    pub uses: Uses,
}

impl Ran {
    pub(crate) fn failed(why: RunError) -> Ran {
        Ran {
            reply: Err(why),
            logs: Vec::new(),
            uses: Uses::default(),
        }
    }
}

/// What an extension runs: its module; or that of Rythme, and its program.
#[derive(Debug, Clone)]
pub(crate) struct Code {
    module: Module,
    program: Option<Arc<str>>,
}

impl fmt::Debug for Sandbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Sandbox")
    }
}

impl Default for Sandbox {
    fn default() -> Self {
        Sandbox::new()
    }
}

/// The state of an instance while it runs.
pub(crate) struct Host {
    limits: StoreLimits,
    may_read: bool,
    root: Option<PathBuf>,
    /// What the list of the files leaves out.
    exclude: Exclude,
    may_keep: bool,
    /// What it keeps; none when nothing can be.
    kept: Option<Visit>,
    may_show: bool,
    /// What was clicked in its panel, if it was run from it.
    pressed: Option<Pressed>,
    /// The panel it described last, in JSON.
    panel: Option<String>,
    problems: Vec<Problem>,
    /// Whether it used what version 1.9 of the interface added.
    placed: bool,
    /// Its service, when it has one. It is then not given the files that keep
    /// secrets, whether something can leave now or not: it may keep what it
    /// reads for another time.
    line: Option<Line>,
    logs: Vec<String>,
    /// What it did with its permissions.
    uses: Uses,
    /// The system of a module of Go.
    pub(crate) alone: go::Alone,
}

impl Host {
    /// Logs a line, as long as there is room.
    pub(crate) fn log(&mut self, line: String) {
        if self.logs.len() < MOST_LOGS {
            self.logs.push(line);
        }
    }

    /// The state of an instance with its limits, that may read a project
    /// or not.
    fn confined(project: Option<&Path>, may_read: bool) -> Host {
        Host {
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY)
                .table_elements(TABLE_ELEMENTS)
                .instances(1)
                .tables(4)
                .memories(1)
                .trap_on_grow_failure(true)
                .build(),
            may_read,
            root: project.map(Path::to_path_buf),
            exclude: Exclude::default(),
            may_keep: false,
            kept: None,
            may_show: false,
            pressed: None,
            panel: None,
            problems: Vec::new(),
            placed: false,
            line: None,
            logs: Vec::new(),
            uses: Uses::default(),
            alone: go::Alone::default(),
        }
    }
}

impl Sandbox {
    /// A new engine.
    pub fn new() -> Sandbox {
        let mut config = Config::new();
        config.consume_fuel(true);
        config.epoch_interruption(true);
        config.max_wasm_stack(1 << 20);
        // The settings above are fixed, and every test of this file makes
        // an engine with them: Wasmtime refuses only settings it does not
        // support, which would be a mistake of this code.
        let engine = Engine::new(&config).expect("a Wasmtime engine");
        Sandbox {
            engine,
            rythme: Arc::default(),
            locale: String::new(),
        }
    }

    /// The same, for a person who reads this language: `en`, `fr`, `es`.
    pub fn speaking(mut self, locale: &str) -> Sandbox {
        locale.clone_into(&mut self.locale);
        self
    }

    /// Compiles a module, and checks that it exports what VYRON calls and
    /// imports nothing else than VYRON offers.
    pub fn compile(&self, bytes: &[u8]) -> Result<Module, RunError> {
        self.compile_with(bytes, &[])
    }

    /// Compiles a module that may also import `more`, by module and name.
    fn compile_with(&self, bytes: &[u8], more: &[(&str, &str)]) -> Result<Module, RunError> {
        let module =
            Module::new(&self.engine, bytes).map_err(|e| RunError::Invalid(first_line(&e)))?;
        for name in ["memory", "vyron_alloc", "vyron_run"] {
            if module.get_export(name).is_none() {
                return Err(RunError::Invalid(format!("no export {name}")));
            }
        }
        for import in module.imports() {
            let asked = (import.module(), import.name());
            let ours = asked.0 == "vyron"
                && [&OFFERED[..], &KEEPS, &SHOWS, &FINDS, &TALKS, &PLACED]
                    .iter()
                    .any(|names| names.contains(&asked.1));
            let of_go = asked.0 == go::WASI && go::offers(asked.1);
            if !ours && !of_go && !more.contains(&asked) {
                return Err(RunError::Invalid(format!(
                    "unknown import {}::{}",
                    import.module(),
                    import.name()
                )));
            }
        }
        if go::is_of(&module) && module.get_export(go::STARTS).is_none() {
            return Err(RunError::Invalid(format!(
                "no export {}: go build -buildmode=c-shared",
                go::STARTS
            )));
        }
        Ok(module)
    }

    /// Compiles the module of an extension as [`Sandbox::compile`] does,
    /// and checks that it was made for the version of the interface its
    /// manifest says, one this VYRON runs.
    pub fn compile_for(&self, bytes: &[u8], manifest: &Manifest) -> Result<Module, RunError> {
        let module = self.compile(bytes)?;
        let made_for = self.api(&module)?;
        if made_for != manifest.api || !made_for.runs_on(API) {
            return Err(RunError::Api {
                module: made_for,
                manifest: manifest.api,
            });
        }
        if go::is_of(&module) && made_for < GO {
            return Err(RunError::Invalid(format!(
                "it is made for a system, as those of Go: that is of extension API {GO}, it says {made_for}"
            )));
        }
        // An older VYRON would say it is broken, and not what to update.
        let since = [
            (&KEEPS[..], STORAGE),
            (&SHOWS, PANELS),
            (&FINDS, PROBLEMS),
            (&TALKS, SERVICE),
        ];
        for (names, since) in since {
            let newer = |name: &str| names.contains(&name) && made_for < since;
            if let Some(import) = module.imports().find(|import| newer(import.name())) {
                return Err(RunError::Invalid(format!(
                    "vyron::{} is of extension API {since}, it says {made_for}",
                    import.name()
                )));
            }
        }
        Ok(module)
    }

    /// What the file of an extension runs, checked as far as it is without
    /// running it.
    pub(crate) fn load(&self, bytes: Vec<u8>, manifest: &Manifest) -> Result<Code, RunError> {
        if !manifest.is_rythme() {
            let module = self.compile_for(&bytes, manifest)?;
            return Ok(Code {
                module,
                program: None,
            });
        }
        let program = rythme::program(bytes, &manifest.main)?;
        let module = self.rythme.get_or_init(|| {
            let module = rythme::module().map_err(RunError::Invalid)?;
            self.compile_with(&module, &rythme::CLOCK)
        });
        Ok(Code {
            module: module.clone()?,
            program: Some(program.into()),
        })
    }

    /// Whether the file of an extension is one VYRON can run. A program is
    /// read, and must have its `run`: a wrong one is refused with its line.
    pub(crate) fn check(&self, bytes: &[u8], manifest: &Manifest) -> Result<(), RunError> {
        let code = self.load(bytes.to_vec(), manifest)?;
        if code.program.is_some() {
            // Without a command, nothing of it runs but its definitions.
            let request = Request {
                locale: self.locale.clone(),
                ..Request::default()
            };
            let means = Means::default();
            self.run_code(&code, manifest, None, means, request).reply?;
        }
        Ok(())
    }

    /// The version of the interface a module was made for: what its
    /// `vyron_api` answers, in an instance of its own with no permission;
    /// the first, 1.0, when it has none.
    pub fn api(&self, module: &Module) -> Result<Api, RunError> {
        if module.get_export("vyron_api").is_none() {
            return Ok(FIRST);
        }
        let mut store = Store::new(&self.engine, Host::confined(None, false));
        store.limiter(|h| &mut h.limits);
        let _clock = self.time(&mut store)?;
        let instance = begin(&linker(&self.engine, false, module)?, &mut store, module)?;
        let api = instance
            .get_typed_func::<(), u32>(&mut store, "vyron_api")
            .map_err(|e| RunError::Invalid(first_line(&e)))?;
        let packed = api.call(&mut store, ()).map_err(|e| failure(&e, &store))?;
        Ok(Api::unpacked(packed))
    }

    /// Gives a store its budget of work and of time, which runs out once
    /// what is returned is dropped.
    fn time(&self, store: &mut Store<Host>) -> Result<Clock, RunError> {
        store
            .set_fuel(FUEL)
            .map_err(|e| RunError::Invalid(first_line(&e)))?;
        // The clock ticks while it runs; at each tick, it stops once its
        // time is spent.
        // Never without its clock: a command that could not be stopped is
        // not run.
        let clock = Clock::start(&self.engine)
            .map_err(|e| RunError::Crashed(format!("its clock could not start: {e}")))?;
        let until = Instant::now() + TIME;
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(move |store| {
            let line = store.data().line.as_ref();
            let waited = line.map_or(Duration::ZERO, |line| line.waited);
            Ok(if Instant::now() < until + waited {
                UpdateDeadline::Continue(1)
            } else {
                UpdateDeadline::Interrupt
            })
        });
        Ok(clock)
    }

    /// Runs a command of a module, with the permissions of its manifest,
    /// in a project or none. What it is not allowed to read is taken out
    /// of the request.
    pub fn run(
        &self,
        module: &Module,
        manifest: &Manifest,
        project: Option<&Path>,
        request: Request,
    ) -> Result<Outcome, RunError> {
        let (reply, logs) = self.run_logged(module, manifest, project, request);
        reply.map(|reply| Outcome { reply, logs })
    }

    /// Runs a command as [`Sandbox::run`] does, and gives what it logged
    /// whatever came of it: when it fails, what it logged is what tells
    /// why.
    pub fn run_logged(
        &self,
        module: &Module,
        manifest: &Manifest,
        project: Option<&Path>,
        request: Request,
    ) -> (Result<Reply, RunError>, Vec<String>) {
        let code = Code {
            module: module.clone(),
            program: None,
        };
        let ran = self.run_code(&code, manifest, project, Means::default(), request);
        (ran.reply, ran.logs)
    }

    /// Runs a command of what [`Sandbox::load`] made ready, as
    /// [`Sandbox::run_logged`] does, with what else it has.
    pub(crate) fn run_code(
        &self,
        code: &Code,
        manifest: &Manifest,
        project: Option<&Path>,
        means: Means,
        mut request: Request,
    ) -> Ran {
        let document = request.path.clone().unwrap_or_default();
        if !manifest.may(Permission::EditorRead) {
            request.selection = None;
            request.text = None;
            request.path = None;
        }
        let path = request.path.as_deref();
        if manifest.service.is_some() && path.is_some_and(|path| is_secret(project, path)) {
            let mut ran = Ran::failed(RunError::Secret);
            ran.uses.refuse(Permission::EditorRead);
            return ran;
        }
        let mut host = Host::confined(project, manifest.may(Permission::ProjectRead));
        host.line = (manifest.service.clone())
            .map(|service| Line::new(service, means.talk, &request.locale));
        host.may_keep = manifest.may(Permission::Storage);
        host.exclude = means.exclude;
        host.kept = means.drawer.filter(|_| host.may_keep).map(Visit::new);
        host.may_show = manifest.may(Permission::Panel);
        host.pressed = request.pressed.take();
        if [&request.selection, &request.text, &request.path]
            .iter()
            .any(|given| given.as_ref().is_some_and(|given| !given.is_empty()))
        {
            host.uses.did(Permission::EditorRead, &document);
        }
        let mut store = Store::new(&self.engine, host);
        store.limiter(|h| &mut h.limits);
        let reply = self.answer(&mut store, code, manifest, &request);
        store.data_mut().whole_line();
        // Before what it keeps is written: a command whose panel is wrong
        // failed.
        let panel = store.data_mut().panel.take();
        let reply = reply.and_then(|reply| {
            let read = |text: String| {
                let sent = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                Panel::read(sent, manifest)
            };
            let panel = panel.map(read).transpose().map_err(RunError::Panel)?;
            let problems = std::mem::take(&mut store.data_mut().problems);
            // The module of Rythme is that of this VYRON, whatever its program
            // was made for: an older one would refuse it.
            if !problems.is_empty() && manifest.api < PROBLEMS {
                return Err(RunError::Invalid(format!(
                    "a problem is of extension API {PROBLEMS}, it says {}",
                    manifest.api
                )));
            }
            if store.data().placed && manifest.api < PLACES {
                return Err(RunError::Invalid(format!(
                    "a place in a line and the list of the files are of extension API {PLACES}, it says {}",
                    manifest.api
                )));
            }
            Ok(Reply {
                panel,
                problems,
                ..reply
            })
        });
        let reply = reply.and_then(|reply| match &store.data().kept {
            Some(kept) => kept.keep().map(|()| reply).map_err(|e| RunError::Kept(e.0)),
            None => Ok(reply),
        });
        let mut logs = std::mem::take(&mut store.data_mut().logs);
        if let Some(kept) = &mut store.data_mut().kept {
            logs.append(&mut kept.notes);
        }
        let mut uses = std::mem::take(&mut store.data_mut().uses);
        match &reply {
            Ok(reply) => {
                if reply.replace_selection.is_some() && !means.looks {
                    uses.did(Permission::EditorWrite, &document);
                }
                if reply.notify.is_some() {
                    uses.did(Permission::Notify, "");
                }
                if reply.panel.is_some() && !means.looks {
                    uses.did(Permission::Panel, "");
                }
            }
            Err(RunError::Refused(permission)) => uses.refuse(*permission),
            Err(_) => {}
        }
        Ran { reply, logs, uses }
    }

    /// What a command answers, in a store of its own.
    fn answer(
        &self,
        store: &mut Store<Host>,
        code: &Code,
        manifest: &Manifest,
        request: &Request,
    ) -> Result<Reply, RunError> {
        let _clock = self.time(store)?;
        let program = code.program.as_deref();
        let linker = linker(&self.engine, program.is_some(), &code.module)?;
        let instance = begin(&linker, store, &code.module)?;
        let main = program.map(|_| manifest.main.as_str());
        let input = serde_json::to_vec(&Sent {
            program,
            main,
            request,
        })
        .map_err(|e| RunError::Crashed(e.to_string()))?;
        let ptr = give(store, instance, &input).map_err(|e| failure(&e, store))?;
        let run = instance
            .get_typed_func::<(u32, u32), u64>(&mut *store, "vyron_run")
            .map_err(|e| RunError::Invalid(first_line(&e)))?;
        let packed = run
            .call(&mut *store, (ptr, input.len() as u32))
            .map_err(|e| failure(&e, store))?;
        let reply = if packed == 0 {
            Reply::default()
        } else {
            let (at, len) = ((packed >> 32) as usize, (packed & 0xFFFF_FFFF) as usize);
            if len > MOST_BYTES {
                return Err(RunError::Invalid("answer too long".into()));
            }
            let memory = instance
                .get_memory(&mut *store, "memory")
                .ok_or_else(|| RunError::Invalid("no memory".into()))?;
            let mut bytes = vec![0; len];
            memory
                .read(&*store, at, &mut bytes)
                .map_err(|_| RunError::Invalid("answer outside its memory".into()))?;
            let wrong = |e: serde_json::Error| RunError::Invalid(format!("answer: {e}"));
            // Only what VYRON wrote itself says what is wrong: from another
            // module, `error` is a field like any it does not know.
            if program.is_some() {
                let answer: Answer = serde_json::from_slice(&bytes).map_err(wrong)?;
                if let Some(error) = answer.error {
                    return Err(RunError::Program(error));
                }
                answer.reply
            } else {
                serde_json::from_slice(&bytes).map_err(wrong)?
            }
        };
        if reply.replace_selection.is_some() && !manifest.may(Permission::EditorWrite) {
            return Err(RunError::Refused(Permission::EditorWrite));
        }
        if reply.notify.is_some() && !manifest.may(Permission::Notify) {
            return Err(RunError::Refused(Permission::Notify));
        }
        Ok(reply)
    }
}

/// What makes the epochs of an engine go by while a command runs, until it
/// is dropped. Other commands that run at the same time only make them go
/// by faster: each looks at its own time.
struct Clock {
    over: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl Clock {
    /// An error when the system cannot start its thread.
    fn start(engine: &Engine) -> std::io::Result<Clock> {
        let over = Arc::new(AtomicBool::new(false));
        let engine = engine.clone();
        let done = over.clone();
        let thread = std::thread::Builder::new()
            .name("vyron-extension-clock".into())
            .spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    std::thread::park_timeout(TICK);
                    engine.increment_epoch();
                }
            })?
            .thread()
            .clone();
        Ok(Clock { over, thread })
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        self.thread.unpark();
    }
}

/// An instance of a module, that is ready to be called.
fn begin(
    linker: &Linker<Host>,
    store: &mut Store<Host>,
    module: &Module,
) -> Result<wasmtime::Instance, RunError> {
    let instance = linker.instantiate(&mut *store, module);
    let instance = instance.map_err(|e| failure(&e, store))?;
    if go::is_of(module) {
        let start = instance.get_typed_func::<(), ()>(&mut *store, go::STARTS);
        let start = start.map_err(|e| RunError::Invalid(first_line(&e)))?;
        start
            .call(&mut *store, ())
            .map_err(|e| failure(&e, store))?;
    }
    Ok(instance)
}

/// What VYRON offers a module; that of Rythme also asks for the time, and one
/// of Go for a system.
fn linker(engine: &Engine, rythme: bool, module: &Module) -> Result<Linker<Host>, RunError> {
    let mut linker = Linker::new(engine);
    if go::is_of(module) {
        go::link(&mut linker, module).map_err(|e| RunError::Invalid(first_line(&e)))?;
    }
    if rythme {
        // No extension has a clock: it is always the same moment.
        let [now, offset] = rythme::CLOCK;
        linker
            .func_wrap(now.0, now.1, || 0.0_f64)
            .and_then(|l| l.func_wrap(offset.0, offset.1, |_: f64| 0.0_f64))
            .map_err(|e| RunError::Invalid(first_line(&e)))?;
    }
    linker
        .func_wrap(
            "vyron",
            "log",
            |mut caller: Caller<'_, Host>, ptr: u32, len: u32| {
                let len = (len as usize).min(4096);
                let mut bytes = vec![0; len];
                if let Some(Extern::Memory(memory)) = caller.get_export("memory")
                    && memory.read(&caller, ptr as usize, &mut bytes).is_ok()
                {
                    let line = String::from_utf8_lossy(&bytes).into_owned();
                    caller.data_mut().log(line);
                }
            },
        )
        .map_err(|e| RunError::Invalid(first_line(&e)))?;
    linker
        .func_wrap(
            "vyron",
            "read_file",
            |mut caller: Caller<'_, Host>, ptr: u32, len: u32| -> wasmtime::Result<i64> {
                if !caller.data().may_read {
                    caller.data_mut().uses.refuse(Permission::ProjectRead);
                    return Ok(READ_REFUSED);
                }
                let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
                    return Ok(READ_NOT_FOUND);
                };
                let mut bytes = vec![0; (len as usize).min(4096)];
                if memory.read(&caller, ptr as usize, &mut bytes).is_err() {
                    return Ok(READ_NOT_FOUND);
                }
                let asked = String::from_utf8_lossy(&bytes).into_owned();
                let Some(file) = caller
                    .data()
                    .root
                    .as_deref()
                    .and_then(|root| inside(root, &asked))
                else {
                    return Ok(READ_NOT_FOUND);
                };
                let host = caller.data();
                if host.line.is_some() && is_secret(host.root.as_deref(), &asked) {
                    caller.data_mut().uses.refuse(Permission::ProjectRead);
                    return Ok(READ_REFUSED);
                }
                match std::fs::metadata(&file) {
                    Ok(m) if m.is_file() && m.len() as usize > MOST_BYTES => {
                        return Ok(READ_TOO_BIG);
                    }
                    Ok(m) if m.is_file() => {}
                    _ => return Ok(READ_NOT_FOUND),
                }
                let Ok(content) = std::fs::read(&file) else {
                    return Ok(READ_NOT_FOUND);
                };
                caller.data_mut().uses.did(Permission::ProjectRead, &asked);
                Ok(hand(&mut caller, &content)?.unwrap_or(READ_NOT_FOUND))
            },
        )
        .map_err(|e| RunError::Invalid(first_line(&e)))?;
    link_kept(&mut linker)
        .and_then(|()| link_panel(&mut linker))
        .and_then(|()| link_problem(&mut linker))
        .and_then(|()| link_files(&mut linker))
        .and_then(|()| link_service(&mut linker))
        .map_err(|e| RunError::Invalid(first_line(&e)))?;
    Ok(linker)
}

/// Whether a file keeps secrets, by its name in the project or by that of what
/// it leads to: an extension that talks to a service is not given it, as no
/// program of another is.
fn is_secret(root: Option<&Path>, path: &str) -> bool {
    let whole = root.map_or_else(|| PathBuf::from(path), |root| root.join(path));
    let real = whole.canonicalize().unwrap_or(whole);
    is_named_secret(path) || is_named_secret(&real.to_string_lossy())
}

/// Whether a file keeps secrets, by this name alone.
fn is_named_secret(path: &str) -> bool {
    // What Git keeps has the addresses of the project, and their keys.
    let git = path.split(['/', '\\']).any(|part| part == ".git");
    let wish = Wish::Send {
        private: git || is_private(path),
        stays_here: false,
    };
    refusal(Actor::External, &wish).is_some()
}

/// What the module sends and reads of its service, for the linker.
fn link_service(linker: &mut Linker<Host>) -> wasmtime::Result<()> {
    linker.func_wrap(
        "vyron",
        "service_call",
        |mut caller: Caller<'_, Host>, ptr: u32, len: u32| -> wasmtime::Result<i64> {
            if caller.data().line.is_none() {
                caller.data_mut().uses.refuse(Permission::Service);
                return Ok(SERVICE_REFUSED);
            }
            if len as usize > MOST_CALL {
                return Ok(SERVICE_TOO_BIG);
            }
            let asked = text(&mut caller, ptr, len, MOST_CALL).unwrap_or_default();
            let host = caller.data_mut();
            let Some(line) = &mut host.line else {
                return Ok(SERVICE_REFUSED);
            };
            let (answer, said) = match serde_json::from_str::<Call>(&asked) {
                Ok(call) => line.call(call),
                Err(why) => (Err(format!("not a request: {why}")), None),
            };
            match said {
                Some(said) => {
                    let shown = said.split(' ').nth(1).unwrap_or_default();
                    let shown = shown.trim_end_matches(':');
                    host.uses.did(Permission::Service, shown);
                    if host.logs.len() < MOST_LOGS {
                        host.logs.push(said);
                    }
                }
                None => host.uses.refuse(Permission::Service),
            }
            let answer = match answer {
                Ok(answer) => Told::Answer(answer),
                Err(error) => Told::Error { error },
            };
            let answer = serde_json::to_vec(&answer)?;
            Ok(hand(&mut caller, &answer)?.unwrap_or(SERVICE_REFUSED))
        },
    )?;
    Ok(())
}

/// What a module is told of its request.
#[derive(Serialize)]
#[serde(untagged)]
enum Told {
    Answer(Answered),
    Error { error: String },
}

/// The files of the project, for the linker: their paths in it, one by line.
///
/// Those that keep secrets are not among them, whatever the extension may do:
/// one that looks at every file does not read them without knowing it.
fn link_files(linker: &mut Linker<Host>) -> wasmtime::Result<()> {
    linker.func_wrap(
        "vyron",
        "list_files",
        |mut caller: Caller<'_, Host>| -> wasmtime::Result<i64> {
            let host = caller.data_mut();
            host.placed = true;
            if !host.may_read {
                host.uses.refuse(Permission::ProjectRead);
                return Ok(READ_REFUSED);
            }
            let Some(root) = host.root.as_deref() else {
                return Ok(READ_NOT_FOUND);
            };
            let none = AtomicBool::new(false);
            let (files, _) = list_files(root, &host.exclude, &none);
            let mut list = String::new();
            let named = files.iter().filter_map(|file| file.to_str());
            for file in named.filter(|file| !file.contains('\n')).take(MOST_FILES) {
                let file = file.replace('\\', "/");
                if list.len() + file.len() >= MOST_BYTES {
                    break;
                }
                // No link is among them: what they lead to has its own name.
                if !is_named_secret(&file) {
                    list.push_str(&file);
                    list.push('\n');
                }
            }
            host.uses.did(Permission::ProjectRead, "");
            Ok(hand(&mut caller, list.as_bytes())?.unwrap_or(READ_NOT_FOUND))
        },
    )?;
    Ok(())
}

/// What an extension finds wrong, for the linker.
fn link_problem(linker: &mut Linker<Host>) -> wasmtime::Result<()> {
    linker.func_wrap(
        "vyron",
        "problem",
        |mut caller: Caller<'_, Host>, path: u32, path_len: u32, line: u32, ptr: u32, len: u32| {
            let whole = ([line, 0, 0], Kind::Warning);
            found(&mut caller, [path, path_len], whole, [ptr, len]);
        },
    )?;
    linker.func_wrap(
        "vyron",
        "problem_at",
        |mut caller: Caller<'_, Host>,
         path: u32,
         path_len: u32,
         line: u32,
         from: u32,
         to: u32,
         kind: u32,
         ptr: u32,
         len: u32| {
            caller.data_mut().placed = true;
            let place = ([line, from, to], Kind::said(kind));
            found(&mut caller, [path, path_len], place, [ptr, len]);
        },
    )?;
    Ok(())
}

/// Keeps something a command found: the file, its place there with how serious
/// it is, and what it is.
fn found(caller: &mut Caller<'_, Host>, file: [u32; 2], place: ([u32; 3], Kind), what: [u32; 2]) {
    if caller.data().problems.len() == MOST_PROBLEMS {
        return;
    }
    let Some(path) = text(caller, file[0], file[1], 4096) else {
        return;
    };
    let what = some_text(caller, what[0], what[1], MOST_PROBLEM);
    let ([line, from, to], kind) = place;
    let (from, to) = (from as usize, to as usize);
    caller.data_mut().problems.push(Problem {
        path,
        line: (line as usize).max(1),
        from,
        // Without an end after its start, it goes on to the end of the line.
        to: if from > 0 && to > from { to } else { 0 },
        kind,
        what: what.trim().to_owned(),
    });
}

/// The start of a text of the memory of a module, `most` bytes of it.
pub(crate) fn some_text(caller: &mut Caller<'_, Host>, ptr: u32, len: u32, most: usize) -> String {
    let mut bytes = vec![0; (len as usize).min(most)];
    match caller.get_export("memory") {
        Some(Extern::Memory(memory)) if memory.read(&*caller, ptr as usize, &mut bytes).is_ok() => {
            String::from_utf8_lossy(&bytes).into_owned()
        }
        _ => String::new(),
    }
}

/// What an extension shows, for the linker.
fn link_panel(linker: &mut Linker<Host>) -> wasmtime::Result<()> {
    linker.func_wrap(
        "vyron",
        "panel_show",
        |mut caller: Caller<'_, Host>, ptr: u32, len: u32| -> i64 {
            if !caller.data().may_show {
                caller.data_mut().uses.refuse(Permission::Panel);
                return PANEL_REFUSED;
            }
            if len as usize > MOST_PANEL {
                return PANEL_TOO_BIG;
            }
            // What is not text is no panel: the command fails, and says so.
            let panel = text(&mut caller, ptr, len, MOST_PANEL).unwrap_or_default();
            caller.data_mut().panel = Some(panel);
            0
        },
    )?;
    linker.func_wrap(
        "vyron",
        "panel_field",
        |mut caller: Caller<'_, Host>, ptr: u32, len: u32| -> wasmtime::Result<i64> {
            let name = text(&mut caller, ptr, len, MOST_NAME).unwrap_or_default();
            hand_pressed(&mut caller, |pressed| pressed.fields.get(&name))
        },
    )?;
    linker.func_wrap(
        "vyron",
        "panel_pressed",
        |mut caller: Caller<'_, Host>| -> wasmtime::Result<i64> {
            hand_pressed(&mut caller, |pressed| Some(&pressed.with))
        },
    )?;
    Ok(())
}

/// Gives a module something of its panel, or the number that says why not.
fn hand_pressed(
    caller: &mut Caller<'_, Host>,
    what: impl FnOnce(&Pressed) -> Option<&String>,
) -> wasmtime::Result<i64> {
    let host = caller.data();
    if !host.may_show {
        return Ok(PANEL_REFUSED);
    }
    let Some(found) = host.pressed.as_ref().and_then(what).cloned() else {
        return Ok(PANEL_NOTHING);
    };
    Ok(hand(caller, found.as_bytes())?.unwrap_or(PANEL_NOTHING))
}

/// What an extension keeps, for the linker.
fn link_kept(linker: &mut Linker<Host>) -> wasmtime::Result<()> {
    linker.func_wrap(
        "vyron",
        "kept_get",
        |mut caller: Caller<'_, Host>, place: u32, ptr: u32, len: u32| -> wasmtime::Result<i64> {
            let Some(name) = text(&mut caller, ptr, len, MOST_NAME) else {
                return Ok(KEPT_BAD_NAME);
            };
            let found = visit(&mut caller, place, |kept, place| {
                Ok(kept.get(place, &name)?.map(str::to_owned))
            })?;
            hand_kept(&mut caller, found)
        },
    )?;
    linker.func_wrap(
        "vyron",
        "kept_names",
        |mut caller: Caller<'_, Host>, place: u32| -> wasmtime::Result<i64> {
            let found = visit(&mut caller, place, Visit::names)?;
            hand_kept(&mut caller, found)
        },
    )?;
    linker.func_wrap(
        "vyron",
        "kept_set",
        |mut caller: Caller<'_, Host>,
         place: u32,
         ptr: u32,
         len: u32,
         value: u32,
         value_len: u32|
         -> wasmtime::Result<i64> {
            let Some(name) = text(&mut caller, ptr, len, MOST_NAME) else {
                return Ok(KEPT_BAD_NAME);
            };
            if value_len as usize > MOST_KEPT {
                return Ok(KEPT_FULL);
            }
            let Some(value) = text(&mut caller, value, value_len, MOST_KEPT) else {
                return Ok(KEPT_BAD_NAME);
            };
            let done = visit(&mut caller, place, |kept, place| {
                kept.set(place, &name, Some(value)).map(Ok)
            })?;
            Ok(done.unwrap_or_else(|why| why))
        },
    )?;
    linker.func_wrap(
        "vyron",
        "kept_forget",
        |mut caller: Caller<'_, Host>, place: u32, ptr: u32, len: u32| -> wasmtime::Result<i64> {
            let Some(name) = text(&mut caller, ptr, len, MOST_NAME) else {
                return Ok(KEPT_BAD_NAME);
            };
            let done = visit(&mut caller, place, |kept, place| {
                kept.set(place, &name, None).map(Ok)
            })?;
            Ok(done.unwrap_or_else(|why| why))
        },
    )?;
    Ok(())
}

/// Does something with what the extension that runs keeps, or says why not.
fn visit<T>(
    caller: &mut Caller<'_, Host>,
    place: u32,
    with: impl FnOnce(&mut Visit, Place) -> Result<Result<T, i64>, Unkept>,
) -> wasmtime::Result<Result<T, i64>> {
    let host = caller.data_mut();
    if !host.may_keep {
        host.uses.refuse(Permission::Storage);
        return Ok(Err(KEPT_REFUSED));
    }
    let (Some(kept), Some(place)) = (host.kept.as_mut(), Place::of(place)) else {
        return Ok(Err(KEPT_NO_PROJECT));
    };
    let done = with(kept, place)?;
    if done.is_ok() {
        host.uses.did(Permission::Storage, "");
    }
    Ok(done)
}

/// A text of the memory of a module, of `most` bytes at most.
fn text(caller: &mut Caller<'_, Host>, ptr: u32, len: u32, most: usize) -> Option<String> {
    let len = Some(len as usize).filter(|len| *len <= most)?;
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return None;
    };
    let mut bytes = vec![0; len];
    memory.read(&*caller, ptr as usize, &mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

/// Gives a module a text it keeps, or the number that says why not.
fn hand_kept(caller: &mut Caller<'_, Host>, found: Result<String, i64>) -> wasmtime::Result<i64> {
    match found {
        Ok(text) => Ok(hand(caller, text.as_bytes())?.unwrap_or(KEPT_NOTHING)),
        Err(why) => Ok(why),
    }
}

/// Gives a module bytes, where it makes room: their address in the 32 high
/// bits, their length in the 32 low bits. None when it exports nothing to
/// make room with.
fn hand(caller: &mut Caller<'_, Host>, bytes: &[u8]) -> wasmtime::Result<Option<i64>> {
    let (Some(Extern::Func(alloc)), Some(Extern::Memory(memory))) = (
        caller.get_export("vyron_alloc"),
        caller.get_export("memory"),
    ) else {
        return Ok(None);
    };
    let alloc = alloc.typed::<u32, u32>(&*caller)?;
    let at = alloc.call(&mut *caller, bytes.len() as u32)?;
    memory.write(&mut *caller, at as usize, bytes)?;
    Ok(Some((i64::from(at) << 32) | bytes.len() as i64))
}

/// Writes bytes into the memory of an instance, where it made room.
fn give(
    store: &mut Store<Host>,
    instance: wasmtime::Instance,
    bytes: &[u8],
) -> wasmtime::Result<u32> {
    let alloc = instance.get_typed_func::<u32, u32>(&mut *store, "vyron_alloc")?;
    let at = alloc.call(&mut *store, bytes.len() as u32)?;
    let memory = instance
        .get_memory(&mut *store, "memory")
        .ok_or_else(|| wasmtime::format_err!("no memory"))?;
    memory.write(&mut *store, at as usize, bytes)?;
    Ok(at)
}

/// A file of a project by its path in it, never outside: no absolute path,
/// no `..`, no link that leads out.
pub fn inside(root: &Path, asked: &str) -> Option<PathBuf> {
    let relative = Path::new(asked);
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let file = root.join(relative).canonicalize().ok()?;
    file.starts_with(&root).then_some(file)
}

/// Why a call failed, from what it trapped on.
fn failure(error: &wasmtime::Error, store: &Store<Host>) -> RunError {
    let trap = error.downcast_ref::<Trap>();
    if matches!(trap, Some(Trap::OutOfFuel | Trap::Interrupt)) {
        return RunError::TooLong;
    }
    if let Some(unkept) = error.downcast_ref::<Unkept>() {
        return RunError::Kept(unkept.0.clone());
    }
    if store.get_fuel().is_ok_and(|f| f == 0) {
        return RunError::TooLong;
    }
    let text = format!("{error:#}");
    if text.contains("forcing trap when growing memory")
        || text.contains("forcing trap when growing table")
    {
        return RunError::TooMuchMemory;
    }
    let unreachable = trap == Some(&Trap::UnreachableCodeReached);
    if let Some(why) = store.data().alone.why(unreachable) {
        return RunError::Crashed(why.to_owned());
    }
    // The trap says what happened; the first line, only that there is one.
    RunError::Crashed(trap.map_or_else(|| first_line(error), Trap::to_string))
}

/// The first line of an error, without its backtrace.
fn first_line(error: &wasmtime::Error) -> String {
    let text = format!("{error:#}");
    text.lines().next().unwrap_or_default().to_owned()
}
