//! The files of another computer, against the real `sshd` of this one.
//!
//! `scripts/ssh-server.sh` starts it and gives its folder in
//! `VYRON_TEST_SSH`. Without it these tests are skipped, unless
//! `VYRON_TEST_SERVERS=required` (the CI), where a missing server fails.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vyron_core::search::Query;
use vyron_filesystem::Exclude;
use vyron_ssh::commands::Order;
use vyron_ssh::mirror::{
    Agreed, Came, Empty, List, Look, News, Removed, Stays, Trouble, Went, copies, forget,
    forget_old,
};
use vyron_ssh::{Address, Fault, Kind, Link, Mirror, Ssh, Why, Wire};

fn server() -> Option<PathBuf> {
    match std::env::var("VYRON_TEST_SSH") {
        Ok(dir) if !dir.trim().is_empty() => Some(dir.into()),
        _ => {
            assert!(
                std::env::var("VYRON_TEST_SERVERS").as_deref() != Ok("required"),
                "VYRON_TEST_SSH is not set, and the servers are required"
            );
            eprintln!("VYRON_TEST_SSH is not set: skipped");
            None
        }
    }
}

fn go() -> AtomicBool {
    AtomicBool::new(false)
}

fn ssh(server: &Path) -> Ssh {
    Ssh::found().unwrap().with_settings(server.join("config"))
}

fn open(server: &Path, name: &str) -> Result<(Wire, Link), Why> {
    ssh(server).files(&Address::read(name).unwrap(), &go())
}

/// An empty folder for one test.
fn folder(server: &Path, name: &str) -> PathBuf {
    let dir = server.join("work").join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn bytes(path: &Path) -> &[u8] {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())
}

fn many(length: usize) -> Vec<u8> {
    let mut n = 7_u32;
    let mut next = || {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        n.to_be_bytes()[1]
    };
    (0..length).map(|_| next()).collect()
}

#[test]
fn files_are_listed_and_read() {
    let Some(server) = server() else { return };
    let dir = folder(&server, "read");
    let large = many(5_000_000);
    fs::write(dir.join("large.bin"), &large).unwrap();
    fs::write(dir.join("empty"), "").unwrap();
    fs::write(dir.join("été à la plage.txt"), "Nora\n").unwrap();
    fs::create_dir(dir.join("src")).unwrap();
    symlink("empty", dir.join("link")).unwrap();
    for n in 0..500 {
        fs::write(dir.join("src").join(format!("f{n}.rs")), "fn main() {}\n").unwrap();
    }
    let (mut wire, _link) = open(&server, "lab").unwrap();
    let real = wire.real(bytes(&dir), &go()).unwrap();
    assert_eq!(real, bytes(&dir.canonicalize().unwrap()));

    let asked = [
        bytes(&dir).to_vec(),
        bytes(&dir.join("src")).to_vec(),
        bytes(&dir.join("nothing")).to_vec(),
    ];
    let lists = wire.list(&asked, 10_000, &go()).unwrap();
    let mut names: Vec<_> = lists[0].as_ref().unwrap().iter().collect();
    names.sort_by(|a, b| a.name.cmp(&b.name));
    let seen: Vec<_> = names
        .iter()
        .map(|e| (std::str::from_utf8(&e.name).unwrap(), e.attr.kind))
        .collect();
    assert_eq!(
        seen,
        [
            ("empty", Kind::File),
            ("large.bin", Kind::File),
            ("link", Kind::Link),
            ("src", Kind::Folder),
            ("été à la plage.txt", Kind::File),
        ]
    );
    assert_eq!(names[1].attr.size, 5_000_000);
    assert_eq!(lists[1].as_ref().unwrap().len(), 500);
    assert_eq!(lists[2], Err(Fault::Missing));

    let read = wire
        .read(bytes(&dir.join("large.bin")), 10_000_000, &go())
        .unwrap();
    assert!(read.bytes == large && read.steady);
    let path = dir.join("été à la plage.txt");
    let read = wire.read(bytes(&path), 100, &go()).unwrap();
    assert_eq!(read.bytes, b"Nora\n");
    let real = fs::metadata(&path).unwrap();
    assert_eq!(i64::from(read.attr.time), real.mtime());
    assert_eq!(read.attr.mode, real.mode() & 0o7777);
    // A folder is not read, and the connection goes on.
    let not = wire.read(bytes(&dir.join("src")), 100, &go());
    assert_eq!(not, Err(Fault::NotFile));
    let too = wire.read(bytes(&dir.join("large.bin")), 100, &go());
    assert_eq!(too, Err(Fault::TooMuch));
    assert_eq!(
        wire.read(bytes(&dir.join("link")), 9, &go()).unwrap().bytes,
        b""
    );
}

#[test]
fn a_file_takes_the_place_of_another_in_one_go() {
    let Some(server) = server() else { return };
    let dir = folder(&server, "write");
    let old = dir.join("shop.py");
    fs::write(&old, "old").unwrap();
    let (mut wire, _link) = open(&server, "lab").unwrap();
    assert!(wire.replaces());
    let new = dir.join(".shop.py.new");
    let holds = many(3_000_001);
    wire.create(bytes(&new), &holds, 0o755, &go()).unwrap();
    assert_eq!(fs::read_to_string(&old).unwrap(), "old");
    // What is there is never written over.
    assert!(wire.create(bytes(&new), b"x", 0o600, &go()).is_err());
    assert!(wire.rename(bytes(&new), bytes(&old), &go()).is_err());
    wire.replace(bytes(&new), bytes(&old), &go()).unwrap();
    assert!(fs::read(&old).unwrap() == holds);
    let mode = fs::metadata(&old).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o755);
    assert!(!new.exists());

    let sub = dir.join("sub");
    wire.make_folder(bytes(&sub), &go()).unwrap();
    wire.rename(bytes(&old), bytes(&sub.join("a b")), &go())
        .unwrap();
    assert!(wire.remove_folder(bytes(&sub), &go()).is_err());
    wire.remove(bytes(&sub.join("a b")), &go()).unwrap();
    wire.remove_folder(bytes(&sub), &go()).unwrap();
    assert!(!sub.exists());
}

#[test]
fn each_refusal_has_its_reason() {
    let Some(server) = server() else { return };
    let why = |name: &str| open(&server, name).err();
    assert_eq!(why("stranger"), Some(Why::Refused));
    assert_eq!(why("unknown"), Some(Why::NotKnown));
    assert_eq!(why("wrong"), Some(Why::AnotherKey));
    // A key with a phrase, and nobody to ask.
    assert_eq!(why("phrase"), Some(Why::Refused));
    // No server there.
    assert_eq!(why("lab:1/"), Some(Why::Silent));
}

#[test]
fn the_settings_start_nothing_here_nor_there() {
    let Some(server) = server() else { return };
    let (mut wire, link) = open(&server, "lab").unwrap();
    wire.real(b".", &go()).unwrap();
    drop((wire, link));
    for name in ["a-command-ran-here", "a-command-ran-there"] {
        assert!(!server.join(name).exists(), "{name}");
    }
}

#[test]
fn the_person_is_asked_for_the_phrase_of_a_key() {
    let Some(server) = server() else { return };
    let dir = folder(&server, "ask");
    let ask = dir.join("ask.sh");
    let asked = dir.join("asked");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$1\" >> '{}'\necho 'a phrase of the tests'\n",
        asked.display()
    );
    fs::write(&ask, script).unwrap();
    fs::set_permissions(&ask, fs::Permissions::from_mode(0o700)).unwrap();
    let ssh = ssh(&server)
        .with_variable("SSH_ASKPASS", &ask)
        .with_variable("SSH_ASKPASS_REQUIRE", "force");
    let (mut wire, _link) = ssh.files(&Address::read("phrase").unwrap(), &go()).unwrap();
    wire.real(b".", &go()).unwrap();
    let asked = fs::read_to_string(asked).unwrap();
    assert!(asked.contains("passphrase for key"), "{asked}");
}

#[test]
fn a_connection_that_is_cut_or_stopped_says_so_soon() {
    let Some(server) = server() else { return };
    let (mut wire, mut link) = open(&server, "lab").unwrap();
    link.stop();
    let since = Instant::now();
    while wire.over().is_none() {
        // What was on its way can still answer.
        let _ = wire.real(b".", &go());
        assert!(since.elapsed() < Duration::from_secs(5));
    }
    assert_eq!(wire.real(b".", &go()), Err(Fault::Lost));

    // Told to stop while `ssh` still asks something.
    let dir = folder(&server, "slow");
    let ask = dir.join("ask.sh");
    fs::write(&ask, "#!/bin/sh\nexec sleep 30\n").unwrap();
    fs::set_permissions(&ask, fs::Permissions::from_mode(0o700)).unwrap();
    let ssh = ssh(&server)
        .with_variable("SSH_ASKPASS", &ask)
        .with_variable("SSH_ASKPASS_REQUIRE", "force");
    let stop = go();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(400));
            stop.store(true, Ordering::Relaxed);
        });
        let since = Instant::now();
        let tried = ssh.files(&Address::read("phrase").unwrap(), &stop);
        assert_eq!(tried.err(), Some(Why::Stopped));
        assert!(since.elapsed() < Duration::from_secs(5));
    });
}

/// The copy of a project of 5,000 files.
#[test]
fn a_whole_project_comes_and_goes_on_without_the_server() {
    let Some(server) = server() else { return };
    let dir = folder(&server, "whole");
    let mut wanted = Vec::new();
    for n in 0..5000 {
        let file = format!("part{}/sub{}/f{n}.py", n % 10, n % 300);
        let path = dir.join(&file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("# {n}\n").repeat(n % 200)).unwrap();
        wanted.push(file);
    }
    wanted.sort();
    fs::create_dir(dir.join("target")).unwrap();
    fs::write(dir.join("target/large"), "x").unwrap();
    fs::write(dir.join("run.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(dir.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("/etc/passwd", dir.join("away")).unwrap();
    symlink("part1", dir.join("parts")).unwrap();
    symlink("run.sh", dir.join("start")).unwrap();

    let shelf = folder(&server, "shelf");
    let address = Address::read("lab").unwrap();
    let (mut wire, link) = open(&server, "lab").unwrap();
    let real = String::from_utf8(wire.real(bytes(&dir), &go()).unwrap()).unwrap();
    let mirror = Mirror::open(&shelf, &address.at(&real), |n| n.into()).unwrap();
    let start = Instant::now();
    let list = mirror
        .list(&mut wire, &Exclude::new(&["target"]), &go())
        .unwrap();
    eprintln!("listed in {:?}", start.elapsed());
    assert_eq!(list.files.len(), 5004);
    assert_eq!(list.links, ["away", "parts", "start"]);

    let start = Instant::now();
    let done = AtomicUsize::new(0);
    let brought = mirror.bring(&mut wire, &list, &list.files, &done, &go());
    eprintln!("came in {:?}", start.elapsed());
    assert!(brought.stopped.is_none(), "{:?}", brought.stopped);
    assert_eq!(
        (done.into_inner(), brought.changes.files.len()),
        (5004, 5002)
    );
    for (file, came) in &brought.files {
        match file.as_str() {
            "away" => assert!(matches!(came, Came::Leads), "{came:?}"),
            "parts" => assert!(matches!(came, Came::Failed(Fault::NotFile)), "{came:?}"),
            _ => assert!(matches!(came, Came::Here), "{file}: {came:?}"),
        }
    }
    for file in &wanted {
        assert_eq!(
            fs::read(mirror.folder().join(file)).unwrap(),
            fs::read(dir.join(file)).unwrap()
        );
    }
    let mode = |name: &str| fs::metadata(mirror.folder().join(name)).unwrap().mode() & 0o777;
    assert_eq!((mode("run.sh"), mode("start")), (0o700, 0o700));
    assert_eq!(mode(&wanted[0]), 0o600);

    // The other computer is off: all that came is still here.
    drop((wire, link));
    let mirror = Mirror::open(&shelf, &address.at(&real), |n| n.into()).unwrap();
    let list = mirror.last_list().unwrap();
    let away = mirror.away(&list).unwrap();
    assert_eq!(away.len(), 2);
    fs::remove_dir_all(&shelf).unwrap();
}

/// The names there that a send left on their way.
fn on_their_way(dir: &Path) -> usize {
    let names = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name());
    names
        .filter(|n| n.to_string_lossy().starts_with(".vyron-send-"))
        .count()
}

#[test]
fn what_is_saved_here_goes_there_even_after_a_cut() {
    let Some(server) = server() else { return };
    let dir = folder(&server, "save");
    let shelf = folder(&server, "save-shelf");
    fs::create_dir(dir.join("src")).unwrap();
    let cart = dir.join("src/cart.py");
    fs::write(&cart, "TOTAL = 0\n").unwrap();
    fs::set_permissions(&cart, fs::Permissions::from_mode(0o750)).unwrap();
    let address = Address::read("lab").unwrap();
    let (mut wire, mut link) = open(&server, "lab").unwrap();
    let real = String::from_utf8(wire.real(bytes(&dir), &go()).unwrap()).unwrap();
    let mirror = Mirror::open(&shelf, &address.at(&real), |n| n.into()).unwrap();
    let list = mirror.list(&mut wire, &Exclude::default(), &go()).unwrap();
    let file = ["src/cart.py".to_owned()];
    let done = AtomicUsize::new(0);
    mirror.bring(&mut wire, &list, &file, &done, &go());
    let here = mirror.folder().join("src/cart.py");
    let no = |_: &str| Some(Agreed::default());

    // Saved: in one go, with its permissions.
    let before = fs::metadata(&cart).unwrap().ino();
    fs::write(&here, "TOTAL = 1\n").unwrap();
    mirror.changed(std::slice::from_ref(&here)).unwrap();
    let sent = mirror.send(&mut wire, no, &go());
    assert!(matches!(sent.files[..], [(_, Went::There)]), "{sent:?}");
    assert_eq!(fs::read_to_string(&cart).unwrap(), "TOTAL = 1\n");
    let after = fs::metadata(&cart).unwrap();
    assert_ne!(after.ino(), before);
    assert_eq!(after.mode() & 0o777, 0o750);

    // A large one, whose connection ends on its way.
    let large = many(40_000_000);
    fs::write(&here, &large).unwrap();
    mirror.changed(std::slice::from_ref(&here)).unwrap();
    let mut seen = false;
    std::thread::scope(|scope| {
        let sending = scope.spawn(|| mirror.send(&mut wire, no, &go()));
        while !sending.is_finished() && !seen {
            seen = on_their_way(&dir.join("src")) == 1;
        }
        link.stop();
        let sent = sending.join().unwrap();
        assert!(!seen || sent.stopped.is_some(), "{sent:?}");
    });
    assert!(seen, "it was not cut on its way");
    assert_eq!(fs::read_to_string(&cart).unwrap(), "TOTAL = 1\n");
    assert_eq!(on_their_way(&dir.join("src")), 1);
    assert_eq!(mirror.waiting().unwrap(), file);
    let (mut wire, _link) = open(&server, "lab").unwrap();
    let start = Instant::now();
    let sent = mirror.send(&mut wire, no, &go());
    eprintln!("40 MB sent in {:?}", start.elapsed());
    assert!(matches!(sent.files[..], [(_, Went::There)]), "{sent:?}");
    assert!(fs::read(&cart).unwrap() == large);
    assert_eq!(on_their_way(&dir.join("src")), 0);
    assert!(mirror.waiting().unwrap().is_empty());

    // Changed there: left alone.
    fs::write(&cart, "TOTAL = 9\n").unwrap();
    fs::write(&here, "TOTAL = 2\n").unwrap();
    mirror.changed(std::slice::from_ref(&here)).unwrap();
    let start = Instant::now();
    let sent = mirror.send(&mut wire, no, &go());
    assert!(matches!(sent.files[..], [(_, Went::Moved(_))]), "{sent:?}");
    let Went::Moved(seen) = sent.files.into_iter().next().unwrap().1 else {
        unreachable!()
    };
    let agreed = |_: &str| {
        Some(Agreed {
            over: Some(seen.clone()),
            ..Agreed::default()
        })
    };
    let sent = mirror.send(&mut wire, agreed, &go());
    assert!(matches!(sent.files[..], [(_, Went::There)]), "{sent:?}");
    eprintln!("a small one, asked then sent, in {:?}", start.elapsed());
    assert_eq!(fs::read_to_string(&cart).unwrap(), "TOTAL = 2\n");

    // A folder where nothing can be made: in its place, with a yes.
    fs::set_permissions(dir.join("src"), fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(dir.join("src/try"), "").is_err() {
        fs::write(&here, "TOTAL = 3\n").unwrap();
        mirror.changed(std::slice::from_ref(&here)).unwrap();
        let sent = mirror.send(&mut wire, no, &go());
        assert!(matches!(sent.files[..], [(_, Went::InPlace)]), "{sent:?}");
        let agreed = |_: &str| {
            Some(Agreed {
                in_place: true,
                ..Agreed::default()
            })
        };
        let sent = mirror.send(&mut wire, agreed, &go());
        assert!(matches!(sent.files[..], [(_, Went::There)]), "{sent:?}");
        assert_eq!(fs::read_to_string(&cart).unwrap(), "TOTAL = 3\n");
    }
    fs::set_permissions(dir.join("src"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&shelf).unwrap();
}

/// A folder there, its copy here, and the connection between both.
struct Both {
    there: PathBuf,
    shelf: PathBuf,
    mirror: Mirror,
    wire: Wire,
    _link: Link,
    list: List,
}

impl Both {
    fn new(server: &Path, name: &str, files: &[(&str, &str)]) -> Both {
        let base = folder(server, name).canonicalize().unwrap();
        let (there, shelf) = (base.join("shop"), base.join("here"));
        for (file, text) in files {
            let file = there.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let (mut wire, link) = open(server, "lab").unwrap();
        let address = Address::read("lab").unwrap().at(there.to_str().unwrap());
        let mirror = Mirror::open(&shelf, &address, |name| name.into()).unwrap();
        let list = mirror.list(&mut wire, &Exclude::default(), &go()).unwrap();
        Both {
            there,
            shelf: shelf.canonicalize().unwrap(),
            mirror,
            wire,
            _link: link,
            list,
        }
    }

    fn bring(&mut self, files: &[&str]) {
        let files: Vec<String> = files.iter().map(|f| (*f).to_owned()).collect();
        let done = AtomicUsize::new(0);
        let brought = (self.mirror).bring(&mut self.wire, &self.list, &files, &done, &go());
        assert!(brought.stopped.is_none());
        assert!(brought.files.iter().all(|(_, c)| matches!(c, Came::Here)));
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Stays> {
        let (old, new) = (self.mirror.path(from), self.mirror.path(to));
        let here = || {
            fs::create_dir_all(new.parent().unwrap())?;
            fs::rename(old, new)
        };
        self.mirror
            .rename(&mut self.wire, from, to, here, &go())
            .unwrap()
    }

    fn remove(&mut self, path: &str) -> Result<Removed, Stays> {
        let done = AtomicUsize::new(0);
        self.mirror
            .remove(&mut self.wire, &self.list, path, &done, &go())
            .unwrap()
    }

    fn news(&mut self, folders: &[&str], files: &[&str], empty: &mut Empty) -> News {
        let owned = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
        let look = Look {
            folders: owned(folders),
            files: owned(files),
        };
        let exclude = Exclude::default();
        let news = (self.mirror)
            .news(&mut self.wire, &self.list, &exclude, &look, empty, &go())
            .unwrap();
        if let Some(list) = &news.list {
            self.list = list.clone();
        }
        news
    }
}

const SHOP: &[(&str, &str)] = &[
    ("notes.md", "# Notes\n"),
    ("src/cart.py", "cart\n"),
    ("src/deep/tax.py", "tax\n"),
];

#[test]
fn a_name_changes_there_and_nothing_is_written_over() {
    let Some(server) = server() else { return };
    let mut b = Both::new(&server, "rename", SHOP);
    b.bring(&["src/cart.py", "notes.md"]);
    // A folder, in one that is not there yet: what is known follows.
    b.rename("src", "app/code").unwrap();
    assert_eq!(
        fs::read_to_string(b.there.join("app/code/deep/tax.py")).unwrap(),
        "tax\n"
    );
    assert!(!b.there.join("src").exists());
    assert!(b.mirror.path("app/code/cart.py").exists());
    assert_eq!(b.mirror.gather().unwrap(), 0);
    let known: Vec<String> = b.mirror.known().unwrap().into_keys().collect();
    assert_eq!(known, ["app/code/cart.py", "notes.md"]);
    let list = b.list.renamed("src", "app/code");
    let real = b
        .mirror
        .list(&mut b.wire, &Exclude::default(), &go())
        .unwrap();
    assert_eq!(list, real);

    fs::write(b.there.join("taken.md"), "somebody's\n").unwrap();
    let taken = b.rename("notes.md", "taken.md");
    assert!(matches!(taken, Err(Stays::Taken)), "{taken:?}");
    assert_eq!(
        fs::read_to_string(b.there.join("taken.md")).unwrap(),
        "somebody's\n"
    );
    let gone = b.rename("nothing.md", "x.md");
    assert!(matches!(gone, Err(Stays::Gone)), "{gone:?}");
    // What waits goes first.
    let notes = b.mirror.path("notes.md");
    fs::write(&notes, "mine\n").unwrap();
    b.mirror.changed(&[notes]).unwrap();
    let waits = b.rename("notes.md", "x.md");
    assert!(
        matches!(&waits, Err(Stays::Waits(f)) if f == "notes.md"),
        "{waits:?}"
    );
    // A link leads out of the folder: nothing moves there.
    let out = folder(&server, "rename-out");
    fs::write(out.join("theirs.md"), "").unwrap();
    symlink(&out, b.there.join("away")).unwrap();
    for (from, to) in [
        ("away/theirs.md", "mine.md"),
        ("app/code/cart.py", "away/c.py"),
    ] {
        let leads = b.rename(from, to);
        assert!(matches!(leads, Err(Stays::Leads)), "{leads:?}");
    }
    assert!(out.join("theirs.md").exists() && b.there.join("app/code/cart.py").exists());
}

#[test]
fn only_what_is_shown_is_deleted_there() {
    let Some(server) = server() else { return };
    let mut b = Both::new(&server, "remove", SHOP);
    b.bring(&["src/cart.py"]);
    // Somebody works on one of them: nothing goes.
    fs::write(b.there.join("src/cart.py"), "longer than before\n").unwrap();
    let changed = b.remove("src");
    assert!(
        matches!(&changed, Err(Stays::Changed(f)) if f == "src/cart.py"),
        "{changed:?}"
    );
    assert!(b.there.join("src/deep/tax.py").exists());

    b.bring(&["src/cart.py"]);
    fs::write(b.there.join("src/new.py"), "came since\n").unwrap();
    let removed = b.remove("src").unwrap();
    assert_eq!(removed.files, ["src/cart.py", "src/deep/tax.py"]);
    assert!(removed.folder_stays && removed.failed.is_none());
    // The folder that is empty went, not the one with a file nobody saw.
    assert!(!b.there.join("src/deep").exists());
    assert!(b.there.join("src/new.py").exists());
    b.mirror.gone(&removed.files).unwrap();
    assert!(b.mirror.known().unwrap().is_empty());
    b.list = b.list.without(&removed.files);
    assert_eq!(b.list.files, ["notes.md"]);

    // Of a link only the link goes, and nothing beyond one.
    let out = folder(&server, "remove-out");
    fs::write(out.join("theirs.md"), "").unwrap();
    symlink(out.join("theirs.md"), b.there.join("link.md")).unwrap();
    symlink(&out, b.there.join("away")).unwrap();
    b.list = b.list.with(&["away/theirs.md".into(), "link.md".into()]);
    b.list.links = vec!["link.md".into()];
    let leads = b.remove("away");
    assert!(matches!(leads, Err(Stays::Leads)), "{leads:?}");
    let removed = b.remove("link.md").unwrap();
    assert!(!removed.folder_stays);
    assert!(b.there.join("link.md").symlink_metadata().is_err());
    assert!(out.join("theirs.md").exists());
}

#[test]
fn what_changes_there_is_seen_here() {
    let Some(server) = server() else { return };
    let mut b = Both::new(&server, "news", SHOP);
    b.bring(&["notes.md", "src/cart.py", "src/deep/tax.py"]);
    let mut empty = Empty::new();
    let news = b.news(&["", "src"], &["notes.md"], &mut empty);
    assert!(news.list.is_none() && news.changed.is_empty() && news.changes.is_empty());

    fs::write(b.there.join("notes.md"), "# Somebody was here\n").unwrap();
    fs::write(b.there.join("src/new.py"), "").unwrap();
    fs::create_dir_all(b.there.join("art/icons")).unwrap();
    fs::write(b.there.join("art/icons/cart.svg"), "<svg/>").unwrap();
    fs::create_dir_all(b.there.join("void/deeper")).unwrap();
    fs::remove_dir_all(b.there.join("src/deep")).unwrap();
    let news = b.news(&["", "src"], &["notes.md"], &mut empty);
    let changed: Vec<&String> = news.changed.iter().map(|(file, _)| file).collect();
    assert_eq!(changed, ["notes.md"]);
    let files = [
        "art/icons/cart.svg",
        "notes.md",
        "src/cart.py",
        "src/new.py",
    ];
    assert_eq!(b.list.files, files);
    // What went there went here: nothing of it was changed.
    assert!(!b.mirror.path("src/deep/tax.py").exists());
    assert_eq!(news.changes.files.len(), 1);
    let whole = b.mirror.list(&mut b.wire, &Exclude::default(), &go());
    assert_eq!(whole.unwrap(), b.list);
    assert!(empty.contains("void/deeper"), "{empty:?}");
    // A folder without files is not read again each time.
    let news = b.news(&["", "src"], &[], &mut empty);
    assert!(news.list.is_none());

    // One that was changed here stays, even deleted there.
    let cart = b.mirror.path("src/cart.py");
    fs::write(&cart, "mine\n").unwrap();
    fs::remove_file(b.there.join("src/cart.py")).unwrap();
    b.news(&["src"], &["src/cart.py"], &mut empty);
    assert_eq!(fs::read_to_string(&cart).unwrap(), "mine\n");
    assert!(b.mirror.gather().unwrap() == 1);

    // The same at a new connection, for what the list does not have.
    fs::remove_file(b.there.join("notes.md")).unwrap();
    let list = b.mirror.list(&mut b.wire, &Exclude::default(), &go());
    let changes = b.mirror.follow_list(&mut b.wire, &list.unwrap(), &go());
    assert_eq!(changes.unwrap().files.len(), 1);
    assert!(!b.mirror.path("notes.md").exists() && cart.exists());
    // What the settings hide is still there: it does not go.
    b.bring(&["src/new.py"]);
    let hides = Exclude::new(&["*.py".to_owned()]);
    let list = b.mirror.list(&mut b.wire, &hides, &go()).unwrap();
    let changes = b.mirror.follow_list(&mut b.wire, &list, &go()).unwrap();
    assert!(changes.is_empty() && b.mirror.path("src/new.py").exists());
}

#[test]
fn a_copy_is_forgotten_only_when_nothing_is_lost() {
    let Some(server) = server() else { return };
    let mut b = Both::new(&server, "forget", SHOP);
    b.bring(&["notes.md"]);
    let shelf = b.shelf.clone();
    let copy = || copies(&shelf).into_iter().next().unwrap();
    // Saved, and not noted yet.
    fs::write(b.mirror.path("notes.md"), "mine\n").unwrap();
    let waits = forget(&shelf, &copy(), false);
    assert!(matches!(waits, Err(Trouble::Waits(1))), "{waits:?}");
    assert!(forget_old(&shelf, Duration::ZERO, |_| false).is_empty());
    let sent = b
        .mirror
        .send(&mut b.wire, |_| Some(Agreed::default()), &go());
    assert!(sent.stopped.is_none());
    // A window has it.
    let inside = b.mirror.enter().unwrap();
    let busy = forget(&shelf, &copy(), true);
    assert!(matches!(busy, Err(Trouble::Busy)), "{busy:?}");
    drop(inside);
    // Opened today: it stays. One that is kept too.
    let month = Duration::from_secs(30 * 24 * 3600);
    assert!(forget_old(&shelf, month, |_| false).is_empty());
    let record = shelf.join(b.mirror.id().to_string()).join("copy.json");
    let text = fs::read_to_string(&record).unwrap();
    let mut kept: serde_json::Value = serde_json::from_str(&text).unwrap();
    kept["opened"] = 1_700_000_000.into();
    fs::write(&record, kept.to_string()).unwrap();
    assert!(forget_old(&shelf, month, |_| true).is_empty());
    // What a stop left goes too.
    fs::create_dir(shelf.join(".going-cut")).unwrap();
    assert_eq!(forget_old(&shelf, month, |_| false).len(), 1);
    assert_eq!(fs::read_dir(&shelf).unwrap().count(), 0);
    assert_eq!(
        fs::read_to_string(b.there.join("notes.md")).unwrap(),
        "mine\n"
    );
    // Nothing else than a copy is ever deleted.
    let mut other = Both::new(&server, "forget-other", SHOP);
    other.bring(&["notes.md"]);
    let copy = copies(&other.shelf).remove(0);
    assert!(matches!(forget(&shelf, &copy, true), Err(Trouble::Other)));
    assert!(copy.folder.join("notes.md").exists());
}

#[test]
fn a_command_runs_there_and_a_text_is_found() {
    let Some(server) = server() else { return };
    let dir = folder(&server, "commands");
    for (name, text) in [
        ("notes.md", "Le TOTAL est en centimes.\n"),
        ("src/cart.py", "total = 0\n"),
        ("src/it's here.py", "Total\n"),
        ("src/other.py", "nothing\n"),
        ("target/built.py", "total\n"),
        (".git/config", "total\n"),
        ("[a]/kept.txt", "total\n"),
    ] {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::write(dir.join("large.txt"), "total\n".repeat(1_000_000)).unwrap();
    symlink("notes.md", dir.join("link.md")).unwrap();
    let address = Address::read("lab").unwrap();
    let mut shell = ssh(&server).commands(&address, &go()).unwrap();
    let place = dir.to_str().unwrap();
    let done = shell.run(&Order::new(place, "pwd"), 1000, &go()).unwrap();
    assert_eq!(done.out, format!("{place}\n").as_bytes());
    let quiet = !server.join("a-command-ran-here").exists();
    assert!(quiet && !server.join("a-command-ran-there").exists());

    let exclude = Exclude::new(&["target", ".git"]);
    let mut find = |text: &str, case_sensitive: bool| {
        let query = Query {
            text: text.into(),
            case_sensitive,
            ..Query::default()
        };
        let piece = query.piece();
        let mut names = shell
            .holding(place, piece.as_ref(), &exclude, &go())
            .unwrap();
        names.sort();
        names
    };
    let four = [
        "[a]/kept.txt",
        "notes.md",
        "src/cart.py",
        "src/it's here.py",
    ];
    assert_eq!(find("total", false), four);
    assert_eq!(find("total", true), ["[a]/kept.txt", "src/cart.py"]);
    assert_eq!(find("$(id)", true), [""; 0]);
    // Nothing sure to look for: all of them are to be read.
    assert_eq!(find("ks", false).len(), 5);

    // As the same search here, whatever hides a name.
    let odd = Exclude::new(&["[a]", "it's*", "n?tes.md"]);
    let piece = Query::new("total").piece();
    let mut names = shell.holding(place, piece.as_ref(), &odd, &go()).unwrap();
    names.retain(|name| !name.split('/').any(|part| odd.matches(part)));
    names.sort();
    assert_eq!(names, ["src/cart.py", "target/built.py"]);
}

#[test]
fn a_command_needs_the_same_proof_as_the_files() {
    let Some(server) = server() else { return };
    for (name, why) in [
        ("stranger", Why::Refused),
        ("unknown", Why::NotKnown),
        ("wrong", Why::AnotherKey),
    ] {
        let address = Address::read(name).unwrap();
        let tried = ssh(&server).commands(&address, &go());
        assert_eq!(tried.err(), Some(why), "{name}");
    }
}
