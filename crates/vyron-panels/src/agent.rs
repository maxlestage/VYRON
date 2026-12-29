//! The agent, in the panel of the assistant: what it does, step by step;
//! the commands it asks to run; the files it changed, to keep or undo.

use crate::changes::{self, How, Kept, May, Rules, Want};
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use vyron_agent::claims::{Claim, Queue};
use vyron_agent::servers::Problem;
use vyron_agent::verdict::Verdict;
use vyron_agent::{Act, Approval, Budget, Copying, Handed, Held, Limit, Outcome};
use vyron_agent::{Permit, Specialty, Spent, Update, Why};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::process::Who;
use vyron_filesystem::Changes;
use vyron_filesystem::PathFilter;
use vyron_filesystem::copies::Keeper;
use vyron_journal::Scribe;
use vyron_panel::icons;
use vyron_panel::kept::why_text;
use vyron_panel::look::{Palette, mix};
use vyron_panel::task::Task;
use vyron_understand::test_radar::{Outcome as TestOutcome, Run as TestRun};

use crate::brought::{self, InCopy};
pub use crate::changes::{Asked, Fate, FileChange, file_change};
use crate::copying;
use crate::mission;
use crate::noted;
use crate::writing::{self, Writing};

/// A step, as shown.
pub enum Step {
    /// What the model said it does.
    Said(String),
    /// An action, what came of it, and whether that is shown.
    Act(Act, Option<(bool, String)>, bool),
    /// Nothing runs, and why.
    Held(Held),
    /// The commands of the copy run on this computer, and not in a container
    /// made for it: why.
    NoTwin(String),
    /// A command allowed for good runs: what it may lose has no copy.
    NotCopied(Copying),
    /// A server of tools starts: how many it gives, or why it gives none.
    Server(String, Option<Result<usize, Problem>>),
    /// An agent of a mission that has several starts.
    Turn(Specialty),
    /// It gave its work back: what it says, and what VYRON saw of it.
    Handed(Box<Handed>),
}

impl Step {
    /// What came of the last action goes under it. Not when it has its own
    /// already: this one was refused before it was shown.
    pub fn result(steps: &mut [Step], ok: bool, text: String) {
        let last = steps.iter_mut().rev().find_map(|s| match s {
            Step::Act(_, result, _) => Some(result),
            _ => None,
        });
        if let Some(result @ None) = last {
            *result = Some((ok, text));
        }
    }

    /// The mission is over, and what the last agent said is its answer: it is
    /// not said twice.
    pub fn answered(steps: &mut [Step], answer: &str) {
        if let Some(Step::Handed(handed)) = steps.last_mut()
            && handed.said == answer
        {
            handed.said.clear();
        }
    }

    /// What came of the server of this name.
    pub fn served(steps: &mut [Step], name: &str, came: Result<usize, Problem>) {
        let mut waiting = steps.iter_mut().filter_map(|s| match s {
            Step::Server(server, result @ None) if server == name => Some(result),
            _ => None,
        });
        if let Some(result) = waiting.next() {
            *result = Some(came);
        }
    }
}

/// What the agent asks the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// To run this command, and what is copied before it.
    Command(String, Copying),
    /// To use a tool of a server of the person.
    Tool {
        /// The name of the server.
        server: String,
        /// That of the tool.
        tool: String,
        /// What it is given, to be shown.
        arguments: String,
        /// What is copied before.
        copies: Copying,
    },
    /// To change this file, which runs code (its path in the project).
    File(String),
    /// To read this private file and send it to the model.
    Read(String),
    /// To change or delete this file: it is private, or it has no copy.
    Touch {
        /// Its path in the project.
        path: String,
        /// Whether it is deleted.
        delete: bool,
        /// Why it is asked.
        why: Why,
    },
    /// To spend as much again: a limit is reached.
    More(Limit),
}

/// A task of the agent: under way, or done.
pub struct Run {
    /// The steps, as they come.
    pub steps: Vec<Step>,
    /// What the model thinks at the step under way.
    pub thinking: String,
    /// The step under way.
    pub step: usize,
    /// What it may spend.
    pub budget: Budget,
    /// What it spent so far.
    pub spent: Spent,
    /// What waits for the person: a command, or a file that runs code.
    pub pending: Option<Ask>,
    /// The files the agent changed so far, in the order of their first
    /// change: shown when it asks to run a command.
    pub touched: Vec<PathBuf>,
    /// Where the person's yes or no to a command goes.
    pub answers: mpsc::Sender<Approval>,
    /// The work: what the agent says as it works. Forgetting it stops the
    /// task.
    pub updates: Task<(), News>,
    /// How it ended.
    pub outcome: Option<Outcome>,
    /// The files changed, once it ended.
    pub files: Vec<FileChange>,
    /// The folder of the project it works in.
    pub root: PathBuf,
    /// What it asks the language servers, waiting for them.
    pub lookups: Option<vyron_agent::lookup::Asks>,
    /// Its leave to run what the project holds: the window takes it back when
    /// the folder is left.
    pub permit: Permit,
    /// The runs of the tests, in their order: the proof of the work.
    pub tests: Vec<vyron_understand::test_radar::Run>,
    /// What VYRON says of the work, once it ended.
    pub verdict: Option<Verdict>,
    /// Whether its changes can be written, or undone, now. Set before each
    /// drawing.
    pub may: May,
    /// The files the settings of the person keep from being changed. Set
    /// before each drawing.
    pub read_only: Option<PathFilter>,
    /// Where a file is copied before it is changed, deleted or put back.
    pub copies: Keeper,
    /// Where the versions of the files are kept, when the person wants it.
    pub history: Option<PathBuf>,
    /// Whom the command under way waits for.
    pub turn_after: Option<Who>,
    /// The files being written or put back, in the background.
    pub writing: Option<Writing>,
    /// The copy of the project it works in, when it does.
    pub copy: Option<InCopy>,
    /// Its commands run in the development container of the project, or in
    /// the one made for its copy.
    pub elsewhere: bool,
    /// What the agent is there for: the first one, when there are several.
    pub specialty: Specialty,
    /// Those that go on after it, in their order.
    pub then: Vec<Specialty>,
    /// The one at work now.
    pub now: Specialty,
    /// What writes the journal of this task.
    pub scribe: Scribe,
    /// It may write and run by itself.
    pub acts: bool,
    /// What it waits for, of another agent.
    pub queued: Option<Queue>,
    /// Its part among the agents of the project, until nothing of it waits
    /// for the person: see [`Run::let_go`].
    pub claim: Option<Claim>,
}

/// What comes from the work.
pub enum News {
    /// As the agent tells it.
    Told(Update),
    /// The end, with the files it changed, ready to be read: the lines of
    /// large ones take a while, that the window does not spend.
    Over(Outcome, Vec<FileChange>),
}

impl News {
    /// The news of a mission in `root`: `kept` is what keeps the files that
    /// the changes it proposes would replace.
    pub fn of(update: Update, root: &Path, kept: Kept) -> News {
        match update {
            Update::End(outcome, changes) => {
                // What is written already was asked about before.
                let waits = changes.iter().any(|c| c.proposed.is_some());
                let files = match waits {
                    true => changes::proposals(root, changes, kept),
                    false => changes.into_iter().map(|c| file_change(root, c)).collect(),
                };
                News::Over(outcome, files)
            }
            update => News::Told(update),
        }
    }
}

/// The most characters of Project Memory told to the model.
pub const MEMORY_BUDGET: usize = 6000;

impl Run {
    /// Writes the pieces accepted of every change proposed, in the
    /// background: [`Run::settle`] says when it is done.
    pub fn write_accepted(&mut self, ctx: &egui::Context) {
        self.ask(&Want::Write, ctx);
    }

    /// Does what a click in the changes asks.
    fn ask(&mut self, want: &Want, ctx: &egui::Context) {
        let on_the_disk = matches!(want, Want::Write | Want::Undo(_) | Want::Anyway(_));
        if on_the_disk && self.may != May::Yes {
            return;
        }
        let rules = Rules {
            shown: usize::MAX,
            typing: &|_| false,
            history: self.history.as_deref(),
            over: true,
            read_only: self.read_only.clone(),
        };
        let changes = (self.root.as_path(), self.files.as_mut_slice());
        let kept = (&self.copies, &self.scribe);
        writing::ask(&mut self.writing, changes, want, &rules, kept, ctx);
    }

    /// Takes what came of the files being written. Once it is over, what was
    /// written. `lost` is said of the ones nothing came of.
    pub fn settle(&mut self, lost: &str) -> Option<Vec<Changes>> {
        let writing = self.writing.as_mut()?;
        let written = writing.poll(&mut self.files, lost)?;
        self.writing = None;
        self.copies.rest();
        Some(written)
    }

    /// How many files were not written, or not put back, as the person asked
    /// the last time.
    pub fn missed(&self) -> usize {
        self.files.iter().filter(|f| f.not_done()).count()
    }

    /// How many of its files would be lost with it: proposed, or accepted and
    /// not written yet.
    pub fn at_stake(&self) -> usize {
        self.files.iter().filter(|f| f.at_stake()).count()
    }

    /// Refuses every change proposed: nothing is written.
    pub fn refuse_all(&mut self) {
        noted::decided(&self.scribe, &mut self.files, changes::refuse_all);
    }

    /// Leaves to the other agents the files nothing waits for any more: those
    /// written, or refused.
    pub fn let_go(&mut self) {
        if self.running() || self.writing.is_some() {
            return;
        }
        if let Some(claim) = &self.claim {
            let kept = self.files.iter().filter(|f| f.at_stake());
            claim.over(kept.map(|f| f.path()));
        }
        if self.at_stake() == 0 {
            self.claim = None;
        }
    }

    /// Still at work.
    pub fn running(&self) -> bool {
        self.outcome.is_none()
    }

    /// Asks it to stop; it ends at the next moment it can.
    pub fn stop(&self) {
        self.updates.stop();
    }
}

/// Whether two paths are the same file.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || match (a.canonicalize(), b.canonicalize()) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        }
}

/// An action, for the person.
pub fn act_text(act: &Act, t: &Strings) -> (&'static str, String) {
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
        Act::Symbols(q) => (icons::OUTLINE, fill(t.agent_symbols, &[q])),
        Act::Definition(n) => (icons::OUTLINE, fill(t.agent_definition, &[n])),
        Act::References(n) => (icons::SEARCH, fill(t.agent_references, &[n])),
        Act::Uses(n) => (icons::GRAPH, fill(t.agent_uses, &[n])),
        Act::Semantic(q) => (icons::SEARCH, fill(t.agent_semantic, &[q])),
        Act::Project(tool, p) if tool == "changes" => (
            icons::SEARCH,
            match p.is_empty() {
                true => t.agent_read_changes_all.to_owned(),
                false => fill(t.agent_read_changes, &[p]),
            },
        ),
        Act::Project(tool, p) if p.is_empty() => {
            (icons::SEARCH, fill(t.agent_project_all, &[tool]))
        }
        Act::Project(tool, p) => (icons::SEARCH, fill(t.agent_project, &[tool, p])),
        Act::Edit(p) => (icons::EDIT, fill(t.agent_edit, &[p])),
        Act::Write(p, true) => (icons::NEW_FILE, fill(t.agent_create, &[p])),
        Act::Write(p, false) => (icons::EDIT, fill(t.agent_write, &[p])),
        Act::Delete(p) => (icons::TRASH, fill(t.agent_delete, &[p])),
        Act::Run(c) => (icons::TERMINAL, fill(t.agent_run, &[c])),
        Act::Test(c) => (icons::BEAKER, fill(t.agent_test, &[c])),
        Act::Measure(c) => (icons::TERMINAL, fill(t.agent_measure, &[c])),
        Act::Server(server, tool) => (icons::PLUG, fill(t.ts_uses, &[tool, server])),
    }
}

/// A line that shows or hides what is under it: never wider than the
/// panel.
pub fn fold(ui: &mut Ui, open: &mut bool, text: &str, color: egui::Color32, strike: bool) {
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

/// What an agent gave back to the next one.
fn gave(ui: &mut Ui, handed: &Handed, t: &Strings, colors: &Palette) {
    let line = |ui: &mut Ui, text: String, color, size| {
        ui.add(egui::Label::new(RichText::new(text).size(size).color(color)).wrap());
    };
    let said = handed.said.trim();
    if !said.is_empty() {
        line(ui, said.to_owned(), colors.text, 13.0);
    }
    for seen in handed
        .given
        .iter()
        .flat_map(|g| crate::verdict::of_its_work(g, t))
    {
        line(ui, format!("• {seen}"), colors.text_muted, 12.0);
    }
    if handed.again {
        let text = format!("{}  {}", icons::WARNING, t.agent_again);
        line(ui, text, colors.warning, 12.0);
    }
}

/// The steps of a task, and the command that waits.
pub fn steps(ui: &mut Ui, run: &mut Run, index: usize, t: &Strings, colors: &Palette) {
    // Its last action, cut short, has no result: nothing turns any more.
    let over = run.outcome.is_some();
    if let Some(copy) = &mut run.copy {
        copy.top(ui, index, t, colors);
    }
    for (i, step) in run.steps.iter_mut().enumerate() {
        match step {
            Step::Said(text) => {
                ui.add(
                    egui::Label::new(RichText::new(text.as_str()).color(colors.text).size(13.0))
                        .wrap(),
                );
            }
            Step::Held(why) => {
                let text = match why {
                    Held::NotTrusted => t.agent_held,
                    Held::Withdrawn => t.agent_left,
                };
                let text = format!("{}  {text}", icons::SHIELD);
                ui.add(
                    egui::Label::new(RichText::new(text).color(colors.warning).size(13.0)).wrap(),
                );
            }
            Step::NoTwin(why) => {
                let text = fill(t.agent_no_twin, &[why]);
                ui.add(
                    egui::Label::new(RichText::new(text).color(colors.warning).size(13.0)).wrap(),
                );
            }
            Step::NotCopied(copies) => {
                copying::not_copied(ui, copies, colors.text_muted, t);
            }
            Step::Server(name, came) => server(ui, name, came.as_ref(), over, t, colors),
            Step::Turn(who) => {
                ui.add_space(4.0);
                let name = mission::agent(*who, t).0;
                let text = format!("{}  {name}", icons::ROCKET);
                ui.label(RichText::new(text).size(12.5).strong().color(colors.accent));
            }
            Step::Handed(handed) => gave(ui, handed, t, colors),
            Step::Act(act, result, open) => {
                let (icon, text) = act_text(act, t);
                let mut text = format!("{icon}  {text}");
                let Some((ok, out)) = result else {
                    // First: the command may not fit in the line.
                    if let Some(who) = run.turn_after.filter(|_| !over) {
                        let waits = fill(t.agent_waits, &[&who.title(t)]);
                        text = format!("{waits} · {text}");
                    }
                    ui.horizontal(|ui| {
                        if over {
                            let mark = RichText::new(icons::STOP).size(12.0);
                            ui.label(mark.color(colors.text_muted));
                        } else {
                            vyron_panel::spinner::spinner(ui);
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(text).size(12.0).color(colors.text_muted),
                            )
                            .truncate(),
                        );
                    });
                    continue;
                };
                // « Rewrites shop.py » alone would say that it is.
                if !*ok && matches!(act, Act::Edit(_) | Act::Write(..) | Act::Delete(_)) {
                    text = format!("{text} · {}", t.agent_not_done);
                }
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
    if let Some(Ask::More(limit)) = run.pending {
        if let Some(answer) = go_on(ui, run, limit, t, colors) {
            noted::answered(&run.scribe, &Ask::More(limit), answer);
            let _ = run.answers.send(answer);
            run.pending = None;
        }
    } else if let Some(ask) = run.pending.clone() {
        let mut answer = None;
        let (intro, shown, always) = match &ask {
            // What failed once is not allowed for good.
            Ask::Command(command, Copying::Failed { .. }) => ("", command, None),
            Ask::Tool {
                arguments,
                copies: Copying::Failed { .. },
                ..
            } => ("", arguments, None),
            Ask::Tool { arguments, .. } => ("", arguments, Some(t.ts_allow_all)),
            Ask::Command(command, copies) => {
                let intro = match copies {
                    Copying::Walled { online: false } => t.agent_approve_walled,
                    Copying::Walled { online: true } => t.agent_approve_walled_online,
                    _ if run.copy.is_some() && run.elsewhere => t.agent_approve_twin,
                    _ if run.copy.is_some() => t.agent_approve_copy,
                    _ if run.elsewhere => t.agent_approve_there,
                    _ => t.agent_approve,
                };
                (intro, command, Some(t.agent_allow_all))
            }
            Ask::File(path) => (t.agent_approve_file, path, Some(t.agent_allow_file_all)),
            Ask::Read(path) => (t.agent_approve_read, path, Some(t.agent_allow_file_all)),
            Ask::Touch { path, .. } => ("", path, None),
            // Asked above, in its own words.
            Ask::More(_) => return,
        };
        let intro = match &ask {
            Ask::Touch { delete, why, .. } => touch_text(*delete, why, t),
            Ask::Command(_, copies @ Copying::Failed { .. }) => copying::failed(copies, t),
            Ask::Tool {
                server,
                tool,
                copies,
                ..
            } => {
                let asks = fill(t.ts_asks, &[tool, server]);
                match copies {
                    Copying::Failed { .. } => format!("{}\n{asks}", copying::failed(copies, t)),
                    _ => asks,
                }
            }
            _ => intro.to_owned(),
        };
        // What may be lost for good: no comes first.
        let no_first = match &ask {
            Ask::Touch { delete, why, .. } => *delete && *why != Why::Private,
            Ask::Command(_, copies) | Ask::Tool { copies, .. } => {
                matches!(copies, Copying::Failed { .. })
            }
            _ => false,
        };
        let mut touched: Vec<String> = run
            .touched
            .iter()
            .map(|p| {
                p.strip_prefix(&run.root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        touched.extend(run.copy.iter().flat_map(|c| c.changed.clone()));
        Frame::new()
            .fill(mix(colors.surface, colors.warning, 0.12))
            .corner_radius(8.0)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(intro).color(colors.text)).wrap());
                Frame::new()
                    .fill(colors.surface_alt)
                    .corner_radius(6.0)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap());
                    });
                if let Ask::Command(_, copies) | Ask::Tool { copies, .. } = &ask {
                    copying::told(ui, copies, t, colors);
                }
                // Before a command: what the agent already changed, which
                // the command may run.
                if matches!(ask, Ask::Command(..)) && !touched.is_empty() {
                    ui.label(
                        RichText::new(fill(t.agent_touched, &[&touched.join(", ")]))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if no_first && ui.button(RichText::new(t.agent_refuse).strong()).clicked() {
                        answer = Some(Approval::Refused);
                    }
                    let mut allow = RichText::new(format!("{}  {}", icons::CHECK, t.agent_allow));
                    if !no_first {
                        allow = allow.strong();
                    }
                    if ui.button(allow).clicked() {
                        answer = Some(Approval::Once);
                    }
                    if let Some(always) = always
                        && ui.button(always).clicked()
                    {
                        answer = Some(Approval::Always);
                    }
                    if !no_first && ui.button(t.agent_refuse).clicked() {
                        answer = Some(Approval::Refused);
                    }
                });
            });
        if let Some(a) = answer {
            noted::answered(&run.scribe, &ask, a);
            let _ = run.answers.send(a);
            run.pending = None;
        }
    } else if run.running() {
        ui.horizontal(|ui| {
            vyron_panel::spinner::spinner(ui);
            let mut text = match &run.copy {
                _ if run.queued.is_some() => {
                    let queue = run.queued.as_ref().map(|q| crate::team::queued(q, t));
                    queue.unwrap_or_default()
                }
                Some(InCopy { made: None, .. }) => t.xa_copying.to_owned(),
                _ => {
                    let step = fill(t.agent_step, &[&run.step.max(1), &run.budget.steps]);
                    format!("{step} · {}", mission::so_far(&run.spent, t))
                }
            };
            if !run.thinking.is_empty() {
                text = format!("{text} · {}", t.ai_thinking);
            }
            // As wide as the panel, and never wider: it would push all of it.
            let text = RichText::new(text).size(12.0).color(colors.text_muted);
            ui.add(egui::Label::new(text).wrap());
        });
    }
}

/// A server of tools that starts beside the mission, and what came of it.
fn server(
    ui: &mut Ui,
    name: &str,
    came: Option<&Result<usize, Problem>>,
    over: bool,
    t: &Strings,
    colors: &Palette,
) {
    let (mark, color, text) = match came {
        Some(Ok(tools)) => (
            icons::CHECK,
            colors.success,
            fill(t.ts_served, &[&name, tools]),
        ),
        Some(Err(why)) => {
            let why = crate::external::servers::problem(why, t);
            let text = fill(t.ts_not_served, &[&name, &why]);
            (icons::WARNING, colors.warning, text)
        }
        None => (
            icons::STOP,
            colors.text_muted,
            fill(t.ts_starting, &[&name]),
        ),
    };
    ui.horizontal_top(|ui| {
        if came.is_none() && !over {
            vyron_panel::spinner::spinner(ui);
        } else {
            ui.label(RichText::new(mark).size(12.0).color(color));
        }
        let text = RichText::new(text).size(12.0).color(colors.text_muted);
        ui.add(egui::Label::new(text).wrap());
    });
}

/// A limit of the mission is reached: as much again, or the end?
fn go_on(ui: &mut Ui, run: &Run, limit: Limit, t: &Strings, colors: &Palette) -> Option<Approval> {
    let mut answer = None;
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.12))
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let limit = mission::told(limit, &run.budget, t).unwrap_or_default();
            let text = fill(t.mission_reached, &[&limit]);
            ui.add(egui::Label::new(RichText::new(text).color(colors.text)).wrap());
            ui.horizontal_wrapped(|ui| {
                if ui.button(RichText::new(t.mission_go_on).strong()).clicked() {
                    answer = Some(Approval::Once);
                }
                if ui.button(t.mission_end_here).clicked() {
                    answer = Some(Approval::Refused);
                }
            });
        });
    answer
}

/// What is asked before a file is changed or deleted.
fn touch_text(delete: bool, why: &Why, t: &Strings) -> String {
    let asks = if delete {
        t.fk_ask_delete
    } else {
        t.fk_ask_change
    };
    match why {
        Why::Private => t.fk_ask_private.to_owned(),
        Why::NotKept(why) => fill(asks, &[&why_text(why, t)]),
    }
}

/// What the tests said, for each command: before and after the work.
pub fn proof(ui: &mut Ui, tests: &[TestRun], t: &Strings, colors: &Palette) {
    let mut commands: Vec<&str> = Vec::new();
    for r in tests {
        if !r.results.is_empty() && !commands.contains(&r.command.as_str()) {
            commands.push(&r.command);
        }
    }
    if commands.is_empty() {
        return;
    }
    Frame::new()
        .fill(colors.surface_alt)
        .corner_radius(8.0)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(format!("{}  {}", icons::BEAKER, t.agent_proof))
                    .strong()
                    .size(12.5),
            );
            for command in commands {
                let runs: Vec<&TestRun> = tests
                    .iter()
                    .filter(|r| r.command == command && !r.results.is_empty())
                    .collect();
                let (Some(first), Some(last)) = (runs.first(), runs.last()) else {
                    continue;
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(command)
                            .monospace()
                            .size(11.0)
                            .color(colors.text_muted),
                    )
                    .truncate(),
                );
                let failed = |r: &TestRun| r.count(TestOutcome::Failed);
                // What the tests read do not say by themselves.
                let why = if last.stopped {
                    Some(t.agent_proof_cut)
                } else if failed(last) == 0 && vyron_agent::proof::broke(last) {
                    Some(t.agent_proof_error)
                } else {
                    None
                };
                let color = if failed(last) > 0 {
                    colors.error
                } else if why.is_some() {
                    colors.warning
                } else {
                    colors.success
                };
                let text = if runs.len() > 1 {
                    fill(
                        t.agent_proof_before_after,
                        &[
                            &failed(first),
                            &first.results.len(),
                            &failed(last),
                            &last.results.len(),
                        ],
                    )
                } else {
                    fill(
                        t.agent_proof_once,
                        &[&last.count(TestOutcome::Passed), &failed(last)],
                    )
                };
                ui.label(RichText::new(text).color(color).size(12.5));
                if let Some(why) = why {
                    ui.label(RichText::new(why).color(color).size(12.5));
                }
                let mut lines: Vec<(&str, String, egui::Color32)> = Vec::new();
                if runs.len() > 1 {
                    let c = vyron_agent::proof::compare(first, last);
                    for n in c.fixed {
                        lines.push((
                            icons::CHECK,
                            format!("{n} · {}", t.agent_proof_fixed),
                            colors.success,
                        ));
                    }
                    for n in c.broke {
                        lines.push((
                            icons::ERROR,
                            format!("{n} · {}", t.agent_proof_broke),
                            colors.error,
                        ));
                    }
                    for n in c.still {
                        lines.push((
                            icons::CLOSE,
                            format!("{n} · {}", t.agent_proof_still),
                            colors.warning,
                        ));
                    }
                } else {
                    for r in last
                        .results
                        .iter()
                        .filter(|r| r.outcome == TestOutcome::Failed)
                    {
                        lines.push((icons::CLOSE, r.name.clone(), colors.error));
                    }
                }
                let more = lines.len().saturating_sub(PROOF_LINES);
                for (icon, text, color) in lines.into_iter().take(PROOF_LINES) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new(icon).size(11.5).color(color));
                        ui.add(
                            egui::Label::new(RichText::new(text).size(11.5).color(colors.text))
                                .truncate(),
                        );
                    });
                }
                if more > 0 {
                    ui.label(
                        RichText::new(format!("+{more}"))
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                }
            }
        });
}

/// The most tests named in the proof, for each command.
const PROOF_LINES: usize = 8;

/// How a task ended, and the files it changed: to keep or undo.
pub fn review(
    ui: &mut Ui,
    run: &mut Run,
    index: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let outcome = run.outcome.clone()?;
    match &outcome {
        Outcome::Done(_) => {}
        Outcome::Stopped => {
            ui.label(RichText::new(t.agent_stopped).color(colors.text_muted));
        }
        Outcome::Reached(limit) => {
            let limit = mission::told(*limit, &run.budget, t).unwrap_or_default();
            let text = RichText::new(fill(t.mission_ended, &[&limit])).color(colors.text_muted);
            ui.add(egui::Label::new(text).wrap());
        }
        Outcome::NoCopy(problem) => {
            let text = format!("{}  {}", icons::ERROR, brought::no_copy(problem, t));
            ui.add(egui::Label::new(RichText::new(text).color(colors.error)).wrap());
        }
        Outcome::Failed(e) => {
            ui.label(
                RichText::new(format!(
                    "{}  {}",
                    icons::ERROR,
                    fill(t.agent_failed, &[&t.plain(e)])
                ))
                .color(colors.error),
            );
        }
    }
    if let Some(verdict) = &run.verdict {
        let done = matches!(outcome, Outcome::Done(_));
        crate::verdict::show(ui, verdict, done, &run.files, t, colors);
    }
    proof(ui, &run.tests, t, colors);
    if let Some(copy) = &run.copy {
        if !matches!(outcome, Outcome::Done(_)) && !run.files.is_empty() {
            let text = format!("{}  {}", icons::WARNING, t.xa_unfinished);
            ui.add(egui::Label::new(RichText::new(text).size(12.0).color(colors.warning)).wrap());
        }
        copy.above(ui, index, t, colors);
    }
    let asked = files(ui, run, index, t, colors);
    if let Some(copy) = &mut run.copy {
        copy.below(ui, index, t, colors);
    }
    asked
}

/// The files it changed, or proposes to.
fn files(ui: &mut Ui, run: &mut Run, index: usize, t: &Strings, colors: &Palette) -> Option<Asked> {
    if run.files.is_empty() {
        return None;
    }
    let how = How {
        shown: usize::MAX,
        may: run.may,
        project: vyron_core::paths::name_of(&run.root),
        writing: run.writing.is_some(),
    };
    match changes::list(ui, &mut run.files, index, &how, t, colors)? {
        Want::Open(i) => {
            let file = run.files.get(i)?;
            return Some(Asked::Open(run.root.join(file.path())));
        }
        Want::FindAgain => return Some(Asked::FindAgain),
        Want::OpenProject => return Some(Asked::OpenProject(run.root.clone())),
        want => run.ask(&want, &ui.ctx().clone()),
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::{Turn, assistant_turn};
    use crate::stage::{Folder, Stage};
    use std::time::Duration;
    use vyron_agent::{Change, Proposed};
    use vyron_ai::Role;
    use vyron_filesystem::copies::{self, NotKept};
    use vyron_filesystem::{By, Door};
    use vyron_panel::fake::Fake;
    use vyron_understand::test_radar::TestResult;

    /// A task in `root`, at its second step, and what the person answers.
    pub(crate) fn task(root: &Path) -> (Run, mpsc::Receiver<Approval>) {
        let (answers, answered) = mpsc::channel();
        let run = Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 2,
            budget: Budget::steps(20),
            spent: Spent::default(),
            pending: None,
            touched: Vec::new(),
            answers,
            updates: Task::spawn("vyron-test-agent", &Default::default(), |_| ()),
            outcome: None,
            files: Vec::new(),
            root: root.to_path_buf(),
            lookups: None,
            permit: Permit::new(true),
            tests: Vec::new(),
            verdict: None,
            may: May::Yes,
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
        };
        (run, answered)
    }

    /// A long wait does not make the panel wider than it is.
    #[test]
    fn what_it_waits_for_holds_in_the_panel() {
        let (mut run, _) = task(&std::env::temp_dir());
        run.queued = Some(Queue::File {
            path: "a/long/path/to/some/file.py".into(),
            by: "a long request that goes on and on and on".into(),
        });
        let mut stage = Stage::with(
            Fake::default(),
            (run, 0.0),
            |ui, (run, wide), _, t, colors| {
                ui.set_max_width(260.0);
                steps(ui, run, 0, t, colors);
                *wide = ui.min_rect().width();
                false
            },
        );
        stage.assert_shows(&["Waits for a/long/path/to/some/file.py"]);
        let wide = stage.view().1;
        assert!(wide > 0.0 && wide <= 261.0, "{wide}");
    }

    /// The task on stage, as its answer shows it.
    fn on_stage(run: Run) -> Stage<Run> {
        Stage::with(Fake::default(), run, |ui, run, host, t, colors| {
            ui.set_max_width(560.0);
            steps(ui, run, 0, t, colors);
            if let Some(Asked::Open(path)) = review(ui, run, 0, t, colors) {
                host.opened.push(path);
            }
            for changes in run.settle("lost").into_iter().flatten() {
                let paths = changes.paths().map(|path| path.display().to_string());
                host.asked.extend(paths);
            }
            false
        })
    }

    /// Waits for the files being written.
    fn wait(stage: &mut Stage<Run>) {
        let start = std::time::Instant::now();
        while stage.view().writing.is_some() {
            assert!(start.elapsed().as_secs() < 10, "still at work");
            std::thread::sleep(std::time::Duration::from_millis(2));
            stage.draw();
        }
        stage.draw();
    }

    /// Where the files of a folder of the tests are copied.
    fn keeper(folder: &Folder) -> Keeper {
        let store = folder.0.with_extension("data").join(copies::FOLDER);
        let _ = std::fs::remove_dir_all(&store);
        Keeper::new(store, &folder.0, "")
    }

    /// Several agents: who starts, what each gave back and what VYRON saw of
    /// it. What the last one says is the answer, and is not said twice.
    #[test]
    fn what_each_agent_gave_back_is_shown() {
        use vyron_agent::verdict::{Given, Review};
        let handed = |specialty, said: &str, again| {
            let given = (specialty == Specialty::Review).then(|| {
                Given::Review(Review {
                    files: 2,
                    unread: vec!["shop.py".into()],
                    ..Review::default()
                })
            });
            Step::Handed(Box::new(Handed {
                specialty,
                said: said.into(),
                given,
                again,
            }))
        };
        let (mut run, _) = task(&std::env::temp_dir());
        run.steps = vec![
            Step::Turn(Specialty::Developer),
            handed(Specialty::Developer, "The total is right.", false),
            Step::Turn(Specialty::Review),
            handed(Specialty::Review, "The tax is missing.", true),
        ];
        Step::answered(&mut run.steps, "Something else.");
        let mut stage = on_stage(run);
        let all = [
            "Development",
            "The total is right.",
            "Review",
            "The tax is missing.",
            "• Changed files read whole: 1 of 2",
            "Asks for something to be corrected",
        ];
        stage.assert_shows(&all);
        Step::answered(&mut stage.view().steps, "The tax is missing.");
        stage.draw();
        stage.assert_hides(&["The tax is missing."]);
        stage.assert_shows(&["The total is right.", "Asks for something"]);
    }

    /// What is refused before it is shown (a command in a folder that is not
    /// trusted) says nothing of the action before it.
    #[test]
    fn a_result_is_for_an_action_that_waits_for_it() {
        let act = |path: &str| Step::Act(Act::Write(path.into(), true), None, false);
        let mut steps = vec![act("build.rs")];
        Step::result(&mut steps, true, "Created build.rs".into());
        Step::result(&mut steps, false, "nothing runs here".into());
        steps.push(act("notes.md"));
        Step::result(&mut steps, false, "refused".into());
        let went = |step: &Step| match step {
            Step::Act(_, Some((ok, text)), _) => Some((*ok, text.clone())),
            _ => None,
        };
        assert_eq!(went(&steps[0]), Some((true, "Created build.rs".into())));
        assert_eq!(went(&steps[1]), Some((false, "refused".into())));
    }

    #[test]
    fn a_command_tells_what_has_no_copy() {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        let first = |names: &[&str]| Copying::First {
            not_kept: list(names),
            beyond: 0,
        };
        let (mut run, answered) = task(&std::env::temp_dir());
        // Allowed for good, it said what had no copy; what came of it is
        // under the command all the same.
        run.steps = vec![
            Step::Act(Act::Run("make".into()), None, false),
            Step::NotCopied(first(&["target/"])),
        ];
        Step::result(&mut run.steps, true, "Exit code 0".into());
        run.pending = Some(Ask::Command("rm -r data".into(), first(&[])));
        let mut stage = on_stage(run);
        stage.assert_shows(&[
            "Without a copy: target/.",
            "VYRON first keeps a copy",
            "Always",
        ]);
        stage.click("make");
        stage.assert_shows(&["Exit code 0"]);

        let some = first(&["data/", "a/", "b/", "c/"]);
        stage.view().pending = Some(Ask::Command("rm -r data".into(), some));
        stage.draw();
        stage.assert_shows(&["Without a copy: data/, a/, b/, + 1."]);

        // A copy failed after the yes: no comes first, and nothing is allowed
        // for good.
        let failed = Copying::Failed {
            files: list(&["notes.txt"]),
            why: NotKept::Full,
        };
        stage.view().pending = Some(Ask::Command("rm -r data".into(), failed));
        stage.draw();
        stage.assert_shows(&[
            "VYRON could not keep a copy of: notes.txt. The copies already take all the space",
            "rm -r data",
        ]);
        stage.assert_hides(&["Always", "VYRON first keeps", "The agent wants to run"]);
        stage.click("Refuse");
        assert_eq!(answered.try_recv(), Ok(Approval::Refused));
    }

    #[test]
    fn a_tool_of_a_server_waits_for_a_yes() {
        let (mut run, answered) = task(&std::env::temp_dir());
        run.steps = vec![
            Step::Server("Shop".into(), None),
            Step::Server("Base".into(), None),
            Step::Act(Act::Server("Shop".into(), "find".into()), None, false),
        ];
        Step::served(
            &mut run.steps,
            "Base",
            Err(Problem::Gone("no access".into())),
        );
        let asks = |copies| Ask::Tool {
            server: "Shop".into(),
            tool: "refund".into(),
            arguments: "{ \"order\": 7 }".into(),
            copies,
        };
        run.pending = Some(asks(Copying::Aside));
        let mut stage = on_stage(run);
        stage.assert_shows(&[
            "Starting Shop",
            "The agent works without Base.",
            "no access",
            "Uses find (Shop)",
            "wants to use the tool “refund” of Shop",
            "\"order\": 7",
        ]);
        stage.click("Always this tool, for this mission");
        assert_eq!(answered.try_recv(), Ok(Approval::Always));
        Step::served(&mut stage.view().steps, "Shop", Ok(3));
        let failed = Copying::Failed {
            files: vec!["notes.txt".into()],
            why: NotKept::Full,
        };
        stage.view().pending = Some(asks(failed));
        stage.draw();
        stage.assert_shows(&["Shop · tools: 3", "notes.txt", "“refund” of Shop"]);
        stage.assert_hides(&["Always", "Starting Shop"]);
        stage.click("Refuse");
        assert_eq!(answered.try_recv(), Ok(Approval::Refused));
    }

    #[test]
    fn a_command_that_waits_for_its_turn_says_for_whom() {
        let (mut run, _answered) = task(&std::env::temp_dir());
        run.steps = vec![Step::Act(Act::Test("cargo test".into()), None, false)];
        run.turn_after = Some(Who::TestRadar);
        let mut stage = on_stage(run);
        let waits = "Waits for Test Radar · ";
        stage.assert_shows(&[waits, "Runs the tests: cargo test"]);
        stage.view().turn_after = None;
        stage.draw();
        stage.assert_hides(&[waits]);
        // Stopped while it waited.
        stage.view().turn_after = Some(Who::TestRadar);
        stage.view().outcome = Some(Outcome::Stopped);
        stage.draw();
        stage.assert_hides(&[waits]);
    }

    #[test]
    fn the_steps_are_told_and_a_command_waits_for_a_yes() {
        let root = std::env::temp_dir();
        let (mut run, answered) = task(&root);
        run.steps = vec![
            Step::Said("I look at the login first.".into()),
            Step::Act(
                Act::Read("src/login.rs".into(), Some((3, 9))),
                Some((true, "fn login() {}".into())),
                false,
            ),
            Step::Act(
                Act::Project("hotspots".into(), "src".into()),
                Some((false, "no such tool".into())),
                false,
            ),
            Step::Act(Act::Test("cargo test".into()), None, false),
        ];
        run.touched = vec![root.join("src").join("login.rs"), root.join("Cargo.toml")];
        run.pending = Some(Ask::Command(
            "cargo test --workspace".into(),
            Copying::Unknown,
        ));
        let mut stage = on_stage(run);
        stage.assert_shows(&[
            "I look at the login first.",
            "Reads src/login.rs (lines 3–9)",
            "Asks “hotspots” about src",
            "Runs the tests: cargo test",
            "The agent wants to run this command in the project:",
            "cargo test --workspace",
            "which the command may run: src/login.rs, Cargo.toml",
        ]);
        // What came of a step is under it.
        stage.assert_hides(&["fn login() {}", "Step 2 of 20"]);
        stage.click("Reads src/login.rs (lines 3–9)");
        stage.assert_shows(&["fn login() {}"]);
        stage.assert_hides(&["no such tool"]);

        stage.click("Allow");
        assert_eq!(answered.try_recv(), Ok(Approval::Once));
        stage.assert_hides(&["cargo test --workspace", "Allow"]);
        stage.assert_shows(&["Step 2 of 20"]);

        // A private file: the question is another one, and no is an answer.
        stage.view().pending = Some(Ask::Read(".env".into()));
        stage.draw();
        stage.assert_shows(&["The agent wants to read a private file", ".env"]);
        stage.assert_hides(&["which the command may run"]);
        stage.click("Refuse");
        assert_eq!(answered.try_recv(), Ok(Approval::Refused));
        stage.assert_hides(&[".env"]);
    }

    #[test]
    fn only_the_pieces_accepted_are_written_and_all_can_be_undone() {
        let before: String = (1..=20).map(|i| format!("line {i}\n")).collect();
        let after = before
            .replace("line 2\n", "line two\n")
            .replace("line 19\n", "line nineteen\n");
        let folder = Folder::with(&[("src/a.txt", &before)]);
        let (mut run, _answered) = task(&folder.0);
        run.copies = keeper(&folder);
        run.outcome = Some(Outcome::Done(String::new()));
        run.files = [
            ("src/a.txt", Some(before.clone()), after.as_str()),
            ("new.md", None, "Hello\n"),
        ]
        .map(|(path, before, after)| Change {
            path: path.into(),
            before: before.map(String::into_bytes),
            proposed: Some(Proposed::Bytes(after.into())),
            ..Change::default()
        })
        .map(|c| file_change(&folder.0, c))
        .into();
        let read = |name: &str| std::fs::read_to_string(folder.0.join(name)).ok();
        let mut stage = on_stage(run);
        stage.assert_shows(&[
            "Changes proposed: 2. Nothing is written before you accept.",
            "src/a.txt  +2 −2",
            "new.md  +1 −0  · new",
        ]);
        stage.click("src/a.txt  +2 −2");
        stage.assert_shows(&[
            "Piece 1 of 2",
            "− line 2",
            "+ line two",
            "Piece 2 of 2",
            "− line 19",
            "+ line nineteen",
        ]);
        // The lines far from the changes are not shown.
        stage.assert_hides(&["line 10"]);
        stage.click("Piece 2 of 2");
        assert_eq!(read("src/a.txt").as_ref(), Some(&before));
        assert_eq!(read("new.md"), None);

        stage.click("Write what is accepted");
        wait(&mut stage);
        let first = before.replace("line 2\n", "line two\n");
        assert_eq!(read("src/a.txt"), Some(first));
        assert_eq!(read("new.md").as_deref(), Some("Hello\n"));
        let written = ["src/a.txt", "new.md"].map(|p| folder.0.join(p).display().to_string());
        assert_eq!(stage.host().asked, written);
        stage.assert_shows(&["Files changed: 2", "src/a.txt  +1 −1"]);
        stage.assert_hides(&["Changes proposed"]);
        stage.click(icons::LINK);
        assert_eq!(stage.host().opened, [folder.0.join("src/a.txt")]);

        stage.click("Undo all");
        wait(&mut stage);
        assert_eq!(read("src/a.txt"), Some(before));
        assert_eq!(read("new.md"), None);
        let undone = stage.texts().iter().filter(|t| *t == "undone").count();
        assert_eq!(undone, 2);
        stage.assert_hides(&["Undo all"]);
        stage.assert_shows(&["Files changed: 0"]);
    }

    /// A mission in a copy, from the copy being made to its end: what was
    /// changed there, and what does not come back.
    #[test]
    fn a_mission_in_a_copy_says_what_does_not_come_back() {
        use vyron_agent::aside::{Back, Left, Problem, Why};
        let left = |path: &str, why| Left {
            path: path.into(),
            why,
        };
        let (mut run, _answered) = task(&std::env::temp_dir());
        run.copy = Some(InCopy::default());
        let mut stage = on_stage(run);
        stage.assert_shows(&["Copying the project…"]);
        stage.assert_hides(&["Step 2 of 20"]);
        let copy = stage.view().copy.as_mut().unwrap();
        copy.made = Some((12, vec![left("node_modules", Why::Ignored)]));
        copy.changed = vec!["src/a.txt".into()];
        stage.view().pending = Some(Ask::Command("npm test".into(), Copying::Aside));
        stage.draw();
        stage.assert_shows(&[
            "Files copied: 12",
            "Left out of the copy: 1",
            "run this command in the copy of the project",
            "src/a.txt",
        ]);
        // Nothing is lost there: nothing is said of what has no copy.
        stage.assert_hides(&["Git cannot give back", "Without a copy"]);
        // Behind the wall, the person knows what the command can reach.
        let walled = |online| Ask::Command("npm test".into(), Copying::Walled { online });
        stage.view().pending = Some(walled(false));
        stage.draw();
        stage.assert_shows(&["neither your other files nor your keys, and has no Internet"]);
        stage.assert_hides(&["what the copy holds can leave", "Without a copy"]);
        stage.view().pending = Some(walled(true));
        stage.draw();
        stage.assert_shows(&["with the Internet", "but what the copy holds can leave"]);

        let run = stage.view();
        run.pending = None;
        run.outcome = Some(Outcome::Stopped);
        let change = Change {
            path: "src/a.txt".into(),
            proposed: Some(Proposed::Bytes("mine\n".into())),
            ..Change::default()
        };
        run.files = vec![file_change(&std::env::temp_dir(), change)];
        run.copy.as_mut().unwrap().back = Back {
            outside: vec!["notes.txt".into()],
            clashes: vec!["docs/a.md".into()],
            left: vec![left("node_modules/b", Why::Ignored)],
            ..Back::default()
        };
        stage.draw();
        stage.assert_shows(&[
            "The work is not finished",
            "where the mission was to change nothing, and not taken: notes.txt",
            "your version is kept: docs/a.md",
            "Changes proposed: 1. Nothing is written before you accept.",
        ]);
        stage.click("Not taken from the copy: 1");
        stage.assert_shows(&["node_modules/b · ignored by Git"]);

        let run = stage.view();
        run.files.clear();
        run.copy = Some(InCopy::default());
        run.outcome = Some(Outcome::NoCopy(Problem::TooLarge));
        stage.draw();
        stage.assert_shows(&["This project is too large to be copied"]);
        stage.assert_hides(&["Copying the project", "The work is not finished"]);
    }

    #[test]
    fn a_file_without_a_copy_is_asked_for_once() {
        let root = std::env::temp_dir();
        let (mut run, answered) = task(&root);
        let touch = |delete, why| Ask::Touch {
            path: "notes.txt".into(),
            delete,
            why,
        };
        run.pending = Some(touch(true, Why::NotKept(NotKept::TooLarge)));
        let mut stage = on_stage(run);
        stage.assert_shows(&[
            "could not keep a copy of it. It is too large. Without a copy, it may be lost for good:",
            "notes.txt",
        ]);
        stage.assert_hides(&["Always"]);
        // No is the first answer when a file may be lost.
        let place = |stage: &Stage<Run>, text: &str| {
            let texts = stage.texts();
            texts.iter().position(|t| t.contains(text)).unwrap()
        };
        assert!(place(&stage, "Refuse") < place(&stage, "Allow"));
        stage.click("Refuse");
        assert_eq!(answered.try_recv(), Ok(Approval::Refused));

        stage.view().pending = Some(touch(true, Why::Private));
        stage.draw();
        stage.assert_shows(&["delete a private file", "VYRON kept a copy of it:"]);
        stage.assert_hides(&["Always"]);
        assert!(place(&stage, "Allow") < place(&stage, "Refuse"));

        let why = NotKept::Disk("no space left".into());
        stage.view().pending = Some(touch(false, Why::NotKept(why)));
        stage.draw();
        stage.assert_shows(&["The agent wants to change this file, and VYRON could not"]);
        stage.click("Allow");
        assert_eq!(answered.try_recv(), Ok(Approval::Once));
    }

    #[test]
    fn what_cannot_be_copied_is_written_or_undone_only_once_sure() {
        let folder = Folder::with(&[("a.txt", "one\n")]);
        // A file where the folder of the copies should be.
        let store = folder.0.join("no-store");
        std::fs::write(&store, "").unwrap();
        let (mut run, _answered) = task(&folder.0);
        run.copies = Keeper::new(store.join(copies::FOLDER), &folder.0, "");
        run.outcome = Some(Outcome::Done(String::new()));
        let change = Change {
            path: "a.txt".into(),
            before: Some("one\n".into()),
            proposed: Some(Proposed::Bytes("two\n".into())),
            ..Change::default()
        };
        run.files = vec![file_change(&folder.0, change)];
        let read = || std::fs::read_to_string(folder.0.join("a.txt")).unwrap();
        let mut stage = on_stage(run);
        stage.click("Write what is accepted");
        wait(&mut stage);
        assert_eq!(read(), "one\n");
        stage.assert_shows(&["The copies could not be written:", "Files changed: 0"]);
        stage.click("Write without a copy");
        wait(&mut stage);
        assert_eq!(read(), "two\n");
        stage.assert_hides(&["Write without a copy"]);

        // The person works on it after the agent: undoing would lose that.
        std::fs::write(folder.0.join("a.txt"), "mine\n").unwrap();
        stage.click("Undo all");
        wait(&mut stage);
        assert_eq!(read(), "mine\n");
        stage.assert_shows(&["could not keep what it holds now."]);
        stage.click("Undo anyway");
        wait(&mut stage);
        assert_eq!(read(), "one\n");
        stage.assert_shows(&["undone"]);
    }

    /// What the person saved while the agent went on is in the file when the
    /// task ends: only the copies know that it is not the agent's.
    #[test]
    fn what_was_saved_during_the_task_is_not_undone_unasked() {
        for full in [false, true] {
            let folder = Folder::with(&[("a.txt", "one\n")]);
            let read = || std::fs::read_to_string(folder.0.join("a.txt")).unwrap();
            let change = |proposed| Change {
                path: "a.txt".into(),
                before: Some("one\n".into()),
                proposed,
                ..Change::default()
            };
            let (mut run, _answered) = task(&folder.0);
            run.copies = keeper(&folder);
            if full {
                // A file where the folder of the copies should be.
                let store = folder.0.join("no-store");
                std::fs::write(&store, "").unwrap();
                run.copies = Keeper::new(store.join(copies::FOLDER), &folder.0, "");
            }
            // The agent writes, as it does at work; then the person saves.
            let of_the_agent = change(Some(Proposed::Bytes("two\n".into())));
            let mut door = Door::of_project(&folder.0, By::Agent, None);
            vyron_agent::review::write(
                &mut door,
                &folder.0,
                &of_the_agent,
                &[true],
                &run.copies,
                true,
            )
            .unwrap();
            let _told = door.close();
            std::fs::write(folder.0.join("a.txt"), "two\nmine\n").unwrap();
            run.outcome = Some(Outcome::Done(String::new()));
            run.files = vec![file_change(&folder.0, change(None))];
            let mut stage = on_stage(run);
            stage.click("Undo all");
            wait(&mut stage);
            if full {
                assert_eq!(read(), "two\nmine\n");
                stage.assert_shows(&["could not keep what it holds now."]);
                stage.click("Undo anyway");
                wait(&mut stage);
            }
            assert_eq!(read(), "one\n");
            stage.assert_shows(&["undone"]);
        }
    }

    #[test]
    fn a_change_whose_file_is_lost_is_not_undone() {
        let folder = Folder::with(&[("big.bin", "new\n"), ("a.txt", "two\n")]);
        let (mut run, _answered) = task(&folder.0);
        run.copies = keeper(&folder);
        run.outcome = Some(Outcome::Done(String::new()));
        let lost = Change {
            path: "big.bin".into(),
            lost: true,
            ..Change::default()
        };
        let small = Change {
            path: "a.txt".into(),
            before: Some("one\n".into()),
            ..Change::default()
        };
        run.files = [lost, small].map(|c| file_change(&folder.0, c)).into();
        let mut stage = on_stage(run);
        stage.assert_shows(&["Cannot be undone: no copy", "big.bin  +0 −0"]);
        // It is not one that the agent made.
        stage.assert_hides(&["· new"]);
        stage.click("Undo all");
        wait(&mut stage);
        assert!(folder.0.join("big.bin").exists());
        let text = std::fs::read_to_string(folder.0.join("a.txt")).unwrap();
        assert_eq!(text, "one\n");
        stage.assert_hides(&["Undo all"]);
        stage.assert_shows(&["Cannot be undone: no copy"]);
    }

    /// A change refused, or that failed, is not told as one that is done.
    #[test]
    fn a_change_not_made_says_so() {
        let (mut run, _answered) = task(&std::env::temp_dir());
        let said = |ok| Some((ok, String::new()));
        run.steps = vec![
            Step::Act(Act::Write("cart.rs".into(), false), said(false), false),
            Step::Act(Act::Edit("shop.rs".into()), said(true), false),
        ];
        let stage = on_stage(run);
        stage.assert_shows(&["Rewrites cart.rs · not done", "Edits shop.rs"]);
        stage.assert_hides(&["Edits shop.rs · not done"]);
    }

    #[test]
    fn an_action_cut_short_does_not_seem_to_go_on() {
        let (mut run, _answered) = task(&std::env::temp_dir());
        run.steps = vec![Step::Act(Act::Run("make".into()), None, false)];
        let mut stage = on_stage(run);
        stage.assert_hides(&[icons::STOP]);
        stage.view().outcome = Some(Outcome::Stopped);
        stage.draw();
        stage.assert_shows(&[icons::STOP, "make"]);
    }

    #[test]
    fn a_task_stopped_says_what_it_cost() {
        let (run, _answered) = task(&std::env::temp_dir());
        let mut turn = Turn::new(Role::Assistant, String::new(), None);
        turn.run = Some(Box::new(run));
        turn.usage = Some((1200, 300, false));
        let mut stage = Stage::with(Fake::default(), turn, |ui, turn, _, t, colors| {
            let writing = turn.run.as_ref().is_some_and(|r| r.outcome.is_none());
            assistant_turn(ui, turn, writing, 0, None, t, colors);
            false
        });
        stage.assert_hides(&["tokens"]);
        if let Some(run) = stage.view().run.as_mut() {
            run.outcome = Some(Outcome::Stopped);
        }
        stage.draw();
        stage.assert_shows(&["1200 → 300 tokens"]);
    }

    #[test]
    fn a_limit_reached_waits_for_the_person() {
        for (button, answer) in [("Go on", Approval::Once), ("End here", Approval::Refused)] {
            let (mut run, answered) = task(&std::env::temp_dir());
            run.budget.files = 25;
            run.spent = Spent {
                tokens: 12_345,
                time: Duration::from_secs(130),
                ..run.spent
            };
            let mut stage = on_stage(run);
            stage.assert_shows(&["Step 2 of 20 · 2 min · Tokens: 12,345"]);
            stage.view().pending = Some(Ask::More(Limit::Files));
            stage.draw();
            stage.assert_shows(&["The mission reached its limit (Files changed: 25)."]);
            stage.click(button);
            assert_eq!(answered.try_recv(), Ok(answer));
            stage.assert_hides(&["Go on", "End here"]);
        }
    }

    #[test]
    fn the_tests_prove_what_was_fixed_and_what_was_broken() {
        let tests = |results: &[(&str, TestOutcome)]| TestRun {
            command: "cargo test".into(),
            results: results
                .iter()
                .map(|(name, outcome)| TestResult {
                    suite: "app".into(),
                    name: (*name).into(),
                    outcome: *outcome,
                    ms: None,
                    message: String::new(),
                    shots: Vec::new(),
                })
                .collect(),
            took_ms: 10,
            exit: Some(1),
            ..TestRun::default()
        };
        use TestOutcome::{Failed, Passed};
        let (mut run, _answered) = task(&std::env::temp_dir());
        run.outcome = Some(Outcome::Reached(Limit::Steps));
        run.tests = vec![tests(&[
            ("adds", Failed),
            ("divides", Failed),
            ("prints", Passed),
            ("sorts", Failed),
        ])];
        let mut stage = on_stage(run);
        stage.assert_shows(&[
            "the limit of the mission was reached (Steps: 20)",
            "cargo test",
            "1 passed, 3 failing",
            "divides",
        ]);
        stage.assert_hides(&["prints"]);

        let after = tests(&[
            ("adds", Passed),
            ("divides", Failed),
            ("prints", Failed),
            ("rounds", Passed),
            ("sorts", Passed),
        ]);
        stage.view().tests.push(after);
        stage.draw();
        stage.assert_shows(&[
            "Before: 3 failing of 4  →  After: 2 failing of 5",
            "adds · fixed",
            "sorts · fixed",
            "divides · still failing",
            "prints · failing since the changes",
        ]);
        stage.assert_hides(&["rounds", "1 passed"]);
    }

    /// The tests that were read all passed: it is not enough to say so.
    #[test]
    fn a_run_that_was_cut_or_ended_in_error_is_not_a_proof() {
        let (mut run, _answered) = task(&std::env::temp_dir());
        run.outcome = Some(Outcome::Reached(Limit::Steps));
        let mut stage = on_stage(run);
        let mut show = |exit, stopped, shown: &[&str], hidden: &[&str]| {
            stage.view().tests = vec![TestRun {
                command: "cargo test".into(),
                results: vec![TestResult {
                    suite: "app".into(),
                    name: "adds".into(),
                    outcome: TestOutcome::Passed,
                    ms: None,
                    message: String::new(),
                    shots: Vec::new(),
                }],
                exit,
                stopped,
                ..TestRun::default()
            }];
            stage.draw();
            stage.assert_shows(&["1 passed, 0 failing"]);
            stage.assert_shows(shown);
            stage.assert_hides(hidden);
        };
        let (cut, error) = ("Stopped before the end", "ended with an error");
        show(Some(0), false, &[], &[cut, error]);
        show(Some(101), false, &[error], &[cut]);
        show(None, true, &[cut], &[error]);
    }
}
