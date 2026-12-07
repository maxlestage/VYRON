//! The assistant, in the right sidebar: a conversation with the model the
//! person chose, free and without a key (Pollinations, by default), on
//! their machine (Ollama, LM Studio), or at a provider of the catalog. The
//! selection, or the active file, goes with each question when the chip
//! under the question is on; the answer is written as it comes, the
//! reasoning of the models that think folded above it, and each block of
//! code in it can be inserted at the caret or copied.
//!
//! The conversation is sent on a thread of its own: the window never waits.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, icon, mix, strong};
use crate::markdown::{self, Placed};
use crate::workbench::{RightView, Workbench};
use egui::{
    Align, CollapsingHeader, Frame, Id, Key, Layout, Margin, Modifiers, RichText, ScrollArea,
    Stroke, TextEdit, Ui,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use vyron_ai::{CATALOG, CUSTOM, Entry, Event, Level, Message, Model, Price, Provider, Role};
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
    /// Where the caret is, said to the model: "The caret is on line 12."
    pub caret: Option<String>,
}

impl Context {
    /// As the model reads it: what it is, the text in a block of code, where
    /// the caret is.
    pub(crate) fn block(&self) -> String {
        let mut block = format!(
            "{}:\n```{}\n{}\n```\n",
            self.label, self.language, self.text
        );
        if let Some(caret) = &self.caret {
            block.push_str(caret);
            block.push('\n');
        }
        block
    }
}

/// A message of the conversation.
pub(crate) struct Turn {
    /// Who says it.
    pub role: Role,
    /// What is said.
    pub text: String,
    /// What the model thought before it answered.
    pub thinking: String,
    /// The model that answered, when it is known.
    pub model: String,
    /// The tokens sent and received; whether they were estimated.
    pub usage: Option<(u64, u64, bool)>,
    /// What went with it.
    pub context: Option<Context>,
    /// What it named with `@`: files, the problems, the changes…
    pub mentions: Vec<Context>,
    /// The text, read as Markdown, for the length it had.
    blocks: Option<(usize, Vec<Placed>)>,
    /// The task of the agent this answer is.
    pub run: Option<Box<crate::agent::Run>>,
}

impl Turn {
    pub(crate) fn new(role: Role, text: String, context: Option<Context>) -> Turn {
        Turn {
            role,
            text,
            thinking: String::new(),
            model: String::new(),
            usage: None,
            context,
            mentions: Vec::new(),
            blocks: None,
            run: None,
        }
    }

    /// The message sent to the model.
    fn message(&self) -> Message {
        let mut content = String::new();
        for c in self.context.iter().chain(&self.mentions) {
            content.push_str(&c.block());
        }
        content.push_str(&self.text);
        Message::new(self.role, content)
    }
}

/// The models of the provider.
pub(crate) enum Models {
    /// Not asked yet.
    Unknown,
    /// Asked, of this provider at this address.
    Asking(String, mpsc::Receiver<Result<Vec<Model>, String>>),
    /// Known, for this provider at this address.
    Known(String, Result<Vec<Model>, String>),
}

/// An answer being written.
struct Answering {
    events: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    /// The characters sent, to estimate the tokens when the provider does
    /// not count them.
    sent: usize,
}

/// The key of a provider, in the settings: typed, saved, tested.
#[derive(Default)]
pub(crate) struct KeyEntry {
    /// The provider it is for.
    pub provider: String,
    /// The key being typed.
    pub input: String,
    /// A key is saved for the provider.
    pub saved: bool,
    /// Asked: save the key typed, and test the provider.
    pub save: bool,
    /// Asked: forget the key saved.
    pub forget: bool,
    /// The test under way.
    test: Option<mpsc::Receiver<Result<usize, String>>>,
    /// How the last test went: the number of models, or why it failed.
    pub result: Option<Result<usize, String>>,
}

impl KeyEntry {
    /// A test is under way.
    pub(crate) fn testing(&self) -> bool {
        self.test.is_some()
    }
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
    /// The provider whose key is missing, for the link to make one.
    pub missing_key: Option<&'static Entry>,
    /// The key in the settings.
    pub key: KeyEntry,
    /// The models of Ollama, downloaded and removed.
    pub ollama: crate::ollama::Ollama,
    /// A question is a task for the agent.
    pub agent: bool,
    /// The proposal chosen for what is typed after `@`.
    pub pick: usize,
    /// Proposals for what is typed after `@` were shown.
    pub proposing: bool,
    /// The rules of the project, as last read.
    pub(crate) rules: crate::ai_context::RulesCache,
    answering: Option<Answering>,
    pub(crate) models: Models,
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant {
            turns: Vec::new(),
            input: String::new(),
            attach: true,
            focus: false,
            error: None,
            missing_key: None,
            key: KeyEntry::default(),
            ollama: crate::ollama::Ollama::default(),
            agent: false,
            pick: 0,
            proposing: false,
            rules: Default::default(),
            answering: None,
            models: Models::Unknown,
        }
    }
}

impl Assistant {
    /// An answer is being written.
    pub(crate) fn is_answering(&self) -> bool {
        self.answering.is_some() || self.agent_running()
    }

    /// The agent is at a task.
    pub(crate) fn agent_running(&self) -> bool {
        self.turns
            .last()
            .and_then(|t| t.run.as_ref())
            .is_some_and(|r| r.running())
    }

    /// Stops the answer being written; what came stays.
    pub(crate) fn stop(&mut self) {
        if let Some(a) = self.answering.take() {
            a.cancel.store(true, Ordering::Relaxed);
        }
        // The task ends at the next moment it can, its changes kept to
        // review.
        if let Some(run) = self.turns.last().and_then(|t| t.run.as_ref()) {
            run.stop();
            return;
        }
        if self.turns.last().is_some_and(|t| {
            t.role == Role::Assistant && t.text.is_empty() && t.thinking.is_empty()
        }) {
            self.turns.pop();
        }
    }

    /// Starts again from nothing.
    pub(crate) fn clear(&mut self) {
        self.stop();
        self.turns.clear();
        self.error = None;
        self.missing_key = None;
        self.focus = true;
    }
}

/// Leaves out the oldest messages of a conversation longer than `limit`
/// characters (0: no limit), the instructions and the last question kept.
pub(crate) fn fit(messages: &mut Vec<Message>, limit: usize) {
    if limit == 0 {
        return;
    }
    let size = |m: &[Message]| m.iter().map(|m| m.content.chars().count()).sum::<usize>();
    while size(messages) > limit && messages.len() > 2 {
        messages.remove(1);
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
        self.focus_editor = false;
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
            let (_, text) = around(&selected, 0, self.context_limit());
            return Some(Context {
                label: fill(t.ai_lines, &[&name, &(first + 1), &(last + 1)]),
                language,
                text,
                caret: None,
            });
        }
        let rope = doc.buffer.rope();
        if rope.len_chars() == 0 {
            return None;
        }
        let caret = doc.buffer.selection().head;
        let (first, text) = around(&rope.to_string(), caret, self.context_limit());
        let label = if first == 0 && text.chars().count() == rope.len_chars() {
            name
        } else {
            let lines = text.lines().count();
            fill(t.ai_lines, &[&name, &(first + 1), &(first + lines)])
        };
        let (line, _) = doc.buffer.position_of(caret);
        Some(Context {
            label,
            language,
            text,
            caret: Some(fill(t.ai_caret, &[&(line + 1)])),
        })
    }

    /// The most text of a file that goes with a question, for the
    /// provider: some take only short conversations.
    pub(crate) fn context_limit(&self) -> usize {
        match vyron_ai::find(&self.settings.ai.provider).prompt_limit {
            0 => FILE_LIMIT,
            limit => FILE_LIMIT.min(limit * 6 / 10),
        }
    }

    /// Where the model is, as the settings say.
    pub(crate) fn provider(&self) -> Provider {
        self.provider_of(&self.settings.ai)
    }

    /// Where the model is, as these settings say: the key saved in VYRON,
    /// else that of the environment variable of the provider.
    pub(crate) fn provider_of(&self, ai: &vyron_settings::AiSettings) -> Provider {
        let entry = vyron_ai::find(&ai.provider);
        let address = ai.address();
        let key = self.keys.get(entry.id).map(str::to_owned).or_else(|| {
            (!entry.key_variable.is_empty())
                .then(|| std::env::var(entry.key_variable).ok())
                .flatten()
                .filter(|k| !k.trim().is_empty())
        });
        Provider {
            entry,
            endpoint: if address.is_empty() {
                entry.base.to_owned()
            } else {
                address.trim_end_matches('/').to_owned()
            },
            model: ai.model().to_owned(),
            key,
            level: Level::parse(&ai.level).unwrap_or_default(),
        }
    }

    /// Before the key row of the settings is drawn: for the provider of
    /// `ai`, what is saved, and how the test went.
    pub(crate) fn key_entry_before(&mut self, ai: &vyron_settings::AiSettings) {
        let saved = self.keys.get(&ai.provider).is_some();
        let k = &mut self.assistant.key;
        if k.provider != ai.provider {
            *k = KeyEntry {
                provider: ai.provider.clone(),
                ..KeyEntry::default()
            };
        }
        k.saved = saved;
        if let Some(rx) = &k.test
            && let Ok(result) = rx.try_recv()
        {
            k.test = None;
            k.result = Some(result);
        }
    }

    /// After the key row is drawn: saves, forgets, tests, as asked.
    pub(crate) fn key_entry_after(&mut self, ai: &vyron_settings::AiSettings) {
        let k = &mut self.assistant.key;
        let (save, forget) = (std::mem::take(&mut k.save), std::mem::take(&mut k.forget));
        if !save && !forget {
            return;
        }
        let input = std::mem::take(&mut k.input);
        let provider_id = ai.provider.clone();
        let written = if forget {
            self.keys.set(&provider_id, None)
        } else if !input.trim().is_empty() {
            self.keys.set(&provider_id, Some(&input))
        } else {
            Ok(())
        };
        let k = &mut self.assistant.key;
        k.result = None;
        if let Err(e) = written {
            k.result = Some(Err(e.to_string()));
            return;
        }
        k.saved = self.keys.get(&provider_id).is_some();
        // The models are asked again, with the key.
        self.assistant.models = Models::Unknown;
        self.assistant.missing_key = None;
        self.assistant.error = None;
        if forget {
            return;
        }
        let provider = Provider {
            model: String::new(),
            ..self.provider_of(ai)
        };
        let (sender, rx) = mpsc::channel();
        let repaint = self.repaint.clone();
        let _ = std::thread::Builder::new()
            .name("vyron-assistant-test".into())
            .spawn(move || {
                let _ = sender.send(vyron_ai::models(&provider).map(|m| m.len()));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            });
        self.assistant.key.test = Some(rx);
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
        let files = self.mention_files();
        let mentions = self.mention_contexts(&crate::ai_context::mentions(&question, &files));
        if self.assistant.agent {
            self.start_agent(question, context, mentions);
            return;
        }
        let mut turn = Turn::new(Role::User, question, context);
        turn.mentions = mentions;
        self.assistant.turns.push(turn);
        self.ask_model();
    }

    /// The provider, ready to be asked: its key there, its model known if
    /// it can be. None, the error said, if its key is missing.
    pub(crate) fn ready_provider(&mut self) -> Option<Provider> {
        let t = self.strings();
        let mut provider = self.provider();
        self.assistant.error = None;
        self.assistant.missing_key = None;
        if provider.entry.needs_key && provider.key.is_none() {
            let entry = provider.entry;
            self.assistant.error =
                Some(fill(t.ai_key_missing, &[&entry.name, &entry.key_variable]));
            self.assistant.missing_key = Some(entry);
            return None;
        }
        if provider.model.is_empty()
            && let Models::Known(_, Ok(list)) = &self.assistant.models
            && let Some(first) = list.first()
        {
            provider.model = first.id.clone();
        }
        Some(provider)
    }

    /// Asks the model to answer the conversation.
    fn ask_model(&mut self) {
        let t = self.strings();
        let Some(provider) = self.ready_provider() else {
            return;
        };
        let mut provider = provider;
        let mut system = t.ai_system.to_owned();
        // What the team wrote down to keep in mind (Project Memory).
        let memory = self.memory.memory.brief(crate::agent::MEMORY_BUDGET);
        if !memory.is_empty() {
            system.push_str("\n\n");
            system.push_str(&memory);
        }
        // What the team asks of AI tools in this project.
        if let Some(rules) = self.project_rules() {
            system.push_str("\n\n");
            system.push_str(&rules.text);
        }
        let hint = t.ai_level_hints[provider.level.index()];
        let mut messages = vec![];
        messages.extend(
            self.assistant
                .turns
                .iter()
                .filter(|t| !t.text.trim().is_empty())
                .map(Turn::message),
        );
        let sent = system.chars().count()
            + messages
                .iter()
                .map(|m| m.content.chars().count())
                .sum::<usize>();
        let mut answer = Turn::new(Role::Assistant, String::new(), None);
        answer.model = provider.model.clone();
        self.assistant.turns.push(answer);
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let repaint = self.repaint.clone();
        let no_model = t.ai_no_model;
        let name = provider_name(provider.entry, t);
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
                    let first = vyron_ai::models(&provider)
                        .ok()
                        .and_then(|list| list.into_iter().next())
                        .or_else(|| vyron_ai::usual_models(provider.entry).into_iter().next());
                    match first {
                        Some(m) => provider.model = m.id,
                        None => {
                            send(Event::Error(fill(no_model, &[&name])));
                            return;
                        }
                    }
                }
                // A model with no setting of its own is told in words.
                if !hint.is_empty() && !provider.thinks_natively() {
                    system.push_str("\n\n");
                    system.push_str(hint);
                }
                messages.insert(0, Message::new(Role::System, system));
                fit(&mut messages, provider.entry.prompt_limit);
                vyron_ai::stream(&provider, &messages, &stop, send);
            });
        match spawned {
            Ok(_) => {
                self.assistant.answering = Some(Answering {
                    events,
                    cancel,
                    sent,
                })
            }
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
        self.ollama_poll();
        self.agent_poll();
        self.inline_poll();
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
                Ok(Event::Thinking(piece)) => {
                    if let Some(turn) = a.turns.last_mut() {
                        turn.thinking.push_str(&piece);
                    }
                }
                Ok(Event::Usage(input, output)) => {
                    if let Some(turn) = a.turns.last_mut() {
                        turn.usage = Some((input, output, false));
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
            let sent = answering.sent;
            if let Some(turn) = a.turns.last_mut()
                && turn.role == Role::Assistant
                && turn.usage.is_none()
                && !turn.text.is_empty()
            {
                let received = turn.text.chars().count() + turn.thinking.chars().count();
                turn.usage = Some((sent.div_ceil(4) as u64, received.div_ceil(4) as u64, true));
            }
            a.answering = None;
            if a.turns.last().is_some_and(|t| {
                t.role == Role::Assistant && t.text.is_empty() && t.thinking.is_empty()
            }) {
                a.turns.pop();
            }
            a.error = error;
        }
    }

    /// Which provider, at which address: what the models known are of.
    fn models_key(&self) -> String {
        let p = self.provider();
        format!("{}@{}", p.entry.id, p.endpoint)
    }

    /// Asks the provider for its models, if it changed.
    pub(crate) fn ask_models(&mut self, again: bool) {
        let key = self.models_key();
        let known = match &self.assistant.models {
            Models::Unknown => None,
            Models::Asking(k, _) | Models::Known(k, _) => Some(k.clone()),
        };
        if !again && known.as_deref() == Some(key.as_str()) {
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
        self.assistant.models = Models::Asking(key, rx);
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
    Agent(crate::agent::Asked),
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
        Some(Action::Agent(asked)) => wb.agent_asked(asked),
        None => {}
    }
}

/// The name of a provider, for a person.
pub(crate) fn provider_name(entry: &Entry, t: &Strings) -> String {
    if entry.id == CUSTOM {
        t.ai_custom.to_owned()
    } else {
        entry.name.to_owned()
    }
}

/// A small badge after a name.
fn badge(ui: &mut Ui, text: &str, color: egui::Color32, colors: &Palette) {
    Frame::new()
        .fill(mix(colors.surface_alt, color, 0.18))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(5, 0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color));
        });
}

/// A provider, a model, in a menu: its name and its badges.
fn menu_row(
    ui: &mut Ui,
    selected: bool,
    name: &str,
    badges: &[(&str, egui::Color32)],
    detail: Option<&str>,
    colors: &Palette,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        let r = ui.selectable_label(selected, name);
        clicked = r.clicked();
        if let Some(d) = detail {
            r.on_hover_text(d);
        }
        for (text, color) in badges {
            badge(ui, text, *color, colors);
        }
    });
    clicked
}

/// The provider, the model, a new conversation, the settings.
fn header(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let provider = wb.provider();
    let current = provider.model.clone();
    let mut chosen_provider = None;
    let mut choice = None;
    let mut refresh = false;
    let mut clear = false;
    let mut settings = false;
    let mut remove = None;
    let mut pull = None;
    let ollama = provider.entry.kind == vyron_ai::Kind::Ollama;
    ui.horizontal(|ui| {
        let text = RichText::new(format!(
            "{}  {}",
            provider_name(provider.entry, t),
            icons::CHEVRON_DOWN
        ))
        .size(12.0)
        .strong();
        ui.menu_button(text, |ui| {
            ui.set_min_width(240.0);
            for entry in CATALOG {
                let mut badges = Vec::new();
                if entry.free {
                    badges.push((t.ai_free, colors.success));
                }
                if entry.local {
                    badges.push((t.ai_local, colors.accent));
                }
                let detail = (!entry.key_variable.is_empty())
                    .then(|| fill(t.ai_key_from, &[&entry.key_variable]));
                if menu_row(
                    ui,
                    entry.id == provider.entry.id,
                    &provider_name(entry, t),
                    &badges,
                    detail.as_deref(),
                    colors,
                ) {
                    chosen_provider = Some(entry.id);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(t.ai_provider);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, icons::SETTINGS, t.ai_settings, 22.0, false, colors)
                .on_hover_text(t.ai_settings)
                .clicked()
            {
                settings = true;
            }
            if icon_button(ui, icons::ADD, t.ai_new, 22.0, false, colors)
                .on_hover_text(t.ai_new)
                .clicked()
            {
                clear = true;
            }
            if icon_button(ui, icons::REFRESH, t.ai_refresh, 22.0, false, colors)
                .on_hover_text(t.ai_refresh)
                .clicked()
            {
                refresh = true;
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t.ai_model)
                .color(colors.text_muted)
                .size(12.0),
        );
        let (list, error) = match &wb.assistant.models {
            Models::Known(_, Ok(list)) if !list.is_empty() => (list.clone(), None),
            Models::Known(_, Ok(_)) => (vyron_ai::usual_models(provider.entry), None),
            Models::Known(_, Err(e)) => (vyron_ai::usual_models(provider.entry), Some(e.clone())),
            _ => (Vec::new(), None),
        };
        let shown = if current.is_empty() {
            list.first().map_or("—".to_owned(), |m| m.id.clone())
        } else {
            current.clone()
        };
        let text = RichText::new(format!("{shown}  {}", icons::CHEVRON_DOWN)).size(12.0);
        // The name of a model to download is typed in the menu: a click
        // in it does not close it.
        let config = egui::containers::menu::MenuConfig::new().close_behavior(if ollama {
            egui::PopupCloseBehavior::CloseOnClickOutside
        } else {
            egui::PopupCloseBehavior::CloseOnClick
        });
        egui::containers::menu::MenuButton::new(text)
            .config(config)
            .ui(ui, |ui| {
                ui.set_min_width(220.0);
                if let Some(e) = &error {
                    ui.label(
                        RichText::new(format!("{}  {e}", icons::WARNING))
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                    ui.separator();
                }
                if list.is_empty() {
                    if matches!(wb.assistant.models, Models::Asking(..)) {
                        ui.spinner();
                    } else {
                        ui.label(fill(t.ai_no_model, &[&provider_name(provider.entry, t)]));
                    }
                }
                ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for m in &list {
                        let badges: &[(&str, egui::Color32)] = if m.free && !provider.entry.local {
                            &[(t.ai_free, colors.success)]
                        } else {
                            &[]
                        };
                        ui.horizontal(|ui| {
                            if menu_row(
                                ui,
                                m.id == shown,
                                &m.id,
                                badges,
                                m.detail.as_deref(),
                                colors,
                            ) {
                                choice = Some(m.id.clone());
                                ui.close();
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ollama
                                    && icon_button(
                                        ui,
                                        icons::TRASH,
                                        t.ai_delete_model,
                                        18.0,
                                        false,
                                        colors,
                                    )
                                    .on_hover_text(t.ai_delete_model)
                                    .clicked()
                                {
                                    remove = Some(m.id.clone());
                                    ui.close();
                                }
                                if let Some(p) = m.price.filter(|_| !m.free) {
                                    ui.label(
                                        RichText::new(price_label(p, t))
                                            .size(11.0)
                                            .color(colors.text_muted),
                                    )
                                    .on_hover_text(t.ai_price_hint);
                                }
                            });
                        });
                    }
                });
                if ollama && !matches!(wb.assistant.models, Models::Known(_, Err(_))) {
                    let installed: Vec<String> = list.iter().map(|m| m.id.clone()).collect();
                    if let Some(m) =
                        crate::ollama::pull_row(&mut wb.assistant.ollama, &installed, ui, t, colors)
                    {
                        pull = Some(m);
                        ui.close();
                    }
                }
            });
        if let Some(m) = list.iter().find(|m| m.id == shown)
            && m.free
            && !provider.entry.local
        {
            badge(ui, t.ai_free, colors.success, colors);
        }
    });
    if let Some(id) = chosen_provider {
        wb.change_settings(|s| s.ai.provider = id.to_owned());
        wb.assistant.missing_key = None;
        wb.assistant.error = None;
    }
    if let Some(name) = choice {
        wb.change_settings(|s| {
            let provider = s.ai.provider.clone();
            s.ai.models.insert(provider, name);
        });
    }
    if refresh {
        wb.ask_models(true);
    }
    if let Some(model) = remove {
        wb.assistant.ollama.confirm = Some(model);
    }
    if let Some(model) = pull {
        wb.pull_model(&model);
    }
    if ollama {
        crate::ollama::status(wb, ui, t, colors);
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
    let mut add_key = false;
    let answering = wb.assistant.is_answering();
    let entry = wb.provider().entry;
    let name = provider_name(entry, t);
    let entry_id = entry.id;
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
                    RichText::new(fill(t.ai_privacy, &[&name]))
                        .color(colors.text_muted)
                        .size(12.0),
                );
            }
            let last = a.turns.len().saturating_sub(1);
            let prices: Vec<Option<Price>> = a
                .turns
                .iter()
                .map(|turn| price_of(entry_id, &a.models, &turn.model))
                .collect();
            for (i, turn) in a.turns.iter_mut().enumerate() {
                match turn.role {
                    Role::User => user_turn(ui, turn, t, colors),
                    _ => {
                        let writing = answering && i == last;
                        if let Some(x) = assistant_turn(ui, turn, writing, i, prices[i], t, colors)
                        {
                            action = Some(x);
                        }
                    }
                }
            }
            if answering
                && a.turns
                    .last()
                    .is_some_and(|t| t.text.is_empty() && t.run.is_none())
            {
                let thinking = a.turns.last().is_some_and(|t| !t.thinking.is_empty());
                ui.horizontal(|ui| {
                    ui.spinner();
                    let what = if thinking {
                        t.ai_thinking
                    } else {
                        t.ai_writing
                    };
                    ui.label(RichText::new(what).color(colors.text_muted));
                });
            }
            let (tokens, cost, priced) = a.turns.iter().zip(&prices).fold(
                (0u64, 0f64, false),
                |(n, c, any), (turn, price)| match (turn.usage, price) {
                    (Some((i, o, _)), Some(p)) => (n + i + o, c + p.cost(i, o), true),
                    (Some((i, o, _)), None) => (n + i + o, c, any),
                    _ => (n, c, any),
                },
            );
            if tokens > 0 && !answering && a.turns.len() > 2 {
                let cost = if priced {
                    format!(" · {}", money(cost, t))
                } else {
                    String::new()
                };
                ui.label(
                    RichText::new(fill(t.ai_total, &[&tokens, &cost]))
                        .size(11.0)
                        .color(colors.text_muted),
                );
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
                        if let Some(entry) = a.missing_key {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .button(format!("{}  {}", icons::ADD, t.ai_add_key))
                                    .clicked()
                                {
                                    add_key = true;
                                }
                                if !entry.key_url.is_empty() {
                                    ui.hyperlink_to(
                                        format!("{}  {}", icons::LINK, t.ai_get_key),
                                        entry.key_url,
                                    );
                                }
                            });
                        } else if ui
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
    if add_key {
        crate::view::open_assistant_settings(wb);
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
            if turn.context.is_some() || !turn.mentions.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for c in turn.context.iter().chain(&turn.mentions) {
                        ui.add_enabled(false, |ui: &mut Ui| chip(ui, &c.label, true, colors));
                    }
                });
            }
            ui.add(egui::Label::new(RichText::new(&turn.text).color(colors.text)).wrap());
        });
}

fn assistant_turn(
    ui: &mut Ui,
    turn: &mut Turn,
    writing: bool,
    index: usize,
    price: Option<Price>,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Action> {
    if turn.text.is_empty() && turn.thinking.is_empty() && turn.run.is_none() {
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
            RichText::new(if turn.run.is_some() {
                t.agent
            } else {
                t.ai_assistant
            })
            .font(strong(12.0))
            .color(colors.text_muted),
        );
    });
    if let Some(run) = turn.run.as_deref_mut() {
        crate::agent::steps(ui, run, index, t, colors);
    }
    if !turn.thinking.is_empty() {
        let title = RichText::new(format!("{}  {}", icons::LIGHTBULB, t.ai_reasoning))
            .size(12.0)
            .color(colors.text_muted);
        CollapsingHeader::new(title)
            .id_salt(("vyron-ai-reasoning", index))
            .default_open(false)
            .show(ui, |ui| {
                Frame::new()
                    .stroke(Stroke::new(1.0, colors.border))
                    .corner_radius(6.0)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(turn.thinking.trim())
                                    .size(12.0)
                                    .italics()
                                    .color(colors.text_muted),
                            )
                            .wrap(),
                        );
                    });
            });
    }
    if turn.text.is_empty() {
        return turn
            .run
            .as_deref_mut()
            .and_then(|run| crate::agent::review(ui, run, index, t, colors))
            .map(Action::Agent);
    }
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
    if let Some(run) = turn.run.as_deref_mut()
        && let Some(asked) = crate::agent::review(ui, run, index, t, colors)
    {
        action = Some(Action::Agent(asked));
    }
    if let (Some((input, output, estimated)), false) = (turn.usage, writing) {
        let mut text = format!(
            "{}{input} → {output} tokens",
            if estimated { "≈ " } else { "" }
        );
        if let Some(p) = price {
            text.push_str(" · ");
            text.push_str(&money(p.cost(input, output), t));
        }
        if !turn.model.is_empty() {
            text = format!("{} · {text}", turn.model);
        }
        let hint = if estimated {
            format!("{}\n{}", t.ai_usage_hint, t.ai_estimated)
        } else {
            t.ai_usage_hint.to_owned()
        };
        ui.label(RichText::new(text).size(11.0).color(colors.text_muted))
            .on_hover_text(hint);
    }
    action
}

/// The price of a model: as the provider gave it with its list, or as it
/// is known.
fn price_of(provider: &str, models: &Models, model: &str) -> Option<Price> {
    if model.is_empty() {
        return None;
    }
    if let Models::Known(_, Ok(list)) = models
        && let Some(m) = list.iter().find(|m| m.id == model)
    {
        return m.price;
    }
    vyron_ai::price(provider, model)
}

/// A number with the decimal mark of the language.
fn decimal(value: f64, places: usize, t: &Strings) -> String {
    format!("{value:.places$}").replace('.', t.ai_decimal)
}

/// An amount of dollars, as precise as it needs to be.
pub(crate) fn money(value: f64, t: &Strings) -> String {
    let places = if value == 0.0 {
        0
    } else if value < 0.01 {
        4
    } else {
        2
    };
    format!("{} $", decimal(value, places, t))
}

/// A price per million tokens: sent → received.
fn price_label(p: Price, t: &Strings) -> String {
    format!(
        "{} → {} $",
        per_million(p.input, t),
        per_million(p.output, t)
    )
}

/// A price per million tokens: two decimals, a third when it counts.
fn per_million(value: f64, t: &Strings) -> String {
    let mut text = format!("{value:.3}");
    if text.ends_with('0') {
        text.pop();
    }
    text.replace('.', t.ai_decimal)
}

/// How much the model thinks: the level, and the menu to change it.
fn level_menu(ui: &mut Ui, current: Level, t: &'static Strings, colors: &Palette) -> Option<Level> {
    let mut chosen = None;
    let text = RichText::new(format!(
        "{}  {}  {}",
        icons::LIGHTBULB,
        t.ai_levels[current.index()],
        icons::CHEVRON_DOWN
    ))
    .size(11.5)
    .color(colors.text_muted);
    ui.menu_button(text, |ui| {
        ui.set_min_width(260.0);
        ui.label(
            RichText::new(t.ai_level)
                .font(strong(12.0))
                .color(colors.text_muted),
        );
        for l in Level::ALL {
            let r = ui.selectable_label(l == current, t.ai_levels[l.index()]);
            ui.label(
                RichText::new(t.ai_level_details[l.index()])
                    .size(11.0)
                    .color(colors.text_muted),
            );
            if r.clicked() {
                chosen = Some(l);
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(format!(
        "{} · {}",
        t.ai_level,
        t.ai_level_details[current.index()]
    ));
    chosen
}

/// The question being written, what goes with it, and the button that
/// sends it or stops the answer.
fn question(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let context = wb.assistant_context();
    let answering = wb.assistant.is_answering();
    let rules = wb.project_rules();
    let id = Id::unique("vyron-ai-question");
    let focused = ui.memory(|m| m.has_focus(id));
    // After `@`: what can be named, chosen with the arrows, Tab or Enter.
    // A click on a proposal takes the keyboard from the question: they
    // stay while the button is held.
    let clicking =
        wb.assistant.proposing && ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    // A name typed whole: Enter sends, Tab still completes it.
    let mut whole = false;
    let proposals = match crate::ai_context::typing(&wb.assistant.input) {
        Some(name) if focused || clicking => {
            let name = name.to_owned();
            let files = wb.want_project_files().unwrap_or_default();
            let list = crate::ai_context::proposals(&name, &files, t, 7);
            whole = list
                .iter()
                .any(|p| p.insert.to_lowercase() == name.to_lowercase());
            list
        }
        _ => Vec::new(),
    };
    wb.assistant.proposing = !proposals.is_empty();
    if proposals.is_empty() {
        wb.assistant.pick = 0;
    } else {
        wb.assistant.pick = wb.assistant.pick.min(proposals.len() - 1);
    }
    let mut chosen = None;
    if !proposals.is_empty() {
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                wb.assistant.pick = (wb.assistant.pick + 1) % proposals.len();
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                wb.assistant.pick = (wb.assistant.pick + proposals.len() - 1) % proposals.len();
            }
            if i.consume_key(Modifiers::NONE, Key::Tab)
                || (!whole && i.consume_key(Modifiers::NONE, Key::Enter))
            {
                chosen = Some(wb.assistant.pick);
            }
        });
    }
    // Enter sends, Shift+Enter makes a new line.
    let enter =
        focused && chosen.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut send = false;
    let mut stop = false;
    let mut toggle = false;
    let mut agent = false;
    let current_level = Level::parse(&wb.settings.ai.level).unwrap_or_default();
    let mut level = None;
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
                let hint = if wb.assistant.agent {
                    t.agent_placeholder
                } else {
                    t.ai_placeholder
                };
                let r = ui.add(
                    TextEdit::multiline(&mut wb.assistant.input)
                        .id(id)
                        .hint_text(hint)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE),
                );
                if std::mem::take(&mut wb.assistant.focus) {
                    r.request_focus();
                }
                for (i, p) in proposals.iter().enumerate() {
                    let on = i == wb.assistant.pick;
                    let text = RichText::new(format!("@{}", p.insert))
                        .size(12.0)
                        .color(if on { colors.text } else { colors.text_muted });
                    let r = ui
                        .add(
                            egui::Button::selectable(on, text)
                                .min_size(egui::vec2(ui.available_width(), 0.0))
                                .right_text(
                                    RichText::new(&p.detail).size(11.0).color(colors.text_muted),
                                ),
                        )
                        .on_hover_text(&p.detail);
                    if r.clicked() {
                        chosen = Some(i);
                    }
                }
                if let Some(rules) = &rules {
                    ui.label(
                        RichText::new(format!(
                            "{}  {}",
                            icons::BOOK,
                            fill(t.ai_rules, &[&rules.files.join(", ")])
                        ))
                        .size(11.0)
                        .color(colors.text_muted),
                    )
                    .on_hover_text(t.ai_rules_hint);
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
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        if let Some(l) = level_menu(ui, current_level, t, colors) {
                            level = Some(l);
                        }
                        let on = wb.assistant.agent;
                        let text = RichText::new(format!("{}  {}", icons::ROCKET, t.agent))
                            .size(11.5)
                            .color(if on { colors.text } else { colors.text_muted });
                        let r = ui
                            .add_enabled(
                                !answering,
                                egui::Button::selectable(on, text).corner_radius(10.0),
                            )
                            .on_hover_text(t.agent_hint);
                        if r.clicked() {
                            agent = true;
                        }
                    });
                });
            });
    }
    if let Some(i) = chosen
        && let Some(p) = proposals.get(i)
    {
        wb.assistant.input = crate::ai_context::complete(&wb.assistant.input, &p.insert);
        wb.assistant.pick = 0;
        wb.assistant.focus = true;
        // The caret after what was chosen.
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let end = egui::text::CCursor::new(wb.assistant.input.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
    }
    if let Some(l) = level {
        wb.change_settings(|s| s.ai.level = l.id().to_owned());
    }
    if toggle {
        wb.assistant.attach = !wb.assistant.attach;
    }
    if agent {
        wb.assistant.agent = !wb.assistant.agent;
        wb.assistant.focus = true;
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
    fn a_long_conversation_loses_its_oldest_messages() {
        let m = |role, n: usize| Message::new(role, "x".repeat(n));
        let mut messages = vec![
            m(Role::System, 10),
            m(Role::User, 50),
            m(Role::Assistant, 50),
            m(Role::User, 30),
        ];
        fit(&mut messages, 0);
        assert_eq!(messages.len(), 4);
        fit(&mut messages, 100);
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1].role, Role::Assistant);
        fit(&mut messages, 10);
        assert_eq!(messages.len(), 2, "the instructions and the question stay");
        assert_eq!(messages[1].content.len(), 30);
    }

    #[test]
    fn prices_read_well() {
        let t = &vyron_core::i18n::EN;
        assert_eq!(per_million(0.1, t), "0.10");
        assert_eq!(per_million(0.0999999, t), "0.10");
        assert_eq!(per_million(0.075, t), "0.075");
        assert_eq!(per_million(25.0, t), "25.00");
        assert_eq!(per_million(0.05, &vyron_core::i18n::FR), "0,05");
        assert_eq!(money(0.0123, t), "0.01 $");
        assert_eq!(money(0.004, t), "0.0040 $");
    }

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
