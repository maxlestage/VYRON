//! Project Memory: what the team keeps in mind about a project — notes,
//! decisions, warnings — written in `.vyron/memory.json`, at its root, to
//! be committed with the code and shared.
//!
//! An entry can be pinned to a line of a file. It keeps the text of that
//! line, so it finds it again when lines are added above it, in VYRON or
//! anywhere else.
//!
//! People talk about an entry in its replies, and settle it once it is done
//! with. What two of them wrote apart is put [together](Memory::together)
//! without a conflict to untangle: nothing written is lost.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use vyron_core::safe_file;
use vyron_filesystem::Door;

/// Where the memory of a project is, from its root.
pub const FILE: &str = ".vyron/memory.json";

/// The error of [`Memory::load`] for a file a newer VYRON wrote: this one
/// does not know all it holds, and must not write over it.
pub const NEWER: &str = "written by a newer VYRON";

/// The fields this VYRON does not know. Nothing is decided on them.
pub type Unknown = serde_json::Map<String, serde_json::Value>;

/// What an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Something worth knowing.
    #[default]
    Note,
    /// A choice that was made, and why.
    Decision,
    /// Something to be careful with.
    Warning,
}

impl Kind {
    /// Every kind, in the order they are shown.
    pub const ALL: [Kind; 3] = [Kind::Note, Kind::Decision, Kind::Warning];

    /// The name of the kind, in English, for the assistant.
    pub fn english(self) -> &'static str {
        match self {
            Kind::Note => "Note",
            Kind::Decision => "Decision",
            Kind::Warning => "Warning",
        }
    }
}

/// The line an entry is pinned to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    /// The file, from the root of the project, with `/`.
    pub file: String,
    /// Its line, from 1.
    pub line: usize,
    /// The text of the line, without the spaces around it: how the line is
    /// found again when it moves.
    #[serde(default)]
    pub code: String,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    pub rest: Unknown,
}

/// What someone answered to an entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// Its number, as that of an entry, and never the same as another of the
    /// memory.
    pub id: u64,
    /// What it says.
    pub text: String,
    /// Who wrote it. Nobody: the same entry as someone else wrote it
    /// meanwhile, kept so that nothing is lost.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// When it was written, in seconds since 1970.
    #[serde(default)]
    pub time: i64,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    pub rest: Unknown,
}

/// The end of an entry: nobody has to think of it any more.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    /// Who said so.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// When, in seconds since 1970.
    #[serde(default)]
    pub time: i64,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    pub rest: Unknown,
}

/// What makes an entry something to do. It is one of the others besides: a
/// VYRON that does not know it shows it as a note. Settled, it is done.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// Who does it, by the name they write under; empty: nobody said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    pub rest: Unknown,
}

/// A note, a decision or a warning.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Its number: the millisecond it was written, so that two people never
    /// give the same one.
    pub id: u64,
    /// What it is.
    #[serde(default)]
    pub kind: Kind,
    /// What it says, in a line.
    pub title: String,
    /// The rest, if there is more to say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    /// The line it is about, if it is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Pin>,
    /// Who wrote it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// When it was written, in seconds since 1970.
    #[serde(default)]
    pub time: i64,
    /// What was answered to it, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
    /// Whether it is something to do, and by whom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<Task>,
    /// Who settled it, once it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<Settled>,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    pub rest: Unknown,
}

impl Entry {
    /// Whether it says the same as another, wherever its line is.
    fn says_as(&self, other: &Entry) -> bool {
        let but_the_pin = Entry {
            pin: other.pin.clone(),
            ..self.clone()
        };
        but_the_pin == *other
    }

    /// Whether it is the same one, written once, whatever was answered to it
    /// since.
    fn is(&self, other: &Entry) -> bool {
        (self.id, self.time, &self.author, &self.title)
            == (other.id, other.time, &other.author, &other.title)
    }

    /// Takes what `mine` changed since `was`, and leaves the rest.
    fn follow(&mut self, was: &Entry, mine: &Entry) {
        fn take<T: PartialEq + Clone>(here: &mut T, was: &T, mine: &T) {
            if was != mine {
                here.clone_from(mine);
            }
        }
        take(&mut self.kind, &was.kind, &mine.kind);
        take(&mut self.title, &was.title, &mine.title);
        take(&mut self.body, &was.body, &mine.body);
        take(&mut self.pin, &was.pin, &mine.pin);
        take(&mut self.author, &was.author, &mine.author);
        take(&mut self.time, &was.time, &mine.time);
        take(&mut self.task, &was.task, &mine.task);
        take(&mut self.settled, &was.settled, &mine.settled);
        self.follow_replies(&was.replies, &mine.replies);
    }

    /// The same for its replies: those of each side stay.
    fn follow_replies(&mut self, was: &[Reply], mine: &[Reply]) {
        let of = |list: &[Reply], id: u64| list.iter().find(|r| r.id == id).cloned();
        self.replies
            .retain(|r| of(was, r.id).as_ref() != Some(r) || of(mine, r.id).is_some());
        for reply in mine {
            if of(was, reply.id).as_ref() == Some(reply) {
                continue;
            }
            match self.replies.iter_mut().find(|r| r.id == reply.id) {
                Some(there) => there.clone_from(reply),
                None => self.replies.push(reply.clone()),
            }
        }
        self.replies.sort_by_key(|r| r.id);
    }
}

fn first_version() -> u32 {
    1
}

/// What a question is about, to choose what the memory tells of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Focus {
    /// The files worked on, from the root with `/`: the one in view first,
    /// then the others open.
    pub files: Vec<String>,
    /// What is asked, and what goes with it: its words find the entries
    /// that speak of the same things, or name their file.
    pub words: String,
}

/// Words too common to tell what a text is about, in English, French and
/// Spanish.
const COMMON: &[&str] = &[
    "about", "after", "also", "avec", "before", "cette", "comme", "como", "dans", "does", "donc",
    "elle", "esta", "este", "from", "have", "into", "just", "mais", "make", "more", "must", "only",
    "para", "pero", "pour", "quoi", "sans", "should", "some", "sont", "than", "that", "their",
    "them", "then", "there", "they", "this", "todo", "tous", "tout", "very", "what", "when",
    "where", "which", "will", "with", "would", "your",
];

/// The words of a text that tell what it is about: four letters or more,
/// in lower case, without the most common.
fn words(text: &str) -> std::collections::HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .map(str::to_lowercase)
        .filter(|w| !COMMON.contains(&w.as_str()))
        .collect()
}

/// The replies of an entry a model is told, the last ones.
const TOLD_REPLIES: usize = 5;

/// An entry, as one line for a model.
fn line_of(e: &Entry) -> String {
    let kind = match &e.task {
        None => e.kind.english().to_owned(),
        Some(task) if task.who.is_empty() => "To do".to_owned(),
        Some(task) => format!("To do, by {}", task.who),
    };
    let mut line = format!("- {kind}: {}", e.title.trim());
    let body = e.body.split_whitespace().collect::<Vec<_>>().join(" ");
    if !body.is_empty() {
        line.push_str(" — ");
        line.push_str(&body);
    }
    if let Some(pin) = &e.pin {
        line.push_str(&format!(" ({}:{})", pin.file, pin.line));
    }
    // The last words are what was agreed on.
    for reply in &e.replies[e.replies.len().saturating_sub(TOLD_REPLIES)..] {
        let text = reply.text.split_whitespace().collect::<Vec<_>>().join(" ");
        line.push_str(&format!(" [{}: {text}]", reply.author));
    }
    line.push('\n');
    line
}

/// The memory of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// The version of the format.
    #[serde(default = "first_version")]
    pub version: u32,
    /// The entries, oldest first.
    #[serde(default)]
    pub entries: Vec<Entry>,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    pub rest: Unknown,
}

impl Default for Memory {
    fn default() -> Memory {
        Memory {
            version: first_version(),
            entries: Vec::new(),
            rest: Unknown::new(),
        }
    }
}

/// The file of the memory of a project.
pub fn path(root: &Path) -> PathBuf {
    root.join(FILE)
}

/// A file as the memory names it: from the root, with `/`. None outside the
/// project.
pub fn key(root: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Finds the line of a pin again, from 0, in a text of `count` lines: the
/// line it was at if its text is the same, else the nearest line with that
/// text. None when no line has it any more.
pub fn locate(pin: &Pin, count: usize, line: impl Fn(usize) -> String) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let at = pin.line.saturating_sub(1).min(count - 1);
    let wanted = pin.code.trim();
    if wanted.is_empty() {
        return Some(at);
    }
    let same = |i: usize| line(i).trim() == wanted;
    if same(at) {
        return Some(at);
    }
    for d in 1..count {
        if d <= at && same(at - d) {
            return Some(at - d);
        }
        if at + d < count && same(at + d) {
            return Some(at + d);
        }
        if d > at && at + d >= count {
            break;
        }
    }
    None
}

impl Memory {
    /// Reads the memory of a project; an empty one when it has none. An
    /// error when the file cannot be read: it is then never written over.
    pub fn load(root: &Path) -> Result<Memory, String> {
        match std::fs::read_to_string(path(root)) {
            Ok(text) => Memory::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Memory::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Reads the text of a memory; one without text is empty.
    pub fn parse(text: &str) -> Result<Memory, String> {
        if text.trim().is_empty() {
            return Ok(Memory::default());
        }
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if safe_file::is_newer(&value, first_version()) {
            return Err(NEWER.to_owned());
        }
        // Read again from the text: the error says where it is.
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    /// Writes it, indented, so that it reads well in a diff. A file that
    /// cannot be read, which Git may have just brought, is not written over:
    /// the error is `Unsupported` for one of a newer VYRON.
    pub fn save(&self, door: &mut Door, root: &Path) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        Memory::load(root).map_err(|e| match e == NEWER {
            true => Error::new(ErrorKind::Unsupported, e),
            false => Error::new(ErrorKind::InvalidData, e),
        })?;
        let text = self.text().map_err(std::io::Error::other)?;
        door.write(&path(root), text.as_bytes(), None)
    }

    /// The text of its file.
    pub fn text(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self).map(|text| text + "\n")
    }

    /// What was changed here since `read`, put on `now`: what the file holds
    /// once Git, or another person, has changed it meanwhile.
    pub fn put_on(&self, read: &Memory, mut now: Memory) -> Memory {
        now.entries.retain(|e| {
            // Unless someone changed it, or answered, meanwhile.
            let taken_away =
                self.get(e.id).is_none() && read.get(e.id).is_some_and(|was| was.says_as(e));
            !taken_away
        });
        for mine in &self.entries {
            let was = read.get(mine.id);
            if was == Some(mine) {
                continue;
            }
            match (was, now.get_mut(mine.id)) {
                (Some(was), Some(theirs)) => theirs.follow(was, mine),
                // Deleted there: only what the person wrote brings it back.
                (Some(was), None) => {
                    if !was.says_as(mine) {
                        now.entries.push(mine.clone());
                    }
                }
                // Both have it from elsewhere.
                (None, Some(theirs)) if theirs.is(mine) => {
                    let was = Entry {
                        replies: Vec::new(),
                        settled: None,
                        ..theirs.clone()
                    };
                    theirs.follow(&was, mine);
                }
                (None, _) => {
                    let id = now.new_id(mine.id);
                    now.entries.push(Entry { id, ..mine.clone() });
                }
            }
        }
        now
    }

    /// What two people wrote apart since `base`, on two branches: what a merge
    /// of Git would leave as a conflict. Where both changed the words of an
    /// entry, those of `ours` stay, and the others become a reply of nobody:
    /// it is for people to choose.
    pub fn together(base: &Memory, ours: &Memory, theirs: Memory) -> Memory {
        let mut all = ours.put_on(base, theirs.clone());
        for there in &theirs.entries {
            let (Some(was), Some(here)) = (base.get(there.id), ours.get(there.id)) else {
                continue;
            };
            let words = |e: &Entry| (e.title.clone(), e.body.clone());
            let apart = words(there) != words(was) && words(here) != words(was);
            if !apart || words(there) == words(here) {
                continue;
            }
            let text = format!("{}\n{}", there.title, there.body);
            let id = all.new_id(there.id + 1);
            if let Some(entry) = all.get_mut(there.id) {
                entry.replies.push(Reply {
                    id,
                    text: text.trim().to_owned(),
                    time: there.time,
                    ..Reply::default()
                });
            }
        }
        all
    }

    /// A number no entry has, nor any reply, from the time in milliseconds.
    pub fn new_id(&self, now_ms: u64) -> u64 {
        let taken: HashSet<u64> = self.ids().collect();
        let mut id = now_ms;
        while taken.contains(&id) {
            id += 1;
        }
        id
    }

    /// The numbers of all it holds, the replies too.
    pub fn ids(&self) -> impl Iterator<Item = u64> {
        self.entries.iter().flat_map(|e| {
            let replies = e.replies.iter().map(|r| r.id);
            std::iter::once(e.id).chain(replies)
        })
    }

    /// The entries nobody settled, or those that are.
    pub fn those_settled(&self, settled: bool) -> impl Iterator<Item = &Entry> {
        let list = self.entries.iter();
        list.filter(move |e| e.settled.is_some() == settled)
    }

    /// An entry, by its number.
    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// An entry, by its number, to change it.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// Takes an entry away. Whether there was one.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != before
    }

    /// How many entries of a kind are not settled.
    pub fn count(&self, kind: Kind) -> usize {
        self.those_settled(false).filter(|e| e.kind == kind).count()
    }

    /// The entries pinned to a file, but those settled.
    pub fn pinned_to<'a>(&'a self, file: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.those_settled(false)
            .filter(move |e| e.pin.as_ref().is_some_and(|p| p.file == file))
    }

    /// Finds the lines of the pins again in the files as they are on the
    /// disk; moves those that moved. Returns whether one moved, and the
    /// entries whose line is gone (or whose file is).
    pub fn check(&mut self, root: &Path) -> (bool, Vec<u64>) {
        let mut texts: HashMap<String, Option<Vec<String>>> = HashMap::new();
        let mut moved = false;
        let mut lost = Vec::new();
        for e in &mut self.entries {
            let Some(pin) = &mut e.pin else { continue };
            let lines = texts.entry(pin.file.clone()).or_insert_with(|| {
                // The memory comes with the project: it reads nothing out of
                // it, not even on another computer (`//server/share`).
                if !crate::pipeline::is_inside(Path::new(&pin.file)) {
                    return None;
                }
                std::fs::read_to_string(root.join(&pin.file))
                    .ok()
                    .map(|t| t.lines().map(str::to_owned).collect())
            });
            let found = lines
                .as_ref()
                .and_then(|l| locate(pin, l.len(), |i| l[i].clone()));
            match found {
                Some(i) if i + 1 != pin.line => {
                    pin.line = i + 1;
                    moved = true;
                }
                Some(_) => {}
                None => lost.push(e.id),
            }
        }
        (moved, lost)
    }

    /// What the assistant is told of it: the warnings and decisions first,
    /// then the notes, in `budget` characters at most. Empty when there is
    /// nothing. What is settled is not told.
    pub fn brief(&self, budget: usize) -> String {
        if self.those_settled(false).next().is_none() {
            return String::new();
        }
        let mut text = String::from(
            "The memory of the project: what its team wrote down to keep in mind. Follow its decisions and warnings.\n",
        );
        let order = [Kind::Warning, Kind::Decision, Kind::Note];
        let mut entries: Vec<&Entry> = self.those_settled(false).collect();
        entries.sort_by_key(|e| order.iter().position(|k| *k == e.kind));
        for e in entries {
            let line = line_of(e);
            if text.chars().count() + line.chars().count() > budget {
                break;
            }
            text.push_str(&line);
        }
        text
    }
}

impl Memory {
    /// What the assistant is told of it for a question: the entries pinned
    /// to the file in view first, then to the other files worked on, then
    /// the decisions and warnings of the whole project, then the entries
    /// whose words or file the question names; each group its warnings
    /// first. The entries about other parts of the project are left out,
    /// and counted. At most `budget` characters; empty when nothing is
    /// worth telling.
    pub fn brief_for(&self, budget: usize, focus: &Focus) -> String {
        let asked = words(&focus.words);
        let order = [Kind::Warning, Kind::Decision, Kind::Note];
        let mut chosen: Vec<(usize, usize, usize, i64, &Entry)> = Vec::new();
        let mut left_out = 0;
        for e in self.those_settled(false) {
            let common = words(&format!("{} {}", e.title, e.body))
                .intersection(&asked)
                .count();
            let place = match &e.pin {
                Some(p) if focus.files.first() == Some(&p.file) => Some(0),
                Some(p) if focus.files.contains(&p.file) => Some(1),
                None if e.kind != Kind::Note => Some(2),
                Some(p) => {
                    // The question names the file, or speaks of the same
                    // things.
                    let named = words(&p.file).iter().any(|w| asked.contains(w));
                    (named || common > 0).then_some(3)
                }
                None => (common > 0).then_some(3),
            };
            let Some(place) = place else {
                left_out += 1;
                continue;
            };
            let kind = order.iter().position(|k| *k == e.kind).unwrap_or(0);
            chosen.push((place, kind, usize::MAX - common, -e.time, e));
        }
        if chosen.is_empty() {
            return String::new();
        }
        chosen.sort_by_key(|c| (c.0, c.1, c.2, c.3));
        let mut text = String::from(
            "The memory of the project: what its team wrote down to keep in mind, about the files worked on first. Follow its decisions and warnings.\n",
        );
        for (.., e) in chosen {
            let line = line_of(e);
            if text.chars().count() + line.chars().count() > budget {
                left_out += 1;
                continue;
            }
            text.push_str(&line);
        }
        if left_out > 0 {
            text.push_str(&format!(
                "({left_out} other entries are about other parts of the project.)\n"
            ));
        }
        text
    }

    /// The entries pinned to a file, one line each: what the agent is told
    /// when it reads it. Empty when there is none.
    pub fn about_file(&self, file: &str) -> String {
        let order = [Kind::Warning, Kind::Decision, Kind::Note];
        let mut entries: Vec<&Entry> = self.pinned_to(file).collect();
        entries.sort_by_key(|e| order.iter().position(|k| *k == e.kind));
        entries.into_iter().map(line_of).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_filesystem::By;

    fn save(memory: &Memory, root: &Path) -> std::io::Result<()> {
        let mut door = Door::of_project(root, By::Person, None);
        let saved = memory.save(&mut door, root);
        assert_eq!(door.close().is_empty(), saved.is_err());
        saved
    }

    fn pin(line: usize, code: &str) -> Pin {
        Pin {
            file: "src/a.rs".into(),
            line,
            code: code.into(),
            rest: Unknown::new(),
        }
    }

    fn entry(id: u64, kind: Kind, title: &str, pin: Option<Pin>) -> Entry {
        Entry {
            id,
            kind,
            title: title.into(),
            body: String::new(),
            pin,
            author: "Ada".into(),
            time: 1_700_000_000,
            ..Entry::default()
        }
    }

    fn reply(id: u64, author: &str, text: &str) -> Reply {
        Reply {
            id,
            author: author.into(),
            text: text.into(),
            time: 1_700_000_100,
            ..Reply::default()
        }
    }

    fn memory(entries: Vec<Entry>) -> Memory {
        Memory {
            entries,
            ..Memory::default()
        }
    }

    /// Two branches, and what a merge of Git makes of them.
    #[test]
    fn two_branches_that_wrote_apart_lose_nothing() {
        let base = memory(vec![
            entry(1, Kind::Note, "Prices in cents", None),
            entry(2, Kind::Warning, "Old server", None),
            entry(3, Kind::Decision, "Use SQLite", None),
        ]);
        let mut ours = base.clone();
        ours.entries[0]
            .replies
            .push(reply(10, "Nora", "Since when?"));
        ours.remove(2);
        ours.entries[1].title = "Use SQLite only".into();
        ours.entries.push(entry(20, Kind::Note, "Ours", None));
        let mut theirs = base.clone();
        theirs.entries[0]
            .replies
            .push(reply(11, "Ada", "Since May."));
        theirs.entries[1]
            .replies
            .push(reply(12, "Ada", "Still there."));
        theirs.entries[2].title = "Use a server".into();
        theirs.entries.push(entry(21, Kind::Note, "Theirs", None));

        let all = Memory::together(&base, &ours, theirs.clone());
        let titles: Vec<&str> = all.entries.iter().map(|e| e.title.as_str()).collect();
        // The one taken away here got an answer there: it stays.
        let wanted = [
            "Prices in cents",
            "Old server",
            "Use SQLite only",
            "Theirs",
            "Ours",
        ];
        assert_eq!(titles, wanted);
        let said = |id| {
            let replies = all.get(id).unwrap().replies.iter();
            replies.map(|r| r.text.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(said(1), ["Since when?", "Since May."]);
        assert_eq!(said(2), ["Still there."]);
        assert_eq!(said(3), ["Use a server"], "the other words are kept");
        assert_eq!(all.get(3).unwrap().replies[0].author, "");
        // Every number is alone, and once more changes nothing.
        let ids: Vec<u64> = all.ids().collect();
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
        assert_eq!(Memory::together(&all, &all, all.clone()), all);
        assert_eq!(Memory::together(&theirs, &theirs, all.clone()), all);
    }

    /// The same entry on both sides without a common one: it is there once.
    #[test]
    fn what_both_have_from_elsewhere_is_there_once() {
        let mut ours = memory(vec![entry(5, Kind::Note, "Same", None)]);
        let mut theirs = ours.clone();
        ours.entries[0].replies.push(reply(6, "Nora", "One"));
        theirs.entries[0].replies.push(reply(7, "Ada", "Two"));
        let all = Memory::together(&Memory::default(), &ours, theirs);
        assert_eq!(all.entries.len(), 1);
        assert_eq!(all.entries[0].replies.len(), 2);
    }

    #[test]
    fn what_is_settled_is_no_longer_told() {
        let mut m = memory(vec![
            entry(1, Kind::Warning, "The old API", Some(pin(1, "x"))),
            entry(2, Kind::Decision, "In euros", None),
        ]);
        m.entries[1]
            .replies
            .push(reply(3, "Nora", "In cents,\nin fact."));
        let brief = m.brief(1000);
        assert!(brief.contains("The old API"));
        assert!(
            brief.contains("- Decision: In euros [Nora: In cents, in fact.]"),
            "{brief}"
        );
        m.entries[0].settled = Some(Settled {
            by: "Ada".into(),
            time: 1,
            ..Settled::default()
        });
        assert!(!m.brief(1000).contains("The old API"));
        assert_eq!(m.about_file("src/a.rs"), "");
        assert_eq!((m.count(Kind::Warning), m.count(Kind::Decision)), (0, 1));
        assert_eq!(m.those_settled(true).count(), 1);
        m.remove(2);
        assert_eq!(m.brief(1000), "");
        // A settled entry is written, and read back.
        let text = serde_json::to_string(&m).unwrap();
        assert!(text.contains("\"settled\":{\"by\":\"Ada\""), "{text}");
        assert_eq!(serde_json::from_str::<Memory>(&text).unwrap(), m);
    }

    #[test]
    fn a_pin_finds_its_line_again_when_lines_move() {
        let text = ["fn a() {}", "", "fn b() {}", "fn c() {}", "fn b() {}"];
        let at = |p: &Pin| locate(p, text.len(), |i| text[i].to_owned());
        assert_eq!(at(&pin(3, "fn b() {}")), Some(2), "where it was");
        assert_eq!(at(&pin(1, "  fn c() {}  ")), Some(3), "moved down");
        assert_eq!(at(&pin(5, "fn a() {}")), Some(0), "moved up");
        assert_eq!(at(&pin(4, "fn b() {}")), Some(2), "the nearest of two");
        assert_eq!(at(&pin(2, "fn gone() {}")), None, "gone");
        assert_eq!(at(&pin(40, "")), Some(4), "a blank line stays put");
        assert_eq!(locate(&pin(1, "x"), 0, |_| String::new()), None);
    }

    #[test]
    fn what_two_people_wrote_is_kept() {
        let of = |entries: Vec<Entry>| Memory {
            entries,
            ..Memory::default()
        };
        let one = |title: &str, line: usize| entry(1, Kind::Note, title, Some(pin(line, "x")));
        let two = entry(2, Kind::Note, "two", None);
        let three = |title: &str| entry(3, Kind::Decision, title, None);
        let read = of(vec![one("one", 1), two.clone(), three("three")]);
        // Nothing changed here: the file as it is.
        let theirs = of(vec![
            one("theirs", 1),
            three("three"),
            entry(9, Kind::Note, "nine", None),
        ]);
        assert_eq!(read.put_on(&read, theirs.clone()), theirs);
        // Here the line moved, "two" was taken away, "nine" was written too.
        let mine = of(vec![
            one("one", 5),
            three("three"),
            entry(9, Kind::Note, "mine", None),
        ]);
        let mut all = theirs.clone();
        all.entries[0] = one("theirs", 5);
        all.entries.push(entry(10, Kind::Note, "mine", None));
        assert_eq!(mine.put_on(&read, theirs), all);
        // Deleted there: a line that moved does not bring it back, a text does.
        let mine = of(vec![one("one", 5), two.clone(), three("written")]);
        let gone = of(vec![two.clone()]);
        assert_eq!(mine.put_on(&read, gone), of(vec![two, three("written")]));
    }

    #[test]
    fn a_pin_reads_nothing_out_of_the_project() {
        let dir = std::env::temp_dir().join(format!("vyron-memory-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let beside = dir.join("key.txt");
        std::fs::write(&beside, "let x = 1;\n").unwrap();
        std::fs::write(dir.join("app/in.txt"), "let x = 1;\n").unwrap();
        let mut m = Memory::default();
        let files = ["in.txt", "../key.txt", beside.to_str().unwrap()];
        for (id, file) in (1..).zip(files) {
            let pin = Pin {
                file: file.to_owned(),
                ..pin(1, "let x = 1;")
            };
            m.entries.push(entry(id, Kind::Note, file, Some(pin)));
        }
        assert_eq!(m.check(&dir.join("app")), (false, vec![2, 3]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_memory_is_written_and_read_back_and_checks_its_pins() {
        let root = std::env::temp_dir().join(format!("vyron-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        assert_eq!(Memory::load(&root).unwrap(), Memory::default());

        let mut m = Memory::default();
        let id = m.new_id(5);
        m.entries.push(entry(
            id,
            Kind::Decision,
            "Keep it",
            Some(pin(1, "let x = 1;")),
        ));
        let id2 = m.new_id(5);
        assert_eq!(id2, 6, "never the same number");
        m.entries
            .push(entry(id2, Kind::Note, "Lost", Some(pin(2, "gone();"))));
        m.entries
            .push(entry(m.new_id(9), Kind::Warning, "Global", None));
        save(&m, &root).unwrap();
        let text = std::fs::read_to_string(path(&root)).unwrap();
        assert!(text.contains("\"kind\": \"decision\""), "{text}");
        assert!(!text.contains("\"body\""), "no empty field: {text}");
        assert_eq!(Memory::load(&root).unwrap(), m);

        std::fs::write(root.join("src/a.rs"), "// new\n\nlet x = 1;\n").unwrap();
        let (moved, lost) = m.check(&root);
        assert!(moved);
        assert_eq!(m.get(id).unwrap().pin.as_ref().unwrap().line, 3);
        assert_eq!(lost, [id2]);
        assert_eq!(m.pinned_to("src/a.rs").count(), 2);
        assert_eq!(m.count(Kind::Warning), 1);
        assert!(m.remove(id2) && !m.remove(id2));

        std::fs::write(path(&root), "{ broken").unwrap();
        assert!(
            Memory::load(&root).is_err(),
            "a broken file is never taken as empty"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The memory of a team, one of whom has a newer VYRON.
    const SHARED: &str = r##"{
  "version": 1,
  "entries": [
    {
      "id": 1,
      "kind": "decision",
      "title": "Prices are in cents",
      "pin": {
        "file": "src/cart.rs",
        "line": 8,
        "code": "let total = 0;",
        "column": 4
      },
      "author": "Nora Petit",
      "time": 1700000000,
      "seen_by": [
        "nora@example.com"
      ],
      "color": {
        "z": 1.5,
        "a": null
      }
    },
    {
      "id": 2,
      "kind": "note",
      "title": "The logo is in assets",
      "time": 1700000001,
      "until": 1800000000
    }
  ],
  "topics": [
    "money"
  ]
}
"##;

    #[test]
    fn what_a_newer_vyron_wrote_stays_in_the_memory() {
        let root = std::env::temp_dir().join(format!("vyron-memory-rest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".vyron")).unwrap();
        std::fs::write(path(&root), SHARED).unwrap();
        let written = || std::fs::read_to_string(path(&root)).unwrap();
        // One is added, one is changed, one is taken away.
        let mut m = Memory::load(&root).unwrap();
        m.entries.push(entry(3, Kind::Note, "New", None));
        save(&m, &root).unwrap();
        let mut m = Memory::load(&root).unwrap();
        m.get_mut(1).unwrap().title = "Prices are in euros".into();
        save(&m, &root).unwrap();
        let mut m = Memory::load(&root).unwrap();
        assert!(m.remove(3));
        save(&m, &root).unwrap();
        assert_eq!(written(), SHARED.replace("in cents", "in euros"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_assistant_reads_warnings_and_decisions_first() {
        let mut m = Memory::default();
        assert_eq!(m.brief(1000), "");
        m.entries.push(entry(1, Kind::Note, "A note", None));
        let mut d = entry(2, Kind::Decision, "Use SQLite", Some(pin(4, "db()")));
        d.body = "Small,\n  no server.".into();
        m.entries.push(d);
        m.entries
            .push(entry(3, Kind::Warning, "Never block the UI", None));
        let brief = m.brief(1000);
        let w = brief.find("Warning: Never").unwrap();
        let d = brief
            .find("Decision: Use SQLite — Small, no server. (src/a.rs:4)")
            .unwrap();
        let n = brief.find("Note: A note").unwrap();
        assert!(w < d && d < n, "{brief}");
        assert!(!m.brief(140).contains("A note"), "within the budget");
        assert_eq!(
            key(Path::new("/p"), Path::new("/p/src/a.rs")).unwrap(),
            "src/a.rs"
        );
        assert_eq!(key(Path::new("/p"), Path::new("/q/a.rs")), None);
    }

    /// A memory as a team keeps it: many warnings about many files, and a
    /// note about the file in view.
    fn busy() -> Memory {
        let mut m = Memory::default();
        for i in 0..40 {
            let mut w = entry(
                i,
                Kind::Warning,
                &format!("The importer {i} must keep its batches under one megabyte"),
                Some(Pin {
                    file: format!("src/import/source{i}.rs"),
                    line: 3,
                    code: String::new(),
                    rest: Unknown::new(),
                }),
            );
            w.body =
                "The server refuses larger ones, and the import then stops halfway without a word."
                    .into();
            m.entries.push(w);
        }
        m.entries.push(entry(
            100,
            Kind::Note,
            "Prices are in cents, never in floats",
            Some(Pin {
                file: "src/cart.rs".into(),
                line: 8,
                code: String::new(),
                rest: Unknown::new(),
            }),
        ));
        m.entries.push(entry(
            101,
            Kind::Decision,
            "Every amount goes through the Money type",
            None,
        ));
        m.entries
            .push(entry(102, Kind::Note, "The logo is in assets", None));
        m.entries.push(entry(
            103,
            Kind::Warning,
            "Discounts are capped at 50 percent",
            Some(Pin {
                file: "src/discount.rs".into(),
                line: 2,
                code: String::new(),
                rest: Unknown::new(),
            }),
        ));
        m
    }

    #[test]
    fn the_entries_about_the_files_worked_on_go_first_and_no_more_in_bulk() {
        let m = busy();
        // Before: everything, the warnings first, until the budget is full:
        // the note about the file in view does not fit.
        let all = m.brief(6000);
        assert!(!all.contains("Prices are in cents"), "{all}");
        assert!(all.chars().count() > 5000);

        let focus = Focus {
            files: vec!["src/cart.rs".into(), "src/shop.rs".into()],
            words: "Why is the total of the cart wrong after a discount?".into(),
        };
        let brief = m.brief_for(6000, &focus);
        let lines: Vec<&str> = brief.lines().collect();
        // The file in view first, then the decisions of the whole project,
        // then what the question speaks of; nothing about the importers.
        assert!(
            lines[1].starts_with("- Note: Prices are in cents"),
            "{brief}"
        );
        assert!(lines[2].starts_with("- Decision: Every amount"), "{brief}");
        assert!(
            lines[3].starts_with("- Warning: Discounts are capped"),
            "{brief}"
        );
        assert!(!brief.contains("importer"), "{brief}");
        assert!(!brief.contains("The logo"), "{brief}");
        assert!(
            brief.ends_with("(41 other entries are about other parts of the project.)\n"),
            "{brief}"
        );
        assert!(brief.chars().count() < 600, "{}", brief.chars().count());

        // Named by the question, an importer comes back.
        let named = m.brief_for(
            6000,
            &Focus {
                files: Vec::new(),
                words: "Is source7 safe to change?".into(),
            },
        );
        assert!(named.contains("The importer 7 must"), "{named}");
        assert!(!named.contains("The importer 8 must"), "{named}");
        // Nothing worth telling: nothing.
        assert_eq!(Memory::default().brief_for(6000, &focus), "");
        assert_eq!(
            m.about_file("src/discount.rs"),
            "- Warning: Discounts are capped at 50 percent (src/discount.rs:2)\n"
        );
    }

    #[test]
    fn a_file_of_a_newer_vyron_is_refused() {
        let root = std::env::temp_dir().join(format!("vyron-memory-new-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".vyron")).unwrap();
        let text = r#"{"version": 2, "entries": {"new": "shape"}}"#;
        std::fs::write(path(&root), text).unwrap();
        assert_eq!(Memory::load(&root), Err(NEWER.to_owned()));
        // Nor written over, when it came after the memory was read; one with
        // the marks of a merge neither.
        for (there, kind) in [
            (text, std::io::ErrorKind::Unsupported),
            ("<<<<<<< HEAD\n{", std::io::ErrorKind::InvalidData),
        ] {
            std::fs::write(path(&root), there).unwrap();
            assert_eq!(save(&Memory::default(), &root).unwrap_err().kind(), kind);
            assert_eq!(std::fs::read_to_string(path(&root)).unwrap(), there);
        }
        std::fs::write(path(&root), r#"{"version": 1, "entries": []}"#).unwrap();
        assert_eq!(Memory::load(&root), Ok(Memory::default()));
        let _ = std::fs::remove_dir_all(root);
    }

    /// Two people change the same task apart: both changes stay.
    #[test]
    fn a_task_goes_from_one_to_the_other() {
        let task = |who: &str| {
            Some(Task {
                who: who.into(),
                ..Task::default()
            })
        };
        let of = |entry: Entry| Memory {
            entries: vec![entry],
            ..Memory::default()
        };
        let first = Entry {
            id: 1,
            title: "Call the bank".into(),
            task: task("Ada"),
            ..Entry::default()
        };
        let given = Entry {
            task: task("Nora"),
            ..first.clone()
        };
        let done = Entry {
            settled: Some(Settled::default()),
            ..first.clone()
        };
        let all = Memory::together(&of(first.clone()), &of(given), of(done));
        assert_eq!(all.entries.len(), 1);
        assert_eq!(all.entries[0].task, task("Nora"));
        assert!(all.entries[0].settled.is_some());
        assert!(line_of(&first).starts_with("- To do, by Ada: Call the bank"));
        let nobody = Entry {
            task: task(""),
            ..first
        };
        let text = of(nobody).text().unwrap();
        assert!(text.contains("\"task\": {}"), "{text}");
        assert_eq!(Memory::parse(&text).unwrap().entries[0].task, task(""));
    }
}
