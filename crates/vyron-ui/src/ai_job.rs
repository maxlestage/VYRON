//! A question asked to the model on behalf of a tool: the job is in
//! `vyron-panel`, the asking here, with the provider of the settings.

pub use vyron_panel::ai_job::*;

use crate::workbench::Workbench;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use vyron_ai::{Event, Message, Role};
use vyron_core::i18n::fill;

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
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let repaint = self.repaint.clone();
        let no_model = t.ai_no_model;
        let provider_name = crate::ai::provider_name(provider.entry, t);
        let mut provider = provider;
        let spawned = std::thread::Builder::new()
            .name("vyron-ai-job".into())
            .spawn(move || {
                let send = |event: Event| {
                    let _ = sender.send(event);
                    if let Some(ctx) = repaint.get() {
                        ctx.request_repaint();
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
                vyron_ai::stream(&provider, &messages, &stop, send);
                send(Event::Done);
            });
        match spawned {
            Ok(_) => AiJob::streaming(events, cancel),
            Err(e) => AiJob::failed(e.to_string()),
        }
    }
}
