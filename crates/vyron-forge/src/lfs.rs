//! Large files kept apart (Git LFS): one is downloaded when the person needs
//! it, by [`download`].
//!
//! The host of the project is asked where the content is, and answers with an
//! address: often that of another server, a storage. Written on 2026-12-24
//! from `docs/spec.md` and `docs/api` of github.com/git-lfs/git-lfs.
//!
//! These rules are held here:
//!
//! - what says who the person is goes to the host of the project alone. The
//!   storage gets the headers the host gave for it, and nothing else; once it
//!   sends to another server, not even these;
//! - HTTPS only, unless the project itself is on this computer;
//! - the question is never sent elsewhere: a redirect is an error there;
//! - these addresses are often signed: whoever has one has the file. No error
//!   and no log has one, nor a header, nor the text of an answer.

use crate::address::{host_and_port, is_loopback};
use crate::http::{self, WITHIN, proxied};
use crate::{Fault as Answered, Why};
use serde::Deserialize;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel, sync_channel};
use std::time::{Duration, Instant};
use ureq::http::{HeaderMap, HeaderName, HeaderValue};
use vyron_git::online::{Access, Copy, Fault, OnProgress, Pointer, Progress, SignIn, Step};
use vyron_net::{Client, Wait};

/// Where a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    /// The host is asked where the file is, or who the person is.
    Asking,
    /// The file comes.
    Receiving {
        /// How many bytes came.
        received: u64,
        /// How many there are.
        size: u64,
    },
}

/// Told where a download is; it answers whether to go on.
pub type OnNow<'a> = &'a mut dyn FnMut(Now) -> bool;

/// What Git LFS writes its questions and answers as.
const JSON: &str = "application/vnd.git-lfs+json";
/// The largest answer read: it is about one file.
const MAX_ANSWER: u64 = 1024 * 1024;
/// The most headers a server may give for an address: a storage asks for a
/// few. The HTTP client could not hold many thousands.
const MAX_HEADERS: usize = 64;
/// How many times the storage may send elsewhere.
pub(crate) const MAX_REDIRECTS: usize = 5;
/// How often the person is asked whether to go on.
const BEAT: Duration = Duration::from_millis(100);
/// How long a server may say nothing.
const QUIET: Duration = Duration::from_secs(60);
/// How much is read at once.
const PART: usize = 64 * 1024;
/// How many of these may wait for the disk.
const AHEAD: usize = 16;

/// What is told while a server is asked.
const ASKING: Progress = Progress {
    step: Step::Asking,
    percent: None,
    received: None,
};

/// The headers that are about the link itself: the HTTP client writes them,
/// and a server that chose them could have it send something else.
const OF_THE_LINK: &[&str] = &[
    "accept-encoding",
    "connection",
    "content-length",
    "expect",
    "host",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// Downloads a large file of a project, and puts it in the place of the small
/// text that stands for it. The file is then as the project has it: nothing
/// seems changed.
///
/// `path` is relative to the opened folder. `on` is told where it is, several
/// times a second, even when nothing comes: once it says no, this returns at
/// once with [`Fault::Cancelled`]. Whatever goes wrong, the small text is
/// still there and nothing else is left. To be called in a task.
///
/// With [`Access::Own`], nothing says who the person is at first; when the
/// host wants to know, their own Git is asked. [`Fault::SignIn`] then means
/// that it does not know either: another call with a token may do.
pub fn download(copy: &mut Copy, path: &Path, access: &Access, on: OnNow) -> Result<(), Fault> {
    let mut asking = |_: Progress| on(Now::Asking);
    let pointer = copy.large_file(path)?;
    let mut sign_in = copy.sign_in(access, &mut asking)?;
    let host = copy.address().host().to_owned();
    let mut link = locate(&sign_in, &pointer, &host, &mut asking);
    if link == Err(Fault::SignIn) && matches!(access, Access::Own) && !sign_in.is_signed() {
        sign_in = copy.own_sign_in(&sign_in, &mut asking)?;
        link = locate(&sign_in, &pointer, &host, &mut asking);
    }
    let link = link?;
    let received = Cell::new(0);
    let mut content = open(link, &sign_in, &pointer, &host, &received, &mut asking)?;
    let size = pointer.size();
    copy.put_large(path, &mut content, &mut |_| {
        let received = received.get();
        on(Now::Receiving { received, size })
    })
}

/// An address, with the headers it is asked with. It is a password: it has no
/// `Debug`.
#[derive(Clone, PartialEq, Eq, Deserialize)]
struct Link {
    #[serde(default)]
    href: Option<String>,
    #[serde(default)]
    header: Option<BTreeMap<String, String>>,
}

/// The answer to the question where some files are.
#[derive(Deserialize)]
struct Batch {
    #[serde(default)]
    transfer: Option<String>,
    #[serde(default)]
    hash_algo: Option<String>,
    objects: Vec<Object>,
}

#[derive(Deserialize)]
struct Object {
    oid: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    actions: Option<Actions>,
    #[serde(default)]
    error: Option<Refused>,
}

#[derive(Deserialize)]
struct Actions {
    #[serde(default)]
    download: Option<Link>,
}

#[derive(Deserialize)]
struct Refused {
    code: u16,
}

/// Asks the host of the project where the content of a file is.
fn locate(sign_in: &SignIn, pointer: &Pointer, host: &str, on: OnProgress) -> Result<Link, Fault> {
    let unreadable = || Fault::Unreadable(host.to_owned());
    // By SSH, the host may have said another address.
    let said: Option<Link> = match sign_in.said() {
        Some(said) => Some(serde_json::from_slice(said).map_err(|_| unreadable())?),
        None => None,
    };
    let (href, header) = said.map_or((None, None), |link| (link.href, link.header));
    let address = href.as_deref().unwrap_or(sign_in.address());
    let address = format!("{}/objects/batch", address.trim_end_matches('/'));
    let place = Place::read(&address, sign_in.is_in_clear(), host)?;
    let mut headers = match header {
        Some(header) => headers(header.iter().map(|(name, value)| (&**name, &**value))),
        None => headers(sign_in.headers()),
    }
    .ok_or_else(unreadable)?;
    headers.insert("accept", HeaderValue::from_static(JSON));
    headers.insert("content-type", HeaderValue::from_static(JSON));
    let question = serde_json::json!({
        "operation": "download",
        "transfers": ["basic"],
        "hash_algo": "sha256",
        "objects": [{ "oid": pointer.oid(), "size": pointer.size() }],
    })
    .to_string();
    if !on(ASKING) {
        return Err(Fault::Cancelled);
    }
    let (give, answer) = channel();
    let named = host.to_owned();
    aside(move || {
        let _ = give.send(ask(&place, headers, &question, &named));
    })?;
    let answer = wait(&answer, on)??;
    of_this_file(answer, pointer, host)
}

/// Sends the question, and reads the answer.
fn ask(place: &Place, headers: HeaderMap, question: &str, host: &str) -> Result<Batch, Fault> {
    let client = Client::new(Wait::Within(WITHIN)).no_redirects();
    let agent = client.direct(place.is_here()).agent();
    let address = place.text();
    let proxied = proxied(&agent, &address);
    let mut request = agent.post(address);
    if let Some(all) = request.headers_mut() {
        *all = headers;
    }
    let mut answer = request
        .send(question)
        .map_err(|e| told(http::fault(e, proxied), host))?;
    let status = answer.status().as_u16();
    if !matches!(status, 200 | 403) {
        return Err(match status {
            300..=399 => Fault::Elsewhere,
            _ => refusal(status, host),
        });
    }
    let body = answer.body_mut().with_config().limit(MAX_ANSWER);
    let body = body
        .read_to_vec()
        .map_err(|e| told(http::fault(e, proxied), host));
    if status == 403 {
        // GitHub says so that the project used all it may.
        let body = String::from_utf8_lossy(&body.unwrap_or_default()).to_lowercase();
        let used_up = body.contains("data quota") || body.contains("lfs budget");
        return Err(if used_up {
            Fault::Quota
        } else {
            Fault::Forbidden
        });
    }
    let body = body?;
    serde_json::from_slice(&body).map_err(|_| {
        let first = body.iter().find(|b| !b.is_ascii_whitespace());
        // Often the page of a network where one signs in.
        if first == Some(&b'<') {
            Fault::Page
        } else {
            Fault::Unreadable(host.to_owned())
        }
    })
}

/// Where the content is, when the answer is about this file and says it in a
/// way that is known here.
fn of_this_file(batch: Batch, pointer: &Pointer, host: &str) -> Result<Link, Fault> {
    let unreadable = || Fault::Unreadable(host.to_owned());
    let is = |said: Option<String>, known: &str| said.is_none_or(|said| said == known);
    if !is(batch.transfer, "basic") || !is(batch.hash_algo, "sha256") {
        return Err(unreadable());
    }
    let mut objects = batch.objects.into_iter();
    let (Some(object), None) = (objects.next(), objects.next()) else {
        return Err(unreadable());
    };
    if object.oid != pointer.oid() {
        return Err(unreadable());
    }
    if let Some(error) = object.error {
        return Err(refusal(error.code, host));
    }
    if object.size.is_some_and(|size| size != pointer.size()) {
        return Err(unreadable());
    }
    let link = object.actions.and_then(|actions| actions.download);
    link.filter(|link| link.href.is_some())
        .ok_or_else(unreadable)
}

/// Asks for the content itself, up to its first byte.
fn open<'a>(
    link: Link,
    sign_in: &SignIn,
    pointer: &Pointer,
    host: &str,
    received: &'a Cell<u64>,
    on: OnProgress,
) -> Result<Content<'a>, Fault> {
    let unreadable = || Fault::Unreadable(host.to_owned());
    let href = link.href.ok_or_else(unreadable)?;
    let given = link.header.unwrap_or_default();
    let given = given.iter().map(|(name, value)| (&**name, &**value));
    let ask = Asked {
        place: Place::read(&href, sign_in.is_in_clear(), host)?,
        headers: headers(given).ok_or_else(unreadable)?,
        // The host of the project can keep the files itself, and want to know
        // who asks there too.
        own: match sign_in.is_for(&href) {
            true => headers(sign_in.headers()).filter(|own| !own.is_empty()),
            false => None,
        },
        in_clear: sign_in.is_in_clear(),
        size: pointer.size(),
        host: host.to_owned(),
    };
    let (begin, begun) = channel();
    let (give, parts) = sync_channel(AHEAD);
    aside(move || {
        let mut body = match ask.answer() {
            Ok(body) => body,
            Err(fault) => return drop(begin.send(Err(fault))),
        };
        if begin.send(Ok(())).is_err() {
            return;
        }
        let mut part = vec![0; PART];
        loop {
            let read = match body.read(&mut part) {
                Ok(0) => return,
                Ok(n) => Ok(part[..n].to_vec()),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                // Its words could have an address.
                Err(e) => Err(e.kind()),
            };
            let over = read.is_err();
            // Nobody listens any more: the download was stopped.
            if give.send(read).is_err() || over {
                return;
            }
        }
    })?;
    wait(&begun, on)??;
    Ok(Content {
        parts,
        part: Vec::new(),
        at: 0,
        heard: Instant::now(),
        quiet: QUIET,
        received,
    })
}

/// A question for a content.
struct Asked {
    place: Place,
    headers: HeaderMap,
    /// What says who the person is, where it may go: the first address alone.
    own: Option<HeaderMap>,
    in_clear: bool,
    size: u64,
    host: String,
}

impl Asked {
    /// The content, from wherever the storage sends.
    fn answer(self) -> Result<impl Read, Fault> {
        let Asked {
            mut place,
            mut headers,
            mut own,
            in_clear,
            size,
            host,
        } = self;
        let mut signed = false;
        let mut left = MAX_REDIRECTS;
        loop {
            let client = Client::new(Wait::DownloadOf(size)).no_redirects();
            let agent = client.direct(place.is_here()).agent();
            let address = place.text();
            let proxied = proxied(&agent, &address);
            let mut request = agent.get(address);
            if let Some(all) = request.headers_mut() {
                all.extend(headers.clone());
                // As it is kept: another form has another size.
                all.insert("accept-encoding", HeaderValue::from_static("identity"));
            }
            let answer = request
                .call()
                .map_err(|e| told(http::fault(e, proxied), &host))?;
            match answer.status().as_u16() {
                200 => return Ok(answer.into_body().into_reader()),
                301 | 302 | 303 | 307 | 308 => {
                    let to = answer.headers().get("location");
                    let to = to.and_then(|to| to.to_str().ok());
                    let next = to.map(|to| Place::read(&place.towards(to), in_clear, &host));
                    left = left.checked_sub(1).ok_or(Fault::Unreadable(host.clone()))?;
                    let next = next.ok_or(Fault::Unreadable(host.clone()))??;
                    if signed || !next.is_with(&place) {
                        headers.clear();
                    }
                    own = None;
                    place = next;
                }
                401 if own.is_some() => {
                    headers.extend(own.take().unwrap_or_default());
                    signed = true;
                }
                status => return Err(refusal(status, &host)),
            }
        }
    }
}

/// A content that comes, read on a thread of its own: a server that says
/// nothing keeps nobody waiting.
struct Content<'a> {
    parts: Receiver<Result<Vec<u8>, ErrorKind>>,
    part: Vec<u8>,
    /// How much of the part was given.
    at: usize,
    /// When something came last.
    heard: Instant,
    /// How long nothing may come.
    quiet: Duration,
    received: &'a Cell<u64>,
}

impl Read for Content<'_> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.part.len() {
            self.part = match self.parts.recv_timeout(BEAT) {
                Ok(part) => part?,
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
                Err(RecvTimeoutError::Timeout) if self.heard.elapsed() > self.quiet => {
                    return Err(ErrorKind::TimedOut.into());
                }
                // The one that reads asks whether to go on, then reads again.
                Err(RecvTimeoutError::Timeout) => return Err(ErrorKind::Interrupted.into()),
            };
            self.at = 0;
            self.heard = Instant::now();
        }
        let left = &self.part[self.at..];
        let n = left.len().min(to.len());
        to[..n].copy_from_slice(&left[..n]);
        self.at += n;
        self.received.set(self.received.get() + n as u64);
        Ok(n)
    }
}

/// Does something on a thread of its own. Nobody waits for its end: it stops
/// by itself once nobody listens to it.
fn aside(work: impl FnOnce() + Send + 'static) -> Result<(), Fault> {
    let thread = std::thread::Builder::new().name("vyron-large".into());
    thread.spawn(work)?;
    Ok(())
}

/// Waits for an answer, and asks meanwhile whether to go on.
fn wait<T>(answer: &Receiver<T>, on: OnProgress) -> Result<T, Fault> {
    let start = Instant::now();
    loop {
        if !on(ASKING) {
            return Err(Fault::Cancelled);
        }
        match answer.recv_timeout(BEAT) {
            Ok(answer) => return Ok(answer),
            Err(RecvTimeoutError::Timeout) if start.elapsed() < QUIET => {}
            Err(_) => return Err(Fault::Network(Why::Slow.to_string())),
        }
    }
}

/// Headers as a server wrote them; none when they cannot be, or when there are
/// too many. They are marked
/// sensitive: the HTTP client does not show them either.
fn headers<'a>(all: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (name, value) in all {
        let name = HeaderName::from_bytes(name.as_bytes()).ok()?;
        if OF_THE_LINK.contains(&name.as_str()) || name.as_str().starts_with("proxy-") {
            continue;
        }
        let mut value = HeaderValue::from_str(value).ok()?;
        value.set_sensitive(true);
        headers.insert(name, value);
        if headers.len() > MAX_HEADERS {
            return None;
        }
    }
    Some(headers)
}

/// Why a server did not give a file, from its status or from what it says of
/// this file alone.
fn refusal(status: u16, host: &str) -> Fault {
    match status {
        401 => Fault::SignIn,
        403 => Fault::Forbidden,
        404 | 410 => Fault::LargeGone,
        429 | 503 => Fault::Busy,
        507 | 509 => Fault::Quota,
        _ => Fault::Status(host.to_owned(), status),
    }
}

/// The same fault, as the online projects tell it.
fn told(fault: Answered, host: &str) -> Fault {
    match fault {
        Answered::Unreachable(why @ Why::Certificate) => Fault::Certificate(why.to_string()),
        Answered::Unreachable(Why::NotSecure) => Fault::NotSecure(host.to_owned()),
        Answered::Unreachable(why) => Fault::Network(why.to_string()),
        _ => Fault::Unreadable(host.to_owned()),
    }
}

/// An address that may be asked, in its parts. It can be signed: it has no
/// `Debug`.
pub(crate) struct Place {
    secure: bool,
    host: String,
    port: Option<u16>,
    /// The path and what follows, from the first `/`.
    rest: String,
}

impl Place {
    /// Reads an address a server gave. `in_clear`: whether this computer may
    /// be asked in clear. An error names `host`, the one of the project.
    pub(crate) fn read(text: &str, in_clear: bool, host: &str) -> Result<Place, Fault> {
        let unreadable = || Fault::Unreadable(host.to_owned());
        let sound = |b: u8| b.is_ascii_graphic() && b != b'\\';
        let (scheme, rest) = text.split_once("://").ok_or_else(unreadable)?;
        if !text.bytes().all(sound) {
            return Err(unreadable());
        }
        let secure = scheme.eq_ignore_ascii_case("https");
        let rest = rest.split('#').next().unwrap_or_default();
        let (authority, rest) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        // A name and a password would be sent as those of the person.
        let place = authority.rsplit('@').next().unwrap_or_default();
        let (server, port) = host_and_port(place).ok_or_else(unreadable)?;
        let clear = in_clear && scheme.eq_ignore_ascii_case("http") && is_loopback(&server);
        if !secure && !clear {
            return Err(Fault::NotSecure(host.to_owned()));
        }
        let usual = if secure { 443 } else { 80 };
        let slash = if rest.starts_with('/') { "" } else { "/" };
        Ok(Place {
            secure,
            host: server,
            port: port.filter(|port| *port != usual),
            rest: format!("{slash}{rest}"),
        })
    }

    fn origin(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        let port = self.port.map_or(String::new(), |port| format!(":{port}"));
        format!("{scheme}://{}{port}", self.host)
    }

    pub(crate) fn text(&self) -> String {
        format!("{}{}", self.origin(), self.rest)
    }

    /// Whether it is this computer: no proxy is between.
    pub(crate) fn is_here(&self) -> bool {
        is_loopback(&self.host)
    }

    /// Whether both are the same server.
    fn is_with(&self, other: &Place) -> bool {
        self.origin() == other.origin()
    }

    /// The address a redirect from here leads to.
    pub(crate) fn towards(&self, location: &str) -> String {
        let path = self.rest.split('?').next().unwrap_or_default();
        let scheme = |text: &str| text.bytes().all(|b| b.is_ascii_alphanumeric());
        match location {
            whole if whole.split_once("://").is_some_and(|(s, _)| scheme(s)) => whole.to_owned(),
            other if other.starts_with("//") => {
                format!("{}:{other}", if self.secure { "https" } else { "http" })
            }
            path if path.starts_with('/') => format!("{}{path}", self.origin()),
            query if query.starts_with('?') => format!("{}{path}{query}", self.origin()),
            beside => {
                let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
                format!("{}{folder}/{beside}", self.origin())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "git.example.com";

    fn place(text: &str, in_clear: bool) -> Result<String, Fault> {
        Place::read(text, in_clear, HOST).map(|place| place.text())
    }

    #[test]
    fn a_file_is_asked_in_https_or_on_this_computer() {
        for (text, read) in [
            (
                "https://files.example.com/a%20b?x=1&y=%2F",
                "https://files.example.com/a%20b?x=1&y=%2F",
            ),
            (
                "HTTPS://Files.Example.com:443?x=1#end",
                "https://files.example.com/?x=1",
            ),
            (
                "https://files.example.com:8443",
                "https://files.example.com:8443/",
            ),
            // They would be sent as those of the person.
            (
                "https://nora:x@files.example.com/a",
                "https://files.example.com/a",
            ),
            ("https://[::1]:8443/a", "https://[::1]:8443/a"),
        ] {
            for in_clear in [false, true] {
                assert_eq!(place(text, in_clear).as_deref(), Ok(read), "{text}");
            }
        }
        for here in ["http://127.0.0.1:3000/a", "http://localhost/a"] {
            assert_eq!(place(here, true).as_deref(), Ok(here));
            let clear = Err(Fault::NotSecure(HOST.into()));
            assert_eq!(place(here, false), clear, "{here}");
        }
        for clear in [
            "http://files.example.com/a",
            "ftp://files.example.com/a",
            "http://localhost.example.com/a",
            "http://127.0.0.1@files.example.com/a",
        ] {
            let fault = Err(Fault::NotSecure(HOST.into()));
            assert_eq!(place(clear, true), fault, "{clear}");
        }
        for wrong in [
            "",
            "a",
            "/a",
            "https:///a",
            "https://files.example.com/a b",
            "https://files.example.com\\@git.example.com/a",
            "https://files.example.com/a\r\nX: y",
        ] {
            let fault = Err(Fault::Unreadable(HOST.into()));
            assert_eq!(place(wrong, true), fault, "{wrong}");
        }
    }

    #[test]
    fn a_redirect_can_say_less_than_an_address() {
        let from = Place::read("https://files.example.com:8443/a/b?x=/1", false, HOST);
        let from = from.unwrap_or_else(|fault| panic!("{fault}"));
        for (to, whole) in [
            ("https://other.example.com/c", "https://other.example.com/c"),
            ("//other.example.com/c", "https://other.example.com/c"),
            ("/c?y=2", "https://files.example.com:8443/c?y=2"),
            ("c", "https://files.example.com:8443/a/c"),
            (
                "?y=https://z",
                "https://files.example.com:8443/a/b?y=https://z",
            ),
            (
                "/c?y=https://z",
                "https://files.example.com:8443/c?y=https://z",
            ),
            ("http://other.example.com/c", "http://other.example.com/c"),
        ] {
            assert_eq!(from.towards(to), whole, "{to}");
        }
        // The headers go on with the same scheme, host and port alone.
        let with = |text: &str| {
            let to = Place::read(text, true, HOST);
            to.is_ok_and(|to| to.is_with(&from))
        };
        assert!(with("https://files.example.com:8443/z"));
        assert!(!with("https://files.example.com/z"));
        assert!(!with("https://example.com:8443/z"));
    }

    #[test]
    fn a_server_does_not_write_the_headers_of_the_link() {
        let given = [
            ("Authorization", "Basic x"),
            ("X-Amz-Date", "today"),
            ("Host", "other.example.com"),
            ("content-length", "7"),
            ("Transfer-Encoding", "chunked"),
            ("Proxy-Authorization", "Basic y"),
        ];
        let read = headers(given).unwrap();
        let mut names: Vec<&str> = read.keys().map(HeaderName::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["authorization", "x-amz-date"]);
        assert!(read.values().all(HeaderValue::is_sensitive));
        assert!(!format!("{read:?}").contains("Basic"));
        for wrong in [("X", "a\r\nY: b"), ("X Y", "a"), ("", "a")] {
            assert!(headers([wrong]).is_none(), "{wrong:?}");
        }
        // As many as an answer can hold: the HTTP client would stop there.
        let many: Vec<String> = (0..40_000).map(|n| format!("x{n}")).collect();
        let some = |n: usize| headers(many[..n].iter().map(|name| (&**name, "1")));
        assert_eq!(some(MAX_HEADERS).map(|all| all.len()), Some(MAX_HEADERS));
        assert!(some(MAX_HEADERS + 1).is_none() && some(many.len()).is_none());
    }

    #[test]
    fn a_server_that_says_nothing_more_is_left() {
        let (give, parts) = sync_channel(AHEAD);
        let received = Cell::new(0);
        let mut content = Content {
            parts,
            part: Vec::new(),
            at: 0,
            heard: Instant::now(),
            // Longer than a slow computer can sleep in a single wait.
            quiet: Duration::from_secs(3600),
            received: &received,
        };
        give.send(Ok(vec![1, 2, 3])).unwrap();
        let mut to = [0; 2];
        assert_eq!(content.read(&mut to).unwrap(), 2);
        assert_eq!(content.read(&mut to).unwrap(), 1);
        assert_eq!(received.get(), 3);
        // First it may still come.
        let kind = |content: &mut Content| content.read(&mut [0]).unwrap_err().kind();
        assert_eq!(kind(&mut content), ErrorKind::Interrupted);
        assert_eq!(kind(&mut content), ErrorKind::Interrupted);
        // Quiet for as long as it may be: it is left.
        content.quiet = content.heard.elapsed();
        assert_eq!(kind(&mut content), ErrorKind::TimedOut);
        give.send(Err(ErrorKind::ConnectionReset)).unwrap();
        assert_eq!(kind(&mut content), ErrorKind::ConnectionReset);
        drop(give);
        assert_eq!(content.read(&mut to).unwrap(), 0);
        assert_eq!(received.get(), 3);
    }
}
