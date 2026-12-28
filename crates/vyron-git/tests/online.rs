//! Online projects, from the opening to the publication: against
//! repositories in folders, and against a small server that wants a token.
//! Nothing leaves this computer.

#[path = "online/back.rs"]
mod back;
#[path = "online/bring.rs"]
mod bring;
#[path = "online/clash.rs"]
mod clash;
#[path = "online/elsewhere.rs"]
mod elsewhere;
#[path = "online/history.rs"]
mod history;
#[path = "online/host.rs"]
// Some of it is for the windows of vyron-ui.
#[allow(dead_code)]
mod host;
#[path = "online/killed.rs"]
mod killed;
#[path = "online/large.rs"]
mod large;
#[path = "online/leave.rs"]
mod leave;
#[path = "online/page.rs"]
mod page;
#[path = "online/parts.rs"]
mod parts;
#[path = "online/sites.rs"]
mod sites;
#[path = "online/take.rs"]
mod take;
#[path = "online/whole.rs"]
mod whole;

use host::{Folder, Host, Mood, Server, can_serve, told};
use std::path::{Path, PathBuf};
use vyron_git::Change;
use vyron_git::online::{
    Access, Address, Agreed, Changed, Copy, Fault, Kind, Progress, Published, Removed, Secret,
    Sent, Step, Target, Why, branches,
};
use vyron_git::trust;

/// Goes on to the end.
fn on(_: Progress) -> bool {
    true
}

struct Bench {
    host: Host,
    /// Where the copies go.
    place: Folder,
}

impl Bench {
    fn new(name: &str, files: &[(&str, &[u8])]) -> Bench {
        let bench = Bench {
            host: Host::new(name, files),
            place: Folder::new("place"),
        };
        take::watch(&bench);
        bench
    }

    fn address(&self) -> Address {
        Address::for_tests(&self.host.bare())
    }

    fn open(&self, branch: &str) -> Copy {
        let copy = Copy::open(
            &self.place.0,
            &self.address(),
            branch,
            &Access::Own,
            &mut on,
        )
        .unwrap();
        ready(&copy);
        copy
    }
}

/// As the window does: the folder is opened as one not trusted yet.
fn ready(copy: &Copy) {
    trust::distrust(&copy.folder());
    copy.set_identity("Nora Petit", "nora@example.com").unwrap();
}

fn new(name: &str) -> Target {
    Target::New(name.to_owned())
}

/// Publishes every change.
fn publish(copy: &mut Copy, message: &str, target: Target, access: &Access) -> Sent {
    let paths = names(&copy.changed().unwrap());
    let review = copy.review(&paths, &[], message, target).unwrap();
    copy.publish(review.confirm(), access, &mut on)
}

fn done(sent: Sent) -> Published {
    match sent {
        Sent::Done(done) => done,
        other => panic!("{other:?}"),
    }
}

/// Takes a copy away when nothing is to be asked, in place of the one that
/// comes after it.
fn removed(copy: Copy) -> Result<(), Fault> {
    let mut trash = |dir: &Path| panic!("to the Trash: {}", dir.display());
    match copy.remove(None, true, &mut trash)? {
        Removed::Deleted => Ok(()),
        other => panic!("{other:?}"),
    }
}

fn names(list: &[Changed]) -> Vec<PathBuf> {
    list.iter().map(|c| c.path.clone()).collect()
}

/// Git in the copy, as the person would run it in the terminal.
fn by_hand(bench: &Bench, copy: &Copy, args: &[&str]) -> String {
    told(&bench.host.home.0, &copy.folder(), args)
}

/// Every file under a folder.
fn files_of(folder: &Path) -> Vec<PathBuf> {
    let (mut found, mut folders) = (Vec::new(), vec![folder.to_path_buf()]);
    while let Some(f) = folders.pop() {
        for entry in std::fs::read_dir(f).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
    }
    found
}

#[test]
fn opens_the_files_of_a_branch_without_its_history() {
    let bench = Bench::new("open", &[("src/main.rs", b"fn main() {}\n")]);
    bench.host.git(&["switch", "-q", "-c", "fix/login"]);
    std::fs::write(bench.host.work().join("login.txt"), "here\n").unwrap();
    bench.host.commit("The login");
    bench.host.send("fix/login");

    let known = branches(&bench.address(), &Access::Own, &mut on).unwrap();
    assert_eq!(known.default, "main");
    assert_eq!(known.branches, ["fix/login", "main"]);

    let mut steps = Vec::new();
    let copy = Copy::open(
        &bench.place.0,
        &bench.address(),
        "fix/login",
        &Access::Own,
        &mut |p| {
            steps.push(p.step);
            true
        },
    )
    .unwrap();
    ready(&copy);
    assert!(steps.contains(&Step::Asking));
    let folder = copy.folder();
    assert_eq!(folder.file_name().unwrap(), "app");
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    assert_eq!(read("login.txt"), "here\n");
    assert_eq!(read("README.md"), "The app\n");
    assert_eq!(read("src/main.rs"), "fn main() {}\n");
    assert_eq!(
        (copy.branch(), copy.default_branch()),
        ("fix/login", "main")
    );
    assert_eq!(copy.changed().unwrap(), []);
    // The person's own Git works in it, and sees one commit.
    assert_eq!(
        by_hand(&bench, &copy, &["rev-list", "--count", "HEAD"]),
        "1"
    );
    assert_eq!(by_hand(&bench, &copy, &["status", "--short"]), "");
    // Only one file of Git is in the opened folder.
    assert!(folder.join(".git").is_file());

    // The same branch is not brought twice; another one is.
    let again = Copy::open(
        &bench.place.0,
        &bench.address(),
        "fix/login",
        &Access::Own,
        &mut on,
    );
    assert_eq!(again.err(), Some(Fault::Already(copy.dir().to_path_buf())));
    assert_eq!(Copy::resume(copy.dir()).err(), Some(Fault::InUse));
    let main = bench.open("main");
    assert_ne!(main.dir(), copy.dir());
    assert_eq!(Copy::list(&bench.place.0).len(), 2);
    let missing = Copy::open(
        &bench.place.0,
        &bench.address(),
        "gone",
        &Access::Own,
        &mut on,
    );
    assert_eq!(missing.err(), Some(Fault::NoBranch("gone".into())));
}

#[test]
fn a_copy_moved_elsewhere_still_works() {
    let bench = Bench::new("moved-folder", &[]);
    let copy = bench.open("main");
    let dir = copy.dir().to_path_buf();
    std::fs::write(copy.folder().join("new.txt"), "new\n").unwrap();
    drop(copy);
    let to = bench.place.0.join("other-place");
    std::fs::rename(&dir, &to).unwrap();
    let mut copy = Copy::resume(&to).unwrap();
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("new.txt")]);
    done(publish(&mut copy, "New", new("new-file"), &Access::Own));
    assert_eq!(bench.host.says(&["show", "new-file:new.txt"]), "new");
}

#[test]
fn publishes_the_chosen_files_to_a_new_branch() {
    let bench = Bench::new(
        "publish",
        &[
            ("a.txt", b"one\n"),
            ("b.txt", b"two\n"),
            ("gone.txt", b"bye\n"),
            ("image.bin", &[0, 1, 2, 255, 0]),
            (".gitignore", b"*.log\n"),
        ],
    );
    let mut copy = bench.open("main");
    let folder = copy.folder();
    let write = |name: &str, content: &[u8]| std::fs::write(folder.join(name), content).unwrap();
    write("a.txt", b"one more\n");
    write("b.txt", b"not yet\n");
    write("image.bin", &[0, 9, 9, 13, 10, 0, 7]);
    write("an accent \u{e9}.txt", b"new\r\n");
    write("debug.log", b"ignored\n");
    std::fs::remove_file(folder.join("gone.txt")).unwrap();

    let changed = copy.changed().unwrap();
    let of = |name: &str| {
        let found = changed.iter().find(|c| c.path == Path::new(name));
        found.unwrap_or_else(|| panic!("{name} in {changed:?}"))
    };
    assert_eq!(changed.len(), 5);
    assert_eq!(of("a.txt").change, Change::Modified);
    assert_eq!(of("an accent \u{e9}.txt").change, Change::Added);
    assert_eq!(of("gone.txt").change, Change::Deleted);
    assert!(of("image.bin").binary && !of("a.txt").binary);

    let paths: Vec<PathBuf> = names(&changed)
        .into_iter()
        .filter(|p| p != Path::new("b.txt"))
        .collect();
    let message = "A better a\n\nAnd its image.  \n# not a comment";
    let review = copy
        .review(&paths, &[], message, copy.suggested_target("A better a"))
        .unwrap();
    assert_eq!(review.target(), &new("a-better-a"));
    assert_eq!(review.files().len(), 4);
    assert_eq!(review.commits(), []);
    assert_eq!(review.author(), Some("Nora Petit <nora@example.com>"));
    let a = &review.files()[0];
    assert_eq!(a.path, Path::new("a.txt"));
    let content = |id: &Option<String>| copy.content(id.as_ref().unwrap()).unwrap();
    assert_eq!(content(&a.before), b"one\n");
    assert_eq!(content(&a.after), b"one more\n");
    assert_eq!((a.before_size, a.after_size), (Some(4), Some(9)));

    // Typing after the review is not sent.
    write("a.txt", b"typed since\n");
    let sent = done(copy.publish(review.confirm(), &Access::Own, &mut on));
    assert_eq!(sent.branch, "a-better-a");
    let host = &bench.host;
    assert_eq!(host.says(&["rev-parse", "a-better-a"]), sent.commit);
    assert_eq!(host.says(&["show", "a-better-a:a.txt"]), "one more");
    assert_eq!(host.says(&["show", "a-better-a:b.txt"]), "two");
    let bytes = host::git(&host.home.0, &host.bare())
        .args(["show", "a-better-a:image.bin"])
        .output()
        .unwrap();
    assert_eq!(bytes.stdout, [0, 9, 9, 13, 10, 0, 7]);
    let listed = host.says(&[
        "-c",
        "core.quotePath=false",
        "ls-tree",
        "--name-only",
        "a-better-a",
    ]);
    assert!(listed.contains("an accent \u{e9}.txt"), "{listed}");
    assert!(!listed.contains("gone.txt") && !listed.contains("debug.log"));
    // One commit over that of the project, with the message as typed.
    assert_eq!(host.says(&["rev-list", "--count", "main..a-better-a"]), "1");
    let said = host.says(&["log", "-1", "--format=%an <%ae>%n%B", "a-better-a"]);
    assert_eq!(
        said.trim_end(),
        format!("Nora Petit <nora@example.com>\n{message}")
    );
    // The first branch did not move.
    assert_eq!(host.says(&["show", "main:a.txt"]), "one");

    // The copy goes on from there, on that branch.
    assert_eq!(copy.branch(), "a-better-a");
    assert!(!copy.is_pending());
    let left = names(&copy.changed().unwrap());
    assert_eq!(left, [Path::new("a.txt"), Path::new("b.txt")]);
    assert_eq!(
        by_hand(&bench, &copy, &["status", "--short", "--branch"]),
        "## a-better-a...origin/a-better-a\n M a.txt\n M b.txt"
    );
    assert_eq!(copy.suggested_target("Again"), Target::Current);
    let sent = done(publish(&mut copy, "Again", Target::Current, &Access::Own));
    assert_eq!(host.says(&["rev-parse", "a-better-a"]), sent.commit);
    assert_eq!(host.says(&["show", "a-better-a:a.txt"]), "typed since");
    assert_eq!(copy.changed().unwrap(), []);
    // The first branch can be opened again beside it.
    let main = bench.open("main");
    assert_eq!(main.branch(), "main");
    assert_ne!(main.dir(), copy.dir());
}

#[cfg(unix)]
#[test]
fn links_and_programs_stay_what_they_are() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use vyron_git::online::Mode;
    let bench = Bench::new("modes", &[("run.sh", b"#!/bin/sh\n"), ("plain", b"x\n")]);
    let work = bench.host.work();
    let program = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(work.join("run.sh"), program.clone()).unwrap();
    symlink("plain", work.join("link")).unwrap();
    bench.host.commit("Modes");
    bench.host.send("main");

    let mut copy = bench.open("main");
    let folder = copy.folder();
    let run = std::fs::metadata(folder.join("run.sh")).unwrap();
    assert!(run.permissions().mode() & 0o100 != 0);
    assert_eq!(
        std::fs::read_link(folder.join("link")).unwrap(),
        Path::new("plain")
    );

    std::fs::write(folder.join("run.sh"), "#!/bin/sh\ntrue\n").unwrap();
    std::fs::set_permissions(folder.join("plain"), program).unwrap();
    std::fs::remove_file(folder.join("link")).unwrap();
    symlink("run.sh", folder.join("link")).unwrap();
    symlink("nowhere", folder.join("new-link")).unwrap();
    std::fs::write(folder.join("tool"), "#!/bin/sh\n").unwrap();
    let modes: Vec<(PathBuf, Mode)> = copy
        .changed()
        .unwrap()
        .into_iter()
        .map(|c| (c.path, c.mode))
        .collect();
    assert_eq!(
        modes,
        [
            ("link".into(), Mode::Link),
            ("new-link".into(), Mode::Link),
            ("plain".into(), Mode::Executable),
            ("run.sh".into(), Mode::Executable),
            ("tool".into(), Mode::File),
        ]
    );
    let paths = names(&copy.changed().unwrap());
    let tool = [PathBuf::from("tool")];
    let review = copy.review(&paths, &tool, "Modes", new("modes")).unwrap();
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    let tree = bench.host.says(&["ls-tree", "modes"]);
    let mode = |name: &str| {
        let line = tree.lines().find(|l| l.ends_with(&format!("\t{name}")));
        line.unwrap()[..6].to_owned()
    };
    for name in ["plain", "run.sh", "tool"] {
        assert_eq!(mode(name), "100755", "{name}");
    }
    assert_eq!(
        (mode("link"), mode("new-link")),
        ("120000".into(), "120000".into())
    );
    assert_eq!(bench.host.says(&["show", "modes:link"]), "run.sh");
}

#[test]
fn a_file_can_take_the_place_of_a_folder() {
    let bench = Bench::new(
        "place",
        &[("d/one", b"1\n"), ("d/two", b"2\n"), ("f", b"f\n")],
    );
    let mut copy = bench.open("main");
    let folder = copy.folder();
    std::fs::remove_dir_all(folder.join("d")).unwrap();
    std::fs::write(folder.join("d"), "now a file\n").unwrap();
    std::fs::remove_file(folder.join("f")).unwrap();
    std::fs::create_dir(folder.join("f")).unwrap();
    std::fs::write(folder.join("f/inside"), "in\n").unwrap();
    done(publish(&mut copy, "Turned", new("turned"), &Access::Own));
    assert_eq!(bench.host.says(&["show", "turned:d"]), "now a file");
    assert_eq!(bench.host.says(&["show", "turned:f/inside"]), "in");
    assert_eq!(copy.changed().unwrap(), []);
}

#[test]
fn what_cannot_be_published_is_told_and_refused() {
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 9\n";
    let bench = Bench::new(
        "special",
        &[
            (
                ".gitattributes",
                b"*.psd filter=lfs diff=lfs merge=lfs -text\n*.key filter=git-crypt\n",
            ),
            ("big.psd", pointer.as_bytes()),
        ],
    );
    // A submodule, that points to a commit found nowhere.
    let entry = format!("160000,{},vendor/lib", "1".repeat(40));
    bench
        .host
        .git(&["update-index", "--add", "--cacheinfo", &entry]);
    bench.host.git(&["commit", "-q", "-m", "A submodule"]);
    bench.host.send("main");

    let mut copy = bench.open("main");
    let folder = copy.folder();
    // What only points to the file is there as it is.
    assert_eq!(
        std::fs::read_to_string(folder.join("big.psd")).unwrap(),
        pointer
    );
    assert!(folder.join("vendor/lib").is_dir());
    let special = copy.special().unwrap();
    assert_eq!(special.lfs, [Path::new("big.psd")]);
    assert_eq!(special.submodules, [Path::new("vendor/lib")]);
    assert_eq!(copy.changed().unwrap(), []);

    std::fs::write(folder.join("big.psd"), "the real image").unwrap();
    std::fs::write(folder.join("new.psd"), "another").unwrap();
    std::fs::write(folder.join("nora.key"), "in clear").unwrap();
    std::fs::write(folder.join("vendor/lib/x"), "x").unwrap();
    std::fs::write(folder.join("ok.txt"), "ok\n").unwrap();
    std::fs::create_dir(folder.join("inner")).unwrap();
    told(&bench.host.home.0, &folder.join("inner"), &["init", "-q"]);
    std::fs::write(folder.join("inner/y"), "y").unwrap();
    let why = |copy: &Copy, name: &str| {
        let list = copy.changed().unwrap();
        let found = list.iter().find(|c| c.path == Path::new(name));
        found
            .unwrap_or_else(|| panic!("{name} in {list:?}"))
            .blocked
    };
    assert_eq!(why(&copy, "big.psd"), Some(Why::Lfs));
    assert_eq!(why(&copy, "new.psd"), Some(Why::Lfs));
    assert_eq!(why(&copy, "nora.key"), Some(Why::Filter));
    assert_eq!(why(&copy, "inner"), Some(Why::Repository));
    assert_eq!(why(&copy, "ok.txt"), None);
    for name in ["big.psd", "nora.key", "inner"] {
        let paths = [PathBuf::from("ok.txt"), PathBuf::from(name)];
        let answer = copy.review(&paths, &[], "No", new("no"));
        assert!(matches!(answer, Err(Fault::Blocked(p, _)) if p == Path::new(name)));
    }
    // A rule changed at the same time does not let it through.
    std::fs::write(folder.join(".gitattributes"), "*.txt filter=lfs\n").unwrap();
    let paths = [PathBuf::from(".gitattributes"), PathBuf::from("ok.txt")];
    let answer = copy.review(&paths, &[], "No", new("no"));
    assert_eq!(answer, Err(Fault::Blocked("ok.txt".into(), Why::Lfs)));
    by_hand(&bench, &copy, &["checkout", "-q", "--", ".gitattributes"]);

    let review = copy
        .review(&["ok.txt".into()], &[], "Ok", new("ok"))
        .unwrap();
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    // The rest of the project is as it was.
    assert_eq!(
        bench.host.says(&["diff", "--name-only", "main", "ok"]),
        "ok.txt"
    );
}

#[test]
fn a_folder_above_that_is_not_trusted_does_not_stop_the_copies() {
    let bench = Bench::new("above", &[("a.txt", b"a\n")]);
    // The person opened a folder that holds those of VYRON, their home for
    // one, and did not trust it.
    trust::distrust(&bench.place.0);
    let mut copy = bench.open("main");
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let sent = publish(&mut copy, "Above", new("above"), &Access::Own);
    assert_eq!(done(sent).branch, "above");
    assert!(vyron_git::Repo::discover(&copy.folder()).is_none());
}

#[cfg(unix)]
#[test]
fn nothing_the_repository_sets_is_run() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new(
        "quiet",
        &[
            (".gitattributes", b"*.txt filter=spy diff=spy merge=spy\n"),
            ("a.txt", b"a\n"),
            ("hooks/pre-push", b"no\n"),
        ],
    );
    let copy = bench.open("main");
    let mark = bench.place.0.join("it-ran");
    let spy = bench.place.0.join("spy.sh");
    std::fs::write(
        &spy,
        format!("#!/bin/sh\ntouch '{}'\ncat\n", mark.display()),
    )
    .unwrap();
    std::fs::set_permissions(&spy, std::fs::Permissions::from_mode(0o755)).unwrap();
    let spy = spy.to_str().unwrap();
    // As if a command of the project had set all this.
    let git = copy.dir().join("vyron-git");
    std::fs::create_dir_all(git.join("hooks")).unwrap();
    for hook in [
        "pre-push",
        "post-index-change",
        "reference-transaction",
        "post-checkout",
    ] {
        std::fs::copy(spy, git.join("hooks").join(hook)).unwrap();
    }
    let hooks = git.join("hooks");
    for (key, value) in [
        ("core.hooksPath", hooks.to_str().unwrap()),
        ("core.fsmonitor", spy),
        ("filter.spy.clean", spy),
        ("filter.spy.smudge", spy),
        ("filter.spy.process", spy),
        ("filter.spy.required", "true"),
        ("diff.spy.textconv", spy),
        ("diff.external", spy),
        ("diff.spy.command", spy),
        ("merge.spy.driver", spy),
    ] {
        by_hand(&bench, &copy, &["config", key, value]);
    }
    let _ = std::fs::remove_file(&mark);
    let dir = copy.dir().to_path_buf();
    drop(copy);

    let mut copy = Copy::resume(&dir).unwrap();
    // The rest of VYRON does not even see a repository there.
    assert!(vyron_git::Repo::discover(&copy.folder()).is_none());
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    std::fs::write(copy.folder().join("plain"), "c\n").unwrap();
    let changed = copy.changed().unwrap();
    // What this program would have made of the file is not known.
    assert_eq!(changed[0].blocked, Some(Why::Filter));
    let review = copy
        .review(&["plain".into()], &[], "Quiet", new("quiet"))
        .unwrap();
    let after = review.files()[0].after.clone().unwrap();
    assert_eq!(copy.content(&after).unwrap(), b"c\n");
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    copy.unpublished().unwrap();
    copy.special().unwrap();
    assert!(!mark.exists(), "a program of the repository was run");
}

#[test]
fn a_branch_of_the_host_is_never_replaced() {
    let bench = Bench::new("taken", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    bench.host.git(&["switch", "-q", "-c", "fix"]);
    bench
        .host
        .git(&["commit", "-q", "--allow-empty", "-m", "Theirs"]);
    bench.host.send("fix");
    let theirs = bench.host.says(&["rev-parse", "fix"]);
    // Git alone would move this one, as nothing would be lost.
    bench.host.says(&["branch", "same", "main"]);
    let mut copy = bench.open("main");
    std::fs::write(copy.folder().join("a.txt"), "mine\n").unwrap();
    // `fix/login` cannot be beside `fix` either.
    for (name, taken) in [("fix", "fix"), ("fix/login", "fix"), ("same", "same")] {
        let sent = publish(&mut copy, "Mine", new(name), &Access::Own);
        assert_eq!(sent, Sent::NameTaken(taken.into()), "{name}");
        assert!(!copy.is_pending());
        assert_eq!((copy.branch(), copy.changed().unwrap().len()), ("main", 1));
    }
    assert_eq!(bench.host.says(&["rev-parse", "fix"]), theirs);

    // The branch of the copy moves: with another file, and without a word.
    bench.host.git(&["switch", "-q", "main"]);
    std::fs::write(bench.host.work().join("b.txt"), "theirs\n").unwrap();
    bench.host.commit("Theirs too");
    bench.host.send("main");
    let theirs = bench.host.says(&["rev-parse", "main"]);
    let sent = publish(&mut copy, "Mine", Target::Current, &Access::Own);
    assert_eq!(sent, Sent::Moved);
    assert_eq!(bench.host.says(&["rev-parse", "main"]), theirs);
    // Rewritten, it is the same.
    bench
        .host
        .git(&["commit", "-q", "--amend", "-m", "Rewritten"]);
    bench.host.send("+main");
    let sent = publish(&mut copy, "Mine", Target::Current, &Access::Own);
    assert_eq!(sent, Sent::Moved);
    // A new branch is always possible, and has the work.
    done(publish(&mut copy, "Mine", new("mine"), &Access::Own));
    assert_eq!(bench.host.says(&["show", "mine:a.txt"]), "mine");

    // Deleted on the host, it is not made again without a word.
    bench.host.says(&["branch", "-D", "mine"]);
    std::fs::write(copy.folder().join("a.txt"), "more\n").unwrap();
    let sent = publish(&mut copy, "More", Target::Current, &Access::Own);
    assert_eq!(sent, Sent::Gone);
    assert!(!bench.host.has("mine"));
    // Under a name that the old one would forbid here.
    done(publish(&mut copy, "More", new("mine/again"), &Access::Own));
    assert_eq!(copy.branch(), "mine/again");
    assert_eq!(copy.changed().unwrap(), []);
}

#[test]
fn publishes_to_the_first_branch_when_the_person_wants() {
    let bench = Bench::new("current", &[("a.txt", b"a\n")]);
    let mut copy = bench.open("main");
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let sent = done(publish(&mut copy, "B", Target::Current, &Access::Own));
    assert_eq!((sent.branch.as_str(), sent.propose), ("main", None));
    assert_eq!(bench.host.says(&["rev-parse", "main"]), sent.commit);
    assert_eq!(bench.host.says(&["rev-list", "--count", "main"]), "3");
}

#[test]
fn a_review_says_what_is_missing() {
    let bench = Bench::new("review", &[("a.txt", b"a\n")]);
    let mut copy = bench.open("main");
    let all = |copy: &Copy| names(&copy.changed().unwrap());
    let answer = copy.review(&[], &[], "Nothing", new("x"));
    assert_eq!(answer, Err(Fault::Nothing));
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    assert_eq!(
        copy.review(&all(&copy), &[], " \n", new("x")),
        Err(Fault::NoMessage)
    );
    assert_eq!(
        copy.review(&all(&copy), &[], "B", new("a..b")),
        Err(Fault::BadBranch("a..b".into()))
    );
    assert_eq!(
        copy.review(&all(&copy), &[], "B", new("main")),
        Err(Fault::BranchTaken("main".into()))
    );
    // What was staged by hand stays staged, and is not sent unseen.
    std::fs::write(copy.folder().join("staged.txt"), "s\n").unwrap();
    by_hand(&bench, &copy, &["add", "staged.txt"]);
    let review = copy.review(&["a.txt".into()], &[], "B", new("x")).unwrap();
    assert_eq!(names(review.files()), [Path::new("a.txt")]);
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    assert_eq!(
        by_hand(&bench, &copy, &["status", "--short"]),
        "A  staged.txt"
    );
    // Taken out of Git by hand, and still there: nothing to publish.
    by_hand(
        &bench,
        &copy,
        &["rm", "-q", "--cached", "staged.txt", "a.txt"],
    );
    let review = copy.review(&["a.txt".into()], &[], "No", Target::Current);
    assert_eq!(review, Err(Fault::Nothing));
}

#[test]
fn the_commits_made_by_hand_are_told_and_go_too() {
    let bench = Bench::new("by-hand", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    std::fs::write(copy.folder().join("b.txt"), "by hand\n").unwrap();
    by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "By hand"]);
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(copy.unpublished().unwrap().commits, 1);
    std::fs::write(copy.folder().join("a.txt"), "reviewed\n").unwrap();
    let paths = [PathBuf::from("a.txt")];
    let review = copy.review(&paths, &[], "Reviewed", new("both")).unwrap();
    assert_eq!(review.commits().len(), 1);
    assert_eq!(review.commits()[0].subject, "By hand");
    assert_eq!(names(review.earlier()), [Path::new("b.txt")]);
    // One more commit since the review: it was not seen.
    by_hand(
        &bench,
        &copy,
        &["commit", "-q", "--allow-empty", "-m", "Late"],
    );
    let sent = copy.publish(review.confirm(), &Access::Own, &mut on);
    assert_eq!(sent, Sent::NotSent(Fault::Changed));
    assert!(!bench.host.has("both"));
    let review = copy.review(&paths, &[], "Reviewed", new("both")).unwrap();
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    assert_eq!(bench.host.says(&["rev-list", "--count", "main..both"]), "3");

    // They can also go alone.
    by_hand(
        &bench,
        &copy,
        &["commit", "-q", "--allow-empty", "-m", "Alone"],
    );
    let review = copy.review(&[], &[], "", Target::Current).unwrap();
    assert_eq!(review.author(), None);
    done(copy.publish(review.confirm(), &Access::Own, &mut on));
    assert_eq!(
        bench.host.says(&["log", "-1", "--format=%s", "both"]),
        "Alone"
    );
    assert!(copy.unpublished().unwrap().is_empty());

    // On another branch, taken by hand, VYRON does not publish.
    by_hand(&bench, &copy, &["switch", "-q", "-c", "other"]);
    let answer = copy.review(&[], &[], "", Target::Current);
    assert_eq!(answer, Err(Fault::Switched("other".into())));
}

#[test]
fn stopped_an_opening_leaves_nothing() {
    let bench = Bench::new("cancel", &[("a.txt", b"a\n")]);
    // Stopped a little later each time, until it goes to the end.
    for calls in (0..8).chain([12, 20, 50, 100, i32::MAX]) {
        let mut left = calls;
        let answer = Copy::open(
            &bench.place.0,
            &bench.address(),
            "main",
            &Access::Own,
            &mut |_| {
                left -= 1;
                left >= 0
            },
        );
        match answer {
            Err(e) => assert_eq!(e, Fault::Cancelled),
            Ok(copy) => {
                assert_eq!(copy.changed().unwrap(), []);
                return;
            }
        }
        let left: Vec<_> = std::fs::read_dir(&bench.place.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| n != "no-config")
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }
}

#[test]
fn a_publication_cut_short_is_settled_after_a_restart() {
    let bench = Bench::new("restart", &[("a.txt", b"a\n")]);
    let mut copy = bench.open("main");
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let paths = names(&copy.changed().unwrap());
    let review = copy.review(&paths, &[], "B", new("cut")).unwrap();
    // Stopped as soon as it is on its way: it may have arrived, or not.
    let sent = copy.publish(review.confirm(), &Access::Own, &mut |_| false);
    assert_eq!(sent, Sent::Unsure(Some(Fault::Cancelled)));
    let dir = copy.dir().to_path_buf();
    drop(copy);

    let mut copy = Copy::resume(&dir).unwrap();
    assert!(copy.is_pending());
    assert_eq!(copy.review(&paths, &[], "B", new("x")), Err(Fault::Pending));
    let sent = copy.settle(&Access::Own, &mut on).unwrap();
    assert!(!copy.is_pending());
    if bench.host.has("cut") {
        done(sent);
        assert_eq!(copy.branch(), "cut");
        assert_eq!(copy.changed().unwrap(), []);
    } else {
        assert_eq!(sent, Sent::NotSent(Fault::Lost));
        assert_eq!(copy.branch(), "main");
        assert_eq!(names(&copy.changed().unwrap()), paths);
    }
    assert_eq!(copy.settle(&Access::Own, &mut on), None);
}

#[test]
fn a_copy_with_unpublished_work_is_not_removed() {
    let bench = Bench::new("remove", &[("a.txt", b"a\n"), (".gitignore", b"*.log\n")]);
    let mut copy = bench.open("main");
    let dir = copy.dir().to_path_buf();
    std::fs::write(copy.folder().join("new.txt"), "work\n").unwrap();
    std::fs::write(copy.folder().join("debug.log"), "log\n").unwrap();
    let work = copy.unpublished().unwrap();
    assert_eq!(work.files, [Path::new("new.txt")]);
    assert_eq!(work.ignored, [Path::new("debug.log")]);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    assert!(dir.join("app/new.txt").is_file());

    // Work put aside, or committed by hand on another branch, counts too.
    copy = Copy::resume(&dir).unwrap();
    by_hand(&bench, &copy, &["stash", "-q", "-u"]);
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    copy = Copy::resume(&dir).unwrap();
    by_hand(&bench, &copy, &["stash", "drop", "-q"]);
    by_hand(&bench, &copy, &["switch", "-q", "-c", "side"]);
    by_hand(
        &bench,
        &copy,
        &["commit", "-q", "--allow-empty", "-m", "Side"],
    );
    by_hand(&bench, &copy, &["switch", "-q", "main"]);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    copy = Copy::resume(&dir).unwrap();
    by_hand(&bench, &copy, &["branch", "-q", "-D", "side"]);
    // What Git ignores is asked about, then goes to the Trash with the rest.
    let also = Agreed {
        ignored: vec!["debug.log".into()],
        apart: vec![],
    };
    let mut none = |_: &Path| panic!("nobody agreed");
    let answer = copy.remove(None, true, &mut none);
    assert_eq!(answer, Ok(Removed::Ask(also.clone())));
    copy = Copy::resume(&dir).unwrap();
    let trash = Folder::new("trash");
    let mut take = |dir: &Path| {
        std::fs::rename(dir, trash.0.join("one")).unwrap();
        Ok(())
    };
    let name = dir.file_name().unwrap().to_str().unwrap().to_owned();
    let answer = copy.remove(Some(&also), true, &mut take);
    assert_eq!(answer, Ok(Removed::InTrash(name)));
    let log = trash.0.join("one/app/debug.log");
    assert_eq!(std::fs::read_to_string(log).unwrap(), "log\n");
    let left: Vec<_> = std::fs::read_dir(&bench.place.0)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n != "no-config")
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(Copy::resume(&dir).err(), Some(Fault::Gone));
    assert!(bench.host.has("main"));
}

#[test]
fn work_in_a_submodule_keeps_the_copy() {
    let bench = Bench::new("submodule", &[("a.txt", b"a\n")]);
    let entry = format!("160000,{},vendor/lib", "1".repeat(40));
    bench
        .host
        .git(&["update-index", "--add", "--cacheinfo", &entry]);
    bench.host.git(&["commit", "-q", "-m", "A submodule"]);
    bench.host.send("main");
    let copy = bench.open("main");
    let dir = copy.dir().to_path_buf();
    assert!(copy.unpublished().unwrap().is_empty());
    // Git says nothing of what is in there, and it is nowhere else.
    let inside = copy.folder().join("vendor/lib/work.txt");
    std::fs::write(&inside, "work\n").unwrap();
    assert_eq!(copy.changed().unwrap(), []);
    let work = copy.unpublished().unwrap();
    assert_eq!(work.inside, [Path::new("vendor/lib")]);
    assert!(!work.is_empty());
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    assert!(inside.is_file());
    std::fs::remove_file(&inside).unwrap();
    removed(Copy::resume(&dir).unwrap()).unwrap();
}

#[test]
fn a_copy_on_a_branch_without_a_commit_still_tells_its_work() {
    let bench = Bench::new("unborn", &[("a.txt", b"a\n")]);
    let copy = bench.open("main");
    by_hand(&bench, &copy, &["switch", "-q", "--orphan", "fresh"]);
    assert_eq!(copy.unpublished().unwrap().commits, 0);
}

#[test]
fn a_file_whose_lines_end_otherwise_is_not_a_change() {
    let bench = Bench::new("endings", &[("run.bat", b"echo a\r\necho b\r\n")]);
    // The rule came after the file, that nobody wrote again.
    std::fs::write(
        bench.host.work().join(".gitattributes"),
        "*.bat text eol=crlf\n",
    )
    .unwrap();
    bench.host.git(&["add", ".gitattributes"]);
    bench.host.git(&["commit", "-q", "-m", "A rule"]);
    bench.host.send("main");
    let copy = bench.open("main");
    // What it is on the disk is what the host has.
    assert_eq!(
        std::fs::read(copy.folder().join("run.bat")).unwrap(),
        b"echo a\r\necho b\r\n"
    );
    assert_eq!(copy.changed().unwrap(), []);
    assert!(copy.unpublished().unwrap().is_empty());
    std::fs::write(copy.folder().join("run.bat"), "echo c\r\n").unwrap();
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("run.bat")]);
}

#[test]
fn a_file_taken_out_of_the_project_and_ignored_goes_away_online() {
    let bench = Bench::new("untrack", &[("config.ini", b"mine=1\n")]);
    let mut copy = bench.open("main");
    by_hand(&bench, &copy, &["rm", "-q", "--cached", "config.ini"]);
    std::fs::write(copy.folder().join(".gitignore"), "config.ini\n").unwrap();
    let list = copy.changed().unwrap();
    let change = |name: &str| list.iter().find(|c| c.path == Path::new(name)).unwrap();
    assert_eq!(change("config.ini").change, Change::Deleted);
    done(publish(&mut copy, "Mine alone", new("alone"), &Access::Own));
    assert_eq!(
        bench
            .host
            .says(&["ls-tree", "-r", "--name-only", "alone", "config.ini"]),
        ""
    );
    assert!(copy.folder().join("config.ini").is_file());
    assert_eq!(copy.changed().unwrap(), []);
}

#[test]
fn a_branch_made_by_hand_in_the_way_is_told_before_anything_leaves() {
    let bench = Bench::new("way", &[("a.txt", b"a\n")]);
    let mut copy = bench.open("main");
    by_hand(&bench, &copy, &["branch", "fix"]);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let paths = names(&copy.changed().unwrap());
    let answer = copy.review(&paths, &[], "B", new("fix/login"));
    assert_eq!(answer, Err(Fault::BranchTaken("fix".into())));

    // Made after the review: the copy follows all the same, and the branch
    // stays, under another name.
    by_hand(&bench, &copy, &["branch", "-D", "fix"]);
    let review = copy.review(&paths, &[], "B", new("fix/login")).unwrap();
    by_hand(&bench, &copy, &["branch", "fix"]);
    let sent = done(copy.publish(review.confirm(), &Access::Own, &mut on));
    assert_eq!(sent.kept, ["fix-saved"]);
    assert_eq!(copy.branch(), "fix/login");
    assert_eq!(
        by_hand(&bench, &copy, &["branch", "--show-current"]),
        "fix/login"
    );
    assert_eq!(copy.changed().unwrap(), []);
}

#[test]
fn a_branch_moved_back_on_the_host_is_not_filled_again() {
    let bench = Bench::new("back", &[("a.txt", b"a\n")]);
    let mut copy = bench.open("main");
    let first = bench.host.says(&["rev-parse", "main"]);
    bench.host.git(&["reset", "-q", "--hard", "HEAD~1"]);
    bench.host.send("+main");
    let theirs = bench.host.says(&["rev-parse", "main"]);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let sent = publish(&mut copy, "B", Target::Current, &Access::Own);
    assert_eq!(sent, Sent::Moved);
    assert_eq!(bench.host.says(&["rev-parse", "main"]), theirs);

    bench.host.says(&["update-ref", "refs/heads/main", &first]);

    // Also when the copy has the commit it went back to.
    std::fs::write(copy.folder().join("a.txt"), "one\n").unwrap();
    let one = done(publish(&mut copy, "One", new("two"), &Access::Own));
    std::fs::write(copy.folder().join("a.txt"), "two\n").unwrap();
    done(publish(&mut copy, "Two", Target::Current, &Access::Own));
    bench
        .host
        .says(&["update-ref", "refs/heads/two", &one.commit]);
    std::fs::write(copy.folder().join("a.txt"), "three\n").unwrap();
    let sent = publish(&mut copy, "Three", Target::Current, &Access::Own);
    assert_eq!(sent, Sent::Moved);
    assert_eq!(bench.host.says(&["rev-parse", "two"]), one.commit);
}

#[test]
fn every_commit_made_by_hand_is_told_and_not_their_sum_alone() {
    let bench = Bench::new(
        "past",
        &[
            ("a.txt", b"a\n"),
            (".gitattributes", b"*.key filter=git-crypt\n"),
        ],
    );
    let copy = bench.open("main");
    // What one adds, the next one takes away.
    let passing = |name: &str| {
        std::fs::write(copy.folder().join(name), "in clear\n").unwrap();
        by_hand(&bench, &copy, &["add", "."]);
        by_hand(&bench, &copy, &["commit", "-q", "-m", "It comes"]);
        by_hand(&bench, &copy, &["rm", "-q", name]);
        by_hand(&bench, &copy, &["commit", "-q", "-m", "It goes"]);
    };
    passing("passing.txt");
    let review = copy.review(&[], &[], "", new("past")).unwrap();
    assert_eq!(names(review.earlier()), <[PathBuf; 0]>::default());
    let past: Vec<_> = review
        .past()
        .iter()
        .map(|p| (p.subject.as_str(), names(&p.files), p.files[0].change))
        .collect();
    let file = vec![PathBuf::from("passing.txt")];
    assert_eq!(
        past,
        [
            ("It goes", file.clone(), Change::Deleted),
            ("It comes", file, Change::Added)
        ]
    );
    let there = review.past()[1].files[0].after.clone().unwrap();
    assert_eq!(copy.content(&there).unwrap(), b"in clear\n");
    // A program was to hide this one: it would be read in clear.
    passing("nora.key");
    let answer = copy.review(&[], &[], "", new("past"));
    assert_eq!(answer, Err(Fault::Blocked("nora.key".into(), Why::Filter)));
}

#[test]
fn a_project_with_long_hashes_or_without_a_commit() {
    let home = Folder::new("sha256");
    let dir = home.0.join("long");
    std::fs::create_dir(&dir).unwrap();
    let init = ["init", "-q", "-b", "main", "--object-format=sha256"];
    told(&home.0, &dir, &init);
    let address = Address::for_tests(&dir);
    let place = home.0.join("place");
    let open = || Copy::open(&place, &address, "main", &Access::Own, &mut on);
    assert_eq!(open().err(), Some(Fault::Empty));
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    told(&home.0, &dir, &["add", "."]);
    told(&home.0, &dir, &["commit", "-q", "-m", "A"]);
    let mut copy = open().unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let sent = done(publish(&mut copy, "B", new("long"), &Access::Own));
    assert_eq!(sent.commit.len(), 64);
    assert_eq!(told(&home.0, &dir, &["rev-parse", "long"]), sent.commit);
}

#[test]
fn what_an_opening_left_is_swept_and_nothing_else() {
    let bench = Bench::new("sweep", &[]);
    let copy = bench.open("main");
    let half = bench.place.0.join("app-00000000.partial");
    std::fs::create_dir_all(half.join("vyron-git")).unwrap();
    std::fs::write(bench.place.0.join("notes"), "mine").unwrap();
    Copy::sweep(&bench.place.0);
    assert!(!half.exists());
    assert!(!bench.place.0.join("app-00000000.lock").exists());
    assert!(copy.folder().is_dir() && bench.place.0.join("notes").is_file());
}

// With a server, and a token.

/// A token made here, so that no file holds what looks like one.
fn token() -> String {
    format!("t{}k{}", std::process::id(), "0f".repeat(12))
}

/// A server that wants a token, the address of its project, and the access.
fn served(host: &Host) -> (Server, Address, Access) {
    let server = Server::new(host, "git", &token());
    let address = Address::parse(&server.url("app.git")).unwrap();
    let access = Access::token(&address, None, Secret::new(&token()).unwrap()).unwrap();
    (server, address, access)
}

/// The token is in no file under `folder`, in any form.
fn no_token_in(folder: &Path) {
    use base64::Engine;
    let encode = |t: String| base64::engine::general_purpose::STANDARD.encode(t);
    let forms = [token(), encode(token()), encode(format!("git:{}", token()))];
    let files = files_of(folder);
    assert!(files.len() > 5);
    for file in files {
        let bytes = std::fs::read(&file).unwrap_or_default();
        for form in &forms {
            let found = bytes.windows(form.len()).any(|w| w == form.as_bytes());
            assert!(!found, "{}", file.display());
        }
    }
}

#[test]
fn a_private_project_wants_the_token_and_no_file_has_it() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("token", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let wrong = Secret::new(&format!("{}x", token())).unwrap();
    let wrong = Access::token(&address, None, wrong).unwrap();
    // The sign-in of the person can open a window on the other systems.
    let own = cfg!(target_os = "linux").then_some(&Access::Own);
    for access in own.into_iter().chain([&wrong]) {
        let answer = Copy::open(&bench.place.0, &address, "main", access, &mut on);
        let fault = answer.err().unwrap();
        assert_eq!(fault, Fault::SignIn);
        assert!(!format!("{fault:?} {fault}").contains(&token()));
    }
    let known = branches(&address, &access, &mut on).unwrap();
    assert_eq!(known.branches, ["main"]);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    // Large enough for Git to send it in pieces.
    let noise: Vec<u8> = (0..3_000_000_u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    std::fs::write(copy.folder().join("noise.bin"), &noise).unwrap();
    let sent = done(publish(&mut copy, "B", new("private"), &access));
    assert_eq!(bench.host.says(&["rev-parse", "private"]), sent.commit);
    assert!(!format!("{copy:?}").contains(&token()));
    no_token_in(&bench.place.0);
    // The token is asked for: without it, the host said no.
    let seen = server.seen();
    assert!(own.is_none() || seen.iter().any(|s| s.authorization.is_none()));
    let pushes: Vec<_> = seen
        .iter()
        .filter(|s| s.line.contains("git-receive-pack"))
        .collect();
    assert!(!pushes.is_empty() && pushes.iter().all(|s| s.authorization.is_some()));
}

#[test]
fn another_server_never_sees_the_token() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("redirect", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let other = Server::new(&bench.host, "git", &token());
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();

    server.set(Mood::Redirects(format!("http://{}", other.address)));
    let answer = branches(&address, &access, &mut on);
    assert_eq!(answer.err(), Some(Fault::Elsewhere));
    for target in [new("x"), Target::Current] {
        let sent = publish(&mut copy, "B", target, &access);
        assert_eq!(sent, Sent::NotSent(Fault::Elsewhere));
        assert!(!copy.is_pending());
    }
    assert!(other.seen().is_empty(), "{:?}", other.seen());
    // Given by mistake for the other one, it does not leave either.
    let there = Address::parse(&other.url("app.git")).unwrap();
    let answer = branches(&there, &access, &mut on);
    assert_eq!(answer.err(), Some(Fault::OtherHost));
    assert!(other.seen().is_empty());
}

#[test]
fn the_ending_the_host_wants_is_found() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("ending", &[("a.txt", b"a\n")]);
    let (server, _, access) = served(&bench.host);
    server.set(Mood::WantsEnding);
    let short = Address::parse(&server.url("app")).unwrap();
    assert!(!short.url().ends_with(".git"));
    let copy = Copy::open(&bench.place.0, &short, "main", &access, &mut on).unwrap();
    assert!(copy.address().url().ends_with("/app.git"));
    let dir = copy.dir().to_path_buf();
    drop(copy);
    let copy = Copy::resume(&dir).unwrap();
    assert!(copy.address().url().ends_with("/app.git"));
}

#[test]
fn a_lost_answer_is_looked_for_and_nothing_is_sent_twice() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lost", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    let pushes = || {
        let seen = server.seen();
        let posts = seen.iter().filter(|s| s.line.starts_with("POST"));
        posts.filter(|s| s.line.contains("receive-pack")).count()
    };
    // Lost before it arrived: nothing was sent, the copy is as before.
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    server.set(Mood::CutsBefore);
    let sent = publish(&mut copy, "B", new("lost"), &access);
    assert_eq!(sent, Sent::NotSent(Fault::Lost));
    assert!(!bench.host.has("lost") && !copy.is_pending());
    assert_eq!(copy.changed().unwrap().len(), 1);
    // Lost after: the host is asked, and has it.
    server.set(Mood::CutsAfter);
    let before = pushes();
    done(publish(&mut copy, "B", new("lost"), &access));
    assert_eq!(pushes(), before + 1);
    assert_eq!(copy.branch(), "lost");

    // The host has it, but does not answer any more; then VYRON is closed.
    std::fs::write(copy.folder().join("a.txt"), "c\n").unwrap();
    let paths = names(&copy.changed().unwrap());
    let review = copy.review(&paths, &[], "C", Target::Current).unwrap();
    server.set(Mood::Leaves);
    let sent = copy.publish(review.confirm(), &access, &mut on);
    assert!(
        matches!(sent, Sent::Unsure(Some(Fault::Network(_)))),
        "{sent:?}"
    );
    let dir = copy.dir().to_path_buf();
    drop(copy);
    copy = Copy::resume(&dir).unwrap();
    assert!(copy.is_pending());
    assert!(!copy.unpublished().unwrap().is_empty());
    // Still away: it stays to be known.
    let sent = copy.settle(&access, &mut on).unwrap();
    assert!(matches!(sent, Sent::Unsure(Some(_))) && copy.is_pending());
    server.set(Mood::Good);
    done(copy.settle(&access, &mut on).unwrap());
    assert_eq!(copy.changed().unwrap(), []);
    assert_eq!(bench.host.says(&["show", "lost:a.txt"]), "c");
    assert_eq!(pushes(), before + 2);
}

/// Publishes to the current branch, stopped at once, until the host has it.
fn sent_without_an_answer(bench: &Bench, server: &Server, copy: &mut Copy, access: &Access) {
    server.set(Mood::CutsAfter);
    let paths = names(&copy.changed().unwrap());
    let review = copy.review(&paths, &[], "Mine", Target::Current).unwrap();
    let before = bench.host.says(&["rev-parse", "main"]);
    let sent = copy.publish(review.confirm(), access, &mut |_| {
        bench.host.says(&["rev-parse", "main"]) == before
    });
    assert_eq!(sent, Sent::Unsure(Some(Fault::Cancelled)));
    server.set(Mood::Good);
}

/// Publishes to a new branch, stopped at once, once the host has it.
fn sent_to(bench: &Bench, server: &Server, copy: &mut Copy, access: &Access, name: &str) {
    server.set(Mood::CutsAfter);
    let paths = names(&copy.changed().unwrap());
    let review = copy.review(&paths, &[], "Mine", new(name)).unwrap();
    let sent = copy.publish(review.confirm(), access, &mut |_| !bench.host.has(name));
    assert_eq!(sent, Sent::Unsure(Some(Fault::Cancelled)));
    assert_eq!(copy.pending_branch(), Some(name));
    server.set(Mood::Good);
}

#[test]
fn a_commit_made_by_hand_meanwhile_is_kept() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("kept", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    let commit = |copy: &Copy, message: &str| {
        by_hand(
            &bench,
            copy,
            &["commit", "-q", "--allow-empty", "-m", message],
        );
        by_hand(&bench, copy, &["rev-parse", "HEAD"])
    };
    // To a new branch: that of the copy goes away.
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    sent_to(&bench, &server, &mut copy, &access, "one");
    let mine = commit(&copy, "Meanwhile");
    let sent = done(copy.settle(&access, &mut on).unwrap());
    assert_eq!(sent.kept, ["main-saved"]);
    assert_eq!(by_hand(&bench, &copy, &["rev-parse", "main-saved"]), mine);
    assert_eq!(copy.unpublished().unwrap().commits, 1);
    // To the same branch, and on no branch at all.
    by_hand(&bench, &copy, &["branch", "-D", "main-saved"]);
    std::fs::write(copy.folder().join("a.txt"), "c\n").unwrap();
    let paths = names(&copy.changed().unwrap());
    let review = copy.review(&paths, &[], "C", Target::Current).unwrap();
    server.set(Mood::Leaves);
    let sent = copy.publish(review.confirm(), &access, &mut on);
    assert!(matches!(sent, Sent::Unsure(_)), "{sent:?}");
    server.set(Mood::Good);
    let on_it = commit(&copy, "On the branch");
    by_hand(&bench, &copy, &["switch", "-q", "--detach"]);
    let alone = commit(&copy, "On none");
    let sent = done(copy.settle(&access, &mut on).unwrap());
    assert_eq!(sent.kept, ["one-saved", "one-saved-2"]);
    assert_eq!(by_hand(&bench, &copy, &["rev-parse", "one-saved"]), on_it);
    assert_eq!(by_hand(&bench, &copy, &["rev-parse", "one-saved-2"]), alone);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
}

#[test]
fn a_branch_merged_and_deleted_since_was_sent() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("merged", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let (server, address, access) = served(&bench.host);
    for merged in [true, false] {
        let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
        ready(&copy);
        std::fs::write(copy.folder().join("a.txt"), format!("mine {merged}\n")).unwrap();
        sent_to(&bench, &server, &mut copy, &access, "cut");
        // The colleague merges it as one commit, or does something else.
        if merged {
            std::fs::write(bench.host.work().join("a.txt"), "mine true\n").unwrap();
        }
        std::fs::write(bench.host.work().join("b.txt"), format!("{merged}\n")).unwrap();
        bench.host.commit("Theirs");
        bench.host.send("main");
        bench.host.says(&["branch", "-D", "cut"]);
        let sent = copy.settle(&access, &mut on).unwrap();
        if merged {
            let sent = done(sent);
            assert_eq!((sent.branch.as_str(), sent.page), ("cut", None));
            assert!(copy.unpublished().unwrap().is_empty());
        } else {
            // It may never have come: the person is asked.
            assert_eq!(sent, Sent::Unsure(None));
            assert!(copy.is_pending());
        }
    }
}

#[test]
fn what_a_colleague_added_since_does_not_hide_what_was_sent() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("over", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    // A branch that left before the copy, and comes back after.
    bench.host.git(&["branch", "side", "HEAD~1"]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "mine\n").unwrap();
    sent_without_an_answer(&bench, &server, &mut copy, &access);
    bench
        .host
        .git(&["pull", "-q", "--ff-only", "../app.git", "main"]);
    bench.host.git(&["switch", "-q", "side"]);
    for n in 0..5 {
        std::fs::write(bench.host.work().join(format!("side{n}")), "s\n").unwrap();
        bench.host.commit("Side");
    }
    let side = bench.host.git(&["rev-parse", "HEAD"]);
    bench.host.git(&["switch", "-q", "main"]);
    bench
        .host
        .git(&["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
    bench.host.send("main");
    let merge = bench.host.git(&["rev-parse", "HEAD"]);
    done(copy.settle(&access, &mut on).unwrap());
    // That commit came alone, not the history of the other branch.
    let has = |id: &str| {
        let object = format!("{id}^{{commit}}");
        host::git(&bench.host.home.0, &copy.folder())
            .args(["cat-file", "-e", &object])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(has(&merge) && !has(&side));
    // And the next publication to this branch says it moved.
    std::fs::write(copy.folder().join("a.txt"), "again\n").unwrap();
    let sent = publish(&mut copy, "Again", Target::Current, &access);
    assert_eq!(sent, Sent::Moved);
}

#[test]
fn what_cannot_be_told_is_left_to_the_person() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("unsure", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    for sent in [true, false] {
        let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
        ready(&copy);
        std::fs::write(copy.folder().join("a.txt"), format!("mine {sent}\n")).unwrap();
        sent_without_an_answer(&bench, &server, &mut copy, &access);
        // The same file, changed again over it.
        bench
            .host
            .git(&["pull", "-q", "--ff-only", "../app.git", "main"]);
        std::fs::write(bench.host.work().join("a.txt"), format!("theirs {sent}\n")).unwrap();
        bench.host.commit("Theirs");
        bench.host.send("main");
        assert_eq!(copy.settle(&access, &mut on), Some(Sent::Unsure(None)));
        assert!(copy.is_pending());
        copy.decide(sent).unwrap();
        assert!(!copy.is_pending());
        assert_eq!(copy.changed().unwrap().is_empty(), sent);
        // The next turn needs the place.
        by_hand(&bench, &copy, &["checkout", "-q", "--", "."]);
        removed(copy).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn the_words_of_a_host_that_refuses_are_told_without_the_token() {
    use std::os::unix::fs::PermissionsExt;
    if !can_serve() {
        return;
    }
    let bench = Bench::new("refused", &[("a.txt", b"a\n")]);
    let (_server, address, access) = served(&bench.host);
    let hook = bench.host.bare().join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let say = |words: &str| {
        let text = format!("#!/bin/sh\necho \"{words} $SEEN_AUTHORIZATION\" >&2\nexit 1\n");
        std::fs::write(&hook, text).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    say("A name is missing.");
    let sent = publish(&mut copy, "B", new("no"), &access);
    let Sent::NotSent(Fault::Refused(words)) = sent else {
        panic!("{sent:?}");
    };
    assert_eq!(
        words,
        "A name is missing. Basic ***\npre-receive hook declined"
    );
    say("You are not allowed to push code to protected branches.");
    let sent = publish(&mut copy, "B", Target::Current, &access);
    assert!(matches!(sent, Sent::Protected(_)), "{sent:?}");
    assert!(!copy.is_pending());
    assert_eq!(copy.changed().unwrap().len(), 1);
}

#[test]
fn a_known_host_gives_the_page_that_proposes_the_branch() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("page", &[("a.txt", b"a\n")]);
    std::fs::create_dir(bench.host.home.0.join("nora")).unwrap();
    std::fs::rename(bench.host.bare(), bench.host.home.0.join("nora/app.git")).unwrap();
    let server = Server::new(&bench.host, "git", &token());
    let address = Address::parse_as(&server.url("nora/app"), Some(Kind::Gitea)).unwrap();
    let access = Access::token(&address, None, Secret::new(&token()).unwrap()).unwrap();
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    std::fs::write(copy.folder().join("a.txt"), "b\n").unwrap();
    let sent = done(publish(&mut copy, "B", new("fix/a"), &access));
    assert_eq!(
        sent.propose.unwrap(),
        server.url("nora/app/compare/main...fix/a")
    );
    assert_eq!(sent.page.unwrap(), server.url("nora/app/src/branch/fix/a"));
}

/// Says how long the opening takes, and what it leaves on the disk:
/// `cargo test -p vyron-git --test online thousand -- --nocapture`.
#[test]
fn opens_a_project_of_a_thousand_files() {
    let bench = Bench::new("thousand", &[]);
    let work = bench.host.work();
    let mut size = 0;
    for n in 0..1_000 {
        let dir = work.join(format!("src/part{}", n % 40));
        std::fs::create_dir_all(&dir).unwrap();
        let text: String = (0..100)
            .map(|l| {
                format!(
                    "pub const N{n}_{l}: u64 = {};\n",
                    (n * 7_919 + l * 104_729) % 99_991
                )
            })
            .collect();
        size += text.len();
        std::fs::write(dir.join(format!("file{n}.rs")), text).unwrap();
    }
    bench.host.commit("A thousand files");
    bench.host.send("main");
    let start = std::time::Instant::now();
    let copy = bench.open("main");
    let took = start.elapsed();
    let bytes = |folder: &Path| -> u64 {
        let files = files_of(folder);
        files.iter().map(|f| f.metadata().unwrap().len()).sum()
    };
    let start = std::time::Instant::now();
    assert_eq!(copy.changed().unwrap(), []);
    let looked = start.elapsed();
    assert_eq!(files_of(&copy.folder()).len(), 1_002);
    println!(
        "1001 files, {size} bytes: opened in {took:?}, {} bytes on the disk \
         ({} of files, {} of Git); changes looked for in {looked:?}",
        bytes(copy.dir()),
        bytes(&copy.folder()),
        bytes(&copy.dir().join("vyron-git")),
    );
}
