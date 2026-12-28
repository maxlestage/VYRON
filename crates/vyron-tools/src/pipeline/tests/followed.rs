//! What a pipeline does on its server, on a fake server.

use super::CI;
use crate::pipeline::PipelineState;
use crate::pipeline::follow::{others, runs_of, runs_on};
use crate::stage::{Folder, Stage};
use fake::{Asked, Reply, secret};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use vyron_forge::runs::{Run, RunJob, State};
use vyron_forge::{Kind, Token};
use vyron_panel::fake::Fake;
use vyron_panel::servers::Server;
use vyron_understand::pipeline::{Workflow, actions, gitlab_ci};

#[path = "../../../../vyron-forge/tests/fake/mod.rs"]
#[allow(dead_code)]
mod fake;

const LOG: &str = "\
2026-12-28T09:00:00.0000000Z ##[group]Run cargo test
2026-12-28T09:00:00.0000000Z ##[endgroup]
2026-12-28T09:00:01.0000000Z src/cart.c:3:5: error: expected ';'
2026-12-28T09:00:02.0000000Z ##[error]Process completed with exit code 101.
";

/// A GitHub with two runs of `ci.yml`: the last one failed, until it is asked
/// for again. `answers` is the status of that question.
struct Hub {
    server: fake::Server,
    again: Arc<AtomicBool>,
    answers: Arc<AtomicU64>,
}

fn hub() -> Hub {
    let again = Arc::new(AtomicBool::new(false));
    let answers = Arc::new(AtomicU64::new(201));
    let (goes, status) = (Arc::clone(&again), Arc::clone(&answers));
    let server = fake::Server::new(move |asked| {
        let post = asked.head.starts_with("POST ");
        let end = asked.path.rsplit("/actions/").next().unwrap_or_default();
        let went = |id: u64| match (id, goes.load(Ordering::SeqCst)) {
            (8, false) => r#""completed","conclusion":"failure""#,
            (8, true) => r#""in_progress","conclusion":null"#,
            _ => r#""completed","conclusion":"success""#,
        };
        let run = |id: u64, number: u64, branch: &str| {
            format!(
                r#"{{"id":{id},"run_number":{number},"status":{},"head_branch":"{branch}",
                "head_sha":"0123456789abcdef","event":"push",
                "run_started_at":"2026-12-06T17:00:00Z"}}"#,
                went(id)
            )
        };
        let job = |id: u64, name: &str, of: u64| {
            format!(r#"{{"id":{id},"name":"{name}","status":{}}}"#, went(of))
        };
        let json = |text: String| Reply::new(200, text);
        match end {
            "runs/8/rerun-failed-jobs" | "runs/8/rerun" if post => {
                let status = status.load(Ordering::SeqCst) as u16;
                goes.store(status < 300, Ordering::SeqCst);
                Reply::new(status, "{}")
            }
            _ if post => Reply::new(500, "{}"),
            "workflows/ci.yml/runs" => {
                let side = match asked.value("branch") {
                    Some(_) => String::new(),
                    None => format!(",{}", run(6, 40, "side")),
                };
                let runs = [run(8, 42, "main"), run(7, 41, "main")].join(",");
                json(format!(r#"{{"workflow_runs":[{runs}{side}]}}"#))
            }
            "runs/8/jobs" => json(format!(
                r#"{{"jobs":[{},{},{}]}}"#,
                job(81, "lint", 7),
                job(82, "Unit tests (macos-latest)", 8),
                job(83, "Scan of the day", 7),
            )),
            "runs/7/jobs" => json(format!(r#"{{"jobs":[{}]}}"#, job(71, "lint", 7))),
            "jobs/82/logs" => Reply::new(200, LOG),
            _ => Reply::new(404, "{}"),
        }
    });
    Hub {
        server,
        again,
        answers,
    }
}

impl Hub {
    /// This project there, seen by Nora or by nobody.
    fn seen_by(&self, login: Option<&str>) -> Server {
        let signed = login.is_some();
        Server {
            kind: Some(Kind::GitHub),
            address: self.server.address(),
            path: "nora/shop".into(),
            login: login.map(str::to_owned),
            token: Arc::new(move || Ok(signed.then(|| Token::new(&secret()).unwrap()))),
        }
    }

    fn posts(&self) -> Vec<String> {
        let seen = self.server.seen().into_iter();
        let posts = seen.filter(|asked: &Asked| asked.head.starts_with("POST "));
        posts.map(|asked| asked.path).collect()
    }
}

/// The project of Nora, on the branch `main` of a repository.
fn shop() -> Folder {
    let folder = Folder::with(&[
        (".github/workflows/ci.yml", CI),
        ("src/cart.c", "int a;\nint b;\nint c\n"),
    ]);
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["remote", "add", "origin", "https://example.com/nora/shop"],
        &[
            "-c",
            "user.name=Nora",
            "-c",
            "user.email=nora@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    ] {
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        git.current_dir(vyron_core::process::plain(&folder.0))
            .args(args);
        assert!(git.status().unwrap().success());
    }
    folder
}

fn open(folder: &Folder, server: Server) -> Stage<PipelineState> {
    let host = Fake {
        server: Some(server),
        ..Fake::on(&folder.0)
    };
    let mut stage = Stage::<PipelineState>::open(host);
    stage.wait(|p| p.view.follow.fetch.is_none() && !p.view.follow.read.is_empty());
    stage.draw();
    stage
}

#[test]
fn the_runs_are_followed_and_the_log_leads_to_the_project() {
    let (hub, folder) = (hub(), shop());
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.assert_shows(&["Run #42 on main", "failed", "0123456"]);
    // A job the file does not have.
    stage.assert_shows(&["Also in this run:", "Scan of the day"]);
    let asked = &hub.server.seen()[0];
    assert_eq!(asked.value("branch").as_deref(), Some("main"));

    stage.click("Unit tests");
    stage.assert_shows(&["Unit tests (macos-latest)"]);
    stage.click("Log");
    stage.wait(|p| {
        let log = p.view.follow.log.as_ref();
        log.is_some_and(|log| log.whole.is_some())
    });
    stage.draw();
    // Without the marks, and with the place in the project.
    stage.assert_shows(&["run #42", "Run cargo test", "expected ';'", "src/cart.c:3"]);
    stage.assert_shows(&["Process completed with exit code 101.", "Error 1 of 1"]);
    stage.assert_hides(&["##[", "2026-12-28T09"]);
    stage.click("Back to the graph");
    stage.assert_shows(&["Shop checks"]);
    stage.click("Log");
    stage.wait(|p| {
        let log = p.view.follow.log.as_ref();
        log.is_some_and(|log| log.whole.is_some())
    });
    stage.draw();
    stage.click("src/cart.c:3");
    let file = folder.0.join("src").join("cart.c");
    assert_eq!(stage.host().places, [(file, 2, 4)]);
    assert!(!stage.view().open);
}

#[test]
fn a_run_is_asked_for_again_only_after_a_yes() {
    let (hub, folder) = (hub(), shop());
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.click("Run the failed jobs again");
    stage.assert_shows(&["Run the failed jobs of run #42 again on 127.0.0.1?"]);
    stage.click("Cancel");
    stage.assert_hides(&["run #42 again on"]);
    assert_eq!(hub.posts(), [""; 0], "nothing without a yes");

    // The server refuses: the reason is said, and it is not asked twice.
    hub.answers.store(409, Ordering::SeqCst);
    stage.click("Run all again");
    stage.click("Run again");
    stage.wait(|p| p.view.follow.said.is_some());
    stage.draw();
    stage.assert_shows(&["127.0.0.1 cannot run this again now"]);
    assert_eq!(hub.posts().len(), 1);

    hub.answers.store(201, Ordering::SeqCst);
    stage.click("Run the failed jobs again");
    stage.click("Run again");
    stage.wait(|p| p.view.follow.said.is_some());
    stage.draw();
    stage.assert_shows(&["Asked 127.0.0.1: run #42 starts again."]);
    assert!(hub.again.load(Ordering::SeqCst));
    let posts = hub.posts();
    assert_eq!(posts.len(), 2);
    assert!(posts[1].ends_with("/runs/8/rerun-failed-jobs"), "{posts:?}");
    // It is seen starting without a click, and not offered again meanwhile.
    stage.wait(|p| p.view.run().is_some_and(|run| run.state == State::Running));
    stage.draw();
    stage.assert_shows(&["running"]);
    stage.assert_hides(&["Run the failed jobs again", "Run all again"]);
}

#[test]
fn another_run_and_the_other_branches_are_a_click_away() {
    let (hub, folder) = (hub(), shop());
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.assert_hides(&["Run #41", "Run #40"]);
    let ago = stage.texts();
    let shown = ago.iter().find(|text| text.starts_with("Run #42 on main"));
    let shown = shown.unwrap().clone();
    stage.click(&shown);
    stage.assert_hides(&["Run #40"]);
    stage.click(&shown.replace("#42", "#41"));
    stage.wait(|p| p.view.run().is_some_and(|run| !run.jobs.is_empty()));
    stage.draw();
    assert_eq!(stage.view().run().unwrap().number, 41);
    // It passed: only the whole can be run again.
    stage.assert_shows(&["passed", "Run all again"]);
    stage.assert_hides(&["Run the failed jobs again", "Scan of the day"]);
    stage.click("All branches");
    stage.wait(|p| p.view.follow.fetch.is_none() && !p.view.follow.read.is_empty());
    stage.draw();
    let runs = stage.view().follow.read.values().next().unwrap();
    assert_eq!(runs.runs.as_ref().unwrap().len(), 3);
}

#[test]
fn nobody_runs_anything_again_without_an_account() {
    let (hub, folder) = (hub(), shop());
    let mut stage = open(&folder, hub.seen_by(None));
    // It can be read, being public.
    stage.assert_shows(&["Run #42 on main", "failed"]);
    stage.assert_hides(&["Run the failed jobs again", "Run all again"]);
    for asked in hub.server.seen() {
        assert_eq!(asked.header("authorization"), None);
    }
    // The person connects their account: what is shown is asked again, by them.
    stage.host().server = Some(hub.seen_by(Some("nora")));
    stage.click(vyron_panel::icons::REFRESH);
    stage.wait(|p| p.view.follow.fetch.is_none() && !p.view.follow.read.is_empty());
    stage.draw();
    stage.assert_shows(&["Run all again"]);
}

#[test]
fn what_the_server_hides_leads_to_the_account() {
    let folder = shop();
    let closed = fake::Server::new(|_| Reply::new(404, "{}"));
    let at = |login: Option<&str>, kind: Option<Kind>| Server {
        kind,
        address: closed.address(),
        path: "nora/shop".into(),
        login: login.map(str::to_owned),
        token: Arc::new(|| Ok(None)),
    };
    let mut stage = open(&folder, at(None, Some(Kind::GitHub)));
    stage.assert_shows(&["127.0.0.1 asks for an account to show this."]);
    stage.click("Connect an account");
    assert_eq!(stage.host().connected, [&*closed.origin]);
    assert!(!stage.view().open);

    let stage = open(&folder, at(Some("nora"), Some(Kind::GitHub)));
    stage.assert_shows(&["127.0.0.1 does not show this project to your account"]);

    // A server whose software is not known: nothing is asked of it.
    let before = closed.seen().len();
    let host = Fake {
        server: Some(at(None, None)),
        ..Fake::on(&folder.0)
    };
    let stage = Stage::<PipelineState>::open(host);
    stage.assert_shows(&["VYRON does not know which software runs 127.0.0.1."]);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(closed.seen().len(), before);
}

/// Said late, the answer to the former account is not shown as this one's.
#[test]
fn an_account_forgotten_takes_away_what_it_saw() {
    let (hub, folder) = (hub(), shop());
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.assert_shows(&["Run #42 on main"]);
    stage.click("Run all again");
    // Forgotten in the window of the accounts, the question being shown.
    stage.host().server = Some(hub.seen_by(None));
    stage.click("Run again");
    stage.draw();
    let follow = &stage.view().follow;
    assert!(follow.again.is_none() && follow.question.is_none());
    assert_eq!(hub.posts(), [""; 0]);
}

fn job(name: &str) -> RunJob {
    RunJob {
        id: 0,
        name: name.into(),
        state: State::Success,
        page: None,
        seconds: None,
    }
}

fn read(source: &str, of: fn(&str, std::path::PathBuf) -> Workflow, file: &str) -> Workflow {
    of(source, file.into())
}

#[test]
fn a_job_is_matched_with_its_runs() {
    let source = "jobs:\n  test:\n    name: Tests\n    steps: []\n  build:\n    name: Build ${{ matrix.os }}\n    steps: []\n  release:\n    uses: ./x.yml\n";
    let w = read(source, actions, ".github/workflows/ci.yml");
    let names = [
        "Tests",
        "Build (ubuntu-latest)",
        "Build (macos-latest)",
        "release / publish",
        "Testsuite",
    ];
    let jobs: Vec<RunJob> = names.map(job).to_vec();
    let of = |id: &str| {
        let job = w.jobs.iter().find(|j| j.id == id).unwrap();
        runs_of(job, &jobs).len()
    };
    assert_eq!((of("test"), of("build"), of("release")), (1, 2, 1));
    let run = Run {
        id: 1,
        number: 1,
        state: State::Success,
        page: None,
        branch: String::new(),
        sha: String::new(),
        event: String::new(),
        started: 0,
        jobs: jobs.clone(),
    };
    let others: Vec<&str> = others(&w, &run).iter().map(|j| &*j.name).collect();
    assert_eq!(others, ["Testsuite"]);

    let w = read("test:\n  script: [a]\n", gitlab_ci, ".gitlab-ci.yml");
    let jobs = [
        job("test"),
        job("test 1/3"),
        job("test: [linux, 3.12]"),
        job("test 1"),
        job("tests 1/3"),
        job("test: other"),
    ];
    assert_eq!(runs_of(&w.jobs[0], &jobs).len(), 3);
}

#[test]
fn a_workflow_is_followed_where_it_runs() {
    let on = |file: &str, kind| runs_on(&read("jobs:\n", actions, file), kind);
    let (github, gitea) = (".github/workflows/a.yml", ".forgejo/workflows/a.yml");
    assert!(on(github, Kind::GitHub) && on(github, Kind::Gitea));
    assert!(on(gitea, Kind::Gitea) && !on(gitea, Kind::GitHub));
    assert!(!on(github, Kind::GitLab) && !on(github, Kind::Bitbucket));
    let w = read("a:\n  script: [a]\n", gitlab_ci, ".gitlab-ci.yml");
    assert!(runs_on(&w, Kind::GitLab) && !runs_on(&w, Kind::GitHub));
}

/// GitHub says that a run waits as soon as one of its jobs does.
#[test]
fn a_run_that_began_does_not_wait() {
    let with = |states: &[State]| Run {
        id: 1,
        number: 1,
        state: State::Queued,
        page: None,
        branch: String::new(),
        sha: String::new(),
        event: String::new(),
        started: 0,
        jobs: states
            .iter()
            .map(|state| RunJob {
                state: *state,
                ..job("a")
            })
            .collect(),
    };
    let shown = |states: &[State]| crate::pipeline::state_of(&with(states));
    assert_eq!(shown(&[]), State::Queued);
    assert_eq!(shown(&[State::Queued, State::Skipped]), State::Queued);
    assert_eq!(shown(&[State::Queued, State::Success]), State::Running);
}
