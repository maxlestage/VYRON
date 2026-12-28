//! Speaking to a host: who the person is there, and the Git commands that
//! use the network.
//!
//! A token goes to one place only: the environment of the Git process that
//! speaks to its host. It is in no argument, no file and no address, and is
//! taken out of whatever Git prints.

use super::address::{Address, Way};
use super::{Fault, Kind, OnProgress, Progress, Step};
use crate::GitError;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// A token. It cannot be shown nor written by accident: it has neither
/// `Debug`, nor `Display`, nor a way to be saved.
///
/// ```compile_fail,E0277
/// let token = vyron_git::online::Secret::new("example").unwrap();
/// println!("{token:?}");
/// ```
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    /// The token the person typed; none when it is empty, or holds what no
    /// token holds (a space, the end of a line).
    pub fn new(text: &str) -> Option<Secret> {
        let text = text.trim();
        let good = !text.is_empty() && text.chars().all(|c| !c.is_control() && !c.is_whitespace());
        good.then(|| Secret(text.to_owned()))
    }
}

/// A token, the way it is sent, and the only account it is for.
#[derive(Clone)]
pub struct Token {
    account: String,
    scheme: Scheme,
    secret: Secret,
}

/// How a token is written in the header `Authorization`.
#[derive(Clone)]
enum Scheme {
    /// With the name it goes with.
    Basic(String),
    /// Alone.
    Bearer,
}

/// Who the person is for the host.
#[derive(Clone)]
pub enum Access {
    /// The way their own Git signs in: its credential helper, or their SSH
    /// keys. Also for a public project.
    Own,
    /// A token, made by [`Access::token`].
    Token(Token),
}

impl Access {
    /// A token for the host of `address`, and for no other. `user`: the name
    /// it goes with; the one each host expects when none, or no name at all
    /// where a token goes alone.
    pub fn token(address: &Address, user: Option<&str>, secret: Secret) -> Result<Access, Fault> {
        if !matches!(address.way(), Way::Https | Way::Http) {
            return Err(Fault::NoToken);
        }
        let scheme = match user.map(str::trim).filter(|u| !u.is_empty()) {
            Some(user) if user.contains(':') || user.chars().any(char::is_control) => {
                return Err(Fault::SignIn);
            }
            Some(user) => Scheme::Basic(user.to_owned()),
            None => match address.kind() {
                Kind::GitHub => Scheme::basic("x-access-token"),
                Kind::GitLab => Scheme::basic("oauth2"),
                Kind::Bitbucket => Scheme::basic("x-bitbucket-api-token-auth"),
                // It takes any name, but its guides do not agree on whether
                // there may be none.
                Kind::Azure => Scheme::basic("git"),
                // There, the name would be that of the person.
                Kind::BitbucketServer => Scheme::Bearer,
                Kind::Gitea | Kind::Other => Scheme::basic("git"),
            },
        };
        Ok(Access::Token(Token {
            account: address.account().to_owned(),
            scheme,
            secret,
        }))
    }

    /// `text` without the token, in any of the forms it is sent in.
    pub(super) fn mask(&self, text: &str) -> String {
        let Access::Token(token) = self else {
            return text.to_owned();
        };
        text.replace(&token.sent(), "***")
            .replace(&STANDARD.encode(&token.secret.0), "***")
            .replace(&token.secret.0, "***")
    }
}

impl Scheme {
    fn basic(user: &str) -> Scheme {
        Scheme::Basic(user.to_owned())
    }
}

impl Token {
    /// The word before what is sent.
    fn word(&self) -> &'static str {
        match self.scheme {
            Scheme::Basic(_) => "Basic",
            Scheme::Bearer => "Bearer",
        }
    }

    /// What is sent, in the form it has in the header.
    fn sent(&self) -> String {
        match &self.scheme {
            Scheme::Basic(user) => STANDARD.encode(format!("{user}:{}", self.secret.0)),
            Scheme::Bearer => self.secret.0.clone(),
        }
    }
}

/// What of the environment of Git is kept: how the person reaches the
/// network and signs in. The rest could send Git to another folder, or make
/// it write what it sends.
const KEPT: &[&str] = &[
    "GIT_TERMINAL_PROMPT",
    "GIT_OPTIONAL_LOCKS",
    "GIT_EXEC_PATH",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_ASKPASS",
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_SSH_VARIANT",
    "GIT_SSL_CAINFO",
    "GIT_SSL_CAPATH",
    "GIT_SSL_CERT",
    "GIT_SSL_KEY",
    "GIT_HTTP_PROXY_AUTHMETHOD",
    "GIT_HTTP_USER_AGENT",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
];

/// Whether a variable of the environment is taken from Git.
fn cleared(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("GIT_") && !KEPT.contains(&name.as_str())
}

/// Takes from a command what it would inherit and should not, and has Git
/// speak the language this module reads.
pub(super) fn clean(command: &mut Command) {
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(cleared) {
            command.env_remove(name);
        }
    }
    command.env("LC_ALL", "C").env("LANGUAGE", "");
}

/// The top of the disk: a folder that is always there.
pub(super) fn top() -> PathBuf {
    let dir = std::env::temp_dir();
    dir.ancestors().last().unwrap_or(&dir).to_path_buf()
}

/// Git from no repository: not one the current folder would be in.
pub(super) fn nowhere() -> Command {
    let mut c = crate::git(&top());
    clean(&mut c);
    // Nothing can be there, under a file.
    let none = std::env::current_exe().unwrap_or_default().join("none");
    c.env("GIT_DIR", none);
    c
}

/// The version in `git version 2.39.5 (Apple Git-154)`.
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text
        .trim()
        .strip_prefix("git version ")?
        .split(|c: char| !c.is_ascii_digit());
    Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
}

/// Whether what `git --version` said is enough. Before 2.31, a token could
/// not be given by the environment.
fn recent(text: &str) -> Result<(), Fault> {
    if version(text).is_some_and(|v| v >= (2, 31)) {
        return Ok(());
    }
    let said = text.trim().trim_start_matches("git version ");
    Err(Fault::OldGit(said.to_owned()))
}

/// Whether the Git of this computer can do all this; asked once.
pub(super) fn ready() -> Result<(), Fault> {
    static READY: OnceLock<()> = OnceLock::new();
    if READY.get().is_some() {
        return Ok(());
    }
    let mut c = crate::git(&top());
    c.arg("--version");
    usable(crate::run_in_own(c))?;
    let _ = READY.set(());
    Ok(())
}

/// Whether Git told a version that is enough. On a Mac without the tools of
/// the developers, there is a `git` that starts, and only says that they are
/// missing: one that cannot tell its version is no Git.
fn usable(answer: Result<Output, GitError>) -> Result<(), Fault> {
    match answer {
        Ok(out) => recent(&String::from_utf8_lossy(&out.stdout)),
        Err(GitError::Missing(e) | GitError::Failed(e)) => Err(Fault::NoGit(e.trim().to_owned())),
    }
}

/// The command of SSH, that asks nothing: nobody could answer.
pub(super) fn ssh_command() -> Option<String> {
    let own = std::env::var("GIT_SSH_COMMAND").ok().or_else(|| {
        let mut c = nowhere();
        c.args(["config", "--get", "core.sshCommand"]);
        let out = crate::run_in_own(c).ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    });
    let own = own.filter(|c| !c.is_empty()).or_else(|| {
        let program = std::env::var("GIT_SSH").ok()?;
        Some(format!("'{}'", program.replace('\'', "'\\''")))
    });
    let command = own.unwrap_or_else(|| "ssh".to_owned());
    // PuTTY has other options, and Git gives it its own.
    (!command.to_ascii_lowercase().contains("plink")).then(|| format!("{command} -o BatchMode=yes"))
}

/// The header that says who the person is to the host of `address`, with this
/// token: its name and its value.
pub(super) fn authorization(token: &Token, address: &Address) -> Result<(String, String), Fault> {
    if token.account != address.account() {
        return Err(Fault::OtherHost);
    }
    if !matches!(address.way(), Way::Https | Way::Http) {
        return Err(Fault::NoToken);
    }
    let value = format!("{} {}", token.word(), token.sent());
    Ok(("Authorization".to_owned(), value))
}

/// Readies a command that speaks to the host of `address`: what it may use,
/// and the token.
pub(super) fn armed(
    mut command: Command,
    address: &Address,
    access: &Access,
) -> Result<Command, Fault> {
    let url = address.url();
    let mut settings: Vec<(String, String)> = Vec::new();
    let mut set = |key: String, value: &str| settings.push((key, value.to_owned()));
    // Never more than what is asked, wherever the host points to.
    set("transfer.bundleURI".into(), "false");
    set("fetch.uriProtocols".into(), "");
    set("submodule.recurse".into(), "false");
    // With the whole address, they come before any the person has set for
    // the host alone.
    set(format!("http.{url}.followRedirects"), "false");
    if address.way() == Way::Http {
        // Nothing of this computer goes through a proxy, unencrypted.
        set(format!("http.{url}.proxy"), "");
    }
    let mut protocols = match address.way() {
        // The person may have their Git use SSH for an `https:` host, or
        // the other way.
        Way::Https | Way::Ssh => "https:ssh",
        Way::Http => "http",
        Way::Folder => "file",
    };
    if let Access::Token(token) = access {
        let (name, value) = authorization(token, address)?;
        protocols = if address.way() == Way::Https {
            "https"
        } else {
            "http"
        };
        // The address stays what it is, whatever the person has Git replace.
        set(format!("url.{url}.insteadOf"), url);
        set(format!("url.{url}.pushInsteadOf"), url);
        set(format!("http.{url}.sslVerify"), "true");
        // An empty one first: it takes away those set before.
        let header = format!("http.{url}.extraHeader");
        set(header.clone(), "");
        set(header, &format!("{name}: {value}"));
        // The token alone: no other sign-in is tried, none is kept.
        set("credential.helper".into(), "");
        command
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS", "")
            // Git can be set to write its settings in a journal.
            .env("GIT_TRACE2", "0")
            .env("GIT_TRACE2_EVENT", "0")
            .env("GIT_TRACE2_PERF", "0");
    }
    command
        .stdin(Stdio::null())
        .env("GIT_ALLOW_PROTOCOL", protocols)
        .env("GIT_CONFIG_COUNT", settings.len().to_string());
    for (i, (key, value)) in settings.iter().enumerate() {
        command
            .env(format!("GIT_CONFIG_KEY_{i}"), key)
            .env(format!("GIT_CONFIG_VALUE_{i}"), value);
    }
    if matches!(address.way(), Way::Https | Way::Ssh)
        && matches!(access, Access::Own)
        && let Some(ssh) = ssh_command()
    {
        command.env("GIT_SSH_COMMAND", ssh);
    }
    Ok(command)
}

/// What a command said, without the token.
pub(super) struct Said {
    pub(super) ok: bool,
    pub(super) out: Vec<u8>,
    /// Without the lines of progress.
    pub(super) err: String,
}

/// The most read of what a host has Git print.
const MOST_SAID: usize = 1 << 20;

/// How often the person is asked whether to go on.
const BEAT: Duration = Duration::from_millis(100);

/// How long to wait for the end of what was printed, once Git has ended: a
/// program it left behind (a shared SSH connection) can keep it open.
const GRACE: Duration = Duration::from_secs(2);

/// Runs a command that can be long: it tells where it is, and stops when
/// the person asks.
pub(super) fn long(
    mut command: Command,
    access: &Access,
    step: Step,
    on: OnProgress,
) -> Result<Said, Fault> {
    command.stdin(Stdio::null());
    long_until(command, access, step, on, Until::End)?.ok_or(Fault::Cancelled)
}

/// When a command is stopped before its end.
#[derive(Clone, Copy)]
pub(super) enum Until<'a> {
    /// Never.
    End,
    /// As soon as it complains with these words: for what Git says before it
    /// brings far more than was asked.
    Words(&'a str),
    /// Once it printed more than what is kept: for an answer that comes
    /// straight from a host, which may never end it.
    TooLong,
}

/// The same, up to `until`: none when it was stopped for that. It reads what
/// the command was given to read: nothing, for one that is [`armed`].
pub(super) fn long_until(
    mut command: Command,
    access: &Access,
    step: Step,
    on: OnProgress,
    until: Until,
) -> Result<Option<Said>, Fault> {
    let mut now = Progress::of(step);
    // Asked first: one that is stopped at once downloads nothing.
    if !on(now) {
        return Err(Fault::Cancelled);
    }
    // At the head of a group: the programs Git starts are stopped with it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Fault::NoGit(e.to_string()))?;
    // One that prints faster than this reads waits for it.
    let (sender, receiver) = sync_channel(64);
    let reading = child
        .stdout
        .take()
        .map_or(Ok(()), |pipe| read_aside(pipe, false, sender.clone()))
        .and_then(|()| match child.stderr.take() {
            Some(pipe) => read_aside(pipe, true, sender),
            None => Ok(()),
        });
    if let Err(e) = reading {
        kill(&mut child);
        return Err(e.into());
    }
    let (mut out, mut lines) = (Vec::new(), Lines::default());
    let mut ended = None;
    loop {
        match receiver.recv_timeout(BEAT) {
            Ok((true, bytes)) => {
                lines.add(&bytes, &mut now);
                if matches!(until, Until::Words(words) if lines.say(words)) {
                    kill(&mut child);
                    return Ok(None);
                }
            }
            Ok((false, bytes)) => {
                out.extend(bytes);
                if matches!(until, Until::TooLong) && out.len() > MOST_SAID {
                    kill(&mut child);
                    return Ok(None);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // One that ended has nothing to stop, and what it said last is told.
        if !on(now) && ended.is_none() {
            kill(&mut child);
            return Err(Fault::Cancelled);
        }
        match ended {
            None => {
                if child.try_wait()?.is_some() {
                    ended = Some(Instant::now());
                }
            }
            Some(when) if when.elapsed() > GRACE => break,
            Some(_) => {}
        }
    }
    // Both pipes can be closed a moment before Git ends.
    let ok = loop {
        if let Some(status) = child.try_wait()? {
            break status.success();
        }
        if !on(now) {
            kill(&mut child);
            return Err(Fault::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let err = access.mask(&lines.end());
    Ok(Some(Said { ok, out, err }))
}

/// Reads a pipe on a thread of its own. Nobody waits for it: it ends with
/// the last program that holds the pipe.
fn read_aside(
    mut pipe: impl std::io::Read + Send + 'static,
    err: bool,
    to: SyncSender<(bool, Vec<u8>)>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("vyron-git-online".into())
        .spawn(move || {
            let mut buffer = [0; 8192];
            while let Ok(n) = pipe.read(&mut buffer) {
                if n == 0 || to.send((err, buffer[..n].to_vec())).is_err() {
                    break;
                }
            }
        })
        .map(|_| ())
}

/// Stops Git and the programs it started.
fn kill(child: &mut Child) {
    #[cfg(unix)]
    if let Some(group) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The lines Git prints: those that end with `\r` only tell the progress.
#[derive(Default)]
struct Lines {
    kept: Vec<u8>,
    line: Vec<u8>,
}

impl Lines {
    fn add(&mut self, bytes: &[u8], now: &mut Progress) {
        for &b in bytes {
            match b {
                b'\r' => {
                    progress(&self.line, now);
                    self.line.clear();
                }
                b'\n' => {
                    progress(&self.line, now);
                    if self.kept.len() < MOST_SAID {
                        self.kept.append(&mut self.line);
                        self.kept.push(b'\n');
                    }
                    self.line.clear();
                }
                // A line without an end is not one of Git.
                _ if self.line.len() < 1 << 16 => self.line.push(b),
                _ => {}
            }
        }
    }

    /// Whether a whole line holds these words.
    fn say(&self, words: &str) -> bool {
        String::from_utf8_lossy(&self.kept).contains(words)
    }

    fn end(mut self) -> String {
        self.kept.append(&mut self.line);
        String::from_utf8_lossy(&self.kept).into_owned()
    }
}

/// Reads `Receiving objects:  45% (9/20), 1.20 MiB`.
fn progress(line: &[u8], now: &mut Progress) {
    let line = String::from_utf8_lossy(line);
    let line = line.trim_start_matches("remote:").trim_start();
    let step = match line.split_once(": ") {
        Some(("Counting objects" | "Enumerating objects" | "Compressing objects", _)) => {
            // On the way in, the host does it; on the way out, Git here.
            if now.step == Step::Sending {
                Step::Sending
            } else {
                Step::Asking
            }
        }
        Some(("Receiving objects" | "Unpacking objects" | "Resolving deltas", _)) => {
            if now.step == Step::Sending {
                return;
            }
            Step::Receiving
        }
        Some(("Updating files", _)) => Step::Writing,
        Some(("Writing objects", _)) => Step::Sending,
        _ => return,
    };
    let percent = line
        .split('%')
        .next()
        .and_then(|l| l.rsplit(' ').next())
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| *n <= 100);
    // The end of `Resolving deltas` tells no size: what came still came.
    let received = received(line).or(now.received.filter(|_| now.step == step));
    *now = Progress {
        step,
        percent,
        received: received.filter(|_| step == Step::Receiving),
    };
}

/// Reads the size in `Receiving objects:  45% (9/20), 1.20 MiB | 3 MiB/s`.
fn received(line: &str) -> Option<u64> {
    let size = line.split_once("), ")?.1;
    let size = size.split([',', '|']).next()?.trim();
    let (number, unit) = size.split_once(' ')?;
    let unit: u64 = match unit {
        "bytes" | "byte" => 1,
        "KiB" => 1 << 10,
        "MiB" => 1 << 20,
        "GiB" => 1 << 30,
        _ => return None,
    };
    // Git writes two digits after the dot, whatever the language.
    let (whole, part) = number.split_once('.').unwrap_or((number, "0"));
    let digits = u32::try_from(part.len()).ok().filter(|n| *n <= 3)?;
    let whole = whole.parse::<u64>().ok()?.checked_mul(unit)?;
    Some(whole + part.parse::<u64>().ok()? * unit / 10u64.pow(digits))
}

/// What a failed command says, once read. `address`: the project it was
/// about, as the same words do not mean the same on every host.
pub(super) fn fault(err: &str, address: &Address) -> Fault {
    let has = |words: &[&str]| words.iter().any(|w| err.contains(w));
    let line = |start: &[&str]| {
        err.lines()
            .rfind(|l| start.iter().any(|w| l.contains(w)))
            .or_else(|| err.lines().rfind(|l| !l.trim().is_empty()))
            .map(|l| l.trim().trim_start_matches("fatal: ").to_owned())
            .unwrap_or_default()
    };
    // SSH ends both with the same words: the warning comes first.
    if has(&[
        "HOST IDENTIFICATION HAS CHANGED",
        "HOST IP ADDRESS HAS CHANGED",
    ]) && has(&["Host key verification failed"])
    {
        return Fault::HostChanged;
    }
    if has(&["Host key verification failed"]) {
        return Fault::HostKey;
    }
    // Only SSH says it so: a token would be of no help. The second is of
    // Azure DevOps.
    if has(&["Permission denied (", "Public key authentication failed"]) {
        return Fault::SshKey;
    }
    if has(&[
        "returned error: 401",
        "Authentication failed",
        "could not read Username",
        "could not read Password",
        "HTTP Basic: Access denied",
    ]) {
        return Fault::SignIn;
    }
    if has(&["returned error: 403"]) {
        return Fault::Forbidden;
    }
    // The first two are of any host; the last is Git's own since 2.54.
    if has(&[
        "returned error: 429",
        "returned error: 503",
        "rate limited by '",
    ]) {
        return Fault::Busy;
    }
    // What Bitbucket answers to a password of the kind it gave up.
    if address.kind() == Kind::Bitbucket && has(&["returned error: 410"]) {
        return Fault::SignIn;
    }
    // Azure DevOps sends to its page where one signs in. On a server of a
    // company, it can be that the project moved.
    if address.is_azure_site() && has(&["returned error: 30"]) {
        return Fault::SignIn;
    }
    if has(&["returned error: 404", "returned error: 410"])
        // The number is that of Azure DevOps for a project not there.
        || has(&["does not appear to be a git repository", "TF401019:"])
        || err.lines().any(|l| {
            let l = l.to_ascii_lowercase();
            l.contains("repository") && l.contains("not found")
                || l.contains("project you were looking for could not be found")
        })
    {
        return Fault::NotFound;
    }
    if has(&["returned error: 30"]) {
        return Fault::Elsewhere;
    }
    if has(&NOT_A_PROJECT) {
        return Fault::Page;
    }
    const CERTIFICATE: &[&str] = &["certificate", "SSL peer", "server verification failed"];
    if has(CERTIFICATE) {
        return Fault::Certificate(line(CERTIFICATE));
    }
    const NETWORK: &[&str] = &[
        "Could not resolve",
        "Failed to connect",
        "Could not connect",
        "Couldn't connect",
        "Connection refused",
        "Connection reset",
        // The words of Windows.
        "Connection was reset",
        "Connection was aborted",
        "Connection timed out",
        "Operation timed out",
        "Network is unreachable",
        "No route to host",
        "Empty reply from server",
        // Cut while the files come. With an answer of the host, Git says
        // `RPC failed; HTTP`.
        "RPC failed; curl",
        "unexpected disconnect",
    ];
    if has(NETWORK) {
        return Fault::Network(line(NETWORK));
    }
    if has(&["No space left on device"]) {
        return Fault::Disk(line(&["No space left on device"]));
    }
    // The one that receives says why it stopped, then Git says that it did.
    const STOPPED: &[&str] = &["unpack-objects failed", "index-pack failed"];
    let why = err.lines().rfind(|l| {
        (l.contains("fatal: ") || l.contains("error: ")) && !STOPPED.iter().any(|w| l.contains(w))
    });
    match why {
        Some(why) if has(STOPPED) => {
            Fault::Git(why.trim().trim_start_matches("fatal: ").to_owned())
        }
        _ => Fault::Git(line(&["fatal: ", "error: "])),
    }
}

/// The branches of an online project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// The address that answered: the one asked, with or without `.git`.
    pub address: Address,
    /// The branch the host opens first.
    pub default: String,
    /// The names of all of them, in the order of the host.
    pub branches: Vec<String>,
    /// The commit of each, in the same order.
    pub(super) commits: Vec<String>,
}

impl Remote {
    /// The commit a branch is at.
    pub(super) fn commit(&self, branch: &str) -> Option<&str> {
        let i = self.branches.iter().position(|b| b == branch)?;
        self.commits.get(i).map(String::as_str)
    }
}

/// Asks a host for the branches of a project. Nothing is written.
pub fn branches(address: &Address, access: &Access, on: OnProgress) -> Result<Remote, Fault> {
    ready()?;
    match list(address, access, on) {
        // Some hosts want `.git`, others none: on the same host, the other
        // form is tried once.
        Err(Fault::Elsewhere) => match address.other_ending() {
            Some(other) => list(&other, access, on),
            None => Err(Fault::Elsewhere),
        },
        answer => answer,
    }
}

/// Whether a host says it can send a project in parts. Nothing is written,
/// and nothing of the project comes.
pub fn sends_parts(address: &Address, access: &Access, on: OnProgress) -> Result<bool, Fault> {
    ready()?;
    let mut c = armed(nowhere(), address, access)?;
    // What a host can do is only in what Git writes down of the exchange.
    c.env("GIT_TRACE_PACKET", "1")
        .args(["ls-remote", "--", address.url(), "HEAD"]);
    let said = long(c, access, Step::Asking, on)?;
    let (heard, own): (Vec<&str>, Vec<&str>) = said.err.lines().partition(|l| is_packet(l));
    if !said.ok {
        return Err(fault(&own.join("\n"), address));
    }
    // A branch of that name is written `refs/heads/filter`.
    Ok((heard.iter()).any(|line| line.split_whitespace().any(|word| word == "filter")))
}

/// The branches at an address, as it is.
pub(super) fn list(address: &Address, access: &Access, on: OnProgress) -> Result<Remote, Fault> {
    let ask = || -> Result<Command, Fault> {
        let mut c = armed(nowhere(), address, access)?;
        c.args(["ls-remote", "--symref", "--", address.url()])
            .args(["HEAD", "refs/heads/*"]);
        Ok(c)
    };
    let said = long(ask()?, access, Step::Asking, on)?;
    if !said.ok {
        return Err(fault(&said.err, address));
    }
    if let Some(remote) = read_list(&String::from_utf8_lossy(&said.out), address) {
        return Ok(remote);
    }
    // Git ends just as well when the answer is a web page. Asked again, it
    // writes down what it heard; and this answer is the one that counts, as
    // the page may have been a passing one.
    let mut c = ask()?;
    c.env("GIT_TRACE_PACKET", "1");
    let said = long(c, access, Step::Asking, on)?;
    let (heard, own): (Vec<&str>, Vec<&str>) = said.err.lines().partition(|l| is_packet(l));
    if !said.ok {
        return Err(fault(&own.join("\n"), address));
    }
    let none = if heard.is_empty() {
        Fault::Page
    } else {
        Fault::Empty
    };
    read_list(&String::from_utf8_lossy(&said.out), address).ok_or(none)
}

/// Whether a line is what Git writes down of an exchange:
/// `10:20:30.123456 pkt-line.c:85   packet:   git< 0000`. A host that
/// answers with a page has none.
fn is_packet(line: &str) -> bool {
    line.split_once(" packet: ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .is_some_and(|who| who.ends_with(['<', '>']))
}

/// What Git says of an answer that is not one of a project.
pub(super) const NOT_A_PROJECT: [&str; 2] = [
    "not valid: is this a git repository?",
    "could not determine hash algorithm",
];

/// Reads `git ls-remote --symref`; none without a branch.
fn read_list(text: &str, address: &Address) -> Option<Remote> {
    let (mut head, mut told) = (None, None);
    let (mut branches, mut commits) = (Vec::new(), Vec::new());
    for line in text.lines() {
        let Some((first, name)) = line.split_once('\t') else {
            continue;
        };
        if let Some(to) = first.strip_prefix("ref: refs/heads/") {
            if name == "HEAD" {
                told = Some(to.to_owned());
            }
        } else if name == "HEAD" {
            head = Some(first.to_owned());
        } else if let Some(branch) = name.strip_prefix("refs/heads/")
            && crate::valid_branch_name(branch)
            && is_commit(first)
        {
            branches.push(branch.to_owned());
            commits.push(first.to_owned());
        }
    }
    let known = |name: &str| branches.iter().any(|b| b == name);
    let default = told
        .filter(|b| known(b))
        .or_else(|| {
            // An old host does not tell: the usual names, or the branch at
            // the same commit.
            let usual = ["main", "master"].into_iter().find(|b| known(b));
            let i = commits.iter().position(|c| Some(c) == head.as_ref());
            usual
                .map(str::to_owned)
                .or_else(|| branches.get(i?).cloned())
        })
        .or_else(|| branches.first().cloned())?;
    Some(Remote {
        address: address.clone(),
        default,
        branches,
        commits,
    })
}

/// Whether a text is the name of a commit: it is then given to Git as such.
pub(super) fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A token made here, so that no file holds what looks like one.
    fn token() -> String {
        format!("t{}k{}", std::process::id(), "0f".repeat(12))
    }

    fn address() -> Address {
        Address::parse("https://git.example.com/nora/app.git").unwrap()
    }

    #[test]
    fn reads_the_version_of_git() {
        assert_eq!(version("git version 2.43.0\n"), Some((2, 43)));
        assert_eq!(version("git version 2.39.5 (Apple Git-154)"), Some((2, 39)));
        assert_eq!(version("git version 2.47.1.windows.1"), Some((2, 47)));
        assert!(recent("git version 2.31.0").is_ok());
        assert!(recent("git version 3.0.0").is_ok());
        assert_eq!(
            recent("git version 2.30.9\n"),
            Err(Fault::OldGit("2.30.9".into()))
        );
        assert!(recent("something else").is_err());
        // What a Mac without the tools of the developers says.
        let words = "xcode-select: note: No developer tools were found, requesting install.\n";
        assert_eq!(
            usable(Err(GitError::Failed(words.into()))),
            Err(Fault::NoGit(words.trim().into()))
        );
    }

    #[test]
    fn a_token_is_in_the_environment_alone_and_for_its_host() {
        let token = token();
        let a = address();
        let access = Access::token(&a, None, Secret::new(&token).unwrap()).unwrap();
        let mut c = Command::new("git");
        c.arg("fetch");
        let c = armed(c, &a, &access).unwrap();
        assert!(c.get_args().all(|p| !p.to_string_lossy().contains(&token)));
        let env: Vec<(String, String)> = c
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?.to_owned(), v?.to_str()?.to_owned())))
            .collect();
        let value = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        let basic = STANDARD.encode(format!("git:{token}"));
        let (key, _) = env
            .iter()
            .find(|(_, v)| *v == format!("Authorization: Basic {basic}"))
            .unwrap();
        assert_eq!(
            value(&key.replace("VALUE", "KEY")),
            Some("http.https://git.example.com/nora/app.git.extraHeader")
        );
        assert_eq!(value("GIT_ALLOW_PROTOCOL"), Some("https"));
        assert!(env.iter().any(|(k, v)| k.starts_with("GIT_CONFIG_KEY")
            && v.starts_with("http.")
            && v.ends_with(".followRedirects")));
        // Not for another host, nor another port, nor SSH.
        for other in [
            "https://other.example.com/nora/app",
            "https://git.example.com:8443/nora/app",
        ] {
            let other = Address::parse(other).unwrap();
            let answer = armed(Command::new("git"), &other, &access);
            assert_eq!(answer.err(), Some(Fault::OtherHost));
        }
        let ssh = Address::parse("git@git.example.com:nora/app").unwrap();
        let answer = Access::token(&ssh, None, Secret::new(&token).unwrap());
        assert_eq!(answer.err(), Some(Fault::NoToken));
    }

    #[test]
    fn the_token_of_an_organization_is_not_for_another() {
        let at = |typed: &str| Address::parse(typed).unwrap();
        let of = |typed: &str| {
            let secret = Secret::new(&token()).unwrap();
            Access::token(&at(typed), None, secret).unwrap()
        };
        let sent = |access: &Access, typed: &str| {
            armed(Command::new("git"), &at(typed), access).map(|_| ())
        };
        let nora = [
            "https://dev.azure.com/nora/Web/_git/app",
            "https://dev.azure.com/NORA/Site/_git/other",
            "https://nora.visualstudio.com/Web/_git/app",
            "https://Nora.VisualStudio.com/DefaultCollection/Web/_git/app",
        ];
        let others = [
            "https://dev.azure.com/other/Web/_git/app",
            "https://dev.azure.com/Other/nora/_git/app",
            "https://other.visualstudio.com/nora/_git/app",
            "https://dev.azure.com:8443/nora/Web/_git/app",
            "https://nora.visualstudio.com.example.com/Web/_git/app",
        ];
        for one in nora {
            let access = of(one);
            for same in nora {
                assert_eq!(sent(&access, same), Ok(()), "{one} {same}");
            }
            for other in others {
                assert_eq!(sent(&access, other), Err(Fault::OtherHost), "{one} {other}");
                assert_eq!(
                    sent(&of(other), one),
                    Err(Fault::OtherHost),
                    "{other} {one}"
                );
            }
        }
    }

    #[test]
    fn an_address_with_a_token_is_not_replaced() {
        let a = address();
        let access = Access::token(&a, None, Secret::new(&token()).unwrap()).unwrap();
        let address = |access: &Access| {
            let mut c = nowhere();
            c.args([
                "-c",
                "url.https://other.example.com/.insteadOf=https://git.example.com/",
            ]);
            let mut c = armed(c, &a, access).unwrap();
            c.args(["ls-remote", "--get-url", a.url()]);
            String::from_utf8_lossy(&crate::run_in_own(c).unwrap().stdout).into_owned()
        };
        // That setting is the choice of the person for their own sign-in.
        assert!(address(&Access::Own).starts_with("https://other.example.com/"));
        assert_eq!(address(&access).trim(), a.url());
    }

    #[test]
    fn a_token_is_masked_in_every_form() {
        let token = token();
        let a = address();
        let access = Access::token(&a, Some("nora"), Secret::new(&token).unwrap()).unwrap();
        let basic = STANDARD.encode(format!("nora:{token}"));
        let alone = STANDARD.encode(&token);
        let masked = access.mask(&format!("a {token} b {basic} c {alone} d"));
        assert_eq!(masked, "a *** b *** c *** d");
        // What no header could hold is no token.
        assert!(Secret::new(" ").is_none());
        assert!(Secret::new("a\nX-Other: b").is_none());
        let named = Access::token(&a, Some("a:b"), Secret::new(&token).unwrap());
        assert!(named.is_err());
    }

    /// What Git is given in the header, with the name typed.
    fn header(address: &Address, user: Option<&str>, token: &str) -> String {
        let access = Access::token(address, user, Secret::new(token).unwrap()).unwrap();
        let mut c = Command::new("git");
        c.args(["fetch", "--", address.url()]);
        let c = armed(c, address, &access).unwrap();
        assert!(c.get_args().all(|p| !p.to_string_lossy().contains(token)));
        let sent = c
            .get_envs()
            .filter_map(|(_, v)| v?.to_str())
            .find_map(|v| v.strip_prefix("Authorization: "))
            .unwrap()
            .to_owned();
        // Whatever Git shows of it is hidden.
        let shown = access.mask(&format!("a {sent} b {token} c {}", STANDARD.encode(token)));
        let word = sent.split(' ').next().unwrap();
        assert_eq!(shown, format!("a {word} *** b *** c ***"));
        sent
    }

    #[test]
    fn a_token_goes_with_the_name_each_host_expects() {
        let token = token();
        let basic = |user: &str| format!("Basic {}", STANDARD.encode(format!("{user}:{token}")));
        for (text, name) in [
            ("https://github.com/nora/app", "x-access-token"),
            ("https://gitlab.com/nora/app", "oauth2"),
            ("https://codeberg.org/nora/app", "git"),
            (
                "https://bitbucket.org/nora/app",
                "x-bitbucket-api-token-auth",
            ),
            ("https://dev.azure.com/nora/Web/_git/app", "git"),
            ("https://nora.visualstudio.com/Web/_git/app", "git"),
            ("https://git.example.com/nora/app", "git"),
        ] {
            let address = Address::parse(text).unwrap();
            assert_eq!(header(&address, None, &token), basic(name), "{text}");
            // The state file keeps an empty name for the usual one.
            assert_eq!(header(&address, Some(" "), &token), basic(name), "{text}");
        }
        // Bitbucket on a server of a company wants no name, or that of the
        // person.
        let company = Address::parse("https://bitbucket.example.com/scm/KEY/app.git").unwrap();
        for none in [None, Some("")] {
            assert_eq!(header(&company, none, &token), format!("Bearer {token}"));
        }
        assert_eq!(header(&company, Some("nora"), &token), basic("nora"));
    }

    #[test]
    fn what_would_lead_git_elsewhere_is_not_inherited() {
        for name in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_PARAMETERS",
            "GIT_TRACE_CURL",
            "GIT_CURL_VERBOSE",
            "GIT_SSL_NO_VERIFY",
            "git_dir",
        ] {
            assert!(cleared(name), "{name}");
        }
        for name in ["GIT_CONFIG_GLOBAL", "GIT_SSL_CAINFO", "PATH", "GITHUB_X"] {
            assert!(!cleared(name), "{name}");
        }
    }

    #[test]
    fn ssh_never_waits_for_an_answer() {
        let a = Address::parse("git@git.example.com:nora/app").unwrap();
        let c = armed(Command::new("git"), &a, &Access::Own).unwrap();
        let command = c
            .get_envs()
            .find(|(k, _)| *k == "GIT_SSH_COMMAND")
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned());
        // PuTTY, if this computer uses it, has its own.
        if let Some(command) = command {
            assert!(command.ends_with(" -o BatchMode=yes"), "{command}");
        }
    }

    #[test]
    fn reads_where_git_is() {
        let mut now = Progress::of(Step::Asking);
        let mut lines = Lines::default();
        lines.add(b"remote: Counting objects:  12% (1/8)   \r", &mut now);
        assert_eq!((now.step, now.percent), (Step::Asking, Some(12)));
        lines.add(
            b"Receiving objects:  45% (9/20), 1.20 MiB | 3 MiB/s\r",
            &mut now,
        );
        assert_eq!((now.step, now.percent), (Step::Receiving, Some(45)));
        assert_eq!(now.received, Some((1 << 20) + (1 << 20) / 5));
        lines.add(b"Resolving deltas:  10% (1/10)\r", &mut now);
        assert_eq!(now.received, Some((1 << 20) + (1 << 20) / 5), "it came");
        lines.add(b"Updating files: 100% (20/20), done.\nfatal: no", &mut now);
        assert_eq!((now.step, now.percent), (Step::Writing, Some(100)));
        assert_eq!(now.received, None);
        assert_eq!(
            lines.end(),
            "Updating files: 100% (20/20), done.\nfatal: no"
        );
        now.step = Step::Sending;
        progress(b"Writing objects:  50% (1/2), 200 bytes", &mut now);
        assert_eq!((now.step, now.percent), (Step::Sending, Some(50)));
        progress(b"remote: Resolving deltas:  10% (1/10)", &mut now);
        assert_eq!((now.step, now.percent), (Step::Sending, Some(50)));
        assert_eq!(now.received, None, "it leaves");
    }

    /// It ended while what it had said before was still being told.
    #[cfg(unix)]
    #[test]
    fn what_git_says_last_is_told() {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "printf 'Receiving objects:  50%% (1/2), 1.00 MiB | 1.00 MiB/s\\r' >&2; sleep 0.2; \
             printf 'Receiving objects: 100%% (2/2), 3.00 MiB | 1.00 MiB/s, done.\\n' >&2",
        ]);
        let mut told = Vec::new();
        let on: OnProgress = &mut |now| {
            if now.received.is_some() && !told.contains(&now.received) {
                told.push(now.received);
                std::thread::sleep(Duration::from_millis(600));
            }
            true
        };
        let said = long_until(command, &Access::Own, Step::Asking, on, Until::End).unwrap();
        assert!(said.is_some_and(|said| said.ok));
        assert_eq!(told, [Some(1 << 20), Some(3 << 20)]);
    }

    #[test]
    fn reads_how_much_came() {
        for (line, bytes) in [
            (
                "Receiving objects: 100% (3/3), 512 bytes | 512.00 KiB/s, done.",
                Some(512),
            ),
            ("Receiving objects:   1% (3/300), 2.50 KiB", Some(2560)),
            (
                "Receiving objects:  45% (9/20), 1.02 GiB | 3 MiB/s",
                Some((1 << 30) + (2 << 30) / 100),
            ),
            ("Receiving objects:  45% (9/20)", None),
            ("Receiving objects:  45% (9/20), done.", None),
            ("Receiving objects:  45% (9/20), a lot", None),
            ("Receiving objects:  45% (9/20), 1.x MiB", None),
        ] {
            assert_eq!(received(line), bytes, "{line}");
        }
    }

    #[test]
    fn reads_why_a_host_said_no() {
        let url = "https://git.example.com/nora/app.git/";
        for (text, why) in [
            (
                format!("fatal: could not read Username for '{url}': terminal prompts disabled"),
                Fault::SignIn,
            ),
            (
                format!("fatal: unable to access '{url}': The requested URL returned error: 403"),
                Fault::Forbidden,
            ),
            (
                format!("fatal: unable to access '{url}': The requested URL returned error: 301"),
                Fault::Elsewhere,
            ),
            (
                format!("remote: Not Found\nfatal: repository '{url}' not found"),
                Fault::NotFound,
            ),
            (
                "ERROR: Repository not found.\nfatal: Could not read from remote repository."
                    .into(),
                Fault::NotFound,
            ),
            (
                "git@git.example.com: Permission denied (publickey).".into(),
                Fault::SshKey,
            ),
            (
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\n\
                 Host key verification failed.\nfatal: Could not read"
                    .into(),
                Fault::HostChanged,
            ),
            (
                "Host key verification failed.\nfatal: Could not read".into(),
                Fault::HostKey,
            ),
            (
                format!(
                    "fatal: unable to access '{url}': Could not resolve host: git.example.com\n"
                ),
                Fault::Network(format!(
                    "unable to access '{url}': Could not resolve host: git.example.com"
                )),
            ),
            (
                format!("fatal: {url}info/refs not valid: is this a git repository?"),
                Fault::Page,
            ),
            (
                format!(
                    "fatal: {url}info/refs not valid: could not determine hash algorithm; \
                     is this a git repository?"
                ),
                Fault::Page,
            ),
            ("error: one\nfatal: two\n".into(), Fault::Git("two".into())),
            (
                "error: RPC failed; curl 56 Recv failure: Connection was reset\n\
                 fatal: early EOF\nfatal: unpack-objects failed\n"
                    .into(),
                Fault::Network(
                    "error: RPC failed; curl 56 Recv failure: Connection was reset".into(),
                ),
            ),
            (
                "error: RPC failed; HTTP 500 curl 22 The requested URL returned error: 500\n\
                 fatal: the remote end hung up unexpectedly\n"
                    .into(),
                Fault::Git("the remote end hung up unexpectedly".into()),
            ),
            (
                "fatal: early EOF\nfatal: unpack-objects failed\n".into(),
                Fault::Git("early EOF".into()),
            ),
            (
                "remote: Total 4\nfatal: unpack-objects failed\n".into(),
                Fault::Git("unpack-objects failed".into()),
            ),
        ] {
            assert_eq!(fault(&text, &address()), why, "{text}");
        }
    }

    #[test]
    fn the_same_words_are_read_as_each_host_means_them() {
        let at = |text: &str, kind| Address::parse_as(text, kind).unwrap();
        let bitbucket = at("https://bitbucket.org/nora/app", None);
        let company = at("https://bitbucket.example.com/scm/KEY/app.git", None);
        let azure = at("https://dev.azure.com/nora/Web/_git/app", None);
        let older = at("https://nora.visualstudio.com/Web/_git/app", None);
        let server = at(
            "https://tfs.example.com/Work/Web/_git/app",
            Some(Kind::Azure),
        );
        let other = address();
        let all = [&bitbucket, &company, &azure, &older, &server, &other];
        let status = |n: u16| {
            format!("fatal: unable to access 'x': The requested URL returned error: {n}\n")
        };
        let read = |text: &str| all.map(|a| fault(text, a));
        use Fault::*;
        // An app password, that Bitbucket takes no more.
        let gone = [SignIn, NotFound, NotFound, NotFound, NotFound, NotFound];
        assert_eq!(read(&status(410)), gone);
        // The page where one signs in; elsewhere, the project moved.
        let sent = [Elsewhere, Elsewhere, SignIn, SignIn, Elsewhere, Elsewhere];
        assert_eq!(read(&status(302)), sent);
        for (text, why) in [
            (status(401), SignIn),
            (status(403), Forbidden),
            (status(404), NotFound),
            (status(429), Busy),
            (status(503), Busy),
            (
                "fatal: rate limited by 'https://git.example.com/nora/app.git/', \
                 please try again in 30 seconds\n"
                    .into(),
                Busy,
            ),
            // It may be the page of the network: the token can be good.
            (
                "fatal: x/info/refs not valid: is this a git repository?\n".into(),
                Page,
            ),
            (
                "remote: Public key authentication failed.\n\
                 fatal: Could not read from remote repository.\n"
                    .into(),
                SshKey,
            ),
            (
                "remote: TF401019: The Git repository with name or identifier app does not \
                 exist or you do not have permissions for the operation you are attempting.\n\
                 fatal: Could not read from remote repository.\n"
                    .into(),
                NotFound,
            ),
        ] {
            assert_eq!(read(&text), [(); 6].map(|()| why.clone()), "{text}");
        }
    }

    #[test]
    fn knows_what_git_writes_down_of_an_exchange() {
        for line in [
            "21:05:10.123456 pkt-line.c:85             packet:          git< version 2",
            "21:05:10.123456 pkt-line.c:80             packet:    ls-remote< 0000",
            "21:05:10.123456 pkt-line.c:80             packet:  upload-pack> 0000",
        ] {
            assert!(is_packet(line), "{line}");
        }
        for line in [
            "",
            "fatal: protocol error: bad packet: 1234",
            "warning: You appear to have cloned an empty repository.",
        ] {
            assert!(!is_packet(line), "{line}");
        }
    }

    #[test]
    fn reads_the_branches_of_a_host() {
        let (one, two) = ("1".repeat(40), "2".repeat(40));
        let text = format!(
            "ref: refs/heads/dev\tHEAD\n{two}\tHEAD\n{two}\trefs/heads/dev\n\
             {one}\trefs/heads/main\n{one}\trefs/x/refs/heads/no\n"
        );
        let r = read_list(&text, &address()).unwrap();
        assert_eq!(r.default, "dev");
        assert_eq!(r.branches, ["dev", "main"]);
        assert_eq!(r.commit("main"), Some(one.as_str()));
        // A host that does not say which is the first one.
        let text = format!("{two}\tHEAD\n{one}\trefs/heads/a\n{two}\trefs/heads/b\n");
        assert_eq!(read_list(&text, &address()).unwrap().default, "b");
        assert_eq!(read_list("", &address()), None);
    }
}
