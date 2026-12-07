//! The agent, in the panel of the assistant: what it does, step by step;
//! the commands it asks to run; the files it changed, to keep or undo.

use crate::ai::{Context, Turn};
use crate::ai_edit::{Row, diff_rows, paint_rows};
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Frame, Layout, Margin, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use vyron_agent::{Act, Approval, Change, Outcome, Task, Update};
use vyron_ai::Role;
use vyron_core::Strings;
use vyron_core::i18n::fill;

/// A step, as shown.
pub(crate) enum Step {
    /// What the model said it does.
    Said(String),
    /// An action, what came of it, and whether that is shown.
    Act(Act, Option<(bool, String)>, bool),
}

/// What became of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fate {
    /// Waiting for the person.
    Open,
    /// Kept.
    Kept,
    /// Undone.
    Undone,
    /// Could not be undone: why.
    Failed(String),
}

/// A file the agent changed.
pub(crate) struct FileChange {
    change: Change,
    added: usize,
    removed: usize,
    /// The agent made it, deleted it.
    made: bool,
    deleted: bool,
    fate: Fate,
    rows: Vec<Row>,
    /// Its lines are shown.
    open: bool,
}

/// A task of the agent: under way, or done.
pub(crate) struct Run {
    /// The steps, as they come.
    pub steps: Vec<Step>,
    /// What the model thinks at the step under way.
    pub thinking: String,
    /// The step under way, and the most.
    pub step: usize,
    most: usize,
    /// The command that waits for the person.
    pub pending: Option<String>,
    answers: mpsc::Sender<Approval>,
    updates: mpsc::Receiver<Update>,
    cancel: Arc<AtomicBool>,
    /// How it ended.
    pub outcome: Option<Outcome>,
    /// The files changed, once it ended.
    pub files: Vec<FileChange>,
    root: PathBuf,
}

/// The most characters of Project Memory told to the model.
pub(crate) const MEMORY_BUDGET: usize = 6000;

impl Run {
    /// Still at work.
    pub(crate) fn running(&self) -> bool {
        self.outcome.is_none()
    }

    /// Asks it to stop; it ends at the next moment it can.
    pub(crate) fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What a click in a task asks for.
pub(crate) enum Asked {
    /// Open a file.
    Open(PathBuf),
    /// Files changed on the disk: their documents follow.
    Reload(Vec<PathBuf>),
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
        let Some(root) = self.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.assistant.error = Some(t.agent_no_folder.to_owned());
            return;
        };
        let Some(mut provider) = self.ready_provider() else {
            return;
        };
        // The agent reads the files: they are as the editor shows them.
        self.save_all();
        // What was said before, for a task that goes on from it.
        let mut before = String::new();
        for turn in self.assistant.turns.iter().rev().take(6).rev() {
            if turn.text.trim().is_empty() {
                continue;
            }
            let who = if turn.role == Role::User {
                "Person"
            } else {
                "You"
            };
            let text: String = turn.text.chars().take(1500).collect();
            before.push_str(&format!("{who}: {text}\n\n"));
        }
        // What the team wrote down to keep in mind (Project Memory).
        let mut extra = self.memory.memory.brief(MEMORY_BUDGET);
        if !extra.is_empty() {
            extra.push('\n');
        }
        // What the team asks of AI tools in this project.
        if let Some(rules) = self.project_rules() {
            extra.push_str(&rules.text);
            extra.push_str("\n\n");
        }
        if !before.is_empty() {
            extra.push_str("Earlier in this conversation:\n");
            extra.push_str(&before);
        }
        if let Some(c) = &context {
            extra.push_str(&format!(
                "Open in the editor, {}:\n```{}\n{}\n```\n{}",
                c.label,
                c.language,
                c.text,
                c.caret.as_deref().unwrap_or_default()
            ));
        }
        for m in &mentions {
            extra.push_str("Named in the task, ");
            extra.push_str(&m.block());
        }
        let mut turn = Turn::new(Role::User, request.clone(), context);
        turn.mentions = mentions;
        self.assistant.turns.push(turn);
        let level = provider.level;
        let most = vyron_agent::steps_for(level);
        let (answer, answers) = mpsc::channel();
        let (sender, updates) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let repaint = self.repaint.clone();
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.model = provider.model.clone();
        turn.run = Some(Box::new(Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 0,
            most,
            pending: None,
            answers: answer,
            updates,
            cancel,
            outcome: None,
            files: Vec::new(),
            root: root.clone(),
        }));
        self.assistant.turns.push(turn);
        let task_root = root;
        let language = t.agent_language.to_owned();
        let budget = self.context_limit();
        let exclude = self.settings.files.exclude.clone();
        let no_model = fill(
            t.ai_no_model,
            &[&crate::ai::provider_name(provider.entry, t)],
        );
        let _ = std::thread::Builder::new()
            .name("vyron-agent".into())
            .spawn(move || {
                let send = |u: Update| {
                    let _ = sender.send(u);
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
                            send(Update::End(Outcome::Failed(no_model), Vec::new()));
                            return;
                        }
                    }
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
                };
                vyron_agent::run(task, &stop, &answers, send);
            });
    }

    /// Takes what came of the task under way.
    pub(crate) fn agent_poll(&mut self) {
        let Some(turn) = self.assistant.turns.last_mut() else {
            return;
        };
        let Some(run) = turn.run.as_deref_mut() else {
            return;
        };
        let mut changed = Vec::new();
        while let Ok(update) = run.updates.try_recv() {
            match update {
                Update::Step(n) => {
                    run.step = n;
                    run.thinking.clear();
                }
                Update::Thinking(piece) => run.thinking.push_str(&piece),
                Update::Said(text) => run.steps.push(Step::Said(text)),
                Update::Act(act) => run.steps.push(Step::Act(act, None, false)),
                Update::Result(ok, text) => {
                    if let Some(Step::Act(_, result, _)) = run.steps.last_mut() {
                        *result = Some((ok, text));
                    }
                }
                Update::Approve(command) => run.pending = Some(command),
                Update::Changed(path) => changed.push(path),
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
    }

    /// The documents of files changed on the disk follow them.
    fn follow_disk(&mut self, paths: &[PathBuf]) {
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

/// Whether two paths are the same file.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || match (a.canonicalize(), b.canonicalize()) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        }
}

/// A change, with its lines.
fn file_change(root: &Path, change: Change) -> FileChange {
    let before = change.before_text().unwrap_or_default();
    let full = root.join(&change.path);
    let now = std::fs::read(&full)
        .ok()
        .map(|b| vyron_filesystem::text::decode(&b).map_or_else(|_| String::new(), |d| d.text));
    let after = now.clone().unwrap_or_default();
    let (added, removed) = vyron_agent::counts(&before, &after);
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    FileChange {
        made: change.before.is_none(),
        deleted: now.is_none(),
        added,
        removed,
        fate: Fate::Open,
        rows: diff_rows(&old, &new),
        open: false,
        change,
    }
}

/// An action, for the person.
fn act_text(act: &Act, t: &Strings) -> (&'static str, String) {
    match act {
        Act::List(p) => (icons::FOLDER, fill(t.agent_list, &[p])),
        Act::Read(p, None) => (icons::EYE, fill(t.agent_read, &[p])),
        Act::Read(p, Some((a, b))) => {
            let end = if *b == 0 {
                "…".to_owned()
            } else {
                b.to_string()
            };
            (icons::EYE, fill(t.agent_read_lines, &[p, a, &end]))
        }
        Act::Search(q) => (icons::SEARCH, fill(t.agent_search, &[q])),
        Act::Edit(p) => (icons::EDIT, fill(t.agent_edit, &[p])),
        Act::Write(p, true) => (icons::NEW_FILE, fill(t.agent_create, &[p])),
        Act::Write(p, false) => (icons::EDIT, fill(t.agent_write, &[p])),
        Act::Delete(p) => (icons::TRASH, fill(t.agent_delete, &[p])),
        Act::Run(c) => (icons::TERMINAL, fill(t.agent_run, &[c])),
    }
}

/// A line that shows or hides what is under it: never wider than the
/// panel.
fn fold(ui: &mut Ui, open: &mut bool, text: &str, color: egui::Color32, strike: bool) {
    let chevron = if *open {
        icons::CHEVRON_DOWN
    } else {
        icons::CHEVRON_RIGHT
    };
    let mut label = RichText::new(format!("{chevron}  {text}"))
        .size(12.0)
        .color(color);
    if strike {
        label = label.strikethrough();
    }
    if ui
        .add(egui::Button::new(label).frame(false).truncate())
        .clicked()
    {
        *open = !*open;
    }
}

/// The steps of a task, and the command that waits.
pub(crate) fn steps(ui: &mut Ui, run: &mut Run, index: usize, t: &Strings, colors: &Palette) {
    for (i, step) in run.steps.iter_mut().enumerate() {
        match step {
            Step::Said(text) => {
                ui.add(
                    egui::Label::new(RichText::new(text.as_str()).color(colors.text).size(13.0))
                        .wrap(),
                );
            }
            Step::Act(act, result, open) => {
                let (icon, text) = act_text(act, t);
                let text = format!("{icon}  {text}");
                let Some((ok, out)) = result else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add(
                            egui::Label::new(
                                RichText::new(text).size(12.0).color(colors.text_muted),
                            )
                            .truncate(),
                        );
                    });
                    continue;
                };
                let (mark, color) = if *ok {
                    (icons::CHECK, colors.success)
                } else {
                    (icons::WARNING, colors.error)
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new(mark).size(12.0).color(color));
                    fold(ui, open, &text, colors.text_muted, false);
                });
                if *open {
                    ScrollArea::vertical()
                        .id_salt(("vyron-agent-out", index, i))
                        .max_height(220.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(out.as_str())
                                        .monospace()
                                        .size(11.5)
                                        .color(colors.text_muted),
                                )
                                .wrap(),
                            );
                        });
                }
            }
        }
    }
    if let Some(command) = run.pending.clone() {
        let mut answer = None;
        Frame::new()
            .fill(mix(colors.surface, colors.warning, 0.12))
            .corner_radius(8.0)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(t.agent_approve).color(colors.text));
                Frame::new()
                    .fill(colors.surface_alt)
                    .corner_radius(6.0)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(&command).monospace()).wrap());
                    });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(
                            RichText::new(format!("{}  {}", icons::CHECK, t.agent_allow)).strong(),
                        )
                        .clicked()
                    {
                        answer = Some(Approval::Once);
                    }
                    if ui.button(t.agent_allow_all).clicked() {
                        answer = Some(Approval::Always);
                    }
                    if ui.button(t.agent_refuse).clicked() {
                        answer = Some(Approval::Refused);
                    }
                });
            });
        if let Some(a) = answer {
            let _ = run.answers.send(a);
            run.pending = None;
        }
    } else if run.running() {
        ui.horizontal(|ui| {
            ui.spinner();
            let mut text = fill(t.agent_step, &[&run.step.max(1), &run.most]);
            if !run.thinking.is_empty() {
                text = format!("{text} · {}", t.ai_thinking);
            }
            ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
        });
    }
}

/// How a task ended, and the files it changed: to keep or undo.
pub(crate) fn review(
    ui: &mut Ui,
    run: &mut Run,
    index: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let outcome = run.outcome.clone()?;
    let mut asked = None;
    match &outcome {
        Outcome::Done(_) => {}
        Outcome::Stopped => {
            ui.label(RichText::new(t.agent_stopped).color(colors.text_muted));
        }
        Outcome::OutOfSteps => {
            ui.label(RichText::new(t.agent_out_of_steps).color(colors.text_muted));
        }
        Outcome::Failed(e) => {
            ui.label(
                RichText::new(format!("{}  {}", icons::ERROR, fill(t.agent_failed, &[e])))
                    .color(colors.error),
            );
        }
    }
    if run.files.is_empty() {
        return None;
    }
    let root = run.root.clone();
    let open = run.files.iter().any(|f| f.fate == Fate::Open);
    let mut undo = Vec::new();
    let mut keep_all = false;
    Frame::new()
        .fill(colors.surface_alt)
        .corner_radius(8.0)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(fill(t.agent_changes, &[&run.files.len()]))
                    .strong()
                    .size(12.5),
            );
            if open {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(format!("{}  {}", icons::CHECK, t.agent_keep))
                        .clicked()
                    {
                        keep_all = true;
                    }
                    if ui
                        .button(format!("{}  {}", icons::DISCARD, t.agent_revert_all))
                        .clicked()
                    {
                        undo = (0..run.files.len()).collect();
                    }
                });
            }
            for (i, f) in run.files.iter_mut().enumerate() {
                let mut name = format!("{}  +{} −{}", f.change.path, f.added, f.removed);
                if f.made {
                    name = format!("{name}  · {}", t.agent_new);
                } else if f.deleted {
                    name = format!("{name}  · {}", t.agent_deleted);
                }
                let color = match f.fate {
                    Fate::Undone => colors.text_muted,
                    _ => colors.text,
                };
                let undone = f.fate == Fate::Undone;
                ui.horizontal(|ui| {
                    // The buttons first, from the right: the name takes
                    // what is left.
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        match &f.fate {
                            Fate::Open => {
                                if crate::chrome::icon_button(
                                    ui,
                                    icons::DISCARD,
                                    t.agent_revert,
                                    20.0,
                                    false,
                                    colors,
                                )
                                .on_hover_text(t.agent_revert)
                                .clicked()
                                {
                                    undo.push(i);
                                }
                            }
                            Fate::Undone => {
                                ui.label(
                                    RichText::new(t.agent_reverted)
                                        .size(11.0)
                                        .color(colors.text_muted),
                                );
                            }
                            Fate::Failed(e) => {
                                ui.label(RichText::new(icons::WARNING).color(colors.error))
                                    .on_hover_text(e.as_str());
                            }
                            Fate::Kept => {}
                        }
                        if !f.deleted
                            && !undone
                            && crate::chrome::icon_button(
                                ui,
                                icons::LINK,
                                t.agent_open,
                                20.0,
                                false,
                                colors,
                            )
                            .on_hover_text(t.agent_open)
                            .clicked()
                        {
                            asked = Some(Asked::Open(root.join(&f.change.path)));
                        }
                        ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                            fold(ui, &mut f.open, &name, color, undone);
                        });
                    });
                });
                if f.open {
                    let tall = (f.rows.len() as f32 * 18.0).min(260.0);
                    ScrollArea::both()
                        .id_salt(("vyron-agent-diff", index, i))
                        .max_height(260.0)
                        .min_scrolled_height(tall)
                        .auto_shrink([false, true])
                        .show(ui, |ui| paint_rows(ui, &f.rows, true, colors));
                }
            }
            if !open && run.files.iter().all(|f| f.fate == Fate::Kept) {
                ui.label(
                    RichText::new(format!("{}  {}", icons::CHECK, t.agent_kept))
                        .size(11.5)
                        .color(colors.success),
                );
            }
        });
    if keep_all {
        for f in &mut run.files {
            if f.fate == Fate::Open {
                f.fate = Fate::Kept;
            }
        }
    }
    if !undo.is_empty() {
        let mut paths = Vec::new();
        // The last changes first: a file made then changed goes back to
        // nothing.
        for i in undo.into_iter().rev() {
            let f = &mut run.files[i];
            if f.fate != Fate::Open {
                continue;
            }
            f.fate = match vyron_agent::revert(&root, &f.change) {
                Ok(()) => Fate::Undone,
                Err(e) => Fate::Failed(e.to_string()),
            };
            paths.push(root.join(&f.change.path));
        }
        asked = Some(Asked::Reload(paths));
    }
    asked
}
