//! What `ssh` asks, answered by this very program, against the real `sshd`
//! of this computer (see `scripts/ssh-server.sh`).
//!
//! `ssh` starts it again for each question, so that it runs without the test
//! harness: it answers before anything else.

macro_rules! tests {
    ($($name:ident),* $(,)?) => { [$((stringify!($name), $name as fn(&Path))),*] };
}

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use vyron_ssh::ask::{self, Asks, Door, Secret};
use vyron_ssh::{Address, Link, Ssh, Why, Wire};

type Test = fn(&Path);
/// How it went, and what was asked.
type Tried = (Result<(Wire, Link), Why>, Vec<(Asks, String)>);

fn main() -> ExitCode {
    if let Some(code) = ask::instead(std::env::args_os().skip(1)) {
        return code;
    }
    let server = std::env::var("VYRON_TEST_SSH").unwrap_or_default();
    if server.trim().is_empty() {
        assert!(
            std::env::var("VYRON_TEST_SERVERS").as_deref() != Ok("required"),
            "VYRON_TEST_SSH is not set, and the servers are required"
        );
        eprintln!("VYRON_TEST_SSH is not set: skipped");
        return ExitCode::SUCCESS;
    }
    let server = PathBuf::from(server);
    let tests: &[(&str, Test)] = &tests![
        an_unknown_host_is_never_trusted_alone,
        a_changed_host_key_connects_nothing,
        the_phrase_of_a_key_opens_it,
        a_connection_given_up_asks_nothing_more,
    ];
    for (name, test) in tests {
        test(&server);
        println!("test {name} ... ok");
    }
    ExitCode::SUCCESS
}

/// Connects to `name`, answering each question by `answer`, and gives what
/// was asked.
fn connect(
    server: &Path,
    name: &str,
    mut answer: impl FnMut(usize, Asks) -> Option<Secret>,
) -> Tried {
    let door = Door::open(|| {}).unwrap();
    let ssh = Ssh::found().unwrap().with_settings(server.join("config"));
    let ssh = ssh.asking(&door, std::env::current_exe().unwrap());
    let address = Address::read(name).unwrap();
    let going = std::thread::spawn(move || ssh.files(&address, &AtomicBool::new(false)));
    let mut asked = Vec::new();
    let start = Instant::now();
    while !going.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(60), "{asked:?}");
        let Some(question) = door.next() else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        asked.push((question.asks, question.text.clone()));
        match answer(asked.len(), question.asks) {
            Some(given) => question.give(given),
            None => question.refuse(),
        }
    }
    (going.join().unwrap(), asked)
}

fn an_unknown_host_is_never_trusted_alone(server: &Path) {
    let hosts = server.join("no_hosts");
    std::fs::write(&hosts, "").unwrap();
    // Nobody to ask: it does not connect.
    let ssh = Ssh::found().unwrap().with_settings(server.join("config"));
    let alone = ssh.files(&Address::read("unknown").unwrap(), &AtomicBool::new(false));
    assert_eq!(alone.err(), Some(Why::NotKnown));

    let (went, asked) = connect(server, "unknown", |_, _| None);
    assert_eq!(went.err(), Some(Why::NotKnown));
    assert_eq!(asked[0].0, Asks::Host);
    let key = std::process::Command::new("ssh-keygen")
        .arg("-lf")
        .arg(server.join("host.pub"))
        .output()
        .unwrap();
    let key = String::from_utf8(key.stdout).unwrap();
    let print = key.split_whitespace().nth(1).unwrap();
    assert!(asked[0].1.contains(print), "{asked:?}");
    assert_eq!(std::fs::read_to_string(&hosts).unwrap(), "");

    // Once the person says so, it is known, and not asked again.
    let yes = |_, asks| (asks == Asks::Host).then(|| Secret::new("yes".into()));
    let (went, asked) = connect(server, "unknown", yes);
    assert_eq!(went.err(), None);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (went, asked) = connect(server, "unknown", yes);
    assert_eq!(went.err(), None);
    assert!(asked.is_empty(), "{asked:?}");
    std::fs::write(&hosts, "").unwrap();
}

fn a_changed_host_key_connects_nothing(server: &Path) {
    let before = std::fs::read(server.join("wrong_hosts")).unwrap();
    let yes = |_, _| Some(Secret::new("yes".into()));
    let (went, asked) = connect(server, "wrong", yes);
    assert_eq!(went.err(), Some(Why::AnotherKey));
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(std::fs::read(server.join("wrong_hosts")).unwrap(), before);
}

fn the_phrase_of_a_key_opens_it(server: &Path) {
    let right = || Some(Secret::new("a phrase of the tests".into()));
    // Wrong the first time: it asks again.
    let answer = |n, _| match n {
        1 => Some(Secret::new("not this one".into())),
        _ => right(),
    };
    let (went, asked) = connect(server, "phrase", answer);
    assert_eq!(went.err(), None);
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().all(|(asks, _)| *asks == Asks::Secret));
    assert!(asked[0].1.contains("phrase_key"), "{asked:?}");

    let (went, _) = connect(server, "phrase", |_, _| None);
    assert_eq!(went.err(), Some(Why::Refused));
}

fn a_connection_given_up_asks_nothing_more(server: &Path) {
    let door = Door::open(|| {}).unwrap();
    let ssh = Ssh::found().unwrap().with_settings(server.join("config"));
    let ssh = ssh.asking(&door, std::env::current_exe().unwrap());
    let address = Address::read("phrase").unwrap();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let seen = stop.clone();
    let going = std::thread::spawn(move || ssh.files(&address, &seen));
    let start = Instant::now();
    let question = loop {
        assert!(start.elapsed() < Duration::from_secs(30), "no question");
        match door.next() {
            Some(question) => break question,
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(going.join().unwrap().err(), Some(Why::Stopped));
    // The program that asked left with it.
    while !question.is_over() {
        assert!(start.elapsed() < Duration::from_secs(40), "still there");
        std::thread::sleep(Duration::from_millis(5));
    }
}
