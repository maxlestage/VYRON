//! Understanding the project: its health, its memory, the search by
//! meaning, and the tools that
//! read it and show what they find (Code Timeline, Dependency Guardian, Code Radar, Hotspots, Project
//! Graph, Visual Pipeline, Performance Observatory, Build Flow, the workflows, Knowledge
//! Map, Test Radar, Changelog Writer, Repo Weight), what they keep, their
//! commands and their windows.

use crate::tool_host::{Each, Polls, Reads, Windows};
use crate::workbench::Workbench;
use vyron_core::log::Level;
use vyron_core::{CommandId, Strings};
use vyron_panel::look::Palette;
use vyron_tools::project_graph::Wanted;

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
    /// AI Journal: what the agents did.
    pub ai_journal: vyron_tools::ai_journal::AiJournalState,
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
    /// Merge Requests.
    pub reviews: vyron_tools::reviews::ReviewsState,
    /// Team: the server of the team, and what is shared.
    pub team: vyron_tools::team::TeamState,
    /// The Performance Observatory window.
    pub observatory: crate::observatory::ObservatoryState,
    /// The Build Flow window.
    pub build_flow: crate::build_flow::BuildFlowState,
    /// The Build Center window.
    pub build_center: crate::build_center::BuildCenterState,
    /// The development container of the project.
    pub dev_container: crate::dev_container::DevContainerState,
    /// The workflows of the project.
    pub workflows: vyron_tools::workflows::WorkflowsState,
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
            _ if self.online_keeps_from(command) => {}
            CommandId::ShowProjectHealth => self.show_health(),
            CommandId::SearchByMeaning => self.show_meaning(),
            CommandId::ShowMemory => self.show_memory(None),
            CommandId::ShowTimeline => self.show_tool(|w| &mut w.understand.timeline),
            CommandId::ShowAgentFiles => self.show_tool(|w| &mut w.understand.agent_files),
            CommandId::ShowAiJournal => self.show_tool(|w| &mut w.understand.ai_journal),
            CommandId::ShowDependencies => self.show_tool(|w| &mut w.understand.guardian),
            CommandId::ShowRadar => self.show_tool(|w| &mut w.understand.radar),
            CommandId::ShowHotspots => self.show_tool(|w| &mut w.understand.hotspots),
            CommandId::ShowGraph => self.show_tool(|w| &mut w.understand.project_graph),
            CommandId::WhatMayBreak => self.what_may_break(),
            CommandId::ShowPipeline => self.show_tool(|w| &mut w.understand.pipeline),
            CommandId::ShowReviews => self.show_tool(|w| &mut w.understand.reviews),
            CommandId::ShowTeam => self.show_tool(|w| &mut w.understand.team),
            CommandId::ShowObservatory => self.show_tool(|w| &mut w.understand.observatory),
            CommandId::ShowBuildFlow => self.show_tool(|w| &mut w.understand.build_flow),
            CommandId::ShowBuildCenter => self.show_tool(|w| &mut w.understand.build_center),
            CommandId::ShowDevContainer => self.show_tool(|w| &mut w.understand.dev_container),
            CommandId::ShowWorkflows => self.show_tool(|w| &mut w.understand.workflows),
            CommandId::ShowKnowledgeMap => self.show_tool(|w| &mut w.understand.knowledge),
            CommandId::ShowTestRadar => self.show_tool(|w| &mut w.understand.test_radar),
            CommandId::RunTestAtCaret => self.run_test_at_caret(),
            CommandId::MeasureTriedLines => self.with_tool(
                |w| &mut w.understand.test_radar,
                |radar, host| radar.measure(host),
            ),
            CommandId::ShowChangelogWriter => self.show_tool(|w| &mut w.understand.changelog),
            CommandId::ShowRepoWeight => self.show_tool(|w| &mut w.understand.repo_weight),
            CommandId::PinNote => self.pin_note(),
            _ => return false,
        }
        true
    }

    /// Shows what changing the function at the caret may break, before it is
    /// changed.
    fn what_may_break(&mut self) {
        let t = self.strings();
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let wanted = self.active_document().zip(root).and_then(|(doc, root)| {
            let file = doc.path.as_deref()?.strip_prefix(&root).ok()?.to_path_buf();
            let rope = doc.buffer.rope();
            let line = rope.char_to_line(doc.buffer.selection().head) + 1;
            let (name, line) = vyron_understand::code::written_at(&file, &rope.to_string(), line)?;
            Some(Wanted { file, name, line })
        });
        let Some(wanted) = wanted else {
            self.say(Level::Info, t.pg_no_function.to_owned());
            return;
        };
        self.with_tool(
            |w| &mut w.understand.project_graph,
            |graph, host| graph.ask(wanted, host),
        );
    }

    /// Whether the project open is an online one, which does not have what
    /// the tool of `command` reads: it is said why.
    pub(crate) fn online_keeps_from(&mut self, command: CommandId) -> bool {
        match command {
            // It starts from the last tag, that VYRON does not bring.
            CommandId::ShowChangelogWriter => self.online_refuses(|t| t.oh_no_versions),
            // They read every file, or what each was before.
            CommandId::ShowTimeline | CommandId::ShowRepoWeight => self.online_needs_files(),
            // They read the history: an online project comes without it.
            CommandId::ShowHotspots => self.online_needs_history(command),
            CommandId::ShowKnowledgeMap | CommandId::ShowSecretHistory => {
                self.online_needs_files() || self.online_needs_history(command)
            }
            _ => false,
        }
    }

    /// The same for a tool read again by itself: why it cannot be, and nothing
    /// is opened to bring what lacks.
    pub(crate) fn online_lacks(&self, command: CommandId) -> Option<String> {
        let project = self.online.project()?;
        let t = self.strings();
        let light = project.light.then(|| t.oa_needs_all.to_owned());
        match command {
            CommandId::ShowChangelogWriter => Some(t.oh_no_versions.to_owned()),
            CommandId::ShowTimeline | CommandId::ShowRepoWeight => light,
            CommandId::ShowHotspots | CommandId::ShowGitHistory => self.online_lacks_history(),
            CommandId::ShowKnowledgeMap | CommandId::ShowSecretHistory => {
                light.or_else(|| self.online_lacks_history())
            }
            _ => None,
        }
    }

    /// Whether that is not known yet: the project was just opened.
    pub(crate) fn online_still_looks(&self, command: CommandId) -> bool {
        matches!(
            command,
            CommandId::ShowHotspots
                | CommandId::ShowGitHistory
                | CommandId::ShowKnowledgeMap
                | CommandId::ShowSecretHistory
        ) && self.online_looks_for_history()
    }

    /// Takes what the tools of the domain found.
    pub(crate) fn understand_poll(&mut self) {
        self.health_poll();
        self.memory_poll();
        self.meaning_poll();
        tools(self, &mut Polls);
    }
}

/// The tools of the domain, in the order their windows are drawn.
pub(crate) fn tools(wb: &mut Workbench, each: &mut impl Each) {
    use CommandId as Id;
    use Reads::{Files, Git, Nothing};
    each.tool(wb, Id::ShowTimeline, Nothing, |w| {
        &mut w.understand.timeline
    });
    each.tool(wb, Id::ShowAgentFiles, Files, |w| {
        &mut w.understand.agent_files
    });
    each.tool(wb, Id::ShowAiJournal, Nothing, |w| {
        &mut w.understand.ai_journal
    });
    each.tool(wb, Id::ShowDependencies, Files, |w| {
        &mut w.understand.guardian
    });
    each.tool(wb, Id::ShowRadar, Git, |w| &mut w.understand.radar);
    each.tool(wb, Id::ShowHotspots, Git, |w| &mut w.understand.hotspots);
    each.tool(wb, Id::ShowGraph, Files, |w| {
        &mut w.understand.project_graph
    });
    each.tool(wb, Id::ShowPipeline, Git, |w| &mut w.understand.pipeline);
    each.tool(wb, Id::ShowReviews, Git, |w| &mut w.understand.reviews);
    each.tool(wb, Id::ShowTeam, Nothing, |w| &mut w.understand.team);
    each.tool(wb, Id::ShowObservatory, Files, |w| {
        &mut w.understand.observatory
    });
    each.tool(wb, Id::ShowBuildFlow, Files, |w| {
        &mut w.understand.build_flow
    });
    each.tool(wb, Id::ShowBuildCenter, Files, |w| {
        &mut w.understand.build_center
    });
    each.tool(wb, Id::ShowDevContainer, Files, |w| {
        &mut w.understand.dev_container
    });
    each.tool(wb, Id::ShowWorkflows, Files, |w| {
        &mut w.understand.workflows
    });
    each.tool(wb, Id::ShowKnowledgeMap, Git, |w| {
        &mut w.understand.knowledge
    });
    each.tool(wb, Id::ShowTestRadar, Files, |w| {
        &mut w.understand.test_radar
    });
    each.tool(wb, Id::ShowChangelogWriter, Git, |w| {
        &mut w.understand.changelog
    });
    each.tool(wb, Id::ShowRepoWeight, Git, |w| {
        &mut w.understand.repo_weight
    });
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
    tools(wb, &mut Windows { ctx, t, colors });
}
