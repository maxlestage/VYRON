//! The work put back as it was, and forth again; the work put aside that is
//! nowhere else.

use super::clash::{left, torn};
use super::take::{
    State, all_sorts, aside, copy_folder, copy_gone, look, look_from, read, sides, sorts_bench,
    state, take, write,
};
use super::*;
use vyron_git::online::{ClashKind, Halfway, How, Look, Side, Undo};

const UNFINISHED: Fault = Fault::Halfway(Halfway::Unfinished);
const MOVED: Fault = Fault::Halfway(Halfway::Moved);

/// The numbers of the copies whose work is nowhere else.
fn loose(copy: &Copy) -> Vec<u32> {
    let kept = copy.kept_aside().unwrap();
    assert_eq!(copy.unpublished().unwrap().aside, kept.len());
    kept.iter().map(|k| k.number).collect()
}

/// The files shown of a copy put aside, with what each has.
fn shown(copy: &Copy, number: u32) -> Vec<(PathBuf, String)> {
    let kept = copy.kept_aside().unwrap();
    let kept = kept.into_iter().find(|k| k.number == number).unwrap();
    assert!(kept.time > 1_000_000_000);
    let text = |id: Option<String>| {
        let bytes = id.map_or(Vec::new(), |id| copy.content(&id).unwrap());
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let files = kept.files.into_iter();
    files.map(|f| (f.path, text(f.after))).collect()
}

/// Copies of a folder, opened, each for one try.
fn again(bench: &Bench, first: &Path, n: u32) -> Copy {
    let dir = bench.place.0.join(format!("cut-{n}"));
    let _ = std::fs::remove_dir_all(&dir);
    copy_folder(first, &dir);
    let copy = Copy::resume(&dir).unwrap();
    trust::distrust(&copy.folder());
    copy
}

pub fn closed(copy: Copy) -> PathBuf {
    let dir = copy.dir().to_path_buf();
    drop(copy);
    dir
}

#[test]
fn the_work_is_put_back_and_forth() {
    let bench = Bench::new(
        "back",
        &[
            (".gitattributes", b"*.crlf text eol=crlf\n"),
            ("a.txt", b"a\n"),
            ("b.txt", b"b\n"),
            ("odd.crlf", b"one\n"),
            ("gone.txt", b"gone\n"),
        ],
    );
    let host = &bench.host;
    let mut copy = bench.open("main");
    assert_eq!(copy.undo(), None);
    assert_eq!(copy.put_back(), Err(Fault::Nothing));
    write(&copy, "a.txt", b"mine\n");
    by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "By hand"]);
    // Not as its rule says: it is to come back so.
    write(&copy, "odd.crlf", b"mine\n");
    write(&copy, "new.txt", b"new\n");
    let before = state(&bench, &copy);
    host.change(
        "Theirs",
        &[
            ("b.txt", Some(b"theirs\n")),
            ("gone.txt", None),
            ("c/d.txt", Some(b"d\n")),
        ],
    );
    take(&mut copy);
    let taken = state(&bench, &copy);
    assert_eq!(copy.undo(), Some(Undo::Before));

    // At once, nothing is only aside.
    let back = copy.put_back().unwrap();
    assert_eq!(back.left, [] as [PathBuf; 0]);
    let files = ["b.txt", "c/d.txt", "gone.txt"].map(PathBuf::from);
    assert_eq!(back.files, files);
    assert_eq!(state(&bench, &copy), before);
    assert!(!copy.folder().join("c").exists());
    assert_eq!((copy.undo(), loose(&copy)), (Some(Undo::Forth), vec![]));
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), taken);
    assert_eq!((copy.undo(), loose(&copy)), (Some(Undo::Before), vec![]));

    // After more work, and a commit: all of it is aside.
    write(&copy, "b.txt", b"theirs, and mine\n");
    by_hand(&bench, &copy, &["commit", "-q", "-m", "Later", "b.txt"]);
    write(&copy, "later.txt", b"later\n");
    std::fs::remove_file(copy.folder().join("new.txt")).unwrap();
    let later = state(&bench, &copy);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), before);
    let number = loose(&copy)[0];
    let kept = shown(&copy, number);
    let has = |path: &str, text: &str| kept.contains(&(path.into(), text.into()));
    assert!(
        has("b.txt", "theirs, and mine\n") && has("later.txt", "later\n"),
        "{kept:?}"
    );
    let title = format!("refs/vyron/aside/{number}~2");
    assert_eq!(
        by_hand(&bench, &copy, &["log", "-1", "--format=%s", &title]),
        "Later"
    );

    // Brought in again: nothing had to come. Then published.
    let away = host.bare().with_extension("away");
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Follows);
    std::fs::rename(host.bare(), &away).unwrap();
    copy.take(incoming, &sides(), &mut on).unwrap();
    std::fs::rename(&away, host.bare()).unwrap();
    assert_eq!(state(&bench, &copy), taken);
    assert_eq!(loose(&copy), [number]);
    copy.put_back().unwrap();
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), taken);
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(host.says(&["show", "main:a.txt"]), "mine");
    assert_eq!((copy.undo(), copy.put_back()), (None, Err(Fault::Nothing)));
    // Published, that work is still only there.
    assert_eq!(loose(&copy), [number]);
    assert_ne!(state(&bench, &copy), later);
}

#[test]
fn work_only_aside_keeps_the_copy_until_it_is_forgotten() {
    let bench = Bench::new("loose", &[("a.txt", b"old\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    write(&copy, "b.txt", b"since\n");
    copy.put_back().unwrap();
    assert_eq!(loose(&copy), [2]);
    // The conflict comes back with the rest, still to settle.
    copy.put_back().unwrap();
    assert_eq!(loose(&copy), []);
    assert_eq!(read(&copy, "b.txt"), "since\n");
    assert_eq!(left(&mut copy), [("a.txt".into(), ClashKind::Lines)]);
    copy.choose("a.txt".as_ref(), Side::Mine).unwrap();
    assert_eq!(
        (left(&mut copy), read(&copy, "a.txt")),
        (vec![], "mine\n".into())
    );
    copy.put_back().unwrap();
    assert_eq!((loose(&copy), copy.undo()), (vec![4], Some(Undo::Forth)));

    // Eleven others do not take its place.
    by_hand(&bench, &copy, &["checkout", "-q", "--", "."]);
    for n in 0..11 {
        let text = format!("{n}\n");
        bench
            .host
            .change("More", &[("a.txt", Some(text.as_bytes()))]);
        take(&mut copy);
    }
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(loose(&copy), [4]);
    assert_eq!(
        shown(&copy, 4),
        [
            ("a.txt".into(), "mine\n".into()),
            ("b.txt".into(), "since\n".into())
        ]
    );
    assert!(!copy.unpublished().unwrap().is_empty());
    let dir = copy.dir().to_path_buf();
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    let mut copy = Copy::resume(&dir).unwrap();
    // Not one that is not there; and only the one that is told.
    copy.forget_aside(40).unwrap();
    assert_eq!(loose(&copy), [4]);
    copy.forget_aside(4).unwrap();
    assert_eq!(loose(&copy), []);
    let refs = by_hand(&bench, &copy, &["for-each-ref", "refs/vyron/aside/4"]);
    assert_eq!(refs, "");
    removed(copy).unwrap();
    assert!(!dir.exists());
}

#[test]
fn work_that_comes_and_goes_is_still_told() {
    for forgotten in [false, true] {
        let bench = Bench::new("comes-goes", &[("a.txt", b"old\n")]);
        let mut copy = bench.open("main");
        bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
        take(&mut copy);
        write(&copy, "since.txt", b"since\n");
        copy.put_back().unwrap();
        assert_eq!(loose(&copy), [2]);
        if forgotten {
            copy.forget_aside(2).unwrap();
        }
        for _ in 0..3 {
            // Here again, it is not only aside.
            copy.put_back().unwrap();
            assert_eq!(read(&copy, "since.txt"), "since\n");
            assert_eq!(loose(&copy), []);
            // Away again without a change, it is.
            copy.put_back().unwrap();
            assert!(!copy.folder().join("since.txt").exists());
            assert_eq!(loose(&copy).len(), 1);
            let number = loose(&copy)[0];
            let one = ("since.txt".into(), "since\n".into());
            assert!(shown(&copy, number).contains(&one));
        }
        assert_eq!(removed(copy), Err(Fault::Unpublished));
    }
}

#[test]
fn what_is_forgotten_can_still_be_undone() {
    let bench = Bench::new("forget", &[("a.txt", b"old\n")]);
    let mut copy = bench.open("main");
    bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    write(&copy, "a.txt", b"since\n");
    copy.put_back().unwrap();
    copy.forget_aside(loose(&copy)[0]).unwrap();
    assert!(copy.unpublished().unwrap().is_empty());
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "a.txt"), "since\n");
    assert_eq!(copy.changed().unwrap().len(), 1);
}

#[test]
fn what_only_a_kind_of_file_or_the_index_holds_is_told_too() {
    let (bench, mut copy) = torn("kinds-back");
    let taken = state(&bench, &copy);
    // Written since, a file Git does not follow is only aside.
    write(&copy, "private.log", b"private, since\n");
    let kinds = left(&mut copy);
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "private.log"), "mine\n");
    let number = loose(&copy)[0];
    let kept = shown(&copy, number);
    assert!(
        kept.contains(&("private.log".into(), "private, since\n".into())),
        "{kept:?}"
    );
    // Taken out of the project: told as such, without a content.
    assert!(
        kept.contains(&("out.log".into(), String::new())),
        "{kept:?}"
    );
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "private.log"), "private, since\n");
    // Each file is still to settle for the same reason.
    assert_eq!(left(&mut copy), kinds);
    write(&copy, "private.log", b"mine\n");
    assert_eq!(
        state(&bench, &copy).files_and_index(),
        taken.files_and_index()
    );

    // What is staged, and not in the file any more.
    let bench = Bench::new("staged", &[("a.txt", b"old\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"staged\n");
    by_hand(&bench, &copy, &["add", "a.txt"]);
    write(&copy, "a.txt", b"old\n");
    let before = state(&bench, &copy);
    bench.host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    assert_eq!(loose(&copy), [1]);
    assert_eq!(shown(&copy, 1), [("a.txt".into(), "staged\n".into())]);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), before);
    assert_eq!(loose(&copy), []);
}

#[test]
fn what_only_the_index_knows_comes_back() {
    for committed in [false, true] {
        let bench = Bench::new(
            "index-back",
            &[
                ("a.sh", b"a\n"),
                ("b.txt", b"b\n"),
                (".gitignore", b"*.log\n"),
            ],
        );
        bench.host.change("Out", &[("out.txt", Some(b"out\n"))]);
        let mut copy = bench.open("main");
        write(&copy, "forced.log", b"forced\n");
        write(&copy, ".gitignore", b"*.log\nout.txt\n");
        by_hand(&bench, &copy, &["config", "core.fileMode", "false"]);
        by_hand(&bench, &copy, &["rm", "-q", "--cached", "out.txt"]);
        by_hand(&bench, &copy, &["add", "-f", "forced.log"]);
        by_hand(&bench, &copy, &["add", "--chmod=+x", "a.sh"]);
        if committed {
            by_hand(&bench, &copy, &["add", ".gitignore"]);
            by_hand(&bench, &copy, &["commit", "-q", "-m", "By hand"]);
        }
        let changes: [(&str, Option<&[u8]>); 2] = [
            ("b.txt", Some(b"theirs\n")),
            ("out.txt", Some(b"changed\n")),
        ];
        bench.host.change("Theirs", &changes);
        let changed = copy.changed().unwrap();
        let before = state(&bench, &copy);
        assert_eq!(take(&mut copy).clashes.len(), 1);
        let taken = state(&bench, &copy);
        copy.put_back().unwrap();
        assert_eq!(copy.changed().unwrap(), changed, "{committed}");
        assert_eq!(state(&bench, &copy), before, "{committed}");
        copy.put_back().unwrap();
        assert_eq!(state(&bench, &copy), taken, "{committed}");
        assert_eq!(left(&mut copy), [("out.txt".into(), ClashKind::TakenOut)]);
        assert_eq!(loose(&copy), []);
        copy.put_back().unwrap();
        done(publish(&mut copy, "Mine", new("mine"), &Access::Own));
        let tree = bench.host.says(&["ls-tree", "-r", "mine"]);
        assert!(
            tree.contains("forced.log") && !tree.contains("out.txt"),
            "{tree}"
        );
        let program = |l: &str| l.starts_with("100755") && l.ends_with("a.sh");
        assert!(tree.lines().any(program), "{tree}");
    }
}

#[test]
fn a_taking_in_cut_at_any_step_can_be_taken_back() {
    let bench = sorts_bench("cut-back");
    let copy = bench.open("main");
    all_sorts(&bench, &copy);
    let first = closed(copy);
    taken_back(&bench, &first, None);

    // The same with a change of branch, after another taking in.
    let bench = Bench::new("cut-back-branch", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let host = &bench.host;
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"published\n");
    done(publish(&mut copy, "Mine", new("fix"), &Access::Own));
    host.git(&["fetch", "-q", "../app.git", "fix"]);
    host.git(&["switch", "-q", "-c", "fix", "FETCH_HEAD"]);
    host.write("fix.txt", Some(b"fix\n"));
    host.commit("On fix");
    host.send("fix");
    write(&copy, "mine.txt", b"mine\n");
    take(&mut copy);
    assert_eq!(copy.undo(), Some(Undo::Before));
    host.git(&["switch", "-q", "main"]);
    host.change(
        "Theirs",
        &[("b.txt", Some(b"theirs\n")), ("c.txt", Some(b"c\n"))],
    );
    host.says(&["branch", "-q", "-D", "fix"]);
    let first = closed(copy);
    taken_back(&bench, &first, Some("main"));
}

/// A taking in is cut at each step, then taken back: it never was. Then it is
/// brought in, and ends the same as if nothing had happened.
pub fn taken_back(bench: &Bench, first: &Path, from: Option<&str>) {
    let mut copy = again(bench, first, 0);
    let start = state(bench, &copy);
    let undo = copy.undo();
    let incoming = look_from(&mut copy, from);
    copy.take(incoming, &sides(), &mut on).unwrap();
    let end = state(bench, &copy);
    copy_gone(copy);
    let mut cuts = 0;
    for n in 1.. {
        let mut copy = again(bench, first, n);
        let incoming = look_from(&mut copy, from);
        copy.cut_after(n);
        let answer = copy.take(incoming, &sides(), &mut on);
        copy.cut_after(0);
        if answer.is_ok() {
            break;
        }
        assert!(n < 200, "it never ends");
        if copy.halfway().is_none() {
            copy_gone(copy);
            continue;
        }
        cuts += 1;
        assert_eq!(copy.undo(), None);
        copy.put_back().unwrap();
        assert_eq!(state(bench, &copy), start, "cut at {n}");
        assert_eq!((copy.halfway(), copy.undo()), (None, undo), "cut at {n}");
        assert_eq!(loose(&copy), [], "cut at {n}");
        let incoming = look_from(&mut copy, from);
        copy.take(incoming, &sides(), &mut on).unwrap();
        assert_eq!(state(bench, &copy), end, "cut at {n}");
        copy_gone(copy);
    }
    assert!(cuts > 8, "{cuts}");
}

#[test]
fn a_putting_back_cut_at_any_step_ends_the_same() {
    let bench = sorts_bench("cut-put");
    let mut copy = bench.open("main");
    all_sorts(&bench, &copy);
    let before = state(&bench, &copy);
    take(&mut copy);
    write(&copy, "since.txt", b"since\n");
    write(&copy, "theirs.txt", b"theirs, and mine\n");
    let after = state(&bench, &copy);
    let first = closed(copy);
    put_back_cut(&bench, &first, &after, &before);

    let mut copy = again(&bench, &first, 1000);
    copy.put_back().unwrap();
    let forth = closed(copy);
    put_back_cut(&bench, &forth, &before, &after);
}

#[test]
fn a_putting_back_of_a_branch_cut_at_any_step_ends_the_same() {
    let bench = Bench::new("cut-put-branch", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let host = &bench.host;
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"published\n");
    done(publish(&mut copy, "Mine", new("fix"), &Access::Own));
    write(&copy, "mine.txt", b"mine\n");
    let before = state(&bench, &copy);
    host.change(
        "Theirs",
        &[("b.txt", Some(b"theirs\n")), ("c.txt", Some(b"c\n"))],
    );
    host.says(&["branch", "-q", "-D", "fix"]);
    let incoming = look_from(&mut copy, Some("main"));
    copy.take(incoming, &sides(), &mut on).unwrap();
    let after = state(&bench, &copy);
    let first = closed(copy);
    put_back_cut(&bench, &first, &after, &before);
    let mut copy = again(&bench, &first, 1000);
    copy.put_back().unwrap();
    assert_eq!(copy.branch(), "fix");
    let forth = closed(copy);
    put_back_cut(&bench, &forth, &before, &after);
}

/// A putting back, from `start` to `end`, is cut at each step: opened again it
/// ends the same. Asked again too, unless it was going forth: then the work is
/// put back as the person asks.
pub fn put_back_cut(bench: &Bench, first: &Path, start: &State, end: &State) {
    let mut cuts = 0;
    for n in 1.. {
        let mut over = false;
        for opened_again in [true, false] {
            let mut copy = again(bench, first, n);
            assert_eq!(state(bench, &copy), *start);
            let (undo, told) = (copy.undo(), loose(&copy).len());
            copy.cut_after(n);
            let answer = copy.put_back();
            copy.cut_after(0);
            if answer.is_ok() {
                assert_eq!(state(bench, &copy), *end);
                over = true;
                break;
            }
            let half = copy.halfway().is_some();
            if half {
                cuts += 1;
                assert_eq!(answer, Err(UNFINISHED), "cut at {n}");
            }
            if opened_again {
                let dir = closed(copy);
                copy = Copy::resume(&dir).unwrap();
            } else {
                copy.put_back().unwrap();
            }
            let what = format!("cut at {n}, {opened_again}");
            assert_eq!(copy.halfway(), None, "{what}");
            // Asked again, a going forth is undone as a taking in is; a
            // putting back goes on.
            let undone = half && !opened_again && undo == Some(Undo::Forth);
            let done = !undone && (half || !opened_again);
            let wanted = if done { end } else { start };
            assert_eq!(state(bench, &copy), *wanted, "{what}");
            assert_eq!(copy.undo() == undo, !done, "{what}");
            assert!(done || loose(&copy).len() == told, "{what}");
            if done {
                // And it goes the other way.
                copy.put_back().unwrap();
                assert_eq!(state(bench, &copy), *start, "{what}");
                assert_eq!(copy.undo(), undo, "{what}");
                assert_eq!(loose(&copy).len(), told, "{what}");
            }
            copy_gone(copy);
        }
        if over {
            break;
        }
    }
    assert!(cuts > 8, "{cuts}");
}

#[test]
fn halfway_with_the_branch_moved_the_work_is_put_back() {
    type Move = fn(&Bench, &Copy);
    let moves: [(&str, Move, bool); 4] = [
        (
            "a commit",
            |bench, copy| {
                by_hand(bench, copy, &["add", "a.txt"]);
                by_hand(bench, copy, &["commit", "-q", "-m", "Meanwhile"]);
            },
            true,
        ),
        (
            "a commit on no branch",
            |bench, copy| {
                by_hand(bench, copy, &["checkout", "-q", "--detach"]);
                by_hand(
                    bench,
                    copy,
                    &["commit", "-q", "--allow-empty", "-m", "Meanwhile"],
                );
            },
            true,
        ),
        (
            "a commit, then another branch",
            |bench, copy| {
                by_hand(
                    bench,
                    copy,
                    &["commit", "-q", "--allow-empty", "-m", "Meanwhile"],
                );
                by_hand(bench, copy, &["branch", "-q", "other", "HEAD~1"]);
                by_hand(bench, copy, &["symbolic-ref", "HEAD", "refs/heads/other"]);
            },
            false,
        ),
        (
            "another branch",
            |bench, copy| {
                by_hand(bench, copy, &["symbolic-ref", "HEAD", "refs/heads/other"]);
                by_hand(bench, copy, &["update-ref", "HEAD", "main"]);
            },
            false,
        ),
    ];
    for (what, moved, is_loose) in moves {
        let bench = Bench::new("moved-back", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
        let mut copy = bench.open("main");
        write(&copy, "a.txt", b"mine\n");
        let before = state(&bench, &copy);
        let changes: [(&str, Option<&[u8]>); 2] =
            [("b.txt", Some(b"theirs\n")), ("c.txt", Some(b"theirs\n"))];
        bench.host.change("Theirs", &changes);
        let incoming = look(&mut copy);
        copy.cut_after(5);
        let answer = copy.take(incoming, &sides(), &mut on);
        assert_eq!(answer.map(|_| ()), Err(UNFINISHED), "{what}");
        moved(&bench, &copy);
        let dir = closed(copy);
        let mut copy = Copy::resume(&dir).unwrap();
        assert_eq!(copy.halfway(), Some(Halfway::Moved), "{what}");
        assert_eq!(copy.finish_taking().map(|_| ()), Err(MOVED));
        assert_eq!(copy.clashes(), Err(MOVED));
        assert_eq!(copy.forget_aside(1), Err(MOVED));
        copy.put_back().unwrap();
        assert_eq!(
            state(&bench, &copy).files_and_index(),
            before.files_and_index(),
            "{what}"
        );
        assert_eq!(copy.halfway(), None);
        assert_eq!(loose(&copy).is_empty(), !is_loose, "{what}");
        // The commit made meanwhile has a name.
        let all = by_hand(&bench, &copy, &["log", "--all", "--format=%s"]);
        assert_eq!(
            all.contains("Meanwhile"),
            what != "another branch",
            "{what}: {all}"
        );
        assert!(!copy.unpublished().unwrap().is_empty());
        // And it all goes on.
        take(&mut copy);
        done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
        let told = |path: &str| bench.host.says(&["show", &format!("main:{path}")]);
        assert_eq!(
            (told("a.txt"), told("b.txt"), told("c.txt")),
            ("mine".into(), "theirs".into(), "theirs".into())
        );
    }
}

#[test]
fn halfway_with_new_work_it_is_kept_aside() {
    let bench = Bench::new("half-new", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    let theirs: Option<&[u8]> = Some(b"theirs\n");
    bench
        .host
        .change("Theirs", &[("b.txt", theirs), ("c.txt", theirs)]);
    let incoming = look(&mut copy);
    copy.cut_after(5);
    assert!(copy.take(incoming, &sides(), &mut on).is_err());
    write(&copy, "a.txt", b"mine, and more\n");
    write(&copy, "b.txt", b"written meanwhile\n");
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "a.txt") + &read(&copy, "b.txt"), "mine\nb\n");
    let number = loose(&copy)[0];
    assert_eq!(
        aside(&bench, &copy, &number.to_string(), "a.txt"),
        b"mine, and more\n"
    );
    let kept = shown(&copy, number);
    assert!(
        kept.contains(&("b.txt".into(), "written meanwhile\n".into())),
        "{kept:?}"
    );
}

#[test]
fn the_way_out_cut_too_loses_nothing() {
    // Halfway, then a commit by hand and more work, then the way out cut at
    // each step.
    for elsewhere in [false, true] {
        let bench = Bench::new("way-out", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
        let mut copy = bench.open("main");
        write(&copy, "a.txt", b"mine\n");
        let before = state(&bench, &copy);
        let theirs: Option<&[u8]> = Some(b"theirs\n");
        bench
            .host
            .change("Theirs", &[("b.txt", theirs), ("c.txt", theirs)]);
        let incoming = look(&mut copy);
        copy.cut_after(5);
        assert!(copy.take(incoming, &sides(), &mut on).is_err());
        let git = |args: &[&str]| by_hand(&bench, &copy, args);
        git(&["commit", "-q", "--allow-empty", "-m", "Meanwhile"]);
        if elsewhere {
            git(&["branch", "-q", "other", "HEAD~1"]);
            git(&["symbolic-ref", "HEAD", "refs/heads/other"]);
        }
        write(&copy, "a.txt", b"mine, and more\n");
        let first = closed(copy);
        let mut cuts = 0;
        for n in 1.. {
            let mut copy = again(&bench, &first, n);
            copy.cut_after(n);
            let over = copy.put_back().is_ok();
            copy.cut_after(0);
            let dir = closed(copy);
            let mut copy = Copy::resume(&dir).unwrap();
            let what = format!("cut at {n}, {elsewhere}");
            if copy.halfway().is_some() {
                copy.put_back().unwrap();
            }
            assert_eq!(copy.halfway(), None, "{what}");
            assert!(n < 200, "it never ends");
            // What was written meanwhile is told, or still in its file.
            let kept = loose(&copy);
            let told =
                |k: &u32| shown(&copy, *k).contains(&("a.txt".into(), "mine, and more\n".into()));
            let here = read(&copy, "a.txt") == "mine, and more\n";
            assert!(here || kept.iter().any(told), "{what}: {kept:?}");
            let git = |args: &[&str]| by_hand(&bench, &copy, args);
            let all = git(&["log", "--all", "--format=%s"]);
            assert!(all.contains("Meanwhile"), "{what}: {all}");
            if over {
                assert_eq!(
                    state(&bench, &copy).files_and_index(),
                    before.files_and_index()
                );
            }
            copy_gone(copy);
            if over {
                break;
            }
            cuts += 1;
        }
        assert!(cuts > 8, "{cuts}");
    }
}

#[test]
fn a_cleaning_by_hand_takes_nothing_away() {
    let (bench, mut copy) = torn("cleaned");
    let clean = |copy: &Copy| {
        by_hand(&bench, copy, &["reflog", "expire", "--expire=now", "--all"]);
        by_hand(&bench, copy, &["gc", "-q", "--prune=now"]);
    };
    let taken = state(&bench, &copy);
    let kinds = left(&mut copy);
    clean(&copy);
    assert_eq!(left(&mut copy), kinds);
    copy.put_back().unwrap();
    clean(&copy);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), taken);
    clean(&copy);
    assert_eq!(left(&mut copy), kinds);
    copy.choose("lines.crlf".as_ref(), Side::Mine).unwrap();
    // Halfway too: ended, or taken back.
    copy.cut_after(5);
    assert_eq!(copy.put_back(), Err(UNFINISHED));
    clean(&copy);
    let half = bench.place.0.join("half");
    copy_folder(copy.dir(), &half);
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "lines.crlf"), "mine\n");
    let mut copy = Copy::resume(&half).unwrap();
    assert_eq!(copy.halfway(), None);
    assert_eq!(read(&copy, "lines.crlf"), "mine\n");
    copy.put_back().unwrap();
    assert_eq!(left(&mut copy).len(), 6);
}

#[test]
fn a_lock_left_by_a_power_cut_does_not_stop_it_for_ever() {
    let bench = Bench::new("old-lock", &[("a.txt", b"a\n")]);
    let mut copy = bench.open("main");
    bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    let incoming = look(&mut copy);
    copy.cut_after(3);
    assert!(copy.take(incoming, &sides(), &mut on).is_err());
    let lock = copy.dir().join("vyron-git/refs/heads/main.lock");
    std::fs::write(&lock, "").unwrap();
    // Just made, it can be of a command that runs.
    let dir = closed(copy);
    let mut copy = Copy::resume(&dir).unwrap();
    assert_eq!(copy.finish_taking(), Err(UNFINISHED));
    assert!(lock.exists());
    super::killed::grow_old(&lock);
    copy.finish_taking().unwrap();
    assert!(!lock.exists());
    assert_eq!(read(&copy, "a.txt"), "theirs\n");
}

#[test]
fn a_place_taken_since_stops_the_putting_back() {
    let bench = Bench::new("back-way", &[("a.txt", b"a\n"), (".gitignore", b"*.log\n")]);
    let mut copy = bench.open("main");
    bench.host.change("Theirs", &[("a.txt", None)]);
    take(&mut copy);
    std::fs::create_dir(copy.folder().join("a.txt")).unwrap();
    write(&copy, "a.txt/debug.log", b"private\n");
    let before = state(&bench, &copy);
    assert_eq!(copy.put_back(), Err(Fault::InTheWay("a.txt".into())));
    assert_eq!(state(&bench, &copy), before);
    assert_eq!((copy.halfway(), copy.undo()), (None, Some(Undo::Before)));
    std::fs::remove_dir_all(copy.folder().join("a.txt")).unwrap();
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "a.txt"), "a\n");
}

#[test]
fn nothing_is_asked_of_the_host_after_the_look() {
    let (bench, mut copy) = torn("no-host");
    std::fs::rename(bench.host.bare(), bench.host.home.0.join("away")).unwrap();
    assert_eq!(left(&mut copy).len(), 7);
    copy.choose("image.bin".as_ref(), Side::Online).unwrap();
    copy.choose("lines.crlf".as_ref(), Side::Mine).unwrap();
    copy.put_back().unwrap();
    assert_eq!(copy.kept_aside().unwrap().len(), 1);
    copy.put_back().unwrap();
    assert_eq!(left(&mut copy).len(), 5);
    std::fs::rename(bench.host.home.0.join("away"), bench.host.bare()).unwrap();
    assert_eq!(copy.look(None, &Access::Own, &mut on), Ok(Look::Nothing));
}

#[test]
fn a_going_forth_cut_is_undone_even_when_that_is_cut_too() {
    let bench = Bench::new("forth-cut", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    bench.host.change(
        "Theirs",
        &[("b.txt", Some(b"theirs\n")), ("c.txt", Some(b"c\n"))],
    );
    take(&mut copy);
    let after = state(&bench, &copy);
    copy.put_back().unwrap();
    let before = state(&bench, &copy);
    copy.cut_after(5);
    assert_eq!(copy.put_back(), Err(UNFINISHED));
    copy.cut_after(0);
    let first = closed(copy);
    // Not opened again as it is: that would end it.
    for n in 1.. {
        let dir = bench.place.0.join(format!("half-{n}"));
        copy_folder(&first, &dir);
        // Another Git uses the index: it stays cut.
        let lock = dir.join("vyron-git/index.lock");
        std::fs::write(&lock, "").unwrap();
        let mut copy = Copy::resume(&dir).unwrap();
        trust::distrust(&copy.folder());
        assert_eq!(copy.halfway(), Some(Halfway::Unfinished));
        assert_eq!(copy.put_back(), Err(UNFINISHED));
        std::fs::remove_file(&lock).unwrap();
        copy.cut_after(n);
        let ended = copy.put_back().is_ok();
        copy.cut_after(0);
        if !ended {
            copy.put_back().unwrap();
        }
        assert_eq!(state(&bench, &copy), before, "cut at {n}");
        assert_eq!(copy.undo(), Some(Undo::Forth), "cut at {n}");
        assert_eq!(loose(&copy), [] as [u32; 0], "cut at {n}");
        copy.put_back().unwrap();
        assert_eq!(state(&bench, &copy), after, "cut at {n}");
        copy_gone(copy);
        if ended {
            assert!(n > 8, "{n}");
            break;
        }
    }
}

#[test]
fn a_file_ignored_there_is_not_deleted_by_a_putting_back() {
    // It was ignored, and the rule goes with what others did.
    let start: [(&str, &[u8]); 2] = [(".gitignore", b"*.env\n"), ("a.txt", b"a\n")];
    let bench = Bench::new("uncovered", &start);
    let mut copy = bench.open("main");
    write(&copy, "in/local.env", b"private\n");
    #[cfg(unix)]
    write(&copy, ":(odd) [n]*é.env", b"odd\n");
    write(&copy, "a.txt", b"mine\n");
    let before = state(&bench, &copy);
    bench.host.change("Theirs", &[(".gitignore", Some(b"\n"))]);
    take(&mut copy);
    let file = Path::new("in/local.env");
    assert!(names(&copy.changed().unwrap()).contains(&file.into()));
    // The person never saw it as a change.
    assert!(copy.unticked().contains(&file.into()));
    let after = state(&bench, &copy);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), before);
    // Nothing of it is only aside.
    assert_eq!(loose(&copy), [] as [u32; 0]);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), after);
    write(&copy, "since.txt", b"since\n");
    let after = state(&bench, &copy);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), before);
    let since = ("since.txt".into(), "since\n".into());
    assert!(shown(&copy, loose(&copy)[0]).contains(&since));
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), after);

    // The person has it ignored after, and goes back and forth.
    let bench = Bench::new("covered-since", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    bench.host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    write(&copy, ".gitignore", b"*.env\n");
    write(&copy, "local.env", b"private\n");
    let after = state(&bench, &copy);
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "local.env"), "private\n");
    assert_eq!(copy.unticked(), [Path::new("local.env")]);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), after);
    // Cut, it stays as well.
    let first = closed(copy);
    for n in 1.. {
        let mut copy = again(&bench, &first, n);
        copy.put_back().unwrap();
        copy.cut_after(n);
        let ended = copy.put_back().is_ok();
        let copy = Copy::resume(&closed(copy)).unwrap();
        assert_eq!(read(&copy, "local.env"), "private\n", "cut at {n}");
        copy_gone(copy);
        if ended {
            break;
        }
    }
}

#[test]
fn what_another_program_wrote_meanwhile_is_told_once_put_back() {
    let bench = Bench::new("other-told", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    bench.host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);
    let incoming = look(&mut copy);
    let file = copy.folder().join("b.txt");
    copy.take(incoming, &sides(), &mut |p| {
        if p.step == Step::Writing {
            std::fs::write(&file, "another program\n").unwrap();
        }
        true
    })
    .unwrap();
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "b.txt"), "b\n");
    let wanted = [("b.txt".into(), "another program\n".into())];
    assert_eq!(shown(&copy, loose(&copy)[0]), wanted);
}
