//! Where a project is: a computer, and a folder there.

use std::fmt;

/// The longest part of an address.
const LONGEST: usize = 255;
/// The longest path of a folder.
const LONGEST_PATH: usize = 4096;

/// A folder on another computer: `nora@workshop:/srv/shop`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address {
    user: Option<String>,
    host: String,
    port: Option<u16>,
    folder: String,
}

/// Why a text is not an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    /// No name of a computer.
    NoHost,
    /// The name of the computer, or of the person, has a character no such
    /// name has.
    Name,
    /// The port is not a number from 1 to 65535.
    Port,
    /// The folder has a character that cannot be shown, or is too long.
    Folder,
}

/// Whether it is the name of a computer or of a person. `ssh` would take one
/// that starts with a dash for an option.
fn is_name(text: &str, more: &str) -> bool {
    !text.is_empty()
        && text.len() <= LONGEST
        && !text.starts_with('-')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c) || more.contains(c))
}

/// The number of a port.
fn port(text: &str) -> Result<u16, Wrong> {
    match text.parse() {
        Ok(port) if port != 0 && text.bytes().all(|b| b.is_ascii_digit()) => Ok(port),
        _ => Err(Wrong::Port),
    }
}

impl Address {
    /// Reads `nora@workshop:/srv/shop`, `workshop:shop` (a folder of the home
    /// there), `workshop:2222/srv/shop`, or
    /// `ssh://nora@workshop:2222/srv/shop`. An address of numbers with colons
    /// goes between brackets: `[::1]:/srv/shop`.
    pub fn read(text: &str) -> Result<Address, Wrong> {
        let text = text.trim();
        let (rest, url) = match text.strip_prefix("ssh://") {
            Some(rest) => (rest, true),
            None => (text, false),
        };
        // Where the computer ends: the folder can have any of these signs.
        let end = rest.find('/').unwrap_or(rest.len());
        let (user, rest) = match rest[..end].rfind('@') {
            Some(at) => (Some(&rest[..at]), &rest[at + 1..]),
            None => (None, rest),
        };
        if user.is_some_and(|user| !is_name(user, "+\\") || user.ends_with('\\')) {
            return Err(Wrong::Name);
        }
        let (host, rest) = match rest.strip_prefix('[') {
            Some(inside) => inside.split_once(']').ok_or(Wrong::Name)?,
            None => rest.split_at(rest.find([':', '/']).unwrap_or(rest.len())),
        };
        if host.is_empty() {
            return Err(Wrong::NoHost);
        }
        if !is_name(host, ":%") {
            return Err(Wrong::Name);
        }
        let (port, mut folder) = Self::after_host(rest, url)?;
        // After a port, or in an `ssh://`, the home is written `/~`.
        if (port.is_some() || url) && (folder == "/~" || folder.starts_with("/~/")) {
            folder.remove(0);
        }
        if folder.len() > LONGEST_PATH || folder.chars().any(char::is_control) {
            return Err(Wrong::Folder);
        }
        Ok(Address {
            user: user.map(str::to_owned),
            host: host.to_owned(),
            port,
            folder,
        })
    }

    /// The port and the folder: what follows the name of the computer.
    fn after_host(rest: &str, url: bool) -> Result<(Option<u16>, String), Wrong> {
        let Some(rest) = rest.strip_prefix(':') else {
            // `workshop`, or `workshop/srv/shop`.
            return Ok((None, rest.to_owned()));
        };
        let digits = rest.find(|c: char| !c.is_ascii_digit());
        let (number, folder) = rest.split_at(digits.unwrap_or(rest.len()));
        let is_port = !number.is_empty() && (folder.is_empty() || folder.starts_with('/'));
        if is_port {
            return Ok((Some(port(number)?), folder.to_owned()));
        }
        if url {
            return Err(Wrong::Port);
        }
        Ok((None, rest.to_owned()))
    }

    /// The name of the person there, when it is given.
    pub fn user(&self) -> Option<&str> {
        self.user.as_deref()
    }

    /// The computer, or the name the person gave it in their settings of
    /// `ssh`.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port, when it is given.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// The folder: from the root, or from the home there. Empty is the home.
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// The folder as the other computer is asked for it.
    pub fn path(&self) -> &str {
        match self.folder.as_str() {
            "" | "~" | "~/" => ".",
            folder => folder.strip_prefix("~/").unwrap_or(folder),
        }
    }

    /// The same computer, and the folder found there.
    pub fn at(&self, folder: &str) -> Address {
        Address {
            folder: folder.to_owned(),
            ..self.clone()
        }
    }

    /// The computer without its folder: what a person calls it.
    pub fn computer(&self) -> String {
        let mut text = String::new();
        if let Some(user) = &self.user {
            text = format!("{user}@");
        }
        if self.host.contains(':') {
            text.push_str(&format!("[{}]", self.host));
        } else {
            text.push_str(&self.host);
        }
        text
    }
}

/// As it is written, and read again.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.computer())?;
        if let Some(port) = self.port {
            write!(f, "{port}")?;
            if !self.folder.starts_with('/') {
                // A folder of the home, after a port.
                let folder = self.folder.strip_prefix("~/").unwrap_or(&self.folder);
                return write!(f, "/~/{folder}");
            }
        }
        f.write_str(&self.folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> (Option<String>, String, Option<u16>, String) {
        let a = Address::read(text).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        (a.user, a.host, a.port, a.folder)
    }

    #[test]
    fn an_address_is_read_as_it_is_written() {
        let of = |user: &str, host: &str, port, folder: &str| {
            let user = Some(user.to_owned()).filter(|u| !u.is_empty());
            (user, host.to_owned(), port, folder.to_owned())
        };
        for (text, wanted) in [
            (
                "nora@workshop:/srv/shop",
                of("nora", "workshop", None, "/srv/shop"),
            ),
            (" workshop:shop ", of("", "workshop", None, "shop")),
            ("workshop", of("", "workshop", None, "")),
            ("workshop:", of("", "workshop", None, "")),
            ("workshop:~/a b", of("", "workshop", None, "~/a b")),
            ("workshop:2222/srv", of("", "workshop", Some(2222), "/srv")),
            ("workshop:2222", of("", "workshop", Some(2222), "")),
            // A folder whose name starts with a number.
            ("workshop:2222-old", of("", "workshop", None, "2222-old")),
            (
                "ssh://nora@workshop:22/srv",
                of("nora", "workshop", Some(22), "/srv"),
            ),
            (
                "ssh://workshop/srv/a@b",
                of("", "workshop", None, "/srv/a@b"),
            ),
            ("[::1]:/srv", of("", "::1", None, "/srv")),
            ("nora@[::1]:22/srv", of("nora", "::1", Some(22), "/srv")),
            (
                "SHOP\\nora@10.0.0.1:/srv",
                of("SHOP\\nora", "10.0.0.1", None, "/srv"),
            ),
        ] {
            assert_eq!(read(text), wanted, "{text}");
        }
    }

    #[test]
    fn a_name_is_never_a_command() {
        for (text, why) in [
            ("-oProxyCommand=id:/srv", Wrong::Name),
            ("-lroot@workshop:/srv", Wrong::Name),
            ("nora@-oProxyCommand:/srv", Wrong::Name),
            ("work shop:/srv", Wrong::Name),
            ("workshop;id:/srv", Wrong::Name),
            ("$(id):/srv", Wrong::Name),
            ("nora`id`@workshop:/srv", Wrong::Name),
            ("nora\\@workshop:/srv", Wrong::Name),
            ("[::1:/srv", Wrong::Name),
            ("", Wrong::NoHost),
            ("nora@:/srv", Wrong::NoHost),
            (":/srv", Wrong::NoHost),
            ("/srv/shop", Wrong::NoHost),
            ("workshop:0/srv", Wrong::Port),
            ("workshop:65536/srv", Wrong::Port),
            ("ssh://workshop:shop", Wrong::Port),
            ("workshop:/srv\nid", Wrong::Folder),
            ("workshop:/srv\0", Wrong::Folder),
        ] {
            assert_eq!(Address::read(text), Err(why), "{text:?}");
        }
    }

    #[test]
    fn what_is_shown_is_read_again() {
        for text in [
            "nora@workshop:/srv/shop",
            "workshop:shop",
            "workshop:2222/srv",
            "[::1]:22/srv",
            "workshop:",
        ] {
            assert_eq!(Address::read(text).unwrap().to_string(), text);
        }
        // A folder of the home, with a port.
        let address = Address::read("workshop:2222").unwrap().at("shop");
        let again = Address::read(&address.to_string()).unwrap();
        assert_eq!((again.port(), again.path()), (Some(2222), address.path()));
    }

    #[test]
    fn the_folder_asked_for_is_one_ssh_knows() {
        for (text, path) in [
            ("workshop", "."),
            ("workshop:~", "."),
            ("workshop:~/shop", "shop"),
            ("workshop:/srv", "/srv"),
            ("workshop:22/~/shop", "shop"),
        ] {
            assert_eq!(Address::read(text).unwrap().path(), path, "{text}");
        }
    }
}
