//! What the editor shows around the caret: the bracket that matches the one
//! at the caret, and the other places of the word under it.

/// The pairs of brackets.
const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// How far the matching bracket is looked for, in characters, each way.
pub const REACH: usize = 20_000;

/// Whether a character is part of a word.
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word around a column of a line, as a range of characters, if the
/// caret touches one.
pub fn word_at(line: &[char], column: usize) -> Option<(usize, usize)> {
    let column = column.min(line.len());
    let mut start = column;
    while start > 0 && is_word(line[start - 1]) {
        start -= 1;
    }
    let mut end = column;
    while end < line.len() && is_word(line[end]) {
        end += 1;
    }
    (end > start).then_some((start, end))
}

/// Where a word stands alone in a line: the column of each place.
pub fn occurrences(line: &[char], word: &[char]) -> Vec<usize> {
    let mut out = Vec::new();
    if word.is_empty() || word.len() > line.len() {
        return out;
    }
    let edge = |i: usize| i >= line.len() || !is_word(line[i]);
    let mut i = 0;
    while i + word.len() <= line.len() {
        if line[i..i + word.len()] == *word && (i == 0 || edge(i - 1)) && edge(i + word.len()) {
            out.push(i);
            i += word.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Where a piece of text is in a line, words or not: the column of each
/// place, without overlaps.
pub fn places(line: &[char], piece: &[char]) -> Vec<usize> {
    let mut out = Vec::new();
    if piece.is_empty() {
        return out;
    }
    let mut i = 0;
    while i + piece.len() <= line.len() {
        if line[i..i + piece.len()] == *piece {
            out.push(i);
            i += piece.len();
        } else {
            i += 1;
        }
    }
    out
}

/// The bracket at the caret and the one that matches it, as indices in
/// `text`. `caret` is between two characters: the bracket after it is
/// taken first, then the one before.
pub fn matching_bracket(text: &[char], caret: usize) -> Option<(usize, usize)> {
    let candidates = [Some(caret), caret.checked_sub(1)];
    for at in candidates.into_iter().flatten() {
        let Some(&c) = text.get(at) else { continue };
        for (open, close) in PAIRS {
            if c == open {
                let mut depth = 0usize;
                for (i, &d) in text.iter().enumerate().skip(at) {
                    if d == open {
                        depth += 1;
                    } else if d == close {
                        depth -= 1;
                        if depth == 0 {
                            return Some((at, i));
                        }
                    }
                }
                return None;
            }
            if c == close {
                let mut depth = 0usize;
                for i in (0..=at).rev() {
                    let d = text[i];
                    if d == close {
                        depth += 1;
                    } else if d == open {
                        depth -= 1;
                        if depth == 0 {
                            return Some((at, i));
                        }
                    }
                }
                return None;
            }
        }
    }
    None
}

/// The innermost pair of brackets that surrounds `start..end`, as the
/// indices of its opening and closing bracket in `text`. The range may be
/// a caret (`start == end`). `None` when nothing surrounds it.
pub fn enclosing_brackets(text: &[char], start: usize, end: usize) -> Option<(usize, usize)> {
    // The nearest bracket to the left of `start` that is still open there,
    // counting the closers met along the way regardless of their kind.
    let open_at = {
        let mut depth = 0usize;
        let mut i = start.min(text.len());
        loop {
            if i == 0 {
                return None;
            }
            i -= 1;
            let c = text[i];
            if PAIRS.iter().any(|&(_, close)| c == close) {
                depth += 1;
            } else if PAIRS.iter().any(|&(open, _)| c == open) {
                if depth == 0 {
                    break i;
                }
                depth -= 1;
            }
        }
    };
    // Its own match, forward; it has to reach past `end` to surround it.
    let (open, close) = PAIRS
        .iter()
        .copied()
        .find(|&(open, _)| text[open_at] == open)?;
    let mut depth = 0usize;
    for (i, &d) in text.iter().enumerate().skip(open_at) {
        if d == open {
            depth += 1;
        } else if d == close {
            depth -= 1;
            if depth == 0 {
                return (i >= end).then_some((open_at, i));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn the_word_under_the_caret() {
        let line = chars("let total_sum = a + b;");
        assert_eq!(word_at(&line, 6), Some((4, 13)));
        assert_eq!(word_at(&line, 4), Some((4, 13)));
        assert_eq!(word_at(&line, 13), Some((4, 13)));
        assert_eq!(word_at(&line, 14), None);
        assert_eq!(word_at(&chars(""), 0), None);
    }

    #[test]
    fn a_word_is_found_only_where_it_stands_alone() {
        let line = chars("n = n + nn + n_1 + (n)");
        assert_eq!(occurrences(&line, &chars("n")), vec![0, 4, 20]);
        assert_eq!(occurrences(&line, &chars("")), Vec::<usize>::new());
    }

    #[test]
    fn a_piece_is_found_inside_words_too() {
        let line = chars("a.r(), b.r(), ar");
        assert_eq!(places(&line, &chars(".r(")), vec![1, 8]);
        assert_eq!(places(&line, &chars("aaa")), Vec::<usize>::new());
        assert_eq!(places(&chars("aaaa"), &chars("aa")), vec![0, 2]);
    }

    #[test]
    fn brackets_match_over_nesting() {
        let text = chars("f(a[0], { b }) ");
        assert_eq!(matching_bracket(&text, 1), Some((1, 13)));
        assert_eq!(matching_bracket(&text, 14), Some((13, 1)));
        assert_eq!(matching_bracket(&text, 3), Some((3, 5)));
        assert_eq!(matching_bracket(&text, 8), Some((8, 12)));
        assert_eq!(matching_bracket(&text, 10), None);
        assert_eq!(matching_bracket(&chars("(()"), 0), None);
    }

    #[test]
    fn the_brackets_around_a_place() {
        let text = chars("f(a, [b, c], d)");
        // A caret inside the inner list: the inner pair.
        assert_eq!(enclosing_brackets(&text, 7, 7), Some((5, 10)));
        // A caret on the comma between the lists: the outer pair.
        assert_eq!(enclosing_brackets(&text, 3, 3), Some((1, 14)));
        // The inner list selected, brackets and all: the pair around it.
        assert_eq!(enclosing_brackets(&text, 5, 11), Some((1, 14)));
        // Outside every bracket.
        assert_eq!(enclosing_brackets(&text, 0, 0), None);
        assert_eq!(enclosing_brackets(&text, 15, 15), None);
        // Empty brackets, caret between them.
        assert_eq!(enclosing_brackets(&chars("a()b"), 2, 2), Some((1, 2)));
    }
}
