//! The one service an extension may talk to, since version 1.6 of its
//! interface.
//!
//! Its `extension.toml` says which, and nothing else can be reached:
//!
//! ```toml
//! permissions = ["service"]
//!
//! [service]
//! address = "https://api.example.com/v1/"
//! key = "Authorization: Bearer {key}"
//! ```
//!
//! It gives VYRON a method, a path under this address and a text; VYRON makes
//! the request, and gives back the status and the text of the answer. So:
//!
//! - the address is one the person read before installing it, always `https`,
//!   never one of their own network, nor a redirect to elsewhere;
//! - the key of the person is put by VYRON in the header said here. The
//!   extension never has it, and it is taken out of an answer that repeats it;
//! - nothing leaves from a command that runs by itself, and an extension that
//!   has a service is not given the files that keep secrets.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_net::{Client, Wait, is_at_home, led_home};

/// The most requests a command may make.
pub const MOST_CALLS: usize = 20;
/// The most bytes it may send in one of them.
pub const MOST_SENT: usize = 1 << 20;
/// The most bytes of an answer.
pub const MOST_READ: usize = 4 << 20;
/// How long an answer may take, all of it.
pub const ANSWERS_IN: Duration = Duration::from_secs(15);
/// How long a command may wait for its answers, all together.
pub const WAITS: Duration = Duration::from_secs(30);
/// The most bytes of a request as a module says it, in JSON: what is sent,
/// where some signs take two bytes, and the rest.
pub const MOST_CALL: usize = 2 * MOST_SENT + (64 << 10);

/// Where the key is, in what the manifest says of its header.
const KEY: &str = "{key}";
/// The methods it may use.
const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];

/// The service of an extension, as its manifest says it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    /// The address everything is under.
    pub address: Address,
    /// How the key of the person is sent, when it needs one:
    /// `Authorization: Bearer {key}`.
    #[serde(default)]
    pub key: Option<Header>,
}

/// An address: `https`, a public name, and the folder everything is under.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Address {
    /// The server, in small letters, with its port when it is said.
    host: String,
    /// What each path begins with: `/v1/`.
    under: String,
}

/// The ends of the names that are only known at home, or in a company.
const HOME: [&str; 9] = [
    "local",
    "localhost",
    "localdomain",
    "internal",
    "intranet",
    "lan",
    "home",
    "corp",
    "arpa",
];

impl TryFrom<String> for Address {
    type Error = String;

    fn try_from(text: String) -> Result<Address, String> {
        let wrong = |why: &str| Err(format!("the address of its service, {text:?}: {why}"));
        let Some(rest) = text.strip_prefix("https://") else {
            return wrong("it begins with https://");
        };
        let (server, under) = rest.split_once('/').unwrap_or((rest, ""));
        let (name, port) = match server.split_once(':') {
            Some((name, port)) => (name, Some(port)),
            None => (server, None),
        };
        if port.is_some_and(|port| port.parse::<u16>().is_err() || port.starts_with(['0', '+'])) {
            return wrong("its port is not one");
        }
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        let parts: Vec<&str> = name.split('.').collect();
        let good = |part: &&str| {
            (1..=63).contains(&part.len())
                && part.chars().all(plain)
                && !part.starts_with('-')
                && !part.ends_with('-')
        };
        if name.len() > 253 || !parts.iter().all(good) {
            return wrong("the name of its server, in small letters, is not one");
        }
        let last = parts.last().copied().unwrap_or_default();
        // A number for an end is an address of the network, written in one of
        // its many ways.
        let number = last.starts_with(|c: char| c.is_ascii_digit());
        if parts.len() < 2 || number || HOME.contains(&last) {
            return wrong("it is not the name of a server of the Internet");
        }
        let mut under = format!("/{under}");
        if !under.ends_with('/') {
            under.push('/');
        }
        if under.contains(['?', '#']) || !stays(&under) {
            return wrong("its path is not one");
        }
        Ok(Address {
            host: server.to_owned(),
            under,
        })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "https://{}{}", self.host, self.under)
    }
}

impl Address {
    /// The server, with its port when it is said: `api.example.com`.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The server, always with its port.
    fn server(&self) -> String {
        match self.host.contains(':') {
            true => self.host.clone(),
            false => format!("{}:443", self.host),
        }
    }

    /// The whole address of a path under this one, or why it is refused.
    fn of(&self, path: &str) -> Result<String, String> {
        let path = path.strip_prefix('/').unwrap_or(path);
        let whole = format!("{}{path}", self.under);
        let (folder, _) = whole.split_once('?').unwrap_or((&whole, ""));
        if path.contains('#') || !whole.bytes().all(|b| b.is_ascii_graphic()) || !stays(folder) {
            return Err(format!(
                "{path:?} is not a path of its service: letters, digits and signs, what is \
                 special written like %20, and no `..`"
            ));
        }
        Ok(format!("https://{}{whole}", self.host))
    }
}

/// Whether a path has no part that goes back up, however it is written, and
/// begins no other address.
fn stays(path: &str) -> bool {
    let small = path.to_ascii_lowercase();
    let read = small
        .replace("%25", "%")
        .replace("%2e", ".")
        .replace("%2f", "/")
        .replace("%5c", "\\");
    path.bytes().all(|b| b.is_ascii_graphic())
        && !read.contains("//")
        && !read
            .split(['/', '\\', ';'])
            .any(|part| part == ".." || part == ".")
}

/// The header the key of the person is sent in.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Header {
    name: String,
    /// What is around the key.
    around: (String, String),
}

impl TryFrom<String> for Header {
    type Error = String;

    fn try_from(text: String) -> Result<Header, String> {
        let read = || {
            let (name, value) = text.split_once(':')?;
            let (before, after) = value.trim().split_once(KEY)?;
            let named = |c: char| c.is_ascii_alphanumeric() || c == '-';
            let plain = |text: &str| text.chars().all(|c| c == ' ' || c.is_ascii_graphic());
            let small = name.to_ascii_lowercase();
            // One that says where the request goes, or what it is, is no place
            // for a key.
            let theirs = ["host", "connection", "content-length", "transfer-encoding"];
            (!name.is_empty()
                && name.len() <= 64
                && name.chars().all(named)
                && !theirs.contains(&small.as_str())
                && value.len() <= 200
                && plain(before)
                && plain(after)
                && !after.contains(KEY))
            .then(|| Header {
                name: name.to_owned(),
                around: (before.to_owned(), after.to_owned()),
            })
        };
        read().ok_or_else(|| {
            format!(
                "{text:?} does not say how a key is sent: write \"Authorization: Bearer {KEY}\""
            )
        })
    }
}

/// What an extension asks of its service.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Call {
    /// `GET` when it is not said.
    pub method: String,
    /// Under the address of its service.
    pub path: String,
    /// What it sends.
    pub body: Option<String>,
    /// What this is; JSON when it is not said.
    #[serde(rename = "type")]
    pub kind: String,
}

/// What its service answered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Answer {
    /// The status: `200` when all is well, a text as all the rest. A redirect
    /// is not followed, and is one more status.
    pub status: String,
    /// What it says it is: `application/json`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The text of it.
    pub body: String,
}

/// A request made ready by VYRON: nothing in it was not looked at.
#[derive(Clone, PartialEq, Eq)]
pub struct Ready {
    /// One of the usual ones.
    pub method: &'static str,
    /// The server, as `name:port`.
    pub server: String,
    /// All of it.
    pub address: String,
    /// The header of the key, and its value.
    pub key: Option<(String, String)>,
    /// What is sent, and what it is.
    pub body: Option<(String, String)>,
}

impl fmt::Debug for Ready {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the key.
        write!(f, "{} {}", self.method, self.address)
    }
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The address leads to this computer, or to the network around it.
    AtHome,
    /// It did not come in time.
    Late,
    /// The answer is larger than [`MOST_READ`].
    TooBig,
    /// Something else: what.
    Other(String),
}

impl From<ureq::Error> for Trouble {
    fn from(e: ureq::Error) -> Trouble {
        match e {
            e if led_home(&e) => Trouble::AtHome,
            ureq::Error::Timeout(_) => Trouble::Late,
            ureq::Error::BodyExceedsLimit(_) => Trouble::TooBig,
            e => Trouble::Other(e.to_string()),
        }
    }
}

/// What makes the requests: the network, or a made-up one in the tests.
pub trait Reach: Send + Sync {
    /// Makes one, within this time.
    fn call(&self, ready: &Ready, within: Duration) -> Result<Answer, Trouble>;
}

/// How an extension talks to its service, for a command the person asked for.
#[derive(Clone)]
pub struct Talk {
    /// What makes its requests.
    pub reach: Arc<dyn Reach>,
    /// The key the person gave for its service, if they did.
    pub key: Option<String>,
}

impl fmt::Debug for Talk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the key.
        f.write_str("Talk")
    }
}

/// The network of this computer: public servers only, redirects not followed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Network;

impl Reach for Network {
    fn call(&self, ready: &Ready, within: Duration) -> Result<Answer, Trouble> {
        let since = Instant::now();
        let client = |within| {
            let client = Client::new(Wait::Within(within)).named("extension");
            client.no_redirects().only_public().agent()
        };
        let mut agent = client(within);
        // Then the proxy finds the server, and it may be at home.
        if agent.config().proxy().is_some() {
            if is_at_home(&ready.server, within) {
                return Err(Trouble::AtHome);
            }
            agent = client(within.saturating_sub(since.elapsed()));
        }
        ask(&agent, ready)
    }
}

/// Makes a request with this agent.
fn ask(agent: &ureq::Agent, ready: &Ready) -> Result<Answer, Trouble> {
    let mut request = ureq::http::Request::builder()
        .method(ready.method)
        .uri(&ready.address);
    if let Some((name, value)) = &ready.key {
        request = request.header(name, value);
    }
    if let Some((_, kind)) = &ready.body {
        request = request.header("Content-Type", kind);
    }
    let wrong = |e: ureq::http::Error| Trouble::Other(e.to_string());
    let mut answer = match &ready.body {
        Some((text, _)) => agent.run(request.body(text.as_str()).map_err(wrong)?)?,
        // A server expects a body from these three: it is told that there is
        // none, rather than sent nothing in pieces.
        None if ["POST", "PUT", "PATCH"].contains(&ready.method) => {
            agent.run(request.body("").map_err(wrong)?)?
        }
        None => agent.run(request.body(()).map_err(wrong)?)?,
    };
    let kind = answer.headers().get("content-type");
    let kind = kind.and_then(|kind| kind.to_str().ok());
    let kind = kind.unwrap_or_default().to_owned();
    let reader = answer.body_mut().with_config().limit(MOST_READ as u64);
    let body = reader.read_to_vec()?;
    Ok(Answer {
        status: answer.status().as_u16().to_string(),
        kind,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

/// What the person may have to know: in English, in French, in Spanish.
type Said = [&'static str; 3];

const ALONE: Said = [
    "nothing leaves from a command that runs by itself",
    "rien ne part d'une commande qui se lance toute seule",
    "nada sale de un comando que se ejecuta solo",
];
const NO_KEY: Said = [
    "the key of its service is missing: give it in the card of the extension",
    "la clé de son service manque : donnez-la dans la carte de l'extension",
    "falta la clave de su servicio: dala en la tarjeta de la extensión",
];
const BAD_KEY: Said = [
    "the key of its service has characters a key cannot have",
    "la clé de son service a des caractères qu'une clé ne peut pas avoir",
    "la clave de su servicio tiene caracteres que una clave no puede tener",
];
const AT_HOME: Said = [
    "its address leads to this computer or to your network, not to the Internet",
    "son adresse mène à cet ordinateur ou à votre réseau, pas à Internet",
    "su dirección lleva a este ordenador o a tu red, no a Internet",
];
const LATE: Said = [
    "its service took too long to answer",
    "son service a mis trop de temps à répondre",
    "su servicio tardó demasiado en responder",
];
const TOO_BIG: Said = [
    "the answer of its service is too large",
    "la réponse de son service est trop grosse",
    "la respuesta de su servicio es demasiado grande",
];

/// The service of a command while it runs.
pub(crate) struct Line {
    service: Service,
    /// Nothing leaves without it.
    talk: Option<Talk>,
    /// The language of the person: its place in [`Said`].
    locale: usize,
    calls: usize,
    /// How long it waited for its answers.
    pub waited: Duration,
}

impl Line {
    pub fn new(service: Service, talk: Option<Talk>, locale: &str) -> Line {
        let known = ["en", "fr", "es"].iter().position(|l| *l == locale);
        Line {
            service,
            talk: talk.map(|talk| Talk {
                key: talk.key.filter(|key| !key.is_empty()),
                ..talk
            }),
            locale: known.unwrap_or_default(),
            calls: 0,
            waited: Duration::ZERO,
        }
    }

    fn said(&self, what: Said) -> String {
        what[self.locale].to_owned()
    }

    /// Makes a request of the extension: its answer, or why there is none; and
    /// a line that says what left, for the person, when something did.
    pub fn call(&mut self, call: Call) -> (Result<Answer, String>, Option<String>) {
        let Some(talk) = self.talk.clone() else {
            return (Err(self.said(ALONE)), None);
        };
        let ready = match self.ready(call, talk.key.as_deref()) {
            Ok(ready) => ready,
            Err(why) => return (Err(why), None),
        };
        self.calls += 1;
        let since = Instant::now();
        let within = ANSWERS_IN.min(WAITS.saturating_sub(self.waited));
        let answer = talk.reach.call(&ready, within);
        self.waited += since.elapsed();
        // The key never comes back, from a server that repeats what it is sent
        // either.
        let without_key = |text: String| match &talk.key {
            Some(key) if text.contains(key.as_str()) => text.replace(key.as_str(), "•••"),
            _ => text,
        };
        let answer = answer
            .map(|answer| Answer {
                status: answer.status,
                kind: without_key(answer.kind),
                body: without_key(answer.body),
            })
            .map_err(|why| match why {
                Trouble::AtHome => self.said(AT_HOME),
                Trouble::Late => self.said(LATE),
                Trouble::TooBig => self.said(TOO_BIG),
                Trouble::Other(why) => without_key(why),
            });
        // What follows `?` may be what the person wrote: it is not kept.
        let shown = ready.address.split('?').next().unwrap_or_default();
        let said = match &answer {
            Ok(answer) => format!("{} {shown} → {}", ready.method, answer.status),
            Err(why) => format!("{} {shown}: {why}", ready.method),
        };
        (answer, Some(said))
    }

    fn ready(&self, call: Call, key: Option<&str>) -> Result<Ready, String> {
        if self.calls == MOST_CALLS {
            return Err(format!("no more than {MOST_CALLS} requests for a command"));
        }
        if self.waited >= WAITS {
            return Err(self.said(LATE));
        }
        let asked = match call.method.as_str() {
            "" => "GET",
            asked => asked,
        };
        let known = METHODS.iter().find(|m| m.eq_ignore_ascii_case(asked));
        let Some(method) = known.copied() else {
            return Err(format!("{asked:?}: it may be {}", METHODS.join(", ")));
        };
        let address = self.service.address.of(&call.path)?;
        let key = match (&self.service.key, key) {
            (None, _) => None,
            (Some(_), None) => return Err(self.said(NO_KEY)),
            (Some(header), Some(key)) => {
                if !key.bytes().all(|b| b.is_ascii_graphic()) {
                    return Err(self.said(BAD_KEY));
                }
                let (before, after) = &header.around;
                Some((header.name.clone(), format!("{before}{key}{after}")))
            }
        };
        if call.body.as_ref().is_some_and(|b| b.len() > MOST_SENT) {
            return Err(format!("no more than {MOST_SENT} bytes in a request"));
        }
        let kind = match call.kind.as_str() {
            "" => "application/json".to_owned(),
            kind if kind.len() <= 200 && kind.chars().all(|c| c == ' ' || c.is_ascii_graphic()) => {
                kind.to_owned()
            }
            kind => return Err(format!("{kind:?} is not a type")),
        };
        // These two carry nothing.
        let body = call.body.filter(|_| !matches!(method, "GET" | "HEAD"));
        Ok(Ready {
            method,
            server: self.service.address.server(),
            address,
            key,
            body: body.map(|body| (body, kind)),
        })
    }
}

#[cfg(test)]
mod tests;
