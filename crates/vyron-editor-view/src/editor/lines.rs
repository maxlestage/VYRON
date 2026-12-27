//! The lines in view, one after the other: laid out, colored, painted.

use super::layout::Layout;
use super::line::TextLine;
use super::lit::Lit;
use super::pills::Pills;
use super::tail::{self, Notes};
use super::{Frame, caret, colorable};
use crate::document::{Document, Drag};
use crate::wrap::Rows;
use egui::{Painter, Rect, Stroke, Ui, pos2};
use std::ops::Range;
use vyron_highlight as highlight;

/// What the lines painted leave to do.
pub(super) struct Drawn {
    /// Where the main caret goes, when its line is in view.
    pub caret: Option<Rect>,
    /// The other carets.
    pub others: Vec<Rect>,
    /// What can be clicked at the end of the lines.
    pub pills: Pills,
}

/// The lines to paint, and what they are laid out with.
pub(super) struct Lines<'a> {
    pub f: &'a Frame<'a>,
    pub layout: &'a Layout<'a>,
    pub folds: &'a Rows,
    /// The rows in view.
    pub rows: Range<usize>,
    /// A file is held over the text, to be written there.
    pub file_held: bool,
}

impl Lines<'_> {
    /// Paints the lines of the rows in view.
    pub(super) fn show(&self, ui: &Ui, painter: &Painter, doc: &mut Document) -> Drawn {
        let Lines {
            f,
            layout,
            folds,
            file_held,
            ..
        } = *self;
        let rows = &self.rows;
        let lit = Lit::of(doc, f.options, f.tab, ui.input(|i| i.modifiers.command));
        let many = lit.selections.len() > 1;
        let (caret_line, caret_col) = doc.buffer.caret_position();
        let language = doc.language;
        let first = doc.view.shown.start;
        let lines = doc.buffer.rope().len_lines();
        let rope = doc.buffer.rope();
        let mut state = doc
            .view
            .highlight
            .start_of(first.min(lines - 1), language, |i| colorable(rope, i));
        let mut indent = 0;
        let mut caret_rect = None;
        let mut other_carets = Vec::new();
        // The suggestion of the assistant, after the one caret.
        let ghost =
            doc.view.ghost.clone().filter(|(at, _)| {
                !many && *at == lit.selection.head && !folds.is_hidden(caret_line)
            });
        let values = std::mem::take(&mut doc.view.inline_values);
        let error = doc.view.inline_error.take();
        let pins = std::mem::take(&mut doc.pins.marks);
        let notes = Notes {
            language,
            http: if language == vyron_core::Language::Http {
                let version = doc.buffer.version();
                let buffer = &doc.buffer;
                doc.http.lines(|| buffer.text(), version).to_vec()
            } else {
                Vec::new()
            },
            lenses: f.options.code_lens.then(|| doc.view.lens.clone()),
            pins: &pins,
            marks: doc.view.marks.clone(),
            values: &values,
            error: error.as_ref(),
            blame: doc.view.blame.clone(),
            ghost: ghost.is_some().then_some(caret_line),
        };
        let mut pills = Pills::default();
        let mut expected = first;
        let mut next_row = folds.row_of(first);
        while next_row < rows.end {
            // Each line once, from its first row.
            let r = next_row;
            let line = folds.line_of(r);
            next_row = r + folds.count(line);
            if line != expected {
                // After a folded block: the colors from its next line.
                state = doc
                    .view
                    .highlight
                    .start_of(line, language, |i| colorable(rope, i));
            }
            let folded_to = folds.folded_at(line);
            expected = folded_to.unwrap_or(line) + 1;
            let y = f.origin.y + r as f32 * f.row;
            // A long line: its part in view only, from its column
            // `first_col`; not coloured, nor its words checked.
            let (laid, text, first_col, spans, long) =
                match layout.lay_long(ui, rope, line, &layout.colored(line, Vec::new())) {
                    Some((laid, shown, first_col)) => {
                        doc.view.highlight.note(line + 1, state);
                        (laid, shown, first_col, Vec::new(), true)
                    }
                    None => {
                        let text = rope.line(line);
                        let (spans, next) = highlight::spans(&text, language, state);
                        doc.view.highlight.note(line + 1, next);
                        state = next;
                        let spans = layout.colored(line, spans);
                        let laid = layout.lay(ui, line, &text, &spans);
                        (laid, text, 0, spans, false)
                    }
                };
            doc.view.max_width = doc.view.max_width.max(laid.width());
            let start = rope.line_to_char(line);
            let end = start + laid.len;
            let shown = TextLine {
                number: line,
                y,
                laid: &laid,
                text: &text,
                first_col,
                long,
                start,
            };
            other_carets.extend(shown.show(
                painter,
                f,
                &lit,
                rope,
                layout.semantic_of(line),
                &mut indent,
            ));
            let closer = folded_to.map(|end| rope.line(end));
            tail::show(
                painter,
                f,
                &shown,
                &spans,
                closer.as_deref(),
                &notes,
                &mut pills,
            );

            if line == caret_line {
                let at = laid.pos(caret_col);
                let (x, y) = (f.origin.x + at.x, y + at.y);
                caret_rect = Some(Rect::from_min_max(
                    pos2(x - 1.0, y),
                    pos2(x + 1.0, y + f.row),
                ));
            }
            // Where the text dragged would go.
            if let Some(drop) = doc.view.drop_at
                && (file_held || matches!(doc.view.drag, Drag::Move(..)))
                && (start..=end).contains(&drop)
            {
                let at = laid.pos(drop - start);
                let (x, y) = (f.origin.x + at.x, y + at.y);
                painter.line_segment(
                    [pos2(x, y + 1.0), pos2(x, y + f.row - 1.0)],
                    Stroke::new(2.0, f.colors.accent),
                );
            }
        }

        doc.view.inline_values = values;
        doc.view.inline_error = error;
        doc.pins.marks = pins;

        if let (Some((_, text)), Some(caret)) = (&ghost, caret_rect) {
            let pill = caret::ghost(painter, f, text, caret);
            if !doc.view.ghost_note.is_empty() {
                pills.ghost = Some((pill, doc.view.ghost_note.clone()));
            }
        }
        Drawn {
            caret: caret_rect,
            others: other_carets,
            pills,
        }
    }
}
