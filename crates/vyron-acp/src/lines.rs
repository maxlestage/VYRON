//! The messages of the protocol on a pipe: one JSON object a line. What is
//! read is bounded, whatever the agent writes.

use serde::de::{Deserialize, Deserializer, Visitor};
use serde_json::Value;
use std::fmt;
use std::io::{BufRead, Read};

/// The longest line read: past it, the agent is taken as broken.
pub const MAX_LINE: usize = 16 << 20;
/// The most marks of structure (braces, brackets, commas, colons) in a
/// message read whole: each stands for a piece in memory far larger than
/// itself.
pub const MAX_MARKS: usize = 200_000;
/// About how much memory goes with each.
const MARK_WEIGHT: usize = 256;
/// How much is kept, in characters, of a line that is only text.
pub const MAX_TEXT: usize = 500;

/// What was read from the output of an agent.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// A message, and about how much memory it takes, in bytes.
    Message(Value, usize),
    /// A message of more than [`MAX_MARKS`], as an agent writes when it gives
    /// a file number by number: only what it is about was read. With it,
    /// about how much memory it takes, in bytes.
    Heavy(Head, usize),
    /// A line that is not a message, shortened: a greeting, a warning.
    Text(String),
    /// A line longer than allowed: where the next one starts is not known.
    TooLarge,
    /// The end of the stream.
    End,
}

/// What a message is about, without its details.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Head {
    /// `None` without one; [`Value::Null`] is one.
    #[serde(default, deserialize_with = "number")]
    pub id: Option<Value>,
    /// What it asks or tells; `None` for an answer.
    pub method: Option<String>,
}

/// The number of a message, or its name; anything larger is an error.
fn number<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    struct Number;
    impl Visitor<'_> for Number {
        type Value = Value;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a number or a name")
        }
        fn visit_unit<E>(self) -> Result<Value, E> {
            Ok(Value::Null)
        }
        fn visit_i64<E>(self, id: i64) -> Result<Value, E> {
            Ok(id.into())
        }
        fn visit_u64<E>(self, id: u64) -> Result<Value, E> {
            Ok(id.into())
        }
        fn visit_str<E>(self, id: &str) -> Result<Value, E> {
            Ok(id.into())
        }
    }
    from.deserialize_any(Number).map(Some)
}

/// Reads a line of JSON, its halves of characters replaced if need be.
fn parse<T: for<'de> Deserialize<'de>>(line: &[u8]) -> Option<T> {
    let read = serde_json::from_slice(line).ok();
    read.or_else(|| serde_json::from_slice(&whole(line)?).ok())
}

/// A line of text to show: shortened, without control characters.
pub fn plain(line: &[u8]) -> String {
    // Four bytes a character at most, and one more to see it was longer.
    let line = &line[..line.len().min((MAX_TEXT + 1) * 4)];
    let text: String = String::from_utf8_lossy(line)
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    short(&text, MAX_TEXT)
}

/// The first `max` characters of a text, and an ellipsis if there were more.
pub fn short(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// Reads the next line that is not blank, of `max` bytes at most.
pub fn read_line(reader: &mut impl BufRead, max: usize) -> Line {
    loop {
        let mut line = Vec::new();
        let read = reader
            .by_ref()
            .take(max as u64 + 1)
            .read_until(b'\n', &mut line);
        if read.is_err() || line.is_empty() {
            return Line::End;
        }
        if line.len() > max && !line.ends_with(b"\n") {
            return Line::TooLarge;
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        return message(&line);
    }
}

/// Reads a whole message, wherever it came from: never [`Line::TooLarge`] nor
/// [`Line::End`].
pub fn message(line: &[u8]) -> Line {
    if line.trim_ascii_start().first() != Some(&b'{') {
        return Line::Text(plain(line));
    }
    let marks = marks(line);
    let read = if marks > MAX_MARKS {
        parse(line).map(|head| Line::Heavy(head, line.len()))
    } else {
        let weight = line.len() + marks * MARK_WEIGHT;
        parse(line).map(|message| Line::Message(message, weight))
    };
    read.unwrap_or_else(|| Line::Text(plain(line)))
}

/// How many marks of structure a line of JSON has, outside its texts.
fn marks(line: &[u8]) -> usize {
    let (mut marks, mut inside, mut escaped) = (0, false, false);
    for byte in line {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = inside,
            b'"' => inside = !inside,
            b'{' | b'[' | b',' | b':' if !inside => marks += 1,
            _ => {}
        }
    }
    marks
}

/// The same line without its halves of characters, `None` if it has none.
/// A program in JavaScript that cuts a text in the middle of an emoji writes
/// one, `\ud83d`, which is no text for anyone else: the whole message, a
/// question that waits for its answer, would be lost.
fn whole(line: &[u8]) -> Option<Vec<u8>> {
    let half = |at: usize| -> Option<u32> {
        let digits = line.get(at..at + 6)?.strip_prefix(b"\\u")?;
        let code = u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
        (0xd800..0xe000).contains(&code).then_some(code)
    };
    let mut out = line.to_vec();
    let (mut at, mut any) = (0, false);
    while at < line.len() {
        if line[at] != b'\\' {
            at += 1;
            continue;
        }
        match (half(at), half(at + 6)) {
            // The two halves of one character.
            (Some(..0xdc00), Some(0xdc00..)) => at += 12,
            (Some(_), _) => {
                out[at..at + 6].copy_from_slice(b"\\ufffd");
                any = true;
                at += 6;
            }
            // Another escape: what it escapes starts nothing.
            _ => at += 2,
        }
    }
    any.then_some(out)
}

/// Reads the next line of text, keeping its beginning only: the rest of a
/// long line is skipped, never held. `None` at the end of the stream.
pub fn read_text(reader: &mut impl BufRead) -> Option<String> {
    const KEPT: usize = (MAX_TEXT + 1) * 4;
    let mut line = Vec::new();
    let mut any = false;
    loop {
        let (used, ended) = match reader.fill_buf() {
            Ok([]) => break,
            Ok(bytes) => {
                any = true;
                let end = bytes.iter().position(|b| *b == b'\n');
                let part = &bytes[..end.unwrap_or(bytes.len())];
                let room = KEPT - line.len();
                line.extend_from_slice(&part[..part.len().min(room)]);
                (end.map_or(bytes.len(), |e| e + 1), end.is_some())
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        reader.consume(used);
        if ended {
            break;
        }
    }
    any.then(|| plain(&line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    #[test]
    fn messages_and_text_are_told_apart() {
        let mut input = Cursor::new(
            "Welcome\u{1b}[0m, Nora\n\n  \r\n{\"id\":1}\r\n[1,2]\n{\"half\": \n{\"id\":\"é\"}",
        );
        assert_eq!(
            read_line(&mut input, 99),
            Line::Text("Welcome[0m, Nora".into())
        );
        assert_eq!(
            read_line(&mut input, 99),
            Line::Message(json!({ "id": 1 }), 10 + 2 * MARK_WEIGHT)
        );
        assert_eq!(read_line(&mut input, 99), Line::Text("[1,2]".into()));
        assert_eq!(read_line(&mut input, 99), Line::Text("{\"half\":".into()));
        // The last line may lack its end.
        assert_eq!(
            read_line(&mut input, 99),
            Line::Message(json!({ "id": "é" }), 11 + 2 * MARK_WEIGHT)
        );
        assert_eq!(read_line(&mut input, 99), Line::End);
    }

    #[test]
    fn a_line_too_long_is_not_read_further() {
        // Exactly the most allowed, its end not counted.
        let mut input = Cursor::new("{\"a\":\"bc\"}\n{\"a\":\"bcd\"}\n");
        assert!(matches!(read_line(&mut input, 10), Line::Message(..)));
        assert_eq!(read_line(&mut input, 10), Line::TooLarge);
        assert_eq!(input.position(), 22, "it stopped at the limit");
        // Nesting that would exhaust the stack is only text.
        let deep = "[".repeat(100_000);
        let deep = format!("{{\"a\":{deep}");
        assert!(matches!(
            read_line(&mut Cursor::new(deep), MAX_LINE),
            Line::Text(_)
        ));
    }

    #[test]
    fn a_message_of_countless_pieces_is_not_built() {
        let of = |pieces: usize, start: &str| {
            let line = format!("{{\"a\":[{}0]{start}}}", "0,".repeat(pieces));
            read_line(&mut Cursor::new(line), MAX_LINE)
        };
        let Line::Message(message, weight) = of(MAX_MARKS - 3, "") else {
            panic!("not a message");
        };
        // What it takes, at least, whatever is counted for each piece.
        let pieces = message["a"].as_array().unwrap().len();
        assert!(weight >= pieces * size_of::<Value>(), "{weight}");
        // One more: only what it is about, half a character or not.
        let half = r#","b":"\ud83d""#;
        for (start, id, method) in [
            ("", None, None),
            (r#","id":null"#, Some(Value::Null), None),
            (r#","id":-7,"method":null"#, Some(json!(-7)), None),
            (r#","id":"é","method":"m""#, Some(json!("é")), Some("m")),
        ] {
            let method = method.map(str::to_owned);
            for more in ["", half] {
                let Line::Heavy(head, weight) = of(MAX_MARKS - 2, &format!("{start}{more}")) else {
                    panic!("{start}");
                };
                assert_eq!((head.id, head.method), (id.clone(), method.clone()));
                assert!(weight > MAX_MARKS);
            }
        }
        // Nor is it built as a number or a name.
        let list = format!(r#","id":[{}0]"#, "0,".repeat(9));
        assert!(matches!(of(MAX_MARKS, &list), Line::Text(_)));
        // What is inside a text is only text, quotes included.
        let text = "[{,:\\\"".repeat(MAX_MARKS);
        let line = json!({ "a": text }).to_string();
        let read = read_line(&mut Cursor::new(&line), MAX_LINE);
        let weight = line.len() + 2 * MARK_WEIGHT;
        assert_eq!(read, Line::Message(json!({ "a": text }), weight));
    }

    #[test]
    fn half_a_character_does_not_lose_the_message() {
        let read = |line: &str| match read_line(&mut Cursor::new(line), MAX_LINE) {
            Line::Message(message, _) => message["t"].as_str().unwrap().to_owned(),
            other => panic!("{other:?}"),
        };
        assert_eq!(read(r#"{"t":"cut \ud83d"}"#), "cut \u{fffd}");
        assert_eq!(
            read(r#"{"t":"\uDE00 and \ud83dx"}"#),
            "\u{fffd} and \u{fffd}x"
        );
        // Whole characters stay, beside a half or before one.
        assert_eq!(read(r#"{"t":"\ud83d\ude00\ud83d"}"#), "😀\u{fffd}");
        assert_eq!(read(r#"{"t":"\ud83d\ud83d\ude00"}"#), "\u{fffd}😀");
        // A backslash, then letters: nothing of the kind.
        assert_eq!(read(r#"{"t":"\\ud83d \ud83d"}"#), "\\ud83d \u{fffd}");
        assert_eq!(whole(br#"{"t":"\ud83d\ude00 \u00e9 \\ud83d"}"#), None);
        assert_eq!(whole(br"{\ud8"), None);
    }

    #[test]
    fn the_beginning_of_a_long_text_is_kept() {
        let long = "é".repeat(100_000);
        let mut input = Cursor::new(format!("{long}\nnext\n\nlast"));
        let first = read_text(&mut input).unwrap();
        assert_eq!(first, format!("{}…", "é".repeat(MAX_TEXT)));
        assert_eq!(read_text(&mut input).as_deref(), Some("next"));
        assert_eq!(read_text(&mut input).as_deref(), Some(""));
        assert_eq!(read_text(&mut input).as_deref(), Some("last"));
        assert_eq!(read_text(&mut input), None);
        assert_eq!(short("Nora", 4), "Nora");
        assert_eq!(short("Norah", 4), "Nora…");
    }
}
