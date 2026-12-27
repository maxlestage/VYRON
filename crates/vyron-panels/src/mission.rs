//! The mission of the agent, as the person reads it before it starts: what
//! it has to do, how far it goes by itself, what it may use, and what it may
//! spend before it asks them.

use crate::agent::fold;
use egui::{DragValue, Label, RichText, ScrollArea, Ui};
use std::time::Duration;
use vyron_agent::{Budget, Limit, Spent, steps_for};
use vyron_ai::Level;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::look::Palette;
use vyron_settings::MissionSettings;

/// The limits, in the order they are shown.
const LIMITS: [Limit; 5] = [
    Limit::Steps,
    Limit::Time,
    Limit::Tokens,
    Limit::Files,
    Limit::Commands,
];

/// What a mission may spend: as chosen in the settings, the steps by how much
/// the model thinks unless a number was given.
pub fn budget(chosen: &MissionSettings, level: Level) -> Budget {
    Budget {
        steps: match chosen.steps {
            0 => steps_for(level),
            steps => steps as usize,
        },
        tokens: u64::from(chosen.thousand_tokens) * 1000,
        time: Duration::from_secs(u64::from(chosen.minutes) * 60),
        files: chosen.files as usize,
        commands: chosen.commands as usize,
    }
}

/// The name of a limit.
fn name(limit: Limit, t: &Strings) -> &'static str {
    match limit {
        Limit::Steps => t.mission_steps,
        Limit::Tokens => t.mission_tokens,
        Limit::Time => t.mission_time,
        Limit::Files => t.mission_files,
        Limit::Commands => t.mission_commands,
    }
}

/// Minutes, for the person; less than one is said in seconds.
fn minutes(time: Duration, t: &Strings) -> String {
    match time.as_secs() {
        secs @ 0..60 => fill(t.mission_seconds, &[&secs]),
        secs => fill(t.mission_minutes, &[&t.count((secs / 60) as usize)]),
    }
}

/// How much of a limit there is: none when there is no limit.
fn amount(limit: Limit, budget: &Budget, t: &Strings) -> Option<String> {
    let count = |n: usize| (n > 0).then(|| t.count(n));
    match limit {
        Limit::Steps => count(budget.steps),
        Limit::Tokens => count(budget.tokens as usize),
        Limit::Time => (!budget.time.is_zero()).then(|| minutes(budget.time, t)),
        Limit::Files => count(budget.files),
        Limit::Commands => count(budget.commands),
    }
}

/// A limit with its name: « Steps: 40 ».
pub fn told(limit: Limit, budget: &Budget, t: &Strings) -> Option<String> {
    Some(fill(
        t.mission_line,
        &[&name(limit, t), &amount(limit, budget, t)?],
    ))
}

/// All a mission may spend, in one line.
fn all(budget: &Budget, t: &Strings) -> String {
    let each = LIMITS.iter().filter_map(|l| told(*l, budget, t));
    // A line never starts with the dot between two of them.
    each.collect::<Vec<_>>().join("\u{a0}· ")
}

/// What it spent so far, but for the steps: they are said before.
pub fn so_far(spent: &Spent, t: &Strings) -> String {
    let mut out = minutes(spent.time, t);
    if spent.tokens > 0 {
        let tokens = t.count(spent.tokens as usize);
        out.push_str(&format!(
            " · {}",
            fill(t.mission_line, &[&t.mission_tokens, &tokens])
        ));
    }
    out
}

/// What the person sees of the mission about to start.
pub struct Mission<'a> {
    /// What it has to do, as it is written now.
    pub objective: &'a str,
    /// It proposes its changes, and runs nothing.
    pub review: bool,
    /// The folder is not trusted: nothing runs there.
    pub held: bool,
    /// How much the model thinks.
    pub level: Level,
    /// What the person chose for its limits.
    pub chosen: &'a MissionSettings,
}

/// What the person changes of the mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Whether it proposes its changes, or makes them.
    Review(bool),
    /// Its limits.
    Limits(MissionSettings),
}

/// The mission about to start, under the question: two lines, and all of it
/// once unfolded, that scrolls: the conversation above keeps its place.
pub fn card(
    ui: &mut Ui,
    open: &mut bool,
    mission: &Mission,
    t: &Strings,
    colors: &Palette,
) -> Option<Change> {
    let small = |text: String| RichText::new(text).size(11.0).color(colors.text_muted);
    let level = if mission.review {
        t.mission_level_2
    } else {
        t.mission_level_3
    };
    fold(
        ui,
        open,
        &fill(t.mission_line, &[&t.mission_title, &level]),
        colors.text_muted,
        false,
    );
    let budget = budget(mission.chosen, mission.level);
    ui.add(Label::new(small(all(&budget, t))).wrap());
    if !*open {
        return None;
    }
    let room = (ui.ctx().content_rect().height() * 0.3).max(120.0);
    ScrollArea::vertical()
        .id_salt("vyron-mission")
        .max_height(room)
        // Else as little as the question leaves, whose panel grows with it.
        .min_scrolled_height(room)
        .auto_shrink([false, true])
        .show(ui, |ui| details(ui, mission, t, colors))
        .inner
}

/// The mission unfolded: what it has to do, how far it goes, what it may use
/// and its limits.
fn details(ui: &mut Ui, mission: &Mission, t: &Strings, colors: &Palette) -> Option<Change> {
    let small = |text: String| RichText::new(text).size(11.0).color(colors.text_muted);
    let mut change = None;
    let title = |ui: &mut Ui, text: &str| {
        ui.add_space(4.0);
        ui.label(RichText::new(text).size(11.5).strong().color(colors.text));
    };
    title(ui, t.mission_objective);
    let objective = mission.objective.trim();
    ui.add(
        Label::new(small(if objective.is_empty() {
            t.mission_no_objective.to_owned()
        } else {
            objective.to_owned()
        }))
        .wrap(),
    );
    title(ui, t.mission_level);
    ui.horizontal_wrapped(|ui| {
        for (review, text) in [(true, t.mission_level_2), (false, t.mission_level_3)] {
            let text = RichText::new(text).size(11.5);
            let button = egui::Button::selectable(mission.review == review, text);
            if ui.add(button.corner_radius(10.0)).clicked() && mission.review != review {
                change = Some(Change::Review(review));
            }
        }
    });
    let detail = if mission.review {
        t.agent_review_hint
    } else {
        t.mission_level_3_hint
    };
    ui.add(Label::new(small(detail.to_owned())).wrap());
    title(ui, t.mission_tools);
    let runs = match (mission.held, mission.review) {
        (_, true) => t.mission_runs_not,
        (true, false) => t.mission_runs_held,
        (false, false) => t.mission_runs,
    };
    let writes = if mission.review {
        t.mission_proposes
    } else {
        t.mission_writes
    };
    for text in [t.mission_reads, writes, runs] {
        ui.add(Label::new(small(format!("• {text}"))).wrap());
    }
    title(ui, t.mission_limits);
    ui.add(Label::new(small(t.mission_limits_hint.to_owned())).wrap());
    if let Some(limits) = limits(ui, mission, t, colors) {
        change = Some(Change::Limits(limits));
    }
    ui.add_space(4.0);
    change
}

/// The limits, one a row, that the person can change: given back once the
/// number is typed, or the mouse let go of, not at each figure.
fn limits(
    ui: &mut Ui,
    mission: &Mission,
    t: &Strings,
    colors: &Palette,
) -> Option<MissionSettings> {
    let draft = ui.scope_id().with("vyron-mission-limits");
    let mut limits: MissionSettings = ui
        .data(|d| d.get_temp(draft))
        .unwrap_or_else(|| mission.chosen.clone());
    let by_level = steps_for(mission.level);
    let (mut busy, mut done) = (false, false);
    for limit in LIMITS {
        let (value, most, speed) = match limit {
            Limit::Steps => (&mut limits.steps, MissionSettings::MOST_STEPS, 1.0),
            Limit::Time => (&mut limits.minutes, MissionSettings::MOST_MINUTES, 1.0),
            Limit::Tokens => (&mut limits.thousand_tokens, u32::MAX / 1000, 50.0),
            Limit::Files => (&mut limits.files, u32::MAX, 1.0),
            Limit::Commands => (&mut limits.commands, u32::MAX, 1.0),
        };
        ui.horizontal(|ui| {
            let none = match limit {
                Limit::Steps => fill(t.mission_by_level, &[&by_level]),
                _ => t.mission_no_limit.to_owned(),
            };
            let shown = move |n: f64| match limit {
                _ if n < 1.0 => none.clone(),
                Limit::Time => fill(t.mission_minutes, &[&n]),
                Limit::Tokens => t.count(n as usize * 1000),
                _ => t.count(n as usize),
            };
            let r = ui.add(
                DragValue::new(value)
                    .range(0..=most)
                    .speed(speed)
                    .custom_formatter(move |n, _| shown(n)),
            );
            let label = ui.label(
                RichText::new(name(limit, t))
                    .size(12.0)
                    .color(colors.text_muted),
            );
            let r = r.labelled_by(label.id);
            busy |= r.has_focus() || r.dragged();
            done |= r.drag_stopped() || r.lost_focus() || (r.changed() && !busy);
        });
    }
    if done && limits != *mission.chosen {
        ui.data_mut(|d| d.remove::<MissionSettings>(draft));
        return Some(limits);
    }
    ui.data_mut(|d| {
        if busy {
            d.insert_temp(draft, limits);
        } else {
            d.remove::<MissionSettings>(draft);
        }
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;
    use vyron_panel::fake::Fake;

    #[derive(Default)]
    struct About {
        objective: String,
        review: bool,
        held: bool,
        chosen: MissionSettings,
        open: bool,
        changed: Vec<Change>,
    }

    fn on_stage(about: About) -> Stage<About> {
        Stage::with(Fake::default(), about, |ui, about, _, t, colors| {
            ui.set_max_width(320.0);
            let mission = Mission {
                objective: &about.objective,
                review: about.review,
                held: about.held,
                level: Level::Medium,
                chosen: &about.chosen,
            };
            about
                .changed
                .extend(card(ui, &mut about.open, &mission, t, colors));
            false
        })
    }

    #[test]
    fn the_mission_is_told_before_it_starts() {
        let mut stage = on_stage(About::default());
        stage.tall(4000.0);
        stage.assert_shows(&[
            "Mission: level 3, it acts",
            "Steps: 40\u{a0}· Time: 30 min\u{a0}· Tokens: 1,000,000\u{a0}· Files changed: 25\u{a0}· Commands and tests: 50",
        ]);
        stage.assert_hides(&["Objective"]);
        stage.click("Mission: level 3, it acts");
        stage.assert_shows(&[
            "Write it above",
            "every change can be undone",
            "Run commands and tests, each one if you agree.",
            "the mission stops and asks you",
        ]);
        stage.view().objective = "Fix the total".into();
        stage.view().held = true;
        stage.draw();
        stage.assert_shows(&["Fix the total", "this folder is not trusted yet"]);
        stage.click("level 2, it proposes");
        assert_eq!(stage.view().changed, [Change::Review(true)]);
        stage.view().review = true;
        stage.draw();
        stage.assert_shows(&["Propose changes", "No command, no test."]);
    }

    /// What has no limit is not told as one, and a number of steps chosen is
    /// not that of the thinking.
    #[test]
    fn what_was_chosen_is_what_it_may_spend() {
        let chosen = MissionSettings {
            steps: 7,
            minutes: 0,
            thousand_tokens: 0,
            files: 3,
            commands: 0,
        };
        let given = budget(&chosen, Level::Max);
        let wanted = Budget {
            files: 3,
            ..Budget::steps(7)
        };
        assert_eq!(given, wanted);
        assert_eq!(
            budget(&MissionSettings::default(), Level::Max).steps,
            steps_for(Level::Max)
        );
        let stage = on_stage(About {
            chosen,
            ..About::default()
        });
        stage.assert_shows(&["Steps: 7\u{a0}· Files changed: 3"]);
        stage.assert_hides(&["Time", "Tokens"]);
    }
}
