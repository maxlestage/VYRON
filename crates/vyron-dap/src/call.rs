//! A debugger that does not speak on its standard streams: Delve speaks on a
//! connection. It is not asked to listen, for whoever would reach it first
//! could have it run anything: VYRON listens, for one connection only, and
//! Delve calls it.
//!
//! What VYRON says then may be secret, as the arguments of the program: it
//! must be Delve that called, not another program that was faster. On Unix,
//! the meeting place is a file in a folder that only the person can enter.
//! On Windows, where Rust has no such thing, it is a port of the computer
//! itself, and the system says which program holds the other end.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(unix)]
type Listener = std::os::unix::net::UnixListener;
#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;
#[cfg(not(unix))]
type Listener = std::net::TcpListener;
#[cfg(not(unix))]
type Stream = std::net::TcpStream;

/// How long the debugger may take to call. The first request runs out of
/// time before, which is told to the person, and ends the session.
const WITHIN: Duration = Duration::from_secs(90);

/// Where VYRON waits for the call of a debugger.
pub(crate) struct Line {
    listener: Listener,
    /// Holds the meeting place, and goes with it.
    #[cfg(unix)]
    folder: crate::folder::Folder,
}

/// The longest path of a meeting place: the system refuses those of more than
/// 103 bytes on macOS, 107 on Linux.
#[cfg(unix)]
const LONGEST: usize = 100;

/// A folder for the meeting place: in `top`, or in the common one, that
/// nobody else can enter either, when its path would be too long.
#[cfg(unix)]
fn meeting_place(top: &std::path::Path) -> std::io::Result<crate::folder::Folder> {
    let folder = crate::folder::Folder::new_in(top)?;
    if folder.path().join("d").as_os_str().len() <= LONGEST {
        return Ok(folder);
    }
    crate::folder::Folder::new_in(std::path::Path::new("/tmp"))
}

/// What the debugger writes, and where to write to it.
pub(crate) type Ends = (Box<dyn Read + Send>, Box<dyn Write + Send>);

impl Line {
    /// Opens a line, on which nobody is yet.
    pub fn open() -> std::io::Result<Line> {
        #[cfg(unix)]
        let line = {
            let folder = meeting_place(&std::env::temp_dir())?;
            Line {
                listener: Listener::bind(folder.path().join("d"))?,
                folder,
            }
        };
        #[cfg(not(unix))]
        let line = Line {
            listener: Listener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?,
        };
        // Waited for by looking: the session may end meanwhile.
        line.listener.set_nonblocking(true)?;
        Ok(line)
    }

    /// The argument that tells Delve where to call.
    pub fn argument(&self) -> std::io::Result<std::ffi::OsString> {
        let mut argument = std::ffi::OsString::from("--client-addr=");
        #[cfg(unix)]
        {
            argument.push("unix:");
            argument.push(self.folder.path().join("d"));
        }
        #[cfg(not(unix))]
        argument.push(self.listener.local_addr()?.to_string());
        Ok(argument)
    }

    /// Waits for the call of the program `pid`; an error when it does not
    /// come in time, or no longer can: `over` becomes true. Nobody can call
    /// after.
    pub fn wait(self, pid: u32, over: &AtomicBool) -> std::io::Result<Ends> {
        let until = Instant::now() + WITHIN;
        while !over.load(Ordering::Relaxed) {
            match self.listener.accept() {
                Ok((stream, _)) if is_of(&stream, pid) => {
                    stream.set_nonblocking(false)?;
                    return Ok((Box::new(stream.try_clone()?), Box::new(stream)));
                }
                // Another program: it is hung up on, and the wait goes on.
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
            if Instant::now() >= until {
                break;
            }
        }
        Err(std::io::ErrorKind::TimedOut.into())
    }
}

/// Whether the other end is held by the program `pid`. Only the person can
/// enter the folder of the meeting place: it is.
#[cfg(unix)]
fn is_of(_: &Stream, _: u32) -> bool {
    true
}

/// The same, on a port: the system is asked who holds the other end. When it
/// does not say, nothing is told to that program.
#[cfg(not(unix))]
fn is_of(stream: &Stream, pid: u32) -> bool {
    use std::process::{Command, Stdio};
    use vyron_core::process::{no_window, which};
    let (Ok(here), Ok(there)) = (stream.local_addr(), stream.peer_addr()) else {
        return false;
    };
    let Some(netstat) = which("netstat") else {
        return false;
    };
    let said = no_window(&mut Command::new(netstat))
        .args(["-a", "-n", "-o", "-p", "TCP"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    said.is_ok_and(|out| {
        let table = String::from_utf8_lossy(&out.stdout);
        holder(&table, &there.to_string(), &here.to_string()) == Some(pid)
    })
}

/// The program that holds the end `from` of the connection to `to`, in the
/// table of `netstat -ano`: `TCP 127.0.0.1:50123 127.0.0.1:50100 ESTABLISHED
/// 1234`. The word of the state is in the language of the system.
#[cfg(any(not(unix), test))]
fn holder(table: &str, from: &str, to: &str) -> Option<u32> {
    table.lines().find_map(|line| {
        let mut words = line.split_whitespace().skip(1);
        if words.next() != Some(from) || words.next() != Some(to) {
            return None;
        }
        words.last()?.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_at_the_other_end_is_known() {
        let table = "\r\nConnexions actives\r\n\r\n  Proto  Adresse locale         Adresse distante       État\r\n  TCP    127.0.0.1:50100        0.0.0.0:0              LISTENING       77\r\n  TCP    127.0.0.1:50100        127.0.0.1:50123        ESTABLISHED     77\r\n  TCP    127.0.0.1:50123        127.0.0.1:50100        EN ATTENTE      1234\r\n";
        let (here, there) = ("127.0.0.1:50100", "127.0.0.1:50123");
        assert_eq!(holder(table, there, here), Some(1234));
        assert_eq!(holder(table, here, there), Some(77));
        assert_eq!(holder(table, "127.0.0.1:5012", here), None);
        assert_eq!(holder("", there, here), None);
    }

    #[test]
    fn nobody_waits_for_a_debugger_that_left() {
        let start = Instant::now();
        let line = Line::open().unwrap();
        #[cfg(unix)]
        let place = line.folder.path().to_path_buf();
        assert!(line.wait(0, &AtomicBool::new(true)).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
        #[cfg(unix)]
        assert!(!place.exists());
    }

    /// The system refuses a meeting place whose path is long.
    #[cfg(unix)]
    #[test]
    fn temporary_files_far_away_do_not_stop_the_debugger() {
        let top = crate::folder::Folder::new().unwrap();
        let far = top.path().join("far-".repeat(30));
        std::fs::create_dir(&far).unwrap();
        let folder = meeting_place(&far).unwrap();
        assert!(Listener::bind(folder.path().join("d")).is_ok());
        assert_eq!(std::fs::read_dir(&far).unwrap().count(), 0);
        let near = meeting_place(std::path::Path::new("/tmp")).unwrap();
        assert!(near.path().starts_with("/tmp"));
    }

    /// Only one connection is taken; the place is closed after it.
    #[cfg(unix)]
    #[test]
    fn the_debugger_calls_once() {
        let line = Line::open().unwrap();
        let argument = line.argument().unwrap().into_string().unwrap();
        let place = argument.strip_prefix("--client-addr=unix:").unwrap();
        let mut debugger = Stream::connect(place).unwrap();
        let (mut said, mut to_say) = line.wait(0, &AtomicBool::new(false)).unwrap();
        assert!(Stream::connect(place).is_err());
        debugger.write_all(b"one").unwrap();
        let mut read = [0; 3];
        said.read_exact(&mut read).unwrap();
        assert_eq!(&read, b"one");
        to_say.write_all(b"two").unwrap();
        debugger.read_exact(&mut read).unwrap();
        assert_eq!(&read, b"two");
    }
}
