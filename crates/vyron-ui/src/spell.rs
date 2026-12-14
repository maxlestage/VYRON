//! The spell checker in the editor: the words of prose spelled wrong
//! underlined (the text of Markdown and plain text files, the comments and
//! sentences of code), their suggestions in the menu of a right click, a
//! dictionary of one's own, and the obvious typing mistakes fixed as one
//! types, in French, English and Spanish (`vyron-insight`'s `spell`).

use crate::workbench::Workbench;
use vyron_core::Language;
use vyron_core::log::Level;
pub use vyron_editor_view::spell::*;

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
