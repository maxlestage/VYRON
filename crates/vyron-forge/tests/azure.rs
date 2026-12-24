//! What Azure DevOps has of its own: one list, for a whole organization, and
//! refusals that do not say their name.

#[allow(dead_code)]
mod fake;

use fake::{Asked, Entry, Reply, Server, account_body, list, list_body, secret, signed, working};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vyron_forge::{
    Address, Fault, Files, Forge, Kind, Page, Project, Token, Visibility, connect, identify, locate,
};

const AZURE: Kind = Kind::Azure;
const PERSON: &str = "/_apis/connectionData";

const SOME: &[Entry] = &[
    Entry::new("Web/site"),
    Entry::new("Équipe web/mon app"),
    Entry::new("maps/Tiles"),
    Entry::new("Maps/engine"),
    Entry::new("R&D (v2)/été 100%"),
];

fn paths(projects: &[Project]) -> Vec<&str> {
    projects.iter().map(|p| p.path.as_str()).collect()
}

fn first(forge: &dyn Forge, find: &str) -> Result<Page, Fault> {
    forge.projects(find, None, &|| true)
}

/// How many times the list was asked for.
fn lists(server: &Server) -> usize {
    let seen = server.seen();
    seen.iter().filter(|a| a.path == list(AZURE)).count()
}

/// The body of a list of these repositories, each in JSON.
fn body(repositories: &str) -> String {
    format!(r#"{{"count": 1, "value": [{repositories}]}}"#)
}

#[test]
fn the_list_is_in_the_order_of_the_alphabet_and_in_its_place() {
    // Under a collection, whose name has a space.
    let collection = "/tfs/Nora%20Petit";
    let server = Server::new(move |asked| {
        let path = asked.path.strip_prefix(collection).unwrap();
        let mut asked = asked.clone();
        asked.path = path.to_owned();
        working(AZURE, &asked, SOME, 50)
    });
    let address = Address::parse(&format!("{}{collection}", server.origin)).unwrap();
    let forge = connect(AZURE, &address, &Token::new(&secret()).unwrap()).unwrap();
    assert_eq!(forge.who().unwrap().login, "Nora Petit");
    let page = first(&*forge, "").unwrap();
    assert!(page.next.is_none() && !page.incomplete);
    assert_eq!(
        paths(&page.projects),
        [
            "Équipe web/mon app",
            "Maps/engine",
            "maps/Tiles",
            "R&D (v2)/été 100%",
            "Web/site",
        ]
    );
    let at = |path: &str| format!("{}{collection}/{path}", server.origin);
    let team = &page.projects[0];
    assert_eq!(team.web, at("%C3%89quipe%20web/_git/mon%20app"));
    // What Git takes is the page itself: `.git` would be of its name.
    assert_eq!(team.clone, team.web);
    assert_eq!(team.name, "mon app");
    assert_eq!(team.updated, None);
    let signs = &page.projects[3];
    assert_eq!(
        signs.clone,
        at("R%26D%20%28v2%29/_git/%C3%A9t%C3%A9%20100%25")
    );
    for asked in server.seen() {
        let suppress = asked.header("x-tfs-fedauthredirect");
        assert_eq!(suppress, Some("Suppress"), "{}", asked.path);
    }
    let version = |at: usize| server.seen()[at].value("api-version");
    assert_eq!(version(0).as_deref(), Some("5.0"));
    assert_eq!(version(1).as_deref(), Some("5.0-preview.1"));
}

#[test]
fn a_token_refused_in_a_way_of_its_own_is_said() {
    let page = "<html>Azure DevOps Services | Sign In</html>";
    for (status, body, to) in [
        (203, page, None),
        (401, page, None),
        (401, "", None),
        (401, r#"{"message":"TF400813: not authorized"}"#, None),
        (
            302,
            "",
            Some("https://login.example.com/_signin?realm=nora"),
        ),
        (302, "", Some("/tfs/_SignIn")),
    ] {
        let server = Server::new(move |_| {
            let reply = Reply::new(status, body);
            match to {
                Some(to) => reply.with("Location", to),
                None => reply,
            }
        });
        let forge = server.connect(AZURE);
        assert_eq!(forge.who(), Err(Fault::BadToken), "{status} {to:?}");
        assert_eq!(first(&*forge, ""), Err(Fault::BadToken));
        assert_eq!(server.seen().len(), 2, "no other question");
    }
    // A server of one's own that moved: the token has nothing to do with it.
    for (location, to) in [
        (
            "https://azure.example.com/tfs?next=/_signin",
            Some("https://azure.example.com".to_owned()),
        ),
        ("/other", None),
    ] {
        let server = Server::new(move |_| Reply::new(302, "").with("Location", location));
        let moved = Err(Fault::Moved { to });
        assert_eq!(server.connect(AZURE).who(), moved, "{location}");
    }
}

#[test]
fn a_wait_said_with_a_good_answer_is_not_a_refusal() {
    let server = Server::new(|asked| {
        working(AZURE, asked, SOME, 50)
            .with("Retry-After", "30")
            .with("X-RateLimit-Remaining", "0")
    });
    let forge = server.connect(AZURE);
    assert_eq!(forge.who().unwrap().login, "Nora Petit");
    assert_eq!(first(&*forge, "").unwrap().projects.len(), SOME.len());
    let wait = Duration::from_secs(30);
    let server = Server::new(|_| Reply::new(429, "").with("Retry-After", "30"));
    assert_eq!(server.connect(AZURE).who(), Err(Fault::TooMany { wait }));
}

#[test]
fn an_account_without_a_name_has_that_of_the_site() {
    for (status, body) in [
        (404, ""),
        (401, "<html>Sign in</html>"),
        (429, ""),
        (200, "<html>Welcome</html>"),
        (200, "{}"),
        (200, r#"{"authenticatedUser":{"id":"7"}}"#),
        (200, r#"{"authenticatedUser":{"providerDisplayName":" "}}"#),
    ] {
        let server = Server::new(move |asked| match asked.path.as_str() {
            PERSON => Reply::new(status, body),
            _ => working(AZURE, asked, SOME, 50),
        });
        let forge = server.connect(AZURE);
        // The list has proved the token: this page is no reason to refuse it.
        let account = forge.who().unwrap();
        assert_eq!(account.login, "Azure DevOps", "{status} {body}");
        assert_eq!(first(&*forge, "").unwrap().projects.len(), SOME.len());
    }
    // It is asked for once the token is proved, and never before.
    let server = Server::new(|asked| match asked.path.as_str() {
        PERSON => Reply::new(200, account_body(AZURE)),
        _ => Reply::new(401, ""),
    });
    assert_eq!(server.connect(AZURE).who(), Err(Fault::BadToken));
    assert!(server.seen().iter().all(|asked| asked.path != PERSON));
}

#[test]
fn a_project_is_read_as_azure_says_it() {
    let server = Server::new(|asked| {
        assert!(signed(AZURE, asked));
        // New, with no branch; closed by an administrator; being repaired;
        // of a project that says nothing.
        Reply::new(
            200,
            body(
                r#"
            {"name": "a", "project": {"name": "P", "description": " Maps\nof Lyon ",
             "visibility": "public"}, "isDisabled": false},
            {"name": "b", "project": {"name": "P", "visibility": "private"},
             "defaultBranch": "refs/heads/team/trunk", "isDisabled": true},
            {"name": "c", "project": {"name": "P", "visibility": "organization"},
             "defaultBranch": "main", "isInMaintenance": true},
            {"name": "d", "project": {"name": "P"}},
            {"name": "x/y", "project": {"name": "P"}},
            {"name": "e", "project": {"name": "../.."}},
            {"name": "f"}"#,
            ),
        )
    });
    let page = first(&*server.connect(AZURE), "").unwrap();
    // The last three cannot be a place on the server: it is said.
    assert!(page.incomplete);
    let [new, disabled, repaired, silent] = &page.projects[..] else {
        panic!("{page:?}");
    };
    // Only Git tells whether it is empty.
    assert_eq!((new.branch.as_deref(), new.files), (None, Files::Here));
    assert_eq!(new.visibility, Visibility::Public);
    // The words are those of its project, that has the description.
    assert_eq!(new.description.as_deref(), Some("Maps of Lyon"));
    assert!(new.has("lyon p/a"));
    assert_eq!(disabled.branch.as_deref(), Some("team/trunk"));
    // Closed to everyone: no right is missing.
    assert_eq!(
        (disabled.files, disabled.visibility, disabled.archived),
        (Files::Disabled, Visibility::Private, false)
    );
    assert_eq!(
        (repaired.files, repaired.visibility),
        (Files::Disabled, Visibility::Private)
    );
    assert_eq!(repaired.branch.as_deref(), Some("main"));
    assert_eq!(silent.visibility, Visibility::Private);
}

/// A server that has these collections, and answers under each of their
/// projects too, with its repositories alone.
fn with_projects(collections: &'static [(&'static str, &'static [Entry])]) -> Server {
    Server::new(move |asked| {
        let place = asked.path.split("/_apis").next().unwrap().to_owned();
        let mut there = asked.clone();
        there.path = asked.path[place.len()..].to_owned();
        for (at, entries) in collections {
            if place.eq_ignore_ascii_case(at) {
                return working(AZURE, &there, entries, 50);
            }
            let project = place.strip_prefix(&format!("{at}/"));
            if let Some(project) = project.filter(|name| !name.contains('/')) {
                let name = project.replace("%20", " ").to_lowercase();
                let of = |e: &&Entry| e.path.to_lowercase().starts_with(&format!("{name}/"));
                let its: Vec<Entry> = entries.iter().filter(of).copied().collect();
                return working(AZURE, &there, &its, 50);
            }
        }
        Reply::new(404, "<html>Not found</html>")
    })
}

/// The account at this place of a server.
fn at(server: &Server, place: &str) -> Box<dyn Forge> {
    let address = Address::parse(&format!("{}{place}", server.origin)).unwrap();
    connect(
        AZURE,
        &address.collection(),
        &Token::new(&secret()).unwrap(),
    )
    .unwrap()
}

const OF_NORA: &[Entry] = &[
    Entry::new("Web/app"),
    Entry::new("Web/site"),
    Entry::new("Maps of Lyon/tiles"),
];

#[test]
fn the_page_of_a_project_is_not_taken_for_a_collection() {
    let server = with_projects(&[("/tfs/Nora", OF_NORA), ("/Alone", OF_NORA)]);
    for (typed, whole) in [
        ("/tfs/Nora/Web", "/tfs/Nora"),
        ("/tfs/Nora/WEB", "/tfs/Nora"),
        ("/tfs/Nora/maps%20of%20lyon", "/tfs/Nora"),
        // One without a repository yet: the list has nothing to say.
        ("/tfs/Nora/New", "/tfs/Nora"),
        ("/Alone/Web", "/Alone"),
    ] {
        let forge = at(&server, typed);
        assert_eq!(forge.whole(), None, "not asked yet");
        forge.who().unwrap();
        let found = forge.whole().expect(typed);
        assert_eq!(found.web(), format!("{}{whole}", server.origin), "{typed}");
        let small = format!("{}{}", server.origin, whole.to_lowercase());
        assert_eq!(found.account(), small);
        // There, the projects have their true place, and they are all here.
        let forge = at(&server, whole);
        forge.who().unwrap();
        assert_eq!(forge.whole(), None, "{whole}");
        let projects = first(&*forge, "").unwrap().projects;
        assert_eq!(projects.len(), OF_NORA.len());
        assert!(
            projects[1]
                .clone
                .ends_with(&format!("{whole}/Web/_git/app"))
        );
    }
    // A collection with several projects is one: nothing else is asked.
    let before = server.seen().len();
    at(&server, "/tfs/Nora").who().unwrap();
    assert_eq!(server.seen().len(), before + 2);
}

#[test]
fn a_collection_named_like_its_only_project_stays_one() {
    const WEB: &[Entry] = &[Entry::new("Web/app")];
    let server = with_projects(&[("/tfs/Web", WEB), ("/tfs/Empty", &[]), ("/Web", WEB)]);
    for place in ["/tfs/Web", "/tfs/Empty", "/Web"] {
        let forge = at(&server, place);
        assert_eq!(forge.who().unwrap().login, "Nora Petit", "{place}");
        assert_eq!(forge.whole(), None, "{place}");
    }
    // The project of this collection leads to it, and no higher.
    let forge = at(&server, "/tfs/Web/Web");
    forge.who().unwrap();
    let whole = forge.whole().unwrap();
    assert_eq!(whole.web(), format!("{}/tfs/Web", server.origin));
    // What is above refuses in its own way, or does not say.
    for (status, body, fault) in [
        (401, "", None),
        (403, "{}", None),
        (200, "<html>Collections</html>", None),
        (
            200,
            r#"{"value": [{"name": "x", "project": {"name": "Other"}}]}"#,
            None,
        ),
        (503, "", Some(Fault::Status(503))),
    ] {
        let server = Server::new(move |asked| match asked.path.strip_prefix("/tfs/Web") {
            Some(path) => {
                let mut asked = asked.clone();
                asked.path = path.to_owned();
                working(AZURE, &asked, WEB, 50)
            }
            None => Reply::new(status, body),
        });
        let forge = at(&server, "/tfs/Web");
        assert_eq!(forge.who().err(), fault, "{status} {body}");
        assert_eq!(forge.whole(), None, "{status} {body}");
    }
}

/// Three thousand repositories, each as long as those of the documentation.
fn three_thousand() -> String {
    let entry = |i: usize| {
        let name = format!("repo-{i:04}");
        let project = format!("project {:02}", i % 40);
        let at = format!("https://other.example.com/nora/{project}/_git/{name}");
        serde_json::json!({
            "id": format!("{i:032}"), "name": name, "url": at,
            "project": {
                "id": format!("{i:032}"), "name": project, "url": at,
                "description": "Maps of the team, and more", "state": "wellFormed",
                "revision": 293012730, "visibility": "private",
                "lastUpdateTime": "2026-12-01T08:00:00.123Z",
            },
            "defaultBranch": "refs/heads/main", "size": 728, "remoteUrl": at,
            "sshUrl": at, "webUrl": at, "isDisabled": false, "isInMaintenance": false,
        })
    };
    let entries: Vec<_> = (0..3000).map(entry).collect();
    serde_json::json!({"count": entries.len(), "value": entries}).to_string()
}

#[test]
fn a_very_long_list_is_asked_for_once() {
    let whole = three_thousand();
    let size = whole.len();
    let server = Server::new(move |asked| match asked.path.as_str() {
        PERSON => Reply::new(200, account_body(AZURE)),
        _ => Reply::new(200, whole.clone()),
    });
    let forge = server.connect(AZURE);
    let start = Instant::now();
    forge.who().unwrap();
    let page = first(&*forge, "").unwrap();
    let shown = start.elapsed();
    // The account, and its first page.
    assert_eq!(server.seen().len(), 2);
    assert_eq!(page.projects.len(), 50);
    assert_eq!(page.projects[0].path, "project 00/repo-0000");
    assert_eq!(page.projects[1].path, "project 00/repo-0040");
    let mut whole = page.projects;
    let mut after = page.next;
    while let Some(at) = after {
        let page = forge.projects("", Some(at), &|| true).unwrap();
        assert!(!page.projects.is_empty() && !page.incomplete);
        whole.extend(page.projects);
        after = page.next;
    }
    assert_eq!(whole.len(), 3000);
    let mut each = paths(&whole);
    each.dedup();
    assert_eq!(each.len(), 3000, "none twice, in order");
    // As a person types, letter after letter.
    let start = Instant::now();
    for find in ["r", "re", "repo", "repo-2", "repo-299"] {
        let page = first(&*forge, find).unwrap();
        assert!(page.projects.iter().all(|project| project.has(find)));
    }
    let typed = start.elapsed();
    let found = first(&*forge, "39 repo-2999").unwrap();
    assert_eq!(paths(&found.projects), ["project 39/repo-2999"]);
    assert_eq!((lists(&server), server.seen().len()), (1, 2));
    println!("3000 repositories ({size} bytes): shown in {shown:?}, five searches in {typed:?}");
}

#[test]
fn the_list_is_read_again_when_the_person_wants_it_as_it_is_now() {
    let count = Arc::new(AtomicUsize::new(2));
    let is_away = Arc::new(AtomicBool::new(false));
    let (counted, away) = (count.clone(), is_away.clone());
    let server = Server::new(move |asked| {
        if away.load(Ordering::SeqCst) {
            return Reply::new(503, "");
        }
        let some = &SOME[..counted.load(Ordering::SeqCst)];
        working(AZURE, asked, some, 50)
    });
    let forge = server.connect(AZURE);
    // A search first, before anything else is known.
    let page = first(&*forge, "site").unwrap();
    assert_eq!(paths(&page.projects), ["Web/site"]);
    assert_eq!(lists(&server), 1);
    // The account, then its first page: one question for both.
    forge.who().unwrap();
    assert_eq!(first(&*forge, "").unwrap().projects.len(), 2);
    assert_eq!(lists(&server), 2);
    // Read again: what was read for the account served already.
    count.store(5, Ordering::SeqCst);
    assert_eq!(first(&*forge, "maps").unwrap().projects, []);
    assert_eq!(first(&*forge, "").unwrap().projects.len(), 5);
    assert_eq!(first(&*forge, "maps").unwrap().projects.len(), 2);
    assert_eq!(lists(&server), 3);
    // Refused, it is said; and the searches still have the list.
    is_away.store(true, Ordering::SeqCst);
    assert_eq!(first(&*forge, ""), Err(Fault::Status(503)));
    assert_eq!(first(&*forge, "maps").unwrap().projects.len(), 2);
}

#[test]
fn a_list_grown_shorter_just_ends() {
    let asks = AtomicUsize::new(0);
    let whole = three_thousand();
    let server = Server::new(move |_| match asks.fetch_add(1, Ordering::SeqCst) {
        0 => Reply::new(200, whole.clone()),
        _ => Reply::new(200, list_body(AZURE, SOME)),
    });
    let forge = server.connect(AZURE);
    let page = first(&*forge, "").unwrap();
    first(&*forge, "").unwrap();
    let page = forge.projects("", page.next, &|| true).unwrap();
    assert_eq!((page.projects.len(), page.next), (0, None));
}

#[test]
fn a_server_of_one_s_own_is_chosen_by_the_person() {
    let site = Address::parse("https://nora.visualstudio.com/Web/_git/app").unwrap();
    assert_eq!(site.web(), "https://dev.azure.com/nora");
    assert_eq!(identify(&site), Ok(Some(AZURE)));
    assert_eq!(locate(&site), Ok(Some((site, AZURE))));
    let server = Server::new(|_| Reply::new(401, "").with("WWW-Authenticate", "Basic"));
    assert_eq!(identify(&server.address()), Ok(None));
    let asked = |asked: Asked| !asked.path.starts_with("/_apis");
    assert!(server.seen().into_iter().all(asked));
}
