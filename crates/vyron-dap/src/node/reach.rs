//! Reaching a program that Node already runs: it is asked to open its
//! inspector, which it does not do by itself, then it is found on its port.

use super::socket;
use crate::adapters::{Adapter, Kind, Plan, Problem};
use crate::attach::Target;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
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
const OPENS: &str = "process._debugProcess(Number(process.argv[1]))";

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
    write!(
        stream,
        "GET /json/list HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut text = Vec::new();
    // It may keep the line open: what came is enough.
    let mut bytes = [0; 4096];
    while let Ok(n @ 1..) = stream.read(&mut bytes) {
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

/// The number of the program behind an inspector.
fn behind(url: &str) -> Option<u32> {
    let (mut reader, mut writer) = socket::connect_within(url, ANSWER).ok()?;
    let asked = json!({
        "id": 1, "method": "Runtime.evaluate", "params": { "expression": "process.pid" },
    });
    writer.say(&asked.to_string()).ok()?;
    let mut pid = None;
    while let Some(text) = reader.next() {
        let answer: Value = serde_json::from_str(&text).unwrap_or_default();
        if answer["id"] == 1 {
            pid = answer["result"]["result"]["value"].as_u64();
            break;
        }
    }
    writer.close();
    pid.and_then(|pid| u32::try_from(pid).ok())
}

/// Gets ready to debug a program that Node runs.
pub(crate) fn reach(target: &Target, cwd: &Path) -> Result<Plan, Problem> {
    let port = port(&target.command);
    // Asked once of each: Node writes in the terminal of its program that
    // someone came.
    let mut asked: Option<(bool, String)> = None;
    let mut its = || {
        let url = listens(port)?;
        if asked.as_ref().is_none_or(|(_, known)| *known != url) {
            asked = Some((behind(&url)? == target.pid, url));
        }
        asked.clone()
    };
    let first = its();
    // Closed again once the session is over, when it was VYRON that had it
    // opened: whoever reaches it can have the program run anything.
    let opened = !matches!(first, Some((true, _)));
    let mut found = first;
    if opened {
        open(target)?;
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
            launch: json!({ "inspector": url, "closes": opened }),
            adapter: Adapter {
                kind: Kind::Node,
                program: target.program.clone(),
                args: Vec::new(),
            },
            cwd: cwd.to_path_buf(),
            built: None,
            attached: true,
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
    let text = String::from_utf8_lossy(&out.stderr);
    let why = text.lines().find(|line| line.contains("Error"));
    let why = why.unwrap_or("it does not open its inspector");
    Err(Problem::Other(format!("Node: {why}")))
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
