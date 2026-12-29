//! The debugger: breakpoints in the margin of the editor, a session with
//! the debugger of the language (lldb-dap or GDB for Rust, C and C++,
//! debugpy for Python, `rythme dap`), the line where the program stopped lit in the
//! editor, and a panel with the call stack, the variables and a console
//! where expressions are evaluated.
//!
//! F5 builds what must be built (Cargo, the C compiler), starts the
//! program and stops at the breakpoints; F10, F11 and Shift+F11 go a step
//! further, F5 again lets the program go on, Shift+F5 stops it.

use crate::debug_launch::{Launch, Launches};
use egui::{FontId, RichText, Sense, Ui};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Strings};
use vyron_dap::adapters::{self, Kind, Plan, Problem};
use vyron_dap::attach::Target;
use vyron_dap::faults::{self, Cause, Fault};
use vyron_dap::{Session, Value, json};
use vyron_editor::Rope;
use vyron_editor_view::debug::{Breakpoints, Mark};
use vyron_panel::icons;
use vyron_panel::look::{Palette, strong};
use vyron_panel::task::Task;

/// A line of the console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// What kind of line.
    pub kind: Voice,
    /// The text, without its end of line.
    pub text: String,
}

/// Who says a line of the console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// The program, on its output.
    Out,
    /// The program, on its error output.
    Err,
    /// VYRON or the debugger.
    Info,
    /// Something went wrong.
    Problem,
    /// An expression typed in the console.
    Asked,
    /// What it gave.
    Value,
}

/// A frame of the call stack.
#[derive(Debug, Clone, PartialEq)]
pub struct StackFrame {
    /// The id the debugger gives the frame.
    pub id: i64,
    /// The function.
    pub name: String,
    /// Its file, when the debugger knows it.
    pub path: Option<PathBuf>,
    /// Its line, from 0.
    pub line: usize,
    /// Its column, from 0.
    pub column: usize,
}

/// A scope of a frame: locals, arguments, registers…
#[derive(Debug, Clone, PartialEq)]
pub struct Scope {
    /// Its name: locals, globals, registers…
    pub name: String,
    /// What to ask the debugger for its variables.
    pub reference: i64,
    /// The debugger says reading it is slow: it opens only when asked.
    pub expensive: bool,
}

/// A variable.
#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    /// Its name.
    pub name: String,
    /// Its value, as the debugger writes it.
    pub value: String,
    /// Its type, when the debugger gives one.
    pub kind: String,
    /// What to ask for its children; 0 when it has none.
    pub reference: i64,
}

/// A stop at a breakpoint that the debugger left to VYRON to judge.
#[derive(Debug, Clone)]
pub struct Judged {
    /// What the debugger said of the stop.
    pub stop: Value,
    /// The breakpoint.
    pub mark: Mark,
    /// Its file.
    pub path: PathBuf,
    /// The call the program is in, for the debugger.
    pub frame: i64,
}

/// What a request was for. What depends on where the program stopped
/// carries the epoch of the stop: an answer of an older stop is dropped.
#[derive(Debug, Clone)]
pub enum Pending {
    /// The first request, that says what the debugger can do.
    Initialize,
    /// The start of the program.
    Launch,
    /// The breakpoints of a file.
    Breakpoints(PathBuf),
    /// Where the program stopped, to judge whether it is to stop there: what
    /// the debugger said of the stop.
    Judge(Value),
    /// Whether a condition is true there.
    Condition(Box<Judged>),
    /// What a breakpoint writes there.
    Says(Box<Judged>),
    /// The end of the configuration: the program may run.
    Configured,
    /// The frames of a thread, at a stop (its epoch).
    StackTrace(u64),
    /// The scopes of the frame shown, at a stop (its epoch).
    Scopes(u64),
    /// The variables of a scope or a value, at a stop (its epoch).
    Variables(u64, i64),
    /// The errors to stop at.
    Errors,
    /// A pause: who asked is in [`Run::pausing`].
    Pause,
    /// More about the error the program stopped on (the number of the stop).
    Fault(u64),
    /// The same, asked of a debugger that has more than one question: the
    /// one asked.
    FaultOf(u64, &'static str),
    /// An expression typed in the console.
    Evaluate,
    /// The threads of the program; then pause one, when asked.
    Threads {
        /// Pause the first thread once they are known.
        pause: bool,
    },
    /// A request whose answer says nothing to show.
    Other,
}

/// Who asked for the pause that comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pausing {
    /// The person: the program stays stopped.
    Person,
    /// VYRON, to tell the debugger what it only hears when the program is
    /// stopped: the program goes on at once.
    Vyron,
}

/// Where a session is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// The files are being saved.
    Saving,
    /// The program is being built.
    Building,
    /// The debugger is starting.
    Starting,
    /// The program runs.
    Running,
    /// The program is stopped: its thread, and why.
    Stopped(i64, String),
}

/// How getting ready ended.
pub enum Prep {
    /// What to run, and with which debugger.
    Ready(Box<Plan>),
    /// Why it cannot run.
    Failed(Problem),
}

/// A session.
pub struct Run {
    /// Where it is.
    pub phase: Phase,
    /// The file debugged.
    pub file: PathBuf,
    /// Its language.
    pub language: vyron_core::Language,
    /// The work that gets ready (builds, finds the debugger), while it
    /// works: the lines the build writes, then how it ended. Forgetting it
    /// (the session stops) stops the build.
    pub prep: Option<Task<Prep, String>>,
    /// What runs, and with which debugger, once ready.
    pub plan: Option<Plan>,
    /// The connection to the debugger.
    pub session: Option<Session>,
    /// The requests sent and not answered, by id.
    pub pending: HashMap<i64, Pending>,
    /// The program debugged, when it ran before the session: it goes on
    /// after it.
    pub target: Option<Target>,
    /// The thread of that program, which the debugger leaves stopped once
    /// it holds it.
    pub held: Option<i64>,
    /// The debugger knows all it must: that program may go on.
    pub ready: bool,
    /// The program was asked to start.
    pub launched: bool,
    /// The breakpoints were sent: the program may run.
    pub configured: bool,
    /// The end of the configuration was refused, in these words, then: the
    /// answer to `launch`, that comes next, may tell the reason.
    pub refused: Option<(String, Instant)>,
    /// The call stack of the thread stopped.
    pub frames: Vec<StackFrame>,
    /// The frame shown.
    pub frame: usize,
    /// The scopes of the frame shown.
    pub scopes: Vec<Scope>,
    /// The variables read, by reference.
    pub variables: HashMap<i64, Vec<Variable>>,
    /// The scopes and values unfolded, by reference.
    pub open: HashSet<i64>,
    /// Grows at each stop, each step and each frame chosen.
    pub epoch: u64,
    /// The threads of the program known, the last one stopped first.
    pub threads: Vec<i64>,
    /// The arguments of the program.
    pub args: Vec<String>,
    /// It also stops at the errors the program catches.
    pub every_error: bool,
    /// What the debugger can do: its answer to the first request.
    pub capabilities: Value,
    /// How many times each breakpoint judged by VYRON was reached.
    pub passes: HashMap<(PathBuf, usize), u32>,
    /// How many times the program stopped or went on.
    pub stop: u64,
    /// The error the program is stopped on.
    pub fault: Option<Fault>,
    /// What to ask the debugger about that error, which it did not tell
    /// whole: it is said once that is known.
    pub fault_question: Option<&'static str>,
    /// The frame where the error is told.
    pub fault_frame: usize,
    /// The program is stopped, and the debugger has no call stack to show.
    pub no_stack: bool,
    /// The program was asked to pause, and did not stop yet.
    pub pausing: Option<Pausing>,
    /// The files whose breakpoints the debugger refused to hear, because
    /// the program ran.
    pub untold: Vec<PathBuf>,
    /// The same, for the errors to stop at.
    pub errors_untold: bool,
}

impl Run {
    /// A run of a file, not ready yet.
    pub fn new(file: PathBuf) -> Run {
        Run {
            phase: Phase::Saving,
            language: vyron_core::Language::from_path(&file),
            file,
            prep: None,
            plan: None,
            session: None,
            pending: HashMap::new(),
            target: None,
            held: None,
            ready: false,
            launched: false,
            configured: false,
            refused: None,
            frames: Vec::new(),
            frame: 0,
            scopes: Vec::new(),
            variables: HashMap::new(),
            open: HashSet::new(),
            epoch: 0,
            threads: Vec::new(),
            args: Vec::new(),
            every_error: false,
            capabilities: Value::Null,
            passes: HashMap::new(),
            stop: 0,
            fault: None,
            fault_question: None,
            fault_frame: 0,
            no_stack: false,
            pausing: None,
            untold: Vec::new(),
            errors_untold: false,
        }
    }

    /// A thread is known, and the last one that stopped goes first.
    pub fn thread_seen(&mut self, thread: i64) {
        self.threads.retain(|&t| t != thread);
        self.threads.insert(0, thread);
    }

    /// The kind of debugger, once known.
    pub fn kind(&self) -> Option<Kind> {
        self.plan.as_ref().map(|p| p.adapter.kind)
    }

    /// Whether the program was seen running: it has a thread.
    pub fn started(&self) -> bool {
        !self.threads.is_empty()
    }

    /// Asks the program to pause, for whom.
    pub fn pause(&mut self, thread: i64, who: Pausing) {
        self.pausing = Some(who);
        self.ask("pause", json!({ "threadId": thread }), Pending::Pause);
    }

    /// Sends a request, and remembers what it was for.
    pub fn ask(&mut self, command: &str, arguments: Value, what: Pending) {
        if let Some(s) = self.session.as_mut() {
            let seq = s.request(command, arguments);
            self.pending.insert(seq, what);
        }
    }

    /// Forgets what the last stop showed: frames, scopes, variables.
    pub fn forget_stop(&mut self) {
        self.epoch += 1;
        self.stop += 1;
        self.fault = None;
        self.fault_question = None;
        self.fault_frame = 0;
        self.no_stack = false;
        self.frames.clear();
        self.frame = 0;
        self.scopes.clear();
        self.variables.clear();
    }
}

/// When a breakpoint stops, being typed.
pub struct Card {
    /// The file of the breakpoint.
    pub path: PathBuf,
    /// Its line, from 0.
    pub line: usize,
    /// Where on the screen it is asked.
    pub at: egui::Pos2,
    /// What is typed: the condition, from which time on, what to write.
    pub typed: [String; 3],
    /// It takes the keyboard at the next frame.
    pub focus: bool,
}

/// The debugger of the workbench.
#[derive(Default)]
pub struct Debugger {
    /// The breakpoints of the files that are not open.
    pub closed: HashMap<PathBuf, Vec<Mark>>,
    /// The card that asks when a breakpoint stops.
    pub card: Option<Card>,
    /// The session, if one runs.
    pub run: Option<Run>,
    /// The console.
    pub console: Vec<Said>,
    /// Who wrote the last line of the console, when that line is not ended.
    pub unended: Option<Voice>,
    /// The expression being typed in the console.
    pub input: String,
    /// The file and the line where the program stopped.
    pub location: Option<(PathBuf, usize)>,
    /// The values written in the editor must be found again.
    pub values_dirty: bool,
    /// What the person asks of each program: its arguments.
    pub launches: Launches,
    /// The file whose program the panel shows the arguments of, and that
    /// program.
    pub target: Option<(PathBuf, PathBuf)>,
    /// The arguments being typed for that program, not kept yet.
    pub typed: Option<Launch>,
    /// The adapter to use whatever the language, and how long a request
    /// waits for its answer (tests).
    pub adapter: Option<(adapters::Adapter, PathBuf, Duration)>,
}

impl Debugger {
    /// The line where the program stopped, if it is in this document.
    pub fn line_in(&self, doc: &vyron_editor_view::document::Document) -> Option<usize> {
        let (path, line) = self.location.as_ref()?;
        doc.is_file(path).then_some(*line)
    }

    /// Keeps the breakpoints of a document that closes.
    pub fn keep(&mut self, doc: &vyron_editor_view::document::Document) {
        if let Some(path) = &doc.path {
            let marks = doc.breakpoints.marks.clone();
            if marks.is_empty() {
                self.closed.remove(path);
            } else {
                self.closed.insert(path.clone(), marks);
            }
        }
    }

    /// The breakpoints of a file that opens.
    pub fn restore(&mut self, path: &Path) -> Breakpoints {
        self.closed
            .remove(path)
            .map(|marks| {
                let mut b = Breakpoints::with(marks);
                b.dirty = true;
                b
            })
            .unwrap_or_default()
    }

    /// Whether the program is stopped.
    pub fn is_stopped(&self) -> bool {
        matches!(
            self.run.as_ref().map(|r| &r.phase),
            Some(Phase::Stopped(..))
        )
    }

    /// Writes lines in the console of the debugger.
    pub fn say(&mut self, kind: Voice, text: impl Into<String>) {
        let text: String = text.into();
        self.unended = None;
        for line in text.trim_end_matches('\n').split('\n') {
            self.console.push(Said {
                kind,
                text: line.trim_end_matches('\r').to_owned(),
            });
        }
        if self.console.len() > 5000 {
            self.console.drain(..self.console.len() - 5000);
        }
    }

    /// Writes what the program or the debugger wrote: it comes in pieces,
    /// and one may start in the middle of a line.
    pub fn output(&mut self, kind: Voice, text: &str) {
        let mut text = text;
        if self.unended == Some(kind)
            && let Some(last) = self.console.last_mut()
        {
            let (end, rest) = text.split_once('\n').unwrap_or((text, ""));
            last.text.push_str(end.trim_end_matches('\r'));
            if end.len() == text.len() {
                return;
            }
            text = rest;
            self.unended = None;
        }
        if !text.is_empty() {
            self.say(kind, text);
            self.unended = (!text.ends_with('\n')).then_some(kind);
        }
    }

    /// The error the program is stopped on, in words: those the program
    /// wrote itself, when the debugger only knows a signal.
    pub fn fault_text(&self, t: &Strings) -> Option<String> {
        let fault = self.run.as_ref()?.fault.as_ref()?;
        // Where an exception is thrown, what the program wrote is older.
        let written = matches!(fault.cause, Cause::Abort | Cause::Panic).then(|| {
            let of_program = |s: &&Said| matches!(s.kind, Voice::Out | Voice::Err);
            let lines = self.console.iter().filter(of_program);
            faults::written(lines.map(|s| s.text.as_str()))
        });
        Some(written.flatten().unwrap_or_else(|| fault_words(t, fault)))
    }
}

/// What the person reads of an error, as the debugger tells it.
pub fn fault_words(t: &Strings, fault: &Fault) -> String {
    let words = match fault.cause {
        Cause::Memory => 0,
        Cause::Abort => 1,
        Cause::Arithmetic => 2,
        Cause::Instruction => 3,
        Cause::StackFull => 4,
        Cause::Panic => 5,
        Cause::Thrown => 6,
        Cause::Other => 7,
    };
    let words = t.dbg_faults[words];
    match (fault.cause, fault.said.as_str()) {
        (_, "") | (Cause::Panic | Cause::Thrown, _) => words.to_owned(),
        (Cause::Other, said) => said.to_owned(),
        (_, said) => format!("{words} ({said})"),
    }
}

/// The frame to show at an error: the first one in a file of the person,
/// under `root`. The libraries they call are above it, and may have their
/// sources on the computer too.
pub fn own_frame(frames: &[StackFrame], root: &Path) -> Option<usize> {
    // The folders of a project whose code the person did not write.
    const OTHERS: [&str; 6] = [".venv", "venv", "env", "site-packages", "vendor", "target"];
    let root = std::fs::canonicalize(root).ok()?;
    frames.iter().position(|f| {
        let Some(path) = f.path.as_ref().filter(|p| p.is_file()) else {
            return false;
        };
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        path.strip_prefix(&root).is_ok_and(|inside| {
            !inside
                .components()
                .any(|c| OTHERS.iter().any(|o| c.as_os_str() == *o))
        })
    })
}

/// What the person sees of a problem.
pub fn problem_text(t: &Strings, problem: &Problem) -> String {
    match problem {
        Problem::Unsupported(language) => fill(t.dbg_unsupported, &[&language.name()]),
        Problem::Missing { adapter, install } => fill(t.dbg_missing, &[adapter, install]),
        Problem::MissingThere { adapter, install } => {
            fill(t.dbg_missing_there, &[adapter, install])
        }
        Problem::Environment { folder, remake } => fill(t.dbg_environment, &[folder, remake]),
        Problem::Build(_) => t.dbg_build_failed.to_owned(),
        Problem::Facile => t.dbg_facile.to_owned(),
        Problem::RythmeTests(command) => fill(t.dbg_rythme_tests, &[command]),
        Problem::NoProgram => t.dbg_no_program.to_owned(),
        Problem::GoLibrary { open: Some(file) } => fill(t.dbg_go_library, &[file]),
        Problem::GoLibrary { open: None } => fill(t.dbg_go_library, &[&t.dbg_go_open]),
        Problem::OldGo { has, needs } => fill(t.dbg_go_old, &[has, needs]),
        Problem::OldDelve {
            go: Some(go),
            install,
        } => fill(t.dbg_delve_old, &[go, install]),
        Problem::OldDelve { go: None, install } => fill(t.dbg_delve_ancient, &[install]),
        Problem::OldNode { has, needs } => fill(t.dbg_node_old, &[has, needs]),
        Problem::NodeNeeds { tool, install } => fill(t.dbg_node_needs, &[tool, install]),
        Problem::PortTaken(port) => fill(t.dbg_port_taken, &[port]),
        Problem::Over => t.dbg_over.to_owned(),
        Problem::Other(e) => e.clone(),
        Problem::Cancelled => t.dbg_ended.to_owned(),
    }
}

/// How a variable reads: its value, or its fields when the value says
/// nothing but an address (`point @ 0x7ffd…`), as `{x = 1, y = 2}`.
pub fn value_of(run: &Run, v: &Variable) -> String {
    let says_little = v.value.is_empty() || v.value.contains(" @ 0x") || v.value == "{...}";
    match run.variables.get(&v.reference) {
        Some(fields) if v.reference > 0 && says_little && !fields.is_empty() => {
            let mut parts: Vec<String> = fields
                .iter()
                .take(4)
                .map(|f| format!("{} = {}", f.name, f.value))
                .collect();
            if fields.len() > 4 {
                parts.push("…".into());
            }
            format!("{{{}}}", parts.join(", "))
        }
        _ => v.value.clone(),
    }
}

/// The values to write at the end of the lines, from the head of the
/// function of `stop` (the nearest line above it that is not indented) to
/// `stop`: for each line, the variables it names, as `name = value`.
pub fn inline_values(
    rope: &Rope,
    stop: usize,
    known: &HashMap<&str, &str>,
) -> Vec<(usize, String)> {
    let mut first = stop;
    for line in (stop.saturating_sub(200)..=stop).rev() {
        first = line;
        let text = rope.line(line);
        let starts_bare = text.chars().next().is_some_and(|c| !c.is_whitespace());
        if line < stop && starts_bare && !text.trim_start().starts_with('}') {
            break;
        }
    }
    let mut out = Vec::new();
    for line in first..=stop {
        let text = rope.line(line);
        let mut seen: Vec<&str> = Vec::new();
        for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            if let Some((name, _)) = known.get_key_value(word)
                && !seen.contains(name)
            {
                seen.push(name);
            }
        }
        if seen.is_empty() {
            continue;
        }
        let shown: Vec<String> = seen
            .iter()
            .take(4)
            .map(|name| {
                let value = known[name];
                let mut v: String = value.chars().take(48).collect();
                if value.chars().count() > 48 {
                    v.push('…');
                }
                format!("{name} = {v}")
            })
            .collect();
        out.push((line, shown.join("   ")));
    }
    out
}

/// What a click in the panel asks.
pub enum Action {
    /// A command of the toolbar.
    Command(CommandId),
    /// Show this frame.
    Frame(usize),
    /// Unfold a scope or a value.
    Expand(i64),
    /// Fold a scope or a value.
    Collapse(i64),
    /// Evaluate what was typed in the console.
    Evaluate,
}

/// Why the program stopped, in words.
pub fn reason_text(t: &Strings, reason: &str) -> String {
    let i = match reason {
        "breakpoint" | "function breakpoint" | "data breakpoint" => 0,
        "step" => 1,
        "pause" => 2,
        "exception" => 3,
        "entry" => 4,
        _ => return reason.to_owned(),
    };
    t.dbg_reasons[i].to_owned()
}

/// The title of a section of the panel.
pub fn section(ui: &mut Ui, title: &str, colors: &Palette) {
    ui.label(
        RichText::new(title.to_uppercase())
            .font(strong(10.5))
            .color(colors.text_muted),
    );
}

/// A variable, and its members when it is open.
#[allow(clippy::too_many_arguments)]
pub fn tree_row(
    ui: &mut Ui,
    run: &Run,
    depth: usize,
    name: &str,
    value: &str,
    kind: &str,
    reference: i64,
    colors: &Palette,
    actions: &mut Vec<Action>,
) {
    if depth > 12 {
        return;
    }
    let open = reference > 0 && run.open.contains(&reference);
    let r = ui.horizontal(|ui| {
        ui.add_space(depth as f32 * 14.0);
        let arrow = if reference == 0 {
            " "
        } else if open {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        ui.label(RichText::new(arrow).size(11.0).color(colors.text_muted));
        let mut job = egui::text::LayoutJob::default();
        let font = FontId::monospace(12.0);
        job.append(
            name,
            0.0,
            egui::TextFormat::simple(
                font.clone(),
                if depth == 0 { colors.text } else { colors.info },
            ),
        );
        if !value.is_empty() {
            job.append(
                " = ",
                0.0,
                egui::TextFormat::simple(font.clone(), colors.text_muted),
            );
            job.append(value, 0.0, egui::TextFormat::simple(font, colors.text));
        }
        let label = ui.add(egui::Label::new(job).truncate().sense(Sense::click()));
        if !kind.is_empty() {
            label.clone().on_hover_text(kind);
        }
        label
    });
    if reference > 0 && r.inner.clicked() {
        actions.push(if open {
            Action::Collapse(reference)
        } else {
            Action::Expand(reference)
        });
    }
    if open && let Some(children) = run.variables.get(&reference) {
        for v in children {
            tree_row(
                ui,
                run,
                depth + 1,
                &v.name,
                &value_of(run, v),
                &v.kind,
                v.reference,
                colors,
                actions,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use vyron_panel::fake::Fake;

    #[test]
    fn the_values_of_the_lines_of_the_function() {
        let rope = Rope::from(
            "int g = 1;\n\nint area(int w, int h) {\n    int s = w * h;\n    return s;\n}\n",
        );
        let known: HashMap<&str, &str> = [("w", "5"), ("h", "8"), ("s", "40"), ("g", "1")]
            .into_iter()
            .collect();
        assert_eq!(
            inline_values(&rope, 4, &known),
            [
                (2, "w = 5   h = 8".to_owned()),
                (3, "s = 40   w = 5   h = 8".to_owned()),
                (4, "s = 40".to_owned()),
            ]
        );
    }

    #[test]
    fn what_the_program_writes_in_pieces_is_put_together() {
        let mut debug = Debugger::default();
        debug.output(Voice::Out, "one\r\ntw");
        debug.output(Voice::Out, "o");
        debug.output(Voice::Out, "\r\n\nthree\n");
        debug.output(Voice::Out, "fo");
        // Another voice does not end the line of the first.
        debug.output(Voice::Err, "no");
        debug.output(Voice::Out, "ur");
        debug.say(Voice::Info, "ended");
        debug.output(Voice::Out, "five\n");
        let lines: Vec<&str> = debug.console.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            lines,
            ["one", "two", "", "three", "fo", "no", "ur", "ended", "five"]
        );
    }

    #[test]
    fn an_error_is_shown_where_the_person_wrote_the_code() {
        let dir = std::env::temp_dir().join(format!("vyron-own-frame-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let project = dir.join("shop");
        let package = project.join(".venv/lib/pack.py");
        let library = dir.join("lib/vector.h");
        let own = project.join("src/price.py");
        for file in [&package, &library, &own] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        let frame = |path: Option<&PathBuf>| StackFrame {
            id: 0,
            name: "f".into(),
            path: path.cloned(),
            line: 0,
            column: 0,
        };
        let gone = project.join("gone.py");
        let frames = [
            frame(None),
            frame(Some(&library)),
            frame(Some(&package)),
            frame(Some(&gone)),
            frame(Some(&own)),
        ];
        assert_eq!(own_frame(&frames, &project), Some(4));
        assert_eq!(own_frame(&frames[..4], &project), None);
        assert_eq!(own_frame(&[], &project), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_error_is_told_in_words() {
        let t = vyron_core::Locale::En.strings();
        let words = |cause, said: &str| {
            fault_words(
                t,
                &Fault {
                    cause,
                    said: said.into(),
                },
            )
        };
        assert_eq!(
            words(Cause::Memory, "SIGSEGV"),
            "Access to forbidden memory (SIGSEGV)"
        );
        assert_eq!(words(Cause::Other, "KeyError: 'tea'"), "KeyError: 'tea'");
        assert_eq!(words(Cause::Other, ""), "The program met an error");
        assert_eq!(
            words(Cause::Thrown, "C++ Throw"),
            "C++ exception thrown here"
        );
        let mut debug = Debugger::default();
        assert_eq!(debug.fault_text(t), None);
        let mut run = Run::new(PathBuf::from("main.rs"));
        run.fault = Some(Fault {
            cause: Cause::Panic,
            said: String::new(),
        });
        debug.run = Some(run);
        assert_eq!(debug.fault_text(t).as_deref(), Some("The program panicked"));
        debug.output(Voice::Out, "thread 'main' panicked at src/main.rs:2:5:\n");
        debug.output(Voice::Out, "no price for tea\n");
        assert_eq!(debug.fault_text(t).as_deref(), Some("no price for tea"));
        // It goes on: the error is past.
        if let Some(run) = &mut debug.run {
            run.forget_stop();
        }
        assert_eq!(debug.fault_text(t), None);
    }

    #[test]
    fn breakpoints_follow_the_text() {
        let mut b = Breakpoints::at(&[1, 4, 6]);
        let mut rope = Rope::from("a\nb\nc\nd\ne\nf\ng\n");
        b.follow(&rope, vyron_filesystem::TextVersion::for_tests(1));
        assert!(!b.dirty);
        // Two lines above the second one.
        rope = Rope::from("a\nb\nc\nX\nY\nd\ne\nf\ng\n");
        b.follow(&rope, vyron_filesystem::TextVersion::for_tests(2));
        assert_eq!(b.lines(), [1, 6, 8]);
        assert!(b.dirty);
        // Typing on a line keeps its breakpoint there.
        rope = Rope::from("a\nb!\nc\nX\nY\nd\ne\nf\ng\n");
        b.follow(&rope, vyron_filesystem::TextVersion::for_tests(3));
        assert_eq!(b.lines(), [1, 6, 8]);
        // Lines taken away: their breakpoint goes to where they were.
        rope = Rope::from("a\nb!\nc\nX\nY\nd\ng\n");
        b.follow(&rope, vyron_filesystem::TextVersion::for_tests(4));
        assert_eq!(b.lines(), [1, 6]);
        b.toggle(6);
        b.toggle(0);
        assert_eq!(b.lines(), [0, 1]);
        assert!(b.has(0) && !b.has(6));
    }

    #[test]
    fn the_variables_unfold_level_by_level() {
        let variable = |name: &str, value: &str, reference| Variable {
            name: name.into(),
            value: value.into(),
            kind: String::new(),
            reference,
        };
        let mut run = Run::new(PathBuf::from("main.c"));
        run.scopes = vec![Scope {
            name: "Locals".into(),
            reference: 1,
            expensive: false,
        }];
        run.variables.insert(
            1,
            vec![
                variable("total", "42", 0),
                // The debugger gives an address: the fields say more.
                variable("origin", "point @ 0x7ffd1200", 2),
                variable("names", "vec of 2", 3),
            ],
        );
        run.variables
            .insert(2, vec![variable("x", "3", 0), variable("y", "4", 0)]);
        run.variables.insert(3, vec![variable("[0]", "Nora", 0)]);
        run.phase = Phase::Stopped(1, "exception".into());
        let mut stage = Stage::with(Fake::default(), run, |ui, run, _, t, colors| {
            if let Phase::Stopped(_, reason) = &run.phase {
                ui.label(reason_text(t, reason));
            }
            let mut actions = Vec::new();
            for s in &run.scopes {
                section(ui, &s.name, colors);
                let (name, reference) = (&s.name, s.reference);
                tree_row(ui, run, 0, name, "", "", reference, colors, &mut actions);
            }
            for a in actions {
                match a {
                    Action::Expand(r) => assert!(run.open.insert(r)),
                    Action::Collapse(r) => assert!(run.open.remove(&r)),
                    _ => panic!("only folds"),
                }
            }
            false
        });
        stage.assert_shows(&["LOCALS", "exception"]);
        stage.assert_hides(&["total"]);
        stage.click("Locals");
        stage.assert_shows(&["total = 42", "origin = {x = 3, y = 4}", "names = vec of 2"]);
        stage.assert_hides(&["0x7ffd1200", "[0]"]);
        stage.click("names = vec of 2");
        stage.assert_shows(&["[0] = Nora"]);
        stage.click("origin = {x = 3, y = 4}");
        let texts = stage.texts();
        assert!(texts.contains(&"x = 3".into()) && texts.contains(&"y = 4".into()));
        // A plain value has nothing to unfold.
        stage.click("total = 42");
        assert_eq!(stage.view().open.len(), 3);
        stage.click("Locals");
        stage.assert_hides(&["total", "x = 3", "Nora"]);
    }
}
