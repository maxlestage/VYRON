//! A wall around what the agent runs, and around a build.
//!
//! A copy of the project keeps the project safe, not the rest of the
//! computer: a command started there reads what the person reads. Behind a
//! [`Wall`], it writes only in the copy and in two folders of its own, reads
//! the programs of the system but none of the files of the person, and
//! reaches no network but one of its own, where it is alone.
//!
//! A build works in the project itself ([`Wall::in_project`]): it reads it,
//! but for the files kept from it, and writes only in the folders it was
//! given.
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

/// The variables a build is given of those of VYRON: how the person writes,
/// where the programs are, how a compiler is set. Any other may be a key,
/// whatever its name is.
const GIVEN: &[&str] = &[
    "AR",
    "CC",
    "CFLAGS",
    "CI",
    "CLICOLOR",
    "COLORTERM",
    "CPPFLAGS",
    "CXX",
    "CXXFLAGS",
    "DEVELOPER_DIR",
    "GOFLAGS",
    "JAVA_HOME",
    "LANG",
    "LANGUAGE",
    "LD_LIBRARY_PATH",
    "LDFLAGS",
    "LOGNAME",
    "MACOSX_DEPLOYMENT_TARGET",
    "NO_COLOR",
    "PATH",
    "PKG_CONFIG_PATH",
    "RUSTFLAGS",
    "SDKROOT",
    "SHELL",
    "SOURCE_DATE_EPOCH",
    "TERM",
    "TZ",
    "USER",
];

/// Those that lead to the Internet, given with it.
const PROXIES: &[&str] = &["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY"];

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
    /// Files and folders of those that stay closed. One in a folder it writes
    /// in does not: what is there is its own.
    hide: Vec<PathBuf>,
    network: Network,
    env: Vec<(OsString, Option<OsString>)>,
}

/// A project a build works in, where it is.
pub struct Project<'a> {
    /// Its folder, by its real path.
    pub root: &'a Path,
    /// The folders of it the build writes in: they are there, and none of
    /// them is reached through a link.
    pub writes: Vec<PathBuf>,
    /// The files kept from it.
    pub hides: Vec<PathBuf>,
    /// The names of the variables of VYRON.
    pub variables: Vec<OsString>,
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
        let mut wall = Wall::alone(own, person, network)?;
        wall.write.insert(0, real(copy)?);
        Ok(wall)
    }

    /// A wall around a build of `project`, whose programs get `own` as in
    /// [`Wall::around`]. It is given none of the variables of VYRON but those
    /// a compiler needs.
    pub fn in_project(
        project: Project,
        own: &Path,
        person: &Person,
        network: Network,
    ) -> std::io::Result<Wall> {
        let mut wall = Wall::alone(own, person, network)?;
        wall.read.push(project.root.to_path_buf());
        wall.read.extend(tools::above(project.root));
        wall.write.splice(0..0, project.writes);
        wall.hide = project.hides;
        let closed = |name: &OsString| {
            let value = name.to_str().and_then(person.var);
            !is_given(name, value.as_deref(), network) && !wall.env.iter().any(|(n, _)| n == name)
        };
        let closed: Vec<OsString> = project.variables.into_iter().filter(closed).collect();
        wall.env.extend(closed.into_iter().map(|name| (name, None)));
        Ok(wall)
    }

    /// What any program behind a wall has.
    fn alone(own: &Path, person: &Person, network: Network) -> std::io::Result<Wall> {
        let (home, temp) = (own.join("home"), own.join("tmp"));
        std::fs::create_dir_all(&home)?;
        std::fs::create_dir_all(&temp)?;
        let (home, temp) = (real(&home)?, real(&temp)?);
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
            write: vec![home, temp.clone()],
            temp,
            read: found.folders,
            hide: Vec::new(),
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
        let lists = [
            ("--write", &self.write),
            ("--read", &self.read),
            ("--hide", &self.hide),
        ];
        for (flag, folders) in lists {
            for folder in folders {
                line.push(flag.into());
                line.push(folder.into());
            }
        }
        line.push("--".into());
        line
    }
}

/// A folder by the path the system knows it by: what puts up the wall gives
/// nothing to write in that is reached through a link.
fn real(folder: &Path) -> std::io::Result<PathBuf> {
    let folder = folder.canonicalize()?;
    #[cfg(windows)]
    let folder = windows::plain(&folder);
    Ok(folder)
}

/// Whether a build is given this variable of VYRON.
fn is_given(name: &OsStr, value: Option<&OsStr>, network: Network) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    // A password is written in the address of some.
    let open = |value: &OsStr| !value.to_string_lossy().contains('@');
    GIVEN.contains(&name)
        || name.starts_with("LC_")
        || (network == Network::Computer
            && (tools::CERTIFICATES.contains(&name)
                || PROXIES.contains(&&*name.to_ascii_uppercase()) && value.is_some_and(open)))
}

/// What [`Wall::before`] wrote, read by the program that puts up the wall.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    write: Vec<PathBuf>,
    read: Vec<PathBuf>,
    hide: Vec<PathBuf>,
    network: Network,
    program: OsString,
    args: Vec<OsString>,
}

impl Asked {
    /// None when it is not understood: nothing is run then, rather than with
    /// less of a wall.
    fn read(mut args: impl Iterator<Item = OsString>) -> Option<Asked> {
        let (mut write, mut read, mut hide) = (Vec::new(), Vec::new(), Vec::new());
        let mut network = Network::Own;
        loop {
            match args.next()?.to_str()? {
                "--write" => write.push(args.next()?.into()),
                "--read" => read.push(args.next()?.into()),
                "--hide" => hide.push(args.next()?.into()),
                "--network" => network = Network::Computer,
                "--" => break,
                _ => return None,
            }
        }
        Some(Asked {
            write,
            read,
            hide,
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
            hide: vec!["/copy of it/.env".into()],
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
        assert_eq!(asked.hide, wall.hide);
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
        let copy = std::env::temp_dir();
        let wall = Wall::around(&copy, &own, &person, Network::Own).unwrap();
        let own = own.canonicalize().unwrap();
        // Its programs are given the short form, that `cmd` can go to.
        #[cfg(windows)]
        let own = windows::plain(&own);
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
