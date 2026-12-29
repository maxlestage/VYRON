//! Code Playground: a piece of code run at once in the language chosen,
//! with what it printed beside it ([`crate::playground`]).

use crate::playground::{self, Ended, Outcome};
use egui::text::LayoutJob;
use egui::{Color32, Frame, Key, Margin, Modifiers, RichText, ScrollArea, Ui};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::i18n::fill;
use vyron_core::{Language, Strings};
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;

/// How long after the last change the code runs again, as you type.
const LIVE_DELAY: f64 = 0.7;

/// How many runs the window remembers.
const KEPT_RUNS: usize = 8;

/// A run done: its language, how it ended, how long it took.
#[derive(Debug, Clone)]
pub struct Run {
    /// The language.
    pub language: Language,
    /// The name of the program started for it.
    pub program: String,
    /// What it gave.
    pub outcome: Outcome,
}

/// The Code Playground window.
pub struct PlaygroundState {
    /// Whether it is open.
    pub open: bool,
    /// The language.
    pub language: Language,
    /// The code.
    pub code: String,
    /// What the program reads.
    pub input: String,
    /// Whether the code runs again after each change.
    pub live: bool,
    /// The longest a run may take, in seconds.
    pub limit: u64,
    /// The last run, the newest first.
    pub runs: Vec<Run>,
    /// Where the code came from, when it was taken from the editor.
    pub from: Option<String>,
    /// When the code last changed (the time of egui), for running as you
    /// type.
    edited_at: Option<f64>,
    /// The run going on, its language and its program.
    job: Option<(Task<Outcome>, Language, String)>,
}

impl Default for PlaygroundState {
    fn default() -> Self {
        PlaygroundState {
            open: false,
            language: Language::Python,
            code: String::new(),
            input: String::new(),
            live: false,
            limit: 10,
            runs: Vec::new(),
            from: None,
            edited_at: None,
            job: None,
        }
    }
}

impl PlaygroundState {
    /// Whether code is running.
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// The last run of the language shown.
    pub fn last(&self) -> Option<&Run> {
        self.runs.iter().find(|r| r.language == self.language)
    }
}

impl PlaygroundState {
    /// The folder where each language keeps its last try.
    fn snippets(&self, host: &dyn Host) -> Option<PathBuf> {
        host.kept_file("playground")
    }

    /// Keeps the code of the language shown for the next time.
    fn keep_snippet(&self, host: &dyn Host) {
        let p = self;
        if let (Some(dir), Some(r)) = (self.snippets(host), playground::runner(p.language)) {
            let _ = std::fs::create_dir_all(&dir);
            if let Err(e) = std::fs::write(dir.join(r.file), &p.code) {
                tracing::warn!("could not keep the snippet: {e}");
            }
        }
    }

    /// Shows `language`, with its last try or its example.
    pub(crate) fn playground_language(&mut self, host: &mut dyn Host, language: Language) {
        let Some(r) = playground::runner(language) else {
            return;
        };
        if self.language != language && !self.code.is_empty() {
            self.keep_snippet(host);
        }
        let kept = self
            .snippets(host)
            .and_then(|d| std::fs::read_to_string(d.join(r.file)).ok())
            .filter(|c| !c.trim().is_empty());
        self.language = language;
        self.code = kept.unwrap_or_else(|| r.example.to_owned());
        self.from = None;
    }

    /// Opens the Code Playground: with the text selected in the editor,
    /// in its language, when there is some.
    fn show_code_playground(&mut self, host: &mut dyn Host) {
        if self.open {
            self.close_playground(host);
            return;
        }
        self.open = true;
        let language = host
            .active_language()
            .filter(|l| playground::runner(*l).is_some());
        let selected = language.and_then(|language| {
            let text = host.selected_text().filter(|t| !t.trim().is_empty())?;
            Some((language, text, host.active_title().unwrap_or_default()))
        });
        match selected {
            Some((language, text, name)) => {
                if !self.code.is_empty() {
                    self.keep_snippet(host);
                }
                self.language = language;
                self.code = text;
                self.from = Some(name);
            }
            None if self.code.is_empty() => {
                let language = language.unwrap_or(self.language);
                self.playground_language(host, language);
            }
            None => {}
        }
    }

    fn close_playground(&mut self, host: &mut dyn Host) {
        self.keep_snippet(host);
        self.stop_playground();
        self.open = false;
        host.focus_editor();
    }

    /// Runs the code shown. Not while the project, or the file shown, is
    /// not trusted: the code may be taken from it, kept from the last time
    /// even.
    pub(crate) fn run_playground(&mut self, host: &mut dyn Host) {
        let places = [host.root(), host.active_path()];
        if places.into_iter().flatten().any(|p| !host.may_run(&p)) {
            self.edited_at = None;
            return;
        }
        self.stop_playground();
        let p = &mut *self;
        p.edited_at = None;
        let Some(runner) = playground::runner(p.language) else {
            return;
        };
        let Some((way, program)) = playground::available(runner) else {
            return;
        };
        let code = p.code.clone();
        let input = p.input.clone();
        let limit = Duration::from_secs(p.limit.max(1));
        let dir = std::env::temp_dir()
            .join(format!("vyron-playground-{}", std::process::id()))
            .join(runner.file.replace('.', "-"));
        let name = file_name(&program);
        let job = Task::spawn("vyron-playground", &host.repaint(), move |w| {
            playground::execute(
                runner,
                (&way, &program),
                &code,
                &input,
                &dir,
                limit,
                w.stop_flag(),
            )
        });
        p.job = Some((job, p.language, name));
        self.keep_snippet(host);
    }

    /// Stops the code running.
    fn stop_playground(&mut self) {
        if let Some((job, ..)) = &self.job {
            job.stop();
        }
    }

    /// Takes what the run gave.
    fn playground_poll(&mut self, host: &mut dyn Host) {
        if let Some((job, language, program)) = &mut self.job
            && let Some(ended) = job.poll()
        {
            let (language, program) = (*language, std::mem::take(program));
            let p = &mut *self;
            p.job = None;
            let task::Ended::Done(outcome) = ended else {
                let t = host.strings();
                host.say(
                    vyron_core::log::Level::Error,
                    fill(t.task_lost, &[&t.cp_title]),
                );
                return;
            };
            p.runs.insert(
                0,
                Run {
                    language,
                    program,
                    outcome,
                },
            );
            p.runs.truncate(KEPT_RUNS);
        }
    }

    /// Opens the code in a new tab, in its language.
    fn playground_to_tab(&mut self, host: &mut dyn Host) {
        let code = self.code.clone();
        let language = self.language;
        self.close_playground(host);
        host.open_scratch(&code, language);
    }
}

impl Tool for PlaygroundState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_code_playground(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // What is tried belongs to the person, in every project.
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.playground_poll(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

pub use vyron_panel::took;

/// The name of a program, without its folder.
fn file_name(program: &Path) -> String {
    program
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// How a run ended, in words, and its colour.
pub fn status(t: &Strings, o: &Outcome, program: &str, colors: &Palette) -> (String, Color32) {
    match &o.ended {
        Ended::Exited(code) => {
            let code = code.map_or_else(|| "—".to_owned(), |c| c.to_string());
            let mut text = fill(t.cp_exited, &[&code, &took(t, o.took)]);
            if let Some(c) = o.compiled_in {
                text.push_str(&format!(" · {}", fill(t.cp_compiled, &[&took(t, c)])));
            }
            (text, if o.ok() { colors.success } else { colors.error })
        }
        Ended::NotCompiled => (t.cp_not_compiled.to_owned(), colors.error),
        Ended::TimedOut => (
            fill(
                t.cp_timed_out,
                &[&took(t, o.took + o.compiled_in.unwrap_or_default())],
            ),
            colors.warning,
        ),
        Ended::Stopped => (t.cp_stopped.to_owned(), colors.warning),
        Ended::NotStarted(e) => (fill(t.cp_not_started, &[&program, e]), colors.error),
    }
}

/// The code in the colors of its language, the lines at fault marked.
fn layout(text: &str, language: Language, faults: &BTreeSet<usize>, colors: &Palette) -> LayoutJob {
    let mut job = vyron_panel::code_job::code_job(text, Some(language), 13.5, colors);
    if faults.is_empty() {
        return job;
    }
    // The byte where each line starts.
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |byte: usize| starts.partition_point(|&s| s <= byte).saturating_sub(1);
    let mark = colors.error.gamma_multiply(0.25);
    // Sections of the same look are merged: each is cut at its lines.
    let mut sections = Vec::with_capacity(job.sections.len());
    for section in std::mem::take(&mut job.sections) {
        let (start, end) = (section.byte_range.start.0, section.byte_range.end.0);
        let mut from = start;
        while from < end {
            let line = line_of(from);
            let to = starts.get(line + 1).copied().unwrap_or(end).min(end);
            let mut piece = section.clone();
            piece.byte_range = egui::text::ByteIndex(from)..egui::text::ByteIndex(to);
            if faults.contains(&line) {
                piece.format.background = mark;
            }
            sections.push(piece);
            from = to;
        }
    }
    job.sections = sections;
    job
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    run: bool,
    stop: bool,
    language: Option<Language>,
    example: bool,
    tab: bool,
}

/// The window of the Code Playground.
fn window(
    me: &mut PlaygroundState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut asked = Asked::default();
    let now = ctx.input(|i| i.time);
    // Mod+Enter runs, from anywhere in the window.
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)) {
        asked.run = true;
    }
    let run_keys = if cfg!(target_os = "macos") {
        "⌘+Enter"
    } else {
        "Ctrl+Enter"
    };
    let p = &mut *me;
    let runner = playground::runner(p.language);
    let found = runner.and_then(playground::available);
    let program = found
        .as_ref()
        .map_or_else(String::new, |(_, path)| file_name(path));
    let subtitle = if program.is_empty() {
        p.language.name().to_owned()
    } else {
        fill(t.cp_summary, &[&p.language.name(), &program])
    };
    let last = p.last().cloned();
    let faults = match (&last, runner) {
        (Some(Run { outcome, .. }), Some(r)) if !outcome.ok() => {
            playground::error_lines(&outcome.stderr, r.file)
        }
        _ => BTreeSet::new(),
    };
    let header = modal::show(
        ctx,
        "vyron-code-playground",
        t,
        colors,
        (vyron_panel::icons::BEAKER, t.cp_title, &subtitle),
        (1180.0, 760.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.cp_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                egui::ComboBox::from_label(t.cp_language)
                    .selected_text(p.language.name())
                    .show_ui(ui, |ui| {
                        for r in playground::RUNNERS {
                            let installed = playground::available(r).is_some();
                            let text = if installed {
                                RichText::new(r.language.name())
                            } else {
                                RichText::new(format!(
                                    "{}  ({})",
                                    r.language.name(),
                                    t.cp_not_installed
                                ))
                                .color(colors.text_muted)
                            };
                            if ui
                                .selectable_label(p.language == r.language, text)
                                .clicked()
                            {
                                asked.language = Some(r.language);
                            }
                        }
                    });
                ui.add_space(8.0);
                let can_run = found.is_some();
                if p.running() {
                    if ui
                        .button(RichText::new(t.cp_stop).color(colors.warning))
                        .clicked()
                    {
                        asked.stop = true;
                    }
                    vyron_panel::spinner::spinner(ui);
                } else if ui
                    .add_enabled(can_run, egui::Button::new(RichText::new(t.cp_run).strong()))
                    .on_hover_text(run_keys)
                    .clicked()
                {
                    asked.run = true;
                }
                ui.checkbox(&mut p.live, t.cp_live);
                ui.label(RichText::new(t.cp_limit).color(colors.text_muted));
                ui.add(
                    egui::DragValue::new(&mut p.limit)
                        .range(1..=300)
                        .suffix(" s"),
                );
                if ui.button(t.cp_example).clicked() {
                    asked.example = true;
                }
                if ui.button(t.cp_open_tab).clicked() {
                    asked.tab = true;
                }
            });
            if let Some(from) = &p.from {
                ui.label(
                    RichText::new(fill(t.cp_from_selection, &[from]))
                        .size(11.5)
                        .color(colors.text_muted),
                );
            }
            if found.is_none()
                && let Some(r) = runner
            {
                let programs: Vec<&str> = r.ways.iter().map(|w| w.program).collect();
                ui.label(
                    RichText::new(fill(
                        t.cp_missing,
                        &[&r.language.name(), &programs.join(", ")],
                    ))
                    .color(colors.warning),
                );
            }
            ui.add_space(6.0);
            let avail = ui.available_size();
            let left = (avail.x * 0.55).max(360.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left);
                    let language = p.language;
                    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                        let mut job = layout(text.as_str(), language, &faults, colors);
                        job.wrap.max_width = wrap;
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let editor_height = (avail.y - 130.0).max(160.0);
                    let name = ui
                        .label(RichText::new(t.ei_code).size(11.5).color(colors.text_muted))
                        .id;
                    Frame::new()
                        .fill(colors.background)
                        .corner_radius(8)
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt("vyron-playground-code")
                                .max_height(editor_height)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let r = ui
                                        .add(
                                            egui::TextEdit::multiline(&mut p.code)
                                                .id_salt("vyron-playground-editor")
                                                .code_editor()
                                                .desired_width(f32::INFINITY)
                                                .desired_rows(20)
                                                .frame(egui::Frame::NONE)
                                                .layouter(&mut layouter),
                                        )
                                        .labelled_by(name);
                                    if r.changed() {
                                        p.edited_at = Some(now);
                                    }
                                });
                        });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t.cp_input)
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut p.input)
                            .id_salt("vyron-playground-input")
                            .hint_text(t.cp_input_hint)
                            .code_editor()
                            .lock_focus(false)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(avail.x - left - 12.0);
                    output(ui, p, last.as_ref(), &faults, run_keys, t, colors);
                });
            });
        },
    );
    // As you type: once the code has rested a moment.
    let p = &mut *me;
    if p.live
        && let Some(at) = p.edited_at
    {
        if now - at >= LIVE_DELAY {
            asked.run = true;
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(LIVE_DELAY - (now - at)));
        }
    }
    if p.running() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    if let Some(language) = asked.language {
        me.playground_language(host, language);
    }
    if asked.example
        && let Some(r) = playground::runner(me.language)
    {
        me.code = r.example.to_owned();
        me.from = None;
    }
    if asked.stop {
        me.stop_playground();
    }
    if asked.run {
        me.run_playground(host);
    }
    if asked.tab {
        me.playground_to_tab(host);
    } else if header.close {
        me.close_playground(host);
    }
    false
}

/// What the last run printed, how it ended, and the runs before it.
#[allow(clippy::too_many_arguments)]
fn output(
    ui: &mut Ui,
    p: &PlaygroundState,
    last: Option<&Run>,
    faults: &BTreeSet<usize>,
    run_keys: &str,
    t: &Strings,
    colors: &Palette,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t.cp_output).strong());
        if p.running() {
            ui.label(RichText::new(t.cp_running).color(colors.text_muted));
        } else if let Some(r) = last {
            let (text, colour) = status(t, &r.outcome, &r.program, colors);
            chip(ui, &text, colour, colors);
        }
        if let Some(Run { outcome: o, .. }) = last
            && ui.small_button(t.cp_copy_output).clicked()
        {
            ui.ctx().copy_text(format!("{}{}", o.stdout, o.stderr));
        }
    });
    ui.add_space(4.0);
    let Some(Run { outcome: o, .. }) = last else {
        ui.label(RichText::new(fill(t.cp_press_run, &[&run_keys])).color(colors.text_muted));
        return;
    };
    let height = (ui.available_height() - 150.0).max(120.0);
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ScrollArea::both()
                .id_salt("vyron-playground-output")
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if o.stdout.is_empty() && o.stderr.is_empty() {
                        ui.label(RichText::new(t.cp_nothing_printed).color(colors.text_muted));
                    }
                    if !o.stdout.is_empty() {
                        ui.label(RichText::new(o.stdout.trim_end()).monospace().size(12.5));
                    }
                    if !o.stderr.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(t.cp_errors).size(11.0).color(colors.error));
                        ui.label(
                            RichText::new(o.stderr.trim_end())
                                .monospace()
                                .size(12.5)
                                .color(colors.error),
                        );
                    }
                });
        });
    if !faults.is_empty() {
        let lines: Vec<String> = faults.iter().map(|l| (l + 1).to_string()).collect();
        ui.label(
            RichText::new(fill(t.cp_error_lines, &[&lines.join(", ")]))
                .size(12.0)
                .color(colors.error),
        );
    }
    if p.runs.len() > 1 {
        ui.add_space(6.0);
        ui.label(RichText::new(t.cp_runs).size(11.5).color(colors.text_muted));
        for r in p.runs.iter().take(KEPT_RUNS) {
            let (text, colour) = status(t, &r.outcome, &r.program, colors);
            ui.horizontal(|ui| {
                ui.label(RichText::new(r.language.name()).size(12.0));
                ui.label(RichText::new(text).size(12.0).color(colour));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    fn t() -> &'static Strings {
        vyron_core::i18n::Locale::En.strings()
    }

    #[test]
    fn says_how_long_and_how_it_ended() {
        assert_eq!(took(t(), Duration::from_millis(340)), "340 ms");
        assert_eq!(took(t(), Duration::from_secs(12)), "12 s");
        let colors = Palette::of(&vyron_settings::ThemeSet::built_in().all()[0]);
        let o = Outcome {
            stdout: String::new(),
            stderr: String::new(),
            ended: Ended::Exited(Some(2)),
            took: Duration::from_millis(5),
            compiled_in: Some(Duration::from_millis(800)),
        };
        assert_eq!(
            status(t(), &o, "rustc", &colors).0,
            "Exit code 2 · 5 ms · compiled in 800 ms"
        );
        let o = Outcome {
            ended: Ended::TimedOut,
            took: Duration::from_secs(10),
            compiled_in: None,
            ..o
        };
        assert_eq!(
            status(t(), &o, "", &colors).0,
            "Stopped after 10 s: too long."
        );
    }

    #[test]
    fn marks_the_lines_at_fault() {
        let colors = Palette::of(&vyron_settings::ThemeSet::built_in().all()[0]);
        let text = "a = 1\nb = a +\nprint(b)\n";
        let job = layout(text, Language::Python, &BTreeSet::from([1]), &colors);
        let marked: String = job
            .sections
            .iter()
            .filter(|s| s.format.background != Color32::TRANSPARENT)
            .map(|s| &text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(marked.trim(), "b = a +");
    }

    #[test]
    fn the_code_of_a_folder_not_trusted_does_not_run() {
        let folder = Folder::with(&[("a.py", "print(1)\n")]);
        let mut host = Fake::on(&folder.0);
        host.held = vec![folder.0.clone()];
        let mut p = PlaygroundState {
            code: "print(1)".to_owned(),
            ..PlaygroundState::default()
        };
        p.run_playground(&mut host);
        assert!(!p.running());
        assert_eq!(host.said.len(), 1, "said once");
        assert_eq!(host.said[0].1, t().trust_first);
        // The folder closed, its file is still the one shown.
        host.root = None;
        host.active = Some(folder.0.join("a.py"));
        p.run_playground(&mut host);
        assert!(!p.running());
        assert_eq!(host.said.len(), 2);
        // Trusted: nothing is said, and it runs where there is a Python.
        host.held.clear();
        p.run_playground(&mut host);
        assert_eq!(host.said.len(), 2);
        let python = playground::runner(Language::Python).and_then(playground::available);
        assert_eq!(p.running(), python.is_some());
    }

    /// A run that ended with this code.
    fn run(language: Language, code: i32, ms: u64, stdout: &str, stderr: &str) -> Run {
        let outcome = Outcome {
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
            ended: Ended::Exited(Some(code)),
            took: Duration::from_millis(ms),
            compiled_in: None,
        };
        Run {
            language,
            program: String::new(),
            outcome,
        }
    }

    #[test]
    fn each_language_keeps_its_try_and_the_code_opens_in_a_tab() {
        let folder = Folder::with(&[]);
        let mut host = Fake::on(&folder.0);
        host.kept = Some(folder.0.clone());
        host.document = Some(("a.js".into(), Some(Language::JavaScript), String::new()));
        let mut stage = Stage::<PlaygroundState>::open(host);
        let example = playground::runner(Language::JavaScript).unwrap().example;
        stage.assert_shows(&[example]);
        stage.write(example, "console.log(41 + 1)");

        // Another language, then this one again. The name of the language
        // may be the subtitle too: the list is the last.
        let choose = |stage: &mut Stage<PlaygroundState>, from: &str, to: &str| {
            let placed = stage.placed();
            let list = placed.iter().rfind(|(text, _)| text == from).unwrap();
            stage.click_at(list.1.center());
            stage.click(to);
        };
        choose(&mut stage, "JavaScript", "Python");
        stage.assert_shows(&["for w in sorted(words, key=len):"]);
        stage.assert_hides(&["console.log"]);
        choose(&mut stage, "Python", "JavaScript");
        stage.assert_shows(&["console.log(41 + 1)"]);

        stage.click("Open in a tab");
        assert_eq!(stage.host().scratch, ["console.log(41 + 1)"]);
        assert!(!stage.view().is_open(), "it leaves the place to the tab");
    }

    #[test]
    fn a_run_shows_what_it_printed_and_the_lines_at_fault() {
        let trace = "Traceback (most recent call last):\n  File \"main.py\", line 2, in <module>\nNameError: name 'totl' is not defined\n";
        let view = PlaygroundState {
            open: true,
            code: "print('Nora')\nprint(totl)\n".into(),
            runs: vec![
                run(Language::Python, 1, 40, "Nora\n", trace),
                run(Language::Ruby, 0, 120, "", ""),
            ],
            ..PlaygroundState::default()
        };
        let mut stage = Stage::of(Fake::default(), view);
        stage.assert_shows(&[
            "Exit code 1 · 40 ms",
            "NameError: name 'totl' is not defined",
            "Lines at fault: 2",
            "Last runs",
            "Exit code 0 · 120 ms",
        ]);
        assert!(stage.texts().iter().any(|t| t == "Nora"));
        // The other language has its own run.
        stage.view().language = Language::Ruby;
        stage.draw();
        stage.assert_shows(&["The program printed nothing."]);
        stage.assert_hides(&["NameError", "Lines at fault"]);
    }

    /// `sh` is on every Unix.
    #[cfg(unix)]
    #[test]
    fn the_code_runs_with_its_input_from_the_button_and_from_the_keyboard() {
        let host = Fake {
            document: Some(("a.sh".into(), Some(Language::Shell), String::new())),
            ..Fake::default()
        };
        let mut stage = Stage::<PlaygroundState>::open(host);
        stage.assert_shows(&["Enter runs the code."]);
        let example = playground::runner(Language::Shell).unwrap().example;
        stage.write(example, "read who; echo \"Hello $who\"");
        stage.write("What the program will read…", "Nora");
        stage.click("Run");
        stage.wait(|p| p.view.runs.len() == 1);
        stage.assert_shows(&["Exit code 0 · ", "Hello Nora"]);

        stage.write("read who; echo \"Hello $who\"", "echo $((6 * 7)); exit 3");
        stage.key(Key::Enter, Modifiers::COMMAND);
        stage.wait(|p| p.view.runs.len() == 2);
        stage.assert_shows(&["Exit code 3 · "]);
        // The whole text: a duration could hold the same figures.
        assert!(stage.texts().iter().any(|t| t == "42"));
        assert!(!stage.texts().iter().any(|t| t == "Hello Nora"));
    }

    #[test]
    fn a_program_that_did_not_start_is_named_in_the_last_runs() {
        let failed = |language, program: &str| {
            let mut run = run(language, 0, 0, "", "");
            run.program = program.to_owned();
            run.outcome.ended = Ended::NotStarted("Permission denied".into());
            run
        };
        let view = PlaygroundState {
            open: true,
            language: Language::Ruby,
            runs: vec![
                failed(Language::Ruby, "ruby"),
                failed(Language::JavaScript, "node"),
            ],
            ..PlaygroundState::default()
        };
        let stage = Stage::of(Fake::default(), view);
        stage.assert_shows(&["Last runs"]);
        stage.assert_shows(&["Could not start ruby: Permission denied"]);
        stage.assert_shows(&["Could not start node: Permission denied"]);
    }
}
