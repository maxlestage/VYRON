//! The agent, in the panel of the assistant: what it does, step by step;
//! the commands it asks to run; the files it changed, to keep or undo.

use crate::changes::{self, How, May, Rules, Want};
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use vyron_agent::{Act, Approval, Held, Outcome, Permit, Update};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::task::Task;
use vyron_understand::test_radar::{Outcome as TestOutcome, Run as TestRun};

pub use crate::changes::{Asked, Fate, FileChange, file_change};

/// A step, as shown.
pub enum Step {
    /// What the model said it does.
    Said(String),
    /// An action, what came of it, and whether that is shown.
    Act(Act, Option<(bool, String)>, bool),
    /// Nothing runs, and why.
    Held(Held),
}

/// What the agent asks the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// To run this command.
    Command(String),
    /// To change this file, which runs code (its path in the project).
    File(String),
    /// To read this private file and send it to the model.
    Read(String),
}

/// A task of the agent: under way, or done.
pub struct Run {
    /// The steps, as they come.
    pub steps: Vec<Step>,
    /// What the model thinks at the step under way.
    pub thinking: String,
    /// The step under way, and the most.
    pub step: usize,
    /// The most steps it may take.
    pub most: usize,
    /// What waits for the person: a command, or a file that runs code.
    pub pending: Option<Ask>,
    /// The files the agent changed so far, in the order of their first
    /// change: shown when it asks to run a command.
    pub touched: Vec<PathBuf>,
    /// Where the person's yes or no to a command goes.
    pub answers: mpsc::Sender<Approval>,
    /// The work: what the agent says as it works. Forgetting it stops the
    /// task.
    pub updates: Task<(), Update>,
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
    /// Its changes are neither written nor undone for now: another agent
    /// works from the project as it is. Set before each drawing.
    pub waits: bool,
}

/// The most characters of Project Memory told to the model.
pub const MEMORY_BUDGET: usize = 6000;

impl Run {
    /// Writes the pieces accepted of every change proposed: the files
    /// written, to read again.
    pub fn write_accepted(&mut self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        for f in &mut self.files {
            if f.fate == Fate::Proposed
                && let Some(path) = f.write(&self.root)
            {
                paths.push(path);
            }
        }
        paths
    }

    /// Refuses every change proposed: nothing is written.
    pub fn refuse_all(&mut self) {
        changes::refuse_all(&mut self.files);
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
        Act::Semantic(q) => (icons::SEARCH, fill(t.agent_semantic, &[q])),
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

/// The steps of a task, and the command that waits.
pub fn steps(ui: &mut Ui, run: &mut Run, index: usize, t: &Strings, colors: &Palette) {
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
            Step::Act(act, result, open) => {
                let (icon, text) = act_text(act, t);
                let text = format!("{icon}  {text}");
                let Some((ok, out)) = result else {
                    ui.horizontal(|ui| {
                        vyron_panel::spinner::spinner(ui);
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
    if let Some(ask) = run.pending.clone() {
        let mut answer = None;
        let (intro, shown, always) = match &ask {
            Ask::Command(command) => (t.agent_approve, command.clone(), t.agent_allow_all),
            Ask::File(path) => (t.agent_approve_file, path.clone(), t.agent_allow_file_all),
            Ask::Read(path) => (t.agent_approve_read, path.clone(), t.agent_allow_file_all),
        };
        let touched: Vec<String> = run
            .touched
            .iter()
            .map(|p| {
                p.strip_prefix(&run.root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        Frame::new()
            .fill(mix(colors.surface, colors.warning, 0.12))
            .corner_radius(8.0)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(intro).color(colors.text));
                Frame::new()
                    .fill(colors.surface_alt)
                    .corner_radius(6.0)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(&shown).monospace()).wrap());
                    });
                // Before a command: what the agent already changed, which
                // the command may run.
                if matches!(ask, Ask::Command(_)) && !touched.is_empty() {
                    ui.label(
                        RichText::new(fill(t.agent_touched, &[&touched.join(", ")]))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(
                            RichText::new(format!("{}  {}", icons::CHECK, t.agent_allow)).strong(),
                        )
                        .clicked()
                    {
                        answer = Some(Approval::Once);
                    }
                    if ui.button(always).clicked() {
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
            vyron_panel::spinner::spinner(ui);
            let mut text = fill(t.agent_step, &[&run.step.max(1), &run.most]);
            if !run.thinking.is_empty() {
                text = format!("{text} · {}", t.ai_thinking);
            }
            ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
        });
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
                let color = if failed(last) == 0 {
                    colors.success
                } else {
                    colors.error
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
        Outcome::OutOfSteps => {
            ui.label(RichText::new(t.agent_out_of_steps).color(colors.text_muted));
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
    proof(ui, &run.tests, t, colors);
    if run.files.is_empty() {
        return None;
    }
    let how = How {
        shown: usize::MAX,
        may: if run.waits { May::Working } else { May::Yes },
        project: String::new(),
    };
    let want = changes::list(ui, &mut run.files, index, &how, t, colors)?;
    let changed = match want {
        Want::Open(i) => {
            let file = run.files.get(i)?;
            return Some(Asked::Open(run.root.join(file.path())));
        }
        Want::Write => run.write_accepted(),
        Want::Undo(which) => {
            let rules = Rules {
                shown: usize::MAX,
                typing: &|_| false,
                history: None,
            };
            changes::undo(&run.root, &mut run.files, &which, &rules)
        }
        Want::RefuseAll => {
            run.refuse_all();
            return None;
        }
        Want::KeepAll => {
            changes::keep_all(&mut run.files);
            return None;
        }
        // Asked only where the project is not the one open.
        Want::More | Want::OpenProject | Want::Trust => return None,
    };
    Some(Asked::Reload(changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{Turn, assistant_turn};
    use crate::stage::{Folder, Stage};
    use vyron_agent::{Change, Proposed};
    use vyron_ai::Role;
    use vyron_panel::fake::Fake;
    use vyron_understand::test_radar::TestResult;

    /// A task in `root`, at its second step, and what the person answers.
    fn task(root: &Path) -> (Run, mpsc::Receiver<Approval>) {
        let (answers, answered) = mpsc::channel();
        let run = Run {
            steps: Vec::new(),
            thinking: String::new(),
            step: 2,
            most: 20,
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
            waits: false,
        };
        (run, answered)
    }

    /// The task on stage, as its answer shows it.
    fn on_stage(run: Run) -> Stage<Run> {
        Stage::with(Fake::default(), run, |ui, run, host, t, colors| {
            ui.set_max_width(560.0);
            steps(ui, run, 0, t, colors);
            match review(ui, run, 0, t, colors) {
                Some(Asked::Open(path)) => host.opened.push(path),
                Some(Asked::Reload(paths)) => {
                    let paths = paths.iter().map(|p| p.display().to_string());
                    host.asked.extend(paths);
                }
                None => {}
            }
            false
        })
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
        run.pending = Some(Ask::Command("cargo test --workspace".into()));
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
        run.outcome = Some(Outcome::Done(String::new()));
        run.files = [
            ("src/a.txt", Some(before.clone()), after.as_str()),
            ("new.md", None, "Hello\n"),
        ]
        .map(|(path, before, after)| Change {
            path: path.into(),
            before: before.map(String::into_bytes),
            proposed: Some(Proposed::Bytes(after.into())),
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
        assert_eq!(read("src/a.txt"), Some(before));
        assert_eq!(read("new.md"), None);
        let undone = stage.texts().iter().filter(|t| *t == "undone").count();
        assert_eq!(undone, 2);
        stage.assert_hides(&["Undo all"]);
        stage.assert_shows(&["Files changed: 0"]);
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
                })
                .collect(),
            at: 0,
            took_ms: 10,
            exit: Some(1),
            stopped: false,
            state: None,
            tail: String::new(),
        };
        use TestOutcome::{Failed, Passed};
        let (mut run, _answered) = task(&std::env::temp_dir());
        run.outcome = Some(Outcome::OutOfSteps);
        run.tests = vec![tests(&[
            ("adds", Failed),
            ("divides", Failed),
            ("prints", Passed),
            ("sorts", Failed),
        ])];
        let mut stage = on_stage(run);
        stage.assert_shows(&[
            "no step left",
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
}
