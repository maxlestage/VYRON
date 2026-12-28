//! The keys of a workflow: read from the keychain before it runs, asked to
//! the person when one is missing or when a command would be given it for the
//! first time.
//!
//! A project cannot take a key by itself. Its file only names it; the person
//! gives it, to commands they have before their eyes. One that changed, or
//! that is new, is shown again before it is given anything.

use super::Part;
use egui::{Align, Label, Layout, RichText, ScrollArea, TextEdit, Ui};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::projects::Known;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::task::{self, Ended, Repaint, Task};
use vyron_settings::{Drawer, Safe};
use vyron_workflow::{Act, Inside, Keys, Step, Workflow};

/// The most commands remembered for a key, the last ones: a keychain does
/// not hold a long text everywhere.
const MOST: usize = 40;

/// A command that is given a key.
struct To {
    /// The name of its step.
    step: String,
    command: String,
    /// The wall it works behind, as the list says it.
    inside: Option<Inside>,
    /// What names it, with its key.
    mark: String,
    /// Whether the person agreed to it already.
    agreed: bool,
}

/// A key the workflow asks for.
struct Row {
    name: String,
    to: Vec<To>,
    /// What the keychain holds.
    kept: Option<String>,
    /// What the person writes.
    typed: String,
}

/// What the keychain said.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Chain {
    Opens,
    Locked,
    Missing,
}

/// What was read of a key: its value, and the commands it can be given to.
type Read = (Safe, HashSet<String>);

/// What is done with the keychain, in the background.
enum Job {
    Read(Task<Vec<Read>>),
    /// Whether all was kept.
    Keep(Task<bool>),
    /// This key is forgotten; whether it was.
    Forget(usize, Task<bool>),
}

/// The page of the keys of a workflow.
pub(super) struct Page {
    pub(super) workflow: Workflow,
    /// What of it runs with them.
    pub(super) part: Part,
    /// Whether it starts by itself: nobody is there to answer.
    pub(super) alone: bool,
    rows: Vec<Row>,
    chain: Chain,
    /// Whether it starts at once when nothing has to be asked.
    starts: bool,
    job: Option<Job>,
    /// A key that could not be forgotten.
    still: Option<String>,
}

/// What came of the page.
pub(super) enum Came {
    /// They are all there, and given: the workflow can run. Whether they were
    /// kept too.
    Given(Keys, bool),
    /// The person has to look at it.
    Asks,
}

/// What a click asks for.
pub(super) enum Click {
    Back,
    Give,
    Forget(usize),
}

/// What names a key given to a command, as the person read it: with its wall,
/// that a file changed since could have taken away.
fn mark(workflow: &Workflow, step: &Step, command: &str, key: &str) -> String {
    let mut sum = Sha256::new();
    let mut parts = vec![&*workflow.id, &*step.id, command, key];
    if let Some(inside) = &step.inside {
        parts.push(if inside.internet { "internet" } else { "wall" });
        parts.extend(inside.writes.iter().map(String::as_str));
    }
    for part in parts {
        sum.update((part.len() as u64).to_le_bytes());
        sum.update(part.as_bytes());
    }
    let sum = sum.finalize();
    sum.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// The keys of a workflow, each with the commands that are given it on this
/// system.
fn rows(workflow: &Workflow) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for step in &workflow.steps {
        let Act::Command(command) = &step.act else {
            continue;
        };
        if !step.on.is_empty() && !step.on.iter().any(|on| on.is_here()) {
            continue;
        }
        for name in &step.keys {
            let to = To {
                step: step.name.clone(),
                command: command.clone(),
                inside: step.inside.clone(),
                mark: mark(workflow, step, command, name),
                agreed: false,
            };
            match rows.iter_mut().find(|row| row.name == *name) {
                Some(row) => row.to.push(to),
                None => rows.push(Row {
                    name: name.clone(),
                    to: vec![to],
                    kept: None,
                    typed: String::new(),
                }),
            }
        }
    }
    rows
}

/// What names each key given to each command.
#[cfg(test)]
pub(super) fn marks(workflow: &Workflow) -> Vec<String> {
    let of = |row: Row| row.to.into_iter().map(|to| to.mark);
    rows(workflow).into_iter().flat_map(of).collect()
}

/// Whether some step of it asks for a key here.
pub(super) fn needs(workflow: &Workflow) -> bool {
    !rows(workflow).is_empty()
}

/// Where the key of a project is in the drawer, and where the commands it is
/// given to are.
fn places(project: &Known, name: &str) -> Option<(String, String)> {
    let project = project.wait()?.id;
    Some((format!("{project}:{name}"), format!("{project}:{name}:for")))
}

fn read(drawer: &Drawer, project: &Known, name: &str) -> Read {
    // Without an identity, nothing says whose the key is.
    let Some((key, agreed)) = places(project, name) else {
        return (Safe::NoKeychain, HashSet::new());
    };
    let marks = match drawer.read(&agreed) {
        Safe::Found(marks) => marks.split(' ').map(str::to_owned).collect(),
        Safe::Absent | Safe::Locked | Safe::NoKeychain => HashSet::new(),
    };
    (drawer.read(&key), marks)
}

impl Page {
    /// Reads the keys of this workflow. `starts`: the person asked to run it.
    pub(super) fn new(
        workflow: Workflow,
        part: Part,
        starts: bool,
        (drawer, project): (Drawer, Known),
        repaint: &Repaint,
    ) -> Page {
        let rows = rows(&workflow);
        let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        let job = Task::spawn(
            "vyron-workflow-keys",
            repaint,
            move |_: &task::Worker<()>| {
                let read = |name: &String| read(&drawer, &project, name);
                names.iter().map(read).collect()
            },
        );
        Page {
            workflow,
            part,
            alone: false,
            rows,
            chain: Chain::Opens,
            starts,
            job: Some(Job::Read(job)),
            still: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// Whether each key is there, or written.
    fn is_full(&self) -> bool {
        let there = |row: &Row| row.kept.is_some() || !row.typed.trim().is_empty();
        self.rows.iter().all(there)
    }

    fn agreed(&self) -> bool {
        self.rows.iter().flat_map(|row| &row.to).all(|to| to.agreed)
    }

    fn keys(&self) -> Keys {
        let key = |row: &Row| {
            let typed = row.typed.trim();
            let typed = (!typed.is_empty()).then(|| typed.to_owned());
            Some((row.name.clone(), typed.or_else(|| row.kept.clone())?))
        };
        self.rows.iter().filter_map(key).collect()
    }

    /// Takes what the keychain answered.
    pub(super) fn poll(&mut self) -> Option<Came> {
        match self.job.take()? {
            Job::Read(mut job) => {
                let Some(ended) = job.poll() else {
                    self.job = Some(Job::Read(job));
                    return None;
                };
                let Ended::Done(read) = ended else {
                    self.chain = Chain::Locked;
                    return Some(Came::Asks);
                };
                for (row, (safe, marks)) in self.rows.iter_mut().zip(read) {
                    match safe {
                        Safe::Found(key) => row.kept = Some(key),
                        Safe::Absent => {}
                        Safe::Locked => self.chain = Chain::Locked,
                        Safe::NoKeychain => self.chain = Chain::Missing,
                    }
                    for to in &mut row.to {
                        // A key put there by another hand was not given here.
                        to.agreed = row.kept.is_some() && marks.contains(&to.mark);
                    }
                }
                if self.starts && self.is_full() && self.agreed() {
                    return Some(Came::Given(self.keys(), true));
                }
                Some(Came::Asks)
            }
            Job::Keep(mut job) => match job.poll() {
                Some(ended) => {
                    let kept = matches!(ended, Ended::Done(true));
                    Some(Came::Given(self.keys(), kept))
                }
                None => {
                    self.job = Some(Job::Keep(job));
                    None
                }
            },
            Job::Forget(at, mut job) => {
                let Some(ended) = job.poll() else {
                    self.job = Some(Job::Forget(at, job));
                    return None;
                };
                let row = self.rows.get_mut(at)?;
                if matches!(ended, Ended::Done(true)) {
                    row.kept = None;
                    row.to.iter_mut().for_each(|to| to.agreed = false);
                    self.still = None;
                } else {
                    self.still = Some(row.name.clone());
                }
                Some(Came::Asks)
            }
        }
    }

    /// The person gives the keys to the commands that are shown: keeps those
    /// they wrote, and what they agreed to.
    pub(super) fn give(&mut self, drawer: Drawer, project: Known, repaint: &Repaint) {
        if self.is_busy() || !self.is_full() {
            return;
        }
        let kept = |row: &Row| {
            let typed = row.typed.trim();
            let typed = (!typed.is_empty()).then(|| typed.to_owned());
            let marks: Vec<String> = row.to.iter().map(|to| to.mark.clone()).collect();
            (row.name.clone(), typed, marks)
        };
        let rows: Vec<_> = self.rows.iter().map(kept).collect();
        let work = move |_: &task::Worker<()>| {
            let mut all = true;
            for (name, typed, marks) in &rows {
                let Some((key, agreed)) = places(&project, name) else {
                    return false;
                };
                if let Some(typed) = typed {
                    all &= drawer.keep(&key, Some(typed)).is_ok();
                }
                // The last ones first: the oldest are asked again.
                let mut list = marks.clone();
                let (_, before) = read(&drawer, &project, name);
                list.extend(before.into_iter().filter(|m| !marks.contains(m)));
                list.truncate(MOST.max(marks.len()));
                all &= drawer.keep(&agreed, Some(&list.join(" "))).is_ok();
            }
            all
        };
        let job = Task::spawn("vyron-workflow-keys", repaint, work);
        self.job = Some(Job::Keep(job));
    }

    /// Forgets a key, and the commands it was given to.
    pub(super) fn forget(&mut self, at: usize, drawer: Drawer, project: Known, to: &Repaint) {
        let Some(row) = self.rows.get(at).filter(|_| !self.is_busy()) else {
            return;
        };
        let name = row.name.clone();
        let work = move |_: &task::Worker<()>| {
            let Some((key, agreed)) = places(&project, &name) else {
                return false;
            };
            // Both are tried, whatever became of the first.
            let (key, agreed) = (drawer.keep(&key, None), drawer.keep(&agreed, None));
            key.is_ok() && agreed.is_ok()
        };
        let job = Task::spawn("vyron-workflow-keys", to, work);
        self.job = Some(Job::Forget(at, job));
    }
}

/// Shows the page.
pub(super) fn page(ui: &mut Ui, page: &mut Page, t: &Strings, colors: &Palette) -> Option<Click> {
    let mut clicked = None;
    let muted = |text: &str| RichText::new(text).size(12.5).color(colors.text_muted);
    let warns = |text: &str| RichText::new(text).size(12.0).color(colors.warning);
    ui.horizontal(|ui| {
        if super::view::back(ui, t) {
            clicked = Some(Click::Back);
        }
        let title = fill(t.wf_keys_title, &[&page.workflow.name]);
        ui.label(RichText::new(title).size(13.0).strong());
    });
    ui.add_space(6.0);
    ui.add(Label::new(muted(t.wf_keys_why)).wrap());
    ui.add_space(8.0);
    if matches!(page.job, Some(Job::Read(_))) {
        ui.label(muted(t.wf_keys_reading));
        return clicked;
    }
    let trouble = match page.chain {
        Chain::Opens => None,
        Chain::Locked => Some(t.wf_keys_locked),
        Chain::Missing => Some(t.wf_keys_none),
    };
    if let Some(trouble) = trouble {
        ui.add(Label::new(warns(trouble)).wrap());
        ui.add_space(6.0);
    }
    if let Some(name) = &page.still {
        ui.add(Label::new(warns(&fill(t.wf_key_still, &[name]))).wrap());
        ui.add_space(6.0);
    }
    let (ready, busy) = (page.is_full(), page.is_busy());
    let list = (ui.available_height() - 44.0).max(80.0);
    ScrollArea::vertical()
        .id_salt("wf-keys")
        .max_height(list)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (at, row) in page.rows.iter_mut().enumerate() {
                super::view::framed(ui, colors, |ui| {
                    ui.set_width(ui.available_width());
                    if one(ui, row, busy, t, colors) {
                        clicked = Some(Click::Forget(at));
                    }
                });
                ui.add_space(6.0);
            }
        });
    ui.add_space(6.0);
    ui.add_enabled_ui(ready && !busy, |ui| {
        if super::view::main_button(ui, icons::PLAY, t.wf_give, colors.accent, colors) {
            clicked = Some(Click::Give);
        }
    });
    clicked
}

/// A key, and what it is for; whether to forget it.
fn one(ui: &mut Ui, row: &mut Row, busy: bool, t: &Strings, colors: &Palette) -> bool {
    let mut forget = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(&row.name).monospace().size(13.0).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let kept = row.kept.is_some() && !busy;
            forget = kept && ui.button(t.wf_key_forget).clicked();
        });
    });
    for to in &row.to {
        ui.add_space(3.0);
        let step = fill(t.wf_key_for, &[&to.step]);
        ui.label(RichText::new(step).size(12.0).color(colors.text_muted));
        let command = RichText::new(&to.command).monospace().size(12.0);
        ui.add(Label::new(command.color(colors.text)).wrap());
        if let Some(inside) = &to.inside {
            let wall = RichText::new(super::view::sheltered(inside, t)).size(12.0);
            ui.add(Label::new(wall.color(colors.text_muted)).wrap());
        }
        if !to.agreed && row.kept.is_some() {
            let new = RichText::new(t.wf_key_new).size(12.0);
            ui.add(Label::new(new.color(colors.warning)).wrap());
        }
    }
    ui.add_space(5.0);
    let hint = match row.kept {
        Some(_) => t.wf_key_kept,
        None => t.wf_key_asked,
    };
    let wide = ui.available_width().min(520.0);
    let field = TextEdit::singleline(&mut row.typed)
        .id(egui::Id::unique(("wf-key", &row.name)))
        .password(true)
        .hint_text(hint)
        .desired_width(wide);
    let field = ui.add_enabled(!busy, field);
    let name = &row.name;
    field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::PasswordInput, true, name));
    forget
}
