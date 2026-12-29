//! The tasks of the project: build, test, run… found in its files and run
//! in a terminal of their own, which the next run of the same task
//! replaces.

use crate::palette::Mode;
use crate::workbench::Workbench;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::tasks::{self, Group, Likely, Task};
use vyron_panel::host::Host;

/// The tasks found, and the last one run.
#[derive(Default)]
pub(crate) struct TasksState {
    /// Read again each time they are asked for: the files change.
    pub list: Vec<Task>,
    /// What the rerun command runs.
    pub last: Option<Task>,
    /// The last one that started.
    pub begun: Option<Begun>,
}

/// A task that started in a terminal.
pub(crate) struct Begun {
    /// Which run it is, as its terminal knows it; none when its end will not
    /// be known.
    pub run: Option<String>,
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
        let rooms = &self.running.rooms;
        let (list, problem) = rooms.written(&root, || tasks::detect(&root));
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
        let root = self.explorer.tree.as_ref().map(|t| t.root());
        let file = Host::active_path(self);
        let file = root.and_then(|root| file.as_deref()?.strip_prefix(root).ok());
        let chosen = match tasks::default_near(&self.running.tasks.list, group, file) {
            Likely::One(task) => Ok(task.clone()),
            Likely::Several => Err(true),
            Likely::None => Err(false),
        };
        match chosen {
            Ok(task) => {
                if self.tasks_away() {
                    // Theirs would have come first.
                    let text = self.strings().oa_not_followed;
                    self.say(Level::Warn, fill(text, &[&tasks::USER_FILE]));
                }
                self.run_task(task);
            }
            Err(several) => {
                let t = self.strings();
                let text = match group {
                    _ if several => t.tasks_several,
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
            Some(task) => {
                let task = self.written_again(task);
                self.run_task(task);
            }
            None => self.open_tasks(),
        }
    }

    /// The same task, for where it runs now: a container that was joined or
    /// left since has other programs.
    fn written_again(&self, task: Task) -> Task {
        let Some(root) = self.explorer.tree.as_ref().map(|t| t.root()) else {
            return task;
        };
        let rooms = &self.running.rooms;
        let (list, _) = rooms.written(root, || tasks::detect(root));
        let same = |one: &Task| {
            (one.source, &one.name, &one.folder) == (task.source, &task.name, &task.folder)
        };
        list.into_iter().find(same).unwrap_or(task)
    }

    /// Runs a task in its own terminal, once the versions the project asks
    /// for were looked at.
    pub(crate) fn run_task(&mut self, task: Task) {
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        // In its container, the versions are those the project chose.
        let here = root.filter(|root| self.running.rooms.of(root).is_none());
        if here.is_none_or(|root| !self.kits_hold(&root, &task)) {
            self.start_task(task);
        }
    }

    /// Runs it now: nothing is looked at any more, but whether it may.
    pub(crate) fn start_task(&mut self, chosen: Task) {
        let task = self.in_profile(&chosen);
        // The tasks of a folder are its programs: not before it is trusted.
        let folder = self.explorer.tree.as_ref().map(|t| t.root());
        let folder = folder.map(|root| match task.folder.as_os_str().is_empty() {
            true => root.to_path_buf(),
            false => root.join(&task.folder),
        });
        let commands: Vec<&str> = task.commands().collect();
        if !self.terminal_task_in(folder, task.title(), &commands) {
            return;
        }
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let active = self.running.terminal.active;
        let tab = self.running.terminal.tabs.get_mut(active);
        let run = tab.and_then(|tab| {
            let builds = root.filter(|_| task.group == Group::Build);
            tab.builds = builds.map(|root| (task.clone(), root));
            tab.run.clone()
        });
        self.running.tasks.begun = Some(Begun { run: run.clone() });
        self.journal_task(&task.title(), run);
        self.running.tasks.last = Some(chosen);
    }
}
