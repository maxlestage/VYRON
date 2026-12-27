//! Work Journal: what was done each day, written down as it happens
//! (`vyron-understand`), with the commits of Git; a day, a week, a stand-up.

use egui::{Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui, vec2};
use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::{DocumentId, TextVersion};
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::task::{self, Task};
use vyron_panel::tool::Tool;
use vyron_understand::journal::{self, Commit, Day, Event, How, Journal, Kind, Known};
use vyron_understand::observatory::duration as run_duration;

/// How many days the window shows.
const SHOWN_DAYS: i64 = 28;

/// The days read, and the clock they were read with.
type Read = (BTreeMap<Date, Day>, TimeZone);

/// The Work Journal window, and what it watches to write the journal.
#[derive(Default)]
pub struct WorkJournalState {
    /// Whether it is open.
    pub open: bool,
    /// The days of the last weeks.
    pub days: BTreeMap<Date, Day>,
    /// The clock of the days.
    tz: Option<TimeZone>,
    /// The day chosen; today when none.
    pub selected: Option<Date>,
    /// The note being written.
    pub note: String,
    /// The project it is written in, if one was open.
    root: Option<PathBuf>,
    /// Those written before, not added yet, by their project; one can have
    /// none.
    notes: HashMap<Option<PathBuf>, String>,
    /// Whether "Forget everything" was clicked once.
    forget_armed: bool,
    /// The version of each document at the last frame.
    pub versions: HashMap<DocumentId, TextVersion>,
    /// The document and the minute of the last edit written down.
    pub last_edit: Option<(DocumentId, i64)>,
    job: Option<Task<Read>>,
}

impl WorkJournalState {
    /// Whether the journal is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The clock of the days read.
    fn tz(&self) -> TimeZone {
        self.tz.clone().unwrap_or_else(TimeZone::system)
    }

    /// The day shown.
    pub fn day(&self) -> Date {
        self.selected.unwrap_or_else(|| today(&self.tz()))
    }
}

/// Today, where the clock is `tz`.
fn today(tz: &TimeZone) -> Date {
    journal::date_of(jiff::Timestamp::now().as_second(), tz)
}

impl WorkJournalState {
    /// The journal, when VYRON keeps files.
    fn journal(&self, host: &dyn Host) -> Option<Journal> {
        host.kept_file("journal").map(Journal::new)
    }

    /// Opens the Work Journal and reads it.
    fn show_work_journal(&mut self, host: &mut dyn Host) {
        self.open = true;
        self.forget_armed = false;
        let root = host.root();
        if self.root != root {
            self.forget();
            self.root = root;
        }
        if self.note.is_empty() {
            // One begun without a project goes with the first where none waits.
            let its = self.notes.remove(&self.root);
            let note = its.or_else(|| self.notes.remove(&None));
            self.note = note.unwrap_or_default();
        }
        self.read_journal(host);
    }

    fn read_journal(&mut self, host: &mut dyn Host) {
        let journal = self.journal(host);
        let root = host.root();
        let job = Task::spawn("vyron-journal", &host.repaint(), move |_| {
            let tz = TimeZone::system();
            let today = today(&tz);
            let first = today.checked_sub((SHOWN_DAYS - 1).days()).unwrap_or(today);
            // From the Monday, for the week of the first day.
            let from = journal::start_of(journal::monday_of(first), &tz);
            let now = jiff::Timestamp::now().as_second();
            let events = journal.map(|j| j.read(from, now)).unwrap_or_default();
            let mut projects: BTreeSet<String> = events
                .iter()
                .filter(|e| !e.project.is_empty())
                .map(|e| e.project.clone())
                .collect();
            if let Some(r) = root {
                projects.insert(r.to_string_lossy().into_owned());
            }
            let mut commits = Vec::new();
            for project in projects {
                let dir = PathBuf::from(&project);
                let Some(repo) = dir
                    .is_dir()
                    .then(|| vyron_git::Repo::discover(&dir))
                    .flatten()
                else {
                    continue;
                };
                let Some(email) = vyron_git::user_email(&dir) else {
                    continue;
                };
                commits.extend(repo.commits_by(&email, from).into_iter().map(|c| Commit {
                    at: c.when,
                    project: project.clone(),
                    hash: c.hash,
                    subject: c.subject,
                }));
            }
            let days = journal::days(&events, &commits, &tz);
            (days, tz)
        });
        self.job = Some(job);
    }

    /// Takes what the reading found.
    fn work_journal_poll(&mut self, host: &mut dyn Host) {
        if let Some((days, tz)) = task::take(&mut self.job, host, |t| t.jn_title) {
            self.days = days;
            self.tz = Some(tz);
        }
    }

    fn add_note(&mut self, host: &mut dyn Host) {
        let note = self.note.trim().to_owned();
        if note.is_empty() {
            return;
        }
        // Written even when the journal is paused: it was asked for.
        if let Some(journal) = self.journal(host) {
            let project = host
                .root()
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Err(e) = journal.append(&Event::now(Kind::Note, &project, "", &note)) {
                host.say(Level::Error, e.to_string());
            }
        }
        self.note.clear();
        self.selected = None;
        self.read_journal(host);
    }

    fn forget_journal(&mut self, host: &mut dyn Host) {
        if let Some(journal) = self.journal(host) {
            let t = host.strings();
            match journal.forget() {
                Ok(()) => host.say(Level::Info, t.jn_forgotten.to_owned()),
                Err(e) => host.say(Level::Error, e.to_string()),
            }
        }
        self.forget_armed = false;
        self.read_journal(host);
    }
}

impl WorkJournalState {
    /// The note not added yet stays with its project. The days are those of
    /// all the projects.
    fn forget(&mut self) {
        let note = std::mem::take(&mut self.note);
        let root = self.root.take();
        if !note.is_empty() {
            self.notes.insert(root, note);
        }
    }
}

impl Tool for WorkJournalState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_work_journal(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.work_journal_poll(host);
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

/// A time spent: `45 min`, `3 h 05`.
pub fn duration(t: &Strings, minutes: usize) -> String {
    if minutes < 60 {
        fill(t.jn_minutes, &[&minutes])
    } else {
        fill(
            t.jn_hours,
            &[&(minutes / 60), &format!("{:02}", minutes % 60)],
        )
    }
}

/// A day as shown: `Thu 2026-12-03`.
pub fn day_name(t: &Strings, date: Date) -> String {
    let i = usize::from(date.weekday().to_monday_zero_offset().unsigned_abs());
    let name = t.jn_weekdays.split(',').nth(i).unwrap_or_default();
    format!("{name} {date}")
}

/// The lines of a day, for the stand-up and the week: its commits, the
/// files changed most, the tasks run, its notes.
fn day_lines(t: &Strings, day: &Day, projects: bool) -> Vec<String> {
    let mut out = Vec::new();
    for c in &day.commits {
        if projects {
            out.push(format!(
                "{} ({})",
                c.subject,
                journal::project_name(&c.project)
            ));
        } else {
            out.push(c.subject.clone());
        }
    }
    let files: Vec<String> = day
        .files
        .iter()
        .take(3)
        .map(|f| {
            let name = Path::new(&f.file)
                .file_name()
                .map_or_else(|| f.file.clone(), |n| n.to_string_lossy().into_owned());
            format!("{name} ({})", duration(t, f.minutes.max(1)))
        })
        .collect();
    if !files.is_empty() {
        out.push(fill(t.jn_worked_on, &[&files.join(", ")]));
    }
    let tasks: Vec<String> = day
        .task_counts()
        .into_iter()
        .take(3)
        .map(|(task, n)| if n > 1 { format!("{task} ×{n}") } else { task })
        .collect();
    if !tasks.is_empty() {
        out.push(fill(t.jn_ran, &[&tasks.join(", ")]));
    }
    out.extend(day.notes.iter().map(|(_, n)| n.clone()));
    out
}

/// The stand-up of `date`: the last day worked before it, then that day.
pub fn standup(t: &Strings, days: &BTreeMap<Date, Day>, date: Date, today: Date) -> String {
    let projects = days
        .values()
        .flat_map(|d| d.commits.iter().map(|c| c.project.as_str()))
        .collect::<BTreeSet<_>>()
        .len()
        > 1;
    let mut out = String::new();
    if let Some(before) = journal::previous(days, date) {
        out.push_str(&format!(
            "**{}**\n",
            fill(t.jn_last_time, &[&day_name(t, before.date)])
        ));
        for line in day_lines(t, before, projects) {
            out.push_str(&format!("- {line}\n"));
        }
    }
    let title = if date == today {
        t.jn_today.to_owned()
    } else {
        fill(t.jn_that_day, &[&day_name(t, date)])
    };
    let lines = days
        .get(&date)
        .map(|d| day_lines(t, d, projects))
        .unwrap_or_default();
    if !lines.is_empty() || date == today {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("**{title}**\n"));
        for line in lines {
            out.push_str(&format!("- {line}\n"));
        }
    }
    out
}

/// The week of `date`, day by day, in Markdown.
pub fn week(t: &Strings, days: &BTreeMap<Date, Day>, date: Date) -> String {
    let monday = journal::monday_of(date);
    let shown: Vec<&Day> = (0..7)
        .filter_map(|i| monday.checked_add(i.days()).ok())
        .filter_map(|d| days.get(&d))
        .filter(|d| !d.is_empty())
        .collect();
    let minutes: usize = shown.iter().map(|d| d.minutes).sum();
    let mut out = format!(
        "## {} — {}\n",
        fill(t.jn_week_of, &[&day_name(t, monday)]),
        duration(t, minutes)
    );
    for day in shown {
        out.push_str(&format!(
            "\n### {} — {}\n",
            day_name(t, day.date),
            duration(t, day.minutes)
        ));
        for line in day_lines(t, day, true) {
            out.push_str(&format!("- {line}\n"));
        }
    }
    out
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    open: Option<PathBuf>,
    note: bool,
    forget: bool,
    pause: Option<bool>,
    copied: bool,
}

/// The window of the Work Journal.
fn window(
    me: &mut WorkJournalState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let mut asked = Asked::default();
    let state = &mut *me;
    let tz = state.tz();
    let today = today(&tz);
    let day = state.day();
    let monday = journal::monday_of(today);
    let week_minutes: usize = state.days.range(monday..).map(|(_, d)| d.minutes).sum();
    let week_commits: usize = state
        .days
        .range(monday..)
        .map(|(_, d)| d.commits.len())
        .sum();
    let subtitle = fill(t.jn_summary, &[&duration(t, week_minutes), &week_commits]);
    let paused = host.journal_paused();
    let can_record = host.kept_file("journal").is_some();
    let header = modal::show(
        ctx,
        "vyron-work-journal",
        t,
        colors,
        (vyron_panel::icons::CALENDAR, t.jn_title, &subtitle),
        (1120.0, 780.0),
        Some(t.pw_refresh),
        |ui| {
            ui.label(
                RichText::new(t.jn_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            if state.days.is_empty() && state.reading() {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                });
                return;
            }
            if let Some(d) = strip(ui, &state.days, today, day, t, colors) {
                state.selected = Some(d);
            }
            ui.add_space(8.0);
            let shown = state
                .days
                .get(&day)
                .cloned()
                .unwrap_or_else(|| Day::empty(day));
            tiles(
                ui,
                &shown,
                journal::streak(&state.days, today),
                &tz,
                t,
                colors,
            );
            ui.add_space(8.0);
            let avail = ui.available_size();
            let side = (avail.x * 0.38).clamp(280.0, 420.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(avail.x - side - 12.0);
                    ui.set_max_height(avail.y - 34.0);
                    ScrollArea::vertical()
                        .id_salt("vyron-journal-day")
                        .auto_shrink([false, false])
                        .max_height(avail.y - 34.0)
                        .show(ui, |ui| {
                            detail(
                                ui,
                                &shown,
                                state.days.is_empty(),
                                &tz,
                                t,
                                colors,
                                &mut asked,
                            );
                            if day == today {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let field = ui.add(
                                        egui::TextEdit::singleline(&mut state.note)
                                            .hint_text(t.jn_note_hint)
                                            .desired_width(ui.available_width() - 130.0),
                                    );
                                    let enter = field.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if ui.button(t.jn_add_note).clicked() || enter {
                                        asked.note = true;
                                    }
                                });
                            }
                        });
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    let text = standup(t, &state.days, day, today);
                    Frame::new()
                        .fill(colors.background)
                        .corner_radius(8)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(t.jn_standup).strong());
                            ui.label(
                                RichText::new(t.jn_standup_intro)
                                    .size(11.5)
                                    .color(colors.text_muted),
                            );
                            ui.add_space(6.0);
                            ScrollArea::vertical()
                                .id_salt("vyron-journal-standup")
                                .max_height(avail.y - 150.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&text).monospace().size(12.0),
                                        )
                                        .wrap(),
                                    );
                                });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if ui.button(t.jn_copy).clicked() {
                                    ui.ctx().copy_text(text.clone());
                                    asked.copied = true;
                                }
                                if ui.button(t.jn_copy_week).clicked() {
                                    ui.ctx().copy_text(week(t, &state.days, day));
                                    asked.copied = true;
                                }
                            });
                        });
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if can_record {
                    let mut record = !paused;
                    if ui.checkbox(&mut record, t.jn_record).changed() {
                        asked.pause = Some(!record);
                    }
                    if paused {
                        ui.label(RichText::new(t.jn_paused).size(11.5).color(colors.warning));
                    }
                    let label = if state.forget_armed {
                        t.jn_forget_sure
                    } else {
                        t.jn_forget
                    };
                    let button =
                        egui::Button::new(RichText::new(label).color(if state.forget_armed {
                            colors.error
                        } else {
                            colors.text
                        }));
                    if ui.add(button).clicked() {
                        if state.forget_armed {
                            asked.forget = true;
                        } else {
                            state.forget_armed = true;
                        }
                    }
                }
                if state.reading() {
                    vyron_panel::spinner::spinner(ui);
                }
            });
        },
    );
    if asked.copied {
        host.say(Level::Info, t.jn_copied.to_owned());
    }
    if header.refresh {
        me.read_journal(host);
    }
    if let Some(p) = asked.pause {
        host.set_journal_paused(p);
    }
    if asked.note {
        me.add_note(host);
    }
    if asked.forget {
        me.forget_journal(host);
    }
    if let Some(path) = asked.open {
        me.open = false;
        host.open_path(path);
    } else if header.close {
        me.open = false;
        closed = true;
    }
    closed
}

/// The last weeks, a bar a day: its time of editing, a dot per commit.
/// Returns the day clicked.
fn strip(
    ui: &mut Ui,
    days: &BTreeMap<Date, Day>,
    today: Date,
    selected: Date,
    t: &Strings,
    colors: &Palette,
) -> Option<Date> {
    let first = today.checked_sub((SHOWN_DAYS - 1).days()).unwrap_or(today);
    let height = 92.0;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, colors.background);
    let step = width / SHOWN_DAYS as f32;
    let most = days
        .range(first..)
        .map(|(_, d)| d.minutes)
        .max()
        .unwrap_or(0)
        .max(60) as f32;
    let base = rect.bottom() - 20.0;
    let top = rect.top() + 12.0;
    let mut clicked = None;
    let pointer = response.hover_pos();
    for i in 0..SHOWN_DAYS {
        let Ok(date) = first.checked_add(i.days()) else {
            continue;
        };
        let x = rect.left() + step * (i as f32 + 0.5);
        let column = egui::Rect::from_x_y_ranges(x - step / 2.0..=x + step / 2.0, rect.y_range());
        let day = days.get(&date);
        let minutes = day.map_or(0, |d| d.minutes);
        let commits = day.map_or(0, |d| d.commits.len());
        if date == selected {
            painter.rect_filled(column.shrink2(vec2(1.0, 2.0)), 5.0, colors.selection);
        }
        let h = (base - top - 8.0) * (minutes as f32 / most);
        let colour = if date == today {
            colors.accent
        } else {
            colors.info
        };
        if minutes > 0 {
            let bar = egui::Rect::from_min_max(
                egui::pos2(x - step * 0.28, base - h.max(2.0)),
                egui::pos2(x + step * 0.28, base),
            );
            painter.rect_filled(bar, 3.0, colour);
        } else if day.is_some_and(|d| !d.is_empty()) {
            painter.circle_filled(egui::pos2(x, base - 2.0), 2.0, colour);
        }
        for c in 0..commits.min(5) {
            painter.circle_filled(egui::pos2(x, top + c as f32 * 5.0), 1.8, colors.success);
        }
        let label = if date.weekday() == jiff::civil::Weekday::Monday || i == 0 {
            day_name(t, date)
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_owned()
                + &format!(" {}", date.day())
        } else {
            date.day().to_string()
        };
        painter.text(
            egui::pos2(x, rect.bottom() - 9.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(10.0),
            if date == today {
                colors.accent
            } else {
                colors.text_muted
            },
        );
        if pointer.is_some_and(|p| column.contains(p)) {
            let mut tip = day_name(t, date);
            if minutes > 0 {
                tip.push_str(&format!("\n{} · {}", t.jn_editing, duration(t, minutes)));
            }
            if commits > 0 {
                tip.push_str(&format!("\n{} · {commits}", t.jn_commits));
            }
            response.clone().on_hover_text_at_pointer(tip);
            if response.clicked() {
                clicked = Some(date);
            }
        }
    }
    clicked
}

/// A figure and what it is.
fn tile(ui: &mut Ui, width: f32, label: &str, value: String, colour: Color32, colors: &Palette) {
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
                ui.label(RichText::new(value).size(18.0).strong().color(colour));
            });
        });
}

/// The figures of the day.
fn tiles(ui: &mut Ui, day: &Day, streak: usize, tz: &TimeZone, t: &Strings, colors: &Palette) {
    let width = ((ui.available_width() - 4.0 * 8.0) / 5.0).max(120.0);
    let span = day.span.map_or_else(
        || "—".to_owned(),
        |(a, b)| format!("{} – {}", journal::clock(a, tz), journal::clock(b, tz)),
    );
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tile(
            ui,
            width,
            t.jn_editing,
            duration(t, day.minutes),
            colors.accent,
            colors,
        );
        tile(ui, width, t.jn_span, span, colors.text, colors);
        tile(
            ui,
            width,
            t.jn_commits,
            day.commits.len().to_string(),
            colors.success,
            colors,
        );
        tile(
            ui,
            width,
            t.jn_saves,
            day.saves.to_string(),
            colors.text,
            colors,
        );
        tile(
            ui,
            width,
            t.jn_streak,
            streak.to_string(),
            colors.warning,
            colors,
        );
    });
}

/// A title of a part of the day.
fn heading(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.add_space(6.0);
    ui.label(
        RichText::new(text)
            .size(12.0)
            .strong()
            .color(colors.text_muted),
    );
}

/// How a task ended: the whole for one run, else how many times each way.
fn ends(t: &Strings, ends: &[&Known], colors: &Palette) -> Vec<(String, egui::Color32)> {
    let word = |known: &Known| match known {
        Known::Untold => None,
        Known::NoEnd => Some((t.jn_no_end, colors.text_muted)),
        Known::End(end) => Some(match end.how {
            How::Succeeded => (t.tend_ok, colors.success),
            How::Failed => (t.tend_failed, colors.error),
            How::Stopped => (t.tend_stopped, colors.warning),
        }),
    };
    if let [Known::End(end)] = ends {
        let took = run_duration(t, Duration::from_millis(end.took));
        let said = match (end.how, end.code) {
            (How::Succeeded, _) => fill(t.tend_ok_in, &[&took]),
            (How::Failed, Some(code)) => fill(t.tend_failed_code, &[&code, &took]),
            (How::Failed, None) => fill(t.tend_failed_after, &[&took]),
            (How::Stopped, _) => fill(t.tend_stopped_after, &[&took]),
        };
        let color = word(ends[0]).map_or(colors.text, |(_, color)| color);
        return vec![(said, color)];
    }
    let mut out: Vec<(&str, egui::Color32, usize)> = Vec::new();
    for (word, color) in ends.iter().filter_map(|known| word(known)) {
        match out.iter_mut().find(|(known, ..)| *known == word) {
            Some((.., n)) => *n += 1,
            None => out.push((word, color, 1)),
        }
    }
    let alone = ends.len() == 1;
    let said = |word: &str, n| {
        if alone {
            word.to_owned()
        } else {
            format!("{word} ×{n}")
        }
    };
    out.into_iter()
        .map(|(word, color, n)| (said(word, n), color))
        .collect()
}

/// What the day held: its projects, files, commits, tasks and notes.
fn detail(
    ui: &mut Ui,
    day: &Day,
    nothing: bool,
    tz: &TimeZone,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.label(RichText::new(day_name(t, day.date)).size(15.0).strong());
    if day.is_empty() {
        ui.add_space(6.0);
        let text = if nothing {
            t.jn_nothing
        } else {
            t.jn_empty_day
        };
        ui.label(RichText::new(text).color(colors.text_muted));
        return;
    }
    if day.projects.len() > 1 {
        heading(ui, t.jn_projects, colors);
        for (p, m) in &day.projects {
            let name = if p.is_empty() {
                "—".to_owned()
            } else {
                journal::project_name(p)
            };
            ui.horizontal(|ui| {
                chip(ui, &name, colors.info, colors);
                ui.label(RichText::new(duration(t, *m)).color(colors.text_muted));
            });
        }
    }
    if !day.files.is_empty() {
        heading(ui, t.jn_files, colors);
        let most = day.files.first().map_or(1, |f| f.minutes.max(1)) as f32;
        for f in day.files.iter().take(15) {
            ui.horizontal(|ui| {
                let (bar, _) = ui.allocate_exact_size(vec2(60.0, 8.0), Sense::hover());
                ui.painter().rect_filled(bar, 3.0, colors.background);
                let filled = egui::Rect::from_min_size(
                    bar.min,
                    vec2(
                        bar.width() * (f.minutes as f32 / most).max(0.05),
                        bar.height(),
                    ),
                );
                ui.painter().rect_filled(filled, 3.0, colors.accent);
                let path = if f.project.is_empty() {
                    PathBuf::from(&f.file)
                } else {
                    Path::new(&f.project).join(&f.file)
                };
                let link = ui
                    .add(
                        egui::Label::new(
                            RichText::new(vyron_core::process::unmarked_text(&f.file))
                                .monospace()
                                .size(12.0)
                                .color(colors.accent),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if link.clicked() && path.is_file() {
                    asked.open = Some(path);
                }
                ui.label(
                    RichText::new(duration(t, f.minutes.max(1)))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            });
        }
    }
    if !day.commits.is_empty() {
        heading(ui, t.jn_commits, colors);
        let several = day.projects.len() > 1
            || day
                .commits
                .iter()
                .map(|c| c.project.as_str())
                .collect::<BTreeSet<_>>()
                .len()
                > 1;
        for c in &day.commits {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(journal::clock(c.at, tz))
                        .monospace()
                        .size(12.0)
                        .color(colors.text_muted),
                );
                ui.label(
                    RichText::new(&c.hash)
                        .monospace()
                        .size(12.0)
                        .color(colors.success),
                );
                ui.add(egui::Label::new(RichText::new(&c.subject).size(12.5)).truncate());
                if several {
                    chip(ui, &journal::project_name(&c.project), colors.info, colors);
                }
            });
        }
    }
    let tasks = day.task_counts();
    if !tasks.is_empty() {
        heading(ui, t.jn_tasks, colors);
        for (task, n) in tasks {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&task).monospace().size(12.0));
                if n > 1 {
                    ui.label(
                        RichText::new(format!("×{n}"))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
                for (said, color) in ends(t, &day.ends_of(&task), colors) {
                    ui.label(RichText::new(said).size(12.0).color(color));
                }
            });
        }
    }
    if !day.notes.is_empty() {
        heading(ui, t.jn_notes, colors);
        for (at, note) in &day.notes {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(journal::clock(*at, tz))
                        .monospace()
                        .size(12.0)
                        .color(colors.text_muted),
                );
                ui.label(RichText::new(note).size(12.5));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use jiff::civil::date;
    use vyron_panel::fake::Fake;

    fn t() -> &'static Strings {
        vyron_core::i18n::Locale::En.strings()
    }

    #[test]
    fn says_how_long() {
        assert_eq!(duration(t(), 0), "0 min");
        assert_eq!(duration(t(), 45), "45 min");
        assert_eq!(duration(t(), 185), "3 h 05");
        assert_eq!(day_name(t(), date(2026, 12, 3)), "Thu 2026-12-03");
    }

    #[test]
    fn makes_a_standup_and_a_week() {
        let commit = |d: i8, subject: &str| Commit {
            at: journal::start_of(date(2026, 12, d), &TimeZone::UTC) + 36_000,
            project: "/work/shop".into(),
            hash: format!("h{d}"),
            subject: subject.into(),
        };
        let note = |d: i8, text: &str| Event {
            at: journal::start_of(date(2026, 12, d), &TimeZone::UTC) + 40_000,
            kind: Kind::Note,
            project: String::new(),
            file: String::new(),
            text: text.into(),
            run: String::new(),
            end: None,
        };
        let edit = |d: i8, m: i64| Event {
            at: journal::start_of(date(2026, 12, d), &TimeZone::UTC) + 30_000 + m * 60,
            kind: Kind::Edit,
            project: "/work/shop".into(),
            file: "src/login.rs".into(),
            text: String::new(),
            run: String::new(),
            end: None,
        };
        let mut events: Vec<Event> = (0..65).map(|m| edit(3, m)).collect();
        events.push(note(7, "Review the cart"));
        let days = journal::days(&events, &[commit(3, "Fix the login")], &TimeZone::UTC);
        let text = standup(t(), &days, date(2026, 12, 7), date(2026, 12, 7));
        assert_eq!(
            text,
            "**Last time (Thu 2026-12-03)**\n- Fix the login\n- Worked on: login.rs (1 h 05)\n\n**Today**\n- Review the cart\n"
        );
        let text = week(t(), &days, date(2026, 12, 3));
        assert!(
            text.starts_with("## Week of Mon 2026-11-30 — 1 h 05\n"),
            "{text}"
        );
        assert!(text.contains("### Thu 2026-12-03 — 1 h 05\n- Fix the login (shop)\n"));
        assert!(!text.contains("Review the cart"), "another week");
    }

    /// Runs git in a repository of the test, at this time.
    fn git(folder: &Folder, at: i64, args: &[&str]) {
        let out = std::process::Command::new("git")
            .current_dir(&folder.0)
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_AUTHOR_DATE", format!("{at} +0000"))
            .env("GIT_COMMITTER_DATE", format!("{at} +0000"))
            .output()
            .expect("git runs");
        assert!(out.status.success(), "{out:?}");
    }

    #[test]
    fn a_day_shows_its_files_commits_and_tasks_and_opens_a_file() {
        let folder = Folder::with(&[("src/login.rs", "fn login() {}\n")]);
        let private = Folder::with(&[]);
        let tz = TimeZone::system();
        let yesterday = today(&tz).yesterday().unwrap();
        let at = |hour: i8, minute: i8| {
            let time = yesterday.at(hour, minute, 0, 0);
            let time = time.to_zoned_datetime(tz.clone()).unwrap();
            time.timestamp().as_second()
        };
        let login = Path::new("src").join("login.rs").display().to_string();
        let journal = Journal::new(private.0.join("journal"));
        let write = |at: i64, kind: Kind, file: &str, text: &str| {
            let event = Event {
                at,
                kind,
                project: folder.0.to_string_lossy().into_owned(),
                file: file.into(),
                text: text.into(),
                run: String::new(),
                end: None,
            };
            journal.append(&event).unwrap();
        };
        for minute in 0..65 {
            write(at(9, 0) + minute * 60, Kind::Edit, &login, "");
        }
        write(at(10, 4), Kind::Save, &login, "");
        write(at(10, 10), Kind::Task, "", "cargo test");
        write(at(10, 20), Kind::Task, "", "cargo test");
        // Two whose ends are known, and one that no line says the end of.
        let run = |minute: i8, text: &str, run: &str, end: Option<(How, Option<i32>)>| {
            let line = |kind, end| Event {
                run: run.into(),
                end,
                at: at(10, minute),
                ..Event::now(kind, "", "", text)
            };
            journal.append(&line(Kind::Task, None)).unwrap();
            if let Some((how, code)) = end {
                let took = 2_000;
                let end = Some(journal::End { how, code, took });
                journal.append(&line(Kind::Ended, end)).unwrap();
            }
        };
        run(30, "cargo build", "a", Some((How::Failed, Some(101))));
        run(31, "cargo fmt", "b", Some((How::Succeeded, None)));
        run(32, "cargo fmt", "c", Some((How::Failed, Some(1))));
        run(33, "cargo fmt", "d", Some((How::Succeeded, None)));
        run(34, "cargo run", "e", None);
        git(&folder, at(11, 30), &["init", "-q"]);
        // The tool looks for the commits of the person the repository knows.
        git(
            &folder,
            at(11, 30),
            &["config", "user.email", "nora@example.com"],
        );
        git(&folder, at(11, 30), &["add", "-A"]);
        git(&folder, at(11, 30), &["commit", "-qm", "Fix the login"]);

        let mut host = Fake::on(&folder.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<WorkJournalState>::open(host);
        stage.wait(|p| !p.view.reading());
        // Today is empty; the stand-up tells the day before.
        stage.assert_shows(&[
            "Nothing written down that day.",
            &format!(
                "**Last time ({})**\n- Fix the login\n- Worked on: login.rs (1 h 05)\n- Ran: cargo fmt ×3, cargo test ×2, cargo build\n\n**Today**\n",
                day_name(t(), yesterday)
            ),
        ]);

        // The day before, by its place in the line of the days.
        let monday = yesterday.weekday() == jiff::civil::Weekday::Monday;
        let number = yesterday.day();
        stage.click(&if monday {
            format!("Mon {number}")
        } else {
            number.to_string()
        });
        assert_eq!(stage.view().day(), yesterday);
        let texts = stage.texts().join("\n");
        assert!(
            texts.contains(
                "Editing\n1 h 05\nStart – end\n09:00 – 11:30\nCommits\n1\nSaves\n1\nDays in a row\n1\n"
            ),
            "{texts}"
        );
        assert!(
            texts.contains(&format!("{login}\n1 h 05\n")) && texts.contains("cargo test\n×2\n"),
            "{texts}"
        );
        for shown in [
            "cargo build\nFailed (code 101) after 2.0 s.\n",
            "cargo fmt\n×3\nSucceeded ×2\nFailed ×1\n",
            "cargo run\nRunning or cut short\n",
            "cargo test\n×2\n",
        ] {
            assert!(texts.contains(shown), "{shown}: {texts}");
        }
        stage.click(&login);
        assert_eq!(stage.host().opened, [folder.0.join("src").join("login.rs")]);
        assert!(!stage.view().open);
    }

    #[test]
    fn a_note_is_kept_until_the_journal_is_forgotten() {
        let private = Folder::with(&[]);
        let mut host = Fake::on(&private.0);
        host.kept = Some(private.0.clone());
        let mut stage = Stage::<WorkJournalState>::open(host);
        stage.wait(|p| !p.view.reading());
        stage.assert_shows(&["The journal is empty for now"]);
        stage.write("A note for today", "Ask about the cart");
        stage.click("Add the note");
        stage.wait(|p| !p.view.reading());
        stage.assert_shows(&["Ask about the cart", "**Today**\n- Ask about the cart\n"]);
        let texts = stage.texts().join("\n");
        assert!(texts.contains("Days in a row\n1\n"), "{texts}");
        let now = jiff::Timestamp::now().as_second();
        let kept = Journal::new(private.0.join("journal")).read(now - 86_400, now);
        let kept: Vec<&str> = kept.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(kept, ["Ask about the cart"]);

        // Asked twice before anything is lost.
        stage.click("Forget everything");
        assert!(private.0.join("journal").exists());
        stage.click("Click again to erase it all");
        stage.wait(|p| !p.view.reading());
        assert!(!private.0.join("journal").exists());
        stage.assert_hides(&["Ask about the cart"]);
        stage.assert_shows(&["The journal is empty for now"]);
    }

    #[test]
    fn a_note_being_written_stays_with_its_project() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        let private = Folder::with(&[]);
        let mut stage = Stage::<WorkJournalState>::open(Fake {
            kept: Some(private.0.clone()),
            ..Fake::on(&first.0)
        });
        stage.wait(|p| !p.view.reading());
        stage.write("A note for today", "Ask about the cart");
        stage.goes_to(Some(&second.0));
        assert_eq!(stage.view().note, "");
        stage.wait(|p| !p.view.reading());
        stage.goes_to(Some(&first.0));
        assert_eq!(stage.view().note, "Ask about the cart");
        stage.wait(|p| !p.view.reading());
        stage.click("Add the note");
        let now = jiff::Timestamp::now().as_second();
        let kept = Journal::new(private.0.join("journal")).read(now - 86_400, now + 60);
        let project = first.0.to_string_lossy();
        assert_eq!((kept.len(), &*kept[0].project), (1, &*project));
    }
}
