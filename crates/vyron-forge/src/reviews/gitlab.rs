//! The merge requests of GitLab, on gitlab.com or on a server of one's own.
//!
//! Read on 2026-12-29: docs.gitlab.com/api/merge_requests (list, diffs,
//! create, merge with `sha`), docs.gitlab.com/api/discussions (a talk on a
//! line names the three commits of the difference, and both numbers of a line
//! that did not change) and docs.gitlab.com/api/merge_request_approvals
//! (`approve` with `sha`, on every offer). There is no way to ask for changes
//! by the API: it is said with words.

use super::{
    Comment, FilePatch, Line, MOST, MOST_FILES, New, Ready, Request, Reviews, Said, Standing,
    Verdict, Way, What, Whole, in_order, patch,
};
use crate::http::{Api, Way as Verb, encode};
use crate::runs::{page, when};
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
struct Merge {
    iid: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    author: Option<User>,
    source_branch: String,
    target_branch: String,
    #[serde(default)]
    source_project_id: Option<u64>,
    #[serde(default)]
    target_project_id: Option<u64>,
    #[serde(default)]
    sha: Option<String>,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    has_conflicts: bool,
    #[serde(default)]
    detailed_merge_status: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    /// The three commits a talk on a line names.
    #[serde(default)]
    diff_refs: Option<Refs>,
}

#[derive(Deserialize)]
struct Refs {
    base_sha: String,
    start_sha: String,
    head_sha: String,
}

#[derive(Deserialize)]
struct User {
    #[serde(default)]
    username: String,
}

#[derive(Deserialize)]
struct Diff {
    old_path: String,
    new_path: String,
    #[serde(default)]
    diff: String,
    #[serde(default)]
    new_file: bool,
    #[serde(default)]
    renamed_file: bool,
    #[serde(default)]
    deleted_file: bool,
    #[serde(default)]
    collapsed: bool,
    #[serde(default)]
    too_large: bool,
}

#[derive(Deserialize)]
struct Talk {
    id: String,
    #[serde(default)]
    individual_note: bool,
    #[serde(default)]
    notes: Vec<Note>,
}

#[derive(Deserialize)]
struct Note {
    #[serde(default)]
    body: String,
    #[serde(default)]
    author: Option<User>,
    #[serde(default)]
    created_at: Option<String>,
    /// What GitLab writes by itself: « changed the description ».
    #[serde(default)]
    system: bool,
    #[serde(default)]
    resolvable: bool,
    #[serde(default)]
    resolved: bool,
    #[serde(default)]
    position: Option<Position>,
}

#[derive(Deserialize)]
struct Position {
    #[serde(default)]
    head_sha: Option<String>,
    #[serde(default)]
    old_path: Option<String>,
    #[serde(default)]
    new_path: Option<String>,
    #[serde(default)]
    old_line: Option<u32>,
    #[serde(default)]
    new_line: Option<u32>,
}

#[derive(Deserialize)]
struct Approvals {
    #[serde(default)]
    approved_by: Vec<Approved>,
}

#[derive(Deserialize)]
struct Approved {
    user: User,
}

fn name(user: Option<User>) -> String {
    user.map(|user| user.username).unwrap_or_default()
}

impl GitLab {
    pub(super) fn new(api: Api, address: &Address, path: &str) -> GitLab {
        GitLab {
            api,
            address: address.clone(),
            under: format!("/projects/{}", encode(path)),
        }
    }

    fn one(&self, number: u64) -> String {
        format!("{}/merge_requests/{number}", self.under)
    }

    fn request(&self, merge: Merge) -> Request {
        let standing = match (merge.state.as_str(), merge.draft) {
            ("opened" | "locked", true) => Standing::Draft,
            ("opened" | "locked", false) => Standing::Open,
            ("merged", _) => Standing::Merged,
            _ => Standing::Closed,
        };
        let ready = match merge.detailed_merge_status.as_deref() {
            _ if merge.has_conflicts => Ready::Conflict,
            Some("conflict" | "need_rebase") => Ready::Conflict,
            Some("mergeable") => Ready::Yes,
            None | Some("checking" | "unchecked" | "preparing" | "approvals_syncing") => {
                Ready::Unsaid
            }
            Some(_) => Ready::Held,
        };
        // A number is all GitLab says of the copy it comes from.
        let same = merge.source_project_id == merge.target_project_id;
        let author = name(merge.author);
        let from = match same || author.is_empty() {
            true => merge.source_branch,
            false => format!("{author}:{}", merge.source_branch),
        };
        Request {
            number: merge.iid,
            title: merge.title,
            body: merge.description.unwrap_or_default(),
            author,
            from,
            into: merge.target_branch,
            sha: merge.sha.unwrap_or_default(),
            standing,
            ready,
            page: page(&self.address, merge.web_url),
            at: when(merge.updated_at.as_deref()).unwrap_or(0),
        }
    }

    fn files(&self, number: u64) -> Result<(Vec<FilePatch>, bool), Fault> {
        let mut files = Vec::new();
        let (mut more, mut cut, mut at) = (true, false, 1);
        while more && files.len() < MOST_FILES {
            let path = format!("{}/diffs?per_page=100&page={at}", self.one(number));
            let answer = self.api.get(&path, Some(READ))?;
            more = answer.has_next();
            let these: Vec<Diff> = answer.read()?;
            cut |= these.iter().any(|file| file.collapsed || file.too_large);
            files.extend(these.into_iter().map(Diff::read));
            at += 1;
        }
        Ok((files, more || cut))
    }
}

impl Diff {
    fn read(self) -> FilePatch {
        let what = match (self.new_file, self.deleted_file, self.renamed_file) {
            (true, ..) => What::Added,
            (_, true, _) => What::Removed,
            (.., true) => What::Moved,
            _ => What::Changed,
        };
        FilePatch {
            path: self.new_path,
            before: self.old_path,
            what,
            hunks: patch::hunks(&self.diff),
        }
    }
}

impl Talk {
    /// What people said in it: `head` is the last commit of the request.
    fn read(self, head: &str) -> impl Iterator<Item = Comment> {
        let thread = (!self.individual_note).then_some(self.id);
        let head = head.to_owned();
        let notes = self.notes.into_iter().filter(|note| !note.system);
        notes.map(move |note| {
            let commit = note.position.as_ref().and_then(|p| p.head_sha.clone());
            let line = note.position.and_then(|p| {
                let path = p.new_path.or_else(|| p.old_path.clone())?;
                Some(Line {
                    before: p.old_path.unwrap_or_else(|| path.clone()),
                    path,
                    old: p.old_line,
                    new: p.new_line,
                })
            });
            Comment {
                thread: thread.clone(),
                author: name(note.author),
                text: note.body,
                at: when(note.created_at.as_deref()).unwrap_or(0),
                outdated: line.is_some() && commit.is_some_and(|commit| commit != head),
                line,
                settled: note.resolvable.then_some(note.resolved),
            }
        })
    }
}

impl Reviews for GitLab {
    fn open(&self) -> Result<Vec<Request>, Fault> {
        let path = format!(
            "{}/merge_requests?state=opened&order_by=updated_at&sort=desc&per_page={MOST}",
            self.under
        );
        let all: Vec<Merge> = self.api.get(&path, Some(READ))?.read()?;
        Ok(all.into_iter().map(|merge| self.request(merge)).collect())
    }

    fn look(&self, number: u64) -> Result<Whole, Fault> {
        let merge: Merge = self.api.get(&self.one(number), Some(READ))?.read()?;
        let request = self.request(merge);
        let (files, cut) = self.files(number)?;
        let path = format!("{}/discussions?per_page=100", self.one(number));
        let talks: Vec<Talk> = self.api.get(&path, Some(READ))?.read()?;
        let head = &request.sha;
        let comments = talks.into_iter().flat_map(|talk| talk.read(head)).collect();
        let path = format!("{}/approvals", self.one(number));
        let approvals: Approvals = self.api.get(&path, Some(READ))?.read()?;
        let yes = |one: Approved| Said {
            who: one.user.username,
            verdict: Verdict::Approve,
        };
        Ok(Whole {
            files,
            cut,
            comments: in_order(comments),
            verdicts: approvals.approved_by.into_iter().map(yes).collect(),
            request,
        })
    }

    fn base(&self) -> Result<String, Fault> {
        #[derive(Deserialize)]
        struct Project {
            default_branch: String,
        }
        let project: Project = self.api.get(&self.under, Some(READ))?.read()?;
        Ok(project.default_branch)
    }

    fn verdicts(&self) -> &'static [Verdict] {
        &[Verdict::Approve, Verdict::Comment]
    }

    fn reference(&self, number: u64) -> String {
        format!("refs/merge-requests/{number}/head")
    }

    fn comment(&self, request: &Request, line: Option<&Line>, text: &str) -> Result<(), Fault> {
        let path = self.one(request.number);
        let Some(line) = line else {
            let path = format!("{path}/notes");
            let what = json!({"body": text});
            return self.api.make(&path, &what, Some(WRITE)).map(|_| ());
        };
        let now: Merge = self.api.get(&path, Some(READ))?.read()?;
        // The numbers are those of the commit the person read.
        let refs = now.diff_refs.filter(|refs| refs.head_sha == request.sha);
        let refs = refs.ok_or(Fault::NotNow)?;
        let mut position = json!({
            "position_type": "text",
            "base_sha": refs.base_sha, "start_sha": refs.start_sha, "head_sha": refs.head_sha,
            "old_path": line.before, "new_path": line.path,
        });
        if let Some(old) = line.old {
            position["old_line"] = json!(old);
        }
        if let Some(new) = line.new {
            position["new_line"] = json!(new);
        }
        let what = json!({"body": text, "position": position});
        let path = format!("{path}/discussions");
        self.api.make(&path, &what, Some(WRITE)).map(|_| ())
    }

    fn answer(&self, request: &Request, to: &Comment, text: &str) -> Result<(), Fault> {
        let Some(thread) = &to.thread else {
            return self.comment(request, None, text);
        };
        let talk = encode(thread);
        let path = format!("{}/discussions/{talk}/notes", self.one(request.number));
        let what = json!({"body": text});
        self.api.make(&path, &what, Some(WRITE)).map(|_| ())
    }

    fn judge(&self, request: &Request, verdict: Verdict, text: &str) -> Result<(), Fault> {
        match verdict {
            Verdict::Approve => {
                let path = format!("{}/approve", self.one(request.number));
                let what = json!({"sha": request.sha});
                self.api.make(&path, &what, Some(WRITE))?;
                // The yes goes first: it is refused when others came since.
                match text.trim().is_empty() {
                    true => Ok(()),
                    false => self.comment(request, None, text),
                }
            }
            Verdict::Change | Verdict::Comment => self.comment(request, None, text),
        }
    }

    fn make(&self, new: New) -> Result<Request, Fault> {
        // GitLab reads it in the title.
        let title = match new.draft {
            true => format!("Draft: {}", new.title),
            false => new.title.to_owned(),
        };
        let what = json!({
            "source_branch": new.from, "target_branch": new.into,
            "title": title, "description": new.body,
        });
        let path = format!("{}/merge_requests", self.under);
        let merge: Merge = self.api.make(&path, &what, Some(WRITE))?.read()?;
        Ok(self.request(merge))
    }

    fn merge(&self, request: &Request, way: Way) -> Result<(), Fault> {
        let path = format!("{}/merge", self.one(request.number));
        let what = json!({"sha": request.sha, "squash": way == Way::Squash});
        self.api.tell(Verb::Put, &path, &what, Some(WRITE))
    }
}
