//! The text of the editor, for a screen reader: the lines around the caret,
//! and what is selected. Nothing is worked out unless one is listening.

use super::Frame;
use crate::document::Document;
use crate::wrap::{self, Rows};
use egui::accesskit::{Action, ActionData, TextPosition};
use egui::emath::TSTransform;
use egui::text::{CCursor, CharIndex};
use egui::text_selection::{CCursorRange, accesskit_text::update_accesskit_for_text_widget};
use egui::{Color32, FontId, Id, Ui, pos2};
use std::ops::Range;
use vyron_editor::Rope;
use vyron_highlight::LONG_LINE;

/// How many lines a block has: the one of the caret is given, with the one
/// before and the one after. They change when the caret enters another block,
/// not at each line, nor when the view scrolls: a reader would take that for
/// a text just typed.
const BLOCK: usize = 200;

/// The most characters `egui` gives in one piece: a longer row has several.
const PIECE: usize = 255;

/// The lines given to the reader, of a text of `lines` lines.
fn around(caret_line: usize, lines: usize) -> Range<usize> {
    let block = caret_line / BLOCK;
    block.saturating_sub(1) * BLOCK..((block + 2) * BLOCK).min(lines)
}

/// The rows of some lines, one after the other.
#[derive(Default)]
struct Spoken {
    /// The rows, each on a line of its own.
    text: String,
    /// For each: where it is in the view, whether its line ends there, and
    /// how many characters it has.
    rows: Vec<(usize, bool, usize)>,
    /// For each line that is not hidden: its number, its first character in
    /// the text of the file, and in what the reader is given.
    starts: Vec<(usize, usize, usize)>,
    /// How many characters the reader is given.
    chars: usize,
}

impl Spoken {
    /// The lines `lines` of a text; of a very long one, its start only.
    fn of(rope: &Rope, folds: &Rows, lines: Range<usize>, tab: usize) -> Spoken {
        let mut out = Spoken::default();
        for line in lines.filter(|l| !folds.is_hidden(*l)) {
            let start = rope.line_to_char(line);
            let len = rope.line_len(line).min(LONG_LINE);
            let chars: Vec<char> = rope.slice(start, start + len).chars().collect();
            let mut cuts = match folds.columns() {
                Some(cols) if folds.count(line) > 1 => wrap::breaks(&chars, tab, cols).0,
                _ => Vec::new(),
            };
            cuts.push(chars.len());
            let first_row = folds.row_of(line);
            out.starts.push((line, start, out.chars));
            let mut from = 0;
            for (i, &to) in cuts.iter().enumerate() {
                if !out.rows.is_empty() {
                    out.text.push('\n');
                }
                out.text.extend(&chars[from..to]);
                out.rows.push((first_row + i, to == chars.len(), to - from));
                from = to;
            }
            // Its end counts for one, but that of the last.
            out.chars += chars.len() + 1;
        }
        if let Some(last) = out.rows.last_mut() {
            last.1 = false;
            out.chars -= 1;
        }
        out
    }

    /// Where a character of the file is, in what the reader is given.
    fn place(&self, at: usize) -> usize {
        let i = self.starts.partition_point(|&(_, start, _)| start <= at);
        let Some(&(_, start, here)) = i.checked_sub(1).and_then(|i| self.starts.get(i)) else {
            return 0;
        };
        // Past the end of the line: hidden, or cut.
        let end = self
            .starts
            .get(i)
            .map_or(self.chars, |&(_, _, next)| next.saturating_sub(1));
        (here + at - start).min(end)
    }

    /// Where a character the reader is given is in the file.
    fn back(&self, here: usize) -> usize {
        let i = self.starts.partition_point(|&(_, _, h)| h <= here);
        let line = i.checked_sub(1).and_then(|i| self.starts.get(i));
        line.map_or(0, |&(_, start, h)| start + here - h)
    }

    /// Where a place named by the reader is in the file: `egui` names a piece
    /// after its row and its place in it.
    fn named(&self, id: Id, place: &TextPosition) -> Option<usize> {
        let mut here = 0;
        for (i, &(_, ends, len)) in self.rows.iter().enumerate() {
            let len = len + usize::from(ends);
            for piece in 0..len.div_ceil(PIECE).max(1) {
                if id.with(i).with(piece).accesskit_id() == place.node {
                    let at = (piece * PIECE + place.character_index).min(len);
                    return Some(self.back(here + at));
                }
            }
            here += len;
        }
        None
    }
}

/// Gives the text around the caret to the screen reader, when there is one,
/// and puts the caret where it asks.
pub(super) fn show(ui: &Ui, f: &Frame<'_>, doc: &mut Document, folds: &Rows) {
    let writable = !doc.buffer.is_read_only();
    let listening = ui.ctx().accesskit_node_builder(f.id, |node| {
        if !writable {
            node.set_read_only();
        }
        node.add_action(Action::SetTextSelection);
    });
    if listening.is_none() {
        return;
    }
    let rope = doc.buffer.rope();
    let lines = around(doc.buffer.caret_position().0, rope.len_lines());
    let spoken = Spoken::of(rope, folds, lines, f.tab);
    let asked = ui.input(|input| {
        let requests = input.accesskit_action_requests(f.id, Action::SetTextSelection);
        requests.last().and_then(|request| match &request.data {
            Some(ActionData::SetTextSelection(wanted)) => {
                let anchor = spoken.named(f.id, &wanted.anchor)?;
                Some((anchor, spoken.named(f.id, &wanted.focus)?))
            }
            _ => None,
        })
    });
    if let Some((anchor, head)) = asked {
        doc.buffer.select(anchor, head);
        doc.view.scroll_to_caret = true;
        ui.ctx().request_repaint();
    }
    let selection = doc.buffer.selection();
    let cursor = |at: usize| {
        let mut cursor = CCursor::new(CharIndex(spoken.place(at)));
        cursor.prefer_next_row = true;
        cursor
    };
    let range = CCursorRange::two(cursor(selection.anchor), cursor(selection.head));
    // Laid out simply, then each row put where the editor paints it. What it
    // wrote between two words of the line, a type for instance, is not there.
    let font = FontId::monospace(f.options.font_size);
    let mut galley = ui.fonts_mut(|fonts| {
        let galley = fonts.layout_no_wrap(spoken.text.clone(), font, Color32::PLACEHOLDER);
        std::sync::Arc::unwrap_or_clone(galley)
    });
    for (row, &(at, ends, _)) in galley.rows.iter_mut().zip(&spoken.rows) {
        row.pos = pos2(0.0, at as f32 * f.row);
        row.ends_with_newline = ends;
    }
    let from = TSTransform::from_translation(f.origin.to_vec2());
    update_accesskit_for_text_widget(ui.ctx(), f.id, Some(range), from, &galley);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_lines_given_change_by_blocks() {
        assert_eq!(around(0, 10), 0..10);
        assert_eq!(around(199, 1000), 0..400);
        assert_eq!(around(200, 1000), 0..600);
        assert_eq!(around(399, 1000), 0..600);
        assert_eq!(around(999, 1000), 600..1000);
    }
}
