//! A server of tools that is somewhere else: reached at its address, over
//! HTTPS (the *Streamable HTTP* of the protocol, in both its kinds).
//!
//! Nothing is sent anywhere but there: a redirect is not followed, and the key
//! goes with each request to this address only. Its requests are made on
//! threads of their own, so that the person never waits for it to stop.

use base64::Engine;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use vyron_acp::lines::{Line, MAX_LINE, message};
use vyron_acp::tools::{ALONE, ITS_VERSION, Problem, REFUSED, Stop, Way};
use vyron_acp::{Failure, UNKNOWN_METHOD};
use vyron_net::{Client, Wait};

/// How often who waits looks whether it is to stop.
const LOOK: Duration = Duration::from_millis(50);
/// How long it has to take what has no answer.
const TO_TELL: Duration = Duration::from_secs(10);
/// The longest name of a conversation it gives.
const LONGEST_SESSION: usize = 1024;

/// The address of a server, when a text is one that VYRON goes to: `https`,
/// or `http` on this very computer, without a name nor a password in it.
pub fn address(text: &str) -> Option<&str> {
    let text = text.trim();
    let low = text.to_ascii_lowercase();
    let (safe, rest) = match low.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => (false, low.strip_prefix("http://")?),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let plain = |c: char| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | '`');
    let right = !authority.is_empty()
        && !authority.starts_with(':')
        && !authority.contains('@')
        && text.chars().all(plain);
    (right && (safe || is_here(authority))).then_some(text)
}

/// Whether a text was meant to be an address, right or not.
pub fn is_like_an_address(text: &str) -> bool {
    text.trim().contains("://")
}

/// The computer of an address, for the person.
pub fn computer(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

/// Whether it is this computer.
fn is_here(authority: &str) -> bool {
    let name = match authority.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    matches!(name, "localhost" | "::1") || {
        let ip: Option<std::net::Ipv4Addr> = name.parse().ok();
        ip.is_some_and(|ip| ip.is_loopback())
    }
}

/// A server, spoken with at its address.
pub(super) struct Far {
    address: String,
    key: Option<String>,
    /// The conversation it opened, when it keeps one.
    session: Option<String>,
    /// The version agreed on, once it is.
    version: Option<String>,
    number: u64,
}

/// What came of a request.
enum Came {
    Answer(Result<Value, Failure>),
    NeedsKey,
    Lost(String),
    TooLarge,
    /// It took what has no answer.
    Taken,
}

/// A request that goes.
struct Post {
    address: String,
    headers: Vec<(&'static str, String)>,
    body: String,
    /// The number of what is asked; none when nothing is.
    asked: Option<u64>,
    /// Nobody waits any more.
    left: Arc<AtomicBool>,
}

impl Far {
    /// The server at this address, with this key when it wants one.
    pub(super) fn new(address: String, key: Option<String>) -> Far {
        Far {
            address,
            key,
            session: None,
            version: None,
            number: 0,
        }
    }

    /// The headers of a request: `name` is the tool it is about.
    fn headers(&self, method: &str, params: &Value) -> Vec<(&'static str, String)> {
        let mut all = vec![
            ("Accept", "application/json, text/event-stream".to_owned()),
            ("Content-Type", "application/json".to_owned()),
        ];
        if let Some(key) = &self.key {
            all.push(("Authorization", format!("Bearer {key}")));
        }
        if let Some(version) = params["_meta"][ITS_VERSION].as_str() {
            all.push(("MCP-Protocol-Version", version.to_owned()));
            all.push(("Mcp-Method", method.to_owned()));
            if let Some(name) = params["name"].as_str() {
                all.push(("Mcp-Name", in_a_header(name)));
            }
            return all;
        }
        if let Some(version) = &self.version {
            all.push(("MCP-Protocol-Version", version.clone()));
        }
        if let Some(session) = &self.session {
            all.push(("Mcp-Session-Id", session.clone()));
        }
        all
    }

    /// Sends it from a thread of its own: what came, and the conversation it
    /// opened.
    fn send(&self, method: &str, params: Value, asked: Option<u64>) -> Sent {
        let headers = self.headers(method, &params);
        let mut body = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        if let Some(asked) = asked {
            body["id"] = asked.into();
        }
        let left = Arc::new(AtomicBool::new(false));
        let post = Post {
            address: self.address.clone(),
            headers,
            body: body.to_string(),
            asked,
            left: left.clone(),
        };
        let (says, came) = channel();
        let work = move || {
            let _ = says.send(post.go());
        };
        // Without a thread, nobody says anything: as one that is lost.
        let named = std::thread::Builder::new().name("vyron-far-tools".into());
        let _ = named.spawn(work);
        Sent { came, left }
    }
}

/// A request that went: what comes of it. Dropped, nobody waits any more.
struct Sent {
    came: Receiver<(Came, Option<String>)>,
    left: Arc<AtomicBool>,
}

impl Drop for Sent {
    fn drop(&mut self) {
        self.left.store(true, Ordering::Relaxed);
    }
}

impl Way for Far {
    fn ask(
        &mut self,
        method: &str,
        params: Value,
        within: Duration,
        stop: Stop,
    ) -> Result<Result<Value, Failure>, Problem> {
        self.number += 1;
        let asked = self.number;
        let alone = params["_meta"][ITS_VERSION] == ALONE;
        let until = Instant::now() + within;
        let sent = self.send(method, params, Some(asked));
        let given_up = |far: &mut Far, reason: &str| {
            // One that has no conversation knows it as this one is closed.
            if !alone && method != "initialize" {
                let about = json!({ "requestId": asked, "reason": reason });
                drop(far.send("notifications/cancelled", about, None));
            }
        };
        loop {
            if stop() {
                given_up(self, "stopped by the person");
                return Err(Problem::Stopped);
            }
            match sent.came.recv_timeout(LOOK) {
                Ok((came, session)) => {
                    if method == "initialize" {
                        self.session = session;
                    }
                    return match came {
                        Came::Answer(result) => {
                            if let (Ok(said), "initialize") = (&result, method) {
                                let version = said["protocolVersion"].as_str();
                                let version = version.filter(|v| goes_in_a_header(v));
                                self.version = version.map(str::to_owned);
                            }
                            Ok(result)
                        }
                        Came::NeedsKey => Err(Problem::NeedsKey),
                        Came::TooLarge => Err(Problem::TooLarge),
                        Came::Lost(why) => Err(Problem::Unreachable(why)),
                        Came::Taken => Err(Problem::Unreachable(String::new())),
                    };
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Problem::Unreachable(String::new()));
                }
            }
            if Instant::now() >= until {
                given_up(self, "too long");
                return Err(Problem::TooLong(within));
            }
        }
    }

    fn tell(&mut self, method: &str, params: Value) {
        // Before what is asked next: it opens the conversation.
        let sent = self.send(method, params, None);
        let _ = sent.came.recv_timeout(TO_TELL);
    }
}

impl Drop for Far {
    /// The conversation is over: the server forgets it.
    fn drop(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        let mut headers = vec![("Mcp-Session-Id", session)];
        if let Some(version) = self.version.take() {
            headers.push(("MCP-Protocol-Version", version));
        }
        if let Some(key) = self.key.take() {
            headers.push(("Authorization", format!("Bearer {key}")));
        }
        let address = std::mem::take(&mut self.address);
        let named = std::thread::Builder::new().name("vyron-far-tools".into());
        let _ = named.spawn(move || {
            let wait = Wait::Within(TO_TELL);
            let mut asked = client(wait, &address).agent().delete(&address);
            for (name, value) in &headers {
                asked = asked.header(*name, value);
            }
            let _ = asked.call();
        });
    }
}

/// The client that goes to this address and nowhere else.
fn client(wait: Wait, address: &str) -> Client {
    let here = is_here(&computer(address).to_ascii_lowercase());
    Client::new(wait).no_redirects().direct(here)
}

impl Post {
    /// Goes, and reads what comes back; with it, the conversation it opened.
    fn go(&self) -> (Came, Option<String>) {
        let wait = Wait::Within(super::LIMIT);
        let agent = client(wait, &self.address).agent();
        let mut asked = agent.post(&self.address);
        for (name, value) in &self.headers {
            asked = asked.header(*name, value);
        }
        let mut answer = match asked.send(&self.body) {
            Ok(answer) => answer,
            Err(e) => return (Came::Lost(e.to_string()), None),
        };
        let status = answer.status().as_u16();
        let said = |name: &str| {
            let said = answer.headers().get(name)?.to_str().ok()?;
            Some(said.trim().to_owned())
        };
        let session = said("mcp-session-id");
        let session = session.filter(|s| goes_in_a_header(s) && s.len() <= LONGEST_SESSION);
        let stream = said("content-type").is_some_and(|kind| {
            let kind = kind.to_ascii_lowercase();
            kind.starts_with("text/event-stream")
        });
        if matches!(status, 401 | 403) {
            return (Came::NeedsKey, None);
        }
        if self.asked.is_none() {
            return (Came::Taken, session);
        }
        let body = answer.body_mut().with_config().limit(MAX_LINE as u64 + 1);
        let mut body = BufReader::new(body.reader());
        let came = match stream && status == 200 {
            true => self.follow(&mut body),
            false => {
                let mut whole = Vec::new();
                match body.read_to_end(&mut whole) {
                    Err(_) if whole.len() > MAX_LINE => Came::TooLarge,
                    Err(e) => Came::Lost(e.to_string()),
                    Ok(_) if whole.len() > MAX_LINE => Came::TooLarge,
                    Ok(_) => {
                        let came = self.read(&whole);
                        came.unwrap_or_else(|| Came::Lost(format!("HTTP {status}")))
                    }
                }
            }
        };
        (came, session)
    }

    /// Reads the answer among what is told as it comes.
    fn follow(&self, body: &mut impl BufRead) -> Came {
        let (mut data, mut read) = (Vec::new(), 0);
        loop {
            let mut line = Vec::new();
            match body.read_until(b'\n', &mut line) {
                Err(e) => return Came::Lost(e.to_string()),
                Ok(0) => return Came::Lost("it ended before its answer".into()),
                Ok(n) => read += n,
            }
            if self.left.load(Ordering::Relaxed) {
                return Came::Taken;
            }
            if read > MAX_LINE {
                return Came::TooLarge;
            }
            let line = line.trim_ascii_end();
            if let Some(more) = line.strip_prefix(b"data:") {
                if !data.is_empty() {
                    data.push(b'\n');
                }
                data.extend_from_slice(more.strip_prefix(b" ").unwrap_or(more));
            } else if line.is_empty()
                && !data.is_empty()
                && let Some(came) = self.read(&std::mem::take(&mut data))
            {
                return came;
            }
        }
    }

    /// What a message is for who asked; none when it is not the answer.
    fn read(&self, text: &[u8]) -> Option<Came> {
        let said = match message(text) {
            Line::Message(said, _) => said,
            Line::Heavy(head, _) if head.method.is_none() => return Some(Came::TooLarge),
            _ => return None,
        };
        if let Some(method) = said["method"].as_str() {
            if !said["id"].is_null() {
                self.answer(method, &said["id"]);
            }
            return None;
        }
        let error = &said["error"];
        // An error of what could not even be read has no number.
        let mine = said["id"].as_u64() == self.asked || (said["id"].is_null() && error.is_object());
        if !mine {
            return None;
        }
        Some(Came::Answer(match error.as_object() {
            None => Ok(said["result"].clone()),
            Some(error) => Err(Failure::Refused {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: match error.get("message").and_then(Value::as_str) {
                    Some(text) => vyron_acp::lines::plain(text.as_bytes()),
                    None => String::new(),
                },
                detail: None,
            }),
        }))
    }

    /// It asks something in its turn: whether VYRON is there, or what is not
    /// offered.
    fn answer(&self, method: &str, id: &Value) {
        let answer = match method {
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            _ => {
                let error = json!({ "code": UNKNOWN_METHOD, "message": REFUSED });
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        };
        let agent = client(Wait::Within(TO_TELL), &self.address).agent();
        let mut asked = agent.post(&self.address);
        for (name, value) in &self.headers {
            asked = asked.header(*name, value);
        }
        let _ = asked.send(&answer.to_string());
    }
}

/// Whether a text goes in a header as it is.
pub(super) fn goes_in_a_header(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// A name in a header: as it is, or written so that it goes in one.
fn in_a_header(name: &str) -> String {
    let marked = name.starts_with("=?base64?") && name.ends_with("?=");
    if goes_in_a_header(name) && !marked {
        return name.to_owned();
    }
    let coded = base64::engine::general_purpose::STANDARD.encode(name);
    format!("=?base64?{coded}?=")
}

#[cfg(test)]
mod tests;
