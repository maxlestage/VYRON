//! Where the view goes: what the commands ask, and the shade that tells the
//! text goes on above.

use crate::document::Document;
use crate::wrap::Rows;
use egui::{Color32, Rect, Ui, vec2};

/// How far down the view must go, when something asked it since the last
/// frame; the caret moves with it where the command says so.
pub(super) fn asked(doc: &mut Document, folds: &Rows, rows: usize, row: f32) -> Option<f32> {
    if doc.view.scroll_lines != 0 && doc.view.scroll_to.is_none() {
        let by = doc.view.scroll_lines as f32 * row;
        doc.view.scroll_to = Some((doc.view.scroll_y + by).max(0.0));
    }
    doc.view.scroll_lines = 0;
    let view_h = doc.view.page_height;
    half_pages(doc, folds, rows, row, view_h);
    recenter(doc, folds, row, view_h);
    caret_in_view(doc, folds, rows, row, view_h);
    doc.view.scroll_to.take()
}

/// Half a page up or down: the text and the caret move as much, so the
/// caret stays at its place in the view.
fn half_pages(doc: &mut Document, folds: &Rows, rows: usize, row: f32, view_h: f32) {
    let halves = std::mem::take(&mut doc.view.half_pages);
    if halves != 0 && view_h > 0.0 && rows > 0 {
        let half = ((view_h / row / 2.0).floor() as isize).max(1);
        let by = halves * half;
        let line = doc.buffer.rope().char_to_line(doc.buffer.selection().head);
        let r = (folds.row_of(line) as isize + by).clamp(0, rows as isize - 1) as usize;
        let (_, column) = doc.buffer.caret_position();
        let at = doc.buffer.position_at(folds.line_of(r), column);
        doc.buffer.set_caret(at, false);
        let most = (rows as f32 * row - view_h).max(0.0);
        doc.view.scroll_to = Some((doc.view.scroll_y + by as f32 * row).clamp(0.0, most));
    }
}

/// The caret's line brought to the middle, the top or the bottom.
fn recenter(doc: &mut Document, folds: &Rows, row: f32, view_h: f32) {
    if let Some(step) = doc.view.recenter.take()
        && view_h > 0.0
    {
        let head = doc.buffer.selection().head;
        let y = folds.row_of(doc.buffer.rope().char_to_line(head)) as f32 * row;
        let top = match step {
            0 => y - (view_h - row) / 2.0,
            1 => y,
            _ => y - view_h + row,
        };
        doc.view.scroll_to = Some(top.max(0.0));
    }
}

/// The caret put in the middle, at the top or at the bottom of the view,
/// its column kept.
fn caret_in_view(doc: &mut Document, folds: &Rows, rows: usize, row: f32, view_h: f32) {
    if let Some(step) = doc.view.caret_in_view.take()
        && view_h > 0.0
        && rows > 0
    {
        let first = (doc.view.scroll_y / row).ceil() as usize;
        let last = (((doc.view.scroll_y + view_h) / row).floor() as usize)
            .saturating_sub(1)
            .min(rows - 1);
        let first = first.min(last);
        let r = match step {
            0 => (first + last) / 2,
            1 => first,
            _ => last,
        };
        let line = folds.line_of(r);
        let (_, column) = doc.buffer.caret_position();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
        doc.view.caret_in_view_last = Some((at, doc.buffer.version(), step));
    }
}

/// A shade under the top edge once the text is scrolled.
pub(super) fn shade(ui: &Ui, area: Rect, offset: f32) {
    if offset > 0.5 {
        let painter = ui.painter_at(area);
        let shade = (offset / 40.0).min(1.0);
        for k in 0..6 {
            let alpha = ((6 - k) as f32 * 9.0 * shade) as u8;
            painter.rect_filled(
                Rect::from_min_size(area.min + vec2(0.0, k as f32), vec2(area.width(), 1.0)),
                0.0,
                Color32::from_black_alpha(alpha),
            );
        }
    }
}
