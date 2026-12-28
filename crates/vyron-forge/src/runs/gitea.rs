//! Gitea Actions and Forgejo Actions, that write their answers in two ways.
//!
//! Read on 2026-12-28: docs.gitea.com/swagger-28.json (Gitea took the answers
//! of GitHub; its runs have the paths used here since 1.26) and
//! code.forgejo.org/swagger.v1.json (Forgejo has words of its own, and no
//! path for the failed jobs alone).

use super::github::{OneRun, actions, jobs, on_branch};
use super::{Again, Connector, Log, MOST, Run, RunJob, Which, page, state, when};
use crate::http::{Answer, Api, encode};
use crate::{Address, Fault};
use serde::Deserialize;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

const READ: &str = "read:repository";
const WRITE: &str = "write:repository";

/// The most runs a server of this kind gives at once.
const PAGE: usize = 50;

pub(super) struct Gitea {
    api: Api,
    address: Address,
    /// `/repos/nora/shop/actions`.
    under: String,
    /// It answered as Forgejo does.
    forgejo: AtomicBool,
}

#[derive(Deserialize)]
struct Runs {
    #[serde(default)]
    workflow_runs: Option<Vec<Value>>,
}

/// A run of Forgejo.
#[derive(Deserialize)]
struct Theirs {
    id: u64,
    #[serde(default)]
    index_in_repo: u64,
    status: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    prettyref: Option<String>,
    commit_sha: String,
    #[serde(default)]
    trigger_event: Option<String>,
    #[serde(default)]
    started: Option<String>,
    #[serde(default)]
    created: Option<String>,
    #[serde(default)]
    workflow_id: Option<String>,
}

/// A job of Forgejo: it says neither when it started nor when it ended.
#[derive(Deserialize)]
struct TheirJob {
    id: u64,
    name: String,
    status: String,
    #[serde(default)]
    html_url: Option<String>,
}

impl Theirs {
    fn read(self, address: &Address) -> Run {
        let times = [&self.started, &self.created];
        Run {
            id: self.id,
            number: self.index_in_repo,
            state: state(&self.status, None),
            page: page(address, self.html_url),
            branch: self.prettyref.unwrap_or_default(),
            sha: self.commit_sha,
            event: self.trigger_event.unwrap_or_default(),
            started: times
                .into_iter()
                .find_map(|time| when(time.as_deref()))
                .unwrap_or(0),
            jobs: Vec::new(),
        }
    }
}

impl Gitea {
    pub(super) fn new(api: Api, address: &Address, path: &str) -> Gitea {
        Gitea {
            api,
            address: address.clone(),
            under: actions(path),
            forgejo: AtomicBool::new(false),
        }
    }

    /// The runs of this answer that are of the workflow asked. Both servers
    /// drop without a word what they do not know in the question: what they
    /// give is looked at.
    fn read(&self, answer: &Answer, which: Which) -> Result<Vec<Run>, Fault> {
        let runs: Runs = answer.read()?;
        let mut found = Vec::new();
        for run in runs.workflow_runs.unwrap_or_default() {
            let unreadable = |_| Fault::Unreadable;
            let theirs = run.get("commit_sha").is_some();
            let (file, run) = if theirs {
                self.forgejo.store(true, Ordering::Relaxed);
                let run: Theirs = serde_json::from_value(run).map_err(unreadable)?;
                (run.workflow_id.clone(), run.read(&self.address))
            } else {
                let run: OneRun = serde_json::from_value(run).map_err(unreadable)?;
                (run.path.clone(), run.read(&self.address))
            };
            // `ci.yml@refs/heads/main`, or a path with its folders.
            let file = file.as_deref().and_then(|file| {
                let file = file.split('@').next()?;
                file.rsplit('/').next()
            });
            let of_it = which.workflow.is_none() || file.is_none() || file == which.workflow;
            let on_it = which.branch.is_none_or(|branch| run.branch == branch);
            if of_it && on_it {
                found.push(run);
            }
        }
        found.truncate(MOST);
        Ok(found)
    }
}

impl Connector for Gitea {
    fn runs(&self, which: Which) -> Result<Vec<Run>, Fault> {
        // `branch` is for Gitea; `ref` and `workflow_id` are for Forgejo.
        let mut path = format!(
            "{}/runs?limit={PAGE}{}",
            self.under,
            on_branch(which.branch)
        );
        if let Some(branch) = which.branch {
            path.push_str(&format!("&ref={}", encode(&format!("refs/heads/{branch}"))));
        }
        if let Some(file) = which.workflow {
            path.push_str(&format!("&workflow_id={}", encode(file)));
        }
        let answer = self.api.get(&path, Some(READ))?;
        self.read(&answer, which)
    }

    fn jobs(&self, run: &Run) -> Result<Vec<RunJob>, Fault> {
        let path = format!("{}/runs/{}/jobs?limit={PAGE}", self.under, run.id);
        let answer = self.api.get(&path, Some(READ))?;
        // Forgejo gives the list alone.
        if let Ok(theirs) = answer.read::<Vec<TheirJob>>() {
            let read = |job: TheirJob| RunJob {
                id: job.id,
                name: job.name,
                state: state(&job.status, None),
                page: page(&self.address, job.html_url),
                seconds: None,
            };
            return Ok(theirs.into_iter().map(read).collect());
        }
        jobs(&answer, &self.address)
    }

    fn log(&self, job: &RunJob, go_on: &dyn Fn() -> bool) -> Result<Log, Fault> {
        let path = format!("{}/jobs/{}/logs", self.under, job.id);
        self.api.text(&path, Some(READ), go_on)
    }

    fn offers(&self) -> &'static [Again] {
        if self.forgejo.load(Ordering::Relaxed) {
            &[Again::All]
        } else {
            &[Again::Failed, Again::All]
        }
    }

    fn again(&self, run: &Run, what: Again) -> Result<(), Fault> {
        let what = match what {
            Again::Failed => "rerun-failed-jobs",
            Again::All => "rerun",
        };
        let path = format!("{}/runs/{}/{what}", self.under, run.id);
        self.api.post(&path, Some(WRITE), &|_| false)
    }
}
