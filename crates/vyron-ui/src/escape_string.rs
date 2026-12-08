//! Escape String and Unescape String: a text with line breaks and quotes
//! made the inside of a string literal, ready to paste between `"` in the
//! code, and back.

use vyron_core::i18n::fill;
use vyron_core::log::Level;

use crate::workbench::Workbench;

/// The text as the inside of a string literal between double quotes:
/// backslashes, double quotes, line breaks, tabs and the other control
/// characters escaped. Single quotes and the rest stay as they are.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The text with its escapes written as the characters they stand for:
/// `\n`, `\r`, `\t`, `\0`, `\\`, `\"`, `\'`, `\/`, `é`, `\u{1F600}`,
/// `\x41`, and the pairs `😀` of JSON. An escape that means
/// nothing stays as it is. None when there was nothing to change.
pub fn unescaped(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '\\' || i + 1 == chars.len() {
            out.push(c);
            i += 1;
            continue;
        }
        let next = chars[i + 1];
        let simple = match next {
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            '0' => Some('\0'),
            '\\' | '"' | '\'' | '/' => Some(next),
            _ => None,
        };
        if let Some(s) = simple {
            out.push(s);
            changed = true;
            i += 2;
            continue;
        }
        if let Some((value, used)) = code(&chars[i + 1..]) {
            // A pair of halves (`😀`) makes one character.
            let pair = (0xD800..0xDC00).contains(&value).then(|| {
                let rest = chars.get(i + 1 + used..)?;
                (rest.first() == Some(&'\\'))
                    .then(|| code(&rest[1..]))
                    .flatten()
                    .filter(|(low, _)| (0xDC00..0xE000).contains(low))
                    .map(|(low, more)| {
                        (
                            0x10000 + ((value - 0xD800) << 10) + (low - 0xDC00),
                            used + 1 + more,
                        )
                    })
            });
            let (value, used) = pair.flatten().unwrap_or((value, used));
            if let Some(ch) = char::from_u32(value) {
                out.push(ch);
                changed = true;
                i += 1 + used;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    changed.then_some(out)
}

/// The value of `u00e9`, `u{1F600}` or `x41` at the start of `rest`, and
/// how many characters it takes.
fn code(rest: &[char]) -> Option<(u32, usize)> {
    let hex = |from: usize, len: usize| -> Option<u32> {
        let digits: String = rest.get(from..from + len)?.iter().collect();
        digits
            .chars()
            .all(|c| c.is_ascii_hexdigit())
            .then(|| u32::from_str_radix(&digits, 16).ok())
            .flatten()
    };
    match rest.first()? {
        'u' if rest.get(1) == Some(&'{') => {
            let close = rest.iter().position(|c| *c == '}')?;
            (close > 2 && close <= 8)
                .then(|| hex(2, close - 2))
                .flatten()
                .map(|v| (v, close + 1))
        }
        'u' => hex(1, 4).map(|v| (v, 5)),
        'x' => hex(1, 2).map(|v| (v, 3)),
        _ => None,
    }
}

impl Workbench {
    /// Escapes, or unescapes, each selection.
    pub(crate) fn escape_string(&mut self, escape: bool) {
        let t = self.strings();
        let Some(d) = self.active_document() else {
            return;
        };
        if d.buffer.selections().iter().all(|s| s.is_empty()) {
            self.say(Level::Info, t.enc_select_first.to_owned());
            return;
        }
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let n = if escape {
            d.buffer.rewrite_selections(&|text| {
                let out = escaped(text);
                (out != text).then_some(out)
            })
        } else {
            d.buffer.rewrite_selections(&unescaped)
        };
        if n > 0 {
            d.view.scroll_to_caret = true;
            self.say(Level::Info, fill(t.esc_done, &[&n]));
        } else if !escape {
            self.say(Level::Info, t.esc_nothing.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_becomes_the_inside_of_a_string() {
        assert_eq!(
            escaped("Bonjour \"Nora\",\n\tC:\\temp\r\n"),
            "Bonjour \\\"Nora\\\",\\n\\tC:\\\\temp\\r\\n"
        );
        assert_eq!(escaped("l'été \u{1}"), "l'été \\u0001");
    }

    #[test]
    fn escapes_become_characters_again() {
        let text = "Bonjour \"Nora\",\n\tC:\\temp\r\n";
        assert_eq!(unescaped(&escaped(text)).unwrap(), text);
        assert_eq!(
            unescaped("caf\\u00e9 \\x41 \\u{1F600}").unwrap(),
            "café A 😀"
        );
        assert_eq!(unescaped("\\ud83d\\ude00 \\/").unwrap(), "😀 /");
        // Escapes that mean nothing stay; nothing to change gives None.
        assert_eq!(unescaped("\\q \\u12 \\"), None);
        assert_eq!(unescaped("plain text"), None);
        assert_eq!(unescaped("a\\qb\\n").unwrap(), "a\\qb\n");
    }
}
