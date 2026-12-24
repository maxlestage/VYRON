//! Where an online project is: what the person typed or pasted, read once,
//! so that the host shown is the host asked.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// The software of a host: it tells the name a token goes with, and the
/// addresses of its pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// GitHub, or GitHub Enterprise.
    GitHub,
    /// GitLab, on its site or on another server.
    GitLab,
    /// Gitea or Forgejo, Codeberg among them.
    Gitea,
    /// Bitbucket, on its site.
    Bitbucket,
    /// Bitbucket on another server.
    BitbucketServer,
    /// Azure DevOps.
    Azure,
    /// Another one: Git works, no page is known.
    Other,
}

/// Why a text is not the address of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadAddress {
    /// Nothing was typed.
    Empty,
    /// It does not read as an address.
    Unreadable,
    /// `http:`, or another way without encryption.
    NotSecure,
    /// It is a folder of this computer.
    Folder,
    /// The host is there, not the project.
    NoProject,
}

impl std::fmt::Display for BadAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            BadAddress::Empty => "no address",
            BadAddress::Unreadable => "not an address",
            BadAddress::NotSecure => "not a secure address",
            BadAddress::Folder => "a folder of this computer",
            BadAddress::NoProject => "no project in this address",
        })
    }
}

impl std::error::Error for BadAddress {}

/// How a host is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Https,
    /// This computer only.
    Http,
    Ssh,
    /// A folder, for the tests.
    Folder,
}

/// The address of a project. It never holds a password, and the user only
/// for SSH, where it is `git` or the like and no secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    kind: Kind,
    way: Way,
    /// `https://git.example.com:8443`. Not shown outside: a token is not kept
    /// for it, but for the account.
    origin: String,
    /// What a token is kept for; see [`Address::account`].
    account: String,
    /// The path of the project, without `.git`.
    path: Vec<String>,
    /// What Git is given.
    url: String,
    /// What the pasted page showed after the project: a branch, then maybe
    /// a file.
    shown: Vec<String>,
}

/// The longest address read.
const LONGEST: usize = 2_048;

impl Kind {
    /// What a host is, from its name alone, when it tells.
    pub fn of_host(host: &str) -> Option<Kind> {
        let host = host.to_ascii_lowercase();
        let known = match host.as_str() {
            "github.com" | "www.github.com" | "ssh.github.com" => Kind::GitHub,
            "gitlab.com" | "altssh.gitlab.com" => Kind::GitLab,
            "codeberg.org" | "gitea.com" => Kind::Gitea,
            "bitbucket.org" | "altssh.bitbucket.org" => Kind::Bitbucket,
            "dev.azure.com" | "ssh.dev.azure.com" => Kind::Azure,
            h if h.ends_with(".visualstudio.com") => Kind::Azure,
            // A server that has the name of its software in its own.
            h => h.split('.').find_map(|part| match part {
                "github" => Some(Kind::GitHub),
                "gitlab" => Some(Kind::GitLab),
                "gitea" | "forgejo" => Some(Kind::Gitea),
                "bitbucket" => Some(Kind::BitbucketServer),
                _ => None,
            })?,
        };
        Some(known)
    }

    /// Whether the addresses for Git end with `.git`.
    fn ends_with_git(self) -> bool {
        !matches!(self, Kind::Azure | Kind::Other)
    }
}

impl Address {
    /// Reads an address: `https://…`, `ssh://…`, `git@host:owner/name`,
    /// `github.com/owner/name`, or that of a page of the project copied from
    /// the browser. A user and a password in it are left out.
    pub fn parse(text: &str) -> Result<Address, BadAddress> {
        Address::parse_as(text, None)
    }

    /// The same, for a host whose software the person told.
    pub fn parse_as(text: &str, kind: Option<Kind>) -> Result<Address, BadAddress> {
        let text = text.trim();
        let text = text
            .strip_prefix('<')
            .and_then(|t| t.strip_suffix('>'))
            .unwrap_or(text);
        if text.is_empty() {
            return Err(BadAddress::Empty);
        }
        if text.len() > LONGEST || text.chars().any(char::is_control) {
            return Err(BadAddress::Unreadable);
        }
        if let Some((scheme, rest)) = text.split_once("://") {
            return match scheme.to_ascii_lowercase().as_str() {
                "https" => web(rest, true, kind),
                "http" => web(rest, false, kind),
                "ssh" | "git+ssh" | "ssh+git" => ssh(rest, kind),
                "file" => Err(BadAddress::Folder),
                "git" | "ftp" | "ftps" => Err(BadAddress::NotSecure),
                _ => Err(BadAddress::Unreadable),
            };
        }
        if text.starts_with(['/', '.', '~', '\\']) || text.get(1..3) == Some(":\\") {
            return Err(BadAddress::Folder);
        }
        // `git@host:path`: the host ends before any `/`.
        if let Some((before, path)) = text.split_once(':')
            && let Some((user, host)) = before.rsplit_once('@')
            && !before.contains('/')
        {
            return scp(user, host, path, kind);
        }
        // `github.com/owner/name`, as the browser shows it.
        let host = text.split('/').next().unwrap_or_default();
        if text.contains('/') && host.contains('.') && !host.contains('@') {
            return web(text, true, kind);
        }
        Err(BadAddress::Unreadable)
    }

    /// The address of a repository in a folder of this computer. It is for
    /// the tests: [`Address::parse`] refuses such an address, so that
    /// nothing a person types or pastes leads here.
    #[doc(hidden)]
    pub fn for_tests(folder: &Path) -> Address {
        let path = folder.to_string_lossy().replace('\\', "/");
        let slash = if path.starts_with('/') { "" } else { "/" };
        Address::folder(format!("file://{slash}{path}"))
    }

    fn folder(url: String) -> Address {
        let name = url.rsplit('/').next().unwrap_or_default();
        Address {
            kind: Kind::Other,
            way: Way::Folder,
            origin: "file://".into(),
            account: "file://".into(),
            path: vec![name.trim_end_matches(".git").to_owned()],
            url,
            shown: Vec::new(),
        }
    }

    /// The address a copy was opened with, as [`Address::url`] gave it.
    /// `folder`: the copy says it was opened by a test.
    pub(super) fn stored(url: &str, kind: Kind, folder: bool) -> Option<Address> {
        if folder && url.starts_with("file://") {
            return Some(Address::folder(url.to_owned()));
        }
        let read = Address::parse_as(url, Some(kind)).ok()?;
        if read.url == url {
            return Some(read);
        }
        read.other_ending().filter(|a| a.url == url)
    }

    /// The software of the host.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// What a token is for, and the key it is kept under: the host with its
    /// scheme, `https://github.com`; on the site of Azure DevOps, that all
    /// organizations share, the organization: `https://dev.azure.com/nora`,
    /// whichever of its two addresses is used; on an Azure DevOps Server, the
    /// collection: `https://example.com/tfs/collection`.
    pub fn account(&self) -> &str {
        &self.account
    }

    /// The host, to show: `github.com`.
    pub fn host(&self) -> &str {
        self.origin
            .split_once("://")
            .map_or(self.origin.as_str(), |(_, host)| host)
    }

    /// What Git is given. No password is in it.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Whether it goes through SSH, with the keys of the person.
    pub fn is_ssh(&self) -> bool {
        self.way == Way::Ssh
    }

    /// The name of the project alone.
    pub fn name(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }

    /// The project with its owner, to show: `owner/name`.
    pub fn full_name(&self) -> String {
        let hidden = |p: &&String| match self.kind {
            Kind::Azure => !matches!(p.as_str(), "_git" | "v3" | "DefaultCollection"),
            Kind::BitbucketServer => p.as_str() != "scm",
            _ => true,
        };
        let parts: Vec<&str> = self.path.iter().filter(hidden).map(|p| &**p).collect();
        parts.join("/")
    }

    /// The branch the pasted page showed, among those of the project. The
    /// page alone does not tell `fix/login`, a branch, from the folder
    /// `login` of the branch `fix`.
    pub fn branch<'a>(&self, known: &'a [String]) -> Option<&'a str> {
        (1..=self.shown.len()).rev().find_map(|n| {
            let name = self.shown[..n].join("/");
            known.iter().find(|b| **b == name).map(String::as_str)
        })
    }

    pub(super) fn way(&self) -> Way {
        self.way
    }

    /// Whether it is on the site of Azure DevOps, and not on a server of a
    /// company.
    pub(super) fn is_azure_site(&self) -> bool {
        Kind::of_host(self.host()) == Some(Kind::Azure)
    }

    /// The same project with `.git` at the end, or without: hosts send from
    /// one to the other, and no redirection is followed.
    pub(super) fn other_ending(&self) -> Option<Address> {
        if self.kind == Kind::Azure || self.way == Way::Folder {
            return None;
        }
        let url = match self.url.strip_suffix(".git") {
            Some(short) => short.to_owned(),
            None => format!("{}.git", self.url),
        };
        Some(Address {
            url,
            ..self.clone()
        })
    }

    /// The page of the project on the web; none for a host not known.
    pub fn page(&self) -> Option<String> {
        if self.kind == Kind::Other {
            return None;
        }
        let host = self.web_host()?;
        let mut path = self.web_path();
        if let (Kind::BitbucketServer, [before @ .., owner, name]) = (self.kind, path.as_slice()) {
            let mut page = before.to_vec();
            if page.last().is_some_and(|p| p == "scm") {
                page.pop();
            }
            match owner.strip_prefix('~') {
                Some(user) => page.extend(["users".to_owned(), user.to_owned()]),
                None => page.extend(["projects".to_owned(), owner.clone()]),
            }
            page.extend(["repos".to_owned(), name.clone()]);
            path = page;
        }
        Some(format!("{host}/{}", encoded(&path)))
    }

    /// The host on the web, with its scheme: another one than that of SSH on
    /// some sites. None for a folder.
    fn web_host(&self) -> Option<String> {
        // The port of SSH is not that of the web.
        let host = self.host();
        let host = split_port(host).map_or(host, |(host, _)| host);
        Some(match (self.way, host) {
            (Way::Folder, _) => return None,
            (Way::Https | Way::Http, _) => self.origin.clone(),
            (Way::Ssh, "ssh.github.com") => "https://github.com".into(),
            (Way::Ssh, "altssh.gitlab.com") => "https://gitlab.com".into(),
            (Way::Ssh, "altssh.bitbucket.org") => "https://bitbucket.org".into(),
            (Way::Ssh, h) if self.kind == Kind::Azure && !h.is_empty() => {
                "https://dev.azure.com".into()
            }
            (Way::Ssh, h) => format!("https://{h}"),
        })
    }

    /// The path Git takes on the web: that of SSH is another one on Azure
    /// DevOps.
    fn web_path(&self) -> Vec<String> {
        match (self.kind, self.path.as_slice()) {
            (Kind::Azure, [v3, org, project, name]) if v3 == "v3" => {
                vec![org.clone(), project.clone(), "_git".into(), name.clone()]
            }
            (_, path) => path.to_vec(),
        }
    }

    /// The project on the web, for Git: what Git is given, but for SSH. None
    /// for a folder.
    pub(super) fn on_the_web(&self) -> Option<String> {
        match self.way {
            Way::Https | Way::Http => Some(self.url.clone()),
            _ => Some(format!(
                "{}/{}",
                self.web_host()?,
                encoded(&self.web_path())
            )),
        }
    }

    /// Where the host keeps the large files of the project, found as Git LFS
    /// finds it.
    pub(super) fn large(&self) -> Option<String> {
        let project = self.on_the_web()?;
        let project = project.strip_suffix(".git").unwrap_or(&project);
        Some(format!("{project}.git/info/lfs"))
    }

    /// The same, when the project itself says where (`text`). Only where the
    /// token of this project may go: the project must not choose another
    /// place for it. Otherwise the server it names, to show; an empty text
    /// when it names none.
    pub(super) fn large_at(&self, text: &str) -> Result<String, String> {
        let (secure, rest) = match text.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (true, rest),
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => (false, rest),
            Some((_, rest)) => return Err(named(rest).map_or(String::new(), |(host, _)| host)),
            None => return Err(String::new()),
        };
        let (host, port) = named(rest).ok_or_else(String::new)?;
        let origin = origin(secure, &host, port);
        let shown = origin.strip_prefix("https://").unwrap_or(&origin);
        let elsewhere = || shown.to_owned();
        if self.web_host().as_deref() != Some(&*origin) {
            return Err(elsewhere());
        }
        let path = rest.split(['?', '#']).next().unwrap_or_default();
        let path = path.split_once('/').map_or("", |(_, path)| path);
        let path = parts(path, true).map_err(|_| elsewhere())?;
        let own = account(self.kind, &origin, &self.web_path());
        if account(self.kind, &origin, &path) != own {
            return Err(elsewhere());
        }
        // Written again from what was read: it can lead nowhere else.
        Ok(format!("{origin}/{}", encoded(&path)))
    }

    /// Whether what the host sends may come in clear: it is on this computer.
    pub(super) fn is_in_clear(&self) -> bool {
        let host = self.host();
        let host = split_port(host).map_or(host, |(host, _)| host);
        matches!(self.way, Way::Http | Way::Ssh) && is_loopback(host)
    }

    /// What SSH is given for this project: who, with the host, the port when
    /// it is not the usual one, and the path. None when it is not reached that
    /// way, or when a shell could read one of them as something else.
    pub(super) fn for_ssh(&self) -> Option<(String, Option<&str>, &str)> {
        if self.way != Way::Ssh {
            return None;
        }
        let (place, path) = match self.url.strip_prefix("ssh://") {
            Some(rest) => rest.split_at(rest.find('/')?),
            None => self.url.split_once(':')?,
        };
        let (host, port) = match split_port(self.host()) {
            Some((host, port)) => (host, Some(port)),
            None => (self.host(), None),
        };
        // The brackets are for an address, SSH takes the number alone.
        let host = host.trim_matches(['[', ']']);
        let who = match place.rsplit_once('@') {
            Some((user, _)) => format!("{user}@{host}"),
            None => host.to_owned(),
        };
        let sound = |text: &str, more: &str| {
            let good = |c: char| c.is_ascii_alphanumeric() || more.contains(c);
            !text.is_empty() && !text.starts_with('-') && text.chars().all(good)
        };
        let sure =
            sound(&who, "@._:+-") && port.is_none_or(|p| sound(p, "")) && sound(path, "._/~-");
        sure.then_some((who, port, path))
    }

    /// The page that opens a pull request, or a merge request, to bring
    /// `branch` into `base`; none for a host not known.
    pub fn propose_page(&self, base: &str, branch: &str) -> Option<String> {
        let page = self.page()?;
        let (from, to) = (encode_part(branch), encode_part(base));
        Some(match self.kind {
            Kind::GitHub => format!(
                "{page}/compare/{}...{}?expand=1",
                encode_branch(base),
                encode_branch(branch)
            ),
            Kind::Gitea => format!(
                "{page}/compare/{}...{}",
                encode_branch(base),
                encode_branch(branch)
            ),
            Kind::GitLab => format!(
                "{page}/-/merge_requests/new?merge_request%5Bsource_branch%5D={from}\
                 &merge_request%5Btarget_branch%5D={to}"
            ),
            Kind::Bitbucket => format!("{page}/pull-requests/new?source={from}&dest={to}"),
            Kind::BitbucketServer => format!(
                "{page}/pull-requests?create&sourceBranch=refs%2Fheads%2F{from}\
                 &targetBranch=refs%2Fheads%2F{to}"
            ),
            Kind::Azure => format!("{page}/pullrequestcreate?sourceRef={from}&targetRef={to}"),
            Kind::Other => return None,
        })
    }

    /// The page of a branch, for the person to look; none for a host not
    /// known.
    pub fn branch_page(&self, branch: &str) -> Option<String> {
        let page = self.page()?;
        let name = encode_branch(branch);
        Some(match self.kind {
            Kind::GitHub => format!("{page}/tree/{name}"),
            Kind::GitLab => format!("{page}/-/tree/{name}"),
            Kind::Gitea => format!("{page}/src/branch/{name}"),
            Kind::Bitbucket => format!("{page}/branch/{name}"),
            Kind::BitbucketServer => {
                format!("{page}/browse?at=refs%2Fheads%2F{}", encode_part(branch))
            }
            Kind::Azure => format!("{page}?version=GB{}", encode_part(branch)),
            Kind::Other => return None,
        })
    }
}

/// `host:443` in two. An IPv6 host keeps its brackets.
fn split_port(authority: &str) -> Option<(&str, &str)> {
    let (host, port) = authority.rsplit_once(':')?;
    (!host.starts_with('[') || host.ends_with(']')).then_some((host, port))
}

/// The host in small letters, and its port.
fn host_and_port(authority: &str) -> Result<(String, Option<u16>), BadAddress> {
    let (host, port) = match split_port(authority) {
        Some((host, port)) => {
            let port: u16 = port.parse().map_err(|_| BadAddress::Unreadable)?;
            (host, Some(port))
        }
        None => (authority, None),
    };
    let host = host.to_ascii_lowercase();
    let good = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(inside) => inside.parse::<std::net::Ipv6Addr>().is_ok(),
        None => {
            !host.is_empty()
                && !host.starts_with(['-', '.'])
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        }
    };
    if good && port != Some(0) {
        Ok((host, port))
    } else {
        Err(BadAddress::Unreadable)
    }
}

/// Whether a host is this computer.
fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The host an address names after its scheme, and its port. The user and the
/// password stay out.
fn named(rest: &str) -> Option<(String, Option<u16>)> {
    // Some read a `\` as a `/`, and would find another host here.
    if !rest.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    host_and_port(authority.rsplit('@').next()?).ok()
}

/// The scheme, the host and the port, that is left out when it is the usual
/// one.
fn origin(secure: bool, host: &str, port: Option<u16>) -> String {
    let scheme = if secure { "https" } else { "http" };
    let usual = if secure { 443 } else { 80 };
    match port {
        Some(port) if port != usual => format!("{scheme}://{host}:{port}"),
        _ => format!("{scheme}://{host}"),
    }
}

/// The parts of a path, checked. `coded`: `%20` is a space.
fn parts(path: &str, coded: bool) -> Result<Vec<String>, BadAddress> {
    path.split('/')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let part = if coded {
                decode(p).ok_or(BadAddress::Unreadable)?
            } else {
                p.to_owned()
            };
            let bad = matches!(part.as_str(), "" | "." | "..")
                || part.contains(['/', '\\'])
                || part.chars().any(char::is_control);
            if bad {
                Err(BadAddress::Unreadable)
            } else {
                Ok(part)
            }
        })
        .collect()
}

/// An `https:` address, or an `http:` one of this computer.
fn web(rest: &str, secure: bool, told: Option<Kind>) -> Result<Address, BadAddress> {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, rest) = rest.split_at(end);
    // The user and the password stay out.
    let authority = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = host_and_port(authority)?;
    if !secure && !is_loopback(&host) {
        return Err(BadAddress::NotSecure);
    }
    let host = match host.as_str() {
        "www.github.com" => "github.com".to_owned(),
        _ => host,
    };
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let all = parts(path, true)?;
    let guess = told.or_else(|| Kind::of_host(&host));
    let found = project(guess, Kind::of_host(&host).is_some(), all, query);
    let (kind, mut path, shown) = found.ok_or(BadAddress::NoProject)?;
    let typed = strip_git(&mut path);
    if path.last().is_none_or(String::is_empty) {
        return Err(BadAddress::NoProject);
    }
    let origin = origin(secure, &host, port);
    let ending = if kind.ends_with_git() || (typed && kind == Kind::Other) {
        ".git"
    } else {
        ""
    };
    Ok(Address {
        kind,
        account: account(kind, &origin, &path),
        way: if secure { Way::Https } else { Way::Http },
        url: format!("{origin}/{}{ending}", encoded(&path)),
        origin,
        path,
        shown,
    })
}

/// What a token is for, at this origin; see [`Address::account`]. The site
/// that lists the projects finds the same in vyron-forge.
fn account(kind: Kind, origin: &str, path: &[String]) -> String {
    let host = origin.strip_prefix("https://").unwrap_or_default();
    // A final dot is of the same host.
    let host = host.strip_suffix('.').unwrap_or(host);
    let organization = if host == "dev.azure.com" {
        path.first().map(String::as_str)
    } else {
        // `nora.visualstudio.com` alone, without a port.
        host.strip_suffix(".visualstudio.com")
            .filter(|name| !name.contains('.'))
    };
    match organization {
        // Its capitals change nothing there.
        Some(name) => format!(
            "https://dev.azure.com/{}",
            encode_part(&name.to_lowercase())
        ),
        None => collection(kind, origin, path),
    }
}

/// The same on a server. On one of Azure DevOps, which `_git` tells even when
/// its software is not known, it is the collection: what comes before the
/// project.
fn collection(kind: Kind, origin: &str, path: &[String]) -> String {
    let mut account = origin.to_owned();
    if !matches!(kind, Kind::Azure | Kind::Other) {
        return account;
    }
    let before = path.iter().position(|part| part == "_git");
    let mut parts = &path[..before.unwrap_or(0)];
    // A repository named like its project has an address without it. `tfs` is
    // the folder many servers have before the collection.
    let folder = parts
        .first()
        .is_some_and(|part| part.eq_ignore_ascii_case("tfs"));
    if parts.len() > 1 + usize::from(folder) {
        parts = &parts[..parts.len() - 1];
    }
    for part in parts {
        // Its capitals change nothing there.
        account.push('/');
        account.push_str(&encode_part(&part.to_lowercase()));
    }
    account
}

/// Takes `.git` off the name of the project; whether it was there.
fn strip_git(path: &mut [String]) -> bool {
    let Some(last) = path.last_mut() else {
        return false;
    };
    let Some(short) = last.strip_suffix(".git").map(str::to_owned) else {
        return false;
    };
    *last = short;
    true
}

/// The project a path of the web leads to, the software of the host, and
/// what the page showed of the project. `sure`: the host itself told what
/// it is.
fn project(
    kind: Option<Kind>,
    sure: bool,
    mut path: Vec<String>,
    query: &str,
) -> Option<(Kind, Vec<String>, Vec<String>)> {
    let at = |path: &[String], name: &str| path.iter().position(|p| p == name);
    let kind = kind.unwrap_or_else(|| {
        // What the shape of the path says of a host not known.
        let gitea = path
            .windows(2)
            .any(|w| w[0] == "src" && matches!(w[1].as_str(), "branch" | "commit" | "tag"));
        if at(&path, "-").is_some_and(|i| i >= 2) {
            Kind::GitLab
        } else if gitea {
            Kind::Gitea
        } else if at(&path, "_git").is_some() {
            Kind::Azure
        } else if at(&path, "scm").is_some_and(|i| i + 3 == path.len()) {
            Kind::BitbucketServer
        } else {
            Kind::Other
        }
    });
    let mut shown = Vec::new();
    match kind {
        // The project is always `owner/name`: the rest is a page of it.
        Kind::GitHub | Kind::Bitbucket => {
            let rest = path.split_off(path.len().min(2));
            let marks: &[&str] = if kind == Kind::GitHub {
                &["tree", "blob"]
            } else {
                &["src", "branch"]
            };
            if rest.first().is_some_and(|m| marks.contains(&m.as_str())) {
                shown = rest[1..].to_vec();
            }
        }
        Kind::Gitea => {
            // Its server may be under a folder of the site.
            if let Some(i) = at(&path, "src").filter(|i| *i >= 2) {
                let rest = path.split_off(i);
                if rest.get(1).is_some_and(|m| m == "branch") {
                    shown = rest[2..].to_vec();
                }
            } else if sure && !path.last().is_some_and(|name| name.ends_with(".git")) {
                // The address of a project, that ends so, is not one of its
                // pages: what comes before is a folder too.
                path.truncate(2);
            }
        }
        // Groups can be inside groups: only `/-/` ends the project.
        Kind::GitLab => {
            if let Some(i) = at(&path, "-") {
                let rest = path.split_off(i);
                if rest.get(1).is_some_and(|m| m == "tree" || m == "blob") {
                    shown = rest[2..].to_vec();
                }
            }
        }
        Kind::Azure => {
            let i = at(&path, "_git")?;
            path.truncate(i + 2);
            if path.len() != i + 2 {
                return None;
            }
            let version = value(query, "version").unwrap_or_default();
            if let Some(branch) = version.strip_prefix("GB") {
                shown = branch.split('/').map(str::to_owned).collect();
            }
        }
        Kind::BitbucketServer => {
            // `/projects/KEY/repos/name/browse`, or `/users/nora/repos/…`.
            if let Some(i) = at(&path, "repos").filter(|i| *i >= 2)
                && let Some(name) = path.get(i + 1).cloned()
                && matches!(path[i - 2].as_str(), "projects" | "users")
            {
                let owner = if path[i - 2] == "users" {
                    format!("~{}", path[i - 1])
                } else {
                    path[i - 1].clone()
                };
                path.truncate(i - 2);
                path.extend(["scm".to_owned(), owner, name]);
                let at = value(query, "at").unwrap_or_default();
                let branch = at.strip_prefix("refs/heads/").unwrap_or(&at);
                if !branch.is_empty() {
                    shown = branch.split('/').map(str::to_owned).collect();
                }
            }
        }
        Kind::Other => {}
    }
    let least = if kind == Kind::Other { 1 } else { 2 };
    (path.len() >= least).then_some((kind, path, shown))
}

/// A value of the end of an address: `version=GBmain&path=…`.
fn value(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(key, _)| *key == name)
        .and_then(|(_, v)| decode(&v.replace('+', " ")))
}

/// The name of a user for SSH, which can be no option and no command.
fn user_name(user: &str) -> Result<&str, BadAddress> {
    // `git:password`: the password stays out.
    let user = user.split(':').next().unwrap_or_default();
    let good = !user.is_empty()
        && !user.starts_with('-')
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '+'));
    if good {
        Ok(user)
    } else {
        Err(BadAddress::Unreadable)
    }
}

/// `ssh://git@host:22/owner/name.git`, after the scheme.
fn ssh(rest: &str, told: Option<Kind>) -> Result<Address, BadAddress> {
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (user, authority) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user_name(user)?), host),
        None => (None, authority),
    };
    let (host, port) = host_and_port(authority)?;
    let mut path = parts(path, true)?;
    let typed = strip_git(&mut path);
    let port = port.filter(|p| *p != 22);
    let place = port.map_or(host.clone(), |p| format!("{host}:{p}"));
    let user = user.map_or(String::new(), |u| format!("{u}@"));
    let before = format!("ssh://{user}{place}/{}", encoded(&path));
    over_ssh(&host, place, path, typed, before, told)
}

/// `git@host:owner/name.git`. It is kept in this form: on a plain server,
/// its path starts from the home of the user, that of `ssh://` does not.
fn scp(user: &str, host: &str, path: &str, told: Option<Kind>) -> Result<Address, BadAddress> {
    let user = user_name(user)?;
    let (host, _) = host_and_port(host)?;
    let root = if path.starts_with('/') { "/" } else { "" };
    let mut plain = parts(path, false)?;
    let typed = strip_git(&mut plain);
    let before = format!("{user}@{host}:{root}{}", plain.join("/"));
    // Azure DevOps gives this address with its spaces and accents in `%XX`.
    // Git sends them as they are: only the name and the pages need them read.
    let coded = told.or_else(|| Kind::of_host(&host)) == Some(Kind::Azure);
    let path = if coded {
        let mut path = parts(path, true)?;
        strip_git(&mut path);
        path
    } else {
        plain
    };
    over_ssh(&host, host.clone(), path, typed, before, told)
}

fn over_ssh(
    host: &str,
    place: String,
    path: Vec<String>,
    typed: bool,
    before: String,
    told: Option<Kind>,
) -> Result<Address, BadAddress> {
    let kind = told.or_else(|| Kind::of_host(host)).unwrap_or(Kind::Other);
    let least = if kind == Kind::Other { 1 } else { 2 };
    if path.len() < least || path.last().is_none_or(String::is_empty) {
        return Err(BadAddress::NoProject);
    }
    let ending = if kind.ends_with_git() || (typed && kind == Kind::Other) {
        ".git"
    } else {
        ""
    };
    Ok(Address {
        kind,
        way: Way::Ssh,
        origin: format!("ssh://{place}"),
        account: format!("ssh://{place}"),
        path,
        url: format!("{before}{ending}"),
        shown: Vec::new(),
    })
}

/// Reads `%XX`; none when what comes out is not text.
fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let digits = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(digits, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A part of an address: letters, digits and `-._~` as they are, the rest
/// in `%XX`.
fn encode_part(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for b in part.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn encoded(path: &[String]) -> String {
    let parts: Vec<String> = path.iter().map(|p| encode_part(p)).collect();
    parts.join("/")
}

/// A branch in the path of a page: its `/` stay.
fn encode_branch(branch: &str) -> String {
    let parts: Vec<String> = branch.split('/').map(encode_part).collect();
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Address {
        Address::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    #[test]
    fn the_large_files_are_where_git_lfs_looks_for_them() {
        for (text, large) in [
            (
                "https://github.com/nora/app",
                "https://github.com/nora/app.git/info/lfs",
            ),
            (
                "https://git.example.com:8443/nora/my%20app",
                "https://git.example.com:8443/nora/my%20app.git/info/lfs",
            ),
            (
                "http://127.0.0.1:3000/app.git",
                "http://127.0.0.1:3000/app.git/info/lfs",
            ),
            (
                "https://dev.azure.com/nora/Web/_git/app",
                "https://dev.azure.com/nora/Web/_git/app.git/info/lfs",
            ),
            // By SSH, what the web has.
            (
                "git@github.com:nora/app.git",
                "https://github.com/nora/app.git/info/lfs",
            ),
            (
                "ssh://git@ssh.github.com:443/nora/app.git",
                "https://github.com/nora/app.git/info/lfs",
            ),
            (
                "ssh://git@git.example.com:2222/nora/app",
                "https://git.example.com/nora/app.git/info/lfs",
            ),
            (
                "git@ssh.dev.azure.com:v3/nora/Web/app",
                "https://dev.azure.com/nora/Web/_git/app.git/info/lfs",
            ),
        ] {
            assert_eq!(read(text).large().as_deref(), Some(large), "{text}");
        }
        let page = read("ssh://git@ssh.github.com:443/nora/app.git").page();
        assert_eq!(page.as_deref(), Some("https://github.com/nora/app"));
        assert_eq!(Address::for_tests(Path::new("/x/app.git")).large(), None);
    }

    #[test]
    fn a_project_sends_its_large_files_to_no_other_server() {
        let own = read("https://git.example.com/nora/app");
        for (text, read) in [
            (
                "https://git.example.com/nora/app.git/info/lfs",
                "https://git.example.com/nora/app.git/info/lfs",
            ),
            (
                "HTTPS://Git.Example.com:443/large//files/",
                "https://git.example.com/large/files",
            ),
            // Who is written there is not who the person is.
            (
                "https://nora:x@git.example.com/large?a=b#c",
                "https://git.example.com/large",
            ),
            ("https://git.example.com", "https://git.example.com/"),
        ] {
            assert_eq!(own.large_at(text).as_deref(), Ok(read), "{text}");
        }
        for (text, named) in [
            ("https://files.example.com/nora/app", "files.example.com"),
            ("https://git.example.com:8443/x", "git.example.com:8443"),
            ("http://git.example.com/x", "http://git.example.com"),
            (
                "https://git.example.com@files.example.com/x",
                "files.example.com",
            ),
            (
                "https://git.example.com.files.example.com/x",
                "git.example.com.files.example.com",
            ),
            ("https://git.example.com/a/../b", "git.example.com"),
            ("https://git.example.com/a/%2e%2E/b", "git.example.com"),
            ("ssh://git@files.example.com/x", "files.example.com"),
            // Some would read another host in these.
            ("https://files.example.com\\@git.example.com/x", ""),
            ("https://git.example.com /x", ""),
            ("https:///x", ""),
            ("file:///srv/large", ""),
            ("../large", ""),
            ("", ""),
        ] {
            assert_eq!(own.large_at(text), Err(named.to_owned()), "{text}");
        }
        // The token of an organization is not for another of the same site.
        let azure = read("https://dev.azure.com/nora/Web/_git/app");
        let at = |org: &str| format!("https://dev.azure.com/{org}/Web/_git/app/info/lfs");
        assert_eq!(azure.large_at(&at("Nora")), Ok(at("Nora")));
        let other = azure.large_at(&at("other"));
        assert_eq!(other, Err("dev.azure.com".to_owned()));
        // By SSH, it is the server of the web that counts.
        let ssh = read("ssh://git@git.example.com:2222/nora/app");
        let large = "https://git.example.com/nora/app.git/info/lfs";
        assert_eq!(ssh.large_at(large).as_deref(), Ok(large));
        assert!(ssh.large_at("https://git.example.com:2222/x").is_err());
    }

    #[test]
    fn ssh_is_given_nothing_a_shell_could_read_otherwise() {
        let of = |text: &str| {
            let address = read(text);
            let given = address.for_ssh();
            given.map(|(who, port, path)| (who, port.map(str::to_owned), path.to_owned()))
        };
        let given = |who: &str, port: Option<&str>, path: &str| {
            Some((who.to_owned(), port.map(str::to_owned), path.to_owned()))
        };
        for (text, wanted) in [
            (
                "git@github.com:nora/app.git",
                given("git@github.com", None, "nora/app.git"),
            ),
            (
                "ssh://git@git.example.com:2222/~nora/my_app-2.git",
                given("git@git.example.com", Some("2222"), "/~nora/my_app-2.git"),
            ),
            (
                "ssh://git@[::1]:2222/app.git",
                given("git@::1", Some("2222"), "/app.git"),
            ),
            (
                "ssh://git@[::1]/app.git",
                given("git@::1", None, "/app.git"),
            ),
            ("https://github.com/nora/app", None),
            ("git@git.example.com:nora/my app.git", None),
            ("ssh://git@git.example.com/nora/my%20app.git", None),
            ("git@git.example.com:nora/$(id).git", None),
            ("git@git.example.com:nora/a;id.git", None),
            ("git@git.example.com:nora/a'b.git", None),
            ("git@git.example.com:-oProxyCommand=id/app.git", None),
            ("git@git.example.com:-x/app.git", None),
        ] {
            assert_eq!(of(text), wanted, "{text}");
        }
    }

    #[test]
    fn only_this_computer_may_answer_in_clear() {
        for (text, clear) in [
            ("http://localhost:3000/app", true),
            ("ssh://git@127.0.0.1:2222/app", true),
            ("https://localhost/app", false),
            ("git@git.example.com:app", false),
            ("https://git.example.com/app", false),
        ] {
            assert_eq!(read(text).is_in_clear(), clear, "{text}");
        }
    }

    #[test]
    fn reads_the_addresses_of_every_host() {
        use Kind::*;
        for (text, kind, url, name) in [
            (
                "https://github.com/nora/app",
                GitHub,
                "https://github.com/nora/app.git",
                "nora/app",
            ),
            (
                " https://www.GitHub.com/nora/app.git/ ",
                GitHub,
                "https://github.com/nora/app.git",
                "nora/app",
            ),
            (
                "github.com/nora/app",
                GitHub,
                "https://github.com/nora/app.git",
                "nora/app",
            ),
            (
                "git@github.com:nora/app.git",
                GitHub,
                "git@github.com:nora/app.git",
                "nora/app",
            ),
            (
                "ssh://git@ssh.github.com:443/nora/app",
                GitHub,
                "ssh://git@ssh.github.com:443/nora/app.git",
                "nora/app",
            ),
            (
                "https://gitlab.com/team/tools/deep/app",
                GitLab,
                "https://gitlab.com/team/tools/deep/app.git",
                "team/tools/deep/app",
            ),
            (
                "git@gitlab.example.com:team/tools/app.git",
                GitLab,
                "git@gitlab.example.com:team/tools/app.git",
                "team/tools/app",
            ),
            (
                "https://codeberg.org/nora/app",
                Gitea,
                "https://codeberg.org/nora/app.git",
                "nora/app",
            ),
            (
                "ssh://git@forgejo.example.com:2222/nora/app.git",
                Gitea,
                "ssh://git@forgejo.example.com:2222/nora/app.git",
                "nora/app",
            ),
            (
                "https://bitbucket.org/nora/app",
                Bitbucket,
                "https://bitbucket.org/nora/app.git",
                "nora/app",
            ),
            (
                "https://code.example.com/scm/KEY/app.git",
                BitbucketServer,
                "https://code.example.com/scm/KEY/app.git",
                "KEY/app",
            ),
            (
                "https://org@dev.azure.com/org/My Project/_git/app",
                Azure,
                "https://dev.azure.com/org/My%20Project/_git/app",
                "org/My Project/app",
            ),
            (
                "git@ssh.dev.azure.com:v3/org/My%20Project/app",
                Azure,
                "git@ssh.dev.azure.com:v3/org/My%20Project/app",
                "org/My Project/app",
            ),
            (
                "nora@vs-ssh.visualstudio.com:v3/nora/%C3%89quipe%20web/mon%20app",
                Azure,
                "nora@vs-ssh.visualstudio.com:v3/nora/%C3%89quipe%20web/mon%20app",
                "nora/Équipe web/mon app",
            ),
            (
                "ssh://git@ssh.dev.azure.com/v3/nora/Équipe%20web/R%26D%20%28v2%29",
                Azure,
                "ssh://git@ssh.dev.azure.com/v3/nora/%C3%89quipe%20web/R%26D%20%28v2%29",
                "nora/Équipe web/R&D (v2)",
            ),
            // Only there: elsewhere, `%20` can be in the name of a folder.
            (
                "nora@server:projects/My%20app",
                Other,
                "nora@server:projects/My%20app",
                "projects/My%20app",
            ),
            (
                "https://git.example.com:8443/~nora/app",
                Other,
                "https://git.example.com:8443/~nora/app",
                "~nora/app",
            ),
            (
                "nora@server:projects/app.git",
                Other,
                "nora@server:projects/app.git",
                "projects/app",
            ),
            (
                "ssh://nora@server/srv/app.git",
                Other,
                "ssh://nora@server/srv/app.git",
                "srv/app",
            ),
        ] {
            let a = read(text);
            assert_eq!(a.kind(), kind, "{text}");
            assert_eq!(a.url(), url, "{text}");
            assert_eq!(a.full_name(), name, "{text}");
            // What a copy keeps reads the same, with `.git` or without.
            assert_eq!(Address::stored(a.url(), kind, false).unwrap().url(), url);
            if let Some(other) = a.other_ending() {
                let again = Address::stored(other.url(), kind, false).unwrap();
                assert_eq!(again, other, "{text}");
            }
        }
    }

    #[test]
    fn a_page_of_the_browser_leads_to_its_project_and_branch() {
        let known: Vec<String> = ["main", "fix", "team/login"]
            .iter()
            .map(|b| b.to_string())
            .collect();
        for (text, url, branch) in [
            (
                "https://github.com/nora/app/tree/main",
                "https://github.com/nora/app.git",
                Some("main"),
            ),
            (
                "https://github.com/nora/app/tree/team/login/src",
                "https://github.com/nora/app.git",
                Some("team/login"),
            ),
            (
                "https://github.com/nora/app/blob/fix/src/main.rs#L3",
                "https://github.com/nora/app.git",
                Some("fix"),
            ),
            (
                "https://github.com/nora/app/pull/12/files",
                "https://github.com/nora/app.git",
                None,
            ),
            (
                "https://github.com/nora/app/tree/gone",
                "https://github.com/nora/app.git",
                None,
            ),
            (
                "https://gitlab.com/a/b/app/-/tree/fix?ref_type=heads",
                "https://gitlab.com/a/b/app.git",
                Some("fix"),
            ),
            (
                "https://code.example.com/a/b/app/-/tree/team/login",
                "https://code.example.com/a/b/app.git",
                Some("team/login"),
            ),
            // Without `/-/`, `tree` can be a group: it stays.
            (
                "https://gitlab.com/a/tree/main",
                "https://gitlab.com/a/tree/main.git",
                None,
            ),
            (
                "https://codeberg.org/nora/app/src/branch/team/login/src",
                "https://codeberg.org/nora/app.git",
                Some("team/login"),
            ),
            (
                "https://example.com/forge/nora/app/src/branch/main",
                "https://example.com/forge/nora/app.git",
                Some("main"),
            ),
            (
                "https://bitbucket.org/nora/app/src/main/README.md",
                "https://bitbucket.org/nora/app.git",
                Some("main"),
            ),
            (
                "https://bitbucket.example.com/projects/KEY/repos/app/browse?at=refs%2Fheads%2Fteam%2Flogin",
                "https://bitbucket.example.com/scm/KEY/app.git",
                Some("team/login"),
            ),
            (
                "https://dev.azure.com/org/p/_git/app?path=/a&version=GBteam%2Flogin",
                "https://dev.azure.com/org/p/_git/app",
                Some("team/login"),
            ),
        ] {
            let a = read(text);
            assert_eq!(a.url(), url, "{text}");
            assert_eq!(a.branch(&known), branch, "{text}");
        }
    }

    #[test]
    fn gitea_in_a_folder_opens_by_its_address() {
        for text in [
            "https://gitea.example.com/tools/nora/app.git",
            "gitea.example.com/tools/nora/app.git/",
        ] {
            let a = read(text);
            assert_eq!(a.url(), "https://gitea.example.com/tools/nora/app.git");
            assert_eq!(a.origin, "https://gitea.example.com");
        }
        // A page of a project still leads to it.
        for text in [
            "https://gitea.example.com/nora/app/issues/3",
            "https://gitea.example.com/nora/app/src/branch/main/old.git",
        ] {
            assert_eq!(read(text).url(), "https://gitea.example.com/nora/app.git");
        }
    }

    #[test]
    fn a_user_and_a_password_are_left_out() {
        let made_up = format!("pass{}", 1 + 1);
        for text in [
            format!("https://nora:{made_up}@github.com/nora/app"),
            format!("https://{made_up}@github.com/nora/app.git?token={made_up}#{made_up}"),
            format!("ssh://git:{made_up}@github.com/nora/app"),
        ] {
            let a = read(&text);
            assert!(!format!("{a:?}").contains(&made_up), "{text}");
        }
        // The host is what follows the last `@`, and what is shown.
        assert_eq!(
            read("https://github.com@evil.example.com/nora/app").host(),
            "evil.example.com"
        );
    }

    #[test]
    fn what_is_not_the_address_of_a_project_is_refused() {
        use BadAddress::*;
        for (text, why) in [
            ("", Empty),
            ("  ", Empty),
            ("nora", Unreadable),
            ("http://github.com/nora/app", NotSecure),
            ("http://127.0.0.1.example.com/nora/app", NotSecure),
            ("git://github.com/nora/app", NotSecure),
            ("file:///home/nora/app", Folder),
            ("/home/nora/app", Folder),
            ("../app", Folder),
            ("C:\\Users\\nora\\app", Folder),
            ("ext::sh -c true", Unreadable),
            ("https://github.com", NoProject),
            ("https://github.com/nora", NoProject),
            ("https://github.com/nora/.git", NoProject),
            ("https://dev.azure.com/org/p/_git", NoProject),
            ("git@github.com:app", NoProject),
            ("https://github.com/nora/%2e%2e", Unreadable),
            ("https://github.com/nora/a%2Fb", Unreadable),
            ("https://github.com/nora/a%0Ab", Unreadable),
            ("https://-x.example.com/nora/app", Unreadable),
            ("ssh://-oProxyCommand=x/nora/app", Unreadable),
            ("-oProxyCommand=x@host:nora/app", Unreadable),
            ("https://github.com:99999/nora/app", Unreadable),
        ] {
            assert_eq!(Address::parse(text).err(), Some(why), "{text}");
        }
        // This computer alone may do without encryption.
        for text in [
            "http://localhost:3000/nora/app",
            "http://[::1]:3000/nora/app",
        ] {
            assert_eq!(read(text).way(), Way::Http);
        }
    }

    #[test]
    fn a_folder_is_read_back_only_from_a_copy_of_a_test() {
        let a = Address::for_tests(Path::new("/srv/app.git"));
        assert_eq!(a.url(), "file:///srv/app.git");
        assert_eq!(a.name(), "app");
        assert_eq!(Address::stored(a.url(), a.kind(), true), Some(a.clone()));
        assert_eq!(Address::stored(a.url(), a.kind(), false), None);
    }

    #[test]
    fn the_software_of_a_host_can_be_told() {
        let text = "https://git.example.com/team/app";
        assert_eq!(read(text).propose_page("main", "fix"), None);
        let a = Address::parse_as(text, Some(Kind::Gitea)).unwrap();
        assert_eq!(a.url(), "https://git.example.com/team/app.git");
        assert_eq!(
            a.propose_page("main", "fix").unwrap(),
            "https://git.example.com/team/app/compare/main...fix"
        );
    }

    #[test]
    fn a_token_is_for_the_account_and_not_always_for_the_host() {
        let table = include_str!("../../../vyron-forge/tests/accounts.txt");
        let lines = table
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'));
        let mut seen = 0;
        for line in lines {
            let (typed, expected) = line.split_once(' ').unwrap();
            let address = Address::parse(typed).unwrap();
            assert_eq!(address.account(), expected, "{typed}");
            // Whatever the person says of its software.
            let told = Address::parse_as(typed, Some(Kind::Other)).unwrap();
            assert_eq!(told.account(), expected, "{typed}");
            // Read again from a copy, whose address stays as it was.
            let again = Address::stored(address.url(), address.kind(), false).unwrap();
            assert_eq!(again.account(), expected, "{typed}");
            seen += 1;
        }
        assert!(seen > 20);
        // With SSH there is no token: it is the host.
        for (typed, expected) in [
            ("git@github.com:nora/app.git", "ssh://github.com"),
            (
                "git@ssh.dev.azure.com:v3/nora/Web/app",
                "ssh://ssh.dev.azure.com",
            ),
            (
                "ssh://git@git.example.com:2222/nora/app",
                "ssh://git.example.com:2222",
            ),
        ] {
            assert_eq!(Address::parse(typed).unwrap().account(), expected);
        }
    }

    #[test]
    fn the_pages_of_azure_are_the_same_from_ssh_and_from_https() {
        let page = "https://dev.azure.com/nora/%C3%89quipe%20web/_git/R%26D%20%28v2%29";
        for text in [
            "git@ssh.dev.azure.com:v3/nora/%C3%89quipe%20web/R%26D%20%28v2%29",
            "git@ssh.dev.azure.com:v3/nora/Équipe%20web/R%26D%20(v2)",
            "nora@vs-ssh.visualstudio.com:v3/nora/%C3%89quipe%20web/R%26D%20%28v2%29",
            "ssh://git@ssh.dev.azure.com/v3/nora/%C3%89quipe%20web/R%26D%20%28v2%29",
            "https://nora@dev.azure.com/nora/Équipe%20web/_git/R&D%20(v2)",
        ] {
            assert_eq!(read(text).page().as_deref(), Some(page), "{text}");
        }
        // A coded name leads nowhere else.
        for text in [
            "git@ssh.dev.azure.com:v3/nora/a%2Fb/app",
            "git@ssh.dev.azure.com:v3/nora/%2e%2e/app",
            "git@ssh.dev.azure.com:v3/nora/a%0Ab/app",
            "git@ssh.dev.azure.com:v3/nora/a%zz/app",
        ] {
            let answer = Address::parse(text).err();
            assert_eq!(answer, Some(BadAddress::Unreadable), "{text}");
        }
    }

    #[test]
    fn knows_the_page_that_proposes_a_branch() {
        for (text, propose, look) in [
            (
                "git@github.com:nora/app.git",
                "https://github.com/nora/app/compare/main...fix/a%26b?expand=1",
                "https://github.com/nora/app/tree/fix/a%26b",
            ),
            (
                "ssh://git@gitlab.example.com:2222/a/b/app.git",
                "https://gitlab.example.com/a/b/app/-/merge_requests/new?merge_request%5Bsource_branch%5D=fix%2Fa%26b&merge_request%5Btarget_branch%5D=main",
                "https://gitlab.example.com/a/b/app/-/tree/fix/a%26b",
            ),
            (
                "https://codeberg.org/nora/app",
                "https://codeberg.org/nora/app/compare/main...fix/a%26b",
                "https://codeberg.org/nora/app/src/branch/fix/a%26b",
            ),
            (
                "https://bitbucket.org/nora/app",
                "https://bitbucket.org/nora/app/pull-requests/new?source=fix%2Fa%26b&dest=main",
                "https://bitbucket.org/nora/app/branch/fix/a%26b",
            ),
            (
                "https://bitbucket.example.com/scm/~nora/app.git",
                "https://bitbucket.example.com/users/nora/repos/app/pull-requests?create&sourceBranch=refs%2Fheads%2Ffix%2Fa%26b&targetBranch=refs%2Fheads%2Fmain",
                "https://bitbucket.example.com/users/nora/repos/app/browse?at=refs%2Fheads%2Ffix%2Fa%26b",
            ),
            (
                "git@ssh.dev.azure.com:v3/org/p/app",
                "https://dev.azure.com/org/p/_git/app/pullrequestcreate?sourceRef=fix%2Fa%26b&targetRef=main",
                "https://dev.azure.com/org/p/_git/app?version=GBfix%2Fa%26b",
            ),
        ] {
            let a = read(text);
            assert_eq!(a.propose_page("main", "fix/a&b").unwrap(), propose);
            assert_eq!(a.branch_page("fix/a&b").unwrap(), look);
        }
    }
}
