//! What became of the notes and the decisions, in the window of Project
//! Memory: read in the commits (`vyron-understand`), in the background.

use super::{MemoryState, kind_color, kind_icon, matches, now_secs, said_by};
use crate::look::{Palette, mix};
use crate::modal::chip;
use crate::workbench::Workbench;
use egui::{Frame, Label, Margin, RichText, ScrollArea, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::task::{Ended, Task};
use vyron_understand::memory::{Entry, FILE};
use vyron_understand::past::{self, Past, Step, What};

type Work = Task<Result<Past, String>>;

/// The past shown in the window.
#[derive(Default)]
pub(crate) struct View {
    /// Only that of this entry.
    of: Option<u64>,
    /// The project it was read in.
    root: Option<PathBuf>,
    /// Why Git does not answer there: nobody trusted the folder, for one.
    held: Option<String>,
    read: Option<Result<Past, String>>,
    work: Option<Work>,
}

impl View {
    /// That of an entry.
    pub(super) fn of(entry: u64) -> View {
        View {
            of: Some(entry),
            ..View::default()
        }
    }

    /// Reads it again.
    pub(super) fn again(&mut self) {
        self.read = None;
    }
}

/// Reads the commits once the window shows them, and when the project changes.
pub(super) fn poll(wb: &mut Workbench) {
    let repo = wb.git.state.repo.clone().filter(|_| wb.git_answers());
    let root = wb.understand.memory.root.clone();
    let held = wb.git_held_why().filter(|_| repo.is_none());
    let repaint = wb.repaint.clone();
    let Some(view) = &mut wb.understand.memory.past else {
        return;
    };
    if view.root != root {
        *view = View {
            root: root.clone(),
            of: view.of.filter(|_| view.root.is_none()),
            ..View::default()
        };
    }
    if view.held != held {
        view.held = held;
        view.read = None;
    }
    if view.held.is_some() {
        return;
    }
    if let Some(work) = &mut view.work {
        match work.poll() {
            None => return,
            Some(ended) => {
                view.work = None;
                view.read = Some(match ended {
                    Ended::Done(read) => read,
                    Ended::Lost => Err(String::new()),
                });
            }
        }
    }
    if view.read.is_some() {
        return;
    }
    let (Some(root), Some(repo)) = (root, repo) else {
        // Without Git, there is no past to read.
        view.read = Some(Ok(Past::default()));
        return;
    };
    view.work = Some(Task::spawn("vyron-memory-past", &repaint, move |_| {
        past::read(&repo, &root).map_err(|e| e.to_string())
    }));
}

pub(super) fn show(ui: &mut Ui, state: &mut MemoryState, t: &'static Strings, colors: &Palette) {
    let Some(view) = &mut state.past else {
        return;
    };
    let muted = |text: &str| RichText::new(text).color(colors.text_muted);
    if let Some(why) = &view.held {
        ui.label(muted(why));
        return;
    }
    let past = match &view.read {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(muted(t.pm_past_reading));
            });
            return;
        }
        Some(Err(why)) => {
            ui.label(RichText::new(fill(t.pm_past_failed, &[why])).color(colors.error));
            return;
        }
        Some(Ok(past)) => past,
    };
    if past.steps.is_empty() {
        ui.label(muted(&fill(t.pm_past_empty, &[&FILE])));
        return;
    }
    let mut all = false;
    if view.of.is_some() {
        all = ui.button(t.pm_past_all).clicked();
        ui.add_space(4.0);
    }
    let those = past.those(state.filter, view.of);
    let those: Vec<&Step> = those.filter(|s| matches(&s.entry, &state.search)).collect();
    if those.is_empty() {
        ui.label(muted(t.pm_no_match));
    }
    let now = now_secs();
    ScrollArea::vertical()
        .id_salt("vyron-memory-past")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for step in those {
                step_ui(ui, step, now, t, colors);
                ui.add_space(4.0);
            }
            if past.more {
                ui.label(muted(t.pm_past_more).size(12.0));
            }
        });
    if all {
        view.of = None;
    }
}

/// What an entry says, in a line or more.
fn said(entry: &Entry) -> String {
    match entry.body.is_empty() {
        true => entry.title.clone(),
        false => format!("{} — {}", entry.title, entry.body),
    }
}

fn step_ui(ui: &mut Ui, step: &Step, now: i64, t: &'static Strings, colors: &Palette) {
    let entry = &step.entry;
    let (word, color) = match &step.what {
        What::Written => (t.pm_past_written, colors.info),
        What::Changed(_) => (t.pm_past_changed, colors.warning),
        What::Answered(_) => (t.pm_past_answered, colors.text_muted),
        What::Settled if entry.task.is_some() => (t.pm_past_done, colors.success),
        What::Settled => (t.pm_past_settled, colors.success),
        What::Reopened => (t.pm_past_reopened, colors.warning),
        What::TakenOut => (t.pm_past_out, colors.error),
    };
    Frame::new()
        .fill(mix(colors.surface, colors.background, 0.45))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let icon = RichText::new(kind_icon(entry.kind)).size(14.0);
                ui.label(icon.color(kind_color(entry.kind, colors)));
                chip(ui, word, color, colors);
                ui.add(Label::new(RichText::new(&entry.title).strong().size(13.0)).wrap());
            });
            let more = match &step.what {
                What::Written | What::TakenOut => entry.body.clone(),
                What::Changed(before) if said(before) == said(entry) => String::new(),
                What::Changed(before) => fill(t.pm_past_before, &[&said(before)]),
                What::Answered(reply) => reply.text.clone(),
                What::Settled | What::Reopened => String::new(),
            };
            if !more.is_empty() {
                ui.add(Label::new(RichText::new(more).size(12.5).color(colors.text)).wrap());
            }
            let commit = step.commit.get(..8).unwrap_or(&step.commit);
            let by = said_by(&step.who, step.time, now, t);
            let by = format!("{by} · {commit} {}", step.subject);
            ui.add(Label::new(RichText::new(by).size(12.0).color(colors.text_muted)).wrap());
        });
}
