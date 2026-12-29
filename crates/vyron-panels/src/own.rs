//! The window of the commands the person made: the list, and the form that
//! makes or changes one, so that nobody has a file to write. The workbench
//! keeps them in the settings, and runs them.

use egui::{Label, RichText, ScrollArea, TextEdit, Ui, vec2};
use vyron_core::i18n::fill;
use vyron_core::steps::{MOST, Step};
use vyron_core::{CommandId, Shortcut, Strings, folded};
use vyron_panel::chrome::{icon_button, keycap, primary, split_caps};
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_settings::OwnCommand;

/// The longest name, in characters: it is a line of the palette.
const LONGEST: usize = 60;
/// How many of what is found are shown.
const FOUND: usize = 8;

/// The window, open or not.
#[derive(Default)]
pub struct Own {
    /// It is shown.
    pub open: bool,
    /// The one being made or changed, in place of the list. It stays while
    /// the window is closed.
    pub form: Option<Form>,
    /// The one about to be taken away: the person is asked.
    removing: Option<String>,
}

/// What a click asks of the workbench.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wants {
    /// Run this one.
    Run(String),
    /// Take this one away.
    Remove(String),
    /// Keep what is in the form, in the place of the one of this name.
    Save(Option<String>, OwnCommand),
    /// Open the form with the last macro.
    Macro,
}

/// Something that can be a step, by the name the person knows.
pub struct Choice {
    /// Where it comes from: the menu of the command, the extension.
    pub from: String,
    /// Its name.
    pub name: String,
    /// The step.
    pub step: Step,
}

/// What the window is shown with.
pub struct Given<'a> {
    /// Those there are.
    pub all: &'a [OwnCommand],
    /// The shortcuts of VYRON.
    pub taken: &'a [(CommandId, Shortcut)],
    /// What can be a step.
    pub choices: &'a [Choice],
    /// How many keys the last macro has.
    pub macro_keys: usize,
    /// Command is written ⌘.
    pub mac: bool,
    /// The texts.
    pub t: &'static Strings,
    /// The colors.
    pub colors: &'a Palette,
}

/// What the keys pressed now are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listens {
    /// The shortcut.
    Shortcut,
    /// A step.
    Step,
}

/// One, as typed.
#[derive(Default)]
pub struct Form {
    editing: Option<String>,
    name: String,
    keys: Option<Shortcut>,
    steps: Vec<Step>,
    /// The keys pressed go to this, instead of doing what they do.
    pub listens: Option<Listens>,
    /// What is looked for, to add it.
    looked: String,
    /// The text being written, and the step it is in the place of.
    text: Option<(String, Option<usize>)>,
    /// How many keys of the macro it comes from are lost.
    lost: usize,
    /// It could not be saved: what is wrong is said.
    tried: bool,
    /// The keyboard goes to the name.
    focus: bool,
}

/// What is wrong with a form.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Bad {
    Name,
    Taken(String),
    Alone,
    Steps,
}

impl Form {
    /// The form of a new one, with these steps.
    pub fn new(steps: Vec<Step>, lost: usize) -> Form {
        Form {
            steps,
            lost,
            focus: true,
            ..Form::default()
        }
    }

    /// Whether nothing was put in it yet.
    pub fn is_blank(&self) -> bool {
        self.editing.is_none() && self.name.trim().is_empty() && self.steps.is_empty()
    }

    /// Adds these steps to the end of it.
    pub fn goes_on(&mut self, steps: Vec<Step>, lost: usize) {
        for step in steps {
            self.add(step);
        }
        self.lost = lost;
    }

    fn of(own: &OwnCommand) -> Form {
        Form {
            editing: Some(own.name.clone()),
            name: own.name.clone(),
            keys: own.keys.parse().ok(),
            steps: own.steps.iter().map(|line| Step::read(line)).collect(),
            ..Form::default()
        }
    }

    /// The person pressed these keys while the form listens; none when they
    /// gave up.
    pub fn hears(&mut self, keys: Option<Shortcut>) {
        let Some((listens, keys)) = self.listens.take().zip(keys) else {
            return;
        };
        match listens {
            Listens::Shortcut => self.keys = Some(keys),
            Listens::Step => self.add(Step::Keys(keys)),
        }
    }

    fn add(&mut self, step: Step) {
        if self.steps.len() < MOST {
            self.steps.push(step);
        }
    }

    /// All that is wrong with it.
    fn wrong(&self, given: &Given<'_>) -> Vec<Bad> {
        let mut bad = Vec::new();
        let others = || {
            let own = |one: &&OwnCommand| Some(&one.name) != self.editing.as_ref();
            given.all.iter().filter(own)
        };
        let name = self.name.trim().to_lowercase();
        if name.is_empty() || others().any(|one| one.name.to_lowercase() == name) {
            bad.push(Bad::Name);
        }
        if let Some(keys) = &self.keys {
            let same = |other: &Shortcut| plain(other, given.mac) == plain(keys, given.mac);
            let command = given.taken.iter().find(|(_, taken)| same(taken));
            let own = others().find(|one| one.keys.parse().is_ok_and(|k| same(&k)));
            if let Some((command, _)) = command {
                bad.push(Bad::Taken(given.t.command(*command).to_owned()));
            } else if let Some(own) = own {
                bad.push(Bad::Taken(own.name.clone()));
            } else if is_typed(keys) {
                bad.push(Bad::Alone);
            }
        }
        if self.steps.is_empty() {
            bad.push(Bad::Steps);
        }
        bad
    }

    fn typed(&self) -> OwnCommand {
        OwnCommand {
            name: self.name.trim().to_owned(),
            keys: self
                .keys
                .as_ref()
                .map(Shortcut::to_string)
                .unwrap_or_default(),
            steps: self.steps.iter().map(Step::to_string).collect(),
        }
    }

    /// Draws it: what to save, and whether the person gives it up.
    fn show(&mut self, ui: &mut Ui, given: &Given<'_>) -> (Option<Wants>, bool) {
        let (t, colors) = (given.t, given.colors);
        let wide = ui.available_width();
        let bad = match self.tried {
            true => self.wrong(given),
            false => Vec::new(),
        };
        let title = match &self.editing {
            Some(name) => fill(t.own_of, &[name]),
            None => t.own_new.to_owned(),
        };
        ui.add(Label::new(RichText::new(title).size(14.0).strong().color(colors.text)).wrap());
        if self.lost > 0 {
            said(ui, fill(t.own_lost, &[&self.lost]), colors.warning);
        }
        ui.add_space(6.0);
        let id = ui.label(t.own_name).id;
        let field = TextEdit::singleline(&mut self.name)
            .hint_text(t.own_name_hint)
            .char_limit(LONGEST)
            .desired_width(wide.min(420.0));
        let name = ui.add(field).labelled_by(id);
        if std::mem::take(&mut self.focus) {
            name.request_focus();
        }
        if bad.contains(&Bad::Name) {
            said(ui, t.own_bad_name.to_owned(), colors.error);
        }
        ui.add_space(6.0);
        ui.label(t.own_keys);
        ui.horizontal_wrapped(|ui| {
            if let Some(keys) = &self.keys {
                for cap in split_caps(&keys.label(given.mac)) {
                    keycap(ui, &cap, colors);
                }
            }
            self.listen(ui, Listens::Shortcut, t.own_press, t);
            if self.keys.is_some() && ui.button(t.own_no_keys).clicked() {
                self.keys = None;
            }
        });
        for bad in &bad {
            match bad {
                Bad::Taken(what) => said(ui, fill(t.own_bad_keys, &[what]), colors.error),
                Bad::Alone => said(ui, t.own_bad_alone.to_owned(), colors.error),
                Bad::Name | Bad::Steps => {}
            }
        }
        ui.add_space(8.0);
        ui.label(t.own_order);
        self.steps(ui, given);
        if bad.contains(&Bad::Steps) {
            said(ui, t.own_bad_steps.to_owned(), colors.error);
        }
        ui.add_space(6.0);
        self.adds(ui, given);
        ui.add_space(12.0);
        let mut wants = None;
        let mut gives_up = false;
        ui.horizontal(|ui| {
            if primary(ui, true, t.save.to_owned(), colors) {
                self.tried = true;
                if self.wrong(given).is_empty() {
                    wants = Some(Wants::Save(self.editing.clone(), self.typed()));
                }
            }
            gives_up = ui.button(t.cancel).clicked();
        });
        (wants, gives_up)
    }

    /// The button that listens to the keys, or stops.
    fn listen(&mut self, ui: &mut Ui, what: Listens, text: &str, t: &Strings) {
        let on = self.listens == Some(what);
        let text = if on { t.own_listens } else { text };
        if ui.add(egui::Button::new(text).selected(on)).clicked() {
            self.listens = (!on).then_some(what);
            // The keys are not for the field that had them.
            ui.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
    }

    fn steps(&mut self, ui: &mut Ui, given: &Given<'_>) {
        let (t, colors) = (given.t, given.colors);
        let count = self.steps.len();
        let mut moves = None;
        let mut takes = None;
        for i in 0..count {
            let (kind, text) = named(&self.steps[i], given);
            ui.horizontal(|ui| {
                let size = vec2(24.0, 24.0);
                let number = RichText::new((i + 1).to_string()).color(colors.text_muted);
                ui.add_sized(size, Label::new(number));
                let button = |ui: &mut Ui, on: bool, icon, label| {
                    let mut clicked = false;
                    ui.add_enabled_ui(on, |ui| {
                        clicked = icon_button(ui, icon, label, 22.0, false, colors).clicked();
                    });
                    clicked
                };
                if button(ui, i > 0, icons::CHEVRON_UP, t.own_up) {
                    moves = Some((i, i - 1));
                }
                if button(ui, i + 1 < count, icons::CHEVRON_DOWN, t.own_down) {
                    moves = Some((i, i + 1));
                }
                if button(ui, true, icons::CLOSE, t.own_take) {
                    takes = Some(i);
                }
                if !kind.is_empty() {
                    ui.label(RichText::new(kind).color(colors.text_muted));
                }
                let shown = RichText::new(&text).color(colors.text);
                let Step::Text(typed) = &self.steps[i] else {
                    ui.add(Label::new(shown).truncate()).on_hover_text(text);
                    return;
                };
                // Room is left for the button after it.
                let room = vec2((ui.available_width() - 36.0).max(24.0), 22.0);
                ui.allocate_ui(room, |ui| {
                    ui.add(Label::new(shown).truncate()).on_hover_text(&text);
                });
                if button(ui, true, icons::EDIT, t.own_change) {
                    self.text = Some((typed.clone(), Some(i)));
                }
            });
        }
        if let Some((from, to)) = moves {
            self.steps.swap(from, to);
        }
        if let Some(i) = takes {
            self.steps.remove(i);
        }
        if moves.is_some() || takes.is_some() {
            // It is the place of another one now.
            if let Some((_, place)) = &mut self.text {
                *place = None;
            }
        }
    }

    /// What adds a step.
    fn adds(&mut self, ui: &mut Ui, given: &Given<'_>) {
        let (t, colors) = (given.t, given.colors);
        let wide = ui.available_width();
        if let Some((text, place)) = &mut self.text {
            let field = TextEdit::multiline(text)
                .hint_text(t.own_text_hint)
                .desired_rows(3)
                .desired_width(wide);
            let field = ui.add(field);
            field.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, t.own_text)
            });
            let (mut done, mut gives_up) = (false, false);
            ui.horizontal(|ui| {
                let label = match place {
                    Some(_) => t.own_change,
                    None => t.own_text_done,
                };
                done = ui
                    .add_enabled(!text.is_empty(), egui::Button::new(label))
                    .clicked();
                gives_up = ui.button(t.cancel).clicked();
            });
            if done {
                let step = Step::Text(std::mem::take(text));
                match place.and_then(|i| self.steps.get_mut(i)) {
                    Some(there) => *there = step,
                    None => self.add(step),
                }
            }
            if done || gives_up {
                self.text = None;
            }
            return;
        }
        let field = TextEdit::singleline(&mut self.looked)
            .hint_text(t.own_add)
            .desired_width(wide);
        let field = ui.add(field);
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t.own_add));
        let words = folded(&self.looked);
        let words: Vec<&str> = words.split_whitespace().collect();
        if words.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui.button(t.own_add_text).clicked() {
                    self.text = Some((String::new(), None));
                }
                self.listen(ui, Listens::Step, t.own_add_keys, t);
            });
            return;
        }
        let found = given.choices.iter().filter(|choice| {
            let all = folded(&format!("{} {}", choice.from, choice.name));
            words.iter().all(|word| all.contains(word))
        });
        let mut found: Vec<&Choice> = found.collect();
        // Those whose name begins so come first.
        found.sort_by_key(|choice| !folded(&choice.name).starts_with(words[0]));
        found.truncate(FOUND);
        if found.is_empty() {
            said(ui, t.own_nothing.to_owned(), colors.text_muted);
        }
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut chosen = found.first().filter(|_| entered).map(|c| c.step.clone());
        for choice in found {
            let text = format!("{}  {}: {}", icons::ADD, choice.from, choice.name);
            if ui.selectable_label(false, text).clicked() {
                chosen = Some(choice.step.clone());
            }
        }
        if let Some(step) = chosen {
            self.add(step);
            self.looked.clear();
            field.request_focus();
        }
    }
}

/// The kind of a step, and what it does, for the person.
fn named(step: &Step, given: &Given<'_>) -> (&'static str, String) {
    let t = given.t;
    match step {
        Step::Command(command) => ("", t.command(*command).to_owned()),
        Step::Keys(keys) => (t.own_pressed, keys.label(given.mac)),
        Step::Text(text) => (t.own_text, text.replace('\n', " ⏎ ")),
        Step::Task(title) => (t.own_task, title.clone()),
        Step::Extension { id, command } => {
            let there = given.choices.iter().find(|choice| choice.step == *step);
            let name = there.map(|choice| format!("{}: {}", choice.from, choice.name));
            ("", name.unwrap_or_else(|| format!("{id}/{command}")))
        }
        Step::Unknown(line) => (t.own_unknown, line.clone()),
    }
}

/// The same shortcut has the same: away from a Mac, Command is Control.
fn plain(keys: &Shortcut, mac: bool) -> Shortcut {
    let control = !mac && (keys.command || keys.ctrl);
    Shortcut {
        command: keys.command || control,
        ctrl: keys.ctrl || control,
        ..keys.clone()
    }
}

/// Whether these keys write or move: they cannot be kept for a shortcut.
fn is_typed(keys: &Shortcut) -> bool {
    let function = keys.key.len() > 1
        && keys.key.starts_with('F')
        && keys.key[1..].chars().all(|c| c.is_ascii_digit());
    !(keys.command || keys.ctrl || keys.alt || function)
}

fn said(ui: &mut Ui, text: String, color: egui::Color32) {
    ui.add(Label::new(RichText::new(text).size(12.0).color(color)).wrap());
}

impl Own {
    /// Draws what the window holds.
    pub fn show(&mut self, ui: &mut Ui, given: &Given<'_>) -> Option<Wants> {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(form) = &mut self.form {
                    let (wants, gives_up) = form.show(ui, given);
                    if gives_up {
                        self.form = None;
                    }
                    return wants;
                }
                self.list(ui, given)
            })
            .inner
    }

    fn list(&mut self, ui: &mut Ui, given: &Given<'_>) -> Option<Wants> {
        let (t, colors) = (given.t, given.colors);
        let mut wants = None;
        said(ui, t.own_help.to_owned(), colors.text_muted);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            let new = format!("{}  {}", icons::ADD, t.own_new);
            if primary(ui, true, new, colors) {
                self.form = Some(Form::new(Vec::new(), 0));
            }
            if given.macro_keys > 0
                && ui
                    .button(fill(t.own_from_macro, &[&given.macro_keys]))
                    .clicked()
            {
                wants = Some(Wants::Macro);
            }
        });
        ui.add_space(8.0);
        if given.all.is_empty() {
            said(ui, t.own_none.to_owned(), colors.text_muted);
        }
        for own in given.all {
            ui.separator();
            if self.removing.as_ref() == Some(&own.name) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(fill(t.own_remove_sure, &[&own.name]));
                    if ui.button(t.own_remove).clicked() {
                        wants = Some(Wants::Remove(own.name.clone()));
                        self.removing = None;
                    }
                    if ui.button(t.cancel).clicked() {
                        self.removing = None;
                    }
                });
                continue;
            }
            let steps: Vec<Step> = own.steps.iter().map(|line| Step::read(line)).collect();
            ui.horizontal(|ui| {
                let name = RichText::new(&own.name).strong().color(colors.text);
                ui.add(Label::new(name).truncate());
                if let Ok(keys) = own.keys.parse::<Shortcut>() {
                    for cap in split_caps(&keys.label(given.mac)) {
                        keycap(ui, &cap, colors);
                    }
                }
            });
            let count = fill(t.own_steps, &[&steps.len()]);
            let names = steps.iter().take(6).map(|step| named(step, given).1);
            let mut names: Vec<String> = names.collect();
            if steps.len() > names.len() {
                names.push("…".to_owned());
            }
            let line = format!("{count} : {}", names.join(" → "));
            let line = RichText::new(line).size(12.0).color(colors.text_muted);
            ui.add(Label::new(line).truncate());
            ui.horizontal(|ui| {
                let named = |response: egui::Response, what: &str| {
                    // Which one, for who hears the window rather than sees it.
                    let label = format!("{what} {}", own.name);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                    });
                    response.clicked()
                };
                if named(
                    ui.button(format!("{}  {}", icons::PLAY, t.own_run)),
                    t.own_run,
                ) {
                    wants = Some(Wants::Run(own.name.clone()));
                }
                if named(ui.button(t.own_change), t.own_change) {
                    self.form = Some(Form::of(own));
                }
                if named(ui.button(t.own_remove), t.own_remove) {
                    self.removing = Some(own.name.clone());
                }
            });
        }
        wants
    }
}
