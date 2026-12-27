//! Several agents at once: the conversations beside the one shown, and the
//! list that says who works, who waits and what is ready to be read.

use crate::agent::{Run, Step};
use crate::ai::{Assistant, Turn};
use crate::external;
use crate::mission;
use crate::talk::End;
use egui::{Align, Button, Frame, Label, Layout, Margin, RichText, ScrollArea, Ui, vec2};
use std::path::{Path, PathBuf};
use vyron_agent::claims::Queue;
use vyron_agent::{Act, Outcome, Specialty};
use vyron_ai::Role;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::chrome::icon_button;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_security::veil::Known;

/// A conversation beside the one shown: what its agent does goes on.
pub struct Beside {
    /// Its number: it keeps it when it is shown again.
    pub id: u64,
    /// Its messages.
    pub turns: Vec<Turn>,
    /// The secrets of what went with its questions.
    pub known: Known,
}

/// Where an agent is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// It works.
    Works,
    /// It waits for another agent.
    Waits(Queue),
    /// It waits for the person.
    Asks,
    /// Its changes wait for the person: how many files, and whether the tests
    /// prove them.
    Review(usize, Option<bool>),
    /// It is over, and nothing waits: whether its work is proved, when there
    /// was something to prove.
    Over(Option<bool>),
    /// It ended before.
    Stopped,
    /// It failed.
    Failed,
    /// VYRON was closed while it worked.
    Interrupted,
    /// No agent: a conversation.
    Talk,
}

impl State {
    /// Where the last agent of these messages is.
    pub fn of(turns: &[Turn]) -> State {
        let runs = || turns.iter().rev().filter_map(|t| t.run.as_deref());
        let last = turns.iter().rev().find(|t| t.role != Role::User);
        if let Some(run) = last.and_then(|t| t.external.as_deref()) {
            return match (run.pending.is_some(), run.running(), run.at_stake()) {
                (true, ..) => State::Asks,
                (_, true, _) => State::Works,
                (.., 0) => State::Over(None),
                (.., files) => State::Review(files, None),
            };
        }
        let mission = last.and_then(|t| t.past.as_ref()?.mission.as_ref());
        if let Some(mission) = mission.filter(|_| runs().next().is_none()) {
            return match mission.end {
                End::Interrupted => State::Interrupted,
                End::Stopped => State::Stopped,
                End::Done => State::Over(mission.proved),
            };
        }
        let Some(run) = runs().next() else {
            return State::Talk;
        };
        let proved = |run: &Run| run.verdict.as_ref().and_then(|v| v.holds());
        if run.running() {
            return match (&run.pending, &run.queued) {
                (Some(_), _) => State::Asks,
                (None, Some(queue)) => State::Waits(queue.clone()),
                (None, None) => State::Works,
            };
        }
        if let Some(run) = runs().find(|run| run.at_stake() > 0) {
            return State::Review(run.at_stake(), proved(run));
        }
        match &run.outcome {
            Some(Outcome::Done(_)) => State::Over(proved(run)),
            Some(Outcome::Failed(_) | Outcome::NoCopy(_)) => State::Failed,
            _ => State::Stopped,
        }
    }

    /// It is at work, or will be: it can be stopped, not taken away.
    pub fn is_at_work(&self) -> bool {
        matches!(self, State::Works | State::Waits(_) | State::Asks)
    }

    /// Something of it would be lost with it.
    pub fn is_at_stake(&self) -> bool {
        self.is_at_work() || matches!(self, State::Review(..) | State::Interrupted)
    }

    /// It in words. What is not proved is never said done.
    pub fn text(&self, t: &Strings) -> String {
        let proof = |proved: &Option<bool>| match proved {
            Some(true) => Some(t.team_proved),
            Some(false) => Some(t.team_unproved),
            None => None,
        };
        match self {
            State::Works => t.team_works.to_owned(),
            State::Waits(queue) => queued(queue, t),
            State::Asks => t.team_asks.to_owned(),
            State::Review(files, proved) => {
                let files = fill(t.team_review, &[&t.count(*files)]);
                match proof(proved) {
                    Some(proof) => format!("{files} · {proof}"),
                    None => files,
                }
            }
            State::Over(proved) => proof(proved).unwrap_or(t.team_over).to_owned(),
            State::Stopped => t.team_stopped.to_owned(),
            State::Failed => t.team_failed.to_owned(),
            State::Interrupted => t.team_interrupted.to_owned(),
            State::Talk => t.team_talk.to_owned(),
        }
    }

    fn color(&self, colors: &Palette) -> egui::Color32 {
        match self {
            State::Asks | State::Interrupted => colors.warning,
            State::Review(..) => colors.accent,
            State::Failed => colors.error,
            State::Over(Some(true)) => colors.success,
            State::Over(Some(false)) => colors.warning,
            _ => colors.text_muted,
        }
    }

    fn icon(&self) -> &'static str {
        match self {
            State::Waits(_) => icons::CLOCKFACE,
            State::Asks | State::Interrupted => icons::WARNING,
            State::Review(..) => icons::EYE,
            State::Failed => icons::ERROR,
            State::Over(Some(false)) => icons::WARNING,
            State::Over(_) => icons::CHECK,
            State::Stopped => icons::STOP,
            State::Works | State::Talk => icons::ROCKET,
        }
    }
}

/// What an agent waits for, in words.
pub fn queued(queue: &Queue, t: &Strings) -> String {
    match queue {
        Queue::Place(others) => fill(t.team_waits_place, &[others]),
        Queue::Alone => t.team_waits_alone.to_owned(),
        Queue::File { path, by } => fill(t.team_waits_file, &[path, &short(by)]),
    }
}

/// The most of a request shown.
const SHORT: usize = 60;

/// A request in one line, not too long.
pub fn short(request: &str) -> String {
    let line = request.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(SHORT) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

/// What a conversation is about: its last request, for the agent that works
/// on it.
pub fn about(turns: &[Turn]) -> String {
    let asked = turns.iter().rev().find(|t| t.role == Role::User);
    asked.map(|t| short(&t.text)).unwrap_or_default()
}

/// The files an agent is at: those it changed, whose changes wait or were not
/// brought to the project yet, and while it works the last one it went to.
/// From the root of its project.
pub fn places(turns: &[Turn]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut add = |path: &Path| {
        if !found.iter().any(|f| f == path) {
            found.push(path.to_path_buf());
        }
    };
    for turn in turns {
        if let Some(run) = turn.run.as_deref() {
            let waits = run.files.iter().filter(|f| f.at_stake());
            waits.for_each(|f| add(Path::new(f.path())));
            if run.running() {
                let direct = run.touched.iter();
                direct
                    .filter_map(|p| p.strip_prefix(&run.root).ok())
                    .for_each(&mut add);
                let copy = run.copy.iter().flat_map(|c| &c.changed);
                copy.for_each(|p| add(Path::new(p)));
                let last = run.steps.iter().rev().find_map(|step| match step {
                    Step::Act(Act::Read(path, _) | Act::Edit(path) | Act::Delete(path), ..) => {
                        Some(path)
                    }
                    Step::Act(Act::Write(path, _), ..) => Some(path),
                    _ => None,
                });
                last.into_iter().for_each(|p| add(Path::new(p)));
            }
        }
        if let Some(run) = turn.external.as_deref() {
            let files = run.end.iter().flat_map(|end| &end.files);
            let waits = files.filter(|f| f.at_stake());
            waits.for_each(|f| add(Path::new(f.path())));
            if run.running() {
                let tools = run.lines.iter().filter_map(|line| match line {
                    external::Line::Tool { step, .. } => Some(&step.paths),
                    _ => None,
                });
                tools.flatten().for_each(|p| add(Path::new(p)));
            }
        }
    }
    found
}

/// One line of the list.
pub struct Row {
    /// The conversation.
    pub id: u64,
    /// It is the one shown.
    pub shown: bool,
    /// The agent, when it has one work.
    pub role: Option<Specialty>,
    /// What it was asked.
    pub about: String,
    /// Where it is.
    pub state: State,
}

impl Row {
    fn of(id: u64, turns: &[Turn], shown: bool) -> Row {
        let run = turns.iter().rev().find_map(|t| t.run.as_deref());
        Row {
            id,
            shown,
            role: run
                .map(|run| run.specialty)
                .filter(|role| *role != Specialty::General),
            about: about(turns),
            state: State::of(turns),
        }
    }
}

/// What a click in the list asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Show this conversation.
    Open(u64),
    /// Stop its agent: what it did waits to be read.
    Stop(u64),
    /// Take it away.
    Close(u64),
}

impl Assistant {
    /// The messages of every conversation, the one shown first.
    pub fn all_turns(&self) -> impl Iterator<Item = &Turn> {
        let beside = self.beside.iter().flat_map(|b| &b.turns);
        self.turns.iter().chain(beside)
    }

    /// The same, to change them.
    pub fn all_turns_mut(&mut self) -> impl Iterator<Item = &mut Turn> {
        let beside = self.beside.iter_mut().flat_map(|b| &mut b.turns);
        self.turns.iter_mut().chain(beside)
    }

    /// The missions of VYRON's agent, wherever they are.
    pub fn missions(&self) -> impl Iterator<Item = &Run> {
        self.all_turns().filter_map(|turn| turn.run.as_deref())
    }

    /// Whether an agent is at work in any conversation, one of VYRON or an
    /// external one.
    pub fn any_agent_running(&self) -> bool {
        self.agent_running() || self.missions().any(Run::running)
    }

    /// Whether the conversation shown can leave its place: nothing of it is
    /// under way but its agent. That of an external agent stays, whose
    /// program goes with it.
    pub fn may_go_aside(&self) -> bool {
        self.answering.is_none()
            && self.gathering.is_none()
            && self.launch.is_none()
            && self.keeping.is_none()
            && self.turns.iter().all(|turn| turn.external.is_none())
    }

    /// Puts the conversation shown beside, and starts another one, empty.
    /// The agent of the first goes on.
    pub fn go_aside(&mut self) {
        let turns = std::mem::take(&mut self.turns);
        let known = std::mem::take(&mut self.known);
        if !turns.is_empty() {
            self.beside.push(Beside {
                id: self.shown,
                turns,
                known,
            });
        }
        self.shown = self.next_id();
        self.fresh();
    }

    /// A number no conversation has.
    pub fn next_id(&self) -> u64 {
        let all = self.beside.iter().map(|b| b.id);
        all.chain([self.shown]).max().unwrap_or(0) + 1
    }

    /// Shows a conversation that is beside, in the place of this one.
    pub fn bring(&mut self, id: u64) {
        let Some(at) = self.beside.iter().position(|b| b.id == id) else {
            return;
        };
        if !self.may_go_aside() {
            return;
        }
        let wanted = self.beside.remove(at);
        self.go_aside();
        self.shown = wanted.id;
        self.turns = wanted.turns;
        self.known = wanted.known;
        self.to_end = true;
    }

    /// Nothing is said yet in the conversation shown.
    fn fresh(&mut self) {
        self.error = None;
        self.missing_key = None;
        self.blocked = None;
        self.free = None;
        self.other = None;
        self.comparison = None;
    }

    /// The list: nothing when there is one conversation.
    pub fn team(&self) -> Vec<Row> {
        if self.beside.is_empty() {
            return Vec::new();
        }
        let beside = self.beside.iter().map(|b| Row::of(b.id, &b.turns, false));
        let mut rows: Vec<Row> = beside
            .chain([Row::of(self.shown, &self.turns, true)])
            .collect();
        rows.sort_by_key(|row| row.id);
        rows
    }
}

/// The most rows shown before the list scrolls.
const ROWS: f32 = 4.0;
const ROW: f32 = 43.0;

/// The list. `may` is whether another conversation can be shown now.
pub fn show(ui: &mut Ui, rows: &[Row], may: bool, t: &Strings, colors: &Palette) -> Option<Asked> {
    if rows.is_empty() {
        return None;
    }
    let mut asked = None;
    // The one shown is in view when it changes, and the person scrolls as
    // they like after.
    let now = rows.iter().find(|row| row.shown).map(|row| row.id);
    let seen = egui::Id::unique("vyron-team-shown");
    let moved = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(seen), now) != now);
    let at_work = rows.iter().filter(|row| row.state.is_at_work()).count();
    ui.horizontal(|ui| {
        ui.label(RichText::new(t.team_title).size(12.0).strong());
        if at_work > 0 {
            let count = fill(t.team_at_work, &[&at_work]);
            ui.label(RichText::new(count).size(11.0).color(colors.text_muted));
        }
    });
    ScrollArea::vertical()
        .id_salt("vyron-team")
        .max_height(ROW * ROWS)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for row in rows {
                let line = ui.scope(|ui| line(ui, row, may, t, colors));
                if row.shown && moved {
                    line.response.scroll_to_me(None);
                }
                asked = line.inner.or(asked);
            }
        });
    ui.add_space(2.0);
    ui.separator();
    asked
}

/// A conversation: what it is about, and where its agent is.
fn line(ui: &mut Ui, row: &Row, may: bool, t: &Strings, colors: &Palette) -> Option<Asked> {
    let mut asked = None;
    let fill_color = match row.shown {
        true => mix(colors.surface, colors.accent, 0.14),
        false => egui::Color32::TRANSPARENT,
    };
    Frame::new()
        .fill(fill_color)
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            let size = vec2(ui.available_width(), 32.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                if row.state.is_at_work() {
                    let label = fill(t.team_stop, &[&row.about]);
                    if icon_button(ui, icons::STOP, &label, 20.0, false, colors).clicked() {
                        asked = Some(Asked::Stop(row.id));
                    }
                } else if !row.shown && !row.state.is_at_stake() {
                    let label = fill(t.team_close, &[&row.about]);
                    if icon_button(ui, icons::CLOSE, &label, 20.0, false, colors).clicked() {
                        asked = Some(Asked::Close(row.id));
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.spacing_mut().button_padding = vec2(0.0, 0.0);
                    let about = match row.about.is_empty() {
                        true => t.team_new,
                        false => row.about.as_str(),
                    };
                    let name = match row.role {
                        Some(role) => format!("{} · {about}", mission::agent(role, t).0),
                        None => about.to_owned(),
                    };
                    let mut name = RichText::new(name).size(12.5).color(colors.text);
                    if row.shown {
                        name = name.strong();
                    }
                    let r = ui
                        .add_enabled(row.shown || may, Button::new(name).frame(false).truncate())
                        .on_disabled_hover_text(t.team_busy);
                    if r.clicked() && !row.shown {
                        asked = Some(Asked::Open(row.id));
                    }
                    let state = format!("{}  {}", row.state.icon(), row.state.text(t));
                    let state = RichText::new(state)
                        .size(11.0)
                        .color(row.state.color(colors));
                    ui.add(Label::new(state).truncate());
                });
            });
        });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::task;
    use crate::stage::Stage;
    use vyron_agent::claims::{Claims, Taken};
    use vyron_core::i18n::EN;
    use vyron_panel::fake::Fake;

    fn request(text: &str) -> Turn {
        Turn::new(Role::User, text.to_owned(), None)
    }

    fn answer(change: impl FnOnce(&mut Run)) -> Turn {
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        let (mut run, _) = task(&std::env::temp_dir());
        change(&mut run);
        turn.run = Some(Box::new(run));
        turn
    }

    fn done() -> Option<Outcome> {
        Some(Outcome::Done("Done.".into()))
    }

    #[test]
    fn a_state_is_said_in_words_and_never_more_than_it_is() {
        let text = |turns: &[Turn]| State::of(turns).text(&EN);
        assert_eq!(text(&[]), EN.team_talk);
        assert_eq!(text(&[request("a"), answer(|_| ())]), EN.team_works);
        let waits = answer(|run| {
            run.queued = Some(Queue::File {
                path: "a.rs".into(),
                by: "Fix the  cart".into(),
            });
        });
        assert_eq!(text(&[waits]), "Waits for a.rs, taken by “Fix the cart”");
        let asks = answer(|run| {
            run.queued = Some(Queue::Alone);
            run.pending = Some(crate::agent::Ask::File("a.rs".into()));
        });
        assert_eq!(text(&[asks]), EN.team_asks);
        // Nothing proves it: over, and not done.
        assert_eq!(text(&[answer(|run| run.outcome = done())]), EN.team_over);
        let failed = answer(|run| run.outcome = Some(Outcome::Failed("no".into())));
        assert_eq!(text(&[failed]), EN.team_failed);
        assert_eq!(State::Over(Some(false)).text(&EN), EN.team_unproved);
        assert_eq!(State::Over(Some(true)).text(&EN), EN.team_proved);
        assert_eq!(
            State::Review(2, Some(false)).text(&EN),
            "To review (2) · Not proved"
        );
        assert!(State::Interrupted.is_at_stake() && !State::Failed.is_at_stake());
    }

    #[test]
    fn a_long_request_is_shortened_between_letters() {
        assert_eq!(short(" Fix\n the  cart "), "Fix the cart");
        let long = "é".repeat(SHORT + 5);
        assert_eq!(short(&long), format!("{}…", "é".repeat(SHORT)));
    }

    #[test]
    fn a_conversation_goes_beside_and_comes_back() {
        let mut a = Assistant {
            turns: vec![request("one"), answer(|_| ())],
            ..Assistant::default()
        };
        assert!(a.team().is_empty(), "one conversation is no list");
        let first = a.shown;
        a.go_aside();
        assert!(a.turns.is_empty() && !a.agent_running() && a.any_agent_running());
        a.turns = vec![request("two")];
        let rows = a.team();
        let rows: Vec<_> = rows.iter().map(|r| (r.about.as_str(), r.shown)).collect();
        assert_eq!(rows, [("one", false), ("two", true)]);
        a.bring(first);
        assert!(a.agent_running());
        assert_eq!((a.shown, about(&a.turns).as_str()), (first, "one"));
        // The order does not change with the one shown.
        let rows: Vec<_> = a.team().iter().map(|r| r.about.clone()).collect();
        assert_eq!(rows, ["one", "two"]);
        // An empty one is not kept.
        a.go_aside();
        let second = a.beside.iter().find(|b| about(&b.turns) == "two");
        let second = second.unwrap().id;
        a.bring(second);
        assert_eq!(a.beside.len(), 1);
    }

    #[test]
    fn the_files_of_an_agent_are_left_once_decided() {
        let claims = Claims::default();
        let (mut run, _) = task(&std::env::temp_dir());
        let claim = claims.join("one");
        assert!(claim.takes("a.rs"));
        run.claim = Some(claim);
        let other = claims.join("two");
        run.let_go();
        assert!(!other.takes("a.rs"), "it works still");
        run.outcome = done();
        run.let_go();
        let go = std::sync::atomic::AtomicBool::new(false);
        let taken = other.take("a.rs", &go, &mut |_| ());
        assert!(matches!(taken, Taken::Now));
        assert!(run.claim.is_none());
    }

    #[test]
    fn each_line_offers_what_can_be_done_of_it() {
        let row = |id, about: &str, state| Row {
            id,
            shown: id == 1,
            role: None,
            about: about.into(),
            state,
        };
        let rows = vec![
            row(1, "", State::Talk),
            row(2, "Fix the cart", State::Works),
            row(3, "Read it", State::Review(1, None)),
            row(4, "Look", State::Over(None)),
        ];
        let mut stage = Stage::with(
            Fake::default(),
            (rows, None),
            |ui, (rows, asked), _, t, colors| {
                *asked = show(ui, rows, true, t, colors).or(*asked);
                false
            },
        );
        stage.assert_shows(&["1 at work", EN.team_new]);
        stage.click("Fix the cart");
        assert_eq!(stage.view().1, Some(Asked::Open(2)));
        stage.click("Look");
        assert_eq!(stage.view().1, Some(Asked::Open(4)));
    }
}
