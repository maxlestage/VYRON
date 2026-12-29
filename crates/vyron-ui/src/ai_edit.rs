//! The assistant at work in the editor: the selected lines rewritten as
//! asked, or code written at the caret. The change is shown line by line,
//! removed and added, as it is written; *Accept* puts it in the document
//! as one step (one undo takes it back), *Reject* leaves the document as
//! it was.
//!
//! The model reads a mark in place of each secret; the change shown has the
//! real ones back. An answer that lost one is not offered.

use crate::ai::Step;
use crate::ai_journal;
use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{
    Align, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Rect, RichText, ScrollArea, Stroke,
    TextEdit, Ui, vec2,
};
use std::ops::Range;
use std::sync::Arc;
use vyron_agent::context::{self, Chosen, Piece, Project, Sent, Why};
use vyron_agent::door::{self, Back, Part, Question, Target};
use vyron_ai::Event;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;
use vyron_journal::{Scribe, What, Who};
pub(crate) use vyron_panel::diff_view::{Row, diff_rows, paint_rows};
use vyron_panel::task::{Ended, Task};
use vyron_panels::noted;
use vyron_security::veil::{Hidden, Known};

/// Where the change is.
#[derive(Debug)]
enum Phase {
    /// The instruction is being written.
    Asking,
    /// The model writes.
    Writing {
        /// The work writing the change; forgetting it stops it.
        work: Task<(), Step>,
        /// What to say if the work stops before the end of the change.
        lost: String,
        thinking: bool,
    },
    /// The change is there, to accept or reject.
    Ready,
    /// It went wrong; whether for want of a key.
    Failed(String, bool),
}

/// A change asked of the assistant, in a document.
#[derive(Debug)]
pub(crate) struct AiEdit {
    /// The document.
    doc: DocumentId,
    /// Its version when the lines were taken.
    version: TextVersion,
    /// The lines rewritten (whole lines), or the place where code goes.
    range: Range<usize>,
    /// The first of these lines, from 0.
    first_line: usize,
    /// Their text.
    original: String,
    /// What is asked.
    pub instruction: String,
    /// The keyboard goes to the instruction at the next frame.
    focus: bool,
    /// What the model wrote.
    answer: String,
    phase: Phase,
    /// A secret of the lines is not in the change any more.
    gone: bool,
    /// What went to the model beside the lines.
    sent: Vec<Sent>,
    /// The diff, for the length of the answer it was made of.
    diff: Option<(usize, Vec<Row>)>,
    /// What writes the journal of it.
    scribe: Scribe,
    /// Its file, as the journal names it.
    name: String,
}

/// The words of an instruction that name code: `price_of`, `CartItem`.
fn named(instruction: &str) -> String {
    let word = |w: &&str| {
        let inner = w.trim_matches('_');
        inner.contains('_')
            || inner.chars().any(char::is_lowercase)
                && inner.chars().skip(1).any(char::is_uppercase)
    };
    let words = instruction.split(|c: char| !(c.is_alphanumeric() || c == '_'));
    words.filter(word).collect::<Vec<_>>().join(" ")
}

/// The code of an answer: that of its first fenced block, even unfinished,
/// or the whole answer when it has none.
pub(crate) fn code_of(answer: &str) -> String {
    let Some(open) = answer.find("```") else {
        return answer.trim_matches('\n').to_owned();
    };
    let after = &answer[open + 3..];
    // The rest of the fence's line names the language.
    let body = match after.find('\n') {
        Some(i) => &after[i + 1..],
        None => return String::new(),
    };
    let end = body
        .find("\n```")
        .map(|i| i + 1)
        .or_else(|| body.strip_suffix("```").map(str::len))
        .unwrap_or(body.len());
    body[..end].trim_end_matches('\n').to_owned()
}

impl AiEdit {
    /// The text that would replace the lines.
    fn replacement(&self) -> String {
        let code = code_of(&self.answer);
        if code.is_empty() {
            return code;
        }
        // Whole lines in, whole lines out.
        if self.original.ends_with('\n') || self.original.is_empty() {
            code + "\n"
        } else {
            code
        }
    }

    /// The change is whole: it can be accepted.
    fn ready(&mut self) {
        self.phase = Phase::Ready;
        self.gone = Hidden::of(&self.original).is_gone_from(&self.original, &self.replacement());
    }

    /// The lines of the change, made again when the answer grew.
    fn rows(&mut self) -> &[Row] {
        let len = self.answer.len();
        if self.diff.as_ref().is_none_or(|(l, _)| *l != len) {
            let new = code_of(&self.answer);
            let old: Vec<&str> = self.original.lines().collect();
            let new: Vec<&str> = if new.is_empty() {
                Vec::new()
            } else {
                new.lines().collect()
            };
            self.diff = Some((len, diff_rows(&old, &new)));
        }
        self.diff.as_ref().map_or(&[], |(_, rows)| rows.as_slice())
    }
}

impl Workbench {
    /// Opens the bar of a change on the lines of the selection, or at the
    /// line of the caret.
    pub(crate) fn edit_with_assistant(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        let doc = &self.docs[index];
        let rope = doc.buffer.rope();
        let selection = doc.buffer.selection().range();
        let first_line = rope.char_to_line(selection.start);
        let range = if selection.is_empty() {
            let at = rope.line_to_char(first_line);
            at..at
        } else {
            // Whole lines: a selection that ends at the start of a line
            // leaves that line out.
            let mut last = rope.char_to_line(selection.end);
            if last > first_line && rope.line_to_char(last) == selection.end {
                last -= 1;
            }
            let end = if last + 1 < rope.len_lines() {
                rope.line_to_char(last + 1)
            } else {
                rope.len_chars()
            };
            rope.line_to_char(first_line)..end
        };
        let original = rope.slice(range.start, range.end).to_string();
        self.ai.edit = Some(AiEdit {
            doc: doc.id,
            version: doc.buffer.version(),
            range,
            first_line,
            original,
            instruction: String::new(),
            focus: true,
            answer: String::new(),
            phase: Phase::Asking,
            gone: false,
            sent: Vec::new(),
            diff: None,
            scribe: Scribe::nowhere(),
            name: String::new(),
        });
    }

    /// Has the assistant fix the problem the language server reports on
    /// the line of the caret (the most serious one): its lines are
    /// rewritten, its message is the instruction. None there: the bar
    /// opens, the change to describe.
    pub(crate) fn fix_with_assistant(&mut self) {
        let t = self.strings();
        let Some(index) = self.active else {
            return;
        };
        let doc = &self.docs[index];
        let line = doc.buffer.caret_position().0;
        let found = self
            .language
            .lsp
            .diagnostics
            .iter()
            .find(|(path, _)| doc.is_file(path))
            .and_then(|(_, list)| {
                list.iter()
                    .filter(|d| d.range.start.line <= line && line <= d.range.end.line)
                    .min_by_key(|d| d.severity)
            })
            .map(|d| {
                // A range that ends at the start of a line leaves it out.
                let mut last = d.range.end.line;
                if d.range.end.character == 0 && last > d.range.start.line {
                    last -= 1;
                }
                (d.range.start.line, last, d.message.clone())
            });
        let Some((first, last, message)) = found else {
            self.say(Level::Info, t.ai_fix_none.to_owned());
            self.edit_with_assistant();
            return;
        };
        let doc = &mut self.docs[index];
        let rope = doc.buffer.rope();
        let lines = rope.len_lines();
        let (first, last) = (first.min(lines - 1), last.min(lines - 1));
        let start = rope.line_to_char(first);
        let end = rope.line_to_char(last) + rope.line_len(last);
        doc.buffer.select(start, end);
        self.edit_with_assistant();
        if let Some(edit) = self.ai.edit.as_mut() {
            edit.instruction = fill(t.ai_fix_instruction, &[&message]);
            edit.focus = false;
        }
        self.ask_edit();
    }

    /// Has the assistant rewrite the selected lines as `instruction`
    /// says, at once: the change is shown, to accept or reject.
    pub(crate) fn edit_with_instruction(&mut self, instruction: String) {
        self.edit_with_assistant();
        if let Some(edit) = self.ai.edit.as_mut() {
            edit.instruction = instruction;
            edit.focus = false;
        }
        self.ask_edit();
    }

    /// Asks the model for the change.
    fn ask_edit(&mut self) {
        let t = self.strings();
        let provider = self.provider();
        let Some(index) = self.active else {
            return;
        };
        let limit = self.context_limit();
        // What the team asks of AI tools in this project.
        let mut system = t.ai_edit_system.to_owned();
        let mut known = Known::default();
        let mut sent = Vec::new();
        if let Some(rules) = self.project_rules() {
            known = rules.known;
            sent.extend(crate::ai::rules_rows(rules.files));
            system.push_str("\n\n");
            system.push_str(&rules.text);
        }
        // The files open with changes are read as they are in the editor.
        let root = self.open_root();
        let open = (root.as_deref()).map_or_else(Default::default, |r| self.unsaved_in(r));
        let names = root.as_deref().map(|root| self.names_index(root));
        let Some(edit) = self.ai.edit.as_mut() else {
            return;
        };
        if edit.instruction.trim().is_empty() {
            return;
        }
        if provider.entry.needs_key && provider.key.is_none() {
            let entry = provider.entry;
            edit.phase = Phase::Failed(
                fill(t.ai_key_missing, &[&entry.name, &entry.key_variable]),
                true,
            );
            return;
        }
        let doc = &self.docs[index];
        let language = doc.language.name().to_lowercase();
        let name = doc.title();
        let text = doc.buffer.rope().text();
        let text: Arc<str> = text.into();
        // More than the model takes: it would answer about half of them.
        let most = provider.entry.prompt_limit;
        let asks = system.chars().count() + edit.instruction.chars().count();
        let long = edit.original.chars().count();
        if most > 0 && context::room(most, asks, most) < long {
            edit.answer.clear();
            edit.sent.clear();
            edit.phase = Phase::Failed(fill(t.sent_too_long, &[&long, &most]), false);
            return;
        }
        let room = context::room(most, asks + long, limit.saturating_sub(long));
        let (from, piece) = crate::ai::around_range(&text, edit.range.start, room);
        let around = text[piece.clone()].lines().count();
        // The lines are read in the file: a secret they cut in two is known.
        let original = if doc.buffer.version() == edit.version {
            Part::cut(text.clone(), crate::ai::bytes_of(&text, edit.range.clone()))
        } else {
            edit.original.clone().into()
        };
        let lines = edit.original.lines().count().max(1);
        let what = if edit.original.is_empty() {
            fill(t.ai_edit_insert, &[&(edit.first_line + 1)])
        } else {
            fill(
                t.ai_edit_lines,
                &[&(edit.first_line + 1), &(edit.first_line + lines)],
            )
        };
        let shown = fill(t.ai_lines, &[&name, &(from + 1), &(from + around)]);
        let instruction = format!(
            "```\n\n{}: {}",
            t.ai_edit_instruction,
            edit.instruction.trim()
        );
        let before = format!("{shown}:\n```{language}\n");
        let between = format!("\n```\n\n{what}:\n```{language}\n");
        let others = [&system, &before, &between, &instruction, &edit.original]
            .iter()
            .map(|s| s.chars().count())
            .sum::<usize>()
            + text[piece.clone()].chars().count();
        let room = context::room(most, others, context::BESIDE);
        let code = format!("{}\n{}", edit.original, named(&edit.instruction));
        let asked = edit.first_line..edit.first_line + lines;
        let rel = |path: &std::path::Path| vyron_understand::memory::key(root.as_deref()?, path);
        let place = doc.path.as_deref().and_then(rel);
        let shown = place.clone().unwrap_or_else(|| name.clone());
        let (journal_name, asked_for) = (shown.clone(), edit.instruction.trim().to_owned());
        sent.insert(
            0,
            Sent {
                path: shown.clone(),
                why: Why::Around,
                lines: around,
                of: text.lines().count(),
            },
        );
        // What the language servers say of these lines, and the team of
        // this file.
        let mut problems: Vec<_> = self
            .language
            .lsp
            .diagnostics
            .iter()
            .filter(|(path, _)| doc.is_file(path))
            .flat_map(|(_, list)| list)
            .filter(|d| d.range.start.line < asked.end && asked.start <= d.range.end.line)
            .collect();
        problems.sort_by_key(|d| (d.severity, d.range.start));
        let problems: Vec<String> = problems
            .into_iter()
            .map(|d| crate::ai_context::problem_line(&shown, d))
            .collect();
        let remembered = place
            .as_deref()
            .map(|p| self.understand.memory.memory.about_file(p))
            .map(|said| said.trim_end().to_owned());
        let mut pieces = vec![
            Piece::new(shown.clone(), Why::Reported, problems.join("\n").into()),
            Piece::new(
                shown,
                Why::Remembered,
                remembered.unwrap_or_default().into(),
            ),
        ];
        let exclude = self.explorer.exclude.clone();
        let back = Back::Code {
            damaged: t.ai_secret_lost.to_owned(),
            into: Target::Same,
        };
        edit.answer.clear();
        edit.sent.clear();
        edit.gone = false;
        edit.diff = None;
        let file = doc.path.clone();
        let leave = self.leave(file.as_deref(), &provider);
        let provider_name = crate::ai::provider_name(provider.entry, t);
        let lost = fill(t.task_lost, &[&provider_name]);
        let here = self.open_root();
        let scribe = self.ai_scribe(here.as_deref(), Who::Agent);
        ai_journal::given(&scribe, &asked_for, &self.ai_journal_model(&provider));
        if let Some(edit) = self.ai.edit.as_mut() {
            edit.scribe = scribe;
            edit.name = journal_name;
        }
        let mut provider = provider;
        let work = Task::spawn("vyron-assistant-edit", &self.repaint, move |w| {
            let send = |event: Event| w.send(Step::Said(event));
            if let Err(why) = leave.ready(&mut provider, w.stop_flag(), t) {
                send(Event::Error(why));
                return;
            }
            // What these lines use, looked for in the project.
            if let (Some(names), Some(file)) = (&names, &place) {
                let project = Project {
                    exclude: &exclude,
                    open: &open,
                    index: names,
                    quick: false,
                };
                let here = (file.as_str(), &text, piece.clone());
                pieces.extend(context::used(&project, &code, here, w.stop_flag()));
            }
            let Chosen { mut parts, sent: b } = context::beside(pieces, room);
            sent.extend(b);
            w.send(Step::Sent(sent));
            parts.extend([
                before.into(),
                Part::cut(text, piece),
                between.into(),
                original.replaced(),
                instruction.into(),
            ]);
            let question = Question::new(&system, parts).limit(most).knowing(known);
            door::ask(&provider, &question, &back, w.stop_flag(), send);
        });
        if let Some(edit) = self.ai.edit.as_mut() {
            edit.phase = Phase::Writing {
                work,
                lost,
                thinking: false,
            };
        }
    }

    /// Takes what came of the change being written.
    pub(crate) fn ai_edit_poll(&mut self) {
        let Some(edit) = self.ai.edit.as_mut() else {
            return;
        };
        let Phase::Writing {
            work,
            lost,
            thinking,
        } = &mut edit.phase
        else {
            return;
        };
        let mut events = work.items();
        let ended = work.poll();
        if ended.is_some() {
            // What it sent just before it ended.
            events.extend(work.items());
        }
        let mut end = None;
        for event in events {
            let event = match event {
                Step::Sent(sent) => {
                    noted::sent_to(&edit.scribe, &sent, "");
                    edit.sent = sent;
                    continue;
                }
                Step::Said(event) => event,
            };
            match event {
                Event::Text(piece) => edit.answer.push_str(&piece),
                Event::Thinking(_) => *thinking = true,
                Event::Usage(..) => {}
                Event::Done => end = end.or(Some(Phase::Ready)),
                Event::Error(e) => end = end.or(Some(Phase::Failed(e, false))),
            }
        }
        // A change whose work stopped before its end is not offered: a
        // part of it would break the code.
        let end = match ended {
            Some(Ended::Lost) => end.or(Some(Phase::Failed(lost.clone(), false))),
            Some(Ended::Done(())) => end.or(Some(Phase::Ready)),
            None => end,
        };
        match end {
            Some(Phase::Ready) => edit.ready(),
            Some(phase) => edit.phase = phase,
            None => {}
        }
    }

    /// Puts the change in the document, as one step.
    fn accept_edit(&mut self) {
        let t = self.strings();
        let Some(mut edit) = self.ai.edit.take() else {
            return;
        };
        let Some(index) = self.index_of(edit.doc) else {
            return;
        };
        let doc = &mut self.docs[index];
        if doc.buffer.version() != edit.version {
            edit.phase = Phase::Failed(t.ai_edit_changed.to_owned(), false);
            self.ai.edit = Some(edit);
            return;
        }
        edit.scribe.person(What::Accepted, &edit.name, "editor");
        let new = edit.replacement();
        let start = edit.range.start;
        doc.buffer.apply_edits(&[(edit.range.clone(), new.clone())]);
        let end = start + new.trim_end_matches('\n').chars().count();
        doc.buffer.select(start, end);
        doc.view.scroll_to_caret = true;
        self.focus_editor = true;
    }

    /// Leaves the document as it was.
    fn reject_edit(&mut self) {
        self.ai.edit = None;
        self.focus_editor = true;
    }
}

/// What the bar asks for.
#[derive(Default)]
struct Asked {
    send: bool,
    stop: bool,
    accept: bool,
    reject: bool,
    add_key: bool,
}

/// The bar of the change, over the editor.
pub(crate) fn bar(
    wb: &mut Workbench,
    ui: &mut Ui,
    editor: Rect,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(index) = wb.active else {
        return;
    };
    let doc_id = wb.docs[index].id;
    let Some(edit) = wb.ai.edit.as_mut() else {
        return;
    };
    if edit.doc != doc_id {
        return;
    }
    let width = 720.0_f32.min(editor.width() - 40.0);
    if width < 240.0 {
        return;
    }
    let mut asked = Asked::default();
    let accept_key = if cfg!(target_os = "macos") {
        "⌘ Enter"
    } else {
        "Ctrl+Enter"
    };
    let id = Id::unique("vyron-ai-edit");
    let focused = ui.memory(|m| m.has_focus(id));
    let ready = matches!(edit.phase, Phase::Ready);
    // The keys of the bar, before the editor sees them.
    ui.input_mut(|i| {
        if focused && i.consume_key(Modifiers::NONE, Key::Enter) {
            asked.send = true;
        }
        if ready && i.consume_key(Modifiers::COMMAND, Key::Enter) {
            asked.accept = true;
        }
        if (focused || ready) && i.consume_key(Modifiers::NONE, Key::Escape) {
            asked.reject = true;
        }
    });
    let top = editor.left_top() + vec2((editor.width() - width) / 2.0, 8.0);
    let area = Rect::from_min_size(top, vec2(width, (editor.height() - 16.0).max(80.0)));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0, mix(colors.border, colors.accent, 0.45)))
        .corner_radius(10)
        .shadow(child.visuals().popup_shadow)
        .inner_margin(Margin::same(8))
        .show(&mut child, |ui| {
            ui.set_width(width - 18.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icons::SPARKLE)
                        .font(crate::look::icon(15.0))
                        .color(colors.accent),
                );
                let writing = matches!(edit.phase, Phase::Writing { .. });
                let hint = if edit.original.is_empty() {
                    t.ai_edit_write_hint
                } else {
                    t.ai_edit_hint
                };
                let field = ui.available_width() - 2.0 * 30.0;
                let r = ui.add_enabled(
                    !writing,
                    TextEdit::singleline(&mut edit.instruction)
                        .id(id)
                        .hint_text(hint)
                        .font(FontId::proportional(13.5))
                        .desired_width(field)
                        .margin(Margin::symmetric(6, 4)),
                );
                if std::mem::take(&mut edit.focus) {
                    r.request_focus();
                }
                if writing {
                    if icon_button(ui, icons::STOP, t.ai_stop, 26.0, true, colors).clicked() {
                        asked.stop = true;
                    }
                } else if icon_button(
                    ui,
                    icons::SEND,
                    t.ai_send,
                    26.0,
                    !edit.instruction.trim().is_empty(),
                    colors,
                )
                .clicked()
                {
                    asked.send = true;
                }
                if icon_button(ui, icons::CLOSE, t.ai_reject, 26.0, false, colors)
                    .on_hover_text(format!("{} (Esc)", t.ai_reject))
                    .clicked()
                {
                    asked.reject = true;
                }
            });
            if let Phase::Failed(error, key) = &edit.phase {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}  {}", icons::ERROR, t.plain(error)))
                            .color(colors.error),
                    )
                    .wrap(),
                );
                if *key
                    && ui
                        .button(format!("{}  {}", icons::ADD, t.ai_add_key))
                        .clicked()
                {
                    asked.add_key = true;
                }
            }
            if let Phase::Writing { thinking, .. } = &edit.phase
                && edit.answer.is_empty()
            {
                let what = if *thinking {
                    t.ai_thinking
                } else {
                    t.ai_writing
                };
                ui.horizontal(|ui| {
                    crate::spinner::spinner(ui);
                    ui.label(RichText::new(what).color(colors.text_muted));
                });
            }
            let title = fill(t.sent_parts, &[&edit.sent.len()]);
            crate::ai_changes::sent_under(ui, "vyron-ai-edit-sent", title, &edit.sent, t, colors);
            if edit.answer.is_empty() {
                return;
            }
            if edit.gone && ready {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}  {}", icons::WARNING, t.ai_secret_gone))
                            .color(colors.warning),
                    )
                    .wrap(),
                );
            }
            let rows = edit.rows().to_vec();
            let (added, removed) = rows.iter().fold((0, 0), |(a, r), row| match row {
                Row::Added(_) => (a + 1, r),
                Row::Removed(_) => (a, r + 1),
                _ => (a, r),
            });
            ScrollArea::vertical()
                .id_salt("vyron-ai-edit-diff")
                .max_height((area.height() - 110.0).clamp(80.0, 380.0))
                .stick_to_bottom(true)
                .show(ui, |ui| paint_rows(ui, &rows, false, colors));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("+{added}  −{removed}"))
                        .monospace()
                        .size(12.0)
                        .color(colors.text_muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = matches!(edit.phase, Phase::Ready);
                    let same = added == 0 && removed == 0;
                    if ui
                        .add_enabled(ready, egui::Button::new(t.ai_reject))
                        .on_hover_text("Esc")
                        .clicked()
                    {
                        asked.reject = true;
                    }
                    let accept = egui::Button::new(
                        RichText::new(format!("{}  {}", icons::CHECK, t.ai_accept))
                            .color(colors.background),
                    )
                    .fill(colors.accent);
                    if ui
                        .add_enabled(ready && !same, accept)
                        .on_hover_text(accept_key)
                        .clicked()
                    {
                        asked.accept = true;
                    }
                    if ready && same {
                        ui.label(RichText::new(t.ai_edit_same).color(colors.text_muted));
                    }
                });
            });
        });
    if asked.stop
        && let Some(edit) = wb.ai.edit.as_mut()
        && let Phase::Writing { work, .. } = &edit.phase
    {
        work.stop();
        edit.ready();
    }
    if asked.add_key {
        crate::view::open_assistant_settings(wb);
    }
    if asked.reject {
        wb.reject_edit();
    } else if asked.accept {
        wb.accept_edit();
    } else if asked.send {
        wb.ask_edit();
        if let Some(edit) = wb.ai.edit.as_mut() {
            edit.focus = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instruction_names_code_by_its_words() {
        let said = named("Use price_of and CartItem here, not Total nor _x; HTTP stays.");
        assert_eq!(said, "price_of CartItem");
    }

    #[test]
    fn the_code_of_an_answer() {
        assert_eq!(code_of("```rust\nfn a() {}\n```\nDone."), "fn a() {}");
        assert_eq!(code_of("Here:\n```\nx = 1\ny = 2\n```"), "x = 1\ny = 2");
        // Still being written.
        assert_eq!(code_of("```py\nx = 1\ny"), "x = 1\ny");
        assert_eq!(code_of("```py"), "");
        assert_eq!(code_of("\nlet a = 1;\n"), "let a = 1;");
    }

    #[test]
    fn a_problem_is_fixed_by_its_lines_and_its_message() {
        use vyron_lsp::proto::{Diagnostic, Position, Range as Span, Severity};
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| {
            s.appearance.locale = Some(vyron_core::Locale::En);
            // Nowhere: the question fails at once, nothing leaves.
            s.ai.provider = "custom".into();
            s.ai.addresses
                .insert("custom".into(), "http://127.0.0.1:9/v1".into());
        });
        wb.new_document();
        let path = std::env::temp_dir().join("vyron-fix.rs");
        wb.docs[0].set_path(path.clone());
        wb.docs[0]
            .buffer
            .insert("fn main() {\n    let x: u8 = \"1\";\n    x\n}\n");
        let at = |line, character| Position { line, character };
        wb.language.lsp.diagnostics.insert(
            path,
            vec![
                Diagnostic {
                    range: Span {
                        start: at(1, 16),
                        end: at(1, 19),
                    },
                    severity: Severity::Error,
                    message: "mismatched types: expected `u8`, found `&str`".into(),
                    source: Some("rustc".into()),
                    code: None,
                    raw: vyron_lsp::json!({}),
                    by: None,
                },
                Diagnostic {
                    range: Span {
                        start: at(1, 8),
                        end: at(2, 0),
                    },
                    severity: Severity::Warning,
                    message: "unused variable".into(),
                    source: None,
                    code: None,
                    raw: vyron_lsp::json!({}),
                    by: None,
                },
            ],
        );
        // The caret on the line: the error, the more serious, is fixed.
        let caret = wb.docs[0].buffer.rope().line_to_char(1) + 2;
        wb.docs[0].buffer.set_caret(caret, false);
        wb.fix_with_assistant();
        let edit = wb.ai.edit.as_ref().unwrap();
        assert_eq!(edit.original, "    let x: u8 = \"1\";\n");
        assert_eq!(
            edit.instruction,
            "Fix this problem, reported by the language server: mismatched types: expected `u8`, found `&str`"
        );
        assert!(matches!(edit.phase, Phase::Writing { .. }));

        // No problem on the line: the bar, the change to describe.
        wb.ai.edit = None;
        wb.docs[0].buffer.set_caret(0, false);
        wb.fix_with_assistant();
        let edit = wb.ai.edit.as_ref().unwrap();
        assert!(edit.instruction.is_empty());
        assert!(matches!(edit.phase, Phase::Asking));
    }

    #[test]
    fn a_change_whose_work_stops_unexpectedly_is_not_offered() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.new_document();
        wb.docs[0].buffer.insert("fn main() {}\n");
        wb.edit_with_assistant();
        let edit = wb.ai.edit.as_mut().unwrap();
        edit.phase = Phase::Writing {
            work: Task::spawn("vyron-test-lost-edit", &Default::default(), |w| {
                w.send(Step::Said(Event::Text(
                    "```rust\nfn main() {\n    let".into(),
                )));
                panic!("a bug while writing")
            }),
            lost: "« Nora » stopped".into(),
            thinking: false,
        };
        let start = std::time::Instant::now();
        while matches!(wb.ai.edit.as_ref().unwrap().phase, Phase::Writing { .. }) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still writing"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.ai_edit_poll();
        }
        let edit = wb.ai.edit.as_ref().unwrap();
        // Half a function is not offered to put in the code.
        assert!(
            matches!(&edit.phase, Phase::Failed(why, false) if why == "« Nora » stopped"),
            "{:?}",
            edit.phase
        );
    }
}
