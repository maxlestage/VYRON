//! The agent, in the panel of the assistant: what it does, step by step;
//! the commands it asks to run; the files it changed, to keep or undo.

use crate::ai::{Context, Turn};
use crate::workbench::Workbench;
use std::path::PathBuf;
use std::sync::mpsc;
use vyron_agent::{Outcome, Permit, Task, Update};
use vyron_ai::Role;
use vyron_core::i18n::fill;
use vyron_panel::task::{Ended, Task as Work};
pub use vyron_panels::agent::*;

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

impl Workbench {
    /// Gives the agent a task: the question being written.
    pub(crate) fn start_agent(
        &mut self,
        request: String,
        context: Option<Context>,
        mentions: Vec<Context>,
    ) {
        let t = self.strings();
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.ai.assistant.error = Some(t.agent_no_folder.to_owned());
            return;
        };
        let Some(mut provider) = self.ready_provider() else {
            return;
        };
        // The agent reads the files: they are as the editor shows them.
        self.save_all();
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
        for turn in self.ai.assistant.turns.iter().rev().take(6).rev() {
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
        let mut extra = self.team_context(&focus, &mut known);
        if !before.is_empty() {
            extra.push_str("Earlier in this conversation:\n");
            extra.push_str(&before);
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
        let level = provider.level;
        let most = vyron_agent::steps_for(level);
        let (answer, answers) = mpsc::channel();
        // The language servers answer the agent through the editor.
        let (lookup, asks) = vyron_agent::lookup::Lookup::new(LOOKUP_WITHIN);
        self.ai.agent_asks.clear();
        let task_root = root.clone();
        let language = t.agent_language.to_owned();
        let budget = self.context_limit();
        let exclude = self.config.settings.files.exclude.clone();
        // Search by meaning, with the model of embeddings chosen.
        let semantic = self.embeddings_provider().map(|model| {
            let file = self.embeddings_file(&task_root, &model);
            vyron_agent::semantic::Semantic::new(model, file)
        });
        let sources = self.fact_sources(&task_root);
        let review = self.config.settings.ai.agent_review;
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
        let updates = Work::spawn("vyron-agent", &self.repaint, move |w| {
            let send = |u: Update| w.send(u);
            if !vyron_ai::choose_model(&mut provider) {
                send(Update::End(Outcome::Failed(no_model), Vec::new()));
                return;
            }
            let task = Task {
                provider,
                root: task_root,
                request,
                context: (!extra.is_empty()).then_some(extra),
                language,
                steps: most,
                budget,
                exclude,
                lookup: Some(lookup),
                semantic,
                sources,
                review,
                commands,
                memory,
            };
            vyron_agent::run(task, w.stop_flag(), &answers, send);
        });
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.model = model;
        turn.private = private_read;
        turn.run = Some(Box::new(Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 0,
            most,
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
            waits: false,
        }));
        self.add_turn(turn);
    }

    /// Adds a turn to the conversation, said in the project open now.
    pub(crate) fn add_turn(&mut self, mut turn: Turn) {
        turn.project = self.open_root();
        self.ai.assistant.turns.push(turn);
    }

    /// What the team wrote down for whoever works in this project, an agent
    /// too: what to keep in mind (Project Memory), about the files worked on
    /// and what is asked first, and the rules for the AI tools. The secrets
    /// of these are `known` from then on.
    pub(crate) fn team_context(
        &mut self,
        focus: &vyron_understand::memory::Focus,
        known: &mut vyron_security::veil::Known,
    ) -> String {
        let memory = &self.understand.memory.memory;
        let mut text = memory.brief_for(MEMORY_BUDGET, focus);
        if !text.is_empty() {
            text.push('\n');
        }
        if let Some(rules) = self.project_rules() {
            known.merge(&rules.known);
            text.push_str(&rules.text);
            text.push_str("\n\n");
        }
        text
    }

    /// Another folder was opened, or this one is not trusted any more: the
    /// agent at work starts nothing more in the one it works in. It ends its
    /// task, and says what is left to run.
    pub(crate) fn agent_follow_trust(&mut self) {
        let at_work = |run: &&Run| run.outcome.is_none() && run.permit.may_run();
        let Some(root) = self.agent_run().filter(at_work).map(|r| r.root.clone()) else {
            return;
        };
        let open = self.explorer.tree.as_ref().map(|t| t.root());
        if open == Some(root.as_path()) && !self.is_held(&root) {
            return;
        }
        let last = self.ai.assistant.turns.last_mut();
        if let Some(run) = last.and_then(|t| t.run.as_deref_mut()) {
            run.permit.withdraw();
            // Nothing is left to allow.
            if matches!(run.pending, Some(Ask::Command(_))) {
                run.pending = None;
            }
        }
    }

    /// The task of the agent under way, or the last one.
    fn agent_run(&self) -> Option<&Run> {
        self.ai.assistant.turns.last()?.run.as_deref()
    }

    /// Takes what came of the task under way.
    pub(crate) fn agent_poll(&mut self) {
        self.agent_follow_trust();
        let t = self.strings();
        let lost = fill(t.task_lost, &[&t.agent]);
        let Some(turn) = self.ai.assistant.turns.last_mut() else {
            return;
        };
        let Some(run) = turn.run.as_deref_mut() else {
            return;
        };
        let mut changed = Vec::new();
        let asks: Vec<_> = run
            .lookups
            .as_ref()
            .map(|a| a.try_iter().collect())
            .unwrap_or_default();
        let mut updates = run.updates.items();
        let ended = run.updates.poll();
        if ended.is_some() {
            // What it said just before it ended.
            updates.extend(run.updates.items());
        }
        // A task whose work stopped before its end ends, saying so: it
        // does not stay at work for ever.
        if ended == Some(Ended::Lost) && !updates.iter().any(|u| matches!(u, Update::End(..))) {
            updates.push(Update::End(Outcome::Failed(lost), Vec::new()));
        }
        for update in updates {
            match update {
                Update::Step(n) => {
                    run.step = n;
                    run.thinking.clear();
                }
                Update::Thinking(piece) => run.thinking.push_str(&piece),
                Update::Said(text) => run.steps.push(Step::Said(text)),
                Update::Act(act) => {
                    // Read, with the person's yes: what it says next may
                    // have its lines.
                    if let vyron_agent::Act::Read(path, _) = &act {
                        let path = run.root.join(path);
                        if crate::ai_private::is_private(&path) && !turn.private.contains(&path) {
                            turn.private.push(path);
                        }
                    }
                    run.steps.push(Step::Act(act, None, false));
                }
                Update::Result(ok, text) => {
                    if let Some(Step::Act(_, result, _)) = run.steps.last_mut() {
                        *result = Some((ok, text));
                    }
                }
                Update::Held(why) => run.steps.push(Step::Held(why)),
                Update::Approve(command) if run.permit.may_run() => {
                    run.pending = Some(vyron_panels::agent::Ask::Command(command));
                }
                // Asked while the folder was left: it is refused already.
                Update::Approve(_) => {}
                Update::ApproveFile(path) => {
                    run.pending = Some(vyron_panels::agent::Ask::File(path));
                }
                Update::ApproveRead(path) => {
                    run.pending = Some(vyron_panels::agent::Ask::Read(path));
                }
                Update::Changed(path) => {
                    if !run.touched.contains(&path) {
                        run.touched.push(path.clone());
                    }
                    changed.push(path);
                }
                Update::Tested(tests) => run.tests.push(*tests),
                Update::Usage(i, o) => {
                    let (a, b, _) = turn.usage.unwrap_or_default();
                    turn.usage = Some((a + i, b + o, false));
                }
                Update::End(outcome, changes) => {
                    run.pending = None;
                    run.thinking.clear();
                    if let Outcome::Done(summary) = &outcome {
                        turn.text = summary.clone();
                    }
                    run.files = changes
                        .into_iter()
                        .map(|c| file_change(&run.root, c))
                        .collect();
                    run.outcome = Some(outcome);
                    break;
                }
            }
        }
        if !changed.is_empty() {
            self.follow_disk(&changed);
        }
        for (ask, reply) in asks {
            self.lsp_agent_ask(ask, reply);
        }
    }

    /// The documents of files changed on the disk follow them.
    pub(crate) fn follow_disk(&mut self, paths: &[PathBuf]) {
        for path in paths {
            let found = self
                .docs
                .iter()
                .position(|d| d.path.as_deref().is_some_and(|p| same_file(p, path)));
            if let Some(i) = found
                && !self.docs[i].is_dirty()
                && path.exists()
            {
                self.reload_document(i);
            }
        }
        self.git_refresh();
        self.refresh_explorer();
    }

    /// Does what a click in a task asked.
    pub(crate) fn agent_asked(&mut self, asked: Asked) {
        match asked {
            Asked::Open(path) => self.open_path(path),
            Asked::Reload(paths) => self.follow_disk(&paths),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_whose_work_stops_unexpectedly_ends_saying_so() {
        let mut wb = Workbench::new(crate::Options::default());
        let (answers, _approvals) = mpsc::channel();
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.run = Some(Box::new(Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 0,
            most: 10,
            pending: None,
            touched: Vec::new(),
            answers,
            updates: Work::spawn("vyron-test-lost-agent", &Default::default(), |w| {
                w.send(Update::Step(1));
                panic!("a bug in the task")
            }),
            outcome: None,
            files: Vec::new(),
            root: std::env::temp_dir(),
            lookups: None,
            permit: Permit::new(true),
            tests: Vec::new(),
            waits: false,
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
