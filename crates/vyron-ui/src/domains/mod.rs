//! The domains of the workbench (B-03 of the roadmap 3.0): each keeps the
//! state of its part of VYRON, runs its commands, takes what its work found
//! and draws its windows, so that the workbench assembles domains instead
//! of holding everything itself.

pub mod ai;
pub mod app;
pub mod config;
pub mod documents;
pub mod editing;
pub mod everyday;
pub mod explorer;
pub mod git;
pub mod guard;
pub mod language;
pub mod layout;
pub mod navigation;
pub mod online;
pub mod project;
pub mod running;
pub mod security;
pub mod ssh;
pub mod studios;
pub mod tabs;
pub mod understand;

use vyron_core::CommandId;

/// The domain that runs a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Domain {
    /// The assistant, the agent, the AI tools.
    Ai,
    /// VYRON itself: folder, extensions, palette, help, updates.
    App,
    /// The settings, the themes, the zoom.
    Config,
    /// The documents as files, and their previews.
    Documents,
    /// What changes the text of the document in front.
    Editing,
    /// The everyday tools.
    Everyday,
    /// The tree of the folder.
    Explorer,
    /// Git and its history.
    Git,
    /// What keeps the work safe.
    Guard,
    /// The language servers.
    Language,
    /// The side bars, the panel, the focus, the breaks.
    Layout,
    /// Moving and selecting in the document in front.
    Navigation,
    /// The projects opened without cloning them.
    Online,
    /// The folders of another computer.
    Ssh,
    /// Going to a file, searching the project, tours, workspaces.
    Project,
    /// The terminals, the tasks, the debugger, HTTP requests.
    Running,
    /// The security tools.
    Security,
    /// The studios.
    Studios,
    /// The tabs.
    Tabs,
    /// The tools that understand the project.
    Understand,
}

impl Domain {
    /// The domain of a command. No catch-all here: a new command does not
    /// compile until it has its domain.
    pub(crate) fn of(command: CommandId) -> Domain {
        match command {
            CommandId::AskAssistant
            | CommandId::EditWithAssistant
            | CommandId::FixWithAssistant
            | CommandId::AskAgent
            | CommandId::ToggleInlineSuggestions
            | CommandId::SuggestCode
            | CommandId::ExplainWithAi
            | CommandId::DocumentWithAi
            | CommandId::TestsWithAi
            | CommandId::OptimizeWithAi
            | CommandId::SimplifyWithAi
            | CommandId::ProofreadWithAi
            | CommandId::WriteCommitMessage
            | CommandId::ShowAiShell
            | CommandId::ShowAiReview
            | CommandId::ShowAiTranslate
            | CommandId::CompareModels => Domain::Ai,
            CommandId::CloseFolder
            | CommandId::TrustFolder
            | CommandId::Quit
            | CommandId::CommandPalette
            | CommandId::ShowExtensions
            | CommandId::InstallExtension
            | CommandId::ToggleNeovim
            | CommandId::ShowGuide
            | CommandId::ShowShortcuts
            | CommandId::ReportBug
            | CommandId::CheckForUpdates
            | CommandId::About => Domain::App,
            CommandId::ToggleTheme
            | CommandId::ZoomIn
            | CommandId::ZoomOut
            | CommandId::ZoomReset
            | CommandId::EditorZoomIn
            | CommandId::EditorZoomOut
            | CommandId::EditorZoomReset
            | CommandId::OpenSettings
            | CommandId::OpenSettingsFile
            | CommandId::ReloadSettings => Domain::Config,
            CommandId::NewFile
            | CommandId::NewFileFromSelection
            | CommandId::MoveSelectionToNewFile
            | CommandId::OpenFile
            | CommandId::OpenFolder
            | CommandId::OpenRecent
            | CommandId::Save
            | CommandId::SaveAs
            | CommandId::SaveWithoutFormatting
            | CommandId::SaveAll
            | CommandId::RevertFile
            | CommandId::CompareWithSaved
            | CommandId::CompareWithClipboard
            | CommandId::CompareWithFile
            | CommandId::ToggleReadOnly
            | CommandId::MarkdownPreview
            | CommandId::ReopenWithEncoding
            | CommandId::SaveWithEncoding
            | CommandId::ChangeLineEnding
            | CommandId::LivePreview
            | CommandId::StopLivePreview => Domain::Documents,
            CommandId::SelectParagraph
            | CommandId::SelectLines
            | CommandId::MoveParagraphUp
            | CommandId::MoveParagraphDown
            | CommandId::DuplicateParagraph
            | CommandId::DeleteParagraph
            | CommandId::SortParagraphs
            | CommandId::SortParagraphsByLength
            | CommandId::ReverseParagraphs
            | CommandId::ShuffleParagraphs
            | CommandId::MergeParagraphs
            | CommandId::SingleCaret
            | CommandId::ToggleComment
            | CommandId::DuplicateLine
            | CommandId::DuplicateSelection
            | CommandId::MoveLineUp
            | CommandId::MoveLineDown
            | CommandId::DeleteLine
            | CommandId::CopyLineUp
            | CommandId::CopyLineDown
            | CommandId::InsertLineBelow
            | CommandId::InsertLineAbove
            | CommandId::ToggleBlockComment
            | CommandId::GoToBracket
            | CommandId::SelectInsideBrackets
            | CommandId::GoToMatchingTag
            | CommandId::TitleCase
            | CommandId::SentenceCase
            | CommandId::SnakeCase
            | CommandId::CamelCase
            | CommandId::PascalCase
            | CommandId::KebabCase
            | CommandId::ConstantCase
            | CommandId::IndentWithSpaces
            | CommandId::IndentWithTabs
            | CommandId::EncodeSelection
            | CommandId::DecodeSelection
            | CommandId::EscapeString
            | CommandId::UnescapeString
            | CommandId::InsertValue
            | CommandId::Rewrap
            | CommandId::Calculate
            | CommandId::SumSelection
            | CommandId::ToggleQuotes
            | CommandId::StraightenQuotes
            | CommandId::RemoveBrackets
            | CommandId::WrapWithTag
            | CommandId::RemoveTag
            | CommandId::ToggleValue
            | CommandId::ConvertNumberBase
            | CommandId::AlignLines
            | CommandId::AlignColumns
            | CommandId::ShrinkColumns
            | CommandId::ToMarkdownTable
            | CommandId::MarkdownTableToCsv
            | CommandId::KeepMatchingLines
            | CommandId::DeleteMatchingLines
            | CommandId::SortLinesAscending
            | CommandId::SortLinesDescending
            | CommandId::UniqueLines
            | CommandId::RemoveBlankLines
            | CommandId::SortLinesByLength
            | CommandId::SortLinesByNumber
            | CommandId::SortWords
            | CommandId::SortLinesByColumn
            | CommandId::ReverseLines
            | CommandId::NumberLines
            | CommandId::ShuffleLines
            | CommandId::JoinLines
            | CommandId::SplitIntoLines
            | CommandId::Uppercase
            | CommandId::Lowercase
            | CommandId::SwapCase
            | CommandId::RemoveAccents
            | CommandId::ReverseText
            | CommandId::TransposeCharacters
            | CommandId::TransposeWords
            | CommandId::IncrementNumber
            | CommandId::DecrementNumber
            | CommandId::PasteFromHistory
            | CommandId::CopyAppend
            | CommandId::CutAppend
            | CommandId::CopyWithColors
            | CommandId::CopyAsMarkdown
            | CommandId::CopyRelativePath
            | CommandId::CopyPathAndLine
            | CommandId::TrimTrailingWhitespace
            | CommandId::TrimFinalNewlines
            | CommandId::Fold
            | CommandId::Unfold
            | CommandId::FoldAll
            | CommandId::UnfoldAll
            | CommandId::FoldLevel1
            | CommandId::FoldLevel2
            | CommandId::FoldLevel3
            | CommandId::FoldLevel4
            | CommandId::FoldLevel5
            | CommandId::FoldLevel6
            | CommandId::FoldLevel7
            | CommandId::ToggleSpellCheck
            | CommandId::CopyLineLink
            | CommandId::OpenLineLink
            | CommandId::OpenLink
            | CommandId::ToggleWordWrap
            | CommandId::JsonMinify
            | CommandId::CopyJsonPath
            | CommandId::JsonSortKeys
            | CommandId::MarkdownBold
            | CommandId::MarkdownItalic
            | CommandId::MarkdownStrikethrough
            | CommandId::MarkdownCode
            | CommandId::MarkdownLink
            | CommandId::MarkdownHeading
            | CommandId::MarkdownBulletList
            | CommandId::MarkdownNumberedList
            | CommandId::MarkdownTaskList
            | CommandId::MarkdownToggleTask
            | CommandId::MarkdownRenumberList
            | CommandId::MarkdownPromoteHeading
            | CommandId::MarkdownDemoteHeading
            | CommandId::MarkdownInsertFootnote
            | CommandId::MarkdownQuote
            | CommandId::MarkdownTable
            | CommandId::MarkdownTableInsertRow
            | CommandId::MarkdownTableInsertColumn
            | CommandId::MarkdownTableDeleteColumn
            | CommandId::MarkdownTableAlignColumn
            | CommandId::MarkdownTableMoveColumnLeft
            | CommandId::MarkdownTableMoveColumnRight
            | CommandId::MarkdownTableSortByColumn
            | CommandId::MarkdownTableOfContents => Domain::Editing,
            CommandId::ShowRegexLab
            | CommandId::ShowLogLens
            | CommandId::ShowDataViewer
            | CommandId::ShowEnvInspector
            | CommandId::ShowWorkJournal
            | CommandId::ShowCodePlayground
            | CommandId::ShowUnicodeGuard
            | CommandId::ShowColorStudio
            | CommandId::ShowPortMonitor
            | CommandId::OpenInHexViewer => Domain::Everyday,
            CommandId::ShowExplorer | CommandId::RefreshExplorer => Domain::Explorer,
            CommandId::NextChange
            | CommandId::PreviousChange
            | CommandId::ShowGit
            | CommandId::GitCommit
            | CommandId::GitStageAll
            | CommandId::GitDiff
            | CommandId::RevertChange
            | CommandId::StageChange
            | CommandId::GitRefresh
            | CommandId::GitSwitchBranch
            | CommandId::GitCreateBranch
            | CommandId::GitMergeBranch
            | CommandId::GitDeleteBranch
            | CommandId::GitFetch
            | CommandId::GitPull
            | CommandId::GitPush
            | CommandId::GitStash
            | CommandId::GitStashes
            | CommandId::UnderstandChange
            | CommandId::ShowGitHistory => Domain::Git,
            CommandId::ToggleAutoSave => Domain::Guard,
            CommandId::OpenOnlineProject
            | CommandId::GitClone
            | CommandId::ShowOnlineProjects
            | CommandId::OnlineFolders
            | CommandId::PublishOnline => Domain::Online,
            CommandId::OpenSshFolder | CommandId::ShowSshFolder => Domain::Ssh,
            CommandId::GoToSymbol
            | CommandId::GoToSymbolInProject
            | CommandId::TriggerSuggest
            | CommandId::GoToDefinition
            | CommandId::PeekDefinition
            | CommandId::GoToTypeDefinition
            | CommandId::GoToImplementation
            | CommandId::FindReferences
            | CommandId::ShowIncomingCalls
            | CommandId::ShowOutgoingCalls
            | CommandId::ShowSupertypes
            | CommandId::ShowSubtypes
            | CommandId::RenameSymbol
            | CommandId::CodeAction
            | CommandId::FormatDocument
            | CommandId::FormatSelection
            | CommandId::OrganizeImports
            | CommandId::ShowHover
            | CommandId::NextProblem
            | CommandId::PreviousProblem
            | CommandId::ShowProblems
            | CommandId::LanguageServerInfo
            | CommandId::RestartLanguageServer => Domain::Language,
            CommandId::ToggleLeftSidebar
            | CommandId::ToggleRightSidebar
            | CommandId::ToggleBottomPanel
            | CommandId::ShowOutline
            | CommandId::ToggleFocus
            | CommandId::NextArea
            | CommandId::PreviousArea
            | CommandId::TakeBreak => Domain::Layout,
            CommandId::Undo
            | CommandId::Redo
            | CommandId::SelectAll
            | CommandId::GoToLine
            | CommandId::GoBack
            | CommandId::GoForward
            | CommandId::GoLastEdit
            | CommandId::ToggleBookmark
            | CommandId::NextBookmark
            | CommandId::PreviousBookmark
            | CommandId::ClearBookmarks
            | CommandId::Find
            | CommandId::Replace
            | CommandId::FindNext
            | CommandId::FindPrevious
            | CommandId::SelectNextOccurrence
            | CommandId::CursorUndo
            | CommandId::CursorRedo
            | CommandId::SubwordLeft
            | CommandId::SubwordRight
            | CommandId::SelectSubwordLeft
            | CommandId::SelectSubwordRight
            | CommandId::DeleteSubwordLeft
            | CommandId::DeleteSubwordRight
            | CommandId::DeleteToLineStart
            | CommandId::DeleteToLineEnd
            | CommandId::SelectAllOccurrences
            | CommandId::ExpandSelection
            | CommandId::ShrinkSelection
            | CommandId::AddCaretAbove
            | CommandId::AddCaretBelow
            | CommandId::ColumnSelectUp
            | CommandId::ColumnSelectDown
            | CommandId::ScrollLineUp
            | CommandId::ScrollLineDown
            | CommandId::RecenterCaret
            | CommandId::CaretInView
            | CommandId::PreviousParagraph
            | CommandId::NextParagraph
            | CommandId::SelectToPreviousParagraph
            | CommandId::SelectToNextParagraph
            | CommandId::ScrollHalfPageUp
            | CommandId::ScrollHalfPageDown
            | CommandId::ColumnSelectLeft
            | CommandId::ColumnSelectRight
            | CommandId::CaretsAtLineEnds
            | CommandId::ToggleMacroRecording
            | CommandId::PlayMacro
            | CommandId::KeepMacro
            | CommandId::ShowOwnCommands
            | CommandId::SplitEditor
            | CommandId::SplitEditorDown
            | CommandId::ToggleSplitOrientation
            | CommandId::FocusLeftSide
            | CommandId::FocusRightSide => Domain::Navigation,
            CommandId::GoToFile
            | CommandId::FindInProject
            | CommandId::ReplaceInProject
            | CommandId::ShowTours
            | CommandId::AddTourStep
            | CommandId::ShowWorkspaces => Domain::Project,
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
            | CommandId::ShowDebugger
            | CommandId::SendHttpRequest
            | CommandId::ToggleTerminal
            | CommandId::NewTerminal
            | CommandId::SplitTerminal
            | CommandId::ChooseTerminalTheme
            | CommandId::TerminalOutputToEditor
            | CommandId::KillTerminal
            | CommandId::ClearTerminal
            | CommandId::RenameTerminal
            | CommandId::RunSelectionInTerminal
            | CommandId::RunTask
            | CommandId::RunBuildTask
            | CommandId::RunTestTask
            | CommandId::RerunLastTask
            | CommandId::ShowProjectTools
            | CommandId::ToggleReleaseProfile => Domain::Running,
            CommandId::ExportSbom
            | CommandId::ShowSecurityScanner
            | CommandId::ShowDecoder
            | CommandId::ShowWebSecurity
            | CommandId::ShowSecretHistory
            | CommandId::ShowThreatModel
            | CommandId::ShowSecurityLab
            | CommandId::ShowSecurityToolkit => Domain::Security,
            CommandId::ShowDatabaseStudio
            | CommandId::ShowGameStudio
            | CommandId::ShowModelStudio => Domain::Studios,
            CommandId::CloseTab
            | CommandId::CloseOtherTabs
            | CommandId::CloseSavedTabs
            | CommandId::CloseAllTabs
            | CommandId::CloseTabsToRight
            | CommandId::CloseTabsToLeft
            | CommandId::SortTabsByName
            | CommandId::SortTabsByFolder
            | CommandId::SortTabsByType
            | CommandId::TogglePinTab
            | CommandId::MoveTabLeft
            | CommandId::MoveTabRight
            | CommandId::GoToTab1
            | CommandId::GoToTab2
            | CommandId::GoToTab3
            | CommandId::GoToTab4
            | CommandId::GoToTab5
            | CommandId::GoToTab6
            | CommandId::GoToTab7
            | CommandId::GoToTab8
            | CommandId::GoToLastTab
            | CommandId::ReopenClosedTab
            | CommandId::ReopenClosedTabFrom
            | CommandId::ReopenAllClosedTabs
            | CommandId::ForgetClosedTabs
            | CommandId::NextTab
            | CommandId::PreviousTab => Domain::Tabs,
            CommandId::ShowTimeline
            | CommandId::ShowAgentFiles
            | CommandId::ShowAiJournal
            | CommandId::ShowDependencies
            | CommandId::ShowRadar
            | CommandId::ShowGraph
            | CommandId::WhatMayBreak
            | CommandId::ShowMemory
            | CommandId::PinNote
            | CommandId::ShowPipeline
            | CommandId::ShowReviews
            | CommandId::ShowTeam
            | CommandId::ShowObservatory
            | CommandId::ShowBuildFlow
            | CommandId::ShowBuildCenter
            | CommandId::ShowDevContainer
            | CommandId::ShowWorkflows
            | CommandId::ShowKnowledgeMap
            | CommandId::ShowTestRadar
            | CommandId::RunTestAtCaret
            | CommandId::MeasureTriedLines
            | CommandId::ShowChangelogWriter
            | CommandId::ShowRepoWeight
            | CommandId::ShowHotspots
            | CommandId::SearchByMeaning
            | CommandId::ShowProjectHealth => Domain::Understand,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The source of a domain, where its commands are run.
    fn source(domain: Domain) -> &'static str {
        match domain {
            Domain::Ai => include_str!("ai.rs"),
            Domain::App => include_str!("app.rs"),
            Domain::Config => include_str!("config.rs"),
            Domain::Documents => include_str!("documents.rs"),
            Domain::Editing => include_str!("editing.rs"),
            Domain::Everyday => include_str!("everyday.rs"),
            Domain::Explorer => include_str!("explorer.rs"),
            Domain::Git => include_str!("git.rs"),
            Domain::Guard => include_str!("guard.rs"),
            Domain::Language => include_str!("language.rs"),
            Domain::Layout => include_str!("layout.rs"),
            Domain::Navigation => include_str!("navigation.rs"),
            Domain::Online => include_str!("online.rs"),
            Domain::Ssh => include_str!("ssh.rs"),
            Domain::Project => include_str!("project.rs"),
            Domain::Running => include_str!("running.rs"),
            Domain::Security => include_str!("security.rs"),
            Domain::Studios => include_str!("studios.rs"),
            Domain::Tabs => include_str!("tabs.rs"),
            Domain::Understand => include_str!("understand.rs"),
        }
    }

    /// Whether a source names a command, and not only one it begins.
    fn names(source: &str, command: CommandId) -> bool {
        let name = format!("CommandId::{command:?}");
        source.match_indices(&name).any(|(at, _)| {
            !source[at + name.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
        })
    }

    #[test]
    fn every_command_is_run_by_the_domain_it_goes_to() {
        for command in CommandId::ALL {
            let domain = Domain::of(command);
            assert!(
                names(source(domain), command),
                "{command:?} goes to {domain:?}, which does not run it"
            );
        }
    }
}
