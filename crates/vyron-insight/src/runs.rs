//! The last run of a workflow of GitHub Actions, and how each of its jobs
//! went: what Visual Pipeline shows on the cards. Read from the API of
//! GitHub, with `GITHUB_TOKEN` or `GH_TOKEN` when one is set (without, the
//! public repositories only, 60 requests an hour).

use crate::pipeline::Job;
use serde_json::Value;

/// How a job or a run is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// Waiting for a runner.
    Queued,
    /// Running.
    Running,
    /// Passed.
    Success,
    /// Failed, or timed out.
    Failure,
    /// Stopped by someone, or by a newer run.
    Cancelled,
    /// Not run: its condition was false.
    Skipped,
    /// Ended without saying: neutral, stale…
    Neutral,
}

impl State {
    /// From the `status` and `conclusion` of GitHub.
    pub fn of(status: &str, conclusion: Option<&str>) -> State {
        match (status, conclusion) {
            ("completed", Some("success")) => State::Success,
            ("completed", Some("failure" | "timed_out" | "startup_failure")) => State::Failure,
            ("completed", Some("cancelled")) => State::Cancelled,
            ("completed", Some("skipped")) => State::Skipped,
            ("completed", _) => State::Neutral,
            ("in_progress", _) => State::Running,
            _ => State::Queued,
        }
    }

    /// Whether it may still change.
    pub fn going(self) -> bool {
        matches!(self, State::Queued | State::Running)
    }

    /// The worst of two: what a job of several runs (a matrix) shows.
    pub fn worst(self, other: State) -> State {
        let rank = |s: State| match s {
            State::Failure => 6,
            State::Running => 5,
            State::Queued => 4,
            State::Cancelled => 3,
            State::Neutral => 2,
            State::Success => 1,
            State::Skipped => 0,
        };
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

/// A job of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunJob {
    /// Its name, as GitHub shows it: `Build (ubuntu-latest, x64)`.
    pub name: String,
    /// How it went.
    pub state: State,
    /// Its page, with its log.
    pub url: String,
    /// How long it took, in seconds, once it started.
    pub seconds: Option<i64>,
}

/// A run of a workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// Its number on GitHub.
    pub id: u64,
    /// Its number in the workflow: #1234.
    pub number: u64,
    /// How it went.
    pub state: State,
    /// Its page.
    pub url: String,
    /// The branch it ran on.
    pub branch: String,
    /// The commit it ran on.
    pub sha: String,
    /// What started it: `push`, `pull_request`…
    pub event: String,
    /// When it started, in seconds since 1970.
    pub started: i64,
    /// Its jobs.
    pub jobs: Vec<RunJob>,
}

/// The owner and name of a repository of GitHub, from the address of a
/// remote: `https://github.com/o/r.git`, `git@github.com:o/r.git`,
/// `ssh://git@github.com/o/r`.
pub fn github_repo(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let rest = [
        "https://github.com/",
        "http://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
        "https://www.github.com/",
    ]
    .iter()
    .find_map(|p| url.strip_prefix(p))
    .or_else(|| {
        // https://user@github.com/o/r
        let at = url.find("@github.com/")?;
        url.starts_with("https://")
            .then(|| &url[at + "@github.com/".len()..])
    })?;
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let mut parts = rest.split('/');
    let owner = parts.next().filter(|s| !s.is_empty())?;
    let repo = parts.next().filter(|s| !s.is_empty())?;
    parts
        .next()
        .is_none()
        .then(|| (owner.to_owned(), repo.to_owned()))
}

/// Seconds since 1970 from a time of GitHub: `2026-12-06T17:03:09Z`.
pub fn seconds(time: &str) -> Option<i64> {
    let b = time.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| time.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    // Days from 1970-01-01 (the algorithm of Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The last run, from the answer of `…/actions/workflows/{file}/runs`.
pub fn parse_runs(json: &Value) -> Option<Run> {
    let r = json.get("workflow_runs")?.as_array()?.first()?;
    Some(Run {
        id: r.get("id")?.as_u64()?,
        number: r.get("run_number").and_then(Value::as_u64).unwrap_or(0),
        state: State::of(
            str_of(r, "status"),
            r.get("conclusion").and_then(Value::as_str),
        ),
        url: str_of(r, "html_url").to_owned(),
        branch: str_of(r, "head_branch").to_owned(),
        sha: str_of(r, "head_sha").to_owned(),
        event: str_of(r, "event").to_owned(),
        started: seconds(str_of(r, "run_started_at"))
            .or_else(|| seconds(str_of(r, "created_at")))
            .unwrap_or(0),
        jobs: Vec::new(),
    })
}

/// The jobs, from the answer of `…/actions/runs/{id}/jobs`.
pub fn parse_jobs(json: &Value) -> Vec<RunJob> {
    let Some(jobs) = json.get("jobs").and_then(Value::as_array) else {
        return Vec::new();
    };
    jobs.iter()
        .map(|j| {
            let started = seconds(str_of(j, "started_at"));
            let ended = seconds(str_of(j, "completed_at"));
            RunJob {
                name: str_of(j, "name").to_owned(),
                state: State::of(
                    str_of(j, "status"),
                    j.get("conclusion").and_then(Value::as_str),
                ),
                url: str_of(j, "html_url").to_owned(),
                seconds: started.zip(ended).map(|(a, b)| (b - a).max(0)),
            }
        })
        .collect()
}

/// The jobs of a run that are runs of a job of the file: same name, or its
/// name with the values of its matrix (`Build (ubuntu, x64)`), or a job of
/// the workflow it calls (`Release / publish`).
pub fn runs_of<'a>(job: &Job, runs: &'a [RunJob]) -> Vec<&'a RunJob> {
    // A name made with expressions is known up to its first one.
    let fixed = job.name.split("${{").next().unwrap_or_default().trim_end();
    let templated = job.name.contains("${{");
    runs.iter()
        .filter(|r| {
            let n = r.name.as_str();
            n == job.name
                || n == job.id
                || n.starts_with(&format!("{} (", job.name))
                || n.starts_with(&format!("{} / ", job.name))
                || n.starts_with(&format!("{} / ", job.id))
                || templated && !fixed.is_empty() && n.starts_with(fixed)
        })
        .collect()
}

/// The token of GitHub of the environment, if one is set.
pub fn token() -> Option<String> {
    ["GITHUB_TOKEN", "GH_TOKEN"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent("VYRON")
        .http_status_as_error(false)
        .build()
        .into()
}

fn get(agent: &ureq::Agent, url: &str, token: Option<&str>) -> Result<Value, String> {
    let mut request = agent
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(token) = token {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    let mut answer = request.call().map_err(|e| e.to_string())?;
    let status = answer.status().as_u16();
    let text = answer
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status == 200 {
        return Ok(body);
    }
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Err(format!("{status} {message}").trim().to_owned())
}

/// The last run of a workflow on a branch, with its jobs. Ok(None) when it
/// never ran there.
pub fn latest(
    (owner, repo): (&str, &str),
    workflow_file: &str,
    branch: Option<&str>,
    token: Option<&str>,
) -> Result<Option<Run>, String> {
    let agent = agent();
    let mut url = format!(
        "https://api.github.com/repos/{owner}/{repo}/actions/workflows/{workflow_file}/runs?per_page=1&exclude_pull_requests=true"
    );
    if let Some(branch) = branch {
        url.push_str("&branch=");
        url.push_str(
            &branch
                .replace('%', "%25")
                .replace('&', "%26")
                .replace('#', "%23"),
        );
    }
    let Some(mut run) = parse_runs(&get(&agent, &url, token)?) else {
        return Ok(None);
    };
    let jobs = get(
        &agent,
        &format!(
            "https://api.github.com/repos/{owner}/{repo}/actions/runs/{}/jobs?per_page=100",
            run.id
        ),
        token,
    )?;
    run.jobs = parse_jobs(&jobs);
    Ok(Some(run))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn finds_the_repository_of_a_remote() {
        let r = |u: &str| github_repo(u).map(|(o, n)| format!("{o}/{n}"));
        assert_eq!(
            r("https://github.com/acme/app.git").as_deref(),
            Some("acme/app")
        );
        assert_eq!(
            r("git@github.com:acme/app.git").as_deref(),
            Some("acme/app")
        );
        assert_eq!(
            r("ssh://git@github.com/acme/app").as_deref(),
            Some("acme/app")
        );
        assert_eq!(
            r("https://me@github.com/acme/app/").as_deref(),
            Some("acme/app")
        );
        assert_eq!(r("https://gitlab.com/acme/app.git"), None);
        assert_eq!(r("https://github.com/acme"), None);
    }

    #[test]
    fn reads_times_of_github() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(seconds("2026-12-06T17:03:09Z"), Some(1_796_576_589));
        assert_eq!(seconds("soon"), None);
    }

    #[test]
    fn reads_a_run_and_matches_its_jobs() {
        let runs: Value = serde_json::json!({"workflow_runs": [{
            "id": 99, "run_number": 12, "status": "in_progress", "conclusion": null,
            "html_url": "https://github.com/a/b/actions/runs/99", "head_branch": "main",
            "head_sha": "abc", "event": "push", "run_started_at": "2026-12-06T17:00:00Z"
        }]});
        let run = parse_runs(&runs).unwrap();
        assert_eq!((run.id, run.number, run.state), (99, 12, State::Running));
        assert_eq!(parse_runs(&serde_json::json!({"workflow_runs": []})), None);

        let jobs: Value = serde_json::json!({"jobs": [
            {"name": "Tests", "status": "completed", "conclusion": "success", "html_url": "u1",
             "started_at": "2026-12-06T17:00:00Z", "completed_at": "2026-12-06T17:02:30Z"},
            {"name": "Build (ubuntu-latest)", "status": "completed", "conclusion": "failure", "html_url": "u2"},
            {"name": "Build (macos-latest)", "status": "in_progress", "conclusion": null, "html_url": "u3"},
            {"name": "release / publish", "status": "queued", "conclusion": null, "html_url": "u4"}
        ]});
        let found = parse_jobs(&jobs);
        assert_eq!(found[0].seconds, Some(150));
        assert_eq!(found[1].state, State::Failure);

        let source = "jobs:\n  test:\n    name: Tests\n    steps: []\n  build:\n    name: Build ${{ matrix.os }}\n    steps: []\n  release:\n    uses: ./x.yml\n";
        let w = crate::pipeline::actions(source, PathBuf::from("ci.yml"));
        let job = |id: &str| w.jobs.iter().find(|j| j.id == id).unwrap();
        assert_eq!(runs_of(job("test"), &found).len(), 1);
        let build = runs_of(job("build"), &found);
        assert_eq!(build.len(), 2);
        let state = build.iter().fold(State::Skipped, |s, r| s.worst(r.state));
        assert_eq!(
            state,
            State::Failure,
            "a failed run of the matrix fails the job"
        );
        assert_eq!(runs_of(job("release"), &found).len(), 1);
        assert!(State::Running.going() && !State::Success.going());
    }
}
