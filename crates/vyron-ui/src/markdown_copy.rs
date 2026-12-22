//! Copy as Markdown Code Block: the selection, or the line of the caret, in a
//! fenced block of code that names its language, ready to paste in an issue,
//! a message or a document.

use vyron_core::Language;
use vyron_core::log::Level;

use crate::workbench::Workbench;

/// The name of a language after the fence that opens a block of code.
pub fn fence_name(language: Language) -> String {
    match language {
        Language::PlainText => "text".to_owned(),
        Language::Cpp => "cpp".to_owned(),
        Language::CSharp => "csharp".to_owned(),
        Language::Shell => "sh".to_owned(),
        other => other
            .name()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect(),
    }
}

/// The text in a fenced block of code: its line breaks made `\n`, the blank
/// lines around it and the indentation all its lines share taken away, and
/// a fence longer than any run of backticks it holds.
pub fn block(text: &str, language: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(0);
    let last = lines.iter().rposition(|l| !l.is_empty()).unwrap_or(0);
    let lines = &lines[first..=last.max(first)];
    let common = lines
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    let body: Vec<&str> = lines
        .iter()
        .map(|l| l.get(common..).unwrap_or(""))
        .collect();
    let body = body.join("\n");
    let mut longest = 0;
    let mut run = 0;
    for c in body.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{language}\n{body}\n{fence}\n")
}

impl Workbench {
    /// Copies the selection of the document shown, or the line of the
    /// caret, as a Markdown block of code.
    pub(crate) fn copy_as_markdown(&mut self) {
        let t = self.strings();
        let Some(doc) = self.active_document() else {
            return;
        };
        let (ranges, _) = crate::rich_copy::pieces(doc);
        let rope = doc.buffer.rope();
        // A selection that starts after the indentation of its line takes
        // that indentation too, so that its lines keep their places.
        let plain = ranges
            .iter()
            .map(|r| {
                let start = rope.line_to_char(rope.char_to_line(r.start));
                let before = rope.slice(start, r.start);
                let start = if before.chars().all(|c| c == ' ' || c == '\t') {
                    start
                } else {
                    r.start
                };
                rope.slice(start, r.end)
            })
            .collect::<Vec<_>>()
            .join("\n");
        if plain.trim().is_empty() {
            return;
        }
        let language = fence_name(doc.language);
        let text = block(&plain, &language);
        if let Some(ctx) = self.repaint.get() {
            ctx.copy_text(text.clone());
        }
        self.editing.clipboard.push(&text);
        self.say(
            Level::Info,
            vyron_core::i18n::fill(t.copied_as_markdown, &[&language]),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_named_as_fences_name_them() {
        assert_eq!(fence_name(Language::Rust), "rust");
        assert_eq!(fence_name(Language::Cpp), "cpp");
        assert_eq!(fence_name(Language::CSharp), "csharp");
        assert_eq!(fence_name(Language::PlainText), "text");
        assert_eq!(fence_name(Language::JavaScript), "javascript");
    }

    #[test]
    fn the_shared_indentation_and_blank_lines_go() {
        let text = "\n    if a {\n        b();\n    }  \n\n";
        assert_eq!(block(text, "rust"), "```rust\nif a {\n    b();\n}\n```\n");
    }

    #[test]
    fn blank_lines_inside_stay_and_crlf_becomes_lf() {
        assert_eq!(
            block("  a = 1\r\n\r\n  b = 2", "python"),
            "```python\na = 1\n\nb = 2\n```\n"
        );
    }

    #[test]
    fn the_fence_is_longer_than_the_backticks_inside() {
        let b = block("say ```hi``` and ````", "md");
        assert!(b.starts_with("`````md\n"), "{b}");
        assert!(b.ends_with("\n`````\n"), "{b}");
    }
}
