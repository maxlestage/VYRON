//! The releases of GitLab, on gitlab.com or on a server of one's own.
//!
//! Read on 2026-12-29: docs.gitlab.com/api/releases (`POST /projects/:id/
//! releases`, `GET …/releases/:tag_name`) and docs.gitlab.com/api/tags (`GET
//! /projects/:id/repository/tags/:tag_name`). A page there has links and no
//! files: they are put first among the packages of the project, as in
//! docs.gitlab.com/user/packages/generic_packages.

use super::files::sent;
use super::{Failed, File, Found, Publisher, Release, Said, Shown, name_there, there, to_be_made};
use crate::http::{Api, Way, encode};
use crate::runs::page;
use crate::{Address, Fault};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;

const READ: &str = "read_api";
const WRITE: &str = "api";

pub(super) struct GitLab {
    api: Api,
    address: Address,
    /// `/projects/nora%2Fshop`.
    under: String,
    /// The name its files are kept under: `shop`.
    package: String,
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
            package: name_there(path.rsplit('/').next().unwrap_or(path)),
        }
    }

    /// Puts a file among the packages of the project, under the version of
    /// this tag; gives the link that leads to it from the page.
    fn join(&self, tag: &str, at: usize, file: &File, said: Said) -> Result<Value, Failed> {
        let name = name_there(file.name);
        let place = format!(
            "{}/packages/generic/{}/{}/{}",
            self.under,
            encode(&self.package),
            encode(&name_there(tag)),
            encode(&name)
        );
        let url = self.api.whole(&place);
        sent(at, file, said, |body| {
            let body = ("application/octet-stream", body as &mut dyn Read, file.size);
            self.api.send_file(Way::Put, &url, body, Some(WRITE))
        })?;
        Ok(json!({
            "name": name,
            "url": url,
            "direct_asset_path": format!("/{name}"),
            "link_type": "package",
        }))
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

    fn publish(&self, release: Release, files: &[File], said: Said) -> Result<Shown, Failed> {
        to_be_made(self.look(release.tag)?)?;
        let mut links = Vec::new();
        for (at, file) in files.iter().enumerate() {
            let link = self.join(release.tag, at, file, said);
            links.push(link.map_err(|failed| Failed {
                left: failed.left || at > 0,
                ..failed
            })?);
        }
        let path = format!("{}/releases", self.under);
        let body = json!({
            "tag_name": release.tag,
            "name": release.name,
            "description": release.notes,
            "assets": {"links": links},
        });
        let left = !files.is_empty();
        let failed = |fault: Fault| Failed {
            left,
            ..fault.into()
        };
        let answer = self.api.make(&path, &body, Some(WRITE)).map_err(failed)?;
        Ok(self.read(answer.read().map_err(failed)?))
    }
}
