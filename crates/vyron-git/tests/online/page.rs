//! A server, or the network before it, that answers with a web page where
//! Git asks for a project: it is told as such, and never as an empty project
//! or a branch that is gone.

use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use vyron_git::online::Look;

/// The pages Git takes for an empty project, then those it complains about.
const PAGES: [(&str, &str); 5] = [
    ("200 OK", "<html><body>Sign in</body></html>"),
    (
        "203 Non-Authoritative Information",
        "<html>Sign in</html>\n",
    ),
    ("200 OK", ""),
    ("200 OK", "<html>\n<body>\nSign in\n</body>\n</html>\n"),
    (
        "203 Non-Authoritative Information",
        "<!DOCTYPE html>\n<html>\n\t<body>Sign in</body>\n</html>\n",
    ),
];

/// A whole answer.
fn page((status, text): (&str, &str)) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{text}",
        text.len()
    )
    .into_bytes()
}

/// Whether it is the first request of a reading, by its head.
fn begins(head: &str) -> bool {
    head.starts_with("GET ") && head.contains("info/refs?service=git-upload-pack")
}

/// Every request gets this page.
fn only(server: &Server, which: (&'static str, &'static str)) {
    server.also(move |_| Some(page(which)));
}

/// The reading number `n` from now, counted from 1, gets a page, and the
/// ones after it too with `on`.
fn at(server: &Server, n: usize, on: bool) {
    let count = AtomicUsize::new(0);
    server.also(move |head| {
        let now = count.fetch_add(usize::from(begins(head)), Ordering::SeqCst) + 1;
        let paged = begins(head) && (now == n || on && now > n);
        paged.then(|| page(PAGES[0]))
    });
}

#[test]
fn a_page_is_not_an_empty_project() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("web-page", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let elsewhere = Folder::new("web-page-place");
    let there = files_of(&elsewhere.0);
    for which in PAGES {
        only(&server, which);
        let known = branches(&address, &access, &mut on);
        assert_eq!(known.err(), Some(Fault::Page), "{which:?}");
        let opened = Copy::open(&elsewhere.0, &address, "main", &access, &mut on);
        assert_eq!(opened.err(), Some(Fault::Page), "{which:?}");
        assert_eq!(files_of(&elsewhere.0), there);
        let look = copy.look(None, &access, &mut on);
        assert_eq!(look.err(), Some(Fault::Page), "{which:?}");
        // Nothing left: it is not a publication to be settled.
        for target in [new("paged"), Target::Current] {
            let sent = publish(&mut copy, "B", target, &access);
            assert_eq!(sent, Sent::NotSent(Fault::Page), "{which:?}");
            assert!(!copy.is_pending());
        }
        assert_eq!(names(&copy.changed().unwrap()), [Path::new("a.txt")]);
    }
    let sent = server.seen();
    assert!(
        !sent
            .iter()
            .any(|s| s.line.starts_with("POST /app.git/git-receive"))
    );
    // Once signed in on that page, all is as before.
    server.also(|_| None);
    done(publish(&mut copy, "B", new("paged"), &access));
    assert_eq!(bench.host.says(&["show", "paged:a.txt"]), "b");
}

#[test]
fn a_page_behind_a_server_that_refuses_other_requests_is_told_too() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("get-page", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    for status in [
        "400 Bad Request",
        "401 Unauthorized",
        "403 Forbidden",
        "404 Not Found",
        "405 Method Not Allowed",
        "501 Not Implemented",
    ] {
        server.also(move |head| {
            let is_get = head.starts_with("GET ");
            Some(page(if is_get { PAGES[0] } else { (status, "No\n") }))
        });
        let sent = publish(&mut copy, "B", new("paged"), &access);
        assert_eq!(sent, Sent::NotSent(Fault::Page), "{status}");
        assert!(!copy.is_pending(), "{status}");
    }
    server.also(|_| None);
    done(publish(&mut copy, "B", new("paged"), &access));
    assert_eq!(bench.host.says(&["show", "paged:a.txt"]), "b");
}

#[test]
fn a_page_that_passes_is_asked_past() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("one-page", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    at(&server, 1, false);
    let known = branches(&address, &access, &mut on).unwrap();
    assert_eq!(known.branches, ["main"]);
    // What the second answer says counts, and not the page.
    let count = AtomicUsize::new(0);
    server.also(move |head| {
        if count.fetch_add(usize::from(begins(head)), Ordering::SeqCst) == 0 {
            return Some(page(PAGES[0]));
        }
        Some(page(("403 Forbidden", "No\n")))
    });
    let known = branches(&address, &access, &mut on);
    assert_eq!(known.err(), Some(Fault::Forbidden));
}

#[test]
fn a_page_after_the_list_does_not_make_a_branch_gone() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("late-page", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    let elsewhere = Folder::new("late-page-place");
    // It stays, or is there for the files alone.
    for stays in [true, false] {
        at(&server, 2, stays);
        let look = copy.look(None, &access, &mut on);
        assert_eq!(look.err(), Some(Fault::Page), "{stays}");
        at(&server, 2, stays);
        let opened = Copy::open(&elsewhere.0, &address, "main", &access, &mut on);
        assert_eq!(opened.err(), Some(Fault::Page), "{stays}");
        assert!(Copy::list(&elsewhere.0).is_empty());
    }
    server.also(|_| None);
    let look = copy.look(None, &access, &mut on).unwrap();
    assert!(matches!(look, Look::New(_)), "{look:?}");
}

#[test]
fn a_branch_deleted_after_the_list_is_gone() {
    if !can_serve() {
        return;
    }
    for alone in [false, true] {
        let bench = Bench::new("late-gone", &[("a.txt", b"a\n")]);
        let host = &bench.host;
        host.git(&["switch", "-q", "-c", "fix"]);
        host.send("fix");
        let (server, address, access) = served(host);
        let mut copy = Copy::open(&bench.place.0, &address, "fix", &access, &mut on).unwrap();
        ready(&copy);
        host.write("a.txt", Some(b"theirs\n"));
        host.commit("Theirs");
        host.send("fix");
        // The last branch leaves an empty project.
        let mut gone = vec!["refs/heads/fix"];
        if alone {
            gone.push("refs/heads/main");
        }
        let (home, bare) = (host.home.0.clone(), host.bare());
        let count = AtomicUsize::new(0);
        server.also(move |head| {
            if count.fetch_add(usize::from(begins(head)), Ordering::SeqCst) == 1 {
                for name in &gone {
                    told(&home, &bare, &["update-ref", "-d", name]);
                }
            }
            None
        });
        let look = copy.look(None, &access, &mut on);
        assert_eq!(look, Ok(Look::Gone), "{alone}");
    }
}

#[test]
fn a_publication_asked_about_through_a_page_stays_to_be_known() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("paged-answer", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    for (n, target) in [new("arrived"), Target::Current].into_iter().enumerate() {
        let text = format!("b{n}\n");
        std::fs::write(copy.folder().join("a.txt"), &text).unwrap();
        // It arrives, its answer is lost, and a page stands there since.
        let paged = Arc::new(AtomicBool::new(false));
        let with = paged.clone();
        server.set(Mood::CutsAfter);
        server.also(move |head| {
            if with.load(Ordering::SeqCst) {
                return Some(page(PAGES[0]));
            }
            let sends = head.starts_with("POST ") && head.contains("/git-receive-pack ");
            with.store(sends, Ordering::SeqCst);
            None
        });
        let sent = publish(&mut copy, "B", target, &access);
        assert_eq!(sent, Sent::Unsure(Some(Fault::Page)));
        assert_eq!(bench.host.says(&["show", "arrived:a.txt"]), text.trim());
        assert!(copy.is_pending());
        for which in PAGES {
            only(&server, which);
            let sent = copy.settle(&access, &mut on);
            assert_eq!(sent, Some(Sent::Unsure(Some(Fault::Page))), "{which:?}");
            assert!(copy.is_pending());
        }
        // Also for a VYRON opened again.
        let dir = copy.dir().to_path_buf();
        drop(copy);
        copy = Copy::resume(&dir).unwrap();
        assert!(copy.is_pending());
        server.set(Mood::Good);
        server.also(|_| None);
        done(copy.settle(&access, &mut on).unwrap());
        assert!(!copy.is_pending());
        assert_eq!(copy.changed().unwrap(), []);
    }
}

#[test]
fn a_project_without_a_commit_is_still_empty() {
    let host = Host::new("truly-empty", &[]);
    host.says(&["update-ref", "-d", "refs/heads/main"]);
    let folder = Address::for_tests(&host.bare());
    let known = branches(&folder, &Access::Own, &mut on);
    assert_eq!(known.err(), Some(Fault::Empty));
    if !can_serve() {
        return;
    }
    let (server, address, access) = served(&host);
    for mood in [Mood::Good, Mood::Old] {
        server.set(mood.clone());
        let known = branches(&address, &access, &mut on);
        assert_eq!(known.err(), Some(Fault::Empty), "{mood:?}");
    }
    // With a branch, the old way shows it too.
    host.send("main");
    let known = branches(&address, &access, &mut on).unwrap();
    assert_eq!(known.branches, ["main"]);
}
