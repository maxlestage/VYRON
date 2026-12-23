//! The AI everywhere in VYRON, beyond the assistant:
//!
//! - one-click actions on the code: explain, document, write its tests,
//!   make it faster, make it simpler (the change shown before it goes in);
//! - the commit message written from the changes;
//! - AI Shell: a sentence becomes a shell command, with what it could
//!   break said before it runs, and the last output of the terminal
//!   explained;
//! - AI Review: the changes not yet committed read as a reviewer would,
//!   each finding a click away from its line;
//! - AI Translate: the code of a file, or the selection, written in
//!   another language.

use crate::ai_job::{AiJob, first_code, hides_secret};
use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_agent::door::{Part, SLOT, Target, filled, without_private};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panels::assist::{self, Finding, Risk, Severity, TARGETS};
use vyron_security::veil::Known;

/// The most text of a diff sent to the model.
const DIFF_LIMIT: usize = 40_000;
/// The most lines of the terminal sent to the model.
const TERMINAL_LINES: usize = 150;

/// What is done to the code with one click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeAction {
    /// Said in words, in the assistant.
    Explain,
    /// Its documentation comments written.
    Document,
    /// Its tests written.
    Tests,
    /// Made faster.
    Optimize,
    /// Made simpler, doing the same.
    Simplify,
    /// Its spelling, grammar and punctuation corrected.
    Proofread,
}

/// AI Shell.
#[derive(Default)]
pub struct ShellState {
    /// Whether it is open.
    pub open: bool,
    /// What is wanted, in words.
    pub wish: String,
    /// The command proposed, editable.
    pub command: String,
    /// The risks of running it are understood.
    pub confirmed: bool,
    /// The model writing the command.
    pub job: Option<AiJob>,
    /// Whether the command was taken out of its answer.
    pub read: bool,
    /// The model explaining the terminal.
    pub explain: Option<AiJob>,
    /// The keyboard goes to the wish at the next frame.
    focus: bool,
    /// The wish the command was asked for.
    asked: String,
}

/// AI Review.
#[derive(Default)]
pub struct ReviewState {
    /// Whether it is open.
    pub open: bool,
    /// What the changes are compared with: `HEAD`, a branch, a commit.
    pub base: String,
    /// What was sent: files changed, lines added and removed.
    pub sent: Option<(usize, usize, usize)>,
    /// The review.
    pub job: Option<AiJob>,
    /// What it found, once written.
    pub findings: Vec<Finding>,
    /// Whether the findings were taken out of its answer.
    pub read: bool,
}

/// AI Translate.
#[derive(Default)]
pub struct TranslateState {
    /// Whether it is open.
    pub open: bool,
    /// What is translated: where it comes from, its language, its text.
    pub source: Option<(String, String, String)>,
    /// The language it goes to, an index in [`TARGETS`].
    pub target: usize,
    /// The translation.
    pub job: Option<AiJob>,
    /// The text, in the file it is from: a secret cut by the selection is
    /// known. And that file.
    from: Option<(Part, Option<PathBuf>)>,
}

/// The AI tools.
#[derive(Default)]
pub struct AiToolsState {
    /// The commit message being written.
    pub commit: Option<AiJob>,
    /// AI Shell.
    pub shell: ShellState,
    /// AI Review.
    pub review: ReviewState,
    /// AI Translate.
    pub translate: TranslateState,
    /// One request, several models, side by side.
    pub compare: vyron_panels::models_compare::Comparison,
}

/// The name of the shell commands go to.
fn shell() -> String {
    if cfg!(windows) {
        "PowerShell".to_owned()
    } else {
        std::env::var("SHELL")
            .ok()
            .and_then(|s| s.rsplit('/').next().map(str::to_owned))
            .unwrap_or_else(|| "sh".to_owned())
    }
}

/// The system commands run on.
fn system() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(windows) {
        "Windows"
    } else {
        "Linux"
    }
}

/// What a risk is called.
pub fn risk_text(risk: Risk, t: &Strings) -> &'static str {
    match risk {
        Risk::DeletesRecursively => t.ax_risk_delete,
        Risk::Administrator => t.ax_risk_admin,
        Risk::DiscardsWork => t.ax_risk_discard,
        Risk::ForcePush => t.ax_risk_force,
        Risk::RunsDownloaded => t.ax_risk_download,
        Risk::WritesDisk => t.ax_risk_disk,
        Risk::OpensRights => t.ax_risk_rights,
        Risk::DeletesData => t.ax_risk_data,
        Risk::KillsProcesses => t.ax_risk_kill,
    }
}

/// Files changed, lines added and removed, in a unified diff.
fn diff_size(diff: &str) -> (usize, usize, usize) {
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

/// At most `limit` characters of `text`, cut at a line.
pub(crate) fn cut(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let end = text[..end].rfind('\n').unwrap_or(end);
    format!("{}\n[…]", &text[..end])
}

/// The parts of a question about a long text, in place of the [`SLOT`] of
/// `sentence`: at most `limit` of it.
fn about(sentence: &str, text: Part, limit: usize) -> Vec<Part> {
    let (text, short) = text.at_most(limit);
    let sentence = if short {
        sentence.replace(SLOT, &format!("{SLOT}\n[…]"))
    } else {
        sentence.to_owned()
    };
    filled(&sentence, text)
}

impl Workbench {
    /// The message of the next commit, as written in the Git panel.
    pub fn commit_message_draft(&self) -> &str {
        &self.git.state.message
    }

    /// The repository of the project.
    fn ai_repo(&self) -> Option<vyron_git::Repo> {
        let root = self
            .explorer
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())?;
        vyron_git::Repo::discover(&root)
    }

    /// Does one of the actions on the selection, or the whole file when
    /// nothing is selected and it is not too long.
    pub(crate) fn ai_code_action(&mut self, action: CodeAction) {
        let t = self.strings();
        let Some(index) = self.active else {
            self.say(Level::Info, t.ax_no_document.to_owned());
            return;
        };
        if action == CodeAction::Explain {
            self.ask_assistant();
            self.ai.assistant.agent = false;
            self.ai.assistant.attach = true;
            self.ai.assistant.input = t.ax_explain_question.to_owned();
            // Asked for by the person: a file kept before is asked about.
            if let Some(path) = &self.docs[index].path {
                self.ai.private.ask_again(path);
            }
            self.send_question();
            return;
        }
        let doc = &mut self.docs[index];
        if doc.buffer.selection().range().is_empty() {
            let rope = doc.buffer.rope();
            if rope.len_lines() > 600 {
                self.say(Level::Info, t.ax_select_first.to_owned());
                return;
            }
            let end = rope.len_chars();
            doc.buffer.select(0, end);
        }
        let instruction = match action {
            CodeAction::Document => t.ax_document,
            CodeAction::Tests => t.ax_tests,
            CodeAction::Optimize => t.ax_optimize,
            CodeAction::Simplify => t.ax_simplify,
            CodeAction::Proofread => t.ax_proofread,
            CodeAction::Explain => return,
        };
        self.edit_with_instruction(instruction.to_owned());
    }

    /// Writes the message of the next commit from the changes.
    pub(crate) fn ai_commit_message(&mut self) {
        let t = self.strings();
        let Some(repo) = self.ai_repo() else {
            self.say(Level::Info, t.ax_no_repo.to_owned());
            return;
        };
        let text = |args: &[&str]| {
            repo.output(args)
                .map(|o| String::from_utf8_lossy(&o).into_owned())
                .unwrap_or_default()
        };
        let mut diff = text(&["diff", "--cached", "--no-color"]);
        if diff.trim().is_empty() {
            diff = text(&["diff", "HEAD", "--no-color"]);
        }
        if diff.trim().is_empty() {
            diff = text(&["diff", "--no-color"]);
        }
        let untracked = text(&["ls-files", "--others", "--exclude-standard"]);
        if diff.trim().is_empty() && untracked.trim().is_empty() {
            self.say(Level::Info, t.git_clean.to_owned());
            return;
        }
        let style = text(&["log", "--format=%s", "-10"]);
        let question = fill(
            t.ax_commit_question,
            &[&style.trim(), &untracked.trim(), &SLOT],
        );
        // The lines of the private files stay here.
        let parts = about(&question, without_private(&diff).into(), DIFF_LIMIT);
        let job = self.ask_question(t.ax_commit_system, parts, None, None);
        self.ai.tools.commit = Some(job);
    }

    /// Opens AI Shell.
    pub(crate) fn show_ai_shell(&mut self) {
        self.ai.tools.shell.open = true;
        self.ai.tools.shell.focus = true;
    }

    /// Asks the command for what is wanted.
    fn ask_shell_command(&mut self) {
        let t = self.strings();
        let s = &mut self.ai.tools.shell;
        let wish = s.wish.trim().to_owned();
        if wish.is_empty() {
            return;
        }
        s.command.clear();
        s.asked.clone_from(&wish);
        s.confirmed = false;
        s.read = false;
        let folder = self
            .explorer
            .tree
            .as_ref()
            .map(|t| t.root().display().to_string())
            .unwrap_or_default();
        let question = fill(t.ax_shell_question, &[&system(), &shell(), &folder, &wish]);
        let job = self.ask_ai(t.ax_shell_system, question);
        self.ai.tools.shell.job = Some(job);
    }

    /// The text of the terminal shown, and where its last lines are.
    fn terminal_text(&self) -> Option<(String, std::ops::Range<usize>)> {
        let term = &self.running.terminal;
        let text = term
            .tabs
            .get(term.active)
            .and_then(|tab| tab.session.as_ref())
            .map(|s| s.all_text())?;
        let lines = text.lines().count();
        let above = lines.saturating_sub(TERMINAL_LINES);
        let from: usize = text.split_inclusive('\n').take(above).map(str::len).sum();
        let tail = from..text.trim_end().len().max(from);
        (!text[tail.clone()].trim().is_empty()).then_some((text, tail))
    }

    /// The last lines of the terminal shown, their secrets hidden, and
    /// `known` from then on.
    pub(crate) fn terminal_tail(&self, known: &mut Known) -> Option<String> {
        let (text, tail) = self.terminal_text()?;
        // Looked for in all of it: a key may start above these lines.
        Some(known.hide(&text, tail))
    }

    /// Asks what the terminal says, and what to do.
    fn explain_terminal(&mut self) {
        let t = self.strings();
        let Some((text, tail)) = self.terminal_text() else {
            self.say(Level::Info, t.ax_terminal_empty.to_owned());
            return;
        };
        let question = fill(t.ax_terminal_question, &[&system(), &shell(), &SLOT]);
        let parts = filled(&question, Part::cut(text.into(), tail));
        let job = self.ask_question(t.ax_terminal_system, parts, None, None);
        self.ai.tools.shell.explain = Some(job);
    }

    /// Puts the command in the terminal shown, without running it.
    fn terminal_type(&mut self, text: &str) {
        self.show_terminal();
        let term = &mut self.running.terminal;
        if let Some(tab) = term.tabs.get_mut(term.active) {
            match &tab.session {
                Some(s) if s.exited().is_none() => s.paste(text),
                _ => tab.pending.push(text.to_owned()),
            }
        }
    }

    /// Opens AI Review.
    pub(crate) fn show_ai_review(&mut self) {
        let r = &mut self.ai.tools.review;
        if r.base.is_empty() {
            r.base = "HEAD".into();
        }
        r.open = true;
    }

    /// Sends the changes to be reviewed.
    fn ask_review(&mut self) {
        let t = self.strings();
        let Some(repo) = self.ai_repo() else {
            self.say(Level::Info, t.ax_no_repo.to_owned());
            return;
        };
        let base = self.ai.tools.review.base.trim().to_owned();
        let base = if base.is_empty() {
            "HEAD".to_owned()
        } else {
            base
        };
        let diff = repo
            .output(&["diff", &base, "--no-color", "--unified=5"])
            .map(|o| String::from_utf8_lossy(&o).into_owned());
        let diff = match diff {
            Ok(d) => d,
            Err(e) => {
                self.say(Level::Error, fill(t.ax_review_failed, &[&base, &e]));
                return;
            }
        };
        if diff.trim().is_empty() {
            self.say(Level::Info, fill(t.ax_review_nothing, &[&base]));
            return;
        }
        self.ai.tools.review.sent = Some(diff_size(&diff));
        self.ai.tools.review.findings.clear();
        self.ai.tools.review.read = false;
        let question = fill(t.ax_review_question, &[&base, &SLOT]);
        // The lines of the private files stay here.
        let parts = about(&question, without_private(&diff).into(), DIFF_LIMIT);
        let job = self.ask_question(t.ax_review_system, parts, None, None);
        self.ai.tools.review.job = Some(job);
    }

    /// Opens AI Translate with the selection, or the file.
    pub(crate) fn show_ai_translate(&mut self) {
        let t = self.strings();
        let Some(doc) = self.active_document() else {
            self.say(Level::Info, t.ax_no_document.to_owned());
            return;
        };
        let mut selected = doc.buffer.selected_text();
        let (label, text) = if selected.trim().is_empty() {
            selected.clear();
            (doc.title(), doc.buffer.rope().text())
        } else {
            (fill(t.ax_selection_of, &[&doc.title()]), selected.clone())
        };
        let language = doc.language.name().to_owned();
        let part = if selected.is_empty() {
            text.clone().into()
        } else {
            let whole: Arc<str> = doc.buffer.rope().text().into();
            let place = crate::ai::bytes_of(&whole, doc.buffer.selection().range());
            // Several selections: their text, not a piece of the file.
            if whole[place.clone()] == selected {
                Part::cut(whole, place)
            } else {
                selected.into()
            }
        };
        let from = Some((part, doc.path.clone()));
        let tr = &mut self.ai.tools.translate;
        // Not into the language it is written in.
        if TARGETS[tr.target].0 == language {
            tr.target = usize::from(tr.target == 0);
        }
        tr.source = Some((label, language, text));
        tr.from = from;
        tr.job = None;
        tr.open = true;
    }

    /// Asks the translation.
    fn ask_translation(&mut self) {
        let t = self.strings();
        let tr = &self.ai.tools.translate;
        let Some((_, language, text)) = &tr.source else {
            return;
        };
        let to = TARGETS[tr.target].0;
        let question = fill(t.ax_translate_question, &[language, &to, &SLOT]);
        let (part, file) = match &tr.from {
            Some((part, file)) => (part.clone(), file.clone()),
            None => (text.clone().into(), None),
        };
        // It opens as a file: its secrets are put back.
        let parts = about(&question, part.replaced(), DIFF_LIMIT);
        let job = self.ask_question(
            t.ax_translate_system,
            parts,
            Some(Target::Another),
            file.as_deref(),
        );
        self.ai.tools.translate.job = Some(job);
    }

    /// Opens the translation in a new tab, in its language.
    fn open_translation(&mut self) {
        let Some(job) = &self.ai.tools.translate.job else {
            return;
        };
        let code = first_code(&job.answer);
        let ext = TARGETS[self.ai.tools.translate.target].1;
        self.ai.tools.translate.open = false;
        self.new_document();
        if let Some(doc) = self.active_document_mut() {
            doc.language = vyron_core::Language::from_path(Path::new(&format!("code.{ext}")));
            doc.buffer.insert(&code);
            doc.buffer.set_caret(0, false);
        }
    }

    /// Takes what the model answers.
    pub(crate) fn ai_tools_poll(&mut self) {
        let t = self.strings();
        let a = &mut self.ai.tools;
        let mut message = None;
        if let Some(job) = &mut a.commit {
            job.poll();
            if job.done {
                message = Some(match &job.error {
                    Some(e) => Err(e.clone()),
                    None => Ok(assist::commit_message(&job.answer)),
                });
            }
        }
        if let Some(job) = &mut a.shell.job {
            job.poll();
            if job.done && job.error.is_none() && !a.shell.read {
                a.shell.read = true;
                a.shell.command = assist::shell_command(&job.answer);
            }
        }
        if let Some(job) = &mut a.shell.explain {
            job.poll();
        }
        if let Some(job) = &mut a.review.job {
            job.poll();
            if job.done && !a.review.read {
                a.review.read = true;
                a.review.findings = assist::parse_review(&job.answer);
            }
        }
        if let Some(job) = &mut a.translate.job {
            job.poll();
        }
        match message {
            Some(Ok(m)) if !m.is_empty() => {
                self.ai.tools.commit = None;
                self.git.state.message = m;
                self.say(Level::Info, t.ax_commit_written.to_owned());
            }
            Some(Ok(_)) => self.ai.tools.commit = None,
            Some(Err(e)) => {
                self.ai.tools.commit = None;
                self.say(Level::Error, e);
            }
            None => {}
        }
    }
}

/// What the model answered, as Markdown, or that it is writing.
pub(crate) fn answer(ui: &mut Ui, job: &AiJob, t: &'static Strings, colors: &Palette) {
    if let Some(e) = &job.error {
        ui.label(RichText::new(e).color(colors.error));
        return;
    }
    if job.answer.is_empty() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            ui.label(RichText::new(t.sc_thinking).color(colors.text_muted));
        });
        return;
    }
    Frame::new()
        .fill(mix(colors.background, colors.accent, 0.06))
        .corner_radius(6)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let blocks = crate::markdown::parse(&job.answer);
            crate::markdown::inline(ui, &blocks, colors, t, &mut |_, _, _| {});
        });
}

pub(crate) use vyron_panel::ai_job::writing;

pub(crate) use vyron_panel::chrome::primary;

/// What a window asks the workbench to do.
#[derive(Default)]
struct Asked {
    ask: bool,
    explain: bool,
    type_in: Option<String>,
    run: Option<String>,
    copy: Option<String>,
    open: Option<(PathBuf, usize)>,
    new_tab: bool,
}

/// The windows of the AI tools.
pub fn windows(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    shell_window(wb, ctx, t, colors);
    review_window(wb, ctx, t, colors);
    translate_window(wb, ctx, t, colors);
    crate::models_compare::window(wb, ctx, t, colors);
}

/// AI Shell.
fn shell_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.ai.tools.shell.open {
        return;
    }
    let mut asked = Asked::default();
    let subtitle = format!("{} · {}", system(), shell());
    let s = &mut wb.ai.tools.shell;
    let header = modal::show(
        ctx,
        "vyron-ai-shell",
        t,
        colors,
        (crate::icons::TERMINAL, t.ax_shell_title, &subtitle),
        (820.0, 640.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.ax_shell_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut s.wish)
                    .hint_text(t.ax_shell_hint)
                    .desired_width(f32::INFINITY),
            );
            if s.focus {
                r.request_focus();
                s.focus = false;
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let ok = !s.wish.trim().is_empty() && !writing(s.job.as_ref());
                if primary(
                    ui,
                    ok,
                    format!("{}  {}", crate::icons::SPARKLE, t.ax_shell_ask),
                    colors,
                ) || (enter && ok)
                {
                    asked.ask = true;
                }
                if ui
                    .add_enabled(
                        !writing(s.explain.as_ref()),
                        egui::Button::new(format!(
                            "{}  {}",
                            crate::icons::LIGHTBULB,
                            t.ax_explain_terminal
                        )),
                    )
                    .on_hover_text(t.ax_explain_terminal_help)
                    .clicked()
                {
                    asked.explain = true;
                }
            });
            ui.add_space(8.0);
            ScrollArea::vertical()
                .id_salt("vyron-ai-shell")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if let Some(job) = &s.job {
                        if job.done && job.error.is_none() {
                            ui.label(
                                RichText::new(t.ax_shell_command)
                                    .strong()
                                    .color(colors.text),
                            );
                            ui.add(
                                egui::TextEdit::multiline(&mut s.command)
                                    .code_editor()
                                    .desired_rows(1)
                                    .desired_width(f32::INFINITY),
                            );
                            let risks = assist::risks(&s.command);
                            if risks.is_empty() {
                                ui.label(
                                    RichText::new(t.ax_no_risk).size(11.5).color(colors.success),
                                );
                            } else {
                                for r in &risks {
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  {}",
                                            crate::icons::WARNING,
                                            risk_text(*r, t)
                                        ))
                                        .color(colors.warning),
                                    );
                                }
                                ui.checkbox(&mut s.confirmed, t.ax_confirm);
                            }
                            // Run as it is, the dots would be the password.
                            let hidden = hides_secret(&s.command, &s.asked);
                            if hidden {
                                ui.label(
                                    RichText::new(format!(
                                        "{}  {}",
                                        crate::icons::WARNING,
                                        t.ai_answer_hidden
                                    ))
                                    .color(colors.warning),
                                );
                            }
                            let command = s.command.trim().to_owned();
                            ui.horizontal(|ui| {
                                let ok = !command.is_empty();
                                if ui
                                    .add_enabled(
                                        ok,
                                        egui::Button::new(format!(
                                            "{}  {}",
                                            crate::icons::INSERT,
                                            t.ax_type_in
                                        )),
                                    )
                                    .on_hover_text(t.ax_type_in_help)
                                    .clicked()
                                {
                                    asked.type_in = Some(command.clone());
                                }
                                let safe = !hidden && (risks.is_empty() || s.confirmed);
                                if ui
                                    .add_enabled(
                                        ok && safe,
                                        egui::Button::new(format!(
                                            "{}  {}",
                                            crate::icons::PLAY,
                                            t.ax_run
                                        )),
                                    )
                                    .clicked()
                                {
                                    asked.run = Some(command.clone());
                                }
                                if ui
                                    .add_enabled(
                                        ok,
                                        egui::Button::new(format!(
                                            "{}  {}",
                                            crate::icons::COPY,
                                            t.ax_copy
                                        )),
                                    )
                                    .clicked()
                                {
                                    asked.copy = Some(command.clone());
                                }
                            });
                            ui.add_space(4.0);
                        }
                        answer(ui, job, t, colors);
                    }
                    if let Some(job) = &s.explain {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(t.ax_terminal_title)
                                .strong()
                                .color(colors.text),
                        );
                        answer(ui, job, t, colors);
                    }
                });
        },
    );
    if asked.ask {
        wb.ask_shell_command();
    }
    if asked.explain {
        wb.explain_terminal();
    }
    if let Some(c) = asked.type_in {
        wb.terminal_type(&c);
        wb.ai.tools.shell.open = false;
        return;
    }
    if let Some(c) = asked.run {
        wb.terminal_run(c);
        wb.ai.tools.shell.open = false;
        return;
    }
    if let Some(c) = asked.copy {
        ctx.copy_text(c);
        wb.say(Level::Info, t.gm_copied.to_owned());
    }
    if header.close {
        wb.ai.tools.shell.open = false;
        wb.focus_editor = true;
    }
}

pub(crate) use vyron_tools::severity_colour;

/// AI Review.
fn review_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.ai.tools.review.open {
        return;
    }
    let mut asked = Asked::default();
    let r = &mut wb.ai.tools.review;
    let subtitle = match r.sent {
        Some((files, added, removed)) => fill(t.ax_review_sent, &[&files, &added, &removed]),
        None => String::new(),
    };
    let header = modal::show(
        ctx,
        "vyron-ai-review",
        t,
        colors,
        (crate::icons::EYE, t.ax_review_title, &subtitle),
        (900.0, 720.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.ax_review_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t.ax_review_base);
                ui.add(egui::TextEdit::singleline(&mut r.base).desired_width(180.0))
                    .on_hover_text(t.ax_review_base_help);
                let ok = !writing(r.job.as_ref());
                if primary(
                    ui,
                    ok,
                    format!("{}  {}", crate::icons::SPARKLE, t.ax_review_ask),
                    colors,
                ) {
                    asked.ask = true;
                }
            });
            ui.add_space(8.0);
            let Some(job) = &r.job else {
                return;
            };
            if !r.findings.is_empty() {
                let high = r
                    .findings
                    .iter()
                    .filter(|f| f.severity == Severity::High)
                    .count();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(fill(t.ax_review_found, &[&r.findings.len(), &high]))
                            .strong()
                            .color(colors.text),
                    );
                    if ui.small_button(t.ax_copy).clicked() {
                        asked.copy = Some(job.answer.clone());
                    }
                });
                for f in &r.findings {
                    let colour = severity_colour(f.severity, colors);
                    let label = match f.severity {
                        Severity::High => t.ax_high,
                        Severity::Medium => t.ax_medium,
                        Severity::Low => t.ax_low,
                    };
                    let row = Frame::new()
                        .fill(mix(colors.surface, colour, 0.06))
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                chip(ui, label, colour, colors);
                                if let Some(p) = &f.path {
                                    let place = match f.line {
                                        Some(l) => format!("{p}:{l}"),
                                        None => p.clone(),
                                    };
                                    ui.label(
                                        RichText::new(place)
                                            .monospace()
                                            .size(12.0)
                                            .color(colors.accent),
                                    );
                                }
                                ui.add(
                                    egui::Label::new(RichText::new(&f.message).color(colors.text))
                                        .wrap(),
                                );
                            });
                        })
                        .response;
                    if let Some(p) = &f.path {
                        let row = row
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if row.clicked() {
                            asked.open = Some((PathBuf::from(p), f.line.unwrap_or(1)));
                        }
                    }
                }
                ui.add_space(8.0);
            }
            ScrollArea::vertical()
                .id_salt("vyron-ai-review")
                .auto_shrink([false, true])
                .show(ui, |ui| answer(ui, job, t, colors));
        },
    );
    if asked.ask {
        wb.ask_review();
    }
    if let Some(c) = asked.copy {
        ctx.copy_text(c);
        wb.say(Level::Info, t.gm_copied.to_owned());
    }
    if let Some((path, line)) = asked.open
        && let Some(root) = wb
            .ai_repo()
            .map(|r| r.root().to_path_buf())
            .or_else(|| wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf()))
    {
        wb.ai.tools.review.open = false;
        wb.open_at(root.join(path), line.saturating_sub(1), 0);
        return;
    }
    if header.close {
        wb.ai.tools.review.open = false;
        wb.focus_editor = true;
    }
}

/// AI Translate.
fn translate_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if !wb.ai.tools.translate.open {
        return;
    }
    let mut asked = Asked::default();
    let tr = &mut wb.ai.tools.translate;
    let subtitle = tr
        .source
        .as_ref()
        .map(|(label, language, _)| format!("{label} · {language}"))
        .unwrap_or_default();
    let header = modal::show(
        ctx,
        "vyron-ai-translate",
        t,
        colors,
        (crate::icons::GLOBE, t.ax_translate_title, &subtitle),
        (900.0, 720.0),
        None,
        |ui| {
            ui.label(
                RichText::new(t.ax_translate_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t.ax_translate_to);
                egui::ComboBox::from_id_salt("vyron-ai-translate-to")
                    .selected_text(TARGETS[tr.target].0)
                    .height(420.0)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in TARGETS.iter().enumerate() {
                            ui.selectable_value(&mut tr.target, i, *name);
                        }
                    });
                let ok = tr.source.is_some() && !writing(tr.job.as_ref());
                if primary(
                    ui,
                    ok,
                    format!("{}  {}", crate::icons::SPARKLE, t.ax_translate_ask),
                    colors,
                ) {
                    asked.ask = true;
                }
            });
            ui.add_space(8.0);
            let Some(job) = &tr.job else {
                return;
            };
            if job.done && job.error.is_none() && !job.answer.is_empty() {
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("{}  {}", crate::icons::NEW_FILE, t.ax_open_new_tab))
                        .clicked()
                    {
                        asked.new_tab = true;
                    }
                    if ui
                        .button(format!("{}  {}", crate::icons::COPY, t.ax_copy))
                        .clicked()
                    {
                        asked.copy = Some(first_code(&job.answer));
                    }
                });
                ui.add_space(4.0);
            }
            ScrollArea::vertical()
                .id_salt("vyron-ai-translate")
                .auto_shrink([false, true])
                .show(ui, |ui| answer(ui, job, t, colors));
        },
    );
    if asked.ask {
        wb.ask_translation();
    }
    if let Some(c) = asked.copy {
        ctx.copy_text(c);
        wb.say(Level::Info, t.gm_copied.to_owned());
    }
    if asked.new_tab {
        wb.open_translation();
        return;
    }
    if header.close {
        wb.ai.tools.translate.open = false;
        wb.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_a_diff_changes() {
        let diff =
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n-a\n+b\n+c\ndiff --git a/y b/y\n";
        assert_eq!(diff_size(diff), (2, 2, 1));
    }

    #[test]
    fn a_long_text_is_cut_at_a_line() {
        assert_eq!(cut("short", 100), "short");
        assert_eq!(cut("one\ntwo\nthree", 9), "one\ntwo\n[…]");
    }
}
