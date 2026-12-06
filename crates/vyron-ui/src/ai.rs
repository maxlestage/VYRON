//! The assistant, in the right sidebar: a conversation with the model the
//! person chose, local or at a provider. The selection, or the active file,
//! goes with each question when the chip under the question is on; the
//! answer is written as it comes, and each block of code in it can be
//! inserted at the caret or copied.
//!
//! The conversation is sent on a thread of its own: the window never waits.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, icon, mix, strong};
use crate::markdown::{self, Placed};
use crate::workbench::{RightView, Workbench};
use egui::{
    Align, Frame, Id, Key, Layout, Margin, Modifiers, RichText, ScrollArea, Stroke, TextEdit, Ui,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use vyron_ai::{Event, Message, Provider, Role};
use vyron_core::Strings;
use vyron_core::i18n::fill;

/// The most text of a file sent with a question; around the caret beyond.
const FILE_LIMIT: usize = 48_000;

/// What goes with a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Context {
    /// What it is, for the person: a file, lines of a file.
    pub label: String,
    /// The language of the text, as code fences name it.
    pub language: String,
    /// The text.
    pub text: String,
}

/// A message of the conversation.
pub(crate) struct Turn {
    /// Who says it.
    pub role: Role,
    /// What is said.
    pub text: String,
    /// What went with it.
    pub context: Option<Context>,
    /// The text, read as Markdown, for the length it had.
    blocks: Option<(usize, Vec<Placed>)>,
}

impl Turn {
    fn new(role: Role, text: String, context: Option<Context>) -> Turn {
        Turn {
            role,
            text,
            context,
            blocks: None,
        }
    }

    /// The message sent to the model.
    fn message(&self) -> Message {
        let content = match &self.context {
            Some(c) => format!(
                "{}:\n```{}\n{}\n```\n\n{}",
                c.label, c.language, c.text, self.text
            ),
            None => self.text.clone(),
        };
        Message::new(self.role, content)
    }
}

/// The models of the provider.
enum Models {
    /// Not asked yet.
    Unknown,
    /// Asked, at this address.
    Asking(String, mpsc::Receiver<Result<Vec<String>, String>>),
    /// Known, for this address.
    Known(String, Result<Vec<String>, String>),
}

/// An answer being written.
struct Answering {
    events: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
}

/// The state of the assistant.
pub(crate) struct Assistant {
    /// The conversation.
    pub turns: Vec<Turn>,
    /// The question being written.
    pub input: String,
    /// Whether the selection, or the file, goes with the question.
    pub attach: bool,
    /// The keyboard goes to the question at the next frame.
    pub focus: bool,
    /// What went wrong with the last answer.
    pub error: Option<String>,
    answering: Option<Answering>,
    models: Models,
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant {
            turns: Vec::new(),
            input: String::new(),
            attach: true,
            focus: false,
            error: None,
            answering: None,
            models: Models::Unknown,
        }
    }
}

impl Assistant {
    /// An answer is being written.
    pub(crate) fn is_answering(&self) -> bool {
        self.answering.is_some()
    }

    /// Stops the answer being written; what came stays.
    pub(crate) fn stop(&mut self) {
        if let Some(a) = self.answering.take() {
            a.cancel.store(true, Ordering::Relaxed);
        }
        if self
            .turns
            .last()
            .is_some_and(|t| t.role == Role::Assistant && t.text.is_empty())
        {
            self.turns.pop();
        }
    }

    /// Starts again from nothing.
    pub(crate) fn clear(&mut self) {
        self.stop();
        self.turns.clear();
        self.error = None;
        self.focus = true;
    }
}

/// The part of a text of `limit` characters at most around a character,
/// cut at lines: (the first line, the text).
pub(crate) fn around(text: &str, at: usize, limit: usize) -> (usize, String) {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= limit {
        return (0, text.to_owned());
    }
    let at = at.min(chars.len());
    let mut start = at.saturating_sub(limit / 2);
    let end = (start + limit).min(chars.len());
    start = end.saturating_sub(limit);
    // Whole lines only.
    while start > 0 && chars[start - 1] != '\n' {
        start += 1;
    }
    let mut stop = end;
    while stop < chars.len() && stop > start && chars[stop - 1] != '\n' {
        stop -= 1;
    }
    let first = chars[..start].iter().filter(|&&c| c == '\n').count();
    (first, chars[start..stop].iter().collect())
}

impl Workbench {
    /// Opens the assistant, the keyboard in its question.
    pub(crate) fn ask_assistant(&mut self) {
        self.right = RightView::Ai;
        if !self.settings.layout.right_sidebar {
            self.change_settings(|s| s.layout.right_sidebar = true);
        }
        self.assistant.focus = true;
    }

    /// What would go with a question now: the selection, or the file.
    pub(crate) fn assistant_context(&self) -> Option<Context> {
        let t = self.strings();
        let doc = &self.docs[self.active?];
        let name = doc.title();
        let language = doc.language.name().to_lowercase();
        let selected = doc.buffer.selected_text();
        if !selected.trim().is_empty() {
            let range = doc.buffer.selection().range();
            let (first, _) = doc.buffer.position_of(range.start);
            let (last, _) = doc.buffer.position_of(range.end);
            let (_, text) = around(&selected, 0, FILE_LIMIT);
            return Some(Context {
                label: fill(t.ai_lines, &[&name, &(first + 1), &(last + 1)]),
                language,
                text,
            });
        }
        let rope = doc.buffer.rope();
        if rope.len_chars() == 0 {
            return None;
        }
        let caret = doc.buffer.selection().head;
        let (first, text) = around(&rope.to_string(), caret, FILE_LIMIT);
        let label = if first == 0 && text.chars().count() == rope.len_chars() {
            name
        } else {
            let lines = text.lines().count();
            fill(t.ai_lines, &[&name, &(first + 1), &(first + lines)])
        };
        Some(Context {
            label,
            language,
            text,
        })
    }

    /// Where the model is, as the settings say.
    fn provider(&self) -> Provider {
        let ai = &self.settings.ai;
        let key = (!ai.key_variable.trim().is_empty())
            .then(|| std::env::var(ai.key_variable.trim()).ok())
            .flatten();
        Provider {
            endpoint: ai.endpoint.trim().to_owned(),
            model: ai.model.trim().to_owned(),
            key,
        }
    }

    /// Sends the question being written.
    pub(crate) fn send_question(&mut self) {
        let question = self.assistant.input.trim().to_owned();
        if question.is_empty() || self.assistant.is_answering() {
            return;
        }
        let context = if self.assistant.attach {
            self.assistant_context()
        } else {
            None
        };
        self.assistant.input.clear();
        self.assistant
            .turns
            .push(Turn::new(Role::User, question, context));
        self.ask_model();
    }

    /// Asks the model to answer the conversation.
    fn ask_model(&mut self) {
        let t = self.strings();
        let mut messages = vec![Message::new(Role::System, t.ai_system)];
        messages.extend(self.assistant.turns.iter().map(Turn::message));
        self.assistant
            .turns
            .push(Turn::new(Role::Assistant, String::new(), None));
        self.assistant.error = None;
        let mut provider = self.provider();
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let repaint = self.repaint.clone();
        let no_model = t.ai_no_model;
        let spawned = std::thread::Builder::new()
            .name("vyron-assistant".into())
            .spawn(move || {
                let send = |event: Event| {
                    let _ = sender.send(event);
                    if let Some(ctx) = repaint.get() {
                        ctx.request_repaint();
                    }
                };
                if provider.model.is_empty() {
                    match vyron_ai::models(&provider) {
                        Ok(list) if !list.is_empty() => provider.model = list[0].clone(),
                        Ok(_) | Err(_) => {
                            send(Event::Error(fill(no_model, &[&provider.endpoint])));
                            return;
                        }
                    }
                }
                vyron_ai::stream(&provider, &messages, &stop, send);
            });
        match spawned {
            Ok(_) => self.assistant.answering = Some(Answering { events, cancel }),
            Err(e) => {
                self.assistant.turns.pop();
                self.assistant.error = Some(e.to_string());
            }
        }
    }

    /// Asks again the last question.
    fn retry(&mut self) {
        self.assistant.stop();
        if self
            .assistant
            .turns
            .last()
            .is_some_and(|t| t.role == Role::Assistant)
        {
            self.assistant.turns.pop();
        }
        if self
            .assistant
            .turns
            .last()
            .is_some_and(|t| t.role == Role::User)
        {
            self.ask_model();
        }
    }

    /// Takes what came of the answer being written.
    pub(crate) fn assistant_poll(&mut self) {
        let a = &mut self.assistant;
        if let Models::Asking(endpoint, rx) = &a.models
            && let Ok(list) = rx.try_recv()
        {
            a.models = Models::Known(endpoint.clone(), list);
        }
        let Some(answering) = &a.answering else {
            return;
        };
        let mut end = None;
        loop {
            match answering.events.try_recv() {
                Ok(Event::Text(piece)) => {
                    if let Some(turn) = a.turns.last_mut() {
                        turn.text.push_str(&piece);
                    }
                }
                Ok(Event::Done) => {
                    end = Some(None);
                    break;
                }
                Ok(Event::Error(e)) => {
                    end = Some(Some(e));
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    end = Some(None);
                    break;
                }
            }
        }
        if let Some(error) = end {
            a.answering = None;
            if a.turns
                .last()
                .is_some_and(|t| t.role == Role::Assistant && t.text.is_empty())
            {
                a.turns.pop();
            }
            a.error = error;
        }
    }

    /// Asks the provider for its models, if the address changed.
    fn ask_models(&mut self, again: bool) {
        let endpoint = self.settings.ai.endpoint.trim().to_owned();
        let known = match &self.assistant.models {
            Models::Unknown => None,
            Models::Asking(e, _) | Models::Known(e, _) => Some(e.clone()),
        };
        if !again && known.as_deref() == Some(endpoint.as_str()) {
            return;
        }
        let provider = Provider {
            model: String::new(),
            ..self.provider()
        };
        let (sender, rx) = mpsc::channel();
        let repaint = self.repaint.clone();
        let _ = std::thread::Builder::new()
            .name("vyron-assistant-models".into())
            .spawn(move || {
                let _ = sender.send(vyron_ai::models(&provider));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            });
        self.assistant.models = Models::Asking(endpoint, rx);
    }

    /// Puts code at the caret of the active document.
    fn insert_code(&mut self, code: &str) {
        let Some(index) = self.active else {
            return;
        };
        let doc = &mut self.docs[index];
        doc.buffer.insert(code);
        doc.view.scroll_to_caret = true;
        self.focus_editor = true;
    }
}

/// What a click in the panel asks for.
enum Action {
    Insert(String),
    Link(String),
}

/// The panel of the assistant.
pub(crate) fn view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    wb.ask_models(false);
    header(wb, ui, t, colors);
    egui::Panel::bottom("vyron-ai-question")
        .frame(Frame::NONE.inner_margin(Margin {
            top: 6,
            ..Margin::ZERO
        }))
        .resizable(false)
        .show_separator_line(false)
        .show(ui, |ui| question(wb, ui, t, colors));
    let action = conversation(wb, ui, t, colors);
    match action {
        Some(Action::Insert(code)) => wb.insert_code(&code),
        Some(Action::Link(link)) => ui.ctx().open_url(egui::OpenUrl::new_tab(link)),
        None => {}
    }
}

/// The model, a new conversation, the settings.
fn header(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let current = wb.settings.ai.model.clone();
    let mut choice = None;
    let mut refresh = false;
    let mut clear = false;
    let mut settings = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t.ai_model)
                .color(colors.text_muted)
                .size(12.0),
        );
        let shown = if current.is_empty() {
            match &wb.assistant.models {
                Models::Known(_, Ok(list)) if !list.is_empty() => list[0].clone(),
                _ => "—".to_owned(),
            }
        } else {
            current.clone()
        };
        let text = RichText::new(format!("{shown}  {}", icons::CHEVRON_DOWN)).size(12.0);
        ui.menu_button(text, |ui| match &wb.assistant.models {
            Models::Known(_, Ok(list)) => {
                for name in list {
                    if ui.selectable_label(*name == current, name).clicked() {
                        choice = Some(name.clone());
                    }
                }
            }
            Models::Known(endpoint, Err(_)) => {
                ui.label(fill(t.ai_no_model, &[endpoint]));
            }
            _ => {
                ui.spinner();
            }
        });
        if icon_button(ui, icons::REFRESH, t.ai_refresh, 22.0, false, colors)
            .on_hover_text(t.ai_refresh)
            .clicked()
        {
            refresh = true;
        }
        if icon_button(ui, icons::ADD, t.ai_new, 22.0, false, colors)
            .on_hover_text(t.ai_new)
            .clicked()
        {
            clear = true;
        }
        if icon_button(ui, icons::SETTINGS, t.ai_settings, 22.0, false, colors)
            .on_hover_text(t.ai_settings)
            .clicked()
        {
            settings = true;
        }
    });
    if let Some(name) = choice {
        wb.change_settings(|s| s.ai.model = name);
    }
    if refresh {
        wb.ask_models(true);
    }
    if clear {
        wb.assistant.clear();
    }
    if settings {
        crate::view::open_assistant_settings(wb);
    }
    ui.add_space(2.0);
    ui.separator();
}

/// The messages, the last one at the bottom.
fn conversation(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let mut retry = false;
    let answering = wb.assistant.is_answering();
    let a = &mut wb.assistant;
    ScrollArea::vertical()
        .id_salt("vyron-ai-conversation")
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if a.turns.is_empty() && a.error.is_none() {
                ui.add_space(8.0);
                ui.label(RichText::new(t.ai_empty).color(colors.text));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t.ai_privacy)
                        .color(colors.text_muted)
                        .size(12.0),
                );
            }
            let last = a.turns.len().saturating_sub(1);
            for (i, turn) in a.turns.iter_mut().enumerate() {
                match turn.role {
                    Role::User => user_turn(ui, turn, t, colors),
                    _ => {
                        let writing = answering && i == last;
                        if let Some(x) = assistant_turn(ui, turn, writing, i, t, colors) {
                            action = Some(x);
                        }
                    }
                }
            }
            if answering && a.turns.last().is_some_and(|t| t.text.is_empty()) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(t.ai_writing).color(colors.text_muted));
                });
            }
            if let Some(error) = &a.error {
                Frame::new()
                    .fill(mix(colors.surface, colors.error, 0.12))
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("{}  {error}", icons::ERROR)).color(colors.text),
                        );
                        if ui
                            .button(format!("{}  {}", icons::REFRESH, t.ai_retry))
                            .clicked()
                        {
                            retry = true;
                        }
                    });
            }
            ui.add_space(4.0);
        });
    if retry {
        wb.retry();
    }
    action
}

/// The chip of what goes with a question.
fn chip(ui: &mut Ui, label: &str, on: bool, colors: &Palette) -> egui::Response {
    let color = if on { colors.text } else { colors.text_muted };
    let text = RichText::new(format!("{}  {label}", icons::FILES))
        .size(11.5)
        .color(color);
    let text = if on { text } else { text.strikethrough() };
    let fill = if on {
        mix(colors.surface_alt, colors.accent, 0.18)
    } else {
        colors.surface_alt
    };
    ui.add(
        egui::Button::new(text)
            .fill(fill)
            .stroke(Stroke::new(
                1.0,
                mix(colors.surface_alt, colors.border, 0.7),
            ))
            .corner_radius(10.0)
            .truncate(),
    )
}

fn user_turn(ui: &mut Ui, turn: &Turn, t: &Strings, colors: &Palette) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(t.ai_you)
            .font(strong(12.0))
            .color(colors.text_muted),
    );
    Frame::new()
        .fill(mix(colors.surface, colors.accent, 0.10))
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(c) = &turn.context {
                ui.add_enabled(false, |ui: &mut Ui| chip(ui, &c.label, true, colors));
            }
            ui.add(egui::Label::new(RichText::new(&turn.text).color(colors.text)).wrap());
        });
}

fn assistant_turn(
    ui: &mut Ui,
    turn: &mut Turn,
    writing: bool,
    index: usize,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Action> {
    if turn.text.is_empty() {
        return None;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(icons::SPARKLE)
                .font(icon(12.0))
                .color(colors.accent),
        );
        ui.label(
            RichText::new(t.ai_assistant)
                .font(strong(12.0))
                .color(colors.text_muted),
        );
    });
    let len = turn.text.len();
    if turn.blocks.as_ref().is_none_or(|(l, _)| *l != len) {
        turn.blocks = Some((len, markdown::parse(&turn.text)));
    }
    let blocks = &turn.blocks.as_ref().expect("just read").1;
    let mut action = None;
    let mut n = 0;
    let clicked = ui
        .push_id(("vyron-ai-turn", index), |ui| {
            markdown::inline(ui, blocks, colors, t, &mut |ui, _language, code| {
                n += 1;
                ui.horizontal(|ui| {
                    let insert = ui.add_enabled(
                        !writing,
                        egui::Button::new(
                            RichText::new(format!("{}  {}", icons::INSERT, t.ai_insert)).size(12.0),
                        ),
                    );
                    if insert.clicked() {
                        action = Some(Action::Insert(code.to_owned()));
                    }
                    if ui
                        .button(RichText::new(format!("{}  {}", icons::COPY, t.ai_copy)).size(12.0))
                        .clicked()
                    {
                        ui.ctx().copy_text(code.to_owned());
                    }
                });
            })
        })
        .inner;
    if let Some(markdown::Action::Link(link)) = clicked {
        action = Some(Action::Link(link));
    }
    action
}

/// The question being written, what goes with it, and the button that
/// sends it or stops the answer.
fn question(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let context = wb.assistant_context();
    let answering = wb.assistant.is_answering();
    let id = Id::unique("vyron-ai-question");
    let focused = ui.memory(|m| m.has_focus(id));
    // Enter sends, Shift+Enter makes a new line.
    let enter = focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut send = false;
    let mut stop = false;
    let mut toggle = false;
    {
        Frame::new()
            .fill(colors.surface)
            .stroke(Stroke::new(
                1.0,
                if focused {
                    mix(colors.border, colors.accent, 0.7)
                } else {
                    colors.border
                },
            ))
            .corner_radius(10.0)
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if let Some(c) = &context
                    && chip(ui, &c.label, wb.assistant.attach, colors)
                        .on_hover_text(t.ai_context)
                        .clicked()
                {
                    toggle = true;
                }
                let r = ui.add(
                    TextEdit::multiline(&mut wb.assistant.input)
                        .id(id)
                        .hint_text(t.ai_placeholder)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE),
                );
                if std::mem::take(&mut wb.assistant.focus) {
                    r.request_focus();
                }
                let row = egui::vec2(ui.available_width(), 26.0);
                ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                    if answering {
                        if icon_button(ui, icons::STOP, t.ai_stop, 26.0, true, colors)
                            .on_hover_text(t.ai_stop)
                            .clicked()
                        {
                            stop = true;
                        }
                    } else {
                        let r = icon_button(
                            ui,
                            icons::SEND,
                            t.ai_send,
                            26.0,
                            !wb.assistant.input.trim().is_empty(),
                            colors,
                        )
                        .on_hover_text(t.ai_send);
                        if r.clicked() {
                            send = true;
                        }
                    }
                });
            });
    }
    if toggle {
        wb.assistant.attach = !wb.assistant.attach;
    }
    if stop {
        wb.assistant.stop();
    }
    if send || enter {
        wb.send_question();
        wb.assistant.focus = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_around_the_caret_at_lines() {
        let text: String = (0..100).map(|i| format!("line {i:02}\n")).collect();
        assert_eq!(around(&text, 5, 10_000), (0, text.clone()));
        let at = text.find("line 50").unwrap();
        let (first, part) = around(&text, at, 80);
        assert!(part.contains("line 50"), "{part}");
        assert!(part.starts_with("line "));
        assert!(part.ends_with('\n'));
        assert!(part.chars().count() <= 80);
        assert_eq!(
            part.lines().next(),
            Some(format!("line {first:02}").as_str())
        );
    }
}
