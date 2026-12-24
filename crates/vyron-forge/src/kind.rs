//! The kinds of servers, and how to tell them apart.

use crate::http::{Answer, Api, elsewhere};
use crate::{Address, Fault, azure, bitbucket, bitbucket_server};
use serde::Deserialize;

/// A kind of server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// GitHub, and GitHub Enterprise.
    GitHub,
    /// GitLab.
    GitLab,
    /// Gitea, and Forgejo, that speaks the same way.
    Gitea,
    /// Bitbucket, on its site: the one on servers speaks another way.
    Bitbucket,
    /// Azure DevOps, and Azure DevOps Server.
    Azure,
    /// Bitbucket Data Center, on the servers of companies.
    BitbucketServer,
}

impl Kind {
    /// The kinds, in the order to offer them.
    pub const ALL: [Kind; 6] = [
        Kind::GitHub,
        Kind::GitLab,
        Kind::Gitea,
        Kind::Bitbucket,
        Kind::Azure,
        Kind::BitbucketServer,
    ];

    /// The name of the kind.
    pub fn name(self) -> &'static str {
        match self {
            Kind::GitHub => "GitHub",
            Kind::GitLab => "GitLab",
            Kind::Gitea => "Gitea / Forgejo",
            Kind::Bitbucket => "Bitbucket",
            Kind::Azure => "Azure DevOps",
            Kind::BitbucketServer => "Bitbucket Data Center",
        }
    }

    /// Whether it is one public site, known by its name, that nobody has on
    /// a server of their own.
    pub fn is_one_site(self) -> bool {
        self == Kind::Bitbucket
    }

    /// A name of the kind that does not change, to write it in a file.
    pub fn id(self) -> &'static str {
        match self {
            Kind::GitHub => "github",
            Kind::GitLab => "gitlab",
            Kind::Gitea => "gitea",
            Kind::Bitbucket => "bitbucket",
            Kind::Azure => "azure",
            Kind::BitbucketServer => "bitbucket-server",
        }
    }

    /// The kind [`Kind::id`] gave this name to.
    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// The kind of a public site, known without asking it.
    pub fn known(address: &Address) -> Option<Kind> {
        match address.host() {
            "github.com" => Some(Kind::GitHub),
            host if host.ends_with(".ghe.com") => Some(Kind::GitHub),
            "gitlab.com" => Some(Kind::GitLab),
            "gitea.com" | "codeberg.org" => Some(Kind::Gitea),
            "bitbucket.org" => Some(Kind::Bitbucket),
            _ if address.is_azure_site() => Some(Kind::Azure),
            _ => None,
        }
    }

    /// Where the API is. Read on 2026-12-23: docs.github.com/en/
    /// enterprise-server@latest/rest/meta/meta (`/api/v3`), docs.github.com/
    /// en/enterprise-cloud@latest/admin/data-residency (`api.….ghe.com`),
    /// docs.gitlab.com/api/rest, docs.gitea.com/development/api-usage,
    /// developer.atlassian.com/cloud/bitbucket/rest/intro and
    /// learn.microsoft.com/rest/api/azure/devops (under the organization, or
    /// the collection of a server). On 2026-12-24: developer.atlassian.com/
    /// server/bitbucket/rest.
    pub(crate) fn api(self, address: &Address) -> String {
        match self {
            // Neither has a folder nor a port.
            Kind::GitHub if Kind::known(address) == Some(Kind::GitHub) => {
                format!("https://api.{}", address.host())
            }
            Kind::GitHub => format!("{}/api/v3", address.web()),
            Kind::GitLab => format!("{}/api/v4", address.web()),
            Kind::Gitea => format!("{}/api/v1", address.web()),
            Kind::Bitbucket if Kind::known(address) == Some(Kind::Bitbucket) => {
                "https://api.bitbucket.org/2.0".to_owned()
            }
            // Only the servers of the tests: it is on its site alone.
            Kind::Bitbucket => format!("{}/2.0", address.web()),
            Kind::Azure => format!("{}/_apis", address.web()),
            Kind::BitbucketServer => format!("{}/rest/api/latest", address.web()),
        }
    }

    /// The word before the token in the `Authorization` header. GitLab reads
    /// its tokens there as in `PRIVATE-TOKEN` (docs.gitlab.com/api/rest/
    /// authentication); Forgejo asks for the word `token` (forgejo.org/docs/
    /// latest/user/api-usage); Bitbucket takes its tokens in this way too,
    /// and then does not ask for the mail address of the person
    /// (support.atlassian.com/bitbucket-cloud/docs/using-api-tokens). Azure
    /// DevOps reads them as the password of a person whose name is left empty
    /// (learn.microsoft.com/azure/devops/integrate/get-started/authentication/
    /// pats). Read on 2026-12-23. Bitbucket Data Center takes a token of a
    /// person in this way without their name (confluence.atlassian.com/
    /// bitbucketserver/http-access-tokens, read on 2026-12-24).
    pub(crate) fn scheme(self) -> &'static str {
        match self {
            Kind::GitHub | Kind::GitLab | Kind::Bitbucket | Kind::BitbucketServer => "Bearer",
            Kind::Gitea => "token",
            Kind::Azure => "Basic",
        }
    }

    /// What else the API reads in each request. The version is only for the
    /// sites GitHub runs: an older Enterprise refuses one it does not know,
    /// and has its own when none is said (docs.github.com/en/rest/
    /// about-the-rest-api/api-versions, read on 2026-12-23).
    pub(crate) fn headers(self, address: &Address) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::GitHub if Kind::known(address) == Some(Kind::GitHub) => {
                &[("X-GitHub-Api-Version", "2026-03-10")]
            }
            Kind::Azure => azure::HEADERS,
            _ => &[],
        }
    }

    /// What an answer refuses, when this kind says it in a way of its own;
    /// none to read it as the others.
    pub(crate) fn refuses(self, address: &Address, answer: &Answer) -> Option<Fault> {
        match self {
            Kind::GitHub | Kind::GitLab | Kind::Gitea => None,
            Kind::Bitbucket => bitbucket::refuses(answer),
            Kind::Azure => azure::refuses(address, answer),
            Kind::BitbucketServer => bitbucket_server::refuses(answer),
        }
    }

    /// The question any server of this kind answers without a token, or
    /// refuses in its own way.
    fn probe(self) -> &'static str {
        match self {
            Kind::GitHub => "/meta",
            Kind::GitLab | Kind::Gitea => "/version",
            // Never asked: it is known by its name, or it is not there.
            Kind::Bitbucket => "/user",
            // Never asked either: nothing documented tells this server to a
            // stranger. The person chooses it.
            Kind::Azure => "/connectionData",
            // The documentation says that it takes no token.
            Kind::BitbucketServer => "/application-properties",
        }
    }

    /// Whether the answer to [`Kind::probe`] is that of this kind.
    fn answers_like(self, answer: &Answer) -> bool {
        if self == Kind::BitbucketServer {
            return bitbucket_server::is_told_by(answer);
        }
        #[derive(Deserialize)]
        struct Said {
            version: Option<String>,
            installed_version: Option<String>,
            message: Option<String>,
        }
        let Ok(said) = answer.read::<Said>() else {
            return false;
        };
        match self {
            // The header is there even when the server is for its members
            // alone, and refuses the question.
            Kind::GitHub => {
                answer.header("x-github-enterprise-version").is_some()
                    || (answer.status == 200 && said.installed_version.is_some())
            }
            // GitLab wants a token for its version, and says so in these
            // words. Another program has an `/api/v4` too, with others.
            Kind::GitLab => {
                answer.status == 401 && said.message.as_deref() == Some("401 Unauthorized")
            }
            Kind::Gitea => answer.status == 200 && said.version.is_some(),
            Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => false,
        }
    }
}

/// The kind of the server at this address, found without any token; none
/// when it does not tell. The public sites are known, and not asked.
///
/// A server that shows nothing to strangers may stay unknown: the person
/// chooses.
pub fn identify(address: &Address) -> Result<Option<Kind>, Fault> {
    if let Some(kind) = Kind::known(address) {
        return Ok(Some(kind));
    }
    let mut moved = None;
    for kind in [
        Kind::Gitea,
        Kind::GitLab,
        Kind::GitHub,
        Kind::BitbucketServer,
    ] {
        let api = Api::new(kind.api(address), address, None)?;
        match api.ask(kind.probe()) {
            Ok(answer) if (300..400).contains(&answer.status) => {
                moved = moved.or_else(|| elsewhere(&answer.headers, &address.web()));
            }
            Ok(answer) if kind.answers_like(&answer) => return Ok(Some(kind)),
            Ok(_) | Err(Fault::Unreadable) => {}
            // It would not answer the next question either.
            Err(fault) => return Err(fault),
        }
    }
    match moved {
        Some(to) => Err(Fault::Moved { to: Some(to) }),
        None => Ok(None),
    }
}

/// The server a page is on, and its kind, found without any token; none when
/// nothing tells it. A page of a project reads as a folder of the server:
/// each of its folders is asked, up to the host alone.
pub fn locate(page: &Address) -> Result<Option<(Address, Kind)>, Fault> {
    let mut moved = None;
    for address in page.parents() {
        match identify(&address) {
            Ok(Some(kind)) => return Ok(Some((address, kind))),
            Ok(None) => {}
            // Only this folder may be elsewhere.
            Err(fault @ Fault::Moved { .. }) => moved = moved.or(Some(fault)),
            // Nor would it answer for another folder.
            Err(fault) => return Err(fault),
        }
    }
    moved.map_or(Ok(None), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_reads_back_its_id() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(Kind::from_id("GitHub"), None);
        // They are in the files of people: they stay as they are.
        assert_eq!(
            Kind::ALL.map(Kind::id),
            [
                "github",
                "gitlab",
                "gitea",
                "bitbucket",
                "azure",
                "bitbucket-server"
            ]
        );
    }

    #[test]
    fn each_server_has_its_api_at_its_own_place() {
        let api = |kind: Kind, typed: &str| kind.api(&Address::parse(typed).unwrap());
        for (kind, typed, expected) in [
            (Kind::GitHub, "github.com", "https://api.github.com"),
            (Kind::GitHub, "nora.ghe.com", "https://api.nora.ghe.com"),
            (
                Kind::GitHub,
                "git.example.com",
                "https://git.example.com/api/v3",
            ),
            (Kind::GitLab, "gitlab.com", "https://gitlab.com/api/v4"),
            (
                Kind::GitLab,
                "example.com/gitlab",
                "https://example.com/gitlab/api/v4",
            ),
            (Kind::Gitea, "codeberg.org", "https://codeberg.org/api/v1"),
            (
                Kind::Bitbucket,
                "https://bitbucket.org/nora/app/src/main",
                "https://api.bitbucket.org/2.0",
            ),
            (
                Kind::Azure,
                "https://dev.azure.com/Nora/Web/_git/app",
                "https://dev.azure.com/nora/_apis",
            ),
            (
                Kind::Azure,
                "https://example.com/tfs/DefaultCollection",
                "https://example.com/tfs/DefaultCollection/_apis",
            ),
            (
                Kind::BitbucketServer,
                "bitbucket.example.com:7990",
                "https://bitbucket.example.com:7990/rest/api/latest",
            ),
            (
                Kind::BitbucketServer,
                "https://git.example.com/bitbucket",
                "https://git.example.com/bitbucket/rest/api/latest",
            ),
        ] {
            assert_eq!(api(kind, typed), expected);
        }
        // A name that only looks like a public site is not one.
        for typed in [
            "github.com.example.com",
            "notgithub.com",
            "ghe.com",
            "bitbucket.example.com",
            "bitbucket.org.example.com",
            "dev.azure.com:8443/nora",
            "dev.azure.com.example.com/nora",
        ] {
            assert_eq!(Kind::known(&Address::parse(typed).unwrap()), None);
        }
        for typed in ["dev.azure.com/nora", "nora.visualstudio.com"] {
            let known = Kind::known(&Address::parse(typed).unwrap());
            assert_eq!(known, Some(Kind::Azure), "{typed}");
        }
    }
}
