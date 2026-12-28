//! The connection of the inspector of Node: a WebSocket, the little of it
//! that a client of this computer needs. No extension is asked for, so none
//! is used.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Error, Read, Result, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::process::{ChildStdin, ChildStdout};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The longest message read: a value that large is not one to look at.
const LONGEST: u64 = 256 * 1024 * 1024;

/// How long the connection may take.
const WITHIN: Duration = Duration::from_secs(10);

/// Where the inspector listens: `ws://127.0.0.1:41234/its-secret-name`. Only
/// on this computer.
pub(super) fn place(url: &str) -> Option<(SocketAddr, &str)> {
    let rest = url.strip_prefix("ws://")?;
    let (host, _) = rest.split_once('/')?;
    let at: SocketAddr = host.parse().ok()?;
    at.ip().is_loopback().then(|| (at, &rest[host.len()..]))
}

/// Where what is said goes.
enum End {
    Port(TcpStream),
    /// A program that hands it on, where the inspector is.
    Relay(ChildStdin),
    HungUp,
}

impl End {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        match self {
            End::Port(stream) => stream.write_all(bytes),
            End::Relay(input) => input.write_all(bytes).and_then(|()| input.flush()),
            End::HungUp => Err(std::io::ErrorKind::NotConnected.into()),
        }
    }
}

/// The end that writes.
pub(super) struct Writer(Arc<Mutex<End>>);

/// The end that reads.
pub(super) struct Reader {
    from: BufReader<Box<dyn Read + Send>>,
    to: Arc<Mutex<End>>,
}

fn write(to: &Mutex<End>, bytes: &[u8]) -> Result<()> {
    let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
    to.write(bytes)
}

fn invalid(what: &str) -> Error {
    Error::new(std::io::ErrorKind::InvalidData, what)
}

/// A number nobody foresees, for the masks that the protocol wants.
fn any() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// Connects to the inspector.
pub(super) fn connect(url: &str) -> Result<(Reader, Writer)> {
    let (stream, reader, writer) = on_port(url, WITHIN)?;
    stream.set_read_timeout(None)?;
    Ok((reader, writer))
}

/// Speaks to the inspector by a program that reaches it.
pub(super) fn through(
    url: &str,
    input: ChildStdin,
    output: ChildStdout,
) -> Result<(Reader, Writer)> {
    greet(url, End::Relay(input), Box::new(output))
}

/// The same, where each message that is read must come `within` this time.
pub(super) fn connect_within(url: &str, within: Duration) -> Result<(Reader, Writer)> {
    on_port(url, within).map(|(_, reader, writer)| (reader, writer))
}

fn elsewhere() -> Error {
    invalid("not an address of this computer")
}

fn on_port(url: &str, within: Duration) -> Result<(TcpStream, Reader, Writer)> {
    let (at, _) = place(url).ok_or_else(elsewhere)?;
    let stream = TcpStream::connect_timeout(&at, within)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(within))?;
    let (to, from) = (End::Port(stream.try_clone()?), stream.try_clone()?);
    let (reader, writer) = greet(url, to, Box::new(from))?;
    Ok((stream, reader, writer))
}

/// Has the inspector speak the protocol.
fn greet(url: &str, mut to: End, from: Box<dyn Read + Send>) -> Result<(Reader, Writer)> {
    let (at, path) = place(url).ok_or_else(elsewhere)?;
    // Sixteen bytes in base64: any letters do, the last one for two bits.
    let key = format!("{:016x}{:05x}A==", any(), any() & 0xf_ffff);
    let asked = format!(
        "GET {path} HTTP/1.1\r\nHost: {at}\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n"
    );
    to.write(asked.as_bytes())?;
    let mut from = BufReader::new(from);
    let mut first = true;
    loop {
        let mut line = String::new();
        if from.by_ref().take(8192).read_line(&mut line)? == 0 {
            return Err(invalid("the inspector hung up"));
        }
        if first && line.split(' ').nth(1) != Some("101") {
            return Err(invalid(line.trim()));
        }
        first = false;
        if line.trim().is_empty() {
            break;
        }
    }
    let to = Arc::new(Mutex::new(to));
    let writer = Writer(to.clone());
    Ok((Reader { from, to }, writer))
}

/// A whole message, or an answer to a ping, as a client writes it: masked.
fn framed(kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | kind];
    match bytes.len() {
        n @ 0..126 => out.push(0x80 | n as u8),
        n if n <= usize::from(u16::MAX) => {
            out.push(0x80 | 126);
            out.extend((n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend((n as u64).to_be_bytes());
        }
    }
    let mask = (any() as u32).to_be_bytes();
    out.extend(mask);
    out.extend(bytes.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
    out
}

impl Writer {
    /// Writes a message.
    pub(super) fn say(&mut self, text: &str) -> Result<()> {
        write(&self.0, &framed(1, text.as_bytes()))
    }

    /// Hangs up: Node lets its program end.
    pub(super) fn close(&mut self) {
        // 1000: all is well.
        let mut to = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = to.write(&framed(8, &1000u16.to_be_bytes()));
        // What hands it on hears the end of what it reads.
        if let End::Port(stream) = std::mem::replace(&mut *to, End::HungUp) {
            let _ = stream.shutdown(Shutdown::Write);
        }
    }
}

impl Reader {
    /// The next message; none once the inspector hung up.
    pub(super) fn next(&mut self) -> Option<String> {
        let mut whole = Vec::new();
        loop {
            let mut head = [0u8; 2];
            self.from.read_exact(&mut head).ok()?;
            let length = match head[1] & 0x7f {
                126 => {
                    let mut n = [0u8; 2];
                    self.from.read_exact(&mut n).ok()?;
                    u64::from(u16::from_be_bytes(n))
                }
                127 => {
                    let mut n = [0u8; 8];
                    self.from.read_exact(&mut n).ok()?;
                    u64::from_be_bytes(n)
                }
                n => u64::from(n),
            };
            // A server never masks.
            if head[1] & 0x80 != 0 || length + whole.len() as u64 > LONGEST {
                return None;
            }
            let mut bytes = vec![0u8; length as usize];
            self.from.read_exact(&mut bytes).ok()?;
            match head[0] & 0x0f {
                0..=2 => {
                    whole.append(&mut bytes);
                    if head[0] & 0x80 != 0 {
                        return Some(String::from_utf8_lossy(&whole).into_owned());
                    }
                }
                9 => write(&self.to, &framed(10, &bytes)).ok()?,
                8 => return None,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer_is_called() {
        let (at, path) = place("ws://127.0.0.1:41234/4b3c-86").unwrap();
        assert_eq!((at.port(), path), (41234, "/4b3c-86"));
        assert!(place("ws://[::1]:9229/a").is_some());
        assert!(place("ws://192.0.2.7:9229/a").is_none());
        assert!(place("ws://example.com:9229/a").is_none());
        assert!(place("http://127.0.0.1:9229/a").is_none());
    }

    #[test]
    fn a_message_goes_whole_whatever_its_length() {
        for length in [0, 5, 125, 126, 70_000] {
            let bytes: Vec<u8> = (0..length).map(|i| (i % 251) as u8).collect();
            let out = framed(1, &bytes);
            assert_eq!(out[0], 0x81);
            let start = match length {
                0..126 => 2,
                126..=65_535 => 4,
                _ => 10,
            };
            let mask = &out[start..start + 4];
            let read = out[start + 4..].iter().zip(mask.iter().cycle());
            assert_eq!(read.map(|(b, m)| b ^ m).collect::<Vec<_>>(), bytes);
        }
    }

    /// Cut in pieces by the server, with a ping in the middle.
    #[test]
    fn a_message_in_pieces_is_read_whole() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("ws://{}/name", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = BufReader::new(stream.try_clone().unwrap());
            let mut lines = asked.by_ref().lines().map_while(Result::ok);
            let first = lines.next().unwrap();
            while lines.next().is_some_and(|l| !l.is_empty()) {}
            stream
                .write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n")
                .unwrap();
            stream
                .write_all(b"\x01\x02ab\x89\x01p\x80\x02cd\x88\x00")
                .unwrap();
            let mut pong = [0u8; 7];
            asked.read_exact(&mut pong).unwrap();
            assert_eq!((pong[0], pong[6] ^ pong[2]), (0x8a, b'p'));
            first
        });
        let (mut reader, _writer) = connect(&url).unwrap();
        assert_eq!(reader.next().as_deref(), Some("abcd"));
        assert_eq!(reader.next(), None);
        assert_eq!(server.join().unwrap(), "GET /name HTTP/1.1");
    }
}
