//! Large files kept apart (Git LFS), downloaded into the copy of a project.
//! The host and the storage it sends to are small servers of this computer:
//! nothing leaves it.

#[path = "lfs/files.rs"]
mod files;
#[path = "../../vyron-git/tests/online/host.rs"]
#[allow(dead_code)]
mod host;

use files::{Files, Reply, http};
use host::{Folder, Host, Server, can_serve, told};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use vyron_forge::lfs::{Now, download};
use vyron_git::online::{Access, Address, Copy, Fault, FileKind, Pointer, Progress, Secret};
use vyron_git::trust;

const TOKEN: &str = "vtok-9d1f7c";
/// `nora:` and the token, as the header has them.
const BASIC: &str = "bm9yYTp2dG9rLTlkMWY3Yw==";
/// In the address of the storage: whoever has it has the file.
const SIGNED: &str = "signature-5b2e";
/// In the header the host gives for the storage.
const GIVEN: &str = "given-71ac";
const RULE: (&str, &[u8]) = (".gitattributes", b"*.bin filter=lfs -text\n");
const BATCH: &str = "/info/lfs/objects/batch";

fn on(_: Progress) -> bool {
    true
}

fn go(_: Now) -> bool {
    true
}

/// Above 1 MB: Git must have no such object.
fn film() -> Vec<u8> {
    let mut n = 7_u32;
    let next = || {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 24) as u8
    };
    std::iter::repeat_with(next).take(1_500_000).collect()
}

fn sum(content: &[u8]) -> String {
    let sum = Sha256::digest(content);
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

fn pointer() -> Pointer {
    let film = film();
    Pointer::new(&sum(&film), film.len() as u64).unwrap()
}

/// All that was logged since the start, by every test: with what the HTTP
/// client says of itself.
fn log() -> &'static Arc<Mutex<Vec<u8>>> {
    static LOG: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    struct Writer(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    LOG.get_or_init(|| {
        let log = Arc::new(Mutex::default());
        let to = Arc::clone(&log);
        // `trace` is capped where VYRON starts its log.
        tracing_subscriber::fmt()
            .with_env_filter("trace,ureq=debug")
            .with_ansi(false)
            .with_writer(move || Writer(Arc::clone(&to)))
            .init();
        log
    })
}

/// Nothing that opens a door is in what was logged, nor in `text`.
fn quiet(text: &str) {
    let log = String::from_utf8_lossy(&log().lock().unwrap()).into_owned();
    for secret in [TOKEN, BASIC, SIGNED, GIVEN] {
        assert!(!text.contains(secret), "{text}");
        let line = log.lines().find(|line| line.contains(secret));
        assert_eq!(line, None);
    }
}

struct Bench {
    host: Host,
    server: Server,
    files: Files,
    place: Folder,
}

impl Bench {
    fn new(name: &str) -> Bench {
        Bench::with(name, &[])
    }

    /// With other files in the project.
    fn with(name: &str, more: &[(&str, &[u8])]) -> Bench {
        log();
        let text = pointer().text();
        let film = [RULE, ("film.bin", text.as_bytes())];
        let host = Host::new(name, &[&film[..], more].concat());
        Bench {
            server: Server::new(&host, "nora", TOKEN),
            host,
            files: Files::new(),
            place: Folder::new("place"),
        }
    }

    fn address(&self) -> Address {
        Address::parse(&self.server.url("app.git")).unwrap()
    }

    fn token(&self) -> Access {
        Access::token(&self.address(), Some("nora"), Secret::new(TOKEN).unwrap()).unwrap()
    }

    fn open(&self, access: &Access) -> Copy {
        let copy = Copy::open(&self.place.0, &self.address(), "main", access, &mut on).unwrap();
        trust::distrust(&copy.folder());
        copy
    }

    /// The host answers this to those who ask where a file is.
    fn batch(&self, answer: Vec<u8>) {
        self.server.also(move |head| {
            let line = head.lines().next().unwrap();
            let asked = line.starts_with("POST ") && line.contains(BATCH);
            asked.then(|| answer.clone())
        });
    }

    /// It sends to the storage, that gives `content`.
    fn sends(&self, content: Vec<u8>) {
        self.batch(there(&self.stored()));
        self.files.gives(http(200, "", &content));
    }

    /// The address of the film in the storage.
    fn stored(&self) -> String {
        self.files.url(&format!("film?{SIGNED}"))
    }

    /// The questions the host got about large files, with the header that
    /// says who asks.
    fn asked(&self) -> Vec<Option<String>> {
        let seen = self.server.seen().into_iter();
        let about = seen.filter(|seen| seen.line.contains(BATCH));
        about.map(|seen| seen.authorization).collect()
    }

    /// The download fails, and the small text is still there.
    fn fails(&self, copy: &mut Copy, access: &Access) -> Fault {
        let fault = download(copy, Path::new("film.bin"), access, &mut go).unwrap_err();
        self.untouched(copy, &fault);
        fault
    }

    fn untouched(&self, copy: &Copy, fault: &Fault) {
        let shown = format!("{fault} {fault:?}");
        quiet(&shown);
        assert!(!shown.contains(&self.files.address.to_string()), "{shown}");
        assert_eq!(content(copy), pointer().text().into_bytes());
        assert_eq!(files_of(&copy.dir().join("vyron-git/vyron-large")), 0);
        clean(self, copy);
    }

    /// The file is there, whole, and nothing seems changed.
    fn arrived(&self, copy: &Copy) {
        assert!(content(copy) == film());
        let kinds = copy.large_files().unwrap();
        assert_eq!(kinds.kind(Path::new("film.bin")), FileKind::Full);
        clean(self, copy);
        let args = ["cat-file", "--batch-all-objects"];
        let sizes = [&args[..], &["--batch-check=%(objectsize)"]].concat();
        let sizes = told(&self.host.home.0, &copy.folder(), &sizes);
        assert!(sizes.lines().all(|n| n.parse::<u64>().unwrap() < 1_000_000));
        quiet("");
    }
}

fn clean(bench: &Bench, copy: &Copy) {
    assert_eq!(copy.changed().unwrap(), []);
    let status = told(&bench.host.home.0, &copy.folder(), &["status", "--short"]);
    assert_eq!(status, "");
}

fn content(copy: &Copy) -> Vec<u8> {
    std::fs::read(copy.folder().join("film.bin")).unwrap()
}

/// How many files are under a folder.
fn files_of(folder: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    let paths = entries.map(|entry| entry.unwrap().path());
    paths
        .map(|p| if p.is_dir() { files_of(&p) } else { 1 })
        .sum()
}

/// What a host says of the film.
fn says(object: serde_json::Value) -> Vec<u8> {
    let film = pointer();
    let mut whole = json!({ "oid": film.oid(), "size": film.size() });
    let more = object.as_object().unwrap().clone();
    whole.as_object_mut().unwrap().extend(more);
    let answer = json!({ "transfer": "basic", "objects": [whole], "hash_algo": "sha256" });
    let kind = "Content-Type: application/vnd.git-lfs+json\r\n";
    http(200, kind, answer.to_string().as_bytes())
}

/// The film is at this address, with a header to give there.
fn there(href: &str) -> Vec<u8> {
    let header = json!({
        "X-Given": GIVEN,
        // It is not the one who asks that chooses these.
        "Host": "files.example.com",
        "Transfer-Encoding": "chunked",
    });
    let link = json!({ "href": href, "header": header, "expires_in": 3600 });
    says(json!({ "authenticated": true, "actions": { "download": link } }))
}

fn moved(status: u16, to: &str) -> Vec<u8> {
    http(status, &format!("Location: {to}\r\n"), b"")
}

fn has(request: &str, header: &str) -> bool {
    let start = format!("{header}:");
    let mut lines = request.lines();
    lines.any(|line| line.to_lowercase().starts_with(&start))
}

#[test]
fn a_large_file_is_downloaded_with_the_token() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-token");
    let (access, mut copy) = (bench.token(), bench.open(&bench.token()));
    bench.sends(film());
    let mut told = Vec::new();
    download(&mut copy, Path::new("film.bin"), &access, &mut |now| {
        told.push(now);
        true
    })
    .unwrap();
    bench.arrived(&copy);

    // The host got the token, the storage did not: only what the host gave
    // for it.
    assert_eq!(bench.asked(), [Some(format!("Basic {BASIC}"))]);
    let seen = bench.files.seen();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].starts_with(&format!("GET /film?{SIGNED} HTTP/1.1\r\n")));
    assert!(!has(&seen[0], "authorization") && has(&seen[0], "x-given"));
    assert!(!seen[0].contains(TOKEN) && !seen[0].contains(BASIC));
    assert!(!seen[0].contains("files.example.com") && !has(&seen[0], "transfer-encoding"));
    assert!(seen[0].to_lowercase().contains("accept-encoding: identity"));

    // First the question, then the bytes that came, to the last one.
    let size = pointer().size();
    let asking = told.iter().take_while(|now| **now == Now::Asking).count();
    assert!(asking > 0);
    let bytes = told[asking..].iter().map(|now| match now {
        Now::Receiving { received, size: of } if *of == size => *received,
        other => panic!("{other:?}"),
    });
    let bytes: Vec<u64> = bytes.collect();
    assert!(bytes.is_sorted() && bytes[0] == 0 && bytes.ends_with(&[size]));

    // What the client wrote of all this was kept: the check above is no
    // empty one.
    let log = String::from_utf8_lossy(&log().lock().unwrap()).into_owned();
    assert!(log.contains("/******"));
    // A second time, there is nothing to download.
    let again = download(&mut copy, Path::new("film.bin"), &access, &mut go);
    assert!(again.is_err());
    bench.arrived(&copy);
}

#[test]
fn a_public_project_is_asked_without_saying_who() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-public");
    bench.server.open_to_all();
    let mut copy = bench.open(&Access::Own);
    bench.sends(film());
    download(&mut copy, Path::new("film.bin"), &Access::Own, &mut go).unwrap();
    bench.arrived(&copy);
    assert_eq!(bench.asked(), [None]);
    assert!(!has(&bench.files.seen()[0], "authorization"));
}

#[test]
fn a_light_copy_gets_its_large_file_too() {
    if !can_serve() {
        return;
    }
    let bench = Bench::with("lfs-light", &[("app/1.txt", b"1\n"), ("lib/2.txt", b"2\n")]);
    let access = bench.token();
    let (address, folders) = (bench.address(), [PathBuf::from("app")]);
    let copy = Copy::open_light(&bench.place.0, &address, "main", &folders, &access, &mut on);
    let mut copy = copy.unwrap();
    trust::distrust(&copy.folder());
    bench.sends(film());
    download(&mut copy, Path::new("film.bin"), &access, &mut go).unwrap();
    bench.arrived(&copy);
}

/// Where a test runs again, in a process of its own: what it sets for Git is
/// not for the others.
const ALONE: &str = "VYRON_TEST_ALONE";

/// Runs the test `name` again with these variables. Its folder goes away
/// after it.
fn alone(name: &str, folder: &Folder, variables: &[(&str, String)]) {
    let file = |name: &str| std::fs::File::create(folder.0.join(name)).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(ALONE, &folder.0)
        .envs(variables.iter().map(|(name, value)| (name, value)))
        .stdout(file("out"))
        .stderr(file("err"))
        .spawn()
        .unwrap();
    let start = Instant::now();
    let done = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status.success();
        }
        if start.elapsed() > Duration::from_secs(180) {
            // A program that waits for ever must not keep all the tests.
            let _ = child.kill();
            let _ = child.wait();
            break false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let read = |name: &str| std::fs::read(folder.0.join(name)).unwrap();
    let said = String::from_utf8_lossy(&read("out")).into_owned();
    let err = String::from_utf8_lossy(&read("err")).into_owned();
    assert!(done && said.contains("1 passed"), "{said}\n{err}");
}

/// A program of the person, that Git runs with its own shell: what to write
/// for Git to run it.
fn program(folder: &Folder, name: &str, text: &str) -> String {
    let path = folder.0.join(name);
    std::fs::write(&path, text).unwrap();
    format!("sh '{}'", path.to_string_lossy().replace('\\', "/"))
}

#[test]
fn a_host_that_wants_to_know_gets_the_sign_in_of_ones_own_git() {
    if !can_serve() {
        return;
    }
    let Some(folder) = std::env::var_os(ALONE).map(PathBuf::from) else {
        let folder = Folder::new("own");
        // It says what Git tells it, and answers when it knows.
        let helper = format!(
            "cd \"${ALONE}\"\necho \"$1\" >> told\n[ \"$1\" = get ] || exit 0\ncat >> told\n\
             [ -e knows ] || exit 0\necho username=nora\necho password={TOKEN}\n"
        );
        let helper = program(&folder, "helper", &helper);
        let config = format!("[credential]\n\thelper = \"!{helper}\"\n");
        std::fs::write(folder.0.join("config"), config).unwrap();
        let config = folder.0.join("config").to_string_lossy().into_owned();
        let home = folder.0.to_string_lossy().into_owned();
        return alone(
            "a_host_that_wants_to_know_gets_the_sign_in_of_ones_own_git",
            &folder,
            &[
                ("GIT_CONFIG_GLOBAL", config.clone()),
                // Before 2.32, Git looks at home.
                ("HOME", home),
                ("GIT_CONFIG_NOSYSTEM", "1".into()),
                ("GIT_CONFIG_COUNT", "1".into()),
                ("GIT_CONFIG_KEY_0", "include.path".into()),
                ("GIT_CONFIG_VALUE_0", config),
            ],
        );
    };
    std::fs::copy(folder.join("config"), folder.join(".gitconfig")).unwrap();
    let bench = Bench::new("lfs-own");
    bench.server.open_to_all();
    let mut copy = bench.open(&Access::Own);
    let told = || std::fs::read_to_string(folder.join("told")).unwrap_or_default();
    assert_eq!(told(), "");
    let there = there(&bench.stored());
    bench.server.also(move |head| {
        let signed = head.contains(&format!("Basic {BASIC}"));
        let answer = if signed {
            there.clone()
        } else {
            http(401, "", b"")
        };
        head.lines().next()?.contains(BATCH).then_some(answer)
    });
    bench.files.gives(http(200, "", &film()));

    // Their Git does not know either.
    assert_eq!(bench.fails(&mut copy, &Access::Own), Fault::SignIn);
    assert_eq!(bench.asked(), [None]);
    // It only got a question, about this host.
    let host = bench.server.address;
    let question = told();
    assert!(question.starts_with(&format!("get\nprotocol=http\nhost={host}\n")));
    assert!(!question.contains("store") && !question.contains("erase"));

    std::fs::write(folder.join("knows"), "").unwrap();
    download(&mut copy, Path::new("film.bin"), &Access::Own, &mut go).unwrap();
    bench.arrived(&copy);
    let basic = format!("Basic {BASIC}");
    assert_eq!(bench.asked(), [None, None, Some(basic)]);
    let seen = bench.files.seen();
    assert!(!seen[0].contains(BASIC) && !has(&seen[0], "authorization"));
    // Nor is Git told to keep it, or to forget it.
    assert!(!told().contains("store") && !told().contains("erase"));

    // A sign-in that the host refuses is not tried twice.
    let mut other = bench.place.0.join("other");
    std::fs::create_dir_all(&other).unwrap();
    other = other.canonicalize().unwrap_or(other);
    let opened = Copy::open(&other, &bench.address(), "main", &Access::Own, &mut on);
    let mut copy = opened.unwrap();
    trust::distrust(&copy.folder());
    bench.batch(http(401, "", b""));
    assert_eq!(bench.fails(&mut copy, &Access::Own), Fault::SignIn);
    assert_eq!(bench.asked().len(), 5);
}

#[test]
fn a_project_by_ssh_asks_its_host_by_ssh() {
    let Some(folder) = std::env::var_os(ALONE).map(PathBuf::from) else {
        let folder = Folder::new("ssh");
        // The host of the project: it is only asked where the large files are.
        let line = "x".repeat(1000);
        let ssh = format!(
            "cd \"${ALONE}\"\necho \"$*\" >> told\n[ -e says ] && cat says && exit 0\n\
             while [ -e endless ]; do echo '{line}'; done\n\
             cat fails >&2\nexit 127\n"
        );
        let ssh = program(&folder, "ssh.sh", &ssh);
        return alone(
            "a_project_by_ssh_asks_its_host_by_ssh",
            &folder,
            &[("GIT_SSH_COMMAND", ssh)],
        );
    };
    let bench = Bench::new("lfs-ssh");
    // The web of that host is on this computer, where nobody has HTTPS. The
    // files of the copy came another way: SSH only has to answer about the
    // large ones here.
    let address = "ssh://git@127.0.0.1:2222/nora/app.git";
    let open = |place: &str| {
        let place = bench.place.0.join(place);
        std::fs::create_dir_all(&place).unwrap();
        let from = Address::for_tests(&bench.host.bare());
        let copy = Copy::open(&place, &from, "main", &Access::Own, &mut on).unwrap();
        trust::distrust(&copy.folder());
        let dir = copy.dir().to_path_buf();
        drop(copy);
        let about = dir.join("online.toml");
        let text = std::fs::read_to_string(&about).unwrap();
        let lines = text.lines().map(|line| match line.split_once(" = ") {
            Some(("url", _)) => format!("url = \"{address}\"\n"),
            Some(("local", _)) => "local = false\n".to_owned(),
            _ => format!("{line}\n"),
        });
        std::fs::write(&about, lines.collect::<String>()).unwrap();
        let copy = Copy::resume(&dir).unwrap();
        assert_eq!(copy.address().url(), address);
        copy
    };
    let mut copy = open("one");
    let says = |text: &str| std::fs::write(folder.join("says"), text).unwrap();
    let lfs = bench.files.url(&format!("lfs-{SIGNED}/"));
    let header = json!({ "Authorization": format!("RemoteAuth {GIVEN}") });
    let answer = json!({ "href": lfs, "header": header, "expires_in": 60 });
    says(&answer.to_string());
    let stored = there(&bench.stored());
    bench.files.set(move |request| {
        let answer = match request.starts_with("POST ") {
            true => stored.clone(),
            false => http(200, "", &film()),
        };
        Reply::Whole(answer)
    });
    download(&mut copy, Path::new("film.bin"), &Access::Own, &mut go).unwrap();
    bench.arrived(&copy);
    let told = std::fs::read_to_string(folder.join("told")).unwrap();
    let command = "git@127.0.0.1 git-lfs-authenticate /nora/app.git download\n";
    assert!(told.contains("BatchMode=yes") && told.contains("-p 2222"));
    assert!(told.ends_with(command), "{told}");

    // The question itself, as Git LFS writes it.
    let seen = bench.files.seen();
    assert_eq!(seen.len(), 2);
    let start = format!("POST /lfs-{SIGNED}/objects/batch HTTP/1.1\r\n");
    assert!(seen[0].starts_with(&start));
    assert!(seen[0].contains(&format!("RemoteAuth {GIVEN}")));
    let lower = seen[0].to_lowercase();
    for name in ["accept", "content-type"] {
        let line = format!("\r\n{name}: application/vnd.git-lfs+json\r\n");
        assert!(lower.contains(&line), "{lower}");
    }
    let (_, body) = seen[0].split_once("\r\n\r\n").unwrap();
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    let film = pointer();
    let wanted = json!({
        "operation": "download",
        "transfers": ["basic"],
        "hash_algo": "sha256",
        "objects": [{ "oid": film.oid(), "size": film.size() }],
    });
    assert_eq!(body, wanted);
    // What SSH gave is for the host, not for the storage.
    assert!(!has(&seen[1], "authorization") && has(&seen[1], "x-given"));

    let mut copy = open("two");
    let host = "127.0.0.1:2222".to_owned();
    // What it says goes elsewhere, in clear, or is nothing.
    says(&json!({ "href": "http://files.example.com/lfs" }).to_string());
    let fault = bench.fails(&mut copy, &Access::Own);
    assert_eq!(fault, Fault::NotSecure(host.clone()));
    says(&format!("welcome {GIVEN}"));
    let fault = bench.fails(&mut copy, &Access::Own);
    assert_eq!(fault, Fault::Unreadable(host.clone()));
    // It never ends: it is stopped, and is not kept in memory.
    std::fs::remove_file(folder.join("says")).unwrap();
    std::fs::write(folder.join("endless"), "").unwrap();
    let fault = bench.fails(&mut copy, &Access::Own);
    std::fs::remove_file(folder.join("endless")).unwrap();
    assert_eq!(fault, Fault::Unreadable(host));
    // A host that has no such command: the web is asked, and here there is
    // none.
    for words in [
        "sh: 1: git-lfs-authenticate: not found",
        "only Git may be used here",
    ] {
        std::fs::write(folder.join("fails"), words).unwrap();
        let fault = bench.fails(&mut copy, &Access::Own);
        let asked = matches!(fault, Fault::Network(_) | Fault::Certificate(_));
        assert!(asked, "{fault:?}");
    }
    // A key that is refused is told.
    std::fs::write(
        folder.join("fails"),
        "git@127.0.0.1: Permission denied (publickey).\n",
    )
    .unwrap();
    assert_eq!(bench.fails(&mut copy, &Access::Own), Fault::SshKey);
    assert_eq!(bench.files.seen().len(), 2);
}

#[test]
fn a_redirect_leaves_the_headers_behind() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-redirect");
    let access = bench.token();
    let mut copy = bench.open(&access);
    bench.sends(film());
    let other = Files::new();
    other.gives(http(200, "", &film()));
    let to = other.url(&format!("elsewhere?{SIGNED}"));
    bench.files.set(move |request| {
        Reply::Whole(match request.starts_with("GET /film") {
            // First on the same server, with a path alone.
            true => moved(307, "/again"),
            false => moved(302, &to),
        })
    });
    download(&mut copy, Path::new("film.bin"), &access, &mut go).unwrap();
    bench.arrived(&copy);
    let seen = bench.files.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].starts_with("GET /again ") && has(&seen[1], "x-given"));
    let seen = other.seen();
    assert_eq!(seen.len(), 1);
    assert!(!has(&seen[0], "x-given") && !has(&seen[0], "authorization"));
    assert!(!seen[0].contains(GIVEN) && !seen[0].contains(BASIC));
}

#[test]
fn a_redirect_goes_neither_in_clear_nor_for_ever() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-clear");
    let access = bench.token();
    let mut copy = bench.open(&access);
    bench.sends(film());
    let host = bench.server.address.to_string();
    let clear = format!("http://files.example.com/film?{SIGNED}");
    bench.files.gives(moved(302, &clear));
    let fault = bench.fails(&mut copy, &access);
    assert_eq!(fault, Fault::NotSecure(host.clone()));
    // The host itself may not say it either.
    bench.batch(there(&clear));
    let fault = bench.fails(&mut copy, &access);
    assert_eq!(fault, Fault::NotSecure(host.clone()));
    assert_eq!(bench.files.seen().len(), 1);

    bench.batch(there(&bench.stored()));
    bench.files.gives(moved(302, &bench.stored()));
    let fault = bench.fails(&mut copy, &access);
    assert_eq!(fault, Fault::Unreadable(host.clone()));
    // Once, and five times again.
    assert_eq!(bench.files.seen().len(), 1 + 6);
    bench.files.gives(http(302, "", b""));
    let fault = bench.fails(&mut copy, &access);
    assert_eq!(fault, Fault::Unreadable(host));

    // The question goes with the token: it follows nobody.
    bench.batch(moved(307, &bench.files.url("lfs")));
    let before = bench.files.seen().len();
    assert_eq!(bench.fails(&mut copy, &access), Fault::Elsewhere);
    assert_eq!(bench.files.seen().len(), before);
}

#[test]
fn a_host_that_keeps_the_files_itself_can_want_to_know_too() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-itself");
    let access = bench.token();
    let mut copy = bench.open(&access);
    let object = bench.server.url("app.git/info/lfs/objects/film");
    let link = json!({ "href": object });
    let batch = says(json!({ "actions": { "download": link } }));
    let to = bench.stored();
    bench.server.also(move |head| {
        let line = head.lines().next()?;
        if line.contains(BATCH) {
            return Some(batch.clone());
        }
        let signed = head.contains(BASIC);
        let object = line.contains("/lfs/objects/film");
        object.then(|| match signed {
            true => moved(302, &to),
            false => http(401, "", b""),
        })
    });
    bench.files.gives(http(200, "", &film()));
    download(&mut copy, Path::new("film.bin"), &access, &mut go).unwrap();
    bench.arrived(&copy);
    let seen = bench.server.seen().into_iter();
    let objects = seen.filter(|seen| seen.line.contains("/objects/film"));
    let given: Vec<_> = objects.map(|seen| seen.authorization).collect();
    assert_eq!(given, [None, Some(format!("Basic {BASIC}"))]);
    assert!(!has(&bench.files.seen()[0], "authorization"));
}

#[test]
fn a_storage_that_wants_to_know_does_not_get_the_token() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-wants");
    let access = bench.token();
    let mut copy = bench.open(&access);
    bench.sends(film());
    let wants = "WWW-Authenticate: Basic realm=\"nora\"\r\n";
    bench.files.gives(http(401, wants, b""));
    assert_eq!(bench.fails(&mut copy, &access), Fault::SignIn);
    let seen = bench.files.seen();
    assert_eq!(seen.len(), 1);
    assert!(!has(&seen[0], "authorization"));
}

#[test]
fn the_project_does_not_choose_who_gets_the_token() {
    if !can_serve() {
        return;
    }
    let other = Files::new();
    let config = format!("[lfs]\n\turl = http://nora@{}/lfs\n", other.address);
    let bench = Bench::with("lfs-config", &[(".lfsconfig", config.as_bytes())]);
    let access = bench.token();
    let mut copy = bench.open(&access);
    bench.sends(film());
    let named = Fault::OtherServer(format!("http://{}", other.address));
    assert_eq!(bench.fails(&mut copy, &access), named);
    assert_eq!(bench.asked(), []);
    assert_eq!(other.seen(), [""; 0]);

    // The one of the project counts when it is not on the disk either.
    let place = copy.folder().join(".lfsconfig");
    std::fs::remove_file(&place).unwrap();
    let fault = download(&mut copy, Path::new("film.bin"), &access, &mut go);
    assert_eq!(fault, Err(named));
    // Nor one that cannot be read.
    std::fs::write(&place, "[lfs\n").unwrap();
    let fault = download(&mut copy, Path::new("film.bin"), &access, &mut go);
    assert_eq!(fault, Err(Fault::OtherServer(".lfsconfig".into())));
    // Another place on the same host is fine; other settings are not read.
    let own = bench.server.url("large/files");
    let text = format!("[remote \"origin\"]\n\tlfsurl = {own}/\n[http]\n\tproxy = x\n");
    std::fs::write(&place, text).unwrap();
    let there = there(&bench.stored());
    bench.server.also(move |head| {
        let line = head.lines().next()?;
        line.starts_with("POST /large/files/objects/batch ")
            .then(|| there.clone())
    });
    download(&mut copy, Path::new("film.bin"), &access, &mut go).unwrap();
    assert!(content(&copy) == film());
}

#[test]
fn a_content_that_is_not_the_one_asked_for_is_thrown_away() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-wrong");
    let access = bench.token();
    let mut copy = bench.open(&access);
    let film = film();
    let mut other = film.clone();
    other[1_000_000] ^= 1;
    let longer = [&film[..], b"x"].concat();
    for wrong in [&film[..film.len() - 1], &longer, &other, b""] {
        bench.sends(wrong.to_vec());
        assert_eq!(bench.fails(&mut copy, &access), Fault::Wrong);
    }
    // Cut on its way.
    let mut cut = http(200, "", &film);
    cut.truncate(700_000);
    bench.files.gives(cut);
    let fault = bench.fails(&mut copy, &access);
    assert!(matches!(fault, Fault::Network(_)), "{fault:?}");
    // It can be asked again.
    bench.sends(film);
    download(&mut copy, Path::new("film.bin"), &access, &mut go).unwrap();
    bench.arrived(&copy);
}

#[test]
fn it_stops_at_once_even_when_the_server_says_nothing() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-stop");
    let access = bench.token();
    let mut copy = bench.open(&access);
    bench.sends(film());
    let half = http(200, "", &film())[..700_000].to_vec();
    // Nothing at all, then half of it.
    for first in [Vec::new(), half] {
        let sends = !first.is_empty();
        bench.files.set(move |_| Reply::Stalls(first.clone()));
        let before = bench.files.seen().len();
        let (start, mut reached, mut stopped) = (Instant::now(), None, None);
        let mut calls = 0;
        let answer = download(&mut copy, Path::new("film.bin"), &access, &mut |now| {
            assert!(start.elapsed() < Duration::from_secs(60));
            let far = matches!(now, Now::Receiving { received, .. } if received > 600_000);
            if bench.files.seen().len() == before || (sends && !far) {
                return true;
            }
            // Still asked while nothing comes.
            calls += 1;
            let reached = reached.get_or_insert_with(Instant::now);
            if reached.elapsed() < Duration::from_millis(400) {
                return true;
            }
            stopped = Some(Instant::now());
            false
        });
        let late = stopped.unwrap().elapsed();
        assert!(late < Duration::from_secs(2), "{late:?}");
        assert!(calls > 2, "{calls}");
        assert_eq!(answer, Err(Fault::Cancelled));
        bench.untouched(&copy, &Fault::Cancelled);
    }
    // Refused from the start, nobody is asked.
    let before = bench.asked().len();
    let answer = download(&mut copy, Path::new("film.bin"), &access, &mut |_| false);
    assert_eq!(answer, Err(Fault::Cancelled));
    assert_eq!(bench.asked().len(), before);
    bench.untouched(&copy, &Fault::Cancelled);
}

#[test]
fn what_is_written_there_meanwhile_stays() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-meanwhile");
    let access = bench.token();
    let mut copy = bench.open(&access);
    bench.sends(film());
    let place = copy.folder().join("film.bin");
    let answer = download(&mut copy, Path::new("film.bin"), &access, &mut |now| {
        if matches!(now, Now::Receiving { .. }) {
            std::fs::write(&place, "mine").unwrap();
        }
        true
    });
    assert_eq!(answer, Err(Fault::ChangedMeanwhile("film.bin".into())));
    assert_eq!(content(&copy), b"mine");
    assert_eq!(files_of(&copy.dir().join("vyron-git/vyron-large")), 0);
}

#[test]
fn each_refusal_is_told_apart() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-refusals");
    let access = bench.token();
    let mut copy = bench.open(&access);
    let host = bench.server.address.to_string();
    let answers = [
        (401, Fault::SignIn),
        (403, Fault::Forbidden),
        (404, Fault::LargeGone),
        (410, Fault::LargeGone),
        (422, Fault::Status(host.clone(), 422)),
        (429, Fault::Busy),
        (500, Fault::Status(host.clone(), 500)),
        (503, Fault::Busy),
        (507, Fault::Quota),
        (509, Fault::Quota),
    ];
    // What a server writes is never shown: it can have a signed address.
    let words = json!({ "message": format!("no {SIGNED} for {GIVEN}") }).to_string();
    for (status, fault) in &answers {
        // The whole answer.
        bench.batch(http(*status, "", words.as_bytes()));
        assert_eq!(bench.fails(&mut copy, &access), *fault, "{status}");
        // This file alone.
        let error = json!({ "code": status, "message": SIGNED });
        bench.batch(says(json!({ "error": error })));
        assert_eq!(bench.fails(&mut copy, &access), *fault, "{status}");
        // The storage.
        bench.batch(there(&bench.stored()));
        bench.files.gives(http(*status, "", words.as_bytes()));
        assert_eq!(bench.fails(&mut copy, &access), *fault, "{status}");
    }
    // GitHub says so that everything was used.
    let words = br#"{"message":"This repository is over its data quota."}"#;
    bench.batch(http(403, "", words));
    assert_eq!(bench.fails(&mut copy, &access), Fault::Quota);
}

#[test]
fn an_answer_that_is_not_about_this_file_is_refused() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-answers");
    let access = bench.token();
    let mut copy = bench.open(&access);
    bench.files.gives(http(200, "", &film()));
    let link = json!({ "download": { "href": bench.stored() } });
    let film = pointer();
    let object = json!({ "oid": film.oid(), "size": film.size(), "actions": link });
    let with = |name: &str, value: serde_json::Value| {
        let mut object = object.clone();
        object[name] = value;
        json!({ "objects": [object] })
    };
    for wrong in [
        json!({ "transfer": "multipart", "objects": [object] }),
        json!({ "hash_algo": "sha512", "objects": [object] }),
        json!({ "objects": [object, object] }),
        json!({ "objects": [] }),
        json!({}),
        with("oid", sum(b"other").into()),
        with("size", 1.into()),
        with("actions", json!({})),
        with("actions", json!({ "upload": { "href": bench.stored() } })),
        with("actions", json!({ "download": { "href": "film" } })),
        with("actions", json!({ "download": { "href": "ssh:x" } })),
    ] {
        let kind = "Content-Type: application/vnd.git-lfs+json\r\n";
        bench.batch(http(200, kind, wrong.to_string().as_bytes()));
        let fault = bench.fails(&mut copy, &access);
        let host = bench.server.address.to_string();
        assert_eq!(fault, Fault::Unreadable(host), "{wrong}");
    }
    assert_eq!(bench.files.seen(), [""; 0]);
    // The page of a network where one signs in.
    bench.batch(http(200, "", b"\n<!doctype html><title>Welcome</title>"));
    assert_eq!(bench.fails(&mut copy, &access), Fault::Page);
}

#[test]
fn a_sign_in_shows_nothing() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("lfs-hidden");
    let access = bench.token();
    let copy = bench.open(&access);
    let sign_in = copy.sign_in(&access, &mut on).unwrap();
    let value = format!("Basic {BASIC}");
    let headers: Vec<_> = sign_in.headers().collect();
    assert_eq!(headers, [("Authorization", &*value)]);
    assert_eq!(sign_in.address(), bench.server.url("app.git/info/lfs"));
    assert_eq!(
        format!("{sign_in:?} {sign_in:#?}"),
        "SignIn(hidden) SignIn(hidden)"
    );
    assert!(sign_in.is_for(&bench.server.url("other")));
    assert!(!sign_in.is_for(&bench.files.url("app.git/info/lfs")));
    // A token made for another host is not given.
    let other = Address::parse("https://git.example.com/nora/app").unwrap();
    let other = Access::token(&other, None, Secret::new(TOKEN).unwrap()).unwrap();
    assert_eq!(copy.sign_in(&other, &mut on).err(), Some(Fault::OtherHost));
}
