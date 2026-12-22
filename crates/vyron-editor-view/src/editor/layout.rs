//! How a line is laid out: the hints and the colors of the language server,
//! the squares of its colours, and where it wraps.

use super::{
    Laid, MINIMAP, Options, colorable, lay_out_rows, lay_out_window, line_spacing, long_window,
};
use crate::document::Document;
use crate::inlay::{Hint, Hints};
use crate::semantic::Semantic;
use egui::{FontId, Ui};
use vyron_editor::Rope;
use vyron_highlight::{self as highlight, Span};
use vyron_panel::look::Palette;

/// The sizes of a frame: a row, a character, and the margin.
#[derive(Clone, Copy)]
pub(super) struct Sizes {
    /// The height of a row, and the width of a character.
    pub row: f32,
    pub char_w: f32,
    /// The column of the folds, between the numbers and the text.
    pub fold_w: f32,
    /// The column of the breakpoints, after the marks of Git.
    pub point_w: f32,
    /// The whole margin.
    pub gutter: f32,
}

impl Sizes {
    pub(super) fn of(ui: &Ui, options: &Options, font: &FontId, lines: usize) -> Sizes {
        let (row, char_w) = ui.fonts_mut(|f| (f.row_height(font), f.glyph_width(font, '0')));
        let row = (row * line_spacing(options.line_height)).ceil();
        let digits = lines.to_string().len().max(3);
        let fold_w = (char_w * 1.8).round();
        let point_w = (char_w * 1.9).round();
        let gutter = if options.line_numbers {
            (digits as f32 + 3.0) * char_w + fold_w + point_w
        } else {
            char_w * 1.5 + fold_w + point_w
        };
        Sizes {
            row,
            char_w,
            fold_w,
            point_w,
            gutter,
        }
    }

    /// With word wrap, the width of the text in columns, in an editor so
    /// wide: the long lines are cut to it, and nothing scrolls to the side.
    pub(super) fn columns(&self, options: &Options, width: f32) -> Option<usize> {
        options.word_wrap.then(|| {
            let map = if options.minimap && width > 420.0 {
                MINIMAP
            } else {
                0.0
            };
            ((width - map - self.gutter - self.char_w - 14.0) / self.char_w).max(0.0) as usize
        })
    }
}

/// What the lines of a frame are laid out with.
pub(super) struct Layout<'a> {
    pub font: FontId,
    colors: &'a Palette,
    /// The height of a row, and the width of a character.
    row: f32,
    char_w: f32,
    tab: usize,
    /// The columns of the text, when the long lines wrap.
    pub wrap_cols: Option<usize>,
    /// The hints of the server, and the lines that have none.
    inlay: Option<Hints>,
    stale_lines: Vec<usize>,
    /// The colors of the server, and the lines that keep ours.
    semantic: Option<Semantic>,
    semantic_lines: Vec<usize>,
    /// The version of the text and its lines, when the frame started.
    version: u64,
    lines: usize,
    /// The colours written in the code show their square; and it is a sheet
    /// of styles.
    swatches: bool,
    style: bool,
}

impl<'a> Layout<'a> {
    /// For a document, as it is when the frame starts.
    pub(super) fn of(
        doc: &Document,
        options: &Options,
        colors: &'a Palette,
        font: FontId,
        (row, char_w): (f32, f32),
        tab: usize,
    ) -> Layout<'a> {
        let version = doc.buffer.version();
        let caret_lines: Vec<usize> = doc
            .buffer
            .selections()
            .iter()
            .map(|s| doc.buffer.rope().char_to_line(s.head))
            .collect();
        // While the text has changed since the hints came, none on the
        // lines of the carets, where they would be out of place.
        let inlay = options.inlay_hints.then(|| doc.view.inlay.clone());
        let stale_lines = match &inlay {
            Some(h) if h.version != Some(version) => caret_lines.clone(),
            _ => Vec::new(),
        };
        Layout {
            font,
            colors,
            row,
            char_w,
            tab,
            wrap_cols: doc.view.wrap.columns(),
            inlay,
            stale_lines,
            semantic: options.semantic.then(|| doc.view.semantic.clone()),
            semantic_lines: caret_lines,
            version,
            lines: doc.buffer.rope().len_lines(),
            swatches: options.color_swatches,
            style: doc
                .path
                .as_deref()
                .is_some_and(vyron_insight::colors::is_style),
        }
    }

    /// The colors of the server; while the text has changed since they
    /// came, only when no line was added or removed, and not on the lines
    /// of the carets.
    pub(super) fn semantic_of(&self, line: usize) -> Option<&Semantic> {
        let s = self.semantic.as_ref()?;
        match s.version {
            Some((v, _)) if v == self.version => Some(s),
            Some((_, n)) if n == self.lines && !self.semantic_lines.contains(&line) => Some(s),
            _ => None,
        }
    }

    /// The colors of a line: ours, under those of the server.
    pub(super) fn colored(&self, line: usize, spans: Vec<Span>) -> Vec<Span> {
        match self.semantic_of(line) {
            Some(s) => crate::semantic::overlay(&spans, &s.of_line(line)),
            None => spans,
        }
    }

    /// The hints written in a line.
    pub(super) fn hints_of(&self, line: usize) -> &[Hint] {
        match &self.inlay {
            Some(h) if !self.stale_lines.contains(&line) => h.of_lines(line, line),
            _ => &[],
        }
    }

    /// The colours written in the code, as hints of a square.
    pub(super) fn swatches(&self, text: &str) -> Vec<crate::swatch::Found> {
        if self.swatches && text.len() <= highlight::LONG_LINE {
            crate::swatch::found(text, self.style)
        } else {
            Vec::new()
        }
    }

    /// A line laid out on its rows: cut where it wraps.
    pub(super) fn lay(&self, ui: &Ui, line: usize, text: &str, spans: &[Span]) -> Laid {
        let (hints, tab) = (self.hints_of(line), self.tab);
        let found = self.swatches(text);
        let merged;
        let hints = if found.is_empty() {
            hints
        } else {
            merged = crate::swatch::with_hints(hints, &found);
            merged.as_slice()
        };
        let (breaks, indent) = match self.wrap_cols {
            Some(cols) if text.chars().count() > cols => {
                let chars: Vec<char> = text.chars().collect();
                crate::wrap::breaks(&chars, tab, cols)
            }
            _ => (Vec::new(), 0),
        };
        lay_out_rows(
            ui,
            text,
            tab,
            &self.font,
            self.colors,
            spans,
            hints,
            &breaks,
            indent,
            (self.row, self.char_w),
        )
    }

    /// A long line (a minified file), without word wrap: laid out from its
    /// part in view, the rest of it never copied. Gives also that part and
    /// its first column.
    pub(super) fn lay_long(
        &self,
        ui: &Ui,
        rope: &Rope,
        line: usize,
        spans: &[Span],
    ) -> Option<(Laid, String, usize)> {
        if self.wrap_cols.is_some() {
            return None;
        }
        let len = rope.line_len(line);
        if len <= highlight::LONG_LINE {
            return None;
        }
        let (lo, hi) = long_window(self.char_w, len);
        let start = rope.line_to_char(line);
        let shown = rope.slice(start + lo, start + hi);
        let part = lay_out_window(ui, &shown, lo, len, &self.font, self.colors, spans);
        let laid = Laid {
            parts: vec![(0, part)],
            indent: 0.0,
            row: self.row,
            len,
        };
        Some((laid, shown, lo))
    }

    /// The colors of our own highlighter on one line.
    pub(super) fn spans_of(&self, doc: &mut Document, line: usize, text: &str) -> Vec<Span> {
        let (rope, language) = (doc.buffer.rope(), doc.language);
        let state = doc
            .view
            .highlight
            .start_of(line, language, |i| colorable(rope, i));
        highlight::spans(text, language, state).0
    }
}
