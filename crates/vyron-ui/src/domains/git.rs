//! Git: the repository and its history, their commands and their windows.

use crate::workbench::Workbench;
use vyron_core::CommandId;

/// What Git keeps.
#[derive(Default)]
pub struct Git {
    /// The state of the repository.
    pub(crate) state: crate::git::GitState,
    /// The next commit or the branch, understood.
    pub change: crate::git_change::ChangeState,
    /// Git History: the commits of every branch, as a graph.
    pub history: crate::git_history::GitHistoryState,
}

impl Workbench {
    /// Runs a command of Git; false when it is not one.
    pub(crate) fn run_git(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::GitCommit => self.git_commit(),
            CommandId::GitStageAll => self.git_stage_all(),
            CommandId::GitRefresh => {
                self.git.change.retry();
                self.git_refresh();
            }
            CommandId::GitSwitchBranch | CommandId::GitCreateBranch if self.is_online() => {
                self.online_refuses(|t| t.ol_no_switch);
            }
            CommandId::GitFetch | CommandId::GitPull if self.is_online() => {
                self.online_take(command == CommandId::GitPull);
            }
            CommandId::GitPush if self.is_online() => self.online_publish(None),
            CommandId::ShowGitHistory if self.is_online() => {
                self.online_refuses(|t| t.ol_no_history);
            }
            CommandId::GitSwitchBranch => self.git_branches(),
            CommandId::GitStash => self.git_stash_ask(),
            CommandId::GitStashes => self.git_stash_list(),
            CommandId::UnderstandChange => self.show_change(),
            CommandId::ShowGitHistory => self.show_git_history(),
            CommandId::GitCreateBranch => self.git_new_branch(),
            CommandId::GitFetch | CommandId::GitPull | CommandId::GitPush => self.git_sync(command),
            CommandId::GitDiff => {
                if let Some(path) = self.active_document().and_then(|d| d.path.clone()) {
                    self.show_diff(path);
                }
            }
            CommandId::NextChange => self.go_to_change(true),
            CommandId::PreviousChange => self.go_to_change(false),
            CommandId::RevertChange => {
                if let Some(d) = self.active_document_mut()
                    && let Some(i) = change_at_caret(d)
                {
                    crate::git::revert_hunk(d, i);
                }
            }
            CommandId::StageChange => {
                if let Some(i) = self.active_document_mut().and_then(change_at_caret) {
                    self.stage_hunk(i);
                }
            }
            CommandId::ShowGit => {
                crate::git::show_view(self);
                if !self.config.settings.layout.left_sidebar {
                    self.change_settings(|s| s.layout.left_sidebar = true);
                }
            }
            _ => return false,
        }
        true
    }
}

/// The change of the margin under the caret, its hunks brought up to date.
fn change_at_caret(d: &mut crate::document::Document) -> Option<usize> {
    crate::git::update_hunks(d);
    let (line, _) = d.buffer.caret_position();
    d.git
        .hunks
        .iter()
        .position(|h| h.new.contains(&line) || h.new.is_empty() && h.new.start == line)
}
