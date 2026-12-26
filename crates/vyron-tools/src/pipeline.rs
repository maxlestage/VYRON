//! Visual Pipeline: the continuous integration of the project, drawn as a
//! graph of its jobs (`vyron-understand`).

use egui::epaint::CubicBezierShape;
use egui::{
    Align2, Color32, FontId, Frame, Margin, Rect, RichText, Role, ScrollArea, Sense, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;
use vyron_understand::pipeline::{Job, Provider, Workflow};
use vyron_understand::runs::{Run, RunJob, State};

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
/// How often a run that is going is read again.
const AGAIN: Duration = Duration::from_secs(30);

/// What is known of the last run of a workflow on GitHub.
#[derive(Debug, Clone)]
pub enum Last {
    /// Being read.
    Loading,
    /// It never ran on the branch.
    Never,
    /// The run.
    Found(Run),
    /// It could not be read: why.
    Failed(String),
}

type Fetch = (PathBuf, Task<Result<Option<Run>, String>>);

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
    /// The repository of GitHub of the project: owner, name.
    pub github: Option<(String, String)>,
    /// The branch checked out.
    pub branch: Option<String>,
    /// The last runs, by file of workflow, and when they were read.
    pub runs: HashMap<PathBuf, (Last, Instant)>,
    fetch: Option<Fetch>,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl PipelineState {
    /// The last run of the workflow shown, if it was read.
    pub fn run(&self) -> Option<&Run> {
        let w = self.workflows.get(self.chosen)?;
        match self.runs.get(&w.file) {
            Some((Last::Found(run), _)) => Some(run),
            _ => None,
        }
    }
}

/// Whether the runs of a workflow can be read on GitHub.
fn on_github(w: &Workflow) -> bool {
    w.provider == Provider::Actions && w.file.starts_with(".github") && w.error.is_none()
}

impl PipelineState {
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
        let repo = root.as_deref().and_then(vyron_git::Repo::discover);
        state.github = repo
            .as_ref()
            .and_then(|r| r.remote_url("origin"))
            .and_then(|u| vyron_understand::runs::github_repo(&u));
        state.branch = repo.as_ref().and_then(vyron_git::Repo::current_branch);
        state.root = root;
        self.pipeline_fetch(host, true);
    }

    /// Reads the last run of the workflow shown, on GitHub, unless it was
    /// read a moment ago or is being read.
    fn pipeline_fetch(&mut self, host: &mut dyn Host, force: bool) {
        let state = &mut *self;
        let (Some(w), Some((owner, repo))) = (state.workflows.get(state.chosen), &state.github)
        else {
            return;
        };
        if !on_github(w) || state.fetch.is_some() {
            return;
        }
        if !force && state.runs.contains_key(&w.file) {
            return;
        }
        let file = w.file.clone();
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (owner, repo, branch) = (owner.clone(), repo.clone(), state.branch.clone());
        let job = Task::spawn("vyron-pipeline-runs", &host.repaint(), move |_| {
            let token = vyron_understand::runs::token();
            vyron_understand::runs::latest(
                (&owner, &repo),
                &name,
                branch.as_deref(),
                token.as_deref(),
            )
        });
        state
            .runs
            .entry(file.clone())
            .or_insert((Last::Loading, Instant::now()));
        state.fetch = Some((file, job));
    }

    /// Takes the run read; reads it again while it is going.
    fn pipeline_poll(&mut self, host: &mut dyn Host) {
        if let Some((file, job)) = &mut self.fetch
            && let Some(ended) = job.poll()
        {
            let t = host.strings();
            let last = match task::done_or(ended, &fill(t.task_lost, &[&t.vp_title])) {
                Ok(Some(run)) => Last::Found(run),
                Ok(None) => Last::Never,
                Err(e) => Last::Failed(e),
            };
            let file = file.clone();
            self.fetch = None;
            self.runs.insert(file, (last, Instant::now()));
        }
        if !self.open {
            return;
        }
        let state = &*self;
        let again =
            state
                .workflows
                .get(state.chosen)
                .is_some_and(|w| match state.runs.get(&w.file) {
                    None => true,
                    Some((Last::Found(run), at)) => {
                        (run.state.going() || run.jobs.iter().any(|j| j.state.going()))
                            && at.elapsed() >= AGAIN
                    }
                    _ => false,
                });
        if again {
            self.pipeline_fetch(host, true);
        }
    }
}

impl PipelineState {
    /// Lets go of the project read: what is asked for it, what was found.
    fn forget(&mut self) {
        // Said late, the last run of the project would be read as that of the
        // next one: their files have the same names.
        self.fetch = None;
        self.runs.clear();
        self.root = None;
        self.workflows.clear();
        self.chosen = 0;
        self.selected = None;
        self.github = None;
        self.branch = None;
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
    let runs = vyron_understand::runs::runs_of(job, &run?.jobs);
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
fn pretty(text: &str) -> String {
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
    Open(PathBuf, usize),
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
                        state.chosen = i;
                        state.selected = None;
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
            if on_github(w) && state.github.is_some() {
                let last = state.runs.get(&w.file).map(|(last, _)| last);
                run_line(
                    ui,
                    last,
                    state.fetch.is_some(),
                    state.branch.as_deref(),
                    t,
                    colors,
                );
            }
            let run = match state.runs.get(&w.file) {
                Some((Last::Found(run), _)) => Some(run),
                _ => None,
            };
            if run.is_some_and(|r| r.state.going() || r.jobs.iter().any(|j| j.state.going())) {
                ui.ctx().request_repaint_after(Duration::from_secs(5));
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
    if let Some(Ask::Open(file, line)) = ask {
        let root = me.root.clone().unwrap_or_default();
        me.open = false;
        host.open_file(root.join(file), line.saturating_sub(1), 0);
    } else if header.close {
        me.open = false;
        closed = true;
    }
    closed
}

/// The line of the last run: how it went, when, a link to it.
fn run_line(
    ui: &mut Ui,
    last: Option<&Last>,
    fetching: bool,
    branch: Option<&str>,
    t: &'static Strings,
    colors: &Palette,
) {
    ui.horizontal_wrapped(|ui| {
        match last {
            None | Some(Last::Loading) => {
                ui.label(
                    RichText::new(t.vp_run_loading)
                        .size(12.0)
                        .color(colors.text_muted),
                );
            }
            Some(Last::Never) => {
                ui.label(
                    RichText::new(fill(t.vp_run_never, &[&branch.unwrap_or("HEAD")]))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            }
            Some(Last::Failed(e)) => {
                ui.label(
                    RichText::new(fill(t.vp_run_error, &[&t.plain(e)]))
                        .size(12.0)
                        .color(colors.error),
                );
                if vyron_understand::runs::token().is_none() {
                    ui.label(
                        RichText::new(t.vp_run_token)
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
            }
            Some(Last::Found(run)) => {
                let (icon, color, word) = look_of(run.state, t, colors);
                ui.label(RichText::new(icon).size(14.0).color(color));
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64);
                let ago = vyron_panel::ago(t, (now - run.started).max(0));
                ui.label(
                    RichText::new(fill(t.vp_run, &[&run.number, &run.branch, &ago])).size(12.0),
                );
                chip(ui, word, color, colors);
                if !run.sha.is_empty() {
                    let sha: String = run.sha.chars().take(7).collect();
                    ui.label(
                        RichText::new(sha)
                            .monospace()
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                }
                if ui.link(RichText::new(t.vp_run_open).size(12.0)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&run.url));
                }
            }
        }
        if fetching {
            vyron_panel::spinner::spinner(ui);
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
    painter.text(
        pos2(left, rect.min.y + 10.0),
        Align2::LEFT_TOP,
        short(&job.name, 26),
        FontId::proportional(13.0),
        colors.text,
    );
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
            let runs: Vec<&RunJob> = run
                .map(|r| vyron_understand::runs::runs_of(job, &r.jobs))
                .unwrap_or_default();
            if !runs.is_empty() {
                ui.label(RichText::new(t.vp_runs).size(11.0).color(colors.text_muted));
                for r in runs {
                    let (icon, color, word) = look_of(r.state, t, colors);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon).color(color))
                            .on_hover_text(word);
                        ui.add(egui::Label::new(RichText::new(&r.name).size(12.0)).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !r.url.is_empty()
                                && ui.link(RichText::new(t.vp_log).size(12.0)).clicked()
                            {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(&r.url));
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
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn cards_go_in_columns_without_overlapping() {
        let source = "jobs:\n  a:\n    steps: []\n  b:\n    steps: []\n  c:\n    needs: [a, b]\n    steps: []\n";
        let w = vyron_understand::pipeline::actions(source, PathBuf::from("ci.yml"));
        let p = places(&w);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].min.x, p[1].min.x, "a and b in the first column");
        assert!(p[1].min.y >= p[0].max.y, "one under the other");
        assert!(p[2].min.x > p[0].max.x, "c after them");
        assert_eq!(short("abcdef", 4), "abc…");
        assert_eq!(
            pretty("Build ${{ matrix.name }} on ${{matrix.os}}"),
            "Build ‹matrix.name› on ‹matrix.os›"
        );
        assert_eq!(pretty("${{ broken"), "${{ broken");
        assert_eq!(duration(45), "45s");
        assert_eq!(duration(150), "2m 30s");
        assert_eq!(duration(3900), "1h 05m");
    }

    const CI: &str = "\
name: Shop checks
on: [push, pull_request]
jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Check the style
        run: cargo fmt --check
  test:
    name: Unit tests
    needs: lint
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    steps:
      - run: cargo test --workspace
  release:
    needs: [lint, test]
    if: github.ref == 'refs/heads/main'
    uses: ./.github/workflows/publish.yml
";

    const GITLAB: &str = "\
stages: [build, ship]
compile:
  stage: build
  image: rust:1.90
  script:
    - cargo build --release
deliver:
  stage: ship
  script:
    - ./deliver.sh
";

    /// A project with a workflow of GitHub and a pipeline of GitLab.
    fn shop() -> (Folder, Stage<PipelineState>) {
        let folder = Folder::with(&[(".github/workflows/ci.yml", CI), (".gitlab-ci.yml", GITLAB)]);
        let stage = Stage::open(Fake::on(&folder.0));
        (folder, stage)
    }

    #[test]
    fn the_jobs_are_drawn_and_a_job_leads_to_its_line() {
        let (folder, mut stage) = shop();
        stage.assert_shows(&[
            "2 workflows · 5 jobs",
            "Shop checks",
            "push",
            "pull_request",
        ]);
        // The cards: where each runs, how many times, its steps.
        stage.assert_shows(&["2 steps", "‹matrix.os›  ×3", "1 step"]);
        stage.assert_shows(&["→ ./.github/workflows/publi…"]);
        stage.click("Unit tests");
        stage.assert_shows(&["3 runs (matrix)", "Waits for", "Steps (1)"]);
        // On its card, and at the top of the panel.
        let named = |stage: &Stage<PipelineState>| {
            let texts = stage.texts().into_iter();
            texts.filter(|text| text == "Unit tests").count()
        };
        assert_eq!(named(&stage), 2);
        stage.assert_shows(&["cargo test --workspace"]);
        stage.assert_hides(&["Check the style"]);
        // The job it waits for, in the panel: drawn after the cards.
        let placed = stage.placed();
        let need = placed.iter().rfind(|(text, _)| text == "lint");
        stage.click_at(need.expect("the job it waits for").1.center());
        stage.assert_shows(&["Steps (2)", "Check the style", "cargo fmt --check"]);
        stage.assert_hides(&["3 runs (matrix)"]);
        stage.click("Open in the file");
        let file = folder.0.join(".github").join("workflows").join("ci.yml");
        assert_eq!(stage.host().places, [(file, 3, 0)]);
        assert!(!stage.view().open);
    }

    /// One being written: its name is there, its jobs are not yet.
    #[test]
    fn a_workflow_without_a_job_says_so() {
        let begun = (
            ".github/workflows/begun.yml",
            "name: Begun\non: push\njobs:\n",
        );
        let folder = Folder::with(&[begun, (".github/workflows/ci.yml", CI)]);
        let mut stage = Stage::<PipelineState>::open(Fake::on(&folder.0));
        let said = "Nothing to draw: this file has no job yet.";
        stage.assert_shows(&["Begun", said]);
        stage.click("Shop checks");
        stage.assert_hides(&[said]);
        stage.assert_shows(&["Unit tests"]);
    }

    #[test]
    fn a_pipeline_of_gitlab_shows_its_stages() {
        let (folder, mut stage) = shop();
        stage.click("GitLab CI");
        stage.assert_shows(&["STAGE · BUILD", "STAGE · SHIP", "compile", "rust:1.90"]);
        stage.assert_hides(&["Unit tests"]);
        stage.click("deliver");
        stage.assert_shows(&["./deliver.sh", "Waits for"]);
        stage.click("Open in the file");
        let file = folder.0.join(".gitlab-ci.yml");
        assert_eq!(stage.host().places, [(file, 6, 0)]);
    }

    #[test]
    fn the_last_run_tells_the_job_that_failed() {
        let (_folder, mut stage) = shop();
        let went = |name: &str, state: State, seconds: i64| RunJob {
            name: name.to_owned(),
            state,
            url: String::new(),
            seconds: Some(seconds),
        };
        let run = Run {
            id: 1,
            number: 42,
            state: State::Failure,
            url: "https://github.com/nora/shop/actions/runs/1".into(),
            branch: "main".into(),
            sha: "0123456789abcdef".into(),
            event: "push".into(),
            started: jiff::Timestamp::now().as_second() - 2 * 3600 - 60,
            jobs: vec![
                went("lint", State::Success, 12),
                went("Unit tests (ubuntu-latest)", State::Success, 95),
                went("Unit tests (macos-latest)", State::Failure, 150),
            ],
        };
        // As once read on GitHub.
        let view = stage.view();
        view.github = Some(("nora".into(), "shop".into()));
        let file = view.workflows[0].file.clone();
        view.runs.insert(file, (Last::Found(run), Instant::now()));
        stage.draw();
        let t = vyron_core::i18n::Locale::En.strings();
        let ago = vyron_panel::ago(t, 2 * 3600 + 60);
        stage.assert_shows(&[&format!("Run #42 on main · {ago}"), "failed", "0123456"]);
        // The matrix is as its worst run, and as long as its longest.
        stage.assert_shows(&["12s", "2m 30s"]);
        stage.assert_hides(&["1m 35s"]);
        let texts = stage.texts();
        let count = |icon: &str| texts.iter().filter(|text| *text == icon).count();
        assert_eq!(count(vyron_panel::icons::ERROR), 2, "the run, and one job");
        assert_eq!(count(vyron_panel::icons::PASS_FILLED), 1, "lint");
        stage.click("Unit tests");
        stage.assert_shows(&["Unit tests (ubuntu-latest)", "1m 35s"]);
        stage.assert_shows(&["Unit tests (macos-latest)"]);
    }

    #[test]
    fn the_run_of_a_project_is_not_that_of_the_next_one() {
        // The same file in both, of two repositories.
        let project = || {
            let folder = Folder::with(&[(".github/workflows/ci.yml", CI)]);
            let done = std::process::Command::new("git")
                .current_dir(vyron_core::process::plain(&folder.0))
                .args(["init", "-q"])
                .status();
            assert!(done.unwrap().success());
            folder
        };
        let (first, second) = (project(), project());
        let mut stage = Stage::<PipelineState>::open(Fake::on(&first.0));
        let file = stage.view().workflows[0].file.clone();
        let (job, held) = stage::held(Ok(Some(Run {
            id: 7,
            number: 7,
            state: State::Failure,
            url: String::new(),
            branch: "main".into(),
            sha: String::new(),
            event: "push".into(),
            started: 0,
            jobs: Vec::new(),
        })));
        stage.view().fetch = Some((file, job));
        stage.goes_to(Some(&second.0));
        // Its own can be asked for.
        assert!(stage.view().fetch.is_none());
        held.go();
        stage.draw();
        assert!(stage.view().run().is_none());
        // No folder.
        stage.goes_to(None);
        stage.assert_hides(&["Shop checks", "Unit tests"]);
    }
}
