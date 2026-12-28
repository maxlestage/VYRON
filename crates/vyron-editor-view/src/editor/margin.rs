//! The margin: the numbers of the lines and the arrows of the folds, the
//! breakpoints and bookmarks, the lines changed since the last commit.

use super::{Frame, gutter_number};
use crate::document::Document;
use crate::fold;
use crate::tried::Mark;
use crate::wrap::Rows;
use egui::{Align2, FontId, Painter, Rect, Response, Stroke, Ui, pos2, vec2};
use std::ops::Range;

/// The numbers and the arrows of the folds of the rows `shown`.
#[allow(clippy::too_many_arguments)]
pub(super) fn numbers(
    ui: &Ui,
    painter: &Painter,
    f: &Frame<'_>,
    doc: &Document,
    folds: &Rows,
    shown: Range<usize>,
    caret_lines: &[usize],
    response: &Response,
) {
    let Frame {
        options,
        colors,
        row,
        char_w,
        gutter,
        fold_w,
        tab,
        rect,
        viewport,
        origin,
        visible_left,
        ..
    } = *f;
    let rope = doc.buffer.rope();
    let fold_x = visible_left + gutter - char_w * 0.5 - fold_w;
    let on_folds = |pos: egui::Pos2| pos.x >= fold_x && pos.x < fold_x + fold_w;
    // Gutter, over the text when it is scrolled to the side.
    let gutter_rect = Rect::from_min_max(
        pos2(visible_left, rect.min.y + viewport.min.y),
        pos2(
            visible_left + gutter - char_w * 0.5,
            rect.min.y + viewport.max.y,
        ),
    );
    painter.rect_filled(gutter_rect, 0.0, colors.background);
    let in_gutter = response
        .hover_pos()
        .is_some_and(|pos| pos.x < visible_left + gutter);
    let gutter_font = FontId::monospace(options.font_size * 0.86);
    let main_line = doc.buffer.caret_position().0;
    for r in shown {
        let line = folds.line_of(r);
        if folds.row_of(line) != r {
            continue; // The rows a long line goes on over.
        }
        let y = origin.y + r as f32 * row + row / 2.0;
        if options.line_numbers {
            let color = if caret_lines.contains(&line) {
                colors.gutter_active
            } else {
                colors.gutter
            };
            let number = gutter_number(line, main_line, options.relative_numbers);
            painter.text(
                pos2(visible_left + gutter - char_w * 1.6 - fold_w, y),
                Align2::RIGHT_CENTER,
                number.to_string(),
                gutter_font.clone(),
                color,
            );
        }
        // The arrows of the folds: always on a folded block, on the
        // others while the pointer is in the margin.
        let folded = folds.folded_at(line).is_some();
        if folded || in_gutter && fold::foldable(rope, line, tab) {
            let hot = response
                .hover_pos()
                .is_some_and(|pos| on_folds(pos) && (pos.y - y).abs() <= row / 2.0);
            let color = if hot {
                colors.text
            } else if folded {
                colors.accent
            } else {
                colors.text_muted
            };
            painter.text(
                pos2(fold_x + fold_w / 2.0, y),
                Align2::CENTER_CENTER,
                if folded {
                    vyron_panel::icons::CHEVRON_RIGHT
                } else {
                    vyron_panel::icons::CHEVRON_DOWN
                },
                FontId::proportional(options.font_size * 0.9),
                color,
            );
        }
    }
    if response.hover_pos().is_some_and(on_folds) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// The breakpoints: red dots; a hollow one where the debugger could not
/// place it, one with an equals sign when it has a condition, a diamond when it
/// only writes; a pale one under the pointer, where a click puts one. And the
/// bookmarks, and where the program stopped.
#[allow(clippy::too_many_arguments)]
pub(super) fn points(
    ui: &Ui,
    painter: &Painter,
    f: &Frame<'_>,
    doc: &Document,
    folds: &Rows,
    shown: Range<usize>,
    response: &Response,
    row_at: impl Fn(f32) -> usize,
) {
    let Frame {
        options,
        colors,
        id,
        row,
        point_w,
        origin,
        visible_left,
        ..
    } = *f;
    let points_x = visible_left + 11.0;
    let radius = (point_w * 0.27).min(row * 0.3);
    let hovered = response
        .hover_pos()
        .filter(|p| f.is_on_points(p.x) && !doc.breakpoints.asking)
        .map(|p| folds.line_of(row_at(p.y)));
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if !ui.input(|i| i.pointer.any_down()) {
            egui::Tooltip::always_open(
                ui.ctx().clone(),
                ui.layer_id(),
                id.with("points-tip"),
                egui::PopupAnchor::Pointer,
            )
            .show(|ui| {
                ui.set_max_width(420.0);
                let of_line = |m: &&crate::debug::Mark| Some(m.line) == hovered;
                if let Some(mark) = doc.breakpoints.marks.iter().find(of_line) {
                    for said in [&mark.when.condition, &mark.when.says] {
                        if !said.is_empty() {
                            ui.label(egui::RichText::new(said).monospace());
                        }
                    }
                    if !mark.why.is_empty() {
                        ui.label(egui::RichText::new(&mark.why).color(colors.error));
                    }
                }
                ui.label(options.breakpoint_help)
            });
        }
    }
    for r in shown {
        let line = folds.line_of(r);
        if folds.row_of(line) != r {
            continue;
        }
        let center = pos2(
            points_x + point_w / 2.0,
            origin.y + r as f32 * row + row / 2.0,
        );
        if doc.bookmarks.has(line) {
            // A bookmark: a ribbon with a notch, under the dot.
            let (w, h) = (radius * 1.1, row * 0.34);
            let x = center.x - w / 2.0;
            let points = vec![
                pos2(x, center.y - h),
                pos2(x + w, center.y - h),
                pos2(x + w, center.y + h),
                pos2(x + w / 2.0, center.y + h * 0.45),
                pos2(x, center.y + h),
            ];
            painter.add(egui::Shape::Path(egui::epaint::PathShape {
                points,
                closed: true,
                fill: colors.info,
                stroke: Stroke::NONE.into(),
            }));
        }
        let mark = doc.breakpoints.marks.iter().find(|m| m.line == line);
        match mark {
            Some(m) if m.verified == Some(false) => {
                painter.circle_stroke(center, radius, Stroke::new(1.5, colors.text_muted));
            }
            // It writes and goes on: a diamond.
            Some(m) if !m.when.says.is_empty() => {
                let r = radius * 1.2;
                let sides = [vec2(0.0, -r), vec2(r, 0.0), vec2(0.0, r), vec2(-r, 0.0)];
                let points = sides.map(|side| center + side).to_vec();
                painter.add(egui::Shape::convex_polygon(
                    points,
                    colors.error,
                    Stroke::NONE,
                ));
            }
            Some(m) => {
                painter.circle_filled(center, radius, colors.error);
                // Not each time: an equals sign in it.
                if !m.when.is_always() {
                    let w = radius * 0.5;
                    for y in [-0.25, 0.25] {
                        let y = center.y + radius * y;
                        let line = Stroke::new(1.3, colors.background);
                        painter.hline(center.x - w..=center.x + w, y, line);
                    }
                }
            }
            None if hovered == Some(line) => {
                painter.circle_filled(center, radius, colors.error.gamma_multiply(0.35));
            }
            None => {}
        }
        if options.debug_line == Some(line) {
            // An arrow over the dot: the program is here.
            let (w, h) = (radius * 1.5, radius * 1.1);
            let tip = center + vec2(w, 0.0);
            let points = vec![
                center + vec2(-w, -h),
                center + vec2(w * 0.2, -h),
                tip,
                center + vec2(w * 0.2, h),
                center + vec2(-w, h),
            ];
            painter.add(egui::Shape::convex_polygon(
                points,
                colors.warning,
                Stroke::NONE,
            ));
        }
    }
}

/// The lines changed since the last commit: a bar for added (green) and
/// modified (blue) lines, a notch where lines were deleted.
pub(super) fn changes(
    painter: &Painter,
    f: &Frame<'_>,
    doc: &Document,
    folds: &Rows,
    lines: Range<usize>,
) {
    let Frame {
        colors,
        row,
        origin,
        visible_left: marks_x,
        ..
    } = *f;
    let Range {
        start: first,
        end: last,
    } = lines;
    let hunks = &doc.git.hunks;
    for (i, h) in hunks.iter().enumerate() {
        if h.new.end.max(h.new.start + 1) < first || h.new.start > last {
            continue;
        }
        let top = |line: usize| origin.y + folds.row_of(line) as f32 * row;
        let open = doc.git.open == Some(i);
        let x = marks_x + 3.0;
        let width = if open { 4.0 } else { 3.0 };
        match h.kind {
            vyron_git::HunkKind::Added | vyron_git::HunkKind::Modified => {
                let color = if h.kind == vyron_git::HunkKind::Added {
                    colors.success
                } else {
                    colors.info
                };
                let y0 = top(h.new.start) + 1.0;
                let end = h.new.end.max(h.new.start + 1) - 1;
                let y1 = top(end) + folds.count(end) as f32 * row - 1.0;
                painter.rect_filled(
                    Rect::from_min_max(pos2(x, y0), pos2(x + width, y1)),
                    1.5,
                    color,
                );
            }
            vyron_git::HunkKind::Deleted => {
                let y = top(h.new.start);
                let s = if open { 5.0 } else { 4.0 };
                painter.add(egui::Shape::convex_polygon(
                    vec![pos2(x, y - s), pos2(x + s + 1.0, y), pos2(x, y + s)],
                    colors.error,
                    Stroke::NONE,
                ));
            }
        }
    }
}

/// What the tests run of the lines, at the edge of the text: a thin green
/// line where one goes, a thick red one where none ever does.
#[allow(clippy::too_many_arguments)]
pub(super) fn tried(
    ui: &Ui,
    painter: &Painter,
    f: &Frame<'_>,
    doc: &Document,
    folds: &Rows,
    shown: Range<usize>,
    response: &Response,
    row_at: impl Fn(f32) -> usize,
) {
    let marks = &doc.lines.marks;
    if marks.is_empty() {
        return;
    }
    let Frame {
        options,
        colors,
        id,
        row,
        char_w,
        gutter,
        origin,
        visible_left,
        ..
    } = *f;
    let of = |line: usize| marks.get(line).copied().flatten();
    let edge = visible_left + gutter - char_w * 0.5;
    for r in shown {
        let Some(mark) = of(folds.line_of(r)) else {
            continue;
        };
        let (width, color) = match mark {
            Mark::Tried => (1.0, colors.success.gamma_multiply(0.7)),
            Mark::Never => (3.0, colors.error),
        };
        let top = origin.y + r as f32 * row;
        let bar = Rect::from_min_size(pos2(edge, top), vec2(width, row));
        painter.rect_filled(bar, 0.0, color);
    }
    let on_edge = |pos: &egui::Pos2| pos.x >= edge - 1.0 && pos.x < edge + 5.0;
    let hovered = response.hover_pos().filter(on_edge);
    if let Some(mark) = hovered.and_then(|pos| of(folds.line_of(row_at(pos.y))))
        && !ui.input(|i| i.pointer.any_down())
    {
        let help = match mark {
            Mark::Tried => options.tried_help,
            Mark::Never => options.never_help,
        };
        let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
        let at = egui::PopupAnchor::Pointer;
        egui::Tooltip::always_open(ctx, layer, id.with("tried-tip"), at).show(|ui| ui.label(help));
    }
}
