//! Bitbucket Cloud: the site bitbucket.org, and no server of one's own.
//!
//! Read on 2026-12-23: the OpenAPI description of the API at
//! developer.atlassian.com/cloud/bitbucket (`GET /user`, `GET
//! /user/workspaces`, `GET /repositories/{workspace}` and the rights each
//! takes), and rest/intro there (the pages: `values` and `next` are the only
//! two fields promised, and a page has 100 entries at most).

use crate::github::not_this_server;
use crate::http::{Answer, Api, encode};
use crate::project::{Raw, Words, is_sound, text};
use crate::{Account, Address, Cursor, Fault, Files, Forge, Page, Rights, Visibility};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// The most pages of workspaces read: five hundred of them.
const SPACE_PAGES: u32 = 5;

/// The right that lists the projects.
const LISTS: &str = "read:repository:bitbucket";

pub(crate) struct Bitbucket {
    api: Api,
    address: Address,
    /// The workspaces of the account: a cursor is a place among them.
    spaces: Mutex<Option<Arc<Spaces>>>,
}

/// The workspaces of an account.
struct Spaces {
    /// Their names in addresses, in the order of the alphabet.
    slugs: Vec<String>,
    /// There are more of them, or one cannot be read.
    incomplete: bool,
    /// One of them gave its list, even an empty one: this token is of use.
    answered: AtomicBool,
}

#[derive(Deserialize)]
struct User {
    /// What the person chose. It is in no address, and two people may have
    /// the same; the API has no other name for them.
    nickname: Option<String>,
    display_name: Option<String>,
}

/// A page of anything.
#[derive(Deserialize)]
struct Listed {
    values: Vec<Value>,
    /// The address of the next page. It is not visited: it only tells that
    /// there is one.
    next: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Access {
    workspace: Workspace,
}

#[derive(Deserialize)]
struct Workspace {
    slug: String,
}

#[derive(Deserialize)]
struct Named {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
    name: Option<String>,
    description: Option<String>,
    is_private: Option<bool>,
    updated_on: Option<String>,
    mainbranch: Option<Named>,
    /// What Bitbucket calls a project: a group of repositories, with a name
    /// that is not in the address of any.
    project: Option<Named>,
}

impl From<Repo> for Raw {
    fn from(repo: Repo) -> Raw {
        Raw {
            path: repo.full_name,
            name: repo.name,
            groups: repo.project.and_then(|project| project.name),
            description: repo.description,
            visibility: match repo.is_private {
                Some(false) => Visibility::Public,
                // A project of unknown visibility is not said public.
                _ => Visibility::Private,
            },
            // It has nothing of the sort.
            archived: false,
            branch: repo.mainbranch.and_then(|branch| branch.name),
            // Without a main branch, a project is not always empty: Git says
            // it when it is opened.
            files: Files::Here,
            updated: repo.updated_on,
            place: None,
        }
    }
}

impl Spaces {
    /// The first page of the workspace that follows this one.
    fn after(&self, part: u32) -> Option<Cursor> {
        let part = part + 1;
        self.slug(part).map(|_| Cursor {
            part,
            ..Cursor::START
        })
    }

    fn slug(&self, part: u32) -> Option<&str> {
        let part = usize::try_from(part).ok()?;
        self.slugs.get(part).map(String::as_str)
    }
}

/// Whether this fault is that of one workspace, and not of the site: its
/// rules keep this token out, or it is gone since (`410` for one that was
/// closed). A right that is missing is not: the token lacks it everywhere.
fn of_one_space(fault: &Fault) -> bool {
    matches!(fault, Fault::KeptOut | Fault::NotFound | Fault::Status(410))
}

/// Whether a `403` says that the token lacks a right. A workspace that only
/// lets in some networks, or asks for two steps to sign in, answers `403` in
/// JSON too. No documentation tells them apart: people report "Your
/// credentials lack one or more required privilege scopes" for the first,
/// with the rights in `detail.required`. Searched on 2026-12-23 in
/// community.atlassian.com.
fn lacks_a_right(answer: &Answer) -> bool {
    #[derive(Deserialize)]
    struct Said {
        error: Value,
    }
    answer.read::<Said>().is_ok_and(|said| {
        let message = said.error.get("message").and_then(Value::as_str);
        said.error.pointer("/detail/required").is_some()
            || message.is_some_and(|text| text.to_lowercase().contains("privilege scope"))
    })
}

/// Whether an answer is about the token, in the way of this site: a `401`
/// may have no body at all.
pub(crate) fn refuses(answer: &Answer) -> Option<Fault> {
    (answer.status == 401).then_some(Fault::BadToken)
}

impl Bitbucket {
    pub(crate) fn new(api: Api, address: Address) -> Bitbucket {
        Bitbucket {
            api,
            address,
            spaces: Mutex::new(None),
        }
    }

    /// The workspaces asked for before.
    fn known_spaces(&self) -> Option<Arc<Spaces>> {
        let spaces = self.spaces.lock().unwrap_or_else(PoisonError::into_inner);
        spaces.clone()
    }

    /// The workspaces, asked to the server.
    fn read_spaces(&self) -> Result<Spaces, Fault> {
        let mut spaces = Spaces {
            slugs: Vec::new(),
            incomplete: false,
            answered: AtomicBool::new(false),
        };
        for number in 1..=SPACE_PAGES {
            let path = format!("/user/workspaces?pagelen=100&page={number}");
            let answer = self.api.get(&path, Some("read:workspace:bitbucket"))?;
            let listed: Listed = answer.read()?;
            for value in listed.values {
                match serde_json::from_value::<Access>(value) {
                    Ok(access) if is_sound(&access.workspace.slug) => {
                        spaces.slugs.push(access.workspace.slug);
                    }
                    _ => spaces.incomplete = true,
                }
            }
            if listed.next.is_none() {
                break;
            }
            spaces.incomplete |= number == SPACE_PAGES;
        }
        spaces.slugs.sort_unstable();
        spaces.slugs.dedup();
        Ok(spaces)
    }

    /// One page of one workspace.
    fn page(&self, spaces: &Spaces, at: Cursor, words: &Words) -> Result<Page, Fault> {
        let nothing = |next| Page {
            projects: Vec::new(),
            next,
            incomplete: spaces.incomplete,
            stopped: None,
        };
        let Some(slug) = spaces.slug(at.part) else {
            return Ok(nothing(None));
        };
        let path = format!(
            "/repositories/{}?sort=-updated_on&pagelen=100&page={}",
            encode(slug),
            at.at
        );
        let answer = self.api.ask(&path)?;
        let lacks = lacks_a_right(&answer);
        let answer = self.api.good(answer, Some(LISTS));
        let answer = answer.map_err(|fault| match fault {
            Fault::MissingRight { .. } if !lacks => Fault::KeptOut,
            fault => fault,
        })?;
        let listed: Listed = answer.read()?;
        spaces.answered.store(true, Ordering::Relaxed);
        let more = listed.next.is_some();
        let following = at.following().filter(|_| more);
        let next = following.or_else(|| spaces.after(at.part));
        let mut page = Page::new::<Repo>(&self.address, listed.values, next, words);
        page.incomplete |= spaces.incomplete || (more && following.is_none());
        Ok(page)
    }
}

impl Forge for Bitbucket {
    fn who(&self) -> Result<Account, Fault> {
        let answer = self
            .api
            .get("/user", Some("read:user:bitbucket"))
            .map_err(not_this_server)?;
        let user: User = answer.read().map_err(|_| Fault::NotThisServer)?;
        let name = user.display_name.as_deref().and_then(text);
        let login = user.nickname.as_deref().and_then(text);
        Ok(Account {
            login: login.or_else(|| name.clone()).ok_or(Fault::NotThisServer)?,
            name,
        })
    }

    /// No page of the API says what a token may do.
    fn rights(&self) -> Result<Rights, Fault> {
        Ok(Rights::unsaid())
    }

    /// Bitbucket has no list for all the workspaces of a person any more
    /// (CHANGE-2770 of its API, 2026): each is asked for its own, one after
    /// the other. A project the person was invited to in the workspace of
    /// another is in none of them.
    ///
    /// The words are looked for in the lists: the filter of the API wants an
    /// expression, and is not on the names of the groups.
    fn projects(
        &self,
        find: &str,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Page, Fault> {
        let words = Words::new(find);
        // The list read from its start may have a new workspace.
        let anew = after.is_none() && words.iter().next().is_none();
        let known = self.known_spaces().filter(|_| !anew);
        let spaces = match known {
            Some(spaces) => spaces,
            None => Arc::new(self.read_spaces()?),
        };
        // What kept this token out.
        let refused = Cell::new(None);
        // An empty workspace is passed over, with words or without.
        let page = words.gather(1, after, go_on, |at| {
            match self.page(&spaces, at, &words) {
                Err(fault) if of_one_space(&fault) => {
                    // It does not hide the others.
                    refused.set(Some(fault));
                    Ok(Page {
                        projects: Vec::new(),
                        next: spaces.after(at.part),
                        incomplete: true,
                        stopped: None,
                    })
                }
                page => page,
            }
        })?;
        // A token no workspace takes is told, and not an empty list. It is
        // known at the end alone: one not asked yet may take it.
        if page.next.is_none()
            && !spaces.answered.load(Ordering::Relaxed)
            && let Some(fault) = refused.take()
        {
            return Err(fault);
        }
        *self.spaces.lock().unwrap_or_else(PoisonError::into_inner) = Some(spaces);
        Ok(page)
    }
}
