//! Understanding the project: its health, its memory, the search by
//! meaning, and the tools that
//! read it and show what they find (Code Timeline, Dependency Guardian, Code Radar, Hotspots, Project
//! Graph, Visual Pipeline, Performance Observatory, Build Flow, Knowledge
//! Map, Test Radar, Changelog Writer, Repo Weight), what they keep, their
//! commands and their windows.

use crate::tool_host::tool_window;
use crate::workbench::Workbench;
use vyron_core::{CommandId, Strings};
use vyron_panel::look::Palette;

/// What the tools that help understand the project keep.
#[derive(Default)]
pub struct Understand {
    /// Project health: what the tools found, in order.
    pub health: crate::health::HealthState,
    /// The search by meaning.
    pub meaning: vyron_panels::meaning::Meaning,
    /// Project Memory.
    pub memory: crate::memory::MemoryState,
    /// Code Timeline: the versions of a file.
    pub timeline: crate::timeline::TimelineState,
    /// The files the agent touched.
    pub agent_files: vyron_tools::agent_files::AgentFilesState,
    /// Dependency Guardian.
    pub guardian: crate::guardian::GuardianState,
    /// Code Radar.
    pub radar: crate::radar::RadarState,
    /// Hotspots.
    pub hotspots: crate::hotspots::HotspotsState,
    /// Project Graph.
    pub project_graph: crate::project_graph::GraphState,
    /// Visual Pipeline.
    pub pipeline: crate::pipeline::PipelineState,
    /// The Performance Observatory window.
    pub observatory: crate::observatory::ObservatoryState,
    /// The Build Flow window.
    pub build_flow: crate::build_flow::BuildFlowState,
    /// The Knowledge Map.
    pub knowledge: crate::knowledge::KnowledgeState,
    /// Test Radar.
    pub test_radar: crate::test_radar::TestRadarState,
    /// Changelog Writer.
    pub changelog: crate::changelog_writer::ChangelogState,
    /// Repo Weight: what makes the Git repository heavy.
    pub repo_weight: crate::repo_weight::RepoWeightState,
}

impl Workbench {
    /// Runs a command of the domain; false when it is not one.
    pub(crate) fn run_understand(&mut self, command: CommandId) -> bool {
        match command {
            // It starts from the last tag, that VYRON does not bring.
            CommandId::ShowChangelogWriter if self.is_online() => {
                self.online_refuses(|t| t.oh_no_versions);
            }
            // They read every file, or what each was before.
            CommandId::ShowKnowledgeMap | CommandId::ShowTimeline | CommandId::ShowRepoWeight
                if self.online_needs_files() => {}
            // They read the history: an online project comes without it.
            CommandId::ShowHotspots | CommandId::ShowKnowledgeMap
                if self.online_needs_history(command) => {}
            CommandId::ShowProjectHealth => self.show_health(),
            CommandId::SearchByMeaning => self.show_meaning(),
            CommandId::ShowMemory => self.show_memory(None),
            CommandId::ShowTimeline => self.show_tool(|w| &mut w.understand.timeline),
            CommandId::ShowAgentFiles => self.show_tool(|w| &mut w.understand.agent_files),
            CommandId::ShowDependencies => self.show_tool(|w| &mut w.understand.guardian),
            CommandId::ShowRadar => self.show_tool(|w| &mut w.understand.radar),
            CommandId::ShowHotspots => self.show_tool(|w| &mut w.understand.hotspots),
            CommandId::ShowGraph => self.show_tool(|w| &mut w.understand.project_graph),
            CommandId::ShowPipeline => self.show_tool(|w| &mut w.understand.pipeline),
            CommandId::ShowObservatory => self.show_tool(|w| &mut w.understand.observatory),
            CommandId::ShowBuildFlow => self.show_tool(|w| &mut w.understand.build_flow),
            CommandId::ShowKnowledgeMap => self.show_tool(|w| &mut w.understand.knowledge),
            CommandId::ShowTestRadar => self.show_tool(|w| &mut w.understand.test_radar),
            CommandId::ShowChangelogWriter => self.show_tool(|w| &mut w.understand.changelog),
            CommandId::ShowRepoWeight => self.show_tool(|w| &mut w.understand.repo_weight),
            CommandId::PinNote => self.pin_note(),
            _ => return false,
        }
        true
    }

    /// Takes what the tools of the domain found.
    pub(crate) fn understand_poll(&mut self) {
        self.health_poll();
        self.memory_poll();
        self.meaning_poll();
        self.poll_tool(|w| &mut w.understand.timeline);
        self.poll_tool(|w| &mut w.understand.agent_files);
        self.poll_tool(|w| &mut w.understand.guardian);
        self.poll_tool(|w| &mut w.understand.radar);
        self.poll_tool(|w| &mut w.understand.hotspots);
        self.poll_tool(|w| &mut w.understand.project_graph);
        self.poll_tool(|w| &mut w.understand.pipeline);
        self.poll_tool(|w| &mut w.understand.observatory);
        self.poll_tool(|w| &mut w.understand.build_flow);
        self.poll_tool(|w| &mut w.understand.knowledge);
        self.poll_tool(|w| &mut w.understand.test_radar);
        self.poll_tool(|w| &mut w.understand.changelog);
        self.poll_tool(|w| &mut w.understand.repo_weight);
    }
}

/// The windows of the tools of the domain that are open.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    crate::health::window(wb, ctx, t, colors);
    crate::memory::window(wb, ctx, t, colors);
    crate::meaning::window(wb, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.timeline, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.agent_files, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.guardian, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.radar, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.hotspots, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.project_graph, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.pipeline, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.observatory, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.build_flow, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.knowledge, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.test_radar, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.changelog, ctx, t, colors);
    tool_window(wb, |w| &mut w.understand.repo_weight, ctx, t, colors);
}
