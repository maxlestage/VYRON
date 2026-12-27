//! A wall around what the agent runs.
//!
//! A copy of the project keeps the project safe, not the rest of the
//! computer: a command started there reads what the person reads. Behind a
//! [`Wall`], it writes only in the copy and in two folders of its own, reads
//! the programs of the system but none of the files of the person, and
//! reaches no network but one of its own, where it is alone.
//!
//! The system holds the wall, not VYRON: a program put behind it cannot take
//! it down, nor can what it starts. VYRON starts itself again with [`FLAG`];
//! that small program puts up the wall around itself, then becomes the one
//! that was asked for ([`instead`]). Where a part that matters cannot be put
//! up, nothing runs.
//!
//! Linux has one from its version 6.2, and macOS has one ([`possible`] tells).
//! Windows waits for its own.
//! docs/security/sandboxing.md says what it stops, and what it does not.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod tools;
#[cfg(windows)]
mod windows;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What the program of VYRON is started with to put up a wall.
pub const FLAG: &str = "--behind-a-wall";

/// The code of a program that could not be put behind the wall: it did not
/// run.
pub const NOT_RUN: u8 = 126;

/// The variables that lead to what is outside: the agent of SSH, the desktop,
/// the settings of the person.
const LEADS_OUT: &[&str] = &[
    "DBUS_SESSION_BUS_ADDRESS",
    "DISPLAY",
    "GPG_AGENT_INFO",
    "KRB5CCNAME",
    "SSH_AGENT_PID",
    "SSH_AUTH_SOCK",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_STATE_HOME",
];

/// Why this computer has no wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lack {
    /// VYRON does not know how to put one up on this system yet.
    System,
    /// This version of it has none, or it is turned off.
    Kernel,
}

/// Whether a wall can be put up here.
pub fn possible() -> Result<(), Lack> {
    #[cfg(target_os = "linux")]
    let there = linux::possible();
    #[cfg(target_os = "macos")]
    let there = macos::possible();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return if there { Ok(()) } else { Err(Lack::Kernel) };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Err(Lack::System)
}

/// The network a program sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Its own: what it starts can talk to each other, and to nobody else.
    /// Where the system refuses it one, none at all.
    Own,
    /// That of the computer, allowed by the person: the Internet, and the
    /// servers that run here.
    Computer,
}

/// What a program finds behind the wall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wall {
    temp: PathBuf,
    write: Vec<PathBuf>,
    read: Vec<PathBuf>,
    network: Network,
    env: Vec<(OsString, Option<OsString>)>,
}

/// Where the person keeps what a program needs: the folder of the person, and
/// the variables of VYRON.
pub struct Person<'a> {
    /// Their folder.
    pub home: &'a Path,
    /// A variable of the environment.
    pub var: &'a dyn Fn(&str) -> Option<OsString>,
}

impl Wall {
    /// A wall around `copy`, whose programs get `own` for what they keep
    /// aside: a home and a temporary folder, made here.
    pub fn around(
        copy: &Path,
        own: &Path,
        person: &Person,
        network: Network,
    ) -> std::io::Result<Wall> {
        let (home, temp) = (own.join("home"), own.join("tmp"));
        std::fs::create_dir_all(&home)?;
        std::fs::create_dir_all(&temp)?;
        #[cfg(windows)]
        let (home, temp) = (windows::plain(&home), windows::plain(&temp));
        let mut env = vec![("HOME".into(), Some(home.clone().into()))];
        for name in ["TMPDIR", "TMP", "TEMP"] {
            env.push((name.into(), Some(temp.clone().into())));
        }
        // The same folders, by the names Windows gives them.
        #[cfg(windows)]
        for name in ["USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
            env.push((name.into(), Some(home.clone().into())));
        }
        env.extend(LEADS_OUT.iter().map(|name| ((*name).into(), None)));
        let found = tools::of(person, network);
        env.extend(found.env.into_iter().map(|(n, v)| (n.into(), Some(v))));
        Ok(Wall {
            write: vec![copy.to_path_buf(), home, temp.clone()],
            temp,
            read: found.folders,
            network,
            env,
        })
    }

    /// The temporary folder of the program, which it can write in.
    pub fn temp(&self) -> &Path {
        &self.temp
    }

    /// The variables to change for the program.
    pub fn env(&self) -> &[(OsString, Option<OsString>)] {
        &self.env
    }

    /// What to put before a program and its arguments, `vyron` being the
    /// program of VYRON, to run it behind the wall.
    pub fn before(&self, vyron: &Path) -> Vec<OsString> {
        let mut line: Vec<OsString> = vec![vyron.into(), FLAG.into()];
        if self.network == Network::Computer {
            line.push("--network".into());
        }
        for (flag, folders) in [("--write", &self.write), ("--read", &self.read)] {
            for folder in folders {
                line.push(flag.into());
                line.push(folder.into());
            }
        }
        line.push("--".into());
        line
    }
}

/// What [`Wall::before`] wrote, read by the program that puts up the wall.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    write: Vec<PathBuf>,
    read: Vec<PathBuf>,
    network: Network,
    program: OsString,
    args: Vec<OsString>,
}

impl Asked {
    /// None when it is not understood: nothing is run then, rather than with
    /// less of a wall.
    fn read(mut args: impl Iterator<Item = OsString>) -> Option<Asked> {
        let (mut write, mut read, mut network) = (Vec::new(), Vec::new(), Network::Own);
        loop {
            match args.next()?.to_str()? {
                "--write" => write.push(args.next()?.into()),
                "--read" => read.push(args.next()?.into()),
                "--network" => network = Network::Computer,
                "--" => break,
                _ => return None,
            }
        }
        Some(Asked {
            write,
            read,
            network,
            program: args.next()?,
            args: args.collect(),
        })
    }
}

/// To be called first by the program of VYRON, with its arguments: when it
/// was started to put up a wall, it does it and becomes the program asked
/// for. It comes back with a code only when that failed and nothing ran, or on
/// Windows, where the program is over.
///
/// The program must have no other thread yet: the wall is put around one.
pub fn instead(mut args: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    if args.next()? != OsStr::new(FLAG) {
        return None;
    }
    let why = match Asked::read(args).map(become_it) {
        Some(Ok(code)) => return Some(code),
        Some(Err(why)) => why,
        None => "what was asked is not understood".to_owned(),
    };
    eprintln!("VYRON could not put up the wall: {why}. Nothing was run.");
    Some(ExitCode::from(NOT_RUN))
}

#[cfg(target_os = "linux")]
fn become_it(asked: Asked) -> Result<ExitCode, String> {
    Err(linux::become_it(&asked))
}

#[cfg(target_os = "macos")]
fn become_it(asked: Asked) -> Result<ExitCode, String> {
    Err(macos::become_it(&asked))
}

/// Here, the program runs beside this one, which ends as it does.
#[cfg(windows)]
fn become_it(asked: Asked) -> Result<ExitCode, String> {
    windows::run(&asked)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn become_it(_: Asked) -> Result<ExitCode, String> {
    Err("this system has none yet".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_is_read_as_it_was_written() {
        let wall = Wall {
            temp: "/own/tmp".into(),
            write: vec!["/copy of it".into(), "/own/home".into()],
            read: vec!["--".into(), "/usr".into()],
            network: Network::Computer,
            env: Vec::new(),
        };
        let mut line = wall.before(Path::new("/opt/vyron"));
        assert_eq!(line[0], "/opt/vyron");
        assert_eq!(line[1], FLAG);
        line.extend(["/bin/sh".into(), "-c".into(), "--write /".into()]);
        let asked = Asked::read(line.into_iter().skip(2)).unwrap();
        assert_eq!(asked.write, wall.write);
        assert_eq!(asked.read, wall.read);
        assert_eq!(asked.network, Network::Computer);
        assert_eq!(asked.program, "/bin/sh");
        assert_eq!(asked.args, ["-c", "--write /"]);
    }

    #[test]
    fn what_is_not_understood_runs_nothing() {
        let read = |line: &[&str]| Asked::read(line.iter().map(OsString::from));
        assert_eq!(read(&[]), None);
        assert_eq!(read(&["--write", "/a"]), None);
        assert_eq!(read(&["--write", "/a", "--"]), None);
        assert_eq!(read(&["--wirte", "/a", "--", "true"]), None);
        assert!(read(&["--", "true"]).is_some());
        // Any other start of VYRON is not for it.
        assert!(instead(["project".into()].into_iter()).is_none());
        assert!(instead(std::iter::empty()).is_none());
    }

    #[test]
    fn the_folders_and_the_variables_of_the_person_stay_outside() {
        let own = std::env::temp_dir().join(format!("vyron-sandbox-{}", std::process::id()));
        let none = |_: &str| None;
        let person = Person {
            home: Path::new("/home/nora"),
            var: &none,
        };
        let wall = Wall::around(Path::new("/copy"), &own, &person, Network::Own).unwrap();
        let of = |name: &str| wall.env().iter().find(|(n, _)| n == name).unwrap();
        assert_eq!(of("HOME").1, Some(own.join("home").into()));
        assert_eq!(of("TMPDIR").1, Some(own.join("tmp").into()));
        assert_eq!(of("SSH_AUTH_SOCK").1, None);
        assert!(own.join("home").is_dir() && own.join("tmp").is_dir());
        assert!(
            !wall
                .read
                .iter()
                .any(|p| Path::new("/home/nora").starts_with(p))
        );
        assert!(!wall.read.iter().any(|p| Path::new("/proc").starts_with(p)));
        std::fs::remove_dir_all(own).unwrap();
    }
}
