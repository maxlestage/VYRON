//! Copy with Colors: the code copied as HTML, in the colors of the theme,
//! so that it keeps them pasted in a document, a slide or a mail; with the
//! plain text beside it for the places that take only text.

use crate::highlight::{self, Kind, State};
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::Color32;
use std::ops::Range;
use vyron_core::Language;
use vyron_core::log::Level;

/// How the code looks once pasted.
pub struct Look<'a> {
    pub colors: &'a Palette,
    /// The family of the font; empty: that of VYRON.
    pub font: &'a str,
    /// The size of the text, in points.
    pub size: f32,
    pub tab_size: usize,
}

/// The HTML of some pieces of a text (ranges of characters), colored as in
/// the editor, one after the other on their own lines.
pub fn html(text: &str, language: Language, ranges: &[Range<usize>], look: &Look) -> String {
    let last = ranges.iter().map(|r| r.end).max().unwrap_or(0);
    // Each line up to the last needed: where it starts and its colors,
    // the state carried from the line before (comments over lines…).
    let mut lines: Vec<(usize, Vec<char>, Vec<highlight::Span>)> = Vec::new();
    let mut state = State::NORMAL;
    let mut at = 0;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let (spans, next) = highlight::spans(line, language, state);
        state = next;
        let chars: Vec<char> = line.chars().collect();
        lines.push((at, chars, spans));
        // The line, its `\r` if any, and its `\n`.
        at += raw.chars().count() + 1;
        if at > last {
            break;
        }
    }
    let mut body = String::new();
    for (n, range) in ranges.iter().enumerate() {
        if n > 0 {
            body.push('\n');
        }
        let mut first = true;
        for (start, chars, spans) in &lines {
            let end = start + chars.len();
            if end < range.start || *start > range.end || (*start == range.end && !first) {
                continue;
            }
            if !first {
                body.push('\n');
            }
            first = false;
            let from = range.start.saturating_sub(*start).min(chars.len());
            let to = range.end.saturating_sub(*start).min(chars.len());
            line_html(&mut body, chars, spans, from..to, look.colors);
        }
    }
    let font = if look.font.trim().is_empty() {
        "JetBrains Mono"
    } else {
        look.font.trim()
    };
    format!(
        "<pre style=\"background:{};color:{};font-family:'{}',Consolas,Menlo,monospace;\
         font-size:{}px;line-height:1.5;padding:12px 16px;border-radius:8px;tab-size:{};\
         white-space:pre;margin:0\"><code>{}</code></pre>",
        hex(look.colors.background),
        hex(look.colors.text),
        escape(font).replace('\'', ""),
        look.size.round(),
        look.tab_size.max(1),
        body
    )
}

/// Some characters of a line, in their colors.
fn line_html(
    out: &mut String,
    chars: &[char],
    spans: &[highlight::Span],
    range: Range<usize>,
    colors: &Palette,
) {
    let kind_at = |i: usize| {
        spans
            .iter()
            .rev()
            .find(|s| s.start <= i && i < s.end)
            .map_or(Kind::Text, |s| s.kind)
    };
    let mut i = range.start;
    while i < range.end {
        let kind = kind_at(i);
        let mut j = i + 1;
        while j < range.end && kind_at(j) == kind {
            j += 1;
        }
        let piece: String = chars[i..j].iter().collect();
        let piece = escape(&piece);
        if kind == Kind::Text {
            out.push_str(&piece);
        } else {
            let italic = if kind.italic() {
                ";font-style:italic"
            } else {
                ""
            };
            out.push_str(&format!(
                "<span style=\"color:{}{italic}\">{piece}</span>",
                hex(colors.syntax(kind))
            ));
        }
        i = j;
    }
}

/// `#rrggbb`.
fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// Text made safe in HTML.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// The ranges to copy in the document shown: the selections, or the line
/// of each caret when nothing is selected; and their plain text.
pub(crate) fn pieces(doc: &crate::document::Document) -> (Vec<Range<usize>>, String) {
    let b = &doc.buffer;
    let rope = b.rope();
    let all = b.selections();
    let ranges: Vec<Range<usize>> = if all.iter().all(|s| s.is_empty()) {
        all.iter()
            .map(|s| {
                let line = rope.char_to_line(s.head);
                let start = rope.line_to_char(line);
                start..start + rope.line(line).chars().count()
            })
            .collect()
    } else {
        all.iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.range())
            .collect()
    };
    let plain = ranges
        .iter()
        .map(|r| rope.slice(r.start, r.end))
        .collect::<Vec<_>>()
        .join("\n");
    (ranges, plain)
}

/// Copies the selection of the document shown with its colors.
pub(crate) fn copy(wb: &mut Workbench) {
    let colors = wb.colors();
    let t = wb.strings();
    let Some(doc) = wb.active_document() else {
        return;
    };
    let (ranges, plain) = pieces(doc);
    if plain.is_empty() {
        return;
    }
    let text = doc.buffer.rope().text();
    let look = Look {
        colors: &colors,
        font: &wb.config.settings.appearance.editor_font,
        size: wb.config.settings.appearance.editor_font_size,
        tab_size: doc.buffer.indent.tab_size,
    };
    let html = html(&text, doc.language, &ranges, &look);
    let done = arboard::Clipboard::new().and_then(|mut c| c.set_html(&html, Some(&plain)));
    wb.editing.clipboard.push(&plain);
    match done {
        Ok(()) => wb.say(Level::Info, t.copied_with_colors.to_owned()),
        Err(e) => wb.say(
            Level::Error,
            vyron_core::i18n::fill(t.copy_colors_failed, &[&e]),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        let themes = vyron_settings::ThemeSet::built_in();
        Palette::of(&themes.all()[0])
    }

    fn look(colors: &Palette) -> Look<'_> {
        Look {
            colors,
            font: "",
            size: 14.0,
            tab_size: 4,
        }
    }

    #[test]
    fn code_keeps_its_colors_and_is_escaped() {
        let colors = palette();
        let text = "fn main() {\n    let s = \"<b>&\"; // done\n}\n";
        let all = 0..text.chars().count();
        let h = html(text, Language::Rust, &[all], &look(&colors));
        assert!(h.starts_with("<pre style=\"background:#"), "{h}");
        assert!(h.contains("font-family:'JetBrains Mono'"), "{h}");
        assert!(h.contains("tab-size:4"), "{h}");
        let keyword = hex(colors.syntax(Kind::Keyword));
        assert!(
            h.contains(&format!("<span style=\"color:{keyword}\">fn</span>")),
            "{h}"
        );
        assert!(h.contains("&quot;&lt;b&gt;&amp;&quot;"), "{h}");
        assert!(h.contains("font-style:italic\">// done</span>"), "{h}");
        assert!(!h.contains("<b>"), "{h}");
        // The lines stay lines.
        assert_eq!(h.matches('\n').count(), 2, "{h}");
    }

    #[test]
    fn a_piece_of_a_line_and_a_comment_over_lines() {
        let colors = palette();
        let text = "/* one\ntwo */ let x = 1;";
        // From `two` to `let`: still inside the comment, then out of it.
        let start = text.find("two").unwrap();
        let end = text.find(" x").unwrap();
        let h = html(
            text,
            Language::Rust,
            std::slice::from_ref(&(start..end)),
            &look(&colors),
        );
        let comment = hex(colors.syntax(Kind::Comment));
        assert!(
            h.contains(&format!(
                "color:{comment};font-style:italic\">two */</span>"
            )),
            "{h}"
        );
        assert!(h.contains(">let</span>"), "{h}");
        let code = h.split("<code>").nth(1).unwrap();
        assert!(!code.contains("one"), "{h}");
        assert!(!code.contains('x'), "{h}");
    }

    #[test]
    fn pieces_are_put_one_under_the_other_and_crlf_is_read() {
        let colors = palette();
        let text = "a = 1\r\nb = 2\r\nc = 3";
        let b = text.find('b').unwrap();
        let c = text.find('c').unwrap();
        let h = html(
            text,
            Language::Python,
            &[0..5, b..b + 5, c..c + 5],
            &look(&colors),
        );
        let code = h.split("<code>").nth(1).unwrap();
        assert_eq!(code.matches('\n').count(), 2, "{h}");
        assert!(!h.contains('\r'), "{h}");
        assert!(code.contains("c "), "{h}");
    }
}
