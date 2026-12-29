//! What a file was at each commit that changed it, read in two questions
//! however long its past is.

use crate::{GitError, Repo, is_id, nothing_downloaded, run, run_with_input, slash};
use std::collections::HashMap;
use std::path::Path;

/// A commit that changed a file, from one of its parents: a merge that made
/// something of its two sides is there twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// The commit.
    pub commit: String,
    /// Who wrote it.
    pub author: String,
    /// When, in seconds since 1970.
    pub time: i64,
    /// The first line of its message.
    pub subject: String,
    /// The file before; none when it was not there.
    pub before: Option<Vec<u8>>,
    /// The file after; none when it is gone.
    pub after: Option<Vec<u8>>,
}

const FIELD: char = '\u{1f}';
const RECORD: char = '\u{1e}';

/// A version, with the names of its contents in place of them.
#[derive(Debug, PartialEq, Eq)]
struct Named<'a> {
    commit: &'a str,
    author: &'a str,
    time: i64,
    subject: &'a str,
    before: Option<&'a str>,
    after: Option<&'a str>,
}

/// Reads one record of the log: its line, then `:100644 100644 old new M`.
fn named(record: &str) -> Option<Named<'_>> {
    let (head, change) = record.split_once('\n')?;
    let mut head = head.split(FIELD);
    let (commit, author) = (head.next()?, head.next()?);
    let (time, subject) = (head.next()?.parse().ok()?, head.next()?);
    let change = change.lines().find_map(|line| line.strip_prefix(':'))?;
    let mut ids = change.split_ascii_whitespace().skip(2);
    // Git writes a name made of zeros where there is nothing.
    let mut id = || Some(ids.next()?).filter(|id| is_id(id));
    let (before, after) = (id()?, id()?);
    let there = |id: &'_ str| id.bytes().any(|b| b != b'0');
    Some(Named {
        commit,
        author,
        time,
        subject,
        before: Some(before).filter(|id| there(id)),
        after: Some(after).filter(|id| there(id)),
    })
}

/// Reads the answer of `git cat-file --batch`: a line, `name blob 12`, then
/// what it holds.
fn contents(mut told: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut all = HashMap::new();
    while let Some(end) = told.iter().position(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(&told[..end]);
        told = &told[end + 1..];
        let mut words = line.split(' ');
        let (Some(name), Some("blob"), Some(Ok(size))) =
            (words.next(), words.next(), words.next().map(str::parse))
        else {
            // One that is not here: a line, and nothing after.
            continue;
        };
        let size: usize = size;
        let Some(content) = told.get(..size) else {
            break;
        };
        all.insert(name.to_owned(), content.to_vec());
        told = told.get(size + 1..).unwrap_or_default();
    }
    all
}

impl Repo {
    /// What a file was at the last `limit` commits that changed it, the
    /// newest first. Nothing is downloaded: an error when the project does
    /// not have what it takes.
    pub fn versions(&self, path: &Path, limit: usize) -> Result<Vec<Version>, GitError> {
        let rel = self.relative(path);
        let rel = rel.ok_or_else(|| GitError::Failed("outside the repository".into()))?;
        let mut c = self.command();
        c.args(["log", "-m", "--raw", "--no-abbrev", "--no-renames"]);
        c.args(["--no-color", "--format=%x1e%H%x1f%an%x1f%at%x1f%s"]);
        c.args([&format!("-n{limit}"), "--", &slash(&rel)]);
        let out = run(nothing_downloaded(c))?;
        let told = String::from_utf8_lossy(&out.stdout);
        let all: Vec<Named> = told.split(RECORD).filter_map(named).collect();
        let mut wanted: Vec<&str> = all
            .iter()
            .flat_map(|v| [v.before, v.after])
            .flatten()
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut c = self.command();
        c.args(["cat-file", "--batch"]);
        let out = run_with_input(nothing_downloaded(c), (wanted.join("\n") + "\n").as_bytes())?;
        let contents = contents(&out.stdout);
        let read = |id: Option<&str>| match id {
            None => Ok(None),
            Some(id) => match contents.get(id) {
                Some(content) => Ok(Some(content.clone())),
                None => Err(GitError::Failed(format!("{id} is not on this computer"))),
            },
        };
        let read = |v: Named| {
            Ok(Version {
                before: read(v.before)?,
                after: read(v.after)?,
                commit: v.commit.to_owned(),
                author: v.author.to_owned(),
                time: v.time,
                subject: v.subject.to_owned(),
            })
        };
        all.into_iter().map(read).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_git_says_is_read() {
        let (a, zero) = ("a".repeat(40), "0".repeat(40));
        let record =
            format!("{a}\u{1f}Nora\u{1f}12\u{1f}One: two\n\n:000000 100644 {zero} {a} A\tx\n");
        let read = named(&record).unwrap();
        assert_eq!(
            (read.author, read.time, read.subject),
            ("Nora", 12, "One: two")
        );
        assert_eq!((read.before, read.after), (None, Some(a.as_str())));
        assert_eq!(named("one\u{1f}Nora\u{1f}12\u{1f}Empty\n"), None);
        let told = b"one blob 4\na\nb\n\ngone missing\ntwo blob 0\n\n";
        let read = contents(told);
        assert_eq!(read["one"], b"a\nb\n");
        assert_eq!(read["two"], b"");
        assert_eq!(read.len(), 2);
    }
}
