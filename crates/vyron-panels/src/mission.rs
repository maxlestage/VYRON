//! The mission of the agent, as the person reads it before it starts: what
//! it has to do, how far it goes by itself, what it may use, and what it may
//! spend before it asks them.

use crate::agent::fold;
use egui::{DragValue, Label, RichText, ScrollArea, Ui};
use std::time::Duration;
use vyron_agent::{Autonomy, Budget, Limit, Specialty, Spent, relay, steps_for};
use vyron_ai::Level;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::look::Palette;
use vyron_settings::{AiSettings, MissionSettings};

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

/// How far a mission goes, as chosen in the settings.
pub fn autonomy(ai: &AiSettings) -> Autonomy {
    match (ai.agent_advice, ai.agent_review) {
        (true, _) => Autonomy::Advise,
        (false, true) => Autonomy::Propose,
        (false, false) if ai.agent_alone => Autonomy::Alone,
        (false, false) => Autonomy::Act,
    }
}

/// How far a mission goes here: alone only where the system puts up a wall
/// around its commands. Those of a container have none.
pub fn here(level: Autonomy, walled: bool, container: bool) -> Autonomy {
    match walled && !container {
        true => level,
        false => level.min(Autonomy::Act),
    }
}

/// Keeps how far a mission goes in the settings.
pub fn choose(ai: &mut AiSettings, level: Autonomy) {
    ai.agent_advice = level == Autonomy::Advise;
    ai.agent_review = !level.acts();
    ai.agent_alone = level == Autonomy::Alone;
}

/// The level the button beside the agent gives: review first, or not any
/// more. From the lowest it goes up one at a time.
pub fn next(level: Autonomy) -> Autonomy {
    match level {
        Autonomy::Advise | Autonomy::Act | Autonomy::Alone => Autonomy::Propose,
        Autonomy::Propose => Autonomy::Act,
    }
}

/// The name of a level, and what it means.
pub fn level(level: Autonomy, t: &Strings) -> (&'static str, &'static str) {
    match level {
        Autonomy::Advise => (t.mission_level_1, t.mission_level_1_hint),
        Autonomy::Propose => (t.mission_level_2, t.agent_review_hint),
        Autonomy::Act => (t.mission_level_3, t.mission_level_3_hint),
        Autonomy::Alone => (t.mission_level_4, t.mission_level_4_hint),
    }
}

/// The name of an agent, and what it is there for.
pub fn agent(specialty: Specialty, t: &Strings) -> (&'static str, &'static str) {
    match specialty {
        Specialty::General => (t.mission_general, t.agent_hint),
        Specialty::Architect => (t.mission_architect, t.mission_architect_hint),
        Specialty::Developer => (t.mission_developer, t.mission_developer_hint),
        Specialty::Debug => (t.mission_debug, t.mission_debug_hint),
        Specialty::Review => (t.mission_review, t.mission_review_hint),
        Specialty::Tests => (t.mission_tests, t.mission_tests_hint),
        Specialty::Security => (t.mission_security, t.mission_security_hint),
        Specialty::Performance => (t.mission_performance, t.mission_performance_hint),
        Specialty::Documentation => (t.mission_documentation, t.mission_documentation_hint),
        Specialty::Release => (t.mission_release, t.mission_release_hint),
    }
}

/// The request to start from, for an agent that has one work.
fn request(specialty: Specialty, t: &Strings) -> &'static str {
    match specialty {
        Specialty::General => "",
        Specialty::Architect => t.mission_architect_ask,
        Specialty::Developer => t.mission_developer_ask,
        Specialty::Debug => t.mission_debug_ask,
        Specialty::Review => t.mission_review_ask,
        Specialty::Tests => t.mission_tests_ask,
        Specialty::Security => t.mission_security_ask,
        Specialty::Performance => t.mission_performance_ask,
        Specialty::Documentation => t.mission_documentation_ask,
        Specialty::Release => t.mission_release_ask,
    }
}

/// Puts the request of this agent in the box, unless the person wrote there.
pub fn suggest(input: &mut String, specialty: Specialty, t: &Strings) {
    let offered = |each: Specialty| input.trim() == request(each, t).trim();
    if Specialty::ALL.into_iter().any(offered) {
        *input = request(specialty, t).to_owned();
    }
}

/// The name of a limit.
pub fn name(limit: Limit, t: &Strings) -> &'static str {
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

/// Where a mission may change files, when it is not everywhere, and all it
/// may spend, in one line.
fn all(mission: &Mission, t: &Strings) -> String {
    let budget = budget(mission.chosen, mission.level);
    let folders = (mission.goes() != Autonomy::Advise && !mission.folders.is_empty()).then(|| {
        fill(
            t.mission_line,
            &[&t.mission_folders, &mission.folders.join(", ")],
        )
    });
    let copy = mission.is_copied().then(|| t.mission_in_copy.to_owned());
    // What its level never does has no limit to tell.
    let limits = LIMITS.iter().filter(|limit| match limit {
        Limit::Files => mission.goes() != Autonomy::Advise,
        Limit::Commands => mission.goes().acts(),
        _ => true,
    });
    let each = copy
        .into_iter()
        .chain(folders)
        .chain(limits.filter_map(|l| told(*l, &budget, t)));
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
    /// What its agent is there for.
    pub specialty: Specialty,
    /// The agents that go on after it, in their order.
    pub then: &'a [Specialty],
    /// How far it goes by itself.
    pub autonomy: Autonomy,
    /// It works in a copy of the project, when it acts.
    pub in_copy: bool,
    /// The system puts up a wall around the commands of a copy.
    pub walled: bool,
    /// The development container of the project is joined.
    pub container: bool,
    /// The folders it was given, relative to the root; none: the project.
    pub folders: &'a [String],
    /// Those the person can give it.
    pub offered: &'a [String],
    /// The folder is not trusted: nothing runs there.
    pub held: bool,
    /// How much the model thinks.
    pub level: Level,
    /// What the person chose for its limits.
    pub chosen: &'a MissionSettings,
}

impl Mission<'_> {
    /// Whether a copy is made: only what acts needs one.
    fn is_copied(&self) -> bool {
        let copied = self.in_copy || self.has_no_choice();
        copied && self.goes().acts()
    }

    /// Whether it acts in a copy whatever the person chose: several agents
    /// work on the same changes before the person accepts them, and one that
    /// writes tests leaves the rest there. One that goes on alone too.
    fn has_no_choice(&self) -> bool {
        !self.then.is_empty()
            || self.specialty == Specialty::Tests
            || self.goes() == Autonomy::Alone
    }

    /// How far it goes: as chosen, and no further than its agents.
    fn goes(&self) -> Autonomy {
        self.autonomy.min(self.most())
    }

    fn most(&self) -> Autonomy {
        let most = relay::most(self.specialty, self.then);
        here(most, self.walled, self.container)
    }

    /// Its agents, in their order.
    fn team(&self) -> Vec<Specialty> {
        let mut team = vec![self.specialty];
        team.extend(self.then);
        team
    }
}

/// What the person changes of the mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// What its agent is there for.
    Agent(Specialty),
    /// Its agents, one after the other.
    Team(Vec<Specialty>),
    /// How far it goes by itself.
    Level(Autonomy),
    /// Whether it works in a copy.
    InCopy(bool),
    /// The folders it is given; none: the project.
    Folders(Vec<String>),
    /// Its limits.
    Limits(MissionSettings),
}

/// The mission about to start, under the question: its agent, two lines, and
/// all of it once unfolded, that scrolls: the conversation above keeps its
/// place.
pub fn card(
    ui: &mut Ui,
    open: &mut bool,
    mission: &Mission,
    t: &Strings,
    colors: &Palette,
) -> Option<Change> {
    let small = |text: String| RichText::new(text).size(11.0).color(colors.text_muted);
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(small(t.mission_agent.to_owned()));
        let now = agent(mission.specialty, t).0;
        let shown =
            RichText::new(format!("{now}  {}", vyron_panel::icons::CHEVRON_DOWN)).size(11.5);
        let list = ui.menu_button(shown, |ui| {
            ui.set_min_width(150.0);
            if let Some(each) = agents(ui, Some(mission.specialty), t) {
                chosen = (each != mission.specialty).then_some(Change::Agent(each));
            }
        });
        list.response.widget_info(|| {
            let text = fill(t.mission_line, &[&t.mission_agent, &now]);
            egui::WidgetInfo::labeled(egui::Role::ComboBox, true, text)
        });
        if let Some(team) = after(ui, mission, t) {
            chosen = Some(Change::Team(team));
        }
    });
    if !mission.then.is_empty() {
        ui.add(Label::new(small(t.mission_relay_hint.to_owned())).wrap());
    } else if mission.specialty != Specialty::General {
        let (_, hint) = agent(mission.specialty, t);
        ui.add(Label::new(small(hint.to_owned())).wrap());
    }
    let (level, _) = level(mission.goes(), t);
    fold(
        ui,
        open,
        &fill(t.mission_line, &[&t.mission_title, &level]),
        colors.text_muted,
        false,
    );
    ui.add(Label::new(small(all(mission, t))).wrap());
    if !*open {
        return chosen;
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
        .or(chosen)
}

/// The agents to choose from, each with what it is there for: the one
/// clicked.
fn agents(ui: &mut Ui, now: Option<Specialty>, t: &Strings) -> Option<Specialty> {
    let mut chosen = None;
    for each in Specialty::ALL {
        let (name, hint) = agent(each, t);
        let r = ui.selectable_label(now == Some(each), RichText::new(name).size(11.5));
        if r.on_hover_text(hint).clicked() {
            chosen = Some(each);
            ui.close();
        }
    }
    chosen
}

/// The agents after the first one, each taken away by a click, and the
/// button that adds one: the agents once changed.
fn after(ui: &mut Ui, mission: &Mission, t: &Strings) -> Option<Vec<Specialty>> {
    let mut changed = None;
    let team = mission.team();
    for (i, each) in mission.then.iter().enumerate() {
        let name = agent(*each, t).0;
        let text = format!("→ {name}  {}", vyron_panel::icons::CLOSE);
        // On the next line rather than cut letter by letter at the end of one.
        let button = egui::Button::new(RichText::new(text).size(11.5));
        let r = ui.add(button.wrap_mode(egui::TextWrapMode::Extend));
        let label = fill(t.mission_take_away, &[&name]);
        let r = r.on_hover_text(&label);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        if r.clicked() {
            let mut team = team.clone();
            team.remove(i + 1);
            changed = Some(team);
        }
    }
    if team.len() == relay::MOST {
        return changed;
    }
    let add = RichText::new(format!("→ {}", vyron_panel::icons::ADD)).size(11.5);
    let list = ui.menu_button(add, |ui| {
        ui.set_min_width(150.0);
        if mission.then.is_empty() {
            let r = ui.button(RichText::new(t.mission_team).size(11.5));
            let advised = relay::advised(mission.objective);
            if r.on_hover_text(t.mission_team_hint).clicked() {
                changed = Some(advised.clone());
                ui.close();
            }
            // Who, before the click: it depends on what was written.
            let names: Vec<&str> = advised.iter().map(|each| agent(*each, t).0).collect();
            ui.label(RichText::new(names.join(" → ")).size(11.0).weak());
            ui.separator();
        }
        if let Some(each) = agents(ui, None, t) {
            let mut team = team.clone();
            team.push(each);
            changed = Some(team);
        }
    });
    let list = list.response.on_hover_text(t.mission_add_agent);
    list.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t.mission_add_agent));
    changed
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
        let most = mission.most();
        for each in Autonomy::ALL.into_iter().filter(|each| *each <= most) {
            let text = RichText::new(level(each, t).0).size(11.5);
            let button = egui::Button::selectable(mission.goes() == each, text);
            if ui.add(button.corner_radius(10.0)).clicked() && mission.goes() != each {
                change = Some(Change::Level(each));
            }
        }
    });
    // Without a choice, it is told that it works in a copy.
    if mission.goes().acts() && !mission.has_no_choice() {
        ui.horizontal_wrapped(|ui| {
            for (copy, text) in [(false, t.mission_in_project), (true, t.mission_in_copy)] {
                let text = RichText::new(text).size(11.5);
                let button = egui::Button::selectable(mission.in_copy == copy, text);
                if ui.add(button.corner_radius(10.0)).clicked() && mission.in_copy != copy {
                    change = Some(Change::InCopy(copy));
                }
            }
        });
    }
    let detail = match mission.is_copied() {
        true => {
            let kept = match (mission.container, mission.walled) {
                (true, _) => t.mission_twin,
                (false, true) => t.mission_copy_walled,
                (false, false) => t.mission_copy_open,
            };
            match mission.goes() == Autonomy::Alone {
                true => format!("{} {kept}", t.mission_level_4_hint),
                false => format!("{} {kept}", t.mission_in_copy_hint),
            }
        }
        false => {
            let detail = level(mission.goes(), t).1;
            match mission.container && mission.goes().acts() {
                true => format!("{detail} {}", t.mission_there),
                false => detail.to_owned(),
            }
        }
    };
    ui.add(Label::new(small(detail)).wrap());
    if mission.goes() != Autonomy::Advise {
        title(ui, t.mission_where);
        if let Some(folders) = folders(ui, mission, t) {
            change = Some(Change::Folders(folders));
        }
        let hint = match mission.is_copied() {
            true => t.mission_folders_copy_hint,
            false => t.mission_folders_hint,
        };
        ui.add(Label::new(small(hint.to_owned())).wrap());
    }
    title(ui, t.mission_tools);
    let runs = match (mission.goes(), mission.held) {
        (Autonomy::Advise | Autonomy::Propose, _) => t.mission_runs_not,
        (Autonomy::Act | Autonomy::Alone, true) => t.mission_runs_held,
        (Autonomy::Act, false) => t.mission_runs,
        (Autonomy::Alone, false) => t.mission_runs_alone,
    };
    let writes = match mission.goes() {
        Autonomy::Advise => t.mission_writes_not,
        Autonomy::Act | Autonomy::Alone if !mission.then.is_empty() => t.mission_writes_copy,
        Autonomy::Propose if !mission.then.is_empty() => t.mission_proposes,
        _ if mission.specialty == Specialty::Tests => t.mission_writes_tests,
        _ if mission.specialty == Specialty::Documentation => t.mission_writes_documents,
        _ if mission.specialty == Specialty::Release => t.mission_writes_release,
        Autonomy::Propose => t.mission_proposes,
        Autonomy::Act if mission.in_copy => t.mission_writes_copy,
        Autonomy::Alone => t.mission_writes_copy,
        Autonomy::Act => t.mission_writes,
    };
    let reads = match mission.is_copied() {
        true => t.mission_reads_copy,
        false => t.mission_reads,
    };
    for text in [reads, writes, runs] {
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

/// The folders the person can give the mission, each a button: those it is
/// given now. What is given once taken away or added, if the person did. The
/// last one stays: without it, all the project would be given at once.
fn folders(ui: &mut Ui, mission: &Mission, t: &Strings) -> Option<Vec<String>> {
    let mut change = None;
    let button = |on: bool, text: &str| {
        egui::Button::selectable(on, RichText::new(text).size(11.5)).corner_radius(10.0)
    };
    ui.horizontal_wrapped(|ui| {
        let all = mission.folders.is_empty();
        if ui.add(button(all, t.mission_everywhere)).clicked() && !all {
            change = Some(Vec::new());
        }
        // One that is not there any more is still shown, to be taken away.
        let gone = mission
            .folders
            .iter()
            .filter(|f| !mission.offered.contains(f));
        for folder in mission.offered.iter().chain(gone) {
            let on = mission.folders.contains(folder);
            let last = on && mission.folders.len() == 1;
            let r = ui
                .add_enabled(!last, button(on, folder))
                .on_disabled_hover_text(t.mission_folders_last);
            if r.clicked() {
                let mut given = mission.folders.to_vec();
                match on {
                    true => given.retain(|f| f != folder),
                    false => given.push(folder.clone()),
                }
                given.sort();
                change = Some(given);
            }
        }
    });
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
    ui.horizontal(|ui| {
        let value = DragValue::new(&mut limits.agents).range(1..=MissionSettings::MOST_AGENTS);
        let r = ui.add(value.speed(0.1));
        let label = ui.label(
            RichText::new(t.mission_agents)
                .size(12.0)
                .color(colors.text_muted),
        );
        let r = r.labelled_by(label.id).on_hover_text(t.mission_agents_hint);
        busy |= r.has_focus() || r.dragged();
        done |= r.drag_stopped() || r.lost_focus() || (r.changed() && !busy);
    });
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
    use vyron_core::i18n::{EN, ES, FR};
    use vyron_panel::fake::Fake;

    struct About {
        objective: String,
        specialty: Specialty,
        then: Vec<Specialty>,
        autonomy: Autonomy,
        in_copy: bool,
        walled: bool,
        container: bool,
        folders: Vec<String>,
        held: bool,
        chosen: MissionSettings,
        open: bool,
        changed: Vec<Change>,
    }

    impl Default for About {
        fn default() -> Self {
            About {
                objective: String::new(),
                specialty: Specialty::General,
                then: Vec::new(),
                autonomy: Autonomy::Act,
                in_copy: false,
                walled: false,
                container: false,
                folders: Vec::new(),
                held: false,
                chosen: MissionSettings::default(),
                open: false,
                changed: Vec::new(),
            }
        }
    }

    fn on_stage(about: About) -> Stage<About> {
        Stage::with(Fake::default(), about, |ui, about, _, t, colors| {
            ui.set_max_width(320.0);
            let mission = Mission {
                objective: &about.objective,
                specialty: about.specialty,
                then: &about.then,
                autonomy: about.autonomy,
                in_copy: about.in_copy,
                walled: about.walled,
                container: about.container,
                folders: &about.folders,
                offered: &["docs".into(), "src".into()],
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
        stage.click("level 1, it advises");
        let level = Change::Level;
        assert_eq!(
            stage.view().changed,
            [level(Autonomy::Propose), level(Autonomy::Advise)]
        );
        stage.view().autonomy = Autonomy::Propose;
        stage.draw();
        stage.assert_shows(&["Propose changes", "No command, no test."]);
        stage.view().autonomy = Autonomy::Advise;
        stage.draw();
        stage.assert_shows(&["it says what it would do", "No command, no test."]);
        // It changes no file: there is no folder to give it.
        stage.assert_hides(&["The whole project", "Commands and tests: 50"]);
    }

    /// The folders given are told before the mission starts, and the whole
    /// project is only given by its own button.
    #[test]
    fn the_person_says_where_it_may_change_files() {
        let mut stage = on_stage(About {
            open: true,
            ..About::default()
        });
        stage.tall(4000.0);
        stage.click("src");
        assert_eq!(stage.view().changed, [Change::Folders(vec!["src".into()])]);
        stage.view().changed.clear();
        stage.view().folders = vec!["src".into()];
        stage.draw();
        stage.assert_shows(&["Folders: src\u{a0}· Steps: 40"]);
        stage.click("src");
        assert_eq!(stage.view().changed, [], "the last one stays");
        stage.click("docs");
        stage.click("The whole project");
        let wanted = [vec!["docs".into(), "src".into()], vec![]];
        assert_eq!(stage.view().changed, wanted.map(Change::Folders));
        // One that went away is still told.
        stage.view().folders = vec!["gone".into(), "src".into()];
        stage.view().changed.clear();
        stage.draw();
        stage.click("gone");
        assert_eq!(stage.view().changed, [Change::Folders(vec!["src".into()])]);
    }

    /// The copy is told before the mission starts, with what it lacks; only
    /// a mission that acts is offered one.
    #[test]
    fn the_person_says_whether_it_works_in_a_copy() {
        let mut stage = on_stage(About {
            open: true,
            ..About::default()
        });
        stage.tall(4000.0);
        stage.click("In a copy");
        assert_eq!(stage.view().changed, [Change::InCopy(true)]);
        stage.view().in_copy = true;
        stage.draw();
        stage.assert_shows(&[
            "In a copy\u{a0}· Steps: 40",
            "Your project changes only with what you accept at the end",
            "What a command changes there in the copy is not taken.",
            "Private files are not in it.",
            "You review everything at the end.",
            "can still act outside the copy",
        ]);
        stage.view().walled = true;
        stage.draw();
        stage.assert_shows(&["they read neither your other files nor your keys"]);
        stage.assert_hides(&["can still act outside the copy"]);
        stage.assert_hides(&["every change can be undone"]);
        // With the container of the project, one is made for the copy.
        stage.view().container = true;
        stage.draw();
        stage.assert_shows(&["Of your files they see only this copy"]);
        stage.assert_hides(&["they read neither your other files nor your keys"]);
        stage.view().in_copy = false;
        stage.draw();
        stage.assert_shows(&["The commands run in the container of the project."]);
        (stage.view().container, stage.view().in_copy) = (false, true);
        stage.draw();
        stage.click("In the project");
        assert_eq!(stage.view().changed[1..], [Change::InCopy(false)]);
        // Chosen before, it says nothing where nothing is written.
        for level in [Autonomy::Advise, Autonomy::Propose] {
            stage.view().autonomy = level;
            stage.draw();
            stage.assert_hides(&["copy"]);
        }
    }

    /// The last level is offered where the system has a wall, and nowhere else;
    /// what it does without a question is read before it starts.
    #[test]
    fn it_works_alone_only_behind_a_wall() {
        let mut stage = on_stage(About {
            open: true,
            autonomy: Autonomy::Alone,
            ..About::default()
        });
        stage.tall(4000.0);
        // Chosen on another computer, or before: here it asks.
        for (walled, container) in [(false, false), (true, true)] {
            (stage.view().walled, stage.view().container) = (walled, container);
            stage.draw();
            stage.assert_shows(&["Mission: level 3, it acts", "each one if you agree"]);
            stage.assert_hides(&["level 4"]);
        }
        (stage.view().walled, stage.view().container) = (true, false);
        stage.draw();
        stage.assert_shows(&[
            "Mission: level 4, it works alone",
            "In a copy\u{a0}· Steps: 40",
            "The agent goes to the end without you",
            "Your project only changes with what you accept at the end.",
            "they read neither your other files nor your keys",
            "behind the wall, without asking you",
            "You review everything at the end.",
        ]);
        // The copy is not a choice.
        stage.assert_hides(&["In the project", "each one if you agree"]);
        stage.view().held = true;
        stage.draw();
        stage.assert_shows(&["this folder is not trusted yet"]);
        stage.view().held = false;
        // No agent goes further than its work.
        stage.view().specialty = Specialty::Documentation;
        stage.draw();
        stage.assert_shows(&["level 2, it proposes"]);
        stage.assert_hides(&["level 3", "level 4"]);
        stage.view().specialty = Specialty::General;
        stage.view().autonomy = Autonomy::Act;
        stage.draw();
        stage.click("level 4, it works alone");
        assert_eq!(stage.view().changed, [Change::Level(Autonomy::Alone)]);
    }

    /// The person chooses who does it, and reads what that one never does,
    /// whatever the level kept in the settings.
    #[test]
    fn the_person_says_who_does_it() {
        let mut stage = on_stage(About {
            open: true,
            ..About::default()
        });
        stage.tall(4000.0);
        stage.assert_hides(&["Architecture", "Security"]);
        for name in [
            "Architecture",
            "Development",
            "Debugging",
            "Review",
            "Tests",
            "Security",
            "Performance",
            "Documentation",
            "Release",
        ] {
            stage.click("General");
            stage.click(name);
        }
        let wanted = Specialty::ALL[1..].iter().copied().map(Change::Agent);
        let wanted: Vec<_> = wanted.collect();
        assert_eq!(stage.view().changed, wanted);
        stage.view().specialty = Specialty::Review;
        stage.draw();
        stage.assert_shows(&[
            "It changes nothing and runs nothing.",
            "Mission: level 1, it advises",
            "No command, no test.",
        ]);
        stage.assert_hides(&["level 2", "level 3", "In a copy", "The whole project"]);
        for only_reads in [Specialty::Architect, Specialty::Security] {
            stage.view().specialty = only_reads;
            stage.draw();
            stage.assert_shows(&["It changes nothing and runs nothing.", "level 1"]);
            stage.assert_hides(&["level 2", "level 3", "In a copy"]);
        }
        // These act, where the person says.
        for acts in [
            Specialty::Developer,
            Specialty::Debug,
            Specialty::Performance,
        ] {
            stage.view().specialty = acts;
            stage.draw();
            stage.assert_shows(&["level 3", "In the project", "In a copy"]);
        }
        stage.view().specialty = Specialty::Tests;
        stage.draw();
        stage.assert_shows(&[
            "It writes tests, and nothing else",
            "In a copy\u{a0}· Steps: 40",
            "Write files of tests, and no other.",
            "Run commands and tests",
        ]);
        // These two only propose, whatever the level kept.
        for (writes, shows) in [
            (Specialty::Documentation, "Propose documents, and no other"),
            (Specialty::Release, "so it never publishes"),
        ] {
            let mut stage = on_stage(About {
                open: true,
                ..About::default()
            });
            stage.tall(4000.0);
            stage.view().specialty = writes;
            stage.draw();
            stage.assert_shows(&[
                shows,
                "Mission: level 2, it proposes",
                "No command, no test.",
            ]);
            stage.assert_hides(&["level 3", "In a copy"]);
        }
        // The copy is not a choice for that one.
        stage.assert_hides(&["In the project"]);
        stage.view().autonomy = Autonomy::Propose;
        stage.draw();
        stage.assert_shows(&["Mission: level 2, it proposes", "Write files of tests"]);
        stage.assert_hides(&["In a copy"]);
    }

    /// Several agents, chosen one after the other: the person sees who does
    /// what, that they work in a copy, and takes one away by a click.
    #[test]
    fn the_person_says_who_goes_on_after() {
        let mut stage = on_stage(About {
            open: true,
            ..About::default()
        });
        stage.tall(4000.0);
        stage.assert_hides(&["Advised team", "one after the other"]);
        stage.click("→");
        // It depends on what is asked, and is shown before the click.
        stage.view().objective = "The total is wrong".into();
        stage.draw();
        stage.assert_shows(&["Debugging → Review"]);
        stage.view().objective = "Add the euro".into();
        stage.draw();
        stage.assert_shows(&["Architecture → Development → Review"]);
        stage.click("Advised team");
        let advised = relay::advised("");
        assert_eq!(stage.view().changed, [Change::Team(advised.clone())]);
        stage.view().changed.clear();
        stage.view().specialty = advised[0];
        stage.view().then = advised[1..].to_vec();
        stage.draw();
        // The first only reads: the mission goes as far as the others.
        stage.assert_shows(&[
            "Architecture",
            "→ Development",
            "→ Review",
            "one after the other",
            "Mission: level 3, it acts",
            "In a copy\u{a0}· Steps: 40",
            "Run commands and tests",
        ]);
        stage.assert_hides(&["In the project"]);
        for (text, place) in stage.placed() {
            assert!(!text.starts_with('→') || place.height() < 20.0, "{text}");
        }
        stage.click("→ Development");
        let left = vec![Specialty::Architect, Specialty::Review];
        assert_eq!(stage.view().changed, [Change::Team(left)]);
        stage.view().changed.clear();
        // Only agents that read: nothing is written, whatever the level.
        stage.view().then = vec![Specialty::Review];
        stage.draw();
        stage.assert_shows(&["Mission: level 1, it advises"]);
        stage.view().then = vec![Specialty::Documentation];
        stage.draw();
        stage.assert_shows(&["Mission: level 2, it proposes", "Propose changes"]);
        stage.assert_hides(&["In a copy"]);
        // No more than so many.
        stage.view().then = vec![Specialty::Tests; relay::MOST - 1];
        stage.draw();
        let place = |stage: &Stage<About>| {
            let adds = format!("→ {}", vyron_panel::icons::ADD);
            stage.texts().iter().any(|text| text.contains(&adds))
        };
        assert!(!place(&stage));
        stage.view().then.pop();
        stage.draw();
        assert!(place(&stage));
    }

    /// A request is offered with the agent; what the person wrote stays.
    #[test]
    fn a_request_is_offered_with_the_agent() {
        for t in [&EN, &FR, &ES] {
            let mut input = String::from(" ");
            suggest(&mut input, Specialty::Review, t);
            assert_eq!(input, t.mission_review_ask);
            suggest(&mut input, Specialty::Tests, t);
            assert_eq!(input, t.mission_tests_ask);
            // One that ends by a space, for the person to go on.
            suggest(&mut input, Specialty::Debug, t);
            assert!(
                input.ends_with(": ") || input.ends_with(":\u{a0}"),
                "{input:?}"
            );
            suggest(&mut input, Specialty::General, t);
            assert_eq!(input, "");
            input.push_str("Look at the total");
            suggest(&mut input, Specialty::Review, t);
            assert_eq!(input, "Look at the total");
        }
    }

    /// What is kept in the settings is found again, and an older VYRON that
    /// does not know the first level still writes nothing.
    #[test]
    fn a_level_is_kept_in_the_settings() {
        for level in Autonomy::ALL {
            let mut ai = AiSettings::default();
            choose(&mut ai, level);
            assert_eq!(autonomy(&ai), level);
            assert_eq!(ai.agent_review, !level.acts());
            // One that does not know the last level asks, as at the third.
            assert_eq!(ai.agent_alone, level == Autonomy::Alone);
        }
        let mut ai = AiSettings::default();
        choose(&mut ai, Autonomy::Alone);
        choose(&mut ai, next(Autonomy::Alone));
        assert_eq!(autonomy(&ai), Autonomy::Propose);
        assert_eq!(autonomy(&AiSettings::default()), Autonomy::Act);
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
            agents: 3,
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
