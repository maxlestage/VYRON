//! Bitbucket Data Center, that was Bitbucket Server and Stash before: the
//! Bitbucket companies have on a server of their own. It shares nothing with
//! the one of [`crate::bitbucket`] but the name.
//!
//! Read on 2026-12-24: the OpenAPI description of the API 10.0 at
//! developer.atlassian.com/server/bitbucket/rest (`GET /repos`, `GET
//! /profile/recent/repos`, `GET /application-properties`), and its
//! introduction (the pages, the errors, the personal repositories);
//! confluence.atlassian.com/bitbucketserver/http-access-tokens (the header
//! and the rights). `latest` is the version each server has, whatever it is.

use crate::github::not_this_server;
use crate::http::{Answer, Api, asked_to_wait};
use crate::project::{Place, Raw, Words, text};
use crate::{Account, Address, Cursor, Fault, Files, Forge, Kind, Page, Purpose, Rights};
use crate::{Visibility, boxes};
use serde::Deserialize;
use serde_json::Value;
use std::sync::OnceLock;
use std::time::SystemTime;

/// How many projects are asked for at a time. The server may give fewer: its
/// administrator says how many at most.
const A_PAGE: u32 = 100;

pub(crate) struct BitbucketServer {
    api: Api,
    address: Address,
    /// The server, when the address is that of a page of it.
    whole: OnceLock<Address>,
}

/// A page of anything.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    values: Vec<Value>,
    is_last_page: Option<bool>,
    /// Where the next page starts. It is not `start` and `limit` added: the
    /// documentation says so.
    next_page_start: Option<u32>,
}

/// What Bitbucket calls a repository. The addresses in it are not read.
#[derive(Deserialize)]
struct Repo {
    slug: String,
    name: Option<String>,
    description: Option<String>,
    project: Group,
    public: Option<bool>,
    archived: Option<bool>,
    state: Option<String>,
}

/// What Bitbucket calls a project: a group of repositories. A person has one
/// of their own.
#[derive(Deserialize)]
struct Group {
    key: String,
    name: Option<String>,
    public: Option<bool>,
    owner: Option<Person>,
}

#[derive(Deserialize)]
struct Person {
    slug: Option<String>,
}

impl From<Repo> for Raw {
    fn from(repo: Repo) -> Raw {
        let Repo { slug, project, .. } = repo;
        let public = [repo.public, project.public].contains(&Some(true));
        // The project of a person is `~` and their name, in capitals: the
        // addresses the server gives have it in small letters.
        let (group, web) = match project.key.strip_prefix('~') {
            Some(key) => {
                let person = project.owner.and_then(|owner| owner.slug);
                let person = person.unwrap_or_else(|| key.to_lowercase());
                (format!("~{person}"), ["users".to_owned(), person])
            }
            None => (
                project.key.clone(),
                ["projects".to_owned(), project.key.clone()],
            ),
        };
        let [place, owner] = web;
        Raw {
            path: format!("{group}/{slug}"),
            place: Some(Place {
                web: vec![place, owner, "repos".to_owned(), slug.clone()],
                clone: vec!["scm".to_owned(), group, format!("{slug}.git")],
            }),
            name: repo.name,
            groups: project.name,
            description: repo.description,
            visibility: if public {
                Visibility::Public
            } else {
                // A project of unknown visibility is not said public.
                Visibility::Private
            },
            archived: repo.archived == Some(true),
            // The list does not name it.
            branch: None,
            // Being made, or taken away for a while: no right would open it.
            files: match repo.state.as_deref() {
                None | Some("AVAILABLE") => Files::Here,
                Some(_) => Files::Disabled,
            },
            // No date is said.
            updated: None,
        }
    }
}

/// Whether this answer, given to a stranger, is that of such a server.
pub(crate) fn is_told_by(answer: &Answer) -> bool {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Properties {
        version: Option<String>,
        build_number: Option<Value>,
        // Its administrator chooses it: it may not say Bitbucket.
        display_name: Option<String>,
    }
    answer.status == 200
        && answer.read::<Properties>().is_ok_and(|said| {
            said.version.is_some() && said.build_number.is_some() && said.display_name.is_some()
        })
}

/// The name of the person who asks, that each answer has in this header once
/// the token is known. No documentation says so, people do: nothing depends
/// on it but what is shown. Searched on 2026-12-24 in
/// community.developer.atlassian.com.
fn person(answer: &Answer) -> Option<String> {
    let said = answer.header("x-ausername")?;
    // `nora@example.com` comes as `nora%40example.com`.
    let name = crate::address::decode(said);
    text(name.as_deref().unwrap_or(said)).filter(|name| name != "anonymous")
}

/// What an answer refuses, in the way of this kind. A `401` is said of a
/// token that is not good, and of one that may not do this: only the name of
/// the error tells them apart.
pub(crate) fn refuses(answer: &Answer) -> Option<Fault> {
    #[derive(Deserialize)]
    struct Said {
        errors: Vec<Error>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Error {
        exception_name: Option<String>,
    }
    let is_called = |end: &str| {
        answer.read::<Said>().is_ok_and(|said| {
            let mut names = said.errors.into_iter().filter_map(|e| e.exception_name);
            names.any(|name| name.rsplit('.').next() == Some(end))
        })
    };
    match answer.status {
        // The account is there, and may not use this server any more.
        401 if is_called("NoAccessAuthenticationException") => Some(Fault::KeptOut),
        // A stranger is refused so too: this one is known.
        401 if is_called("AuthorisationException") && person(answer).is_some() => {
            Some(Fault::MissingRight { needs: reads() })
        }
        // It is about the licence of the server, or the rank of the person:
        // a right that is missing is a `401`.
        403 if answer.is_json() && asked_to_wait(answer, SystemTime::now()).is_none() => {
            Some(Fault::KeptOut)
        }
        _ => None,
    }
}

/// The right that lists the projects.
fn reads() -> Option<&'static str> {
    boxes(Kind::BitbucketServer, Purpose::Read).last().copied()
}

/// Whose token it is, when the server takes it. The list of the projects
/// proves nothing: a stranger may have one too, with those that are public.
fn ask_who(api: &Api) -> Result<Account, Fault> {
    let answer = api.get("/profile/recent/repos?limit=1", reads())?;
    answer.read::<Listed>().map_err(|_| Fault::NotThisServer)?;
    Ok(Account {
        login: person(&answer).unwrap_or_else(|| "Bitbucket".to_owned()),
        name: None,
    })
}

impl BitbucketServer {
    pub(crate) fn new(api: Api, address: Address) -> BitbucketServer {
        BitbucketServer {
            api,
            address,
            whole: OnceLock::new(),
        }
    }

    /// Whose token it is on the server this address is a page of; none when
    /// it is not a page, or not of such a server.
    fn above(&self) -> Option<Result<Account, Fault>> {
        let server = self.address.bitbucket_server();
        if server == self.address {
            return None;
        }
        let api = self
            .api
            .at(Kind::BitbucketServer.api(&server), &server)
            .ok()?;
        let who = ask_who(&api);
        if let Err(Fault::NotFound | Fault::NotThisServer | Fault::Moved { .. }) = who {
            return None;
        }
        self.whole.get_or_init(|| server);
        Some(who)
    }

    /// The projects from this place on.
    ///
    /// No permission is asked for: the documentation says that the server
    /// then gives all that the account can read. With `REPO_READ`, it leaves
    /// out what is only public.
    fn page(&self, at: Cursor, words: &Words) -> Result<Page, Fault> {
        let start = at.start();
        let path = format!("/repos?archived=ALL&limit={A_PAGE}&start={start}");
        let listed: Listed = self.api.get(&path, reads())?.read()?;
        let more = match listed.is_last_page {
            Some(last) => !last,
            None => listed.next_page_start.is_some(),
        };
        let next = listed.next_page_start.filter(|_| more);
        let next = next.and_then(|start| at.starting(start));
        let mut page = Page::new::<Repo>(&self.address, listed.values, next, words);
        page.incomplete |= more && next.is_none();
        Ok(page)
    }
}

impl Forge for BitbucketServer {
    fn who(&self) -> Result<Account, Fault> {
        let fault = match ask_who(&self.api) {
            // Nothing is there, or a page to sign in: the API is higher.
            Err(fault @ (Fault::NotFound | Fault::NotThisServer | Fault::Moved { to: None })) => {
                fault
            }
            said => return said,
        };
        self.above().unwrap_or_else(|| Err(not_this_server(fault)))
    }

    fn whole(&self) -> Option<Address> {
        self.whole.get().cloned()
    }

    /// A token does not say what it may do.
    fn rights(&self) -> Result<Rights, Fault> {
        Ok(Rights::unsaid())
    }

    /// In the order of the server, that says no date and is asked for none.
    ///
    /// The words are not sent: the server only looks for them in the name of
    /// a project, and would leave the others out.
    fn projects(
        &self,
        find: &str,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Page, Fault> {
        let words = Words::new(find);
        words.gather(1, after, go_on, |at| self.page(at, &words))
    }
}
