//! The messages of the language servers and of the debuggers: a header that
//! gives the length (`Content-Length: 42`), an empty line, then JSON. Both
//! protocols (LSP and DAP) frame them the same way.

use serde_json::Value;
use std::io::{BufRead, Read, Write};

/// The largest message read: a longer one is skipped, unread.
pub const MAX_MESSAGE: usize = 128 << 20;
/// Past this length, a server is taken as broken: it is stopped.
const BROKEN_LENGTH: usize = 1 << 30;
/// The longest line of a header, and the most lines in a header.
const MAX_HEADER_LINE: u64 = 4096;
const MAX_HEADER_LINES: usize = 32;

/// One message, with its header.
pub fn frame(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// Writes a message with its header, without making it a text first: its
/// length is counted, then it is written as it is turned into JSON. A
/// message that carries a big file is never held twice in memory.
pub fn write_frame(out: &mut impl Write, message: &Value) -> std::io::Result<()> {
    /// Counts the bytes written to it, and keeps none.
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, message).map_err(std::io::Error::other)?;
    let mut out = std::io::BufWriter::new(out);
    write!(out, "Content-Length: {}\r\n\r\n", count.0)?;
    serde_json::to_writer(&mut out, message).map_err(std::io::Error::other)?;
    out.flush()
}

/// What was read from a stream of messages.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// A message.
    Message(Value),
    /// A body that is not JSON; the number of the request it answers, when
    /// it can be read in it.
    Invalid(Option<i64>),
    /// A message longer than [`MAX_MESSAGE`], skipped without being kept.
    TooLong(usize),
    /// The end of the stream, or a stream that is not the protocol any
    /// more (a header line too long, a length past a gigabyte).
    End,
}

/// Reads one header line, at most [`MAX_HEADER_LINE`] bytes; `None` at the
/// end of the stream or for a line too long.
fn header_line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take(MAX_HEADER_LINE)
        .read_until(b'\n', &mut line)
        .ok()?;
    if read == 0 || !line.ends_with(b"\n") {
        return None;
    }
    Some(String::from_utf8_lossy(&line).trim_end().to_owned())
}

/// The number of the request a broken body answers: the digits after
/// `"id":`, if any.
fn id_in(body: &[u8]) -> Option<i64> {
    let text = String::from_utf8_lossy(&body[..body.len().min(4096)]);
    let at = text.find("\"id\"")? + 4;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

/// Reads one frame: a message, a broken one, or the end. The memory used
/// is bounded, whatever comes.
pub fn read_frame(reader: &mut impl BufRead) -> Frame {
    loop {
        let mut length = None;
        let mut lines = 0;
        loop {
            let Some(line) = header_line(reader) else {
                return Frame::End;
            };
            if line.is_empty() {
                break;
            }
            lines += 1;
            if lines > MAX_HEADER_LINES {
                return Frame::End;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse::<usize>().ok();
            }
        }
        let Some(length) = length else {
            continue; // A header without a length: skipped.
        };
        if length > BROKEN_LENGTH {
            return Frame::End;
        }
        if length > MAX_MESSAGE {
            let skipped = std::io::copy(
                &mut reader.by_ref().take(length as u64),
                &mut std::io::sink(),
            );
            return match skipped {
                Ok(n) if n == length as u64 => Frame::TooLong(length),
                _ => Frame::End,
            };
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return Frame::End;
        }
        return match serde_json::from_slice(&body) {
            Ok(v) => Frame::Message(v),
            Err(_) => Frame::Invalid(id_in(&body)),
        };
    }
}

/// Reads one message; `None` at the end of the stream. Broken messages and
/// messages too long are skipped.
pub fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    loop {
        match read_frame(reader) {
            Frame::Message(v) => return Some(v),
            Frame::Invalid(_) | Frame::TooLong(_) => continue,
            Frame::End => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_frame_written_as_it_goes_is_the_same_as_one_made_first() {
        let m = json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen",
            "params": { "textDocument": { "text": "fn é() {}\n\"Nora Petit\"\t😀" } } });
        let mut written = Vec::new();
        write_frame(&mut written, &m).unwrap();
        assert_eq!(written, frame(&m));
        let mut reader = std::io::Cursor::new(written);
        assert_eq!(read_message(&mut reader), Some(m));
    }

    #[test]
    fn broken_frames_are_bounded() {
        let read = |bytes: &[u8]| read_frame(&mut std::io::Cursor::new(bytes.to_vec()));
        // Not JSON: the request it answers is found all the same.
        let body = r#"{"id": 12, "result": [1,"#;
        let broken = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        assert_eq!(read(broken.as_bytes()), Frame::Invalid(Some(12)));
        assert_eq!(read(b"Content-Length: 3\r\n\r\nabc"), Frame::Invalid(None));
        // A length past a gigabyte: the stream is not the protocol any more.
        assert_eq!(read(b"Content-Length: 100000000000\r\n\r\n{"), Frame::End);
        // A header line too long, or too many of them.
        let mut long = vec![b'X'; 10_000];
        long.extend(b"\r\n\r\n");
        assert_eq!(read(&long), Frame::End);
        assert_eq!(read(&b"A: b\r\n".repeat(40)), Frame::End);
        // A message too long is skipped, and the next one is read.
        let mut big = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE + 1).into_bytes();
        big.resize(big.len() + MAX_MESSAGE + 1, b' ');
        big.extend(frame(&json!({ "id": 1 })));
        let mut reader = std::io::Cursor::new(big);
        assert_eq!(read_frame(&mut reader), Frame::TooLong(MAX_MESSAGE + 1));
        assert_eq!(read_frame(&mut reader), Frame::Message(json!({ "id": 1 })));
    }
}
