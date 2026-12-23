//! The traces attacks leave in a server's logs: passwords tried in
//! bursts on SSH (`auth.log`, `secure`, `journalctl -u ssh`), a login
//! that succeeds after many failures, robots looking for files that
//! should never be public (`.env`, `.git`, backups) and whether the server
//! answered them, requests that try SQL injection, path traversal or
//! command injection, and the scanning tools that announce themselves.
//! The addresses are ranked, and the rules to block them (UFW, fail2ban)
//! are written out. It only reads: it is the detection side, like an
//! intrusion detection system run by hand.

use super::{Finding, Level, is_private};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::OnceLock;

/// How many failed logins from an address make an attack: the same number
/// to say so, to rank it and to block it (and `maxretry` of fail2ban).
pub const BURST: usize = 5;

/// What a request tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Attack {
    /// SQL injection.
    Sql,
    /// Script injection (XSS).
    Script,
    /// Reading files outside the site (`../`).
    Traversal,
    /// Running commands on the server.
    Command,
    /// Log4Shell and other lookups (`${jndi:`).
    Lookup,
}

impl Attack {
    /// Its usual name.
    pub fn name(self) -> &'static str {
        match self {
            Attack::Sql => "SQL injection",
            Attack::Script => "XSS",
            Attack::Traversal => "path traversal",
            Attack::Command => "command injection",
            Attack::Lookup => "JNDI / Log4Shell",
        }
    }
}

/// What an address did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    /// The address.
    pub ip: String,
    /// Logins that failed.
    pub failures: usize,
    /// The accounts it tried.
    pub users: BTreeSet<String>,
    /// Logins that succeeded: account and method.
    pub accepted: Vec<(String, String)>,
    /// Requests for files that should not be public.
    pub probes: usize,
    /// The paths it asked for, the first ones.
    pub paths: Vec<String>,
    /// What its requests tried.
    pub attacks: BTreeSet<Attack>,
    /// How many requests tried something.
    pub injections: usize,
    /// The tool it said it was.
    pub scanner: Option<String>,
    /// All its requests.
    pub requests: usize,
    /// When it was seen last, as the log writes it.
    pub last: String,
}

impl Source {
    /// How much it should worry: what ranks the addresses.
    pub fn score(&self) -> usize {
        self.failures
            + self.probes * 3
            + self.injections * 5
            + usize::from(self.scanner.is_some()) * 10
            + usize::from(self.failures >= BURST && !self.accepted.is_empty()) * 1000
    }

    /// How worrying it is: an address whose failed logins make an attack
    /// is never shown like the others.
    pub fn worry(&self) -> Level {
        if self.failures >= BURST && !self.accepted.is_empty() {
            Level::Bad
        } else if self.failures >= BURST || self.score() >= 10 {
            Level::Warn
        } else {
            Level::Info
        }
    }
}

/// A sensitive file asked for, and what the server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// The address that asked.
    pub ip: String,
    /// The path.
    pub path: String,
    /// The status of the answer.
    pub status: u16,
}

/// What the log shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The lines read.
    pub lines: usize,
    /// The lines of SSH and system logins understood.
    pub auth_lines: usize,
    /// The web requests understood.
    pub web_lines: usize,
    /// The addresses, the most worrying first.
    pub sources: Vec<Source>,
    /// Sensitive files the server served (status 2xx).
    pub served: Vec<Probe>,
    /// Examples of the requests that tried something: line and text.
    pub samples: Vec<(usize, String)>,
}

fn failed() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| vyron_core::pattern::fixed(r"Failed (?:password|publickey|keyboard-interactive/pam|none) for (?:invalid user )?(\S*) from ([0-9A-Fa-f:.]+)"))
}

fn invalid() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| vyron_core::pattern::fixed(r"Invalid user (\S*) from ([0-9A-Fa-f:.]+)"))
}

fn pam() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        vyron_core::pattern::fixed(
            r"authentication failure;.*\brhost=([0-9A-Fa-f:.]+)(?:\s+user=(\S+))?",
        )
    })
}

fn accepted() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| vyron_core::pattern::fixed(r"Accepted (\S+) for (\S+) from ([0-9A-Fa-f:.]+)"))
}

fn access() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| vyron_core::pattern::fixed(r#"^(\S+) \S+ \S+ \[([^\]]+)\] "([A-Z]+) (\S+)[^"]*" (\d{3}) \S+(?: "[^"]*" "([^"]*)")?"#))
}

fn iso_time() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        vyron_core::pattern::fixed(
            r"^(?:\S+ )?(\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d)(?:[.,]\d+)?(Z|[+-]\d\d:?\d\d)?",
        )
    })
}

/// When a line of a system log was written: `Dec  7 03:12:01`, or an ISO
/// date (recent rsyslog, `journalctl -o short-iso`) without its fractions
/// of a second.
fn stamp(line: &str) -> String {
    match iso_time().captures(line) {
        Some(c) => format!("{}{}", &c[1], c.get(2).map_or("", |zone| zone.as_str())),
        None => line.chars().take(15).collect(),
    }
}

/// `%2e%2E/` gives `../`.
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Paths that robots look for: files that should never be public.
const SENSITIVE: [&str; 30] = [
    "/.env",
    "/.git/",
    "/.git/config",
    "/.svn/",
    "/.hg/",
    "/.aws/",
    "/.ssh/",
    "/.htpasswd",
    "/.ds_store",
    "/wp-config.php",
    "/wp-login.php",
    "/xmlrpc.php",
    "/phpmyadmin",
    "/pma/",
    "/adminer",
    "/server-status",
    "/actuator",
    "/vendor/phpunit",
    "/cgi-bin/",
    "/config.json",
    "/config.php",
    "/backup",
    "/dump.sql",
    "/database.sql",
    "/.bash_history",
    "/id_rsa",
    "/boaform",
    "/hnap1",
    "/owa/",
    "/telescope",
];

/// Whether a path asks for a file that should not be public.
pub fn sensitive(path: &str) -> bool {
    let p = percent_decode(path).to_ascii_lowercase();
    let p = p.split(['?', '#']).next().unwrap_or("");
    SENSITIVE.iter().any(|s| p.contains(s))
        || [".sql", ".bak", ".old", ".swp", ".tar.gz", ".zip", "~"]
            .iter()
            .any(|e| p.ends_with(e))
}

/// What a request tries, from its path and query.
pub fn attacks(path: &str) -> BTreeSet<Attack> {
    // Twice: robots encode what they send twice to get past filters.
    let p = percent_decode(&percent_decode(path)).to_ascii_lowercase();
    let mut out = BTreeSet::new();
    let squeezed: String = p.split_whitespace().collect::<Vec<_>>().join(" ");
    if [
        "union select",
        "union all select",
        "' or '1'='1",
        "\" or \"1\"=\"1",
        " or 1=1",
        "'or'1'='1",
        "sleep(",
        "benchmark(",
        "pg_sleep",
        "waitfor delay",
        "information_schema",
        "extractvalue(",
        "updatexml(",
    ]
    .iter()
    .any(|s| squeezed.contains(s))
    {
        out.insert(Attack::Sql);
    }
    if [
        "<script",
        "javascript:",
        "onerror=",
        "onload=",
        "<svg",
        "alert(",
    ]
    .iter()
    .any(|s| p.contains(s))
    {
        out.insert(Attack::Script);
    }
    if [
        "../",
        "..\\",
        "/etc/passwd",
        "/etc/shadow",
        "win.ini",
        "/proc/self/",
    ]
    .iter()
    .any(|s| p.contains(s))
    {
        out.insert(Attack::Traversal);
    }
    if [
        ";wget ",
        ";curl ",
        "|wget ",
        "|curl ",
        "$(",
        "`",
        "/bin/sh",
        "/bin/bash",
        "cmd.exe",
        "powershell",
        ";id;",
        "|id",
    ]
    .iter()
    .any(|s| p.contains(s))
    {
        out.insert(Attack::Command);
    }
    if p.contains("${jndi:") || p.contains("${env:") || p.contains("${${") {
        out.insert(Attack::Lookup);
    }
    out
}

/// The scanning tools that say what they are.
const SCANNERS: [&str; 20] = [
    "sqlmap",
    "nikto",
    "nmap",
    "masscan",
    "zgrab",
    "nuclei",
    "wpscan",
    "gobuster",
    "dirbuster",
    "ffuf",
    "feroxbuster",
    "wfuzz",
    "acunetix",
    "nessus",
    "openvas",
    "netsparker",
    "whatweb",
    "hydra",
    "l9explore",
    "censysinspect",
];

/// The tool a user agent names, if it is a scanner.
pub fn scanner(user_agent: &str) -> Option<&'static str> {
    let ua = user_agent.to_ascii_lowercase();
    SCANNERS.iter().copied().find(|s| ua.contains(s))
}

fn valid_ip(text: &str) -> Option<String> {
    text.trim_end_matches(['.', ':', ',', ']'])
        .parse::<IpAddr>()
        .ok()
        .map(|ip| ip.to_string())
}

/// Reads a log: SSH and system logins, and web requests in the common
/// or combined format (nginx, Apache, Caddy, Traefik…).
pub fn analyse(text: &str) -> Report {
    let mut report = Report::default();
    let mut by_ip: BTreeMap<String, Source> = BTreeMap::new();
    // Per address: failures counted by each kind of line, the highest wins
    // (the same attempt is often written twice: `Invalid user` then
    // `Failed password for invalid user`).
    let mut counts: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        report.lines += 1;
        let stamp = || stamp(line);
        if let Some(c) = failed().captures(line) {
            let Some(ip) = valid_ip(&c[2]) else { continue };
            report.auth_lines += 1;
            counts.entry(ip.clone()).or_default()[0] += 1;
            let s = by_ip.entry(ip.clone()).or_default();
            s.ip = ip;
            if !c[1].is_empty() {
                s.users.insert(c[1].to_owned());
            }
            s.last = stamp();
            continue;
        }
        if let Some(c) = invalid().captures(line) {
            let Some(ip) = valid_ip(&c[2]) else { continue };
            report.auth_lines += 1;
            counts.entry(ip.clone()).or_default()[1] += 1;
            let s = by_ip.entry(ip.clone()).or_default();
            s.ip = ip;
            if !c[1].is_empty() {
                s.users.insert(c[1].to_owned());
            }
            s.last = stamp();
            continue;
        }
        if let Some(c) = pam().captures(line) {
            let Some(ip) = valid_ip(&c[1]) else { continue };
            report.auth_lines += 1;
            counts.entry(ip.clone()).or_default()[2] += 1;
            let s = by_ip.entry(ip.clone()).or_default();
            s.ip = ip;
            if let Some(u) = c.get(2) {
                s.users.insert(u.as_str().to_owned());
            }
            s.last = stamp();
            continue;
        }
        if let Some(c) = accepted().captures(line) {
            let Some(ip) = valid_ip(&c[3]) else { continue };
            report.auth_lines += 1;
            let s = by_ip.entry(ip.clone()).or_default();
            s.ip = ip;
            s.accepted.push((c[2].to_owned(), c[1].to_owned()));
            s.last = stamp();
            continue;
        }
        if let Some(c) = access().captures(line) {
            let Some(ip) = valid_ip(&c[1]) else { continue };
            report.web_lines += 1;
            let path = c[4].to_owned();
            let status: u16 = c[5].parse().unwrap_or(0);
            let s = by_ip.entry(ip.clone()).or_default();
            s.ip = ip.clone();
            s.requests += 1;
            s.last = c[2].to_owned();
            if let Some(ua) = c.get(6)
                && let Some(tool) = scanner(ua.as_str())
            {
                s.scanner = Some(tool.to_owned());
            }
            let tried = attacks(&path);
            let probe = sensitive(&path);
            if probe {
                s.probes += 1;
                if (200..300).contains(&status)
                    && !report.served.iter().any(|p| p.path == path)
                    && report.served.len() < 50
                {
                    report.served.push(Probe {
                        ip: ip.clone(),
                        path: path.clone(),
                        status,
                    });
                }
            }
            if !tried.is_empty() {
                s.injections += 1;
                s.attacks.extend(tried.iter().copied());
            }
            if (probe || !tried.is_empty()) && s.paths.len() < 5 && !s.paths.contains(&path) {
                s.paths.push(path.chars().take(160).collect());
            }
            if !tried.is_empty() && report.samples.len() < 20 {
                report
                    .samples
                    .push((n + 1, line.chars().take(240).collect()));
            }
        }
    }
    for (ip, c) in counts {
        if let Some(s) = by_ip.get_mut(&ip) {
            s.failures = c.into_iter().max().unwrap_or(0);
        }
    }
    let mut sources: Vec<Source> = by_ip
        .into_values()
        .filter(|s| s.score() > 0 || !s.accepted.is_empty())
        .collect();
    sources.sort_by(|a, b| b.score().cmp(&a.score()).then(a.ip.cmp(&b.ip)));
    report.sources = sources;
    report
}

/// What the log shows, the most worrying first.
pub fn findings(r: &Report) -> Vec<Finding> {
    let mut out = Vec::new();
    let brute: Vec<&Source> = r.sources.iter().filter(|s| s.failures >= BURST).collect();
    if let Some(top) = brute.iter().max_by_key(|s| s.failures) {
        out.push(Finding::new(
            "trace_bruteforce",
            Level::Bad,
            format!("{} × {} ({})", brute.len(), top.ip, top.failures),
        ));
    }
    for s in r.sources.iter().filter(|s| s.failures >= BURST) {
        if let Some((user, _)) = s.accepted.first() {
            out.push(Finding::new(
                "trace_breach",
                Level::Bad,
                format!("{user} ← {} ({})", s.ip, s.failures),
            ));
        }
    }
    let root: Vec<String> = r
        .sources
        .iter()
        .filter(|s| s.accepted.iter().any(|(u, _)| u == "root"))
        .map(|s| s.ip.clone())
        .collect();
    if !root.is_empty() {
        out.push(Finding::new(
            "trace_root_login",
            Level::Warn,
            root.join(", "),
        ));
    }
    let by_password: Vec<String> = r
        .sources
        .iter()
        .flat_map(|s| {
            s.accepted
                .iter()
                .filter(|(_, how)| how == "password" || how.starts_with("keyboard"))
                .map(move |(u, _)| format!("{u}@{}", s.ip))
        })
        .collect();
    if !by_password.is_empty() {
        let mut shown: Vec<String> = by_password.iter().take(5).cloned().collect();
        shown.dedup();
        out.push(Finding::new(
            "trace_password_login",
            Level::Warn,
            shown.join(", "),
        ));
    }
    for p in r.served.iter().take(10) {
        out.push(Finding::new(
            "trace_exposed",
            Level::Bad,
            format!("{} → {}", p.path, p.status),
        ));
    }
    let probes: usize = r.sources.iter().map(|s| s.probes).sum();
    if probes > 0 {
        let who = r.sources.iter().filter(|s| s.probes > 0).count();
        out.push(Finding::new(
            "trace_probes",
            Level::Warn,
            format!("{probes} / {who} IP"),
        ));
    }
    let tried: BTreeSet<Attack> = r
        .sources
        .iter()
        .flat_map(|s| s.attacks.iter().copied())
        .collect();
    if !tried.is_empty() {
        let n: usize = r.sources.iter().map(|s| s.injections).sum();
        let names: Vec<&str> = tried.iter().map(|a| a.name()).collect();
        out.push(Finding::new(
            "trace_injection",
            Level::Warn,
            format!("{n} × {}", names.join(", ")),
        ));
    }
    let tools: BTreeSet<&str> = r
        .sources
        .iter()
        .filter_map(|s| s.scanner.as_deref())
        .collect();
    if !tools.is_empty() {
        out.push(Finding::new(
            "trace_scanners",
            Level::Info,
            tools.into_iter().collect::<Vec<_>>().join(", "),
        ));
    }
    if out.is_empty() && r.auth_lines + r.web_lines > 0 {
        out.push(Finding::new(
            "trace_ok",
            Level::Good,
            format!("{} / {}", r.auth_lines + r.web_lines, r.lines),
        ));
    }
    out.sort_by_key(|f| f.level);
    out
}

/// The addresses worth blocking: those that tried passwords in bursts,
/// looked for secret files, tried injections or announced a scanner.
/// Never a private or local address, so as not to lock oneself out.
pub fn to_block(r: &Report) -> Vec<String> {
    r.sources
        .iter()
        .filter(|s| s.failures >= BURST || s.probes >= 3 || s.injections > 0 || s.scanner.is_some())
        .filter(|s| !is_private(&s.ip))
        .filter(|s| s.ip.parse::<IpAddr>().is_ok())
        .map(|s| s.ip.clone())
        .take(200)
        .collect()
}

/// The rules that block them, and a fail2ban configuration that does it
/// by itself from then on.
pub fn block_rules(r: &Report) -> String {
    let ips = to_block(r);
    let mut out = String::new();
    if !ips.is_empty() {
        out.push_str("# UFW\n");
        for ip in &ips {
            out.push_str(&format!("sudo ufw insert 1 deny from {ip}\n"));
        }
        out.push_str("\n# nftables\nsudo nft add table inet vyron\n");
        out.push_str(
            "sudo nft add chain inet vyron input '{ type filter hook input priority -10; }'\n",
        );
        for ip in &ips {
            let family = if ip.contains(':') { "ip6" } else { "ip" };
            out.push_str(&format!(
                "sudo nft add rule inet vyron input {family} saddr {ip} drop\n"
            ));
        }
        out.push('\n');
    }
    out.push_str("# fail2ban: /etc/fail2ban/jail.local\n[DEFAULT]\nbantime = 1h\nfindtime = 10m\nmaxretry = 5\n\n");
    if r.auth_lines > 0 {
        out.push_str("[sshd]\nenabled = true\n\n");
    }
    if r.web_lines > 0 {
        out.push_str("[nginx-botsearch]\nenabled = true\n\n[apache-badbots]\nenabled = true\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auth_log() -> String {
        let mut log = String::new();
        for i in 0..12 {
            log.push_str(&format!(
                "Dec  7 03:1{}:0{} vps sshd[811]: Failed password for invalid user admin{i} from 203.0.113.50 port 4{i}22 ssh2\n",
                i % 10,
                i % 10
            ));
            log.push_str(&format!(
                "Dec  7 03:1{}:0{} vps sshd[811]: Invalid user admin{i} from 203.0.113.50 port 4{i}22\n",
                i % 10,
                i % 10
            ));
        }
        for _ in 0..6 {
            log.push_str("Dec  7 04:00:01 vps sshd[900]: Failed password for root from 198.51.100.9 port 5000 ssh2\n");
        }
        log.push_str("Dec  7 04:00:09 vps sshd[900]: Accepted password for root from 198.51.100.9 port 5001 ssh2\n");
        log.push_str("Dec  7 09:00:00 vps sshd[901]: Accepted publickey for nora from 192.168.1.20 port 5002 ssh2: ED25519 SHA256:x\n");
        log
    }

    #[test]
    fn passwords_tried_in_bursts_and_a_login_after_them() {
        let r = analyse(&auth_log());
        assert_eq!(r.sources[0].ip, "198.51.100.9", "the breach first");
        let brute = r.sources.iter().find(|s| s.ip == "203.0.113.50").unwrap();
        assert_eq!(brute.failures, 12, "each attempt counted once");
        assert_eq!(brute.users.len(), 12);
        let ids: Vec<&str> = findings(&r).iter().map(|f| f.id).collect();
        for id in [
            "trace_bruteforce",
            "trace_breach",
            "trace_root_login",
            "trace_password_login",
        ] {
            assert!(ids.contains(&id), "{id} in {ids:?}");
        }
        let block = to_block(&r);
        assert!(block.contains(&"203.0.113.50".to_owned()));
        assert!(
            !block.contains(&"192.168.1.20".to_owned()),
            "never a local one"
        );
        let rules = block_rules(&r);
        assert!(rules.contains("sudo ufw insert 1 deny from 203.0.113.50"));
        assert!(rules.contains("[sshd]"));
    }

    #[test]
    fn robots_and_injections_in_a_web_log() {
        let ua = |s: &str| format!("\"-\" \"{s}\"");
        let log = [
            format!(
                "203.0.113.7 - - [07/Dec/2026:10:00:00 +0000] \"GET /.env HTTP/1.1\" 200 512 {}",
                ua("Mozilla/5.0")
            ),
            format!(
                "203.0.113.7 - - [07/Dec/2026:10:00:01 +0000] \"GET /.git/config HTTP/1.1\" 404 0 {}",
                ua("Mozilla/5.0")
            ),
            format!(
                "198.51.100.3 - - [07/Dec/2026:10:00:02 +0000] \"GET /item?id=1%27%20UNION%20SELECT%20password%20FROM%20users-- HTTP/1.1\" 500 0 {}",
                ua("sqlmap/1.8")
            ),
            format!(
                "198.51.100.4 - - [07/Dec/2026:10:00:03 +0000] \"GET /download?f=..%2f..%2fetc%2fpasswd HTTP/1.1\" 400 0 {}",
                ua("curl/8")
            ),
            format!(
                "198.51.100.5 - - [07/Dec/2026:10:00:04 +0000] \"GET /?x=${{jndi:ldap://a/b}} HTTP/1.1\" 404 0 {}",
                ua("-")
            ),
            "192.0.2.1 - - [07/Dec/2026:10:00:05 +0000] \"GET /index.html HTTP/1.1\" 200 1000".to_owned(),
        ]
        .join("\n");
        let r = analyse(&log);
        assert_eq!(r.web_lines, 6);
        assert_eq!(r.served.len(), 1);
        assert_eq!(r.served[0].path, "/.env");
        let sqlmap = r.sources.iter().find(|s| s.ip == "198.51.100.3").unwrap();
        assert_eq!(sqlmap.scanner.as_deref(), Some("sqlmap"));
        assert!(sqlmap.attacks.contains(&Attack::Sql));
        let all: BTreeSet<Attack> = r.sources.iter().flat_map(|s| s.attacks.clone()).collect();
        assert!(all.contains(&Attack::Traversal));
        assert!(all.contains(&Attack::Lookup));
        assert!(
            !r.sources.iter().any(|s| s.ip == "192.0.2.1"),
            "a plain visit is not listed"
        );
        let f = findings(&r);
        assert_eq!(f[0].id, "trace_exposed");
        let ids: Vec<&str> = f.iter().map(|f| f.id).collect();
        for id in ["trace_probes", "trace_injection", "trace_scanners"] {
            assert!(ids.contains(&id), "{id} in {ids:?}");
        }
        assert_eq!(r.samples.len(), 3);
    }

    #[test]
    fn a_time_is_kept_whole_whatever_its_form() {
        for (start, last) in [
            ("Dec  7 03:12:01", "Dec  7 03:12:01"),
            (
                "2026-12-07T10:15:42.123456+00:00",
                "2026-12-07T10:15:42+00:00",
            ),
            ("2026-12-07T10:15:42+0100", "2026-12-07T10:15:42+0100"),
            ("2026-12-07T10:15:42Z", "2026-12-07T10:15:42Z"),
            ("Mon 2026-12-07 10:15:42 UTC", "2026-12-07 10:15:42"),
        ] {
            for what in [
                "Failed password for root from 203.0.113.50 port 4 ssh2",
                "Invalid user nora from 203.0.113.50 port 4",
                "Accepted password for nora from 203.0.113.50 port 4 ssh2",
            ] {
                let r = analyse(&format!("{start} vps sshd[8]: {what}\n"));
                assert_eq!(r.sources[0].last, last, "{start} {what}");
            }
        }
    }

    #[test]
    fn what_is_blocked_is_what_is_called_an_attack() {
        for n in 1..=12 {
            let line = "Dec  7 04:00:01 vps sshd[9]: Failed password for root from 203.0.113.60 port 5 ssh2\n";
            let r = analyse(&line.repeat(n));
            let attack = findings(&r).iter().any(|f| f.id == "trace_bruteforce");
            assert_eq!(attack, !to_block(&r).is_empty(), "{n} failures");
            let worry = r.sources[0].worry();
            assert_eq!(attack, worry == Level::Warn, "{n} failures");
        }
    }

    #[test]
    fn small_pieces() {
        assert_eq!(percent_decode("%2e%2E/a+b"), "../a b");
        assert!(sensitive("/backup/site.tar.gz"));
        assert!(sensitive("/%2Eenv"));
        assert!(!sensitive("/blog/environment-friendly"));
        assert!(attacks("/?q=<script>alert(1)</script>").contains(&Attack::Script));
        assert!(attacks("/?q=hello%20world").is_empty());
        assert!(attacks("/search?q=1%2527%2520or%25201%253D1").contains(&Attack::Sql));
        let quiet = analyse(
            "Dec  7 09:00:00 vps sshd[1]: Accepted publickey for nora from 203.0.113.1 port 1 ssh2\n",
        );
        assert_eq!(findings(&quiet)[0].id, "trace_ok");
        assert!(findings(&analyse("nothing to see")).is_empty());
        assert!(block_rules(&quiet).contains("[sshd]"));
    }
}
