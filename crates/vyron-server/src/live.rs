//! What is told as it happens, and who is there: `/v1/live`, a WebSocket.
//!
//! What happened is read again from what is kept, after the last number the
//! window heard: a word lost on the way, a server that starts again or a
//! window that was asleep miss nothing, and hear nothing twice. The rights are
//! looked at each time: whoever is taken out hears nothing more.

use crate::http::{No, Server, caller, token};
use crate::notices::{Word, news};
use crate::store::Caller;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use vyron_collaboration::wire::*;
use vyron_platform_core::{PersonId, WorkspaceId};

/// The longest thing a window says: what goes on in it, with the lines that
/// change.
const MOST_WORD: usize = 1024 * 1024;
/// The most workspaces one window follows.
const MOST_WATCHED: usize = 50;
/// How often the server looks whether a window is still there.
const BEAT: Duration = Duration::from_secs(20);
/// The longest name of a file that is told.
const MOST_FILE: usize = 400;

/// Someone there, through one window.
#[derive(Debug, Clone)]
struct There {
    person: PersonId,
    name: String,
    file: Option<String>,
    until: Instant,
}

/// What goes on in a window of someone.
struct Desk {
    person: PersonId,
    /// The name of the computer.
    device: String,
    works: Vec<Work>,
    /// Where it hears what the person answers.
    to: mpsc::UnboundedSender<Tell>,
}

/// What goes on in one window of a person.
#[derive(Debug, Clone)]
pub(crate) struct AtDesk {
    /// Which window.
    pub(crate) window: u64,
    /// On which computer.
    pub(crate) device: String,
    /// What goes on.
    pub(crate) works: Vec<Work>,
}

/// Who is there now, and the bell that says that something changed.
pub struct Live {
    bell: watch::Sender<u64>,
    there: Mutex<HashMap<WorkspaceId, BTreeMap<u64, There>>>,
    /// What goes on in the windows that say it. It is written nowhere, and
    /// goes with their talk.
    desks: Mutex<BTreeMap<u64, Desk>>,
    next: AtomicU64,
}

impl Live {
    pub(crate) fn new() -> Live {
        Live {
            bell: watch::Sender::new(0),
            there: Mutex::default(),
            desks: Mutex::default(),
            next: AtomicU64::new(1),
        }
    }

    /// Something was written, or a right changed: each window looks again.
    pub fn changed(&self) {
        self.bell.send_modify(|rings| *rings += 1);
    }

    fn come(&self, window: u64, caller: &Caller, workspace: WorkspaceId, file: Option<String>) {
        let mut there = self.there.lock().unwrap_or_else(PoisonError::into_inner);
        let until = Instant::now() + Duration::from_secs(PRESENT_FOR as u64);
        let now = There {
            person: caller.person,
            name: caller.name.clone(),
            file,
            until,
        };
        let file = now.file.clone();
        let before = there.entry(workspace).or_default().insert(window, now);
        if before.is_none_or(|before| before.file != file) {
            self.changed();
        }
    }

    fn sits(&self, window: u64, person: PersonId, device: String) -> mpsc::UnboundedReceiver<Tell> {
        let (to, from) = mpsc::unbounded_channel();
        let desk = Desk {
            person,
            device,
            works: Vec::new(),
            to,
        };
        let mut desks = self.desks.lock().unwrap_or_else(PoisonError::into_inner);
        desks.insert(window, desk);
        from
    }

    /// Takes what goes on in a window: what came since the last time.
    fn works(&self, window: u64, mut works: Vec<Work>) -> Vec<(String, Word)> {
        works.truncate(MOST_WORKS);
        let mut desks = self.desks.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(desk) = desks.get_mut(&window) else {
            return Vec::new();
        };
        let news = news(&desk.works, &works);
        desk.works = works;
        news
    }

    fn leaves(&self, window: u64) {
        let mut desks = self.desks.lock().unwrap_or_else(PoisonError::into_inner);
        desks.remove(&window);
    }

    /// What goes on in the windows of a person: theirs, and no other.
    pub(crate) fn at_work(&self, person: PersonId) -> Vec<AtDesk> {
        let desks = self.desks.lock().unwrap_or_else(PoisonError::into_inner);
        let theirs = desks.iter().filter(|(_, desk)| desk.person == person);
        theirs
            .filter(|(_, desk)| !desk.works.is_empty())
            .map(|(window, desk)| AtDesk {
                window: *window,
                device: desk.device.clone(),
                works: desk.works.clone(),
            })
            .collect()
    }

    /// Gives an answer of a person to one of their windows. False when it is
    /// not there any more, or asks something else.
    pub(crate) fn answer(&self, person: PersonId, window: u64, tell: Tell) -> bool {
        let mut desks = self.desks.lock().unwrap_or_else(PoisonError::into_inner);
        let desk = desks.get_mut(&window).filter(|desk| desk.person == person);
        let Some(desk) = desk else {
            return false;
        };
        let work = |id: &str, works: &mut Vec<Work>| works.iter().position(|work| work.id == id);
        match &tell {
            Tell::Answer {
                work: id,
                number,
                yes,
            } => {
                let Some(at) = work(id, &mut desk.works) else {
                    return false;
                };
                let asks = &mut desk.works[at].asks;
                if !asks
                    .as_ref()
                    .is_some_and(|a| a.number == *number && (a.yes || !yes))
                {
                    return false;
                }
                // Not twice: the window says the next one by itself.
                *asks = None;
                desk.works[at].state = WorkState::Runs;
            }
            Tell::Stop { work: id } => {
                if work(id, &mut desk.works).is_none_or(|at| !desk.works[at].stops) {
                    return false;
                }
            }
            _ => return false,
        }
        desk.to.send(tell).is_ok()
    }

    fn go(&self, window: u64, workspace: Option<WorkspaceId>) {
        let mut there = self.there.lock().unwrap_or_else(PoisonError::into_inner);
        let mut left = false;
        there.retain(|at, windows| {
            if workspace.is_none_or(|one| one == *at) {
                left |= windows.remove(&window).is_some();
            }
            !windows.is_empty()
        });
        if left {
            self.changed();
        }
    }

    /// Who is there, each once: the last window they said something in tells
    /// the file.
    pub(crate) fn present(&self, workspace: WorkspaceId) -> Vec<Present> {
        let there = self.there.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let mut all: BTreeMap<PersonId, &There> = BTreeMap::new();
        for one in there.get(&workspace).into_iter().flat_map(|w| w.values()) {
            let before = all.get(&one.person).map(|before| before.until);
            if one.until > now && before.is_none_or(|before| before <= one.until) {
                all.insert(one.person, one);
            }
        }
        let mut all: Vec<Present> = all
            .into_values()
            .map(|one| Present {
                person: one.person,
                name: one.name.clone(),
                file: one.file.clone(),
            })
            .collect();
        all.sort_by(|a, b| (&a.name, a.person).cmp(&(&b.name, b.person)));
        all
    }
}

/// A workspace a window follows.
struct Watched {
    /// The last number it heard.
    heard: u64,
    /// Whether it was told from where it hears.
    said: bool,
    /// Who it was told are there.
    told: Option<Vec<Present>>,
}

/// Opens the talk with a window that has a session.
pub(crate) async fn open(
    State(server): State<Server>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    let who = match caller(&server, &headers).await {
        Ok(who) => who,
        Err(no) => return no.into_response(),
    };
    let (Ok(upgrade), Some(token)) = (upgrade, token(&headers)) else {
        return No(Refusal::Unreadable).into_response();
    };
    upgrade
        .max_message_size(MOST_WORD)
        .max_frame_size(MOST_WORD)
        .on_upgrade(move |socket| async move {
            let window = server.live.next.fetch_add(1, Ordering::Relaxed);
            // Whatever ends the talk, the person is not there any more.
            let _gone = Gone(&server.live, window);
            talk(&server, socket, who, &token, window).await;
        })
}

/// Takes the person away when the talk ends.
struct Gone<'a>(&'a Live, u64);

impl Drop for Gone<'_> {
    fn drop(&mut self) {
        self.0.go(self.1, None);
        self.0.leaves(self.1);
    }
}

async fn talk(server: &Server, mut socket: WebSocket, who: Caller, token: &str, window: u64) {
    let mut bell = server.live.bell.subscribe();
    let mut beat = tokio::time::interval(BEAT);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut watched: HashMap<WorkspaceId, Watched> = HashMap::new();
    let mut heard = Instant::now();
    let device = who.device;
    let device = server.ask(move |store| store.device_name(device)).await;
    let mut answers = server
        .live
        .sits(window, who.person, device.unwrap_or_default());
    loop {
        let look = tokio::select! {
            word = socket.recv() => {
                let Some(Ok(word)) = word else { return };
                heard = Instant::now();
                match word {
                    Message::Text(text) => {
                        let Ok(say) = serde_json::from_str::<Say>(&text) else { return };
                        if !listen(server, &mut watched, &who, window, say).await {
                            return;
                        }
                        true
                    }
                    Message::Close(_) | Message::Binary(_) => return,
                    Message::Ping(_) | Message::Pong(_) => false,
                }
            }
            rang = bell.changed() => {
                if rang.is_err() { return }
                true
            }
            Some(answer) = answers.recv() => {
                if !send(&mut socket, &answer).await { return }
                false
            }
            _ = beat.tick() => {
                // A window that sleeps, or whose network is gone.
                if heard.elapsed() > 3 * BEAT { return }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { return }
                true
            }
        };
        if look && !tell(server, &mut socket, &mut watched, &who, token).await {
            return;
        }
    }
}

/// Does what the window says. False ends the talk.
async fn listen(
    server: &Server,
    watched: &mut HashMap<WorkspaceId, Watched>,
    who: &Caller,
    window: u64,
    say: Say,
) -> bool {
    let person = who.person;
    match say {
        Say::Watch { workspace, after } => {
            if watched.len() >= MOST_WATCHED && !watched.contains_key(&workspace) {
                return false;
            }
            let last = server.ask(move |store| store.last_number(person, workspace));
            let heard = match (after, last.await) {
                // Only what comes; or a number of another life of the server.
                (0, Ok(last)) => last,
                (after, Ok(last)) => after.min(last),
                // It is told as closed by the next look.
                (_, Err(_)) => 0,
            };
            watched.insert(
                workspace,
                Watched {
                    heard,
                    said: false,
                    told: None,
                },
            );
        }
        Say::Here { workspace, file } => {
            // Only where the person is let in.
            let access = server.ask(move |store| store.access(person, workspace));
            if access.await.is_ok_and(|access| access != Access::None) {
                let good =
                    |file: &String| file.len() <= MOST_FILE && !file.chars().any(char::is_control);
                server.live.come(window, who, workspace, file.filter(good));
            }
        }
        Say::Away { workspace } => server.live.go(window, Some(workspace)),
        Say::Works { works } => {
            let news = server.live.works(window, works);
            crate::notices::tell(server, person, news);
        }
        Say::Other => {}
    }
    true
}

/// Tells the window what it has not heard yet. False ends the talk.
async fn tell(
    server: &Server,
    socket: &mut WebSocket,
    watched: &mut HashMap<WorkspaceId, Watched>,
    who: &Caller,
    token: &str,
) -> bool {
    // Its session is over, or its computer was taken out.
    let session = token.to_owned();
    if server
        .ask(move |store| store.caller(&session))
        .await
        .is_err()
    {
        return false;
    }
    let person = who.person;
    let mut closed = Vec::new();
    for (&workspace, one) in watched.iter_mut() {
        loop {
            let after = one.heard;
            let events = server.ask(move |store| store.events(person, workspace, after));
            let events = match events.await {
                Ok(events) => events,
                Err(No(Refusal::Missing)) => {
                    closed.push(workspace);
                    break;
                }
                Err(_) => return false,
            };
            if !std::mem::replace(&mut one.said, true)
                && !send(socket, &Tell::Watching { workspace, after }).await
            {
                return false;
            }
            for event in events.events {
                one.heard = event.number;
                if !send(socket, &Tell::Event(event)).await {
                    return false;
                }
            }
            if !events.more {
                break;
            }
        }
        if closed.last() == Some(&workspace) {
            continue;
        }
        let mut people = Vec::new();
        for there in server.live.present(workspace) {
            // One who was taken out a moment ago is not there any more.
            let their = there.person;
            let access = server.ask(move |store| store.access(their, workspace));
            if access.await.is_ok_and(|access| access != Access::None) {
                people.push(there);
            }
        }
        if one.told.as_ref() != Some(&people) {
            one.told = Some(people.clone());
            if !send(socket, &Tell::Present { workspace, people }).await {
                return false;
            }
        }
    }
    for workspace in closed {
        watched.remove(&workspace);
        if !send(socket, &Tell::Closed { workspace }).await {
            return false;
        }
    }
    true
}

async fn send(socket: &mut WebSocket, tell: &Tell) -> bool {
    let Ok(text) = serde_json::to_string(tell) else {
        return false;
    };
    socket.send(Message::Text(text.into())).await.is_ok()
}
