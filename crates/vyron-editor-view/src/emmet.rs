//! Emmet in the editor: Tab after an abbreviation writes the HTML or the
//! CSS it stands for (see `vyron_core::emmet`). And the tags closed as
//! they are typed (see `vyron_core::tags`).

use std::path::Path;
use vyron_core::emmet::{self, Expansion, Flavor};
use vyron_core::language::Language;
use vyron_editor::TextVersion;

/// The kind of text Emmet writes in a document, if it writes any there.
pub fn flavor(language: Language, path: Option<&Path>) -> Option<Flavor> {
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
pub fn expansion(doc: &crate::document::Document) -> Option<(std::ops::Range<usize>, Expansion)> {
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
pub const LINKED_MOST: usize = 2 * 1024 * 1024;

/// The name of a tag and the name of its pair, in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    /// The version of the text they were found in.
    pub version: TextVersion,
    /// The length of the text then.
    pub total: usize,
    /// Where the name the caret is in starts.
    pub start: usize,
    /// The name, as it was.
    pub name: String,
    /// Where the name of the pair starts.
    pub partner: usize,
}

/// The tag the caret is in the name of: what is typed in it goes to the
/// name of its pair (`<div>` … `</div>`).
#[derive(Debug, Clone, Default)]
pub struct Linked {
    /// The version of the text and the caret it was looked for at.
    pub key: Option<(TextVersion, usize)>,
    /// The tag the caret is in the name of, and its pair.
    pub pair: Option<Pair>,
}

/// Looks for the tag the caret is in the name of, when the text or the
/// caret moved.
pub fn link(doc: &mut crate::document::Document) {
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

/// How much text before the caret is read to find the tag left open.
pub const TAGS_BACK: usize = 256 * 1024;

/// Whether the tags of a document close as they are typed, and whether
/// they are HTML ones (some never close).
pub fn tag_kind(language: Language, path: Option<&Path>) -> Option<bool> {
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
pub fn closing(doc: &crate::document::Document, typed: &str) -> Option<(String, usize)> {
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
