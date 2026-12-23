//! Who wrote what: the lines each commit added and removed in each file,
//! with its author — the ground of the Knowledge Map.

use crate::{GitError, Repo, run};
use std::path::PathBuf;

/// A commit, its author and the lines it changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Contribution {
    /// The author's name (after `.mailmap`).
    pub name: String,
    /// The author's e-mail (after `.mailmap`).
    pub email: String,
    /// When it was written, in seconds.
    pub when: i64,
    /// Each file it changed, relative to the repository, with the lines
    /// added and removed (binary files are left out).
    pub files: Vec<(PathBuf, usize, usize)>,
}

/// The separator of the records.
const RECORD: char = '\x1e';

/// Reads `git log --numstat` in the format of [`Repo::contributions`].
pub fn parse(text: &str) -> Vec<Contribution> {
    text.split(RECORD)
        .filter_map(|record| {
            let mut lines = record.lines();
            let head = lines.next()?;
            let mut f = head.split('\x1f');
            let name = f.next()?.to_owned();
            let email = f.next()?.to_owned();
            let when = f.next()?.trim().parse().ok()?;
            let files = lines
                .filter_map(|l| {
                    let mut p = l.splitn(3, '\t');
                    let added = p.next()?.parse().ok()?;
                    let removed = p.next()?.parse().ok()?;
                    let path = p.next()?;
                    (!path.is_empty()).then(|| (PathBuf::from(path), added, removed))
                })
                .collect();
            Some(Contribution {
                name,
                email,
                when,
                files,
            })
        })
        .collect()
}

/// The name and the e-mail of `Nora Petit <nora@example.com>`.
pub(crate) fn person(text: &str) -> Option<(String, String)> {
    let (name, rest) = text.trim().split_once('<')?;
    let email = rest.strip_suffix('>')?;
    Some((name.trim().to_owned(), email.trim().to_owned()))
}

impl Repo {
    /// The commits of the branch checked out, the newest first, at most
    /// `limit`, merges left out: who changed how many lines of what.
    pub fn contributions(&self, limit: usize) -> Result<Vec<Contribution>, GitError> {
        self.contributions_of(&[&format!("-n{limit}")])
    }

    /// The same for the commits `which` asks for.
    pub(crate) fn contributions_of(&self, which: &[&str]) -> Result<Vec<Contribution>, GitError> {
        let mut c = self.command();
        c.args([
            "-c",
            "core.quotepath=off",
            "log",
            "--no-merges",
            "--no-renames",
            "--no-color",
            "--numstat",
            "--format=%x1e%aN%x1f%aE%x1f%at",
        ])
        .args(which);
        let out = run(c)?;
        Ok(parse(&String::from_utf8_lossy(&out.stdout)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_who_changed_what() {
        let text = "\x1eAda Lovelace\x1fada@example.com\x1f1700000000\n\n\
                    12\t3\tsrc/main.rs\n-\t-\tlogo.png\n1\t0\tsrc/a b.rs\n\
                    \x1eBob\x1fbob@example.com\x1f1600000000\n\n4\t4\tREADME.md\n\
                    \x1eEmpty\x1fe@example.com\x1f1500000000\n";
        let list = parse(text);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].name, "Ada Lovelace");
        assert_eq!(list[0].when, 1_700_000_000);
        assert_eq!(
            list[0].files,
            [
                (PathBuf::from("src/main.rs"), 12, 3),
                (PathBuf::from("src/a b.rs"), 1, 0)
            ]
        );
        assert_eq!(list[1].files[0].1, 4);
        assert!(list[2].files.is_empty());
    }
}
