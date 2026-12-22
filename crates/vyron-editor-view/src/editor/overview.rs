//! The whole file in one strip, at the right edge: what changed, what is
//! found, what is wrong, and where the carets are.

use super::minimap::Scroll;
use crate::document::Document;
use crate::wrap::Rows;
use egui::{Color32, Id, Rect, Sense, Ui, pos2};
use vyron_panel::look::Palette;

/// Shows the strip, and takes the clicks on it.
pub(super) fn show(
    ui: &Ui,
    doc: &mut Document,
    strip: Rect,
    id: Id,
    scroll: &Scroll<'_>,
    colors: &Palette,
) {
    paint(ui, doc, strip, scroll.folds, colors);
    // A click on the strip brings that part of the file to the middle; a
    // drag still goes to the scroll bar under it.
    let hit = ui.interact(strip, id.with("overview"), Sense::click());
    if hit.clicked()
        && let Some(pos) = hit.interact_pointer_pos()
    {
        let lines = doc.buffer.rope().len_lines();
        let fraction = ((pos.y - strip.top()) / strip.height()).clamp(0.0, 1.0);
        let target = fraction * scroll.folds.rows(lines) as f32;
        let view = scroll.view;
        let most = (scroll.content - view).max(0.0);
        doc.view.scroll_to = Some((target * scroll.row - view / 2.0).clamp(0.0, most));
        ui.ctx().request_repaint();
    }
}

/// The width of the strip of the whole file.
pub(super) const WIDTH: f32 = 7.0;

/// Where the marks of the whole file go in the strip, in three lanes: the
/// changes since the last commit, the matches of the search, the problems.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Tick {
    /// From the top of the strip, 0 to 1, and how far down it goes.
    pub(super) from: f32,
    pub(super) to: f32,
    /// 0: changes, 1: matches, 2: problems, 3: a caret (all the width).
    pub(super) lane: u8,
    pub(super) color: Color32,
}

/// The marks of the strip of the whole file.
pub(super) fn ticks(doc: &Document, rows: &Rows, colors: &Palette) -> Vec<Tick> {
    let rope = doc.buffer.rope();
    let lines = rope.len_lines();
    let total = rows.rows(lines).max(1) as f32;
    let at = |line: usize| rows.row_of(line.min(lines - 1)) as f32 / total;
    let span = |first: usize, last: usize| {
        let to = (rows.row_of(last.min(lines - 1)) + rows.count(last.min(lines - 1))) as f32;
        (at(first), to / total)
    };
    let mut out = Vec::new();
    for h in doc.git.hunks.iter() {
        let (color, (from, to)) = match h.kind {
            vyron_git::HunkKind::Added => (
                colors.success,
                span(h.new.start, h.new.end.max(h.new.start + 1) - 1),
            ),
            vyron_git::HunkKind::Modified => (
                colors.info,
                span(h.new.start, h.new.end.max(h.new.start + 1) - 1),
            ),
            vyron_git::HunkKind::Deleted => (colors.error, (at(h.new.start), at(h.new.start))),
        };
        out.push(Tick {
            from,
            to,
            lane: 0,
            color,
        });
    }
    // Many matches: one mark a line is enough.
    let mut last = usize::MAX;
    for m in doc.view.found.iter().take(20_000) {
        let line = rope.char_to_line(m.start.min(rope.len_chars()));
        if line != last {
            last = line;
            let (from, to) = span(line, line);
            out.push(Tick {
                from,
                to,
                lane: 1,
                color: colors.warning,
            });
        }
    }
    // The errors over the warnings.
    let mut marks: Vec<&crate::lsp::Mark> = doc.view.marks.iter().collect();
    marks.sort_by_key(|m| std::cmp::Reverse(m.severity));
    for m in marks {
        if m.severity > vyron_lsp::proto::Severity::Warning {
            continue;
        }
        let line = rope.char_to_line(m.range.start.min(rope.len_chars()));
        let (from, to) = span(line, line);
        out.push(Tick {
            from,
            to,
            lane: 2,
            color: crate::lsp::severity_color(m.severity, colors),
        });
    }
    for s in doc.buffer.selections() {
        let line = rope.char_to_line(s.head);
        let (from, _) = span(line, line);
        out.push(Tick {
            from,
            to: from,
            lane: 3,
            color: colors.text,
        });
    }
    out
}

/// Draws the strip of the whole file.
fn paint(ui: &Ui, doc: &Document, strip: Rect, rows: &Rows, colors: &Palette) {
    let ticks = ticks(doc, rows, colors);
    if ticks.is_empty() {
        return;
    }
    let painter = ui.painter_at(strip);
    let lane = strip.width() / 3.0;
    for t in ticks {
        let y0 = strip.top() + t.from * strip.height();
        let y1 = (strip.top() + t.to * strip.height()).max(y0 + 2.0);
        let (x0, x1) = if t.lane == 3 {
            (strip.left(), strip.right())
        } else {
            let x = strip.left() + f32::from(t.lane) * lane;
            (x, x + lane - 0.5)
        };
        let (y0, y1) = if t.lane == 3 {
            (y0, y0 + 1.5)
        } else {
            (y0, y1)
        };
        painter.rect_filled(
            Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)),
            0.0,
            t.color.gamma_multiply(if t.lane == 3 { 0.7 } else { 0.85 }),
        );
    }
}
