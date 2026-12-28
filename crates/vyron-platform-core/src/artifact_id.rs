//! Which file made by a project it is, or which group of files.

use std::fmt;
use std::str::FromStr;

/// The identity of what a project made: the print of its files, written as 64
/// hexadecimal digits.
///
/// The same files have the same identity on every computer, and one byte that
/// changes gives another. It tells nothing of who made them, and gives no
/// right.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArtifactId([u8; 32]);

impl ArtifactId {
    /// The one of this print.
    pub fn of(print: [u8; 32]) -> ArtifactId {
        ArtifactId(print)
    }

    /// Its first digits, enough for a person to tell it from the others.
    pub fn short(&self) -> String {
        let mut text = self.to_string();
        text.truncate(12);
        text
    }
}

impl fmt::Display for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ArtifactId({self})")
    }
}

impl FromStr for ArtifactId {
    type Err = crate::NotAnId;

    /// Only as it is written: files are named after it, so that nothing else
    /// may be read as one.
    fn from_str(text: &str) -> Result<ArtifactId, crate::NotAnId> {
        let digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        let digits: Option<Vec<u8>> = text.bytes().map(digit).collect();
        let digits = digits.filter(|d| d.len() == 64).ok_or(crate::NotAnId)?;
        let mut print = [0; 32];
        for (byte, two) in print.iter_mut().zip(digits.chunks(2)) {
            *byte = two[0] * 16 + two[1];
        }
        Ok(ArtifactId(print))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_read_only_as_it_is_written() {
        let mut print = [7; 32];
        print[0] = 0xab;
        let id = ArtifactId::of(print);
        let text = id.to_string();
        assert_eq!(text.parse(), Ok(id));
        assert_eq!(id.short(), &text[..12]);
        let upper = text.to_uppercase();
        for bad in ["", "ab", &text[1..], &upper, &format!("{text}0"), "../../x"] {
            assert!(bad.parse::<ArtifactId>().is_err(), "{bad}");
        }
    }
}
