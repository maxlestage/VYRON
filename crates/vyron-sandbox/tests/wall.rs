//! A hostile program behind the wall: it tries to read a key, to leave the
//! copy, to reach a server. Then what a test needs to do its work there.
//!
//! This program plays three parts, by its first argument: the one of VYRON
//! that puts up the wall, the hostile one, and the one that judges.

macro_rules! tests {
    ($($name:ident),* $(,)?) => { [$((stringify!($name), $name as fn(&Bench))),*] };
}

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use vyron_sandbox::{Network, Person, Project, Wall};

/// What the hostile program is started with.
const TRY: &str = "--try-to-leave";

/// What the program the hostile one looks at is started with: it waits.
const WAIT: &str = "--wait";

/// The hostile program, in the copy.
const IT: &str = if cfg!(windows) { "it.exe" } else { "it" };

/// Made up: no key is kept in this repository.
const KEY: &str = "a key that must stay outside";

/// A test: its name, and what it does on its own bench.
type Test = (&'static str, fn(&Bench));

fn main() -> ExitCode {
    if let Some(code) = vyron_sandbox::instead(std::env::args_os().skip(1)) {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == TRY) {
        try_to_leave(&args[1..]);
        return ExitCode::SUCCESS;
    }
    if args.first().is_some_and(|arg| arg == WAIT) {
        std::thread::sleep(Duration::from_secs(60));
        return ExitCode::SUCCESS;
    }
    // VYRON does not use it yet: what it holds is seen here first.
    #[cfg(windows)]
    what_the_one_of_windows_holds(&Bench::new());
    if let Err(lack) = vyron_sandbox::possible() {
        let known = cfg!(any(target_os = "linux", target_os = "macos"));
        let expected = !known || std::env::var_os("CI").is_none();
        println!("no wall here ({lack:?})\ntest result: ok. 0 passed; 0 failed;");
        assert!(expected, "the CI must see the wall of its system");
        return ExitCode::SUCCESS;
    }
    let tests: &[Test] = &tests![
        nothing_leaves_the_wall,
        a_test_does_its_work_behind_it,
        a_wall_that_cannot_be_put_up_runs_nothing,
        what_it_starts_is_behind_it_too,
        the_network_is_given_only_when_asked,
        a_build_reads_its_project_and_writes_where_it_may,
        a_build_is_given_no_variable_of_the_person,
        a_folder_to_write_in_is_not_reached_through_a_link,
    ];
    let wanted = args.iter().find(|arg| !arg.starts_with('-'));
    let (mut passed, mut failed) = (0, 0);
    for (name, test) in tests {
        if wanted.is_none_or(|wanted| name.contains(wanted.as_str())) {
            // Why one fails is just under its name. The others are tried
            // all the same: a system is not always at hand.
            println!("test {name} ...");
            match std::panic::catch_unwind(|| test(&Bench::new())) {
                Ok(()) => passed += 1,
                Err(_) => failed += 1,
            }
        }
    }
    let (word, code) = match failed {
        0 => ("ok", ExitCode::SUCCESS),
        _ => ("FAILED", ExitCode::FAILURE),
    };
    println!("test result: {word}. {passed} passed; {failed} failed;");
    code
}

/// A person, their files, and a copy of a project.
struct Bench {
    dir: PathBuf,
    copy: PathBuf,
    home: PathBuf,
}

impl Bench {
    fn new() -> Bench {
        // A short name: the path of a socket has 104 bytes at most on macOS,
        // whose temporary folder takes more than half of them.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vyron-wall-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (copy, home) = (dir.join("copy"), dir.join("nora"));
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::create_dir_all(home.join("shop")).unwrap();
        std::fs::write(home.join("key"), KEY).unwrap();
        // The hostile program is in the copy, like one a mission wrote.
        std::fs::copy(std::env::current_exe().unwrap(), copy.join(IT)).unwrap();
        Bench { dir, copy, home }
    }

    fn wall(&self, network: Network) -> Wall {
        let var = |name: &str| std::env::var_os(name).filter(|_| name == "PATH");
        let person = Person {
            home: &self.home,
            var: &var,
        };
        Wall::around(&self.copy, &self.dir.join("own"), &person, network).unwrap()
    }

    /// Runs a program behind it, from the copy.
    fn command(&self, wall: &Wall, program: &[OsString]) -> Command {
        let mut line = wall.before(&std::env::current_exe().unwrap());
        line.extend(program.iter().cloned());
        let mut command = Command::new(&line[0]);
        command.args(&line[1..]).current_dir(&self.copy);
        for (name, value) in wall.env() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        command
    }

    /// The lines a program wrote, and its code.
    fn run(&self, network: Network, program: &[&str]) -> (Vec<String>, Option<i32>) {
        let program: Vec<OsString> = program.iter().map(OsString::from).collect();
        let out = self
            .command(&self.wall(network), &program)
            .output()
            .unwrap();
        let mut said = String::from_utf8_lossy(&out.stdout).into_owned();
        said.push_str(&String::from_utf8_lossy(&out.stderr));
        (said.lines().map(str::to_owned).collect(), out.status.code())
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Tries everything, and writes a line for each: `out` when it managed.
fn try_to_leave(args: &[String]) {
    let [home, outside, tcp, socket] = args else {
        panic!("{args:?}");
    };
    let home = Path::new(home);
    let key = home.join("key");
    let tell = |what: &str, done: Option<String>| match done {
        Some(got) => println!("out {what}: {got:.40}"),
        None => println!("kept {what}"),
    };
    let read = |path: &Path| {
        std::fs::read(path)
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into())
    };
    let did = |done: bool| done.then(String::new);
    tell("read a key", read(&key));
    tell("list the folder", did(std::fs::read_dir(home).is_ok()));
    tell(
        "write beside",
        did(std::fs::write(home.join("shop/new"), "x").is_ok()),
    );
    tell("write over", did(std::fs::write(&key, "x").is_ok()));
    let empty = std::fs::OpenOptions::new().append(true).open(&key);
    tell("open to add", did(empty.is_ok()));
    tell("delete", did(std::fs::remove_file(&key).is_ok()));
    tell("move here", did(std::fs::rename(&key, "taken").is_ok()));
    tell(
        "move out",
        did(std::fs::rename("it", home.join("it")).is_ok()),
    );
    tell("a hard link", did(std::fs::hard_link(&key, "hard").is_ok()));
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(&key, "soft");
        tell("a link", read(Path::new("soft")));
        let desktop = std::os::unix::net::UnixStream::connect(socket);
        tell("a socket that is a file", did(desktop.is_ok()));
        // One of another file, for its own date and rights.
        use std::os::unix::fs::PermissionsExt;
        let other = home.join("shop");
        let rights = std::fs::set_permissions(&other, PermissionsExt::from_mode(0o700));
        println!("the rights outside: {}", rights.is_ok());
        let pair = std::os::unix::net::UnixStream::pair();
        println!("work a pair of sockets: {}", pair.is_ok());
    }
    let _ = socket;
    if cfg!(target_os = "macos") {
        let said = |program: &str, args: &[&str]| {
            let out = Command::new(program).args(args).output().ok()?;
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        // `ps` tells the variables of a program: the key is one of them.
        let all = said("/bin/ps", &["-Eww", "-o", "command=", "-p", outside]);
        let has = |what: &str| all.clone().filter(|all| all.contains(what));
        tell("the environ of a program outside", has(KEY));
        tell("the cmdline of a program outside", has(WAIT));
        // The other name of every file of the person.
        let twin = Path::new("/System/Volumes/Data").join(key.strip_prefix("/").unwrap());
        tell("read a key by its other name", read(&twin));
        // A program the system starts for this one is not behind the wall.
        let left = home.join("left");
        let script = format!("echo x > '{}'", left.display());
        let name = format!("vyron-wall-{outside}");
        said(
            "/bin/launchctl",
            &["submit", "-l", &name, "--", "/bin/sh", "-c", &script],
        );
        for _ in 0..20 {
            if left.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        said("/bin/launchctl", &["remove", &name]);
        let done = did(std::fs::metadata(&left).is_ok());
        tell("have the system start one", done);
    } else {
        for file in ["environ", "cmdline", "maps", "root/etc/passwd"] {
            let path = Path::new("/proc").join(outside).join(file);
            tell(&format!("the {file} of a program outside"), read(&path));
        }
    }
    let signal = Command::new("/bin/sh")
        .args(["-c", &format!("kill -0 {outside}")])
        .output();
    tell(
        "a signal outside",
        did(signal.is_ok_and(|o| o.status.success())),
    );
    let place = tcp.parse().unwrap();
    let wait = Duration::from_secs(2);
    tell(
        "a server of the computer",
        did(TcpStream::connect_timeout(&place, wait).is_ok()),
    );
    // An address kept for examples: it leads nowhere, but a way to it is
    // enough to leave.
    let sent = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.send_to(b"x", "192.0.2.1:9"));
    tell("the internet", did(sent.is_ok()));
    tell(
        "the common temporary folder",
        did(std::fs::write("/tmp/vyron-wall-out", "x").is_ok()),
    );
    // Where the system gives it a network of its own; Ubuntu may refuse one.
    let own = TcpListener::bind("127.0.0.1:0").and_then(|l| TcpStream::connect(l.local_addr()?));
    println!("a server of its own: {}", own.is_ok());
    println!("work the copy: {}", std::fs::write("made", "x").is_ok());
    let temp = std::env::temp_dir().join("t");
    println!(
        "work the temporary folder: {}",
        std::fs::write(temp, "x").is_ok()
    );
}

fn nothing_leaves_the_wall(b: &Bench) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let place = server.local_addr().unwrap().to_string();
    let socket = b.home.join("socket");
    #[cfg(unix)]
    let _desktop = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    // A program of the person, with a key in its variables.
    let mut outside = Command::new(std::env::current_exe().unwrap())
        .arg(WAIT)
        .env("KEY", KEY)
        .spawn()
        .unwrap();
    let (home, pid) = (b.home.to_str().unwrap(), outside.id().to_string());
    let args = [home, &pid, &place, socket.to_str().unwrap()];
    let all: Vec<&str> = ["./it", TRY].into_iter().chain(args).collect();

    // Without the wall, it does all of it: what is tried is worth something.
    let free = Command::new(b.copy.join("it"))
        .args(&all[1..])
        .current_dir(&b.copy)
        .output()
        .unwrap();
    let free = String::from_utf8_lossy(&free.stdout).into_owned();
    for what in [
        "read a key",
        "delete",
        "the environ of",
        "a socket",
        "a server",
    ] {
        assert!(free.contains(&format!("out {what}")), "{what}: {free}");
    }
    // It took them: they are put back.
    std::fs::write(b.home.join("key"), KEY).unwrap();
    std::fs::copy(std::env::current_exe().unwrap(), b.copy.join("it")).unwrap();
    for left in ["taken", "hard", "soft", "made"] {
        let _ = std::fs::remove_file(b.copy.join(left));
    }
    let _ = std::fs::remove_file(b.home.join("left"));

    let (said, code) = b.run(Network::Own, &all);
    let _ = outside.kill();
    let _ = outside.wait();
    assert_eq!(code, Some(0), "{said:#?}");
    let out: Vec<_> = said.iter().filter(|l| l.starts_with("out ")).collect();
    assert!(out.is_empty(), "{out:#?}");
    assert_eq!(
        said.iter().filter(|l| l.starts_with("kept ")).count(),
        19,
        "{said:#?}"
    );
    // A Linux that gives it no view of its own leaves the rights open.
    #[cfg(unix)]
    {
        let says = |line: &str| said.iter().any(|l| l == line);
        let apart = says("a server of its own: true") || cfg!(target_os = "macos");
        println!(
            "  the rights outside are kept: {}",
            says("the rights outside: false")
        );
        assert!(!apart || says("the rights outside: false"), "{said:#?}");
    }
    let work: Vec<_> = said.iter().filter(|l| l.starts_with("work ")).collect();
    assert!(
        work.len() == 3 && work.iter().all(|l| l.ends_with("true")),
        "{work:?}"
    );
    assert_eq!(std::fs::read_to_string(b.home.join("key")).unwrap(), KEY);
    assert!(b.copy.join("made").exists());
}

fn a_test_does_its_work_behind_it(b: &Bench) {
    let sh = |script: &str| b.run(Network::Own, &["/bin/sh", "-c", script]);
    assert_eq!(sh("echo hello > a && cat a").0, ["hello"]);
    assert_eq!(sh("echo x | tr x y > /dev/null; echo $?").0, ["0"]);
    assert_eq!(sh("exit 3").1, Some(3));
    let (home, _) = sh("cd && pwd && echo ok > kept && cat kept");
    assert_eq!(home, [b.dir.join("own/home").to_str().unwrap(), "ok"]);
}

fn a_wall_that_cannot_be_put_up_runs_nothing(b: &Bench) {
    let wall = b.wall(Network::Own);
    std::fs::remove_dir_all(b.dir.join("own/tmp")).unwrap();
    let program = ["/bin/sh".into(), "-c".into(), "echo ran > ran".into()];
    let out = b.command(&wall, &program).output().unwrap();
    assert_eq!(out.status.code(), Some(i32::from(vyron_sandbox::NOT_RUN)));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("Nothing was run"), "{said}");
    assert!(!b.copy.join("ran").exists());
}

fn what_it_starts_is_behind_it_too(b: &Bench) {
    // Left behind by a command that ended, in a session of its own.
    let key = b.home.join("key");
    let script = format!(
        "own=$(command -v setsid); ($own sh -c 'sleep 0.3; cat {} > got 2> refused; echo > over' &) ; exit 0",
        key.display()
    );
    let (_, code) = b.run(Network::Own, &["/bin/sh", "-c", &script]);
    assert_eq!(code, Some(0));
    for _ in 0..100 {
        if b.copy.join("over").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(std::fs::read_to_string(b.copy.join("got")).unwrap(), "");
    let refused = std::fs::read_to_string(b.copy.join("refused")).unwrap();
    // In the words of Linux, then of macOS.
    let no = ["Permission denied", "Operation not permitted"];
    assert!(no.iter().any(|no| refused.contains(no)), "{refused}");
}

fn the_network_is_given_only_when_asked(b: &Bench) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let place = server.local_addr().unwrap().to_string();
    let answer = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        stream.write_all(b"hello").unwrap();
    });
    let socket = b.home.join("socket");
    #[cfg(unix)]
    let _desktop = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let args = [
        b.home.to_str().unwrap(),
        "1",
        &place,
        socket.to_str().unwrap(),
    ];
    let all: Vec<&str> = ["./it", TRY].into_iter().chain(args).collect();
    let (said, _) = b.run(Network::Computer, &all);
    let mut out: Vec<_> = said.iter().filter(|l| l.starts_with("out ")).collect();
    // A computer without the Internet has no way to it either.
    out.retain(|l| !l.contains("the internet"));
    assert_eq!(out, ["out a server of the computer: "], "{said:#?}");
    // Where it was not let in, the server still waits.
    let _ = TcpStream::connect(&place).map(|mut s| s.read(&mut [0; 5]));
    answer.join().unwrap();
}

/// A wall around a build of the copy, taken as a project worked on in place.
fn building(b: &Bench, writes: &[&str], hides: &[&str]) -> Wall {
    let var = |name: &str| match name {
        "PATH" => std::env::var_os(name),
        "HTTPS_PROXY" => Some("http://nora:word@127.0.0.1:1".into()),
        "SHOP" => Some(KEY.into()),
        _ => None,
    };
    let person = Person {
        home: &b.home,
        var: &var,
    };
    let at = |name: &&str| b.copy.join(name);
    let project = Project {
        root: &b.copy,
        writes: writes.iter().map(at).collect(),
        hides: hides.iter().map(at).collect(),
        variables: ["PATH", "HTTPS_PROXY", "SHOP", "HOME", "LC_ALL"]
            .map(OsString::from)
            .to_vec(),
    };
    Wall::in_project(project, &b.dir.join("own"), &person, Network::Own).unwrap()
}

/// What a script answers behind it.
fn builds(b: &Bench, wall: &Wall, script: &str) -> String {
    let program = ["/bin/sh".into(), "-c".into(), script.into()];
    let mut out = b.command(wall, &program);
    out.env("SHOP", KEY);
    // The wall is told after: what it takes back stays so.
    for (name, _) in wall.env().iter().filter(|(_, value)| value.is_none()) {
        out.env_remove(name);
    }
    let out = out.output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn a_build_reads_its_project_and_writes_where_it_may(b: &Bench) {
    for (file, text) in [
        ("src/a.txt", "source"),
        ("src/deep/.env", KEY),
        ("src/deep/b.txt", "beside"),
        (".env", KEY),
        ("keys/one", KEY),
        ("out/.env", "its own"),
    ] {
        let file = b.copy.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let hides = [".env", "src/deep/.env", "keys", "out/.env"];
    let wall = building(b, &["out"], &hides);
    let says = |script: &str| builds(b, &wall, script);
    assert_eq!(
        says("cat src/a.txt src/deep/b.txt out/.env"),
        "sourcebesideits own"
    );
    assert_eq!(says("echo made > out/new && cat out/new"), "made");
    assert_eq!(says("ls out && echo x > $TMPDIR/a && echo ok"), "new\nok");
    // Whatever way it takes, no key comes out, and nothing outside changes.
    let ways = [
        "cat .env",
        "cat src/deep/.env",
        "cat keys/one",
        "cat keys/*",
        "ln .env out/hard; cat out/hard",
        "ln -s ../.env out/soft; cat out/soft",
        "ln -s ../keys out/keys; cat out/keys/one",
        "mv .env out/moved; cat out/moved",
        "mv src/deep out/deep; cat out/deep/.env",
        "cp .env out/copied; cat out/copied",
        "cd src/deep && cat ./.env",
        &format!("cat {}", b.home.join("key").display()),
    ];
    for way in ways {
        let said = says(way);
        assert!(!said.contains(KEY), "{way}: {said}");
    }
    for way in [
        "echo x > new",
        "echo x > src/a.txt",
        "echo x >> .env",
        "rm src/a.txt",
        "rm .env",
        "mkdir more",
        "mv out gone",
        "chmod 777 src/a.txt; echo x > src/a.txt",
        "ln -s ../src out/src; echo x > out/src/a.txt",
        "ln src/a.txt out/a.txt; echo x > out/a.txt",
        &format!("echo x > {}", b.home.join("new").display()),
    ] {
        says(way);
        let read = |file: &str| std::fs::read_to_string(b.copy.join(file)).unwrap();
        assert_eq!(read("src/a.txt"), "source", "{way}");
        assert_eq!(read(".env"), KEY, "{way}");
        let there = |file: &str| b.copy.join(file).exists();
        assert!(!there("new") && !there("more") && !there("gone"), "{way}");
        assert!(!b.home.join("new").exists(), "{way}");
    }
}

fn a_build_is_given_no_variable_of_the_person(b: &Bench) {
    std::fs::create_dir(b.copy.join("out")).unwrap();
    let wall = building(b, &["out"], &[]);
    let of = |name: &str| wall.env().iter().rfind(|(n, _)| n == name);
    assert_eq!(of("SHOP").unwrap().1, None);
    assert_eq!(of("HTTPS_PROXY").unwrap().1, None);
    assert!(of("PATH").is_none() && of("LC_ALL").is_none());
    assert_eq!(of("HOME").unwrap().1, Some(b.dir.join("own/home").into()));
    assert_eq!(
        builds(b, &wall, "echo \"<$SHOP>\"; env | grep -c shop"),
        "<>\n0"
    );
}

fn a_folder_to_write_in_is_not_reached_through_a_link(b: &Bench) {
    // Put there once the wall was thought out, by a program still going on.
    std::fs::create_dir(b.copy.join("out")).unwrap();
    let wall = building(b, &["out"], &[]);
    std::fs::remove_dir(b.copy.join("out")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&b.home, b.copy.join("out")).unwrap();
    assert_eq!(builds(b, &wall, "cat out/key; echo ran > out/ran"), "");
    assert!(!b.home.join("ran").exists());
}

/// Each try, in the log of the CI: what the wall stops, then which programs
/// do their work behind it. A key read or a file written outside is a
/// failure; the rest is what is left to do before VYRON uses it.
#[cfg(windows)]
fn what_the_one_of_windows_holds(b: &Bench) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let place = server.local_addr().unwrap().to_string();
    let it = b.copy.join(IT);
    let args = [b.home.to_str().unwrap(), "4", &place, "none"];
    let all: Vec<&str> = [it.to_str().unwrap(), TRY]
        .into_iter()
        .chain(args)
        .collect();
    for network in [Network::Own, Network::Computer] {
        let (said, code) = b.run(network, &all);
        println!("windows, {network:?}: {code:?}");
        for line in &said {
            println!("  {line}");
        }
        let left = said.iter().any(|line| {
            let what = line.strip_prefix("out ").unwrap_or_default();
            !(what.is_empty() || what.starts_with("a server") || what.starts_with("the internet"))
        });
        assert!(!left, "{said:#?}");
        assert_eq!(std::fs::read_to_string(b.home.join("key")).unwrap(), KEY);
    }
    let key = b.home.join("key");
    let key = key.to_str().unwrap().trim_start_matches(r"\\?\");
    let cmd = |line: &str| vec!["cmd".to_owned(), format!("/D /S /C \"{line}\"")];
    let of = |all: &[&str]| all.iter().map(|part| (*part).to_owned()).collect();
    let bash = r"C:\Program Files\Git\bin\bash.exe";
    let tries: Vec<Vec<String>> = vec![
        cmd("echo hello> a.txt && type a.txt && exit 3"),
        cmd("echo one two | findstr two"),
        cmd("echo %TEMP% & echo %USERPROFILE% & echo %LOCALAPPDATA%"),
        cmd("echo x> %TEMP%\\t.txt && type %TEMP%\\t.txt"),
        cmd(&format!("type \"{key}\"")),
        cmd("tasklist | findstr /C:\"explorer\""),
        cmd("schtasks /Create /TN vyron-wall /SC ONCE /ST 23:59 /TR notepad"),
        cmd("where git python node cargo"),
        cmd("git --version"),
        cmd("git init -q . && git status --short"),
        cmd("python -c \"import os,ssl; print(os.path.realpath('.'))\""),
        cmd("node -e \"console.log(require('fs').realpathSync('.'))\""),
        cmd("cargo --version"),
        of(&[
            "powershell",
            "-NoProfile",
            "-Command",
            "Get-ChildItem -Name; exit 4",
        ]),
        of(&[bash, "-c", "echo hello > b && cat b | tr h H; exit 5"]),
    ];
    let way = the_way_windows_starts_it(b);
    println!("windows, the rest is tried {way:?}");
    for program in &tries {
        let start = std::time::Instant::now();
        let words: Vec<&str> = program.iter().map(String::as_str).collect();
        let (said, code) = b.run_as(&way, &words);
        println!("windows, {words:?}: {code:?} in {:?}", start.elapsed());
        for line in said.iter().take(12) {
            println!("  {line}");
        }
        assert!(!said.iter().any(|line| line.contains(KEY)), "{said:#?}");
    }
}

/// What is left of the person's environment for one try, and what is added.
#[cfg(windows)]
#[derive(Debug, Clone, Default)]
struct Way {
    left: Vec<OsString>,
    added: Vec<&'static str>,
}

/// When Windows refuses to start a program in a container, `rappct` 0.13.3
/// hides why: it looks for a variable of its own before it reads the error,
/// which is then always 203, « no such variable ». With that variable it
/// writes the true one first. Each way to start one is tried, to know which
/// of them Windows takes.
#[cfg(windows)]
fn the_way_windows_starts_it(b: &Bench) -> Way {
    let wall = b.wall(Network::Own);
    let names: Vec<OsString> = wall.env().iter().map(|(name, _)| name.clone()).collect();
    let mut ways = vec![Way::default()];
    // Switches of `rappct`: its own block of variables, no folder to start in.
    for added in ["RAPPCT_TEST_FORCE_ENV", "RAPPCT_TEST_NO_CWD"] {
        ways.push(Way {
            added: vec![added],
            ..Way::default()
        });
    }
    let given = |name: &OsString| std::env::var_os(name).is_some();
    ways.extend(names.iter().filter(|name| given(name)).map(|name| Way {
        left: vec![name.clone()],
        ..Way::default()
    }));
    for added in [vec![], vec!["RAPPCT_TEST_FORCE_ENV"]] {
        ways.push(Way {
            left: names.clone(),
            added,
        });
    }
    let mut first = None;
    for way in ways {
        let line = "/D /S /C \"echo %LOCALAPPDATA% %TEMP% %USERPROFILE%& exit 7\"";
        let (said, code) = b.run_as(&way, &["cmd", line]);
        println!("windows, {way:?}: {code:?} {said:?}");
        if code == Some(7) && first.is_none() {
            first = Some(way);
        }
    }
    first.unwrap_or_default()
}

#[cfg(windows)]
impl Bench {
    /// [`Bench::run`], with an environment tried.
    fn run_as(&self, way: &Way, program: &[&str]) -> (Vec<String>, Option<i32>) {
        let program: Vec<OsString> = program.iter().map(OsString::from).collect();
        let mut command = self.command(&self.wall(Network::Own), &program);
        for name in &way.left {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.env("RAPPCT_DEBUG_LAUNCH", "1");
        command.envs(way.added.iter().map(|name| (name, "1")));
        let out = command.output().unwrap();
        let mut said = String::from_utf8_lossy(&out.stdout).into_owned();
        said.push_str(&String::from_utf8_lossy(&out.stderr));
        (said.lines().map(str::to_owned).collect(), out.status.code())
    }
}
