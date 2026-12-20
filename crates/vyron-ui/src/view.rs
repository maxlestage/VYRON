//! Drawing the workbench: title bar, activity bar, sidebars, tabs, editor,
//! panels, the command palette, the settings, dialogs.

use crate::chrome::{self, card, icon_button, section_title};
use crate::editor;
use crate::icons;
use crate::look::{Palette, icon, mix, strong};
use crate::palette::{Mode, PaletteState, filter};
use crate::workbench::{Answer, BottomView, Confirm, LeftView, RightView, Workbench};
use egui::{
    Align, Align2, Button, Color32, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Order, Rect,
    RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{CommandId, Language, Locale, Strings};
use vyron_filesystem::{Entry, FileTree, Folder};
use vyron_settings::Settings;

/// The parts of the settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// The settings changed the most.
    Common,
    /// Theme, language, sizes.
    Appearance,
    /// The editor.
    Editor,
    /// Files.
    Files,
    /// The explorer and its file nesting.
    Explorer,
    /// The terminal: its shell.
    Terminal,
    /// Breaks and rest for the eyes.
    Comfort,
    /// The assistant.
    Assistant,
    /// Neovim as the editor.
    Neovim,
    /// Which panels are shown.
    Layout,
    /// Shortcuts.
    Shortcuts,
    /// The updates of VYRON.
    Updates,
}

impl Category {
    const ALL: [Category; 12] = [
        Category::Common,
        Category::Appearance,
        Category::Editor,
        Category::Files,
        Category::Explorer,
        Category::Terminal,
        Category::Comfort,
        Category::Assistant,
        Category::Neovim,
        Category::Layout,
        Category::Shortcuts,
        Category::Updates,
    ];

    fn icon(self) -> &'static str {
        match self {
            Category::Common => icons::STAR,
            Category::Appearance => icons::COLOR_MODE,
            Category::Editor => icons::EDIT,
            Category::Files => icons::FILES,
            Category::Explorer => icons::LIST_TREE,
            Category::Terminal => icons::TERMINAL,
            Category::Comfort => icons::COFFEE,
            Category::Assistant => icons::SPARKLE,
            Category::Neovim => icons::TERMINAL,
            Category::Layout => icons::SIDEBAR_LEFT,
            Category::Shortcuts => icons::KEYWORD,
            Category::Updates => icons::SYNC,
        }
    }

    fn name(self, t: &Strings) -> &'static str {
        match self {
            Category::Common => t.common_section,
            Category::Appearance => t.appearance,
            Category::Editor => t.editor_section,
            Category::Files => t.files_section,
            Category::Explorer => t.explorer,
            Category::Terminal => t.terminal,
            Category::Comfort => t.comfort_section,
            Category::Assistant => t.assistant_section,
            Category::Neovim => t.nvim_section,
            Category::Layout => t.layout_section,
            Category::Shortcuts => t.welcome_shortcuts,
            Category::Updates => t.up_section,
        }
    }
}

/// The keys of the settings shown in "Commonly Used".
const COMMON: [&str; 10] = [
    "appearance.theme",
    "appearance.locale",
    "appearance.editor_font_size",
    "appearance.ui_scale",
    "editor.tab_size",
    "editor.minimap",
    "editor.smooth_caret",
    "files.exclude",
    "explorer.file_nesting.enabled",
    "comfort.break_every",
];

/// Opens the settings at those of the assistant.
pub(crate) fn open_assistant_settings(wb: &mut Workbench) {
    wb.preferences = Some(Preferences::new(&wb.user).on(Category::Assistant));
}

/// The state of the settings window while it is open.
#[derive(Debug, Clone)]
pub struct Preferences {
    /// The settings as they were when last applied.
    base: Settings,
    /// The settings being edited.
    draft: Settings,
    /// The excluded names, one per line.
    exclude: String,
    /// The patterns of the files opened read only, one per line.
    read_only: String,
    /// The columns of the rulers, as typed.
    rulers: String,
    /// The font of the editor, as typed: applied when the field is left.
    editor_font: String,
    /// The nesting rules, as rows.
    patterns: Vec<(String, String)>,
    /// The shortcut of each command, as typed.
    shortcuts: Vec<String>,
    /// What is searched.
    search: String,
    /// The part shown when nothing is searched.
    category: Category,
}

impl Preferences {
    /// The settings window, for the user's settings.
    pub fn new(user: &Settings) -> Preferences {
        let shortcuts = CommandId::ALL
            .iter()
            .map(|c| match user.keybindings.get(c.id()) {
                Some(s) => s.clone(),
                None => c.default_shortcut().unwrap_or_default().to_owned(),
            })
            .collect();
        Preferences {
            base: user.clone(),
            draft: user.clone(),
            exclude: user.files.exclude.join("\n"),
            read_only: user.files.read_only.join("\n"),
            editor_font: user.appearance.editor_font.clone(),
            rulers: user
                .editor
                .rulers
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            patterns: user
                .explorer
                .file_nesting
                .patterns
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            shortcuts,
            search: String::new(),
            category: Category::Common,
        }
    }

    /// Opens the window on a part.
    pub fn on(mut self, category: Category) -> Preferences {
        self.category = category;
        self
    }
}

/// Draws the whole window.
///
/// The window is a base, darker than all, with islands on it: the side
/// panels and the editor, rounded, apart from each other. The eyes rest on
/// the code; the rest stays quiet around it.
pub fn draw(wb: &mut Workbench, ui: &mut Ui) {
    let t = wb.strings();
    let colors = wb.colors();
    // The base of the window, under the gaps between the islands.
    ui.painter().rect_filled(ui.max_rect(), 0.0, colors.base);
    if wb.focus {
        focus_view(wb, ui, t, &colors);
    } else {
        title_bar(wb, ui, t, &colors);
        status_bar(wb, ui, t, &colors);
        activity_bar(wb, ui, t, &colors);
        // The panels slide in and out; dragging one closed hides it.
        let layout = wb.settings.layout.clone();
        let mut open = layout.left_sidebar;
        left_sidebar(wb, ui, t, &colors, &mut open);
        if open != layout.left_sidebar {
            wb.queue.push(CommandId::ToggleLeftSidebar);
        }
        let mut open = layout.right_sidebar;
        right_sidebar(wb, ui, t, &colors, &mut open);
        if open != layout.right_sidebar {
            wb.queue.push(CommandId::ToggleRightSidebar);
        }
        let mut open = layout.bottom_panel;
        bottom_panel(wb, ui, t, &colors, &mut open);
        if open != layout.bottom_panel {
            wb.queue.push(CommandId::ToggleBottomPanel);
        }
        central(wb, ui, t, &colors);
    }
    let ctx = ui.ctx().clone();
    comfort(wb, &ctx, t, &colors);
    palette(wb, &ctx, t, &colors);
    crate::tab_switcher::show(wb, &ctx, &colors);
    preferences(wb, &ctx, t, &colors);
    about(wb, &ctx, t, &colors);
    confirm(wb, &ctx, t);
    crate::files::windows(wb, &ctx, t);
    crate::git::diff_window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.timeline, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.guardian, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.radar, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.hotspots, &ctx, t, &colors);
    crate::health::window(wb, &ctx, t, &colors);
    crate::bug_report::window(wb, &ctx, t, &colors);
    crate::updates::window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.project_graph, &ctx, t, &colors);
    crate::memory::window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.pipeline, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.regex_lab, &ctx, t, &colors);
    crate::tours::window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.observatory, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.build_flow, &ctx, t, &colors);
    crate::workspaces::window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.knowledge, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.log_lens, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.data_viewer, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.env_inspector, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.work_journal, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.playground, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.unicode_guard, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.test_radar, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.color_studio, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.changelog, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.repo_weight, &ctx, t, &colors);
    crate::git_history::window(wb, &ctx, t, &colors);
    crate::compare::window(wb, &ctx, t, &colors);
    crate::image_view::window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.hex, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.port_monitor, &ctx, t, &colors);
    crate::tool_host::database_studio_window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.security, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.decoder, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.web_security, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.security_lab, &ctx, t, &colors);
    crate::tool_host::security_toolkit_window(wb, &ctx, t, &colors);
    crate::tool_host::model_studio_window(wb, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.secret_history, &ctx, t, &colors);
    crate::tool_host::tool_window(wb, |w| &mut w.threat_model, &ctx, t, &colors);
    crate::tool_host::game_studio_window(wb, &ctx, t, &colors);
    crate::ai_tools::windows(wb, &ctx, t, &colors);
    crate::git::confirm_discard(wb, &ctx, t, &colors);
    crate::extensions::windows(wb, &ctx, t, &colors);
    if let Some(at) = wb
        .active_document()
        .filter(|d| d.git.open.is_some())
        .map(|d| d.git.card_at)
    {
        crate::git::hunk_card(wb, &ctx, t, &colors, at);
    }
    crate::lsp::draw(wb, &ctx, t, &colors);
    crate::guide::window(wb, &ctx, t, &colors);
}

/// The space between two islands.
const GAP: i8 = 6;

/// An island: a rounded panel on the base of the window, `GAP` away from
/// what is on its right and below it.
fn island(fill: Color32, colors: &Palette, inner: Margin) -> Frame {
    Frame::new()
        .fill(fill)
        .corner_radius(12)
        .stroke(Stroke::new(1.0, mix(colors.border, fill, 0.45)))
        .outer_margin(Margin {
            left: 0,
            right: GAP,
            top: 0,
            bottom: GAP,
        })
        .inner_margin(inner)
}

/// A line between two areas.
fn border_line(ui: &Ui, from: egui::Pos2, to: egui::Pos2, colors: &Palette) {
    ui.painter()
        .line_segment([from, to], Stroke::new(1.0, colors.border));
}

/// A menu item for a command.
fn item(ui: &mut Ui, wb: &mut Workbench, t: &Strings, command: CommandId) {
    if command.is_security() && !wb.settings.layout.security_tools {
        return;
    }
    let mut button = Button::new(t.command(command));
    if let Some(label) = wb.keymap.label(command) {
        button = button.shortcut_text(label.to_owned());
    }
    if ui.add(button).clicked() {
        wb.queue.push(command);
        ui.close();
    }
}

// ── Title bar ──────────────────────────────────────────────────────────

/// The room a menu leaves under it, and above it for the title bar.
const MENU_ROOM: f32 = 72.0;

/// A menu of the title bar, or one of its submenus. Its items scroll when
/// they are taller than the window: it opens under the title bar and all
/// of it can be reached.
fn menu(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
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
fn menu_titles(t: &Strings) -> [&str; 7] {
    [
        t.menu_file,
        t.menu_edit,
        t.menu_selection,
        t.menu_view,
        t.tools,
        t.debug,
        t.menu_help,
    ]
}

/// The width of the buttons on the right of the title bar (the panels and
/// the focus mode), with their margin.
const TITLE_BUTTONS: f32 = 150.0;
/// The narrowest search of the title bar worth showing.
const MIN_COMMAND_CENTER: f32 = 160.0;

fn menus(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings) {
    menu(ui, t.menu_file, |ui| {
        for c in [
            CommandId::NewFile,
            CommandId::NewFileFromSelection,
            CommandId::MoveSelectionToNewFile,
            CommandId::OpenFile,
            CommandId::OpenFolder,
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
                if ui.button(folder.display().to_string()).clicked() {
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
            CommandId::CopyRelativePath,
            CommandId::CopyPathAndLine,
        ] {
            item(ui, wb, t, c);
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
        if wb.restricted {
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
    });
    menu(ui, t.menu_edit, |ui| {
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
        menu(ui, t.menu_transform, |ui| {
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
        });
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
    });
    menu(ui, t.menu_selection, |ui| {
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
    });
    menu(ui, t.menu_view, |ui| {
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
    });
    // The exclusive features, apart: the View menu stays short.
    menu(ui, t.tools, |ui| {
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
            CommandId::ShowProjectHealth,
            CommandId::ShowRadar,
            CommandId::ShowHotspots,
            CommandId::ShowGraph,
            CommandId::ShowMemory,
            CommandId::PinNote,
            CommandId::ShowTours,
            CommandId::AddTourStep,
        ] {
            item(ui, wb, t, c);
        }
        ui.separator();
        for c in [
            CommandId::ShowPipeline,
            CommandId::ShowObservatory,
            CommandId::ShowBuildFlow,
            CommandId::ShowWorkspaces,
            CommandId::ShowKnowledgeMap,
            CommandId::ShowLogLens,
            CommandId::ShowDataViewer,
            CommandId::ShowEnvInspector,
            CommandId::ShowWorkJournal,
            CommandId::ShowCodePlayground,
            CommandId::ShowUnicodeGuard,
            CommandId::ShowTestRadar,
            CommandId::ShowColorStudio,
            CommandId::ShowChangelogWriter,
            CommandId::ShowRepoWeight,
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
        for c in [CommandId::ShowDependencies, CommandId::ShowExtensions] {
            item(ui, wb, t, c);
        }
    });
    menu(ui, t.debug, |ui| {
        for c in [
            CommandId::StartDebugging,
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
            CommandId::RemoveAllBreakpoints,
            CommandId::ShowDebugger,
        ] {
            item(ui, wb, t, c);
        }
    });
    menu(ui, t.menu_help, |ui| {
        item(ui, wb, t, CommandId::ShowGuide);
        item(ui, wb, t, CommandId::ShowShortcuts);
        item(ui, wb, t, CommandId::CommandPalette);
        ui.separator();
        item(ui, wb, t, CommandId::LanguageServerInfo);
        item(ui, wb, t, CommandId::ReportBug);
        ui.separator();
        item(ui, wb, t, CommandId::CheckForUpdates);
        item(ui, wb, t, CommandId::About);
    });
}

/// The widest a side panel can be: a share of the window, so that the
/// editor keeps the most of a small screen, both panels open.
fn side_panel_max(ui: &Ui, min: f32) -> f32 {
    (ui.ctx().content_rect().width() * SIDE_PANEL_SHARE).max(min)
}

/// The share of the window a side panel can take.
const SIDE_PANEL_SHARE: f32 = 0.25;

fn title_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::top("vyron-title")
        .exact_size(44.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(colors.base)
                .inner_margin(Margin::symmetric(10, 0)),
        )
        .show(ui, |ui| {
            let full = ui.max_rect();
            ui.horizontal_centered(|ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                crate::logo::paint(ui.painter(), r, true);
                resp.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, t.command(CommandId::About))
                });
                if resp.on_hover_text(t.command(CommandId::About)).clicked() {
                    wb.queue.push(CommandId::About);
                }
                ui.add_space(4.0);
                // The menus, side by side when they fit with the search;
                // else gathered in one.
                let font = egui::TextStyle::Button.resolve(ui.style());
                let pad = 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x;
                let titles: f32 = menu_titles(t)
                    .iter()
                    .map(|title| {
                        ui.painter()
                            .layout_no_wrap((*title).to_owned(), font.clone(), colors.text)
                            .size()
                            .x
                            + pad
                    })
                    .sum();
                let compact = full.width()
                    < (r.right() - full.left())
                        + titles
                        + 16.0
                        + MIN_COMMAND_CENTER
                        + TITLE_BUTTONS;
                let mut menus_right = full.left();
                ui.scope(|ui| {
                    ui.visuals_mut().override_text_color = Some(colors.text_muted);
                    egui::MenuBar::new().ui(ui, |ui| {
                        // The titles in a row of their own, to know where
                        // they end (the bar itself takes the whole width).
                        let row = ui.horizontal(|ui| {
                            if compact {
                                let all = ui
                                    .menu_button(RichText::new(icons::MENU).size(16.0), |ui| {
                                        menus(wb, ui, t)
                                    });
                                all.response.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, true, t.menu_all)
                                });
                                all.response.on_hover_text(t.menu_all);
                            } else {
                                menus(wb, ui, t);
                            }
                        });
                        menus_right = row.response.rect.right();
                    });
                });

                // The command center: the project, and everything else by
                // typing. Centered in the window, between the menus and the
                // buttons on the right.
                let low = menus_right + 16.0;
                let high = full.right() - TITLE_BUTTONS;
                let width = (full.width() * 0.36).clamp(200.0, 520.0).min(high - low);
                let left = (full.center().x - width / 2.0).clamp(low, (high - width).max(low));
                let center =
                    Rect::from_min_size(pos2(left, full.center().y - 15.0), vec2(width, 30.0));
                if width >= MIN_COMMAND_CENTER {
                    let r = ui.interact(center, Id::unique("vyron-command-center"), Sense::click());
                    let what = wb
                        .tree
                        .as_ref()
                        .map(FileTree::name)
                        .unwrap_or_else(|| vyron_core::NAME.to_owned());
                    r.widget_info(|| {
                        WidgetInfo::labeled(
                            Role::Button,
                            true,
                            t.command(CommandId::CommandPalette),
                        )
                    });
                    // Nothing goes past its edges, however narrow it is.
                    let painter = ui.painter_at(center.expand(1.0));
                    let fill = if r.hovered() {
                        mix(colors.surface_alt, colors.text, 0.05)
                    } else {
                        mix(colors.base, colors.surface_alt, 0.7)
                    };
                    painter.rect(
                        center,
                        10.0,
                        fill,
                        Stroke::new(
                            1.0,
                            if r.hovered() {
                                mix(colors.border, colors.accent, 0.4)
                            } else {
                                mix(colors.border, colors.base, 0.3)
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        center.left_center() + vec2(14.0, 0.0),
                        Align2::LEFT_CENTER,
                        icons::SEARCH,
                        FontId::proportional(13.0),
                        colors.text_muted,
                    );
                    painter.text(
                        center.left_center() + vec2(34.0, 0.0),
                        Align2::LEFT_CENTER,
                        &what,
                        strong(12.5),
                        mix(colors.text_muted, colors.text, 0.45),
                    );
                    if let Some(label) = wb.keymap.label(CommandId::CommandPalette)
                        && width >= 300.0
                    {
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(center.shrink2(vec2(7.0, 5.0)))
                                .layout(Layout::right_to_left(Align::Center)),
                        );
                        child.spacing_mut().item_spacing.x = 3.0;
                        for cap in chrome::split_caps(label).into_iter().rev() {
                            chrome::keycap(&mut child, &cap, colors);
                        }
                    }
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        wb.queue.push(CommandId::CommandPalette);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let layout = &wb.settings.layout;
                    for (command, icon, on) in [
                        (CommandId::ToggleFocus, icons::SCREEN_FULL, false),
                        (
                            CommandId::ToggleRightSidebar,
                            icons::SIDEBAR_RIGHT,
                            layout.right_sidebar,
                        ),
                        (
                            CommandId::ToggleBottomPanel,
                            icons::PANEL,
                            layout.bottom_panel,
                        ),
                        (
                            CommandId::ToggleLeftSidebar,
                            icons::SIDEBAR_LEFT,
                            layout.left_sidebar,
                        ),
                    ] {
                        let label = match wb.keymap.label(command) {
                            Some(keys) => format!("{}  ({keys})", t.command(command)),
                            None => t.command(command).to_owned(),
                        };
                        if icon_button(ui, icon, &label, 30.0, on, colors).clicked() {
                            wb.queue.push(command);
                        }
                        if command == CommandId::ToggleFocus {
                            ui.add_space(6.0);
                        }
                    }
                });
            });
        });
}

// ── Status bar ─────────────────────────────────────────────────────────

/// A ring that fills as the time of work goes toward the next break.
fn work_ring(ui: &mut Ui, done: f32, colors: &Palette) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
    let painter = ui.painter();
    let center = rect.center();
    let radius = 5.5;
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(2.0, mix(colors.base, colors.text_muted, 0.35)),
    );
    let done = done.clamp(0.0, 1.0);
    if done > 0.0 {
        let tint = if done >= 1.0 {
            colors.warning
        } else {
            mix(colors.success, colors.warning, (done - 0.6).max(0.0) / 0.4)
        };
        let steps = (48.0 * done).ceil().max(2.0) as usize;
        let points: Vec<egui::Pos2> = (0..=steps)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2
                    + std::f32::consts::TAU * done * i as f32 / steps as f32;
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, tint)));
    }
    r
}

/// Where the width of the right of the status bar is kept between frames.
pub(crate) fn status_right_id() -> egui::Id {
    egui::Id::unique("vyron-status-right")
}

fn status_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let mut open_editor_settings = false;
    let mut toggle_read_only = false;
    let mut open_mode = None;
    let mut open_ai_settings = false;
    let mut chosen_locale: Option<Locale> = None;
    let words = wb.word_stats();
    egui::Panel::bottom("vyron-status")
        .exact_size(28.0)
        .resizable(false)
        .frame(Frame::new().fill(colors.base).inner_margin(Margin {
            left: 14,
            right: 14,
            top: 0,
            bottom: 2,
        }))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let small = |s: String, c: Color32| RichText::new(s).size(11.5).color(c);
                let folder = wb.tree.as_ref().map(FileTree::name);
                // The left keeps out of the right of the bar (as wide as at
                // the last frame): long names stop with an ellipsis, and the
                // least useful items give way in a small window.
                let right = ui
                    .data(|d| d.get_temp::<f32>(status_right_id()))
                    .unwrap_or(420.0);
                let room = |ui: &Ui| ui.available_width() - right - 24.0;
                let height = ui.available_height();
                ui.allocate_ui(egui::vec2((room(ui) * 0.45).max(24.0), height), |ui| {
                    ui.add(
                        egui::Label::new(small(
                            format!(
                                "{}  {}",
                                icons::FOLDER,
                                folder.as_deref().unwrap_or(vyron_core::NAME)
                            ),
                            mix(colors.text_muted, colors.text, 0.35),
                        ))
                        .truncate(),
                    )
                });
                if wb.restricted {
                    let r = ui
                        .add(
                            Button::new(small(
                                format!("{}  {}", icons::SHIELD, t.trust_status),
                                colors.warning,
                            ))
                            .frame(false),
                        )
                        .on_hover_text(t.trust_banner);
                    if r.clicked() {
                        wb.queue.push(CommandId::ShowExplorer);
                    }
                }
                if let Some(view) = &wb.nvim.view {
                    // The mode of Neovim, and its version.
                    let mode = view.nvim.screen().current_mode().name;
                    let shown = mode.split('_').next().unwrap_or_default().to_uppercase();
                    let version = view.nvim.version().unwrap_or("…");
                    let r = ui
                        .add(
                            Button::new(small(format!("NVIM {version}  {shown}"), colors.success))
                                .frame(false),
                        )
                        .on_hover_text(t.command(CommandId::ToggleNeovim));
                    if r.clicked() {
                        wb.queue.push(CommandId::ToggleNeovim);
                    }
                }
                match wb.git.branch_label() {
                    Some(branch) => {
                        let changes = wb.git.status.as_ref().map_or(0, |s| s.files.len());
                        let text = if changes > 0 {
                            format!("{}  {branch}  ●{changes}", icons::BRANCH)
                        } else {
                            format!("{}  {branch}", icons::BRANCH)
                        };
                        if room(ui) > 40.0 {
                            let r = ui
                                .allocate_ui(egui::vec2(room(ui) * 0.6, height), |ui| {
                                    ui.add(
                                        Button::new(small(text, colors.text_muted))
                                            .frame(false)
                                            .truncate(),
                                    )
                                })
                                .inner
                                .on_hover_text(t.git_status_help);
                            if r.clicked() {
                                wb.queue.push(CommandId::GitSwitchBranch);
                            }
                        }
                    }
                    None if room(ui) > 40.0 => {
                        ui.allocate_ui(egui::vec2(room(ui) * 0.6, height), |ui| {
                            ui.add(
                                egui::Label::new(small(
                                    format!("{}  {}", icons::BRANCH, t.no_branch),
                                    colors.text_muted,
                                ))
                                .truncate(),
                            )
                        })
                        .inner
                        .on_hover_text(t.git_not_repo_help);
                    }
                    None => {}
                }
                let (errors, warnings) = wb.lsp.counts();
                let warnings = warnings + wb.problems.len();
                let color = if errors > 0 {
                    colors.error
                } else if warnings > 0 {
                    colors.warning
                } else {
                    colors.text_muted
                };
                if room(ui) > 70.0 {
                    let r = ui
                        .add(
                            Button::new(small(
                                format!(
                                    "{}  {errors}  {}  {warnings}",
                                    icons::ERROR,
                                    icons::WARNING
                                ),
                                color,
                            ))
                            .frame(false),
                        )
                        .on_hover_text(t.lsp_counts_help);
                    let label = fill(t.lsp_counts, &[&errors, &warnings]);
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                    if r.clicked() {
                        crate::lsp::show_problems(wb);
                    }
                }
                // A newer version first: it is what matters most here.
                if room(ui) > 120.0 {
                    crate::updates::status_item(wb, ui, t, colors);
                }
                crate::lsp::status_item(wb, ui, t, colors);
                crate::live::status_item(wb, ui, t, colors);
                if wb.settings.layout.frame_times
                    && let Some(s) = wb.frames.last
                {
                    let ms = |v: f32| crate::ai::decimal(f64::from(v), 1, t);
                    ui.label(small(
                        fill(t.frame_times, &[&s.frames, &ms(s.p50), &ms(s.p95)]),
                        colors.text_muted,
                    ))
                    .on_hover_text(t.frame_times_help);
                }
                if wb.macros.is_recording() {
                    let r = ui
                        .add(
                            Button::new(small(format!("●  {}", t.macro_status), colors.error))
                                .frame(false),
                        )
                        .on_hover_text(fill(
                            t.macro_recording,
                            &[&wb
                                .keymap
                                .label(CommandId::ToggleMacroRecording)
                                .unwrap_or_default()],
                        ));
                    if r.clicked() {
                        wb.queue.push(CommandId::ToggleMacroRecording);
                    }
                }
                match &wb.message {
                    Some(m) => {
                        let (icon, color) = match m.level {
                            Level::Error => (icons::ERROR, colors.error),
                            Level::Warn => (icons::WARNING, colors.warning),
                            _ => (icons::INFO, colors.text),
                        };
                        ui.label(small(icon.to_owned(), color));
                        ui.add_space(-12.0);
                        // One line in the bar: the rest of a long message
                        // (git's, a compiler's) on hover, and in the output.
                        // It stops before the right of the bar (as wide as at
                        // the last frame) with an ellipsis.
                        let mut lines = m.text.lines().map(str::trim).filter(|l| !l.is_empty());
                        let first = lines.next().unwrap_or_default();
                        let text = match lines.next() {
                            Some(_) => format!("{first} …"),
                            None => first.to_owned(),
                        };
                        let r = ui
                            .allocate_ui(egui::vec2(room(ui).max(40.0), height), |ui| {
                                ui.add(egui::Label::new(small(text, color)).truncate())
                            })
                            .inner;
                        if r.hovered() {
                            r.on_hover_text(m.text.trim());
                        }
                    }
                    None => {
                        // Left out when the right of the bar needs the room.
                        if room(ui) > 60.0 {
                            ui.label(small(t.ready.to_owned(), colors.text_muted));
                        }
                        if let Some(keys) = wb.keymap.label(CommandId::ShowGuide)
                            && room(ui) > 90.0
                        {
                            let hint = fill(t.guide_help_hint, &[&keys]);
                            let r = ui
                                .add(
                                    Button::new(small(
                                        format!("{}  {hint}", icons::QUESTION),
                                        mix(colors.text_muted, colors.base, 0.25),
                                    ))
                                    .frame(false),
                                )
                                .on_hover_text(t.command(CommandId::ShowGuide));
                            if r.clicked() {
                                wb.queue.push(CommandId::ShowGuide);
                            }
                        }
                    }
                }
                let right = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let small = |s: String| RichText::new(s).size(11.5).color(colors.text_muted);
                    // The time of work, and the rest for the eyes.
                    let comfort = &wb.settings.comfort;
                    let minutes = wb.comfort.minutes(wb.now);
                    let every = comfort.break_every;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let hint = format!(
                            "{}\n{}",
                            fill(t.session_time, &[&minutes]),
                            t.command(CommandId::TakeBreak)
                        );
                        let text = ui
                            .add(
                                egui::Label::new(small(format!("{minutes} {}", t.minutes)))
                                    .sense(Sense::click()),
                            )
                            .on_hover_text(&hint);
                        let done = if every > 0 {
                            minutes as f32 / every as f32
                        } else {
                            0.0
                        };
                        let ring = work_ring(ui, done, colors).on_hover_text(&hint);
                        ring.widget_info(|| {
                            WidgetInfo::labeled(Role::Button, true, t.command(CommandId::TakeBreak))
                        });
                        if text.clicked() || ring.clicked() {
                            wb.queue.push(CommandId::TakeBreak);
                        }
                    });
                    // The model that helps, and the language: one click to
                    // change either.
                    let entry = vyron_ai::find(&wb.settings.ai.provider);
                    let r = ui
                        .add(
                            Button::new(small(format!(
                                "{}  {}",
                                icons::SPARKLE,
                                crate::ai::provider_name(entry, t)
                            )))
                            .frame(false),
                        )
                        .on_hover_text(t.wl_ai_hint);
                    if r.clicked() {
                        open_ai_settings = true;
                    }
                    let current = wb.settings.locale();
                    ui.menu_button(
                        small(format!(
                            "{}  {}",
                            icons::GLOBE,
                            match current {
                                Locale::Fr => "FR",
                                Locale::En => "EN",
                                Locale::Es => "ES",
                            }
                        )),
                        |ui| {
                            for l in Locale::ALL {
                                if ui.selectable_label(l == current, l.native_name()).clicked() {
                                    chosen_locale = Some(l);
                                    ui.close();
                                }
                            }
                        },
                    )
                    .response
                    .on_hover_text(t.interface_language);
                    if let Some(until) = wb.comfort.eye_until {
                        let left = (until - wb.now).max(0.0).ceil() as u32;
                        ui.label(
                            RichText::new(format!("{}  {} · {left}", icons::EYE, t.eye_rest))
                                .size(11.5)
                                .color(colors.accent),
                        );
                    }
                    let Some(doc) = wb.active_document() else {
                        return;
                    };
                    let language = RichText::new(format!("● {}", doc.language.name()))
                        .size(11.5)
                        .color(language_color(doc.language, colors));
                    let r = ui.label(language);
                    let name = doc.language.name();
                    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
                    if doc.buffer.is_read_only() {
                        let text = format!("{}  {}", icons::LOCK, t.read_only_badge);
                        let r = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(&text).size(11.5).color(colors.warning),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_text(t.read_only_tip)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        r.widget_info(|| {
                            WidgetInfo::labeled(Role::Button, true, t.read_only_badge)
                        });
                        toggle_read_only = r.clicked();
                    }
                    let eol = doc.line_ending.to_string();
                    let r = ui
                        .add(egui::Label::new(small(eol.clone())).sense(Sense::click()))
                        .on_hover_text(t.eol_tip)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &eol));
                    if r.clicked() {
                        open_mode = Some(crate::palette::Mode::LineEnding);
                    }
                    let encoding = doc.encoding.to_string();
                    let r = ui
                        .add(egui::Label::new(small(encoding.clone())).sense(Sense::click()))
                        .on_hover_text(t.enc_tip)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &encoding));
                    if r.clicked() {
                        open_mode = Some(crate::palette::Mode::EncodingAction);
                    }
                    let indent = doc.buffer.indent;
                    let indent = if indent.insert_spaces {
                        fill(t.spaces, &[&indent.tab_size])
                    } else {
                        fill(t.tab_size_status, &[&indent.tab_size])
                    };
                    let r = ui
                        .add(egui::Label::new(small(indent)).sense(Sense::click()))
                        .on_hover_text(if doc.indent_from_editorconfig {
                            t.indent_editorconfig
                        } else {
                            t.tab_size
                        })
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.clicked() {
                        open_editor_settings = true;
                    }
                    if let Some((whole, picked)) = words {
                        let text = match picked {
                            Some(p) => fill(t.wc_some_words, &[&p.words, &whole.words]),
                            None if whole.words == 1 => t.wc_one_word.to_owned(),
                            None => fill(t.wc_words, &[&whole.words]),
                        };
                        let s = picked.unwrap_or(whole);
                        let tip = fill(
                            t.wc_tip,
                            &[
                                &s.words,
                                &s.chars,
                                &s.chars_no_spaces,
                                &s.lines,
                                &s.paragraphs,
                                &s.reading_minutes(),
                            ],
                        );
                        let r = ui.label(small(text.clone())).on_hover_text(tip);
                        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
                    }
                    let selected = doc.buffer.selection().range().len();
                    if selected > 0 {
                        ui.label(small(fill(t.selected, &[&selected])));
                    }
                    let carets = doc.buffer.caret_count();
                    if carets > 1 {
                        ui.label(small(fill(t.carets, &[&carets])))
                            .on_hover_text(t.carets_mouse_help);
                    }
                    let (line, col) = doc.buffer.caret_position();
                    ui.label(small(fill(t.line_col, &[&(line + 1), &(col + 1)])));
                });
                let width = right.response.rect.width();
                ui.data_mut(|d| d.insert_temp(status_right_id(), width));
            });
        });
    if toggle_read_only {
        wb.run(CommandId::ToggleReadOnly);
    }
    if open_editor_settings {
        wb.preferences = Some(Preferences::new(&wb.user).on(Category::Editor));
    }
    if let Some(mode) = open_mode {
        wb.open_palette(mode);
    }
    if open_ai_settings {
        open_assistant_settings(wb);
    }
    if let Some(l) = chosen_locale {
        wb.change_settings(|s| s.appearance.locale = Some(l));
    }
}

// ── Activity bar and left sidebar ──────────────────────────────────────

fn activity_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::left("vyron-activity")
        .exact_size(52.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(colors.base)
                .inner_margin(Margin::symmetric(0, 2)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let views = [
                (LeftView::Explorer, icons::FILES, t.explorer),
                (LeftView::Search, icons::SEARCH, t.search),
                (LeftView::Git, icons::SOURCE_CONTROL, t.git),
                (LeftView::Extensions, icons::EXTENSIONS, t.extensions),
                (LeftView::Projects, icons::PROJECTS, t.projects),
            ];
            let activity = |ui: &mut Ui, icon: &str, name: &str, selected: bool| {
                let (rect, r) = ui.allocate_exact_size(vec2(52.0, 44.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
                let painter = ui.painter();
                let hovered = r.hovered();
                let pill = Rect::from_center_size(rect.center(), vec2(40.0, 38.0));
                if selected {
                    painter.rect_filled(pill, 11.0, mix(colors.base, colors.accent, 0.2));
                } else if hovered {
                    painter.rect_filled(pill, 11.0, mix(colors.base, colors.text, 0.06));
                }
                let color = if selected {
                    mix(colors.accent, colors.text, 0.35)
                } else if hovered {
                    mix(colors.text_muted, colors.text, 0.6)
                } else {
                    mix(colors.text_muted, colors.base, 0.15)
                };
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(20.0),
                    color,
                );
                r.on_hover_text(name)
            };
            for (view, icon, name) in views {
                let selected = wb.left == view && wb.settings.layout.left_sidebar;
                if activity(ui, icon, name, selected).clicked() {
                    if selected {
                        wb.queue.push(CommandId::ToggleLeftSidebar);
                    } else {
                        wb.left = view;
                        if !wb.settings.layout.left_sidebar {
                            wb.queue.push(CommandId::ToggleLeftSidebar);
                        }
                    }
                }
            }
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(4.0);
                let open = wb.preferences.is_some();
                if activity(ui, icons::SETTINGS, t.settings_title, open).clicked() {
                    wb.queue.push(CommandId::OpenSettings);
                }
                let label = t.command(CommandId::TakeBreak);
                if activity(ui, icons::COFFEE, label, false).clicked() {
                    wb.queue.push(CommandId::TakeBreak);
                }
            });
        });
}

fn sidebar_header(ui: &mut Ui, title: &str, colors: &Palette, actions: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.add_space(4.0);
        section_title(ui, title, colors);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            actions(ui);
        });
    });
}

fn coming(ui: &mut Ui, t: &Strings, phase: usize, colors: &Palette) {
    ui.add_space(8.0);
    Frame::new()
        .fill(mix(colors.surface_alt, colors.accent, 0.06))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.accent, 0.2)))
        .corner_radius(10)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icons::ROCKET).color(colors.accent));
                ui.label(RichText::new(t.coming(phase)).color(colors.text_muted));
            });
        });
}

fn left_sidebar(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    open: &mut bool,
) {
    egui::Panel::left("vyron-sidebar")
        .resizable(true)
        .default_size(276.0)
        .min_size(190.0)
        .max_size(side_panel_max(ui, 190.0))
        .frame(island(colors.surface, colors, Margin::symmetric(8, 8)))
        .show_collapsible(ui, open, |ui| match wb.left {
            LeftView::Explorer => explorer(wb, ui, t, colors),
            LeftView::Search => {
                sidebar_header(ui, t.search, colors, |_| {});
                crate::project::search_view(wb, ui, t, colors);
            }
            LeftView::Git => {
                sidebar_header(ui, t.git, colors, |ui| {
                    crate::git::header_actions(wb, ui, t, colors);
                });
                crate::git::sidebar(wb, ui, t, colors);
            }
            LeftView::Extensions => crate::extensions::sidebar(wb, ui, t, colors),
            LeftView::Projects => {
                sidebar_header(ui, t.projects, colors, |_| {});
                recent_list(wb, ui, t, colors);
                coming(ui, t, 4, colors);
            }
        });
}

fn recent_list(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let recent = wb.recent_folders().to_vec();
    if recent.is_empty() {
        ui.label(RichText::new(t.welcome_no_recent).color(colors.text_muted));
    }
    for folder in recent.into_iter().take(8) {
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let parent = folder
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let painter = ui.painter();
        if r.hovered() {
            painter.rect_filled(rect, 8.0, mix(colors.surface, colors.text, 0.05));
        }
        painter.text(
            rect.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            icons::FOLDER,
            FontId::proportional(16.0),
            colors.accent,
        );
        painter.text(
            rect.left_top() + vec2(36.0, 4.0),
            Align2::LEFT_TOP,
            &name,
            FontId::proportional(13.0),
            colors.text,
        );
        let clip = Rect::from_min_max(
            rect.left_top() + vec2(36.0, 0.0),
            rect.right_bottom() - vec2(6.0, 0.0),
        );
        painter.with_clip_rect(clip).text(
            rect.left_top() + vec2(36.0, 21.0),
            Align2::LEFT_TOP,
            &parent,
            FontId::proportional(11.0),
            colors.text_muted,
        );
        let r = r
            .on_hover_text(folder.display().to_string())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            wb.open_folder(folder);
        }
    }
}

enum TreeAction {
    Toggle(PathBuf),
    ToggleNest(PathBuf),
    Open(PathBuf),
    /// One click on a file: a preview tab.
    Preview(PathBuf),
    File(crate::files::FileAction),
    /// A row clicked: the row of the keyboard; a folder (or a menu) also
    /// gives it the keyboard, a file leaves it to the editor.
    Focus(PathBuf, bool),
}

/// The copies and trashings running, with a way to stop a copy.
/// The folder open is not trusted: what does not run, and the button to
/// trust it.
fn restricted_banner(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.12))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.warning, 0.5)))
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .outer_margin(Margin::symmetric(0, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("{}  {}", icons::SHIELD, t.trust_title))
                    .strong()
                    .color(colors.warning),
            );
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(t.trust_banner).color(colors.text)).wrap());
            ui.add_space(8.0);
            let trust = t.command(CommandId::TrustFolder);
            if ui
                .add(
                    Button::new(RichText::new(trust).color(colors.accent_text))
                        .fill(colors.accent)
                        .corner_radius(6.0),
                )
                .on_hover_text(t.trust_help)
                .clicked()
            {
                wb.queue.push(CommandId::TrustFolder);
            }
        });
}

fn file_jobs(wb: &Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.md_links.following() {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            let text = fill(t.md_links_following, &[&wb.md_links.looked()]);
            ui.label(RichText::new(text).color(colors.text_muted));
        });
        // The number of files looked at moves.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    for job in &wb.file_jobs {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            let name = |p: &Path| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            match &job.work {
                crate::files::FileWork::Copy { from, .. } => {
                    let text = fill(t.ex_copying, &[&name(from), &job.done()]);
                    ui.label(RichText::new(text).color(colors.text_muted));
                    if ui.small_button(t.cancel).clicked() {
                        job.stop();
                    }
                }
                crate::files::FileWork::Trash(path) => {
                    let text = fill(t.ex_trashing, &[&name(path)]);
                    ui.label(RichText::new(text).color(colors.text_muted));
                }
            }
        });
    }
}

fn explorer(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let has_tree = wb.tree.is_some();
    let mut collapse = false;
    sidebar_header(ui, t.explorer, colors, |ui| {
        if has_tree {
            if icon_button(ui, icons::COLLAPSE_ALL, t.collapse_all, 24.0, false, colors).clicked() {
                collapse = true;
            }
            let refresh = t.command(CommandId::RefreshExplorer);
            if icon_button(ui, icons::REFRESH, refresh, 24.0, false, colors).clicked() {
                wb.queue.push(CommandId::RefreshExplorer);
            }
            let root = wb.tree.as_ref().map(|t| t.root().to_path_buf());
            if let Some(root) = root {
                if icon_button(ui, icons::FOLDER, t.ex_new_folder, 24.0, false, colors).clicked() {
                    wb.ask_name(crate::files::Naming::Folder(root.clone()));
                }
                if icon_button(ui, icons::NEW_FILE, t.ex_new_file, 24.0, false, colors).clicked() {
                    wb.ask_name(crate::files::Naming::File(root));
                }
            }
        }
    });
    if collapse && let Some(tree) = &mut wb.tree {
        tree.collapse_all();
    }
    if wb.restricted {
        restricted_banner(wb, ui, t, colors);
    }
    file_jobs(wb, ui, t, colors);
    if !wb.docs.is_empty() {
        open_editors(wb, ui, t, colors);
    }
    let Some(tree) = &wb.tree else {
        ui.add_space(6.0);
        ui.label(RichText::new(t.no_folder).color(colors.text_muted));
        ui.add_space(8.0);
        let open = t.command(CommandId::OpenFolder);
        if ui
            .add(
                Button::new(
                    RichText::new(format!("{}  {open}", icons::FOLDER_OPENED))
                        .color(colors.accent_text),
                )
                .fill(colors.accent)
                .corner_radius(8.0)
                .min_size(vec2(ui.available_width(), 30.0)),
            )
            .clicked()
        {
            wb.queue.push(CommandId::OpenFolder);
        }
        ui.add_space(16.0);
        section_title(ui, t.welcome_recent, colors);
        ui.add_space(4.0);
        recent_list(wb, ui, t, colors);
        return;
    };
    let mut root_action = None;
    let mut root_drop = Vec::new();
    let clip = wb.file_clip.as_ref();
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        let r = ui.add(
            egui::Label::new(
                RichText::new(format!("{}  {}", icons::FOLDER_OPENED, tree.name()))
                    .font(strong(12.5))
                    .color(colors.text),
            )
            .sense(Sense::click()),
        );
        let root = tree.root();
        r.context_menu(|ui| root_action = crate::files::menu(ui, t, root, root, true, None, clip));
        drop_target(ui, &r, root, colors, &mut root_drop);
    });
    dragged_label(ui.ctx(), t, colors);
    ui.add_space(2.0);
    let active = match wb.nvim_file() {
        Some(file) => Some(file.to_path_buf()),
        None if wb.neovim_running() => None,
        None => wb.active_document().and_then(|d| d.path.clone()),
    };
    let mut actions = root_drop;
    let keys_here = ui.memory(|m| m.has_focus(crate::explorer_keys::focus_id()));
    let cursor = wb.explorer_keys.cursor.clone().filter(|_| keys_here);
    let scroll = std::mem::take(&mut wb.explorer_keys.scroll);
    let mut visible = Vec::new();
    let area = ScrollArea::vertical()
        .id_salt("vyron-explorer")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let root = tree.root().to_path_buf();
            let cx = TreeCtx {
                rows: Default::default(),
                cursor: cursor.as_deref(),
                scroll,
                tree,
                git: &wb.git,
                active: active.as_deref(),
                picked: wb.compare.picked.as_deref(),
                clip: wb.file_clip.as_ref(),
                expand: wb.settings.explorer.file_nesting.expand,
                compact: wb.settings.explorer.compact_folders,
                t,
                colors,
            };
            folder_rows(ui, &cx, &root, 0, &mut actions);
            visible = cx.rows.into_inner();
        });
    wb.explorer_keys.rows = visible;
    // The keyboard of the explorer: its arrows are its own.
    let keys = ui.interact(
        area.inner_rect,
        crate::explorer_keys::focus_id(),
        Sense::focusable_noninteractive(),
    );
    if keys.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                crate::explorer_keys::focus_id(),
                egui::EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
    }
    for action in actions {
        match action {
            TreeAction::Toggle(dir) => wb.toggle_folder(&dir),
            TreeAction::ToggleNest(file) => {
                if let Some(tree) = &mut wb.tree {
                    tree.toggle_nest(&file);
                }
            }
            TreeAction::Open(path) => {
                // Opened in earnest: the keyboard goes to the editor.
                ui.memory_mut(|m| m.surrender_focus(crate::explorer_keys::focus_id()));
                wb.open_path_kept(path)
            }
            TreeAction::Focus(path, true) => wb.focus_explorer(&ui.ctx().clone(), Some(path)),
            TreeAction::Focus(path, false) => {
                ui.memory_mut(|m| m.surrender_focus(crate::explorer_keys::focus_id()));
                wb.explorer_keys.cursor = Some(path);
            }
            TreeAction::Preview(path) => wb.open_path_preview(path),
            TreeAction::File(action) => wb.file_action(action, &ui.ctx().clone()),
        }
    }
    if let Some(action) = root_action {
        wb.file_action(action, &ui.ctx().clone());
    }
}

/// The open documents, above the tree: a click shows one, the cross closes it.
fn open_editors(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let painter = ui.painter();
    if r.hovered() {
        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.04));
    }
    let shown = wb.open_editors;
    painter.text(
        rect.left_center() + vec2(10.0, 0.0),
        Align2::CENTER_CENTER,
        if shown {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        },
        FontId::proportional(12.0),
        colors.text_muted,
    );
    let title = format!("{}  {}", t.open_editors.to_uppercase(), wb.docs.len());
    painter.text(
        rect.left_center() + vec2(22.0, 0.0),
        Align2::LEFT_CENTER,
        &title,
        strong(10.5),
        colors.text_muted,
    );
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, shown, t.open_editors));
    if r.clicked() {
        wb.open_editors = !shown;
    }
    if !shown {
        ui.add_space(4.0);
        return;
    }
    let root = wb.tree.as_ref().map(|tree| tree.root().to_path_buf());
    let mut activate = None;
    let mut close = None;
    ScrollArea::vertical()
        .id_salt("vyron-open-editors")
        .max_height(26.0 * 7.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, doc) in wb.docs.iter().enumerate() {
                let selected = wb.active == Some(i);
                let title = doc.title();
                let dir = doc
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|p| match &root {
                        Some(root) => p
                            .strip_prefix(root)
                            .map(|r| r.display().to_string())
                            .unwrap_or_else(|_| p.display().to_string()),
                        None => p.display().to_string(),
                    })
                    .unwrap_or_default();
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                let label = format!("{title}, {}", t.open_editors);
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &label));
                let x_rect = Rect::from_center_size(
                    pos2(rect.left() + 18.0, rect.center().y),
                    vec2(18.0, 18.0),
                );
                let x = ui.interact(
                    x_rect,
                    Id::unique(("vyron-open-editor-close", doc.id)),
                    Sense::click(),
                );
                let x_label = format!("× {title}, {}", t.open_editors);
                x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &x_label));
                let painter = ui.painter();
                if selected {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.16));
                } else if r.hovered() || x.hovered() {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.05));
                }
                if x.hovered() {
                    painter.rect_filled(x_rect, 4.0, mix(colors.surface_alt, colors.text, 0.1));
                }
                if r.hovered() || x.hovered() || selected {
                    painter.text(
                        x_rect.center(),
                        Align2::CENTER_CENTER,
                        icons::CLOSE,
                        FontId::proportional(12.0),
                        colors.text_muted,
                    );
                } else if doc.is_dirty() {
                    painter.circle_filled(x_rect.center(), 3.5, colors.text_muted);
                }
                let tint = language_color(doc.language, colors);
                let chip = Rect::from_center_size(
                    pos2(rect.left() + 40.0, rect.center().y),
                    vec2(17.0, 13.0),
                );
                painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
                painter.text(
                    chip.center() + vec2(0.0, 0.5),
                    Align2::CENTER_CENTER,
                    badge(doc.language),
                    FontId::monospace(8.0),
                    tint,
                );
                let name = italic_if(
                    painter,
                    &title,
                    FontId::proportional(13.0),
                    if selected {
                        colors.text
                    } else {
                        mix(colors.text, colors.text_muted, 0.25)
                    },
                    doc.preview,
                );
                let name_w = name.size().x;
                painter.galley(
                    pos2(rect.left() + 56.0, rect.center().y - name.size().y / 2.0),
                    name,
                    colors.text,
                );
                if !dir.is_empty() {
                    let clip =
                        Rect::from_min_max(rect.left_top(), rect.right_bottom() - vec2(6.0, 0.0));
                    painter.with_clip_rect(clip).text(
                        pos2(rect.left() + 64.0 + name_w, rect.center().y),
                        Align2::LEFT_CENTER,
                        &dir,
                        FontId::proportional(11.0),
                        colors.text_muted,
                    );
                }
                if x.clicked() {
                    close = Some(i);
                } else if r.clicked() {
                    activate = Some(i);
                }
            }
        });
    ui.add_space(6.0);
    let line = ui.available_rect_before_wrap();
    border_line(ui, line.left_top(), line.right_top(), colors);
    ui.add_space(6.0);
    if let Some(i) = activate {
        wb.activate(i);
    }
    if let Some(i) = close {
        wb.close(i);
    }
}

/// What the explorer needs to draw its rows.
struct TreeCtx<'a> {
    tree: &'a FileTree,
    git: &'a crate::git::GitState,
    active: Option<&'a Path>,
    /// The file chosen in the explorer to be compared.
    picked: Option<&'a Path>,
    /// What was copied or cut: a cut one is drawn faded.
    clip: Option<&'a crate::files::FileClip>,
    /// The rows drawn, for the keyboard.
    rows: std::cell::RefCell<Vec<crate::explorer_keys::Visible>>,
    /// The row of the keyboard, when the explorer has it.
    cursor: Option<&'a Path>,
    /// That row comes into view.
    scroll: bool,
    expand: bool,
    /// Chains of single folders on one row.
    compact: bool,
    t: &'a Strings,
    colors: &'a Palette,
}

fn folder_rows(ui: &mut Ui, cx: &TreeCtx, dir: &Path, depth: usize, actions: &mut Vec<TreeAction>) {
    let indent = 12.0 + depth as f32 * 14.0;
    match cx.tree.folder(dir) {
        None | Some(Folder::Loading) => {
            ui.horizontal(|ui| {
                ui.add_space(indent + 16.0);
                ui.weak(cx.t.loading);
            });
        }
        Some(Folder::Failed(e)) => {
            ui.horizontal(|ui| {
                ui.add_space(indent + 16.0);
                ui.colored_label(cx.colors.error, e);
            });
        }
        Some(Folder::Loaded(entries)) if entries.is_empty() && depth == 0 => {
            ui.weak(cx.t.empty_folder);
        }
        Some(Folder::Loaded(entries)) => {
            for entry in entries {
                entry_rows(ui, cx, entry, depth, actions);
            }
        }
    }
}

fn entry_rows(
    ui: &mut Ui,
    cx: &TreeCtx,
    entry: &Entry,
    depth: usize,
    actions: &mut Vec<TreeAction>,
) {
    // A chain of single folders is one row, `src/main/java`: the row is
    // the last of them, the one whose content is shown under it.
    let chain = if entry.is_dir && cx.compact {
        cx.tree.chain(&entry.path)
    } else {
        vec![entry.path.clone()]
    };
    let path = chain.last().unwrap_or(&entry.path);
    let open_dir = entry.is_dir && chain.iter().all(|d| cx.tree.is_open(d));
    let nested = !entry.children.is_empty();
    let open_nest = nested && cx.tree.nest_is_open(path, cx.expand);
    // A row out of view only takes its place: a folder of 10 000 files
    // draws the few rows that can be seen.
    let place = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), TREE_ROW));
    if !ui.is_rect_visible(place) {
        // The rows of the explorer have no space between them.
        ui.add_space(TREE_ROW);
        let cursor = cx.cursor == Some(path);
        if cursor && cx.scroll {
            ui.scroll_to_rect(place, None);
        }
        cx.rows.borrow_mut().push(crate::explorer_keys::Visible {
            path: path.to_path_buf(),
            is_dir: entry.is_dir,
            open: open_dir,
            depth,
        });
        if open_dir {
            folder_rows(ui, cx, path, depth + 1, actions);
        }
        if open_nest {
            for child in &entry.children {
                entry_rows(ui, cx, child, depth + 1, actions);
            }
        }
        return;
    }
    let name = if chain.len() > 1 {
        chain
            .iter()
            .filter_map(|p| p.file_name())
            .map(|n| n.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" / ")
    } else {
        entry.name.clone()
    };
    let selected = cx.active == Some(path);
    let row = Row {
        depth,
        name: &name,
        kind: if entry.is_dir {
            RowKind::Folder { open: open_dir }
        } else {
            RowKind::File {
                language: Language::from_path(path),
                nested: nested.then_some((open_nest, entry.children.len())),
            }
        },
        selected,
        cut: cx.clip.is_some_and(|c| c.cut && c.path == *path),
        cursor: cx.cursor == Some(path),
        git: cx.git.mark(path),
    };
    cx.rows.borrow_mut().push(crate::explorer_keys::Visible {
        path: path.to_path_buf(),
        is_dir: entry.is_dir,
        open: open_dir,
        depth,
    });
    let (r, on_chevron) = tree_row(ui, &row, cx.colors);
    if row.cursor && cx.scroll {
        r.scroll_to_me(None);
    }
    if r.clicked() || r.secondary_clicked() {
        let take = entry.is_dir || r.secondary_clicked();
        actions.push(TreeAction::Focus(path.to_path_buf(), take));
    }
    // Dragged onto a folder (or a file of it): moved there.
    r.dnd_set_drag_payload(crate::files::Dragged(path.to_path_buf()));
    let dir = if entry.is_dir {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    drop_target(ui, &r, dir, cx.colors, actions);
    let r = match row.git {
        Some((change, false)) => r.on_hover_text(crate::git::change_name(change, cx.t)),
        _ => r,
    };
    r.context_menu(|ui| {
        let dir = if entry.is_dir {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        if let Some(a) = crate::files::menu(ui, cx.t, path, dir, false, cx.picked, cx.clip) {
            actions.push(TreeAction::File(a));
        }
    });
    if r.double_clicked() && !entry.is_dir && !(nested && on_chevron) {
        actions.push(TreeAction::Open(path.to_path_buf()));
    } else if r.clicked() {
        actions.push(if entry.is_dir {
            TreeAction::Toggle(path.to_path_buf())
        } else if nested && on_chevron {
            TreeAction::ToggleNest(path.to_path_buf())
        } else {
            TreeAction::Preview(path.to_path_buf())
        });
    }
    if open_dir {
        folder_rows(ui, cx, path, depth + 1, actions);
    }
    if open_nest {
        for child in &entry.children {
            entry_rows(ui, cx, child, depth + 1, actions);
        }
    }
}

/// A row where a file dragged in the explorer can land, in `dir`: framed
/// while one is held over it, if it can go there.
fn drop_target(
    ui: &Ui,
    r: &egui::Response,
    dir: &Path,
    colors: &Palette,
    actions: &mut Vec<TreeAction>,
) {
    let Some(held) = r.dnd_hover_payload::<crate::files::Dragged>() else {
        return;
    };
    let copy = ui.input(|i| i.modifiers.command);
    if vyron_filesystem::ops::paste_path(&held.0, dir, !copy).is_none() {
        return;
    }
    ui.painter().rect_stroke(
        r.rect.shrink2(vec2(4.0, 1.0)),
        6.0,
        Stroke::new(1.5, colors.accent),
        egui::StrokeKind::Inside,
    );
    if let Some(dropped) = r.dnd_release_payload::<crate::files::Dragged>() {
        actions.push(TreeAction::File(crate::files::FileAction::Drop {
            from: dropped.0.clone(),
            dir: dir.to_path_buf(),
            copy,
        }));
    }
}

/// The name of what is dragged in the explorer, next to the pointer.
fn dragged_label(ctx: &egui::Context, t: &Strings, colors: &Palette) {
    let Some(held) = egui::DragAndDrop::payload::<crate::files::Dragged>(ctx) else {
        return;
    };
    let Some(pos) = ctx.pointer_latest_pos() else {
        return;
    };
    let name = held
        .0
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let copy = ctx.input(|i| i.modifiers.command);
    let text = if copy { format!("+ {name}") } else { name };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::unique("vyron-dragged-file"),
    ));
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.5), colors.text);
    // A file: what Shift does over the text.
    let hint = (!held.0.is_dir()).then(|| {
        painter.layout_no_wrap(
            t.drop_shift_hint.to_owned(),
            egui::FontId::proportional(11.0),
            colors.text_muted,
        )
    });
    let mut size = galley.size();
    if let Some(h) = &hint {
        size = vec2(size.x.max(h.size().x), size.y + h.size().y + 2.0);
    }
    let rect = egui::Rect::from_min_size(pos + vec2(14.0, 10.0), size).expand2(vec2(8.0, 4.0));
    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.22));
    let below = rect.min + vec2(8.0, 4.0 + galley.size().y + 2.0);
    painter.galley(rect.min + vec2(8.0, 4.0), galley, colors.text);
    if let Some(h) = hint {
        painter.galley(below, h, colors.text_muted);
    }
}

/// One row of the explorer.
struct Row<'a> {
    depth: usize,
    name: &'a str,
    kind: RowKind,
    selected: bool,
    /// Cut, waiting to be pasted elsewhere: faded.
    cut: bool,
    /// The row of the keyboard: framed.
    cursor: bool,
    /// What Git says of it: its change, and whether it is a folder holding one.
    git: Option<(vyron_git::Change, bool)>,
}

enum RowKind {
    Folder {
        open: bool,
    },
    File {
        language: Language,
        nested: Option<(bool, usize)>,
    },
}

/// The short mark of a language, on the badge of its files.
pub(crate) fn badge(language: Language) -> &'static str {
    match language {
        Language::Rust => "RS",
        Language::Python => "PY",
        Language::JavaScript => "JS",
        Language::TypeScript => "TS",
        Language::C => "C",
        Language::Cpp => "C+",
        Language::CSharp => "C#",
        Language::Java => "JV",
        Language::Go => "GO",
        Language::Swift => "SW",
        Language::Kotlin => "KT",
        Language::Dart => "DT",
        Language::Php => "PH",
        Language::Ruby => "RB",
        Language::Html => "<>",
        Language::Css => "#",
        Language::Sql => "SQ",
        Language::Rythme => "RY",
        Language::Toml => "TM",
        Language::Json => "{}",
        Language::Yaml => "YM",
        Language::Markdown => "MD",
        Language::Shell => ">_",
        Language::Http => "HT",
        Language::Lua => "LU",
        Language::Zig => "ZG",
        Language::Haskell => "HS",
        Language::Elixir => "EX",
        Language::Erlang => "ER",
        Language::Scala => "SC",
        Language::R => "R",
        Language::Julia => "JL",
        Language::Perl => "PL",
        Language::ObjectiveC => "OC",
        Language::OCaml => "ML",
        Language::FSharp => "F#",
        Language::Clojure => "CJ",
        Language::Lisp => "LS",
        Language::Nim => "NM",
        Language::Crystal => "CR",
        Language::Fortran => "FO",
        Language::Pascal => "PS",
        Language::Ada => "AD",
        Language::Cobol => "CB",
        Language::Assembly => "AS",
        Language::GdScript => "GD",
        Language::Glsl => "GL",
        Language::Hlsl => "HL",
        Language::Wgsl => "WG",
        Language::Solidity => "SO",
        Language::Groovy => "GY",
        Language::PowerShell => "PW",
        Language::Batch => "BT",
        Language::Dockerfile => "DK",
        Language::Makefile => "MK",
        Language::CMake => "CM",
        Language::Nix => "NX",
        Language::Hcl => "TF",
        Language::Protobuf => "PB",
        Language::GraphQL => "GQ",
        Language::Ini => "IN",
        Language::Latex => "TX",
        Language::VisualBasic => "VB",
        Language::Elm => "EL",
        Language::Gleam => "GM",
        Language::Odin => "OD",
        Language::Vhdl => "VH",
        Language::Verilog => "SV",
        Language::Prisma => "PM",
        Language::Haxe => "HX",
        Language::VimScript => "VI",
        Language::Mojo => "MJ",
        Language::Xml => "XM",
        Language::Vue => "VU",
        Language::Svelte => "SV",
        Language::Astro => "AS",
        Language::PlainText => "··",
    }
}

/// The color of a language.
pub(crate) fn language_color(language: Language, colors: &Palette) -> Color32 {
    if language == Language::PlainText {
        return colors.text_muted;
    }
    // On a light background, deeper and darker, so that it can be read.
    let b = colors.background;
    let light = b.r() as u32 + b.g() as u32 + b.b() as u32 > 384;
    let (saturation, value) = if light { (0.8, 0.62) } else { (0.55, 0.92) };
    let hsva = egui::ecolor::Hsva::new(language.hue() / 360.0, saturation, value, 1.0);
    mix(hsva.into(), colors.text, 0.12)
}

/// A chevron: pointing right when closed, down when open.
fn chevron(painter: &egui::Painter, center: egui::Pos2, open: bool, color: Color32) {
    let s = 3.2;
    let points = if open {
        vec![
            center + vec2(-s, -s * 0.5),
            center + vec2(0.0, s * 0.6),
            center + vec2(s, -s * 0.5),
        ]
    } else {
        vec![
            center + vec2(-s * 0.5, -s),
            center + vec2(s * 0.6, 0.0),
            center + vec2(-s * 0.5, s),
        ]
    };
    painter.add(egui::Shape::line(points, Stroke::new(1.4, color)));
}

/// Draws a row; returns its response, and whether the click was on its chevron.
/// The height of a row of the explorer.
const TREE_ROW: f32 = 24.0;

fn tree_row(ui: &mut Ui, row: &Row, colors: &Palette) -> (egui::Response, bool) {
    let height = TREE_ROW;
    // Dragged, it moves to a folder.
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), height),
        egui::Sense::click_and_drag(),
    );
    let label = match row.kind {
        RowKind::Folder { open } => format!("{} {}", if open { "▾" } else { "▸" }, row.name),
        _ => row.name.to_owned(),
    };
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let x0 = rect.left() + 12.0 + row.depth as f32 * 14.0;
    let chevron_rect =
        egui::Rect::from_min_size(egui::pos2(x0 - 2.0, rect.top()), vec2(18.0, height));
    let on_chevron = r
        .interact_pointer_pos()
        .is_some_and(|p| chevron_rect.contains(p));
    if !ui.is_rect_visible(rect) {
        return (r, on_chevron);
    }
    let painter = ui.painter();
    let hovered = r.hovered();
    if row.selected {
        painter.rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            mix(colors.surface, colors.accent, 0.16),
        );
        painter.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + vec2(4.0, 5.0), vec2(2.5, height - 10.0)),
            2.0,
            colors.accent,
        );
    } else if hovered {
        painter.rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            mix(colors.surface, colors.text, 0.06),
        );
    }
    // Indent guides.
    let guide = mix(colors.surface, colors.text_muted, 0.22);
    for d in 0..row.depth {
        let x = rect.left() + 12.0 + d as f32 * 14.0 + 6.5;
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.0, guide),
        );
    }
    if row.cursor {
        painter.rect_stroke(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            Stroke::new(1.0, colors.accent),
            egui::StrokeKind::Inside,
        );
    }
    let mid = rect.center().y;
    let muted = if hovered {
        colors.text
    } else {
        colors.text_muted
    };
    let icon_x = x0 + 16.0;
    let git_color = row.git.map(|(c, _)| crate::git::change_color(c, colors));
    let name_color = match (git_color, row.git) {
        (Some(c), Some((_, false))) => mix(c, colors.text, if row.selected { 0.25 } else { 0.1 }),
        _ if row.selected => colors.text,
        _ => mix(colors.text, colors.text_muted, 0.25),
    };
    let name_color = if row.cut {
        name_color.gamma_multiply(0.45)
    } else {
        name_color
    };
    // The mark of Git, on the right: a letter, or a dot for a folder.
    let mark_width = match (row.git, git_color) {
        (Some((change, false)), Some(c)) => {
            painter.text(
                egui::pos2(rect.right() - 14.0, mid),
                Align2::CENTER_CENTER,
                change.letter(),
                egui::FontId::monospace(11.0),
                c,
            );
            22.0
        }
        (Some((_, true)), Some(c)) => {
            painter.circle_filled(
                egui::pos2(rect.right() - 14.0, mid),
                3.0,
                c.gamma_multiply(0.8),
            );
            22.0
        }
        _ => 0.0,
    };
    let font = egui::FontId::proportional(13.0);
    let mut name_x = icon_x + 22.0;
    match &row.kind {
        RowKind::Folder { open } => {
            chevron(painter, egui::pos2(x0 + 6.5, mid), *open, muted);
            // A folder: a tab and a body.
            let body =
                egui::Rect::from_center_size(egui::pos2(icon_x + 8.0, mid + 1.0), vec2(15.0, 10.5));
            let tint = if *open {
                colors.accent
            } else {
                mix(colors.accent, colors.text_muted, 0.45)
            };
            painter.rect_filled(
                egui::Rect::from_min_size(body.left_top() + vec2(0.0, -2.5), vec2(6.5, 4.0)),
                1.5,
                tint,
            );
            painter.rect_filled(
                body,
                2.5,
                if *open {
                    mix(tint, colors.surface, 0.25)
                } else {
                    tint
                },
            );
        }
        RowKind::File { language, nested } => {
            if let Some((open, _)) = nested {
                chevron(painter, egui::pos2(x0 + 6.5, mid), *open, muted);
            }
            let tint = language_color(*language, colors);
            let chip =
                egui::Rect::from_center_size(egui::pos2(icon_x + 8.0, mid), vec2(17.0, 13.0));
            painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
            painter.text(
                chip.center() + vec2(0.0, 0.5),
                Align2::CENTER_CENTER,
                badge(*language),
                egui::FontId::monospace(8.0),
                tint,
            );
        }
    }
    let galley = painter.layout_no_wrap(row.name.to_owned(), font, name_color);
    let max = rect.right() - 8.0 - mark_width - name_x;
    painter
        .with_clip_rect(rect.intersect(egui::Rect::from_min_max(
            egui::pos2(name_x, rect.top()),
            egui::pos2(rect.right() - 6.0 - mark_width, rect.bottom()),
        )))
        .galley(
            egui::pos2(name_x, mid - galley.size().y / 2.0),
            galley.clone(),
            name_color,
        );
    name_x += galley.size().x.min(max);
    if let RowKind::File {
        nested: Some((false, count)),
        ..
    } = row.kind
    {
        let text = format!("+{count}");
        let g = painter.layout_no_wrap(text, egui::FontId::proportional(10.5), colors.text_muted);
        let pill = egui::Rect::from_min_size(
            egui::pos2(name_x + 6.0, mid - 7.5),
            vec2(g.size().x + 10.0, 15.0),
        );
        if pill.right() < rect.right() - 4.0 {
            painter.rect_filled(pill, 7.5, mix(colors.surface, colors.text_muted, 0.14));
            painter.galley(pill.center() - g.size() / 2.0, g, colors.text_muted);
        }
    }
    (
        r.on_hover_cursor(egui::CursorIcon::PointingHand),
        on_chevron,
    )
}

// ── Right sidebar ──────────────────────────────────────────────────────

/// A strip of tabs: icon and name, the selected one underlined.
fn tab_strip<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    tabs: &[(T, &str, String)],
    colors: &Palette,
) -> bool {
    let mut changed = false;
    // When the names do not all fit, every tab shows its icon alone, and
    // its name on hover: the tabs stay in place whichever is chosen.
    let width = |text: String| {
        ui.painter()
            .layout_no_wrap(text, FontId::proportional(12.5), colors.text)
            .size()
            .x
            + 18.0
    };
    let full: f32 = tabs
        .iter()
        .map(|(_, icon, name)| width(format!("{icon}  {name}")) + 2.0)
        .sum();
    let compact = full > ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (value, icon, name) in tabs {
            let selected = *current == *value;
            let short = compact;
            let text = if short {
                (*icon).to_owned()
            } else {
                format!("{icon}  {name}")
            };
            let galley = ui.painter().layout_no_wrap(
                text,
                FontId::proportional(12.5),
                if selected {
                    colors.text
                } else {
                    colors.text_muted
                },
            );
            let (rect, r) =
                ui.allocate_exact_size(vec2(galley.size().x + 18.0, 30.0), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, name));
            let painter = ui.painter();
            if r.hovered() && !selected {
                painter.rect_filled(
                    rect.shrink2(vec2(0.0, 3.0)),
                    6.0,
                    mix(colors.surface, colors.text, 0.05),
                );
            }
            painter.galley(rect.center() - galley.size() / 2.0, galley, colors.text);
            if selected {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(rect.left() + 6.0, rect.bottom() - 2.0),
                        pos2(rect.right() - 6.0, rect.bottom()),
                    ),
                    1.0,
                    colors.accent,
                );
            }
            let r = if short { r.on_hover_text(name) } else { r };
            if r.clicked() && !selected {
                *current = *value;
                changed = true;
            }
        }
    });
    changed
}

fn right_sidebar(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    open: &mut bool,
) {
    egui::Panel::right("vyron-right")
        .resizable(true)
        .default_size(300.0)
        .min_size(220.0)
        .max_size(side_panel_max(ui, 220.0))
        .frame(island(colors.surface, colors, Margin::symmetric(10, 8)))
        .show_collapsible(ui, open, |ui| {
            // The panel keeps its width whichever view it shows.
            ui.set_min_width(ui.available_width());
            let changed = tab_strip(
                ui,
                &mut wb.right,
                &[
                    (RightView::Outline, icons::OUTLINE, t.outline.to_owned()),
                    (RightView::Ai, icons::SPARKLE, t.ai.to_owned()),
                    (RightView::Docs, icons::BOOK, t.docs.to_owned()),
                    (RightView::Inspector, icons::INSPECT, t.inspector.to_owned()),
                    (RightView::Tools, icons::TOOLS, t.tools.to_owned()),
                ],
                colors,
            );
            // Only the assistant takes the keyboard: the code keeps it.
            if changed && wb.right != RightView::Ai {
                wb.focus_editor = wb.active.is_some();
            }
            ui.add_space(8.0);
            match wb.right {
                RightView::Ai => crate::ai::view(wb, ui, t, colors),
                RightView::Docs => {
                    ui.label(RichText::new(t.docs_text).color(colors.text_muted));
                    coming(ui, t, 3, colors);
                }
                RightView::Tools => {
                    ui.label(RichText::new(t.tools_text).color(colors.text_muted));
                    coming(ui, t, 4, colors);
                }
                RightView::Inspector => inspector(wb, ui, t, colors),
                RightView::Outline => crate::outline::view(wb, ui, t, colors),
            }
        });
}

fn inspector(wb: &Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some(doc) = wb.active_document() else {
        ui.label(RichText::new(t.no_document).color(colors.text_muted));
        return;
    };
    // The path: relative to the project, wrapped, so a long path never
    // widens the panel; the whole path on hover.
    let (shown, full) = match &doc.path {
        Some(p) => {
            let full = p.display().to_string();
            let relative = wb
                .tree
                .as_ref()
                .and_then(|t| p.strip_prefix(t.root()).ok())
                .map(|r| r.display().to_string());
            (relative.unwrap_or_else(|| full.clone()), full)
        }
        None => (doc.title(), doc.title()),
    };
    ui.label(RichText::new(t.path).color(colors.text_muted));
    ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap())
        .on_hover_text(full);
    ui.add_space(8.0);
    egui::Grid::new("vyron-inspector")
        .num_columns(2)
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            let row = |ui: &mut Ui, name: &str, value: String| {
                ui.label(RichText::new(name).color(colors.text_muted));
                ui.label(value);
                ui.end_row();
            };
            row(ui, t.size, human_size(doc.buffer.rope().len_bytes() as u64));
            row(ui, t.lines, doc.buffer.rope().len_lines().to_string());
            row(ui, t.encoding, doc.encoding.to_string());
            row(ui, t.line_ending, doc.line_ending.to_string());
            row(ui, t.language, doc.language.name().to_owned());
        });
}

/// A size in bytes, for people.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

// ── Bottom panel ───────────────────────────────────────────────────────

fn bottom_panel(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    open: &mut bool,
) {
    egui::Panel::bottom("vyron-bottom")
        .resizable(true)
        .default_size(190.0)
        .min_size(90.0)
        .frame(island(
            colors.surface,
            colors,
            Margin {
                left: 10,
                right: 8,
                top: 4,
                bottom: 6,
            },
        ))
        .show_collapsible(ui, open, |ui| {
            ui.horizontal(|ui| {
                let (e, w) = wb.lsp.counts();
                let problems = format!("{} ({})", t.problems, wb.problems.len() + e + w);
                tab_strip(
                    ui,
                    &mut wb.bottom,
                    &[
                        (BottomView::Terminal, icons::TERMINAL, t.terminal.to_owned()),
                        (BottomView::Problems, icons::WARNING, problems),
                        (BottomView::Debug, icons::DEBUG, t.debug.to_owned()),
                        (BottomView::Output, icons::OUTPUT, t.output.to_owned()),
                        (BottomView::Http, icons::GLOBE, t.hc_title.to_owned()),
                    ],
                    colors,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let hide = t.command(CommandId::ToggleBottomPanel);
                    if icon_button(ui, icons::CLOSE, hide, 24.0, false, colors).clicked() {
                        wb.queue.push(CommandId::ToggleBottomPanel);
                    }
                    if wb.bottom == BottomView::Output
                        && icon_button(ui, icons::CLEAR, t.clear, 24.0, false, colors).clicked()
                    {
                        wb.log.clear();
                    }
                    if wb.bottom == BottomView::Terminal {
                        crate::terminal::header(wb, ui, t, colors);
                    }
                });
            });
            ui.add_space(4.0);
            match wb.bottom {
                BottomView::Terminal => crate::terminal::show(wb, ui, t, colors),
                BottomView::Debug => crate::debug::view(wb, ui, t, colors),
                BottomView::Problems => crate::lsp::problems_view(wb, ui, t, colors),
                BottomView::Http => crate::http::view(wb, ui, t, colors),
                BottomView::Output => {
                    let lines = wb.log.lines();
                    let font = egui::FontId::monospace(12.0);
                    ScrollArea::vertical()
                        .id_salt("vyron-output")
                        .auto_shrink(false)
                        .stick_to_bottom(true)
                        .show_rows(ui, 18.0, lines.len(), |ui, range| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for line in &lines[range] {
                                let (tag, color) = match line.level {
                                    Level::Error => ("ERROR", colors.error),
                                    Level::Warn => ("WARN ", colors.warning),
                                    Level::Info => ("INFO ", colors.info),
                                    _ => ("DEBUG", colors.text_muted),
                                };
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(RichText::new(tag).font(font.clone()).color(color));
                                    ui.label(
                                        RichText::new(&line.message).font(font.clone()).color(
                                            if line.level == Level::Info {
                                                colors.text
                                            } else {
                                                mix(colors.text, color, 0.5)
                                            },
                                        ),
                                    );
                                });
                            }
                        });
                }
            }
        });
}

// ── Center: tabs, editor, welcome ──────────────────────────────────────

/// The options of the editor, from the settings.
fn editor_options(wb: &Workbench) -> editor::Options {
    let settings = &wb.settings;
    editor::Options {
        strings: Some(wb.strings()),
        font_size: settings.appearance.editor_font_size,
        line_numbers: settings.editor.line_numbers,
        relative_numbers: settings.editor.relative_line_numbers,
        line_height: settings.editor.line_height,
        cursor_surrounding_lines: settings.editor.cursor_surrounding_lines,
        highlight_current_line: settings.editor.highlight_current_line,
        cursor_blink: settings.editor.cursor_blink,
        cursor_style: settings.editor.cursor_style,
        minimap: settings.editor.minimap,
        indent_guides: settings.editor.indent_guides,
        rulers: rulers(&settings.editor.rulers),
        match_brackets: settings.editor.match_brackets,
        highlight_occurrences: settings.editor.highlight_occurrences,
        inline_problems: settings.editor.inline_problems,
        pane: wb.pane,
        sticky_scroll: settings.editor.sticky_scroll,
        auto_close: settings.editor.auto_close,
        indent_on_paste: settings.editor.indent_on_paste,
        smooth_caret: settings.editor.smooth_caret,
        gutter_help: wb.strings().gutter_help,
        breakpoint_help: wb.strings().breakpoint_help,
        debug_line: None,
        suggestion_hint: wb.strings().inline_take,
        pin_hint: wb.strings().pm_open_hint,
        http_send: wb.strings().hc_send,
        spell: settings.editor.spell_check,
        inlay_hints: settings.editor.inlay_hints,
        code_lens: settings.editor.code_lens,
        semantic: settings.editor.semantic_highlighting,
        word_wrap: settings.editor.word_wrap,
        render_whitespace: settings.editor.render_whitespace,
        color_swatches: settings.editor.color_swatches,
    }
}

/// The columns of the rulers typed in the settings: numbers apart by commas
/// or spaces, in order, each once.
fn parse_rulers(typed: &str) -> Vec<usize> {
    let mut columns: Vec<usize> = typed
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter_map(|w| w.trim().parse().ok())
        .filter(|c| (1..=1000).contains(c))
        .collect();
    columns.sort_unstable();
    columns.dedup();
    columns
}

/// The first four columns of the rulers, as the editor takes them.
fn rulers(columns: &[usize]) -> [u16; 4] {
    let mut out = [0; 4];
    for (slot, col) in out.iter_mut().zip(columns) {
        *slot = u16::try_from(*col).unwrap_or(u16::MAX);
    }
    out
}

/// The editor of the active document, in the space left.
fn active_editor(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(index) = wb.active else {
        return;
    };
    let options = editor_options(wb);
    // A click elsewhere this frame would take the focus back at once: the
    // editor takes it on the next.
    let clicking = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click());
    if clicking && wb.focus_editor {
        ui.ctx().request_repaint();
    } else if std::mem::take(&mut wb.focus_editor)
        && !ui.memory(|m| m.has_focus(crate::explorer_keys::focus_id()))
    {
        // (The explorer keeps the keyboard while it shows files.)
        let id = editor::id(wb.docs[index].id, wb.pane);
        ui.memory_mut(|m| m.request_focus(id));
    }
    wb.light_matches();
    let rect = ui.available_rect_before_wrap();
    // The preview of Markdown takes the right half, when there is room.
    let preview = wb.preview.open
        && wb.split.is_none()
        && wb.docs[index].language == Language::Markdown
        && rect.width() > 520.0;
    let editor_rect = if preview {
        Rect::from_min_max(rect.min, pos2(rect.center().x.round(), rect.max.y))
    } else {
        rect
    };
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(editor_rect));
    let blame = wb.settings.editor.inline_blame;
    let doc = &mut wb.docs[index];
    crate::git::update_hunks(doc);
    crate::git::update_blame(doc, blame, t);
    crate::lsp::before_editor(wb, &mut left, index);
    crate::inline::before_editor(wb, &mut left, index);
    crate::snippets::before_editor(wb, &mut left, index, options.pane);
    crate::emmet::before_editor(wb, &mut left, index, options.pane);
    crate::markdown_tools::before_editor(wb, &mut left, index, options.pane);
    let mut options = options;
    options.debug_line = wb.debug.line_in(&wb.docs[index]);
    let doc = &mut wb.docs[index];
    let label = doc.title();
    let doc_id = doc.id;
    let out = editor::show(&mut left, doc, options, colors, &label);
    wb.editor_wheel_zoom(&left, left.min_rect());
    if let Some(id) = out.pin {
        wb.show_memory(Some(id));
    }
    if let Some(c) = out.command {
        wb.queue.push(c);
    }
    if let Some(line) = out.http {
        wb.send_http(doc_id, line);
    }
    if let Some(at) = out.lens {
        wb.lsp_lens_run(doc_id, at);
    }
    crate::emmet::after_editor(wb, index);
    crate::snippets::after_editor(wb, index);
    let d = &mut wb.docs[index];
    d.view.carets.note(&d.buffer);
    crate::lsp::after_editor(wb, &mut left, index, &out);
    crate::inline::after_editor(wb, &left, index, &out);
    if let Some(word) = &out.spell_add {
        wb.spell_add(word);
    }
    wb.autocorrect(index, out.typed);
    crate::find::bar(wb, &mut left, editor_rect, options.minimap, t, colors);
    crate::ai_edit::bar(wb, &mut left, editor_rect, t, colors);
    crate::conflict::bar(wb, &mut left, editor_rect, t, colors);
    if preview {
        let right = Rect::from_min_max(pos2(editor_rect.max.x, rect.min.y), rect.max);
        markdown_preview(wb, ui, index, right, t, colors);
    }
    ui.advance_cursor_after_rect(rect);
}

/// The editor split in two: the chosen side, and the other one beside it.
fn split_editors(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(other_id) = wb.split.as_ref().map(|s| s.doc) else {
        return;
    };
    let Some(other) = wb.index_of(other_id) else {
        // Its document was closed: one side again.
        wb.split = None;
        wb.pane = 0;
        return;
    };
    let rect = ui.available_rect_before_wrap();
    let (down, share) = wb
        .split
        .as_ref()
        .map_or((false, 0.5), |s| (s.down, s.share));
    // The line between the sides: dragged, it gives one more room; a
    // double click puts it back in the middle.
    let (halves, line) = if down {
        let middle = (rect.top() + rect.height() * share).round();
        (
            [
                Rect::from_min_max(rect.min, pos2(rect.max.x, middle - 3.0)),
                Rect::from_min_max(pos2(rect.min.x, middle + 3.0), rect.max),
            ],
            Rect::from_min_max(
                pos2(rect.left(), middle - 3.0),
                pos2(rect.right(), middle + 3.0),
            ),
        )
    } else {
        let middle = (rect.left() + rect.width() * share).round();
        (
            [
                Rect::from_min_max(rect.min, pos2(middle - 3.0, rect.max.y)),
                Rect::from_min_max(pos2(middle + 3.0, rect.min.y), rect.max),
            ],
            Rect::from_min_max(
                pos2(middle - 3.0, rect.top()),
                pos2(middle + 3.0, rect.bottom()),
            ),
        )
    };
    let grip = ui
        .interact(
            line,
            Id::unique("vyron-split-line"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(if down {
            egui::CursorIcon::ResizeRow
        } else {
            egui::CursorIcon::ResizeColumn
        });
    let lit = grip.hovered() || grip.dragged();
    let stroke = if lit {
        Stroke::new(2.0, colors.accent)
    } else {
        Stroke::new(1.0, mix(colors.background, colors.border, 0.8))
    };
    if down {
        ui.painter().hline(
            (line.left() + 4.0)..=(line.right() - 4.0),
            line.center().y,
            stroke,
        );
    } else {
        ui.painter().vline(
            line.center().x,
            (line.top() + 4.0)..=(line.bottom() - 4.0),
            stroke,
        );
    }
    if let Some(split) = wb.split.as_mut() {
        if grip.double_clicked() {
            split.share = 0.5;
        } else if grip.dragged()
            && let Some(pos) = grip.interact_pointer_pos()
        {
            let share = if down {
                (pos.y - rect.top()) / rect.height()
            } else {
                (pos.x - rect.left()) / rect.width()
            };
            split.share = share.clamp(crate::split::SHARE_LEAST, 1.0 - crate::split::SHARE_LEAST);
        }
    }
    let chosen = wb.pane.min(1);

    // The chosen side: its breadcrumbs, its editor, everything as usual.
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(halves[chosen]));
    side.set_clip_rect(halves[chosen]);
    breadcrumbs(wb, &mut side, colors);
    crate::crumbs::show(wb, side.ctx(), colors);
    crate::json_tools::crammed_banner(wb, &mut side, t, colors);
    crate::lsp::install_banner(wb, &mut side, t, colors);
    active_editor(wb, &mut side, t, colors);

    // The other side: its name, and its editor with its own state.
    let area = halves[1 - chosen];
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(area));
    side.set_clip_rect(area);
    let (head, _) = side.allocate_exact_size(vec2(area.width(), 24.0), Sense::hover());
    let doc = &wb.docs[other];
    side.painter().text(
        pos2(head.left() + 16.0, head.center().y - 2.0),
        Align2::LEFT_CENTER,
        format!("●  {}", doc.title()),
        FontId::proportional(12.0),
        colors.text_muted,
    );
    let mut options = editor_options(wb);
    options.pane = 1 - chosen;
    if let Some(split) = wb.split.as_mut() {
        split.follow(&wb.docs[other]);
        split.trade(&mut wb.docs[other]);
    }
    crate::git::update_hunks(&mut wb.docs[other]);
    crate::lsp::before_editor(wb, &mut side, other);
    crate::snippets::before_editor(wb, &mut side, other, options.pane);
    crate::emmet::before_editor(wb, &mut side, other, options.pane);
    crate::markdown_tools::before_editor(wb, &mut side, other, options.pane);
    options.debug_line = wb.debug.line_in(&wb.docs[other]);
    let doc = &mut wb.docs[other];
    let label = doc.title();
    let doc_id = doc.id;
    let out = editor::show(&mut side, doc, options, colors, &label);
    wb.editor_wheel_zoom(&side, side.min_rect());
    if let Some(id) = out.pin {
        wb.show_memory(Some(id));
    }
    if let Some(c) = out.command {
        wb.queue.push(c);
    }
    if let Some(line) = out.http {
        wb.send_http(doc_id, line);
    }
    if let Some(at) = out.lens {
        wb.lsp_lens_run(doc_id, at);
    }
    if let Some(word) = &out.spell_add {
        wb.spell_add(word);
    }
    crate::emmet::after_editor(wb, other);
    crate::snippets::after_editor(wb, other);
    let d = &mut wb.docs[other];
    d.view.carets.note(&d.buffer);
    wb.autocorrect(other, out.typed);
    if let Some(split) = wb.split.as_mut() {
        split.trade(&mut wb.docs[other]);
    }
    // A little in the shade, until it is chosen.
    side.painter()
        .rect_filled(area, 0.0, colors.background.gamma_multiply(0.18));
    if out.focused {
        wb.choose_side(1 - chosen);
        ui.ctx().request_repaint();
    }
    ui.advance_cursor_after_rect(rect);
}

/// The preview of the Markdown document, beside its text.
fn markdown_preview(
    wb: &mut Workbench,
    ui: &mut Ui,
    index: usize,
    rect: Rect,
    t: &'static Strings,
    colors: &Palette,
) {
    let doc = &wb.docs[index];
    let (id, version) = (doc.id, doc.buffer.version());
    let blocks = wb.preview.blocks(id, version, || doc.buffer.rope().text());
    let (line, _) = doc.buffer.caret_position();
    wb.preview.follow(id, line, &blocks);
    // A line between the text and its preview, and a title with a close button.
    ui.painter().vline(
        rect.left(),
        rect.y_range(),
        Stroke::new(1.0, mix(colors.background, colors.border, 0.8)),
    );
    let head = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + 30.0));
    let painter = ui.painter_at(head);
    painter.text(
        pos2(head.left() + 16.0, head.center().y),
        Align2::LEFT_CENTER,
        icons::PREVIEW,
        icon(13.0),
        colors.text_muted,
    );
    painter.text(
        pos2(head.left() + 36.0, head.center().y),
        Align2::LEFT_CENTER,
        t.preview,
        strong(12.0),
        colors.text_muted,
    );
    let title = ui.interact(
        Rect::from_min_max(head.min, pos2(head.left() + 120.0, head.max.y)),
        Id::unique("vyron-preview-title"),
        Sense::hover(),
    );
    title.on_hover_text(t.preview_help);
    let spot = Rect::from_center_size(pos2(head.right() - 18.0, head.center().y), vec2(22.0, 22.0));
    let mut b = ui.new_child(egui::UiBuilder::new().max_rect(spot));
    let close = format!("{} {}", t.close, t.preview);
    if icon_button(&mut b, icons::CLOSE, &close, 20.0, false, colors)
        .on_hover_text(t.command(CommandId::MarkdownPreview))
        .clicked()
    {
        wb.preview.open = false;
    }
    let body = Rect::from_min_max(pos2(rect.min.x + 1.0, head.max.y), rect.max);
    let base = wb.docs[index]
        .path
        .as_deref()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf);
    match crate::markdown::show(
        ui,
        body,
        &mut wb.preview,
        &blocks,
        base.as_deref(),
        colors,
        t,
    ) {
        Some(crate::markdown::Action::Line(line)) => {
            let d = &mut wb.docs[index];
            let at = d.buffer.position_at(line, 0);
            d.buffer.set_caret(at, false);
            d.view.scroll_to_caret = true;
            wb.focus_editor = true;
        }
        Some(crate::markdown::Action::Task(line)) => {
            // Only the box changes: the caret and the selection stay.
            let d = &mut wb.docs[index];
            if line < d.buffer.rope().len_lines() {
                let text = d.buffer.rope().line(line).to_string();
                if let Some((at, done)) = crate::markdown_tools::task_box(&text) {
                    let from = d.buffer.position_at(line, 0) + at;
                    let tick = if done { " " } else { "x" };
                    d.buffer.apply_edits(&[(from..from + 1, tick.to_owned())]);
                }
            }
        }
        Some(crate::markdown::Action::Link(link)) => follow_link(wb, ui, index, &link, &blocks),
        None => {}
    }
}

/// Follows a link of the preview: a web page, a title of the document, a file.
fn follow_link(
    wb: &mut Workbench,
    ui: &Ui,
    index: usize,
    link: &str,
    blocks: &[crate::markdown::Placed],
) {
    let t = wb.strings();
    if let Some(anchor) = link.strip_prefix('#') {
        if !wb.preview.go_to_anchor(anchor, blocks) {
            wb.say(Level::Warn, fill(t.preview_no_link, &[&link]));
        }
        return;
    }
    if link.contains("://") || link.starts_with("mailto:") {
        ui.ctx().open_url(egui::OpenUrl::new_tab(link));
        return;
    }
    let base = wb.docs[index]
        .path
        .as_ref()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    // A Markdown file opens at the title its anchor names.
    if let Some(followed) = crate::markdown_links::resolve("", link, base.as_deref())
        && let Some(path) = followed.path
    {
        wb.open_at(path, followed.line, 0);
        return;
    }
    let file = link
        .split('#')
        .next()
        .unwrap_or_default()
        .replace("%20", " ");
    match base.map(|b| b.join(&file)) {
        Some(path) if !file.is_empty() && path.exists() => wb.open_path(path),
        _ => wb.say(Level::Warn, fill(t.preview_no_link, &[&link])),
    }
}

fn central(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let panel = egui::CentralPanel::default()
        .frame(Frame::new().fill(colors.base))
        .show(ui, |ui| {
            if let Some(view) = &mut wb.nvim.view {
                // Neovim draws everything: its windows, tabs and status lines.
                let bg = view.nvim.screen().background;
                let fill = Color32::from_rgb((bg >> 16) as u8, (bg >> 8) as u8, bg as u8);
                let size = wb.nvim.font_size;
                island(fill, colors, Margin::same(6)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    crate::nvim_view::show(ui, view, size);
                });
                return;
            }
            let fill = colors.background;
            island(
                fill,
                colors,
                Margin {
                    left: 4,
                    right: 4,
                    top: 0,
                    bottom: 8,
                },
            )
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if wb.docs.is_empty() {
                    wb.split = None;
                    wb.pane = 0;
                    welcome(wb, ui, t, colors);
                    return;
                }
                tabs(wb, ui, colors);
                if wb.split.is_some() {
                    split_editors(wb, ui, t, colors);
                } else {
                    breadcrumbs(wb, ui, colors);
                    crate::crumbs::show(wb, ui.ctx(), colors);
                    crate::json_tools::crammed_banner(wb, ui, t, colors);
                    if wb.notebook_shown() {
                        crate::notebook::show(wb, ui, t, colors);
                    } else {
                        crate::notebook::json_banner(wb, ui, t, colors);
                        crate::lsp::install_banner(wb, ui, t, colors);
                        crate::markdown_tools::toolbar(wb, ui, t, colors);
                        active_editor(wb, ui, t, colors);
                    }
                }
            });
        });
    // A file dragged from the explorer and let go over the editor opens.
    if wb.nvim.view.is_none()
        && let Some(path) = dropped_on(ui.ctx(), panel.response.rect, colors)
    {
        wb.open_path_kept(path);
    }
}

/// A file of the explorer let go over `rect`: framed while it is held
/// there, given when it is let go.
fn dropped_on(ctx: &egui::Context, rect: Rect, colors: &Palette) -> Option<PathBuf> {
    let held = egui::DragAndDrop::payload::<crate::files::Dragged>(ctx)?;
    if held.0.is_dir() || !ctx.pointer_latest_pos().is_some_and(|p| rect.contains(p)) {
        return None;
    }
    if !ctx.input(|i| i.pointer.any_released()) {
        if ctx.input(|i| i.modifiers.shift) {
            return None;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::unique("vyron-drop-editor"),
        ));
        painter.rect_stroke(
            rect.shrink(6.0),
            10.0,
            Stroke::new(2.0, colors.accent.gamma_multiply(0.7)),
            egui::StrokeKind::Inside,
        );
        return None;
    }
    egui::DragAndDrop::take_payload::<crate::files::Dragged>(ctx).map(|d| d.0.clone())
}

fn tabs(wb: &mut Workbench, ui: &mut Ui, colors: &Palette) {
    let t = wb.strings();
    let mut activate = None;
    let mut close = None;
    let mut close_many = None;
    let mut run = None;
    let closed_count = wb.closed_tabs().len();
    let closed_any = closed_count > 0;
    let mut file_action = None;
    let mut pin = None;
    let mut keep = None;
    let mut rects = Vec::with_capacity(wb.docs.len());
    let mut dragged = None;
    let height = 42.0;
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    // At the right, the tabs closed that can come back: a click lists them.
    let mut tabs_rect = strip.shrink2(vec2(4.0, 0.0));
    if closed_any {
        let label = format!("{} {closed_count}", icons::HISTORY);
        let width = 54.0;
        let place = Rect::from_min_max(
            pos2(tabs_rect.right() - width, tabs_rect.top() + 9.0),
            pos2(tabs_rect.right(), tabs_rect.bottom() - 9.0),
        );
        tabs_rect.max.x -= width + 4.0;
        let hint = fill(t.tabs_closed, &[&closed_count]);
        // In a child of its own: the row below keeps its place.
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(place));
        let r = corner
            .put(
                place,
                egui::Button::new(
                    RichText::new(label)
                        .font(icon(13.0))
                        .color(colors.text_muted),
                )
                .frame(false),
            )
            .on_hover_text(&hint);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &hint));
        if r.clicked() {
            run = Some(CommandId::ReopenClosedTabFrom);
        }
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tabs_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    ScrollArea::horizontal()
        .id_salt("vyron-tabs")
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.horizontal(|ui| {
                for (i, doc) in wb.docs.iter().enumerate() {
                    let selected = wb.active == Some(i);
                    let title = doc.title();
                    let dirty = doc.is_dirty();
                    let font = if selected {
                        strong(13.0)
                    } else {
                        FontId::proportional(13.0)
                    };
                    let color = if selected {
                        colors.text
                    } else {
                        colors.text_muted
                    };
                    // A preview tab: in italics, until it is kept.
                    let galley = italic_if(ui.painter(), &title, font, color, doc.preview);
                    let width = galley.size().x + 66.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    // Its own id: the drag follows the tab when it moves.
                    let r = ui.interact(
                        rect,
                        Id::unique(("vyron-tab", doc.id)),
                        Sense::click_and_drag(),
                    );
                    rects.push(rect);
                    if r.drag_started() {
                        activate = Some(i);
                    }
                    if r.dragged() {
                        dragged = r.interact_pointer_pos().map(|p| (i, p.x));
                    }
                    r.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, &title));
                    let pill = rect.shrink2(vec2(0.0, 6.0));
                    let painter = ui.painter();
                    let tint = language_color(doc.language, colors);
                    if selected {
                        painter.rect_filled(pill, 9.0, mix(colors.background, colors.text, 0.06));
                        painter.rect_filled(
                            Rect::from_center_size(
                                pos2(pill.center().x, pill.bottom() - 1.0),
                                vec2(pill.width() - 24.0, 2.0),
                            ),
                            1.0,
                            mix(tint, colors.accent, 0.4),
                        );
                    } else if r.hovered() {
                        painter.rect_filled(pill, 9.0, mix(colors.background, colors.text, 0.035));
                    }
                    let chip = Rect::from_center_size(
                        pos2(pill.left() + 18.0, pill.center().y),
                        vec2(17.0, 13.0),
                    );
                    painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
                    painter.text(
                        chip.center() + vec2(0.0, 0.5),
                        Align2::CENTER_CENTER,
                        badge(doc.language),
                        FontId::monospace(8.0),
                        tint,
                    );
                    painter.galley(
                        pos2(pill.left() + 34.0, pill.center().y - galley.size().y / 2.0),
                        galley,
                        colors.text,
                    );
                    // Close: a dot when there are changes, a cross on hover.
                    let x_rect = Rect::from_center_size(
                        pos2(pill.right() - 15.0, pill.center().y),
                        vec2(20.0, 20.0),
                    );
                    let x = ui.interact(
                        x_rect,
                        Id::unique(("vyron-tab-close", doc.id)),
                        Sense::click(),
                    );
                    let x_label = if doc.pinned {
                        format!("{} {title}", t.tab_unpin)
                    } else {
                        format!("× {title}")
                    };
                    x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &x_label));
                    let painter = ui.painter();
                    if x.hovered() {
                        painter.rect_filled(x_rect, 6.0, mix(colors.surface_alt, colors.text, 0.1));
                    }
                    if dirty && !x.hovered() {
                        painter.circle_filled(x_rect.center(), 4.0, colors.accent);
                    } else if doc.pinned {
                        // The pin, which unpins.
                        painter.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::PINNED,
                            FontId::proportional(12.5),
                            if x.hovered() {
                                colors.text
                            } else {
                                colors.text_muted
                            },
                        );
                    } else if doc.buffer.is_read_only() && !x.hovered() {
                        // A lock: read only; the cross when pointed at.
                        painter.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::LOCK,
                            FontId::proportional(12.0),
                            colors.warning,
                        );
                    } else if selected || r.hovered() || x.hovered() {
                        painter.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::CLOSE,
                            FontId::proportional(13.0),
                            colors.text_muted,
                        );
                    }
                    if x.clicked() && doc.pinned {
                        pin = Some(i);
                    } else if x.clicked() {
                        close = Some(i);
                    } else if r.clicked() {
                        activate = Some(i);
                    }
                    if r.double_clicked() && doc.preview {
                        keep = Some(i);
                    }
                    if doc.preview && r.hovered() {
                        r.clone().on_hover_text(t.tab_preview);
                    }
                    if r.middle_clicked() && !doc.pinned {
                        close = Some(i);
                    }
                    if doc.pinned && x.hovered() {
                        x.clone().on_hover_text(t.tab_unpin);
                    }
                    r.context_menu(|ui| {
                        match tab_menu(ui, t, doc.path.as_deref(), doc.pinned, closed_any) {
                            Some(TabAction::Close) => close = Some(i),
                            Some(TabAction::Pin) => pin = Some(i),
                            Some(TabAction::Many(c)) => close_many = Some((c, i)),
                            Some(TabAction::Run(c)) => run = Some(c),
                            Some(TabAction::File(a)) => file_action = Some(a),
                            None => {}
                        }
                    });
                }
            });
        });
    if let Some(i) = activate {
        wb.activate(i);
    }
    // A tab dragged past the middle of another takes its place.
    if let Some((from, x)) = dragged {
        let to = rects.iter().enumerate().find_map(|(j, r)| {
            let past = if j > from {
                x > r.center().x
            } else {
                x < r.center().x
            };
            (j != from && r.x_range().contains(x) && past).then_some(j)
        });
        if let Some(to) = to {
            wb.move_tab(from, to);
        }
    }
    if let Some(i) = close {
        wb.close(i);
    }
    if let Some(i) = pin {
        wb.toggle_pin(i);
    }
    if let Some(i) = keep {
        wb.keep_tab(i);
    }
    if let Some((command, i)) = close_many {
        let ids = wb.tabs_to_close(command, Some(i));
        wb.close_many(ids);
    }
    if let Some(command) = run {
        wb.run(command);
    }
    if let Some(action) = file_action {
        let ctx = ui.ctx().clone();
        wb.file_action(action, &ctx);
    }
}

/// A name laid out on one line, in italics for a preview tab.
fn italic_if(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    italics: bool,
) -> std::sync::Arc<egui::Galley> {
    if !italics {
        return painter.layout_no_wrap(text.to_owned(), font, color);
    }
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font,
            color,
            italics: true,
            ..Default::default()
        },
    );
    painter.layout_job(job)
}

/// What the menu of a tab asked for.
enum TabAction {
    Close,
    /// Pin the tab, or unpin it.
    Pin,
    /// Close several; `CloseTab` stands for the tabs to the right.
    Many(CommandId),
    /// Run a command (open a closed tab again).
    Run(CommandId),
    File(crate::files::FileAction),
}

/// The menu of a tab.
fn tab_menu(
    ui: &mut Ui,
    t: &Strings,
    path: Option<&Path>,
    pinned: bool,
    closed: bool,
) -> Option<TabAction> {
    use crate::files::FileAction;
    let mut chosen = None;
    let mut item = |ui: &mut Ui, label: &str, action: TabAction| {
        if ui.button(label).clicked() {
            chosen = Some(action);
            ui.close();
        }
    };
    item(ui, t.command(CommandId::CloseTab), TabAction::Close);
    for c in [
        CommandId::CloseOtherTabs,
        CommandId::CloseSavedTabs,
        CommandId::CloseAllTabs,
    ] {
        item(ui, t.command(c), TabAction::Many(c));
    }
    item(
        ui,
        t.tab_close_right,
        TabAction::Many(CommandId::CloseTabsToRight),
    );
    item(
        ui,
        t.command(CommandId::CloseTabsToLeft),
        TabAction::Many(CommandId::CloseTabsToLeft),
    );
    ui.menu_button(t.tab_sort, |ui| {
        for c in [
            CommandId::SortTabsByName,
            CommandId::SortTabsByFolder,
            CommandId::SortTabsByType,
        ] {
            item(ui, t.command(c), TabAction::Run(c));
        }
    });
    ui.separator();
    // Open a closed tab again, when there is one.
    ui.add_enabled_ui(closed, |ui| {
        for c in [
            CommandId::ReopenClosedTab,
            CommandId::ReopenClosedTabFrom,
            CommandId::ReopenAllClosedTabs,
        ] {
            item(ui, t.command(c), TabAction::Run(c));
        }
    });
    ui.separator();
    let pin = if pinned { t.tab_unpin } else { t.tab_pin };
    item(ui, pin, TabAction::Pin);
    if let Some(path) = path {
        let path = path.to_path_buf();
        ui.separator();
        item(
            ui,
            t.ex_copy_path,
            TabAction::File(FileAction::CopyPath(path.clone())),
        );
        item(
            ui,
            t.ex_copy_relative,
            TabAction::File(FileAction::CopyRelativePath(path.clone())),
        );
        item(
            ui,
            t.ex_reveal,
            TabAction::File(FileAction::Reveal(path.clone())),
        );
        item(
            ui,
            t.command(CommandId::ShowTimeline),
            TabAction::File(FileAction::Timeline(path)),
        );
    }
    chosen
}

/// Where the active document is: project › folders › file.
fn breadcrumbs(wb: &mut Workbench, ui: &mut Ui, colors: &Palette) {
    let json_path = wb.json_path();
    let Some(doc) = wb.active_document() else {
        return;
    };
    let mut parts: Vec<String> = Vec::new();
    // The place of each part, to list it on a click.
    let mut places: Vec<PathBuf> = Vec::new();
    match (&doc.path, &wb.tree) {
        (Some(path), Some(tree)) if path.starts_with(tree.root()) => {
            parts.push(tree.name());
            places.push(tree.root().to_path_buf());
            if let Ok(rel) = path.strip_prefix(tree.root()) {
                let mut at = tree.root().to_path_buf();
                for p in rel.iter() {
                    at.push(p);
                    parts.push(p.to_string_lossy().into_owned());
                    places.push(at.clone());
                }
            }
        }
        (Some(path), _) => {
            let shown: Vec<&Path> = path.ancestors().take(3).collect();
            for at in shown.into_iter().rev() {
                parts.push(
                    at.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| at.display().to_string()),
                );
                places.push(at.to_path_buf());
            }
        }
        (None, _) => parts.push(doc.title()),
    }
    let mut crumb = None;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let mut x = rect.left() + 16.0;
    let y = rect.center().y - 2.0;
    let last = parts.len().saturating_sub(1);
    for (i, part) in parts.iter().enumerate() {
        let color = if i == last {
            mix(colors.text_muted, colors.text, 0.6)
        } else {
            colors.text_muted
        };
        if i == last {
            let tint = language_color(doc.language, colors);
            painter.text(
                pos2(x, y),
                Align2::LEFT_CENTER,
                "●",
                FontId::proportional(9.0),
                tint,
            );
            x += 12.0;
        }
        let g = painter.layout_no_wrap(part.clone(), FontId::proportional(12.0), color);
        painter.galley(pos2(x, y - g.size().y / 2.0), g.clone(), color);
        if let Some(place) = places.get(i) {
            let area = Rect::from_min_max(
                pos2(x - 2.0, rect.top()),
                pos2(x + g.size().x + 2.0, rect.bottom()),
            );
            let r = ui.interact(area, Id::unique(("vyron-crumb-part", i)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Link, true, part));
            let r = r
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(wb.strings().crumb_hint);
            if r.hovered() {
                ui.painter().line_segment(
                    [
                        pos2(x, area.bottom() - 4.0),
                        pos2(x + g.size().x, area.bottom() - 4.0),
                    ],
                    Stroke::new(1.0, colors.text_muted.gamma_multiply(0.6)),
                );
            }
            if r.clicked() {
                // A folder lists itself; the file, the folder it is in.
                let (folder, current) = if i == last {
                    (place.parent().map(Path::to_path_buf), Some(part.clone()))
                } else {
                    (Some(place.clone()), None)
                };
                if let Some(folder) = folder {
                    crumb = Some((folder, current, pos2(x - 6.0, rect.bottom() + 2.0)));
                }
            }
        }
        x += g.size().x;
        if i != last {
            painter.text(
                pos2(x + 8.0, y),
                Align2::CENTER_CENTER,
                icons::CHEVRON_RIGHT,
                FontId::proportional(11.0),
                mix(colors.text_muted, colors.background, 0.3),
            );
            x += 16.0;
        }
    }
    // The symbols the caret is in, from the outline: a click goes there.
    let chain = wb.caret_symbols();
    let list = wb.lsp.outline.as_ref().and_then(|o| o.list.clone());
    let mut go = None;
    if let Some(list) = list {
        for i in chain {
            let s = &list[i];
            let muted = mix(colors.text_muted, colors.background, 0.3);
            painter.text(
                pos2(x + 8.0, y),
                Align2::CENTER_CENTER,
                icons::CHEVRON_RIGHT,
                FontId::proportional(11.0),
                muted,
            );
            x += 16.0;
            let start = x;
            let (glyph, tint) = crate::outline::kind_icon(s.kind, colors);
            painter.text(
                pos2(x + 6.0, y),
                Align2::CENTER_CENTER,
                glyph,
                icon(12.0),
                tint,
            );
            x += 16.0;
            let g = painter.layout_no_wrap(
                s.name.clone(),
                FontId::proportional(12.0),
                colors.text_muted,
            );
            painter.galley(pos2(x, y - g.size().y / 2.0), g.clone(), colors.text_muted);
            x += g.size().x;
            let area = Rect::from_min_max(pos2(start, rect.top()), pos2(x, rect.bottom()));
            let r = ui.interact(area, Id::unique(("vyron-crumb", i)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Link, true, &s.name));
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                go = Some(i);
            }
            if x > rect.right() - 40.0 {
                break;
            }
        }
    }
    // In JSON, the path of the value under the caret: a click copies it.
    let mut copy_path = false;
    if let Some(path) = json_path.filter(|p| !p.is_empty() && x < rect.right() - 80.0) {
        let muted = mix(colors.text_muted, colors.background, 0.3);
        painter.text(
            pos2(x + 8.0, y),
            Align2::CENTER_CENTER,
            icons::CHEVRON_RIGHT,
            FontId::proportional(11.0),
            muted,
        );
        x += 16.0;
        let room = (rect.right() - 40.0 - x).max(40.0);
        let mut shown = path.clone();
        let font = FontId::monospace(11.5);
        let tint = colors.syntax(crate::highlight::Kind::Key);
        let mut g = painter.layout_no_wrap(shown.clone(), font.clone(), tint);
        while g.size().x > room && shown.chars().count() > 2 {
            // The end of a long path is what tells most: keep it.
            let cut = shown.chars().count() / 5 + 1;
            shown = format!("…{}", shown.chars().skip(cut + 1).collect::<String>());
            g = painter.layout_no_wrap(shown.clone(), font.clone(), tint);
        }
        painter.galley(pos2(x, y - g.size().y / 2.0), g.clone(), tint);
        let area = Rect::from_min_max(pos2(x, rect.top()), pos2(x + g.size().x, rect.bottom()));
        let t = wb.strings();
        let r = ui.interact(area, Id::unique("vyron-json-path"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Link, true, &path));
        if r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{path}\n{}", t.json_path_hint))
            .clicked()
        {
            copy_path = true;
        }
    }
    if copy_path {
        wb.json_copy_path();
        return;
    }
    if let Some(i) = go {
        wb.outline_go(i);
        wb.focus_editor = true;
        return;
    }
    let language = doc.language;
    if let Some((folder, current, at)) = crumb {
        let frame = ui.ctx().cumulative_frame_nr();
        wb.crumb_open(folder, current, at, frame);
    }
    // The preview of Markdown, one click away.
    if language == Language::Markdown {
        let t = wb.strings();
        let open = wb.preview.open;
        let name = t.command(CommandId::MarkdownPreview);
        let label = match wb.keymap.label(CommandId::MarkdownPreview) {
            Some(keys) => format!("{name}  ({keys})"),
            None => name.to_owned(),
        };
        let spot = Rect::from_center_size(pos2(rect.right() - 20.0, y), vec2(22.0, 22.0));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(spot));
        if icon_button(&mut b, icons::PREVIEW, &label, 22.0, open, colors)
            .on_hover_text(&label)
            .clicked()
        {
            wb.queue.push(CommandId::MarkdownPreview);
        }
    }
    // A web page: the Live Preview, one click away too.
    if language == Language::Html {
        let t = wb.strings();
        let on = wb.live.is_some();
        let name = t.command(CommandId::LivePreview);
        let spot = Rect::from_center_size(pos2(rect.right() - 20.0, y), vec2(22.0, 22.0));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(spot));
        if icon_button(&mut b, icons::GLOBE, name, 22.0, on, colors)
            .on_hover_text(name)
            .clicked()
        {
            wb.queue.push(CommandId::LivePreview);
        }
    }
}

fn welcome(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    // A soft light behind the logo.
    let rect = ui.max_rect();
    let glow_center = pos2(
        rect.center().x,
        rect.top() + (rect.height() * 0.17).clamp(80.0, 150.0),
    );
    for (r, a) in [(300.0, 4u8), (210.0, 6), (140.0, 8), (90.0, 10)] {
        ui.painter().circle_filled(
            glow_center,
            r,
            Color32::from_rgba_unmultiplied(
                colors.accent.r(),
                colors.accent.g(),
                colors.accent.b(),
                a,
            ),
        );
    }
    ScrollArea::vertical()
        .id_salt("vyron-welcome")
        .show(ui, |ui| {
            // The cards keep a margin on each side, whatever the room.
            let room = ui.available_width();
            let width = (room - 36.0).clamp(0.0, 880.0);
            let margin = ((room - width) / 2.0).max(0.0);
            ui.add_space((ui.available_height() * 0.07).clamp(18.0, 64.0));
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                crate::logo::paint(ui.painter(), r, true);
                ui.add_space(14.0);
                ui.label(
                    RichText::new(vyron_core::NAME)
                        .font(strong(40.0))
                        .color(colors.text)
                        .extra_letter_spacing(8.0),
                );
                ui.label(
                    RichText::new(vyron_core::TAGLINE)
                        .size(17.0)
                        .color(colors.text_muted),
                );
                ui.add_space(6.0);
                let keys = wb.keymap.label(CommandId::ShowGuide).unwrap_or("F1");
                let guide = ui.add(
                    Button::new(
                        RichText::new(format!(
                            "{}  {}",
                            icons::BOOK,
                            fill(t.welcome_guide, &[&keys])
                        ))
                        .size(13.0)
                        .color(colors.accent),
                    )
                    .frame(false),
                );
                if guide
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    wb.queue.push(CommandId::ShowGuide);
                }
                ui.add_space(8.0);
                language_and_ai(wb, ui, t, colors);
            });
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_max_width(width);
                    start_tiles(wb, ui, t, colors, width);
                    ui.add_space(14.0);
                    if wb.tree.is_some() {
                        crate::health::welcome_card(wb, ui, t, colors);
                        ui.add_space(14.0);
                    }
                    if width > 620.0 {
                        ui.columns(2, |cols| {
                            closed_card(wb, &mut cols[0], t, colors);
                            recent_card(wb, &mut cols[0], t, colors);
                            themes_card(wb, &mut cols[1], t, colors);
                            cols[1].add_space(12.0);
                            tips(wb, &mut cols[1], t, colors);
                        });
                    } else {
                        closed_card(wb, ui, t, colors);
                        recent_card(wb, ui, t, colors);
                        ui.add_space(12.0);
                        themes_card(wb, ui, t, colors);
                        ui.add_space(12.0);
                        tips(wb, ui, t, colors);
                    }
                    ui.add_space(14.0);
                    ui.vertical_centered(|ui| {
                        let text = format!("{} {}", vyron_core::NAME, vyron_core::VERSION);
                        ui.label(RichText::new(text).size(11.0).color(colors.text_muted));
                    });
                });
            });
            ui.add_space(24.0);
        });
}

/// The language of the interface and the model that helps everywhere, at
/// first sight: one click to change either.
fn language_and_ai(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let current = wb.settings.locale();
    let entry = vyron_ai::find(&wb.settings.ai.provider);
    let mut ai = fill(t.wl_ai, &[&crate::ai::provider_name(entry, t)]);
    if entry.free {
        ai = format!("{ai} · {}", t.ai_free);
    }
    let ai = format!("{}  {ai}", icons::SPARKLE);
    let width = |ui: &Ui, s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), strong(11.5), colors.text)
            .size()
            .x
    };
    let total: f32 = Locale::ALL
        .iter()
        .map(|l| width(ui, l.native_name()) + 26.0)
        .sum::<f32>()
        + width(ui, &ai)
        + 60.0;
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(icons::GLOBE).color(colors.text_muted))
            .on_hover_text(t.interface_language);
        for l in Locale::ALL {
            if filter_chip(ui, l.native_name(), l == current, colors) && l != current {
                wb.change_settings(|s| s.appearance.locale = Some(l));
            }
        }
        ui.add_space(14.0);
        let r = ui
            .add(Button::new(RichText::new(ai).size(11.5).color(colors.accent)).corner_radius(11.0))
            .on_hover_text(t.wl_ai_hint)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            open_assistant_settings(wb);
        }
    });
}

/// The first steps, as large tiles: new file, open a folder, find anything.
fn start_tiles(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette, width: f32) {
    let tiles = [
        (CommandId::NewFile, icons::NEW_FILE, colors.accent),
        (CommandId::OpenFolder, icons::FOLDER_OPENED, colors.success),
        (CommandId::OpenFile, icons::FILES, colors.info),
        (CommandId::CommandPalette, icons::SEARCH, colors.warning),
    ];
    let columns = if width > 700.0 {
        4
    } else if width > 380.0 {
        2
    } else {
        1
    };
    let gap = 10.0;
    let tile_w = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    for row in tiles.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(command, icon, tint) in row {
                let (rect, r) = ui.allocate_exact_size(vec2(tile_w, 92.0), Sense::click());
                let title = t.command(command);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
                let hovered = r.hovered();
                let painter = ui.painter();
                let fill = if hovered {
                    mix(colors.surface, tint, 0.08)
                } else {
                    colors.surface
                };
                painter.rect(
                    rect,
                    14.0,
                    fill,
                    Stroke::new(
                        1.0,
                        if hovered {
                            mix(colors.border, tint, 0.5)
                        } else {
                            mix(colors.border, colors.surface, 0.3)
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                let badge =
                    Rect::from_min_size(rect.left_top() + vec2(14.0, 14.0), vec2(30.0, 30.0));
                painter.rect_filled(badge, 9.0, tint.gamma_multiply(0.16));
                painter.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(16.0),
                    tint,
                );
                painter.text(
                    rect.left_top() + vec2(14.0, 54.0),
                    Align2::LEFT_TOP,
                    title,
                    strong(13.5),
                    colors.text,
                );
                if let Some(keys) = wb.keymap.label(command) {
                    painter.text(
                        rect.right_top() + vec2(-14.0, 22.0),
                        Align2::RIGHT_CENTER,
                        keys,
                        FontId::proportional(11.0),
                        colors.text_muted,
                    );
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    wb.queue.push(command);
                }
            }
        });
        ui.add_space(gap);
    }
}

/// The recent folders.
fn recent_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_recent, colors);
        ui.add_space(6.0);
        recent_list(wb, ui, t, colors);
    });
}

/// The tabs closed, when there are some: the last ones, to open one again
/// where it was, all of them, or to forget them.
fn closed_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let closed: Vec<PathBuf> = wb
        .closed_tabs()
        .into_iter()
        .map(|c| c.path.clone())
        .collect();
    if closed.is_empty() {
        return;
    }
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            section_title(ui, t.welcome_closed, colors);
            ui.label(
                RichText::new(closed.len().to_string())
                    .size(11.0)
                    .color(colors.text_muted),
            );
        });
        ui.add_space(6.0);
        for path in closed.iter().take(6) {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parent = path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            let painter = ui.painter();
            if r.hovered() {
                painter.rect_filled(rect, 8.0, mix(colors.surface, colors.text, 0.05));
            }
            painter.text(
                rect.left_center() + vec2(12.0, 0.0),
                Align2::LEFT_CENTER,
                icons::HISTORY,
                FontId::proportional(14.0),
                colors.info,
            );
            let name_w = painter
                .text(
                    rect.left_center() + vec2(36.0, 0.0),
                    Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(13.0),
                    colors.text,
                )
                .width();
            let clip = Rect::from_min_max(
                rect.left_top() + vec2(36.0, 0.0),
                rect.right_bottom() - vec2(6.0, 0.0),
            );
            painter.with_clip_rect(clip).text(
                rect.left_center() + vec2(46.0 + name_w, 0.0),
                Align2::LEFT_CENTER,
                &parent,
                FontId::proportional(11.0),
                colors.text_muted,
            );
            let r = r
                .on_hover_text(path.display().to_string())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                wb.reopen_closed_file(path);
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let all = CommandId::ReopenAllClosedTabs;
            let mut button = ui.button(format!("{}  {}", icons::HISTORY, t.command(all)));
            if let Some(keys) = wb.keymap.label(all) {
                button = button.on_hover_text(keys);
            }
            if button.clicked() {
                wb.queue.push(all);
            }
            if ui
                .button(t.closed_forget)
                .on_hover_text(t.command(CommandId::ForgetClosedTabs))
                .clicked()
            {
                wb.queue.push(CommandId::ForgetClosedTabs);
            }
        });
    });
    ui.add_space(12.0);
}

/// The themes, to choose one at first sight.
fn themes_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.theme, colors);
        ui.add_space(6.0);
        // Many themes: a filter by kind, and a list that scrolls.
        let id = Id::unique("vyron-theme-filter");
        let mut filter: u8 = ui.data(|d| d.get_temp(id)).unwrap_or(0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            for (i, label) in [t.themes_all, t.themes_dark, t.themes_light]
                .into_iter()
                .enumerate()
            {
                if filter_chip(ui, label, filter == i as u8, colors) {
                    filter = i as u8;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(id, filter));
        ui.add_space(8.0);
        let current = wb.settings.appearance.theme.clone();
        let themes: Vec<_> = wb
            .themes
            .all()
            .iter()
            .filter(|th| match filter {
                1 => th.kind == vyron_settings::ThemeKind::Dark,
                2 => th.kind == vyron_settings::ThemeKind::Light,
                _ => true,
            })
            .cloned()
            .collect();
        let mut chosen = None;
        ScrollArea::vertical()
            .id_salt("vyron-theme-tiles")
            .max_height(206.0)
            .min_scrolled_height(206.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                // As many tiles a row as fit, stretched to fill it.
                let width = ui.available_width();
                let per_row = (((width + 8.0) / 96.0).floor() as usize).max(1);
                let tile = (width - 8.0 * (per_row - 1) as f32) / per_row as f32;
                for row in themes.chunks(per_row) {
                    ui.horizontal(|ui| {
                        for theme in row {
                            let p = Palette::of(theme);
                            let selected = theme.name == current;
                            let name = theme.name.trim_start_matches("VYRON ").to_owned();
                            let (rect, r) =
                                ui.allocate_exact_size(vec2(tile, 58.0), Sense::click());
                            r.widget_info(|| {
                                WidgetInfo::selected(Role::Button, true, selected, &theme.name)
                            });
                            let painter = ui.painter();
                            painter.rect(
                                rect,
                                10.0,
                                p.background,
                                Stroke::new(
                                    if selected { 2.0 } else { 1.0 },
                                    if selected {
                                        colors.accent
                                    } else if r.hovered() {
                                        mix(colors.border, colors.accent, 0.5)
                                    } else {
                                        colors.border
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            // Three strokes of code, in the colors of the theme.
                            let left = rect.left() + 10.0;
                            for (i, (kind, w)) in [
                                (crate::highlight::Kind::Keyword, 18.0),
                                (crate::highlight::Kind::Function, 30.0),
                                (crate::highlight::Kind::String, 22.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let y = rect.top() + 11.0 + i as f32 * 7.0;
                                let x = left + (i as f32) * 6.0;
                                painter.rect_filled(
                                    Rect::from_min_size(pos2(x, y), vec2(w, 3.5)),
                                    2.0,
                                    p.syntax(kind),
                                );
                            }
                            painter.text(
                                pos2(left, rect.bottom() - 10.0),
                                Align2::LEFT_BOTTOM,
                                &name,
                                strong(11.5),
                                p.text,
                            );
                            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                chosen = Some(theme.name.clone());
                            }
                        }
                    });
                }
            });
        if let Some(name) = chosen {
            wb.change_settings(|s| s.appearance.theme = name);
        }
    });
}

/// A small rounded choice, as in a filter; true when clicked.
fn filter_chip(ui: &mut Ui, label: &str, selected: bool, colors: &Palette) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        strong(11.5),
        if selected {
            colors.accent_text
        } else {
            colors.text_muted
        },
    );
    let size = vec2(galley.size().x + 20.0, 22.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    let fill = if selected {
        colors.accent
    } else if r.hovered() {
        colors.surface_alt
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected { fill } else { colors.border };
    ui.painter().rect(
        rect,
        11.0,
        fill,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, colors.text);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Three tips for a first time.
fn tips(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let all = crate::guide::tips(t);
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_tips, colors);
        ui.add_space(6.0);
        for k in 0..3 {
            let tip = all[(wb.tip + k) % all.len()];
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::LIGHTBULB).color(colors.warning));
                ui.add(
                    egui::Label::new(RichText::new(tip).size(12.5).color(colors.text_muted)).wrap(),
                );
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .button(format!("{}  {}", icons::BOOK, t.guide_open))
                .on_hover_text(wb.keymap.label(CommandId::ShowGuide).unwrap_or_default())
                .clicked()
            {
                wb.queue.push(CommandId::ShowGuide);
            }
            if ui.button(t.guide_more_tips).clicked() {
                wb.tip = (wb.tip + 3) % all.len();
            }
        });
    });
}

// ── Focus mode and comfort ─────────────────────────────────────────────

/// Focus mode: the code alone, in a column at the middle of the screen.
fn focus_view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::CentralPanel::default()
        .frame(Frame::new().fill(colors.background))
        .show(ui, |ui| {
            let full = ui.max_rect();
            let width = full.width().min(980.0);
            let column = Rect::from_min_max(
                pos2(full.center().x - width / 2.0, full.top() + 40.0),
                pos2(full.center().x + width / 2.0, full.bottom() - 16.0),
            );
            // The name of the file, quietly, and the way out.
            let title = wb
                .active_document()
                .map(|d| format!("{}{}", if d.is_dirty() { "● " } else { "" }, d.title()))
                .unwrap_or_default();
            ui.painter().text(
                pos2(full.center().x, full.top() + 20.0),
                Align2::CENTER_CENTER,
                &title,
                FontId::proportional(12.5),
                colors.text_muted,
            );
            let exit = Rect::from_min_size(full.right_top() + vec2(-44.0, 6.0), vec2(30.0, 30.0));
            let mut exit_ui = ui.new_child(egui::UiBuilder::new().max_rect(exit));
            let label = match wb.keymap.label(CommandId::ToggleFocus) {
                Some(keys) => format!("{}  ({keys})", t.focus_exit),
                None => t.focus_exit.to_owned(),
            };
            if icon_button(
                &mut exit_ui,
                icons::SCREEN_NORMAL,
                &label,
                30.0,
                false,
                colors,
            )
            .clicked()
            {
                wb.queue.push(CommandId::ToggleFocus);
            }
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(column));
            if wb.active.is_some() {
                active_editor(wb, &mut inner, t, colors);
            } else {
                inner.vertical_centered(|ui| {
                    ui.add_space(column.height() * 0.3);
                    let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                    crate::logo::paint(ui.painter(), r, true);
                    ui.add_space(12.0);
                    ui.label(RichText::new(t.tip_focus).color(colors.text_muted));
                });
            }
        });
}

/// The suggestion of a break, the break itself, and its end.
fn comfort(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if let Some(until) = wb.comfort.pause_until {
        pause_screen(wb, ctx, t, colors, until);
        return;
    }
    if !wb.comfort.ask {
        return;
    }
    let minutes = wb.comfort.minutes(wb.now);
    egui::Area::new(Id::unique("vyron-break"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -40.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.accent, 0.4)))
                .corner_radius(14)
                .inner_margin(Margin::same(16))
                .shadow(egui::Shadow {
                    offset: [0, 10],
                    blur: 30,
                    spread: 0,
                    color: Color32::from_black_alpha(90),
                })
                .show(ui, |ui| {
                    ui.set_width(320.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icons::COFFEE).size(22.0).color(colors.accent));
                        ui.label(
                            RichText::new(t.break_title)
                                .font(strong(15.0))
                                .color(colors.text),
                        );
                    });
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(fill(t.break_text, &[&minutes]))
                                .size(12.5)
                                .color(colors.text_muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let start =
                            Button::new(RichText::new(t.break_start).color(colors.accent_text))
                                .fill(colors.accent)
                                .corner_radius(9.0)
                                .min_size(vec2(0.0, 30.0));
                        if ui.add(start).clicked() {
                            wb.queue.push(CommandId::TakeBreak);
                        }
                        let later = Button::new(t.break_later)
                            .corner_radius(9.0)
                            .min_size(vec2(0.0, 30.0));
                        if ui.add(later).clicked() {
                            wb.snooze_break();
                        }
                    });
                });
        });
}

/// The break: the screen goes quiet, a light breathes slowly, the time left
/// counts down.
fn pause_screen(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
    until: f64,
) {
    let left = (until - wb.now).max(0.0);
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("vyron-pause"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, colors.base.gamma_multiply(0.97));
            let center = rect.center() - vec2(0.0, 60.0);
            // Breathing: in for four seconds, out for four.
            let phase = ((wb.now % 8.0) / 8.0) as f32;
            let breath = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
            let radius = 46.0 + 26.0 * breath;
            for (k, a) in [(1.6, 10u8), (1.3, 18), (1.0, 40)] {
                painter.circle_filled(
                    center,
                    radius * k,
                    Color32::from_rgba_unmultiplied(
                        colors.accent.r(),
                        colors.accent.g(),
                        colors.accent.b(),
                        a,
                    ),
                );
            }
            painter.text(
                center,
                Align2::CENTER_CENTER,
                icons::COFFEE,
                FontId::proportional(30.0),
                colors.text,
            );
            let secs = left.ceil() as u32;
            let time = format!("{}:{:02}", secs / 60, secs % 60);
            painter.text(
                center + vec2(0.0, 118.0),
                Align2::CENTER_CENTER,
                fill(t.break_running, &[&time]),
                strong(26.0),
                colors.text,
            );
            painter.text(
                center + vec2(0.0, 152.0),
                Align2::CENTER_CENTER,
                t.eye_rest,
                FontId::proportional(14.0),
                colors.text_muted,
            );
            let button = Rect::from_center_size(center + vec2(0.0, 200.0), vec2(150.0, 34.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(button).layout(
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
            ));
            let resume =
                Button::new(RichText::new(t.break_resume).color(colors.text)).corner_radius(10.0);
            if child.add(resume).clicked() {
                wb.end_break();
            }
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(40));
}

use vyron_filesystem::tasks::Task;

// ── Command palette ────────────────────────────────────────────────────

/// The menu a command belongs to, shown before its name.
fn category_of(command: CommandId, t: &'static Strings) -> &'static str {
    match command.id().split('.').next().unwrap_or_default() {
        "file" => t.menu_file,
        "edit" => t.menu_edit,
        "view" => t.menu_view,
        "explorer" => t.explorer,
        "go" => t.menu_go,
        "search" => t.search,
        "terminal" => t.terminal,
        "tasks" => t.tasks,
        "extensions" => t.extensions,
        _ => vyron_core::NAME,
    }
}

/// What a line of the palette leads to.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    Command(CommandId),
    File(PathBuf),
    Line(usize, usize),
    Task(usize),
    Symbol(usize),
    ProjectSymbol(usize),
    Action(usize),
    Branch(usize),
    NewBranch(String),
    /// Put the changes aside under a name, the new files too or not.
    Stash(String, bool),
    /// Apply changes put aside again, and take them off the list.
    StashPop(usize),
    /// A copy of the history, to paste.
    Clip(usize),
    ClearClipboard,
    /// A folder opened before.
    Folder(PathBuf),
    /// Forget the recent folders and files.
    ForgetRecent,
    /// A tab closed, to open again where it was.
    Closed(PathBuf),
    /// An encoding: to read the file again in, or (true) to save it in.
    Encoding(vyron_filesystem::Encoding, bool),
    /// Line endings for the file.
    LineEnding(vyron_filesystem::LineEnding),
    /// A way to encode the selection in.
    EncodeAs(vyron_insight::decoder::Step),
    /// A value to write at each caret.
    InsertValue(crate::insert_value::Value),
    /// A command of an extension: the extension, the command.
    Extension(String, String),
}

/// A line of the palette.
struct Item {
    /// Before the name, in a quieter color: "File:".
    category: String,
    name: String,
    /// After the name, quieter: the folder of a file.
    detail: String,
    keys: Option<String>,
    choice: Choice,
}

/// The lines of the palette, for its mode and its query.
fn palette_items(
    wb: &mut Workbench,
    state: &mut PaletteState,
    t: &'static Strings,
) -> (Vec<Item>, Option<String>) {
    match state.mode {
        Mode::Commands => {
            // The commands of VYRON and those of the extensions, together,
            // the latter found by the name of their extension too.
            let added = wb.extensions.commands(wb.settings.locale());
            let mut all: Vec<(
                String,
                Option<&crate::extensions::ExtCommand>,
                Option<CommandId>,
            )> = CommandId::ALL
                .iter()
                .filter(|c| wb.settings.layout.security_tools || !c.is_security())
                .map(|c| (t.command(*c).to_owned(), None, Some(*c)))
                .collect();
            // Nothing typed: the commands chosen lately come first.
            let used = if state.query.trim().is_empty() {
                wb.used_commands()
            } else {
                Vec::new()
            };
            let rank = |c: &Option<CommandId>| {
                c.and_then(|c| used.iter().position(|u| *u == c))
                    .unwrap_or(usize::MAX)
            };
            all.sort_by_key(|(_, _, c)| rank(c));
            all.extend(
                added
                    .iter()
                    .map(|c| (format!("{}: {}", c.name, c.title), Some(c), None)),
            );
            let items = filter(&state.query, &all, |(title, _, _)| title.as_str())
                .into_iter()
                .filter_map(|(_, ext, command)| match (ext, command) {
                    (Some(c), _) => Some(Item {
                        category: format!("{}:", c.name),
                        name: c.title.clone(),
                        detail: String::new(),
                        keys: None,
                        choice: Choice::Extension(c.extension.clone(), c.command.clone()),
                    }),
                    (None, &None) => None,
                    (None, &Some(c)) => Some(Item {
                        category: format!("{}:", category_of(c, t)),
                        name: t.command(c).to_owned(),
                        detail: if used.contains(&c) {
                            t.recently_used.to_owned()
                        } else {
                            String::new()
                        },
                        keys: wb.keymap.label(c).map(str::to_owned),
                        choice: Choice::Command(c),
                    }),
                })
                .collect();
            (items, None)
        }
        Mode::Line => {
            let lines = wb
                .active_document()
                .map_or(1, |d| d.buffer.rope().len_lines());
            let Some((line, column)) = crate::palette::parse_line(&state.query) else {
                return (Vec::new(), Some(fill(t.line_hint, &[&lines])));
            };
            let line = line.min(lines);
            let item = Item {
                category: String::new(),
                name: fill(t.go_to_line, &[&line]),
                detail: column.map(|c| format!(":{c}")).unwrap_or_default(),
                keys: None,
                choice: Choice::Line(line - 1, column.map_or(0, |c| c - 1)),
            };
            (vec![item], None)
        }
        Mode::Tasks => {
            let list = &wb.tasks.list;
            let titles: Vec<(usize, String)> = list.iter().map(Task::title).enumerate().collect();
            let items = filter(&state.query, &titles, |(_, title)| title.as_str())
                .into_iter()
                .map(|&(i, _)| Item {
                    category: format!("{}:", list[i].source.label().unwrap_or(t.tasks_yours)),
                    name: list[i].name.clone(),
                    detail: list[i].command.clone(),
                    keys: None,
                    choice: Choice::Task(i),
                })
                .collect();
            (items, None)
        }
        Mode::Symbols => {
            let doc = wb.active_document().map(|d| d.id);
            let Some(symbols) = wb.lsp.symbols.as_ref().filter(|s| Some(s.doc) == doc) else {
                return (Vec::new(), None);
            };
            let Some(list) = &symbols.list else {
                return (Vec::new(), Some(t.symbols_loading.to_owned()));
            };
            if list.is_empty() {
                return (Vec::new(), Some(t.symbols_none.to_owned()));
            }
            // In the order of the file, indented, until something is typed.
            let tree = state.query.trim().is_empty();
            let indexed: Vec<_> = list.iter().enumerate().collect();
            let items = filter(&state.query, &indexed, |(_, s)| s.name.as_str())
                .into_iter()
                .map(|&(i, s)| {
                    let kind = (s.kind as usize)
                        .checked_sub(1)
                        .and_then(|k| t.symbol_kinds.get(k))
                        .copied()
                        .unwrap_or_default();
                    let indent = if tree {
                        "    ".repeat(s.depth)
                    } else {
                        String::new()
                    };
                    let mut detail = format!(":{}", s.at.line + 1);
                    if !tree && !s.container.is_empty() {
                        detail = format!("{}  {detail}", s.container);
                    }
                    Item {
                        category: if kind.is_empty() {
                            String::new()
                        } else {
                            format!("{indent}{kind}:")
                        },
                        name: s.name.clone(),
                        detail,
                        keys: None,
                        choice: Choice::Symbol(i),
                    }
                })
                .collect();
            (items, None)
        }
        Mode::ProjectSymbols => {
            let query = state.query.trim().to_owned();
            wb.lsp_project_symbols_ask(&query);
            let Some(p) = &wb.lsp.project_symbols else {
                return (Vec::new(), None);
            };
            if query.is_empty() && p.list.is_empty() {
                return (Vec::new(), Some(t.project_symbols_type.to_owned()));
            }
            if p.answered.is_none() {
                return (Vec::new(), Some(t.symbols_loading.to_owned()));
            }
            if p.list.is_empty() {
                return (Vec::new(), Some(t.project_symbols_none.to_owned()));
            }
            let root = wb.tree().map(|t| t.root().to_path_buf());
            let items = p
                .list
                .iter()
                .enumerate()
                .take(200)
                .map(|(i, s)| {
                    let kind = (s.kind as usize)
                        .checked_sub(1)
                        .and_then(|k| t.symbol_kinds.get(k))
                        .copied()
                        .unwrap_or_default();
                    let file = root
                        .as_deref()
                        .and_then(|r| s.path.strip_prefix(r).ok())
                        .unwrap_or(&s.path)
                        .to_string_lossy()
                        .into_owned();
                    let mut detail = format!("{file}:{}", s.at.line + 1);
                    if !s.container.is_empty() {
                        detail = format!("{}  {detail}", s.container);
                    }
                    Item {
                        category: if kind.is_empty() {
                            String::new()
                        } else {
                            format!("{kind}:")
                        },
                        name: s.name.clone(),
                        detail,
                        keys: None,
                        choice: Choice::ProjectSymbol(i),
                    }
                })
                .collect();
            (items, None)
        }
        Mode::Actions => {
            let doc = wb.active_document().map(|d| d.id);
            let Some(actions) = wb.lsp.actions.as_ref().filter(|a| Some(a.doc) == doc) else {
                return (Vec::new(), None);
            };
            let Some(list) = &actions.list else {
                return (Vec::new(), Some(t.actions_loading.to_owned()));
            };
            if list.is_empty() {
                return (Vec::new(), Some(t.actions_none.to_owned()));
            }
            let indexed: Vec<_> = list.iter().enumerate().collect();
            let items = filter(&state.query, &indexed, |(_, a)| a.title.as_str())
                .into_iter()
                .map(|&(i, a)| {
                    let family = a.kind.split('.').next().unwrap_or_default();
                    let kind = match family {
                        "quickfix" => t.action_kinds[0],
                        "refactor" => t.action_kinds[1],
                        "source" => t.action_kinds[2],
                        _ => t.action_kinds[3],
                    };
                    Item {
                        category: format!("{kind}:"),
                        name: a.title.clone(),
                        detail: if a.preferred {
                            "★".into()
                        } else {
                            String::new()
                        },
                        keys: None,
                        choice: Choice::Action(i),
                    }
                })
                .collect();
            (items, None)
        }
        Mode::Branches => {
            let list = &wb.git.branches;
            let indexed: Vec<_> = list.iter().enumerate().collect();
            let mut items: Vec<Item> = filter(&state.query, &indexed, |(_, b)| b.name.as_str())
                .into_iter()
                .map(|&(i, b)| Item {
                    category: format!("{}:", t.branch_kinds[usize::from(b.remote)]),
                    name: b.name.clone(),
                    detail: if b.current {
                        t.branch_current.to_owned()
                    } else {
                        b.upstream.clone().unwrap_or_default()
                    },
                    keys: None,
                    choice: Choice::Branch(i),
                })
                .collect();
            // A name that is no branch yet: it can be made.
            let name = state.query.trim();
            if vyron_git::valid_branch_name(name) && !list.iter().any(|b| b.name == name) {
                items.push(Item {
                    category: "+".into(),
                    name: fill(t.branch_create_named, &[&name]),
                    detail: String::new(),
                    keys: None,
                    choice: Choice::NewBranch(name.to_owned()),
                });
            }
            (items, None)
        }
        Mode::EncodingAction => {
            let items = [CommandId::ReopenWithEncoding, CommandId::SaveWithEncoding]
                .into_iter()
                .map(|c| Item {
                    category: String::new(),
                    name: t.command(c).trim_end_matches('…').to_owned(),
                    detail: String::new(),
                    keys: None,
                    choice: Choice::Command(c),
                })
                .collect();
            (items, None)
        }
        Mode::ReopenEncoding | Mode::SaveEncoding => {
            let save = state.mode == Mode::SaveEncoding;
            let current = wb.active_document().map(|d| d.encoding);
            let guess = (!save).then_some(wb.encoding_guess).flatten();
            let all: Vec<(vyron_filesystem::Encoding, String)> = vyron_filesystem::Encoding::all()
                .into_iter()
                .map(|e| (e, e.to_string()))
                .collect();
            let mut items: Vec<Item> = filter(&state.query, &all, |(_, name)| name.as_str())
                .into_iter()
                .map(|(e, name)| {
                    let mut detail = crate::encodings::region(*e, t).to_owned();
                    if Some(*e) == current {
                        detail = format!("{detail} · {}", t.enc_current);
                    }
                    if Some(*e) == guess && guess != current {
                        detail = format!("{detail} · {}", t.enc_guessed);
                    }
                    Item {
                        category: String::new(),
                        name: name.clone(),
                        detail,
                        keys: None,
                        choice: Choice::Encoding(*e, save),
                    }
                })
                .collect();
            // The guess first, when it is not the encoding already used.
            if state.query.trim().is_empty()
                && let Some(g) = guess.filter(|g| Some(*g) != current)
                && let Some(at) = items
                    .iter()
                    .position(|i| i.choice == Choice::Encoding(g, false))
            {
                let item = items.remove(at);
                items.insert(0, item);
            }
            (items, None)
        }
        Mode::LineEnding => {
            let current = wb.active_document().map(|d| d.line_ending);
            let items = [
                vyron_filesystem::LineEnding::Lf,
                vyron_filesystem::LineEnding::Crlf,
            ]
            .into_iter()
            .map(|e| Item {
                category: String::new(),
                name: e.to_string(),
                detail: if Some(e) == current {
                    format!("{} · {}", crate::encodings::systems(e), t.enc_current)
                } else {
                    crate::encodings::systems(e).to_owned()
                },
                keys: None,
                choice: Choice::LineEnding(e),
            })
            .collect();
            (items, None)
        }
        Mode::InsertValue => {
            use crate::insert_value::Value;
            let now = crate::insert_value::now();
            let all: Vec<(Value, String)> = Value::ALL
                .into_iter()
                .map(|v| (v, v.name(t).to_owned()))
                .collect();
            let items = filter(&state.query, &all, |(_, name)| name.as_str())
                .into_iter()
                .map(|(v, name)| Item {
                    category: String::new(),
                    name: name.clone(),
                    detail: v.shown(&now),
                    keys: None,
                    choice: Choice::InsertValue(*v),
                })
                .collect();
            (items, None)
        }
        Mode::EncodeAs => {
            let all: Vec<(vyron_insight::decoder::Step, String)> =
                vyron_insight::decoder::Step::ALL
                    .into_iter()
                    .map(|s| (s, s.name().to_owned()))
                    .collect();
            let items = filter(&state.query, &all, |(_, name)| name.as_str())
                .into_iter()
                .map(|(step, name)| Item {
                    category: String::new(),
                    name: name.clone(),
                    detail: vyron_insight::decoder::encode(*step, "Nora <é>"),
                    keys: None,
                    choice: Choice::EncodeAs(*step),
                })
                .collect();
            (items, None)
        }
        Mode::Recent => {
            // The folders, then the files (those shown aside).
            let shown_now = wb.active_document().and_then(|d| d.path.clone());
            let folders = wb.recent_folders().to_vec();
            let files: Vec<PathBuf> = wb
                .recent_files()
                .iter()
                .filter(|f| Some(*f) != shown_now.as_ref())
                .cloned()
                .collect();
            if folders.is_empty() && files.is_empty() {
                return (Vec::new(), Some(t.no_recent.to_owned()));
            }
            let named = |path: &PathBuf, folder: bool| {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let parent = path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                (name, parent, path.clone(), folder)
            };
            let shown: Vec<(String, String, PathBuf, bool)> = folders
                .iter()
                .map(|f| named(f, true))
                .chain(files.iter().map(|f| named(f, false)))
                .collect();
            let mut items: Vec<Item> = filter(&state.query, &shown, |(name, ..)| name.as_str())
                .into_iter()
                .map(|(name, parent, path, folder)| Item {
                    category: if *folder {
                        format!("{}:", t.recent_folder)
                    } else {
                        format!("{}:", t.recent_file)
                    },
                    name: name.clone(),
                    detail: parent.clone(),
                    keys: None,
                    choice: if *folder {
                        Choice::Folder(path.clone())
                    } else {
                        Choice::File(path.clone())
                    },
                })
                .collect();
            if state.query.is_empty() {
                items.push(Item {
                    category: String::new(),
                    name: t.forget_recent.to_owned(),
                    detail: String::new(),
                    keys: None,
                    choice: Choice::ForgetRecent,
                });
            }
            (items, None)
        }
        Mode::Closed => {
            let tabs: Vec<(String, String, PathBuf)> = wb
                .closed_tabs()
                .into_iter()
                .map(|tab| {
                    let name = tab
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| tab.path.display().to_string());
                    let parent = tab
                        .path
                        .parent()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default();
                    (name, parent, tab.path.clone())
                })
                .collect();
            if tabs.is_empty() {
                return (Vec::new(), Some(t.no_closed.to_owned()));
            }
            let items = filter(&state.query, &tabs, |(name, ..)| name.as_str())
                .into_iter()
                .map(|(name, parent, path)| Item {
                    category: String::new(),
                    name: name.clone(),
                    detail: parent.clone(),
                    keys: None,
                    choice: Choice::Closed(path.clone()),
                })
                .collect();
            (items, None)
        }
        Mode::Clipboard => {
            if wb.clipboard.is_empty() {
                return (Vec::new(), Some(t.clipboard_empty.to_owned()));
            }
            let shown: Vec<(usize, String, usize)> = wb
                .clipboard
                .items()
                .enumerate()
                .map(|(i, text)| {
                    let (first, lines) = crate::clipboard::preview(text);
                    (i, first, lines)
                })
                .collect();
            let mut items: Vec<Item> = filter(&state.query, &shown, |(_, first, _)| first.as_str())
                .into_iter()
                .map(|(i, first, lines)| Item {
                    category: format!("{}", i + 1),
                    name: first.clone(),
                    detail: if *lines > 1 {
                        fill(t.clipboard_lines, &[lines])
                    } else {
                        String::new()
                    },
                    keys: None,
                    choice: Choice::Clip(*i),
                })
                .collect();
            if state.query.trim().is_empty() {
                items.push(Item {
                    category: "×".into(),
                    name: t.clipboard_clear.to_owned(),
                    detail: String::new(),
                    keys: None,
                    choice: Choice::ClearClipboard,
                });
            }
            (items, None)
        }
        Mode::Stash => {
            let name = state.query.trim();
            let what = if name.is_empty() {
                t.git_stash_unnamed.to_owned()
            } else {
                fill(t.git_stash_named, &[&name])
            };
            let items = [(t.git_stash_all, true), (t.git_stash_tracked, false)]
                .into_iter()
                .map(|(detail, untracked)| Item {
                    category: icons::ARCHIVE.into(),
                    name: what.clone(),
                    detail: detail.to_owned(),
                    keys: None,
                    choice: Choice::Stash(name.to_owned(), untracked),
                })
                .collect();
            (items, None)
        }
        Mode::Stashes => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            let list: Vec<(usize, &vyron_git::Stash)> = wb.git.stashes.iter().enumerate().collect();
            let items = filter(&state.query, &list, |(_, s)| s.message.as_str())
                .into_iter()
                .map(|&(i, s)| {
                    let mut detail = crate::git::ago(t, now - s.time);
                    if let Some(b) = &s.branch {
                        detail = format!("{b} · {detail}");
                    }
                    Item {
                        category: format!("{i}"),
                        name: s.message.clone(),
                        detail,
                        keys: None,
                        choice: Choice::StashPop(i),
                    }
                })
                .collect();
            (items, None)
        }
        Mode::NewBranch => {
            let name = state.query.trim();
            if name.is_empty() {
                return (Vec::new(), None);
            }
            if !vyron_git::valid_branch_name(name) {
                return (Vec::new(), Some(t.branch_bad_name.to_owned()));
            }
            let item = Item {
                category: "+".into(),
                name: fill(t.branch_create_named, &[&name]),
                detail: String::new(),
                keys: None,
                choice: Choice::NewBranch(name.to_owned()),
            };
            (vec![item], None)
        }
        Mode::Files | Mode::CompareWith => {
            let Some(root) = wb.tree.as_ref().map(|t| t.root().to_path_buf()) else {
                return (Vec::new(), Some(t.files_no_folder.to_owned()));
            };
            let Some(files) = wb.project_file_names() else {
                return (Vec::new(), Some(t.files_loading.to_owned()));
            };
            let fresh = state
                .found_files
                .as_ref()
                .is_some_and(|(q, n, _)| *q == state.query && *n == files.len());
            if !fresh {
                let best = if state.query.trim().is_empty() {
                    (0..files.len().min(crate::palette::MAX_SHOWN_FILES)).collect()
                } else {
                    crate::palette::best_files(&state.query, &files)
                };
                state.found_files = Some((state.query.clone(), files.len(), best));
            }
            let best = state
                .found_files
                .as_ref()
                .map(|f| f.2.clone())
                .unwrap_or_default();
            let items = best
                .into_iter()
                .filter_map(|i| files.get(i))
                .map(|rel| {
                    let (dir, name) = match rel.rfind('/') {
                        Some(k) => (rel[..k].to_owned(), rel[k + 1..].to_owned()),
                        None => (String::new(), rel.clone()),
                    };
                    Item {
                        category: String::new(),
                        name,
                        detail: dir,
                        keys: None,
                        choice: Choice::File(root.join(rel)),
                    }
                })
                .collect();
            (items, None)
        }
    }
}

fn palette(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(mut state) = wb.palette.take() else {
        return;
    };
    let (found, note) = palette_items(wb, &mut state, t);
    let (down, up, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    if down {
        state.selected = (state.selected + 1).min(found.len().saturating_sub(1));
    }
    if up {
        state.selected = state.selected.saturating_sub(1);
    }
    let hint = match state.mode {
        Mode::Commands => t.palette_hint,
        Mode::Files => t.files_hint,
        Mode::Line => t.command(CommandId::GoToLine),
        Mode::Tasks => t.tasks_hint,
        Mode::Symbols => t.symbols_hint,
        Mode::ProjectSymbols => t.project_symbols_hint,
        Mode::Actions => t.actions_hint,
        Mode::Branches => t.branches_hint,
        Mode::NewBranch => t.branch_new_hint,
        Mode::Stash => t.git_stash_hint,
        Mode::Stashes => t.git_stashes_hint,
        Mode::Clipboard => t.clipboard_hint,
        Mode::Recent => t.recent_hint,
        Mode::Closed => t.closed_hint,
        Mode::CompareWith => t.cmp_file_hint,
        Mode::EncodingAction => t.enc_action_hint,
        Mode::ReopenEncoding | Mode::SaveEncoding => t.enc_hint,
        Mode::LineEnding => t.eol_hint,
        Mode::EncodeAs => t.enc_as_hint,
        Mode::InsertValue => t.iv_hint,
    };
    let mut chosen = None;
    let mut keep = true;
    // The rest of the window steps back.
    egui::Area::new(Id::unique("vyron-palette-veil"))
        .order(Order::Middle)
        .fixed_pos(pos2(0.0, 0.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(70));
        });
    // A window of its own for each opening: the size of the last one (two
    // lines) is not kept for the next, longer list.
    egui::Area::new(Id::unique(("vyron-palette", state.opening)))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 64.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.2)))
                .corner_radius(14)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(620.0_f32.min(ctx.content_rect().width() - 40.0));
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(icons::SEARCH)
                                .size(16.0)
                                .color(colors.text_muted),
                        );
                        let before = state.query.clone();
                        let r = ui.add(
                            TextEdit::singleline(&mut state.query)
                                .hint_text(hint)
                                .font(FontId::proportional(15.5))
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(4, 8))
                                .id(Id::unique("vyron-palette-query")),
                        );
                        r.request_focus();
                        if state.query != before {
                            state.selected = 0;
                        }
                    });
                    let sep = ui.available_rect_before_wrap();
                    border_line(
                        ui,
                        pos2(sep.left() - 8.0, sep.top()),
                        pos2(sep.right() + 8.0, sep.top()),
                        colors,
                    );
                    ui.add_space(6.0);
                    if let Some(note) = &note {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(RichText::new(note).color(colors.text_muted));
                        });
                        ui.add_space(6.0);
                    } else if found.is_empty() {
                        let none = match state.mode {
                            Mode::Files | Mode::CompareWith => t.files_no_match,
                            _ => t.no_results,
                        };
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(RichText::new(none).color(colors.text_muted));
                        });
                        ui.add_space(6.0);
                    }
                    // A list of its own for each opening: the size of the
                    // last one (two lines) is not kept for the next. Its
                    // height follows the lines found: a list sized while the
                    // files were being listed would otherwise stay two lines
                    // high and scroll.
                    let tall = (found.len() as f32 * 33.0).min(380.0);
                    let list = ScrollArea::vertical()
                        .max_height(380.0)
                        .min_scrolled_height(tall)
                        .id_salt(("vyron-palette-list", state.opening));
                    list.show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        for (i, item) in found.iter().enumerate() {
                            let selected = i == state.selected;
                            let (rect, r) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 32.0),
                                Sense::click(),
                            );
                            r.widget_info(|| {
                                WidgetInfo::selected(Role::Button, true, selected, &item.name)
                            });
                            if selected && (up || down) {
                                r.scroll_to_me(None);
                            }
                            // Up to a thousand files: only the lines in view
                            // are drawn.
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let painter = ui.painter();
                            if selected {
                                painter.rect_filled(
                                    rect,
                                    8.0,
                                    mix(colors.surface, colors.accent, 0.2),
                                );
                                painter.rect_filled(
                                    Rect::from_min_size(
                                        rect.left_top() + vec2(0.0, 8.0),
                                        vec2(2.5, 16.0),
                                    ),
                                    1.5,
                                    colors.accent,
                                );
                            } else if r.hovered() {
                                painter.rect_filled(
                                    rect,
                                    8.0,
                                    mix(colors.surface, colors.text, 0.05),
                                );
                            }
                            let mut x = rect.left() + 14.0;
                            if let Choice::File(path) = &item.choice {
                                let lang = vyron_core::Language::from_path(path);
                                let badge = painter.layout_no_wrap(
                                    lang.badge().to_owned(),
                                    FontId::monospace(10.0),
                                    language_color(lang, colors),
                                );
                                painter.galley(
                                    pos2(x, rect.center().y - badge.size().y / 2.0),
                                    badge,
                                    colors.text_muted,
                                );
                                x += 30.0;
                            }
                            if !item.category.is_empty() {
                                let cat = painter.layout_no_wrap(
                                    item.category.clone(),
                                    FontId::proportional(13.0),
                                    colors.text_muted,
                                );
                                let w = cat.size().x;
                                painter.galley(
                                    pos2(x, rect.center().y - cat.size().y / 2.0),
                                    cat,
                                    colors.text_muted,
                                );
                                x += w + 6.0;
                            }
                            let name = painter.layout_no_wrap(
                                item.name.clone(),
                                FontId::proportional(13.5),
                                colors.text,
                            );
                            let w = name.size().x;
                            painter.galley(
                                pos2(x, rect.center().y - name.size().y / 2.0),
                                name,
                                colors.text,
                            );
                            x += w + 8.0;
                            if !item.detail.is_empty() {
                                let room = rect.right() - x - 12.0;
                                let detail = painter.layout(
                                    item.detail.clone(),
                                    FontId::proportional(12.0),
                                    colors.text_muted,
                                    room.max(10.0),
                                );
                                let row = detail.rows.first().map_or(0.0, |r| r.height());
                                let clip = Rect::from_min_max(
                                    pos2(x, rect.top()),
                                    pos2(rect.right() - 8.0, rect.bottom()),
                                );
                                painter.with_clip_rect(clip).galley(
                                    pos2(x, rect.center().y - row / 2.0),
                                    detail,
                                    colors.text_muted,
                                );
                            }
                            if let Some(label) = &item.keys {
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink2(vec2(10.0, 7.0)))
                                        .layout(Layout::right_to_left(Align::Center)),
                                );
                                child.spacing_mut().item_spacing.x = 3.0;
                                for cap in chrome::split_caps(label).into_iter().rev() {
                                    chrome::keycap(&mut child, &cap, colors);
                                }
                            }
                            if r.clicked() {
                                chosen = Some(item.choice.clone());
                            }
                        }
                    });
                });
        });
    // Enter while the server has not answered yet: the list is awaited, not
    // closed empty.
    let awaited = found.is_empty()
        && note
            .as_deref()
            .is_some_and(|n| [t.actions_loading, t.symbols_loading, t.files_loading].contains(&n));
    if enter && !awaited {
        chosen = chosen.or_else(|| found.get(state.selected).map(|i| i.choice.clone()));
        keep = false;
    }
    // The commands that put the keyboard elsewhere keep it there.
    let elsewhere = matches!(
        chosen,
        Some(Choice::Command(
            CommandId::AskAssistant | CommandId::AskAgent | CommandId::RenameTerminal
        ))
    );
    if let Some(choice) = chosen {
        keep = false;
        match choice {
            Choice::Command(command) => {
                if state.mode == Mode::Commands {
                    wb.remember_command(command);
                }
                wb.queue.push(command);
            }
            Choice::File(path) if state.mode == Mode::CompareWith => wb.compare_files(None, path),
            Choice::File(path) => wb.open_path(path),
            Choice::Line(line, column) => {
                if let Some(d) = wb.active_document_mut() {
                    let at = d.buffer.position_at(line, column);
                    d.buffer.set_caret(at, false);
                    d.view.scroll_to_caret = true;
                }
            }
            Choice::Symbol(i) => wb.lsp_go_to_symbol(i),
            Choice::ProjectSymbol(i) => wb.lsp_go_to_project_symbol(i),
            Choice::Action(i) => wb.lsp_run_action(i),
            Choice::Branch(i) => wb.git_switch(i),
            Choice::NewBranch(name) => wb.git_create_branch(name),
            Choice::Stash(name, untracked) => wb.git_stash_save(name, untracked),
            Choice::StashPop(i) => wb.git_stash_apply(i, true),
            Choice::Clip(i) => {
                if let Some(text) = wb.clipboard.take(i)
                    && let Some(d) = wb.active_document_mut()
                {
                    d.buffer.paste(&text);
                    d.view.scroll_to_caret = true;
                }
            }
            Choice::ClearClipboard => wb.clipboard.clear(),
            Choice::Folder(folder) => wb.open_folder(folder),
            Choice::ForgetRecent => wb.forget_recent(),
            Choice::Closed(path) => wb.reopen_closed_file(&path),
            Choice::Encoding(e, false) => wb.reopen_with_encoding(e),
            Choice::Encoding(e, true) => wb.save_with_encoding(e),
            Choice::LineEnding(e) => wb.set_line_ending(e),
            Choice::EncodeAs(step) => wb.encode_selection(step),
            Choice::InsertValue(v) => wb.insert_value(v),
            Choice::Extension(id, command) => wb.run_extension(&id, &command),
            Choice::Task(i) => {
                if let Some(task) = wb.tasks.list.get(i).cloned() {
                    wb.run_task(task);
                }
            }
        }
    }
    if keep && wb.palette.is_none() {
        wb.palette = Some(state);
    } else if !keep {
        wb.focus_editor = wb.active.is_some() && !elsewhere;
    }
}

// ── Settings ───────────────────────────────────────────────────────────

/// Lays out the rows of the settings, and filters them by the search.
struct Rows<'a> {
    search: String,
    category: Category,
    colors: &'a Palette,
    shown: usize,
}

impl Rows<'_> {
    fn visible(&self, category: Category, words: &[&str]) -> bool {
        if self.search.is_empty() {
            let key = words.last().copied().unwrap_or_default();
            return category == self.category
                || (self.category == Category::Common && COMMON.contains(&key));
        }
        words
            .iter()
            .any(|w| w.to_lowercase().contains(&self.search))
    }

    /// One setting: its title, what it does, its key, and its control on the right.
    fn row(
        &mut self,
        ui: &mut Ui,
        category: Category,
        title: &str,
        description: &str,
        key: &str,
        control: impl FnOnce(&mut Ui),
    ) {
        if !self.visible(category, &[title, description, key]) {
            return;
        }
        self.shown += 1;
        let colors = self.colors;
        Frame::new()
            .fill(mix(colors.surface, colors.surface_alt, 0.5))
            .stroke(Stroke::new(1.0, mix(colors.border, colors.surface, 0.4)))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let control_width = (ui.available_width() * 0.42).clamp(150.0, 300.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - control_width - 12.0).max(120.0));
                        ui.label(RichText::new(title).font(strong(13.5)).color(colors.text));
                        ui.add(
                            egui::Label::new(
                                RichText::new(description)
                                    .size(12.0)
                                    .color(colors.text_muted),
                            )
                            .wrap(),
                        );
                        ui.label(RichText::new(key).monospace().size(11.0).color(mix(
                            colors.text_muted,
                            colors.accent,
                            0.35,
                        )));
                    });
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.set_width(control_width);
                        control(ui);
                    });
                });
            });
        ui.add_space(6.0);
    }
}

fn preferences(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(mut prefs) = wb.preferences.take() else {
        return;
    };
    if prefs.base != wb.user {
        let (category, search) = (prefs.category, prefs.search.clone());
        prefs = Preferences::new(&wb.user);
        prefs.category = category;
        prefs.search = search;
    }
    let mut open = true;
    let mut open_file = false;
    let themes: Vec<String> = wb.themes.all().iter().map(|t| t.name.clone()).collect();
    let has_paths = wb.paths.is_some();
    let nvim_found = wb.nvim_program().map(|p| p.display().to_string());
    wb.key_entry_before(&prefs.draft.ai);
    let key = &mut wb.assistant.key;
    let screen = ctx.content_rect();
    let size = vec2(
        (screen.width() - 80.0).clamp(360.0, 960.0),
        (screen.height() - 150.0).clamp(260.0, 640.0),
    );
    egui::Window::new(t.settings_title)
        .id(Id::unique("vyron-preferences"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .fixed_size(size)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            Frame::window(&ctx.global_style())
                .fill(colors.surface)
                .inner_margin(Margin::same(10)),
        )
        .show(ctx, |ui| {
            let height = size.y;
            ui.horizontal_top(|ui| {
                // Left: search and the parts.
                Frame::new()
                    .fill(mix(colors.surface, colors.background, 0.5))
                    .corner_radius(10)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(196.0);
                        ui.set_min_height(height);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icons::SEARCH).color(colors.text_muted));
                                ui.add(
                                    TextEdit::singleline(&mut prefs.search)
                                        .hint_text(t.settings_search)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                            ui.add_space(10.0);
                            for category in Category::ALL {
                                let selected =
                                    prefs.search.is_empty() && prefs.category == category;
                                let (rect, r) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 32.0),
                                    Sense::click(),
                                );
                                let name = category.name(t);
                                r.widget_info(|| {
                                    WidgetInfo::selected(Role::Tab, true, selected, name)
                                });
                                let painter = ui.painter();
                                if selected {
                                    painter.rect_filled(
                                        rect,
                                        8.0,
                                        mix(colors.surface, colors.accent, 0.18),
                                    );
                                    painter.rect_filled(
                                        Rect::from_min_size(
                                            rect.left_top() + vec2(0.0, 8.0),
                                            vec2(2.5, 16.0),
                                        ),
                                        1.5,
                                        colors.accent,
                                    );
                                } else if r.hovered() {
                                    painter.rect_filled(
                                        rect,
                                        8.0,
                                        mix(colors.surface, colors.text, 0.05),
                                    );
                                }
                                painter.text(
                                    rect.left_center() + vec2(14.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    category.icon(),
                                    FontId::proportional(15.0),
                                    if selected {
                                        colors.accent
                                    } else {
                                        colors.text_muted
                                    },
                                );
                                painter.text(
                                    rect.left_center() + vec2(38.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    name,
                                    FontId::proportional(13.0),
                                    if selected {
                                        colors.text
                                    } else {
                                        mix(colors.text, colors.text_muted, 0.4)
                                    },
                                );
                                if r.clicked() {
                                    prefs.category = category;
                                    prefs.search.clear();
                                }
                            }
                        });
                    });
                // Right: the settings.
                ui.vertical(|ui| {
                    ui.set_min_height(height);
                    ui.set_max_height(height);
                    ScrollArea::vertical()
                        .id_salt("vyron-settings-rows")
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(18, 14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let search = prefs.search.trim().to_lowercase();
                                    if search.is_empty() {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(prefs.category.icon())
                                                    .size(20.0)
                                                    .color(colors.accent),
                                            );
                                            ui.label(
                                                RichText::new(prefs.category.name(t))
                                                    .font(strong(20.0))
                                                    .color(colors.text),
                                            );
                                        });
                                        ui.add_space(10.0);
                                    }
                                    let mut rows = Rows {
                                        search,
                                        category: prefs.category,
                                        colors,
                                        shown: 0,
                                    };
                                    settings_rows(
                                        ui,
                                        &mut rows,
                                        &mut prefs,
                                        key,
                                        t,
                                        &themes,
                                        nvim_found.as_deref(),
                                    );
                                    if rows.shown == 0 {
                                        ui.label(
                                            RichText::new(t.no_results).color(colors.text_muted),
                                        );
                                    }
                                    ui.add_space(12.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(t.settings_file_hint)
                                                .size(12.0)
                                                .color(colors.text_muted),
                                        );
                                        if has_paths
                                            && ui
                                                .button(format!(
                                                    "{}  {}",
                                                    icons::LINK,
                                                    t.open_settings_file
                                                ))
                                                .clicked()
                                        {
                                            open_file = true;
                                        }
                                    });
                                });
                        });
                });
            });
        });
    wb.key_entry_after(&prefs.draft.ai);
    if prefs.draft != prefs.base {
        let draft = prefs.draft.clone();
        wb.change_settings(|s| *s = draft);
        prefs.base = wb.user.clone();
        prefs.draft.clone_from(&wb.user);
    }
    if open_file {
        wb.queue.push(CommandId::OpenSettingsFile);
    }
    if open {
        wb.preferences = Some(prefs);
    }
}

/// Gives a control the name of its row, for screen readers.
fn named(response: egui::Response, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(egui::Role::ComboBox, true, name));
}

/// A switch, named for screen readers by the title of its row.
fn toggle(ui: &mut Ui, on: &mut bool, colors: &Palette, name: &str) {
    let value = *on;
    chrome::switch(ui, on, colors)
        .widget_info(|| WidgetInfo::selected(egui::Role::Switch, true, value, name));
}

fn settings_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    key: &mut crate::ai::KeyEntry,
    t: &'static Strings,
    themes: &[String],
    nvim_found: Option<&str>,
) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Appearance.
    rows.row(
        ui,
        C::Appearance,
        t.theme,
        t.d_theme,
        "appearance.theme",
        |ui| {
            named(
                egui::ComboBox::from_id_salt("vyron-theme")
                    .selected_text(d.appearance.theme.clone())
                    .show_ui(ui, |ui| {
                        for name in themes {
                            ui.selectable_value(&mut d.appearance.theme, name.clone(), name);
                        }
                    })
                    .response,
                t.theme,
            );
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.interface_language,
        t.d_locale,
        "appearance.locale",
        |ui| {
            let current = d
                .appearance
                .locale
                .map(Locale::native_name)
                .unwrap_or(t.system_language);
            named(
                egui::ComboBox::from_id_salt("vyron-locale")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.appearance.locale, None, t.system_language);
                        for l in Locale::ALL {
                            ui.selectable_value(&mut d.appearance.locale, Some(l), l.native_name());
                        }
                    })
                    .response,
                t.interface_language,
            );
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.ui_scale,
        t.d_ui_scale,
        "appearance.ui_scale",
        |ui| {
            ui.add(egui::Slider::new(&mut d.appearance.ui_scale, 0.5..=3.0).step_by(0.05));
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.font_size,
        t.d_font_size,
        "appearance.editor_font_size",
        |ui| {
            ui.add(egui::Slider::new(&mut d.appearance.editor_font_size, 8.0..=48.0).step_by(1.0));
        },
    );
    let typed = &mut prefs.editor_font;
    rows.row(
        ui,
        C::Appearance,
        t.l_editor_font,
        t.d_editor_font,
        "appearance.editor_font",
        |ui| {
            let field = ui.add(
                TextEdit::singleline(typed)
                    .hint_text("JetBrains Mono")
                    .desired_width(200.0),
            );
            if field.lost_focus() {
                d.appearance.editor_font = typed.trim().to_owned();
            }
        },
    );
    // Editor.
    rows.row(
        ui,
        C::Editor,
        t.tab_size,
        t.d_tab_size,
        "editor.tab_size",
        |ui| {
            ui.add(egui::DragValue::new(&mut d.editor.tab_size).range(1..=16));
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.insert_spaces,
        t.d_insert_spaces,
        "editor.insert_spaces",
        |ui| toggle(ui, &mut d.editor.insert_spaces, colors, t.insert_spaces),
    );
    rows.row(
        ui,
        C::Editor,
        t.detect_indentation,
        t.d_detect_indentation,
        "editor.detect_indentation",
        |ui| {
            toggle(
                ui,
                &mut d.editor.detect_indentation,
                colors,
                t.detect_indentation,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.line_numbers,
        t.d_line_numbers,
        "editor.line_numbers",
        |ui| toggle(ui, &mut d.editor.line_numbers, colors, t.line_numbers),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_relative_numbers,
        t.d_relative_numbers,
        "editor.relative_line_numbers",
        |ui| {
            toggle(
                ui,
                &mut d.editor.relative_line_numbers,
                colors,
                t.l_relative_numbers,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_line_height,
        t.d_line_height,
        "editor.line_height",
        |ui| {
            ui.add(egui::Slider::new(&mut d.editor.line_height, 1.0..=2.5).step_by(0.01));
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_surrounding_lines,
        t.d_surrounding_lines,
        "editor.cursor_surrounding_lines",
        |ui| {
            ui.add(egui::Slider::new(
                &mut d.editor.cursor_surrounding_lines,
                0..=20,
            ));
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.highlight_line,
        t.d_highlight,
        "editor.highlight_current_line",
        |ui| {
            toggle(
                ui,
                &mut d.editor.highlight_current_line,
                colors,
                t.highlight_line,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.cursor_blink,
        t.d_cursor_blink,
        "editor.cursor_blink",
        |ui| toggle(ui, &mut d.editor.cursor_blink, colors, t.cursor_blink),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_cursor_style,
        t.d_cursor_style,
        "editor.cursor_style",
        |ui| {
            use vyron_settings::CursorStyle;
            let styles = [
                (CursorStyle::Line, t.cursor_line),
                (CursorStyle::Block, t.cursor_block),
                (CursorStyle::Underline, t.cursor_underline),
            ];
            let name = |s: CursorStyle| {
                styles
                    .iter()
                    .find(|(x, _)| *x == s)
                    .map_or(t.cursor_line, |(_, n)| *n)
            };
            named(
                egui::ComboBox::from_id_salt("vyron-cursor-style")
                    .selected_text(name(d.editor.cursor_style))
                    .show_ui(ui, |ui| {
                        for (s, n) in styles {
                            ui.selectable_value(&mut d.editor.cursor_style, s, n);
                        }
                    })
                    .response,
                t.l_cursor_style,
            );
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.md_toolbar,
        t.d_md_toolbar,
        "editor.markdown_toolbar",
        |ui| toggle(ui, &mut d.editor.markdown_toolbar, colors, t.md_toolbar),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_minimap,
        t.d_minimap,
        "editor.minimap",
        |ui| toggle(ui, &mut d.editor.minimap, colors, t.l_minimap),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_guides,
        t.d_guides,
        "editor.indent_guides",
        |ui| toggle(ui, &mut d.editor.indent_guides, colors, t.l_guides),
    );
    let typed = &mut prefs.rulers;
    rows.row(
        ui,
        C::Editor,
        t.l_rulers,
        t.d_rulers,
        "editor.rulers",
        |ui| {
            if ui
                .add(
                    TextEdit::singleline(typed)
                        .hint_text("80, 100")
                        .desired_width(160.0),
                )
                .changed()
            {
                d.editor.rulers = parse_rulers(typed);
            }
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_smooth_caret,
        t.d_smooth_caret,
        "editor.smooth_caret",
        |ui| toggle(ui, &mut d.editor.smooth_caret, colors, t.l_smooth_caret),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_match_brackets,
        t.d_match_brackets,
        "editor.match_brackets",
        |ui| toggle(ui, &mut d.editor.match_brackets, colors, t.l_match_brackets),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_occurrences,
        t.d_occurrences,
        "editor.highlight_occurrences",
        |ui| {
            toggle(
                ui,
                &mut d.editor.highlight_occurrences,
                colors,
                t.l_occurrences,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_auto_close,
        t.d_auto_close,
        "editor.auto_close",
        |ui| toggle(ui, &mut d.editor.auto_close, colors, t.l_auto_close),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_indent_on_paste,
        t.d_indent_on_paste,
        "editor.indent_on_paste",
        |ui| {
            toggle(
                ui,
                &mut d.editor.indent_on_paste,
                colors,
                t.l_indent_on_paste,
            )
        },
    );
    rows.row(ui, C::Editor, t.l_emmet, t.d_emmet, "editor.emmet", |ui| {
        toggle(ui, &mut d.editor.emmet, colors, t.l_emmet)
    });
    rows.row(
        ui,
        C::Editor,
        t.l_snippets,
        t.d_snippets,
        "editor.snippets",
        |ui| toggle(ui, &mut d.editor.snippets, colors, t.l_snippets),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_inlay_hints,
        t.d_inlay_hints,
        "editor.inlay_hints",
        |ui| toggle(ui, &mut d.editor.inlay_hints, colors, t.l_inlay_hints),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_code_lens,
        t.d_code_lens,
        "editor.code_lens",
        |ui| toggle(ui, &mut d.editor.code_lens, colors, t.l_code_lens),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_semantic,
        t.d_semantic,
        "editor.semantic_highlighting",
        |ui| {
            toggle(
                ui,
                &mut d.editor.semantic_highlighting,
                colors,
                t.l_semantic,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_word_wrap,
        t.d_word_wrap,
        "editor.word_wrap",
        |ui| toggle(ui, &mut d.editor.word_wrap, colors, t.l_word_wrap),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_word_count,
        t.d_word_count,
        "editor.word_count",
        |ui| toggle(ui, &mut d.editor.word_count, colors, t.l_word_count),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_mouse_wheel_zoom,
        t.d_mouse_wheel_zoom,
        "editor.mouse_wheel_zoom",
        |ui| {
            toggle(
                ui,
                &mut d.editor.mouse_wheel_zoom,
                colors,
                t.l_mouse_wheel_zoom,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_render_whitespace,
        t.d_render_whitespace,
        "editor.render_whitespace",
        |ui| {
            toggle(
                ui,
                &mut d.editor.render_whitespace,
                colors,
                t.l_render_whitespace,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_color_swatches,
        t.d_color_swatches,
        "editor.color_swatches",
        |ui| toggle(ui, &mut d.editor.color_swatches, colors, t.l_color_swatches),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_inline_problems,
        t.d_inline_problems,
        "editor.inline_problems",
        |ui| {
            toggle(
                ui,
                &mut d.editor.inline_problems,
                colors,
                t.l_inline_problems,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_word_suggestions,
        t.d_word_suggestions,
        "editor.word_suggestions",
        |ui| {
            toggle(
                ui,
                &mut d.editor.word_suggestions,
                colors,
                t.l_word_suggestions,
            )
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_inline_blame,
        t.d_inline_blame,
        "editor.inline_blame",
        |ui| toggle(ui, &mut d.editor.inline_blame, colors, t.l_inline_blame),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_spell_check,
        t.d_spell_check,
        "editor.spell_check",
        |ui| toggle(ui, &mut d.editor.spell_check, colors, t.l_spell_check),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_spell_languages,
        t.d_spell_languages,
        "editor.spell_languages",
        |ui| {
            // Those in use, chosen or not: a change makes the choice.
            let used = crate::spell::languages(d);
            ui.horizontal(|ui| {
                for lang in vyron_insight::spell::Lang::ALL {
                    let mut on = used.contains(&lang);
                    if ui.checkbox(&mut on, lang.native_name()).changed() {
                        let mut chosen: Vec<String> =
                            used.iter().map(|l| l.code().to_owned()).collect();
                        chosen.retain(|c| c != lang.code());
                        if on {
                            chosen.push(lang.code().to_owned());
                        }
                        d.editor.spell_languages = chosen;
                    }
                }
            });
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.l_autocorrect,
        t.d_autocorrect,
        "editor.autocorrect",
        |ui| toggle(ui, &mut d.editor.autocorrect, colors, t.l_autocorrect),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_sticky_scroll,
        t.d_sticky_scroll,
        "editor.sticky_scroll",
        |ui| toggle(ui, &mut d.editor.sticky_scroll, colors, t.l_sticky_scroll),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_format_on_save,
        t.d_format_on_save,
        "editor.format_on_save",
        |ui| toggle(ui, &mut d.editor.format_on_save, colors, t.l_format_on_save),
    );
    // Files.
    rows.row(
        ui,
        C::Files,
        t.large_file_limit,
        t.d_large_file,
        "files.large_file_mb",
        |ui| {
            ui.add(
                egui::DragValue::new(&mut d.files.large_file_mb)
                    .range(1..=4096)
                    .suffix(" MB"),
            );
        },
    );
    rows.row(
        ui,
        C::Files,
        t.final_newline,
        t.d_final_newline,
        "files.insert_final_newline",
        |ui| {
            toggle(
                ui,
                &mut d.files.insert_final_newline,
                colors,
                t.final_newline,
            )
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_auto_save,
        t.d_auto_save,
        "files.auto_save",
        |ui| {
            use vyron_settings::AutoSave;
            let modes = [AutoSave::Off, AutoSave::AfterDelay, AutoSave::OnFocusChange];
            let name =
                |m: AutoSave| t.auto_save_modes[modes.iter().position(|x| *x == m).unwrap_or(0)];
            named(
                egui::ComboBox::from_id_salt("vyron-auto-save")
                    .selected_text(name(d.files.auto_save))
                    .show_ui(ui, |ui| {
                        for m in modes {
                            ui.selectable_value(&mut d.files.auto_save, m, name(m));
                        }
                    })
                    .response,
                t.l_auto_save,
            );
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_auto_save_delay,
        t.d_auto_save_delay,
        "files.auto_save_delay_ms",
        |ui| {
            ui.add(
                egui::DragValue::new(&mut d.files.auto_save_delay_ms)
                    .range(100..=60_000)
                    .speed(50)
                    .suffix(" ms"),
            );
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_local_history,
        t.d_local_history,
        "files.local_history",
        |ui| toggle(ui, &mut d.files.local_history, colors, t.l_local_history),
    );
    rows.row(
        ui,
        C::Files,
        t.l_restore_session,
        t.d_restore_session,
        "files.restore_session",
        |ui| {
            toggle(
                ui,
                &mut d.files.restore_session,
                colors,
                t.l_restore_session,
            )
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_hot_exit,
        t.d_hot_exit,
        "files.hot_exit",
        |ui| toggle(ui, &mut d.files.hot_exit, colors, t.l_hot_exit),
    );
    rows.row(
        ui,
        C::Files,
        t.trim_whitespace,
        t.d_trim,
        "files.trim_trailing_whitespace",
        |ui| {
            toggle(
                ui,
                &mut d.files.trim_trailing_whitespace,
                colors,
                t.trim_whitespace,
            )
        },
    );
    rows.row(
        ui,
        C::Files,
        t.l_editorconfig,
        t.d_editorconfig,
        "files.editorconfig",
        |ui| toggle(ui, &mut d.files.editorconfig, colors, t.l_editorconfig),
    );
    let read_only = &mut prefs.read_only;
    rows.row(
        ui,
        C::Files,
        t.l_read_only_files,
        t.d_read_only_files,
        "files.read_only",
        |ui| {
            if ui
                .add(
                    TextEdit::multiline(read_only)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("*.lock\ngenerated/**")
                        .code_editor(),
                )
                .changed()
            {
                d.files.read_only = read_only
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
        },
    );
    let exclude = &mut prefs.exclude;
    rows.row(
        ui,
        C::Files,
        t.excluded,
        t.d_exclude,
        "files.exclude",
        |ui| {
            if ui
                .add(
                    TextEdit::multiline(exclude)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .code_editor(),
                )
                .changed()
            {
                d.files.exclude = exclude
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
        },
    );
    // Explorer.
    rows.row(
        ui,
        C::Explorer,
        t.l_preview_tabs,
        t.d_preview_tabs,
        "explorer.preview_tabs",
        |ui| toggle(ui, &mut d.explorer.preview_tabs, colors, t.l_preview_tabs),
    );
    rows.row(
        ui,
        C::Explorer,
        t.l_tab_limit,
        t.d_tab_limit,
        "explorer.tab_limit",
        |ui| {
            ui.add(egui::Slider::new(&mut d.explorer.tab_limit, 0..=50));
        },
    );
    rows.row(
        ui,
        C::Explorer,
        t.l_compact_folders,
        t.d_compact_folders,
        "explorer.compact_folders",
        |ui| {
            toggle(
                ui,
                &mut d.explorer.compact_folders,
                colors,
                t.l_compact_folders,
            )
        },
    );
    let nest = &mut d.explorer.file_nesting;
    rows.row(
        ui,
        C::Explorer,
        t.l_nesting,
        t.d_nesting,
        "explorer.file_nesting.enabled",
        |ui| toggle(ui, &mut nest.enabled, colors, t.l_nesting),
    );
    rows.row(
        ui,
        C::Explorer,
        t.l_nesting_expand,
        t.d_nesting_expand,
        "explorer.file_nesting.expand",
        |ui| toggle(ui, &mut nest.expand, colors, t.l_nesting_expand),
    );
    if rows.visible(
        C::Explorer,
        &[t.l_patterns, t.d_patterns, "explorer.file_nesting.patterns"],
    ) {
        rows.shown += 1;
        let colors = rows.colors;
        Frame::new()
            .fill(mix(colors.surface, colors.surface_alt, 0.5))
            .stroke(Stroke::new(1.0, mix(colors.border, colors.surface, 0.4)))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(t.l_patterns)
                        .font(strong(13.5))
                        .color(colors.text),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(t.d_patterns)
                            .size(12.0)
                            .color(colors.text_muted),
                    )
                    .wrap(),
                );
                ui.label(
                    RichText::new("explorer.file_nesting.patterns")
                        .monospace()
                        .size(11.0)
                        .color(mix(colors.text_muted, colors.accent, 0.35)),
                );
                ui.add_space(6.0);
                let mut remove = None;
                let mut changed = false;
                let width = ui.available_width();
                for (i, (key, value)) in prefs.patterns.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(
                                TextEdit::singleline(key)
                                    .desired_width((width * 0.28).clamp(90.0, 200.0))
                                    .font(egui::TextStyle::Monospace),
                            )
                            .changed();
                        ui.label(RichText::new(icons::ARROW_RIGHT).color(colors.text_muted));
                        changed |= ui
                            .add(
                                TextEdit::singleline(value)
                                    .desired_width((ui.available_width() - 34.0).max(120.0))
                                    .font(egui::TextStyle::Monospace),
                            )
                            .changed();
                        if icon_button(ui, icons::CLOSE, t.clear, 22.0, false, colors).clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    prefs.patterns.remove(i);
                    changed = true;
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("{}  {}", icons::ADD, t.add_rule))
                        .clicked()
                    {
                        prefs
                            .patterns
                            .push(("*.ext".into(), "${capture}.other".into()));
                        changed = true;
                    }
                    if ui.button(format!("{}  {}", icons::SYNC, t.reset)).clicked() {
                        let defaults = vyron_settings::FileNesting::default().patterns;
                        prefs.patterns = defaults.into_iter().collect();
                        changed = true;
                    }
                });
                if changed {
                    prefs.draft.explorer.file_nesting.patterns = prefs
                        .patterns
                        .iter()
                        .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
                        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                        .collect();
                }
            });
        ui.add_space(6.0);
    }
    let d = &mut prefs.draft;
    // Terminal.
    rows.row(
        ui,
        C::Terminal,
        t.l_term_shell,
        t.d_term_shell,
        "terminal.shell",
        |ui| {
            ui.add(
                TextEdit::singleline(&mut d.terminal.shell)
                    .hint_text(t.term_system_shell)
                    .desired_width(220.0)
                    .font(egui::TextStyle::Monospace),
            );
            let shells = crate::terminal::installed_shells();
            let current = shells
                .iter()
                .find(|s| s.program == d.terminal.shell.trim())
                .map_or(t.term_system_shell, |s| s.name.as_str());
            let current = if d.terminal.shell.trim().is_empty() {
                t.term_system_shell
            } else {
                current
            };
            named(
                egui::ComboBox::from_id_salt("vyron-terminal-shell")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                d.terminal.shell.trim().is_empty(),
                                t.term_system_shell,
                            )
                            .clicked()
                        {
                            d.terminal.shell.clear();
                            d.terminal.args.clear();
                        }
                        for shell in shells {
                            let on = d.terminal.shell.trim() == shell.program;
                            if ui.selectable_label(on, &shell.name).clicked() {
                                d.terminal.shell = shell.program.clone();
                                d.terminal.args = shell.args.clone();
                            }
                        }
                    })
                    .response,
                t.l_term_shell,
            );
        },
    );
    rows.row(
        ui,
        C::Terminal,
        t.l_term_args,
        t.d_term_args,
        "terminal.args",
        |ui| {
            // The text as typed: spaces between arguments stay while typing.
            let id = Id::unique("vyron-terminal-args");
            let mut text = ui
                .data(|m| m.get_temp::<String>(id))
                .filter(|t| {
                    t.split_whitespace()
                        .eq(d.terminal.args.iter().map(String::as_str))
                })
                .unwrap_or_else(|| d.terminal.args.join(" "));
            let r = ui.add(
                TextEdit::singleline(&mut text)
                    .hint_text("-l")
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
            if r.changed() {
                d.terminal.args = text.split_whitespace().map(String::from).collect();
            }
            ui.data_mut(|m| m.insert_temp(id, text));
        },
    );
    rows.row(
        ui,
        C::Terminal,
        t.l_term_clipboard,
        t.d_term_clipboard,
        "terminal.clipboard_write",
        |ui| {
            use vyron_settings::ClipboardWrite;
            let modes = [
                ClipboardWrite::Ask,
                ClipboardWrite::Always,
                ClipboardWrite::Never,
            ];
            let name = |m: ClipboardWrite| {
                t.term_clipboard_modes[modes.iter().position(|x| *x == m).unwrap_or(0)]
            };
            named(
                egui::ComboBox::from_id_salt("vyron-terminal-clipboard")
                    .selected_text(name(d.terminal.clipboard_write))
                    .show_ui(ui, |ui| {
                        for m in modes {
                            ui.selectable_value(&mut d.terminal.clipboard_write, m, name(m));
                        }
                    })
                    .response,
                t.l_term_clipboard,
            );
        },
    );
    // Comfort.
    rows.row(
        ui,
        C::Comfort,
        t.l_break_every,
        t.d_break_every,
        "comfort.break_every",
        |ui| {
            ui.add(egui::Slider::new(&mut d.comfort.break_every, 0..=180).suffix(" min"));
        },
    );
    rows.row(
        ui,
        C::Comfort,
        t.l_break_length,
        t.d_break_length,
        "comfort.break_length",
        |ui| {
            ui.add(egui::Slider::new(&mut d.comfort.break_length, 1..=30).suffix(" min"));
        },
    );
    rows.row(
        ui,
        C::Comfort,
        t.l_eye_rest,
        t.d_eye_rest,
        "comfort.eye_rest",
        |ui| toggle(ui, &mut d.comfort.eye_rest, colors, t.l_eye_rest),
    );
    // Updates: looked for by default, nothing installed without a click.
    rows.row(
        ui,
        C::Updates,
        t.l_up_check,
        t.d_up_check,
        "updates.check",
        |ui| toggle(ui, &mut d.updates.check, colors, t.l_up_check),
    );
    rows.row(
        ui,
        C::Updates,
        t.l_up_channel,
        t.d_up_channel,
        "updates.channel",
        |ui| {
            use vyron_settings::UpdateChannel as U;
            let name = |c: U| t.up_channels[usize::from(c == U::Preview)];
            named(
                egui::ComboBox::from_id_salt("vyron-update-channel")
                    .selected_text(name(d.updates.channel))
                    .show_ui(ui, |ui| {
                        for c in [U::Stable, U::Preview] {
                            ui.selectable_value(&mut d.updates.channel, c, name(c));
                        }
                    })
                    .response,
                t.l_up_channel,
            );
        },
    );
    // Neovim: off unless asked.
    rows.row(
        ui,
        C::Neovim,
        t.l_nvim_enabled,
        t.d_nvim_enabled,
        "neovim.enabled",
        |ui| {
            ui.vertical(|ui| {
                toggle(ui, &mut d.neovim.enabled, colors, t.l_nvim_enabled);
                let found = match nvim_found {
                    Some(p) => fill(t.nvim_found, &[&p]),
                    None => t.nvim_missing.to_owned(),
                };
                ui.label(RichText::new(found).size(11.5).color(colors.text_muted));
            });
        },
    );
    for (label, help, key, value) in [
        (
            t.l_nvim_path,
            t.d_nvim_path,
            "neovim.path",
            &mut d.neovim.path,
        ),
        (
            t.l_nvim_appname,
            t.d_nvim_appname,
            "neovim.appname",
            &mut d.neovim.appname,
        ),
        (
            t.l_nvim_server,
            t.d_nvim_server,
            "neovim.server",
            &mut d.neovim.server,
        ),
    ] {
        rows.row(ui, C::Neovim, label, help, key, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .hint_text(label)
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
        });
    }
    rows.row(
        ui,
        C::Neovim,
        t.l_nvim_args,
        t.d_nvim_args,
        "neovim.args",
        |ui| {
            // The text as typed: spaces between arguments stay while typing.
            let id = Id::unique("vyron-nvim-args");
            let mut text = ui
                .data(|m| m.get_temp::<String>(id))
                .filter(|t| {
                    t.split_whitespace()
                        .eq(d.neovim.args.iter().map(String::as_str))
                })
                .unwrap_or_else(|| d.neovim.args.join(" "));
            let r = ui.add(
                TextEdit::singleline(&mut text)
                    .hint_text("--clean")
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
            if r.changed() {
                d.neovim.args = text.split_whitespace().map(String::from).collect();
            }
            ui.data_mut(|m| m.insert_temp(id, text));
        },
    );
    if cfg!(windows) {
        rows.row(
            ui,
            C::Neovim,
            t.l_nvim_wsl,
            t.d_nvim_wsl,
            "neovim.wsl",
            |ui| toggle(ui, &mut d.neovim.wsl, colors, t.l_nvim_wsl),
        );
    }
    rows.row(
        ui,
        C::Neovim,
        t.l_neovide,
        t.d_neovide,
        "neovim.neovide_compatible",
        |ui| {
            ui.vertical(|ui| {
                toggle(ui, &mut d.neovim.neovide_compatible, colors, t.l_neovide);
                ui.label(
                    RichText::new(t.nvim_variables)
                        .size(11.0)
                        .color(colors.text_muted),
                );
            });
        },
    );
    // Assistant.
    let provider = d.ai.provider.clone();
    let entry = vyron_ai::find(&provider);
    rows.row(
        ui,
        C::Assistant,
        t.l_ai_provider,
        t.d_ai_provider,
        "ai.provider",
        |ui| {
            named(
                egui::ComboBox::from_id_salt("vyron-ai-provider")
                    .selected_text(crate::ai::provider_name(entry, t))
                    .show_ui(ui, |ui| {
                        for e in vyron_ai::CATALOG {
                            let mut name = crate::ai::provider_name(e, t);
                            if e.free {
                                name = format!("{name} · {}", t.ai_free);
                            }
                            ui.selectable_value(&mut d.ai.provider, e.id.to_owned(), name);
                        }
                    })
                    .response,
                t.l_ai_provider,
            );
        },
    );
    rows.row(
        ui,
        C::Assistant,
        t.l_ai_level,
        t.d_ai_level,
        "ai.level",
        |ui| {
            let current = vyron_ai::Level::parse(&d.ai.level).unwrap_or_default();
            named(
                egui::ComboBox::from_id_salt("vyron-ai-level")
                    .selected_text(t.ai_levels[current.index()])
                    .show_ui(ui, |ui| {
                        for l in vyron_ai::Level::ALL {
                            ui.selectable_value(
                                &mut d.ai.level,
                                l.id().to_owned(),
                                t.ai_levels[l.index()],
                            )
                            .on_hover_text(t.ai_level_details[l.index()]);
                        }
                    })
                    .response,
                t.l_ai_level,
            );
        },
    );
    for (label, help, key, map, hint) in [
        (
            t.l_ai_model,
            t.d_ai_model,
            "ai.models",
            &mut d.ai.models,
            entry.models.first().copied().unwrap_or_default(),
        ),
        (
            t.l_ai_endpoint,
            t.d_ai_endpoint,
            "ai.addresses",
            &mut d.ai.addresses,
            entry.base,
        ),
    ] {
        rows.row(ui, C::Assistant, label, help, key, |ui| {
            let mut value = map.get(&provider).cloned().unwrap_or_default();
            let r = ui.add(
                TextEdit::singleline(&mut value)
                    .hint_text(hint)
                    .desired_width(300.0)
                    .font(egui::TextStyle::Monospace),
            );
            if r.changed() {
                if value.trim().is_empty() {
                    map.remove(&provider);
                } else {
                    map.insert(provider.clone(), value);
                }
            }
        });
    }
    rows.row(ui, C::Assistant, t.l_ai_key, t.d_ai_key, "ai.key", |ui| {
        ui.vertical(|ui| {
            if !entry.key_variable.is_empty() {
                ui.horizontal(|ui| {
                    let hint = if key.saved {
                        t.ai_key_saved
                    } else {
                        t.ai_key_paste
                    };
                    ui.add(
                        TextEdit::singleline(&mut key.input)
                            .password(true)
                            .hint_text(hint)
                            .desired_width(220.0)
                            .font(egui::TextStyle::Monospace),
                    )
                    .widget_info(|| {
                        WidgetInfo::labeled(egui::Role::PasswordInput, true, t.l_ai_key)
                    });
                    if key.saved && ui.button(t.ai_key_forget).clicked() {
                        key.forget = true;
                    }
                });
                if key.saved {
                    let (mark, text) = if key.in_keychain {
                        (icons::LOCK, t.ai_key_in_keychain)
                    } else {
                        (icons::FILE, t.ai_key_in_file)
                    };
                    // As wide as the field and its button: a long line
                    // wraps instead of running out of the card.
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(290.0);
                        ui.label(
                            RichText::new(mark)
                                .font(icon(11.0))
                                .color(colors.text_muted),
                        );
                        ui.label(RichText::new(text).size(11.0).color(colors.text_muted));
                    });
                }
                let set = std::env::var(entry.key_variable).is_ok_and(|k| !k.trim().is_empty());
                ui.horizontal(|ui| {
                    let (mark, color) = if key.saved || set {
                        (icons::CHECK, colors.success)
                    } else {
                        (icons::WARNING, colors.warning)
                    };
                    ui.label(RichText::new(mark).font(icon(12.0)).color(color));
                    ui.label(
                        RichText::new(entry.key_variable)
                            .monospace()
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                    if !entry.key_url.is_empty() {
                        ui.hyperlink_to(RichText::new(t.ai_get_key).size(12.0), entry.key_url);
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                let label = if entry.key_variable.is_empty() {
                    t.ai_test
                } else {
                    t.ai_key_save_test
                };
                if ui
                    .add_enabled(!key.testing(), egui::Button::new(label))
                    .clicked()
                {
                    key.save = true;
                }
                if key.testing() {
                    crate::spinner::spinner(ui);
                    ui.label(RichText::new(t.ai_key_testing).color(colors.text_muted));
                } else {
                    match &key.result {
                        Some(Ok(n)) => {
                            ui.label(
                                RichText::new(format!(
                                    "{}  {}",
                                    icons::CHECK,
                                    fill(t.ai_key_ok, &[n])
                                ))
                                .color(colors.success),
                            );
                        }
                        Some(Err(e)) => {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{}  {e}", icons::ERROR))
                                        .color(colors.error),
                                )
                                .wrap(),
                            );
                        }
                        None => {}
                    }
                }
            });
        });
    });
    rows.row(
        ui,
        C::Assistant,
        t.l_ai_inline,
        t.d_ai_inline,
        "ai.inline",
        |ui| toggle(ui, &mut d.ai.inline, colors, t.l_ai_inline),
    );
    // Layout.
    for (command, key, value) in [
        (
            CommandId::ToggleLeftSidebar,
            "layout.left_sidebar",
            &mut d.layout.left_sidebar,
        ),
        (
            CommandId::ToggleRightSidebar,
            "layout.right_sidebar",
            &mut d.layout.right_sidebar,
        ),
        (
            CommandId::ToggleBottomPanel,
            "layout.bottom_panel",
            &mut d.layout.bottom_panel,
        ),
    ] {
        rows.row(ui, C::Layout, t.command(command), "", key, |ui| {
            toggle(ui, value, colors, t.command(command))
        });
    }
    rows.row(
        ui,
        C::Layout,
        t.l_security_tools,
        t.d_security_tools,
        "layout.security_tools",
        |ui| toggle(ui, &mut d.layout.security_tools, colors, t.l_security_tools),
    );
    rows.row(
        ui,
        C::Layout,
        t.l_frame_times,
        t.d_frame_times,
        "layout.frame_times",
        |ui| toggle(ui, &mut d.layout.frame_times, colors, t.l_frame_times),
    );
    // Shortcuts.
    for (i, command) in CommandId::ALL.into_iter().enumerate() {
        let key = format!("keybindings.\"{}\"", command.id());
        let text = &mut prefs.shortcuts[i];
        rows.row(
            ui,
            C::Shortcuts,
            t.command(command),
            t.d_shortcuts,
            &key,
            |ui| {
                let valid = text.is_empty() || text.parse::<vyron_core::Shortcut>().is_ok();
                let r = ui.add(
                    TextEdit::singleline(text)
                        .desired_width(160.0)
                        .font(egui::TextStyle::Monospace)
                        .text_color(if valid { colors.text } else { colors.error }),
                );
                if r.changed() && valid {
                    let default = command.default_shortcut().unwrap_or_default();
                    if text.as_str() == default {
                        d.keybindings.remove(command.id());
                    } else {
                        d.keybindings.insert(command.id().to_owned(), text.clone());
                    }
                }
            },
        );
    }
}

// ── About and questions ────────────────────────────────────────────────

fn about(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.about {
        return;
    }
    let mut open = true;
    egui::Window::new(t.command(CommandId::About))
        .id(Id::unique("vyron-about"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(340.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
                crate::logo::paint(ui.painter(), r, true);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(vyron_core::NAME)
                        .font(strong(30.0))
                        .color(colors.text)
                        .extra_letter_spacing(4.0),
                );
                ui.label(
                    RichText::new(format!(
                        "{} · v{}",
                        vyron_core::TAGLINE,
                        vyron_core::VERSION
                    ))
                    .color(colors.text_muted),
                );
                ui.add_space(8.0);
                ui.label(t.about_text);
            });
        });
    wb.about = open;
}

fn confirm(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(question) = wb.confirm else {
        return;
    };
    let text = match question {
        Confirm::Close(id) => {
            let title = wb
                .docs
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.title())
                .unwrap_or_default();
            fill(t.unsaved_text, &[&title])
        }
        Confirm::Quit => {
            let dirty: Vec<String> = wb
                .docs
                .iter()
                .filter(|d| d.is_dirty())
                .map(|d| d.title())
                .collect();
            if dirty.len() == 1 {
                fill(t.unsaved_text, &[&dirty[0]])
            } else {
                fill(t.unsaved_many, &[&dirty.len()])
            }
        }
    };
    let mut answer = None;
    let modal = egui::Modal::new(Id::unique("vyron-confirm")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.heading(t.unsaved_title);
        ui.add_space(6.0);
        ui.label(text);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(t.save).strong()).clicked() {
                answer = Some(Answer::Save);
            }
            if ui.button(t.dont_save).clicked() {
                answer = Some(Answer::DontSave);
            }
            if ui.button(t.cancel).clicked() {
                answer = Some(Answer::Cancel);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(Answer::Cancel);
    }
    if let Some(answer) = answer {
        wb.answer(answer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rulers_are_read_as_typed() {
        assert_eq!(parse_rulers("100, 80"), vec![80, 100]);
        assert_eq!(parse_rulers("80 80;120 x 0"), vec![80, 120]);
        assert!(parse_rulers("").is_empty());
        assert_eq!(rulers(&[80, 100]), [80, 100, 0, 0]);
        assert_eq!(rulers(&[1, 2, 3, 4, 5]), [1, 2, 3, 4]);
    }

    #[test]
    fn sizes_for_people() {
        assert_eq!(human_size(12), "12 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024 + 1), "5.0 MB");
    }

    #[test]
    fn branches_are_listed_and_made() {
        use vyron_git::Branch;
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let t = wb.strings();
        let branch = |name: &str, current, remote, upstream: Option<&str>| Branch {
            name: name.into(),
            current,
            remote,
            upstream: upstream.map(str::to_owned),
            when: 0,
        };
        wb.git.branches = vec![
            branch("main", true, false, Some("origin/main")),
            branch("fix", false, false, None),
            branch("origin/feature", false, true, None),
        ];
        let mut state = PaletteState {
            mode: Mode::Branches,
            ..PaletteState::default()
        };
        let shown = |items: &[Item]| -> Vec<(String, String, String)> {
            items
                .iter()
                .map(|i| (i.category.clone(), i.name.clone(), i.detail.clone()))
                .collect()
        };
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(
            shown(&items),
            [
                ("Branch:".into(), "main".into(), "current".into()),
                ("Branch:".into(), "fix".into(), String::new()),
                ("Remote:".into(), "origin/feature".into(), String::new()),
            ]
        );
        state.query = "feat".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items[0].choice, Choice::Branch(2));
        assert_eq!(items[1].choice, Choice::NewBranch("feat".into()), "or made");
        state.query = "fix".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items.len(), 1, "already there: nothing to make");
        state.mode = Mode::NewBranch;
        state.query = "a..b".into();
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.branch_bad_name)
        );
    }

    #[test]
    fn code_actions_are_listed_by_kind() {
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let t = wb.strings();
        wb.new_document();
        let doc = wb.docs[0].id;
        let mut state = PaletteState {
            mode: Mode::Actions,
            ..PaletteState::default()
        };
        wb.lsp.actions = Some(crate::lsp::Actions {
            doc,
            server: 0,
            list: None,
        });
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.actions_loading)
        );
        let list = vyron_lsp::proto::code_actions(&vyron_lsp::json!([
            { "title": "Extract into function", "kind": "refactor.extract" },
            { "title": "Add missing `;`", "kind": "quickfix", "isPreferred": true },
            { "title": "Organize imports", "kind": "source.organizeImports" },
            { "title": "Run", "command": "run" },
        ]));
        wb.lsp.actions.as_mut().unwrap().list = Some(list);
        let (items, _) = palette_items(&mut wb, &mut state, t);
        let shown: Vec<_> = items
            .iter()
            .map(|i| (i.category.as_str(), i.name.as_str(), i.detail.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Fix:", "Add missing `;`", "★"),
                ("Refactor:", "Extract into function", ""),
                ("File:", "Organize imports", ""),
                ("Action:", "Run", ""),
            ]
        );
        state.query = "extract".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items[0].choice, Choice::Action(1));
        wb.lsp.actions.as_mut().unwrap().list = Some(Vec::new());
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.actions_none)
        );
    }

    #[test]
    fn symbols_are_listed_then_reached() {
        use vyron_lsp::proto::{Encoding, Position, Symbol};
        let mut wb = Workbench::new(crate::Options::default());
        wb.change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::En));
        let t = wb.strings();
        wb.new_document();
        wb.docs[0]
            .buffer
            .insert("fn main() {}\n\nstruct Workbench {\n    fn new() {}\n}\n");
        let doc = wb.docs[0].id;
        let symbol = |name: &str, kind, container: &str, depth, line, character| Symbol {
            name: name.to_owned(),
            kind,
            container: container.to_owned(),
            depth,
            at: Position { line, character },
            span: Default::default(),
        };
        let mut state = PaletteState {
            mode: Mode::Symbols,
            ..PaletteState::default()
        };
        assert!(
            palette_items(&mut wb, &mut state, t).0.is_empty(),
            "none asked"
        );
        wb.lsp.symbols = Some(crate::lsp::Symbols {
            doc,
            enc: Encoding::default(),
            list: None,
        });
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.symbols_loading)
        );
        wb.lsp.symbols.as_mut().unwrap().list = Some(vec![
            symbol("main", 12, "", 0, 0, 3),
            symbol("Workbench", 23, "", 0, 2, 7),
            symbol("new", 6, "Workbench", 1, 3, 7),
        ]);
        let (items, note) = palette_items(&mut wb, &mut state, t);
        assert!(note.is_none());
        let shown: Vec<_> = items
            .iter()
            .map(|i| (i.category.as_str(), i.name.as_str(), i.detail.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Function:", "main", ":1"),
                ("Struct:", "Workbench", ":3"),
                ("    Method:", "new", ":4"),
            ],
            "in the order of the file, indented"
        );
        state.query = "new".into();
        let (items, _) = palette_items(&mut wb, &mut state, t);
        assert_eq!(items[0].detail, "Workbench  :4", "found: where it is");
        assert_eq!(items[0].category, "Method:");
        let Choice::Symbol(i) = items[0].choice else {
            panic!("a symbol");
        };
        wb.lsp_go_to_symbol(i);
        assert_eq!(wb.docs[0].buffer.caret_position(), (3, 7));
        wb.lsp.symbols.as_mut().unwrap().list = Some(Vec::new());
        assert_eq!(
            palette_items(&mut wb, &mut state, t).1.as_deref(),
            Some(t.symbols_none)
        );
    }
}
