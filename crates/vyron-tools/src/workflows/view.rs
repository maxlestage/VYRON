//! What the window of the workflows shows.

use super::adding;
use super::changing;
use super::delivering::{self, Band};
use super::drawing::{self, Drawing};
use super::given;
use super::learning::{self, usual};
use super::past::{Seen, when};
use super::shelf;
use super::whole;
use super::{Going, Page, Part, Shown, WorkflowsState};
use crate::measured;
use crate::security_scanner::texts;
use egui::{Align, Button, Color32, Frame, Label, Layout, Margin, RichText, ScrollArea, Sense, Ui};
use egui::{CornerRadius, vec2};
use std::path::PathBuf;
use std::time::Duration;
use vyron_artifacts::ArtifactId;
use vyron_core::Strings;
use vyron_core::checks;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::readable;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::{modal, spinner};
use vyron_understand::observatory::duration;
use vyron_workflow::{
    Act, Alone, Aside, Check, Doubt, FILE, Fault, Found, How, Inside, Lack, Learnt, Past, Stands,
    Start, Step, Unable, Unkept, Usual, When, Why, Workflow,
};

/// The height of a line of an output: all the same, so that only those in
/// sight are drawn.
const LINE: f32 = 16.0;

/// What a click asks for.
pub(super) enum Asked {
    Create,
    Run,
    /// All of it, even what did not change.
    Redo,
    Stop,
    /// Whether the workflow shown starts by itself from now on.
    Alone(bool),
    Choose(String),
    Step(usize),
    /// Goes on with the run that was cut.
    Resume,
    /// The person agrees, or not, that this step starts.
    Answer(usize, bool),
    /// The keys of the workflow.
    Keys,
    /// What was clicked in them.
    Given(given::Click),
    /// The runs that were kept, or the workflows of the file.
    History(bool),
    /// One of these runs.
    Past(usize),
    /// The files that were kept: this version, or the last one.
    Shelf(Option<ArtifactId>),
    /// What was clicked in them.
    Shelved(shelf::Click),
    /// Whether to forget them all: asks, or not any more.
    Ask(bool),
    Forget,
    /// A file of the project, at this line, from 1.
    Open(PathBuf, usize),
    /// The steps in a list, or drawn.
    Listed(bool),
    /// Changes this step; or adds one after it.
    Change(usize, bool),
    /// What the runs teach of the workflow, or the workflow.
    Lessons(bool),
    /// Opens the form of the step of this lesson, as it could be.
    Better(usize),
    /// Shows this step of the workflow.
    See(usize),
    /// What was clicked in its form.
    Changing(changing::Click),
    /// Changes the workflow shown, as a whole.
    ChangeIt,
    /// What was clicked in its form.
    Whole(whole::Click),
    /// Adds a workflow.
    OneMore,
    /// Puts back what the last change replaced.
    Undo,
    /// The deliveries ready to be added.
    Offers,
    /// What was clicked in them.
    Adding(adding::Click),
    /// The question before the project goes where the workflow puts it.
    Deliver,
    /// What was clicked in it.
    Delivering(delivering::Click),
    /// What went to the targets.
    Deliveries,
    /// What was clicked in them.
    Delivered(delivering::Listed),
}

/// Shows the window.
pub(super) fn window(
    me: &mut WorkflowsState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    if me.running()
        || me.given.as_ref().is_some_and(given::Page::is_busy)
        || me.shelf.as_ref().is_some_and(shelf::Page::is_busy)
        || me.deliver.as_ref().is_some_and(delivering::Page::is_busy)
    {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    me.learns();
    // Over a file that says something else, how it went would mislead.
    let told = me
        .going
        .as_ref()
        .filter(|g| g.running() || me.workflow().is_some_and(|w| *w == g.workflow))
        .or_else(|| me.kept.left_at(me.workflow()?));
    let subtitle = match &me.kept.seen {
        _ if me.running() => told.map(|going| state(going, t)),
        _ if me.shelf.is_some() => Some(t.kf_title.to_owned()),
        _ if me.deliver.is_some() => Some(t.dp_list.to_owned()),
        Seen::Deliveries => Some(t.dp_list.to_owned()),
        Seen::Now | Seen::Lessons => told.map(|going| state(going, t)),
        Seen::List => Some(t.wf_history.to_owned()),
        Seen::One(past, _) => Some(state(past, t)),
    };
    let mut asked = None;
    let header = modal::show(
        ctx,
        "vyron-workflows",
        t,
        colors,
        (icons::WORKFLOW, t.wf_title, &subtitle.unwrap_or_default()),
        (1080.0, 700.0),
        None,
        |ui| asked = contents(ui, me, t, colors),
    );
    let mut close = header.close;
    match asked {
        Some(Asked::Create) => me.create(host),
        Some(Asked::Run) => me.start(host, Part::Changed, None),
        Some(Asked::Redo) => me.start(host, Part::All, None),
        Some(Asked::Resume) => me.start(host, Part::Left, None),
        Some(Asked::Answer(step, yes)) => me.answers(step, yes),
        Some(Asked::Keys) => {
            if let Some(workflow) = me.workflow().cloned() {
                me.look_at_keys(host, workflow, Part::Changed, false);
            }
        }
        Some(Asked::Given(given::Click::Back)) => (me.given, me.sending) = (None, None),
        Some(Asked::Deliver) => me.asks_to_send(host, None),
        Some(Asked::Delivering(delivering::Click::Back)) => me.deliver = None,
        Some(Asked::Delivering(delivering::Click::Send)) => me.sends(host),
        Some(Asked::Deliveries) => {
            (me.kept.seen, me.kept.asks) = (Seen::Deliveries, false);
        }
        Some(Asked::Delivered(click)) => match click {
            delivering::Listed::Back => {
                (me.kept.seen, me.kept.asks) = (Seen::Now, false);
            }
            delivering::Listed::To(at) => me.asks_to_send(host, Some(at)),
            delivering::Listed::More => {
                me.kept.seen = Seen::Now;
                me.offers(host);
            }
            delivering::Listed::Ask(asks) => me.kept.asks = asks,
            delivering::Listed::Forget => {
                me.kept.asks = false;
                if let Some(root) = &me.root {
                    me.kept.undeliver(root, host);
                }
            }
        },
        Some(Asked::Given(click)) => {
            if let (Some(root), Some(page)) = (&me.root, &mut me.given) {
                let (drawer, project) = (host.workflow_keys(), host.project_now(root));
                match click {
                    given::Click::Give => page.give(drawer, project, &host.repaint()),
                    given::Click::Forget(at) => page.forget(at, drawer, project, &host.repaint()),
                    given::Click::Back => {}
                }
            }
        }
        Some(Asked::History(list)) => {
            me.kept.seen = if list { Seen::List } else { Seen::Now };
            (me.step, me.kept.asks) = (None, false);
        }
        Some(Asked::Past(at)) => {
            me.kept.look(at, t);
            me.step = None;
        }
        Some(Asked::Shelf(version)) => {
            if let Some(root) = &me.root {
                let place = shelf::place(host, root);
                me.shelf = Some(shelf::Page::open(version, place, host));
            }
        }
        Some(Asked::Shelved(shelf::Click::Back)) => me.shelf = None,
        Some(Asked::Shelved(click)) => {
            if let (Some(root), Some(page)) = (&me.root, &mut me.shelf) {
                page.clicked(click, root, host);
            }
        }
        Some(Asked::Ask(asks)) => me.kept.asks = asks,
        Some(Asked::Forget) => {
            me.kept.asks = false;
            if let Some(root) = &me.root {
                me.kept.forget(root, host);
            }
        }
        Some(Asked::Alone(yes)) => me.let_start(host, yes),
        Some(Asked::Stop) => {
            if let Some(task) = me.going.as_ref().and_then(|g| g.task.as_ref()) {
                task.stop();
            }
        }
        Some(Asked::Choose(id)) => {
            me.chosen = Some(id);
            me.step = None;
        }
        Some(Asked::Step(at)) => me.step = Some(at),
        Some(Asked::Listed(listed)) => me.listed = listed,
        Some(Asked::Change(step, more)) => me.change(host, step, more, None),
        Some(Asked::Lessons(yes)) => {
            me.kept.seen = if yes { Seen::Lessons } else { Seen::Now };
        }
        Some(Asked::Better(at)) => {
            let lesson = me.learnt.as_ref().and_then(|its| its.lesson(at));
            if let Some((step, Some(better))) = lesson {
                me.change(host, step, false, Some(better));
            }
        }
        Some(Asked::See(at)) => (me.kept.seen, me.step) = (Seen::Now, Some(at)),
        Some(Asked::Changing(changing::Click::Back)) => me.changing = None,
        Some(Asked::Changing(changing::Click::Save)) => me.write_step(host, false),
        Some(Asked::Changing(changing::Click::Remove)) => me.write_step(host, true),
        Some(Asked::ChangeIt) => me.change_it(host),
        Some(Asked::Whole(click)) => me.whole_clicked(host, click),
        Some(Asked::OneMore) => me.one_more(host),
        Some(Asked::Undo) => me.undo(host),
        Some(Asked::Offers) => me.offers(host),
        Some(Asked::Adding(click)) => me.adds(host, click),
        Some(Asked::Open(file, line)) => {
            if let Some(root) = &me.root {
                host.open_file(root.join(file), line.saturating_sub(1), 0);
                close = true;
            }
        }
        None => {}
    }
    if close {
        me.open = false;
        me.given = None;
        me.sending = None;
        me.deliver = None;
        me.adding = None;
        me.shelf = None;
    }
    close
}

/// How a workflow goes, or how it went, in a line.
fn state(going: &Going, t: &Strings) -> String {
    let name = &going.workflow.name;
    if going.running() {
        let over = going.steps.iter().filter(|step| step.left.is_some());
        let took = duration(t, going.started.elapsed());
        let all = going.steps.len();
        return fill(t.wf_going, &[name, &over.count(), &all, &took]);
    }
    let Some((over, _)) = &going.over else {
        let cut = going.steps.iter().position(|step| step.interrupted);
        return cut.map_or(name.clone(), |at| {
            fill(t.wf_interrupted, &[name, &going.workflow.steps[at].name])
        });
    };
    match over.broken {
        None => fill(t.wf_done, &[name, &duration(t, over.took)]),
        Some(at) if matches!(over.steps[at].how, How::Stopped | How::Refused) => {
            fill(t.wf_stopped, &[name])
        }
        Some(at) => fill(t.wf_broken, &[name, &going.workflow.steps[at].name]),
    }
}

fn contents(ui: &mut Ui, me: &mut WorkflowsState, t: &Strings, colors: &Palette) -> Option<Asked> {
    let left = me.elsewhere.iter();
    let left = left.filter_map(|(project, going)| going.away(project));
    measured::away(ui, left, t, colors);
    // One that runs is shown as it started, whatever its file became.
    if let Some(going) = me.going.as_ref().filter(|g| g.running()) {
        return chain(ui, me, &going.workflow, Some(going), t, colors);
    }
    if let Some(page) = &mut me.given {
        return given::page(ui, page, t, colors).map(Asked::Given);
    }
    if let Some(page) = &me.deliver {
        return delivering::page(ui, page, t, colors).map(Asked::Delivering);
    }
    if let Some(page) = &me.adding {
        return adding::page(ui, page, t, colors).map(Asked::Adding);
    }
    if let Some(form) = &mut me.changing {
        return changing::page(ui, form, t, colors).map(Asked::Changing);
    }
    if let Some(form) = &mut me.whole {
        return whole::page(ui, form, t, colors).map(Asked::Whole);
    }
    if let Some(page) = &me.shelf {
        let workflows = match &me.page {
            Page::Read(all) => &all[..],
            _ => &[],
        };
        return shelf::page(ui, page, workflows, t, colors).map(Asked::Shelved);
    }
    match &me.kept.seen {
        Seen::Now => {}
        Seen::List => return history(ui, me, t, colors),
        Seen::Lessons => {
            let learnt = me.learnt.as_ref();
            let its = me.workflow().and_then(|w| Some((w, learnt?.of(w)?)));
            if let Some((workflow, learnt)) = its {
                return learning::page(ui, learnt, workflow, t, colors);
            }
        }
        Seen::Deliveries => {
            return delivering::list(ui, me, t, colors).map(Asked::Delivered);
        }
        Seen::One(past, _) => return chain(ui, me, &past.workflow, Some(past), t, colors),
    }
    match &me.page {
        Page::NoFolder => {
            ui.label(RichText::new(t.wf_no_folder).color(colors.text_muted));
            None
        }
        Page::First(text) => first(ui, text, t, colors),
        Page::Unreadable(why) => faults(ui, &[], Some(why), t, colors),
        Page::Faults(all) => faults(ui, all, None, t, colors),
        Page::Read(_) => {
            let workflow = me.workflow()?;
            // What is left of a run is that of these steps, or of none.
            let same = me.going.as_ref().filter(|g| g.workflow == *workflow);
            let same = same.or_else(|| me.kept.left_at(workflow));
            chain(ui, me, workflow, same, t, colors)
        }
    }
}

/// The main button of a page.
pub(super) fn main_button(
    ui: &mut Ui,
    icon: &str,
    text: &str,
    fill: Color32,
    colors: &Palette,
) -> bool {
    let text = RichText::new(format!("{icon}  {text}"));
    let button = Button::new(text.size(13.0).color(colors.accent_text))
        .fill(fill)
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(130.0, 26.0));
    ui.add(button).clicked()
}

/// A project without a file: the first one it could have.
fn first(ui: &mut Ui, text: &str, t: &Strings, colors: &Palette) -> Option<Asked> {
    ui.add(Label::new(RichText::new(t.wf_intro).size(13.0)).wrap());
    ui.add_space(8.0);
    let create = fill(t.wf_create, &[&FILE]);
    let create = main_button(ui, icons::CHECK, &create, colors.accent, colors);
    ui.add_space(8.0);
    framed(ui, colors, |ui| {
        ScrollArea::both()
            .id_salt("wf-first")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let text = RichText::new(text).monospace().size(12.0);
                ui.add(Label::new(text.color(colors.text)).extend());
            });
    });
    create.then_some(Asked::Create)
}

/// What keeps the file from being run.
fn faults(
    ui: &mut Ui,
    all: &[Fault],
    why: Option<&str>,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let mut asked = None;
    let said = fill(t.wf_faults, &[&FILE]);
    ui.label(RichText::new(said).size(13.0).color(colors.error));
    if let Some(why) = why {
        ui.add(Label::new(why).wrap());
    }
    ui.add_space(6.0);
    let line = all.first().map_or(1, |fault| fault.line);
    if ui.button(t.wf_open_file).clicked() {
        asked = Some(Asked::Open(FILE.into(), line));
    }
    ui.add_space(6.0);
    ScrollArea::vertical()
        .id_salt("wf-faults")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for fault in all {
                let text = RichText::new(fault.said(t)).size(13.0);
                let row = Label::new(text).wrap().sense(Sense::click());
                if ui.add(row).on_hover_text(t.wf_open_file).clicked() {
                    asked = Some(Asked::Open(FILE.into(), fault.line));
                }
                ui.add_space(4.0);
            }
        });
    asked
}

/// The steps of a workflow, and what one of them said.
fn chain(
    ui: &mut Ui,
    me: &WorkflowsState,
    workflow: &Workflow,
    going: Option<&Going>,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let mut asked = None;
    let running = me.running();
    let looked = me.step.or(going.map(Going::at)).unwrap_or_default();
    let looked = looked.min(workflow.steps.len().saturating_sub(1));
    let past = match &me.kept.seen {
        Seen::One(_, when) => Some(when),
        _ => None,
    };
    let kept = !running && !me.kept.runs.is_empty();
    ui.horizontal(|ui| {
        if let Some(when) = past {
            if back(ui, t) {
                asked = Some(Asked::History(true));
            }
            ui.label(RichText::new(when).size(12.5).color(colors.text_muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                asked = other_way(ui, me, t).or(asked.take());
            });
            return;
        }
        let (icon, text, fill, ask) = if running {
            (icons::STOP, t.po_stop, colors.error, Asked::Stop)
        } else if workflow.target.is_some() {
            (icons::SEND, t.dp_deliver, colors.accent, Asked::Deliver)
        } else {
            (icons::PLAY, t.wf_run, colors.accent, Asked::Run)
        };
        // One that goes back needs what to go back to.
        let starts = running || !workflow.goes_back;
        if starts && main_button(ui, icon, text, fill, colors) {
            asked = Some(ask);
        }
        let unchanged = |step: &Shown| {
            let how = step.left.as_ref().map(|left| &left.how);
            matches!(how, Some(How::Unchanged(_)))
        };
        if !running && going.is_some_and(|g| g.steps.iter().any(unchanged)) {
            let redo = ui.button(t.wf_redo).on_hover_text(t.wf_redo_why);
            if redo.clicked() {
                asked = Some(Asked::Redo);
            }
        }
        if !running && !me.undone.is_empty() && ui.button(t.wf_c_undo).clicked() {
            asked = Some(Asked::Undo);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(t.wf_open_file).clicked() {
                let line = workflow.steps.get(looked).map_or(1, |step| step.line);
                asked = Some(Asked::Open(FILE.into(), line));
            }
            asked = other_way(ui, me, t).or(asked.take());
            if !running && given::needs(workflow) && ui.button(t.wf_keys).clicked() {
                asked = Some(Asked::Keys);
            }
            if kept && ui.button(t.wf_history).clicked() {
                asked = Some(Asked::History(true));
            }
            if !running && keeps(me) && ui.button(t.kf_title).clicked() {
                asked = Some(Asked::Shelf(None));
            }
            if !running && can_add(me) && ui.button(t.dp_add).clicked() {
                asked = Some(Asked::Offers);
            }
        });
    });
    if let Page::Read(all) = &me.page
        && past.is_none()
        && (all.len() > 1 || !running)
    {
        ui.add_space(4.0);
        // As many lines as their names want.
        ui.horizontal_wrapped(|ui| {
            for one in all.iter().filter(|_| all.len() > 1) {
                let chosen = Button::selectable(one.id == workflow.id, &one.name);
                if ui.add_enabled(!running, chosen).clicked() {
                    asked = Some(Asked::Choose(one.id.clone()));
                }
            }
            if !running {
                if ui.button(t.wf_w_change).clicked() {
                    asked = Some(Asked::ChangeIt);
                }
                if ui.button(t.wf_w_add).clicked() {
                    asked = Some(Asked::OneMore);
                }
            }
        });
    }
    if past.is_none() && !running {
        if workflow.goes_back {
            delivering::only_back(ui, t, colors);
        }
        let all = match &me.page {
            Page::Read(all) => &all[..],
            _ => &[],
        };
        for target in delivering::targets(all, workflow) {
            let band = delivering::band(ui, target, &me.kept, t, colors);
            asked = band.map(|Band::List| Asked::Deliveries).or(asked);
        }
    }
    if past.is_none() && !workflow.start.is_empty() {
        asked = alone(ui, me, workflow, t, colors).or(asked);
    }
    if !running && past.is_none() && cut(ui, me, workflow, t, colors) {
        asked = Some(Asked::Resume);
    }
    let beside = going.and_then(|g| g.over.as_ref());
    let beside = beside.and_then(|(_, beside)| t.ran_beside(beside));
    let beside = beside.map(|text| (Level::Warn, text));
    for (level, note) in me.note.iter().chain(&beside) {
        let color = match level {
            Level::Error => colors.error,
            Level::Warn => colors.warning,
            _ => colors.success,
        };
        ui.add_space(4.0);
        let note = RichText::new(note).size(12.0).color(color);
        ui.add(Label::new(note).wrap());
    }
    // What a run of another day took says nothing of that one.
    let learnt = me.learnt.as_ref().filter(|_| past.is_none());
    let learnt = learnt.and_then(|its| its.of(workflow));
    if let Some(learnt) = learnt
        && learning::line(ui, learnt, workflow, going, t, colors)
    {
        asked = Some(Asked::Lessons(true));
    }
    ui.add_space(8.0);
    let place = ui.available_size();
    if me.listed {
        ui.horizontal_top(|ui| {
            let left = vec2(place.x * 0.42, place.y);
            ui.allocate_ui_with_layout(left, Layout::top_down(Align::Min), |ui| {
                ui.set_width(left.x);
                ScrollArea::vertical()
                    .id_salt("wf-steps")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (at, step) in workflow.steps.iter().enumerate() {
                            let shown = going.and_then(|g| g.steps.get(at));
                            let terms = terms(workflow, at, t);
                            let its = (shown, usual(learnt, at));
                            if row(ui, step, &terms, its, at == looked, t, colors) {
                                asked = Some(Asked::Step(at));
                            }
                            ui.add_space(4.0);
                        }
                    });
            });
            let right = vec2(ui.available_width(), place.y);
            ui.allocate_ui_with_layout(right, Layout::top_down(Align::Min), |ui| {
                asked = one(ui, me, workflow, (going, learnt), looked, t, colors).or(asked.take());
            });
        });
        return asked;
    }
    let top = Drawing::of(&workflow.steps).height(place.x, place.y * 0.55);
    ui.allocate_ui(vec2(place.x, top), |ui| {
        ui.set_min_size(vec2(place.x, top));
        if let Some(at) = drawing::show(ui, workflow, (going, learnt), looked, t, colors) {
            asked = Some(Asked::Step(at));
        }
    });
    ui.add_space(8.0);
    one(ui, me, workflow, (going, learnt), looked, t, colors).or(asked)
}

/// The step that is looked at: what it said, or what it asks; and, under the
/// drawing, what its card has no room for.
fn one(
    ui: &mut Ui,
    me: &WorkflowsState,
    workflow: &Workflow,
    (going, learnt): (Option<&Going>, Option<&Learnt>),
    looked: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let step = workflow.steps.get(looked)?;
    let shown = going.and_then(|g| g.steps.get(looked));
    let terms = (!me.listed).then(|| terms(workflow, looked, t));
    let mut asked = None;
    framed(ui, colors, |ui| {
        // As large as its place, whatever it holds.
        ui.set_min_size(ui.available_size());
        if me.running() && shown.is_some_and(|s| s.asks) {
            if let Some(yes) = agreement(ui, step, t, colors) {
                asked = Some(Asked::Answer(looked, yes));
            }
        } else {
            let now = !me.running() && matches!(me.kept.seen, Seen::Now);
            let change = name(ui, step, now.then_some(looked), t);
            asked = said(
                ui,
                step,
                (shown, usual(learnt, looked)),
                terms.as_deref(),
                t,
                colors,
            )
            .or(change);
        }
    });
    asked
}

/// The name of the step that is looked at; and the ways to change it, when it
/// is the one `at` this place of the file.
fn name(ui: &mut Ui, step: &Step, at: Option<usize>, t: &Strings) -> Option<Asked> {
    let name = Label::new(RichText::new(&step.name).size(13.0).strong()).truncate();
    let Some(at) = at else {
        ui.add(name);
        return None;
    };
    let mut asked = None;
    let size = vec2(ui.available_width(), 24.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        if ui.button(t.wf_c_add).clicked() {
            asked = Some(Asked::Change(at, true));
        }
        if ui.button(t.wf_c_change).clicked() {
            asked = Some(Asked::Change(at, false));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(name));
    });
    asked
}

/// Shows the steps the other way: drawn, or in a list.
fn other_way(ui: &mut Ui, me: &WorkflowsState, t: &Strings) -> Option<Asked> {
    let text = if me.listed { t.wf_drawn } else { t.wf_listed };
    let clicked = ui.button(text).clicked();
    clicked.then_some(Asked::Listed(!me.listed))
}

/// Whether it starts by itself: the person says so here, and nowhere else.
fn alone(
    ui: &mut Ui,
    me: &WorkflowsState,
    workflow: &Workflow,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let state = me.kept.alone(workflow)?;
    let word = |start: &Start| match start {
        Start::Save => t.wf_on_save,
        Start::Commit => t.wf_on_commit,
    };
    let when: Vec<&str> = workflow.start.iter().map(word).collect();
    let mut yes = state == Alone::Yes;
    ui.add_space(4.0);
    let text = fill(t.wf_alone, &[&when.join(", ")]);
    let said = ui.checkbox(&mut yes, text).on_hover_text(t.wf_alone_why);
    if state == Alone::Changed {
        let note = RichText::new(t.wf_alone_changed).size(12.0);
        ui.add(Label::new(note.color(colors.warning)).wrap());
    }
    said.changed().then_some(Asked::Alone(yes))
}

/// Whether the file has no delivery yet: with one, the next is added from the
/// page of the deliveries.
fn can_add(me: &WorkflowsState) -> bool {
    match &me.page {
        Page::Read(all) => all.iter().all(|w| w.target.is_none()),
        _ => false,
    }
}

/// Whether a step keeps what it makes, or did.
fn keeps(me: &WorkflowsState) -> bool {
    let now = match &me.page {
        Page::Read(all) => &all[..],
        _ => &[],
    };
    let mut now = now.iter().flat_map(|w| &w.steps);
    let mut past = me.kept.runs.iter().flat_map(|past| &past.steps);
    now.any(|step| !step.keep.is_empty())
        || past.any(|step| step.left.as_ref().is_some_and(|left| left.kept.is_some()))
}

/// Goes back to the page before.
pub(super) fn back(ui: &mut Ui, t: &Strings) -> bool {
    let text = format!("{}  {}", icons::CHEVRON_LEFT, t.ac_back);
    ui.button(text).clicked()
}

/// Says that the last run of this workflow was cut; whether to go on with it.
fn cut(
    ui: &mut Ui,
    me: &WorkflowsState,
    workflow: &Workflow,
    t: &Strings,
    colors: &Palette,
) -> bool {
    let Some(past) = me.kept.cut(workflow) else {
        return false;
    };
    let Some(step) = past.cut_at().and_then(|at| workflow.steps.get(at)) else {
        return false;
    };
    let mut resumed = false;
    ui.add_space(6.0);
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.10))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let text = ui.available_width() - 120.0;
                ui.vertical(|ui| {
                    ui.set_width(text.max(120.0));
                    let when = when(past.last, t);
                    let said = fill(t.wf_was_cut, &[&step.name, &when]);
                    ui.add(Label::new(RichText::new(said).size(12.5)).wrap());
                    if let Some(file) = me.kept.changed(past) {
                        let said = fill(t.wf_cut_changed, &[&file.display()]);
                        let said = RichText::new(said).size(12.0).color(colors.warning);
                        ui.add(Label::new(said).wrap());
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    resumed = ui.button(t.wf_resume).clicked();
                });
            });
        });
    resumed
}

/// The runs that were kept, the last first.
fn history(ui: &mut Ui, me: &WorkflowsState, t: &Strings, colors: &Palette) -> Option<Asked> {
    let mut asked = None;
    ui.horizontal(|ui| {
        if back(ui, t) {
            asked = Some(Asked::History(false));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if me.kept.asks {
                if ui.button(t.cancel).clicked() {
                    asked = Some(Asked::Ask(false));
                }
                if ui.button(t.aj_erase).clicked() {
                    asked = Some(Asked::Forget);
                }
                ui.label(RichText::new(t.wf_forget_sure).color(colors.warning));
            } else {
                let any = !me.kept.runs.is_empty();
                if any && ui.button(t.wf_forget).clicked() {
                    asked = Some(Asked::Ask(true));
                }
                if keeps(me) && ui.button(t.kf_title).clicked() {
                    asked = Some(Asked::Shelf(None));
                }
            }
        });
    });
    ui.add_space(8.0);
    if me.kept.runs.is_empty() {
        ui.label(RichText::new(t.wf_no_history).color(colors.text_muted));
    }
    ScrollArea::vertical()
        .id_salt("wf-history")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (at, past) in me.kept.runs.iter().enumerate() {
                if past_row(ui, past, t, colors) {
                    asked = Some(Asked::Past(at));
                }
                ui.add_space(4.0);
            }
        });
    asked
}

/// A run in the list; whether it was clicked.
fn past_row(ui: &mut Ui, past: &Past, t: &Strings, colors: &Palette) -> bool {
    let step = |at: usize| past.workflow.steps.get(at).map_or("", |step| &*step.name);
    let took = duration(t, past.took);
    let (icon, said, color) = match (past.stands, past.broken) {
        (Stands::Runs, _) => (icons::PLAY, t.wf_elsewhere.to_owned(), colors.accent),
        (Stands::Interrupted, _) => (
            icons::STOP,
            fill(
                t.wf_p_interrupted,
                &[&step(past.cut_at().unwrap_or_default())],
            ),
            colors.warning,
        ),
        (Stands::Over, None) => (icons::CHECK, fill(t.wf_p_passed, &[&took]), colors.success),
        (Stands::Over, Some(at)) if past.can_resume() => (
            icons::STOP,
            fill(t.wf_p_stopped, &[&step(at)]),
            colors.warning,
        ),
        (Stands::Over, Some(at)) => (
            icons::ERROR,
            fill(t.wf_p_broken, &[&step(at), &took]),
            colors.error,
        ),
    };
    let title = format!("{} · {}", past.workflow.name, when(past.at, t));
    let drawn = Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                mark(ui, |ui| ui.label(RichText::new(icon).color(color)));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(Label::new(RichText::new(&title).size(13.0)).truncate());
                    ui.add(Label::new(RichText::new(said).size(11.5).color(color)).truncate());
                });
            });
        });
    let id = ui.scope_id().with(("wf-past", past.file()));
    let click = ui.interact(drawn.response.rect, id, Sense::click());
    click
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, false, &title));
    click.clicked()
}

pub(super) fn framed(ui: &mut Ui, colors: &Palette, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(colors.background)
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, add);
}

/// What a step does, in a line.
pub(super) fn does(step: &Step, t: &Strings) -> String {
    match &step.act {
        Act::Command(command) => command.clone(),
        Act::Check(Check::Secrets) => t.wf_check_secrets.to_owned(),
        Act::Check(Check::Security) => t.wf_check_security.to_owned(),
        Act::Check(Check::Architecture) => t.wf_check_architecture.to_owned(),
        Act::Extension(command) => match checks::named(command) {
            Some((extension, command)) => fill(t.wf_x_does, &[&extension, &command]),
            None => command.clone(),
        },
    }
}

/// How a step ended: its sign, its words, its colour.
fn how(how: &How, t: &Strings, colors: &Palette) -> (&'static str, String, Color32) {
    let (icon, color) = match how {
        How::Passed => (icons::CHECK, colors.success),
        How::Unchanged(_) => (icons::CHECK, colors.text_muted),
        How::Stopped | How::Refused => (icons::STOP, colors.warning),
        How::Skipped(_) | How::Aside(_) => (icons::CIRCLE_SLASH, colors.text_muted),
        How::Failed(_)
        | How::Found(..)
        | How::NotAll
        | How::Unkept(_)
        | How::NoWall(_)
        | How::NoWallThere
        | How::NotStarted(_)
        | How::Lost
        | How::TimedOut(_)
        | How::Unable(_)
        | How::NoKey(_) => (icons::ERROR, colors.error),
    };
    (icon, ended(how, t), color)
}

/// How a step ended, in words.
pub(crate) fn ended(how: &How, t: &Strings) -> String {
    match how {
        How::Passed => t.wf_h_passed.to_owned(),
        How::Unchanged(at) => fill(t.wf_h_unchanged, &[&when(*at, t)]),
        How::Failed(Some(code)) => fill(t.wf_h_failed, &[code]),
        How::Failed(None) => t.wf_h_failed_no_code.to_owned(),
        How::Found(_, 1) => t.wf_h_found_one.to_owned(),
        How::Found(_, all) => fill(t.wf_h_found, &[&t.count(*all)]),
        How::NotAll => t.wf_h_not_all.to_owned(),
        How::Unkept(why) => fill(t.wf_h_unkept, &[&unkept(why, t)]),
        How::NoWall(Lack::System) => t.wf_h_no_wall.to_owned(),
        How::NoWall(Lack::Kernel) => t.wf_h_old_kernel.to_owned(),
        How::NoWallThere => t.wf_h_no_wall_there.to_owned(),
        How::NotStarted(why) => fill(t.wf_h_not_started, &[&t.plain(why)]),
        How::Lost => t.wf_h_lost.to_owned(),
        How::TimedOut(limit) => fill(t.wf_h_timed_out, &[&time(t, *limit)]),
        How::Stopped => t.wf_h_stopped.to_owned(),
        How::Refused => t.wf_h_refused.to_owned(),
        How::NoKey(name) => fill(t.wf_h_no_key, &[name]),
        How::Unable(why) => fill(t.wf_h_unable, &[&unable(why, t)]),
        How::Skipped(_) => t.wf_h_skipped.to_owned(),
        How::Aside(Aside::Elsewhere) => t.wf_h_elsewhere.to_owned(),
        How::Aside(Aside::NoFailure) => t.wf_h_no_failure.to_owned(),
    }
}

/// Why an extension says nothing of the files of a step.
fn unable(why: &Unable, t: &Strings) -> String {
    match why {
        Unable::Nobody => t.wf_x_nobody.to_owned(),
        Unable::Nothing(name) => fill(t.kf_nothing, &[name]),
        Unable::Unread(path) => fill(t.kf_unread, &[&readable(path)]),
        Unable::TooMuch(most) => fill(t.wf_x_too_many, &[&t.count(*most)]),
        Unable::Said(why) => why.clone(),
    }
}

/// Why what a step made is not kept.
fn unkept(why: &Unkept, t: &Strings) -> String {
    match why {
        Unkept::Nothing(name) => fill(t.kf_nothing, &[name]),
        Unkept::Unread(path) => fill(t.kf_unread, &[&readable(path)]),
        Unkept::Moved(path) => fill(t.kf_moved, &[&readable(path)]),
        Unkept::TooMuch(files, bytes) => fill(t.kf_too_much, &[&t.count(*files), &t.size(*bytes)]),
        Unkept::NoPlace => t.kf_no_place.to_owned(),
        Unkept::Disk(why) => fill(t.kf_failed, &[&t.plain(why)]),
    }
}

/// The wall a step works behind.
pub(super) fn sheltered(inside: &Inside, t: &Strings) -> String {
    let mut said = match inside.writes.is_empty() {
        true => t.wf_t_wall_still.to_owned(),
        false => fill(t.wf_t_wall, &[&inside.writes.join(", ")]),
    };
    if inside.internet {
        said.push_str(" · ");
        said.push_str(t.wf_t_internet);
    }
    said
}

/// A time a person wrote: whole, without its zeros.
fn time(t: &Strings, time: Duration) -> String {
    match time.as_secs() {
        s if s % 3600 == 0 => format!("{} h", s / 3600),
        s if s % 60 == 0 => format!("{} min", s / 60),
        _ => duration(t, time),
    }
}

/// When a step runs, and how far: what the list does not show by its order,
/// nothing for most of them.
fn terms(workflow: &Workflow, at: usize, t: &Strings) -> String {
    let step = &workflow.steps[at];
    let mut said = Vec::new();
    // The one just above goes without saying.
    let above: Vec<usize> = at.checked_sub(1).into_iter().collect();
    if step.needs != above && !step.needs.is_empty() {
        let names = step.needs.iter().map(|need| &*workflow.steps[*need].name);
        let names: Vec<&str> = names.collect();
        said.push(fill(t.wf_t_after, &[&names.join(", ")]));
    } else if at > 0 && step.needs.is_empty() {
        said.push(t.wf_t_start.to_owned());
    }
    match step.when {
        When::Passed => {}
        When::Failed => said.push(t.wf_t_failed.to_owned()),
        When::Always => said.push(t.wf_t_always.to_owned()),
    }
    if !step.on.is_empty() {
        let names: Vec<&str> = step.on.iter().map(|system| system.name()).collect();
        said.push(fill(t.wf_t_on, &[&names.join(", ")]));
    }
    if let Some(limit) = step.limit {
        said.push(fill(t.wf_t_limit, &[&time(t, limit)]));
    }
    if step.tries > 1 {
        said.push(fill(t.wf_t_tries, &[&step.tries]));
    }
    for (files, text) in [(&step.files, t.wf_t_files), (&step.keep, t.wf_t_keep)] {
        let files = files.written().iter().filter(|name| !name.starts_with('!'));
        let files: Vec<&str> = files.map(|name| &**name).collect();
        if !files.is_empty() {
            said.push(fill(text, &[&files.join(", ")]));
        }
    }
    if let Some(inside) = &step.inside {
        said.push(sheltered(inside, t));
    }
    if step.ask.is_some() {
        said.push(t.wf_t_ask.to_owned());
    }
    if !step.keys.is_empty() {
        said.push(fill(t.wf_t_keys, &[&step.keys.join(", ")]));
    }
    said.join(" · ")
}

/// The sign of a step, as wide whatever it is: the names do not move when a
/// step starts.
fn mark(ui: &mut Ui, draw: impl FnOnce(&mut Ui) -> egui::Response) {
    let size = egui::vec2(16.0, 16.0);
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.set_min_size(size);
        ui.spacing_mut().interact_size.y = size.y;
        draw(ui);
    });
}

/// What is drawn in front of a step.
pub(super) enum Sign {
    /// It runs.
    Turns,
    Is(&'static str, Color32),
}

impl Sign {
    fn draw(&self, ui: &mut Ui) {
        match self {
            Sign::Turns => mark(ui, spinner::spinner),
            Sign::Is(icon, color) => {
                mark(ui, |ui| ui.label(RichText::new(*icon).color(*color)));
            }
        }
    }
}

/// Where a step is: its sign, its words and their colour; no word for one
/// that has not started.
pub(super) fn stands(
    shown: Option<&Shown>,
    usual: Option<Usual>,
    t: &Strings,
    colors: &Palette,
) -> (Sign, Option<(String, Color32)>) {
    let waits = (Sign::Is(icons::PLAY, colors.text_muted), None);
    let Some(shown) = shown else {
        return waits;
    };
    if let Some(left) = &shown.left {
        let (icon, mut text, color) = how(&left.how, t, colors);
        if left.tries > 1 {
            let tries = left.tries.to_string();
            text = fill(t.wf_h_tries, &[&text, &tries]);
        }
        let ran = !matches!(
            left.how,
            How::Unchanged(_)
                | How::Skipped(_)
                | How::Aside(_)
                | How::Refused
                | How::NoKey(_)
                | How::NoWall(_)
                | How::NoWallThere
        );
        if ran {
            text = format!("{text} · {}", duration(t, left.took));
        }
        if left.kept.is_some() {
            text = format!("{text} · {}", t.wf_h_kept);
        }
        return (Sign::Is(icon, color), Some((text, color)));
    }
    let color = colors.warning;
    if shown.interrupted {
        let said = t.wf_h_interrupted.to_owned();
        return (Sign::Is(icons::STOP, color), Some((said, color)));
    }
    if shown.asks {
        let said = t.wf_h_asks.to_owned();
        return (Sign::Is(icons::QUESTION, color), Some((said, color)));
    }
    let Some(started) = shown.started else {
        return waits;
    };
    let since = started.elapsed();
    let took = duration(t, since);
    let Some(usual) = usual else {
        let said = format!("{} · {took}", t.wf_h_going);
        return (Sign::Turns, Some((said, colors.accent)));
    };
    let (text, color) = match usual.is_passed_by(since) {
        true => (t.wl_too_long, colors.warning),
        false => (t.wl_usually, colors.accent),
    };
    let said = fill(text, &[&t.wf_h_going, &took, &learning::about(usual.most)]);
    (Sign::Turns, Some((said, color)))
}

/// A step as its card says it: its name, then where it is, or what it does
/// until it starts.
pub(super) fn summary(
    ui: &mut Ui,
    step: &Step,
    sign: &Sign,
    state: Option<&(String, Color32)>,
    t: &Strings,
    colors: &Palette,
) {
    ui.horizontal_top(|ui| {
        sign.draw(ui);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let name = RichText::new(&step.name).size(13.0).strong();
            ui.add(Label::new(name).truncate());
            ui.add(doing(step, t, colors).truncate());
            let when = match step.when {
                When::Passed => None,
                When::Failed => Some(t.wf_t_failed),
                When::Always => Some(t.wf_t_always),
            };
            let when = when.or(step.ask.is_some().then_some(t.wf_t_ask));
            if let Some((state, color)) = state {
                let state = RichText::new(state).size(11.5).color(*color);
                ui.add(Label::new(state).wrap());
            } else if let Some(when) = when {
                let when = RichText::new(when).size(11.0).color(colors.text_muted);
                ui.add(Label::new(when).wrap());
            }
        });
    });
}

/// What a step does, small under its name.
fn doing(step: &Step, t: &Strings, colors: &Palette) -> Label {
    let mut does = RichText::new(does(step, t)).size(11.0);
    if matches!(step.act, Act::Command(_)) {
        does = does.monospace();
    }
    Label::new(does.color(colors.text_muted))
}

/// Whether a step was clicked, wherever it is drawn.
pub(super) fn clicked(ui: &Ui, rect: egui::Rect, id: egui::Id, name: &str, looked: bool) -> bool {
    let click = ui.interact(rect, id, Sense::click());
    click.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, looked, name));
    click.clicked()
}

/// A step in the list; whether it was clicked.
fn row(
    ui: &mut Ui,
    step: &Step,
    terms: &str,
    (shown, usual): (Option<&Shown>, Option<Usual>),
    looked: bool,
    t: &Strings,
    colors: &Palette,
) -> bool {
    let ground = if looked {
        mix(colors.surface, colors.accent, 0.14)
    } else {
        colors.background
    };
    let drawn = Frame::new()
        .fill(ground)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (sign, state) = stands(shown, usual, t, colors);
                sign.draw(ui);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let name = RichText::new(&step.name).size(13.0).strong();
                    ui.add(Label::new(name).truncate());
                    ui.add(doing(step, t, colors).truncate());
                    if !terms.is_empty() {
                        let terms = RichText::new(terms).size(11.0);
                        ui.add(Label::new(terms.color(colors.text_muted)).wrap());
                    }
                    if let Some((state, color)) = state {
                        let state = RichText::new(state).size(11.5).color(color);
                        ui.add(Label::new(state).wrap());
                    }
                });
            });
        });
    let id = ui.scope_id().with(("wf-step", &step.id));
    clicked(ui, drawn.response.rect, id, &step.name, looked)
}

/// A step that waits for the person: what it asks, what it would run, and
/// their answer. No shortcut and no first focus: they have to aim at it.
fn agreement(ui: &mut Ui, step: &Step, t: &Strings, colors: &Palette) -> Option<bool> {
    let mut answer = None;
    ui.add(Label::new(RichText::new(&step.name).size(13.0).strong()).truncate());
    ui.add_space(8.0);
    let ask = step.ask.as_deref().unwrap_or_default();
    ui.add(Label::new(RichText::new(ask).size(16.0).strong()).wrap());
    ui.add_space(8.0);
    let mut does = RichText::new(does(step, t)).size(12.5);
    if matches!(step.act, Act::Command(_)) {
        does = does.monospace();
    }
    ui.add(Label::new(does).wrap());
    if let Some(inside) = &step.inside {
        let wall = RichText::new(sheltered(inside, t)).size(12.0);
        ui.add(Label::new(wall.color(colors.text_muted)).wrap());
    }
    if !step.keys.is_empty() {
        let keys = fill(t.wf_t_keys, &[&step.keys.join(", ")]);
        ui.add(Label::new(RichText::new(keys).size(12.0).color(colors.text_muted)).wrap());
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if main_button(ui, icons::CHECK, t.wf_agree, colors.accent, colors) {
            answer = Some(true);
        }
        let refuse = Button::new(RichText::new(t.wf_refuse).size(13.0));
        if ui.add(refuse.min_size(vec2(90.0, 26.0))).clicked() {
            answer = Some(false);
        }
    });
    ui.add_space(8.0);
    let why = RichText::new(t.wf_asks_why).size(12.0);
    ui.add(Label::new(why.color(colors.text_muted)).wrap());
    answer
}

/// What a step said, or what its check found.
fn said(
    ui: &mut Ui,
    step: &Step,
    (shown, usual): (Option<&Shown>, Option<Usual>),
    terms: Option<&str>,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let does = RichText::new(does(step, t)).size(12.0);
    ui.add(Label::new(does.color(colors.text_muted)).wrap());
    if let Some(terms) = terms {
        if !terms.is_empty() {
            let terms = RichText::new(terms).size(12.0);
            ui.add(Label::new(terms.color(colors.text_muted)).wrap());
        }
        // Its card has little room: whole here.
        if let (_, Some((state, color))) = stands(shown, usual, t, colors) {
            ui.add(Label::new(RichText::new(state).size(12.5).color(color)).wrap());
        }
    }
    ui.add_space(6.0);
    let shown = shown?;
    if let Some(How::Found(found, all)) = shown.left.as_ref().map(|left| &left.how) {
        return places(ui, found, *all, t, colors);
    }
    let left = shown.left.as_ref();
    let again = match left.map(|left| &left.seen) {
        Some(vyron_workflow::Seen::Doubt(doubt)) => Some((doubted(doubt, t), colors.warning)),
        _ if left.is_some_and(|left| matches!(left.how, How::Unchanged(_))) => {
            Some((t.wf_unchanged_why.to_owned(), colors.text))
        }
        _ if left.is_some_and(|left| matches!(left.how, How::Unkept(_))) => {
            Some((t.wf_unkept_why.to_owned(), colors.text))
        }
        // What it was refused looks like a fault of its own.
        _ if step.inside.is_some() && left.is_some_and(|l| matches!(l.how, How::Failed(_))) => {
            Some((t.wf_wall_why.to_owned(), colors.text))
        }
        _ => None,
    };
    if let Some((why, color)) = again {
        ui.add(Label::new(RichText::new(why).size(12.5).color(color)).wrap());
        ui.add_space(6.0);
    }
    let mut asked = None;
    if let Some(id) = left.and_then(|left| left.kept) {
        if ui.button(t.wf_see_kept).clicked() {
            asked = Some(Asked::Shelf(Some(id)));
        }
        ui.add_space(6.0);
    }
    if shown.output.is_empty() {
        if shown.left.as_ref().is_some_and(|left| left.tries > 0) {
            ui.label(RichText::new(t.wf_no_output).color(colors.text_muted));
        }
        return asked;
    }
    if shown.cut {
        let cut = fill(t.wf_cut, &[&t.count(shown.output.len())]);
        ui.label(RichText::new(cut).size(11.5).color(colors.text_muted));
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::both()
        .id_salt(("wf-output", &step.id))
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show_rows(ui, LINE, shown.output.len(), |ui, rows| {
            for line in shown.output.range(rows) {
                let line = RichText::new(line).monospace().size(11.5);
                let line = Label::new(line.color(colors.text)).extend();
                ui.horizontal(|ui| {
                    ui.set_height(LINE);
                    ui.add(line);
                });
            }
        });
    asked
}

/// Why a step is done again whatever its files are.
fn doubted(doubt: &Doubt, t: &Strings) -> String {
    match doubt {
        Doubt::Nothing(name) => fill(t.wf_d_nothing, &[name]),
        Doubt::Unread(path) => fill(t.wf_d_unread, &[&path.display()]),
        Doubt::TooMuch => t.wf_d_too_much.to_owned(),
        Doubt::Moved => t.wf_d_moved.to_owned(),
    }
}

/// The places a check found, each led to by a click.
fn places(
    ui: &mut Ui,
    found: &[Found],
    all: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let mut asked = None;
    ScrollArea::vertical()
        .id_salt("wf-found")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for place in found {
                let title = match &place.why {
                    Why::Rule(rule) => texts(t, rule).0.to_owned(),
                    Why::Said(what) => what.clone(),
                    Why::Uses(to, why) => {
                        let said = fill(t.ar_uses, &[&place.file.display(), &to.display()]);
                        match why.is_empty() {
                            true => said,
                            false => format!("{said} — {why}"),
                        }
                    }
                    Why::Nowhere(place) => fill(t.ar_rules_nowhere, &[place]),
                };
                ui.add(Label::new(RichText::new(title).size(12.5)).wrap());
                // What is said of the project as a whole leads nowhere.
                if !place.file.as_os_str().is_empty() {
                    let at = checks::place(&place.file, place.line);
                    if ui.link(RichText::new(at).monospace().size(11.5)).clicked() {
                        asked = Some(Asked::Open(place.file.clone(), place.line));
                    }
                }
                ui.add_space(6.0);
            }
            if all > found.len() {
                let scanner = found.iter().any(|f| matches!(f.why, Why::Rule(_)));
                let more = if scanner {
                    t.wf_found_more
                } else {
                    t.wf_x_more
                };
                let more = fill(more, &[&t.count(all - found.len())]);
                ui.add(Label::new(RichText::new(more).color(colors.text_muted)).wrap());
            }
        });
    asked
}
