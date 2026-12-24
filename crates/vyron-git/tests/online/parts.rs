//! Light copies: of a very large project, only the files asked for come. What
//! is published loses no other file, and none of these is shown as empty.

use super::*;
use std::collections::BTreeMap;
use vyron_git::online::parts::NOT_HERE;

/// A project of many files in six folders. `app` is the one that is asked
/// for; there are empty files in it and out of it.
pub fn large(name: &str) -> Bench {
    let folders = ["app", "assets", "data", "docs", "lib/core", "tools"];
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for folder in folders {
        for n in 1..6 {
            let text = format!("{folder} {n}\n");
            files.push((format!("{folder}/{n}.txt"), text.into_bytes()));
        }
        files.push((format!("{folder}/__init__.py"), Vec::new()));
    }
    let film = "version https://git-lfs.github.com/spec/v1\n\
        oid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\n\
        size 12345\n";
    for (path, text) in [
        (".gitattributes", "*.bin filter=lfs\n"),
        ("assets/film.bin", film),
        ("docs/.gitattributes", "*.md eol=crlf\n"),
        ("docs/.gitignore", "*.log\n"),
        ("empty", ""),
    ] {
        files.push((path.to_owned(), text.into()));
    }
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_slice()))
        .collect();
    let bench = Bench::new(name, &files);
    // Whatever the system of this computer: a program and a link.
    let host = &bench.host;
    host.write("tools/run.sh", Some(b"#!/bin/sh\n"));
    host.write("tools/link", Some(b"run.sh"));
    host.git(&["add", "-A"]);
    host.git(&["update-index", "--chmod=+x", "tools/run.sh"]);
    let link = host.git(&["hash-object", "-w", "--no-filters", "tools/link"]);
    let link = format!("120000,{link},tools/link");
    host.git(&["update-index", "--cacheinfo", &link]);
    host.git(&["commit", "-q", "-m", "A program and a link"]);
    host.git(&["reset", "-q", "--hard"]);
    host.send("main");
    bench
}

pub fn light_in(bench: &Bench, place: &Folder, folders: &[&str]) -> Copy {
    let folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
    let (address, own) = (bench.address(), Access::Own);
    let copy = Copy::open_light(&place.0, &address, "main", &folders, &own, &mut on);
    let copy = copy.unwrap();
    ready(&copy);
    copy
}

pub fn light(bench: &Bench, folders: &[&str]) -> Copy {
    light_in(bench, &bench.place, folders)
}

/// What a version has on the host: each path, with its mode and its content.
pub fn tree(bench: &Bench, version: &str) -> BTreeMap<String, String> {
    let out = bench
        .host
        .says(&["-c", "core.quotePath=false", "ls-tree", "-r", version]);
    out.lines()
        .map(|line| line.split_once('\t').unwrap())
        .map(|(what, path)| (path.to_owned(), what.to_owned()))
        .collect()
}

/// Where two versions differ on the host.
pub fn differ(bench: &Bench, a: &str, b: &str) -> Vec<String> {
    let (a, b) = (tree(bench, a), tree(bench, b));
    let mut paths: Vec<&String> = a.keys().chain(b.keys()).collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter(|path| a.get(*path) != b.get(*path))
        .cloned()
        .collect()
}

/// The contents that are not here.
pub fn missing(bench: &Bench, copy: &Copy) -> Vec<String> {
    let args = ["rev-list", "--objects", "--missing=print", "--no-walk"];
    let out = by_hand(bench, copy, &[&args[..], &["HEAD"]].concat());
    let lines = out.lines().filter(|l| l.starts_with('?'));
    let mut lines: Vec<String> = lines.map(str::to_owned).collect();
    lines.sort();
    lines
}

pub fn write(copy: &Copy, path: &str, content: &str) {
    take::write(copy, path, content.as_bytes());
}

pub fn is_there(copy: &Copy, path: &str) -> bool {
    std::fs::symlink_metadata(copy.folder().join(path)).is_ok()
}

pub fn blocked(copy: &Copy) -> Vec<(String, Option<Why>)> {
    let name = |c: Changed| (c.path.to_str().unwrap().replace('\\', "/"), c.blocked);
    copy.changed().unwrap().into_iter().map(name).collect()
}

/// Why nothing leaves, everything being chosen.
pub fn refused(copy: &Copy) -> Fault {
    let paths = names(&copy.changed().unwrap());
    copy.review(&paths, &[], "No", new("no")).unwrap_err()
}

/// The host cannot be asked anything while this is there.
pub struct Unplugged<'a>(&'a Bench);

impl Unplugged<'_> {
    pub fn new(bench: &Bench) -> Unplugged<'_> {
        let bare = bench.host.bare();
        std::fs::rename(&bare, bare.with_extension("away")).unwrap();
        Unplugged(bench)
    }
}

impl Drop for Unplugged<'_> {
    fn drop(&mut self) {
        let bare = self.0.host.bare();
        std::fs::rename(bare.with_extension("away"), &bare).unwrap();
    }
}

/// On Windows, the path of the disk has a mark, `\\?\`, that Git does not take
/// for its own folder.
#[test]
fn a_light_copy_opens_from_the_path_of_the_disk() {
    let bench = large("disk-path");
    let place = Folder::new("disk-path-copy");
    let real = Folder(std::fs::canonicalize(&place.0).unwrap());
    let mut copy = light_in(&bench, &real, &["app"]);
    assert!(is_there(&copy, "app/1.txt") && !is_there(&copy, "docs/1.txt"));
    write(&copy, "app/1.txt", "changed\n");
    // What others did comes in, is taken back, then comes in again.
    let theirs: (&str, Option<&[u8]>) = ("app/2.txt", Some(b"theirs\n"));
    bench.host.change("Theirs", &[theirs]);
    let came = |copy: &Copy| take::read(copy, "app/2.txt").trim_end() == "theirs";
    take::take(&mut copy);
    assert!(came(&copy));
    copy.put_back().unwrap();
    assert!(!came(&copy));
    copy.put_back().unwrap();
    assert!(came(&copy));
    assert_eq!(take::read(&copy, "app/1.txt"), "changed\n");
    done(publish(
        &mut copy,
        "One change",
        Target::Current,
        &Access::Own,
    ));
}

/// The other paths that Git is given by its variables: without the mark too.
#[test]
fn git_is_given_the_paths_it_can_read() {
    fn look(folder: &Path, bad: &mut Vec<String>, seen: &mut usize) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                look(&path, bad, seen);
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // On one line, wherever the format cut it.
            let text: String = text.split_whitespace().collect();
            for name in ["GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_WORK_TREE"] {
                for (at, given) in text.match_indices(&format!("env(\"{name}\",")) {
                    *seen += 1;
                    if !text[at + given.len()..].starts_with("for_git(") {
                        bad.push(format!("{name} in {}", path.display()));
                    }
                }
            }
        }
    }
    let (mut bad, mut seen) = (Vec::new(), 0);
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/online");
    look(&source, &mut bad, &mut seen);
    assert!(bad.is_empty(), "{bad:?}");
    assert!(seen >= 9, "{seen}");
}

#[test]
fn a_partial_publication_loses_no_other_file() {
    let bench = large("partial");
    let before = tree(&bench, "main");
    assert!(before.len() > 40);
    let mut copy = light(&bench, &["app"]);
    assert!(copy.is_light());

    // What is not here is told as such, and is neither empty nor deleted.
    let away = copy.away().unwrap();
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(copy.unseen().unwrap(), [] as [PathBuf; 0]);
    assert_eq!(copy.special().unwrap().absent, [] as [PathBuf; 0]);
    for path in before.keys() {
        let here = !path.contains('/') || path.starts_with("app/");
        assert_eq!(is_there(&copy, path), here, "{path}");
        assert_eq!(away.contains(&PathBuf::from(path)), !here, "{path}");
    }
    assert!(!is_there(&copy, "docs"));

    write(&copy, "app/1.txt", "changed\n");
    std::fs::remove_file(copy.folder().join("app/2.txt")).unwrap();
    std::fs::remove_file(copy.folder().join("app/__init__.py")).unwrap();
    write(&copy, "app/new.txt", "new\n");
    let start = bench.host.says(&["rev-parse", "main"]);
    done(publish(
        &mut copy,
        "One folder",
        Target::Current,
        &Access::Own,
    ));
    let first = ["app/1.txt", "app/2.txt", "app/__init__.py", "app/new.txt"];
    assert_eq!(differ(&bench, &start, "main"), first);
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(copy.away().unwrap(), away);

    // On a new branch, one of the root too, and a new folder.
    write(&copy, "README.md", "Changed\n");
    std::fs::remove_file(copy.folder().join("empty")).unwrap();
    write(&copy, "more/first.txt", "first\n");
    done(publish(&mut copy, "A branch", new("fix"), &Access::Own));
    let second = ["README.md", "empty", "more/first.txt"];
    assert_eq!(differ(&bench, "main", "fix"), second);

    // By hand, then after VYRON was closed. The file made here is one of
    // those that are here: it can be changed, and deleted.
    write(&copy, "app/3.txt", "by hand\n");
    write(&copy, "more/first.txt", "again\n");
    by_hand(&bench, &copy, &["add", "-A"]);
    by_hand(&bench, &copy, &["commit", "-q", "-m", "By hand"]);
    let dir = copy.dir().to_path_buf();
    drop(copy);
    let mut copy = Copy::resume(&dir).unwrap();
    assert!(copy.is_light());
    std::fs::remove_file(copy.folder().join("app/4.txt")).unwrap();
    let was = bench.host.says(&["rev-parse", "fix"]);
    done(publish(&mut copy, "More", Target::Current, &Access::Own));
    let third = ["app/3.txt", "app/4.txt", "more/first.txt"];
    assert_eq!(differ(&bench, &was, "fix"), third);
    std::fs::remove_file(copy.folder().join("more/first.txt")).unwrap();
    let was = bench.host.says(&["rev-parse", "fix"]);
    done(publish(&mut copy, "Less", Target::Current, &Access::Own));
    assert_eq!(differ(&bench, &was, "fix"), ["more/first.txt"]);

    assert_eq!(copy.away().unwrap(), away);
    assert_eq!(copy.changed().unwrap(), []);
    bench.host.says(&["fsck", "--full", "--strict"]);
}

#[test]
fn git_asks_the_host_nothing_by_itself() {
    let bench = large("nothing-asked");
    let copy = light(&bench, &["app"]);
    let lacks = missing(&bench, &copy);
    assert!(!lacks.is_empty());
    let away = copy.away().unwrap();
    let head = by_hand(&bench, &copy, &["rev-parse", "HEAD:docs/1.txt"]);
    let config = std::fs::read_to_string(copy.dir().join("vyron-git/config"));
    let settings = config.unwrap();
    {
        let _alone = Unplugged::new(&bench);
        let hand = |args: &[&str]| by_hand(&bench, &copy, args);
        write(&copy, "app/1.txt", "changed\n");
        assert_eq!(hand(&["status", "--short"]), " M app/1.txt");
        hand(&["stash"]);
        assert_eq!(hand(&["status", "--short"]), "");
        hand(&["stash", "pop", "-q"]);
        hand(&["add", "-A"]);
        hand(&["commit", "-q", "-m", "By hand"]);
        hand(&["reset", "-q", "--hard"]);
        hand(&["checkout", "-q", "."]);
        assert_eq!(hand(&["status", "--short"]), "");
        for args in [
            &["show", "HEAD:docs/1.txt"][..],
            &["blame", "docs/1.txt"],
            &["cat-file", "blob", &head],
        ] {
            let mut c = host::git(&bench.host.home.0, &copy.folder());
            let out = c.args(args).output().unwrap();
            assert!(!out.status.success(), "{args:?}");
            assert_eq!(out.stdout, b"", "{args:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains(NOT_HERE));
        }
        // VYRON says it, and has no empty text for it.
        assert_eq!(copy.content(&head), Err(Fault::Away));
        // All of a review but the sending.
        let review = copy.review(&[], &[], "", Target::Current).unwrap();
        assert_eq!(names(review.files()), [] as [PathBuf; 0]);
        assert_eq!(names(review.earlier()), [PathBuf::from("app/1.txt")]);
    }
    assert_eq!(missing(&bench, &copy), lacks);
    assert_eq!(copy.away().unwrap(), away);
    let config = std::fs::read_to_string(copy.dir().join("vyron-git/config"));
    let host = bench.host.home.0.to_str().unwrap();
    let of_host = |text: &str| text.matches(host).count();
    assert_eq!(of_host(&config.unwrap()), of_host(&settings));
    assert!(!settings.contains(&format!("{host}\"].promisor")));
}

#[test]
fn the_settings_that_keep_git_quiet_are_put_back() {
    let bench = large("settings");
    let copy = light(&bench, &["app"]);
    let key = format!("remote.{NOT_HERE}.promisor");
    by_hand(&bench, &copy, &["config", "--unset-all", &key]);
    let allow = format!("protocol.{NOT_HERE}.allow");
    by_hand(&bench, &copy, &["config", &allow, "always"]);
    let dir = copy.dir().to_path_buf();
    drop(copy);

    // Only looked at, nothing is written; and nothing is asked either.
    let seen = Copy::peek(&dir).unwrap();
    assert_eq!(seen.changed().unwrap(), []);
    assert_eq!(by_hand(&bench, &seen, &["config", &allow]), "always");
    drop(seen);

    let copy = Copy::resume(&dir).unwrap();
    assert_eq!(by_hand(&bench, &copy, &["config", &key]), "true");
    assert_eq!(by_hand(&bench, &copy, &["config", &allow]), "never");
}

#[test]
fn what_was_never_seen_is_not_published() {
    let bench = large("unseen");
    let start = tree(&bench, "main");
    let unseen = |path: &str| Fault::Blocked(path.into(), Why::Unseen);
    let hand = |copy: &Copy, all: &[&[&str]]| {
        for args in all {
            by_hand(&bench, copy, args);
        }
    };
    let commit: &[&str] = &["commit", "-q", "-m", "By hand"];

    // A program wrote there: Git says nothing of it, VYRON does.
    let copy = light(&bench, &["app"]);
    write(&copy, "docs/1.txt", "a program\n");
    write(&copy, "app/1.txt", "mine\n");
    assert_eq!(copy.unseen().unwrap(), [PathBuf::from("docs/1.txt")]);
    assert!(!copy.away().unwrap().contains(&"docs/1.txt".into()));
    let both = [
        ("app/1.txt".to_owned(), None),
        ("docs/1.txt".to_owned(), Some(Why::Unseen)),
    ];
    assert_eq!(blocked(&copy), both);
    assert_eq!(refused(&copy), unseen("docs/1.txt"));
    // The rest can leave.
    let review = copy.review(&["app/1.txt".into()], &[], "Mine", new("mine"));
    assert_eq!(names(review.unwrap().files()), [PathBuf::from("app/1.txt")]);
    // The same bytes as online: nobody changed anything.
    write(&copy, "docs/1.txt", "docs 1\n");
    assert_eq!(blocked(&copy), both[..1]);

    // What Git was told by hand does not make it seen.
    let unmark: &[&str] = &["update-index", "--no-skip-worktree", "docs/1.txt"];
    let steps: [(&str, &[&[&str]]); 6] = [
        // Told as deleted by Git from then on.
        ("docs/1.txt", &[unmark]),
        ("docs/1.txt", &[unmark, &["add", "-A"], commit]),
        (
            "docs/2.txt",
            &[&["update-index", "--force-remove", "docs/2.txt"]],
        ),
        (
            "docs/2.txt",
            &[&["update-index", "--force-remove", "docs/2.txt"], commit],
        ),
        // Its content is here, as that of another empty file.
        (
            "docs/__init__.py",
            &[&["update-index", "--force-remove", "docs/__init__.py"]],
        ),
        (
            "docs/__init__.py",
            &[
                &["update-index", "--force-remove", "docs/__init__.py"],
                commit,
            ],
        ),
    ];
    for (path, steps) in steps {
        let place = Folder::new("place");
        let copy = light_in(&bench, &place, &["app"]);
        hand(&copy, steps);
        assert_eq!(refused(&copy), unseen(path), "{steps:?}");
        // Undone by another commit, it would leave in the first one.
        if steps.contains(&commit) {
            let back = ["commit-tree", "-m", "Back", "-p", "HEAD", "HEAD~1^{tree}"];
            let back = by_hand(&bench, &copy, &back);
            by_hand(&bench, &copy, &["update-ref", "HEAD", &back]);
            let review = copy.review(&[], &[], "", new("no"));
            assert_eq!(review.unwrap_err(), unseen(path), "{steps:?}");
        }
    }
    let place = Folder::new("place");
    let copy = light_in(&bench, &place, &["app"]);
    write(&copy, "docs/1.txt", "forced\n");
    hand(&copy, &[unmark, &["add", "docs/1.txt"], commit]);
    assert_eq!(refused(&copy), unseen("docs/1.txt"));

    assert_eq!(tree(&bench, "main"), start);
    assert!(!bench.host.has("no"));
}

#[test]
fn a_file_in_place_of_an_away_folder_deletes_nothing() {
    let bench = large("in-place");
    let start = tree(&bench, "main");
    let name = |path: &str| Fault::Blocked(path.into(), Why::Name);
    let copy = light(&bench, &["app"]);
    let away = copy.away().unwrap();
    write(&copy, "docs", "a file\n");
    assert_eq!(blocked(&copy), [("docs".to_owned(), Some(Why::Name))]);
    assert_eq!(refused(&copy), name("docs"));
    std::fs::remove_file(copy.folder().join("docs")).unwrap();
    write(&copy, "tools/1.txt/inside", "a folder\n");
    let inside = "tools/1.txt/inside";
    assert_eq!(blocked(&copy), [(inside.to_owned(), Some(Why::Name))]);
    assert_eq!(refused(&copy), name(inside));
    // One beside them is a file as any other.
    std::fs::remove_dir_all(copy.folder().join("tools")).unwrap();
    write(&copy, "tools/mine.txt", "mine\n");
    assert_eq!(blocked(&copy), [("tools/mine.txt".to_owned(), None)]);
    assert_eq!(copy.away().unwrap(), away);

    // Staged by hand, Git lets go of all that was there.
    write(&copy, "docs", "a file\n");
    by_hand(&bench, &copy, &["add", "-A"]);
    by_hand(&bench, &copy, &["commit", "-q", "-m", "By hand"]);
    assert!(matches!(refused(&copy), Fault::Blocked(_, Why::Unseen)));
    assert_eq!(tree(&bench, "main"), start);
}

#[cfg(unix)]
#[test]
fn nothing_is_looked_at_through_a_link() {
    let bench = large("link");
    let copy = light(&bench, &["app"]);
    let away = copy.away().unwrap();
    let outside = Folder::new("outside");
    std::fs::write(outside.0.join("1.txt"), "of the person\n").unwrap();
    std::os::unix::fs::symlink(&outside.0, copy.folder().join("docs")).unwrap();
    assert_eq!(copy.unseen().unwrap(), [] as [PathBuf; 0]);
    assert_eq!(copy.away().unwrap(), away);
    assert_eq!(blocked(&copy), [("docs".to_owned(), Some(Why::Name))]);
}

#[test]
fn a_push_asks_nothing_and_says_restarted() {
    let bench = large("restarted");
    let mut copy = light(&bench, &["app"]);
    let lacks = missing(&bench, &copy);
    // The project was made again on the host.
    let host = &bench.host;
    host.git(&["checkout", "-q", "--orphan", "other"]);
    host.write("docs/1.txt", Some(b"another\n"));
    host.commit("Another beginning");
    host.git(&["branch", "-q", "-M", "main"]);
    host.rewrite("main");
    host.says(&["reflog", "expire", "--expire=now", "--all"]);
    host.says(&["gc", "-q", "--prune=now"]);
    write(&copy, "app/1.txt", "mine\n");
    let sent = publish(&mut copy, "Mine", new("mine"), &Access::Own);
    assert_eq!(sent, Sent::Restarted);
    assert!(!host.has("mine") && !copy.is_pending());
    assert_eq!(missing(&bench, &copy), lacks);
    assert_eq!(blocked(&copy), [("app/1.txt".to_owned(), None)]);
}

#[test]
fn a_merge_by_hand_does_not_block() {
    for target in [Target::Current, new("fix")] {
        let bench = large("merged");
        let mut copy = light(&bench, &["app"]);
        let away = copy.away().unwrap();
        let changes: [(&str, Option<&[u8]>); 3] = [
            ("docs/1.txt", Some(b"theirs\n")),
            ("docs/2.txt", None),
            ("app/2.txt", Some(b"theirs\n")),
        ];
        bench.host.change("Theirs", &changes);
        by_hand(&bench, &copy, &["fetch", "-q", "origin"]);
        // It is done, then its summary misses a content: it ends with an
        // error.
        let mut c = host::git(&bench.host.home.0, &copy.folder());
        c.args(["merge", "-q", "--ff-only", "origin/main"]);
        c.output().unwrap();
        let tip = bench.host.says(&["rev-parse", "main"]);
        assert_eq!(by_hand(&bench, &copy, &["rev-parse", "HEAD"]), tip);

        write(&copy, "app/1.txt", "mine\n");
        let branch = done(publish(&mut copy, "Mine", target, &Access::Own)).branch;
        assert_eq!(differ(&bench, &tip, &branch), ["app/1.txt"]);
        assert_eq!(copy.changed().unwrap(), []);
        // Git wrote the new version of the one it was told to not look at. It
        // is as online: there is nothing to tell.
        let one = PathBuf::from("docs/1.txt");
        assert_eq!(take::read(&copy, "docs/1.txt"), "theirs\n");
        assert_eq!(copy.unseen().unwrap(), std::slice::from_ref(&one));
        let two = PathBuf::from("docs/2.txt");
        let still: Vec<PathBuf> = away
            .into_iter()
            .filter(|path| *path != one && *path != two)
            .collect();
        assert_eq!(copy.away().unwrap(), still);
    }
}

#[test]
fn rules_of_away_folders_count() {
    let bench = large("rules");
    let mut copy = light(&bench, &["app"]);
    assert!(!is_there(&copy, "docs/.gitignore"));
    write(&copy, "docs/some.log", "ignored\n");
    write(&copy, "docs/new.md", "one\r\ntwo\r\n");
    assert_eq!(blocked(&copy), [("docs/new.md".to_owned(), None)]);
    done(publish(&mut copy, "New", Target::Current, &Access::Own));
    assert_eq!(bench.host.says(&["show", "main:docs/new.md"]), "one\ntwo");
    assert_eq!(copy.changed().unwrap(), []);
    // Large files are refused by the rule, as in a whole copy.
    write(&copy, "app/film.bin", "raw\n");
    let lfs = Fault::Blocked("app/film.bin".into(), Why::Lfs);
    assert_eq!(refused(&copy), lfs);
}

#[test]
fn a_file_of_the_commit_whose_content_is_not_here_is_not_a_new_one() {
    let bench = large("no-head-text");
    let copy = light(&bench, &["app"]);
    vyron_git::trust::trust(&copy.folder());
    let repo = vyron_git::Repo::discover(&copy.folder()).unwrap();
    let place = |path: &str| copy.folder().join(path);
    // Written by hand at the same place, its text is not all added.
    std::fs::create_dir_all(place("docs")).unwrap();
    std::fs::write(place("docs/1.txt"), "mine\n").unwrap();
    assert_eq!(repo.head_text(&place("docs/1.txt")), None);
    assert!(repo.lacks_head_text(&place("docs/1.txt")));
    // Here, in no commit, or a folder.
    for path in [
        "app/1.txt",
        "app/new.txt",
        "docs/new.txt",
        "docs",
        "app/*.txt",
    ] {
        assert!(!repo.lacks_head_text(&place(path)), "{path}");
    }
    vyron_git::trust::distrust(&copy.folder());
}

#[test]
fn a_host_without_filters_is_told() {
    if !can_serve() {
        return;
    }
    let bench = large("no-filter");
    let server = Server::new(&bench.host, "nora", "secret-token");
    server.open_to_all();
    let address = Address::parse(&server.url("app.git")).unwrap();
    let open = || {
        let (root, folders) = (&bench.place.0, ["app".into()]);
        Copy::open_light(root, &address, "main", &folders, &Access::Own, &mut on)
    };
    // It knows filters, but not to give a content by its name.
    server.set(Mood::Old);
    assert_eq!(open().err(), Some(Fault::NoPieces));
    server.set(Mood::Good);
    bench
        .host
        .says(&["config", "uploadpack.allowFilter", "false"]);
    assert_eq!(open().err(), Some(Fault::NoFilter));
    let sends = || vyron_git::online::sends_parts(&address, &Access::Own, &mut on);
    assert_eq!(sends(), Ok(false), "known before anything is asked for");
    // Nothing is left of these.
    assert_eq!(Copy::list(&bench.place.0).len(), 0);
    assert_eq!(files_of(&bench.place.0), [bench.place.0.join("no-config")]);
    bench
        .host
        .says(&["config", "uploadpack.allowFilter", "true"]);
    assert_eq!(sends(), Ok(true));
    let copy = open().unwrap();
    assert_eq!(copy.changed().unwrap(), []);
    assert!(is_there(&copy, "app/1.txt") && !is_there(&copy, "docs"));
}

#[test]
fn an_older_vyron_says_newer() {
    let bench = large("format");
    let meta = |copy: &Copy| std::fs::read_to_string(copy.dir().join("online.toml")).unwrap();
    let place = Folder::new("place");
    let whole = {
        let (address, own) = (bench.address(), Access::Own);
        Copy::open(&place.0, &address, "main", &own, &mut on).unwrap()
    };
    // Nothing changes for a whole copy.
    assert!(meta(&whole).contains("version = 1") && !meta(&whole).contains("parts"));
    assert!(!whole.is_light());
    assert_eq!(whole.away().unwrap(), [] as [PathBuf; 0]);
    let config = std::fs::read_to_string(whole.dir().join("vyron-git/config"));
    assert!(!config.unwrap().contains(NOT_HERE));

    let copy = light(&bench, &["app", "lib/core"]);
    let text = meta(&copy);
    assert!(text.contains("version = 3"), "{text}");
    let (file, dir) = (copy.dir().join("online.toml"), copy.dir().to_path_buf());
    drop(copy);
    // Paths that lead out of the project are not believed.
    for bad in ["../app", "/app", "app/../..", ""] {
        let changed = text.replace("\"lib/core\"", &format!("{bad:?}"));
        assert_ne!(changed, text);
        std::fs::write(&file, changed).unwrap();
        assert_eq!(Copy::resume(&dir).err(), Some(Fault::Gone), "{bad}");
    }
    std::fs::write(&file, &text).unwrap();
    Copy::resume(&dir).unwrap();
}

#[test]
fn folders_asked_for_are_inside_the_project() {
    let bench = large("folders");
    let open = |folder: &str| {
        let (address, own) = (bench.address(), Access::Own);
        let folders = [PathBuf::from(folder)];
        Copy::open_light(&bench.place.0, &address, "main", &folders, &own, &mut on)
    };
    for bad in ["../app", "/app", ""] {
        assert_eq!(open(bad).err(), Some(Fault::BadName(bad.into())));
    }
    // One that is not there brings nothing, and one inside another only its
    // files.
    let copy = open("lib").unwrap();
    assert!(is_there(&copy, "lib/core/1.txt") && !is_there(&copy, "app"));
}

#[test]
fn what_others_changed_waits_in_a_light_copy() {
    let bench = large("waits");
    let mut copy = light(&bench, &["app"]);
    bench.host.change("Theirs", &[("app/1.txt", Some(b"b\n"))]);
    write(&copy, "app/2.txt", "mine\n");
    let sent = publish(&mut copy, "Mine", Target::Current, &Access::Own);
    assert_eq!(sent, Sent::Moved);
    // Brought in, what was written leaves.
    let taken = take::take(&mut copy);
    assert_eq!(taken.files, [PathBuf::from("app/1.txt")]);
    assert_eq!(
        names(&copy.changed().unwrap()),
        [PathBuf::from("app/2.txt")]
    );
    let theirs = bench.host.says(&["rev-parse", "main"]);
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(differ(&bench, &theirs, "main"), ["app/2.txt"]);
}

/// Whether this Git asks the host what it has before it sends.
fn negotiates() -> bool {
    let out = std::process::Command::new("git").arg("--version").output();
    let said = String::from_utf8(out.unwrap().stdout).unwrap();
    let mut numbers = said.split(' ').nth(2).unwrap().split('.');
    let mut next = || numbers.next().unwrap().trim().parse::<u32>().unwrap();
    (next(), next()) >= (2, 32)
}

/// The host moved forward since: a new branch leaves all the same, and with
/// an old Git the person is told the truth, and what to do.
fn a_new_branch_leaves(bench: &Bench, copy: &mut Copy, name: &str) {
    let lacks = missing(bench, copy);
    let changed = names(&copy.changed().unwrap());
    let changed: Vec<&str> = changed.iter().map(|p| take::spelled(p)).collect();
    let start = by_hand(bench, copy, &["rev-parse", "HEAD"]);
    let sent = publish(copy, "Mine", new(name), &Access::Own);
    if negotiates() {
        done(sent);
        assert_eq!(differ(bench, &start, name), changed);
        assert_eq!(missing(bench, copy), lacks);
    } else {
        assert_eq!(sent, Sent::Behind);
        assert!(!bench.host.has(name) && !copy.is_pending());
        assert_eq!(names(&copy.changed().unwrap()).len(), changed.len());
    }
}

#[test]
fn a_new_branch_leaves_once_others_published() {
    let bench = large("forward");
    let mut copy = light(&bench, &["app"]);
    let theirs: [(&str, Option<&[u8]>); 3] = [
        ("docs/1.txt", Some(b"theirs\n")),
        ("docs/2.txt", None),
        ("app/2.txt", Some(b"theirs\n")),
    ];
    bench.host.change("Theirs", &theirs);
    write(&copy, "app/1.txt", "mine\n");
    a_new_branch_leaves(&bench, &mut copy, "mine");
    if !negotiates() {
        // What it says to do is what works.
        take::take(&mut copy);
        done(publish(&mut copy, "Mine", new("mine"), &Access::Own));
        assert_eq!(differ(&bench, "main", "mine"), ["app/1.txt"]);
    }

    // Its branch was accepted with a merge, then deleted.
    let host = &bench.host;
    host.git(&["fetch", "-q", "../app.git", "mine:mine"]);
    host.git(&["merge", "-q", "--no-ff", "-m", "Accepted", "mine"]);
    host.send("main");
    host.says(&["branch", "-q", "-D", "mine"]);
    host.change("More", &[("docs/3.txt", Some(b"more\n"))]);
    write(&copy, "app/3.txt", "mine too\n");
    a_new_branch_leaves(&bench, &mut copy, "again");
    bench.host.says(&["fsck", "--full", "--strict"]);
}

#[test]
fn a_file_made_here_stays_mine_after_a_fetch() {
    let bench = large("made-here");
    let mut copy = light(&bench, &["app"]);
    write(&copy, "docs/new.md", "mine\n");
    write(&copy, "docs/1.txt", "a program\n");
    let theirs: [(&str, Option<&[u8]>); 2] = [
        ("docs/new.md", Some(b"theirs\n")),
        ("docs/2.txt", Some(b"theirs\n")),
    ];
    bench.host.change("Theirs", &theirs);
    let told = [
        ("docs/1.txt".to_owned(), Some(Why::Unseen)),
        ("docs/new.md".to_owned(), None),
    ];
    assert_eq!(blocked(&copy), told);
    // Fetched, and nothing more: the files of the copy did not move.
    by_hand(&bench, &copy, &["fetch", "-q", "origin"]);
    assert_eq!(blocked(&copy), told);
    let review = copy.review(&["docs/new.md".into()], &[], "Mine", new("mine"));
    let review = review.unwrap();
    assert_eq!(names(review.files()), [PathBuf::from("docs/new.md")]);
    // Both versions are there once theirs is brought in.
    let taken = take::take(&mut copy);
    let new = [("docs/new.md", vyron_git::online::ClashKind::Lines)];
    assert_eq!(take::clashes(&taken), new);
    let both = take::read(&copy, "docs/new.md");
    // Whatever the ends of its lines: the project has a rule for them.
    let lines: Vec<&str> = both.lines().collect();
    assert!(
        lines.contains(&"mine") && lines.contains(&"theirs"),
        "{both}"
    );
}

/// Merges what the host has, as the person would in the terminal. It is done,
/// then its summary can miss a content.
fn merge(bench: &Bench, copy: &Copy) {
    by_hand(bench, copy, &["fetch", "-q", "origin"]);
    let mut c = host::git(&bench.host.home.0, &copy.folder());
    c.args(["merge", "-q", "--no-edit", "origin/main"]);
    c.output().unwrap();
    let tip = bench.host.says(&["rev-parse", "main"]);
    let args = ["merge-base", "--is-ancestor", &tip, "HEAD"];
    by_hand(bench, copy, &args);
}

#[test]
fn several_merges_by_hand_do_not_block() {
    for fetched in [false, true] {
        let bench = large("merges");
        let mut copy = light(&bench, &["app"]);
        write(&copy, "app/1.txt", "mine\n");
        by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "By hand"]);
        let theirs = |text: &str| {
            let files: [(&str, Option<&[u8]>); 3] = [
                ("docs/1.txt", Some(text.as_bytes())),
                ("docs/new.txt", Some(text.as_bytes())),
                ("app/2.txt", Some(text.as_bytes())),
            ];
            bench.host.change(text, &files);
        };
        theirs("two\n");
        merge(&bench, &copy);
        theirs("three\n");
        if fetched {
            by_hand(&bench, &copy, &["fetch", "-q", "origin"]);
        } else {
            merge(&bench, &copy);
        }
        assert_eq!(copy.changed().unwrap(), [], "{fetched}");
        write(&copy, "app/3.txt", "mine\n");
        let review = copy.review(&["app/3.txt".into()], &[], "Mine", new("mine"));
        let review = review.unwrap();
        assert!(review.past().len() > 1);
        assert_eq!(names(review.earlier()), [PathBuf::from("app/1.txt")]);
        if fetched {
            // What was merged by hand is no conflict with what came since.
            let taken = take::take(&mut copy);
            assert_eq!(taken.clashes, []);
            assert_eq!(take::read(&copy, "docs/1.txt"), "three\n");
        }
        let start = bench.host.says(&["rev-parse", "main"]);
        done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
        let mine = ["app/1.txt", "app/3.txt"];
        assert_eq!(differ(&bench, &start, "main"), mine);
        bench.host.says(&["fsck", "--full", "--strict"]);
    }
}

#[test]
fn a_merge_that_drops_what_others_did_is_blocked() {
    let bench = large("ours");
    let copy = light(&bench, &["app"]);
    write(&copy, "app/1.txt", "mine\n");
    by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "By hand"]);
    let theirs: [(&str, Option<&[u8]>); 2] = [
        ("docs/1.txt", Some(b"theirs\n")),
        ("docs/new.txt", Some(b"theirs\n")),
    ];
    bench.host.change("Theirs", &theirs);
    by_hand(&bench, &copy, &["fetch", "-q", "origin"]);
    let mut c = host::git(&bench.host.home.0, &copy.folder());
    c.args(["merge", "-q", "-s", "ours", "--no-edit", "origin/main"]);
    c.output().unwrap();
    // It would leave as the old version of one, and as the deletion of the
    // other, that nobody here ever saw.
    let review = copy.review(&[], &[], "", Target::Current);
    let unseen = Fault::Blocked("docs/1.txt".into(), Why::Unseen);
    assert_eq!(review.unwrap_err(), unseen);
}
