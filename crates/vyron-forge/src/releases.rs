//! The page of a release on the server of a project: whether there is one,
//! and making it when the person asks.
//!
//! [`Publisher`] is the way common to the services: GitHub, GitLab, and Gitea
//! with Forgejo. The rules of this crate hold here, with one more: a page is
//! only made for a tag that the server has. Asked for the page of another one,
//! GitHub and Gitea would make the tag themselves, on the last commit of
//! their branch.

mod files;
mod github;
mod gitlab;

use crate::http::{Answer, Api};
use crate::{Address, Fault, Kind, Token};
use std::io::{self, Read};
use std::sync::Arc;

pub use files::name_there;

/// A release to be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release<'a> {
    /// Its tag, that the server has.
    pub tag: &'a str,
    /// Its title.
    pub name: &'a str,
    /// Its notes, in Markdown.
    pub notes: &'a str,
    /// Whether it is an early one (`2.0.0-beta.1`): the server does not show
    /// it as the last version. GitLab makes no difference.
    pub early: bool,
}

/// A file to be joined to the page of a release.
pub struct File<'a> {
    /// Its name there: see [`name_there`].
    pub name: &'a str,
    /// How many bytes it has.
    pub size: u64,
    /// Opens it.
    pub open: &'a dyn Fn() -> io::Result<Box<dyn Read>>,
}

/// Told which file is being sent and how many bytes of it left; `false` to
/// stop.
pub type Said<'a> = &'a dyn Fn(usize, u64) -> bool;

/// Why there is no page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// What happened.
    pub fault: Fault,
    /// The number of the file being sent then.
    pub file: Option<usize>,
    /// Whether something stays on the server, that nobody sees as a release:
    /// a draft, or files among the packages of the project.
    pub left: bool,
}

impl From<Fault> for Failed {
    fn from(fault: Fault) -> Failed {
        Failed {
            fault,
            file: None,
            left: false,
        }
    }
}

/// The page of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// Its address, when it is on this server.
    pub page: Option<String>,
}

/// What the server has for a tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Whether it has the tag.
    pub tag: bool,
    /// The page of its release, when there is one.
    pub release: Option<Shown>,
}

/// A project where releases are shown. The calls wait for the answer: they
/// are made in a background task.
pub trait Publisher: Send + Sync {
    /// What there is for this tag.
    fn look(&self, tag: &str) -> Result<Found, Fault>;

    /// Makes the page of a release: everyone who can see the project sees it,
    /// and some are told. Only when the person asked for it, and never twice
    /// by itself. It looks first: [`Fault::NotFound`] when the server has not
    /// the tag. [`Fault::NotNow`] when this page cannot be made: there is one
    /// already, most often.
    ///
    /// The files go first: the page is seen with all of them, or not at all.
    fn publish(&self, release: Release, files: &[File], said: Said) -> Result<Shown, Failed>;
}

/// Whether the releases of a service of this kind have a page.
pub fn shown(kind: Kind) -> bool {
    match kind {
        Kind::GitHub | Kind::GitLab | Kind::Gitea => true,
        Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => false,
    }
}

/// The project `path` (`nora/shop`) of a server, as the account of this token
/// sees it, or as anyone does. Nothing is asked yet. None when this kind has
/// no page for a release, or when this is not the path of a project.
pub fn publisher(
    kind: Kind,
    address: &Address,
    path: &str,
    token: Option<&Token>,
) -> Result<Option<Arc<dyn Publisher>>, Fault> {
    if !shown(kind) || !crate::is_a_project(kind, path) {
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

/// Whether the page of this tag is still to be made.
fn to_be_made(found: Found) -> Result<(), Fault> {
    match found {
        Found { tag: false, .. } => Err(Fault::NotFound),
        Found { release, .. } if release.is_some() => Err(Fault::NotNow),
        Found { .. } => Ok(()),
    }
}

/// What is asked, when it is there.
fn there(answer: Result<Answer, Fault>) -> Result<Option<Answer>, Fault> {
    match answer {
        Ok(answer) => Ok(Some(answer)),
        Err(Fault::NotFound) => Ok(None),
        Err(fault) => Err(fault),
    }
}
