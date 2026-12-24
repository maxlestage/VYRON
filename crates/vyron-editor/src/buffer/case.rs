//! The case of letters and of the names of code, and the accents.

use super::*;

/// The cases of the names of code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// `total_price`
    Snake,
    /// `totalPrice`
    Camel,
    /// `TotalPrice`
    Pascal,
    /// `total-price`
    Kebab,
    /// `TOTAL_PRICE`
    Constant,
}

impl Buffer {
    /// Puts the selection, or the word of the caret, in capitals or not;
    /// what was changed stays selected.
    fn change_case_one(&mut self, upper: bool) {
        if upper {
            self.recase_one(str::to_uppercase);
        } else {
            self.recase_one(str::to_lowercase);
        }
    }

    /// Writes the selection, or the word of the caret, again through `f`.
    pub(super) fn recase_one(&mut self, f: fn(&str) -> String) {
        if self.selection.is_empty() {
            let head = self.selection.head;
            let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            // A caret just after a word takes that word.
            let at = if !word(self.rope.char_at(head))
                && head > 0
                && word(self.rope.char_at(head - 1))
            {
                head - 1
            } else {
                head
            };
            let extra = std::mem::take(&mut self.extra);
            self.select_word_at(at);
            self.extra = extra;
            if self.selection.is_empty() {
                return;
            }
        }
        let r = self.selection.range();
        let text = self.rope.slice(r.start, r.end);
        let new = f(&text);
        if new == text {
            return;
        }
        self.put_in_selection(&new);
    }

    /// The first letter of each word in capitals, the others small.
    pub fn title_case(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(title));
    }

    /// Each selection (or the word of each caret) written as sentences: a
    /// capital at the start and after `.`, `!` or `?` followed by a space,
    /// small letters elsewhere.
    pub fn sentence_case(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(sentence));
    }

    /// Each name of the selections (or the word of each caret) written in
    /// the case of code asked: `snake_case`, `camelCase`, `PascalCase`,
    /// `kebab-case` or `CONSTANT_CASE`.
    pub fn code_case(&mut self, case: Case) {
        if self.refuse() {
            return;
        }
        let f: fn(&str) -> String = match case {
            Case::Snake => |t| recase_names(t, |w| join_words(w, "_", false, false)),
            Case::Camel => |t| recase_names(t, |w| join_words(w, "", true, false)),
            Case::Pascal => |t| recase_names(t, |w| join_words(w, "", true, true)),
            Case::Kebab => |t| recase_names(t, |w| join_words(w, "-", false, false)),
            Case::Constant => {
                |t| recase_names(t, |w| join_words(w, "_", false, false).to_uppercase())
            }
        };
        self.each(false, |b, _| b.recase_one(f));
    }

    /// Inverts the case of each selection, or of the word of each caret:
    /// `Nora Petit` becomes `nORA pETIT`.
    pub fn swap_case(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(swap_case));
    }

    /// The selections, or the words of the carets, without accents:
    /// `Élodie, garçon, œuvre` becomes `Elodie, garcon, oeuvre`.
    pub fn remove_accents(&mut self) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.recase_one(without_accents));
    }

    /// Capitals (or small letters) for the selections, or the words of the
    /// carets.
    pub fn change_case(&mut self, upper: bool) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.change_case_one(upper));
    }
}

/// The text with its Latin letters stripped of their accents, and the
/// letters made of two written in two: `æ` → `ae`, `ß` → `ss`. The case
/// stays: `Œuvre` → `OEuvre`.
pub fn without_accents(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let plain = match lower {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' | 'đ' | 'ð' => "d",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ǐ' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ǒ' => "o",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ǔ' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            'æ' => "ae",
            'œ' => "oe",
            'ß' => "ss",
            'þ' => "th",
            _ => {
                out.push(c);
                continue;
            }
        };
        if c.is_uppercase() {
            out.push_str(&plain.to_uppercase());
        } else {
            out.push_str(plain);
        }
    }
    out
}

/// Each letter in the other case; `ß` and the like keep their form.
fn swap_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_lowercase() {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The first letter of each word in capitals, the others small: an
/// apostrophe stays inside its word (`l'été` → `L'été`).
fn title(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if in_word {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            in_word = true;
        } else {
            out.push(c);
            in_word = in_word && matches!(c, '\'' | '’');
        }
    }
    out
}

/// Text written as sentences: a capital at the start and after the end of
/// a sentence (`.`, `!`, `?` or `…` and a space), small letters elsewhere.
fn sentence(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    let mut ended = false;
    for c in text.chars() {
        if c.is_alphabetic() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
            ended = false;
        } else {
            if matches!(c, '.' | '!' | '?' | '…') {
                ended = true;
            } else if c.is_whitespace() {
                start |= ended;
            } else {
                // A figure, a quote: the sentence goes on (`3.5`, `"Oui`).
                start &= !c.is_alphanumeric();
                ended = false;
            }
            out.push(c);
        }
    }
    out
}

/// The words of a name: `parseHTTPRequest_v2` is `parse`, `HTTP`,
/// `Request`, `v2`.
fn name_words(name: &[char]) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, &c) in name.iter().enumerate() {
        if c == '_' || c == '-' {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            continue;
        }
        if !word.is_empty() && c.is_uppercase() {
            let before = name[i - 1];
            let next_small = name.get(i + 1).is_some_and(|n| n.is_lowercase());
            if before.is_lowercase() || before.is_numeric() || before.is_uppercase() && next_small {
                words.push(std::mem::take(&mut word));
            }
        }
        word.push(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Words joined by `sep`, in small letters; with `capitals`, each word
/// after the first (or every word, with `first_too`) starting with a
/// capital.
fn join_words(words: &[String], sep: &str, capitals: bool, first_too: bool) -> String {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let small = w.to_lowercase();
            if capitals && (i > 0 || first_too) {
                let mut chars = small.chars();
                chars
                    .next()
                    .map(|c| c.to_uppercase().chain(chars).collect())
                    .unwrap_or_default()
            } else {
                small
            }
        })
        .collect::<Vec<String>>()
        .join(sep)
}

fn recase_names(text: &str, join: fn(&[String]) -> String) -> String {
    let c: Vec<char> = text.chars().collect();
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        if !part(c[i]) {
            out.push(c[i]);
            i += 1;
            continue;
        }
        // A `-` between two letters or digits is in the name (`kebab-case`).
        let mut j = i;
        while j < c.len()
            && (part(c[j])
                || c[j] == '-'
                    && j > i
                    && c[j - 1].is_alphanumeric()
                    && c.get(j + 1).is_some_and(|n| n.is_alphanumeric()))
        {
            j += 1;
        }
        let name = &c[i..j];
        let lead = name.iter().take_while(|c| **c == '_').count();
        let trail = name[lead..].iter().rev().take_while(|c| **c == '_').count();
        let core = &name[lead..name.len() - trail];
        out.extend(&name[..lead]);
        if !core.is_empty() {
            out.push_str(&join(&name_words(core)));
        }
        out.extend(&name[name.len() - trail..]);
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show, with_caret, with_carets};

    #[test]
    fn names_change_case() {
        let case = |text: &str, case: Case| {
            let mut b = Buffer::new(text);
            b.select_all();
            b.code_case(case);
            b.text()
        };
        let text = "parseHTTPRequest_v2 total_price(_private, user-name) MAX_SIZE";
        assert_eq!(
            case(text, Case::Snake),
            "parse_http_request_v2 total_price(_private, user_name) max_size"
        );
        assert_eq!(
            case(text, Case::Camel),
            "parseHttpRequestV2 totalPrice(_private, userName) maxSize"
        );
        assert_eq!(
            case(text, Case::Pascal),
            "ParseHttpRequestV2 TotalPrice(_Private, UserName) MaxSize"
        );
        assert_eq!(
            case(text, Case::Kebab),
            "parse-http-request-v2 total-price(_private, user-name) max-size"
        );
        assert_eq!(
            case(text, Case::Constant),
            "PARSE_HTTP_REQUEST_V2 TOTAL_PRICE(_PRIVATE, USER_NAME) MAX_SIZE"
        );
        // A minus between spaces stays; with the caret, the word under it.
        assert_eq!(case("a - b", Case::Pascal), "A - B");
        let mut b = with_caret("let nora|Petit = 1;");
        b.code_case(Case::Snake);
        assert_eq!(b.text(), "let nora_petit = 1;");
    }

    #[test]
    fn removes_accents_and_transposes() {
        let mut b = with_caret("Élodie mange une crème brûlée|");
        b.select_all();
        b.remove_accents();
        assert_eq!(b.text(), "Elodie mange une creme brulee");
        // The word of the caret; the case stays, the letters of two are two.
        let mut b = with_caret("let Œuv|re = \"straße\";");
        b.remove_accents();
        assert_eq!(b.text(), "let OEuvre = \"straße\";");
        assert_eq!(
            without_accents("Ñandú, garçon, Łódź, æ, ß"),
            "Nandu, garcon, Lodz, ae, ss"
        );
        // Around the caret, then the last two at the end of the line.
        let mut b = with_caret("fn|uction");
        b.transpose_characters();
        assert_eq!(show(&b), "fun|ction");
        let mut b = with_caret("teh|\nnext");
        b.transpose_characters();
        assert_eq!(show(&b), "the|\nnext");
        // At the start of a line, or with a selection: nothing.
        let mut b = with_caret("ab\n|cd");
        b.transpose_characters();
        assert_eq!(show(&b), "ab\n|cd");
        // Each caret on its own.
        let mut b = with_carets("ab|c\nxy|z");
        b.transpose_characters();
        assert_eq!(b.text(), "acb\nxzy");
        b.undo();
        assert_eq!(b.text(), "abc\nxyz");
    }

    #[test]
    fn changes_case() {
        let mut b = with_caret("let hel|lo = 1;");
        b.change_case(true);
        assert_eq!(show(&b), "let [HELLO] = 1;", "the word of the caret");
        b.change_case(false);
        assert_eq!(show(&b), "let [hello] = 1;");
        let mut b = Buffer::new("straße");
        b.select_all();
        b.change_case(true);
        assert_eq!(
            show(&b),
            "[STRASSE]",
            "the selection follows the new length"
        );
        // Every caret.
        let mut b = with_carets("ab| c|d e");
        b.change_case(true);
        assert_eq!(b.text(), "AB CD e");
        b.undo();
        assert_eq!(b.text(), "ab cd e", "one step for every caret");
    }

    #[test]
    fn text_is_written_as_sentences() {
        assert_eq!(
            sentence("hello NORA. how are you? FINE… thanks!"),
            "Hello nora. How are you? Fine… Thanks!"
        );
        // A figure or a point without a space does not end a sentence.
        assert_eq!(
            sentence("3 APPLES, 2.5 kg. e.g.fine"),
            "3 apples, 2.5 kg. E.g.fine"
        );
        assert_eq!(sentence("\"oui\", dit-elle."), "\"Oui\", dit-elle.");
        let mut b = Buffer::new("NORA PETIT. NORA@EXAMPLE.COM");
        b.select_all();
        b.sentence_case();
        assert_eq!(b.text(), "Nora petit. Nora@example.com");
        b.undo();
        assert_eq!(b.text(), "NORA PETIT. NORA@EXAMPLE.COM");
    }
}
