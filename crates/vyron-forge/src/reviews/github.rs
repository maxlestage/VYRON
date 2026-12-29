//! The pull requests of GitHub and GitHub Enterprise, and of Gitea and
//! Forgejo, that took most of its questions and answers.
//!
//! Read on 2026-12-29: docs.github.com/en/rest/pulls (pulls, reviews,
//! comments) and docs.github.com/en/rest/issues/comments; docs.gitea.com/
//! swagger-29.json and code.forgejo.org/swagger.v1.json. What differs:
//!
//! - Gitea gives the changes as the text of a difference, at `…/pulls/12.diff`;
//! - its comments on lines are in the reviews, and one is made by a review;
//! - its lines have a number on the side they are on, and zero on the other.

use super::{
    Comment, FilePatch, Line, MOST, MOST_FILES, New, Ready, Request, Reviews, Said, Standing,
    Verdict, Way, What, Whole, in_order, patch, read_patches,
};
use crate::http::{Api, Way as Verb, encode};
use crate::runs::{page, when};
use crate::{Address, Fault, Kind};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) struct GitHub {
    kind: Kind,
    api: Api,
    address: Address,
    /// The path of the project: `nora/shop`.
    path: String,
    /// `/repos/nora/shop`.
    under: String,
}

#[derive(Deserialize)]
struct Pull {
    number: u64,
    title: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    user: Option<User>,
    head: Branch,
    base: Branch,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    merged: bool,
    #[serde(default)]
    merged_at: Option<String>,
    #[serde(default)]
    mergeable: Option<bool>,
    #[serde(default)]
    mergeable_state: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
}

#[derive(Deserialize)]
struct User {
    #[serde(default)]
    login: String,
}

#[derive(Deserialize)]
struct Branch {
    #[serde(rename = "ref")]
    name: String,
    #[serde(default)]
    sha: String,
    /// None when the copy it came from was deleted.
    #[serde(default)]
    repo: Option<Place>,
}

#[derive(Deserialize)]
struct Place {
    #[serde(default)]
    full_name: String,
}

#[derive(Deserialize)]
struct OneFile {
    filename: String,
    #[serde(default)]
    previous_filename: Option<String>,
    status: String,
    #[serde(default)]
    patch: Option<String>,
}

#[derive(Deserialize)]
struct Words {
    id: u64,
    #[serde(default)]
    user: Option<User>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    /// Those of a comment on a line.
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    side: Option<String>,
    #[serde(default)]
    line: Option<u32>,
    #[serde(default)]
    original_line: Option<u32>,
    #[serde(default)]
    in_reply_to_id: Option<u64>,
    /// Those of Gitea.
    #[serde(default)]
    position: Option<u32>,
    #[serde(default)]
    original_position: Option<u32>,
    #[serde(default)]
    resolver: Option<User>,
}

#[derive(Deserialize)]
struct Review {
    id: u64,
    #[serde(default)]
    user: Option<User>,
    #[serde(default)]
    body: Option<String>,
    state: String,
    #[serde(default)]
    submitted_at: Option<String>,
    /// Gitea says how many comments it has.
    #[serde(default)]
    comments_count: Option<u64>,
    /// Gitea: it was given before other commits came, or taken back.
    #[serde(default)]
    dismissed: bool,
}

fn login(user: Option<User>) -> String {
    user.map(|user| user.login).unwrap_or_default()
}

impl GitHub {
    pub(super) fn new(kind: Kind, api: Api, address: &Address, path: &str) -> GitHub {
        let parts: Vec<String> = path.split('/').map(encode).collect();
        GitHub {
            kind,
            api,
            address: address.clone(),
            path: path.to_owned(),
            under: format!("/repos/{}", parts.join("/")),
        }
    }

    fn is_gitea(&self) -> bool {
        self.kind != Kind::GitHub
    }

    /// The right it takes to look, then to change something.
    fn rights(&self) -> (&'static str, &'static str) {
        match self.kind {
            Kind::GitHub => ("Pull requests: Read-only", "Pull requests: Read and write"),
            _ => ("read:repository", "write:repository"),
        }
    }

    /// The same for the words about all of it: Gitea keeps them with those of
    /// its issues.
    fn rights_of_words(&self) -> (&'static str, &'static str) {
        match self.kind {
            Kind::GitHub => self.rights(),
            _ => ("read:issue", "write:issue"),
        }
    }

    fn list<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<Vec<T>, Fault> {
        let most = match self.is_gitea() {
            true => "limit=50",
            false => "per_page=100",
        };
        let needs = match path.starts_with("/issues/") {
            true => self.rights_of_words().0,
            false => self.rights().0,
        };
        let path = format!("{}{path}?{most}", self.under);
        self.api.get(&path, Some(needs))?.read()
    }

    fn one(&self, number: u64) -> String {
        format!("{}/pulls/{number}", self.under)
    }

    fn request(&self, pull: Pull) -> Request {
        let elsewhere = match &pull.head.repo {
            Some(repo) => {
                let same = repo.full_name.eq_ignore_ascii_case(&self.path);
                let owner = repo.full_name.split('/').next().unwrap_or_default();
                (!same && !owner.is_empty()).then(|| owner.to_owned())
            }
            None => None,
        };
        let from = match elsewhere {
            Some(owner) => format!("{owner}:{}", pull.head.name),
            None => pull.head.name,
        };
        let standing = match (pull.state.as_str(), pull.draft) {
            _ if pull.merged || pull.merged_at.is_some() => Standing::Merged,
            ("open", true) => Standing::Draft,
            ("open", false) => Standing::Open,
            _ => Standing::Closed,
        };
        let ready = match (pull.mergeable, pull.mergeable_state.as_deref()) {
            (_, Some("dirty")) => Ready::Conflict,
            (_, Some("blocked" | "behind" | "draft")) => Ready::Held,
            (Some(true), _) => Ready::Yes,
            // Gitea has one word for a conflict and for what holds it.
            (Some(false), _) if self.is_gitea() => Ready::Held,
            (Some(false), _) => Ready::Conflict,
            _ => Ready::Unsaid,
        };
        Request {
            number: pull.number,
            title: pull.title,
            body: pull.body.unwrap_or_default(),
            author: login(pull.user),
            from,
            into: pull.base.name,
            sha: pull.head.sha,
            standing,
            ready,
            page: page(&self.address, pull.html_url),
            at: when(pull.updated_at.as_deref()).unwrap_or(0),
        }
    }

    /// The files of a pull request, and whether some are missing.
    fn files(&self, number: u64) -> Result<(Vec<FilePatch>, bool), Fault> {
        let read = Some(self.rights().0);
        if self.is_gitea() {
            let answer = self.api.get(&format!("{}.diff", self.one(number)), read)?;
            let text = String::from_utf8_lossy(&answer.body);
            return Ok(read_patches(&text, MOST_FILES));
        }
        let mut files = Vec::new();
        let mut more = true;
        let mut at = 1;
        while more && files.len() < MOST_FILES {
            let path = format!("{}/files?per_page=100&page={at}", self.one(number));
            let answer = self.api.get(&path, read)?;
            more = answer.has_next();
            let these: Vec<OneFile> = answer.read()?;
            files.extend(these.into_iter().map(OneFile::read));
            at += 1;
        }
        Ok((files, more))
    }

    /// What was said on the lines.
    fn on_lines(&self, number: u64, reviews: &[Review]) -> Result<Vec<Comment>, Fault> {
        if !self.is_gitea() {
            let words: Vec<Words> = self.list(&format!("/pulls/{number}/comments"))?;
            return Ok(words.into_iter().map(Words::on_a_line).collect());
        }
        let mut all = Vec::new();
        let sent = reviews.iter().filter(|r| r.state != "PENDING");
        for review in sent.filter(|r| r.comments_count != Some(0)) {
            let path = format!("/pulls/{number}/reviews/{}/comments", review.id);
            let words: Vec<Words> = self.list(&path)?;
            all.extend(words.into_iter().map(Words::on_a_line_of_gitea));
        }
        Ok(all)
    }

    /// Sends a review: what the person thinks, and what they say of a line.
    fn review(
        &self,
        request: &Request,
        event: &str,
        text: &str,
        comments: Value,
    ) -> Result<(), Fault> {
        let mut what = json!({"commit_id": request.sha, "event": event, "body": text});
        if !comments.is_null() {
            what["comments"] = comments;
        }
        let path = format!("{}/reviews", self.one(request.number));
        let done = self.api.make(&path, &what, Some(self.rights().1));
        done.map(|_| ())
    }
}

impl OneFile {
    fn read(self) -> FilePatch {
        let what = match self.status.as_str() {
            "added" | "copied" => What::Added,
            "removed" => What::Removed,
            "renamed" => What::Moved,
            _ => What::Changed,
        };
        FilePatch {
            before: self
                .previous_filename
                .unwrap_or_else(|| self.filename.clone()),
            path: self.filename,
            what,
            hunks: patch::hunks(&self.patch.unwrap_or_default()),
        }
    }
}

impl Words {
    /// A comment that is about no line.
    fn alone(self) -> Comment {
        Comment {
            thread: None,
            at: when(self.created_at.as_deref()).unwrap_or(0),
            author: login(self.user),
            text: self.body.unwrap_or_default(),
            line: None,
            outdated: false,
            settled: None,
        }
    }

    fn on_a_line(self) -> Comment {
        let thread = self.in_reply_to_id.unwrap_or(self.id).to_string();
        let number = self.line.or(self.original_line).filter(|n| *n > 0);
        let is_old = self.side.as_deref() == Some("LEFT");
        let outdated = self.line.is_none();
        let line = self.path.clone().zip(number).map(|(path, number)| Line {
            before: path.clone(),
            path,
            old: is_old.then_some(number),
            new: (!is_old).then_some(number),
        });
        Comment {
            thread: Some(thread),
            line,
            outdated,
            ..self.alone()
        }
    }

    /// Gitea makes a talk of what is said on the same line of a file.
    fn on_a_line_of_gitea(self) -> Comment {
        let some = |n: Option<u32>| n.filter(|n| *n > 0);
        let (new, old) = (some(self.position), some(self.original_position));
        let line = self.path.clone().map(|path| Line {
            before: path.clone(),
            path,
            old: old.filter(|_| new.is_none()),
            new,
        });
        let settled = self.resolver.is_some();
        Comment {
            thread: line.as_ref().map(talk_of),
            line,
            settled: Some(settled),
            ..self.alone()
        }
    }
}

/// The name VYRON gives to the talk of a line, on Gitea, that has none.
fn talk_of(line: &Line) -> String {
    let at = |n: Option<u32>| n.map_or_else(String::new, |n| n.to_string());
    format!("{}:{}:{}", line.path, at(line.old), at(line.new))
}

/// The comment of a line, as a review of Gitea has it.
fn on(line: &Line, text: &str) -> Value {
    json!([{
        "path": line.path,
        "body": text,
        "new_position": line.new.unwrap_or(0),
        "old_position": if line.new.is_some() { 0 } else { line.old.unwrap_or(0) },
    }])
}

/// The last word of each, in the order they came: a comment says neither yes
/// nor no.
fn last_words(reviews: &[Review]) -> Vec<Said> {
    let mut all: Vec<Said> = Vec::new();
    for review in reviews {
        let who = review.user.as_ref().map_or("", |user| user.login.as_str());
        let verdict = match review.state.as_str() {
            _ if review.dismissed => None,
            "APPROVED" => Some(Verdict::Approve),
            // GitHub, then Gitea.
            "CHANGES_REQUESTED" | "REQUEST_CHANGES" => Some(Verdict::Change),
            "DISMISSED" => None,
            _ => continue,
        };
        all.retain(|said| said.who != who);
        all.extend(verdict.map(|verdict| Said {
            who: who.to_owned(),
            verdict,
        }));
    }
    all
}

impl Reviews for GitHub {
    fn open(&self) -> Result<Vec<Request>, Fault> {
        let how = match self.is_gitea() {
            true => format!("sort=recentupdate&limit={MOST}"),
            false => format!("sort=updated&direction=desc&per_page={MOST}"),
        };
        let path = format!("{}/pulls?state=open&{how}", self.under);
        let pulls: Vec<Pull> = self.api.get(&path, Some(self.rights().0))?.read()?;
        let mut all: Vec<Request> = pulls.into_iter().map(|pull| self.request(pull)).collect();
        all.sort_by_key(|request| -request.at);
        Ok(all)
    }

    fn look(&self, number: u64) -> Result<Whole, Fault> {
        let read = Some(self.rights().0);
        let pull: Pull = self.api.get(&self.one(number), read)?.read()?;
        let request = self.request(pull);
        let (files, cut) = self.files(number)?;
        let reviews: Vec<Review> = self.list(&format!("/pulls/{number}/reviews"))?;
        let alone: Vec<Words> = self.list(&format!("/issues/{number}/comments"))?;
        let mut comments = self.on_lines(number, &reviews)?;
        comments.extend(alone.into_iter().map(Words::alone));
        let verdicts = last_words(&reviews);
        // What the person has not sent yet is not said.
        let sent = reviews.into_iter().filter(|r| r.state != "PENDING");
        comments.extend(sent.filter_map(|review| {
            let text = review.body.filter(|text| !text.trim().is_empty())?;
            Some(Comment {
                thread: None,
                author: login(review.user),
                text,
                at: when(review.submitted_at.as_deref()).unwrap_or(0),
                line: None,
                outdated: false,
                settled: None,
            })
        }));
        Ok(Whole {
            request,
            files,
            cut,
            comments: in_order(comments),
            verdicts,
        })
    }

    fn base(&self) -> Result<String, Fault> {
        #[derive(Deserialize)]
        struct Project {
            default_branch: String,
        }
        let project: Project = self.api.get(&self.under, Some(self.rights().0))?.read()?;
        Ok(project.default_branch)
    }

    fn verdicts(&self) -> &'static [Verdict] {
        &[Verdict::Approve, Verdict::Change, Verdict::Comment]
    }

    fn reference(&self, number: u64) -> String {
        format!("refs/pull/{number}/head")
    }

    fn comment(&self, request: &Request, line: Option<&Line>, text: &str) -> Result<(), Fault> {
        let write = Some(self.rights().1);
        let Some(line) = line else {
            let path = format!("{}/issues/{}/comments", self.under, request.number);
            let write = Some(self.rights_of_words().1);
            return self
                .api
                .make(&path, &json!({"body": text}), write)
                .map(|_| ());
        };
        if self.is_gitea() {
            return self.review(request, "COMMENT", "", on(line, text));
        }
        let (side, number) = match line.new {
            Some(number) => ("RIGHT", number),
            None => ("LEFT", line.old.unwrap_or(1)),
        };
        let what = json!({
            "body": text, "commit_id": request.sha, "path": line.path,
            "side": side, "line": number,
        });
        let path = format!("{}/comments", self.one(request.number));
        self.api.make(&path, &what, write).map(|_| ())
    }

    fn answer(&self, request: &Request, to: &Comment, text: &str) -> Result<(), Fault> {
        let (Some(thread), Some(line)) = (&to.thread, &to.line) else {
            return self.comment(request, None, text);
        };
        if self.is_gitea() {
            return self.comment(request, Some(line), text);
        }
        // The number was read as one: nothing else goes in the address.
        let first: u64 = thread.parse().map_err(|_| Fault::Unreadable)?;
        let path = format!("{}/comments/{first}/replies", self.one(request.number));
        let write = Some(self.rights().1);
        self.api
            .make(&path, &json!({"body": text}), write)
            .map(|_| ())
    }

    fn judge(&self, request: &Request, verdict: Verdict, text: &str) -> Result<(), Fault> {
        let event = match (verdict, self.is_gitea()) {
            (Verdict::Approve, false) => "APPROVE",
            (Verdict::Approve, true) => "APPROVED",
            (Verdict::Change, _) => "REQUEST_CHANGES",
            (Verdict::Comment, _) => "COMMENT",
        };
        self.review(request, event, text, Value::Null)
    }

    fn make(&self, new: New) -> Result<Request, Fault> {
        let mut what = json!({
            "title": new.title, "body": new.body, "head": new.from, "base": new.into,
        });
        match (new.draft, self.is_gitea()) {
            // Gitea reads it in the title.
            (true, true) => what["title"] = json!(format!("WIP: {}", new.title)),
            (draft, false) => what["draft"] = json!(draft),
            (false, true) => {}
        }
        let path = format!("{}/pulls", self.under);
        let pull: Pull = self.api.make(&path, &what, Some(self.rights().1))?.read()?;
        Ok(self.request(pull))
    }

    fn merge(&self, request: &Request, way: Way) -> Result<(), Fault> {
        let way = match way {
            Way::Merge => "merge",
            Way::Squash => "squash",
        };
        let path = format!("{}/merge", self.one(request.number));
        let write = Some(self.rights().1);
        match self.is_gitea() {
            true => {
                let what = json!({
                    // The name of before Gitea 29, that Forgejo has, and the
                    // one of now.
                    "Do": way, "do": way, "head_commit_id": request.sha,
                });
                self.api.tell(Verb::Post, &path, &what, write)
            }
            false => {
                let what = json!({"merge_method": way, "sha": request.sha});
                self.api.tell(Verb::Put, &path, &what, write)
            }
        }
    }
}
