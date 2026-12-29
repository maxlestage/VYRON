//! The menus of the title bar.

use super::*;

/// A menu item for a command.
pub(super) fn item(ui: &mut Ui, wb: &mut Workbench, t: &Strings, command: CommandId) {
    if command.is_security() && !wb.config.settings.layout.security_tools {
        return;
    }
    let mut button = Button::new(t.command(command));
    if let Some(label) = wb.config.keymap.label(command) {
        button = button.shortcut_text(label.to_owned());
    }
    if ui.add(button).clicked() {
        wb.queue.push(command);
        ui.close();
    }
}

/// The room a menu leaves under it, and above it for the title bar.
pub(super) const MENU_ROOM: f32 = 72.0;

/// A menu of the title bar, or one of its submenus. Its items scroll when
/// they are taller than the window: it opens under the title bar and all
/// of it can be reached.
pub(super) fn menu(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.menu_button(title, |ui| {
        let max = (ui.ctx().content_rect().height() - MENU_ROOM).max(160.0);
        // The room of the menu is the window, not the size it had the
        // frame before: else it would never grow back.
        let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), max));
        ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            ScrollArea::vertical()
                .id_salt(("vyron-menu", title))
                .max_height(max)
                .show(ui, add);
        });
    });
}

/// The titles of the menus of the title bar, in their order.
pub(super) fn menu_titles(t: &Strings) -> [&str; 8] {
    [
        t.menu_file,
        t.menu_edit,
        t.menu_selection,
        t.menu_view,
        t.menu_understand,
        t.tools,
        t.debug,
        t.menu_help,
    ]
}

pub(super) fn menus(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings) {
    menu(ui, t.menu_file, |ui| file_menu(ui, wb, t));
    menu(ui, t.menu_edit, |ui| edit_menu(ui, wb, t));
    menu(ui, t.menu_selection, |ui| selection_menu(ui, wb, t));
    menu(ui, t.menu_view, |ui| view_menu(ui, wb, t));
    // What understands the project comes before the other tools.
    menu(ui, t.menu_understand, |ui| understand_menu(ui, wb, t));
    menu(ui, t.tools, |ui| tools_menu(ui, wb, t));
    menu(ui, t.debug, |ui| debug_menu(ui, wb, t));
    menu(ui, t.menu_help, |ui| help_menu(ui, wb, t));
}

/// File: new, open, save, close.
fn file_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    for c in [
        CommandId::NewFile,
        CommandId::NewFileFromSelection,
        CommandId::MoveSelectionToNewFile,
        CommandId::OpenFile,
        CommandId::OpenFolder,
        CommandId::OpenOnlineProject,
        CommandId::GitClone,
        CommandId::ShowOnlineProjects,
        CommandId::OnlineFolders,
        CommandId::OpenSshFolder,
        CommandId::ShowSshFolder,
        CommandId::OpenRecent,
    ] {
        item(ui, wb, t, c);
    }
    let recent = wb.recent_folders().to_vec();
    menu(ui, t.recent_menu, |ui| {
        if recent.is_empty() {
            ui.weak(t.welcome_no_recent);
        }
        for folder in recent {
            if ui.button(wb.shown_path(&folder)).clicked() {
                wb.open_folder(folder);
                ui.close();
            }
        }
    });
    ui.separator();
    for c in [
        CommandId::Save,
        CommandId::SaveAs,
        CommandId::SaveWithoutFormatting,
        CommandId::SaveAll,
        CommandId::ToggleAutoSave,
        CommandId::RevertFile,
        CommandId::ShowTimeline,
        CommandId::ShowAgentFiles,
        CommandId::CopyRelativePath,
        CommandId::CopyPathAndLine,
    ] {
        item(ui, wb, t, c);
    }
    if wb.is_online() {
        ui.separator();
        item(ui, wb, t, CommandId::PublishOnline);
    }
    ui.separator();
    for c in [
        CommandId::CloseTab,
        CommandId::CloseOtherTabs,
        CommandId::CloseSavedTabs,
        CommandId::CloseAllTabs,
        CommandId::ReopenClosedTab,
        CommandId::ReopenAllClosedTabs,
        CommandId::CloseFolder,
    ] {
        item(ui, wb, t, c);
    }
    if wb.app.restricted && !wb.is_ssh() {
        item(ui, wb, t, CommandId::TrustFolder);
    }
    ui.separator();
    for c in [
        CommandId::OpenSettings,
        CommandId::OpenSettingsFile,
        CommandId::ReloadSettings,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    item(ui, wb, t, CommandId::Quit);
}

/// Edit: undo, copy, find, lines, places of the code.
fn edit_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    for c in [CommandId::Undo, CommandId::Redo] {
        item(ui, wb, t, c);
    }
    ui.separator();
    item(ui, wb, t, CommandId::CopyWithColors);
    item(ui, wb, t, CommandId::CopyAsMarkdown);
    item(ui, wb, t, CommandId::InsertValue);
    item(ui, wb, t, CommandId::PasteFromHistory);
    ui.separator();
    item(ui, wb, t, CommandId::ToggleMacroRecording);
    item(ui, wb, t, CommandId::PlayMacro);
    item(ui, wb, t, CommandId::KeepMacro);
    item(ui, wb, t, CommandId::ShowOwnCommands);
    ui.separator();
    for c in [
        CommandId::Find,
        CommandId::Replace,
        CommandId::FindInProject,
        CommandId::ReplaceInProject,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [
        CommandId::ToggleComment,
        CommandId::ToggleBlockComment,
        CommandId::DuplicateLine,
        CommandId::CopyLineUp,
        CommandId::CopyLineDown,
        CommandId::MoveLineUp,
        CommandId::MoveLineDown,
        CommandId::InsertLineBelow,
        CommandId::InsertLineAbove,
        CommandId::DeleteLine,
        CommandId::ToggleSpellCheck,
    ] {
        item(ui, wb, t, c);
    }
    menu(ui, t.menu_transform, |ui| transform_menu(ui, wb, t));
    menu(ui, t.folding, |ui| {
        for c in [
            CommandId::Fold,
            CommandId::Unfold,
            CommandId::FoldAll,
            CommandId::UnfoldAll,
        ] {
            item(ui, wb, t, c);
        }
        ui.separator();
        for c in CommandId::FOLD_LEVELS {
            item(ui, wb, t, c);
        }
    });
    ui.separator();
    item(ui, wb, t, CommandId::GoToFile);
    item(ui, wb, t, CommandId::GoToLine);
    item(ui, wb, t, CommandId::GoToSymbol);
    item(ui, wb, t, CommandId::GoToSymbolInProject);
    ui.separator();
    for c in [
        CommandId::GoToDefinition,
        CommandId::PeekDefinition,
        CommandId::GoToTypeDefinition,
        CommandId::GoToImplementation,
        CommandId::FindReferences,
        CommandId::WhatMayBreak,
        CommandId::ShowIncomingCalls,
        CommandId::ShowOutgoingCalls,
        CommandId::ShowSupertypes,
        CommandId::ShowSubtypes,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    item(ui, wb, t, CommandId::GoBack);
    item(ui, wb, t, CommandId::GoForward);
    item(ui, wb, t, CommandId::GoLastEdit);
    item(ui, wb, t, CommandId::GoToBracket);
    item(ui, wb, t, CommandId::GoToMatchingTag);
    ui.separator();
    for c in [
        CommandId::ToggleBookmark,
        CommandId::NextBookmark,
        CommandId::PreviousBookmark,
        CommandId::ClearBookmarks,
    ] {
        item(ui, wb, t, c);
    }
}

/// What changes the text selected.
fn transform_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    for c in [
        CommandId::SortLinesAscending,
        CommandId::SortLinesDescending,
        CommandId::SortLinesByLength,
        CommandId::SortLinesByNumber,
        CommandId::SortLinesByColumn,
        CommandId::SortWords,
        CommandId::ReverseLines,
        CommandId::NumberLines,
        CommandId::ShuffleLines,
        CommandId::UniqueLines,
        CommandId::RemoveBlankLines,
        CommandId::JoinLines,
        CommandId::SplitIntoLines,
        CommandId::Rewrap,
        CommandId::KeepMatchingLines,
        CommandId::DeleteMatchingLines,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    item(ui, wb, t, CommandId::Uppercase);
    item(ui, wb, t, CommandId::Lowercase);
    item(ui, wb, t, CommandId::SwapCase);
    item(ui, wb, t, CommandId::RemoveAccents);
    item(ui, wb, t, CommandId::ReverseText);
    item(ui, wb, t, CommandId::TransposeCharacters);
    item(ui, wb, t, CommandId::TransposeWords);
    item(ui, wb, t, CommandId::TitleCase);
    item(ui, wb, t, CommandId::SentenceCase);
    ui.separator();
    item(ui, wb, t, CommandId::IncrementNumber);
    item(ui, wb, t, CommandId::DecrementNumber);
    item(ui, wb, t, CommandId::ConvertNumberBase);
    ui.separator();
    for c in [
        CommandId::SnakeCase,
        CommandId::CamelCase,
        CommandId::PascalCase,
        CommandId::KebabCase,
        CommandId::ConstantCase,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    item(ui, wb, t, CommandId::TrimTrailingWhitespace);
    item(ui, wb, t, CommandId::TrimFinalNewlines);
    item(ui, wb, t, CommandId::IndentWithSpaces);
    item(ui, wb, t, CommandId::IndentWithTabs);
    ui.separator();
    item(ui, wb, t, CommandId::EncodeSelection);
    item(ui, wb, t, CommandId::DecodeSelection);
    item(ui, wb, t, CommandId::EscapeString);
    item(ui, wb, t, CommandId::UnescapeString);
    ui.separator();
    item(ui, wb, t, CommandId::Calculate);
    item(ui, wb, t, CommandId::SumSelection);
    item(ui, wb, t, CommandId::ToggleQuotes);
    item(ui, wb, t, CommandId::StraightenQuotes);
    item(ui, wb, t, CommandId::RemoveBrackets);
    item(ui, wb, t, CommandId::WrapWithTag);
    item(ui, wb, t, CommandId::RemoveTag);
    item(ui, wb, t, CommandId::ToggleValue);
    item(ui, wb, t, CommandId::AlignLines);
    item(ui, wb, t, CommandId::AlignColumns);
    item(ui, wb, t, CommandId::ShrinkColumns);
    item(ui, wb, t, CommandId::ToMarkdownTable);
    item(ui, wb, t, CommandId::MarkdownTableToCsv);
}

/// Selection: carets, words, columns.
fn selection_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    item(ui, wb, t, CommandId::SelectAll);
    ui.separator();
    for c in [
        CommandId::SelectNextOccurrence,
        CommandId::SelectAllOccurrences,
        CommandId::ExpandSelection,
        CommandId::ShrinkSelection,
        CommandId::SelectInsideBrackets,
        CommandId::SelectLines,
        CommandId::SelectParagraph,
        CommandId::DuplicateSelection,
        CommandId::AddCaretAbove,
        CommandId::AddCaretBelow,
        CommandId::CaretsAtLineEnds,
        CommandId::SingleCaret,
        CommandId::CursorUndo,
        CommandId::CursorRedo,
        CommandId::SubwordLeft,
        CommandId::SubwordRight,
        CommandId::SelectSubwordLeft,
        CommandId::SelectSubwordRight,
        CommandId::DeleteSubwordLeft,
        CommandId::DeleteSubwordRight,
        CommandId::DeleteToLineStart,
        CommandId::DeleteToLineEnd,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [
        CommandId::ColumnSelectUp,
        CommandId::ColumnSelectDown,
        CommandId::ColumnSelectLeft,
        CommandId::ColumnSelectRight,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    // How to add carets with the mouse.
    ui.label(
        RichText::new(t.carets_mouse_help)
            .small()
            .color(ui.visuals().weak_text_color()),
    );
}

/// View: panels, sides, theme, zoom.
fn view_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    item(ui, wb, t, CommandId::CommandPalette);
    ui.separator();
    for c in [
        CommandId::ShowExplorer,
        CommandId::ShowOutline,
        CommandId::ToggleLeftSidebar,
        CommandId::ToggleRightSidebar,
        CommandId::ToggleBottomPanel,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [
        CommandId::SplitEditor,
        CommandId::SplitEditorDown,
        CommandId::ToggleSplitOrientation,
        CommandId::FocusLeftSide,
        CommandId::FocusRightSide,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [
        CommandId::NextArea,
        CommandId::PreviousArea,
        CommandId::ToggleFocus,
        CommandId::MarkdownPreview,
        CommandId::LivePreview,
        CommandId::TakeBreak,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [
        CommandId::ToggleTheme,
        CommandId::ZoomIn,
        CommandId::ZoomOut,
        CommandId::ZoomReset,
        CommandId::EditorZoomIn,
        CommandId::EditorZoomOut,
        CommandId::EditorZoomReset,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [CommandId::NextTab, CommandId::PreviousTab] {
        item(ui, wb, t, c);
    }
}

/// What understands the project: its health first, then the views that read
/// it, what the team knows of it, and the agent.
fn understand_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    item(ui, wb, t, CommandId::ShowProjectHealth);
    item(ui, wb, t, CommandId::WhatMayBreak);
    item(ui, wb, t, CommandId::UnderstandChange);
    item(ui, wb, t, CommandId::SearchByMeaning);
    ui.separator();
    for c in [
        CommandId::ShowHotspots,
        CommandId::ShowKnowledgeMap,
        CommandId::ShowGraph,
        CommandId::ShowRadar,
        CommandId::ShowTestRadar,
        CommandId::RunTestAtCaret,
        CommandId::MeasureTriedLines,
        CommandId::ShowDependencies,
        CommandId::ShowTimeline,
        CommandId::ShowRepoWeight,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [
        CommandId::ShowMemory,
        CommandId::PinNote,
        CommandId::ShowTours,
        CommandId::AddTourStep,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    item(ui, wb, t, CommandId::AskAgent);
    item(ui, wb, t, CommandId::ShowAgentFiles);
    item(ui, wb, t, CommandId::ShowAiJournal);
}

/// The tools of VYRON, and its AI.
fn tools_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    menu(ui, t.menu_ai, |ui| {
        for c in [
            CommandId::AskAssistant,
            CommandId::EditWithAssistant,
            CommandId::FixWithAssistant,
            CommandId::AskAgent,
            CommandId::SuggestCode,
            CommandId::ToggleInlineSuggestions,
        ] {
            item(ui, wb, t, c);
        }
        ui.separator();
        for c in [
            CommandId::ExplainWithAi,
            CommandId::DocumentWithAi,
            CommandId::TestsWithAi,
            CommandId::OptimizeWithAi,
            CommandId::SimplifyWithAi,
            CommandId::ProofreadWithAi,
            CommandId::WriteCommitMessage,
        ] {
            item(ui, wb, t, c);
        }
        ui.separator();
        for c in [
            CommandId::ShowAiShell,
            CommandId::ShowAiReview,
            CommandId::ShowAiTranslate,
            CommandId::CompareModels,
        ] {
            item(ui, wb, t, c);
        }
    });
    ui.separator();
    for c in [
        CommandId::ShowReviews,
        CommandId::ShowTeam,
        CommandId::ShowPipeline,
        CommandId::ShowObservatory,
        CommandId::ShowBuildFlow,
        CommandId::ShowBuildCenter,
        CommandId::ShowDevContainer,
        CommandId::ShowWorkflows,
        CommandId::ShowWorkspaces,
        CommandId::ShowLogLens,
        CommandId::ShowDataViewer,
        CommandId::ShowEnvInspector,
        CommandId::ShowWorkJournal,
        CommandId::ShowCodePlayground,
        CommandId::ShowUnicodeGuard,
        CommandId::ShowColorStudio,
        CommandId::ShowChangelogWriter,
        CommandId::ShowPortMonitor,
        CommandId::ShowDatabaseStudio,
        CommandId::ShowSecurityScanner,
        CommandId::ShowDecoder,
        CommandId::ShowWebSecurity,
        CommandId::ShowSecretHistory,
        CommandId::ShowThreatModel,
        CommandId::ShowSecurityLab,
        CommandId::ShowSecurityToolkit,
        CommandId::ShowGameStudio,
        CommandId::ShowModelStudio,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [CommandId::ShowRegexLab, CommandId::SendHttpRequest] {
        item(ui, wb, t, c);
    }
    ui.separator();
    item(ui, wb, t, CommandId::ShowExtensions);
}

/// Debug: run, step, breakpoints.
fn debug_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    for c in [
        CommandId::StartDebugging,
        CommandId::AttachDebugger,
        CommandId::PauseDebugging,
        CommandId::StopDebugging,
        CommandId::RestartDebugging,
    ] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [CommandId::StepOver, CommandId::StepInto, CommandId::StepOut] {
        item(ui, wb, t, c);
    }
    ui.separator();
    for c in [
        CommandId::ToggleBreakpoint,
        CommandId::EditBreakpoint,
        CommandId::RemoveAllBreakpoints,
        CommandId::ShowDebugger,
    ] {
        item(ui, wb, t, c);
    }
}

/// Help: guide, shortcuts, updates.
fn help_menu(ui: &mut Ui, wb: &mut Workbench, t: &'static Strings) {
    item(ui, wb, t, CommandId::ShowGuide);
    item(ui, wb, t, CommandId::ShowShortcuts);
    item(ui, wb, t, CommandId::CommandPalette);
    ui.separator();
    item(ui, wb, t, CommandId::LanguageServerInfo);
    item(ui, wb, t, CommandId::ReportBug);
    ui.separator();
    item(ui, wb, t, CommandId::CheckForUpdates);
    item(ui, wb, t, CommandId::About);
}
