//! The tools of every day: Regex Lab, the hex viewer, Log Lens, Data
//! Viewer, Env Inspector, Work Journal, Code Playground, Unicode Guard,
//! Color Studio and Port Monitor, what they keep, their commands and their
//! windows.

use crate::tool_host::tool_window;
use crate::workbench::Workbench;
use vyron_core::{CommandId, Strings};
use vyron_panel::look::Palette;

/// What the tools of every day keep.
#[derive(Default)]
pub struct Everyday {
    /// Regex Lab.
    pub regex_lab: crate::regex_lab::RegexLabState,
    /// The hex viewer.
    pub hex: crate::hex_view::HexState,
    /// Log Lens.
    pub log_lens: crate::log_lens::LogLensState,
    /// The Data Viewer.
    pub data_viewer: crate::data_viewer::DataViewerState,
    /// The Env Inspector.
    pub env_inspector: crate::env_inspector::EnvInspectorState,
    /// The Work Journal.
    pub work_journal: crate::work_journal::WorkJournalState,
    /// The Code Playground.
    pub playground: crate::code_playground::PlaygroundState,
    /// Unicode Guard.
    pub unicode_guard: crate::unicode_guard::UnicodeGuardState,
    /// Color Studio.
    pub color_studio: crate::color_studio::ColorStudioState,
    /// Port Monitor: the ports listening and their processes.
    pub port_monitor: crate::port_monitor::PortMonitorState,
}

impl Workbench {
    /// Runs a command of the domain; false when it is not one.
    pub(crate) fn run_everyday(&mut self, command: CommandId) -> bool {
        match command {
            CommandId::ShowRegexLab => self.show_tool(|w| &mut w.everyday.regex_lab),
            CommandId::OpenInHexViewer => self.show_tool(|w| &mut w.everyday.hex),
            CommandId::ShowLogLens => self.show_tool(|w| &mut w.everyday.log_lens),
            CommandId::ShowDataViewer => self.show_tool(|w| &mut w.everyday.data_viewer),
            CommandId::ShowEnvInspector => self.show_tool(|w| &mut w.everyday.env_inspector),
            CommandId::ShowWorkJournal => self.show_tool(|w| &mut w.everyday.work_journal),
            CommandId::ShowCodePlayground => self.show_tool(|w| &mut w.everyday.playground),
            CommandId::ShowUnicodeGuard => self.show_tool(|w| &mut w.everyday.unicode_guard),
            CommandId::ShowColorStudio => self.show_tool(|w| &mut w.everyday.color_studio),
            CommandId::ShowPortMonitor => self.show_tool(|w| &mut w.everyday.port_monitor),
            _ => return false,
        }
        true
    }

    /// Takes what the tools of the domain found (Regex Lab and the hex
    /// viewer work as they are drawn).
    pub(crate) fn everyday_poll(&mut self) {
        self.poll_tool(|w| &mut w.everyday.log_lens);
        self.poll_tool(|w| &mut w.everyday.data_viewer);
        self.poll_tool(|w| &mut w.everyday.env_inspector);
        self.poll_tool(|w| &mut w.everyday.work_journal);
        self.poll_tool(|w| &mut w.everyday.playground);
        self.poll_tool(|w| &mut w.everyday.unicode_guard);
        self.poll_tool(|w| &mut w.everyday.color_studio);
        self.poll_tool(|w| &mut w.everyday.port_monitor);
    }
}

/// The windows of the tools of the domain that are open.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    tool_window(wb, |w| &mut w.everyday.regex_lab, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.hex, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.log_lens, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.data_viewer, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.env_inspector, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.work_journal, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.playground, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.unicode_guard, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.color_studio, ctx, t, colors);
    tool_window(wb, |w| &mut w.everyday.port_monitor, ctx, t, colors);
}
