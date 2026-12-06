//! Visual Pipeline: the continuous integration of the project, drawn as a
//! graph of its jobs (`vyron-insight`).

use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::epaint::CubicBezierShape;
use egui::{
    Align2, Color32, FontId, Frame, Margin, Rect, RichText, Role, ScrollArea, Sense, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_insight::pipeline::{Job, Provider, Workflow};

/// The width of a card.
const CARD_W: f32 = 210.0;
/// The height of a card.
const CARD_H: f32 = 66.0;
/// Between two columns.
const GAP_X: f32 = 70.0;
/// Between two cards of a column.
const GAP_Y: f32 = 18.0;
/// Around the graph.
const PAD: f32 = 16.0;
/// The width of the panel of the chosen job.
const SIDE: f32 = 320.0;

/// The Visual Pipeline window.
#[derive(Default)]
pub struct PipelineState {
    /// Whether it is open.
    pub open: bool,
    /// The project read.
    pub root: Option<PathBuf>,
    /// Its workflows.
    pub workflows: Vec<Workflow>,
    /// The workflow shown.
    pub chosen: usize,
    /// The job chosen in it.
    pub selected: Option<usize>,
}

impl Workbench {
    /// Opens Visual Pipeline and reads the files of the CI again.
    pub(crate) fn show_pipeline(&mut self) {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        let state = &mut self.pipeline;
        let before = state.workflows.get(state.chosen).map(|w| w.file.clone());
        state.open = true;
        state.workflows = root
            .as_deref()
            .map(vyron_insight::pipeline::read)
            .unwrap_or_default();
        // The same workflow as before, if it is still there.
        state.chosen = before
            .and_then(|f| state.workflows.iter().position(|w| w.file == f))
            .unwrap_or(0);
        if state.root != root {
            state.selected = None;
        }
        state.selected = state.selected.filter(|&i| {
            state
                .workflows
                .get(state.chosen)
                .is_some_and(|w| i < w.jobs.len())
        });
        state.root = root;
    }
}

/// Where each card is: its column, then its place in the column.
fn places(w: &Workflow) -> Vec<Rect> {
    let mut rows = vec![0usize; w.columns()];
    w.jobs
        .iter()
        .map(|j| {
            let row = rows[j.depth];
            rows[j.depth] += 1;
            Rect::from_min_size(
                pos2(
                    PAD + j.depth as f32 * (CARD_W + GAP_X),
                    PAD + 22.0 + row as f32 * (CARD_H + GAP_Y),
                ),
                vec2(CARD_W, CARD_H),
            )
        })
        .collect()
}

/// The expressions of the CI, `${{ matrix.os }}`, written `‹matrix.os›`.
fn pretty(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${{") {
        let Some(end) = rest[start..].find("}}") else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push('‹');
        out.push_str(rest[start + 3..start + end].trim());
        out.push('›');
        rest = &rest[start + end + 2..];
    }
    out.push_str(rest);
    out
}

/// Shortens a text to `most` characters.
fn short(text: &str, most: usize) -> String {
    let text = &pretty(text);
    if text.chars().count() > most {
        let cut: String = text.chars().take(most.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        text.to_owned()
    }
}

/// What is asked in the window, done once it is drawn.
enum Ask {
    Open(PathBuf, usize),
}

/// The window of Visual Pipeline.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.pipeline.open {
        return;
    }
    let jobs: usize = wb.pipeline.workflows.iter().map(|w| w.jobs.len()).sum();
    let subtitle = match wb.pipeline.workflows.len() {
        0 => String::new(),
        1 => fill(t.vp_jobs, &[&jobs]),
        n => fill(t.vp_summary, &[&n, &jobs]),
    };
    let mut ask = None;
    let state = &mut wb.pipeline;
    let header = modal::show(
        ctx,
        "vyron-pipeline",
        t,
        colors,
        (crate::icons::PIPELINE, t.vp_title, &subtitle),
        (1100.0, 680.0),
        Some(t.dg_reload),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.dg_no_project).color(colors.text_muted));
                return;
            }
            if state.workflows.is_empty() {
                ui.label(RichText::new(t.vp_none).color(colors.text_muted));
                return;
            }
            // The workflows.
            ui.horizontal_wrapped(|ui| {
                for (i, w) in state.workflows.iter().enumerate() {
                    let color = if w.error.is_some() {
                        colors.error
                    } else if i == state.chosen {
                        colors.text
                    } else {
                        colors.text_muted
                    };
                    let icon = match w.provider {
                        Provider::Actions => crate::icons::PIPELINE,
                        Provider::GitLab => crate::icons::BRANCH,
                    };
                    let r = ui.selectable_label(
                        i == state.chosen,
                        RichText::new(format!("{icon} {}", w.name)).color(color),
                    );
                    if r.on_hover_text(w.file.display().to_string()).clicked() && i != state.chosen
                    {
                        state.chosen = i;
                        state.selected = None;
                    }
                }
            });
            let Some(w) = state.workflows.get(state.chosen) else {
                return;
            };
            ui.horizontal_wrapped(|ui| {
                let file = ui.link(
                    RichText::new(w.file.display().to_string())
                        .monospace()
                        .size(11.5),
                );
                if file.clicked() {
                    ask = Some(Ask::Open(w.file.clone(), 1));
                }
                if !w.triggers.is_empty() {
                    ui.label(RichText::new(t.vp_on).size(12.0).color(colors.text_muted));
                    for trigger in &w.triggers {
                        chip(ui, trigger, colors.info, colors);
                    }
                }
                if state.selected.is_none() && w.error.is_none() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(t.vp_pick).size(12.0).color(colors.text_muted));
                    });
                }
            });
            ui.separator();
            if let Some(e) = &w.error {
                ui.label(RichText::new(fill(t.vp_error, &[e])).color(colors.error));
                return;
            }
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                if state.selected.is_none() {
                    canvas(ui, w, &mut state.selected, t, colors);
                    return;
                }
                let graph_w = (ui.available_width() - SIDE - 12.0).max(200.0);
                let down = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(vec2(graph_w, height), down, |ui| {
                    canvas(ui, w, &mut state.selected, t, colors);
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2(SIDE, height), down, |ui| {
                    ui.set_width(SIDE);
                    side(ui, w, &mut state.selected, t, colors, &mut ask);
                });
            });
        },
    );
    if header.refresh {
        wb.show_pipeline();
    }
    if let Some(Ask::Open(file, line)) = ask {
        let root = wb.pipeline.root.clone().unwrap_or_default();
        wb.pipeline.open = false;
        wb.open_at(root.join(file), line.saturating_sub(1), 0);
    } else if header.close {
        wb.pipeline.open = false;
        wb.focus_editor = true;
    }
}

/// The graph: the jobs in columns, linked to those they wait for.
fn canvas(
    ui: &mut Ui,
    w: &Workflow,
    selected: &mut Option<usize>,
    t: &'static Strings,
    colors: &Palette,
) {
    let places = places(w);
    let edges = w.edges();
    let width = PAD * 2.0 + w.columns() as f32 * (CARD_W + GAP_X) - GAP_X;
    let height = places.iter().map(|r| r.max.y).fold(0.0, f32::max) + PAD;
    ScrollArea::both()
        .id_salt(("vyron-pipeline-canvas", &w.file))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let at = |r: Rect| r.translate(area.min.to_vec2());
            let painter = ui.painter_at(ui.clip_rect());
            // The stages of GitLab, over their columns.
            if w.provider == Provider::GitLab {
                for col in 0..w.columns() {
                    let mut stages: Vec<&str> = w
                        .jobs
                        .iter()
                        .filter(|j| j.depth == col)
                        .filter_map(|j| j.stage.as_deref())
                        .collect();
                    stages.dedup();
                    let x = area.min.x + PAD + col as f32 * (CARD_W + GAP_X);
                    painter.text(
                        pos2(x + 2.0, area.min.y + PAD),
                        Align2::LEFT_TOP,
                        format!("{} · {}", t.vp_stage, stages.join(", ")).to_uppercase(),
                        FontId::proportional(10.5),
                        colors.text_muted,
                    );
                }
            }
            let hovered = ui.input(|i| i.pointer.hover_pos()).and_then(|p| {
                places
                    .iter()
                    .position(|r| at(*r).contains(p) && ui.clip_rect().contains(p))
            });
            let lit = selected.or(hovered);
            // The links, under the cards.
            for &(from, to) in &edges {
                let a = at(places[from]);
                let b = at(places[to]);
                let start = pos2(a.max.x, a.center().y);
                let end = pos2(b.min.x - 4.0, b.center().y);
                let bend = ((end.x - start.x) * 0.5).max(30.0);
                let on = lit.is_some_and(|i| i == from || i == to);
                let color = if on {
                    colors.accent
                } else {
                    mix(colors.border, colors.text_muted, 0.45)
                };
                painter.add(CubicBezierShape::from_points_stroke(
                    [
                        start,
                        pos2(start.x + bend, start.y),
                        pos2(end.x - bend, end.y),
                        end,
                    ],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(if on { 2.0 } else { 1.3 }, color),
                ));
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        end + vec2(4.0, 0.0),
                        end + vec2(-3.0, -4.0),
                        end + vec2(-3.0, 4.0),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
            for (i, job) in w.jobs.iter().enumerate() {
                let rect = at(places[i]);
                let r = ui
                    .interact(
                        rect,
                        egui::Id::unique(("vyron-pipeline-job", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &job.name));
                if r.clicked() {
                    *selected = if *selected == Some(i) { None } else { Some(i) };
                }
                card(
                    &painter,
                    rect,
                    job,
                    *selected == Some(i),
                    r.hovered(),
                    t,
                    colors,
                );
            }
        });
}

/// A job, on its card.
fn card(
    painter: &egui::Painter,
    rect: Rect,
    job: &Job,
    chosen: bool,
    hovered: bool,
    t: &'static Strings,
    colors: &Palette,
) {
    let back = if chosen {
        mix(colors.surface_alt, colors.accent, 0.16)
    } else if hovered {
        mix(colors.surface_alt, colors.text, 0.05)
    } else {
        colors.surface_alt
    };
    painter.rect_filled(rect, 9.0, back);
    painter.rect_stroke(
        rect,
        9.0,
        Stroke::new(
            if chosen { 1.6 } else { 1.0 },
            if chosen {
                colors.accent
            } else {
                mix(colors.border, colors.text_muted, 0.2)
            },
        ),
        egui::StrokeKind::Inside,
    );
    // A bar on the left: what kind of job.
    let bar = if job.calls.is_some() {
        colors.info
    } else if job.condition.is_some() {
        colors.warning
    } else {
        colors.accent
    };
    painter.rect_filled(
        Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(3.0, rect.height() - 20.0)),
        2.0,
        bar,
    );
    let left = rect.min.x + 14.0;
    painter.text(
        pos2(left, rect.min.y + 10.0),
        Align2::LEFT_TOP,
        short(&job.name, 26),
        FontId::proportional(13.0),
        colors.text,
    );
    let mut second = if job.runs_on.is_empty() {
        String::new()
    } else {
        short(&job.runs_on, 22)
    };
    if job.matrix != 1 {
        let n = if job.matrix == 0 {
            "×?".to_owned()
        } else {
            format!("×{}", job.matrix)
        };
        second = if second.is_empty() {
            n
        } else {
            format!("{second}  {n}")
        };
    }
    painter.text(
        pos2(left, rect.min.y + 29.0),
        Align2::LEFT_TOP,
        second,
        FontId::monospace(10.5),
        colors.text_muted,
    );
    let third = match &job.calls {
        Some(calls) => format!("→ {}", short(calls, 26)),
        None if job.steps.len() == 1 => t.vp_step_one.to_owned(),
        None => fill(t.vp_steps_count, &[&job.steps.len()]),
    };
    painter.text(
        pos2(left, rect.min.y + 45.0),
        Align2::LEFT_TOP,
        third,
        FontId::proportional(11.0),
        colors.text_muted,
    );
    if job.condition.is_some() {
        painter.text(
            pos2(rect.max.x - 10.0, rect.min.y + 10.0),
            Align2::RIGHT_TOP,
            "if",
            FontId::monospace(10.5),
            colors.warning,
        );
    }
}

/// The panel of the chosen job: what it waits for, where it runs, its steps.
fn side(
    ui: &mut Ui,
    w: &Workflow,
    selected: &mut Option<usize>,
    t: &'static Strings,
    colors: &Palette,
    ask: &mut Option<Ask>,
) {
    let Some(job) = selected.and_then(|i| w.jobs.get(i)) else {
        return;
    };
    ScrollArea::vertical()
        .id_salt("vyron-pipeline-side")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(pretty(&job.name)).strong().size(15.0)).wrap());
            if job.name != job.id {
                ui.label(
                    RichText::new(&job.id)
                        .monospace()
                        .size(11.0)
                        .color(colors.text_muted),
                );
            }
            if ui.link(t.vp_open).clicked() {
                *ask = Some(Ask::Open(w.file.clone(), job.line));
            }
            ui.add_space(6.0);
            let row = |ui: &mut Ui, label: &str, value: &str, color: Color32| {
                ui.label(RichText::new(label).size(11.0).color(colors.text_muted));
                ui.add(
                    egui::Label::new(RichText::new(value).monospace().size(11.5).color(color))
                        .wrap(),
                );
                ui.add_space(4.0);
            };
            if let Some(stage) = &job.stage {
                row(ui, t.vp_stage, stage, colors.text);
            }
            if !job.runs_on.is_empty() {
                row(ui, t.vp_runs_on, &pretty(&job.runs_on), colors.text);
            }
            if job.matrix != 1 {
                let text = if job.matrix == 0 {
                    t.vp_matrix_dynamic.to_owned()
                } else {
                    fill(t.vp_matrix, &[&job.matrix])
                };
                ui.label(RichText::new(text).size(12.0).color(colors.text));
                ui.add_space(4.0);
            }
            if let Some(condition) = &job.condition {
                row(ui, t.vp_condition, condition, colors.warning);
            }
            if let Some(calls) = &job.calls {
                row(ui, t.vp_calls, calls, colors.info);
            }
            if !job.needs.is_empty() {
                ui.label(
                    RichText::new(t.vp_needs)
                        .size(11.0)
                        .color(colors.text_muted),
                );
                ui.horizontal_wrapped(|ui| {
                    for need in &job.needs {
                        let found = w.jobs.iter().position(|j| &j.id == need);
                        let name = pretty(found.map_or(need.as_str(), |i| w.jobs[i].name.as_str()));
                        if chip(ui, &name, colors.accent, colors)
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && found.is_some()
                        {
                            *selected = found;
                        }
                    }
                });
                ui.add_space(4.0);
            }
            if !job.steps.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(fill(t.vp_steps, &[&job.steps.len()]))
                        .strong()
                        .size(12.5),
                );
                for (n, step) in job.steps.iter().enumerate() {
                    Frame::new()
                        .fill(mix(colors.surface, colors.background, 0.5))
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                ui.label(
                                    RichText::new(format!("{}", n + 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(colors.text_muted),
                                );
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(&step.name).size(12.5))
                                            .wrap(),
                                    );
                                    if let Some(uses) = &step.uses
                                        && uses != &step.name
                                    {
                                        ui.label(
                                            RichText::new(uses)
                                                .monospace()
                                                .size(11.0)
                                                .color(colors.accent),
                                        );
                                    }
                                    if let Some(run) = &step.run
                                        && run.trim() != step.name
                                    {
                                        let lines: Vec<&str> = run.lines().take(4).collect();
                                        let mut shown = lines.join("\n");
                                        if run.lines().count() > 4 {
                                            shown.push_str("\n…");
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(shown)
                                                    .monospace()
                                                    .size(10.5)
                                                    .color(colors.text_muted),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });
                            });
                        });
                    ui.add_space(3.0);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_go_in_columns_without_overlapping() {
        let source = "jobs:\n  a:\n    steps: []\n  b:\n    steps: []\n  c:\n    needs: [a, b]\n    steps: []\n";
        let w = vyron_insight::pipeline::actions(source, PathBuf::from("ci.yml"));
        let p = places(&w);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].min.x, p[1].min.x, "a and b in the first column");
        assert!(p[1].min.y >= p[0].max.y, "one under the other");
        assert!(p[2].min.x > p[0].max.x, "c after them");
        assert_eq!(short("abcdef", 4), "abc…");
        assert_eq!(
            pretty("Build ${{ matrix.name }} on ${{matrix.os}}"),
            "Build ‹matrix.name› on ‹matrix.os›"
        );
        assert_eq!(pretty("${{ broken"), "${{ broken");
    }
}
