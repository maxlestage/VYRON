//! The habits of a project: the files that nearly always change together.
//! A change that touches one and not the other may have forgotten it: the
//! text of a second language, the test beside, the number written twice.
//!
//! Only the history of Git is read, and nothing is guessed: a file is
//! named when the last commits say it often enough. "Often enough" is the
//! low end of what these commits allow to believe (Wilson), so that a file
//! seen twice proves nothing. Tried on the history of VYRON, each file of
//! each commit hidden in turn: see `docs/architecture/code-graph.md`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use vyron_git::Repo;
use vyron_git::authorship::Contribution;

/// The last commits looked at: older ones tell of habits since lost.
pub const LAST: usize = 100;
/// A commit of more files than this changes everything at once: it tells
/// of no habit, and none is asked of a change that large.
pub const MOST: usize = 30;
/// The share of the commits, at the least that can be believed of it.
const SURE: f64 = 0.8;
/// How far the least that can be believed goes: nine times out of ten.
const DOUBT: f64 = 1.28;

/// A file that usually changes with one of the change, and does not here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usual {
    /// The file that is not in the change.
    pub file: PathBuf,
    /// The one of the change it usually goes with.
    pub with: PathBuf,
    /// In how many commits both changed.
    pub times: usize,
    /// Of how many that changed `with`.
    pub of: usize,
    /// It is changed on the disk, but left out of this commit.
    pub waiting: bool,
}

/// The least that can be believed of a share seen `k` times out of `n`.
fn least(k: usize, n: usize) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let (n, z2) = (n as f64, DOUBT * DOUBT);
    let p = k as f64 / n;
    let middle = p + z2 / (2.0 * n);
    let around = DOUBT * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    (middle - around) / (1.0 + z2 / n)
}

/// The files that usually change with those of `changed` and that it does
/// not hold, the surest first. `commits` are the newest first. `here` says
/// whether a file is of the project and still there.
pub fn missing<'a>(
    commits: impl Iterator<Item = &'a Contribution>,
    changed: &HashSet<PathBuf>,
    here: &dyn Fn(&Path) -> bool,
) -> Vec<Usual> {
    if changed.is_empty() || changed.len() > MOST {
        return Vec::new();
    }
    let mut seen: HashMap<&Path, (usize, HashMap<&Path, usize>)> = HashMap::new();
    for c in commits
        .filter(|c| !c.files.is_empty() && c.files.len() <= MOST)
        .take(LAST)
    {
        for (with, ..) in c.files.iter().filter(|(p, ..)| changed.contains(p)) {
            let (of, beside) = seen.entry(with).or_default();
            *of += 1;
            for (other, ..) in c.files.iter().filter(|(p, ..)| !changed.contains(p)) {
                *beside.entry(other).or_default() += 1;
            }
        }
    }
    // Each file once, with the one that says it best.
    let mut best: HashMap<&Path, (f64, Usual)> = HashMap::new();
    for (with, (of, beside)) in &seen {
        for (file, times) in beside {
            let sure = least(*times, *of);
            if sure < SURE {
                continue;
            }
            let better = best.get(file).is_none_or(|(known, u)| {
                sure > *known || (sure == *known && *with < u.with.as_path())
            });
            if better {
                let usual = Usual {
                    file: file.to_path_buf(),
                    with: with.to_path_buf(),
                    times: *times,
                    of: *of,
                    waiting: false,
                };
                best.insert(file, (sure, usual));
            }
        }
    }
    let mut out: Vec<(f64, Usual)> = best
        .into_values()
        .filter(|(_, usual)| here(&usual.file))
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.file.cmp(&b.1.file)));
    out.into_iter().map(|(_, usual)| usual).collect()
}

/// The files of the project at `root` that usually change with those of
/// `changed`, named from it, and that are as they were committed: one the
/// person is changing is not forgotten. Blocks: Git reads its last commits.
/// Nothing without a history.
pub fn left_out(root: &Path, changed: &[&str]) -> Vec<Usual> {
    if changed.is_empty() || changed.len() > MOST {
        return Vec::new();
    }
    let Some(repo) = Repo::discover(root) else {
        return Vec::new();
    };
    let inside = crate::inside(root, repo.root());
    let names: HashSet<PathBuf> = changed.iter().map(|p| inside.join(p)).collect();
    // More than those that count: the large ones, and those of the rest of
    // the repository, are left aside.
    let commits = repo.contributions(LAST * 3).unwrap_or_default();
    let commits = commits
        .iter()
        .filter(|c| c.files.iter().any(|(p, ..)| p.starts_with(&inside)));
    let here = |p: &Path| p.starts_with(&inside) && repo.root().join(p).is_file();
    let mut found = missing(commits, &names, &here);
    if found.is_empty() {
        return found;
    }
    let touched: HashSet<PathBuf> = repo
        .status()
        .map(|s| s.files.into_iter().map(|f| f.path).collect())
        .unwrap_or_default();
    found.retain(|u| !touched.contains(&u.file));
    for u in &mut found {
        for path in [&mut u.file, &mut u.with] {
            if let Ok(rel) = path.strip_prefix(&inside) {
                *path = rel.to_path_buf();
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(files: &[&str]) -> Contribution {
        Contribution {
            files: files.iter().map(|f| (PathBuf::from(f), 1, 0)).collect(),
            ..Contribution::default()
        }
    }

    fn asked(commits: &[Contribution], changed: &[&str]) -> Vec<Usual> {
        let changed = changed.iter().map(PathBuf::from).collect();
        missing(commits.iter(), &changed, &|_| true)
    }

    #[test]
    fn a_file_that_always_goes_along_is_missed() {
        let mut log = vec![commit(&["fr.toml", "en.toml", "a.rs"]); 9];
        log.extend(vec![commit(&["a.rs"]); 20]);
        let found = asked(&log, &["fr.toml"]);
        let named: Vec<_> = found
            .iter()
            .map(|u| (u.file.to_str().unwrap(), u.times, u.of))
            .collect();
        assert_eq!(named, [("a.rs", 9, 9), ("en.toml", 9, 9)]);
        // The other way round, `a.rs` changes alone most of the time.
        assert_eq!(asked(&log, &["a.rs"]), []);
        // Nothing is missed when all are there.
        assert_eq!(asked(&log, &["fr.toml", "en.toml", "a.rs"]), []);
    }

    #[test]
    fn a_few_times_prove_nothing() {
        let few = vec![commit(&["a", "b"]); 6];
        assert_eq!(asked(&few, &["a"]), []);
        assert_eq!(asked(&vec![commit(&["a", "b"]); 7], &["a"]).len(), 1);
        // Forgotten once in twenty is still a habit, once in three is not.
        let mut log = vec![commit(&["a", "b"]); 19];
        log.push(commit(&["a"]));
        assert_eq!(asked(&log, &["a"])[0].times, 19);
        log.extend(vec![commit(&["a"]); 9]);
        assert_eq!(asked(&log, &["a"]), []);
    }

    #[test]
    fn large_commits_and_old_ones_are_left_out() {
        let names: Vec<String> = (0..MOST + 1).map(|n| format!("f{n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let large = vec![commit(&names); 20];
        assert_eq!(asked(&large, &["f0"]), []);
        assert!(!asked(&vec![commit(&names[..MOST]); 20], &["f0"]).is_empty());
        // A change that large is asked nothing.
        let pair = vec![commit(&["f0", "z"]); 20];
        assert_eq!(asked(&pair, &names), []);
        // What was done before the last commits is forgotten.
        let mut log = vec![commit(&["other"]); LAST - 5];
        log.extend(pair);
        assert_eq!(asked(&log, &["f0"]), []);
    }

    #[test]
    fn the_file_that_says_it_best_is_named_and_one_gone_is_not() {
        let mut log = vec![commit(&["a", "b", "c", "gone"]); 10];
        log.extend(vec![commit(&["b", "c"]); 10]);
        let changed = [PathBuf::from("a"), PathBuf::from("b")].into();
        let here = |p: &Path| p != Path::new("gone");
        let found = missing(log.iter(), &changed, &here);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, Path::new("c"));
        assert_eq!((found[0].with.as_path(), found[0].of), (Path::new("b"), 20));
    }
}
