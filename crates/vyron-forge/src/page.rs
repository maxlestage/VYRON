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

/// The rights a token takes for this, as the page of tokens of the server
/// names them. The only list of them: what a window says comes from here.
///
/// Read on 2026-12-23, on the pages [`token_page`] names; for Bitbucket Data
/// Center on 2026-12-24, where the right on the repositories cannot be lower
/// than the one on the projects.
pub fn boxes(kind: Kind, purpose: Purpose) -> &'static [&'static str] {
    match (kind, purpose) {
        (Kind::GitHub, Purpose::Read) => &["Contents: Read-only", "Metadata: Read-only"],
        (Kind::GitHub, Purpose::Publish) => &["Contents: Read and write", "Metadata: Read-only"],
        (Kind::GitLab, Purpose::Read) => &["read_api", "read_repository"],
        (Kind::GitLab, Purpose::Publish) => &["read_api", "write_repository"],
        (Kind::Gitea, Purpose::Read) => &["read:user", "read:repository"],
        (Kind::Gitea, Purpose::Publish) => &["read:user", "write:repository"],
        (Kind::Bitbucket, Purpose::Read) => &[
            "read:user:bitbucket",
            "read:workspace:bitbucket",
            "read:repository:bitbucket",
        ],
        // The right to write does not give the one to read.
        (Kind::Bitbucket, Purpose::Publish) => &[
            "read:user:bitbucket",
            "read:workspace:bitbucket",
            "read:repository:bitbucket",
            "write:repository:bitbucket",
        ],
        (Kind::Azure, Purpose::Read) => &["Code: Read"],
        (Kind::Azure, Purpose::Publish) => &["Code: Read & write"],
        (Kind::BitbucketServer, Purpose::Read) => &["Project read", "Repository read"],
        (Kind::BitbucketServer, Purpose::Publish) => &["Project read", "Repository write"],
    }
}

/// The page where a person makes a token, with no more rights than it takes.
///
/// Read on 2026-12-23: docs.github.com/en/authentication/
/// keeping-your-account-and-data-secure/managing-your-personal-access-tokens
/// (the page of Enterprise Server says nothing of filled addresses);
/// docs.gitlab.com/user/profile/personal_access_tokens and
/// docs.gitlab.com/security/tokens/access_token_scopes; docs.gitea.com/
/// development/api-usage and forgejo.org/docs/latest/user/token-scope;
/// support.atlassian.com/bitbucket-cloud/docs/using-api-tokens (they are made
/// in the account of Atlassian, on another site than Bitbucket);
/// learn.microsoft.com/azure/devops/organizations/accounts/
/// use-personal-access-tokens-to-authenticate (they are made in one
/// organization). On 2026-12-24: confluence.atlassian.com/bitbucketserver/
/// http-access-tokens, that only gives the way in the menus, from the page of
/// the account.
///
/// A token of GitHub made so reaches the projects of one owner. Its page
/// also asks which ones, and no address answers for the person. Changes to
/// the files of GitHub Actions take one more right, `Workflows`, that is not
/// asked here.
pub fn token_page(kind: Kind, address: &Address, purpose: Purpose) -> TokenPage {
    let page = tokens_page(kind, address);
    let boxes = boxes(kind, purpose);
    let (address, ticked) = match kind {
        Kind::GitHub if Kind::known(address) == Some(Kind::GitHub) => {
            let contents = match purpose {
                Purpose::Read => "read",
                Purpose::Publish => "write",
            };
            (format!("{page}/new?name=VYRON&contents={contents}"), true)
        }
        Kind::GitHub => (format!("{page}/new"), false),
        Kind::GitLab => {
            let scopes = boxes.join(",");
            (format!("{page}?name=VYRON&scopes={scopes}"), true)
        }
        Kind::Gitea | Kind::Bitbucket | Kind::Azure | Kind::BitbucketServer => (page, false),
    };
    TokenPage {
        address,
        boxes,
        ticked,
    }
}

/// The page where a person sees the tokens they made, and deletes them.
///
/// GitLab and Gitea make them on the same page. The pages of GitHub
/// [`token_page`] names give the way there in the menus, and only the
/// address where one is made: the list is the page above it. Read on
/// 2026-12-23.
pub fn tokens_page(kind: Kind, address: &Address) -> String {
    let web = address.web();
    match kind {
        Kind::GitHub => format!("{web}/settings/personal-access-tokens"),
        Kind::GitLab => format!("{web}/-/user_settings/personal_access_tokens"),
        Kind::Gitea => format!("{web}/user/settings/applications"),
        Kind::Bitbucket => "https://id.atlassian.com/manage-profile/security/api-tokens".to_owned(),
        Kind::Azure => format!("{web}/_usersSettings/tokens"),
        Kind::BitbucketServer => format!("{web}/account"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guides are written by hand: their table of rights follows
    /// [`boxes`]. GitHub alone has its rights told in the words of each
    /// language.
    #[test]
    fn the_guides_name_the_rights_a_token_takes() {
        for lang in ["fr", "en", "es"] {
            let guide = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/guides")
                .join(lang)
                .join("git.md");
            let guide = std::fs::read_to_string(guide).unwrap();
            for kind in Kind::ALL {
                for right in [boxes(kind, Purpose::Read), boxes(kind, Purpose::Publish)].concat() {
                    let named = match kind {
                        Kind::GitHub => right.split(':').next().unwrap(),
                        _ => right,
                    };
                    assert!(guide.contains(named), "{lang}: {named}");
                }
            }
        }
    }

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
        let bitbucket = page(Kind::Bitbucket, "bitbucket.org/nora", Purpose::Read);
        assert_eq!(
            bitbucket.address,
            "https://id.atlassian.com/manage-profile/security/api-tokens"
        );
        assert_eq!(bitbucket.boxes.len(), 3);
        assert!(!bitbucket.ticked);
        let azure = page(
            Kind::Azure,
            "https://dev.azure.com/nora/Web/_git/app",
            Purpose::Publish,
        );
        assert_eq!(
            azure.address,
            "https://dev.azure.com/nora/_usersSettings/tokens"
        );
        // It gives the right to read too.
        assert_eq!(azure.boxes, ["Code: Read & write"]);
        assert!(!azure.ticked);
        let server = page(
            Kind::BitbucketServer,
            "https://git.example.com/bitbucket",
            Purpose::Publish,
        );
        assert_eq!(server.address, "https://git.example.com/bitbucket/account");
        assert_eq!(server.boxes, ["Project read", "Repository write"]);
        assert!(!server.ticked);
    }

    #[test]
    fn the_rights_are_the_same_everywhere() {
        let address = Address::parse("git.example.com").unwrap();
        for kind in Kind::ALL {
            for purpose in [Purpose::Read, Purpose::Publish] {
                let page = token_page(kind, &address, purpose);
                assert_eq!(page.boxes, boxes(kind, purpose), "{kind:?}");
            }
            // To publish takes something that reading does not.
            assert_ne!(boxes(kind, Purpose::Read), boxes(kind, Purpose::Publish));
        }
    }

    #[test]
    fn the_page_that_deletes_tokens() {
        for (kind, typed, expected) in [
            (
                Kind::GitHub,
                "https://nora.ghe.com/org/app",
                "https://nora.ghe.com/settings/personal-access-tokens",
            ),
            (
                Kind::GitLab,
                "example.com/gitlab",
                "https://example.com/gitlab/-/user_settings/personal_access_tokens",
            ),
            (
                Kind::Gitea,
                "git.example.com:3000",
                "https://git.example.com:3000/user/settings/applications",
            ),
            (
                Kind::Azure,
                "https://azure.example.com/tfs/Nora%20Petit",
                "https://azure.example.com/tfs/Nora%20Petit/_usersSettings/tokens",
            ),
            (
                Kind::BitbucketServer,
                "https://bitbucket.example.com:7990",
                "https://bitbucket.example.com:7990/account",
            ),
        ] {
            let address = Address::parse(typed).unwrap();
            let page = tokens_page(kind, &address);
            assert_eq!(page, expected);
            // Where one is made is there too, on the same server.
            let new = token_page(kind, &address, Purpose::Publish).address;
            assert!(new.starts_with(&page), "{new}");
        }
    }
}
