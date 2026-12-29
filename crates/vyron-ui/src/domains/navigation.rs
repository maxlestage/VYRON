//! Moving in the document in front and choosing in it: the caret and the
//! view, paragraphs and pages, undo and redo, selections and carets, the
//! search bar, the keyboard macros.

use crate::workbench::Workbench;
use std::path::PathBuf;
use vyron_core::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;

/// What moving about keeps.
#[derive(Default)]
pub struct Navigation {
    /// The search bar, while it is open.
    pub(crate) find: Option<crate::find::FindState>,
    /// The search bar as it was closed, to open it again as it was.
    pub(crate) find_last: Option<crate::find::FindState>,
    /// The keyboard macro: being recorded, the last one, playing.
    pub macros: crate::macros::Macros,
    /// A command of the person, while it runs.
    pub(crate) own_run: Option<crate::own::Run>,
    /// The window of the commands of the person.
    pub(crate) own: vyron_panels::own::Own,
    /// The tasks of the project when that window opened, by their titles.
    pub(crate) own_tasks: Vec<String>,
    /// The places gone to, to go back and forward.
    pub(crate) history: crate::nav::NavState,
    /// The other side of the editor, when it is split in two.
    pub(crate) split: Option<crate::split::Split>,
    /// The side chosen: 0 the left one, 1 the right one.
    pub(crate) pane: usize,
    /// A file to show at a line and a column, once it is open.
    pub(crate) goto: Option<(PathBuf, usize, usize)>,
    /// The list of a folder open under the breadcrumbs.
    pub crumb_menu: Option<crate::crumbs::Menu>,
}

impl Workbench {
    /// Runs a command that moves or selects in the document in front; false
    /// when it is not one.
    pub(crate) fn run_navigation(&mut self, command: CommandId) -> bool {
        let active = self.active;
        match command {
            CommandId::RecenterCaret | CommandId::CaretInView => {
                if let Some(i) = active {
                    let d = &mut self.docs[i];
                    let now = (d.buffer.selection().head, d.buffer.version());
                    let center = command == CommandId::RecenterCaret;
                    let last = if center {
                        d.view.recenter_last
                    } else {
                        d.view.caret_in_view_last
                    };
                    // Again at once: the next place; else the middle.
                    let step = match last {
                        Some((head, version, step)) if (head, version) == now => (step + 1) % 3,
                        _ => 0,
                    };
                    if center {
                        d.view.recenter_last = Some((now.0, now.1, step));
                        d.view.recenter = Some(step);
                    } else {
                        d.view.caret_in_view = Some(step);
                    }
                }
            }
            CommandId::PreviousParagraph
            | CommandId::NextParagraph
            | CommandId::SelectToPreviousParagraph
            | CommandId::SelectToNextParagraph => {
                if let Some(d) = self.active_document_mut() {
                    let forward = matches!(
                        command,
                        CommandId::NextParagraph | CommandId::SelectToNextParagraph
                    );
                    let extend = matches!(
                        command,
                        CommandId::SelectToPreviousParagraph | CommandId::SelectToNextParagraph
                    );
                    d.buffer.move_paragraph(forward, extend);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ScrollHalfPageUp | CommandId::ScrollHalfPageDown => {
                if let Some(i) = active {
                    let by = if command == CommandId::ScrollHalfPageUp {
                        -1
                    } else {
                        1
                    };
                    self.docs[i].view.half_pages += by;
                }
            }
            CommandId::ScrollLineUp | CommandId::ScrollLineDown => {
                if let Some(i) = active {
                    let by = if command == CommandId::ScrollLineUp {
                        -1
                    } else {
                        1
                    };
                    self.docs[i].view.scroll_lines += by;
                }
            }
            CommandId::DeleteToLineStart | CommandId::DeleteToLineEnd => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::DeleteToLineStart {
                        d.buffer.delete_to_line_start();
                    } else {
                        d.buffer.delete_to_line_end();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DeleteSubwordLeft | CommandId::DeleteSubwordRight => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::DeleteSubwordLeft {
                        d.buffer.backspace_subword();
                    } else {
                        d.buffer.delete_subword();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SubwordLeft
            | CommandId::SubwordRight
            | CommandId::SelectSubwordLeft
            | CommandId::SelectSubwordRight => {
                if let Some(d) = self.active_document_mut() {
                    let extend = matches!(
                        command,
                        CommandId::SelectSubwordLeft | CommandId::SelectSubwordRight
                    );
                    if matches!(
                        command,
                        CommandId::SubwordLeft | CommandId::SelectSubwordLeft
                    ) {
                        d.buffer.move_subword_left(extend);
                    } else {
                        d.buffer.move_subword_right(extend);
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::Undo => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.undo();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::Redo => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.redo();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectAll => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_all();
                }
            }
            CommandId::Find => self.open_find(false),
            CommandId::Replace => self.open_find(true),
            CommandId::FindNext => self.find_step(true),
            CommandId::FindPrevious => self.find_step(false),
            CommandId::SelectNextOccurrence => self.select_next_occurrence(),
            CommandId::CursorUndo | CommandId::CursorRedo => {
                if let Some(d) = self.active.and_then(|i| self.docs.get_mut(i)) {
                    let moved = if command == CommandId::CursorUndo {
                        d.view.carets.undo(&mut d.buffer)
                    } else {
                        d.view.carets.redo(&mut d.buffer)
                    };
                    d.view.scroll_to_caret |= moved;
                }
            }
            CommandId::SelectAllOccurrences => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_all_occurrences();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ExpandSelection | CommandId::ShrinkSelection => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::ExpandSelection {
                        d.buffer.expand_selection();
                    } else {
                        d.buffer.shrink_selection();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::AddCaretAbove | CommandId::AddCaretBelow => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.add_caret_line(command == CommandId::AddCaretAbove);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ColumnSelectUp
            | CommandId::ColumnSelectDown
            | CommandId::ColumnSelectLeft
            | CommandId::ColumnSelectRight => {
                let (lines, columns) = match command {
                    CommandId::ColumnSelectUp => (-1, 0),
                    CommandId::ColumnSelectDown => (1, 0),
                    CommandId::ColumnSelectLeft => (0, -1),
                    _ => (0, 1),
                };
                if let Some(d) = self.active_document_mut() {
                    d.buffer.column_select(lines, columns);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::CaretsAtLineEnds => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.carets_at_line_ends();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ToggleMacroRecording => {
                let keys = |c| self.config.keymap.label(c).unwrap_or_default().to_owned();
                if self.navigation.macros.is_recording() {
                    let n = self.navigation.macros.stop();
                    let text = fill(
                        self.strings().macro_saved,
                        &[&n, &keys(CommandId::PlayMacro)],
                    );
                    self.say(Level::Info, text);
                } else {
                    // The light of the status bar says it, and how to stop.
                    self.navigation.macros.start();
                    self.message = None;
                }
            }
            CommandId::PlayMacro => {
                if self.active.is_some() && self.navigation.macros.play() {
                    self.focus_editor = true;
                } else if !self.navigation.macros.is_recording() {
                    let keys = self
                        .config
                        .keymap
                        .label(CommandId::ToggleMacroRecording)
                        .unwrap_or_default()
                        .to_owned();
                    let text = fill(self.strings().macro_none, &[&keys]);
                    self.say(Level::Info, text);
                }
            }
            CommandId::KeepMacro => self.keep_macro(),
            CommandId::ShowOwnCommands => self.show_own(),
            CommandId::ToggleBookmark => self.toggle_bookmark(),
            CommandId::NextBookmark => self.go_to_bookmark(true),
            CommandId::PreviousBookmark => self.go_to_bookmark(false),
            CommandId::ClearBookmarks => self.clear_bookmarks(),
            CommandId::SplitEditor => self.split_editor(false),
            CommandId::SplitEditorDown => self.split_editor(true),
            CommandId::ToggleSplitOrientation => self.turn_split(),
            CommandId::FocusLeftSide => self.choose_side(0),
            CommandId::FocusRightSide => self.choose_side(1),
            CommandId::GoBack => self.navigate(true),
            CommandId::GoForward => self.navigate(false),
            CommandId::GoLastEdit => self.go_last_edit(),
            CommandId::GoToLine => {
                if self.active.is_some() {
                    self.open_palette(crate::palette::Mode::Line);
                }
            }
            _ => return false,
        }
        true
    }
}
