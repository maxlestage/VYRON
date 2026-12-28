//! The mouse: a click in the margin, on a square of a colour or on a line
//! that stays at the top; the text selected, carried or dropped; and what is
//! under the pointer.

use super::layout::Layout;
use super::{Frame, Output};
use crate::document::{Document, Drag};
use crate::fold;
use crate::wrap::Rows;
use egui::{Pos2, Rect, Response, Ui, pos2, vec2};

/// Where things are under the pointer.
pub(super) struct Mouse<'a> {
    pub f: &'a Frame<'a>,
    pub layout: &'a Layout<'a>,
    pub folds: &'a Rows,
    pub response: &'a Response,
    /// The lines that stay at the top, over the text.
    pub sticky: &'a [usize],
    /// The rows of the text.
    pub rows: usize,
}

/// What the rest of the frame needs to know.
pub(super) struct Done {
    /// The line of the fold clicked.
    pub fold: Option<usize>,
    /// A file is held over the text, to be written there.
    pub file_held: bool,
}

/// A right click on a word spelled wrong: its suggestions come first in the
/// menu.
pub(super) fn spelling(
    ui: &Ui,
    doc: &mut Document,
    f: &Frame<'_>,
    layout: &Layout<'_>,
    folds: &Rows,
    response: &Response,
    rows: usize,
) {
    if !response.secondary_clicked() {
        return;
    }
    doc.view.spell_menu = None;
    if f.options.spell
        && let Some(pos) = response.interact_pointer_pos()
    {
        let r = f.row_at(pos.y, rows);
        let line = folds.line_of(r);
        let text = doc.buffer.rope().line(line);
        let spans = layout.spans_of(doc, line, &text);
        let laid = layout.lay(ui, line, &text, &[]);
        let column = laid.column_at(r - folds.row_of(line), pos.x - f.origin.x);
        let start = doc.buffer.rope().line_to_char(line);
        doc.view.spell_menu = crate::spell::menu_at(&text, &spans, doc.language, column, start);
    }
}

/// Whether the pointer is over the column of the breakpoints.
pub(super) fn on_points(f: &Frame<'_>, response: &Response) -> bool {
    let pos = response.interact_pointer_pos().or(response.hover_pos());
    pos.is_some_and(|pos| f.is_on_points(pos.x))
}

impl Mouse<'_> {
    fn row_at(&self, y: f32) -> usize {
        self.f.row_at(y, self.rows)
    }

    fn line_at(&self, y: f32) -> usize {
        self.folds.line_of(self.row_at(y))
    }

    /// Over the lines that stay at the top.
    fn in_sticky(&self, pos: Pos2) -> bool {
        pos.y < self.top() + self.sticky.len() as f32 * self.f.row
    }

    /// The top of what is in view.
    fn top(&self) -> f32 {
        self.f.rect.min.y + self.f.viewport.min.y
    }

    /// The character under the pointer.
    fn position_at(&self, ui: &Ui, doc: &Document, pos: Pos2) -> usize {
        let line = self.line_at(pos.y);
        let rope = doc.buffer.rope();
        let laid = match self.layout.lay_long(ui, rope, line, &[]) {
            Some((laid, _, _)) => laid,
            None => self.layout.lay(ui, line, &rope.line(line), &[]),
        };
        let k = self.row_at(pos.y).saturating_sub(self.folds.row_of(line));
        let column = laid.column_at(k, pos.x - self.f.origin.x);
        rope.line_to_char(line) + column
    }

    /// The column under the pointer, even past the end of the line.
    fn column_at(&self, pos: Pos2) -> usize {
        ((pos.x - self.f.origin.x) / self.f.char_w).round().max(0.0) as usize
    }

    /// Where the button was pressed in this frame.
    fn pressed(&self, ui: &Ui) -> Option<Pos2> {
        self.response
            .interact_pointer_pos()
            .filter(|_| ui.input(|i| i.pointer.primary_pressed()))
    }

    /// Does what the mouse asks, each click for one thing only: what is over
    /// the text first.
    pub(super) fn show(&self, ui: &Ui, doc: &mut Document, output: &mut Output) -> Done {
        let mut fold = None;
        let taken = self.git_marks(ui, doc)
            || self.breakpoints(ui, doc)
            || {
                fold = self.fold(ui, doc);
                fold.is_some()
            }
            || self.swatch(ui, doc)
            || self.sticky(ui, doc);
        if !taken {
            self.text(ui, doc, output);
        }
        self.carried(ui, doc, output);
        let file_held = self.file(ui, doc, output);
        if self.response.clicked() {
            self.response.request_focus();
        }
        self.hover(ui, doc, output);
        Done { fold, file_held }
    }

    /// The marks of Git, at the left of the margin: a click opens the card
    /// of the block.
    fn git_marks(&self, ui: &Ui, doc: &mut Document) -> bool {
        let Frame {
            options,
            id,
            row,
            origin,
            visible_left: marks_x,
            ..
        } = *self.f;
        let (response, folds) = (self.response, self.folds);
        let hunks = doc.git.hunks.clone();
        let hunk_at = |pos: Pos2| -> Option<usize> {
            if pos.x > marks_x + 11.0 || hunks.is_empty() {
                return None;
            }
            let line = self.line_at(pos.y);
            let y_in = (pos.y - origin.y) / row - self.row_at(pos.y) as f32;
            hunks.iter().position(|h| {
                h.new.contains(&line)
                    || h.new.is_empty()
                        && (h.new.start == line && y_in < 0.35
                            || h.new.start == line + 1 && y_in > 0.65)
            })
        };
        if let Some(pos) = response.hover_pos()
            && hunk_at(pos).is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if !ui.input(|i| i.pointer.any_down()) && doc.git.open.is_none() {
                egui::Tooltip::always_open(
                    ui.ctx().clone(),
                    ui.layer_id(),
                    id.with("marks-tip"),
                    egui::PopupAnchor::Pointer,
                )
                .show(|ui| ui.label(options.gutter_help));
            }
        }
        let Some(i) = self.pressed(ui).and_then(hunk_at) else {
            return false;
        };
        doc.git.open = if doc.git.open == Some(i) {
            None
        } else {
            Some(i)
        };
        let h = &hunks[i];
        let end = h.new.end.max(h.new.start + 1) - 1;
        let bottom = origin.y + (folds.row_of(end) + folds.count(end)) as f32 * row;
        let screen = ui.clip_rect();
        doc.git.card_at = pos2(marks_x + 14.0, bottom.min(screen.max.y - 40.0) + 4.0);
        true
    }

    /// The column of the breakpoints: a click puts one or takes it away, a
    /// right click asks when it stops.
    fn breakpoints(&self, ui: &Ui, doc: &mut Document) -> bool {
        if on_points(self.f, self.response) && self.response.secondary_clicked() {
            if let Some(pos) = self.response.interact_pointer_pos() {
                doc.breakpoints.asked = Some((self.line_at(pos.y), pos));
            }
            return true;
        }
        let Some(pos) = self.pressed(ui).filter(|pos| self.f.is_on_points(pos.x)) else {
            return false;
        };
        doc.breakpoints.toggle(self.line_at(pos.y));
        ui.ctx().request_repaint();
        true
    }

    /// The column of the folds: a click folds or opens the block of the
    /// line given.
    fn fold(&self, ui: &Ui, doc: &Document) -> Option<usize> {
        let Frame {
            char_w,
            gutter,
            fold_w,
            tab,
            visible_left,
            ..
        } = *self.f;
        let fold_x = visible_left + gutter - char_w * 0.5 - fold_w;
        let pos = self
            .pressed(ui)
            .filter(|pos| pos.x >= fold_x && pos.x < fold_x + fold_w)?;
        let line = self.line_at(pos.y);
        (self.folds.folded_at(line).is_some() || fold::foldable(doc.buffer.rope(), line, tab))
            .then_some(line)
    }

    /// A square of a colour: its picker opens.
    fn swatch(&self, ui: &Ui, doc: &mut Document) -> bool {
        let Frame {
            options,
            row,
            char_w,
            origin,
            ..
        } = *self.f;
        if !options.color_swatches {
            return false;
        }
        let Some(pos) = self
            .pressed(ui)
            .filter(|pos| !self.in_sticky(*pos) && pos.x >= origin.x)
        else {
            return false;
        };
        let line = self.line_at(pos.y);
        let text = doc.buffer.rope().line(line);
        let found = self.layout.swatches(&text);
        if found.is_empty() {
            return false;
        }
        let laid = self.layout.lay(ui, line, &text, &[]);
        let top = origin.y + self.folds.row_of(line) as f32 * row;
        let size = vec2(char_w * 2.0 * crate::swatch::SCALE + 2.0, row);
        let hit = found.iter().find(|f| {
            let p = laid.pos(f.column);
            Rect::from_min_size(pos2(origin.x + p.x - 1.0, top + p.y), size).contains(pos)
        });
        let Some(f) = hit else {
            return false;
        };
        let now = ui.input(|i| i.time);
        let start = doc.buffer.rope().line_to_char(line);
        doc.view.color_pick = Some(crate::swatch::Pick::new(
            f,
            start,
            doc.buffer.version(),
            pos + vec2(6.0, row * 0.8),
            now,
        ));
        true
    }

    /// A click on a line that stays at the top goes there.
    fn sticky(&self, ui: &Ui, doc: &mut Document) -> bool {
        let row = self.f.row;
        let (Some(pos), Some(last)) = (
            self.pressed(ui).filter(|pos| self.in_sticky(*pos)),
            self.sticky.len().checked_sub(1),
        ) else {
            return false;
        };
        let k = (((pos.y - self.top()) / row).floor().max(0.0) as usize).min(last);
        let line = self.sticky[k];
        let text = doc.buffer.rope().line(line);
        let column = text.chars().take_while(|c| c.is_whitespace()).count();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
        // The line where it was, under the lines around it.
        doc.view.scroll_to = Some((self.folds.row_of(line) as f32 - k as f32) * row);
        self.response.request_focus();
        ui.ctx().request_repaint();
        true
    }

    /// The text: a click puts the caret, a drag selects.
    fn text(&self, ui: &Ui, doc: &mut Document, output: &mut Output) {
        let response = self.response;
        let pressed = ui.input(|i| i.pointer.primary_pressed());
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        if let Some(pos) = response.interact_pointer_pos() {
            if response.triple_clicked() && !alt {
                doc.buffer.select_line(self.line_at(pos.y));
            } else if response.double_clicked() && !alt {
                let at = self.position_at(ui, doc, pos);
                doc.buffer.select_word_at(at);
            } else if pressed && (response.is_pointer_button_down_on() || response.clicked()) {
                // (A quick tap can press and release within one frame.)
                let at = self.position_at(ui, doc, pos);
                if alt && shift {
                    // A column: one selection on each line.
                    let from = (self.line_at(pos.y), self.column_at(pos));
                    doc.view.drag = Drag::Column(from.0, from.1);
                    doc.buffer.select_columns(from, from);
                } else if alt {
                    doc.view.drag = Drag::Caret;
                    doc.buffer.toggle_caret(at);
                } else {
                    let selected = doc.buffer.selection().range();
                    let command = ui.input(|i| i.modifiers.command);
                    if !shift
                        && !command
                        && doc.buffer.caret_count() == 1
                        && selected.start < at
                        && at < selected.end
                    {
                        // In the selection: it may be carried elsewhere.
                        doc.view.drag = Drag::Move(selected.start, selected.end);
                    } else {
                        doc.view.drag = Drag::Text;
                        doc.buffer.set_caret(at, shift);
                        if command && !shift {
                            output.go_to = Some(at);
                        }
                    }
                }
                response.request_focus();
            } else if response.dragged() {
                match doc.view.drag {
                    Drag::Text => {
                        let at = self.position_at(ui, doc, pos);
                        doc.buffer.set_caret(at, true);
                    }
                    Drag::Column(line, column) => {
                        doc.buffer.select_columns(
                            (line, column),
                            (self.line_at(pos.y), self.column_at(pos)),
                        );
                    }
                    Drag::Caret => {}
                    Drag::Move(..) => {
                        doc.view.drop_at = Some(self.position_at(ui, doc, pos));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                }
                doc.view.scroll_to_caret = !matches!(doc.view.drag, Drag::Move(..));
            }
            doc.view.last_activity = ui.input(|i| i.time);
        }
    }

    /// The selection carried elsewhere in the text, let go or not.
    fn carried(&self, ui: &Ui, doc: &mut Document, output: &mut Output) {
        let response = self.response;
        if let Drag::Move(from, to) = doc.view.drag {
            if response.drag_stopped() {
                // Let go: the text goes there; Ctrl (Option) copies it.
                let copy = ui.input(|i| {
                    if cfg!(target_os = "macos") {
                        i.modifiers.alt
                    } else {
                        i.modifiers.ctrl
                    }
                });
                if let Some(at) = doc.view.drop_at.take()
                    && doc.buffer.move_text(from..to, at, copy)
                {
                    output.changed = true;
                }
                doc.view.drag = Drag::Text;
            } else if response.clicked() {
                // A click in the selection, without a drag: the caret.
                if let Some(pos) = response.interact_pointer_pos() {
                    let at = self.position_at(ui, doc, pos);
                    doc.buffer.set_caret(at, false);
                }
                doc.view.drop_at = None;
                doc.view.drag = Drag::Text;
            }
        }
    }

    /// A file of the explorer held over the text with Shift: a line shows
    /// where it would go; let go, it is written there as the language wants
    /// it (`<img>`, `![…](…)`, `import`…), its path alone with Alt too.
    /// Without Shift, it opens (see the view). Gives whether one is held.
    fn file(&self, ui: &Ui, doc: &mut Document, output: &mut Output) -> bool {
        let response = self.response;
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        let file_held = shift
            && response
                .dnd_hover_payload::<crate::files::Dragged>()
                .is_some();
        if file_held && let Some(pos) = ui.ctx().pointer_latest_pos() {
            doc.view.drop_at = Some(self.position_at(ui, doc, pos));
        }
        if shift
            && let Some(dropped) = response.dnd_release_payload::<crate::files::Dragged>()
            && let Some(pos) = ui.ctx().pointer_latest_pos()
        {
            let at = self.position_at(ui, doc, pos);
            let from = doc
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default();
            let text = if alt {
                vyron_core::paths::relative(&from, &dropped.0)
            } else {
                vyron_core::paths::dropped(doc.language, &from, &dropped.0)
            };
            let n = text.chars().count();
            doc.buffer.replace_with_caret(at..at, &text, n);
            doc.view.drop_at = None;
            output.changed = true;
            response.request_focus();
        } else if !file_held && !matches!(doc.view.drag, Drag::Move(..)) {
            doc.view.drop_at = None;
        }
        file_held
    }

    /// What is under the pointer.
    fn hover(&self, ui: &Ui, doc: &Document, output: &mut Output) {
        let Frame {
            row,
            char_w,
            origin,
            ..
        } = *self.f;
        if let Some(pos) = self.response.hover_pos()
            && pos.x >= origin.x
            && pos.y < origin.y + self.rows as f32 * row
            && !self.in_sticky(pos)
        {
            let at = self.position_at(ui, doc, pos);
            let line = self.line_at(pos.y);
            // Past the end of the line, nothing is under the pointer.
            let end = doc.buffer.rope().line_to_char(line) + doc.buffer.rope().line_len(line);
            if at < end || at == end && pos.x < origin.x + char_w {
                output.hover = Some((at, pos));
            }
            if ui.input(|i| i.modifiers.command) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                output.link_hover = Some(at);
            }
        }
    }
}
