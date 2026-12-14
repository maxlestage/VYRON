//! A question asked to the model on behalf of a tool (Database Studio,
//! Security Scanner…): one question, one answer written as it comes,
//! without the assistant's conversation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use vyron_ai::Event;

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
    pub fn failed(error: String) -> AiJob {
        AiJob {
            answer: String::new(),
            error: Some(error),
            done: true,
            events: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A job whose answer comes in `events`; setting `cancel` stops it.
    pub fn streaming(events: Receiver<Event>, cancel: Arc<AtomicBool>) -> AiJob {
        AiJob {
            answer: String::new(),
            error: None,
            done: false,
            events: Some(events),
            cancel,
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

/// Whether the model is still writing its answer.
pub fn writing(job: Option<&AiJob>) -> bool {
    job.is_some_and(|j| !j.done)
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
