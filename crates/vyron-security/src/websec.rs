//! Web Security Check: what a web site of one's own tells every browser
//! about how to protect its visitors. One ordinary page load, nothing
//! more: HTTPS and the redirect to it, the security headers (HSTS, CSP,
//! frame protection, `nosniff`, referrer, permissions, isolation), the
//! flags of its cookies, CORS, and the versions it gives away; a score,
//! and the lines of configuration that fix what is missing for the
//! common servers.

use std::time::Duration;

/// How many redirects are followed.
const HOPS: usize = 6;

/// The origin sent, to see whether CORS lets any site in.
pub const PROBE_ORIGIN: &str = "https://origin-check.invalid";

/// One answer on the way to the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    /// The address asked.
    pub url: String,
    /// Its status.
    pub status: u16,
    /// Where it sends, for a redirect.
    pub location: Option<String>,
}

/// The page, as a browser gets it.
#[derive(Debug, Clone, Default)]
pub struct Page {
    /// Its address, after the redirects.
    pub url: String,
    /// Its status.
    pub status: u16,
    /// Its headers, names in lower case.
    pub headers: Vec<(String, String)>,
    /// The redirects on the way, then the page.
    pub chain: Vec<Hop>,
}

impl Page {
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

    /// Whether it was served over HTTPS.
    pub fn https(&self) -> bool {
        self.url.to_ascii_lowercase().starts_with("https://")
    }
}

/// Where the HTTP address of the site leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redirect {
    /// To HTTPS: good.
    ToHttps,
    /// It answers over plain HTTP, with this status.
    Stays(u16),
    /// Nothing answers over HTTP (fine: nothing to fall back to).
    Closed,
    /// Not looked at (the site was asked over HTTP).
    Unknown,
}

/// How a check went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Something a visitor is exposed to.
    Bad,
    /// Worth fixing.
    Warn,
    /// As it should be.
    Good,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// Nothing to add.
    None,
    /// The header is missing.
    Missing,
    /// The header holds this weakness: `unsafe-inline`, a short
    /// `max-age`…
    Weak(String),
    /// Only reported, not enforced (`Content-Security-Policy-Report-Only`).
    ReportOnly,
    /// A cookie without these flags.
    Flags(Vec<&'static str>),
    /// This is given away: `nginx/1.18.0`.
    Disclosed(String),
}

/// One check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// Which: `hsts`, `csp`, `cookie`…
    pub id: &'static str,
    /// How it went.
    pub level: Level,
    /// What was found.
    pub note: Note,
    /// The header as it was, or the cookie's name.
    pub value: Option<String>,
}

/// Every check, in the order shown.
pub const IDS: [&str; 12] = [
    "https",
    "redirect",
    "hsts",
    "csp",
    "frame",
    "nosniff",
    "referrer",
    "permissions",
    "isolation",
    "cors",
    "cookie",
    "disclosure",
];

/// What was found on a site.
#[derive(Debug, Clone)]
pub struct Report {
    /// The page.
    pub page: Page,
    /// Where its HTTP address leads.
    pub redirect: Redirect,
    /// The checks.
    pub checks: Vec<Check>,
}

impl Report {
    /// From 0 to 100.
    pub fn score(&self) -> u32 {
        let lost: u32 = self
            .checks
            .iter()
            .map(|c| match (c.level, c.id) {
                (Level::Good, _) => 0,
                (Level::Bad, "https" | "csp" | "hsts" | "cors") => 20,
                (Level::Bad, _) => 12,
                (Level::Warn, "referrer" | "permissions" | "isolation") => 3,
                (Level::Warn, _) => 6,
            })
            .sum();
        100u32.saturating_sub(lost)
    }

    /// A letter for a score.
    pub fn grade(score: u32) -> char {
        match score {
            90.. => 'A',
            75..=89 => 'B',
            60..=74 => 'C',
            40..=59 => 'D',
            _ => 'F',
        }
    }

    /// The checks that did not go well.
    pub fn failed(&self) -> impl Iterator<Item = &Check> {
        self.checks.iter().filter(|c| c.level != Level::Good)
    }
}

/// An address with its scheme: `example.com` is `https://example.com`.
pub fn normalise(url: &str) -> String {
    let u = url.trim();
    if u.contains("://") {
        u.to_owned()
    } else {
        format!("https://{u}")
    }
}

/// Where a `Location` leads, from `base`.
fn resolve(base: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_owned();
    }
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let host_end = base[scheme_end..]
        .find('/')
        .map_or(base.len(), |i| scheme_end + i);
    if let Some(rest) = location.strip_prefix("//") {
        return format!("{}{rest}", &base[..scheme_end]);
    }
    if location.starts_with('/') {
        return format!("{}{location}", &base[..host_end]);
    }
    let dir = base[host_end..]
        .rfind('/')
        .map_or(host_end, |i| host_end + i);
    format!("{}/{location}", &base[..dir])
}

fn agent() -> ureq::Agent {
    vyron_net::Client::new(vyron_net::Wait::Within(Duration::from_secs(20)))
        .named("Web Security Check")
        .no_redirects()
        .agent()
}

/// One answer, without following it.
fn get(agent: &ureq::Agent, url: &str) -> Result<(u16, Vec<(String, String)>), String> {
    let request = ureq::http::Request::builder()
        .method("GET")
        .uri(url)
        .header("Origin", PROBE_ORIGIN)
        .header("Accept", "text/html,*/*")
        .body(())
        .map_err(|e| e.to_string())?;
    let answer = agent.run(request).map_err(|e| e.to_string())?;
    let headers = answer
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    Ok((answer.status().as_u16(), headers))
}

/// Loads a page as a browser would, following its redirects.
pub fn fetch(url: &str) -> Result<Page, String> {
    let agent = agent();
    let mut url = normalise(url);
    let mut chain = Vec::new();
    for _ in 0..=HOPS {
        let (status, headers) = get(&agent, &url)?;
        let location = headers
            .iter()
            .find(|(k, _)| k == "location")
            .map(|(_, v)| v.clone());
        chain.push(Hop {
            url: url.clone(),
            status,
            location: location.clone(),
        });
        match location {
            Some(to) if (300..400).contains(&status) => url = resolve(&url, &to),
            _ => {
                return Ok(Page {
                    url,
                    status,
                    headers,
                    chain,
                });
            }
        }
    }
    Err(format!("{HOPS}+ redirects"))
}

/// Where the HTTP address of an HTTPS site leads.
pub fn redirect_of(page: &Page) -> Redirect {
    let Some(start) = page.chain.first() else {
        return Redirect::Unknown;
    };
    let Some(rest) = start.url.strip_prefix("https://") else {
        return Redirect::Unknown;
    };
    let agent = agent();
    match get(&agent, &format!("http://{rest}")) {
        Ok((status, headers)) => {
            let to = headers
                .iter()
                .find(|(k, _)| k == "location")
                .map(|(_, v)| v.to_ascii_lowercase());
            if (300..400).contains(&status) && to.is_some_and(|t| t.starts_with("https://")) {
                Redirect::ToHttps
            } else {
                Redirect::Stays(status)
            }
        }
        Err(_) => Redirect::Closed,
    }
}

/// Checks a site: its page, then its HTTP address.
pub fn check(url: &str) -> Result<Report, String> {
    let page = fetch(url)?;
    let redirect = if page.https() {
        redirect_of(&page)
    } else {
        Redirect::Unknown
    };
    Ok(analyse(page, redirect))
}

/// The directives of a policy, by name: `script-src` → its sources.
fn directives(policy: &str) -> Vec<(String, Vec<String>)> {
    policy
        .split(';')
        .filter_map(|d| {
            let mut words = d.split_whitespace();
            let name = words.next()?.to_ascii_lowercase();
            Some((name, words.map(str::to_ascii_lowercase).collect()))
        })
        .collect()
}

/// What is weak in a Content Security Policy.
pub fn csp_weaknesses(policy: &str) -> Vec<String> {
    let all = directives(policy);
    let get = |name: &str| all.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    let mut weak = Vec::new();
    let Some(scripts) = get("script-src").or_else(|| get("default-src")) else {
        weak.push("script-src".to_owned());
        return weak;
    };
    let pinned = scripts
        .iter()
        .any(|s| s.starts_with("'nonce-") || s.starts_with("'sha") || s == "'strict-dynamic'");
    if scripts.iter().any(|s| s == "'unsafe-inline'") && !pinned {
        weak.push("'unsafe-inline'".to_owned());
    }
    if scripts.iter().any(|s| s == "'unsafe-eval'") {
        weak.push("'unsafe-eval'".to_owned());
    }
    for wide in ["*", "http:", "https:", "data:"] {
        if scripts.iter().any(|s| s == wide) {
            weak.push(wide.to_owned());
        }
    }
    if get("object-src").or_else(|| get("default-src")).is_none() {
        weak.push("object-src".to_owned());
    }
    weak
}

/// The flags a cookie lacks.
pub fn cookie_flags(cookie: &str, https: bool) -> (String, Vec<&'static str>) {
    let mut parts = cookie.split(';');
    let name = parts
        .next()
        .and_then(|p| p.split('=').next())
        .unwrap_or("")
        .trim()
        .to_owned();
    let attrs: Vec<String> = parts.map(|p| p.trim().to_ascii_lowercase()).collect();
    let has = |a: &str| {
        attrs
            .iter()
            .any(|x| x == a || x.starts_with(&format!("{a}=")))
    };
    let mut missing = Vec::new();
    if https && !has("secure") {
        missing.push("Secure");
    }
    if !has("httponly") {
        missing.push("HttpOnly");
    }
    if !has("samesite") {
        missing.push("SameSite");
    } else if attrs.iter().any(|x| x == "samesite=none") && !has("secure") {
        missing.push("SameSite=None; Secure");
    }
    (name, missing)
}

/// Whether a cookie name looks like a session or a token.
fn sensitive(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "sess", "sid", "auth", "token", "jwt", "login", "remember", "csrf", "xsrf",
    ]
    .iter()
    .any(|k| n.contains(k))
}

/// A version number in a header: `nginx/1.18.0`, `PHP/8.1.2`.
fn has_version(value: &str) -> bool {
    value
        .split(|c: char| c == '/' || c.is_whitespace())
        .skip(1)
        .any(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
}

/// The headers that say what a site runs on.
const TELLING: [&str; 4] = [
    "X-Powered-By",
    "X-AspNet-Version",
    "X-AspNetMvc-Version",
    "X-Generator",
];

/// The checks of a page.
pub fn analyse(page: Page, redirect: Redirect) -> Report {
    let mut checks = Vec::new();
    let https = page.https();
    let mut push = |id, level, note, value: Option<&str>| {
        checks.push(Check {
            id,
            level,
            note,
            value: value.map(str::to_owned),
        });
    };
    push(
        "https",
        if https { Level::Good } else { Level::Bad },
        Note::None,
        None,
    );
    match redirect {
        Redirect::ToHttps | Redirect::Closed => push("redirect", Level::Good, Note::None, None),
        Redirect::Stays(_) => push("redirect", Level::Bad, Note::None, None),
        Redirect::Unknown => {}
    }
    // HSTS only means something over HTTPS.
    if https {
        match page.header("strict-transport-security") {
            None => push("hsts", Level::Bad, Note::Missing, None),
            Some(v) => {
                let age = v
                    .split(';')
                    .filter_map(|d| {
                        d.trim()
                            .to_ascii_lowercase()
                            .strip_prefix("max-age=")
                            .map(str::to_owned)
                    })
                    .find_map(|a| a.trim_matches('"').parse::<u64>().ok())
                    .unwrap_or(0);
                if age < 15_552_000 {
                    push(
                        "hsts",
                        Level::Warn,
                        Note::Weak(format!("max-age={age}")),
                        Some(v),
                    );
                } else {
                    push("hsts", Level::Good, Note::None, Some(v));
                }
            }
        }
    }
    let csp = page.header("content-security-policy");
    match csp {
        Some(v) => {
            let weak = csp_weaknesses(v);
            if weak.is_empty() {
                push("csp", Level::Good, Note::None, Some(v));
            } else {
                push("csp", Level::Warn, Note::Weak(weak.join(", ")), Some(v));
            }
        }
        None => match page.header("content-security-policy-report-only") {
            Some(v) => push("csp", Level::Warn, Note::ReportOnly, Some(v)),
            None => push("csp", Level::Bad, Note::Missing, None),
        },
    }
    let ancestors = csp.is_some_and(|v| directives(v).iter().any(|(n, _)| n == "frame-ancestors"));
    match page.header("x-frame-options") {
        _ if ancestors => push("frame", Level::Good, Note::None, Some("frame-ancestors")),
        Some(v)
            if matches!(
                v.trim().to_ascii_uppercase().as_str(),
                "DENY" | "SAMEORIGIN"
            ) =>
        {
            push("frame", Level::Good, Note::None, Some(v))
        }
        Some(v) => push("frame", Level::Warn, Note::Weak(v.to_owned()), Some(v)),
        None => push("frame", Level::Bad, Note::Missing, None),
    }
    match page.header("x-content-type-options") {
        Some(v) if v.trim().eq_ignore_ascii_case("nosniff") => {
            push("nosniff", Level::Good, Note::None, Some(v))
        }
        Some(v) => push("nosniff", Level::Warn, Note::Weak(v.to_owned()), Some(v)),
        None => push("nosniff", Level::Warn, Note::Missing, None),
    }
    match page.header("referrer-policy") {
        Some(v)
            if v.to_ascii_lowercase().contains("unsafe-url")
                || v.trim().eq_ignore_ascii_case("no-referrer-when-downgrade") =>
        {
            push("referrer", Level::Warn, Note::Weak(v.to_owned()), Some(v))
        }
        Some(v) => push("referrer", Level::Good, Note::None, Some(v)),
        None => push("referrer", Level::Warn, Note::Missing, None),
    }
    match page.header("permissions-policy") {
        Some(v) => push("permissions", Level::Good, Note::None, Some(v)),
        None => push("permissions", Level::Warn, Note::Missing, None),
    }
    match page.header("cross-origin-opener-policy") {
        Some(v) if !v.trim().eq_ignore_ascii_case("unsafe-none") => {
            push("isolation", Level::Good, Note::None, Some(v))
        }
        Some(v) => push("isolation", Level::Warn, Note::Weak(v.to_owned()), Some(v)),
        None => push("isolation", Level::Warn, Note::Missing, None),
    }
    let allow = page.header("access-control-allow-origin").map(str::trim);
    let credentials = page
        .header("access-control-allow-credentials")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    match allow {
        Some(o) if o.eq_ignore_ascii_case(PROBE_ORIGIN) => push(
            "cors",
            Level::Bad,
            Note::Weak(if credentials {
                "origin + credentials".to_owned()
            } else {
                "origin".to_owned()
            }),
            Some(o),
        ),
        Some("*") if credentials => push(
            "cors",
            Level::Bad,
            Note::Weak("* + credentials".to_owned()),
            Some("*"),
        ),
        Some("*") => push("cors", Level::Warn, Note::Weak("*".to_owned()), Some("*")),
        Some("null") => push(
            "cors",
            Level::Bad,
            Note::Weak("null".to_owned()),
            Some("null"),
        ),
        _ => push("cors", Level::Good, Note::None, allow),
    }
    for cookie in page.all("set-cookie") {
        let (name, missing) = cookie_flags(cookie, https);
        let level = if missing.is_empty() {
            Level::Good
        } else if sensitive(&name)
            && missing
                .iter()
                .any(|m| matches!(*m, "Secure" | "HttpOnly" | "SameSite=None; Secure"))
        {
            Level::Bad
        } else {
            Level::Warn
        };
        let note = if missing.is_empty() {
            Note::None
        } else {
            Note::Flags(missing)
        };
        push("cookie", level, note, Some(&name));
    }
    let mut disclosed = Vec::new();
    if let Some(v) = page.header("server")
        && has_version(v)
    {
        disclosed.push(format!("Server: {v}"));
    }
    for name in TELLING {
        if let Some(v) = page.header(name) {
            disclosed.push(format!("{name}: {v}"));
        }
    }
    if disclosed.is_empty() {
        push("disclosure", Level::Good, Note::None, None);
    } else {
        push(
            "disclosure",
            Level::Warn,
            Note::Disclosed(disclosed.join(" · ")),
            None,
        );
    }
    Report {
        page,
        redirect,
        checks,
    }
}

/// A server whose configuration can be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Server {
    /// `add_header` in a `server` block.
    Nginx,
    /// `Header always set` in `.htaccess` or a virtual host.
    Apache,
    /// `header` in a `Caddyfile`.
    Caddy,
    /// `helmet` in an Express application.
    Express,
    /// A `_headers` file (Netlify, Cloudflare Pages).
    HeadersFile,
}

impl Server {
    /// Every server, in the order offered.
    pub const ALL: [Server; 5] = [
        Server::Nginx,
        Server::Apache,
        Server::Caddy,
        Server::Express,
        Server::HeadersFile,
    ];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Server::Nginx => "nginx",
            Server::Apache => "Apache",
            Server::Caddy => "Caddy",
            Server::Express => "Express",
            Server::HeadersFile => "_headers",
        }
    }

    /// The server a page seems to come from.
    pub fn of(page: &Page) -> Server {
        let server = page.header("server").unwrap_or("").to_ascii_lowercase();
        let powered = page
            .header("x-powered-by")
            .unwrap_or("")
            .to_ascii_lowercase();
        if powered.contains("express") {
            Server::Express
        } else if server.contains("apache") {
            Server::Apache
        } else if server.contains("caddy") {
            Server::Caddy
        } else if server.contains("netlify") || server.contains("cloudflare") {
            Server::HeadersFile
        } else {
            Server::Nginx
        }
    }
}

/// The headers that fix what failed, with a sensible value each.
pub fn wanted(report: &Report) -> Vec<(&'static str, &'static str)> {
    let failed: Vec<&str> = report.failed().map(|c| c.id).collect();
    let mut out = Vec::new();
    for id in failed {
        let header = match id {
            "hsts" => (
                "Strict-Transport-Security",
                "max-age=31536000; includeSubDomains",
            ),
            "csp" => (
                "Content-Security-Policy",
                "default-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'self'",
            ),
            "frame" => ("X-Frame-Options", "SAMEORIGIN"),
            "nosniff" => ("X-Content-Type-Options", "nosniff"),
            "referrer" => ("Referrer-Policy", "strict-origin-when-cross-origin"),
            "permissions" => (
                "Permissions-Policy",
                "camera=(), microphone=(), geolocation=(), interest-cohort=()",
            ),
            "isolation" => ("Cross-Origin-Opener-Policy", "same-origin"),
            _ => continue,
        };
        if !out.contains(&header) {
            out.push(header);
        }
    }
    out
}

/// The configuration that fixes what failed, for a server; empty when it
/// has nothing to add.
pub fn snippet(report: &Report, server: Server) -> String {
    let headers = wanted(report);
    let failed = |id: &str| report.failed().any(|c| c.id == id);
    let disclosure = failed("disclosure");
    let lines = |line: fn(&str, &str) -> String| -> String {
        headers.iter().map(|(k, v)| line(k, v)).collect()
    };
    // The frame of a configuration is written only around something.
    let framed = |start: &str, inside: String, end: &str| {
        if inside.is_empty() {
            inside
        } else {
            format!("{start}{inside}{end}")
        }
    };
    match server {
        Server::Nginx => {
            let mut inside = lines(|k, v| format!("add_header {k} \"{v}\" always;\n"));
            // Its own version, and what the application behind it says.
            if report.page.header("server").is_some_and(has_version) {
                inside.push_str("server_tokens off;\n");
            }
            for name in TELLING {
                if report.page.header(name).is_some() {
                    inside.push_str(&format!(
                        "proxy_hide_header {name};\nfastcgi_hide_header {name};\n"
                    ));
                }
            }
            let mut out = framed("# In the server { } block\n", inside, "");
            if failed("redirect") {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str("# A server { listen 80; } block that sends to HTTPS\nreturn 301 https://$host$request_uri;\n");
            }
            out
        }
        Server::Apache => {
            let mut inside = lines(|k, v| format!("Header always set {k} \"{v}\"\n"));
            if disclosure {
                inside.push_str(
                    "Header always unset X-Powered-By\nServerTokens Prod\nServerSignature Off\n",
                );
            }
            framed(
                "# In .htaccess or the <VirtualHost> (mod_headers)\n",
                inside,
                "",
            )
        }
        Server::Caddy => {
            let mut inside = lines(|k, v| format!("\t{k} \"{v}\"\n"));
            if disclosure {
                inside.push_str("\t-Server\n\t-X-Powered-By\n");
            }
            framed(
                "# In the site block of the Caddyfile\nheader {\n",
                inside,
                "}\n",
            )
        }
        Server::Express => {
            let mut out = String::new();
            if !headers.is_empty() {
                out.push_str(
                    "// npm install helmet\nimport helmet from \"helmet\";\n\napp.use(helmet());\n",
                );
            }
            if disclosure {
                out.push_str("app.disable(\"x-powered-by\");\n");
            }
            if failed("cookie") {
                out.push_str("// Cookies: { secure: true, httpOnly: true, sameSite: \"lax\" }\n");
            }
            out
        }
        Server::HeadersFile => framed("/*\n", lines(|k, v| format!("  {k}: {v}\n")), ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn page(url: &str, headers: &[(&str, &str)]) -> Page {
        Page {
            url: url.to_owned(),
            status: 200,
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), (*v).to_owned()))
                .collect(),
            chain: Vec::new(),
        }
    }

    fn level(r: &Report, id: &str) -> Level {
        r.checks.iter().find(|c| c.id == id).unwrap().level
    }

    #[test]
    fn a_well_kept_site_gets_an_a() {
        let p = page(
            "https://example.com/",
            &[
                (
                    "Strict-Transport-Security",
                    "max-age=63072000; includeSubDomains; preload",
                ),
                (
                    "Content-Security-Policy",
                    "default-src 'self'; script-src 'self' 'nonce-abc' 'unsafe-inline'; object-src 'none'; frame-ancestors 'none'",
                ),
                ("X-Content-Type-Options", "nosniff"),
                ("Referrer-Policy", "no-referrer"),
                ("Permissions-Policy", "camera=()"),
                ("Cross-Origin-Opener-Policy", "same-origin"),
                (
                    "Set-Cookie",
                    "session=abc; Path=/; Secure; HttpOnly; SameSite=Lax",
                ),
                ("Server", "nginx"),
            ],
        );
        let r = analyse(p, Redirect::ToHttps);
        assert!(
            r.failed().next().is_none(),
            "{:?}",
            r.failed().collect::<Vec<_>>()
        );
        assert_eq!(r.score(), 100);
        assert_eq!(Report::grade(r.score()), 'A');
    }

    #[test]
    fn a_bare_site_is_told_what_to_add() {
        let p = page(
            "https://example.com/",
            &[
                ("Strict-Transport-Security", "max-age=300"),
                (
                    "Content-Security-Policy",
                    "script-src 'self' 'unsafe-inline' 'unsafe-eval' https:",
                ),
                ("Access-Control-Allow-Origin", PROBE_ORIGIN),
                ("Access-Control-Allow-Credentials", "true"),
                ("Set-Cookie", "sessionid=abc; Path=/"),
                ("Set-Cookie", "theme=dark; Secure; HttpOnly"),
                ("Server", "nginx/1.18.0 (Ubuntu)"),
                ("X-Powered-By", "PHP/8.1.2"),
            ],
        );
        let r = analyse(p, Redirect::Stays(200));
        assert_eq!(level(&r, "redirect"), Level::Bad);
        let hsts = r.checks.iter().find(|c| c.id == "hsts").unwrap();
        assert_eq!(hsts.note, Note::Weak("max-age=300".into()));
        let csp = r.checks.iter().find(|c| c.id == "csp").unwrap();
        assert_eq!(
            csp.note,
            Note::Weak("'unsafe-inline', 'unsafe-eval', https:, object-src".into())
        );
        assert_eq!(level(&r, "frame"), Level::Bad);
        assert_eq!(level(&r, "cors"), Level::Bad);
        let cookies: Vec<_> = r.checks.iter().filter(|c| c.id == "cookie").collect();
        assert_eq!(cookies[0].level, Level::Bad);
        assert_eq!(
            cookies[0].note,
            Note::Flags(vec!["Secure", "HttpOnly", "SameSite"])
        );
        assert_eq!(cookies[1].level, Level::Warn);
        let disclosed = r.checks.iter().find(|c| c.id == "disclosure").unwrap();
        assert_eq!(
            disclosed.note,
            Note::Disclosed("Server: nginx/1.18.0 (Ubuntu) · X-Powered-By: PHP/8.1.2".into())
        );
        assert_eq!(Report::grade(r.score()), 'F');
        let nginx = snippet(&r, Server::Nginx);
        assert!(
            nginx.contains("add_header X-Frame-Options \"SAMEORIGIN\" always;"),
            "{nginx}"
        );
        assert!(nginx.contains("server_tokens off;"));
        assert!(nginx.contains("return 301 https://$host$request_uri;"));
        assert!(snippet(&r, Server::Express).contains("app.disable(\"x-powered-by\");"));
        assert_eq!(Server::of(&r.page), Server::Nginx);
    }

    /// What a site with every header sends, and these ones too.
    fn complete(more: &[(&str, &str)]) -> Report {
        let mut headers = vec![
            ("Strict-Transport-Security", "max-age=63072000"),
            (
                "Content-Security-Policy",
                "default-src 'self'; frame-ancestors 'none'",
            ),
            ("X-Content-Type-Options", "nosniff"),
            ("Referrer-Policy", "no-referrer"),
            ("Permissions-Policy", "camera=()"),
            ("Cross-Origin-Opener-Policy", "same-origin"),
        ];
        headers.extend_from_slice(more);
        analyse(page("https://example.com/", &headers), Redirect::ToHttps)
    }

    #[test]
    fn a_site_with_nothing_to_add_has_no_configuration() {
        let mut r = complete(&[]);
        // A closed HTTP address is as good as one that sends to HTTPS.
        for redirect in [Redirect::ToHttps, Redirect::Closed] {
            r = analyse(r.page, redirect.clone());
            assert!(r.failed().next().is_none());
            for server in Server::ALL {
                assert_eq!(snippet(&r, server), "", "{server:?}, {redirect:?}");
            }
        }
    }

    #[test]
    fn a_version_given_away_is_the_only_reason_to_hide_it() {
        let r = complete(&[("Server", "nginx/1.18.0")]);
        assert_eq!(
            snippet(&r, Server::Nginx),
            "# In the server { } block\nserver_tokens off;\n"
        );
        assert!(snippet(&r, Server::Apache).contains("ServerTokens Prod\n"));
        assert!(snippet(&r, Server::Caddy).contains("\t-Server\n"));
        assert_eq!(snippet(&r, Server::HeadersFile), "");

        // Its own version is not said: only the application behind it is.
        let r = complete(&[("Server", "nginx"), ("X-Powered-By", "PHP/8.1.2")]);
        assert_eq!(
            snippet(&r, Server::Nginx),
            "# In the server { } block\nproxy_hide_header X-Powered-By;\nfastcgi_hide_header X-Powered-By;\n"
        );

        // A cookie is put right by the application, not by these servers.
        let r = complete(&[("Set-Cookie", "theme=dark; Secure; SameSite=Lax")]);
        for server in [
            Server::Nginx,
            Server::Apache,
            Server::Caddy,
            Server::HeadersFile,
        ] {
            assert_eq!(snippet(&r, server), "", "{server:?}");
        }
        assert_eq!(
            snippet(&r, Server::Express),
            "// Cookies: { secure: true, httpOnly: true, sameSite: \"lax\" }\n"
        );

        // Nor does it hide a version to send HTTP to HTTPS.
        let r = analyse(r.page, Redirect::Stays(200));
        assert_eq!(
            snippet(&r, Server::Nginx),
            "# A server { listen 80; } block that sends to HTTPS\nreturn 301 https://$host$request_uri;\n"
        );
    }

    #[test]
    fn a_plain_http_site_has_no_hsts_to_check() {
        let r = analyse(page("http://localhost:8000/", &[]), Redirect::Unknown);
        assert_eq!(level(&r, "https"), Level::Bad);
        assert!(
            r.checks
                .iter()
                .all(|c| c.id != "hsts" && c.id != "redirect")
        );
        assert!(!r.checks.iter().any(|c| c.id == "cookie"));
    }

    #[test]
    fn locations_resolve_from_where_they_were_given() {
        assert_eq!(resolve("https://a.com/x/y", "/z"), "https://a.com/z");
        assert_eq!(resolve("https://a.com/x/y", "z"), "https://a.com/x/z");
        assert_eq!(resolve("https://a.com", "/z"), "https://a.com/z");
        assert_eq!(resolve("http://a.com/", "https://b.com/"), "https://b.com/");
        assert_eq!(resolve("https://a.com/x", "//c.com/"), "https://c.com/");
        assert_eq!(normalise(" example.com "), "https://example.com");
    }

    #[test]
    fn follows_redirects_to_the_page() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let mut s = stream.unwrap();
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                // Each answer says it closes its connection, as this server
                // does; otherwise the client may reuse it for the next request
                // and meet a reset.
                let answer = if req.starts_with("GET /old ") {
                    "HTTP/1.1 301 Moved\r\nLocation: /new\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else {
                    let origin = req
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("origin: ")
                                .or_else(|| l.strip_prefix("Origin: "))
                        })
                        .unwrap_or("")
                        .to_owned();
                    format!(
                        "HTTP/1.1 200 OK\r\nX-Frame-Options: DENY\r\nAccess-Control-Allow-Origin: {origin}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                    )
                };
                s.write_all(answer.as_bytes()).unwrap();
            }
        });
        let r = check(&format!("http://127.0.0.1:{port}/old")).unwrap();
        assert_eq!(r.page.chain.len(), 2);
        assert_eq!(r.page.chain[0].status, 301);
        assert_eq!(r.page.url, format!("http://127.0.0.1:{port}/new"));
        assert_eq!(level(&r, "frame"), Level::Good);
        assert_eq!(level(&r, "cors"), Level::Bad);
    }
}
