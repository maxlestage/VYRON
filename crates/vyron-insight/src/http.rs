//! The HTTP client: the requests of a `.http` (or `.rest`) file, as
//! REST Client and the IDEs of JetBrains write them, resolved — variables,
//! environments, the responses of named requests — and sent.
//!
//! ```text
//! @host = https://api.example.com
//!
//! ### Log in
//! # @name login
//! POST {{host}}/login
//! Content-Type: application/json
//!
//! {"user": "ada", "password": "{{$processEnv PASSWORD}}"}
//!
//! ### Who am I
//! GET {{host}}/me
//! Authorization: Bearer {{login.response.body.$.token}}
//! ```

use serde_json::Value;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The methods a request line can start with.
pub const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE", "CONNECT",
];

/// The most bytes of a response read.
pub const MOST: u64 = 16 * 1024 * 1024;

/// A request, as written in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The first line of its block (from 0): after `###`, or the top.
    pub start: usize,
    /// The line of its method and address.
    pub line: usize,
    /// Its name: `# @name login`, or else what follows `###`.
    pub name: Option<String>,
    /// Its method.
    pub method: String,
    /// Its address, the lines `?a=1` and `&b=2` after it included.
    pub url: String,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// Its body, as written: maybe `< ./file.json`.
    pub body: String,
}

impl Request {
    /// The name its response is known by in `{{name.response…}}`: only
    /// `# @name`, or a title that is one word.
    pub fn handle(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| {
            !n.is_empty()
                && n.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        })
    }
}

/// A file of requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct File {
    /// Its variables: `@name = value`.
    pub variables: Vec<(String, String)>,
    /// Its requests, in order.
    pub requests: Vec<Request>,
}

impl File {
    /// The request of the block a line is in.
    pub fn at(&self, line: usize) -> Option<&Request> {
        self.requests.iter().rev().find(|r| r.start <= line)
    }

    /// The request named so.
    pub fn named(&self, name: &str) -> Option<&Request> {
        self.requests.iter().find(|r| r.handle() == Some(name))
    }
}

fn is_comment(line: &str) -> bool {
    line.starts_with('#') || line.starts_with("//")
}

/// `# @name login`, `// @name login`: the name.
fn name_tag(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix('#')
        .or_else(|| line.strip_prefix("//"))?
        .trim_start();
    let rest = rest.strip_prefix("@name")?;
    let name = rest.trim_start_matches([' ', '=']).trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// `@name = value`: the name and the value.
fn variable(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix('@')?;
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(char::is_whitespace))
        .then(|| (name.to_owned(), value.trim().to_owned()))
}

/// The method and the address of a request line.
fn request_line(line: &str) -> (String, String) {
    let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let (method, mut url) = if METHODS.contains(&first) {
        (first.to_owned(), rest.trim())
    } else {
        ("GET".to_owned(), line)
    };
    // The version at the end is said by the client.
    if let Some((before, version)) = url.rsplit_once(' ')
        && version.starts_with("HTTP/")
    {
        url = before.trim_end();
    }
    (method, url.to_owned())
}

/// Reads a file of requests.
pub fn parse(text: &str) -> File {
    let mut file = File::default();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        // A block: from its `###` (or the top) to the next one.
        let start = i;
        let mut title = None;
        if let Some(rest) = lines[i].trim_start().strip_prefix("###") {
            let rest = rest.trim();
            if !rest.is_empty() {
                title = Some(rest.to_owned());
            }
            i += 1;
        }
        let end = (i..lines.len())
            .find(|&j| lines[j].trim_start().starts_with("###"))
            .unwrap_or(lines.len());
        let mut name = None;
        let mut j = i;
        // Before the request line: comments, names, variables.
        while j < end {
            let line = lines[j].trim();
            if line.is_empty() {
            } else if let Some(n) = name_tag(line) {
                name = Some(n);
            } else if is_comment(line) {
            } else if let Some(v) = variable(line) {
                file.variables.push(v);
            } else {
                break;
            }
            j += 1;
        }
        if j < end {
            let line = j;
            let (method, mut url) = request_line(lines[j].trim());
            j += 1;
            while j < end {
                let l = lines[j].trim();
                if l.starts_with('?') || l.starts_with('&') {
                    url.push_str(l);
                    j += 1;
                } else {
                    break;
                }
            }
            let mut headers = Vec::new();
            while j < end && !lines[j].trim().is_empty() {
                let l = lines[j].trim();
                if !is_comment(l)
                    && let Some((k, v)) = l.split_once(':')
                {
                    headers.push((k.trim().to_owned(), v.trim().to_owned()));
                }
                j += 1;
            }
            let body: Vec<&str> = lines[j.min(end)..end]
                .iter()
                .copied()
                .skip_while(|l| l.trim().is_empty())
                // A script of JetBrains, run on the response: not sent.
                .take_while(|l| !l.trim_start().starts_with("> {%"))
                .collect();
            let mut body = body.join("\n");
            body.truncate(body.trim_end().len());
            file.requests.push(Request {
                start,
                line,
                name: name.or(title),
                method,
                url,
                headers,
                body,
            });
        }
        i = end;
    }
    file
}

/// The environments of the requests of a folder: `http-client.env.json`,
/// with `http-client.private.env.json` over it (where the secrets are,
/// kept out of Git), in the folder or above it up to `root`. `$shared`
/// is in every one.
pub fn environments(dir: &Path, root: Option<&Path>) -> Vec<(String, HashMap<String, String>)> {
    let mut found: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut shared = HashMap::new();
    let mut at = Some(dir);
    while let Some(d) = at {
        let public = d.join("http-client.env.json");
        let private = d.join("http-client.private.env.json");
        if public.is_file() || private.is_file() {
            for path in [public, private] {
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(Value::Object(envs)) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                for (env, vars) in envs {
                    let Value::Object(vars) = vars else {
                        continue;
                    };
                    let vars: HashMap<String, String> = vars
                        .into_iter()
                        .map(|(k, v)| {
                            let v = match v {
                                Value::String(s) => s,
                                other => other.to_string(),
                            };
                            (k, v)
                        })
                        .collect();
                    if env == "$shared" {
                        shared.extend(vars);
                    } else if let Some((_, known)) = found.iter_mut().find(|(n, _)| *n == env) {
                        known.extend(vars);
                    } else {
                        found.push((env, vars));
                    }
                }
            }
            break;
        }
        if root.is_some_and(|r| d == r) {
            break;
        }
        at = d.parent();
    }
    for (_, vars) in &mut found {
        for (k, v) in &shared {
            vars.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// A request ready to be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// Its method.
    pub method: String,
    /// Its address.
    pub url: String,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// Its body.
    pub body: Vec<u8>,
}

/// A response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Its status: 200.
    pub status: u16,
    /// What it means: OK.
    pub reason: String,
    /// The version of HTTP.
    pub version: String,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// Its body.
    pub body: Vec<u8>,
    /// There was more than [`MOST`].
    pub cut: bool,
    /// From the request to the last byte.
    pub elapsed: Duration,
}

impl Response {
    /// A header, whatever its case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Its body, as JSON, if it is.
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

/// Why a request could not be made ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unready {
    /// It needs the response of this request, not sent yet.
    Needs(String),
    /// Something else: what.
    Other(String),
}

/// What a request is resolved with.
pub struct Context<'a> {
    /// The variables of the file.
    pub variables: &'a [(String, String)],
    /// Those of the environment chosen.
    pub environment: Option<&'a HashMap<String, String>>,
    /// The last responses of the named requests.
    pub responses: &'a HashMap<String, Response>,
    /// The folder of the file, for `< ./body.json`.
    pub dir: Option<&'a Path>,
    /// Which variables of the system (`$processEnv`) may be read.
    pub system: System<'a>,
}

/// Which variables of the system a request may read: they hold secrets,
/// and a `.http` file can send them anywhere.
#[derive(Debug, Clone, Copy, Default)]
pub enum System<'a> {
    /// Every one.
    #[default]
    All,
    /// None: each is written `⟨NAME⟩`, to show the request before.
    Hidden,
    /// Only these.
    Only(&'a [String]),
}

/// The variables of the system a request resolved with
/// [`System::Hidden`] would read.
pub fn system_variables(ready: &Ready) -> Vec<String> {
    let mut texts: Vec<String> = vec![ready.url.clone()];
    for (k, v) in &ready.headers {
        texts.push(k.clone());
        texts.push(v.clone());
    }
    texts.push(String::from_utf8_lossy(&ready.body).into_owned());
    let mut names = Vec::new();
    for text in texts {
        let mut rest = text.as_str();
        while let Some(open) = rest.find('⟨') {
            let after = &rest[open + '⟨'.len_utf8()..];
            let Some(close) = after.find('⟩') else {
                break;
            };
            let name = after[..close].to_owned();
            if !names.contains(&name) {
                names.push(name);
            }
            rest = &after[close..];
        }
    }
    names
}

/// The host a request goes to.
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let place = authority.rsplit_once('@').map_or(authority, |(_, p)| p);
    place.to_ascii_lowercase()
}

/// A variable of the system, as `ctx` allows it.
fn system_variable(var: &str, ctx: &Context, what: String) -> Result<String, Unready> {
    match ctx.system {
        System::Hidden => Ok(format!("⟨{var}⟩")),
        System::Only(allowed) if !allowed.iter().any(|a| a == var) => Err(Unready::Other(what)),
        _ => std::env::var(var).map_err(|_| Unready::Other(what)),
    }
}

/// A random number, without a crate for it.
fn random() -> u64 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    h.finish()
}

/// A UUID of version 4.
fn uuid() -> String {
    let (a, b) = (random(), random());
    let a = (a & 0xffff_ffff_ffff_0fff) | 0x4000;
    let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xffff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

/// A time as ISO 8601, in UTC: `2026-12-06T09:14:02Z`.
pub fn iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // From the days since 1970 to the date (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// A path in JSON: `$.items[0].id`.
fn json_path<'v>(value: &'v Value, path: &str) -> Option<&'v Value> {
    let path = path.strip_prefix('$').unwrap_or(path);
    let mut at = value;
    let mut rest = path;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('.') {
            let end = r.find(['.', '[']).unwrap_or(r.len());
            at = at.get(&r[..end])?;
            rest = &r[end..];
        } else {
            let r = rest.strip_prefix('[')?;
            let end = r.find(']')?;
            let key = r[..end].trim_matches(['\'', '"']);
            at = match key.parse::<usize>() {
                Ok(n) => at.get(n)?,
                Err(_) => at.get(key)?,
            };
            rest = &r[end + 1..];
        }
    }
    Some(at)
}

fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// What `{{…}}` is worth.
fn value_of(inner: &str, ctx: &Context, depth: usize) -> Result<String, Unready> {
    let inner = inner.trim();
    if let Some(dynamic) = inner.strip_prefix('$') {
        let (name, args) = dynamic.split_once(' ').unwrap_or((dynamic, ""));
        let args: Vec<&str> = args.split_whitespace().collect();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        return match name {
            "guid" | "uuid" | "random.uuid" => Ok(uuid()),
            "timestamp" => Ok(now.as_secs().to_string()),
            "isoTimestamp" | "datetime" | "localDatetime" => Ok(iso8601(now.as_secs())),
            "randomInt" | "random.integer" => {
                let a: i64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(0);
                let b: i64 = args.get(1).and_then(|b| b.parse().ok()).unwrap_or(1000);
                if b <= a {
                    return Ok(a.to_string());
                }
                Ok((a + (random() % (b - a) as u64) as i64).to_string())
            }
            "processEnv" => {
                let var = args.first().copied().unwrap_or_default();
                system_variable(
                    var.trim_start_matches('%'),
                    ctx,
                    format!("$processEnv {var}"),
                )
            }
            _ if name.starts_with("env.") => system_variable(&name[4..], ctx, format!("${name}")),
            _ => Err(Unready::Other(format!("${name}"))),
        };
    }
    // The response of a named request: `login.response.body.$.token`.
    if let Some((name, rest)) = inner.split_once(".response.") {
        let Some(response) = ctx.responses.get(name) else {
            return Err(Unready::Needs(name.to_owned()));
        };
        if let Some(path) = rest.strip_prefix("body") {
            let path = path.trim_start_matches('.');
            if path.is_empty() || path == "*" {
                return Ok(String::from_utf8_lossy(&response.body).into_owned());
            }
            let json = response
                .json()
                .ok_or_else(|| Unready::Other(format!("{name}: not JSON")))?;
            return json_path(&json, path)
                .map(shown)
                .ok_or_else(|| Unready::Other(inner.to_owned()));
        }
        if let Some(header) = rest.strip_prefix("headers.") {
            return response
                .header(header)
                .map(str::to_owned)
                .ok_or_else(|| Unready::Other(inner.to_owned()));
        }
        return Err(Unready::Other(inner.to_owned()));
    }
    let value = ctx
        .variables
        .iter()
        .rev()
        .find(|(k, _)| k == inner)
        .map(|(_, v)| v.clone())
        .or_else(|| ctx.environment.and_then(|e| e.get(inner).cloned()))
        .ok_or_else(|| Unready::Other(inner.to_owned()))?;
    // A variable may be made of others.
    if depth < 10 {
        substitute(&value, ctx, depth + 1)
    } else {
        Ok(value)
    }
}

/// The text with its `{{…}}` replaced.
fn substitute(text: &str, ctx: &Context, depth: usize) -> Result<String, Unready> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let Some(close) = rest[open + 2..].find("}}") else {
            break;
        };
        out.push_str(&rest[..open]);
        out.push_str(&value_of(&rest[open + 2..open + 2 + close], ctx, depth)?);
        rest = &rest[open + 2 + close + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The text with its `{{…}}` replaced.
pub fn fill(text: &str, ctx: &Context) -> Result<String, Unready> {
    substitute(text, ctx, 0)
}

/// Makes a request ready: its variables replaced, its body read from its
/// file if it is one.
pub fn resolve(request: &Request, ctx: &Context) -> Result<Ready, Unready> {
    let url = fill(&request.url, ctx)?;
    let url = if url.contains("://") {
        url
    } else {
        format!("http://{url}")
    };
    let headers = request
        .headers
        .iter()
        .map(|(k, v)| Ok((fill(k, ctx)?, fill(v, ctx)?)))
        .collect::<Result<Vec<_>, Unready>>()?;
    let body = request.body.trim();
    let body = if let Some(path) = body.strip_prefix("<@").or_else(|| body.strip_prefix("< ")) {
        let path = path.trim();
        let full = ctx
            .dir
            .map_or_else(|| Path::new(path).to_path_buf(), |d| d.join(path));
        let bytes =
            std::fs::read(&full).map_err(|e| Unready::Other(format!("{}: {e}", full.display())))?;
        if request.body.trim_start().starts_with("<@") {
            fill(&String::from_utf8_lossy(&bytes), ctx)?.into_bytes()
        } else {
            bytes
        }
    } else {
        fill(&request.body, ctx)?.into_bytes()
    };
    Ok(Ready {
        method: request.method.clone(),
        url,
        headers,
        body,
    })
}

/// Sends a request, and reads its response; why not, if it could not be
/// sent. A status of error is a response.
pub fn send(ready: &Ready) -> Result<Response, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent("VYRON")
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .build()
        .into();
    let mut builder = ureq::http::Request::builder()
        .method(ready.method.as_str())
        .uri(ready.url.as_str());
    for (k, v) in &ready.headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    let started = Instant::now();
    let answer = if ready.body.is_empty() {
        let request = builder.body(()).map_err(|e| e.to_string())?;
        agent.run(request)
    } else {
        let request = builder
            .body(ready.body.clone())
            .map_err(|e| e.to_string())?;
        agent.run(request)
    };
    let mut answer = answer.map_err(|e| e.to_string())?;
    let status = answer.status();
    let version = format!("{:?}", answer.version());
    let headers = answer
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let mut body = answer
        .body_mut()
        .with_config()
        .limit(MOST + 1)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let cut = body.len() as u64 > MOST;
    body.truncate(MOST as usize);
    Ok(Response {
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or_default().to_owned(),
        version,
        headers,
        body,
        cut,
        elapsed: started.elapsed(),
    })
}

/// A body as it can be read: JSON indented; nothing when it is not text.
pub fn pretty(body: &[u8]) -> Option<String> {
    if body.contains(&0) {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    if let Ok(json) = serde_json::from_str::<Value>(text)
        && (json.is_object() || json.is_array())
    {
        return serde_json::to_string_pretty(&json).ok();
    }
    Some(text.to_owned())
}

/// The request as a command of `curl`.
pub fn curl(ready: &Ready) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let mut out = String::from("curl");
    if ready.method != "GET" || !ready.body.is_empty() {
        out.push_str(&format!(" -X {}", ready.method));
    }
    out.push_str(&format!(" {}", quote(&ready.url)));
    for (k, v) in &ready.headers {
        out.push_str(&format!(" \\\n  -H {}", quote(&format!("{k}: {v}"))));
    }
    if !ready.body.is_empty() {
        out.push_str(&format!(
            " \\\n  --data-raw {}",
            quote(&String::from_utf8_lossy(&ready.body))
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    const FILE: &str = "@host = localhost:8080
@base = {{host}}/api

### Log in
# @name login
POST {{base}}/login HTTP/1.1
Content-Type: application/json
# a comment among the headers

{
  \"user\": \"ada\"
}

### List
GET {{base}}/items
  ?page=2
  &size=10
Authorization: Bearer {{login.response.body.$.token}}

###
https://example.com/plain
";

    #[test]
    fn reads_requests_names_variables_and_bodies() {
        let f = parse(FILE);
        assert_eq!(f.variables.len(), 2);
        assert_eq!(f.requests.len(), 3);
        let login = &f.requests[0];
        assert_eq!(login.start, 3);
        assert_eq!(login.line, 5);
        assert_eq!(login.name.as_deref(), Some("login"));
        assert_eq!(login.method, "POST");
        assert_eq!(login.url, "{{base}}/login");
        assert_eq!(
            login.headers,
            vec![("Content-Type".into(), "application/json".into())]
        );
        assert_eq!(login.body, "{\n  \"user\": \"ada\"\n}");
        let list = &f.requests[1];
        assert_eq!(list.url, "{{base}}/items?page=2&size=10");
        assert_eq!(list.name.as_deref(), Some("List"));
        assert_eq!(list.handle(), Some("List"));
        assert!(list.body.is_empty());
        let plain = &f.requests[2];
        assert_eq!(
            (plain.method.as_str(), plain.url.as_str()),
            ("GET", "https://example.com/plain")
        );
        assert_eq!(f.at(0).map(|r| r.line), None, "above the first block");
        assert_eq!(f.at(4).map(|r| r.line), Some(5));
        assert_eq!(f.at(17).map(|r| r.line), Some(14));
        assert_eq!(f.named("login").map(|r| r.line), Some(5));
        assert_eq!(parse("").requests.len(), 0);
        assert_eq!(
            parse("GET /a\n\n> {% client.log(1) %}").requests[0].body,
            ""
        );
        assert_eq!(
            Request {
                name: Some("Two words".into()),
                ..f.requests[0].clone()
            }
            .handle(),
            None
        );
    }

    #[test]
    fn resolves_variables_responses_and_dynamic_values() {
        let f = parse(FILE);
        let mut responses = HashMap::new();
        let ctx = Context {
            variables: &f.variables,
            environment: None,
            responses: &responses,
            dir: None,
            system: System::All,
        };
        let login = resolve(&f.requests[0], &ctx).unwrap();
        assert_eq!(login.url, "http://localhost:8080/api/login");
        assert_eq!(
            resolve(&f.requests[1], &ctx),
            Err(Unready::Needs("login".into()))
        );
        responses.insert(
            "login".into(),
            Response {
                status: 200,
                reason: "OK".into(),
                version: "HTTP/1.1".into(),
                headers: vec![("X-Id".into(), "7".into())],
                body: br#"{"token":"abc","items":[{"id":3}]}"#.to_vec(),
                cut: false,
                elapsed: Duration::ZERO,
            },
        );
        let env: HashMap<String, String> = [("who".to_owned(), "{{host}}".to_owned())].into();
        let ctx = Context {
            variables: &f.variables,
            environment: Some(&env),
            responses: &responses,
            dir: None,
            system: System::All,
        };
        let list = resolve(&f.requests[1], &ctx).unwrap();
        assert_eq!(list.headers[0].1, "Bearer abc");
        assert_eq!(
            fill("{{login.response.body.$.items[0].id}}", &ctx).unwrap(),
            "3"
        );
        assert_eq!(fill("{{login.response.headers.x-id}}", &ctx).unwrap(), "7");
        assert_eq!(fill("{{ who }}", &ctx).unwrap(), "localhost:8080");
        assert_eq!(fill("{{$uuid}}", &ctx).unwrap().len(), 36);
        assert_eq!(fill("{{$uuid}}", &ctx).unwrap().as_bytes()[14], b'4');
        assert!(fill("{{$timestamp}}", &ctx).unwrap().parse::<u64>().is_ok());
        let n: i64 = fill("{{$randomInt 5 8}}", &ctx).unwrap().parse().unwrap();
        assert!((5..8).contains(&n));
        assert_eq!(fill("{{nope}}", &ctx), Err(Unready::Other("nope".into())));
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_796_548_442), "2026-12-06T09:14:02Z");
    }

    #[test]
    fn reads_environments_and_bodies_from_files() {
        let dir = std::env::temp_dir().join(format!("vyron-http-{}", std::process::id()));
        let sub = dir.join("requests");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            dir.join("http-client.env.json"),
            r#"{"$shared": {"v": "1"}, "dev": {"host": "localhost", "port": 8080}, "prod": {"host": "example.com", "v": "2"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("http-client.private.env.json"),
            r#"{"dev": {"token": "secret"}}"#,
        )
        .unwrap();
        let envs = environments(&sub, Some(&dir));
        let names: Vec<&str> = envs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["dev", "prod"]);
        assert_eq!(envs[0].1["token"], "secret");
        assert_eq!(envs[0].1["port"], "8080");
        assert_eq!(envs[0].1["v"], "1");
        assert_eq!(envs[1].1["v"], "2");
        std::fs::write(sub.join("body.json"), r#"{"to": "{{host}}"}"#).unwrap();
        let f = parse("POST /x\n\n<@ ./body.json\n\n### raw\nPOST /y\n\n< ./body.json");
        let ctx = Context {
            variables: &[],
            environment: Some(&envs[1].1),
            responses: &HashMap::new(),
            dir: Some(&sub),
            system: System::All,
        };
        assert_eq!(
            resolve(&f.requests[0], &ctx).unwrap().body,
            br#"{"to": "example.com"}"#
        );
        assert_eq!(
            resolve(&f.requests[1], &ctx).unwrap().body,
            br#"{"to": "{{host}}"}"#
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn variables_of_the_system_are_shown_before_they_are_read() {
        let f = parse(
            "POST https://api.example.com/login\nAuthorization: Bearer {{$processEnv HOME}}\n\n{\"who\": \"{{$env.USER}}\"}",
        );
        let responses = HashMap::new();
        let ctx = |system| Context {
            variables: &[],
            environment: None,
            responses: &responses,
            dir: None,
            system,
        };
        // Hidden: written by name, never read.
        let shown = resolve(&f.requests[0], &ctx(System::Hidden)).unwrap();
        assert_eq!(shown.headers[0].1, "Bearer ⟨HOME⟩");
        assert_eq!(system_variables(&shown), ["HOME", "USER"]);
        assert_eq!(host(&shown.url), "api.example.com");
        // Only those allowed are read.
        let home = vec!["HOME".to_owned()];
        assert!(resolve(&f.requests[0], &ctx(System::Only(&home))).is_err());
        let both = vec!["HOME".to_owned(), "USER".to_owned()];
        if let (Ok(h), Ok(_)) = (std::env::var("HOME"), std::env::var("USER")) {
            let ready = resolve(&f.requests[0], &ctx(System::Only(&both))).unwrap();
            assert_eq!(ready.headers[0].1, format!("Bearer {h}"));
        }
        assert_eq!(host("http://nora:pw@LocalHost:8080/a?b"), "localhost:8080");
    }

    #[test]
    fn sends_a_request_and_reads_the_response() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let seen = std::thread::spawn(move || {
            let (stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let reply = r#"{"created":true,"id":42}"#;
            write!(
                reader.get_mut(),
                "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nX-Trace: t1\r\nContent-Length: {}\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            (head, String::from_utf8(body).unwrap())
        });
        let ready = Ready {
            method: "PATCH".into(),
            url: format!("http://127.0.0.1:{port}/items/7"),
            headers: vec![("X-Mine".into(), "yes".into())],
            body: b"{\"name\":\"it's\"}".to_vec(),
        };
        let r = send(&ready).unwrap();
        let (head, body) = seen.join().unwrap();
        assert!(head.starts_with("PATCH /items/7 HTTP/1.1"), "{head}");
        assert!(head.to_ascii_lowercase().contains("x-mine: yes"), "{head}");
        assert_eq!(body, "{\"name\":\"it's\"}");
        assert_eq!((r.status, r.reason.as_str()), (201, "Created"));
        assert_eq!(r.header("x-trace"), Some("t1"));
        assert_eq!(r.json().unwrap()["id"], 42);
        assert_eq!(
            pretty(&r.body).unwrap(),
            "{\n  \"created\": true,\n  \"id\": 42\n}"
        );
        assert_eq!(pretty(b"\0\x01"), None);
        assert_eq!(
            curl(&ready),
            format!(
                "curl -X PATCH 'http://127.0.0.1:{port}/items/7' \\\n  -H 'X-Mine: yes' \\\n  --data-raw '{{\"name\":\"it'\\''s\"}}'"
            )
        );
        // Nobody there: why.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        assert!(
            send(&Ready {
                method: "GET".into(),
                url: format!("http://127.0.0.1:{port}/"),
                headers: Vec::new(),
                body: Vec::new(),
            })
            .is_err()
        );
    }
}
