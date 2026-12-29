//! What runs: the terminals of the bottom panel, the tasks of the project
//! and the debugger, what they keep and their commands.

use crate::workbench::Workbench;
use vyron_core::CommandId;
use vyron_filesystem::tasks::Group;

/// What the terminals, the tasks and the debugger keep.
#[derive(Default)]
pub struct Running {
    /// The terminals of the bottom panel.
    pub(crate) terminal: crate::terminal::TerminalState,
    /// The tasks of the project.
    pub(crate) tasks: crate::tasks::TasksState,
    /// The versions of the languages of the project.
    pub(crate) kits: crate::kits::Kits,
    /// The debugger.
    pub(crate) debug: crate::debug::Debugger,
    /// The programs that run already, to debug one.
    pub(crate) programs: crate::attach::Programs,
    /// The development containers that were joined.
    pub(crate) rooms: vyron_container::Rooms,
    /// The HTTP client.
    pub http: crate::http::HttpState,
}

impl Workbench {
    /// Runs a command of the terminals, the tasks or the debugger; false
    /// when it is not one.
    pub(crate) fn run_running(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ToggleTerminal => self.terminal_toggle(),
            CommandId::NewTerminal => self.terminal_new(),
            CommandId::KillTerminal => self.terminal_close(self.running.terminal.active),
            CommandId::ClearTerminal => self.terminal_clear(),
            CommandId::SplitTerminal => self.terminal_split(),
            // The same button closes it.
            CommandId::ChooseTerminalTheme => self.running.terminal.themes ^= true,
            CommandId::TerminalOutputToEditor => self.terminal_output_to_editor(),
            CommandId::RenameTerminal => {
                self.show_terminal();
                self.terminal_rename(self.running.terminal.active);
            }
            CommandId::RunSelectionInTerminal => self.terminal_run_selection(),
            CommandId::RunTask => self.open_tasks(),
            CommandId::RunBuildTask => self.run_task_of(Group::Build),
            CommandId::RunTestTask => self.run_task_of(Group::Test),
            CommandId::RerunLastTask => self.rerun_task(),
            CommandId::ShowProjectTools => self.show_kits(),
            CommandId::ToggleReleaseProfile => self.toggle_release(),
            CommandId::StartDebugging
            | CommandId::StopDebugging
            | CommandId::RestartDebugging
            | CommandId::PauseDebugging
            | CommandId::StepOver
            | CommandId::StepInto
            | CommandId::StepOut
            | CommandId::ToggleBreakpoint
            | CommandId::EditBreakpoint
            | CommandId::AttachDebugger
            | CommandId::RemoveAllBreakpoints
            | CommandId::ShowDebugger => self.debug_command(command),
            CommandId::SendHttpRequest => self.send_http_at_caret(),
            _ => return false,
        }
        true
    }
}
