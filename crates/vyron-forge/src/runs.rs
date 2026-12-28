//! What a service runs for a project when it changes: its pipelines, the log
//! of their jobs, and another run when the person asks for one.
//!
//! [`Connector`] is the way common to the services: what follows a run knows
//! none of them. GitHub, GitLab and Gitea with Forgejo have one; another
//! service is added by writing it, in this folder or, later, in an extension.
//!
//! The rules of this crate hold here too, with two exceptions, both here:
//!
//! - [`Connector::again`] is the one question that changes something on a
//!   server. It is sent once, whatever happens;
//! - GitHub keeps the logs on another server, and answers with its address:
//!   [`Api::text`](crate::http::Api) goes there without the token.
//!
//! The address of a page comes from the answers, but is given back only when
//! it is under the address of the server: it is opened in a browser.

mod gitea;
mod github;
mod gitlab;

use crate::http::Api;
use crate::{Address, Fault, Kind, Token};
use std::sync::Arc;

/// The most runs asked at once: the last ones.
pub const MOST: usize = 20;

/// How a job or a run is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// Waiting for a machine, or for someone.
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
    /// Ended without saying, or in a way not known here.
    Neutral,
}

impl State {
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
    /// Its number on the server.
    pub id: u64,
    /// Its name, as the server shows it: `Build (ubuntu-latest, x64)`.
    pub name: String,
    /// How it went.
    pub state: State,
    /// Its page, when it is on this server.
    pub page: Option<String>,
    /// How long it took, in seconds, once it ended.
    pub seconds: Option<i64>,
}

/// A run of a workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// Its number on the server.
    pub id: u64,
    /// The number people know it by: #1234.
    pub number: u64,
    /// How it went.
    pub state: State,
    /// Its page, when it is on this server.
    pub page: Option<String>,
    /// The branch or the tag it ran on.
    pub branch: String,
    /// The commit it ran on.
    pub sha: String,
    /// What started it: `push`, `schedule`…
    pub event: String,
    /// When it started, or was asked for, in seconds since 1970.
    pub started: i64,
    /// Its jobs, once they were asked for.
    pub jobs: Vec<RunJob>,
}

/// What is run once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Again {
    /// The jobs that failed or were stopped, and those that wait for them.
    Failed,
    /// All of them.
    All,
}

/// Which runs are asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Which<'a> {
    /// The name of the file of the workflow, `ci.yml`, where a project has
    /// several. GitLab has one.
    pub workflow: Option<&'a str>,
    /// The branch.
    pub branch: Option<&'a str>,
}

/// The end of a log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Log {
    /// As the server gives it, with the colours and the times.
    pub text: String,
    /// Whether its beginning was left out: it is too long.
    pub cut: bool,
}

/// A project on a service that runs something for it. The calls wait for the
/// answer: they are made in a background task.
pub trait Connector: Send + Sync {
    /// The last runs, the last first, without their jobs: [`MOST`] at most.
    fn runs(&self, which: Which) -> Result<Vec<Run>, Fault>;

    /// The jobs of a run, in the order of the server.
    fn jobs(&self, run: &Run) -> Result<Vec<RunJob>, Fault>;

    /// What a job said. [`Fault::NoLog`] when the server has none, not yet or
    /// not any more. `go_on` is looked at while it comes: once it says no, it
    /// is [`Fault::Stopped`].
    fn log(&self, job: &RunJob, go_on: &dyn Fn() -> bool) -> Result<Log, Fault>;

    /// What this service can run once more of a run that ended.
    fn offers(&self) -> &'static [Again];

    /// Runs it once more: it changes something on the server, and may cost
    /// the person something there. Only when they asked for it, and never
    /// twice by itself. [`Fault::NotNow`] when the server says that this run
    /// cannot be.
    fn again(&self, run: &Run, what: Again) -> Result<(), Fault>;
}

/// Whether the runs of a service of this kind can be followed.
pub fn followed(kind: Kind) -> bool {
    match kind {
        Kind::GitHub | Kind::GitLab | Kind::Gitea => true,
        Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => false,
    }
}

/// The project `path` (`nora/shop`) of a server, as the account of this token
/// sees it, or as anyone does. Nothing is asked yet. None when the runs of
/// this kind are not [`followed`], or when this is not the path of a project.
pub fn follow(
    kind: Kind,
    address: &Address,
    path: &str,
    token: Option<&Token>,
) -> Result<Option<Arc<dyn Connector>>, Fault> {
    let parts: Vec<&str> = path.split('/').collect();
    let whole = !parts.iter().any(|part| matches!(*part, "" | "." | ".."));
    // Only GitLab puts a group in another one.
    if !followed(kind) || !whole || parts.len() < 2 || parts.len() > 2 && kind != Kind::GitLab {
        return Ok(None);
    }
    let api = match token {
        Some(token) => Api::new(kind.api(address), address, Some((kind, token)))?,
        None => Api::open(kind, address)?,
    };
    Ok(match kind {
        Kind::GitHub => Some(Arc::new(github::GitHub::new(api, address, path))),
        Kind::GitLab => Some(Arc::new(gitlab::GitLab::new(api, address, path))),
        Kind::Gitea => Some(Arc::new(gitea::Gitea::new(api, address, path))),
        Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => None,
    })
}

/// A page the server gives for one of its things, when it is under its own
/// address: it is opened in a browser as if VYRON knew it.
fn page(address: &Address, said: Option<String>) -> Option<String> {
    let under = format!("{}/", address.web());
    said.filter(|page| page.starts_with(&under) && page.bytes().all(|b| b.is_ascii_graphic()))
}

/// Seconds since 1970 of a time as the servers write it. Gitea and Forgejo
/// have one of the year 1, or of 1970, for what did not happen.
fn when(time: Option<&str>) -> Option<i64> {
    let at: jiff::Timestamp = time?.parse().ok()?;
    Some(at.as_second()).filter(|at| *at > 0)
}

/// How long it took, once it is over.
fn took(state: State, from: Option<&str>, to: Option<&str>) -> Option<i64> {
    let ended = when(to).filter(|_| !state.going() && state != State::Skipped)?;
    Some((ended - when(from)?).max(0))
}

/// The `status` and the `conclusion` of GitHub, that Gitea took. Forgejo has
/// them in one word, and so has an older Gitea.
fn state(status: &str, conclusion: Option<&str>) -> State {
    match conclusion.filter(|c| !c.is_empty()).unwrap_or(status) {
        "success" => State::Success,
        "failure" | "timed_out" | "startup_failure" => State::Failure,
        "cancelled" => State::Cancelled,
        "skipped" => State::Skipped,
        "running" | "in_progress" | "cancelling" => State::Running,
        "queued" | "waiting" | "pending" | "requested" | "blocked" | "action_required"
            if status != "completed" =>
        {
            State::Queued
        }
        _ => State::Neutral,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GitHub gives two times to a job it skipped.
    #[test]
    fn a_job_takes_time_once_it_ran_and_ended() {
        let (from, to) = (Some("2026-12-28T09:00:00Z"), Some("2026-12-28T09:01:05Z"));
        assert_eq!(took(State::Success, from, to), Some(65));
        assert_eq!(took(State::Failure, to, from), Some(0));
        for state in [State::Skipped, State::Running, State::Queued] {
            assert_eq!(took(state, from, to), None, "{state:?}");
        }
        assert_eq!(took(State::Success, None, to), None);
    }

    #[test]
    fn a_state_is_read_in_one_word_or_in_two() {
        for (status, conclusion, expected) in [
            ("completed", Some("success"), State::Success),
            ("completed", Some("timed_out"), State::Failure),
            ("completed", Some("startup_failure"), State::Failure),
            ("completed", Some("cancelled"), State::Cancelled),
            ("completed", Some("skipped"), State::Skipped),
            ("completed", Some("stale"), State::Neutral),
            ("completed", Some("action_required"), State::Neutral),
            ("completed", None, State::Neutral),
            ("in_progress", None, State::Running),
            // Gitea writes an empty one while it goes on.
            ("in_progress", Some(""), State::Running),
            ("queued", None, State::Queued),
            ("waiting", None, State::Queued),
            // Forgejo.
            ("success", None, State::Success),
            ("failure", None, State::Failure),
            ("running", None, State::Running),
            ("blocked", None, State::Queued),
            ("unknown", None, State::Neutral),
        ] {
            assert_eq!(
                state(status, conclusion),
                expected,
                "{status} {conclusion:?}"
            );
        }
        assert!(State::Running.going() && !State::Success.going());
        assert_eq!(State::Skipped.worst(State::Failure), State::Failure);
        assert_eq!(State::Failure.worst(State::Running), State::Failure);
    }

    #[test]
    fn a_time_that_says_nothing_is_none() {
        assert_eq!(when(Some("2024-02-29T12:00:00Z")), Some(1_709_208_000));
        assert_eq!(
            when(Some("2024-02-29T13:00:00.123+01:00")),
            Some(1_709_208_000)
        );
        for none in [None, Some(""), Some("soon"), Some("0001-01-01T00:00:00Z")] {
            assert_eq!(when(none), None, "{none:?}");
        }
        assert_eq!(when(Some("1970-01-01T01:00:00+01:00")), None);
        let (from, to) = (Some("2026-12-06T17:00:00Z"), Some("2026-12-06T17:02:30Z"));
        assert_eq!(took(State::Success, from, to), Some(150));
        assert_eq!(took(State::Success, to, from), Some(0), "two clocks");
        assert_eq!(took(State::Running, from, to), None);
        assert_eq!(took(State::Success, from, None), None);
    }

    #[test]
    fn a_page_is_given_only_under_the_server() {
        let address = Address::parse("https://example.com/git").unwrap();
        let shown = |said: &str| page(&address, Some(said.to_owned())).is_some();
        assert!(shown("https://example.com/git/nora/shop/actions/runs/7"));
        for other in [
            "https://example.com/nora/shop",
            "https://example.com/gitlab/nora",
            "https://example.com.evil.example/git/nora",
            "http://example.com/git/nora",
            "javascript:alert(1)",
            "https://example.com/git/a b",
            "",
        ] {
            assert!(!shown(other), "{other}");
        }
    }
}
