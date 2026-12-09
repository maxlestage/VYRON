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

/// Past this length, the tags of a text are not paired as the caret moves.
const LINKED_MOST: usize = 2 * 1024 * 1024;

/// The name of a tag and the name of its pair, in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pair {
    /// The version of the text they were found in.
    version: u64,
    /// The length of the text then.
    total: usize,
    /// Where the name the caret is in starts.
    start: usize,
    /// The name, as it was.
    name: String,
    /// Where the name of the pair starts.
    partner: usize,
}

/// The tag the caret is in the name of: what is typed in it goes to the
/// name of its pair (`<div>` … `</div>`).
#[derive(Debug, Clone, Default)]
pub struct Linked {
    /// The version of the text and the caret it was looked for at.
    key: Option<(u64, usize)>,
    pair: Option<Pair>,
}

/// Looks for the tag the caret is in the name of, when the text or the
/// caret moved.
fn link(doc: &mut crate::document::Document) {
    let b = &doc.buffer;
    let s = b.selection();
    let key = (b.version(), s.head);
    if doc.view.linked.key == Some(key) {
        return;
    }
    doc.view.linked.key = Some(key);
    doc.view.linked.pair = None;
    let Some(html) = tag_kind(doc.language, doc.path.as_deref()) else {
        return;
    };
    let rope = b.rope();
    if b.caret_count() > 1 || s.anchor != s.head || rope.len_bytes() > LINKED_MOST {
        return;
    }
    // Only next to a tag: `<` a few characters before the caret.
    let near = rope.slice(s.head.saturating_sub(64), s.head);
    if !near.contains('<') {
        return;
    }
    let text = rope.slice(0, rope.len_chars());
    let byte = text
        .char_indices()
        .nth(s.head)
        .map_or(text.len(), |(i, _)| i);
    let Some((name, other)) = vyron_core::tags::partner(&text, byte, html) else {
        return;
    };
    let chars = |b: usize| text[..b].chars().count();
    doc.view.linked.pair = Some(Pair {
        version: key.0,
        total: rope.len_chars(),
        start: chars(name.start),
        name: text[name].to_owned(),
        partner: chars(other.start),
    });
}

/// After the editor: a name changed changes the name of its pair, as one
/// step of the history with what was typed.
pub(crate) fn after_editor(wb: &mut Workbench, index: usize) {
    if !wb.settings.editor.close_tags {
        return;
    }
    let doc = &mut wb.docs[index];
    let Some(pair) = doc.view.linked.pair.clone() else {
        return;
    };
    let b = &doc.buffer;
    if b.version() == pair.version {
        return;
    }
    doc.view.linked = Linked::default();
    let rope = b.rope();
    let old = pair.name.chars().count();
    let delta = rope.len_chars() as isize - pair.total as isize;
    let Ok(len) = usize::try_from(old as isize + delta) else {
        return;
    };
    let caret = b.selection().head;
    if b.caret_count() > 1 || caret < pair.start || caret > pair.start + len {
        return;
    }
    let name = rope.slice(pair.start, pair.start + len);
    if !name.chars().all(vyron_core::tags::name_char) || name == pair.name {
        return;
    }
    let partner = if pair.partner > pair.start {
        (pair.partner as isize + delta) as usize
    } else {
        pair.partner
    };
    if rope.slice(partner, partner + old) != pair.name {
        return;
    }
    doc.buffer.amend(partner..partner + old, &name);
    // Still linked, even with no name left, to type a new one.
    let (start, partner) = if partner > pair.start {
        (pair.start, partner)
    } else {
        (
            (pair.start as isize + len as isize - old as isize) as usize,
            partner,
        )
    };
    let b = &doc.buffer;
    doc.view.linked = Linked {
        key: Some((b.version(), b.selection().head)),
        pair: Some(Pair {
            version: b.version(),
            total: b.rope().len_chars(),
            start,
            name,
            partner,
        }),
    };
}

/// How much text before the caret is read to find the tag left open.
const TAGS_BACK: usize = 256 * 1024;

/// Whether the tags of a document close as they are typed, and whether
/// they are HTML ones (some never close).
pub(crate) fn tag_kind(language: Language, path: Option<&Path>) -> Option<bool> {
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
        link(&mut wb.docs[index]);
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
