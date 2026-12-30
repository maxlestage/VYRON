//! The debugger: breakpoints in the margin of the editor, a session with
//! the debugger of the language (lldb-dap or GDB for Rust, C and C++,
//! debugpy for Python, `rythme dap`, Delve for Go), the line where the program stopped lit in the
//! editor, and a panel with the call stack, the variables and a console
//! where expressions are evaluated.
//!
//! F5 builds what must be built (Cargo, the C compiler, Go), starts the
//! program and stops at the breakpoints; F10, F11 and Shift+F11 go a step
//! further, F5 again lets the program go on, Shift+F5 stops it.
//!
//! The program also stops on the errors that nothing catches, which are told
//! at the end of their line; it is given the arguments typed in the panel.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{BottomView, Workbench};
use egui::{
    Color32, Frame, Id, Key, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_core::Language;
use vyron_core::i18n::fill;
use vyron_core::process::Sides;
use vyron_core::{CommandId, Strings};
use vyron_dap::adapters::{self, Kind, Plan, Problem};
use vyron_dap::{Incoming, Session, Value, json};
use vyron_dap::{arguments, attach, faults, points};
pub use vyron_editor_view::debug::{Breakpoints, Mark, Moved, When, moved_lines};
use vyron_panel::task::{Ended, Task as Work};
pub use vyron_panels::debug::*;
pub(crate) use vyron_panels::debug_launch::{Launch, Launches};

/// How long the answer to `launch` is waited for, once the debugger refused
/// the end of the configuration.
const REASON: Duration = Duration::from_secs(2);

/// VYRON closes: what was built for the last program debugged goes with it.
/// Waits at most `most` for that program to stop.
pub fn finish(most: Duration) {
    vyron_dap::folder::finish(most);
}

/// VYRON closes: waits until the programs that ran before their session are
/// let go, at most `most`.
pub fn let_go(most: Duration) {
    attach::let_go(most);
}

/// The thread that stopped; when none is told (all stopped), the last one
/// known.
fn stopped_thread(run: &Run, kind: Kind, body: &Value) -> i64 {
    let told = body["threadId"].as_i64().or(kind.first_thread());
    told.or(run.threads.first().copied()).unwrap_or(1)
}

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
                let run = self.running.debug.run.as_ref();
                // One that was not started here is not started again.
                if run.is_some_and(|r| r.target.is_some()) {
                    return;
                }
                let file = run.map(|r| r.file.clone());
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
                        // A pause comes already: it is now for the person.
                        _ if run.pausing == Some(Pausing::Vyron) => {
                            run.pausing = Some(Pausing::Person);
                        }
                        Some(&thread) => run.pause(thread, Pausing::Person),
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
            CommandId::EditBreakpoint => self.edit_breakpoint(),
            CommandId::AttachDebugger => self.list_programs(),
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
        if !self.may_run_in(&file) || self.kits_hold_debug(&file) {
            return;
        }
        self.show_debugger();
        self.running.debug.console.clear();
        self.running.debug.unended = None;
        self.running.debug.location = None;
        self.keep_debug_arguments();
        let mut run = Run::new(file);
        let launch = self.launch_to_start(&run.file);
        match arguments::split(&launch.arguments) {
            Ok(args) => run.args = args,
            Err(arguments::Unclosed(quote)) => {
                let text = fill(self.strings().dbg_quote_open, &[&quote]);
                self.running.debug.say(Voice::Problem, text);
                return;
            }
        }
        run.every_error = launch.every_error;
        self.save_files();
        self.running.debug.run = Some(run);
    }

    /// What was asked for the program of a file that is about to start: what
    /// the panel shows. The name of that program depends on what is around
    /// the file, and in Go on what it says: when it changed since the panel
    /// looked, what was asked follows it.
    fn launch_to_start(&mut self, file: &Path) -> Launch {
        let program = self.debug_program(file);
        let top = self.debug_top().map(Path::to_path_buf);
        let debug = &mut self.running.debug;
        if let Some((of, shown)) = &debug.target
            && of == file
            && *shown != program
        {
            // A folder is still the name of what its other files make.
            let stays = shown != file;
            let passed = debug.launches.pass(top.as_deref(), shown, &program, stays);
            self.launches_kept(passed);
        }
        self.running.debug.target = Some((file.to_path_buf(), program.clone()));
        self.launch_of(&program)
    }

    /// The program of a file, under which its arguments are kept.
    fn debug_program(&self, file: &Path) -> PathBuf {
        let language = vyron_core::Language::from_path(file);
        adapters::program_of(file, language, self.debug_top())
    }

    /// The folder of the project, for the debugger.
    fn debug_top(&self) -> Option<&Path> {
        self.explorer.tree.as_ref().map(|t| t.root())
    }

    /// What the person asks of a program, as they type it or as it is kept.
    fn launch_of(&self, program: &Path) -> Launch {
        let debug = &self.running.debug;
        match &debug.typed {
            Some(typed) if typed.program == program => typed.clone(),
            _ => debug.launches.of(self.debug_top(), program),
        }
    }

    /// Keeps the arguments typed in the panel.
    pub(crate) fn keep_debug_arguments(&mut self) {
        let debug = &mut self.running.debug;
        if let Some(typed) = debug.typed.take() {
            let kept = debug.launches.keep(&typed);
            self.launches_kept(kept);
        }
    }

    fn launches_kept(&mut self, kept: std::io::Result<()>) {
        if let Err(e) = kept {
            tracing::warn!("the arguments of a program could not be kept: {e}");
        }
        if let Some(file) = self.running.debug.launches.newer().map(Path::to_path_buf) {
            self.tell_newer(&file);
        }
    }

    /// Stops at the errors the program catches too, or no longer; the
    /// program that runs is told at once.
    fn stop_at_every_error(&mut self, mut launch: Launch, every: bool) {
        launch.every_error = every;
        self.running.debug.typed = Some(launch);
        self.keep_debug_arguments();
        if let Some(run) = self.running.debug.run.as_mut() {
            run.every_error = every;
            let kind = run.kind();
            if run.configured
                && !matches!(run.phase, Phase::Stopped(..))
                && kind.is_some_and(Kind::takes_errors_stopped)
            {
                self.tell_at_a_stop(Pending::Errors);
                return;
            }
        }
        self.ask_for_errors();
    }

    /// Asks the debugger to stop at the errors, those it can.
    fn ask_for_errors(&mut self) {
        let t = self.strings();
        let Some(run) = self.running.debug.run.as_mut().filter(|r| r.configured) else {
            return;
        };
        if let Some(asked) = faults::exception_breakpoints(&run.capabilities, run.every_error) {
            run.ask("setExceptionBreakpoints", asked, Pending::Errors);
        }
        if run.every_error
            && faults::catches(run.language)
            && !faults::can_stop_at_every(&run.capabilities)
        {
            self.running.debug.say(Voice::Info, t.dbg_every_unknown);
        }
    }

    /// The debugger does not hear this while the program runs: GDB before
    /// its version 17, LLDB for the errors. The program is paused, the
    /// debugger told, and the program goes on: the person sees nothing of it.
    fn tell_at_a_stop(&mut self, what: Pending) {
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        match what {
            Pending::Breakpoints(path) => run.untold.push(path),
            _ => run.errors_untold = true,
        }
        self.pause_to_tell();
    }

    /// Pauses the program when there is something to tell the debugger.
    fn pause_to_tell(&mut self) {
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let untold = run.errors_untold || !run.untold.is_empty();
        // Stopped since: it is told before the program goes on. Starting: it
        // is told once it runs. A pause that comes already will do.
        if untold && run.phase == Phase::Running && run.pausing.is_none() {
            let thread = run.threads.first().copied().unwrap_or(1);
            run.pause(thread, Pausing::Vyron);
        }
    }

    /// Tells the debugger what it did not hear while the program ran, now
    /// that it is stopped.
    fn tell_untold(&mut self) {
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let files = std::mem::take(&mut run.untold);
        let errors = std::mem::take(&mut run.errors_untold);
        if !files.is_empty() {
            for d in &mut self.docs {
                if files.iter().any(|f| d.is_file(f)) {
                    d.breakpoints.dirty = true;
                }
            }
            self.send_breakpoints(false);
        }
        if errors {
            self.ask_for_errors();
        }
    }

    /// Ends the session.
    pub(crate) fn stop_debugging(&mut self) {
        self.running.debug.values_dirty = true;
        if let Some(run) = self.running.debug.run.take() {
            let t = self.strings();
            // Held: it goes on.
            let said = match run.target.is_some() && run.configured {
                true => {
                    let name = run.file.file_name().unwrap_or(run.file.as_os_str());
                    fill(t.dbg_detached, &[&name.to_string_lossy()])
                }
                false => t.dbg_ended.to_owned(),
            };
            self.running.debug.say(Voice::Info, said);
        }
        self.running.debug.location = None;
    }

    /// Lets the program go on, or a step further.
    fn debug_step(&mut self, command: &str) {
        self.running.debug.values_dirty = true;
        if self.running.debug.is_stopped() {
            self.tell_untold();
        }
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
        if let Some(file) = self.kits_debugs() {
            self.start_debugging_file(file);
        }
        // The breakpoints follow the text even when the editor is not drawn.
        for d in &mut self.docs {
            d.breakpoints.follow(d.buffer.rope(), d.buffer.version());
        }
        let saving = self.docs.iter().any(|d| d.saving.is_some());
        let top = self.debug_top().map(Path::to_path_buf);
        let repaint = self.repaint.clone();
        let chosen = self.running.debug.adapter.clone();
        let Some(run) = self.running.debug.run.as_mut() else {
            // The session just ended: nothing stays written in the editor.
            if std::mem::take(&mut self.running.debug.values_dirty) {
                self.update_inline_values();
            }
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
                let args = run.args.clone();
                let target = run.target.clone();
                let away = match target {
                    None => self.debug_away(&file, language),
                    Some(_) => None,
                };
                let prep = Work::spawn("vyron-debug-prepare", &repaint, move |w| {
                    let mut say = |line: String| w.send(line);
                    let result = match (chosen, target) {
                        (Some((adapter, cwd, _)), target) => Ok(Plan {
                            launch: adapters::launch_arguments(adapter.kind, &file, &args, &cwd),
                            adapter,
                            cwd,
                            built: None,
                            attached: target.is_some(),
                            there: None,
                        }),
                        (None, Some(target)) => {
                            crate::attach::prepare(&target, top.as_deref(), w.stop_flag())
                        }
                        (None, None) => {
                            let (top, stop) = (top.as_deref(), w.stop_flag());
                            let say = &mut say;
                            match away {
                                Some(sides) => adapters::prepare_there(
                                    &file, language, top, &args, sides, say, stop,
                                ),
                                None => adapters::prepare(&file, language, top, &args, say, stop),
                            }
                        }
                    };
                    match result {
                        Ok(plan) => Prep::Ready(Box::new(plan)),
                        Err(p) => Prep::Failed(p),
                    }
                });
                if let Some(run) = self.running.debug.run.as_mut() {
                    run.prep = Some(prep);
                }
            }
            Phase::Building => self.debug_poll_build(),
            _ => self.debug_poll_session(),
        }
        if std::mem::take(&mut self.running.debug.values_dirty) {
            self.update_inline_values();
        }
    }

    /// The container where a file is debugged, when its project runs in one;
    /// the console says where it is.
    fn debug_away(&mut self, file: &Path, language: Language) -> Option<Arc<Sides>> {
        // The one of a text says only that there is none.
        let sides = vyron_dap::adapters::debugs(language).then(|| self.debugs_in(file))??;
        let said = self.strings().dbg_there;
        self.running.debug.say(Voice::Info, said);
        Some(sides)
    }

    /// Writes the values of the variables at the end of the lines that use
    /// them, from the head of the function where the program stopped down
    /// to the line where it stopped.
    fn update_inline_values(&mut self) {
        for d in &mut self.docs {
            d.view.inline_values.clear();
            d.view.inline_error = None;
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
        // The error, on the line that made it: not on those that called it.
        let error = (run.frame == run.fault_frame)
            .then(|| self.running.debug.fault_text(self.strings()))
            .flatten()
            .map(|said| said.lines().next().unwrap_or_default().to_owned());
        let mut known: HashMap<&str, &str> = HashMap::new();
        for (name, value) in &shown {
            known.entry(name.as_str()).or_insert(value.as_str());
        }
        let Some(doc) = self.docs.iter_mut().find(|d| d.is_file(&path)) else {
            return;
        };
        let rope = doc.buffer.rope();
        let stop = stop.min(rope.len_lines().saturating_sub(1));
        if !known.is_empty() {
            doc.view.inline_values = inline_values(rope, stop, &known);
        }
        doc.view.inline_error = error.map(|said| (stop, said));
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
                match Session::start_for(&plan, wake) {
                    Ok(mut session) => {
                        if let Some(within) = within {
                            session.set_timeout(within);
                        }
                        let kind = plan.adapter.kind;
                        if let Some(target) = &run.target {
                            run.language = attach::language(target, &plan);
                        }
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
                        // One that runs already is told once it is held.
                        if run.target.is_none() {
                            let said = fill(t.dbg_starting, &[&label]);
                            self.running.debug.say(Voice::Info, said);
                        }
                    }
                    Err(e) => {
                        self.running.debug.run = None;
                        let name = vyron_core::paths::readable(&plan.adapter.program);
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
        let mut files: Vec<(PathBuf, Vec<Mark>)> = Vec::new();
        for d in &mut self.docs {
            if let Some(path) = &d.path
                && (all && !d.breakpoints.marks.is_empty() || d.breakpoints.dirty)
            {
                files.push((path.clone(), d.breakpoints.marks.clone()));
                d.breakpoints.dirty = false;
            }
        }
        if all {
            for (path, marks) in &self.running.debug.closed {
                files.push((path.clone(), marks.clone()));
            }
        }
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let kind = run.kind().unwrap_or(Kind::Lldb);
        for (path, marks) in files {
            let asked = |mark| crate::breakpoint::asked(mark, kind, &run.capabilities);
            let breakpoints: Vec<Value> = marks.iter().map(asked).collect();
            let source = vyron_core::process::plain(&path);
            run.ask(
                "setBreakpoints",
                json!({
                    "source": { "path": source, "name": path.file_name().map(|n| n.to_string_lossy().into_owned()) },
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
        let command = match run.target {
            Some(_) => "attach",
            None => "launch",
        };
        run.ask(command, arguments, Pending::Launch);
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
        let functions = faults::functions(run.language);
        if !functions.is_empty() && run.capabilities["supportsFunctionBreakpoints"] == true {
            let list: Vec<Value> = functions.iter().map(|f| json!({ "name": f })).collect();
            run.ask(
                "setFunctionBreakpoints",
                json!({ "breakpoints": list }),
                Pending::Other,
            );
        }
        let first = run.target.is_none()
            && (run.kind()).is_some_and(|kind| kind.configures_first(&run.capabilities));
        self.ask_for_errors();
        if !first {
            self.launch();
        }
        if let Some(run) = self.running.debug.run.as_mut() {
            run.ask("configurationDone", json!({}), Pending::Configured);
        }
    }

    /// The end of the configuration is answered: a debugger that had to
    /// answer it first (`Kind::configures_first`) is asked to launch now. If
    /// it refused, it wanted `launch` before: it is told the end of the
    /// configuration again. Whether it was so.
    fn launch_at_last(&mut self, refused: bool) -> bool {
        if self.running.debug.run.as_ref().is_none_or(|r| r.launched) {
            return false;
        }
        self.launch();
        if refused && let Some(run) = self.running.debug.run.as_mut() {
            run.ask("configurationDone", json!({}), Pending::Configured);
        }
        true
    }

    /// The end of the configuration is refused while `launch` has no answer:
    /// its words are kept for a moment. Whether it was so.
    fn waits_for_launch(&mut self, command: &str, why: &str) -> bool {
        let Some(run) = self.running.debug.run.as_mut() else {
            return false;
        };
        let launch = |what: &Pending| matches!(what, Pending::Launch);
        let waits = run.pending.values().any(launch);
        if waits {
            run.refused = Some((format!("{command}: {why}"), Instant::now()));
            if let Some(ctx) = self.repaint.get() {
                ctx.request_repaint_after(REASON);
            }
        }
        waits
    }

    /// The reason did not come with the answer to `launch`: the session ends
    /// with what the debugger said first. Whether it was so.
    fn refused_for_good(&mut self) -> bool {
        let Some(run) = self.running.debug.run.as_mut() else {
            return false;
        };
        let launch = |what: &Pending| matches!(what, Pending::Launch);
        let late = |since: &Instant| since.elapsed() >= REASON;
        let over = !run.pending.values().any(launch);
        let Some((said, _)) = run.refused.take_if(|(_, since)| over || late(since)) else {
            return false;
        };
        self.running.debug.say(Voice::Problem, said);
        self.stop_debugging();
        true
    }

    fn debug_poll_session(&mut self) {
        let t = self.strings();
        if self.refused_for_good() {
            return;
        }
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
                        Err(_)
                            if matches!(what, Pending::Configured) && self.launch_at_last(true) => {
                        }
                        // The word of the protocol for it.
                        Err(e)
                            if e == "notStopped"
                                && matches!(what, Pending::Breakpoints(_) | Pending::Errors) =>
                        {
                            self.tell_at_a_stop(what);
                        }
                        // `launch` is not answered yet: LLDB refuses both, and
                        // gives the reason with it, a moment later.
                        Err(e)
                            if matches!(what, Pending::Configured)
                                && self.waits_for_launch(&command, &e) => {}
                        Err(e) => {
                            // Without these, the program never starts.
                            if matches!(
                                what,
                                Pending::Launch | Pending::Initialize | Pending::Configured
                            ) {
                                // What it lacks, in the words of VYRON.
                                let over = self.attached_too_late();
                                let lacks = (self.running.debug.run.as_ref())
                                    .and_then(Run::kind)
                                    .and_then(|kind| adapters::refusal(kind, &e));
                                let lacks = if over { Some(Problem::Over) } else { lacks };
                                let said = lacks.map_or_else(
                                    || format!("{command}: {e}"),
                                    |problem| problem_text(t, &problem),
                                );
                                self.running.debug.say(Voice::Problem, said);
                                if !over {
                                    self.say_forbidden();
                                }
                                // Never held: it is not let go.
                                if let Some(run) = self.running.debug.run.as_mut() {
                                    run.target = None;
                                }
                                self.stop_debugging();
                                return;
                            }
                            if matches!(what, Pending::Evaluate) {
                                self.running.debug.say(Voice::Problem, e);
                            } else if let Some(what) = self.not_judged(what, &e) {
                                self.not_done(&what);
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
                    // The program runs: it is not ended for a word that the
                    // debugger did not say.
                    if matches!(what, Pending::Configured) && run.started() {
                        tracing::debug!("debugger: no answer to {command}");
                        continue;
                    }
                    let secs = after.as_secs_f32();
                    let secs = if secs >= 1.0 {
                        format!("{secs:.0}")
                    } else {
                        format!("{secs:.1}")
                    };
                    self.running
                        .debug
                        .say(Voice::Problem, fill(t.dbg_no_answer, &[&command, &secs]));
                    let Some(what) = self.not_judged(what, "") else {
                        continue;
                    };
                    self.not_done(&what);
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
                    if let Some(run) = &self.running.debug.run {
                        // What it lacks, when that is why it left.
                        let lacks = run.kind().and_then(|kind| adapters::refusal(kind, &why));
                        let why = why.lines().last().unwrap_or_default();
                        let said = match lacks {
                            Some(problem) => problem_text(t, &problem),
                            None if why.is_empty() => String::new(),
                            None => fill(t.dbg_adapter_closed, &[&why]),
                        };
                        if !said.is_empty() {
                            self.running.debug.say(Voice::Problem, said);
                        }
                        self.stop_debugging();
                    }
                    return;
                }
            }
        }
    }

    /// The debugger could not say whether a breakpoint stops, or what it
    /// writes. Gives back what was asked when it was something else.
    fn not_judged(&mut self, what: Pending, why: &str) -> Option<Pending> {
        match what {
            Pending::Judge(stop) => self.debug_stopped(stop),
            Pending::Condition(judged) => self.condition_refused(*judged, why),
            Pending::Says(judged) => self.says_known(&judged, Err(why)),
            what => return Some(what),
        }
        None
    }

    /// The debugger refused something, or did not answer: the call stack
    /// that will not come and the errors it does not stop at are said, and
    /// a pause may be asked again.
    fn not_done(&mut self, what: &Pending) {
        let t = self.strings();
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        match what {
            Pending::StackTrace(epoch) if run.epoch == *epoch => run.no_stack = true,
            Pending::Pause => run.pausing = None,
            Pending::FaultOf(stop, asked) if run.stop == *stop => {
                self.fault_answered(asked, None);
            }
            Pending::Errors if run.every_error => {
                self.running.debug.say(Voice::Problem, t.dbg_every_unknown);
            }
            _ => {}
        }
    }

    /// The error of the stop is known: it is told in the panel, in the
    /// editor and in the console.
    fn fault_known(&mut self, fault: faults::Fault) {
        let words = fault_words(self.strings(), &fault);
        let named = !fault.said.is_empty() || fault.cause != faults::Cause::Other;
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        run.fault = Some(fault);
        if named {
            self.running.debug.say(Voice::Problem, words);
        }
        self.running.debug.values_dirty = true;
    }

    /// Asks the debugger more about the error of the stop, in the first
    /// frame of its call stack.
    fn ask_about_fault(&mut self, question: &'static str) {
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let context = run.kind().map_or("repl", Kind::console_context);
        let mut arguments = json!({ "expression": question, "context": context });
        if let Some(frame) = run.frames.first() {
            arguments["frameId"] = json!(frame.id);
        }
        let stop = run.stop;
        run.ask("evaluate", arguments, Pending::FaultOf(stop, question));
    }

    /// The debugger answered a question about the error, or could not.
    fn fault_answered(&mut self, question: &'static str, answer: Option<&str>) {
        match faults::next_question(question, answer) {
            faults::Learnt::Ask(next) => self.ask_about_fault(next),
            faults::Learnt::Known(fault) => self.fault_known(fault),
            faults::Learnt::Nothing => {
                let run = self.running.debug.run.as_ref();
                if let Some(fault) = run.and_then(|r| r.fault.clone()) {
                    self.fault_known(fault);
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
                if let Some(run) = self.running.debug.run.as_mut() {
                    run.capabilities = body;
                }
                let launches_last = self
                    .running
                    .debug
                    .run
                    .as_ref()
                    .filter(|run| run.target.is_none())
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
                    // Asked while it started, and refused.
                    self.pause_to_tell();
                }
                self.say_attached();
            }
            Pending::Configured => {
                self.launch_at_last(false);
                if let Some(run) = self.running.debug.run.as_mut() {
                    run.ready = true;
                }
                self.go_on_held();
            }
            Pending::Errors | Pending::Pause | Pending::Other => {}
            Pending::Judge(stop) => self.judge(stop, &body),
            Pending::Condition(judged) => {
                let is_true = body["result"].as_str().is_some_and(points::is_true);
                self.condition_known(*judged, is_true);
            }
            Pending::Says(judged) => {
                let text = body["result"].as_str().unwrap_or_default();
                self.says_known(&judged, Ok(text));
            }
            Pending::Breakpoints(path) => {
                let placed: Vec<(usize, bool, String)> = body["breakpoints"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .map(|b| {
                                (
                                    b["line"]
                                        .as_u64()
                                        .map_or(0, |l| l.saturating_sub(1) as usize),
                                    b["verified"].as_bool().unwrap_or(false),
                                    b["message"].as_str().unwrap_or_default().to_owned(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(d) = self.docs.iter_mut().find(|d| d.is_file(&path))
                    && d.breakpoints.marks.len() == placed.len()
                {
                    for (m, (line, verified, why)) in d.breakpoints.marks.iter_mut().zip(placed) {
                        m.verified = Some(verified);
                        m.why = if verified { String::new() } else { why };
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
                    run.pause(thread, Pausing::Person);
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
                self.stack_known(frames);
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
            Pending::Fault(stop) => {
                let run = self.running.debug.run.as_ref();
                if run.is_none_or(|r| r.stop != stop) {
                    return;
                }
                // GDB gives the number of a signal, the others the error.
                let fault = match body["result"].as_str() {
                    Some(number) => faults::of_signal(number),
                    None => run
                        .and_then(Run::kind)
                        .map(|kind| faults::of_info(kind, &body)),
                };
                if let Some(fault) = fault {
                    self.fault_known(fault);
                }
            }
            Pending::FaultOf(stop, question) => {
                let run = self.running.debug.run.as_ref();
                if run.is_some_and(|r| r.stop == stop) {
                    self.fault_answered(question, body["result"].as_str());
                }
            }
            Pending::Evaluate => {
                let result = body["result"].as_str().unwrap_or_default().to_owned();
                self.running.debug.say(Voice::Value, result);
            }
        }
    }

    /// The call stack of a stop came: its error is known, or asked for, and
    /// the first frame that has a file of the person is shown.
    fn stack_known(&mut self, frames: Vec<StackFrame>) {
        let top = self.debug_top().map(Path::to_path_buf);
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        run.no_stack = frames.is_empty();
        let on_top = frames.first().map(|f| (f.id, faults::of_function(&f.name)));
        let known = on_top.as_ref().and_then(|(_, fault)| fault.clone());
        let known = known.filter(|_| run.fault.is_none());
        let faulty = run.fault.is_some() || known.is_some();
        // A program of Go that is paused is most often in Go itself, which
        // waits: the sources of Go are there, and say nothing.
        let paused = run.kind() == Some(Kind::Delve)
            && matches!(&run.phase, Phase::Stopped(_, why) if why == "pause");
        let has_file = |f: &StackFrame| f.path.as_ref().is_some_and(|p| p.is_file());
        // An error often comes from a library: where the person called it
        // says more.
        let own = (faulty || paused).then(|| {
            let root = top.filter(|top| run.file.starts_with(top));
            let root = root.as_deref().or(run.file.parent())?;
            own_frame(&frames, root)
        });
        let first = own
            .flatten()
            .or_else(|| frames.iter().position(has_file))
            .unwrap_or(0);
        run.fault_frame = first;
        run.frames = frames;
        let nameless = run.fault.as_ref().is_some_and(|f| f.said.is_empty());
        if let (Some((frame, _)), true, Some(Kind::Gdb)) = (on_top, nameless, run.kind()) {
            let (context, stop) = (Kind::Gdb.console_context(), run.stop);
            run.ask(
                "evaluate",
                json!({ "expression": faults::SIGNAL_NUMBER, "frameId": frame, "context": context }),
                Pending::Fault(stop),
            );
        }
        let question = run.fault_question.take();
        if let Some(fault) = known {
            self.fault_known(fault);
        }
        if let Some(question) = question {
            self.ask_about_fault(question);
        }
        self.choose_frame(first);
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

    /// The program is stopped, for the person to see.
    pub(crate) fn debug_stopped(&mut self, body: Value) {
        // Node judges a condition by itself, and stops there when it makes no
        // sense.
        let refused = &body["refused"];
        if let (Some(line), Some(why)) = (refused["line"].as_u64(), refused["why"].as_str()) {
            let said = fill(self.strings().dbg_point_refused, &[&line, &why]);
            self.running.debug.say(Voice::Problem, said);
        }
        let Some(run) = self.running.debug.run.as_mut() else {
            return;
        };
        let Some(kind) = run.kind() else {
            return;
        };
        let thread = stopped_thread(run, kind, &body);
        let reason = faults::reason(kind, &body);
        run.phase = Phase::Stopped(thread, reason.to_owned());
        run.forget_stop();
        let epoch = run.epoch;
        run.ask(
            "stackTrace",
            json!({ "threadId": thread, "startFrame": 0, "levels": 64 }),
            Pending::StackTrace(epoch),
        );
        if let (Some(fault), Some(question)) =
            (faults::of_stop(kind, &body), faults::question(kind, &body))
        {
            // Said once it is known whole.
            run.fault = Some(fault);
            run.fault_question = Some(question);
        } else if let Some(fault) = faults::of_stop(kind, &body) {
            // Without a word on the error: more is asked.
            if fault.said.is_empty() && run.capabilities["supportsExceptionInfoRequest"] == true {
                let stop = run.stop;
                run.ask(
                    "exceptionInfo",
                    json!({ "threadId": thread }),
                    Pending::Fault(stop),
                );
            }
            self.fault_known(fault);
        }
        self.show_debugger();
    }

    fn debug_event(&mut self, event: &str, body: Value) {
        let t = self.strings();
        match event {
            "initialized" => self.configure(),
            "stopped" => {
                let Some(run) = self.running.debug.run.as_mut() else {
                    return;
                };
                let Some(kind) = run.kind() else {
                    return;
                };
                let thread = stopped_thread(run, kind, &body);
                run.thread_seen(thread);
                if adapters::holds_first(kind, &body) {
                    run.held = Some(thread);
                    self.go_on_held();
                    return;
                }
                let reason = faults::reason(kind, &body);
                // The pause VYRON asked for: it tells the debugger what it
                // had to, and the program goes on. Stopped for another
                // reason before it, it stays stopped.
                if run.pausing.take() == Some(Pausing::Vyron) && reason == "pause" {
                    self.tell_untold();
                    if let Some(run) = self.running.debug.run.as_mut() {
                        run.ask("continue", json!({ "threadId": thread }), Pending::Other);
                    }
                    return;
                }
                let reason = reason.to_owned();
                if !self.judges(&reason, thread, &body) {
                    self.debug_stopped(body);
                }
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
                    // Delve says it whatever starts it: its commands are
                    // those of a terminal.
                    _ if text.starts_with("Type 'dlv help'") => return,
                    _ => Voice::Info,
                };
                self.running.debug.output(kind, text);
                // What the program writes may say what its error is.
                if self
                    .running
                    .debug
                    .run
                    .as_ref()
                    .is_some_and(|r| r.fault.is_some())
                {
                    self.running.debug.values_dirty = true;
                }
            }
            "breakpoint" => {
                let b = &body["breakpoint"];
                if let (Some(path), Some(line)) = (b["source"]["path"].as_str(), b["line"].as_u64())
                {
                    let line = line.saturating_sub(1) as usize;
                    let verified = b["verified"].as_bool().unwrap_or(false);
                    let path = crate::breakpoint::as_open(path);
                    if let Some(d) = self.docs.iter_mut().find(|d| d.is_file(&path))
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
            "terminated" => {
                // Gone, or let go by someone else.
                if let Some(run) = self.running.debug.run.as_mut() {
                    run.target = None;
                }
                self.stop_debugging();
            }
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
    let attached = (wb.running.debug.run.as_ref()).is_some_and(|r| r.target.is_some());
    let on_error = wb
        .running
        .debug
        .run
        .as_ref()
        .is_some_and(|r| r.fault.is_some());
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
            active && !attached,
        );
        button(ui, icons::STOP, CommandId::StopDebugging, active);
        ui.add_space(10.0);
        let (text, color) = match &phase {
            None => (t.dbg_idle_short.to_owned(), colors.text_muted),
            Some(Phase::Saving | Phase::Building) => (t.dbg_building.to_owned(), colors.info),
            Some(Phase::Starting) => (t.dbg_starting_short.to_owned(), colors.info),
            Some(Phase::Running) => (t.dbg_running.to_owned(), colors.success),
            Some(Phase::Stopped(..)) if on_error => (t.dbg_on_error.to_owned(), colors.error),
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

/// The error, the variables and the call stack of a stop; before a session,
/// how to start one; and what is asked of the program.
fn state_view(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    actions: &mut Vec<Action>,
) {
    ScrollArea::vertical()
        .id_salt("vyron-debug-state")
        .auto_shrink(false)
        .show(ui, |ui| {
            let debug = &wb.running.debug;
            if let Some(said) = debug.fault_text(t) {
                let text = RichText::new(said).size(12.5).color(colors.error);
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(6.0);
            }
            let Some(run) = debug.run.as_ref().filter(|r| !r.frames.is_empty()) else {
                match &debug.run {
                    Some(run) => {
                        if run.no_stack {
                            ui.label(RichText::new(t.dbg_no_stack).color(colors.text_muted));
                            ui.add_space(6.0);
                        }
                        launch_view(wb, ui, t, colors);
                    }
                    None => {
                        launch_view(wb, ui, t, colors);
                        ui.label(RichText::new(t.dbg_idle).color(colors.text_muted));
                        ui.add_space(6.0);
                        let attach = CommandId::AttachDebugger;
                        if ui.button(t.command(attach)).clicked() {
                            actions.push(Action::Command(attach));
                        }
                    }
                }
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
            ui.add_space(8.0);
            launch_view(wb, ui, t, colors);
        });
}

/// What is asked of the program of the session, or of the file shown: its
/// arguments, and whether it stops at the errors it catches.
fn launch_view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let run = wb.running.debug.run.as_ref();
    // Not started here: nothing is asked of it.
    if run.is_some_and(|r| r.target.is_some()) {
        return;
    }
    let running = run.map(|r| r.file.clone());
    let file = running.clone().or_else(|| {
        let doc = wb.active.and_then(|i| wb.docs.get(i))?;
        doc.path.clone()
    });
    let Some(file) = file else {
        return;
    };
    let language = vyron_core::Language::from_path(&file);
    if !adapters::debugs(language) {
        return;
    }
    // Looked for on the disk: once for each file.
    let program = match &wb.running.debug.target {
        Some((of, program)) if *of == file => program.clone(),
        _ => {
            wb.keep_debug_arguments();
            let program = wb.debug_program(&file);
            wb.running.debug.target = Some((file, program.clone()));
            program
        }
    };
    let mut launch = wb.launch_of(&program);
    let name = program
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(RichText::new(fill(t.dbg_arguments, &[&name])).size(12.5));
        if running.is_some() {
            let text = RichText::new(format!("({})", t.dbg_next_launch));
            ui.label(text.size(11.5).color(colors.text_muted));
        }
    });
    let field = Frame::new()
        .fill(colors.background)
        .stroke(Stroke::new(1.0, mix(colors.surface, colors.border, 0.8)))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(&mut launch.arguments)
                    .id(Id::unique("vyron-debug-arguments"))
                    .hint_text(t.dbg_arguments_hint)
                    .font(egui::TextStyle::Monospace)
                    .frame(Frame::NONE)
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if field.changed() {
        wb.running.debug.typed = Some(launch.clone());
    }
    if field.lost_focus() {
        wb.keep_debug_arguments();
    }
    if !field.has_focus()
        && let Err(arguments::Unclosed(quote)) = arguments::split(&launch.arguments)
    {
        let text = RichText::new(fill(t.dbg_quote_open, &[&quote]));
        ui.label(text.size(12.0).color(colors.error));
    }
    if faults::catches(language) {
        let mut every = launch.every_error;
        let text = RichText::new(t.dbg_every_error).size(12.5);
        if ui.checkbox(&mut every, text).changed() {
            wb.stop_at_every_error(launch, every);
        }
    }
    ui.add_space(6.0);
}

/// When a breakpoint stops, in short.
fn told(mark: &Mark) -> String {
    let When {
        condition,
        hits,
        says,
    } = &mark.when;
    let hits = (*hits > 1).then(|| format!("≥ {hits}"));
    let says = (!says.is_empty()).then(|| format!("« {says} »"));
    let condition = Some(condition.clone()).filter(|c| !c.is_empty());
    let all: Vec<String> = [condition, hits, says].into_iter().flatten().collect();
    all.join(" · ")
}

/// The breakpoints of the open files, when no session runs.
fn breakpoints_list(wb: &Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let marks: Vec<(String, usize, String)> = wb
        .docs
        .iter()
        .flat_map(|d| {
            let name = d.title();
            d.breakpoints
                .marks
                .iter()
                .map(move |m| (name.clone(), m.line, told(m)))
        })
        .collect();
    if marks.is_empty() {
        return;
    }
    ui.add_space(8.0);
    section(ui, t.dbg_breakpoints, colors);
    for (name, line, when) in marks {
        ui.horizontal(|ui| {
            ui.label(RichText::new("●").color(colors.error).size(11.0));
            ui.label(RichText::new(format!("{name}:{}", line + 1)).size(12.5));
            if !when.is_empty() {
                let when = RichText::new(when).monospace().size(12.0);
                ui.add(egui::Label::new(when.color(colors.text_muted)).truncate());
            }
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
