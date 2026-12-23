//! GitHub, and GitHub Enterprise.
//!
//! Read on 2026-12-23, under docs.github.com/en/rest: users/users
//! (`GET /user`), repos/repos (`GET /user/repos`), using-the-rest-api/
//! using-pagination-in-the-rest-api; and under apps/oauth-apps/
//! building-oauth-apps/scopes-for-oauth-apps (`X-OAuth-Scopes`).

use crate::http::Api;
use crate::project::{Raw, Words, entries, text};
use crate::{Account, Address, Cursor, Fault, Files, Forge, May, Page, Rights, Visibility};
use serde::Deserialize;

pub(crate) struct GitHub {
    api: Api,
    address: Address,
}

#[derive(Deserialize)]
struct User {
    login: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
    name: Option<String>,
    description: Option<String>,
    private: Option<bool>,
    visibility: Option<String>,
    #[serde(default)]
    archived: bool,
    default_branch: Option<String>,
    pushed_at: Option<String>,
}

impl From<Repo> for Raw {
    fn from(repo: Repo) -> Raw {
        Raw {
            path: repo.full_name,
            name: repo.name,
            groups: None,
            description: repo.description,
            visibility: match (repo.visibility.as_deref(), repo.private) {
                (Some("internal"), _) => Visibility::Internal,
                (_, Some(false)) => Visibility::Public,
                // A project of unknown visibility is not said public.
                _ => Visibility::Private,
            },
            archived: repo.archived,
            // An empty project has the name of a branch too: Git says it.
            files: if repo.default_branch.is_none() {
                Files::Empty
            } else {
                Files::Here
            },
            branch: repo.default_branch,
            updated: repo.pushed_at,
            place: None,
        }
    }
}

impl GitHub {
    pub(crate) fn new(api: Api, address: Address) -> GitHub {
        GitHub { api, address }
    }

    fn page(&self, at: Cursor, words: &Words) -> Result<Page, Fault> {
        let number = at.at;
        let path = format!("/user/repos?sort=pushed&direction=desc&per_page=100&page={number}");
        let answer = self.api.get(&path, Some("Metadata"))?;
        let entries = entries(&answer)?;
        let mut page = Page::numbered::<Repo>(&self.address, entries, &answer, at, words);
        // The projects of the organizations this token was not allowed into
        // are left out, and this header says it (docs.github.com/en/rest/
        // authentication/authenticating-to-the-rest-api).
        page.incomplete |= answer.header("x-github-sso").is_some();
        Ok(page)
    }
}

impl Forge for GitHub {
    fn who(&self) -> Result<Account, Fault> {
        let answer = self.api.get("/user", None).map_err(not_this_server)?;
        let user: User = answer.read().map_err(|_| Fault::NotThisServer)?;
        Ok(Account {
            login: text(&user.login).ok_or(Fault::NotThisServer)?,
            name: user.name.as_deref().and_then(text),
        })
    }

    fn rights(&self) -> Result<Rights, Fault> {
        let answer = self.api.get("/user", None).map_err(not_this_server)?;
        // Only the tokens said "classic" have scopes; the others have rights
        // on chosen projects, that no answer lists.
        let Some(scopes) = answer.header("x-oauth-scopes") else {
            return Ok(Rights::unsaid());
        };
        let names: Vec<String> = scopes.split(',').filter_map(text).collect();
        let has = |name: &str| names.iter().any(|scope| scope == name);
        let (list, publish) = if has("repo") {
            (May::Yes, May::Yes)
        } else if has("public_repo") {
            (May::PublicOnly, May::PublicOnly)
        } else {
            (May::PublicOnly, May::No)
        };
        Ok(Rights {
            names,
            list,
            publish,
        })
    }

    /// The search of GitHub covers the whole site, or the owners one names:
    /// it does not know "my projects". The words are looked for in the list
    /// itself, that has them all and is not limited to 30 requests a minute.
    fn projects(
        &self,
        find: &str,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Page, Fault> {
        let words = Words::new(find);
        words.search(after, go_on, |at| self.page(at, &words))
    }
}

/// Every server of the kind knows who asks: one that does not find the
/// question is another program.
pub(crate) fn not_this_server(fault: Fault) -> Fault {
    match fault {
        Fault::NotFound => Fault::NotThisServer,
        other => other,
    }
}
