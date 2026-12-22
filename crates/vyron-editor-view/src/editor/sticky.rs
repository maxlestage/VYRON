//! Sticky scroll: the first lines of the blocks the top of the view is in
//! stay there, over the text.

use super::{Frame, Line, STICKY, colorable};
use crate::document::Document;
use crate::wrap::Rows;
use egui::{Align2, Color32, FontId, Painter, Rect, Ui, pos2, vec2};
use vyron_highlight::{self as highlight, Span};
use vyron_panel::look::mix;

/// The lines that stay, for a view that starts at `first_row`.
pub(super) fn lines(
    doc: &mut Document,
    folds: &Rows,
    first_row: usize,
    rows: usize,
    tab: usize,
) -> Vec<usize> {
    let key = (doc.buffer.version(), first_row, rows);
    match &doc.view.sticky {
        Some((k, chain)) if *k == key => chain.clone(),
        _ => {
            let rope = doc.buffer.rope();
            let mut chain: Vec<usize> = Vec::new();
            // The lines that stay cover rows: the blocks are those of
            // the first line under them.
            for _ in 0..3 {
                let under = folds.line_of((first_row + chain.len()).min(rows - 1));
                let mut next = doc.view.enclosing.of(rope, under, tab);
                next.truncate(STICKY);
                if next == chain {
                    break;
                }
                chain = next;
            }
            doc.view.sticky = Some((key, chain.clone()));
            chain
        }
    }
}

/// Draws them over the top of the text; `lay` lays out a line.
pub(super) fn show(
    ui: &Ui,
    painter: &Painter,
    f: &Frame<'_>,
    doc: &mut Document,
    sticky: &[usize],
    response: &egui::Response,
    lay: impl Fn(usize, &str, Vec<Span>) -> Line,
) {
    let Frame {
        options,
        colors,
        row,
        char_w,
        gutter,
        fold_w,
        origin,
        visible_left,
        visible_right,
        ..
    } = *f;
    let top_y = f.rect.min.y + f.viewport.min.y;
    let sticky_bottom = top_y + sticky.len() as f32 * row;
    let band = Rect::from_min_max(
        pos2(visible_left, top_y),
        pos2(visible_right, sticky_bottom),
    );
    painter.rect_filled(band, 0.0, colors.background);
    let hovered = response
        .hover_pos()
        .filter(|p| band.contains(*p))
        .map(|p| ((p.y - top_y) / row).floor() as usize);
    let rope = doc.buffer.rope();
    for (k, &line) in sticky.iter().enumerate() {
        let y = top_y + k as f32 * row;
        let cell = Rect::from_min_max(pos2(visible_left, y), pos2(visible_right, y + row));
        let tint = if hovered == Some(k) { 0.08 } else { 0.035 };
        painter.rect_filled(cell, 0.0, mix(colors.background, colors.text, tint));
        let state = doc
            .view
            .highlight
            .start_of(line, doc.language, |i| colorable(rope, i));
        let text = rope.line(line);
        let (spans, _) = highlight::spans(&text, doc.language, state);
        let laid = lay(line, &text, spans);
        laid.paint(
            painter,
            pos2(origin.x, y + (row - laid.height()) / 2.0),
            colors.text,
        );
        // Its number, in the margin.
        painter.rect_filled(
            Rect::from_min_max(
                pos2(visible_left, y),
                pos2(visible_left + gutter - char_w * 0.5, y + row),
            ),
            0.0,
            mix(colors.background, colors.text, tint),
        );
        if options.line_numbers {
            painter.text(
                pos2(visible_left + gutter - char_w * 1.6 - fold_w, y + row / 2.0),
                Align2::RIGHT_CENTER,
                (line + 1).to_string(),
                FontId::monospace(options.font_size * 0.86),
                colors.gutter_active,
            );
        }
    }
    // A shade under them.
    for k in 0..5 {
        let alpha = ((5 - k) as f32 * 10.0) as u8;
        painter.rect_filled(
            Rect::from_min_size(
                pos2(visible_left, sticky_bottom + k as f32),
                vec2(visible_right - visible_left, 1.0),
            ),
            0.0,
            Color32::from_black_alpha(alpha),
        );
    }
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}
