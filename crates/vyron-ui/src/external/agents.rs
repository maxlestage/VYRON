//! Which agent works, chosen above the question; and the external ones added,
//! changed and taken away in the settings.

use super::{Wants, home};
use crate::chrome::icon_button;
use crate::icons;
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::containers::menu::MenuButton;
use egui::{Align, Button, Label, Layout, RichText, Ui};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panels::external::{not_given, undecided};

impl Workbench {
    /// The name of the external agent the panel is for: the one chosen, while
    /// questions are tasks for the agent.
    pub(crate) fn external_panel(&self) -> Option<String> {
        let agent = self.ai.assistant.agent;
        let chosen = self.external_chosen().filter(|_| agent)?;
        Some(chosen.name.clone())
    }

    /// The top of the panel with an external agent: a new conversation, and
    /// its settings.
    pub(crate) fn external_header(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
        let name = self.external_panel().unwrap_or_default();
        let (mut clear, mut settings) = (false, false);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                settings =
                    icon_button(ui, icons::SETTINGS, t.xa_fix, 22.0, false, colors).clicked();
                clear = icon_button(ui, icons::ADD, t.ai_new, 22.0, false, colors).clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = RichText::new(&name).size(12.0).strong();
                    ui.add(Label::new(name).truncate());
                });
            });
        });
        if clear {
            self.new_conversation();
        }
        if settings {
            self.open_agent(&name);
        }
        ui.add_space(2.0);
        ui.separator();
    }

    /// What the agent chosen is about to be given, or will not have. It is
    /// said at the end of the conversation, over the question, and not next
    /// to it: that part does not scroll, and changes to review need the room.
    pub(crate) fn agent_notices(&self, t: &'static Strings) -> Vec<&'static str> {
        let mut notices = Vec::new();
        if let Some(name) = self.external_panel()
            && !self.ai.assistant.is_answering()
            && let Some(root) = self.open_root()
        {
            let turns = &self.ai.assistant.turns;
            if undecided(turns, &root) {
                notices.push(t.xa_pending_next);
            }
            // The last one, the closest to the question: what leaves.
            if not_given(turns, &root, &name) {
                notices.push(t.xa_privacy);
            }
        }
        notices
    }

    /// Which agent works, on a line above the question.
    pub(crate) fn agent_chooser(&mut self, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
        let chosen = self.external_panel();
        let answering = self.ai.assistant.is_answering();
        let name = chosen.as_deref().unwrap_or(t.xa_own);
        let text = format!("{}  {}", fill(t.xa_which, &[&name]), icons::CHEVRON_DOWN);
        let button = Button::new(RichText::new(text).size(11.5)).truncate();
        // The name chosen, empty for that of VYRON.
        let mut choice = None;
        let mut add = false;
        // A name written by hand may be missing: nothing could choose it.
        let names = self.config.settings.ai.external.iter().map(|a| &a.name);
        let names: Vec<&String> = names.filter(|name| !name.is_empty()).collect();
        ui.add_enabled_ui(!answering, |ui| {
            MenuButton::from_button(button).ui(ui, |ui| {
                ui.set_min_width(200.0);
                let own = Some(t.xa_own_detail);
                if crate::ai::menu_row(ui, chosen.is_none(), t.xa_own, &[], own, colors) {
                    choice = Some(String::new());
                    ui.close();
                }
                for name in names {
                    let on = chosen.as_ref() == Some(name);
                    let detail = Some(t.xa_other_detail);
                    if crate::ai::menu_row(ui, on, name, &[], detail, colors) {
                        choice = Some(name.clone());
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button(format!("{}  {}", icons::ADD, t.xa_add)).clicked() {
                    add = true;
                    ui.close();
                }
            });
        });
        if let Some(name) = choice {
            self.choose_agent(name);
        }
        if add {
            crate::view::open_assistant_settings(self);
            self.ai.assistant.agents.add();
        }
    }

    /// Another agent is chosen for the panel: that of VYRON when the name is
    /// empty.
    fn choose_agent(&mut self, name: String) {
        let assistant = &mut self.ai.assistant;
        assistant.focus = true;
        if self.config.settings.ai.agent != name {
            // Both were said of the one before.
            assistant.free = None;
            assistant.blocked = None;
            // What this one is about to be given is said there.
            assistant.to_end = true;
            self.change_settings(|s| s.ai.agent = name);
        }
    }

    /// Opens the settings at the external agent of this name; at the list of
    /// them if it is not there any more.
    pub(crate) fn open_agent(&mut self, name: &str) {
        crate::view::open_assistant_settings(self);
        let all = &self.config.user.ai.external;
        self.ai.assistant.agents.edit(name, all);
    }

    /// After the settings are drawn: does what was asked of the external
    /// agents there.
    pub(crate) fn agents_after(&mut self) {
        let root = self.open_root();
        let agents = &mut self.ai.assistant.agents;
        let all = &self.config.user.ai.external;
        match agents.wants.take() {
            Some(Wants::Choose) => {
                if let Some(program) = self.dialogs.open_file(home().as_deref())
                    && let Some(form) = &mut agents.form
                {
                    form.choose(&program);
                }
            }
            Some(Wants::Save) => {
                let form = agents.form.as_mut();
                if let Some((old, agent)) = form.and_then(|f| f.save(all, root.as_deref())) {
                    agents.form = None;
                    match &old {
                        Some(old) => self.state.rename_agent(old, &agent.name),
                        // Not what an older one of that name was allowed.
                        None => self.state.forget_agent(&agent.name),
                    }
                    self.save_state();
                    self.ai.assistant.blocked = None;
                    self.change_settings(|s| s.ai.put_agent(old.as_deref(), agent));
                }
            }
            Some(Wants::Remove(name)) => {
                self.state.forget_agent(&name);
                self.save_state();
                self.change_settings(|s| s.ai.remove_agent(&name));
            }
            None => {}
        }
        if let Some(form) = &mut self.ai.assistant.agents.form {
            form.look(&self.config.user.ai.external, root.as_deref());
        }
    }
}
