//! The documents as files: new ones, opening, saving, the recent ones,
//! going back to what is saved, comparing, the encoding and the line ends,
//! read-only.

use crate::workbench::Workbench;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use vyron_core::CommandId;
use vyron_core::log::Level;
use vyron_filesystem::DocumentId;

/// What the documents as files keep.
pub struct Files {
    /// What gives the documents their numbers.
    pub(crate) ids: vyron_filesystem::DocumentIds,
    /// How many documents without a file were made.
    pub(crate) untitled: usize,
    /// The files being read.
    pub(crate) opening: HashSet<PathBuf>,
    /// Those the person did not wait for: they went to another document, and
    /// stay there as these come.
    pub(crate) left_behind: HashSet<PathBuf>,
    /// Those written meanwhile: read again as they come.
    pub(crate) open_again: HashSet<PathBuf>,
    /// Those of them that are not read as documents, and whose beginning tells
    /// first whether they are shown.
    pub(crate) peeking: HashSet<PathBuf>,
    /// The files that are looked at again, and are not to be opened.
    pub(crate) peeking_again: HashSet<PathBuf>,
    /// The file being opened in a preview tab.
    pub(crate) preview_wanted: Option<PathBuf>,
    /// The files of the session being opened again.
    pub(crate) restoring: Option<crate::session::Restoring>,
    /// The notebooks open, by document.
    pub(crate) notebooks: HashMap<DocumentId, crate::notebook::NotebookView>,
    /// The Live Preview, while it runs.
    pub(crate) live: Option<crate::live::Live>,
    /// The preview of Markdown, beside the text.
    pub(crate) preview: crate::markdown::Preview,
    /// The Compare window.
    pub compare: crate::compare::CompareState,
    /// The image viewer.
    pub image: crate::image_view::ImageState,
    /// The largest side of a texture.
    pub(crate) image_largest: usize,
    /// The encoding the file of the shown document looks written in, worked
    /// out when "Reopen with Encoding" opens.
    pub(crate) encoding_guess: Option<vyron_filesystem::Encoding>,
}

impl Default for Files {
    fn default() -> Self {
        Files {
            ids: Default::default(),
            untitled: 0,
            opening: HashSet::new(),
            left_behind: HashSet::new(),
            open_again: HashSet::new(),
            peeking: HashSet::new(),
            peeking_again: HashSet::new(),
            preview_wanted: None,
            restoring: None,
            notebooks: HashMap::new(),
            live: None,
            preview: Default::default(),
            compare: Default::default(),
            image: Default::default(),
            image_largest: 2048,
            encoding_guess: None,
        }
    }
}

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
                if self.files.preview.open || markdown {
                    self.files.preview.open = !self.files.preview.open;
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
