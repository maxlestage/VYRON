//! The commands that extensions run by themselves, when a file is opened or
//! saved: those waiting, the one that runs, and the extensions put aside
//! because they were slow or kept failing.
//!
//! One runs at a time, apart from those the person asks for: neither the
//! typing nor the saving waits for it.

use super::Running;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use vyron_extensions::{Moment, RunError};
use vyron_filesystem::DocumentId;

/// The most commands that wait: past it, the oldest is dropped.
pub const MOST_WAITING: usize = 100;

/// How many times in a row a command may fail before its extension is put
/// aside. One that is stopped for its time or its memory is at once.
pub const MOST_FAILURES: u32 = 3;

/// A command to run by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// The extension, by its id.
    pub extension: String,
    /// The command, by its id.
    pub command: String,
    /// The document that was opened or saved.
    pub document: DocumentId,
    /// What happened to it.
    pub moment: Moment,
}

/// A command that runs by itself, now.
pub struct Now {
    /// The command, and the document as it was.
    pub running: Running,
    /// What happened to the document.
    pub moment: Moment,
    /// Whether the document was saved as it was when the command started:
    /// only then is what it changes saved too.
    pub saved: bool,
}

/// What extensions do by themselves in this window.
#[derive(Default)]
pub struct Alone {
    waiting: VecDeque<Call>,
    /// The command that runs.
    pub now: Option<Now>,
    /// The documents being saved for an extension, which nobody is told of
    /// again: it would run for its own change.
    pub saving: HashSet<DocumentId>,
    /// How many times in a row each extension failed.
    failures: HashMap<String, u32>,
    /// Those that no longer run by themselves in this window, and why.
    aside: HashMap<String, String>,
}

impl Alone {
    /// Whether something runs, or waits to.
    pub fn is_busy(&self) -> bool {
        self.now.is_some() || !self.waiting.is_empty()
    }

    /// A command is to be run: once, however many times it is asked for
    /// before it starts, on the document as it is then.
    pub fn ask(&mut self, call: Call) {
        if self.waiting.contains(&call) || self.aside.contains_key(&call.extension) {
            return;
        }
        if self.waiting.len() == MOST_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(call);
    }

    /// The next command to run, once none does.
    pub fn take_next(&mut self) -> Option<Call> {
        match self.now {
            Some(_) => None,
            None => self.waiting.pop_front(),
        }
    }

    /// An extension did what it had to.
    pub fn did(&mut self, extension: &str) {
        self.failures.remove(extension);
    }

    /// An extension failed: whether it is put aside, for the reason given.
    pub fn failed(&mut self, extension: &str, error: &RunError, why: &str) -> bool {
        let failures = self.failures.entry(extension.to_owned()).or_default();
        *failures += 1;
        let slow = matches!(error, RunError::TooLong | RunError::TooMuchMemory);
        if !slow && *failures < MOST_FAILURES {
            return false;
        }
        self.failures.remove(extension);
        self.waiting.retain(|call| call.extension != extension);
        self.aside.insert(extension.to_owned(), why.to_owned());
        true
    }

    /// Why an extension no longer runs by itself, if it is put aside.
    pub fn aside(&self, extension: &str) -> Option<&str> {
        self.aside.get(extension).map(String::as_str)
    }

    /// An extension may run by itself again.
    pub fn resume(&mut self, extension: &str) {
        self.aside.remove(extension);
        self.failures.remove(extension);
    }
}

/// What changed between two texts, as edits in characters: one a line when
/// the lines only changed, so that the caret stays where it is even between
/// two of them.
pub fn edits(old: &str, new: &str) -> Vec<(Range<usize>, String)> {
    let lines =
        |text: &'_ str| -> Vec<String> { text.split_inclusive('\n').map(str::to_owned).collect() };
    let (before, after) = (lines(old), lines(new));
    let mut edits = Vec::new();
    let mut place = |start: usize, old: &str, new: &str| {
        let changed = edit(old, new);
        edits.extend(changed.map(|(r, text)| (start + r.start..start + r.end, text)));
    };
    let (mut line, mut start) = (0, 0);
    for hunk in vyron_git::diff_lines(&before, &after) {
        let skipped = &before[line..hunk.old.start];
        start += skipped.iter().map(|l| l.chars().count()).sum::<usize>();
        line = hunk.old.end;
        let (old, new) = (&before[hunk.old], &after[hunk.new]);
        if old.len() == new.len() {
            for (old, new) in old.iter().zip(new) {
                place(start, old, new);
                start += old.chars().count();
            }
        } else {
            let old = old.concat();
            place(start, &old, &new.concat());
            start += old.chars().count();
        }
    }
    edits
}

/// What changed between two pieces of text, as one edit that leaves alone
/// what is the same at both ends.
fn edit(old: &str, new: &str) -> Option<(Range<usize>, String)> {
    if old == new {
        return None;
    }
    let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
        a.zip(b).take_while(|(a, b)| a == b).count()
    };
    let (old_len, new_len) = (old.chars().count(), new.chars().count());
    let start = same(&mut old.chars(), &mut new.chars());
    let end = same(&mut old.chars().rev(), &mut new.chars().rev());
    let end = end.min(old_len.min(new_len) - start);
    let text = new.chars().skip(start).take(new_len - end - start);
    Some((start..old_len - end, text.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_filesystem::DocumentIds;

    /// Some documents, told apart.
    fn documents(n: usize) -> Vec<DocumentId> {
        let mut ids = DocumentIds::default();
        (0..n).map(|_| ids.give()).collect()
    }

    fn call(extension: &str, document: DocumentId) -> Call {
        Call {
            extension: extension.into(),
            command: "tidy".into(),
            document,
            moment: Moment::Save,
        }
    }

    #[test]
    fn a_command_waits_once_and_the_oldest_leave_when_there_are_too_many() {
        let mut alone = Alone::default();
        let docs = documents(MOST_WAITING + 5);
        for _ in 0..3 {
            alone.ask(call("nora.tidy", docs[0]));
        }
        alone.ask(call("nora.tidy", docs[1]));
        assert_eq!(alone.take_next(), Some(call("nora.tidy", docs[0])));
        assert_eq!(alone.take_next(), Some(call("nora.tidy", docs[1])));
        assert_eq!(alone.take_next(), None);
        assert!(!alone.is_busy());
        for document in &docs {
            alone.ask(call("nora.tidy", *document));
        }
        assert_eq!(alone.take_next(), Some(call("nora.tidy", docs[5])));
    }

    #[test]
    fn a_slow_one_is_put_aside_at_once_and_one_that_fails_at_the_third_time() {
        let mut alone = Alone::default();
        let docs = documents(2);
        let wrong = RunError::Program("no".into());
        alone.ask(call("nora.slow", docs[0]));
        alone.ask(call("nora.tidy", docs[0]));
        assert!(alone.failed("nora.slow", &RunError::TooLong, "too long"));
        assert_eq!(alone.aside("nora.slow"), Some("too long"));
        // What waited for it is dropped, and what comes too; not the others.
        alone.ask(call("nora.slow", docs[1]));
        assert_eq!(alone.take_next(), Some(call("nora.tidy", docs[0])));
        assert_eq!(alone.take_next(), None);

        assert!(!alone.failed("nora.tidy", &wrong, "no"));
        assert!(!alone.failed("nora.tidy", &wrong, "no"));
        // Only in a row.
        alone.did("nora.tidy");
        assert!(!alone.failed("nora.tidy", &wrong, "no"));
        assert!(!alone.failed("nora.tidy", &wrong, "no"));
        assert!(alone.failed("nora.tidy", &wrong, "no"));

        // Taken back, it starts anew.
        alone.resume("nora.tidy");
        assert_eq!(alone.aside("nora.tidy"), None);
        assert!(!alone.failed("nora.tidy", &wrong, "no"));
    }

    #[test]
    fn only_what_changed_is_replaced() {
        assert_eq!(edit("été", "été"), None);
        assert_eq!(edit("a  \nb\n", "a\nb\n"), Some((1..3, String::new())));
        assert_eq!(edit("été", "été !"), Some((3..3, " !".into())));
        assert_eq!(edit("aaa", "aa"), Some((2..3, String::new())));
        assert_eq!(edit("aa", "aaaa"), Some((2..2, "aa".into())));
        assert_eq!(edit("", "x"), Some((0..0, "x".into())));
        assert_eq!(edit("x", ""), Some((0..1, String::new())));
        assert_eq!(edit("un deux", "un six"), Some((3..6, "si".into())));
    }

    #[test]
    fn each_line_changed_is_an_edit_of_its_own() {
        let old = "un  \ndeux \ntrois\nété\ncinq  \n";
        let new = "un\ndeux\ntrois\nété !\ncinq\n";
        let gone = String::new;
        let told = [
            (2..4, gone()),
            (9..10, gone()),
            (20..20, " !".into()),
            (25..27, gone()),
        ];
        assert_eq!(edits(old, new), told);
        // Lines added or removed: what differs of the lines that changed.
        assert_eq!(edits("a\nb\n", "a\nc\nd\nb\n"), [(2..2, "c\nd\n".into())]);
        assert_eq!(edits("a\n\n\nb", "a\nb"), [(2..4, gone())]);
        assert_eq!(edits("", "x\n"), [(0..0, "x\n".into())]);
        assert!(edits("a\n", "a\n").is_empty());

        // Applied, they give the new text, and leave the caret in its line.
        let mut buffer = vyron_editor::Buffer::new(old);
        buffer.set_caret(2, false);
        buffer.apply_edits(&edits(old, new));
        assert_eq!(buffer.text(), new);
        assert_eq!(buffer.caret_position(), (0, 2));
        buffer.undo();
        assert_eq!(buffer.text(), old);
    }
}
