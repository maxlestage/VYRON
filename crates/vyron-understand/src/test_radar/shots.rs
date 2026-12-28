//! The pictures of the tests that drive a page or a window: what was on the
//! screen when one failed. Their tool makes them again at each run, so VYRON
//! keeps its own, beside the history: they are only ever shown to the person.

use super::{Outcome, Run};
use std::path::{Path, PathBuf};
use vyron_core::safe_file::{self, How};
use vyron_filesystem::projects::Project;

/// The most pictures kept of a test, and of a run.
const MOST: (usize, usize) = (3, 40);
/// The largest picture kept, in bytes.
const LARGEST: u64 = 16 * 1024 * 1024;
/// The most pictures kept of a project, and what they weigh at most.
const KEPT: (usize, u64) = (200, 200 * 1024 * 1024);

/// The kind of a picture, by the name of its file.
fn kind(file: &Path) -> Option<&'static str> {
    let end = file.extension()?.to_str()?.to_lowercase();
    let kinds = ["png", "jpg", "jpeg", "webp"];
    kinds.into_iter().find(|kind| *kind == end)
}

/// The pictures that the report `from` names in this text, as `[[ATTACHMENT|
/// path]]`: only those of the project in `root`, wherever a name leads.
pub(super) fn named(said: &str, from: &Path, root: &Path) -> Vec<PathBuf> {
    let Some(root) = root.canonicalize().ok() else {
        return Vec::new();
    };
    let names = said.split("[[ATTACHMENT|").skip(1);
    let names = names.filter_map(|rest| rest.split_once("]]"));
    let files = names.filter_map(|(name, _)| {
        let file = from.parent()?.join(name.trim()).canonicalize().ok()?;
        (kind(&file).is_some() && file.starts_with(&root)).then_some(file)
    });
    files.take(MOST.0).collect()
}

/// The pictures of a project, in a folder of VYRON.
#[derive(Debug, Clone)]
pub struct Shots(PathBuf);

impl Shots {
    /// Those of a project.
    pub fn of(dir: &Path, project: &Project) -> Shots {
        Shots(project.file(dir, ""))
    }

    /// The file of one, by the name a run has for it.
    pub fn file(&self, name: &str) -> Option<PathBuf> {
        let plain = |c: char| c.is_ascii_alphanumeric() || "-.".contains(c);
        let file = self.0.join(name);
        (name.chars().all(plain) && kind(&file).is_some()).then_some(file)
    }

    /// Keeps those of the tests that failed: the run then has their names
    /// here in place of where they were.
    pub fn keep(&self, run: &mut Run) -> std::io::Result<()> {
        let mut left = MOST.1;
        let mut said = Ok(());
        for result in &mut run.results {
            let shots = std::mem::take(&mut result.shots);
            if result.outcome != Outcome::Failed {
                continue;
            }
            for shot in shots {
                let from = Path::new(&shot);
                let small = from.metadata().is_ok_and(|meta| meta.len() <= LARGEST);
                let (Some(kind), true, true) = (kind(from), small, left > 0) else {
                    continue;
                };
                // The oldest come first by their name.
                let name = format!("{:012}-{:02}.{kind}", run.at.max(0), MOST.1 - left);
                let kept = std::fs::read(from).and_then(|bytes| {
                    safe_file::write(&self.0.join(&name), &bytes, How::default(), |_| false)
                });
                match kept {
                    Ok(()) => {
                        left -= 1;
                        result.shots.push(name);
                    }
                    Err(e) => said = Err(e),
                }
            }
        }
        if left < MOST.1 {
            self.make_room();
        }
        said
    }

    /// Removes the oldest, when there are too many.
    fn make_room(&self) {
        let entries = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut files: Vec<(PathBuf, u64)> = entries
            .filter_map(|e| Some((e.path(), e.metadata().ok()?.len())))
            .filter(|(file, _)| kind(file).is_some())
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        let mut weight = 0;
        for (rank, (file, bytes)) in files.into_iter().enumerate() {
            weight += bytes;
            if rank >= KEPT.0 || weight > KEPT.1 {
                // One that cannot go now goes the next time.
                let _ = std::fs::remove_file(file);
            }
        }
    }

    /// Forgets them all.
    pub fn clear(&self) -> std::io::Result<()> {
        match std::fs::remove_dir_all(&self.0) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::TestResult;
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn result(name: &str, outcome: Outcome, shots: &[&Path]) -> TestResult {
        TestResult {
            suite: "cart.spec.js".into(),
            name: name.into(),
            outcome,
            ms: None,
            message: String::new(),
            shots: shots.iter().map(|p| p.display().to_string()).collect(),
        }
    }

    #[test]
    fn a_report_names_only_the_pictures_of_the_project() {
        let dir = folder("shots-named");
        let root = dir.join("shop");
        for file in [
            "shop/out/a.png",
            "shop/out/b.md",
            "secret.png",
            "there/r.xml",
        ] {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "x").unwrap();
        }
        let said = "it said\n[[ATTACHMENT|../shop/out/a.png]]\n\
                    [[ATTACHMENT|../shop/out/b.md]][[ATTACHMENT|../secret.png]]\n\
                    [[ATTACHMENT|../shop/out/none.png]] [[ATTACHMENT|../shop/../secret.png]]";
        let found = named(said, &dir.join("there/r.xml"), &root);
        assert_eq!(found, [root.join("out/a.png")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn those_of_the_failures_are_kept_and_the_oldest_go() {
        let dir = folder("shots-kept");
        let shots = Shots(dir.join("kept"));
        let shot = dir.join("test-failed-1.png");
        std::fs::write(&shot, "a picture").unwrap();
        let run = |at| {
            let mut run = Run {
                at,
                results: vec![
                    result("adds", Outcome::Passed, &[&shot]),
                    result("empties", Outcome::Failed, &[&shot, Path::new("gone.png")]),
                ],
                ..Run::default()
            };
            shots.keep(&mut run).unwrap();
            run
        };
        let first = run(5);
        assert!(first.results[0].shots.is_empty());
        let name = "000000000005-00.png".to_owned();
        assert_eq!(first.results[1].shots.concat(), name);
        let kept = shots.file(&name).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), b"a picture");
        for odd in ["../a.png", "a/b.png", "a.sh", "", ".."] {
            assert_eq!(shots.file(odd), None, "{odd}");
        }
        for at in 6..KEPT.0 as i64 + 6 {
            run(at);
        }
        assert!(!kept.exists());
        let left = || std::fs::read_dir(&shots.0).unwrap().count();
        assert_eq!(left(), KEPT.0);
        shots.clear().unwrap();
        shots.clear().unwrap();
        assert!(!shots.0.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
