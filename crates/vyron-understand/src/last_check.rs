//! The last check of the dependencies of a project, kept from one session
//! to the next: a known flaw does not leave the health of the project
//! because VYRON was closed.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use vyron_deps::{Advisory, Dependency, Ecosystem, Findings};
use vyron_filesystem::projects::Project;

/// How long OSV's silence about a version is worth something: a month.
/// After that the flaws known then are still shown, but the dependencies
/// are to be checked again.
pub const GOOD_FOR: i64 = 30 * 86_400;

/// A version of a dependency.
type Used = (Ecosystem, String, String);

/// What is written.
#[derive(Serialize, Deserialize)]
struct Written {
    /// When it was checked, in seconds since 1970.
    at: i64,
    /// The versions asked about.
    asked: Vec<Used>,
    /// The latest version of each dependency.
    latest: Vec<Used>,
    /// The vulnerabilities of the versions used.
    advisories: Vec<(Used, Vec<Advisory>)>,
}

/// Where the last check of a project is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastCheck {
    file: PathBuf,
}

fn used(deps: &[Dependency]) -> impl Iterator<Item = Used> {
    deps.iter()
        .filter(|d| d.ecosystem.is_checked())
        .filter_map(|d| Some((d.ecosystem, d.name.clone(), d.resolved.clone()?)))
}

impl LastCheck {
    /// That of a project, in a folder of VYRON.
    pub fn of_project(dir: &Path, project: &Project) -> LastCheck {
        LastCheck {
            file: project.file(dir, ".json"),
        }
    }

    /// That an older VYRON kept of the folder `root`.
    pub fn of(dir: &Path, root: &Path) -> LastCheck {
        LastCheck {
            file: dir.join(crate::kept_name(root, "json")),
        }
    }

    /// Keeps what a check of `deps` found at `at`. A check that OSV did
    /// not answer keeps nothing: the one before knew more.
    pub fn keep(&self, deps: &[Dependency], found: &Findings, at: i64) -> std::io::Result<()> {
        if !found.vulnerabilities_checked {
            return Ok(());
        }
        let mut asked: Vec<Used> = used(deps).collect();
        asked.sort();
        asked.dedup();
        let mut latest: Vec<Used> = found
            .latest
            .iter()
            .map(|((e, name), v)| (*e, name.clone(), v.clone()))
            .collect();
        latest.sort();
        let mut advisories: Vec<(Used, Vec<Advisory>)> = found
            .advisories
            .iter()
            .map(|(k, a)| (k.clone(), a.clone()))
            .collect();
        advisories.sort_by(|a, b| a.0.cmp(&b.0));
        let text = serde_json::to_string(&Written {
            at,
            asked,
            latest,
            advisories,
        })
        .map_err(std::io::Error::other)?;
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        vyron_filesystem::write_atomic(&self.file, text.as_bytes())
    }

    /// What it found, for the dependencies `root` has now.
    pub fn findings(&self, root: &Path) -> Option<Findings> {
        // Most projects were never checked: nothing to look for then.
        if !self.file.is_file() {
            return None;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let now = now.map_or(0, |since| since.as_secs() as i64);
        let (findings, _) = self.read(&vyron_deps::scan(root), now)?;
        Some(findings)
    }

    /// What the last check found, and when. It counts as a check of `deps`
    /// only when it asked about each version they use, less than
    /// [`GOOD_FOR`] before `now`; when no version is known any more (no
    /// lock file), it says nothing of them.
    pub fn read(&self, deps: &[Dependency], now: i64) -> Option<(Findings, i64)> {
        let text = std::fs::read_to_string(&self.file).ok()?;
        let w: Written = serde_json::from_str(&text).ok()?;
        let asked: HashSet<Used> = w.asked.into_iter().collect();
        let mut now_used = used(deps).peekable();
        let good = now - w.at < GOOD_FOR
            && now_used.peek().is_some()
            && now_used.all(|k| asked.contains(&k));
        let findings = Findings {
            vulnerabilities_checked: good,
            ask_again: !good,
            latest: w.latest.into_iter().map(|(e, n, v)| ((e, n), v)).collect(),
            advisories: w.advisories.into_iter().collect(),
            errors: Vec::new(),
        };
        Some((findings, w.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dep(name: &str, version: &str) -> Dependency {
        Dependency {
            ecosystem: Ecosystem::Cargo,
            name: name.into(),
            wanted: version.into(),
            resolved: Some(version.into()),
            dev: false,
            manifest: PathBuf::from("Cargo.toml"),
            line: 0,
        }
    }

    #[test]
    fn a_known_flaw_is_still_known_in_the_next_session() {
        let dir = std::env::temp_dir().join(format!("vyron-last-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let kept = LastCheck::of(&dir, Path::new("/work/shop"));
        let deps = [dep("time", "0.1.0"), dep("serde", "1.0.200")];
        assert_eq!(kept.read(&deps, 100), None);

        let mut found = Findings {
            vulnerabilities_checked: true,
            ..Findings::default()
        };
        found.advisories.insert(
            (Ecosystem::Cargo, "time".into(), "0.1.0".into()),
            vec![Advisory {
                id: "RUSTSEC-2020-0071".into(),
                summary: "Segfault".into(),
                severity: None,
                fixed: vec!["0.2.23".into()],
                aliases: Vec::new(),
            }],
        );
        found
            .latest
            .insert((Ecosystem::Cargo, "serde".into()), "1.0.300".into());
        kept.keep(&deps, &found, 100).unwrap();
        assert_eq!(kept.read(&deps, 200), Some((found.clone(), 100)));

        // Without an answer, the check before stays.
        kept.keep(&deps, &Findings::default(), 300).unwrap();
        assert_eq!(kept.read(&deps, 400), Some((found.clone(), 100)));

        // A version nobody asked about, or a check too old: to check
        // again, and what was known stays known.
        let more = [dep("time", "0.1.0"), dep("serde", "1.0.201")];
        for (deps, now) in [(&more[..], 400), (&deps[..], 100 + GOOD_FOR)] {
            let (f, _) = kept.read(deps, now).unwrap();
            assert!(!f.vulnerabilities_checked && f.ask_again);
            assert_eq!(f.advisories_of(&deps[0]).len(), 1);
        }

        // The lock file is gone: no version is known, so none is safe.
        let unlocked = [Dependency {
            resolved: None,
            ..dep("time", "0.1.0")
        }];
        let (f, _) = kept.read(&unlocked, 200).unwrap();
        assert!(!f.vulnerabilities_checked && f.ask_again);

        // Another project has its own.
        assert_eq!(
            LastCheck::of(&dir, Path::new("/work/blog")).read(&deps, 200),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
