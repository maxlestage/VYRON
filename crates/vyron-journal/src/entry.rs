//! A line of the journal.

use std::time::{SystemTime, UNIX_EPOCH};

/// What is kept of a text at most, in characters. The journal says what was
/// done; it is not a copy of the files, nor of the answers.
const LONGEST: usize = 4_000;

/// Who did it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    /// The person.
    Person,
    /// The assistant, or the agent of VYRON.
    Agent,
    /// An agent of another program: its name.
    External(String),
    /// VYRON itself, for its journal.
    Vyron,
}

impl Who {
    /// The word written in the file.
    pub(crate) fn word(&self) -> String {
        match self {
            Who::Person => "person".into(),
            Who::Agent => "agent".into(),
            Who::External(name) => format!("external:{name}"),
            Who::Vyron => "vyron".into(),
        }
    }

    /// What a word of the file says. A word of a later VYRON is a name.
    pub(crate) fn of(word: &str) -> Who {
        match word {
            "person" => Who::Person,
            "agent" => Who::Agent,
            "vyron" => Who::Vyron,
            _ => Who::External(word.strip_prefix("external:").unwrap_or(word).to_owned()),
        }
    }
}

/// What happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// A task was given: `said` is the request, `on` the model.
    Asked,
    /// Texts left for a model: `on` names them.
    Sent,
    /// An action starts: `on` is the file or the command, `said` which one.
    Did,
    /// What came of the last action, or of the tests.
    Came,
    /// The person is asked: `said` is about what.
    Question,
    /// The answer of the person: `ok` is yes, `said` how far it goes.
    Answered,
    /// Something was kept from being done: `said` is why.
    Held,
    /// Files were changed: one a line in `on`.
    Changed,
    /// The person accepted these changes.
    Accepted,
    /// The person left these changes out.
    Refused,
    /// The person put these files back.
    Undone,
    /// The task ended: `said` is how.
    Ended,
    /// The person erased all that was before: `on` is how many lines.
    Erased,
    /// The file was damaged, and is kept beside: `on` is its name.
    Restarted,
    /// Lines that were written are not there any more: `on` is which.
    Broken,
    /// A word of a later VYRON.
    Other(String),
}

/// Each kind, with the word written in the file: it never changes.
const WORDS: [(&str, What); 15] = [
    ("asked", What::Asked),
    ("sent", What::Sent),
    ("did", What::Did),
    ("came", What::Came),
    ("question", What::Question),
    ("answered", What::Answered),
    ("held", What::Held),
    ("changed", What::Changed),
    ("accepted", What::Accepted),
    ("refused", What::Refused),
    ("undone", What::Undone),
    ("ended", What::Ended),
    ("erased", What::Erased),
    ("restarted", What::Restarted),
    ("broken", What::Broken),
];

impl What {
    /// The word written in the file.
    pub(crate) fn word(&self) -> &str {
        match self {
            What::Other(word) => word,
            _ => WORDS
                .iter()
                .find(|(_, what)| what == self)
                .map_or("", |w| w.0),
        }
    }

    /// What a word of the file says.
    pub(crate) fn of(word: &str) -> What {
        let known = WORDS.iter().find(|(w, _)| *w == word);
        known.map_or_else(|| What::Other(word.to_owned()), |(_, what)| what.clone())
    }
}

/// What is to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// When, in milliseconds since 1970.
    pub at: u64,
    /// The number all the lines of the same task have, or nothing.
    pub task: String,
    /// The folder of the project, or nothing.
    pub project: String,
    /// The identity of the project, when it was known.
    pub project_id: String,
    /// Who did it.
    pub who: Who,
    /// What happened.
    pub what: What,
    /// What it is about: a file, a command.
    pub on: String,
    /// The words that go with it.
    pub said: String,
    /// Whether it worked, or was accepted, when that has a meaning.
    pub ok: Option<bool>,
}

impl Entry {
    /// What happened just now, about nothing yet.
    pub fn new(who: Who, what: What) -> Entry {
        Entry {
            at: now(),
            task: String::new(),
            project: String::new(),
            project_id: String::new(),
            who,
            what,
            on: String::new(),
            said: String::new(),
            ok: None,
        }
    }

    /// The same, about this.
    pub fn on(self, on: impl Into<String>) -> Entry {
        Entry {
            on: on.into(),
            ..self
        }
    }

    /// The same, with these words.
    pub fn said(self, said: impl Into<String>) -> Entry {
        Entry {
            said: said.into(),
            ..self
        }
    }

    /// The same, that worked or not.
    pub fn ok(self, ok: bool) -> Entry {
        Entry {
            ok: Some(ok),
            ..self
        }
    }

    /// What is written of it: its secrets masked, its long texts cut.
    pub(crate) fn fit(mut self) -> Entry {
        for text in [&mut self.on, &mut self.said] {
            *text = vyron_security::secrets::mask_text(text);
            if let Some((end, _)) = text.char_indices().nth(LONGEST) {
                text.truncate(end);
                text.push('…');
            }
        }
        self
    }
}

/// A line of the journal, with its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its number: the first line is 1, and none is ever given twice.
    pub n: u64,
    /// What it says.
    pub entry: Entry,
}

/// Now, in milliseconds since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_read_as_it_was_written() {
        for (word, what) in WORDS {
            assert_eq!((what.word(), &What::of(word)), (word, &what));
        }
        assert_eq!(What::of("later"), What::Other("later".into()));
        assert_eq!(What::of("later").word(), "later");
        for who in [
            Who::Person,
            Who::Agent,
            Who::Vyron,
            Who::External("Essai".into()),
        ] {
            assert_eq!(Who::of(&who.word()), who);
        }
    }

    #[test]
    fn secrets_are_masked_and_long_texts_cut() {
        let key = format!("AKIA{}", "Q7RT2LXWNPA4KD9V");
        let entry = Entry::new(Who::Agent, What::Did)
            .on(format!("deploy --key {key}"))
            .said("é".repeat(LONGEST + 10))
            .fit();
        assert!(!entry.on.contains(&key), "{}", entry.on);
        assert!(entry.on.starts_with("deploy --key "));
        assert_eq!(entry.said.chars().count(), LONGEST + 1);
        assert!(entry.said.ends_with('…'));
    }
}
