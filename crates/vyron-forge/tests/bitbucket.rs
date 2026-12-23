//! What Bitbucket has of its own: a list for each workspace.

#[allow(dead_code)]
mod fake;

use fake::{Asked, Entry, Reply, SPACES, Server, list_body, next, signed, spaces_body, working};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vyron_forge::{Address, Fault, Files, Forge, Kind, Page, Project, Visibility, identify};

const CLOUD: Kind = Kind::Bitbucket;

/// What a workspace answers for its projects.
#[derive(Clone)]
enum Space {
    Has(&'static [Entry]),
    Refuses(u16),
}

use Space::{Has, Refuses};

/// The answer of a site where the account has these workspaces, with `each`
/// projects on a page.
fn cloud(asked: &Asked, spaces: &[(&str, Space)], each: usize) -> Reply {
    if !signed(CLOUD, asked) || asked.path == "/2.0/user" {
        return working(CLOUD, asked, &[], each);
    }
    if asked.path == SPACES {
        let slugs: Vec<&str> = spaces.iter().map(|(slug, _)| *slug).collect();
        return Reply::new(200, spaces_body(&slugs));
    }
    let slug = asked.path.strip_prefix("/2.0/repositories/").unwrap();
    let (_, space) = spaces.iter().find(|(name, _)| *name == slug).unwrap();
    let entries = match space {
        Has(entries) => entries,
        Refuses(status) => {
            let error = r#"{"type":"error","error":{"message":"No"}}"#;
            return Reply::new(*status, error);
        }
    };
    let page: usize = asked.value("page").unwrap().parse().unwrap();
    let from = ((page - 1) * each).min(entries.len());
    let to = (from + each).min(entries.len());
    let reply = Reply::new(200, list_body(CLOUD, &entries[from..to]));
    if to == entries.len() {
        reply
    } else {
        next(CLOUD, reply, "https://other.example.com/steal?page=2")
    }
}

fn site(spaces: Vec<(&'static str, Space)>, each: usize) -> (Server, Box<dyn Forge>) {
    let server = Server::new(move |asked| cloud(asked, &spaces, each));
    let forge = server.connect(CLOUD);
    (server, forge)
}

fn paths(projects: &[Project]) -> Vec<&str> {
    projects.iter().map(|p| p.path.as_str()).collect()
}

fn first(forge: &dyn Forge, find: &str) -> Result<Page, Fault> {
    forge.projects(find, None, &|| true)
}

/// The workspaces whose list was asked for, in order.
fn asked(server: &Server) -> Vec<String> {
    let list = |asked: Asked| Some(asked.path.strip_prefix("/2.0/repositories/")?.to_owned());
    server.seen().into_iter().filter_map(list).collect()
}

const MAPS: &[Entry] = &[
    Entry::new("atelier/maps"),
    Entry::new("atelier/tiles"),
    Entry::new("atelier/old-maps"),
];
const MINE: &[Entry] = &[Entry::new("nora/app"), Entry::new("nora/my-maps")];

#[test]
fn the_workspaces_are_read_one_after_the_other() {
    let (server, forge) = site(
        vec![
            ("nora", Has(MINE)),
            ("closed", Refuses(403)),
            ("blank", Has(&[])),
            ("atelier", Has(MAPS)),
            ("gone", Refuses(404)),
        ],
        2,
    );
    let mut page = first(&*forge, "").unwrap();
    // The workspaces, then a page of the first one: nothing more.
    assert_eq!(server.seen().len(), 2);
    assert_eq!(paths(&page.projects), ["atelier/maps", "atelier/tiles"]);
    assert!(!page.incomplete);
    let mut whole = page.projects;
    let mut incomplete = false;
    while let Some(after) = page.next {
        page = forge.projects("", Some(after), &|| true).unwrap();
        // One that is empty, or keeps this token out, is passed over.
        assert!(!page.projects.is_empty(), "{:?}", asked(&server));
        incomplete |= page.incomplete;
        whole.extend(page.projects);
    }
    assert_eq!(
        paths(&whole),
        [
            "atelier/maps",
            "atelier/tiles",
            "atelier/old-maps",
            "nora/app",
            "nora/my-maps"
        ]
    );
    assert!(incomplete, "two are missing, and it is said");
    assert_eq!(
        asked(&server),
        ["atelier", "atelier", "blank", "closed", "gone", "nora"]
    );
    let spaces = server.seen().iter().filter(|a| a.path == SPACES).count();
    assert_eq!(spaces, 1, "asked once for the whole list");
}

const SLUGS: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];

#[test]
fn a_token_no_workspace_takes_is_told() {
    for (status, fault) in [
        (403, Fault::KeptOut),
        (404, Fault::NotFound),
        (410, Fault::Status(410)),
    ] {
        let spaces = vec![("atelier", Refuses(status)), ("nora", Refuses(status))];
        let (server, forge) = site(spaces, 50);
        for find in ["", "maps"] {
            assert_eq!(first(&*forge, find), Err(fault.clone()), "{find}");
        }
        assert_eq!(asked(&server).len(), 4);
        // One who stops before the last does not know it yet.
        let page = forge.projects("maps", None, &|| false).unwrap();
        assert!(page.incomplete && page.next.is_some());
        // More than one search reads: it is told at the end.
        let (server, forge) = site(SLUGS.map(|slug| (slug, Refuses(status))).to_vec(), 50);
        let page = first(&*forge, "").unwrap();
        assert!(page.projects.is_empty() && page.incomplete && page.next.is_some());
        assert_eq!(asked(&server).len(), 10);
        assert_eq!(forge.projects("", page.next, &|| true), Err(fault));
        assert_eq!(asked(&server), SLUGS);
    }
}

#[test]
fn a_workspace_after_many_that_refuse_is_reached() {
    for status in [403, 404, 410] {
        let mut spaces = SLUGS.map(|slug| (slug, Refuses(status))).to_vec();
        spaces.push(("nora", Has(MINE)));
        spaces.push(("other", Refuses(status)));
        for find in ["", "app"] {
            let (_server, forge) = site(spaces.clone(), 50);
            let page = first(&*forge, find).unwrap();
            assert!(page.projects.is_empty() && page.incomplete);
            let page = forge.projects(find, page.next, &|| true).unwrap();
            assert_eq!(page.projects[0].path, "nora/app");
            // What refuses after one that answered is only missing.
            if let Some(next) = page.next {
                let page = forge.projects(find, Some(next), &|| true).unwrap();
                assert!(page.projects.is_empty() && page.incomplete && page.next.is_none());
            }
        }
    }
}

#[test]
fn a_right_that_is_missing_is_told_from_a_rule_of_a_workspace() {
    let needs = Some("read:repository:bitbucket");
    let missing = Fault::MissingRight { needs };
    for (body, fault) in [
        (
            r#"{"type":"error","error":{"message":"No","detail":{"required":["repository"]}}}"#,
            missing.clone(),
        ),
        (
            r#"{"error":{"message":"Your credentials lack one or more required privilege scopes."}}"#,
            missing,
        ),
        (
            r#"{"type":"error","error":{"message":"An admin must whitelist your IP."}}"#,
            Fault::KeptOut,
        ),
        (r#"{"type":"error"}"#, Fault::KeptOut),
        (r#"{"error":"No"}"#, Fault::KeptOut),
        // Something in front of the site: nothing is known of the token.
        ("<html>Denied</html>", Fault::Status(403)),
    ] {
        let server = Server::new(move |asked| match asked.path.as_str() {
            SPACES => Reply::new(200, spaces_body(&["atelier", "nora"])),
            _ => Reply::new(403, body),
        });
        // A token without the right lacks it everywhere: one is enough.
        let asks = if fault == Fault::KeptOut { 2 } else { 1 };
        assert_eq!(first(&*server.connect(CLOUD), ""), Err(fault), "{body}");
        assert_eq!(asked(&server).len(), asks, "{body}");
    }
    // A limit is not a rule of the workspace.
    let server = Server::new(move |asked| match asked.path.as_str() {
        SPACES => Reply::new(200, spaces_body(&["nora"])),
        _ => Reply::new(403, r#"{"error":{}}"#).with("Retry-After", "30"),
    });
    let wait = Duration::from_secs(30);
    let found = first(&*server.connect(CLOUD), "");
    assert_eq!(found, Err(Fault::TooMany { wait }));
}

#[test]
fn a_refusal_that_is_of_the_whole_site_is_not_passed_over() {
    let wait = Duration::from_secs(60);
    for (status, fault) in [
        (401, Fault::BadToken),
        (429, Fault::TooMany { wait }),
        (503, Fault::Status(503)),
    ] {
        let spaces = vec![("atelier", Refuses(status)), ("nora", Has(MINE))];
        let (server, forge) = site(spaces, 50);
        assert_eq!(first(&*forge, ""), Err(fault));
        assert_eq!(asked(&server), ["atelier"]);
    }
}

#[test]
fn empty_workspaces_are_passed_over_a_few_at_a_time() {
    let mut spaces = SLUGS.map(|slug| (slug, Has(&[]))).to_vec();
    spaces.push(("nora", Has(MINE)));
    let (server, forge) = site(spaces, 50);
    let page = first(&*forge, "").unwrap();
    assert_eq!(asked(&server).len(), 10);
    assert!(page.projects.is_empty() && page.next.is_some() && !page.incomplete);
    let page = forge.projects("", page.next, &|| true).unwrap();
    assert_eq!(paths(&page.projects), ["nora/app", "nora/my-maps"]);
    assert_eq!(page.next, None);
    // One who leaves is not kept waiting.
    let page = forge.projects("", None, &|| false).unwrap();
    assert_eq!(asked(&server).len(), 14);
    assert!(page.projects.is_empty() && page.next.is_some());
}

#[test]
fn a_search_goes_through_the_workspaces_and_can_be_stopped() {
    let spaces = vec![
        ("nora", Has(MINE)),
        ("blank", Has(&[])),
        ("closed", Refuses(403)),
        ("atelier", Has(MAPS)),
    ];
    let (server, forge) = site(spaces, 2);
    let page = first(&*forge, "MAPS").unwrap();
    assert_eq!(
        paths(&page.projects),
        ["atelier/maps", "atelier/old-maps", "nora/my-maps"]
    );
    assert!(page.next.is_none() && page.incomplete);
    let before = asked(&server).len();
    // Stopped between two workspaces, then let go on.
    let left = std::cell::Cell::new(1);
    let page = forge
        .projects("maps", None, &|| left.replace(0) > 0)
        .unwrap();
    assert_eq!(asked(&server)[before..], ["atelier", "atelier"]);
    assert_eq!(paths(&page.projects), ["atelier/maps", "atelier/old-maps"]);
    let page = forge.projects("maps", page.next, &|| true).unwrap();
    assert_eq!(asked(&server)[before + 2..], ["blank", "closed", "nora"]);
    assert_eq!(paths(&page.projects), ["nora/my-maps"]);
}

#[test]
fn a_new_workspace_is_there_once_the_list_is_read_again() {
    let joined = Arc::new(AtomicBool::new(false));
    let has_joined = joined.clone();
    let server = Server::new(move |asked| {
        let mut spaces = vec![("nora", Has(MINE))];
        if has_joined.load(Ordering::SeqCst) {
            spaces.push(("atelier", Has(MAPS)));
        }
        cloud(asked, &spaces, 1)
    });
    let forge = server.connect(CLOUD);
    let page = first(&*forge, "").unwrap();
    joined.store(true, Ordering::SeqCst);
    // What follows is in the list begun, and a search too.
    let page = forge.projects("", page.next, &|| true).unwrap();
    assert_eq!(paths(&page.projects), ["nora/my-maps"]);
    assert_eq!(page.next, None);
    let page = first(&*forge, "maps").unwrap();
    assert_eq!(paths(&page.projects), ["nora/my-maps"]);
    let page = first(&*forge, "").unwrap();
    assert_eq!(paths(&page.projects), ["atelier/maps"]);
}

#[test]
fn a_401_without_a_body_is_about_the_token() {
    for body in ["", "<html>Sign in</html>", r#"{"type":"error"}"#] {
        let server = Server::new(move |_| Reply::new(401, body));
        let forge = server.connect(CLOUD);
        assert_eq!(forge.who(), Err(Fault::BadToken));
        assert_eq!(first(&*forge, ""), Err(Fault::BadToken));
    }
}

#[test]
fn the_workspaces_are_read_page_by_page_and_no_further_than_needed() {
    let most = Arc::new(Mutex::new(3));
    let pages = most.clone();
    let server = Server::new(move |asked| {
        if asked.path != SPACES {
            // Every one of them has the same.
            return Reply::new(200, list_body(CLOUD, MINE));
        }
        let page: u32 = asked.value("page").unwrap().parse().unwrap();
        // One with no name that can be in an address, then the same again.
        let body = spaces_body(&[&format!("team-{page}"), "../admin", "nora"]);
        let reply = Reply::new(200, body);
        if page < *pages.lock().unwrap() {
            next(CLOUD, reply, "https://other.example.com/steal")
        } else {
            reply
        }
    });
    let forge = server.connect(CLOUD);
    let page = first(&*forge, "none of them").unwrap();
    assert_eq!(asked(&server), ["nora", "team-1", "team-2", "team-3"]);
    assert!(page.incomplete, "one could not be read");
    // Without an end.
    *most.lock().unwrap() = u32::MAX;
    let before = server.seen().len();
    let page = first(&*forge, "").unwrap();
    assert!(page.incomplete);
    let seen = &server.seen()[before..];
    assert_eq!(seen.iter().filter(|a| a.path == SPACES).count(), 5);
    assert_eq!(asked(&server).last().unwrap(), "nora");
}

#[test]
fn an_account_without_a_workspace_has_no_project() {
    let (server, forge) = site(Vec::new(), 50);
    let page = first(&*forge, "").unwrap();
    assert!(page.projects.is_empty() && page.next.is_none() && !page.incomplete);
    assert!(asked(&server).is_empty());
}

#[test]
fn a_project_is_read_as_bitbucket_says_it() {
    let server = Server::new(|asked| {
        if asked.path == SPACES {
            return Reply::new(200, spaces_body(&["nora"]));
        }
        // New, with nothing in it; then one of a group with a name.
        let body = r#"{"values": [
            {"full_name": "nora/new", "name": "New", "description": "",
             "is_private": true, "mainbranch": null, "project": null,
             "updated_on": "2026-12-01T08:00:00.123456+00:00"},
            {"full_name": "nora/tiles", "is_private": false,
             "mainbranch": {"name": "trunk"}, "project": {"name": "Équipe Cartes"}},
            {"full_name": "nora/unsaid"}
        ], "next": null}"#;
        Reply::new(200, body)
    });
    let forge = server.connect(CLOUD);
    let page = first(&*forge, "").unwrap();
    assert!(page.next.is_none() && !page.incomplete);
    let [new, tiles, unsaid] = &page.projects[..] else {
        panic!("{page:?}");
    };
    // Only Git tells whether it is empty.
    assert_eq!((new.branch.as_deref(), new.files), (None, Files::Here));
    assert_eq!(new.updated, Some(1_796_112_000));
    assert_eq!(new.visibility, Visibility::Private);
    assert_eq!(new.description, None);
    assert_eq!(new.clone, format!("{}/nora/new.git", server.origin));
    assert_eq!(tiles.branch.as_deref(), Some("trunk"));
    assert_eq!(tiles.visibility, Visibility::Public);
    assert!(tiles.has("cartes tiles"));
    assert_eq!(unsaid.visibility, Visibility::Private);
}

#[test]
fn a_person_without_a_nickname_has_their_name() {
    let server = Server::new(|_| Reply::new(200, r#"{"display_name":"Nora Petit"}"#));
    let account = server.connect(CLOUD).who().unwrap();
    assert_eq!(account.login, "Nora Petit");
}

#[test]
fn bitbucket_is_known_by_its_name_alone() {
    let site = Address::parse("https://bitbucket.org/nora/app/src/main/").unwrap();
    assert_eq!(site.web(), "https://bitbucket.org");
    assert_eq!(identify(&site), Ok(Some(CLOUD)));
    // One that answers the same way is not taken for it.
    let server = Server::new(|asked| match asked.path.as_str() {
        "/2.0/user" => Reply::new(401, ""),
        _ => Reply::new(404, "<html>Not found</html>"),
    });
    assert_eq!(identify(&server.address()), Ok(None));
    assert!(server.seen().iter().all(|a| !a.path.starts_with("/2.0")));
}
