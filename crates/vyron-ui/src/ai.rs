//! The assistant, in the right sidebar: a conversation with the model the
//! person chose, free and without a key (Pollinations, by default), on
//! their machine (Ollama, LM Studio), or at a provider of the catalog. The
//! selection, or the active file, goes with each question when the chip
//! under the question is on; the answer is written as it comes, the
//! reasoning of the models that think folded above it, and each block of
//! code in it can be inserted at the caret or copied.
//!
//! The conversation is sent on a thread of its own: the window never waits.

use crate::ai_journal;
use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{RightView, Workbench};
use egui::{
    Align, Frame, Id, Key, Layout, Margin, Modifiers, RichText, ScrollArea, Stroke, TextEdit, Ui,
};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use vyron_agent::cited;
use vyron_agent::context::{self, Piece, Sent, Why};
use vyron_agent::door::{self, Back, Part, Question};
use vyron_agent::index::Index;
use vyron_agent::verdict::Given;
use vyron_agent::{Autonomy, Specialty};
use vyron_ai::{CATALOG, Event, Level, Message, Price, Provider, Role};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_journal::{What, Who};
use vyron_panel::task::{self, Ended, Task};
pub use vyron_panels::ai::*;
use vyron_panels::mission::{self, Mission};
use vyron_panels::noted;
use vyron_panels::solutions;
use vyron_security::secrets::DOTS;
use vyron_security::veil::{Hidden, Known};

impl Workbench {
    /// Opens the assistant, the keyboard in its question.
    pub(crate) fn ask_assistant(&mut self) {
        self.layout.right = RightView::Ai;
        if !self.config.settings.layout.right_sidebar {
            self.change_settings(|s| s.layout.right_sidebar = true);
        }
        self.ai.assistant.focus = true;
        self.focus_editor = false;
    }

    /// What would go with a question now: the selection, or the file. To
    /// be sent, `known` is given: its secrets are hidden, and known from
    /// then on. Only to be shown (at each frame), it is not.
    pub(crate) fn assistant_context(&self, known: Option<&mut Known>) -> Option<Context> {
        let t = self.strings();
        let doc = &self.docs[self.active?];
        let name = doc.title();
        let language = doc.language.name().to_lowercase();
        let selected = doc.buffer.selected_text();
        if !selected.trim().is_empty() {
            let range = doc.buffer.selection().range();
            let (first, _) = doc.buffer.position_of(range.start);
            let (last, _) = doc.buffer.position_of(range.end);
            let limit = self.context_limit();
            let text = match known {
                Some(known) => crate::ai_context::doc_piece(doc, &selected, limit, known),
                None => around(&selected, 0, limit).1,
            };
            return Some(Context {
                label: fill(t.ai_lines, &[&name, &(first + 1), &(last + 1)]),
                language,
                text,
                caret: None,
                file: doc.path.clone(),
            });
        }
        let rope = doc.buffer.rope();
        if rope.len_chars() == 0 {
            return None;
        }
        let caret = doc.buffer.selection().head;
        let whole = rope.text();
        let (first, piece) = around_range(&whole, caret, self.context_limit());
        let label = if piece.len() == whole.len() {
            name
        } else {
            let lines = whole[piece.clone()].lines().count();
            fill(t.ai_lines, &[&name, &(first + 1), &(first + lines)])
        };
        let text = match known {
            Some(known) => known.hide(&whole, piece),
            None => whole[piece].to_owned(),
        };
        let (line, _) = doc.buffer.position_of(caret);
        Some(Context {
            label,
            language,
            text,
            caret: Some(fill(t.ai_caret, &[&(line + 1)])),
            file: doc.path.clone(),
        })
    }

    /// The most text of a file that goes with a question, for the
    /// provider: some take only short conversations.
    pub(crate) fn context_limit(&self) -> usize {
        match vyron_ai::find(&self.config.settings.ai.provider).prompt_limit {
            0 => FILE_LIMIT,
            limit => FILE_LIMIT.min(limit * 6 / 10),
        }
    }

    /// Where the model is, as the settings say.
    pub(crate) fn provider(&self) -> Provider {
        self.provider_of(&self.config.settings.ai)
    }

    /// Where the model is, as these settings say: the key saved in VYRON,
    /// else that of the environment variable of the provider.
    pub(crate) fn provider_of(&self, ai: &vyron_settings::AiSettings) -> Provider {
        let entry = vyron_ai::find(&ai.provider);
        let address = ai.address();
        let key = self.config.keys.get(entry.id).or_else(|| {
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

    /// Where the model of embeddings of the settings is; none when none is
    /// chosen, or its provider has none.
    pub(crate) fn embeddings_provider(&self) -> Option<Provider> {
        let mut ai = self.config.settings.ai.clone();
        let model = ai.embeddings.trim().to_owned();
        if !ai.embeddings_provider.trim().is_empty() {
            ai.provider = ai.embeddings_provider.trim().to_owned();
        }
        let mut provider = self.provider_of(&ai);
        provider.model = model;
        (!provider.model.is_empty() && vyron_ai::embeds(provider.entry)).then_some(provider)
    }

    /// Where the vectors that `provider` makes of the project at `root` are
    /// kept: called on a thread, it waits for the project to be known.
    pub(crate) fn embeddings_file(
        &mut self,
        root: &std::path::Path,
        provider: &Provider,
    ) -> impl FnOnce() -> Option<std::path::PathBuf> + Send + 'static + use<> {
        let project = self.identity_now(root);
        let data = self.paths.as_ref().and_then(|p| p.history.parent());
        let folder = data.map(|data| data.join("embeddings"));
        let provider = provider.clone();
        move || {
            let project = project.wait()?;
            Some(vyron_agent::semantic::file_for(
                &folder?, &project, &provider,
            ))
        }
    }

    /// Before the key row of the settings is drawn: for the provider of
    /// `ai`, what is saved, and how the test went.
    pub(crate) fn key_entry_before(&mut self, ai: &vyron_settings::AiSettings) {
        let t = self.strings();
        let k = &mut self.ai.assistant.key;
        if k.provider != ai.provider {
            *k = KeyEntry {
                provider: ai.provider.clone(),
                ..KeyEntry::default()
            };
        }
        self.key_entry_place(&ai.provider);
        let k = &mut self.ai.assistant.key;
        if let Some(test) = &mut k.test
            && let Some(ended) = test.poll()
        {
            k.test = None;
            k.result = Some(task::done_or(
                ended,
                &fill(t.task_lost, &[&t.ai_key_save_test]),
            ));
        }
    }

    /// Where the key of the provider shown in the settings is, if it has one.
    fn key_entry_place(&mut self, provider: &str) {
        let keys = &self.config.keys;
        let place = keys.place(provider);
        let k = &mut self.ai.assistant.key;
        k.saved = place.is_some();
        k.in_keychain = place == Some(vyron_settings::Place::Keychain);
        k.for_now = keys.is_for_now(provider);
    }

    /// Why a key could not be written in its file, for the person.
    pub(crate) fn key_not_kept(&mut self, e: &std::io::Error) -> String {
        match self.config.keys.newer().map(std::path::Path::to_path_buf) {
            Some(file) => {
                self.tell_newer(&file);
                fill(
                    self.strings().sf_kept_newer,
                    &[&crate::trust::readable(&file)],
                )
            }
            None => e.to_string(),
        }
    }

    /// After the key row is drawn: saves, forgets, tests, as asked.
    pub(crate) fn key_entry_after(&mut self, ai: &vyron_settings::AiSettings) {
        let k = &mut self.ai.assistant.key;
        let (save, forget) = (std::mem::take(&mut k.save), std::mem::take(&mut k.forget));
        if !save && !forget {
            return;
        }
        let input = std::mem::take(&mut k.input);
        let provider_id = ai.provider.clone();
        let written = if forget {
            self.config.keys.set(&provider_id, None).map(|_| ())
        } else if !input.trim().is_empty() {
            self.config.keys.set(&provider_id, Some(&input)).map(|_| ())
        } else {
            Ok(())
        };
        let why = written.err().map(|e| self.key_not_kept(&e));
        let failed = why.is_some();
        self.ai.assistant.key.result = why.map(Err);
        // Even one that could not be kept serves from now on.
        self.key_entry_place(&provider_id);
        // The models are asked again, with the key.
        self.ai.assistant.models = Models::Unknown;
        self.ai.assistant.missing_key = None;
        self.ai.assistant.error = None;
        // The test would take the place of the reason; asked for again, it is
        // made.
        if forget || failed {
            return;
        }
        let provider = Provider {
            model: String::new(),
            ..self.provider_of(ai)
        };
        self.ai.assistant.key.test = Some(Task::spawn(
            "vyron-assistant-test",
            &self.repaint,
            move |_| vyron_ai::models(&provider).map(|m| m.len()),
        ));
    }

    /// Sends the question being written.
    pub(crate) fn send_question(&mut self) {
        let question = self.ai.assistant.input.trim().to_owned();
        if question.is_empty() || self.ai.assistant.is_answering() {
            return;
        }
        // Folded from here: the work may be over before the next frame, that
        // would leave it unfolded.
        self.ai.mission_open = false;
        let mut known = std::mem::take(&mut self.ai.assistant.known);
        let mut context = if self.ai.assistant.attach {
            self.assistant_context(Some(&mut known))
        } else {
            None
        };
        // It goes by itself with each question: a private file the person
        // kept is not asked about again.
        let provider = self.provider();
        if let Some(c) = context.as_mut()
            && let Some(file) = &c.file
            && self.ai.private.kept(file, &provider)
        {
            c.text = crate::ai_private::WITHHELD.to_owned();
        }
        self.ai.assistant.input.clear();
        self.ai.assistant.other = None;
        // The project it is asked for: an agent starts in no other.
        let root = self.open_root();
        let files = self.mention_files();
        let named = crate::ai_context::mentions(&question, &files);
        let mut mentions = self.mention_contexts(&named, &mut known);
        self.ai.assistant.known = known;
        // The tools of the project run aside; the question waits for them.
        if let Some(crate::ai_context::Asked { done, left }) =
            self.gather_facts(&named, &mut mentions)
        {
            self.ai.assistant.gathering = Some(Gathering {
                question,
                context,
                mentions,
                done,
                left,
                agent: self.ai.assistant.agent,
                root,
            });
            return;
        }
        self.ask_with(root, question, context, mentions, self.ai.assistant.agent);
    }

    /// Asks the model, or gives the agent its task, with what goes with
    /// the question. `root` is the project it was asked for.
    pub(crate) fn ask_with(
        &mut self,
        root: Option<std::path::PathBuf>,
        question: String,
        context: Option<Context>,
        mentions: Vec<Context>,
        agent: bool,
    ) {
        let external = self.external_chosen().filter(|_| agent);
        if let Some(name) = external.map(|agent| agent.name.clone()) {
            self.external_ask(&name, root, question, context, mentions);
            return;
        }
        self.ai.assistant.blocked = None;
        if agent {
            // Another agent: the external one asks its questions again.
            self.ai.assistant.free = None;
            self.start_agent(question, context, mentions);
            return;
        }
        let mut turn = Turn::new(Role::User, question, context);
        turn.mentions = mentions;
        self.add_turn(turn);
        self.ask_model();
    }

    /// The project is left: a question that waits for its tools would go
    /// with what they say of it, into another one. It is given back.
    pub(crate) fn gathering_leave(&mut self) {
        if let Some(g) = self.ai.assistant.gathering.take() {
            self.ai.assistant.give_back(g.question);
            let text = self.strings().xa_left_before.to_owned();
            self.say(vyron_core::log::Level::Warn, text);
        }
    }

    /// Takes the summaries of the tools of the project as they come; the
    /// question goes when they are all there.
    fn gathering_poll(&mut self) {
        // For an agent, not in another project than the one it was for.
        self.external_elsewhere();
        let Some(g) = self.ai.assistant.gathering.as_mut() else {
            return;
        };
        for (i, text) in g.done.items() {
            if let Some(m) = g.mentions.get_mut(i) {
                m.text = text;
            }
            g.left = g.left.saturating_sub(1);
        }
        // The tools are gone: what came goes.
        if g.done.poll().is_some() {
            for (i, text) in g.done.items() {
                if let Some(m) = g.mentions.get_mut(i) {
                    m.text = text;
                }
            }
            g.left = 0;
        }
        if g.left > 0 {
            return;
        }
        if let Some(g) = self.ai.assistant.gathering.take() {
            self.ask_with(g.root, g.question, g.context, g.mentions, g.agent);
        }
    }

    /// The provider, ready to be asked: its key there, its model known if
    /// it can be. None, the error said, if its key is missing.
    pub(crate) fn ready_provider(&mut self) -> Option<Provider> {
        let t = self.strings();
        let mut provider = self.provider();
        self.ai.assistant.error = None;
        self.ai.assistant.missing_key = None;
        if provider.entry.needs_key && provider.key.is_none() {
            let entry = provider.entry;
            self.ai.assistant.error =
                Some(fill(t.ai_key_missing, &[&entry.name, &entry.key_variable]));
            self.ai.assistant.missing_key = Some(entry);
            return None;
        }
        if provider.model.is_empty()
            && let Models::Known(_, Ok(list)) = &self.ai.assistant.models
            && let Some(first) = vyron_ai::first_model(provider.entry, list)
        {
            provider.model = first;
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
        // What the team wrote down to keep in mind (Project Memory): about
        // the files worked on and the last question first.
        let focus = match self
            .ai
            .assistant
            .turns
            .iter()
            .rev()
            .find(|t| t.role == Role::User)
        {
            Some(t) => self.memory_focus(&t.text, t.context.as_ref(), &t.mentions),
            None => self.memory_focus("", None, &[]),
        };
        let memory = self
            .understand
            .memory
            .memory
            .brief_for(crate::agent::MEMORY_BUDGET, &focus);
        let mut sent = memory_row(&memory);
        if !memory.is_empty() {
            system.push_str("\n\n");
            system.push_str(&memory);
        }
        // What the team asks of AI tools in this project.
        let mut known = self.ai.assistant.known.clone();
        if let Some(rules) = self.project_rules() {
            known.merge(&rules.known);
            sent.extend(rules_rows(rules.files));
            system.push_str("\n\n");
            system.push_str(&rules.text);
        }
        let hint = t.ai_level_hints[provider.level.index()];
        // The private files of the conversation ask the person first.
        let files: Vec<std::path::PathBuf> = self
            .ai
            .assistant
            .turns
            .iter()
            .flat_map(|t| t.context.iter().chain(&t.mentions))
            // Not those whose text was already left out.
            .filter(|c| !crate::ai_private::left_out(c))
            .filter_map(|c| c.file.clone())
            // Those an answer was given with: it may say their lines again.
            .chain(self.ai.assistant.turns.iter().flat_map(|t| {
                let kept = t.private.iter().any(|f| self.ai.private.kept(f, &provider));
                t.private.iter().filter(move |_| !kept).cloned()
            }))
            .collect();
        let leave = self.leave(files.iter().map(|f| f.as_path()), &provider);
        let mut messages = vec![];
        messages.extend(
            self.ai
                .assistant
                .turns
                .iter()
                .filter(|t| !t.text.trim().is_empty())
                .map(|t| {
                    let private = &self.ai.private;
                    if t.private.iter().any(|f| private.kept(f, &provider)) {
                        return Message::new(t.role, crate::ai_private::WITHHELD);
                    }
                    t.message()
                }),
        );
        // The last question goes in parts: what its lines use is beside them.
        let asked = self.ai.assistant.turns.iter().rev();
        let asked = asked.take(1).find(|t| t.role == Role::User);
        let joined = asked.map(|t| (t.blocks_joined(), t.text.clone()));
        let asked_words = asked.map(|t| t.text.clone());
        if let Some(turn) = asked {
            sent.extend(turn.context.iter().chain(&turn.mentions).map(|c| {
                let kept = crate::ai_private::left_out(c);
                joined_row(c, kept)
            }));
        }
        // Another project may be open since it was asked.
        let here = self.open_root();
        let beside = asked
            .filter(|turn| turn.project == here)
            .and_then(|turn| turn.context.clone());
        let beside = beside.and_then(|context| self.joined_from(&context));
        let count = system.chars().count()
            + messages
                .iter()
                .map(|m| m.content.chars().count())
                .sum::<usize>();
        let mut answer = Turn::new(Role::Assistant, String::new(), None);
        answer.model = provider.model.clone();
        for file in files {
            if !answer.private.contains(&file) && crate::ai_private::is_private(&file) {
                answer.private.push(file);
            }
        }
        self.add_turn(answer);
        let name = provider_name(provider.entry, t);
        let lost = fill(t.task_lost, &[&name]);
        let model = Arc::new(OnceLock::new());
        let chosen = model.clone();
        let words = asked_words.unwrap_or_default();
        let scribe = self.ai_scribe(here.as_deref(), Who::Agent);
        ai_journal::given(&scribe, &words, &self.ai_journal_model(&provider));
        let work = Task::spawn("vyron-assistant", &self.repaint, move |w| {
            let send = |event: Event| w.send(Step::Said(event));
            if let Err(why) = leave.ready(&mut provider, w.stop_flag(), t) {
                send(Event::Error(why));
                return;
            }
            let _ = chosen.set(provider.model.clone());
            // A model with no setting of its own is told in words.
            if !hint.is_empty() && !provider.thinks_natively() {
                system.push_str("\n\n");
                system.push_str(hint);
            }
            let most = provider.entry.prompt_limit;
            let mut turns: Vec<(Role, Vec<Part>)> = vec![(Role::System, vec![system.into()])];
            let last = messages.pop();
            turns.extend(
                messages
                    .into_iter()
                    .map(|m| (m.role, vec![m.content.into()])),
            );
            match (last, joined) {
                (Some(last), Some((blocks, text))) => {
                    let mut parts = vec![blocks.into()];
                    if let Some(beside) = beside {
                        let pieces = beside.pieces(w.stop_flag());
                        let room = context::room(most, count, context::BESIDE);
                        let chosen = context::beside(pieces, room);
                        sent.extend(chosen.sent);
                        parts.extend(chosen.parts);
                    }
                    parts.push(text.into());
                    turns.push((last.role, parts));
                }
                (Some(last), None) => turns.push((last.role, vec![last.content.into()])),
                (None, _) => {}
            }
            w.send(Step::Sent(sent));
            let question = Question::turns(turns).limit(most).knowing(known);
            door::ask(&provider, &question, &Back::Text, w.stop_flag(), send);
        });
        self.ai.assistant.answering = Some(Answering {
            work,
            lost,
            sent: count,
            model,
            scribe,
        });
    }

    /// Where to look for what the lines joined to this question use: none
    /// when nothing of a file of the project was, or its text stays here.
    pub(crate) fn joined_from(&mut self, joined: &Context) -> Option<Beside> {
        let path = joined.file.as_ref()?;
        let root = self.open_root()?;
        let index = self.names_index(&root);
        if crate::ai_private::left_out(joined) {
            return None;
        }
        let file = vyron_understand::memory::key(&root, path)?;
        let doc = self.docs.iter().find(|d| d.is_file(path))?;
        let text: Arc<str> = doc.buffer.rope().text().into();
        // Not found with its secrets hidden: the model has all of the file.
        let around = match text.find(&joined.text) {
            Some(start) => start..start + joined.text.len(),
            None => 0..text.len(),
        };
        Some(Beside {
            open: self.unsaved_in(&root),
            exclude: self.explorer.exclude.clone(),
            code: joined.text.clone(),
            index,
            file,
            text,
            around,
        })
    }

    /// Asks again the last question.
    fn retry(&mut self) {
        self.ai.assistant.stop();
        if self
            .ai
            .assistant
            .turns
            .last()
            // The turn of an external agent stays, with its changes.
            .is_some_and(|t| t.role == Role::Assistant && t.external.is_none())
        {
            self.ai.assistant.turns.pop();
        }
        if self
            .ai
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
        self.gathering_poll();
        self.agent_poll();
        self.external_poll();
        self.solutions_poll();
        self.inline_poll();
        let t = self.strings();
        let a = &mut self.ai.assistant;
        if let Models::Asking(endpoint, asking) = &mut a.models
            && let Some(ended) = asking.poll()
        {
            let list = task::done_or(ended, &fill(t.task_lost, &[&t.ai_model]));
            a.models = Models::Known(endpoint.clone(), list);
        }
        self.cited_poll();
        let a = &mut self.ai.assistant;
        let Some(answering) = &mut a.answering else {
            return;
        };
        let mut events = answering.work.items();
        let ended = answering.work.poll();
        if ended.is_some() {
            // What it sent just before it ended.
            events.extend(answering.work.items());
        }
        if let Some(model) = answering.model.get()
            && let Some(turn) = a.turns.last_mut()
            && turn.model.is_empty()
        {
            turn.model.clone_from(model);
        }
        let mut end = None;
        for event in events {
            if end.is_some() {
                break;
            }
            let event = match event {
                Step::Said(event) => event,
                Step::Sent(sent) => {
                    noted::sent_to(&answering.scribe, &sent, "");
                    if let Some(turn) = a.turns.last_mut() {
                        turn.sent = sent;
                    }
                    continue;
                }
            };
            match event {
                Event::Text(piece) => {
                    if let Some(turn) = a.turns.last_mut() {
                        turn.text.push_str(&piece);
                    }
                }
                Event::Thinking(piece) => {
                    if let Some(turn) = a.turns.last_mut() {
                        turn.thinking.push_str(&piece);
                    }
                }
                Event::Usage(input, output) => {
                    if let Some(turn) = a.turns.last_mut() {
                        turn.usage = Some((input, output, false));
                    }
                }
                Event::Done => end = Some(None),
                Event::Error(e) => end = Some(Some(e)),
            }
        }
        // An answer whose work stopped before its end says so, rather than
        // pass a part of it for the whole.
        match ended {
            Some(Ended::Lost) if end.is_none() => end = Some(Some(answering.lost.clone())),
            Some(_) if end.is_none() => end = Some(None),
            _ => {}
        }
        if let Some(error) = end {
            let how = if error.is_some() {
                "failed"
            } else {
                "answered"
            };
            answering
                .scribe
                .agent(What::Ended, error.clone().unwrap_or_default(), how);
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
            self.cited_poll();
        }
    }

    /// Looks in the project for the files the last answer names, once it is
    /// written. Those of an external agent are in its own copy.
    fn cited_poll(&mut self) {
        let a = &mut self.ai.assistant;
        let busy = a.is_answering();
        let Some(turn) = a.turns.last_mut() else {
            return;
        };
        if let Checked::Looking(work) = &mut turn.cited {
            if let Some(ended) = work.poll() {
                turn.cited = Checked::Known(match ended {
                    Ended::Done(absent) => absent,
                    Ended::Lost => Vec::new(),
                });
            }
            return;
        }
        let answer = turn.role == Role::Assistant && turn.external.is_none();
        if busy || !answer || turn.text.is_empty() || !matches!(turn.cited, Checked::Not) {
            return;
        }
        turn.cited = Checked::Known(Vec::new());
        let text = turn.text.clone();
        // What the agent changed is named with reason: made, or deleted.
        let files = (turn.run.as_deref()).map_or(&[][..], |r| r.files.as_slice());
        let mut besides: Vec<_> = files.iter().map(|f| (f.path().to_owned(), None)).collect();
        // The files a plan would make are named as such.
        if let Some(Given::Plan(plan)) = (turn.run.as_deref())
            .and_then(|r| r.verdict.as_ref())
            .and_then(|v| v.given.as_ref())
        {
            besides.extend(plan.new.iter().map(|path| (path.clone(), None)));
        }
        // Another project may be open since it was asked.
        let of = turn.project.clone();
        let Some(root) = self.open_root().filter(|r| of.as_ref() == Some(r)) else {
            return;
        };
        let open = self.unsaved_in(&root);
        besides.extend(open.into_iter().map(|(path, text)| (path, Some(text))));
        let exclude = self.explorer.exclude.clone();
        let away = self.away().cloned();
        let work = Task::spawn("vyron-assistant-cited", &self.repaint, move |w| {
            let place = cited::Place {
                root: &root,
                exclude: &exclude,
                away: away.as_deref(),
                besides: &besides,
            };
            cited::absent(&text, &place, w.stop_flag())
        });
        if let Some(turn) = self.ai.assistant.turns.last_mut() {
            turn.cited = Checked::Looking(work);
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
        let known = match &self.ai.assistant.models {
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
        let asking = Task::spawn("vyron-assistant-models", &self.repaint, move |_| {
            vyron_ai::models(&provider)
        });
        self.ai.assistant.models = Models::Asking(key, asking);
    }

    /// Puts code at the caret of the active document. Not with more dots
    /// than the text it replaces, where there are secrets: they would take
    /// the place of a real one.
    pub(crate) fn insert_code(&mut self, code: &str) {
        let Some(index) = self.active else {
            return;
        };
        let buffer = &self.docs[index].buffer;
        let dots = |text: &str| text.matches(DOTS).count();
        if dots(code) > dots(&buffer.selected_text()) && {
            let text = buffer.rope().text();
            !text.contains(DOTS) || !Hidden::of(&text).is_empty()
        } {
            let t = self.strings();
            self.say(vyron_core::log::Level::Warn, t.ai_insert_hidden.to_owned());
            return;
        }
        let doc = &mut self.docs[index];
        doc.buffer.insert(code);
        doc.view.scroll_to_caret = true;
        self.focus_editor = true;
    }
}

/// The lines joined to a question, and where what they use is looked for.
pub(crate) struct Beside {
    index: Arc<Index>,
    exclude: Arc<vyron_filesystem::Exclude>,
    open: HashMap<String, String>,
    /// The file they are from, its text, and where they are in it.
    file: String,
    text: Arc<str>,
    around: Range<usize>,
    code: String,
}

impl Beside {
    /// What they use. It reads the project.
    pub(crate) fn pieces(&self, stop: &AtomicBool) -> Vec<Piece> {
        let project = context::Project {
            exclude: &self.exclude,
            open: &self.open,
            index: &self.index,
            quick: false,
        };
        let here = (self.file.as_str(), &self.text, self.around.clone());
        context::used(&project, &self.code, here, stop)
    }
}

/// What the person is told of what they joined to a question; `kept`: only
/// its name went.
pub(crate) fn joined_row(c: &Context, kept: bool) -> Sent {
    let of = c.text.lines().count();
    Sent {
        path: c.label.clone(),
        why: if kept { Why::Private } else { Why::Joined },
        lines: if kept { 0 } else { of },
        of,
    }
}

/// What they are told of the memory of the project, when some of it went.
pub(crate) fn memory_row(memory: &str) -> Vec<Sent> {
    let lines = memory.lines().count();
    let row = Sent {
        path: vyron_understand::memory::FILE.to_owned(),
        why: Why::Remembered,
        lines,
        of: lines,
    };
    (lines > 0).then_some(row).into_iter().collect()
}

/// What they are told of the rules of the project.
pub(crate) fn rules_rows(files: Vec<String>) -> impl Iterator<Item = Sent> {
    files.into_iter().map(|path| Sent {
        path,
        why: Why::Rules,
        lines: 0,
        of: 0,
    })
}

/// The panel of the assistant.
pub(crate) fn view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    // With an external agent, no provider is asked anything.
    if wb.external_panel().is_none() {
        wb.ask_models(false);
    }
    wb.external_before_drawing();
    header(wb, ui, t, colors);
    wb.team_list(ui, t, colors);
    egui::Panel::bottom("vyron-ai-question")
        .frame(Frame::NONE.inner_margin(Margin {
            top: 6,
            ..Margin::ZERO
        }))
        .resizable(false)
        .show_separator_line(false)
        .show(ui, |ui| question(wb, ui, t, colors));
    let (place, action) = conversation(wb, ui, t, colors);
    match action {
        Some(Action::Insert(code)) => wb.insert_code(&code),
        Some(Action::Link(link)) => {
            let base = (wb.explorer.tree.as_ref()).map(|t| t.root().to_path_buf());
            wb.follow_written(ui.ctx(), &link, base.as_deref());
        }
        Some(Action::Agent(asked)) => wb.agent_asked(asked),
        Some(Action::External(asked)) => wb.external_asked(place, asked),
        Some(Action::Solutions(asked)) => wb.solutions_asked(asked),
        None => {}
    }
}

/// The provider, the model, a new conversation, the settings.
fn header(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.external_panel().is_some() {
        // Neither the provider nor the model has a part in it.
        wb.external_header(ui, t, colors);
        return;
    }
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
        // The buttons first: a long name is cut in the room they leave.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, icons::SETTINGS, t.ai_settings, 22.0, false, colors).clicked() {
                settings = true;
            }
            if icon_button(ui, icons::ADD, t.ai_new, 22.0, false, colors).clicked() {
                clear = true;
            }
            if icon_button(ui, icons::REFRESH, t.ai_refresh, 22.0, false, colors).clicked() {
                refresh = true;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let words = |s: String| RichText::new(s).size(12.0).strong();
                let name = words(provider_name(provider.entry, t));
                let button = egui::Button::new((name, words(icons::CHEVRON_DOWN.to_owned())));
                egui::containers::menu::MenuButton::from_button(button.truncate())
                    .ui(ui, |ui| {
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
                    .0
                    .on_hover_text(t.ai_provider);
            });
        });
    });
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t.ai_model)
                .color(colors.text_muted)
                .size(12.0),
        );
        let (list, error) = match &wb.ai.assistant.models {
            Models::Known(_, Ok(list)) if !list.is_empty() => (list.clone(), None),
            Models::Known(_, Ok(_)) => (vyron_ai::usual_models(provider.entry), None),
            Models::Known(_, Err(e)) => (vyron_ai::usual_models(provider.entry), Some(e.clone())),
            _ => (Vec::new(), None),
        };
        let shown = if current.is_empty() {
            vyron_ai::first_model(provider.entry, &list).unwrap_or("—".to_owned())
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
                    if matches!(wb.ai.assistant.models, Models::Asking(..)) {
                        crate::spinner::spinner(ui);
                    } else {
                        ui.label(fill(t.ai_no_model, &[&provider_name(provider.entry, t)]));
                    }
                }
                ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for m in &list {
                        let size = m.size.map(|size| t.size(size));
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
                                size.as_deref().or(m.detail.as_deref()),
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
                if ollama && !matches!(wb.ai.assistant.models, Models::Known(_, Err(_))) {
                    let installed: Vec<String> = list.iter().map(|m| m.id.clone()).collect();
                    if let Some(m) = crate::ollama::pull_row(
                        &mut wb.ai.assistant.ollama,
                        &installed,
                        ui,
                        t,
                        colors,
                    ) {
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
        wb.ai.assistant.missing_key = None;
        wb.ai.assistant.error = None;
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
        wb.ai.assistant.ollama.confirm = Some(model);
    }
    if let Some(model) = pull {
        wb.pull_model(&model);
    }
    if ollama {
        crate::ollama::status(wb, ui, t, colors);
    }
    if clear {
        wb.new_conversation();
    }
    if settings {
        crate::view::open_assistant_settings(wb);
    }
    ui.add_space(2.0);
    ui.separator();
}

/// Brings the end of the conversation in view, when it was asked.
fn follow_end(ui: &Ui, to_end: &mut bool) {
    if !*to_end {
        return;
    }
    // Again while the end is not in view: what came during this
    // very drawing would stay under, and all that follows with it.
    *to_end = ui.cursor().top() > ui.clip_rect().bottom() + 1.0;
    // Nothing more once it is there: the area holds the end by itself, but
    // not after a last move asked from here.
    if !*to_end {
        return;
    }
    // At once: what comes next while it slides would stay under.
    let at_once = egui::style::ScrollAnimation::none();
    ui.scroll_to_cursor_animation(Some(Align::BOTTOM), at_once);
}

impl Workbench {
    /// Starts another conversation. The agent of VYRON goes on beside, with
    /// what waits for the person; where an external one would lose its work,
    /// the person is asked first.
    pub(crate) fn new_conversation(&mut self) {
        // What is typed next is its first message.
        self.ai.assistant.focus = true;
        self.focus_editor = false;
        if self.team_goes_on() {
            self.ai.assistant.go_aside();
        } else if !self.external_asks_first(crate::workbench::Leaving::NewConversation) {
            self.forget_conversation();
        }
    }
}

/// The messages, the last one at the bottom; what was clicked, and in which
/// one.
fn conversation(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) -> (usize, Option<Action>) {
    let mut place = 0;
    let mut action = None;
    let mut retry = false;
    let mut add_key = false;
    let answering = wb.ai.assistant.is_answering();
    let entry = wb.provider().entry;
    let name = provider_name(entry, t);
    let entry_id = entry.id;
    let (empty, privacy) = match wb.external_panel() {
        Some(agent) => (fill(t.xa_empty, &[&agent]), t.xa_privacy.to_owned()),
        None => (t.ai_empty.to_owned(), fill(t.ai_privacy, &[&name])),
    };
    let notices = wb.agent_notices(t);
    let turns = &wb.ai.assistant.turns;
    let (pair, alone) = (solutions::pair(turns), solutions::alone(turns));
    let may = wb.solutions_may(pair.map(|pair| pair[1]).or(alone).unwrap_or_default());
    let a = &mut wb.ai.assistant;
    ScrollArea::vertical()
        .id_salt("vyron-ai-conversation")
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if a.turns.is_empty() && a.error.is_none() && a.blocked.is_none() && a.launch.is_none()
            {
                ui.add_space(8.0);
                ui.label(RichText::new(empty).color(colors.text));
                ui.add_space(4.0);
                ui.label(RichText::new(privacy).color(colors.text_muted).size(12.0));
            }
            let last = a.turns.len().saturating_sub(1);
            let prices: Vec<Option<Price>> = a
                .turns
                .iter()
                .map(|turn| price_of(entry_id, &a.models, &turn.model))
                .collect();
            for (i, turn) in a.turns.iter_mut().enumerate() {
                if let Some(past) = &mut turn.past {
                    past.last = i == last && !answering;
                }
                match turn.role {
                    Role::User => user_turn(ui, turn, t, colors),
                    _ => {
                        let writing = answering && i == last;
                        if let Some(x) = assistant_turn(ui, turn, writing, i, prices[i], t, colors)
                        {
                            (place, action) = (i, Some(x));
                        }
                    }
                }
            }
            let mut asked = None;
            if let (Some(pair), Some(state)) = (pair, &mut a.comparison) {
                let both = (pair, pair.map(|i| prices[i]));
                asked = solutions::show(ui, &a.turns, both, state, may, t, colors);
            } else if let Some(turn) = alone
                && may.act
            {
                asked = solutions::another(ui, turn, may, t);
            }
            if let Some(asked) = asked {
                action = Some(Action::Solutions(asked));
            }
            if answering
                && a.turns
                    .last()
                    .is_some_and(|t| t.text.is_empty() && t.run.is_none() && t.external.is_none())
                && a.launch.is_none()
            {
                let thinking = a.turns.last().is_some_and(|t| !t.thinking.is_empty());
                ui.horizontal(|ui| {
                    crate::spinner::spinner(ui);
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
            if let Some(g) = &a.gathering {
                let names: Vec<&str> = g
                    .mentions
                    .iter()
                    .filter(|m| m.text.is_empty())
                    .map(|m| m.label.as_str())
                    .collect();
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(fill(t.ai_gathering, &[&names.join(", ")]))
                            .color(colors.text_muted),
                    );
                });
            }
            let before = match (&mut a.launch, &a.blocked) {
                (Some(launch), _) => crate::external::launch(ui, launch, t, colors),
                (None, Some(why)) => crate::external::blocked(ui, why, t, colors),
                (None, None) => None,
            };
            if let Some(asked) = before {
                action = Some(Action::External(asked));
            }
            if let Some(error) = &a.error {
                Frame::new()
                    .fill(mix(colors.surface, colors.error, 0.12))
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("{}  {}", icons::ERROR, t.plain(error)))
                                .color(colors.text),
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
            for text in notices {
                let text = RichText::new(text).size(11.5).color(colors.text_muted);
                ui.add(egui::Label::new(text).wrap());
            }
            ui.add_space(4.0);
            follow_end(ui, &mut a.to_end);
        });
    if retry {
        wb.retry();
    }
    if add_key {
        crate::view::open_assistant_settings(wb);
    }
    (place, action)
}

/// The question being written, what goes with it, and the button that
/// sends it or stops the answer.
fn question(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let context = wb.assistant_context(None);
    let answering = wb.ai.assistant.is_answering();
    let rules = wb.project_rules();
    let rules_away = wb.project_rules_away();
    let external = wb.external_panel();
    let id = Id::unique("vyron-ai-question");
    let focused = ui.memory(|m| m.has_focus(id));
    // After `@`: what can be named, chosen with the arrows, Tab or Enter.
    // A click on a proposal takes the keyboard from the question: they
    // stay while the button is held.
    let clicking =
        wb.ai.assistant.proposing && ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    // A name typed whole: Enter sends, Tab still completes it.
    let mut whole = false;
    let proposals = match crate::ai_context::typing(&wb.ai.assistant.input) {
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
    wb.ai.assistant.proposing = !proposals.is_empty();
    if proposals.is_empty() {
        wb.ai.assistant.pick = 0;
    } else {
        wb.ai.assistant.pick = wb.ai.assistant.pick.min(proposals.len() - 1);
    }
    let mut chosen = None;
    if !proposals.is_empty() {
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                wb.ai.assistant.pick = (wb.ai.assistant.pick + 1) % proposals.len();
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                wb.ai.assistant.pick =
                    (wb.ai.assistant.pick + proposals.len() - 1) % proposals.len();
            }
            if i.consume_key(Modifiers::NONE, Key::Tab)
                || (!whole && i.consume_key(Modifiers::NONE, Key::Enter))
            {
                chosen = Some(wb.ai.assistant.pick);
            }
        });
    }
    // Enter sends, Shift+Enter makes a new line.
    let enter =
        focused && chosen.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut send = false;
    let mut stop = false;
    let mut also = false;
    let mut toggle = false;
    let mut agent = false;
    let mut review = false;
    let mut fetch_rules = false;
    let mut changed = None;
    let held = wb.open_root().is_some_and(|root| wb.is_held(&root));
    let current_level = Level::parse(&wb.config.settings.ai.level).unwrap_or_default();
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
                if wb.ai.assistant.agent {
                    wb.agent_chooser(ui, t, colors);
                }
                if let Some(c) = &context
                    && chip(ui, &c.label, wb.ai.assistant.attach, colors)
                        .on_hover_text(t.ai_context)
                        .clicked()
                {
                    toggle = true;
                }
                let hint = if wb.ai.assistant.agent {
                    t.agent_placeholder
                } else {
                    t.ai_placeholder
                };
                let r = ui.add(
                    TextEdit::multiline(&mut wb.ai.assistant.input)
                        .id(id)
                        .hint_text(hint)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE),
                );
                if std::mem::take(&mut wb.ai.assistant.focus) {
                    r.request_focus();
                }
                for (i, p) in proposals.iter().enumerate() {
                    let on = i == wb.ai.assistant.pick;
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
                if !rules_away.is_empty() {
                    let text = fill(t.oa_not_followed, &[&rules_away.join(", ")]);
                    vyron_panel::unread::line(ui, Some(&text), colors);
                    let idle =
                        wb.is_ssh() || wb.online.project().is_some_and(|p| p.download().is_none());
                    let ends_undo = wb.online_download_ends_undo();
                    fetch_rules = ui
                        .add_enabled(idle, egui::Button::new(t.oa_download).small())
                        .on_hover_text(ends_undo.unwrap_or(t.ai_rules_hint))
                        .clicked();
                }
                let row = egui::vec2(ui.available_width(), 26.0);
                ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                    if answering {
                        if icon_button(ui, icons::STOP, t.ai_stop, 26.0, true, colors).clicked() {
                            stop = true;
                        }
                        if wb.team_can_grow() && !wb.ai.assistant.input.trim().is_empty() {
                            let r = icon_button(ui, icons::ADD, t.team_also, 26.0, false, colors);
                            also = r.clicked();
                        }
                    } else {
                        let r = icon_button(
                            ui,
                            icons::SEND,
                            t.ai_send,
                            26.0,
                            !wb.ai.assistant.input.trim().is_empty(),
                            colors,
                        );
                        if r.clicked() {
                            send = true;
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        // Of the model of VYRON: nothing to an external agent.
                        if external.is_none()
                            && let Some(l) = level_menu(ui, current_level, t, colors)
                        {
                            level = Some(l);
                        }
                        let on = wb.ai.assistant.agent;
                        let text = RichText::new(format!("{}  {}", icons::ROCKET, t.agent))
                            .size(11.5)
                            .color(if on { colors.text } else { colors.text_muted });
                        let r = ui
                            .add_enabled(
                                !answering,
                                egui::Button::selectable(on, text).corner_radius(10.0),
                            )
                            .on_hover_text(if external.is_some() {
                                t.xa_other_detail
                            } else {
                                t.agent_hint
                            });
                        if r.clicked() {
                            agent = true;
                        }
                        // The one that only reads has no level to choose.
                        let assistant = &wb.ai.assistant;
                        let goes = vyron_agent::relay::most(assistant.specialty, &assistant.then);
                        if on && external.is_none() && goes == Autonomy::Act {
                            let now = mission::autonomy(&wb.config.settings.ai);
                            let first = now != Autonomy::Act;
                            // An icon: the row keeps room for the button that sends.
                            let text = RichText::new(icons::EYE).size(12.0).color(if first {
                                colors.text
                            } else {
                                colors.text_muted
                            });
                            let r = ui
                                .add_enabled(
                                    !answering,
                                    egui::Button::selectable(first, text).corner_radius(10.0),
                                )
                                .on_hover_text(match now {
                                    Autonomy::Advise => fill(
                                        t.mission_line,
                                        &[&t.mission_level_1, &t.mission_level_1_hint],
                                    ),
                                    _ => format!("{}\n{}", t.agent_review, t.agent_review_hint),
                                });
                            if r.clicked() {
                                review = true;
                            }
                        }
                    });
                });
                // It stays while the agent works, folded: what is above it does
                // not move under the mouse once the work ends.
                if external.is_none() && wb.ai.assistant.agent {
                    let ai = &wb.config.settings.ai;
                    let root = wb.open_root().unwrap_or_default();
                    let offered = match wb.ai.mission_open {
                        true => wb.agent_offered(),
                        false => Vec::new(),
                    };
                    let about = Mission {
                        objective: &wb.ai.assistant.input,
                        specialty: wb.ai.assistant.specialty,
                        then: &wb.ai.assistant.then,
                        autonomy: mission::autonomy(ai),
                        in_copy: ai.agent_copy,
                        walled: wb.app.wall.is_some(),
                        container: wb.running.rooms.of(&root).is_some(),
                        folders: wb.state.agent_folders(&root),
                        offered: &offered,
                        held,
                        level: current_level,
                        chosen: &ai.mission,
                    };
                    let open = &mut wb.ai.mission_open;
                    *open &= !answering;
                    let card = |ui: &mut Ui| mission::card(ui, open, &about, t, colors);
                    changed = ui.add_enabled_ui(!answering, card).inner;
                }
            });
    }
    match changed {
        Some(mission::Change::Agent(specialty)) => {
            let assistant = &mut wb.ai.assistant;
            assistant.specialty = specialty;
            assistant.focus = true;
            if assistant.then.is_empty() {
                mission::suggest(&mut assistant.input, specialty, t);
            }
            caret_to_end(ui, id, &assistant.input);
        }
        Some(mission::Change::Team(team)) => {
            let assistant = &mut wb.ai.assistant;
            if let Some((first, then)) = team.split_first() {
                (assistant.specialty, assistant.then) = (*first, then.to_vec());
            }
            assistant.focus = true;
            // The request of one agent is not that of several.
            let whose = match assistant.then.is_empty() {
                true => assistant.specialty,
                false => Specialty::General,
            };
            mission::suggest(&mut assistant.input, whose, t);
            caret_to_end(ui, id, &assistant.input);
        }
        Some(mission::Change::Level(level)) => {
            wb.change_settings(|s| mission::choose(&mut s.ai, level));
        }
        Some(mission::Change::InCopy(copy)) => {
            wb.change_settings(|s| s.ai.agent_copy = copy);
        }
        Some(mission::Change::Folders(folders)) => wb.agent_give(&folders),
        Some(mission::Change::Limits(limits)) => {
            wb.change_settings(|s| s.ai.mission = limits);
        }
        None => {}
    }
    if let Some(i) = chosen
        && let Some(p) = proposals.get(i)
    {
        wb.ai.assistant.input = crate::ai_context::complete(&wb.ai.assistant.input, &p.insert);
        wb.ai.assistant.pick = 0;
        wb.ai.assistant.focus = true;
        caret_to_end(ui, id, &wb.ai.assistant.input);
    }
    if let Some(l) = level {
        wb.change_settings(|s| s.ai.level = l.id().to_owned());
    }
    if toggle {
        wb.ai.assistant.attach = !wb.ai.assistant.attach;
    }
    if agent {
        wb.ai.assistant.agent = !wb.ai.assistant.agent;
        wb.ai.assistant.focus = true;
    }
    if fetch_rules {
        wb.online_download_files(&rules_away);
    }
    if review {
        wb.change_settings(|s| {
            let next = mission::next(mission::autonomy(&s.ai));
            mission::choose(&mut s.ai, next);
        });
        wb.ai.assistant.focus = true;
    }
    if stop {
        wb.ai.assistant.stop();
    }
    if also {
        wb.team_also();
    }
    if send || enter {
        wb.send_question();
        wb.ai.assistant.focus = true;
    }
}

/// What was put in the box is written after, not before.
fn caret_to_end(ui: &Ui, id: Id, text: &str) {
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
    let end = egui::text::CCursor::new(text.chars().count());
    let caret = egui::text::CCursorRange::one(end);
    state.cursor.set_char_range(Some(caret));
    state.store(ui.ctx(), id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_panels::ai::{Answering, Turn};

    /// The end stays in view whenever a text comes, even just after it was
    /// brought there.
    #[test]
    fn the_end_of_the_conversation_is_followed_whenever_a_text_comes() {
        let size = egui::vec2(300.0, 200.0);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let steps = [0.0, 0.0, 30.0, 900.0, -200.0];
        for mut seed in 0..4_000_usize {
            let (asked, first) = (seed, 2 + seed % 4);
            let ctx = egui::Context::default();
            let (mut to_end, mut height, mut under) = (false, 1000.0_f32, 0.0);
            for frame in 0..16 {
                to_end |= frame == 3;
                if (first..12).contains(&frame) {
                    height = (height + steps[seed % 5]).max(0.0);
                    seed /= 5;
                }
                let mut drawn = ctx.run_ui(input(), |ui| {
                    // The person read above when they asked.
                    let mut area = ScrollArea::vertical().stick_to_bottom(true);
                    if frame == 1 {
                        area = area.vertical_scroll_offset(100.0);
                    }
                    area.show(ui, |ui| {
                        ui.allocate_space(egui::vec2(100.0, height));
                        under = ui.cursor().top() - ui.clip_rect().bottom();
                        follow_end(ui, &mut to_end);
                    });
                });
                drawn.textures_delta.clear();
            }
            assert!(under < 10.0, "{under} under, {asked}");
        }
    }

    #[test]
    fn an_answer_whose_work_stops_unexpectedly_says_so() {
        let mut wb = Workbench::new(crate::Options::default());
        let a = &mut wb.ai.assistant;
        a.turns
            .push(Turn::new(Role::User, "Bonjour ?".into(), None));
        a.turns
            .push(Turn::new(Role::Assistant, String::new(), None));
        a.answering = Some(Answering {
            work: Task::spawn("vyron-test-lost-answer", &Default::default(), |w| {
                w.send(Step::Said(Event::Text("Bonjour Nora".into())));
                panic!("a bug while answering")
            }),
            lost: "« Nora » stopped".into(),
            sent: 0,
            model: Default::default(),
            scribe: Default::default(),
        });
        let start = std::time::Instant::now();
        while wb.ai.assistant.answering.is_some() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still answering"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.assistant_poll();
        }
        // What came stays; the answer is not taken for whole.
        assert_eq!(wb.ai.assistant.turns.last().unwrap().text, "Bonjour Nora");
        assert_eq!(wb.ai.assistant.error.as_deref(), Some("« Nora » stopped"));
    }

    /// A mission can begin and end between two frames: what is unfolded
    /// under the question folds when it is asked, not when it is seen at work.
    #[test]
    fn a_question_asked_folds_the_mission() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.ai.mission_open = true;
        wb.send_question();
        assert!(wb.ai.mission_open, "nothing was asked");
        wb.ai.assistant.input = "Bonjour ?".into();
        wb.send_question();
        assert!(!wb.ai.mission_open);
    }

    /// Asked before the list of the models was there: the answer was left
    /// without the name of the model that gave it.
    #[test]
    fn an_answer_names_the_model_found_while_it_was_asked() {
        let mut wb = Workbench::new(crate::Options::default());
        let a = &mut wb.ai.assistant;
        a.turns
            .push(Turn::new(Role::Assistant, String::new(), None));
        let model = Arc::new(OnceLock::new());
        let chosen = model.clone();
        a.answering = Some(Answering {
            work: Task::spawn("vyron-test-model", &Default::default(), move |w| {
                chosen.set("tiny".to_owned()).unwrap();
                w.send(Step::Said(Event::Text("Bonjour Nora".into())));
                w.send(Step::Said(Event::Done));
            }),
            lost: String::new(),
            sent: 8,
            model,
            scribe: Default::default(),
        });
        let start = std::time::Instant::now();
        while wb.ai.assistant.answering.is_some() {
            assert!(start.elapsed().as_secs() < 10, "still answering");
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.assistant_poll();
        }
        let turn = wb.ai.assistant.turns.last().unwrap();
        assert_eq!(
            (turn.model.as_str(), turn.usage),
            ("tiny", Some((2, 3, true)))
        );
    }

    #[test]
    fn a_question_whose_tools_stop_unexpectedly_still_goes() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| {
            // Nowhere: the question fails at once, nothing leaves.
            s.ai.provider = "custom".into();
            s.ai.addresses
                .insert("custom".into(), "http://127.0.0.1:9/v1".into());
        });
        wb.ai.assistant.gathering = Some(Gathering {
            question: "Is it safe to change? @hotspots".into(),
            context: None,
            mentions: Vec::new(),
            done: Task::spawn("vyron-test-lost-facts", &Default::default(), |_| {
                panic!("a bug in a tool")
            }),
            left: 1,
            agent: false,
            root: None,
        });
        let start = std::time::Instant::now();
        while wb.ai.assistant.gathering.is_some() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still waiting"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.gathering_poll();
        }
        // It does not wait for ever: the question goes, without them.
        assert!(
            wb.ai
                .assistant
                .turns
                .iter()
                .any(|t| t.role == Role::User && t.text == "Is it safe to change? @hotspots")
        );
    }
}
