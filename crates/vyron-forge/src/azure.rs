//! Azure DevOps: the site dev.azure.com, and Azure DevOps Server under the
//! address of a collection. A token is for one organization or collection.
//!
//! Read on 2026-12-23, under learn.microsoft.com/rest/api/azure/devops:
//! git/repositories/list (one answer for the whole organization, with no
//! page) and the versions each server takes; under learn.microsoft.com/azure/
//! devops, integrate/get-started/authentication/pats (the token after `:`, in
//! base64), integrate/concepts/rate-limits (`Retry-After` can come with a
//! good answer) and organizations/settings/naming-restrictions. No page says
//! who a token belongs to: the client Microsoft publishes for Python asks
//! `connectionData`, and sends the header of [`HEADERS`].

use crate::http::{Answer, Api};
use crate::project::{Place, Raw, Words, plain, text};
use crate::{Account, Address, Cursor, Fault, Files, Forge, Kind, Page, Project, Rights};
use crate::{Purpose, Visibility, boxes};
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Asks for a refusal rather than for a page to sign in. That it does so is
/// said by those who use it, not by the documentation: the page is
/// understood too, see [`refuses`].
pub(crate) const HEADERS: &[(&str, &str)] = &[("X-TFS-FedAuthRedirect", "Suppress")];

/// How many projects are given at a time.
const A_PAGE: usize = 50;

/// How long the list read to try the token still serves as the first page.
const JUST_READ: Duration = Duration::from_secs(60);

pub(crate) struct Azure {
    api: Api,
    address: Address,
    /// The list asked for last: the searches and the pages are cut from it.
    list: Mutex<Option<Kept>>,
    /// The collection, when the address is that of a project of it.
    whole: OnceLock<Address>,
}

/// The projects of an organization, that come all at once.
struct List {
    /// In the order of the alphabet: the API says no date.
    projects: Vec<Project>,
    /// One of them cannot be read.
    incomplete: bool,
}

struct Kept {
    list: Arc<List>,
    /// When it was read to try the token, until it is shown.
    unread: Option<Instant>,
}

#[derive(Deserialize)]
struct Listed {
    value: Vec<Value>,
}

/// What Azure DevOps calls a repository. The addresses in it are not read.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    name: String,
    project: Group,
    default_branch: Option<String>,
    is_disabled: Option<bool>,
    is_in_maintenance: Option<bool>,
}

/// What Azure DevOps calls a project: a group of repositories.
#[derive(Deserialize)]
struct Group {
    name: String,
    description: Option<String>,
    visibility: Option<String>,
}

impl From<Repo> for Raw {
    fn from(repo: Repo) -> Raw {
        let closed = repo.is_disabled == Some(true) || repo.is_in_maintenance == Some(true);
        // Always the long form: a repository named like its project has a
        // shorter one, that changes with its name.
        let place = || {
            let git = "_git".to_owned();
            vec![repo.project.name.clone(), git, repo.name.clone()]
        };
        Raw {
            path: format!("{}/{}", repo.project.name, repo.name),
            place: Some(Place {
                web: place(),
                clone: place(),
            }),
            name: None,
            groups: None,
            description: repo.project.description,
            visibility: match repo.project.visibility.as_deref() {
                Some("public") => Visibility::Public,
                // A project of unknown visibility is not said public.
                _ => Visibility::Private,
            },
            // It has nothing of the sort.
            archived: false,
            branch: repo.default_branch.map(|branch| {
                let short = branch.strip_prefix("refs/heads/");
                short.map(str::to_owned).unwrap_or(branch)
            }),
            // Without a main branch, a project is not always empty: Git says
            // it when it is opened.
            files: if closed { Files::Disabled } else { Files::Here },
            // Its project has a date, that of its settings: it would mislead.
            updated: None,
        }
    }
}

/// The version of the API to ask for. A server takes the older ones: 5.0 is
/// that of the first Azure DevOps Server, of 2019.
fn version(address: &Address) -> &'static str {
    if Kind::known(address) == Some(Kind::Azure) {
        "7.1"
    } else {
        "5.0"
    }
}

/// Whether an answer is about the token, in the way of this kind: with a
/// page of any sort, a status that is not a refusal (`203`), or by sending to
/// the page where a person signs in.
pub(crate) fn refuses(address: &Address, answer: &Answer) -> Option<Fault> {
    let about_the_token = match answer.status {
        203 | 401 => true,
        // An organization does not move. A server of one's own can.
        302 => Kind::known(address) == Some(Kind::Azure) || signs_in(answer),
        _ => false,
    };
    about_the_token.then_some(Fault::BadToken)
}

/// Whether a redirect leads to the page where a person signs in.
fn signs_in(answer: &Answer) -> bool {
    answer.header("location").is_some_and(|to| {
        let path = to.split(['?', '#']).next().unwrap_or_default();
        path.split('/')
            .any(|part| part.eq_ignore_ascii_case("_signin"))
    })
}

/// What a server answers for the list under this address.
fn ask(api: &Api, address: &Address) -> Result<Answer, Fault> {
    let path = format!("/git/repositories?api-version={}", version(address));
    let needs = boxes(Kind::Azure, Purpose::Read).first().copied();
    api.get(&path, needs)
}

/// The list of an answer of the server under this address.
fn read(address: &Address, listed: Listed) -> List {
    let page = Page::new::<Repo>(address, listed.value, None, &Words::new(""));
    let mut projects = page.projects;
    projects.sort_by_cached_key(|project| {
        let path = plain(&project.path);
        path.split('/').map(str::to_owned).collect::<Vec<_>>()
    });
    List {
        projects,
        incomplete: page.incomplete,
    }
}

impl Azure {
    pub(crate) fn new(api: Api, address: Address) -> Azure {
        Azure {
            api,
            address,
            list: Mutex::new(None),
            whole: OnceLock::new(),
        }
    }

    /// What the server answers for the whole list.
    fn ask(&self) -> Result<Answer, Fault> {
        ask(&self.api, &self.address)
    }

    /// The collection this address is a project of, when it is one. The API
    /// answers under a project as under a collection, with its repositories
    /// alone: their addresses would then have its name twice, and the other
    /// projects would be missing.
    fn above(&self, list: &List) -> Result<Option<Address>, Fault> {
        let Some((above, name)) = self.address.above() else {
            return Ok(None);
        };
        let is_of = |project: &Project| {
            let group = project.path.split('/').next().unwrap_or_default();
            group.to_lowercase() == name
        };
        // A collection can have one project of its own name, or nothing yet:
        // only what is above tells.
        if !list.projects.iter().all(is_of) {
            return Ok(None);
        }
        let api = self.api.at(Kind::Azure.api(&above), &above)?;
        let answer = match ask(&api, &above) {
            Ok(answer) => answer,
            // It did not say. The list that has this one may be too long.
            Err(
                fault @ (Fault::Unreachable(_)
                | Fault::TooMany { .. }
                | Fault::Unreadable
                | Fault::Status(502..=504)),
            ) => return Err(fault),
            // No collection is there.
            Err(_) => return Ok(None),
        };
        let Ok(listed) = answer.read::<Listed>() else {
            return Ok(None);
        };
        let there = read(&above, listed);
        let has_it = list.projects.is_empty() || there.projects.iter().any(is_of);
        Ok(has_it.then_some(above))
    }

    fn keep(&self, list: List, unread: Option<Instant>) -> Arc<List> {
        let list = Arc::new(list);
        let kept = Kept {
            list: list.clone(),
            unread,
        };
        *self.list.lock().unwrap_or_else(PoisonError::into_inner) = Some(kept);
        list
    }

    /// The list kept, if it may serve. `anew`: the person wants it as it is
    /// now, and only one read a moment ago will do, once.
    fn kept(&self, anew: bool) -> Option<Arc<List>> {
        let mut kept = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = kept.as_mut()?;
        let new = |read: Instant| read.elapsed() < JUST_READ;
        let serves = !anew || kept.unread.take().is_some_and(new);
        serves.then(|| kept.list.clone())
    }

    /// The name of the person, to show it; none when the server does not say
    /// it. This page is not documented: nothing depends on it.
    fn person(&self) -> Option<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Connection {
            authenticated_user: Person,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Person {
            provider_display_name: Option<String>,
        }
        let version = version(&self.address);
        let path = format!("/connectionData?api-version={version}-preview.1");
        let said: Connection = self.api.get(&path, None).ok()?.read().ok()?;
        said.authenticated_user
            .provider_display_name
            .as_deref()
            .and_then(text)
    }
}

impl Forge for Azure {
    /// The list proves the token: the page that has the name proves nothing.
    /// It is kept for the first page, that is asked for right after.
    fn who(&self) -> Result<Account, Fault> {
        let listed = self.ask()?.read().map_err(|_| Fault::NotThisServer)?;
        let list = read(&self.address, listed);
        let above = self.above(&list)?;
        self.keep(list, Some(Instant::now()));
        let login = match above {
            // The account is asked for there.
            Some(whole) => {
                self.whole.get_or_init(|| whole);
                None
            }
            None => self.person(),
        };
        Ok(Account {
            login: login.unwrap_or_else(|| Kind::Azure.name().to_owned()),
            name: None,
        })
    }

    fn whole(&self) -> Option<Address> {
        self.whole.get().cloned()
    }

    /// No page of the API says what a token may do.
    fn rights(&self) -> Result<Rights, Fault> {
        Ok(Rights::unsaid())
    }

    /// The whole list comes in one answer, however long it is: it is asked
    /// for again only when a person reads it from its start. A project added
    /// or removed meanwhile shifts the pages by one, no more.
    fn projects(
        &self,
        find: &str,
        after: Option<Cursor>,
        _go_on: &dyn Fn() -> bool,
    ) -> Result<Page, Fault> {
        let words = Words::new(find);
        let anew = after.is_none() && words.iter().next().is_none();
        let list = match self.kept(anew) {
            Some(list) => list,
            None => self.keep(read(&self.address, self.ask()?.read()?), None),
        };
        let at = after.unwrap_or(Cursor::START);
        let found = list.projects.iter().filter(|project| words.are_of(project));
        let mut found = found.skip(at.passed(A_PAGE));
        let projects: Vec<Project> = found.by_ref().take(A_PAGE).cloned().collect();
        let more = found.next().is_some();
        let next = at.following().filter(|_| more);
        Ok(Page {
            projects,
            incomplete: list.incomplete || (more && next.is_none()),
            next,
            stopped: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_told_by_the_address_alone() {
        for (typed, expected) in [
            ("https://dev.azure.com/nora/Web/_git/app", "7.1"),
            ("https://nora.visualstudio.com", "7.1"),
            ("https://dev.azure.com:8443/nora", "5.0"),
            ("https://azure.example.com/tfs/DefaultCollection", "5.0"),
            ("http://127.0.0.1:8080", "5.0"),
        ] {
            let address = Address::parse(typed).unwrap();
            assert_eq!(version(&address), expected, "{typed}");
        }
    }

    #[test]
    fn a_redirect_of_the_site_is_about_the_token() {
        let refused = |typed: &str, to: &'static str| {
            let mut headers = ureq::http::HeaderMap::new();
            headers.insert("location", ureq::http::HeaderValue::from_static(to));
            let answer = Answer {
                status: 302,
                headers,
                body: Vec::new(),
            };
            refuses(&Address::parse(typed).unwrap(), &answer)
        };
        let site = "https://dev.azure.com/nora";
        let own = "https://azure.example.com/tfs/Nora";
        for (typed, to, fault) in [
            (site, "https://login.example.com/", Some(Fault::BadToken)),
            (site, "/other", Some(Fault::BadToken)),
            (own, "https://login.example.com/", None),
            (own, "/tfs/_signin?realm=nora", Some(Fault::BadToken)),
            (own, "/tfs?back=/_signin", None),
        ] {
            assert_eq!(refused(typed, to), fault, "{typed} {to}");
        }
    }
}
