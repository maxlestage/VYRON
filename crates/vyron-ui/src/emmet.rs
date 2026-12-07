//! Emmet in the editor: Tab after an abbreviation writes the HTML or the
//! CSS it stands for (see `vyron_core::emmet`).

use crate::workbench::Workbench;
use egui::{Event, Key, Modifiers, Ui};
use std::path::Path;
use vyron_core::emmet::{self, Expansion, Flavor};
use vyron_core::language::Language;

/// The kind of text Emmet writes in a document, if it writes any there.
pub(crate) fn flavor(language: Language, path: Option<&Path>) -> Option<Flavor> {
    let extension = path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match language {
        Language::Html | Language::Php | Language::Vue | Language::Svelte | Language::Astro => {
            Some(Flavor::Html)
        }
        Language::Css => Some(Flavor::Css),
        Language::JavaScript | Language::TypeScript
            if matches!(extension.as_deref(), Some("jsx" | "tsx")) =>
        {
            Some(Flavor::Jsx)
        }
        _ => None,
    }
}

/// What Tab writes at the caret of a document: the range of the
/// abbreviation and its expansion. None: Tab indents as usual.
pub(crate) fn expansion(
    doc: &crate::document::Document,
) -> Option<(std::ops::Range<usize>, Expansion)> {
    let flavor = flavor(doc.language, doc.path.as_deref())?;
    let b = &doc.buffer;
    let s = b.selection();
    if b.caret_count() > 1 || s.anchor != s.head {
        return None;
    }
    let rope = b.rope();
    let caret = s.head;
    let line = rope.char_to_line(caret);
    let start = rope.line_to_char(line);
    let before = rope.slice(start, caret);
    // In the middle of a word, Tab is not for Emmet.
    if rope
        .char_at(caret)
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    let abbreviation = emmet::abbreviation_before(&before, flavor)?;
    let expansion = match flavor {
        Flavor::Css => emmet::css(abbreviation)?,
        _ => {
            let indent: String = before
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            emmet::html(abbreviation, flavor, &b.indent_unit(), &indent)?
        }
    };
    let from = caret - abbreviation.chars().count();
    Some((from..caret, expansion))
}

/// Before the editor reads the keys: Tab after an abbreviation expands it.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize, pane: usize) {
    if !wb.settings.editor.emmet {
        return;
    }
    let doc = &wb.docs[index];
    if ui.memory(|m| m.focused()) != Some(crate::editor::id(doc.id, pane)) {
        return;
    }
    let tab = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE
            )
        })
    });
    if !tab {
        return;
    }
    let Some((range, e)) = expansion(doc) else {
        return;
    };
    let mut taken = false;
    ui.input_mut(|i| {
        i.events.retain(|ev| match ev {
            Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if *modifiers == Modifiers::NONE && !taken => {
                taken = true;
                false
            }
            _ => true,
        });
    });
    let doc = &mut wb.docs[index];
    doc.buffer.replace_with_caret(range, &e.text, e.caret);
    doc.view.scroll_to_caret = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emmet_writes_in_markup_and_style_files_only() {
        let p = |s: &str| Some(Path::new(s).to_path_buf());
        assert_eq!(
            flavor(Language::Html, p("a.html").as_deref()),
            Some(Flavor::Html)
        );
        assert_eq!(
            flavor(Language::Vue, p("a.vue").as_deref()),
            Some(Flavor::Html)
        );
        assert_eq!(
            flavor(Language::Css, p("a.scss").as_deref()),
            Some(Flavor::Css)
        );
        assert_eq!(
            flavor(Language::TypeScript, p("a.tsx").as_deref()),
            Some(Flavor::Jsx)
        );
        assert_eq!(flavor(Language::TypeScript, p("a.ts").as_deref()), None);
        assert_eq!(flavor(Language::Rust, p("a.rs").as_deref()), None);
    }
}
