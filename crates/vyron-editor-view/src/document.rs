//! An open document: a buffer, and the file it comes from.

use std::path::{Path, PathBuf};
use vyron_core::Language;
use vyron_editor::{Buffer, TextVersion};
use vyron_filesystem::{Decoded, DocumentAt, DocumentId, Encoding, LineEnding};

/// What the indent guide of the caret was found for: the version of the
/// text, the line of the caret and the tab size.
pub type GuideKey = (TextVersion, usize, usize);

/// The indent guide of the caret, with what it was found for: its
/// column, first and last line, if there is one.
pub type ActiveGuide = (GuideKey, Option<(usize, usize, usize)>);

/// What the editor remembers of a document between two frames.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// The word spelled wrong under the last right click, and what it may
    /// have meant.
    pub spell_menu: Option<crate::spell::Menu>,
    /// The link under the pointer while Control is held, underlined: its
    /// line and its characters.
    pub link: Option<(usize, std::ops::Range<usize>)>,
    /// The widest line seen so far, in points: the width to scroll.
    pub max_width: f32,
    /// The height of the editor at the last frame, for Page Up and Page Down.
    pub page_height: f32,
    /// Bring the caret into view at the next frame.
    pub scroll_to_caret: bool,
    /// When the caret last moved, for its blinking.
    pub last_activity: f64,
    /// The version of the text the caret was last drawn at, and when the
    /// text was last seen to change: shortly after a change, the caret
    /// moves because of what was typed, and does not glide.
    pub caret_version: (TextVersion, f64),
    /// The colors of the code, as far as they were read.
    pub highlight: vyron_highlight::Cache,
    /// Scroll to this height at the next frame (the minimap asked).
    pub scroll_to: Option<f32>,
    /// Lines to scroll by at the next frame, the caret where it is.
    pub scroll_lines: isize,
    /// Half pages to scroll by at the next frame, the caret moved as much.
    pub half_pages: isize,
    /// How far down the text is scrolled, in points, as last drawn.
    pub scroll_y: f32,
    /// The lines drawn at the last frame.
    pub shown: std::ops::Range<usize>,
    /// Where to bring the caret's line at the next frame: 0 the middle of
    /// the view, 1 its top, 2 its bottom.
    pub recenter: Option<u8>,
    /// The caret, the version and the place of the last recentering.
    pub recenter_last: Option<(usize, TextVersion, u8)>,
    /// Where to put the caret in the view at the next frame: 0 its middle,
    /// 1 its top, 2 its bottom.
    pub caret_in_view: Option<u8>,
    /// The caret, the version and the place it was last put at.
    pub caret_in_view_last: Option<(usize, TextVersion, u8)>,
    /// The minimap as last drawn.
    pub minimap: Option<crate::editor::Minimap>,
    /// The matches of the search, to light.
    pub found: std::sync::Arc<Vec<std::ops::Range<usize>>>,
    /// The match the selection is on.
    pub found_current: Option<usize>,
    /// The part of the text the search keeps to, when it is in a selection.
    pub found_scope: Option<std::ops::Range<usize>>,
    /// Where the text dragged would go, while it is dragged.
    pub drop_at: Option<usize>,
    /// Where the carets were, to go back there.
    pub carets: crate::caret_history::CaretHistory,
    /// What a drag of the mouse does, from the press that started it.
    pub drag: Drag,
    /// The problems the language server found, placed in the text.
    pub marks: std::sync::Arc<Vec<crate::lsp::Mark>>,
    /// What the marks were computed from: (problems, text).
    pub marks_key: (u64, TextVersion),
    /// The length of the text, and where the selection started, when the
    /// marks were last placed: to move them with what is typed.
    pub marks_len: usize,
    /// See `marks_len`.
    pub marks_caret: usize,
    /// Who last changed the line of the caret: the line, what is written at
    /// its end, and the details on hover.
    pub blame: Option<(usize, String, String)>,
    /// The blocks folded.
    pub folds: crate::fold::Folds,
    /// How many rows the long lines take, when they wrap.
    pub wrap: crate::wrap::Wrap,
    /// While going up and down through the rows of wrapped lines: where the
    /// caret was put, and the column on screen it keeps to.
    pub wrap_goal: Option<(usize, usize)>,
    /// The lines that stay at the top of the view, and what they were
    /// found for: (version of the text, first row, rows).
    pub sticky: Option<((TextVersion, usize, usize), Vec<usize>)>,
    /// The blocks the sticky lines were found from, kept while the text
    /// changes below them.
    pub enclosing: crate::fold::Enclosing,
    /// The indent guide of the block of the caret, found again only when
    /// the text, the line of the caret or the tab size changes: by version,
    /// line and tab size.
    pub active_guide: Option<ActiveGuide>,
    /// While the program debugged is stopped in this document: the values
    /// of the variables each line uses, by line.
    pub inline_values: Vec<(usize, String)>,
    /// The error the program debugged stopped on in this document: its
    /// line, and what it is.
    pub inline_error: Option<(usize, String)>,
    /// The suggestion of the assistant after the caret: where, and what.
    pub ghost: Option<(usize, String)>,
    /// What went to the model for it, a line each: over its mark.
    pub ghost_note: String,
    /// The conflicts a merge left in the text.
    pub conflicts: crate::conflict::Conflicts,
    /// The tag the caret is in the name of, linked to its pair.
    pub linked: crate::emmet::Linked,
    /// The snippet being filled, Tab going through its places.
    pub snippet: crate::snippets::Session,
    /// What the language server worked out, shown in the text.
    pub inlay: crate::inlay::Hints,
    /// The code lenses of the language server.
    pub lens: crate::lens::Lenses,
    /// The other places of the symbol under the caret.
    pub symbol_marks: crate::symbol_marks::Marks,
    /// The colors the language server gave the names.
    pub semantic: crate::semantic::Semantic,
    /// The colour of the code being picked, its picker open.
    pub color_pick: Option<crate::swatch::Pick>,
    /// Pictures pasted into a Markdown document, to save beside it.
    pub pasted_images: Vec<std::sync::Arc<egui::ColorImage>>,
}

/// What a drag of the mouse does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Drag {
    /// It selects text.
    #[default]
    Text,
    /// Alt+Shift: it selects a column, from this line and column.
    Column(usize, usize),
    /// Alt: a caret was added or taken away; the drag does nothing more.
    Caret,
    /// Pressed in the selection (from, to): the drag carries its text
    /// where it is let go; with Ctrl (Option on macOS) a copy.
    Move(usize, usize),
}

/// The last save of a document sent to be written, until it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saving {
    /// The version of the text sent.
    pub version: TextVersion,
    /// The encoding it is written in.
    pub encoding: Encoding,
    /// The line endings it is written with.
    pub line_ending: LineEnding,
    /// How many saves are not answered yet, this one with them.
    pub waited: usize,
}

/// An open document.
#[derive(Debug)]
pub struct Document {
    /// Its number, stable while it is open.
    pub id: DocumentId,
    /// Its file, if it has one.
    pub path: Option<PathBuf>,
    /// "Untitled-2", for a document without a file.
    pub untitled: String,
    /// Its text and history.
    pub buffer: Buffer,
    /// The encoding of its file.
    pub encoding: Encoding,
    /// The line endings of its file.
    pub line_ending: LineEnding,
    /// Whether its encoding was chosen, not guessed: the file is read
    /// again in it.
    pub encoding_chosen: bool,
    /// Whether its encoding or its line endings changed since it was
    /// saved: it has something to save.
    pub format_changed: bool,
    /// Its language.
    pub language: Language,
    /// What is being saved, while it is.
    pub saving: Option<Saving>,
    /// The editor's memory.
    pub view: View,
    /// Its changes against the last commit.
    pub git: crate::git::DocGit,
    /// Its breakpoints.
    pub breakpoints: crate::debug::Breakpoints,
    /// Its indentation comes from a `.editorconfig` file.
    pub indent_from_editorconfig: bool,
    /// What these files said when the indentation was last taken from them.
    pub editorconfig: vyron_filesystem::editorconfig::Props,
    /// A preview tab: opened by one click, taken over by the next file
    /// opened so until it is edited, double-clicked or pinned.
    pub preview: bool,
    /// Its bookmarks: lines to come back to; they follow the text too.
    pub bookmarks: crate::debug::Breakpoints,
    /// The entries of Project Memory pinned to its lines.
    pub pins: crate::memory::DocPins,
    /// Its tab is pinned: at the left, closed only one by one.
    pub pinned: bool,
    /// The lines of its requests, when it is a file of HTTP requests.
    pub http: crate::http::DocHttp,
    /// What the tests run of its lines.
    pub lines: crate::tried::DocLines,
}

impl Document {
    /// A new document without a file.
    pub fn untitled(id: DocumentId, name: String) -> Document {
        Document {
            id,
            path: None,
            untitled: name,
            buffer: Buffer::new(""),
            encoding: Encoding::Utf8,
            line_ending: LineEnding::native(),
            encoding_chosen: false,
            format_changed: false,
            language: Language::PlainText,
            saving: None,
            view: View::default(),
            git: Default::default(),
            breakpoints: Default::default(),
            indent_from_editorconfig: false,
            editorconfig: Default::default(),
            preview: false,
            bookmarks: Default::default(),
            pins: Default::default(),
            pinned: false,
            http: Default::default(),
            lines: Default::default(),
        }
    }

    /// A document read from a file.
    pub fn from_file(id: DocumentId, path: PathBuf, decoded: Decoded) -> Document {
        Document {
            id,
            language: Language::of_file(&path, &decoded.text),
            path: Some(path),
            untitled: String::new(),
            buffer: Buffer::new(&decoded.text),
            encoding: decoded.encoding,
            line_ending: decoded.line_ending,
            encoding_chosen: false,
            format_changed: false,
            saving: None,
            view: View {
                scroll_to_caret: true,
                ..View::default()
            },
            git: Default::default(),
            breakpoints: Default::default(),
            indent_from_editorconfig: false,
            editorconfig: Default::default(),
            preview: false,
            bookmarks: Default::default(),
            pins: Default::default(),
            pinned: false,
            http: Default::default(),
            lines: Default::default(),
        }
    }

    /// It, as its text is now.
    pub fn at(&self) -> DocumentAt {
        DocumentAt {
            id: self.id,
            version: self.buffer.version(),
        }
    }

    /// The name shown on its tab.
    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| vyron_core::paths::readable(p)),
            None => self.untitled.clone(),
        }
    }

    /// Whether it has changes that are not saved. While a save is written, the
    /// text to compare with is the one sent: undone, it is no longer it.
    pub fn is_dirty(&self) -> bool {
        let sent = self.saving.map(|saving| saving.version);
        self.buffer.is_dirty()
            || sent.is_some_and(|sent| sent != self.buffer.version())
            || self.format_changed
            || (self.path.is_none() && !self.buffer.rope().is_empty())
    }

    /// Its text is sent to be written, as it is now.
    pub fn save_sent(&mut self) {
        self.saving = Some(Saving {
            version: self.buffer.version(),
            encoding: self.encoding,
            line_ending: self.line_ending,
            waited: self.saving.map_or(0, |saving| saving.waited) + 1,
        });
    }

    /// A save is answered, the oldest first: what was sent, if it was the
    /// last one waited for.
    pub fn save_answered(&mut self) -> Option<Saving> {
        let saving = self.saving.as_mut()?;
        saving.waited -= 1;
        match saving.waited {
            0 => self.saving.take(),
            _ => None,
        }
    }

    /// Whether it is the document of a file.
    pub fn is_file(&self, path: &Path) -> bool {
        self.path.as_deref() == Some(path)
    }

    /// Gives it a file (after "Save as").
    pub fn set_path(&mut self, path: PathBuf) {
        self.language = Language::of_file(&path, &self.first_line());
        self.path = Some(path);
    }

    /// Reads its language again when its name does not say it: the first
    /// line of a script may have been written since it was opened.
    pub fn read_language(&mut self) {
        if self.language == Language::PlainText
            && let Some(path) = &self.path
        {
            self.language = Language::of_file(path, &self.first_line());
        }
    }

    /// Its first line, or the start of a very long one.
    fn first_line(&self) -> String {
        let rope = self.buffer.rope();
        rope.slice(0, rope.line_len(0).min(300))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_changes() {
        let mut d = Document::untitled(
            vyron_filesystem::DocumentIds::default().give(),
            "Untitled-1".into(),
        );
        assert_eq!(d.title(), "Untitled-1");
        assert!(!d.is_dirty(), "an empty new document has nothing to lose");
        d.buffer.insert("x");
        assert!(d.is_dirty());
        d.set_path(PathBuf::from("/p/main.rs"));
        assert_eq!(d.title(), "main.rs");
        assert_eq!(d.language, Language::Rust);
        assert!(d.is_file(Path::new("/p/main.rs")));
        d.buffer.mark_saved();
        assert!(!d.is_dirty());
    }

    #[test]
    fn a_file_without_an_extension_is_known_by_its_first_line() {
        let read = |name: &str, text: &str| {
            let decoded = Decoded {
                text: text.to_owned(),
                encoding: Encoding::Utf8,
                line_ending: LineEnding::Lf,
                lossy: false,
            };
            Document::from_file(
                vyron_filesystem::DocumentIds::default().give(),
                PathBuf::from("/p").join(name),
                decoded,
            )
            .language
        };
        for (first, language) in [
            ("#!/bin/sh", Language::Shell),
            ("#!/usr/bin/env bash", Language::Shell),
            ("#!/usr/bin/env python3", Language::Python),
            ("# notes", Language::PlainText),
        ] {
            let text = format!("{first}\necho Nora\n");
            assert_eq!(read("deploy", &text), language, "{first}");
            // The name of a file says more than its first line.
            assert_eq!(read("a.rs", &text), Language::Rust, "{first}");
        }
        // One started empty, that gets its name before its text.
        let mut d = Document::untitled(
            vyron_filesystem::DocumentIds::default().give(),
            "Untitled-1".into(),
        );
        d.buffer.insert("#!/bin/bash\n");
        d.set_path(PathBuf::from("/p/deploy"));
        assert_eq!(d.language, Language::Shell);
    }
}
