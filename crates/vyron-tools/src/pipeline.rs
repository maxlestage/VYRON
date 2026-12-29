//! Visual Pipeline: the continuous integration of the project, drawn as a
//! graph of its jobs (`vyron-understand`).

pub mod follow;
pub mod log;

use egui::epaint::CubicBezierShape;
use egui::{
    Align2, Color32, FontId, Frame, Margin, Rect, RichText, Role, ScrollArea, Sense, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};
use follow::{Follow, Question, Read, Refused, others, runs_of};
use std::path::{Path, PathBuf};
use vyron_core::Language;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_forge::runs::{Again, Run, RunJob, State};
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::pipeline::{Job, Provider, Workflow};

/// The width of a card.
const CARD_W: f32 = 210.0;
/// The height of a card.
const CARD_H: f32 = 66.0;
/// Between two columns.
const GAP_X: f32 = 70.0;
/// Between two cards of a column.
const GAP_Y: f32 = 18.0;
/// Around the graph.
const PAD: f32 = 16.0;
/// The width of the panel of the chosen job.
const SIDE: f32 = 320.0;
/// The Visual Pipeline window.
#[derive(Default)]
pub struct PipelineState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// Its workflows.
    pub workflows: Vec<Workflow>,
    /// The workflow shown.
    pub chosen: usize,
    /// The job chosen in it.
    pub selected: Option<usize>,
    /// What it does on its server.
    pub follow: Follow,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl PipelineState {
    /// The run looked at of the workflow shown, if it was read.
    pub fn run(&self) -> Option<&Run> {
        let w = self.workflows.get(self.chosen)?;
        self.follow.read.get(&w.file)?.run()
    }

    /// The run that is followed, and the name of its workflow, for the console
    /// of the person.
    pub fn followed(&self) -> Option<(&Run, String)> {
        let name = self.workflows.get(self.chosen)?.name.clone();
        Some((self.run()?, name))
    }

    /// Opens Visual Pipeline and reads the files of the CI again.
    fn show_pipeline(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if self.root != root {
            self.forget();
        }
        let state = &mut *self;
        let before = state.workflows.get(state.chosen).map(|w| w.file.clone());
        state.open = true;
        state.unread = host.unread();
        state.workflows = root
            .as_deref()
            .map(vyron_understand::pipeline::read)
            .unwrap_or_default();
        // The same workflow as before, if it is still there.
        state.chosen = before
            .and_then(|f| state.workflows.iter().position(|w| w.file == f))
            .unwrap_or(0);
        state.selected = state.selected.filter(|&i| {
            state
                .workflows
                .get(state.chosen)
                .is_some_and(|w| i < w.jobs.len())
        });
        state.follow.open(host, root.as_deref());
        state.root = root;
        if let Some(w) = state.workflows.get(state.chosen) {
            state.follow.fetch(host, w);
        }
    }

    /// Takes the runs read; reads them again while one is going.
    /// Opens it on a job of a file of the CI.
    pub fn show_job(&mut self, host: &mut dyn Host, file: &Path, job: &str) {
        self.show_pipeline(host);
        let Some(at) = self.workflows.iter().position(|w| w.file == file) else {
            return;
        };
        let w = &self.workflows[at];
        self.selected = w.jobs.iter().position(|j| j.id == job);
        if self.chosen != at {
            self.chosen = at;
            // That of the other one is not waited for.
            self.follow.fetch = None;
            self.follow.fetch(host, w);
        }
    }

    fn pipeline_poll(&mut self, host: &mut dyn Host) {
        let w = self.workflows.get(self.chosen);
        self.follow.poll(host, w, self.open);
        if let Some(w) = w {
            self.follow.renew_log(w);
        }
    }
}

impl PipelineState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        // Said late, the last run of the project would be read as that of the
        // next one: their files have the same names.
        self.follow = Follow::default();
        self.root = None;
        self.workflows.clear();
        self.chosen = 0;
        self.selected = None;
        self.unread = Unread::default();
    }
}

impl Tool for PipelineState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_pipeline(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.pipeline_poll(host);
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

/// The icon, color and word of a state.
fn look_of(
    state: State,
    t: &'static Strings,
    colors: &Palette,
) -> (&'static str, Color32, &'static str) {
    match state {
        State::Success => (
            vyron_panel::icons::PASS_FILLED,
            colors.success,
            t.vp_success,
        ),
        State::Failure => (vyron_panel::icons::ERROR, colors.error, t.vp_failure),
        State::Running => (vyron_panel::icons::LOADING, colors.accent, t.vp_running),
        State::Queued => (vyron_panel::icons::CLOCKFACE, colors.warning, t.vp_queued),
        State::Cancelled => (
            vyron_panel::icons::CIRCLE_SLASH,
            colors.text_muted,
            t.vp_cancelled,
        ),
        State::Skipped => (
            vyron_panel::icons::CIRCLE_SLASH,
            colors.text_muted,
            t.vp_skipped,
        ),
        State::Neutral => (vyron_panel::icons::PASS, colors.text_muted, t.vp_neutral),
    }
}

/// How a job went in a run: the worst of its runs (a matrix), and the
/// longest of them.
fn job_state(job: &Job, run: Option<&Run>) -> Option<(State, Option<i64>)> {
    let runs = runs_of(job, &run?.jobs);
    let first = runs.first()?;
    let state = runs.iter().fold(first.state, |s, r| s.worst(r.state));
    let longest = runs.iter().filter_map(|r| r.seconds).max();
    Some((state, longest))
}

/// A duration, short: `45s`, `2m 30s`, `1h 05m`.
fn duration(secs: i64) -> String {
    match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {:02}s", s / 60, s % 60),
        s => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
    }
}

/// How a run goes: GitHub says that it waits as soon as one of its jobs does,
/// the others being done.
fn state_of(run: &Run) -> State {
    let began = |job: &RunJob| !matches!(job.state, State::Queued | State::Skipped);
    match run.state {
        State::Queued if run.jobs.iter().any(began) => State::Running,
        state => state,
    }
}

/// Where each card is: its column, then its place in the column.
fn places(w: &Workflow) -> Vec<Rect> {
    let mut rows = vec![0usize; w.columns()];
    w.jobs
        .iter()
        .map(|j| {
            let row = rows[j.depth];
            rows[j.depth] += 1;
            Rect::from_min_size(
                pos2(
                    PAD + j.depth as f32 * (CARD_W + GAP_X),
                    PAD + 22.0 + row as f32 * (CARD_H + GAP_Y),
                ),
                vec2(CARD_W, CARD_H),
            )
        })
        .collect()
}

/// The expressions of the CI, `${{ matrix.os }}`, written `‹matrix.os›`.
pub(crate) fn pretty(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${{") {
        let Some(end) = rest[start..].find("}}") else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push('‹');
        out.push_str(rest[start + 3..start + end].trim());
        out.push('›');
        rest = &rest[start + end + 2..];
    }
    out.push_str(rest);
    out
}

/// Shortens a text to `most` characters.
fn short(text: &str, most: usize) -> String {
    let text = &pretty(text);
    if text.chars().count() > most {
        let cut: String = text.chars().take(most.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        text.to_owned()
    }
}

/// What is asked in the window, done once it is drawn.
enum Ask {
    /// This file, at this line.
    Open(PathBuf, usize),
    /// A place a log speaks of: its line and its column.
    Place(PathBuf, usize, usize),
    /// A text, in a document of its own.
    Text(String),
    /// Another workflow of the project.
    Workflow(usize),
    /// Another run.
    Run(u64),
    /// The runs of every branch, or of this one.
    Every(bool),
    /// The person is asked before this is run again; none: they said no.
    Question(Option<Question>),
    /// They said yes.
    Again,
    /// The log of a job, by its number.
    Log(u64),
    /// Their account on this server.
    Connect,
}

/// The window of Visual Pipeline.
fn window(
    me: &mut PipelineState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let jobs: usize = me.workflows.iter().map(|w| w.jobs.len()).sum();
    let subtitle = match me.workflows.len() {
        0 => String::new(),
        1 => fill(t.vp_jobs, &[&jobs]),
        n => fill(t.vp_summary, &[&n, &jobs]),
    };
    let mut ask = None;
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-pipeline",
        t,
        colors,
        (vyron_panel::icons::PIPELINE, t.vp_title, &subtitle),
        (1100.0, 680.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.tm_no_folder).color(colors.text_muted));
                return;
            }
            if state.workflows.is_empty() {
                ui.label(RichText::new(t.vp_none).color(colors.text_muted));
                return;
            }
            if let Some(log) = &mut state.follow.log {
                let server = state.follow.server.as_ref();
                if !log::show(ui, log, server, &mut ask, t, colors) {
                    state.follow.log = None;
                }
                let w = state.workflows.get(state.chosen);
                if let Some(after) = w.and_then(|w| state.follow.wakes(w)) {
                    ui.ctx().request_repaint_after(after);
                }
                return;
            }
            // The workflows.
            ui.horizontal_wrapped(|ui| {
                for (i, w) in state.workflows.iter().enumerate() {
                    let color = if w.error.is_some() {
                        colors.error
                    } else if i == state.chosen {
                        colors.text
                    } else {
                        colors.text_muted
                    };
                    let icon = match w.provider {
                        Provider::Actions => vyron_panel::icons::PIPELINE,
                        Provider::GitLab => vyron_panel::icons::BRANCH,
                    };
                    let r = ui.selectable_label(
                        i == state.chosen,
                        RichText::new(format!("{icon} {}", w.name)).color(color),
                    );
                    if r.on_hover_text(w.file.display().to_string()).clicked() && i != state.chosen
                    {
                        ask = Some(Ask::Workflow(i));
                    }
                }
            });
            let Some(w) = state.workflows.get(state.chosen) else {
                return;
            };
            ui.horizontal_wrapped(|ui| {
                let file = ui.link(
                    RichText::new(w.file.display().to_string())
                        .monospace()
                        .size(11.5),
                );
                if file.clicked() {
                    ask = Some(Ask::Open(w.file.clone(), 1));
                }
                if !w.triggers.is_empty() {
                    ui.label(RichText::new(t.vp_on).size(12.0).color(colors.text_muted));
                    for trigger in &w.triggers {
                        chip(ui, trigger, colors.info, colors);
                    }
                }
                if state.selected.is_none() && w.error.is_none() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(t.vp_pick).size(12.0).color(colors.text_muted));
                    });
                }
            });
            let known = state.follow.read.get(&w.file);
            let run = known.and_then(Read::run);
            if state.follow.server_for(w).is_some() {
                run_line(ui, &state.follow, known, &mut ask, t, colors);
                if let Some(run) = run {
                    extra(ui, w, run, &mut ask, t, colors);
                }
            } else if let Some(server) = state.follow.server.as_ref()
                && server.kind.is_none()
                && w.error.is_none()
            {
                let host = server.address.host();
                let text = fill(t.vp_unknown_site, &[&host]);
                let sign_in = true;
                refusal(ui, &Refused { text, sign_in }, &mut ask, t, colors);
            }
            if let Some(after) = state.follow.wakes(w) {
                ui.ctx().request_repaint_after(after);
            }
            ui.separator();
            if let Some(e) = &w.error {
                ui.label(RichText::new(fill(t.vp_error, &[&t.plain(e)])).color(colors.error));
                return;
            }
            if w.jobs.is_empty() {
                ui.label(RichText::new(t.vp_no_job).color(colors.text_muted));
                return;
            }
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                if state.selected.is_none() {
                    canvas(ui, w, run, &mut state.selected, t, colors);
                    return;
                }
                let graph_w = (ui.available_width() - SIDE - 12.0).max(200.0);
                let down = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(vec2(graph_w, height), down, |ui| {
                    canvas(ui, w, run, &mut state.selected, t, colors);
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2(SIDE, height), down, |ui| {
                    ui.set_width(SIDE);
                    side(ui, w, run, &mut state.selected, t, colors, &mut ask);
                });
            });
        },
    );
    if header.refresh {
        me.show_pipeline(host);
    }
    if header.close {
        me.open = false;
        closed = true;
    }
    if let Some(ask) = ask {
        me.answer(host, ask);
    }
    closed
}

impl PipelineState {
    /// Does what was asked in the window.
    fn answer(&mut self, host: &mut dyn Host, ask: Ask) {
        let root = self.root.clone().unwrap_or_default();
        let w = self.workflows.get(self.chosen);
        match (ask, w) {
            (Ask::Open(file, line), _) => {
                self.open = false;
                host.open_file(root.join(file), line.saturating_sub(1), 0);
            }
            (Ask::Place(file, line, column), _) => {
                self.open = false;
                let (line, column) = (line.saturating_sub(1), column.saturating_sub(1));
                host.open_file(root.join(file), line, column);
            }
            (Ask::Text(text), _) => {
                self.open = false;
                host.open_scratch(&text, Language::PlainText);
            }
            (Ask::Workflow(i), _) => {
                self.chosen = i;
                self.selected = None;
                self.follow.question = None;
                self.follow.said = None;
                // That of the other one is not waited for.
                self.follow.fetch = None;
            }
            (Ask::Run(run), Some(w)) => self.follow.choose(host, w, run),
            (Ask::Every(every), Some(w)) => self.follow.every(host, w, every),
            (Ask::Question(question), _) => {
                self.follow.question = question;
                self.follow.said = None;
            }
            (Ask::Again, _) => self.follow.run_again(host),
            (Ask::Log(job), Some(_)) => {
                let Some(run) = self.run().cloned() else {
                    return;
                };
                if let Some(job) = run.jobs.iter().find(|j| j.id == job) {
                    self.follow.show_log(host, &run, job);
                }
            }
            (Ask::Connect, _) => {
                if let Some(server) = self.follow.server.clone() {
                    self.open = false;
                    host.connect_account(&server);
                }
            }
            (Ask::Run(_) | Ask::Every(_) | Ask::Log(_), None) => {}
        }
    }
}

/// What a server refused, and the way to another account when it helps.
fn refusal(
    ui: &mut Ui,
    why: &Refused,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    ui.horizontal_wrapped(|ui| {
        let text = RichText::new(&why.text).size(12.0).color(colors.warning);
        ui.label(text);
        if why.sign_in && ui.button(t.vp_connect).clicked() {
            *ask = Some(Ask::Connect);
        }
    });
}

/// A run in a few words: its number, its branch, when.
fn told(run: &Run, t: &'static Strings) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let ago = vyron_panel::ago(t, (now - run.started).max(0));
    fill(t.vp_run, &[&run.number, &short(&run.branch, 40), &ago])
}

/// The line of the runs: the one looked at, the others to choose from, and
/// what can be done again.
fn run_line(
    ui: &mut Ui,
    follow: &Follow,
    known: Option<&Read>,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let host = follow.server.as_ref().map_or("", |s| s.address.host());
    let muted = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
    };
    let runs = known.and_then(|known| known.runs.as_deref());
    let run = known.and_then(Read::run);
    ui.horizontal_wrapped(|ui| {
        match (runs, run) {
            (Some(runs), Some(run)) => {
                let (icon, color, word) = look_of(state_of(run), t, colors);
                ui.label(RichText::new(icon).size(14.0).color(color));
                egui::ComboBox::from_id_salt("vyron-pipeline-run")
                    .selected_text(RichText::new(told(run, t)).size(12.0))
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for one in runs {
                            let (icon, color, word) = look_of(one.state, t, colors);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icon).color(color))
                                    .on_hover_text(word);
                                if ui
                                    .selectable_label(one.id == run.id, told(one, t))
                                    .clicked()
                                {
                                    *ask = Some(Ask::Run(one.id));
                                }
                            });
                        }
                    })
                    .response
                    .on_hover_text(t.vp_run_pick);
                chip(ui, word, color, colors);
                if !run.sha.is_empty() {
                    let sha: String = run.sha.chars().take(7).collect();
                    let sha = RichText::new(sha).monospace().size(11.0);
                    ui.label(sha.color(colors.text_muted));
                }
                if let Some(page) = &run.page {
                    let text = fill(t.vp_run_open, &[&host]);
                    if ui.link(RichText::new(text).size(12.0)).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                    }
                }
            }
            (Some(_), None) if follow.every => muted(ui, t.vp_run_never_any),
            (Some(_), None) => {
                let branch = follow.branch.as_deref().unwrap_or("HEAD");
                muted(ui, &fill(t.vp_run_never, &[&branch]));
            }
            (None, _) if known.is_some_and(|known| known.trouble.is_some()) => {}
            (None, _) => muted(ui, &fill(t.vp_run_loading, &[&host])),
        }
        if runs.is_some() && follow.branch.is_some() {
            let mut every = follow.every;
            if ui.checkbox(&mut every, t.vp_every).changed() {
                *ask = Some(Ask::Every(every));
            }
        }
        for what in run.map(|run| follow.offers(run)).unwrap_or_default() {
            let text = match what {
                Again::Failed => t.vp_again_failed,
                Again::All => t.vp_again_all,
            };
            let free = follow.again.is_none();
            if ui.add_enabled(free, egui::Button::new(text)).clicked()
                && let Some(run) = run
            {
                *ask = Some(Ask::Question(Some(Question {
                    run: run.id,
                    number: run.number,
                    what,
                })));
            }
        }
        if follow.is_busy() {
            vyron_panel::spinner::spinner(ui);
        }
    });
    if let Some(question) = &follow.question {
        ui.horizontal_wrapped(|ui| {
            let text = match question.what {
                Again::Failed => t.vp_again_ask_failed,
                Again::All => t.vp_again_ask_all,
            };
            ui.label(fill(text, &[&question.number, &host]));
            if ui.button(t.vp_again_yes).clicked() {
                *ask = Some(Ask::Again);
            }
            if ui.button(t.cancel).clicked() {
                *ask = Some(Ask::Question(None));
            }
        });
    }
    match &follow.said {
        Some(Ok(text)) => {
            ui.label(RichText::new(text).size(12.0).color(colors.success));
        }
        Some(Err(why)) => refusal(ui, why, ask, t, colors),
        None => {}
    }
    if let Some(why) = known.and_then(|known| known.trouble.as_ref()) {
        refusal(ui, why, ask, t, colors);
    }
}

/// The jobs of the run that the file does not have.
fn extra(
    ui: &mut Ui,
    w: &Workflow,
    run: &Run,
    ask: &mut Option<Ask>,
    t: &'static Strings,
    colors: &Palette,
) {
    let others = others(w, run);
    if others.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let text = RichText::new(t.vp_others).size(12.0);
        ui.label(text.color(colors.text_muted));
        for job in others {
            let (icon, color, word) = look_of(job.state, t, colors);
            let name = format!("{icon} {}", short(&job.name, 40));
            let one = ui.button(RichText::new(name).size(12.0).color(color));
            if one.on_hover_text(word).clicked() {
                *ask = Some(Ask::Log(job.id));
            }
        }
    });
}

/// The graph: the jobs in columns, linked to those they wait for.
fn canvas(
    ui: &mut Ui,
    w: &Workflow,
    run: Option<&Run>,
    selected: &mut Option<usize>,
    t: &'static Strings,
    colors: &Palette,
) {
    let places = places(w);
    let edges = w.edges();
    let width = PAD * 2.0 + w.columns() as f32 * (CARD_W + GAP_X) - GAP_X;
    let height = places.iter().map(|r| r.max.y).fold(0.0, f32::max) + PAD;
    ScrollArea::both()
        .id_salt(("vyron-pipeline-canvas", &w.file))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let at = |r: Rect| r.translate(area.min.to_vec2());
            let painter = ui.painter_at(ui.clip_rect());
            // The stages of GitLab, over their columns.
            if w.provider == Provider::GitLab {
                for col in 0..w.columns() {
                    let mut stages: Vec<&str> = w
                        .jobs
                        .iter()
                        .filter(|j| j.depth == col)
                        .filter_map(|j| j.stage.as_deref())
                        .collect();
                    stages.dedup();
                    let x = area.min.x + PAD + col as f32 * (CARD_W + GAP_X);
                    painter.text(
                        pos2(x + 2.0, area.min.y + PAD),
                        Align2::LEFT_TOP,
                        format!("{} · {}", t.vp_stage, stages.join(", ")).to_uppercase(),
                        FontId::proportional(10.5),
                        colors.text_muted,
                    );
                }
            }
            let hovered = ui.input(|i| i.pointer.hover_pos()).and_then(|p| {
                places
                    .iter()
                    .position(|r| at(*r).contains(p) && ui.clip_rect().contains(p))
            });
            let lit = selected.or(hovered);
            // The links, under the cards.
            for &(from, to) in &edges {
                let a = at(places[from]);
                let b = at(places[to]);
                let start = pos2(a.max.x, a.center().y);
                let end = pos2(b.min.x - 4.0, b.center().y);
                let bend = ((end.x - start.x) * 0.5).max(30.0);
                let on = lit.is_some_and(|i| i == from || i == to);
                let color = if on {
                    colors.accent
                } else {
                    mix(colors.border, colors.text_muted, 0.45)
                };
                painter.add(CubicBezierShape::from_points_stroke(
                    [
                        start,
                        pos2(start.x + bend, start.y),
                        pos2(end.x - bend, end.y),
                        end,
                    ],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(if on { 2.0 } else { 1.3 }, color),
                ));
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        end + vec2(4.0, 0.0),
                        end + vec2(-3.0, -4.0),
                        end + vec2(-3.0, 4.0),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
            for (i, job) in w.jobs.iter().enumerate() {
                let rect = at(places[i]);
                let r = ui
                    .interact(
                        rect,
                        egui::Id::unique(("vyron-pipeline-job", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &job.name));
                if r.clicked() {
                    *selected = if *selected == Some(i) { None } else { Some(i) };
                }
                card(
                    &painter,
                    rect,
                    job,
                    (*selected == Some(i), r.hovered()),
                    job_state(job, run),
                    t,
                    colors,
                );
            }
        });
}

/// A job, on its card.
fn card(
    painter: &egui::Painter,
    rect: Rect,
    job: &Job,
    (chosen, hovered): (bool, bool),
    went: Option<(State, Option<i64>)>,
    t: &'static Strings,
    colors: &Palette,
) {
    let back = if chosen {
        mix(colors.surface_alt, colors.accent, 0.16)
    } else if hovered {
        mix(colors.surface_alt, colors.text, 0.05)
    } else {
        colors.surface_alt
    };
    painter.rect_filled(rect, 9.0, back);
    painter.rect_stroke(
        rect,
        9.0,
        Stroke::new(
            if chosen { 1.6 } else { 1.0 },
            if chosen {
                colors.accent
            } else {
                mix(colors.border, colors.text_muted, 0.2)
            },
        ),
        egui::StrokeKind::Inside,
    );
    // A bar on the left: how it went in the last run, or what kind of job.
    let bar = if let Some((state, _)) = went {
        look_of(state, t, colors).1
    } else if job.calls.is_some() {
        colors.info
    } else if job.condition.is_some() {
        colors.warning
    } else {
        colors.accent
    };
    painter.rect_filled(
        Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(3.0, rect.height() - 20.0)),
        2.0,
        bar,
    );
    let left = rect.min.x + 14.0;
    // What is written on the right of the name.
    let marks = 10.0
        + if went.is_some() { 22.0 } else { 0.0 }
        + if job.condition.is_some() { 18.0 } else { 0.0 };
    let mut name = egui::text::LayoutJob::simple_singleline(
        pretty(&job.name),
        FontId::proportional(13.0),
        colors.text,
    );
    let room = rect.max.x - marks - left;
    name.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let name = painter.layout_job(name);
    painter.galley(pos2(left, rect.min.y + 10.0), name, colors.text);
    let mut second = if job.runs_on.is_empty() {
        String::new()
    } else {
        short(&job.runs_on, 22)
    };
    if job.matrix != 1 {
        let n = if job.matrix == 0 {
            "×?".to_owned()
        } else {
            format!("×{}", job.matrix)
        };
        second = if second.is_empty() {
            n
        } else {
            format!("{second}  {n}")
        };
    }
    painter.text(
        pos2(left, rect.min.y + 29.0),
        Align2::LEFT_TOP,
        second,
        FontId::monospace(10.5),
        colors.text_muted,
    );
    let third = match &job.calls {
        Some(calls) => format!("→ {}", short(calls, 26)),
        None if job.steps.len() == 1 => t.vp_step_one.to_owned(),
        None => fill(t.vp_steps_count, &[&job.steps.len()]),
    };
    painter.text(
        pos2(left, rect.min.y + 45.0),
        Align2::LEFT_TOP,
        third,
        FontId::proportional(11.0),
        colors.text_muted,
    );
    let mut right = rect.max.x - 10.0;
    if let Some((state, secs)) = went {
        let (icon, color, _) = look_of(state, t, colors);
        painter.text(
            pos2(right, rect.min.y + 8.0),
            Align2::RIGHT_TOP,
            icon,
            FontId::proportional(14.0),
            color,
        );
        right -= 22.0;
        if let Some(secs) = secs {
            painter.text(
                pos2(rect.max.x - 10.0, rect.min.y + 45.0),
                Align2::RIGHT_TOP,
                duration(secs),
                FontId::monospace(10.5),
                colors.text_muted,
            );
        }
    }
    if job.condition.is_some() {
        painter.text(
            pos2(right, rect.min.y + 10.0),
            Align2::RIGHT_TOP,
            "if",
            FontId::monospace(10.5),
            colors.warning,
        );
    }
}

/// The panel of the chosen job: what it waits for, where it runs, its steps.
fn side(
    ui: &mut Ui,
    w: &Workflow,
    run: Option<&Run>,
    selected: &mut Option<usize>,
    t: &'static Strings,
    colors: &Palette,
    ask: &mut Option<Ask>,
) {
    let Some(job) = selected.and_then(|i| w.jobs.get(i)) else {
        return;
    };
    ScrollArea::vertical()
        .id_salt("vyron-pipeline-side")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(pretty(&job.name)).strong().size(15.0)).wrap());
            if job.name != job.id {
                ui.label(
                    RichText::new(&job.id)
                        .monospace()
                        .size(11.0)
                        .color(colors.text_muted),
                );
            }
            if ui.link(t.vp_open).clicked() {
                *ask = Some(Ask::Open(w.file.clone(), job.line));
            }
            ui.add_space(6.0);
            let runs: Vec<&RunJob> = run.map(|r| runs_of(job, &r.jobs)).unwrap_or_default();
            if !runs.is_empty() {
                ui.label(RichText::new(t.vp_runs).size(11.0).color(colors.text_muted));
                for r in runs {
                    let (icon, color, word) = look_of(r.state, t, colors);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon).color(color))
                            .on_hover_text(word);
                        ui.add(egui::Label::new(RichText::new(&r.name).size(12.0)).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // One that was not run has none.
                            if r.state != State::Skipped
                                && ui.link(RichText::new(t.vp_log).size(12.0)).clicked()
                            {
                                *ask = Some(Ask::Log(r.id));
                            }
                            if let Some(secs) = r.seconds {
                                ui.label(
                                    RichText::new(duration(secs))
                                        .monospace()
                                        .size(11.0)
                                        .color(colors.text_muted),
                                );
                            }
                        });
                    });
                }
                ui.add_space(6.0);
            }
            let row = |ui: &mut Ui, label: &str, value: &str, color: Color32| {
                ui.label(RichText::new(label).size(11.0).color(colors.text_muted));
                ui.add(
                    egui::Label::new(RichText::new(value).monospace().size(11.5).color(color))
                        .wrap(),
                );
                ui.add_space(4.0);
            };
            if let Some(stage) = &job.stage {
                row(ui, t.vp_stage, stage, colors.text);
            }
            if !job.runs_on.is_empty() {
                row(ui, t.vp_runs_on, &pretty(&job.runs_on), colors.text);
            }
            if job.matrix != 1 {
                let text = if job.matrix == 0 {
                    t.vp_matrix_dynamic.to_owned()
                } else {
                    fill(t.vp_matrix, &[&job.matrix])
                };
                ui.label(RichText::new(text).size(12.0).color(colors.text));
                ui.add_space(4.0);
            }
            if let Some(condition) = &job.condition {
                row(ui, t.vp_condition, condition, colors.warning);
            }
            if let Some(calls) = &job.calls {
                row(ui, t.vp_calls, calls, colors.info);
            }
            if !job.needs.is_empty() {
                ui.label(
                    RichText::new(t.vp_needs)
                        .size(11.0)
                        .color(colors.text_muted),
                );
                ui.horizontal_wrapped(|ui| {
                    for need in &job.needs {
                        let found = w.jobs.iter().position(|j| &j.id == need);
                        let name = pretty(found.map_or(need.as_str(), |i| w.jobs[i].name.as_str()));
                        if chip(ui, &name, colors.accent, colors)
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && found.is_some()
                        {
                            *selected = found;
                        }
                    }
                });
                ui.add_space(4.0);
            }
            if !job.steps.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(fill(t.vp_steps, &[&job.steps.len()]))
                        .strong()
                        .size(12.5),
                );
                for (n, step) in job.steps.iter().enumerate() {
                    Frame::new()
                        .fill(mix(colors.surface, colors.background, 0.5))
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                ui.label(
                                    RichText::new(format!("{}", n + 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(colors.text_muted),
                                );
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(&step.name).size(12.5))
                                            .wrap(),
                                    );
                                    if let Some(uses) = &step.uses
                                        && uses != &step.name
                                    {
                                        ui.label(
                                            RichText::new(uses)
                                                .monospace()
                                                .size(11.0)
                                                .color(colors.accent),
                                        );
                                    }
                                    if let Some(run) = &step.run
                                        && run.trim() != step.name
                                    {
                                        let lines: Vec<&str> = run.lines().take(4).collect();
                                        let mut shown = lines.join("\n");
                                        if run.lines().count() > 4 {
                                            shown.push_str("\n…");
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(shown)
                                                    .monospace()
                                                    .size(10.5)
                                                    .color(colors.text_muted),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });
                            });
                        });
                    ui.add_space(3.0);
                }
            }
        });
}

#[cfg(test)]
mod tests;
