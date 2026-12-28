//! GitLab CI, on gitlab.com or on a server of one's own.
//!
//! Read on 2026-12-28: docs.gitlab.com/api/pipelines (`GET /projects/:id/
//! pipelines`, `POST …/:pipeline_id/retry`) and docs.gitlab.com/api/jobs
//! (`GET /projects/:id/pipelines/:pipeline_id/jobs`, `GET …/jobs/:job_id/
//! trace`).

use super::{Again, Connector, Log, MOST, Run, RunJob, State, Which, page, when};
use crate::http::{Api, encode};
use crate::{Address, Fault};
use serde::Deserialize;

const READ: &str = "read_api";
const WRITE: &str = "api";

pub(super) struct GitLab {
    api: Api,
    address: Address,
    /// `/projects/nora%2Fshop`.
    under: String,
}

#[derive(Deserialize)]
struct Pipeline {
    id: u64,
    #[serde(default)]
    iid: Option<u64>,
    status: String,
    #[serde(default, rename = "ref")]
    on: Option<String>,
    #[serde(default)]
    sha: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
}

#[derive(Deserialize)]
struct Job {
    id: u64,
    name: String,
    status: String,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
}

/// One word tells all, on GitLab.
fn state(status: &str) -> State {
    match status {
        "success" => State::Success,
        "failed" => State::Failure,
        "canceled" => State::Cancelled,
        "skipped" => State::Skipped,
        "running" | "canceling" => State::Running,
        // `manual` waits for someone, that may never come: it is not going.
        "created"
        | "waiting_for_resource"
        | "preparing"
        | "waiting_for_callback"
        | "pending"
        | "scheduled" => State::Queued,
        _ => State::Neutral,
    }
}

impl GitLab {
    pub(super) fn new(api: Api, address: &Address, path: &str) -> GitLab {
        GitLab {
            api,
            address: address.clone(),
            under: format!("/projects/{}", encode(path)),
        }
    }
}

impl Connector for GitLab {
    fn runs(&self, which: Which) -> Result<Vec<Run>, Fault> {
        let mut path = format!("{}/pipelines?per_page={MOST}", self.under);
        if let Some(branch) = which.branch {
            path.push_str(&format!("&ref={}", encode(branch)));
        }
        let pipelines: Vec<Pipeline> = self.api.get(&path, Some(READ))?.read()?;
        let read = |pipeline: Pipeline| Run {
            id: pipeline.id,
            number: pipeline.iid.unwrap_or(pipeline.id),
            state: state(&pipeline.status),
            page: page(&self.address, pipeline.web_url),
            branch: pipeline.on.unwrap_or_default(),
            sha: pipeline.sha.unwrap_or_default(),
            event: pipeline.source.unwrap_or_default(),
            started: when(pipeline.created_at.as_deref()).unwrap_or(0),
            jobs: Vec::new(),
        };
        Ok(pipelines.into_iter().map(read).collect())
    }

    fn jobs(&self, run: &Run) -> Result<Vec<RunJob>, Fault> {
        let path = format!("{}/pipelines/{}/jobs?per_page=100", self.under, run.id);
        let jobs: Vec<Job> = self.api.get(&path, Some(READ))?.read()?;
        let read = |job: Job| {
            let state = state(&job.status);
            RunJob {
                id: job.id,
                name: job.name,
                state,
                page: page(&self.address, job.web_url),
                seconds: job
                    .duration
                    .filter(|_| !state.going())
                    .map(|seconds| seconds.max(0.0) as i64),
            }
        };
        let mut jobs: Vec<RunJob> = jobs.into_iter().map(read).collect();
        // The last one asked for comes first.
        jobs.sort_by_key(|job| job.id);
        Ok(jobs)
    }

    fn log(&self, job: &RunJob, go_on: &dyn Fn() -> bool) -> Result<Log, Fault> {
        let path = format!("{}/jobs/{}/trace", self.under, job.id);
        self.api.text(&path, Some(READ), go_on)
    }

    /// It has a path for a new pipeline too, but on the last commit of the
    /// branch: that is not this run once more.
    fn offers(&self) -> &'static [Again] {
        &[Again::Failed]
    }

    fn again(&self, run: &Run, what: Again) -> Result<(), Fault> {
        if what != Again::Failed {
            return Err(Fault::NotNow);
        }
        let path = format!("{}/pipelines/{}/retry", self.under, run.id);
        self.api.post(&path, Some(WRITE), &|_| false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_of_gitlab_is_known() {
        for (words, expected) in [
            (
                &[
                    "created",
                    "waiting_for_resource",
                    "preparing",
                    "waiting_for_callback",
                    "pending",
                    "scheduled",
                ][..],
                State::Queued,
            ),
            (&["running", "canceling"], State::Running),
            (&["success"], State::Success),
            (&["failed"], State::Failure),
            (&["canceled"], State::Cancelled),
            (&["skipped"], State::Skipped),
            (&["manual", "another"], State::Neutral),
        ] {
            for word in words {
                assert_eq!(state(word), expected, "{word}");
            }
        }
    }
}
