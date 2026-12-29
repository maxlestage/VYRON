//! The releases of GitHub and GitHub Enterprise, and of Gitea and Forgejo,
//! that took its questions and its answers.
//!
//! Read on 2026-12-29: docs.github.com/en/rest/releases/releases (`POST
//! /repos/{owner}/{repo}/releases`, that makes the tag when it is not there;
//! `GET …/releases/tags/{tag}`, that does not give a draft) and
//! docs.gitea.com/api/operations/repo-create-release, repo-get-release-by-tag
//! and repo-get-tag; Forgejo has the same in codeberg.org/swagger.v1.json.

use super::{Found, Publisher, Release, Shown, there, to_be_made};
use crate::http::{Api, encode};
use crate::runs::page;
use crate::{Address, Fault, Kind};
use serde::Deserialize;
use serde_json::json;

pub(super) struct GitHub {
    kind: Kind,
    api: Api,
    address: Address,
    /// `/repos/nora/shop`.
    under: String,
}

#[derive(Deserialize)]
struct One {
    #[serde(default)]
    html_url: Option<String>,
}

impl GitHub {
    pub(super) fn new(kind: Kind, api: Api, address: &Address, path: &str) -> GitHub {
        let parts: Vec<String> = path.split('/').map(encode).collect();
        GitHub {
            kind,
            api,
            address: address.clone(),
            under: format!("/repos/{}", parts.join("/")),
        }
    }

    /// The right it takes to look, then to make a page.
    fn rights(&self) -> (&'static str, &'static str) {
        match self.kind {
            Kind::GitHub => ("Contents: Read-only", "Contents: Read and write"),
            _ => ("read:repository", "write:repository"),
        }
    }

    fn read(&self, one: One) -> Shown {
        Shown {
            page: page(&self.address, one.html_url),
        }
    }
}

impl Publisher for GitHub {
    fn look(&self, tag: &str) -> Result<Found, Fault> {
        let needs = Some(self.rights().0);
        // A `/` in the name of a tag is a part of its path there.
        let parts: Vec<String> = tag.split('/').map(encode).collect();
        let path = match self.kind {
            Kind::GitHub => format!("{}/git/ref/tags/{}", self.under, parts.join("/")),
            _ => format!("{}/tags/{}", self.under, encode(tag)),
        };
        if there(self.api.get(&path, needs))?.is_none() {
            // Hidden from this account, or not there: the project tells.
            self.api.get(&self.under, needs)?;
            return Ok(Found {
                tag: false,
                release: None,
            });
        }
        let path = format!("{}/releases/tags/{}", self.under, encode(tag));
        let release = match there(self.api.get(&path, needs))? {
            Some(answer) => Some(self.read(answer.read()?)),
            None => None,
        };
        Ok(Found { tag: true, release })
    }

    fn publish(&self, release: Release) -> Result<Shown, Fault> {
        to_be_made(self.look(release.tag)?)?;
        let path = format!("{}/releases", self.under);
        let body = json!({
            "tag_name": release.tag,
            "name": release.name,
            "body": release.notes,
            "draft": false,
            "prerelease": release.early,
        });
        let answer = self.api.make(&path, &body, Some(self.rights().1))?;
        Ok(self.read(answer.read()?))
    }
}
