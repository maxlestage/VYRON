//! What became of the notes and the decisions of a project: who wrote them,
//! what they said before, who settled them, and those that were taken out.
//! It is read in the commits: whoever has the project has the same past.

use crate::memory::{self, Entry, Kind, Memory, Reply};
use std::path::Path;
use vyron_git::{GitError, Repo, Version};

/// How many commits are read, the last ones.
const MOST: usize = 500;

/// What happened to an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// It was written.
    Written,
    /// It does not say the same any more; what it said.
    Changed(Box<Entry>),
    /// Someone answered.
    Answered(Reply),
    /// It is settled, or done.
    Settled,
    /// It is not settled any more.
    Reopened,
    /// It was taken out.
    TakenOut,
}

/// Something that happened, with the commit that says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// What.
    pub what: What,
    /// The entry, as it is after; as it was, when it is taken out.
    pub entry: Entry,
    /// Who: the one who wrote it there, else the one of the commit.
    pub who: String,
    /// When, in seconds since 1970: the time of the commit.
    pub time: i64,
    /// The commit.
    pub commit: String,
    /// The first line of its message.
    pub subject: String,
}

/// The past of the memory of a project, the newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Past {
    /// What happened.
    pub steps: Vec<Step>,
    /// There is more before: only the last commits are read, or the project
    /// has only some of them.
    pub more: bool,
}

/// Reads it in the commits. What is not in a commit yet is not there.
pub fn read(repo: &Repo, root: &Path) -> Result<Past, GitError> {
    // Git calls it a fault to have no commit yet.
    if vyron_git::head(repo.root()).is_none() {
        return Ok(Past::default());
    }
    let versions = repo.versions(&memory::path(root), MOST)?;
    let more = versions.len() >= MOST || repo.is_shallow();
    Ok(Past {
        steps: steps(&versions),
        more,
    })
}

/// What the file held; none when it cannot be read, as one left in conflict.
fn entries(content: Option<&Vec<u8>>) -> Option<Vec<Entry>> {
    let Some(content) = content else {
        return Some(Vec::new());
    };
    let memory = Memory::parse(std::str::from_utf8(content).ok()?).ok()?;
    Some(memory.entries)
}

fn steps(versions: &[Version]) -> Vec<Step> {
    let mut all = Vec::new();
    // The sides of a merge follow each other: only what neither had is its
    // own.
    let mut at = 0;
    for same in versions.chunk_by(|a, b| a.commit == b.commit) {
        at += same.len();
        // Mended after a commit that left it in conflict: it is compared with
        // the last one that could be read.
        let older = || {
            versions[at..]
                .iter()
                .find_map(|v| entries(v.after.as_ref()))
        };
        let sides = same.iter();
        let sides = sides.map(|v| entries(v.before.as_ref()).or_else(older));
        let sides: Option<Vec<Vec<Entry>>> = sides.collect();
        // Nothing is said of what cannot be read: it is not taken out.
        let (Some(sides), Some(now)) = (sides, entries(same[0].after.as_ref())) else {
            continue;
        };
        let by = |what: What, entry: &Entry| {
            let who = match &what {
                What::Written => entry.author.as_str(),
                What::Answered(reply) => reply.author.as_str(),
                What::Settled => entry.settled.as_ref().map_or("", |s| s.by.as_str()),
                What::Changed(_) | What::Reopened | What::TakenOut => "",
            };
            let v = &same[0];
            Step {
                who: Some(who)
                    .filter(|who| !who.is_empty())
                    .unwrap_or(&v.author)
                    .to_owned(),
                what,
                entry: entry.clone(),
                time: v.time,
                commit: v.commit.clone(),
                subject: v.subject.clone(),
            }
        };
        let mut here = Vec::new();
        for entry in &now {
            let was: Vec<&Entry> = sides
                .iter()
                .flatten()
                .filter(|e| e.id == entry.id)
                .collect();
            if was.contains(&entry) {
                continue;
            }
            let Some(before) = was.first() else {
                here.push(by(What::Written, entry));
                here.extend(answers(entry, &[]).map(|r| by(What::Answered(r), entry)));
                if entry.settled.is_some() {
                    here.push(by(What::Settled, entry));
                }
                continue;
            };
            if was.iter().all(|was| !says_the_same(was, entry)) {
                here.push(by(What::Changed(Box::new((*before).clone())), entry));
            }
            here.extend(answers(entry, &was).map(|r| by(What::Answered(r), entry)));
            let settled = |e: &&Entry| e.settled.is_some();
            match entry.settled.is_some() {
                true if !was.iter().any(settled) => here.push(by(What::Settled, entry)),
                false if was.iter().all(settled) => here.push(by(What::Reopened, entry)),
                _ => {}
            }
        }
        // One side that never had it took nothing out.
        for gone in &sides[0] {
            let there = |list: &Vec<Entry>| list.iter().any(|e| e.id == gone.id);
            if !there(&now) && sides.iter().all(there) {
                here.push(by(What::TakenOut, gone));
            }
        }
        // The last of a commit first, as the commits are.
        all.extend(here.into_iter().rev());
    }
    all
}

/// Whether a person reads the same: a line that moved changes nothing.
fn says_the_same(a: &Entry, b: &Entry) -> bool {
    let file = |e: &Entry| e.pin.as_ref().map(|pin| pin.file.clone());
    (a.kind, &a.title, &a.body, &a.task, file(a)) == (b.kind, &b.title, &b.body, &b.task, file(b))
}

/// The answers that none of `was` had.
fn answers<'a>(entry: &'a Entry, was: &'a [&'a Entry]) -> impl Iterator<Item = Reply> + 'a {
    let known = |reply: &Reply| {
        was.iter()
            .any(|was| was.replies.iter().any(|r| r.id == reply.id))
    };
    entry.replies.iter().filter(move |r| !known(r)).cloned()
}

impl Past {
    /// Those of a kind, or of one entry, whose words are there.
    pub fn those(&self, kind: Option<Kind>, entry: Option<u64>) -> impl Iterator<Item = &Step> {
        self.steps.iter().filter(move |step| {
            entry.is_none_or(|id| step.entry.id == id)
                && kind.is_none_or(|kind| step.entry.kind == kind)
        })
    }
}
