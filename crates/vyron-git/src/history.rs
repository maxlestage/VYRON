//! The history of the whole repository, every branch, and how to draw it:
//! a lane for each line of commits, joined where branches part and merge.

use crate::{GitError, Repo, run};
use std::collections::HashMap;
use std::path::PathBuf;

/// What points at a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ref {
    /// The commit checked out, on no branch.
    Head,
    /// A branch here; `true` when it is the one checked out.
    Branch(String, bool),
    /// A branch of a remote (`origin/main`).
    Remote(String),
    /// A tag.
    Tag(String),
}

/// A commit of the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphCommit {
    /// Its full hash.
    pub hash: String,
    /// Its short hash.
    pub short: String,
    /// The hashes of its parents: none for the first commit, two or more
    /// for a merge.
    pub parents: Vec<String>,
    /// Who wrote it.
    pub author: String,
    /// Their address.
    pub email: String,
    /// When, in seconds since 1970.
    pub time: i64,
    /// The first line of its message.
    pub subject: String,
    /// The branches and tags at it.
    pub refs: Vec<Ref>,
}

/// The separator of fields and of records git is asked to write.
const FIELD: char = '\u{1f}';
const RECORD: char = '\u{1e}';

/// The format of `git log` read by [`parse_history`].
pub const FORMAT: &str = "--format=%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1e";

/// Reads the decorations of `%D`: `HEAD -> main, origin/main, tag: v1`.
pub fn parse_refs(text: &str) -> Vec<Ref> {
    let mut refs = Vec::new();
    for part in text.split(", ").map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(branch) = part.strip_prefix("HEAD -> ") {
            refs.push(Ref::Branch(branch.to_owned(), true));
        } else if part == "HEAD" {
            refs.push(Ref::Head);
        } else if let Some(tag) = part.strip_prefix("tag: ") {
            refs.push(Ref::Tag(tag.to_owned()));
        } else if part.ends_with("/HEAD") {
            // `origin/HEAD` says which branch of the remote is its own.
        } else if part.contains('/') && !part.starts_with("refs/") {
            refs.push(Ref::Remote(part.to_owned()));
        } else {
            refs.push(Ref::Branch(part.to_owned(), false));
        }
    }
    refs
}

/// Reads what `git log` wrote in [`FORMAT`].
pub fn parse_history(text: &str) -> Vec<GraphCommit> {
    text.split(RECORD)
        .filter_map(|record| {
            let record = record.trim_start_matches('\n');
            let mut f = record.split(FIELD);
            let hash = f.next()?.to_owned();
            if hash.len() < 7 {
                return None;
            }
            Some(GraphCommit {
                hash,
                short: f.next()?.to_owned(),
                parents: f.next()?.split_whitespace().map(str::to_owned).collect(),
                author: f.next()?.to_owned(),
                email: f.next()?.to_owned(),
                time: f.next()?.parse().unwrap_or(0),
                refs: parse_refs(f.next()?),
                subject: f.next().unwrap_or("").to_owned(),
            })
        })
        .collect()
}

/// A row of the drawing: the commit sits in a lane; lines come from above
/// into it, leave it downwards, or pass by in other lanes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Row {
    /// The lane of the commit.
    pub lane: usize,
    /// The lanes that come down into the commit (its children).
    pub into: Vec<usize>,
    /// The lanes the lines to its parents go down to.
    pub out: Vec<usize>,
    /// The lanes that go by, straight, in this row.
    pub by: Vec<usize>,
}

/// Lays the commits out in lanes, newest first as git gives them. A lane
/// waits for the commit it leads to; a commit takes the lane waiting for
/// it, its first parent goes on in it, and the others take a lane of
/// their own.
pub fn lay_out(commits: &[GraphCommit]) -> Vec<Row> {
    let mut lanes: Vec<Option<&str>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());
    for c in commits {
        let waiting: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| **l == Some(c.hash.as_str()))
            .map(|(i, _)| i)
            .collect();
        let lane = match waiting.first() {
            Some(&i) => i,
            None => match lanes.iter().position(Option::is_none) {
                Some(i) => i,
                None => {
                    lanes.push(None);
                    lanes.len() - 1
                }
            },
        };
        let by: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter(|(i, l)| l.is_some() && !waiting.contains(i) && *i != lane)
            .map(|(i, _)| i)
            .collect();
        for &i in &waiting {
            lanes[i] = None;
        }
        let mut out = Vec::new();
        for parent in &c.parents {
            if let Some(i) = lanes.iter().position(|l| *l == Some(parent.as_str())) {
                // Already awaited in another lane: the line joins it.
                out.push(i);
                continue;
            }
            // The commit's own lane goes on with its first parent, or with
            // the next one when the first joined another lane.
            let target = if lanes[lane].is_none() {
                lane
            } else {
                match lanes
                    .iter()
                    .enumerate()
                    .position(|(i, l)| l.is_none() && i != lane)
                {
                    Some(i) => i,
                    None => {
                        lanes.push(None);
                        lanes.len() - 1
                    }
                }
            };
            lanes[target] = Some(parent.as_str());
            out.push(target);
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(Row {
            lane,
            into: waiting,
            out,
            by,
        });
    }
    rows
}

impl Repo {
    /// The last `limit` commits of every branch (all of them with `all`,
    /// else those of HEAD), newest first, children before their parents.
    pub fn history(&self, limit: usize, all: bool) -> Result<Vec<GraphCommit>, GitError> {
        let mut c = self.command();
        c.args(["log", "--date-order", &format!("-n{limit}"), FORMAT]);
        if all {
            c.args(["--branches", "--remotes", "--tags", "HEAD"]);
        }
        let out = run(c)?;
        Ok(parse_history(&String::from_utf8_lossy(&out.stdout)))
    }

    /// The whole message of a commit.
    pub fn commit_message(&self, hash: &str) -> Option<String> {
        let mut c = self.command();
        c.args(["show", "-s", "--format=%B", hash]);
        let out = run(c).ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
    }

    /// The files a commit changed, with their letter (M, A, D, R…), from
    /// its first parent; for the first commit, all its files.
    pub fn commit_files(&self, commit: &GraphCommit) -> Vec<(char, PathBuf)> {
        let read = |renames: &str| {
            let mut c = self.command();
            match commit.parents.first() {
                Some(parent) => c.args(["diff", "--name-status", "-z", renames, parent]),
                None => c.args([
                    "diff-tree",
                    "--root",
                    "-r",
                    "--no-commit-id",
                    "--name-status",
                    "-z",
                ]),
            };
            c.arg(&commit.hash);
            run(c)
        };
        // To know a file by what it holds, Git reads it: in a copy where some
        // are only online, a new name is then told as another file.
        let Ok(out) = read("-M").or_else(|_| read("--no-renames")) else {
            return Vec::new();
        };
        crate::name_status(&String::from_utf8_lossy(&out.stdout))
    }

    /// Makes a branch at a commit, and checks it out.
    pub fn branch_at(&self, name: &str, hash: &str) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["switch", "-c", name, hash]);
        run(c).map(|_| ())
    }

    /// Makes a commit that undoes another one.
    pub fn revert(&self, hash: &str) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["revert", "--no-edit", hash]);
        run(c).map(|_| ())
    }

    /// Brings the changes of a commit of another branch here, as a new
    /// commit.
    pub fn cherry_pick(&self, hash: &str) -> Result<(), GitError> {
        let mut c = self.command();
        c.args(["cherry-pick", hash]);
        run(c).map(|_| ())
    }
}

/// How many commits each author wrote, the most first: for the filter.
pub fn authors(commits: &[GraphCommit]) -> Vec<(String, usize)> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for c in commits {
        *count.entry(c.author.as_str()).or_default() += 1;
    }
    let mut list: Vec<(String, usize)> =
        count.into_iter().map(|(a, n)| (a.to_owned(), n)).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(hash: &str, parents: &[&str]) -> GraphCommit {
        GraphCommit {
            hash: hash.into(),
            short: hash.into(),
            parents: parents.iter().map(|p| (*p).to_owned()).collect(),
            author: "Nora Petit".into(),
            email: "nora@example.com".into(),
            time: 0,
            subject: String::new(),
            refs: Vec::new(),
        }
    }

    #[test]
    fn reads_the_history_and_its_names() {
        let text = "aaaaaaa1\u{1f}aaaaaaa\u{1f}bbbbbbb1 ccccccc1\u{1f}Nora Petit\u{1f}nora@example.com\u{1f}1764950400\u{1f}HEAD -> main, origin/main, origin/HEAD, tag: v1.2\u{1f}Merge branch 'login'\u{1e}\n\
bbbbbbb1\u{1f}bbbbbbb\u{1f}\u{1f}Ada\u{1f}ada@example.com\u{1f}1764864000\u{1f}\u{1f}First | commit\u{1e}\n";
        let list = parse_history(text);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].parents.len(), 2);
        assert_eq!(
            list[0].refs,
            [
                Ref::Branch("main".into(), true),
                Ref::Remote("origin/main".into()),
                Ref::Tag("v1.2".into()),
            ]
        );
        assert!(list[1].parents.is_empty());
        assert_eq!(list[1].subject, "First | commit");
        assert_eq!(
            parse_refs("HEAD, feature"),
            [Ref::Head, Ref::Branch("feature".into(), false)]
        );
        let mut many = list.clone();
        many.push(list[1].clone());
        assert_eq!(authors(&many)[0], ("Ada".into(), 2));
    }

    #[test]
    fn lanes_part_and_merge() {
        // m merges f into e; f and e both come from b; a is the first.
        //   m
        //   |\
        //   e f
        //   |/
        //   b
        //   a
        let list = [
            commit("m", &["e", "f"]),
            commit("e", &["b"]),
            commit("f", &["b"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ];
        let rows = lay_out(&list);
        assert_eq!(
            rows[0],
            Row {
                lane: 0,
                into: vec![],
                out: vec![0, 1],
                by: vec![]
            }
        );
        assert_eq!(
            rows[1],
            Row {
                lane: 0,
                into: vec![0],
                out: vec![0],
                by: vec![1]
            }
        );
        // b is awaited already: the line of f joins it, and its lane ends.
        assert_eq!(
            rows[2],
            Row {
                lane: 1,
                into: vec![1],
                out: vec![0],
                by: vec![0]
            }
        );
        assert_eq!(
            rows[3],
            Row {
                lane: 0,
                into: vec![0],
                out: vec![0],
                by: vec![]
            }
        );
        assert_eq!(
            rows[4],
            Row {
                lane: 0,
                into: vec![0],
                out: vec![],
                by: vec![]
            }
        );
    }

    #[test]
    fn a_branch_with_no_child_shown_takes_a_free_lane() {
        // Two tips: x on a side branch, then y on main, both from z.
        let list = [commit("x", &["z"]), commit("y", &["z"]), commit("z", &[])];
        let rows = lay_out(&list);
        assert_eq!(rows[0].lane, 0);
        assert_eq!(
            rows[1],
            Row {
                lane: 1,
                into: vec![],
                out: vec![0],
                by: vec![0]
            }
        );
        assert_eq!(
            rows[2],
            Row {
                lane: 0,
                into: vec![0],
                out: vec![],
                by: vec![]
            }
        );
        // A merge whose second parent is already awaited joins its lane.
        let list = [
            commit("m", &["a", "b"]),
            commit("n", &["b"]),
            commit("a", &["b"]),
            commit("b", &[]),
        ];
        let rows = lay_out(&list);
        assert_eq!(rows[0].out, [0, 1]);
        assert_eq!(
            rows[1],
            Row {
                lane: 2,
                into: vec![],
                out: vec![1],
                by: vec![0, 1]
            }
        );
        assert_eq!(rows[3].into, [1], "a waits for b too: one lane is enough");
    }
}
