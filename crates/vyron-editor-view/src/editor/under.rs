//! What is under the text: the line where the program stopped, the two
//! sides of a conflict, the line of the caret, and the rulers.

use super::Frame;
use crate::document::Document;
use crate::wrap::Rows;
use egui::{Color32, Painter, Rect, Stroke, pos2};
use std::ops::Range;
use vyron_panel::look::mix;

/// Paints what is under the lines in view.
pub(super) fn show(
    painter: &Painter,
    f: &Frame<'_>,
    doc: &Document,
    folds: &Rows,
    lines: Range<usize>,
    caret_lines: &[usize],
) {
    let Frame {
        options, colors, ..
    } = *f;
    // The line where the program stopped.
    if let Some(l) = options.debug_line.filter(|l| lines.contains(l))
        && !folds.is_hidden(l)
    {
        band(painter, f, folds, l, colors.warning.gamma_multiply(0.16));
    }
    // The two sides of the conflicts of a merge.
    let conflicts = &doc.view.conflicts.list;
    if !conflicts.is_empty() {
        for l in lines.clone().filter(|l| !folds.is_hidden(*l)) {
            if let Some(tint) = crate::conflict::tint(conflicts, l, colors) {
                band(painter, f, folds, l, tint);
            }
        }
    }
    if options.highlight_current_line {
        for &l in caret_lines.iter().filter(|l| lines.contains(*l)) {
            band(painter, f, folds, l, colors.line_highlight);
        }
    }
    rulers(painter, f);
}

/// A color behind all the rows of a line, from side to side.
fn band(painter: &Painter, f: &Frame<'_>, folds: &Rows, line: usize, color: Color32) {
    let y = f.origin.y + folds.row_of(line) as f32 * f.row;
    painter.rect_filled(
        Rect::from_min_max(
            pos2(f.visible_left, y),
            pos2(f.visible_right, y + folds.count(line) as f32 * f.row),
        ),
        0.0,
        color,
    );
}

/// The rulers: a thin line down the view at each column chosen.
fn rulers(painter: &Painter, f: &Frame<'_>) {
    let Frame {
        options, colors, ..
    } = *f;
    let ruler = mix(colors.background, colors.text_muted, 0.28);
    for &col in options.rulers.iter().filter(|c| **c > 0) {
        let x = (f.origin.x + f32::from(col) * f.char_w).round() + 0.5;
        if x > f.visible_left + f.gutter && x < f.visible_right {
            let top = f.rect.min.y + f.viewport.min.y;
            painter.line_segment(
                [pos2(x, top), pos2(x, top + f.viewport.height())],
                Stroke::new(1.0, ruler),
            );
        }
    }
}
