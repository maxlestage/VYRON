//! Parallel Workspaces: several branches of the project checked out at
//! once, each in its own folder (a Git worktree) with its own tabs — to
//! work on a feature, fix a bug on another, review a third, without
//! stashing nor rebuilding everything (`vyron_git::worktree`).

use egui::{
    Align, FontId, Frame, Label, Layout, Margin, RichText, ScrollArea, TextEdit, TextStyle, Ui,
    Widget,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::process::unmarked;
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
    /// The project it is for, once left: it ends there, and names it.
    pub left: Option<PathBuf>,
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

/// The room for the two answers to a question, in the longest language.
const ANSWERS: f32 = 220.0;

/// `path` written short: `~` for the home folder.
pub fn short(path: &Path) -> String {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    short_from(path, home.as_deref())
}

fn short_from(path: &Path, home: Option<&Path>) -> String {
    let path = unmarked(path);
    let inside = home.and_then(|home| path.strip_prefix(unmarked(home)).ok());
    match inside {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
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
            ui.add(Label::new(text).wrap());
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
            let text = fill(text, &[&short(&path)]);
            let mut answers = |ui: &mut Ui| {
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
            };
            // Beside a long path, the answers would be out of the window.
            let font = TextStyle::Body.resolve(ui.style());
            let line = ui.painter().layout_no_wrap(text.clone(), font, colors.text);
            if line.size().x + ANSWERS < ui.available_width() {
                ui.label(text);
                answers(ui);
            } else {
                ui.vertical(|ui| {
                    ui.add(Label::new(text).wrap());
                    ui.horizontal(answers);
                });
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::{commit, git, repository};
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn a_folder_is_shown_from_that_of_the_person() {
        let home = std::env::temp_dir();
        let from_home = |path: &Path| short_from(path, Some(&home));
        let shop = Path::new("~").join("src").join("shop");
        assert_eq!(
            from_home(&home.join("src").join("shop")),
            shop.display().to_string()
        );
        assert_eq!(short_from(Path::new("shop"), None), "shop");
        if cfg!(windows) {
            // As the disk names it, beside a home as a person does.
            assert_eq!(from_home(Path::new(r"\\?\D:\shop")), r"D:\shop");
            let home = Some(Path::new(r"C:\Users\nora"));
            let shop = Path::new(r"\\?\C:\Users\nora\shop");
            assert_eq!(short_from(shop, home), r"~\shop");
        }
    }

    /// Reads the workspaces again, as the window does.
    fn read(state: &mut WorkspacesState) {
        let repo = state.repo.as_ref().expect("a repository");
        state.list = repo.worktrees().unwrap();
        let read = |w: &Worktree| {
            let state = worktree::state(&w.path).map_err(|e| e.to_string());
            (w.path.clone(), state)
        };
        state.states = state.list.iter().map(read).collect();
        let branches = repo.branches().unwrap();
        state.branches = branches.into_iter().map(|b| b.name).collect();
    }

    #[test]
    fn each_workspace_says_where_it_stands_and_is_opened_made_and_removed() {
        let folder = Folder::with(&[("app/main.rs", "fn main() {}\n")]);
        let root = folder.0.join("app");
        let repo = repository(&root);
        commit(&root, 4, "Start the project");
        git(&root, 0, &["branch", "docs"]);
        let main = repo.worktrees().unwrap()[0].path.clone();
        let login = worktree::suggested_path(&main, "feature/login");
        repo.add_worktree(&login, "feature/login", true, None)
            .unwrap();
        commit_in(&login);
        std::fs::write(login.join("main.rs"), "fn main() { login() }\n").unwrap();
        let mut view = WorkspacesState {
            open: true,
            base: "main".into(),
            repo: Some(repo),
            ..Default::default()
        };
        read(&mut view);

        let mut stage = Stage::with(Fake::on(&root), view, |ui, state, host, t, colors| {
            let root = host.root.clone();
            match contents(ui, state, root.as_deref(), 0, t, colors) {
                Some(Action::Switch(path)) => host.opened.push(path),
                Some(Action::AskRemove(path, changed)) => state.removing = Some((path, changed)),
                Some(Action::Remove(path, changed)) => {
                    state.removing = None;
                    let repo = state.repo.as_ref().expect("a repository");
                    repo.remove_worktree(&path, changed).unwrap();
                    read(state);
                }
                Some(Action::Create) => {
                    let branch = std::mem::take(&mut state.branch);
                    let path = worktree::suggested_path(&state.list[0].path, &branch);
                    let new = !state.branches.contains(&branch);
                    let repo = state.repo.as_ref().expect("a repository");
                    repo.add_worktree(&path, &branch, new, Some(&state.base))
                        .unwrap();
                    read(state);
                }
                _ => {}
            }
            false
        });
        let login = stage.view().list[1].path.clone();
        stage.assert_shows(&[
            "feature/login",
            &short(&main),
            &short(&login),
            "Nothing changed",
            "· Start the project · 4 days ago",
            "Files changed: 1",
            "· Ask for a password · 2 days ago",
        ]);
        // Only the other one can be opened.
        let texts = stage.texts();
        let count = |what: &str| texts.iter().filter(|t| *t == what).count();
        assert_eq!((count("open"), count("Open")), (1, 1));
        stage.click("Open");
        assert_eq!(stage.host().opened, std::slice::from_ref(&login));

        // Removing it warns that its changes would be lost.
        let warning = format!("{} has uncommitted changes", short(&login));
        stage.click(vyron_panel::icons::TRASH);
        stage.assert_shows(&[&warning]);
        stage.click("Cancel");
        stage.assert_hides(&[&warning]);
        assert!(login.join("main.rs").exists());
        stage.click(vyron_panel::icons::TRASH);
        stage.click("Remove");
        assert!(!login.exists());
        stage.assert_hides(&[&short(&login), "Files changed", &warning]);

        // The form says what the name written gives.
        stage.write("Branch, for example feature/login", "main");
        stage.assert_shows(&["This branch already has its workspace"]);
        stage.view().branch = "docs".into();
        stage.draw();
        let docs = short(&worktree::suggested_path(&main, "docs"));
        stage.assert_shows(&[&format!("Existing branch, checked out in {docs}")]);
        stage.view().branch = "feature/pay".into();
        stage.draw();
        let pay = worktree::suggested_path(&main, "feature/pay");
        stage.assert_shows(&[&format!("New branch, checked out in {}", short(&pay))]);
        stage.click(&format!("{}  Create", vyron_panel::icons::ADD));
        assert!(pay.join("main.rs").exists());
        stage.assert_shows(&["feature/pay", &short(&pay)]);
    }

    /// A commit in the workspace of the login.
    fn commit_in(path: &Path) {
        std::fs::write(path.join("login.rs"), "fn login() {}\n").unwrap();
        commit(path, 2, "Ask for a password");
    }

    #[test]
    fn a_workspace_whose_folder_is_gone_or_unread_says_so() {
        let at = |path: &str| Worktree {
            path: PathBuf::from(path),
            head: Some("a1b2c3d4e5f6".into()),
            branch: None,
            main: false,
            bare: false,
            locked: None,
            prunable: None,
        };
        let gone = Worktree {
            prunable: Some("no such folder".into()),
            branch: Some("old".into()),
            ..at("gone")
        };
        let locked = Worktree {
            locked: Some("on a USB key".into()),
            ..at("key")
        };
        let ahead = State {
            ahead: 2,
            behind: 1,
            upstream: true,
            ..State::default()
        };
        let cards = [
            (gone, None),
            (locked, Some(Err("not a repository".to_owned()))),
            (at("reading"), None),
            (at("ahead"), Some(Ok(ahead))),
        ];
        let stage = Stage::with(Fake::default(), cards, |ui, cards, _, t, colors| {
            for (w, state) in cards {
                card(ui, w, state.as_ref(), false, t, colors);
            }
            false
        });
        stage.assert_shows(&[
            "Folder not found (no such folder)",
            "not a repository",
            "Reading…",
            "↑2 ↓1",
            "a1b2c3d4",
            "locked",
        ]);
        let texts = stage.texts();
        let count = |what: &str| texts.iter().filter(|t| *t == what).count();
        assert_eq!(count("detached"), 3);
        // The one gone is not opened; the one locked is not removed.
        assert_eq!(count("Open"), 3);
        assert_eq!(count(vyron_panel::icons::TRASH), 2);
    }
}
