//! Emmet in the editor: Tab after an abbreviation writes the HTML or the
//! CSS it stands for (see `vyron_core::emmet`). And the tags closed as
//! they are typed (see `vyron_core::tags`).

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

/// How much text before the caret is read to find the tag left open.
const TAGS_BACK: usize = 256 * 1024;

/// Whether the tags of a document close as they are typed, and whether
/// they are HTML ones (some never close).
fn tag_kind(language: Language, path: Option<&Path>) -> Option<bool> {
    match language {
        Language::Xml => Some(false),
        _ => match flavor(language, path)? {
            Flavor::Html => Some(true),
            Flavor::Jsx => Some(false),
            Flavor::Css => None,
        },
    }
}

/// What typing `typed` writes at the caret instead: the text, and where
/// the caret goes in it. None: it is typed as usual.
pub(crate) fn closing(doc: &crate::document::Document, typed: &str) -> Option<(String, usize)> {
    let html = tag_kind(doc.language, doc.path.as_deref())?;
    let b = &doc.buffer;
    let s = b.selection();
    if b.caret_count() > 1 || s.anchor != s.head {
        return None;
    }
    let rope = b.rope();
    let caret = s.head;
    let before = rope.slice(caret.saturating_sub(TAGS_BACK), caret);
    match typed {
        ">" => {
            let name = vyron_core::tags::opening_at_end(&before, html)?;
            let close = format!("</{name}>");
            // Already closed right after the caret: only the `>`.
            let after = rope.slice(caret, (caret + close.len()).min(rope.len_chars()));
            if after == close {
                return None;
            }
            Some((format!(">{close}"), 1))
        }
        "/" if before.ends_with('<') => {
            let name = vyron_core::tags::unclosed(&before[..before.len() - 1], html)?;
            let text = format!("/{name}>");
            let len = text.chars().count();
            Some((text, len))
        }
        _ => None,
    }
}

/// Before the editor reads the keys: Tab after an abbreviation expands it,
/// `>` and `</` close the tags.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize, pane: usize) {
    let doc = &wb.docs[index];
    if ui.memory(|m| m.focused()) != Some(crate::editor::id(doc.id, pane)) {
        return;
    }
    if wb.settings.editor.close_tags {
        close_tags(wb, ui, index);
    }
    if !wb.settings.editor.emmet {
        return;
    }
    let doc = &wb.docs[index];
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

/// `>` and `</` typed: the tag is closed.
fn close_tags(wb: &mut Workbench, ui: &mut Ui, index: usize) {
    let typed = ui.input(|i| {
        let texts: Vec<&Event> = i
            .events
            .iter()
            .filter(|e| matches!(e, Event::Text(_) | Event::Paste(_)))
            .collect();
        match texts.as_slice() {
            [Event::Text(t)] if t == ">" || t == "/" => Some(t.clone()),
            _ => None,
        }
    });
    let Some(typed) = typed else {
        return;
    };
    let Some((text, caret)) = closing(&wb.docs[index], &typed) else {
        return;
    };
    ui.input_mut(|i| {
        i.events
            .retain(|e| !matches!(e, Event::Text(t) if *t == typed))
    });
    let doc = &mut wb.docs[index];
    let at = doc.buffer.selection().head;
    doc.buffer.replace_with_caret(at..at, &text, caret);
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
