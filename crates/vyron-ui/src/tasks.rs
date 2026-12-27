//! The tasks of the project: build, test, run… found in its files and run
//! in a terminal of their own, which the next run of the same task
//! replaces.

use crate::palette::Mode;
use crate::workbench::Workbench;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::tasks::{self, Group, Task};

/// The tasks found, and the last one run.
#[derive(Default)]
pub(crate) struct TasksState {
    /// Read again each time they are asked for: the files change.
    pub list: Vec<Task>,
    /// What the rerun command runs.
    pub last: Option<Task>,
}

impl Workbench {
    /// Reads the tasks of the open folder; says why when there are none.
    fn find_tasks(&mut self) -> bool {
        let t = self.strings();
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.say(Level::Info, t.tasks_no_folder.to_owned());
            return false;
        };
        if !self.may_run_in(&root) {
            return false;
        }
        let (list, problem) = tasks::detect(&root);
        if let Some(problem) = problem {
            self.say(
                Level::Warn,
                fill(t.tasks_file_problem, &[&tasks::USER_FILE, &problem]),
            );
        }
        self.running.tasks.list = list;
        // The palette says so, and downloads it.
        if self.running.tasks.list.is_empty() && !self.tasks_away() {
            self.say(Level::Info, t.tasks_none.to_owned());
            return false;
        }
        true
    }

    /// Whether the tasks the project wrote down are only online.
    pub(crate) fn tasks_away(&self) -> bool {
        let root = self.explorer.tree.as_ref().map(|t| t.root());
        root.is_some_and(|root| self.online_lists(&root.join(tasks::USER_FILE)))
    }

    /// Lists the tasks in the palette.
    pub(crate) fn open_tasks(&mut self) {
        if self
            .app
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Tasks)
        {
            self.app.palette = None;
            return;
        }
        if self.find_tasks() {
            self.open_palette(Mode::Tasks);
        }
    }

    /// Runs the build or the test task of the project.
    pub(crate) fn run_task_of(&mut self, group: Group) {
        if !self.find_tasks() {
            return;
        }
        match tasks::default_for(&self.running.tasks.list, group).cloned() {
            Some(task) => {
                if self.tasks_away() {
                    // Theirs would have come first.
                    let text = self.strings().oa_not_followed;
                    self.say(Level::Warn, fill(text, &[&tasks::USER_FILE]));
                }
                self.run_task(task);
            }
            None => {
                let t = self.strings();
                let text = match group {
                    Group::Test => t.tasks_no_test,
                    _ => t.tasks_no_build,
                };
                self.say(Level::Info, text.to_owned());
                self.open_palette(Mode::Tasks);
            }
        }
    }

    /// Runs the last task again, or lists them when none ran yet.
    pub(crate) fn rerun_task(&mut self) {
        match self.running.tasks.last.clone() {
            Some(task) => self.run_task(task),
            None => self.open_tasks(),
        }
    }

    /// Runs a task in its own terminal.
    pub(crate) fn run_task(&mut self, task: Task) {
        // The tasks of a folder are its programs: not before it is trusted.
        if !self.terminal_task(task.title(), task.command.clone()) {
            return;
        }
        let tab = self.running.terminal.tabs.get(self.running.terminal.active);
        let run = tab.and_then(|tab| tab.run.clone());
        self.journal_task(&task.title(), run);
        self.running.tasks.last = Some(task);
    }
}
