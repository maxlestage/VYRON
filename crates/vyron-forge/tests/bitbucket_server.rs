//! What Bitbucket Data Center has of its own: projects that are counted and
//! not pages, those of a person, and refusals told by the name of an error.

#[allow(dead_code)]
mod fake;

use fake::{Asked, Entry, Reply, Server, list, refused_by_server, secret, signed, working};
use std::time::Duration;
use vyron_forge::{
    Address, Fault, Files, Forge, Kind, Project, Token, Visibility, connect, identify, locate,
};

const SERVER: Kind = Kind::BitbucketServer;
const WHO: &str = "/rest/api/latest/profile/recent/repos";
const APP: Entry = Entry::new("WEB/app");

fn paths(projects: &[Project]) -> Vec<&str> {
    projects.iter().map(|p| p.path.as_str()).collect()
}

/// The account of the token of the tests, at this address.
fn at(address: &str) -> Box<dyn Forge> {
    let token = Token::new(&secret()).unwrap();
    connect(SERVER, &Address::parse(address).unwrap(), &token).unwrap()
}

/// A server that lists these projects, each in JSON, with `more` in the list.
fn listing(entries: &'static str, more: &'static str) -> Server {
    Server::new(move |asked| {
        if asked.path == list(SERVER) {
            Reply::new(200, format!(r#"{{"values":[{entries}],{more}}}"#))
        } else {
            working(SERVER, asked, &[], 50)
        }
    })
}

/// The projects of this list, that has one page.
fn listed(entries: &'static str) -> Vec<Project> {
    let server = listing(entries, r#""isLastPage":true"#);
    let page = server.connect(SERVER).projects("", None, &|| true).unwrap();
    assert!(!page.incomplete && page.next.is_none());
    let here = format!("{}/", server.origin);
    let mut projects = page.projects;
    for project in &mut projects {
        // On this server, whatever its port.
        project.web = project.web.strip_prefix(&here).unwrap().to_owned();
        project.clone = project.clone.strip_prefix(&here).unwrap().to_owned();
    }
    projects
}

#[test]
fn a_server_in_a_folder_is_asked_there() {
    let folder = "/bitbucket";
    let server = Server::new(move |asked| {
        let mut asked = asked.clone();
        asked.path = asked.path.strip_prefix(folder).unwrap().to_owned();
        working(SERVER, &asked, &[APP], 50)
    });
    let forge = at(&format!("{}{folder}", server.origin));
    assert_eq!(forge.who().unwrap().login, "nora");
    assert_eq!(forge.whole(), None);
    let page = forge.projects("", None, &|| true).unwrap();
    let project = &page.projects[0];
    assert_eq!(project.path, "WEB/app");
    assert_eq!(
        project.web,
        format!("{}/bitbucket/projects/WEB/repos/app", server.origin)
    );
    assert_eq!(
        project.clone,
        format!("{}/bitbucket/scm/WEB/app.git", server.origin)
    );
}

#[test]
fn the_server_says_where_the_next_page_starts() {
    // It gives two at a time, and starts five further: what it hides from
    // this token is counted too.
    let server = Server::new(|asked| {
        if asked.path != list(SERVER) {
            return working(SERVER, asked, &[], 50);
        }
        assert_eq!(asked.value("limit").as_deref(), Some("100"));
        let start = asked.value("start").unwrap();
        let (names, next) = match start.as_str() {
            "0" => (&["one", "two"][..], Some(5)),
            // Nothing for this token here: the list goes on by itself.
            "5" => (&[][..], Some(10)),
            "10" => (&["three"][..], None),
            other => panic!("never said: {other}"),
        };
        let values: Vec<_> = names
            .iter()
            .map(|slug| serde_json::json!({"slug": slug, "project": {"key": "WEB"}}))
            .collect();
        let body = serde_json::json!({"values": values, "limit": 2, "size": values.len(),
            "isLastPage": next.is_none(), "nextPageStart": next});
        Reply::new(200, body.to_string())
    });
    let forge = server.connect(SERVER);
    let first = forge.projects("", None, &|| true).unwrap();
    assert_eq!(paths(&first.projects), ["WEB/one", "WEB/two"]);
    let second = forge.projects("", first.next, &|| true).unwrap();
    assert_eq!(paths(&second.projects), ["WEB/three"]);
    assert!(second.next.is_none() && !second.incomplete);
    assert_eq!(server.seen().len(), 3);
}

#[test]
fn a_page_that_leads_nowhere_ends_the_list() {
    let app = r#"{"slug":"app","project":{"key":"WEB"}}"#;
    for more in [
        // Again from the start, and no place at all.
        r#""isLastPage":false,"nextPageStart":0"#,
        r#""isLastPage":false,"nextPageStart":null"#,
        r#""isLastPage":false"#,
    ] {
        let server = listing(app, more);
        let page = server.connect(SERVER).projects("", None, &|| true).unwrap();
        assert_eq!(paths(&page.projects), ["WEB/app"]);
        // It is said that some are missing.
        assert!(page.next.is_none() && page.incomplete, "{more}");
        assert_eq!(server.seen().len(), 1);
    }
}

#[test]
fn the_projects_of_a_person_are_under_their_name() {
    let found = listed(
        r#"{"slug":"app","name":"App","public":false,"project":
            {"key":"~NORA","name":"Nora Petit","type":"PERSONAL",
             "owner":{"name":"Nora","slug":"nora","displayName":"Nora Petit"}}},
           {"slug":"notes","project":{"key":"~NORA.PETIT","type":"PERSONAL"}},
           {"slug":"mail","project":{"key":"~NORA_EXAMPLE.COM",
             "owner":{"name":"nora@example.com","slug":"nora_example.com"}}}"#,
    );
    let places: Vec<_> = found
        .iter()
        .map(|p| (p.path.as_str(), p.web.as_str(), p.clone.as_str()))
        .collect();
    assert_eq!(
        places,
        [
            ("~nora/app", "users/nora/repos/app", "scm/~nora/app.git"),
            (
                "~nora.petit/notes",
                "users/nora.petit/repos/notes",
                "scm/~nora.petit/notes.git"
            ),
            (
                "~nora_example.com/mail",
                "users/nora_example.com/repos/mail",
                "scm/~nora_example.com/mail.git"
            ),
        ]
    );
    // The name of the person finds what is theirs.
    assert!(found[0].has("petit app") && !found[1].has("notes maps"));
}

#[test]
fn a_project_is_said_as_the_server_says_it() {
    let found = listed(
        r#"{"slug":"open","public":true,"archived":false,"state":"AVAILABLE",
             "description":"The site","project":{"key":"WEB","public":false}},
           {"slug":"old","archived":true,"project":{"key":"WEB","public":true}},
           {"slug":"away","state":"OFFLINE","project":{"key":"WEB"}},
           {"slug":"new","state":"INITIALISING","project":{"key":"WEB"}}"#,
    );
    let said: Vec<_> = found
        .iter()
        .map(|p| (p.name.as_str(), p.visibility, p.archived, p.files))
        .collect();
    assert_eq!(
        said,
        [
            ("open", Visibility::Public, false, Files::Here),
            // Those of a public project are public.
            ("old", Visibility::Public, true, Files::Here),
            // Nobody can open them for now: it is not a right that is missing.
            ("away", Visibility::Private, false, Files::Disabled),
            ("new", Visibility::Private, false, Files::Disabled),
        ]
    );
    assert_eq!(found[0].description.as_deref(), Some("The site"));
    assert!(found.iter().all(|p| p.branch.is_none()));
}

#[test]
fn who_is_there_is_read_in_a_header() {
    for (said, login) in [
        (Some("nora"), "nora"),
        (Some("nora%40example.com"), "nora@example.com"),
        // Not written as an address is.
        (Some("100%"), "100%"),
        (Some("anonymous"), "Bitbucket"),
        (Some("  "), "Bitbucket"),
        // A proxy may take it out.
        (None, "Bitbucket"),
    ] {
        let server = Server::new(move |asked| {
            assert!(signed(SERVER, asked));
            assert_eq!(asked.value("limit").as_deref(), Some("1"));
            let reply = Reply::new(200, r#"{"values":[],"isLastPage":true}"#);
            match said {
                Some(said) => reply.with("X-AUSERNAME", said),
                None => reply,
            }
        });
        let account = server.connect(SERVER).who().unwrap();
        assert_eq!((account.login.as_str(), account.name), (login, None));
    }
}

#[test]
fn a_refusal_is_told_by_the_name_of_its_error() {
    const NOT_ALLOWED: &str = "com.atlassian.bitbucket.AuthorisationException";
    const WRONG: &str = "com.atlassian.bitbucket.auth.IncorrectPasswordAuthenticationException";
    const LEFT: &str = "com.atlassian.bitbucket.auth.NoAccessAuthenticationException";
    let right = Fault::MissingRight {
        needs: Some("Repository read"),
    };
    let refused = |error: &'static str, name: Option<&'static str>| {
        let server = Server::new(move |_| {
            // The answer repeats the token: it must not go further.
            let reply = refused_by_server(error, &secret());
            match name {
                Some(name) => reply.with("X-AUSERNAME", name),
                None => reply,
            }
        });
        let forge = server.connect(SERVER);
        let fault = forge.who().unwrap_err();
        let list = forge.projects("", None, &|| true).unwrap_err();
        assert_eq!(fault, list);
        assert!(!format!("{fault:?} {fault}").contains(&secret()));
        fault
    };
    assert_eq!(refused(WRONG, None), Fault::BadToken);
    assert_eq!(refused(NOT_ALLOWED, Some("nora")), right);
    // A stranger is refused in the same words: the token is not known.
    assert_eq!(refused(NOT_ALLOWED, None), Fault::BadToken);
    assert_eq!(refused(NOT_ALLOWED, Some("anonymous")), Fault::BadToken);
    // Another token would not help who may not use the server any more.
    assert_eq!(refused(LEFT, None), Fault::KeptOut);
    assert_eq!(refused(LEFT, Some("nora")), Fault::KeptOut);
    let full = Server::new(|_| Reply::new(403, r#"{"errors":[{"message":"Licence"}]}"#));
    assert_eq!(full.connect(SERVER).who(), Err(Fault::KeptOut));
}

#[test]
fn a_busy_server_is_not_a_refusal() {
    let busy = r#"{"errors":[{"context":null,"message":"Too many","exceptionName":null}]}"#;
    for (reply, wait) in [
        (Reply::new(429, busy).with("Retry-After", "5"), 5),
        // It does not always say how long.
        (Reply::new(429, busy), 60),
        (Reply::new(403, busy).with("Retry-After", "7"), 7),
    ] {
        let bytes = (reply.status, reply.headers, reply.body);
        let server = Server::new(move |_| {
            let (status, headers, body) = bytes.clone();
            let mut reply = Reply::new(status, body);
            reply.headers = headers;
            reply
        });
        let wait = Duration::from_secs(wait);
        let expected = Fault::TooMany { wait };
        assert_eq!(server.connect(SERVER).who(), Err(expected));
    }
}

/// A server in this folder, that sends to its page to sign in all that its
/// API does not know, and says what it is to a stranger or not.
fn in_folder(folder: &'static str, tells: bool) -> Server {
    Server::new(move |asked: &Asked| {
        let Some(path) = asked.path.strip_prefix(folder) else {
            return Reply::new(404, "<html>Not here</html>");
        };
        if !path.starts_with("/rest/") {
            return Reply::new(302, "").with("Location", format!("{folder}/login"));
        }
        if path == "/rest/api/latest/application-properties" && tells {
            let said = r#"{"version":"8.19.1","buildNumber":"8019001","displayName":"Code"}"#;
            return Reply::new(200, said);
        }
        let mut asked = asked.clone();
        asked.path = path.to_owned();
        working(SERVER, &asked, &[APP], 50)
    })
}

#[test]
fn the_page_of_a_project_is_not_taken_for_the_server() {
    // As a browser leaves them.
    for page in [
        "/projects/WEB",
        "/projects/WEB/repos/app/browse/src/été (1).rs?at=refs%2Fheads%2Fmain",
        "/users/nora/repos/app/pull-requests/12/overview",
        "/scm/~nora/app.git",
        "/dashboard",
    ] {
        for folder in ["", "/bitbucket", "/%C3%89quipe"] {
            let server = in_folder(folder, false);
            let whole = format!("{}{folder}", server.origin);
            let forge = at(&format!("{whole}{page}"));
            assert_eq!(forge.who().unwrap().login, "nora", "{folder} {page}");
            assert_eq!(forge.whole().unwrap().web(), whole);
            // Where the server tells itself, its address is found before.
            let server = in_folder(folder, true);
            let page = Address::parse(&format!("{}{folder}{page}", server.origin)).unwrap();
            let (found, kind) = locate(&page).unwrap().unwrap();
            assert_eq!(kind, SERVER);
            assert_eq!(found.web(), format!("{}{folder}", server.origin));
        }
    }
    // Nothing above: what went wrong with the page is told.
    let nothing = Server::new(|_| Reply::new(404, "<html>Not found</html>"));
    let forge = at(&format!("{}/projects/WEB", nothing.origin));
    assert_eq!(forge.who(), Err(Fault::NotThisServer));
    assert_eq!(forge.whole(), None);
    // The token that the server above refuses is the one to blame.
    let server = Server::new(|asked| match asked.path.as_str() {
        WHO => refused_by_server("com.atlassian.bitbucket.auth.Wrong", "No"),
        _ => Reply::new(404, "<html>Not found</html>"),
    });
    let forge = at(&format!("{}/projects/WEB", server.origin));
    assert_eq!(forge.who(), Err(Fault::BadToken));
}

#[test]
fn only_a_server_that_says_all_three_is_one() {
    for (status, body, told) in [
        (
            200,
            r#"{"version":"7.21.0","buildNumber":7021000,"buildDate":"1","displayName":"Our Git"}"#,
            true,
        ),
        // Another program that has a version.
        (200, r#"{"version":"7.21.0"}"#, false),
        (200, r#"{"version":"7.21.0","buildNumber":"1"}"#, false),
        (
            401,
            r#"{"version":"1","buildNumber":"1","displayName":"B"}"#,
            false,
        ),
        (200, "<html>Sign in</html>", false),
    ] {
        let server = Server::new(move |asked| {
            // A stranger asks: no token goes to a server not known yet.
            assert_eq!(asked.header("authorization"), None);
            match asked.path.as_str() {
                "/rest/api/latest/application-properties" => Reply::new(status, body),
                _ => Reply::new(404, "<html>Not found</html>"),
            }
        });
        let kind = told.then_some(SERVER);
        assert_eq!(identify(&server.address()), Ok(kind), "{body}");
    }
}
