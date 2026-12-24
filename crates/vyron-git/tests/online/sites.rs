//! What is particular to Bitbucket and to Azure DevOps when Git speaks to
//! them: the paths, the header, and what their refusals mean.

use super::*;
use vyron_git::online::{Look, Remote};

/// The address of a project of the server, whose software is told.
fn at(server: &Server, path: &str, kind: Kind) -> (Address, Access) {
    let address = Address::parse_as(&server.url(path), Some(kind)).unwrap();
    let access = Access::token(&address, None, Secret::new(&token()).unwrap()).unwrap();
    (address, access)
}

/// Every request gets this status, with nothing more.
fn only(server: &Server, status: &'static str, more: &'static str) {
    server.also(move |_| {
        let end = "Content-Length: 0\r\nConnection: close\r\n\r\n";
        Some(format!("HTTP/1.1 {status}\r\n{more}{end}").into_bytes())
    });
}

fn listed(remote: Result<Remote, Fault>) -> Vec<String> {
    remote.unwrap().branches
}

#[test]
fn a_project_of_azure_or_of_a_company_opens_and_is_published() {
    if !can_serve() {
        return;
    }
    let azure = "nora/\u{c9}quipe web/_git/R&D (v2)";
    for (path, kind) in [
        (azure, Kind::Azure),
        ("scm/KEY/app.git", Kind::BitbucketServer),
    ] {
        let bench = Bench::new("sites", &[("a.txt", b"a\n")]);
        let there = bench.host.also_at(path);
        let on_host = |args: &[&str]| told(&bench.host.home.0, &there, args);
        let server = Server::new(&bench.host, "git", &token());
        if kind == Kind::BitbucketServer {
            server.wants_alone(&token());
        }
        let (address, access) = at(&server, path, kind);
        assert_eq!(listed(branches(&address, &access, &mut on)), ["main"]);
        let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
        ready(&copy);
        std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
        let sent = done(publish(&mut copy, "B", new("fix/\u{e9}"), &access));
        assert_eq!(on_host(&["show", "fix/\u{e9}:a.txt"]), "b");
        // The page that proposes it is one of this host.
        let page = sent.propose.unwrap();
        let mark = match kind {
            Kind::Azure => {
                "/nora/%C3%89quipe%20web/_git/R%26D%20%28v2%29/pullrequestcreate?sourceRef=fix%2F%C3%A9&"
            }
            _ => {
                "/projects/KEY/repos/app/pull-requests?create&sourceBranch=refs%2Fheads%2Ffix%2F%C3%A9&"
            }
        };
        assert!(page.contains(mark), "{page}");
        // On the branch it is on now, too.
        std::fs::write(copy.folder().join("a.txt"), "c\n").unwrap();
        done(publish(&mut copy, "C", Target::Current, &access));
        assert_eq!(on_host(&["show", "fix/\u{e9}:a.txt"]), "c");
        assert_eq!(copy.look(None, &access, &mut on), Ok(Look::Nothing));
        no_token_in(&bench.place.0);
        // Found again when VYRON opens again.
        let dir = copy.dir().to_path_buf();
        drop(copy);
        assert_eq!(Copy::resume(&dir).unwrap().address(), &address);
        // Without a token, or with the other way to send it, the host says no.
        let wrong = Access::token(&address, Some("nora"), Secret::new(&token()).unwrap());
        let known = branches(&address, &wrong.unwrap(), &mut on);
        assert_eq!(known.err(), Some(Fault::SignIn));
    }
}

#[test]
fn a_refusal_means_what_its_host_means() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("refusals", &[("a.txt", b"a\n")]);
    let user = "x-bitbucket-api-token-auth";
    let server = Server::new(&bench.host, user, &token());
    bench.host.also_at("nora/app.git");
    let (address, access) = at(&server, "nora/app", Kind::Bitbucket);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    for (status, more, why) in [
        ("410 Gone", "", Fault::SignIn),
        ("429 Too Many Requests", "Retry-After: 30\r\n", Fault::Busy),
        ("503 Service Unavailable", "", Fault::Busy),
    ] {
        only(&server, status, more);
        let known = branches(&address, &access, &mut on);
        assert_eq!(known.err(), Some(why.clone()), "{status}");
        let look = copy.look(None, &access, &mut on);
        assert_eq!(look.err(), Some(why.clone()), "{status}");
        for target in [new("fix"), Target::Current] {
            let sent = publish(&mut copy, "B", target, &access);
            assert_eq!(sent, Sent::NotSent(why.clone()), "{status}");
            assert!(!copy.is_pending());
        }
    }
    server.also(|_| None);
    done(publish(&mut copy, "B", new("fix"), &access));
}

#[test]
fn a_publication_asked_about_when_the_host_is_busy_stays_to_be_known() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("busy", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    // It arrives, and its answer is lost.
    server.set(Mood::Leaves);
    let sent = publish(&mut copy, "B", new("fix"), &access);
    assert!(matches!(sent, Sent::Unsure(_)), "{sent:?}");
    server.set(Mood::Good);
    only(&server, "429 Too Many Requests", "");
    let sent = copy.settle(&access, &mut on);
    assert_eq!(sent, Some(Sent::Unsure(Some(Fault::Busy))));
    assert!(copy.is_pending());
    server.also(|_| None);
    done(copy.settle(&access, &mut on).unwrap());
    assert_eq!(bench.host.says(&["show", "fix:a.txt"]), "b");
}

#[test]
fn a_branch_kept_by_the_rules_of_azure_is_told_as_protected() {
    let bench = Bench::new("azure-rules", &[("a.txt", b"a\n")]);
    let hook = bench.host.bare().join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    // As a host does it: its words, then the refusal.
    let refuses = |words: &str| {
        let text = format!("#!/bin/sh\necho \"{words}\" >&2\nexit 1\n");
        std::fs::write(&hook, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    };
    let mut copy = bench.open("main");
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    for words in [
        "Branch refs/heads/main can only be modified through pull requests.",
        "TF401027: You need the Git 'GenericContribute' permission to perform this action.",
    ] {
        refuses(words);
        let sent = publish(&mut copy, "B", Target::Current, &Access::Own);
        assert!(
            matches!(&sent, Sent::Protected(told) if told.contains(words)),
            "{sent:?}"
        );
        assert!(!copy.is_pending());
    }
    // Nobody published meanwhile, whatever the host says of it.
    refuses("TF401028: The reference has already been updated by another client.");
    let sent = publish(&mut copy, "B", Target::Current, &Access::Own);
    assert!(
        matches!(&sent, Sent::NotSent(Fault::Refused(told)) if told.contains("TF401028")),
        "{sent:?}"
    );
    std::fs::remove_file(&hook).unwrap();
    done(publish(&mut copy, "B", Target::Current, &Access::Own));
    assert_eq!(bench.host.says(&["show", "main:a.txt"]), "b");
}
