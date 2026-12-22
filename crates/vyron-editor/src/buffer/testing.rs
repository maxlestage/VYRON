//! What the tests of the buffer share: the carets, written in the text.

use super::*;

pub(super) fn with_caret(text: &str) -> Buffer {
    // `|` marks the caret.
    let at = text.chars().position(|c| c == '|').expect("a caret");
    let mut b = Buffer::new(&text.replacen('|', "", 1));
    b.set_caret(at, false);
    b
}

pub(super) fn show(b: &Buffer) -> String {
    let mut t: Vec<char> = b.text().chars().collect();
    let s = b.selection();
    if s.is_empty() {
        t.insert(s.head, '|');
    } else {
        let r = s.range();
        t.insert(r.end, ']');
        t.insert(r.start, '[');
    }
    t.into_iter().collect()
}

pub(super) fn type_all(b: &mut Buffer, text: &str) {
    for c in text.chars() {
        b.type_char(c);
    }
}

pub(super) fn with_carets(text: &str) -> Buffer {
    // Each `|` is a caret.
    let mut b = Buffer::new(&text.replace('|', ""));
    let mut at = Vec::new();
    for (i, c) in text.chars().enumerate() {
        if c == '|' {
            at.push(i - at.len());
        }
    }
    b.set_caret(at[0], false);
    for a in &at[1..] {
        b.toggle_caret(*a);
    }
    b
}

pub(super) fn show_all(b: &Buffer) -> String {
    let mut t: Vec<char> = b.text().chars().collect();
    for s in b.selections().iter().rev() {
        if s.is_empty() {
            t.insert(s.head, '|');
        } else {
            let r = s.range();
            t.insert(r.end, ']');
            t.insert(r.start, '[');
        }
    }
    t.into_iter().collect()
}
