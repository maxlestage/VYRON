//! Two solutions of the same mission, side by side: what each changes, what
//! its tests say, the health of the project with it, what it cost. The person
//! keeps one; the other is refused.

use crate::agent::fold;
use crate::ai::{Turn, money};
use crate::brought;
use crate::changes::{Fate, FileChange};
use crate::health::words;
use crate::mission;
use egui::{Button, Color32, Frame, Label, Margin, RichText, Ui};
use std::time::Duration;
use vyron_agent::solutions::{Doing, Part, Tried, Trouble};
use vyron_agent::verdict::Proof;
use vyron_agent::{Permit, Spent};
use vyron_ai::{Price, Role};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::task::Task;
use vyron_understand::health::Kind;
use vyron_understand::test_radar::{Outcome, Run};

/// The most tests named under the table.
const NAMED: usize = 5;

/// What came of both, or None once stopped.
pub type Both = Option<[Result<Tried, Trouble>; 2]>;

/// The comparison of the two solutions on screen.
pub struct Comparison {
    /// What the two turns share: see [`Turn::solution`].
    pub id: u64,
    /// The command of the tests, when the project has some.
    pub command: Option<String>,
    /// A wall is put up around them.
    pub walled: bool,
    /// The work: what it does, and at its end what came of it; what is tried,
    /// and the leave to run it. Forgetting it stops it.
    pub work: Option<(Task<Both, Doing>, Tick, Permit)>,
    /// What it does now.
    pub doing: Option<Doing>,
    /// What came of it, and what was tried: the pieces accepted then.
    pub tried: Option<([Result<Tried, Trouble>; 2], Tick)>,
    /// The work stopped unexpectedly.
    pub lost: bool,
    /// The last lines of the tests of each are shown.
    open: [bool; 2],
}

/// The pieces the person accepts of each file of both solutions.
pub type Tick = [Vec<(String, Vec<bool>)>; 2];

impl Comparison {
    /// Nothing tried yet.
    pub fn new(id: u64, command: Option<String>, walled: bool) -> Comparison {
        Comparison {
            id,
            command,
            walled,
            work: None,
            doing: None,
            tried: None,
            lost: false,
            open: [false; 2],
        }
    }
}

/// What a click asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Another solution of the mission of this turn.
    Another(usize),
    /// Try both.
    Try,
    /// Stop trying.
    Stop,
    /// Keep the first or the second one, by its turn, and refuse the other.
    Keep {
        /// The turn of the one kept.
        kept: usize,
        /// The turn of the other.
        other: usize,
    },
}

/// What can be done now.
#[derive(Debug, Clone, Copy, Default)]
pub struct May {
    /// The project is open, and no agent is at work.
    pub act: bool,
    /// What the project holds may run.
    pub run: bool,
}

/// The files a mission changed, once it is over.
fn files(turn: &Turn) -> &[FileChange] {
    if let Some(run) = turn.run.as_deref().filter(|run| !run.running()) {
        return &run.files;
    }
    let end = turn.external.as_deref().and_then(|run| run.end.as_ref());
    end.map_or(&[], |end| &end.files)
}

/// Whether what a mission proposes waits, none of it being in the project.
fn waits(turn: &Turn) -> bool {
    let files = files(turn);
    let aside = |f: &FileChange| f.undecided() || *f.fate() == Fate::Refused;
    files.iter().any(FileChange::undecided) && files.iter().all(aside)
}

/// The two last solutions of the same mission that both wait, by their turns.
pub fn pair(turns: &[Turn]) -> Option<[usize; 2]> {
    let waiting = |i: &usize| turns[*i].solution.is_some() && waits(&turns[*i]);
    let mut from_last = (0..turns.len()).rev().filter(waiting);
    let last = from_last.next()?;
    let first = from_last.find(|i| turns[*i].solution == turns[last].solution)?;
    Some([first, last])
}

/// The mission that another solution can be asked of: the last one, when its
/// changes wait and have no other beside them. A solution that came to
/// nothing leaves the place to another.
pub fn alone(turns: &[Turn]) -> Option<usize> {
    if pair(turns).is_some() {
        return None;
    }
    let mut answers = (0..turns.len()).rev();
    let place = answers.find(|i| waits(&turns[*i]))?;
    let mut after = turns[place + 1..].iter();
    let id = turns[place].solution;
    let other = |turn: &Turn| turn.role == Role::User || (id.is_some() && turn.solution == id);
    after.all(other).then_some(place)
}

/// What the person would write of a solution now.
pub fn parts(turn: &Turn) -> Vec<Part> {
    let wanted = files(turn).iter().filter(|f| f.undecided());
    wanted.map(FileChange::part).collect()
}

/// The pieces accepted now of the two solutions at these turns.
pub fn ticked(turns: &[Turn], pair: [usize; 2]) -> Tick {
    pair.map(|i| {
        let wanted = files(&turns[i]).iter().filter(|f| f.undecided());
        wanted
            .map(|f| (f.path().to_owned(), f.accepted()))
            .collect()
    })
}

/// Whether the solution of this turn is being written.
pub fn is_writing(turn: &Turn) -> bool {
    let own = turn.run.as_deref().is_some_and(|run| run.writing.is_some());
    let external = turn.external.as_deref();
    own || external.is_some_and(|run| run.writing.is_some() || run.checking.is_some())
}

/// Whether the solution of this turn is in the project, with nothing of it
/// left to decide.
pub fn is_written(turn: &Turn) -> bool {
    let files = files(turn);
    let there = |f: &FileChange| matches!(f.fate(), Fate::Open | Fate::Kept);
    files.iter().any(there) && !files.iter().any(FileChange::at_stake)
}

/// A solution, as the table tells it.
struct Side {
    name: String,
    files: usize,
    lines: (usize, usize),
    proof: Option<Proof>,
    time: Option<Duration>,
    cost: String,
}

impl Side {
    fn of(turn: &Turn, price: Option<Price>, t: &Strings) -> Side {
        let wanted = files(turn).iter().filter(|f| f.undecided());
        let mut side = Side {
            name: t.agent.to_owned(),
            files: 0,
            lines: (0, 0),
            proof: None,
            time: None,
            cost: "—".to_owned(),
        };
        for file in wanted {
            let (added, removed) = file.lines();
            side.files += 1;
            side.lines.0 += added;
            side.lines.1 += removed;
        }
        if let Some(run) = turn.run.as_deref() {
            if !turn.model.is_empty() {
                side.name.clone_from(&turn.model);
            }
            side.proof = run.verdict.as_ref().map(|v| v.proof);
            side.time = Some(run.spent.time);
            if let Some((sent, received, _)) = turn.usage {
                let tokens = t.count((sent + received) as usize);
                side.cost = match price {
                    Some(price) => money(price.cost(sent, received), t),
                    None => fill(t.so_tokens, &[&tokens]),
                };
            }
        } else if let Some(run) = turn.external.as_deref() {
            side.name.clone_from(&run.name);
            side.proof = (run.end.as_ref())
                .and_then(|end| end.verdict.as_ref())
                .map(|v| v.proof);
            side.time = run.took;
        }
        side
    }
}

/// The button under a mission whose changes wait: another solution.
pub fn another(ui: &mut Ui, turn: usize, may: May, t: &Strings) -> Option<Asked> {
    let text = format!("{}  {}", icons::SPARKLE, t.so_another);
    let button = ui.add_enabled(may.act, Button::new(text));
    let clicked = button.on_hover_text(t.so_another_hint).clicked();
    clicked.then_some(Asked::Another(turn))
}

/// The two solutions, side by side, and what can be done of them.
pub fn show(
    ui: &mut Ui,
    turns: &[Turn],
    (pair, prices): ([usize; 2], [Option<Price>; 2]),
    state: &mut Comparison,
    may: May,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let mut asked = None;
    let sides = [0, 1].map(|i| Side::of(&turns[pair[i]], prices[i], t));
    // What was tried is not what is ticked any more.
    if (state.tried.as_ref()).is_some_and(|(_, tick)| *tick != ticked(turns, pair)) {
        state.tried = None;
    }
    let Comparison {
        tried, open, doing, ..
    } = state;
    let came = tried.as_ref().map(|(both, _)| both);
    Frame::new()
        .fill(colors.surface_alt)
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let title = format!("{}  {}", icons::SPLIT, t.so_title);
            ui.label(RichText::new(title).strong().size(13.0));
            ui.scope(|ui| table(ui, &sides, came, t, colors));
            if let Some(both) = came {
                for (i, one) in both.iter().enumerate() {
                    under(ui, i, one, &mut open[i], t, colors);
                }
            }
            if state.lost {
                let text = fill(t.task_lost, &[&t.so_title]);
                line(ui, format!("{}  {text}", icons::ERROR), colors.error);
            }
            ui.add_space(4.0);
            if state.work.is_some() {
                asked = working(ui, *doing, t, colors);
            } else if came.is_none() {
                asked = to_try(ui, state.command.as_deref(), state.walled, may, t, colors);
            }
            ui.horizontal_wrapped(|ui| {
                for (i, kept) in pair.into_iter().enumerate() {
                    let text = format!("{}  {}", icons::CHECK, fill(t.so_keep, &[&(i + 1)]));
                    let button = ui.add_enabled(may.act, Button::new(text));
                    if button.on_hover_text(t.so_keep_hint).clicked() {
                        let other = pair[1 - i];
                        asked = Some(Asked::Keep { kept, other });
                    }
                }
            });
        });
    asked
}

fn line(ui: &mut Ui, text: String, color: Color32) {
    ui.add(Label::new(RichText::new(text).size(12.0).color(color)).wrap());
}

/// The trial under way.
fn working(ui: &mut Ui, doing: Option<Doing>, t: &Strings, colors: &Palette) -> Option<Asked> {
    let text = match doing {
        None => t.so_copying.to_owned(),
        Some(Doing::Solution(i)) => fill(t.so_testing, &[&(i + 1)]),
        Some(Doing::Project) => t.so_testing_project.to_owned(),
    };
    let mut asked = None;
    ui.horizontal_wrapped(|ui| {
        vyron_panel::spinner::spinner(ui);
        ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
        if ui.button(t.tr_stop).clicked() {
            asked = Some(Asked::Stop);
        }
    });
    asked
}

/// What trying both does, and the button for it.
fn to_try(
    ui: &mut Ui,
    command: Option<&str>,
    walled: bool,
    may: May,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let label = match command {
        Some(command) => {
            let hint = if walled {
                t.so_try_walled
            } else {
                t.so_try_free
            };
            line(ui, hint.to_owned(), colors.text_muted);
            ui.add(Label::new(RichText::new(command).monospace().size(11.5)).wrap());
            if !may.run {
                line(ui, t.agent_held.to_owned(), colors.warning);
            }
            t.so_try
        }
        None => {
            line(ui, t.so_no_tests.to_owned(), colors.text_muted);
            t.so_try_health
        }
    };
    let enabled = may.act && (may.run || command.is_none());
    let text = RichText::new(format!("{}  {label}", icons::BEAKER)).strong();
    let clicked = ui.add_enabled(enabled, Button::new(text)).clicked();
    clicked.then_some(Asked::Try)
}

fn table(
    ui: &mut Ui,
    sides: &[Side; 2],
    came: Option<&[Result<Tried, Trouble>; 2]>,
    t: &Strings,
    colors: &Palette,
) {
    let plain = |text: String| (text, colors.text);
    let mut rows: Vec<(&str, [(String, Color32); 2])> = vec![
        (t.so_files, [0, 1].map(|i| plain(t.count(sides[i].files)))),
        (
            t.so_lines,
            [0, 1].map(|i| {
                let (added, removed) = sides[i].lines;
                plain(format!("+{added} −{removed}"))
            }),
        ),
    ];
    if let Some(both) = came {
        rows.push((t.so_tests, [0, 1].map(|i| tests(&both[i], t, colors))));
        rows.push((t.so_health, [0, 1].map(|i| health(&both[i], t, colors))));
    } else {
        // Before the tests of both: what each mission proved by itself.
        let proofs = [0, 1].map(|i| proof(sides[i].proof, t, colors));
        rows.push((t.so_mission, proofs));
    }
    rows.push((
        t.so_time,
        [0, 1].map(|i| {
            let time = sides[i].time.map(|time| {
                let spent = Spent {
                    time,
                    ..Spent::default()
                };
                mission::so_far(&spent, t)
            });
            plain(time.unwrap_or_else(|| "—".to_owned()))
        }),
    ));
    rows.push((t.so_cost, [0, 1].map(|i| plain(sides[i].cost.clone()))));
    // The names of the rows, then two columns of the same width.
    let named = 76.0;
    let gap = ui.spacing().item_spacing.x;
    let wide = ((ui.available_width() - named - 2.0 * gap) / 2.0).max(60.0);
    let cell = |ui: &mut Ui, width: f32, text: String, color: Color32| {
        let down = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(egui::vec2(width, 0.0), down, |ui| {
            ui.set_width(width);
            ui.add(Label::new(RichText::new(text).size(12.0).color(color)).wrap());
        });
    };
    ui.spacing_mut().item_spacing.y = 4.0;
    let head = [0, 1].map(|i| {
        let one = fill(t.so_one, &[&(i + 1)]);
        plain(format!("{one}\n{}", sides[i].name))
    });
    for (name, both) in std::iter::once(("", head)).chain(rows) {
        ui.horizontal_top(|ui| {
            cell(ui, named, name.to_owned(), colors.text_muted);
            for (text, color) in both {
                cell(ui, wide, text, color);
            }
        });
    }
}

/// What the tests seen during the mission prove.
fn proof(proof: Option<Proof>, t: &Strings, colors: &Palette) -> (String, Color32) {
    match proof {
        Some(Proof::Passed) => (t.so_proved.to_owned(), colors.success),
        Some(Proof::Failing) => (t.vd_failing.to_owned(), colors.error),
        _ => (t.so_not_proved.to_owned(), colors.warning),
    }
}

fn tests(one: &Result<Tried, Trouble>, t: &Strings, colors: &Palette) -> (String, Color32) {
    let Ok(tried) = one else {
        return ("—".to_owned(), colors.text_muted);
    };
    let Some(tests) = &tried.tests else {
        return (t.so_none.to_owned(), colors.text_muted);
    };
    let count = |outcome| t.count(tests.run.count(outcome));
    let failed = tests.run.count(Outcome::Failed);
    if tests.passed {
        (
            fill(t.so_passed, &[&count(Outcome::Passed)]),
            colors.success,
        )
    } else if tests.late {
        (t.so_late.to_owned(), colors.error)
    } else if failed == 0 {
        (t.so_not_finished.to_owned(), colors.error)
    } else {
        (fill(t.so_failed, &[&count(Outcome::Failed)]), colors.error)
    }
}

fn health(one: &Result<Tried, Trouble>, t: &Strings, colors: &Palette) -> (String, Color32) {
    match one.as_ref().map(|tried| tried.health) {
        Err(_) => ("—".to_owned(), colors.text_muted),
        Ok(0) => (t.so_same.to_owned(), colors.text),
        Ok(more @ 1..) => (fill(t.so_points, &[&format!("+{more}")]), colors.success),
        Ok(less) => {
            let less = format!("−{}", less.unsigned_abs());
            (fill(t.so_points, &[&less]), colors.error)
        }
    }
}

/// What the table does not say of a solution: the tests it breaks by their
/// names, what it adds to do, why it could not be tried.
fn under(
    ui: &mut Ui,
    place: usize,
    one: &Result<Tried, Trouble>,
    open: &mut bool,
    t: &Strings,
    colors: &Palette,
) {
    let n = place + 1;
    let tried = match one {
        Ok(tried) => tried,
        Err(why) => {
            let why = match why {
                Trouble::NoCopy(problem) => brought::no_copy(problem, t),
                Trouble::Moved(file) => fill(t.so_moved, &[&n, file]),
                Trouble::NotWritten(file, why) => {
                    fill(t.so_not_written, &[&n, file, &t.plain(why)])
                }
                Trouble::NotRun(why) => fill(t.so_not_run, &[&n, &t.plain(why)]),
            };
            return line(ui, format!("{}  {why}", icons::WARNING), colors.warning);
        }
    };
    if let Some(tests) = &tried.tests {
        if !tests.broken.is_empty() {
            let mut names = tests.broken[..tests.broken.len().min(NAMED)].join(", ");
            if tests.broken.len() > NAMED {
                names.push_str(&format!(" +{}", tests.broken.len() - NAMED));
            }
            let text = fill(t.so_breaks, &[&n, &names]);
            line(ui, format!("{}  {text}", icons::ERROR), colors.error);
        }
        if tests.still > 0 {
            let text = fill(t.so_still, &[&n, &tests.still]);
            line(ui, text, colors.text_muted);
        }
        let said = said(&tests.run);
        if !tests.passed && !said.is_empty() {
            let title = fill(t.so_said, &[&n]);
            fold(ui, open, &title, colors.text_muted, false);
            if *open {
                let said = RichText::new(said).monospace().size(11.0);
                ui.add(Label::new(said.color(colors.text_muted)).wrap());
            }
        }
    }
    // The tests are told above.
    let worse = tried
        .worse
        .iter()
        .filter(|(kind, _)| *kind != Kind::Failing);
    let worse: Vec<String> = worse.map(|(kind, n)| words(*kind, *n, t).0).collect();
    if !worse.is_empty() {
        let text = fill(t.so_adds, &[&n, &worse.join(", ")]);
        line(ui, format!("{}  {text}", icons::WARNING), colors.warning);
    }
}

/// What the tests that fail say, or the end of the output of a run that got
/// to no test.
fn said(run: &Run) -> String {
    let failed = run.results.iter().filter(|r| r.outcome == Outcome::Failed);
    let told = failed.filter(|r| !r.message.trim().is_empty());
    let told = told.take(NAMED);
    let mut said: Vec<String> = told
        .map(|r| format!("{}\n{}", r.name, r.message.trim()))
        .collect();
    if !run.tail.trim().is_empty() {
        said.push(run.tail.trim().to_owned());
    }
    said.join("\n\n")
}

#[cfg(test)]
mod tests;
