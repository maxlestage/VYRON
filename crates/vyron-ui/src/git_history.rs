//! Git History: the commits of every branch, drawn as a graph — a lane
//! for each line of work, joined where branches part and merge. A commit
//! chosen shows its message, its files and their changes; a branch can be
//! made there, the commit undone or brought onto the current branch.

use crate::look::Palette;
use crate::modal;
use crate::workbench::Workbench;
use egui::{RichText, TextEdit, vec2};
use std::path::PathBuf;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::project::Job;
use vyron_git::Repo;
use vyron_git::history::Ref;
pub use vyron_panels::git_history::*;

impl Workbench {
    /// The project is left: its commits are not acted on from another one.
    pub(crate) fn git_history_leave(&mut self) {
        self.git.history = GitHistoryState {
            open: self.git.history.open,
            only_head: self.git.history.only_head,
            ..GitHistoryState::default()
        };
    }

    /// Opens Git History and reads the commits.
    pub(crate) fn show_git_history(&mut self) {
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            let t = self.strings();
            self.say(Level::Info, t.git_no_folder.to_owned());
            return;
        };
        let h = &mut self.git.history;
        if h.repo.as_ref().is_some_and(|r| !root.starts_with(r.root())) {
            *h = GitHistoryState::default();
        }
        h.open = true;
        self.git_history_read(root);
    }

    fn git_history_read(&mut self, root: PathBuf) {
        let only_head = self.git.history.only_head;
        let wake = self.waker();
        let elsewhere = self.is_ssh();
        let read = move || {
            let Some(repo) = Repo::discover(&root) else {
                return Err(String::new());
            };
            repo.history(LIMIT, !only_head).map_err(|e| e.to_string())
        };
        self.git.history.job = Some(Job::start(
            move |_| match elsewhere {
                true => vyron_git::elsewhere::reading(read),
                false => read(),
            },
            wake,
        ));
        if self.git.history.repo.is_none() {
            self.git.history.repo = self.git.state.repo.clone();
        }
    }

    /// Takes what the reading found; reads again after an action of Git.
    pub(crate) fn git_history_poll(&mut self) {
        let elsewhere = self.is_ssh();
        let h = &mut self.git.history;
        let state = &self.git.state;
        if h.reload && state.action_running() {
            return;
        }
        // On another computer, what the next reading of its state will say.
        if h.reload && elsewhere && (state.stale || state.job.is_some()) {
            return;
        }
        if h.reload {
            h.reload = false;
            let stopped = match elsewhere {
                true => state.status.as_ref().is_some_and(|s| s.operation.is_some()),
                false => h.repo.as_ref().is_some_and(|r| r.operation().is_some()),
            };
            // Stopped on a conflict: the Git view has the ways out.
            if h.open && stopped {
                h.open = false;
                self.queue.push(vyron_core::CommandId::ShowGit);
                return;
            }
            if let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) {
                self.git_history_read(root);
            }
            return;
        }
        let Some(read) = h.job.as_ref().and_then(Job::answer) else {
            return;
        };
        h.job = None;
        match read {
            Err(e) if e.is_empty() => h.no_repo = true,
            Err(e) => h.error = Some(e),
            Ok(commits) => {
                h.no_repo = false;
                h.error = None;
                h.rows = vyron_git::history::lay_out(&commits);
                h.commits = commits;
                if h.repo.is_none() {
                    h.repo = self.git.state.repo.clone();
                }
                // The commit chosen may be gone (another branch shown).
                if let Some(hash) = &h.selected
                    && !h.commits.iter().any(|c| &c.hash == hash)
                {
                    h.selected = None;
                    h.detail = None;
                }
            }
        }
    }

    /// Chooses a commit: its message and its files are read.
    fn git_history_select(&mut self, hash: String) {
        let h = &mut self.git.history;
        h.confirm = None;
        let (Some(repo), Some(c)) = (&h.repo, h.commits.iter().find(|c| c.hash == hash)) else {
            return;
        };
        let (repo, c) = (repo.clone(), c.clone());
        let read = move |repo: &Repo| Detail {
            message: repo
                .commit_message(&c.hash)
                .unwrap_or_else(|| c.subject.clone()),
            files: repo.commit_files(&c),
            hash: c.hash,
            diff: None,
        };
        self.git_read(("commit", hash), repo, read, |wb, detail| {
            let h = &mut wb.git.history;
            h.selected = Some(detail.hash.clone());
            h.detail = Some(detail);
        });
    }

    /// Prepares an interactive rebase from the commit chosen to the last of
    /// the branch.
    fn git_history_plan(&mut self) {
        let t = self.strings();
        if let Some(p) = self.ssh.project() {
            let text = fill(t.ss_git_rebase, &[&p.computer()]);
            self.say(Level::Info, text);
            return;
        }
        let h = &mut self.git.history;
        let (Some(repo), Some(from)) = (&h.repo, &h.selected) else {
            return;
        };
        let Some((hashes, base)) = repo.rebase_range(from) else {
            self.say(Level::Warn, t.rb_not_here.to_owned());
            return;
        };
        let steps = hashes
            .into_iter()
            .map(|hash| {
                let known = h.commits.iter().find(|c| c.hash == hash);
                let subject = match known {
                    Some(c) => c.subject.clone(),
                    None => repo
                        .commit_message(&hash)
                        .and_then(|m| m.lines().next().map(str::to_owned))
                        .unwrap_or_default(),
                };
                PlanStep {
                    short: hash.chars().take(7).collect(),
                    hash,
                    subject,
                    kind: Kind::Pick,
                    message: String::new(),
                }
            })
            .collect();
        h.plan = Some(Plan { base, steps });
    }

    /// Runs the interactive rebase prepared.
    fn git_history_rebase(&mut self) {
        if self.online_refuses(|t| t.ol_no_rewrite) {
            return;
        }
        let t = self.strings();
        let Some(plan) = &self.git.history.plan else {
            return;
        };
        let Ok(steps) = plan.steps() else {
            return;
        };
        if let Some(status) = &self.git.state.status {
            if status.operation.is_some() {
                self.say(Level::Warn, t.rb_busy.to_owned());
                return;
            }
            if !status.files.is_empty() {
                self.say(Level::Warn, t.gh_dirty.to_owned());
                return;
            }
        }
        let base = plan.base.clone();
        let count = steps.len();
        self.git_run(
            move |r| match r.rebase_interactive(base.as_deref(), &steps) {
                Ok(()) => Ok(fill(t.rb_done, &[&count])),
                // Stopped on a conflict: the Git view takes it from there.
                Err(_) if r.operation().is_some() => Ok(t.op_stopped.to_owned()),
                Err(e) => Err(e),
            },
        );
        let h = &mut self.git.history;
        h.plan = None;
        h.selected = None;
        h.detail = None;
        h.reload = true;
    }

    /// Shows the changes of a file of the commit chosen.
    fn git_history_diff(&mut self, path: PathBuf) {
        // An old version that is only online would seem to be empty.
        if self.online_needs_files() {
            return;
        }
        let h = &self.git.history;
        let (Some(repo), Some(detail)) = (&h.repo, &h.detail) else {
            return;
        };
        let Some(c) = h.commits.iter().find(|c| c.hash == detail.hash) else {
            return;
        };
        let (repo, c, hash) = (repo.clone(), c.clone(), c.hash.clone());
        let of = format!("{hash} {}", path.display());
        let read = move |repo: &Repo| {
            let rel = path.to_string_lossy().replace('\\', "/");
            let text = |hash: Option<&String>| -> Vec<String> {
                hash.and_then(|h| repo.bytes_at(h, &rel))
                    .map(|b| crate::git::split_lines(&vyron_filesystem::text::text_of(&b)))
                    .unwrap_or_default()
            };
            let old = text(c.parents.first());
            let new = text(Some(&c.hash));
            let hunks = vyron_git::diff_lines(&old, &new);
            let lines = vyron_git::unified(&hunks, old.len(), new.len(), 3);
            FileDiff {
                path,
                old,
                new,
                lines,
            }
        };
        self.git_read(("change", of), repo, read, move |wb, diff| {
            let detail = wb.git.history.detail.as_mut();
            if let Some(detail) = detail.filter(|detail| detail.hash == hash) {
                detail.diff = Some(diff);
            }
        });
    }

    /// Runs an action on the commit chosen; the history is read again
    /// after it.
    fn git_history_act(&mut self, action: Risky) {
        if self.online_refuses(|t| t.ol_no_rewrite) {
            return;
        }
        let Some(hash) = self.git.history.selected.clone() else {
            return;
        };
        let t = self.strings();
        if self
            .git
            .state
            .status
            .as_ref()
            .is_some_and(|s| !s.files.is_empty())
        {
            self.say(Level::Warn, t.gh_dirty.to_owned());
            return;
        }
        if self.git.history.confirm != Some(action) {
            self.git.history.confirm = Some(action);
            return;
        }
        self.git.history.confirm = None;
        let short: String = hash.chars().take(7).collect();
        self.git_run(move |r| match action {
            Risky::Revert => r.revert(&hash).map(|_| fill(t.gh_reverted, &[&short])),
            Risky::CherryPick => r.cherry_pick(&hash).map(|_| fill(t.gh_picked, &[&short])),
        });
        self.git.history.reload = true;
    }

    /// Makes a branch at the commit chosen, and checks it out.
    fn git_history_branch(&mut self) {
        if self.online_refuses(|t| t.ol_no_switch) {
            return;
        }
        let t = self.strings();
        let name = self.git.history.branch_name.trim().to_owned();
        let Some(hash) = self.git.history.selected.clone() else {
            return;
        };
        if !vyron_git::valid_branch_name(&name) {
            self.say(Level::Warn, t.branch_bad_name.to_owned());
            return;
        }
        let short: String = hash.chars().take(7).collect();
        self.git_run(move |r| {
            r.branch_at(&name, &hash)
                .map(|_| fill(t.gh_branch_created, &[&name, &short]))
        });
        self.git.history.branch_name.clear();
        self.git.history.reload = true;
    }
}

/// The window of Git History.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.git.history.open {
        return;
    }
    let mut asked = Asked::default();
    let no_repo = wb.git_no_repo(t.git_not_repo);
    let h = &mut wb.git.history;
    let branches: usize = h
        .commits
        .iter()
        .flat_map(|c| &c.refs)
        .filter(|r| matches!(r, Ref::Branch(..)))
        .count();
    let subtitle = if h.commits.is_empty() {
        String::new()
    } else {
        let summary = if branches == 1 {
            t.gh_summary_one
        } else {
            t.gh_summary
        };
        fill(summary, &[&h.commits.len(), &branches])
    };
    let header = modal::show(
        ctx,
        "vyron-git-history",
        t,
        colors,
        (crate::icons::HISTORY, t.gh_title, &subtitle),
        (1240.0, 800.0),
        Some(t.pw_refresh),
        |ui| {
            if h.no_repo {
                ui.label(RichText::new(&no_repo).color(colors.text_muted));
                return;
            }
            if let Some(e) = &h.error {
                ui.label(RichText::new(e).color(colors.error));
            }
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut h.find)
                        .hint_text(t.gh_find_hint)
                        .desired_width(360.0),
                );
                let mut all = !h.only_head;
                if ui
                    .checkbox(&mut all, t.gh_all)
                    .on_hover_text(t.gh_all_help)
                    .changed()
                {
                    h.only_head = !all;
                    asked.reread = true;
                }
                if h.reading() {
                    crate::spinner::spinner(ui);
                    ui.label(
                        RichText::new(t.gh_reading)
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                } else if h.commits.len() >= LIMIT {
                    ui.label(
                        RichText::new(fill(t.gh_limit, &[&LIMIT]))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                }
            });
            ui.add_space(6.0);
            if h.commits.is_empty() {
                if !h.reading() {
                    ui.label(RichText::new(t.gh_empty).color(colors.text_muted));
                }
                return;
            }
            let height = ui.available_height();
            let list_width = (ui.available_width() * 0.56).max(420.0);
            ui.horizontal_top(|ui| {
                let down = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(vec2(list_width, height), down, |ui| {
                    ui.set_width(list_width);
                    list(ui, h, list_width, t, colors, &mut asked);
                });
                ui.separator();
                let rest = ui.available_width();
                ui.allocate_ui_with_layout(vec2(rest, height), down, |ui| {
                    ui.set_width(rest);
                    if h.plan.is_some() {
                        plan(ui, h, t, colors, &mut asked);
                    } else {
                        detail(ui, h, t, colors, &mut asked);
                    }
                });
            });
        },
    );
    if let Some(hash) = asked.select {
        wb.git_history_select(hash);
    }
    if let Some(path) = asked.diff {
        wb.git_history_diff(path);
    }
    if let Some(text) = asked.copy {
        ctx.copy_text(text.clone());
        wb.say(Level::Info, fill(t.gh_copied, &[&text]));
    }
    if let Some(action) = asked.act {
        wb.git_history_act(action);
    }
    if asked.branch {
        wb.git_history_branch();
    }
    if asked.plan {
        wb.git_history_plan();
    }
    if asked.rebase {
        wb.git_history_rebase();
    }
    if (header.refresh || asked.reread)
        && let Some(root) = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf())
    {
        wb.git_history_read(root);
    }
    if let Some(path) = asked.open
        && let Some(root) = wb.git.history.repo.as_ref().map(|r| r.root().to_path_buf())
    {
        wb.git.history.open = false;
        wb.open_path(root.join(path));
        return;
    }
    if header.close {
        wb.git.history.open = false;
        wb.focus_editor = true;
    }
}
