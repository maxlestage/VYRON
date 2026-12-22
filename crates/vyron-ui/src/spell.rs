//! The spell checker in the editor: the words of prose spelled wrong
//! underlined (the text of Markdown and plain text files, the comments and
//! sentences of code), their suggestions in the menu of a right click, a
//! dictionary of one's own, and the obvious typing mistakes fixed as one
//! types, in French, English and Spanish (`vyron-editor-view`'s `spelling`).

use crate::workbench::Workbench;
use vyron_core::Language;
use vyron_core::log::Level;
pub use vyron_editor_view::spell::*;

impl Workbench {
    /// Keeps the spell checker in step with the settings: its languages,
    /// read in the background, and one's own words.
    pub(crate) fn spell_sync(&mut self) {
        let langs = languages(&self.config.settings);
        if self.editing.spell_langs == langs {
            return;
        }
        let first = self.editing.spell_langs.is_empty();
        self.editing.spell_langs = langs.clone();
        let mut c = checker();
        c.set_langs(&langs);
        if first && let Some(paths) = &self.paths {
            let words = std::fs::read_to_string(personal_file(&paths.settings)).unwrap_or_default();
            c.set_personal(words.lines().map(str::to_owned));
        }
        drop(c);
        let repaint = self.repaint.clone();
        vyron_editor_view::spelling::warm(&langs, move || {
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
        let on = !self.config.settings.editor.spell_check;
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
        if !self.config.settings.editor.spell_check || !self.config.settings.editor.autocorrect {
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
        if vyron_editor_view::spelling::words(&word)
            .first()
            .is_none_or(|w| w.text != word)
        {
            return;
        }
        // A capital in the middle of a sentence: a name (« Nora Petit »),
        // not a mistake.
        let sentence_start = chars[..from]
            .iter()
            .rev()
            .find(|c| !c.is_whitespace() && !"([«“\"-*>#".contains(**c))
            .is_none_or(|c| ".!?:".contains(*c));
        if !sentence_start && word.chars().next().is_some_and(char::is_uppercase) {
            return;
        }
        // Written somewhere else in the text: meant, whatever the dictionary
        // says.
        let (around, at) = crate::words::around(rope, caret);
        let word_at = at.saturating_sub(column - from);
        if written_elsewhere(&around, &word, word_at) {
            return;
        }
        // The other dictionaries, to know a word of another language when
        // there is one: read once, beside the interface.
        vyron_editor_view::spelling::warm(&vyron_editor_view::spelling::Lang::ALL, || {});
        // Only in a text written in the languages of the dictionaries: a
        // word of another language (« vite » among English ones) is not a
        // typo.
        let before: String = around
            .chars()
            .skip(word_at.saturating_sub(CONTEXT))
            .take(word_at.min(CONTEXT))
            .collect();
        if !in_known_language(&before) {
            return;
        }
        let Some(fix) = checker().autocorrection(&word, &format!("{before}{word}")) else {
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

/// Whether `word` is written in `text` as a whole word somewhere else than
/// at `at` (in characters).
fn written_elsewhere(text: &str, word: &str, at: usize) -> bool {
    let mut chars = 0;
    let mut last = 0;
    text.match_indices(word).any(|(i, _)| {
        chars += text[last..i].chars().count();
        last = i;
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        let whole =
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric);
        whole && chars != at
    })
}

/// The characters before a word read to tell the language it is written in.
const CONTEXT: usize = 300;

/// Whether a text is written in the languages of the dictionaries: two of
/// three of its words known at least, and two words or more: the first ones
/// of a text do not tell yet.
fn in_known_language(text: &str) -> bool {
    let found = vyron_editor_view::spelling::words(text);
    let mut c = checker();
    let known = found.iter().filter(|w| c.check(&w.text)).count();
    known >= 2 && known * 3 >= found.len() * 2
}
