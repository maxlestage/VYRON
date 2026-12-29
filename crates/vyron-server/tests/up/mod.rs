//! A real server, on this computer, and people who ask it.

// Each test uses what it needs of it.
#![allow(dead_code)]

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::io::{Read, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};
use vyron_collaboration::proof::{DeviceKey, to_join, to_open};
use vyron_collaboration::wire::*;
use vyron_net::{Client, Wait};
use vyron_platform_core::{TeamId, WorkspaceId};
use vyron_server::settings::Settings;
use vyron_server::store::Store;
use vyron_server::{kept, serve};

/// A server that answers until it is dropped.
pub struct Up {
    pub folder: PathBuf,
    pub at: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    keep: bool,
}

/// A folder of its own, for a server.
pub fn folder() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("vyron-server-{}-{next}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

impl Up {
    /// A new one.
    pub fn new() -> Up {
        let folder = folder();
        Store::create(&kept(&folder), "The shop").unwrap();
        Up::on(folder)
    }

    /// One that answers there by itself, as a program of its own.
    pub fn elsewhere(folder: PathBuf, at: SocketAddr) -> Up {
        Up {
            folder,
            at,
            stop: None,
            thread: None,
            keep: false,
        }
    }

    /// The one of this folder.
    pub fn on(folder: PathBuf) -> Up {
        let settings = Settings {
            listen: "127.0.0.1:0".parse().unwrap(),
            ..Settings::default()
        };
        Up::with(folder, settings)
    }

    pub fn with(folder: PathBuf, settings: Settings) -> Up {
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let (told, at) = std::sync::mpsc::channel();
        let place = folder.clone();
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            let stopped = async {
                let _ = stopped.await;
            };
            let told = move |at| told.send(at).unwrap();
            runtime
                .block_on(serve(&place, &settings, told, stopped))
                .unwrap();
        });
        let at = at.recv_timeout(Duration::from_secs(20)).unwrap();
        Up {
            folder,
            at,
            stop: Some(stop),
            thread: Some(thread),
            keep: false,
        }
    }

    /// Stops it, and gives its folder back.
    pub fn down(mut self) -> PathBuf {
        self.keep = true;
        self.folder.clone()
    }

    pub fn store(&self) -> Store {
        Store::open(&kept(&self.folder)).unwrap()
    }

    /// Someone who runs the server.
    pub fn admin(&self, name: &str) -> One {
        let invitation = self.store().invite_admin().unwrap().invitation;
        self.join(&invitation, name).unwrap()
    }

    /// Someone comes with this invitation, on a new computer.
    pub fn join(&self, invitation: &str, name: &str) -> Result<One, Refusal> {
        let key = DeviceKey::new().unwrap();
        let hello: Hello = ask(self.at, "GET", "/v1/hello", None, &()).unwrap();
        let text = to_join(hello.server, invitation, key.public());
        let join = Join {
            invitation: invitation.into(),
            name: name.into(),
            device: "laptop".into(),
            key: key.public().into(),
            signature: key.sign(&text).unwrap(),
        };
        let joined: Joined = ask(self.at, "POST", "/v1/join", None, &join)?;
        let mut one = One {
            at: self.at,
            hello,
            key,
            joined,
            token: String::new(),
        };
        one.open()?;
        Ok(one)
    }
}

impl Drop for Up {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        // The talks that last are cut with the runtime.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

/// Someone, at a computer.
pub struct One {
    pub at: SocketAddr,
    pub hello: Hello,
    pub key: DeviceKey,
    pub joined: Joined,
    pub token: String,
}

impl One {
    /// Opens a session.
    pub fn open(&mut self) -> Result<(), Refusal> {
        let device = self.joined.device;
        let drawn: Drawn = ask(self.at, "POST", "/v1/draw", None, &Draw { device })?;
        let text = to_open(self.hello.server, device, &drawn.drawn);
        let open = Open {
            device,
            signature: self.key.sign(&text).unwrap(),
            drawn: drawn.drawn,
        };
        let session: Session = ask(self.at, "POST", "/v1/session", None, &open)?;
        self.token = session.token;
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Refusal> {
        ask(self.at, "GET", path, Some(&self.token), &())
    }

    pub fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        what: &impl Serialize,
    ) -> Result<T, Refusal> {
        ask(self.at, "POST", path, Some(&self.token), what)
    }

    pub fn put<T: DeserializeOwned>(
        &self,
        path: &str,
        what: &impl Serialize,
    ) -> Result<T, Refusal> {
        ask(self.at, "PUT", path, Some(&self.token), what)
    }

    pub fn delete(&self, path: &str) -> Result<(), Refusal> {
        ask(self.at, "DELETE", path, Some(&self.token), &())
    }

    /// Makes a team, and a workspace in it.
    pub fn makes(&self, team: &str) -> (TeamId, WorkspaceId) {
        let make = |name: &str| Make {
            name: name.into(),
            remote: None,
        };
        let made: Made = self.post("/v1/teams", &make(team)).unwrap();
        let team: TeamId = made.id.parse().unwrap();
        let path = format!("/v1/teams/{team}/workspaces");
        let made: Made = self.post(&path, &make("Shop")).unwrap();
        (team, made.id.parse().unwrap())
    }

    pub fn invites(&self, team: TeamId, role: Role) -> String {
        let path = format!("/v1/teams/{team}/invitations");
        let given: Invitation = self.post(&path, &Invite { role }).unwrap();
        given.invitation
    }

    pub fn reads(&self, workspace: WorkspaceId, name: &str) -> Result<Document, Refusal> {
        self.get(&format!("/v1/workspaces/{workspace}/documents/{name}"))
    }

    pub fn writes(
        &self,
        workspace: WorkspaceId,
        name: &str,
        over: u64,
        text: &str,
    ) -> Result<u64, Refusal> {
        let path = format!("/v1/workspaces/{workspace}/documents/{name}");
        let text = text.into();
        let written: Result<Written, Refusal> = self.put(&path, &Write { over, text });
        written.map(|written| written.written)
    }

    /// Opens the talk that lasts.
    pub fn listens(&self) -> Ear {
        self.tries_to_listen().unwrap()
    }

    pub fn tries_to_listen(&self) -> Result<Ear, String> {
        let url = format!("ws://{}/v1/live", self.at);
        let mut request = url.into_client_request().unwrap();
        let token = format!("Bearer {}", self.token).parse().unwrap();
        request.headers_mut().insert("authorization", token);
        let stream = TcpStream::connect(self.at).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let done = tungstenite::client(request, stream);
        done.map(|(talk, _)| Ear(talk)).map_err(|e| e.to_string())
    }
}

/// A talk that lasts.
pub struct Ear(WebSocket<TcpStream>);

impl Ear {
    pub fn say(&mut self, say: &Say) {
        let text = serde_json::to_string(say).unwrap();
        self.0.send(Message::text(text)).unwrap();
    }

    /// What is told next; none when nothing is for a while, or it is over.
    pub fn hears(&mut self, within: Duration) -> Option<Tell> {
        let start = Instant::now();
        while start.elapsed() < within {
            match self.0.read() {
                Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return None,
            }
        }
        None
    }

    /// Listens until something like this is told.
    #[track_caller]
    pub fn until(&mut self, what: &str, like: impl Fn(&Tell) -> bool) -> Tell {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if let Some(tell) = self.hears(Duration::from_millis(200))
                && like(&tell)
            {
                return tell;
            }
        }
        panic!("never told: {what}");
    }

    /// Whether the server ended it.
    pub fn is_over(&mut self) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            match self.0.read() {
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return true,
            }
        }
        false
    }
}

/// Asks the server something, and reads what it says.
pub fn ask<T: DeserializeOwned>(
    at: SocketAddr,
    way: &str,
    path: &str,
    token: Option<&str>,
    what: &impl Serialize,
) -> Result<T, Refusal> {
    let agent = Client::new(Wait::Within(Duration::from_secs(20)))
        .direct(true)
        .agent();
    let body = match way {
        "GET" | "DELETE" => String::new(),
        _ => serde_json::to_string(what).unwrap(),
    };
    let mut request = ureq::http::Request::builder()
        .method(way)
        .uri(format!("http://{at}{path}"));
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let request = request.body(body).unwrap();
    let mut answer = agent.run(request).unwrap();
    let status = answer.status().as_u16();
    let text = answer.body_mut().read_to_string().unwrap();
    if status == 204 {
        return Ok(serde_json::from_str("null").unwrap());
    }
    if status == 200 {
        return Ok(serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}: {text}")));
    }
    let refusal: Refusal =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{status} {e}: {text}"));
    assert_eq!(refusal.status(), status, "{path}: {text}");
    Err(refusal)
}

/// A browser, that keeps its cookie and runs nothing.
pub struct Browser {
    at: SocketAddr,
    pub cookie: Option<String>,
    pub language: &'static str,
}

pub struct Page {
    pub status: u16,
    pub head: BTreeMap<String, String>,
    pub body: String,
}

impl Page {
    /// The mark of its forms.
    pub fn mark(&self) -> String {
        let start = "name=\"mark\" value=\"";
        let at = self.body.find(start).expect("a form") + start.len();
        self.body[at..].split('"').next().unwrap().to_owned()
    }

    #[track_caller]
    pub fn shows(&self, parts: &[&str]) {
        for part in parts {
            assert!(self.body.contains(part), "no {part:?} in {}", self.body);
        }
    }
}

fn escaped(text: &str) -> String {
    let good = |b: u8| b.is_ascii_alphanumeric();
    text.bytes()
        .map(|b| {
            if good(b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

impl Browser {
    pub fn new(up: &Up) -> Browser {
        Browser {
            at: up.at,
            cookie: None,
            language: "en",
        }
    }

    pub fn ask(&mut self, way: &str, path: &str, form: &[(&str, &str)]) -> Page {
        let body: Vec<String> = form
            .iter()
            .map(|(name, value)| format!("{name}={}", escaped(value)))
            .collect();
        let body = body.join("&");
        let cookie = self
            .cookie
            .as_ref()
            .map_or_else(String::new, |c| format!("Cookie: a=b; {c}\r\n"));
        let mut stream = TcpStream::connect(self.at).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        write!(
            stream,
            "{way} {path} HTTP/1.1\r\nHost: {}\r\nAccept-Language: {}\r\n{cookie}Connection: close\r\n\
             Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            self.at,
            self.language,
            body.len()
        )
        .unwrap();
        // A picture is no text.
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        let status = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let head: BTreeMap<String, String> = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
            .collect();
        if let Some(set) = head.get("set-cookie") {
            self.cookie = Some(set.split(';').next().unwrap().to_owned());
        }
        Page {
            status,
            head,
            body: body.to_owned(),
        }
    }

    pub fn get(&mut self, path: &str) -> Page {
        self.ask("GET", path, &[])
    }

    /// Sends a form, and goes where it leads.
    pub fn send(&mut self, path: &str, form: &[(&str, &str)]) -> Page {
        let done = self.ask("POST", path, form);
        match done.head.get("location").cloned() {
            Some(to) if done.status == 303 => self.get(to.split('#').next().unwrap()),
            _ => done,
        }
    }

    pub fn enters(&mut self, one: &One) -> Page {
        let code: Code = one.post("/v1/me/console", &()).unwrap();
        self.send("/console/enter", &[("code", &code.code)])
    }
}
