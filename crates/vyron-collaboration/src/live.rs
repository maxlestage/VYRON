//! Hearing what happens as it does, and saying who is there.
//!
//! A thread keeps the talk open, and opens it again when it is cut: the server
//! then tells what was missed, from the last number heard. The window is given
//! what comes, and waits for nothing.

use crate::client::{Client, Trouble};
use crate::wire::*;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};
use vyron_net::line::Line;
use vyron_platform_core::WorkspaceId;

/// How long opening the line may take.
const OPENS: Duration = Duration::from_secs(20);
/// How long a reading waits: what the window says goes within that time.
const WAITS: Duration = Duration::from_millis(150);
/// How often the person is said to be there: well before the server forgets.
const AGAIN: Duration = Duration::from_secs(PRESENT_FOR as u64 / 3);
/// Without a word for this long, the line is dead: the server says something
/// every twenty seconds.
const SILENT: Duration = Duration::from_secs(70);
/// The longest wait before trying again.
const LONGEST: Duration = Duration::from_secs(60);

/// What is heard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// The server tells something.
    Told(Tell),
    /// The talk is open.
    Open,
    /// It is not, and will be tried again after this long.
    Cut(Trouble, Duration),
    /// The server does not want this computer any more: it is not tried again.
    Over(Trouble),
}

/// Where the person is, and what they follow.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Now {
    /// They follow this one, from after this number.
    Watch(WorkspaceId, u64),
    /// They are there, at this file.
    Here(WorkspaceId, Option<String>),
    /// They are not any more.
    Leave(WorkspaceId),
    /// What goes on in the window.
    Works(Vec<Work>),
}

/// A talk that lasts until it is dropped.
pub struct Live {
    say: Sender<Now>,
}

impl Live {
    /// Opens it. `hear` is given what comes, on the thread of the talk; the
    /// talk ends when it says no.
    pub fn start(
        client: Client,
        hear: impl FnMut(Heard) -> bool + Send + 'static,
    ) -> std::io::Result<Live> {
        let (say, said) = channel();
        std::thread::Builder::new()
            .name("vyron-team-live".into())
            .spawn(move || {
                Talk {
                    client,
                    said,
                    hear,
                    follows: BTreeMap::new(),
                    works: Vec::new(),
                    stale: None,
                }
                .run();
            })?;
        Ok(Live { say })
    }

    /// Follows a workspace: what happened after this number, then what comes.
    /// 0 for only what comes.
    pub fn watch(&self, workspace: WorkspaceId, after: u64) {
        let _ = self.say.send(Now::Watch(workspace, after));
    }

    /// Says that the person is there, at this file when they say it.
    pub fn here(&self, workspace: WorkspaceId, file: Option<String>) {
        let _ = self.say.send(Now::Here(workspace, file));
    }

    /// Says what goes on in the window, all of it, for the console of the
    /// person. Nothing is said until this is.
    pub fn works(&self, works: Vec<Work>) {
        let _ = self.say.send(Now::Works(works));
    }

    /// Leaves a workspace: neither there, nor told.
    pub fn leave(&self, workspace: WorkspaceId) {
        let _ = self.say.send(Now::Leave(workspace));
    }
}

/// What is followed in a workspace.
#[derive(Default)]
struct Follow {
    heard: u64,
    /// Whether the person is there, and at which file.
    here: Option<Option<String>>,
}

struct Talk<F> {
    client: Client,
    said: Receiver<Now>,
    hear: F,
    follows: BTreeMap<WorkspaceId, Follow>,
    /// What goes on in the window, once it was said.
    works: Vec<Work>,
    /// The session the server did not want.
    stale: Option<String>,
}

/// Why a talk ended.
enum End {
    /// The window does not want it any more.
    Left,
    /// The line was cut.
    Cut(Trouble),
}

impl<F: FnMut(Heard) -> bool> Talk<F> {
    fn run(mut self) {
        let mut wait = Duration::from_secs(1);
        loop {
            let start = Instant::now();
            let trouble = match self.talk() {
                End::Left => return,
                End::Cut(trouble) => trouble,
            };
            let over = matches!(
                trouble,
                Trouble::Refused(Refusal::Session)
                    | Trouble::Another
                    | Trouble::Key
                    | Trouble::BadAddress
                    | Trouble::InClear
            );
            if over {
                (self.hear)(Heard::Over(trouble));
                return;
            }
            // One that lasted was a good one: it is tried again soon.
            if start.elapsed() > LONGEST {
                wait = Duration::from_secs(1);
            }
            if !(self.hear)(Heard::Cut(trouble, wait)) {
                return;
            }
            // What the window says meanwhile is kept for the next one.
            let until = Instant::now() + wait;
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                match self.said.recv_timeout(left) {
                    Ok(now) => {
                        self.note(now);
                    }
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            wait = (wait * 2).min(LONGEST);
        }
    }

    /// Keeps what the window says, and what it is for the server.
    fn note(&mut self, now: Now) -> Vec<Say> {
        match now {
            Now::Watch(workspace, after) => {
                let follow = self.follows.entry(workspace).or_default();
                follow.heard = follow.heard.max(after);
                let after = follow.heard;
                vec![Say::Watch { workspace, after }]
            }
            Now::Here(workspace, file) => {
                let follow = self.follows.entry(workspace).or_default();
                follow.here = Some(file.clone());
                vec![Say::Here { workspace, file }]
            }
            Now::Leave(workspace) => {
                self.follows.remove(&workspace);
                vec![Say::Away { workspace }]
            }
            Now::Works(works) => {
                self.works = works.clone();
                vec![Say::Works { works }]
            }
        }
    }

    /// Opens the talk with a session.
    fn open(&mut self) -> Result<WebSocket<Line>, Trouble> {
        let token = self.client.session(self.stale.take().as_deref())?;
        let place = self.client.place();
        let line = Line::open(place.to(), OPENS).map_err(|_| Trouble::Unreachable)?;
        let url = format!("ws{}/v1/live", place.web().trim_start_matches("http"));
        let mut request = url.into_client_request().map_err(|_| Trouble::BadAddress)?;
        let bearer = format!("Bearer {token}").parse();
        let bearer = bearer.map_err(|_| Trouble::NotOne)?;
        request.headers_mut().insert("authorization", bearer);
        match tungstenite::client(request, line) {
            Ok((talk, _)) => Ok(talk),
            Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(answer))) => {
                match answer.status().as_u16() {
                    401 => {
                        self.stale = Some(token);
                        Err(Trouble::Refused(Refusal::Session))
                    }
                    429 => Err(Trouble::Refused(Refusal::Busy)),
                    _ => Err(Trouble::Unreachable),
                }
            }
            Err(_) => Err(Trouble::Unreachable),
        }
    }

    fn talk(&mut self) -> End {
        let mut talk = match self.open() {
            // It was over: once more, with a new one.
            Err(Trouble::Refused(Refusal::Session)) if self.stale.is_some() => match self.open() {
                Ok(talk) => talk,
                Err(trouble) => return End::Cut(trouble),
            },
            Ok(talk) => talk,
            Err(trouble) => return End::Cut(trouble),
        };
        let cut = End::Cut(Trouble::Unreachable);
        if talk.get_ref().wait(WAITS).is_err() {
            return cut;
        }
        // All that is followed is said again, from what was heard.
        let mut words: Vec<Say> = Vec::new();
        for (&workspace, follow) in &self.follows {
            let after = follow.heard;
            words.push(Say::Watch { workspace, after });
            if let Some(file) = follow.here.clone() {
                words.push(Say::Here { workspace, file });
            }
        }
        if !self.works.is_empty() {
            let works = self.works.clone();
            words.push(Say::Works { works });
        }
        if !words.into_iter().all(|say| send(&mut talk, &say)) {
            return cut;
        }
        if !(self.hear)(Heard::Open) {
            return End::Left;
        }
        let (mut spoke, mut last) = (Instant::now(), Instant::now());
        loop {
            loop {
                match self.said.try_recv() {
                    Ok(now) => {
                        if !self.note(now).iter().all(|say| send(&mut talk, say)) {
                            return cut;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        let _ = talk.close(None);
                        return End::Left;
                    }
                }
            }
            if spoke.elapsed() > AGAIN {
                spoke = Instant::now();
                for (&workspace, follow) in &self.follows {
                    if let Some(file) = follow.here.clone()
                        && !send(&mut talk, &Say::Here { workspace, file })
                    {
                        return cut;
                    }
                }
            }
            match talk.read() {
                Ok(Message::Text(text)) => {
                    last = Instant::now();
                    let Ok(tell) = serde_json::from_str::<Tell>(&text) else {
                        return End::Cut(Trouble::NotOne);
                    };
                    let number = match &tell {
                        Tell::Event(event) => Some((event.workspace, event.number)),
                        // Cut before anything happens, it goes on from there.
                        Tell::Watching { workspace, after } => Some((*workspace, *after)),
                        _ => None,
                    };
                    if let Some((workspace, number)) = number
                        && let Some(follow) = self.follows.get_mut(&workspace)
                    {
                        follow.heard = follow.heard.max(number);
                    }
                    if !(self.hear)(Heard::Told(tell)) {
                        return End::Left;
                    }
                }
                // The answer to a ping goes with the next reading.
                Ok(_) => last = Instant::now(),
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    if last.elapsed() > SILENT {
                        return cut;
                    }
                }
                Err(_) => return cut,
            }
        }
    }
}

fn send(talk: &mut WebSocket<Line>, say: &Say) -> bool {
    let Ok(text) = serde_json::to_string(say) else {
        return true;
    };
    talk.send(Message::text(text)).is_ok()
}
