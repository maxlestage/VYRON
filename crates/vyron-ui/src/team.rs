//! Several agents of VYRON at once in the window: what is put beside the
//! conversation shown, what is said of an agent nobody looks at, and which
//! files each one has. The list is in [`vyron_panels::team`].

use crate::workbench::Workbench;
use egui::Ui;
use std::path::Path;
use vyron_agent::claims::Claims;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::AtWork;
use vyron_panel::look::Palette;
use vyron_panels::agent::Run;
use vyron_panels::team::{self, Asked, State, about};

impl Workbench {
    /// The agents at work in this project, that share its files.
    pub(crate) fn team_of(&mut self, root: &Path) -> Claims {
        self.ai
            .claims
            .entry(root.to_path_buf())
            .or_default()
            .clone()
    }

    /// Whether the conversation shown goes on beside, when another one is
    /// started: its agent works, or what it did waits for the person. Files
    /// being written are waited for first, as when the window closes.
    pub(crate) fn team_goes_on(&self) -> bool {
        let assistant = &self.ai.assistant;
        assistant.may_go_aside()
            && State::of(&assistant.turns).is_at_stake()
            && !(assistant.turns.iter()).any(|turn| crate::agent::writing_of(turn).is_some())
    }

    /// Whether another agent can start while the one shown works.
    pub(crate) fn team_can_grow(&self) -> bool {
        self.ai.assistant.may_go_aside()
            && self.ai.assistant.agent_running()
            && self.config.settings.ai.external_agent().is_none()
    }

    /// Gives what is typed to another agent, the one shown going on beside.
    pub(crate) fn team_also(&mut self) {
        if self.team_can_grow() {
            self.ai.assistant.go_aside();
            self.send_question();
        }
    }

    /// Draws the list, and does what a click in it asks.
    pub(crate) fn team_list(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
        let rows = self.ai.assistant.team();
        let may = self.ai.assistant.may_go_aside();
        match team::show(ui, &rows, may, t, colors) {
            Some(Asked::Open(id)) => self.ai.assistant.bring(id),
            Some(Asked::Stop(id)) => self.team_stop(id),
            Some(Asked::Close(id)) => self.team_close(id),
            None => {}
        }
    }

    /// The agents of the project open, at work or whose changes wait for the
    /// person, for the tools that say where they are.
    pub(crate) fn team_at_work(&self) -> Vec<AtWork> {
        let (t, assistant) = (self.strings(), &self.ai.assistant);
        let shown = (assistant.shown, &assistant.turns);
        let beside = assistant.beside.iter().map(|b| (b.id, &b.turns));
        let mut all: Vec<AtWork> = beside
            .chain([shown])
            .filter_map(|(id, turns)| {
                let state = State::of(turns);
                let here = state.is_at_work() || matches!(state, State::Review(..));
                here.then(|| AtWork {
                    id,
                    about: about(turns),
                    state: state.text(t),
                    files: team::places(turns),
                })
            })
            .collect();
        all.sort_by_key(|agent| agent.id);
        all
    }

    /// Shows the assistant, at this conversation.
    pub(crate) fn team_show(&mut self, id: u64) {
        self.ai.assistant.bring(id);
        self.ask_assistant();
    }

    fn team_stop(&mut self, id: u64) {
        let assistant = &mut self.ai.assistant;
        if assistant.shown == id {
            assistant.stop();
        } else if let Some(beside) = assistant.beside.iter().find(|b| b.id == id) {
            let runs = beside.turns.iter().filter_map(|t| t.run.as_deref());
            runs.filter(|run| run.running()).for_each(Run::stop);
        }
    }

    /// Nothing of it is lost: the list offers it only then.
    fn team_close(&mut self, id: u64) {
        let gone = |b: &team::Beside| b.id == id && !State::of(&b.turns).is_at_stake();
        self.ai.assistant.beside.retain(|b| !gone(b));
    }

    /// Says what the agents nobody looks at wait for, once each time it
    /// changes, and gives back the files that nothing waits for any more.
    pub(crate) fn team_poll(&mut self) {
        for turn in self.ai.assistant.all_turns_mut() {
            if let Some(run) = turn.run.as_deref_mut().filter(|run| run.claim.is_some()) {
                run.let_go();
            }
        }
        let now: Vec<(u64, State, String)> = (self.ai.assistant.beside.iter())
            .map(|b| (b.id, State::of(&b.turns), about(&b.turns)))
            .collect();
        let before = std::mem::take(&mut self.ai.told);
        let t = self.strings();
        for (id, state, about) in &now {
            let was = before.iter().find(|(other, _)| other == id);
            let Some((_, was)) = was.filter(|(_, was)| was != state) else {
                continue;
            };
            let news = *state == State::Asks || (was.is_at_work() && !state.is_at_work());
            if news {
                let level = match state {
                    State::Asks | State::Failed => Level::Warn,
                    _ => Level::Info,
                };
                self.say(level, fill(t.team_told, &[about, &state.text(t)]));
            }
        }
        self.ai.told = now.into_iter().map(|(id, state, _)| (id, state)).collect();
    }
}
