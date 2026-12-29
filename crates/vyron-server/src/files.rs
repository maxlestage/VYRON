//! The contents of files, that come and go in one stream: they are never whole
//! in memory, and last longer than an answer.

use crate::http::{No, Server, caller, id};
use crate::store::{Caller, Expected, Store};
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use http_body_util::BodyExt;
use http_body_util::channel::Channel;
use sha2::{Digest, Sha256};
use std::fmt::Display;
use std::path::PathBuf;
use std::time::Duration;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;
use vyron_collaboration::wire::*;
use vyron_platform_core::{ArtifactId, WorkspaceId};

/// How many contents come at the same time.
pub(crate) const AT_ONCE: usize = 16;
/// How long the one who sends, or who takes, may do nothing.
const SILENT: Duration = Duration::from_secs(60);

pub(crate) async fn keep(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<axum::Json<Awaited>, No> {
    let caller = caller(&server, &headers).await?;
    let workspace: WorkspaceId = id(&workspace)?;
    let keep: Keep = serde_json::from_slice(&body).map_err(|_| No(Refusal::Unreadable))?;
    let most = server.most_files;
    let work = move |store: &Store| store.keep(&caller, workspace, &keep, most);
    let awaited = server.ask(work).await?;
    if awaited.missing.is_empty() {
        server.live.changed();
    }
    Ok(axum::Json(awaited))
}

pub(crate) async fn list(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    headers: HeaderMap,
) -> Result<axum::Json<Artifacts>, No> {
    let caller = caller(&server, &headers).await?;
    let workspace: WorkspaceId = id(&workspace)?;
    let work = move |store: &Store| store.artifacts(&caller, workspace);
    server.ask(work).await.map(axum::Json)
}

pub(crate) async fn drop_one(
    State(server): State<Server>,
    Path((workspace, artifact)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<StatusCode, No> {
    let caller = caller(&server, &headers).await?;
    let workspace: WorkspaceId = id(&workspace)?;
    let artifact: ArtifactId = id(&artifact)?;
    let work = move |store: &Store| store.drop_artifact(&caller, workspace, artifact);
    server.ask(work).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

/// What goes wrong with the disk is for the log.
fn broken(error: impl Display) -> No {
    tracing::error!("a content: {error}");
    No(Refusal::Broken)
}

/// A file that goes away unless it took its place: the one who sends may
/// leave at any moment.
struct Aside(PathBuf);

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) async fn take(
    State(server): State<Server>,
    Path((workspace, print)): Path<(String, String)>,
    headers: HeaderMap,
    mut body: Body,
) -> Result<StatusCode, No> {
    let who = caller(&server, &headers).await?;
    let workspace: WorkspaceId = id(&workspace)?;
    let (asks, named) = (who.clone(), print.clone());
    let work = move |store: &Store| store.expects(&asks, workspace, &named);
    let size = match server.ask(work).await? {
        Expected::There => return Ok(StatusCode::NO_CONTENT),
        Expected::Bytes(size) => size,
    };
    let _one = server.coming.try_acquire().map_err(|_| No(Refusal::Busy))?;
    let aside = Aside(server.ask(|store| store.aside()).await?);
    let mut file = File::create_new(&aside.0).await.map_err(broken)?;
    let (mut sum, mut got) = (Sha256::new(), 0);
    loop {
        let frame = timeout(SILENT, body.frame()).await;
        let Some(frame) = frame.map_err(|_| No(Refusal::Busy))? else {
            break;
        };
        // They left: nobody reads this answer.
        let frame = frame.map_err(|_| No(Refusal::Unreadable))?;
        let Ok(bytes) = frame.into_data() else {
            continue;
        };
        got += bytes.len() as u64;
        if got > size {
            return Err(No(Refusal::Unreadable));
        }
        sum.update(&bytes);
        file.write_all(&bytes).await.map_err(broken)?;
    }
    let is: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != size || is != print {
        return Err(No(Refusal::Unreadable));
    }
    file.sync_all().await.map_err(broken)?;
    drop(file);
    let from = aside.0.clone();
    let work = move |store: &Store| store.arrived(&who, workspace, &print, &from);
    server.ask(work).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn give(
    State(server): State<Server>,
    Path((workspace, print)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, No> {
    let caller = caller(&server, &headers).await?;
    stream(&server, caller, id(&workspace)?, print).await
}

/// The bytes of a content, as an answer.
pub(crate) async fn stream(
    server: &Server,
    caller: Caller,
    workspace: WorkspaceId,
    print: String,
) -> Result<Response, No> {
    let work = move |store: &Store| store.content(&caller, workspace, &print);
    let (path, size) = server.ask(work).await?;
    let mut file = File::open(&path).await.map_err(broken)?;
    let (mut to, body) = Channel::<Bytes, std::io::Error>::new(2);
    tokio::spawn(async move {
        loop {
            let mut some = Vec::with_capacity(128 * 1024);
            match file.read_buf(&mut some).await {
                Ok(0) => break,
                Ok(_) => {
                    let sent = timeout(SILENT, to.send_data(some.into())).await;
                    if !matches!(sent, Ok(Ok(()))) {
                        // Cut, so that what came is not taken for the whole.
                        to.abort(std::io::ErrorKind::TimedOut.into());
                        break;
                    }
                }
                Err(e) => {
                    tracing::error!("a content: {e}");
                    to.abort(e);
                    break;
                }
            }
        }
    });
    let kind = HeaderValue::from_static("application/octet-stream");
    let head = [
        (header::CONTENT_TYPE, kind),
        (header::CONTENT_LENGTH, HeaderValue::from(size)),
    ];
    Ok((head, Body::new(body)).into_response())
}
