//! The releases of GitHub and GitHub Enterprise, and of Gitea and Forgejo,
//! that took its questions and its answers.
//!
//! Read on 2026-12-29: docs.github.com/en/rest/releases/releases (`POST
//! /repos/{owner}/{repo}/releases`, that makes the tag when it is not there;
//! `GET …/releases/tags/{tag}`, that does not give a draft), docs.github.com/en/
//! rest/releases/assets (the files go to the `upload_url` of the release) and
//! docs.gitea.com/api/operations/repo-create-release, repo-get-release-by-tag
//! and repo-get-tag; Forgejo has the same in codeberg.org/swagger.v1.json.

use super::files::sent;
use super::{Failed, File, Found, Publisher, Release, Said, Shown, name_there, there, to_be_made};
use crate::http::{Api, Way, encode};
use crate::runs::page;
use crate::{Address, Fault, Kind};
use serde::Deserialize;
use serde_json::json;
use std::io::Read;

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

/// A page that is not shown yet.
#[derive(Deserialize)]
struct Draft {
    id: u64,
    #[serde(default)]
    upload_url: Option<String>,
}

/// What separates the parts of a request with a file, for Gitea.
const PART: &str = "vyron-a-file-of-a-release-0f3a7c";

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

    /// Joins a file to the draft at `path`.
    fn join(
        &self,
        draft: &Draft,
        path: &str,
        at: usize,
        file: &File,
        said: Said,
    ) -> Result<(), Failed> {
        let needs = Some(self.rights().1);
        let name = name_there(file.name);
        if self.kind == Kind::GitHub {
            let place = draft.upload_url.as_deref();
            let place = place.and_then(|url| self.api.takes_files_at(url));
            let place = place.ok_or(Fault::Unreadable)?;
            let url = format!("{place}?name={}", encode(&name));
            return sent(at, file, said, |body| {
                let body = ("application/octet-stream", body as &mut dyn Read, file.size);
                self.api.send_file(Way::Post, &url, body, needs).map(|_| ())
            });
        }
        // Every version of Gitea and Forgejo takes a form; only the last ones
        // take the bytes alone.
        let before = format!(
            "--{PART}\r\nContent-Disposition: form-data; name=\"attachment\"; \
             filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        );
        let after = format!("\r\n--{PART}--\r\n");
        let what = format!("multipart/form-data; boundary={PART}");
        let size = (before.len() + after.len()) as u64 + file.size;
        let url = format!("{}/assets?name={}", self.api.whole(path), encode(&name));
        sent(at, file, said, |body| {
            let mut whole = before.as_bytes().chain(body).chain(after.as_bytes());
            let body = (what.as_str(), &mut whole as &mut dyn Read, size);
            self.api.send_file(Way::Post, &url, body, needs).map(|_| ())
        })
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

    fn publish(&self, release: Release, files: &[File], said: Said) -> Result<Shown, Failed> {
        to_be_made(self.look(release.tag)?)?;
        let path = format!("{}/releases", self.under);
        let body = json!({
            "tag_name": release.tag,
            "name": release.name,
            "body": release.notes,
            "draft": !files.is_empty(),
            "prerelease": release.early,
        });
        let needs = Some(self.rights().1);
        let answer = self.api.make(&path, &body, needs)?;
        if files.is_empty() {
            return Ok(self.read(answer.read()?));
        }
        // Nobody sees a draft but those who write in the project.
        let draft: Draft = answer.read()?;
        let path = format!("{path}/{}", draft.id);
        for (at, file) in files.iter().enumerate() {
            if let Err(failed) = self.join(&draft, &path, at, file, said) {
                let left = self.api.remove(&path, needs).is_err();
                return Err(Failed { left, ..failed });
            }
        }
        match self.api.change(&path, &json!({"draft": false}), needs) {
            Ok(answer) => Ok(self.read(answer.read()?)),
            Err(fault) => match self.look(release.tag) {
                // Its answer was lost.
                Ok(Found {
                    release: Some(shown),
                    ..
                }) => Ok(shown),
                Ok(_) => {
                    let left = self.api.remove(&path, needs).is_err();
                    Err(Failed {
                        left,
                        ..fault.into()
                    })
                }
                // It may be seen by now: it is not taken away.
                Err(_) => Err(Failed {
                    left: true,
                    ..fault.into()
                }),
            },
        }
    }
}
