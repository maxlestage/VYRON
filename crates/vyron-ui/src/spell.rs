//! The spell checker in the editor: the words of prose spelled wrong
//! underlined (the text of Markdown and plain text files, the comments and
//! sentences of code), their suggestions in the menu of a right click, a
//! dictionary of one's own, and the obvious typing mistakes fixed as one
//! types, in French, English and Spanish (`vyron-insight`'s `spell`).

use crate::highlight::{Kind, Span};
use crate::workbench::Workbench;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use vyron_core::Language;
use vyron_core::log::Level;
use vyron_insight::spell::{Checker, Lang};
use vyron_settings::Settings;

static CHECKER: LazyLock<Mutex<Checker>> = LazyLock::new(|| Mutex::new(Checker::new(&[Lang::En])));

fn checker() -> MutexGuard<'static, Checker> {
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

impl Workbench {
    /// Keeps the spell checker in step with the settings: its languages,
    /// read in the background, and one's own words.
    pub(crate) fn spell_sync(&mut self) {
        let langs = languages(&self.settings);
        if self.spell_langs == langs {
            return;
        }
        let first = self.spell_langs.is_empty();
        self.spell_langs = langs.clone();
        let mut c = checker();
        c.set_langs(&langs);
        if first && let Some(paths) = &self.paths {
            let words = std::fs::read_to_string(personal_file(&paths.settings)).unwrap_or_default();
            c.set_personal(words.lines().map(str::to_owned));
        }
        drop(c);
        let repaint = self.repaint.clone();
        vyron_insight::spell::warm(&langs, move || {
            if let Some(ctx) = repaint.get() {
                ctx.request_repaint();
            }
        });
    }

    /// Adds a word to one's own dictionary, kept with the settings.
    pub(crate) fn spell_add(&mut self, word: &str) {
        checker().add(word);
        if let Some(paths) = &self.paths {
            let file = personal_file(&paths.settings);
            let mut words = std::fs::read_to_string(&file).unwrap_or_default();
            if !words.is_empty() && !words.ends_with('\n') {
                words.push('\n');
            }
            words.push_str(word.trim());
            words.push('\n');
            if let Err(e) = std::fs::write(&file, words) {
                self.say(Level::Error, e.to_string());
            }
        }
        let t = self.strings();
        self.say(Level::Info, vyron_core::i18n::fill(t.sp_added, &[&word]));
    }

    /// Turns the spell checker on or off.
    pub(crate) fn toggle_spell_check(&mut self) {
        let on = !self.settings.editor.spell_check;
        self.change_settings(|s| s.editor.spell_check = on);
        let t = self.strings();
        self.say(
            Level::Info,
            (if on { t.sp_on } else { t.sp_off }).to_owned(),
        );
    }

    /// After a space or a punctuation typed in prose, the word before it
    /// fixed if it is an obvious typing mistake.
    pub(crate) fn autocorrect(&mut self, index: usize, typed: Option<char>) {
        let Some(typed) = typed else { return };
        if !(typed.is_whitespace() || ".,;:!?)»”".contains(typed)) {
            return;
        }
        if !self.settings.editor.spell_check || !self.settings.editor.autocorrect {
            return;
        }
        let Some(doc) = self.docs.get_mut(index) else {
            return;
        };
        if !matches!(doc.language, Language::Markdown | Language::PlainText)
            || doc.buffer.caret_count() > 1
        {
            return;
        }
        let caret = doc.buffer.selection().head;
        let rope = doc.buffer.rope();
        let line = rope.char_to_line(caret);
        let start = rope.line_to_char(line);
        let text = rope.line(line);
        let column = caret - start;
        let chars: Vec<char> = text.chars().collect();
        // The word right before what was typed.
        let end = column.saturating_sub(1);
        if end == 0 || end > chars.len() {
            return;
        }
        let mut from = end;
        while from > 0
            && (chars[from - 1].is_alphabetic()
                || chars[from - 1] == '\''
                || chars[from - 1] == '’')
        {
            from -= 1;
        }
        if from == end
            || (from > 0
                && !(chars[from - 1].is_whitespace() || "([«“\"".contains(chars[from - 1])))
        {
            return;
        }
        // Not inside code.
        if chars[..from].iter().filter(|c| **c == '`').count() % 2 == 1 {
            return;
        }
        let word: String = chars[from..end].iter().collect();
        if vyron_insight::spell::words(&word)
            .first()
            .is_none_or(|w| w.text != word)
        {
            return;
        }
        let Some(fix) = checker().autocorrection(&word, &text) else {
            return;
        };
        doc.buffer
            .apply_edits(&[(start + from..start + end, fix.clone())]);
        let t = self.strings();
        self.say(
            Level::Info,
            vyron_core::i18n::fill(t.sp_corrected, &[&word, &fix]),
        );
    }
}
