//! The conflicts of a merge, in the editor: their two sides lit, and a bar
//! under the text to go from one to the next and keep the current side,
//! the incoming one, both, the base, or ask the assistant to merge them.

use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Frame, Margin, Rect, RichText, Stroke, Ui, vec2};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_git::conflict::{self, Conflict, Keep};

/// Looks for the conflicts of a document again if its text changed.
pub(crate) fn update(doc: &mut crate::document::Document) {
    doc.view.conflicts.update(&doc.buffer);
}

/// What the bar asks.
#[derive(Default)]
struct Asked {
    go: Option<usize>,
    keep: Option<Keep>,
    ai: bool,
}

impl Workbench {
    /// The conflicts of the active document, and the one of the caret.
    pub(crate) fn conflict_here(&self) -> Option<(Arc<Vec<Conflict>>, usize)> {
        let doc = self.docs.get(self.active?)?;
        let list = doc.view.conflicts.list.clone();
        let (line, _) = doc.buffer.caret_position();
        let i = conflict::at_or_after(&list, line)?;
        Some((list, i))
    }

    /// Moves the caret to a conflict.
    fn go_to_conflict(&mut self, c: &Conflict) {
        let Some(doc) = self.active.and_then(|i| self.docs.get_mut(i)) else {
            return;
        };
        let at = doc.buffer.position_at(c.start, 0);
        doc.buffer.set_caret(at, false);
        doc.view.scroll_to_caret = true;
        self.focus_editor = true;
    }

    /// Resolves the conflict of the caret.
    pub(crate) fn keep_in_conflict(&mut self, keep: Keep) {
        let Some((list, i)) = self.conflict_here() else {
            return;
        };
        let c = &list[i];
        let Some(doc) = self.active.and_then(|i| self.docs.get_mut(i)) else {
            return;
        };
        let text = doc.buffer.text();
        let with = conflict::resolution(&text, c, keep);
        let rope = doc.buffer.rope();
        let from = rope.line_to_char(c.start);
        let to = if c.end + 1 < rope.len_lines() {
            rope.line_to_char(c.end + 1)
        } else {
            rope.len_chars()
        };
        doc.buffer.replace_with_caret(from..to, &with, from);
        doc.view.scroll_to_caret = true;
        update(doc);
        // On to the next one.
        if let Some((list, i)) = self.conflict_here() {
            let next = list[i].clone();
            self.go_to_conflict(&next);
        }
        self.focus_editor = true;
    }

    /// Asks the assistant to merge the two sides of the conflict of the
    /// caret; its change is shown to accept.
    pub(crate) fn merge_conflict_with_ai(&mut self) {
        let t = self.strings();
        let Some((list, i)) = self.conflict_here() else {
            return;
        };
        let c = &list[i];
        let Some(doc) = self.active.and_then(|i| self.docs.get_mut(i)) else {
            return;
        };
        let rope = doc.buffer.rope();
        let from = rope.line_to_char(c.start);
        let to = if c.end + 1 < rope.len_lines() {
            rope.line_to_char(c.end + 1)
        } else {
            rope.len_chars()
        };
        doc.buffer.select(from, to);
        let instruction = fill(t.mc_ai_instruction, &[&c.current, &c.incoming]);
        self.edit_with_instruction(instruction);
    }
}

/// The bar of the conflicts, at the bottom of the editor.
pub(crate) fn bar(
    wb: &mut Workbench,
    ui: &mut Ui,
    editor: Rect,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some((list, i)) = wb.conflict_here() else {
        return;
    };
    let c = &list[i];
    let width = 760.0_f32.min(editor.width() - 24.0);
    if width < 260.0 {
        return;
    }
    let mut asked = Asked::default();
    // The buttons take several rows in a narrow window: the bar stands on the
    // height it had in the last image, so that no row falls out of the editor.
    let known = egui::Id::unique("conflict-bar-height");
    let height = ui.data(|d| d.get_temp::<f32>(known)).unwrap_or(40.0);
    let top = editor.left_bottom() + vec2((editor.width() - width) / 2.0, -height - 14.0);
    let area = Rect::from_min_size(top, vec2(width, height));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    let drawn = Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0, mix(colors.border, colors.warning, 0.55)))
        .corner_radius(10)
        .shadow(child.visuals().popup_shadow)
        .inner_margin(Margin::symmetric(8, 5))
        .show(&mut child, |ui| {
            ui.set_width(width - 18.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                ui.label(
                    RichText::new(icons::WARNING)
                        .font(crate::look::icon(14.0))
                        .color(colors.warning),
                );
                ui.label(
                    RichText::new(fill(t.mc_count, &[&(i + 1), &list.len()]))
                        .size(12.0)
                        .color(colors.text),
                )
                .on_hover_text(t.mc_help);
                if list.len() > 1 {
                    if ui.small_button("‹").on_hover_text(t.mc_previous).clicked() {
                        asked.go = Some((i + list.len() - 1) % list.len());
                    }
                    if ui.small_button("›").on_hover_text(t.mc_next).clicked() {
                        asked.go = Some((i + 1) % list.len());
                    }
                }
                ui.separator();
                let side = |name: &str, fallback: &str| {
                    if name.is_empty() {
                        fallback.to_owned()
                    } else {
                        name.chars().take(24).collect()
                    }
                };
                let current = fill(t.mc_current, &[&side(&c.current, "HEAD")]);
                if ui
                    .button(RichText::new(current).size(12.0).color(colors.success))
                    .on_hover_text(t.mc_current_hint)
                    .clicked()
                {
                    asked.keep = Some(Keep::Current);
                }
                let incoming = fill(t.mc_incoming, &[&side(&c.incoming, "?")]);
                if ui
                    .button(RichText::new(incoming).size(12.0).color(colors.info))
                    .on_hover_text(t.mc_incoming_hint)
                    .clicked()
                {
                    asked.keep = Some(Keep::Incoming);
                }
                if ui
                    .button(RichText::new(t.mc_both).size(12.0))
                    .on_hover_text(t.mc_both_hint)
                    .clicked()
                {
                    asked.keep = Some(Keep::Both);
                }
                if c.base.is_some()
                    && ui
                        .button(RichText::new(t.mc_base).size(12.0).color(colors.warning))
                        .on_hover_text(t.mc_base_hint)
                        .clicked()
                {
                    asked.keep = Some(Keep::Base);
                }
                let ai = RichText::new(format!("{}  {}", icons::SPARKLE, t.mc_ai))
                    .size(12.0)
                    .color(colors.accent);
                if ui.button(ai).on_hover_text(t.mc_ai_hint).clicked() {
                    asked.ai = true;
                }
            });
        })
        .response
        .rect
        .height();
    if (drawn - height).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(known, drawn));
        ui.ctx().request_repaint();
    }
    if let Some(go) = asked.go {
        let target = list[go].clone();
        wb.go_to_conflict(&target);
    }
    if let Some(keep) = asked.keep {
        wb.keep_in_conflict(keep);
    }
    if asked.ai {
        wb.merge_conflict_with_ai();
    }
}
