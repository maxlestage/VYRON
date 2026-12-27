//! The caret, and the suggestion of the assistant after it.

use super::{Frame, Output, TYPED_FOR, caret_shape, surrounding_lines};
use crate::document::Document;
use crate::wrap::Rows;
use egui::{FontFamily, FontId, Painter, Rect, Stroke, Ui, pos2, vec2};
use vyron_panel::look::{MONO_ITALIC_FAMILY, mix};

/// The suggestion: its first line after the caret, the others under it,
/// over the text, in grey; a mark says Tab takes it.
pub(super) fn ghost(painter: &Painter, f: &Frame<'_>, text: &str, caret: Rect) -> Rect {
    let Frame {
        options,
        colors,
        row,
        char_w,
        tab,
        origin,
        visible_right,
        ..
    } = *f;
    let italic = FontId::new(
        options.font_size,
        FontFamily::Name(MONO_ITALIC_FAMILY.into()),
    );
    let grey = mix(colors.background, colors.text_muted, 0.9);
    let spaces = " ".repeat(tab);
    let mut end = caret.min;
    for (k, piece) in text.split('\n').enumerate() {
        let piece = piece.replace('\t', &spaces);
        let galley = painter.layout_no_wrap(piece, italic.clone(), grey);
        let (x, y) = if k == 0 {
            (caret.max.x, caret.min.y)
        } else {
            (origin.x, caret.min.y + k as f32 * row)
        };
        if k > 0 {
            // The text under it is hidden while it is shown.
            painter.rect_filled(
                Rect::from_min_max(pos2(x - char_w * 0.5, y), pos2(visible_right, y + row)),
                0.0,
                colors.background,
            );
        }
        let pos = pos2(x, y + (row - galley.size().y) / 2.0);
        end = pos2(x + galley.size().x, y);
        painter.galley(pos, galley, grey);
    }
    let tip = painter.layout_no_wrap(
        options.suggestion_hint.to_owned(),
        FontId::proportional(options.font_size * 0.72),
        colors.text_muted,
    );
    let pill = Rect::from_min_size(
        pos2(end.x + char_w * 1.2, end.y + 3.0),
        vec2(tip.size().x + char_w * 1.2, row - 6.0),
    );
    painter.rect_filled(pill, 4.0, mix(colors.background, colors.accent, 0.16));
    painter.galley(pill.center() - tip.size() / 2.0, tip, colors.text_muted);
    pill
}

/// The carets of a frame.
pub(super) struct Carets {
    /// The main one, when it is in view.
    pub main: Option<Rect>,
    /// Its line.
    pub line: usize,
    pub others: Vec<Rect>,
    /// The editor has the keyboard.
    pub focused: bool,
    /// How many lines stay at the top, over the text.
    pub sticky: usize,
}

/// The caret: it glides to where it goes, and the view follows it.
pub(super) fn show(
    ui: &Ui,
    painter: &Painter,
    f: &Frame<'_>,
    doc: &mut Document,
    folds: &Rows,
    carets: Carets,
    output: &mut Output,
) {
    let Frame {
        options,
        colors,
        id,
        row,
        char_w,
        gutter,
        rect,
        viewport,
        origin,
        ..
    } = *f;
    let Carets {
        main: caret_rect,
        line: caret_line,
        others: other_carets,
        focused,
        sticky,
    } = carets;
    if let Some(caret) = caret_rect {
        if ui.clip_rect().intersects(caret) {
            output.caret = Some(caret);
        }
        let target = caret.min - origin;
        // It glides when it is moved, not when it moves on as one types:
        // a glide of one character is not seen, and costs frames at each
        // key. The text laid out again can still move it a frame or two
        // after the change: that is part of the typing too.
        let version = doc.buffer.version();
        let now = ui.input(|i| i.time);
        if doc.view.caret_version.0 != version {
            doc.view.caret_version = (version, now);
        }
        let typed = now - doc.view.caret_version.1 < TYPED_FOR;
        let at = if options.smooth_caret {
            let ctx = ui.ctx();
            let time = if typed { 0.0 } else { 0.075 };
            vec2(
                ctx.animate_value_with_time(id.with("caret-x"), target.x, time),
                ctx.animate_value_with_time(id.with("caret-y"), target.y, time),
            )
        } else {
            target
        };
        let shape = |r: Rect| caret_shape(r, options.cursor_style, char_w);
        let shown = shape(Rect::from_min_size(origin + at, caret.size()));
        // A block lets the character under it be read.
        let fill = match options.cursor_style {
            vyron_settings::CursorStyle::Block => colors.caret.gamma_multiply(0.55),
            _ => colors.caret,
        };
        let since = now - doc.view.last_activity;
        let on = !options.cursor_blink || since < 0.6 || (since * 1.6).fract() < 0.55;
        if focused && on {
            painter.rect_filled(shown, 1.0, fill);
            for other in &other_carets {
                painter.rect_filled(shape(*other), 1.0, fill);
            }
        } else if !focused {
            painter.rect_stroke(
                shown.shrink2(vec2(0.5, 0.0)),
                0.0,
                Stroke::new(1.0, colors.text_muted),
                egui::StrokeKind::Inside,
            );
        }
        if focused && options.cursor_blink {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        if doc.view.scroll_to_caret {
            // Not under the lines that stay at the top.
            // Lines kept in view around it, but not while the mouse
            // selects: the text would run away under the pointer.
            let lines = if ui.input(|i| i.pointer.any_down()) {
                1
            } else {
                surrounding_lines(options.cursor_surrounding_lines, viewport.height(), row)
            };
            let mut wanted = caret.expand2(vec2(char_w * 4.0 + gutter, row * lines as f32));
            wanted.min.y -= sticky as f32 * row;
            // Not past the text: at its end, the lines kept below do not
            // exist, and the text would be asked to scroll at each key.
            let wanted = wanted.intersect(rect);
            // As one types, the text follows at once, like the caret: an
            // animation at each key draws frames for a few pixels.
            if typed {
                ui.scroll_to_rect_animation(wanted, None, egui::style::ScrollAnimation::none());
            } else {
                ui.scroll_to_rect(wanted, None);
            }
            doc.view.scroll_to_caret = false;
        }
        if focused {
            ui.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: Default::default(),
                    rect,
                    cursor_rect: caret,
                    should_interrupt_composition: false,
                })
            });
        }
    } else if doc.view.scroll_to_caret {
        // Far from the view: the caret comes to its middle.
        let y = origin.y + folds.row_of(caret_line) as f32 * row;
        ui.scroll_to_rect(
            Rect::from_min_size(pos2(origin.x, y), vec2(1.0, row)),
            Some(egui::Align::Center),
        );
        doc.view.scroll_to_caret = false;
    }
}
