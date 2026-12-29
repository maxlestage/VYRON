//! The guide (F1): what VYRON does, topic by topic, with the shortcuts as
//! they are set on this computer and a button to try each command; and the
//! list of every shortcut, to search.

use crate::icons;
use crate::look::{Palette, mix, strong};
use crate::workbench::Workbench;
use egui::{Align, Frame, Id, Layout, Margin, RichText, ScrollArea, Sense, Ui, vec2};
use vyron_core::{CommandId, Strings, folded};

/// The guide, while it is open.
#[derive(Debug, Clone, Default)]
pub(crate) struct GuideState {
    /// The topic shown.
    pub topic: usize,
    /// What is looked for, in the list of every shortcut.
    pub query: String,
    /// Give the keyboard to the search field at the next frame.
    pub focus: bool,
}

/// A topic of the guide.
struct Topic {
    icon: &'static str,
    title: fn(&Strings) -> &'static str,
    intro: fn(&Strings) -> &'static str,
    commands: &'static [CommandId],
}

use CommandId as C;

const TOPICS: &[Topic] = &[
    Topic {
        icon: icons::ROCKET,
        title: |t| t.gt_start,
        intro: |t| t.gi_start,
        commands: &[
            C::OpenFolder,
            C::OpenRecent,
            C::CommandPalette,
            C::GoToFile,
            C::ShowExplorer,
            C::ReopenClosedTab,
            C::OpenSettings,
            C::ToggleTheme,
        ],
    },
    Topic {
        icon: icons::PULSE,
        title: |t| t.gt_project,
        intro: |t| t.gi_project,
        commands: &[
            C::ShowProjectHealth,
            C::UnderstandChange,
            C::SearchByMeaning,
            C::ShowHotspots,
            C::ShowKnowledgeMap,
            C::ShowMemory,
            C::PinNote,
            C::AskAgent,
            C::ShowGraph,
            C::WhatMayBreak,
            C::ShowRadar,
            C::ShowTestRadar,
            C::ShowDependencies,
            C::ShowTimeline,
            C::ShowAgentFiles,
            C::ShowAiJournal,
            C::ShowRepoWeight,
            C::ShowTours,
            C::AddTourStep,
        ],
    },
    Topic {
        icon: icons::EDIT,
        title: |t| t.gt_write,
        intro: |t| t.gi_write,
        commands: &[
            C::Save,
            C::SaveAll,
            C::ToggleAutoSave,
            C::RevertFile,
            C::Undo,
            C::Redo,
            C::ToggleComment,
            C::ToggleBlockComment,
            C::DuplicateLine,
            C::CopyLineUp,
            C::MoveLineUp,
            C::MoveLineDown,
            C::InsertLineBelow,
            C::InsertLineAbove,
            C::DeleteLine,
            C::DeleteToLineStart,
            C::DeleteToLineEnd,
            C::ToggleSpellCheck,
            C::CopyWithColors,
            C::CopyAsMarkdown,
            C::CopyRelativePath,
            C::CopyPathAndLine,
            C::InsertValue,
            C::Calculate,
            C::SumSelection,
            C::ToggleQuotes,
            C::StraightenQuotes,
            C::RemoveBrackets,
            C::WrapWithTag,
            C::RemoveTag,
            C::ToggleValue,
            C::ConvertNumberBase,
            C::AlignLines,
            C::AlignColumns,
            C::ShrinkColumns,
            C::ToMarkdownTable,
            C::MarkdownTableToCsv,
            C::KeepMatchingLines,
            C::SortLinesAscending,
            C::SortLinesByColumn,
            C::NumberLines,
            C::JoinLines,
            C::SplitIntoLines,
            C::ShuffleLines,
            C::Rewrap,
            C::Uppercase,
            C::SwapCase,
            C::RemoveAccents,
            C::TransposeCharacters,
            C::RemoveBlankLines,
            C::SnakeCase,
            C::CamelCase,
            C::TrimTrailingWhitespace,
            C::EncodeSelection,
            C::DecodeSelection,
            C::EscapeString,
            C::UnescapeString,
            C::IndentWithSpaces,
            C::Fold,
            C::FoldAll,
            C::UnfoldAll,
            C::FoldLevel2,
            C::FormatDocument,
            C::FormatSelection,
            C::OrganizeImports,
            C::MarkdownBold,
            C::MarkdownLink,
            C::MarkdownToggleTask,
            C::MarkdownRenumberList,
            C::MarkdownPromoteHeading,
            C::MarkdownDemoteHeading,
            C::MarkdownInsertFootnote,
            C::MarkdownTable,
            C::MarkdownTableInsertRow,
            C::MarkdownTableInsertColumn,
            C::MarkdownTableDeleteColumn,
            C::MarkdownTableAlignColumn,
            C::MarkdownTableMoveColumnLeft,
            C::MarkdownTableMoveColumnRight,
            C::MarkdownTableSortByColumn,
            C::MarkdownTableOfContents,
            C::ReopenWithEncoding,
            C::SaveWithEncoding,
            C::ChangeLineEnding,
        ],
    },
    Topic {
        icon: icons::CODE,
        title: |t| t.gt_carets,
        intro: |t| t.gi_carets,
        commands: &[
            C::SelectNextOccurrence,
            C::CursorUndo,
            C::SubwordLeft,
            C::SelectAllOccurrences,
            C::ExpandSelection,
            C::ShrinkSelection,
            C::AddCaretAbove,
            C::AddCaretBelow,
            C::CaretsAtLineEnds,
            C::ColumnSelectDown,
            C::ColumnSelectRight,
            C::SingleCaret,
        ],
    },
    Topic {
        icon: icons::SEARCH,
        title: |t| t.gt_search,
        intro: |t| t.gi_search,
        commands: &[
            C::Find,
            C::Replace,
            C::FindNext,
            C::FindPrevious,
            C::FindInProject,
            C::ReplaceInProject,
            C::GoToFile,
            C::GoToLine,
            C::GoToSymbolInProject,
            C::GoToBracket,
            C::GoToMatchingTag,
            C::NextTab,
            C::PreviousTab,
            C::ToggleBookmark,
            C::NextBookmark,
            C::PreviousBookmark,
            C::ClearBookmarks,
        ],
    },
    Topic {
        icon: icons::SPARKLE,
        title: |t| t.gt_lsp,
        intro: |t| t.gi_lsp,
        commands: &[
            C::TriggerSuggest,
            C::ShowHover,
            C::GoToDefinition,
            C::PeekDefinition,
            C::GoToTypeDefinition,
            C::GoToImplementation,
            C::ShowIncomingCalls,
            C::ShowOutgoingCalls,
            C::ShowSupertypes,
            C::ShowSubtypes,
            C::OpenLink,
            C::GoToSymbol,
            C::ShowOutline,
            C::AskAssistant,
            C::EditWithAssistant,
            C::FixWithAssistant,
            C::AskAgent,
            C::SuggestCode,
            C::ToggleInlineSuggestions,
            C::GoBack,
            C::GoForward,
            C::GoLastEdit,
            C::FindReferences,
            C::RenameSymbol,
            C::CodeAction,
            C::NextProblem,
            C::PreviousProblem,
            C::ShowProblems,
            C::LanguageServerInfo,
        ],
    },
    Topic {
        icon: icons::DEBUG,
        title: |t| t.gt_debug,
        intro: |t| t.gi_debug,
        commands: &[
            C::ToggleBreakpoint,
            C::EditBreakpoint,
            C::AttachDebugger,
            C::StartDebugging,
            C::StepOver,
            C::StepInto,
            C::StepOut,
            C::PauseDebugging,
            C::RestartDebugging,
            C::StopDebugging,
            C::RemoveAllBreakpoints,
            C::ShowDebugger,
        ],
    },
    Topic {
        icon: icons::BRANCH,
        title: |t| t.gt_git,
        intro: |t| t.gi_git,
        commands: &[
            C::ShowGit,
            C::GitDiff,
            C::NextChange,
            C::PreviousChange,
            C::RevertChange,
            C::StageChange,
            C::GitStageAll,
            C::GitCommit,
            C::UnderstandChange,
            C::GitSwitchBranch,
            C::GitCreateBranch,
            C::GitMergeBranch,
            C::GitDeleteBranch,
            C::GitPull,
            C::GitPush,
            C::GitStash,
            C::GitStashes,
            C::ShowGitHistory,
            C::CopyLineLink,
            C::OpenLineLink,
        ],
    },
    Topic {
        icon: icons::GLOBE,
        title: |t| t.ol_card,
        intro: |t| t.ac_guide,
        commands: &[
            C::OpenOnlineProject,
            C::GitClone,
            C::PublishOnline,
            C::GitPull,
            C::ShowOnlineProjects,
            C::OnlineFolders,
            C::TrustFolder,
        ],
    },
    Topic {
        icon: icons::PLUG,
        title: |t| t.ss_card,
        intro: |t| t.ss_guide,
        commands: &[C::OpenSshFolder, C::ShowSshFolder],
    },
    Topic {
        icon: icons::HISTORY,
        title: |t| t.gt_timeline,
        intro: |t| t.gi_timeline,
        commands: &[
            C::ShowTimeline,
            C::ShowAgentFiles,
            C::CompareWithSaved,
            C::CompareWithClipboard,
            C::CompareWithFile,
            C::OpenInHexViewer,
        ],
    },
    Topic {
        icon: icons::SHIELD,
        title: |t| t.dg_title,
        intro: |t| t.gi_guardian,
        commands: &[C::ShowDependencies, C::ExportSbom],
    },
    Topic {
        icon: icons::PULSE,
        title: |t| t.ph_title,
        intro: |t| t.gi_health,
        commands: &[C::ShowProjectHealth],
    },
    Topic {
        icon: icons::RADAR,
        title: |t| t.rd_title,
        intro: |t| t.gi_radar,
        commands: &[C::ShowRadar],
    },
    Topic {
        icon: icons::FLAME,
        title: |t| t.hs_title,
        intro: |t| t.gi_hotspots,
        commands: &[C::ShowHotspots],
    },
    Topic {
        icon: icons::GRAPH,
        title: |t| t.pg_title,
        intro: |t| t.gi_graph,
        commands: &[C::ShowGraph, C::WhatMayBreak],
    },
    Topic {
        icon: icons::PINNED,
        title: |t| t.pm_title,
        intro: |t| t.gi_memory,
        commands: &[C::ShowMemory, C::PinNote],
    },
    Topic {
        icon: icons::PIPELINE,
        title: |t| t.vp_title,
        intro: |t| t.gi_pipeline,
        commands: &[C::ShowPipeline],
    },
    Topic {
        icon: icons::MERGE,
        title: |t| t.mr_title,
        intro: |t| t.gi_reviews,
        commands: &[C::ShowReviews],
    },
    Topic {
        icon: icons::PEOPLE,
        title: |t| t.eq_title,
        intro: |t| t.gi_team,
        commands: &[C::ShowTeam],
    },
    Topic {
        icon: icons::REGEX,
        title: |t| t.rx_title,
        intro: |t| t.gi_regex,
        commands: &[C::ShowRegexLab],
    },
    Topic {
        icon: icons::GLOBE,
        title: |t| t.hc_title,
        intro: |t| t.gi_http,
        commands: &[C::SendHttpRequest],
    },
    Topic {
        icon: icons::TOUR,
        title: |t| t.ct_title,
        intro: |t| t.gi_tours,
        commands: &[C::ShowTours, C::AddTourStep],
    },
    Topic {
        icon: icons::PULSE,
        title: |t| t.po_title,
        intro: |t| t.gi_observatory,
        commands: &[C::ShowObservatory],
    },
    Topic {
        icon: icons::BUILD_FLOW,
        title: |t| t.bf_title,
        intro: |t| t.gi_build_flow,
        commands: &[C::ShowBuildFlow],
    },
    Topic {
        icon: icons::BUILD_CENTER,
        title: |t| t.bc_title,
        intro: |t| t.gi_build_center,
        commands: &[C::ShowBuildCenter],
    },
    Topic {
        icon: icons::CONTAINER,
        title: |t| t.cn_title,
        intro: |t| t.gi_container,
        commands: &[C::ShowDevContainer],
    },
    Topic {
        icon: icons::WORKFLOW,
        title: |t| t.wf_title,
        intro: |t| t.gi_workflows,
        commands: &[C::ShowWorkflows],
    },
    Topic {
        icon: icons::KEYWORD,
        title: |t| t.command(C::ShowOwnCommands),
        intro: |t| t.gi_own,
        commands: &[
            C::ShowOwnCommands,
            C::ToggleMacroRecording,
            C::PlayMacro,
            C::KeepMacro,
        ],
    },
    Topic {
        icon: icons::WORKTREE,
        title: |t| t.pw_title,
        intro: |t| t.gi_workspaces,
        commands: &[C::ShowWorkspaces],
    },
    Topic {
        icon: icons::PEOPLE,
        title: |t| t.km_title,
        intro: |t| t.gi_knowledge,
        commands: &[C::ShowKnowledgeMap],
    },
    Topic {
        icon: icons::LOGS,
        title: |t| t.ll_title,
        intro: |t| t.gi_log_lens,
        commands: &[C::ShowLogLens],
    },
    Topic {
        icon: icons::TABLE,
        title: |t| t.dv_title,
        intro: |t| t.gi_data_viewer,
        commands: &[C::ShowDataViewer],
    },
    Topic {
        icon: icons::VARIABLES,
        title: |t| t.ei_title,
        intro: |t| t.gi_env_inspector,
        commands: &[C::ShowEnvInspector],
    },
    Topic {
        icon: icons::CALENDAR,
        title: |t| t.jn_title,
        intro: |t| t.gi_work_journal,
        commands: &[C::ShowWorkJournal],
    },
    Topic {
        icon: icons::BEAKER,
        title: |t| t.cp_title,
        intro: |t| t.gi_code_playground,
        commands: &[C::ShowCodePlayground],
    },
    Topic {
        icon: icons::WHITESPACE,
        title: |t| t.ug_title,
        intro: |t| t.gi_unicode_guard,
        commands: &[C::ShowUnicodeGuard],
    },
    Topic {
        icon: icons::PASS,
        title: |t| t.tr_title,
        intro: |t| t.gi_test_radar,
        commands: &[C::ShowTestRadar, C::RunTestAtCaret, C::MeasureTriedLines],
    },
    Topic {
        icon: icons::PAINTCAN,
        title: |t| t.co_title,
        intro: |t| t.gi_color_studio,
        commands: &[C::ShowColorStudio],
    },
    Topic {
        icon: icons::TAG,
        title: |t| t.cw_title,
        intro: |t| t.gi_changelog_writer,
        commands: &[C::ShowChangelogWriter],
    },
    Topic {
        icon: icons::DATABASE,
        title: |t| t.rw_title,
        intro: |t| t.gi_repo_weight,
        commands: &[C::ShowRepoWeight],
    },
    Topic {
        icon: icons::PLUG,
        title: |t| t.pt_title,
        intro: |t| t.gi_port_monitor,
        commands: &[C::ShowPortMonitor],
    },
    Topic {
        icon: icons::DATABASE,
        title: |t| t.db_title,
        intro: |t| t.gi_database_studio,
        commands: &[C::ShowDatabaseStudio],
    },
    Topic {
        icon: icons::LOCK,
        title: |t| t.sc_title,
        intro: |t| t.gi_security_scanner,
        commands: &[C::ShowSecurityScanner],
    },
    Topic {
        icon: icons::KEY,
        title: |t| t.dc_title,
        intro: |t| t.gi_decoder,
        commands: &[C::ShowDecoder],
    },
    Topic {
        icon: icons::GLOBE,
        title: |t| t.ws_title,
        intro: |t| t.gi_web_security,
        commands: &[C::ShowWebSecurity],
    },
    Topic {
        icon: icons::HISTORY,
        title: |t| t.sh_title,
        intro: |t| t.gi_secret_history,
        commands: &[C::ShowSecretHistory],
    },
    Topic {
        icon: icons::SHIELD,
        title: |t| t.tm_title,
        intro: |t| t.gi_threat_model,
        commands: &[C::ShowThreatModel],
    },
    Topic {
        icon: icons::SHIELD,
        title: |t| t.sl_title,
        intro: |t| t.gi_security_lab,
        commands: &[C::ShowSecurityLab],
    },
    Topic {
        icon: icons::SHIELD,
        title: |t| t.tk_title,
        intro: |t| t.gi_security_toolkit,
        commands: &[C::ShowSecurityToolkit],
    },
    Topic {
        icon: icons::SPARKLE,
        title: |t| t.menu_ai,
        intro: |t| t.gi_ai_tools,
        commands: &[
            C::ExplainWithAi,
            C::DocumentWithAi,
            C::TestsWithAi,
            C::OptimizeWithAi,
            C::SimplifyWithAi,
            C::ProofreadWithAi,
            C::WriteCommitMessage,
            C::ShowAiShell,
            C::ShowAiReview,
            C::ShowAiTranslate,
            C::CompareModels,
        ],
    },
    Topic {
        icon: icons::GAME,
        title: |t| t.gm_title,
        intro: |t| t.gi_game_studio,
        commands: &[C::ShowGameStudio],
    },
    Topic {
        icon: icons::BEAKER,
        title: |t| t.ms_title,
        intro: |t| t.gi_model_studio,
        commands: &[C::ShowModelStudio],
    },
    Topic {
        icon: icons::EXTENSIONS,
        title: |t| t.extensions,
        intro: |t| t.gi_extensions,
        commands: &[C::ShowExtensions, C::InstallExtension],
    },
    Topic {
        icon: icons::CODE,
        title: |t| t.nvim_section,
        intro: |t| t.gi_neovim,
        commands: &[C::ToggleNeovim],
    },
    Topic {
        icon: icons::TERMINAL,
        title: |t| t.gt_terminal,
        intro: |t| t.gi_terminal,
        commands: &[
            C::ToggleTerminal,
            C::NewTerminal,
            C::SplitTerminal,
            C::ChooseTerminalTheme,
            C::TerminalOutputToEditor,
            C::RunSelectionInTerminal,
            C::RunTask,
            C::RunBuildTask,
            C::RerunLastTask,
            C::ShowProjectTools,
            C::ToggleReleaseProfile,
            C::ClearTerminal,
            C::RenameTerminal,
            C::KillTerminal,
        ],
    },
    Topic {
        icon: icons::COFFEE,
        title: |t| t.gt_comfort,
        intro: |t| t.gi_comfort,
        commands: &[
            C::ToggleFocus,
            C::NextArea,
            C::PreviousArea,
            C::ToggleWordWrap,
            C::ToggleReadOnly,
            C::SplitEditor,
            C::SplitEditorDown,
            C::ToggleSplitOrientation,
            C::FocusLeftSide,
            C::FocusRightSide,
            C::MarkdownPreview,
            C::LivePreview,
            C::StopLivePreview,
            C::TakeBreak,
            C::ToggleTheme,
            C::ZoomIn,
            C::ZoomOut,
            C::ZoomReset,
            C::EditorZoomIn,
            C::EditorZoomOut,
            C::EditorZoomReset,
            C::ToggleLeftSidebar,
            C::ToggleRightSidebar,
            C::ToggleBottomPanel,
        ],
    },
];

/// The index of the topic « Understand a project ».
pub(crate) const PROJECT: usize = 1;

/// The index of the list of every shortcut.
pub(crate) const ALL: usize = TOPICS.len();

/// Whether a command matches what is looked for: by its name, its
/// identifier or its keys, every word somewhere.
fn matches(query: &str, name: &str, id: &str, keys: Option<&str>) -> bool {
    let hay = folded(&format!("{name} {id} {}", keys.unwrap_or_default()));
    folded(query)
        .split_whitespace()
        .all(|word| hay.contains(word))
}

/// How well a command matches: lower comes first. A key typed exactly
/// wins, then a name with a word that starts with what was typed.
fn rank(query: &str, name: &str, keys: Option<&str>) -> u8 {
    let q = folded(query.trim());
    if q.is_empty() {
        return 0;
    }
    if keys.is_some_and(|k| folded(k) == q) {
        return 0;
    }
    let name = folded(name);
    if name.starts_with(&q) {
        1
    } else if name.split_whitespace().any(|w| w.starts_with(&q)) {
        2
    } else {
        3
    }
}

/// A line: the command, its keys, and a button to try it.
fn row(
    ui: &mut Ui,
    wb: &Workbench,
    t: &Strings,
    colors: &Palette,
    command: CommandId,
    run: &mut Option<CommandId>,
) {
    let height = 30.0;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if r.hovered() {
        ui.painter()
            .rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.04));
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(8.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    let ui = &mut child;
    let try_it = ui
        .add(egui::Button::new(RichText::new(t.guide_try).size(11.5)).small())
        .on_hover_text(command.id());
    if try_it.clicked() {
        *run = Some(command);
    }
    ui.add_space(6.0);
    match wb.config.keymap.label(command) {
        Some(keys) => {
            Frame::new()
                .fill(mix(colors.surface_alt, colors.background, 0.4))
                .stroke(egui::Stroke::new(1.0, colors.border))
                .corner_radius(5)
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(keys)
                            .font(egui::FontId::monospace(11.5))
                            .color(colors.text),
                    );
                });
        }
        None => {
            ui.label(
                RichText::new(t.guide_no_key)
                    .size(11.0)
                    .italics()
                    .color(colors.text_muted),
            );
        }
    }
    // The name takes the room left, and is cut there: whole under the pointer.
    ui.add_space(6.0);
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.add(egui::Label::new(RichText::new(t.command(command)).color(colors.text)).truncate());
    });
}

/// The guide, over the window.
pub(crate) fn window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    let Some(mut state) = wb.app.guide.take() else {
        return;
    };
    let screen = ctx.content_rect();
    let size = vec2(
        (screen.width() - 40.0).clamp(320.0, 860.0),
        (screen.height() - 80.0).clamp(300.0, 600.0),
    );
    let mut open = true;
    let mut run = None;
    let narrow = size.x < 620.0;
    let window = Id::unique("vyron-guide");
    let escape = crate::modal::escape(ctx, window);
    crate::modal::veil(ctx, window);
    egui::Window::new(RichText::new(t.guide_title).strong())
        .id(window)
        .order(egui::Order::Foreground)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .fixed_size(size)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let topics = |ui: &mut Ui, state: &mut GuideState| {
                let mut pick = |ui: &mut Ui, i: usize, icon: &str, title: &str| {
                    let selected = state.topic == i;
                    let text = RichText::new(format!("{icon}  {title}")).color(if selected {
                        colors.text
                    } else {
                        colors.text_muted
                    });
                    if ui.add(egui::Button::selectable(selected, text)).clicked() {
                        state.topic = i;
                        state.focus = i == ALL;
                    }
                };
                for (i, topic) in TOPICS.iter().enumerate() {
                    pick(ui, i, topic.icon, (topic.title)(t));
                }
                pick(ui, ALL, icons::KEYWORD, t.gt_all);
            };
            if narrow {
                ui.horizontal_wrapped(|ui| topics(ui, &mut state));
                ui.separator();
                content(ui, wb, &mut state, t, colors, &mut run);
            } else {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(200.0);
                        // Many topics: the list scrolls when the window is short.
                        ScrollArea::vertical()
                            .id_salt("vyron-guide-topics")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                topics(ui, &mut state);
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| content(ui, wb, &mut state, t, colors, &mut run));
                });
            }
        });
    crate::modal::ring_on_cross(ctx, window, colors);
    if escape {
        open = false;
    }
    if let Some(command) = run {
        // The command shows itself: the guide makes room.
        wb.queue.push(command);
        open = false;
    }
    if open {
        wb.app.guide = Some(state);
    } else {
        wb.focus_editor = true;
    }
}

fn content(
    ui: &mut Ui,
    wb: &Workbench,
    state: &mut GuideState,
    t: &Strings,
    colors: &Palette,
    run: &mut Option<CommandId>,
) {
    if state.topic >= ALL {
        let r = ui.add(
            egui::TextEdit::singleline(&mut state.query)
                .hint_text(t.guide_search)
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut state.focus) {
            r.request_focus();
        }
        ui.add_space(4.0);
        let mut found: Vec<CommandId> = CommandId::ALL
            .iter()
            .copied()
            .filter(|&c| {
                matches(
                    &state.query,
                    t.command(c),
                    c.id(),
                    wb.config.keymap.label(c),
                )
            })
            .collect();
        // What starts with the words comes first.
        found.sort_by_key(|&c| rank(&state.query, t.command(c), wb.config.keymap.label(c)));
        ScrollArea::vertical()
            .id_salt("vyron-guide-all")
            .auto_shrink(false)
            .max_height(ui.available_height() - 72.0)
            .show(ui, |ui| {
                if found.is_empty() {
                    ui.label(RichText::new(t.guide_nothing).color(colors.text_muted));
                }
                for c in found {
                    row(ui, wb, t, colors, c, run);
                }
            });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(icons::INFO).color(colors.info));
            ui.label(
                RichText::new(t.guide_keys_note)
                    .size(12.0)
                    .color(colors.text_muted),
            );
        });
        if ui.link(t.command(CommandId::OpenSettingsFile)).clicked() {
            *run = Some(CommandId::OpenSettingsFile);
        }
        return;
    }
    let topic = &TOPICS[state.topic];
    ScrollArea::vertical()
        .id_salt(("vyron-guide-topic", state.topic))
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(topic.icon).size(22.0).color(colors.accent));
                ui.label(
                    RichText::new((topic.title)(t))
                        .font(strong(19.0))
                        .color(colors.text),
                );
            });
            ui.add_space(6.0);
            for paragraph in (topic.intro)(t).split("\n\n") {
                ui.label(RichText::new(paragraph).size(13.5).color(mix(
                    colors.text,
                    colors.text_muted,
                    0.35,
                )));
                ui.add_space(4.0);
            }
            ui.add_space(8.0);
            for &c in topic.commands {
                row(ui, wb, t, colors, c, run);
            }
        });
}

/// The tips of the welcome screen, a few at a time.
pub(crate) fn tips(t: &Strings) -> [&'static str; 12] {
    [
        t.tip_guide,
        t.tip_palette,
        t.tip_goto,
        t.tip_lsp,
        t.tip_carets,
        t.tip_rename,
        t.tip_problems,
        t.tip_lines,
        t.tip_git,
        t.tip_terminal,
        t.tip_settings,
        t.tip_focus,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_by_name_id_or_keys() {
        assert!(matches("ren", "Rename Symbol", "editor.rename", Some("F2")));
        assert!(matches("f2", "Rename Symbol", "editor.rename", Some("F2")));
        assert!(matches(
            "symbol rename",
            "Rename Symbol",
            "editor.rename",
            None
        ));
        assert!(!matches(
            "git",
            "Rename Symbol",
            "editor.rename",
            Some("F2")
        ));
        assert!(matches("", "x", "y", None));
    }

    #[test]
    fn best_first() {
        assert!(rank("ren", "Rename Symbol", Some("F2")) < rank("ren", "Preferences", None));
        assert_eq!(rank("f2", "Rename Symbol", Some("F2")), 0);
    }

    #[test]
    fn every_topic_has_commands() {
        for topic in TOPICS {
            assert!(!topic.commands.is_empty());
        }
    }
}
