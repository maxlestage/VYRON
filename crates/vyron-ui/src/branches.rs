//! Merging a branch in the one checked out, and deleting one: chosen in the
//! palette, with what would be lost told before.

use crate::git::Touch;
use crate::palette::Mode;
use crate::workbench::Workbench;
use egui::{Color32, Id, RichText};
use vyron_core::i18n::{Strings, fill};
use vyron_core::log::Level;
use vyron_git::branches::{Leaving, Merged};
use vyron_git::{GitError, Repo};
use vyron_panel::look::Palette;

impl Workbench {
    /// Lists the branches in the palette, to merge one or to delete one.
    pub(crate) fn git_pick_branch(&mut self, mode: Mode) {
        if self.app.palette.take_if(|p| p.mode == mode).is_some() {
            return;
        }
        let t = self.strings();
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        if self.git_in_operation() {
            self.say(Level::Warn, t.br_busy.to_owned());
            return;
        }
        self.open_palette(mode);
        let list = move |repo: &Repo| match mode {
            Mode::MergeBranch => repo.every_branch(),
            _ => repo.branches(),
        };
        let read = ("branches", format!("{mode:?}"));
        self.git_read(read, repo, list, move |wb, list| match list {
            Ok(list) => {
                wb.git.state.branches = list;
                let none = match mode {
                    Mode::MergeBranch => t.br_merge_none,
                    _ => t.br_delete_none,
                };
                let chosen = |b: &vyron_git::Branch| can_take(mode, b);
                if !wb.git.state.branches.iter().any(chosen) {
                    wb.app.palette.take_if(|p| p.mode == mode);
                    wb.say(Level::Info, none.to_owned());
                }
            }
            Err(e) => wb.git_no_list(mode, &e),
        });
    }

    fn git_in_operation(&self) -> bool {
        let status = self.git.state.status.as_ref();
        status.is_some_and(|status| status.operation.is_some())
    }

    /// The name of the branch checked out, for the texts.
    pub(crate) fn git_here(&self) -> String {
        let status = self.git.state.status.as_ref();
        let branch = status.and_then(|status| status.branch.clone());
        branch.unwrap_or_else(|| "HEAD".to_owned())
    }

    /// Merges a branch of the list in the one checked out.
    pub(crate) fn git_merge(&mut self, index: usize) {
        let Some(branch) = self.git.state.branches.get(index).cloned() else {
            return;
        };
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        let t = self.strings();
        let unsaved = self.git_unsaved(&repo);
        if !unsaved.is_empty() {
            self.say(Level::Warn, fill(t.br_unsaved, &[&unsaved.join(", ")]));
            return;
        }
        let here = self.git_here();
        self.git_action(Touch::Anything, move |r| {
            let from = &branch.name;
            Ok(match r.merge(&branch)? {
                Merged::Nothing => fill(t.br_merge_nothing, &[&here, from]),
                Merged::Brought(1) => fill(t.br_merged_one, &[from, &here]),
                Merged::Brought(commits) => fill(t.br_merged_many, &[from, &here, &commits]),
                Merged::Stopped => t.op_stopped.to_owned(),
            })
        });
    }

    /// Looks at what would go with a branch of the list, then asks.
    pub(crate) fn git_delete_branch(&mut self, index: usize) {
        let Some(branch) = self.git.state.branches.get(index).cloned() else {
            return;
        };
        let Some(repo) = self.git_repo_or_say() else {
            return;
        };
        let t = self.strings();
        let name = branch.name.clone();
        let read = ("leaving", name.clone());
        let look = move |repo: &Repo| repo.leaving(&name);
        self.git_read(read, repo, look, move |wb, known| match known {
            Ok(leaving) => match &leaving.held {
                Some(folder) => {
                    let text = fill(t.br_held, &[&leaving.name, folder]);
                    wb.say(Level::Warn, text);
                }
                None => wb.git.state.leaving = Some(leaving),
            },
            Err(e) => wb.say(Level::Error, fill(t.git_failed, &[&e])),
        });
    }

    fn git_delete_now(&mut self, leaving: Leaving) {
        let t = self.strings();
        self.git_action(Touch::Nothing, move |r| {
            let name = &leaving.name;
            if !r.delete_branch(&leaving)? {
                return Err(GitError::Failed(fill(t.br_moved, &[name])));
            }
            let short = leaving.tip.get(..10).unwrap_or(&leaving.tip);
            Ok(fill(t.br_deleted, &[name, &short]))
        });
    }
}

/// Whether a branch is one that this list offers: never the one checked out,
/// and only those of this computer to delete.
pub(crate) fn can_take(mode: Mode, branch: &vyron_git::Branch) -> bool {
    !branch.current && (mode == Mode::MergeBranch || !branch.remote)
}

/// The question before a branch is deleted.
pub(crate) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(leaving) = wb.git.state.leaving.clone() else {
        return;
    };
    let mut answer = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-branch-delete"), |ui| {
        ui.set_width(420.0);
        let question = fill(t.br_delete_question, &[&leaving.name]);
        crate::modal::is_title(&ui.heading(question));
        ui.add_space(6.0);
        match leaving.lone {
            0 => ui.label(t.br_delete_safe),
            1 => ui.label(RichText::new(t.br_delete_lone_one).color(colors.warning)),
            many => {
                let text = fill(t.br_delete_lone_many, &[&many]);
                ui.label(RichText::new(text).color(colors.warning))
            }
        };
        for subject in &leaving.subjects {
            ui.label(format!("• {subject}"));
        }
        let more = leaving.lone.saturating_sub(leaving.subjects.len());
        if more > 0 {
            ui.label(RichText::new(fill(t.br_delete_more, &[&more])).color(colors.text_muted));
        }
        if let Some(remote) = &leaving.stays {
            ui.add_space(6.0);
            let text = fill(t.br_delete_remote, &[remote]);
            ui.label(RichText::new(text).color(colors.text_muted));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let yes = RichText::new(t.br_delete_yes).color(Color32::WHITE);
            if ui.add(egui::Button::new(yes).fill(colors.error)).clicked() {
                answer = Some(true);
            }
            let no = ui.button(t.cancel);
            // Enter, still pressed from the palette, deletes nothing.
            if ui.memory(|m| m.focused().is_none()) {
                no.request_focus();
            }
            if no.clicked() {
                answer = Some(false);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    if let Some(yes) = answer {
        wb.git.state.leaving = None;
        if yes {
            wb.git_delete_now(leaving);
        }
    }
}
