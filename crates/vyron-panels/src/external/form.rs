//! The external agents in the settings: those the person added, and the form
//! that adds or changes one, so that nobody has a file to write.
//!
//! What is typed is looked at here; the window opens the files, tries the
//! agent, and keeps what is saved.

use super::check::{Checking, Checks, Given, Over, Shown, ToCheck};
use super::public::{Click as OnPublic, Public};
use super::small;
use crate::agent::fold;
use egui::{Align, FontId, Label, Layout, Response, RichText, TextEdit, Ui};
use std::path::{Path, PathBuf};
use vyron_agent::external as engine;
use vyron_agent::known::{self, KNOWN_AGENTS, KnownAgent};
use vyron_agent::public::{self, Offer};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::task::Task;
use vyron_settings::ExternalAgent;

/// The longest name, in characters: it is on a button of the panel.
pub(super) const LONGEST: usize = 40;
/// The widest a field is, in points.
pub(super) const WIDE: f32 = 460.0;

/// The part of the settings about the external agents, while they are open.
#[derive(Default)]
pub struct Agents {
    /// The one being added or changed, in place of the list.
    pub form: Option<Form>,
    /// The forms of the others in which the person typed something, set aside
    /// while this one is there: one for each agent at most.
    aside: Vec<Form>,
    /// What a click asks of the window, once it is drawn.
    pub wants: Option<Wants>,
    /// A terminal can be opened out of the project.
    pub terminal: bool,
    /// The public list, in place of the agents added.
    pub public: Option<Public>,
    /// Where VYRON installs those of that list; none where it cannot.
    pub store: Option<PathBuf>,
    /// Another list than the public one.
    pub list_at: Option<String>,
    /// What erases the agents installed that no setting names any more.
    pub sweeping: Option<Task<()>>,
    /// The one about to be taken away, by its name: the person is asked.
    removing: Option<String>,
    /// The settings scroll to this part when they are drawn.
    show: bool,
}

/// What a click in this part of the settings asks of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wants {
    /// Choose the program among the files.
    Choose,
    /// Save what is typed, if nothing is wrong with it: see [`Form::save`].
    Save,
    /// Try the agent as typed, signing in first by the way of this id: see
    /// [`Form::to_check`].
    Check(Option<String>),
    /// Open a terminal, where the person signs in to the agent.
    Terminal,
    /// Take the agent of this name away.
    Remove(String),
    /// Read the public list: see [`Public::reads`].
    List,
    /// Install this one of it: see [`Public::installs`].
    Install(Box<Offer>),
}

/// What is wrong with what is typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Bad {
    /// No name, or that of another one.
    Name,
    /// The program is not there.
    Program,
    /// It is no address where VYRON goes.
    Address,
    /// It is a file of the project open.
    Inside,
    /// An argument is a file of the project open: its path there.
    Argument(String),
    /// An argument looks like a password or a key.
    Secret,
    /// A line is not the name of a variable.
    Variable,
}

impl Bad {
    /// It, for the person.
    pub fn text(&self, t: &Strings) -> String {
        match self {
            Bad::Name => t.xa_bad_name.to_owned(),
            Bad::Program => t.xa_bad_program.to_owned(),
            Bad::Address => t.ts_bad_address.to_owned(),
            Bad::Inside => t.xa_bad_inside.to_owned(),
            Bad::Argument(file) => fill(t.xa_bad_argument, &[file]),
            Bad::Secret => t.xa_bad_secret.to_owned(),
            Bad::Variable => t.xa_bad_variable.to_owned(),
        }
    }
}

/// What is wrong with this name, beside those of the others.
pub(super) fn wrong_name<'a>(name: &str, others: impl IntoIterator<Item = &'a str>) -> Option<Bad> {
    let name = name.trim();
    let low = name.to_lowercase();
    let wrong = name.is_empty()
        || name.chars().count() > LONGEST
        || name.chars().any(char::is_control)
        || others.into_iter().any(|other| other.to_lowercase() == low);
    wrong.then_some(Bad::Name)
}

/// All that is wrong with how a program is to be started. `root` is the
/// project open.
pub(super) fn wrong_start(
    found: Option<&Path>,
    args: &[String],
    keep: &[String],
    root: Option<&Path>,
) -> Vec<Bad> {
    let mut bad = Vec::new();
    let mut program = engine::External {
        program: found.unwrap_or(Path::new("")).to_owned(),
        ..engine::External::default()
    };
    let from = |program: &engine::External| engine::from_project(program, root?);
    if found.is_none() {
        bad.push(Bad::Program);
    } else if from(&program).is_some() {
        bad.push(Bad::Inside);
        program.program = PathBuf::new();
    }
    program.args = args.to_vec();
    if let Some(file) = from(&program) {
        bad.push(Bad::Argument(file));
    }
    if !engine::secret_arguments(args).is_empty() {
        bad.push(Bad::Secret);
    }
    if !keep.iter().all(|name| is_variable(name)) {
        bad.push(Bad::Variable);
    }
    bad
}

/// The program typed, by its full path: `PATH` may name folders by where
/// VYRON was started.
pub(super) fn find(program: &str) -> Option<PathBuf> {
    let program = Some(program.trim()).filter(|p| !p.is_empty())?;
    let found = vyron_core::process::which(program)?;
    Some(std::path::absolute(&found).unwrap_or(found))
}

/// The form of an agent, as typed.
#[derive(Default)]
pub struct Form {
    /// The name it has in the settings; none for a new one.
    editing: Option<String>,
    name: String,
    program: String,
    /// One per line, as the two after.
    args: String,
    keep: String,
    asks: String,
    /// What VYRON understands of the project is not lent to it.
    alone: bool,
    /// What most agents do not need is shown.
    advanced: bool,
    /// The program, by its full path.
    found: Option<PathBuf>,
    bad: Vec<Bad>,
    /// It could not be saved: what is wrong is looked for again as the person
    /// types.
    tried: bool,
    /// The same, but its name was not asked for: it was only checked.
    checked: bool,
    /// It was refused just now: the first thing wrong is brought into view.
    refused: bool,
    /// Something was typed since it was last looked at.
    changed: bool,
    /// Something of it is the work of the person: it is not thrown away.
    touched: bool,
    /// It was left and comes back so: the person is told.
    kept: bool,
    /// The modes are among it. Otherwise those of the settings stay, which a
    /// turn may change while this form is open.
    asks_touched: bool,
    /// The keyboard goes to the name.
    focus: bool,
    /// The agents found on the computer, to fill the form with one.
    offered: Vec<(&'static KnownAgent, PathBuf)>,
    /// The agent as tried from here.
    checks: Checks,
}

/// The lines typed in a field, without the empty ones.
pub(super) fn lines(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

/// Whether it is the name of a variable, and nothing more.
pub(super) fn is_variable(name: &str) -> bool {
    let first = name.chars().next();
    first.is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Form {
    /// The form of an agent already added.
    fn of(agent: &ExternalAgent) -> Form {
        Form {
            editing: Some(agent.name.clone()),
            name: agent.name.clone(),
            program: agent.program.clone(),
            args: agent.args.join("\n"),
            keep: agent.keep.join("\n"),
            asks: agent.asks.join("\n"),
            alone: !agent.lends,
            advanced: !agent.keep.is_empty(),
            changed: true,
            ..Form::default()
        }
    }

    /// The person chose this file as its program.
    pub fn choose(&mut self, program: &Path) {
        self.program = program.display().to_string();
        self.changed = true;
        self.touched = true;
    }

    /// Fills the form for this agent, found there. Nothing starts, nothing
    /// is saved.
    fn fill(&mut self, agent: &KnownAgent, program: &Path) {
        agent.name.clone_into(&mut self.name);
        self.args = agent.args.join("\n");
        self.keep = agent.keep.join("\n");
        self.advanced |= !agent.keep.is_empty();
        self.choose(program);
    }

    /// The same, for an agent of the public list just installed.
    fn fill_with(&mut self, offer: &Offer, program: &Path) {
        self.name = offer.name.chars().take(LONGEST).collect();
        self.args = offer.args.join("\n");
        self.choose(program);
    }

    /// What to check, if nothing is wrong with it; a name is not needed.
    /// `sign_in` is the way to sign in that was clicked, if one was.
    pub fn to_check(
        &mut self,
        all: &[ExternalAgent],
        root: Option<&Path>,
        sign_in: Option<String>,
    ) -> Option<ToCheck> {
        self.found = find(&self.program);
        self.checked = true;
        self.look_for_wrong(all, root);
        self.refused = self.bad.iter().any(|bad| *bad != Bad::Name);
        self.advanced |= self.bad.contains(&Bad::Variable);
        let program = self.found.clone().filter(|_| !self.refused)?;
        let typed = self.typed();
        let agent = engine::External {
            name: self.called(),
            program,
            args: typed.args,
            keep: typed.keep,
            asks: typed.asks,
        };
        Some(ToCheck::new(agent, self.given(), sign_in))
    }

    /// A check of it is at work.
    pub fn check_started(&mut self, check: Checking) {
        self.checks.start(check);
    }

    /// Takes what came of the check at work, once it ended.
    pub fn check_over(&mut self) -> Option<Over> {
        self.checks.poll()
    }

    /// The person comes from a task refused because they are not signed in to
    /// the agent: how to is shown with what comes of a check, whatever it is.
    pub fn to_sign_in(&mut self) {
        self.checks.show_ways();
    }

    /// Nobody looks at the form any more: what it tries is stopped at once.
    /// What is typed stays.
    pub fn leave(&mut self) {
        self.checks.leave();
    }

    /// The name of the agent in a sentence: that of its program while it has
    /// none.
    fn called(&self) -> String {
        let name = self.name.trim();
        if !name.is_empty() {
            return name.to_owned();
        }
        let program = Path::new(self.program.trim());
        let file = program.file_name().unwrap_or(program.as_os_str());
        file.to_string_lossy().into_owned()
    }

    /// What of it a check depends on.
    fn given(&self) -> Given {
        Given {
            program: self.program.trim().to_owned(),
            args: lines(&self.args),
            keep: lines(&self.keep),
        }
    }

    /// Looks for the program typed, and again for what is wrong once the
    /// person tried to save. `all` are the agents there are, `root` the
    /// project open. Costs nothing while nothing is typed.
    pub fn look(&mut self, all: &[ExternalAgent], root: Option<&Path>) {
        if std::mem::take(&mut self.changed) {
            self.found = find(&self.program);
            if self.tried || self.checked {
                self.look_for_wrong(all, root);
            }
        }
    }

    /// Looks for all that is wrong; the name counts once the person tried to
    /// save.
    fn look_for_wrong(&mut self, all: &[ExternalAgent], root: Option<&Path>) {
        self.bad = self.wrong(all, root);
        if !self.tried {
            self.bad.retain(|bad| *bad != Bad::Name);
        }
    }

    /// What to save, and the name it had: only when nothing is wrong.
    pub fn save(
        &mut self,
        all: &[ExternalAgent],
        root: Option<&Path>,
    ) -> Option<(Option<String>, ExternalAgent)> {
        // Installed since it was typed, or gone.
        self.found = find(&self.program);
        self.tried = true;
        self.look_for_wrong(all, root);
        // Out of sight, it could not be corrected.
        self.refused = !self.bad.is_empty();
        self.advanced |= self.bad.contains(&Bad::Variable);
        let found = self.found.as_ref().filter(|_| self.bad.is_empty())?;
        let mut agent = ExternalAgent {
            program: found.display().to_string(),
            ..self.typed()
        };
        let saved = (self.own(all)).and_then(|i| all.get(i));
        if let Some(saved) = saved.filter(|_| !self.asks_touched) {
            agent.asks.clone_from(&saved.asks);
        }
        Some((self.editing.clone(), agent))
    }

    /// The agent, as typed.
    fn typed(&self) -> ExternalAgent {
        ExternalAgent {
            name: self.name.trim().to_owned(),
            program: self.program.trim().to_owned(),
            args: lines(&self.args),
            keep: lines(&self.keep),
            asks: lines(&self.asks),
            lends: !self.alone,
        }
    }

    /// The place of this agent among those there are, if it is one of them;
    /// two may have the same name in a file written by hand.
    fn own(&self, all: &[ExternalAgent]) -> Option<usize> {
        let name = self.editing.as_ref()?;
        all.iter().position(|agent| agent.name == *name)
    }

    /// All that is wrong with what is typed.
    fn wrong(&self, all: &[ExternalAgent], root: Option<&Path>) -> Vec<Bad> {
        let typed = self.typed();
        // Itself is not another one.
        let own = self.own(all);
        let others = all.iter().enumerate().filter(|(i, _)| Some(*i) != own);
        let others = others.map(|(_, agent)| agent.name.as_str());
        let mut bad = Vec::from_iter(wrong_name(&typed.name, others));
        let found = self.found.as_deref();
        bad.extend(wrong_start(found, &typed.args, &typed.keep, root));
        bad
    }

    /// Says what is wrong under a field, if it is one of `kinds`.
    fn told(&mut self, ui: &mut Ui, t: &Strings, colors: &Palette, of: impl Fn(&Bad) -> bool) {
        for bad in self.bad.iter().filter(|bad| of(bad)) {
            let text = bad.text(t);
            small(ui, format!("{}  {text}", icons::ERROR), colors.error);
            if std::mem::take(&mut self.refused) {
                let said = egui::Rect::from_min_max(ui.min_rect().left_bottom(), ui.cursor().min);
                ui.scroll_to_rect(said.expand(60.0), None);
            }
        }
    }

    /// Draws the form: what a click asks of the window, and whether the
    /// person gives it up. `all` are the agents there are; `terminal` is
    /// whether one can be opened.
    fn show(
        &mut self,
        ui: &mut Ui,
        all: &[ExternalAgent],
        terminal: bool,
        t: &Strings,
        colors: &Palette,
    ) -> (Option<Wants>, bool) {
        let muted = colors.text_muted;
        let wide = ui.available_width().min(WIDE);
        let mut wants = None;
        let mut typed = false;
        // Whose settings these are: the name in the field can be another one.
        let of = match &self.editing {
            Some(name) => fill(t.xa_form_of, &[name]),
            None => t.xa_form_new.to_owned(),
        };
        let of = RichText::new(of).size(13.0).strong().color(colors.text);
        ui.add(Label::new(of).wrap());
        if self.kept {
            small(ui, t.xa_form_kept, muted);
        }
        self.offers(ui, all, t, colors);
        let title = |ui: &mut Ui, text: &str| -> egui::Id {
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(12.5).color(colors.text))
                .id
        };
        let id = title(ui, t.xa_name);
        let field = TextEdit::singleline(&mut self.name)
            .hint_text(t.xa_name_hint)
            .char_limit(LONGEST)
            .desired_width(wide);
        let r = ui.add(field).labelled_by(id);
        if std::mem::take(&mut self.focus) {
            r.request_focus();
        }
        typed |= r.changed();
        self.told(ui, t, colors, |bad| *bad == Bad::Name);

        let id = title(ui, t.xa_program);
        ui.horizontal_wrapped(|ui| {
            let field = TextEdit::singleline(&mut self.program)
                .hint_text(t.xa_program_hint)
                .desired_width((wide - 100.0).max(120.0));
            typed |= ui.add(field).labelled_by(id).changed();
            if ui.button(t.ms_choose).clicked() {
                wants = Some(Wants::Choose);
            }
        });
        if let Some(found) = &self.found {
            small(ui, fill(t.xa_found, &[&found.display()]), muted);
        }
        let of_program = |bad: &Bad| matches!(bad, Bad::Program | Bad::Inside);
        self.told(ui, t, colors, of_program);

        let list = |ui: &mut Ui, text: &mut String, id: egui::Id| -> Response {
            let field = TextEdit::multiline(text)
                .font(egui::TextStyle::Monospace)
                .desired_rows(2)
                .desired_width(wide);
            ui.add(field).labelled_by(id)
        };
        let id = title(ui, t.xa_args);
        typed |= list(ui, &mut self.args, id).changed();
        small(ui, t.xa_args_hint, muted);
        let of_args = |bad: &Bad| matches!(bad, Bad::Argument(_) | Bad::Secret);
        self.told(ui, t, colors, of_args);

        ui.add_space(4.0);
        let mut lends = !self.alone;
        if ui.checkbox(&mut lends, t.xa_lends).changed() {
            self.alone = !lends;
            typed = true;
        }
        small(ui, t.xa_lends_hint, muted);
        ui.add_space(4.0);
        fold(ui, &mut self.advanced, t.xa_advanced, muted, false);
        if self.advanced {
            let id = title(ui, t.xa_keep);
            typed |= list(ui, &mut self.keep, id).changed();
            small(ui, t.xa_keep_hint, muted);
            self.told(ui, t, colors, |bad| *bad == Bad::Variable);
            let id = title(ui, t.xa_modes);
            if list(ui, &mut self.asks, id).changed() {
                typed = true;
                self.asks_touched = true;
            }
            small(ui, t.xa_modes_hint, muted);
        }
        ui.add_space(8.0);
        let shown = Shown {
            name: self.called(),
            given: self.given(),
            terminal,
            t,
            colors,
        };
        let (asked, mode) = shown.show(ui, &mut self.checks, &self.asks);
        wants = wants.or(asked);
        if let Some(mode) = mode {
            self.asks = mode;
            self.asks_touched = true;
            self.touched = true;
        }
        self.changed |= typed;
        self.touched |= typed;
        ui.add_space(8.0);
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            if vyron_panel::chrome::primary(ui, true, t.save.to_owned(), colors) {
                wants = Some(Wants::Save);
            }
            cancel = ui.button(t.cancel).clicked();
        });
        (wants, cancel)
    }

    /// The agents found on the computer that are not among `all` yet: a
    /// click fills the fields.
    fn offers(&mut self, ui: &mut Ui, all: &[ExternalAgent], t: &Strings, colors: &Palette) {
        let new = |(agent, program): &&(&'static KnownAgent, PathBuf)| {
            let low = agent.name.to_lowercase();
            !all.iter()
                .any(|a| a.name.to_lowercase() == low || Path::new(&a.program) == program)
        };
        let new: Vec<(&KnownAgent, PathBuf)> = self.offered.iter().filter(new).cloned().collect();
        if new.is_empty() {
            return;
        }
        small(ui, t.xc_found_title, colors.text);
        ui.horizontal_wrapped(|ui| {
            for (agent, program) in &new {
                let label = fill(t.xc_found_use, &[&agent.name]);
                let button = ui
                    .button(label)
                    .on_hover_text(program.display().to_string());
                if button.clicked() {
                    self.fill(agent, program);
                }
            }
        });
    }
}

impl Agents {
    /// Opens the form of a new agent. As in [`Agents::edit`], the one there is
    /// goes aside with what the person typed in it, and comes back when it is
    /// asked for: a click elsewhere does not lose their work, and never opens
    /// the settings of another agent.
    pub fn add(&mut self) {
        self.set_aside();
        self.form = self.take_back(None).or_else(|| {
            Some(Form {
                focus: true,
                offered: known::found(KNOWN_AGENTS, vyron_core::process::which),
                ..Form::default()
            })
        });
    }

    /// Takes what came of the public list. An agent just installed fills the
    /// form: that of the one of this name when there is one, so that an update
    /// keeps what the person chose for it.
    pub fn public_poll(&mut self, all: &[ExternalAgent]) {
        let Some((offer, program)) = self.public.as_mut().and_then(Public::poll) else {
            return;
        };
        self.public = None;
        // In the store only: another folder of the computer may have its name.
        let home = self.store.as_ref().map(|store| store.join(&offer.id));
        let same = |agent: &&ExternalAgent| {
            let home = home.as_deref();
            home.is_some_and(|home| Path::new(&agent.program).starts_with(home))
        };
        match all.iter().find(same) {
            Some(agent) => {
                self.edit(&agent.name, all);
                if let Some(form) = &mut self.form {
                    form.args = offer.args.join("\n");
                    form.choose(&program);
                }
            }
            None => {
                self.set_aside();
                let mut form = Form::default();
                form.fill_with(&offer, &program);
                self.form = Some(form);
            }
        }
    }

    /// Opens the form of this agent, or the list when it is none of them.
    pub fn edit(&mut self, name: &str, all: &[ExternalAgent]) {
        self.set_aside();
        self.form = (all.iter().find(|agent| agent.name == name)).map(|agent| {
            self.take_back(Some(name))
                .unwrap_or_else(|| Form::of(agent))
        });
    }

    /// Makes room for another form, and keeps the one there is if the person
    /// typed something in it.
    fn set_aside(&mut self) {
        self.show = true;
        self.removing = None;
        if let Some(mut form) = self.form.take().filter(|form| form.touched) {
            form.leave();
            form.kept = true;
            self.aside.push(form);
        }
    }

    /// The form of this agent, or of the new one, if it was set aside.
    fn take_back(&mut self, editing: Option<&str>) -> Option<Form> {
        let same = |form: &Form| form.editing.as_deref() == editing;
        let at = self.aside.iter().position(same)?;
        Some(self.aside.swap_remove(at))
    }

    /// Draws the agents added, or the form of one of them.
    pub fn rows(&mut self, ui: &mut Ui, all: &[ExternalAgent], t: &Strings, colors: &Palette) {
        let top = ui.cursor().min;
        if let Some(form) = &mut self.form {
            let (wants, cancel) = form.show(ui, all, self.terminal, t, colors);
            self.wants = wants.or(self.wants.take());
            if cancel {
                self.form = None;
            }
        } else if let Some(public) = &mut self.public {
            match public.show(ui, t, colors) {
                Some(OnPublic::Read) => self.wants = Some(Wants::List),
                Some(OnPublic::Install(offer)) => self.wants = Some(Wants::Install(offer)),
                Some(OnPublic::Close) => self.public = None,
                None => {}
            }
        } else {
            self.list(ui, all, t, colors);
        }
        if std::mem::take(&mut self.show) {
            // The title of this part, above, is seen too.
            let all = egui::Rect::from_min_max(top, ui.min_rect().max).expand(132.0);
            ui.scroll_to_rect(all, Some(Align::Min));
        }
    }

    fn list(&mut self, ui: &mut Ui, all: &[ExternalAgent], t: &Strings, colors: &Palette) {
        if all.is_empty() {
            small(ui, t.xa_none, colors.text_muted);
        }
        let mut edit = None;
        let shown = all.iter();
        let shown = shown.map(|a| (a.name.as_str(), a.program.as_str(), None));
        let ours = |path: &str| {
            let store = self.store.as_deref();
            store.is_some_and(|store| public::is_here(store, Path::new(path)))
        };
        match listed(ui, shown, &mut self.removing, &ours, t, colors) {
            Some(Click::Edit(name)) => edit = Some(name),
            Some(Click::Remove(name)) => {
                // With what was typed about it.
                self.take_back(Some(&name));
                self.wants = Some(Wants::Remove(name));
            }
            None => {}
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("{}  {}", icons::ADD, t.xa_add)).clicked() {
                self.add();
            }
            if self.store.is_some() {
                let see = ui.button(t.xp_see).on_hover_text(t.xp_see_help);
                if see.clicked() {
                    self.public = Some(Public::default());
                    self.wants = Some(Wants::List);
                }
            }
        });
        if let Some(name) = edit {
            self.edit(&name, all);
        }
    }
}

/// What was clicked in a list of programs, by the name of one.
pub(super) enum Click {
    Edit(String),
    /// The person said yes.
    Remove(String),
}

/// Draws programs of the settings, each with its name, its path and maybe a
/// word on it. `removing` is the one about to be taken away.
pub(super) fn listed<'a>(
    ui: &mut Ui,
    all: impl Iterator<Item = (&'a str, &'a str, Option<&'a str>)>,
    removing: &mut Option<String>,
    // Whether VYRON installed the program at this path: it erases it too.
    ours: &dyn Fn(&str) -> bool,
    t: &Strings,
    colors: &Palette,
) -> Option<Click> {
    let mut click = None;
    let mut any = false;
    for (name, path, word) in all {
        any = true;
        ui.separator();
        if removing.as_deref() == Some(name) {
            let sure = match ours(path) {
                true => t.xp_remove_sure,
                false => t.xa_remove_sure,
            };
            small(ui, fill(sure, &[&name]), colors.text);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t.xa_remove).clicked() {
                    click = Some(Click::Remove(name.to_owned()));
                    *removing = None;
                }
                if ui.button(t.cancel).clicked() {
                    *removing = None;
                }
            });
            continue;
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t.xa_remove).clicked() {
                    *removing = Some(name.to_owned());
                }
                if ui.button(t.xa_edit).clicked() {
                    click = Some(Click::Edit(name.to_owned()));
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    let mut shown = name.to_owned();
                    if let Some(word) = word {
                        shown = format!("{shown} · {word}");
                    }
                    let shown = RichText::new(shown).strong().color(colors.text);
                    ui.add(Label::new(shown).truncate());
                    program(ui, path, colors);
                });
            });
        });
    }
    if any {
        ui.separator();
    }
    click
}

/// The program of an agent, on one line: its end is what tells it, so that a
/// long path loses its start.
fn program(ui: &mut Ui, path: &str, colors: &Palette) {
    let font = FontId::monospace(11.5);
    let one = ui.fonts_mut(|f| f.glyph_width(&font, 'm')).max(1.0);
    let room = (ui.available_width() / one) as usize;
    let long = path.chars().count();
    let shown = if long > room {
        let end: String = path.chars().skip(long - room.saturating_sub(1)).collect();
        format!("…{end}")
    } else {
        path.to_owned()
    };
    let text = RichText::new(shown).font(font).color(colors.text_muted);
    ui.add(Label::new(text).truncate()).on_hover_text(path);
}

#[cfg(test)]
mod tests {
    use super::super::check::tests::checked;
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_core::Locale;
    use vyron_panel::fake::Fake;

    /// The part of the settings on stage, with what the window does of it.
    struct Part {
        agents: Agents,
        all: Vec<ExternalAgent>,
        root: Option<PathBuf>,
        saved: Vec<(Option<String>, ExternalAgent)>,
        removed: Vec<String>,
        to_check: Vec<ToCheck>,
        listed: bool,
        installed: Option<Offer>,
        t: &'static Strings,
        wide: f32,
    }

    fn part(locale: Locale, all: Vec<ExternalAgent>) -> Part {
        Part {
            agents: Agents::default(),
            all,
            root: None,
            saved: Vec::new(),
            removed: Vec::new(),
            to_check: Vec::new(),
            listed: false,
            installed: None,
            t: locale.strings(),
            wide: 560.0,
        }
    }

    fn drawn(part: Part) -> Stage<Part> {
        Stage::with(Fake::default(), part, |ui, part, _, _, colors| {
            ui.set_max_width(part.wide);
            part.agents.rows(ui, &part.all, part.t, colors);
            let root = part.root.as_deref();
            match part.agents.wants.take() {
                Some(Wants::Save) => {
                    let form = part.agents.form.as_mut().unwrap();
                    part.saved.extend(form.save(&part.all, root));
                }
                Some(Wants::Remove(name)) => part.removed.push(name),
                Some(Wants::Check(way)) => {
                    let form = part.agents.form.as_mut().unwrap();
                    part.to_check.extend(form.to_check(&part.all, root, way));
                }
                Some(Wants::List) => part.listed = true,
                Some(Wants::Install(offer)) => part.installed = Some(*offer),
                Some(Wants::Choose | Wants::Terminal) | None => {}
            }
            if let Some(form) = &mut part.agents.form {
                form.look(&part.all, root);
            }
            false
        })
    }

    /// A program there is on any computer that runs this test.
    fn here() -> String {
        std::env::current_exe().unwrap().display().to_string()
    }

    fn nora() -> ExternalAgent {
        ExternalAgent {
            name: "Agent of Nora".into(),
            program: here(),
            args: vec!["--talk".into(), "with a space".into()],
            keep: vec!["NORA_KEY".into()],
            asks: vec!["ask".into()],
            lends: true,
        }
    }

    fn typed(change: impl FnOnce(&mut Form)) -> Form {
        let mut form = Form {
            name: " Other ".into(),
            program: format!(" {} ", here()),
            args: "--talk\n\n  --level=2 \n".into(),
            ..Form::default()
        };
        change(&mut form);
        form
    }

    #[test]
    fn what_is_typed_is_saved_clean() {
        let all = [nora()];
        let (old, agent) = typed(|_| {}).save(&all, None).unwrap();
        assert_eq!(old, None);
        let expected = ExternalAgent {
            name: "Other".into(),
            program: here(),
            args: vec!["--talk".into(), "--level=2".into()],
            ..ExternalAgent::default()
        };
        assert_eq!(agent, expected);
        // One already there comes back as it was, its own name not taken.
        let (old, agent) = Form::of(&all[0]).save(&all, None).unwrap();
        assert_eq!(old.as_deref(), Some("Agent of Nora"));
        assert_eq!(agent, all[0]);
    }

    #[test]
    fn what_is_wrong_is_not_saved() {
        let all = [nora()];
        let project = Folder::with(&[("run.sh", ""), ("tools/agent", "")]);
        let root = project.0.as_path();
        let wrong = |change: &dyn Fn(&mut Form)| {
            let mut form = typed(change);
            assert_eq!(form.save(&all, Some(root)), None);
            form.bad
        };
        assert_eq!(wrong(&|f| f.name = "  ".into()), [Bad::Name]);
        assert_eq!(wrong(&|f| f.name = "agent OF nora".into()), [Bad::Name]);
        assert_eq!(wrong(&|f| f.name = "n".repeat(41)), [Bad::Name]);
        assert_eq!(wrong(&|f| f.program = String::new()), [Bad::Program]);
        let gone = "no-such-agent-of-nora";
        assert_eq!(wrong(&|f| f.program = gone.into()), [Bad::Program]);
        let inside = root.join("tools").join("agent").display().to_string();
        assert_eq!(wrong(&|f| f.program = inside.clone()), [Bad::Inside]);
        let file = Bad::Argument("run.sh".into());
        assert_eq!(
            wrong(&|f| f.args = "--with=run.sh".into()),
            std::slice::from_ref(&file)
        );
        // Both are told at once.
        let both = wrong(&|f| {
            f.program = inside.clone();
            f.args = "run.sh".into();
        });
        assert_eq!(both, [Bad::Inside, file.clone()]);
        assert_eq!(
            wrong(&|f| f.args = "--token\nof-nora".into()),
            [Bad::Secret]
        );
        for line in ["NORA_KEY=1", "NORA KEY", "1_KEY", "é"] {
            let bad = wrong(&|f| f.keep = format!("NORA_ID\n{line}"));
            assert_eq!(bad, [Bad::Variable], "{line}");
        }
        // Without a project, there is nothing to compare with: the launch
        // does.
        assert!(
            typed(|f| f.args = "run.sh".into())
                .save(&all, None)
                .is_some()
        );
        assert!(typed(|f| f.keep = "_K1".into()).save(&all, None).is_some());
    }

    #[test]
    fn what_is_wrong_is_told_under_its_field_and_goes_once_corrected() {
        let mut stage = drawn(part(Locale::En, Vec::new()));
        let t = Locale::En.strings();
        stage.assert_shows(&[t.xa_none]);
        stage.click(t.xa_add);
        // Three fields, and what is lent to it: no more.
        stage.assert_shows(&[t.xa_name, t.xa_program, t.xa_args, t.xa_args_hint]);
        stage.assert_shows(&[t.xa_lends, t.xa_lends_hint]);
        stage.assert_hides(&[t.xa_none, t.xa_keep, t.xa_modes, t.xa_bad_name]);
        stage.click(t.save);
        stage.assert_shows(&[t.xa_bad_name, t.xa_bad_program]);
        assert!(stage.view().saved.is_empty());
        let form = stage.view().agents.form.as_mut().unwrap();
        form.name = "Agent of Nora".into();
        form.choose(Path::new(&here()));
        form.keep = "NORA_KEY=1".into();
        stage.draw();
        stage.assert_hides(&[t.xa_bad_name, t.xa_bad_program]);
        stage.assert_shows(&[&fill(t.xa_found, &[&here()])]);
        // What is wrong out of sight is shown.
        stage.click(t.save);
        stage.assert_shows(&[t.xa_bad_variable, t.xa_keep_hint, t.xa_modes_hint]);
        let form = stage.view().agents.form.as_mut().unwrap();
        form.keep = "NORA_KEY".into();
        form.changed = true;
        stage.draw();
        stage.assert_hides(&[t.xa_bad_variable]);
        stage.click(t.save);
        let saved = &stage.view().saved;
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].1.keep, ["NORA_KEY"]);
        assert!(saved[0].1.lends, "unless the person says no");
        stage.click(t.xa_lends);
        stage.click(t.save);
        let saved = &stage.view().saved;
        assert!(!saved[1].1.lends);
        // It opens as it was saved.
        assert!(!Form::of(&saved[1].1).typed().lends);
        stage.click(t.cancel);
        stage.assert_shows(&[t.xa_none]);
    }

    #[test]
    fn what_is_typed_is_checked_without_a_name() {
        let mut stage = drawn(part(Locale::En, vec![nora()]));
        let t = Locale::En.strings();
        stage.click(t.xa_add);
        // Beside the button before any click.
        stage.assert_shows(&[t.xc_check, t.xc_about]);
        stage.click(t.xc_check);
        stage.assert_shows(&[t.xa_bad_program]);
        stage.assert_hides(&[t.xa_bad_name]);
        assert!(stage.view().to_check.is_empty());
        let form = stage.view().agents.form.as_mut().unwrap();
        form.choose(Path::new(&here()));
        form.args = "--talk\n--token=of-nora".into();
        form.keep = "NORA_KEY=1".into();
        stage.draw();
        stage.click(t.xc_check);
        // Never on a command line, nor out of sight.
        stage.assert_shows(&[t.xa_bad_secret, t.xa_bad_variable]);
        assert!(stage.view().to_check.is_empty());
        let form = stage.view().agents.form.as_mut().unwrap();
        form.args = "--talk".into();
        form.keep = "NORA_KEY".into();
        stage.click(t.xc_check);
        let checked = &stage.view().to_check[0];
        assert_eq!(checked.agent.program, PathBuf::from(here()));
        assert_eq!(checked.agent.args, ["--talk"]);
        assert_eq!(checked.agent.keep, ["NORA_KEY"]);
        assert!(here().ends_with(&checked.agent.name), "that of its file");
        assert!(stage.view().saved.is_empty(), "nothing is saved");
        // Its name is asked for once it is saved.
        stage.click(t.save);
        stage.assert_shows(&[t.xa_bad_name]);
    }

    #[test]
    fn a_result_is_for_what_was_typed() {
        let t = Locale::En.strings();
        let result = |change: fn(&mut Form)| {
            let mut stage = drawn(part(Locale::En, vec![nora()]));
            stage.click(t.xa_edit);
            let form = stage.view().agents.form.as_mut().unwrap();
            let checked = checked(engine::Found::Ready);
            form.checks = Checks::told_so(form.given(), Some(checked), false);
            stage.draw();
            stage.assert_shows(&[t.xc_ok]);
            change(stage.view().agents.form.as_mut().unwrap());
            stage.draw();
            assert_ne!(stage.shows(t.xc_ok), stage.shows(t.xc_changed));
            stage.shows(t.xc_ok)
        };
        assert!(result(|form| form.name = "Another".into()));
        assert!(result(|form| form.asks = "free".into()));
        assert!(result(|form| form.args.push('\n')), "it says the same");
        assert!(!result(|form| form.program.push('2')));
        assert!(!result(|form| form.args = "--other".into()));
        assert!(!result(|form| form.keep.clear()));
    }

    #[test]
    fn a_mode_kept_by_a_turn_is_not_taken_back() {
        let mut meanwhile = [nora()];
        meanwhile[0].asks = vec!["careful".into()];
        let mut form = Form::of(&nora());
        let (_, agent) = form.save(&meanwhile, None).unwrap();
        assert_eq!(agent.asks, ["careful"]);
        // Chosen by the person, in the form, it is the one.
        let mut stage = drawn(part(Locale::En, vec![nora()]));
        stage.tall(1600.0);
        let t = Locale::En.strings();
        stage.click(t.xa_edit);
        let form = stage.view().agents.form.as_mut().unwrap();
        let checked = checked(engine::Found::Ready);
        form.checks = Checks::told_so(form.given(), Some(checked), false);
        stage.draw();
        stage.click("Free (current mode)");
        stage.view().all = meanwhile.to_vec();
        stage.draw();
        stage.click(t.save);
        assert_eq!(stage.view().saved[0].1.asks, ["free"]);
    }

    #[test]
    fn what_is_typed_is_not_lost_to_a_click_elsewhere() {
        let all = [nora()];
        let mut agents = Agents::default();
        let name = |agents: &Agents| agents.form.as_ref().map(|form| form.name.clone());
        agents.edit("Agent of Nora", &all);
        agents.add();
        assert_eq!(name(&agents).as_deref(), Some(""), "nothing was typed");
        agents.edit("Agent of Nora", &all);
        assert_eq!(name(&agents).as_deref(), Some("Agent of Nora"));
        agents.edit("Taken away", &all);
        assert_eq!(name(&agents), None, "the list");
        agents.add();
        let form = agents.form.as_mut().unwrap();
        form.name = "Half typed".into();
        form.choose(Path::new("/tools/half"));
        // Another one opens its own form, and never this one.
        agents.edit("Agent of Nora", &all);
        assert_eq!(name(&agents).as_deref(), Some("Agent of Nora"));
        assert!(!agents.form.as_ref().unwrap().kept);
        agents.add();
        assert_eq!(name(&agents).as_deref(), Some("Half typed"));
        assert!(agents.form.as_ref().unwrap().kept);
    }

    #[test]
    fn a_form_says_whose_it_is() {
        let second = ExternalAgent {
            name: "Second".into(),
            ..nora()
        };
        let mut stage = drawn(part(Locale::En, vec![nora(), second]));
        stage.tall(1600.0);
        let t = Locale::En.strings();
        let of = |name: &str| fill(t.xa_form_of, &[&name]);
        stage.view().agents.edit("Agent of Nora", &[nora()]);
        stage.draw();
        stage.assert_shows(&[&of("Agent of Nora")]);
        let form = stage.view().agents.form.as_mut().unwrap();
        form.checks = Checks::told_so(form.given(), Some(checked(engine::Found::Ready)), false);
        stage.draw();
        // A click on a mode is work too.
        stage.click("Free (current mode)");
        // What was started for one is not told of another, nor saved as it.
        stage.view().agents.add();
        stage.draw();
        stage.assert_shows(&[t.xa_form_new]);
        stage.assert_hides(&[&of("Agent of Nora"), t.xa_form_kept]);
        let form = stage.view().agents.form.as_mut().unwrap();
        form.name = "Third".into();
        form.choose(Path::new(&here()));
        stage.draw();
        stage.click(t.save);
        let (old, agent) = stage.view().saved.pop().unwrap();
        assert_eq!((old, agent.name.as_str()), (None, "Third"));
        let all = stage.view().all.clone();
        stage.view().agents.edit("Second", &all);
        stage.draw();
        stage.assert_shows(&[&of("Second")]);
        stage.assert_hides(&[t.xa_form_kept]);
        // Back to the first one, as it was left.
        stage.view().agents.edit("Agent of Nora", &all);
        stage.draw();
        stage.assert_shows(&[&of("Agent of Nora"), t.xa_form_kept]);
        assert_eq!(stage.view().agents.form.as_ref().unwrap().asks, "free");
        // Given up, it does not come back.
        stage.click(t.cancel);
        stage.view().agents.edit("Agent of Nora", &all);
        stage.draw();
        stage.assert_hides(&[t.xa_form_kept]);
        assert_eq!(stage.view().agents.form.as_ref().unwrap().asks, "ask");
    }

    /// A sentence that sends to a field says where it is.
    #[test]
    fn the_field_of_a_key_is_named_as_on_screen() {
        for locale in Locale::ALL {
            let t = locale.strings();
            for name in [t.xa_advanced, t.xa_keep] {
                assert!(t.xc_sign_in_note.contains(name), "{locale:?}: {name}");
            }
            assert!(t.xa_form_kept.contains(t.cancel), "{locale:?}");
        }
    }

    fn offer(id: &str, how: Option<public::How>) -> Offer {
        Offer {
            id: id.into(),
            name: format!("Helper {id}"),
            version: "1.2.0".into(),
            about: "It helps".into(),
            license: "MIT".into(),
            page: Some("https://example.com/helper".into()),
            how,
            args: vec!["acp".into()],
        }
    }

    /// The public list is asked for on a click, an agent is installed after a
    /// yes that says where it comes from, and the person still has to save it.
    #[test]
    fn one_of_the_public_list_is_installed_after_a_yes() {
        let t = Locale::En.strings();
        let mut stage = drawn(part(Locale::En, vec![nora()]));
        stage.assert_hides(&[t.xp_see]);
        let store = PathBuf::from(here()).parent().unwrap().to_path_buf();
        stage.view().agents.store = Some(store.join("agents"));
        stage.draw();
        stage.click(t.xp_see);
        assert!(stage.view().listed, "it is asked for once clicked");
        let file = public::How::File {
            url: "https://files.example.com/a.tar.gz".into(),
            print: None,
            program: "a".into(),
        };
        let list = vec![
            offer("a", Some(file)),
            offer("b", Some(public::How::Npm("@nora/b@1.2.0".into()))),
            offer("c", None),
        ];
        let work = Task::spawn("list", &Default::default(), move |_| Ok(list));
        stage.view().agents.public.as_mut().unwrap().reads(work);
        stage.wait(|p| {
            p.view.agents.public_poll(&[]);
            p.view.agents.public.as_ref().unwrap().is_read()
        });
        stage.draw();
        stage.assert_shows(&["Helper a", "Helper b", "Helper c", t.xp_not_here]);
        stage.click(t.xp_install);
        stage.assert_shows(&[
            "Install Helper a 1.2.0?",
            "A file from files.example.com.",
            t.xp_no_print,
        ]);
        assert!(stage.view().installed.is_none(), "not before the yes");
        stage.click(t.xp_go);
        assert_eq!(stage.view().installed.as_ref().unwrap().id, "a");
        // It is there: the form is filled, and nothing is saved.
        let program = here();
        let work = Task::spawn("install", &Default::default(), move |_| Ok(program.into()));
        let one = stage.view().installed.take().unwrap();
        stage
            .view()
            .agents
            .public
            .as_mut()
            .unwrap()
            .installs(one, work);
        stage.wait(|p| {
            p.view.agents.public_poll(&p.view.all);
            p.view.agents.form.is_some()
        });
        stage.draw();
        let view = stage.view();
        assert!(view.saved.is_empty() && view.to_check.is_empty());
        let typed = view.agents.form.as_ref().unwrap().typed();
        assert_eq!(
            (typed.name.as_str(), typed.args),
            ("Helper a", vec!["acp".to_owned()])
        );
        assert_eq!(typed.program, here());
    }

    /// Installed again in another version, an agent keeps what the person chose
    /// for it; one of the same name elsewhere on the computer is another one.
    #[test]
    fn a_newer_version_keeps_what_the_person_chose() {
        let store = std::env::temp_dir().join("a").join("agents");
        let agent = |name: &str, program: PathBuf| ExternalAgent {
            name: name.into(),
            program: program.display().to_string(),
            ..nora()
        };
        let elsewhere = store.parent().unwrap().join("tool");
        let all = [
            agent("Elsewhere", elsewhere),
            agent("Mine", store.join("a").join("1.0.0").join("a")),
        ];
        let mut agents = Agents {
            store: Some(store.clone()),
            public: Some(Public::default()),
            ..Agents::default()
        };
        let program = store.join("a").join("1.2.0").join("a");
        let new = program.clone();
        let work = Task::spawn("install", &Default::default(), move |_| Ok(new));
        agents
            .public
            .as_mut()
            .unwrap()
            .installs(offer("a", None), work);
        while agents.form.is_none() {
            agents.public_poll(&all);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let form = agents.form.unwrap();
        let typed = form.typed();
        assert_eq!(
            (form.editing.as_deref(), typed.name.as_str()),
            (Some("Mine"), "Mine")
        );
        assert_eq!(typed.program, program.display().to_string());
        assert_eq!(
            (typed.keep, typed.asks),
            (vec!["NORA_KEY".to_owned()], vec!["ask".to_owned()])
        );
    }

    /// What VYRON installed is erased with it, and the person is told before.
    #[test]
    fn taking_away_what_vyron_installed_says_that_it_is_erased() {
        let t = Locale::En.strings();
        let mut stage = drawn(part(Locale::En, vec![nora()]));
        stage.click(t.xa_remove);
        stage.assert_shows(&[&fill(t.xa_remove_sure, &[&"Agent of Nora"])]);
        stage.view().agents.store = PathBuf::from(here()).parent().map(Into::into);
        stage.draw();
        stage.assert_shows(&[&fill(t.xp_remove_sure, &[&"Agent of Nora"])]);
    }

    #[test]
    fn known_agents_only_fill() {
        static KNOWN: [KnownAgent; 2] = [
            KnownAgent {
                name: "Friend of Nora",
                programs: &["friend"],
                args: &["--talk"],
                keep: &["FRIEND_KEY"],
                source: "https://example.com/friend",
                checked: "2026-12-23",
            },
            KnownAgent {
                name: "AGENT of Nora",
                programs: &["nora"],
                args: &[],
                keep: &[],
                source: "https://example.com/nora",
                checked: "2026-12-23",
            },
        ];
        let mut stage = drawn(part(Locale::En, vec![nora()]));
        let t = Locale::En.strings();
        stage.click(t.xa_add);
        // None is on the computer: nothing is drawn. This one may have some.
        let form = stage.view().agents.form.as_mut().unwrap();
        form.offered.clear();
        stage.draw();
        stage.assert_hides(&[t.xc_found_title]);
        let form = stage.view().agents.form.as_mut().unwrap();
        form.offered = known::found(&KNOWN, |_| Some(here().into()));
        // Of the same program as the one there is, and one of the same name.
        stage.draw();
        stage.assert_hides(&[t.xc_found_title]);
        stage.view().all[0].program = "/tools/another".into();
        stage.draw();
        stage.assert_shows(&[t.xc_found_title, "Fill in for Friend of Nora"]);
        stage.assert_hides(&["Fill in for AGENT"]);
        stage.click("Fill in for Friend of Nora");
        let part = stage.view();
        assert!(part.saved.is_empty() && part.to_check.is_empty());
        let form = part.agents.form.as_ref().unwrap();
        let expected = ExternalAgent {
            name: "Friend of Nora".into(),
            program: here(),
            args: vec!["--talk".into()],
            keep: vec!["FRIEND_KEY".into()],
            asks: Vec::new(),
            lends: true,
        };
        assert_eq!(form.typed(), expected);
        stage.assert_shows(&[&fill(t.xa_found, &[&here()]), t.xa_keep]);
    }

    #[test]
    fn one_is_taken_away_only_after_a_yes() {
        let mut stage = drawn(part(Locale::En, vec![nora()]));
        let t = Locale::En.strings();
        let sure = fill(t.xa_remove_sure, &[&"Agent of Nora"]);
        stage.click(t.xa_remove);
        stage.assert_shows(&[&sure]);
        stage.click(t.cancel);
        stage.assert_hides(&[&sure]);
        assert!(stage.view().removed.is_empty());
        stage.click(t.xa_remove);
        // The sentence says the word too: the button is under it.
        let last = stage
            .placed()
            .into_iter()
            .rfind(|(text, _)| text == t.xa_remove);
        stage.click_at(last.unwrap().1.center());
        assert_eq!(stage.view().removed, ["Agent of Nora"]);
        stage.click(t.xa_edit);
        stage.assert_shows(&[t.xa_modes, t.save]);
    }

    #[test]
    fn the_agents_and_their_form_fit_a_narrow_window() {
        for locale in Locale::ALL {
            let t = locale.strings();
            let long = ExternalAgent {
                name: "An agent with a name as long as it can".into(),
                program: format!("/tools/{}/the-agent", "of/nora/that/are/far/".repeat(4)),
                ..nora()
            };
            let mut narrow = part(locale, vec![nora(), long]);
            narrow.wide = 300.0;
            let mut stage = drawn(narrow);
            stage.assert_fits(300.0);
            // The end of the path is what tells the program.
            stage.assert_shows(&["the-agent", "…", t.xa_edit, t.xa_remove, t.xa_add]);
            stage.click(t.xa_remove);
            stage.assert_fits(300.0);
            let project = Folder::with(&[("run.sh", "")]);
            let part = stage.view();
            part.root = Some(project.0.clone());
            part.agents.add();
            let form = part.agents.form.as_mut().unwrap();
            form.args = "run.sh\n--token=of-nora".into();
            form.keep = "NORA_KEY=1".into();
            stage.tall(1600.0);
            stage.click(t.save);
            stage.assert_fits(300.0);
            let argument = fill(t.xa_bad_argument, &[&"run.sh"]);
            stage.assert_shows(&[
                t.xa_bad_name,
                t.xa_bad_program,
                &argument,
                t.xa_bad_secret,
                t.xa_bad_variable,
                t.cancel,
            ]);
        }
    }
}
