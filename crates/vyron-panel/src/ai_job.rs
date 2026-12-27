//! A question asked to the model on behalf of a tool (Database Studio,
//! Security Scanner…): one question, one answer written as it comes,
//! without the assistant's conversation. What speaks to the model is the
//! window: here come only the pieces of its answer.

use crate::look::Palette;
use crate::task::{Ended, Task};
use egui::{RichText, Ui};
use vyron_core::Strings;

/// What comes of an answer as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// What leaves for the model, its secrets hidden.
    Sent(String),
    /// Its next words.
    Text(String),
    /// It is complete.
    Done,
    /// It went wrong: why, in a sentence.
    Error(String),
}

/// A question about some lines of a file (see
/// [`Host::ask_ai_about`](crate::host::Host::ask_ai_about)): the whole file
/// is given, so that a secret these lines cut in two is known.
pub struct AboutFile {
    /// The file. A private one asks the person first.
    pub file: std::path::PathBuf,
    /// What is said before the lines.
    pub before: String,
    /// The text of the file.
    pub text: String,
    /// The lines, in bytes.
    pub piece: std::ops::Range<usize>,
    /// What is said after them.
    pub after: String,
    /// The answer takes the place of these lines: the secrets hidden from
    /// the model are put back in it.
    pub rewrites: bool,
    /// The number of the first line, when each is told with its own.
    pub numbered: Option<usize>,
}

impl AboutFile {
    /// The lines in pieces of the text, each with what is told before it.
    pub fn pieces(&self) -> Vec<(String, std::ops::Range<usize>)> {
        let Some(first) = self.numbered else {
            return vec![(String::new(), self.piece.clone())];
        };
        let mut at = self.piece.start;
        let lines = self.text.get(self.piece.clone()).unwrap_or_default();
        lines
            .split_inclusive('\n')
            .enumerate()
            .map(|(i, line)| {
                let from = at;
                at += line.len();
                (format!("{:>5} | ", first + i), from..at)
            })
            .collect()
    }
}

/// What a secret the model did not see is in its answer.
const DOTS: &str = "••••";

/// Whether an answer has dots in place of a secret: the person's own words
/// (`asked`) had none. Run or saved so, it would use them for the secret.
pub fn hides_secret(answer: &str, asked: &str) -> bool {
    answer.contains(DOTS) && !asked.contains(DOTS)
}

/// A question being answered, or answered.
pub struct AiJob {
    /// What left for the model, its secrets hidden, once it did.
    pub sent: Option<String>,
    /// The answer so far.
    pub answer: String,
    /// What went wrong, if anything.
    pub error: Option<String>,
    /// Whether the answer is complete (or failed).
    pub done: bool,
    /// The work writing the answer; forgetting it stops it.
    work: Option<Task<(), Piece>>,
    /// What to say if the work stops before the end of the answer.
    lost: String,
}

impl AiJob {
    /// A job that failed before it started.
    pub fn failed(error: String) -> AiJob {
        AiJob {
            sent: None,
            answer: String::new(),
            error: Some(error),
            done: true,
            work: None,
            lost: String::new(),
        }
    }

    /// A job whose answer `work` sends as it comes; `lost` is what to say
    /// if the work stops before the end of the answer.
    pub fn running(work: Task<(), Piece>, lost: String) -> AiJob {
        AiJob {
            sent: None,
            answer: String::new(),
            error: None,
            done: false,
            work: Some(work),
            lost,
        }
    }

    /// A job already answered, with this text (tests, replays).
    pub fn answered(text: &str) -> AiJob {
        AiJob {
            sent: None,
            answer: text.to_owned(),
            error: None,
            done: true,
            work: None,
            lost: String::new(),
        }
    }

    /// Takes what came of the answer; true when something changed.
    pub fn poll(&mut self) -> bool {
        let Some(work) = &mut self.work else {
            return false;
        };
        let mut pieces = work.items();
        let ended = work.poll();
        if ended.is_some() {
            // What it sent just before it ended.
            pieces.extend(work.items());
        }
        let mut changed = false;
        for piece in pieces {
            match piece {
                Piece::Sent(text) => {
                    self.sent = Some(text);
                    changed = true;
                }
                Piece::Text(text) => {
                    self.answer.push_str(&text);
                    changed = true;
                }
                Piece::Done => {
                    self.done = true;
                    changed = true;
                }
                Piece::Error(e) => {
                    self.error = Some(e);
                    self.done = true;
                    changed = true;
                }
            }
        }
        if let Some(ended) = ended {
            // A work that stopped before the end of the answer says so,
            // rather than pass a part of it for the whole.
            if ended == Ended::Lost && !self.done {
                self.error = Some(self.lost.clone());
            }
            self.done = true;
            changed = true;
        }
        if self.done {
            self.work = None;
        }
        changed
    }

    /// Stops the answer.
    pub fn stop(&mut self) {
        // Forgotten, the work is told to stop.
        self.work = None;
        self.done = true;
    }

    /// The first fenced block of code of the answer (```sql … ```), or
    /// the whole answer when it has none.
    pub fn code(&self) -> String {
        first_code(&self.answer)
    }
}

/// What left for the model with a question, folded: all of it, each secret
/// shown as dots. Every tool that asks shows it.
pub fn sent(ui: &mut Ui, job: &AiJob, t: &Strings, colors: &Palette) {
    let Some(text) = &job.sent else {
        return;
    };
    let small = |text: &str| RichText::new(text).size(12.0).color(colors.text_muted);
    egui::CollapsingHeader::new(small(t.sent_text))
        .id_salt("vyron-ai-job-sent")
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("vyron-ai-job-sent-text")
                .max_height(200.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(egui::Label::new(small(text).monospace()).wrap());
                });
        });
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

    fn wait(job: &mut AiJob) {
        let start = std::time::Instant::now();
        while !job.done {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still writing"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            job.poll();
        }
    }

    #[test]
    fn an_answer_comes_whole_even_what_was_sent_as_it_ended() {
        let work = crate::task::Task::spawn("vyron-test-answer", &Default::default(), |w| {
            for piece in ["Bonjour ", "Nora", "."] {
                w.send(Piece::Text(piece.into()));
            }
            w.send(Piece::Done);
        });
        let mut job = AiJob::running(work, "lost".into());
        wait(&mut job);
        assert_eq!(job.answer, "Bonjour Nora.");
        assert_eq!(job.error, None);
    }

    #[test]
    fn an_answer_whose_work_stops_unexpectedly_is_not_taken_for_whole() {
        let work = crate::task::Task::spawn("vyron-test-lost-answer", &Default::default(), |w| {
            w.send(Piece::Text("Bonjour".into()));
            panic!("a bug while writing")
        });
        let mut job = AiJob::running(work, "« Pollinations » stopped".into());
        wait(&mut job);
        assert_eq!(job.answer, "Bonjour");
        assert_eq!(job.error.as_deref(), Some("« Pollinations » stopped"));
    }

    #[test]
    fn an_answer_stopped_stops_its_work() {
        let (seen_tx, seen) = std::sync::mpsc::channel();
        let work =
            crate::task::Task::spawn("vyron-test-stop-answer", &Default::default(), move |w| {
                while !w.stopped() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                let _ = seen_tx.send(());
            });
        let mut job = AiJob::running(work, String::new());
        job.stop();
        assert!(job.done && job.error.is_none());
        seen.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
    }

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
