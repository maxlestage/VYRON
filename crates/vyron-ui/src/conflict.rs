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

/// Past this length, a text is not looked through at each change.
const MOST: usize = 24 * 1024 * 1024;

/// The conflicts of a document, and the version of its text they are of.
#[derive(Debug, Clone, Default)]
pub struct Conflicts {
    version: Option<u64>,
    /// The conflicts, in order.
    pub list: Arc<Vec<Conflict>>,
}

/// Whether a text holds `<<<<<<<`, read piece by piece.
fn has_marker<'a>(chunks: impl Iterator<Item = &'a str>) -> bool {
    let mut tail = String::new();
    for chunk in chunks {
        let mut head = chunk.len().min(8);
        while !chunk.is_char_boundary(head) {
            head -= 1;
        }
        tail.push_str(&chunk[..head]);
        if tail.contains("<<<<<<<") || chunk.contains("<<<<<<<") {
            return true;
        }
        let keep = chunk.len().saturating_sub(7);
        let mut from = keep;
        while !chunk.is_char_boundary(from) {
            from += 1;
        }
        tail = chunk[from..].to_owned();
    }
    false
}

/// Looks for the conflicts again if the text changed.
pub(crate) fn update(doc: &mut crate::document::Document) {
    let version = doc.buffer.version();
    let c = &mut doc.view.conflicts;
    if c.version == Some(version) {
        return;
    }
    c.version = Some(version);
    let rope = doc.buffer.rope();
    let list = if rope.len_bytes() <= MOST && has_marker(rope.chunks()) {
        conflict::find(&rope.to_string())
    } else {
        Vec::new()
    };
    if list != *c.list {
        c.list = Arc::new(list);
    }
}

/// The color of a line of a conflict, if it is in one.
pub(crate) fn tint(list: &[Conflict], line: usize, colors: &Palette) -> Option<egui::Color32> {
    let c = list.iter().find(|c| (c.start..=c.end).contains(&line))?;
    let marker = line == c.start || line == c.middle || line == c.end || Some(line) == c.base;
    Some(if marker {
        mix(colors.background, colors.text_muted, 0.22)
    } else if line > c.middle {
        colors.info.gamma_multiply(0.16)
    } else if c.base.is_some_and(|b| line > b) {
        colors.warning.gamma_multiply(0.12)
    } else {
        colors.success.gamma_multiply(0.14)
    })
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
    let height = 40.0;
    let top = editor.left_bottom() + vec2((editor.width() - width) / 2.0, -height - 14.0);
    let area = Rect::from_min_size(top, vec2(width, height));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    Frame::new()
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
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_is_seen_even_across_two_pieces() {
        assert!(has_marker(["a\n<<<<<<< HEAD\n"].into_iter()));
        assert!(has_marker(["a\n<<<", "<<<< HEAD\n"].into_iter()));
        assert!(has_marker(["é<<<<<<", "< HEAD"].into_iter()));
        assert!(!has_marker(["a <<< b", " <<<< c"].into_iter()));
    }
}
