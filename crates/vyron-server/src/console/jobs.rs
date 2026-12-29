//! What the workers of the team do in a project: each job, its steps, and what
//! they write.

use super::work::state;
use super::{Reader, Sent, Words, ago, go, reader, safe, sender};
use crate::http::{No, Server, id};
use crate::store::Store;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use std::fmt::Write;
use vyron_collaboration::wire::*;
use vyron_platform_core::{JobId, WorkspaceId};

/// How many are on the page of the project.
const SHOWN: usize = 10;

fn why(why: NotRun, w: &Words) -> &'static str {
    match why {
        NotRun::Gone => w.jw_gone,
        NotRun::Nobody => w.jw_nobody,
        NotRun::Stranger => w.jw_stranger,
        NotRun::Settings => w.jw_settings,
        NotRun::Unreached => w.jw_unreached,
        NotRun::Unpushed => w.jw_unpushed,
        NotRun::NoFile | NotRun::Faulty | NotRun::Unknown => w.jw_no_workflow,
        NotRun::Delivers => w.jw_delivers,
        NotRun::Unsent => w.jw_unsent,
        NotRun::Other => w.broken,
    }
}

/// Where a job comes from, in a line.
fn from(job: &Job, w: &Words) -> String {
    let short = job.commit.get(..8).unwrap_or(&job.commit);
    let mut from = format!(
        "{} <span class=\"code\">{}</span> · {} · {}",
        safe(&job.branch),
        safe(short),
        safe(&job.by),
        ago(job.at, w)
    );
    if !job.worker.is_empty() {
        let _ = write!(from, " · {}", safe(&job.worker));
    }
    from
}

/// The last ones, on the page of the project.
pub(super) fn card(reader: &Reader, there: &Workspace, jobs: &[Job]) -> String {
    let w = reader.words;
    if jobs.is_empty() {
        return String::new();
    }
    let mut body = format!("<h2>{}</h2><ul class=\"card\">", w.jobs);
    for job in jobs.iter().take(SHOWN) {
        let (is, class) = state(job.state, w);
        let _ = write!(
            body,
            "<li><span class=\"tag {class}\">{is}</span> \
             <a href=\"/console/projects/{}/jobs/{}\">{}</a> <span class=\"soft\">{}</span></li>",
            there.workspace,
            job.job,
            safe(&job.workflow),
            from(job, w)
        );
    }
    body.push_str("</ul>");
    body
}

fn both(workspace: &str, job: &str) -> Option<(WorkspaceId, JobId)> {
    Some((id(workspace).ok()?, id(job).ok()?))
}

pub(super) async fn show(
    State(server): State<Server>,
    Path((workspace, job)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let Some((workspace, job)) = both(&workspace, &job) else {
        return reader.refuses(Refusal::Missing);
    };
    let who = reader.who.clone();
    let work = move |store: &Store| {
        let access = store.access(who.person, workspace)?;
        Ok((store.job(&who, workspace, job)?, access))
    };
    let (job, access) = match server.ask(work).await {
        Ok(both) => both,
        Err(No(why)) => return reader.refuses(why),
    };
    let w = reader.words;
    let (is, class) = state(job.state, w);
    let goes = matches!(job.state, WorkState::Waits | WorkState::Runs);
    let mut body = format!(
        "<p><a href=\"/console/projects/{workspace}\">{}</a></p>\
         <div class=\"card\"><p><span class=\"tag {class}\">{is}</span> <span class=\"soft\">{}</span></p>",
        w.back,
        from(&job, w)
    );
    if let Some(reason) = job.why {
        let _ = write!(body, "<p class=\"bad\">{}</p>", why(reason, w));
    }
    if !job.steps.is_empty() {
        body.push_str("<ul>");
        for step in &job.steps {
            let (is, class) = state(step.state, w);
            let name = safe(&step.name);
            let _ = write!(
                body,
                "<li>{name} <span class=\"tag {class}\">{is}</span></li>"
            );
        }
        body.push_str("</ul>");
    }
    if access == Access::Write {
        let (what, word) = match goes {
            true => ("stop", w.stop),
            false => ("again", w.run_again),
        };
        let _ = write!(
            body,
            "<form method=\"post\">{}<input type=\"hidden\" name=\"do\" value=\"{what}\">\
             <button>{word}</button></form>",
            reader.hidden()
        );
    }
    body.push_str("</div>");
    if !job.lines.is_empty() {
        let lines = safe(&job.lines);
        let _ = write!(body, "<pre class=\"code\">{lines}</pre>");
    }
    let mut page = reader.page(&job.workflow, &body);
    if goes {
        let again = HeaderValue::from_static("5");
        page.headers_mut().insert(header::REFRESH, again);
    }
    page
}

pub(super) async fn change(
    State(server): State<Server>,
    Path((workspace, job)): Path<(String, String)>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let reader = match sender(&server, &headers, &sent).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let Some((workspace, job)) = both(&workspace, &job) else {
        return reader.refuses(Refusal::Missing);
    };
    let who = reader.who.clone();
    let what = sent.get("do").cloned().unwrap_or_default();
    let work = move |store: &Store| match what.as_str() {
        "stop" => store.stop_job(&who, workspace, job).map(|()| job),
        "again" => {
            let before = store.job(&who, workspace, job)?;
            let ask = AskJob {
                workflow: before.workflow,
                commit: before.commit,
                branch: before.branch,
            };
            store.ask_job(&who, workspace, &ask)
        }
        _ => Err(Refusal::Missing),
    };
    match server.ask(work).await {
        Ok(job) => {
            server.live.changed();
            go(&format!("/console/projects/{workspace}/jobs/{job}"))
        }
        Err(No(why)) => reader.refuses(why),
    }
}
