//! The agents that write what is no code: documents, and what a new version
//! of the project changes. What VYRON tells them first, and what it checks of
//! what they wrote.

use super::{Change, Proposed, Workspace, show};
use crate::cited::{Absent, cited};
use crate::verdict::{Documents, Release};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_filesystem::project::list_files;
use vyron_git::Repo;
use vyron_understand::change::is_document;
use vyron_understand::changelog::{self, Entry, Section};
use vyron_understand::release::Number;
use vyron_understand::versions::{holds_version, names_version, of_tag, version_in};

/// The most documents named at first.
const DOCUMENTS: usize = 60;

/// The most commits a new version is told of.
const COMMITS: usize = 500;

/// The most of them shown one by one.
const SHOWN: usize = 80;

/// The most files looked in for a version.
const VERSIONS: usize = 300;

/// The files a document in Markdown leads to by its links, as they are
/// written: not the addresses, nor the places in the document itself, nor
/// what is in a block of code.
fn links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced = !fenced;
        }
        if fenced {
            continue;
        }
        // One piece in two is code.
        for piece in line.split('`').step_by(2) {
            for (at, _) in piece.match_indices("](") {
                let target = piece[at + 2..].split([')', ' ']).next().unwrap_or_default();
                let target = target.trim_matches(['<', '>']);
                let target = target.split(['#', '?']).next().unwrap_or_default();
                let address = target.contains(':') || target.starts_with("//");
                if !target.is_empty() && !address && !out.iter().any(|seen| seen == target) {
                    out.push(target.replace("%20", " "));
                }
            }
        }
    }
    out
}

/// Where a link of this document leads, from the root of the project; none
/// when it leads out of it.
fn led_to(document: &str, target: &str) -> Option<String> {
    let mut place = match target.strip_prefix('/') {
        Some(_) => PathBuf::new(),
        None => Path::new(document).parent()?.to_path_buf(),
    };
    for part in Path::new(target.trim_start_matches('/')).components() {
        match part {
            Component::Normal(name) => place.push(name),
            Component::ParentDir if !place.pop() => return None,
            _ => {}
        }
    }
    Some(place.to_string_lossy().replace('\\', "/"))
}

/// A file that says a version: what it said before the mission, and what it
/// says now.
struct Said {
    path: String,
    line: usize,
    before: Option<String>,
    now: Option<String>,
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn newer(version: &str, than: &str) -> bool {
    match (Number::parse(version), Number::parse(than)) {
        (Some(new), Some(old)) => new.cmp(&old) == Ordering::Greater,
        _ => version != than,
    }
}

fn heading(section: Section) -> &'static str {
    match section {
        Section::Breaking => "Breaks what uses it",
        Section::Added => "Added",
        Section::Fixed => "Fixed",
        Section::Performance => "Faster",
        Section::Changed => "Changed",
        Section::Removed => "Taken out",
        Section::Security => "Security",
        Section::Deprecated => "To be taken out",
        Section::Documentation => "Documentation",
        Section::Dependencies => "Dependencies",
        Section::Maintenance => "Upkeep",
    }
}

impl Workspace {
    /// The files of the project with this quality, by path.
    fn those(&self, is: fn(&Path) -> bool, most: usize, cancel: &AtomicBool) -> Vec<String> {
        let (files, _) = list_files(&self.root, &self.exclude, cancel);
        let files = files.into_iter().filter(|file| is(file));
        let mut files: Vec<String> = files
            .map(|file| file.to_string_lossy().replace('\\', "/"))
            .filter(|file| crate::rule::may_read(crate::is_private(file)))
            .collect();
        // Those of the root first: they are of the whole project.
        files.sort_by_key(|file| (file.matches('/').count(), file.clone()));
        files.truncate(most);
        files
    }

    /// The documents there are, for the agent that writes some.
    pub(super) fn documents_told(&self, cancel: &AtomicBool) -> String {
        let all = self.those(is_document, usize::MAX, cancel);
        if all.is_empty() {
            return "The project has no document yet.\n".into();
        }
        let mut out = format!("Its documents: {}\n", all.len());
        for path in all.iter().take(DOCUMENTS) {
            out.push_str(&format!("- {}\n", show(path)));
        }
        if all.len() > DOCUMENTS {
            out.push_str(&format!("… and {} others\n", all.len() - DOCUMENTS));
        }
        out
    }

    /// What this change makes of its file, as text: none once it is deleted,
    /// or when it is private.
    fn after(&self, change: &Change) -> Option<String> {
        if !crate::rule::may_read(crate::is_private(&change.path)) {
            return None;
        }
        match &change.proposed {
            Some(Proposed::Bytes(bytes)) => Some(text_of(bytes)),
            Some(Proposed::Deleted) => None,
            None => std::fs::read(self.root.join(&change.path))
                .ok()
                .map(|bytes| text_of(&bytes)),
        }
    }

    /// Whether a place of the project is there, a file or a folder, here, only
    /// online, or proposed.
    fn is_there(&self, rel: &str) -> bool {
        let full = self.root.join(rel);
        let proposed = self.staged.as_ref();
        let proposed = proposed.is_some_and(|all| {
            let below = format!("{rel}/");
            let made = |(path, bytes): (&String, &Option<Vec<u8>>)| {
                bytes.is_some() && (path == rel || path.starts_with(&below))
            };
            all.iter().any(made)
        });
        proposed
            || self.exists(&full, rel)
            || self.not_here(&full, rel).is_some()
            || self.has_folder(&full)
    }

    /// What the documents of a mission are worth: what they name, and what
    /// they lead to. What was already wrong before is not of this mission.
    pub(super) fn documented(&self, changes: &[Change], cancel: &AtomicBool) -> Documents {
        let mut out = Documents::default();
        for change in changes {
            if !is_document(Path::new(&change.path)) {
                continue;
            }
            let Some(now) = self.after(change) else {
                continue;
            };
            out.files += 1;
            let before = change.before.as_deref().map(text_of).unwrap_or_default();
            let known = cited(&before);
            let new = cited(&now).into_iter().filter(|c| !known.contains(c));
            out.places += new.count();
            let old = self.not_there(&before, cancel);
            // A path can be said from the folder of the document.
            let near = |absent: &Absent| {
                matches!(absent, Absent::File(path)
                    if led_to(&change.path, path).is_some_and(|rel| self.is_there(&rel)))
            };
            let gone = self.not_there(&now, cancel).into_iter();
            let gone = gone.filter(|absent| !old.contains(absent) && !near(absent));
            for absent in gone {
                if !out.absent.contains(&absent) {
                    out.absent.push(absent);
                }
            }
            let old = links(&before);
            for link in links(&now).into_iter().filter(|link| !old.contains(link)) {
                let there = led_to(&change.path, &link).is_some_and(|rel| self.is_there(&rel));
                if !there {
                    out.links.push(format!("{} → {link}", change.path));
                }
            }
        }
        out
    }

    /// The last version of the project, by the tags of its history, and the
    /// commits since: none without a history.
    fn since_last(&self) -> Option<(Option<String>, Vec<Entry>)> {
        let repo = Repo::discover(self.reviewed_root())?;
        let tag = repo.tags().into_iter().find(|tag| of_tag(tag).is_some());
        let commits = repo.log_since(tag.as_deref(), COMMITS);
        Some((tag, commits.iter().map(changelog::entry).collect()))
    }

    /// What there is to say in a new version, for the agent that prepares it.
    pub(super) fn to_release(&self, cancel: &AtomicBool) -> String {
        let mut out = String::new();
        match self.since_last() {
            None => out.push_str("The project has no history in Git: nothing says what changed since its last version. Look in its changelog, and say what you could not know.\n"),
            Some((tag, entries)) => {
                out.push_str(&match &tag {
                    Some(tag) => format!("Its last version is {tag}. "),
                    None => "No tag of Git has the number of a version. ".to_owned(),
                });
                out.push_str(&format!("Commits since: {}\n", entries.len()));
                self.by_section(&entries, &mut out);
                if tag.is_some() && !entries.is_empty() {
                    let next = changelog::next_version(tag.as_deref(), &entries);
                    out.push_str(&format!(
                        "By what these commits say of themselves, the next one would be {next}.\n"
                    ));
                }
            }
        }
        let said = self.versions(&[], cancel);
        if !said.is_empty() {
            out.push_str("The files that say the version:\n");
        }
        for one in said {
            let now = one.now.unwrap_or_default();
            out.push_str(&format!("- {}:{} ({now})\n", show(&one.path), one.line));
        }
        out
    }

    fn by_section(&self, entries: &[Entry], out: &mut String) {
        let mut left = SHOWN;
        for section in Section::ALL {
            let mine = entries.iter().filter(|e| e.include && e.section == section);
            let mine: Vec<&Entry> = mine.take(left).collect();
            if mine.is_empty() {
                continue;
            }
            left -= mine.len();
            out.push_str(&format!("{}:\n", heading(section)));
            for entry in mine {
                let scope = entry.scope.as_deref();
                let scope = scope.map_or_else(String::new, |scope| format!("{scope}: "));
                out.push_str(&format!("- {} {scope}{}\n", entry.short, entry.text));
            }
        }
        let told = SHOWN - left;
        if told < entries.len() {
            out.push_str(&format!(
                "{} others: of upkeep, or past the {SHOWN} first.\n",
                entries.len() - told
            ));
        }
    }

    /// The files that say a version, those of the root first.
    fn versions(&self, changes: &[Change], cancel: &AtomicBool) -> Vec<Said> {
        let changed: BTreeMap<&str, &Change> =
            changes.iter().map(|c| (c.path.as_str(), c)).collect();
        let mut paths = self.those(holds_version, VERSIONS, cancel);
        // A file only proposed is not on the disk.
        let made = changed.keys().filter(|path| holds_version(Path::new(path)));
        let made: Vec<String> = made
            .filter(|path| !paths.iter().any(|known| known == *path))
            .map(|path| (*path).to_owned())
            .collect();
        paths.extend(made);
        let mut out = Vec::new();
        for path in paths {
            let change = changed.get(path.as_str());
            let now = match change {
                Some(change) => self.after(change),
                None => {
                    let read = self.resolve(&path);
                    let read = read.and_then(|(full, rel)| self.read_text(&full, &rel));
                    read.ok().map(|(text, ..)| text)
                }
            };
            let find = |text: &str| version_in(Path::new(&path), text);
            let now = now.as_deref().and_then(find);
            let before = match change {
                Some(change) => change.before.as_deref().and_then(|b| find(&text_of(b))),
                None => now.clone(),
            };
            let Some(line) = now.as_ref().or(before.as_ref()).map(|(line, _)| *line) else {
                continue;
            };
            out.push(Said {
                path,
                line,
                before: before.map(|(_, version)| version),
                now: now.map(|(_, version)| version),
            });
        }
        out
    }

    /// What a version that was prepared is worth: its number, the files left
    /// behind, and whether a document tells of it.
    pub(super) fn released(&self, changes: &[Change], cancel: &AtomicBool) -> Release {
        let said = self.versions(changes, cancel);
        let tag = self.since_last().and_then(|(tag, _)| tag);
        let tag = tag.as_deref().and_then(of_tag);
        let first = said.iter().find_map(|one| one.before.clone());
        let from = tag.or_else(|| first.clone());
        let documents = || {
            let documents = changes.iter().filter(|c| is_document(Path::new(&c.path)));
            documents.filter_map(|change| Some((change, self.after(change)?)))
        };
        let moved = said
            .iter()
            .find(|one| one.now.is_some() && one.now != one.before);
        let (old, to) = match (moved, said.is_empty()) {
            (Some(one), _) => (one.before.clone(), one.now.clone()),
            // The number was already changed: only the documents were left.
            (None, false) => (
                first.clone(),
                first.filter(|now| Some(now) != from.as_ref()),
            ),
            // No file says it: the title of the changelog does.
            (None, true) => (
                None,
                documents().find_map(|(change, now)| titled(change, &now)),
            ),
        };
        let behind = |one: &&Said| old.is_some() && one.before == old && one.now != to;
        let left = match to.is_some() {
            true => said
                .iter()
                .filter(behind)
                .map(|one| one.path.clone())
                .collect(),
            false => Vec::new(),
        };
        Release {
            told: to
                .as_deref()
                .is_some_and(|to| documents().any(|(_, now)| names_version(&now, to))),
            back: match (&from, &to) {
                (Some(from), Some(to)) => !newer(to, from),
                _ => false,
            },
            from,
            to,
            left,
        }
    }
}

/// The version a document has a new title for.
fn titled(change: &Change, now: &str) -> Option<String> {
    let before = change.before.as_deref().map(text_of).unwrap_or_default();
    let titles = now.lines().filter(|line| line.starts_with('#'));
    let mut found = titles.filter_map(|line| {
        let words = line.split(|c: char| c.is_whitespace() || "[](),:".contains(c));
        words.into_iter().find_map(of_tag)
    });
    found.find(|version| !names_version(&before, version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_leads_to_a_file() {
        let text = "See [a](a.md), [b](../src/b%20c.rs#L3) and [the site](https://example.com/x.md).\n[here](#top) `[no](no.md)`\n```\n[no](no.md)\n```\n[root](/README.md \"title\") ![i](<img/i.png>)\n";
        assert_eq!(
            links(text),
            ["a.md", "../src/b c.rs", "/README.md", "img/i.png"]
        );
        for (target, place) in [
            ("a.md", Some("docs/a.md")),
            ("../src/b.rs", Some("src/b.rs")),
            ("./x/../y.md", Some("docs/y.md")),
            ("/README.md", Some("README.md")),
            ("../../out.md", None),
        ] {
            assert_eq!(
                led_to("docs/guide.md", target).as_deref(),
                place,
                "{target}"
            );
        }
    }
}
