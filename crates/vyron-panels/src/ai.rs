//! The assistant, in the right sidebar: a conversation with the model the
//! person chose, free and without a key (Pollinations, by default), on
//! their machine (Ollama, LM Studio), or at a provider of the catalog. The
//! selection, or the active file, goes with each question when the chip
//! under the question is on; the answer is written as it comes, the
//! reasoning of the models that think folded above it, and each block of
//! code in it can be inserted at the caret or copied.
//!
//! The conversation is sent on a thread of its own: the window never waits.

use egui::{CollapsingHeader, Frame, Margin, RichText, Stroke, Ui};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use vyron_agent::cited::Absent;
use vyron_agent::context::Sent;
use vyron_ai::{CUSTOM, Entry, Event, Level, Message, Model, Price, Role};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_markdown::{self as markdown, Placed};
use vyron_panel::icons;
use vyron_panel::look::{Palette, icon, mix, strong};
use vyron_panel::task::Task;

/// The most text of a file sent with a question; around the caret beyond.
pub const FILE_LIMIT: usize = 48_000;

/// What goes with a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    /// What it is, for the person: a file, lines of a file.
    pub label: String,
    /// The language of the text, as code fences name it.
    pub language: String,
    /// The text.
    pub text: String,
    /// Where the caret is, said to the model: "The caret is on line 12."
    pub caret: Option<String>,
    /// The file the text is from, when it is from one.
    pub file: Option<PathBuf>,
}

impl Context {
    /// As the model reads it: what it is, the text in a block of code, where
    /// the caret is.
    pub fn block(&self) -> String {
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
pub struct Turn {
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
    /// The private files the model had read when it said this: it may say
    /// their lines again.
    pub private: Vec<std::path::PathBuf>,
    /// The text, read as Markdown, for the length it had.
    blocks: Option<(usize, Vec<Placed>)>,
    /// The task of the agent this answer is.
    pub run: Option<Box<crate::agent::Run>>,
    /// The turn of an external agent this answer is.
    pub external: Option<Box<crate::external::Run>>,
    /// What the solutions of the same mission share, once the person asked
    /// for another one: see [`crate::solutions`].
    pub solution: Option<u64>,
    /// The folder of the project open when it was said, if any: what was
    /// said in one is not told to an agent started in another.
    pub project: Option<PathBuf>,
    /// What it names, looked for in the project once it is written.
    pub cited: Checked,
    /// What went to the model with the question this answers.
    pub sent: Vec<Sent>,
    /// What more is known of a message of another launch of VYRON.
    pub past: Option<crate::talk::Past>,
}

/// What the work writing an answer tells.
#[derive(Debug)]
pub enum Step {
    /// What goes with the question, and from there the model writes.
    Sent(Vec<Sent>),
    /// What the model says.
    Said(Event),
}

/// What an answer names, looked for in the project.
#[derive(Default)]
pub enum Checked {
    /// Not looked for yet.
    #[default]
    Not,
    /// Being looked for, aside.
    Looking(Task<Vec<Absent>>),
    /// Looked for: what is not there.
    Known(Vec<Absent>),
}

impl Turn {
    /// A turn of `role` saying `text`, with what was told of the editor.
    pub fn new(role: Role, text: String, context: Option<Context>) -> Turn {
        Turn {
            role,
            text,
            thinking: String::new(),
            model: String::new(),
            usage: None,
            context,
            mentions: Vec::new(),
            private: Vec::new(),
            blocks: None,
            run: None,
            external: None,
            solution: None,
            project: None,
            cited: Checked::default(),
            sent: Vec::new(),
            past: None,
        }
    }

    /// Takes what came of the external agent of this turn: what it thought
    /// and its last words go in the turn, the rest is for the window.
    pub fn external_news(&mut self) -> Vec<crate::external::Took> {
        let Some(run) = self.external.as_deref_mut() else {
            return Vec::new();
        };
        let mut all = Vec::new();
        for news in run.news() {
            let mut took = run.take(news);
            if let Some(thought) = took.thought.take() {
                if !self.thinking.is_empty() {
                    self.thinking.push_str("\n\n");
                }
                self.thinking.push_str(&thought);
            }
            if let Some(text) = took.text.take() {
                self.text = text;
            }
            if took.mode.is_some() || took.unsaved.is_some() {
                all.push(took);
            }
        }
        all
    }

    /// The message sent to the model.
    pub fn message(&self) -> Message {
        Message::new(self.role, self.blocks_joined() + &self.text)
    }

    /// What goes with it, as the model reads it.
    pub fn blocks_joined(&self) -> String {
        let all = self.context.iter().chain(&self.mentions);
        all.map(Context::block).collect()
    }
}

/// The models of the provider.
pub enum Models {
    /// Not asked yet.
    Unknown,
    /// Asked, of this provider at this address.
    Asking(String, Task<Result<Vec<Model>, String>>),
    /// Known, for this provider at this address.
    Known(String, Result<Vec<Model>, String>),
}

/// An answer being written.
pub struct Answering {
    /// The work: what the provider sends, piece by piece. Forgetting it
    /// stops the answer.
    pub work: Task<(), Step>,
    /// What to say if the work stops before the end of the answer.
    pub lost: String,
    /// The characters sent, to estimate the tokens when the provider does
    /// not count them.
    pub sent: usize,
    /// The model that answers, when it had to be asked for first: the person
    /// chose none, and the list was not there yet.
    pub model: Arc<OnceLock<String>>,
    /// What writes the journal of this answer.
    pub scribe: vyron_journal::Scribe,
}

/// The key of a provider, in the settings: typed, saved, tested.
#[derive(Default)]
pub struct KeyEntry {
    /// The provider it is for.
    pub provider: String,
    /// The key being typed.
    pub input: String,
    /// A key is saved for the provider.
    pub saved: bool,
    /// The key saved is in the keychain of the system (else in `keys.toml`).
    pub in_keychain: bool,
    /// The key could not be kept: it serves until VYRON closes.
    pub for_now: bool,
    /// Asked: save the key typed, and test the provider.
    pub save: bool,
    /// Asked: forget the key saved.
    pub forget: bool,
    /// The test under way.
    pub test: Option<Task<Result<usize, String>>>,
    /// How the last test went: the number of models, or why it failed.
    pub result: Option<Result<usize, String>>,
}

impl KeyEntry {
    /// A test is under way.
    pub fn testing(&self) -> bool {
        self.test.is_some()
    }
}

/// The state of the assistant.
pub struct Assistant {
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
    pub rules: crate::ai_context::RulesCache,
    /// The answer being written, if any.
    pub answering: Option<Answering>,
    /// The models of the provider chosen, asked or known.
    pub models: Models,
    /// The tools of the project asked before the question goes.
    pub gathering: Option<Gathering>,
    /// The secrets of what went with the questions, to hide where a
    /// question says them again.
    pub known: vyron_security::veil::Known,
    /// The request to an external agent that has not started yet.
    pub launch: Option<crate::external::Launch>,
    /// Why the last one could not start.
    pub blocked: Option<crate::external::Blocked>,
    /// The external agent the person lets work without questions, in this
    /// conversation: the project it is for, and the mark of the agent.
    pub free: Option<(PathBuf, String)>,
    /// The external agents in the settings.
    pub agents: crate::external::Agents,
    /// The part of the settings about the servers of tools.
    pub servers: crate::external::servers::Servers,
    /// The end of the conversation is to be shown at the next drawing.
    pub to_end: bool,
    /// The next mission is another solution of the one with this number.
    pub other: Option<u64>,
    /// What the agent of the next mission is there for.
    pub specialty: vyron_agent::Specialty,
    /// Those that go on after it, in their order.
    pub then: Vec<vyron_agent::Specialty>,
    /// The two solutions on screen.
    pub comparison: Option<crate::solutions::Comparison>,
    /// The solution being written, and the one refused after it, by their
    /// turns.
    pub keeping: Option<(usize, usize)>,
    /// The number of the conversation shown.
    pub shown: u64,
    /// The other ones, whose agents go on: see [`crate::team`].
    pub beside: Vec<crate::team::Beside>,
}

/// A question that waits for what the tools of the project know (`@hotspots`,
/// `@experts`…): Git can take seconds, so they run aside.
pub struct Gathering {
    /// The question.
    pub question: String,
    /// What goes with it: the selection, or the file.
    pub context: Option<Context>,
    /// What its mentions bring, those of the tools still empty.
    pub mentions: Vec<Context>,
    /// The work: each summary of a tool when it is made, with its place in
    /// `mentions`. Forgetting it stops the tools.
    pub done: Task<(), (usize, String)>,
    /// The summaries still awaited.
    pub left: usize,
    /// The question is a task for the agent.
    pub agent: bool,
    /// The folder of the project open when it was asked, if any: the agent
    /// starts in no other.
    pub root: Option<PathBuf>,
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
            gathering: None,
            known: Default::default(),
            launch: None,
            blocked: None,
            free: None,
            agents: crate::external::Agents::default(),
            servers: Default::default(),
            to_end: false,
            other: None,
            specialty: Default::default(),
            then: Vec::new(),
            comparison: None,
            keeping: None,
            shown: 0,
            beside: Vec::new(),
        }
    }
}

impl Assistant {
    /// An answer is being written.
    pub fn is_answering(&self) -> bool {
        self.answering.is_some()
            || self.gathering.is_some()
            || self.launch.is_some()
            || self.agent_running()
    }

    /// The agent is at a task, that of VYRON or an external one.
    pub fn agent_running(&self) -> bool {
        self.turns.last().is_some_and(|t| {
            t.run.as_ref().is_some_and(|r| r.running())
                || t.external.as_ref().is_some_and(|r| r.running())
        })
    }

    /// The external agent at work, if any.
    pub fn external_running(&self) -> Option<&crate::external::Run> {
        let run = self.turns.last()?.external.as_deref()?;
        run.running().then_some(run)
    }

    /// How many turns come before the mission another solution is asked of:
    /// it is told neither the first one nor what was said since. All of them
    /// for any other mission.
    pub fn before_other(&self) -> usize {
        let first = self.other.and_then(|id| {
            let mut turns = self.turns.iter();
            turns.position(|turn| turn.solution == Some(id))
        });
        // The request of the first one goes with it.
        first.map_or(self.turns.len(), |first| first.saturating_sub(1))
    }

    /// Puts a question that was not sent back in the field, before what was
    /// typed there since.
    pub fn give_back(&mut self, question: String) {
        // Sent again, it is a mission like any other.
        self.other = None;
        if self.input.trim().is_empty() {
            self.input = question;
        } else {
            self.input = format!("{question}\n\n{}", self.input);
        }
    }

    /// Stops the answer being written; what came stays.
    pub fn stop(&mut self) {
        // The question waited for the tools: it is given back, unsent.
        // Forgotten, the tools are told to stop.
        if let Some(g) = self.gathering.take() {
            self.give_back(g.question);
            return;
        }
        if let Some(launch) = self.launch.take() {
            self.give_back(launch.request.question);
            return;
        }
        // Forgotten, the answer is told to stop.
        self.answering = None;
        // The task ends at the next moment it can, its changes kept to
        // review.
        if let Some(run) = self.turns.last().and_then(|t| t.run.as_ref()) {
            run.stop();
            return;
        }
        if let Some(run) = self.turns.last_mut().and_then(|t| t.external.as_mut()) {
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
    pub fn clear(&mut self) {
        self.stop();
        self.turns.clear();
        self.known = Default::default();
        self.error = None;
        self.missing_key = None;
        self.blocked = None;
        self.free = None;
        self.other = None;
        self.comparison = None;
        self.keeping = None;
        self.focus = true;
    }
}

pub use vyron_agent::door::fit;

/// The part of a text of `limit` characters at most around a character,
/// cut at lines: (the first line, the text).
pub fn around(text: &str, at: usize, limit: usize) -> (usize, String) {
    let (first, piece) = around_range(text, at, limit);
    (first, text[piece].to_owned())
}

/// The place of [`around`] in the text, in bytes.
pub fn around_range(text: &str, at: usize, limit: usize) -> (usize, Range<usize>) {
    // Asked at each frame: nothing is copied.
    let len = if text.len() <= limit {
        text.len()
    } else {
        text.chars().count()
    };
    if len <= limit {
        return (0, 0..text.len());
    }
    let start = at.min(len).saturating_sub(limit / 2);
    let end = (start + limit).min(len);
    let Range {
        mut start,
        end: mut stop,
    } = bytes_of(text, end.saturating_sub(limit)..end);
    // Whole lines only.
    if start > 0 && !text[..start].ends_with('\n') {
        start = text[start..]
            .find('\n')
            .map_or(text.len(), |n| start + n + 1);
    }
    stop = stop.max(start);
    if stop < text.len() && !text[..stop].ends_with('\n') {
        stop = text[start..stop]
            .rfind('\n')
            .map_or(start, |n| start + n + 1);
    }
    (text[..start].matches('\n').count(), start..stop)
}

/// A place given in characters, in bytes.
pub fn bytes_of(text: &str, place: Range<usize>) -> Range<usize> {
    let byte = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(at, _)| at);
    byte(place.start)..byte(place.end)
}

/// What a click in the panel asks for.
pub enum Action {
    /// Insert this code at the caret.
    Insert(String),
    /// Open this link of the answer.
    Link(String),
    /// Something the agent asks of the person.
    Agent(crate::agent::Asked),
    /// Something of the turn of an external agent.
    External(crate::external::Asked),
    /// Something of two solutions of the same mission.
    Solutions(crate::solutions::Asked),
}

/// The name of a provider, for a person.
pub fn provider_name(entry: &Entry, t: &Strings) -> String {
    if entry.id == CUSTOM {
        t.ai_custom.to_owned()
    } else {
        entry.name.to_owned()
    }
}

/// A small badge after a name.
pub fn badge(ui: &mut Ui, text: &str, color: egui::Color32, colors: &Palette) {
    Frame::new()
        .fill(mix(colors.surface_alt, color, 0.18))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(5, 0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color));
        });
}

/// A provider, a model, in a menu: its name and its badges.
pub fn menu_row(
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

/// The chip of what goes with a question.
pub fn chip(ui: &mut Ui, label: &str, on: bool, colors: &Palette) -> egui::Response {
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

/// A question of the person, in its bubble.
pub fn user_turn(ui: &mut Ui, turn: &Turn, t: &Strings, colors: &Palette) {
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

/// An answer of the model: its thinking, its text and code, its cost.
pub fn assistant_turn(
    ui: &mut Ui,
    turn: &mut Turn,
    writing: bool,
    index: usize,
    price: Option<Price>,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Action> {
    let past = turn.past.as_ref();
    let mission = past.is_some_and(|p| p.mission.is_some());
    let agent = turn.run.is_some()
        || turn.external.is_some()
        || mission
        || past.is_some_and(|p| p.withheld || !p.agent.is_empty());
    if turn.text.is_empty() && turn.thinking.is_empty() && !agent {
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
            RichText::new(match (&turn.external, past) {
                (Some(run), _) => run.name.as_str(),
                (None, Some(past)) if !past.agent.is_empty() => past.agent.as_str(),
                _ if turn.run.is_some() || mission => t.agent,
                _ => t.ai_assistant,
            })
            .font(strong(12.0))
            .color(colors.text_muted),
        );
    });
    if let Some(run) = turn.run.as_deref_mut() {
        crate::agent::steps(ui, run, index, t, colors);
    }
    let resumed = (turn.past.as_mut())
        .and_then(|past| crate::talk::past(ui, past, t, colors))
        .map(Action::Agent);
    let mut asked = (turn.external.as_deref_mut())
        .and_then(|run| crate::external::steps(ui, run, index, t, colors));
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
        if let Some(run) = turn.external.as_deref_mut() {
            asked = crate::external::view(ui, run, index, t, colors).or(asked);
            return asked.map(Action::External);
        }
        let asked = turn
            .run
            .as_deref_mut()
            .and_then(|run| crate::agent::review(ui, run, index, t, colors))
            .map(Action::Agent)
            .or(resumed);
        // A run stopped or failed has no summary; it has a cost.
        if !writing {
            usage(ui, turn, price, t, colors);
        }
        return asked;
    }
    let len = turn.text.len();
    if turn.blocks.as_ref().is_none_or(|(l, _)| *l != len) {
        turn.blocks = Some((len, markdown::parse(&turn.text)));
    }
    let blocks = turn.blocks.as_ref().map_or(&[][..], |(_, b)| b.as_slice());
    let mut action = resumed;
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
    if let Some(run) = turn.external.as_deref_mut() {
        asked = crate::external::view(ui, run, index, t, colors).or(asked);
    }
    if let Some(asked) = asked {
        action = Some(Action::External(asked));
    }
    if !writing {
        if let Checked::Known(absent) = &turn.cited {
            not_there(ui, absent, t, colors);
        }
        let title = fill(t.sent_asked, &[&turn.sent.len()]);
        let id = format!("vyron-ai-sent-{index}");
        crate::sent::sent_under(ui, &id, title, &turn.sent, t, colors);
        usage(ui, turn, price, t, colors);
    }
    action
}

/// What an answer names and the project has not: a model says it as surely as
/// the rest.
fn not_there(ui: &mut Ui, absent: &[Absent], t: &Strings, colors: &Palette) {
    let files: Vec<&str> = absent
        .iter()
        .filter_map(|a| match a {
            Absent::File(path) => Some(path.as_str()),
            Absent::Line { .. } => None,
        })
        .collect();
    let lines = absent.iter().filter_map(|a| match a {
        Absent::File(_) => None,
        Absent::Line { path, line, of } => Some(fill(t.cited_past, &[path, line, of])),
    });
    let none = (!files.is_empty()).then(|| fill(t.cited_none, &[&files.join(", ")]));
    for told in none.into_iter().chain(lines) {
        ui.add(egui::Label::new(RichText::new(told).size(12.0).color(colors.warning)).wrap());
    }
}

/// What an answer used, and what it cost when the price is known.
fn usage(ui: &mut Ui, turn: &Turn, price: Option<Price>, t: &'static Strings, colors: &Palette) {
    if let Some((input, output, estimated)) = turn.usage {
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
}

/// The price of a model: as the provider gave it with its list, or as it
/// is known.
pub fn price_of(provider: &str, models: &Models, model: &str) -> Option<Price> {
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
pub fn decimal(value: f64, places: usize, t: &Strings) -> String {
    format!("{value:.places$}").replace('.', t.ai_decimal)
}

/// An amount of dollars, as precise as it needs to be.
pub fn money(value: f64, t: &Strings) -> String {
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
pub fn price_label(p: Price, t: &Strings) -> String {
    format!(
        "{} → {} $",
        per_million(p.input, t),
        per_million(p.output, t)
    )
}

/// A price per million tokens: two decimals, a third when it counts.
pub fn per_million(value: f64, t: &Strings) -> String {
    let mut text = format!("{value:.3}");
    if text.ends_with('0') {
        text.pop();
    }
    text.replace('.', t.ai_decimal)
}

/// How much the model thinks: the level, and the menu to change it.
pub fn level_menu(
    ui: &mut Ui,
    current: Level,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Level> {
    let mut chosen = None;
    // In a narrow panel, its name would push the switch of the agent under the
    // button that sends: the hover text says it.
    let name = if ui.available_width() < 180.0 {
        ""
    } else {
        t.ai_levels[current.index()]
    };
    let text = RichText::new(format!(
        "{}  {name}  {}",
        icons::LIGHTBULB,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_around_a_place_at_lines() {
        let text = "un\ndeux\ntrois\nété\ncinq\n";
        assert_eq!(around(text, 0, 100), (0, text.to_owned()));
        assert_eq!(around(text, 0, 9), (0, "un\ndeux\n".to_owned()));
        assert_eq!(around(text, 16, 14), (3, "été\ncinq\n".to_owned()));
        // The last line would be cut: left out.
        assert_eq!(around(text, 16, 12), (3, "été\n".to_owned()));
        assert_eq!(around(text, 99, 7), (4, "cinq\n".to_owned()));
        // One line longer than that: none of it is whole.
        let line = "é".repeat(50);
        assert_eq!(around(&line, 50, 10), (0, String::new()));
        assert_eq!(bytes_of("été", 1..3), 2..5);
        assert_eq!(bytes_of("été", 3..9), 5..5);
    }
    use crate::stage::Stage;
    use vyron_panel::fake::Fake;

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

    #[test]
    fn an_answer_shows_its_reasoning_its_code_and_its_cost() {
        let context = Context {
            label: "src/price.rs (lines 3-5)".into(),
            language: "rust".into(),
            text: "let tax = 5;".into(),
            caret: None,
            file: None,
        };
        let question = Turn::new(Role::User, "Why is the tax wrong?".into(), Some(context));
        let text = "The rate is **20 %**:\n\n```rust\nlet tax = 20;\n```\n\n\
                    [The rates](https://example.com/rates)\n";
        let mut answer = Turn::new(Role::Assistant, text.into(), None);
        answer.thinking = "The rate changed in January.".into();
        answer.model = "gpt-test".into();
        answer.usage = Some((1000, 500, true));
        struct Talk {
            turns: [Turn; 2],
            writing: bool,
        }
        let view = Talk {
            turns: [question, answer],
            writing: true,
        };
        let mut stage = Stage::with(Fake::default(), view, |ui, v, host, t, colors| {
            let price = Price {
                input: 1.0,
                output: 4.0,
            };
            user_turn(ui, &v.turns[0], t, colors);
            let turn = &mut v.turns[1];
            match assistant_turn(ui, turn, v.writing, 1, Some(price), t, colors) {
                Some(Action::Insert(code)) => host.scratch.push(code),
                Some(Action::Link(link)) => host.asked.push(link),
                _ => {}
            }
            false
        });
        stage.assert_shows(&[
            "Why is the tax wrong?",
            "src/price.rs (lines 3-5)",
            "The rate is",
            "let tax = 20;",
        ]);
        // Until it is whole, its cost is not said and its code not inserted.
        stage.assert_hides(&["tokens", "The rate changed in January.", "```"]);
        stage.click("Insert at the caret");
        assert!(stage.host().scratch.is_empty());

        stage.view().writing = false;
        stage.draw();
        stage.assert_shows(&["gpt-test · ≈ 1000 → 500 tokens · 0.0030 $"]);
        stage.click("Insert at the caret");
        assert_eq!(stage.host().scratch, ["let tax = 20;"]);
        stage.click("The rates");
        assert_eq!(stage.host().asked, ["https://example.com/rates"]);
        stage.click("Reasoning");
        stage.assert_shows(&["The rate changed in January."]);
    }

    #[test]
    fn the_level_is_chosen_in_a_menu_that_explains_each() {
        let mut stage = Stage::with(Fake::default(), Level::Medium, |ui, level, _, t, colors| {
            if let Some(l) = level_menu(ui, *level, t, colors) {
                *level = l;
            }
            false
        });
        stage.assert_shows(&["Medium"]);
        stage.assert_hides(&["High"]);
        stage.click("Medium");
        stage.assert_shows(&[
            "Quick, direct answers, for simple questions.",
            "The model thinks more: code, analysis, hard problems.",
        ]);
        stage.click("High");
        assert_eq!(*stage.view(), Level::High);
        stage.assert_shows(&["High"]);
        stage.assert_hides(&["Medium", "Quick, direct answers"]);
    }
}
