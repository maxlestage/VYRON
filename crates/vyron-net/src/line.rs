//! A line that stays open: for what is told as it happens. An answer to a
//! question goes through [`Client`](crate::Client).
//!
//! It goes the same way as the questions do: through the proxy of the
//! environment when there is one, and with the certificates the system trusts.

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use rustls_platform_verifier::BuilderVerifierExt;
use std::io::{self, Error, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A line to a server.
pub struct Line(Way);

enum Way {
    Clear(TcpStream),
    Secure(Box<StreamOwned<ClientConnection, TcpStream>>),
}

/// Where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct To<'a> {
    /// The name of the server.
    pub host: &'a str,
    /// Its port.
    pub port: u16,
    /// Whether what is said is hidden on the way. In clear, only for a server
    /// on this computer.
    pub secure: bool,
}

impl Line {
    /// Opens it, within this time.
    pub fn open(to: To, within: Duration) -> io::Result<Line> {
        let start = Instant::now();
        let left = || {
            within
                .checked_sub(start.elapsed())
                .filter(|left| !left.is_zero())
                .ok_or_else(|| Error::from(ErrorKind::TimedOut))
        };
        let scheme = if to.secure { "https" } else { "http" };
        let host = to.host.trim_start_matches('[').trim_end_matches(']');
        let written = match host.contains(':') {
            true => format!("[{host}]"),
            false => host.to_owned(),
        };
        let uri = format!("{scheme}://{written}:{}/", to.port);
        let uri: ureq::http::Uri = uri
            .parse()
            .map_err(|_| Error::from(ErrorKind::InvalidInput))?;
        let proxy = ureq::Proxy::try_from_env()
            // A server on this computer is not behind a proxy.
            .filter(|proxy| to.secure && !proxy.is_no_proxy(&uri));
        let stream = match &proxy {
            None => dial(host, to.port, left)?,
            // The others (SOCKS, or a proxy in HTTPS) have words of their own.
            Some(proxy) if proxy.protocol() != ureq::ProxyProtocol::Http => {
                return Err(Error::from(ErrorKind::Unsupported));
            }
            Some(proxy) => {
                let mut stream = dial(proxy.host(), proxy.port(), left)?;
                stream.set_read_timeout(Some(left()?))?;
                stream.set_write_timeout(Some(left()?))?;
                through(&mut stream, proxy, &format!("{written}:{}", to.port))?;
                stream
            }
        };
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(left()?))?;
        stream.set_write_timeout(Some(Duration::from_secs(20)))?;
        if !to.secure {
            return Ok(Line(Way::Clear(stream)));
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(Error::other)?
            .with_platform_verifier()
            .map_err(Error::other)?
            .with_no_client_auth();
        let name = ServerName::try_from(host.to_owned())
            .map_err(|_| Error::from(ErrorKind::InvalidInput))?;
        let talk = ClientConnection::new(Arc::new(config), name).map_err(Error::other)?;
        let mut secure = StreamOwned::new(talk, stream);
        // The certificate is looked at now, and not at the first word.
        while secure.conn.is_handshaking() {
            left()?;
            whatever_interrupts(|| secure.conn.complete_io(&mut secure.sock))?;
        }
        Ok(Line(Way::Secure(Box::new(secure))))
    }

    /// How long a reading waits for something: [`ErrorKind::WouldBlock`] or
    /// [`ErrorKind::TimedOut`] then, and nothing is lost.
    pub fn wait(&self, at_most: Duration) -> io::Result<()> {
        let stream = match &self.0 {
            Way::Clear(stream) => stream,
            Way::Secure(secure) => &secure.sock,
        };
        stream.set_read_timeout(Some(at_most))
    }
}

/// Calls each address of a server until one answers.
fn dial(host: &str, port: u16, left: impl Fn() -> io::Result<Duration>) -> io::Result<TcpStream> {
    let mut last = Error::from(ErrorKind::NotFound);
    for at in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&at, left()?) {
            Ok(stream) => return Ok(stream),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Asks a proxy for the way to a server. Its password is in no error.
fn through(stream: &mut TcpStream, proxy: &ureq::Proxy, server: &str) -> io::Result<()> {
    let mut asked = format!("CONNECT {server} HTTP/1.1\r\nHost: {server}\r\n");
    if let Some(name) = proxy.username() {
        let both = format!("{name}:{}", proxy.password().unwrap_or_default());
        let both = base64(both.as_bytes());
        asked.push_str(&format!("Proxy-Authorization: Basic {both}\r\n"));
    }
    asked.push_str("\r\n");
    stream.write_all(asked.as_bytes())?;
    let mut said = Vec::new();
    let mut one = [0];
    // One byte at a time: what follows is already the server's.
    while !said.ends_with(b"\r\n\r\n") {
        if said.len() > 16 * 1024 || whatever_interrupts(|| stream.read(&mut one))? == 0 {
            return Err(Error::other("the proxy does not answer as one"));
        }
        said.push(one[0]);
    }
    let said = String::from_utf8_lossy(&said);
    match said.split(' ').nth(1) {
        Some("200") => Ok(()),
        _ => Err(Error::other("the proxy refuses the way to this server")),
    }
}

/// Three bytes in four letters, as a proxy reads a password.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let all = three.iter().fold(0u32, |all, b| all << 8 | u32::from(*b));
        let all = all << (8 * (3 - three.len()));
        for place in 0..4 {
            match place <= three.len() {
                true => text.push(LETTERS[(all >> (18 - 6 * place)) as usize & 63] as char),
                false => text.push('='),
            }
        }
    }
    text
}

/// Does it again when the system interrupted it, as it does when the computer
/// wakes up: nothing was lost, and the line is as good as before.
fn whatever_interrupts<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match work() {
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            done => return done,
        }
    }
}

impl Read for Line {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        whatever_interrupts(|| match &mut self.0 {
            Way::Clear(stream) => stream.read(to),
            Way::Secure(secure) => secure.read(to),
        })
    }
}

impl Write for Line {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        whatever_interrupts(|| match &mut self.0 {
            Way::Clear(stream) => stream.write(from),
            Way::Secure(secure) => secure.write(from),
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        whatever_interrupts(|| match &mut self.0 {
            Way::Clear(stream) => stream.flush(),
            Way::Secure(secure) => secure.flush(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn letters_for_a_proxy() {
        for (bytes, text) in [
            ("", ""),
            ("a", "YQ=="),
            ("ab", "YWI="),
            ("nora:x!", "bm9yYTp4IQ=="),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }

    /// A computer that wakes up interrupts what it was reading: it is read
    /// again, and only that.
    #[test]
    fn what_the_system_interrupts_is_done_again() {
        let mut left = vec![
            Err(ErrorKind::TimedOut.into()),
            Ok(7),
            Err(ErrorKind::Interrupted.into()),
            Err(ErrorKind::Interrupted.into()),
        ];
        let mut read = || whatever_interrupts(|| left.pop().unwrap_or(Ok(0)));
        assert_eq!(read().unwrap(), 7);
        assert_eq!(read().unwrap_err().kind(), ErrorKind::TimedOut);
        assert_eq!(read().unwrap(), 0);
    }

    #[test]
    fn a_line_in_clear_waits_without_losing_anything() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = [0; 5];
            stream.read_exact(&mut asked).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            stream.write_all(&asked).unwrap();
        });
        let to = To {
            host: "127.0.0.1",
            port,
            secure: false,
        };
        let mut line = Line::open(to, Duration::from_secs(10)).unwrap();
        line.write_all(b"hello").unwrap();
        line.wait(Duration::from_millis(20)).unwrap();
        let mut buffer = [0; 16];
        let quiet = line.read(&mut buffer).unwrap_err().kind();
        assert!(matches!(quiet, ErrorKind::WouldBlock | ErrorKind::TimedOut));
        line.wait(Duration::from_secs(10)).unwrap();
        line.read_exact(&mut buffer[..5]).unwrap();
        assert_eq!(&buffer[..5], b"hello");
        server.join().unwrap();
    }

    /// The way through a proxy is asked for as proxies read it, and what comes
    /// after its answer is left for the line.
    #[test]
    fn a_proxy_is_asked_for_the_way() {
        for (answer, good) in [
            (
                "HTTP/1.1 200 Connection established\r\nVia: x\r\n\r\n",
                true,
            ),
            ("HTTP/1.1 407 Proxy Authentication Required\r\n\r\n", false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut asked = Vec::new();
                let mut one = [0];
                while !asked.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut one).unwrap();
                    asked.push(one[0]);
                }
                stream.write_all(answer.as_bytes()).unwrap();
                stream.write_all(b"after").unwrap();
                String::from_utf8(asked).unwrap()
            });
            let proxy = ureq::Proxy::new(&format!("http://nora:x!@{at}")).unwrap();
            let mut stream = TcpStream::connect(at).unwrap();
            let done = through(&mut stream, &proxy, "team.example.com:443");
            assert_eq!(done.is_ok(), good);
            if good {
                let mut after = [0; 5];
                stream.read_exact(&mut after).unwrap();
                assert_eq!(&after, b"after");
            } else {
                assert!(!done.unwrap_err().to_string().contains("x!"));
            }
            let asked = server.join().unwrap();
            assert!(
                asked.starts_with("CONNECT team.example.com:443 HTTP/1.1\r\n"),
                "{asked}"
            );
            assert!(asked.contains("Proxy-Authorization: Basic bm9yYTp4IQ==\r\n"));
        }
    }

    #[test]
    fn nobody_there_is_said_in_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let to = |port, secure| To {
            host: "127.0.0.1",
            port,
            secure,
        };
        // It takes the call, and never says a word.
        let start = Instant::now();
        assert!(Line::open(to(port, true), Duration::from_millis(300)).is_err());
        assert!(start.elapsed() < Duration::from_secs(10));
        drop(listener);
        assert!(Line::open(to(port, false), Duration::from_secs(5)).is_err());
    }
}
