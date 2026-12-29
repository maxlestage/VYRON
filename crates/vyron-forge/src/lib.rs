//! The accounts and the project lists of online projects.
//!
//! A person gives the address of a server and a token they made there.
//! VYRON then says who the token belongs to, what it may do when the server
//! says it, and lists the projects it reaches, most recent first. Six kinds
//! of servers are spoken to: GitHub (and Enterprise), GitLab, Gitea with
//! Forgejo, and Azure DevOps, on the public sites or on a server of one's
//! own; Bitbucket, on its site; and Bitbucket Data Center, that is only on
//! the servers of companies.
//!
//! The token is a password. These rules are held here, whatever the window
//! does:
//!
//! - it goes in the `Authorization` header alone, and only to the server it
//!   was made on: every address is built here, from the one of the server;
//! - a redirect is never followed, it is a [`Fault::Moved`];
//! - an address written in an answer is never visited, nor given back: the
//!   server only says that there is a next page, or the path of a project;
//! - HTTPS only, except for a server on this machine;
//! - it is not in what [`Token`], a forge or a [`Fault`] shows.
//!
//! The large files kept apart (Git LFS) are the exception: their host sends to
//! another server, by an address in its answer. [`lfs`] has rules of its own
//! for that, and the token does not go there either.
//!
//! What a service runs for a project is followed in [`runs`], the page of a
//! release is made in [`releases`], and what people propose is read and
//! answered in [`reviews`]. These three are the only ones here that change
//! something on a server, each when the person asks. The
//! calls wait for the answer: they are made in a background task.

mod address;
mod azure;
mod bitbucket;
mod bitbucket_server;
mod fault;
mod gitea;
mod github;
mod gitlab;
mod http;
mod kind;
pub mod lfs;
mod page;
mod project;
pub mod releases;
pub mod reviews;
pub mod runs;

pub use address::Address;
pub use fault::{Fault, Why};
pub use http::Token;
pub use kind::{Kind, identify, locate};
pub use page::{Purpose, TokenPage, boxes, token_page, tokens_page};
pub use project::{Cursor, Files, Page, Project, Visibility};

/// Whether this is the path of a project there: `nora/shop`.
fn is_a_project(kind: Kind, path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let whole = !parts.iter().any(|part| matches!(*part, "" | "." | ".."));
    // Only GitLab puts a group in another one.
    whole && (parts.len() == 2 || parts.len() > 2 && kind == Kind::GitLab)
}

/// Who a token belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// The name of the account, as in the addresses of its projects. On
    /// Bitbucket, where no address has it, the one the person chose; on
    /// Azure DevOps, the name of the person, or that of the site; on
    /// Bitbucket Data Center, that of the software when none is said.
    pub login: String,
    /// The name of the person, when they gave one.
    pub name: Option<String>,
}

/// Whether a token may do something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum May {
    /// On every project the account reaches.
    Yes,
    /// On public projects alone.
    PublicOnly,
    /// It may not.
    No,
    /// The server does not say: only trying tells.
    Unsaid,
}

/// What a token may do, as far as the server says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rights {
    /// The rights, as the server names them; empty when it says none.
    pub names: Vec<String>,
    /// Whether it may list the projects of the account.
    pub list: May,
    /// Whether it may publish changes on them.
    pub publish: May,
}

impl Rights {
    /// The rights of a token the server says nothing about.
    fn unsaid() -> Rights {
        Rights {
            names: Vec::new(),
            list: May::Unsaid,
            publish: May::Unsaid,
        }
    }
}

/// An account on a server: what VYRON asks it.
pub trait Forge: Send + Sync {
    /// Who the token belongs to. It is also the way to try a token.
    fn who(&self) -> Result<Account, Fault>;

    /// Where the account is, once [`Forge::who`] found that the address it
    /// was given is only a part of it: the page of a project of Azure DevOps
    /// Server, that answers for this project alone, or a page of Bitbucket
    /// Data Center, where nothing answers. None when it is whole.
    fn whole(&self) -> Option<Address> {
        None
    }

    /// What the token may do.
    fn rights(&self) -> Result<Rights, Fault>;

    /// The projects of the account, those pushed to last first: its own,
    /// those of its organizations or groups, and those it was invited to. On
    /// Bitbucket, they come workspace after workspace, and only those of the
    /// account. On Azure DevOps, that says no date, they are all those of the
    /// organization, in the order of the alphabet. On Bitbucket Data Center,
    /// that says none either, they are all those the account may read, the
    /// public ones of the server too, in the order of the server.
    /// With words in `find`, only the projects that have all of them in their
    /// path, their names or their description, in any order.
    ///
    /// `after` is the [`Page::next`] of the page before, asked with the same
    /// words. A project that moves up between two pages may come twice.
    ///
    /// A search reads several pages. `go_on` is looked at between two of
    /// them: once it says no, what was found is given, with where to go on.
    fn projects(
        &self,
        find: &str,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Page, Fault>;
}

/// The account a token opens on a server. Nothing is asked yet.
pub fn connect(kind: Kind, address: &Address, token: &Token) -> Result<Box<dyn Forge>, Fault> {
    let api = http::Api::new(kind.api(address), address, Some((kind, token)))?;
    Ok(match kind {
        Kind::GitHub => Box::new(github::GitHub::new(api, address.clone())),
        Kind::GitLab => Box::new(gitlab::GitLab::new(api, address.clone())),
        Kind::Gitea => Box::new(gitea::Gitea::new(api, address.clone())),
        Kind::Bitbucket => Box::new(bitbucket::Bitbucket::new(api, address.clone())),
        Kind::Azure => Box::new(azure::Azure::new(api, address.clone())),
        Kind::BitbucketServer => {
            Box::new(bitbucket_server::BitbucketServer::new(api, address.clone()))
        }
    })
}
