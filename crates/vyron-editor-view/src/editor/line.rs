//! A line of text: what is behind it (the guides, the selection, what the
//! search found), then its characters.

use super::lit::Lit;
use super::{Frame, Laid, PIECE};
use crate::{fold, matching};
use egui::{Painter, Pos2, Rect, Stroke, pos2, vec2};
use std::ops::Range;
use vyron_panel::look::mix;

/// A line laid out, and where it is.
pub(super) struct TextLine<'a> {
    pub number: usize,
    /// The top of its first row, on the screen.
    pub y: f32,
    pub laid: &'a Laid,
    /// Its characters, from the column `first_col` for a long line, whose
    /// part in view only is laid out.
    pub text: &'a str,
    pub first_col: usize,
    pub long: bool,
    /// Its first character in the text.
    pub start: usize,
}

impl TextLine<'_> {
    /// The cells of the characters `a..b`, on each of their rows.
    fn cells(&self, f: &Frame<'_>, a: usize, b: usize) -> Vec<Rect> {
        let (origin, y) = (f.origin, self.y);
        self.laid
            .pieces(a, b)
            .into_iter()
            .map(|(x0, x1, dy)| {
                Rect::from_min_max(
                    pos2(origin.x + x0 - 1.0, y + dy + 1.0),
                    pos2(origin.x + x1 + 1.0, y + dy + f.row - 1.0),
                )
            })
            .collect()
    }

    /// A line under the characters `a..b`, `up` over the bottom of their
    /// rows.
    pub(super) fn under(&self, f: &Frame<'_>, a: usize, b: usize, up: f32) -> Vec<[Pos2; 2]> {
        let origin = f.origin;
        self.laid
            .pieces(a, b)
            .into_iter()
            .map(|(x0, x1, dy)| {
                let base = self.y + dy + f.row - up;
                [pos2(origin.x + x0, base), pos2(origin.x + x1, base)]
            })
            .collect()
    }

    /// Paints the line and what is behind it. `indent` is the indentation of
    /// the line before, that an empty line takes. Gives the carets of the
    /// other selections.
    pub(super) fn show(
        &self,
        painter: &Painter,
        f: &Frame<'_>,
        lit: &Lit,
        rope: &vyron_editor::Rope,
        semantic: Option<&crate::semantic::Semantic>,
        indent: &mut usize,
    ) -> Vec<Rect> {
        if f.options.indent_guides {
            self.guides(painter, f, lit, rope, indent);
        }
        let (picked, carets) = self.selections(painter, f, lit);
        if f.options.render_whitespace || !picked.is_empty() {
            self.blanks(painter, f, &picked);
        }
        self.found(painter, f, lit);
        self.places(painter, f, lit);
        self.names(painter, f, lit, semantic);
        self.laid
            .paint(painter, pos2(f.origin.x, self.y), f.colors.text);
        carets
    }

    /// The guides of the indentation, the one of the block of the caret lit.
    fn guides(
        &self,
        painter: &Painter,
        f: &Frame<'_>,
        lit: &Lit,
        rope: &vyron_editor::Rope,
        indent: &mut usize,
    ) {
        let Frame {
            colors,
            tab,
            char_w,
            origin,
            ..
        } = *f;
        let (line, y) = (self.number, self.y);
        let height = self.laid.rows() as f32 * f.row;
        let guide = mix(colors.background, colors.text_muted, 0.2);
        let guide_now = mix(colors.background, colors.text_muted, 0.6);
        let lead;
        let lead = if self.long {
            lead = rope.slice(self.start, self.start + PIECE);
            &lead
        } else {
            self.text
        };
        if let Some(cols) = fold::indentation(lead, tab) {
            *indent = cols;
        }
        for level in 0..indent.div_ceil(tab) {
            let x = (origin.x + (level * tab) as f32 * char_w).round() + 0.5;
            let lit = lit.guide.is_some_and(|(col, top, bottom)| {
                col == level * tab && (top..=bottom).contains(&line)
            });
            let color = if lit { guide_now } else { guide };
            painter.line_segment([pos2(x, y), pos2(x, y + height)], Stroke::new(1.0, color));
        }
    }

    /// The selections: gives the characters selected on the line, and the
    /// carets but the main one.
    fn selections(
        &self,
        painter: &Painter,
        f: &Frame<'_>,
        lit: &Lit,
    ) -> (Vec<Range<usize>>, Vec<Rect>) {
        let Frame {
            colors,
            char_w,
            row,
            origin,
            ..
        } = *f;
        let Lit {
            selection,
            selections,
            ..
        } = lit;
        let (laid, y, start) = (self.laid, self.y, self.start);
        let many = selections.len() > 1;
        let end = start + laid.len;
        let mut other_carets = Vec::new();
        let from = selections.partition_point(|s| s.range().end < start);
        // The characters selected on the line.
        let mut picked = Vec::new();
        for s in &selections[from..] {
            let range = s.range();
            if range.start > end {
                break;
            }
            if !range.is_empty() && range.end > start {
                let a = range.start.max(start) - start;
                let b = range.end.min(end) - start;
                picked.push(a..b);
                let pieces = laid.pieces(a, b);
                let n = pieces.len();
                for (i, (x0, mut x1, dy)) in pieces.into_iter().enumerate() {
                    if i + 1 == n && range.end > end {
                        x1 += char_w * 0.6; // The line break is selected too.
                    }
                    painter.rect_filled(
                        Rect::from_min_max(
                            pos2(origin.x + x0, y + dy),
                            pos2(origin.x + x1, y + dy + row),
                        ),
                        3.0,
                        colors.selection,
                    );
                }
            }
            if many && s != selection && (start..=end).contains(&s.head) {
                let at = origin + laid.pos(s.head - start) + vec2(0.0, y - origin.y);
                other_carets.push(Rect::from_min_max(
                    pos2(at.x - 1.0, at.y),
                    pos2(at.x + 1.0, at.y + row),
                ));
            }
        }

        (picked, other_carets)
    }

    /// The spaces and tabs: dots and arrows, everywhere or where selected.
    fn blanks(&self, painter: &Painter, f: &Frame<'_>, picked: &[Range<usize>]) {
        let Frame {
            options,
            colors,
            char_w,
            row,
            origin,
            ..
        } = *f;
        let TextLine {
            laid,
            text,
            first_col,
            y,
            ..
        } = *self;
        let blank = mix(colors.background, colors.text_muted, 0.5);
        for (c, ch) in text.chars().enumerate() {
            let c = c + first_col;
            if !matches!(ch, ' ' | '\t')
                || !options.render_whitespace && !picked.iter().any(|r| r.contains(&c))
            {
                continue;
            }
            let Some(&(x0, x1, dy)) = laid.pieces(c, c + 1).first() else {
                continue;
            };
            let (x0, x1, mid) = (origin.x + x0, origin.x + x1, y + dy + row / 2.0);
            if ch == ' ' {
                painter.circle_filled(pos2((x0 + x1) / 2.0, mid), 1.2, blank);
            } else {
                let (a, b) = (
                    x0 + char_w * 0.25,
                    (x1 - char_w * 0.25).max(x0 + char_w * 0.6),
                );
                let stroke = Stroke::new(1.0, blank);
                painter.line_segment([pos2(a, mid), pos2(b, mid)], stroke);
                let head = (row * 0.16).min(char_w * 0.35);
                painter.line_segment([pos2(b - head, mid - head), pos2(b, mid)], stroke);
                painter.line_segment([pos2(b - head, mid + head), pos2(b, mid)], stroke);
            }
        }
    }

    /// What the search found, and the part of the text it keeps to.
    fn found(&self, painter: &Painter, f: &Frame<'_>, lit: &Lit) {
        let Frame { colors, .. } = *f;
        let Lit {
            found,
            found_current,
            found_scope,
            ..
        } = lit;
        let (start, end) = (self.start, self.start + self.laid.len);
        let scope_tint = colors.accent.gamma_multiply(0.07);
        let found_lit = mix(colors.background, colors.warning, 0.22);
        let found_now = mix(colors.background, colors.warning, 0.42);
        // The part of the text the search keeps to.
        if let Some(scope) = found_scope
            && scope.start <= end
            && scope.end > start
        {
            let (a, b) = (scope.start.max(start) - start, scope.end.min(end) - start);
            for cell in self.cells(f, a, b.max(a)) {
                painter.rect_filled(cell, 2.0, scope_tint);
            }
        }

        // The matches of the search.
        if !found.is_empty() {
            let first_match = found.partition_point(|m| m.end <= start);
            for (k, m) in found[first_match..].iter().enumerate() {
                if m.start > end || m.start == end && m.end > end {
                    break;
                }
                let now = *found_current == Some(first_match + k);
                for cell in self.cells(f, m.start.max(start) - start, m.end.min(end) - start) {
                    painter.rect_filled(cell, 3.0, if now { found_now } else { found_lit });
                    if now {
                        painter.rect_stroke(
                            cell,
                            3.0,
                            Stroke::new(1.0, colors.warning),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }
        }
    }

    /// The other places of what is under the caret or selected.
    fn places(&self, painter: &Painter, f: &Frame<'_>, lit: &Lit) {
        let Frame { colors, .. } = *f;
        let Lit {
            word,
            chosen,
            symbol,
            ..
        } = lit;
        let TextLine {
            number: line,
            text,
            first_col,
            start,
            ..
        } = *self;
        let range = lit.selection.range();
        let frame = mix(colors.background, colors.accent, 0.7);
        let lit = mix(colors.background, colors.accent, 0.16);
        // The other places of the word under the caret.
        if let Some(word) = word {
            let chars: Vec<char> = text.chars().collect();
            for at in matching::occurrences(&chars, word) {
                let at = at + first_col;
                for cell in self.cells(f, at, at + word.len()) {
                    painter.rect_filled(cell, 3.0, lit);
                }
            }
        }
        // The other places of the text selected.
        if let Some(piece) = chosen {
            let chars: Vec<char> = text.chars().collect();
            for at in matching::places(&chars, piece) {
                let at = at + first_col;
                if start + at == range.start {
                    continue;
                }
                for cell in self.cells(f, at, at + piece.len()) {
                    painter.rect_filled(cell, 3.0, lit);
                }
            }
        }
        // The places of the symbol; a frame where it is given a value.
        if let Some(symbol) = symbol {
            for m in crate::symbol_marks::Marks::of_line(symbol, line) {
                for cell in self.cells(f, m.start, m.end) {
                    painter.rect_filled(cell, 3.0, lit);
                    if m.write {
                        painter.rect_stroke(
                            cell,
                            3.0,
                            Stroke::new(1.0, frame),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }
        }
    }

    /// The names that can change, the link under the pointer, and the
    /// brackets that match.
    fn names(
        &self,
        painter: &Painter,
        f: &Frame<'_>,
        lit: &Lit,
        semantic: Option<&crate::semantic::Semantic>,
    ) {
        let Frame { colors, .. } = *f;
        let Lit { link, brackets, .. } = lit;
        let line = self.number;
        let frame = mix(colors.background, colors.accent, 0.7);
        let lit = mix(colors.background, colors.accent, 0.16);
        // The names that can change, underlined.
        if let Some(s) = semantic {
            for m in s.mutable_of(line) {
                let color = mix(colors.background, colors.syntax(m.kind), 0.55);
                for segment in self.under(f, m.start, m.end, 2.5) {
                    painter.line_segment(segment, Stroke::new(1.0, color));
                }
            }
        }
        // The link under the pointer, Control held.
        if let Some((l, r)) = link
            && *l == line
        {
            for segment in self.under(f, r.start, r.end, 2.0) {
                painter.line_segment(segment, Stroke::new(1.0, colors.accent));
            }
        }
        // The brackets that match.
        for &(l, c) in brackets {
            if l == line {
                for cell in self.cells(f, c, c + 1) {
                    let cell = cell.shrink2(vec2(1.0, 0.0));
                    painter.rect_filled(cell, 3.0, lit);
                    painter.rect_stroke(
                        cell,
                        3.0,
                        Stroke::new(1.0, frame),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
    }
}
