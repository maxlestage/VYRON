//! The work given to the workers of a team: the paths. The rights are in
//! [`Store`].

use crate::http::{No, Server, caller, id};
use crate::store::Store;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use vyron_collaboration::wire::*;
use vyron_platform_core::{JobId, WorkspaceId};

type Said<T> = Result<axum::Json<T>, No>;

pub(crate) async fn ask(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Said<Made> {
    let caller = caller(&server, &headers).await?;
    let workspace: WorkspaceId = id(&workspace)?;
    let ask: AskJob = serde_json::from_slice(&body).map_err(|_| No(Refusal::Unreadable))?;
    let work = move |store: &Store| store.ask_job(&caller, workspace, &ask);
    let id = server.ask(work).await?.to_string();
    server.live.changed();
    Ok(axum::Json(Made { id }))
}

pub(crate) async fn list(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    headers: HeaderMap,
) -> Said<Jobs> {
    let caller = caller(&server, &headers).await?;
    let workspace: WorkspaceId = id(&workspace)?;
    let work = move |store: &Store| store.jobs(&caller, workspace);
    server.ask(work).await.map(axum::Json)
}

pub(crate) async fn one(
    State(server): State<Server>,
    Path((workspace, job)): Path<(String, String)>,
    headers: HeaderMap,
) -> Said<Job> {
    let caller = caller(&server, &headers).await?;
    let (workspace, job) = (id::<WorkspaceId>(&workspace)?, id::<JobId>(&job)?);
    let work = move |store: &Store| store.job(&caller, workspace, job);
    server.ask(work).await.map(axum::Json)
}

pub(crate) async fn stop(
    State(server): State<Server>,
    Path((workspace, job)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<StatusCode, No> {
    let caller = caller(&server, &headers).await?;
    let (workspace, job) = (id::<WorkspaceId>(&workspace)?, id::<JobId>(&job)?);
    let work = move |store: &Store| store.stop_job(&caller, workspace, job);
    server.ask(work).await?;
    server.live.changed();
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn take(State(server): State<Server>, headers: HeaderMap) -> Said<Option<Given>> {
    let caller = caller(&server, &headers).await?;
    let given = server.ask(move |store| store.take_job(&caller)).await?;
    if given.is_some() {
        server.live.changed();
    }
    Ok(axum::Json(given))
}

pub(crate) async fn tell(
    State(server): State<Server>,
    Path(job): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Said<GoesOn> {
    let caller = caller(&server, &headers).await?;
    let job: JobId = id(&job)?;
    let told: TellJob = serde_json::from_slice(&body).map_err(|_| No(Refusal::Unreadable))?;
    let work = move |store: &Store| store.tell_job(&caller, job, &told);
    let goes = server.ask(work).await?;
    server.live.changed();
    Ok(axum::Json(goes))
}
