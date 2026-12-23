//! Project health: what Code Radar, Hotspots, Knowledge Map, the
//! Dependency Guardian and Test Radar found, in the order to deal with it
//! (`vyron_understand::health`), in a window and on the welcome screen.

use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Stroke, Ui};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::command::CommandId;
use vyron_core::i18n::fill;
use vyron_panel::task::{self, Task};
use vyron_understand::health::{Health, Item, Kind, Step, Tool};

/// The health of the project, and its reading.
#[derive(Default)]
pub struct HealthState {
    /// Whether its window is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// What was found.
    pub data: Option<Health>,
    job: Option<Task<Health>>,
}

impl HealthState {
    /// Whether the project is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }
}

impl Workbench {
    /// Opens the health of the project, read if it was not yet.
    pub(crate) fn show_health(&mut self) {
        self.understand.health.open = true;
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.understand.health.root
            || (self.understand.health.data.is_none() && !self.understand.health.reading())
        {
            self.read_health();
        }
    }

    /// Reads the project again, aside.
    pub(crate) fn read_health(&mut self) {
        // The reading before is told to stop.
        self.understand.health.job = None;
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        if root != self.understand.health.root {
            self.understand.health.data = None;
        }
        self.understand.health.root = root.clone();
        let Some(root) = root else {
            return;
        };
        let exclude = self.explorer.exclude.clone();
        let findings = self.understand.guardian.findings.clone();
        let history = self.paths.as_ref().map(|p| {
            vyron_understand::test_radar::History::of(&p.state.with_file_name("test-radar"), &root)
        });
        self.understand.health.job = Some(Task::spawn("vyron-health", &self.repaint, move |w| {
            let runs = history.map(|h| h.read()).unwrap_or_default();
            vyron_understand::health::scan(&root, &exclude, findings, runs, w.stop_flag())
        }));
    }

    /// Takes what the reading found.
    pub(crate) fn health_poll(&mut self) {
        let mut job = self.understand.health.job.take();
        let data = task::take(&mut job, self, |t| t.ph_title);
        self.understand.health.job = job;
        if data.is_some() {
            self.understand.health.data = data;
        }
    }
}

/// The command of the tool that shows a step whole, and its name.
fn tool(tool: Tool, t: &'static Strings) -> (CommandId, &'static str) {
    match tool {
        Tool::CodeRadar => (CommandId::ShowRadar, t.rd_title),
        Tool::Guardian => (CommandId::ShowDependencies, t.dg_title),
        Tool::TestRadar => (CommandId::ShowTestRadar, t.tr_title),
        Tool::Knowledge => (CommandId::ShowKnowledgeMap, t.km_title),
        Tool::Hotspots => (CommandId::ShowHotspots, t.hs_title),
    }
}

/// The title of a step, and what to do.
fn words(step: &Step, t: &'static Strings) -> (String, &'static str) {
    let n = step.count.to_string();
    let (title, advice) = match step.kind {
        Kind::Secrets => (t.ph_secrets, t.ph_secrets_do),
        Kind::Vulnerable => (t.ph_vulnerable, t.ph_vulnerable_do),
        Kind::Failing => (t.ph_failing, t.ph_failing_do),
        Kind::Lost => (t.ph_lost, t.ph_lost_do),
        Kind::Flaky => (t.ph_flaky, t.ph_flaky_do),
        Kind::MaybeSecrets => (t.ph_maybe, t.ph_maybe_do),
        Kind::Islands => (t.ph_islands, t.ph_islands_do),
        Kind::Hot => (t.ph_hot, t.ph_hot_do),
        Kind::Behind => (t.ph_behind, t.ph_behind_do),
        Kind::Unchecked => (t.ph_unchecked, t.ph_unchecked_do),
        Kind::Untested => (t.ph_untested, t.ph_untested_do),
    };
    (fill(title, &[&n]), advice)
}

/// What is known of an item, in a sentence.
fn detail(kind: Kind, item: &Item, t: &Strings) -> String {
    let v = |i: usize| item.values.get(i).map_or("", String::as_str);
    match kind {
        Kind::Secrets | Kind::MaybeSecrets | Kind::Failing => v(0).to_owned(),
        Kind::Vulnerable if !v(1).is_empty() => fill(t.ph_vulnerable_fix, &[&v(0), &v(1)]),
        Kind::Vulnerable => v(0).to_owned(),
        Kind::Lost => fill(t.ph_lost_item, &[&v(0), &v(1)]),
        Kind::Flaky => fill(t.ph_flaky_item, &[&v(0), &v(1)]),
        Kind::Islands => fill(t.ph_islands_item, &[&v(0)]),
        Kind::Hot => fill(t.ph_hot_item, &[&v(0), &v(1)]),
        Kind::Behind | Kind::Unchecked | Kind::Untested => String::new(),
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    open: Option<(PathBuf, usize)>,
    command: Option<CommandId>,
}

/// One step: its title, what to do, its first items, its tool.
fn step_card(
    ui: &mut Ui,
    step: &Step,
    first: bool,
    t: &'static Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    let colour = vyron_tools::severity_colour(step.kind.severity(), colors);
    let (title, advice) = words(step, t);
    Frame::new()
        .fill(mix(colors.surface, colour, if first { 0.10 } else { 0.04 }))
        .stroke(Stroke::new(
            if first { 1.5 } else { 1.0 },
            mix(colors.border, colour, if first { 0.7 } else { 0.3 }),
        ))
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::icons::DOT).color(colour));
                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(if first { 15.0 } else { 13.0 }),
                );
            });
            ui.label(RichText::new(advice).size(12.0).color(colors.text_muted));
            for item in &step.items {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let label = RichText::new(&item.label).monospace().size(12.0);
                    match &item.file {
                        Some(file) => {
                            if ui.link(label).clicked() {
                                asked.open = Some((file.clone(), item.line));
                            }
                        }
                        None => {
                            ui.label(label);
                        }
                    }
                    let more = detail(step.kind, item, t);
                    if !more.is_empty() {
                        ui.label(RichText::new(more).size(12.0).color(colors.text_muted));
                    }
                });
            }
            if step.count > step.items.len() && !step.items.is_empty() {
                ui.label(
                    RichText::new(fill(t.ph_more, &[&(step.count - step.items.len())]))
                        .size(12.0)
                        .color(colors.text_muted),
                );
            }
            let (command, name) = tool(step.kind.tool(), t);
            if ui
                .button(format!(
                    "{}  {}",
                    crate::icons::ARROW_RIGHT,
                    fill(t.ph_open_tool, &[&name])
                ))
                .clicked()
            {
                asked.command = Some(command);
            }
        });
}

/// The grade, the score and what was read.
fn summary(ui: &mut Ui, h: &Health, t: &'static Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        let grade = h.grade();
        ui.label(
            RichText::new(grade.to_string())
                .size(34.0)
                .strong()
                .color(vyron_tools::grade_colour(grade, colors)),
        );
        ui.vertical(|ui| {
            ui.label(
                RichText::new(fill(t.ph_score, &[&h.score]))
                    .strong()
                    .size(14.0),
            );
            let mut facts = fill(t.ph_facts, &[&h.files, &h.dependencies, &h.runs]);
            if !h.in_git {
                facts = format!("{facts} · {}", t.ph_not_git);
            }
            ui.label(RichText::new(facts).size(12.0).color(colors.text_muted));
        });
    });
}

/// The window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.understand.health.open {
        return;
    }
    let mut asked = Asked::default();
    let name = wb
        .understand
        .health
        .root
        .as_ref()
        .and_then(|r| r.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let reading = wb.understand.health.reading();
    let has_root = wb.understand.health.root.is_some();
    let data = wb.understand.health.data.as_ref();
    let header = modal::show(
        ctx,
        "vyron-project-health",
        t,
        colors,
        (crate::icons::PULSE, t.ph_title, &name),
        (900.0, 740.0),
        has_root.then_some(t.ph_refresh),
        |ui| {
            ui.label(
                RichText::new(t.ph_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(8.0);
            if !has_root {
                ui.label(t.ph_no_project);
                return;
            }
            if reading {
                ui.horizontal(|ui| {
                    // Still: the end of the reading repaints, nothing turns meanwhile.
                    ui.label(RichText::new(crate::icons::LOADING).color(colors.text_muted));
                    ui.label(RichText::new(t.ph_reading).color(colors.text_muted));
                });
            }
            let Some(h) = data else {
                return;
            };
            summary(ui, h, t, colors);
            ui.add_space(8.0);
            if h.steps.is_empty() {
                ui.label(RichText::new(t.ph_all_good).color(colors.success));
                return;
            }
            ScrollArea::vertical()
                .id_salt("vyron-health-steps")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(RichText::new(t.ph_first).strong().color(colors.accent));
                    step_card(ui, &h.steps[0], true, t, colors, &mut asked);
                    if h.steps.len() > 1 {
                        ui.add_space(10.0);
                        ui.label(RichText::new(t.ph_then).strong().color(colors.text_muted));
                        for s in &h.steps[1..] {
                            step_card(ui, s, false, t, colors, &mut asked);
                            ui.add_space(4.0);
                        }
                    }
                });
        },
    );
    if header.refresh {
        wb.read_health();
    }
    if let Some((file, line)) = asked.open {
        if let Some(root) = wb.understand.health.root.clone() {
            wb.understand.health.open = false;
            wb.open_at(root.join(file), line, 0);
        }
    } else if let Some(command) = asked.command {
        wb.understand.health.open = false;
        wb.queue.push(command);
    } else if header.close {
        wb.understand.health.open = false;
        wb.focus_editor = true;
    }
}

/// The card of the welcome screen: the grade and what to do first. The
/// project is read the first time the card shows.
pub fn welcome_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(root) = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
        return;
    };
    let loading = wb.explorer.tree.as_ref().is_some_and(|t| t.is_loading());
    if !loading
        && !wb.understand.health.reading()
        && wb.understand.health.root.as_ref() != Some(&root)
    {
        wb.read_health();
    }
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut open = false;
    Frame::new()
        .fill(mix(colors.surface, colors.accent, 0.04))
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(10)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // In a narrow window, the grade and the button go under the name.
            let narrow = ui.available_width() < 300.0;
            let layout = if narrow {
                egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(row, layout, |ui| {
                ui.label(RichText::new(crate::icons::PULSE).color(colors.accent));
                let title = egui::Label::new(RichText::new(fill(t.ph_welcome, &[&name])).strong());
                if narrow {
                    ui.add(title);
                } else {
                    // A long name leaves their room to the grade and the button.
                    ui.scope(|ui| {
                        ui.set_max_width(ui.available_width() - 190.0);
                        ui.add(title.truncate());
                    });
                }
                if let Some(h) = &wb.understand.health.data
                    && !wb.understand.health.reading()
                {
                    let grade = h.grade();
                    chip(
                        ui,
                        &format!("{grade} · {}", fill(t.ph_score, &[&h.score])),
                        vyron_tools::grade_colour(grade, colors),
                        colors,
                    );
                }
                if narrow {
                    open = ui.button(t.ph_welcome_open).clicked();
                } else {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        open = ui.button(t.ph_welcome_open).clicked();
                    });
                }
            });
            match (&wb.understand.health.data, wb.understand.health.reading()) {
                (_, true) | (None, _) => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(crate::icons::LOADING)
                                .size(12.0)
                                .color(colors.text_muted),
                        );
                        ui.label(
                            RichText::new(t.ph_reading)
                                .size(12.0)
                                .color(colors.text_muted),
                        );
                    });
                }
                (Some(h), false) => match h.steps.first() {
                    None => {
                        ui.label(
                            RichText::new(t.ph_all_good)
                                .size(12.0)
                                .color(colors.success),
                        );
                    }
                    Some(step) => {
                        let (title, advice) = words(step, t);
                        let colour = vyron_tools::severity_colour(step.kind.severity(), colors);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(t.ph_first)
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                            ui.label(RichText::new(title).size(13.0).strong().color(colour));
                        });
                        ui.label(RichText::new(advice).size(12.0).color(colors.text_muted));
                    }
                },
            }
            if wb.is_restricted() {
                ui.label(
                    RichText::new(t.ph_restricted)
                        .size(12.0)
                        .color(colors.warning),
                );
            }
        });
    if open {
        wb.queue.push(CommandId::ShowProjectHealth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_core::log::Level;

    #[test]
    fn a_reading_that_stops_unexpectedly_says_so_and_may_start_again() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.understand.health.job = Some(Task::spawn(
            "vyron-test-lost-health",
            &Default::default(),
            |_| -> Health { panic!("a bug while reading") },
        ));
        let start = std::time::Instant::now();
        while wb.understand.health.reading() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still reading"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            wb.health_poll();
        }
        let t = wb.strings();
        let said = wb.message.as_ref().expect("it says so");
        assert_eq!(said.level, Level::Error);
        assert_eq!(said.text, fill(t.task_lost, &[&t.ph_title]));
        assert!(wb.understand.health.data.is_none());
    }
}
