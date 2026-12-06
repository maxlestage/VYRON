//! Parallel Workspaces: several branches of the project checked out at
//! once, each in its own folder (a Git worktree) with its own tabs — to
//! work on a feature, fix a bug on another, review a third, without
//! stashing nor rebuilding everything (`vyron_git::worktree`).

use crate::look::{Palette, mix};
use crate::modal::{self, chip};
use crate::workbench::Workbench;
use egui::{Align, FontId, Frame, Layout, Margin, RichText, ScrollArea, TextEdit, Ui, Widget};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_git::Repo;
use vyron_git::worktree::{self, State, Worktree};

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
    pub(crate) repo: Option<Repo>,
    pub(crate) reading: Option<Receiver<(PathBuf, Result<State, String>)>>,
}

impl WorkspacesState {
    /// Whether the states are still being read.
    pub fn reading(&self) -> bool {
        self.reading.is_some()
    }
}

/// `path` written short: `~` for the home folder.
fn short(path: &Path) -> String {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    match home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The same folder, links followed.
fn same(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

impl Workbench {
    /// The folder open, if any.
    fn workspace_root(&self) -> Option<PathBuf> {
        self.tree.as_ref().map(|t| t.root().to_path_buf())
    }

    /// Opens Parallel Workspaces: the worktrees of the repository.
    pub(crate) fn show_workspaces(&mut self) {
        self.workspaces.open = true;
        self.workspaces.focus = true;
        self.workspaces.error = None;
        self.workspaces_refresh();
    }

    /// Reads the worktrees again, and where each stands.
    pub(crate) fn workspaces_refresh(&mut self) {
        let t = self.strings();
        let root = self.workspace_root();
        let state = &mut self.workspaces;
        state.repo = root.as_deref().and_then(Repo::discover);
        let Some(repo) = state.repo.clone() else {
            state.list.clear();
            state.error = Some(
                if root.is_none() {
                    t.pw_no_folder
                } else {
                    t.pw_no_repo
                }
                .to_owned(),
            );
            return;
        };
        match repo.worktrees() {
            Ok(list) => state.list = list,
            Err(e) => {
                state.error = Some(e.to_string());
                return;
            }
        }
        state.branches = repo
            .branches()
            .map(|b| {
                b.into_iter()
                    .filter(|b| !b.remote)
                    .map(|b| b.name)
                    .collect()
            })
            .unwrap_or_default();
        if state.base.is_empty() || !state.branches.contains(&state.base) {
            state.base = repo.current_branch().unwrap_or_default();
        }
        // Each state in the background: a large repository is slow.
        let (tx, rx) = channel();
        let paths: Vec<PathBuf> = state
            .list
            .iter()
            .filter(|w| !w.bare && w.prunable.is_none())
            .map(|w| w.path.clone())
            .collect();
        std::thread::spawn(move || {
            for path in paths {
                let result = worktree::state(&path).map_err(|e| e.to_string());
                if tx.send((path, result)).is_err() {
                    break;
                }
            }
        });
        state.reading = Some(rx);
    }

    /// Takes the states read; goes to the workspace waiting for its
    /// changes to be written, once they are.
    pub(crate) fn workspaces_poll(&mut self) {
        if self.workspaces.saving
            && let Some(path) = self.workspaces.switching.clone()
            && self.workspace_dirty() == 0
        {
            self.workspaces.saving = false;
            self.switch_workspace(path);
        }
        let state = &mut self.workspaces;
        let Some(rx) = &state.reading else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok((path, result)) => {
                    state.states.insert(path, result);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    state.reading = None;
                    return;
                }
            }
        }
    }

    /// Goes to another workspace: the tabs of this one are kept for when
    /// it comes back, and those of the other one open.
    pub(crate) fn switch_workspace(&mut self, path: PathBuf) {
        let t = self.strings();
        let Some(root) = self.workspace_root() else {
            self.open_folder(path);
            return;
        };
        if same(&root, &path) {
            return;
        }
        if self.workspace_dirty() > 0 {
            self.workspaces.switching = Some(path);
            return;
        }
        self.workspaces.switching = None;
        // Remembered with the folder, then closed: the other one opens its own.
        self.remember_session();
        let ids: Vec<u64> = self
            .docs
            .iter()
            .filter(|d| d.path.as_ref().is_some_and(|p| p.starts_with(&root)))
            .map(|d| d.id)
            .collect();
        self.close_many(ids);
        // Already remembered: not again, now that its tabs are closed.
        self.tree = None;
        let name = self
            .workspaces
            .list
            .iter()
            .find(|w| same(&w.path, &path))
            .map(Worktree::name)
            .unwrap_or_else(|| path.display().to_string());
        self.open_folder(path);
        self.say(Level::Info, fill(t.pw_switched, &[&name]));
        self.workspaces_refresh();
    }

    /// The documents of the workspace open with changes not saved.
    pub(crate) fn workspace_dirty(&self) -> usize {
        let Some(root) = self.workspace_root() else {
            return 0;
        };
        self.docs
            .iter()
            .filter(|d| d.is_dirty() && d.path.as_ref().is_some_and(|p| p.starts_with(&root)))
            .count()
    }

    /// Saves the changes; the workspace that waited for it opens once
    /// they are written.
    fn switch_after_saving(&mut self) {
        if self.workspaces.switching.is_some() && self.save_all() {
            self.workspaces.saving = true;
        }
    }

    /// Makes a new workspace for the branch typed.
    pub(crate) fn create_workspace(&mut self) {
        let t = self.strings();
        let state = &mut self.workspaces;
        let branch = state.branch.trim().to_owned();
        let Some(repo) = state.repo.clone() else {
            return;
        };
        if !vyron_git::valid_branch_name(&branch) {
            state.error = Some(fill(t.pw_bad_branch, &[&branch]));
            return;
        }
        if let Some(w) = state
            .list
            .iter()
            .find(|w| w.branch.as_deref() == Some(branch.as_str()))
        {
            // Already checked out somewhere: go there.
            let path = w.path.clone();
            state.branch.clear();
            self.switch_workspace(path);
            return;
        }
        let main = state
            .list
            .first()
            .map(|w| w.path.clone())
            .unwrap_or_else(|| repo.root().to_path_buf());
        let path = worktree::suggested_path(&main, &branch);
        let new = !state.branches.contains(&branch);
        let base = (new && !state.base.is_empty()).then(|| state.base.clone());
        match repo.add_worktree(&path, &branch, new, base.as_deref()) {
            Ok(()) => {
                state.branch.clear();
                state.error = None;
                let open = state.open_new;
                self.say(Level::Info, fill(t.pw_created, &[&branch, &short(&path)]));
                if open {
                    self.switch_workspace(path);
                } else {
                    self.workspaces_refresh();
                }
            }
            Err(e) => state.error = Some(e.to_string()),
        }
    }

    /// Removes a workspace: its folder, and Git forgets it.
    fn remove_workspace(&mut self, path: PathBuf, force: bool) {
        let t = self.strings();
        let state = &mut self.workspaces;
        state.removing = None;
        let Some(repo) = state.repo.clone() else {
            return;
        };
        match repo.remove_worktree(&path, force) {
            Ok(()) => {
                state.states.remove(&path);
                self.say(Level::Info, fill(t.pw_removed, &[&short(&path)]));
                self.workspaces_refresh();
            }
            Err(e) => self.workspaces.error = Some(e.to_string()),
        }
    }
}

enum Action {
    Switch(PathBuf),
    AskRemove(PathBuf, bool),
    Remove(PathBuf, bool),
    Create,
    SaveAndSwitch,
    Refresh,
}

/// Shows the window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.workspaces.open {
        return;
    }
    if wb.workspaces.reading() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let root = wb.workspace_root();
    let dirty = wb.workspace_dirty();
    if wb.workspaces.saving {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    let state = &mut wb.workspaces;
    let subtitle = match state.list.len() {
        0 => String::new(),
        1 => t.pw_one.to_owned(),
        n => fill(t.pw_count, &[&n]),
    };
    let mut action = None;
    let header = modal::show(
        ctx,
        "vyron-workspaces",
        t,
        colors,
        (crate::icons::WORKTREE, t.pw_title, &subtitle),
        (820.0, 640.0),
        Some(t.pw_refresh),
        |ui| action = contents(ui, state, root.as_deref(), dirty, t, colors),
    );
    if header.refresh {
        action = Some(Action::Refresh);
    }
    match action {
        Some(Action::Switch(path)) => wb.switch_workspace(path),
        Some(Action::AskRemove(path, changed)) => wb.workspaces.removing = Some((path, changed)),
        Some(Action::Remove(path, force)) => wb.remove_workspace(path, force),
        Some(Action::Create) => wb.create_workspace(),
        Some(Action::SaveAndSwitch) => wb.switch_after_saving(),
        Some(Action::Refresh) => wb.workspaces_refresh(),
        None => {}
    }
    if header.close {
        if wb.workspaces.removing.is_some() || wb.workspaces.switching.is_some() {
            wb.workspaces.removing = None;
            wb.workspaces.switching = None;
            wb.workspaces.saving = false;
        } else {
            wb.workspaces.open = false;
        }
    }
}

fn contents(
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
            let ok = !branch.is_empty();
            if ui
                .add_enabled(
                    ok,
                    egui::Button::new(
                        RichText::new(format!("{}  {}", crate::icons::ADD, t.pw_create))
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
    if !branch.is_empty() {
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
fn banner(ui: &mut Ui, color: egui::Color32, colors: &Palette, add: impl FnOnce(&mut Ui)) {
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
fn card(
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
                ui.label(RichText::new(crate::icons::BRANCH).color(colors.accent));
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
                        && crate::chrome::icon_button(
                            ui,
                            crate::icons::TRASH,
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
                                    crate::git::ago(t, now - s.when)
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
