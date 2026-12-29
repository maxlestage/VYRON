//! The files joined to a page: they are there when the page is seen.

use super::*;
use std::io::{self, Read};
use std::sync::Mutex;
use vyron_forge::releases::{Failed, File};

const TEXT: &str = "the program, for Linux";

fn opens() -> io::Result<Box<dyn Read>> {
    Ok(Box::new(TEXT.as_bytes()))
}

fn file<'a>(name: &'a str, open: &'a dyn Fn() -> io::Result<Box<dyn Read>>) -> File<'a> {
    File {
        name,
        size: TEXT.len() as u64,
        open,
    }
}

/// What a server has of the release.
#[derive(Default)]
struct There {
    made: bool,
    seen: bool,
    files: Vec<(String, String)>,
}

/// What went wrong, and at which request.
type Trouble = fn(&Asked) -> Option<Reply>;

fn method(asked: &Asked) -> &str {
    asked.head.split(' ').next().unwrap_or_default()
}

/// The path a draft is changed and taken away at.
fn path_of_draft(kind: Kind) -> String {
    format!("{}/releases/7", project(kind))
}

/// A server that takes files as this kind does, and has `trouble`.
fn taking(kind: Kind, trouble: Trouble) -> (Server, Arc<Mutex<There>>) {
    let there = Arc::new(Mutex::new(There::default()));
    let kept = Arc::clone(&there);
    let server = Server::new(move |asked| {
        let mut there = kept.lock().unwrap();
        if let Some(reply) = trouble(asked) {
            return reply;
        }
        let origin = format!("http://{}", asked.header("host").unwrap());
        let page = format!("{origin}/nora/shop/releases/v1.3.0");
        let releases = format!("{}/releases", project(kind));
        let draft = path_of_draft(kind);
        let packages = format!("{}/packages/generic/shop/v1.3.0/", project(kind));
        match (method(asked), asked.path.as_str()) {
            ("POST", path) if path == releases => {
                let body: Value = serde_json::from_str(&asked.body).unwrap();
                there.made = true;
                there.seen = body["draft"] != json!(true);
                let mut said: Value = serde_json::from_str(&answer(kind, &page)).unwrap();
                said["upload_url"] = json!(format!("{origin}/up/7/assets{{?name,label}}"));
                Reply::new(201, said.to_string())
            }
            ("POST", path) if path == "/up/7/assets" || path == format!("{draft}/assets") => {
                assert!(there.made && !there.seen, "{kind:?}");
                let name = asked.value("name").unwrap();
                there.files.push((name, asked.body.clone()));
                Reply::new(201, "{}")
            }
            ("PUT", path) if path.starts_with(&packages) => {
                assert!(!there.made);
                let name = path[packages.len()..].to_owned();
                there.files.push((name, asked.body.clone()));
                Reply::new(201, r#"{"message": "201 Created"}"#)
            }
            ("PATCH", path) if path == draft => {
                assert_eq!(asked.body, r#"{"draft":false}"#);
                there.seen = true;
                Reply::new(200, answer(kind, &page))
            }
            ("DELETE", path) if path == draft => {
                *there = There::default();
                Reply::new(204, "")
            }
            ("GET", path) if path == path_of_tag(kind, "v1.3.0") => Reply::new(200, "{}"),
            ("GET", path) if path == path_of_release(kind) && there.seen => {
                Reply::new(200, answer(kind, &page))
            }
            _ => Reply::new(404, r#"{"message": "404 Not Found"}"#),
        }
    });
    (server, there)
}

#[test]
fn a_page_is_seen_with_all_its_files() {
    for kind in ALL {
        let (server, there) = taking(kind, |_| None);
        let told = Mutex::new(Vec::new());
        let said = |at, bytes| {
            told.lock().unwrap().push((at, bytes));
            true
        };
        let files = [file("shop-linux.zip", &opens), file("My app.zip", &opens)];
        let made = shop(kind, &server).publish(RELEASE, &files, &said);
        let page = Some(format!("{}/nora/shop/releases/v1.3.0", server.origin));
        assert_eq!(made, Ok(Shown { page }), "{kind:?}");
        let there = there.lock().unwrap();
        assert!(there.seen, "{kind:?}");
        let names: Vec<&str> = there.files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["shop-linux.zip", "My.app.zip"], "{kind:?}");
        for (name, body) in &there.files {
            if kind == Kind::Gitea {
                assert_eq!(body.matches(TEXT).count(), 1);
                assert!(body.contains(&format!("name=\"attachment\"; filename=\"{name}\"")));
                continue;
            }
            assert_eq!(body, TEXT, "{kind:?}");
        }
        let told = told.into_inner().unwrap();
        assert_eq!(told.first(), Some(&(0, 0)), "{kind:?}");
        assert!(told.contains(&(1, TEXT.len() as u64)), "{kind:?}");
        // The person's account signs each request, once; a file has its size.
        for asked in server.seen() {
            assert_eq!(asked.head.matches(&sent(kind)).count(), 1, "{kind:?}");
            assert_eq!(asked.header("transfer-encoding"), None, "{kind:?}");
        }
    }
}

/// The page of GitLab leads to the files.
#[test]
fn the_page_of_gitlab_has_the_links() {
    let (server, _) = taking(Kind::GitLab, |_| None);
    let files = [file("shop.zip", &opens)];
    let done = shop(Kind::GitLab, &server).publish(RELEASE, &files, &on);
    assert!(done.is_ok());
    let seen = server.seen();
    let post = seen.iter().find(|asked| is_a_post(asked)).unwrap();
    let body: Value = serde_json::from_str(&post.body).unwrap();
    let url = format!(
        "{}{}/packages/generic/shop/v1.3.0/shop.zip",
        server.origin,
        project(Kind::GitLab)
    );
    let link = json!({
        "name": "shop.zip",
        "url": url,
        "direct_asset_path": "/shop.zip",
        "link_type": "package",
    });
    assert_eq!(body["assets"]["links"], json!([link]));
}

/// The second file is refused: nobody sees a page with half of them.
#[test]
fn a_file_that_does_not_arrive_leaves_no_page() {
    let refused: Trouble = |asked| {
        let is_it =
            asked.path.ends_with("b.zip") || asked.value("name").as_deref() == Some("b.zip");
        is_it.then(|| Reply::new(413, r#"{"message": "too large"}"#))
    };
    for kind in ALL {
        let (server, there) = taking(kind, refused);
        let files = [file("a.zip", &opens), file("b.zip", &opens)];
        let made = shop(kind, &server).publish(RELEASE, &files, &on);
        let failed = Failed {
            fault: Fault::Status(413),
            file: Some(1),
            // The first one stays among the packages of GitLab.
            left: kind == Kind::GitLab,
        };
        assert_eq!(made, Err(failed), "{kind:?}");
        let there = there.lock().unwrap();
        assert!(!there.made && !there.seen, "{kind:?}");
    }
}

#[test]
fn a_file_that_changed_or_is_gone_leaves_no_page() {
    for kind in ALL {
        let gone = || Err(io::ErrorKind::NotFound.into());
        let gone = file("a.zip", &gone);
        let shorter = File {
            size: TEXT.len() as u64 + 1,
            ..file("a.zip", &opens)
        };
        for bad in [gone, shorter] {
            let (server, there) = taking(kind, |_| None);
            let made = shop(kind, &server).publish(RELEASE, &[bad], &on);
            let failed = Failed {
                fault: Fault::NoFile,
                file: Some(0),
                left: false,
            };
            assert_eq!(made, Err(failed), "{kind:?}");
            assert!(!there.lock().unwrap().made, "{kind:?}");
        }
    }
}

#[test]
fn the_person_stops_the_sending() {
    for kind in ALL {
        let (server, there) = taking(kind, |_| None);
        let files = [file("a.zip", &opens)];
        let made = shop(kind, &server).publish(RELEASE, &files, &|_, bytes| bytes == 0);
        assert_eq!(made.unwrap_err().fault, Fault::Stopped, "{kind:?}");
        assert!(!there.lock().unwrap().made, "{kind:?}");
    }
}

/// The last file has just arrived: no page is shown after a no.
#[test]
fn the_person_stops_it_at_the_very_end() {
    for kind in ALL {
        let (server, there) = taking(kind, |_| None);
        let files = [file("a.zip", &opens)];
        let whole = Mutex::new(0);
        let said = |_, bytes| {
            let mut whole = whole.lock().unwrap();
            *whole += usize::from(bytes == TEXT.len() as u64);
            *whole < 2
        };
        let made = shop(kind, &server).publish(RELEASE, &files, &said);
        let failed = Failed {
            fault: Fault::Stopped,
            file: Some(0),
            left: kind == Kind::GitLab,
        };
        assert_eq!(made, Err(failed), "{kind:?}");
        assert!(!there.lock().unwrap().made, "{kind:?}");
    }
}

/// The draft cannot be shown, nor taken away: it is said.
#[test]
fn a_draft_that_stays_is_said() {
    for kind in [Kind::GitHub, Kind::Gitea] {
        let (server, there) = taking(kind, |asked| {
            matches!(method(asked), "PATCH" | "DELETE").then(|| Reply::new(500, "{}"))
        });
        let files = [file("a.zip", &opens)];
        let made = shop(kind, &server).publish(RELEASE, &files, &on);
        let failed = Failed {
            fault: Fault::Status(500),
            file: None,
            left: true,
        };
        assert_eq!(made, Err(failed), "{kind:?}");
        assert!(!there.lock().unwrap().seen, "{kind:?}");
    }
}

/// The token goes to the server of the account, and nowhere else.
#[test]
fn a_place_for_the_files_on_another_server_is_refused() {
    let (server, there) = taking(Kind::GitHub, |asked| {
        let is_it = is_a_post(asked) && asked.path.ends_with("/releases");
        let said = json!({"id": 7, "upload_url": "https://uploads.example.net/7/assets{?name}"});
        is_it.then(|| Reply::new(201, said.to_string()))
    });
    let files = [file("a.zip", &opens)];
    let made = shop(Kind::GitHub, &server).publish(RELEASE, &files, &on);
    assert_eq!(made.unwrap_err().fault, Fault::Unreadable);
    assert!(there.lock().unwrap().files.is_empty());
    let last = server.seen().pop().unwrap();
    assert_eq!(method(&last), "DELETE");
}
