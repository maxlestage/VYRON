//! The notes of Project Memory pinned to the lines of a document.

use egui::Color32;
use vyron_editor::{Rope, TextVersion};
use vyron_panel::look::Palette;
use vyron_understand::memory::Kind;

/// The icon of a kind of entry.
pub fn kind_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Note => vyron_panel::icons::NOTE,
        Kind::Decision => vyron_panel::icons::LAW,
        Kind::Warning => vyron_panel::icons::WARNING,
    }
}

/// The color of a kind of entry.
pub fn kind_color(kind: Kind, colors: &Palette) -> Color32 {
    match kind {
        Kind::Note => colors.info,
        Kind::Decision => colors.success,
        Kind::Warning => colors.warning,
    }
}

/// An entry pinned to a line of an open document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinMark {
    /// The entry.
    pub id: u64,
    /// Its line, from 0.
    pub line: usize,
    /// What it is.
    pub kind: Kind,
    /// Its title.
    pub title: String,
    /// Its text.
    pub body: String,
}

/// The entries pinned to the lines of a document; they follow its lines.
#[derive(Debug, Default)]
pub struct DocPins {
    /// The pins, by line.
    pub marks: Vec<PinMark>,
    /// The version of the memory they come from (0: never read).
    pub generation: u64,
    rope: Option<Rope>,
    version: TextVersion,
}

impl DocPins {
    /// Puts the pins found in a text, as it is now.
    pub fn set(
        &mut self,
        mut marks: Vec<PinMark>,
        rope: &Rope,
        version: TextVersion,
        generation: u64,
    ) {
        marks.sort_by_key(|m| m.line);
        self.marks = marks;
        self.rope = Some(rope.clone());
        self.version = version;
        self.generation = generation;
    }

    /// Moves the pins with the changes of the text.
    pub fn follow(&mut self, rope: &Rope, version: TextVersion) {
        if self.marks.is_empty() || self.rope.is_some() && self.version == version {
            return;
        }
        if let Some(old) = self.rope.take()
            && let Some(change) = crate::debug::moved_lines(&old, rope)
        {
            for m in &mut self.marks {
                m.line = change.line(m.line);
            }
        }
        let last = rope.len_lines().saturating_sub(1);
        for m in &mut self.marks {
            m.line = m.line.min(last);
        }
        self.rope = Some(rope.clone());
        self.version = version;
    }
}
