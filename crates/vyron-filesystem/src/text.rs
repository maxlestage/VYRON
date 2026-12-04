//! From bytes to text, and back.
//!
//! In memory, the text of a document always has `\n` line endings; the file
//! keeps its own encoding and line endings, restored when it is saved.

use std::fmt;

/// How the characters of a file are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    /// UTF-8, the usual one.
    #[default]
    Utf8,
    /// UTF-8 starting with a byte order mark.
    Utf8Bom,
    /// UTF-16, little endian, with its byte order mark.
    Utf16Le,
    /// UTF-16, big endian, with its byte order mark.
    Utf16Be,
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
        })
    }
}

/// How the lines of a file end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    /// `\n`: Linux, macOS.
    Lf,
    /// `\r\n`: Windows.
    Crlf,
}

impl LineEnding {
    /// The usual line ending of this system.
    pub fn native() -> LineEnding {
        if cfg!(windows) {
            LineEnding::Crlf
        } else {
            LineEnding::Lf
        }
    }
}

impl fmt::Display for LineEnding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LineEnding::Lf => "LF",
            LineEnding::Crlf => "CRLF",
        })
    }
}

/// The text of a file, and how it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The text, with `\n` line endings.
    pub text: String,
    /// The encoding of the file.
    pub encoding: Encoding,
    /// The line endings of the file (the most frequent ones).
    pub line_ending: LineEnding,
    /// Whether some bytes were not valid and were replaced by `�`.
    pub lossy: bool,
}

/// The bytes are not text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binary;

/// How many bytes are looked at to tell a binary file.
const SNIFF: usize = 8192;

/// Reads bytes as text.
pub fn decode(bytes: &[u8]) -> Result<Decoded, Binary> {
    let (text, encoding, lossy) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let (text, lossy) = utf8(rest);
        (text, Encoding::Utf8Bom, lossy)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (text, lossy) = utf16(rest, u16::from_le_bytes);
        (text, Encoding::Utf16Le, lossy)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (text, lossy) = utf16(rest, u16::from_be_bytes);
        (text, Encoding::Utf16Be, lossy)
    } else {
        if bytes[..bytes.len().min(SNIFF)].contains(&0) {
            return Err(Binary);
        }
        let (text, lossy) = utf8(bytes);
        (text, Encoding::Utf8, lossy)
    };
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count() - crlf;
    let line_ending = if crlf > lf {
        LineEnding::Crlf
    } else if lf > 0 || crlf > 0 {
        LineEnding::Lf
    } else {
        LineEnding::native()
    };
    let text = if crlf > 0 {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    Ok(Decoded {
        text,
        encoding,
        line_ending,
        lossy,
    })
}

fn utf8(bytes: &[u8]) -> (String, bool) {
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_owned(), false),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), true),
    }
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> (String, bool) {
    let units = bytes
        .chunks(2)
        .map(|c| read([c[0], *c.get(1).unwrap_or(&0)]));
    let mut lossy = !bytes.len().is_multiple_of(2);
    let text = char::decode_utf16(units)
        .map(|r| {
            r.unwrap_or_else(|_| {
                lossy = true;
                char::REPLACEMENT_CHARACTER
            })
        })
        .collect();
    (text, lossy)
}

/// Writes text as bytes, in an encoding and with line endings.
pub fn encode(text: &str, encoding: Encoding, line_ending: LineEnding) -> Vec<u8> {
    let text = match line_ending {
        LineEnding::Lf => std::borrow::Cow::Borrowed(text),
        LineEnding::Crlf => std::borrow::Cow::Owned(text.replace('\n', "\r\n")),
    };
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect(),
        Encoding::Utf16Be => [0xFE, 0xFF]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
            .collect(),
    }
}

/// What the settings ask to do to a text before it is saved.
pub fn tidy(text: &str, trim_trailing_whitespace: bool, insert_final_newline: bool) -> String {
    let mut out = if trim_trailing_whitespace {
        text.split('\n')
            .map(|l| l.trim_end_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text.to_owned()
    };
    if insert_final_newline && !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_with_and_without_bom() {
        let d = decode("héllo\nworld".as_bytes()).unwrap();
        assert_eq!(d.text, "héllo\nworld");
        assert_eq!(d.encoding, Encoding::Utf8);
        assert_eq!(d.line_ending, LineEnding::Lf);
        assert!(!d.lossy);
        let d = decode(b"\xEF\xBB\xBFbom").unwrap();
        assert_eq!((d.text.as_str(), d.encoding), ("bom", Encoding::Utf8Bom));
    }

    #[test]
    fn crlf_becomes_lf_and_comes_back() {
        let d = decode(b"a\r\nb\r\nc\n").unwrap();
        assert_eq!(d.text, "a\nb\nc\n");
        assert_eq!(d.line_ending, LineEnding::Crlf);
        assert_eq!(
            encode(&d.text, d.encoding, d.line_ending),
            b"a\r\nb\r\nc\r\n"
        );
    }

    #[test]
    fn utf16_both_ways() {
        for encoding in [Encoding::Utf16Le, Encoding::Utf16Be] {
            let bytes = encode("été 😀\n", encoding, LineEnding::Lf);
            let d = decode(&bytes).unwrap();
            assert_eq!(d.text, "été 😀\n");
            assert_eq!(d.encoding, encoding);
            assert!(!d.lossy);
        }
    }

    #[test]
    fn binary_and_invalid_bytes() {
        assert_eq!(decode(b"\x89PNG\r\n\x1a\n\0\0\0"), Err(Binary));
        let d = decode(b"ok \xFF\xFE!").unwrap();
        assert!(d.lossy);
        assert!(d.text.contains('\u{FFFD}'));
    }

    #[test]
    fn tidies_before_saving() {
        assert_eq!(tidy("a  \nb\t\n", true, false), "a\nb\n");
        assert_eq!(tidy("a", false, true), "a\n");
        assert_eq!(tidy("", false, true), "");
        assert_eq!(tidy("a\n", false, true), "a\n");
    }
}
