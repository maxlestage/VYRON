//! The projects of an account, the same whatever the server.

use crate::http::{Answer, encode};
use crate::{Address, Fault};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The last page asked for: beyond, the person searches. It also ends a list
/// that a server would say endless.
const MAX_PAGE: u32 = 500;

/// The longest path of a project believed.
const MAX_PATH: usize = 1024;

/// The longest name or description kept, in characters.
const MAX_TEXT: usize = 300;

/// The longest search sent, in characters.
const MAX_FIND: usize = 200;

/// The most pages one search reads before it gives what it has: from five
/// hundred to a thousand projects, by the server.
const PAGES_A_SEARCH: u32 = 10;

/// How many projects found are enough for one answer.
const ENOUGH: usize = 20;

/// Who sees a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Everyone.
    Public,
    /// The members of the server or of the company.
    Internal,
    /// Those who were invited.
    Private,
}

/// What the account finds in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Files {
    /// Its files, or the server says nothing that denies it.
    Here,
    /// Nothing: no file was added yet.
    Empty,
    /// The account sees the project, and not its files.
    Closed,
}

/// A project of an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// Its path on the server: `owner/name`, or `group/subgroup/name`.
    pub path: String,
    /// Its name, as people wrote it.
    pub name: String,
    /// What it is.
    pub description: Option<String>,
    /// Who sees it.
    pub visibility: Visibility,
    /// It is kept to be read: nothing can be published on it.
    pub archived: bool,
    /// Its main branch; none when the server does not name it.
    pub branch: Option<String>,
    /// What the account finds in it.
    pub files: Files,
    /// When it last changed, in seconds since 1970.
    pub updated: Option<i64>,
    /// Its page.
    pub web: String,
    /// The address Git takes. Like the page, it is made from the address of
    /// the server: an answer cannot send the token of Git elsewhere.
    pub clone: String,
    /// Where words are looked for, in small letters.
    searched: String,
}

/// Where a list goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor(u32);

/// A part of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The projects. There may be none even if the list goes on: the words
    /// searched were not in this part.
    pub projects: Vec<Project>,
    /// What to ask for the rest; none at the end.
    pub next: Option<Cursor>,
    /// Some projects are missing: the server hides them from this token, or
    /// what it says of them cannot be read.
    pub incomplete: bool,
    /// Why a search ended before it had read enough: what it found is here,
    /// and `next` is the page that was refused.
    pub stopped: Option<Fault>,
}

/// What a server says of a project, before it is checked.
pub(crate) struct Raw {
    pub(crate) path: String,
    pub(crate) name: Option<String>,
    /// The names of its groups, when they are not those of its path. They
    /// are searched, not shown.
    pub(crate) groups: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) visibility: Visibility,
    pub(crate) archived: bool,
    pub(crate) branch: Option<String>,
    pub(crate) files: Files,
    pub(crate) updated: Option<String>,
}

impl Page {
    /// The page of these entries, `number`th of the list, with only the
    /// projects that have the words.
    pub(crate) fn new<T: DeserializeOwned + Into<Raw>>(
        address: &Address,
        entries: Vec<Value>,
        answer: &Answer,
        number: u32,
        words: &Words,
    ) -> Page {
        let mut incomplete = false;
        let mut projects = Vec::new();
        for entry in entries {
            let raw: Option<Raw> = serde_json::from_value::<T>(entry).ok().map(T::into);
            let found = raw.as_ref().is_none_or(|raw| words.are_in(raw));
            if !found {
                continue;
            }
            match raw.and_then(|raw| Project::new(address, raw)) {
                Some(project) => projects.push(project),
                None => incomplete = true,
            }
        }
        let more = answer.has_next();
        Page {
            incomplete: incomplete || (more && number >= MAX_PAGE),
            next: (more && number < MAX_PAGE).then_some(Cursor(number + 1)),
            projects,
            stopped: None,
        }
    }
}

impl Cursor {
    /// The number of the page to ask: the first is 1.
    pub(crate) fn number(after: Option<Cursor>) -> u32 {
        after.map_or(1, |cursor| cursor.0)
    }
}

impl Project {
    /// Whether the project has all these words: those the search of
    /// [`crate::Forge::projects`] finds it with, and no others.
    pub fn has(&self, find: &str) -> bool {
        Words::new(find).are_within(&self.searched)
    }

    /// The project, unless its path cannot be one.
    fn new(address: &Address, raw: Raw) -> Option<Project> {
        let searched = searched(&raw);
        let path = raw.path;
        let parts: Vec<&str> = path.split('/').collect();
        let sound = |part: &&str| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && !part.contains(|c: char| c == '\\' || hidden(c))
        };
        if parts.len() < 2 || path.len() > MAX_PATH || !parts.iter().all(sound) {
            return None;
        }
        let encoded: Vec<String> = parts.iter().map(|part| encode(part)).collect();
        let web = format!("{}/{}", address.web(), encoded.join("/"));
        let name = raw.name.as_deref().and_then(text);
        let name = name.or_else(|| parts.last().map(|part| (*part).to_owned()))?;
        Some(Project {
            name,
            description: raw.description.as_deref().and_then(text),
            visibility: raw.visibility,
            archived: raw.archived,
            branch: raw
                .branch
                .filter(|branch| !branch.is_empty() && !branch.contains(hidden)),
            files: raw.files,
            updated: raw
                .updated
                .and_then(|date| date.parse::<jiff::Timestamp>().ok())
                .map(jiff::Timestamp::as_second),
            clone: format!("{web}.git"),
            web,
            path,
            searched,
        })
    }
}

/// A character that is not seen, or that turns the text around it: a name
/// could pass for another with it.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// A text to show on one line; none when nothing is left of it.
pub(crate) fn text(said: &str) -> Option<String> {
    let line: String = said
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !hidden(*c))
        .take(MAX_TEXT)
        .collect();
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// The words a person searches, on one line and not too long.
pub(crate) fn words(find: &str) -> String {
    let words: Vec<&str> = find.split_whitespace().collect();
    words.join(" ").chars().take(MAX_FIND).collect()
}

/// The words of a search. They are looked for here, in what the server lists:
/// each server searches in its own way, and leaves projects out without
/// saying it.
pub(crate) struct Words(Vec<String>);

impl Words {
    /// The words of this search, in small letters.
    pub(crate) fn new(find: &str) -> Words {
        let find = words(find).to_lowercase();
        Words(find.split_whitespace().map(str::to_owned).collect())
    }

    /// The words, one by one.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    /// Whether all of them are in what is said of a project.
    fn are_in(&self, raw: &Raw) -> bool {
        self.0.is_empty() || self.are_within(&searched(raw))
    }

    /// Whether all of them are in this text, that [`searched`] gave.
    fn are_within(&self, searched: &str) -> bool {
        self.iter().all(|word| searched.contains(word))
    }

    /// Reads the list with `page`, that gives the page of this number, until
    /// enough projects have the words, or `go_on` says no. Without words, one
    /// page is given.
    pub(crate) fn search(
        &self,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
        page: impl Fn(u32) -> Result<Page, Fault>,
    ) -> Result<Page, Fault> {
        let mut found = page(Cursor::number(after))?;
        if self.0.is_empty() {
            return Ok(found);
        }
        for _ in 1..PAGES_A_SEARCH {
            let Some(next) = found.next.filter(|_| found.projects.len() < ENOUGH) else {
                break;
            };
            if !go_on() {
                break;
            }
            let more = match page(Cursor::number(Some(next))) {
                Ok(more) => more,
                // What was found is shown; the rest is still to be asked.
                Err(fault) if !found.projects.is_empty() => {
                    found.stopped = Some(fault);
                    break;
                }
                Err(fault) => return Err(fault),
            };
            found.projects.extend(more.projects);
            found.next = more.next;
            found.incomplete |= more.incomplete;
        }
        Ok(found)
    }
}

/// All that is said of a project, in small letters, for its words to be
/// looked for.
fn searched(raw: &Raw) -> String {
    let said = [&raw.name, &raw.groups, &raw.description];
    let mut whole = raw.path.to_lowercase();
    for text in said.into_iter().flatten() {
        whole.push('\n');
        whole.push_str(&text.to_lowercase());
    }
    whole
}

/// The entries of an answer that is a list.
pub(crate) fn entries(answer: &Answer) -> Result<Vec<Value>, Fault> {
    answer.read()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(path: &str, name: &str) -> Option<Project> {
        Project::new(
            &Address::parse("https://example.com/git").unwrap(),
            Raw {
                path: path.to_owned(),
                name: Some(name.to_owned()),
                groups: None,
                description: Some(" two\r\nlines ".to_owned()),
                visibility: Visibility::Private,
                archived: false,
                branch: Some(String::new()),
                files: Files::Here,
                updated: Some("2026-12-01T08:00:00+01:00".to_owned()),
            },
        )
    }

    #[test]
    fn a_project_stays_on_its_server_whatever_its_path() {
        let got = project("équipe/sous groupe/app?x#y", "App").unwrap();
        assert_eq!(
            got.clone,
            "https://example.com/git/%C3%A9quipe/sous%20groupe/app%3Fx%23y.git"
        );
        assert_eq!(got.description.as_deref(), Some("two  lines"));
        assert_eq!(got.branch, None);
        assert_eq!(got.updated, Some(1_796_108_400));
        for wrong in [
            "app",
            "",
            "nora/",
            "/nora/app",
            "nora/../admin",
            "nora/a\\b",
            "nora/a\nb",
            "nora/\u{202E}gpj",
        ] {
            assert_eq!(project(wrong, "App"), None, "{wrong}");
        }
        assert_eq!(project(&format!("a/{}", "b".repeat(2000)), "App"), None);
    }

    #[test]
    fn all_the_words_are_looked_for_wherever_a_project_says_them() {
        let raw = Raw {
            path: "eq-1/app".to_owned(),
            name: Some("Éditeur".to_owned()),
            groups: Some("Équipe Cartes / Éditeur".to_owned()),
            description: Some("Draws, quickly".to_owned()),
            visibility: Visibility::Private,
            archived: false,
            branch: None,
            files: Files::Here,
            updated: None,
        };
        for (find, found) in [
            ("", true),
            ("ÉDITEUR", true),
            ("cartes", true),
            ("draws, eq-1", true),
            // A letter or two, and words in another order.
            ("ly pp", true),
            ("app maps", false),
        ] {
            assert_eq!(Words::new(find).are_in(&raw), found, "{find}");
        }
    }

    #[test]
    fn a_name_is_shown_as_it_is_and_no_longer_than_needed() {
        assert_eq!(project("nora/app", "\u{202E}\n").unwrap().name, "app");
        assert_eq!(project("nora/app", "A\u{202E}b").unwrap().name, "Ab");
        let long = project("nora/app", &"é".repeat(5000)).unwrap();
        assert_eq!(long.name.chars().count(), MAX_TEXT);
        assert_eq!(words("  maps \t of  Lyon "), "maps of Lyon");
    }
}
