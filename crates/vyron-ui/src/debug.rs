//! The debugger: breakpoints in the margin of the editor, a session with
//! the debugger of the language (lldb-dap or GDB for Rust, C and C++,
//! debugpy for Python, `rythme dap`), the line where the program stopped lit in the
//! editor, and a panel with the call stack, the variables and a console
//! where expressions are evaluated.
//!
//! F5 builds what must be built (Cargo, the C compiler), starts the
//! program and stops at the breakpoints; F10, F11 and Shift+F11 go a step
//! further, F5 again lets the program go on, Shift+F5 stops it.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{BottomView, Workbench};
use egui::{
    Color32, Frame, Id, Key, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Strings};
use vyron_dap::adapters::{self, Kind, Plan, Problem};
use vyron_dap::{Incoming, Session, Value, json};
pub use vyron_editor_view::debug::{Breakpoints, Mark, Moved, moved_lines};
use vyron_panel::task::{Ended, Task as Work};
pub use vyron_panels::debug::*;

/// The scope to open after `reference`, which has no variable: the next one
/// that costs little to read, if those before it have none either.
fn next_scope(run: &Run, reference: i64) -> Option<i64> {
    let mut cheap = run.scopes.iter().filter(|s| !s.expensive);
    for scope in cheap.by_ref() {
        if run
            .variables
            .get(&scope.reference)
            .is_none_or(|v| !v.is_empty())
        {
            return None;
        }
        if scope.reference == reference {
            break;
        }
    }
    let next = cheap.next()?.reference;
    (!run.variables.contains_key(&next)).then_some(next)
}

impl Workbench {
    /// Shows the debugger in the bottom panel.
    pub(crate) fn show_debugger(&mut self) {
        self.layout.bottom = BottomView::Debug;
        if !self.config.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
    }

    /// The commands of the debugger.
    pub(crate) fn debug_command(&mut self, command: CommandId) {
        match command {
            CommandId::StartDebugging => {
                if self.running.debug.is_stopped() {
                    self.debug_step("continue");
                } else if self.running.debug.run.is_none() {
                    self.start_debugging();
                }
            }
            CommandId::StopDebugging => self.stop_debugging(),
            CommandId::RestartDebugging => {
                let file = self.running.debug.run.as_ref().map(|r| r.file.clone());
                self.stop_debugging();
                if let Some(file) = file {
                    self.start_debugging_file(file);
                } else {
                    self.start_debugging();
                }
            }
            CommandId::PauseDebugging => {
                if let Some(run) = self.running.debug.run.as_mut()
                    && run.phase == Phase::Running
                {
                    // A thread that exists: the last one that stopped, or
                    // one the debugger names.
                    match run.threads.first() {
                        Some(&thread) => {
                            run.ask("pause", json!({ "threadId": thread }), Pending::Other);
                        }
                        None => run.ask("threads", json!({}), Pending::Threads { pause: true }),
                    }
                }
            }
            CommandId::StepOver => self.debug_step("next"),
            CommandId::StepInto => self.debug_step("stepIn"),
            CommandId::StepOut => self.debug_step("stepOut"),
            CommandId::ToggleBreakpoint => {
                if let Some(i) = self.active {
                    let d = &mut self.docs[i];
                    let (line, _) = d.buffer.caret_position();
                    d.breakpoints.toggle(line);
                }
            }
            CommandId::RemoveAllBreakpoints => {
                for d in &mut self.docs {
                    if !d.breakpoints.marks.is_empty() {
                        d.breakpoints.marks.clear();
                        d.breakpoints.dirty = true;
                    }
                }
                self.running.debug.closed.clear();
            }
            CommandId::ShowDebugger => self.show_debugger(),
            _ => {}
        }
    }

    /// Debugs every file with this adapter, started in `cwd`, nothing
    /// built; each request waits `within` for its answer (tests).
    #[doc(hidden)]
    pub fn use_debug_adapter(&mut self, program: PathBuf, cwd: PathBuf, within: Duration) {
        self.use_debug_adapter_of(Kind::Lldb, program, cwd, within);
    }

    /// The same, for an adapter that speaks as `kind` does (tests).
    #[doc(hidden)]
    pub fn use_debug_adapter_of(
        &mut self,
        kind: Kind,
        program: PathBuf,
        cwd: PathBuf,
        within: Duration,
    ) {
        let adapter = adapters::Adapter {
            kind,
            program,
            args: Vec::new(),
        };
        self.running.debug.adapter = Some((adapter, cwd, within));
    }

    /// Debugs the active file.
    fn start_debugging(&mut self) {
        let t = self.strings();
        let Some(path) = self.active.and_then(|i| self.docs[i].path.clone()) else {
            self.show_debugger();
            self.running.debug.say(Voice::Problem, t.dbg_no_file);
            return;
        };
        self.start_debugging_file(path);
    }

    /// Debugs a file: saves, builds, starts.
    fn start_debugging_file(&mut self, file: PathBuf) {
        if !self.may_run(&file) {
            let t = self.strings();
            self.say(vyron_core::log::Level::Warn, t.trust_first.to_owned());
            return;
        }
        self.show_debugger();
        self.running.debug.console.clear();
        self.running.debug.location = None;
        self.save_all();
        self.running.debug.run = Some(Run::new(file));
    }

    /// Ends the session.
    pub(crate) fn stop_debugging(&mut self) {
        self.running.debug.values_dirty = true;
        if self.running.debug.run.take().is_some() {
            let t = self.strings();
            self.running.debug.say(Voice::Info, t.dbg_ended);
        }
        self.running.debug.location = None;
    }

    /// Lets the program go on, or a step further.
    fn debug_step(&mut self, command: &str) {
        self.running.debug.values_dirty = true;
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let Phase::Stopped(thread, _) = run.phase else {
            return;
        };
        run.ask(command, json!({ "threadId": thread }), Pending::Other);
        run.phase = Phase::Running;
        run.forget_stop();
        self.running.debug.location = None;
    }

    /// Follows the session: the build, then what the debugger says.
    pub(crate) fn debug_poll(&mut self) {
        // The breakpoints follow the text even when the editor is not drawn.
        for d in &mut self.docs {
            d.breakpoints.follow(d.buffer.rope(), d.buffer.version());
        }
        let saving = self.docs.iter().any(|d| d.saving.is_some());
        let top = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let repaint = self.repaint.clone();
        let chosen = self.running.debug.adapter.clone();
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        match run.phase {
            Phase::Saving => {
                if saving {
                    return;
                }
                run.phase = Phase::Building;
                let file = run.file.clone();
                let language = run.language;
                let prep = Work::spawn("vyron-debug-prepare", &repaint, move |w| {
                    let mut say = |line: String| w.send(line);
                    let result = match chosen {
                        Some((adapter, cwd, _)) => Ok(Plan {
                            launch: adapters::launch_arguments(adapter.kind, &file, &cwd),
                            adapter,
                            cwd,
                        }),
                        None => adapters::prepare(
                            &file,
                            language,
                            top.as_deref(),
                            &mut say,
                            w.stop_flag(),
                        ),
                    };
                    match result {
                        Ok(plan) => Prep::Ready(Box::new(plan)),
                        Err(p) => Prep::Failed(p),
                    }
                });
                run.prep = Some(prep);
            }
            Phase::Building => self.debug_poll_build(),
            _ => self.debug_poll_session(),
        }
        if std::mem::take(&mut self.running.debug.values_dirty) {
            self.update_inline_values();
        }
    }

    /// Writes the values of the variables at the end of the lines that use
    /// them, from the head of the function where the program stopped down
    /// to the line where it stopped.
    fn update_inline_values(&mut self) {
        for d in &mut self.docs {
            d.view.inline_values.clear();
        }
        let Some((path, stop)) = self.running.debug.location.clone() else {
            return;
        };
        let Some(run) = self.running.debug.run.as_ref() else {
            return;
        };
        let mut shown: Vec<(String, String)> = Vec::new();
        for scope in &run.scopes {
            if let Some(vars) = run.variables.get(&scope.reference) {
                for v in vars {
                    shown.push((v.name.clone(), value_of(run, v)));
                }
            }
        }
        let mut known: HashMap<&str, &str> = HashMap::new();
        for (name, value) in &shown {
            known.entry(name.as_str()).or_insert(value.as_str());
        }
        if known.is_empty() {
            return;
        }
        let Some(doc) = self.docs.iter_mut().find(|d| d.is_file(&path)) else {
            return;
        };
        let rope = doc.buffer.rope();
        let stop = stop.min(rope.len_lines().saturating_sub(1));
        doc.view.inline_values = inline_values(rope, stop, &known);
    }

    fn debug_poll_build(&mut self) {
        let t = self.strings();
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let Some(prep) = &mut run.prep else {
            return;
        };
        let mut said = prep.items();
        let end = prep.poll().map(|ended| match ended {
            Ended::Done(prep) => prep,
            // Getting ready stopped before its end: the session ends,
            // saying so, rather than stay getting ready for ever.
            Ended::Lost => Prep::Failed(Problem::Other(fill(t.task_lost, &[&t.debug]))),
        });
        if end.is_some() {
            said.extend(prep.items());
        }
        for line in said {
            self.running.debug.say(Voice::Info, line);
        }
        match end {
            Some(Prep::Ready(plan)) => {
                let wake = self.waker();
                let Some(run) = self.running.debug.run.as_mut() else {
                    return;
                };
                run.prep = None;
                let within = self
                    .running
                    .debug
                    .adapter
                    .as_ref()
                    .map(|(_, _, within)| *within);
                match Session::start(&plan.adapter.program, &plan.adapter.args, &plan.cwd, wake) {
                    Ok(mut session) => {
                        if let Some(within) = within {
                            session.set_timeout(within);
                        }
                        let kind = plan.adapter.kind;
                        let label = format!(
                            "{} · {}",
                            run.file
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                            kind.name()
                        );
                        run.session = Some(session);
                        run.plan = Some(*plan);
                        run.phase = Phase::Starting;
                        let locale = match t.commands[0] {
                            "Nouveau" => "fr",
                            "Nuevo" => "es",
                            _ => "en",
                        };
                        run.ask(
                            "initialize",
                            adapters::initialize_arguments(kind, locale),
                            Pending::Initialize,
                        );
                        self.running
                            .debug
                            .say(Voice::Info, fill(t.dbg_starting, &[&label]));
                    }
                    Err(e) => {
                        self.running.debug.run = None;
                        let name = plan.adapter.program.display().to_string();
                        self.running.debug.say(
                            Voice::Problem,
                            fill(t.dbg_adapter_closed, &[&format!("{name}: {e}")]),
                        );
                    }
                }
            }
            Some(Prep::Failed(Problem::Cancelled)) => self.running.debug.run = None,
            Some(Prep::Failed(problem)) => {
                self.running.debug.run = None;
                self.running
                    .debug
                    .say(Voice::Problem, problem_text(t, &problem));
            }
            _ => {}
        }
    }

    /// Sends the breakpoints of every file that has some, or that had some.
    fn send_breakpoints(&mut self, all: bool) {
        let mut files: Vec<(PathBuf, Vec<usize>)> = Vec::new();
        for d in &mut self.docs {
            if let Some(path) = &d.path
                && (all && !d.breakpoints.marks.is_empty() || d.breakpoints.dirty)
            {
                files.push((path.clone(), d.breakpoints.lines()));
                d.breakpoints.dirty = false;
            }
        }
        if all {
            for (path, lines) in &self.running.debug.closed {
                files.push((path.clone(), lines.clone()));
            }
        }
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        for (path, lines) in files {
            let breakpoints: Vec<Value> = lines.iter().map(|l| json!({ "line": l + 1 })).collect();
            run.ask(
                "setBreakpoints",
                json!({
                    "source": { "path": path, "name": path.file_name().map(|n| n.to_string_lossy().into_owned()) },
                    "breakpoints": breakpoints,
                }),
                Pending::Breakpoints(path),
            );
        }
    }

    fn launch(&mut self) {
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        if run.launched {
            return;
        }
        run.launched = true;
        let arguments = run
            .plan
            .as_ref()
            .map(|p| p.launch.clone())
            .unwrap_or_default();
        run.ask("launch", arguments, Pending::Launch);
    }

    fn configure(&mut self) {
        if self.running.debug.run.as_ref().is_none_or(|r| r.configured) {
            return;
        }
        self.send_breakpoints(true);
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        run.configured = true;
        run.ask(
            "setExceptionBreakpoints",
            json!({ "filters": [] }),
            Pending::Other,
        );
        let launches_last = run.kind().is_some_and(Kind::launches_last);
        if launches_last {
            // The breakpoints are asked for already: they come first.
            self.launch();
        }
        if let Some(run) = self.running.debug.run.as_mut() {
            run.ask("configurationDone", json!({}), Pending::Configured);
        }
    }

    fn debug_poll_session(&mut self) {
        let t = self.strings();
        // Breakpoints changed while the session runs.
        if self
            .running
            .debug
            .run
            .as_ref()
            .is_some_and(|r| r.configured)
            && self.docs.iter().any(|d| d.breakpoints.dirty)
        {
            self.send_breakpoints(false);
        }
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let Some(session) = run.session.as_mut() else {
            return;
        };
        let messages = session.poll();
        // Asked again when the next request runs out of time.
        if let Some(at) = session.next_deadline()
            && let Some(ctx) = self.repaint.get()
        {
            ctx.request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
        }
        for message in messages {
            match message {
                Incoming::Response {
                    request_seq,
                    command,
                    result,
                } => {
                    let Some(run) = self.running.debug.run.as_mut() else {
                        return;
                    };
                    let what = run.pending.remove(&request_seq).unwrap_or(Pending::Other);
                    match result {
                        Ok(body) => self.debug_answer(what, body),
                        Err(e) => {
                            // Without these, the program never starts.
                            if matches!(
                                what,
                                Pending::Launch | Pending::Initialize | Pending::Configured
                            ) {
                                self.running
                                    .debug
                                    .say(Voice::Problem, format!("{command}: {e}"));
                                self.stop_debugging();
                                return;
                            }
                            if matches!(what, Pending::Evaluate) {
                                self.running.debug.say(Voice::Problem, e);
                            } else {
                                tracing::debug!("debugger: {command}: {e}");
                            }
                        }
                    }
                }
                Incoming::TimedOut {
                    request_seq,
                    command,
                    after,
                } => {
                    let Some(run) = self.running.debug.run.as_mut() else {
                        return;
                    };
                    let what = run.pending.remove(&request_seq).unwrap_or(Pending::Other);
                    let secs = after.as_secs_f32();
                    let secs = if secs >= 1.0 {
                        format!("{secs:.0}")
                    } else {
                        format!("{secs:.1}")
                    };
                    self.running
                        .debug
                        .say(Voice::Problem, fill(t.dbg_no_answer, &[&command, &secs]));
                    // Without an answer to these, the session cannot go on.
                    if matches!(
                        what,
                        Pending::Initialize | Pending::Launch | Pending::Configured
                    ) {
                        self.stop_debugging();
                        return;
                    }
                }
                Incoming::Event { event, body } => self.debug_event(&event, body),
                Incoming::Request { seq, command, .. } => {
                    if let Some(s) = self
                        .running
                        .debug
                        .run
                        .as_mut()
                        .and_then(|r| r.session.as_mut())
                    {
                        s.respond(seq, &command, false, json!({}));
                    }
                }
                Incoming::Closed(why) => {
                    if self.running.debug.run.is_some() {
                        let why = why.lines().last().unwrap_or_default().to_owned();
                        if !why.is_empty() {
                            self.running
                                .debug
                                .say(Voice::Problem, fill(t.dbg_adapter_closed, &[&why]));
                        }
                        self.stop_debugging();
                    }
                    return;
                }
            }
        }
    }

    fn debug_answer(&mut self, what: Pending, body: Value) {
        // The answer of an older stop, or of another frame: it is dropped.
        if let Pending::StackTrace(epoch) | Pending::Scopes(epoch) | Pending::Variables(epoch, _) =
            what
            && self
                .running
                .debug
                .run
                .as_ref()
                .is_none_or(|r| r.epoch != epoch)
        {
            return;
        }
        match what {
            Pending::Initialize => {
                let launches_last = self
                    .running
                    .debug
                    .run
                    .as_ref()
                    .and_then(Run::kind)
                    .is_some_and(Kind::launches_last);
                if !launches_last {
                    self.launch();
                }
            }
            Pending::Launch => {
                if let Some(run) = self.running.debug.run.as_mut()
                    && run.phase == Phase::Starting
                {
                    run.phase = Phase::Running;
                }
            }
            Pending::Configured | Pending::Other => {}
            Pending::Breakpoints(path) => {
                let placed: Vec<(usize, bool)> = body["breakpoints"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .map(|b| {
                                (
                                    b["line"]
                                        .as_u64()
                                        .map_or(0, |l| l.saturating_sub(1) as usize),
                                    b["verified"].as_bool().unwrap_or(false),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(d) = self.docs.iter_mut().find(|d| d.is_file(&path))
                    && d.breakpoints.marks.len() == placed.len()
                {
                    for (m, (line, verified)) in d.breakpoints.marks.iter_mut().zip(placed) {
                        m.verified = Some(verified);
                        if verified && line > 0 {
                            m.line = line;
                        }
                    }
                    d.breakpoints.marks.sort_by_key(|m| m.line);
                    d.breakpoints.marks.dedup_by_key(|m| m.line);
                }
            }
            Pending::Threads { pause } => {
                let threads: Vec<i64> = body["threads"]
                    .as_array()
                    .map(|list| list.iter().filter_map(|t| t["id"].as_i64()).collect())
                    .unwrap_or_default();
                let Some(run) = self.running.debug.run.as_mut() else {
                    return;
                };
                for &thread in threads.iter().rev() {
                    if !run.threads.contains(&thread) {
                        run.threads.push(thread);
                    }
                }
                if pause
                    && run.phase == Phase::Running
                    && let Some(&thread) = run.threads.first()
                {
                    run.ask("pause", json!({ "threadId": thread }), Pending::Other);
                }
            }
            Pending::StackTrace(_) => {
                let frames: Vec<StackFrame> = body["stackFrames"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .map(|f| StackFrame {
                                id: f["id"].as_i64().unwrap_or(0),
                                name: f["name"].as_str().unwrap_or("?").to_owned(),
                                path: f["source"]["path"].as_str().map(PathBuf::from),
                                line: f["line"].as_u64().unwrap_or(1).saturating_sub(1) as usize,
                                column: f["column"].as_u64().unwrap_or(1).saturating_sub(1)
                                    as usize,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // The first frame that has a file of the person.
                let first = frames
                    .iter()
                    .position(|f| f.path.as_ref().is_some_and(|p| p.is_file()))
                    .unwrap_or(0);
                if let Some(run) = self.running.debug.run.as_mut() {
                    run.frames = frames;
                }
                self.choose_frame(first);
            }
            Pending::Scopes(epoch) => {
                let scopes: Vec<Scope> = body["scopes"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .map(|s| Scope {
                                name: s["name"].as_str().unwrap_or("?").to_owned(),
                                reference: s["variablesReference"].as_i64().unwrap_or(0),
                                expensive: s["expensive"].as_bool().unwrap_or(false),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let Some(run) = self.running.debug.run.as_mut() else {
                    return;
                };
                // The first scope is open, the others when asked.
                if let Some(first) = scopes.iter().find(|s| !s.expensive) {
                    run.open.insert(first.reference);
                }
                let open: Vec<i64> = scopes
                    .iter()
                    .filter(|s| run.open.contains(&s.reference))
                    .map(|s| s.reference)
                    .collect();
                run.scopes = scopes;
                for reference in open {
                    run.ask(
                        "variables",
                        json!({ "variablesReference": reference }),
                        Pending::Variables(epoch, reference),
                    );
                }
            }
            Pending::Variables(epoch, reference) => {
                let variables: Vec<Variable> = body["variables"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .map(|v| Variable {
                                name: v["name"].as_str().unwrap_or("?").to_owned(),
                                value: v["value"].as_str().unwrap_or_default().to_owned(),
                                kind: v["type"].as_str().unwrap_or_default().to_owned(),
                                reference: v["variablesReference"].as_i64().unwrap_or(0),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(run) = self.running.debug.run.as_mut() {
                    // The members of the variables of a scope, one level,
                    // to show a structure by its fields.
                    if run.scopes.iter().any(|s| s.reference == reference) {
                        for v in variables.iter().filter(|v| v.reference > 0).take(24) {
                            if !run.variables.contains_key(&v.reference) {
                                run.ask(
                                    "variables",
                                    json!({ "variablesReference": v.reference }),
                                    Pending::Variables(epoch, v.reference),
                                );
                            }
                        }
                    }
                    let empty = variables.is_empty();
                    run.variables.insert(reference, variables);
                    // Nothing in the scopes open so far (a script stopped
                    // outside of its functions): the next one opens.
                    if empty && let Some(next) = next_scope(run, reference) {
                        run.open.insert(next);
                        run.ask(
                            "variables",
                            json!({ "variablesReference": next }),
                            Pending::Variables(epoch, next),
                        );
                    }
                }
                self.running.debug.values_dirty = true;
            }
            Pending::Evaluate => {
                let result = body["result"].as_str().unwrap_or_default().to_owned();
                self.running.debug.say(Voice::Value, result);
            }
        }
    }

    /// Shows a frame of the call stack: its line in the editor, its variables.
    fn choose_frame(&mut self, index: usize) {
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let Some(frame) = run.frames.get(index).cloned() else {
            return;
        };
        run.frame = index;
        run.scopes.clear();
        run.variables.clear();
        run.epoch += 1;
        let epoch = run.epoch;
        run.ask(
            "scopes",
            json!({ "frameId": frame.id }),
            Pending::Scopes(epoch),
        );
        if let Some(path) = frame.path.filter(|p| p.is_file()) {
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            self.running.debug.location = Some((path.clone(), frame.line));
            self.running.debug.values_dirty = true;
            self.open_at(path, frame.line, frame.column);
        }
    }

    fn debug_event(&mut self, event: &str, body: Value) {
        let t = self.strings();
        match event {
            "initialized" => self.configure(),
            "stopped" => {
                let Some(run) = self.running.debug.run.as_mut() else {
                    return;
                };
                // Without its thread (all stopped): the last one known.
                let thread = body["threadId"]
                    .as_i64()
                    .or_else(|| run.threads.first().copied())
                    .unwrap_or(1);
                run.thread_seen(thread);
                let reason = body["reason"].as_str().unwrap_or("pause").to_owned();
                run.phase = Phase::Stopped(thread, reason.clone());
                run.forget_stop();
                let epoch = run.epoch;
                run.ask(
                    "stackTrace",
                    json!({ "threadId": thread, "startFrame": 0, "levels": 64 }),
                    Pending::StackTrace(epoch),
                );
                if reason == "exception"
                    && let Some(text) = body["text"].as_str().or(body["description"].as_str())
                {
                    self.running.debug.say(Voice::Problem, text.to_owned());
                }
                self.show_debugger();
            }
            "continued" => {
                self.running.debug.values_dirty = true;
                if let Some(run) = self.running.debug.run.as_mut() {
                    run.phase = Phase::Running;
                    run.forget_stop();
                }
                self.running.debug.location = None;
            }
            "output" => {
                let category = body["category"].as_str().unwrap_or("console");
                let text = body["output"].as_str().unwrap_or_default();
                let kind = match category {
                    "stdout" => Voice::Out,
                    "stderr" => Voice::Err,
                    "important" => Voice::Problem,
                    "telemetry" => return,
                    _ => Voice::Info,
                };
                self.running.debug.say(kind, text);
            }
            "breakpoint" => {
                let b = &body["breakpoint"];
                if let (Some(path), Some(line)) = (b["source"]["path"].as_str(), b["line"].as_u64())
                {
                    let line = line.saturating_sub(1) as usize;
                    let verified = b["verified"].as_bool().unwrap_or(false);
                    if let Some(d) = self.docs.iter_mut().find(|d| d.is_file(Path::new(path)))
                        && let Some(m) = d.breakpoints.marks.iter_mut().find(|m| m.line == line)
                    {
                        m.verified = Some(verified);
                    }
                }
            }
            "thread" => {
                if let (Some(run), Some(thread)) =
                    (self.running.debug.run.as_mut(), body["threadId"].as_i64())
                {
                    if body["reason"] == "exited" {
                        run.threads.retain(|&t| t != thread);
                    } else if !run.threads.contains(&thread) {
                        run.threads.push(thread);
                    }
                }
            }
            "exited" => {
                let code = body["exitCode"].as_i64().unwrap_or(0);
                self.running
                    .debug
                    .say(Voice::Info, fill(t.dbg_exited, &[&code]));
            }
            "terminated" => self.stop_debugging(),
            _ => {}
        }
    }

    /// Evaluates what was typed in the console.
    fn evaluate(&mut self) {
        let expression = self.running.debug.input.trim().to_owned();
        if expression.is_empty() {
            return;
        }
        self.running.debug.input.clear();
        self.running
            .debug
            .say(Voice::Asked, format!("› {expression}"));
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let frame = run.frames.get(run.frame).map(|f| f.id);
        let context = run.kind().map_or("repl", Kind::console_context);
        let mut arguments = json!({ "expression": expression, "context": context });
        if let Some(frame) = frame {
            arguments["frameId"] = json!(frame);
        }
        run.ask("evaluate", arguments, Pending::Evaluate);
    }
}

/// The panel of the debugger, at the bottom.
pub(crate) fn view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let mut actions = Vec::new();
    toolbar(wb, ui, t, colors, &mut actions);
    ui.add_space(4.0);
    let rect = ui.available_rect_before_wrap();
    let left_w = (rect.width() * 0.42).clamp(220.0, 520.0);
    let left = egui::Rect::from_min_size(rect.min, vec2(left_w, rect.height()));
    let right = egui::Rect::from_min_max(pos2(rect.min.x + left_w + 12.0, rect.min.y), rect.max);
    ui.painter().vline(
        rect.min.x + left_w + 6.0,
        rect.y_range(),
        Stroke::new(1.0, mix(colors.surface, colors.border, 0.7)),
    );
    let mut l = ui.new_child(egui::UiBuilder::new().max_rect(left));
    state_view(wb, &mut l, t, colors, &mut actions);
    let mut r = ui.new_child(egui::UiBuilder::new().max_rect(right));
    console(wb, &mut r, t, colors, &mut actions);
    ui.allocate_rect(rect, Sense::hover());
    for action in actions {
        match action {
            Action::Command(c) => wb.run(c),
            Action::Frame(i) => wb.choose_frame(i),
            Action::Expand(reference) => {
                if let Some(run) = wb.running.debug.run.as_mut() {
                    run.open.insert(reference);
                    if !run.variables.contains_key(&reference) {
                        run.ask(
                            "variables",
                            json!({ "variablesReference": reference }),
                            Pending::Variables(run.epoch, reference),
                        );
                    }
                }
            }
            Action::Collapse(reference) => {
                if let Some(run) = wb.running.debug.run.as_mut() {
                    run.open.remove(&reference);
                }
            }
            Action::Evaluate => wb.evaluate(),
        }
    }
}

fn toolbar(
    wb: &Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    actions: &mut Vec<Action>,
) {
    let phase = wb.running.debug.run.as_ref().map(|r| r.phase.clone());
    let stopped = matches!(phase, Some(Phase::Stopped(..)));
    let running = matches!(phase, Some(Phase::Running));
    let active = phase.is_some();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut button = |ui: &mut Ui, icon: &str, command: CommandId, enabled: bool| {
            let label = t.command(command);
            let r = ui.add_enabled_ui(enabled, |ui| {
                icon_button(ui, icon, label, 24.0, false, colors)
            });
            if r.inner.on_hover_text(label).clicked() {
                actions.push(Action::Command(command));
            }
        };
        button(
            ui,
            icons::DEBUG_CONTINUE,
            CommandId::StartDebugging,
            !active || stopped,
        );
        button(ui, icons::DEBUG_PAUSE, CommandId::PauseDebugging, running);
        button(ui, icons::STEP_OVER, CommandId::StepOver, stopped);
        button(ui, icons::STEP_INTO, CommandId::StepInto, stopped);
        button(ui, icons::STEP_OUT, CommandId::StepOut, stopped);
        button(
            ui,
            icons::DEBUG_RESTART,
            CommandId::RestartDebugging,
            active,
        );
        button(ui, icons::STOP, CommandId::StopDebugging, active);
        ui.add_space(10.0);
        let (text, color) = match &phase {
            None => (t.dbg_idle_short.to_owned(), colors.text_muted),
            Some(Phase::Saving | Phase::Building) => (t.dbg_building.to_owned(), colors.info),
            Some(Phase::Starting) => (t.dbg_starting_short.to_owned(), colors.info),
            Some(Phase::Running) => (t.dbg_running.to_owned(), colors.success),
            Some(Phase::Stopped(_, reason)) => (
                fill(t.dbg_paused, &[&reason_text(t, reason)]),
                colors.warning,
            ),
        };
        if matches!(
            phase,
            Some(Phase::Saving | Phase::Building | Phase::Starting)
        ) {
            crate::spinner::spinner(ui);
        }
        ui.label(RichText::new(text).color(color).size(12.5));
    });
}

/// The call stack and the variables.
fn state_view(
    wb: &Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    actions: &mut Vec<Action>,
) {
    ScrollArea::vertical()
        .id_salt("vyron-debug-state")
        .auto_shrink(false)
        .show(ui, |ui| {
            let Some(run) = wb
                .running
                .debug
                .run
                .as_ref()
                .filter(|r| !r.frames.is_empty())
            else {
                ui.add_space(6.0);
                ui.label(RichText::new(t.dbg_idle).color(colors.text_muted));
                breakpoints_list(wb, ui, t, colors);
                return;
            };
            section(ui, t.dbg_variables, colors);
            for scope in &run.scopes {
                tree_row(
                    ui,
                    run,
                    0,
                    &scope.name,
                    "",
                    "",
                    scope.reference,
                    colors,
                    actions,
                );
            }
            ui.add_space(8.0);
            section(ui, t.dbg_call_stack, colors);
            for (i, f) in run.frames.iter().enumerate() {
                let place = f
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| format!("{}:{}", n.to_string_lossy(), f.line + 1))
                    .unwrap_or_default();
                let chosen = i == run.frame;
                let text = RichText::new(format!("{}   {place}", f.name))
                    .size(12.5)
                    .color(if f.path.as_ref().is_some_and(|p| p.is_file()) {
                        colors.text
                    } else {
                        colors.text_muted
                    });
                if ui.selectable_label(chosen, text).clicked() {
                    actions.push(Action::Frame(i));
                }
            }
        });
}

/// The breakpoints of the open files, when no session runs.
fn breakpoints_list(wb: &Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let marks: Vec<(String, usize)> = wb
        .docs
        .iter()
        .flat_map(|d| {
            let name = d.title();
            d.breakpoints
                .marks
                .iter()
                .map(move |m| (name.clone(), m.line))
        })
        .collect();
    if marks.is_empty() {
        return;
    }
    ui.add_space(8.0);
    section(ui, t.dbg_breakpoints, colors);
    for (name, line) in marks {
        ui.horizontal(|ui| {
            ui.label(RichText::new("●").color(colors.error).size(11.0));
            ui.label(RichText::new(format!("{name}:{}", line + 1)).size(12.5));
        });
    }
}

/// The console: what the program and the debugger write, and a line to
/// evaluate expressions.
fn console(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    actions: &mut Vec<Action>,
) {
    egui::Panel::bottom("vyron-debug-input")
        .frame(Frame::NONE.inner_margin(Margin {
            top: 4,
            ..Margin::ZERO
        }))
        .resizable(false)
        .show_separator_line(false)
        .show(ui, |ui| {
            let id = Id::unique("vyron-debug-input");
            let focused = ui.memory(|m| m.has_focus(id));
            let enter =
                focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            Frame::new()
                .fill(colors.background)
                .stroke(Stroke::new(1.0, mix(colors.surface, colors.border, 0.8)))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::singleline(&mut wb.running.debug.input)
                            .id(id)
                            .hint_text(t.dbg_evaluate)
                            .font(egui::TextStyle::Monospace)
                            .frame(Frame::NONE)
                            .desired_width(f32::INFINITY),
                    );
                });
            if enter {
                actions.push(Action::Evaluate);
                ui.memory_mut(|m| m.request_focus(id));
            }
        });
    ScrollArea::vertical()
        .id_salt("vyron-debug-console")
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for said in &wb.running.debug.console {
                let color: Color32 = match said.kind {
                    Voice::Out => colors.text,
                    Voice::Err => mix(colors.text, colors.error, 0.55),
                    Voice::Info => colors.text_muted,
                    Voice::Problem => colors.error,
                    Voice::Asked => colors.accent,
                    Voice::Value => colors.info,
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(&said.text)
                            .monospace()
                            .size(12.0)
                            .color(color),
                    )
                    .wrap(),
                );
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_whose_getting_ready_stops_unexpectedly_ends_saying_so() {
        let mut wb = Workbench::new(crate::Options::default());
        let mut run = Run::new(std::env::temp_dir().join("nora.rs"));
        run.phase = Phase::Building;
        run.prep = Some(Work::spawn(
            "vyron-test-lost-prepare",
            &Default::default(),
            |w| {
                w.send("Compiling nora v0.1.0".to_owned());
                panic!("a bug while building")
            },
        ));
        wb.running.debug.run = Some(run);
        let start = std::time::Instant::now();
        while wb.running.debug.run.is_some() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still getting ready"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.debug_poll_build();
        }
        let t = wb.strings();
        let said: Vec<&str> = wb
            .running
            .debug
            .console
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert!(said.contains(&"Compiling nora v0.1.0"), "{said:?}");
        let lost = fill(t.task_lost, &[&t.debug]);
        assert!(said.iter().any(|s| s.contains(&lost)), "{said:?}");
    }
}
