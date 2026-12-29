//! The releases of GitLab, on gitlab.com or on a server of one's own.
//!
//! Read on 2026-12-29: docs.gitlab.com/api/releases (`POST /projects/:id/
//! releases`, `GET …/releases/:tag_name`) and docs.gitlab.com/api/tags (`GET
//! /projects/:id/repository/tags/:tag_name`).

use super::{Found, Publisher, Release, Shown, there, to_be_made};
use crate::http::{Api, encode};
use crate::runs::page;
use crate::{Address, Fault};
use serde::Deserialize;
use serde_json::json;

const READ: &str = "read_api";
const WRITE: &str = "api";

pub(super) struct GitLab {
    api: Api,
    address: Address,
    /// `/projects/nora%2Fshop`.
    under: String,
}

#[derive(Deserialize)]
struct One {
    #[serde(default, rename = "_links")]
    links: Links,
}

#[derive(Default, Deserialize)]
struct Links {
    #[serde(default, rename = "self")]
    own: Option<String>,
}

impl GitLab {
    pub(super) fn new(api: Api, address: &Address, path: &str) -> GitLab {
        GitLab {
            api,
            address: address.clone(),
            under: format!("/projects/{}", encode(path)),
        }
    }

    fn read(&self, one: One) -> Shown {
        Shown {
            page: page(&self.address, one.links.own),
        }
    }
}

impl Publisher for GitLab {
    fn look(&self, tag: &str) -> Result<Found, Fault> {
        let path = format!("{}/repository/tags/{}", self.under, encode(tag));
        if there(self.api.get(&path, Some(READ)))?.is_none() {
            // Hidden from this account, or not there: the project tells.
            self.api.get(&self.under, Some(READ))?;
            return Ok(Found {
                tag: false,
                release: None,
            });
        }
        let path = format!("{}/releases/{}", self.under, encode(tag));
        let release = match there(self.api.get(&path, Some(READ)))? {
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
            "description": release.notes,
        });
        let answer = self.api.make(&path, &body, Some(WRITE))?;
        Ok(self.read(answer.read()?))
    }
}
