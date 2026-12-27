//! Project health: what Code Radar, Hotspots, Knowledge Map, the
//! Dependency Guardian and Test Radar found, in the order to deal with it
//! (`vyron_understand::health`), in a window and on the welcome screen.

use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use jiff::civil::Date;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::command::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::projects::Known;
use vyron_panel::task::{self, Task};
use vyron_panel::unread::{self, Unread};
use vyron_tools::guardian::LAST_CHECKS;
use vyron_tools::work_journal::day_name;
use vyron_understand::health::{Health, Item, Kind, MOST, Step, Tool};
use vyron_understand::health_days::{self, Day, Days, Trend, Worse};
use vyron_understand::last_check::LastCheck;
use vyron_understand::test_radar::History;

/// The folder of VYRON that keeps the days of each project.
const DAYS_KEPT: &str = "health";
/// How long after a project is opened its health of the day is read, when
/// the welcome screen did not show it, in seconds.
const QUIET_AFTER: f64 = 30.0;
/// How often a new day is looked for, in seconds.
const LOOK_EVERY: f64 = 60.0;

/// The health of the project, and its reading.
#[derive(Default)]
pub struct HealthState {
    /// Whether its window is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub data: Option<Health>,
    /// Its last days, and what gets worse.
    pub trend: Trend,
    /// What the last reading of the project left out.
    pub(crate) unread: Unread,
    job: Option<Task<(Health, Trend)>>,
    /// The project it reads.
    project: Option<Known>,
    /// Notes that the news of the day was told.
    telling: Option<Task<()>>,
    /// The project and the day of the last reading.
    read_on: Option<(PathBuf, Date)>,
    /// The project looked at, and when to look at it next.
    look: Option<(PathBuf, f64)>,
}

impl HealthState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// Whether something is still being read or noted.
    pub(crate) fn is_busy(&self) -> bool {
        self.reading() || self.telling.is_some()
    }
}

impl Workbench {
    /// Opens the health of the project, read if it was not yet.
    pub(crate) fn show_health(&mut self) {
        self.understand.health.open = true;
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.understand.health.root
            || (self.understand.health.data.is_none() && !self.understand.health.reading())
        {
            self.read_health();
        }
    }

    /// Another folder, or none, is opened: the reading going on stops, so
    /// that nothing is told of a project left. It is read again with it.
    pub(crate) fn leave_health(&mut self) {
        let h = &mut self.understand.health;
        if h.job.take().is_some() {
            // Nothing reads it any more: back in it, it is read anew.
            h.read_on = None;
            h.root = None;
        }
    }

    /// Reads the project again, aside.
    pub(crate) fn read_health(&mut self) {
        if let Some(root) = self.open_root() {
            self.identity_now(&root);
        }
        self.read_health_kept();
    }

    /// The same, for the project known there.
    pub(crate) fn read_health_kept(&mut self) {
        // The reading before is told to stop.
        self.understand.health.job = None;
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.understand.health.root {
            self.understand.health.data = None;
            self.understand.health.trend = Trend::default();
        }
        self.understand.health.root = root.clone();
        let Some(root) = root else {
            return;
        };
        let today = health_days::today();
        self.understand.health.read_on = Some((root.clone(), today));
        let exclude = self.explorer.exclude.clone();
        let guardian = &self.understand.guardian;
        let findings = guardian
            .findings
            .clone()
            .filter(|_| guardian.root.as_ref() == Some(&root));
        let state = self.paths.as_ref().map(|p| p.state.clone());
        let project = self.identity_of(&root);
        self.understand.health.project = Some(project.clone());
        self.understand.health.unread = self.unread();
        // Read without Git, the score of a folder not trusted is not its own;
        // nor is that of a part of the files.
        let whole = !self.app.restricted && self.understand.health.unread.is_whole();
        self.understand.health.job = Some(Task::spawn("vyron-health", &self.repaint, move |w| {
            let kept = state.zip(project.wait());
            let kept = kept.as_ref().map(|(state, project)| {
                let dir = |name| state.with_file_name(name);
                (
                    History::of_project(&dir("test-radar"), project),
                    LastCheck::of_project(&dir(LAST_CHECKS), project),
                    Days::of_project(&dir(DAYS_KEPT), project),
                )
            });
            let (history, last, days) = match kept {
                Some((history, last, days)) => (Some(history), Some(last), Some(days)),
                None => (None, None, None),
            };
            let runs = history.and_then(|h| h.read().ok()).unwrap_or_default();
            let health = vyron_understand::health::scan(
                &root,
                &exclude,
                findings,
                last.as_ref(),
                runs,
                w.stop_flag(),
            );
            let before = days.as_ref().map(Days::read).unwrap_or(Ok(Vec::new()));
            let before = before.unwrap_or_else(|e| {
                tracing::warn!("could not read the days of the health: {e}");
                Vec::new()
            });
            let trend = health_days::trend(&before, today, whole.then_some(&health));
            // Stopped, it read only a part.
            if whole
                && !w.stopped()
                && let (Some(days), Some(day)) = (&days, trend.untold())
                && let Err(e) = days.keep(&day)
            {
                tracing::warn!("could not keep the health of the day: {e}");
            }
            (health, trend)
        }));
    }

    /// Reads the health of the day once, aside, when nothing showed it:
    /// a project opened on its files, or left open the day before.
    pub(crate) fn health_tick(&mut self, focused: bool) {
        let Some(tree) = &self.explorer.tree else {
            return;
        };
        let root = tree.root();
        let h = &mut self.understand.health;
        match &h.look {
            Some((looked, at)) if looked == root => {
                if self.now < *at {
                    return;
                }
            }
            _ => {
                h.look = Some((root.to_path_buf(), self.now + QUIET_AFTER));
                return;
            }
        }
        h.look = Some((root.to_path_buf(), self.now + LOOK_EVERY));
        if !focused
            || h.reading()
            || tree.is_loading()
            || self.app.restricted
            || self.paths.is_none()
        {
            return;
        }
        let today = health_days::today();
        let read = |(r, day): &(PathBuf, Date)| r == root && *day == today;
        if !h.read_on.as_ref().is_some_and(read) {
            self.read_health();
        }
    }

    /// Takes what the reading found.
    pub(crate) fn health_poll(&mut self) {
        if let Some(telling) = &mut self.understand.health.telling
            && telling.poll().is_some()
        {
            self.understand.health.telling = None;
        }
        let mut job = self.understand.health.job.take();
        let data = task::take(&mut job, self, |t| t.ph_title);
        self.understand.health.job = job;
        let Some((health, trend)) = data else {
            return;
        };
        let t = self.strings();
        let said = match trend.news.as_slice() {
            [] => None,
            [file] => Some(fill(t.ph_worse_said_one, &[file])),
            files => Some(fill(t.ph_worse_said, &[&files.len()])),
        };
        // From here the news is told: it is noted, not to be told again.
        if said.is_some()
            && let (Some(paths), Some(project)) = (&self.paths, &self.understand.health.project)
            && let Some(day) = trend.days.last().cloned()
        {
            let dir = paths.state.with_file_name(DAYS_KEPT);
            let project = project.clone();
            self.understand.health.telling =
                Some(Task::spawn("vyron-health-told", &self.repaint, move |_| {
                    let days = project.wait().map(|p| Days::of_project(&dir, &p));
                    if let Some(Err(e)) = days.map(|days| days.keep(&day)) {
                        tracing::warn!("could not keep the health of the day: {e}");
                    }
                }));
        }
        self.understand.health.data = Some(health);
        self.understand.health.trend = trend;
        // The window says it itself.
        if let Some(said) = said
            && !self.understand.health.open
        {
            self.say(Level::Warn, said);
        }
    }
}

/// The command of the tool that shows a step whole, and its name.
fn tool(tool: Tool, t: &'static Strings) -> (CommandId, &'static str) {
    match tool {
        Tool::CodeRadar => (CommandId::ShowRadar, t.rd_title),
        Tool::Guardian => (CommandId::ShowDependencies, t.dg_title),
        Tool::TestRadar => (CommandId::ShowTestRadar, t.tr_title),
        Tool::Knowledge => (CommandId::ShowKnowledgeMap, t.km_title),
        Tool::Hotspots => (CommandId::ShowHotspots, t.hs_title),
    }
}

/// The title of a step about `count` things, and what to do.
pub(crate) fn words(kind: Kind, count: usize, t: &'static Strings) -> (String, &'static str) {
    let n = count.to_string();
    let (title, advice) = match kind {
        Kind::Secrets => (t.ph_secrets, t.ph_secrets_do),
        Kind::Vulnerable => (t.ph_vulnerable, t.ph_vulnerable_do),
        Kind::Failing => (t.ph_failing, t.ph_failing_do),
        Kind::Lost => (t.ph_lost, t.ph_lost_do),
        Kind::Flaky => (t.ph_flaky, t.ph_flaky_do),
        Kind::MaybeSecrets => (t.ph_maybe, t.ph_maybe_do),
        Kind::Islands => (t.ph_islands, t.ph_islands_do),
        Kind::Hot => (t.ph_hot, t.ph_hot_do),
        Kind::Behind => (t.ph_behind, t.ph_behind_do),
        Kind::Unchecked => (t.ph_unchecked, t.ph_unchecked_do),
        Kind::Untested => (t.ph_untested, t.ph_untested_do),
    };
    (fill(title, &[&n]), advice)
}

/// What is known of an item, in a sentence.
fn detail(kind: Kind, item: &Item, t: &Strings) -> String {
    let v = |i: usize| item.values.get(i).map_or("", String::as_str);
    match kind {
        Kind::Secrets | Kind::MaybeSecrets | Kind::Failing => v(0).to_owned(),
        Kind::Vulnerable if !v(1).is_empty() => fill(t.ph_vulnerable_fix, &[&v(0), &v(1)]),
        Kind::Vulnerable => v(0).to_owned(),
        Kind::Lost => fill(t.ph_lost_item, &[&v(0), &v(1)]),
        Kind::Flaky => fill(t.ph_flaky_item, &[&v(0), &v(1)]),
        Kind::Islands => fill(t.ph_islands_item, &[&v(0)]),
        Kind::Hot => fill(t.ph_hot_item, &[&v(0), &v(1)]),
        Kind::Behind | Kind::Unchecked | Kind::Untested => String::new(),
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    open: Option<(PathBuf, usize)>,
    command: Option<CommandId>,
}

/// One step: its title, what to do, its first items, its tool.
fn step_card(
    ui: &mut Ui,
    step: &Step,
    first: bool,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let colour = vyron_tools::severity_colour(step.kind.severity(), colors);
    let (title, advice) = words(step.kind, step.count, t);
    Frame::new()
        .fill(mix(colors.surface, colour, if first { 0.10 } else { 0.04 }))
        .stroke(Stroke::new(
            if first { 1.5 } else { 1.0 },
            mix(colors.border, colour, if first { 0.7 } else { 0.3 }),
        ))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::icons::DOT).color(colour));
                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(if first { 15.0 } else { 13.0 }),
                );
            });
            ui.label(RichText::new(advice).size(12.0).color(colors.text_muted));
            for item in &step.items {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let label = RichText::new(&item.label).monospace().size(12.0);
                    match &item.file {
                        Some(file) => {
                            if ui.link(label).clicked() {
                                asked.open = Some((file.clone(), item.line));
                            }
                        }
                        None => {
                            ui.label(label);
                        }
                    }
                    let more = detail(step.kind, item, t);
                    if !more.is_empty() {
                        ui.label(RichText::new(more).size(12.0).color(colors.text_muted));
                    }
                });
            }
            if step.count > step.items.len() && !step.items.is_empty() {
                ui.label(
                    RichText::new(fill(t.ph_more, &[&(step.count - step.items.len())]))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            }
            let (command, name) = tool(step.kind.tool(), t);
            if ui
                .button(format!(
                    "{}  {}",
                    crate::icons::ARROW_RIGHT,
                    fill(t.ph_open_tool, &[&name])
                ))
                .clicked()
            {
                asked.command = Some(command);
            }
        });
}

/// How the score changed since a day before: `−12 since Mon 2026-11-23`.
fn since(trend: &Trend, t: &'static Strings) -> Option<String> {
    let (day, change) = trend.since?;
    let change = crate::health_curve::signed(change);
    Some(fill(t.ph_since, &[&change, &day_name(t, day)]))
}

/// The curve of the last days, or when it will begin.
fn curve(ui: &mut Ui, days: &[Day], t: &'static Strings, colors: &Palette) {
    if days.len() < 2 {
        ui.label(
            RichText::new(t.ph_curve_begins)
                .size(12.0)
                .color(colors.text_muted),
        );
        return;
    }
    ui.label(
        RichText::new(t.ph_curve)
            .size(12.0)
            .strong()
            .color(colors.text_muted),
    );
    crate::health_curve::show(ui, days, t, colors, |kind, count| words(kind, count, t).0);
}

/// What changed in a hot spot that gets worse: only what is worse.
fn signs(w: &Worse, t: &'static Strings) -> String {
    let mut out = Vec::new();
    for (is, words, before, now) in [
        (
            w.busier(),
            t.ph_worse_commits,
            w.before.commits,
            w.now.commits,
        ),
        (w.bigger(), t.ph_worse_lines, w.before.lines, w.now.lines),
        (
            w.lonelier(),
            t.ph_worse_authors,
            w.before.authors,
            w.now.authors,
        ),
    ] {
        if is {
            out.push(fill(words, &[&before, &now]));
        }
    }
    out.join(" · ")
}

/// The hot spots that get worse.
fn worse_card(
    ui: &mut Ui,
    trend: &Trend,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let Some(day) = trend.worse_since.filter(|_| !trend.worse.is_empty()) else {
        return;
    };
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.06))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.warning, 0.5)))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::icons::WARNING).color(colors.warning));
                ui.label(
                    RichText::new(fill(t.ph_worse, &[&trend.worse.len()]))
                        .strong()
                        .size(13.0),
                );
            });
            ui.label(
                RichText::new(fill(t.ph_worse_do, &[&day_name(t, day)]))
                    .size(12.0)
                    .color(colors.text_muted),
            );
            for w in trend.worse.iter().take(MOST) {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let label = RichText::new(&w.now.file).monospace().size(12.0);
                    if ui.link(label).clicked() {
                        asked.open = Some((Path::new(&w.now.file).to_path_buf(), 0));
                    }
                    ui.label(
                        RichText::new(signs(w, t))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                });
            }
            let more = trend.worse.len().saturating_sub(MOST);
            if more > 0 {
                ui.label(
                    RichText::new(fill(t.ph_more, &[&more]))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            }
        });
    ui.add_space(8.0);
}

/// The grade, the score and what was read.
fn summary(ui: &mut Ui, h: &Health, trend: &Trend, t: &'static Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        let grade = h.grade();
        ui.label(
            RichText::new(grade.to_string())
                .size(34.0)
                .strong()
                .color(vyron_tools::grade_colour(grade, colors)),
        );
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(fill(t.ph_score, &[&h.score]))
                        .strong()
                        .size(14.0),
                );
                if let Some(since) = since(trend, t) {
                    ui.label(RichText::new(since).size(12.0).color(colors.text_muted));
                }
            });
            let mut facts = fill(t.ph_facts, &[&h.files, &h.dependencies, &h.runs]);
            if !h.in_git {
                facts = format!("{facts} · {}", t.ph_not_git);
            }
            ui.label(RichText::new(facts).size(12.0).color(colors.text_muted));
        });
    });
}

/// The window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.understand.health.open {
        return;
    }
    let mut asked = Asked::default();
    let name = wb
        .understand
        .health
        .root
        .as_ref()
        .and_then(|r| r.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let reading = wb.understand.health.reading();
    let has_root = wb.understand.health.root.is_some();
    // The tests keep no file, and a folder not trusted has no day yet.
    let restricted = wb.is_restricted();
    let whole = wb.understand.health.unread.is_whole();
    let keeps_days =
        wb.paths.is_some() && (!restricted && whole || !wb.understand.health.trend.days.is_empty());
    wb.say_unread(ctx, &wb.understand.health.unread);
    let data = wb.understand.health.data.as_ref();
    let trend = &wb.understand.health.trend;
    let header = modal::show(
        ctx,
        "vyron-project-health",
        t,
        colors,
        (crate::icons::PULSE, t.ph_title, &name),
        (900.0, 740.0),
        has_root.then_some(t.ph_refresh),
        |ui| {
            ui.label(
                RichText::new(t.ph_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(8.0);
            if !has_root {
                ui.label(t.ph_no_project);
                return;
            }
            if reading {
                ui.horizontal(|ui| {
                    // Still: the end of the reading repaints, nothing turns meanwhile.
                    ui.label(RichText::new(crate::icons::LOADING).color(colors.text_muted));
                    ui.label(RichText::new(t.ph_reading).color(colors.text_muted));
                });
            }
            let Some(h) = data else {
                return;
            };
            summary(ui, h, trend, t, colors);
            if restricted {
                ui.label(
                    RichText::new(t.ph_restricted)
                        .size(12.0)
                        .color(colors.warning),
                );
            }
            ui.add_space(8.0);
            ScrollArea::vertical()
                .id_salt("vyron-health-steps")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if keeps_days {
                        curve(ui, &trend.days, t, colors);
                        ui.add_space(8.0);
                    }
                    worse_card(ui, trend, t, colors, &mut asked);
                    if !whole {
                        // Who wrote what is in the past versions of all files.
                        let text = format!("{} · {}", t.km_title, t.oa_needs_all);
                        ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
                        ui.add_space(4.0);
                    }
                    if h.steps.is_empty() {
                        // Not of a part of the project: its line is above.
                        if whole {
                            ui.label(RichText::new(t.ph_all_good).color(colors.success));
                        }
                        return;
                    }
                    ui.label(RichText::new(t.ph_first).strong().color(colors.accent));
                    step_card(ui, &h.steps[0], true, t, colors, &mut asked);
                    if h.steps.len() > 1 {
                        ui.add_space(10.0);
                        ui.label(RichText::new(t.ph_then).strong().color(colors.text_muted));
                        for s in &h.steps[1..] {
                            step_card(ui, s, false, t, colors, &mut asked);
                            ui.add_space(4.0);
                        }
                    }
                });
        },
    );
    if header.refresh {
        wb.read_health();
    }
    if let Some((file, line)) = asked.open {
        if let Some(root) = wb.understand.health.root.clone() {
            wb.understand.health.open = false;
            wb.open_at(root.join(file), line, 0);
        }
    } else if let Some(command) = asked.command {
        wb.understand.health.open = false;
        wb.queue.push(command);
    } else if header.close {
        wb.understand.health.open = false;
        wb.focus_editor = true;
    }
}

/// The step to do first, of the project read; none while it is. Its room is
/// kept from the start: what is under the card does not move when it comes.
fn what_comes_first(
    ui: &mut Ui,
    read: Option<&Health>,
    whole: bool,
    t: &'static Strings,
    colors: &Palette,
) {
    let line = ui.fonts_mut(|f| f.row_height(&egui::FontId::proportional(12.0)));
    let room = ui.spacing().interact_size.y + ui.spacing().item_spacing.y + line;
    ui.scope(|ui| {
        ui.set_min_height(room.ceil());
        let Some(h) = read else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(crate::icons::LOADING)
                        .size(12.0)
                        .color(colors.text_muted),
                );
                ui.label(
                    RichText::new(t.ph_reading)
                        .size(12.0)
                        .color(colors.text_muted),
                );
            });
            return;
        };
        let Some(step) = h.steps.first() else {
            if whole {
                ui.label(
                    RichText::new(t.ph_all_good)
                        .size(12.0)
                        .color(colors.success),
                );
            }
            return;
        };
        let (title, advice) = words(step.kind, step.count, t);
        let colour = vyron_tools::severity_colour(step.kind.severity(), colors);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t.ph_first)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.label(RichText::new(title).size(13.0).strong().color(colour));
        });
        ui.label(RichText::new(advice).size(12.0).color(colors.text_muted));
    });
}

/// The card of the welcome screen: the grade and what to do first. The
/// project is read the first time the card shows.
pub fn welcome_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(root) = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
        return;
    };
    let loading = wb.explorer.tree.as_ref().is_some_and(|t| t.is_loading());
    if !loading
        && !wb.understand.health.reading()
        && wb.understand.health.root.as_ref() != Some(&root)
    {
        wb.read_health();
    }
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut open = false;
    Frame::new()
        .fill(mix(colors.surface, colors.accent, 0.04))
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(10)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // In a narrow window, the grade and the button go under the name.
            let narrow = ui.available_width() < 300.0;
            let layout = if narrow {
                egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(row, layout, |ui| {
                ui.label(RichText::new(crate::icons::PULSE).color(colors.accent));
                let title = egui::Label::new(RichText::new(fill(t.ph_welcome, &[&name])).strong());
                if narrow {
                    ui.add(title);
                } else {
                    // A long name leaves their room to the grade and the button.
                    ui.scope(|ui| {
                        ui.set_max_width(ui.available_width() - 190.0);
                        ui.add(title.truncate());
                    });
                }
                if let Some(h) = &wb.understand.health.data
                    && !wb.understand.health.reading()
                {
                    let grade = h.grade();
                    chip(
                        ui,
                        &format!("{grade} · {}", fill(t.ph_score, &[&h.score])),
                        vyron_tools::grade_colour(grade, colors),
                        colors,
                    );
                }
                if narrow {
                    open = ui.button(t.ph_welcome_open).clicked();
                } else {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        open = ui.button(t.ph_welcome_open).clicked();
                    });
                }
            });
            let health = &wb.understand.health;
            let read = health.data.as_ref().filter(|_| !health.reading());
            what_comes_first(ui, read, health.unread.is_whole(), t, colors);
            let worse = wb.understand.health.trend.worse.len();
            if worse > 0 && !wb.understand.health.reading() {
                ui.label(
                    RichText::new(format!(
                        "{}  {}",
                        crate::icons::WARNING,
                        fill(t.ph_worse, &[&worse])
                    ))
                    .size(12.0)
                    .color(colors.warning),
                );
            }
            if !wb.understand.health.reading() {
                let left_out = wb.understand.health.unread.told(&wb.unread(), t);
                unread::line(ui, left_out.as_deref(), colors);
            }
            if wb.is_restricted() {
                ui.label(
                    RichText::new(t.ph_restricted)
                        .size(12.0)
                        .color(colors.warning),
                );
            }
        });
    if open {
        wb.queue.push(CommandId::ShowProjectHealth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the reading finds used to push the buttons under it down, some
    /// seconds after the project was opened.
    #[test]
    fn what_comes_first_has_its_room_while_the_project_is_read() {
        let colors = Workbench::new(crate::Options::default()).colors();
        let ctx = egui::Context::default();
        let step = Step {
            kind: Kind::Untested,
            count: 1,
            items: Vec::new(),
        };
        let good = Health::default();
        let to_do = Health {
            steps: vec![step],
            ..Health::default()
        };
        for locale in vyron_core::Locale::ALL {
            let tall = |read: Option<&Health>| {
                let mut height = 0.0;
                let mut frame = ctx.run_ui(Default::default(), |ui| {
                    let top = ui.next_widget_position().y;
                    what_comes_first(ui, read, true, locale.strings(), &colors);
                    height = ui.min_rect().bottom() - top;
                });
                frame.textures_delta.clear();
                height
            };
            let reading = tall(None);
            assert!(reading > 30.0, "{reading}");
            assert_eq!(tall(Some(&to_do)), reading, "{locale:?}");
            assert_eq!(tall(Some(&good)), reading, "{locale:?}");
        }
    }

    #[test]
    fn a_reading_that_stops_unexpectedly_says_so_and_may_start_again() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.understand.health.job = Some(Task::spawn(
            "vyron-test-lost-health",
            &Default::default(),
            |_| -> (Health, Trend) { panic!("a bug while reading") },
        ));
        let start = std::time::Instant::now();
        while wb.understand.health.reading() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still reading"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            wb.health_poll();
        }
        let t = wb.strings();
        let said = wb.message.as_ref().expect("it says so");
        assert_eq!(said.level, Level::Error);
        assert_eq!(said.text, fill(t.task_lost, &[&t.ph_title]));
        assert!(wb.understand.health.data.is_none());
    }
}
