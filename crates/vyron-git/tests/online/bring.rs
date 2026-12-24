//! Bringing more files in a light copy: some, or all of them.

use super::back::closed;
use super::parts::*;
use super::take::{clashes, copy_folder, copy_gone, read, state, take};
use super::*;
use vyron_git::Repo;
use vyron_git::online::parts::NOT_HERE;
use vyron_git::online::{Brought, ClashKind, History, Undo, Wanted};

pub fn folder(name: &str) -> Wanted {
    Wanted::Folder(name.into())
}

pub fn file(name: &str) -> Wanted {
    Wanted::Files(vec![name.into()])
}

pub fn bring(copy: &mut Copy, wanted: &[Wanted]) -> Brought {
    copy.bring(wanted, &Access::Own, &mut on).unwrap()
}

fn here(copy: &Copy, path: &str) -> bool {
    is_there(copy, path) && !copy.away().unwrap().contains(&path.into())
}

fn meta(copy: &Copy) -> String {
    std::fs::read_to_string(copy.dir().join("online.toml")).unwrap()
}

/// Every file that is here has the text of the host, those of a rule apart.
fn whole(bench: &Bench, copy: &Copy) {
    let tree = tree(bench, "main");
    for path in files_of(&copy.folder()) {
        let name = path.strip_prefix(copy.folder()).unwrap().to_str().unwrap();
        let name = name.replace('\\', "/");
        if name == ".git" || !tree.contains_key(&name) || name == "tools/link" {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let there = bench.host.says(&["show", &format!("main:{name}")]);
        assert_eq!(text.replace("\r\n", "\n").trim_end(), there, "{name}");
    }
}

#[test]
fn what_is_brought_is_published_and_nothing_else() {
    let bench = large("brought");
    let mut copy = light(&bench, &["app"]);
    let brought = bring(&mut copy, &[folder("lib"), file("tools/run.sh")]);
    assert_eq!(brought.files.len(), 7);
    assert_eq!((brought.kept.len(), brought.not_held.len()), (0, 0));
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(copy.unseen().unwrap(), [] as [PathBuf; 0]);
    assert_eq!(by_hand(&bench, &copy, &["status", "--short"]), "");
    assert!(here(&copy, "lib/core/1.txt") && here(&copy, "tools/run.sh"));
    assert!(here(&copy, "lib/core/__init__.py") && !is_there(&copy, "tools/1.txt"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = copy.folder().join("tools/run.sh").metadata().unwrap();
        assert_ne!(meta.permissions().mode() & 0o100, 0);
    }
    whole(&bench, &copy);
    // Asked again, there is nothing to do.
    assert_eq!(bring(&mut copy, &[folder("lib")]), Brought::default());

    let change = |copy: &Copy, n: usize| {
        write(copy, "lib/core/1.txt", &format!("changed {n}\n"));
        std::fs::remove_file(copy.folder().join(format!("lib/core/{n}.txt"))).unwrap();
        write(copy, &format!("lib/core/new{n}.txt"), "new\n");
        write(copy, "tools/run.sh", &format!("#!/bin/sh\necho {n}\n"));
        let all = [
            "lib/core/1.txt".to_owned(),
            format!("lib/core/{n}.txt"),
            format!("lib/core/new{n}.txt"),
            "tools/run.sh".to_owned(),
        ];
        all.to_vec()
    };
    let round = |copy: &mut Copy, n: usize, target: Target| {
        let was = bench.host.says(&["rev-parse", copy.branch()]);
        let mut expected = change(copy, n);
        expected.sort();
        let sent = done(publish(copy, "More", target, &Access::Own));
        assert_eq!(differ(&bench, &was, &sent.branch), expected);
        assert_eq!(copy.changed().unwrap(), []);
        bench.host.says(&["fsck", "--full", "--strict"]);
    };
    round(&mut copy, 2, Target::Current);
    // After an update from others.
    let theirs: [(&str, Option<&[u8]>); 3] = [
        ("docs/1.txt", Some(b"theirs\n")),
        ("docs/2.txt", None),
        ("app/1.txt", Some(b"theirs\n")),
    ];
    bench.host.git(&["pull", "-q", "../app.git", "main"]);
    bench.host.change("Theirs", &theirs);
    let taken = take(&mut copy);
    assert_eq!(taken.files, [PathBuf::from("app/1.txt")]);
    round(&mut copy, 3, Target::Current);
    // All committed by hand.
    let was = bench.host.says(&["rev-parse", "main"]);
    let expected = change(&copy, 4);
    by_hand(&bench, &copy, &["add", "-A"]);
    by_hand(&bench, &copy, &["commit", "-q", "-m", "By hand"]);
    write(&copy, "app/2.txt", "too\n");
    let sent = done(publish(&mut copy, "With it", new("hand"), &Access::Own));
    assert_eq!(
        differ(&bench, &was, &sent.branch),
        [vec!["app/2.txt".to_owned()], expected].concat()
    );
    // And with everything here.
    copy.bring_all(&Access::Own, &mut on).unwrap();
    assert!(!copy.is_light());
    round(&mut copy, 5, Target::Current);
}

#[test]
fn a_file_brought_alone_can_be_deleted_and_published() {
    let bench = large("alone");
    let start = bench.host.says(&["rev-parse", "main"]);
    let mut copy = light(&bench, &["app"]);
    bring(&mut copy, &[file("docs/1.txt"), file("docs/__init__.py")]);
    assert!(meta(&copy).contains("docs/1.txt"));
    for path in ["docs/1.txt", "docs/__init__.py"] {
        std::fs::remove_file(copy.folder().join(path)).unwrap();
    }
    done(publish(&mut copy, "Less", Target::Current, &Access::Own));
    let gone = ["docs/1.txt", "docs/__init__.py"];
    assert_eq!(differ(&bench, &start, "main"), gone);
    assert_eq!(copy.changed().unwrap(), []);
}

#[test]
fn what_is_compared_is_published() {
    let bench = large("compared");
    let start = bench.host.says(&["rev-parse", "main"]);
    let mut copy = light(&bench, &["app"]);
    write(&copy, "docs/1.txt", "a program\n");
    // The rest of its folder comes: that one was not asked for by its name.
    let brought = bring(&mut copy, &[folder("docs")]);
    assert_eq!(brought.kept, [PathBuf::from("docs/1.txt")]);
    assert!(here(&copy, "docs/2.txt"));
    let unseen = |path: &str| (path.to_owned(), Some(Why::Unseen));
    assert_eq!(blocked(&copy), [unseen("docs/1.txt")]);

    // Both versions, and what is on the disk stays.
    let brought = bring(&mut copy, &[file("docs/1.txt")]);
    assert_eq!(brought.kept, [PathBuf::from("docs/1.txt")]);
    assert_eq!(read(&copy, "docs/1.txt"), "a program\n");
    assert_eq!(blocked(&copy), [("docs/1.txt".to_owned(), None)]);
    let review = copy.review(&["docs/1.txt".into()], &[], "Mine", new("mine"));
    let review = review.unwrap();
    let content = |id: &Option<String>| copy.content(id.as_ref().unwrap()).unwrap();
    assert_eq!(content(&review.files()[0].before), b"docs 1\n");
    assert_eq!(content(&review.files()[0].after), b"a program\n");
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    assert_eq!(differ(&bench, &start, "mine"), ["docs/1.txt"]);

    // Taken out by hand, and not on the disk: it comes back.
    for commit in [false, true] {
        for path in ["tools/2.txt", "tools/__init__.py"] {
            let dir = Folder::new("one");
            let mut copy = light_in(&bench, &dir, &["app"]);
            let out = ["update-index", "--force-remove", path];
            by_hand(&bench, &copy, &out);
            if commit {
                by_hand(&bench, &copy, &["commit", "-q", "-m", "Out"]);
            }
            assert_eq!(refused(&copy), Fault::Blocked(path.into(), Why::Unseen));
            let brought = bring(&mut copy, &[file(path)]);
            assert_eq!(brought.files, [PathBuf::from(path)]);
            assert!(here(&copy, path));
            whole(&bench, &copy);
            if commit {
                // It leaves after the commit that took it out: nothing is
                // deleted any more.
                assert_eq!(blocked(&copy), [(path.to_owned(), None)]);
                let branch = format!("back{}", path.len());
                done(publish(&mut copy, "Back", new(&branch), &Access::Own));
                assert_eq!(differ(&bench, &start, &branch), [] as [String; 0]);
            } else {
                assert_eq!(copy.changed().unwrap(), []);
            }
        }
    }
}

#[test]
fn a_download_ends_the_undo() {
    let bench = large("ends-undo");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "app/2.txt", "mine\n");
    let start = state(&bench, &copy);
    let changes: [(&str, Option<&[u8]>); 2] = [
        ("app/1.txt", Some(b"theirs\n")),
        ("docs/1.txt", Some(b"theirs\n")),
    ];
    bench.host.change("Theirs", &changes);
    let first = take(&mut copy);
    assert_eq!(first.files, [PathBuf::from("app/1.txt")]);
    let after = state(&bench, &copy);
    // Undone and done again, as in a whole copy.
    assert_eq!(copy.undo(), Some(Undo::Before));
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), start);
    assert_eq!(copy.undo(), Some(Undo::Forth));
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), after);

    // What brings nothing takes nothing away.
    assert_eq!(bring(&mut copy, &[folder("app")]), Brought::default());
    assert!(copy.undo().is_some());
    bring(&mut copy, &[folder("docs")]);
    assert!(copy.undo().is_none());
    assert_eq!(read(&copy, "docs/1.txt"), "theirs\n");
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert!(copy.undo().is_none() && here(&copy, "docs/2.txt"));
    assert_eq!(blocked(&copy), [("app/2.txt".to_owned(), None)]);
}

#[test]
fn a_download_waits_for_the_conflicts() {
    let bench = large("conflicts");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "app/1.txt", "mine\n");
    bench
        .host
        .change("Theirs", &[("app/1.txt", Some(b"theirs\n"))]);
    let taken = take(&mut copy);
    assert_eq!(clashes(&taken), [("app/1.txt", ClashKind::Lines)]);
    let before = state(&bench, &copy);
    let no = copy.bring(&[folder("docs")], &Access::Own, &mut on);
    let conflict = Err(Fault::Blocked("app/1.txt".into(), Why::Conflict));
    assert_eq!(no, conflict);
    assert_eq!(state(&bench, &copy), before);
    assert!(copy.undo().is_some());
    // Said before the wait: nothing is asked of the host.
    {
        let _alone = Unplugged::new(&bench);
        let no = copy.download(&[folder("docs")], &Access::Own, &mut on);
        assert_eq!(no.map(|()| Brought::default()), conflict);
        let no = copy.download_all(&Access::Own, &mut on);
        assert_eq!(no.map(|()| Brought::default()), conflict);
    }
    write(&copy, "app/1.txt", "both\n");
    by_hand(&bench, &copy, &["add", "app/1.txt"]);
    bring(&mut copy, &[folder("docs")]);
    assert!(here(&copy, "docs/1.txt"));
    assert_eq!(blocked(&copy), [("app/1.txt".to_owned(), None)]);
}

#[test]
fn a_download_cut_leaves_no_half_file() {
    let bench = large("cut");
    let copy = light(&bench, &["app"]);
    write(&copy, "app/1.txt", "mine\n");
    write(&copy, "docs/3.txt", "a program\n");
    by_hand(
        &bench,
        &copy,
        &["update-index", "--force-remove", "tools/2.txt"],
    );
    let first = closed(copy);
    let wanted = [folder("docs"), file("tools/1.txt"), file("tools/2.txt")];
    let mine = ("app/1.txt".to_owned(), None);
    let other = ("docs/3.txt".to_owned(), Some(Why::Unseen));
    let again = |n: u32| {
        let dir = bench.place.0.join(format!("cut-{n}"));
        copy_folder(&first, &dir);
        let copy = Copy::resume(&dir).unwrap();
        trust::distrust(&copy.folder());
        copy
    };
    let mut copy = again(0);
    bring(&mut copy, &wanted);
    let end = state(&bench, &copy);
    assert_eq!(blocked(&copy), [mine.clone(), other.clone()]);
    copy_gone(copy);
    let mut cuts = 0;
    for n in 1.. {
        let mut copy = again(n);
        copy.cut_after(n);
        let answer = copy.bring(&wanted, &Access::Own, &mut on);
        copy.cut_after(0);
        if answer.is_ok() {
            assert_eq!(state(&bench, &copy), end);
            copy_gone(copy);
            break;
        }
        cuts += 1;
        whole_but(&copy);
        let dir = copy.dir().to_path_buf();
        drop(copy);
        let mut copy = Copy::resume(&dir).unwrap();
        whole_but(&copy);
        // Nothing passes for a file the person deleted.
        for (path, why) in blocked(&copy) {
            let known = [mine.clone(), other.clone()].contains(&(path.clone(), why));
            let out = path == "tools/2.txt" && why == Some(Why::Unseen);
            assert!(known || out, "{path} {why:?}, cut at {n}");
        }
        assert!(!copy.dir().join("vyron-git/arriving").exists());
        bring(&mut copy, &wanted);
        assert_eq!(state(&bench, &copy), end, "cut at {n}");
        copy_gone(copy);
    }
    assert!(cuts >= 4, "{cuts}");
}

/// The same as [`whole`], the work of the person apart.
fn whole_but(copy: &Copy) {
    assert_eq!(read(copy, "app/1.txt"), "mine\n");
    assert_eq!(read(copy, "docs/3.txt"), "a program\n");
    for (path, text) in [
        ("docs/1.txt", "docs 1\n"),
        ("docs/2.txt", "docs 2\n"),
        ("docs/__init__.py", ""),
        ("tools/1.txt", "tools 1\n"),
        ("tools/2.txt", "tools 2\n"),
    ] {
        if is_there(copy, path) {
            assert_eq!(read(copy, path), text, "{path}");
        }
    }
}

#[test]
fn a_file_the_download_wrote_is_ended_at_the_opening() {
    let bench = large("ended");
    let mut copy = light(&bench, &["app"]);
    // As when it was cut before the marks went, or as a merge leaves them:
    // the very bytes, and those a rule gives.
    write(&copy, "docs/1.txt", "docs 1\n");
    bench
        .host
        .change("A guide", &[("docs/guide.md", Some(b"one\ntwo\n"))]);
    take(&mut copy);
    write(&copy, "docs/guide.md", "one\r\ntwo\r\n");
    write(&copy, "docs/2.txt", "other bytes\n");
    let away = copy.away().unwrap().len();
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert_eq!(copy.unseen().unwrap(), [PathBuf::from("docs/2.txt")]);
    assert_eq!(copy.away().unwrap().len(), away);
    let text = meta(&copy);
    assert!(text.contains("docs/1.txt") && text.contains("docs/guide.md"));
    assert!(!text.contains("docs/2.txt"));
    assert_eq!(
        blocked(&copy),
        [("docs/2.txt".to_owned(), Some(Why::Unseen))]
    );
    // A file as any other: its content is in Git.
    let id = by_hand(&bench, &copy, &["rev-parse", "HEAD:docs/1.txt"]);
    assert_eq!(copy.content(&id), Ok(b"docs 1\n".to_vec()));
    bench.host.says(&["fsck"]);
}

#[test]
fn a_file_is_ended_at_the_opening_when_git_finds_the_texts() {
    let bench = large("ended-texts");
    let rules: &[u8] = b"* text=auto\n";
    bench
        .host
        .change("Rules", &[(".gitattributes", Some(rules))]);
    let copy = light(&bench, &["app"]);
    write(&copy, "docs/1.txt", "docs 1\n");
    // Its lines end as on Windows: for Git, it is the same text.
    write(&copy, "docs/2.txt", "docs 2\r\n");
    write(&copy, "docs/3.txt", "other bytes\n");
    let unseen = [("docs/3.txt".to_owned(), Some(Why::Unseen))];
    assert_eq!(blocked(&copy), unseen);
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert_eq!(copy.unseen().unwrap(), [PathBuf::from("docs/3.txt")]);
    assert_eq!(blocked(&copy), unseen);
    assert_eq!(by_hand(&bench, &copy, &["status", "--short"]), "");
}

#[test]
fn the_marks_of_the_person_stay() {
    let bench = large("own-marks");
    let copy = light(&bench, &["app"]);
    let hide = |copy: &Copy, path: &str| {
        by_hand(&bench, copy, &["update-index", "--skip-worktree", path]);
    };
    // They will change it, and do not want it told.
    hide(&copy, "app/1.txt");
    hide(&copy, "README.md");
    // As a merge leaves one that is away: that mark goes.
    write(&copy, "docs/1.txt", "docs 1\n");
    let marks = |copy: &Copy| {
        let all = by_hand(&bench, copy, &["ls-files", "-t"]);
        let there = |path: &&str| is_there(copy, path);
        let marked = all.lines().filter_map(|l| l.strip_prefix("S "));
        let marked = marked.filter(there).map(str::to_owned);
        marked.collect::<Vec<_>>()
    };
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert_eq!(marks(&copy), ["README.md", "app/1.txt"]);

    // Nor does a download that was cut take them for its own.
    let first = closed(copy);
    let mut cuts = 0;
    for n in 1.. {
        let dir = bench.place.0.join(format!("marks-{n}"));
        copy_folder(&first, &dir);
        let mut copy = Copy::resume(&dir).unwrap();
        copy.cut_after(n);
        let wanted = [folder("docs"), folder("lib")];
        let answer = copy.bring(&wanted, &Access::Own, &mut on);
        copy.cut_after(0);
        let copy = Copy::resume(&closed(copy)).unwrap();
        assert_eq!(marks(&copy), ["README.md", "app/1.txt"], "cut at {n}");
        assert_eq!(blocked(&copy), [], "cut at {n}");
        copy_gone(copy);
        if answer.is_ok() {
            break;
        }
        cuts += 1;
    }
    assert!(cuts >= 4, "{cuts}");
}

#[test]
fn a_file_already_there_is_kept() {
    let bench = large("kept");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "tools", "a file of the person\n");
    write(&copy, "docs/1.txt", "mine\n");
    write(&copy, "data/2.txt/inside", "a folder\n");
    let wanted = [folder("docs"), folder("tools"), folder("data")];
    let brought = bring(&mut copy, &wanted);
    let kept: Vec<PathBuf> = ["data/2.txt", "docs/1.txt", "tools"]
        .map(PathBuf::from)
        .into();
    assert_eq!(brought.kept, kept);
    assert_eq!(read(&copy, "tools"), "a file of the person\n");
    assert_eq!(read(&copy, "docs/1.txt"), "mine\n");
    assert_eq!(read(&copy, "data/2.txt/inside"), "a folder\n");
    assert!(here(&copy, "docs/2.txt") && here(&copy, "data/1.txt"));
    // They still have their marks: nothing is told as deleted.
    let told = blocked(&copy);
    assert!(told.iter().all(|(_, why)| why.is_some()), "{told:?}");
    assert_eq!(told.len(), 3);
    // Once out of the way, the rest comes.
    std::fs::remove_file(copy.folder().join("tools")).unwrap();
    let brought = bring(&mut copy, &[folder("tools")]);
    assert_eq!(brought.files.len(), 8);
    assert!(here(&copy, "tools/1.txt"));

    #[cfg(unix)]
    {
        let bench = large("kept-link");
        let mut copy = light(&bench, &["app"]);
        let outside = Folder::new("outside");
        std::os::unix::fs::symlink(&outside.0, copy.folder().join("docs")).unwrap();
        let brought = bring(&mut copy, &[folder("docs"), file("tools/link")]);
        assert_eq!(brought.kept, [PathBuf::from("docs")]);
        assert_eq!(files_of(&outside.0), [outside.0.join("no-config")]);
        let link = copy.folder().join("tools/link");
        assert_eq!(std::fs::read_link(link).unwrap(), Path::new("run.sh"));
        assert_eq!(copy.changed().unwrap().len(), 1);
    }
}

#[test]
fn a_stopped_or_failed_download_changes_nothing() {
    let bench = large("stopped");
    let mut copy = light(&bench, &["app"]);
    let start = state(&bench, &copy);
    let text = meta(&copy);
    let no = copy.bring(&[folder("docs")], &Access::Own, &mut |_| false);
    assert_eq!(no, Err(Fault::Cancelled));
    {
        let _alone = Unplugged::new(&bench);
        assert!(
            copy.bring(&[folder("docs")], &Access::Own, &mut on)
                .is_err()
        );
        assert!(copy.bring_all(&Access::Own, &mut on).is_err());
    }
    assert_eq!(state(&bench, &copy), start);
    assert_eq!(meta(&copy), text);
    // What came before the rest asks nothing.
    copy.download(&[folder("docs")], &Access::Own, &mut on)
        .unwrap();
    assert_eq!(state(&bench, &copy), start);
    let _alone = Unplugged::new(&bench);
    bring(&mut copy, &[folder("docs")]);
    assert!(here(&copy, "docs/1.txt"));
    assert!(matches!(
        copy.bring(&[folder("../app")], &Access::Own, &mut on),
        Err(Fault::BadName(_))
    ));
}

#[test]
fn stopped_while_it_writes_what_is_there_stays() {
    let bench = large("many");
    let many: Vec<String> = (0..2_100).map(|n| format!("many/{n}")).collect();
    let files: Vec<(&str, Option<&[u8]>)> = many
        .iter()
        .map(|name| (name.as_str(), Some(name.as_bytes())))
        .collect();
    bench.host.change("Many", &files);
    let mut copy = light(&bench, &["app"]);
    let here = |copy: &Copy| files_of(&copy.folder().join("many")).len();
    // One moment after the other: while a part is written, and between two.
    let (mut last, mut stops) = (0, 0);
    loop {
        let mut seen = 0;
        let mut told = 0;
        let answer = copy.bring(&[folder("many")], &Access::Own, &mut |p| {
            assert!(p.percent.is_none_or(|n| n <= 100));
            if p.step == Step::Writing {
                assert!(p.percent.unwrap_or(0) >= told, "{told} then {p:?}");
                told = p.percent.unwrap_or(0);
                seen += 1;
            }
            seen < 3 + stops * 40
        });
        assert_eq!(copy.changed().unwrap(), []);
        assert_eq!(copy.unseen().unwrap(), [] as [PathBuf; 0]);
        if let Ok(brought) = answer {
            assert_eq!(brought.files.len() + last, many.len());
            break;
        }
        assert_eq!(answer, Err(Fault::Cancelled));
        let now = if is_there(&copy, "many") {
            here(&copy)
        } else {
            0
        };
        assert!(now >= last && now < many.len());
        let away = copy.away().unwrap();
        let away = away.iter().filter(|path| path.starts_with("many"));
        assert_eq!(away.count() + now, many.len());
        last = now;
        stops += 1;
    }
    assert!(stops > 0 && last > 0, "{stops} {last}");
    assert_eq!(here(&copy), many.len());
    whole(&bench, &light_in(&bench, &Folder::new("other"), &["app"]));
}

#[test]
fn download_everything_makes_an_ordinary_copy() {
    let bench = large("everything");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "app/1.txt", "mine\n");
    std::fs::remove_file(copy.folder().join("app/2.txt")).unwrap();
    // A version the copy was at before: Git still looks at its files.
    bench
        .host
        .change("Theirs", &[("docs/1.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    let brought = copy.bring_all(&Access::Own, &mut on).unwrap();
    assert!(brought.kept.is_empty() && brought.not_held.is_empty());
    assert!(!copy.is_light());
    let text = meta(&copy);
    assert!(text.contains("version = 1") && !text.contains("parts"));
    let config = std::fs::read_to_string(copy.dir().join("vyron-git/config"));
    assert!(!config.unwrap().contains(NOT_HERE));
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert!(!copy.is_light());
    assert_eq!(copy.away().unwrap(), [] as [PathBuf; 0]);
    let mine = [("app/1.txt", None), ("app/2.txt", None)];
    let mine = mine.map(|(path, why): (&str, _)| (path.to_owned(), why));
    assert_eq!(blocked(&copy), mine);
    assert!(!by_hand(&bench, &copy, &["ls-files", "-t"]).contains("S "));
    let status = by_hand(&bench, &copy, &["status", "--short"]);
    assert_eq!(
        status,
        "M app/1.txt\n D app/2.txt"
            .to_owned()
            .replacen('M', " M", 1)
    );
    by_hand(&bench, &copy, &["fsck", "--full"]);
    by_hand(&bench, &copy, &["blame", "docs/1.txt"]);
    assert_eq!(missing(&bench, &copy), [] as [String; 0]);
    let _alone = Unplugged::new(&bench);
    by_hand(&bench, &copy, &["gc", "-q"]);
}

#[test]
fn everything_waits_for_what_is_in_the_way() {
    let bench = large("in-way");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "docs", "a file\n");
    let brought = copy.bring_all(&Access::Own, &mut on).unwrap();
    assert_eq!(brought.kept, [PathBuf::from("docs")]);
    assert!(copy.is_light() && here(&copy, "tools/1.txt"));
    assert_eq!(blocked(&copy), [("docs".to_owned(), Some(Why::Name))]);
    std::fs::remove_file(copy.folder().join("docs")).unwrap();
    copy.bring_all(&Access::Own, &mut on).unwrap();
    assert!(!copy.is_light());
    assert_eq!(copy.changed().unwrap(), []);
    whole(&bench, &copy);
}

#[test]
fn history_comes_without_contents() {
    let bench = large("past");
    for n in 1..4 {
        let text = format!("{n}\n");
        let change: [(&str, Option<&[u8]>); 2] = [
            ("docs/1.txt", Some(text.as_bytes())),
            ("app/1.txt", Some(text.as_bytes())),
        ];
        bench.host.change("More", &change);
    }
    let moved: [(&str, Option<&[u8]>); 2] = [
        ("assets/1.txt", None),
        ("assets/other.txt", Some(b"assets 1\nand more\n")),
    ];
    bench.host.change("Moved", &moved);
    let mut copy = light(&bench, &["app"]);
    let start = state(&bench, &copy);
    let away = copy.away().unwrap();
    let whole = copy.bring_history(&Access::Own, &mut on);
    assert_eq!(whole, Ok(History::Whole));
    assert!(copy.has_history().unwrap());
    assert_eq!(state(&bench, &copy), start);
    assert_eq!(copy.away().unwrap(), away);
    assert_eq!(copy.changed().unwrap(), []);
    // Who changed what, without a content: that is how often a file changes.
    let _alone = Unplugged::new(&bench);
    let args = ["log", "--format=", "--name-only", "--no-renames"];
    let log = by_hand(&bench, &copy, &args);
    assert_eq!(log.lines().filter(|l| *l == "app/1.txt").count(), 4);
    let old = by_hand(&bench, &copy, &["rev-parse", "HEAD~3:docs/1.txt"]);
    assert_eq!(copy.content(&old), Err(Fault::Away));
    // The same for the tools of VYRON; the files of a commit are all told,
    // even where Git would read them to know a new name.
    trust::trust(&copy.folder());
    let repo = Repo::discover(&copy.folder()).unwrap();
    assert_eq!(repo.churn(3650).get(Path::new("app/1.txt")), Some(&4));
    let commits = repo.history(100, false).unwrap();
    let moved = commits.iter().find(|c| c.subject == "Moved").unwrap();
    let moved = repo.commit_files(moved);
    let gone = ('D', PathBuf::from("assets/1.txt"));
    assert!(moved.contains(&gone) && moved.len() == 2, "{moved:?}");
    trust::distrust(&copy.folder());
    drop(_alone);
    copy.bring_all(&Access::Own, &mut on).unwrap();
    assert!(!copy.is_light());
    by_hand(&bench, &copy, &["fsck", "--full"]);
    assert_eq!(copy.content(&old), Ok(b"1\n".to_vec()));
    let blame = by_hand(&bench, &copy, &["blame", "-s", "docs/1.txt"]);
    assert!(blame.ends_with(") 3"), "{blame}");
}

#[test]
fn a_removal_sees_unseen_files() {
    let bench = large("removal");
    let mut trash = |dir: &Path| panic!("to the Trash: {}", dir.display());
    let copy = light(&bench, &["app"]);
    // Many files are marked, and none of them is work.
    let work = copy.all_unpublished().unwrap();
    assert!(work.is_empty(), "{work:?}");
    write(&copy, "docs/1.txt", "a program\n");
    write(&copy, "docs/2.txt", "docs 2\n");
    let work = copy.unpublished().unwrap();
    assert_eq!(work.files, [PathBuf::from("docs/1.txt")]);
    assert_eq!(work.hidden, [] as [PathBuf; 0]);
    let dir = copy.dir().to_path_buf();
    assert!(copy.remove(None, true, &mut trash).is_err());
    assert!(dir.join("app/docs/1.txt").exists());

    // Those the person marked otherwise are still told.
    let copy = Copy::resume(&dir).unwrap();
    std::fs::remove_file(copy.folder().join("docs/1.txt")).unwrap();
    write(&copy, "app/1.txt", "mine\n");
    let mark = ["update-index", "--assume-unchanged", "app/1.txt"];
    by_hand(&bench, &copy, &mark);
    let work = copy.unpublished().unwrap();
    assert_eq!(work.files, [] as [PathBuf; 0]);
    assert_eq!(work.hidden, [PathBuf::from("app/1.txt")]);
    // Marked as VYRON marks, one that is changed is one nobody saw.
    let mark = ["update-index", "--no-assume-unchanged", "app/1.txt"];
    by_hand(&bench, &copy, &mark);
    let mark = ["update-index", "--skip-worktree", "app/1.txt"];
    by_hand(&bench, &copy, &mark);
    let work = copy.unpublished().unwrap();
    assert_eq!(work.files, [PathBuf::from("app/1.txt")]);
    assert!(!work.is_empty());

    let unmark = ["update-index", "--no-skip-worktree", "app/1.txt"];
    by_hand(&bench, &copy, &unmark);
    write(&copy, "app/1.txt", "app 1\n");
    removed(copy).unwrap();
    assert!(!dir.exists());
}

#[test]
fn the_folders_tell_how_many_files_they_have_and_how_many_are_away() {
    let bench = large("folders");
    let mut copy = light(&bench, &["app"]);
    let all = tree(&bench, "main");
    let of = |copy: &Copy| {
        let sizes = copy.folders().unwrap();
        let sizes = sizes.into_iter().map(|f| (f.path, (f.files, f.away)));
        sizes.collect::<std::collections::BTreeMap<PathBuf, (usize, usize)>>()
    };
    let sizes = of(&copy);
    let away = copy.away().unwrap();
    for (folder, (files, not_here)) in &sizes {
        let within = |path: &str| std::path::Path::new(path).starts_with(folder);
        // Another repository is no file of this one.
        let there = |mode: &str| !mode.starts_with("160000");
        let count = all.iter().filter(|(p, m)| within(p) && there(m)).count();
        assert_eq!(*files, count, "{folder:?}");
        let count = away.iter().filter(|p| p.starts_with(folder)).count();
        assert_eq!(*not_here, count, "{folder:?}");
    }
    assert_eq!(sizes[&PathBuf::from("app")].1, 0);
    assert_eq!(
        sizes[&PathBuf::from("lib")],
        sizes[&PathBuf::from("lib/core")]
    );
    // A file written where another is only online is there: it is to be seen,
    // and not to be brought with its folder.
    let before = sizes[&PathBuf::from("docs")];
    write(&copy, "docs/3.txt", "a program\n");
    assert_eq!(of(&copy)[&PathBuf::from("docs")], (before.0, before.1 - 1));
    std::fs::remove_file(copy.folder().join("docs/3.txt")).unwrap();
    bring(&mut copy, &[folder("lib")]);
    assert_eq!(of(&copy)[&PathBuf::from("lib")].1, 0);
    copy.bring_all(&Access::Own, &mut on).unwrap();
    assert!(of(&copy).values().all(|(_, away)| *away == 0));
}

#[test]
fn what_came_is_told_and_everything_can_come_while_the_copy_is_looked_at() {
    let bench = large("received");
    // Contents nothing makes smaller: more than Git tells at the end alone.
    let mut noise = Vec::new();
    let mut n = 1u32;
    while noise.len() < 3 << 20 {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        noise.extend(n.to_be_bytes());
    }
    bench
        .host
        .change("Large", &[("large/one.bin", Some(&noise))]);
    let mut copy = light(&bench, &["app"]);
    let mut told = Vec::new();
    copy.download_all(&Access::Own, &mut |p| {
        told.extend(p.received);
        true
    })
    .unwrap();
    assert!(told.is_sorted(), "{told:?}");
    let last = told.last().copied().unwrap_or(0);
    assert!(last as usize >= noise.len() / 2, "{last}");
    // The files are not there yet, and need the host no more.
    assert!(copy.is_light() && !is_there(&copy, "docs/1.txt"));
    assert_eq!(copy.changed().unwrap(), []);
    let _alone = Unplugged::new(&bench);
    bring(&mut copy, &[folder("docs"), folder("large")]);
    assert!(here(&copy, "large/one.bin"));
}
