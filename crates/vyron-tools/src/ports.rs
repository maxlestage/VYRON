//! Port Monitor: the TCP ports listening on this computer, the process
//! behind each, those started from the project, what answers on them, and
//! the ports the project's own files ask for that something else already
//! holds.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;
use vyron_core::process::{no_window, unmarked};

/// A socket listening, as the system tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Socket {
    /// The port.
    pub port: u16,
    /// The address it listens on: `127.0.0.1`, `0.0.0.0`, `::`…
    pub address: String,
    /// The process, when the system says (another user's may not be).
    pub pid: Option<u32>,
}

/// A process holding a port.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Process {
    /// Its id.
    pub pid: u32,
    /// Its name.
    pub name: String,
    /// Its command line.
    pub command: String,
    /// The folder it runs in.
    pub cwd: Option<PathBuf>,
    /// Since when it runs, in seconds since 1970.
    pub started: u64,
    /// The memory it uses, in bytes.
    pub memory: u64,
}

/// What answered an HTTP request on a port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The status: 200, 404…
    pub status: u16,
    /// The `Server` header, or what the page says it is.
    pub server: Option<String>,
    /// The `<title>` of the page.
    pub title: Option<String>,
}

/// A port listening, with everything known about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// The port.
    pub port: u16,
    /// The addresses it listens on.
    pub addresses: Vec<String>,
    /// The process behind it.
    pub process: Option<Process>,
    /// Whether the project started it (it runs in the project, or from
    /// VYRON).
    pub mine: bool,
    /// Whether other computers can reach it (it listens on every
    /// address, not only this computer's own).
    pub open: bool,
    /// What usually listens on this port.
    pub usual: Option<&'static str>,
    /// What answered HTTP on it, when asked.
    pub answer: Option<Answer>,
}

impl Port {
    /// The address to open it in a browser.
    pub fn url(&self) -> String {
        format!("http://localhost:{}/", self.port)
    }
}

/// A port a file of the project asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The port.
    pub port: u16,
    /// The file, from the root of the project.
    pub file: PathBuf,
    /// Its line, from 0.
    pub line: usize,
    /// The line, trimmed.
    pub text: String,
}

/// What usually listens on well-known ports.
const USUAL: &[(u16, &str)] = &[
    (22, "SSH"),
    (53, "DNS"),
    (80, "HTTP"),
    (443, "HTTPS"),
    (631, "CUPS"),
    (1080, "SOCKS"),
    (1433, "SQL Server"),
    (1521, "Oracle"),
    (2375, "Docker"),
    (3000, "Node / React / Rails"),
    (3306, "MySQL"),
    (4200, "Angular"),
    (4321, "Astro"),
    (5000, "Flask"),
    (5173, "Vite"),
    (5432, "PostgreSQL"),
    (5672, "RabbitMQ"),
    (6006, "Storybook"),
    (6379, "Redis"),
    (8000, "Django / uvicorn"),
    (8080, "HTTP"),
    (8443, "HTTPS"),
    (8888, "Jupyter"),
    (9000, "PHP-FPM / MinIO"),
    (9092, "Kafka"),
    (9200, "Elasticsearch"),
    (9229, "Node inspector"),
    (11434, "Ollama"),
    (15672, "RabbitMQ admin"),
    (27017, "MongoDB"),
];

/// What usually listens on a port.
pub fn usual(port: u16) -> Option<&'static str> {
    USUAL.iter().find(|(p, _)| *p == port).map(|(_, s)| *s)
}

/// Whether an address lets other computers in.
pub fn is_open(address: &str) -> bool {
    matches!(address, "0.0.0.0" | "::" | "*" | "[::]" | "")
}

/// An IPv4 address written by `/proc/net/tcp`: `0100007F` → `127.0.0.1`.
fn hex_v4(hex: &str) -> Option<String> {
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some(std::net::Ipv4Addr::from(n.swap_bytes()).to_string())
}

/// An IPv6 address written by `/proc/net/tcp6`: four words, each in the
/// order of the machine.
fn hex_v6(hex: &str) -> Option<String> {
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for word in 0..4 {
        let n = u32::from_str_radix(&hex[word * 8..word * 8 + 8], 16).ok()?;
        bytes[word * 4..word * 4 + 4].copy_from_slice(&n.swap_bytes().to_be_bytes());
    }
    let ip = std::net::Ipv6Addr::from(bytes);
    Some(match ip.to_ipv4_mapped() {
        Some(v4) => v4.to_string(),
        None => ip.to_string(),
    })
}

/// Reads `/proc/net/tcp` or `tcp6`: the sockets listening, with their
/// inode.
pub fn read_proc_net(text: &str) -> Vec<(Socket, u64)> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            // 0A: listening.
            if f.len() < 10 || f[3] != "0A" {
                return None;
            }
            let (ip, port) = f[1].split_once(':')?;
            let address = if ip.len() == 8 {
                hex_v4(ip)?
            } else {
                hex_v6(ip)?
            };
            let port = u16::from_str_radix(port, 16).ok()?;
            let inode = f[9].parse().ok()?;
            Some((
                Socket {
                    port,
                    address,
                    pid: None,
                },
                inode,
            ))
        })
        .collect()
}

/// Splits `127.0.0.1:5432`, `*:3000`, `[::1]:8080`.
fn split_address(text: &str) -> Option<(String, u16)> {
    let (host, port) = text.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = if host == "*" { "0.0.0.0" } else { host };
    Some((host.to_owned(), port.trim().parse().ok()?))
}

/// Reads `lsof -nP -iTCP -sTCP:LISTEN -F pn` (macOS and others).
pub fn read_lsof(text: &str) -> Vec<Socket> {
    let mut out = Vec::new();
    let mut pid = None;
    for l in text.lines() {
        match l.split_at_checked(1) {
            Some(("p", rest)) => pid = rest.parse().ok(),
            Some(("n", rest)) => {
                if let Some((address, port)) = split_address(rest) {
                    out.push(Socket { port, address, pid });
                }
            }
            _ => {}
        }
    }
    out
}

/// Reads `netstat -ano -p TCP` (Windows); `TCPv6` too.
pub fn read_netstat(text: &str) -> Vec<Socket> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            // Nobody at the other end: it listens. The word for it is in the
            // language of Windows, and may hold letters that are not UTF-8.
            let listens = |other: &&str| other.ends_with(":0");
            if f.len() < 5 || !f[0].starts_with("TCP") || !f.get(2).is_some_and(listens) {
                return None;
            }
            let (address, port) = split_address(f[1])?;
            Some(Socket {
                port,
                address,
                pid: f.last().and_then(|p| p.parse().ok()).filter(|&p| p != 0),
            })
        })
        .collect()
}

/// The sockets listening on this computer.
pub fn sockets() -> Vec<Socket> {
    if cfg!(target_os = "linux") {
        return linux_sockets();
    }
    if cfg!(windows) {
        let mut out = Vec::new();
        for proto in ["TCP", "TCPv6"] {
            if let Some(text) = quiet(Command::new("netstat").args(["-ano", "-p", proto])) {
                out.extend(read_netstat(&text));
            }
        }
        return out;
    }
    quiet(Command::new("lsof").args(["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pn"]))
        .map(|t| read_lsof(&t))
        .unwrap_or_default()
}

/// What a command prints, without a window or a prompt.
fn quiet(command: &mut Command) -> Option<String> {
    command.stdin(Stdio::null()).stderr(Stdio::null());
    let out = no_window(command).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The sockets of `/proc/net`, and their processes found by the inodes
/// their file descriptors point to.
fn linux_sockets() -> Vec<Socket> {
    let mut found: Vec<(Socket, u64)> = Vec::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(text) = std::fs::read_to_string(file) {
            found.extend(read_proc_net(&text));
        }
    }
    let wanted: HashSet<u64> = found.iter().map(|(_, i)| *i).collect();
    let mut owner: HashMap<u64, u32> = HashMap::new();
    if let Ok(procs) = std::fs::read_dir("/proc") {
        for p in procs.flatten() {
            let Some(pid) = p.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let Ok(fds) = std::fs::read_dir(p.path().join("fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                let Ok(target) = std::fs::read_link(fd.path()) else {
                    continue;
                };
                let target = target.to_string_lossy();
                if let Some(inode) = target
                    .strip_prefix("socket:[")
                    .and_then(|s| s.strip_suffix(']'))
                    .and_then(|s| s.parse::<u64>().ok())
                    && wanted.contains(&inode)
                {
                    owner.entry(inode).or_insert(pid);
                }
            }
        }
    }
    found
        .into_iter()
        .map(|(mut s, inode)| {
            s.pid = owner.get(&inode).copied();
            s
        })
        .collect()
}

/// The processes of this computer, by id, and who started each.
fn processes() -> (HashMap<u32, Process>, HashMap<u32, u32>) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut all = HashMap::new();
    let mut parents = HashMap::new();
    let Ok(mut sys) = System::new() else {
        return (all, parents);
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_memory()
            .with_cwd(UpdateKind::Always)
            .with_cmd(UpdateKind::Always),
    );
    for (pid, p) in sys.processes() {
        let pid = pid.as_u32();
        if let Some(parent) = p.parent() {
            parents.insert(pid, parent.as_u32());
        }
        all.insert(
            pid,
            Process {
                pid,
                name: p.name().to_string_lossy().into_owned(),
                command: p
                    .cmd()
                    .iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" "),
                cwd: p.cwd().map(Path::to_path_buf),
                started: p.start_time(),
                memory: p.memory(),
            },
        );
    }
    (all, parents)
}

/// Whether `pid` descends from `ancestor`.
fn descends(pid: u32, ancestor: u32, parents: &HashMap<u32, u32>) -> bool {
    let mut at = pid;
    for _ in 0..64 {
        match parents.get(&at) {
            Some(&p) if p == ancestor => return true,
            Some(&p) if p != at => at = p,
            _ => return false,
        }
    }
    false
}

/// Whether a process belongs to the project.
fn belongs(p: &Process, root: Option<&Path>, parents: &HashMap<u32, u32>) -> bool {
    let me = std::process::id();
    if p.pid == me || descends(p.pid, me, parents) {
        return true;
    }
    let Some(root) = root else {
        return false;
    };
    // On Windows the disk writes the root `\\?\C:\shop`, a process does not.
    [root, &unmarked(root)].iter().any(|root| {
        p.cwd.as_deref().is_some_and(|c| c.starts_with(root))
            || p.command.contains(&*root.to_string_lossy())
    })
}

/// The ports listening, gathered by port, the project's first, then by
/// number.
pub fn scan(root: Option<&Path>) -> Vec<Port> {
    let (procs, parents) = processes();
    gather(sockets(), &procs, &parents, root)
}

/// Gathers the sockets of each port and says whose they are.
fn gather(
    sockets: Vec<Socket>,
    procs: &HashMap<u32, Process>,
    parents: &HashMap<u32, u32>,
    root: Option<&Path>,
) -> Vec<Port> {
    let mut by_port: BTreeMap<(u16, Option<u32>), Vec<String>> = BTreeMap::new();
    for s in sockets {
        let list = by_port.entry((s.port, s.pid)).or_default();
        if !list.contains(&s.address) {
            list.push(s.address);
        }
    }
    let mut ports: Vec<Port> = by_port
        .into_iter()
        .map(|((port, pid), addresses)| {
            let process = pid.and_then(|p| procs.get(&p)).cloned();
            let mine = process.as_ref().is_some_and(|p| belongs(p, root, parents));
            Port {
                port,
                open: addresses.iter().any(|a| is_open(a)),
                addresses,
                process,
                mine,
                usual: usual(port),
                answer: None,
            }
        })
        .collect();
    ports.sort_by_key(|p| (!p.mine, p.port));
    ports
}

/// Asks what answers HTTP on a port of this computer, quickly.
pub fn ask(port: u16) -> Option<Answer> {
    use std::io::{Read, Write};
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream =
        std::net::TcpStream::connect_timeout(&address, Duration::from_millis(250)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(600)))
        .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_millis(250)))
        .ok()?;
    let request = format!(
        "GET / HTTP/1.0\r\nHost: localhost:{port}\r\nUser-Agent: vyron\r\nAccept: text/html\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while buf.len() < 64 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    read_answer(&String::from_utf8_lossy(&buf))
}

static TITLE: LazyLock<regex::Regex> =
    LazyLock::new(|| vyron_core::pattern::fixed(r"(?is)<title[^>]*>\s*(.*?)\s*</title>"));

/// Reads an HTTP answer: its status, its server, the title of its page.
pub fn read_answer(text: &str) -> Option<Answer> {
    let first = text.lines().next()?;
    let mut it = first.split_whitespace();
    if !it.next()?.starts_with("HTTP/") {
        return None;
    }
    let status = it.next()?.parse().ok()?;
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text, ""));
    let header = |name: &str| {
        head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_owned())
        })
    };
    let mut server = header("server").or_else(|| header("x-powered-by"));
    if server.is_none() && body.contains("/@vite/client") {
        server = Some("Vite".to_owned());
    }
    if server.is_none() && body.contains("__NEXT_DATA__") {
        server = Some("Next.js".to_owned());
    }
    let title = TITLE
        .captures(body)
        .map(|c| c[1].split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())
        .map(|t| t.chars().take(80).collect());
    Some(Answer {
        status,
        server: server.filter(|s| !s.is_empty()),
        title,
    })
}

/// Ends a process: politely first, then for good.
pub fn stop(pid: u32) -> Result<(), String> {
    let id = pid.to_string();
    let ok = if cfg!(windows) {
        quiet_status(Command::new("taskkill").args(["/T", "/F", "/PID", &id]))
    } else {
        quiet_status(Command::new("kill").args(["-TERM", &id]))
    };
    if ok {
        Ok(())
    } else {
        Err(format!("pid {pid}"))
    }
}

fn quiet_status(command: &mut Command) -> bool {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    no_window(command).status().is_ok_and(|s| s.success())
}

/// The first port from `from` that nothing listens on.
pub fn free_port(from: u16) -> Option<u16> {
    (from..=u16::MAX).find(|&p| {
        std::net::TcpListener::bind(("127.0.0.1", p)).is_ok()
            && std::net::TcpListener::bind(("0.0.0.0", p)).is_ok()
    })
}

/// The files of a project where ports are asked for.
fn port_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".env"
        || lower.starts_with(".env.")
        || lower == "package.json"
        || lower == "procfile"
        || lower == "launchsettings.json"
        || lower == "application.properties"
        || lower == "application.yml"
        || lower == "application.yaml"
        || lower == "angular.json"
        || lower == "rocket.toml"
        || lower == "puma.rb"
        || ((lower.starts_with("docker-compose") || lower.starts_with("compose"))
            && (lower.ends_with(".yml") || lower.ends_with(".yaml")))
        || [
            "vite.config.",
            "next.config.",
            "nuxt.config.",
            "astro.config.",
            "svelte.config.",
        ]
        .iter()
        .any(|p| lower.starts_with(p))
}

static PORT_PATTERNS: LazyLock<Vec<regex::Regex>> = LazyLock::new(|| {
    [
        // PORT=3000, DB_PORT: 5432, "port": 8080, server.port=8080
        r#"(?i)\b(?:[a-z_.]*_)?port["']?\s*[:=]\s*["']?(\d{2,5})\b"#,
        // --port 3000, --port=3000, -p 3000
        r"(?:--port[ =]|\s-p\s+)(\d{2,5})\b",
        // localhost:3000, 0.0.0.0:8000
        r"(?:localhost|127\.0\.0\.1|0\.0\.0\.0):(\d{2,5})\b",
        // docker compose: - "5432:5432" (the computer's side)
        r#"^\s*-\s*["']?(?:[\d.]+:)?(\d{2,5}):\d{2,5}(?:/\w+)?["']?\s*$"#,
    ]
    .iter()
    .map(|p| vyron_core::pattern::fixed(p))
    .collect()
});

/// The ports a file's text asks for, by line.
pub fn wanted_in(text: &str) -> Vec<(usize, u16)> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let code = line.trim_start();
        if code.starts_with('#') || code.starts_with("//") {
            continue;
        }
        for re in PORT_PATTERNS.iter() {
            for c in re.captures_iter(line) {
                if let Some(port) = c[1].parse::<u16>().ok().filter(|&p| p >= 80)
                    && !out.contains(&(i, port))
                {
                    out.push((i, port));
                }
            }
        }
    }
    out
}

/// The ports the project's files ask for.
pub fn wanted(root: &Path) -> Vec<Wanted> {
    let mut out = Vec::new();
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                let skip = (name.starts_with('.') && name != ".config")
                    || matches!(
                        name.as_str(),
                        "node_modules" | "target" | "dist" | "build" | "vendor" | "venv"
                    );
                if !skip && depth < 4 {
                    todo.push((path, depth + 1));
                }
            } else if port_file(&name) {
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
                let lines: Vec<&str> = text.lines().collect();
                for (line, port) in wanted_in(&text) {
                    out.push(Wanted {
                        port,
                        file: rel.clone(),
                        line,
                        text: lines
                            .get(line)
                            .map(|l| l.trim().to_owned())
                            .unwrap_or_default(),
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.port.cmp(&b.port).then_with(|| a.file.cmp(&b.file)));
    out
}

/// The ports the project asks for that a process not of the project
/// already holds.
pub fn clashes<'a>(wanted: &'a [Wanted], ports: &'a [Port]) -> Vec<(&'a Wanted, &'a Port)> {
    wanted
        .iter()
        .filter_map(|w| {
            ports
                .iter()
                .find(|p| p.port == w.port && !p.mine)
                .map(|p| (w, p))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_port_pattern_compiles() {
        assert!(PORT_PATTERNS.len() >= 3);
    }

    #[test]
    fn reads_what_each_system_says() {
        let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1538 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 4242 1 0000000000000000 100 0 0 10 0\n   1: 0100007F:1538 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 4243 1\n   2: 00000000:0016 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 77 1\n";
        let s = read_proc_net(tcp);
        assert_eq!(s.len(), 2, "the connection is not a listener");
        assert_eq!(s[0].0.address, "127.0.0.1");
        assert_eq!(s[0].0.port, 5432);
        assert_eq!(s[0].1, 4242);
        assert_eq!(s[1].0.address, "0.0.0.0");
        let six = "header\n   0: 00000000000000000000000000000000:1F90 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 99 1\n   1: 00000000000000000000000001000000:0BB8 00000000000000000000000000000000:0000 0A 0 0 0 0 0 100\n";
        let s = read_proc_net(six);
        assert_eq!(s[0].0.address, "::");
        assert_eq!(s[0].0.port, 8080);
        assert_eq!(s[1].0.address, "::1");
        assert_eq!(s[1].0.port, 3000);

        let lsof = "p812\nf5\nn127.0.0.1:5432\nf6\nn[::1]:5432\np900\nf20\nn*:3000\n";
        let s = read_lsof(lsof);
        assert_eq!(s.len(), 3);
        assert_eq!(s[1].address, "::1");
        assert_eq!(
            s[2],
            Socket {
                port: 3000,
                address: "0.0.0.0".into(),
                pid: Some(900)
            }
        );

        let netstat = "\nActive Connections\n\n  Proto  Local Address          Foreign Address        State           PID\n  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING       1032\n  TCP    127.0.0.1:5173         0.0.0.0:0              LISTENING       7788\n  TCP    192.168.1.5:50000      52.1.1.1:443           ESTABLISHED     4\n  TCP    [::]:445               [::]:0                 LISTENING       4\n";
        let s = read_netstat(netstat);
        assert_eq!(s.len(), 3);
        assert_eq!(s[1].port, 5173);
        assert_eq!(s[1].pid, Some(7788));
        assert_eq!(s[2].address, "::");
        // The word for "listening" is in the language of Windows.
        let german = "  TCP    0.0.0.0:3000    0.0.0.0:0    ABH\u{d6}REN    7788\n  TCP    [::1]:5173    [::]:0    ABH\u{fffd}REN    7788\n  TCP    127.0.0.1:50000    127.0.0.1:3000    HERGESTELLT    4\n";
        let ports: Vec<u16> = read_netstat(german).iter().map(|s| s.port).collect();
        assert_eq!(ports, [3000, 5173]);
        assert!(is_open("::") && is_open("0.0.0.0") && !is_open("127.0.0.1"));
    }

    #[test]
    fn says_whose_each_port_is() {
        let root = Path::new("/work/shop");
        let mut procs = HashMap::new();
        procs.insert(
            10,
            Process {
                pid: 10,
                name: "node".into(),
                command: "node vite".into(),
                cwd: Some(root.join("web")),
                ..Process::default()
            },
        );
        procs.insert(
            20,
            Process {
                pid: 20,
                name: "postgres".into(),
                cwd: Some("/var/lib/postgresql".into()),
                ..Process::default()
            },
        );
        let sockets = vec![
            Socket {
                port: 5432,
                address: "127.0.0.1".into(),
                pid: Some(20),
            },
            Socket {
                port: 5432,
                address: "::1".into(),
                pid: Some(20),
            },
            Socket {
                port: 5173,
                address: "0.0.0.0".into(),
                pid: Some(10),
            },
            Socket {
                port: 22,
                address: "0.0.0.0".into(),
                pid: None,
            },
        ];
        let ports = gather(sockets, &procs, &HashMap::new(), Some(root));
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0].port, 5173, "the project's first");
        assert!(ports[0].mine && ports[0].open);
        assert_eq!(ports[0].usual, Some("Vite"));
        assert_eq!(ports[2].port, 5432);
        assert_eq!(ports[2].addresses, vec!["127.0.0.1", "::1"]);
        assert!(!ports[2].mine && !ports[2].open);
        assert_eq!(ports[0].url(), "http://localhost:5173/");
        let mut parents = HashMap::new();
        parents.insert(30, 31);
        parents.insert(31, 40);
        assert!(descends(30, 40, &parents));
        assert!(!descends(30, 99, &parents));
    }

    /// Windows writes the folder of the project `\\?\C:\shop`, and that of a
    /// process `C:\shop`.
    #[test]
    fn a_process_of_the_folder_is_of_the_project_however_it_is_written() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let plain = vyron_core::process::plain(&root);
        let of = |cwd: Option<&Path>, command: String| {
            let process = Process {
                command,
                cwd: cwd.map(Path::to_path_buf),
                ..Process::default()
            };
            belongs(&process, Some(&root), &HashMap::new())
        };
        assert!(of(Some(&plain.join("web")), String::new()));
        assert!(of(Some(&root), String::new()));
        assert!(of(None, format!("node {}", plain.join("a.js").display())));
        assert!(!of(plain.parent(), "node a.js".into()));
    }

    #[test]
    fn finds_the_ports_the_project_asks_for() {
        let env =
            "# PORT=1234 is old\nPORT=3000\nDB_PORT=5432\nAPI_URL=http://localhost:8080/api\n";
        assert_eq!(wanted_in(env), vec![(1, 3000), (2, 5432), (3, 8080)]);
        let compose =
            "services:\n  db:\n    ports:\n      - \"5432:5432\"\n      - 127.0.0.1:6380:6379\n";
        assert_eq!(wanted_in(compose), vec![(3, 5432), (4, 6380)]);
        let pkg = r#"{"scripts": {"dev": "vite --port 5174", "api": "uvicorn app:app -p 8001"}}"#;
        assert_eq!(wanted_in(pkg), vec![(0, 5174), (0, 8001)]);
        assert_eq!(
            wanted_in("export default { server: { port: 4000 } }"),
            vec![(0, 4000)]
        );
        assert!(wanted_in("version: 3\ncount: 42\n").is_empty());
        assert!(port_file(".env.local") && port_file("docker-compose.dev.yml"));
        assert!(port_file("vite.config.ts") && !port_file("main.rs"));

        let root = std::env::temp_dir().join(format!("vyron-ports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("api")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join(".env"), "PORT=3000\n").unwrap();
        std::fs::write(root.join("api/.env"), "PORT=5432\n").unwrap();
        std::fs::write(root.join("node_modules/x/.env"), "PORT=9999\n").unwrap();
        let w = wanted(&root);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].port, 3000);
        assert_eq!(w[1].file, PathBuf::from("api/.env"));
        assert_eq!(w[1].text, "PORT=5432");
        let ports = vec![Port {
            port: 5432,
            addresses: vec!["127.0.0.1".into()],
            process: None,
            mine: false,
            open: false,
            usual: usual(5432),
            answer: None,
        }];
        let c = clashes(&w, &ports);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0.port, 5432);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_what_answers() {
        let a = read_answer("HTTP/1.1 200 OK\r\nServer: nginx/1.27\r\nContent-Type: text/html\r\n\r\n<html><head><title>\n  My Shop\n</title></head></html>").unwrap();
        assert_eq!(a.status, 200);
        assert_eq!(a.server.as_deref(), Some("nginx/1.27"));
        assert_eq!(a.title.as_deref(), Some("My Shop"));
        let v = read_answer(
            "HTTP/1.1 200 OK\r\n\r\n<script type=\"module\" src=\"/@vite/client\"></script>",
        )
        .unwrap();
        assert_eq!(v.server.as_deref(), Some("Vite"));
        assert_eq!(v.title, None);
        assert_eq!(read_answer("SSH-2.0-OpenSSH_9.9\r\n"), None);
    }

    #[test]
    fn talks_to_a_real_port() {
        use std::io::{Read, Write};
        let Ok(server) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let port = server.local_addr().unwrap().port();
        let serve = std::thread::spawn(move || {
            if let Ok((mut s, _)) = server.accept() {
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf);
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nServer: test\r\n\r\n");
            }
        });
        let a = ask(port).expect("an answer");
        assert_eq!(a.status, 404);
        assert_eq!(a.server.as_deref(), Some("test"));
        serve.join().unwrap();
        if cfg!(target_os = "linux") {
            let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = held.local_addr().unwrap().port();
            let mine = scan(None)
                .into_iter()
                .find(|p| p.port == port)
                .expect("the port held is seen");
            assert_eq!(mine.process.map(|p| p.pid), Some(std::process::id()));
            assert!(mine.mine, "VYRON's own processes are the project's");
        }
        let free = free_port(41_000).expect("a free port");
        assert!(free >= 41_000);
    }
}
