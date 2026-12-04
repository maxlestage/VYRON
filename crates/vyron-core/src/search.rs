//! Finding text: in a document, or in every file of a project.
//!
//! Positions are counted in characters, as everywhere in the editor.

use std::ops::Range;

/// What to look for, and how.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// The text to find.
    pub text: String,
    /// Whether `a` and `A` differ.
    pub case_sensitive: bool,
    /// Only whole words: `id` is not found in `width`.
    pub whole_word: bool,
}

/// The most matches looked for, so that a search for `e` in a huge file
/// stays quick.
pub const MAX_MATCHES: usize = 100_000;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn same(a: char, b: char, case_sensitive: bool) -> bool {
    a == b || !case_sensitive && a.to_lowercase().eq(b.to_lowercase())
}

impl Query {
    /// A query for `text`, ignoring case, anywhere in words.
    pub fn new(text: impl Into<String>) -> Query {
        Query {
            text: text.into(),
            ..Query::default()
        }
    }

    /// Whether there is anything to look for.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Where the query is found in `chars`, in order, without overlaps.
    pub fn find_in(&self, chars: &[char]) -> Vec<Range<usize>> {
        let needle: Vec<char> = self.text.chars().collect();
        let n = needle.len();
        let mut found = Vec::new();
        if n == 0 || n > chars.len() {
            return found;
        }
        let mut i = 0;
        while i + n <= chars.len() {
            let hit = chars[i..i + n]
                .iter()
                .zip(&needle)
                .all(|(a, b)| same(*a, *b, self.case_sensitive));
            let bounded = !self.whole_word
                || (i == 0 || !is_word(chars[i - 1]))
                    && (i + n == chars.len() || !is_word(chars[i + n]));
            if hit && bounded {
                found.push(i..i + n);
                if found.len() >= MAX_MATCHES {
                    break;
                }
                i += n;
            } else {
                i += 1;
            }
        }
        found
    }

    /// Where the query is found in `text`.
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        let chars: Vec<char> = text.chars().collect();
        self.find_in(&chars)
    }
}

/// The match to go to from `at`: the first that starts at or after it (or
/// before it, backwards), going round at the ends.
pub fn next_match(matches: &[Range<usize>], at: usize, forward: bool) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    Some(if forward {
        matches.iter().position(|m| m.start >= at).unwrap_or(0)
    } else {
        matches
            .iter()
            .rposition(|m| m.start < at)
            .unwrap_or(matches.len() - 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_with_or_without_case() {
        let q = Query::new("ab");
        assert_eq!(q.find("ab Ab aB"), [0..2, 3..5, 6..8]);
        let q = Query {
            case_sensitive: true,
            ..Query::new("ab")
        };
        assert_eq!(q.find("ab Ab aB"), vec![0..2]);
        assert_eq!(Query::new("é").find("Été"), [0..1, 2..3]);
    }

    #[test]
    fn whole_words_only() {
        let q = Query {
            whole_word: true,
            ..Query::new("id")
        };
        assert_eq!(q.find("id width id_ (id)"), [0..2, 14..16]);
    }

    #[test]
    fn no_overlaps_and_empty_queries() {
        assert_eq!(Query::new("aa").find("aaaa"), [0..2, 2..4]);
        assert!(Query::new("").find("abc").is_empty());
        assert!(Query::new("abcd").find("abc").is_empty());
    }

    #[test]
    fn the_next_match_goes_round() {
        let m = [2..3, 5..6, 9..10];
        assert_eq!(next_match(&m, 0, true), Some(0));
        assert_eq!(next_match(&m, 3, true), Some(1));
        assert_eq!(next_match(&m, 10, true), Some(0));
        assert_eq!(next_match(&m, 5, false), Some(0));
        assert_eq!(next_match(&m, 2, false), Some(2));
        assert_eq!(next_match(&[], 2, false), None);
    }
}
