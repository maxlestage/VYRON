//! Log Lens: a log file made readable ([`crate::logs`]). Its entries with
//! their level, time and message; filtered by level, text, kind of message
//! or period; similar messages grouped; the file followed as it grows.

use crate::logs::{Entry, Level, Log, Tail};
use egui::{
    Align, Color32, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, pos2,
    vec2,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::folded;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_panel::unread::Unread;

/// How often a followed file is read again.
const FOLLOW_EVERY: Duration = Duration::from_millis(500);
/// The height of a row of the list.
const ROW: f32 = 20.0;

/// What reading a file gives.
type Loaded = (PathBuf, Result<(Tail, Log), String>);

/// The filters a list was made for: the text, the levels, the pattern,
/// the period, and how many entries the log had.
type Filters = (String, [bool; 7], Option<String>, Option<(i64, i64)>, usize);

/// What the list shows, and for which filters it was made.
#[derive(Default)]
struct Shown {
    key: Option<Filters>,
    entries: Vec<usize>,
}

/// The Log Lens window.
pub struct LogLensState {
    /// Whether it is open.
    pub open: bool,
    /// The file read.
    pub path: Option<PathBuf>,
    /// What it holds.
    pub log: Option<Log>,
    /// Where its reading stands, to follow it.
    pub tail: Option<Tail>,
    /// Why it could not be read.
    pub error: Option<String>,
    /// Whether it is followed as it grows.
    pub follow: bool,
    /// The levels shown, as [`Level::ALL`], then the entries without one.
    pub levels: [bool; 7],
    /// Only the entries whose text holds this (any case).
    pub search: String,
    /// Similar messages grouped, instead of every entry.
    pub grouped: bool,
    /// Only the entries of this pattern.
    pub pattern: Option<String>,
    /// Only the entries of this period: times when the log has them, else
    /// positions in the list.
    pub range: Option<(i64, i64)>,
    /// The entry chosen (index in the log).
    pub selected: Option<usize>,
    /// The log files of the project.
    pub candidates: Vec<PathBuf>,
    job: Option<Task<Loaded>>,
    scan: Option<Task<Vec<PathBuf>>>,
    last_read: Option<Instant>,
    shown: Shown,
    /// What the last reading of the project left out.
    unread: Unread,
}

impl Default for LogLensState {
    fn default() -> Self {
        LogLensState {
            open: false,
            path: None,
            log: None,
            tail: None,
            error: None,
            follow: false,
            levels: [true; 7],
            search: String::new(),
            grouped: false,
            pattern: None,
            range: None,
            selected: None,
            candidates: Vec::new(),
            job: None,
            scan: None,
            last_read: None,
            shown: Shown::default(),
            unread: Unread::default(),
        }
    }
}

impl LogLensState {
    /// Whether a file is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The entries shown, as indexes in the log.
    pub fn shown(&mut self) -> &[usize] {
        let Some(log) = &self.log else {
            return &[];
        };
        let key = (
            folded(&self.search),
            self.levels,
            self.pattern.clone(),
            self.range,
            log.entries.len(),
        );
        if self.shown.key.as_ref() != Some(&key) {
            let timed = log.slices(1).timed;
            self.shown.entries = (0..log.entries.len())
                .filter(|&i| {
                    let e = &log.entries[i];
                    keeps(e, &key.0, &self.levels)
                        && self.pattern.as_ref().is_none_or(|p| &e.template() == p)
                        && self.range.is_none_or(|(lo, hi)| {
                            let at = if timed { e.time } else { Some(i as i64) };
                            at.is_some_and(|t| t >= lo && t <= hi)
                        })
                })
                .collect();
            self.shown.key = Some(key);
        }
        &self.shown.entries
    }
}

/// Whether an entry passes the level and text filters (`search` is
/// [`folded`]).
fn keeps(e: &Entry, search: &str, levels: &[bool; 7]) -> bool {
    levels[e.level.map_or(6, Level::index)]
        && (search.is_empty() || folded(&e.text).contains(search))
}

impl LogLensState {
    /// Opens Log Lens: on the file in the editor when it is a log, else
    /// on the one read before, else on the first log of the project.
    fn show_log_lens(&mut self, host: &mut dyn Host) {
        self.open = true;
        let active = host.active_path();
        if let Some(path) = active.filter(|p| crate::logs::is_log(p)) {
            self.load_log(host, path);
        } else if let Some(path) = self.path.clone() {
            self.load_log(host, path);
        }
        self.scan_logs(host);
    }

    /// Looks for the log files of the project, in the background.
    fn scan_logs(&mut self, host: &mut dyn Host) {
        let Some(root) = host.root() else {
            return;
        };
        let exclude = host.exclude();
        self.unread = host.unread();
        let job = Task::spawn("vyron-log-files", &host.repaint(), move |w| {
            let (files, _) = vyron_filesystem::project::list_files(&root, &exclude, w.stop_flag());
            let mut logs: Vec<PathBuf> = files
                .into_iter()
                .filter(|f| crate::logs::is_log(f))
                .map(|f| root.join(f))
                .collect();
            logs.sort();
            logs.truncate(200);
            logs
        });
        self.scan = Some(job);
    }

    /// Reads a log file, in the background.
    pub(crate) fn load_log(&mut self, host: &mut dyn Host, path: PathBuf) {
        if self.path.as_ref() != Some(&path) {
            self.selected = None;
            self.pattern = None;
            self.range = None;
        }
        self.path = Some(path.clone());
        self.error = None;
        // The one before, if it still goes on, stops with its task.
        let job = Task::spawn("vyron-log-lens", &host.repaint(), move |w| {
            let read = Tail::open(&path, w.stop_flag())
                .map(|(tail, text)| {
                    let mut log = Log::parse(&text, tail.first);
                    log.append_unfinished(tail.unfinished(), tail.line);
                    (tail, log)
                })
                .map_err(|e| e.to_string());
            (path, read)
        });
        self.job = Some(job);
    }

    /// Takes what was read; reads what the followed file gained.
    fn log_lens_poll(&mut self, host: &mut dyn Host) {
        let state = &mut *self;
        if let Some(found) = task::take(&mut state.scan, host, |t| t.ll_title) {
            state.candidates = found;
            if state.path.is_none()
                && state.job.is_none()
                && let Some(first) = state.candidates.first().cloned()
            {
                self.load_log(host, first);
                return;
            }
        }
        let state = &mut *self;
        if let Some((path, read)) = task::take(&mut state.job, host, |t| t.ll_title)
            && state.path.as_ref() == Some(&path)
        {
            match read {
                Ok((tail, log)) => {
                    state.tail = Some(tail);
                    state.log = Some(log);
                    state.shown = Shown::default();
                    state.last_read = Some(Instant::now());
                }
                Err(e) => {
                    state.error = Some(e);
                    state.log = None;
                    state.tail = None;
                }
            }
        }
        let state = &mut *self;
        if !(state.open && state.follow) || state.job.is_some() {
            return;
        }
        if state.last_read.is_some_and(|t| t.elapsed() < FOLLOW_EVERY) {
            return;
        }
        state.last_read = Some(Instant::now());
        let (Some(tail), Some(log)) = (state.tail.as_mut(), state.log.as_mut()) else {
            return;
        };
        let read = tail.offset;
        match tail.read_new() {
            Ok(Some((text, first))) => {
                if tail.offset != read {
                    log.append(&text, first);
                    log.append_unfinished(tail.unfinished(), tail.line);
                    // As many entries, maybe, but the last one has grown.
                    state.shown = Shown::default();
                }
            }
            Ok(None) => {
                let path = tail.path.clone();
                let t = host.strings();
                host.say(vyron_core::log::Level::Info, t.ll_reloaded.to_owned());
                self.load_log(host, path);
            }
            Err(e) => state.error = Some(e.to_string()),
        }
    }
}

impl Tool for LogLensState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn unread(&self) -> Option<&Unread> {
        Some(&self.unread)
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_log_lens(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, left: &std::path::Path) {
        self.scan = None;
        self.candidates.clear();
        self.unread = Unread::default();
        // A log picked elsewhere is of no project: it stays, followed.
        if self.path.as_ref().is_none_or(|path| path.starts_with(left)) {
            self.job = None;
            self.path = None;
            self.log = None;
            // The file is let go: on Windows, it can be deleted again.
            self.tail = None;
            self.error = None;
            self.pattern = None;
            self.range = None;
            self.selected = None;
            self.shown = Shown::default();
        }
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.log_lens_poll(host);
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

/// The colour of a level; the last is for the entries without one.
pub fn level_colour(level: Option<Level>, colors: &Palette) -> Color32 {
    match level {
        Some(Level::Trace) => mix(colors.surface, colors.text_muted, 0.7),
        Some(Level::Debug) => mix(colors.text_muted, colors.info, 0.4),
        Some(Level::Info) => colors.info,
        Some(Level::Warn) => colors.warning,
        Some(Level::Error) => colors.error,
        Some(Level::Fatal) => mix(colors.error, Color32::from_rgb(200, 60, 200), 0.35),
        None => mix(colors.surface, colors.text_muted, 0.45),
    }
}

/// A time, as a clock: `12:04:31.250`, with the date when asked.
pub fn clock(ms: i64, date: bool) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let s = secs.rem_euclid(86_400);
    let hms = format!(
        "{:02}:{:02}:{:02}.{:03}",
        s / 3600,
        s / 60 % 60,
        s % 60,
        ms.rem_euclid(1000)
    );
    if !date {
        return hms;
    }
    // Civil date from days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{m:02}-{d:02} {hms}")
}

/// The name of a file.
fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    load: Option<PathBuf>,
    pick: bool,
    goto: Option<usize>,
}

/// The window of Log Lens.
fn window(
    me: &mut LogLensState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    if me.follow {
        ctx.request_repaint_after(FOLLOW_EVERY);
    }
    let active = host.active_path();
    let mut asked = Asked::default();
    let subtitle = match &me.log {
        Some(log) => fill(
            t.ll_summary,
            &[&log.entries.len(), &me.tail.as_ref().map_or(0, Tail::lines)],
        ),
        None => String::new(),
    };
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-log-lens",
        t,
        colors,
        (vyron_panel::icons::LOGS, t.ll_title, &subtitle),
        (1200.0, 760.0),
        Some(t.pw_refresh),
        |ui| {
            ui.label(
                RichText::new(t.ll_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(4.0);
            toolbar(ui, state, active.as_deref(), t, &mut asked);
            if let Some(e) = &state.error {
                ui.label(RichText::new(e).color(colors.error));
            }
            if state.log.is_none() {
                if state.reading() {
                    ui.horizontal(|ui| {
                        vyron_panel::spinner::spinner(ui);
                        ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                    });
                } else if state.path.is_none() {
                    ui.add_space(20.0);
                    ui.label(RichText::new(t.ll_no_file).color(colors.text_muted));
                }
                return;
            }
            if state.tail.as_ref().is_some_and(|t| t.cut) {
                ui.label(RichText::new(t.ll_cut).size(11.5).color(colors.warning));
            }
            filters(ui, state, t, colors);
            histogram(ui, state, t, colors);
            ui.add_space(4.0);
            let details = state.selected.is_some() && !state.grouped;
            let avail = ui.available_height() - if details { 190.0 } else { 0.0 };
            if state.grouped {
                patterns(ui, state, avail, t, colors);
            } else {
                list(ui, state, avail, t, colors);
            }
            if details {
                detail(ui, state, t, colors, &mut asked);
            }
        },
    );
    if header.refresh
        && let Some(path) = me.path.clone()
    {
        me.load_log(host, path);
    }
    if let Some(path) = asked.load {
        me.load_log(host, path);
    }
    if asked.pick
        && let Some(path) = host.pick_file()
    {
        me.load_log(host, path);
    }
    if let Some(line) = asked.goto
        && let Some(path) = me.path.clone()
    {
        me.open = false;
        host.open_file(path, line, 0);
    } else if header.close {
        me.open = false;
        closed = true;
    }
    if !me.open {
        // A log of several gigabytes takes long to read, for nobody now: it
        // is read again when the window opens.
        me.job = None;
    }
    closed
}

/// The file, following it, the filter.
fn toolbar(
    ui: &mut Ui,
    state: &mut LogLensState,
    active: Option<&Path>,
    t: &Strings,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        let current = state.path.as_deref().map(name).unwrap_or_default();
        let mut choices: Vec<PathBuf> = Vec::new();
        if let Some(a) = active {
            choices.push(a.to_path_buf());
        }
        for c in &state.candidates {
            if !choices.contains(c) {
                choices.push(c.clone());
            }
        }
        egui::ComboBox::from_id_salt("vyron-log-lens-file")
            .selected_text(current)
            .width(220.0)
            .show_ui(ui, |ui| {
                for c in &choices {
                    let on = state.path.as_ref() == Some(c);
                    if ui
                        .selectable_label(on, name(c))
                        .on_hover_text(vyron_core::paths::readable(c))
                        .clicked()
                        && !on
                    {
                        asked.load = Some(c.clone());
                    }
                }
                ui.separator();
                if ui.button(t.ll_pick).clicked() {
                    asked.pick = true;
                }
            })
            .response
            .on_hover_text(t.ll_file);
        ui.checkbox(&mut state.follow, t.ll_follow)
            .on_hover_text(t.ll_follow_help);
        if state.reading() {
            vyron_panel::spinner::spinner(ui);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                TextEdit::singleline(&mut state.search)
                    .hint_text(t.ll_search_hint)
                    .desired_width(260.0),
            );
            ui.add_space(8.0);
            if ui.selectable_label(state.grouped, t.ll_patterns).clicked() {
                state.grouped = true;
            }
            if ui.selectable_label(!state.grouped, t.ll_list).clicked() {
                state.grouped = false;
            }
        });
    });
}

/// The levels to show, with how many entries each; the filters set.
fn filters(ui: &mut Ui, state: &mut LogLensState, t: &Strings, colors: &Palette) {
    let Some(log) = &state.log else {
        return;
    };
    let counts = log.counts();
    let timed = log.slices(1).timed;
    ui.horizontal_wrapped(|ui| {
        for i in 0..7 {
            if counts[i] == 0 {
                continue;
            }
            let level = Level::ALL.get(i).copied();
            let colour = level_colour(level, colors);
            let label = level.map_or(t.ll_other, Level::name);
            let on = state.levels[i];
            let text = RichText::new(format!("{label} {}", counts[i]))
                .size(11.5)
                .color(if on { colour } else { colors.text_muted });
            let button = egui::Button::new(text)
                .fill(if on {
                    mix(colors.surface, colour, 0.16)
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(egui::Stroke::new(1.0, mix(colors.surface, colour, 0.4)))
                .corner_radius(6);
            if ui.add(button).clicked() {
                state.levels[i] = !on;
            }
        }
        if let Some(p) = state.pattern.clone() {
            let short: String = p.chars().take(48).collect();
            if chip(
                ui,
                &fill(t.ll_only, &[&format!("{short} ×")]),
                colors.accent,
                colors,
            )
            .interact(Sense::click())
            .on_hover_text(t.ll_clear)
            .clicked()
            {
                state.pattern = None;
            }
        }
        if let Some((lo, hi)) = state.range {
            let (a, b) = if timed {
                (clock(lo, false), clock(hi, false))
            } else {
                ((lo + 1).to_string(), (hi + 1).to_string())
            };
            if chip(
                ui,
                &format!("{} ×", fill(t.ll_period, &[&a, &b])),
                colors.accent,
                colors,
            )
            .interact(Sense::click())
            .on_hover_text(t.ll_clear)
            .clicked()
            {
                state.range = None;
            }
        }
    });
}

/// The entries over time (or along the file), a bar per slice, stacked
/// by level: click one to keep only its period.
fn histogram(ui: &mut Ui, state: &mut LogLensState, t: &Strings, colors: &Palette) {
    let Some(log) = &state.log else {
        return;
    };
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 64.0), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.background, 0.5));
    let buckets = ((width / 7.0) as usize).clamp(10, 160);
    let search = folded(&state.search);
    let levels = state.levels;
    let pattern = state.pattern.clone();
    let bars = log.histogram(buckets, |e| {
        keeps(e, &search, &levels) && pattern.as_ref().is_none_or(|p| &e.template() == p)
    });
    let most = bars
        .iter()
        .map(|b| b.iter().sum::<usize>())
        .max()
        .unwrap_or(0)
        .max(1);
    let inner = rect.shrink2(vec2(4.0, 6.0));
    let step = inner.width() / buckets as f32;
    // The period of a bar: times, or positions in the file.
    let slices = log.slices(buckets);
    let range = state.range;
    let pointer = response.hover_pos();
    let mut hovered = None;
    // The worst levels at the bottom, where the eye looks.
    let order = [5, 4, 3, 2, 1, 0, 6];
    for (k, bar) in bars.iter().enumerate() {
        let x = inner.left() + k as f32 * step;
        let column = Rect::from_min_max(pos2(x, inner.top()), pos2(x + step, inner.bottom()));
        if let Some((lo, hi)) = range {
            let (a, b) = slices.period(k);
            if b >= lo && a <= hi {
                painter.rect_filled(column, 0.0, mix(colors.surface, colors.accent, 0.18));
            }
        }
        if pointer.is_some_and(|p| column.contains(p)) {
            hovered = Some(k);
            painter.rect_filled(column, 2.0, mix(colors.surface, colors.text, 0.06));
        }
        let mut y = inner.bottom();
        for &i in &order {
            if bar[i] == 0 {
                continue;
            }
            let h = (bar[i] as f32 / most as f32 * inner.height()).max(1.0);
            let level = Level::ALL.get(i).copied();
            painter.rect_filled(
                Rect::from_min_max(pos2(x + 0.5, y - h), pos2(x + step - 0.5, y)),
                1.0,
                level_colour(level, colors),
            );
            y -= h;
        }
    }
    if let Some(k) = hovered {
        let (lo, hi) = slices.period(k);
        let n: usize = bars[k].iter().sum();
        let (a, b) = if slices.timed {
            (clock(lo, false), clock(hi, false))
        } else {
            ((lo + 1).to_string(), (hi + 1).to_string())
        };
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{}",
                fill(t.ll_hist_tip, &[&n, &a, &b]),
                t.ll_hist_help
            ));
        // A bar too short to hold an entry has no period.
        if response.clicked() && lo <= hi {
            state.range = Some((lo, hi));
        }
    }
}

/// The level of an entry, as a small badge.
fn badge(ui: &mut Ui, level: Option<Level>, t: &Strings, colors: &Palette) {
    let colour = level_colour(level, colors);
    let (r, _) = ui.allocate_exact_size(vec2(50.0, 15.0), Sense::hover());
    ui.painter()
        .rect_filled(r, 4.0, mix(colors.surface, colour, 0.2));
    ui.painter().text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        level.map_or(t.ll_other, Level::name),
        egui::FontId::monospace(10.0),
        colour,
    );
}

/// Every entry shown, one per row.
fn list(ui: &mut Ui, state: &mut LogLensState, height: f32, t: &Strings, colors: &Palette) {
    let shown = state.shown().to_vec();
    let Some(log) = &state.log else {
        return;
    };
    if shown.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new(t.ll_none).color(colors.text_muted));
        return;
    }
    let span = log.span();
    let dated = span.is_some_and(|(lo, hi)| hi - lo > 86_400_000);
    let mut pick = None;
    ScrollArea::vertical()
        .id_salt("vyron-log-lens-list")
        .max_height(height.max(80.0))
        .auto_shrink([false, false])
        .stick_to_bottom(state.follow)
        .show_rows(ui, ROW, shown.len(), |ui, rows| {
            for &i in &shown[rows] {
                let e = &log.entries[i];
                let on = state.selected == Some(i);
                let row = ui
                    .horizontal(|ui| {
                        ui.set_height(ROW - 2.0);
                        ui.add_sized(
                            vec2(48.0, ROW - 2.0),
                            egui::Label::new(
                                RichText::new((e.line + 1).to_string())
                                    .monospace()
                                    .size(11.0)
                                    .color(colors.text_muted),
                            ),
                        );
                        badge(ui, e.level, t, colors);
                        let stamp = e.time.map(|ms| clock(ms, dated)).unwrap_or_default();
                        ui.add_sized(
                            vec2(if dated { 130.0 } else { 88.0 }, ROW - 2.0),
                            egui::Label::new(
                                RichText::new(stamp)
                                    .monospace()
                                    .size(11.0)
                                    .color(colors.text_muted),
                            ),
                        );
                        if e.lines > 1 {
                            chip(ui, &format!("+{}", e.lines - 1), colors.warning, colors)
                                .on_hover_text(fill(t.ll_more_lines, &[&(e.lines - 1)]));
                        }
                        let text = if e.message.is_empty() {
                            &e.text
                        } else {
                            &e.message
                        };
                        let first = text.lines().next().unwrap_or("");
                        ui.add(
                            egui::Label::new(RichText::new(first).monospace().size(12.0).color(
                                if e.level >= Some(Level::Error) {
                                    level_colour(e.level, colors)
                                } else {
                                    colors.text
                                },
                            ))
                            .truncate(),
                        );
                    })
                    .response;
                let row = ui.interact(row.rect, ui.scope_id().with(("log-row", i)), Sense::click());
                if on {
                    ui.painter().rect_filled(
                        row.rect,
                        3.0,
                        mix(Color32::TRANSPARENT, colors.accent, 0.12),
                    );
                } else if row.hovered() {
                    ui.painter().rect_filled(
                        row.rect,
                        3.0,
                        mix(Color32::TRANSPARENT, colors.text, 0.04),
                    );
                }
                if row.clicked() {
                    pick = Some(if on { None } else { Some(i) });
                }
            }
        });
    if let Some(p) = pick {
        state.selected = p;
    }
}

/// The messages grouped by pattern, the most frequent first.
fn patterns(ui: &mut Ui, state: &mut LogLensState, height: f32, t: &Strings, colors: &Palette) {
    let shown = state.shown().to_vec();
    let Some(log) = &state.log else {
        return;
    };
    let groups = log.patterns(&shown);
    if groups.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new(t.ll_none).color(colors.text_muted));
        return;
    }
    let most = groups[0].count.max(1);
    let mut pick = None;
    ScrollArea::vertical()
        .id_salt("vyron-log-lens-patterns")
        .max_height(height.max(80.0))
        .auto_shrink([false, false])
        .show_rows(ui, ROW + 4.0, groups.len(), |ui, rows| {
            for p in &groups[rows] {
                let row = ui
                    .horizontal(|ui| {
                        ui.set_height(ROW + 2.0);
                        // The count, on a bar as long as it.
                        let (r, _) = ui.allocate_exact_size(vec2(70.0, ROW), Sense::hover());
                        let mut bar = r.shrink2(vec2(0.0, 3.0));
                        bar.set_width(bar.width() * p.count as f32 / most as f32);
                        ui.painter().rect_filled(
                            bar,
                            3.0,
                            mix(colors.surface, level_colour(p.level, colors), 0.3),
                        );
                        ui.painter().text(
                            r.right_center() - vec2(4.0, 0.0),
                            egui::Align2::RIGHT_CENTER,
                            p.count.to_string(),
                            egui::FontId::monospace(11.5),
                            colors.text,
                        );
                        badge(ui, p.level, t, colors);
                        ui.add(
                            egui::Label::new(RichText::new(&p.template).monospace().size(12.0))
                                .truncate(),
                        );
                    })
                    .response;
                let row = ui
                    .interact(
                        row.rect,
                        ui.scope_id().with(("log-pattern", p.first)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!(
                        "{} · {}",
                        fill(t.ll_times, &[&p.count]),
                        t.ll_show_pattern
                    ));
                if row.hovered() {
                    ui.painter().rect_filled(
                        row.rect,
                        3.0,
                        mix(Color32::TRANSPARENT, colors.text, 0.04),
                    );
                }
                if row.clicked() {
                    pick = Some(p.template.clone());
                }
            }
        });
    if let Some(p) = pick {
        state.pattern = Some(p);
        state.grouped = false;
        state.selected = None;
    }
}

/// The entry chosen, whole: its lines, its fields, and where it is.
fn detail(ui: &mut Ui, state: &LogLensState, t: &Strings, colors: &Palette, asked: &mut Asked) {
    let (Some(log), Some(i)) = (&state.log, state.selected) else {
        return;
    };
    let Some(e) = log.entries.get(i) else {
        return;
    };
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                badge(ui, e.level, t, colors);
                if !e.stamp.is_empty() {
                    ui.label(
                        RichText::new(&e.stamp)
                            .monospace()
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t.ll_copy).clicked() {
                        ui.ctx().copy_text(e.text.clone());
                    }
                    if ui.button(fill(t.ll_open_line, &[&(e.line + 1)])).clicked() {
                        asked.goto = Some(e.line);
                    }
                });
            });
            if !e.fields.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t.ll_fields)
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                    for (k, v) in &e.fields {
                        chip(ui, &format!("{k} = {v}"), colors.accent, colors);
                    }
                });
            }
            ScrollArea::both()
                .id_salt("vyron-log-lens-detail")
                .max_height(120.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&e.text).monospace().size(12.0)).extend(),
                    );
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn writes_clocks() {
        assert_eq!(clock(1_714_564_800_250, false), "12:00:00.250");
        assert_eq!(clock(1_714_564_800_250, true), "05-01 12:00:00.250");
        assert_eq!(clock(0, true), "01-01 00:00:00.000");
    }

    #[test]
    fn filters_the_entries() {
        let mut state = LogLensState {
            log: Some(Log::parse(
                "2024-05-01 12:00:00 INFO start\n2024-05-01 12:00:01 ERROR db down\n2024-05-01 12:00:09 ERROR db down again\nno level\n",
                0,
            )),
            ..LogLensState::default()
        };
        assert_eq!(state.shown(), [0, 1, 2]);
        state.levels[Level::Info.index()] = false;
        assert_eq!(state.shown(), [1, 2]);
        state.search = "AGAIN".into();
        assert_eq!(state.shown(), [2]);
        state.search.clear();
        state.range = Some((1_714_564_800_000, 1_714_564_805_000));
        assert_eq!(state.shown(), [1]);
        state.range = None;
        state.pattern = Some("db down".into());
        assert_eq!(state.shown(), [1]);
    }

    /// Log Lens on a project whose only log is this one.
    fn reading(folder: &Folder) -> Stage<LogLensState> {
        let mut stage = Stage::<LogLensState>::open(Fake::on(&folder.0));
        stage.wait(|p| p.view.log.is_some());
        stage
    }

    #[test]
    fn a_log_is_filtered_by_level_and_by_kind_of_message() {
        let folder = Folder::with(&[(
            "server.log",
            "2024-05-01 12:00:00 INFO listening on port 8080\n\
             2024-05-01 12:00:01 ERROR user 41 not found\n    at lookup (users.rs:12)\n\
             2024-05-01 12:00:02 ERROR user 42 not found\n\
             2024-05-01 12:00:09 WARN disk almost full\n",
        )]);
        let mut stage = reading(&folder);
        stage.assert_shows(&[
            "server.log",
            "Entries: 4 · lines: 5",
            "INFO 1",
            "WARN 1",
            "ERROR 2",
            "12:00:09.000",
            "user 41 not found",
            "+1",
        ]);
        stage.click("ERROR 2");
        stage.assert_hides(&["user 41 not found", "user 42 not found"]);
        stage.assert_shows(&["listening on port 8080", "disk almost full"]);
        stage.click("ERROR 2");

        // The two errors are one kind of message; it leads back to them.
        stage.click("Similar messages");
        let texts = stage.texts();
        let kind = texts
            .iter()
            .position(|t| t == "user <n> not found")
            .unwrap();
        assert_eq!(texts[kind - 2..kind], ["2", "ERROR"]);
        stage.click("user <n> not found");
        stage.assert_shows(&["Only: user <n> not found ×", "user 41 not found", "user 42"]);
        stage.assert_hides(&["listening on port 8080", "disk almost full"]);

        // The entry, whole, and its place in the file.
        stage.click("user 41 not found");
        stage.assert_shows(&["at lookup (users.rs:12)"]);
        stage.click("Open at line 2");
        assert_eq!(stage.host().places, [(folder.0.join("server.log"), 1, 0)]);
        assert!(!stage.view().is_open());
    }

    #[test]
    fn closing_stops_a_reading_that_would_take_long() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let folder = Folder::with(&[("server.log", "2024-05-01 12:00:00 INFO ready\n")]);
        let mut stage = reading(&folder);
        // A log of several gigabytes: its lines are counted until told to
        // stop.
        let told = Arc::new(AtomicBool::new(false));
        let tell = told.clone();
        let path = folder.0.join("server.log");
        stage.view().job = Some(Task::spawn("vyron-test-log", &stage.host().repaint(), {
            move |w| {
                while !w.stopped() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                tell.store(true, Ordering::Relaxed);
                (path, Err("stopped".to_owned()))
            }
        }));
        stage.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(!stage.view().is_open());
        assert!(!stage.view().reading());
        stage.wait(|_| told.load(Ordering::Relaxed));
        // Open again, the log is read again.
        stage.wait(|p| {
            p.view.show(&mut p.host);
            true
        });
        stage.wait(|p| !p.view.reading());
        stage.assert_shows(&["Entries: 1 · lines: 1", "ready"]);
        stage.assert_hides(&["stopped"]);
    }

    #[test]
    fn a_followed_log_shows_what_is_added_to_it() {
        use std::io::Write;
        let folder = Folder::with(&[("server.log", "2024-05-01 12:00:00 INFO ready\n")]);
        let mut stage = reading(&folder);
        stage.assert_shows(&["Entries: 1 · lines: 1"]);
        stage.click("Follow");
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(folder.0.join("server.log"))
            .unwrap();
        let line =
            r#"{"time":"2024-05-01T12:00:05Z","level":"error","msg":"payment refused","order":77}"#;
        writeln!(file, "{line}").unwrap();
        stage.wait(|p| p.view.log.as_ref().is_some_and(|l| l.entries.len() == 2));
        stage.assert_shows(&[
            "Entries: 2 · lines: 2",
            "ERROR 1",
            "ready",
            "payment refused",
        ]);

        stage.write("Filter the messages…", "REFUSED");
        stage.assert_hides(&["ready"]);
        stage.click("payment refused");
        stage.assert_shows(&["order = 77", "Open at line 2"]);
        stage.write("REFUSED", "nothing like it");
        stage.assert_shows(&["No entry matches."]);
    }

    #[test]
    fn the_last_line_shows_before_its_end_is_written_and_only_once() {
        use std::io::Write;
        let folder = Folder::with(&[(
            "server.log",
            "2024-05-01 12:00:00 INFO start\n2024-05-01 12:00:01 FATAL out of",
        )]);
        let mut stage = reading(&folder);
        stage.assert_shows(&["Entries: 2 · lines: 2", "FATAL 1", "out of"]);
        stage.click("Follow");
        stage.write("Filter the messages…", "memory");
        stage.assert_shows(&["No entry matches."]);
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(folder.0.join("server.log"))
            .unwrap();
        // The same line goes on.
        write!(file, " memory").unwrap();
        stage.wait(|p| p.view.shown() == [1]);
        stage.assert_shows(&["Entries: 2 · lines: 2", "FATAL 1", "out of memory"]);
        // It ends, with what belongs to it, and another begins.
        write!(file, "\n    at main\n2024-05-01 12:00:02 INFO again").unwrap();
        stage.wait(|p| p.view.log.as_ref().is_some_and(|l| l.entries.len() == 3));
        stage.assert_shows(&["Entries: 3 · lines: 4", "FATAL 1", "INFO 2", "+1"]);
        stage.click("out of memory");
        stage.assert_shows(&["Open at line 2"]);
    }

    #[test]
    fn a_very_long_log_keeps_the_line_numbers_of_the_whole_file() {
        let mut text = "2024-05-01 12:00:00 INFO start\n".repeat(3);
        // Blank lines of a megabyte: more than what is read.
        text.push_str(&(" ".repeat(1024 * 1024) + "\n").repeat(17));
        text.push_str("2024-05-01 12:00:01 ERROR db down\n");
        let folder = Folder::with(&[("server.log", &text)]);
        let mut stage = reading(&folder);
        stage.assert_shows(&["only its last 16 MB", "Entries: 1 · lines: 21"]);
        stage.click("db down");
        stage.click("Open at line 21");
        assert_eq!(stage.host().places, [(folder.0.join("server.log"), 20, 0)]);
    }

    #[test]
    fn a_bar_shows_the_entries_it_counts() {
        // One entry a second, as many as the bars and one.
        let text: String = (0..161)
            .map(|s| format!("2024-05-01 12:{:02}:{:02} INFO tick {s}\n", s / 60, s % 60))
            .collect();
        let folder = Folder::with(&[("server.log", &text)]);
        let mut stage = reading(&folder);
        // The bars are under the levels.
        let placed = stage.placed();
        let (_, level) = placed.iter().find(|(text, _)| text == "INFO 161").unwrap();
        stage.click_at(level.left_bottom() + vec2(150.0, 40.0));
        assert!(stage.view().range.is_some());
        assert_eq!(stage.view().shown().len(), 1);
    }

    #[test]
    fn a_log_is_let_go_with_its_project_unless_it_is_not_in_it() {
        let line = |what: &str| format!("2024-05-01 12:00:00 INFO {what}\n");
        let first = Folder::with(&[("server.log", &line("of the first"))]);
        let second = Folder::with(&[("web.log", &line("of the second"))]);
        let mut stage = reading(&first);
        stage.goes_to(Some(&second.0));
        assert_ne!(stage.view().path, Some(first.0.join("server.log")));
        stage.wait(|p| p.view.log.is_some());
        stage.assert_shows(&["of the second"]);
        assert_eq!(stage.view().candidates, [second.0.join("web.log")]);
        stage.goes_to(None);
        stage.assert_hides(&["of the second", "web.log"]);
        assert!(stage.view().tail.is_none() && stage.view().candidates.is_empty());
        // One picked elsewhere is the choice of the person: it stays.
        let system = Folder::with(&[("system.log", &line("of the system"))]);
        stage.host().root = Some(second.0.clone());
        stage.wait(|p| {
            p.view.load_log(&mut p.host, system.0.join("system.log"));
            true
        });
        stage.wait(|p| p.view.log.is_some());
        stage.goes_to(Some(&first.0));
        stage.wait(|p| p.view.log.is_some() && !p.view.candidates.is_empty());
        stage.assert_shows(&["of the system"]);
        // Nothing holds a file of the project left (Windows).
        std::fs::remove_dir_all(&second.0).unwrap();
    }
}
