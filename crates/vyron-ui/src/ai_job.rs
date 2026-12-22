//! A question asked to the model on behalf of a tool: the job is in
//! `vyron-panel`, the asking here, with the provider of the settings.

pub use vyron_panel::ai_job::*;

use crate::workbench::Workbench;
use vyron_ai::{Event, Message, Role};
use vyron_core::i18n::fill;
use vyron_panel::task::Task;

impl Workbench {
    /// Asks the model of the settings one question.
    pub(crate) fn ask_ai(&mut self, system: &str, question: String) -> AiJob {
        let t = self.strings();
        let provider = self.provider();
        if provider.entry.needs_key && provider.key.is_none() {
            let entry = provider.entry;
            return AiJob::failed(fill(t.ai_key_missing, &[&entry.name, &entry.key_variable]));
        }
        let mut messages = vec![
            Message::new(Role::System, system.to_owned()),
            Message::new(Role::User, question),
        ];
        crate::ai::fit(&mut messages, provider.entry.prompt_limit);
        let no_model = t.ai_no_model;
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
            if provider.model.is_empty() {
                let first = vyron_ai::models(&provider)
                    .ok()
                    .and_then(|list| list.into_iter().next())
                    .or_else(|| vyron_ai::usual_models(provider.entry).into_iter().next());
                match first {
                    Some(m) => provider.model = m.id,
                    None => {
                        send(Event::Error(fill(no_model, &[&provider_name])));
                        return;
                    }
                }
            }
            vyron_ai::stream(&provider, &messages, w.stop_flag(), send);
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
