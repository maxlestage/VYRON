//! The connection: the `ssh` of the system, started for one use.

use crate::address::Address;
use crate::ask::Door;
use crate::wire::{Fault, PATIENCE, Wire};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use vyron_core::process::{self, Tie};

/// How long `ssh` has to leave once nothing more is asked.
const GRACE: Duration = Duration::from_secs(1);
/// How long its last words are waited for, once it is gone.
const LAST_WORDS: Duration = Duration::from_millis(500);
/// The lines kept of what it says, and how long one can be.
const KEPT: usize = 40;
const LONGEST: u64 = 2_000;

/// What VYRON decides whatever the settings of the person say: nothing of
/// this computer is lent to the other one, nothing runs but what is asked for,
/// and a connection nobody answers on ends in fifteen seconds.
const OPTIONS: [&str; 13] = [
    // An `ssh` that does not know one of these goes on.
    "IgnoreUnknown=StdinNull,ForkAfterAuthentication",
    "StdinNull=no",
    "ForkAfterAuthentication=no",
    // The welcome of the other computer is not a reason.
    "LogLevel=ERROR",
    // A shared connection does not exist on Windows, and its socket fails
    // when its path is long.
    "ControlMaster=no",
    "ControlPath=none",
    "RemoteCommand=none",
    "PermitLocalCommand=no",
    "ClearAllForwardings=yes",
    "Tunnel=no",
    "ServerAliveInterval=5",
    "ServerAliveCountMax=2",
    // What is typed or pasted in a terminal is all for the other computer:
    // `~.` would cut the connection, and `~C` open a way through it.
    "EscapeChar=none",
];

/// What asks for the files of the other computer.
const FILES: &[&str] = &["sftp"];

/// The `ssh` of the system.
#[derive(Debug, Clone)]
pub struct Ssh {
    program: PathBuf,
    /// Other settings than those of the person: for the tests.
    settings: Option<PathBuf>,
    /// What it is given to ask the person.
    variables: Vec<(OsString, OsString)>,
    /// Whether a question is in front of them.
    held: Option<Arc<AtomicBool>>,
}

/// Why there is no connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// `ssh` could not be started: why.
    NotStarted(String),
    /// The computer is not known, and nobody said it was the right one.
    NotKnown,
    /// It does not show the key it had: another computer, or the same one
    /// installed again.
    AnotherKey,
    /// The account, the key or the password is refused.
    Refused,
    /// No computer has this name.
    NoSuchHost,
    /// Nothing answers there.
    Silent,
    /// The connection works, and the account has no SFTP.
    NoFiles,
    /// The connection works, and the account runs no command.
    NoCommands,
    /// It was told to stop.
    Stopped,
    /// Something else: the last words of `ssh`.
    Other(String),
}

/// Why `ssh` ended, from what it said. It always speaks English.
fn why(said: &str) -> Why {
    let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
    // The first one says it all: a key that changed is also not verified.
    if has(&[
        "REMOTE HOST IDENTIFICATION HAS CHANGED",
        "differs from the key",
    ]) {
        Why::AnotherKey
    } else if has(&["Host key verification failed", "host key is known for"]) {
        Why::NotKnown
    } else if has(&["Permission denied", "Too many authentication failures"]) {
        Why::Refused
    } else if has(&["Could not resolve hostname", "Name or service not known"]) {
        Why::NoSuchHost
    } else if has(&[
        "Connection refused",
        "Connection timed out",
        "Operation timed out",
        "No route to host",
        "Network is unreachable",
        "Host is down",
        "not responding",
    ]) {
        Why::Silent
    } else if has(&["subsystem request failed"]) {
        Why::NoFiles
    } else {
        Why::Other(said.lines().last().unwrap_or_default().trim().to_owned())
    }
}

/// The last lines `ssh` said, on its error output.
#[derive(Debug, Clone, Default)]
struct Said(Arc<Mutex<(VecDeque<String>, bool)>>);

impl Said {
    /// Reads until the end, on a thread.
    fn listen(from: impl Read + Send + 'static) -> Said {
        let said = Said::default();
        let kept = said.clone();
        let thread = std::thread::Builder::new().name("vyron-ssh-said".into());
        let spawned = thread.spawn(move || {
            let mut from = BufReader::new(from);
            loop {
                let mut line = Vec::new();
                match from.by_ref().take(LONGEST).read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&line);
                        let shown = line.chars().filter(|c| !c.is_control());
                        let mut kept = kept.0.lock().unwrap_or_else(PoisonError::into_inner);
                        if kept.0.len() == KEPT {
                            kept.0.pop_front();
                        }
                        kept.0.push_back(shown.collect());
                    }
                }
            }
            kept.0.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        });
        if spawned.is_err() {
            said.0.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        }
        said
    }

    /// All of it, once `ssh` is gone.
    fn all(&self) -> String {
        let until = Instant::now() + LAST_WORDS;
        loop {
            let said = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if said.1 || Instant::now() >= until {
                return said.0.iter().cloned().collect::<Vec<_>>().join("\n");
            }
            drop(said);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A connection, for as long as it is kept. `ssh` leaves by itself once its
/// [`Wire`] is gone.
#[derive(Debug)]
pub struct Link {
    /// Both until it is let go of.
    running: Option<(Child, Tie)>,
    said: Said,
}

impl Link {
    /// Why it ended: to ask once the files say it did.
    pub fn why(&mut self) -> Why {
        self.leave(GRACE);
        why(&self.said.all())
    }

    /// Whether `ssh` is gone: it leaves by itself when the other computer
    /// does not answer any more.
    pub fn is_over(&mut self) -> bool {
        match &mut self.running {
            Some((child, _)) => !matches!(child.try_wait(), Ok(None)),
            None => true,
        }
    }

    /// Ends it now, with what it asks the person.
    pub fn stop(&mut self) {
        self.leave(Duration::ZERO);
    }

    fn leave(&mut self, grace: Duration) {
        if let Some((child, tie)) = self.running.take() {
            process::let_go(child, tie, grace);
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.leave(GRACE);
    }
}

impl Ssh {
    /// The `ssh` of the system, when there is one.
    pub fn found() -> Option<Ssh> {
        process::find("ssh").map(Ssh::at)
    }

    /// This one.
    pub fn at(program: PathBuf) -> Ssh {
        Ssh {
            program,
            settings: None,
            variables: Vec::new(),
            held: None,
        }
    }

    /// With this file of settings, and not that of the person.
    pub fn with_settings(mut self, file: PathBuf) -> Ssh {
        self.settings = Some(file);
        self
    }

    /// With this variable: how it asks the person.
    pub fn with_variable(mut self, name: &str, value: impl Into<OsString>) -> Ssh {
        self.variables.push((name.into(), value.into()));
        self
    }

    /// Its questions go to this door, by this program, started again for each
    /// ([`ask::instead`](crate::ask::instead)).
    pub fn asking(self, door: &Door, program: PathBuf) -> Ssh {
        let (name, place) = door.variable();
        let held = Some(door.held());
        let ssh = Ssh { held, ..self }
            .with_variable(name, place)
            .with_variable("SSH_ASKPASS", program)
            .with_variable("SSH_ASKPASS_REQUIRE", "force");
        // Before 8.4, `ssh` asks a program only when there is a screen.
        match std::env::var_os("DISPLAY") {
            None if cfg!(unix) => ssh.with_variable("DISPLAY", ":0"),
            _ => ssh,
        }
    }

    /// Which `ssh` it is.
    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    /// What it is started with: how it asks the person, and where what their
    /// settings start is looked for.
    pub(crate) fn variables(&self) -> impl Iterator<Item = (OsString, OsString)> {
        let path = process::wide_path().map(|path| ("PATH".into(), path));
        self.variables.iter().cloned().chain(path)
    }

    /// The arguments for this use of this computer: `asks` comes after its
    /// name, and is never something that came from elsewhere.
    fn arguments(&self, address: &Address, asks: &[&'static str]) -> Vec<OsString> {
        let mut all = self.options(address, "-T");
        if asks == FILES {
            all.push("-s".into());
        }
        // Nothing after this is an option, whatever it looks like.
        all.extend(["--", address.host()].map(OsString::from));
        all.extend(asks.iter().map(OsString::from));
        all
    }

    /// The options of every use, with a terminal there (`-t`) or not (`-T`).
    pub(crate) fn options(&self, address: &Address, terminal: &'static str) -> Vec<OsString> {
        let mut all: Vec<OsString> = Vec::new();
        if let Some(file) = &self.settings {
            all.extend(["-F".into(), file.into()]);
        }
        // No agent and no screen of this computer there.
        all.extend([terminal, "-a", "-x"].map(OsString::from));
        for option in OPTIONS {
            all.extend(["-o".into(), option.into()]);
        }
        if self.variables.is_empty() {
            // Nobody to ask: it says no at once, and waits for no terminal.
            all.extend(["-o".into(), "BatchMode=yes".into()]);
        }
        if let Some(port) = address.port() {
            all.extend(["-p".into(), port.to_string().into()]);
        }
        if let Some(user) = address.user() {
            all.extend(["-l".into(), user.into()]);
        }
        all
    }

    /// Connects to the files of this computer. Until the answer comes, `ssh`
    /// may ask the person.
    pub fn files(&self, address: &Address, stop: &AtomicBool) -> Result<(Wire, Link), Why> {
        let (read, write, mut link) = self.start(address, FILES)?;
        match Wire::greet(read, write, PATIENCE, self.held.as_deref(), stop) {
            Ok(wire) => Ok((wire, link)),
            Err(Fault::Stopped) => {
                link.stop();
                Err(Why::Stopped)
            }
            Err(Fault::Lost) => Err(link.why()),
            // It answers, and not as a server of files does.
            Err(_) => match link.why() {
                Why::Other(words) if words.is_empty() => Err(Why::NoFiles),
                other => Err(other),
            },
        }
    }

    /// Starts `ssh` for this use: what it gives, what it takes, and itself.
    pub(crate) fn start(
        &self,
        address: &Address,
        asks: &[&'static str],
    ) -> Result<(ChildStdout, ChildStdin, Link), Why> {
        let mut command = Command::new(&self.program);
        command
            .args(self.arguments(address, asks))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .envs(self.variables());
        process::no_window(&mut command);
        let started = process::start(&mut command);
        let (mut child, tie) = started.map_err(|e| Why::NotStarted(e.to_string()))?;
        let ends = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let mut link = Link {
            running: Some((child, tie)),
            said: Said::default(),
        };
        let (Some(write), Some(read), Some(said)) = ends else {
            return Err(Why::NotStarted("no pipe".into()));
        };
        link.said = Said::listen(said);
        Ok((read, write, link))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(ssh: &Ssh, address: &str) -> Vec<String> {
        let all = ssh.arguments(&Address::read(address).unwrap(), FILES);
        all.into_iter().map(|a| a.into_string().unwrap()).collect()
    }

    #[test]
    fn nothing_of_this_computer_is_lent() {
        let ssh = Ssh::at("ssh".into());
        let all = arguments(&ssh, "nora@workshop:2222/srv");
        for wanted in ["-T", "-a", "-x", "ClearAllForwardings=yes", "Tunnel=no"] {
            assert!(all.iter().any(|a| a == wanted), "{wanted}: {all:?}");
        }
        // The computer is after the options, and the folder is never there:
        // it is asked for through the files.
        let end = all.iter().position(|a| a == "--").unwrap();
        assert_eq!(all[end + 1..], ["workshop", "sftp"]);
        assert!(!all.iter().any(|a| a.contains("/srv")));
        let at = |name: &str| all.iter().position(|a| a == name).unwrap();
        assert_eq!(all[at("-p") + 1], "2222");
        assert_eq!(all[at("-l") + 1], "nora");
    }

    #[test]
    fn it_never_waits_for_a_terminal() {
        let alone = Ssh::at("ssh".into());
        assert!(arguments(&alone, "workshop").contains(&"BatchMode=yes".to_owned()));
        let asks = alone.with_variable("SSH_ASKPASS", "vyron");
        assert!(!arguments(&asks, "workshop").contains(&"BatchMode=yes".to_owned()));
    }

    #[test]
    fn what_ssh_says_is_understood() {
        for (said, reason) in [
            (
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.",
                Why::AnotherKey,
            ),
            (
                "No ED25519 host key is known for workshop and you have requested strict checking.\nHost key verification failed.",
                Why::NotKnown,
            ),
            (
                "nora@workshop: Permission denied (publickey).",
                Why::Refused,
            ),
            (
                "ssh: Could not resolve hostname nowhere: Name or service not known",
                Why::NoSuchHost,
            ),
            (
                "ssh: connect to host workshop port 22: Connection refused",
                Why::Silent,
            ),
            ("Timeout, server workshop not responding.", Why::Silent),
            ("subsystem request failed on channel 0", Why::NoFiles),
            (
                "first\nBad configuration option: x\n",
                Why::Other("Bad configuration option: x".into()),
            ),
            ("", Why::Other(String::new())),
        ] {
            assert_eq!(why(said), reason, "{said}");
        }
    }

    #[test]
    fn a_program_that_is_not_there_says_so() {
        let nowhere = std::env::temp_dir().join("vyron-no-such-ssh");
        let address = Address::read("workshop").unwrap();
        let tried = Ssh::at(nowhere).files(&address, &AtomicBool::new(false));
        assert!(matches!(tried.err(), Some(Why::NotStarted(_))));
    }
}
