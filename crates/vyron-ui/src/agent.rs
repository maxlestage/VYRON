//! The agent, in the panel of the assistant: what it does, step by step;
//! the commands it asks to run; the files it changed, to keep or undo.

use crate::ai::{Context, Turn};
use crate::ai_journal;
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use vyron_agent::context::Sent;
use vyron_agent::{Autonomy, Outcome, Permit, Reach, Specialty, Task, Update, lookup};
use vyron_ai::Role;
use vyron_core::i18n::fill;
use vyron_filesystem::Changes;
use vyron_filesystem::copies::Keeper;
use vyron_journal::Who;
use vyron_panel::task::{Ended, Task as Work};
pub use vyron_panels::agent::*;
use vyron_panels::brought::InCopy;
use vyron_panels::noted;
use vyron_panels::writing::Writing;

/// How long the agent waits for a language server.
const LOOKUP_WITHIN: std::time::Duration = std::time::Duration::from_secs(8);

/// What the agent is told of a private file, instead of its text.
pub(crate) const PRIVATE: &str =
    "It is a private file: read_file asks the person before it shows it.";

/// Whether a text is from a private file.
pub(crate) fn private(c: &Context) -> bool {
    let file = c.file.as_ref();
    file.is_some_and(|p| crate::ai_private::is_private(p))
}

/// Remembers a file the agent read, when it is private: what it says next
/// may have its lines.
fn read_private(read: &mut Vec<PathBuf>, path: PathBuf) {
    if crate::ai_private::is_private(&path) && !read.contains(&path) {
        read.push(path);
    }
}

/// The files of a turn being written, or put back.
pub(crate) fn writing_of(turn: &Turn) -> Option<&Writing> {
    let own = turn.run.as_deref().and_then(|run| run.writing.as_ref());
    own.or_else(|| turn.external.as_deref()?.writing.as_ref())
}

/// What was done of a mission interrupted by the end of VYRON.
pub(crate) struct Before {
    /// As the model is told.
    pub(crate) brief: String,
    /// What it spent: its limits are those of the whole mission.
    pub(crate) spent: vyron_agent::Spent,
}

impl Workbench {
    /// Gives the agent a task: the question being written.
    pub(crate) fn start_agent(
        &mut self,
        request: String,
        context: Option<Context>,
        mentions: Vec<Context>,
    ) {
        self.start_mission(request, context, mentions, None);
    }

    /// The same; `done` is what was done of it already.
    pub(crate) fn start_mission(
        &mut self,
        request: String,
        context: Option<Context>,
        mentions: Vec<Context>,
        done: Option<Before>,
    ) {
        let t = self.strings();
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.ai.assistant.error = Some(t.agent_no_folder.to_owned());
            return;
        };
        if let Some(why) = self.online_keeps_agents() {
            // Only to be sent again in a moment.
            self.ai.assistant.give_back(request);
            self.ai.assistant.error = Some(why);
            return;
        }
        let Some(mut provider) = self.ready_provider() else {
            return;
        };
        // The agent reads the files: they are as the editor shows them.
        self.save_files();
        // A private file is not sent with the task, nor with the questions
        // after it: the agent asks to read it. The secrets of the others
        // are hidden already.
        let (mut context, mut mentions) = (context, mentions);
        for c in context.iter_mut().chain(&mut mentions) {
            if private(c) {
                c.text = PRIVATE.to_owned();
            }
        }
        // What was said before, for a task that goes on from it.
        let mut known = self.ai.assistant.known.clone();
        let mut before = String::new();
        let mut private_read = Vec::new();
        let earlier = &self.ai.assistant.turns[..self.ai.assistant.before_other()];
        for turn in earlier.iter().rev().take(6).rev() {
            if turn.text.trim().is_empty() {
                continue;
            }
            let who = if turn.role == Role::User {
                "Person"
            } else {
                "You"
            };
            // Said with a private file read, its lines may be in it: not for
            // a provider the person did not let read that file.
            let may = |f: &PathBuf| self.ai.private.may_read(f, &provider);
            if !turn.private.iter().all(may) {
                before.push_str(&format!("{who}: {}\n\n", crate::ai_private::WITHHELD));
                continue;
            }
            private_read.extend(turn.private.iter().cloned());
            // Hidden, then cut: a secret cut in two would show.
            let text = known.hide(&turn.text, 0..turn.text.len());
            let text: String = text.chars().take(1500).collect();
            before.push_str(&format!("{who}: {text}\n\n"));
        }
        let focus = self.memory_focus(&request, context.as_ref(), &mentions);
        let (mut extra, mut sent) = self.team_context(&focus, &mut known);
        let joined = context.iter().chain(&mentions);
        sent.extend(joined.map(|c| crate::ai::joined_row(c, private(c))));
        // A private file gives nothing: its text is not here any more.
        let beside = context.as_ref().and_then(|c| self.joined_from(c));
        if !before.is_empty() {
            extra.push_str("Earlier in this conversation:\n");
            extra.push_str(&before);
        }
        let spent = done.as_ref().map(|done| done.spent).unwrap_or_default();
        if let Some(done) = &done {
            extra.push_str(&known.hide(&done.brief, 0..done.brief.len()));
        }
        if let Some(c) = context.as_ref().filter(|c| private(c)) {
            extra.push_str(&format!("Open in the editor: {}. {PRIVATE}\n", c.label));
        } else if let Some(c) = &context {
            extra.push_str(&format!(
                "Open in the editor, {}:\n```{}\n{}\n```\n{}",
                c.label,
                c.language,
                c.text,
                c.caret.as_deref().unwrap_or_default()
            ));
        }
        for m in &mentions {
            if private(m) {
                extra.push_str(&format!("Named in the task: {}. {PRIVATE}\n", m.label));
                continue;
            }
            extra.push_str("Named in the task, ");
            extra.push_str(&m.block());
        }
        let mut turn = Turn::new(Role::User, request.clone(), context);
        // A secret of these texts, said again in the task, is hidden too.
        let request = known.hide(&request, 0..request.len());
        turn.mentions = mentions;
        self.add_turn(turn);
        let budget =
            vyron_panels::mission::budget(&self.config.settings.ai.mission, provider.level);
        let (answer, answers) = mpsc::channel();
        // The language servers answer the agent through the editor.
        let (lookup, asks) = vyron_agent::lookup::Lookup::new(LOOKUP_WITHIN);
        self.ai.agent_asks.clear();
        let task_root = root.clone();
        let language = t.agent_language.to_owned();
        let room = self.context_limit();
        let exclude = self.config.settings.files.exclude.clone();
        // Search by meaning, with the model of embeddings chosen.
        let semantic = self.embeddings_provider().map(|model| {
            let file = self.embeddings_file(&task_root, &model);
            move || vyron_agent::semantic::Semantic::new(model, file())
        });
        let sources = self.fact_sources(&task_root);
        let specialty = self.ai.assistant.specialty;
        let then = self.ai.assistant.then.clone();
        let chosen = vyron_panels::mission::autonomy(&self.config.settings.ai);
        let container = self.running.rooms.room(&root).is_some();
        let chosen = vyron_panels::mission::here(chosen, self.app.wall.is_some(), container);
        let reach = Reach {
            level: chosen.min(vyron_agent::relay::most(specialty, &then)),
            folders: self.state.agent_folders(&root).to_vec(),
            specialty,
        };
        // Nothing the folder holds runs until it is trusted. The leave is
        // taken back when the folder is left: see `agent_follow_trust`.
        let held = self.is_held(&root);
        let permit = Permit::new(!held);
        let commands = permit.clone();
        let memory = (!self.understand.memory.memory.entries.is_empty())
            .then(|| self.understand.memory.memory.clone());
        let no_model = fill(
            t.ai_no_model,
            &[&crate::ai::provider_name(provider.entry, t)],
        );
        let model = provider.model.clone();
        // What it changes or deletes is copied first. With nowhere to copy
        // to, the person is asked each time.
        let copies = self.paths.as_ref().map_or_else(Keeper::nowhere, |p| {
            let shown = vyron_security::secrets::mask_text(&request);
            Keeper::new(p.copies.clone(), &root, &shown)
        });
        let kept = copies.clone();
        // Two solutions are compared before anything is written, and what
        // several agents do one after the other is accepted at the end.
        let compared = self.ai.assistant.other.is_some() || !then.is_empty();
        // What one that writes tests changes beside them stays in its copy.
        let compared = compared || specialty == Specialty::Tests || chosen == Autonomy::Alone;
        // Beside others, it does not write under them.
        let claims = self.team_of(&root);
        let compared = compared || claims.at_work() > 0;
        let aside = reach.level.acts() && (compared || self.config.settings.ai.agent_copy);
        let acts = reach.level.acts();
        let copy = aside.then(|| self.agent_copies());
        let wall = self.app.wall.clone();
        let elsewhere = self.running.rooms.room(&root);
        let there = elsewhere.is_some() && copy.is_none();
        let claim = claims.join(&request);
        let most = self.config.settings.ai.mission.agents as usize;
        let among = Some((claim.clone(), most));
        let history = self.history_place();
        let versions = history.clone();
        let servers = self.config.settings.ai.servers.iter();
        let servers = servers.filter_map(vyron_panels::external::servers::of_settings);
        let servers: Vec<_> = servers.collect();
        let runs = self.runs.clone();
        let keeps = self.keeps_what_is_replaced(&copies);
        let scribe = self.ai_scribe(Some(&root), Who::Agent);
        ai_journal::given(&scribe, &request, &self.ai_journal_model(&provider));
        noted::sent_to(&scribe, &sent, &model);
        let next = then.clone();
        let updates = Work::spawn("vyron-agent", &self.repaint, move |w| {
            let project = task_root.clone();
            let send = |u: Update| w.send(News::of(u, &project, keeps));
            if !vyron_ai::choose_model(&mut provider) {
                send(Update::End(Outcome::Failed(no_model), Vec::new()));
                return;
            }
            let beside = beside.map_or_else(Vec::new, |b| b.pieces(w.stop_flag()));
            let task = Task {
                provider,
                beside,
                root: task_root,
                request,
                context: (!extra.is_empty()).then_some(extra),
                language,
                budget,
                spent,
                room,
                exclude,
                lookup: Some(lookup),
                semantic: semantic.map(|made| made()),
                sources: sources(),
                reach,
                then: next,
                commands,
                memory,
                copies: kept,
                history: versions,
                runs,
                copy,
                wall,
                elsewhere,
                among,
                servers,
            };
            vyron_agent::run(task, w.stop_flag(), &answers, send);
        });
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.model = model;
        turn.sent = sent;
        turn.private = private_read;
        turn.run = Some(Box::new(Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 0,
            budget,
            spent,
            pending: None,
            touched: Vec::new(),
            answers: answer,
            updates,
            outcome: None,
            files: Vec::new(),
            root: root.clone(),
            lookups: Some(asks),
            permit,
            tests: Vec::new(),
            verdict: None,
            // Until the window says so.
            may: vyron_panels::changes::May::Working,
            read_only: None,
            copies,
            history,
            turn_after: None,
            writing: None,
            copy: aside.then(InCopy::default),
            elsewhere: there,
            specialty,
            then,
            now: specialty,
            scribe,
            acts,
            queued: None,
            claim: Some(claim),
        }));
        self.add_turn(turn);
    }

    /// The folders of the project the person can give a mission: those at its
    /// root, and those down to the file they work on.
    pub(crate) fn agent_offered(&self) -> Vec<String> {
        let Some(tree) = &self.explorer.tree else {
            return Vec::new();
        };
        let root = tree.root();
        let told = |path: &Path| {
            let parts = path.strip_prefix(root).ok()?.iter();
            let parts: Vec<_> = parts.map(|p| p.to_string_lossy()).collect();
            Some(parts.join("/")).filter(|p| !p.is_empty())
        };
        let mut offered = Vec::new();
        if let Some(vyron_filesystem::Folder::Loaded(entries)) = tree.folder(root) {
            let folders = entries.iter().filter(|e| e.is_dir);
            offered.extend(folders.filter_map(|e| told(&e.path)));
        }
        let open = self.active_document().and_then(|d| d.path.as_deref());
        let above = open.iter().flat_map(|file| file.ancestors().skip(1));
        offered.extend(above.filter_map(told));
        offered.sort();
        offered.dedup();
        offered
    }

    /// Gives the missions these folders of the project, or all of it.
    pub(crate) fn agent_give(&mut self, folders: &[String]) {
        if let Some(root) = self.open_root() {
            self.online_change_git_anyway(|s| s.give_agent(&root, folders));
        }
    }

    /// Adds a turn to the conversation, said in the project open now.
    pub(crate) fn add_turn(&mut self, mut turn: Turn) {
        if turn.role == vyron_ai::Role::User {
            self.talk_here();
        }
        turn.project = self.open_root();
        if turn.run.is_some() || turn.external.is_some() {
            turn.solution = self.ai.assistant.other.take();
        }
        self.ai.assistant.turns.push(turn);
    }

    /// What the team wrote down for whoever works in this project, an agent
    /// too: what to keep in mind (Project Memory), about the files worked on
    /// and what is asked first, and the rules for the AI tools. The secrets
    /// of these are `known` from then on. With it, what the person is told of
    /// it.
    pub(crate) fn team_context(
        &mut self,
        focus: &vyron_understand::memory::Focus,
        known: &mut vyron_security::veil::Known,
    ) -> (String, Vec<Sent>) {
        let memory = &self.understand.memory.memory;
        let mut text = memory.brief_for(MEMORY_BUDGET, focus);
        let mut sent = crate::ai::memory_row(&text);
        if !text.is_empty() {
            text.push('\n');
        }
        if let Some(rules) = self.project_rules() {
            known.merge(&rules.known);
            sent.extend(crate::ai::rules_rows(rules.files));
            text.push_str(&rules.text);
            text.push_str("\n\n");
        }
        (text, sent)
    }

    /// Another folder was opened, or this one is not trusted any more: the
    /// agent at work starts nothing more in the one it works in. It ends its
    /// task, and says what is left to run.
    pub(crate) fn agent_follow_trust(&mut self) {
        let at_work = |run: &Run| run.outcome.is_none() && run.permit.may_run();
        if !self.ai.assistant.missions().any(at_work) {
            return;
        }
        let open = self.open_root().filter(|root| !self.is_held(root));
        for turn in self.ai.assistant.all_turns_mut() {
            let Some(run) = turn.run.as_deref_mut().filter(|run| at_work(run)) else {
                continue;
            };
            if open.as_ref() == Some(&run.root) {
                continue;
            }
            run.permit.withdraw();
            // Nothing is left to allow.
            if matches!(run.pending, Some(Ask::Command(..) | Ask::Tool { .. })) {
                run.pending = None;
            }
        }
    }

    /// What is being done of the decisions of the person, for either kind of
    /// agent, that of a conversation they left too.
    fn writings(&self) -> impl Iterator<Item = &Writing> {
        let turns = self.ai.assistant.all_turns();
        turns.filter_map(writing_of).chain(&self.ai.left_writing)
    }

    /// Whether what the person decided of a change, of either kind of agent,
    /// is being done.
    pub fn agent_writes(&self) -> bool {
        self.writings().next().is_some()
    }

    /// Whether this file is one of those being written for an agent, or put
    /// back.
    pub(crate) fn agent_writes_to(&self, path: &Path) -> bool {
        let mut on = self.writings().flat_map(Writing::on);
        on.any(|file| same_file(file, path))
    }

    /// Takes what came of the task under way.
    pub(crate) fn agent_poll(&mut self) {
        self.ai_journal_poll();
        self.agent_follow_trust();
        let t = self.strings();
        let lost = fill(t.task_lost, &[&t.agent]);
        let (here, mut shown) = (self.ai.assistant.turns.len(), false);
        // What was accepted or undone, in any task.
        let runs = self.ai.assistant.all_turns_mut();
        let mut changed: Vec<_> = runs
            .filter_map(|t| t.run.as_deref_mut()?.settle(&lost))
            .flatten()
            .collect();
        self.ai.left_writing.retain_mut(|writing| {
            let over = writing.over();
            let left = over.is_none();
            changed.extend(over.into_iter().flatten());
            left
        });
        let mut asks = Vec::new();
        for (i, turn) in self.ai.assistant.all_turns_mut().enumerate() {
            if turn.run.as_deref().is_none_or(|run| !run.running()) {
                continue;
            }
            let waits = agent_updates(turn, &lost, &mut asks, &mut changed);
            shown |= waits && i < here;
        }
        // It waits for the person: its buttons come in view.
        self.ai.assistant.to_end |= shown;
        self.team_poll();
        self.all_changed(changed);
        for (ask, reply) in asks {
            self.lsp_agent_ask(ask, reply);
        }
    }

    /// Does what a click in a task asked.
    pub(crate) fn agent_asked(&mut self, asked: Asked) {
        match asked {
            Asked::Open(path) => self.open_path(path),
            Asked::FindAgain => self.run(vyron_core::CommandId::ShowAgentFiles),
            Asked::OpenProject(root) => self.open_folder(root),
            Asked::Resume => self.talk_resume(),
            Asked::GiveUp => self.talk_give_up(),
        }
    }
}

/// Takes what a task at work sent: its questions to the language servers
/// go in `asks`, and what it wrote in `changed`. Whether it has just begun
/// to wait for the person.
fn agent_updates(
    turn: &mut Turn,
    lost: &str,
    asks: &mut Vec<(lookup::Ask, lookup::Reply)>,
    changed: &mut Vec<Changes>,
) -> bool {
    let Some(run) = turn.run.as_deref_mut() else {
        return false;
    };
    asks.extend(run.lookups.iter().flat_map(|a| a.try_iter()));
    let mut updates = run.updates.items();
    let ended = run.updates.poll();
    if ended.is_some() {
        // What it said just before it ended.
        updates.extend(run.updates.items());
    }
    // A task whose work stopped before its end ends, saying so: it
    // does not stay at work for ever.
    if ended == Some(Ended::Lost) && !updates.iter().any(|u| matches!(u, News::Over(..))) {
        updates.push(News::Over(Outcome::Failed(lost.to_owned()), Vec::new()));
    }
    let before = run.pending.clone();
    for news in updates {
        let update = match news {
            News::Told(update) => update,
            News::Over(outcome, files) => {
                run.pending = None;
                run.queued = None;
                run.thinking.clear();
                // Lost, it did not say so itself.
                run.copies.rest();
                if let Outcome::Done(summary) = &outcome {
                    turn.text = summary.clone();
                    Step::answered(&mut run.steps, summary);
                }
                noted::ended(&run.scribe, &outcome, run.verdict.as_ref());
                run.files = files;
                run.outcome = Some(outcome);
                break;
            }
        };
        noted::mission(&run.scribe, &update, &run.steps);
        match update {
            Update::Step(n) => {
                run.step = n;
                run.thinking.clear();
            }
            Update::Spent(spent, budget) => (run.spent, run.budget) = (spent, budget),
            Update::Reached(limit) => {
                run.pending = Some(vyron_panels::agent::Ask::More(limit));
            }
            Update::Thinking(piece) => run.thinking.push_str(&piece),
            Update::Said(text) => run.steps.push(Step::Said(text)),
            Update::Turn(who) => {
                run.now = who;
                run.thinking.clear();
                run.steps.push(Step::Turn(who));
            }
            Update::Handed(handed) => run.steps.push(Step::Handed(handed)),
            Update::Act(act) => {
                if let vyron_agent::Act::Read(path, _) = &act {
                    read_private(&mut turn.private, run.root.join(path));
                }
                run.steps.push(Step::Act(act, None, false));
            }
            Update::PrivateRead(path) => {
                read_private(&mut turn.private, run.root.join(path));
            }
            Update::Result(ok, text) => {
                run.turn_after = None;
                Step::result(&mut run.steps, ok, text);
            }
            Update::Waits(who) => run.turn_after = who,
            Update::Queued(queue) => run.queued = queue,
            Update::Held(why) => run.steps.push(Step::Held(why)),
            Update::Approve { command, copies } if run.permit.may_run() => {
                run.pending = Some(Ask::Command(command, copies));
            }
            // Asked while the folder was left: it is refused already.
            Update::Approve { .. } => {}
            Update::NotCopied(copies) => run.steps.push(Step::NotCopied(copies)),
            Update::ApproveTool {
                server,
                tool,
                arguments,
                copies,
            } if run.permit.may_run() => {
                run.pending = Some(Ask::Tool {
                    server,
                    tool,
                    arguments,
                    copies,
                });
            }
            Update::ApproveTool { .. } => {}
            Update::Servers(names) => {
                let starting = names.into_iter().map(|name| Step::Server(name, None));
                run.steps.extend(starting);
            }
            Update::Served(name, came) => Step::served(&mut run.steps, &name, came),
            Update::ApproveFile(path) => {
                run.pending = Some(vyron_panels::agent::Ask::File(path));
            }
            Update::ApproveRead(path) => {
                run.pending = Some(vyron_panels::agent::Ask::Read(path));
            }
            Update::ApproveTouch { path, delete, why } => {
                run.pending = Some(vyron_panels::agent::Ask::Touch { path, delete, why });
            }
            Update::Changed(written) => {
                for path in written.paths() {
                    if !run.touched.iter().any(|p| p == path) {
                        run.touched.push(path.to_path_buf());
                    }
                }
                changed.push(written);
            }
            Update::Copied(files, left) => {
                if let Some(copy) = &mut run.copy {
                    copy.made = Some((files, left));
                }
            }
            Update::Apart(Ok(())) => run.elsewhere = true,
            Update::Apart(Err(why)) => run.steps.push(Step::NoTwin(why)),
            Update::InCopy(path) => {
                if let Some(copy) = &mut run.copy
                    && !copy.changed.contains(&path)
                {
                    copy.changed.push(path);
                }
            }
            Update::Back(back) => {
                if let Some(copy) = &mut run.copy {
                    copy.back = *back;
                }
            }
            Update::Tested(tests) => run.tests.push(*tests),
            Update::Verdict(verdict) => run.verdict = Some(*verdict),
            Update::Sent(more) => turn.sent.extend(more),
            Update::Usage(i, o) => {
                let (a, b, _) = turn.usage.unwrap_or_default();
                turn.usage = Some((a + i, b + o, false));
            }
            // It comes as `News::Over`.
            Update::End(..) => {}
        }
    }
    run.pending.is_some() && run.pending != before
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tools of the agent know the copies by the name of their folder.
    #[test]
    fn the_copies_are_where_the_agent_never_looks() {
        let under = vyron_settings::Paths::under("a".as_ref(), "b".as_ref());
        assert!(vyron_filesystem::copies::holds(&under.copies.join("1")));
        if let Some(paths) = vyron_settings::Paths::system() {
            assert!(vyron_filesystem::copies::holds(&paths.copies));
        }
    }

    #[test]
    fn a_task_whose_work_stops_unexpectedly_ends_saying_so() {
        let mut wb = Workbench::new(crate::Options::default());
        let (answers, _approvals) = mpsc::channel();
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.run = Some(Box::new(Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 0,
            budget: vyron_agent::Budget::steps(10),
            spent: Default::default(),
            pending: None,
            touched: Vec::new(),
            answers,
            updates: Work::spawn("vyron-test-lost-agent", &Default::default(), |w| {
                w.send(News::Told(Update::Step(1)));
                panic!("a bug in the task")
            }),
            outcome: None,
            files: Vec::new(),
            root: std::env::temp_dir(),
            lookups: None,
            permit: Permit::new(true),
            tests: Vec::new(),
            verdict: None,
            may: vyron_panels::changes::May::Yes,
            read_only: None,
            copies: Keeper::nowhere(),
            history: None,
            turn_after: None,
            writing: None,
            copy: None,
            elsewhere: false,
            specialty: Default::default(),
            then: Vec::new(),
            now: Default::default(),
            scribe: Default::default(),
            acts: false,
            queued: None,
            claim: None,
        }));
        wb.ai.assistant.turns.push(turn);
        let start = std::time::Instant::now();
        while wb.ai.assistant.agent_running() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "still at work"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.agent_poll();
        }
        let t = wb.strings();
        let run = wb.ai.assistant.turns.last().unwrap().run.as_ref().unwrap();
        assert_eq!(run.step, 1);
        assert!(
            matches!(&run.outcome, Some(Outcome::Failed(why)) if *why == fill(t.task_lost, &[&t.agent])),
            "{:?}",
            run.outcome
        );
    }
}
