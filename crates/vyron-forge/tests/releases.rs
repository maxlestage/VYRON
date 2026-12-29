//! One series of tests for the pages of the releases, on a fake server of
//! each service: the same project, that has the tag `v1.3.0`.

#[allow(dead_code)]
mod fake;

use fake::{Asked, Reply, Server, api, secret, sent};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_forge::releases::{Found, Publisher, Release, Shown, publisher, shown};
use vyron_forge::{Address, Fault, Kind, Token};

#[path = "releases/files.rs"]
mod files;

/// Nobody stops it.
fn on(_: usize, _: u64) -> bool {
    true
}

const ALL: [Kind; 3] = [Kind::GitHub, Kind::GitLab, Kind::Gitea];

const RELEASE: Release = Release {
    tag: "v1.3.0",
    name: "Version 1.3.0",
    notes: "### Added\n\n- A \"discount\" code é",
    early: false,
};

/// The path of the project.
fn project(kind: Kind) -> String {
    match kind {
        Kind::GitLab => format!("{}/projects/nora%2Fshop", api(kind)),
        _ => format!("{}/repos/nora/shop", api(kind)),
    }
}

fn path_of_tag(kind: Kind, tag: &str) -> String {
    let project = project(kind);
    match kind {
        Kind::GitHub => format!("{project}/git/ref/tags/{tag}"),
        Kind::GitLab => format!("{project}/repository/tags/{tag}"),
        _ => format!("{project}/tags/{tag}"),
    }
}

fn path_of_release(kind: Kind) -> String {
    match kind {
        Kind::GitLab => format!("{}/releases/v1.3.0", project(kind)),
        _ => format!("{}/releases/tags/v1.3.0", project(kind)),
    }
}

fn answer(kind: Kind, page: &str) -> String {
    match kind {
        Kind::GitLab => json!({"tag_name": "v1.3.0", "_links": {"self": page}}),
        _ => json!({"id": 7, "tag_name": "v1.3.0", "html_url": page}),
    }
    .to_string()
}

fn is_a_post(asked: &Asked) -> bool {
    asked.head.starts_with("POST ")
}

/// A server with the project, the tag, and a release once it was made.
fn working(kind: Kind) -> Server {
    let made = AtomicBool::new(false);
    Server::new(move |asked| {
        let origin = format!("http://{}", asked.header("host").unwrap());
        let page = format!("{origin}/nora/shop/releases/v1.3.0");
        let none = Reply::new(404, r#"{"message": "404 Not Found"}"#);
        if is_a_post(asked) {
            assert_eq!(asked.path, format!("{}/releases", project(kind)));
            if made.swap(true, Ordering::SeqCst) {
                return Reply::new(422, r#"{"message": "Validation Failed"}"#);
            }
            return Reply::new(201, answer(kind, &page));
        }
        match asked.path.as_str() {
            path if path == project(kind) => Reply::new(200, "{}"),
            path if path == path_of_tag(kind, "v1.3.0") => Reply::new(200, "{}"),
            path if path == path_of_release(kind) && made.load(Ordering::SeqCst) => {
                Reply::new(200, answer(kind, &page))
            }
            _ => none,
        }
    })
}

fn shop(kind: Kind, server: &Server) -> Arc<dyn Publisher> {
    let token = Token::new(&secret()).unwrap();
    let found = publisher(kind, &server.address(), "nora/shop", Some(&token));
    found.unwrap().unwrap()
}

#[test]
fn a_page_is_made_once_for_a_tag_that_is_there() {
    for kind in ALL {
        let server = working(kind);
        let shop = shop(kind, &server);
        let nothing = Found {
            tag: true,
            release: None,
        };
        assert_eq!(shop.look("v1.3.0"), Ok(nothing), "{kind:?}");
        let page = Some(format!("{}/nora/shop/releases/v1.3.0", server.origin));
        let made = Shown { page };
        assert_eq!(
            shop.publish(RELEASE, &[], &on),
            Ok(made.clone()),
            "{kind:?}"
        );
        let found = Found {
            tag: true,
            release: Some(made),
        };
        assert_eq!(shop.look("v1.3.0"), Ok(found), "{kind:?}");
        // There is one now: nothing more is sent.
        assert_eq!(
            shop.publish(RELEASE, &[], &on),
            Err(Fault::NotNow.into()),
            "{kind:?}"
        );
        let seen = server.seen();
        let posts: Vec<&Asked> = seen.iter().filter(|asked| is_a_post(asked)).collect();
        let [post] = posts[..] else {
            panic!("{kind:?}: {posts:?}")
        };
        let body: Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(body["tag_name"], "v1.3.0");
        assert_eq!(body["name"], "Version 1.3.0");
        let notes = if kind == Kind::GitLab {
            "description"
        } else {
            assert_eq!(
                (&body["draft"], &body["prerelease"]),
                (&json!(false), &json!(false))
            );
            "body"
        };
        assert_eq!(body[notes], RELEASE.notes);
        for asked in &seen {
            assert_eq!(asked.head.matches(&sent(kind)).count(), 1, "{kind:?}");
        }
    }
}

/// GitHub and Gitea would make the tag themselves, on another commit.
#[test]
fn a_tag_that_the_server_has_not_is_never_asked_for() {
    for kind in ALL {
        let server = working(kind);
        let shop = shop(kind, &server);
        let none = Found {
            tag: false,
            release: None,
        };
        assert_eq!(shop.look("v9.0.0"), Ok(none), "{kind:?}");
        let release = Release {
            tag: "v9.0.0",
            ..RELEASE
        };
        assert_eq!(
            shop.publish(release, &[], &on),
            Err(Fault::NotFound.into()),
            "{kind:?}"
        );
        assert!(!server.seen().iter().any(is_a_post), "{kind:?}");
    }
}

/// A project that this account does not see is not one without the tag.
#[test]
fn a_hidden_project_is_not_a_missing_tag() {
    for kind in ALL {
        let server = Server::new(|_| Reply::new(404, r#"{"message": "404"}"#));
        let shop = shop(kind, &server);
        assert_eq!(shop.look("v1.3.0"), Err(Fault::NotFound), "{kind:?}");
    }
}

#[test]
fn a_refusal_names_the_right_that_is_missing() {
    for kind in ALL {
        let tag = path_of_tag(kind, "v1.3.0");
        let server = Server::new(move |asked| match asked.path == tag {
            true => Reply::new(200, "{}"),
            _ if is_a_post(asked) => Reply::new(403, r#"{"message": "no"}"#),
            false => Reply::new(404, "{}"),
        });
        let right = match kind {
            Kind::GitHub => "Contents: Read and write",
            Kind::GitLab => "api",
            _ => "write:repository",
        };
        let missing = Fault::MissingRight { needs: Some(right) };
        assert_eq!(
            shop(kind, &server).publish(RELEASE, &[], &on),
            Err(missing.into()),
            "{kind:?}"
        );
    }
}

/// An early release is not shown as the last version.
#[test]
fn an_early_release_is_said_to_be_one() {
    for kind in [Kind::GitHub, Kind::Gitea] {
        let server = working(kind);
        let early = Release {
            early: true,
            ..RELEASE
        };
        shop(kind, &server).publish(early, &[], &on).unwrap();
        let seen = server.seen();
        let post = seen.iter().find(|asked| is_a_post(asked)).unwrap();
        let body: Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(body["prerelease"], json!(true), "{kind:?}");
    }
}

/// The page is opened in a browser as if VYRON knew it.
#[test]
fn a_page_of_another_server_is_not_given() {
    for kind in ALL {
        let tag = path_of_tag(kind, "v1.3.0");
        let server = Server::new(move |asked| match asked.path == tag {
            true => Reply::new(200, "{}"),
            _ if is_a_post(asked) => Reply::new(201, answer(kind, "https://other.example.com/x")),
            false => Reply::new(404, "{}"),
        });
        let made = shop(kind, &server).publish(RELEASE, &[], &on);
        assert_eq!(made, Ok(Shown { page: None }), "{kind:?}");
    }
}

/// A name chosen by someone else stays a name.
#[test]
fn a_tag_does_not_lead_to_another_path() {
    for kind in ALL {
        let server = Server::new(|_| Reply::new(200, "{}"));
        shop(kind, &server).look("../../x?a=1#b/é").unwrap();
        for asked in server.seen() {
            assert!(asked.path.starts_with(&project(kind)), "{}", asked.path);
            assert_eq!(asked.value("a"), None, "{kind:?}");
        }
    }
}

#[test]
fn what_has_no_page_is_said_at_once() {
    let address = Address::parse("https://git.example.com").unwrap();
    let is = |kind, path: &str| publisher(kind, &address, path, None).unwrap().is_some();
    for kind in Kind::ALL {
        assert_eq!(is(kind, "nora/shop"), shown(kind), "{kind:?}");
        assert!(!is(kind, "nora/../shop"), "{kind:?}");
    }
}
