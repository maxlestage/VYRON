//! A false download site on this computer, with the addresses and the
//! manners of the one VYRON is downloaded from: a list of releases, files
//! that are first sent elsewhere, and nothing for who does not say who asks.

use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// The most a request may weigh: they have no body.
const MOST_REQUEST: u64 = 64 << 10;
/// How long a program may take to say what it wants.
const PATIENCE: Duration = Duration::from_secs(60);

/// A version on the site.
#[derive(Debug)]
pub struct OnSale {
    /// Its version, without `v`.
    pub version: String,
    /// Its notes.
    pub notes: String,
    /// Its files, by their names.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl OnSale {
    /// The files of `folder`, with the manifest of those of `version`, which
    /// is written there and signed with `private`.
    pub fn signed(
        folder: &Path,
        version: &str,
        notes: &str,
        private: &str,
    ) -> Result<OnSale, String> {
        vyron_update::write_manifest(folder, version, private)?;
        let said = |e: std::io::Error| format!("{}: {e}", folder.display());
        let mut files = BTreeMap::new();
        for entry in std::fs::read_dir(folder).map_err(said)? {
            let entry = entry.map_err(said)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            files.insert(name, std::fs::read(entry.path()).map_err(said)?);
        }
        Ok(OnSale {
            version: version.to_owned(),
            notes: notes.to_owned(),
            files,
        })
    }
}

/// What the site holds, and what it was asked since.
#[derive(Default)]
struct Shelf {
    releases: Vec<Arc<OnSale>>,
    asked: Vec<String>,
}

/// The site. It closes when it is dropped.
pub struct Site {
    address: SocketAddr,
    shelf: Arc<Mutex<Shelf>>,
    closing: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Site {
    /// Opens an empty site, on a port the system chooses.
    pub fn open() -> std::io::Result<Site> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let shelf = Arc::new(Mutex::new(Shelf::default()));
        let closing = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let (shelf, closing) = (shelf.clone(), closing.clone());
            move || {
                for stream in listener.incoming().filter_map(Result::ok) {
                    if closing.load(Ordering::SeqCst) {
                        return;
                    }
                    let shelf = shelf.clone();
                    // A program that goes away in the middle is its choice.
                    std::thread::spawn(move || answer(stream, address, &shelf));
                }
            }
        });
        Ok(Site {
            address,
            shelf,
            closing,
            thread: Some(thread),
        })
    }

    /// `http://127.0.0.1:PORT`.
    pub fn address(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Puts these versions on the site, in place of what it had, and forgets
    /// what it was asked.
    pub fn put(&self, releases: Vec<OnSale>) {
        *lock(&self.shelf) = Shelf {
            releases: releases.into_iter().map(Arc::new).collect(),
            asked: Vec::new(),
        };
    }

    /// The paths asked since the last [`Site::put`], in order.
    pub fn asked(&self) -> Vec<String> {
        lock(&self.shelf).asked.clone()
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        // It waits for a program: this one wakes it up.
        if TcpStream::connect(self.address).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

fn lock(shelf: &Mutex<Shelf>) -> MutexGuard<'_, Shelf> {
    shelf.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads a request and answers it.
fn answer(mut stream: TcpStream, address: SocketAddr, shelf: &Mutex<Shelf>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut lines = BufReader::new((&stream).take(MOST_REQUEST)).lines();
    let first = lines.next().transpose()?.unwrap_or_default();
    let mut named = false;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        named |= line
            .split_once(':')
            .is_some_and(|(k, v)| k.eq_ignore_ascii_case("user-agent") && !v.trim().is_empty());
    }
    let path = match first.split(' ').collect::<Vec<_>>().as_slice() {
        ["GET", path, _] => *path,
        _ => return send(&mut stream, "404 Not Found", "", b""),
    };
    let releases = {
        let mut shelf = lock(shelf);
        shelf.asked.push(path.to_owned());
        shelf.releases.clone()
    };
    if !named {
        return send(&mut stream, "403 Forbidden", "", b"who asks?");
    }
    if path == "/releases" {
        let list: Vec<_> = releases.iter().map(|r| listed(r, address)).collect();
        let list = serde_json::Value::from(list).to_string();
        return send(&mut stream, "200 OK", "", list.as_bytes());
    }
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    let [place, tag, name] = parts.as_slice() else {
        return send(&mut stream, "404 Not Found", "", b"");
    };
    let release = releases.iter().find(|r| format!("v{}", r.version) == *tag);
    let file = release.and_then(|r| r.files.get(*name));
    match (*place, file) {
        ("download", Some(_)) => {
            let there = format!("Location: http://{address}/files/{tag}/{name}\r\n");
            send(&mut stream, "302 Found", &there, b"")
        }
        ("files", Some(bytes)) => send(&mut stream, "200 OK", "", bytes),
        _ => send(&mut stream, "404 Not Found", "", b""),
    }
}

/// A version, as the list says it.
fn listed(release: &OnSale, address: SocketAddr) -> serde_json::Value {
    let tag = format!("v{}", release.version);
    let assets: Vec<_> = release
        .files
        .iter()
        .map(|(name, bytes)| {
            json!({
                "name": name,
                "size": bytes.len(),
                "browser_download_url": format!("http://{address}/download/{tag}/{name}"),
            })
        })
        .collect();
    json!({
        "tag_name": tag,
        "draft": false,
        "prerelease": release.version.contains('-'),
        "html_url": format!("http://{address}/{tag}"),
        "body": release.notes,
        "published_at": "2026-12-23T10:00:00Z",
        "assets": assets,
    })
}

fn send(stream: &mut TcpStream, status: &str, header: &str, body: &[u8]) -> std::io::Result<()> {
    let size = body.len();
    let head =
        format!("HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n{header}\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}
