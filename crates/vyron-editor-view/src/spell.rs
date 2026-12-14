//! The spell checker in the editor: the words of prose spelled wrong
//! underlined (the text of Markdown and plain text files, the comments and
//! sentences of code), their suggestions in the menu of a right click, a
//! dictionary of one's own, and the obvious typing mistakes fixed as one
//! types, in French, English and Spanish (`vyron-insight`'s `spell`).

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use vyron_core::Language;
use vyron_highlight::{Kind, Span};
use vyron_insight::spell::{Checker, Lang};
use vyron_settings::Settings;

/// The spell checker, shared by every document.
pub static CHECKER: LazyLock<Mutex<Checker>> =
    LazyLock::new(|| Mutex::new(Checker::new(&[Lang::En])));

/// The spell checker, even if a thread panicked while it held it.
pub fn checker() -> MutexGuard<'static, Checker> {
    CHECKER.lock().unwrap_or_else(|e| e.into_inner())
}

/// The languages of the spell checker in these settings: those chosen, or
/// the language of the interface and English.
pub fn languages(settings: &Settings) -> Vec<Lang> {
    let mut langs: Vec<Lang> = Vec::new();
    for code in &settings.editor.spell_languages {
        if let Some(l) = Lang::from_code(code)
            && !langs.contains(&l)
        {
            langs.push(l);
        }
    }
    if langs.is_empty() {
        let first = match settings.locale() {
            vyron_core::Locale::Fr => Lang::Fr,
            vyron_core::Locale::Es => Lang::Es,
            _ => Lang::En,
        };
        langs.push(first);
        if first != Lang::En {
            langs.push(Lang::En);
        }
    }
    langs
}

/// Where one's own words are kept.
pub fn personal_file(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("dictionary.txt")
}

/// Whether the words of a language's files are checked.
pub fn checks(language: Language) -> bool {
    !matches!(language, Language::Json | Language::Http)
}

/// The characters of a line that are prose: all of a text file, what is
/// not code in Markdown, the comments of code and its strings that are
/// sentences.
pub fn prose(text: &str, spans: &[Span], language: Language) -> Vec<Range<usize>> {
    let len = text.chars().count();
    match language {
        Language::PlainText => std::iter::once(0..len).collect(),
        Language::Markdown => {
            let mut out = Vec::new();
            let mut at = 0;
            for s in spans.iter().filter(|s| s.kind == Kind::Code) {
                if s.start > at {
                    out.push(at..s.start);
                }
                at = at.max(s.end);
            }
            if at < len {
                out.push(at..len);
            }
            out
        }
        _ => {
            let chars: Vec<char> = text.chars().collect();
            spans
                .iter()
                .filter(|s| match s.kind {
                    Kind::Comment | Kind::DocComment => true,
                    Kind::String => {
                        let inner = &chars[s.start.min(len)..s.end.min(len)];
                        inner.iter().filter(|c| **c == ' ').count() >= 2
                    }
                    _ => false,
                })
                .map(|s| s.start.min(len)..s.end.min(len))
                .collect()
        }
    }
}

/// The words of a line spelled wrong, by their characters in it.
pub fn mistakes(text: &str, spans: &[Span], language: Language) -> Vec<Range<usize>> {
    if !checks(language) {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut c = checker();
    let mut out = Vec::new();
    for r in prose(text, spans, language) {
        let piece: String = chars[r.clone()].iter().collect();
        for w in c.mistakes(&piece) {
            out.push(r.start + w.range.start..r.start + w.range.end);
        }
    }
    out
}

/// What a word spelled wrong may have meant, the language of its line
/// first.
pub fn suggestions(word: &str, line: &str) -> Vec<String> {
    checker().suggest_in(word, line)
}

/// The menu of a right click on a word spelled wrong: where it is in the
/// document, the word, what it may have meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    /// Its characters in the document.
    pub range: Range<usize>,
    /// The word.
    pub word: String,
    /// What it may have meant.
    pub suggestions: Vec<String>,
}

/// The menu for the word spelled wrong at a column of a line, if there is
/// one there.
pub fn menu_at(
    text: &str,
    spans: &[Span],
    language: Language,
    column: usize,
    line_start: usize,
) -> Option<Menu> {
    let range = mistakes(text, spans, language)
        .into_iter()
        .find(|r| r.start <= column && column <= r.end)?;
    let word: String = text.chars().skip(range.start).take(range.len()).collect();
    Some(Menu {
        range: line_start + range.start..line_start + range.end,
        suggestions: suggestions(&word, text),
        word,
    })
}
