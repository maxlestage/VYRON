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
    /// Nobody can open it for now: it is disabled on its site, or being
    /// repaired there. No right would change it.
    Disabled,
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
pub struct Cursor {
    /// Which list, for a site that has several; else the only one. Where the
    /// projects are counted, how many pages were read.
    pub(crate) part: u32,
    /// The page of it: the first is 1. Where the projects are counted and
    /// not the pages, the first project of the page, from 1 too.
    pub(crate) at: u32,
}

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
    /// Where it is on the server; none when its path says it.
    pub(crate) place: Option<Place>,
}

/// Where a project is on a server that does not put it at its path. Each is
/// a list of the parts of an address, as they are read: they are checked and
/// written for an address by [`Project::new`], after that of the server. An
/// address written in an answer is not one.
pub(crate) struct Place {
    /// Its page.
    pub(crate) web: Vec<String>,
    /// What Git takes, its ending too.
    pub(crate) clone: Vec<String>,
}

impl Page {
    /// The page of these entries, with only the projects that have the
    /// words. `next` is where the list goes on.
    pub(crate) fn new<T: DeserializeOwned + Into<Raw>>(
        address: &Address,
        entries: Vec<Value>,
        next: Option<Cursor>,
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
        Page {
            incomplete,
            next,
            projects,
            stopped: None,
        }
    }

    /// The same, of an answer that says in its headers whether a page
    /// follows the one `at` this place.
    pub(crate) fn numbered<T: DeserializeOwned + Into<Raw>>(
        address: &Address,
        entries: Vec<Value>,
        answer: &Answer,
        at: Cursor,
        words: &Words,
    ) -> Page {
        let more = answer.has_next();
        let next = at.following().filter(|_| more);
        let mut page = Page::new::<T>(address, entries, next, words);
        page.incomplete |= more && next.is_none();
        page
    }
}

impl Cursor {
    /// The start of the list.
    pub(crate) const START: Cursor = Cursor { part: 0, at: 1 };

    /// The page that follows; none after the last one asked for.
    pub(crate) fn following(self) -> Option<Cursor> {
        (self.at < MAX_PAGE).then_some(Cursor {
            at: self.at + 1,
            ..self
        })
    }

    /// How many entries come before this page, where they are counted.
    pub(crate) fn start(self) -> u32 {
        self.at.saturating_sub(1)
    }

    /// The page that starts after so many entries, where they are counted;
    /// none when it is not further than this one, or after the last page
    /// asked for.
    pub(crate) fn starting(self, start: u32) -> Option<Cursor> {
        let further = start > self.start() && self.part + 1 < MAX_PAGE;
        further.then_some(Cursor {
            part: self.part + 1,
            at: start.saturating_add(1),
        })
    }

    /// How many entries come before this page, with `each` on a page.
    pub(crate) fn passed(self, each: usize) -> usize {
        let pages = usize::try_from(self.at.saturating_sub(1)).unwrap_or(usize::MAX);
        pages.saturating_mul(each)
    }
}

impl Project {
    /// Whether the project has all these words: those the search of
    /// [`crate::Forge::projects`] finds it with, and no others.
    pub fn has(&self, find: &str) -> bool {
        Words::new(find).are_of(self)
    }

    /// The project, unless its path cannot be one.
    fn new(address: &Address, raw: Raw) -> Option<Project> {
        let searched = searched(&raw);
        let path = raw.path;
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() < 2 || path.len() > MAX_PATH || !parts.iter().all(|part| is_sound(part)) {
            return None;
        }
        let (web, clone) = match &raw.place {
            Some(place) => (under(address, &place.web)?, under(address, &place.clone)?),
            None => {
                let web = under(address, &parts)?;
                let clone = format!("{web}.git");
                (web, clone)
            }
        };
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
            web,
            clone,
            path,
            searched,
        })
    }
}

/// Whether a part of a path is one, and leads nowhere else.
pub(crate) fn is_sound(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && !part.contains(|c: char| matches!(c, '/' | '\\') || hidden(c))
}

/// The address of these parts, on this server; none when one is not sound.
fn under(address: &Address, parts: &[impl AsRef<str>]) -> Option<String> {
    let mut out = address.web();
    for part in parts.iter().map(AsRef::as_ref) {
        if !is_sound(part) {
            return None;
        }
        out.push('/');
        out.push_str(&encode(part));
    }
    (!parts.is_empty()).then_some(out)
}

/// A character that is not seen, or that turns the text around it: a name
/// could pass for another with it.
pub(crate) fn hidden(c: char) -> bool {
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
pub(crate) struct Words {
    /// In small letters: a server is told them so.
    small: Vec<String>,
    /// Written [`plain`]ly: they are looked for here so. A server may tell
    /// `é` from `e`, and find nothing for a word without its accent.
    plain: Vec<String>,
}

impl Words {
    /// The words of this search.
    pub(crate) fn new(find: &str) -> Words {
        let find = words(find).to_lowercase();
        let small: Vec<_> = find.split_whitespace().map(str::to_owned).collect();
        let plain = small.iter().map(|word| plain(word)).collect();
        Words { small, plain }
    }

    /// The words, one by one, in small letters and with their accents.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> {
        self.small.iter().map(String::as_str)
    }

    /// Whether all of them are in what is said of a project.
    fn are_in(&self, raw: &Raw) -> bool {
        self.small.is_empty() || self.are_within(&searched(raw))
    }

    /// Whether the project has all of them.
    pub(crate) fn are_of(&self, project: &Project) -> bool {
        self.are_within(&project.searched)
    }

    /// Whether all of them are in this text, that [`searched`] gave.
    fn are_within(&self, searched: &str) -> bool {
        self.plain.iter().all(|word| searched.contains(word))
    }

    /// Reads the list with `page`, that gives the page at this place, until
    /// enough projects have the words, or `go_on` says no. Without words, one
    /// page is given.
    pub(crate) fn search(
        &self,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
        page: impl Fn(Cursor) -> Result<Page, Fault>,
    ) -> Result<Page, Fault> {
        self.gather(0, after, go_on, page)
    }

    /// The same, for a site whose list can have pages with nothing: without
    /// words, it goes on until there are `least` projects.
    pub(crate) fn gather(
        &self,
        least: usize,
        after: Option<Cursor>,
        go_on: &dyn Fn() -> bool,
        page: impl Fn(Cursor) -> Result<Page, Fault>,
    ) -> Result<Page, Fault> {
        let enough = if self.small.is_empty() { least } else { ENOUGH };
        let mut found = page(after.unwrap_or(Cursor::START))?;
        for _ in 1..PAGES_A_SEARCH {
            let Some(next) = found.next.filter(|_| found.projects.len() < enough) else {
                break;
            };
            if !go_on() {
                break;
            }
            let more = match page(next) {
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

/// The text in small letters and without the accents of the languages of
/// Europe's west: `equipe` finds `Équipe`, and `é` comes with `e` in a list.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            // An accent written apart from its letter, as macOS does.
            '\u{300}'..='\u{36f}' => continue,
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
            'ç' => "c",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ý' | 'ÿ' => "y",
            'æ' => "ae",
            'œ' => "oe",
            'ß' => "ss",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(plain);
    }
    out
}

/// All that is said of a project, written [`plain`]ly, for its words to be
/// looked for.
fn searched(raw: &Raw) -> String {
    let said = [&raw.name, &raw.groups, &raw.description];
    let mut whole = plain(&raw.path);
    for text in said.into_iter().flatten() {
        whole.push('\n');
        whole.push_str(&plain(text));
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

    #[test]
    fn accents_and_capitals_do_not_count() {
        let text = "ÉQUIPE Œuvre Straße niño e\u{301}te\u{301} Ελλάδα";
        assert_eq!(plain(text), "equipe oeuvre strasse nino ete ελλάδα");
        let project = project("Équipe web/Réservation", "Réservation").unwrap();
        for find in ["equipe", "ÉQUIPE reserv", "équipe", "e\u{301}quipe"] {
            assert!(project.has(find), "{find}");
        }
        assert!(!project.has("equipes"));
        // A server is told the accents.
        assert_eq!(Words::new("RÉSEAU ete").iter().next(), Some("réseau"));
    }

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
                place: None,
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
    fn a_project_elsewhere_than_its_path_stays_on_its_server_too() {
        let placed = |web: &[&str], clone: &[&str]| {
            let said = |parts: &[&str]| parts.iter().map(|&p| p.to_owned()).collect();
            let raw = Raw {
                path: "Équipe web/mon app".to_owned(),
                name: None,
                groups: None,
                description: None,
                visibility: Visibility::Private,
                archived: false,
                branch: None,
                files: Files::Here,
                updated: None,
                place: Some(Place {
                    web: said(web),
                    clone: said(clone),
                }),
            };
            Project::new(&Address::parse("https://example.com/nora").unwrap(), raw)
        };
        let got = placed(
            &["Équipe web", "_git", "mon app"],
            &["scm", "KEY", "app.git"],
        )
        .unwrap();
        assert_eq!(
            got.web,
            "https://example.com/nora/%C3%89quipe%20web/_git/mon%20app"
        );
        assert_eq!(got.clone, "https://example.com/nora/scm/KEY/app.git");
        assert_eq!(
            (got.path.as_str(), got.name.as_str()),
            ("Équipe web/mon app", "mon app")
        );
        // An address of the answer, or a way out, is no part of one.
        for wrong in [
            "https://other.example.com/x",
            "a/b",
            "..",
            "",
            "a\\b",
            "a\nb",
        ] {
            assert_eq!(placed(&["a", wrong], &["a", "b"]), None, "{wrong}");
            assert_eq!(placed(&["a", "b"], &["a", wrong]), None, "{wrong}");
        }
        assert_eq!(placed(&[], &["a"]), None);
    }

    #[test]
    fn a_numbered_list_ends_somewhere() {
        assert_eq!(Cursor::START.following(), Some(Cursor { part: 0, at: 2 }));
        let last = Cursor {
            part: 3,
            at: MAX_PAGE,
        };
        assert_eq!(last.following(), None);
    }

    #[test]
    fn a_counted_list_ends_somewhere() {
        assert_eq!(Cursor::START.start(), 0);
        let second = Cursor::START.starting(25).unwrap();
        assert_eq!((second.part, second.start()), (1, 25));
        // One that stays where it is, or goes back.
        for start in [0, 7, 25] {
            assert_eq!(second.starting(start), None);
        }
        let last = Cursor {
            part: MAX_PAGE - 1,
            at: 1,
        };
        assert_eq!(last.starting(9), None);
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
            place: None,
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
