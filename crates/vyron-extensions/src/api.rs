//! The version of the interface between VYRON and its extensions: what a
//! module exports and imports, what it is sent and what it answers.
//!
//! An extension says which version it was made for, in its manifest
//! (`api = "1.0"`) and in its module (the export `vyron_api`, which the
//! SDK writes). 1.1 added the extensions written in Rythme ([`RYTHME`]);
//! 1.2, what an extension keeps ([`STORAGE`]); 1.3, a command that runs by
//! itself ([`MOMENTS`]); 1.4, what it shows beside the code ([`PANELS`]);
//! 1.5, what it finds wrong in a file ([`PROBLEMS`]); 1.6, the one service it
//! talks to ([`SERVICE`]); 1.7, the other extensions it needs, and the
//! category the catalog puts it in ([`NEEDS`]); 1.8, the extensions written in
//! Go ([`GO`]); 1.9, the themes it brings ([`THEMES`]), the exact place of what
//! it finds and how serious it is, and the list of the files of the project
//! ([`PLACES`]). The SDK writes for [`MODULE`] unless it is told
//! another, so that what does not need more runs on an older VYRON too. The
//! rules:
//!
//! - a new **minor** version only adds: an optional field to what is sent
//!   or answered, a new import. An extension made for 1.0 runs on every
//!   VYRON of API 1.x; one made for 1.2 needs a VYRON of API 1.2 or later.
//!   One extension of each version is kept as it was that day in `tests/kept`,
//!   and must still run: a new version brings its own there;
//! - a new **major** version may change or remove anything: an extension
//!   made for another major version does not run, and must be rebuilt
//!   with the SDK of that version.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// A version of the interface: `major.minor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Api {
    /// Changes when something is changed or removed.
    pub major: u16,
    /// Changes when something is only added.
    pub minor: u16,
}

/// The version of the interface this VYRON offers.
pub const API: Api = Api { major: 1, minor: 9 };

/// The version the SDK writes for when it is told none: the first, that every
/// VYRON of the same major version runs.
pub const MODULE: Api = Api { major: 1, minor: 0 };

/// The first version an extension may be written in Rythme for.
pub const RYTHME: Api = Api { major: 1, minor: 1 };

/// The first version an extension may keep something for: the permission
/// `storage`, and what a module imports with it.
pub const STORAGE: Api = Api { major: 1, minor: 2 };

/// The first version a command may say when it runs by itself for: `on` and
/// `languages` in the manifest. A module exports and imports nothing more.
pub const MOMENTS: Api = Api { major: 1, minor: 3 };

/// The first version an extension may show a panel for: the permission
/// `panel`, and what a module imports with it.
pub const PANELS: Api = Api { major: 1, minor: 4 };

/// The first version a command may say what is wrong in a file for. It needs
/// no permission: it is told of what it was given.
pub const PROBLEMS: Api = Api { major: 1, minor: 5 };

/// The first version an extension may talk to a service for: the permission
/// `service`, the table `[service]`, and what a module imports with it.
pub const SERVICE: Api = Api { major: 1, minor: 6 };

/// The first version an extension may say what it needs of the others for, and
/// its category: `[needs]` and `category` in the manifest. A module exports
/// and imports nothing more.
pub const NEEDS: Api = Api { major: 1, minor: 7 };

/// The first version an extension may be written in Go for: a module that asks
/// for the system Go builds for, WASI, and is given an empty one.
pub const GO: Api = Api { major: 1, minor: 8 };

/// The first version an extension may bring themes for: `[[themes]]` in the
/// manifest. One that only brings some has no command and no module.
pub const THEMES: Api = Api { major: 1, minor: 9 };

/// The first version a command may say where in a line a problem is, and how
/// serious, and read the list of the files of the project for.
pub const PLACES: Api = Api { major: 1, minor: 9 };

/// The version an extension that does not say is made for: the first.
pub const FIRST: Api = Api { major: 1, minor: 0 };

impl Api {
    /// Reads `1.0`.
    pub fn parse(text: &str) -> Option<Api> {
        let (major, minor) = text.trim().split_once('.')?;
        let number = |s: &str| {
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse().ok())
                .flatten()
        };
        Some(Api {
            major: number(major)?,
            minor: number(minor)?,
        })
    }

    /// As `vyron_api` answers it: the major version in the 16 high bits,
    /// the minor one in the 16 low bits.
    pub fn packed(self) -> u32 {
        (u32::from(self.major) << 16) | u32::from(self.minor)
    }

    /// From what `vyron_api` answers.
    pub fn unpacked(packed: u32) -> Api {
        Api {
            major: (packed >> 16) as u16,
            minor: (packed & 0xFFFF) as u16,
        }
    }

    /// Whether an extension made for this version runs on a VYRON that
    /// offers `host`: the same major version, and no later minor one.
    pub fn runs_on(self, host: Api) -> bool {
        self.major == host.major && self.minor <= host.minor
    }

    /// What to update so that an extension made for this version runs on
    /// a VYRON that offers `host`; none when it runs.
    pub fn to_update(self, host: Api) -> Option<Side> {
        if self.runs_on(host) {
            None
        } else if self > host {
            Some(Side::Vyron)
        } else {
            Some(Side::Extension)
        }
    }
}

/// What has to be updated for an extension to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// VYRON: the extension is newer.
    Vyron,
    /// The extension: it was made for an interface this VYRON no longer
    /// offers.
    Extension,
}

impl fmt::Display for Api {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

impl Serialize for Api {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Api {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Api, D::Error> {
        let text = String::deserialize(deserializer)?;
        Api::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!("api: {text:?} is not a version like \"1.0\""))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_a_version() {
        assert_eq!(Api::parse("1.0"), Some(Api { major: 1, minor: 0 }));
        assert_eq!(
            Api::parse(" 2.13 "),
            Some(Api {
                major: 2,
                minor: 13
            })
        );
        for bad in [
            "", "1", "1.", ".1", "1.0.0", "a.b", "-1.0", "1.+2", "70000.0",
        ] {
            assert_eq!(Api::parse(bad), None, "{bad}");
        }
        assert_eq!(API.to_string(), "1.9");
        let api = Api {
            major: 3,
            minor: 65_535,
        };
        assert_eq!(Api::unpacked(api.packed()), api);
        assert_eq!(API.packed(), 0x0001_0009);
    }

    #[test]
    fn the_same_major_and_no_later_minor_runs() {
        let v = |major, minor| Api { major, minor };
        let host = v(1, 2);
        assert!(v(1, 0).runs_on(host) && v(1, 2).runs_on(host));
        assert!(!v(1, 3).runs_on(host) && !v(2, 0).runs_on(host) && !v(0, 9).runs_on(host));
        assert_eq!(v(1, 1).to_update(host), None);
        assert_eq!(v(1, 3).to_update(host), Some(Side::Vyron));
        assert_eq!(v(2, 0).to_update(host), Some(Side::Vyron));
        assert_eq!(v(0, 9).to_update(host), Some(Side::Extension));
        for known in [
            FIRST, MODULE, RYTHME, STORAGE, MOMENTS, PANELS, PROBLEMS, SERVICE, NEEDS, GO, THEMES,
            PLACES,
        ] {
            assert!(known.runs_on(API));
        }
    }
}
