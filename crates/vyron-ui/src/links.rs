//! Following the links of the code: Control+click on a web address opens
//! it in the browser, on the path of a file opens it, at its line.

use crate::workbench::Workbench;
use std::path::PathBuf;
use vyron_core::links::{self, Link};

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A web address.
    Url(String),
    /// A file, with a line and a column from 0.
    File(PathBuf, usize, usize),
    /// A line of the document itself, from 0: a title, a note.
    Line(usize),
}

impl Workbench {
    /// Where the link at a character of a document leads, and where it is
    /// on its line: none when there is no link, or no such file.
    pub(crate) fn link_target(
        &self,
        index: usize,
        at: usize,
    ) -> Option<(usize, std::ops::Range<usize>, Target)> {
        let doc = &self.docs[index];
        let rope = doc.buffer.rope();
        let at = at.min(rope.len_chars());
        let line = rope.char_to_line(at);
        let column = at - rope.line_to_char(line);
        // A link of Markdown: to a title, a note, a file next to it.
        if let Some((span, followed)) = self.markdown_follow(index, at) {
            let start = rope.line_to_char(line);
            let end = start + rope.line(line).chars().count();
            let range = span.start.max(start) - start..span.end.min(end) - start;
            let target = match followed.path {
                Some(path) => Target::File(path, followed.line, 0),
                None => Target::Line(followed.line),
            };
            return Some((line, range, target));
        }
        let text = rope.line(line).to_string();
        let (range, link) = links::link_at(&text, column)?;
        let target = match link {
            Link::Url(url) => Target::Url(url),
            Link::Path { path, line, column } => {
                let written = PathBuf::from(&path);
                let mut bases: Vec<PathBuf> = Vec::new();
                if let Some(dir) = doc.path.as_ref().and_then(|p| p.parent()) {
                    bases.push(dir.to_path_buf());
                }
                if let Some(tree) = &self.explorer.tree {
                    bases.push(tree.root().to_path_buf());
                }
                let places: Vec<PathBuf> = if written.is_absolute() {
                    vec![written]
                } else {
                    bases.iter().map(|b| b.join(&written)).collect()
                };
                let here = places.iter().find(|p| p.is_file());
                let found = here
                    .or_else(|| places.iter().find(|p| self.is_away(p)))
                    .cloned()?;
                Target::File(
                    found,
                    line.unwrap_or(1).saturating_sub(1),
                    column.unwrap_or(1).saturating_sub(1),
                )
            }
        };
        Some((line, range, target))
    }

    /// Follows the link at a character of a document; false when there is
    /// none.
    pub(crate) fn follow_link(&mut self, index: usize, at: usize) -> bool {
        match self.link_target(index, at) {
            Some((_, _, Target::Url(url))) => {
                self.app.open_url = Some(url);
                true
            }
            Some((_, _, Target::File(path, line, column))) => {
                self.open_at(path, line, column);
                true
            }
            Some((_, _, Target::Line(line))) => {
                let doc = &mut self.docs[index];
                let at = doc.buffer.position_at(line, 0);
                doc.buffer.set_caret(at, false);
                doc.view.scroll_to_caret = true;
                true
            }
            None => false,
        }
    }
}
