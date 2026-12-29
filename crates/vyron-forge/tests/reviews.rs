//! One series of tests for the proposals, on a fake server of each service:
//! the same one, with the same file and the same words, whoever tells it.

#[allow(dead_code)]
mod fake;

use fake::{Asked, Reply, Server, api, secret, sent};
use serde_json::{Value, json};
use std::sync::Arc;
use vyron_forge::reviews::{
    Line, New, Ready, Request, Reviews, Said, Side, Standing, Verdict, Way, What, read, reviews,
};
use vyron_forge::{Fault, Kind, Token};

const ALL: [Kind; 3] = [Kind::GitHub, Kind::GitLab, Kind::Gitea];

const PATCH: &str =
    "@@ -7,3 +7,4 @@ fn total()\n let a = 1;\n-let b = 2;\n+let b = 3;\n+let c = 4;\n a + b\n";

fn project(kind: Kind) -> String {
    let api = api(kind);
    match kind {
        Kind::GitLab => format!("{api}/projects/nora%2Fshop"),
        _ => format!("{api}/repos/nora/shop"),
    }
}

/// The proposal 12 of Ada: from a copy of the project of Nora.
fn one(kind: Kind, origin: &str) -> Value {
    match kind {
        Kind::GitLab => json!({
            "iid": 12, "title": "Prices", "description": "In cents.", "state": "opened",
            "author": {"username": "ada"}, "source_branch": "prices", "target_branch": "main",
            "source_project_id": 2, "target_project_id": 1, "sha": "abc123", "draft": false,
            "has_conflicts": false, "detailed_merge_status": "not_approved",
            "web_url": format!("{origin}/nora/shop/-/merge_requests/12"),
            "updated_at": "2026-12-28T09:00:00Z",
            "diff_refs": {"base_sha": "b", "start_sha": "s", "head_sha": "abc123"},
        }),
        _ => json!({
            "number": 12, "title": "Prices", "body": "In cents.", "state": "open",
            "user": {"login": "ada"}, "draft": false, "merged": false, "mergeable": true,
            "mergeable_state": if kind == Kind::GitHub { "blocked" } else { "clean" },
            "head": {"ref": "prices", "sha": "abc123", "repo": {"full_name": "ada/shop"}},
            "base": {"ref": "main", "sha": "b", "repo": {"full_name": "nora/shop"}},
            "html_url": format!("{origin}/nora/shop/pulls/12"),
            "updated_at": "2026-12-28T09:00:00Z",
        }),
    }
}

fn words(kind: Kind, path: &str) -> Option<Value> {
    let at = |minute: u32| format!("2026-12-28T09:{minute:02}:00Z");
    let gitlab = |body: &str, who: &str, minute, system: bool, on: Value| {
        json!({
            "body": body, "author": {"username": who}, "created_at": at(minute), "system": system,
            "resolvable": !on.is_null(), "resolved": false, "position": on,
        })
    };
    let place = |old: Value, new: Value, head: &str| {
        json!({"head_sha": head, "old_path": "src/cart.rs", "new_path": "src/cart.rs",
            "old_line": old, "new_line": new})
    };
    Some(match (kind, path) {
        (Kind::GitLab, "/merge_requests/12/discussions") => json!([
            {"id": "sys", "individual_note": true, "notes": [
                gitlab("changed the title", "ada", 1, true, Value::Null)]},
            {"id": "all", "individual_note": true, "notes": [
                gitlab("Thank you.", "nora", 9, false, Value::Null)]},
            {"id": "t1", "individual_note": false, "notes": [
                gitlab("Why three?", "nora", 2, false, place(Value::Null, json!(8), "abc123")),
                gitlab("A test says so.", "ada", 5, false, place(Value::Null, json!(8), "abc123"))]},
            {"id": "t2", "individual_note": false, "notes": [
                gitlab("Gone?", "nora", 3, false, place(json!(8), Value::Null, "0ld"))]},
        ]),
        (Kind::GitLab, "/merge_requests/12/approvals") => {
            json!({"approved_by": [{"user": {"username": "grace"}}]})
        }
        (Kind::GitHub, "/pulls/12/comments") => json!([
            {"id": 1, "user": {"login": "nora"}, "body": "Why three?", "created_at": at(2),
             "path": "src/cart.rs", "side": "RIGHT", "line": 8, "original_line": 8},
            {"id": 2, "user": {"login": "nora"}, "body": "Gone?", "created_at": at(3),
             "path": "src/cart.rs", "side": "LEFT", "line": null, "original_line": 8},
            {"id": 3, "user": {"login": "ada"}, "body": "A test says so.", "created_at": at(5),
             "path": "src/cart.rs", "side": "RIGHT", "line": 8, "in_reply_to_id": 1},
        ]),
        (Kind::Gitea, "/pulls/12/reviews/5/comments") => json!([
            {"id": 1, "user": {"login": "nora"}, "body": "Why three?", "created_at": at(2),
             "path": "src/cart.rs", "position": 8, "original_position": 0},
            {"id": 2, "user": {"login": "nora"}, "body": "Gone?", "created_at": at(3),
             "path": "src/cart.rs", "position": 0, "original_position": 8},
        ]),
        (Kind::Gitea, "/pulls/12/reviews/6/comments") => json!([
            {"id": 3, "user": {"login": "ada"}, "body": "A test says so.", "created_at": at(5),
             "path": "src/cart.rs", "position": 8, "original_position": 0},
        ]),
        (Kind::GitHub | Kind::Gitea, "/issues/12/comments") => json!([
            {"id": 9, "user": {"login": "nora"}, "body": "Thank you.", "created_at": at(9)},
        ]),
        (Kind::GitHub | Kind::Gitea, "/pulls/12/reviews") => {
            let no = match kind {
                Kind::GitHub => "CHANGES_REQUESTED",
                _ => "REQUEST_CHANGES",
            };
            let review = |id: u64, who: &str, state: &str, count: u64| {
                json!({"id": id, "user": {"login": who}, "state": state, "body": "",
                    "submitted_at": at(4), "comments_count": count})
            };
            // Grace said no, then yes; Ada's words are neither.
            json!([
                review(4, "grace", no, 0),
                review(5, "nora", "COMMENT", 2),
                review(6, "ada", "COMMENT", 1),
                review(7, "grace", "APPROVED", 0),
                {"id": 8, "user": {"login": "nora"}, "state": "PENDING", "body": "not sent"},
            ])
        }
        _ => return None,
    })
}

fn answers(kind: Kind, origin: &str, asked: &Asked) -> Reply {
    let Some(path) = asked.path.strip_prefix(&project(kind)) else {
        return Reply::new(404, "{}");
    };
    if !asked.head.starts_with("GET ") {
        let made = path.ends_with("/pulls") || path.ends_with("/merge_requests");
        let body = match made {
            true => one(kind, origin).to_string(),
            false => "{}".to_owned(),
        };
        return Reply::new(if kind == Kind::GitLab { 201 } else { 200 }, body);
    }
    if let Some(words) = words(kind, path) {
        return Reply::new(200, words.to_string());
    }
    let ok = |value: Value| Reply::new(200, value.to_string());
    match path {
        "" => ok(json!({"default_branch": "main"})),
        "/pulls" | "/merge_requests" => ok(json!([one(kind, origin)])),
        "/pulls/12" | "/merge_requests/12" => ok(one(kind, origin)),
        "/pulls/12.diff" => {
            let head =
                "diff --git a/src/cart.rs b/src/cart.rs\n--- a/src/cart.rs\n+++ b/src/cart.rs\n";
            Reply::new(200, format!("{head}{PATCH}"))
        }
        "/pulls/12/files" => ok(json!([
            {"filename": "src/cart.rs", "status": "modified", "patch": PATCH}
        ])),
        "/merge_requests/12/diffs" => ok(json!([
            {"old_path": "src/cart.rs", "new_path": "src/cart.rs", "diff": PATCH}
        ])),
        _ => Reply::new(404, "{}"),
    }
}

fn server(kind: Kind) -> Server {
    Server::new(move |asked| {
        let host = asked.header("host").unwrap_or_default();
        answers(kind, &format!("http://{host}"), asked)
    })
}

fn shop(kind: Kind, server: &Server) -> Arc<dyn Reviews> {
    let token = Token::new(&secret()).unwrap();
    let there = reviews(kind, &server.address(), "nora/shop", Some(&token));
    there.unwrap().unwrap()
}

/// The last question, and what it carried.
fn last(server: &Server) -> (String, Value) {
    let asked = server.seen().pop().unwrap();
    let way = asked.head.split(' ').next().unwrap().to_owned();
    let body = serde_json::from_str(&asked.body).unwrap_or(Value::Null);
    (format!("{way} {}", asked.path), body)
}

#[test]
fn a_proposal_is_the_same_on_every_server() {
    for kind in ALL {
        let server = server(kind);
        let shop = shop(kind, &server);
        assert_eq!(shop.base().as_deref(), Ok("main"), "{kind:?}");
        let all = shop.open().unwrap();
        assert_eq!(all.len(), 1);
        let whole = shop.look(12).unwrap();
        let request = &whole.request;
        assert_eq!(all[0].number, 12);
        assert_eq!((&*request.title, &*request.body), ("Prices", "In cents."));
        assert_eq!((&*request.author, &*request.from), ("ada", "ada:prices"));
        assert_eq!((&*request.into, &*request.sha), ("main", "abc123"));
        assert_eq!((request.standing, request.at > 0), (Standing::Open, true));
        assert!(request.page.is_some(), "{kind:?}");
        let ready = if kind == Kind::Gitea {
            Ready::Yes
        } else {
            Ready::Held
        };
        assert_eq!(request.ready, ready, "{kind:?}");

        assert!(!whole.cut);
        let [file] = &whole.files[..] else {
            panic!("{kind:?}: {:?}", whole.files)
        };
        assert_eq!((&*file.path, file.what), ("src/cart.rs", What::Changed));
        assert_eq!(file.counts(), (2, 1));
        assert_eq!(file.hunks[0].lines[2].side, Side::New);
        assert_eq!(file.hunks[0].lines[2].new, Some(8));

        // A talk, with its answer; the one of a line gone; then the rest.
        let said: Vec<(&str, &str)> = whole
            .comments
            .iter()
            .map(|c| (&*c.author, &*c.text))
            .collect();
        let wanted = [
            ("nora", "Why three?"),
            ("ada", "A test says so."),
            ("nora", "Gone?"),
            ("nora", "Thank you."),
        ];
        assert_eq!(said, wanted, "{kind:?}");
        let on = |i: usize| whole.comments[i].line.as_ref().unwrap();
        assert_eq!((on(0).old, on(0).new), (None, Some(8)), "{kind:?}");
        assert_eq!((on(2).old, on(2).new), (Some(8), None), "{kind:?}");
        assert_eq!(whole.comments[0].thread, whole.comments[1].thread);
        assert_ne!(whole.comments[0].thread, whole.comments[2].thread);
        assert!(whole.comments[3].thread.is_none() && whole.comments[3].line.is_none());
        // Gitea does not say that a line changed since.
        assert_eq!(whole.comments[2].outdated, kind != Kind::Gitea);
        let grace = Said {
            who: "grace".into(),
            verdict: Verdict::Approve,
        };
        assert_eq!(whole.verdicts, [grace], "{kind:?}");
        // The account of the person, once in each question.
        for asked in server.seen() {
            assert!(asked.head.starts_with("GET "));
            assert_eq!(asked.head.matches(&sent(kind)).count(), 1);
        }
    }
}

/// What the person says goes once, where it should, for the commit they read.
#[test]
fn what_the_person_says_names_the_commit_they_read() {
    for kind in ALL {
        let server = server(kind);
        let shop = shop(kind, &server);
        let whole = shop.look(12).unwrap();
        let request = &whole.request;
        let project = project(kind);
        let writes = |server: &Server| {
            let all = server.seen().into_iter();
            all.filter(|a| !a.head.starts_with("GET ")).count()
        };
        assert_eq!(writes(&server), 0);

        let line = Line {
            path: "src/cart.rs".into(),
            before: "src/cart.rs".into(),
            old: None,
            new: Some(8),
        };
        shop.comment(request, Some(&line), "Why?").unwrap();
        let (to, what) = last(&server);
        match kind {
            Kind::GitHub => {
                assert_eq!(to, format!("POST {project}/pulls/12/comments"));
                let wanted = json!({"body": "Why?", "commit_id": "abc123", "path": "src/cart.rs", "side": "RIGHT", "line": 8});
                assert_eq!(what, wanted);
            }
            Kind::GitLab => {
                assert_eq!(to, format!("POST {project}/merge_requests/12/discussions"));
                assert_eq!(what["position"]["head_sha"], "abc123");
                assert_eq!(what["position"]["new_line"], 8);
                assert!(what["position"].get("old_line").is_none());
            }
            _ => {
                assert_eq!(to, format!("POST {project}/pulls/12/reviews"));
                assert_eq!(
                    (&what["commit_id"], &what["event"]),
                    (&json!("abc123"), &json!("COMMENT"))
                );
                assert_eq!(what["comments"][0]["new_position"], 8);
            }
        }

        shop.answer(request, &whole.comments[0], "I see.").unwrap();
        let (to, what) = last(&server);
        match kind {
            Kind::GitHub => assert_eq!(to, format!("POST {project}/pulls/12/comments/1/replies")),
            Kind::GitLab => {
                let place = "merge_requests/12/discussions/t1/notes";
                assert_eq!(to, format!("POST {project}/{place}"));
            }
            _ => assert_eq!(what["comments"][0]["new_position"], 8),
        }

        shop.judge(request, Verdict::Approve, "").unwrap();
        let (to, what) = last(&server);
        match kind {
            Kind::GitLab => {
                assert_eq!(to, format!("POST {project}/merge_requests/12/approve"));
                assert_eq!(what, json!({"sha": "abc123"}));
            }
            _ => {
                assert_eq!(to, format!("POST {project}/pulls/12/reviews"));
                let yes = if kind == Kind::GitHub {
                    "APPROVE"
                } else {
                    "APPROVED"
                };
                assert_eq!(
                    (&what["event"], &what["commit_id"]),
                    (&json!(yes), &json!("abc123"))
                );
            }
        }

        shop.merge(request, Way::Squash).unwrap();
        let (to, what) = last(&server);
        match kind {
            Kind::GitHub => {
                assert_eq!(to, format!("PUT {project}/pulls/12/merge"));
                assert_eq!(what, json!({"merge_method": "squash", "sha": "abc123"}));
            }
            Kind::GitLab => {
                assert_eq!(to, format!("PUT {project}/merge_requests/12/merge"));
                assert_eq!(what, json!({"squash": true, "sha": "abc123"}));
            }
            _ => {
                assert_eq!(to, format!("POST {project}/pulls/12/merge"));
                assert_eq!(
                    (&what["Do"], &what["head_commit_id"]),
                    (&json!("squash"), &json!("abc123"))
                );
            }
        }

        let made = shop.make(New {
            title: "Prices",
            body: "In cents.",
            from: "prices",
            into: "main",
            draft: true,
        });
        assert_eq!(made.unwrap().number, 12);
        let (_, what) = last(&server);
        match kind {
            Kind::GitHub => assert_eq!(
                (&what["draft"], &what["head"]),
                (&json!(true), &json!("prices"))
            ),
            Kind::GitLab => assert_eq!(what["title"], "Draft: Prices"),
            _ => assert_eq!(what["title"], "WIP: Prices"),
        }
        // A comment, an answer, a yes, a merge, a proposal: each once.
        assert_eq!(writes(&server), 5, "{kind:?}");
    }
}

/// Someone sent other commits since: nothing is said about lines that moved.
#[test]
fn a_line_of_before_is_not_commented_on_gitlab() {
    let server = server(Kind::GitLab);
    let shop = shop(Kind::GitLab, &server);
    let request = Request {
        sha: "0ld".into(),
        ..shop.look(12).unwrap().request
    };
    let line = Line {
        path: "a".into(),
        before: "a".into(),
        old: Some(1),
        new: Some(1),
    };
    let said = shop.comment(&request, Some(&line), "Why?");
    assert_eq!(said, Err(Fault::NotNow));
    assert!(server.seen().iter().all(|a| a.head.starts_with("GET ")));
}

#[test]
fn a_refusal_is_told_and_never_tried_again() {
    for kind in ALL {
        for (status, fault) in [
            (405, Fault::NotNow),
            (409, Fault::NotNow),
            (422, Fault::NotNow),
            (404, Fault::NotFound),
        ] {
            let reading = server(kind);
            let request = shop(kind, &reading).look(12).unwrap().request;
            let refusing = Server::new(move |_| Reply::new(status, "{}"));
            let there = shop(kind, &refusing);
            assert_eq!(
                there.merge(&request, Way::Merge),
                Err(fault),
                "{kind:?} {status}"
            );
            assert_eq!(refusing.seen().len(), 1, "{kind:?}");
        }
        let refusing = Server::new(|_| Reply::new(403, "{}"));
        let missing = shop(kind, &refusing).open();
        assert!(
            matches!(missing, Err(Fault::MissingRight { needs: Some(_) })),
            "{kind:?}"
        );
    }
}

#[test]
fn only_a_project_of_a_server_that_is_known_has_proposals() {
    let server = Server::new(|_| Reply::new(404, "{}"));
    for kind in [Kind::Bitbucket, Kind::Azure, Kind::BitbucketServer] {
        assert!(!read(kind));
        assert!(
            reviews(kind, &server.address(), "nora/shop", None)
                .unwrap()
                .is_none()
        );
    }
    for path in ["nora", "nora/../shop", "/shop", ""] {
        let there = reviews(Kind::GitHub, &server.address(), path, None);
        assert!(there.unwrap().is_none(), "{path}");
    }
    assert!(server.seen().is_empty());
}
