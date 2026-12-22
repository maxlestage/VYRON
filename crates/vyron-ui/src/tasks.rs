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
        if self.app.restricted {
            self.say(Level::Warn, t.trust_first.to_owned());
            return false;
        }
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.say(Level::Info, t.tasks_no_folder.to_owned());
            return false;
        };
        let (list, problem) = tasks::detect(&root);
        if let Some(problem) = problem {
            self.say(
                Level::Warn,
                fill(t.tasks_file_problem, &[&tasks::USER_FILE, &problem]),
            );
        }
        self.running.tasks.list = list;
        if self.running.tasks.list.is_empty() {
            self.say(Level::Info, t.tasks_none.to_owned());
            return false;
        }
        true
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
            Some(task) => self.run_task(task),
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
        if self.app.restricted {
            let t = self.strings();
            self.say(Level::Warn, t.trust_first.to_owned());
            return;
        }
        self.journal_record(vyron_understand::journal::Kind::Task, None, &task.title());
        self.terminal_task(task.title(), task.command.clone());
        self.running.tasks.last = Some(task);
    }
}
