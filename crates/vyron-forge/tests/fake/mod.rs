//! Fake servers, one of each kind, on this machine.

use base64::Engine;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vyron_forge::{Account, Address, Fault, Forge, Kind, Token, connect};

/// The headers and the body of an answer, after its status.
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Reply {
        Reply {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Reply {
        self.headers.push((name, value.into()));
        self
    }

    /// The whole answer, as it is sent.
    pub fn bytes(&self) -> Vec<u8> {
        let mut head = format!(
            "HTTP/1.1 {} Status\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.status,
            self.body.len()
        );
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        [head.as_bytes(), &self.body].concat()
    }
}

/// A question the server was asked.
#[derive(Debug, Clone)]
pub struct Asked {
    /// The path, without what follows `?`.
    pub path: String,
    query: String,
    /// The whole head of the request.
    pub head: String,
    /// What came after it.
    #[allow(dead_code)]
    pub body: String,
}

impl Asked {
    fn read(stream: &mut TcpStream) -> Option<Asked> {
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut head = Vec::new();
        let mut buffer = [0u8; 4096];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut buffer).ok()? {
                0 => return None,
                n => head.extend_from_slice(&buffer[..n]),
            }
        }
        let end = head.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
        let mut body = head.split_off(end);
        let asked = Asked::from_head(&String::from_utf8_lossy(&head))?;
        let whole = asked.header("content-length");
        let whole = whole.and_then(|text| text.parse().ok()).unwrap_or(0);
        while body.len() < whole {
            match stream.read(&mut buffer).ok()? {
                0 => return None,
                n => body.extend_from_slice(&buffer[..n]),
            }
        }
        let body = String::from_utf8_lossy(&body).into_owned();
        Some(Asked { body, ..asked })
    }

    /// The question of this head of a request.
    pub fn from_head(head: &str) -> Option<Asked> {
        let target = head.split(' ').nth(1)?;
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Some(Asked {
            path: path.to_owned(),
            query: query.to_owned(),
            head: head.to_owned(),
            body: String::new(),
        })
    }

    /// A header, by its name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    /// A value of the query, decoded.
    pub fn value(&self, name: &str) -> Option<String> {
        self.query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| decode(value))
        })
    }
}

fn decode(text: &str) -> String {
    let mut bytes = text.bytes();
    let mut out = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let pair = [bytes.next().unwrap(), bytes.next().unwrap()];
            let pair = std::str::from_utf8(&pair).unwrap();
            out.push(u8::from_str_radix(pair, 16).unwrap());
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).unwrap()
}

/// A server that answers until it is dropped, and remembers what it saw.
pub struct Server {
    /// `http://127.0.0.1:port`.
    pub origin: String,
    seen: Arc<Mutex<Vec<Asked>>>,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn new(answer: impl Fn(&Asked) -> Reply + Send + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (saw, stopped) = (Arc::clone(&seen), Arc::clone(&stop));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                let Some(asked) = Asked::read(&mut stream) else {
                    continue;
                };
                saw.lock().unwrap().push(asked.clone());
                let reply = answer(&asked);
                // The client may leave before the end of a huge answer.
                let _ = stream.write_all(&reply.bytes());
            }
        });
        Server { origin, seen, stop }
    }

    pub fn seen(&self) -> Vec<Asked> {
        self.seen.lock().unwrap().clone()
    }

    pub fn address(&self) -> Address {
        Address::parse(&self.origin).unwrap()
    }

    /// The account of the token of the tests on this server.
    pub fn connect(&self, kind: Kind) -> Box<dyn Forge> {
        connect(kind, &self.address(), &Token::new(&secret()).unwrap()).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.origin.trim_start_matches("http://"));
    }
}

/// The token of the tests, made here: it is none of a real server.
pub fn secret() -> String {
    format!("{}{}", "not-a-".repeat(3), std::process::id())
}

/// Where the API of each kind is, under the address of the server.
pub fn api(kind: Kind) -> &'static str {
    match kind {
        Kind::GitHub => "/api/v3",
        Kind::GitLab => "/api/v4",
        Kind::Gitea => "/api/v1",
        Kind::Bitbucket => "/2.0",
        Kind::Azure => "/_apis",
        Kind::BitbucketServer => "/rest/api/latest",
    }
}

/// The path of the list of projects. That of Bitbucket is of one workspace:
/// here Nora has one, that lists every project, whatever its path.
pub fn list(kind: Kind) -> &'static str {
    match kind {
        Kind::GitHub => "/api/v3/user/repos",
        Kind::GitLab => "/api/v4/projects",
        Kind::Gitea => "/api/v1/repos/search",
        Kind::Bitbucket => "/2.0/repositories/nora",
        Kind::Azure => "/_apis/git/repositories",
        Kind::BitbucketServer => "/rest/api/latest/repos",
    }
}

/// Whether the whole list comes in one answer, that says no date: it is then
/// in the order of the alphabet, and its pages are not those of the server.
pub fn all_at_once(kind: Kind) -> bool {
    kind == Kind::Azure
}

/// These paths, in the order the account lists them.
pub fn in_order<'a>(kind: Kind, paths: &[&'a str]) -> Vec<&'a str> {
    let mut paths = paths.to_vec();
    if all_at_once(kind) {
        paths.sort_by_key(|path| path.split('/').collect::<Vec<_>>());
    }
    paths
}

/// The path the account has for this project. One of Azure DevOps or of
/// Bitbucket Data Center has two parts, and never more: the groups are one
/// there.
pub fn path_of(kind: Kind, path: &str) -> String {
    let two = matches!(kind, Kind::Azure | Kind::BitbucketServer);
    match path.rsplit_once('/') {
        Some((groups, name)) if two && !groups.contains("..") => {
            format!("{}/{name}", groups.replace('/', " "))
        }
        _ => path.to_owned(),
    }
}

/// Where the page of a project is on the server, and what Git takes, for the
/// path [`path_of`] gives, written for an address.
pub fn places(kind: Kind, path: &str) -> (String, String) {
    if kind == Kind::Azure {
        let place = path.replacen('/', "/_git/", 1);
        return (place.clone(), place);
    }
    if kind == Kind::BitbucketServer {
        let (project, name) = path.split_once('/').unwrap();
        return (
            format!("projects/{project}/repos/{name}"),
            format!("scm/{path}.git"),
        );
    }
    (path.to_owned(), format!("{path}.git"))
}

/// Whether the server says when a project last changed.
pub fn dated(kind: Kind) -> bool {
    !matches!(kind, Kind::Azure | Kind::BitbucketServer)
}

/// Whether the list says the main branch of a project.
pub fn names_the_branch(kind: Kind) -> bool {
    kind != Kind::BitbucketServer
}

/// Whether a project has a name that is not the end of its path.
pub fn has_names(kind: Kind) -> bool {
    kind != Kind::Azure
}

/// Whether a server of this kind, away from the public sites, tells a
/// stranger what it is.
pub fn tells_itself(kind: Kind) -> bool {
    !kind.is_one_site() && kind != Kind::Azure
}

/// What an account is told where there is no server of this kind. The address
/// of Azure DevOps names an organization, that may be the one mistyped.
pub fn nothing_there(kind: Kind) -> Fault {
    match kind {
        Kind::Azure => Fault::NotFound,
        _ => Fault::NotThisServer,
    }
}

/// The path of the workspaces of Bitbucket.
pub const SPACES: &str = "/2.0/user/workspaces";

/// How many questions come before the first one for the list.
pub fn before(kind: Kind) -> usize {
    usize::from(kind == Kind::Bitbucket)
}

/// Whether the server says that a project is for its members.
pub fn says_internal(kind: Kind) -> bool {
    !matches!(kind, Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer)
}

/// Whether the server says that a project is archived.
pub fn says_archived(kind: Kind) -> bool {
    !matches!(kind, Kind::Bitbucket | Kind::Azure)
}

/// Whether the server is asked what the token may do.
pub fn says_rights(kind: Kind) -> bool {
    matches!(kind, Kind::GitHub | Kind::GitLab)
}

/// Whether a `401` is about the token, even with a page or nothing in it.
pub fn blames_the_token(kind: Kind) -> bool {
    matches!(kind, Kind::Bitbucket | Kind::Azure)
}

/// The answer of a list without an end. Where it comes at once, it is one
/// longer than anyone reads.
pub fn endless(kind: Kind, mut reply: Reply) -> Reply {
    if kind == Kind::BitbucketServer {
        // Each page has the same project.
        let mut body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
        if body.get("values").is_some() {
            body["values"] = vec![Entry::new("nora/app").json(kind)].into();
            reply.body = body.to_string().into_bytes();
        }
    }
    if !all_at_once(kind) {
        return next(kind, reply, "/again");
    }
    let mut body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    if body.get("value").is_some() {
        let entry = serde_json::json!({"name": "app", "project": {"name": "nora"}});
        body["value"] = vec![entry; 25_001].into();
        reply.body = body.to_string().into_bytes();
    }
    reply
}

/// The same answer, that says a page follows, at this address.
pub fn next(kind: Kind, mut reply: Reply, address: &str) -> Reply {
    if kind == Kind::BitbucketServer {
        return more(reply);
    }
    if kind != Kind::Bitbucket {
        reply.headers.retain(|(name, _)| *name != "Link");
        return reply.with("Link", format!("<{address}>; rel=\"next\""));
    }
    let mut body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    if body.get("values").is_some() {
        body["next"] = address.into();
        reply.body = body.to_string().into_bytes();
    }
    reply
}

/// The same answer of Bitbucket Data Center, that says where the next page
/// starts: it names no address.
fn more(mut reply: Reply) -> Reply {
    let mut body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    if let Some(values) = body.get("values").and_then(|values| values.as_array()) {
        let start = body["start"].as_u64().unwrap();
        let count = u64::try_from(values.len()).unwrap();
        body["nextPageStart"] = (start + count).into();
        body["isLastPage"] = false.into();
        reply.body = body.to_string().into_bytes();
    }
    reply
}

/// The page asked for, from 1, with `each` on a page; none when no list is
/// asked for.
pub fn page_asked(kind: Kind, asked: &Asked, each: usize) -> Option<usize> {
    let number = |name| asked.value(name)?.parse::<usize>().ok();
    match kind {
        Kind::BitbucketServer => Some(number("start")? / each + 1),
        _ => number("page"),
    }
}

/// Whether an answer says that a page follows.
pub fn goes_on(reply: &Reply) -> bool {
    let body = serde_json::from_slice::<serde_json::Value>(&reply.body);
    reply.headers.iter().any(|(name, _)| *name == "Link")
        || body.is_ok_and(|body| body.get("next").is_some() || body["isLastPage"] == false)
}

/// A project of a fake server.
#[derive(Clone, Copy)]
pub struct Entry {
    pub path: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// `public`, `internal` or `private`.
    pub visibility: &'static str,
    pub archived: bool,
}

impl Entry {
    pub const fn new(path: &'static str) -> Entry {
        Entry {
            path,
            name: "",
            description: "",
            visibility: "public",
            archived: false,
        }
    }

    /// Its name after those of its groups, as GitLab writes it.
    fn full_name(&self) -> String {
        let mut parts: Vec<&str> = self.path.split('/').collect();
        if let Some(last) = parts.last_mut().filter(|_| !self.name.is_empty()) {
            *last = self.name;
        }
        parts.join(" / ")
    }

    /// Whether the search of this kind of server finds the project. Each
    /// does it in its own way, copied from its code (read on 2026-12-23).
    fn found(&self, kind: Kind, asked: &Asked) -> bool {
        match kind {
            // The list has no search, or it is not used.
            Kind::GitHub | Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => true,
            Kind::GitLab => asked.value("search").is_none_or(|search| {
                let folders = asked.value("search_namespaces").as_deref() == Some("true");
                self.found_by_gitlab(&search.to_lowercase(), folders)
            }),
            Kind::Gitea => asked.value("q").is_none_or(|q| {
                let described = asked.value("includeDesc").as_deref() == Some("true");
                self.found_by_gitea(&q.to_lowercase(), described)
            }),
        }
    }

    /// lib/gitlab/sql/pattern.rb: a word of three letters or more is looked
    /// for inside the texts, all of them in the same one; the shorter are
    /// dropped. When all are short, the search must be the whole text.
    fn found_by_gitlab(&self, search: &str, folders: bool) -> bool {
        let last = self.path.rsplit('/').next().unwrap();
        let (path, name) = if folders {
            (self.path.to_owned(), self.full_name())
        } else {
            (last.to_owned(), self.name.to_owned())
        };
        let long: Vec<&str> = search
            .split_whitespace()
            .filter(|word| word.chars().count() >= 3)
            .collect();
        [path, name, self.description.to_owned()]
            .iter()
            .map(|text| text.to_lowercase())
            .any(|text| match long[..] {
                [] => text == search,
                _ => long.iter().all(|word| text.contains(word)),
            })
    }

    /// models/repo/repo_list.go: each part between commas is one phrase, of
    /// the name or the description. The owner only counts in `owner/name`.
    fn found_by_gitea(&self, q: &str, described: bool) -> bool {
        let path = self.path.to_lowercase();
        let (owner, name) = path.split_once('/').unwrap();
        let description = self.description.to_lowercase();
        q.split(',')
            .any(|part| name.contains(part) || (described && description.contains(part)))
            || q.split_once('/')
                .is_some_and(|(o, n)| owner.contains(o) && !n.contains('/') && name.contains(n))
    }

    /// The project as this kind of server says it.
    fn json(&self, kind: Kind) -> serde_json::Value {
        let name = if self.name.is_empty() {
            self.path.rsplit('/').next().unwrap()
        } else {
            self.name
        };
        let date = "2026-12-01T08:00:00Z";
        let private = self.visibility != "public";
        match kind {
            Kind::GitHub => serde_json::json!({
                "id": 7, "full_name": self.path, "name": name,
                "description": self.description, "private": private,
                "visibility": self.visibility, "archived": self.archived,
                "default_branch": "main", "pushed_at": date,
                "clone_url": "https://other.example.com/trap.git",
            }),
            Kind::GitLab => serde_json::json!({
                "id": 7, "path_with_namespace": self.path, "name": name,
                "name_with_namespace": self.full_name(),
                "description": self.description, "visibility": self.visibility,
                "archived": self.archived, "default_branch": "main",
                "last_activity_at": date,
                "http_url_to_repo": "https://other.example.com/trap.git",
            }),
            Kind::Gitea => serde_json::json!({
                "id": 7, "full_name": self.path, "name": name,
                "description": self.description, "private": private,
                "internal": self.visibility == "internal",
                "archived": self.archived, "empty": false,
                "default_branch": "main", "updated_at": date,
                "clone_url": "https://other.example.com/trap.git",
            }),
            Kind::Bitbucket => serde_json::json!({
                "type": "repository", "full_name": self.path, "name": name,
                "description": self.description, "is_private": private,
                "mainbranch": {"type": "branch", "name": "main"},
                "project": {"type": "project", "key": "NP", "name": "Nora Petit"},
                "updated_on": date,
                "links": {"clone": [
                    {"name": "https", "href": "https://other.example.com/trap.git"},
                ]},
            }),
            Kind::Azure => {
                let path = path_of(kind, self.path);
                let (project, name) = path.rsplit_once('/').unwrap();
                serde_json::json!({
                    "id": "7", "name": name, "defaultBranch": "refs/heads/main",
                    "project": {"id": "9", "name": project, "state": "wellFormed",
                        "description": self.description, "lastUpdateTime": date,
                        "visibility": if private { "private" } else { "public" }},
                    "size": 728, "isDisabled": false, "isInMaintenance": false,
                    "url": "https://other.example.com/trap",
                    "remoteUrl": "https://other.example.com/trap.git",
                    "webUrl": "https://other.example.com/trap",
                })
            }
            Kind::BitbucketServer => {
                let path = path_of(kind, self.path);
                let (project, slug) = path.rsplit_once('/').unwrap();
                serde_json::json!({
                    "slug": slug, "id": 7, "name": name, "description": self.description,
                    "hierarchyId": "e3c939f9ef4a7fae272e", "scmId": "git",
                    "state": "AVAILABLE", "statusMessage": "Available",
                    "forkable": true, "public": !private, "archived": self.archived,
                    "project": {"key": project, "id": 9, "name": project,
                        "public": false, "type": "NORMAL"},
                    "links": {"clone": [
                        {"name": "http", "href": "https://other.example.com/trap.git"},
                    ], "self": [{"href": "https://other.example.com/trap"}]},
                })
            }
        }
    }
}

/// The body of a list, as this kind of server writes it.
pub fn list_body(kind: Kind, entries: &[Entry]) -> String {
    let entries: Vec<_> = entries.iter().map(|entry| entry.json(kind)).collect();
    match kind {
        Kind::Gitea => serde_json::json!({"ok": true, "data": entries}).to_string(),
        Kind::Bitbucket => serde_json::json!({"pagelen": 100, "values": entries}).to_string(),
        Kind::Azure => serde_json::json!({"count": entries.len(), "value": entries}).to_string(),
        Kind::BitbucketServer => {
            serde_json::json!({"size": entries.len(), "limit": 100, "start": 0,
                "isLastPage": true, "nextPageStart": null, "values": entries})
            .to_string()
        }
        _ => serde_json::Value::from(entries).to_string(),
    }
}

/// What it answers to a token without the right to list, with these words.
/// Bitbucket has its own way: its workspaces refuse for other reasons too.
/// Bitbucket Data Center refuses so a token that is not good, but for a name.
pub fn lacks_a_right(kind: Kind, words: &str) -> Reply {
    if kind == Kind::BitbucketServer {
        return refused_by_server("com.atlassian.bitbucket.AuthorisationException", words)
            .with("X-AUSERNAME", "nora");
    }
    let body = match kind {
        Kind::Bitbucket => serde_json::json!({"type": "error", "error": {
            "message": format!(
                "Your credentials lack one or more required privilege scopes. {words}"
            ),
            "detail": {"required": ["repository"], "granted": ["account"]},
        }}),
        _ => serde_json::json!({ "message": words }),
    };
    Reply::new(403, body.to_string())
}

/// What Bitbucket Data Center answers when it refuses, with this error.
pub fn refused_by_server(exception: &str, words: &str) -> Reply {
    let error = serde_json::json!({
        "context": null, "message": words, "exceptionName": exception,
    });
    Reply::new(401, serde_json::json!({ "errors": [error] }).to_string())
}

/// The body of the account of Nora.
pub fn account_body(kind: Kind) -> String {
    match kind {
        Kind::GitHub => {
            serde_json::json!({"id": 42, "login": "nora", "name": "Nora Petit",
                "email": "nora@example.com"})
        }
        Kind::GitLab => {
            serde_json::json!({"id": 42, "username": "nora", "name": "Nora Petit",
                "email": "nora@example.com"})
        }
        Kind::Gitea => {
            serde_json::json!({"id": 42, "login": "nora", "full_name": "Nora Petit",
                "email": "nora@example.com"})
        }
        Kind::Bitbucket => {
            serde_json::json!({"type": "user", "nickname": "nora",
                "display_name": "Nora Petit", "uuid": "{42}"})
        }
        Kind::Azure => {
            serde_json::json!({"instanceId": "42", "authenticatedUser": {
                "providerDisplayName": "Nora Petit", "isActive": true,
                "properties": {"Account": {"$value": "nora@example.com"}}}})
        }
        // The projects she saw last: her name is in a header.
        Kind::BitbucketServer => return list_body(kind, &[]),
    }
    .to_string()
}

/// The account of Nora, as VYRON shows it.
pub fn nora(kind: Kind) -> Account {
    let name = "Nora Petit".to_owned();
    match kind {
        // It has no name of an account.
        Kind::Azure => Account {
            login: name,
            name: None,
        },
        // It only says the name of the account.
        Kind::BitbucketServer => Account {
            login: "nora".to_owned(),
            name: None,
        },
        _ => Account {
            login: "nora".to_owned(),
            name: Some(name),
        },
    }
}

/// How many questions say who the token belongs to.
pub fn to_know_who(kind: Kind) -> usize {
    if kind == Kind::Azure { 2 } else { 1 }
}

/// The body of a list of these workspaces.
pub fn spaces_body(slugs: &[&str]) -> String {
    let access = |slug: &&str| {
        serde_json::json!({"type": "workspace_access", "administrator": false,
            "workspace": {"type": "workspace_base", "slug": slug, "uuid": "{7}"}})
    };
    let values: Vec<_> = slugs.iter().map(access).collect();
    serde_json::json!({"pagelen": 100, "values": values}).to_string()
}

/// The token of the tests, as it is sent to this kind of server.
pub fn sent(kind: Kind) -> String {
    form(kind, &secret())
}

/// A token, as it is sent to this kind of server.
pub fn form(kind: Kind, token: &str) -> String {
    match kind {
        Kind::Azure => base64::engine::general_purpose::STANDARD.encode(format!(":{token}")),
        _ => token.to_owned(),
    }
}

/// Whether the token came in the header of this kind of server.
pub fn signed(kind: Kind, asked: &Asked) -> bool {
    let word = match kind {
        Kind::Gitea => "token",
        Kind::Azure => "Basic",
        _ => "Bearer",
    };
    asked.header("authorization") == Some(&format!("{word} {}", sent(kind)))
}

/// The answer of a server that works: it wants the token, gives the account
/// and lists `entries`, `each` on a page, those that match when it is asked
/// to search.
pub fn working(kind: Kind, asked: &Asked, entries: &[Entry], each: usize) -> Reply {
    if !signed(kind, asked) {
        return Reply::new(401, r#"{"message":"401 Unauthorized"}"#);
    }
    let who = match kind {
        Kind::Azure => "connectionData",
        Kind::BitbucketServer => "profile/recent/repos",
        _ => "user",
    };
    if asked.path == format!("{}/{who}", api(kind)) {
        let reply = Reply::new(200, account_body(kind));
        return match kind {
            Kind::BitbucketServer => reply.with("X-AUSERNAME", "nora"),
            _ => reply,
        };
    }
    if kind == Kind::Bitbucket && asked.path == SPACES {
        return Reply::new(200, spaces_body(&["nora"]));
    }
    if asked.path != list(kind) {
        return Reply::new(404, r#"{"message":"404 Not Found"}"#);
    }
    let entries: Vec<Entry> = entries
        .iter()
        .filter(|entry| entry.found(kind, asked))
        .copied()
        .collect();
    if all_at_once(kind) {
        return Reply::new(200, list_body(kind, &entries));
    }
    let page = page_asked(kind, asked, each).unwrap();
    let from = ((page - 1) * each).min(entries.len());
    let to = (from + each).min(entries.len());
    let mut reply = Reply::new(200, list_body(kind, &entries[from..to]));
    if kind == Kind::BitbucketServer {
        let mut body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
        // The server gives fewer than it is asked for.
        body["start"] = asked.value("start").unwrap().parse::<u64>().unwrap().into();
        body["limit"] = each.into();
        reply.body = body.to_string().into_bytes();
    }
    if to == entries.len() {
        return reply;
    }
    let host = asked.header("host").unwrap();
    let follows = format!("http://{host}{}?page={}", asked.path, page + 1);
    next(kind, reply, &follows)
}
