//! What a command took from one state of the code to the next: what is said
//! of the last one, and the times of each.

use super::{Action, ObservatoryState};
use super::{Change, Compared, Level, State, Taken, What};
use super::{Color32, Palette, RichText, ScrollArea, Sense, Strings, Stroke, Ui};
use super::{Duration, duration, fill, mix, speeds, vec2};
use egui::Pos2;
use std::collections::HashMap;

/// The most states shown.
const MOST: usize = 30;

/// The states a command ran in, compared once and not at each frame.
#[derive(Default)]
pub(super) struct Compare {
    /// The command, and how many runs were kept then.
    pub(super) command: String,
    runs: usize,
    pub(super) states: Vec<State>,
    found: Option<Compared>,
    /// The last run of the command has a state that cannot be told.
    unknown: bool,
}

impl Compare {
    /// Compares the runs of a command, when it was not done yet.
    pub(super) fn of(&mut self, command: &str, taken: &[Taken]) {
        if self.command == command && self.runs == taken.len() {
            return;
        }
        let states = speeds::states(taken, command);
        let named = speeds::named(command);
        let last = taken.iter().rev().find(|run| run.command == named);
        *self = Compare {
            command: command.to_owned(),
            runs: taken.len(),
            found: speeds::compare(&states),
            unknown: last.is_some_and(|run| run.state.is_empty()),
            states,
        };
    }
}

/// How a state of the code is called: its commit, what it does.
fn name(state: &State, subjects: &HashMap<String, String>, t: &Strings) -> String {
    let commit = state.commit();
    let commit = match subjects.get(commit) {
        Some(subject) => format!("{commit} ({subject})"),
        None => commit.to_owned(),
    };
    match state.changed() {
        true => fill(t.po_uncommitted, &[&commit]),
        false => commit,
    }
}

/// A figure, as it is shown.
fn figure(what: What, value: u64, t: &Strings) -> String {
    match what {
        What::Time => duration(t, Duration::from_micros(value)),
        What::Memory => t.size(value),
    }
}

/// What the status bar tells when a command became slower, or takes more
/// memory, since another state of the code.
pub(super) fn slowed(
    command: &str,
    taken: &[Taken],
    subjects: &HashMap<String, String>,
    t: &Strings,
) -> Option<(Level, String)> {
    let states = speeds::states(taken, command);
    let Some(Compared::Changed(changes)) = speeds::compare(&states) else {
        return None;
    };
    let worst = changes.iter().find(|change| change.is_worse())?;
    let text = match worst.what {
        What::Time => t.po_slowed,
        What::Memory => t.po_grown,
    };
    let since = name(&states[worst.since], subjects, t);
    let text = fill(text, &[&command, &worst.part(), &since]);
    Some((Level::Warn, text))
}

fn told(change: &Change, now: &str, since: &str, t: &Strings) -> String {
    let text = match (change.what, change.is_worse()) {
        (What::Time, true) => t.po_slower,
        (What::Time, false) => t.po_faster,
        (What::Memory, true) => t.po_heavier,
        (What::Memory, false) => t.po_lighter,
    };
    let [value, before] = [change.now, change.before].map(|v| figure(change.what, v, t));
    fill(text, &[&now, &change.part().abs(), &since, &value, &before])
}

/// What is known of the last state the command ran in.
pub(super) fn verdict(
    ui: &mut Ui,
    state: &ObservatoryState,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let compare = &state.compare;
    let mut lines: Vec<(String, Color32)> = Vec::new();
    let mut worse = false;
    if compare.unknown {
        lines.push((t.po_no_state.to_owned(), colors.text_muted));
    } else if let (Some(found), Some(last)) = (&compare.found, compare.states.last()) {
        let called = |at: usize| name(&compare.states[at], &state.subjects, t);
        let now = name(last, &state.subjects, t);
        match found {
            Compared::TooFew(missing) => {
                let text = fill(t.po_too_few, &[&now, missing]);
                lines.push((text, colors.text_muted));
            }
            Compared::Alone => lines.push((fill(t.po_alone, &[&now]), colors.text_muted)),
            Compared::Alike(since) => {
                let text = fill(t.po_alike, &[&now, &called(*since)]);
                lines.push((text, colors.success));
            }
            Compared::Changed(changes) => {
                worse = changes.iter().any(Change::is_worse);
                lines.extend(changes.iter().map(|change| {
                    let color = match change.is_worse() {
                        true => colors.error,
                        false => colors.success,
                    };
                    (told(change, &now, &called(change.since), t), color)
                }));
            }
        }
    }
    let mut action = None;
    for (at, (text, color)) in lines.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(text).size(12.0).color(*color));
            if at == 0 && worse {
                let meant = ui.small_button(t.po_meant).on_hover_text(t.po_meant_help);
                if meant.clicked() {
                    action = Some(Action::Meant);
                }
            }
        });
        ui.add_space(4.0);
    }
    action
}

/// The states the command ran in, the last one first.
pub(super) fn show(
    ui: &mut Ui,
    state: &mut ObservatoryState,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let states = &state.compare.states;
    let worse = match &state.compare.found {
        Some(Compared::Changed(changes)) => changes.iter().any(Change::is_worse),
        _ => false,
    };
    let longest = states.iter().filter_map(|s| s.times.last()).max();
    let longest = longest.copied().unwrap_or(1).max(1) as f32;
    let height = (ui.available_height() - 34.0).max(80.0);
    let wide = (ui.available_width() * 0.42).max(160.0);
    ScrollArea::vertical()
        .id_salt("po-over-time")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("po-states")
                .num_columns(5)
                .spacing([16.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    for title in [t.po_state, t.po_counted, t.po_middle, "", t.po_memory_chart] {
                        ui.label(RichText::new(title).size(11.0).color(colors.text_muted));
                    }
                    ui.end_row();
                    let now = jiff::Timestamp::now().as_second();
                    for (at, one) in states.iter().enumerate().rev().take(MOST) {
                        let last = at + 1 == states.len();
                        let called = name(one, &state.subjects, t);
                        ui.scope(|ui| {
                            ui.set_max_width(wide);
                            let text = RichText::new(&called).size(12.0);
                            let text = if last { text.strong() } else { text };
                            let ago = vyron_panel::ago(t, now - one.at);
                            ui.add(egui::Label::new(text).truncate())
                                .on_hover_text(format!("{called}\n{ago}"));
                        });
                        ui.label(RichText::new(one.times.len().to_string()).size(12.0));
                        let middle = |values: &[u64]| speeds::middle(values);
                        let time = middle(&one.times).map(|v| figure(What::Time, v, t));
                        ui.label(RichText::new(time.as_deref().unwrap_or("—")).size(12.0));
                        let color = match last && worse {
                            true => colors.error,
                            false => colors.accent,
                        };
                        spread(ui, &one.times, longest, color, t, colors);
                        let memory = middle(&one.memory).map(|v| figure(What::Memory, v, t));
                        ui.label(RichText::new(memory.as_deref().unwrap_or("—")).size(12.0));
                        ui.end_row();
                    }
                });
        });
    ui.add_space(6.0);
    let sure = state.clearing;
    let label = if sure { t.tr_clear_sure } else { t.tr_clear };
    if ui.small_button(label).clicked() {
        state.clearing = !sure;
        return sure.then_some(Action::Clear);
    }
    None
}

/// The times of a state on the scale of all: from the shortest to the
/// longest, and the one in the middle.
fn spread(ui: &mut Ui, times: &[u64], longest: f32, color: Color32, t: &Strings, colors: &Palette) {
    let (rect, response) = ui.allocate_exact_size(vec2(220.0, 14.0), Sense::hover());
    let y = rect.center().y;
    let x = |time: u64| rect.left() + 4.0 + (rect.width() - 8.0) * time as f32 / longest;
    let painter = ui.painter_at(rect);
    let line = |from: f32, to: f32, stroke: Stroke| {
        painter.line_segment([Pos2::new(from, y), Pos2::new(to, y)], stroke);
    };
    line(rect.left(), rect.right(), Stroke::new(1.0, colors.border));
    let (Some(least), Some(most)) = (times.first(), times.last()) else {
        return;
    };
    let faded = mix(colors.surface, color, 0.5);
    line(x(*least), x(*most), Stroke::new(3.0, faded));
    if let Some(middle) = speeds::middle(times) {
        painter.circle_filled(Pos2::new(x(middle), y), 4.0, color);
    }
    let [least, most] = [*least, *most].map(|time| figure(What::Time, time, t));
    response.on_hover_text(fill(t.po_spread, &[&least, &most]));
}
