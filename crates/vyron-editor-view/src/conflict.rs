//! The conflicts of a merge, in the editor: their two sides lit, and a bar
//! under the text to go from one to the next and keep the current side,
//! the incoming one, both, the base, or ask the assistant to merge them.

use std::sync::Arc;
use vyron_editor::TextVersion;
use vyron_git::conflict::{self, Conflict};
use vyron_panel::look::{Palette, mix};

/// Past this length, a text is not looked through at each change.
pub const MOST: usize = 24 * 1024 * 1024;

/// The conflicts of a document, and the version of its text they are of.
#[derive(Debug, Clone, Default)]
pub struct Conflicts {
    version: Option<TextVersion>,
    /// The conflicts, in order.
    pub list: Arc<Vec<Conflict>>,
}

/// Whether a text holds `<<<<<<<`, read piece by piece. Asked at each
/// change of a document, so read fast: one searcher for all the pieces,
/// and nothing copied; a marker cut between two pieces is seen from the
/// `<` at the end of one and at the start of the next.
pub fn has_marker<'a>(chunks: impl Iterator<Item = &'a str>) -> bool {
    const MARKER: &[u8] = b"<<<<<<<";
    let finder = memchr::memmem::Finder::new(MARKER);
    // The `<` at the end of the pieces read so far.
    let mut trailing = 0;
    for chunk in chunks {
        let bytes = chunk.as_bytes();
        let leading = bytes.iter().take_while(|b| **b == b'<').count();
        if trailing + leading >= MARKER.len() || finder.find(bytes).is_some() {
            return true;
        }
        trailing = if leading == bytes.len() {
            trailing + leading
        } else {
            bytes.iter().rev().take_while(|b| **b == b'<').count()
        };
    }
    false
}

impl Conflicts {
    /// Looks for the conflicts again if the text changed.
    pub fn update(&mut self, buffer: &vyron_editor::Buffer) {
        let version = buffer.version();
        if self.version == Some(version) {
            return;
        }
        self.version = Some(version);
        let rope = buffer.rope();
        let list = if rope.len_bytes() <= MOST && has_marker(rope.chunks()) {
            conflict::find(&rope.text())
        } else {
            Vec::new()
        };
        if list != *self.list {
            self.list = Arc::new(list);
        }
    }
}

/// The color of a line of a conflict, if it is in one.
pub fn tint(list: &[Conflict], line: usize, colors: &Palette) -> Option<egui::Color32> {
    let c = list.iter().find(|c| (c.start..=c.end).contains(&line))?;
    let marker = line == c.start || line == c.middle || line == c.end || Some(line) == c.base;
    Some(if marker {
        mix(colors.background, colors.text_muted, 0.22)
    } else if line > c.middle {
        colors.info.gamma_multiply(0.16)
    } else if c.base.is_some_and(|b| line > b) {
        colors.warning.gamma_multiply(0.12)
    } else {
        colors.success.gamma_multiply(0.14)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_is_seen_even_across_two_pieces() {
        assert!(has_marker(["a\n<<<<<<< HEAD\n"].into_iter()));
        assert!(has_marker(["a\n<<<", "<<<< HEAD\n"].into_iter()));
        assert!(has_marker(["é<<<<<<", "< HEAD"].into_iter()));
        assert!(!has_marker(["a <<< b", " <<<< c"].into_iter()));
        // Cut in three, and across a piece of nothing but `<`.
        assert!(has_marker(["a\n<<", "<<<", "<< HEAD"].into_iter()));
        assert!(has_marker(["<<<", "", "<<<<"].into_iter()));
        assert!(!has_marker(["<<<", "x", "<<<<"].into_iter()));
        assert!(!has_marker(std::iter::empty()));
    }
}
