//! A question asked to the model on behalf of a tool (Database Studio,
//! Security Scanner…): one question, one answer written as it comes,
//! without the assistant's conversation.

use crate::workbench::Workbench;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use vyron_ai::{Event, Message, Role};
use vyron_core::i18n::fill;

/// A question being answered, or answered.
pub struct AiJob {
    /// The answer so far.
    pub answer: String,
    /// What went wrong, if anything.
    pub error: Option<String>,
    /// Whether the answer is complete (or failed).
    pub done: bool,
    events: Option<Receiver<Event>>,
    cancel: Arc<AtomicBool>,
}

impl AiJob {
    /// A job that failed before it started.
    fn failed(error: String) -> AiJob {
        AiJob {
            answer: String::new(),
            error: Some(error),
            done: true,
            events: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A job already answered, with this text (tests, replays).
    pub fn answered(text: &str) -> AiJob {
        AiJob {
            answer: text.to_owned(),
            error: None,
            done: true,
            events: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Takes what came of the answer; true when something changed.
    pub fn poll(&mut self) -> bool {
        let Some(events) = &self.events else {
            return false;
        };
        let mut changed = false;
        loop {
            match events.try_recv() {
                Ok(Event::Text(piece)) => {
                    self.answer.push_str(&piece);
                    changed = true;
                }
                Ok(Event::Thinking(_) | Event::Usage(..)) => {}
                Ok(Event::Done) => {
                    self.done = true;
                    changed = true;
                }
                Ok(Event::Error(e)) => {
                    self.error = Some(e);
                    self.done = true;
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.done = true;
                    changed = true;
                    break;
                }
            }
        }
        if self.done {
            self.events = None;
        }
        changed
    }

    /// Stops the answer.
    pub fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.done = true;
        self.events = None;
    }

    /// The first fenced block of code of the answer (```sql … ```), or
    /// the whole answer when it has none.
    pub fn code(&self) -> String {
        first_code(&self.answer)
    }
}

impl Drop for AiJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The first fenced block of code of a text, or the text.
pub fn first_code(text: &str) -> String {
    if let Some(start) = text.find("```") {
        let after = &text[start + 3..];
        // The language named after the fence.
        let body = after.split_once('\n').map_or("", |(_, b)| b);
        let end = body.find("```").unwrap_or(body.len());
        // Blank lines around go, the indentation of the first line stays.
        let code = body[..end].trim_end();
        let first = code
            .char_indices()
            .take_while(|(_, c)| c.is_whitespace())
            .filter(|(_, c)| *c == '\n')
            .last()
            .map_or(0, |(i, _)| i + 1);
        return code[first..].to_owned();
    }
    text.trim().to_owned()
}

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
            Ok(_) => AiJob {
                answer: String::new(),
                error: None,
                done: false,
                events: Some(events),
                cancel,
            },
            Err(e) => AiJob::failed(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_code_of_an_answer() {
        assert_eq!(
            first_code("Here:\n```sql\nSELECT 1;\n```\nDone."),
            "SELECT 1;"
        );
        assert_eq!(first_code("  SELECT 2  "), "SELECT 2");
        assert_eq!(first_code("```\nx\n"), "x");
        assert_eq!(first_code("```py\n\n    return x\n\n```"), "    return x");
    }
}
