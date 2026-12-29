//! What a pipeline does on its server: the last runs, the one being looked
//! at with its jobs, and running it again when the person says so.

use super::log::Reading;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_forge::runs::{Again, Connector, Run, RunJob, State, Which};
use vyron_forge::{Fault, Kind};
use vyron_panel::host::Host;
use vyron_panel::servers::{NoConnector, Server, forge_text};
use vyron_panel::task::{Ended, Task};
use vyron_understand::pipeline::{Job, Provider, Workflow};

/// How often a run that is going is read again.
const AGAIN: Duration = Duration::from_secs(30);
/// The same without an account: GitHub answers sixty questions an hour then.
const AGAIN_UNSIGNED: Duration = Duration::from_secs(150);
/// How often after a run was asked for: it takes a moment to begin.
const EAGER: Duration = Duration::from_secs(5);
/// How long it may take to begin.
const BEGINS: Duration = Duration::from_secs(90);

/// Why something could not be done on the server, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The sentence.
    pub text: String,
    /// Whether connecting an account, or another one, may help.
    pub sign_in: bool,
}

/// What was read of a workflow on its server.
#[derive(Debug)]
pub struct Read {
    /// Its last runs, the last first; none before the first answer.
    pub runs: Option<Vec<Run>>,
    /// The one the person chose; the last one when they chose none.
    pub chosen: Option<u64>,
    /// Why the last reading failed.
    pub trouble: Option<Refused>,
    /// When it was read.
    pub at: Instant,
}

impl Read {
    /// These runs, read now.
    pub fn now(runs: Vec<Run>) -> Read {
        Read {
            runs: Some(runs),
            chosen: None,
            trouble: None,
            at: Instant::now(),
        }
    }

    /// The run looked at.
    pub fn run(&self) -> Option<&Run> {
        let runs = self.runs.as_ref()?;
        let chosen = |run: &&Run| Some(run.id) == self.chosen;
        runs.iter().find(chosen).or_else(|| runs.first())
    }

    /// Puts what was just read in place of what was known.
    fn take(&mut self, new: Vec<Run>) {
        let old = self.runs.take().unwrap_or_default();
        let with_jobs = |mut run: Run| {
            // The jobs of another run are asked for when it is chosen; those
            // already read stay, as long as nothing moved.
            let known = old.iter().find(|o| o.id == run.id && o.state == run.state);
            if run.jobs.is_empty()
                && let Some(known) = known
            {
                run.jobs.clone_from(&known.jobs);
            }
            run
        };
        self.runs = Some(new.into_iter().map(with_jobs).collect());
    }
}

/// What a task gives: the connector it made, and what it found.
type Found<T> = (Option<Arc<dyn Connector>>, Result<T, Refused>);

/// The runs, and why their jobs are missing when they are.
type Runs = (Vec<Run>, Option<Refused>);

/// What the person is asked before a run is started again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    /// The run.
    pub run: u64,
    /// The number they know it by.
    pub number: u64,
    /// What of it.
    pub what: Again,
}

/// What is followed for a project.
#[derive(Default)]
pub struct Follow {
    /// Its server.
    pub server: Option<Server>,
    /// The address Git has of it.
    pub remote: Option<String>,
    /// The branch checked out.
    pub branch: Option<String>,
    /// The runs of every branch are shown.
    pub every: bool,
    /// What was read, by file of workflow.
    pub read: HashMap<PathBuf, Read>,
    /// What the person is asked.
    pub question: Option<Question>,
    /// What was said about running it again.
    pub said: Option<Result<String, Refused>>,
    /// The log being read.
    pub log: Option<Reading>,
    pub(super) connector: Option<Arc<dyn Connector>>,
    pub(super) fetch: Option<(PathBuf, Task<Found<Runs>>)>,
    pub(super) again: Option<(Question, Task<Found<()>>)>,
    /// A run was asked for: until when it is looked for often.
    eager: Option<Instant>,
}

/// Whether the runs of this workflow are on this kind of server.
pub fn runs_on(w: &Workflow, kind: Kind) -> bool {
    let under = |folder: &str| w.file.starts_with(folder);
    w.error.is_none()
        && match (w.provider, kind) {
            (Provider::Actions, Kind::GitHub) => under(".github"),
            // They read `.github` too.
            (Provider::Actions, Kind::Gitea) => true,
            (Provider::GitLab, Kind::GitLab) => true,
            _ => false,
        }
}

/// The jobs of a run that are runs of a job of the file: same name, or its
/// name with the values of its matrix (`Build (ubuntu, x64)`, `test 1/3`,
/// `test: [a, b]`), or a job of the workflow it calls (`Release / publish`).
pub fn runs_of<'a>(job: &Job, runs: &'a [RunJob]) -> Vec<&'a RunJob> {
    // A name made with expressions is known up to its first one.
    let fixed = job.name.split("${{").next().unwrap_or_default().trim_end();
    let templated = job.name.contains("${{");
    let of_it = |run: &&RunJob| {
        let name = run.name.as_str();
        let after = |start: &str| name.strip_prefix(start);
        name == job.name
            || name == job.id
            || after(&job.name).is_some_and(|rest| rest.starts_with(" (") || is_part(rest))
            || after(&job.name).is_some_and(|rest| rest.starts_with(" / "))
            || after(&job.id).is_some_and(|rest| rest.starts_with(" / "))
            || templated && !fixed.is_empty() && name.starts_with(fixed)
    };
    runs.iter().filter(of_it).collect()
}

/// ` 1/3` or `: [a, b]`: a job of GitLab that runs several times.
fn is_part(rest: &str) -> bool {
    let one_of = |text: &str| {
        let (one, all) = text.split_once('/').unwrap_or_default();
        let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        number(one) && number(all)
    };
    rest.starts_with(": [") && rest.ends_with(']') || rest.strip_prefix(' ').is_some_and(one_of)
}

/// The jobs of a run that no job of the file is about: a pipeline can make
/// some while it runs.
pub fn others<'a>(w: &Workflow, run: &'a Run) -> Vec<&'a RunJob> {
    let ours = |job: &RunJob| {
        let alone = std::slice::from_ref(job);
        w.jobs.iter().any(|j| !runs_of(j, alone).is_empty())
    };
    run.jobs.iter().filter(|job| !ours(job)).collect()
}

/// Whether something of this run is still going.
pub fn is_going(run: &Run) -> bool {
    run.state.going() || run.jobs.iter().any(|job| job.state.going())
}

/// The sentence of a fault met with this server.
pub(crate) fn refused(fault: &Fault, server: &Server, t: &'static Strings) -> Refused {
    let host = server.address.host();
    let hidden = matches!(
        fault,
        Fault::BadToken
            | Fault::NotFound
            | Fault::MissingRight { .. }
            | Fault::KeptOut
            | Fault::Status(401 | 403)
    );
    let text = match (hidden, server.is_signed(), fault) {
        (true, false, _) => fill(t.vp_sign_in, &[&host]),
        (_, true, Fault::NotFound) => fill(t.vp_f_not_shown, &[&host]),
        _ => forge_text(fault, host, server.kind, t),
    };
    let few = matches!(fault, Fault::TooMany { .. }) && !server.is_signed();
    Refused {
        text,
        sign_in: hidden || few,
    }
}

/// The sentence of what keeps from asking this server.
pub(crate) fn unreached(why: NoConnector, server: &Server, t: &'static Strings) -> Refused {
    match why {
        NoConnector::Token(text) => Refused {
            text,
            sign_in: true,
        },
        NoConnector::Fault(fault) => refused(&fault, server, t),
        NoConnector::NotFollowed => refused(&Fault::NotFound, server, t),
    }
}

/// Does `ask` with the connector there is, or with a new one.
pub(super) fn with<T>(
    server: &Server,
    known: Option<Arc<dyn Connector>>,
    t: &'static Strings,
    ask: impl FnOnce(&dyn Connector) -> Result<T, Fault>,
) -> Found<T> {
    let connector = match known.map_or_else(|| server.connector(), Ok) {
        Ok(connector) => connector,
        Err(why) => return (None, Err(unreached(why, server, t))),
    };
    match ask(&*connector) {
        Ok(found) => (Some(connector), Ok(found)),
        Err(fault) => {
            // Its token does not do any more: it is not used again.
            let kept = (fault != Fault::BadToken).then_some(connector);
            (kept, Err(refused(&fault, server, t)))
        }
    }
}

/// What a lost task leaves.
pub(super) fn lost<T>(ended: Ended<Found<T>>, t: &'static Strings) -> Found<T> {
    match ended {
        Ended::Done(found) => found,
        Ended::Lost => {
            let text = fill(t.task_lost, &[&t.vp_title]);
            let sign_in = false;
            (None, Err(Refused { text, sign_in }))
        }
    }
}

impl Follow {
    /// The project at `root` is looked at, from its Git repository.
    pub(super) fn open(&mut self, host: &dyn Host, root: Option<&Path>) {
        let repo = root.and_then(vyron_git::Repo::discover);
        self.remote = repo.as_ref().and_then(|r| r.remote_url("origin"));
        self.branch = repo.as_ref().and_then(vyron_git::Repo::current_branch);
        self.look(host);
        // Asked again with the token there is now.
        self.connector = None;
    }

    /// Sees which server and which account it is now: the person may have
    /// connected one, or forgotten it.
    fn look(&mut self, host: &dyn Host) {
        let now = self.remote.as_deref().and_then(|r| host.server_of(r));
        if self.server != now {
            // What the former account was told is not shown as this one's.
            self.fetch = None;
            self.again = None;
            self.question = None;
            self.said = None;
            self.connector = None;
            self.read.clear();
            self.log = None;
        }
        self.server = now;
    }

    /// The server where the runs of this workflow are.
    pub fn server_for(&self, w: &Workflow) -> Option<&Server> {
        let server = self.server.as_ref()?;
        runs_on(w, server.kind?).then_some(server)
    }

    /// What can be run again of this run, now.
    pub fn offers(&self, run: &Run) -> Vec<Again> {
        let signed = self.server.as_ref().is_some_and(Server::is_signed);
        let Some(connector) = self.connector.as_ref().filter(|_| signed && !is_going(run)) else {
            return Vec::new();
        };
        let fell = |state| matches!(state, State::Failure | State::Cancelled);
        let some = fell(run.state) || run.jobs.iter().any(|job| fell(job.state));
        let offers = connector.offers().iter().copied();
        offers
            .filter(|what| some || *what != Again::Failed)
            .collect()
    }

    /// Whether something is being asked.
    pub fn is_busy(&self) -> bool {
        self.fetch.is_some() || self.again.is_some()
    }

    /// Reads the last runs of this workflow and the jobs of the one looked
    /// at, unless they are being read.
    pub(super) fn fetch(&mut self, host: &mut dyn Host, w: &Workflow) {
        self.look(host);
        let Some(server) = self.server_for(w).cloned() else {
            return;
        };
        if self.fetch.is_some() {
            return;
        }
        let file = w.file.clone();
        let name = file.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let branch = self.branch.clone().filter(|_| !self.every);
        let chosen = self.read.get(&file).and_then(|read| read.chosen);
        let (known, t) = (self.connector.clone(), host.strings());
        let task = Task::spawn("vyron-pipeline-runs", &host.repaint(), move |_| {
            with(&server, known, t, |connector| {
                let which = Which {
                    workflow: Some(&name),
                    branch: branch.as_deref(),
                };
                let mut runs = connector.runs(which)?;
                let at = runs.iter().position(|run| Some(run.id) == chosen);
                let mut missing = None;
                if let Some(run) = runs.get_mut(at.unwrap_or(0)) {
                    match connector.jobs(run) {
                        Ok(jobs) => run.jobs = jobs,
                        Err(fault) => missing = Some(refused(&fault, &server, t)),
                    }
                }
                Ok((runs, missing))
            })
        });
        self.fetch = Some((file, task));
    }

    /// Another run is looked at.
    pub(super) fn choose(&mut self, host: &mut dyn Host, w: &Workflow, run: u64) {
        self.question = None;
        self.said = None;
        let Some(read) = self.read.get_mut(&w.file) else {
            return;
        };
        read.chosen = Some(run);
        if read.run().is_some_and(|run| run.jobs.is_empty()) {
            // Another one was being read.
            self.fetch = None;
            self.fetch(host, w);
        }
    }

    /// The runs of every branch, or of this one alone.
    pub(super) fn every(&mut self, host: &mut dyn Host, w: &Workflow, every: bool) {
        self.every = every;
        self.fetch = None;
        self.read.clear();
        self.question = None;
        self.said = None;
        self.fetch(host, w);
    }

    /// The person said yes: the run is asked for again, once.
    pub(super) fn run_again(&mut self, host: &mut dyn Host) {
        let before = self.server.clone();
        let Some(question) = self.question.take() else {
            return;
        };
        self.look(host);
        // Asked of another account than the one that was shown.
        let Some(server) = self
            .server
            .clone()
            .filter(|now| Some(now) == before.as_ref())
        else {
            return;
        };
        if self.again.is_some() {
            return;
        }
        self.said = None;
        let (known, t) = (self.connector.clone(), host.strings());
        let task = Task::spawn("vyron-pipeline-again", &host.repaint(), move |_| {
            // Only its number is looked at.
            let run = Run {
                id: question.run,
                number: question.number,
                state: State::Neutral,
                page: None,
                branch: String::new(),
                sha: String::new(),
                event: String::new(),
                started: 0,
                jobs: Vec::new(),
            };
            with(&server, known, t, |connector| {
                connector.again(&run, question.what)
            })
        });
        self.again = Some((question, task));
    }

    /// Takes what came; reads again what is going, while it is `shown`.
    pub(super) fn poll(&mut self, host: &mut dyn Host, w: Option<&Workflow>, shown: bool) {
        let t = host.strings();
        if let Some((file, task)) = &mut self.fetch
            && let Some(ended) = task.poll()
        {
            let file = std::mem::take(file);
            self.fetch = None;
            let (connector, found) = lost(ended, t);
            self.connector = connector;
            let read = self.read.entry(file).or_insert_with(|| Read {
                runs: None,
                chosen: None,
                trouble: None,
                at: Instant::now(),
            });
            read.at = Instant::now();
            match found {
                Ok((runs, missing)) => {
                    read.take(runs);
                    read.trouble = missing;
                }
                Err(why) => read.trouble = Some(why),
            }
        }
        if let Some((question, task)) = &mut self.again
            && let Some(ended) = task.poll()
        {
            let number = question.number;
            self.again = None;
            let (connector, done) = lost(ended, t);
            self.connector = connector;
            let host = self.server.as_ref().map(|s| s.address.host().to_owned());
            let host = host.unwrap_or_default();
            if done.is_ok() {
                self.eager = Some(Instant::now() + BEGINS);
            }
            self.said = Some(done.map(|()| fill(t.vp_again_done, &[&host, &number])));
        }
        if let Some(log) = &mut self.log
            && let Some(connector) = log.poll(t)
        {
            self.connector = connector;
        }
        let Some(w) = w.filter(|_| shown) else { return };
        if self.fetch.is_none() && self.is_due(w) {
            self.fetch(host, w);
        }
        if self.log.as_ref().is_some_and(Reading::is_due) {
            self.read_log(host);
        }
    }

    /// Whether it is time to read this workflow again.
    fn is_due(&mut self, w: &Workflow) -> bool {
        if self.server_for(w).is_none() {
            return false;
        }
        let Some(read) = self.read.get(&w.file) else {
            return true;
        };
        let since = read.at.elapsed();
        let going = read.run().is_some_and(is_going);
        if going || self.eager.is_some_and(|until| Instant::now() > until) {
            self.eager = None;
        }
        // One that failed waits for the person.
        read.trouble.is_none()
            && (self.eager.is_some() && since >= EAGER || going && since >= self.pace())
    }

    /// How long between two readings.
    pub fn pace(&self) -> Duration {
        match self.server.as_ref().is_some_and(Server::is_signed) {
            true => AGAIN,
            false => AGAIN_UNSIGNED,
        }
    }

    /// When the window has to be drawn again by itself, if it has to.
    pub fn wakes(&self, w: &Workflow) -> Option<Duration> {
        let going = self.read.get(&w.file)?.run().is_some_and(is_going);
        let log = self.log.as_ref().is_some_and(Reading::is_going);
        (going || log || self.eager.is_some()).then_some(EAGER)
    }

    /// Shows the log of this job of the run looked at.
    pub(super) fn show_log(&mut self, host: &mut dyn Host, run: &Run, job: &RunJob) {
        self.log = Some(Reading::new(run, job));
        self.read_log(host);
    }

    fn read_log(&mut self, host: &mut dyn Host) {
        self.look(host);
        let (Some(server), Some(root)) = (self.server.clone(), host.root()) else {
            return;
        };
        let (known, pace) = (self.connector.clone(), self.pace());
        if let Some(log) = &mut self.log {
            log.read(host, server, known, root, pace);
        }
    }

    /// The job whose log is shown, as the runs now say it is.
    pub(super) fn renew_log(&mut self, w: &Workflow) {
        let Some(log) = &mut self.log else { return };
        let run = self.read.get(&w.file).and_then(|read| {
            let runs = read.runs.as_ref()?;
            runs.iter().find(|run| run.id == log.run)
        });
        let job = run.and_then(|run| run.jobs.iter().find(|job| job.id == log.job.id));
        if let Some(job) = job {
            log.is_now(job);
        }
    }
}
