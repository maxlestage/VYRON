//! Versions as the registries write them — `1.2.3`, `v1.2.3`, `2.0.0-rc.1`,
//! `2024.1` — compared by their numbers.

use std::cmp::Ordering;

/// A version: its numbers, and whether it is a pre-release. `1.2` and
/// `1.2.0` are the same version.
#[derive(Debug, Clone)]
pub struct Version {
    /// `1.2.3` → `[1, 2, 3]`.
    pub numbers: Vec<u64>,
    /// `-rc.1`, `b2`, `.dev0`…: comes before the same numbers without it.
    pub pre: bool,
}

impl Version {
    /// Reads the first version in a text: `^1.2`, `>=2.0,<3`, `v0.4.1`,
    /// `==2.31.0`. None when there is no number.
    pub fn parse(text: &str) -> Option<Version> {
        let start = text.find(|c: char| c.is_ascii_digit())?;
        let rest = &text[start..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+'))
            .unwrap_or(rest.len());
        let token = &rest[..end];
        let mut numbers = Vec::new();
        let mut pre = false;
        for part in token.split('.') {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() {
                pre = true;
                break;
            }
            numbers.push(digits.parse().unwrap_or(0));
            if digits.len() < part.len() {
                // `0-rc1`, `0b2`, `0+build`: a build is not a pre-release.
                pre = !part[digits.len()..].starts_with('+');
                break;
            }
        }
        Some(Version { numbers, pre })
    }

    /// The first number: what changes for a breaking change. With `0.x`,
    /// the second one does.
    pub fn breaking_part(&self) -> (u64, u64) {
        let major = self.numbers.first().copied().unwrap_or(0);
        if major == 0 {
            (0, self.numbers.get(1).copied().unwrap_or(0))
        } else {
            (major, 0)
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.numbers.len().max(other.numbers.len());
        for i in 0..n {
            let a = self.numbers.get(i).copied().unwrap_or(0);
            let b = other.numbers.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        // `1.0.0-rc` comes before `1.0.0`.
        other.pre.cmp(&self.pre)
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// How far behind the latest version a version is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Behind {
    /// It is the latest, or newer.
    No,
    /// A newer version keeps the same API (`1.2` → `1.4`).
    Compatible,
    /// The newer version may break the code (`1.x` → `2.0`, `0.3` → `0.4`).
    Breaking,
}

/// Compares the version used with the latest one.
pub fn behind(used: &str, latest: &str) -> Behind {
    match (Version::parse(used), Version::parse(latest)) {
        (Some(u), Some(l)) if u < l => {
            if u.breaking_part() == l.breaking_part() {
                Behind::Compatible
            } else {
                Behind::Breaking
            }
        }
        _ => Behind::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_compares_versions() {
        let v = |s: &str| Version::parse(s).unwrap();
        assert_eq!(v("^1.2").numbers, [1, 2]);
        assert_eq!(v(">=2.0,<3").numbers, [2, 0]);
        assert_eq!(v("v0.4.1").numbers, [0, 4, 1]);
        assert_eq!(v("==2.31.0").numbers, [2, 31, 0]);
        assert!(v("2.0.0-rc.1").pre);
        assert!(v("1.0b2").pre);
        assert!(!v("1.0.0+build5").pre);
        assert!(Version::parse("*").is_none());
        assert!(v("1.2.10") > v("1.2.9"));
        assert!(v("1.2") == v("1.2.0"));
        assert!(v("1.0.0-rc.1") < v("1.0.0"));
        assert_eq!(behind("1.2.3", "1.4.0"), Behind::Compatible);
        assert_eq!(behind("^1.2", "2.0.1"), Behind::Breaking);
        assert_eq!(behind("0.3.1", "0.4.0"), Behind::Breaking);
        assert_eq!(behind("0.3.1", "0.3.9"), Behind::Compatible);
        assert_eq!(behind("2.0.0", "2.0.0"), Behind::No);
        assert_eq!(behind("3.0.0", "2.9.0"), Behind::No);
        assert_eq!(behind("latest", "2.9.0"), Behind::No);
    }
}
