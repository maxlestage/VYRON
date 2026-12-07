//! Security Lab: a web site of one's own (or one the user is allowed to
//! test) looked at the way an attacker would first look at it, without
//! attacking it. Its pages are visited with plain `GET` requests, inside
//! its own origin and never past the limit chosen; the links that would
//! change something (log out, delete…) are left alone. Every answer is
//! read for what it gives away or forgets: security headers, cookies,
//! versions, error pages and stack traces, secrets in scripts, source maps,
//! directory listings, mixed content, scripts without integrity, password
//! forms over HTTP or in the address, forms without an anti-CSRF token,
//! CORS open to all, personal data and private addresses.
//!
//! A short list of files that should never be public (`.git`, `.env`,
//! database dumps, server status pages…) is asked for, each recognised by
//! its content, not by its status, so that a site answering everything
//! with its home page is not accused.
//!
//! And the session tokens of the site, collected or pasted, are measured:
//! how many bits of chance they hold, whether they repeat or follow each
//! other.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What is kept of an answer's body, at most.
const KEPT: u64 = 2 << 20;

/// Why a request was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A page of the site, visited.
    Visit,
    /// A file that should not be public, asked for.
    Probe,
    /// A token, collected.
    Token,
}

/// A request and its answer.
#[derive(Debug, Clone)]
pub struct Exchange {
    /// Its number, from 1.
    pub id: usize,
    /// Why it was made.
    pub source: Source,
    /// Its method (always `GET`).
    pub method: &'static str,
    /// Its address.
    pub url: String,
    /// The status of the answer (0: none came).
    pub status: u16,
    /// Its headers, names in lower case.
    pub headers: Vec<(String, String)>,
    /// Its body, as text (cut at 2 MB).
    pub body: String,
    /// Its size, in bytes.
    pub size: usize,
    /// How long it took.
    pub millis: u64,
    /// Why there is no answer.
    pub error: Option<String>,
}

impl Exchange {
    /// A header, whatever its case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Every value of a header.
    pub fn all(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// Its type, without its parameters.
    pub fn content_type(&self) -> String {
        self.header("content-type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    }

    /// Whether it is a page of HTML.
    pub fn is_html(&self) -> bool {
        let t = self.content_type();
        t.contains("html")
            || (t.is_empty()
                && self
                    .body
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("<!doctype html"))
    }

    /// Whether it is JavaScript.
    pub fn is_script(&self) -> bool {
        self.content_type().contains("javascript") || path_of(&self.url).ends_with(".js")
    }

    /// The request as a `.http` file of VYRON's HTTP client, to send again
    /// and change.
    pub fn as_http(&self) -> String {
        format!(
            "### {} {}\n{} {}\nUser-Agent: VYRON Security Lab\nAccept: */*\n",
            self.method, self.status, self.method, self.url
        )
    }

    /// The answer as text: status line, headers, body.
    pub fn answer_text(&self) -> String {
        let mut out = format!("HTTP {}\n", self.status);
        for (k, v) in &self.headers {
            out.push_str(&format!("{k}: {v}\n"));
        }
        out.push('\n');
        out.push_str(&self.body);
        out
    }
}

// ── Addresses ────────────────────────────────────────────────────────

/// The origin of an address: `https://shop.example:8443`, without the
/// default port.
pub fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?.to_ascii_lowercase();
    if authority.is_empty() {
        return None;
    }
    let authority = match (
        scheme.as_str(),
        authority.strip_suffix(":80"),
        authority.strip_suffix(":443"),
    ) {
        ("http", Some(a), _) | ("https", _, Some(a)) => a.to_owned(),
        _ => authority,
    };
    Some(format!("{scheme}://{authority}"))
}

/// The host of an address, without its port.
pub fn host(url: &str) -> String {
    let o = origin(url).unwrap_or_default();
    let a = o.split_once("://").map_or("", |(_, a)| a);
    if let Some(rest) = a.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("").to_owned();
    }
    a.split(':').next().unwrap_or("").to_owned()
}

/// Whether an address is of this computer or a private network: a site in
/// development, tested without asking anyone.
pub fn is_local(url: &str) -> bool {
    let h = host(url);
    if h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".test")
        || h.ends_with(".local")
        || h == "::1"
    {
        return true;
    }
    let parts: Vec<u8> = h.split('.').filter_map(|p| p.parse().ok()).collect();
    if parts.len() == 4 && h.split('.').count() == 4 {
        return matches!(
            (parts[0], parts[1]),
            (127, _) | (10, _) | (192, 168) | (169, 254)
        ) || (parts[0] == 172 && (16..=31).contains(&parts[1]));
    }
    false
}

/// The path of an address, without its query.
pub fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let path = rest.find('/').map_or("/", |i| &rest[i..]);
    path.split(['?', '#']).next().unwrap_or("/")
}

/// An address read from `base`, without its fragment.
pub fn join(base: &str, link: &str) -> Option<String> {
    let link = link.trim();
    let link = link.split('#').next().unwrap_or("");
    let lower = link.to_ascii_lowercase();
    if link.is_empty()
        || ["javascript:", "mailto:", "tel:", "data:", "blob:", "about:"]
            .iter()
            .any(|p| lower.starts_with(p))
    {
        return None;
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(link.to_owned());
    }
    let o = origin(base)?;
    if let Some(rest) = link.strip_prefix("//") {
        let scheme = o.split("://").next().unwrap_or("https");
        return Some(format!("{scheme}://{rest}"));
    }
    if link.starts_with('/') {
        return Some(format!("{o}{link}"));
    }
    let base_path = path_of(base);
    let dir = &base_path[..base_path.rfind('/').map_or(0, |i| i + 1)];
    let dir = if dir.is_empty() { "/" } else { dir };
    if let Some(q) = link.strip_prefix('?') {
        return Some(format!("{o}{base_path}?{q}"));
    }
    // `a/../b`, `./c`.
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    let (link_path, query) = match link.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (link, None),
    };
    for p in link_path.split('/') {
        match p {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let mut out = format!("{o}/{}", parts.join("/"));
    if link_path.ends_with('/') && !out.ends_with('/') {
        out.push('/');
    }
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    Some(out)
}

/// Whether following a link could change something on the site: it is
/// left alone, even though `GET` should never change anything.
pub fn risky(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let after_origin = lower.split_once("://").map_or(lower.as_str(), |(_, r)| r);
    let tail = after_origin.find('/').map_or("", |i| &after_origin[i..]);
    [
        "logout",
        "log-out",
        "log_out",
        "signout",
        "sign-out",
        "sign_out",
        "delete",
        "remove",
        "destroy",
        "unsubscribe",
        "deactivate",
        "disable",
        "reset",
        "drop",
        "purge",
        "revoke",
        "cancel",
        "/admin/",
        "action=del",
    ]
    .iter()
    .any(|w| tail.contains(w))
}

/// The links of a page of HTML: `href`, `src`, `action`, the URLs of a
/// sitemap, read from `base`.
pub fn links(base: &str, html: &str) -> Vec<String> {
    static ATTR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)\b(?:href|src|action|data-src)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>"']+))"#,
        )
        .unwrap()
    });
    static LOC: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)<loc>\s*([^<\s]+)\s*</loc>").unwrap());
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let found = ATTR
        .captures_iter(html)
        .filter_map(|c| {
            c.get(1)
                .or(c.get(2))
                .or(c.get(3))
                .map(|m| m.as_str().to_owned())
        })
        .chain(LOC.captures_iter(html).map(|c| c[1].to_owned()));
    for raw in found {
        let raw = raw.replace("&amp;", "&");
        if let Some(u) = join(base, &raw)
            && seen.insert(u.clone())
        {
            out.push(u);
        }
    }
    out
}

// ── Visiting ─────────────────────────────────────────────────────────

/// How far the visit goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The most pages visited.
    pub pages: usize,
    /// Whether the files that should not be public are asked for.
    pub probes: bool,
    /// The pause between two requests, so as not to weigh on the site.
    pub pause: Duration,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            pages: 100,
            probes: true,
            pause: Duration::from_millis(50),
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent("VYRON Security Lab")
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
}

/// One `GET`, without following redirects.
pub fn fetch(agent: &ureq::Agent, url: &str, id: usize, source: Source) -> Exchange {
    let start = Instant::now();
    let mut ex = Exchange {
        id,
        source,
        method: "GET",
        url: url.to_owned(),
        status: 0,
        headers: Vec::new(),
        body: String::new(),
        size: 0,
        millis: 0,
        error: None,
    };
    let request = match ureq::http::Request::builder()
        .method("GET")
        .uri(url)
        .header("Accept", "text/html,application/xhtml+xml,*/*;q=0.8")
        .body(())
    {
        Ok(r) => r,
        Err(e) => {
            ex.error = Some(e.to_string());
            return ex;
        }
    };
    match agent.run(request) {
        Ok(mut answer) => {
            ex.status = answer.status().as_u16();
            ex.headers = answer
                .headers()
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_ascii_lowercase(),
                        String::from_utf8_lossy(v.as_bytes()).into_owned(),
                    )
                })
                .collect();
            match answer.body_mut().with_config().limit(KEPT).read_to_vec() {
                Ok(bytes) => {
                    ex.size = bytes.len();
                    ex.body = String::from_utf8_lossy(&bytes).into_owned();
                }
                Err(e) => ex.error = Some(e.to_string()),
            }
        }
        Err(e) => ex.error = Some(e.to_string()),
    }
    ex.millis = start.elapsed().as_millis() as u64;
    ex
}

/// A file that should not be public: where it would be, and how its
/// content is recognised.
pub struct Probe {
    /// Its path.
    pub path: &'static str,
    /// The issue raised when it is served.
    pub id: &'static str,
    /// Whether an answer is that file.
    pub matches: fn(&Exchange) -> bool,
}

fn body_has(ex: &Exchange, words: &[&str]) -> bool {
    ex.status == 200 && words.iter().any(|w| ex.body.contains(w))
}

/// The files asked for.
pub const PROBES: &[Probe] = &[
    Probe {
        path: "/.git/HEAD",
        id: "exposed_git",
        matches: |e| {
            e.status == 200
                && (e.body.starts_with("ref: refs/")
                    || (e.body.trim().len() == 40
                        && e.body.trim().chars().all(|c| c.is_ascii_hexdigit())))
        },
    },
    Probe {
        path: "/.git/config",
        id: "exposed_git",
        matches: |e| body_has(e, &["[core]"]) && e.body.contains("repositoryformatversion"),
    },
    Probe {
        path: "/.svn/entries",
        id: "exposed_git",
        matches: |e| {
            e.status == 200
                && (e.body.starts_with("10\n")
                    || e.body.starts_with("12\n")
                    || e.body.contains("svn:wc"))
        },
    },
    Probe {
        path: "/.env",
        id: "exposed_env",
        matches: |e| {
            e.status == 200
                && !e.is_html()
                && e.body
                    .lines()
                    .filter(|l| {
                        let l = l.trim();
                        l.split_once('=').is_some_and(|(k, _)| {
                            !k.is_empty()
                                && k.chars().all(|c| {
                                    c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'
                                })
                        })
                    })
                    .count()
                    >= 1
        },
    },
    Probe {
        path: "/.DS_Store",
        id: "exposed_listing",
        matches: |e| e.status == 200 && e.body.contains("Bud1"),
    },
    Probe {
        path: "/backup.sql",
        id: "exposed_dump",
        matches: |e| body_has(e, &["CREATE TABLE", "INSERT INTO"]) && !e.is_html(),
    },
    Probe {
        path: "/dump.sql",
        id: "exposed_dump",
        matches: |e| body_has(e, &["CREATE TABLE", "INSERT INTO"]) && !e.is_html(),
    },
    Probe {
        path: "/wp-config.php.bak",
        id: "exposed_config",
        matches: |e| body_has(e, &["DB_PASSWORD"]),
    },
    Probe {
        path: "/config.php.bak",
        id: "exposed_config",
        matches: |e| {
            body_has(e, &["<?php"]) && (e.body.contains("password") || e.body.contains("PASSWORD"))
        },
    },
    Probe {
        path: "/.aws/credentials",
        id: "exposed_config",
        matches: |e| body_has(e, &["aws_access_key_id"]),
    },
    Probe {
        path: "/.npmrc",
        id: "exposed_config",
        matches: |e| body_has(e, &["_authToken", "_auth="]),
    },
    Probe {
        path: "/docker-compose.yml",
        id: "exposed_config",
        matches: |e| body_has(e, &["services:"]) && !e.is_html(),
    },
    Probe {
        path: "/.htpasswd",
        id: "exposed_config",
        matches: |e| body_has(e, &[":$apr1$", ":{SHA}", ":$2y$"]),
    },
    Probe {
        path: "/server-status",
        id: "exposed_status",
        matches: |e| body_has(e, &["Apache Server Status", "Server uptime"]),
    },
    Probe {
        path: "/phpinfo.php",
        id: "exposed_status",
        matches: |e| body_has(e, &["phpinfo()", "PHP Version"]) && e.body.contains("<table"),
    },
    Probe {
        path: "/actuator/env",
        id: "exposed_status",
        matches: |e| body_has(e, &["propertySources", "activeProfiles"]),
    },
    Probe {
        path: "/.well-known/security.txt",
        id: "security_txt",
        // The issue is when it is missing: see `analyse`.
        matches: |e| e.status == 200 && e.body.to_ascii_lowercase().contains("contact:"),
    },
];

/// Visits a site from `start`: its pages inside its origin, breadth
/// first, then the files that should not be public. Each answer is given
/// to `found` as it comes; `stop` ends the visit.
pub fn visit(start: &str, options: Options, stop: &AtomicBool, mut found: impl FnMut(Exchange)) {
    let Some(home) = origin(start) else {
        return;
    };
    let agent = agent();
    let mut queue: VecDeque<String> = VecDeque::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut id = 0;
    let push = |queue: &mut VecDeque<String>, seen: &mut HashSet<String>, url: String| {
        if origin(&url).as_deref() == Some(home.as_str())
            && !risky(&url)
            && seen.insert(url.clone())
        {
            queue.push_back(url);
        }
    };
    push(&mut queue, &mut seen, start.to_owned());
    push(&mut queue, &mut seen, format!("{home}/robots.txt"));
    push(&mut queue, &mut seen, format!("{home}/sitemap.xml"));
    let mut pages = 0;
    while let Some(url) = queue.pop_front() {
        if stop.load(Ordering::Relaxed) || pages >= options.pages {
            break;
        }
        pages += 1;
        id += 1;
        let ex = fetch(&agent, &url, id, Source::Visit);
        if let Some(loc) = ex.header("location").and_then(|l| join(&url, l)) {
            push(&mut queue, &mut seen, loc);
        }
        let ct = ex.content_type();
        if ex.is_html() || ct.contains("xml") || path_of(&url).ends_with(".xml") {
            for l in links(&url, &ex.body) {
                push(&mut queue, &mut seen, l);
            }
        }
        if path_of(&url) == "/robots.txt" && ex.status == 200 {
            for line in ex.body.lines() {
                let l = line.trim();
                let lower = l.to_ascii_lowercase();
                if let Some(rest) = lower.strip_prefix("sitemap:") {
                    let at = l.len() - rest.len();
                    push(&mut queue, &mut seen, l[at..].trim().to_owned());
                }
            }
        }
        found(ex);
        std::thread::sleep(options.pause);
    }
    if options.probes {
        for p in PROBES {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            id += 1;
            found(fetch(
                &agent,
                &format!("{home}{}", p.path),
                id,
                Source::Probe,
            ));
            std::thread::sleep(options.pause);
        }
    }
}

// ── Issues ───────────────────────────────────────────────────────────

/// How serious an issue is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// To fix now: data or access are within reach.
    High,
    /// To fix soon: an attack is easier.
    Medium,
    /// To fix: a weakness, less likely to be used.
    Low,
    /// Worth knowing.
    Info,
}

impl Severity {
    /// Its name, in English.
    pub fn name(self) -> &'static str {
        match self {
            Severity::High => "High",
            Severity::Medium => "Medium",
            Severity::Low => "Low",
            Severity::Info => "Info",
        }
    }
}

/// What an issue is: how serious, its CWE, its category of the OWASP Top
/// 10 (2025).
pub fn kind(id: &str) -> (Severity, u32, &'static str) {
    use Severity::*;
    match id {
        "exposed_git" => (High, 527, "A02"),
        "exposed_env" => (High, 538, "A02"),
        "exposed_dump" => (High, 530, "A02"),
        "exposed_config" => (High, 260, "A02"),
        "secret" => (High, 798, "A04"),
        "password_http" => (High, 319, "A04"),
        "exposed_status" => (Medium, 200, "A02"),
        "exposed_listing" => (Medium, 548, "A01"),
        "directory_listing" => (Medium, 548, "A01"),
        "debug_error" => (Medium, 209, "A10"),
        "cors" => (Medium, 942, "A02"),
        "mixed_content" => (Medium, 319, "A04"),
        "insecure_form" => (Medium, 319, "A04"),
        "password_get" => (Medium, 598, "A06"),
        "cookie" => (Medium, 614, "A02"),
        "missing_csp" => (Medium, 693, "A02"),
        "clickjacking" => (Medium, 1021, "A02"),
        "missing_hsts" => (Medium, 319, "A04"),
        "csrf" => (Low, 352, "A01"),
        "no_sri" => (Low, 353, "A08"),
        "nosniff" => (Low, 693, "A02"),
        "version" => (Low, 200, "A02"),
        "source_map" => (Low, 540, "A02"),
        "internal_ip" => (Low, 200, "A02"),
        "server_error" => (Low, 755, "A10"),
        "email" => (Info, 200, "A02"),
        "comment" => (Info, 615, "A02"),
        "security_txt" => (Info, 1059, "A02"),
        _ => (Info, 0, ""),
    }
}

/// Every issue, the most serious first.
pub const IDS: [&str; 28] = [
    "exposed_git",
    "exposed_env",
    "exposed_dump",
    "exposed_config",
    "secret",
    "password_http",
    "exposed_status",
    "exposed_listing",
    "directory_listing",
    "debug_error",
    "cors",
    "mixed_content",
    "insecure_form",
    "password_get",
    "cookie",
    "missing_csp",
    "clickjacking",
    "missing_hsts",
    "csrf",
    "no_sri",
    "nosniff",
    "version",
    "source_map",
    "internal_ip",
    "server_error",
    "email",
    "comment",
    "security_txt",
];

/// An issue, and where it was seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// What it is (one of [`IDS`]).
    pub id: &'static str,
    /// How serious.
    pub severity: Severity,
    /// Its CWE.
    pub cwe: u32,
    /// Its category of the OWASP Top 10.
    pub owasp: &'static str,
    /// The addresses where it was seen, and what was seen there.
    pub places: Vec<(String, String)>,
}

static RE_ERROR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"(?x)
        Traceback\ \(most\ recent\ call\ last\)
        | Werkzeug\ Debugger
        | Whoops!\ There\ was\ an\ error
        | <title>[^<]*Exception[^<]*</title>
        | \bat\ [a-z]+(\.[A-Za-z0-9_$]+){2,}\([A-Za-z0-9_]+\.java:\d+\)
        | System\.[A-Za-z]+Exception:
        | Fatal\ error</b>:
        | Warning</b>:\ \ ?[a-z_]+\(\)
        | You\ have\ an\ error\ in\ your\ SQL\ syntax
        | SQLSTATE\[[0-9A-Z]+\]
        | \bORA-\d{5}\b
        | PG::[A-Za-z]+Error
        | psycopg2?\.errors\.
        | Unclosed\ quotation\ mark\ after\ the\ character\ string
        | DEBUG\ =\ True
        | Django\ Version:
        | RuntimeException\ in\ [A-Za-z]+\.php
        | at\ Object\.<anonymous>\ \(
        | node:internal/
        ",
    )
    .unwrap()
});

static RE_EMAIL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}").unwrap()
});

static RE_IP: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"\b(?:10\.\d{1,3}|192\.168|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}\b")
        .unwrap()
});

static RE_PASSWORD: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r#"(?i)type\s*=\s*["']?password"#).unwrap());
static RE_CSRF: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r#"(?i)<input[^>]*name\s*=\s*["']?[^"'\s>]*(csrf|xsrf|token|authenticity|nonce|verification)"#,
    )
    .unwrap()
});
static RE_COMMENT: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"(?s)<!--(.*?)-->").unwrap());

static RE_TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"(?is)<(script|link|iframe|img|form|input|audio|video|source|embed|object)\b([^>]*)>",
    )
    .unwrap()
});

static RE_FORM: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"(?is)<form\b([^>]*)>(.*?)</form>").unwrap());

/// The value of an attribute in the attributes of a tag.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let re = regex::Regex::new(&format!(
        r#"(?i)(?:^|\s){name}\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#
    ))
    .ok()?;
    re.captures(attrs)
        .and_then(|c| c.get(1).or(c.get(2)).or(c.get(3)))
        .map(|m| m.as_str().to_owned())
}

fn has_attr(attrs: &str, name: &str) -> bool {
    regex::Regex::new(&format!(r"(?i)(?:^|\s){name}(?:\s*=|\s|$)"))
        .is_ok_and(|re| re.is_match(attrs))
}

fn short(s: &str) -> String {
    let s = s.trim().replace(['\n', '\r', '\t'], " ");
    if s.chars().count() > 120 {
        s.chars().take(119).collect::<String>() + "…"
    } else {
        s
    }
}

/// What an answer gives away or forgets: issue and what was seen.
pub fn passive(ex: &Exchange) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    if ex.status == 0 {
        return out;
    }
    let https = ex.url.to_ascii_lowercase().starts_with("https://");
    let local = is_local(&ex.url);
    let html = ex.is_html();
    let body = ex.body.as_str();

    if html && ex.status < 400 {
        let csp = ex.header("content-security-policy").unwrap_or("");
        if csp.is_empty() {
            out.push(("missing_csp", String::new()));
        }
        let framed = ex.header("x-frame-options").is_some()
            || csp.to_ascii_lowercase().contains("frame-ancestors");
        if !framed {
            out.push(("clickjacking", String::new()));
        }
        if https && !local && ex.header("strict-transport-security").is_none() {
            out.push(("missing_hsts", String::new()));
        }
    }
    if !body.is_empty()
        && ex.status < 400
        && !ex
            .header("x-content-type-options")
            .is_some_and(|v| v.eq_ignore_ascii_case("nosniff"))
    {
        out.push(("nosniff", ex.content_type()));
    }
    for c in ex.all("set-cookie") {
        let (name, missing) = crate::websec::cookie_flags(c, https);
        if !missing.is_empty() {
            out.push(("cookie", format!("{name}: {}", missing.join(", "))));
        }
    }
    for h in [
        "server",
        "x-powered-by",
        "x-aspnet-version",
        "x-aspnetmvc-version",
        "x-generator",
    ] {
        if let Some(v) = ex.header(h)
            && v.chars().any(|c| c.is_ascii_digit())
        {
            out.push(("version", format!("{h}: {v}")));
        }
    }
    let acao = ex.header("access-control-allow-origin").unwrap_or("");
    let credentials = ex
        .header("access-control-allow-credentials")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    if acao.trim() == "null" || (acao.trim() == "*" && credentials) {
        out.push(("cors", format!("Access-Control-Allow-Origin: {acao}")));
    }
    if ex.status >= 500 {
        out.push(("server_error", format!("HTTP {}", ex.status)));
    }
    if let Some(m) = RE_ERROR.find(body) {
        out.push(("debug_error", short(m.as_str())));
    }
    let lower_head: String = body
        .chars()
        .take(4000)
        .collect::<String>()
        .to_ascii_lowercase();
    if lower_head.contains("<title>index of /") || lower_head.contains("directory listing for /") {
        out.push(("directory_listing", String::new()));
    }
    if ex.is_script() || html {
        for (n, line) in body.lines().take(20_000).enumerate() {
            if line.len() > 20_000 {
                continue;
            }
            for s in crate::secrets::find(line) {
                let what = if s.service.is_empty() {
                    "secret"
                } else {
                    s.service
                };
                out.push(("secret", format!("{what} · {} (line {})", s.preview, n + 1)));
            }
        }
    }
    let map_comment = ex.is_script()
        && (body.contains("//# sourceMappingURL=") || body.contains("//@ sourceMappingURL="));
    let map_header = ex
        .header("sourcemap")
        .or(ex.header("x-sourcemap"))
        .is_some();
    if map_comment || map_header {
        out.push(("source_map", String::new()));
    }
    if html {
        let page_origin = origin(&ex.url).unwrap_or_default();
        for c in RE_TAG.captures_iter(body) {
            let tag = c[1].to_ascii_lowercase();
            let attrs = &c[2];
            let src = attr(attrs, "src")
                .or_else(|| attr(attrs, "href"))
                .unwrap_or_default();
            if https && src.to_ascii_lowercase().starts_with("http://") && tag != "a" {
                let stylesheet = tag != "link"
                    || attr(attrs, "rel")
                        .is_some_and(|r| r.to_ascii_lowercase().contains("stylesheet"));
                if stylesheet {
                    out.push(("mixed_content", short(&format!("<{tag} {src}>"))));
                }
            }
            let third = join(&ex.url, &src)
                .and_then(|u| origin(&u))
                .is_some_and(|o| o != page_origin);
            if third && !has_attr(attrs, "integrity") {
                let script = tag == "script";
                let style = tag == "link"
                    && attr(attrs, "rel")
                        .is_some_and(|r| r.to_ascii_lowercase().contains("stylesheet"));
                if script || style {
                    out.push(("no_sri", short(&src)));
                }
            }
        }
        for c in RE_FORM.captures_iter(body) {
            let (attrs, inner) = (&c[1], &c[2]);
            let method = attr(attrs, "method")
                .unwrap_or_else(|| "get".into())
                .to_ascii_lowercase();
            let action = attr(attrs, "action").unwrap_or_default();
            let target = join(&ex.url, &action).unwrap_or_else(|| ex.url.clone());
            let password = RE_PASSWORD.is_match(inner);
            if password && !local && !target.to_ascii_lowercase().starts_with("https://") {
                out.push(("password_http", short(&target)));
            }
            if password && method == "get" {
                out.push(("password_get", short(&target)));
            }
            if https && target.to_ascii_lowercase().starts_with("http://") {
                out.push(("insecure_form", short(&target)));
            }
            if method == "post" {
                let token = RE_CSRF.is_match(inner);
                if !token {
                    out.push(("csrf", short(&target)));
                }
            }
        }
        for c in RE_COMMENT.captures_iter(body) {
            let text = c[1].to_ascii_lowercase();
            if [
                "password", "passwd", "todo", "fixme", "hack", "debug", "api key", "apikey",
                "secret", "admin",
            ]
            .iter()
            .any(|w| text.contains(w))
            {
                out.push(("comment", short(&c[1])));
            }
        }
    }
    if (html || ex.is_script()) && ex.status < 400 {
        for m in RE_EMAIL.find_iter(body).take(20) {
            let e = m.as_str();
            let domain = e.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
            // Files named like addresses: `logo@2x.png`.
            if [
                ".png", ".jpg", ".jpeg", ".svg", ".gif", ".webp", ".js", ".css",
            ]
            .iter()
            .any(|x| domain.ends_with(x))
            {
                continue;
            }
            out.push(("email", e.to_owned()));
        }
        if !local {
            for m in RE_IP.find_iter(body).take(10) {
                out.push(("internal_ip", m.as_str().to_owned()));
            }
        }
    }
    out
}

/// The issues of a visit: every answer read, the files found, gathered by
/// issue, the most serious first.
pub fn analyse(exchanges: &[Exchange]) -> Vec<Issue> {
    let mut by: BTreeMap<&'static str, Vec<(String, String)>> = BTreeMap::new();
    let mut add = |id: &'static str, url: &str, seen: String| {
        let places = by.entry(id).or_default();
        if places.len() < 200 && !places.iter().any(|(u, s)| u == url && *s == seen) {
            places.push((url.to_owned(), seen));
        }
    };
    let mut security_txt = None;
    for ex in exchanges {
        match ex.source {
            Source::Probe => {
                let path = path_of(&ex.url);
                for p in PROBES.iter().filter(|p| p.path == path) {
                    let hit = (p.matches)(ex);
                    if p.id == "security_txt" {
                        security_txt = Some(hit);
                    } else if hit {
                        add(p.id, &ex.url, short(ex.body.lines().next().unwrap_or("")));
                    }
                }
            }
            Source::Visit => {
                for (id, seen) in passive(ex) {
                    add(id, &ex.url, seen);
                }
            }
            Source::Token => {}
        }
    }
    if security_txt == Some(false)
        && let Some(home) = exchanges.first().and_then(|e| origin(&e.url))
    {
        add(
            "security_txt",
            &format!("{home}/.well-known/security.txt"),
            String::new(),
        );
    }
    let mut out: Vec<Issue> = by
        .into_iter()
        .map(|(id, places)| {
            let (severity, cwe, owasp) = kind(id);
            Issue {
                id,
                severity,
                cwe,
                owasp,
                places,
            }
        })
        .collect();
    out.sort_by_key(|i| {
        (
            i.severity,
            IDS.iter().position(|x| *x == i.id).unwrap_or(99),
        )
    });
    out
}

/// A score out of 100: each kind of issue counted once, by how serious.
pub fn score(issues: &[Issue]) -> u32 {
    let lost: u32 = issues
        .iter()
        .map(|i| match i.severity {
            Severity::High => 25,
            Severity::Medium => 8,
            Severity::Low => 3,
            Severity::Info => 0,
        })
        .sum();
    100u32.saturating_sub(lost)
}

// ── Tokens ───────────────────────────────────────────────────────────

/// How hard tokens are to guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    /// 64 bits of chance or more, none repeated, none following another.
    Strong,
    /// Between 40 and 64 bits.
    Weak,
    /// Under 40 bits, repeated, or one after the other: guessable.
    Guessable,
    /// Too few to say (under 10).
    TooFew,
}

/// What a set of tokens holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Tokens {
    /// How many.
    pub count: usize,
    /// How many different.
    pub unique: usize,
    /// The shortest and the longest.
    pub lengths: (usize, usize),
    /// The characters used.
    pub alphabet: usize,
    /// Bits of chance, measured position by position (bounded by what so
    /// few tokens can show).
    pub measured: f64,
    /// Bits the alphabet and the length could hold at most.
    pub possible: f64,
    /// Positions that never change.
    pub fixed: usize,
    /// Whether they follow one another (numbers that grow by a step).
    pub sequential: bool,
    /// The verdict.
    pub strength: Strength,
}

/// Measures tokens (session ids, CSRF tokens, reset links…).
pub fn measure(tokens: &[String]) -> Tokens {
    let tokens: Vec<&str> = tokens
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    let count = tokens.len();
    let unique = tokens.iter().collect::<HashSet<_>>().len();
    let lengths = (
        tokens.iter().map(|t| t.chars().count()).min().unwrap_or(0),
        tokens.iter().map(|t| t.chars().count()).max().unwrap_or(0),
    );
    let alphabet_set: HashSet<char> = tokens.iter().flat_map(|t| t.chars()).collect();
    // The alphabet it is likely drawn from.
    let alphabet = {
        let a = &alphabet_set;
        let digits = a.iter().all(|c| c.is_ascii_digit());
        let hex = a.iter().all(|c| c.is_ascii_hexdigit());
        let b64 = a
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || "+/=-_".contains(*c));
        if digits {
            10
        } else if hex {
            16
        } else if b64 {
            64
        } else {
            a.len().max(2)
        }
    };
    let chars: Vec<Vec<char>> = tokens.iter().map(|t| t.chars().collect()).collect();
    let mut measured = 0.0;
    let mut fixed = 0;
    for pos in 0..lengths.1 {
        let mut freq: BTreeMap<char, usize> = BTreeMap::new();
        let mut n = 0;
        for c in &chars {
            if let Some(ch) = c.get(pos) {
                *freq.entry(*ch).or_default() += 1;
                n += 1;
            }
        }
        if freq.len() <= 1 {
            fixed += 1;
            continue;
        }
        let h: f64 = freq
            .values()
            .map(|&k| {
                let p = k as f64 / n as f64;
                -p * p.log2()
            })
            .sum();
        // With few samples, a position cannot show more than log2(n) bits:
        // scale up to what the alphabet allows.
        let ceiling = (n as f64).log2().min((alphabet as f64).log2());
        let full = (alphabet as f64).log2();
        measured += if ceiling > 0.0 {
            (h / ceiling).min(1.0) * full
        } else {
            0.0
        };
    }
    let possible = lengths.1 as f64 * (alphabet as f64).log2();
    let numbers: Vec<i128> = tokens
        .iter()
        .filter_map(|t| {
            if t.len() <= 30 && t.chars().all(|c| c.is_ascii_digit()) {
                t.parse().ok()
            } else if t.len() <= 30 && t.chars().all(|c| c.is_ascii_hexdigit()) {
                i128::from_str_radix(t, 16).ok()
            } else {
                None
            }
        })
        .collect();
    let sequential = numbers.len() == count && count >= 3 && {
        let mut sorted = numbers.clone();
        sorted.sort_unstable();
        let steps: Vec<i128> = sorted.windows(2).map(|w| w[1] - w[0]).collect();
        let small = steps.iter().filter(|s| **s > 0 && **s < 1_000_000).count();
        small * 10 >= steps.len() * 8
    };
    let strength = if count < 10 {
        Strength::TooFew
    } else if unique < count || sequential || measured < 40.0 {
        Strength::Guessable
    } else if measured < 64.0 {
        Strength::Weak
    } else {
        Strength::Strong
    };
    Tokens {
        count,
        unique,
        lengths,
        alphabet,
        measured,
        possible,
        fixed,
        sequential,
        strength,
    }
}

/// The names of the cookies an answer sets.
pub fn cookie_names(ex: &Exchange) -> Vec<String> {
    ex.all("set-cookie")
        .iter()
        .filter_map(|c| {
            c.split(';')
                .next()?
                .split_once('=')
                .map(|(k, _)| k.trim().to_owned())
        })
        .collect()
}

/// Asks `url` `n` times, each time as a new visitor, and keeps the value
/// of the cookie `name` it sets.
pub fn collect(url: &str, name: &str, n: usize, stop: &AtomicBool) -> Vec<String> {
    let agent = agent();
    let mut out = Vec::new();
    for i in 0..n {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let ex = fetch(&agent, url, i + 1, Source::Token);
        for c in ex.all("set-cookie") {
            if let Some((k, v)) = c.split(';').next().and_then(|p| p.split_once('='))
                && k.trim() == name
            {
                out.push(v.trim().to_owned());
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    /// A small site of one's own, on this computer.
    type Page = (&'static str, String, Vec<(&'static str, String)>);

    fn site(pages: Vec<Page>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut counter = 0u64;
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    continue;
                }
                loop {
                    let mut l = String::new();
                    if reader.read_line(&mut l).is_err() || l == "\r\n" || l.is_empty() {
                        break;
                    }
                }
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
                counter += 1;
                let (status, body, headers) = match pages.iter().find(|(p, ..)| *p == path) {
                    Some((_, b, h)) => (200, b.replace("{n}", &counter.to_string()), h.clone()),
                    None => (404, "not found".to_owned(), vec![]),
                };
                let mut s = stream;
                let mut head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (k, v) in headers {
                    head.push_str(&format!(
                        "{k}: {}\r\n",
                        v.replace("{n}", &counter.to_string())
                    ));
                }
                let _ = s.write_all(format!("{head}\r\n{body}").as_bytes());
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn reads_addresses() {
        assert_eq!(
            origin("HTTPS://Shop.Example:443/a?b").as_deref(),
            Some("https://shop.example")
        );
        assert_eq!(
            origin("http://localhost:3000/x").as_deref(),
            Some("http://localhost:3000")
        );
        assert_eq!(origin("ftp://x"), None);
        assert!(
            is_local("http://127.0.0.1:8080/")
                && is_local("http://192.168.1.4")
                && is_local("http://app.localhost")
        );
        assert!(!is_local("https://example.com") && !is_local("http://172.32.0.1"));
        let base = "https://a.example/docs/guide/intro.html";
        assert_eq!(
            join(base, "../api/").as_deref(),
            Some("https://a.example/docs/api/")
        );
        assert_eq!(
            join(base, "./x.html#top").as_deref(),
            Some("https://a.example/docs/guide/x.html")
        );
        assert_eq!(
            join(base, "/login?next=/").as_deref(),
            Some("https://a.example/login?next=/")
        );
        assert_eq!(
            join(base, "//cdn.example/a.js").as_deref(),
            Some("https://cdn.example/a.js")
        );
        assert_eq!(join(base, "mailto:a@b.c"), None);
        assert!(
            risky("https://a.example/account/logout") && risky("https://a.example/items/3/delete")
        );
        assert!(!risky("https://delete.example/about"));
        let found = links(
            base,
            r#"<a href="/a">a</a><img src='b.png'><form action=c></form><a href="javascript:x()">"#,
        );
        assert_eq!(
            found,
            [
                "https://a.example/a",
                "https://a.example/docs/guide/b.png",
                "https://a.example/docs/guide/c"
            ]
        );
    }

    #[test]
    fn visits_a_site_and_finds_what_it_gives_away() {
        let home = r#"<!doctype html><html><head><title>Shop</title>
            <script src="https://cdn.example/lib.js"></script>
            <!-- TODO: remove the admin password before release --></head>
            <body><a href="/about">About</a> <a href="/account/logout">Log out</a>
            <a href="https://elsewhere.example/">Out</a>
            <form method="post" action="/login"><input type="password" name="p"></form>
            <p>Write to nora@example.com</p></body></html>"#;
        let about =
            "<!doctype html><html><body><h1>About</h1><a href=\"/broken\">x</a></body></html>";
        let broken =
            "<html><body>Traceback (most recent call last):\n  File \"app.py\"</body></html>";
        let key = format!("AKIA{}", "Q".repeat(16));
        let app_js = format!("const k = \"{key}\";\n//# sourceMappingURL=app.js.map");
        let env = format!("DATABASE_URL=postgres://x\nSECRET_KEY={}\n", "z".repeat(12));
        let html = |s: &str| {
            vec![
                ("Content-Type", "text/html; charset=utf-8".to_owned()),
                ("X-Seen", s.to_owned()),
            ]
        };
        let base = site(vec![
            ("/", home.to_owned(), {
                let mut h = html("home");
                h.push(("Server", "nginx/1.18.0".to_owned()));
                h.push(("Set-Cookie", "session=abc; Path=/".to_owned()));
                h
            }),
            ("/about", about.to_owned(), html("about")),
            ("/broken", broken.to_owned(), html("broken")),
            (
                "/robots.txt",
                "User-agent: *\nSitemap: /sitemap.xml\n".to_owned(),
                vec![],
            ),
            (
                "/sitemap.xml",
                "<urlset><url><loc>/app.js</loc></url></urlset>".to_owned(),
                vec![("Content-Type", "application/xml".to_owned())],
            ),
            (
                "/app.js",
                app_js,
                vec![("Content-Type", "application/javascript".to_owned())],
            ),
            (
                "/.env",
                env,
                vec![("Content-Type", "text/plain".to_owned())],
            ),
            ("/account/logout", "bye".to_owned(), vec![]),
        ]);
        let stop = AtomicBool::new(false);
        let mut seen = Vec::new();
        let options = Options {
            pages: 50,
            probes: true,
            pause: Duration::ZERO,
        };
        visit(&format!("{base}/"), options, &stop, |ex| seen.push(ex));
        let visited: Vec<&str> = seen
            .iter()
            .filter(|e| e.source == Source::Visit)
            .map(|e| path_of(&e.url))
            .collect();
        assert!(
            visited.contains(&"/about")
                && visited.contains(&"/broken")
                && visited.contains(&"/app.js"),
            "{visited:?}"
        );
        assert!(!visited.contains(&"/account/logout"), "never logs out");
        assert!(
            seen.iter().all(|e| e.url.starts_with(&base)),
            "never leaves the site"
        );
        assert_eq!(
            seen.iter().filter(|e| e.source == Source::Probe).count(),
            PROBES.len()
        );

        let issues = analyse(&seen);
        let ids: Vec<&str> = issues.iter().map(|i| i.id).collect();
        for id in [
            "exposed_env",
            "secret",
            "debug_error",
            "source_map",
            "missing_csp",
            "clickjacking",
            "cookie",
            "version",
            "no_sri",
            "comment",
            "email",
            "security_txt",
        ] {
            assert!(ids.contains(&id), "{id} in {ids:?}");
        }
        assert!(!ids.contains(&"exposed_git"), "a 404 is not a file");
        assert!(
            !ids.contains(&"password_http"),
            "a site in development uses HTTP"
        );
        assert_eq!(issues[0].severity, Severity::High);
        let csrf = issues.iter().find(|i| i.id == "csrf").unwrap();
        assert!(csrf.places[0].1.ends_with("/login"));
        let s = score(&issues);
        assert!(s < 50, "{s}");
        let secret = issues.iter().find(|i| i.id == "secret").unwrap();
        assert!(
            !secret.places[0].1.contains(&key),
            "the secret is not shown whole"
        );
    }

    #[test]
    fn a_site_that_answers_everything_is_not_accused() {
        // A single-page app: every path gives its page.
        let page = "<!doctype html><html><body>app</body></html>".to_owned();
        let mut pages = vec![(
            "/",
            page.clone(),
            vec![("Content-Type", "text/html".to_owned())],
        )];
        for p in PROBES {
            pages.push((
                p.path,
                page.clone(),
                vec![("Content-Type", "text/html".to_owned())],
            ));
        }
        let base = site(pages);
        let stop = AtomicBool::new(false);
        let mut seen = Vec::new();
        visit(
            &format!("{base}/"),
            Options {
                pages: 5,
                probes: true,
                pause: Duration::ZERO,
            },
            &stop,
            |ex| seen.push(ex),
        );
        let issues = analyse(&seen);
        assert!(
            issues.iter().all(|i| !i.id.starts_with("exposed")),
            "{issues:?}"
        );
    }

    #[test]
    fn measures_tokens() {
        let random: Vec<String> = (0..60u64)
            .map(|i| {
                // A good mix: 32 hex characters, from a hash of i.
                use sha2::Digest;
                let h = sha2::Sha256::digest(i.to_le_bytes());
                h.iter().take(16).map(|b| format!("{b:02x}")).collect()
            })
            .collect();
        let m = measure(&random);
        assert_eq!((m.count, m.unique, m.alphabet), (60, 60, 16));
        assert_eq!(m.lengths, (32, 32));
        assert!(m.measured > 100.0, "{}", m.measured);
        assert_eq!(m.strength, Strength::Strong);
        let counting: Vec<String> = (1000..1030).map(|i| i.to_string()).collect();
        let m = measure(&counting);
        assert!(m.sequential);
        assert_eq!(m.strength, Strength::Guessable);
        let short: Vec<String> = (0..20).map(|i| format!("ab{}", i % 7)).collect();
        assert_eq!(measure(&short).strength, Strength::Guessable);
        assert_eq!(measure(&random[..5]).strength, Strength::TooFew);
    }

    #[test]
    fn collects_the_session_cookie() {
        let base = site(vec![(
            "/",
            "hi".to_owned(),
            vec![("Set-Cookie", "sid=token{n}; HttpOnly".to_owned())],
        )]);
        let stop = AtomicBool::new(false);
        let got = collect(&format!("{base}/"), "sid", 5, &stop);
        assert_eq!(got.len(), 5);
        assert!(got.iter().all(|t| t.starts_with("token")));
        let m = measure(&got);
        assert_eq!(m.count, 5);
        let ex = fetch(&agent(), &format!("{base}/"), 1, Source::Visit);
        assert_eq!(cookie_names(&ex), ["sid"]);
        assert!(ex.as_http().contains(&format!("GET {base}/")));
    }
}
