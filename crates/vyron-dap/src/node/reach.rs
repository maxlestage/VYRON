//! Reaching a program that Node already runs: it is asked to open its
//! inspector, which it does not do by itself, then it is found on its port:
//! one of this computer, or of the container where it runs.

use super::{Away, socket};
use crate::adapters::{Adapter, Kind, Plan, Problem};
use crate::attach::Target;
use crate::there::There;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use vyron_core::process::no_window;

/// Where the inspector listens when nothing else is asked.
const USUAL: u16 = 9229;

/// How long the program has to open it: one that computes only answers once
/// it breathes.
const WITHIN: Duration = Duration::from_secs(5);

/// How long an answer may take.
const ANSWER: Duration = Duration::from_secs(2);

/// Has the program whose number is given open its inspector.
pub(crate) const OPENS: &str = "process._debugProcess(Number(process.argv[1]))";

/// Tells the number of the program, and what becomes of its inspector. One
/// that was about to close, after a session of VYRON, stays open for the next.
const WHOSE: &str = "(() => { const closes = globalThis.__vyronCloses; \
    if (closes !== 'now') clearTimeout(closes); \
    return `${process.pid} ${closes === 'now' ? 'leaves' : closes ? 'closes' : 'stays'}`; })()";

/// What becomes of an inspector that was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Becomes {
    /// The person opened it.
    Stays,
    /// A session of VYRON had it opened, and was about to close it.
    Closes,
    /// It closes right now: nothing more is to be asked of it.
    Leaves,
}

/// The port its command line asks for.
fn port(command: &[String]) -> u16 {
    let mut found = USUAL;
    let mut words = command.iter().skip(1).peekable();
    while let Some(word) = words.next() {
        let (name, value) = word.split_once('=').unwrap_or((word, ""));
        let value = match name {
            "--inspect" | "--inspect-brk" | "--inspect-wait" => value,
            "--inspect-port" | "--debug-port" if value.is_empty() => {
                words.peek().map_or("", |next| next.as_str())
            }
            "--inspect-port" | "--debug-port" => value,
            // What follows the program is for itself.
            _ if !word.starts_with('-') => break,
            _ => continue,
        };
        // `9230`, `127.0.0.1:9230`
        let number = value.rsplit(':').next().unwrap_or(value);
        found = number.parse().unwrap_or(found);
    }
    found
}

/// The address of the inspector that listens on a port of this computer.
fn listens(port: u16) -> Option<String> {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&at, ANSWER).ok()?;
    stream.set_read_timeout(Some(ANSWER)).ok()?;
    let from = stream.try_clone().ok()?;
    tells(at, &mut stream, from)
}

/// The address of an inspector, asked by these two ends.
fn tells(at: SocketAddr, to: &mut impl Write, mut from: impl Read) -> Option<String> {
    let asked = format!("GET /json/list HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\n\r\n");
    to.write_all(asked.as_bytes()).ok()?;
    to.flush().ok()?;
    let mut text = Vec::new();
    // It may keep the line open: what came is enough.
    let mut bytes = [0; 4096];
    while let Ok(n @ 1..) = from.read(&mut bytes) {
        text.extend(&bytes[..n]);
        if text.len() > 1 << 20 {
            return None;
        }
        if let Some(url) = address(&String::from_utf8_lossy(&text)) {
            return Some(url);
        }
    }
    None
}

/// The address, in its answer.
fn address(answer: &str) -> Option<String> {
    let (_, body) = answer.split_once("\r\n\r\n")?;
    let list: Value = serde_json::from_str(body).ok()?;
    let url = list[0]["webSocketDebuggerUrl"].as_str()?;
    socket::place(url).is_some().then(|| url.to_owned())
}

/// The program behind an inspector.
fn behind(url: &str) -> Option<(u32, Becomes)> {
    asks(socket::connect_within(url, ANSWER).ok()?)
}

fn asks((mut reader, mut writer): (socket::Reader, socket::Writer)) -> Option<(u32, Becomes)> {
    let asked = json!({
        "id": 1, "method": "Runtime.evaluate", "params": { "expression": WHOSE },
    });
    writer.say(&asked.to_string()).ok()?;
    let mut whose = None;
    while let Some(text) = reader.next() {
        let answer: Value = serde_json::from_str(&text).unwrap_or_default();
        if answer["id"] == 1 {
            whose = answer["result"]["result"]["value"]
                .as_str()
                .and_then(whose_is);
            break;
        }
    }
    writer.close();
    whose
}

/// What [`WHOSE`] answers.
fn whose_is(answer: &str) -> Option<(u32, Becomes)> {
    let (pid, becomes) = answer.split_once(' ')?;
    let becomes = match becomes {
        "closes" => Becomes::Closes,
        "leaves" => Becomes::Leaves,
        _ => Becomes::Stays,
    };
    Some((pid.parse().ok()?, becomes))
}

/// Where the inspectors are asked.
enum Near<'a> {
    Here,
    /// In the container, from this folder of the project.
    There(&'a There<'a>, Away, &'a Path),
}

impl Near<'_> {
    fn listens(&self, port: u16) -> Option<String> {
        let Near::There(_, away, folder) = self else {
            return listens(port);
        };
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        by_relay(away, port, folder, move |mut to, from| {
            tells(at, &mut to, from)
        })
    }

    fn behind(&self, url: &str) -> Option<(u32, Becomes)> {
        let Near::There(_, away, folder) = self else {
            return behind(url);
        };
        let (at, _) = socket::place(url)?;
        let url = url.to_owned();
        by_relay(away, at.port(), folder, move |to, from| {
            asks(socket::through(&url, to, from).ok()?)
        })
    }

    fn open(&self, target: &Target) -> Result<(), Problem> {
        match self {
            Near::Here => open(target),
            Near::There(there, _, folder) => {
                there.open_inspector(&its_name(target, there), target.pid, folder)
            }
        }
    }
}

impl Drop for Near<'_> {
    fn drop(&mut self) {
        if let Near::There(_, away, _) = self {
            away.end();
        }
    }
}

/// How the file of a program is named in its container.
fn its_name(target: &Target, there: &There) -> String {
    let named = there.sides.there(&target.program);
    named.unwrap_or_else(|| target.program.to_string_lossy().into_owned())
}

/// Asks something of a port of the container; none once it takes too long.
fn by_relay<T: Send + 'static>(
    away: &Away,
    port: u16,
    folder: &Path,
    ask: impl FnOnce(ChildStdin, ChildStdout) -> Option<T> + Send + 'static,
) -> Option<T> {
    // It goes at the end: whoever still waits for an answer has its end.
    let (_relay, to, from) = away.relay(port, folder).ok()?;
    let (say, said) = channel();
    super::thread("vyron-node-asks", move || {
        let _ = say.send(ask(to, from));
    })
    .ok()?;
    said.recv_timeout(WITHIN).ok()?
}

/// Gets ready to debug a program that Node runs, in the container of the
/// project when `there` says so.
pub(crate) fn reach(target: &Target, cwd: &Path, there: Option<&There>) -> Result<Plan, Problem> {
    let near = match there {
        Some(there) => {
            let away = Away::of(there.sides).map_err(|e| Problem::Other(e.to_string()))?;
            Near::There(there, away, cwd)
        }
        None => Near::Here,
    };
    let port = port(&target.command);
    // Asked once of each: Node writes in the terminal of its program that
    // someone came.
    let mut asked: Option<(bool, String)> = None;
    let mut closes = false;
    let mut its = || {
        let url = near.listens(port)?;
        if asked.as_ref().is_none_or(|(_, known)| *known != url) {
            let (pid, becomes) = near.behind(&url)?;
            let its = pid == target.pid;
            if its && becomes == Becomes::Leaves {
                return None;
            }
            closes |= its && becomes == Becomes::Closes;
            asked = Some((its, url));
        }
        asked.clone()
    };
    let first = its();
    // Closed again once the session is over, when it was VYRON that had it
    // opened: whoever reaches it can have the program run anything.
    let open = matches!(first, Some((true, _)));
    let mut found = first;
    if !open {
        // Node opens none as long as the one before is not closed.
        let until = Instant::now() + ANSWER;
        while found.is_none() && near.listens(port).is_some() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        near.open(target)?;
        // The port of someone else is not given back.
        let taken = found.is_some();
        let until = Instant::now() + if taken { ANSWER } else { WITHIN };
        found = loop {
            match its() {
                Some((true, url)) => break Some((true, url)),
                // Someone else's stays: the program could not open its own.
                other if Instant::now() > until => break other,
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        };
    }
    match found {
        Some((true, url)) => Ok(Plan {
            launch: json!({ "inspector": url, "closes": !open || closes, "processId": target.pid }),
            adapter: Adapter {
                kind: Kind::Node,
                program: match there {
                    Some(there) => its_name(target, there).into(),
                    None => target.program.clone(),
                },
                args: Vec::new(),
            },
            cwd: cwd.to_path_buf(),
            built: None,
            attached: true,
            there: there.map(|there| there.sides.clone()),
        }),
        Some((false, _)) => Err(Problem::PortTaken(port)),
        None => Err(Problem::Other(format!(
            "Node: no inspector on 127.0.0.1:{port}"
        ))),
    }
}

/// Asks for it, by the same Node.
fn open(target: &Target) -> Result<(), Problem> {
    let mut command = Command::new(&target.program);
    command
        .args(["-e", OPENS, &target.pid.to_string()])
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::null());
    let out = no_window(&mut command).output();
    let out = out.map_err(|e| Problem::Other(format!("Node: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    Err(not_open(&String::from_utf8_lossy(&out.stderr)))
}

/// Why, from what Node wrote.
pub(crate) fn not_open(text: &str) -> Problem {
    let why = text.lines().find(|line| line.contains("Error"));
    let why = why.unwrap_or("it does not open its inspector");
    Problem::Other(format!("Node: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_is_the_one_asked_for() {
        let of = |line: &str| {
            let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
            port(&words)
        };
        assert_eq!(of("node server.js"), USUAL);
        assert_eq!(of("node --inspect server.js"), USUAL);
        assert_eq!(of("node --inspect=9230 server.js"), 9230);
        assert_eq!(of("node --inspect=127.0.0.1:9231 server.js"), 9231);
        assert_eq!(of("node --inspect-port 9232 server.js"), 9232);
        assert_eq!(of("node --inspect-port=9233 server.js"), 9233);
        // It is for the program.
        assert_eq!(of("node server.js --inspect=9234"), USUAL);
    }

    #[test]
    fn the_program_tells_who_it_is() {
        assert_eq!(whose_is("41 stays"), Some((41, Becomes::Stays)));
        assert_eq!(whose_is("41 closes"), Some((41, Becomes::Closes)));
        assert_eq!(whose_is("41 leaves"), Some((41, Becomes::Leaves)));
        assert_eq!(whose_is("41"), None);
        assert_eq!(whose_is("x stays"), None);
    }

    #[test]
    fn only_an_inspector_of_this_computer_is_taken() {
        let answer = |url: &str| {
            format!("HTTP/1.0 200 OK\r\nA: b\r\n\r\n[{{\"webSocketDebuggerUrl\": \"{url}\"}}]")
        };
        let own = "ws://127.0.0.1:9229/50a3";
        assert_eq!(address(&answer(own)).as_deref(), Some(own));
        assert_eq!(address(&answer("ws://192.0.2.7:9229/50a3")), None);
        assert_eq!(address("HTTP/1.0 200 OK\r\n\r\n[{\"webSock"), None);
        assert_eq!(address("HTTP/1.0 404 No\r\n\r\nno"), None);
    }
}
