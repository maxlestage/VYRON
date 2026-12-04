//! The editor: VYRON's own text widget, drawn line by line.
//!
//! Only the visible lines are laid out and painted, so a file of a million
//! lines costs no more than one of fifty. The text lives in the rope of the
//! buffer; this widget turns input into buffer operations, and paints.

use crate::document::Document;
use crate::look::Palette;
use egui::text::CCursor;
use egui::{
    Align2, Event, EventFilter, FontId, Galley, Id, Key, Modifiers, Pos2, Rect, Role, ScrollArea,
    Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

/// How the editor looks and behaves, from the settings.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// The size of the text.
    pub font_size: f32,
    /// Show line numbers.
    pub line_numbers: bool,
    /// Highlight the line of the caret.
    pub highlight_current_line: bool,
    /// Make the caret blink.
    pub cursor_blink: bool,
}

/// What happened in the editor during a frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Output {
    /// The text changed.
    pub changed: bool,
    /// The editor has the keyboard.
    pub focused: bool,
}

/// One line, laid out: tabs are drawn as spaces up to the next tab stop.
struct Line {
    galley: Arc<Galley>,
    /// For each character of the line (and one past the end), its column on screen.
    columns: Vec<usize>,
}

impl Line {
    fn x_of(&self, column: usize) -> f32 {
        let shown = self.columns[column.min(self.columns.len() - 1)];
        self.galley.pos_from_cursor(CCursor::new(shown)).min.x
    }

    fn column_at(&self, x: f32) -> usize {
        let shown = self.galley.cursor_from_pos(vec2(x, 0.0)).index.0;
        // The character whose column on screen is the nearest at or before it.
        match self.columns.binary_search(&shown) {
            Ok(i) => i,
            Err(i) => {
                // Inside a tab: the nearest side.
                let before = i.saturating_sub(1);
                if i < self.columns.len()
                    && shown - self.columns[before] > (self.columns[i] - shown)
                {
                    i
                } else {
                    before
                }
            }
        }
    }
}

fn lay_out(ui: &Ui, text: &str, tab_size: usize, font: &FontId, color: egui::Color32) -> Line {
    let mut shown = String::with_capacity(text.len());
    let mut columns = Vec::with_capacity(text.len() + 1);
    let mut col = 0;
    for c in text.chars() {
        columns.push(col);
        if c == '\t' {
            let width = tab_size - col % tab_size.max(1);
            shown.extend(std::iter::repeat_n(' ', width));
            col += width;
        } else {
            shown.push(c);
            col += 1;
        }
    }
    columns.push(col);
    let galley = ui.painter().layout_no_wrap(shown, font.clone(), color);
    Line { galley, columns }
}

/// Shows a document in the editor.
pub fn show(
    ui: &mut Ui,
    doc: &mut Document,
    options: Options,
    colors: &Palette,
    label: &str,
) -> Output {
    let font = FontId::monospace(options.font_size);
    let (row, char_w) = ui.fonts_mut(|f| (f.row_height(&font), f.glyph_width(&font, '0')));
    let row = row.ceil();
    let lines = doc.buffer.rope().len_lines();
    let digits = lines.to_string().len().max(3);
    let gutter = if options.line_numbers {
        (digits as f32 + 3.0) * char_w
    } else {
        char_w * 1.5
    };
    let tab = doc.buffer.indent.tab_size.max(1);
    let id = Id::unique(("vyron-editor", doc.id));
    let mut output = Output::default();

    ui.painter()
        .rect_filled(ui.available_rect_before_wrap(), 0.0, colors.background);

    ScrollArea::both()
        .id_salt(("vyron-editor-scroll", doc.id))
        .auto_shrink(false)
        .show_viewport(ui, |ui, viewport| {
            let size = vec2(
                (gutter + doc.view.max_width + char_w * 8.0).max(viewport.width()),
                lines as f32 * row + (viewport.height() - row * 2.0).max(0.0),
            );
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let response = ui
                .interact(rect, id, Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Text);
            doc.view.page_height = viewport.height();
            let origin = pos2(rect.min.x + gutter, rect.min.y);

            // ── Pointer ───────────────────────────────────────────────
            let line_at =
                |y: f32| (((y - origin.y) / row).floor().max(0.0) as usize).min(lines - 1);
            let position_at = |ui: &Ui, doc: &Document, pos: Pos2| {
                let line = line_at(pos.y);
                let text = doc.buffer.rope().line(line);
                let laid = lay_out(ui, &text, tab, &font, colors.text);
                let column = laid.column_at(pos.x - origin.x);
                doc.buffer.rope().line_to_char(line) + column
            };
            let pressed = ui.input(|i| i.pointer.primary_pressed());
            let shift = ui.input(|i| i.modifiers.shift);
            if let Some(pos) = response.interact_pointer_pos() {
                if response.triple_clicked() {
                    doc.buffer.select_line(line_at(pos.y));
                } else if response.double_clicked() {
                    let at = position_at(ui, doc, pos);
                    doc.buffer.select_word_at(at);
                } else if pressed && response.is_pointer_button_down_on() {
                    let at = position_at(ui, doc, pos);
                    doc.buffer.set_caret(at, shift);
                    response.request_focus();
                } else if response.dragged() {
                    let at = position_at(ui, doc, pos);
                    doc.buffer.set_caret(at, true);
                    doc.view.scroll_to_caret = true;
                }
                doc.view.last_activity = ui.input(|i| i.time);
            }
            if response.clicked() {
                response.request_focus();
            }

            // ── Keyboard ──────────────────────────────────────────────
            let focused = response.has_focus();
            output.focused = focused;
            if focused {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        id,
                        EventFilter {
                            tab: true,
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: false,
                        },
                    )
                });
                let page = ((viewport.height() / row).floor() as usize)
                    .saturating_sub(1)
                    .max(1);
                let events = ui.input(|i| i.events.clone());
                let before = doc.buffer.version();
                let caret_before = doc.buffer.selection();
                for event in events {
                    handle(ui, doc, &event, page);
                }
                output.changed = doc.buffer.version() != before;
                if output.changed || doc.buffer.selection() != caret_before {
                    doc.view.scroll_to_caret = true;
                    doc.view.last_activity = ui.input(|i| i.time);
                }
            }

            // ── Painting ──────────────────────────────────────────────
            let painter = ui.painter_at(viewport.translate(rect.min.to_vec2()));
            let first = (viewport.min.y / row).floor().max(0.0) as usize;
            let last = ((viewport.max.y / row).ceil() as usize + 1).min(lines);
            let selection = doc.buffer.selection();
            let range = selection.range();
            let (caret_line, caret_col) = doc.buffer.caret_position();
            let visible_left = rect.min.x + viewport.min.x;
            let visible_right = rect.min.x + viewport.max.x;

            if options.highlight_current_line && (first..last).contains(&caret_line) {
                let y = origin.y + caret_line as f32 * row;
                painter.rect_filled(
                    Rect::from_min_max(pos2(visible_left, y), pos2(visible_right, y + row)),
                    0.0,
                    colors.line_highlight,
                );
            }

            let rope = doc.buffer.rope();
            let mut caret_rect = None;
            for line in first..last {
                let y = origin.y + line as f32 * row;
                let text = rope.line(line);
                let laid = lay_out(ui, &text, tab, &font, colors.text);
                doc.view.max_width = doc.view.max_width.max(laid.galley.size().x);

                // Selection.
                let start = rope.line_to_char(line);
                let len = laid.columns.len() - 1;
                let end = start + len;
                if !range.is_empty() && range.start <= end && range.end > start {
                    let a = range.start.max(start) - start;
                    let b = range.end.min(end) - start;
                    let mut x1 = origin.x + laid.x_of(b);
                    if range.end > end {
                        x1 += char_w * 0.6; // The line break is selected too.
                    }
                    painter.rect_filled(
                        Rect::from_min_max(pos2(origin.x + laid.x_of(a), y), pos2(x1, y + row)),
                        2.0,
                        colors.selection,
                    );
                }

                painter.galley(
                    pos2(origin.x, y + (row - laid.galley.size().y) / 2.0),
                    laid.galley.clone(),
                    colors.text,
                );

                if line == caret_line {
                    let x = origin.x + laid.x_of(caret_col);
                    caret_rect = Some(Rect::from_min_max(pos2(x - 1.0, y), pos2(x + 1.0, y + row)));
                }
            }

            // Gutter, over the text when it is scrolled to the side.
            let gutter_rect = Rect::from_min_max(
                pos2(visible_left, rect.min.y + viewport.min.y),
                pos2(
                    visible_left + gutter - char_w * 0.5,
                    rect.min.y + viewport.max.y,
                ),
            );
            painter.rect_filled(gutter_rect, 0.0, colors.background);
            if options.line_numbers {
                let gutter_font = FontId::monospace(options.font_size * 0.9);
                for line in first..last {
                    let y = origin.y + line as f32 * row + row / 2.0;
                    let color = if line == caret_line {
                        colors.gutter_active
                    } else {
                        colors.gutter
                    };
                    painter.text(
                        pos2(visible_left + gutter - char_w * 1.6, y),
                        Align2::RIGHT_CENTER,
                        (line + 1).to_string(),
                        gutter_font.clone(),
                        color,
                    );
                }
            }

            // Caret.
            if let Some(caret) = caret_rect {
                let now = ui.input(|i| i.time);
                let since = now - doc.view.last_activity;
                let on = !options.cursor_blink || since < 0.6 || (since * 1.6).fract() < 0.55;
                if focused && on {
                    painter.rect_filled(caret, 1.0, colors.caret);
                } else if !focused {
                    painter.rect_stroke(
                        caret.shrink2(vec2(0.5, 0.0)),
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
                    ui.scroll_to_rect(caret.expand2(vec2(char_w * 4.0 + gutter, row)), None);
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
                let y = origin.y + caret_line as f32 * row;
                ui.scroll_to_rect(Rect::from_min_size(pos2(origin.x, y), vec2(1.0, row)), None);
                doc.view.scroll_to_caret = false;
            }

            response.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, label));
        });
    output
}

/// One input event, while the editor has the keyboard.
fn handle(ui: &Ui, doc: &mut Document, event: &Event, page: usize) {
    let b = &mut doc.buffer;
    match event {
        Event::Text(text) => {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            if !text.is_empty() {
                b.insert(&text);
            }
        }
        Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => b.insert(text),
        Event::Paste(text) => {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            if !text.is_empty() {
                b.insert(&text);
            }
        }
        Event::Copy => {
            let text = b.copy();
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        Event::Cut => {
            let text = b.cut();
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => key_pressed(b, *key, *modifiers, page),
        _ => {}
    }
}

fn key_pressed(b: &mut vyron_editor::Buffer, key: Key, m: Modifiers, page: usize) {
    let extend = m.shift;
    // Words: Alt on macOS, Control elsewhere. Lines: Command on macOS.
    let word = if cfg!(target_os = "macos") {
        m.alt
    } else {
        m.ctrl
    };
    let mac_line = cfg!(target_os = "macos") && m.mac_cmd;
    match key {
        Key::ArrowLeft if mac_line => b.move_line_start(extend),
        Key::ArrowRight if mac_line => b.move_line_end(extend),
        Key::ArrowUp if mac_line => b.move_doc_start(extend),
        Key::ArrowDown if mac_line => b.move_doc_end(extend),
        Key::ArrowLeft => b.move_left(extend, word),
        Key::ArrowRight => b.move_right(extend, word),
        Key::ArrowUp => b.move_up(extend, 1),
        Key::ArrowDown => b.move_down(extend, 1),
        Key::PageUp => b.move_up(extend, page),
        Key::PageDown => b.move_down(extend, page),
        Key::Home if m.command => b.move_doc_start(extend),
        Key::End if m.command => b.move_doc_end(extend),
        Key::Home => b.move_line_start(extend),
        Key::End => b.move_line_end(extend),
        Key::Enter if !m.command => b.newline(),
        Key::Backspace if word => {
            if b.selection().is_empty() {
                b.move_left(true, true);
            }
            b.backspace();
        }
        Key::Delete if word => {
            if b.selection().is_empty() {
                b.move_right(true, true);
            }
            b.delete();
        }
        Key::Backspace => b.backspace(),
        Key::Delete => b.delete(),
        Key::Tab if m.shift => b.outdent(),
        Key::Tab if !m.ctrl && !m.command => b.indent(),
        Key::Escape => {
            let at = b.selection().head;
            b.set_caret(at, false);
        }
        _ => {}
    }
}
