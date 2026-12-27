//! Which project it is.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::str::FromStr;

/// The identity of a project: 128 bits, written as 32 hexadecimal digits.
///
/// It finds again what VYRON keeps of a project whose folder was moved. It
/// gives no right, and nothing in the project says it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectId([u8; 16]);

/// A text that is not an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAnId;

impl fmt::Display for NotAnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not the identity of a project")
    }
}

impl std::error::Error for NotAnId {}

impl ProjectId {
    /// A new one, that no other project has.
    pub fn random() -> std::io::Result<ProjectId> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
        Ok(ProjectId(bytes))
    }

    /// That of a branch of an online project: the same each time it is
    /// opened, in whatever folder. A server is named in any case; a project
    /// and a branch as they are.
    ///
    /// Never to be changed: what is kept is named after it.
    pub fn of_online(server: &str, repository: &str, branch: &str) -> ProjectId {
        let server = server.to_ascii_lowercase();
        ProjectId::named(b"vyron online project 1", &[&server, repository, branch])
    }

    /// That of a folder of another computer, reached with `ssh`: the same
    /// each time it is opened. The computer is named as the person does, who
    /// can have given two of them names that only differ by a capital; its
    /// port is 0 when they gave none.
    ///
    /// Never to be changed: what is kept is named after it.
    pub fn of_remote(host: &str, port: u16, folder: &str) -> ProjectId {
        ProjectId::named(
            b"vyron remote project 1",
            &[host, &port.to_string(), folder],
        )
    }

    fn named(kind: &[u8], parts: &[&str]) -> ProjectId {
        let mut hash = Sha256::new();
        hash.update(kind);
        for part in parts {
            // Its length first: `a/b` and `c` are not `a` and `b/c`.
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&hash.finalize()[..16]);
        ProjectId(bytes)
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ProjectId({self})")
    }
}

impl FromStr for ProjectId {
    type Err = NotAnId;

    /// Only as it is written: files are named after it, so that nothing else
    /// may be read as one.
    fn from_str(text: &str) -> Result<ProjectId, NotAnId> {
        let digit = |b: u8| match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            _ => Err(NotAnId),
        };
        let text: &[u8; 32] = text.as_bytes().try_into().map_err(|_| NotAnId)?;
        let mut bytes = [0; 16];
        for (byte, [high, low]) in bytes.iter_mut().zip(text.as_chunks::<2>().0) {
            *byte = digit(*high)? << 4 | digit(*low)?;
        }
        Ok(ProjectId(bytes))
    }
}

impl TryFrom<String> for ProjectId {
    type Error = NotAnId;

    fn try_from(text: String) -> Result<ProjectId, NotAnId> {
        text.parse()
    }
}

impl From<ProjectId> for String {
    fn from(id: ProjectId) -> String {
        id.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_written_and_read_the_same_and_nothing_else_is_one() {
        let id = ProjectId::random().unwrap();
        assert_ne!(id, ProjectId::random().unwrap());
        let text = id.to_string();
        assert_eq!(text.len(), 32);
        assert_eq!(text.parse(), Ok(id));
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{text}\""));
        assert_eq!(serde_json::from_str::<ProjectId>(&json).unwrap(), id);
        for other in [
            String::new(),
            text[1..].to_owned(),
            format!("{text}0"),
            "A".repeat(32),
            "g".repeat(32),
            "é".repeat(16),
            format!("../{}", &text[3..]),
            format!("+{}", &text[1..]),
        ] {
            assert_eq!(other.parse::<ProjectId>(), Err(NotAnId), "{other}");
            assert!(serde_json::from_value::<ProjectId>(other.into()).is_err());
        }
    }

    #[test]
    fn a_folder_of_another_computer_has_the_same_each_time() {
        let of = ProjectId::of_remote;
        let shop = of("workshop", 0, "/srv/shop");
        // Kept in the names of folders: it never changes.
        assert_eq!(shop.to_string(), "65b51910cf0bc8ecf8a652188578a03e");
        for other in [
            of("Workshop", 0, "/srv/shop"),
            of("workshop", 22, "/srv/shop"),
            of("workshop", 0, "/srv/Shop"),
            of("workshop0", 0, "/srv/shop"),
            ProjectId::of_online("workshop", "0", "/srv/shop"),
        ] {
            assert_ne!(shop, other);
        }
    }

    #[test]
    fn an_online_project_has_the_same_from_one_day_to_the_next() {
        let of = ProjectId::of_online;
        let main = of("example.com", "nora/shop", "main");
        // Kept in the names of files: it never changes.
        assert_eq!(main.to_string(), "45e7de0a9424e7af5db6612bc668e7ca");
        assert_eq!(main, of("Example.COM", "nora/shop", "main"));
        for other in [
            of("example.org", "nora/shop", "main"),
            of("example.com", "nora/Shop", "main"),
            of("example.com", "nora/shop", "Main"),
            of("example.com", "nora", "shop/main"),
            of("example.comn", "ora/shop", "main"),
        ] {
            assert_ne!(main, other);
        }
    }
}
