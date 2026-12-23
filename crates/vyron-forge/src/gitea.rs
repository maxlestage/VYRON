//! Gitea and Forgejo, that kept the same API.
//!
//! Read on 2026-12-23: docs.gitea.com/swagger-28.json (`GET /user`,
//! `GET /repos/search`), docs.gitea.com/development/api-usage (the pages),
//! docs.gitea.com/administration/config-cheat-sheet (50 entries a page at
//! most) and forgejo.org/docs/latest/user/token-scope (which right each
//! path takes).

use crate::github::not_this_server;
use crate::http::Api;
use crate::project::{Raw, Words, text};
use crate::{Account, Address, Cursor, Fault, Files, Forge, Page, Rights, Visibility};
use serde::Deserialize;
use serde_json::Value;
use std::sync::OnceLock;

pub(crate) struct Gitea {
    api: Api,
    address: Address,
    /// The number of the account, asked once.
    account: OnceLock<u64>,
}

#[derive(Deserialize)]
struct User {
    id: u64,
    login: String,
    full_name: Option<String>,
}

#[derive(Deserialize)]
struct Found {
    data: Vec<Value>,
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
    name: Option<String>,
    description: Option<String>,
    private: Option<bool>,
    #[serde(default)]
    internal: bool,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    empty: bool,
    default_branch: Option<String>,
    updated_at: Option<String>,
}

impl From<Repo> for Raw {
    fn from(repo: Repo) -> Raw {
        Raw {
            path: repo.full_name,
            name: repo.name,
            groups: None,
            description: repo.description,
            visibility: match repo.private {
                _ if repo.internal => Visibility::Internal,
                Some(false) => Visibility::Public,
                // A project of unknown visibility is not said public.
                _ => Visibility::Private,
            },
            archived: repo.archived,
            // It names the branch that an empty project will have.
            branch: repo.default_branch.filter(|_| !repo.empty),
            files: if repo.empty {
                Files::Empty
            } else {
                Files::Here
            },
            updated: repo.updated_at,
            place: None,
        }
    }
}

impl Gitea {
    pub(crate) fn new(api: Api, address: Address) -> Gitea {
        Gitea {
            api,
            address,
            account: OnceLock::new(),
        }
    }

    fn user(&self) -> Result<User, Fault> {
        let answer = self
            .api
            .get("/user", Some("read:user"))
            .map_err(not_this_server)?;
        let user: User = answer.read().map_err(|_| Fault::NotThisServer)?;
        // The account of a token does not change: the first stays.
        let _ = self.account.set(user.id);
        Ok(user)
    }
}

impl Forge for Gitea {
    fn who(&self) -> Result<Account, Fault> {
        let user = self.user()?;
        Ok(Account {
            login: text(&user.login).ok_or(Fault::NotThisServer)?,
            name: user.full_name.as_deref().and_then(text),
        })
    }

    /// Neither Gitea nor Forgejo tells a token what it may do.
    fn rights(&self) -> Result<Rights, Fault> {
        Ok(Rights::unsaid())
    }

    /// `/user/repos` has no order: the search of the server is asked for the
    /// projects this account owns or contributes to.
    ///
    /// The words are not sent. The server looks for them as one phrase, in
    /// the name and the description but not in the owner, and reads a comma
    /// as "or" (models/repo/repo_list.go of github.com/go-gitea/gitea, read
    /// on 2026-12-23): `nora app` would find nothing.
    fn projects(
        &self,
        find: &str,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Page, Fault> {
        let account = match self.account.get() {
            Some(id) => *id,
            None => self.user()?.id,
        };
        let words = Words::new(find);
        words.search(after, go_on, |at| {
            let number = at.at;
            let path = format!(
                "/repos/search?uid={account}&sort=updated&order=desc&limit=50&page={number}"
            );
            let answer = self.api.get(&path, Some("read:repository"))?;
            let found: Found = answer.read()?;
            let page = Page::numbered::<Repo>(&self.address, found.data, &answer, at, &words);
            Ok(page)
        })
    }
}
