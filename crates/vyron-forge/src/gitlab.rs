//! GitLab, on gitlab.com or on a server of one's own.
//!
//! Read on 2026-12-23, under docs.gitlab.com: api/users (`GET /user`),
//! api/projects (`GET /projects`), api/rest (the pages),
//! api/personal_access_tokens (`GET /personal_access_tokens/self`) and
//! security/tokens/access_token_scopes.

use crate::github::not_this_server;
use crate::http::{Api, encode};
use crate::project::{Raw, Words, entries, text};
use crate::{Account, Address, Cursor, Fault, Files, Forge, May, Page, Rights, Visibility};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// The shortest word GitLab finds inside another. It drops a shorter one, or
/// compares it with the whole text (lib/gitlab/sql/pattern.rb of
/// gitlab.com/gitlab-org/gitlab, read on 2026-12-23).
const SHORTEST: usize = 3;

pub(crate) struct GitLab {
    api: Api,
    address: Address,
}

#[derive(Deserialize)]
struct User {
    username: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    path_with_namespace: String,
    name: Option<String>,
    name_with_namespace: Option<String>,
    description: Option<String>,
    visibility: Option<String>,
    #[serde(default)]
    archived: bool,
    /// None when it is not said, `Some(None)` when it is said to be none.
    ///
    /// GitLab only says it to those who may read the code. For an empty
    /// project, it names the branch it will have, and an older one says
    /// `null` (lib/api/entities/basic_project_details.rb of
    /// gitlab.com/gitlab-org/gitlab).
    #[serde(default, deserialize_with = "said")]
    default_branch: Option<Option<String>>,
    empty_repo: Option<bool>,
    last_activity_at: Option<String>,
}

/// A value that is there, even `null`.
fn said<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

/// What GitLab says of the token itself.
///
/// A token with chosen rights has the one scope `granular`; the list of its
/// rights is only there since GitLab 19.5, long after such tokens.
#[derive(Deserialize)]
struct Own {
    #[serde(default)]
    scopes: Vec<String>,
    granular: Option<bool>,
    granular_scopes: Option<Vec<Value>>,
}

impl Own {
    /// Whether the rights of the token were chosen one by one.
    fn is_granular(&self) -> bool {
        self.granular == Some(true)
            || self.scopes.iter().any(|scope| scope == "granular")
            || self
                .granular_scopes
                .as_ref()
                .is_some_and(|scopes| !scopes.is_empty())
    }
}

impl From<Entry> for Raw {
    fn from(entry: Entry) -> Raw {
        Raw {
            path: entry.path_with_namespace,
            name: entry.name,
            groups: entry.name_with_namespace,
            description: entry.description,
            visibility: match entry.visibility.as_deref() {
                Some("public") => Visibility::Public,
                Some("internal") => Visibility::Internal,
                // A project of unknown visibility is not said public.
                _ => Visibility::Private,
            },
            archived: entry.archived,
            files: match (&entry.default_branch, entry.empty_repo) {
                (_, Some(true)) | (Some(None), None) => Files::Empty,
                (None, _) => Files::Closed,
                (Some(_), _) => Files::Here,
            },
            branch: entry.default_branch.flatten(),
            updated: entry.last_activity_at,
            place: None,
        }
    }
}

impl GitLab {
    pub(crate) fn new(api: Api, address: Address) -> GitLab {
        GitLab { api, address }
    }
}

impl Forge for GitLab {
    fn who(&self) -> Result<Account, Fault> {
        let answer = self
            .api
            .get("/user", Some("read_api"))
            .map_err(not_this_server)?;
        let user: User = answer.read().map_err(|_| Fault::NotThisServer)?;
        Ok(Account {
            login: text(&user.username).ok_or(Fault::NotThisServer)?,
            name: user.name.as_deref().and_then(text),
        })
    }

    fn rights(&self) -> Result<Rights, Fault> {
        let answer = match self.api.get("/personal_access_tokens/self", None) {
            Ok(answer) => answer,
            // An older server, or a token of another sort.
            Err(Fault::NotFound | Fault::MissingRight { .. } | Fault::Status(400..=499)) => {
                return Ok(Rights::unsaid());
            }
            Err(fault) => return Err(fault),
        };
        let own: Own = answer.read()?;
        // They are too many to be judged here.
        if own.is_granular() {
            return Ok(Rights::unsaid());
        }
        let names: Vec<String> = own.scopes.iter().filter_map(|scope| text(scope)).collect();
        let may = |wanted: &[&str]| {
            if names.iter().any(|name| wanted.contains(&name.as_str())) {
                May::Yes
            } else {
                May::No
            }
        };
        Ok(Rights {
            list: may(&["api", "read_api"]),
            publish: may(&["api", "write_repository"]),
            names,
        })
    }

    /// The server is only asked for the longest word, to have fewer pages to
    /// read: it wants all the words in the same place (the path, say, or the
    /// description), and does not find the short ones. All of them are looked
    /// for in what it lists.
    fn projects(
        &self,
        find: &str,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Page, Fault> {
        let words = Words::new(find);
        let longest = words
            .iter()
            // It removes the quotes of a word before it counts its letters.
            .filter(|word| !word.contains('"') && word.chars().count() >= SHORTEST)
            .max_by_key(|word| word.chars().count());
        // The groups are a part of the path: they are searched too.
        let search = longest.map_or(String::new(), |word| {
            format!("&search_namespaces=true&search={}", encode(word))
        });
        words.search(after, go_on, |at| {
            let number = at.at;
            // The short form of the entries (`simple`) is not documented to
            // say who sees a project, nor whether it is archived.
            let path = format!(
                "/projects?membership=true&order_by=last_activity_at&sort=desc&per_page=50&page={number}{search}"
            );
            let answer = self.api.get(&path, Some("read_api"))?;
            let entries = entries(&answer)?;
            Ok(Page::numbered::<Entry>(&self.address, entries, &answer, at, &words))
        })
    }
}
