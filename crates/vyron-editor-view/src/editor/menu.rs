//! The menu of a right click: the words for one spelled wrong, then the
//! commands.

use super::{MENU, Options, Output};
use crate::document::Document;

/// Shows the menu, and puts right the word chosen in it.
pub(super) fn show(
    response: &egui::Response,
    doc: &mut Document,
    options: &Options,
    output: &mut Output,
) {
    let mut spell_fix: Option<(std::ops::Range<usize>, String)> = None;
    if let Some(t) = options.strings {
        let spell_menu = doc.view.spell_menu.clone();
        response.context_menu(|ui| {
            if let Some(m) = &spell_menu {
                if m.suggestions.is_empty() {
                    ui.label(egui::RichText::new(t.sp_no_suggestion).weak());
                }
                for s in m.suggestions.iter().take(6) {
                    if ui.button(egui::RichText::new(s).strong()).clicked() {
                        spell_fix = Some((m.range.clone(), s.clone()));
                        ui.close();
                    }
                }
                if ui
                    .button(vyron_core::i18n::fill(t.sp_add, &[&m.word]))
                    .clicked()
                {
                    output.spell_add = Some(m.word.clone());
                    ui.close();
                }
                ui.separator();
            }
            for (i, c) in MENU.iter().enumerate() {
                if i == 2 || *c == vyron_core::CommandId::CopyWithColors {
                    ui.separator();
                }
                if ui.button(t.command(*c)).clicked() {
                    output.command = Some(*c);
                    ui.close();
                }
            }
        });
    }
    if let Some((range, with)) = spell_fix {
        // Only if the word is still there.
        let rope = doc.buffer.rope();
        let still = doc.view.spell_menu.as_ref().is_some_and(|m| {
            range.end <= rope.len_chars() && rope.slice(range.start, range.end) == m.word
        });
        if still {
            doc.buffer.apply_edits(&[(range, with)]);
            output.changed = true;
        }
        doc.view.spell_menu = None;
    }
}
