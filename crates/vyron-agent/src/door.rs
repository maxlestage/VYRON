//! The door: the one place every request to a model goes through.
//!
//! [`vyron_ai`] sends nothing but what a mask gave, and the mask is given
//! here alone (a test reads the sources to keep it so). A [`Question`] is
//! made of whole texts and of pieces of larger ones: the secrets are looked
//! for in the whole, so a key cut in two by a piece is hidden as well, and
//! one known from a text is hidden in the others.
//!
//! What the answer becomes says how they are hidden, see [`Back`].

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_ai::{Event, Message, Outgoing, OutgoingTexts, Provider, Role};
use vyron_security::secrets::DOTS;
pub use vyron_security::veil::Target;
use vyron_security::veil::{Hidden, Known, Marks, Return};

/// What the answer to a question is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Back {
    /// To be read, committed, run or given to another tool: the secrets are
    /// dots, and none comes back.
    Text,
    /// To become code in a file: each secret has a mark, and its real value
    /// is put back where the mark comes back.
    Code {
        /// What the person is told when the answer lost a secret (a mark
        /// unknown or damaged, dots in its place): nothing more of it comes.
        damaged: String,
        /// Where it goes.
        into: Target,
    },
}

/// Where a text goes in a question made from a sentence of the interface:
/// see [`filled`].
pub const SLOT: &str = "\u{E000}";

/// A text of a question, or a piece of it.
#[derive(Clone)]
pub struct Part {
    whole: Arc<str>,
    piece: Range<usize>,
    replaced: bool,
}

impl Part {
    /// A piece of a text, in bytes: the secrets are looked for in all of it.
    pub fn cut(whole: Arc<str>, piece: Range<usize>) -> Part {
        let inside = |mut at: usize| {
            at = at.min(whole.len());
            while !whole.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let (start, end) = (inside(piece.start), inside(piece.end));
        Part {
            piece: start..end.max(start),
            whole,
            replaced: false,
        }
    }

    /// The piece cut at the end of a line, if it is longer than `limit`
    /// bytes; and whether it was.
    pub fn at_most(self, limit: usize) -> (Part, bool) {
        if self.piece.len() <= limit {
            return (self, false);
        }
        let short = Part::cut(self.whole, self.piece.start..self.piece.start + limit);
        let end = short.text().rfind('\n').unwrap_or(short.piece.len());
        let piece = short.piece.start..short.piece.start + end;
        let short = Part {
            replaced: self.replaced,
            ..Part::cut(short.whole, piece)
        };
        (short, true)
    }

    /// How many lines it has.
    pub fn lines(&self) -> usize {
        self.text().lines().count()
    }

    /// The answer takes the place of this one: its secrets must come back.
    pub fn replaced(self) -> Part {
        Part {
            replaced: true,
            ..self
        }
    }

    /// The whole text it is from, and where it is in it: for this crate
    /// alone.
    pub(crate) fn whole(&self) -> &str {
        &self.whole
    }

    pub(crate) fn piece(&self) -> Range<usize> {
        self.piece.clone()
    }

    /// Its text, its secrets in it: for this crate alone.
    pub(crate) fn text(&self) -> &str {
        &self.whole[self.piece.clone()]
    }
}

impl<T: Into<String>> From<T> for Part {
    fn from(text: T) -> Part {
        let whole: Arc<str> = text.into().into();
        let piece = 0..whole.len();
        Part {
            whole,
            piece,
            replaced: false,
        }
    }
}

/// The parts of a sentence, `part` in place of its [`SLOT`].
pub fn filled(sentence: &str, part: Part) -> Vec<Part> {
    filled_with(sentence, vec![part])
}

/// The parts of a sentence, `parts` in place of its [`SLOT`], one after the
/// other.
pub fn filled_with(sentence: &str, parts: Vec<Part>) -> Vec<Part> {
    match sentence.split_once(SLOT) {
        Some((before, after)) => {
            let mut all = vec![before.into()];
            all.extend(parts);
            all.push(after.into());
            all
        }
        None => vec![sentence.into()],
    }
}

/// What is asked of a model, as it is on this computer: it leaves only
/// through [`ask`].
#[derive(Clone, Default)]
pub struct Question {
    messages: Vec<(Role, Vec<Part>)>,
    limit: usize,
    known: Known,
}

impl Question {
    /// A question of one turn.
    pub fn new(system: &str, parts: Vec<Part>) -> Question {
        Question {
            messages: vec![(Role::System, vec![system.into()]), (Role::User, parts)],
            ..Question::default()
        }
    }

    /// A conversation, the instructions first: who says each turn, and its
    /// parts.
    pub fn turns(messages: Vec<(Role, Vec<Part>)>) -> Question {
        Question {
            messages,
            ..Question::default()
        }
    }

    /// The most characters the provider takes (0: no limit): the oldest
    /// messages are left out beyond.
    pub fn limit(mut self, limit: usize) -> Question {
        self.limit = limit;
        self
    }

    /// The secrets known from before, hidden here too.
    pub fn knowing(mut self, known: Known) -> Question {
        self.known = known;
        self
    }

    /// What leaves for the model, for the person who asks: all of it, each
    /// secret shown as dots.
    pub fn told(&self) -> String {
        let (out, ..) = self.hidden(false);
        let turns = out.messages().iter().map(|m| m.content.trim());
        turns.collect::<Vec<_>>().join("\n\n")
    }

    /// Its length, in characters.
    pub fn chars(&self) -> usize {
        let parts = self.messages.iter().flat_map(|(_, parts)| parts);
        parts.map(|p| p.text().chars().count()).sum()
    }

    /// The messages as the model reads them, the marks of their secrets if
    /// they have some, and the parts the answer takes the place of.
    fn hidden(&self, marked: bool) -> (Outgoing, Marks, Vec<String>) {
        // Each whole text once, whatever its pieces.
        let mut texts: Vec<(&Arc<str>, Hidden)> = Vec::new();
        let mut known = self.known.clone();
        for part in self.messages.iter().flat_map(|(_, parts)| parts) {
            if !texts.iter().any(|(t, _)| Arc::ptr_eq(t, &part.whole)) {
                let hidden = Hidden::of(&part.whole);
                known.add(&part.whole, &hidden);
                texts.push((&part.whole, hidden));
            }
        }
        for (text, hidden) in &mut texts {
            hidden.look_for(text, &known);
        }
        let mut marks = Marks::apart_from(texts.iter().map(|(t, _)| t.as_ref()));
        let mut replaced = Vec::new();
        let mut messages: Vec<Message> = self
            .messages
            .iter()
            .map(|(role, parts)| {
                let mut content = String::new();
                for part in parts {
                    let found = texts.iter().find(|(t, _)| Arc::ptr_eq(t, &part.whole));
                    // Each was added above.
                    let Some((text, hidden)) = found else {
                        continue;
                    };
                    let shown = if marked {
                        hidden.marked(text, part.piece.clone(), &mut marks)
                    } else {
                        hidden.dotted(text, part.piece.clone())
                    };
                    content.push_str(&shown);
                    if part.replaced {
                        replaced.push(shown);
                    }
                }
                Message::new(*role, content)
            })
            .collect();
        // Once more, now that the parts are together: `password: ` in one,
        // its value in the next.
        for m in &mut messages {
            let hidden = Hidden::of(&m.content);
            if !hidden.is_empty() {
                let all = 0..m.content.len();
                m.content = if marked {
                    hidden.marked(&m.content, all, &mut marks)
                } else {
                    hidden.dotted(&m.content, all)
                };
            }
        }
        explain(&mut messages, &marks);
        fit(&mut messages, self.limit);
        // The mask itself, for what goes: nothing is left for it to find.
        let out = Outgoing::masked_by(messages, |text| {
            let hidden = Hidden::of(text);
            hidden.dotted(text, 0..text.len())
        });
        (out, marks, replaced)
    }
}

impl From<Vec<Message>> for Question {
    fn from(messages: Vec<Message>) -> Question {
        Question {
            messages: messages
                .into_iter()
                .map(|m| (m.role, vec![m.content.into()]))
                .collect(),
            ..Question::default()
        }
    }
}

/// Tells the model what stands for the secrets, when there are some.
fn explain(messages: &mut Vec<Message>, marks: &Marks) {
    let told = |m: &[Message]| {
        m.iter()
            .any(|m| m.role == Role::System && m.content.contains(DOTS))
    };
    let note = if let Some(mark) = marks.first() {
        format!(
            "{mark}, and the names like it, stand for secret values hidden from you (a password, a key, a token). Where the code holds one, copy its name exactly, character for character. Never change, shorten or replace it, and never invent one."
        )
    } else if messages.iter().any(|m| m.content.contains(DOTS)) && !told(messages) {
        format!("{DOTS} stands for a secret hidden from you: do not guess it.")
    } else {
        return;
    };
    match messages.iter_mut().find(|m| m.role == Role::System) {
        Some(m) => {
            m.content.push_str("\n\n");
            m.content.push_str(&note);
        }
        None => messages.insert(0, Message::new(Role::System, note)),
    }
}

/// Leaves out the oldest messages of a conversation longer than `limit`
/// characters (0: no limit), the instructions and the last question kept.
pub fn fit(messages: &mut Vec<Message>, limit: usize) {
    if limit == 0 {
        return;
    }
    let size = |m: &[Message]| m.iter().map(|m| m.content.chars().count()).sum::<usize>();
    while size(messages) > limit && messages.len() > 2 {
        messages.remove(1);
    }
}

/// Asks a model, its secrets hidden, and hands each piece of the answer to
/// `on_event` as it comes: see [`vyron_ai::stream`]. Blocks: run it on a
/// thread of its own, where the secrets are looked for too.
pub fn ask(
    provider: &Provider,
    question: &Question,
    back: &Back,
    cancel: &AtomicBool,
    mut on_event: impl FnMut(Event),
) {
    let Back::Code { damaged, into } = back else {
        let (out, ..) = question.hidden(false);
        vyron_ai::stream(provider, &out, cancel, on_event);
        return;
    };
    let (out, marks, replaced) = question.hidden(true);
    let mut answer = marks
        .answer_to(out.messages().iter().map(|m| m.content.as_str()))
        .going(*into, &replaced);
    // Once it lost a secret or failed, the rest is of no use.
    let mut over = false;
    let end = |answer: &mut Return, on_event: &mut dyn FnMut(Event)| {
        let rest = answer.finish();
        if answer.is_damaged() {
            on_event(Event::Error(damaged.clone()));
            return true;
        }
        if !rest.is_empty() {
            on_event(Event::Text(rest));
        }
        false
    };
    let mut done = false;
    vyron_ai::stream(provider, &out, cancel, |event| {
        if over {
            return;
        }
        match event {
            Event::Text(piece) => {
                let text = answer.feed(&piece);
                if answer.is_damaged() {
                    over = true;
                    on_event(Event::Error(damaged.clone()));
                } else if !text.is_empty() {
                    on_event(Event::Text(text));
                }
            }
            Event::Done => {
                done = true;
                over = end(&mut answer, &mut on_event);
                if !over {
                    on_event(Event::Done);
                }
            }
            Event::Error(e) => {
                over = true;
                on_event(Event::Error(e));
            }
            other => on_event(other),
        }
    });
    // An answer that just stops: what was waiting still comes.
    if !over && !done && !cancel.load(Ordering::Relaxed) {
        end(&mut answer, &mut on_event);
    }
}

/// The vectors of texts, their secrets hidden: see [`vyron_ai::embed`].
pub fn embed(provider: &Provider, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
    // One known from a text is hidden in the others.
    let mut known = Known::default();
    for text in texts {
        known.add(text, &Hidden::of(text));
    }
    let out = OutgoingTexts::masked_by(texts, |text| {
        let mut hidden = Hidden::of(text);
        hidden.look_for(text, &known);
        hidden.dotted(text, 0..text.len())
    });
    vyron_ai::embed(provider, &out)
}

/// What stands for the lines of a private file in a diff.
const LEFT_OUT: &str = "(a private file: its lines are left out)";

/// The changes of a project without the lines of its private files: that
/// they changed is said, not what they hold.
pub fn without_private(diff: &str) -> String {
    let named = |path: &str| {
        let path = path.trim().trim_matches('"');
        crate::is_private(path)
    };
    let mut out = String::with_capacity(diff.len());
    // In the lines of a file, and whether it is a private one.
    let (mut body, mut private) = (false, false);
    for line in diff.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        let names = ["diff --git ", "diff --cc ", "diff --combined "];
        if let Some(rest) = names.iter().find_map(|n| text.strip_prefix(n)) {
            body = false;
            // Two paths of the same length, unless the file was renamed: the
            // lines after it name both then.
            let (a, b) = (rest.len() / 2, rest.len().div_ceil(2));
            private = [Some(rest), rest.get(..a), rest.get(b..)]
                .into_iter()
                .flatten()
                .any(named);
        } else if !body {
            let paths = ["--- ", "+++ ", "rename from ", "rename to ", "copy from "];
            private |= paths
                .iter()
                .any(|p| text.strip_prefix(p).is_some_and(named));
            if text.starts_with("@@") {
                body = true;
                if private {
                    out.push_str(LEFT_OUT);
                    out.push('\n');
                }
            }
        }
        if !(body && private) {
            out.push_str(line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn password() -> String {
        ["Zq8vRt", "2pLx91"].concat()
    }

    fn sent(question: &Question, marked: bool) -> String {
        let (out, ..) = question.hidden(marked);
        let texts: Vec<&str> = out.messages().iter().map(|m| m.content.as_str()).collect();
        texts.join("\n--\n")
    }

    #[test]
    fn a_secret_is_hidden_wherever_the_question_says_it() {
        let secret = password();
        let file: Arc<str> = format!("a = 1\npassword = \"{secret}\"\nb = 2\n").into();
        let question = Question::new(
            "Be brief.",
            vec![
                Part::cut(file.clone(), 0..5),
                "\nThe server says: ".into(),
                format!("{secret} refused").into(),
                "\npassword: ".into(),
                "Wm4kTr8sQz".into(),
            ],
        );
        let text = sent(&question, false);
        assert!(
            !text.contains(&secret) && !text.contains("Wm4kTr8sQz"),
            "{text}"
        );
        assert!(text.contains("The server says: •••• refused"), "{text}");
        assert!(text.contains("•••• stands for a secret"), "{text}");
        let text = sent(&question, true);
        assert!(
            !text.contains(&secret) && !text.contains("Wm4kTr8sQz"),
            "{text}"
        );
        assert!(text.contains("VYRON_SECRET_1_KEEP refused"), "{text}");
        // Nothing to hide: nothing said of it.
        let plain = Question::new("Be brief.", vec!["fn main() {}".into()]);
        assert_eq!(sent(&plain, true), "Be brief.\n--\nfn main() {}");
        assert_eq!(sent(&plain, false), "Be brief.\n--\nfn main() {}");
    }

    #[test]
    fn a_piece_cut_in_a_secret_does_not_show_it() {
        let secret = password();
        let file: Arc<str> = format!("password = \"{secret}\"\n").into();
        let half = file.find(&secret).unwrap() + 6;
        for (piece, half) in [(0..half, &secret[..6]), (half..file.len(), &secret[6..])] {
            let question = Question::new("", vec![Part::cut(file.clone(), piece)]);
            for marked in [true, false] {
                let text = sent(&question, marked);
                assert!(!text.contains(half), "{text}");
            }
        }
        // Between two letters of a character, a piece is still a text.
        let part = Part::cut("été".into(), 1..4);
        assert_eq!(part.text(), "ét");
    }

    #[test]
    fn a_long_text_is_cut_at_a_line() {
        let (part, cut) = Part::from("one\ntwo\nthree").at_most(9);
        assert_eq!((part.text(), cut), ("one\ntwo", true));
        let (part, cut) = Part::from("short").at_most(9);
        assert_eq!((part.text(), cut), ("short", false));
    }

    #[test]
    fn a_sentence_takes_its_text() {
        let parts = filled(&format!("Translate {SLOT}, please"), "x".into());
        let texts: Vec<&str> = parts.iter().map(Part::text).collect();
        assert_eq!(texts, ["Translate ", "x", ", please"]);
    }

    #[test]
    fn the_oldest_messages_go_first() {
        let m = |role, text: &str| Message::new(role, text);
        let question = Question::from(vec![
            m(Role::System, "sys"),
            m(Role::User, "an old question"),
            m(Role::User, "new"),
        ]);
        assert_eq!(sent(&question.clone().limit(10), false), "sys\n--\nnew");
        assert_eq!(question.chars(), 21);
    }

    #[test]
    fn a_diff_keeps_the_lines_of_private_files_out() {
        let diff = "diff --git a/.env b/.env\nindex 1..2 100644\n--- a/.env\n+++ b/.env\n@@ -1 +1 @@\n-NAME=nora\n+NAME=petit\ndiff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n--- .env\n+b\ndiff --git a/notes b/deploy.key\nsimilarity index 90%\nrename from notes\nrename to deploy.key\n@@ -1 +1 @@\n-one\n+two\n";
        let shown = without_private(diff);
        for hidden in ["nora", "petit", "one", "two"] {
            assert!(!shown.contains(hidden), "{shown}");
        }
        assert!(shown.contains(
            "+++ b/.env\n(a private file: its lines are left out)\ndiff --git a/src/a.rs"
        ));
        assert!(shown.contains("--- .env\n+b\n"));
        let plain = "diff --git a/x b/x\n@@ -1 +1 @@\n-a\n+b";
        assert_eq!(without_private(plain), plain);
    }
}
