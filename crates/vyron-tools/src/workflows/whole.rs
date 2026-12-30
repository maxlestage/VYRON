//! A workflow changed as a whole, without writing the file by hand: its name,
//! what starts it by itself, how many steps go at once. One more is made in
//! the form of its first step ([`super::changing`]).
//!
//! That a workflow says when it starts is not enough: the person still agrees
//! in the window, on what it does ([`super::alone`]).

use super::changing::{field, refused, setting};
use super::view::{framed, main_button};
use super::{Page, WorkflowsState, for_its_place, tasks_of, text_in};
use egui::{DragValue, Label, RichText, Ui};
use std::path::Path;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::tasks::Task;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_workflow::{Cover, FILE, Start, Whole, Workflow, change_whole, cover, read};

/// How many steps can go at once at most.
const MOST_AT_ONCE: u32 = 16;

/// What a click asks for.
pub(super) enum Click {
    Back,
    Save,
    Remove,
}

/// A workflow that is being changed.
pub(super) struct Form {
    /// The file as it was when the person started.
    pub(super) text: String,
    tasks: Vec<Task>,
    id: String,
    /// Its name as it is shown.
    name: String,
    before: Cover,
    cover: Cover,
    /// Whether it can start by itself: never one that puts the project
    /// somewhere, nor one that goes back.
    starts: bool,
    /// Whether the file has others.
    others: bool,
    /// Whether taking it away was asked, and is to be confirmed.
    asks: bool,
    wrong: Vec<String>,
}

impl Form {
    fn new(text: String, tasks: Vec<Task>, its: &Workflow, others: bool) -> Option<Form> {
        let before = cover(&text, &its.id)?;
        Some(Form {
            id: its.id.clone(),
            name: its.name.clone(),
            cover: before.clone(),
            before,
            starts: its.target.is_none() && !its.goes_back,
            others,
            asks: false,
            wrong: Vec::new(),
            text,
            tasks,
        })
    }

    fn put(&self) -> Whole {
        Whole::Put(self.id.clone(), self.cover.clone())
    }
}

impl WorkflowsState {
    /// What a form starts from: the text of the file and the tasks, while
    /// they are those that the person sees.
    pub(super) fn as_seen(&self, host: &mut dyn Host) -> Option<(String, Vec<Task>)> {
        let root = self.root.as_ref()?;
        let held = |inside: &Path| host.is_held(inside);
        let tasks = for_its_place(host, root, || tasks_of(root, &held));
        let text = text_in(&root.join(FILE)).unwrap_or_default();
        let same = read(&text, &tasks).is_ok_and(|all| self.page == Page::Read(all));
        same.then_some((text, tasks))
    }

    /// Opens the form of the workflow shown.
    pub(super) fn change_it(&mut self, host: &mut dyn Host) {
        let form = self.as_seen(host).and_then(|(text, tasks)| {
            let others = matches!(&self.page, Page::Read(all) if all.len() > 1);
            Form::new(text, tasks, self.workflow()?, others)
        });
        match form {
            Some(form) => self.whole = Some(form),
            None => self.moved(host),
        }
    }

    /// What was clicked in it.
    pub(super) fn whole_clicked(&mut self, host: &mut dyn Host, click: Click) {
        let t = host.strings();
        let (Some(root), Some(mut form)) = (self.root.clone(), self.whole.take()) else {
            return;
        };
        let what = match click {
            Click::Back if !form.asks => return,
            Click::Back => {
                form.asks = false;
                self.whole = Some(form);
                return;
            }
            Click::Remove if !form.asks => {
                form.asks = true;
                self.whole = Some(form);
                return;
            }
            Click::Remove => Whole::Remove(form.id.clone()),
            Click::Save => form.put(),
        };
        match change_whole(&form.text, &what, &form.tasks) {
            Err(why) => {
                form.wrong = refused(why, t);
                form.asks = false;
                self.whole = Some(form);
            }
            Ok((text, id)) => match self.puts(host, &root, &form.text, &text) {
                Some(true) => self.is_written(host, (form.text, text), id),
                Some(false) => self.moved(host),
                None => {
                    form.wrong = vec![fill(t.wf_c_unwritten, &[&FILE])];
                    self.whole = Some(form);
                }
            },
        }
    }

    /// The file holds what the person asked for: shows this workflow of it.
    pub(super) fn is_written(
        &mut self,
        host: &mut dyn Host,
        change: (String, String),
        chosen: Option<String>,
    ) {
        self.undone.push(change);
        self.look(host);
        (self.chosen, self.step) = (chosen, None);
        let said = fill(host.strings().wf_c_written, &[&FILE]);
        self.note = Some((Level::Info, said));
    }
}

/// What a workflow says of itself, to be changed.
pub(super) fn settings(
    ui: &mut Ui,
    cover: &mut Cover,
    starts: bool,
    t: &Strings,
    colors: &Palette,
) {
    setting(ui, t.wf_w_name, colors, |ui, name| {
        field(ui, &mut cover.name, t.wf_w_name_hint, 320.0, name);
    });
    if starts {
        setting(ui, t.wf_w_start, colors, |ui, _| {
            for (start, said) in [(Start::Save, t.wf_on_save), (Start::Commit, t.wf_on_commit)] {
                let mut yes = cover.start.contains(&start);
                if ui.checkbox(&mut yes, said).changed() {
                    let wants = |one: &Start| match *one == start {
                        true => yes,
                        false => cover.start.contains(one),
                    };
                    cover.start = Start::ALL.into_iter().filter(wants).collect();
                }
            }
            let hint = RichText::new(t.wf_w_start_hint).size(11.5);
            ui.add(Label::new(hint.color(colors.text_muted)).wrap());
        });
    }
    setting(ui, t.wf_w_at_once, colors, |ui, name| {
        // None at the start of the range: VYRON chooses.
        let mut many = cover.at_once.unwrap_or(0);
        let auto = t.wf_w_auto;
        let value = DragValue::new(&mut many)
            .range(0..=MOST_AT_ONCE)
            .custom_formatter(move |n, _| match n < 1.0 {
                true => auto.to_owned(),
                false => format!("{n:.0}"),
            });
        if ui.add(value).labelled_by(name).changed() {
            cover.at_once = (many > 0).then_some(many);
        }
    });
}

/// Shows the page.
pub(super) fn page(ui: &mut Ui, form: &mut Form, t: &Strings, colors: &Palette) -> Option<Click> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        if ui.button(t.cancel).clicked() {
            clicked = Some(Click::Back);
        }
        let title = fill(t.wf_c_of, &[&form.name]);
        ui.add(Label::new(RichText::new(title).size(13.5).strong()).truncate());
    });
    ui.add_space(8.0);
    let before = form.cover.clone();
    framed(ui, colors, |ui| {
        ui.set_width(ui.available_width());
        settings(ui, &mut form.cover, form.starts, t, colors);
    });
    if form.cover != before {
        let done = change_whole(&form.text, &form.put(), &form.tasks);
        form.wrong = done.err().map_or_else(Vec::new, |why| refused(why, t));
    }
    ui.add_space(8.0);
    for wrong in form.wrong.iter().take(3) {
        let wrong = RichText::new(wrong).size(12.0).color(colors.warning);
        ui.add(Label::new(wrong).wrap());
    }
    ui.horizontal(|ui| {
        if form.asks {
            let sure = fill(t.wf_w_remove_sure, &[&form.name]);
            ui.label(RichText::new(sure).color(colors.warning));
            if ui.button(t.wf_w_remove).clicked() {
                clicked = Some(Click::Remove);
            }
            return;
        }
        ui.add_enabled_ui(form.wrong.is_empty() && form.cover != form.before, |ui| {
            if main_button(ui, icons::CHECK, t.save, colors.accent, colors) {
                clicked = Some(Click::Save);
            }
        });
        if form.others && ui.button(t.wf_w_remove).clicked() {
            clicked = Some(Click::Remove);
        }
    });
    clicked
}
