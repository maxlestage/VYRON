//! Parallel Workspaces: several branches of the project checked out at
//! once, each in its own folder (a Git worktree) with its own tabs — to
//! work on a feature, fix a bug on another, review a third, without
//! stashing nor rebuilding everything (`vyron_git::worktree`).

use egui::{Align, FontId, Frame, Layout, Margin, RichText, ScrollArea, TextEdit, Ui, Widget};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::project::Job;
use vyron_git::Repo;
use vyron_git::worktree::{self, State, Worktree};
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal::chip;
use vyron_panel::task::Task;

/// The state of a workspace, read in the background, with its folder.
pub type Read = (PathBuf, Result<State, String>);

/// The Parallel Workspaces window.
#[derive(Default)]
pub struct WorkspacesState {
    /// Whether it is open.
    pub open: bool,
    /// The worktrees of the repository, its own first.
    pub list: Vec<Worktree>,
    /// Where each stands, once read.
    pub states: HashMap<PathBuf, Result<State, String>>,
    /// The branch of a new workspace.
    pub branch: String,
    /// What a new branch starts from.
    pub base: String,
    /// The local branches, to start from.
    pub branches: Vec<String>,
    /// A new workspace is opened once made.
    pub open_new: bool,
    /// Why the last action failed.
    pub error: Option<String>,
    /// The workspace to remove, once confirmed; with its changes when true.
    pub removing: Option<(PathBuf, bool)>,
    /// The workspace to go to once the changes are saved.
    pub switching: Option<PathBuf>,
    /// The changes are being saved: then it goes.
    pub saving: bool,
    /// The field of the branch takes the keyboard at the next frame.
    pub focus: bool,
    /// The repository of the project, once opened.
    pub repo: Option<Repo>,
    /// Where the workspaces stand, being read on a thread.
    pub reading: Option<Task<(), Read>>,
    /// A workspace being made or removed: Git writes or deletes every
    /// file of the project, which takes seconds on a large one.
    pub working: Option<Working>,
}

/// What Git is doing for a workspace, on a thread of its own.
pub enum Work {
    /// Making the workspace of `branch` in `path`; opened then if `open`.
    Create {
        /// The branch checked out.
        branch: String,
        /// The folder of the workspace.
        path: PathBuf,
        /// Whether it is opened once made.
        open: bool,
    },
    /// Removing the workspace in this folder.
    Remove(PathBuf),
}

/// A workspace being made or removed.
pub struct Working {
    /// What is being done.
    pub work: Work,
    /// The thread doing it.
    pub job: Job<Result<(), String>>,
    /// When it started.
    pub since: std::time::Instant,
}

impl WorkspacesState {
    /// Whether the states are still being read.
    pub fn reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Whether a workspace is being made or removed.
    pub fn working(&self) -> bool {
        self.working.is_some()
    }
}

/// `path` written short: `~` for the home folder.
pub fn short(path: &Path) -> String {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    match home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The same folder, links followed.
pub fn same(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

/// What a click in the window asked for.
pub enum Action {
    /// Go to the workspace in this folder.
    Switch(PathBuf),
    /// Ask before removing this workspace; with its changes when true.
    AskRemove(PathBuf, bool),
    /// Remove this workspace; with its changes when true.
    Remove(PathBuf, bool),
    /// Make the workspace of the branch written.
    Create,
    /// Save the changes, then go to the workspace chosen.
    SaveAndSwitch,
    /// Read the workspaces again.
    Refresh,
}

/// The body of the window: the workspaces, then the form of a new one.
pub fn contents(
    ui: &mut Ui,
    state: &mut WorkspacesState,
    root: Option<&Path>,
    dirty: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    ui.label(
        RichText::new(t.pw_intro)
            .size(12.0)
            .color(colors.text_muted),
    );
    ui.add_space(6.0);
    if let Some(e) = &state.error {
        ui.label(RichText::new(e.trim()).size(12.0).color(colors.error));
        ui.add_space(4.0);
    }
    if state.repo.is_none() {
        return action;
    }
    // Git writing or deleting the files: the rest waits for it.
    if let Some(w) = &state.working {
        banner(ui, colors.accent, colors, |ui| {
            vyron_panel::spinner::spinner(ui);
            let seconds = w.since.elapsed().as_secs();
            let text = match &w.work {
                Work::Create { branch, .. } => fill(t.pw_creating, &[branch, &seconds]),
                Work::Remove(path) => fill(t.pw_removing, &[&short(path), &seconds]),
            };
            ui.label(text);
        });
    }
    let busy = state.working.is_some();
    // Changes not saved: asked before leaving.
    if let Some(path) = state.switching.clone() {
        banner(ui, colors.warning, colors, |ui| {
            ui.label(fill(t.pw_unsaved, &[&dirty]));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t.pw_cancel).clicked() {
                    state.switching = None;
                    state.saving = false;
                }
                if ui.button(t.pw_save_switch).clicked() {
                    action = Some(Action::SaveAndSwitch);
                }
            });
        });
        let _ = path;
    }
    if let Some((path, changed)) = state.removing.clone() {
        banner(ui, colors.error, colors, |ui| {
            let text = if changed {
                t.pw_remove_changed
            } else {
                t.pw_remove_ask
            };
            ui.label(fill(text, &[&short(&path)]));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t.pw_cancel).clicked() {
                    state.removing = None;
                }
                if ui
                    .button(RichText::new(t.pw_remove).color(colors.error))
                    .clicked()
                {
                    action = Some(Action::Remove(path.clone(), changed));
                }
            });
        });
    }
    let list_h = ui.available_height() - 120.0;
    ScrollArea::vertical()
        .id_salt("pw-list")
        .max_height(list_h)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if busy {
                ui.disable();
            }
            for w in &state.list {
                let current = root.is_some_and(|r| same(r, &w.path));
                if let Some(a) = card(ui, w, state.states.get(&w.path), current, t, colors) {
                    action = Some(a);
                }
                ui.add_space(6.0);
            }
        });
    ui.add_space(6.0);
    ui.separator();
    // A new one.
    ui.label(RichText::new(t.pw_new).strong());
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let field = TextEdit::singleline(&mut state.branch)
            .font(FontId::monospace(13.0))
            .hint_text(t.pw_branch_hint)
            .desired_width(260.0)
            .margin(Margin::symmetric(8, 5))
            .ui(ui);
        if state.focus {
            field.request_focus();
            state.focus = false;
        }
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let branch = state.branch.trim().to_owned();
        let exists = state.branches.contains(&branch);
        if !exists {
            ui.label(RichText::new(t.pw_from).color(colors.text_muted));
            egui::ComboBox::from_id_salt("pw-base")
                .selected_text(&state.base)
                .width(140.0)
                .show_ui(ui, |ui| {
                    for b in &state.branches {
                        ui.selectable_value(&mut state.base, b.clone(), b);
                    }
                })
                .response
                .on_hover_text(t.pw_base);
        }
        ui.checkbox(&mut state.open_new, t.pw_open_new);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ok = !branch.is_empty() && !busy;
            if ui
                .add_enabled(
                    ok,
                    egui::Button::new(
                        RichText::new(format!("{}  {}", vyron_panel::icons::ADD, t.pw_create))
                            .color(colors.accent_text),
                    )
                    .fill(colors.accent)
                    .corner_radius(8),
                )
                .clicked()
                || entered && ok
            {
                action = Some(Action::Create);
            }
        });
    });
    let branch = state.branch.trim();
    // While Git makes it, its folder exists already: no other one proposed.
    if !branch.is_empty() && !busy {
        let main = state.list.first().map(|w| w.path.clone());
        let taken = state
            .list
            .iter()
            .any(|w| w.branch.as_deref() == Some(branch));
        let note = if taken {
            t.pw_note_open.to_owned()
        } else if let Some(main) = main {
            let path = short(&worktree::suggested_path(&main, branch));
            if state.branches.iter().any(|b| b == branch) {
                fill(t.pw_note_existing, &[&path])
            } else {
                fill(t.pw_note_new, &[&path])
            }
        } else {
            String::new()
        };
        ui.label(RichText::new(note).size(11.5).color(colors.text_muted));
    }
    action
}

/// A coloured band with a question.
pub fn banner(ui: &mut Ui, color: egui::Color32, colors: &Palette, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(mix(colors.surface, color, 0.14))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(add);
        });
    ui.add_space(6.0);
}

/// A workspace: its branch, its folder, where it stands.
pub fn card(
    ui: &mut Ui,
    w: &Worktree,
    state: Option<&Result<State, String>>,
    current: bool,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let fill_color = if current {
        mix(colors.surface, colors.accent, 0.1)
    } else {
        colors.background
    };
    Frame::new()
        .fill(fill_color)
        .stroke(if current {
            egui::Stroke::new(1.0, mix(colors.surface, colors.accent, 0.6))
        } else {
            egui::Stroke::NONE
        })
        .corner_radius(10)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(vyron_panel::icons::BRANCH).color(colors.accent));
                ui.label(RichText::new(w.name()).strong().monospace());
                if current {
                    chip(ui, t.pw_current, colors.accent, colors);
                }
                if w.main {
                    chip(ui, t.pw_main, colors.text_muted, colors);
                }
                if w.branch.is_none() && !w.bare {
                    chip(ui, t.pw_detached, colors.warning, colors);
                }
                if let Some(why) = &w.locked {
                    chip(ui, t.pw_locked, colors.warning, colors).on_hover_text(why);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w.prunable.is_some() {
                        return;
                    }
                    let changed = matches!(state, Some(Ok(s)) if s.changed > 0);
                    if !w.main
                        && !current
                        && w.locked.is_none()
                        && vyron_panel::chrome::icon_button(
                            ui,
                            vyron_panel::icons::TRASH,
                            t.pw_remove,
                            24.0,
                            false,
                            colors,
                        )
                        .clicked()
                    {
                        action = Some(Action::AskRemove(w.path.clone(), changed));
                    }
                    if !current && ui.button(t.pw_open).clicked() {
                        action = Some(Action::Switch(w.path.clone()));
                    }
                });
            });
            ui.label(
                RichText::new(short(&w.path))
                    .monospace()
                    .size(11.0)
                    .color(colors.text_muted),
            );
            if let Some(why) = &w.prunable {
                ui.label(
                    RichText::new(fill(t.pw_gone, &[why]))
                        .size(11.5)
                        .color(colors.error),
                );
                return;
            }
            match state {
                None => {
                    ui.label(
                        RichText::new(t.pw_reading)
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e.trim()).size(11.5).color(colors.error));
                }
                Some(Ok(s)) => {
                    ui.horizontal_wrapped(|ui| {
                        if s.changed == 0 {
                            ui.label(RichText::new(t.pw_clean).size(11.5).color(colors.success));
                        } else {
                            ui.label(
                                RichText::new(fill(t.pw_changed, &[&s.changed]))
                                    .size(11.5)
                                    .color(colors.warning),
                            );
                        }
                        if s.upstream && (s.ahead > 0 || s.behind > 0) {
                            ui.label(
                                RichText::new(format!("↑{} ↓{}", s.ahead, s.behind))
                                    .size(11.5)
                                    .color(colors.info),
                            )
                            .on_hover_text(fill(t.pw_ahead_behind, &[&s.ahead, &s.behind]));
                        }
                        if !s.subject.is_empty() {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0, |d| d.as_secs() as i64);
                            ui.label(
                                RichText::new(format!(
                                    "· {} · {}",
                                    s.subject,
                                    vyron_panel::ago(t, now - s.when)
                                ))
                                .size(11.5)
                                .color(colors.text_muted),
                            );
                        }
                    });
                }
            }
        });
    action
}
