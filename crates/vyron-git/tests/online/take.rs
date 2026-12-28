//! What others changed online, brought in: nothing of the person is lost,
//! whatever moment it stops at.

use super::back::closed;
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vyron_git::online::{ClashKind, Halfway, How, Incoming, Look, Side, Sides, Taken};

/// Has the host write down each push that is neither a new branch nor the
/// next commits of one, but for those of the colleague.
pub fn watch(bench: &Bench) {
    let hook = bench.host.bare().join("hooks/update");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let text = "#!/bin/sh\n\
        test -n \"$COLLEAGUE\" && exit 0\n\
        case \"$2\" in *[!0]*) ;; *) exit 0 ;; esac\n\
        git merge-base --is-ancestor \"$2\" \"$3\" || echo \"$1\" >> forced\n\
        exit 0\n";
    std::fs::write(&hook, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Nothing VYRON sent replaced anything.
        let forced = std::fs::read_to_string(self.host.bare().join("forced"));
        if let Ok(forced) = forced
            && !std::thread::panicking()
        {
            panic!("replaced by force: {forced}");
        }
    }
}

pub fn sides() -> Sides {
    Sides {
        mine: "your version".into(),
        before: "before".into(),
        online: "online".into(),
    }
}

pub fn look(copy: &mut Copy) -> Incoming {
    look_from(copy, None)
}

pub fn look_from(copy: &mut Copy, from: Option<&str>) -> Incoming {
    match copy.look(from, &Access::Own, &mut on).unwrap() {
        Look::New(incoming) => incoming,
        other => panic!("{other:?}"),
    }
}

pub fn take(copy: &mut Copy) -> Taken {
    let incoming = look(copy);
    copy.take(incoming, &sides(), &mut on).unwrap()
}

/// A file as the disk has it: whether it can be run, then its bytes, or
/// where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum There {
    File(bool, Vec<u8>),
    Link(PathBuf),
}

/// All there is to compare of a copy: the files, the branch, what it started
/// from, the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    files: BTreeMap<PathBuf, There>,
    git: Vec<String>,
}

impl State {
    /// Without the names of the branches: a command can have made one.
    pub fn files_and_index(&self) -> impl PartialEq + std::fmt::Debug + '_ {
        (&self.files, &self.git[0], &self.git[1], &self.git[3])
    }
}

pub fn state(bench: &Bench, copy: &Copy) -> State {
    let folder = copy.folder();
    let there = |path: PathBuf| {
        let meta = std::fs::symlink_metadata(&path).unwrap();
        let there = if meta.is_symlink() {
            There::Link(std::fs::read_link(&path).unwrap())
        } else {
            #[cfg(unix)]
            let runs = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o100 != 0;
            #[cfg(not(unix))]
            let runs = false;
            There::File(runs, std::fs::read(&path).unwrap())
        };
        (path.strip_prefix(&folder).unwrap().to_path_buf(), there)
    };
    let [names, index, settings] = [
        &["HEAD", "packed-refs", "refs"][..],
        &["index"],
        &["config"],
    ];
    let asks: [(&[&str], &[&str]); 5] = [
        (names, &["symbolic-ref", "HEAD"]),
        (names, &["rev-parse", "HEAD", "refs/vyron/base"]),
        (names, &["for-each-ref", "refs/heads", "refs/remotes"]),
        (index, &["ls-files", "-s", "-t", "-z"]),
        (settings, &["config", "--get-regexp", "^(branch|remote)[.]"]),
    ];
    let said = asks
        .iter()
        .map(|(from, args)| said(bench, copy, from, args));
    State {
        files: files_of(&folder).into_iter().map(there).collect(),
        git: said.collect(),
    }
}

/// What Git says of a copy. `from`: the files of its folder that it reads for
/// that. While they are the same, byte for byte, in this copy or in another,
/// and what they name is there or not as before, so is the answer: it is only
/// asked once, as starting a program takes a while on Windows and this is
/// asked at each step that is cut.
fn said(bench: &Bench, copy: &Copy, from: &[&str], args: &[&str]) -> String {
    type Read = Vec<(PathBuf, Vec<u8>)>;
    static KNOWN: Mutex<BTreeMap<(String, Read), String>> = Mutex::new(BTreeMap::new());
    let git = copy.dir().join("vyron-git");
    let mut read = Read::new();
    for name in from {
        let place = git.join(name);
        let files = match place.is_dir() {
            true => files_of(&place),
            false => vec![place],
        };
        for file in files {
            // One that is not there is as an empty one.
            let bytes = std::fs::read(&file).unwrap_or_default();
            read.push((file.strip_prefix(&git).unwrap().to_path_buf(), bytes));
        }
    }
    read.extend(named(&git, &read));
    read.sort();
    let question = (args.join(" "), read);
    if let Some(answer) = KNOWN.lock().unwrap().get(&question) {
        return answer.clone();
    }
    let answer = by_hand(bench, copy, args);
    let mut known = KNOWN.lock().unwrap();
    known.insert(question, answer.clone());
    answer
}

/// The commits that these files name, for a name that leads to nothing to be
/// seen: whether each is there alone, and the packs, that can hold it.
fn named(git: &Path, read: &[(PathBuf, Vec<u8>)]) -> Vec<(PathBuf, Vec<u8>)> {
    let packs = files_of(&git.join("objects/pack")).into_iter();
    let packs = packs.filter(|file| file.extension().is_some_and(|e| e == "pack"));
    let mut found: Vec<PathBuf> = packs.collect();
    // The index and the settings name no commit.
    let names = read.iter().filter(|(file, _)| !file.starts_with("index"));
    for (_, bytes) in names {
        for id in bytes.split(|b| !b.is_ascii_hexdigit()) {
            if let Ok(id) = std::str::from_utf8(id)
                && matches!(id.len(), 40 | 64)
            {
                let (folder, file) = id.split_at(2);
                found.push(git.join("objects").join(folder).join(file));
            }
        }
    }
    let one = |file: PathBuf| {
        let there = Vec::from([u8::from(file.exists())]);
        (file.strip_prefix(git).unwrap().to_path_buf(), there)
    };
    found.into_iter().map(one).collect()
}

pub fn read(copy: &Copy, path: &str) -> String {
    String::from_utf8(std::fs::read(copy.folder().join(path)).unwrap()).unwrap()
}

pub fn write(copy: &Copy, path: &str, content: &[u8]) {
    let path = copy.folder().join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// What the work put aside `n`, or what is before it, has at a path.
pub fn aside(bench: &Bench, copy: &Copy, which: &str, path: &str) -> Vec<u8> {
    let object = format!("refs/vyron/aside/{which}:{path}");
    let out = host::git(&bench.host.home.0, &copy.folder())
        .args(["cat-file", "blob", &object])
        .output()
        .unwrap();
    assert!(out.status.success(), "{object}");
    out.stdout
}

/// A path as Git writes it: Windows puts `\` between the names.
pub fn spelled(path: &Path) -> &str {
    let path = path.to_str().unwrap();
    if cfg!(windows) {
        return path.replace('\\', "/").leak();
    }
    path
}

pub fn clashes(taken: &Taken) -> Vec<(&str, ClashKind)> {
    let clashes = taken.clashes.iter();
    clashes.map(|c| (spelled(&c.path), c.kind)).collect()
}

#[test]
fn changes_apart_are_joined_and_published() {
    let lines = |first: &str, last: &str| format!("{first}\n2\n3\n4\n5\n6\n7\n{last}\n");
    let start = lines("1", "8");
    let bench = Bench::new(
        "joined",
        &[("both.txt", start.as_bytes()), ("mine.txt", b"a\n")],
    );
    let host = &bench.host;
    let mut copy = bench.open("main");
    assert_eq!(copy.look(None, &Access::Own, &mut on), Ok(Look::Nothing));
    write(&copy, "both.txt", lines("mine", "8").as_bytes());
    write(&copy, "mine.txt", b"b\n");
    write(&copy, "new.txt", b"new\n");
    host.change(
        "The last line",
        &[
            ("both.txt", Some(lines("1", "theirs").as_bytes())),
            ("theirs.txt", Some(b"theirs\n")),
        ],
    );
    assert_eq!(
        publish(&mut copy, "Mine", Target::Current, &Access::Own),
        Sent::Moved
    );

    let mut steps = Vec::new();
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Follows);
    assert_eq!(incoming.branch, "main");
    let commit = &incoming.commits[0];
    assert_eq!((incoming.commits.len(), incoming.more), (1, 0));
    assert_eq!(
        (commit.author.as_str(), commit.subject.as_str()),
        ("Nora Petit", "The last line")
    );
    assert!(commit.time > 1_000_000_000);
    assert_eq!(
        incoming.files,
        [
            ("both.txt".into(), Change::Modified),
            ("theirs.txt".into(), Change::Added)
        ]
    );
    let taken = copy
        .take(incoming, &sides(), &mut |p| {
            steps.push(p.step);
            true
        })
        .unwrap();
    assert!(steps.contains(&Step::Joining) && steps.contains(&Step::Writing));
    assert_eq!(taken.joined, [Path::new("both.txt")]);
    assert_eq!(
        taken.files,
        [Path::new("both.txt"), Path::new("theirs.txt")]
    );
    assert_eq!((&taken.clashes[..], &taken.left), (&[][..], &None));
    assert_eq!(read(&copy, "both.txt"), lines("mine", "theirs"));
    assert_eq!(read(&copy, "theirs.txt"), "theirs\n");
    assert_eq!(
        names(&copy.changed().unwrap()),
        ["both.txt", "mine.txt", "new.txt"].map(PathBuf::from)
    );
    assert_eq!(copy.halfway(), None);
    assert_eq!(copy.look(None, &Access::Own, &mut on), Ok(Look::Nothing));

    let before = host.says(&["rev-parse", "main"]);
    let sent = done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    let parents = host.says(&["log", "-1", "--format=%P", &sent.commit]);
    assert_eq!(parents, before);
    let told = |path: &str| host.says(&["show", &format!("main:{path}")]) + "\n";
    assert_eq!(told("both.txt"), lines("mine", "theirs"));
    assert_eq!(told("mine.txt") + &told("theirs.txt"), "b\ntheirs\n");
    assert_eq!(copy.changed().unwrap(), []);
}

#[test]
fn a_new_a_changed_and_a_deleted_file_arrive() {
    let bench = Bench::new(
        "arrive",
        &[
            ("a.txt", b"one\n"),
            ("empty/in/it.txt", b"alone\n"),
            ("kept/a.txt", b"a\n"),
            ("kept/b.txt", b"b\n"),
            ("place", b"a file\n"),
            ("folder/x", b"x\n"),
        ],
    );
    let host = &bench.host;
    let mut copy = bench.open("main");
    host.write("place", None);
    host.write("folder/x", None);
    let _ = std::fs::remove_dir(host.work().join("folder"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        host.write("run.sh", Some(b"#!/bin/sh\n"));
        let program = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(host.work().join("run.sh"), program).unwrap();
        symlink("kept", host.work().join("link")).unwrap();
    }
    host.change(
        "All sorts",
        &[
            ("a.txt", Some(b"two\n")),
            ("empty/in/it.txt", None),
            ("kept/b.txt", None),
            ("new/deep/one.txt", Some("caf\u{e9}\n".as_bytes())),
            ("an accent \u{e9}.txt", Some(b"")),
            ("place/in.txt", Some(b"now a folder\n")),
            ("folder", Some(b"now a file\n")),
            (".gitattributes", Some(b"*.crlf text eol=crlf\n")),
            ("lines.crlf", Some(b"one\ntwo\n")),
            ("image.bin", Some(&[0, 13, 10, 0, 255])),
        ],
    );
    let taken = take(&mut copy);
    assert_eq!(taken.clashes, []);
    assert_eq!(read(&copy, "a.txt"), "two\n");
    assert_eq!(read(&copy, "lines.crlf"), "one\r\ntwo\r\n");
    assert!(!copy.folder().join("empty").exists());
    assert_eq!(copy.changed().unwrap(), []);
    // The same as if it was opened now.
    let place = Folder::new("fresh");
    let fresh = Copy::open(&place.0, &bench.address(), "main", &Access::Own, &mut on).unwrap();
    ready(&fresh);
    assert_eq!(state(&bench, &copy), state(&bench, &fresh));
}

/// A file of each kind, for the bytes of each to be compared.
fn sorts() -> Vec<(&'static str, Vec<u8>)> {
    let wide: Vec<u8> = "wide \u{e9}\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    vec![
        ("dos.txt", b"one\r\ntwo\r\n".to_vec()),
        ("rule.crlf", b"one\ntwo\n".to_vec()),
        ("wide.txt16", [&[0xff, 0xfe][..], &wide].concat()),
        ("debug.log", b"mine, and ignored\n".to_vec()),
        ("new.bin", vec![0, 1, 2, 13, 10]),
    ]
}

#[test]
fn the_work_is_aside_before_anything() {
    let rules = "*.crlf text eol=crlf\n*.txt16 text working-tree-encoding=UTF-16\n";
    let bench = Bench::new(
        "aside",
        &[
            (".gitattributes", rules.as_bytes()),
            (".gitignore", b"*.log\n"),
            ("rule.crlf", b"one\n"),
            ("README.txt", b"a\n"),
        ],
    );
    let host = &bench.host;
    let mut copy = bench.open("main");
    for (path, bytes) in sorts() {
        write(&copy, path, &bytes);
    }
    host.write("debug.log", Some(b"theirs\n"));
    host.git(&["add", "-f", "debug.log"]);
    host.change("New", &[("README.txt", Some(b"b\n"))]);
    let head = by_hand(&bench, &copy, &["rev-parse", "HEAD"]);

    // Where nothing can be put aside, nothing is done.
    let refs = copy.dir().join("vyron-git/refs/vyron");
    std::fs::write(refs.join("aside"), "in the way").unwrap();
    let before = state(&bench, &copy);
    let incoming = look(&mut copy);
    let answer = copy.take(incoming.clone(), &sides(), &mut on);
    assert!(matches!(answer, Err(Fault::Unkept(_))), "{answer:?}");
    assert_eq!(state(&bench, &copy), before);
    std::fs::remove_file(refs.join("aside")).unwrap();

    let taken = copy.take(incoming, &sides(), &mut on).unwrap();
    for (path, bytes) in sorts() {
        assert_eq!(aside(&bench, &copy, "1", path), bytes, "{path}");
        let now = std::fs::read(copy.folder().join(path)).unwrap();
        assert_eq!(now, bytes, "{path}");
    }
    let before = by_hand(&bench, &copy, &["rev-parse", "refs/vyron/aside/1~2"]);
    assert_eq!(before, head);
    // The project as Git keeps it is there too.
    assert_eq!(aside(&bench, &copy, "1^", "dos.txt"), b"one\r\ntwo\r\n");
    assert_eq!(aside(&bench, &copy, "1^", "rule.crlf"), b"one\ntwo\n");
    assert_eq!(clashes(&taken), [("debug.log", ClashKind::Ignored)]);
}

#[test]
fn a_branch_that_moved_forward_is_known_as_such() {
    let bench = Bench::new("forward", &[("a.txt", b"a\n")]);
    let host = &bench.host;
    // A branch that began before what the copy has, merged after.
    host.git(&["switch", "-q", "-c", "old", "HEAD~1"]);
    host.write("old.txt", Some(b"old\n"));
    host.commit("From an old branch");
    host.git(&["switch", "-q", "main"]);
    let mut copy = bench.open("main");
    host.git(&["merge", "-q", "--no-edit", "-m", "The merge", "old"]);
    host.change("The last", &[("a.txt", Some(b"b\n"))]);
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Follows);
    let titles: Vec<&str> = incoming.commits.iter().map(|c| &c.subject[..]).collect();
    assert_eq!(titles, ["The last", "The merge", "From an old branch"]);
    assert_eq!(incoming.more, 0);
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(read(&copy, "old.txt"), "old\n");
    // More than is told one by one, and more than is asked at first.
    for n in 0..230 {
        let message = format!("Commit {n}");
        host.git(&["commit", "-q", "--allow-empty", "-m", &message]);
    }
    host.send("main");
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Follows);
    assert_eq!((incoming.commits.len(), incoming.more), (50, 180));
    assert_eq!(incoming.commits[0].subject, "Commit 229");
    assert_eq!(incoming.files, []);
}

#[test]
fn a_rewritten_branch_is_told_and_nothing_moves() {
    let bench = Bench::new("rewritten", &[("a.txt", b"a\n")]);
    let host = &bench.host;
    host.change("Second", &[("b.txt", Some(b"b\n"))]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    let before = state(&bench, &copy);
    let start = host.git(&["rev-parse", "HEAD"]);
    let mut check = |what: &str| {
        let incoming = look(&mut copy);
        assert_eq!(incoming.how, How::Rewritten, "{what}");
        assert_eq!((&incoming.commits[..], incoming.more), (&[][..], 0));
        assert_eq!(state(&bench, &copy), before, "{what}");
    };
    host.write("b.txt", Some(b"another b\n"));
    host.git(&["commit", "-q", "-a", "--amend", "-m", "Second, again"]);
    bench.host.rewrite("main");
    check("the last commit is another");
    host.git(&["reset", "-q", "--hard", &format!("{start}~1")]);
    bench.host.rewrite("main");
    check("the branch moved back");
    host.git(&["switch", "-q", "--orphan", "again"]);
    host.write("other.txt", Some(b"all new\n"));
    host.commit("Another history");
    bench.host.rewrite("again:main");
    check("the whole history is another");
}

#[test]
fn a_rewritten_branch_taken_in_does_not_bring_back_what_was_removed() {
    let bench = Bench::new("removed", &[("a.txt", b"a\n")]);
    let host = &bench.host;
    let made_up: String = ["made", "up", "for", "this", "test"].join("-");
    host.change("Oops", &[("key.txt", Some(made_up.as_bytes()))]);
    let old = host.git(&["rev-parse", "HEAD"]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    host.git(&["reset", "-q", "--hard", "HEAD~1"]);
    host.git(&["commit", "-q", "--allow-empty", "-m", "Without it"]);
    bench.host.rewrite("main");
    host.says(&["reflog", "expire", "--expire=now", "--all"]);
    host.says(&["gc", "-q", "--prune=now"]);
    let taken = take(&mut copy);
    assert_eq!(taken.files, [Path::new("key.txt")]);
    assert!(!copy.folder().join("key.txt").exists());
    let sent = done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    let tree = host.says(&["ls-tree", "--name-only", &sent.commit]);
    assert_eq!(tree, "README.md\na.txt");
    let all = host.says(&["cat-file", "--batch-check", "--batch-all-objects"]);
    assert!(!all.contains(&old));
    let objects = host.says(&["rev-list", "--objects", "--all"]);
    assert!(!objects.contains("key.txt"), "{objects}");
}

#[cfg(unix)]
#[test]
fn a_protected_branch_leads_to_a_new_one() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new("protected", &[("a.txt", b"a\n")]);
    let host = &bench.host;
    let mut copy = bench.open("main");
    let hook = host.bare().join("hooks/pre-receive");
    let text = "#!/bin/sh\nwhile read a b ref; do\n\
        if [ \"$ref\" = refs/heads/main ]; then\n\
        echo 'main is protected' >&2; exit 1; fi\ndone\n";
    std::fs::write(&hook, text).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    write(&copy, "a.txt", b"mine\n");
    let sent = publish(&mut copy, "Mine", Target::Current, &Access::Own);
    assert!(matches!(sent, Sent::Protected(_)), "{sent:?}");
    done(publish(&mut copy, "Mine", new("first"), &Access::Own));

    // And the same once what others changed was brought in.
    let place = Folder::new("again");
    let mut copy = Copy::open(&place.0, &bench.address(), "main", &Access::Own, &mut on).unwrap();
    ready(&copy);
    write(&copy, "a.txt", b"mine\n");
    std::fs::rename(&hook, hook.with_extension("off")).unwrap();
    host.change("Theirs", &[("b.txt", Some(b"b\n"))]);
    std::fs::rename(hook.with_extension("off"), &hook).unwrap();
    take(&mut copy);
    let sent = publish(&mut copy, "Mine", Target::Current, &Access::Own);
    assert!(matches!(sent, Sent::Protected(_)), "{sent:?}");
    let sent = done(publish(&mut copy, "Mine", new("second"), &Access::Own));
    let parent = host.says(&["rev-parse", &format!("{}^", sent.commit)]);
    assert_eq!(parent, host.says(&["rev-parse", "main"]));
}

#[test]
fn a_new_branch_from_a_version_gone_online_is_told() {
    let bench = Bench::new("restarted", &[("a.txt", b"a\n")]);
    let host = &bench.host;
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    host.git(&["switch", "-q", "--orphan", "again"]);
    host.write("a.txt", Some(b"a\n"));
    host.commit("Another history");
    bench.host.rewrite("again:main");
    let sent = publish(&mut copy, "Mine", new("fix"), &Access::Own);
    assert_eq!(sent, Sent::Restarted);
    host.says(&["reflog", "expire", "--expire=now", "--all"]);
    host.says(&["gc", "-q", "--prune=now"]);
    let sent = publish(&mut copy, "Mine", new("fix"), &Access::Own);
    assert_eq!(sent, Sent::Restarted);
    assert!(!host.has("fix"));
    // Once the version online is brought in, it can.
    take(&mut copy);
    done(publish(&mut copy, "Mine", new("fix"), &Access::Own));
    assert_eq!(host.says(&["show", "fix:a.txt"]), "mine");
}

#[cfg(unix)]
#[test]
fn a_right_to_run_the_disk_does_not_tell_is_published() {
    let bench = Bench::new("rights", &[("a.sh", b"a\n"), ("b.sh", b"b\n")]);
    let host = &bench.host;
    let mut copy = bench.open("main");
    by_hand(&bench, &copy, &["config", "core.fileMode", "false"]);
    by_hand(&bench, &copy, &["add", "--chmod=+x", "a.sh"]);
    by_hand(&bench, &copy, &["commit", "-q", "-m", "It runs"]);
    by_hand(&bench, &copy, &["add", "--chmod=+x", "b.sh"]);
    write(&copy, "a.sh", b"a more\n");
    write(&copy, "b.sh", b"b more\n");
    done(publish(&mut copy, "Both", Target::Current, &Access::Own));
    let tree = host.says(&["ls-tree", "main", "a.sh", "b.sh"]);
    assert_eq!(tree.matches("100755").count(), 2, "{tree}");
}

#[test]
fn what_git_ignores_or_the_person_took_out_stays_theirs() {
    let bench = Bench::new(
        "ignored",
        &[(".gitignore", b"*.log\nout.txt\n"), ("a.txt", b"a\n")],
    );
    let host = &bench.host;
    host.write("out.txt", Some(b"in the project\n"));
    host.git(&["add", "-f", "out.txt"]);
    host.commit("Forced");
    host.send("main");
    let mut copy = bench.open("main");
    write(&copy, "debug.log", b"private\n");
    write(&copy, "out.txt", b"mine, out of it\n");
    by_hand(&bench, &copy, &["rm", "-q", "--cached", "out.txt"]);
    host.write("debug.log", Some(b"theirs\n"));
    host.git(&["add", "-f", "debug.log"]);
    host.change("Both", &[("out.txt", Some(b"changed\n"))]);
    let taken = take(&mut copy);
    assert_eq!(
        clashes(&taken),
        [
            ("debug.log", ClashKind::Ignored),
            ("out.txt", ClashKind::TakenOut)
        ]
    );
    assert_eq!(taken.files, [] as [PathBuf; 0]);
    for (path, bytes) in [("debug.log", "private\n"), ("out.txt", "mine, out of it\n")] {
        assert_eq!(read(&copy, path), bytes);
        assert_eq!(aside(&bench, &copy, "1", path), bytes.as_bytes());
        // Both are there for the person to choose.
        let theirs = by_hand(&bench, &copy, &["cat-file", "blob", &format!(":3:{path}")]);
        assert!(theirs == "theirs" || theirs == "changed");
    }
    assert!(
        copy.changed()
            .unwrap()
            .iter()
            .all(|c| c.blocked == Some(Why::Conflict))
    );
}

#[test]
fn what_stands_in_the_way_is_told_and_nothing_moves() {
    let files: [(&str, &[u8]); 5] = [
        (".gitignore", b"*.log\n"),
        ("a.txt", b"a\n"),
        ("folder/in.txt", b"in\n"),
        ("real/x.txt", b"x\n"),
        ("sub/y.txt", b"y\n"),
    ];
    type Do = fn(&Path);
    type Changes = &'static [(&'static str, Option<&'static [u8]>)];
    let cases: [(&str, Do, Changes, &str); 5] = [
        (
            "a folder with an ignored file where a file arrives",
            |f| {
                std::fs::create_dir(f.join("new")).unwrap();
                std::fs::write(f.join("new/debug.log"), "mine").unwrap();
            },
            &[("new", Some(b"a file\n"))],
            "new",
        ),
        (
            "the same in a folder that goes",
            |f| std::fs::write(f.join("folder/debug.log"), "mine").unwrap(),
            &[("folder/in.txt", None), ("folder", Some(b"a file\n"))],
            "folder",
        ),
        (
            "an ignored file where a folder arrives",
            |f| std::fs::write(f.join("new.log"), "mine").unwrap(),
            &[("new.log/in.txt", Some(b"in\n"))],
            "new.log/in.txt",
        ),
        (
            "a changed file where a folder arrives",
            |f| std::fs::write(f.join("a.txt"), "mine").unwrap(),
            &[("a.txt", None), ("a.txt/in.txt", Some(b"in\n"))],
            "a.txt/in.txt",
        ),
        #[cfg(unix)]
        (
            "a link that leads outside in place of a folder",
            |f| {
                std::fs::remove_dir_all(f.join("sub")).unwrap();
                let outside = f.parent().unwrap().join("outside");
                std::fs::create_dir(&outside).unwrap();
                std::os::unix::fs::symlink(outside, f.join("sub")).unwrap();
            },
            &[("sub/new.txt", Some(b"new\n"))],
            "sub/new.txt",
        ),
        #[cfg(not(unix))]
        (
            "a file in place of a folder",
            |f| {
                std::fs::remove_dir_all(f.join("sub")).unwrap();
                std::fs::write(f.join("sub"), "mine").unwrap();
            },
            &[("sub/new.txt", Some(b"new\n"))],
            "sub/new.txt",
        ),
    ];
    for (what, prepare, changes, path) in cases {
        let bench = Bench::new("way", &files);
        let mut copy = bench.open("main");
        prepare(&copy.folder());
        for (path, content) in changes {
            bench.host.write(path, *content);
            // Git keeps no empty folder.
            if content.is_none() && *path == "folder/in.txt" {
                std::fs::remove_dir(bench.host.work().join("folder")).unwrap();
            }
        }
        bench.host.git(&["add", "-A", "-f"]);
        bench.host.git(&["commit", "-q", "-m", what]);
        bench.host.send("main");
        let before = state(&bench, &copy);
        let incoming = look(&mut copy);
        let answer = copy.take(incoming, &sides(), &mut on);
        assert_eq!(answer, Err(Fault::InTheWay(path.into())), "{what}");
        assert_eq!(state(&bench, &copy), before, "{what}");
        let asides = by_hand(&bench, &copy, &["for-each-ref", "refs/vyron/aside"]);
        assert_eq!(asides, "", "{what}");
        assert_eq!(copy.halfway(), None);
        let outside = copy.folder().parent().unwrap().join("outside");
        assert!(!outside.exists() || files_of(&outside).is_empty());
    }
}

/// A project with each line of the table of what can happen to a file: the
/// person and the colleague changed it since.
pub fn all_sorts(bench: &Bench, copy: &Copy) {
    let host = &bench.host;
    let folder = copy.folder();
    let ten = |first: &str, last: &str| format!("{first}\n2\n3\n4\n5\n6\n7\n8\n9\n{last}\n");
    // Here.
    write(copy, "mine.txt", b"mine\n");
    write(copy, "same.txt", b"the same\n");
    write(copy, "joined.txt", ten("mine", "10").as_bytes());
    write(copy, "lines.txt", b"mine\n");
    write(copy, "added.txt", b"added here\n");
    write(copy, "gone-online.txt", b"changed here\n");
    write(copy, "image.bin", &[0, 1, 1]);
    write(copy, "private.log", b"private\n");
    write(copy, "out.log", b"out\n");
    write(copy, "forced.log", b"forced in\n");
    write(copy, "rule.crlf", b"one\nmine\n");
    std::fs::remove_file(folder.join("gone-here.txt")).unwrap();
    std::fs::remove_file(folder.join("gone-both.txt")).unwrap();
    std::fs::remove_file(folder.join("gone-mine.txt")).unwrap();
    std::fs::create_dir_all(folder.join("later")).unwrap();
    by_hand(bench, copy, &["rm", "-q", "--cached", "out.log"]);
    by_hand(bench, copy, &["add", "-f", "forced.log"]);
    write(copy, "staged.txt", b"staged\n");
    by_hand(bench, copy, &["add", "staged.txt"]);
    write(copy, "staged.txt", b"then changed\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let program = || std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(folder.join("mode.sh"), program()).unwrap();
        std::fs::remove_file(folder.join("link")).unwrap();
        symlink("mine.txt", folder.join("link")).unwrap();
        std::fs::remove_file(host.work().join("link")).unwrap();
        symlink("theirs.txt", host.work().join("link")).unwrap();
        std::fs::set_permissions(host.work().join("theirs.sh"), program()).unwrap();
    }
    // Online.
    host.write("private.log", Some(b"theirs\n"));
    host.git(&["add", "-f", "private.log"]);
    host.write("folder/a.txt", None);
    host.write("folder/b.txt", None);
    let _ = std::fs::remove_dir(host.work().join("folder"));
    host.change(
        "All sorts",
        &[
            ("theirs.txt", Some(b"theirs\n")),
            ("same.txt", Some(b"the same\n")),
            ("joined.txt", Some(ten("1", "theirs").as_bytes())),
            ("lines.txt", Some(b"theirs\n")),
            ("added.txt", Some(b"added there\n")),
            ("gone-online.txt", None),
            ("gone-here.txt", Some(b"changed there\n")),
            ("gone-both.txt", None),
            ("gone-theirs.txt", None),
            ("image.bin", Some(&[0, 2, 2])),
            ("out.log", Some(b"changed there\n")),
            ("rule.crlf", Some(b"theirs\nold\n")),
            ("mode.sh", Some(b"changed there\n")),
            ("folder", Some(b"now a file\n")),
            ("new/a/b.txt", Some(b"new\n")),
            ("later/in.txt", Some(b"in\n")),
            ("clean.crlf", Some(b"one\n2\n")),
        ],
    );
}

pub const SORTS: [(&str, &[u8]); 19] = [
    (".gitignore", b"*.log\n"),
    (".gitattributes", b"*.crlf text eol=crlf\n"),
    ("mine.txt", b"old\n"),
    ("theirs.txt", b"old\n"),
    ("theirs.sh", b"old\n"),
    ("same.txt", b"old\n"),
    ("joined.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n"),
    ("lines.txt", b"old\n"),
    ("gone-online.txt", b"old\n"),
    ("gone-here.txt", b"old\n"),
    ("gone-both.txt", b"old\n"),
    ("gone-mine.txt", b"old\n"),
    ("gone-theirs.txt", b"old\n"),
    ("image.bin", &[0, 0, 0]),
    ("rule.crlf", b"one\nold\n"),
    ("mode.sh", b"old\n"),
    ("folder/a.txt", b"a\n"),
    ("folder/b.txt", b"b\n"),
    ("clean.crlf", b"one\ntwo\n"),
];

pub fn sorts_bench(name: &str) -> Bench {
    let bench = Bench::new(name, &SORTS);
    bench.host.write("out.log", Some(b"old\n"));
    bench.host.git(&["add", "-f", "out.log"]);
    #[cfg(unix)]
    std::os::unix::fs::symlink("nowhere", bench.host.work().join("link")).unwrap();
    bench.host.commit("What is ignored, and a link");
    bench.host.send("main");
    bench
}

/// The same work, cut at each step: opened again, it ends as if it was not.
pub fn cut_everywhere(
    bench: &Bench,
    first: &Path,
    from: Option<&str>,
    check: impl Fn(&Copy, &Taken),
) {
    let mut copy = again(bench, first, 0);
    let start = state(bench, &copy);
    let incoming = look_from(&mut copy, from);
    // Whole copies of this one: opening it each time is long, and the host
    // would say the same.
    let first = &closed(copy);
    let mut copy = again(bench, first, 1000);
    let taken = take_same(&mut copy, &incoming).unwrap();
    check(&copy, &taken);
    let end = state(bench, &copy);
    assert_ne!(start, end);
    drop(copy);
    let (mut before, mut after) = (0, 0);
    for n in 1.. {
        let mut copy = again(bench, first, n);
        copy.cut_after(n);
        let answer = take_same(&mut copy, &incoming);
        if answer.is_ok() {
            assert_eq!(state(bench, &copy), end);
            break;
        }
        let half = copy.halfway();
        let halfway = Err(Fault::Halfway(Halfway::Unfinished));
        if half.is_some() {
            assert_eq!(half, Some(Halfway::Unfinished), "cut at {n}");
            assert_eq!(answer, halfway, "cut at {n}");
            // What is half there does not leave.
            let review = copy.review(&["mine.txt".into()], &[], "No", new("no"));
            assert_eq!(review.map(|_| ()), Err(Fault::Halfway(Halfway::Unfinished)));
        }
        let dir = copy.dir().to_path_buf();
        drop(copy);
        let mut copy = Copy::resume(&dir).unwrap();
        assert_eq!(copy.halfway(), None, "cut at {n}");
        assert_eq!(copy.finish_taking(), Ok(Vec::new()));
        if half.is_some() {
            assert_eq!(state(bench, &copy), end, "cut at {n}");
            after += 1;
        } else {
            assert_eq!(state(bench, &copy), start, "cut at {n}");
            before += 1;
        }
        let git = copy.dir().join("vyron-git");
        assert!(!git.join("arriving").exists() && !git.join("arriving-index").exists());
        copy_gone(copy);
    }
    assert!(before >= 2 && after >= 8, "{before} then {after}");
}

/// Copies of a folder, opened, each for one try.
pub fn again(bench: &Bench, first: &Path, n: u32) -> Copy {
    let dir = bench.place.0.join(format!("cut-{n}"));
    let _ = std::fs::remove_dir_all(&dir);
    copy_folder(first, &dir);
    let copy = Copy::resume(&dir).unwrap();
    trust::distrust(&copy.folder());
    copy
}

/// Brings in what was looked for before the folder of this one was copied.
pub fn take_same(copy: &mut Copy, incoming: &Incoming) -> Result<Taken, Fault> {
    let incoming = incoming.copied_to(copy.dir());
    copy.take(incoming, &sides(), &mut on)
}

pub fn copy_gone(copy: Copy) {
    let dir = copy.dir().to_path_buf();
    drop(copy);
    // Windows keeps what is read-only: it goes with the test.
    let _ = std::fs::remove_dir_all(dir);
}

pub fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (kind, to) = (entry.file_type().unwrap(), to.join(entry.file_name()));
        if kind.is_dir() {
            copy_folder(&entry.path(), &to);
        } else if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(entry.path()).unwrap(), &to).unwrap();
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
}

#[test]
fn cut_at_any_step_it_ends_the_same() {
    let bench = sorts_bench("cut");
    let copy = bench.open("main");
    all_sorts(&bench, &copy);
    let dir = copy.dir().to_path_buf();
    drop(copy);
    cut_everywhere(&bench, &dir, None, |copy, taken| {
        let wanted = [
            ("added.txt", ClashKind::Lines),
            ("gone-here.txt", ClashKind::DeletedHere),
            ("gone-online.txt", ClashKind::DeletedOnline),
            ("image.bin", ClashKind::Whole),
            ("lines.txt", ClashKind::Lines),
            #[cfg(unix)]
            ("link", ClashKind::Whole),
            ("out.log", ClashKind::TakenOut),
            ("private.log", ClashKind::Ignored),
            ("rule.crlf", ClashKind::Lines),
        ];
        assert_eq!(clashes(taken), wanted);
        assert_eq!(taken.joined, [Path::new("joined.txt")]);
        assert_eq!(
            read(copy, "lines.txt"),
            "<<<<<<< your version\nmine\n||||||| before\nold\n=======\ntheirs\n>>>>>>> online\n"
        );
        assert_eq!(read(copy, "mine.txt"), "mine\n");
        assert_eq!(read(copy, "theirs.txt"), "theirs\n");
        assert_eq!(
            read(copy, "joined.txt"),
            "mine\n2\n3\n4\n5\n6\n7\n8\n9\ntheirs\n"
        );
        assert_eq!(read(copy, "gone-online.txt"), "changed here\n");
        assert_eq!(read(copy, "gone-here.txt"), "changed there\n");
        assert_eq!(read(copy, "clean.crlf"), "one\r\n2\r\n");
        assert_eq!(read(copy, "folder"), "now a file\n");
        assert_eq!(read(copy, "later/in.txt"), "in\n");
        assert_eq!(read(copy, "mode.sh"), "changed there\n");
        for gone in ["gone-both.txt", "gone-mine.txt", "gone-theirs.txt"] {
            assert!(!copy.folder().join(gone).exists(), "{gone}");
        }
        let changed = names(&copy.changed().unwrap());
        for path in [
            "mine.txt",
            "joined.txt",
            "forced.log",
            "gone-mine.txt",
            "staged.txt",
        ] {
            assert!(changed.contains(&path.into()), "{path} in {changed:?}");
        }
        for path in ["theirs.txt", "same.txt", "gone-both.txt", "clean.crlf"] {
            assert!(!changed.contains(&path.into()), "{path} in {changed:?}");
        }
        // What was only staged is in what is put aside.
        assert_eq!(aside(&bench, copy, "1^2", "0/staged.txt"), b"staged\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in ["mode.sh", "theirs.sh"] {
                let meta = std::fs::metadata(copy.folder().join(path)).unwrap();
                assert!(meta.permissions().mode() & 0o100 != 0, "{path}");
            }
        }
    });
}

#[test]
fn cut_at_any_step_of_a_change_of_branch_it_ends_the_same() {
    let bench = Bench::new("cut-branch", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let host = &bench.host;
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"published\n");
    done(publish(&mut copy, "Mine", new("fix"), &Access::Own));
    write(&copy, "mine.txt", b"mine\n");
    host.change(
        "Theirs",
        &[("b.txt", Some(b"theirs\n")), ("c.txt", Some(b"c\n"))],
    );
    host.says(&["branch", "-q", "-D", "fix"]);
    let dir = copy.dir().to_path_buf();
    drop(copy);
    cut_everywhere(&bench, &dir, Some("main"), |copy, taken| {
        assert_eq!(copy.branch(), "main");
        assert_eq!(taken.left.as_deref(), Some("fix"));
        assert!(taken.left_work);
        assert_eq!(read(copy, "a.txt"), "published\n");
        assert_eq!(read(copy, "b.txt") + &read(copy, "c.txt"), "theirs\nc\n");
        assert_eq!(
            names(&copy.changed().unwrap()),
            [Path::new("a.txt"), Path::new("mine.txt")]
        );
        let short = ["status", "--short", "--branch"];
        let status = by_hand(&bench, copy, &short);
        assert!(status.starts_with("## main...origin/main\n"), "{status}");
    });
}

#[test]
fn a_file_written_meanwhile_is_left_to_the_person() {
    let bench = Bench::new(
        "meanwhile",
        &[
            ("a.txt", b"a\n"),
            ("b.txt", b"b\n"),
            ("c.txt", b"c\n"),
            ("d.txt", b"d\n"),
        ],
    );
    let mut copy = bench.open("main");
    bench.host.change(
        "Theirs",
        &[
            ("a.txt", Some(b"theirs\n")),
            ("b.txt", Some(b"theirs\n")),
            ("c.txt", None),
            ("new.txt", Some(b"theirs\n")),
        ],
    );
    let incoming = look(&mut copy);
    let folder = copy.folder();
    let mut first = true;
    let taken = copy
        .take(incoming, &sides(), &mut |p| {
            if p.step == Step::Writing && std::mem::take(&mut first) {
                for name in ["b.txt", "c.txt", "new.txt"] {
                    std::fs::write(folder.join(name), "another program\n").unwrap();
                }
            }
            // It is not to be stopped there.
            p.step != Step::Writing
        })
        .unwrap();
    assert_eq!(
        clashes(&taken),
        [
            ("b.txt", ClashKind::Whole),
            ("c.txt", ClashKind::DeletedOnline),
            ("new.txt", ClashKind::Whole)
        ]
    );
    assert_eq!(taken.files, [Path::new("a.txt")]);
    assert_eq!(read(&copy, "a.txt"), "theirs\n");
    for path in ["b.txt", "c.txt", "new.txt"] {
        assert_eq!(read(&copy, path), "another program\n");
        write(&copy, path, b"again\n");
    }
    // Written again, it is still to settle.
    let changed = copy.changed().unwrap();
    assert_eq!(changed.len(), 3);
    assert!(changed.iter().all(|c| c.blocked == Some(Why::Conflict)));
    let answer = copy.review(&["b.txt".into()], &[], "No", new("no"));
    let conflict = Fault::Blocked("b.txt".into(), Why::Conflict);
    assert_eq!(answer.map(|_| ()), Err(conflict));
}

#[test]
fn what_cannot_be_written_is_tried_again() {
    let bench = Bench::new("tried", &[("in/a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "b.txt", b"mine\n");
    let changes: [(&str, Option<&[u8]>); 2] =
        [("in/a.txt", Some(b"theirs\n")), ("new.txt", Some(b"new\n"))];
    bench.host.change("Theirs", &changes);
    let unfinished = Err(Fault::Halfway(Halfway::Unfinished));

    // Another Git uses the index.
    let lock = copy.dir().join("vyron-git/index.lock");
    let incoming = look(&mut copy);
    let mut on = |p: Progress| {
        if p.step == Step::Writing {
            std::fs::write(&lock, "").unwrap();
        }
        true
    };
    let answer = copy.take(incoming, &sides(), &mut on);
    assert_eq!(answer.map(|_| ()), unfinished);
    assert_eq!(copy.finish_taking().map(|_| ()), unfinished);
    assert_eq!(
        copy.look(None, &Access::Own, &mut super::on).map(|_| ()),
        unfinished
    );
    std::fs::remove_file(&lock).unwrap();
    assert_eq!(copy.finish_taking().unwrap().len(), 2);
    assert_eq!(copy.halfway(), None);
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("b.txt")]);

    // A folder where nothing can be written, or a file held open.
    bench
        .host
        .change("Again", &[("in/a.txt", Some(b"again\n"))]);
    let incoming = look(&mut copy);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = copy.folder().join("in");
        let mode = |mode| std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode));
        mode(0o555).unwrap();
        // Nothing stops the first user of the system.
        let root = std::fs::write(folder.join("try"), "").is_ok();
        if root {
            std::fs::remove_file(folder.join("try")).unwrap();
        }
        let answer = copy.take(incoming, &sides(), &mut super::on);
        assert_eq!(answer.is_ok(), root);
        mode(0o755).unwrap();
        if !root {
            assert_eq!(answer.map(|_| ()), unfinished);
            assert_eq!(read(&copy, "in/a.txt"), "theirs\n");
            copy.finish_taking().unwrap();
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Others can read it, and not replace it.
        let held = std::fs::File::options()
            .read(true)
            .share_mode(1)
            .open(copy.folder().join("in/a.txt"))
            .unwrap();
        let answer = copy.take(incoming, &sides(), &mut super::on);
        assert_eq!(answer.map(|_| ()), unfinished);
        drop(held);
        copy.finish_taking().unwrap();
    }
    #[cfg(not(any(unix, windows)))]
    copy.take(incoming, &sides(), &mut super::on).unwrap();
    assert_eq!(read(&copy, "in/a.txt"), "again\n");
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("b.txt")]);
}

#[test]
fn a_file_is_never_seen_half_written() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (old, new) = (vec![b'o'; 3 << 20], vec![b'n'; 3 << 20]);
    let bench = Bench::new("half", &[("large.txt", &old)]);
    let mut copy = bench.open("main");
    bench.host.change("Theirs", &[("large.txt", Some(&new))]);
    let incoming = look(&mut copy);
    let over = Arc::new(AtomicBool::new(false));
    let (path, stop) = (copy.folder().join("large.txt"), over.clone());
    let reader = std::thread::spawn(move || {
        let mut seen = BTreeSet::new();
        while !stop.load(Ordering::SeqCst) {
            // On Windows, it can be refused for an instant.
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            assert_eq!(bytes.len(), 3 << 20);
            assert!(bytes.iter().all(|b| *b == bytes[0]));
            seen.insert(bytes[0]);
        }
        seen
    });
    copy.take(incoming, &sides(), &mut on).unwrap();
    over.store(true, Ordering::SeqCst);
    assert!(reader.join().unwrap().contains(&b'o'));
    assert_eq!(std::fs::read(copy.folder().join("large.txt")).unwrap(), new);
}

#[test]
fn commits_made_by_hand_become_changes_again() {
    let bench = Bench::new("commits", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"first\n");
    by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "The first"]);
    write(&copy, "a.txt", b"second\n");
    by_hand(&bench, &copy, &["commit", "-q", "-a", "-m", "The second"]);
    let mine = by_hand(&bench, &copy, &["rev-parse", "HEAD"]);
    bench.host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);

    // One made while it is worked out.
    let incoming = look(&mut copy);
    let folder = copy.folder();
    let before = state(&bench, &copy);
    let (mut n, home) = (0, bench.host.home.0.clone());
    let answer = copy.take(incoming, &sides(), &mut |p| {
        n += 1;
        if n == 3 {
            assert_eq!(p.step, Step::Joining);
            let args = ["commit", "-q", "--allow-empty", "-m", "Meanwhile"];
            told(&home, &folder, &args);
        }
        true
    });
    assert_eq!(answer.map(|_| ()), Err(Fault::Changed));
    assert_eq!(copy.halfway(), None);
    assert_eq!(state(&bench, &copy).files, before.files);
    let last = by_hand(&bench, &copy, &["log", "-1", "--format=%s"]);
    assert_eq!(last, "Meanwhile");
    by_hand(&bench, &copy, &["reset", "-q", "--soft", &mine]);
    assert_eq!(state(&bench, &copy), before);

    let taken = take(&mut copy);
    assert_eq!(taken.by_hand, ["The first", "The second"]);
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("a.txt")]);
    assert_eq!(read(&copy, "a.txt"), "second\n");
    let whole = [
        "log",
        "--format=%s",
        "--max-count=2",
        "refs/vyron/aside/1~2",
    ];
    assert_eq!(by_hand(&bench, &copy, &whole), "The second\nThe first");
    let sent = done(publish(&mut copy, "Both", Target::Current, &Access::Own));
    let host = &bench.host;
    assert_eq!(
        host.says(&["log", "-1", "--format=%s", &sent.commit]),
        "Both"
    );
    assert_eq!(host.says(&["show", "main~1:b.txt"]), "theirs");
}

#[test]
fn stopped_while_it_is_worked_out_it_changes_nothing() {
    let bench = Bench::new("stopped", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    let incoming = look(&mut copy);
    let before = state(&bench, &copy);
    for at in 1.. {
        let mut n = 0;
        let mut writes = false;
        let answer = copy.take(incoming.clone(), &sides(), &mut |p| {
            n += 1;
            writes |= p.step == Step::Writing;
            n < at || writes
        });
        if writes {
            answer.unwrap();
            assert!(at > 3);
            break;
        }
        assert_eq!(answer.map(|_| ()), Err(Fault::Cancelled));
        assert_eq!(state(&bench, &copy), before);
    }
}

#[test]
fn a_server_that_does_not_filter_is_not_asked_for_everything() {
    if !can_serve() {
        return;
    }
    // Large, and nothing like the rest, for Git not to make it small.
    let mut large = vec![0; 50 << 20];
    let mut n: u64 = 1;
    for chunk in large.chunks_mut(8) {
        n ^= n << 13;
        n ^= n >> 7;
        n ^= n << 17;
        chunk.copy_from_slice(&n.to_le_bytes()[..chunk.len()]);
    }
    let bench = Bench::new("unfiltered", &[("large.bin", &large), ("a.txt", b"a\n")]);
    bench
        .host
        .says(&["config", "uploadpack.allowFilter", "false"]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    bench.host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    let before = server.given();
    assert!(before > 50 << 20);
    let Look::New(incoming) = copy.look(None, &access, &mut on).unwrap() else {
        panic!("nothing new");
    };
    assert_eq!(incoming.how, How::Unknown);
    assert_eq!(incoming.commits, []);
    let more = server.given() - before;
    assert!(more < 1 << 20, "{more}");
    // Nothing leaves after that.
    server.set(Mood::Down);
    let asked = server.seen().len();
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(server.seen().len(), asked);
    assert_eq!(read(&copy, "a.txt"), "theirs\n");
}

#[test]
fn stopped_while_it_comes_the_next_time_works() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("stalls", &[("a.txt", b"a\n")]);
    let (server, address, access) = served(&bench.host);
    let mut copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    let noise: Vec<u8> = (0u32..60_000)
        .flat_map(|n| n.wrapping_mul(n).wrapping_mul(7919).to_le_bytes())
        .collect();
    bench.host.change("Theirs", &[("large.bin", Some(&noise))]);
    let before = state(&bench, &copy);
    server.set(Mood::Stalls);
    let start = std::time::Instant::now();
    // Git does not always tell that it receives so few files: what the host
    // gave does, and the time.
    let given = server.given();
    let answer = copy.look(None, &access, &mut |_| {
        server.given() < given + 50_000 || start.elapsed().as_secs() < 2
    });
    assert_eq!(answer, Err(Fault::Cancelled));
    server.set(Mood::Good);
    let git = copy.dir().join("vyron-git");
    let left = |git: &Path| {
        let pack = files_of(&git.join("objects/pack"));
        let half = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().starts_with("tmp_");
        git.join("shallow.lock").exists() || pack.iter().any(half)
    };
    assert!(!left(&git));
    assert_eq!(state(&bench, &copy), before);
    // What a computer that stopped leaves.
    std::fs::write(git.join("shallow.lock"), "").unwrap();
    std::fs::write(git.join("objects/pack/tmp_pack_x"), "half").unwrap();
    let dir = copy.dir().to_path_buf();
    drop(copy);
    let mut copy = Copy::resume(&dir).unwrap();
    assert!(!left(&git));
    assert!(matches!(
        copy.look(None, &access, &mut on),
        Ok(Look::New(_))
    ));

    // A commit that is here without one of its files is brought again.
    let blob = by_hand(&bench, &copy, &["rev-parse", "refs/vyron/online:large.bin"]);
    lose(&bench, &copy, &blob);
    let Look::New(incoming) = copy.look(None, &access, &mut on).unwrap() else {
        panic!("nothing new");
    };
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(
        std::fs::read(copy.folder().join("large.bin")).unwrap(),
        noise
    );
}

/// Takes one object out of the copy, as a fetch cut in the middle would.
fn lose(bench: &Bench, copy: &Copy, id: &str) {
    let objects = copy.dir().join("vyron-git/objects");
    let packs = files_of(&objects.join("pack"));
    let away = Folder::new("packs");
    for (n, pack) in packs.iter().enumerate() {
        std::fs::rename(pack, away.0.join(n.to_string())).unwrap();
    }
    for (n, pack) in packs.iter().enumerate() {
        if pack.extension().is_some_and(|e| e == "pack") {
            let status = host::git(&bench.host.home.0, &copy.folder())
                .args(["unpack-objects", "-q"])
                .stdin(std::fs::File::open(away.0.join(n.to_string())).unwrap())
                .status()
                .unwrap();
            assert!(status.success());
        }
    }
    std::fs::remove_file(objects.join(&id[..2]).join(&id[2..])).unwrap();
}

#[test]
fn a_copy_with_all_its_history_keeps_it() {
    let bench = Bench::new("whole", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let host = &bench.host;
    let mut copy = bench.open("main");
    let bare = host.bare();
    let bare = bare.to_str().unwrap();
    by_hand(&bench, &copy, &["fetch", "-q", "--unshallow", bare, "main"]);
    let count = |copy: &Copy| by_hand(&bench, copy, &["rev-list", "--count", "HEAD"]);
    assert_eq!(count(&copy), "2");
    write(&copy, "a.txt", b"mine\n");
    host.change("Third", &[("b.txt", Some(b"third\n"))]);
    host.change("Fourth", &[("b.txt", Some(b"fourth\n"))]);
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Follows);
    let titles: Vec<&str> = incoming.commits.iter().map(|c| &c.subject[..]).collect();
    assert_eq!(titles, ["Fourth", "Third"]);
    let shallow = ["rev-parse", "--is-shallow-repository"];
    assert_eq!(by_hand(&bench, &copy, &shallow), "false");
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(by_hand(&bench, &copy, &shallow), "false");
    assert_eq!(count(&copy), "4");
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(count(&copy), "5");
    // One that the person merged alone is nothing new.
    host.git(&["pull", "-q", "../app.git", "main"]);
    host.change("Sixth", &[("b.txt", Some(b"sixth\n"))]);
    by_hand(&bench, &copy, &["pull", "-q", "--ff-only", bare, "main"]);
    assert_eq!(copy.look(None, &Access::Own, &mut on), Ok(Look::Nothing));
}

#[test]
fn renamed_online_and_changed_here_both_are_there() {
    let bench = Bench::new("renamed", &[("old.txt", b"one\ntwo\nthree\n")]);
    let mut copy = bench.open("main");
    write(&copy, "old.txt", b"one\ntwo\nmine\n");
    let content: Option<&[u8]> = Some(b"one\ntwo\nthree\n");
    bench
        .host
        .change("Renamed", &[("old.txt", None), ("new.txt", content)]);
    let taken = take(&mut copy);
    assert_eq!(clashes(&taken), [("old.txt", ClashKind::DeletedOnline)]);
    assert_eq!(read(&copy, "old.txt"), "one\ntwo\nmine\n");
    assert_eq!(read(&copy, "new.txt"), "one\ntwo\nthree\n");
}

/// A copy whose branch `fix`, with one published change, is gone.
fn left_alone(name: &str, end: impl Fn(&Host)) -> (Bench, Copy) {
    let bench = Bench::new(name, &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"published\n");
    done(publish(&mut copy, "Mine", new("fix"), &Access::Own));
    write(&copy, "b.txt", b"not yet\n");
    let host = &bench.host;
    host.git(&["fetch", "-q", "../app.git", "fix"]);
    end(host);
    host.change("After", &[("after.txt", Some(b"after\n"))]);
    host.says(&["branch", "-q", "-D", "fix"]);
    assert_eq!(copy.look(None, &Access::Own, &mut on), Ok(Look::Gone));
    (bench, copy)
}

#[test]
fn the_work_goes_on_from_the_first_branch_when_its_own_is_gone() {
    let merge = |host: &Host| {
        host.git(&["merge", "-q", "--no-ff", "-m", "Merged", "FETCH_HEAD"]);
    };
    let squash = |host: &Host| {
        host.git(&["merge", "-q", "--squash", "FETCH_HEAD"]);
        host.git(&["commit", "-q", "-m", "Squashed"]);
    };
    type End = fn(&Host);
    let ends: [(&str, End, bool); 3] = [
        ("merged", merge, false),
        ("squashed", squash, false),
        ("closed", |_| {}, true),
    ];
    for (name, end, left_work) in ends {
        let (bench, mut copy) = left_alone(name, end);
        let incoming = look_from(&mut copy, Some("main"));
        assert_eq!((incoming.how, &incoming.branch[..]), (How::Follows, "main"));
        let theirs = incoming.files.iter().any(|(p, _)| p == Path::new("a.txt"));
        assert_eq!(theirs, name == "squashed", "{name}");
        let taken = copy.take(incoming, &sides(), &mut on).unwrap();
        assert_eq!(taken.left.as_deref(), Some("fix"));
        assert_eq!(
            (copy.branch(), taken.left_work),
            ("main", left_work),
            "{name}"
        );
        assert_eq!(taken.clashes, []);
        // Merged or not, it is still here.
        assert_eq!(read(&copy, "a.txt"), "published\n");
        assert_eq!(read(&copy, "after.txt"), "after\n");
        let changed = names(&copy.changed().unwrap());
        let mut wanted = vec![PathBuf::from("b.txt")];
        if left_work {
            wanted.insert(0, "a.txt".into());
        }
        assert_eq!(changed, wanted, "{name}");
        assert_eq!(
            by_hand(&bench, &copy, &["branch", "--format=%(refname:short)"]),
            "main"
        );
        done(publish(&mut copy, "Rest", Target::Current, &Access::Own));
        assert_eq!(bench.host.says(&["show", "main:a.txt"]), "published");
    }
}

#[test]
fn a_branch_gone_without_a_trace_is_told() {
    let bench = Bench::new("apart", &[("a.txt", b"a\n")]);
    let host = &bench.host;
    host.git(&["switch", "-q", "-c", "fix"]);
    host.change(
        "On fix",
        &[("a.txt", Some(b"fixed\n")), ("fix.txt", Some(b"fix\n"))],
    );
    host.send("fix");
    host.git(&["switch", "-q", "main"]);
    host.change("On main", &[("main.txt", Some(b"main\n"))]);
    // Opened on that branch: it only knows its last commit.
    let mut copy = bench.open("fix");
    write(&copy, "mine.txt", b"mine\n");
    host.says(&["branch", "-q", "-D", "fix"]);
    let incoming = look_from(&mut copy, Some("main"));
    assert_eq!(incoming.how, How::Apart);
    assert_eq!(incoming.commits, []);

    // A branch of that name made by hand is not taken over.
    by_hand(&bench, &copy, &["branch", "main"]);
    let answer = copy.take(incoming.clone(), &sides(), &mut on);
    assert_eq!(answer.map(|_| ()), Err(Fault::BranchTaken("main".into())));
    by_hand(&bench, &copy, &["branch", "-q", "-D", "main"]);

    let taken = copy.take(incoming, &sides(), &mut on).unwrap();
    assert!(!taken.left_work);
    assert_eq!(copy.branch(), "main");
    // What was published there leaves the folder, and is kept aside.
    assert_eq!(read(&copy, "a.txt"), "a\n");
    assert!(!copy.folder().join("fix.txt").exists());
    assert_eq!(aside(&bench, &copy, "1", "fix.txt"), b"fix\n");
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("mine.txt")]);
    let kept = std::fs::read_to_string(copy.dir().join("online.toml")).unwrap();
    assert!(kept.contains("[[loose]]"), "{kept}");
}

#[test]
fn files_that_programs_change_are_never_joined() {
    let rules = "*.lfs filter=lfs\n*.enc filter=secret\n*.own merge=mine\n*.not -merge\n";
    let ten = |first: &str, last: &str| format!("{first}\n2\n3\n4\n5\n6\n7\n8\n9\n{last}\n");
    let start = ten("1", "10");
    let names = ["a.lfs", "a.enc", "a.own", "a.not"];
    let mut files = vec![(".gitattributes", rules.as_bytes())];
    files.extend(names.map(|n| (n, start.as_bytes())));
    let bench = Bench::new("programs", &files);
    let mut copy = bench.open("main");
    // Programs of the person, that would leave a trace.
    let trace = bench.place.0.join("ran");
    let spy = format!("echo ran >> '{}'", trace.display());
    for (key, value) in [
        ("filter.secret.clean", format!("{spy}; cat")),
        ("filter.secret.smudge", format!("{spy}; cat")),
        ("filter.lfs.clean", format!("{spy}; cat")),
        ("filter.lfs.smudge", format!("{spy}; cat")),
        ("merge.mine.driver", format!("{spy}; true")),
    ] {
        by_hand(&bench, &copy, &["config", key, &value]);
    }
    let dir = copy.dir().to_path_buf();
    drop(copy);
    copy = Copy::resume(&dir).unwrap();
    for name in names {
        write(&copy, name, ten("mine", "10").as_bytes());
    }
    let theirs = ten("1", "theirs");
    let changes = names.map(|n| (n, Some(theirs.as_bytes())));
    bench.host.change("Theirs", &changes);
    let _ = std::fs::remove_file(&trace);
    let taken = take(&mut copy);
    assert_eq!(
        clashes(&taken),
        [
            ("a.enc", ClashKind::Whole),
            ("a.lfs", ClashKind::Whole),
            ("a.not", ClashKind::Whole)
        ]
    );
    assert_eq!(taken.joined, [Path::new("a.own")]);
    assert_eq!(read(&copy, "a.own"), ten("mine", "theirs"));
    for name in ["a.lfs", "a.enc", "a.not"] {
        assert_eq!(read(&copy, name), ten("mine", "10"));
    }
    assert!(!trace.exists());
}

#[test]
fn the_version_of_another_project_stays_that_of_the_person() {
    let bench = Bench::new("submodule", &[("a.txt", b"a\n")]);
    let host = &bench.host;
    let (one, two, three) = ("1".repeat(40), "2".repeat(40), "3".repeat(40));
    let link = |id: &str, name: &str| format!("160000,{id},{name}");
    let set = |id: &str, name: &str| {
        host.git(&["update-index", "--add", "--cacheinfo", &link(id, name)]);
    };
    for name in ["both", "theirs", "mine"] {
        std::fs::create_dir(host.work().join(name)).unwrap();
        set(&one, name);
    }
    host.git(&["commit", "-q", "-m", "Other projects"]);
    host.send("main");
    let mut copy = bench.open("main");
    for name in ["both", "mine"] {
        let link = link(&two, name);
        by_hand(&bench, &copy, &["update-index", "--cacheinfo", &link]);
    }
    set(&three, "both");
    set(&three, "theirs");
    host.write("a.txt", Some(b"theirs\n"));
    host.git(&["add", "a.txt"]);
    host.git(&["commit", "-q", "-m", "Theirs"]);
    host.send("main");
    let taken = take(&mut copy);
    assert_eq!(taken.submodules, [Path::new("both"), Path::new("mine")]);
    assert_eq!(taken.clashes, []);
    assert_eq!(taken.files, [Path::new("a.txt")]);
    for (name, id) in [("both", &two), ("mine", &two), ("theirs", &three)] {
        let said = by_hand(&bench, &copy, &["ls-files", "-s", name]);
        assert!(said.contains(&id[..]), "{name}: {said}");
        assert!(files_of(&copy.folder().join(name)).is_empty());
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_name_that_only_changes_its_case_is_one_file() {
    let ten = |first: &str, last: &str| format!("{first}\n2\n3\n4\n5\n6\n7\n8\n9\n{last}\n");
    for (name, mine, theirs) in [
        ("alone", "1", "10"),
        ("theirs", "1", "x"),
        ("both", "y", "x"),
    ] {
        let start = ten("1", "10");
        let bench = Bench::new(name, &[("Doc.md", start.as_bytes())]);
        let mut copy = bench.open("main");
        write(&copy, "Doc.md", ten(mine, "10").as_bytes());
        bench.host.git(&["mv", "Doc.md", "tmp.md"]);
        bench.host.git(&["mv", "tmp.md", "doc.md"]);
        let theirs = ten("1", theirs);
        bench
            .host
            .change("Renamed", &[("doc.md", Some(theirs.as_bytes()))]);
        let taken = take(&mut copy);
        assert_eq!(taken.clashes, []);
        let listed: Vec<PathBuf> = files_of(&copy.folder());
        let listed: Vec<&str> = listed
            .iter()
            .filter_map(|p| p.file_name()?.to_str())
            .collect();
        assert!(
            listed.contains(&"doc.md") && !listed.contains(&"Doc.md"),
            "{listed:?}"
        );
        assert_eq!(
            read(&copy, "doc.md"),
            theirs.replacen("1\n", &format!("{mine}\n"), 1)
        );
        let changed = names(&copy.changed().unwrap());
        assert_eq!(changed.len(), usize::from(mine != "1"), "{changed:?}");
    }
}

#[test]
fn a_project_with_long_hashes_takes_in_too() {
    let home = Folder::new("sha256-take");
    let (work, bare) = (home.0.join("work"), home.0.join("app.git"));
    std::fs::create_dir(&work).unwrap();
    let git = |args: &[&str]| told(&home.0, &work, args);
    git(&["init", "-q", "-b", "main", "--object-format=sha256"]);
    let commit = |content: &str| {
        std::fs::write(work.join("a.txt"), content).unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", content.trim()]);
    };
    commit("one\n");
    told(
        &home.0,
        &home.0,
        &["clone", "-q", "--bare", "work", "app.git"],
    );
    let place = home.0.join("place");
    let address = Address::for_tests(&bare);
    let mut copy = Copy::open(&place, &address, "main", &Access::Own, &mut on).unwrap();
    ready(&copy);
    write(&copy, "b.txt", b"mine\n");
    told(
        &home.0,
        &bare,
        &["config", "uploadpack.allowFilter", "true"],
    );
    commit("two\n");
    git(&["push", "-q", "../app.git", "main"]);
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Follows);
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(read(&copy, "a.txt"), "two\n");
    let sent = done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    assert_eq!(sent.commit.len(), 64);
    assert_eq!(told(&home.0, &bare, &["show", "main:b.txt"]), "mine");
}

/// Takes in `changed` files of a project of `all`, and gives how many Gits this
/// started, how long it took, and how long the project took to open.
fn taken_of(all: usize, changed: usize) -> (u32, Duration, Duration) {
    let paths: Vec<String> = (0..all).map(|n| format!("d{}/f{n}.txt", n % 100)).collect();
    let mut files: Vec<(&str, &[u8])> = vec![(".gitattributes", b"* text=auto\n")];
    files.extend(paths.iter().map(|p| (p.as_str(), p.as_bytes())));
    let bench = Bench::new("large", &files);
    let start = Instant::now();
    let mut copy = bench.open("main");
    let opened = start.elapsed();
    write(&copy, "d0/f0.txt", b"mine\n");
    let theirs: Vec<(&str, Option<&[u8]>)> = paths[1..=changed]
        .iter()
        .map(|p| (p.as_str(), Some(&b"theirs\n"[..])))
        .collect();
    bench.host.change("Theirs", &theirs);
    let incoming = look(&mut copy);
    let (before, start) = (copy.gits(), Instant::now());
    let taken = copy.take(incoming, &sides(), &mut on).unwrap();
    let (gits, took) = (copy.gits() - before, start.elapsed());
    assert_eq!((taken.files.len(), taken.clashes.len()), (changed, 0));
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("d0/f0.txt")]);
    println!("{changed} files of {all}: {gits} Gits, {took:?}, opened in {opened:?}");
    (gits, took, opened)
}

#[test]
fn a_large_project_does_not_take_long() {
    let (few, _, _) = taken_of(200, 5);
    let (gits, took, opened) = taken_of(20_000, 500);
    // None for each file, nor for each file that changes.
    assert!(gits <= few + 5, "{gits} Gits, and {few} in a small project");
    // The machine can be slow, and others use it: opening the project, that
    // goes once over all its files, is as slow there.
    assert!(took < opened * 10, "{took:?}, opened in {opened:?}");
}

#[test]
fn what_only_the_index_knows_is_not_lost() {
    for committed in [false, true] {
        let ignored: &[u8] = b"*.log\nout.txt\n";
        let bench = Bench::new(
            "index",
            &[
                ("a.sh", b"a\n"),
                ("b.txt", b"b\n"),
                (".gitignore", b"*.log\n"),
            ],
        );
        let host = &bench.host;
        host.change("Out", &[("out.txt", Some(b"out\n"))]);
        let mut copy = bench.open("main");
        write(&copy, "forced.log", b"forced\n");
        write(&copy, ".gitignore", ignored);
        by_hand(&bench, &copy, &["config", "core.fileMode", "false"]);
        by_hand(&bench, &copy, &["rm", "-q", "--cached", "out.txt"]);
        by_hand(&bench, &copy, &["add", "-f", "forced.log"]);
        by_hand(&bench, &copy, &["add", "--chmod=+x", "a.sh"]);
        if committed {
            by_hand(&bench, &copy, &["add", ".gitignore"]);
            by_hand(&bench, &copy, &["commit", "-q", "-m", "By hand"]);
        }
        host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);
        let taken = take(&mut copy);
        assert_eq!(taken.clashes, []);
        assert_eq!(read(&copy, "out.txt"), "out\n");
        let mut changed = names(&copy.changed().unwrap());
        changed.sort();
        let wanted = [".gitignore", "a.sh", "forced.log", "out.txt"];
        assert_eq!(changed, wanted.map(PathBuf::from), "{committed}");
        done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
        let tree = host.says(&["ls-tree", "-r", "main"]);
        assert!(
            tree.contains("forced.log") && !tree.contains("out.txt"),
            "{tree}"
        );
        let program = |l: &str| l.starts_with("100755") && l.ends_with("a.sh");
        assert!(tree.lines().any(program), "{tree}");
        assert_eq!(read(&copy, "out.txt"), "out\n");
        assert_eq!(copy.changed().unwrap(), []);
    }
}

#[test]
fn a_file_whose_lines_end_otherwise_takes_the_change() {
    let old: &[u8] = b"one\r\ntwo\r\n";
    let bench = Bench::new("endings-take", &[("a.txt", old)]);
    // The rule came after the file, that nobody wrote again.
    let host = &bench.host;
    host.write(".gitattributes", Some(b"*.txt text eol=crlf\n"));
    host.git(&["add", ".gitattributes"]);
    host.git(&["commit", "-q", "-m", "A rule"]);
    host.send("main");
    let copy = bench.open("main");
    assert_eq!(copy.changed().unwrap(), []);
    host.change("Theirs", &[("a.txt", Some(b"one\ntheirs\n"))]);
    let mut copy = Copy::resume(&closed(copy)).unwrap();
    let incoming = look(&mut copy);
    let first = closed(copy);
    for cut in 0.. {
        let mut copy = again(&bench, &first, cut);
        copy.cut_after(cut);
        let answer = take_same(&mut copy, &incoming);
        let half = copy.halfway().is_some();
        let copy = Copy::resume(&closed(copy)).unwrap();
        if half || answer.is_ok() {
            assert_eq!(read(&copy, "a.txt"), "one\r\ntheirs\r\n", "cut at {cut}");
        } else {
            assert_eq!(read(&copy, "a.txt"), "one\r\ntwo\r\n", "cut at {cut}");
        }
        assert_eq!(copy.changed().unwrap(), []);
        assert_eq!(aside(&bench, &copy, "1", "a.txt"), old);
        if cut > 0
            && let Ok(taken) = answer
        {
            assert_eq!(taken.clashes, []);
            break;
        }
    }
}

#[test]
fn a_branch_moved_by_a_command_stops_what_was_cut() {
    let bench = Bench::new("moved", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    let changes: [(&str, Option<&[u8]>); 2] =
        [("b.txt", Some(b"theirs\n")), ("c.txt", Some(b"theirs\n"))];
    bench.host.change("Theirs", &changes);
    let incoming = look(&mut copy);
    // The work is aside, the journal is written, and one file is there.
    copy.cut_after(5);
    let answer = copy.take(incoming, &sides(), &mut on);
    assert_eq!(answer.map(|_| ()), Err(Fault::Halfway(Halfway::Unfinished)));
    by_hand(&bench, &copy, &["add", "a.txt"]);
    by_hand(&bench, &copy, &["commit", "-q", "-m", "By hand"]);
    let before = state(&bench, &copy);
    let dir = copy.dir().to_path_buf();
    drop(copy);
    let mut copy = Copy::resume(&dir).unwrap();
    let moved = Err(Fault::Halfway(Halfway::Moved));
    assert_eq!(copy.halfway(), Some(Halfway::Moved));
    assert_eq!(copy.finish_taking().map(|_| ()), moved);
    let review = copy.review(&["a.txt".into()], &[], "No", new("no"));
    assert_eq!(review.map(|_| ()), moved);
    assert_eq!(state(&bench, &copy), before);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    assert!(dir.is_dir());
}

#[test]
fn a_file_git_was_told_to_not_look_at_is_not_written_over() {
    for mark in ["--assume-unchanged", "--skip-worktree"] {
        let start: [(&str, &[u8]); 3] = [("a.txt", b"a\n"), ("b.txt", b"b\n"), ("c.txt", b"c\n")];
        let bench = Bench::new("told", &start);
        let mut copy = bench.open("main");
        let marks = ["update-index", mark, "a.txt", "b.txt", "c.txt"];
        by_hand(&bench, &copy, &marks);
        write(&copy, "a.txt", b"only here\n");
        write(&copy, "b.txt", b"only here too\n");
        assert_eq!(copy.changed().unwrap(), []);
        let theirs: Option<&[u8]> = Some(b"theirs\n");
        let changes = [("a.txt", theirs), ("c.txt", theirs)];
        bench.host.change("Theirs", &changes);
        let taken = take(&mut copy);
        assert_eq!(clashes(&taken), [("a.txt", ClashKind::Whole)], "{mark}");
        assert_eq!(read(&copy, "a.txt"), "only here\n");
        assert_eq!(read(&copy, "b.txt"), "only here too\n");
        assert_eq!(read(&copy, "c.txt"), "theirs\n");
    }
}

#[test]
fn only_the_last_copies_are_kept_aside() {
    let bench = Bench::new("many", &[("a.txt", b"0\n")]);
    let mut copy = bench.open("main");
    for n in 1..=12 {
        let content = format!("{n}\n");
        bench
            .host
            .change("Theirs", &[("a.txt", Some(content.as_bytes()))]);
        assert_eq!(take(&mut copy).files.len(), 1);
    }
    let kept = [
        "for-each-ref",
        "--format=%(refname:lstrip=3)",
        "refs/vyron/aside",
    ];
    let mut kept: Vec<u32> = by_hand(&bench, &copy, &kept)
        .lines()
        .map(|n| n.parse().unwrap())
        .collect();
    kept.sort_unstable();
    assert_eq!(kept, (3..=12).collect::<Vec<u32>>());
}

#[test]
fn a_commit_made_while_the_files_are_written_takes_nothing_back() {
    let start: [(&str, &[u8]); 3] = [("a.txt", b"a\n"), ("b.txt", b"b\n"), ("c.txt", b"c\n")];
    let theirs: Option<&[u8]> = Some(b"theirs\n");
    for commit in [&["commit", "-q", "-am", "wip"][..], &["add", "-A"]] {
        let bench = Bench::new("commit-meanwhile", &start);
        let mut copy = bench.open("main");
        write(&copy, "a.txt", b"mine\n");
        bench
            .host
            .change("Theirs", &[("b.txt", theirs), ("c.txt", theirs)]);
        let incoming = look(&mut copy);
        let folder = copy.folder();
        let mut said = Vec::new();
        let taken = copy.take(incoming, &sides(), &mut |p| {
            if p.step == Step::Writing {
                let mut git = host::git(&bench.host.home.0, &folder);
                said.push(git.args(commit).output().unwrap().status.success());
            }
            true
        });
        // Git waits for its turn: it never sees some files old and some new.
        assert!(!said.is_empty() && !said.contains(&true), "{said:?}");
        assert_eq!(taken.unwrap().files.len(), 2);
        assert_eq!(copy.halfway(), None);
        assert_eq!(names(&copy.changed().unwrap()), [Path::new("a.txt")]);
        by_hand(&bench, &copy, &["commit", "-q", "-am", "Mine"]);
        done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
        let has = |path: &str| bench.host.says(&["show", &format!("main:{path}")]);
        assert_eq!(
            [has("a.txt"), has("b.txt"), has("c.txt")],
            ["mine", "theirs", "theirs"]
        );
    }
}

#[test]
fn a_branch_moved_while_the_files_are_written_is_told() {
    let bench = Bench::new("moved-meanwhile", &[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
    let mut copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    let before = state(&bench, &copy);
    bench.host.change("Theirs", &[("b.txt", Some(b"theirs\n"))]);
    let incoming = look(&mut copy);
    let home = &bench.host.home.0;
    let folder = copy.folder();
    // A command that needs no index: the commit has the old files.
    let mut moved = String::new();
    let answer = copy.take(incoming, &sides(), &mut |p| {
        if p.step == Step::Writing && moved.is_empty() {
            let old = "refs/vyron/aside/1^^{tree}";
            moved = host::told(
                home,
                &folder,
                &["commit-tree", old, "-p", "HEAD", "-m", "Old"],
            );
            host::told(home, &folder, &["update-ref", "refs/heads/main", &moved]);
        }
        true
    });
    assert_eq!(
        answer.map(|_| ()),
        Err(Fault::Halfway(Halfway::Moved)),
        "{moved}"
    );
    assert_eq!(copy.halfway(), Some(Halfway::Moved));
    let lock = copy.dir().join("vyron-git/index.lock");
    assert!(!lock.exists());
    copy.put_back().unwrap();
    assert_eq!(copy.halfway(), None);
    assert_eq!(
        state(&bench, &copy).files_and_index(),
        before.files_and_index()
    );
    // The commit made meanwhile is still there.
    by_hand(&bench, &copy, &["cat-file", "-e", &moved]);
    assert_eq!(copy.kept_aside().unwrap().len(), 1);
}

#[test]
fn a_file_that_git_ignores_from_now_on_is_not_forced_in() {
    let bench = Bench::new("covered", &[("a.txt", b"a\n")]);
    let copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    write(&copy, "dist/app.js", b"built\n");
    write(&copy, "private.json", b"private\n");
    // Put in the index by hand, it is the choice of the person.
    write(&copy, "chosen.json", b"chosen\n");
    by_hand(&bench, &copy, &["add", "chosen.json"]);
    let before = (
        state(&bench, &copy).files,
        names(&copy.changed().unwrap()).to_vec(),
    );
    let theirs: [(&str, Option<&[u8]>); 5] = [
        (".gitignore", Some(b"dist/\n*.json\n")),
        ("b.txt", Some(b"b\n")),
        ("c.txt", Some(b"c\n")),
        ("d.txt", Some(b"d\n")),
        ("e.txt", Some(b"e\n")),
    ];
    bench.host.change("Theirs", &theirs);
    let first = closed(copy);
    cut_everywhere(&bench, &first, None, |copy, taken| {
        assert_eq!(taken.clashes, []);
        let changed = names(&copy.changed().unwrap());
        assert_eq!(changed, [Path::new("a.txt"), Path::new("chosen.json")]);
        assert_eq!(read(copy, "dist/app.js"), "built\n");
        assert_eq!(read(copy, "private.json"), "private\n");
    });

    let mut copy = Copy::resume(&first).unwrap();
    take(&mut copy);
    // Put back, they are changes as they were; nothing of it is only aside.
    let after = state(&bench, &copy);
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy).files, before.0);
    assert_eq!(names(&copy.changed().unwrap()), before.1);
    assert_eq!(copy.kept_aside(), Ok(Vec::new()));
    copy.put_back().unwrap();
    assert_eq!(state(&bench, &copy), after);
    assert_eq!(copy.kept_aside(), Ok(Vec::new()));
    done(publish(&mut copy, "Mine", Target::Current, &Access::Own));
    let there = bench.host.says(&["ls-tree", "-r", "--name-only", "main"]);
    assert_eq!(
        there,
        ".gitignore\nREADME.md\na.txt\nb.txt\nc.txt\nchosen.json\nd.txt\ne.txt"
    );
}

#[test]
fn what_git_was_told_to_not_look_at_stays_hidden_and_is_never_lost() {
    for mark in ["--assume-unchanged", "--skip-worktree"] {
        let start: [(&str, &[u8]); 4] = [
            ("a.txt", b"a\n"),
            ("local.conf", b"example\n"),
            ("other.conf", b"example\n"),
            ("same.conf", b"example\n"),
        ];
        let bench = Bench::new("hidden", &start);
        let copy = bench.open("main");
        let paths = ["local.conf", "other.conf", "same.conf"];
        by_hand(
            &bench,
            &copy,
            &[&["update-index", mark][..], &paths].concat(),
        );
        write(&copy, "local.conf", b"secret\n");
        write(&copy, "other.conf", b"another secret\n");
        let marks =
            |copy: &Copy| by_hand(&bench, copy, &[&["ls-files", "-v"][..], &paths].concat());
        let before = (state(&bench, &copy), marks(&copy));
        bench.host.change(
            "Theirs",
            &[
                ("a.txt", Some(b"theirs\n")),
                ("other.conf", Some(b"theirs\n")),
                ("same.conf", Some(b"theirs\n")),
                ("b.txt", Some(b"b\n")),
                ("c.txt", Some(b"c\n")),
                ("d.txt", Some(b"d\n")),
            ],
        );
        let first = closed(copy);
        cut_everywhere(&bench, &first, None, |copy, taken| {
            assert_eq!(clashes(taken), [("other.conf", ClashKind::Whole)]);
            assert_eq!(names(&copy.changed().unwrap()), [Path::new("other.conf")]);
            assert_eq!(read(copy, "local.conf"), "secret\n");
            assert_eq!(read(copy, "other.conf"), "another secret\n");
            assert_eq!(read(copy, "same.conf"), "theirs\n");
        });

        let mut copy = Copy::resume(&first).unwrap();
        take(&mut copy);
        // To the byte in the work put aside, for it to come back.
        assert_eq!(aside(&bench, &copy, "1", "local.conf"), b"secret\n");
        assert_eq!(aside(&bench, &copy, "1^", "local.conf"), b"example\n");
        // The person keeps it: it is hidden again.
        copy.choose("other.conf".as_ref(), Side::Mine).unwrap();
        assert_eq!(copy.changed(), Ok(Vec::new()), "{mark}");
        assert_eq!(marks(&copy), before.1);
        assert_eq!(read(&copy, "other.conf"), "another secret\n");
        // Changed since, then put back: what was there first comes, and what
        // was there last is told.
        write(&copy, "local.conf", b"secret, since\n");
        let after = (state(&bench, &copy), marks(&copy));
        copy.put_back().unwrap();
        assert_eq!((state(&bench, &copy), marks(&copy)), before, "{mark}");
        let kept = copy.kept_aside().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(names(&kept[0].files), [Path::new("local.conf")]);
        copy.put_back().unwrap();
        assert_eq!((state(&bench, &copy), marks(&copy)), after, "{mark}");
        // Nothing tells that the first text of the person is an old one: it
        // is kept rather than lost.
        let kept = copy.kept_aside().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(names(&kept[0].files), [Path::new("local.conf")]);
    }
}

#[test]
fn a_hidden_file_deleted_online_is_not_published_by_itself() {
    let bench = Bench::new(
        "hidden-gone",
        &[("a.txt", b"a\n"), ("my.conf", b"example\n")],
    );
    let mut copy = bench.open("main");
    by_hand(
        &bench,
        &copy,
        &["update-index", "--skip-worktree", "my.conf"],
    );
    write(&copy, "my.conf", b"secret\n");
    bench.host.change("Theirs", &[("my.conf", None)]);
    let taken = take(&mut copy);
    assert_eq!(clashes(&taken), [("my.conf", ClashKind::DeletedOnline)]);
    assert_eq!(copy.unticked(), [] as [PathBuf; 0]);
    copy.choose("my.conf".as_ref(), Side::Mine).unwrap();
    assert_eq!(read(&copy, "my.conf"), "secret\n");
    // Nothing hides it any more: it is told, and not to be ticked.
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("my.conf")]);
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert_eq!(copy.unticked(), [Path::new("my.conf")]);
}
