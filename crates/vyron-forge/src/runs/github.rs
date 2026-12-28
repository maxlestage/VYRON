//! GitHub Actions, and GitHub Enterprise.
//!
//! Read on 2026-12-28 in the description of its API (github.com/github/
//! rest-api-description): `actions/list-workflow-runs`,
//! `actions/list-workflow-runs-for-repo`, `actions/list-jobs-for-workflow-run`,
//! `actions/download-job-logs-for-workflow-run` (a redirect, good for a
//! minute), `actions/re-run-workflow` and
//! `actions/re-run-workflow-failed-jobs`.

use super::{Again, Connector, Log, MOST, Run, RunJob, Which, page, state, took, when};
use crate::http::{Answer, Api, encode};
use crate::{Address, Fault};
use serde::Deserialize;

/// The right it takes to run a workflow again, as the page of the tokens says.
const WRITE: &str = "Actions: Read and write";
/// The one it takes to look.
const READ: &str = "Actions: Read-only";

pub(super) struct GitHub {
    api: Api,
    address: Address,
    /// `/repos/nora/shop/actions`.
    under: String,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<OneRun>,
}

#[derive(Deserialize)]
pub(super) struct OneRun {
    id: u64,
    #[serde(default)]
    run_number: u64,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    head_branch: Option<String>,
    #[serde(default)]
    head_sha: Option<String>,
    #[serde(default)]
    event: Option<String>,
    #[serde(default)]
    run_started_at: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    /// Gitea has it in place of `run_started_at`.
    #[serde(default)]
    started_at: Option<String>,
    /// `ci.yml@refs/heads/main` on Gitea.
    #[serde(default)]
    pub(super) path: Option<String>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<OneJob>,
}

#[derive(Deserialize)]
pub(super) struct OneJob {
    id: u64,
    name: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    started_at: Option<String>,
    #[serde(default)]
    completed_at: Option<String>,
}

impl OneRun {
    pub(super) fn read(self, address: &Address) -> Run {
        let started = [&self.run_started_at, &self.started_at, &self.created_at];
        Run {
            id: self.id,
            number: self.run_number,
            state: state(
                self.status.as_deref().unwrap_or_default(),
                self.conclusion.as_deref(),
            ),
            page: page(address, self.html_url),
            branch: self.head_branch.unwrap_or_default(),
            sha: self.head_sha.unwrap_or_default(),
            event: self.event.unwrap_or_default(),
            started: started
                .into_iter()
                .find_map(|time| when(time.as_deref()))
                .unwrap_or(0),
            jobs: Vec::new(),
        }
    }
}

impl OneJob {
    pub(super) fn read(self, address: &Address) -> RunJob {
        let state = state(
            self.status.as_deref().unwrap_or_default(),
            self.conclusion.as_deref(),
        );
        RunJob {
            id: self.id,
            name: self.name,
            state,
            page: page(address, self.html_url),
            seconds: took(
                state,
                self.started_at.as_deref(),
                self.completed_at.as_deref(),
            ),
        }
    }
}

/// The jobs of an answer, as GitHub and Gitea write it.
pub(super) fn jobs(answer: &Answer, address: &Address) -> Result<Vec<RunJob>, Fault> {
    let jobs: Jobs = answer.read()?;
    Ok(jobs.jobs.into_iter().map(|job| job.read(address)).collect())
}

/// The branch, for the end of an address.
pub(super) fn on_branch(branch: Option<&str>) -> String {
    branch.map_or_else(String::new, |branch| format!("&branch={}", encode(branch)))
}

/// `/repos/nora/shop/actions`, for both.
pub(super) fn actions(path: &str) -> String {
    let parts: Vec<String> = path.split('/').map(encode).collect();
    format!("/repos/{}/actions", parts.join("/"))
}

impl GitHub {
    pub(super) fn new(api: Api, address: &Address, path: &str) -> GitHub {
        GitHub {
            api,
            address: address.clone(),
            under: actions(path),
        }
    }
}

impl Connector for GitHub {
    fn runs(&self, which: Which) -> Result<Vec<Run>, Fault> {
        let of = which
            .workflow
            .map_or_else(String::new, |file| format!("/workflows/{}", encode(file)));
        let path = format!(
            "{}{of}/runs?per_page={MOST}&exclude_pull_requests=true{}",
            self.under,
            on_branch(which.branch)
        );
        let answer = match self.api.get(&path, Some(READ)) {
            // It does not know a workflow whose file never reached it, and
            // says so as it hides a project: the project tells which.
            Err(Fault::NotFound) if which.workflow.is_some() => {
                let any = format!("{}/runs?per_page=1", self.under);
                self.api.get(&any, Some(READ))?;
                return Ok(Vec::new());
            }
            answer => answer?,
        };
        let runs: Runs = answer.read()?;
        let runs = runs.workflow_runs.into_iter();
        Ok(runs.map(|run| run.read(&self.address)).collect())
    }

    fn jobs(&self, run: &Run) -> Result<Vec<RunJob>, Fault> {
        let path = format!("{}/runs/{}/jobs?per_page=100", self.under, run.id);
        jobs(&self.api.get(&path, Some(READ))?, &self.address)
    }

    fn log(&self, job: &RunJob, go_on: &dyn Fn() -> bool) -> Result<Log, Fault> {
        let path = format!("{}/jobs/{}/logs", self.under, job.id);
        self.api.text(&path, Some(READ), go_on)
    }

    fn offers(&self) -> &'static [Again] {
        &[Again::Failed, Again::All]
    }

    fn again(&self, run: &Run, what: Again) -> Result<(), Fault> {
        let what = match what {
            Again::Failed => "rerun-failed-jobs",
            Again::All => "rerun",
        };
        let path = format!("{}/runs/{}/{what}", self.under, run.id);
        self.api.post(&path, Some(WRITE), &|answer| {
            // It refuses a run too old, or not over yet, as if a right was
            // missing: only its words tell.
            let said = String::from_utf8_lossy(&answer.body).to_lowercase();
            answer.status == 403
                && [
                    "already running",
                    "over a month ago",
                    "cannot be re",
                    "unable to re",
                ]
                .iter()
                .any(|words| said.contains(words))
        })
    }
}
