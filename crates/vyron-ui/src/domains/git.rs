//! Git: the repository and its history, their commands and their windows.

use crate::palette::Mode;
use crate::workbench::Workbench;
use std::collections::BTreeMap;
use vyron_core::CommandId;
use vyron_core::log::Level;
use vyron_filesystem::project::Job;
use vyron_git::Repo;

/// What Git keeps.
#[derive(Default)]
pub struct Git {
    /// The state of the repository.
    pub(crate) state: crate::git::GitState,
    /// The next commit or the branch, understood.
    pub change: crate::git_change::ChangeState,
    /// Git History: the commits of every branch, as a graph.
    pub history: crate::git_history::GitHistoryState,
    /// What is being read in the Git of another computer, by its kind.
    pub(crate) readings: BTreeMap<&'static str, Reading>,
    /// How long the last reading of the state took, in seconds.
    pub(crate) takes: f64,
}

/// What is done with what was read.
type Then = Box<dyn FnOnce(&mut Workbench) + Send>;

/// A reading in the Git of another computer.
pub(crate) struct Reading {
    of: String,
    job: Job<Then>,
}

impl Workbench {
    /// Reads something of the repository, then uses it. On this computer it
    /// is done at once; on another one it is read in a task, and a reading of
    /// the same kind that did not end is left for this one.
    pub(crate) fn git_read<T: Send + 'static>(
        &mut self,
        (what, of): (&'static str, String),
        repo: Repo,
        work: impl FnOnce(&Repo) -> T + Send + 'static,
        then: impl FnOnce(&mut Workbench, T) + Send + 'static,
    ) {
        if !self.is_ssh() {
            let read = work(&repo);
            then(self, read);
            return;
        }
        if !self.git_answers() {
            let why = self.ssh_git_why().unwrap_or_default();
            self.say(Level::Warn, why);
            return;
        }
        let same = |reading: &Reading| reading.of == of;
        if self.git.readings.get(what).is_some_and(same) {
            return;
        }
        let read = move |_: &std::sync::atomic::AtomicBool| -> Then {
            let read = vyron_git::elsewhere::reading(|| work(&repo));
            Box::new(move |wb| then(wb, read))
        };
        let job = Job::start(read, self.waker());
        self.git.readings.insert(what, Reading { of, job });
    }

    /// Whether a reading of this kind did not end.
    pub(crate) fn git_reads(&self, what: &str) -> bool {
        self.git.readings.contains_key(what)
    }

    /// Uses what was read on another computer.
    pub(crate) fn git_readings_poll(&mut self) {
        let mut ready = Vec::new();
        self.git.readings.retain(|_, reading| {
            let then = reading.job.answer();
            let waits = then.is_none();
            ready.extend(then);
            waits
        });
        ready.into_iter().for_each(|then| then(self));
    }

    /// Runs a command of Git; false when it is not one.
    pub(crate) fn run_git(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::GitCommit => self.git_commit(),
            CommandId::GitStageAll => self.git_stage_all(),
            CommandId::GitRefresh => {
                self.git.change.retry();
                self.git_refresh();
            }
            CommandId::GitSwitchBranch
            | CommandId::GitCreateBranch
            | CommandId::GitMergeBranch
            | CommandId::GitDeleteBranch
                if self.is_online() =>
            {
                self.online_refuses(|t| t.ol_no_switch);
            }
            CommandId::GitFetch | CommandId::GitPull if self.is_online() => {
                self.online_take(command == CommandId::GitPull);
            }
            CommandId::GitPush if self.is_online() => self.online_publish(None),
            CommandId::ShowGitHistory if self.online_needs_history(command) => {}
            CommandId::GitSwitchBranch => self.git_branches(),
            CommandId::GitStash => self.git_stash_ask(),
            CommandId::GitStashes => self.git_stash_list(),
            CommandId::UnderstandChange => self.show_change(),
            CommandId::ShowGitHistory => self.show_git_history(),
            CommandId::GitCreateBranch => self.git_new_branch(),
            CommandId::GitMergeBranch => self.git_pick_branch(Mode::MergeBranch),
            CommandId::GitDeleteBranch => self.git_pick_branch(Mode::DeleteBranch),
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
