//! The address of a server, as a person types it.

use crate::Fault;
use crate::http::encode;
use crate::project::hidden;
use std::net::{Ipv4Addr, Ipv6Addr};

/// The address of a server: `https://host[:port][/folder]`, checked.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    origin: String,
    host: String,
    folder: String,
    loopback: bool,
}

/// The public sites, which have no folder: whatever page of theirs is pasted
/// leads to them.
const PUBLIC: &[&str] = &[
    "github.com",
    "gitlab.com",
    "gitea.com",
    "codeberg.org",
    "bitbucket.org",
];

/// The most places looked at for the server of a page. The folder of a server
/// is short: what is deeper is a page of it.
const MAX_PARENTS: usize = 6;

impl Address {
    /// Reads what a person typed: `git.example.com`, a full address, or one
    /// with a folder (`https://example.com/git`). HTTPS is meant when nothing
    /// is said, and nothing else is accepted, except on this machine.
    ///
    /// An address with a name or a password in it is refused: a token typed
    /// there would be kept and shown as an address.
    pub fn parse(typed: &str) -> Result<Address, Fault> {
        let typed = typed.trim();
        let (scheme, rest) = typed.split_once("://").unwrap_or(("https", typed));
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return Err(Fault::BadAddress),
        };
        // What follows is about a page, not about the server.
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (mut host, port) = host_and_port(authority).ok_or(Fault::BadAddress)?;
        // The same site, that only sends to the other name.
        if host == "www.github.com" {
            host = "github.com".to_owned();
        }
        let loopback = is_loopback(&host);
        if !secure && !loopback {
            return Err(Fault::NotSecure);
        }
        let folder = if PUBLIC.contains(&host.as_str()) || host.ends_with(".ghe.com") {
            String::new()
        } else {
            folder(path).ok_or(Fault::BadAddress)?
        };
        let scheme = if secure { "https" } else { "http" };
        let usual = if secure { 443 } else { 80 };
        let origin = match port.filter(|port| *port != usual) {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None => format!("{scheme}://{host}"),
        };
        Ok(Address {
            origin,
            host,
            folder,
            loopback,
        })
    }

    /// The scheme, the host and the port: what a token is kept for.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The host alone.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Where the pages of the server are, without a final `/`.
    pub fn web(&self) -> String {
        format!("{}{}", self.origin, self.folder)
    }

    /// Whether there is a folder after the host: that of the server, or what
    /// a page of it has there. The address alone does not tell.
    pub fn has_folder(&self) -> bool {
        !self.folder.is_empty()
    }

    /// Where the server of a page may be: the address itself, then without
    /// its last folder, and so on up to the host alone.
    pub(crate) fn parents(&self) -> Vec<Address> {
        let mut folders = vec![self.folder.as_str()];
        while let Some((before, _)) = folders.last().and_then(|f| f.rsplit_once('/')) {
            folders.push(before);
        }
        let deep = folders.len().saturating_sub(MAX_PARENTS);
        folders
            .into_iter()
            .skip(deep)
            .map(|folder| Address {
                folder: folder.to_owned(),
                ..self.clone()
            })
            .collect()
    }

    /// Whether the server is on this machine.
    pub(crate) fn loopback(&self) -> bool {
        self.loopback
    }
}

/// The host in small letters, and the port if one is written.
fn host_and_port(authority: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = match authority.strip_prefix('[') {
        Some(rest) => {
            let (host, after) = rest.split_once(']')?;
            host.parse::<Ipv6Addr>().ok()?;
            let port = if after.is_empty() {
                None
            } else {
                Some(after.strip_prefix(':')?)
            };
            (format!("[{}]", host.to_ascii_lowercase()), port)
        }
        None => {
            let (host, port) = match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            };
            let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
            // `@`, spaces, letters of other alphabets: none is a host.
            let sound = |label: &str| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            };
            if host.len() > 253 || !host.split('.').all(sound) {
                return None;
            }
            (host, port)
        }
    };
    let port = match port {
        Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => Some(port.parse().ok()?),
        Some(_) => return None,
        None => None,
    };
    Some((host, port))
}

/// The folder the server is in: empty, or `/a/b`, written the same whatever
/// way it was typed: `é` as `%C3%A9`.
fn folder(path: &str) -> Option<String> {
    let mut out = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        let part = decode(part)?;
        let wrong = |c: char| matches!(c, '/' | '\\') || hidden(c);
        if part == "." || part == ".." || part.contains(wrong) {
            return None;
        }
        out.push('/');
        out.push_str(&encode(&part));
    }
    Some(out)
}

/// What a part of an address says: `%20` is a space. None when it is not
/// text, or has a sign that must be written `%XX`. A browser copies an
/// address with its accents: they are read as they are.
fn decode(part: &str) -> Option<String> {
    let mut out = Vec::with_capacity(part.len());
    let mut rest = part.chars();
    while let Some(c) = rest.next() {
        if c == '%' {
            let mut digit = || rest.next()?.to_digit(16);
            let byte = digit()? * 16 + digit()?;
            out.push(u8::try_from(byte).ok()?);
        } else if !c.is_ascii() || c.is_ascii_alphanumeric() || "-._~".contains(c) {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            return None;
        }
    }
    String::from_utf8(out).ok()
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host == "[::1]"
        || host
            .parse::<Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn web(typed: &str) -> Result<String, Fault> {
        Address::parse(typed).map(|address| address.web())
    }

    #[test]
    fn an_address_is_read_as_people_type_it() {
        for (typed, expected) in [
            ("git.example.com", "https://git.example.com"),
            (" HTTPS://Git.Example.com/ ", "https://git.example.com"),
            ("https://git.example.com:443", "https://git.example.com"),
            ("git.example.com:3000", "https://git.example.com:3000"),
            (
                "https://example.com/tools/git/",
                "https://example.com/tools/git",
            ),
            // A page of a public site leads to the site.
            ("https://github.com/nora/app?tab=code", "https://github.com"),
            ("gitlab.com/dashboard#top", "https://gitlab.com"),
            (
                "https://bitbucket.org/nora/workspace/repositories/",
                "https://bitbucket.org",
            ),
            ("http://localhost:3000", "http://localhost:3000"),
            ("http://127.0.0.1:80/git", "http://127.0.0.1/git"),
            ("http://[::1]:3000", "http://[::1]:3000"),
        ] {
            assert_eq!(web(typed).as_deref(), Ok(expected), "{typed}");
        }
    }

    #[test]
    fn a_folder_is_read_with_its_spaces_and_accents() {
        for (typed, expected) in [
            ("example.com/my%20git", "https://example.com/my%20git"),
            // Pasted from a browser, and from a page.
            ("example.com/été", "https://example.com/%C3%A9t%C3%A9"),
            (
                "example.com/%c3%a9t%c3%a9/app",
                "https://example.com/%C3%A9t%C3%A9/app",
            ),
            // The accent written apart, as some systems do.
            ("example.com/e\u{301}", "https://example.com/e%CC%81"),
            // What needs no sign loses it.
            ("example.com/%67it", "https://example.com/git"),
            ("example.com/R%26D%25", "https://example.com/R%26D%25"),
        ] {
            let read = web(typed);
            assert_eq!(read.as_deref(), Ok(expected), "{typed}");
            // Kept in a file, it reads back the same.
            assert_eq!(web(expected).as_deref(), Ok(expected));
        }
    }

    #[test]
    fn a_coded_folder_leads_nowhere_else() {
        for part in [
            "%2F",
            "a%2Fb",
            "a%5Cb",
            "%2e%2e",
            "%2E",
            ".%2e",
            "%zz",
            "%",
            "%2",
            "%+1",
            "%0A",
            "%00",
            // Not text, and a sign that turns what is around it.
            "%C3",
            "%E2%80%AE",
            "\u{202E}",
        ] {
            let typed = format!("https://git.example.com/{part}/app");
            assert_eq!(web(&typed), Err(Fault::BadAddress), "{typed}");
        }
    }

    #[test]
    fn www_leads_to_the_site() {
        for typed in ["www.github.com", "https://WWW.GitHub.com/nora/app"] {
            assert_eq!(web(typed).as_deref(), Ok("https://github.com"), "{typed}");
        }
        // The others keep their name.
        assert_eq!(
            web("www.example.com").as_deref(),
            Ok("https://www.example.com")
        );
    }

    #[test]
    fn a_site_of_github_never_has_a_folder() {
        let site = Address::parse("https://nora.ghe.com/org/app/tree/main").unwrap();
        assert_eq!(site.web(), "https://nora.ghe.com");
        assert!(!site.has_folder());
        // A name that only ends so.
        assert_eq!(web("ghe.com/x").as_deref(), Ok("https://ghe.com/x"));
    }

    #[test]
    fn a_page_has_the_places_its_server_may_be_at() {
        let parents = |typed: &str| -> Vec<String> {
            let address = Address::parse(typed).unwrap();
            address.parents().iter().map(Address::web).collect()
        };
        assert_eq!(parents("git.example.com"), ["https://git.example.com"]);
        assert_eq!(
            parents("example.com:3000/git/nora/app"),
            [
                "https://example.com:3000/git/nora/app",
                "https://example.com:3000/git/nora",
                "https://example.com:3000/git",
                "https://example.com:3000",
            ]
        );
        // Of a deep page, those near the host.
        let deep = parents("example.com/a/b/c/d/e/f/g/h");
        assert_eq!(deep.len(), MAX_PARENTS);
        assert_eq!(deep[0], "https://example.com/a/b/c/d/e");
        assert_eq!(deep[MAX_PARENTS - 1], "https://example.com");
    }

    #[test]
    fn an_address_without_https_is_refused_except_on_this_machine() {
        for typed in [
            "http://git.example.com",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "http://10.0.0.1",
            "http://[::2]",
        ] {
            assert_eq!(web(typed), Err(Fault::NotSecure), "{typed}");
        }
    }

    #[test]
    fn what_is_not_the_address_of_a_server_is_refused() {
        for typed in [
            "",
            "https://",
            "ssh://git.example.com",
            "git@git.example.com:nora/app.git",
            "https://nora:word@git.example.com",
            "https://git.example.com:99999",
            "https://git.example.com:x",
            "https://git..example.com",
            "https://git.example.com\\@other.example.com",
            "https://git.example.com/../admin",
            "https://git.example.com/%2e%2e",
            "https://git.example.com/a b",
            "git example",
            "https://[::1",
            "https://[nothing]",
        ] {
            assert_eq!(web(typed), Err(Fault::BadAddress), "{typed}");
        }
    }
}
