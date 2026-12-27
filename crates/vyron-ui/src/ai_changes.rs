//! The changes of the project read by the AI: the message of the next commit
//! and AI Review. Git is asked away from the window, what goes is chosen by
//! [`context`], and the person sees what went, file by file.

use crate::ai_job::AiJob;
use crate::ai_tools::{DIFF_LIMIT, cut};
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::{RichText, Ui};
use std::path::PathBuf;
use vyron_agent::context::{self, Sent, Why};
use vyron_agent::door::{Part, SLOT, filled_with};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_git::Repo;
use vyron_panel::task::{Ended, Task};

/// The most said of the last commits, and of the new files.
const SAID_LIMIT: usize = 3_000;

/// A question about the changes, ready to go.
pub struct Ready {
    parts: Vec<Part>,
    sent: Vec<Sent>,
    size: Size,
}

/// A question about the changes that went, or could not.
struct Asked {
    sent: Vec<Sent>,
    size: Size,
    job: AiJob,
}

/// Files changed, lines added and removed.
pub type Size = (usize, usize, usize);
/// What a reading gives: a question, or what to say.
type Read = Result<Ready, (Level, String)>;

/// The changes being read; or why there is nothing to ask.
pub type Reading = Task<Read>;

/// Files changed, lines added and removed, in a unified diff.
pub(crate) fn diff_size(diff: &str) -> Size {
    let mut files = 0;
    let (mut added, mut removed) = (0, 0);
    for l in diff.lines() {
        if l.starts_with("diff --git ") {
            files += 1;
        } else if l.starts_with('+') && !l.starts_with("+++") {
            added += 1;
        } else if l.starts_with('-') && !l.starts_with("---") {
            removed += 1;
        }
    }
    (files, added, removed)
}

/// The changes in place of the [`SLOT`] of `question`, in a request that
/// takes `limit` characters and says `system` too.
fn ready(question: &str, system: &str, diff: &str, limit: usize) -> Ready {
    let others = question.chars().count() + system.chars().count();
    let room = context::room(limit, others, DIFF_LIMIT);
    let chosen = context::choose(context::changes(diff), room);
    Ready {
        parts: filled_with(question, chosen.parts),
        sent: chosen.sent,
        size: diff_size(diff),
    }
}

impl Workbench {
    /// Reads the repository of the project away from the window, for a
    /// question about its changes.
    fn read_changes(&self, read: impl FnOnce(&Repo) -> Read + Send + 'static) -> Reading {
        let none = self.git_no_repo(self.strings().ax_no_repo);
        let root: Option<PathBuf> = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        Task::spawn("vyron-ai-changes", &self.repaint, move |_| {
            let repo = root.and_then(|root| Repo::discover(&root));
            read(&repo.ok_or((Level::Info, none))?)
        })
    }

    /// Writes the message of the next commit from the changes.
    pub(crate) fn ai_commit_message(&mut self) {
        let t = self.strings();
        let limit = self.provider().entry.prompt_limit;
        self.ai.tools.commit_sent.clear();
        self.ai.tools.commit_reading = Some(self.read_changes(move |repo| {
            let changes = |args: &[&str]| repo.changes(args).unwrap_or_default();
            // What is staged; else all of it; else, before the first commit,
            // what Git follows.
            let diff = [&["--cached"][..], &["HEAD"], &[]]
                .into_iter()
                .map(changes)
                .find(|d| !d.trim().is_empty())
                .unwrap_or_default();
            let new = repo.new_files().unwrap_or_default();
            if diff.is_empty() && new.trim().is_empty() {
                return Err((Level::Info, t.git_clean.to_owned()));
            }
            let style = repo
                .output(&["log", "--format=%s", "-10"])
                .map(|o| String::from_utf8_lossy(&o).into_owned())
                .unwrap_or_default();
            let style = cut(style.trim(), SAID_LIMIT);
            let new = cut(new.trim(), SAID_LIMIT);
            let question = fill(t.ax_commit_question, &[&style, &new, &SLOT]);
            Ok(ready(&question, t.ax_commit_system, &diff, limit))
        }));
    }

    /// Sends the changes to be reviewed.
    pub(crate) fn ask_review(&mut self) {
        let t = self.strings();
        let limit = self.provider().entry.prompt_limit;
        let base = self.ai.tools.review.base.trim().to_owned();
        let base = if base.is_empty() {
            "HEAD".to_owned()
        } else {
            base
        };
        let r = &mut self.ai.tools.review;
        r.size = None;
        r.sent.clear();
        r.findings.clear();
        r.job = None;
        r.read = false;
        self.ai.tools.review.reading = Some(self.read_changes(move |repo| {
            let diff = repo
                .changes(&["--unified=5", &base])
                .map_err(|e| (Level::Error, fill(t.ax_review_failed, &[&base, &e])))?;
            if diff.trim().is_empty() {
                return Err((Level::Info, fill(t.ax_review_nothing, &[&base])));
            }
            let question = fill(t.ax_review_question, &[&base, &SLOT]);
            Ok(ready(&question, t.ax_review_system, &diff, limit))
        }));
    }

    /// Asks what is ready, once Git answered.
    pub(crate) fn ai_changes_poll(&mut self) {
        let t = self.strings();
        let tools = &mut self.ai.tools;
        if let Some(read) = read(&mut tools.commit_reading, t.ax_commit_button, t)
            && let Some(asked) = self.ask_ready(read, t.ax_commit_system)
        {
            self.ai.tools.commit_sent = asked.sent;
            self.ai.tools.commit = Some(asked.job);
        }
        let review = &mut self.ai.tools.review;
        if let Some(read) = read(&mut review.reading, t.ax_review_title, t)
            && let Some(asked) = self.ask_ready(read, t.ax_review_system)
        {
            let review = &mut self.ai.tools.review;
            review.sent = asked.sent;
            review.size = Some(asked.size);
            review.job = Some(asked.job);
        }
    }

    fn ask_ready(&mut self, read: Read, system: &str) -> Option<Asked> {
        match read {
            Ok(ready) => {
                let job = self.ask_question(system, ready.parts, None, None);
                // Without a key, nothing went.
                let sent = if job.error.is_none() {
                    ready.sent
                } else {
                    Vec::new()
                };
                Some(Asked {
                    sent,
                    size: ready.size,
                    job,
                })
            }
            Err((level, why)) => {
                self.say(level, why);
                None
            }
        }
    }
}

/// What a reading gave, once it ended.
fn read(reading: &mut Option<Reading>, what: &str, t: &Strings) -> Option<Read> {
    let ended = reading.as_mut()?.poll()?;
    *reading = None;
    Some(match ended {
        Ended::Done(read) => read,
        Ended::Lost => Err((Level::Error, fill(t.task_lost, &[&what]))),
    })
}

/// The files whose changes went to the AI, folded: each one, why, and how
/// much of it.
pub(crate) fn sent_list(
    ui: &mut Ui,
    id: &str,
    sent: &[Sent],
    t: &'static Strings,
    colors: &Palette,
) {
    let whole = sent.iter().filter(|s| s.is_whole()).count();
    let title = fill(t.sent_files, &[&whole, &sent.len()]);
    sent_under(ui, id, title, sent, t, colors);
}

/// What went to the AI, folded under this title.
pub(crate) fn sent_under(
    ui: &mut Ui,
    id: &str,
    title: String,
    sent: &[Sent],
    t: &'static Strings,
    colors: &Palette,
) {
    if sent.is_empty() {
        return;
    }
    let small = |text: String| RichText::new(text).size(12.0);
    // A file of a tool or a private one is left out on purpose.
    let missing = |s: &&Sent| s.why == Why::Changed && !s.is_whole();
    if sent.iter().any(|s| missing(&s)) {
        ui.add(egui::Label::new(small(t.sent_short.to_owned()).color(colors.warning)).wrap());
    }
    let title = small(title).color(colors.text_muted);
    egui::CollapsingHeader::new(title)
        .id_salt(id)
        .show(ui, |ui| {
            let height = ui.text_style_height(&egui::TextStyle::Body);
            egui::ScrollArea::vertical()
                .id_salt((id, "list"))
                .max_height(160.0)
                .auto_shrink([false, true])
                .show_rows(ui, height, sent.len(), |ui, rows| {
                    for s in &sent[rows] {
                        let line = small(sent_row(s, t));
                        let line = line.color(if missing(&s) {
                            colors.warning
                        } else {
                            colors.text_muted
                        });
                        ui.add(egui::Label::new(line).truncate());
                    }
                });
        });
}

/// A file, why it went or not, and how much of it.
fn sent_row(s: &Sent, t: &Strings) -> String {
    let why = match s.why {
        Why::Changed => t.sent_changed,
        Why::Generated => t.sent_generated,
        Why::Private => t.sent_private,
        Why::Around => t.sent_around,
        Why::Used => t.sent_used,
        Why::Reported => t.sent_reported,
        Why::Remembered => t.sent_remembered,
        Why::Rules => t.sent_rules,
    };
    let lines = fill(t.sent_lines, &[&s.lines, &s.of]);
    let how = match (s.why, s.lines) {
        (Why::Private | Why::Rules, _) => None,
        (_, 0) => Some(t.sent_name),
        // All of a single line: nothing to count.
        (_, 1) if s.of == 1 => None,
        _ => Some(lines.as_str()),
    };
    let said = [Some(why), how].into_iter().flatten().collect::<Vec<_>>();
    fill(t.sent_row, &[&s.path, &said.join(" · ")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_a_diff_changes() {
        let d = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n-old\n+new\n+more\n";
        assert_eq!(diff_size(d), (1, 2, 1));
    }

    #[test]
    fn a_question_about_the_changes_holds_in_what_the_model_takes() {
        let diff = format!(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n{}",
            "+let price = 3;\n".repeat(9_000)
        );
        let t = vyron_core::Locale::Fr.strings();
        let question = fill(t.ax_review_question, &[&"HEAD", &SLOT]);
        let size = |limit| {
            let r = ready(&question, t.ax_review_system, &diff, limit);
            assert_eq!(r.size, (1, 9_000, 0));
            assert!(!r.sent[0].is_whole() && r.sent[0].lines > 500);
            vyron_agent::door::Question::new(t.ax_review_system, r.parts).chars()
        };
        assert!(size(16_000) <= 16_000 - 300, "{}", size(16_000));
        assert!(size(0) <= DIFF_LIMIT + 3_000);
    }

    #[test]
    fn a_row_says_the_file_why_and_how_much() {
        let t = vyron_core::Locale::Fr.strings();
        let row = |why, lines| {
            let path = "src/a.rs".to_owned();
            sent_row(
                &Sent {
                    path,
                    why,
                    lines,
                    of: 90,
                },
                t,
            )
        };
        assert_eq!(
            row(Why::Changed, 12),
            "src/a.rs : modifié · 12 lignes sur 90"
        );
        assert_eq!(
            row(Why::Generated, 0),
            "src/a.rs : écrit par un outil · son nom seulement"
        );
        assert_eq!(
            row(Why::Private, 0),
            "src/a.rs : privé, ses lignes restent sur cet ordinateur"
        );
    }
}
