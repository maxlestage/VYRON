//! What the runs that were kept teach of a workflow (`vyron_workflow::Learnt`):
//! how long it takes, under its buttons, and a page of hints.
//!
//! A hint writes nothing. It opens the form of its step, filled in as it could
//! be: the person looks at what the workflow becomes, and saves or not.

use super::view::{Asked, back, framed};
use super::{Going, WorkflowsState};
use crate::rewrite::text_in;
use egui::{Align, Label, Layout, RichText, ScrollArea, Ui, vec2};
use std::time::Duration;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_workflow::{FILE, Learnt, Lesson, Now, Sheet, Usual, What, Workflow};

/// What was learnt of a workflow, and from what.
pub(super) struct Its {
    workflow: Workflow,
    turn: u64,
    learnt: Learnt,
}

impl Its {
    /// What it says of this workflow, if it is about it.
    pub(super) fn of(&self, workflow: &Workflow) -> Option<&Learnt> {
        (self.workflow == *workflow).then_some(&self.learnt)
    }

    /// The step of a hint, and as it could be.
    pub(super) fn lesson(&self, at: usize) -> Option<(usize, Option<Sheet>)> {
        let lesson = self.learnt.lessons.get(at)?;
        Some((lesson.step, lesson.better.clone()))
    }
}

impl WorkflowsState {
    /// Learns from the runs again when there are others, or when the workflow
    /// shown is not the same.
    pub(super) fn learns(&mut self) {
        let turn = self.kept.turn;
        let (Some(workflow), Some(root)) = (self.workflow(), &self.root) else {
            self.learnt = None;
            return;
        };
        let known = |its: &Its| its.turn == turn && its.workflow == *workflow;
        if self.learnt.as_ref().is_some_and(known) {
            return;
        }
        let text = text_in(&root.join(FILE)).unwrap_or_default();
        self.learnt = Some(Its {
            learnt: Learnt::of(&self.kept.runs, workflow, &text),
            workflow: workflow.clone(),
            turn,
        });
    }
}

/// How long this step takes, when it is known.
pub(super) fn usual(learnt: Option<&Learnt>, at: usize) -> Option<Usual> {
    learnt?.steps.get(at).copied().flatten()
}

/// A time that is only an idea: no more precise than it is true.
pub(super) fn about(time: Duration) -> String {
    let secs = time.as_secs_f64().round() as u64;
    match secs {
        0..60 => format!("{} s", secs.max(1)),
        60..600 => {
            let tens = (secs + 5) / 10 * 10;
            match tens % 60 {
                0 => format!("{} min", tens / 60),
                left => format!("{} min {left} s", tens / 60),
            }
        }
        600..7_200 => format!("{} min", (secs + 30) / 60),
        _ => {
            let minutes = (secs + 30) / 60;
            format!("{} h {:02}", minutes / 60, minutes % 60)
        }
    }
}

/// What the workflow is about to take, or what is left of it, and the way to
/// its hints; whether that way was taken.
pub(super) fn line(
    ui: &mut Ui,
    learnt: &Learnt,
    workflow: &Workflow,
    going: Option<&Going>,
    t: &Strings,
    colors: &Palette,
) -> bool {
    let worth = |time: &Duration| *time >= Duration::from_secs(1);
    let running = going.filter(|going| going.running());
    let left = running.and_then(|going| {
        let now: Vec<Now> = going
            .steps
            .iter()
            .map(|step| match (step.left.is_some(), step.started) {
                (true, _) => Now::Over,
                (false, Some(since)) => Now::Runs(since.elapsed()),
                (false, None) => Now::Waits,
            })
            .collect();
        learnt.left(workflow, &now).filter(worth)
    });
    let whole = learnt.whole(workflow).filter(worth);
    let said = left.map(|left| fill(t.wl_left, &[&about(left)]));
    let said = said.or(whole.map(|whole| fill(t.wl_usual, &[&about(whole)])));
    let hints = learnt.lessons.len();
    if said.is_none() && hints == 0 {
        return false;
    }
    let mut clicked = false;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        // Even with nothing to say, the line keeps its place: what is under it
        // does not move when the workflow starts.
        if said.is_some() || running.is_some() {
            let said = said.unwrap_or_default();
            ui.label(RichText::new(said).size(12.0).color(colors.text_muted));
        }
        // They are for when nothing runs.
        if hints > 0 && running.is_none() {
            let text = fill(t.wl_lessons, &[&hints]);
            clicked = ui.link(RichText::new(text).size(12.0)).clicked();
        }
    });
    clicked
}

/// What a hint says.
fn says(lesson: &Lesson, workflow: &Workflow, t: &Strings) -> String {
    match &lesson.what {
        What::Alongside(before, won) => {
            let before = &workflow.steps[*before].name;
            fill(t.wl_alongside, &[before, &about(*won)])
        }
        What::Always(took) => fill(t.wl_always, &[&about(*took)]),
        What::Unsteady => t.wl_unsteady.to_owned(),
        What::Again(times, all) => fill(t.wl_again, &[times, all]),
        What::TriedInVain(times) => fill(t.wl_in_vain, &[times]),
        What::ShortOfTime(times) => fill(t.wl_short, &[times]),
        What::Endless => t.wl_endless.to_owned(),
        What::Breaks(times, all) => fill(t.wl_breaks, &[times, all]),
    }
}

/// The hints, the most useful first.
pub(super) fn page(
    ui: &mut Ui,
    learnt: &Learnt,
    workflow: &Workflow,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let mut asked = None;
    ui.horizontal(|ui| {
        if back(ui, t) {
            asked = Some(Asked::Lessons(false));
        }
        let title = fill(t.wl_title, &[&workflow.name]);
        ui.add(Label::new(RichText::new(title).size(13.5).strong()).truncate());
    });
    ui.add_space(4.0);
    let about = fill(t.wl_about, &[&learnt.runs]);
    ui.add(Label::new(RichText::new(about).size(12.0).color(colors.text_muted)).wrap());
    ui.add_space(8.0);
    ScrollArea::vertical()
        .id_salt("wf-lessons")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (at, lesson) in learnt.lessons.iter().enumerate() {
                framed(ui, colors, |ui| {
                    ui.set_width(ui.available_width());
                    let name = &workflow.steps[lesson.step].name;
                    let height = vec2(ui.available_width(), 24.0);
                    ui.allocate_ui_with_layout(
                        height,
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            let (text, ask) = match lesson.better {
                                Some(_) => (t.wl_settle, Asked::Better(at)),
                                None => (t.wl_look, Asked::See(lesson.step)),
                            };
                            if ui.button(text).clicked() {
                                asked = Some(ask);
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.label(RichText::new(icons::INFO).color(colors.accent));
                                let name = RichText::new(name).size(13.0).strong();
                                ui.add(Label::new(name).truncate());
                            });
                        },
                    );
                    ui.add_space(2.0);
                    let says = RichText::new(says(lesson, workflow, t)).size(12.5);
                    ui.add(Label::new(says).wrap());
                });
                ui.add_space(6.0);
            }
        });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_said_no_more_precisely_than_it_is_known() {
        for (secs, said) in [
            (0.2, "1 s"),
            (59.4, "59 s"),
            (62.0, "1 min"),
            (77.0, "1 min 20 s"),
            (119.0, "2 min"),
            (598.0, "10 min"),
            (640.0, "11 min"),
            (7_500.0, "2 h 05"),
        ] {
            assert_eq!(about(Duration::from_secs_f64(secs)), said);
        }
    }
}
