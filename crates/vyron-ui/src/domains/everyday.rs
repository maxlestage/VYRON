//! The tools of every day: Regex Lab, the hex viewer, Log Lens, Data
//! Viewer, Env Inspector, Work Journal, Code Playground, Unicode Guard,
//! Color Studio and Port Monitor, what they keep, their commands and their
//! windows.

use crate::tool_host::{Each, Polls, Reads, Windows};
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

    /// Takes what the tools of the domain found.
    pub(crate) fn everyday_poll(&mut self) {
        tools(self, &mut Polls);
    }
}

/// The tools of the domain, in the order their windows are drawn.
pub(crate) fn tools(wb: &mut Workbench, each: &mut impl Each) {
    use CommandId as Id;
    use Reads::{Files, Git, Nothing};
    each.tool(wb, Id::ShowRegexLab, Nothing, |w| &mut w.everyday.regex_lab);
    each.tool(wb, Id::OpenInHexViewer, Nothing, |w| &mut w.everyday.hex);
    each.tool(wb, Id::ShowLogLens, Files, |w| &mut w.everyday.log_lens);
    each.tool(wb, Id::ShowDataViewer, Files, |w| {
        &mut w.everyday.data_viewer
    });
    each.tool(wb, Id::ShowEnvInspector, Git, |w| {
        &mut w.everyday.env_inspector
    });
    each.tool(wb, Id::ShowWorkJournal, Git, |w| {
        &mut w.everyday.work_journal
    });
    each.tool(wb, Id::ShowCodePlayground, Nothing, |w| {
        &mut w.everyday.playground
    });
    each.tool(wb, Id::ShowUnicodeGuard, Files, |w| {
        &mut w.everyday.unicode_guard
    });
    each.tool(wb, Id::ShowColorStudio, Files, |w| {
        &mut w.everyday.color_studio
    });
    each.tool(wb, Id::ShowPortMonitor, Files, |w| {
        &mut w.everyday.port_monitor
    });
}

/// The windows of the tools of the domain that are open.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    tools(wb, &mut Windows { ctx, t, colors });
}
