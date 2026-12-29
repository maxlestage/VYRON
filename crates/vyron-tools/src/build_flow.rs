//! Build Flow: a Rust build drawn on a line of time — each crate, when it
//! waited and when it compiled, what it let start — with its critical path
//! lit up and what could make it shorter (`vyron_understand::build_flow`).

use crate::measured::{self, AWAY, Away, Built, Measured};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, Shape, Stroke, TextEdit, Ui, Widget, pos2, vec2,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::process::Who;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::Ended;
use vyron_panel::tool::Tool;
use vyron_understand::build_flow::{self, Hint, Kind, Report, Unit};
use vyron_understand::observatory::{Event, duration};

/// The height of a line of the chart.
const ROW: f32 = 18.0;

/// The width of the names, left of the chart.
const NAMES: f32 = 190.0;

/// What is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Profile {
    /// `cargo build`.
    #[default]
    Dev,
    /// `cargo build --release`.
    Release,
    /// `cargo test --no-run`.
    Tests,
}

impl Profile {
    /// The command that builds it and writes its report.
    pub fn command(self) -> &'static str {
        match self {
            Profile::Dev => "cargo build --timings",
            Profile::Release => "cargo build --release --timings",
            Profile::Tests => "cargo test --no-run --timings",
        }
    }
}

/// The build going on.
struct Live {
    command: &'static str,
    run: Measured,
    output: VecDeque<String>,
    started: Instant,
    saved: Option<PathBuf>,
    compiled: usize,
}

/// The Build Flow window.
#[derive(Default)]
pub struct BuildFlowState {
    /// Whether it is open.
    pub open: bool,
    /// The report shown.
    pub report: Option<Report>,
    /// What is built.
    pub profile: Profile,
    /// The unit chosen.
    pub selected: Option<usize>,
    /// Only the critical path is shown.
    pub critical_only: bool,
    /// The units that were up to date are shown too.
    pub show_fresh: bool,
    /// The units whose name has this in it.
    pub filter: String,
    /// Why there is no report.
    pub error: Option<String>,
    /// Who ran something else during the build shown, if VYRON did it.
    beside: Vec<Who>,
    root: Option<PathBuf>,
    live: Option<Live>,
    critical: HashSet<usize>,
    /// The builds of the projects left.
    elsewhere: HashMap<PathBuf, Waits>,
    /// The project is built in its container.
    contained: bool,
}

/// A build of a project left.
enum Waits {
    /// It goes on; since when its project is left.
    Live(Live, Instant),
    /// It is over, and the person did not see it yet.
    Over(Over),
}

impl Waits {
    fn away<'a>(&'a self, project: &'a PathBuf) -> Option<Away<'a, Built>> {
        let Waits::Live(live, since) = self else {
            return None;
        };
        Some(Away {
            project,
            command: live.command,
            run: &live.run,
            since: *since,
        })
    }
}

/// How a build ended.
struct Over {
    /// Its report, if it wrote one that can be read.
    report: Option<Report>,
    /// Without a report, whether the one shown until now is still the last.
    stays: bool,
    beside: Vec<Who>,
    error: Option<String>,
}

impl Over {
    /// It did not get to its end.
    fn without(error: String) -> Over {
        Over {
            report: None,
            stays: true,
            beside: Vec::new(),
            error: Some(error),
        }
    }
}

impl BuildFlowState {
    /// Whether a build is running.
    pub fn building(&self) -> bool {
        self.live.is_some()
    }

    fn show(&mut self, report: Report) {
        self.critical = report.critical_path().into_iter().collect();
        if self.selected.is_some_and(|id| report.unit(id).is_none()) {
            self.selected = None;
        }
        self.report = Some(report);
        self.beside.clear();
        self.error = None;
    }
}

impl BuildFlowState {
    /// Opens Build Flow, with the last report of the project.
    fn show_build_flow(&mut self, host: &mut dyn Host) {
        let root = host.root();
        // A build just over is still that of the project it was started in.
        self.build_flow_poll(host);
        let state = &mut *self;
        state.open = true;
        if state.root != root {
            // One still going is not that of the project shown now.
            state.forget(false);
            let kept = root.as_ref().and_then(|root| state.elsewhere.remove(root));
            state.root = root;
            match kept {
                Some(Waits::Live(live, _)) => state.live = Some(live),
                Some(Waits::Over(over)) => {
                    let (stays, error) = (over.stays, over.error.clone());
                    state.take(over);
                    if stays {
                        self.build_flow_latest(host);
                        self.error = error;
                    }
                    return;
                }
                None => {}
            }
        }
        if self.report.is_none() && !self.building() {
            self.build_flow_latest(host);
        }
    }

    /// Reads the last report written for the project.
    pub(crate) fn build_flow_latest(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let state = &mut *self;
        let Some(root) = state.root.clone() else {
            state.error = Some(t.bf_no_folder.to_owned());
            return;
        };
        if !build_flow::is_cargo(&root) {
            state.error = Some(t.bf_not_cargo.to_owned());
            return;
        }
        match build_flow::latest(&root).map(|p| build_flow::load(&p)) {
            Some(Ok(report)) => state.show(report),
            Some(Err(e)) => state.error = Some(fill(t.bf_unreadable, &[&e])),
            None => {
                state.report = None;
                state.error = None;
            }
        }
    }

    /// Builds the project, and measures it.
    pub(crate) fn build_flow_build(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let state = &mut *self;
        if state.building() {
            return;
        }
        let Some(root) = state.root.clone() else {
            state.error = Some(t.bf_no_folder.to_owned());
            return;
        };
        // The build scripts of the project, and its macros, would run.
        if !host.may_run(&root) {
            return;
        }
        if let Some(why) = t.no_shell_in(&root) {
            state.error = Some(why);
            return;
        }
        state.error = None;
        let room = measured::room_of(host, Some(&root));
        let place = host.runs().enter(Who::BuildFlow, &root);
        let command = state.profile.command();
        state.live = Some(Live {
            command,
            run: measured::measure(command, &root, room, &host.repaint(), place),
            output: VecDeque::new(),
            started: Instant::now(),
            saved: None,
            compiled: 0,
        });
    }

    /// Takes what the builds going on said: that of the project, and those of
    /// the projects left.
    fn build_flow_poll(&mut self, host: &mut dyn Host) {
        let ended = self.live.as_mut().and_then(Live::listen);
        if let Some((ended, live)) = ended.and_then(|ended| Some((ended, self.live.take()?))) {
            let root = self.root.clone().unwrap_or_default();
            let over = live.over(ended, &root, host);
            self.take(over);
        }
        self.poll_away(host, AWAY);
    }

    /// Takes what goes on in the projects left, and stops it after `most`.
    fn poll_away(&mut self, host: &mut dyn Host, most: Duration) {
        let t = host.strings();
        for project in self.elsewhere.keys().cloned().collect::<Vec<_>>() {
            let Some(mut waits) = self.elsewhere.remove(&project) else {
                continue;
            };
            if let Some((level, text)) = waits.away(&project).and_then(|a| a.too_long(most, t)) {
                host.say(level, text);
            }
            if let Waits::Live(mut live, since) = waits {
                waits = match live.listen() {
                    Some(ended) => Waits::Over(live.over(ended, &project, host)),
                    None => Waits::Live(live, since),
                };
            }
            self.elsewhere.insert(project, waits);
        }
    }

    /// Shows how a build of the project ended.
    fn take(&mut self, over: Over) {
        match over.report {
            Some(report) => {
                self.show(report);
                self.beside = over.beside;
            }
            None if !over.stays => {
                self.report = None;
                self.critical.clear();
                self.selected = None;
            }
            None => {}
        }
        if over.error.is_some() {
            self.error = over.error;
        }
    }
}

impl Live {
    /// Takes what it said; how it ended, if it did.
    fn listen(&mut self) -> Option<Ended<Built>> {
        let ended = self.run.poll();
        for event in self.run.items().into_iter().flatten() {
            match event {
                Event::Output(line) => {
                    if let Some(path) = build_flow::saved_to(&line) {
                        self.saved = Some(path);
                    }
                    let trimmed = line.trim_start();
                    if trimmed.starts_with("Compiling ") {
                        self.compiled += 1;
                    }
                    if self.output.len() == 200 {
                        self.output.pop_front();
                    }
                    self.output.push_back(line);
                }
                Event::Sample(_) => {}
            }
        }
        ended
    }

    /// It ended: its report is read, or why there is none.
    fn over(self, ended: Ended<Built>, root: &std::path::Path, host: &mut dyn Host) -> Over {
        let t = host.strings();
        let ((summary, beside), brought) = match ended {
            Ended::Done((Ok(done), brought)) => (done, brought),
            Ended::Done((Err(e), _)) => {
                return Over::without(fill(t.bf_failed_start, &[&t.plain(&e)]));
            }
            Ended::Lost => {
                let lost = fill(t.task_lost, &[&t.bf_title]);
                // Its window may be closed.
                host.run_over(root, Some((Level::Error, lost.clone())));
                return Over::without(lost);
            }
        };
        host.run_over(root, measured::said(self.command, &summary, t));
        if summary.stopped {
            return Over::without(t.bf_stopped.to_owned());
        }
        // One that failed may have written none: the last on the disk is then
        // that of an older build.
        let latest = || summary.ok().then(|| build_flow::latest(root)).flatten();
        let path = self.saved.or_else(latest);
        let read = || build_flow::load(&path?).ok();
        match brought.or_else(read) {
            Some(report) => Over {
                report: Some(report),
                stays: false,
                beside,
                error: (!summary.ok()).then(|| t.bf_build_failed.to_owned()),
            },
            _ => {
                let mut lines = self.output.iter().rev();
                let last = lines.find(|l| l.trim_start().starts_with("error"));
                let last = last.cloned().unwrap_or_default();
                // The one shown until now is not that of this build either.
                Over {
                    stays: false,
                    ..Over::without(fill(t.bf_no_report, &[&last]))
                }
            }
        }
    }
}

impl BuildFlowState {
    /// Lets go of the project: its build is stopped unless it `goes_on`, its
    /// report is no longer shown.
    fn forget(&mut self, goes_on: bool) {
        // Let go of, it stops.
        let live = self.live.take().filter(|_| goes_on);
        if let (Some(live), Some(root)) = (live, self.root.take()) {
            self.elsewhere
                .insert(root, Waits::Live(live, Instant::now()));
        }
        self.report = None;
        self.beside.clear();
        self.critical.clear();
        self.selected = None;
        self.filter.clear();
        self.error = None;
    }
}

impl Tool for BuildFlowState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_build_flow(host);
    }

    fn at_work(&self, t: &'static Strings) -> Option<String> {
        self.building().then(|| t.bf_title.to_owned())
    }

    fn away(&self, left: &std::path::Path) -> Option<String> {
        match self.elsewhere.get(left)? {
            Waits::Live(live, _) => Some(live.command.to_owned()),
            Waits::Over(_) => None,
        }
    }

    fn leave(&mut self, host: &mut dyn Host, left: &std::path::Path) {
        self.forget(host.goes_on(left));
    }

    fn close(&mut self) {
        *self = Self {
            elsewhere: std::mem::take(&mut self.elsewhere),
            ..Self::default()
        };
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.build_flow_poll(host);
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

/// The color of a unit.
fn color(unit: &Unit, colors: &Palette) -> Color32 {
    match unit.kind {
        Kind::Lib => colors.accent,
        Kind::BuildScript | Kind::RunBuildScript => colors.warning,
        Kind::Bin => colors.success,
    }
}

/// Shows the window.
fn window(
    me: &mut BuildFlowState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    me.contained = measured::room_of(host, me.root.as_deref()).is_some();
    if me.building() {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    let state = &mut *me;
    let subtitle = match (&state.live, &state.report) {
        (Some(live), _) => fill(
            t.bf_building,
            &[&live.compiled, &duration(t, live.started.elapsed())],
        ),
        (None, Some(r)) => {
            let mut parts = vec![];
            if !r.profile.is_empty() {
                parts.push(r.profile.clone());
            }
            if !r.rustc.is_empty() {
                parts.push(r.rustc.clone());
            }
            parts.join(" · ")
        }
        _ => String::new(),
    };
    let mut action = None;
    let header = modal::show(
        ctx,
        "vyron-build-flow",
        t,
        colors,
        (vyron_panel::icons::BUILD_FLOW, t.bf_title, &subtitle),
        (1180.0, 740.0),
        None,
        |ui| action = contents(ui, state, t, colors),
    );
    match action {
        Some(Action::Build) => me.build_flow_build(host),
        Some(Action::Stop) => {
            if let Some(live) = &me.live {
                live.run.stop();
            }
        }
        Some(Action::Latest) => me.build_flow_latest(host),
        None => {}
    }
    if header.close {
        me.open = false;
    }
    header.close
}

enum Action {
    Build,
    Stop,
    Latest,
}

fn contents(
    ui: &mut Ui,
    state: &mut BuildFlowState,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let left = state.elsewhere.iter();
    let left = left.filter_map(|(project, waits)| waits.away(project));
    measured::away(ui, left, t, colors);
    let building = state.building();
    ui.horizontal(|ui| {
        for (profile, label) in [
            (Profile::Dev, t.bf_dev),
            (Profile::Release, t.bf_release),
            (Profile::Tests, t.bf_tests),
        ] {
            let r = ui
                .add_enabled(
                    !building,
                    egui::Button::selectable(state.profile == profile, label),
                )
                .on_hover_text(RichText::new(profile.command()).monospace());
            if r.clicked() {
                state.profile = profile;
            }
        }
        ui.add_space(6.0);
        let (icon, label, fill_color) = if building {
            (vyron_panel::icons::STOP, t.bf_stop, colors.error)
        } else {
            (vyron_panel::icons::PLAY, t.bf_build, colors.accent)
        };
        let button = egui::Button::new(
            RichText::new(format!("{icon}  {label}"))
                .size(13.0)
                .color(colors.accent_text),
        )
        .fill(fill_color)
        .corner_radius(8)
        .min_size(vec2(150.0, 26.0));
        if ui
            .add(button)
            .on_hover_text(RichText::new(state.profile.command()).monospace())
            .clicked()
        {
            action = Some(if building {
                Action::Stop
            } else {
                Action::Build
            });
        }
        if ui
            .add_enabled(!building, egui::Button::new(t.bf_latest))
            .clicked()
        {
            action = Some(Action::Latest);
        }
        if state.contained {
            chip(ui, t.cn_chip, colors.success, colors).on_hover_text(t.cn_measured);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            TextEdit::singleline(&mut state.filter)
                .hint_text(t.bf_filter)
                .desired_width(180.0)
                .ui(ui);
            ui.checkbox(&mut state.critical_only, t.bf_critical_only);
            ui.checkbox(&mut state.show_fresh, t.bf_show_fresh);
        });
    });
    if let Some(e) = &state.error {
        ui.add_space(4.0);
        ui.label(RichText::new(e).size(12.0).color(colors.error));
    }
    ui.add_space(6.0);
    if let Some(live) = &state.live {
        progress(ui, live, t, colors);
        return action;
    }
    let Some(report) = state.report.clone() else {
        intro(ui, t, colors);
        return action;
    };
    if let Some(said) = t.ran_beside(&state.beside) {
        ui.label(RichText::new(said).size(12.0).color(colors.warning));
        ui.add_space(4.0);
    }
    tiles(ui, &report, &state.critical, t, colors);
    ui.add_space(8.0);
    let height = ui.available_height();
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            vec2(width * 0.7, height),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_min_width(width * 0.7);
                chart(ui, state, &report, t, colors);
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), height),
            Layout::top_down(Align::Min),
            |ui| side(ui, state, &report, t, colors),
        );
    });
    action
}

/// Before the first build.
fn intro(ui: &mut Ui, t: &Strings, colors: &Palette) {
    ui.add_space(50.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(vyron_panel::icons::BUILD_FLOW)
                .size(42.0)
                .color(mix(colors.surface, colors.accent, 0.6)),
        );
        ui.add_space(8.0);
        ui.set_max_width(600.0);
        ui.label(
            RichText::new(t.bf_intro)
                .size(13.0)
                .color(colors.text_muted),
        );
    });
}

/// While it builds: how far it is, and what it says.
fn progress(ui: &mut Ui, live: &Live, t: &Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        vyron_panel::spinner::spinner(ui);
        ui.label(
            RichText::new(fill(
                t.bf_building,
                &[&live.compiled, &duration(t, live.started.elapsed())],
            ))
            .size(13.0),
        );
    });
    ui.add_space(6.0);
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("bf-output")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &live.output {
                        ui.label(
                            RichText::new(line)
                                .monospace()
                                .size(11.5)
                                .color(colors.text),
                        );
                    }
                });
        });
}

/// A figure and what it is.
fn tile(ui: &mut Ui, width: f32, label: &str, value: String, note: String, colors: &Palette) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).size(11.0).color(colors.text_muted))
                        .truncate(),
                );
                ui.horizontal(|ui| {
                    ui.label(RichText::new(value).size(17.0).strong());
                    if !note.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(note).size(11.0).color(colors.text_muted),
                            )
                            .truncate(),
                        );
                    }
                });
            });
        });
}

fn tiles(ui: &mut Ui, report: &Report, critical: &HashSet<usize>, t: &Strings, colors: &Palette) {
    let secs = |s: f64| duration(t, Duration::from_secs_f64(s.max(0.0)));
    let path_time: f64 = report
        .critical_path()
        .last()
        .and_then(|id| report.unit(*id))
        .map_or(0.0, Unit::end);
    let fresh = report.units.len() - report.compiled();
    let count = 5.0;
    let width = (ui.available_width() - 8.0 * (count - 1.0)) / count;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tile(
            ui,
            width,
            t.bf_total,
            secs(report.total),
            String::new(),
            colors,
        );
        tile(
            ui,
            width,
            t.bf_compiled,
            report.compiled().to_string(),
            fill(t.bf_fresh, &[&fresh]),
            colors,
        );
        tile(
            ui,
            width,
            t.bf_critical,
            fill(t.bf_crates, &[&critical.len()]),
            secs(path_time),
            colors,
        );
        tile(
            ui,
            width,
            t.bf_parallel,
            t.tenths(report.average_concurrency()),
            report
                .jobs
                .map(|j| fill(t.bf_jobs, &[&j]))
                .unwrap_or_default(),
            colors,
        );
        tile(
            ui,
            width,
            t.bf_peak,
            report.peak_concurrency().to_string(),
            String::new(),
            colors,
        );
    });
}

/// The units shown, in the order they started.
fn shown<'a>(state: &BuildFlowState, report: &'a Report) -> Vec<&'a Unit> {
    let filter = vyron_core::folded(state.filter.trim());
    report
        .units
        .iter()
        .filter(|u| !state.critical_only || state.critical.contains(&u.id))
        .filter(|u| state.show_fresh || u.duration > 0.0)
        .filter(|u| filter.is_empty() || vyron_core::folded(&u.label()).contains(&filter))
        .collect()
}

/// Seconds as a short mark of the axis, `step` apart.
fn tick(t: &Strings, s: f64, step: f64) -> String {
    if s >= 60.0 {
        format!("{}:{:02}", (s / 60.0) as u64, (s % 60.0) as u64)
    } else if step < 1.0 {
        format!("{} s", t.tenths(s))
    } else {
        format!("{s:.0} s")
    }
}

/// The step between marks of the axis, for about `n` marks.
fn step(total: f64, n: f64) -> f64 {
    let raw = (total / n).max(0.1);
    let pow = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * pow)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * pow)
}

/// The line of time: a bar per unit, the concurrency under it.
fn chart(ui: &mut Ui, state: &mut BuildFlowState, report: &Report, t: &Strings, colors: &Palette) {
    let units = shown(state, report);
    let total = report.total.max(0.1);
    let full = ui.available_width();
    let plot_w = (full - NAMES - 12.0).max(100.0);
    let x_of = |left: f32, s: f64| left + NAMES + plot_w * (s / total).clamp(0.0, 1.0) as f32;
    // The axis.
    let (axis, _) = ui.allocate_exact_size(vec2(full, 16.0), Sense::hover());
    let step = step(total, 8.0);
    let mut s = 0.0;
    while s <= total + 1e-9 {
        let x = x_of(axis.left(), s);
        ui.painter().text(
            pos2(x, axis.center().y),
            Align2::CENTER_CENTER,
            tick(t, s, step),
            FontId::proportional(10.0),
            colors.text_muted,
        );
        s += step;
    }
    let selected = state.selected;
    let chain: HashSet<usize> = selected
        .map(|id| report.chain_to(id).into_iter().collect())
        .unwrap_or_default();
    let unblocked: HashSet<usize> = selected
        .map(|id| report.unblocks(id).iter().map(|u| u.id).collect())
        .unwrap_or_default();
    let concurrency_h = 56.0;
    let list_h = (ui.available_height() - concurrency_h - 24.0).max(ROW * 4.0);
    let mut clicked = None;
    let mut rows: Vec<(usize, Rect)> = Vec::new();
    ScrollArea::vertical()
        .id_salt("bf-rows")
        .max_height(list_h)
        .auto_shrink([false, false])
        .show_rows(ui, ROW, units.len(), |ui, range| {
            for unit in &units[range] {
                let (row, response) = ui.allocate_exact_size(vec2(full, ROW), Sense::click());
                let painter = ui.painter();
                let critical = state.critical.contains(&unit.id);
                let is_selected = selected == Some(unit.id);
                let related = chain.contains(&unit.id) || unblocked.contains(&unit.id);
                if is_selected {
                    painter.rect_filled(row, 4.0, mix(colors.surface, colors.accent, 0.16));
                } else if response.hovered() {
                    painter.rect_filled(row, 4.0, mix(colors.surface, colors.text, 0.05));
                }
                // Its name.
                let name_color = if critical {
                    colors.text
                } else {
                    colors.text_muted
                };
                let galley =
                    painter.layout_no_wrap(unit.label(), FontId::monospace(11.0), name_color);
                let clip = Rect::from_min_size(row.min, vec2(NAMES - 6.0, ROW));
                painter.with_clip_rect(clip).galley(
                    pos2(row.left() + 4.0, row.center().y - galley.size().y / 2.0),
                    galley,
                    name_color,
                );
                // Its bar.
                let base = color(unit, colors);
                let dim = selected.is_some() && !is_selected && !related;
                let strength = if dim { 0.35 } else { 1.0 };
                let x0 = x_of(row.left(), unit.start);
                let x1 = x_of(row.left(), unit.end()).max(x0 + 2.0);
                let bar =
                    Rect::from_min_max(pos2(x0, row.top() + 3.0), pos2(x1, row.bottom() - 3.0));
                let codegen = mix(colors.surface, base, 0.9 * strength);
                let frontend = mix(colors.surface, base, 0.5 * strength);
                painter.rect_filled(bar, 3.0, codegen);
                if let Some(f) = unit.frontend {
                    let xf = x_of(row.left(), unit.start + f).clamp(x0, x1);
                    let front = Rect::from_min_max(bar.min, pos2(xf, bar.bottom()));
                    painter.rect_filled(
                        front,
                        CornerRadius {
                            nw: 3,
                            sw: 3,
                            ne: 0,
                            se: 0,
                        },
                        frontend,
                    );
                }
                if critical {
                    painter.rect_stroke(
                        bar.expand(1.0),
                        3.0,
                        Stroke::new(1.5, colors.error),
                        egui::StrokeKind::Outside,
                    );
                }
                // Its time, after the bar when there is room.
                if unit.duration >= 0.05 {
                    painter.text(
                        pos2(x1 + 4.0, row.center().y),
                        Align2::LEFT_CENTER,
                        duration(t, Duration::from_secs_f64(unit.duration)),
                        FontId::proportional(10.0),
                        if dim {
                            mix(colors.surface, colors.text_muted, 0.5)
                        } else {
                            colors.text_muted
                        },
                    );
                }
                rows.push((unit.id, bar));
                if response.clicked() {
                    clicked = Some(unit.id);
                }
                response.on_hover_ui(|ui| unit_tip(ui, report, unit, t, colors));
            }
        });
    // What the chosen unit waited for, and what it let start.
    if let Some(id) = selected
        && let Some((_, bar)) = rows.iter().find(|(i, _)| *i == id)
    {
        let painter = ui.painter();
        if let Some(before) = report.released_by(id)
            && let Some((_, from)) = rows.iter().find(|(i, _)| *i == before.id)
        {
            arrow(
                painter,
                from.right_center(),
                bar.left_center(),
                colors.error,
            );
        }
        for next in report.unblocks(id) {
            if let Some((_, to)) = rows.iter().find(|(i, _)| *i == next.id) {
                arrow(painter, bar.right_center(), to.left_center(), colors.accent);
            }
        }
    }
    if let Some(id) = clicked {
        state.selected = (state.selected != Some(id)).then_some(id);
    }
    if units.is_empty() {
        ui.label(RichText::new(t.bf_none_shown).color(colors.text_muted));
    }
    ui.add_space(6.0);
    concurrency(ui, report, full, plot_w, concurrency_h, t, colors);
}

/// A line from a unit to another.
fn arrow(painter: &egui::Painter, from: egui::Pos2, to: egui::Pos2, color: Color32) {
    let mid = (from.x + to.x) / 2.0;
    let points = vec![from, pos2(mid, from.y), pos2(mid, to.y), to];
    painter.add(Shape::line(points, Stroke::new(1.4, color)));
    painter.circle_filled(to, 2.5, color);
}

/// What a unit is, when it ran, what it waited for.
fn unit_tip(ui: &mut Ui, report: &Report, unit: &Unit, t: &Strings, colors: &Palette) {
    let secs = |s: f64| duration(t, Duration::from_secs_f64(s.max(0.0)));
    ui.label(RichText::new(format!("{} {}", unit.label(), unit.version)).strong());
    if unit.duration <= 0.0 {
        ui.label(RichText::new(t.bf_up_to_date).color(colors.text_muted));
        return;
    }
    ui.label(fill(
        t.bf_tip_time,
        &[&secs(unit.start), &secs(unit.end()), &secs(unit.duration)],
    ));
    if let Some(f) = unit.frontend {
        ui.label(
            RichText::new(fill(t.bf_tip_split, &[&secs(f), &secs(unit.duration - f)]))
                .color(colors.text_muted),
        );
    }
    if let Some(before) = report.released_by(unit.id) {
        ui.label(fill(t.bf_tip_waited, &[&before.label()]));
    }
    let queued = report.queued(unit.id);
    if queued >= 0.1 {
        ui.label(RichText::new(fill(t.bf_tip_queued, &[&secs(queued)])).color(colors.warning));
    }
    let n = report.waiting_on(unit.id);
    if n > 0 {
        ui.label(fill(t.bf_tip_blocked, &[&n]));
    }
}

/// How many units were compiling, and ready but waiting, along the build.
fn concurrency(
    ui: &mut Ui,
    report: &Report,
    full: f32,
    plot_w: f32,
    height: f32,
    t: &Strings,
    colors: &Palette,
) {
    let (rect, response) = ui.allocate_exact_size(vec2(full, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.text(
        pos2(rect.left() + 4.0, rect.top() + 8.0),
        Align2::LEFT_CENTER,
        t.bf_concurrency,
        FontId::proportional(10.5),
        colors.text_muted,
    );
    let plot = Rect::from_min_size(pos2(rect.left() + NAMES, rect.top()), vec2(plot_w, height));
    painter.rect_filled(plot, 6.0, colors.background);
    let data = &report.concurrency;
    if data.is_empty() {
        return;
    }
    let total = report.total.max(0.1);
    let top = data
        .iter()
        .map(|c| c.active + c.waiting)
        .max()
        .unwrap_or(1)
        .max(report.jobs.unwrap_or(1))
        .max(1) as f32;
    let x = |s: f64| plot.left() + plot.width() * (s / total).clamp(0.0, 1.0) as f32;
    let y = |n: f32| plot.bottom() - (plot.height() - 6.0) * (n / top);
    // Steps: each value holds until the next one.
    for (i, c) in data.iter().enumerate() {
        let end = data.get(i + 1).map_or(total, |n| n.t);
        let (x0, x1) = (x(c.t), x(end));
        if x1 <= x0 {
            continue;
        }
        let active = Rect::from_min_max(pos2(x0, y(c.active as f32)), pos2(x1, plot.bottom()));
        painter.rect_filled(active, 0.0, mix(colors.background, colors.accent, 0.55));
        if c.waiting > 0 {
            let waiting = Rect::from_min_max(
                pos2(x0, y((c.active + c.waiting) as f32)),
                pos2(x1, active.top()),
            );
            painter.rect_filled(waiting, 0.0, mix(colors.background, colors.warning, 0.6));
        }
    }
    if let Some(jobs) = report.jobs {
        let yj = y(jobs as f32);
        painter.line_segment(
            [pos2(plot.left(), yj), pos2(plot.right(), yj)],
            Stroke::new(1.0, mix(colors.background, colors.text_muted, 0.6)),
        );
    }
    if let Some(at) = response.hover_pos()
        && plot.contains(at)
    {
        let s = ((at.x - plot.left()) / plot.width()) as f64 * total;
        if let Some(c) = data.iter().rev().find(|c| c.t <= s) {
            response.on_hover_text(fill(
                t.bf_concurrency_at,
                &[
                    &duration(t, Duration::from_secs_f64(s)),
                    &c.active,
                    &c.waiting,
                    &c.inactive,
                ],
            ));
        }
    }
}

/// On the right: what to do, the slowest units, the one chosen.
fn side(ui: &mut Ui, state: &mut BuildFlowState, report: &Report, t: &Strings, colors: &Palette) {
    let secs = |s: f64| duration(t, Duration::from_secs_f64(s.max(0.0)));
    ScrollArea::vertical()
        .id_salt("bf-side")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(id) = state.selected
                && let Some(unit) = report.unit(id)
            {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(unit.label()).strong().monospace());
                    chip(ui, &unit.version, color(unit, colors), colors);
                });
                if unit.duration > 0.0 {
                    ui.label(fill(
                        t.bf_tip_time,
                        &[&secs(unit.start), &secs(unit.end()), &secs(unit.duration)],
                    ));
                } else {
                    ui.label(RichText::new(t.bf_up_to_date).color(colors.text_muted));
                }
                let queued = report.queued(id);
                if unit.duration > 0.0 && queued >= 0.1 {
                    ui.label(
                        RichText::new(fill(t.bf_tip_queued, &[&secs(queued)]))
                            .size(11.5)
                            .color(colors.warning),
                    );
                }
                if !unit.features.is_empty() {
                    ui.label(
                        RichText::new(fill(t.bf_features, &[&unit.features.join(", ")]))
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                }
                let chain = report.chain_to(id);
                if chain.len() > 1 {
                    ui.label(
                        RichText::new(fill(t.bf_chain, &[&(chain.len() - 1)]))
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    for step in &chain[..chain.len() - 1] {
                        if let Some(u) = report.unit(*step)
                            && ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(format!("↳ {}", u.label()))
                                            .monospace()
                                            .size(11.0),
                                    )
                                    .sense(Sense::click()),
                                )
                                .clicked()
                        {
                            state.selected = Some(u.id);
                        }
                    }
                }
                ui.separator();
            }
            let hints = report.hints();
            ui.label(RichText::new(t.bf_hints).strong());
            if hints.is_empty() {
                ui.label(
                    RichText::new(if report.compiled() == 0 {
                        t.bf_all_fresh
                    } else {
                        t.bf_no_hint
                    })
                    .size(12.0)
                    .color(colors.text_muted),
                );
            }
            for hint in &hints {
                let text = match hint {
                    Hint::Split {
                        unit,
                        share,
                        waiting,
                    } => fill(
                        t.bf_hint_split,
                        &[
                            &report.unit(*unit).map(Unit::label).unwrap_or_default(),
                            &format!("{:.0}", share * 100.0),
                            waiting,
                        ],
                    ),
                    Hint::Codegen { share } => {
                        fill(t.bf_hint_codegen, &[&format!("{:.0}", share * 100.0)])
                    }
                    Hint::BuildScripts { seconds, count } => {
                        fill(t.bf_hint_scripts, &[count, &secs(*seconds)])
                    }
                    Hint::Idle { used, jobs } => {
                        fill(t.bf_hint_idle, &[&format!("{:.0}", used * 100.0), jobs])
                    }
                };
                Frame::new()
                    .fill(mix(colors.surface, colors.warning, 0.08))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            ui.label(
                                RichText::new(vyron_panel::icons::LIGHTBULB).color(colors.warning),
                            );
                            ui.add(egui::Label::new(RichText::new(text).size(12.0)).wrap());
                        });
                    });
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            ui.label(RichText::new(t.bf_slowest).strong());
            let slowest = report.slowest(8);
            let most = slowest.first().map_or(1.0, |u| u.duration.max(0.001));
            for unit in slowest {
                let critical = state.critical.contains(&unit.id);
                let r = ui
                    .horizontal(|ui| {
                        let (bar, _) = ui.allocate_exact_size(vec2(60.0, 6.0), Sense::hover());
                        ui.painter().rect_filled(bar, 3.0, colors.background);
                        let mut part = bar;
                        part.set_width(bar.width() * (unit.duration / most) as f32);
                        ui.painter().rect_filled(part, 3.0, color(unit, colors));
                        ui.label(
                            RichText::new(secs(unit.duration))
                                .size(11.0)
                                .color(colors.text_muted),
                        );
                        let mut name = RichText::new(unit.label()).monospace().size(11.5);
                        if critical {
                            name = name.color(colors.error);
                        }
                        ui.add(egui::Label::new(name).truncate().sense(Sense::click()))
                    })
                    .inner;
                if r.clicked() {
                    state.selected = Some(unit.id);
                }
            }
            ui.add_space(8.0);
            legend(ui, t, colors);
        });
}

/// What the colors mean.
fn legend(ui: &mut Ui, t: &Strings, colors: &Palette) {
    ui.horizontal_wrapped(|ui| {
        for (c, label) in [
            (colors.accent, t.bf_legend_lib),
            (colors.warning, t.bf_legend_script),
            (colors.success, t.bf_legend_bin),
            (colors.error, t.bf_legend_critical),
        ] {
            ui.label(RichText::new("■").size(11.0).color(c));
            ui.label(RichText::new(label).size(11.0).color(colors.text_muted));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{self, Folder, Stage};
    use vyron_core::paths::real;
    use vyron_core::process::Runs;
    use vyron_filesystem::{By, Changes};
    use vyron_panel::fake::Fake;

    #[test]
    fn marks_the_axis_at_round_times() {
        let t = vyron_core::i18n::Locale::En.strings();
        assert_eq!(step(10.0, 8.0), 2.0);
        assert_eq!(step(100.0, 8.0), 20.0);
        assert_eq!(step(3.0, 8.0), 0.5);
        assert_eq!(tick(t, 4.0, 1.0), "4 s");
        assert_eq!(tick(t, 0.4, 0.2), "0.4 s");
        assert_eq!(tick(t, 125.0, 20.0), "2:05");
    }

    /// The report of a build of six seconds: `app` waited for `render`,
    /// which waited for the metadata of `geometry`; `parser` was built
    /// beside them, `serde` was up to date.
    const REPORT: &str = r#"<html><body><table>
<tr><td>Profile:</td><td>dev</td></tr>
<tr><td>Max concurrency:</td><td>3 (jobs=4 ncpu=4)</td></tr>
<tr><td>rustc:</td><td>rustc 1.97.0</td></tr>
</table>
<script>
DURATION = 6;
const UNIT_DATA = [
  {"i": 0, "name": "app", "version": "0.1.0", "target": " app \"bin\"", "start": 5.0, "duration": 1.0},
  {"i": 1, "name": "geometry", "version": "0.3.1", "features": ["simd"], "start": 0.0, "duration": 2.0, "unblocked_rmeta_units": [3], "rmeta_time": 0.5},
  {"i": 2, "name": "parser", "version": "0.1.0", "start": 0.0, "duration": 1.0, "unblocked_units": [0]},
  {"i": 3, "name": "render", "version": "0.2.0", "start": 0.5, "duration": 4.5, "unblocked_units": [0], "rmeta_time": 1.0},
  {"i": 4, "name": "serde", "version": "1.0.0", "start": 0.0, "duration": 0.0}
];
const CONCURRENCY_DATA = [
  {"t": 0.0, "active": 2, "waiting": 0, "inactive": 2},
  {"t": 0.5, "active": 3, "waiting": 0, "inactive": 1},
  {"t": 5.0, "active": 1, "waiting": 0, "inactive": 0}
];
</script></body></html>"#;

    /// Build Flow on this report. It is read by its path: where Cargo puts
    /// its reports depends on `CARGO_TARGET_DIR`.
    fn on_the_report() -> Stage<BuildFlowState> {
        let folder = Folder::with(&[("cargo-timing.html", REPORT)]);
        let report = build_flow::load(&folder.0.join("cargo-timing.html")).unwrap();
        let mut view = BuildFlowState {
            open: true,
            root: Some(folder.0.clone()),
            ..BuildFlowState::default()
        };
        view.show(report);
        Stage::of(Fake::on(&folder.0), view)
    }

    /// The text drawn right after `label`: the figure of a tile.
    fn after(stage: &Stage<BuildFlowState>, label: &str) -> String {
        let texts = stage.texts();
        let at = texts.iter().position(|t| t == label).expect(label);
        texts[at + 1].clone()
    }

    /// How many times a crate is on screen: in the chart, in the slowest.
    fn times(stage: &Stage<BuildFlowState>, name: &str) -> usize {
        stage.texts().iter().filter(|t| *t == name).count()
    }

    #[test]
    fn a_folder_not_trusted_is_not_built() {
        // Its `build.rs` would run.
        let folder = Folder::with(&[("Cargo.toml", "[package]\nname = \"shop\"\n")]);
        let mut host = Fake::on(&folder.0);
        host.held = vec![folder.0.clone()];
        let mut stage = Stage::<BuildFlowState>::open(host);
        stage.wait(|p| {
            p.view.build_flow_build(&mut p.host);
            true
        });
        assert!(!stage.view().building());
        let said = stage.host().said.pop().map(|(_, text)| text);
        assert_eq!(said.as_deref(), Some(stage.host().strings().trust_first));
    }

    #[test]
    fn a_build_is_not_shown_as_that_of_another_project() {
        let first = Folder::with(&[("Cargo.toml", ""), ("cargo-timing.html", REPORT)]);
        let second = Folder::with(&[("Cargo.toml", "")]);
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&first.0));
        let report = first.0.join("cargo-timing.html");
        let command = format!("echo Timing report saved to {}", report.display());
        let live = |run| Live {
            command: "cargo build --timings",
            run,
            output: VecDeque::new(),
            started: Instant::now(),
            saved: None,
            compiled: 0,
        };
        let go_to = |stage: &mut Stage<BuildFlowState>, folder: &Folder| {
            stage.host().root = Some(folder.0.clone());
            stage.wait(|p| {
                Tool::show(&mut p.view, &mut p.host);
                true
            });
        };
        // Its end is not taken yet when the project changes.
        stage.view().live = Some(live(measure(&command, &first)));
        go_to(&mut stage, &second);
        stage.wait(|p| !p.view.building());
        assert!(stage.view().report.is_none());
        stage.assert_hides(&["dev · rustc 1.97.0", "geometry"]);
        // The other way round, one that would last is stopped at once.
        let long = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        };
        stage.view().live = Some(live(measure(long, &second)));
        go_to(&mut stage, &first);
        assert!(!stage.view().building());
    }

    /// Any command, measured alone as Build Flow does.
    fn measure(command: &str, folder: &Folder) -> Measured {
        let place = Runs::default().enter(Who::BuildFlow, &folder.0);
        measured::measure(command, &folder.0, None, &Default::default(), place)
    }

    /// A build going on, from any command.
    fn building(run: Measured) -> Option<Live> {
        Some(Live {
            command: "cargo build --timings",
            run,
            output: VecDeque::new(),
            started: Instant::now(),
            saved: None,
            compiled: 0,
        })
    }

    /// The files a build wrote are followed even when it failed, or when the
    /// person stopped it, which they need not be told.
    #[test]
    fn what_a_build_wrote_is_told_and_how_it_ended() {
        let folder = Folder::with(&[("Cargo.toml", "")]);
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&folder.0));
        let measure = |command: &str| measure(command, &folder);
        let changed = Changes::anything_in(By::Tool, real(&folder.0));
        stage.view().live = building(measure("exit 3"));
        stage.wait(|p| !p.view.building());
        assert_eq!(stage.host().changes, std::slice::from_ref(&changed));
        let (level, text) = stage.host().said.pop().unwrap();
        let failed = "Failed: cargo build --timings (code 3, ";
        assert!(level == Level::Warn && text.starts_with(failed), "{text}");

        stage.view().live = building(measure(stage::ticking()));
        stage::ticks(&folder.0);
        stage.draw();
        stage.click("Stop");
        stage.wait(|p| !p.view.building());
        assert_eq!(stage.host().changes, [changed.clone(), changed]);
        assert_eq!(stage.host().said, []);
    }

    /// A mistake in `Cargo.toml`: Cargo stops before it writes a report, and
    /// the last one on the disk is that of an older build.
    #[test]
    fn a_build_that_failed_does_not_show_the_report_of_another() {
        let folder = Folder::with(&[
            ("Cargo.toml", ""),
            ("target/cargo-timings/cargo-timing-20261226.html", REPORT),
        ]);
        let kept = folder
            .0
            .join("target/cargo-timings/cargo-timing-20261226.html");
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&folder.0));
        BuildFlowState::show(stage.view(), build_flow::load(&kept).unwrap());
        stage.wait(|_| true);
        stage.assert_shows(&["dev · rustc 1.97.0"]);
        let command = "echo error: invalid table header&& exit 101";
        let run = measure(command, &folder);
        stage.view().live = building(run);
        stage.wait(|p| !p.view.building());
        let said = "error: invalid table header";
        assert!(stage.view().report.is_none());
        let error = stage.view().error.clone().unwrap_or_default();
        assert!(error.contains(said), "{error}");
        stage.assert_hides(&["dev · rustc 1.97.0", "geometry"]);
        // The one a failed build wrote itself is shown, with its failure.
        let command = format!("echo Timing report saved to {}&& exit 101", kept.display());
        let run = measure(&command, &folder);
        stage.view().live = building(run);
        stage.wait(|p| !p.view.building());
        let t = stage.host().strings();
        assert!(stage.view().report.is_some());
        assert_eq!(stage.view().error.as_deref(), Some(t.bf_build_failed));
    }

    #[test]
    fn a_build_measured_beside_something_else_says_so() {
        let folder = Folder::with(&[("Cargo.toml", ""), ("cargo-timing.html", REPORT)]);
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&folder.0));
        let other = stage.host().runs.enter(Who::Agent, &folder.0);
        stage.click("Build and measure");
        stage.wait(|p| !p.view.building());
        assert_eq!(other.beside(), [Who::BuildFlow]);

        let report = folder.0.join("cargo-timing.html");
        let command = format!("echo Timing report saved to {}", report.display());
        let measured = |stage: &mut Stage<BuildFlowState>, runs: &Runs| {
            let place = runs.enter(Who::BuildFlow, &folder.0);
            let run = measured::measure(&command, &folder.0, None, &Default::default(), place);
            stage.view().live = building(run);
            stage.wait(|p| !p.view.building());
        };
        let said = "Something else ran at the same time (Agent)";
        let runs = stage.host().runs.clone();
        measured(&mut stage, &runs);
        stage.assert_shows(&["dev · rustc 1.97.0", said]);
        measured(&mut stage, &Runs::default());
        stage.assert_shows(&["dev · rustc 1.97.0"]);
        stage.assert_hides(&[said]);
    }

    #[test]
    fn a_build_that_was_lost_is_over_and_said() {
        let folder = Folder::with(&[("Cargo.toml", "")]);
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&folder.0));
        let work = |_: &vyron_panel::task::Worker<_>| panic!("a bug in the work");
        let run = Measured::spawn("vyron-test-lost", &Default::default(), work);
        stage.view().live = building(run);
        stage.wait(|p| !p.view.building());
        let shown = stage.view().error.clone().unwrap_or_default();
        let lost = "\u{201c}Build Flow\u{201d} stopped unexpectedly.";
        assert!(shown.starts_with(lost), "{shown}");
        assert_eq!(stage.host().said, [(Level::Error, shown)]);
    }

    #[test]
    fn a_build_shows_its_figures_and_what_would_shorten_it() {
        let stage = on_the_report();
        stage.assert_shows(&["dev · rustc 1.97.0"]);
        assert_eq!(after(&stage, "Total time"), "6.0 s");
        assert_eq!(after(&stage, "Compiled"), "4");
        assert_eq!(after(&stage, "Critical path"), "3 crates");
        assert_eq!(after(&stage, "Average parallelism"), "1.4");
        assert_eq!(after(&stage, "Most at once"), "3");
        stage.assert_shows(&[
            "1 up to date",
            "of 4 jobs",
            "render takes 75 % of the build, on the critical path (units depending on it: 1)",
            "geometry takes 33 % of the build, on the critical path (units depending on it: 2)",
            "Code generation is 83 % of the critical path",
        ]);
        // The slowest first.
        let texts = stage.texts();
        let slowest = texts.iter().position(|t| t == "The slowest").unwrap();
        assert_eq!(
            texts[slowest + 1..slowest + 9],
            [
                "4.5 s",
                "render",
                "2.0 s",
                "geometry",
                "1.0 s",
                "parser",
                "1.0 s",
                "app (app \"bin\")"
            ]
        );
    }

    #[test]
    fn a_crate_clicked_says_what_it_waited_for_and_the_filters_choose_the_crates() {
        let mut stage = on_the_report();
        // The window has a font for `↳` (Hack), the stage has none.
        stage
            .ctx()
            .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        stage.assert_hides(&["From 500 ms", "↳"]);
        stage.click("render");
        stage.assert_shows(&[
            "0.2.0",
            "From 500 ms to 5.0 s · 4.5 s",
            "The chain that leads to it (1):",
        ]);
        // Up the chain.
        stage.click("↳ geometry");
        stage.assert_shows(&["0.3.1", "From 0 ms to 2.0 s · 2.0 s", "Features: simd"]);
        stage.assert_hides(&["↳"]);

        assert_eq!(times(&stage, "parser"), 2);
        stage.click("Critical path only");
        assert_eq!(times(&stage, "parser"), 1, "it leaves the chart");
        assert_eq!(times(&stage, "render"), 2);
        stage.click("Critical path only");
        stage.assert_hides(&["serde"]);
        stage.click("Up-to-date units");
        assert_eq!(times(&stage, "serde"), 1);
        stage.write("Filter crates", "PARS");
        assert_eq!(times(&stage, "parser"), 2);
        assert_eq!(times(&stage, "render"), 1);
        stage.assert_hides(&["serde", "No crate matches."]);
        stage.write("PARS", "tokio");
        assert_eq!(times(&stage, "parser"), 1);
        stage.assert_shows(&["No crate matches."]);
    }

    #[test]
    fn a_folder_that_cargo_does_not_build_is_said_so_until_it_has_a_manifest() {
        let folder = Folder::with(&[("notes.txt", "")]);
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&folder.0));
        stage.assert_shows(&["this folder has no Cargo.toml"]);
        std::fs::write(folder.0.join("Cargo.toml"), "[workspace]\n").unwrap();
        stage.click("Last report");
        stage.assert_hides(&["this folder has no Cargo.toml"]);
    }

    #[test]
    fn closing_gives_the_keyboard_back_to_the_editor() {
        let mut stage = Stage::<BuildFlowState>::open(Fake::default());
        stage.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(!stage.view().is_open());
        assert!(stage.closed(), "the window is told");
    }

    #[test]
    fn a_build_ends_with_the_project_it_was_started_in() {
        let first = Folder::with(&[("Cargo.toml", ""), ("cargo-timing.html", REPORT)]);
        let second = Folder::with(&[("Cargo.toml", "")]);
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&first.0));
        let report = build_flow::load(&first.0.join("cargo-timing.html")).unwrap();
        BuildFlowState::show(stage.view(), report);
        stage.view().filter = "geom".to_owned();
        stage.view().live = Some(Live {
            command: "cargo build --timings",
            run: measure(stage::ticking(), &first),
            output: VecDeque::new(),
            started: Instant::now(),
            saved: None,
            compiled: 0,
        });
        stage::ticks(&first.0);
        // Its window is closed: nobody opens it again to stop it.
        stage.view().open = false;
        stage.view().error = Some("the build of the first".to_owned());
        let named = stage.view().at_work(&vyron_core::i18n::EN);
        assert_eq!(named.as_deref(), Some("Build Flow"));
        stage.goes_to(Some(&second.0));
        assert!(!stage.view().building());
        stage::ticks_no_more(&first.0);
        assert!(stage.view().report.is_none() && stage.view().error.is_none());
        assert_eq!(stage.view().filter, "");
        // No folder: what is left of it is not there either.
        stage.view().open = true;
        stage.goes_to(None);
        stage.assert_shows(&["Open the folder"]);
        stage.assert_hides(&["geometry"]);
    }

    #[test]
    fn a_build_goes_on_during_a_visit_and_its_report_waits() {
        let first = Folder::with(&[("Cargo.toml", ""), ("cargo-timing.html", REPORT)]);
        let second = Folder::with(&[("Cargo.toml", "")]);
        let mut stage = Stage::<BuildFlowState>::open(Fake::on(&first.0));
        stage.host().goes_on = true;
        stage.view().live = building(measure(stage::ticking(), &first));
        stage::ticks(&first.0);
        stage.goes_to(Some(&second.0));
        assert!(!stage.view().building());
        stage::ticks_again(&first.0);
        stage.draw();
        let name = vyron_core::paths::name_of(&first.0);
        stage.assert_shows(&[&format!("{name}: Goes on: cargo build --timings")]);
        stage.goes_to(Some(&first.0));
        assert!(stage.view().building());
        stage.click("Stop");
        stage.wait(|p| !p.view.building());

        // It ends while the person is away: it is said, and waits for them.
        let report = first.0.join("cargo-timing.html");
        let command = format!(
            "echo Timing report saved to {}&& exit 101",
            report.display()
        );
        stage.view().live = building(measure(&command, &first));
        stage.view().leave(
            &mut Fake {
                goes_on: true,
                ..Fake::on(&first.0)
            },
            &first.0,
        );
        stage.host().root = Some(second.0.clone());
        stage.wait(|p| {
            Tool::show(&mut p.view, &mut p.host);
            p.view.away(&first.0).is_none()
        });
        assert!(stage.view().report.is_none());
        stage.assert_hides(&["geometry"]);
        let said = stage.host().said.pop().map(|(_, text)| text);
        let failed = format!("{name}: Failed: cargo build --timings (code 101, ");
        assert!(said.is_some_and(|said| said.starts_with(&failed)));
        stage.goes_to(Some(&first.0));
        let t = stage.host().strings();
        stage.assert_shows(&["dev · rustc 1.97.0", t.bf_build_failed]);
    }
}
