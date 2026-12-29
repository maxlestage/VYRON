//! Which agent works, chosen above the question; and the external ones added,
//! changed and taken away in the settings.

use super::{Wants, home};
use crate::chrome::icon_button;
use crate::icons;
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::containers::menu::MenuButton;
use egui::{Align, Button, Label, Layout, RichText, Ui};
use vyron_agent::external::{Check, Leash};
use vyron_agent::{public, servers};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::task::Task;
use vyron_panels::external::servers::{Trying, Wants as ServerWants};
use vyron_panels::external::{ToCheck, not_given, undecided};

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

    /// Starts the agent of the form for a moment, on the click of the
    /// person: in an empty folder, with nothing of the project. No folder
    /// has to be trusted for it.
    fn try_agent(&mut self, to_check: ToCheck) {
        let check = Check {
            agent: to_check.agent.clone(),
            place: self.agent_copies().folder,
            project: self.open_root(),
            sign_in: to_check.sign_in.clone(),
        };
        let agents = &mut self.ai.assistant.agents;
        let Some(form) = &mut agents.form else {
            return;
        };
        agents.terminal = home().is_some();
        let leash = Leash::default();
        let held = leash.clone();
        let work = Task::spawn("vyron-external-try", &self.repaint, move |w| {
            vyron_agent::external::check(&check, w.stop_flag(), &held, |said| w.send(said))
        });
        form.check_started(to_check.started(work, leash));
    }

    /// Starts the server of the form for a moment, as [`Self::try_agent`]
    /// does for an agent, to see its tools.
    fn try_server(&mut self) {
        let root = self.open_root();
        let place = self.agent_copies().folder;
        let Some(form) = &mut self.ai.assistant.servers.form else {
            return;
        };
        let all = &self.config.user.ai.servers;
        let Some((typed, server)) = form.to_try(all, root.as_deref()) else {
            return;
        };
        let leash = Leash::default();
        let held = leash.clone();
        let work = Task::spawn("vyron-server-try", &self.repaint, move |w| {
            servers::try_it(&server, &place, root.as_deref(), w.stop_flag(), &held)
        });
        form.trial_started(Trying::new(typed, work, leash));
    }

    /// After the settings are drawn: does what was asked of the servers of
    /// tools there.
    pub(crate) fn servers_after(&mut self) {
        let root = self.open_root();
        let servers = &mut self.ai.assistant.servers;
        let all = &self.config.user.ai.servers;
        match servers.wants.take() {
            Some(ServerWants::Choose) => {
                if let Some(program) = self.dialogs.open_file(home().as_deref())
                    && let Some(form) = &mut servers.form
                {
                    form.choose(&program);
                }
            }
            Some(ServerWants::Try) => self.try_server(),
            Some(ServerWants::Save) => {
                let form = servers.form.as_mut();
                if let Some((old, server)) = form.and_then(|form| form.save(all, root.as_deref())) {
                    servers.form = None;
                    self.change_settings(|s| s.ai.put_server(old.as_deref(), server));
                }
            }
            Some(ServerWants::Remove(name)) => {
                self.change_settings(|s| s.ai.remove_server(&name));
            }
            None => {}
        }
        if let Some(form) = &mut self.ai.assistant.servers.form {
            form.look(&self.config.user.ai.servers, root.as_deref());
        }
    }

    /// Takes what came of an agent tried from the settings. Once they are
    /// closed, nobody waits for it: it is stopped.
    pub(super) fn agents_checked(&mut self) {
        if let Some(form) = &mut self.ai.assistant.servers.form {
            match self.config.preferences {
                Some(_) => form.poll(),
                None => form.leave(),
            }
        }
        let agents = &mut self.ai.assistant.agents;
        if agents.store.is_none() {
            agents.store = self.paths.as_ref().map(|paths| paths.agents.clone());
        }
        agents.public_poll(&self.config.user.ai.external);
        let Some(form) = &mut self.ai.assistant.agents.form else {
            return;
        };
        if self.config.preferences.is_none() {
            form.leave();
            return;
        }
        let Some(over) = form.check_over() else {
            return;
        };
        let (how, seconds) = (over.how, over.seconds);
        tracing::debug!(target: "agent", "external agent checked: {how}");
        let said = fill(self.strings().log_agent_checked, &[&seconds]);
        tracing::info!(target: "agent", "{said}");
        if let Some(again) = over.again {
            self.try_agent(again);
        }
    }

    /// Erases the agents VYRON installed that no setting names any more.
    fn agents_sweep(&mut self) {
        let Some(store) = self.paths.as_ref().map(|paths| paths.agents.clone()) else {
            return;
        };
        let used = self.config.user.ai.external.iter();
        let used: Vec<_> = used.map(|agent| agent.program.clone().into()).collect();
        self.ai.assistant.agents.sweeping = Some(Task::spawn(
            "vyron-agents-sweep",
            &self.repaint,
            move |_| {
                public::sweep(&store, &used);
            },
        ));
    }

    /// A terminal, where an agent that has a screen can be opened. Never in
    /// the project: it would work there without a copy.
    pub(super) fn agent_terminal(&mut self) {
        if let Some(home) = home() {
            self.terminal_new_in(home);
        }
    }

    /// After the settings are drawn: does what was asked of the external
    /// agents there. Whether the settings are to be closed.
    pub(crate) fn agents_after(&mut self) -> bool {
        let mut leaves = false;
        let root = self.open_root();
        let store = self.paths.as_ref().map(|paths| paths.agents.clone());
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
            Some(Wants::Check(way)) => {
                let form = agents.form.as_mut();
                let to_check = form.and_then(|f| f.to_check(all, root.as_deref(), way));
                if let Some(to_check) = to_check {
                    self.try_agent(to_check);
                }
            }
            Some(Wants::Terminal) => {
                self.agent_terminal();
                // They are over it. What is typed waits for them.
                leaves = true;
            }
            Some(Wants::Save) => {
                let form = agents.form.as_mut();
                if let Some((old, agent)) = form.and_then(|form| form.save(all, root.as_deref())) {
                    agents.form = None;
                    match &old {
                        Some(old) => self.state.rename_agent(old, &agent.name),
                        // Not what an older one of that name was allowed.
                        None => self.state.forget_agent(&agent.name),
                    }
                    self.save_state();
                    self.ai.assistant.blocked = None;
                    self.change_settings(|s| s.ai.put_agent(old.as_deref(), agent));
                    self.agents_sweep();
                }
            }
            Some(Wants::List) => {
                let address = agents.list_at.clone();
                let address = address.unwrap_or_else(|| public::LIST.to_owned());
                let work = Task::spawn("vyron-agents-list", &self.repaint, move |_| {
                    public::list(&address)
                });
                if let Some(list) = &mut agents.public {
                    list.reads(work);
                }
            }
            Some(Wants::Install(offer)) => {
                if let (Some(list), Some(store)) = (&mut agents.public, store) {
                    let one = offer.clone();
                    let work = Task::spawn("vyron-agent-install", &self.repaint, move |w| {
                        public::install(&one, &store, w.stop_flag(), &mut |doing| w.send(doing))
                    });
                    list.installs(*offer, work);
                }
            }
            Some(Wants::Remove(name)) => {
                self.state.forget_agent(&name);
                self.save_state();
                self.change_settings(|s| s.ai.remove_agent(&name));
                self.agents_sweep();
            }
            None => {}
        }
        if let Some(form) = &mut self.ai.assistant.agents.form {
            form.look(&self.config.user.ai.external, root.as_deref());
        }
        leaves
    }
}
