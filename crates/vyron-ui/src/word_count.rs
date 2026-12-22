//! The words of a text, for those who write prose (Markdown, plain text,
//! LaTeX): how many, with the characters, the paragraphs and the time it
//! takes to read, in the status bar.

use crate::workbench::Workbench;
use vyron_core::Language;

/// Words read in a minute, on average, out loud in the head.
const WORDS_A_MINUTE: usize = 230;
/// The longest selection counted: beyond, only the document is.
const SELECTION_MOST: usize = 2_000_000;

/// What a text holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub words: usize,
    pub chars: usize,
    /// The characters that are not spaces, tabs or line breaks.
    pub chars_no_spaces: usize,
    pub lines: usize,
    /// Blocks of lines with text, apart from the empty lines between them.
    pub paragraphs: usize,
}

impl Stats {
    /// Minutes to read it, at least one when there is a word.
    pub fn reading_minutes(&self) -> usize {
        if self.words == 0 {
            0
        } else {
            self.words.div_ceil(WORDS_A_MINUTE)
        }
    }
}

/// Whether a character of Chinese, Japanese or Korean is a word by itself
/// (these scripts put no spaces between words).
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30ff       // Hiragana, Katakana
        | 0x3400..=0x4dbf     // CJK Extension A
        | 0x4e00..=0x9fff     // CJK Unified Ideographs
        | 0xac00..=0xd7af     // Hangul syllables
        | 0xf900..=0xfaff     // CJK Compatibility Ideographs
        | 0x20000..=0x2fa1f) // CJK Extensions B…
}

/// Counts a text. A word is a run of characters between spaces with at
/// least a letter or a digit in it: the `#`, `-` or `|` of Markdown are
/// not words; `l'éditeur` and `e-mail` are one.
pub fn count(text: &str) -> Stats {
    let mut s = Stats::default();
    let mut in_word = false;
    let mut word_has_letter = false;
    let mut line_has_text = false;
    let mut in_paragraph = false;
    let close_word = |s: &mut Stats, has: &mut bool, open: &mut bool| {
        if *open && *has {
            s.words += 1;
        }
        *open = false;
        *has = false;
    };
    for c in text.chars() {
        s.chars += 1;
        if c == '\n' {
            close_word(&mut s, &mut word_has_letter, &mut in_word);
            s.lines += 1;
            if !line_has_text {
                in_paragraph = false;
            }
            line_has_text = false;
            continue;
        }
        if c.is_whitespace() {
            close_word(&mut s, &mut word_has_letter, &mut in_word);
            continue;
        }
        s.chars_no_spaces += 1;
        if !line_has_text {
            line_has_text = true;
            if !in_paragraph {
                in_paragraph = true;
                s.paragraphs += 1;
            }
        }
        if is_cjk(c) {
            close_word(&mut s, &mut word_has_letter, &mut in_word);
            s.words += 1;
            continue;
        }
        in_word = true;
        if c.is_alphanumeric() {
            word_has_letter = true;
        }
    }
    close_word(&mut s, &mut word_has_letter, &mut in_word);
    // The last line, if the text does not end with a line break.
    if !text.is_empty() && !text.ends_with('\n') {
        s.lines += 1;
    }
    s
}

/// Whether the words of a language are counted: those written in prose.
pub fn counts(language: Language) -> bool {
    matches!(
        language,
        Language::Markdown | Language::PlainText | Language::Latex
    )
}

impl Workbench {
    /// What the document shown holds, if it is prose and the words are
    /// counted; and what its selection holds, when something is selected.
    /// The document is counted again only once changed.
    pub(crate) fn word_stats(&mut self) -> Option<(Stats, Option<Stats>)> {
        if !self.config.settings.editor.word_count {
            return None;
        }
        let doc = self.active_document()?;
        if !counts(doc.language) {
            return None;
        }
        let key = (doc.id, doc.buffer.version());
        let b = &doc.buffer;
        let picked = b
            .selections()
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.range())
            .collect::<Vec<_>>();
        let total: usize = picked.iter().map(|r| r.len()).sum();
        let selection = (total > 0 && total <= SELECTION_MOST).then(|| {
            let text = picked
                .iter()
                .map(|r| b.rope().slice(r.start, r.end))
                .collect::<Vec<_>>()
                .join("\n");
            count(&text)
        });
        let whole = match self.editing.word_stats {
            Some((k, s)) if k == key => s,
            _ => {
                let s = count(&b.rope().text());
                self.editing.word_stats = Some((key, s));
                s
            }
        };
        Some((whole, selection))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_markdown_and_prose() {
        let s = count("# Le titre\n\nUn texte de l'éditeur, en e-mail.\n- un point\n\n| a | b |\n");
        // Le titre / Un texte de l'éditeur en e-mail / un point / a b
        assert_eq!(s.words, 2 + 6 + 2 + 2);
        assert_eq!(s.lines, 6);
        assert_eq!(s.paragraphs, 3);
        // 13 spaces and 6 line breaks.
        assert_eq!(s.chars - s.chars_no_spaces, 13 + 6);
    }

    #[test]
    fn counts_and_reading_time() {
        assert_eq!(count(""), Stats::default());
        assert_eq!(count("   \n\n").words, 0);
        assert_eq!(count("un").lines, 1);
        assert_eq!(count("un\n").lines, 1);
        assert_eq!(count("--- *** 42").words, 1);
        assert_eq!(count("日本語のテキスト").words, 8);
        let long = "mot ".repeat(461);
        assert_eq!(count(&long).reading_minutes(), 3);
        assert_eq!(count("mot").reading_minutes(), 1);
        assert_eq!(count("").reading_minutes(), 0);
    }

    #[test]
    fn only_prose_is_counted() {
        assert!(counts(Language::Markdown));
        assert!(counts(Language::PlainText));
        assert!(!counts(Language::Rust));
    }
}
