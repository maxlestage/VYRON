//! A selection that grows by steps that make sense in code: the word, the
//! inside of a string, the string with its quotes, the inside of brackets,
//! the brackets with it, the inside of an element of markup, the element
//! with its tags, the line, the lines, the whole text.

use std::ops::Range;

/// Whether a character is part of a word.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word `range` is in (or touches, when it is empty).
fn word(text: &[char], range: &Range<usize>) -> Option<Range<usize>> {
    let mut start = range.start;
    let mut end = range.end;
    if !text[start..end].iter().all(|c| word_char(*c)) {
        return None;
    }
    while start > 0 && word_char(text[start - 1]) {
        start -= 1;
    }
    while end < text.len() && word_char(text[end]) {
        end += 1;
    }
    (start < end).then_some(start..end)
}

/// The start of the line of `at`, and its end (before the new line).
fn line_of(text: &[char], at: usize) -> Range<usize> {
    let mut start = at.min(text.len());
    while start > 0 && text[start - 1] != '\n' {
        start -= 1;
    }
    let mut end = at.min(text.len());
    while end < text.len() && text[end] != '\n' {
        end += 1;
    }
    start..end
}

/// The strings of a line holding `range`: their inside, and with their
/// quotes. A quote after a backslash is in the string.
fn strings(text: &[char], range: &Range<usize>, out: &mut Vec<Range<usize>>) {
    let line = line_of(text, range.start);
    if range.end > line.end {
        return;
    }
    let mut open: Option<(usize, char)> = None;
    let mut i = line.start;
    while i < line.end {
        let c = text[i];
        match open {
            Some(_) if c == '\\' => i += 1,
            Some((start, q)) if c == q => {
                if start < range.start && range.end <= i {
                    out.push(start + 1..i);
                    out.push(start..i + 1);
                }
                open = None;
            }
            None if matches!(c, '"' | '\'' | '`') => {
                // An apostrophe in a word is not a quote: `don't`.
                let in_word = c == '\'' && i > line.start && text[i - 1].is_alphanumeric();
                if !in_word {
                    open = Some((i, c));
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// The closing bracket of an opening one.
fn closing(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

/// The brackets around `range`, the closest first: their inside, and with
/// the brackets.
fn brackets(text: &[char], range: &Range<usize>, out: &mut Vec<Range<usize>>) {
    // Up from the start: every opening bracket not closed before it.
    let mut depth: Vec<char> = Vec::new();
    let mut i = range.start;
    let mut found = 0;
    while i > 0 && found < 64 {
        i -= 1;
        let c = text[i];
        if matches!(c, ')' | ']' | '}') {
            depth.push(c);
        } else if let Some(close) = closing(c) {
            if depth.last() == Some(&close) {
                depth.pop();
                continue;
            }
            if !depth.is_empty() {
                // Brackets that do not match: give up on this side.
                return;
            }
            // Its closing one, after the end of the range.
            let mut level = 0usize;
            let mut j = i + 1;
            let mut end = None;
            while j < text.len() {
                let d = text[j];
                if d == c {
                    level += 1;
                } else if d == close {
                    if level == 0 {
                        end = Some(j);
                        break;
                    }
                    level -= 1;
                }
                j += 1;
            }
            let Some(end) = end else {
                return;
            };
            if end >= range.end {
                out.push(i + 1..end);
                out.push(i..end + 1);
                found += 1;
            }
        }
    }
}

/// The closest pair of brackets or quotes that holds `range` inside it,
/// the brackets or quotes included; None when there is none.
pub fn enclosing(text: &[char], range: Range<usize>) -> Option<Range<usize>> {
    let range = range.start.min(text.len())..range.end.min(text.len());
    let mut candidates = Vec::new();
    strings(text, &range, &mut candidates);
    brackets(text, &range, &mut candidates);
    candidates
        .into_iter()
        .filter(|r| {
            r.len() >= 2 && r.start < range.start && range.end < r.end && {
                let (open, close) = (text[r.start], text[r.end - 1]);
                closing(open) == Some(close) || matches!(open, '"' | '\'' | '`') && open == close
            }
        })
        .min_by_key(Range::len)
}

/// The elements of HTML and XML that never close.
const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Whether `text` holds `word` at `at`.
fn holds(text: &[char], at: usize, word: &str) -> bool {
    word.chars()
        .enumerate()
        .all(|(k, c)| text.get(at + k).map(char::to_ascii_lowercase) == Some(c))
}

/// The elements of markup around `range`, the closest first: their inside,
/// and with their tags. Comments, tags closed by `/>`, the elements that
/// never close and the text of scripts and styles are left out.
fn elements(text: &[char], range: &Range<usize>, out: &mut Vec<Range<usize>>) {
    if !text.windows(2).any(|w| w == ['<', '/']) {
        return;
    }
    let name_char = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.');
    let mut open: Vec<(String, usize, usize)> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i] != '<' {
            i += 1;
            continue;
        }
        if holds(text, i, "<!--") {
            i += 4;
            while i < text.len() && !holds(text, i, "-->") {
                i += 1;
            }
            continue;
        }
        let closing = text.get(i + 1) == Some(&'/');
        let start = i + 1 + usize::from(closing);
        let mut end = start;
        while end < text.len() && name_char(text[end]) {
            end += 1;
        }
        if end == start || !text[start].is_alphabetic() {
            i += 1;
            continue;
        }
        // The `>` that ends the tag, past quoted values.
        let mut j = end;
        let mut quote = None;
        while j < text.len() {
            match (quote, text[j]) {
                (None, '"' | '\'') => quote = Some(text[j]),
                (Some(q), c) if c == q => quote = None,
                (None, '>') => break,
                _ => {}
            }
            j += 1;
        }
        if j >= text.len() {
            return;
        }
        let name: String = text[start..end]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        if closing {
            if let Some(k) = open.iter().rposition(|(n, _, _)| *n == name) {
                let (_, from, inside) = open[k].clone();
                open.truncate(k);
                if from <= range.start && range.end <= j + 1 {
                    out.push(inside..i);
                    out.push(from..j + 1);
                }
            }
        } else if text[j - 1] != '/' && !VOID.contains(&name.as_str()) {
            if name == "script" || name == "style" {
                // Their text is not markup: on to their closing tag.
                let close = format!("</{name}");
                let mut k = j + 1;
                while k < text.len() && !holds(text, k, &close) {
                    k += 1;
                }
                open.push((name, i, j + 1));
                i = k;
                continue;
            }
            open.push((name, i, j + 1));
        }
        i = j + 1;
    }
}

/// The selection after `range`, one step larger; None when it is the
/// whole text.
pub fn grow(text: &[char], range: Range<usize>) -> Option<Range<usize>> {
    let range = range.start.min(text.len())..range.end.min(text.len());
    let mut candidates = Vec::new();
    if let Some(w) = word(text, &range) {
        candidates.push(w);
    }
    strings(text, &range, &mut candidates);
    brackets(text, &range, &mut candidates);
    elements(text, &range, &mut candidates);
    // The inside of brackets, trimmed of the spaces and new lines around it.
    let trimmed: Vec<Range<usize>> = candidates
        .iter()
        .map(|r| {
            let mut s = r.start;
            let mut e = r.end;
            while s < e && text[s].is_whitespace() {
                s += 1;
            }
            while e > s && text[e - 1].is_whitespace() {
                e -= 1;
            }
            s..e
        })
        .collect();
    candidates.extend(trimmed);
    // The lines: without their indentation, then whole.
    let first = line_of(text, range.start);
    let last = line_of(text, range.end);
    let mut s = first.start;
    while s < first.end && text[s].is_whitespace() {
        s += 1;
    }
    let mut e = last.end;
    while e > s && text[e - 1].is_whitespace() {
        e -= 1;
    }
    candidates.push(s..e);
    candidates.push(first.start..last.end);
    candidates.push(0..text.len());
    candidates
        .into_iter()
        .filter(|r| r.start <= range.start && range.end <= r.end && r.len() > range.len())
        .min_by_key(|r| (r.len(), std::cmp::Reverse(r.start)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps from the caret at `at`, as text.
    fn steps(text: &str, at: usize, n: usize) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        let mut r = at..at;
        let mut out = Vec::new();
        for _ in 0..n {
            match grow(&chars, r.clone()) {
                Some(next) => {
                    out.push(chars[next.clone()].iter().collect());
                    r = next;
                }
                None => break,
            }
        }
        out
    }

    #[test]
    fn from_a_word_out_to_the_whole_text() {
        let text = "fn main() {\n    greet(\"Nora Petit\", [1, 2]);\n}\n";
        let at = text.find("Petit").unwrap() + 2;
        assert_eq!(
            steps(text, at, 9),
            [
                "Petit",
                "Nora Petit",
                "\"Nora Petit\"",
                "\"Nora Petit\", [1, 2]",
                "(\"Nora Petit\", [1, 2])",
                "greet(\"Nora Petit\", [1, 2]);",
                "    greet(\"Nora Petit\", [1, 2]);",
                "\n    greet(\"Nora Petit\", [1, 2]);\n",
                "{\n    greet(\"Nora Petit\", [1, 2]);\n}",
            ]
        );
    }

    #[test]
    fn brackets_and_their_inside() {
        let text = "a[b(c, d)]";
        let at = text.find('c').unwrap();
        assert_eq!(
            steps(text, at, 5),
            ["c", "c, d", "(c, d)", "b(c, d)", "[b(c, d)]"]
        );
        // Apostrophes in words are not quotes.
        let text = "// don't (stop) here";
        let at = text.find("stop").unwrap();
        assert_eq!(steps(text, at, 2), ["stop", "(stop)"]);
        // The whole text is the last step.
        let chars: Vec<char> = "ab".chars().collect();
        assert_eq!(grow(&chars, 0..2), None);
        assert_eq!(grow(&[], 0..0), None);
    }

    #[test]
    fn the_inside_of_an_element_then_the_element() {
        let text = "<ul>\n  <li class=\"a\"><b>Nora</b> Petit<br></li>\n</ul>";
        let at = text.find("Nora").unwrap() + 1;
        assert_eq!(
            steps(text, at, 5),
            [
                "Nora",
                "<b>Nora</b>",
                "<b>Nora</b> Petit<br>",
                "<li class=\"a\"><b>Nora</b> Petit<br></li>",
                "  <li class=\"a\"><b>Nora</b> Petit<br></li>",
            ]
        );
        // Comments and scripts are not markup; code without closing tags
        // grows as before.
        let text = "<p><!-- <b> --><script>if (a<b) go()</script>Nora</p>";
        let at = text.find("Nora").unwrap() + 1;
        assert_eq!(steps(text, at, 2)[1], &text[3..text.len() - 4]);
        let text = "let v: Vec<String> = f(<T>a);";
        let at = text.find('a').unwrap();
        assert_eq!(steps(text, at, 2), ["a", "<T>a"]);
    }
}
