//! A host for the tests: a repository in a folder, and a small server in
//! front of `git http-backend` that wants a token.

use base64::Engine;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A folder of a test, that goes away with it.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Folder {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vyron-online-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // No configuration of the person in the repositories of the host.
        std::fs::write(dir.join("no-config"), "").unwrap();
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Git for the host and for what a colleague does.
pub fn git(home: &Path, dir: &Path) -> Command {
    let mut c = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_uppercase().starts_with("GIT_") {
            c.env_remove(name);
        }
    }
    c.current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
        // Git knows that one since 2.32 only: before, it looks at home.
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .args(["-c", "user.name=Nora Petit"])
        .args(["-c", "user.email=nora@example.com"])
        .args(["-c", "core.autocrlf=false"])
        // Else, after a large commit, Git tidies its folder in the background
        // while the test copies it.
        .args(["-c", "gc.auto=0"])
        .args(["-c", "maintenance.auto=false"])
        .args(["-c", "protocol.file.allow=always"]);
    c
}

/// What it prints; the test stops if it fails.
pub fn told(home: &Path, dir: &Path, args: &[&str]) -> String {
    ran(git(home, dir), args)
}

fn ran(mut c: Command, args: &[&str]) -> String {
    let out = c.args(args).output().unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim_end().to_owned()
}

/// The repository of the host, `app.git`, and the folder `work` where a
/// colleague changes it.
pub struct Host {
    pub home: Folder,
}

impl Host {
    /// With `files`, over a first commit: the copies must not have it.
    pub fn new(name: &str, files: &[(&str, &[u8])]) -> Host {
        let host = Host {
            home: Folder::new(name),
        };
        let work = host.work();
        std::fs::create_dir_all(&work).unwrap();
        told(&host.home.0, &work, &["init", "-q", "-b", "main"]);
        std::fs::write(work.join("README.md"), "Before\n").unwrap();
        host.commit("The first commit");
        for (path, content) in files {
            let path = work.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        std::fs::write(work.join("README.md"), "The app\n").unwrap();
        host.commit("The app");
        told(
            &host.home.0,
            &host.home.0,
            &["clone", "-q", "--bare", "work", "app.git"],
        );
        for (key, value) in [
            ("http.receivepack", "true"),
            ("uploadpack.allowFilter", "true"),
        ] {
            told(&host.home.0, &host.bare(), &["config", key, value]);
        }
        host
    }

    pub fn work(&self) -> PathBuf {
        self.home.0.join("work")
    }

    pub fn bare(&self) -> PathBuf {
        self.home.0.join("app.git")
    }

    /// The colleague makes a commit of all there is.
    pub fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// The colleague runs Git.
    pub fn git(&self, args: &[&str]) -> String {
        let mut c = git(&self.home.0, &self.work());
        // For a hook to know who sends.
        c.env("COLLEAGUE", "1");
        ran(c, args)
    }

    /// The colleague sends `what`.
    pub fn send(&self, what: &str) {
        self.git(&["push", "-q", "../app.git", what]);
    }

    /// The colleague sends `what` over what is there: the only place of the
    /// tests where something is replaced by force.
    pub fn rewrite(&self, what: &str) {
        self.git(&["push", "-q", "--force", "../app.git", what]);
    }

    /// The colleague writes a file, or deletes it with nothing.
    pub fn write(&self, path: &str, content: Option<&[u8]>) {
        let path = self.work().join(path);
        match content {
            Some(content) => {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, content).unwrap();
            }
            None => std::fs::remove_file(path).unwrap(),
        }
    }

    /// The colleague changes `files` and publishes them on `main`.
    pub fn change(&self, message: &str, files: &[(&str, Option<&[u8]>)]) {
        for (path, content) in files {
            self.write(path, *content);
        }
        self.commit(message);
        self.send("main");
    }

    /// The same repository at another place of the host, `nora/Web/_git/app`:
    /// what the colleague did after is not there.
    pub fn also_at(&self, path: &str) -> PathBuf {
        let place = self.home.0.join(path);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        told(
            &self.home.0,
            &self.home.0,
            &["clone", "-q", "--bare", "app.git", path],
        );
        for key in ["http.receivepack", "uploadpack.allowFilter"] {
            told(&self.home.0, &place, &["config", key, "true"]);
        }
        place
    }

    /// What the host itself says.
    pub fn says(&self, args: &[&str]) -> String {
        told(&self.home.0, &self.bare(), args)
    }

    /// Whether the host has this branch.
    pub fn has(&self, branch: &str) -> bool {
        self.says(&["for-each-ref", "--format=%(refname)"])
            .lines()
            .any(|l| l == format!("refs/heads/{branch}"))
    }
}

/// How the server behaves.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Mood {
    /// As it should.
    #[default]
    Good,
    /// Sends everything to this address.
    Redirects(String),
    /// Wants `.git` in the address, and sends there.
    WantsEnding,
    /// Takes what is sent, and does not answer.
    CutsAfter,
    /// The same, then answers nothing at all.
    Leaves,
    /// Hangs up on what is sent, without taking it.
    CutsBefore,
    /// Waits for another mood before it takes what is sent, and answers the
    /// rest meanwhile.
    Holds,
    /// Gives the beginning of the files asked for, then waits for another
    /// mood.
    Stalls,
    /// Answers nothing at all.
    Down,
    /// Knows only the first way Git spoke, as an old host.
    Old,
}

/// A request received.
#[derive(Debug, Clone)]
pub struct Seen {
    pub line: String,
    pub authorization: Option<String>,
}

/// What a test answers itself: the whole answer to this head of a request,
/// or nothing when it is for Git.
type Also = Box<dyn Fn(&str) -> Option<Vec<u8>> + Send>;

struct Shared {
    home: PathBuf,
    also: Mutex<Option<Also>>,
    /// `Basic …` or `Bearer …`, the only ones accepted.
    wanted: Mutex<Vec<String>>,
    /// Whether it answers those who do not sign in too.
    public: AtomicBool,
    mood: Mutex<Mood>,
    seen: Mutex<Vec<Seen>>,
    /// How many bytes were answered.
    given: AtomicU64,
    over: AtomicBool,
}

pub struct Server {
    pub address: SocketAddr,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Whether this computer has the program the server needs.
pub fn can_serve() -> bool {
    let out = Command::new("git").arg("--exec-path").output().unwrap();
    let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let name = format!("git-http-backend{}", std::env::consts::EXE_SUFFIX);
    let there = dir.join(name).is_file();
    if !there {
        eprintln!("git http-backend is not on this computer: not tested");
    }
    there
}

impl Server {
    pub fn new(host: &Host, user: &str, token: &str) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let shared = Arc::new(Shared {
            home: host.home.0.clone(),
            also: Mutex::default(),
            wanted: Mutex::new(vec![basic(user, token)]),
            public: AtomicBool::new(false),
            mood: Mutex::default(),
            seen: Mutex::default(),
            given: AtomicU64::new(0),
            over: AtomicBool::new(false),
        });
        let address = listener.local_addr().unwrap();
        let with = shared.clone();
        let thread = std::thread::spawn(move || {
            let mut aside = Vec::new();
            for stream in listener.incoming() {
                if with.over.load(Ordering::SeqCst) {
                    break;
                }
                let stream = stream.unwrap();
                if matches!(*with.mood.lock().unwrap(), Mood::Holds | Mood::Stalls) {
                    // One that waits must not keep the others waiting.
                    let with = with.clone();
                    aside.push(std::thread::spawn(move || {
                        let _ = answer(&with, stream);
                    }));
                } else {
                    // One at a time: Git waits for each answer.
                    let _ = answer(&with, stream);
                }
            }
            for thread in aside {
                let _ = thread.join();
            }
        });
        Server {
            address,
            shared,
            thread: Some(thread),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}/{path}", self.address)
    }

    pub fn set(&self, mood: Mood) {
        *self.shared.mood.lock().unwrap() = mood;
    }

    /// Accepts this token too.
    pub fn accepts(&self, user: &str, token: &str) {
        let more = basic(user, token);
        self.shared.wanted.lock().unwrap().push(more);
    }

    /// Accepts this token alone, without a name, and nothing else.
    pub fn wants_alone(&self, token: &str) {
        *self.shared.wanted.lock().unwrap() = vec![format!("Bearer {token}")];
    }

    /// Answers more than Git: `answer` is given the head of each request, and
    /// what it does not answer goes to Git.
    pub fn also(&self, answer: impl Fn(&str) -> Option<Vec<u8>> + Send + 'static) {
        *self.shared.also.lock().unwrap() = Some(Box::new(answer));
    }

    /// Answers those who do not sign in too.
    pub fn open_to_all(&self) {
        self.shared.public.store(true, Ordering::SeqCst);
    }

    /// How many bytes it answered since the start.
    pub fn given(&self) -> u64 {
        self.shared.given.load(Ordering::SeqCst)
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.shared.seen.lock().unwrap().clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn basic(user: &str, token: &str) -> String {
    let both = format!("{user}:{token}");
    let both = base64::engine::general_purpose::STANDARD.encode(both);
    format!("Basic {both}")
}

/// A path as the folders have it: `%20` is a space.
fn decoded(path: &str) -> String {
    let mut out = Vec::new();
    let mut rest = path.bytes();
    while let Some(b) = rest.next() {
        if b == b'%' {
            let digits: Vec<u8> = rest.by_ref().take(2).collect();
            let digits = String::from_utf8(digits).unwrap();
            out.push(u8::from_str_radix(&digits, 16).unwrap());
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).unwrap()
}

/// Waits for another mood than `held`, or for the end of the test.
fn wait(shared: &Shared, held: &Mood) -> Mood {
    let start = Instant::now();
    loop {
        let mood = shared.mood.lock().unwrap().clone();
        let over = shared.over.load(Ordering::SeqCst);
        if mood != *held || over || start.elapsed() > Duration::from_secs(20) {
            return mood;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn answer(shared: &Shared, mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let line = line.trim_end().to_owned();
    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        match header.trim_end().split_once(':') {
            Some((name, value)) => {
                headers.push((name.to_lowercase(), value.trim().to_owned()));
            }
            None => break,
        }
    }
    let header = |name: &str| {
        let found = headers.iter().find(|(n, _)| n == name);
        found.map(|(_, v)| v.clone())
    };
    if line.is_empty() {
        return Ok(());
    }
    shared.seen.lock().unwrap().push(Seen {
        line: line.clone(),
        authorization: header("authorization"),
    });
    if header("expect").is_some() {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = Vec::new();
    if header("transfer-encoding").is_some_and(|v| v == "chunked") {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size)?;
            let size = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            let mut chunk = vec![0; size + 2];
            reader.read_exact(&mut chunk)?;
            if size == 0 {
                break;
            }
            body.extend(&chunk[..size]);
        }
    } else if let Some(size) = header("content-length") {
        body = vec![0; size.parse().unwrap_or(0)];
        reader.read_exact(&mut body)?;
    }
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let simple = |stream: &mut TcpStream, status: &str, more: &str| {
        write!(
            stream,
            "HTTP/1.1 {status}\r\n{more}Content-Length: 0\r\nConnection: close\r\n\r\n"
        )
    };
    let sends = method == "POST" && path.ends_with("git-receive-pack");
    let mood = if sends {
        wait(shared, &Mood::Holds)
    } else {
        shared.mood.lock().unwrap().clone()
    };
    match &mood {
        Mood::Down => return Ok(()),
        Mood::CutsBefore if sends => return Ok(()),
        Mood::Redirects(to) => {
            let more = format!("Location: {to}{target}\r\n");
            return simple(&mut stream, "302 Found", &more);
        }
        Mood::WantsEnding if !path.contains(".git/") => {
            let more = format!("Location: {}\r\n", target.replacen("/info", ".git/info", 1));
            return simple(&mut stream, "301 Moved Permanently", &more);
        }
        _ => {}
    }
    let mut head = format!("{line}\r\n");
    for (name, value) in &headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    let also = shared.also.lock().unwrap();
    let more = also.as_ref().and_then(|answer| answer(&head));
    drop(also);
    if let Some(more) = more {
        return stream.write_all(&more);
    }
    let given = header("authorization").unwrap_or_default();
    let welcome = given.is_empty() && shared.public.load(Ordering::SeqCst);
    if !welcome && !shared.wanted.lock().unwrap().contains(&given) {
        let more = "WWW-Authenticate: Basic realm=\"test\"\r\n";
        return simple(&mut stream, "401 Unauthorized", more);
    }
    let mut c = git(&shared.home, &shared.home);
    c.arg("http-backend")
        .env("GIT_PROJECT_ROOT", &shared.home)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("REQUEST_METHOD", method)
        .env("PATH_INFO", decoded(path))
        .env("QUERY_STRING", query)
        .env("REMOTE_USER", "nora")
        .env("REMOTE_ADDR", "127.0.0.1")
        .env("CONTENT_LENGTH", body.len().to_string())
        // For a hook that would say what it should not.
        .env("SEEN_AUTHORIZATION", &given);
    for (name, variable) in [
        ("content-type", "CONTENT_TYPE"),
        ("content-encoding", "HTTP_CONTENT_ENCODING"),
        ("git-protocol", "GIT_PROTOCOL"),
    ] {
        if mood == Mood::Old && name == "git-protocol" {
            continue;
        }
        if let Some(value) = header(name) {
            c.env(variable, value);
        }
    }
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().unwrap();
    // The list of the branches is asked the same way.
    let files = body.windows(13).any(|w| w == b"command=fetch");
    let writing = std::thread::spawn(move || {
        let _ = stdin.write_all(&body);
    });
    let out = child.wait_with_output()?;
    let _ = writing.join();
    if sends && mood == Mood::Leaves {
        *shared.mood.lock().unwrap() = Mood::Down;
        return Ok(());
    }
    if sends && mood == Mood::CutsAfter {
        return Ok(());
    }
    let end = out
        .stdout
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(out.stdout.len());
    let head = String::from_utf8_lossy(&out.stdout[..end]).into_owned();
    let body = out.stdout.get(end + 4..).unwrap_or_default();
    let status = head
        .lines()
        .find_map(|l| l.strip_prefix("Status: "))
        .unwrap_or("200 OK");
    write!(stream, "HTTP/1.1 {status}\r\n")?;
    for line in head.lines().filter(|l| !l.starts_with("Status: ")) {
        write!(stream, "{line}\r\n")?;
    }
    write!(
        stream,
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    shared.given.fetch_add(body.len() as u64, Ordering::SeqCst);
    if files && mood == Mood::Stalls {
        let (first, rest) = body.split_at(body.len() / 2);
        stream.write_all(first)?;
        wait(shared, &Mood::Stalls);
        return stream.write_all(rest);
    }
    stream.write_all(body)?;
    // Closed at once, Windows can drop what is still on its way: the one that
    // asked closes first.
    stream.shutdown(std::net::Shutdown::Write)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let _ = std::io::copy(&mut reader, &mut std::io::sink());
    Ok(())
}
