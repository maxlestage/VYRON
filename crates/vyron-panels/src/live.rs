//! Live Preview: the pages of a folder served on this computer, and
//! reloaded in the browser as they are written.
//!
//! The server listens on `127.0.0.1` only and answers only to the names of
//! this computer (`127.0.0.1`, `localhost`), so a web page elsewhere cannot
//! read the project through it. It serves the files of its folder, never
//! above it, and the text of the files open with changes not saved yet: the
//! page follows what is typed. A short script added to each HTML page
//! listens on `/__vyron/live`; when only style sheets changed they are
//! swapped in place, without reloading the page.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use vyron_core::i18n::fill;
use vyron_filesystem::{Away, Changes, Entry};

/// Where the injected script listens.
const EVENTS: &str = "/__vyron/live";

/// The ports tried first, the habit of the web (then any free one).
const PORTS: std::ops::RangeInclusive<u16> = 5500..=5519;

/// The script added to each page.
const SCRIPT: &str = r#"<script>/* VYRON Live Preview */(()=>{const s=new EventSource("/__vyron/live");s.onmessage=e=>{if(e.data==="css"){for(const l of document.querySelectorAll('link[rel~="stylesheet"]')){try{const u=new URL(l.href);u.searchParams.set("vyron",Date.now());l.href=u.href}catch(_){}}}else location.reload()}})();</script>"#;

/// A file served, and how it was when it was.
#[derive(Default)]
struct State {
    /// Bumped at each change.
    version: u64,
    /// The last version that needs the whole page again (not only CSS).
    full: u64,
    /// The texts not saved yet, by file.
    texts: HashMap<PathBuf, String>,
    /// The files served, with their time of change on disk, to follow
    /// those changed by other programs (a build, a formatter).
    served: HashMap<PathBuf, Option<SystemTime>>,
    /// What is only online in its folder.
    online: Option<Online>,
    /// The files asked for that are only online, as their addresses write
    /// them.
    missing: BTreeSet<String>,
    /// Ended.
    stopped: bool,
}

/// What the server knows of the files that are only online.
#[derive(Clone)]
pub struct Online {
    /// Which ones they are.
    pub away: Arc<Away>,
    /// What the page says in place of one; `{}` is its path.
    pub words: String,
    /// Called when one is asked for, from the thread of the visit.
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

impl Online {
    /// Where the list writes the files of a folder served, or none for one
    /// that is not of the project. It reads the disk.
    fn base(&self, root: &Path) -> Option<PathBuf> {
        self.away.folder(root)
    }
}

/// The names a folder is shown by.
const INDEXES: [&str; 2] = ["index.html", "index.htm"];

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// The pages listening now.
    pages: AtomicUsize,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something changed in `paths`.
    fn bump(&self, state: &mut State, paths: &[&Path]) {
        state.version += 1;
        if !paths.iter().all(|p| is_css(p)) {
            state.full = state.version;
        }
        self.changed.notify_all();
    }

    /// The pages reload if one of these files served has another date on the
    /// disk, looked at now: another thread may have seen it already.
    fn look_again(&self, state: &mut State, files: Vec<PathBuf>) {
        let mut changed = Vec::new();
        for path in files {
            let now = modified(&path);
            match state.served.get_mut(&path) {
                Some(known) if *known != now => *known = now,
                _ => continue,
            }
            // A file with a text not saved yet shows that text, not the disk.
            if !state.texts.contains_key(&path) {
                changed.push(path);
            }
        }
        if !changed.is_empty() {
            let changed: Vec<&Path> = changed.iter().map(PathBuf::as_path).collect();
            self.bump(state, &changed);
        }
    }
}

/// A Live Preview running.
pub struct LiveServer {
    root: PathBuf,
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
}

impl LiveServer {
    /// Serves `root` on this computer.
    pub fn start(root: &Path) -> io::Result<LiveServer> {
        let root = std::fs::canonicalize(root)?;
        if !root.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not a folder"));
        }
        let listener = PORTS
            .filter_map(|p| TcpListener::bind(("127.0.0.1", p)).ok())
            .next()
            .map_or_else(|| TcpListener::bind(("127.0.0.1", 0)), Ok)?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            pages: AtomicUsize::new(0),
        });
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (shared, stop, root) = (shared.clone(), stop.clone(), root.clone());
            thread::Builder::new()
                .name("vyron-live".into())
                .spawn(move || accept(listener, &root, port, &shared, &stop))?;
        }
        {
            let (shared, stop) = (shared.clone(), stop.clone());
            thread::Builder::new()
                .name("vyron-live-watch".into())
                .spawn(move || watch(&shared, &stop))?;
        }
        Ok(LiveServer {
            root,
            port,
            shared,
            stop,
        })
    }

    /// The folder served.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Its address, `http://127.0.0.1:5500/`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// The address of a file of its folder, `None` for a file elsewhere.
    pub fn url_for(&self, path: &Path) -> Option<String> {
        let rel = self.relative(path)?;
        let parts: Vec<String> = rel
            .components()
            .map(|c| encode(&c.as_os_str().to_string_lossy()))
            .collect();
        Some(format!("{}{}", self.url(), parts.join("/")))
    }

    /// Whether `path` is in its folder.
    pub fn serves(&self, path: &Path) -> bool {
        self.relative(path).is_some()
    }

    fn relative(&self, path: &Path) -> Option<PathBuf> {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let rel = path.strip_prefix(&self.root).ok()?;
        Some(rel.components().map(|c| c.as_os_str()).collect())
    }

    /// The text of `path` as it is being written, not saved yet; the pages
    /// follow it.
    pub fn set_text(&self, path: &Path, text: String) {
        let Some(rel) = self.relative(path) else {
            return;
        };
        let full = self.root.join(rel);
        let mut state = self.shared.lock();
        if state.texts.get(&full) == Some(&text) {
            return;
        }
        state.texts.insert(full.clone(), text);
        self.shared.bump(&mut state, &[&full]);
    }

    /// `path` is saved with `text`: the file on disk is read again, and the
    /// pages reload only if they had not seen that text.
    pub fn saved(&self, path: &Path, text: &str) {
        let Some(rel) = self.relative(path) else {
            return;
        };
        let full = self.root.join(rel);
        let mut state = self.shared.lock();
        let seen = state.texts.remove(&full);
        let stamp = modified(&full);
        if let Some(at) = state.served.get_mut(&full) {
            *at = stamp;
        }
        if seen.as_deref() != Some(text) {
            self.shared.bump(&mut state, &[&full]);
        }
    }

    /// Files were written by VYRON: the pages show those they were given, at
    /// once and only once. The thread that follows the disk finds them known.
    pub fn changed(&self, changes: &Changes) {
        let mut state = self.shared.lock();
        let served = state.served.keys().filter(|p| changes.names(p));
        let named: Vec<PathBuf> = served.cloned().collect();
        self.shared.look_again(&mut state, named);
    }

    /// The text of `path` goes back to its file (closed without saving).
    pub fn forget(&self, path: &Path) {
        let Some(rel) = self.relative(path) else {
            return;
        };
        let full = self.root.join(rel);
        let mut state = self.shared.lock();
        if state.texts.remove(&full).is_some() {
            self.shared.bump(&mut state, &[&full]);
        }
    }

    /// What is only online now. The pages that asked for a file that came
    /// since are loaded again.
    pub fn set_online(&self, online: Option<Online>) {
        let mut state = self.shared.lock();
        let same = match (&state.online, &online) {
            (Some(a), Some(b)) => Arc::ptr_eq(&a.away, &b.away) && a.words == b.words,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        state.online = online;
        if !std::mem::take(&mut state.missing).is_empty() {
            // They say again what they still miss.
            self.shared.bump(&mut state, &[&self.root]);
        }
    }

    /// The files its pages asked for that are only online, relative to its
    /// folder, with `/` between the names.
    pub fn missing(&self) -> Vec<String> {
        self.shared.lock().missing.iter().cloned().collect()
    }

    /// The pages open on it now.
    pub fn pages(&self) -> usize {
        self.shared.pages.load(Ordering::Relaxed)
    }

    /// How many times the pages were told to change.
    pub fn version(&self) -> u64 {
        self.shared.lock().version
    }
}

impl Drop for LiveServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.shared.lock().stopped = true;
        self.shared.changed.notify_all();
    }
}

/// Takes the visits, one thread each.
fn accept(listener: TcpListener, root: &Path, port: u16, shared: &Arc<Shared>, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let (root, shared) = (root.to_path_buf(), shared.clone());
                let _ = thread::Builder::new()
                    .name("vyron-live-page".into())
                    .spawn(move || {
                        let line = stream.try_clone();
                        let _ = answer(stream, &root, port, &shared);
                        if let Ok(line) = line {
                            hang_up(line);
                        }
                    });
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Ends a visit once the page has read its answer. Closed at once, with
/// something of the request not read yet, the line would be cut and the answer
/// lost: Windows does it.
fn hang_up(mut line: TcpStream) {
    if line.shutdown(Shutdown::Write).is_err()
        || line.set_read_timeout(Some(Duration::from_secs(2))).is_err()
    {
        return;
    }
    let until = Instant::now() + Duration::from_secs(5);
    let mut rest = [0; 4096];
    while Instant::now() < until && line.read(&mut rest).is_ok_and(|n| n > 0) {}
}

/// Follows the files served that other programs change.
fn watch(shared: &Shared, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(400));
        let files: Vec<(PathBuf, Option<SystemTime>)> = shared
            .lock()
            .served
            .iter()
            .map(|(p, t)| (p.clone(), *t))
            .collect();
        // Out of the lock: a disk may be slow, and the pages wait for it.
        let changed = files.into_iter().filter(|(p, was)| modified(p) != *was);
        let changed: Vec<PathBuf> = changed.map(|(p, _)| p).collect();
        if !changed.is_empty() {
            shared.look_again(&mut shared.lock(), changed);
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn is_css(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("css"))
}

/// One visit.
fn answer(stream: TcpStream, root: &Path, port: u16, shared: &Shared) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.by_ref().take(8192).read_line(&mut first)?;
    let mut host = None;
    let mut size = first.len();
    loop {
        let mut line = String::new();
        let n = reader.by_ref().take(8192).read_line(&mut line)?;
        size += n;
        if n == 0 || line.trim().is_empty() || size > 64 * 1024 {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("host")
        {
            host = Some(value.trim().to_ascii_lowercase());
        }
    }
    let mut out = stream;
    let mut words = first.split_whitespace();
    let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    // Only the names of this computer: a page of another site that made
    // its name point here (DNS rebinding) is refused.
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !host.as_ref().is_some_and(|h| allowed.contains(h)) {
        return reply(
            &mut out,
            403,
            "text/plain; charset=utf-8",
            b"Forbidden",
            false,
        );
    }
    let head = method == "HEAD";
    if method != "GET" && !head {
        return reply(
            &mut out,
            405,
            "text/plain; charset=utf-8",
            b"Method Not Allowed",
            head,
        );
    }
    let path = target.split(['?', '#']).next().unwrap_or("/");
    if path == EVENTS {
        return events(&mut out, shared);
    }
    let Some(rel) = decode(path).and_then(|p| safe(&p)) else {
        return reply(
            &mut out,
            400,
            "text/plain; charset=utf-8",
            b"Bad Request",
            head,
        );
    };
    // `.env`, `.git/config`: what is hidden is never served, as if it were
    // not there; any program of this computer can read this address.
    if hidden(&rel) {
        let page = inject(&not_found(path));
        return reply(
            &mut out,
            404,
            "text/html; charset=utf-8",
            page.as_bytes(),
            head,
        );
    }
    let mut file = root.join(&rel);
    let online = shared.lock().online.clone();
    // Its place as the list writes it: the folder served is followed through
    // the links.
    let listed = online.and_then(|online| {
        let place = online.base(root)?.join(&rel);
        Some((online, place))
    });
    let folder_online = listed
        .as_ref()
        .is_some_and(|(online, place)| online.away.count_under(place) > 0);
    if file.is_dir() || folder_online {
        if !path.ends_with('/') {
            let to = format!("{path}/");
            let text = format!(
                "HTTP/1.1 301 Moved Permanently\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            return out.write_all(text.as_bytes());
        }
        let index = INDEXES.iter().map(|n| file.join(n)).find(|p| p.is_file());
        let index_online = listed.as_ref().and_then(|(online, place)| {
            let name = INDEXES
                .iter()
                .find(|n| online.away.contains(&place.join(n)))?;
            Some((online, name))
        });
        match (index, index_online) {
            (Some(index), _) => file = index,
            (None, Some((online, name))) => {
                return only_online(&mut out, online, &rel.join(name), shared, head);
            }
            (None, None) => {
                let others = listed
                    .as_ref()
                    .map(|(online, place)| online.away.children(place))
                    .unwrap_or_default();
                let page = inject(&listing(root, &file, path, &others));
                return reply(
                    &mut out,
                    200,
                    "text/html; charset=utf-8",
                    page.as_bytes(),
                    head,
                );
            }
        }
    }
    // Never above the folder, even through a link.
    let inside = std::fs::canonicalize(&file).is_ok_and(|real| real.starts_with(root));
    let text = shared.lock().texts.get(&file).cloned();
    let body = match (text, inside) {
        (Some(text), _) => Some(text.into_bytes()),
        (None, true) => std::fs::read(&file).ok(),
        (None, false) => None,
    };
    if body.is_none()
        && let Some((online, place)) = &listed
        && online.away.contains(place)
    {
        return only_online(&mut out, online, &rel, shared, head);
    }
    let Some(mut body) = body else {
        let page = inject(&not_found(path));
        return reply(
            &mut out,
            404,
            "text/html; charset=utf-8",
            page.as_bytes(),
            head,
        );
    };
    shared
        .lock()
        .served
        .entry(file.clone())
        .or_insert_with(|| modified(&file));
    let kind = content_type(&file);
    if kind.starts_with("text/html") {
        body = inject(&String::from_utf8_lossy(&body)).into_bytes();
    }
    reply(&mut out, 200, kind, &body, head)
}

/// Answers for a file that is only online: the page says so, and VYRON lists
/// it with what the pages miss.
fn only_online(
    out: &mut TcpStream,
    online: &Online,
    rel: &Path,
    shared: &Shared,
    head: bool,
) -> io::Result<()> {
    let names: Vec<_> = rel.iter().map(|name| name.to_string_lossy()).collect();
    let name = names.join("/");
    let page = inject(&message(&fill(&online.words, &[&name])));
    if shared.lock().missing.insert(name) {
        (online.wake)();
    }
    let kind = "text/html; charset=utf-8";
    reply(out, 404, kind, page.as_bytes(), head)
}

fn reply(out: &mut TcpStream, code: u16, kind: &str, body: &[u8], head: bool) -> io::Result<()> {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Method Not Allowed",
    };
    let top = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    out.write_all(top.as_bytes())?;
    if !head {
        out.write_all(body)?;
    }
    out.flush()
}

/// The stream a page listens to: `css` or `reload` at each change.
fn events(out: &mut TcpStream, shared: &Shared) -> io::Result<()> {
    out.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\nretry: 1000\n\n",
    )?;
    out.flush()?;
    shared.pages.fetch_add(1, Ordering::Relaxed);
    let result = (|| {
        let mut seen = shared.lock().version;
        loop {
            let state = shared.lock();
            let (state, _) = shared
                .changed
                .wait_timeout_while(state, Duration::from_secs(15), |s| {
                    s.version == seen && !s.stopped
                })
                .unwrap_or_else(|e| e.into_inner());
            if state.stopped {
                return Ok(());
            }
            let message = if state.version == seen {
                // Still there? A comment keeps the line open, and tells
                // when the page is gone.
                ": ping\n\n"
            } else if state.full > seen {
                "data: reload\n\n"
            } else {
                "data: css\n\n"
            };
            seen = state.version;
            drop(state);
            out.write_all(message.as_bytes())?;
            out.flush()?;
        }
    })();
    shared.pages.fetch_sub(1, Ordering::Relaxed);
    result
}

/// The page with the script that reloads it.
pub fn inject(page: &str) -> String {
    let lower = page.to_ascii_lowercase();
    match lower.rfind("</body>") {
        Some(at) => format!("{}{SCRIPT}{}", &page[..at], &page[at..]),
        None => format!("{page}{SCRIPT}"),
    }
}

/// `%20` and the rest, read; `None` when it is not UTF-8.
fn decode(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A path of the URL as a path in the folder, built a part at a time
/// (on Windows `\\?\` paths do not take `/`); `None` for one that goes up.
fn safe(path: &str) -> Option<PathBuf> {
    if path.contains('\\') || path.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." || (cfg!(windows) && part.contains(':')) {
            return None;
        }
        let one = Path::new(part);
        if !one.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

/// Whether a part of the path is hidden: its name starts with a dot.
/// `.well-known`, made to be served, is not.
fn hidden(rel: &Path) -> bool {
    rel.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        name.starts_with('.') && name != ".well-known"
    })
}

/// A name for an address.
fn encode(part: &str) -> String {
    let mut out = String::new();
    for b in part.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const STYLE: &str = "<style>body{font:15px/1.6 system-ui,sans-serif;margin:2rem auto;max-width:46rem;padding:0 1rem;color:#d8d6e8;background:#16151f}a{color:#a99cff;text-decoration:none}a:hover{text-decoration:underline}li{list-style:none}small{color:#8b88a3}</style>";

/// The files of a folder with no `index.html`, and those that are only
/// online.
fn listing(root: &Path, dir: &Path, path: &str, online: &[Entry]) -> String {
    let mut entries: Vec<(bool, String)> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    (e.path().is_dir(), name)
                })
                .filter(|(_, n)| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    for entry in online {
        let name = entry.name.clone();
        // A folder can be there with some of its files.
        if !name.starts_with('.') && !entries.iter().any(|(_, known)| *known == name) {
            entries.push((entry.is_dir, name));
        }
    }
    entries.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    let mut items = String::new();
    if dir != root {
        items.push_str("<li><a href=\"../\">..</a></li>");
    }
    for (is_dir, name) in entries {
        let slash = if is_dir { "/" } else { "" };
        items.push_str(&format!(
            "<li><a href=\"{}{slash}\">{}{slash}</a></li>",
            encode(&name),
            escape(&name)
        ));
    }
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{0}</title>{STYLE}</head><body><h1>{0}</h1><ul>{items}</ul><small>VYRON Live Preview</small></body></html>",
        escape(path)
    )
}

fn not_found(path: &str) -> String {
    message(path)
}

/// The page that says why there is none.
fn message(text: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>404</title>{STYLE}</head><body><h1>404</h1><p>{}</p><p><a href=\"/\">/</a></p><small>VYRON Live Preview</small></body></html>",
        escape(text)
    )
}

/// The type of a file, by its extension.
fn content_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "json" | "map" | "webmanifest" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "xml" => "application/xml; charset=utf-8",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(port: u16, path: &str, host: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            s,
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        let code = text[9..12].parse().unwrap();
        let body = text
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.to_owned())
            .unwrap_or_default();
        (code, body)
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-live-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("css")).unwrap();
        std::fs::write(
            dir.join("index.html"),
            "<html><body><h1>Nora</h1></body></html>",
        )
        .unwrap();
        std::fs::write(dir.join("css/site.css"), "h1{color:red}").unwrap();
        dir
    }

    /// What is sent with a request is not read: the answer comes all the same.
    #[test]
    fn a_page_that_sends_more_than_is_read_has_its_answer() {
        let dir = folder("more");
        let server = LiveServer::start(&dir).unwrap();
        let more = "x".repeat(60_000);
        for _ in 0..20 {
            let mut s = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
            let host = format!("127.0.0.1:{}", server.port());
            let asked = format!("POST / HTTP/1.1\r\nHost: {host}\r\n\r\n{more}");
            s.write_all(asked.as_bytes()).unwrap();
            let mut text = String::new();
            s.read_to_string(&mut text).unwrap();
            assert!(text.starts_with("HTTP/1.1 405"), "{text}");
        }
        drop(server);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn paths_stay_in_the_folder() {
        assert_eq!(safe("/a/b.html"), Some(PathBuf::from("a/b.html")));
        assert_eq!(safe("/"), Some(PathBuf::new()));
        assert_eq!(safe("/../secret"), None);
        assert_eq!(safe("/a/../../secret"), None);
        assert_eq!(safe("/a\\..\\b"), None);
        assert_eq!(
            decode("/caf%C3%A9%20bar.html").as_deref(),
            Some("/café bar.html")
        );
        assert_eq!(decode("/%2e%2e/x").and_then(|p| safe(&p)), None);
        assert_eq!(decode("/%zz"), None);
        assert_eq!(encode("café bar"), "caf%C3%A9%20bar");
    }

    #[test]
    fn the_script_goes_before_the_end_of_the_body() {
        let page = inject("<html><BODY><p>x</p></BODY></html>");
        assert!(page.contains("</p><script>"), "{page}");
        assert!(page.ends_with("</script></BODY></html>"));
        assert!(inject("<p>bare</p>").ends_with("</script>"));
    }

    /// The window tells what VYRON wrote, and a thread looks at the disk: the
    /// second to see it finds it known.
    #[test]
    fn what_vyron_wrote_reloads_the_pages_once() {
        use vyron_filesystem::{By, Changes, What};
        let dir = folder("told").canonicalize().unwrap();
        let live = LiveServer::start(&dir).unwrap();
        let host = format!("127.0.0.1:{}", live.port());
        let index = dir.join("index.html");
        assert_eq!(get(live.port(), "/index.html", &host).0, 200);
        let before = live.version();
        // The two of them saw another date.
        live.shared.lock().served.insert(index.clone(), None);
        live.changed(&Changes::one(By::Agent, &index, What::Written));
        live.shared
            .look_again(&mut live.shared.lock(), vec![index.clone()]);
        assert_eq!(live.version(), before + 1);
        // The text being typed stays on the page.
        live.set_text(&index, "<html><body>typed</body></html>".into());
        let before = live.version();
        live.shared.lock().served.insert(index.clone(), None);
        live.changed(&Changes::one(By::Agent, &index, What::Written));
        assert_eq!(live.version(), before);
        assert!(get(live.port(), "/index.html", &host).1.contains("typed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn serves_the_folder_and_what_is_being_typed() {
        let dir = folder("serve");
        let live = LiveServer::start(&dir).unwrap();
        let port = live.port();
        let host = format!("127.0.0.1:{port}");
        let (code, body) = get(port, "/", &host);
        assert_eq!(code, 200);
        assert!(body.contains("<h1>Nora</h1>"));
        assert!(body.contains("/__vyron/live"), "the script is in the page");
        let (code, body) = get(port, "/css/site.css", &format!("localhost:{port}"));
        assert_eq!((code, body.as_str()), (200, "h1{color:red}"));
        // A folder without an index lists its files.
        let (code, body) = get(port, "/css/", &host);
        assert_eq!(code, 200);
        assert!(body.contains("site.css"));
        assert_eq!(get(port, "/css", &host).0, 301);
        assert_eq!(get(port, "/missing.html", &host).0, 404);
        assert_eq!(get(port, "/../etc/passwd", &host).0, 400);
        // What is hidden is not served, nor listed.
        std::fs::write(dir.join(".env"), "TOKEN=Tq4mWz8r\n").unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/config"), "[core]\n").unwrap();
        std::fs::create_dir_all(dir.join(".well-known")).unwrap();
        std::fs::write(
            dir.join(".well-known/security.txt"),
            "Contact: nora@example.com\n",
        )
        .unwrap();
        for hidden in ["/.env", "/.git/config", "/%2Eenv", "/css/../.env", "/.git/"] {
            let (code, body) = get(port, hidden, &host);
            assert!(code == 404 || code == 400, "{hidden}: {code}");
            assert!(!body.contains("Tq4mWz8r"), "{hidden}");
        }
        assert!(!get(port, "/", &host).1.contains(".env"));
        assert_eq!(get(port, "/.well-known/security.txt", &host).0, 200);
        // Another name for this computer is refused.
        assert_eq!(get(port, "/", &format!("evil.example:{port}")).0, 403);
        // The text being typed, before it is saved.
        let index = dir.join("index.html");
        let before = live.version();
        live.set_text(
            &index,
            "<html><body><h1>Nora Petit</h1></body></html>".into(),
        );
        assert_eq!(live.version(), before + 1);
        assert!(get(port, "/", &host).1.contains("Nora Petit"));
        // Saved with the same text: nothing to reload.
        live.saved(&index, "<html><body><h1>Nora Petit</h1></body></html>");
        assert_eq!(live.version(), before + 1);
        assert!(
            get(port, "/", &host).1.contains("<h1>Nora</h1>"),
            "the disk again"
        );
        assert_eq!(
            live.url_for(&dir.join("css/site.css")).unwrap(),
            format!("http://127.0.0.1:{port}/css/site.css")
        );
        assert!(live.url_for(Path::new("/elsewhere/x.html")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_only_online_is_told_and_comes() {
        let dir = folder("online");
        let live = LiveServer::start(&dir).unwrap();
        let host = format!("127.0.0.1:{}", live.port());
        let list = |files: &[&str]| {
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            let away = Away::new(&dir, &files, false, |s| std::borrow::Cow::Borrowed(s));
            Some(Online {
                away: Arc::new(away),
                words: "{} is online".to_owned(),
                wake: Arc::new(|| {}),
            })
        };
        live.set_online(list(&[
            "css/a & b.css",
            "far/index.html",
            "far/.env",
            "deep/x.png",
        ]));
        assert_eq!(live.version(), 0);
        let ask = |path: &str| get(live.port(), path, &host);
        let (code, body) = ask("/css/a%20%26%20b.css");
        assert_eq!(code, 404);
        assert!(body.contains("css/a &amp; b.css is online"), "{body}");
        assert_eq!(ask("/far").0, 301, "as a folder that is here");
        assert!(ask("/far/").1.contains("far/index.html is online"));
        // Its folder lists what is not here too, and nothing hidden.
        assert!(ask("/css/").1.contains("a &amp; b.css"));
        assert!(ask("/deep/").1.contains("x.png"));
        assert!(!ask("/far/.env").1.contains("is online"));
        assert!(!ask("/none.css").1.contains("is online"));
        let missed = ["css/a & b.css", "far/index.html"];
        assert_eq!(live.missing(), missed);
        // One came: the pages are loaded again, and say what they still miss.
        std::fs::write(dir.join("css/a & b.css"), "h1{}").unwrap();
        live.set_online(list(&["far/index.html"]));
        assert_eq!(live.version(), 1);
        assert!(live.missing().is_empty());
        assert_eq!(ask("/css/a%20%26%20b.css").0, 200);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pages_hear_of_changes_and_css_is_swapped() {
        let dir = folder("events");
        let live = LiveServer::start(&dir).unwrap();
        let port = live.port();
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {EVENTS} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut reader = BufReader::new(s);
        let mut line = String::new();
        // The head, then the `retry`.
        while !line.starts_with("retry") {
            line.clear();
            reader.read_line(&mut line).unwrap();
        }
        let mut next = || loop {
            let mut l = String::new();
            reader.read_line(&mut l).unwrap();
            if let Some(data) = l.strip_prefix("data: ") {
                return data.trim().to_owned();
            }
        };
        let start = std::time::Instant::now();
        while live.pages() == 0 && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(10));
        }
        live.set_text(&dir.join("css/site.css"), "h1{color:blue}".into());
        assert_eq!(next(), "css");
        live.set_text(&dir.join("index.html"), "<p>new</p>".into());
        assert_eq!(next(), "reload");
        // A file changed by another program, once served.
        let _ = get(port, "/css/site.css", &format!("127.0.0.1:{port}"));
        live.saved(&dir.join("css/site.css"), "h1{color:blue}");
        thread::sleep(Duration::from_millis(30));
        std::fs::write(dir.join("css/site.css"), "h1{color:green}").unwrap();
        // Some file systems keep the time to the second.
        let file = std::fs::File::options()
            .write(true)
            .open(dir.join("css/site.css"))
            .unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        assert_eq!(next(), "css");
        drop(live);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
