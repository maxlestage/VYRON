//! Completion from the words of the open files, when no language server
//! completes: any file, any language, plain text included.

use std::collections::HashMap;

/// The shortest word offered.
const SHORTEST: usize = 3;
/// The longest word offered (longer is a hash, a key, a line of base64).
const LONGEST: usize = 60;
/// The characters read in a file, at most.
const READ: usize = 1_000_000;
/// The words offered, at most.
const MOST: usize = 200;

/// The part of a text the words are read in: `READ` characters around the
/// caret, and where the caret is in them. Only that part is copied: a big
/// file is not copied whole at each key.
pub(crate) fn around(rope: &vyron_editor::Rope, caret: usize) -> (String, usize) {
    let len = rope.len_chars();
    let caret = caret.min(len);
    let from = caret.saturating_sub(READ / 2).min(len.saturating_sub(READ));
    let to = (from + READ).min(len);
    (rope.slice(from, to), caret - from)
}

/// The start of a text the words are read in, for the other files.
pub(crate) fn head(rope: &vyron_editor::Rope) -> String {
    rope.slice(0, rope.len_chars().min(READ))
}

/// A word offered: where it was found, the closest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    /// The word.
    pub text: String,
    /// The file it was found in, when not the one being written.
    pub from: Option<String>,
    /// How far it is: in characters from the caret in the file being
    /// written, after them in the other files.
    pub distance: usize,
}

/// A character of a word.
pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The words of `text` that start like `typed` (case aside), each once
/// with its distance to `caret`; the word written at the caret is left out.
fn read(text: &str, typed: &[char], caret: Option<usize>, into: &mut HashMap<String, usize>) {
    let mut word = String::new();
    let mut start = 0;
    let mut letters = 0;
    let mut first = None;
    for (i, c) in text
        .chars()
        .take(READ)
        .chain(std::iter::once(' '))
        .enumerate()
    {
        if is_word(c) {
            if letters == 0 {
                start = i;
                first = Some(c);
            }
            word.push(c);
            letters += 1;
            continue;
        }
        if (SHORTEST..=LONGEST).contains(&letters)
            && letters > typed.len()
            && first.is_some_and(|f| !f.is_ascii_digit())
            && caret.is_none_or(|at| at < start || at > i)
            && starts_like(&word, typed)
        {
            let distance = caret.map_or(0, |at| at.abs_diff(start));
            into.entry(std::mem::take(&mut word))
                .and_modify(|d| *d = (*d).min(distance))
                .or_insert(distance);
        }
        word.clear();
        letters = 0;
    }
}

fn starts_like(word: &str, typed: &[char]) -> bool {
    let mut chars = word.chars();
    typed.iter().all(|t| {
        chars
            .next()
            .is_some_and(|c| c.to_lowercase().eq(t.to_lowercase()))
    })
}

/// The words to offer for `typed`: those of the file being written
/// (`current`, with the caret at `caret`), closest first, then those of
/// the other files (`others`: name and text).
pub(crate) fn offer<'a>(
    typed: &str,
    current: &str,
    caret: usize,
    others: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<Word> {
    let typed: Vec<char> = typed.chars().collect();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut here = HashMap::new();
    read(current, &typed, Some(caret), &mut here);
    let mut words: Vec<Word> = here
        .into_iter()
        .map(|(text, distance)| Word {
            text,
            from: None,
            distance,
        })
        .collect();
    words.sort_by(|a, b| (a.distance, &a.text).cmp(&(b.distance, &b.text)));
    let mut elsewhere: Vec<Word> = Vec::new();
    for (name, text) in others {
        let mut found = HashMap::new();
        read(text, &typed, None, &mut found);
        for (word, _) in found {
            if !words.iter().any(|w| w.text == word) && !elsewhere.iter().any(|w| w.text == word) {
                elsewhere.push(Word {
                    text: word,
                    from: Some(name.to_owned()),
                    distance: usize::MAX,
                });
            }
        }
    }
    elsewhere.sort_by(|a, b| a.text.cmp(&b.text));
    words.extend(elsewhere);
    words.truncate(MOST);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_near_the_caret_are_read_in_a_big_file() {
        // Two million characters, a word near the end only.
        let mut text = "filler ".repeat(300_000);
        text.push_str("noraPetit here ");
        let rope = vyron_editor::Rope::from(text.as_str());
        let caret = rope.len_chars();
        let (part, at) = around(&rope, caret);
        assert_eq!(part.chars().count(), READ);
        assert_eq!(at, READ);
        let words = offer("nor", &part, at, std::iter::empty());
        assert_eq!(texts(&words), ["noraPetit"]);
        // A small text: all of it.
        let small = vyron_editor::Rope::from("one two");
        assert_eq!(around(&small, 3), ("one two".to_owned(), 3));
        assert_eq!(head(&rope).chars().count(), READ);
    }

    fn texts(words: &[Word]) -> Vec<&str> {
        words.iter().map(|w| w.text.as_str()).collect()
    }

    #[test]
    fn offers_the_closest_words_first() {
        let text = "total = totem + 1\nto\nprint(totally)";
        let caret = text.find("to\n").unwrap() + 2;
        let words = offer("to", text, caret, []);
        assert_eq!(texts(&words), ["totally", "totem", "total"]);
    }

    #[test]
    fn leaves_out_the_word_typed_short_words_and_numbers() {
        let text = "value valu va 3value";
        let words = offer("val", text, 10, []);
        assert_eq!(texts(&words), ["value"]);
        assert!(offer("", text, 0, []).is_empty());
    }

    #[test]
    fn ignores_case_and_adds_the_other_files() {
        let words = offer("re", "Request here", 12, [("b.rs", "render request")]);
        assert_eq!(texts(&words), ["Request", "render", "request"]);
        assert_eq!(words[0].from, None);
        assert_eq!(words[1].from.as_deref(), Some("b.rs"));
    }
}
