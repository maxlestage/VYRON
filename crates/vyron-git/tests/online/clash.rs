//! What is left to settle once the changes of others are here: nothing leaves
//! before, and each choice is the one that is published.

use super::back::closed;
use super::take::{again, aside, clashes, look, read, sides, state, take, write};
use super::*;
use vyron_git::online::{Clash, ClashKind, Look, Side};

pub fn left(copy: &mut Copy) -> Vec<(String, ClashKind)> {
    let left = copy.clashes().unwrap().into_iter();
    let name = |path: PathBuf| path.to_string_lossy().replace('\\', "/");
    left.map(|c| (name(c.path), c.kind)).collect()
}

/// A review of every change that can be ticked.
fn check(copy: &Copy) -> Result<(), Fault> {
    let changed = copy.changed().unwrap();
    let free: Vec<PathBuf> = changed
        .into_iter()
        .filter(|c| c.blocked.is_none())
        .map(|c| c.path)
        .collect();
    copy.review(&free, &[], "Mine", new("check")).map(|_| ())
}

fn conflict(path: &str) -> Result<(), Fault> {
    Err(Fault::Blocked(path.into(), Why::Conflict))
}

fn wide(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().flat_map(u16::to_le_bytes);
    [0xff, 0xfe].into_iter().chain(units).collect()
}

#[test]
fn the_same_lines_are_shown_and_block() {
    // The ends of the lines and the order of the bytes are said too: Windows
    // and macOS have their own.
    let rules: &[u8] = b"*.txt16 text eol=lf working-tree-encoding=UTF-16LE-BOM\n";
    let (old, theirs) = (wide("one\nold\n"), wide("one\ntheirs\n"));
    let bench = Bench::new(
        "lines",
        &[
            (".gitattributes", rules),
            ("a.txt", b"old\n"),
            ("b.txt", b"b\n"),
            ("wide.txt16", &old),
        ],
    );
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    write(&copy, "b.txt", b"mine\n");
    write(&copy, "wide.txt16", &wide("one\nmine\n"));
    let changes: [(&str, Option<&[u8]>); 2] =
        [("a.txt", Some(b"theirs\n")), ("wide.txt16", Some(&theirs))];
    bench.host.change("Theirs", &changes);
    let taken = take(&mut copy);
    let lines = [
        ("a.txt", ClashKind::Lines),
        ("wide.txt16", ClashKind::Lines),
    ];
    assert_eq!(clashes(&taken), lines);
    let marks =
        "<<<<<<< your version\nmine\n||||||| before\nold\n=======\ntheirs\n>>>>>>> online\n";
    assert_eq!(read(&copy, "a.txt"), marks);
    let both = std::fs::read(copy.folder().join("wide.txt16")).unwrap();
    assert!(both.starts_with(&wide("one\n<<<<<<< your version\nmine\n")[..]));
    // Looked at, it is still to settle: in that encoding too.
    let lines = lines.map(|(path, kind)| (path.to_owned(), kind));
    assert_eq!(left(&mut copy), lines);
    // Whether it is ticked or not.
    let review = copy.review(&["b.txt".into()], &[], "Mine", Target::Current);
    assert_eq!(review.map(|_| ()), conflict("a.txt"));

    // One mark is enough, and a file that is not in its encoding any more
    // does not keep the other from being settled.
    write(&copy, "a.txt", b"both\n>>>>>>> online\n");
    write(&copy, "wide.txt16", &[0xff, 0xfe, 0x00, 0xd8, 0x0a]);
    assert_eq!(left(&mut copy), lines);
    write(&copy, "a.txt", b"both\n");
    assert_eq!(left(&mut copy), lines[1..]);
    assert_eq!(check(&copy), conflict("wide.txt16"));
    write(&copy, "wide.txt16", &wide("one\nboth\n"));
    assert_eq!(left(&mut copy), []);
    assert_eq!(copy.clashes(), Ok(Vec::new()));
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(bench.host.says(&["show", "main:a.txt"]), "both");
    assert_eq!(bench.host.says(&["show", "main:b.txt"]), "mine");
    assert_eq!(copy.changed().unwrap(), []);
    // What is there reads as it was written.
    let place = Folder::new("fresh-lines");
    let fresh = Copy::open(&place.0, &bench.address(), "main", &Access::Own, &mut on).unwrap();
    let bytes = std::fs::read(fresh.folder().join("wide.txt16")).unwrap();
    assert_eq!(bytes, wide("one\nboth\n"));
}

/// A project with a file of each kind to settle, brought in.
pub fn torn(name: &str) -> (Bench, Copy) {
    let bench = Bench::new(
        name,
        &[
            (".gitignore", b"*.log\n"),
            (".gitattributes", b"*.crlf text eol=crlf\n"),
            ("lines.crlf", b"old\n"),
            ("image.bin", &[0, 0]),
            ("gone-online.txt", b"old\n"),
            ("gone-here.txt", b"old\n"),
        ],
    );
    let host = &bench.host;
    host.write("out.log", Some(b"old\n"));
    host.git(&["add", "-f", "out.log"]);
    host.commit("Forced in");
    host.send("main");
    let mut copy = bench.open("main");
    // Not as its rule says: what comes back is what was there.
    write(&copy, "lines.crlf", b"mine\n");
    write(&copy, "image.bin", &[0, 1]);
    write(&copy, "gone-online.txt", b"mine\n");
    write(&copy, "added.txt", b"mine\n");
    write(&copy, "out.log", b"mine\n");
    write(&copy, "private.log", b"mine\n");
    std::fs::remove_file(copy.folder().join("gone-here.txt")).unwrap();
    by_hand(&bench, &copy, &["rm", "-q", "--cached", "out.log"]);
    host.write("private.log", Some(b"theirs\n"));
    host.git(&["add", "-f", "private.log"]);
    let theirs: Option<&[u8]> = Some(b"theirs\n");
    host.change(
        "Theirs",
        &[
            ("lines.crlf", theirs),
            ("image.bin", Some(&[0, 2])),
            ("gone-online.txt", None),
            // Changed here, it is kept though it is ignored from now on.
            (".gitignore", Some(b"*.log\ngone-online.txt\n")),
            ("gone-here.txt", theirs),
            ("added.txt", theirs),
            ("out.log", theirs),
        ],
    );
    assert_eq!(clashes(&take(&mut copy)), KINDS);
    (bench, copy)
}

const KINDS: [(&str, ClashKind); 7] = [
    ("added.txt", ClashKind::Lines),
    ("gone-here.txt", ClashKind::DeletedHere),
    ("gone-online.txt", ClashKind::DeletedOnline),
    ("image.bin", ClashKind::Whole),
    ("lines.crlf", ClashKind::Lines),
    ("out.log", ClashKind::TakenOut),
    ("private.log", ClashKind::Ignored),
];

#[test]
fn each_kind_of_clash_and_each_choice() {
    for side in [Side::Mine, Side::Online] {
        let (bench, mut copy) = torn("kinds");
        let kinds = KINDS.map(|(path, kind)| (path.to_owned(), kind));
        assert_eq!(left(&mut copy), kinds);
        for (n, (path, _)) in KINDS.iter().enumerate() {
            copy.choose(path.as_ref(), side).unwrap();
            assert_eq!(left(&mut copy), kinds[n + 1..], "{path}");
            // Nothing is left to choose there.
            assert_eq!(copy.choose(path.as_ref(), side), Err(Fault::Changed));
        }
        assert_eq!(
            check(&copy),
            if side == Side::Mine {
                Ok(())
            } else {
                Err(Fault::Nothing)
            }
        );
        let disk = |path: &str| std::fs::read(copy.folder().join(path)).ok();
        let some = |bytes: &[u8]| Some(bytes.to_vec());
        let (one, crlf): (_, &[u8]) = match side {
            Side::Mine => (some(b"mine\n"), b"mine\n"),
            Side::Online => (some(b"theirs\n"), b"theirs\r\n"),
        };
        assert_eq!(disk("lines.crlf"), some(crlf));
        for path in ["added.txt", "out.log", "private.log"] {
            assert_eq!(disk(path), one, "{path}");
        }
        if side == Side::Mine {
            assert_eq!(disk("image.bin"), some(&[0, 1]));
            assert_eq!(disk("gone-online.txt"), one);
            assert_eq!(disk("gone-here.txt"), None);
            done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
        } else {
            assert_eq!(disk("image.bin"), some(&[0, 2]));
            assert_eq!(disk("gone-online.txt"), None);
            assert_eq!(disk("gone-here.txt"), one);
            // What the person had is aside.
            assert_eq!(aside(&bench, &copy, "1", "lines.crlf"), b"mine\n");
        }
        assert_eq!(copy.changed().unwrap(), []);
        let tree = bench.host.says(&["ls-tree", "-r", "--name-only", "main"]);
        let has = |path: &str| tree.lines().any(|l| l == path);
        let mine = side == Side::Mine;
        assert_eq!(
            (has("gone-online.txt"), has("gone-here.txt"), has("out.log")),
            (mine, !mine, !mine),
            "{tree}"
        );
        let word = if mine { "mine" } else { "theirs" };
        for path in ["lines.crlf", "added.txt", "private.log"] {
            assert_eq!(bench.host.says(&["show", &format!("main:{path}")]), word);
        }
        // Out of the project, it is still there.
        assert!(copy.folder().join("out.log").exists());
    }
}

#[test]
fn cut_at_any_step_of_a_choice_nothing_is_lost() {
    let (bench, copy) = torn("cut-choice");
    let first = closed(copy);
    let mut choices = 0..;
    for (path, _) in KINDS {
        for side in [Side::Mine, Side::Online] {
            let mut copy = again(&bench, &first, choices.next().unwrap());
            let mut cuts = 0;
            for n in 1.. {
                copy.cut_after(n);
                let before = std::fs::read(copy.folder().join(path)).ok();
                let answer = copy.choose(path.as_ref(), side);
                copy.cut_after(0);
                if answer.is_ok() {
                    break;
                }
                cuts += 1;
                assert!(cuts < 200, "it never ends");
                // Still in the list, unless the text has no mark any more.
                let dir = copy.dir().to_path_buf();
                drop(copy);
                copy = Copy::resume(&dir).unwrap();
                let after = std::fs::read(copy.folder().join(path)).ok();
                let listed = left(&mut copy).iter().any(|(p, _)| p == path);
                if !listed {
                    assert_ne!(before, after, "{path} cut at {n}");
                    break;
                }
                assert!(!copy.dir().join("vyron-git/index.lock").exists());
            }
            assert!(cuts > 0, "{path}");
            assert!(left(&mut copy).iter().all(|(p, _)| p != path), "{path}");
        }
    }
}

#[test]
fn what_is_not_aside_yet_goes_there_before_it_is_replaced() {
    let (bench, mut copy) = torn("choice-aside");
    let refs = |copy: &Copy| {
        let list = [
            "for-each-ref",
            "--format=%(refname:lstrip=3)",
            "refs/vyron/aside",
        ];
        by_hand(&bench, copy, &list)
    };
    // As VYRON left it, or as it was: it is known already.
    copy.choose("added.txt".as_ref(), Side::Online).unwrap();
    copy.choose("image.bin".as_ref(), Side::Online).unwrap();
    assert_eq!(refs(&copy), "1");
    write(&copy, "gone-here.txt", b"written since\n");
    copy.choose("gone-here.txt".as_ref(), Side::Mine).unwrap();
    assert!(!copy.folder().join("gone-here.txt").exists());
    assert_eq!(refs(&copy), "1\n2");
    assert_eq!(
        aside(&bench, &copy, "2", "gone-here.txt"),
        b"written since\n"
    );
    write(&copy, "private.log", b"private, since\n");
    copy.choose("private.log".as_ref(), Side::Online).unwrap();
    assert_eq!(
        aside(&bench, &copy, "3", "private.log"),
        b"private, since\n"
    );

    // Another Git uses the index: nothing is done.
    let lock = copy.dir().join("vyron-git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let before = state(&bench, &copy);
    let answer = copy.choose("lines.crlf".as_ref(), Side::Online);
    assert!(matches!(answer, Err(Fault::Git(_))), "{answer:?}");
    assert_eq!(state(&bench, &copy), before);
    write(&copy, "lines.crlf", b"both\r\n");
    assert!(left(&mut copy).contains(&("lines.crlf".into(), ClashKind::Lines)));
    assert!(lock.exists());
    std::fs::remove_file(&lock).unwrap();
    assert!(!left(&mut copy).contains(&("lines.crlf".into(), ClashKind::Lines)));
}

#[test]
fn a_title_underlined_is_not_a_conflict() {
    let ten = |first: &str| format!("{first}\n=======\n3\n4\n5\n6\n7\n8\n9\n");
    let bench = Bench::new("title", &[("a.md", ten("Title").as_bytes())]);
    let mut copy = bench.open("main");
    write(&copy, "a.md", ten("My title").as_bytes());
    let theirs = ten("Their title");
    bench
        .host
        .change("Theirs", &[("a.md", Some(theirs.as_bytes()))]);
    assert_eq!(clashes(&take(&mut copy)), [("a.md", ClashKind::Lines)]);
    // Bare marks are in texts that speak of them.
    let text = ten("Our title") + "<<<<<<< HEAD\n======\n>>>>>>> other\n <<<<<<< your version\n";
    write(&copy, "a.md", text.as_bytes());
    assert_eq!(left(&mut copy), []);
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(bench.host.says(&["show", "main:a.md"]) + "\n", text);
}

#[test]
fn marks_left_by_a_reset_do_not_leave() {
    let bench = Bench::new("reset", &[("a.txt", b"old\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    by_hand(&bench, &copy, &["reset", "-q"]);
    assert_eq!(left(&mut copy), []);
    assert_eq!(check(&copy), conflict("a.txt"));
    // Nor in a commit made of it, nor in one that a later one mends.
    by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "With marks"]);
    let review = |copy: &Copy| copy.review(&[], &[], "", Target::Current).map(|_| ());
    assert_eq!(review(&copy), conflict("a.txt"));
    write(&copy, "a.txt", b"both\n");
    by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "Without"]);
    assert_eq!(review(&copy), conflict("a.txt"));
    by_hand(&bench, &copy, &["reset", "-q", "--soft", "HEAD~2"]);
    done(publish(&mut copy, "Both", Target::Current, &Access::Own));
    assert_eq!(bench.host.says(&["show", "main:a.txt"]), "both");
}

#[test]
fn written_again_it_is_still_to_settle() {
    let (bench, mut copy) = torn("again");
    // A formatter, or one more letter saved, is not a choice.
    write(&copy, "image.bin", &[0, 3]);
    write(&copy, "gone-online.txt", b"formatted\n");
    write(&copy, "private.log", b"more\n");
    std::fs::remove_file(copy.folder().join("added.txt")).unwrap();
    let mut kinds = KINDS.map(|(path, kind)| (path.to_owned(), kind));
    // Deleted, a text has no mark, and it is not a choice either.
    kinds[0].1 = ClashKind::DeletedHere;
    assert_eq!(left(&mut copy), kinds);
    assert_eq!(check(&copy), conflict("added.txt"));
    let keep = |copy: &mut Copy, path: &str| copy.choose(path.as_ref(), Side::Mine).unwrap();
    for path in [
        "image.bin",
        "gone-online.txt",
        "private.log",
        "added.txt",
        "gone-here.txt",
    ] {
        keep(&mut copy, path);
    }
    // With commands too.
    by_hand(&bench, &copy, &["add", "lines.crlf"]);
    by_hand(&bench, &copy, &["rm", "-q", "--cached", "out.log"]);
    assert_eq!(left(&mut copy), []);
    // Added with its marks, it does not leave.
    assert_eq!(check(&copy), conflict("lines.crlf"));
    write(&copy, "lines.crlf", b"both\r\n");
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    let host = &bench.host;
    assert_eq!(host.says(&["cat-file", "-s", "main:image.bin"]), "2");
    assert_eq!(host.says(&["show", "main:gone-online.txt"]), "formatted");
    assert_eq!(host.says(&["show", "main:private.log"]), "more");
    let tree = host.says(&["ls-tree", "-r", "--name-only", "main"]);
    let gone = |path: &str| !tree.lines().any(|l| l == path);
    assert!(
        gone("added.txt") && gone("gone-here.txt") && gone("out.log"),
        "{tree}"
    );
}

#[cfg(unix)]
#[test]
fn a_right_to_run_and_a_link_are_chosen_too() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    for (side, programs) in [
        (Side::Mine, true),
        (Side::Online, true),
        (Side::Mine, false),
    ] {
        let bench = Bench::new("modes", &[("a.sh", b"old\n"), ("b.bin", &[0, 0])]);
        let host = &bench.host;
        symlink("old", host.work().join("link")).unwrap();
        host.commit("A link");
        host.send("main");
        let mut copy = bench.open("main");
        if !programs {
            by_hand(&bench, &copy, &["config", "core.fileMode", "false"]);
        }
        let program = || std::fs::Permissions::from_mode(0o755);
        write(&copy, "a.sh", b"mine\n");
        write(&copy, "b.bin", &[0, 1]);
        by_hand(&bench, &copy, &["add", "--chmod=+x", "a.sh", "b.bin"]);
        if programs {
            for name in ["a.sh", "b.bin"] {
                std::fs::set_permissions(copy.folder().join(name), program()).unwrap();
            }
        }
        std::fs::remove_file(copy.folder().join("link")).unwrap();
        symlink("mine", copy.folder().join("link")).unwrap();
        std::fs::remove_file(host.work().join("link")).unwrap();
        symlink("theirs", host.work().join("link")).unwrap();
        host.change(
            "Theirs",
            &[("a.sh", Some(b"theirs\n")), ("b.bin", Some(&[0, 2]))],
        );
        assert_eq!(take(&mut copy).clashes.len(), 3);
        for name in ["a.sh", "b.bin", "link"] {
            copy.choose(name.as_ref(), side).unwrap();
        }
        let link = std::fs::read_link(copy.folder().join("link")).unwrap();
        if side == Side::Online {
            assert_eq!(link, Path::new("theirs"));
            assert_eq!(copy.changed().unwrap(), []);
            continue;
        }
        assert_eq!(link, Path::new("mine"));
        done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
        let tree = host.says(&["ls-tree", "main"]);
        let ran = tree.lines().filter(|l| l.starts_with("100755")).count();
        assert_eq!(ran, 2, "{programs}: {tree}");
        assert_eq!(host.says(&["show", "main:link"]), "mine");
    }
}

#[test]
fn a_lock_left_by_a_vyron_killed_goes_and_no_other() {
    let (_bench, mut copy) = torn("lock");
    let git = copy.dir().join("vyron-git");
    let (lock, own) = (git.join("index.lock"), git.join("arriving-lock"));
    // Killed while it held the index.
    std::fs::write(&own, "VYRON\n").unwrap();
    std::fs::hard_link(&own, &lock).unwrap();
    let dir = copy.dir().to_path_buf();
    drop(copy);
    copy = Copy::resume(&dir).unwrap();
    assert!(!lock.exists() && !own.exists());
    // Killed before, while another one held it.
    std::fs::write(&own, "VYRON\n").unwrap();
    std::fs::write(&lock, "").unwrap();
    drop(copy);
    copy = Copy::resume(&dir).unwrap();
    assert!(lock.exists() && !own.exists());
    std::fs::remove_file(&lock).unwrap();
    copy.choose("image.bin".as_ref(), Side::Online).unwrap();
    assert!(!lock.exists() && !own.exists());
    assert!(matches!(
        copy.look(None, &Access::Own, &mut on),
        Ok(Look::Nothing)
    ));
    let whole = Clash {
        path: "image.bin".into(),
        kind: ClashKind::Whole,
    };
    assert!(!copy.clashes().unwrap().contains(&whole));
}

#[test]
fn what_another_program_wrote_goes_aside_before_it_is_replaced() {
    let bench = Bench::new("other-aside", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    bench.host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);
    let incoming = look(&mut copy);
    let file = copy.folder().join("b.txt");
    let taken = copy.take(incoming, &sides(), &mut |p| {
        if p.step == Step::Writing {
            std::fs::write(&file, "another program\n").unwrap();
        }
        true
    });
    assert_eq!(clashes(&taken.unwrap()), [("b.txt", ClashKind::Whole)]);
    copy.choose("b.txt".as_ref(), Side::Online).unwrap();
    assert_eq!(read(&copy, "b.txt"), "theirs\n");
    assert_eq!(aside(&bench, &copy, "2", "b.txt"), b"another program\n");
}

#[test]
fn a_file_git_ignored_stays_out_of_what_is_ticked() {
    let (_bench, mut copy) = torn("unticked");
    assert_eq!(copy.unticked(), [] as [PathBuf; 0]);
    let ignored = Path::new("private.log");
    copy.choose(ignored, Side::Mine).unwrap();
    // Also once the copy is opened again.
    let mut copy = Copy::resume(&closed(copy)).unwrap();
    assert_eq!(copy.unticked(), [ignored]);
    for (path, _) in KINDS.iter().filter(|(path, _)| *path != "private.log") {
        copy.choose(path.as_ref(), Side::Mine).unwrap();
    }
    assert_eq!(copy.unticked(), [ignored]);
    // Published without it, then with it, once the person said so.
    let one = |copy: &mut Copy, path: &Path| {
        let review = copy.review(&[path.to_path_buf()], &[], "Mine", Target::Current);
        done(copy.publish(review.unwrap().confirm(), &Access::Own, &mut on));
    };
    one(&mut copy, "added.txt".as_ref());
    assert_eq!(copy.unticked(), [ignored]);
    one(&mut copy, ignored);
    assert_eq!(copy.unticked(), [] as [PathBuf; 0]);
}

#[test]
fn the_conflicts_of_another_command_are_settled_by_hand() {
    let bench = Bench::new("stash", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"stashed\n");
    by_hand(&bench, &copy, &["stash", "-q"]);
    write(&copy, "a.txt", b"mine\n");
    bench.host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);
    assert_eq!(take(&mut copy).clashes, []);
    by_hand(&bench, &copy, &["add", "a.txt"]);
    let mut c = host::git(&bench.host.home.0, &copy.folder());
    assert!(!c.args(["stash", "pop"]).output().unwrap().status.success());
    if by_hand(&bench, &copy, &["ls-files", "-u"]).is_empty() {
        // This Git asks for a folder without changes first.
        by_hand(&bench, &copy, &["commit", "-q", "-m", "Mine"]);
        let mut c = host::git(&bench.host.home.0, &copy.folder());
        assert!(!c.args(["stash", "pop"]).output().unwrap().status.success());
    }
    assert!(!by_hand(&bench, &copy, &["ls-files", "-u"]).is_empty());
    let text = read(&copy, "a.txt");
    assert!(
        text.contains("stashed\n") && text.contains("mine\n"),
        "{text}"
    );

    // Neither side is what is online: VYRON has none to give.
    assert_eq!(copy.clashes(), Ok(Vec::new()));
    let chosen = copy.choose("a.txt".as_ref(), Side::Online);
    assert_eq!(chosen, Err(Fault::Changed));
    assert_eq!(read(&copy, "a.txt"), text);
    let review = copy.review(&["a.txt".into()], &[], "Mine", Target::Current);
    assert_eq!(review.map(|_| ()), conflict("a.txt"));
    // Settled as any conflict of Git is.
    write(&copy, "a.txt", b"both\n");
    by_hand(&bench, &copy, &["add", "a.txt"]);
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(bench.host.says(&["show", "main:a.txt"]), "both");
}
