//! The changes people propose on the server of a project (pull requests,
//! merge requests): reading them, talking about their lines, saying yes or
//! no, making one, and putting it in.
//!
//! [`Reviews`] is the way common to the services: GitHub, GitLab, and Gitea
//! with Forgejo. The rules of this crate hold here, with these ones more:
//!
//! - whatever changes something on the server is asked for by the person, is
//!   sent once, and never tried again by itself;
//! - a yes, a comment and a merge name the commit the person read: when
//!   someone sent others since, the server refuses, or VYRON does;
//! - the texts are those of people: they are shown, and nothing is decided on
//!   them.

mod github;
mod gitlab;
mod patch;

pub use patch::{FilePatch, Hunk, PatchLine, Side, What, read_patches};

use crate::http::Api;
use crate::{Address, Fault, Kind, Token};
use std::sync::Arc;

/// The most proposals listed at once: those that moved last.
pub const MOST: usize = 50;

/// The most files of a proposal that are read.
pub const MOST_FILES: usize = 300;

/// Where a proposal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Standing {
    /// It waits for an answer.
    Open,
    /// Its author has not finished it.
    Draft,
    /// It is in.
    Merged,
    /// It was closed without going in.
    Closed,
}

/// Whether it could go in now, as far as the server says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ready {
    /// Nothing holds it.
    Yes,
    /// It is in conflict with where it goes.
    Conflict,
    /// Something is missing: a yes, a check, a thread still open.
    Held,
    /// The server does not say, or not yet.
    Unsaid,
}

/// A proposal, without what is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The number people know it by: #12.
    pub number: u64,
    /// Its title.
    pub title: String,
    /// What its author says of it, in Markdown.
    pub body: String,
    /// The name of the account that made it.
    pub author: String,
    /// The branch it comes from; `nora:prices` when it is that of a copy of
    /// the project.
    pub from: String,
    /// The branch it goes to.
    pub into: String,
    /// Its last commit.
    pub sha: String,
    /// Where it stands.
    pub standing: Standing,
    /// Whether it could go in; only [`Reviews::look`] knows.
    pub ready: Ready,
    /// Its page, when it is on this server.
    pub page: Option<String>,
    /// When it moved last, in seconds since 1970.
    pub at: i64,
}

/// A line of a proposal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Line {
    /// Its file, as it is named after.
    pub path: String,
    /// As it was named before.
    pub before: String,
    /// Its number before, from 1; none for a line that was added.
    pub old: Option<u32>,
    /// Its number after; none for one that was taken away.
    pub new: Option<u32>,
}

/// What someone said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// The talk it belongs to, to answer there. None when nothing can be
    /// answered: it stands alone.
    pub thread: Option<String>,
    /// Who.
    pub author: String,
    /// What, in Markdown.
    pub text: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// The line it is about, when it is about one.
    pub line: Option<Line>,
    /// The line changed since: its numbers are those of before.
    pub outdated: bool,
    /// Whether its talk is over; none when the server does not say it.
    pub settled: Option<bool>,
}

/// What a person thinks of a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// Yes.
    Approve,
    /// Something has to change first.
    Change,
    /// Neither: only words.
    Comment,
}

/// The last word of someone on a proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// Who.
    pub who: String,
    /// What: never [`Verdict::Comment`].
    pub verdict: Verdict,
}

/// A proposal with all that is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Whole {
    /// It.
    pub request: Request,
    /// The files it changes, [`MOST_FILES`] at most.
    pub files: Vec<FilePatch>,
    /// Whether files are missing: there are more, or the server cut them.
    pub cut: bool,
    /// What was said, in the order of time; the answers of a talk after its
    /// first words.
    pub comments: Vec<Comment>,
    /// Who said yes or no.
    pub verdicts: Vec<Said>,
}

/// A proposal to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct New<'a> {
    /// Its title.
    pub title: &'a str,
    /// What it says, in Markdown.
    pub body: &'a str,
    /// The branch it comes from, that the server has.
    pub from: &'a str,
    /// The branch it goes to.
    pub into: &'a str,
    /// Whether it is not finished.
    pub draft: bool,
}

/// How a proposal goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Way {
    /// With its commits, and one that joins them.
    Merge,
    /// In one commit.
    Squash,
}

/// The proposals of a project. The calls wait for the answer: they are made in
/// a background task.
pub trait Reviews: Send + Sync {
    /// Those that wait, the last moved first, [`MOST`] at most.
    fn open(&self) -> Result<Vec<Request>, Fault>;

    /// One of them, with its files and what was said.
    fn look(&self, number: u64) -> Result<Whole, Fault>;

    /// The branch proposals go to, when nobody says another one.
    fn base(&self) -> Result<String, Fault>;

    /// What a person can say here.
    fn verdicts(&self) -> &'static [Verdict];

    /// Where Git finds the last commit of a proposal, on the server:
    /// `refs/pull/12/head`.
    fn reference(&self, number: u64) -> String;

    /// Says something of a line of `request`, or of all of it.
    fn comment(&self, request: &Request, line: Option<&Line>, text: &str) -> Result<(), Fault>;

    /// Answers in a talk.
    fn answer(&self, request: &Request, to: &Comment, text: &str) -> Result<(), Fault>;

    /// Says what the person thinks of `request`, at the commit they read.
    fn judge(&self, request: &Request, verdict: Verdict, text: &str) -> Result<(), Fault>;

    /// Makes a proposal. [`Fault::NotNow`] when the server refuses this one:
    /// there is one already for this branch, or nothing to propose.
    fn make(&self, new: New) -> Result<Request, Fault>;

    /// Puts `request` in, at the commit the person read. [`Fault::NotNow`]
    /// when the server refuses: a conflict, a rule of the project, or another
    /// commit since.
    fn merge(&self, request: &Request, way: Way) -> Result<(), Fault>;
}

/// Whether the proposals of a service of this kind can be read.
pub fn read(kind: Kind) -> bool {
    match kind {
        Kind::GitHub | Kind::GitLab | Kind::Gitea => true,
        Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => false,
    }
}

/// The project `path` (`nora/shop`) of a server, as the account of this token
/// sees it, or as anyone does. Nothing is asked yet. None when the proposals
/// of this kind are not [`read`], or when this is not the path of a project.
pub fn reviews(
    kind: Kind,
    address: &Address,
    path: &str,
    token: Option<&Token>,
) -> Result<Option<Arc<dyn Reviews>>, Fault> {
    if !read(kind) || !crate::is_a_project(kind, path) {
        return Ok(None);
    }
    let api = match token {
        Some(token) => Api::new(kind.api(address), address, Some((kind, token)))?,
        None => Api::open(kind, address)?,
    };
    Ok(match kind {
        Kind::GitLab => Some(Arc::new(gitlab::GitLab::new(api, address, path))),
        Kind::GitHub | Kind::Gitea => Some(Arc::new(github::GitHub::new(kind, api, address, path))),
        Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => None,
    })
}

/// The comments of each talk together, the talks in the order of their first
/// words.
fn in_order(mut comments: Vec<Comment>) -> Vec<Comment> {
    comments.sort_by_key(|c| c.at);
    let mut talks: Vec<(Option<String>, Vec<Comment>)> = Vec::new();
    for comment in comments {
        let thread = comment.thread.clone();
        let there = talks
            .iter_mut()
            .find(|(of, _)| of.is_some() && *of == thread);
        match there {
            Some((_, talk)) => talk.push(comment),
            None => talks.push((thread, vec![comment])),
        }
    }
    talks.into_iter().flat_map(|(_, talk)| talk).collect()
}
