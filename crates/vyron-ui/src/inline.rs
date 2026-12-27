//! The suggestions of the assistant as you type: a moment after the last
//! key, the model is asked what may follow the caret, and what it proposes
//! is written in grey after it. Tab takes it, Escape leaves it; a key that
//! types what it proposes keeps the rest, any other one leaves it.
//!
//! The model also has the definitions of what the lines before the caret
//! use, once the index of the project is made: a suggestion does not wait
//! for it. The mark after the suggestion tells what went, on hover.
//!
//! Off until the person turns it on (the text around the caret goes to the
//! provider); *Suggest What Follows* asks once, even when it is off. A
//! private file (`.env`, a key…) has none.

use crate::ai::Step;
use crate::workbench::Workbench;
use egui::{Event, Key, Modifiers, Ui};
use std::sync::Arc;
use std::time::Duration;
use vyron_agent::context::{self, Project, Sent, Why};
use vyron_agent::door::{self, Back, Part, Question, Target};
use vyron_agent::index::Index;
use vyron_ai::{Event as AiEvent, Level as Thinking};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;
use vyron_panel::task::{Ended, Task};

/// How long after the last key the model is asked, in seconds.
pub(crate) const PAUSE: f64 = 0.6;
/// The most characters of the file before the caret sent with the question.
const BEFORE: usize = 6_000;
/// And after it.
const AFTER: usize = 2_000;
/// The lines before the caret whose names are looked for in the project.
const NEAR: usize = 40;
/// The most characters of what they use: the answer is wanted quickly.
const USED: usize = 4_000;
/// The most lines of a suggestion.
const MOST_LINES: usize = 8;
/// Where the caret is, in what the model reads.
const MARK: &str = "<CURSOR>";

/// What the model is told.
const SYSTEM: &str = "You complete code in an editor. The user sends a file \
with the marker <CURSOR> where the caret is. Reply with only the text to \
insert at the marker: no explanation, no markdown fence, nothing that is \
already before or after the marker. Usually the end of the line, or a few \
lines that finish the statement or the block; at most 8 lines. Keep the \
indentation of the file. Definitions from other files may come before it: \
use them as they are, never write them again. If nothing useful fits, reply \
with nothing.";

#[derive(Debug)]
enum State {
    /// Since when nothing was typed.
    Waiting { since: f64 },
    /// The model writes.
    Asking {
        /// The work writing it; forgetting it stops it.
        work: Task<(), Step>,
        /// What to say if the work stops before its end.
        lost: String,
        text: String,
    },
    /// What it proposes, shown after the caret.
    Shown(String),
}

/// A suggestion, from the moment it waits to be asked to the moment it is
/// taken or left.
#[derive(Debug)]
pub(crate) struct Inline {
    /// The document.
    doc: DocumentId,
    /// Its version when the caret was there.
    version: TextVersion,
    /// The caret, in characters.
    at: usize,
    /// The length of the document, in characters.
    len: usize,
    /// Asked with the command: what goes wrong is said.
    asked: bool,
    /// The line before the caret, and the lines after it: what the model
    /// should not write again.
    before: String,
    after: String,
    /// What went to the model.
    sent: Vec<Sent>,
    state: State,
}

impl Inline {
    /// The suggestion shown in this document, at this caret.
    pub(crate) fn shown(&self, doc: DocumentId, version: TextVersion, at: usize) -> Option<&str> {
        match &self.state {
            State::Shown(text) if self.doc == doc && self.version == version && self.at == at => {
                Some(text)
            }
            _ => None,
        }
    }
}

/// Whether a suggestion can follow the caret: one caret, nothing selected,
/// nothing but blanks after it on its line.
fn fits(doc: &crate::document::Document) -> bool {
    let b = &doc.buffer;
    if b.caret_count() != 1 || !b.selection().is_empty() {
        return false;
    }
    let rope = b.rope();
    let at = b.selection().head;
    let line = rope.char_to_line(at);
    let end = rope.line_to_char(line) + rope.line_len(line);
    rope.slice(at, end).trim().is_empty()
}

/// The last lines of a text, the last one first: what the caret is near
/// is looked for before the rest.
fn nearest(before: &str) -> String {
    let lines: Vec<&str> = before.lines().rev().take(NEAR).collect();
    lines.join("\n")
}

/// What the model wrote, as it is shown: its code without fences, without
/// what is already before the caret on its line or after it in the file,
/// at most [`MOST_LINES`] lines.
pub(crate) fn clean(answer: &str, before: &str, after: &str) -> String {
    let mut text = crate::ai_edit::code_of(answer).replace(MARK, "");
    text = text.replace("\r\n", "\n");
    // The line written again from its start.
    if !before.trim().is_empty() {
        if let Some(rest) = text.strip_prefix(before) {
            text = rest.to_owned();
        } else if let Some(rest) = text.trim_start().strip_prefix(before.trim_start()) {
            text = rest.to_owned();
        }
    }
    // On an empty line, the model may indent again what is indented.
    if before.trim().is_empty() && !before.is_empty() {
        let first_indent: String = text
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        if first_indent.starts_with(before) {
            text = text[before.len()..].to_owned();
        }
    }
    let mut lines: Vec<&str> = text.lines().take(MOST_LINES).collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    // The lines that already follow the caret.
    let next: Vec<&str> = after
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(MOST_LINES)
        .collect();
    for k in (1..=lines.len().min(next.len())).rev() {
        let tail = &lines[lines.len() - k..];
        if tail
            .iter()
            .zip(&next[..k])
            .all(|(a, b)| a.trim() == b.trim())
        {
            lines.truncate(lines.len() - k);
            break;
        }
    }
    let text = lines.join("\n");
    let text = text.trim_end();
    if text.trim().is_empty() {
        String::new()
    } else {
        text.to_owned()
    }
}

impl Workbench {
    /// Turns the suggestions as you type on or off.
    pub(crate) fn toggle_inline(&mut self) {
        let on = !self.config.settings.ai.inline;
        self.change_settings(|s| s.ai.inline = on);
        if !on {
            self.ai.inline = None;
        }
        let t = self.strings();
        self.say(
            Level::Info,
            if on { t.inline_on } else { t.inline_off }.to_owned(),
        );
    }

    /// Asks now what may follow the caret.
    pub(crate) fn suggest_now(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        if !fits(&self.docs[index]) {
            return;
        }
        self.ai.inline = Some(self.waiting(index, true, f64::NEG_INFINITY));
        self.ask_inline(index);
        self.focus_editor = true;
    }

    fn waiting(&self, index: usize, asked: bool, since: f64) -> Inline {
        let doc = &self.docs[index];
        let rope = doc.buffer.rope();
        let at = doc.buffer.selection().head;
        let line = rope.char_to_line(at);
        let start = rope.line_to_char(line);
        let end_after = rope.len_chars().min(at + AFTER);
        Inline {
            doc: doc.id,
            version: doc.buffer.version(),
            at,
            len: rope.len_chars(),
            asked,
            before: rope.slice(start, at),
            after: rope.slice(at, end_after),
            sent: Vec::new(),
            state: State::Waiting { since },
        }
    }

    /// Asks the model, for the suggestion waiting in this document.
    fn ask_inline(&mut self, index: usize) {
        let t = self.strings();
        let mut provider = self.provider();
        let asked = self.ai.inline.as_ref().is_some_and(|s| s.asked);
        if let Some(path) = &self.docs[index].path
            && crate::ai_private::is_private(path)
        {
            let why = fill(t.ai_inline_private, &[&crate::ai_private::name(path)]);
            self.ai.inline = None;
            if asked {
                self.say(Level::Info, why);
            }
            return;
        }
        if provider.entry.needs_key && provider.key.is_none() {
            self.ai.inline = None;
            if asked {
                let entry = provider.entry;
                self.say(
                    Level::Warn,
                    fill(t.ai_key_missing, &[&entry.name, &entry.key_variable]),
                );
            }
            return;
        }
        if provider.model.is_empty()
            && let crate::ai::Models::Known(_, Ok(list)) = &self.ai.assistant.models
            && let Some(first) = vyron_ai::first_model(provider.entry, list)
        {
            provider.model = first;
        }
        // A suggestion is wanted quickly: the model thinks little.
        provider.level = Thinking::Low;
        let root = self.open_root();
        let project = root.as_deref().map(|root| {
            let names = self.names_index(root);
            self.make_index(&names);
            (names, self.explorer.exclude.clone(), self.unsaved_in(root))
        });
        let doc = &self.docs[index];
        let rel = |root| vyron_understand::memory::key(root, doc.path.as_ref()?);
        let place = root.as_deref().and_then(rel);
        let name = doc.title();
        // Its text is read and its secrets looked for aside: not while the
        // person types.
        let rope = doc.buffer.rope().clone();
        let at = doc.buffer.selection().head;
        let language = doc.language.name().to_lowercase();
        let head = format!("File: {name} ({language})\n```{language}\n");
        let most = provider.entry.prompt_limit;
        let back = Back::Code {
            damaged: t.ai_secret_lost.to_owned(),
            into: Target::Caret,
        };
        let no_model = t.ai_no_model;
        let provider_name = crate::ai::provider_name(provider.entry, t);
        let lost = fill(t.task_lost, &[&provider_name]);
        let file = place;
        let work = Task::spawn("vyron-suggestion", &self.repaint, move |w| {
            let send = |event: AiEvent| w.send(Step::Said(event));
            if !vyron_ai::choose_model(&mut provider) {
                send(AiEvent::Error(fill(no_model, &[&provider_name])));
                return;
            }
            let text: Arc<str> = rope.text().into();
            let part = |from, to| crate::ai::bytes_of(&text, from..to);
            let around = part(at.saturating_sub(BEFORE), at + AFTER);
            let (lines, of) = (text[around.clone()].lines().count(), text.lines().count());
            let mut sent = vec![Sent {
                path: file.clone().unwrap_or(name),
                why: Why::Around,
                lines,
                of,
            }];
            let mut parts = Vec::new();
            if let (Some((names, exclude, open)), Some(file)) = (&project, &file)
                && names.is_ready()
            {
                let project = Project {
                    exclude,
                    open,
                    index: names,
                    quick: true,
                };
                let others = SYSTEM.len() + head.len() + text[around.clone()].len();
                let room = context::room(most, others, USED);
                let near = nearest(&text[..part(at, at).start]);
                let here = (file.as_str(), &text, around);
                let used = context::used(&project, &near, here, w.stop_flag());
                let used = context::beside(used, room);
                parts = used.parts;
                sent.extend(used.sent);
            }
            w.send(Step::Sent(sent));
            parts.extend([
                head.into(),
                Part::cut(text.clone(), part(at.saturating_sub(BEFORE), at)),
                MARK.into(),
                Part::cut(text.clone(), part(at, at + AFTER)),
                "\n```".into(),
            ]);
            let question = Question::new(SYSTEM, parts);
            door::ask(&provider, &question, &back, w.stop_flag(), send);
        });
        if let Some(s) = self.ai.inline.as_mut() {
            s.state = State::Asking {
                work,
                lost,
                text: String::new(),
            }
        }
    }

    /// Makes the index of the project, for the suggestions to come.
    fn make_index(&mut self, index: &Arc<Index>) {
        if self
            .ai
            .indexing
            .as_mut()
            .is_some_and(|w| w.poll().is_some())
        {
            self.ai.indexing = None;
        }
        if self.ai.indexing.is_some() || index.is_ready() {
            return;
        }
        let (index, exclude) = (index.clone(), self.explorer.exclude.clone());
        let work = Task::spawn("vyron-index", &self.repaint, move |w| {
            index.refresh(&exclude, w.stop_flag());
        });
        self.ai.indexing = Some(work);
    }

    /// Takes what the model wrote.
    pub(crate) fn inline_poll(&mut self) {
        let Some(s) = self.ai.inline.as_mut() else {
            return;
        };
        let State::Asking { work, lost, text } = &mut s.state else {
            return;
        };
        let mut events = work.items();
        let ended = work.poll();
        if ended.is_some() {
            // What it sent just before it ended.
            events.extend(work.items());
        }
        let mut end = false;
        let mut error = None;
        for event in events {
            let event = match event {
                Step::Sent(sent) => {
                    s.sent = sent;
                    continue;
                }
                Step::Said(event) => event,
            };
            match event {
                AiEvent::Text(piece) if !end && error.is_none() => text.push_str(&piece),
                AiEvent::Done => end = true,
                AiEvent::Error(e) if !end => error = error.or(Some(e)),
                _ => {}
            }
        }
        match ended {
            // A suggestion whose work stopped before its end is not shown:
            // a part of it would be wrong code.
            Some(Ended::Lost) if !end && error.is_none() => error = Some(lost.clone()),
            Some(_) => end = true,
            None => {}
        }
        // Enough lines: the rest would not be shown.
        if !end && error.is_none() && text.lines().count() > MOST_LINES + 2 {
            work.stop();
            end = true;
        }
        if let Some(e) = error {
            let asked = s.asked;
            self.ai.inline = None;
            if asked {
                self.say(Level::Warn, e);
            }
            return;
        }
        if end {
            let shown = clean(text, &s.before, &s.after);
            if shown.is_empty() {
                self.ai.inline = None;
            } else {
                s.state = State::Shown(shown);
            }
        }
    }

    /// Puts the suggestion in the document, the caret after it.
    fn take_inline(&mut self, index: usize) {
        let Some(s) = self.ai.inline.take() else {
            return;
        };
        let doc = &mut self.docs[index];
        let Some(text) = s
            .shown(doc.id, doc.buffer.version(), doc.buffer.selection().head)
            .map(str::to_owned)
        else {
            return;
        };
        let at = s.at;
        doc.buffer.apply_edits(&[(at..at, text.clone())]);
        doc.buffer.set_caret(at + text.chars().count(), false);
        doc.view.scroll_to_caret = true;
    }
}

/// What went to the model, a line each.
fn told(sent: &[Sent], t: &Strings) -> String {
    let rows = sent.iter().map(|s| vyron_panels::sent::sent_row(s, t));
    let rows: Vec<String> = std::iter::once(fill(t.sent_inline, &[&sent.len()]))
        .chain(rows)
        .collect();
    rows.join("\n")
}

/// Before the editor draws: Tab takes the suggestion, Escape leaves it;
/// the editor is told what to draw.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize) {
    let doc = &wb.docs[index];
    let shown = wb.ai.inline.as_ref().and_then(|s| {
        let text = s.shown(doc.id, doc.buffer.version(), doc.buffer.selection().head)?;
        Some((text.to_owned(), &s.sent))
    });
    let note = shown.as_ref().map(|(_, sent)| told(sent, wb.strings()));
    let shown = shown.map(|(text, _)| (doc.buffer.selection().head, text));
    let editor = crate::editor::id(doc.id, wb.navigation.pane);
    let focused = ui.memory(|m| m.focused()) == Some(editor);
    let mut take = false;
    let mut leave = false;
    if shown.is_some() && focused {
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE => {
                    take = true;
                    false
                }
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE => {
                    leave = true;
                    false
                }
                _ => true,
            });
        });
    }
    if take {
        wb.take_inline(index);
    } else if leave {
        wb.ai.inline = None;
    }
    let view = &mut wb.docs[index].view;
    view.ghost = if take || leave { None } else { shown };
    view.ghost_note = note.unwrap_or_default();
}

/// After the editor drew: a key typed starts the wait; once it is over,
/// the model is asked. A suggestion follows what is typed of it.
pub(crate) fn after_editor(wb: &mut Workbench, ui: &Ui, index: usize, out: &crate::editor::Output) {
    let now = ui.input(|i| i.time);
    let doc = &wb.docs[index];
    let (id, version, caret) = (doc.id, doc.buffer.version(), doc.buffer.selection().head);
    if let Some(s) = wb.ai.inline.as_mut()
        && s.doc == id
        && (s.version != version || s.at != caret)
    {
        // What was typed, and only that, is the start of the suggestion:
        // the rest stays.
        let rope = doc.buffer.rope();
        let typed = (out.changed && caret > s.at && rope.len_chars() == s.len + (caret - s.at))
            .then(|| rope.slice(s.at, caret));
        let kept = match (&mut s.state, typed) {
            (State::Shown(text), Some(typed)) => match text.strip_prefix(typed.as_str()) {
                Some(rest) if !rest.is_empty() => {
                    *text = rest.to_owned();
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if kept {
            s.version = version;
            s.len = rope.len_chars();
            s.at = caret;
        } else {
            wb.ai.inline = None;
        }
    }
    if out.focused && wb.ai.inline.as_ref().is_some_and(|s| s.doc != id) {
        wb.ai.inline = None;
    }
    if wb.ai.inline.is_none()
        && wb.config.settings.ai.inline
        && out.changed
        && out.focused
        && wb.ai.edit.is_none()
        && fits(&wb.docs[index])
    {
        wb.ai.inline = Some(wb.waiting(index, false, now));
    }
    if let Some(Inline {
        state: State::Waiting { since },
        ..
    }) = wb.ai.inline
    {
        let left = PAUSE - (now - since);
        if left > 0.0 {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(left + 0.01));
        } else {
            wb.ask_inline(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_is_only_what_is_missing() {
        // As it is.
        assert_eq!(clean("a + b\n", "    ", "\n}\n"), "a + b");
        // Without its fence.
        assert_eq!(clean("```rust\na + b\n```", "    ", ""), "a + b");
        // The line written again from its start.
        assert_eq!(
            clean("    let total = a + b;", "    let total = ", ""),
            "a + b;"
        );
        assert_eq!(
            clean("let total = a + b;", "    let total = ", ""),
            "a + b;"
        );
        // Indented again on an indented empty line.
        assert_eq!(clean("    return x;", "    ", ""), "return x;");
        // The lines that already follow are not written twice.
        assert_eq!(
            clean("a + b\n}\n", "    ", "\n}\n\nfn next() {}\n"),
            "a + b"
        );
        // Not more than eight lines.
        let long: String = (0..20).map(|i| format!("line{i}\n")).collect();
        assert_eq!(clean(&long, "", "").lines().count(), 8);
        // Nothing to propose.
        assert_eq!(clean("```\n\n```", "", ""), "");
        assert_eq!(clean("<CURSOR>", "x", ""), "");
    }

    #[test]
    fn a_suggestion_whose_work_stops_unexpectedly_is_not_shown() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.new_document();
        wb.docs[0].buffer.insert("fn main() {\n    ");
        let mut inline = wb.waiting(0, true, 0.0);
        inline.state = State::Asking {
            work: Task::spawn("vyron-test-lost-suggestion", &Default::default(), |w| {
                w.send(Step::Said(AiEvent::Text("let total = nora.".into())));
                panic!("a bug while writing")
            }),
            lost: "« Nora » stopped".into(),
            text: String::new(),
        };
        wb.ai.inline = Some(inline);
        let start = std::time::Instant::now();
        while wb.ai.inline.is_some() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still asking"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.inline_poll();
        }
        // Nothing shown; asked with the command, it says why.
        assert_eq!(
            wb.message.as_ref().map(|m| m.text.as_str()),
            Some("« Nora » stopped")
        );
    }
}
