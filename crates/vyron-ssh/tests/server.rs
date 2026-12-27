//! The files of another computer, against the real `sshd` of this one.
//!
//! `scripts/ssh-server.sh` starts it and gives its folder in
//! `VYRON_TEST_SSH`. Without it these tests are skipped, unless
//! `VYRON_TEST_SERVERS=required` (the CI), where a missing server fails.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vyron_ssh::{Address, Fault, Kind, Link, Ssh, Why, Wire};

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
