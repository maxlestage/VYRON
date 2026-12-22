//! Two helpers for text that comes from elsewhere: Sum Selection adds up
//! the numbers of a column, a log or a bill; Straighten Quotes writes the
//! curly quotes of a word processor as the straight ones of code.

use vyron_core::i18n::fill;
use vyron_core::log::Level;

use crate::calculate::format;
use crate::workbench::Workbench;

/// The numbers written in `text`: `12`, `-3.5`, `1 234,50` is not read
/// whole but `12,5` is (a comma followed by one or two digits is a decimal
/// one), `1,234` is a thousand two hundred thirty-four. Digits inside a
/// name (`x86`, `v2`) are not numbers, a unit after one (`3px`) is let
/// be; a `-` is a sign only after a space, an opening bracket or an
/// operator.
pub fn numbers(text: &str) -> Vec<f64> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let wordy = |c: char| c.is_alphabetic() || c == '_';
    while i < chars.len() {
        if !chars[i].is_ascii_digit()
            || (i > 0 && (wordy(chars[i - 1]) || chars[i - 1].is_ascii_digit()))
        {
            i += 1;
            continue;
        }
        let negative = i > 0
            && chars[i - 1] == '-'
            && (i < 2
                || matches!(
                    chars[i - 2],
                    ' ' | '\t' | '\n' | '(' | '[' | '=' | ',' | ';' | ':' | '+' | '*' | '/'
                ));
        let mut digits = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            digits.push(chars[i]);
            i += 1;
        }
        // Thousands with commas: 1,234,567.
        while chars.get(i) == Some(&',')
            && chars
                .get(i + 1..i + 4)
                .is_some_and(|d| d.iter().all(char::is_ascii_digit))
            && !chars.get(i + 4).is_some_and(char::is_ascii_digit)
        {
            digits.extend(&chars[i + 1..i + 4]);
            i += 4;
        }
        if matches!(chars.get(i), Some('.') | Some(','))
            && chars.get(i + 1).is_some_and(char::is_ascii_digit)
        {
            let mut j = i + 1;
            let mut decimals = String::new();
            while j < chars.len() && chars[j].is_ascii_digit() {
                decimals.push(chars[j]);
                j += 1;
            }
            // A comma with three digits was a thousands one, read above.
            if chars[i] == '.' || decimals.len() <= 2 {
                digits.push('.');
                digits.push_str(&decimals);
                i = j;
            }
        }
        if let Ok(v) = digits.parse::<f64>() {
            out.push(if negative { -v } else { v });
        }
    }
    out
}

/// How many numbers, their sum, mean, smallest and largest, written short.
pub fn summary(numbers: &[f64]) -> Option<[String; 5]> {
    if numbers.is_empty() {
        return None;
    }
    let sum: f64 = numbers.iter().sum();
    let min = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let max = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some([
        numbers.len().to_string(),
        format(sum),
        format(sum / numbers.len() as f64),
        format(min),
        format(max),
    ])
}

/// The text with its typographic quotes, guillemets and ellipses written
/// as the straight ones of code, and how many characters changed. The
/// spaces kept inside guillemets (`« Bonjour »`) go with them.
pub fn straightened(text: &str) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut changed = 0;
    let thin = |c: char| matches!(c, '\u{a0}' | '\u{202f}' | ' ');
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '“' | '”' | '„' | '‟' | '″' => {
                out.push('"');
                changed += 1;
            }
            '«' | '‹' => {
                out.push('"');
                changed += 1;
                while chars.get(i + 1).is_some_and(|c| thin(*c)) {
                    i += 1;
                }
            }
            '»' | '›' => {
                while out.ends_with(['\u{a0}', '\u{202f}', ' ']) {
                    out.pop();
                }
                out.push('"');
                changed += 1;
            }
            '‘' | '’' | '‚' | '‛' | '′' => {
                out.push('\'');
                changed += 1;
            }
            '…' => {
                out.push_str("...");
                changed += 1;
            }
            c => out.push(c),
        }
        i += 1;
    }
    (out, changed)
}

impl Workbench {
    /// The selections joined, or the whole text when nothing is selected.
    fn selected_or_all(&self) -> Option<String> {
        let d = self.active_document()?;
        let rope = d.buffer.rope();
        let selected: Vec<String> = d
            .buffer
            .selections()
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| {
                let r = s.range();
                rope.slice(r.start, r.end)
            })
            .collect();
        Some(if selected.is_empty() {
            rope.text()
        } else {
            selected.join("\n")
        })
    }

    /// Adds up the numbers of the selection, says the figures and copies
    /// the sum.
    pub(crate) fn sum_selection(&mut self) {
        let t = self.strings();
        let Some(text) = self.selected_or_all() else {
            return;
        };
        let Some([n, sum, mean, min, max]) = summary(&numbers(&text)) else {
            self.say(Level::Info, t.sum_nothing.to_owned());
            return;
        };
        if let Some(ctx) = self.repaint.get() {
            ctx.copy_text(sum.clone());
        }
        self.editing.clipboard.push(&sum);
        self.say(
            Level::Info,
            fill(t.sum_done, &[&n, &sum, &mean, &min, &max]),
        );
    }

    /// Straightens the quotes of the selections, or of the whole text.
    pub(crate) fn straighten_quotes(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let whole = d.buffer.selections().iter().all(|s| s.is_empty());
        let caret = d.buffer.selection().head;
        if whole {
            d.buffer.select_all();
        }
        let count = std::cell::Cell::new(0);
        d.buffer.rewrite_selections(&|text| {
            let (out, n) = straightened(text);
            count.set(count.get() + n);
            (n > 0).then_some(out)
        });
        if whole {
            let len = d.buffer.rope().len_chars();
            d.buffer.set_caret(caret.min(len), false);
        }
        d.view.scroll_to_caret = true;
        let n = count.get();
        if n > 0 {
            self.say(Level::Info, fill(t.straighten_done, &[&n]));
        } else {
            self.say(Level::Info, t.straighten_nothing.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_people_write_them() {
        assert_eq!(numbers("12 + 3.5 - 4"), [12.0, 3.5, 4.0]);
        assert_eq!(numbers("total: -12, (−3) =-7"), [-12.0, 3.0, -7.0]);
        assert_eq!(numbers("12,5 € et 1,234 €"), [12.5, 1234.0]);
        assert_eq!(numbers("1,234,567.89"), [1_234_567.89]);
        assert_eq!(numbers("x86 v2 a1b2 id_7"), Vec::<f64>::new());
        assert_eq!(
            numbers("3px 10ms 2026-12-09"),
            [3.0, 10.0, 2026.0, 12.0, 9.0]
        );
    }

    #[test]
    fn the_figures_are_written_short() {
        let s = summary(&[12.0, 3.5, 4.5]).unwrap();
        assert_eq!(
            s,
            ["3", "20", "6.66666666667", "3.5", "12"].map(String::from)
        );
        assert_eq!(summary(&[]), None);
    }

    #[test]
    fn curly_quotes_become_straight() {
        let (s, n) = straightened("“Bonjour”, dit-elle… l’été « Nora\u{a0}» ‘ok’");
        assert_eq!(s, "\"Bonjour\", dit-elle... l'été \"Nora\" 'ok'");
        assert_eq!(n, 8);
        assert_eq!(
            straightened("plain \"text\""),
            ("plain \"text\"".to_owned(), 0)
        );
    }
}
