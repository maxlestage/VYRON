//! What others changed, brought in a light copy: what they did in a folder
//! that is only online stays there.

use super::back::{closed, put_back_cut, taken_back};
use super::bring::{bring, file, folder};
use super::parts::*;
use super::take::{
    again, all_sorts, aside, clashes, cut_everywhere, look, read, sides, sorts_bench, state, take,
    take_same,
};
use super::*;
use vyron_git::online::{ClashKind, How, Taken};

/// Ten lines, but for the first and the last.
fn ten(first: &str, last: &str) -> String {
    format!("{first}\n2\n3\n4\n5\n6\n7\n8\n9\n{last}\n")
}

/// A light copy with work of the person, and what others published since:
/// here, away, and from one to the other.
fn scene(name: &str) -> (Bench, Copy) {
    scene_of(large(name))
}

/// The same in a project where Git finds out by itself which files are text:
/// it then reads the version it has of each one it looks at.
fn scene_of_texts(name: &str) -> (Bench, Copy) {
    let bench = large(name);
    // On Windows, Git would write them with the ends of lines of Windows.
    let rules: &[u8] = b"* text=auto eol=lf\n*.bin filter=lfs\n";
    bench
        .host
        .change("Rules", &[(".gitattributes", Some(rules))]);
    scene_of(bench)
}

fn scene_of(bench: Bench) -> (Bench, Copy) {
    let lines = ten("1", "10");
    let more: [(&str, Option<&[u8]>); 3] = [
        ("app/lines.txt", Some(lines.as_bytes())),
        ("app/both.txt", Some(b"old\n")),
        ("tools/both.txt", Some(b"old\n")),
    ];
    bench.host.change("More", &more);
    let mut copy = light(&bench, &["app"]);
    bring(&mut copy, &[file("docs/4.txt"), file("docs/5.txt")]);

    write(&copy, "app/1.txt", "mine\n");
    write(&copy, "app/lines.txt", &ten("mine", "10"));
    write(&copy, "app/both.txt", "mine\n");
    // A program wrote where nothing was downloaded.
    write(&copy, "docs/3.txt", "a program\n");
    write(&copy, "tools/both.txt", "a program\n");
    write(&copy, "data/mine.txt", "mine\n");
    std::fs::remove_file(copy.folder().join("app/4.txt")).unwrap();

    let host = &bench.host;
    let lines = ten("1", "theirs");
    let theirs: [(&str, Option<&[u8]>); 18] = [
        ("app/2.txt", Some(b"theirs\n")),
        ("app/lines.txt", Some(lines.as_bytes())),
        ("app/both.txt", Some(b"theirs\n")),
        ("app/new.txt", Some(b"new\n")),
        ("new at the root", Some(b"new\n")),
        ("docs/1.txt", Some(b"theirs\n")),
        ("docs/2.txt", None),
        ("docs/new.txt", Some(b"new\n")),
        ("docs/.gitignore", Some(b"*.log\n*.tmp\n")),
        ("data/.gitattributes", Some(b"*.txt eol=crlf\n")),
        ("tools/both.txt", Some(b"theirs\n")),
        // Those brought alone.
        ("docs/4.txt", Some(b"theirs\n")),
        ("docs/5.txt", None),
        // Moved from here to elsewhere, and the reverse.
        ("app/5.txt", None),
        ("assets/moved.txt", Some(b"app 5\n")),
        ("assets/5.txt", None),
        ("app/came.txt", Some(b"assets 5\n")),
        ("other/first.txt", Some(b"first\n")),
    ];
    host.change("Theirs", &theirs);
    (bench, copy)
}

fn scene_is_joined(bench: &Bench, copy: &Copy, taken: &Taken) {
    assert_eq!(
        clashes(taken),
        [
            ("app/both.txt", ClashKind::Lines),
            ("tools/both.txt", ClashKind::Lines)
        ]
    );
    assert_eq!(taken.joined, [PathBuf::from("app/lines.txt")]);
    assert_eq!(taken.now_away, [PathBuf::from("assets/moved.txt")]);
    for (path, text) in [
        ("app/1.txt", "mine\n"),
        ("app/2.txt", "theirs\n"),
        ("app/lines.txt", &*ten("mine", "theirs")),
        ("app/new.txt", "new\n"),
        ("app/came.txt", "assets 5\n"),
        ("new at the root", "new\n"),
        ("docs/3.txt", "a program\n"),
        ("docs/4.txt", "theirs\n"),
        ("data/mine.txt", "mine\n"),
    ] {
        assert_eq!(read(copy, path), text, "{path}");
    }
    // Both versions of the one that a program wrote and others changed; the
    // bytes of the person are in the copy aside too.
    let both = read(copy, "tools/both.txt");
    assert!(both.contains("a program\n") && both.contains("theirs\n"));
    assert_eq!(aside(bench, copy, "1", "tools/both.txt"), b"a program\n");
    assert_eq!(aside(bench, copy, "1", "docs/3.txt"), b"a program\n");

    // Nothing else came, and it is told as online only.
    let here = [
        "docs/3.txt",
        "docs/4.txt",
        "tools/both.txt",
        "data/mine.txt",
    ];
    let away = copy.away().unwrap();
    for path in tree(bench, "main").keys() {
        let expected = !path.contains('/') || path.starts_with("app/");
        if path == "app/4.txt" {
            assert!(!is_there(copy, path) && !away.contains(&path.into()));
            continue;
        }
        let expected = expected || here.contains(&path.as_str());
        assert_eq!(is_there(copy, path), expected, "{path}");
        assert_eq!(away.contains(&path.into()), !expected, "{path}");
    }
    assert!(!is_there(copy, "docs/5.txt") && !is_there(copy, "app/5.txt"));
    // The unseen one that did not move still is.
    assert_eq!(copy.unseen().unwrap(), [PathBuf::from("docs/3.txt")]);
    let mine = |path: &str, why| (path.to_owned(), why);
    let mut told = blocked(copy);
    told.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        told,
        [
            mine("app/1.txt", None),
            mine("app/4.txt", None),
            mine("app/both.txt", Some(Why::Conflict)),
            mine("app/lines.txt", None),
            mine("data/mine.txt", None),
            mine("docs/3.txt", Some(Why::Unseen)),
            mine("tools/both.txt", Some(Why::Conflict)),
        ]
    );
    let text = asked_for(copy);
    assert!(text.contains("docs/4.txt") && text.contains("tools/both.txt"));
    assert!(!text.contains("docs/5.txt"));
}

/// What the copy says was asked for now. What undoing goes back to is written
/// beside it, and names what was let go of.
fn asked_for(copy: &Copy) -> String {
    let text = std::fs::read_to_string(copy.dir().join("online.toml")).unwrap();
    let (_, parts) = text.split_once("\n[parts]\n").unwrap();
    parts.split("\n[").next().unwrap().to_owned()
}

#[test]
fn others_changes_in_away_folders_stay_away() {
    others_changes_stay_away(scene("others"));
}

#[test]
fn others_changes_stay_away_when_git_finds_the_texts() {
    others_changes_stay_away(scene_of_texts("others-texts"));
}

fn others_changes_stay_away((bench, mut copy): (Bench, Copy)) {
    let before = state(&bench, &copy);
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Follows);
    assert_eq!(incoming.files.len(), 18);
    assert_eq!(state(&bench, &copy), before);
    let taken = {
        // The host was asked for all there is to read.
        let _alone = Unplugged::new(&bench);
        copy.take(incoming, &sides(), &mut on).unwrap()
    };
    scene_is_joined(&bench, &copy, &taken);
    let after = state(&bench, &copy);

    // Undone, with what was asked for before; and forth.
    let alone = Unplugged::new(&bench);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), before);
    let text = asked_for(&copy);
    assert!(text.contains("docs/4.txt") && text.contains("docs/5.txt"));
    assert!(!is_there(&copy, "docs/2.txt") && read(&copy, "docs/5.txt") == "docs 5\n");
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), after);
    drop(alone);

    // Settled, it leaves, and nothing else does.
    write(&copy, "app/both.txt", "both\n");
    write(&copy, "tools/both.txt", "both\n");
    by_hand(&bench, &copy, &["add", "app/both.txt", "tools/both.txt"]);
    let mut paths = names(&copy.changed().unwrap());
    paths.retain(|path| path != Path::new("docs/3.txt"));
    let start = bench.host.says(&["rev-parse", "main"]);
    let review = copy.review(&paths, &[], "Mine", Target::Current).unwrap();
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    let mine = [
        "app/1.txt",
        "app/4.txt",
        "app/both.txt",
        "app/lines.txt",
        "data/mine.txt",
        "tools/both.txt",
    ];
    assert_eq!(differ(&bench, &start, "main"), mine);
    // By the rule that came with it.
    let data = bench.host.says(&["show", "main:data/mine.txt"]);
    assert_eq!(data, "mine");
    bench.host.says(&["fsck", "--full", "--strict"]);
}

#[test]
fn cut_at_any_step_a_light_copy_ends_the_same() {
    let (bench, copy) = scene("others-cut");
    let first = closed(copy);
    cut_everywhere(&bench, &first, None, |copy, taken| {
        scene_is_joined(&bench, copy, taken);
    });
}

#[test]
fn cut_at_any_step_a_light_copy_can_be_taken_back() {
    let (bench, copy) = scene("others-back");
    let first = closed(copy);
    taken_back(&bench, &first, None);
}

#[test]
fn a_putting_back_in_a_light_copy_cut_at_any_step_ends_the_same() {
    let (bench, copy) = scene("others-put");
    let mut copy = Copy::resume(&closed(copy)).unwrap();
    let before = state(&bench, &copy);
    take(&mut copy);
    let after = state(&bench, &copy);
    let first = closed(copy);
    put_back_cut(&bench, &first, &after, &before);
}

#[test]
fn a_file_written_since_does_not_stop_the_undo() {
    // Nobody has the version online of the one a program writes meanwhile, and
    // the host cannot be asked for it.
    let (bench, mut copy) = scene_of_texts("texts-since");
    let before = state(&bench, &copy);
    take(&mut copy);
    write(&copy, "lib/core/1.txt", "a program\n");
    let _alone = Unplugged::new(&bench);
    let after = state(&bench, &copy);
    copy.put_back().unwrap();
    assert!(!is_there(&copy, "lib/core/1.txt"));
    assert_eq!(state(&bench, &copy), before);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), after);
    assert_eq!(copy.halfway(), None);
}

#[test]
fn undoing_gives_back_what_was_asked_for() {
    let bench = large("asked-back");
    let mut copy = light(&bench, &["app"]);
    let wanted = [file("docs/4.txt"), file("docs/5.txt"), file("tools/5.txt")];
    bring(&mut copy, &wanted);
    for path in ["docs/4.txt", "docs/5.txt"] {
        std::fs::remove_file(copy.folder().join(path)).unwrap();
    }
    write(&copy, "tools/both.txt", "mine\n");
    let theirs: [(&str, Option<&[u8]>); 4] = [
        ("app/1.txt", Some(b"theirs\n")),
        ("docs/5.txt", None),
        ("tools/5.txt", None),
        ("tools/both.txt", Some(b"theirs\n")),
    ];
    bench.host.change("Theirs", &theirs);
    let parts = |copy: &Copy| {
        let text = std::fs::read_to_string(copy.dir().join("online.toml")).unwrap();
        let start = text.find("[parts]").unwrap();
        text[start..].lines().take(3).collect::<Vec<_>>().join("\n")
    };
    // Deleted here: it is a change of the person, that can leave.
    let mine = |path: &str| (path.to_owned(), None);
    let told = [
        mine("docs/4.txt"),
        mine("docs/5.txt"),
        mine("tools/both.txt"),
    ];
    let is_before = |copy: &Copy, asked: &str, what: &str| {
        assert_eq!(blocked(copy), told, "{what}");
        assert_eq!(parts(copy), asked, "{what}");
    };
    let asked = parts(&copy);
    is_before(&copy, &asked, "before");
    let incoming = look(&mut copy);
    let first = closed(copy);
    // Cut or not, the taking in and its undoing; and forth, then back again.
    for n in 0..80 {
        let mut copy = again(&bench, &first, n);
        copy.cut_after(n);
        let cut = take_same(&mut copy, &incoming).is_err();
        copy.cut_after(0);
        if cut && copy.halfway().is_none() {
            super::take::copy_gone(copy);
            continue;
        }
        let taken = parts(&copy);
        if cut {
            copy.put_back().unwrap();
            is_before(&copy, &asked, &format!("taking in cut at {n}"));
            super::take::copy_gone(copy);
            continue;
        }
        assert_ne!(taken, asked);
        for _ in 0..2 {
            copy.cut_after(n);
            let cut = copy.put_back().is_err();
            copy.cut_after(0);
            if cut {
                copy.put_back().unwrap();
            }
            is_before(&copy, &asked, &format!("undoing cut at {n}"));
            copy.put_back().unwrap();
            assert_eq!(parts(&copy), taken, "cut at {n}");
        }
        super::take::copy_gone(copy);
        if n > 0 {
            break;
        }
    }
    // The undoing, cut at each step.
    let mut copy = Copy::resume(&first).unwrap();
    take(&mut copy);
    let first = closed(copy);
    for n in 1..80 {
        let mut copy = again(&bench, &first, n);
        copy.cut_after(n);
        let cut = copy.put_back().is_err();
        copy.cut_after(0);
        if cut {
            let dir = closed(copy);
            copy = Copy::resume(&dir).unwrap();
            if copy.undo() == Some(vyron_git::online::Undo::Before) {
                copy.put_back().unwrap();
            }
        }
        is_before(&copy, &asked, &format!("undoing cut at {n}"));
        super::take::copy_gone(copy);
        if !cut {
            break;
        }
    }
}

#[test]
fn a_light_copy_takes_in_all_sorts() {
    let bench = sorts_bench("light-sorts");
    let copy = light(&bench, &[]);
    assert!(!is_there(&copy, "folder"));
    all_sorts(&bench, &copy);
    let first = closed(copy);
    cut_everywhere(&bench, &first, None, |copy, taken| {
        assert_eq!(read(copy, "theirs.txt"), "theirs\n");
        assert_eq!(read(copy, "clean.crlf"), "one\r\n2\r\n");
        // Its folder was away: it is a file of the root now.
        assert_eq!(read(copy, "folder"), "now a file\n");
        assert!(!is_there(copy, "new"));
        assert!(!is_there(copy, "later/in.txt"));
        let away = copy.away().unwrap();
        for path in ["new/a/b.txt", "later/in.txt"] {
            assert!(away.contains(&path.into()), "{path}");
        }
        assert_eq!(away.len(), 2);
        assert!(taken.clashes.len() >= 8);
        assert_eq!(taken.now_away, [] as [PathBuf; 0]);
    });
}

#[test]
fn a_file_in_the_way_of_an_away_folder_stays_with_an_update() {
    let bench = large("in-place-update");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "docs", "a file\n");
    write(&copy, "tools/1.txt/inside", "a folder\n");
    let away = copy.away().unwrap();
    let theirs: [(&str, Option<&[u8]>); 3] = [
        ("app/1.txt", Some(b"theirs\n")),
        ("docs/1.txt", Some(b"theirs\n")),
        ("tools/1.txt", Some(b"theirs\n")),
    ];
    bench.host.change("Theirs", &theirs);
    let taken = take(&mut copy);
    assert_eq!(taken.files, [PathBuf::from("app/1.txt")]);
    assert_eq!(taken.clashes, []);
    assert_eq!(copy.away().unwrap(), away);
    assert_eq!(read(&copy, "docs"), "a file\n");
    let told = blocked(&copy);
    assert_eq!(told.len(), 2);
    assert!(told.iter().all(|(_, why)| *why == Some(Why::Name)));
    // It leaves by itself once they are out of the way.
    std::fs::remove_file(copy.folder().join("docs")).unwrap();
    std::fs::remove_dir_all(copy.folder().join("tools")).unwrap();
    assert_eq!(copy.changed().unwrap(), []);
    write(&copy, "app/2.txt", "mine\n");
    let start = bench.host.says(&["rev-parse", "main"]);
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(differ(&bench, &start, "main"), ["app/2.txt"]);
}

#[test]
fn rules_that_moved_online_count_at_once() {
    let bench = large("rules-moved");
    let mut copy = light(&bench, &["app"]);
    let theirs: [(&str, Option<&[u8]>); 4] = [
        (
            ".gitattributes",
            Some(b"*.bin filter=lfs\n*.txt eol=crlf\n"),
        ),
        ("data/.gitignore", Some(b"*.tmp\n")),
        ("docs/.gitignore", None),
        ("docs/.gitattributes", Some(b"*.md eol=lf\n")),
    ];
    bench.host.change("Rules", &theirs);
    take(&mut copy);
    assert_eq!(copy.changed().unwrap(), []);
    write(&copy, "data/a.tmp", "ignored\n");
    write(&copy, "docs/a.log", "not any more\n");
    write(&copy, "app/new.txt", "one\r\n");
    let told: Vec<PathBuf> = ["app/new.txt", "docs/a.log"].map(PathBuf::from).into();
    assert_eq!(names(&copy.changed().unwrap()), told);
    done(publish(&mut copy, "New", Target::Current, &Access::Own));
    let id = bench.host.says(&["rev-parse", "main:app/new.txt"]);
    assert_eq!(bench.host.says(&["cat-file", "-s", &id]), "4");
    // What comes after follows them.
    bring(&mut copy, &[folder("data")]);
    assert_eq!(read(&copy, "data/1.txt"), "data 1\r\n");
    assert_eq!(copy.changed().unwrap(), []);
}

#[test]
fn a_folder_asked_for_since_the_look_is_looked_at_again() {
    let bench = large("since");
    let mut copy = light(&bench, &["app"]);
    let theirs: [(&str, Option<&[u8]>); 1] = [("docs/1.txt", Some(b"theirs\n"))];
    bench.host.change("Theirs", &theirs);
    let incoming = look(&mut copy);
    bring(&mut copy, &[folder("docs")]);
    let start = state(&bench, &copy);
    let no = copy.take(incoming, &sides(), &mut on);
    assert_eq!(no, Err(Fault::Changed));
    assert_eq!(state(&bench, &copy), start);
    assert_eq!(take(&mut copy).files, [PathBuf::from("docs/1.txt")]);
    assert_eq!(read(&copy, "docs/1.txt"), "theirs\n");
}

#[test]
fn a_merge_by_hand_then_an_update() {
    let bench = large("hand-then");
    let mut copy = light(&bench, &["app"]);
    let change = |n: &str| {
        let theirs: [(&str, Option<&[u8]>); 2] = [
            ("docs/1.txt", Some(n.as_bytes())),
            ("app/1.txt", Some(n.as_bytes())),
        ];
        bench.host.change(n, &theirs);
    };
    change("one\n");
    by_hand(&bench, &copy, &["fetch", "-q", "origin"]);
    let mut c = host::git(&bench.host.home.0, &copy.folder());
    c.args(["merge", "-q", "--ff-only", "origin/main"]);
    c.output().unwrap();
    change("two\n");
    let taken = take(&mut copy);
    assert_eq!(taken.clashes, []);
    assert_eq!(read(&copy, "app/1.txt"), "two\n");
    assert_eq!(copy.changed().unwrap(), []);
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(by_hand(&bench, &copy, &["status", "--short"]), "");
}

#[test]
fn the_branch_of_a_light_copy_gone_or_redone() {
    let bench = large("redone");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "app/1.txt", "mine\n");
    let host = &bench.host;
    host.git(&["checkout", "-q", "--orphan", "other"]);
    host.write("docs/1.txt", Some(b"another\n"));
    host.write("app/2.txt", Some(b"another\n"));
    host.commit("Another beginning");
    host.git(&["branch", "-q", "-M", "main"]);
    host.rewrite("main");
    host.says(&["reflog", "expire", "--expire=now", "--all"]);
    host.says(&["gc", "-q", "--prune=now"]);
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Rewritten);
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(read(&copy, "app/2.txt"), "another\n");
    assert_eq!(blocked(&copy), [("app/1.txt".to_owned(), None)]);
    assert!(copy.away().unwrap().contains(&"docs/1.txt".into()));
    done(publish(&mut copy, "Mine", new("fix"), &Access::Own));
    assert_eq!(differ(&bench, "main", "fix"), ["app/1.txt"]);

    // Its branch is gone: the work goes on from the first one.
    host.change("More", &[("data/1.txt", Some(b"more\n"))]);
    host.says(&["branch", "-q", "-D", "fix"]);
    write(&copy, "app/3.txt", "mine\n");
    let incoming = super::take::look_from(&mut copy, Some("main"));
    let taken = copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!((taken.branch.as_str(), taken.left_work), ("main", true));
    let mine = [
        ("app/1.txt".to_owned(), None),
        ("app/3.txt".to_owned(), None),
    ];
    assert_eq!(blocked(&copy), mine);
    assert!(!is_there(&copy, "data"));
    done(publish(&mut copy, "Again", Target::Current, &Access::Own));
    bench.host.says(&["fsck", "--full"]);
}
