//! One series of tests for what follows the runs, on a fake server of each
//! service: the same project, the same three runs, the same two jobs.

#[allow(dead_code)]
mod fake;

use fake::{Asked, Reply, Server, api, secret, sent};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use vyron_forge::runs::{Again, Connector, RunJob, State, Which, follow, followed};
use vyron_forge::{Address, Fault, Kind, Token};

/// Those that are followed. Forgejo answers in its own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Service {
    GitHub,
    GitLab,
    Gitea,
    Forgejo,
}

use Service::{Forgejo, GitHub, GitLab, Gitea};

const ALL: [Service; 4] = [GitHub, GitLab, Gitea, Forgejo];

const LOG: &str = "2026-12-28T09:00:00.0Z building\n2026-12-28T09:00:01.0Z src/a.rs:3: no\n";

impl Service {
    fn kind(self) -> Kind {
        match self {
            GitHub => Kind::GitHub,
            GitLab => Kind::GitLab,
            Gitea | Forgejo => Kind::Gitea,
        }
    }

    /// The path of the runs of the project.
    fn runs(self) -> String {
        let api = api(self.kind());
        match self {
            GitHub => format!("{api}/repos/nora/shop/actions/workflows/ci.yml/runs"),
            GitLab => format!("{api}/projects/nora%2Fshop/pipelines"),
            Gitea | Forgejo => format!("{api}/repos/nora/shop/actions/runs"),
        }
    }

    fn jobs(self) -> String {
        let api = api(self.kind());
        match self {
            GitLab => format!("{api}/projects/nora%2Fshop/pipelines/91/jobs"),
            _ => format!("{api}/repos/nora/shop/actions/runs/91/jobs"),
        }
    }

    fn log(self) -> String {
        let api = api(self.kind());
        match self {
            GitLab => format!("{api}/projects/nora%2Fshop/jobs/502/trace"),
            _ => format!("{api}/repos/nora/shop/actions/jobs/502/logs"),
        }
    }

    fn again(self, what: Again) -> String {
        let api = api(self.kind());
        match (self, what) {
            (GitLab, _) => format!("{api}/projects/nora%2Fshop/pipelines/91/retry"),
            (_, Again::All) => format!("{api}/repos/nora/shop/actions/runs/91/rerun"),
            (_, Again::Failed) => {
                format!("{api}/repos/nora/shop/actions/runs/91/rerun-failed-jobs")
            }
        }
    }

    /// The three runs: one that failed, one that passed, one of another
    /// workflow and another branch, that Gitea gives without being asked.
    fn list(self, origin: &str) -> Value {
        let run = |id: u64, number: u64, went: &str, file: &str, branch: &str| {
            let page = format!("{origin}/nora/shop/runs/{id}");
            match self {
                GitHub | Gitea => json!({
                    "id": id, "run_number": number, "status": "completed", "conclusion": went,
                    "html_url": page, "head_branch": branch, "head_sha": "0123456789abcdef",
                    "event": "push", "started_at": "2026-12-06T17:00:00Z",
                    "run_started_at": "2026-12-06T17:00:00Z",
                    "path": format!("{file}@refs/heads/{branch}"),
                }),
                Forgejo => json!({
                    "id": id, "index_in_repo": number, "status": went, "html_url": page,
                    "prettyref": branch, "commit_sha": "0123456789abcdef",
                    "trigger_event": "push", "started": "2026-12-06T17:00:00Z",
                    "workflow_id": file, "title": "A change",
                }),
                GitLab => json!({
                    "id": id, "iid": number, "ref": branch, "sha": "0123456789abcdef",
                    "status": if went == "failure" { "failed" } else { went },
                    "source": "push", "created_at": "2026-12-06T17:00:00.000Z", "web_url": page,
                }),
            }
        };
        let mut runs = vec![
            run(91, 12, "failure", "ci.yml", "main"),
            run(90, 11, "success", "ci.yml", "main"),
        ];
        match self {
            GitLab => json!(runs),
            GitHub => json!({"total_count": 2, "workflow_runs": runs}),
            Gitea | Forgejo => {
                runs.push(run(89, 10, "success", "other.yml", "main"));
                runs.push(run(88, 9, "success", "ci.yml", "side"));
                json!({"total_count": 4, "workflow_runs": runs})
            }
        }
    }

    fn list_of_jobs(self, origin: &str) -> Value {
        let job = |id: u64, name: &str, went: &str| {
            let page = format!("{origin}/nora/shop/jobs/{id}");
            match self {
                GitHub | Gitea => json!({
                    "id": id, "name": name, "status": "completed", "conclusion": went,
                    "html_url": page, "started_at": "2026-12-06T17:00:00Z",
                    "completed_at": "2026-12-06T17:02:30Z",
                }),
                Forgejo => json!({
                    "id": id, "name": name, "status": went, "html_url": page, "attempt": 1,
                }),
                GitLab => json!({
                    "id": id, "name": name, "web_url": page, "duration": 150.4,
                    "status": if went == "failure" { "failed" } else { went },
                }),
            }
        };
        let jobs = [job(501, "lint", "success"), job(502, "test", "failure")];
        match self {
            GitHub | Gitea => json!({"total_count": 2, "jobs": jobs}),
            Forgejo => json!(jobs),
            // The last one first.
            GitLab => json!([jobs[1], jobs[0]]),
        }
    }

    /// What a server that works answers.
    fn answer(self, asked: &Asked, origin: &str) -> Reply {
        let said = |value: Value| Reply::new(200, value.to_string());
        match asked.path.as_str() {
            path if is_a_post(asked) => {
                let known = [Again::Failed, Again::All].map(|what| self.again(what));
                assert!(known.iter().any(|known| known == path), "{path}");
                Reply::new(if self == GitLab { 201 } else { 204 }, "")
            }
            path if path == self.runs() => said(self.list(origin)),
            path if path == self.jobs() => said(self.list_of_jobs(origin)),
            path if path == self.log() => {
                Reply::new(200, LOG).with("Content-Type", "text/plain; charset=utf-8")
            }
            _ => Reply::new(404, json!({"message": "Not Found"}).to_string()),
        }
    }
}

fn is_a_post(asked: &Asked) -> bool {
    asked.head.starts_with("POST ")
}

/// The project of Nora on this server, with her token or without.
fn shop(service: Service, server: &Server, signed: bool) -> Arc<dyn Connector> {
    let token = Token::new(&secret()).unwrap();
    let token = signed.then_some(&token);
    let shop = follow(service.kind(), &server.address(), "nora/shop", token);
    shop.unwrap().expect("a service that is followed")
}

/// A server that works.
fn working(service: Service) -> Server {
    let origin = Arc::new(Mutex::new(String::new()));
    let its = Arc::clone(&origin);
    let server = Server::new(move |asked| service.answer(asked, &its.lock().unwrap()));
    origin.lock().unwrap().clone_from(&server.origin);
    server
}

const CI: Which = Which {
    workflow: Some("ci.yml"),
    branch: Some("main"),
};

fn go_on() -> bool {
    true
}

fn job(id: u64) -> RunJob {
    RunJob {
        id,
        name: "test".into(),
        state: State::Failure,
        page: None,
        seconds: None,
    }
}

#[test]
fn the_runs_and_their_jobs_are_read_in_the_same_way_everywhere() {
    for service in ALL {
        let server = working(service);
        let shop = shop(service, &server, true);
        let runs = shop.runs(CI).unwrap();
        // Only those of this workflow, on this branch.
        let told: Vec<_> = runs.iter().map(|r| (r.id, r.number, r.state)).collect();
        let expected = [(91, 12, State::Failure), (90, 11, State::Success)];
        assert_eq!(told, expected, "{service:?}");
        let last = &runs[0];
        assert_eq!((&*last.branch, &*last.event), ("main", "push"));
        assert_eq!(last.sha, "0123456789abcdef");
        assert_eq!(last.started, 1_796_576_400, "{service:?}");
        let page = format!("{}/nora/shop/runs/91", server.origin);
        assert_eq!(last.page.as_deref(), Some(&*page));

        let jobs = shop.jobs(last).unwrap();
        let told: Vec<_> = jobs.iter().map(|j| (j.id, &*j.name, j.state)).collect();
        let expected = [(501, "lint", State::Success), (502, "test", State::Failure)];
        assert_eq!(told, expected, "{service:?}");
        // Forgejo does not say it.
        let took = (service != Forgejo).then_some(150);
        assert_eq!(jobs[1].seconds, took, "{service:?}");
        let page = format!("{}/nora/shop/jobs/502", server.origin);
        assert_eq!(jobs[1].page.as_deref(), Some(&*page));

        let seen = server.seen();
        assert_eq!(seen.len(), 2);
        for asked in seen {
            assert!(asked.head.starts_with("GET "));
            assert_eq!(asked.head.matches(&sent(service.kind())).count(), 1);
        }
        let asked = &server.seen()[0];
        match service {
            GitLab => assert_eq!(asked.value("ref").as_deref(), Some("main")),
            Forgejo => assert_eq!(asked.value("ref").as_deref(), Some("refs/heads/main")),
            GitHub | Gitea => assert_eq!(asked.value("branch").as_deref(), Some("main")),
        }
    }
}

/// A workflow not sent yet never ran; a project that is hidden is hidden.
#[test]
fn a_workflow_the_server_does_not_know_never_ran() {
    for service in ALL {
        let server = Server::new(move |asked| match asked.path.contains("/workflows/") {
            true => Reply::new(404, "{}"),
            false if service == GitLab => Reply::new(200, "[]"),
            false => Reply::new(200, r#"{"workflow_runs":[]}"#),
        });
        assert_eq!(shop(service, &server, true).runs(CI), Ok(Vec::new()));
        let server = Server::new(|_| Reply::new(404, "{}"));
        let hidden = shop(service, &server, true).runs(CI);
        assert_eq!(hidden, Err(Fault::NotFound), "{service:?}");
    }
}

#[test]
fn the_log_of_a_job_comes_whole_or_by_its_end() {
    for service in ALL {
        let server = working(service);
        let shop = shop(service, &server, true);
        let log = shop.log(&job(502), &go_on).unwrap();
        assert_eq!((&*log.text, log.cut), (LOG, false), "{service:?}");
        // One that is not there, or not yet.
        assert_eq!(shop.log(&job(7), &go_on), Err(Fault::NoLog));
        // The person closed the window.
        assert_eq!(shop.log(&job(502), &|| false), Err(Fault::Stopped));
    }
    let server = Server::new(|_| {
        let line = "2026-12-28T09:00:00.0Z a line like the others\n";
        let mut body = line.repeat(9 * 1024 * 1024 / line.len());
        body.push_str("the end\n");
        Reply::new(200, body)
    });
    let log = shop(GitLab, &server, true).log(&job(502), &go_on).unwrap();
    assert!(log.cut && log.text.len() <= 4 * 1024 * 1024);
    assert!(log.text.len() > 3 * 1024 * 1024);
    assert!(log.text.starts_with("2026-12-28T"), "a whole line");
    assert!(log.text.ends_with("others\nthe end\n"));
}

/// GitHub keeps them elsewhere, behind a signed address.
#[test]
fn the_token_does_not_follow_the_log_to_another_server() {
    for service in ALL {
        let store = Server::new(|asked| match asked.path.as_str() {
            "/first" => Reply::new(302, "").with("Location", "/second?sig=a"),
            "/second" => Reply::new(200, LOG),
            _ => Reply::new(403, "<Error>AuthenticationFailed</Error>"),
        });
        let (first, over) = (
            format!("{}/first?sig=a", store.origin),
            format!("{}/over", store.origin),
        );
        let server = Server::new(move |asked| {
            let to = if asked.path.contains("502") {
                &first
            } else {
                &over
            };
            Reply::new(302, "").with("Location", to.clone())
        });
        let shop = shop(service, &server, true);
        assert_eq!(shop.log(&job(502), &go_on).unwrap().text, LOG);
        // It was signed for a minute, and that is over.
        assert_eq!(shop.log(&job(7), &go_on), Err(Fault::NoLog));
        assert_eq!(server.seen().len(), 2, "{service:?}");
        assert_eq!(store.seen().len(), 3);
        for asked in store.seen() {
            assert_eq!(asked.header("authorization"), None);
            assert!(!asked.head.contains(&secret()), "{service:?}");
        }
    }
}

#[test]
fn a_page_or_a_loop_is_not_a_log() {
    let page = Server::new(|asked| match asked.path.as_str() {
        "/sign_in" => Reply::new(200, "<html>").with("Content-Type", "text/html"),
        "/loop" => Reply::new(302, "").with("Location", "/loop"),
        path if path.contains("502") => Reply::new(302, "").with("Location", "/sign_in"),
        path if path.contains("503") => Reply::new(302, "").with("Location", "/loop"),
        // Another scheme, or in clear to another machine.
        path if path.contains("504") => {
            Reply::new(302, "").with("Location", "http://logs.example.com/a")
        }
        path if path.contains("505") => Reply::new(302, "").with("Location", "file:///etc/hosts"),
        _ => Reply::new(302, ""),
    });
    let shop = shop(GitLab, &page, true);
    let log = |id| shop.log(&job(id), &go_on);
    assert_eq!(log(502), Err(Fault::Moved { to: None }));
    assert_eq!(log(503), Err(Fault::Moved { to: None }));
    for id in [504, 505, 506] {
        assert_eq!(log(id), Err(Fault::Unreadable), "{id}");
    }
}

#[test]
fn a_run_is_asked_for_again_once() {
    for service in ALL {
        let server = working(service);
        let shop = shop(service, &server, true);
        let runs = shop.runs(CI).unwrap();
        let offers = shop.offers();
        let expected: &[Again] = match service {
            GitHub | Gitea => &[Again::Failed, Again::All],
            GitLab => &[Again::Failed],
            Forgejo => &[Again::All],
        };
        assert_eq!(offers, expected, "{service:?}");
        for what in offers {
            shop.again(&runs[0], *what).unwrap();
        }
        let seen = server.seen();
        let posts: Vec<&Asked> = seen.iter().filter(|asked| is_a_post(asked)).collect();
        assert_eq!(posts.len(), offers.len(), "{service:?}");
        for (asked, what) in posts.iter().zip(offers) {
            assert_eq!(asked.path, service.again(*what));
            assert_eq!(asked.head.matches(&sent(service.kind())).count(), 1);
        }
    }
}

#[test]
fn a_refusal_says_whether_it_is_the_moment_or_the_right() {
    let status = Arc::new(AtomicU64::new(0));
    for service in ALL {
        let now = Arc::clone(&status);
        let origin = "http://127.0.0.1:1";
        let server = Server::new(move |asked| {
            if !is_a_post(asked) {
                return service.answer(asked, origin);
            }
            let status = now.load(Ordering::SeqCst) as u16;
            let said = json!({"message": "Resource not accessible by personal access token"});
            let elsewhere = Reply::new(status, said.to_string());
            elsewhere.with("Location", "https://other.example.com/x")
        });
        let shop = shop(service, &server, true);
        let run = &shop.runs(CI).unwrap()[0];
        // The page is not under this server.
        assert_eq!(run.page, None);
        let what = shop.offers()[0];
        let right = match service {
            GitHub => "Actions: Read and write",
            GitLab => "api",
            Gitea | Forgejo => "write:repository",
        };
        let missing = Fault::MissingRight { needs: Some(right) };
        let to = Some("https://other.example.com".to_owned());
        for (said, fault) in [
            (401, Fault::BadToken),
            (403, missing),
            (404, Fault::NotFound),
            (409, Fault::NotNow),
            (422, Fault::NotNow),
            (302, Fault::Moved { to }),
            (500, Fault::Status(500)),
        ] {
            status.store(said, Ordering::SeqCst);
            assert_eq!(shop.again(run, what), Err(fault), "{service:?} {said}");
        }
    }
    // GitHub refuses with 403 for these too.
    for said in [
        "The workflow run containing this job is already running",
        "Unable to retry this workflow run because it was created over a month ago",
        "This workflow run cannot be retried",
    ] {
        let server = Server::new(move |asked| {
            if is_a_post(asked) {
                return Reply::new(403, json!({ "message": said }).to_string());
            }
            GitHub.answer(asked, "")
        });
        let shop = shop(GitHub, &server, true);
        let run = &shop.runs(CI).unwrap()[0];
        assert_eq!(shop.again(run, Again::All), Err(Fault::NotNow), "{said}");
    }
}

/// The runs of a public project are for everyone.
#[test]
fn a_project_is_followed_without_an_account() {
    for service in ALL {
        let server = working(service);
        let shop = shop(service, &server, false);
        let runs = shop.runs(CI).unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(shop.jobs(&runs[0]).unwrap().len(), 2);
        shop.log(&job(502), &go_on).unwrap();
        for asked in server.seen() {
            assert_eq!(asked.header("authorization"), None, "{service:?}");
        }
    }
}

#[test]
fn what_is_not_followed_is_said_at_once() {
    let address = Address::parse("https://git.example.com").unwrap();
    let is = |kind, path: &str| follow(kind, &address, path, None).unwrap().is_some();
    for kind in Kind::ALL {
        assert_eq!(is(kind, "nora/shop"), followed(kind), "{kind:?}");
        for path in ["", "shop", "nora/", "/shop", "nora/../shop", "nora//shop"] {
            assert!(!is(kind, path), "{kind:?} {path}");
        }
    }
    assert!(is(Kind::GitLab, "team/web/shop"));
    assert!(!is(Kind::GitHub, "team/web/shop"));
}

/// A name chosen by someone else stays a name.
#[test]
fn a_name_does_not_lead_to_another_path() {
    for service in ALL {
        let server = Server::new(|_| Reply::new(404, "{}"));
        let kind = service.kind();
        let shop = follow(kind, &server.address(), "nora/shop?x=1#y", None).unwrap();
        let which = Which {
            workflow: Some("../../a&b.yml"),
            branch: Some("main&status=x/é"),
        };
        assert_eq!(shop.unwrap().runs(which), Err(Fault::NotFound));
        let asked = &server.seen()[0];
        assert!(asked.path.contains("shop%3Fx%3D1%23y"), "{}", asked.path);
        assert!(!asked.path.contains("..//") && !asked.path.contains("/../"));
        assert_eq!(asked.value("status"), None);
    }
}
