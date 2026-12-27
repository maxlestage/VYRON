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
    /// An encoding older than Unicode, one byte or a few for each
    /// character: Windows-1252, Shift_JIS, GBK…
    Legacy(&'static encoding_rs::Encoding),
}

/// The encodings older than Unicode a file can be reopened or saved in,
/// the most used first in each part of the world.
pub const LEGACY: [&encoding_rs::Encoding; 26] = [
    encoding_rs::WINDOWS_1252,
    encoding_rs::ISO_8859_15,
    encoding_rs::MACINTOSH,
    encoding_rs::WINDOWS_1250,
    encoding_rs::ISO_8859_2,
    encoding_rs::WINDOWS_1251,
    encoding_rs::KOI8_R,
    encoding_rs::KOI8_U,
    encoding_rs::IBM866,
    encoding_rs::ISO_8859_5,
    encoding_rs::WINDOWS_1253,
    encoding_rs::ISO_8859_7,
    encoding_rs::WINDOWS_1254,
    encoding_rs::WINDOWS_1257,
    encoding_rs::ISO_8859_4,
    encoding_rs::WINDOWS_1255,
    encoding_rs::WINDOWS_1256,
    encoding_rs::WINDOWS_1258,
    encoding_rs::WINDOWS_874,
    encoding_rs::SHIFT_JIS,
    encoding_rs::EUC_JP,
    encoding_rs::GBK,
    encoding_rs::GB18030,
    encoding_rs::BIG5,
    encoding_rs::EUC_KR,
    encoding_rs::ISO_8859_6,
];

impl Encoding {
    /// Every encoding a file can be reopened or saved in: the four of
    /// Unicode, then the older ones.
    pub fn all() -> Vec<Encoding> {
        [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ]
        .into_iter()
        .chain(LEGACY.into_iter().map(Encoding::Legacy))
        .collect()
    }

    /// Whether it writes every character there is (one of Unicode).
    pub fn is_unicode(self) -> bool {
        !matches!(self, Encoding::Legacy(_))
    }
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Legacy(e) => return f.write_str(&legacy_name(e)),
        })
    }
}

/// The name of an older encoding as people write it: "Windows-1252",
/// "GB18030", "Shift_JIS".
fn legacy_name(e: &'static encoding_rs::Encoding) -> String {
    let name = e.name();
    if let Some(rest) = name.strip_prefix("windows-") {
        format!("Windows-{rest}")
    } else if name == "gb18030" {
        "GB18030".to_owned()
    } else if name == "macintosh" {
        "Mac Roman".to_owned()
    } else {
        name.to_owned()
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

/// Reads bytes as text, its encoding found from its byte order mark or,
/// with none, from the bytes themselves.
pub fn decode(bytes: &[u8]) -> Result<Decoded, Binary> {
    match bom(bytes) {
        Some(encoding) => Ok(decode_as(bytes, encoding)),
        None if bytes[..bytes.len().min(SNIFF)].contains(&0) => Err(Binary),
        None => Ok(decode_as(bytes, guess(bytes))),
    }
}

/// The text of an old version of a file, whatever it is: a version is read
/// by itself, for the file may have changed its encoding since.
pub fn text_of(bytes: &[u8]) -> String {
    match decode(bytes) {
        Ok(read) => read.text,
        Err(Binary) => decode_as(bytes, Encoding::Utf8).text,
    }
}

/// As [`decode`], each line with the ending it has: who changes some lines
/// writes the others as they were (with `LineEnding::Lf`, that adds nothing).
/// The ending given is the one of most lines, for those that are added.
pub fn decode_as_is(bytes: &[u8]) -> Result<Decoded, Binary> {
    let mut read = decode(bytes)?;
    read.text = characters(bytes, read.encoding).0;
    Ok(read)
}

/// The encoding a byte order mark at the start of the bytes names.
fn bom(bytes: &[u8]) -> Option<Encoding> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Some(Encoding::Utf8Bom)
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        Some(Encoding::Utf16Le)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        Some(Encoding::Utf16Be)
    } else {
        None
    }
}

/// The encoding the bytes are most likely written in. UTF-8 when they are
/// UTF-8, or nearly (a stray byte in a file of accents stays a mistake to
/// see, not a reason to read every accent wrong); else the older encoding
/// their letters fit best.
pub fn guess(bytes: &[u8]) -> Encoding {
    if let Some(encoding) = bom(bytes) {
        return encoding;
    }
    let (mut valid, mut invalid) = (0usize, 0usize);
    for chunk in bytes.utf8_chunks() {
        valid += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        invalid += usize::from(!chunk.invalid().is_empty());
    }
    if invalid == 0 || valid > invalid {
        return Encoding::Utf8;
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    match detector.guess(None, chardetng::Utf8Detection::Deny) {
        e if e == encoding_rs::UTF_8 => Encoding::Utf8,
        e => Encoding::Legacy(e),
    }
}

/// Reads bytes as text in the encoding asked, whatever they are; a byte
/// order mark of that encoding is left out.
pub fn decode_as(bytes: &[u8], encoding: Encoding) -> Decoded {
    let (text, lossy) = characters(bytes, encoding);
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
    Decoded {
        text,
        encoding,
        line_ending,
        lossy,
    }
}

/// The characters of a file, with its own line endings and without its byte
/// order mark; whether some bytes were not valid.
pub fn characters(bytes: &[u8], encoding: Encoding) -> (String, bool) {
    match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => {
            utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes))
        }
        Encoding::Utf16Le => utf16(
            bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes),
            u16::from_le_bytes,
        ),
        Encoding::Utf16Be => utf16(
            bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes),
            u16::from_be_bytes,
        ),
        Encoding::Legacy(e) => {
            let (text, errors) = e.decode_without_bom_handling(bytes);
            (text.into_owned(), errors)
        }
    }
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
        Encoding::Legacy(e) => e.encode(&text).0.into_owned(),
    }
}

/// The first character of the text the encoding cannot write, if any:
/// saved, it would become `&#…;`.
pub fn unwritable(text: &str, encoding: Encoding) -> Option<char> {
    let Encoding::Legacy(e) = encoding else {
        return None;
    };
    if !e.encode(text).2 {
        return None;
    }
    let mut buf = [0u8; 4];
    text.chars()
        .filter(|c| !c.is_ascii())
        .find(|c| e.encode(c.encode_utf8(&mut buf)).2)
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
        // Mostly UTF-8, one stray byte: still UTF-8, the byte marked.
        let mut bytes = "été à ok — fin ".as_bytes().to_vec();
        bytes.push(0xFF);
        let d = decode(&bytes).unwrap();
        assert_eq!(d.encoding, Encoding::Utf8);
        assert!(d.lossy);
        assert!(d.text.contains('\u{FFFD}'));
    }

    #[test]
    fn older_encodings_are_guessed_and_kept() {
        let latin = b"Le caf\xE9 est pr\xEAt, la for\xEAt \xE9t\xE9 comme l'\xE9l\xE8ve.\r\n";
        let d = decode(latin).unwrap();
        assert_eq!(d.encoding, Encoding::Legacy(encoding_rs::WINDOWS_1252));
        assert_eq!(d.encoding.to_string(), "Windows-1252");
        assert!(d.text.starts_with("Le café est prêt"));
        assert!(!d.lossy);
        assert_eq!(encode(&d.text, d.encoding, d.line_ending), latin);
        let japanese = encoding_rs::SHIFT_JIS
            .encode("日本語のテキストです。これはテストです。")
            .0;
        let d = decode(&japanese).unwrap();
        assert_eq!(d.encoding, Encoding::Legacy(encoding_rs::SHIFT_JIS));
        assert_eq!(d.text, "日本語のテキストです。これはテストです。");
    }

    #[test]
    fn reopened_and_saved_in_another_encoding() {
        let bytes = "Ça coûte 5 €\n".as_bytes();
        let d = decode_as(bytes, Encoding::Legacy(encoding_rs::WINDOWS_1252));
        assert_eq!(d.text, "Ã‡a coÃ»te 5 â‚¬\n");
        let d = decode_as(b"\xEF\xBB\xBFbom", Encoding::Utf8);
        assert_eq!(d.text, "bom");
        let latin = Encoding::Legacy(encoding_rs::WINDOWS_1252);
        assert_eq!(unwritable("Ça coûte 5 €", latin), None);
        assert_eq!(unwritable("Ça coûte 5 € 😀", latin), Some('😀'));
        assert_eq!(unwritable("😀", Encoding::Utf8), None);
        assert_eq!(encode("é€", latin, LineEnding::Lf), b"\xE9\x80");
        let all = Encoding::all();
        assert_eq!(all.len(), 30);
        assert!(all.iter().all(|e| !e.to_string().is_empty()));
        assert_eq!(
            Encoding::Legacy(encoding_rs::GB18030).to_string(),
            "GB18030"
        );
    }

    #[test]
    fn tidies_before_saving() {
        assert_eq!(tidy("a  \nb\t\n", true, false), "a\nb\n");
        assert_eq!(tidy("a", false, true), "a\n");
        assert_eq!(tidy("", false, true), "");
        assert_eq!(tidy("a\n", false, true), "a\n");
    }
}
