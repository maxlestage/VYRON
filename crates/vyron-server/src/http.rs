//! What the server answers to VYRON: the paths of `/v1`.
//!
//! Each question is looked at by [`Store`], that knows the rights; here are
//! only its form, its size, its time, and how many come from one place.

use crate::files;
use crate::jobs;
use crate::live::Live;
use crate::settings::Settings;
use crate::store::{Caller, Store};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use vyron_collaboration::wire::*;

/// The largest question: a document, written in JSON.
const MOST_BODY: usize = 2 * MOST_DOCUMENT;
/// How long an answer may take.
const WITHIN: Duration = Duration::from_secs(30);
/// How many times one address may knock in a minute: joining, and opening a
/// session.
const KNOCKS: u32 = 30;
/// How many questions one address may ask in a minute.
const QUESTIONS: u32 = 1200;

/// Where someone asks from.
#[derive(Debug, Clone, Copy)]
pub struct From(pub SocketAddr);

/// What every answer needs.
#[derive(Clone)]
pub struct Server {
    /// What is kept.
    pub store: Arc<Store>,
    /// Who is there, and what they are told.
    pub live: Arc<Live>,
    /// How many times each address came lately.
    counts: Arc<Counts>,
    /// Whether another server is in front, that says who asks.
    behind: bool,
    /// Whether the people come in HTTPS.
    secure: bool,
    /// How many bytes of files are kept at most.
    pub(crate) most_files: u64,
    /// How many contents may still come at the same time.
    pub(crate) coming: Arc<tokio::sync::Semaphore>,
    /// The servers of notices that may be written to.
    pub(crate) notices: Arc<[String]>,
    /// How many notices may still go at the same time.
    pub(crate) telling: Arc<tokio::sync::Semaphore>,
}

impl Server {
    /// The server of what is kept.
    pub fn new(store: Arc<Store>, settings: &Settings) -> Server {
        let behind = settings.behind_a_server;
        Server {
            store,
            live: Arc::new(Live::new()),
            counts: Arc::new(Counts::default()),
            behind,
            secure: behind || settings.certificate.is_some(),
            most_files: settings.gigabytes_of_files.saturating_mul(1_000_000_000),
            coming: Arc::new(tokio::sync::Semaphore::new(files::AT_ONCE)),
            notices: settings.notices.clone().into(),
            telling: Arc::new(tokio::sync::Semaphore::new(crate::notices::AT_ONCE)),
        }
    }

    /// Whether the people come in HTTPS.
    pub(crate) fn secure(&self) -> bool {
        self.secure
    }

    /// Asks what is kept, on a thread where waiting for the disk is fine.
    pub(crate) async fn ask<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Store) -> Result<T, Refusal> + Send + 'static,
    ) -> Result<T, No> {
        let store = Arc::clone(&self.store);
        let done = tokio::task::spawn_blocking(move || work(&store)).await;
        done.unwrap_or(Err(Refusal::Broken)).map_err(No)
    }

    /// The paths.
    pub fn router(self) -> Router {
        let open = Router::new()
            .route("/v1/join", post(join))
            .route("/v1/draw", post(draw))
            .route("/v1/session", post(open_session))
            .layer(middleware::from_fn_with_state(self.clone(), knocks));
        Router::new()
            .route("/v1/hello", get(hello))
            .route("/v1/session", delete(close_session))
            .route("/v1/me", get(me))
            .route("/v1/me/invitations", post(invite_device))
            .route("/v1/me/console", post(console_code))
            .route("/v1/devices/{device}", delete(forget_device))
            .route("/v1/teams", post(make_team))
            .route("/v1/teams/{team}", get(team))
            .route("/v1/teams/{team}/invitations", post(invite))
            .route(
                "/v1/teams/{team}/people/{person}",
                put(set_role).delete(take_out),
            )
            .route("/v1/teams/{team}/workspaces", post(make_workspace))
            .route(
                "/v1/workspaces/{workspace}/people/{person}",
                put(set_access),
            )
            .route(
                "/v1/workspaces/{workspace}/documents/{name}",
                get(document).put(write),
            )
            .route("/v1/workspaces/{workspace}/address", put(set_address))
            .route("/v1/workspaces/{workspace}/events", get(events))
            .route(
                "/v1/workspaces/{workspace}/jobs",
                get(jobs::list).post(jobs::ask),
            )
            .route(
                "/v1/workspaces/{workspace}/jobs/{job}",
                get(jobs::one).delete(jobs::stop),
            )
            .route("/v1/jobs", post(jobs::take))
            .route("/v1/jobs/{job}", put(jobs::tell))
            .route(
                "/v1/workspaces/{workspace}/artifacts",
                get(files::list).post(files::keep),
            )
            .route(
                "/v1/workspaces/{workspace}/artifacts/{artifact}",
                delete(files::drop_one),
            )
            .merge(open)
            .merge(crate::console::router(&self))
            .layer(middleware::from_fn(in_time))
            // Not within the time of an answer: they last.
            .route("/v1/live", get(crate::live::open))
            .route(
                "/v1/workspaces/{workspace}/contents/{print}",
                get(files::give).put(files::take),
            )
            .layer(middleware::from_fn_with_state(self.clone(), questions))
            .layer(DefaultBodyLimit::max(MOST_BODY))
            .fallback(async || No(Refusal::Missing))
            .method_not_allowed_fallback(async || No(Refusal::Missing))
            .layer(middleware::map_response(not_kept))
            .with_state(self)
    }
}

/// A refusal, as an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct No(pub Refusal);

impl IntoResponse for No {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.status());
        let status = status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, axum::Json(self.0)).into_response()
    }
}

type Said<T> = Result<axum::Json<T>, No>;
type Done = Result<StatusCode, No>;

/// Reads what was sent. What is wrong with it is not told in detail: it is
/// made by a program, not by a person.
fn read<T: DeserializeOwned>(body: &Bytes) -> Result<T, No> {
    serde_json::from_slice(body).map_err(|_| No(Refusal::Unreadable))
}

/// An identity in a path: anything else is not there.
pub(crate) fn id<T: FromStr>(text: &str) -> Result<T, No> {
    text.parse().map_err(|_| No(Refusal::Missing))
}

fn json<T: Serialize>(what: T) -> Said<T> {
    Ok(axum::Json(what))
}

/// The secret of the session of a question.
pub(crate) fn token(headers: &HeaderMap) -> Option<String> {
    let said = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = said.strip_prefix("Bearer ")?.trim();
    (!token.is_empty() && token.len() <= 200).then(|| token.to_owned())
}

/// Who asks: nobody without a session.
pub(crate) async fn caller(server: &Server, headers: &HeaderMap) -> Result<Caller, No> {
    let token = token(headers).ok_or(No(Refusal::Session))?;
    server.ask(move |store| store.caller(&token)).await
}

async fn hello(State(server): State<Server>) -> axum::Json<Hello> {
    axum::Json(server.store.hello())
}

async fn join(State(server): State<Server>, body: Bytes) -> Said<Joined> {
    let join: Join = read(&body)?;
    let joined = server.ask(move |store| store.join(&join)).await?;
    server.live.changed();
    json(joined)
}

async fn draw(State(server): State<Server>, body: Bytes) -> Said<Drawn> {
    let draw: Draw = read(&body)?;
    json(server.ask(move |store| store.draw(draw.device)).await?)
}

async fn open_session(State(server): State<Server>, body: Bytes) -> Said<Session> {
    let open: Open = read(&body)?;
    json(server.ask(move |store| store.open_session(&open)).await?)
}

async fn close_session(State(server): State<Server>, headers: HeaderMap) -> Done {
    let token = token(&headers).ok_or(No(Refusal::Session))?;
    server.ask(move |store| store.close_session(&token)).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

async fn me(State(server): State<Server>, headers: HeaderMap) -> Said<Me> {
    let caller = caller(&server, &headers).await?;
    json(server.ask(move |store| store.me(&caller)).await?)
}

async fn invite_device(State(server): State<Server>, headers: HeaderMap) -> Said<Invitation> {
    let caller = caller(&server, &headers).await?;
    json(
        server
            .ask(move |store| store.invite_device(&caller))
            .await?,
    )
}

async fn console_code(State(server): State<Server>, headers: HeaderMap) -> Said<Code> {
    let caller = caller(&server, &headers).await?;
    json(server.ask(move |store| store.console_code(&caller)).await?)
}

async fn forget_device(
    State(server): State<Server>,
    Path(device): Path<String>,
    headers: HeaderMap,
) -> Done {
    let caller = caller(&server, &headers).await?;
    let device = id(&device)?;
    let work = move |store: &Store| store.forget_device(&caller, device);
    server.ask(work).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

async fn make_team(State(server): State<Server>, headers: HeaderMap, body: Bytes) -> Said<Made> {
    let caller = caller(&server, &headers).await?;
    let make: Make = read(&body)?;
    let team = server.ask(move |store| store.make_team(&caller, &make));
    let id = team.await?.to_string();
    json(Made { id })
}

async fn team(
    State(server): State<Server>,
    Path(team): Path<String>,
    headers: HeaderMap,
) -> Said<Team> {
    let caller = caller(&server, &headers).await?;
    let team = id(&team)?;
    json(server.ask(move |store| store.team(&caller, team)).await?)
}

async fn invite(
    State(server): State<Server>,
    Path(team): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Said<Invitation> {
    let caller = caller(&server, &headers).await?;
    let (team, invite) = (id(&team)?, read::<Invite>(&body)?);
    let work = move |store: &Store| store.invite(&caller, team, invite);
    json(server.ask(work).await?)
}

async fn set_role(
    State(server): State<Server>,
    Path((team, person)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Done {
    let caller = caller(&server, &headers).await?;
    let (team, person) = (id(&team)?, id(&person)?);
    let set: SetRole = read(&body)?;
    let work = move |store: &Store| store.set_role(&caller, team, person, set.role);
    server.ask(work).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

async fn take_out(
    State(server): State<Server>,
    Path((team, person)): Path<(String, String)>,
    headers: HeaderMap,
) -> Done {
    let caller = caller(&server, &headers).await?;
    let (team, person) = (id(&team)?, id(&person)?);
    let work = move |store: &Store| store.take_out(&caller, team, person);
    server.ask(work).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

async fn make_workspace(
    State(server): State<Server>,
    Path(team): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Said<Made> {
    let caller = caller(&server, &headers).await?;
    let (team, make) = (id(&team)?, read::<Make>(&body)?);
    let work = move |store: &Store| store.make_workspace(&caller, team, &make);
    let id = server.ask(work).await?.to_string();
    json(Made { id })
}

async fn set_address(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, No> {
    let caller = caller(&server, &headers).await?;
    let (workspace, to) = (id(&workspace)?, read::<Address>(&body)?);
    let work = move |store: &Store| store.set_address(&caller, workspace, &to.remote);
    server.ask(work).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

async fn set_access(
    State(server): State<Server>,
    Path((workspace, person)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Done {
    let caller = caller(&server, &headers).await?;
    let (workspace, person) = (id(&workspace)?, id(&person)?);
    let set: SetAccess = read(&body)?;
    let work = move |store: &Store| store.set_access(&caller, workspace, person, set.access);
    server.ask(work).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

async fn document(
    State(server): State<Server>,
    Path((workspace, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Said<Document> {
    let caller = caller(&server, &headers).await?;
    let workspace = id(&workspace)?;
    let work = move |store: &Store| store.document(&caller, workspace, &name);
    json(server.ask(work).await?)
}

async fn write(
    State(server): State<Server>,
    Path((workspace, name)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Said<Written> {
    let caller = caller(&server, &headers).await?;
    let workspace = id(&workspace)?;
    let write: Write = read(&body)?;
    let work = move |store: &Store| store.write(&caller, workspace, &name, &write);
    let written = server.ask(work).await?;
    server.live.changed();
    json(written)
}

async fn events(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Said<Events> {
    let caller = caller(&server, &headers).await?;
    let workspace = id(&workspace)?;
    let after = query.get("after").map_or(Ok(0), |after| after.parse());
    let after = after.map_err(|_| No(Refusal::Unreadable))?;
    let work = move |store: &Store| store.events(caller.person, workspace, after);
    json(server.ask(work).await?)
}

/// Nothing of the server stays in a browser, or in what is on the way.
async fn not_kept(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let nosniff = HeaderValue::from_static("nosniff");
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, nosniff);
    response
}

/// An answer that does not come is a refusal.
async fn in_time(request: Request, next: Next) -> Response {
    let answer = tokio::time::timeout(WITHIN, next.run(request)).await;
    answer.unwrap_or_else(|_| No(Refusal::Busy).into_response())
}

/// How many times each address came in this minute, and in what way.
#[derive(Default)]
struct Counts(Mutex<HashMap<(IpAddr, bool), (Instant, u32)>>);

impl Counts {
    /// Whether this one may still come.
    fn lets(&self, from: IpAddr, knocks: bool, most: u32) -> bool {
        const MINUTE: Duration = Duration::from_secs(60);
        let mut counts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if counts.len() > 10_000 {
            counts.retain(|_, (since, _)| since.elapsed() < MINUTE);
        }
        let count = counts.entry((from, knocks));
        let (since, many) = count.or_insert_with(|| (Instant::now(), 0));
        if since.elapsed() >= MINUTE {
            (*since, *many) = (Instant::now(), 0);
        }
        *many += 1;
        *many <= most
    }
}

/// Where a question comes from. The word of a server in front is taken only
/// when the owner said that there is one: anyone can write it.
fn from(server: &Server, request: &Request) -> IpAddr {
    let near = request.extensions().get::<ConnectInfo<From>>();
    let near = near.map_or(IpAddr::from([0, 0, 0, 0]), |near| near.0.0.ip());
    if !server.behind {
        return near;
    }
    let said = request.headers().get("x-forwarded-for");
    // The last one is what the server in front saw itself.
    let said = said.and_then(|said| said.to_str().ok()?.rsplit(',').next());
    said.and_then(|said| said.trim().parse().ok())
        .unwrap_or(near)
}

pub(crate) async fn knocks(State(server): State<Server>, request: Request, next: Next) -> Response {
    match server.counts.lets(from(&server, &request), true, KNOCKS) {
        true => next.run(request).await,
        false => No(Refusal::Busy).into_response(),
    }
}

async fn questions(State(server): State<Server>, request: Request, next: Next) -> Response {
    let most = QUESTIONS;
    match server.counts.lets(from(&server, &request), false, most) {
        true => next.run(request).await,
        false => No(Refusal::Busy).into_response(),
    }
}
