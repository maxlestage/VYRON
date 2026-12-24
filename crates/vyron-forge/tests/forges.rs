//! One series of tests, run on a fake server of each kind.

mod fake;

use fake::{
    Entry, Reply, Server, all_at_once, api, before, blames_the_token, dated, endless, goes_on,
    has_names, in_order, lacks_a_right, list, list_body, names_the_branch, next, nora,
    nothing_there, page_asked, path_of, places, says_archived, says_internal, says_rights, secret,
    sent, tells_itself, to_know_who, working,
};
use std::io::{Read, Write};
use std::time::Duration;
use vyron_forge::{
    Address, Fault, Files, Forge, Kind, May, Project, Token, Visibility, Why, connect, identify,
    locate,
};

const APP: Entry = Entry::new("nora/app");

/// Every project the account lists, page after page.
fn all(forge: &dyn Forge, find: &str) -> Vec<Project> {
    let mut projects = Vec::new();
    let mut after = None;
    loop {
        let page = forge.projects(find, after, &|| true).unwrap();
        projects.extend(page.projects);
        after = page.next;
        if after.is_none() {
            return projects;
        }
    }
}

fn paths(projects: &[Project]) -> Vec<&str> {
    projects.iter().map(|p| p.path.as_str()).collect()
}

/// What each question of the account gives on this server.
fn faults(forge: &dyn Forge) -> [Fault; 2] {
    [
        forge.who().unwrap_err(),
        forge.projects("", None, &|| true).unwrap_err(),
    ]
}

#[test]
fn the_token_says_who_it_belongs_to() {
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &[], 50));
        let account = server.connect(kind).who().unwrap();
        assert_eq!(account, nora(kind), "{kind:?}");
        let seen = server.seen();
        assert_eq!(seen.len(), to_know_who(kind));
        for asked in seen {
            assert!(asked.header("user-agent").unwrap().starts_with("VYRON/"));
            // The token is in its header, and there alone.
            assert_eq!(asked.head.matches(&sent(kind)).count(), 1);
            let plain = usize::from(sent(kind) == secret());
            assert_eq!(asked.head.matches(&secret()).count(), plain);
        }
    }
}

#[test]
fn the_projects_come_most_recent_first_page_by_page() {
    const FIVE: [Entry; 5] = [
        Entry::new("nora/one"),
        Entry::new("nora/two"),
        Entry::new("team/three"),
        Entry::new("team/four"),
        Entry::new("team/five"),
    ];
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &FIVE, 2));
        let forge = server.connect(kind);
        let first = forge.projects("", None, &|| true).unwrap();
        let order = in_order(kind, &FIVE.map(|entry| entry.path));
        // One that lists all at once has nothing left for a second page.
        let page = if all_at_once(kind) { 5 } else { 2 };
        assert_eq!(paths(&first.projects), order[..page]);
        assert_eq!(first.next.is_some(), page < 5);
        assert!(!first.incomplete);
        assert_eq!(paths(&all(&*forge, "")), order, "{kind:?}");
        // The order is asked to the server, the way it knows.
        let seen = server.seen();
        let asked = seen.iter().find(|a| a.path == list(kind)).unwrap();
        let (sort, order) = match kind {
            Kind::GitHub => (("sort", "pushed"), ("direction", "desc")),
            Kind::GitLab => (("order_by", "last_activity_at"), ("sort", "desc")),
            Kind::Gitea => (("sort", "updated"), ("order", "desc")),
            Kind::Bitbucket => (("sort", "-updated_on"), ("pagelen", "100")),
            // It has no order to ask for: nothing else is asked.
            Kind::Azure => (("api-version", "5.0"), ("api-version", "5.0")),
            // Nor has this one, that leaves out those that are archived.
            Kind::BitbucketServer => (("archived", "ALL"), ("limit", "100")),
        };
        for (name, value) in [sort, order] {
            assert_eq!(asked.value(name).as_deref(), Some(value), "{kind:?}");
        }
        // Only the projects of the account.
        match kind {
            Kind::GitHub | Kind::Bitbucket | Kind::Azure => {}
            Kind::GitLab => assert_eq!(asked.value("membership").as_deref(), Some("true")),
            Kind::Gitea => assert_eq!(asked.value("uid").as_deref(), Some("42")),
            // All that the account can read: asked with a permission, the
            // server leaves out those that are only public.
            Kind::BitbucketServer => assert_eq!(asked.value("permission"), None),
        }
    }
}

#[test]
fn a_list_that_never_ends_is_ended() {
    for kind in Kind::ALL {
        let server = Server::new(move |asked| {
            let reply = working(kind, asked, &[APP], 50);
            endless(kind, reply)
        });
        let forge = server.connect(kind);
        let mut after = None;
        let mut pages = 0;
        let last = loop {
            let page = forge.projects("", after, &|| true).unwrap();
            pages += 1;
            after = page.next;
            if after.is_none() {
                break page;
            }
        };
        let asked = server.seen();
        let asked = asked.iter().filter(|a| a.path == list(kind)).count();
        let asks = if all_at_once(kind) { 1 } else { 500 };
        assert_eq!(asked, asks, "{kind:?}");
        // One of a site with several lists passes over the pages with nothing.
        if kind != Kind::Bitbucket {
            assert_eq!(pages, 500, "{kind:?}");
        }
        assert!(last.incomplete);
    }
}

#[test]
fn a_search_is_among_the_projects_of_the_account() {
    const SOME: [Entry; 4] = [
        Entry::new("nora/maps"),
        Entry::new("nora/notes"),
        Entry {
            description: "Les cartes de l'Équipe, & plus",
            ..Entry::new("team/tiles")
        },
        Entry::new("maps/engine"),
    ];
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &SOME, 1));
        let forge = server.connect(kind);
        assert_eq!(
            paths(&all(&*forge, " MAPS ")),
            in_order(kind, &["nora/maps", "maps/engine"]),
            "{kind:?}"
        );
        assert_eq!(paths(&all(&*forge, "équipe, &")), ["team/tiles"]);
        assert_eq!(all(&*forge, "nothing like it"), []);
    }
}

#[test]
fn a_search_finds_the_same_projects_on_every_server() {
    const SOME: [Entry; 5] = [
        Entry::new("atelier/vyron-ui"),
        Entry::new("atelier/ui"),
        Entry {
            description: "Maps of the team, and more",
            ..Entry::new("nora/app")
        },
        Entry::new("nora/maps"),
        Entry::new("réseau/notes"),
    ];
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &SOME, 2));
        let forge = server.connect(kind);
        for (find, expected) in [
            // The name of an organization or of a group alone.
            ("atelier", &["atelier/vyron-ui", "atelier/ui"][..]),
            ("RÉSEAU", &["réseau/notes"]),
            // A word of two letters, alone or after a longer one.
            ("ui", &["atelier/vyron-ui", "atelier/ui"]),
            ("vyron ui", &["atelier/vyron-ui"]),
            ("maps ui", &[]),
            // Words that are not side by side, nor in the same text.
            ("nora app", &["nora/app"]),
            ("app maps", &["nora/app"]),
            // A comma is a letter like the others.
            ("team, more", &["nora/app"]),
            ("notes,maps", &[]),
            ("\"ui\"", &[]),
            ("nora/app", &["nora/app"]),
        ] {
            let page = forge.projects(find, None, &|| true).unwrap();
            let expected = in_order(kind, expected);
            assert_eq!(paths(&page.projects), expected, "{kind:?} {find}");
            assert!(page.next.is_none() && !page.incomplete);
        }
    }
}

#[test]
fn a_search_on_github_reads_a_few_pages_then_lets_the_person_go_on() {
    let server = Server::new(|asked| {
        let page = asked.value("page").unwrap();
        let entry = if page == "13" {
            Entry::new("nora/maps")
        } else {
            APP
        };
        working(Kind::GitHub, asked, &[entry; 40], 1)
    });
    let forge = server.connect(Kind::GitHub);
    let first = forge.projects("maps", None, &|| true).unwrap();
    assert_eq!(server.seen().len(), 10);
    assert_eq!(first.projects, []);
    let second = forge.projects("maps", first.next, &|| true).unwrap();
    assert_eq!(paths(&second.projects), ["nora/maps"]);

    // A refusal on the way does not lose what was found.
    let server = Server::new(|asked| match asked.value("page").as_deref() {
        Some("1") => working(Kind::GitHub, asked, &[Entry::new("nora/maps"); 9], 1),
        _ => Reply::new(429, "").with("Retry-After", "5"),
    });
    let forge = server.connect(Kind::GitHub);
    let page = forge.projects("maps", None, &|| true).unwrap();
    assert_eq!(paths(&page.projects), ["nora/maps"]);
    let wait = Duration::from_secs(5);
    assert_eq!(
        forge.projects("maps", page.next, &|| true),
        Err(Fault::TooMany { wait })
    );
}

#[test]
fn unusual_names_and_every_visibility_are_kept() {
    const ODD: [Entry; 4] = [
        Entry {
            name: "Éditeur de cartes",
            visibility: "private",
            ..Entry::new("groupe/sous-groupe/outils/éditeur")
        },
        Entry {
            visibility: "internal",
            ..Entry::new("nora petit/my app")
        },
        Entry {
            archived: true,
            ..Entry::new("nora/old.app")
        },
        Entry {
            name: "???",
            ..Entry::new("nora/a?b#c%2F")
        },
    ];
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &ODD, 50));
        let page = server.connect(kind).projects("", None, &|| true).unwrap();
        assert!(!page.incomplete);
        assert_eq!(page.projects.len(), ODD.len(), "{kind:?}");
        let [deep, spaces, old, signs] = ODD.map(|entry| {
            let path = path_of(kind, entry.path);
            let found = page.projects.iter().find(|project| project.path == path);
            found.unwrap_or_else(|| panic!("{kind:?}: {path} {page:?}"))
        });
        let name = if has_names(kind) {
            "Éditeur de cartes"
        } else {
            "éditeur"
        };
        assert_eq!(deep.name, name);
        assert_eq!(deep.visibility, Visibility::Private);
        let main = names_the_branch(kind).then_some("main");
        assert_eq!(deep.branch.as_deref(), main);
        assert_eq!(deep.updated, dated(kind).then_some(1_796_112_000));
        // Never said more open than it is.
        let members = if says_internal(kind) {
            Visibility::Internal
        } else {
            Visibility::Private
        };
        assert_eq!(spaces.visibility, members);
        assert_eq!(old.visibility, Visibility::Public);
        assert_eq!(
            (spaces.archived, old.archived),
            (false, says_archived(kind))
        );
        // The addresses are on this server, whatever the answer says.
        let at = |path: &str| {
            let (web, clone) = places(kind, &path_of(kind, path).replace(' ', "%20"));
            [web, clone].map(|place| format!("{}/{place}", server.origin))
        };
        for (project, path) in [
            (deep, "groupe/sous-groupe/outils/%C3%A9diteur"),
            (spaces, "nora%20petit/my%20app"),
            (signs, "nora/a%3Fb%23c%252F"),
        ] {
            let found = [&project.web, &project.clone];
            assert_eq!(found, at(path).each_ref(), "{kind:?}");
        }
    }
}

#[test]
fn a_refused_token_is_said() {
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &[APP], 50));
        let other = Token::new("another").unwrap();
        let forge = connect(kind, &server.address(), &other).unwrap();
        assert_eq!(faults(&*forge), [Fault::BadToken, Fault::BadToken]);
        assert_eq!(forge.rights().is_err(), says_rights(kind));
    }
}

#[test]
fn a_missing_right_is_named() {
    for kind in Kind::ALL {
        let server = Server::new(move |asked| {
            if asked.path == list(kind) {
                // The answer repeats the token: it must not go further.
                lacks_a_right(kind, &format!("Forbidden {}", secret()))
            } else {
                working(kind, asked, &[], 50)
            }
        });
        let fault = server
            .connect(kind)
            .projects("", None, &|| true)
            .unwrap_err();
        let needs = Some(match kind {
            Kind::GitHub => "Metadata",
            Kind::GitLab => "read_api",
            Kind::Gitea => "read:repository",
            Kind::Bitbucket => "read:repository:bitbucket",
            Kind::Azure => "Code: Read",
            Kind::BitbucketServer => "Repository read",
        });
        assert_eq!(fault, Fault::MissingRight { needs }, "{kind:?}");
    }
}

#[test]
fn a_refusal_that_is_not_of_the_api_does_not_blame_the_token() {
    for kind in Kind::ALL {
        for status in [401, 403] {
            // A firewall, or a page against robots, in front of the server.
            for body in ["<html>Attention Required! Access denied</html>", ""] {
                let server = Server::new(move |_| Reply::new(status, body));
                let refused = if status == 401 && blames_the_token(kind) {
                    Fault::BadToken
                } else {
                    Fault::Status(status)
                };
                assert_eq!(
                    faults(&*server.connect(kind)),
                    [refused.clone(), refused],
                    "{kind:?}"
                );
            }
        }
    }
}

#[test]
fn too_many_requests_say_when_to_try_again() {
    for kind in Kind::ALL {
        let server = Server::new(|_| Reply::new(429, "Retry later").with("Retry-After", "42"));
        let wait = Duration::from_secs(42);
        let expected = Fault::TooMany { wait };
        assert_eq!(
            faults(&*server.connect(kind)),
            [expected.clone(), expected],
            "{kind:?}"
        );
        // Nothing is tried again by itself.
        assert_eq!(server.seen().len(), 2);
    }
}

#[test]
fn another_address_never_sees_the_token() {
    for kind in Kind::ALL {
        for status in [301, 302, 303, 307, 308] {
            let other = Server::new(|_| Reply::new(200, "{}"));
            let to = other.origin.clone();
            let server = Server::new(move |asked| {
                Reply::new(status, "").with("Location", format!("{to}{}", asked.path))
            });
            let forge = server.connect(kind);
            let moved = Fault::Moved {
                to: Some(other.origin.clone()),
            };
            assert_eq!(faults(&*forge), [moved.clone(), moved], "{kind:?}");
            assert!(other.seen().is_empty(), "{kind:?} {status}");
        }
        // To another page of the same server: not followed either.
        let server = Server::new(|_| Reply::new(302, "").with("Location", "/login"));
        let moved = Fault::Moved { to: None };
        assert_eq!(faults(&*server.connect(kind)), [moved.clone(), moved]);
        assert_eq!(server.seen().len(), 2);
    }
}

#[test]
fn the_link_of_a_next_page_is_not_visited() {
    const TWO: [Entry; 2] = [Entry::new("nora/one"), Entry::new("nora/two")];
    for kind in Kind::ALL {
        let other = Server::new(|_| Reply::new(200, "[]"));
        let to = other.origin.clone();
        let server = Server::new(move |asked| {
            let reply = working(kind, asked, &TWO, 1);
            if goes_on(&reply) {
                next(kind, reply, &format!("{to}/steal?page=2"))
            } else {
                reply
            }
        });
        let projects = all(&*server.connect(kind), "");
        assert_eq!(paths(&projects), ["nora/one", "nora/two"], "{kind:?}");
        assert!(other.seen().is_empty());
    }
}

#[test]
fn a_huge_or_broken_answer_is_not_believed() {
    for kind in Kind::ALL {
        let bad = |body: Vec<u8>| {
            let server = Server::new(move |asked| {
                if asked.path == list(kind) {
                    Reply::new(200, body.clone())
                } else {
                    working(kind, asked, &[], 50)
                }
            });
            server
                .connect(kind)
                .projects("", None, &|| true)
                .unwrap_err()
        };
        let whole = list_body(kind, &[APP]).into_bytes();
        let cut = whole[..whole.len() - 3].to_vec();
        assert_eq!(bad(cut), Fault::Unreadable, "{kind:?}");
        assert_eq!(bad(b"{\"no\":\"list\"}".to_vec()), Fault::Unreadable);
        assert_eq!(bad(b"[".repeat(200_000)), Fault::Unreadable);
        assert_eq!(bad(vec![b' '; 9 * 1024 * 1024]), Fault::Unreadable);
        assert_eq!(bad(b"<html>Sign in</html>".to_vec()), Fault::NotThisServer);
        assert_eq!(bad(Vec::new()), Fault::NotThisServer);

        // Headers without end.
        let server = Server::new(|_| Reply::new(200, "{}").with("X-Long", "a".repeat(1024 * 1024)));
        assert!(server.connect(kind).who().is_err());
    }
}

#[test]
fn an_empty_project_is_not_one_whose_files_are_closed() {
    // As each version of GitLab says it; the last one is that of a person who
    // only follows its tickets.
    let said = [
        (r#""default_branch":"main","empty_repo":false"#, Files::Here),
        (r#""default_branch":"main""#, Files::Here),
        (r#""default_branch":"main","empty_repo":true"#, Files::Empty),
        (r#""default_branch":null"#, Files::Empty),
        (r#""empty_repo":true"#, Files::Empty),
        (r#""empty_repo":false"#, Files::Closed),
        (r#""archived":false"#, Files::Closed),
    ];
    for (more, files) in said {
        let server = Server::new(move |_| {
            let body = format!(r#"[{{"path_with_namespace":"nora/app",{more}}}]"#);
            Reply::new(200, body)
        });
        let page = server.connect(Kind::GitLab).projects("", None, &|| true);
        assert_eq!(page.unwrap().projects[0].files, files, "{more}");
    }
    for (empty, files) in [(true, Files::Empty), (false, Files::Here)] {
        let server = Server::new(move |asked| {
            let mut reply = working(Kind::Gitea, asked, &[APP], 50);
            if empty {
                let text = String::from_utf8(reply.body).unwrap();
                let text = text.replace(r#""empty":false"#, r#""empty":true"#);
                reply.body = text.into_bytes();
            }
            reply
        });
        let page = server.connect(Kind::Gitea).projects("", None, &|| true);
        assert_eq!(page.unwrap().projects[0].files, files);
    }
}

#[test]
fn a_project_that_cannot_be_read_does_not_hide_the_others() {
    for kind in Kind::ALL {
        let server = Server::new(move |asked| {
            let mut reply = working(kind, asked, &[Entry::new("../../admin"), APP], 50);
            if asked.path == list(kind) {
                let text = String::from_utf8(reply.body).unwrap();
                // An entry of another shape, at the head of the list.
                reply.body = text.replacen('[', "[17,{\"id\":1},", 1).into_bytes();
            }
            reply
        });
        let page = server.connect(kind).projects("", None, &|| true).unwrap();
        assert_eq!(paths(&page.projects), ["nora/app"], "{kind:?}");
        assert!(page.incomplete);
    }
}

#[test]
fn a_server_of_another_kind_or_none_is_said() {
    for kind in Kind::ALL {
        let page = Server::new(|_| Reply::new(200, "<html>Welcome</html>"));
        let missing = Server::new(|_| Reply::new(404, "<html>Not found</html>"));
        let other = Server::new(|_| Reply::new(200, r#"{"hello":"world"}"#));
        for (server, fault) in [
            (page, Fault::NotThisServer),
            (missing, nothing_there(kind)),
            (other, Fault::NotThisServer),
        ] {
            assert_eq!(server.connect(kind).who(), Err(fault), "{kind:?}");
        }
        let down = Server::new(|_| Reply::new(503, "<html>Back soon</html>"));
        assert_eq!(down.connect(kind).who(), Err(Fault::Status(503)));
    }
}

#[test]
fn a_server_that_is_not_there_is_said() {
    // A port that was free a moment ago.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let address = Address::parse(&format!("http://127.0.0.1:{port}")).unwrap();
    let token = Token::new(&secret()).unwrap();
    for kind in Kind::ALL {
        let forge = connect(kind, &address, &token).unwrap();
        let refused = Fault::Unreachable(Why::Refused);
        assert_eq!(faults(&*forge), [refused.clone(), refused]);
    }
    assert_eq!(identify(&address), Err(Fault::Unreachable(Why::Refused)));
}

#[test]
fn a_secure_link_that_fails_sends_nothing() {
    // A server that speaks in clear where HTTPS is expected.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("https://{}", listener.local_addr().unwrap());
    let hears = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut heard = [0u8; 4096];
        let count = stream.read(&mut heard).unwrap();
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
        heard[..count].to_vec()
    });
    let token = Token::new(&secret()).unwrap();
    let forge = connect(Kind::GitLab, &Address::parse(&address).unwrap(), &token).unwrap();
    assert_eq!(
        forge.who(),
        // There is no certificate to blame.
        Err(Fault::Unreachable(Why::NotSecure)),
        "the link must not be secure"
    );
    let heard = String::from_utf8_lossy(&hears.join().unwrap()).into_owned();
    assert!(!heard.contains(&secret()) && !heard.contains("GET"));
}

#[test]
fn no_fault_shows_the_token() {
    for kind in Kind::ALL {
        for status in [200, 302, 400, 401, 403, 404, 429, 500] {
            // A server that repeats the token wherever it can.
            let server = Server::new(move |asked| {
                let token = asked.header("authorization").unwrap().to_owned();
                Reply::new(status, format!(r#"{{"message":"{token}"}}"#))
                    .with("Location", format!("https://example.com/?{}", secret()))
                    .with("Retry-After", secret())
            });
            for fault in faults(&*server.connect(kind)) {
                let shown = format!("{fault:?} {fault}");
                assert!(!shown.contains(&secret()), "{kind:?} {status}: {shown}");
                assert!(!shown.contains(&sent(kind)), "{kind:?} {status}: {shown}");
            }
        }
        // One that sends to a server named after the token, cut or not.
        let token = secret();
        let cut = token.replacen('-', ".", 1);
        // The form it is sent in too, with the letters a host may have.
        let coded = sent(kind).replace(['=', '+', '/'], "-");
        let coded = coded.trim_end_matches('-').to_owned();
        for host in [token.to_uppercase(), format!("a.{cut}"), coded] {
            let server = Server::new(move |_| {
                let to = format!("https://{host}.example.com/");
                Reply::new(302, "").with("Location", to)
            });
            let moved = Fault::Moved { to: None };
            assert_eq!(faults(&*server.connect(kind)), [moved.clone(), moved]);
        }
    }
}

#[test]
fn what_a_token_may_do_is_said_when_the_server_says_it() {
    let github = |scopes: Option<&'static str>| {
        let server = Server::new(move |asked| {
            let reply = working(Kind::GitHub, asked, &[], 50);
            match scopes {
                Some(scopes) => reply.with("X-OAuth-Scopes", scopes),
                None => reply,
            }
        });
        server.connect(Kind::GitHub).rights().unwrap()
    };
    let gitlab = |status: u16, body: &'static str| {
        let server = Server::new(move |asked| {
            assert_eq!(asked.path, "/api/v4/personal_access_tokens/self");
            Reply::new(status, body)
        });
        server.connect(Kind::GitLab).rights().unwrap()
    };
    let gitea = {
        let server = Server::new(|asked| working(Kind::Gitea, asked, &[], 50));
        let rights = server.connect(Kind::Gitea).rights().unwrap();
        assert!(server.seen().is_empty());
        rights
    };
    for (rights, list, publish) in [
        (github(Some("repo, workflow")), May::Yes, May::Yes),
        (
            github(Some("public_repo")),
            May::PublicOnly,
            May::PublicOnly,
        ),
        (github(Some("read:user")), May::PublicOnly, May::No),
        (github(Some("")), May::PublicOnly, May::No),
        (github(None), May::Unsaid, May::Unsaid),
        (gitlab(200, r#"{"scopes":["api"]}"#), May::Yes, May::Yes),
        (
            gitlab(200, r#"{"scopes":["read_api","read_repository"]}"#),
            May::Yes,
            May::No,
        ),
        (
            gitlab(200, r#"{"scopes":["write_repository"]}"#),
            May::No,
            May::Yes,
        ),
        (
            gitlab(
                200,
                r#"{"scopes":[],"granular_scopes":[{"access":"user"}]}"#,
            ),
            May::Unsaid,
            May::Unsaid,
        ),
        // The same token before GitLab 19.5, that does not list its rights.
        (
            gitlab(200, r#"{"id":1,"scopes":["granular"],"granular":true}"#),
            May::Unsaid,
            May::Unsaid,
        ),
        (
            gitlab(200, r#"{"scopes":["granular"],"granular_scopes":null}"#),
            May::Unsaid,
            May::Unsaid,
        ),
        (gitlab(404, "{}"), May::Unsaid, May::Unsaid),
        (gitea, May::Unsaid, May::Unsaid),
    ] {
        assert_eq!((rights.list, rights.publish), (list, publish), "{rights:?}");
    }
    assert_eq!(github(Some("repo, workflow")).names, ["repo", "workflow"]);
}

#[test]
fn projects_hidden_by_an_organization_are_said() {
    let server = Server::new(|asked| {
        working(Kind::GitHub, asked, &[APP], 50)
            .with("X-GitHub-SSO", "partial-results; organizations=21955855")
    });
    let page = server
        .connect(Kind::GitHub)
        .projects("", None, &|| true)
        .unwrap();
    assert!(page.incomplete);
    assert_eq!(page.projects.len(), 1);
}

#[test]
fn an_unknown_server_tells_its_kind_without_a_token() {
    // What each kind answers to a stranger.
    let stranger = |kind: Kind, private: bool| {
        Server::new(move |asked| {
            assert_eq!(asked.header("authorization"), None);
            let path = asked.path.strip_prefix(api(kind)).unwrap_or_default();
            match (kind, path) {
                (Kind::GitHub, "/meta") if private => {
                    Reply::new(401, r#"{"message":"Must authenticate"}"#)
                        .with("X-GitHub-Enterprise-Version", "enterprise-server@3.23.0")
                }
                (Kind::GitHub, "/meta") => Reply::new(200, r#"{"installed_version":"3.23.0"}"#),
                (Kind::GitLab, "/version") => Reply::new(401, r#"{"message":"401 Unauthorized"}"#),
                (Kind::Gitea, "/version") if private => {
                    Reply::new(403, r#"{"message":"Forbidden"}"#)
                }
                (Kind::Gitea, "/version") => {
                    Reply::new(200, r#"{"version":"15.0.0+gitea-1.22.0"}"#)
                }
                (Kind::BitbucketServer, "/application-properties") => Reply::new(
                    200,
                    r#"{"version":"9.4.2","buildNumber":"9004002","displayName":"Our code"}"#,
                ),
                _ => Reply::new(404, "<html>Not found</html>"),
            }
        })
    };
    for kind in Kind::ALL {
        let server = stranger(kind, false);
        // One that is on its site alone is not looked for elsewhere.
        let told = tells_itself(kind).then_some(kind);
        assert_eq!(identify(&server.address()), Ok(told));
    }
    let server = stranger(Kind::GitHub, true);
    assert_eq!(identify(&server.address()), Ok(Some(Kind::GitHub)));
    // One that shows nothing to strangers stays unknown.
    let server = stranger(Kind::Gitea, true);
    assert_eq!(identify(&server.address()), Ok(None));
    // Another program, that answers everything or wants a login.
    let other = Server::new(|_| Reply::new(200, "<html>Welcome</html>"));
    assert_eq!(identify(&other.address()), Ok(None));
    let other = Server::new(|_| Reply::new(401, r#"{"id":"session_expired","message":"No"}"#));
    assert_eq!(identify(&other.address()), Ok(None));

    let to = other.origin.clone();
    let moved = Server::new(move |_| Reply::new(301, "").with("Location", format!("{to}/")));
    assert_eq!(
        identify(&moved.address()),
        Err(Fault::Moved {
            to: Some(other.origin.clone())
        })
    );
    assert!(other.seen().len() == 4, "asked only for itself");
}

#[test]
fn a_project_here_is_found_by_the_words_the_search_uses() {
    const SOME: [Entry; 4] = [
        Entry {
            name: "Éditeur",
            ..Entry::new("atelier/cartes/vyron-ui")
        },
        Entry {
            description: "Maps of the team, and more",
            ..Entry::new("nora/app")
        },
        Entry::new("nora/maps"),
        Entry::new("réseau/notes"),
    ];
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &SOME, 2));
        let forge = server.connect(kind);
        let here = all(&*forge, "");
        assert_eq!(here.len(), SOME.len());
        for find in [
            "",
            "atelier",
            "RÉSEAU",
            "ui",
            "éditeur ui",
            // The names of the groups, that only GitLab gives.
            "cartes / éditeur",
            "nora app",
            "team, more",
            "maps",
            "nothing",
        ] {
            let mine: Vec<Project> = here.iter().filter(|p| p.has(find)).cloned().collect();
            assert_eq!(mine, all(&*forge, find), "{kind:?} {find}");
        }
    }
}

#[test]
fn a_search_told_to_stop_gives_what_it_has() {
    const SOME: [Entry; 4] = [
        Entry::new("nora/maps"),
        APP,
        Entry::new("team/maps"),
        Entry::new("team/app"),
    ];
    for kind in Kind::ALL {
        let server = Server::new(move |asked| working(kind, asked, &SOME, 1));
        let forge = server.connect(kind);
        forge.who().unwrap();
        // Every project is listed: GitLab would find these by itself.
        let find = "ma";
        let asked = |server: &Server| server.seen().len() - to_know_who(kind);
        if all_at_once(kind) {
            // It has them all since the account was asked for.
            let page = forge.projects(find, None, &|| false).unwrap();
            assert_eq!(paths(&page.projects), ["nora/maps", "team/maps"]);
            assert_eq!((page.next, page.stopped, asked(&server)), (None, None, 0));
            continue;
        }
        let page = forge.projects(find, None, &|| false).unwrap();
        let first = before(kind);
        assert_eq!(asked(&server), first + 1, "{kind:?}");
        assert_eq!(paths(&page.projects), ["nora/maps"]);
        assert_eq!(page.stopped, None);
        // Told after the second page, then let go on to the end.
        let left = std::cell::Cell::new(1);
        let page = forge
            .projects(find, page.next, &|| left.replace(0) > 0)
            .unwrap();
        assert_eq!(asked(&server), first + 3, "{kind:?}");
        assert_eq!(paths(&page.projects), ["team/maps"]);
        let page = forge.projects(find, page.next, &|| true).unwrap();
        assert_eq!((page.projects.len(), page.next), (0, None));
        assert_eq!(asked(&server), first + 4);
    }
}

#[test]
fn a_search_says_why_it_stopped() {
    const SOME: [Entry; 4] = [Entry::new("nora/maps"), APP, APP, Entry::new("team/maps")];
    let wait = Duration::from_secs(90);
    for kind in Kind::ALL {
        for (status, fault) in [
            (429, Fault::TooMany { wait }),
            (401, Fault::BadToken),
            (503, Fault::Status(503)),
        ] {
            let away = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
            let is_away = away.clone();
            let server = Server::new(move |asked| {
                let third = page_asked(kind, asked, 1) == Some(3);
                if third && is_away.load(std::sync::atomic::Ordering::SeqCst) {
                    Reply::new(status, r#"{"message":"No"}"#).with("Retry-After", "90")
                } else {
                    working(kind, asked, &SOME, 1)
                }
            });
            let forge = server.connect(kind);
            let page = forge.projects("ma", None, &|| true).unwrap();
            if all_at_once(kind) {
                // There is no second page to be refused.
                assert_eq!(paths(&page.projects), ["nora/maps", "team/maps"]);
                assert_eq!((page.next, page.stopped), (None, None));
                assert_eq!(server.seen().len(), 1);
                continue;
            }
            assert_eq!(paths(&page.projects), ["nora/maps"], "{kind:?}");
            assert_eq!(page.stopped, Some(fault), "{kind:?}");
            // It goes on from the page that was refused.
            away.store(false, std::sync::atomic::Ordering::SeqCst);
            let before = server.seen().len();
            let page = forge.projects("ma", page.next, &|| true).unwrap();
            assert_eq!(page_asked(kind, &server.seen()[before], 1), Some(3));
            assert_eq!(paths(&page.projects), ["team/maps"]);
            assert_eq!((page.next, page.stopped), (None, None));
        }
    }
}

#[test]
fn a_page_of_a_project_leads_to_its_server() {
    for kind in Kind::ALL.into_iter().filter(|kind| tells_itself(*kind)) {
        for folder in ["", "/gitlab"] {
            let server = Server::new(move |asked| {
                assert_eq!(asked.header("authorization"), None);
                let api = format!("{folder}{}", api(kind));
                match (kind, asked.path.strip_prefix(&api)) {
                    (Kind::GitHub, Some("/meta")) => {
                        Reply::new(200, r#"{"installed_version":"3.23.0"}"#)
                    }
                    (Kind::GitLab, Some("/version")) => {
                        Reply::new(401, r#"{"message":"401 Unauthorized"}"#)
                    }
                    (Kind::Gitea, Some("/version")) => Reply::new(200, r#"{"version":"1.26.0"}"#),
                    (Kind::BitbucketServer, Some("/application-properties")) => Reply::new(
                        200,
                        r#"{"version":"9.4.2","buildNumber":"9004002","displayName":"Bitbucket"}"#,
                    ),
                    // The page of a project for its members alone.
                    _ if asked.path.starts_with("/gitlab/nora") => {
                        Reply::new(302, "").with("Location", "https://login.example.com/")
                    }
                    _ => Reply::new(404, "<html>Not found</html>"),
                }
            });
            let page = format!("{}{folder}/nora/app", server.origin);
            let found = locate(&Address::parse(&page).unwrap()).unwrap();
            let (address, found) = found.unwrap();
            assert_eq!(found, kind);
            assert_eq!(address.web(), format!("{}{folder}", server.origin));
        }
    }
    // Nothing tells it.
    let other = Server::new(|_| Reply::new(200, "<html>Welcome</html>"));
    let page = Address::parse(&format!("{}/nora/app", other.origin)).unwrap();
    assert_eq!(locate(&page), Ok(None));
    assert_eq!(other.seen().len(), 12);
    // Elsewhere, and nothing here.
    let to = other.origin.clone();
    let moved = Server::new(move |_| Reply::new(301, "").with("Location", format!("{to}/")));
    let page = Address::parse(&format!("{}/nora", moved.origin)).unwrap();
    let to = Some(other.origin.clone());
    assert_eq!(locate(&page), Err(Fault::Moved { to }));
    assert_eq!(other.seen().len(), 12, "asked only for itself");
}

#[test]
fn a_server_that_is_silent_is_not_asked_for_each_folder() {
    // It takes the question and hangs up.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = stream.unwrap().read(&mut [0u8; 4096]);
        }
    });
    let page = Address::parse(&format!("{origin}/a/b/c")).unwrap();
    assert!(matches!(locate(&page), Err(Fault::Unreachable(_))));
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}
