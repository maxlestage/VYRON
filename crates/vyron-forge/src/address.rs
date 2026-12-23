//! The address of a server, as a person types it.

use crate::Fault;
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
const PUBLIC: &[&str] = &["github.com", "gitlab.com", "gitea.com", "codeberg.org"];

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
        let (host, port) = host_and_port(authority).ok_or(Fault::BadAddress)?;
        let loopback = is_loopback(&host);
        if !secure && !loopback {
            return Err(Fault::NotSecure);
        }
        let folder = if PUBLIC.contains(&host.as_str()) {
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

/// The folder the server is in: empty, or `/a/b`.
fn folder(path: &str) -> Option<String> {
    let mut out = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        let sound = part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b));
        if !sound || part == "." || part == ".." {
            return None;
        }
        out.push('/');
        out.push_str(part);
    }
    Some(out)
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
            ("http://localhost:3000", "http://localhost:3000"),
            ("http://127.0.0.1:80/git", "http://127.0.0.1/git"),
            ("http://[::1]:3000", "http://[::1]:3000"),
        ] {
            assert_eq!(web(typed).as_deref(), Ok(expected), "{typed}");
        }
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
