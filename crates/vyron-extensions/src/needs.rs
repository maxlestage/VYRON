//! What an extension needs of the others: which must be installed and turned
//! on, and in which versions.
//!
//! ```toml
//! api = "1.7"
//! category = "engine"
//!
//! [needs]
//! "nora.lists" = ">=1.2"
//! ```
//!
//! It is looked at before an extension is installed: one that misses something
//! is not, and says what. An extension that is needed can still be removed, or
//! turned off; the others say then what they miss.

use crate::library::Installed;
use crate::manifest::Manifest;
use semver::{Version, VersionReq};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Why something an extension needs is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unmet {
    /// It is not installed.
    Absent {
        /// Which extension.
        id: String,
        /// The versions that would do.
        wants: VersionReq,
    },
    /// It is, in a version that does not do: most often one too old.
    Version {
        /// Which extension.
        id: String,
        /// The versions that would do.
        wants: VersionReq,
        /// The one there.
        has: Version,
    },
    /// It is, turned off by the person, or by VYRON for it was changed.
    Off {
        /// Which extension.
        id: String,
    },
    /// It needs, itself or by another, the one that needs it: their ids, the
    /// first one again at the end.
    Loop(Vec<String>),
}

impl fmt::Display for Unmet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unmet::Absent { id, wants } => write!(f, "{id} {wants} is not installed"),
            Unmet::Version { id, wants, has } => {
                write!(f, "{id} {has} is installed, {wants} is needed")
            }
            Unmet::Off { id } => write!(f, "{id} is turned off"),
            Unmet::Loop(ids) => write!(f, "they need each other: {}", ids.join(" → ")),
        }
    }
}

/// What this extension misses among those installed. One that is not there is
/// looked for in `offered`, to say at once that it would need this one back.
pub(crate) fn unmet(m: &Manifest, installed: &[Installed], offered: &[&Manifest]) -> Vec<Unmet> {
    let there = |id: &str| installed.iter().find(|e| e.manifest.id == id);
    let mut known: BTreeMap<&str, &Manifest> = BTreeMap::new();
    known.extend(offered.iter().map(|m| (m.id.as_str(), *m)));
    known.extend(
        installed
            .iter()
            .map(|e| (e.manifest.id.as_str(), &e.manifest)),
    );
    known.insert(&m.id, m);
    let one = |(id, wants): (&String, &VersionReq)| {
        if let Some(way) = way_back(id, &m.id, &known) {
            let ids = std::iter::once(m.id.clone()).chain(way);
            return Some(Unmet::Loop(ids.collect()));
        }
        let (id, wants) = (id.clone(), wants.clone());
        match there(&id) {
            None => Some(Unmet::Absent { id, wants }),
            Some(e) if !wants.matches(&e.manifest.version) => Some(Unmet::Version {
                id,
                wants,
                has: e.manifest.version.clone(),
            }),
            Some(e) if !e.enabled => Some(Unmet::Off { id }),
            Some(_) => None,
        }
    };
    m.needs.iter().filter_map(one).collect()
}

/// The shortest way from an extension to another by what each needs, both
/// included.
fn way_back(from: &str, to: &str, known: &BTreeMap<&str, &Manifest>) -> Option<Vec<String>> {
    let mut seen = BTreeSet::from([from.to_owned()]);
    let mut ways = std::collections::VecDeque::from([vec![from.to_owned()]]);
    while let Some(way) = ways.pop_front() {
        let last = way.last()?;
        if last == to {
            return Some(way);
        }
        let needs = known.get(last.as_str()).map(|m| m.needs.keys());
        for next in needs.into_iter().flatten() {
            if seen.insert(next.clone()) {
                ways.push_back(way.iter().chain([next]).cloned().collect());
            }
        }
    }
    None
}
