//! A question asked to the model on behalf of a tool: the job is in
//! `vyron-panel`, the asking here, with the provider of the settings.

pub use vyron_panel::ai_job::*;

use crate::workbench::Workbench;
use std::path::Path;
use std::sync::Arc;
use vyron_agent::door::{self, Back, Part, Question, Target};
use vyron_ai::Event;
use vyron_core::i18n::fill;
use vyron_panel::task::Task;

impl Workbench {
    /// Asks the model of the settings one question. Its answer is to be
    /// read: the secrets hidden from the model do not come back in it.
    pub(crate) fn ask_ai(&mut self, system: &str, question: String) -> AiJob {
        self.ask_question(system, vec![question.into()], None, None)
    }

    /// Asks it about some lines of a file.
    pub(crate) fn ask_ai_about(&mut self, system: &str, q: AboutFile) -> AiJob {
        let pieces = q.pieces();
        let text: Arc<str> = q.text.into();
        let mut parts = vec![q.before.into()];
        for (told, piece) in pieces {
            let part = Part::cut(text.clone(), piece);
            parts.push(told.into());
            parts.push(if q.rewrites { part.replaced() } else { part });
        }
        parts.push(q.after.into());
        let into = q.rewrites.then_some(Target::Same);
        self.ask_question(system, parts, into, Some(&q.file))
    }

    /// Asks it a question made of these parts. `into`: the answer becomes
    /// code there, the secrets hidden from the model are put back in it. `file`:
    /// where the text is from; a private one asks the person first.
    pub(crate) fn ask_question(
        &mut self,
        system: &str,
        parts: Vec<Part>,
        into: Option<Target>,
        file: Option<&Path>,
    ) -> AiJob {
        let t = self.strings();
        let provider = self.provider();
        if provider.entry.needs_key && provider.key.is_none() {
            let entry = provider.entry;
            return AiJob::failed(fill(t.ai_key_missing, &[&entry.name, &entry.key_variable]));
        }
        let question = Question::new(system, parts).limit(provider.entry.prompt_limit);
        let back = match into {
            Some(into) => Back::Code {
                damaged: t.ai_secret_lost.to_owned(),
                into,
            },
            None => Back::Text,
        };
        let leave = self.leave(file, &provider);
        let provider_name = crate::ai::provider_name(provider.entry, t);
        let lost = fill(t.task_lost, &[&provider_name]);
        let mut provider = provider;
        let work = Task::spawn("vyron-ai-job", &self.repaint, move |w| {
            // The tools read the answer only: not the reasoning of the model,
            // nor its count of tokens.
            let send = |event: Event| {
                if let Some(piece) = piece(event) {
                    w.send(piece);
                }
            };
            if let Err(why) = leave.ready(&mut provider, w.stop_flag(), t) {
                send(Event::Error(why));
                return;
            }
            w.send(Piece::Sent(question.told()));
            door::ask(&provider, &question, &back, w.stop_flag(), send);
            send(Event::Done);
        });
        AiJob::running(work, lost)
    }
}

/// What a tool is told of an event of the answer, if anything.
fn piece(event: Event) -> Option<Piece> {
    match event {
        Event::Text(text) => Some(Piece::Text(text)),
        Event::Done => Some(Piece::Done),
        Event::Error(e) => Some(Piece::Error(e)),
        Event::Thinking(_) | Event::Usage(..) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_told_the_answer_and_neither_the_reasoning_nor_the_tokens() {
        assert_eq!(
            piece(Event::Text("Bonjour".into())),
            Some(Piece::Text("Bonjour".into()))
        );
        assert_eq!(piece(Event::Done), Some(Piece::Done));
        assert_eq!(
            piece(Event::Error("no network".into())),
            Some(Piece::Error("no network".into()))
        );
        assert_eq!(piece(Event::Thinking("Nora asks…".into())), None);
        assert_eq!(piece(Event::Usage(12, 34)), None);
    }
}
