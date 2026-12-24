//! A storage for large files: the other server a host sends to. It answers
//! several requests at once, and keeps all that it receives.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What it answers to a request.
pub enum Reply {
    Whole(Vec<u8>),
    /// This, then nothing more until the other one leaves.
    Stalls(Vec<u8>),
}

type Answer = dyn Fn(&str) -> Reply + Send + Sync;

struct Shared {
    answer: Mutex<Arc<Answer>>,
    seen: Mutex<Vec<String>>,
    over: AtomicBool,
}

pub struct Files {
    pub address: SocketAddr,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Files {
    pub fn new() -> Files {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let shared = Arc::new(Shared {
            answer: Mutex::new(Arc::new(|_| Reply::Whole(http(404, "", b"")))),
            seen: Mutex::default(),
            over: AtomicBool::new(false),
        });
        let address = listener.local_addr().unwrap();
        let with = shared.clone();
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if with.over.load(Ordering::SeqCst) {
                    break;
                }
                let (stream, with) = (stream.unwrap(), with.clone());
                std::thread::spawn(move || {
                    let _ = one(&with, stream);
                });
            }
        });
        Files {
            address,
            shared,
            thread: Some(thread),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}/{path}", self.address)
    }

    /// `answer` is given each request: its head, then its body.
    pub fn set(&self, answer: impl Fn(&str) -> Reply + Send + Sync + 'static) {
        *self.shared.answer.lock().unwrap() = Arc::new(answer);
    }

    /// Always the same answer.
    pub fn gives(&self, answer: Vec<u8>) {
        self.set(move |_| Reply::Whole(answer.clone()));
    }

    pub fn seen(&self) -> Vec<String> {
        self.shared.seen.lock().unwrap().clone()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A whole answer. `more` is other headers, each with its end of line.
pub fn http(status: u16, more: &str, body: &[u8]) -> Vec<u8> {
    let size = body.len();
    let head = format!("HTTP/1.1 {status} Status\r\nContent-Length: {size}\r\n");
    let mut out = format!("{head}Connection: close\r\n{more}\r\n").into_bytes();
    out.extend(body);
    out
}

fn one(shared: &Shared, mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let (mut request, mut size) = (String::new(), 0);
    loop {
        let start = request.len();
        reader.read_line(&mut request)?;
        let line = request[start..].trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            size = value.trim().parse().unwrap();
        }
    }
    if request.trim().is_empty() {
        return Ok(());
    }
    let mut body = vec![0; size];
    reader.read_exact(&mut body)?;
    request.push_str(&String::from_utf8_lossy(&body));
    shared.seen.lock().unwrap().push(request.clone());
    let answer = shared.answer.lock().unwrap().clone();
    match answer(&request) {
        Reply::Whole(all) => {
            stream.write_all(&all)?;
            // Closed at once, Windows can drop what is still on its way.
            stream.shutdown(Shutdown::Write)?;
        }
        Reply::Stalls(first) => stream.write_all(&first)?,
    }
    let _ = std::io::copy(&mut reader, &mut std::io::sink());
    Ok(())
}
