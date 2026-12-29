//! What kind of hash a string is, and whether it is fit to keep passwords
//! (the slow, salted ones are; the fast ones are not), and the checksums
//! of a file or a text, compared with the one expected.

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::io::{self, Read};

/// What a hash may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guess {
    /// Its name.
    pub name: &'static str,
    /// Made to keep passwords: slow and salted.
    pub for_passwords: bool,
    /// Holds a salt, whether or not it is slow enough.
    pub salted: bool,
}

const fn g(name: &'static str, for_passwords: bool) -> Guess {
    Guess {
        name,
        for_passwords,
        salted: for_passwords,
    }
}

/// Made for passwords and salted, but too fast today.
const fn outdated(name: &'static str) -> Guess {
    Guess {
        name,
        for_passwords: false,
        salted: true,
    }
}

/// What a string may be the hash of, the likeliest first.
pub fn identify(text: &str) -> Vec<Guess> {
    let s = text.trim();
    let hex = !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit());
    let prefixed = |p: &str| s.starts_with(p);
    if prefixed("$argon2id$") || prefixed("$argon2i$") || prefixed("$argon2d$") {
        return vec![g("Argon2", true)];
    }
    if (prefixed("$2a$") || prefixed("$2b$") || prefixed("$2y$")) && s.len() == 60 {
        return vec![g("bcrypt", true)];
    }
    if prefixed("$scrypt$") || prefixed("$7$") {
        return vec![g("scrypt", true)];
    }
    if prefixed("$y$") {
        return vec![g("yescrypt", true)];
    }
    if prefixed("pbkdf2_sha256$") || prefixed("$pbkdf2") {
        return vec![g("PBKDF2", true)];
    }
    if prefixed("$6$") {
        return vec![g("SHA-512 crypt", true)];
    }
    if prefixed("$5$") {
        return vec![g("SHA-256 crypt", true)];
    }
    if prefixed("$1$") {
        return vec![outdated("MD5 crypt")];
    }
    if prefixed("$apr1$") {
        return vec![outdated("Apache MD5")];
    }
    if prefixed("$P$") || prefixed("$H$") {
        return vec![outdated("phpass")];
    }
    if prefixed("{SSHA}") {
        return vec![outdated("LDAP SHA-1")];
    }
    if prefixed("{SHA}") {
        return vec![g("LDAP SHA-1", false)];
    }
    if prefixed("*") && s.len() == 41 && s[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return vec![g("MySQL 4.1+", false)];
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() == 3 && s.starts_with("eyJ") {
        return vec![g("JWT", false)];
    }
    if hex {
        return match s.len() {
            8 => vec![g("CRC-32", false)],
            16 => vec![g("MySQL 3", false), g("CRC-64", false)],
            32 => vec![g("MD5", false), g("NTLM", false), g("MD4", false)],
            40 => vec![g("SHA-1", false), g("RIPEMD-160", false)],
            56 => vec![g("SHA-224", false), g("SHA3-224", false)],
            64 => vec![
                g("SHA-256", false),
                g("SHA3-256", false),
                g("BLAKE2s", false),
            ],
            96 => vec![g("SHA-384", false), g("SHA3-384", false)],
            128 => vec![
                g("SHA-512", false),
                g("SHA3-512", false),
                g("BLAKE2b", false),
            ],
            _ => Vec::new(),
        };
    }
    let b64 = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c));
    if b64 {
        return match s.len() {
            24 => vec![g("MD5 (Base64)", false)],
            28 => vec![g("SHA-1 (Base64)", false)],
            44 => vec![g("SHA-256 (Base64)", false)],
            88 => vec![g("SHA-512 (Base64)", false)],
            _ => Vec::new(),
        };
    }
    Vec::new()
}

/// The checksums of some bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sums {
    /// MD5.
    pub md5: String,
    /// SHA-1.
    pub sha1: String,
    /// SHA-256.
    pub sha256: String,
    /// SHA-512.
    pub sha512: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The checksums of some bytes.
pub fn sums(bytes: &[u8]) -> Sums {
    Sums {
        md5: hex(&Md5::digest(bytes)),
        sha1: hex(&Sha1::digest(bytes)),
        sha256: hex(&Sha256::digest(bytes)),
        sha512: hex(&Sha512::digest(bytes)),
    }
}

/// The checksums of what `from` gives, as they are read: a file may be larger
/// than the memory. `said` is told how much was read, and says whether to go
/// on; none when it does not.
pub fn sums_of(from: &mut dyn Read, said: &mut dyn FnMut(u64) -> bool) -> io::Result<Option<Sums>> {
    let (mut md5, mut sha1) = (Md5::new(), Sha1::new());
    let (mut sha256, mut sha512) = (Sha256::new(), Sha512::new());
    let mut room = vec![0; 1024 * 1024];
    let mut read = 0;
    while said(read) {
        let got = match from.read(&mut room) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            got => got?,
        };
        if got == 0 {
            return Ok(Some(Sums {
                md5: hex(&md5.finalize()),
                sha1: hex(&sha1.finalize()),
                sha256: hex(&sha256.finalize()),
                sha512: hex(&sha512.finalize()),
            }));
        }
        let part = &room[..got];
        md5.update(part);
        sha1.update(part);
        sha256.update(part);
        sha512.update(part);
        read += got as u64;
    }
    Ok(None)
}

/// Which checksum is the one expected, if one is.
pub fn matches(s: &Sums, expected: &str) -> Option<&'static str> {
    let e: String = expected
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if e.is_empty() {
        return None;
    }
    [
        ("MD5", &s.md5),
        ("SHA-1", &s.sha1),
        ("SHA-256", &s.sha256),
        ("SHA-512", &s.sha512),
    ]
    .into_iter()
    .find(|(_, v)| **v == e)
    .map(|(n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_hashes() {
        let names = |s: &str| identify(s).iter().map(|g| g.name).collect::<Vec<_>>();
        assert_eq!(names(&hex(&Md5::digest(b"x")))[0], "MD5");
        assert_eq!(names(&hex(&Sha256::digest(b"x")))[0], "SHA-256");
        assert_eq!(names(&hex(&Sha512::digest(b"x")))[0], "SHA-512");
        let bcrypt = format!("$2b$12${}", "a".repeat(53));
        assert_eq!(identify(&bcrypt), vec![g("bcrypt", true)]);
        assert!(
            identify("$argon2id$v=19$m=65536,t=3,p=4$c2FsdA$aGFzaA")
                .iter()
                .all(|g| g.for_passwords)
        );
        assert_eq!(names("$1$salt$hash")[0], "MD5 crypt");
        assert_eq!(names("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln")[0], "JWT");
        assert!(identify("not a hash at all").is_empty());
        assert!(
            identify(&hex(&Sha1::digest(b"x")))
                .iter()
                .all(|g| !g.for_passwords)
        );
    }

    #[test]
    fn checks_sums() {
        let s = sums(b"abc");
        assert_eq!(
            s.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(s.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            matches(
                &s,
                "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  file.iso"
            ),
            Some("SHA-256")
        );
        assert_eq!(matches(&s, "900150983cd24fb0d6963f7d28e17f72"), Some("MD5"));
        assert_eq!(matches(&s, "deadbeef"), None);
        assert_eq!(matches(&s, ""), None);
    }
}
