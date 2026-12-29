//! The last check of the dependencies of a project, kept from one session
//! to the next: a known flaw does not leave the health of the project
//! because VYRON was closed.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use vyron_deps::{Advisory, Dependency, Findings, Kept, Used, Whole, all_used, used};
use vyron_filesystem::projects::Project;

/// How long OSV's silence about a version is worth something: a month.
/// After that the flaws known then are still shown, but the dependencies
/// are to be checked again.
pub const GOOD_FOR: i64 = 30 * 86_400;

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
    /// What says that nobody maintains a package any more.
    #[serde(default)]
    unmaintained: Vec<(Used, Vec<Advisory>)>,
}

/// Where the last check of a project is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastCheck {
    file: PathBuf,
}

/// The packages the project at `root` is made of, without looking for their
/// licences where Cargo and Go keep what they download.
pub fn made_of(root: &Path, deps: &[Dependency]) -> Whole {
    vyron_deps::whole(root, deps, &Kept::default())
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

    /// Keeps what a check of `deps`, and of what they bring, found at `at`.
    /// A check that OSV did not answer keeps nothing: the one before knew
    /// more.
    pub fn keep(
        &self,
        deps: &[Dependency],
        whole: &Whole,
        found: &Findings,
        at: i64,
    ) -> std::io::Result<()> {
        if !found.vulnerabilities_checked {
            return Ok(());
        }
        let mut asked: Vec<Used> = all_used(deps, whole);
        asked.sort();
        let mut latest: Vec<Used> = found
            .latest
            .iter()
            .map(|((e, name), v)| (*e, name.clone(), v.clone()))
            .collect();
        latest.sort();
        let sorted = |of: &HashMap<Used, Vec<Advisory>>| {
            let mut all: Vec<_> = of.iter().map(|(k, a)| (k.clone(), a.clone())).collect();
            all.sort_by(|a, b| a.0.cmp(&b.0));
            all
        };
        let text = serde_json::to_string(&Written {
            at,
            asked,
            latest,
            advisories: sorted(&found.advisories),
            unmaintained: sorted(&found.unmaintained),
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
        let deps = vyron_deps::scan(root);
        let (findings, _) = self.read(&deps, &made_of(root, &deps), now)?;
        Some(findings)
    }

    /// What the last check found, and when. It counts as a check of `deps`
    /// only when it asked about each version they and what they bring
    /// (`whole`) use, less than [`GOOD_FOR`] before `now`; when no version
    /// is known any more (no lock file), it says nothing of them.
    pub fn read(&self, deps: &[Dependency], whole: &Whole, now: i64) -> Option<(Findings, i64)> {
        let text = std::fs::read_to_string(&self.file).ok()?;
        let w: Written = serde_json::from_str(&text).ok()?;
        // An older VYRON kept the names as the manifests write them.
        let same = |(e, name, version): Used| used(e, &name, &version);
        let asked: HashSet<Used> = w.asked.into_iter().map(same).collect();
        let mut now_used = all_used(deps, whole).into_iter().peekable();
        let good = now - w.at < GOOD_FOR
            && now_used.peek().is_some()
            && now_used.all(|k| asked.contains(&k));
        let all =
            |of: Vec<(Used, Vec<Advisory>)>| of.into_iter().map(|(k, a)| (same(k), a)).collect();
        let findings = Findings {
            vulnerabilities_checked: good,
            ask_again: !good,
            latest: w.latest.into_iter().map(|(e, n, v)| ((e, n), v)).collect(),
            advisories: all(w.advisories),
            unmaintained: all(w.unmaintained),
            errors: Vec::new(),
        };
        Some((findings, w.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_deps::Ecosystem;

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
        assert_eq!(kept.read(&deps, &Whole::default(), 100), None);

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
        found.unmaintained.insert(
            (Ecosystem::Cargo, "serde".into(), "1.0.200".into()),
            vec![Advisory {
                id: "RUSTSEC-0000-0001".into(),
                summary: "serde is unmaintained".into(),
                severity: None,
                fixed: Vec::new(),
                aliases: Vec::new(),
            }],
        );
        kept.keep(&deps, &Whole::default(), &found, 100).unwrap();
        assert_eq!(
            kept.read(&deps, &Whole::default(), 200),
            Some((found.clone(), 100))
        );

        // Without an answer, the check before stays.
        kept.keep(&deps, &Whole::default(), &Findings::default(), 300)
            .unwrap();
        assert_eq!(
            kept.read(&deps, &Whole::default(), 400),
            Some((found.clone(), 100))
        );

        // A version nobody asked about, or a check too old: to check
        // again, and what was known stays known.
        let more = [dep("time", "0.1.0"), dep("serde", "1.0.201")];
        for (deps, now) in [(&more[..], 400), (&deps[..], 100 + GOOD_FOR)] {
            let (f, _) = kept.read(deps, &Whole::default(), now).unwrap();
            assert!(!f.vulnerabilities_checked && f.ask_again);
            assert_eq!(f.advisories_of(&deps[0]).len(), 1);
        }

        // What they bring now was not asked about either.
        let whole = Whole {
            parts: vec![vyron_deps::Part {
                ecosystem: Ecosystem::Cargo,
                name: "leaf".into(),
                version: Some("3.0.0".into()),
                wanted: None,
                dev: false,
                file: PathBuf::new(),
                licence: None,
                digest: None,
                origin: None,
                brings: Vec::new(),
            }],
            short: Vec::new(),
        };
        assert!(kept.read(&deps, &whole, 200).unwrap().0.ask_again);
        kept.keep(&deps, &whole, &found, 100).unwrap();
        assert_eq!(kept.read(&deps, &whole, 200), Some((found.clone(), 100)));

        // The lock file is gone: no version is known, so none is safe.
        let unlocked = [Dependency {
            resolved: None,
            ..dep("time", "0.1.0")
        }];
        let (f, _) = kept.read(&unlocked, &Whole::default(), 200).unwrap();
        assert!(!f.vulnerabilities_checked && f.ask_again);

        // Another project has its own.
        assert_eq!(
            LastCheck::of(&dir, Path::new("/work/blog")).read(&deps, &Whole::default(), 200),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
