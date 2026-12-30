//! A step changed, or one more, without writing the file by hand: a form, and
//! the drawing of what the workflow becomes.
//!
//! Nothing is written before the person saves, and then only the words they
//! changed: `vyron_workflow::change` leaves all the rest as it is.

use super::drawing::{self, Drawing};
use super::view::{framed, main_button};
use super::whole;
use egui::{ComboBox, DragValue, Label, RichText, ScrollArea, TextEdit, Ui, vec2};
use std::collections::BTreeSet;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::tasks::Task;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_workflow::{
    Change, Changed, Check, Cover, FILE, Refused, Sheet, System, When, Whole, Work, Workflow,
    Wrong, change, change_whole, read, sheet,
};

/// What a click asks for.
pub(super) enum Click {
    Back,
    Save,
    Remove,
}

/// What a step does, of which only one is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Run,
    Task,
    Check,
    Extension,
}

/// A step that is being changed.
pub(super) struct Form {
    /// The file as it was when the person started.
    pub(super) text: String,
    tasks: Vec<Task>,
    /// The commands of the extensions, each with its title.
    commands: Vec<(String, String)>,
    workflow: Workflow,
    /// What the workflow says of itself, when it is a new one: the step is
    /// its first.
    cover: Option<Cover>,
    /// The id of the step; none for one more.
    step: Option<String>,
    /// As the file says it.
    before: Sheet,
    /// As the person wants it; its lists are those below.
    sheet: Sheet,
    kind: Kind,
    run: String,
    task: String,
    check: Check,
    extension: String,
    sheltered: bool,
    /// The lists, one thing per line.
    files: String,
    makes: String,
    keep: String,
    keys: String,
    writes: String,
    /// The steps that wait for it, by others or not: it cannot wait for them.
    after: BTreeSet<String>,
    /// What it becomes: the last one that can be read.
    becomes: Workflow,
    /// The place of the step in it.
    place: usize,
    /// Why it cannot be saved as it is.
    wrong: Vec<String>,
    /// Why what was asked was not done: it can be asked again.
    pub(super) note: Vec<String>,
}

fn lines(all: &[String]) -> String {
    all.join("\n")
}

fn list(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

/// Why a change is refused, in words.
pub(super) fn refused(why: Refused, t: &Strings) -> Vec<String> {
    match why {
        Refused::Wrong(all) => {
            // The form has no words of the file to choose from.
            let said = |wrong: &Wrong| match wrong {
                Wrong::NotOneAct(_) => t.wf_c_nothing.to_owned(),
                wrong => wrong.said(t),
            };
            all.iter().map(said).collect()
        }
        Refused::ByHand => vec![fill(t.wf_c_by_hand, &[&FILE])],
        Refused::Gone => vec![t.wf_c_moved.to_owned()],
    }
}

impl Form {
    /// The form of a step of this workflow; or, `more`, of one that comes
    /// after it. Nothing when the file does not say it any more.
    pub(super) fn new(
        (text, tasks, commands): (String, Vec<Task>, Vec<(String, String)>),
        workflow: Workflow,
        step: usize,
        more: bool,
        t: &Strings,
    ) -> Option<Form> {
        let id = workflow.steps.get(step)?.id.clone();
        let before = match more {
            true => Sheet {
                needs: vec![id.clone()],
                ..Sheet::default()
            },
            false => sheet(&text, &workflow.id, &id)?,
        };
        let its = ((!more).then_some(id), step);
        Some(Form::with(
            (text, tasks, commands),
            workflow,
            None,
            its,
            before,
            t,
        ))
    }

    /// The form of one more workflow: what it says of itself, and its first
    /// step.
    pub(super) fn first(given: (String, Vec<Task>, Vec<(String, String)>), t: &Strings) -> Form {
        let none = Workflow {
            id: String::new(),
            name: String::new(),
            line: 0,
            steps: Vec::new(),
            at_once: None,
            start: Vec::new(),
            target: None,
            goes_back: false,
        };
        let cover = Some(Cover::default());
        Form::with(given, none, cover, (None, 0), Sheet::default(), t)
    }

    fn with(
        (text, tasks, commands): (String, Vec<Task>, Vec<(String, String)>),
        workflow: Workflow,
        cover: Option<Cover>,
        (step, place): (Option<String>, usize),
        before: Sheet,
        t: &Strings,
    ) -> Form {
        let mut after = BTreeSet::new();
        if let Some(id) = &step {
            // In the order they run: whoever waits for it comes after it.
            for its in &workflow.steps {
                let mut needs = its.needs.iter().map(|need| &workflow.steps[*need].id);
                if needs.any(|need| need == id || after.contains(need)) {
                    after.insert(its.id.clone());
                }
            }
        }
        let own = |work: &Work| match work {
            Work::Run(_) => Kind::Run,
            Work::Task(_) => Kind::Task,
            Work::Check(_) => Kind::Check,
            Work::Extension(_) => Kind::Extension,
        };
        let mut form = Form {
            kind: own(&before.work),
            run: match &before.work {
                Work::Run(command) => command.clone(),
                _ => String::new(),
            },
            task: match &before.work {
                Work::Task(task) => task.clone(),
                _ => tasks.first().map(Task::title).unwrap_or_default(),
            },
            check: match before.work {
                Work::Check(check) => check,
                _ => Check::Secrets,
            },
            extension: match &before.work {
                Work::Extension(command) => command.clone(),
                _ => commands.first().map(|c| c.0.clone()).unwrap_or_default(),
            },
            sheltered: before.writes.is_some(),
            files: lines(&before.files),
            makes: lines(&before.makes),
            keep: lines(&before.keep),
            keys: lines(&before.keys),
            writes: lines(before.writes.as_deref().unwrap_or_default()),
            sheet: before.clone(),
            step,
            cover,
            becomes: workflow.clone(),
            place,
            wrong: Vec::new(),
            note: Vec::new(),
            before,
            after,
            text,
            tasks,
            commands,
            workflow,
        };
        form.follow(t);
        form
    }

    /// Fills in what could be better: when it runs, and for how long. Nothing
    /// is written before the person saves.
    pub(super) fn propose(&mut self, better: Sheet, t: &Strings) {
        self.sheet.needs = better.needs;
        self.sheet.tries = better.tries;
        self.sheet.limit = better.limit;
        self.follow(t);
    }

    /// The step as the person wants it.
    fn wanted(&self) -> Sheet {
        let mut sheet = Sheet {
            work: match self.kind {
                Kind::Run => Work::Run(self.run.clone()),
                Kind::Task => Work::Task(self.task.clone()),
                Kind::Check => Work::Check(self.check),
                Kind::Extension => Work::Extension(self.extension.clone()),
            },
            files: list(&self.files),
            makes: list(&self.makes),
            keep: list(&self.keep),
            keys: list(&self.keys),
            writes: self.sheltered.then(|| list(&self.writes)),
            internet: self.sheltered && self.sheet.internet,
            ..self.sheet.clone()
        };
        if matches!(self.kind, Kind::Check | Kind::Extension) {
            let looks_at = self.kind == Kind::Extension;
            // These words are for a command.
            sheet = Sheet {
                name: sheet.name,
                work: sheet.work,
                needs: sheet.needs,
                when: sheet.when,
                on: sheet.on,
                ask: sheet.ask,
                files: if looks_at { sheet.files } else { Vec::new() },
                ..Sheet::default()
            };
        }
        sheet
    }

    /// What is asked of the file.
    pub(super) fn change(&self) -> Change {
        match &self.step {
            None => Change::Add(self.wanted()),
            Some(id) => Change::Put(id.clone(), self.wanted()),
        }
    }

    /// The workflow it is the first step of, when that one is new.
    pub(super) fn whole(&self) -> Option<Whole> {
        let cover = self.cover.clone()?;
        Some(Whole::New(cover, Box::new(self.wanted())))
    }

    /// The change that takes the step away.
    pub(super) fn removal(&self) -> Option<Change> {
        self.step.clone().map(Change::Remove)
    }

    /// The file once this is done.
    pub(super) fn done(&self, what: Change) -> Result<Changed, Refused> {
        change(&self.text, &self.workflow.id, what, &self.tasks)
    }

    /// The same for a workflow that is new, and its id.
    pub(super) fn done_whole(&self, what: &Whole) -> Result<(String, Option<String>), Refused> {
        change_whole(&self.text, what, &self.tasks)
    }

    /// Looks at what the workflow becomes.
    fn follow(&mut self, t: &Strings) {
        self.note.clear();
        if let Some(what) = self.whole() {
            match self.done_whole(&what) {
                Ok((text, id)) => {
                    self.wrong.clear();
                    let all = read(&text, &self.tasks).unwrap_or_default();
                    let found = all.into_iter().find(|w| Some(&w.id) == id.as_ref());
                    self.becomes = found.unwrap_or_else(|| self.workflow.clone());
                }
                Err(why) => self.wrong = refused(why, t),
            }
            return;
        }
        match self.done(self.change()) {
            Ok(changed) => {
                self.wrong.clear();
                let all = read(&changed.text, &self.tasks).unwrap_or_default();
                let found = all.into_iter().find(|w| w.id == self.workflow.id);
                let place = found.as_ref().and_then(|w| {
                    let its = |step: &vyron_workflow::Step| Some(&step.id) == changed.step.as_ref();
                    w.steps.iter().position(its)
                });
                if let (Some(workflow), Some(place)) = (found, place) {
                    (self.becomes, self.place) = (workflow, place);
                }
            }
            Err(why) => self.wrong = refused(why, t),
        }
    }

    /// Whether something would be written.
    fn differs(&self) -> bool {
        self.step.is_none() || self.wanted() != self.before
    }

    /// Waits for this step, or not any more.
    fn link(&mut self, id: &str) {
        let needs = &mut self.sheet.needs;
        if let Some(at) = needs.iter().position(|need| need == id) {
            needs.remove(at);
        } else if !self.after.contains(id) && self.step.as_deref() != Some(id) {
            needs.push(id.to_owned());
        }
    }
}

/// How wide the names of the settings are.
const NAMES: f32 = 150.0;

/// A setting: its name, then what it is; gives the id of the name.
pub(super) fn setting(
    ui: &mut Ui,
    name: &str,
    colors: &Palette,
    add: impl FnOnce(&mut Ui, egui::Id),
) {
    ui.horizontal_top(|ui| {
        let name = RichText::new(name).size(12.5).color(colors.text_muted);
        let label = ui.allocate_ui(vec2(NAMES, 20.0), |ui| {
            ui.set_width(NAMES);
            ui.add_space(3.0);
            ui.add(Label::new(name).wrap()).id
        });
        ui.vertical(|ui| add(ui, label.inner));
    });
    ui.add_space(5.0);
}

/// A text of a setting, on a line.
pub(super) fn field(ui: &mut Ui, text: &mut String, hint: &str, wide: f32, name: egui::Id) {
    let field = TextEdit::singleline(text)
        .hint_text(hint)
        .desired_width(wide.min(ui.available_width()));
    ui.add(field).labelled_by(name);
}

/// A list of a setting, one thing per line.
fn many(ui: &mut Ui, text: &mut String, hint: &str, name: egui::Id) {
    let rows = text.lines().count().max(1);
    let field = TextEdit::multiline(text)
        .hint_text(hint)
        .font(egui::TextStyle::Monospace)
        .desired_rows(rows)
        .desired_width(ui.available_width().min(420.0));
    ui.add(field).labelled_by(name);
}

/// Shows the page: the drawing of what the workflow becomes, then the form.
pub(super) fn page(ui: &mut Ui, form: &mut Form, t: &Strings, colors: &Palette) -> Option<Click> {
    let mut clicked = None;
    let title = match &form.step {
        None if form.cover.is_some() => t.wf_w_new.to_owned(),
        None => t.wf_c_new.to_owned(),
        Some(_) => fill(t.wf_c_of, &[&form.becomes.steps[form.place].name]),
    };
    ui.horizontal(|ui| {
        if ui.button(t.cancel).clicked() {
            clicked = Some(Click::Back);
        }
        ui.label(RichText::new(title).size(13.5).strong());
    });
    ui.add_space(6.0);
    let place = ui.available_size();
    // A new workflow has no drawing before its first step does something.
    let drawn = !form.becomes.steps.is_empty() && form.cover.is_none();
    let top = match drawn {
        true => Drawing::of(&form.becomes.steps).height(place.x, place.y * 0.42),
        false => 0.0,
    };
    let before = (form.wanted(), form.cover.clone());
    ui.allocate_ui(vec2(place.x, top), |ui| {
        ui.set_min_size(vec2(place.x, top));
        if drawn
            && let Some(at) = drawing::show(ui, &form.becomes, (None, None), form.place, t, colors)
        {
            let id = form.becomes.steps[at].id.clone();
            form.link(&id);
        }
    });
    ui.add_space(8.0);
    let said = form.wrong.len().min(3) + form.note.len().min(3);
    let foot = 40.0 + 20.0 * said as f32;
    let list = (ui.available_height() - foot).max(100.0);
    framed(ui, colors, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::vertical()
            .id_salt("wf-change")
            .max_height(list - 20.0)
            .min_scrolled_height(list - 20.0)
            .auto_shrink([false, false])
            .show(ui, |ui| settings(ui, form, t, colors));
    });
    if (form.wanted(), form.cover.clone()) != before {
        form.follow(t);
    }
    ui.add_space(6.0);
    for wrong in form.wrong.iter().take(3).chain(form.note.iter().take(3)) {
        let wrong = RichText::new(wrong).size(12.0).color(colors.warning);
        ui.add(Label::new(wrong).wrap());
    }
    ui.horizontal(|ui| {
        ui.add_enabled_ui(form.wrong.is_empty() && form.differs(), |ui| {
            if main_button(ui, icons::CHECK, t.save, colors.accent, colors) {
                clicked = Some(Click::Save);
            }
        });
        let others = form.workflow.steps.len() > 1;
        if form.step.is_some() && others {
            let remove = ui.button(t.wf_c_remove).on_hover_text(t.wf_c_remove_why);
            if remove.clicked() {
                clicked = Some(Click::Remove);
            }
        }
    });
    clicked
}

fn settings(ui: &mut Ui, form: &mut Form, t: &Strings, colors: &Palette) {
    if let Some(cover) = &mut form.cover {
        whole::settings(ui, cover, true, t, colors);
        ui.add_space(6.0);
        let first = RichText::new(t.wf_w_first).size(13.0).strong();
        ui.add(Label::new(first).wrap());
        ui.add_space(4.0);
    }
    setting(ui, t.wf_c_name, colors, |ui, name| {
        field(ui, &mut form.sheet.name, "", 320.0, name);
    });
    setting(ui, t.wf_c_does, colors, |ui, name| does(ui, form, name, t));
    if form.cover.is_none() {
        setting(ui, t.wf_c_waits, colors, |ui, _| {
            waits(ui, form, t);
            let hint = RichText::new(t.wf_c_waits_hint).size(11.5);
            ui.add(Label::new(hint.color(colors.text_muted)).wrap());
        });
    }
    // Nothing comes before the first step.
    if form.cover.is_none() {
        when(ui, form, t, colors);
    }
    setting(ui, t.wf_c_on, colors, |ui, _| {
        ui.horizontal(|ui| {
            for system in System::ALL {
                let on = &mut form.sheet.on;
                let mut yes = on.is_empty() || on.contains(&system);
                if ui.checkbox(&mut yes, system.name()).changed() {
                    let was = |one: &System| on.is_empty() || on.contains(one);
                    let wants = |one: &System| if *one == system { yes } else { was(one) };
                    let now: Vec<System> = System::ALL.into_iter().filter(wants).collect();
                    // Always one at least, and all of them say nothing.
                    if now.len() == System::ALL.len() {
                        on.clear();
                    } else if !now.is_empty() {
                        *on = now;
                    }
                }
            }
        });
    });
    setting(ui, t.wf_c_ask, colors, |ui, name| {
        field(ui, &mut form.sheet.ask, t.wf_c_ask_hint, 420.0, name);
    });
    match form.kind {
        Kind::Check => return,
        Kind::Extension => {
            return setting(ui, t.wf_c_looks_at, colors, |ui, name| {
                many(ui, &mut form.files, "src/*.py", name);
            });
        }
        Kind::Run | Kind::Task => {}
    }
    setting(ui, t.wf_c_limit, colors, |ui, name| {
        field(ui, &mut form.sheet.limit, "30s, 10m, 2h…", 120.0, name);
    });
    setting(ui, t.wf_c_tries, colors, |ui, name| {
        ui.add(DragValue::new(&mut form.sheet.tries).range(1..=10))
            .labelled_by(name);
    });
    for (said, text, hint) in [
        (t.wf_c_files, &mut form.files, "src, *.toml, !target"),
        (t.wf_c_makes, &mut form.makes, "dist"),
        (t.wf_c_keep, &mut form.keep, "dist/*.zip"),
        (t.wf_c_keys, &mut form.keys, "REGISTRY_TOKEN"),
    ] {
        setting(ui, said, colors, |ui, name| many(ui, text, hint, name));
    }
    setting(ui, t.wf_c_wall, colors, |ui, name| {
        ui.checkbox(&mut form.sheltered, t.wf_c_wall_box);
        if form.sheltered {
            many(ui, &mut form.writes, "target, dist", name);
            ui.checkbox(&mut form.sheet.internet, t.wf_c_internet);
        }
    });
}

/// Whether it wants those before it to have passed.
fn when(ui: &mut Ui, form: &mut Form, t: &Strings, colors: &Palette) {
    setting(ui, t.wf_c_when, colors, |ui, name| {
        let said = |when: When| match when {
            When::Passed => t.wf_c_passed,
            When::Failed => t.wf_t_failed,
            When::Always => t.wf_t_always,
        };
        ComboBox::from_id_salt("wf-c-when")
            .selected_text(said(form.sheet.when))
            .width(240.0)
            .show_ui(ui, |ui| {
                for when in When::ALL {
                    ui.selectable_value(&mut form.sheet.when, when, said(when));
                }
            })
            .response
            .labelled_by(name);
    });
}

/// What the step does: a command, a task, a check or a command of an
/// extension.
fn does(ui: &mut Ui, form: &mut Form, name: egui::Id, t: &Strings) {
    ui.horizontal_wrapped(|ui| {
        for (kind, said) in [
            (Kind::Run, t.wf_c_run),
            (Kind::Task, t.wf_c_task),
            (Kind::Check, t.wf_c_check),
            (Kind::Extension, t.wf_c_extension),
        ] {
            // A project without tasks has none to give, nor who has no
            // extension.
            let some = match kind {
                Kind::Task => !form.tasks.is_empty(),
                Kind::Extension => !form.commands.is_empty() || form.kind == kind,
                Kind::Run | Kind::Check => true,
            };
            ui.add_enabled_ui(some, |ui| {
                let radio = ui.radio_value(&mut form.kind, kind, said);
                if kind == Kind::Extension {
                    radio.on_disabled_hover_text(t.wf_c_no_extension);
                }
            });
        }
    });
    match form.kind {
        Kind::Run => {
            let wide = ui.available_width();
            let field = match form.run.contains('\n') {
                true => TextEdit::multiline(&mut form.run).desired_rows(2),
                false => TextEdit::singleline(&mut form.run),
            };
            let field = field.hint_text(t.wf_c_run_hint).desired_width(wide);
            ui.add(field.font(egui::TextStyle::Monospace))
                .labelled_by(name);
        }
        Kind::Task => {
            ComboBox::from_id_salt("wf-c-task")
                .selected_text(&form.task)
                .width(320.0)
                .show_ui(ui, |ui| {
                    for title in form.tasks.iter().map(Task::title) {
                        let is = title == form.task;
                        if ui.selectable_label(is, &title).clicked() {
                            form.task = title;
                        }
                    }
                })
                .response
                .labelled_by(name);
        }
        Kind::Check => {
            let said = |check: Check| match check {
                Check::Secrets => t.wf_check_secrets,
                Check::Security => t.wf_check_security,
                Check::Architecture => t.wf_check_architecture,
            };
            for check in Check::ALL {
                ui.radio_value(&mut form.check, check, said(check));
            }
        }
        Kind::Extension => {
            let title = form.commands.iter().find(|c| c.0 == form.extension);
            // One that is not installed here is shown by its name.
            let title = title.map_or(form.extension.as_str(), |c| c.1.as_str());
            ComboBox::from_id_salt("wf-c-extension")
                .selected_text(title)
                .width(320.0)
                .show_ui(ui, |ui| {
                    for (command, title) in &form.commands {
                        let is = *command == form.extension;
                        if ui.selectable_label(is, title).clicked() {
                            form.extension.clone_from(command);
                        }
                    }
                })
                .response
                .labelled_by(name);
        }
    }
}

/// The steps it waits for.
fn waits(ui: &mut Ui, form: &mut Form, t: &Strings) {
    let mut asked = None;
    ui.horizontal_wrapped(|ui| {
        for step in &form.workflow.steps {
            if form.step.as_ref() == Some(&step.id) {
                continue;
            }
            let mut yes = form.sheet.needs.contains(&step.id);
            let round = form.after.contains(&step.id);
            let said = ui.add_enabled(!round, egui::Checkbox::new(&mut yes, &step.name));
            let said = said.on_disabled_hover_text(fill(t.wf_c_round, &[&step.name]));
            if said.changed() {
                asked = Some(step.id.clone());
            }
        }
    });
    if let Some(id) = asked {
        form.link(&id);
    }
}
