//! The page of a server where a person makes a token for VYRON.

use crate::{Address, Kind};

/// What the token is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// List and open projects.
    Read,
    /// The same, and publish changes.
    Publish,
}

/// Where to make a token, and what to tick there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenPage {
    /// The page to open in the browser.
    pub address: String,
    /// The boxes to tick, as the page names them.
    pub boxes: &'static [&'static str],
    /// Whether the address ticks them: else the person does.
    pub ticked: bool,
}

/// The page where a person makes a token, with no more rights than it takes.
///
/// Read on 2026-12-23: docs.github.com/en/authentication/
/// keeping-your-account-and-data-secure/managing-your-personal-access-tokens
/// (the page of Enterprise Server says nothing of filled addresses);
/// docs.gitlab.com/user/profile/personal_access_tokens and
/// docs.gitlab.com/security/tokens/access_token_scopes; docs.gitea.com/
/// development/api-usage and forgejo.org/docs/latest/user/token-scope.
///
/// A token of GitHub made so reaches the projects of one owner. Its page
/// also asks which ones, and no address answers for the person. Changes to
/// the files of GitHub Actions take one more right, `Workflows`, that is not
/// asked here.
pub fn token_page(kind: Kind, address: &Address, purpose: Purpose) -> TokenPage {
    let web = address.web();
    match kind {
        Kind::GitHub => {
            let page = format!("{web}/settings/personal-access-tokens/new");
            let (contents, boxes): (_, &[&str]) = match purpose {
                Purpose::Read => ("read", &["Contents: Read-only", "Metadata: Read-only"]),
                Purpose::Publish => (
                    "write",
                    &["Contents: Read and write", "Metadata: Read-only"],
                ),
            };
            let ticked = Kind::known(address) == Some(Kind::GitHub);
            TokenPage {
                address: if ticked {
                    format!("{page}?name=VYRON&contents={contents}")
                } else {
                    page
                },
                boxes,
                ticked,
            }
        }
        Kind::GitLab => {
            let boxes: &[&str] = match purpose {
                Purpose::Read => &["read_api", "read_repository"],
                Purpose::Publish => &["read_api", "write_repository"],
            };
            TokenPage {
                address: format!(
                    "{web}/-/user_settings/personal_access_tokens?name=VYRON&scopes={}",
                    boxes.join(",")
                ),
                boxes,
                ticked: true,
            }
        }
        Kind::Gitea => TokenPage {
            address: format!("{web}/user/settings/applications"),
            boxes: match purpose {
                Purpose::Read => &["read:user", "read:repository"],
                Purpose::Publish => &["read:user", "write:repository"],
            },
            ticked: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_of_tokens_has_the_right_boxes() {
        let page =
            |kind, typed: &str, purpose| token_page(kind, &Address::parse(typed).unwrap(), purpose);
        let github = page(Kind::GitHub, "github.com", Purpose::Publish);
        assert_eq!(
            github.address,
            "https://github.com/settings/personal-access-tokens/new?name=VYRON&contents=write"
        );
        assert!(github.ticked);
        let enterprise = page(Kind::GitHub, "git.example.com", Purpose::Read);
        assert_eq!(
            enterprise.address,
            "https://git.example.com/settings/personal-access-tokens/new"
        );
        assert!(!enterprise.ticked);
        assert_eq!(enterprise.boxes[0], "Contents: Read-only");
        assert_eq!(
            page(Kind::GitLab, "example.com/gitlab", Purpose::Publish).address,
            "https://example.com/gitlab/-/user_settings/personal_access_tokens\
             ?name=VYRON&scopes=read_api,write_repository"
        );
        let gitea = page(Kind::Gitea, "codeberg.org", Purpose::Publish);
        assert_eq!(
            gitea.address,
            "https://codeberg.org/user/settings/applications"
        );
        assert_eq!(gitea.boxes, ["read:user", "write:repository"]);
        assert!(!gitea.ticked);
    }
}
