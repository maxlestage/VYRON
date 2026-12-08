//! Convert the number at the caret to another base, in turn: decimal,
//! then hexadecimal, then binary, then decimal again (`255` → `0xFF` →
//! `0b11111111` → `255`); an octal `0o` number goes back to decimal.

use crate::workbench::Workbench;
use std::cell::Cell;
use vyron_core::i18n::fill;
use vyron_core::log::Level;

/// The bases of a number, as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Decimal,
    Hex,
    Binary,
    Octal,
}

/// A number read: its value and its base. `1_000` and `0xFF_FF` are
/// read; a number too big for 128 bits is not.
pub fn read(text: &str) -> Option<(u128, Base)> {
    let clean: String = text.chars().filter(|c| *c != '_').collect();
    let lower = clean.to_ascii_lowercase();
    let (digits, base, radix) = if let Some(d) = lower.strip_prefix("0x") {
        (d, Base::Hex, 16)
    } else if let Some(d) = lower.strip_prefix("0b") {
        (d, Base::Binary, 2)
    } else if let Some(d) = lower.strip_prefix("0o") {
        (d, Base::Octal, 8)
    } else {
        (lower.as_str(), Base::Decimal, 10)
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    u128::from_str_radix(digits, radix).ok().map(|v| (v, base))
}

/// The next way to write a number: decimal → hexadecimal → binary →
/// decimal; octal → decimal.
pub fn next(value: u128, base: Base) -> String {
    match base {
        Base::Decimal => format!("0x{value:X}"),
        Base::Hex => format!("0b{value:b}"),
        Base::Binary | Base::Octal => value.to_string(),
    }
}

/// The number around column `at` of a line, or the selected one, and how
/// to write it next.
fn converted(
    line: &[char],
    at: usize,
    selected: Option<(usize, usize)>,
    seen: &Cell<Option<u128>>,
) -> Option<(usize, usize, String)> {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (start, end) = match selected {
        Some(s) => s,
        None => {
            let mut start = at.min(line.len());
            while start > 0 && part(line[start - 1]) {
                start -= 1;
            }
            let mut end = at.min(line.len());
            while end < line.len() && part(line[end]) {
                end += 1;
            }
            (start, end)
        }
    };
    if start >= end {
        return None;
    }
    // Not the digits of a name (`x86`) nor of a decimal number (`1.5`).
    if start > 0 && (line[start - 1].is_alphanumeric() || line[start - 1] == '.') {
        return None;
    }
    if line.get(end) == Some(&'.') && line.get(end + 1).is_some_and(char::is_ascii_digit) {
        return None;
    }
    let text: String = line[start..end].iter().collect();
    let (value, base) = read(&text)?;
    seen.set(Some(value));
    Some((start, end, next(value, base)))
}

impl Workbench {
    /// Writes the number at each caret in its next base, and says what it
    /// is worth in all of them.
    pub(crate) fn convert_number_base(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let seen = Cell::new(None);
        let f =
            |line: &[char], at: usize, sel: Option<(usize, usize)>| converted(line, at, sel, &seen);
        if d.buffer.rewrite_at_carets(&f) == 0 {
            self.say(Level::Info, t.base_nothing.to_owned());
            return;
        }
        d.view.scroll_to_caret = true;
        // The carets go from the end: the last number seen is the first.
        if let Some(v) = seen.get() {
            let all = format!("{v} = 0x{v:X} = 0b{v:b} = 0o{v:o}");
            self.say(Level::Info, fill(t.base_done, &[&all]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> String {
        let at = text.find('|').expect("a caret");
        let line: Vec<char> = text.replace('|', "").chars().collect();
        let at = text[..at].chars().count();
        match converted(&line, at, None, &Cell::new(None)) {
            Some((a, b, new)) => {
                let mut out: String = line[..a].iter().collect();
                out.push_str(&new);
                out.extend(&line[b..]);
                out
            }
            None => String::new(),
        }
    }

    #[test]
    fn numbers_go_round_the_bases() {
        assert_eq!(run("mask = 25|5;"), "mask = 0xFF;");
        assert_eq!(run("mask = 0xF|F;"), "mask = 0b11111111;");
        assert_eq!(run("mask = |0b11111111;"), "mask = 255;");
        assert_eq!(run("mode = 0o75|5"), "mode = 493");
        assert_eq!(run("n = 1_000|"), "n = 0x3E8");
        assert_eq!(run("n = -4|2"), "n = -0x2A");
    }

    #[test]
    fn not_a_number_alone() {
        assert_eq!(run("x8|6"), "");
        assert_eq!(run("pi = 3.1|4"), "");
        assert_eq!(run("pi = 3|.14"), "");
        assert_eq!(run("0xZ|Z"), "");
        assert_eq!(run("a | b"), "");
        assert_eq!(read("340282366920938463463374607431768211456"), None);
    }
}
