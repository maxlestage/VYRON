//! Code Playground: a piece of code run at once in the language chosen,
//! with what it printed beside it (`vyron-insight`).

use crate::look::Palette;
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::text::LayoutJob;
use egui::{Color32, Frame, Key, Margin, Modifiers, RichText, ScrollArea, Ui};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;
use vyron_core::i18n::fill;
use vyron_core::{Language, Strings};
use vyron_insight::playground::{self, Ended, Outcome};

/// How long after the last change the code runs again, as you type.
const LIVE_DELAY: f64 = 0.7;

/// How many runs the window remembers.
const KEPT_RUNS: usize = 8;

/// A run done: its language, how it ended, how long it took.
#[derive(Debug, Clone)]
pub struct Run {
    /// The language.
    pub language: Language,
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
    job: Option<(Receiver<Outcome>, Arc<AtomicBool>, Language)>,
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
    pub fn last(&self) -> Option<&Outcome> {
        self.runs
            .iter()
            .find(|r| r.language == self.language)
            .map(|r| &r.outcome)
    }
}

impl Workbench {
    /// The folder where each language keeps its last try.
    fn snippets(&self) -> Option<PathBuf> {
        let paths = self.paths.as_ref()?;
        Some(paths.state.with_file_name("playground"))
    }

    /// Keeps the code of the language shown for the next time.
    fn keep_snippet(&self) {
        let p = &self.playground;
        if let (Some(dir), Some(r)) = (self.snippets(), playground::runner(p.language)) {
            let _ = std::fs::create_dir_all(&dir);
            if let Err(e) = std::fs::write(dir.join(r.file), &p.code) {
                tracing::warn!("could not keep the snippet: {e}");
            }
        }
    }

    /// Shows `language`, with its last try or its example.
    pub(crate) fn playground_language(&mut self, language: Language) {
        let Some(r) = playground::runner(language) else {
            return;
        };
        if self.playground.language != language && !self.playground.code.is_empty() {
            self.keep_snippet();
        }
        let kept = self
            .snippets()
            .and_then(|d| std::fs::read_to_string(d.join(r.file)).ok())
            .filter(|c| !c.trim().is_empty());
        self.playground.language = language;
        self.playground.code = kept.unwrap_or_else(|| r.example.to_owned());
        self.playground.from = None;
    }

    /// Opens the Code Playground: with the text selected in the editor,
    /// in its language, when there is some.
    pub(crate) fn show_code_playground(&mut self) {
        if self.playground.open {
            self.close_playground();
            return;
        }
        self.playground.open = true;
        let selected = self.active.and_then(|i| self.docs.get(i)).and_then(|d| {
            let text = d.buffer.selected_text();
            playground::runner(d.language)
                .filter(|_| !text.trim().is_empty())
                .map(|_| (d.language, text, d.title()))
        });
        match selected {
            Some((language, text, name)) => {
                if !self.playground.code.is_empty() {
                    self.keep_snippet();
                }
                self.playground.language = language;
                self.playground.code = text;
                self.playground.from = Some(name);
            }
            None if self.playground.code.is_empty() => {
                let language = self
                    .active
                    .and_then(|i| self.docs.get(i))
                    .map(|d| d.language)
                    .filter(|l| playground::runner(*l).is_some())
                    .unwrap_or(self.playground.language);
                self.playground_language(language);
            }
            None => {}
        }
    }

    fn close_playground(&mut self) {
        self.keep_snippet();
        self.stop_playground();
        self.playground.open = false;
        self.focus_editor = true;
    }

    /// Runs the code shown.
    pub(crate) fn run_playground(&mut self) {
        self.stop_playground();
        let p = &mut self.playground;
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
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("vyron-playground".into())
            .spawn(move || {
                let out = playground::execute(
                    runner,
                    (&way, &program),
                    &code,
                    &input,
                    &dir,
                    limit,
                    &stop,
                );
                let _ = tx.send(out);
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        p.job = Some((rx, cancel, p.language));
        self.keep_snippet();
    }

    /// Stops the code running.
    pub(crate) fn stop_playground(&mut self) {
        if let Some((_, cancel, _)) = &self.playground.job {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Takes what the run gave.
    pub(crate) fn playground_poll(&mut self) {
        if let Some((rx, _, language)) = &self.playground.job
            && let Ok(outcome) = rx.try_recv()
        {
            let language = *language;
            let p = &mut self.playground;
            p.job = None;
            p.runs.insert(0, Run { language, outcome });
            p.runs.truncate(KEPT_RUNS);
        }
    }

    /// Opens the code in a new tab, in its language.
    fn playground_to_tab(&mut self) {
        let code = self.playground.code.clone();
        let language = self.playground.language;
        self.close_playground();
        self.new_document();
        if let Some(doc) = self.docs.last_mut() {
            doc.buffer.set_text(&code);
            doc.language = language;
        }
    }
}

/// A time as shown: `340 ms`, `12 s`.
pub fn took(t: &Strings, d: Duration) -> String {
    if d < Duration::from_secs(10) {
        fill(t.cp_ms, &[&d.as_millis()])
    } else {
        fill(t.cp_secs, &[&d.as_secs()])
    }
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
    let mut job = crate::markdown::code_job(text, Some(language), 13.5, colors);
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
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.playground.open {
        return;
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
    let p = &mut wb.playground;
    let runner = playground::runner(p.language);
    let found = runner.and_then(playground::available);
    let program = found
        .as_ref()
        .and_then(|(_, path)| path.file_name())
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let subtitle = if program.is_empty() {
        p.language.name().to_owned()
    } else {
        fill(t.cp_summary, &[&p.language.name(), &program])
    };
    let last = p.last().cloned();
    let faults = match (&last, runner) {
        (Some(o), Some(r)) if !o.ok() => playground::error_lines(&o.stderr, r.file),
        _ => BTreeSet::new(),
    };
    let header = modal::show(
        ctx,
        "vyron-code-playground",
        t,
        colors,
        (crate::icons::BEAKER, t.cp_title, &subtitle),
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
                    crate::spinner::spinner(ui);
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
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(avail.x - left - 12.0);
                    output(ui, p, last.as_ref(), &faults, &program, run_keys, t, colors);
                });
            });
        },
    );
    // As you type: once the code has rested a moment.
    let p = &mut wb.playground;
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
        wb.playground_language(language);
    }
    if asked.example
        && let Some(r) = playground::runner(wb.playground.language)
    {
        wb.playground.code = r.example.to_owned();
        wb.playground.from = None;
    }
    if asked.stop {
        wb.stop_playground();
    }
    if asked.run {
        wb.run_playground();
    }
    if asked.tab {
        wb.playground_to_tab();
    } else if header.close {
        wb.close_playground();
    }
}

/// What the last run printed, how it ended, and the runs before it.
#[allow(clippy::too_many_arguments)]
fn output(
    ui: &mut Ui,
    p: &PlaygroundState,
    last: Option<&Outcome>,
    faults: &BTreeSet<usize>,
    program: &str,
    run_keys: &str,
    t: &Strings,
    colors: &Palette,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t.cp_output).strong());
        if p.running() {
            ui.label(RichText::new(t.cp_running).color(colors.text_muted));
        } else if let Some(o) = last {
            let (text, colour) = status(t, o, program, colors);
            chip(ui, &text, colour, colors);
        }
        if let Some(o) = last
            && ui.small_button(t.cp_copy_output).clicked()
        {
            ui.ctx().copy_text(format!("{}{}", o.stdout, o.stderr));
        }
    });
    ui.add_space(4.0);
    let Some(o) = last else {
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
            let (text, colour) = status(t, &r.outcome, "", colors);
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
}
