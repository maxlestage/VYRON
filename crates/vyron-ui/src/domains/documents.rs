//! The documents as files: new ones, opening, saving, the recent ones,
//! going back to what is saved, comparing, the encoding and the line ends,
//! read-only.

use crate::workbench::Workbench;
use vyron_core::CommandId;
use vyron_core::log::Level;

impl Workbench {
    /// Runs a command on the documents as files; false when it is not one.
    pub(crate) fn run_documents(&mut self, command: CommandId) -> bool {
        let active = self.active;
        match command {
            CommandId::NewFile => self.new_document(),
            CommandId::NewFileFromSelection => self.new_file_from_selection(false),
            CommandId::MoveSelectionToNewFile => self.new_file_from_selection(true),
            CommandId::OpenFile => {
                let folder = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
                if let Some(path) = self.dialogs.open_file(folder.as_deref()) {
                    self.open_path(path);
                }
            }
            CommandId::OpenFolder => {
                let folder = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
                if let Some(path) = self.dialogs.open_folder(folder.as_deref()) {
                    self.open_folder(path);
                }
            }
            CommandId::Save => {
                if let Some(i) = active {
                    self.save(i);
                }
            }
            CommandId::SaveAs => {
                if let Some(i) = active {
                    self.save_as(i);
                }
            }
            CommandId::SaveAll => {
                self.save_all();
            }
            CommandId::SaveWithoutFormatting => {
                if let Some(i) = active {
                    self.save_without_formatting(i);
                }
            }
            CommandId::OpenRecent => self.open_palette(crate::palette::Mode::Recent),
            CommandId::CompareWithSaved => self.compare_with_saved(),
            CommandId::CompareWithClipboard => self.compare_with_clipboard(),
            CommandId::ReopenWithEncoding
            | CommandId::SaveWithEncoding
            | CommandId::ChangeLineEnding => self.encoding_command(command),
            CommandId::CompareWithFile => self.compare_with_file(),
            CommandId::ToggleReadOnly => self.toggle_read_only(),
            CommandId::RevertFile => self.revert_document(),
            CommandId::MarkdownPreview => {
                let markdown = self
                    .active_document()
                    .is_some_and(|d| d.language == vyron_core::Language::Markdown);
                if self.preview.open || markdown {
                    self.preview.open = !self.preview.open;
                } else {
                    let t = self.strings();
                    self.say(Level::Info, t.preview_markdown_only.to_owned());
                }
            }
            CommandId::LivePreview => self.live_preview(),
            CommandId::StopLivePreview => self.live_stop(),
            _ => return false,
        }
        true
    }
}
