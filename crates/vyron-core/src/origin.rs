//! Which VYRON this is: its version, the commit it was built from and the
//! date of that commit. Two trial programs have the same version; the
//! commit tells them apart.
//!
//! Only the application is built again at each commit: it knows it, and
//! says it here ([`set`]) when it starts, for all the others.

use std::fmt;
use std::sync::OnceLock;

/// The characters of a hash that are shown, as on the pages of GitHub and
/// in the names of the trial packages.
const SHORT: usize = 7;

static HERE: OnceLock<Origin> = OnceLock::new();

/// The commit a program was built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    /// The whole hash of the commit.
    pub commit: &'static str,
    /// Its date, `YYYY-MM-DD`.
    pub date: &'static str,
    /// Built from a folder where someone works, which may hold changes that
    /// the commit does not have.
    pub local: bool,
}

impl Origin {
    /// The first characters of the hash.
    pub fn short(&self) -> &'static str {
        self.commit.get(..SHORT).unwrap_or(self.commit)
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let local = if self.local { ", local build" } else { "" };
        write!(f, "{}, {}{local}", self.short(), self.date)
    }
}

/// Says which commit this program was built from. Without this, or with an
/// empty commit, it is not known.
pub fn set(origin: Origin) {
    if !origin.commit.is_empty() {
        // A program is built from one commit: the first said stays.
        let _ = HERE.set(origin);
    }
}

/// The commit of this program, if it is known.
pub fn get() -> Option<Origin> {
    HERE.get().copied()
}

/// The version of this program, with its commit: `0.1.0 (abc1234,
/// 2026-12-23)`.
pub fn version() -> String {
    written(get())
}

/// The version with this commit. In English, as in the reports it goes in.
fn written(origin: Option<Origin>) -> String {
    let from = origin.map_or("unknown commit".to_owned(), |o| o.to_string());
    format!("{} ({from})", crate::VERSION)
}

/// What to copy to say which VYRON one has, and on what system.
pub fn identity() -> String {
    format!(
        "{} {} · {} {}",
        crate::NAME,
        version(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: Origin = Origin {
        commit: "0123456789abcdef0123456789abcdef01234567",
        date: "2026-12-23",
        local: false,
    };

    #[test]
    fn the_version_says_its_commit_or_that_it_is_unknown() {
        let v = crate::VERSION;
        assert_eq!(written(Some(COMMIT)), format!("{v} (0123456, 2026-12-23)"));
        let local = Origin {
            local: true,
            ..COMMIT
        };
        assert_eq!(
            written(Some(local)),
            format!("{v} (0123456, 2026-12-23, local build)")
        );
        assert_eq!(written(None), format!("{v} (unknown commit)"));
    }

    #[test]
    fn the_first_commit_said_stays_and_none_is_not_one() {
        set(Origin {
            commit: "",
            ..COMMIT
        });
        assert_eq!(get(), None);
        set(COMMIT);
        set(Origin {
            commit: "ffffffffff",
            ..COMMIT
        });
        assert_eq!(get(), Some(COMMIT));
        assert!(identity().starts_with("VYRON "), "{}", identity());
        assert!(identity().contains("(0123456, 2026-12-23) · "));
    }
}
