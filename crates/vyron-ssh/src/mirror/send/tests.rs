use super::super::tests::{bring, go, hidden, shop};
use super::*;
use crate::wire::tests::{Tree, wire_of};
use std::sync::{Arc, Mutex};

const CART: &str = "src/cart.py";
const THERE: &str = "/srv/shop/src/cart.py";

type Far = Arc<Mutex<Tree>>;

/// A shop whose cart is here, and was changed.
fn changed(name: &str) -> (Far, Wire, PathBuf, Mirror) {
    let (tree, mut wire, shelf, mirror) = shop(name);
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    bring(&mirror, &mut wire, &list, &[CART, "README.md"]);
    write(&mirror, CART, "TOTAL = 1\n");
    (tree, wire, shelf, mirror)
}

/// What the person saves.
fn write(mirror: &Mirror, file: &str, text: &str) {
    let path = mirror.path(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    assert_eq!(mirror.changed(&[path]).unwrap(), 1);
}

fn there(tree: &Far, path: &str) -> String {
    tree.lock().unwrap().text(path).unwrap_or_default()
}

/// Sends what waits, and gives what became of the only file.
fn send(mirror: &Mirror, wire: &mut Wire, agreed: &Agreed) -> Went {
    let mut sent = mirror.send(wire, |_| Some(agreed.clone()), &go());
    assert!(sent.stopped.is_none(), "{:?}", sent.stopped);
    assert_eq!(sent.files.len(), 1, "{:?}", sent.files);
    sent.files.pop().unwrap().1
}

fn no() -> Agreed {
    Agreed::default()
}

/// Nothing waits, and nothing is on its way.
fn at_rest(mirror: &Mirror, tree: &Far) {
    assert_eq!(mirror.waiting().unwrap(), [""; 0]);
    let tree = tree.lock().unwrap();
    assert_eq!(tree.pieces(), 0);
}

#[test]
fn what_is_saved_here_goes_there() {
    let (tree, mut wire, shelf, mirror) = changed("sent");
    tree.lock().unwrap().paths.get_mut(THERE).unwrap().0 = 0o100_755;
    // What came and is the same does not wait.
    assert_eq!(mirror.changed(&[mirror.path("README.md")]).unwrap(), 0);
    assert_eq!(mirror.waiting().unwrap(), [CART]);
    let went = send(&mirror, &mut wire, &no());
    assert!(matches!(went, Went::There), "{went:?}");
    assert_eq!(there(&tree, THERE), "TOTAL = 1\n");
    assert_eq!(tree.lock().unwrap().paths[THERE].0, 0o100_755);
    at_rest(&mirror, &tree);
    // Again: what is known of it is what was just sent.
    write(&mirror, CART, "TOTAL = 2\n");
    let went = send(&mirror, &mut wire, &no());
    assert!(matches!(went, Went::There), "{went:?}");
    assert_eq!(there(&tree, THERE), "TOTAL = 2\n");
    // Nothing waits: nothing is written there.
    tree.lock().unwrap().done.clear();
    assert!(
        mirror
            .send(&mut wire, |_| Some(no()), &go())
            .files
            .is_empty()
    );
    assert!(tree.lock().unwrap().done.is_empty());
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_new_file_makes_its_folders() {
    let (tree, mut wire, shelf, mirror) = shop("new");
    write(&mirror, "tests/unit/cart.py", "assert True\n");
    let went = send(&mirror, &mut wire, &no());
    assert!(matches!(went, Went::There), "{went:?}");
    assert_eq!(
        there(&tree, "/srv/shop/tests/unit/cart.py"),
        "assert True\n"
    );
    write(&mirror, ".env", "NAME=Nora\n");
    let went = send(&mirror, &mut wire, &no());
    assert!(matches!(went, Went::There), "{went:?}");
    assert_eq!(tree.lock().unwrap().paths["/srv/shop/.env"].0, 0o100_600);
    // Somebody made one of this name meanwhile.
    write(&mirror, "notes.md", "mine\n");
    tree.lock().unwrap().file("/srv/shop/notes.md", "theirs\n");
    let went = send(&mirror, &mut wire, &no());
    let Went::Moved(seen @ Seen::Other(_)) = went else {
        panic!("{went:?}");
    };
    assert_eq!(there(&tree, "/srv/shop/notes.md"), "theirs\n");
    let agreed = Agreed {
        over: Some(seen),
        ..no()
    };
    assert!(matches!(send(&mirror, &mut wire, &agreed), Went::There));
    assert_eq!(there(&tree, "/srv/shop/notes.md"), "mine\n");
    at_rest(&mirror, &tree);
    std::fs::remove_dir_all(shelf).unwrap();
}

/// The connection ends after each request in turn, done or not.
#[test]
fn a_cut_at_any_step_leaves_a_whole_file_and_loses_nothing() {
    for new in [false, true] {
        for done in [false, true] {
            let mut cuts = 0;
            for step in 0.. {
                let (tree, wire, shelf, mirror) = changed("cut-send");
                let (file, path, old) = match new {
                    true => ("lib/a/b.py", "/srv/shop/lib/a/b.py", ""),
                    false => (CART, THERE, "TOTAL = 0\n"),
                };
                if new {
                    write(&mirror, CART, "TOTAL = 0\n");
                    mirror.give_up(CART).unwrap();
                }
                let text = "x".repeat(100_000);
                write(&mirror, file, &text);
                drop(wire);
                tree.lock().unwrap().cut = Some((step, done));
                let mut wire = wire_of(&tree);
                let sent = mirror.send(&mut wire, |_| Some(no()), &go());
                let left = there(&tree, path);
                assert!(left == old || left == text, "step {step}: {}", left.len());
                assert_eq!(std::fs::read_to_string(mirror.path(file)).unwrap(), text);
                let whole = sent.stopped.is_none();
                if !whole {
                    cuts += 1;
                    assert_eq!(mirror.waiting().unwrap(), [file], "step {step}");
                }
                // The connection comes back: nothing is asked.
                tree.lock().unwrap().cut = None;
                let mut wire = wire_of(&tree);
                if !whole {
                    let went = send(&mirror, &mut wire, &no());
                    assert!(matches!(went, Went::There), "step {step}: {went:?}");
                }
                assert_eq!(there(&tree, path), text, "step {step}");
                assert_eq!(mirror.waiting().unwrap(), [""; 0]);
                assert_eq!(tree.lock().unwrap().pieces(), 0, "step {step}");
                std::fs::remove_dir_all(shelf).unwrap();
                if whole {
                    break;
                }
            }
            assert!(cuts > 12, "{cuts}");
        }
    }
}

#[test]
fn the_work_of_somebody_else_is_not_written_over() {
    let (tree, mut wire, shelf, mirror) = changed("theirs");
    // The same size: only what it holds differs.
    tree.lock().unwrap().file(THERE, "TOTAL = 9\n");
    tree.lock().unwrap().paths.get_mut(THERE).unwrap().1 = 1000;
    let went = send(&mirror, &mut wire, &no());
    let Went::Moved(seen) = went else {
        panic!("{went:?}");
    };
    assert_eq!(there(&tree, THERE), "TOTAL = 9\n");
    assert_eq!(mirror.waiting().unwrap(), [CART]);
    let agreed = Agreed {
        over: Some(seen),
        ..no()
    };
    // The yes was for that version, not for the one after it.
    tree.lock().unwrap().file(THERE, "TOTAL = 10\n");
    assert!(matches!(send(&mirror, &mut wire, &agreed), Went::Moved(_)));
    tree.lock().unwrap().file(THERE, "TOTAL = 9\n");
    assert!(matches!(send(&mirror, &mut wire, &agreed), Went::There));
    assert_eq!(there(&tree, THERE), "TOTAL = 1\n");
    at_rest(&mirror, &tree);

    // Deleted there: it is not made again without a yes.
    write(&mirror, CART, "TOTAL = 3\n");
    tree.lock().unwrap().paths.remove(THERE);
    let went = send(&mirror, &mut wire, &no());
    assert!(matches!(went, Went::Moved(Seen::Gone)), "{went:?}");
    let agreed = Agreed {
        over: Some(Seen::Gone),
        ..no()
    };
    assert!(matches!(send(&mirror, &mut wire, &agreed), Went::There));
    assert_eq!(there(&tree, THERE), "TOTAL = 3\n");

    // The one there is taken instead.
    write(&mirror, CART, "TOTAL = 4\n");
    tree.lock().unwrap().file(THERE, "TOTAL = 5\n");
    mirror.give_up(CART).unwrap();
    let list = mirror.last_list().unwrap();
    bring(&mirror, &mut wire, &list, &[CART]);
    let here = std::fs::read_to_string(mirror.path(CART)).unwrap();
    assert_eq!(here, "TOTAL = 5\n");
    at_rest(&mirror, &tree);
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn what_is_written_there_during_a_send_stays() {
    let (tree, mut wire, shelf, mirror) = changed("meanwhile");
    write(&mirror, "new.py", "mine\n");
    for (file, path) in [("new.py", "/srv/shop/new.py"), (CART, THERE)] {
        tree.lock().unwrap().meanwhile = Some((path.into(), "theirs\n".into()));
        let sent = mirror.send(&mut wire, |_| Some(no()), &go());
        assert!(sent.stopped.is_none());
        let went = sent.files.iter().find(|(name, _)| name == file);
        assert!(matches!(went, Some((_, Went::Moved(_)))), "{sent:?}");
        assert_eq!(there(&tree, path), "theirs\n");
        assert_eq!(tree.lock().unwrap().pieces(), 0);
        mirror.give_up(file).unwrap();
        let path = mirror.path(CART);
        if file != CART {
            // The other one was sent: changed again for its turn.
            std::fs::write(&path, "TOTAL = 6\n").unwrap();
            mirror.changed(&[path]).unwrap();
        }
    }
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_link_there_is_not_written_through() {
    const LINK: u32 = 0o120_777;
    let (tree, mut wire, shelf, mirror) = changed("leads");
    let old = "TOTAL = 0\n";
    // The file itself became a link, then its folder.
    for (link, to, file) in [
        (THERE, "/etc/cart.py", "/etc/cart.py"),
        ("/srv/shop/src", "/etc", "/etc/cart.py"),
        (THERE, "/srv/shop/.git/config", "/srv/shop/.git/config"),
    ] {
        let mut far = tree.lock().unwrap();
        far.file(file, old);
        far.paths.remove(THERE);
        far.other(link, LINK, to);
        drop(far);
        let went = send(&mirror, &mut wire, &no());
        assert!(matches!(went, Went::Leads), "{link}: {went:?}");
        assert_eq!(there(&tree, file), old);
        tree.lock().unwrap().paths.remove(link);
        tree.lock().unwrap().file(THERE, old);
    }
    // A new file neither, in a folder that leads out.
    tree.lock().unwrap().other("/srv/shop/out", LINK, "/etc");
    mirror.give_up(CART).unwrap();
    write(&mirror, "out/new.py", "new\n");
    assert!(matches!(send(&mirror, &mut wire, &no()), Went::Leads));
    assert_eq!(tree.lock().unwrap().text("/etc/new.py"), None);
    mirror.give_up("out/new.py").unwrap();
    // The person can agree. The link stays, and the file it leads to changes.
    tree.lock().unwrap().file("/etc/cart.py", old);
    tree.lock().unwrap().other(THERE, LINK, "/etc/cart.py");
    write(&mirror, CART, "TOTAL = 7\n");
    let went = send(&mirror, &mut wire, &no());
    assert!(matches!(went, Went::Leads), "{went:?}");
    let agreed = Agreed {
        outside: true,
        over: Some(Seen::Other(sum(old.as_bytes()))),
        ..no()
    };
    let went = send(&mirror, &mut wire, &agreed);
    assert!(matches!(went, Went::There), "{went:?}");
    assert_eq!(there(&tree, "/etc/cart.py"), "TOTAL = 7\n");
    assert_eq!(tree.lock().unwrap().paths[THERE].0, LINK);
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_file_that_cannot_be_replaced_is_written_in_its_place_with_a_yes() {
    let (tree, mut wire, shelf, mirror) = changed("in-place");
    tree.lock().unwrap().closed = Some("/srv/shop/src".into());
    let went = send(&mirror, &mut wire, &no());
    assert!(matches!(went, Went::InPlace), "{went:?}");
    assert_eq!(there(&tree, THERE), "TOTAL = 0\n");
    let agreed = Agreed {
        in_place: true,
        ..no()
    };
    let went = send(&mirror, &mut wire, &agreed);
    assert!(matches!(went, Went::There), "{went:?}");
    assert_eq!(there(&tree, THERE), "TOTAL = 1\n");
    at_rest(&mirror, &tree);

    // Cut in the middle: a part is there. It goes on by itself.
    let text = "y".repeat(100_000);
    write(&mirror, CART, &text);
    let mut parts = 0;
    for step in 5..30 {
        tree.lock().unwrap().cut = Some((step, true));
        mirror.send(&mut wire_of(&tree), |_| Some(agreed.clone()), &go());
        let left = there(&tree, THERE);
        parts += usize::from(left.len() < text.len() && text.starts_with(&left));
        if left == text {
            break;
        }
    }
    assert!(parts > 1, "{parts}");
    tree.lock().unwrap().cut = None;
    let went = mirror
        .send(&mut wire_of(&tree), |_| Some(no()), &go())
        .files;
    assert!(matches!(went[..], [(_, Went::There)]), "{went:?}");
    assert_eq!(there(&tree, THERE), text);
    at_rest(&mirror, &tree);

    // One that is read-only is left, even where it could be replaced.
    tree.lock().unwrap().closed = None;
    tree.lock().unwrap().paths.get_mut(THERE).unwrap().0 = 0o100_444;
    write(&mirror, CART, "TOTAL = 8\n");
    let went = send(&mirror, &mut wire_of(&tree), &no());
    assert!(matches!(went, Went::Failed(Fault::Denied)), "{went:?}");
    assert_eq!(there(&tree, THERE), text);
    std::fs::remove_dir_all(shelf).unwrap();
}

/// VYRON stopped before it noted what was saved.
#[test]
fn what_was_never_noted_is_found_again() {
    let (tree, mut wire, shelf, mirror) = shop("gather");
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    bring(&mirror, &mut wire, &list, &[CART, "README.md"]);
    assert_eq!(mirror.gather().unwrap(), 0);
    std::fs::write(mirror.path(CART), "TOTAL = 1\n").unwrap();
    std::fs::create_dir_all(mirror.path("docs/.git")).unwrap();
    std::fs::write(mirror.path("docs/new.md"), "new\n").unwrap();
    std::fs::write(mirror.path("docs/.git/config"), "no\n").unwrap();
    assert_eq!(mirror.gather().unwrap(), 2);
    assert_eq!(mirror.waiting().unwrap(), ["docs/new.md", CART]);
    let sent = mirror.send(&mut wire, |_| Some(no()), &go());
    assert_eq!(sent.files.len(), 2);
    assert_eq!(there(&tree, THERE), "TOTAL = 1\n");
    assert_eq!(there(&tree, "/srv/shop/docs/new.md"), "new\n");
    // One that was deleted here meanwhile does not wait for ever.
    write(&mirror, CART, "TOTAL = 2\n");
    std::fs::remove_file(mirror.path(CART)).unwrap();
    send(&mirror, &mut wire, &no());
    at_rest(&mirror, &tree);
    assert_eq!(there(&tree, THERE), "TOTAL = 1\n");
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn one_window_sends_at_a_time() {
    let (tree, mut wire, shelf, mirror) = changed("two");
    let held = Held::lock(&mirror.dir.join(SENDING), WAIT).unwrap();
    let sent = mirror.send(&mut wire, |_| Some(no()), &go());
    assert!(matches!(sent.stopped, Some(Trouble::Busy)));
    drop(held);
    assert!(matches!(send(&mirror, &mut wire, &no()), Went::There));
    at_rest(&mirror, &tree);
    std::fs::remove_dir_all(shelf).unwrap();
}
