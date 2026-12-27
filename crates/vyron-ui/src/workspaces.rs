//! Parallel Workspaces: several branches of the project checked out at
//! once, each in its own folder (a Git worktree) with its own tabs — to
//! work on a feature, fix a bug on another, review a third, without
//! stashing nor rebuilding everything (`vyron_git::worktree`).

use crate::look::Palette;
use crate::modal;
use crate::workbench::Workbench;
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::DocumentId;
use vyron_filesystem::project::Job;
use vyron_git::Repo;
use vyron_git::worktree::{self, Worktree};
use vyron_panel::task::{Ended, Task};
pub use vyron_panels::workspaces::*;

impl Workbench {
    /// The folder open, if any.
    fn workspace_root(&self) -> Option<PathBuf> {
        self.explorer.tree.as_ref().map(|t| t.root().to_path_buf())
    }

    /// Opens Parallel Workspaces: the worktrees of the repository.
    pub(crate) fn show_workspaces(&mut self) {
        self.project.workspaces.open = true;
        self.project.workspaces.focus = true;
        self.project.workspaces.error = None;
        self.workspaces_refresh();
    }

    /// Reads the worktrees again, and where each stands.
    pub(crate) fn workspaces_refresh(&mut self) {
        let t = self.strings();
        let root = self.workspace_root();
        let state = &mut self.project.workspaces;
        state.repo = root.as_deref().and_then(Repo::discover);
        let Some(repo) = state.repo.clone() else {
            let held = root
                .as_deref()
                .and_then(vyron_git::trust::waiting_repository)
                .map(|r| match self.app.restricted {
                    true => t.git_waits_help.to_owned(),
                    false => fill(t.git_repo_held, &[&crate::trust::readable(&r)]),
                });
            state.list.clear();
            state.error = Some(match held {
                Some(held) => held,
                None if root.is_none() => t.pw_no_folder.to_owned(),
                None => t.pw_no_repo.to_owned(),
            });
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
        let paths: Vec<PathBuf> = state
            .list
            .iter()
            .filter(|w| !w.bare && w.prunable.is_none())
            .map(|w| w.path.clone())
            .collect();
        state.reading = Some(Task::spawn("vyron-workspaces", &self.repaint, move |w| {
            for path in paths {
                if w.stopped() {
                    break;
                }
                let result = worktree::state(&path).map_err(|e| e.to_string());
                w.send((path, result));
            }
        }));
    }

    /// Takes the states read; goes to the workspace waiting for its
    /// changes to be written, once they are.
    pub(crate) fn workspaces_poll(&mut self) {
        if self.project.workspaces.saving
            && let Some(path) = self.project.workspaces.switching.clone()
            && self.workspace_dirty() == 0
        {
            self.project.workspaces.saving = false;
            self.switch_workspace(path);
        }
        let over = self
            .project
            .workspaces
            .working
            .as_ref()
            .and_then(|w| w.job.answer());
        if let Some(result) = over
            && let Some(working) = self.project.workspaces.working.take()
        {
            match &working.left {
                Some(left) => self.workspace_done_in(left, working.work, result),
                None => self.workspace_done(working.work, result),
            }
        }
        let state = &mut self.project.workspaces;
        let Some(reading) = &mut state.reading else {
            return;
        };
        state.states.extend(reading.items());
        let Some(ended) = reading.poll() else {
            return;
        };
        state.reading = None;
        if ended == Ended::Lost {
            let t = self.strings();
            self.say(Level::Error, fill(t.task_lost, &[&t.pw_title]));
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
            self.project.workspaces.switching = Some(path);
            return;
        }
        self.project.workspaces.switching = None;
        // Remembered with the folder, then closed: the other one opens its own.
        self.remember_session();
        let ids: Vec<DocumentId> = self
            .docs
            .iter()
            .filter(|d| d.path.as_ref().is_some_and(|p| p.starts_with(&root)))
            .map(|d| d.id)
            .collect();
        self.close_many(ids);
        let name = self
            .project
            .workspaces
            .list
            .iter()
            .find(|w| same(&w.path, &path))
            .map(Worktree::name)
            .unwrap_or_else(|| crate::trust::readable(&path));
        self.say_left(Some(&path));
        // Already remembered: not again, now that its tabs are closed.
        self.explorer.tree = None;
        // A worktree of a repository trusted is trusted too.
        if !self.app.restricted {
            let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            self.state.trust(&canonical);
        }
        self.open_folder(path);
        self.say(Level::Info, fill(t.pw_switched, &[&name]));
    }

    /// The project in `left` is left: its workspaces are not those of the
    /// next one, nor gone to from there. One being made or removed ends.
    pub(crate) fn workspaces_leave(&mut self, left: &std::path::Path) {
        let before = std::mem::take(&mut self.project.workspaces);
        self.project.workspaces = WorkspacesState {
            open: before.open,
            open_new: before.open_new,
            working: before.working.map(|working| Working {
                left: Some(working.left.unwrap_or_else(|| left.to_path_buf())),
                ..working
            }),
            ..WorkspacesState::default()
        };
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
        if self.project.workspaces.switching.is_some() && self.save_all() {
            self.project.workspaces.saving = true;
        }
    }

    /// Makes a new workspace for the branch typed.
    pub(crate) fn create_workspace(&mut self) {
        let t = self.strings();
        let state = &mut self.project.workspaces;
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
        state.error = None;
        let open = state.open_new;
        let work = Work::Create {
            branch: branch.clone(),
            path: path.clone(),
            open,
        };
        self.workspace_job(work, move |_| {
            repo.add_worktree(&path, &branch, new, base.as_deref())
                .map_err(|e| e.to_string())
        });
    }

    /// Starts what Git does for a workspace on its own thread.
    fn workspace_job(
        &mut self,
        work: Work,
        run: impl FnOnce(&std::sync::atomic::AtomicBool) -> Result<(), String> + Send + 'static,
    ) {
        let job = Job::start(run, self.waker());
        self.project.workspaces.working = Some(Working {
            work,
            job,
            since: std::time::Instant::now(),
            left: None,
        });
    }

    /// Says how the making or removing of a workspace went.
    fn workspace_done(&mut self, work: Work, result: Result<(), String>) {
        let t = self.strings();
        match (work, result) {
            (Work::Create { branch, path, open }, Ok(())) => {
                self.project.workspaces.branch.clear();
                self.say(Level::Info, fill(t.pw_created, &[&branch, &short(&path)]));
                if open {
                    self.switch_workspace(path);
                } else {
                    self.workspaces_refresh();
                }
            }
            (Work::Remove(path), Ok(())) => {
                self.project.workspaces.states.remove(&path);
                self.say(Level::Info, fill(t.pw_removed, &[&short(&path)]));
                self.workspaces_refresh();
            }
            (_, Err(e)) => self.project.workspaces.error = Some(e),
        }
    }

    /// The same, in the project in `left`, which was left meanwhile: the
    /// person is not taken there, and the trust of the folder open now says
    /// nothing of it.
    fn workspace_done_in(
        &mut self,
        left: &std::path::Path,
        work: Work,
        result: Result<(), String>,
    ) {
        let t = self.strings();
        let (level, text) = match (work, result) {
            (Work::Create { branch, path, .. }, Ok(())) => {
                let made = fill(t.pw_created, &[&branch, &short(&path)]);
                (Level::Info, made)
            }
            (Work::Remove(path), Ok(())) => (Level::Info, fill(t.pw_removed, &[&short(&path)])),
            (_, Err(e)) => (Level::Error, e),
        };
        let name = vyron_core::paths::name_of(left);
        self.say(level, fill(t.in_project, &[&name, &text]));
        // Back in it, or in another of its workspaces: the list changed.
        if self.project.workspaces.open {
            self.workspaces_refresh();
        }
    }

    /// Removes a workspace: its folder, and Git forgets it.
    fn remove_workspace(&mut self, path: PathBuf, force: bool) {
        let state = &mut self.project.workspaces;
        state.removing = None;
        let Some(repo) = state.repo.clone() else {
            return;
        };
        let gone = path.clone();
        // What is measured there goes on once the workspace is left.
        let runs = self.runs.clone();
        runs.stop_in(&gone);
        self.workspace_job(Work::Remove(path), move |_| {
            runs.wait_stopped(&gone, std::time::Duration::from_secs(10));
            repo.remove_worktree(&gone, force)
                .map_err(|e| e.to_string())
        });
    }
}

/// Shows the window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.project.workspaces.open {
        return;
    }
    if wb.project.workspaces.reading() || wb.project.workspaces.working() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let root = wb.workspace_root();
    let dirty = wb.workspace_dirty();
    if wb.project.workspaces.saving {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    let state = &mut wb.project.workspaces;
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
    if wb.project.workspaces.working() && !matches!(action, Some(Action::Refresh)) {
        // One thing at a time: Git holds the repository.
        action = None;
    }
    match action {
        Some(Action::Switch(path)) => wb.switch_workspace(path),
        Some(Action::AskRemove(path, changed)) => {
            wb.project.workspaces.removing = Some((path, changed))
        }
        Some(Action::Remove(path, force)) => wb.remove_workspace(path, force),
        Some(Action::Create) => wb.create_workspace(),
        Some(Action::SaveAndSwitch) => wb.switch_after_saving(),
        Some(Action::Refresh) => wb.workspaces_refresh(),
        None => {}
    }
    if header.close {
        if wb.project.workspaces.removing.is_some() || wb.project.workspaces.switching.is_some() {
            wb.project.workspaces.removing = None;
            wb.project.workspaces.switching = None;
            wb.project.workspaces.saving = false;
        } else {
            wb.project.workspaces.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_makes_and_removes_a_workspace_beside_the_interface() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let gone = PathBuf::from("/p/app-fix");
        let (go, wait) = std::sync::mpsc::channel::<()>();
        wb.workspace_job(Work::Remove(gone.clone()), move |_| {
            let _ = wait.recv();
            Ok(())
        });
        // Git still at work: the interface goes on, and says it.
        std::thread::sleep(std::time::Duration::from_millis(20));
        wb.workspaces_poll();
        assert!(wb.project.workspaces.working());
        assert!(wb.is_busy());
        // Over: said once, and nothing left running.
        go.send(()).unwrap();
        let start = std::time::Instant::now();
        while wb.project.workspaces.working() && start.elapsed().as_secs() < 10 {
            wb.workspaces_poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!wb.project.workspaces.working());
        let said = wb.message().map(|m| m.text.clone()).unwrap_or_default();
        assert_eq!(said, format!("Workspace removed: {}", short(&gone)));

        // A failure is shown in the window.
        let work = Work::Create {
            branch: "fix".into(),
            path: PathBuf::from("/p/app-fix"),
            open: true,
        };
        wb.workspace_job(work, |_| Err("fatal: 'fix' is already used".into()));
        let start = std::time::Instant::now();
        while wb.project.workspaces.working() && start.elapsed().as_secs() < 10 {
            wb.workspaces_poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let error = wb.project.workspaces.error.as_deref();
        assert_eq!(error, Some("fatal: 'fix' is already used"));
    }
}
