//! The notes of a project, as a page shows them and adds to them. The document
//! is that of VYRON (`.vyron/memory.json`): only what is asked is touched, and
//! all the rest is written again as it is, known here or not.

use serde_json::{Map, Value, json};

/// The version of the notes this server reads: that of VYRON.
const VERSION: u64 = 1;

/// A note.
pub(super) struct Note {
    pub(super) id: u64,
    pub(super) kind: String,
    pub(super) title: String,
    pub(super) body: String,
    pub(super) author: String,
    pub(super) time: i64,
    pub(super) place: Option<String>,
    pub(super) settled: bool,
    /// Who does it, when it is something to do; empty: nobody said.
    pub(super) task: Option<String>,
    pub(super) replies: Vec<Reply>,
}

/// What was answered to it.
pub(super) struct Reply {
    pub(super) author: String,
    pub(super) text: String,
    pub(super) time: i64,
}

fn text(of: &Value, name: &str) -> String {
    of[name].as_str().unwrap_or_default().to_owned()
}

/// The document, when this server can read it.
fn parse(document: &str) -> Option<Map<String, Value>> {
    if document.trim().is_empty() {
        return Some(Map::new());
    }
    let Ok(Value::Object(all)) = serde_json::from_str(document) else {
        return None;
    };
    let version = all.get("version").map_or(Some(1), Value::as_u64)?;
    let list = all.get("entries").is_none_or(Value::is_array);
    (version <= VERSION && list).then_some(all)
}

/// The notes, the last ones first.
pub(super) fn read(document: &str) -> Option<Vec<Note>> {
    let all = parse(document)?;
    let entries = all.get("entries").and_then(Value::as_array);
    let one = |entry: &Value| {
        let replies = entry["replies"].as_array().into_iter().flatten();
        let replies = replies.map(|reply| Reply {
            author: text(reply, "author"),
            text: text(reply, "text"),
            time: reply["time"].as_i64().unwrap_or(0),
        });
        let pin = &entry["pin"];
        let place = pin["file"].as_str().map(|file| match pin["line"].as_u64() {
            Some(line) => format!("{file}:{line}"),
            None => file.to_owned(),
        });
        Note {
            id: entry["id"].as_u64().unwrap_or(0),
            kind: text(entry, "kind"),
            title: text(entry, "title"),
            body: text(entry, "body"),
            author: text(entry, "author"),
            time: entry["time"].as_i64().unwrap_or(0),
            place,
            settled: !entry["settled"].is_null(),
            task: entry["task"]
                .is_object()
                .then(|| text(&entry["task"], "who")),
            replies: replies.collect(),
        }
    };
    Some(entries.into_iter().flatten().rev().map(one).collect())
}

/// A note of the document, to change it.
fn one(entries: &mut [Value], id: u64) -> Option<&mut Map<String, Value>> {
    let mut all = entries.iter_mut();
    let found = all.find(|entry| entry["id"].as_u64() == Some(id))?;
    found.as_object_mut()
}

/// What a page asks for.
pub(super) enum Doing {
    /// A new one; something to do when it says by whom, or by nobody yet.
    Add {
        title: String,
        body: String,
        task: Option<String>,
    },
    Reply {
        to: u64,
        text: String,
    },
    Settle(u64),
    Reopen(u64),
}

/// The longest text a page adds.
const MOST_TEXT: usize = 10_000;

impl Doing {
    /// Whether it says something, and not without end.
    pub(super) fn is_said(&self) -> bool {
        let good = |text: &str| !text.trim().is_empty() && text.len() <= MOST_TEXT;
        match self {
            Doing::Add { title, body, task } => {
                good(title)
                    && title.chars().count() <= 200
                    && body.len() <= MOST_TEXT
                    && task.as_ref().is_none_or(|who| who.chars().count() <= 80)
            }
            Doing::Reply { text, .. } => good(text),
            Doing::Settle(_) | Doing::Reopen(_) => true,
        }
    }

    /// The document once it is done, by this person, now (in milliseconds).
    /// None when the note is not there, or the document cannot be read.
    pub(super) fn done(&self, document: &str, who: &str, now: u64) -> Option<String> {
        let mut all = parse(document)?;
        let time = now / 1000;
        if !all.contains_key("version") {
            all.insert("version".into(), json!(VERSION));
        }
        let entries = all.entry("entries").or_insert_with(|| json!([]));
        let entries = entries.as_array_mut()?;
        let taken: Vec<u64> = entries
            .iter()
            .flat_map(|entry| {
                let replies = entry["replies"].as_array().into_iter().flatten();
                let ids = std::iter::once(entry).chain(replies);
                ids.filter_map(|one| one["id"].as_u64())
            })
            .collect();
        let new = (now..).find(|id| !taken.contains(id))?;
        match self {
            Doing::Add { title, body, task } => {
                let mut entry = json!({"id": new, "kind": "note", "title": title.trim()});
                if !body.trim().is_empty() {
                    entry["body"] = json!(body.trim());
                }
                entry["author"] = json!(who);
                entry["time"] = json!(time);
                if let Some(who) = task {
                    entry["task"] = match who.trim() {
                        "" => json!({}),
                        who => json!({ "who": who }),
                    };
                }
                entries.push(entry);
            }
            Doing::Reply { to, text } => {
                let replies = one(entries, *to)?
                    .entry("replies")
                    .or_insert_with(|| json!([]));
                let reply = json!({"id": new, "text": text.trim(), "author": who, "time": time});
                replies.as_array_mut()?.push(reply);
            }
            Doing::Settle(id) => {
                one(entries, *id)?.insert("settled".into(), json!({"by": who, "time": time}));
            }
            Doing::Reopen(id) => {
                one(entries, *id)?.remove("settled");
            }
        }
        serde_json::to_string_pretty(&all)
            .ok()
            .map(|text| text + "\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_understand::memory::Memory;

    const THERE: &str = r#"{"version":1,"topics":["money"],"entries":[
        {"id":5,"kind":"decision","title":"In cents","pin":{"file":"a.py","line":3,"code":"x"},
         "author":"Ada","time":10,"color":"red"}]}"#;

    /// VYRON reads all that a page wrote, and what a page does not know stays.
    #[test]
    fn what_a_page_writes_is_read_by_vyron() {
        let mut document = THERE.to_owned();
        for doing in [
            Doing::Reply {
                to: 5,
                text: " Since May. ".into(),
            },
            Doing::Add {
                title: "New".into(),
                body: String::new(),
                task: Some(" Ada ".into()),
            },
            Doing::Add {
                title: "With more".into(),
                body: "Why.".into(),
                task: None,
            },
            Doing::Settle(5),
        ] {
            assert!(doing.is_said());
            document = doing.done(&document, "Nora", 5).expect("done");
            Memory::parse(&document).expect("VYRON reads it");
        }
        let memory = Memory::parse(&document).unwrap();
        let first = &memory.entries[0];
        assert_eq!(first.replies[0].text, "Since May.");
        assert_eq!(first.settled.as_ref().unwrap().by, "Nora");
        assert_eq!(memory.entries[2].body, "Why.");
        let tasks = memory.entries.iter().map(|e| e.task.as_ref());
        let tasks: Vec<_> = tasks.map(|task| task.map(|task| &*task.who)).collect();
        assert_eq!(tasks, [None, Some("Ada"), None]);
        // Each has a number of its own, even in the same instant.
        let mut ids: Vec<u64> = memory.ids().collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 4);
        // Read and written by VYRON, it is the same: the two write alike.
        assert_eq!(
            serde_json::from_str::<Value>(&memory.text().unwrap()).unwrap(),
            serde_json::from_str::<Value>(&document).unwrap()
        );
        assert!(document.contains("\"color\": \"red\"") && document.contains("\"topics\""));
        let document = Doing::Reopen(5).done(&document, "Nora", 6).unwrap();
        assert_eq!(Memory::parse(&document).unwrap().entries[0].settled, None);

        let notes = read(&document).unwrap();
        assert_eq!(
            (&*notes[0].title, &*notes[2].title),
            ("With more", "In cents")
        );
        assert_eq!(notes[2].place.as_deref(), Some("a.py:3"));
        assert_eq!(notes[1].task.as_deref(), Some("Ada"));
        // The first note of a project.
        let first = Doing::Add {
            title: "First".into(),
            body: String::new(),
            task: None,
        };
        let document = first.done("", "Nora", 1).unwrap();
        assert_eq!(Memory::parse(&document).unwrap().entries.len(), 1);
    }

    #[test]
    fn what_cannot_be_read_is_left_alone() {
        let add = || Doing::Add {
            title: "x".into(),
            body: String::new(),
            task: None,
        };
        for document in ["{ broken", "[]", r#"{"version":2}"#, r#"{"entries":3}"#] {
            assert!(read(document).is_none(), "{document}");
            assert_eq!(add().done(document, "Nora", 1), None, "{document}");
        }
        assert_eq!(Doing::Settle(99).done(THERE, "Nora", 1), None);
        assert_eq!(
            Doing::Reply {
                to: 99,
                text: "x".into()
            }
            .done(THERE, "Nora", 1),
            None
        );
        let long = "x".repeat(MOST_TEXT + 1);
        assert!(!Doing::Reply { to: 5, text: long }.is_said());
        assert!(
            !Doing::Reply {
                to: 5,
                text: "  ".into()
            }
            .is_said()
        );
    }
}
