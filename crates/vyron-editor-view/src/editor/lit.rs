//! What is lit in the text, found once for all the lines of a frame: the
//! block of the caret, the word under it and its other places, the brackets
//! that match, what is selected and what the search found.

use super::{Options, PIECE};
use crate::document::Document;
use crate::symbol_marks::Mark;
use crate::{fold, matching};
use std::ops::Range;
use std::sync::Arc;
use vyron_editor::Selection;

/// What is lit in the text of a frame.
pub(super) struct Lit {
    /// The guide of the block the caret is in: its column, its first line
    /// and its last.
    pub guide: Option<(usize, usize, usize)>,
    /// The main selection, and all of them.
    pub selection: Selection,
    pub selections: Vec<Selection>,
    /// What the language server knows of the symbol under the caret, rather
    /// than the words spelled the same.
    pub symbol: Option<Arc<Vec<Mark>>>,
    /// The word under the caret, when nothing is selected.
    pub word: Option<Vec<char>>,
    /// The text selected on one line, lit wherever else it is.
    pub chosen: Option<Vec<char>>,
    /// The brackets that match: their lines and their columns.
    pub brackets: Vec<(usize, usize)>,
    /// The link under the pointer.
    pub link: Option<(usize, Range<usize>)>,
    /// The matches of the search, the current one, and the part of the text
    /// it keeps to.
    pub found: Arc<Vec<Range<usize>>>,
    pub found_current: Option<usize>,
    pub found_scope: Option<Range<usize>>,
}

impl Lit {
    /// What is lit in a document; the link only with Control held.
    pub(super) fn of(doc: &mut Document, options: &Options, tab: usize, control: bool) -> Lit {
        let selection = doc.buffer.selection();
        let selections = doc.buffer.selections();
        let many = selections.len() > 1;
        let range = selection.range();
        let (caret_line, caret_col) = doc.buffer.caret_position();
        let rope = doc.buffer.rope();
        let lines = rope.len_lines();
        let guide = if options.indent_guides {
            let key = (doc.buffer.version(), caret_line, tab);
            match &doc.view.active_guide {
                Some((k, guide)) if *k == key => *guide,
                _ => {
                    let found = fold::active_guide(
                        |l| fold::indentation(&rope.line(l), tab),
                        lines,
                        caret_line,
                        tab,
                    );
                    doc.view.active_guide = Some((key, found));
                    found
                }
            }
        } else {
            None
        };

        // The word under the caret, when nothing is selected, and the
        // brackets around it.
        let caret_at = selection.head;
        // What the language server knows of the symbol, rather than the
        // words spelled the same.
        let symbol: Option<std::sync::Arc<Vec<crate::symbol_marks::Mark>>> =
            if options.highlight_occurrences && range.is_empty() && !many {
                doc.view
                    .symbol_marks
                    .at(doc.buffer.version(), caret_at, caret_line, caret_col)
                    .cloned()
            } else {
                None
            };
        let word: Option<Vec<char>> =
            if options.highlight_occurrences && range.is_empty() && !many && symbol.is_none() {
                // Around the caret only: a line can be a whole file.
                let start = rope.line_to_char(caret_line);
                let from = caret_col.saturating_sub(PIECE);
                let to = (caret_col + PIECE).min(rope.line_len(caret_line));
                let line: Vec<char> = rope.slice(start + from, start + to).chars().collect();
                matching::word_at(&line, caret_col - from)
                    .filter(|(a, b)| b - a >= 2)
                    .map(|(a, b)| line[a..b].to_vec())
            } else {
                None
            };
        // The text selected on one line, lit wherever else it is.
        let chosen: Option<Vec<char>> =
            if options.highlight_occurrences && (2..=200).contains(&range.len()) && !many {
                let piece: Vec<char> = rope.slice(range.start, range.end).chars().collect();
                (!piece.contains(&'\n') && piece.iter().any(|c| !c.is_whitespace()))
                    .then_some(piece)
            } else {
                None
            };
        let brackets: Vec<(usize, usize)> = if options.match_brackets && range.is_empty() && !many {
            let from = caret_at.saturating_sub(matching::REACH);
            let to = (caret_at + matching::REACH).min(rope.len_chars());
            let window: Vec<char> = rope.slice(from, to).chars().collect();
            matching::matching_bracket(&window, caret_at - from)
                .map(|(a, b)| {
                    [a + from, b + from]
                        .map(|at| doc.buffer.position_of(at))
                        .to_vec()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Lit {
            guide,
            selection,
            selections,
            symbol,
            word,
            chosen,
            brackets,
            link: doc.view.link.clone().filter(|_| control),
            found: doc.view.found.clone(),
            found_current: doc.view.found_current,
            found_scope: doc.view.found_scope.clone(),
        }
    }
}
