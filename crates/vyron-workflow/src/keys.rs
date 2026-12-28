//! The keys a step is given, and how they are kept out of what it says.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use std::collections::BTreeMap;
use vyron_security::secrets::DOTS;

/// The keys the person gives to a run, by the name of their variable. They
/// are never written: no `Debug` shows them, and what the steps say of them
/// is masked.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Keys(BTreeMap<String, String>);

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

impl FromIterator<(String, String)> for Keys {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(all: I) -> Keys {
        let given = |(_, key): &(String, String)| !key.is_empty();
        Keys(all.into_iter().filter(given).collect())
    }
}

impl Keys {
    /// The key of this name.
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// The first of these that is not there.
    pub fn lacks<'a>(&self, names: &'a [String]) -> Option<&'a String> {
        names.iter().find(|name| !self.0.contains_key(*name))
    }

    /// What hides them in the words of a step: all of them, for a step can
    /// read what another one left in a file.
    pub(crate) fn veil(&self) -> Veil {
        let mut all: Vec<String> = self.0.values().flat_map(|key| shapes(key)).collect();
        // The longest first: one that holds another is hidden whole.
        all.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        all.dedup();
        Veil {
            shapes: all.into_iter().map(String::into_bytes).collect(),
            waits: Vec::new(),
        }
    }
}

/// The shortest text looked for besides the key itself: a shorter one is
/// found everywhere by chance.
const SHORT: usize = 6;

/// The ways a key shows in what a program writes: as it is, line by line,
/// and as the usual programs write it in an address, in JSON, or in base64.
fn shapes(key: &str) -> Vec<String> {
    let mut all = vec![key.to_owned()];
    let mut add = |text: String| {
        if text.len() >= SHORT {
            all.push(text);
        }
    };
    for part in key.lines().map(str::trim).chain([key]) {
        add(part.to_owned());
        let quoted = serde_json::to_string(part).unwrap_or_default();
        add(quoted.trim_matches('"').to_owned());
        add(in_an_address(part, false));
        add(in_an_address(part, true));
    }
    if key.len() >= SHORT {
        // What comes before it (`name:key`) moves the letters: three ways.
        for before in 0..3 {
            let mut bytes = vec![0; before];
            bytes.extend_from_slice(key.as_bytes());
            // The first and the last letters hold something else too.
            let from = (before * 8).div_ceil(6);
            let to = bytes.len() * 8 / 6;
            for text in [
                STANDARD_NO_PAD.encode(&bytes),
                URL_SAFE_NO_PAD.encode(&bytes),
            ] {
                add(text.get(from..to).unwrap_or_default().to_owned());
            }
        }
    }
    all
}

/// The key as an address holds it; `low`: with small letters, as some do.
fn in_an_address(key: &str, low: bool) -> String {
    let mut said = String::new();
    for byte in key.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            said.push(char::from(byte));
        } else if low {
            said.push_str(&format!("%{byte:02x}"));
        } else {
            said.push_str(&format!("%{byte:02X}"));
        }
    }
    said
}

/// Hides the keys in what a command writes.
pub(crate) struct Veil {
    /// What to hide, the longest first.
    shapes: Vec<Vec<u8>>,
    /// The end of a line that came in pieces: a key may be cut there.
    waits: Vec<u8>,
}

impl Veil {
    /// A line, or a piece of one, with its keys hidden; what is not said yet
    /// comes with the next piece.
    pub(crate) fn hides(&mut self, line: &[u8]) -> Option<String> {
        if self.shapes.is_empty() {
            return Some(String::from_utf8_lossy(line).into_owned());
        }
        self.waits.extend_from_slice(line);
        let whole = line.ends_with(b"\n");
        self.gives(whole)
    }

    /// What was not said yet.
    pub(crate) fn rest(&mut self) -> Option<String> {
        self.gives(true).filter(|text| !text.is_empty())
    }

    fn gives(&mut self, whole: bool) -> Option<String> {
        let text = std::mem::take(&mut self.waits);
        let longest = self.shapes.first().map_or(0, Vec::len);
        let mut end = match whole {
            true => text.len(),
            false => text.len().saturating_sub(longest),
        };
        let (mut said, mut at, mut kept) = (Vec::new(), 0, 0);
        while at < end {
            let here = |shape: &&Vec<u8>| text[at..].starts_with(shape);
            match self.shapes.iter().find(here) {
                Some(shape) => {
                    said.extend_from_slice(&text[kept..at]);
                    said.extend_from_slice(DOTS.as_bytes());
                    at += shape.len();
                    kept = at;
                    end = end.max(at);
                }
                None => at += 1,
            }
        }
        // Not in the middle of a letter.
        while !whole && end > kept && text.get(end).is_some_and(|b| b & 0xC0 == 0x80) {
            end -= 1;
        }
        said.extend_from_slice(&text[kept..end]);
        self.waits = text[end..].to_vec();
        (!said.is_empty()).then(|| String::from_utf8_lossy(&said).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "zq7/Rk+92\"é mX";

    fn veil() -> Veil {
        Keys::from_iter([("K".to_owned(), KEY.to_owned())]).veil()
    }

    #[test]
    fn a_key_is_hidden_however_it_is_written() {
        let encoded = |before: &str| STANDARD_NO_PAD.encode(format!("{before}{KEY}"));
        let all = [
            KEY.to_owned(),
            serde_json::to_string(KEY).unwrap(),
            in_an_address(KEY, true),
            in_an_address(KEY, false),
            encoded(""),
            encoded("a"),
            encoded("me:"),
            encoded("nora:"),
        ];
        for text in all {
            let said = veil().hides(format!("<{text}>\n").as_bytes()).unwrap();
            assert!(said.contains(DOTS), "{text} is said as {said}");
            // At most the two letters shared with what is around it.
            assert!(said.chars().count() < 18, "{text} is said as {said}");
        }
        assert_eq!(veil().hides(b"nothing here\n").unwrap(), "nothing here\n");
    }

    #[test]
    fn a_key_of_several_lines_is_hidden_line_by_line() {
        let key = "BEGIN of it\nqwertyuiop\nEND of it";
        let mut veil = Keys::from_iter([("K".to_owned(), key.to_owned())]).veil();
        assert_eq!(veil.hides(b"  qwertyuiop\r\n").unwrap(), "  ••••\r\n");
    }

    #[test]
    fn a_key_cut_between_two_pieces_is_hidden_too() {
        let text = format!("before {KEY} after é");
        for cut in 0..=text.len() {
            let mut veil = veil();
            let mut said = String::new();
            for piece in [&text.as_bytes()[..cut], &text.as_bytes()[cut..]] {
                said.extend(veil.hides(piece));
            }
            said.extend(veil.rest());
            assert_eq!(said, "before •••• after é", "cut at {cut}");
        }
    }

    #[test]
    fn the_keys_are_never_shown() {
        let keys = Keys::from_iter([
            ("K".to_owned(), KEY.to_owned()),
            ("E".to_owned(), String::new()),
        ]);
        assert_eq!(format!("{keys:?}"), "{\"K\"}");
        assert_eq!(keys.lacks(&["K".into(), "E".into()]), Some(&"E".to_owned()));
    }
}
