//! The debugger: breakpoints in the margin of the editor, a session with
//! the debugger of the language (lldb-dap or GDB for Rust, C and C++,
//! debugpy for Python, `rythme dap`), the line where the program stopped lit in the
//! editor, and a panel with the call stack, the variables and a console
//! where expressions are evaluated.
//!
//! F5 builds what must be built (Cargo, the C compiler), starts the
//! program and stops at the breakpoints; F10, F11 and Shift+F11 go a step
//! further, F5 again lets the program go on, Shift+F5 stops it.

use egui::{FontId, RichText, Sense, Ui};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Strings};
use vyron_dap::adapters::{self, Kind, Plan, Problem};
use vyron_dap::{Session, Value};
use vyron_editor::Rope;
use vyron_editor_view::debug::Breakpoints;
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
    /// The end of the configuration: the program may run.
    Configured,
    /// The frames of a thread, at a stop (its epoch).
    StackTrace(u64),
    /// The scopes of the frame shown, at a stop (its epoch).
    Scopes(u64),
    /// The variables of a scope or a value, at a stop (its epoch).
    Variables(u64, i64),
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
    /// The program was asked to start.
    pub launched: bool,
    /// The breakpoints were sent: the program may run.
    pub configured: bool,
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
            launched: false,
            configured: false,
            frames: Vec::new(),
            frame: 0,
            scopes: Vec::new(),
            variables: HashMap::new(),
            open: HashSet::new(),
            epoch: 0,
            threads: Vec::new(),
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
        self.frames.clear();
        self.frame = 0;
        self.scopes.clear();
        self.variables.clear();
    }
}

/// The debugger of the workbench.
#[derive(Default)]
pub struct Debugger {
    /// The breakpoints of the files that are not open.
    pub closed: HashMap<PathBuf, Vec<usize>>,
    /// The session, if one runs.
    pub run: Option<Run>,
    /// The console.
    pub console: Vec<Said>,
    /// The expression being typed in the console.
    pub input: String,
    /// The file and the line where the program stopped.
    pub location: Option<(PathBuf, usize)>,
    /// The values written in the editor must be found again.
    pub values_dirty: bool,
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
            let lines = doc.breakpoints.lines();
            if lines.is_empty() {
                self.closed.remove(path);
            } else {
                self.closed.insert(path.clone(), lines);
            }
        }
    }

    /// The breakpoints of a file that opens.
    pub fn restore(&mut self, path: &Path) -> Breakpoints {
        self.closed
            .remove(path)
            .map(|lines| {
                let mut b = Breakpoints::at(&lines);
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

    /// Writes a line in the console of the debugger.
    pub fn say(&mut self, kind: Voice, text: impl Into<String>) {
        let text: String = text.into();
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
}

/// What the person sees of a problem.
pub fn problem_text(t: &Strings, problem: &Problem) -> String {
    match problem {
        Problem::Unsupported(language) => fill(t.dbg_unsupported, &[&language.name()]),
        Problem::Missing { adapter, install } => fill(t.dbg_missing, &[adapter, install]),
        Problem::Build(_) => t.dbg_build_failed.to_owned(),
        Problem::Facile => t.dbg_facile.to_owned(),
        Problem::NoProgram => t.dbg_no_program.to_owned(),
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
    fn breakpoints_follow_the_text() {
        let mut b = Breakpoints::at(&[1, 4, 6]);
        let mut rope = Rope::from("a\nb\nc\nd\ne\nf\ng\n");
        b.follow(&rope, 1);
        assert!(!b.dirty);
        // Two lines above the second one.
        rope = Rope::from("a\nb\nc\nX\nY\nd\ne\nf\ng\n");
        b.follow(&rope, 2);
        assert_eq!(b.lines(), [1, 6, 8]);
        assert!(b.dirty);
        // Typing on a line keeps its breakpoint there.
        rope = Rope::from("a\nb!\nc\nX\nY\nd\ne\nf\ng\n");
        b.follow(&rope, 3);
        assert_eq!(b.lines(), [1, 6, 8]);
        // Lines taken away: their breakpoint goes to where they were.
        rope = Rope::from("a\nb!\nc\nX\nY\nd\ng\n");
        b.follow(&rope, 4);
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
