//! Project Memory: what the team keeps in mind about a project — notes,
//! decisions, warnings — written in `.vyron/memory.json`, at its root, to
//! be committed with the code and shared.
//!
//! An entry can be pinned to a line of a file. It keeps the text of that
//! line, so it finds it again when lines are added above it, in VYRON or
//! anywhere else.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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

/// A note, a decision or a warning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    pub rest: Unknown,
}

impl Entry {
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

/// An entry, as one line for a model.
fn line_of(e: &Entry) -> String {
    let mut line = format!("- {}: {}", e.kind.english(), e.title.trim());
    let body = e.body.split_whitespace().collect::<Vec<_>>().join(" ");
    if !body.is_empty() {
        line.push_str(" — ");
        line.push_str(&body);
    }
    if let Some(pin) = &e.pin {
        line.push_str(&format!(" ({}:{})", pin.file, pin.line));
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
            Ok(text) if text.trim().is_empty() => Ok(Memory::default()),
            Ok(text) => {
                let value: serde_json::Value =
                    serde_json::from_str(&text).map_err(|e| e.to_string())?;
                if safe_file::is_newer(&value, first_version()) {
                    return Err(NEWER.to_owned());
                }
                // Read again from the text: the error says where it is.
                serde_json::from_str(&text).map_err(|e| e.to_string())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Memory::default()),
            Err(e) => Err(e.to_string()),
        }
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
        let mut text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        text.push('\n');
        door.write(&path(root), text.as_bytes(), None)
    }

    /// What was changed here since `read`, put on `now`: what the file holds
    /// once Git, or another person, has changed it meanwhile.
    pub fn put_on(&self, read: &Memory, mut now: Memory) -> Memory {
        now.entries.retain(|e| {
            let taken_away = read.get(e.id).is_some() && self.get(e.id).is_none();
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
                    let mut same = was.clone();
                    same.pin.clone_from(&mine.pin);
                    if same != *mine {
                        now.entries.push(mine.clone());
                    }
                }
                (None, _) => {
                    let id = now.new_id(mine.id);
                    now.entries.push(Entry { id, ..mine.clone() });
                }
            }
        }
        now
    }

    /// A number no entry has, from the time in milliseconds.
    pub fn new_id(&self, now_ms: u64) -> u64 {
        let mut id = now_ms;
        while self.entries.iter().any(|e| e.id == id) {
            id += 1;
        }
        id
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

    /// How many entries of a kind.
    pub fn count(&self, kind: Kind) -> usize {
        self.entries.iter().filter(|e| e.kind == kind).count()
    }

    /// The entries pinned to a file.
    pub fn pinned_to<'a>(&'a self, file: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries
            .iter()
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
    /// nothing.
    pub fn brief(&self, budget: usize) -> String {
        if self.entries.is_empty() {
            return String::new();
        }
        let mut text = String::from(
            "The memory of the project: what its team wrote down to keep in mind. Follow its decisions and warnings.\n",
        );
        let order = [Kind::Warning, Kind::Decision, Kind::Note];
        let mut entries: Vec<&Entry> = self.entries.iter().collect();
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
        for e in &self.entries {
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
            rest: Unknown::new(),
        }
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
}
