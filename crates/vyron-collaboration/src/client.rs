//! Asking the server of one's team, in the name of the person.
//!
//! The session is opened when it is needed, and again when it is over: the
//! person gives no password, their computer signs. The calls wait for the
//! answer: they are made in a background task.

use crate::proof::{DeviceKey, to_join, to_open};
use crate::wire::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt;
use std::io::{self, Read};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use vyron_net::line::To;
use vyron_net::{Client as Http, Wait};
use vyron_platform_core::{ArtifactId, DeviceId, JobId, PersonId, ServerId, TeamId, WorkspaceId};

/// How long a question may take.
const WITHIN: Duration = Duration::from_secs(20);
/// The largest answer read: a document, written in JSON.
const MOST_ANSWER: u64 = 2 * MOST_DOCUMENT as u64;

/// Why the server did not give what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// It says why.
    Refused(Refusal),
    /// It does not answer: it is stopped, or the network is gone.
    Unreachable,
    /// Something answers, and it is not a server of VYRON; or one of another
    /// age, that this one does not understand.
    NotOne,
    /// This is not the address of a server.
    BadAddress,
    /// The address is in clear, on another computer: a session would be read
    /// on the way.
    InClear,
    /// It is not the server the person joined: another took its place.
    Another,
    /// The key of this computer cannot be read, or does not sign.
    Key,
}

/// What sends a file, once it is given it open.
pub type Gives<'a> = dyn FnMut(&mut dyn Read) -> io::Result<()> + 'a;

/// The same for several files: it is told which one, and its number of how
/// many.
pub type OpensEach<'a> = dyn FnMut(&Piece, (usize, usize), &mut Gives<'_>) -> io::Result<()> + 'a;

/// What opens a file, and gives it to what sends it.
pub type Opens<'a> =
    dyn FnMut(&mut dyn FnMut(&mut dyn Read) -> io::Result<()>) -> io::Result<()> + 'a;

/// Where a server is.
#[derive(Clone, PartialEq, Eq)]
pub struct Place {
    host: String,
    port: u16,
    secure: bool,
}

impl fmt::Debug for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Place({})", self.web())
    }
}

impl Place {
    /// Reads the address a person gives: `team.example.com`,
    /// `https://team.example.com:7447`. In HTTPS, but on this computer.
    pub fn parse(text: &str) -> Result<Place, Trouble> {
        let text = text.trim().trim_end_matches('/');
        let (scheme, rest) = match text.split_once("://") {
            Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
            None => (String::new(), text),
        };
        let (host, port) = match rest.strip_prefix('[') {
            Some(inside) => {
                let (host, after) = inside.split_once(']').ok_or(Trouble::BadAddress)?;
                (host.to_owned(), after.strip_prefix(':'))
            }
            None => match rest.split_once(':') {
                Some((host, port)) => (host.to_owned(), Some(port)),
                None => (rest.to_owned(), None),
            },
        };
        let host = host.to_ascii_lowercase();
        let letters = |b: u8| b.is_ascii_alphanumeric() || b".-:".contains(&b);
        if host.is_empty() || host.len() > 253 || !host.bytes().all(letters) {
            return Err(Trouble::BadAddress);
        }
        let here = host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        let secure = match (scheme.as_str(), here) {
            ("https", _) | ("", false) => true,
            ("http" | "", true) => false,
            ("http", false) => return Err(Trouble::InClear),
            _ => return Err(Trouble::BadAddress),
        };
        let port = match port {
            Some(port) => port.parse().map_err(|_| Trouble::BadAddress)?,
            None if secure => 443,
            None => 7447,
        };
        Ok(Place { host, port, secure })
    }

    /// As it is shown, and kept.
    pub fn web(&self) -> String {
        let host = match self.host.contains(':') {
            true => format!("[{}]", self.host),
            false => self.host.clone(),
        };
        match (self.secure, self.port) {
            (true, 443) => format!("https://{host}"),
            (true, port) => format!("https://{host}:{port}"),
            (false, port) => format!("http://{host}:{port}"),
        }
    }

    /// The name of the server alone.
    pub fn host(&self) -> &str {
        &self.host
    }

    pub(crate) fn to(&self) -> To<'_> {
        To {
            host: &self.host,
            port: self.port,
            secure: self.secure,
        }
    }

    fn agent(&self) -> ureq::Agent {
        Http::new(Wait::Within(WITHIN))
            .no_redirects()
            .direct(!self.secure)
            .agent()
    }

    /// Asks something, once.
    fn ask<T: DeserializeOwned>(
        &self,
        way: &str,
        path: &str,
        token: Option<&str>,
        what: Option<String>,
    ) -> Result<T, Trouble> {
        let mut request = ureq::http::Request::builder()
            .method(way)
            .uri(format!("{}{path}", self.web()))
            .header("Accept", "application/json");
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let request = request.header("Content-Type", "application/json");
        let request = request
            .body(what.unwrap_or_default())
            .map_err(|_| Trouble::BadAddress)?;
        // What went wrong on the way says the address of a proxy, sometimes
        // with its password: only that nothing came is kept.
        let mut answer = self
            .agent()
            .run(request)
            .map_err(|_| Trouble::Unreachable)?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(MOST_ANSWER)
            .read_to_vec();
        let body = body.map_err(|_| Trouble::Unreachable)?;
        match status {
            200 => serde_json::from_slice(&body).map_err(|_| Trouble::NotOne),
            // Nothing to say: `null` is read as nothing.
            204 => serde_json::from_str("null").map_err(|_| Trouble::NotOne),
            502..=504 => Err(Trouble::Unreachable),
            _ => {
                let refusal: Result<Refusal, _> = serde_json::from_slice(&body);
                Err(refusal.map_or(Trouble::NotOne, Trouble::Refused))
            }
        }
    }

    /// Sends a content, or asks for one, once: what is answered.
    fn stream(
        &self,
        path: &str,
        token: &str,
        size: u64,
        send: Option<&mut dyn Read>,
    ) -> Result<ureq::http::Response<ureq::Body>, Trouble> {
        let (way, wait) = match send {
            Some(_) => ("PUT", Wait::UploadOf(size)),
            None => ("GET", Wait::DownloadOf(size)),
        };
        let agent = Http::new(wait).no_redirects().direct(!self.secure).agent();
        let request = ureq::http::Request::builder()
            .method(way)
            .uri(format!("{}{path}", self.web()))
            .header("Authorization", format!("Bearer {token}"));
        let answer = match send {
            Some(from) => {
                let request = request.header("Content-Length", size);
                let request = request.body(ureq::SendBody::from_reader(from));
                agent.run(request.map_err(|_| Trouble::BadAddress)?)
            }
            None => agent.run(request.body(()).map_err(|_| Trouble::BadAddress)?),
        };
        let mut answer = answer.map_err(|_| Trouble::Unreachable)?;
        match answer.status().as_u16() {
            200 | 204 => Ok(answer),
            502..=504 => Err(Trouble::Unreachable),
            _ => {
                let body = answer.body_mut().with_config().limit(MOST_ANSWER);
                let body = body.read_to_vec().map_err(|_| Trouble::Unreachable)?;
                let refusal: Result<Refusal, _> = serde_json::from_slice(&body);
                Err(refusal.map_or(Trouble::NotOne, Trouble::Refused))
            }
        }
    }

    /// Who the server is.
    pub fn hello(&self) -> Result<Hello, Trouble> {
        let hello: Hello = self.ask("GET", "/v1/hello", None, None)?;
        match hello.api {
            VERSION => Ok(hello),
            _ => Err(Trouble::NotOne),
        }
    }

    /// Joins it, with an invitation: a person comes, or brings this computer.
    pub fn join(
        &self,
        invitation: &str,
        name: &str,
        device: &str,
        key: &DeviceKey,
    ) -> Result<Account, Trouble> {
        let hello = self.hello()?;
        let invitation = invitation.trim();
        let text = to_join(hello.server, invitation, key.public());
        let join = Join {
            invitation: invitation.to_owned(),
            name: name.trim().to_owned(),
            device: device.trim().to_owned(),
            key: key.public().to_owned(),
            signature: key.sign(&text).map_err(|_| Trouble::Key)?,
        };
        let joined: Joined = self.ask("POST", "/v1/join", None, Some(written(&join)?))?;
        Ok(Account {
            web: self.web(),
            server: hello.server,
            called: hello.name,
            person: joined.person,
            device: joined.device,
        })
    }
}

fn written(what: &impl Serialize) -> Result<String, Trouble> {
    serde_json::to_string(what).map_err(|_| Trouble::BadAddress)
}

/// The place of a person on a server, from this computer. Its key is not here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// The address of the server.
    pub web: String,
    /// Its identity.
    pub server: ServerId,
    /// Its name.
    pub called: String,
    /// Who the person is there.
    pub person: PersonId,
    /// Which computer this is.
    pub device: DeviceId,
}

/// Someone who asks: an account, and its key.
#[derive(Clone)]
pub struct Client {
    place: Place,
    account: Arc<Account>,
    key: DeviceKey,
    session: Arc<Mutex<Option<String>>>,
}

impl Client {
    /// The one of this account.
    pub fn new(account: Account, key: DeviceKey) -> Result<Client, Trouble> {
        Ok(Client {
            place: Place::parse(&account.web)?,
            account: Arc::new(account),
            key,
            session: Arc::default(),
        })
    }

    /// Whose it is.
    pub fn account(&self) -> &Account {
        &self.account
    }

    /// Where the server is.
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// The session, opened when there is none. `stale` is one the server did
    /// not want any more.
    pub(crate) fn session(&self, stale: Option<&str>) -> Result<String, Trouble> {
        // Whoever comes meanwhile waits for it, and does not open another.
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(there) = session.as_deref()
            && Some(there) != stale
        {
            return Ok(there.to_owned());
        }
        *session = None;
        // The one that answers at this address may have changed: nothing is
        // signed for another.
        if self.place.hello()?.server != self.account.server {
            return Err(Trouble::Another);
        }
        let device = self.account.device;
        let draw = written(&Draw { device })?;
        let drawn: Drawn = self.place.ask("POST", "/v1/draw", None, Some(draw))?;
        let text = to_open(self.account.server, device, &drawn.drawn);
        let open = Open {
            device,
            signature: self.key.sign(&text).map_err(|_| Trouble::Key)?,
            drawn: drawn.drawn,
        };
        let open = written(&open)?;
        let opened: Session = self.place.ask("POST", "/v1/session", None, Some(open))?;
        *session = Some(opened.token.clone());
        Ok(opened.token)
    }

    /// Asks something; once more with a new session when that one was over.
    fn ask<T: DeserializeOwned>(
        &self,
        way: &str,
        path: &str,
        what: Option<String>,
    ) -> Result<T, Trouble> {
        let token = self.session(None)?;
        let first = self.place.ask(way, path, Some(&token), what.clone());
        if !matches!(first, Err(Trouble::Refused(Refusal::Session))) {
            return first;
        }
        let token = self.session(Some(&token))?;
        self.place.ask(way, path, Some(&token), what)
    }

    fn send<T: DeserializeOwned>(
        &self,
        way: &str,
        path: &str,
        what: &impl Serialize,
    ) -> Result<T, Trouble> {
        self.ask(way, path, Some(written(what)?))
    }

    /// The person, and what they reach.
    pub fn me(&self) -> Result<Me, Trouble> {
        self.ask("GET", "/v1/me", None)
    }

    /// Invites another computer of the person.
    pub fn invite_device(&self) -> Result<Invitation, Trouble> {
        self.send("POST", "/v1/me/invitations", &())
    }

    /// Asks for a code to come in the console in a browser.
    pub fn console_code(&self) -> Result<Code, Trouble> {
        self.send("POST", "/v1/me/console", &())
    }

    /// Takes one of their computers out.
    pub fn forget_device(&self, device: DeviceId) -> Result<(), Trouble> {
        self.ask("DELETE", &format!("/v1/devices/{device}"), None)
    }

    /// Makes a team.
    pub fn make_team(&self, name: &str) -> Result<TeamId, Trouble> {
        let make = Make {
            name: name.to_owned(),
            remote: None,
        };
        let made: Made = self.send("POST", "/v1/teams", &make)?;
        made.id.parse().map_err(|_| Trouble::NotOne)
    }

    /// Who is in a team.
    pub fn team(&self, team: TeamId) -> Result<Team, Trouble> {
        self.ask("GET", &format!("/v1/teams/{team}"), None)
    }

    /// Invites someone in a team.
    pub fn invite(&self, team: TeamId, role: Role) -> Result<Invitation, Trouble> {
        let path = format!("/v1/teams/{team}/invitations");
        self.send("POST", &path, &Invite { role })
    }

    /// Changes what someone is in a team.
    pub fn set_role(&self, team: TeamId, person: PersonId, role: Role) -> Result<(), Trouble> {
        let path = format!("/v1/teams/{team}/people/{person}");
        self.send("PUT", &path, &SetRole { role })
    }

    /// Takes someone out of a team, or leaves it.
    pub fn take_out(&self, team: TeamId, person: PersonId) -> Result<(), Trouble> {
        self.ask("DELETE", &format!("/v1/teams/{team}/people/{person}"), None)
    }

    /// Makes a workspace, for a project whose Git address is this one.
    pub fn make_workspace(
        &self,
        team: TeamId,
        name: &str,
        remote: Option<&str>,
    ) -> Result<WorkspaceId, Trouble> {
        let make = Make {
            name: name.to_owned(),
            remote: remote.map(str::to_owned),
        };
        let made: Made = self.send("POST", &format!("/v1/teams/{team}/workspaces"), &make)?;
        made.id.parse().map_err(|_| Trouble::NotOne)
    }

    /// Says where the project of a workspace is for Git now.
    pub fn set_address(&self, workspace: WorkspaceId, remote: &str) -> Result<(), Trouble> {
        let address = Address {
            remote: remote.to_owned(),
        };
        self.send(
            "PUT",
            &format!("/v1/workspaces/{workspace}/address"),
            &address,
        )
    }

    /// Decides what someone may do with a workspace.
    pub fn set_access(
        &self,
        workspace: WorkspaceId,
        person: PersonId,
        access: Option<Access>,
    ) -> Result<(), Trouble> {
        let path = format!("/v1/workspaces/{workspace}/people/{person}");
        self.send("PUT", &path, &SetAccess { access })
    }

    /// A document of a workspace.
    pub fn document(&self, workspace: WorkspaceId, name: &str) -> Result<Document, Trouble> {
        let path = format!("/v1/workspaces/{workspace}/documents/{name}");
        self.ask("GET", &path, None)
    }

    /// Writes a document over what was read.
    pub fn write(
        &self,
        workspace: WorkspaceId,
        name: &str,
        write: &Write,
    ) -> Result<Written, Trouble> {
        let path = format!("/v1/workspaces/{workspace}/documents/{name}");
        self.send("PUT", &path, write)
    }

    /// Gives a workflow to the workers of the team.
    pub fn ask_job(&self, workspace: WorkspaceId, ask: &AskJob) -> Result<JobId, Trouble> {
        let made: Made = self.send("POST", &format!("/v1/workspaces/{workspace}/jobs"), ask)?;
        made.id.parse().map_err(|_| Trouble::NotOne)
    }

    /// What the workers did, and do.
    pub fn jobs(&self, workspace: WorkspaceId) -> Result<Jobs, Trouble> {
        self.ask("GET", &format!("/v1/workspaces/{workspace}/jobs"), None)
    }

    /// One of them, with what it wrote.
    pub fn job(&self, workspace: WorkspaceId, job: JobId) -> Result<Job, Trouble> {
        self.ask(
            "GET",
            &format!("/v1/workspaces/{workspace}/jobs/{job}"),
            None,
        )
    }

    /// Stops one.
    pub fn stop_job(&self, workspace: WorkspaceId, job: JobId) -> Result<(), Trouble> {
        self.ask(
            "DELETE",
            &format!("/v1/workspaces/{workspace}/jobs/{job}"),
            None,
        )
    }

    /// As a worker: takes a job, when there is one.
    pub fn take_job(&self) -> Result<Option<Given>, Trouble> {
        self.send("POST", "/v1/jobs", &())
    }

    /// As a worker: says how it goes.
    pub fn tell_job(&self, job: JobId, told: &TellJob) -> Result<GoesOn, Trouble> {
        self.send("PUT", &format!("/v1/jobs/{job}"), told)
    }

    /// Sends files to the team: only what the server does not have. `open`
    /// opens one of them, and is told which it is of how many.
    pub fn send_files(
        &self,
        workspace: WorkspaceId,
        keep: &Keep,
        open: &mut OpensEach<'_>,
    ) -> Result<(), Trouble> {
        let missing = self.keep(workspace, keep)?.missing;
        if missing.is_empty() {
            return Ok(());
        }
        let many = missing.len();
        for (at, print) in missing.iter().enumerate() {
            let mut files = keep.files.iter();
            let piece = files.find(|piece| piece.print == *print);
            let piece = piece.ok_or(Trouble::NotOne)?;
            self.send_content(workspace, piece, &mut |to| open(piece, (at + 1, many), to))?;
        }
        match self.keep(workspace, keep)?.missing.is_empty() {
            true => Ok(()),
            false => Err(Trouble::NotOne),
        }
    }

    /// The files the team keeps.
    pub fn artifacts(&self, workspace: WorkspaceId) -> Result<Vec<Artifact>, Trouble> {
        let path = format!("/v1/workspaces/{workspace}/artifacts");
        let all: Artifacts = self.ask("GET", &path, None)?;
        Ok(all.artifacts)
    }

    /// Keeps files for the team, or says which contents the server awaits
    /// first.
    pub fn keep(&self, workspace: WorkspaceId, keep: &Keep) -> Result<Awaited, Trouble> {
        self.send(
            "POST",
            &format!("/v1/workspaces/{workspace}/artifacts"),
            keep,
        )
    }

    /// Takes files away from the team.
    pub fn drop_artifact(&self, workspace: WorkspaceId, id: ArtifactId) -> Result<(), Trouble> {
        let path = format!("/v1/workspaces/{workspace}/artifacts/{id}");
        self.ask("DELETE", &path, None)
    }

    /// Asks with a session, and once more with a new one when it was over.
    fn with_session<T>(
        &self,
        ask: &mut dyn FnMut(&str) -> Result<T, Trouble>,
    ) -> Result<T, Trouble> {
        let token = self.session(None)?;
        match ask(&token) {
            Err(Trouble::Refused(Refusal::Session)) => ask(&self.session(Some(&token))?),
            done => done,
        }
    }

    /// Sends the content of a file: `open` opens it, and gives it to what it
    /// is given, from its start.
    pub fn send_content(
        &self,
        workspace: WorkspaceId,
        piece: &Piece,
        open: &mut Opens<'_>,
    ) -> Result<(), Trouble> {
        let path = format!("/v1/workspaces/{workspace}/contents/{}", piece.print);
        self.with_session(&mut |token| {
            let mut sent = Err(Trouble::Refused(Refusal::Missing));
            let opened = open(&mut |from| {
                let answer = self.place.stream(&path, token, piece.size, Some(from));
                sent = answer.map(|_| ());
                Ok(())
            });
            opened.map_err(|_| Trouble::Refused(Refusal::Missing))?;
            sent
        })
    }

    /// The content of a file, to be read, and checked by the one who reads.
    /// It gives no more than what its size says, and one byte.
    pub fn content(
        &self,
        workspace: WorkspaceId,
        piece: &Piece,
    ) -> Result<impl Read + use<>, Trouble> {
        let path = format!("/v1/workspaces/{workspace}/contents/{}", piece.print);
        let answer =
            self.with_session(&mut |token| self.place.stream(&path, token, piece.size, None))?;
        Ok(answer.into_body().into_reader().take(piece.size + 1))
    }

    /// Puts what is here and what is there together, and writes that on the
    /// server: `join` is given what the server has, and says what it should
    /// have. Asked again when someone writes meanwhile. What the server has in
    /// the end, and how many times it was written.
    pub fn bring_together(
        &self,
        workspace: WorkspaceId,
        name: &str,
        join: &mut dyn FnMut(&Document) -> Option<String>,
    ) -> Result<Document, Trouble> {
        // Someone who writes without end does not keep the window for ever.
        const TRIES: usize = 20;
        for _ in 0..TRIES {
            let there = self.document(workspace, name)?;
            let Some(text) = join(&there).filter(|text| *text != there.text) else {
                return Ok(there);
            };
            let write = Write {
                over: there.written,
                text,
            };
            match self.write(workspace, name, &write) {
                Ok(written) => {
                    return Ok(Document {
                        written: written.written,
                        text: write.text,
                        ..there
                    });
                }
                Err(Trouble::Refused(Refusal::Changed { .. })) => {}
                Err(trouble) => return Err(trouble),
            }
        }
        Err(Trouble::Refused(Refusal::Busy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_in_https_but_on_this_computer() {
        let web = |text: &str| Place::parse(text).map(|place| place.web());
        for (text, wanted) in [
            ("team.example.com", "https://team.example.com"),
            (" https://Team.Example.com/ ", "https://team.example.com"),
            ("team.example.com:7447", "https://team.example.com:7447"),
            ("192.168.1.4:7447", "https://192.168.1.4:7447"),
            ("localhost", "http://localhost:7447"),
            ("127.0.0.1:80", "http://127.0.0.1:80"),
            ("http://[::1]:7447", "http://[::1]:7447"),
            ("https://127.0.0.1", "https://127.0.0.1"),
        ] {
            assert_eq!(web(text).as_deref(), Ok(wanted), "{text}");
            assert_eq!(web(wanted).as_deref(), Ok(wanted), "read again");
        }
        for text in ["http://team.example.com", "http://192.168.1.4:7447"] {
            assert_eq!(web(text), Err(Trouble::InClear), "{text}");
        }
        for text in [
            "",
            "https://",
            "ftp://a.example.com",
            "nora:x@team.example.com",
            "team.example.com/path",
            "a b",
            "team.example.com:port",
            "[::1",
            "team.example.com:99999",
        ] {
            assert_eq!(web(text), Err(Trouble::BadAddress), "{text}");
        }
    }
}
