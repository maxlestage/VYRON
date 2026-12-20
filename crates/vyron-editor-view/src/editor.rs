//! The editor: VYRON's own text widget, drawn line by line.
//!
//! Only the visible lines are laid out and painted, so a file of a million
//! lines costs no more than one of fifty. The text lives in the rope of the
//! buffer; this widget turns input into buffer operations, and paints.

use crate::document::{Document, Drag};
use crate::fold::{self, Folds};
use crate::matching;
use crate::wrap::Rows;
use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{
    Align2, Color32, Event, EventFilter, FontFamily, FontId, Galley, Id, Key, Modifiers, Pos2,
    Rect, Role, ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use std::sync::Arc;
use vyron_highlight::{self as highlight, Kind, Span};
use vyron_panel::look::{MONO_ITALIC_FAMILY, Palette, mix};

/// How the editor looks and behaves, from the settings.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// The texts of the interface, for the menu of a right click.
    pub strings: Option<&'static vyron_core::Strings>,
    /// The size of the text.
    pub font_size: f32,
    /// Show line numbers.
    pub line_numbers: bool,
    /// The numbers count from the line of the caret.
    pub relative_numbers: bool,
    /// The height of a line, times that of the font (0: the usual 1.12).
    pub line_height: f32,
    /// Lines kept in view above and below the caret moved by the keyboard.
    pub cursor_surrounding_lines: usize,
    /// Highlight the line of the caret.
    pub highlight_current_line: bool,
    /// Make the caret blink.
    pub cursor_blink: bool,
    /// The shape of the caret.
    pub cursor_style: vyron_settings::CursorStyle,
    /// The whole file in small, on the right.
    pub minimap: bool,
    /// Lines at each level of indentation.
    pub indent_guides: bool,
    /// Vertical lines at these columns (0: none), to see where a line
    /// grows too long.
    pub rulers: [u16; 4],
    /// The caret glides.
    pub smooth_caret: bool,
    /// A frame around the bracket at the caret and the one that matches it.
    pub match_brackets: bool,
    /// The other places of the word under the caret are lit.
    pub highlight_occurrences: bool,
    /// Brackets and quotes close by themselves.
    pub auto_close: bool,
    /// Lines pasted take the indentation of the place they go to.
    pub indent_on_paste: bool,
    /// The tip of the marks of Git in the margin.
    pub gutter_help: &'static str,
    /// Write the problems at the end of their line.
    pub inline_problems: bool,
    /// The first lines of the blocks the top of the view is in stay there.
    pub sticky_scroll: bool,
    /// The side of the split editor it is drawn on (0 when not split).
    pub pane: usize,
    /// The tip of the column of the breakpoints.
    pub breakpoint_help: &'static str,
    /// The line where the program debugged stopped, in this document.
    pub debug_line: Option<usize>,
    /// The mark after a suggestion of the assistant: how to take it.
    pub suggestion_hint: &'static str,
    /// The tip of an entry of Project Memory at the end of its line.
    pub pin_hint: &'static str,
    /// The pill at the end of the request lines of a file of HTTP requests.
    pub http_send: &'static str,
    /// The words of prose spelled wrong are underlined.
    pub spell: bool,
    /// What the language server worked out is written in the text.
    pub inlay_hints: bool,
    /// The code lenses of the language server, at the end of their line.
    pub code_lens: bool,
    /// The language server colors the names by what they are.
    pub semantic: bool,
    /// The lines longer than the editor is wide go on over several rows.
    pub word_wrap: bool,
    /// The spaces and tabs are drawn everywhere, not only where selected.
    pub render_whitespace: bool,
    /// A square of each colour written in the code, before it; a click
    /// picks another.
    pub color_swatches: bool,
}

/// The id of the editor of a document, on a side of the split editor.
pub fn id(doc: u64, pane: usize) -> Id {
    Id::unique(("vyron-editor", doc, pane))
}

/// What happened in the editor during a frame.
#[derive(Debug, Clone, Default)]
pub struct Output {
    /// The text changed.
    pub changed: bool,
    /// The editor has the keyboard.
    pub focused: bool,
    /// The last character typed, this frame.
    pub typed: Option<char>,
    /// The caret, on the screen, when it is in view.
    pub caret: Option<Rect>,
    /// The character under the pointer, and where the pointer is.
    pub hover: Option<(usize, Pos2)>,
    /// Control+click (Command+click on a Mac): go to the definition of
    /// what is at this character.
    pub go_to: Option<usize>,
    /// The character under the pointer while Control (Command on a Mac)
    /// is held: a link there is underlined.
    pub link_hover: Option<usize>,
    /// A block was folded or opened.
    pub folded: bool,
    /// An entry of Project Memory was clicked at the end of its line.
    pub pin: Option<u64>,
    /// The pill of the request of this line was clicked: send it.
    pub http: Option<usize>,
    /// The code lens at this place of the list was clicked.
    pub lens: Option<usize>,
    /// A command chosen in the menu of a right click.
    pub command: Option<vyron_core::CommandId>,
    /// A word to add to one's own dictionary.
    pub spell_add: Option<String>,
}

/// The commands of the menu of a right click in the editor.
pub const MENU: [vyron_core::CommandId; 19] = {
    use vyron_core::CommandId as C;
    [
        C::GoToDefinition,
        C::PeekDefinition,
        C::GoToTypeDefinition,
        C::GoToImplementation,
        C::FindReferences,
        C::ShowIncomingCalls,
        C::ExplainWithAi,
        C::EditWithAssistant,
        C::DocumentWithAi,
        C::TestsWithAi,
        C::OptimizeWithAi,
        C::SimplifyWithAi,
        C::ShowAiTranslate,
        C::ProofreadWithAi,
        C::CopyWithColors,
        C::CopyAsMarkdown,
        C::CopyAppend,
        C::CutAppend,
        C::CopyLineLink,
    ]
};

/// The most columns laid out in one piece. A longer line (a minified file)
/// is laid out in pieces side by side, and only the pieces in view are
/// drawn: in one piece, a line of millions of characters would need more
/// triangles than the graphics card takes in one frame.
const PIECE: usize = 1024;
/// How long after a change of the text the caret moves because of it.
const TYPED_FOR: f64 = 0.15;

thread_local! {
    /// The part of the lines in view, from the left of the text, while an
    /// editor draws: the pieces of a long line far from it are not laid out.
    static VIEW_X: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
}

/// A piece of a laid-out line.
struct Piece {
    /// Its text laid out; none for a piece of a long line far out of view,
    /// which only keeps its place (the font is monospace).
    galley: Option<Arc<Galley>>,
    /// Where it starts, from the left of the line.
    x: f32,
    /// Its first column on screen.
    start: usize,
    /// Its width.
    width: f32,
    /// The width of a column, for a piece not laid out.
    char_w: f32,
}

impl Piece {
    /// Where a column of the piece is, from its left.
    fn x_in(&self, column: usize) -> f32 {
        match &self.galley {
            Some(g) => g.pos_from_cursor(CCursor::new(column)).min.x,
            None => column as f32 * self.char_w,
        }
    }

    /// The column of the piece at `x` from its left.
    fn column_in(&self, x: f32) -> usize {
        match &self.galley {
            Some(g) => g.cursor_from_pos(vec2(x, 0.0)).index.0,
            None => (x / self.char_w.max(1.0)).round().max(0.0) as usize,
        }
    }
}

/// One line, laid out: tabs are drawn as spaces up to the next tab stop.
struct Line {
    /// Its pieces, left to right: one for a line of usual length.
    pieces: Vec<Piece>,
    /// For each character of the line (and one past the end), its column on screen.
    columns: Vec<usize>,
    /// For a long line, its length: each character is one column, and
    /// `columns` stays empty.
    plain: Option<usize>,
}

impl Line {
    /// The piece holding a column on screen.
    fn piece_at(&self, shown: usize) -> &Piece {
        let k = self.pieces.partition_point(|p| p.start <= shown);
        &self.pieces[k.saturating_sub(1)]
    }

    fn x_of(&self, column: usize) -> f32 {
        let shown = match self.plain {
            Some(len) => column.min(len),
            None => self.columns[column.min(self.columns.len() - 1)],
        };
        let p = self.piece_at(shown);
        p.x + p.x_in(shown - p.start)
    }

    /// Its width.
    fn width(&self) -> f32 {
        self.pieces.last().map_or(0.0, |p| p.x + p.width)
    }

    /// Its height.
    fn height(&self) -> f32 {
        self.pieces
            .iter()
            .find_map(|p| p.galley.as_ref())
            .map_or(0.0, |g| g.size().y)
    }

    /// Draws it, its top left at `at`: only the pieces in view.
    fn paint(&self, painter: &egui::Painter, at: Pos2, color: Color32) {
        let clip = painter.clip_rect();
        for p in &self.pieces {
            let left = at.x + p.x;
            if left > clip.right() || left + p.width < clip.left() {
                continue;
            }
            if let Some(g) = &p.galley {
                painter.galley(pos2(left, at.y), g.clone(), color);
            }
        }
    }

    fn column_at(&self, x: f32) -> usize {
        let k = self.pieces.partition_point(|p| p.x <= x).saturating_sub(1);
        let p = &self.pieces[k];
        let shown = p.start + p.column_in(x - p.x);
        if let Some(len) = self.plain {
            return shown.min(len);
        }
        // The character whose column on screen is the nearest at or before it.
        match self.columns.binary_search(&shown) {
            Ok(i) => i,
            Err(i) => {
                // Inside a tab: the nearest side.
                let before = i.saturating_sub(1);
                if i < self.columns.len()
                    && shown - self.columns[before] > (self.columns[i] - shown)
                {
                    i
                } else {
                    before
                }
            }
        }
    }
}

/// A line laid out on its rows: one, or several when it is wrapped.
struct Laid {
    /// Each row: its first character, and its piece of the line.
    parts: Vec<(usize, Line)>,
    /// Where the rows after the first start, from the left of the text.
    indent: f32,
    /// The height of a row.
    row: f32,
    /// The characters of the line.
    len: usize,
}

impl Laid {
    /// The row of a character: a character where the line is cut starts
    /// the next row.
    fn part_of(&self, c: usize) -> usize {
        self.parts
            .partition_point(|(start, _)| *start <= c)
            .saturating_sub(1)
    }

    /// Where a row starts, from the left of the text.
    fn left(&self, k: usize) -> f32 {
        if k == 0 { 0.0 } else { self.indent }
    }

    /// The character after the last of a row.
    fn end_of(&self, k: usize) -> usize {
        self.parts.get(k + 1).map_or(self.len, |(start, _)| *start)
    }

    /// Where a character is, from the top left of the line.
    fn pos(&self, c: usize) -> egui::Vec2 {
        let k = self.part_of(c);
        let (start, line) = &self.parts[k];
        vec2(
            self.left(k) + line.x_of(c.saturating_sub(*start)),
            k as f32 * self.row,
        )
    }

    /// The pieces of the characters `a..b` on each row they are on: the
    /// left and the right of each, and how far down its row is. An empty
    /// range is where it is.
    fn pieces(&self, a: usize, b: usize) -> Vec<(f32, f32, f32)> {
        if a >= b {
            let p = self.pos(a);
            return vec![(p.x, p.x, p.y)];
        }
        let mut out = Vec::new();
        for (k, (start, line)) in self.parts.iter().enumerate() {
            let (lo, hi) = (a.max(*start), b.min(self.end_of(k)));
            if lo >= hi {
                continue;
            }
            out.push((
                self.left(k) + line.x_of(lo - start),
                self.left(k) + line.x_of(hi - start),
                k as f32 * self.row,
            ));
        }
        out
    }

    /// The character at `x` from the left of the text, on row `k` of the
    /// line. Past the end of a row that goes on, the last character of the
    /// row.
    fn column_at(&self, k: usize, x: f32) -> usize {
        let k = k.min(self.parts.len() - 1);
        let (start, line) = &self.parts[k];
        let c = start + line.column_at(x - self.left(k));
        if k + 1 < self.parts.len() {
            c.min(self.end_of(k).saturating_sub(1).max(*start))
        } else {
            c
        }
    }

    /// The widest row, from the left of the text.
    fn width(&self) -> f32 {
        self.parts
            .iter()
            .enumerate()
            .map(|(k, (_, line))| self.left(k) + line.width())
            .fold(0.0, f32::max)
    }

    /// The end of the last row: where what is written after the line goes.
    fn end(&self) -> egui::Vec2 {
        let k = self.parts.len() - 1;
        vec2(self.left(k) + self.parts[k].1.width(), k as f32 * self.row)
    }

    /// How many rows the line takes.
    fn rows(&self) -> usize {
        self.parts.len()
    }

    /// Draws the rows of the line, its top left at `at`.
    fn paint(&self, painter: &egui::Painter, at: Pos2, color: Color32) {
        for (k, (_, line)) in self.parts.iter().enumerate() {
            let y = at.y + k as f32 * self.row + (self.row - line.height()) / 2.0;
            line.paint(painter, pos2(at.x + self.left(k), y), color);
        }
    }
}

/// Lays a line out on its rows, cut at `breaks` (the first characters of
/// the rows after the first), those rows `indent` columns to the right.
#[allow(clippy::too_many_arguments)]
fn lay_out_rows(
    ui: &Ui,
    text: &str,
    tab_size: usize,
    font: &FontId,
    colors: &Palette,
    spans: &[Span],
    hints: &[crate::inlay::Hint],
    breaks: &[usize],
    indent: usize,
    (row, char_w): (f32, f32),
) -> Laid {
    if breaks.is_empty() && text.len() > highlight::LONG_LINE {
        let (line, len) = lay_out_long(ui, text, font, colors, spans);
        return Laid {
            parts: vec![(0, line)],
            indent: 0.0,
            row,
            len,
        };
    }
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    if breaks.is_empty() {
        return Laid {
            parts: vec![(0, lay_out(ui, text, tab_size, font, colors, spans, hints))],
            indent: 0.0,
            row,
            len,
        };
    }
    let tab = tab_size.max(1);
    let mut parts = Vec::with_capacity(breaks.len() + 1);
    let starts: Vec<usize> = std::iter::once(0).chain(breaks.iter().copied()).collect();
    // The column on screen where each row starts, for the tab stops.
    let mut col = 0;
    let mut at = 0;
    for (k, &start) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(len).min(len);
        while at < start {
            col += if chars[at] == '\t' {
                tab - col % tab
            } else {
                1
            };
            at += 1;
        }
        let piece: String = chars[start..end].iter().collect();
        let piece_spans: Vec<Span> = spans
            .iter()
            .filter(|s| s.end > start && s.start < end)
            .map(|s| Span {
                start: s.start.max(start) - start,
                end: s.end.min(end) - start,
                kind: s.kind,
            })
            .collect();
        let last = k + 1 == starts.len();
        let piece_hints: Vec<crate::inlay::Hint> = hints
            .iter()
            .filter(|h| h.column >= start && (h.column < end || last))
            .map(|h| crate::inlay::Hint {
                column: h.column - start,
                ..h.clone()
            })
            .collect();
        let line = lay_out_from(
            ui,
            &piece,
            tab_size,
            font,
            colors,
            &piece_spans,
            &piece_hints,
            col,
        );
        parts.push((start, line));
    }
    Laid {
        parts,
        indent: indent as f32 * char_w,
        row,
        len,
    }
}

/// Lays a long line out (a minified file): only its part in view, each
/// character one column (a tab is one space), without hints. Gives the line
/// and its length in characters.
fn lay_out_long(
    ui: &Ui,
    text: &str,
    font: &FontId,
    colors: &Palette,
    spans: &[Span],
) -> (Line, usize) {
    let len = text.chars().count();
    let char_w = ui.fonts_mut(|f| f.glyph_width(font, '0')).max(1.0);
    let (lo, hi) = long_window(char_w, len);
    let shown: String = text.chars().skip(lo).take(hi - lo).collect();
    (
        lay_out_window(ui, &shown, lo, len, font, colors, spans),
        len,
    )
}

/// A line to colour, or `None` for a line too long to be (see
/// [`highlight::LONG_LINE`]): it is not copied.
fn colorable(rope: &vyron_editor::Rope, line: usize) -> Option<String> {
    (rope.line_len(line) <= highlight::LONG_LINE).then(|| rope.line(line))
}

/// The columns of a long line laid out: those in view, and a piece on
/// each side.
fn long_window(char_w: f32, len: usize) -> (usize, usize) {
    let char_w = char_w.max(1.0);
    let (lo, hi) = match VIEW_X.with(|v| v.get()) {
        Some((left, right)) => (
            ((left / char_w).max(0.0) as usize).saturating_sub(PIECE),
            ((right / char_w).max(0.0) as usize + PIECE).min(len),
        ),
        None => (0, PIECE.min(len)),
    };
    (lo.min(hi), hi)
}

/// Lays out the part `shown` of a long line of `len` characters, from its
/// column `lo`: what is before and after it only takes its room. `spans`
/// are those of the whole line.
fn lay_out_window(
    ui: &Ui,
    shown: &str,
    lo: usize,
    len: usize,
    font: &FontId,
    colors: &Palette,
    spans: &[Span],
) -> Line {
    let char_w = ui.fonts_mut(|f| f.glyph_width(font, '0')).max(1.0);
    let shown: String = shown
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .collect();
    let hi = lo + shown.chars().count();
    let shown_spans: Vec<Span> = spans
        .iter()
        .filter(|s| s.end > lo && s.start < hi)
        .map(|s| Span {
            start: s.start.max(lo) - lo,
            end: s.end.min(hi) - lo,
            kind: s.kind,
        })
        .collect();
    let inner = lay_out_from(ui, &shown, 1, font, colors, &shown_spans, &[], 0);
    let before = lo as f32 * char_w;
    let mut pieces = Vec::with_capacity(inner.pieces.len() + 2);
    if lo > 0 {
        pieces.push(Piece {
            galley: None,
            x: 0.0,
            start: 0,
            width: before,
            char_w,
        });
    }
    let shown_width = inner.width();
    pieces.extend(inner.pieces.into_iter().map(|p| Piece {
        x: p.x + before,
        start: p.start + lo,
        ..p
    }));
    if hi < len {
        pieces.push(Piece {
            galley: None,
            x: before + shown_width,
            start: hi,
            width: (len - hi) as f32 * char_w,
            char_w,
        });
    }
    Line {
        pieces,
        columns: Vec::new(),
        plain: Some(len),
    }
}

/// Lays a line out, in the colors of its pieces.
fn lay_out(
    ui: &Ui,
    text: &str,
    tab_size: usize,
    font: &FontId,
    colors: &Palette,
    spans: &[Span],
    hints: &[crate::inlay::Hint],
) -> Line {
    lay_out_from(ui, text, tab_size, font, colors, spans, hints, 0)
}

/// Lays a piece of a line out, the piece starting at column `text_col` of
/// the line on screen (for the tab stops).
#[allow(clippy::too_many_arguments)]
fn lay_out_from(
    ui: &Ui,
    text: &str,
    tab_size: usize,
    font: &FontId,
    colors: &Palette,
    spans: &[Span],
    hints: &[crate::inlay::Hint],
    text_col: usize,
) -> Line {
    let italic = FontId::new(font.size, FontFamily::Name(MONO_ITALIC_FAMILY.into()));
    let mut job = LayoutJob::default();
    let mut piece = String::new();
    let mut kind = Kind::Text;
    let flush = |job: &mut LayoutJob, piece: &mut String, kind: Kind| {
        if piece.is_empty() {
            return;
        }
        let format = TextFormat {
            font_id: if kind.italic() {
                italic.clone()
            } else {
                font.clone()
            },
            color: colors.syntax(kind),
            ..Default::default()
        };
        job.append(piece, 0.0, format);
        piece.clear();
    };
    // A hint: smaller, grey, on a light background; the caret before it
    // stays before it.
    let hint_format = TextFormat {
        font_id: FontId::new(font.size * 0.88, font.family.clone()),
        color: colors.text_muted,
        background: colors.surface_alt,
        valign: egui::Align::Center,
        ..Default::default()
    };
    let mut hints = hints.iter().peekable();
    let mut columns = Vec::with_capacity(text.len() + 1);
    // The jobs of the pieces done, with their first columns.
    let mut done: Vec<(usize, LayoutJob)> = Vec::new();
    let mut piece_start = 0;
    // The column in the galley, hints counted, and the column of the text
    // alone, for the tab stops.
    let mut col = 0;
    let mut text_col = text_col;
    let mut s = 0;
    for (i, c) in text.chars().enumerate() {
        if col - piece_start >= PIECE {
            flush(&mut job, &mut piece, kind);
            done.push((piece_start, std::mem::take(&mut job)));
            piece_start = col;
        }
        let mut hinted = false;
        while let Some(h) = hints.next_if(|h| h.column <= i) {
            if !hinted {
                columns.push(col);
                hinted = true;
            }
            flush(&mut job, &mut piece, kind);
            append_hint(&mut job, h, &hint_format, font);
            col += h.text.chars().count();
        }
        while s < spans.len() && spans[s].end <= i {
            s += 1;
        }
        let k = match spans.get(s) {
            Some(span) if span.start <= i => span.kind,
            _ => Kind::Text,
        };
        if k != kind {
            flush(&mut job, &mut piece, kind);
            kind = k;
        }
        if !hinted {
            columns.push(col);
        }
        if c == '\t' {
            let width = tab_size - text_col % tab_size.max(1);
            piece.extend(std::iter::repeat_n(' ', width));
            col += width;
            text_col += width;
        } else {
            piece.push(c);
            col += 1;
            text_col += 1;
        }
    }
    flush(&mut job, &mut piece, kind);
    columns.push(col);
    // The hints after the last character.
    for h in hints {
        append_hint(&mut job, h, &hint_format, font);
    }
    if job.sections.is_empty() {
        job.append("", 0.0, TextFormat::simple(font.clone(), colors.text));
    }
    done.push((piece_start, job));
    let char_w = ui.fonts_mut(|f| f.glyph_width(font, '0'));
    // The part of the line in view, from its left, with a margin; all of
    // it for a line of a few pieces.
    let view = VIEW_X.with(|v| v.get()).filter(|_| done.len() > 4);
    let near = |x: f32, width: f32| {
        view.is_none_or(|(left, right)| {
            let margin = right - left;
            x + width >= left - margin && x <= right + margin
        })
    };
    let ends: Vec<usize> = done
        .iter()
        .skip(1)
        .map(|(start, _)| *start)
        .chain(std::iter::once(col))
        .collect();
    let mut x = 0.0;
    let pieces = done
        .into_iter()
        .zip(ends)
        .map(|((start, job), end)| {
            let guess = (end - start) as f32 * char_w;
            let galley = near(x, guess).then(|| ui.fonts_mut(|f| f.layout_job(job)));
            let width = galley.as_ref().map_or(guess, |g| g.size().x);
            let p = Piece {
                galley,
                x,
                start,
                width,
                char_w,
            };
            x += width;
            p
        })
        .collect();
    Line {
        pieces,
        columns,
        plain: None,
    }
}

/// Writes a hint in a line: grey words, or a square of a colour (its first
/// characters, on the colour) and a gap.
fn append_hint(job: &mut LayoutJob, h: &crate::inlay::Hint, format: &TextFormat, font: &FontId) {
    let Some(color) = h.swatch else {
        job.append(&h.text, 0.0, format.clone());
        return;
    };
    let square = TextFormat {
        font_id: FontId::new(font.size * crate::swatch::SCALE, font.family.clone()),
        color: Color32::TRANSPARENT,
        background: color,
        valign: egui::Align::Center,
        ..Default::default()
    };
    let gap = TextFormat {
        font_id: FontId::new(font.size * 0.45, font.family.clone()),
        color: Color32::TRANSPARENT,
        valign: egui::Align::Center,
        ..Default::default()
    };
    let mut chars = h.text.chars();
    let last = chars.next_back().map(String::from).unwrap_or_default();
    job.append(chars.as_str(), 0.0, square);
    job.append(&last, 0.0, gap);
}

/// The most lines that stay at the top of the view.
const STICKY: usize = 5;

/// The width of the minimap.
pub const MINIMAP: f32 = 92.0;
/// The narrowest editor that shows the minimap.
pub const MINIMAP_FROM: f32 = 560.0;

/// The number of a line in the gutter, from 1; with relative numbers,
/// how far it is from the line of the caret, which keeps its own.
fn gutter_number(line: usize, caret: usize, relative: bool) -> usize {
    if relative && line != caret {
        line.abs_diff(caret)
    } else {
        line + 1
    }
}

/// The caret drawn in its shape, from the thin line at its place.
fn caret_shape(line: Rect, style: vyron_settings::CursorStyle, char_w: f32) -> Rect {
    use vyron_settings::CursorStyle;
    let x = line.center().x;
    match style {
        CursorStyle::Line => line,
        CursorStyle::Block => Rect::from_min_max(
            pos2(x, line.min.y + 1.0),
            pos2(x + char_w, line.max.y - 1.0),
        ),
        CursorStyle::Underline => Rect::from_min_max(
            pos2(x, line.max.y - 3.0),
            pos2(x + char_w, line.max.y - 1.0),
        ),
    }
}

/// The height of a line, times that of the font, kept within reason.
fn line_spacing(asked: f32) -> f32 {
    if asked.is_finite() && asked > 0.0 {
        asked.clamp(1.0, 2.5)
    } else {
        1.12
    }
}

/// The lines kept in view above and below the caret: as asked, up to 20,
/// and never so many that the caret could not move inside a short view.
fn surrounding_lines(asked: usize, height: f32, row: f32) -> usize {
    let rows = if row > 0.0 && height.is_finite() {
        (height / row).floor().max(0.0) as usize
    } else {
        0
    };
    asked.min(20).min(rows.saturating_sub(1) / 2)
}

/// Shows a document in the editor.
pub fn show(
    ui: &mut Ui,
    doc: &mut Document,
    options: Options,
    colors: &Palette,
    label: &str,
) -> Output {
    doc.view.conflicts.update(&doc.buffer);
    let font = FontId::monospace(options.font_size);
    let (row, char_w) = ui.fonts_mut(|f| (f.row_height(&font), f.glyph_width(&font, '0')));
    let row = (row * line_spacing(options.line_height)).ceil();
    let lines = doc.buffer.rope().len_lines();
    let digits = lines.to_string().len().max(3);
    // The column of the folds, between the numbers and the text.
    let fold_w = (char_w * 1.8).round();
    // The column of the breakpoints, after the marks of Git.
    let point_w = (char_w * 1.9).round();
    let gutter = if options.line_numbers {
        (digits as f32 + 3.0) * char_w + fold_w + point_w
    } else {
        char_w * 1.5 + fold_w + point_w
    };
    let tab = doc.buffer.indent.tab_size.max(1);
    let id = id(doc.id, options.pane);
    let language = doc.language;
    let mut output = Output::default();

    // The folds and the breakpoints follow the text; a caret never stays
    // in a hidden line.
    doc.breakpoints
        .follow(doc.buffer.rope(), doc.buffer.version());
    doc.bookmarks
        .follow(doc.buffer.rope(), doc.buffer.version());
    doc.pins.follow(doc.buffer.rope(), doc.buffer.version());
    reveal_carets(doc, tab);
    // With word wrap, the width of the text in columns: the long lines are
    // cut to it, and nothing scrolls to the side.
    let avail = ui.available_rect_before_wrap();
    let want_cols = options.word_wrap.then(|| {
        let map = if options.minimap && avail.width() > 420.0 {
            MINIMAP
        } else {
            0.0
        };
        ((avail.width() - map - gutter - char_w - 14.0) / char_w).max(0.0) as usize
    });
    let mut folds = rows_for(doc, want_cols, tab);
    let wrap_cols = doc.view.wrap.columns();
    let rows = folds.rows(lines);
    // The hints of the server; while the text has changed since they came,
    // none on the lines of the carets, where they would be out of place.
    let inlay = options.inlay_hints.then(|| doc.view.inlay.clone());
    let stale_lines: Vec<usize> = match &inlay {
        Some(h) if h.version != Some(doc.buffer.version()) => doc
            .buffer
            .selections()
            .iter()
            .map(|s| doc.buffer.rope().char_to_line(s.head))
            .collect(),
        _ => Vec::new(),
    };
    // The colors of the server; while the text has changed since they
    // came, only when no line was added or removed, and not on the lines
    // of the carets.
    let semantic = options.semantic.then(|| doc.view.semantic.clone());
    let semantic_lines: Vec<usize> = doc
        .buffer
        .selections()
        .iter()
        .map(|s| doc.buffer.rope().char_to_line(s.head))
        .collect();
    let version = doc.buffer.version();
    let lines_now = doc.buffer.rope().len_lines();
    let semantic_of = |line: usize| -> Option<&crate::semantic::Semantic> {
        let s = semantic.as_ref()?;
        match s.version {
            Some((v, _)) if v == version => Some(s),
            Some((_, n)) if n == lines_now && !semantic_lines.contains(&line) => Some(s),
            _ => None,
        }
    };
    let colored = |line: usize, spans: Vec<highlight::Span>| -> Vec<highlight::Span> {
        match semantic_of(line) {
            Some(s) => crate::semantic::overlay(&spans, &s.of_line(line)),
            None => spans,
        }
    };
    let hints_of = |line: usize| -> &[crate::inlay::Hint] {
        match &inlay {
            Some(h) if !stale_lines.contains(&line) => h.of_lines(line, line),
            _ => &[],
        }
    };
    // The colours written in the code, as hints of a square.
    let style = doc
        .path
        .as_deref()
        .is_some_and(vyron_insight::colors::is_style);
    let swatches = |text: &str| -> Vec<crate::swatch::Found> {
        if options.color_swatches && text.len() <= highlight::LONG_LINE {
            crate::swatch::found(text, style)
        } else {
            Vec::new()
        }
    };
    // A line laid out on its rows: cut where it wraps.
    let lay = |ui: &Ui, text: &str, spans: &[Span], hints: &[crate::inlay::Hint]| -> Laid {
        let found = swatches(text);
        let merged;
        let hints = if found.is_empty() {
            hints
        } else {
            merged = crate::swatch::with_hints(hints, &found);
            merged.as_slice()
        };
        let (breaks, indent) = match wrap_cols {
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
            &font,
            colors,
            spans,
            hints,
            &breaks,
            indent,
            (row, char_w),
        )
    };
    // A long line (a minified file), without word wrap: laid out from its
    // part in view, the rest of it never copied. Gives also that part and
    // its first column.
    let lay_long = |ui: &Ui, rope: &vyron_editor::Rope, line: usize, spans: &[Span]| {
        if wrap_cols.is_some() {
            return None;
        }
        let len = rope.line_len(line);
        if len <= highlight::LONG_LINE {
            return None;
        }
        let (lo, hi) = long_window(char_w, len);
        let start = rope.line_to_char(line);
        let shown = rope.slice(start + lo, start + hi);
        let laid = Laid {
            parts: vec![(0, lay_out_window(ui, &shown, lo, len, &font, colors, spans))],
            indent: 0.0,
            row,
            len,
        };
        Some((laid, shown, lo))
    };

    // Drawn on its card, of `colors.background`: the text area is not
    // painted again in the same colour.
    let full = ui.available_rect_before_wrap();
    // In a narrow editor (a small screen, a split, the panels open), the
    // text keeps the room of the minimap.
    let minimap_width = if options.minimap && full.width() >= MINIMAP_FROM {
        MINIMAP
    } else {
        0.0
    };
    let editor_rect = Rect::from_min_max(full.min, pos2(full.max.x - minimap_width, full.max.y));
    // An id of its own, whatever is around it: its scroll stays when the
    // editor is split or joined, or its side changes.
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .scope_id(Id::unique(("vyron-editor-area", doc.id, options.pane)))
            .max_rect(editor_rect),
    );

    // Changed elsewhere (completion, formatting, another split...): the
    // colours are read again from the first line changed, not from the top.
    doc.view
        .highlight
        .follow(doc.buffer.version(), doc.buffer.rope());

    let mut area = ScrollArea::both()
        .id_salt(("vyron-editor-scroll", doc.id, options.pane))
        .auto_shrink(false);
    if doc.view.scroll_lines != 0 && doc.view.scroll_to.is_none() {
        let by = doc.view.scroll_lines as f32 * row;
        doc.view.scroll_to = Some((doc.view.scroll_y + by).max(0.0));
    }
    doc.view.scroll_lines = 0;
    let view_h = doc.view.page_height;
    // Half a page up or down: the text and the caret move as much, so the
    // caret stays at its place in the view.
    let halves = std::mem::take(&mut doc.view.half_pages);
    if halves != 0 && view_h > 0.0 && rows > 0 {
        let half = ((view_h / row / 2.0).floor() as isize).max(1);
        let by = halves * half;
        let line = doc.buffer.rope().char_to_line(doc.buffer.selection().head);
        let r = (folds.row_of(line) as isize + by).clamp(0, rows as isize - 1) as usize;
        let (_, column) = doc.buffer.caret_position();
        let at = doc.buffer.position_at(folds.line_of(r), column);
        doc.buffer.set_caret(at, false);
        let most = (rows as f32 * row - view_h).max(0.0);
        doc.view.scroll_to = Some((doc.view.scroll_y + by as f32 * row).clamp(0.0, most));
    }
    // The caret's line brought to the middle, the top or the bottom.
    if let Some(step) = doc.view.recenter.take()
        && view_h > 0.0
    {
        let head = doc.buffer.selection().head;
        let y = folds.row_of(doc.buffer.rope().char_to_line(head)) as f32 * row;
        let top = match step {
            0 => y - (view_h - row) / 2.0,
            1 => y,
            _ => y - view_h + row,
        };
        doc.view.scroll_to = Some(top.max(0.0));
    }
    // The caret put in the middle, at the top or at the bottom of the
    // view, its column kept.
    if let Some(step) = doc.view.caret_in_view.take()
        && view_h > 0.0
        && rows > 0
    {
        let first = (doc.view.scroll_y / row).ceil() as usize;
        let last = (((doc.view.scroll_y + view_h) / row).floor() as usize)
            .saturating_sub(1)
            .min(rows - 1);
        let first = first.min(last);
        let r = match step {
            0 => (first + last) / 2,
            1 => first,
            _ => last,
        };
        let line = folds.line_of(r);
        let (_, column) = doc.buffer.caret_position();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
        doc.view.caret_in_view_last = Some((at, doc.buffer.version(), step));
    }
    if let Some(y) = doc.view.scroll_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    let scrolled = area.show_viewport(&mut child, |ui, viewport| {
        VIEW_X.with(|v| v.set(Some((viewport.min.x - gutter, viewport.max.x - gutter))));
        let width = if wrap_cols.is_some() {
            viewport.width()
        } else {
            (gutter + doc.view.max_width + char_w * 8.0).max(viewport.width())
        };
        let size = vec2(
            width,
            rows as f32 * row + (viewport.height() - row * 2.0).max(0.0),
        );
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let response = ui
            .interact(rect, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Text);
        // A right click on a word spelled wrong: its suggestions first.
        if response.secondary_clicked() {
            doc.view.spell_menu = None;
            if options.spell
                && let Some(pos) = response.interact_pointer_pos()
            {
                let r = (((pos.y - rect.min.y) / row).floor().max(0.0) as usize).min(rows - 1);
                let line = folds.line_of(r);
                let rope = doc.buffer.rope();
                let text = rope.line(line);
                let state = doc
                    .view
                    .highlight
                    .start_of(line, language, |i| colorable(rope, i));
                let (spans, _) = highlight::spans(&text, language, state);
                let laid = lay(ui, &text, &[], hints_of(line));
                let column = laid.column_at(r - folds.row_of(line), pos.x - rect.min.x - gutter);
                doc.view.spell_menu =
                    crate::spell::menu_at(&text, &spans, language, column, rope.line_to_char(line));
            }
        }
        let mut spell_fix: Option<(std::ops::Range<usize>, String)> = None;
        if let Some(t) = options.strings {
            let spell_menu = doc.view.spell_menu.clone();
            response.context_menu(|ui| {
                if let Some(m) = &spell_menu {
                    if m.suggestions.is_empty() {
                        ui.label(egui::RichText::new(t.sp_no_suggestion).weak());
                    }
                    for s in m.suggestions.iter().take(6) {
                        if ui.button(egui::RichText::new(s).strong()).clicked() {
                            spell_fix = Some((m.range.clone(), s.clone()));
                            ui.close();
                        }
                    }
                    if ui
                        .button(vyron_core::i18n::fill(t.sp_add, &[&m.word]))
                        .clicked()
                    {
                        output.spell_add = Some(m.word.clone());
                        ui.close();
                    }
                    ui.separator();
                }
                for (i, c) in MENU.iter().enumerate() {
                    if i == 2 || *c == vyron_core::CommandId::CopyWithColors {
                        ui.separator();
                    }
                    if ui.button(t.command(*c)).clicked() {
                        output.command = Some(*c);
                        ui.close();
                    }
                }
            });
        }
        if let Some((range, with)) = spell_fix {
            // Only if the word is still there.
            let rope = doc.buffer.rope();
            let still = doc.view.spell_menu.as_ref().is_some_and(|m| {
                range.end <= rope.len_chars() && rope.slice(range.start, range.end) == m.word
            });
            if still {
                doc.buffer.apply_edits(&[(range, with)]);
                output.changed = true;
            }
            doc.view.spell_menu = None;
        }
        doc.view.page_height = viewport.height();
        let origin = pos2(rect.min.x + gutter, rect.min.y);

        // ── Pointer ───────────────────────────────────────────────
        let row_at = |y: f32| (((y - origin.y) / row).floor().max(0.0) as usize).min(rows - 1);
        let line_at = |y: f32| folds.line_of(row_at(y));

        // ── Sticky scroll: the first lines of the blocks the top of the
        // view is in stay there, over the text.
        let top_y = rect.min.y + viewport.min.y;
        let sticky: Vec<usize> = if options.sticky_scroll && viewport.min.y > 0.5 && rows > 1 {
            let first_row = (viewport.min.y / row).floor() as usize;
            let key = (doc.buffer.version(), first_row, rows);
            match &doc.view.sticky {
                Some((k, chain)) if *k == key => chain.clone(),
                _ => {
                    let rope = doc.buffer.rope();
                    let mut chain: Vec<usize> = Vec::new();
                    // The lines that stay cover rows: the blocks are those of
                    // the first line under them.
                    for _ in 0..3 {
                        let under = folds.line_of((first_row + chain.len()).min(rows - 1));
                        let mut next = doc.view.enclosing.of(rope, under, tab);
                        next.truncate(STICKY);
                        if next == chain {
                            break;
                        }
                        chain = next;
                    }
                    doc.view.sticky = Some((key, chain.clone()));
                    chain
                }
            }
        } else {
            doc.view.sticky = None;
            Vec::new()
        };
        let sticky_bottom = top_y + sticky.len() as f32 * row;
        let in_sticky = |pos: Pos2| pos.y < sticky_bottom;
        let position_at = |ui: &Ui, doc: &Document, pos: Pos2| {
            let line = line_at(pos.y);
            let rope = doc.buffer.rope();
            let laid = match lay_long(ui, rope, line, &[]) {
                Some((laid, _, _)) => laid,
                None => lay(ui, &rope.line(line), &[], hints_of(line)),
            };
            let k = row_at(pos.y).saturating_sub(folds.row_of(line));
            let column = laid.column_at(k, pos.x - origin.x);
            doc.buffer.rope().line_to_char(line) + column
        };
        // The marks of Git, at the left of the margin: a click opens the
        // card of the block.
        let marks_x = rect.min.x + viewport.min.x;
        let hunks = doc.git.hunks.clone();
        let hunk_at = |pos: Pos2| -> Option<usize> {
            if pos.x > marks_x + 11.0 || hunks.is_empty() {
                return None;
            }
            let line = line_at(pos.y);
            let y_in = (pos.y - origin.y) / row - row_at(pos.y) as f32;
            hunks.iter().position(|h| {
                h.new.contains(&line)
                    || h.new.is_empty()
                        && (h.new.start == line && y_in < 0.35
                            || h.new.start == line + 1 && y_in > 0.65)
            })
        };
        if let Some(pos) = response.hover_pos()
            && hunk_at(pos).is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if !ui.input(|i| i.pointer.any_down()) && doc.git.open.is_none() {
                egui::Tooltip::always_open(
                    ui.ctx().clone(),
                    ui.layer_id(),
                    id.with("marks-tip"),
                    egui::PopupAnchor::Pointer,
                )
                .show(|ui| ui.label(options.gutter_help));
            }
        }
        let mut on_mark = false;
        let visible_left_of = |rect: Rect, viewport: Rect| rect.min.x + viewport.min.x;
        if let Some(pos) = response.interact_pointer_pos()
            && ui.input(|i| i.pointer.primary_pressed())
            && let Some(i) = hunk_at(pos)
        {
            on_mark = true;
            doc.git.open = if doc.git.open == Some(i) {
                None
            } else {
                Some(i)
            };
            let h = &hunks[i];
            let end = h.new.end.max(h.new.start + 1) - 1;
            let bottom = origin.y + (folds.row_of(end) + folds.count(end)) as f32 * row;
            let screen = ui.clip_rect();
            doc.git.card_at = pos2(marks_x + 14.0, bottom.min(screen.max.y - 40.0) + 4.0);
        }
        // The column of the breakpoints: a click puts one or takes it away.
        let points_x = marks_x + 11.0;
        let on_points = |pos: Pos2| pos.x >= points_x && pos.x < points_x + point_w;
        if let Some(pos) = response.interact_pointer_pos()
            && !on_mark
            && on_points(pos)
            && ui.input(|i| i.pointer.primary_pressed())
        {
            on_mark = true;
            doc.breakpoints.toggle(line_at(pos.y));
            ui.ctx().request_repaint();
        }
        // The column of the folds: a click folds or opens the block of the line.
        let fold_x = visible_left_of(rect, viewport) + gutter - char_w * 0.5 - fold_w;
        let on_folds = |pos: Pos2| pos.x >= fold_x && pos.x < fold_x + fold_w;
        let mut fold_click = None;
        if let Some(pos) = response.interact_pointer_pos()
            && !on_mark
            && on_folds(pos)
            && ui.input(|i| i.pointer.primary_pressed())
        {
            let line = line_at(pos.y);
            if folds.folded_at(line).is_some() || fold::foldable(doc.buffer.rope(), line, tab) {
                on_mark = true;
                fold_click = Some(line);
            }
        }
        // A square of a colour: its picker opens.
        if options.color_swatches
            && let Some(pos) = response.interact_pointer_pos()
            && !on_mark
            && !in_sticky(pos)
            && pos.x >= origin.x
            && ui.input(|i| i.pointer.primary_pressed())
        {
            let line = line_at(pos.y);
            let text = doc.buffer.rope().line(line);
            let found = swatches(&text);
            if !found.is_empty() {
                let laid = lay(ui, &text, &[], hints_of(line));
                let top = origin.y + folds.row_of(line) as f32 * row;
                let size = vec2(char_w * 2.0 * crate::swatch::SCALE + 2.0, row);
                let hit = found.iter().find(|f| {
                    let p = laid.pos(f.column);
                    Rect::from_min_size(pos2(origin.x + p.x - 1.0, top + p.y), size).contains(pos)
                });
                if let Some(f) = hit {
                    on_mark = true;
                    let now = ui.input(|i| i.time);
                    let start = doc.buffer.rope().line_to_char(line);
                    doc.view.color_pick = Some(crate::swatch::Pick::new(
                        f,
                        start,
                        doc.buffer.version(),
                        pos + vec2(6.0, row * 0.8),
                        now,
                    ));
                }
            }
        }
        // A click on a line that stays at the top goes there.
        if let Some(pos) = response.interact_pointer_pos()
            && !on_mark
            && in_sticky(pos)
            && ui.input(|i| i.pointer.primary_pressed())
        {
            on_mark = true;
            let k = (((pos.y - top_y) / row).floor().max(0.0) as usize).min(sticky.len() - 1);
            let line = sticky[k];
            let text = doc.buffer.rope().line(line);
            let column = text.chars().take_while(|c| c.is_whitespace()).count();
            let at = doc.buffer.position_at(line, column);
            doc.buffer.set_caret(at, false);
            // The line where it was, under the lines around it.
            doc.view.scroll_to = Some((folds.row_of(line) as f32 - k as f32) * row);
            response.request_focus();
            ui.ctx().request_repaint();
        }
        // The column under the pointer, even past the end of the line.
        let column_at = |pos: Pos2| ((pos.x - origin.x) / char_w).round().max(0.0) as usize;
        let pressed = ui.input(|i| i.pointer.primary_pressed());
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        if let Some(pos) = response.interact_pointer_pos().filter(|_| !on_mark) {
            if response.triple_clicked() && !alt {
                doc.buffer.select_line(line_at(pos.y));
            } else if response.double_clicked() && !alt {
                let at = position_at(ui, doc, pos);
                doc.buffer.select_word_at(at);
            } else if pressed && (response.is_pointer_button_down_on() || response.clicked()) {
                // (A quick tap can press and release within one frame.)
                let at = position_at(ui, doc, pos);
                if alt && shift {
                    // A column: one selection on each line.
                    let from = (line_at(pos.y), column_at(pos));
                    doc.view.drag = Drag::Column(from.0, from.1);
                    doc.buffer.select_columns(from, from);
                } else if alt {
                    doc.view.drag = Drag::Caret;
                    doc.buffer.toggle_caret(at);
                } else {
                    let selected = doc.buffer.selection().range();
                    let command = ui.input(|i| i.modifiers.command);
                    if !shift
                        && !command
                        && doc.buffer.caret_count() == 1
                        && selected.start < at
                        && at < selected.end
                    {
                        // In the selection: it may be carried elsewhere.
                        doc.view.drag = Drag::Move(selected.start, selected.end);
                    } else {
                        doc.view.drag = Drag::Text;
                        doc.buffer.set_caret(at, shift);
                        if command && !shift {
                            output.go_to = Some(at);
                        }
                    }
                }
                response.request_focus();
            } else if response.dragged() {
                match doc.view.drag {
                    Drag::Text => {
                        let at = position_at(ui, doc, pos);
                        doc.buffer.set_caret(at, true);
                    }
                    Drag::Column(line, column) => {
                        doc.buffer
                            .select_columns((line, column), (line_at(pos.y), column_at(pos)));
                    }
                    Drag::Caret => {}
                    Drag::Move(..) => {
                        doc.view.drop_at = Some(position_at(ui, doc, pos));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                }
                doc.view.scroll_to_caret = !matches!(doc.view.drag, Drag::Move(..));
            }
            doc.view.last_activity = ui.input(|i| i.time);
        }
        if let Drag::Move(from, to) = doc.view.drag {
            if response.drag_stopped() {
                // Let go: the text goes there; Ctrl (Option) copies it.
                let copy = ui.input(|i| {
                    if cfg!(target_os = "macos") {
                        i.modifiers.alt
                    } else {
                        i.modifiers.ctrl
                    }
                });
                if let Some(at) = doc.view.drop_at.take()
                    && doc.buffer.move_text(from..to, at, copy)
                {
                    output.changed = true;
                }
                doc.view.drag = Drag::Text;
            } else if response.clicked() {
                // A click in the selection, without a drag: the caret.
                if let Some(pos) = response.interact_pointer_pos() {
                    let at = position_at(ui, doc, pos);
                    doc.buffer.set_caret(at, false);
                }
                doc.view.drop_at = None;
                doc.view.drag = Drag::Text;
            }
        }
        // A file of the explorer held over the text with Shift: a line shows
        // where it would go; let go, it is written there as the language
        // wants it (`<img>`, `![…](…)`, `import`…), its path alone with Alt
        // too. Without Shift, it opens (see the view).
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        let file_held = shift
            && response
                .dnd_hover_payload::<crate::files::Dragged>()
                .is_some();
        if file_held && let Some(pos) = ui.ctx().pointer_latest_pos() {
            doc.view.drop_at = Some(position_at(ui, doc, pos));
        }
        if shift
            && let Some(dropped) = response.dnd_release_payload::<crate::files::Dragged>()
            && let Some(pos) = ui.ctx().pointer_latest_pos()
        {
            let at = position_at(ui, doc, pos);
            let from = doc
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default();
            let text = if alt {
                vyron_core::paths::relative(&from, &dropped.0)
            } else {
                vyron_core::paths::dropped(doc.language, &from, &dropped.0)
            };
            let n = text.chars().count();
            doc.buffer.replace_with_caret(at..at, &text, n);
            doc.view.drop_at = None;
            output.changed = true;
            response.request_focus();
        } else if !file_held && !matches!(doc.view.drag, Drag::Move(..)) {
            doc.view.drop_at = None;
        }
        if response.clicked() {
            response.request_focus();
        }
        if let Some(pos) = response.hover_pos()
            && pos.x >= origin.x
            && pos.y < origin.y + rows as f32 * row
            && !in_sticky(pos)
        {
            let at = position_at(ui, doc, pos);
            let line = line_at(pos.y);
            // Past the end of the line, nothing is under the pointer.
            let end = doc.buffer.rope().line_to_char(line) + doc.buffer.rope().line_len(line);
            if at < end || at == end && pos.x < origin.x + char_w {
                output.hover = Some((at, pos));
            }
            if ui.input(|i| i.modifiers.command) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                output.link_hover = Some(at);
            }
        }

        // ── Keyboard ──────────────────────────────────────────────
        let focused = response.has_focus();
        output.focused = focused;
        if focused {
            // Escape never takes the keys away from the text: with several
            // carets it brings back one, with a selection it lets it go,
            // with a suggestion it leaves it, and else it does nothing.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
            let page = ((viewport.height() / row).floor() as usize)
                .saturating_sub(1)
                .max(1);
            let events = ui.input(|i| i.events.clone());
            let before = doc.buffer.version();
            let caret_before = doc.buffer.selection();
            doc.buffer.indent_paste = options.indent_on_paste;
            for event in events {
                if let Event::Text(t) = &event {
                    output.typed = t.chars().last();
                }
                handle(ui, doc, &event, page, options.auto_close, &folds, wrap_cols);
            }
            output.changed = doc.buffer.version() != before;
            if output.changed {
                // An edit opens the block it reaches into.
                reveal_carets(doc, tab);
                folds = rows_for(doc, want_cols, tab);
            } else if let Some((first, last)) = folds.hidden_range(doc.buffer.caret_position().0) {
                // A move into a folded block steps over it.
                let rope = doc.buffer.rope();
                let at = if doc.buffer.selection().head >= caret_before.head
                    && last + 1 < rope.len_lines()
                {
                    rope.line_to_char(last + 1)
                } else {
                    rope.line_to_char(first - 1) + rope.line_len(first - 1)
                };
                let extend = !doc.buffer.selection().is_empty();
                doc.buffer.set_caret(at, extend);
            }
            if !output.changed {
                output.typed = None;
            }
            if output.changed {
                // Only the lines from the change on are colored again.
                doc.view
                    .highlight
                    .follow(doc.buffer.version(), doc.buffer.rope());
            }
            if output.changed || doc.buffer.selection() != caret_before {
                doc.view.scroll_to_caret = true;
                doc.view.last_activity = ui.input(|i| i.time);
            }
        }

        // ── Painting ──────────────────────────────────────────────
        let painter = ui.painter_at(viewport.translate(rect.min.to_vec2()));
        // The text may have changed with the keys.
        let lines = doc.buffer.rope().len_lines();
        let rows = folds.rows(lines).max(1);
        let first_row = (viewport.min.y / row).floor().max(0.0) as usize;
        let last_row = ((viewport.max.y / row).ceil() as usize + 1).min(rows);
        let first = folds.line_of(first_row.min(rows - 1));
        let last = folds.line_of(last_row.saturating_sub(1)) + 1;
        doc.view.shown = first..last;
        let selection = doc.buffer.selection();
        let range = selection.range();
        let (caret_line, caret_col) = doc.buffer.caret_position();
        // With several carets, each is drawn; the main one is the one the
        // view follows.
        let selections = doc.buffer.selections();
        let many = selections.len() > 1;
        let mut caret_lines: Vec<usize> = selections
            .iter()
            .map(|s| doc.buffer.rope().char_to_line(s.head))
            .collect();
        caret_lines.dedup();
        let visible_left = rect.min.x + viewport.min.x;
        let visible_right = rect.min.x + viewport.max.x;

        // The line where the program stopped.
        if let Some(l) = options.debug_line.filter(|l| (first..last).contains(l))
            && !folds.is_hidden(l)
        {
            let y = origin.y + folds.row_of(l) as f32 * row;
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(visible_left, y),
                    pos2(visible_right, y + folds.count(l) as f32 * row),
                ),
                0.0,
                colors.warning.gamma_multiply(0.16),
            );
        }
        // The two sides of the conflicts of a merge.
        let conflicts = doc.view.conflicts.list.clone();
        if !conflicts.is_empty() {
            for l in (first..last).filter(|l| !folds.is_hidden(*l)) {
                if let Some(tint) = crate::conflict::tint(&conflicts, l, colors) {
                    let y = origin.y + folds.row_of(l) as f32 * row;
                    painter.rect_filled(
                        Rect::from_min_max(
                            pos2(visible_left, y),
                            pos2(visible_right, y + folds.count(l) as f32 * row),
                        ),
                        0.0,
                        tint,
                    );
                }
            }
        }
        if options.highlight_current_line {
            for &l in caret_lines.iter().filter(|l| (first..last).contains(*l)) {
                let y = origin.y + folds.row_of(l) as f32 * row;
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(visible_left, y),
                        pos2(visible_right, y + folds.count(l) as f32 * row),
                    ),
                    0.0,
                    colors.line_highlight,
                );
            }
        }

        // The rulers: a thin line down the view at each column chosen.
        let ruler = mix(colors.background, colors.text_muted, 0.28);
        for &col in options.rulers.iter().filter(|c| **c > 0) {
            let x = (origin.x + f32::from(col) * char_w).round() + 0.5;
            if x > visible_left + gutter && x < visible_right {
                let top = rect.min.y + viewport.min.y;
                painter.line_segment(
                    [pos2(x, top), pos2(x, top + viewport.height())],
                    Stroke::new(1.0, ruler),
                );
            }
        }

        let rope = doc.buffer.rope();
        let mut state = doc
            .view
            .highlight
            .start_of(first.min(lines - 1), language, |i| colorable(rope, i));
        let guide = mix(colors.background, colors.text_muted, 0.2);
        let guide_now = mix(colors.background, colors.text_muted, 0.6);
        let mut indent = 0;
        // The guide of the block the caret is in, lit.
        let active_guide = if options.indent_guides {
            let key = (doc.buffer.version(), caret_line, tab);
            match &doc.view.active_guide {
                Some((k, guide)) if *k == key => *guide,
                _ => {
                    let guide = fold::active_guide(
                        |l| fold::indentation(&rope.line(l), tab),
                        lines,
                        caret_line,
                        tab,
                    );
                    doc.view.active_guide = Some((key, guide));
                    guide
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
        let lit = mix(colors.background, colors.accent, 0.16);
        let blank = mix(colors.background, colors.text_muted, 0.5);
        let link = if ui.input(|i| i.modifiers.command) {
            doc.view.link.clone()
        } else {
            None
        };
        let found = doc.view.found.clone();
        let found_current = doc.view.found_current;
        let found_scope = doc.view.found_scope.clone();
        let scope_tint = colors.accent.gamma_multiply(0.07);
        let found_lit = mix(colors.background, colors.warning, 0.22);
        let found_now = mix(colors.background, colors.warning, 0.42);
        let frame = mix(colors.background, colors.accent, 0.7);
        let mut caret_rect = None;
        let mut other_carets = Vec::new();
        let marks = doc.view.marks.clone();
        let blame = doc.view.blame.clone();
        let values = std::mem::take(&mut doc.view.inline_values);
        let mut blame_hover = None;
        let mut fold_pills = Vec::new();
        let pins = std::mem::take(&mut doc.pins.marks);
        let mut pin_pills = Vec::new();
        let http_lines: Vec<usize> = if doc.language == vyron_core::Language::Http {
            let version = doc.buffer.version();
            let buffer = &doc.buffer;
            doc.http.lines(|| buffer.text(), version).to_vec()
        } else {
            Vec::new()
        };
        let mut http_pills = Vec::new();
        let lenses = options.code_lens.then(|| doc.view.lens.clone());
        let mut lens_pills = Vec::new();
        // The suggestion of the assistant, after the one caret.
        let ghost = doc
            .view
            .ghost
            .clone()
            .filter(|(at, _)| !many && *at == selection.head && !folds.is_hidden(caret_line));
        let mut expected = first;
        let mut next_row = folds.row_of(first);
        while next_row < last_row {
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
            let y = origin.y + r as f32 * row;
            // A long line: its part in view only, from its column
            // `first_col`; not coloured, nor its words checked.
            let (laid, text, first_col, spans, long) =
                match lay_long(ui, rope, line, &colored(line, Vec::new())) {
                    Some((laid, shown, first_col)) => {
                        doc.view.highlight.note(line + 1, state);
                        (laid, shown, first_col, Vec::new(), true)
                    }
                    None => {
                        let text = rope.line(line);
                        let (spans, next) = highlight::spans(&text, language, state);
                        doc.view.highlight.note(line + 1, next);
                        state = next;
                        let spans = colored(line, spans);
                        let laid = lay(ui, &text, &spans, hints_of(line));
                        (laid, text, 0, spans, false)
                    }
                };
            doc.view.max_width = doc.view.max_width.max(laid.width());
            let height = laid.rows() as f32 * row;
            // The cells of the characters `a..b`, on each of their rows.
            let cells = |a: usize, b: usize| -> Vec<Rect> {
                laid.pieces(a, b)
                    .into_iter()
                    .map(|(x0, x1, dy)| {
                        Rect::from_min_max(
                            pos2(origin.x + x0 - 1.0, y + dy + 1.0),
                            pos2(origin.x + x1 + 1.0, y + dy + row - 1.0),
                        )
                    })
                    .collect()
            };
            // A line under the characters `a..b`, `up` over the bottom of
            // their rows.
            let under = |a: usize, b: usize, up: f32| -> Vec<[Pos2; 2]> {
                laid.pieces(a, b)
                    .into_iter()
                    .map(|(x0, x1, dy)| {
                        let base = y + dy + row - up;
                        [pos2(origin.x + x0, base), pos2(origin.x + x1, base)]
                    })
                    .collect()
            };

            // Indentation guides.
            if options.indent_guides {
                let lead;
                let lead = if long {
                    let start = rope.line_to_char(line);
                    lead = rope.slice(start, start + PIECE);
                    &lead
                } else {
                    &text
                };
                if let Some(cols) = fold::indentation(lead, tab) {
                    indent = cols;
                }
                for level in 0..indent.div_ceil(tab) {
                    if level * tab >= indent {
                        break;
                    }
                    let x = (origin.x + (level * tab) as f32 * char_w).round() + 0.5;
                    let lit = active_guide.is_some_and(|(col, top, bottom)| {
                        col == level * tab && (top..=bottom).contains(&line)
                    });
                    let color = if lit { guide_now } else { guide };
                    painter
                        .line_segment([pos2(x, y), pos2(x, y + height)], Stroke::new(1.0, color));
                }
            }

            // Selections.
            let start = rope.line_to_char(line);
            let len = laid.len;
            let end = start + len;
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
                if many && *s != selection && (start..=end).contains(&s.head) {
                    let at = origin + laid.pos(s.head - start) + vec2(0.0, y - origin.y);
                    other_carets.push(Rect::from_min_max(
                        pos2(at.x - 1.0, at.y),
                        pos2(at.x + 1.0, at.y + row),
                    ));
                }
            }

            // The spaces and tabs: dots and arrows, everywhere or where
            // selected.
            if options.render_whitespace || !picked.is_empty() {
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

            // The part of the text the search keeps to.
            if let Some(scope) = &found_scope
                && scope.start <= end
                && scope.end > start
            {
                let (a, b) = (scope.start.max(start) - start, scope.end.min(end) - start);
                for cell in cells(a, b.max(a)) {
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
                    let now = found_current == Some(first_match + k);
                    for cell in cells(m.start.max(start) - start, m.end.min(end) - start) {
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

            // The other places of the word under the caret.
            if let Some(word) = &word {
                let chars: Vec<char> = text.chars().collect();
                for at in matching::occurrences(&chars, word) {
                    let at = at + first_col;
                    for cell in cells(at, at + word.len()) {
                        painter.rect_filled(cell, 3.0, lit);
                    }
                }
            }
            // The other places of the text selected.
            if let Some(piece) = &chosen {
                let chars: Vec<char> = text.chars().collect();
                for at in matching::places(&chars, piece) {
                    let at = at + first_col;
                    if start + at == range.start {
                        continue;
                    }
                    for cell in cells(at, at + piece.len()) {
                        painter.rect_filled(cell, 3.0, lit);
                    }
                }
            }
            // The places of the symbol; a frame where it is given a value.
            if let Some(symbol) = &symbol {
                for m in crate::symbol_marks::Marks::of_line(symbol, line) {
                    for cell in cells(m.start, m.end) {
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
            // The names that can change, underlined.
            if let Some(s) = semantic_of(line) {
                for m in s.mutable_of(line) {
                    let color = mix(colors.background, colors.syntax(m.kind), 0.55);
                    for segment in under(m.start, m.end, 2.5) {
                        painter.line_segment(segment, Stroke::new(1.0, color));
                    }
                }
            }
            // The link under the pointer, Control held.
            if let Some((l, r)) = &link
                && *l == line
            {
                for segment in under(r.start, r.end, 2.0) {
                    painter.line_segment(segment, Stroke::new(1.0, colors.accent));
                }
            }
            // The brackets that match.
            for &(l, c) in &brackets {
                if l == line {
                    for cell in cells(c, c + 1) {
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

            laid.paint(&painter, pos2(origin.x, y), colors.text);

            // A folded block: what it hides, in a pill; a click opens it.
            // What follows the line goes after its last row.
            let tail_at = laid.end();
            let mut tail = tail_at.x;
            let ty = y + tail_at.y;
            if let Some(end) = folded_to {
                let closer = rope.line(end);
                let closer = closer.trim();
                let shown = if closer.starts_with(['}', ']', ')']) {
                    format!("⋯ {closer}")
                } else {
                    "⋯".to_owned()
                };
                let galley = painter.layout_no_wrap(
                    shown,
                    FontId::monospace(options.font_size * 0.92),
                    colors.text_muted,
                );
                let pill = Rect::from_min_size(
                    pos2(origin.x + tail + char_w * 0.6, ty + 2.0),
                    vec2(galley.size().x + char_w * 1.4, row - 4.0),
                );
                painter.rect_filled(pill, 4.0, mix(colors.background, colors.accent, 0.14));
                painter.galley(
                    pill.center() - galley.size() / 2.0,
                    galley,
                    colors.text_muted,
                );
                tail += pill.width() + char_w * 0.6;
                fold_pills.push((line, pill));
            }

            // A request of a file of HTTP requests: a pill to send it.
            if http_lines.binary_search(&line).is_ok() {
                let galley = painter.layout_no_wrap(
                    format!("{}  {}", vyron_panel::icons::PLAY, options.http_send),
                    FontId::proportional(options.font_size * 0.8),
                    colors.success,
                );
                let pill = Rect::from_min_size(
                    pos2(origin.x + tail + char_w * 2.0, ty + 2.0),
                    vec2(galley.size().x + char_w * 1.6, row - 4.0),
                );
                painter.rect_filled(pill, 6.0, mix(colors.background, colors.success, 0.14));
                painter.galley(
                    pos2(
                        pill.min.x + char_w * 0.8,
                        pill.center().y - galley.size().y / 2.0,
                    ),
                    galley,
                    colors.success,
                );
                tail += pill.width() + char_w * 2.0;
                http_pills.push((line, pill));
            }

            // The code lenses of the line: run, references, implementations.
            if let Some(lenses) = &lenses {
                let mut gap = char_w * 2.0;
                for (at, lens) in lenses.of_line(line) {
                    let Some(command) = &lens.command else {
                        continue;
                    };
                    let run = command.command.ends_with("runSingle");
                    let color = if run {
                        colors.success
                    } else {
                        colors.text_muted
                    };
                    let galley = painter.layout_no_wrap(
                        command.title.trim().to_owned(),
                        FontId::proportional(options.font_size * 0.8),
                        color,
                    );
                    let pill = Rect::from_min_size(
                        pos2(origin.x + tail + gap, ty + 2.0),
                        vec2(galley.size().x + char_w * 1.6, row - 4.0),
                    );
                    let tint = if run { colors.success } else { colors.accent };
                    painter.rect_filled(pill, 6.0, mix(colors.background, tint, 0.1));
                    painter.galley(
                        pos2(
                            pill.min.x + char_w * 0.8,
                            pill.center().y - galley.size().y / 2.0,
                        ),
                        galley,
                        color,
                    );
                    tail += gap + pill.width();
                    gap = char_w * 0.6;
                    lens_pills.push((at, pill, command.title.trim().to_owned()));
                }
            }

            // The entries of Project Memory pinned to the line, in pills.
            let first_pin = pins.partition_point(|p| p.line < line);
            for p in pins[first_pin..].iter().take_while(|p| p.line == line) {
                let color = crate::memory::kind_color(p.kind, colors);
                let mut shown: String = p.title.chars().take(60).collect();
                if p.title.chars().count() > 60 {
                    shown.push('…');
                }
                let galley = painter.layout_no_wrap(
                    format!("{}  {shown}", crate::memory::kind_icon(p.kind)),
                    FontId::proportional(options.font_size * 0.8),
                    mix(colors.background, color, 0.9),
                );
                let pill = Rect::from_min_size(
                    pos2(origin.x + tail + char_w * 2.0, ty + 2.0),
                    vec2(galley.size().x + char_w * 1.6, row - 4.0),
                );
                painter.rect_filled(pill, 6.0, mix(colors.background, color, 0.13));
                painter.galley(
                    pos2(
                        pill.min.x + char_w * 0.8,
                        pill.center().y - galley.size().y / 2.0,
                    ),
                    galley,
                    colors.text,
                );
                tail += pill.width() + char_w * 2.0;
                pin_pills.push((p.id, pill, p.title.clone(), p.body.clone()));
            }

            // The problems of the language server: a wave under their text,
            // and the first one written at the end of the line.
            let line_start = rope.line_to_char(line);
            let line_end = line_start + laid.len;
            // Nothing is written at the end of the line of a suggestion.
            let mut told = ghost.is_some() && line == caret_line;
            for m in marks.iter() {
                if m.range.start > line_end {
                    break;
                }
                let on_line = m.range.end >= line_start
                    && (m.range.end > line_start || m.range.start == m.range.end);
                if !on_line {
                    continue;
                }
                let color = crate::lsp::severity_color(m.severity, colors);
                let a = m.range.start.max(line_start) - line_start;
                let b = m.range.end.min(line_end) - line_start;
                for [p0, p1] in under(a, b, 2.5) {
                    let (x0, mut x1, base) = (p0.x, p1.x, p0.y);
                    if x1 - x0 < char_w {
                        x1 = x0 + char_w;
                    }
                    if m.severity == vyron_lsp::proto::Severity::Hint {
                        painter.line_segment(
                            [pos2(x0, base + 1.0), pos2(x1, base + 1.0)],
                            Stroke::new(1.0, mix(colors.background, color, 0.6)),
                        );
                    } else {
                        let mut points = Vec::new();
                        let mut x = x0;
                        let mut up = true;
                        while x < x1 {
                            points.push(pos2(x, if up { base - 1.2 } else { base + 1.2 }));
                            x += 2.0;
                            up = !up;
                        }
                        points.push(pos2(x1, base));
                        painter.add(egui::Shape::line(points, Stroke::new(1.0, color)));
                    }
                }
                if options.inline_problems
                    && !told
                    && m.severity <= vyron_lsp::proto::Severity::Warning
                    && m.range.start >= line_start
                {
                    told = true;
                    let first = m.message.lines().next().unwrap_or_default();
                    let mut shown: String = first.chars().take(120).collect();
                    if first.chars().count() > 120 {
                        shown.push('…');
                    }
                    painter.text(
                        pos2(origin.x + tail + char_w * 3.0, ty + row / 2.0),
                        Align2::LEFT_CENTER,
                        shown,
                        FontId::proportional(options.font_size * 0.82),
                        mix(colors.background, color, 0.75),
                    );
                }
            }

            // The words of prose spelled wrong: a dotted wave.
            if options.spell && !long {
                for r in crate::spell::mistakes(&text, &spans, language) {
                    for [p0, p1] in under(r.start, r.end, 2.0) {
                        let (x0, x1, base) = (p0.x, p1.x, p0.y);
                        let mut points = Vec::new();
                        let mut x = x0;
                        let mut up = true;
                        while x < x1 {
                            points.push(pos2(x, if up { base - 1.0 } else { base + 1.0 }));
                            x += 2.5;
                            up = !up;
                        }
                        points.push(pos2(x1, base));
                        painter.add(egui::Shape::line(points, Stroke::new(1.0, colors.info)));
                    }
                }
            }

            // While debugging: the values of the variables of the line.
            if !told && let Ok(i) = values.binary_search_by_key(&line, |(l, _)| *l) {
                told = true;
                let galley = painter.layout_no_wrap(
                    values[i].1.clone(),
                    FontId::monospace(options.font_size * 0.82),
                    mix(colors.background, colors.warning, 0.8),
                );
                let pos = pos2(
                    origin.x + tail + char_w * 3.0,
                    ty + (row - galley.size().y) / 2.0,
                );
                let back = Rect::from_min_size(pos, galley.size()).expand2(vec2(5.0, 1.0));
                painter.rect_filled(back, 4.0, colors.warning.gamma_multiply(0.10));
                painter.galley(pos, galley, colors.text);
            }

            // Who last changed the line of the caret, unless a problem is
            // written there.
            if !told
                && let Some((at, said, details)) = &blame
                && *at == line
            {
                let galley = painter.layout_no_wrap(
                    said.clone(),
                    FontId::proportional(options.font_size * 0.8),
                    mix(colors.background, colors.text_muted, 0.6),
                );
                let pos = pos2(
                    origin.x + tail + char_w * 4.0,
                    ty + (row - galley.size().y) / 2.0,
                );
                blame_hover = Some((Rect::from_min_size(pos, galley.size()), details.clone()));
                painter.galley(pos, galley, colors.text_muted);
            }

            if line == caret_line {
                let at = laid.pos(caret_col);
                let (x, y) = (origin.x + at.x, y + at.y);
                caret_rect = Some(Rect::from_min_max(pos2(x - 1.0, y), pos2(x + 1.0, y + row)));
            }
            // Where the text dragged would go.
            if let Some(drop) = doc.view.drop_at
                && (file_held || matches!(doc.view.drag, Drag::Move(..)))
                && (start..=end).contains(&drop)
            {
                let at = laid.pos(drop - start);
                let (x, y) = (origin.x + at.x, y + at.y);
                painter.line_segment(
                    [pos2(x, y + 1.0), pos2(x, y + row - 1.0)],
                    Stroke::new(2.0, colors.accent),
                );
            }
        }

        doc.view.inline_values = values;
        doc.pins.marks = pins;

        // The suggestion: its first line after the caret, the others under
        // it, over the text, in grey; a mark says Tab takes it.
        if let (Some((_, text)), Some(caret)) = (&ghost, caret_rect) {
            let italic = FontId::new(
                options.font_size,
                FontFamily::Name(MONO_ITALIC_FAMILY.into()),
            );
            let grey = mix(colors.background, colors.text_muted, 0.9);
            let spaces = " ".repeat(tab);
            let mut end = caret.min;
            for (k, piece) in text.split('\n').enumerate() {
                let piece = piece.replace('\t', &spaces);
                let galley = painter.layout_no_wrap(piece, italic.clone(), grey);
                let (x, y) = if k == 0 {
                    (caret.max.x, caret.min.y)
                } else {
                    (origin.x, caret.min.y + k as f32 * row)
                };
                if k > 0 {
                    // The text under it is hidden while it is shown.
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x - char_w * 0.5, y), pos2(visible_right, y + row)),
                        0.0,
                        colors.background,
                    );
                }
                let pos = pos2(x, y + (row - galley.size().y) / 2.0);
                end = pos2(x + galley.size().x, y);
                painter.galley(pos, galley, grey);
            }
            let tip = painter.layout_no_wrap(
                options.suggestion_hint.to_owned(),
                FontId::proportional(options.font_size * 0.72),
                colors.text_muted,
            );
            let pill = Rect::from_min_size(
                pos2(end.x + char_w * 1.2, end.y + 3.0),
                vec2(tip.size().x + char_w * 1.2, row - 6.0),
            );
            painter.rect_filled(pill, 4.0, mix(colors.background, colors.accent, 0.16));
            painter.galley(pill.center() - tip.size() / 2.0, tip, colors.text_muted);
        }
        if let Some((area, details)) = blame_hover {
            ui.interact(area, id.with("blame"), Sense::hover())
                .on_hover_text(details);
        }
        for (line, pill) in http_pills {
            let r = ui
                .interact(pill, id.with(("http-pill", line)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, options.http_send));
            if r.clicked() {
                output.http = Some(line);
            }
        }
        for (at, pill, title) in lens_pills {
            let r = ui
                .interact(pill, id.with(("lens-pill", at)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
            if r.clicked() {
                output.lens = Some(at);
            }
        }
        for (pin, pill, title, body) in pin_pills {
            let mut r = ui
                .interact(pill, id.with(("pin-pill", pin)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
            r = if body.is_empty() {
                r.on_hover_text(options.pin_hint)
            } else {
                r.on_hover_ui(|ui| {
                    ui.set_max_width(420.0);
                    ui.label(body);
                    ui.label(egui::RichText::new(options.pin_hint).small().weak());
                })
            };
            if r.clicked() {
                output.pin = Some(pin);
            }
        }
        for (line, pill) in fold_pills {
            let r = ui
                .interact(pill, id.with(("fold-pill", line)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                fold_click = Some(line);
            }
        }

        // Gutter, over the text when it is scrolled to the side.
        let gutter_rect = Rect::from_min_max(
            pos2(visible_left, rect.min.y + viewport.min.y),
            pos2(
                visible_left + gutter - char_w * 0.5,
                rect.min.y + viewport.max.y,
            ),
        );
        painter.rect_filled(gutter_rect, 0.0, colors.background);
        let in_gutter = response
            .hover_pos()
            .is_some_and(|pos| pos.x < visible_left + gutter);
        let gutter_font = FontId::monospace(options.font_size * 0.86);
        let main_line = doc.buffer.caret_position().0;
        for r in first_row..last_row {
            let line = folds.line_of(r);
            if folds.row_of(line) != r {
                continue; // The rows a long line goes on over.
            }
            let y = origin.y + r as f32 * row + row / 2.0;
            if options.line_numbers {
                let color = if caret_lines.contains(&line) {
                    colors.gutter_active
                } else {
                    colors.gutter
                };
                let number = gutter_number(line, main_line, options.relative_numbers);
                painter.text(
                    pos2(visible_left + gutter - char_w * 1.6 - fold_w, y),
                    Align2::RIGHT_CENTER,
                    number.to_string(),
                    gutter_font.clone(),
                    color,
                );
            }
            // The arrows of the folds: always on a folded block, on the
            // others while the pointer is in the margin.
            let folded = folds.folded_at(line).is_some();
            if folded || in_gutter && fold::foldable(rope, line, tab) {
                let hot = response
                    .hover_pos()
                    .is_some_and(|pos| on_folds(pos) && (pos.y - y).abs() <= row / 2.0);
                let color = if hot {
                    colors.text
                } else if folded {
                    colors.accent
                } else {
                    colors.text_muted
                };
                painter.text(
                    pos2(fold_x + fold_w / 2.0, y),
                    Align2::CENTER_CENTER,
                    if folded {
                        vyron_panel::icons::CHEVRON_RIGHT
                    } else {
                        vyron_panel::icons::CHEVRON_DOWN
                    },
                    FontId::proportional(options.font_size * 0.9),
                    color,
                );
            }
        }
        if response.hover_pos().is_some_and(on_folds) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        // The breakpoints: red dots; a hollow one where the debugger could
        // not place it; a pale one under the pointer, where a click puts one.
        let points_x = visible_left + 11.0;
        let radius = (point_w * 0.27).min(row * 0.3);
        let hovered = response
            .hover_pos()
            .filter(|&p| p.x >= points_x && p.x < points_x + point_w)
            .map(|p| folds.line_of(row_at(p.y)));
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if !ui.input(|i| i.pointer.any_down()) {
                egui::Tooltip::always_open(
                    ui.ctx().clone(),
                    ui.layer_id(),
                    id.with("points-tip"),
                    egui::PopupAnchor::Pointer,
                )
                .show(|ui| ui.label(options.breakpoint_help));
            }
        }
        for r in first_row..last_row {
            let line = folds.line_of(r);
            if folds.row_of(line) != r {
                continue;
            }
            let center = pos2(
                points_x + point_w / 2.0,
                origin.y + r as f32 * row + row / 2.0,
            );
            if doc.bookmarks.has(line) {
                // A bookmark: a ribbon with a notch, under the dot.
                let (w, h) = (radius * 1.1, row * 0.34);
                let x = center.x - w / 2.0;
                let points = vec![
                    pos2(x, center.y - h),
                    pos2(x + w, center.y - h),
                    pos2(x + w, center.y + h),
                    pos2(x + w / 2.0, center.y + h * 0.45),
                    pos2(x, center.y + h),
                ];
                painter.add(egui::Shape::Path(egui::epaint::PathShape {
                    points,
                    closed: true,
                    fill: colors.info,
                    stroke: Stroke::NONE.into(),
                }));
            }
            let mark = doc.breakpoints.marks.iter().find(|m| m.line == line);
            match mark {
                Some(m) if m.verified == Some(false) => {
                    painter.circle_stroke(center, radius, Stroke::new(1.5, colors.text_muted));
                }
                Some(_) => {
                    painter.circle_filled(center, radius, colors.error);
                }
                None if hovered == Some(line) => {
                    painter.circle_filled(center, radius, colors.error.gamma_multiply(0.35));
                }
                None => {}
            }
            if options.debug_line == Some(line) {
                // An arrow over the dot: the program is here.
                let (w, h) = (radius * 1.5, radius * 1.1);
                let tip = center + vec2(w, 0.0);
                let points = vec![
                    center + vec2(-w, -h),
                    center + vec2(w * 0.2, -h),
                    tip,
                    center + vec2(w * 0.2, h),
                    center + vec2(-w, h),
                ];
                painter.add(egui::Shape::convex_polygon(
                    points,
                    colors.warning,
                    Stroke::NONE,
                ));
            }
        }

        // The lines changed since the last commit: a bar for added (green)
        // and modified (blue) lines, a notch where lines were deleted.
        for (i, h) in hunks.iter().enumerate() {
            if h.new.end.max(h.new.start + 1) < first || h.new.start > last {
                continue;
            }
            let top = |line: usize| origin.y + folds.row_of(line) as f32 * row;
            let open = doc.git.open == Some(i);
            let x = marks_x + 3.0;
            let width = if open { 4.0 } else { 3.0 };
            match h.kind {
                vyron_git::HunkKind::Added | vyron_git::HunkKind::Modified => {
                    let color = if h.kind == vyron_git::HunkKind::Added {
                        colors.success
                    } else {
                        colors.info
                    };
                    let y0 = top(h.new.start) + 1.0;
                    let end = h.new.end.max(h.new.start + 1) - 1;
                    let y1 = top(end) + folds.count(end) as f32 * row - 1.0;
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x, y0), pos2(x + width, y1)),
                        1.5,
                        color,
                    );
                }
                vyron_git::HunkKind::Deleted => {
                    let y = top(h.new.start);
                    let s = if open { 5.0 } else { 4.0 };
                    painter.add(egui::Shape::convex_polygon(
                        vec![pos2(x, y - s), pos2(x + s + 1.0, y), pos2(x, y + s)],
                        colors.error,
                        Stroke::NONE,
                    ));
                }
            }
        }

        // Caret: it glides to where it goes.
        if let Some(caret) = caret_rect {
            if ui.clip_rect().intersects(caret) {
                output.caret = Some(caret);
            }
            let target = caret.min - origin;
            // It glides when it is moved, not when it moves on as one types:
            // a glide of one character is not seen, and costs frames at each
            // key. The text laid out again can still move it a frame or two
            // after the change: that is part of the typing too.
            let version = doc.buffer.version();
            let now = ui.input(|i| i.time);
            if doc.view.caret_version.0 != version {
                doc.view.caret_version = (version, now);
            }
            let typed = now - doc.view.caret_version.1 < TYPED_FOR;
            let at = if options.smooth_caret {
                let ctx = ui.ctx();
                let time = if typed { 0.0 } else { 0.075 };
                vec2(
                    ctx.animate_value_with_time(id.with("caret-x"), target.x, time),
                    ctx.animate_value_with_time(id.with("caret-y"), target.y, time),
                )
            } else {
                target
            };
            let shape = |r: Rect| caret_shape(r, options.cursor_style, char_w);
            let shown = shape(Rect::from_min_size(origin + at, caret.size()));
            // A block lets the character under it be read.
            let fill = match options.cursor_style {
                vyron_settings::CursorStyle::Block => colors.caret.gamma_multiply(0.55),
                _ => colors.caret,
            };
            let since = now - doc.view.last_activity;
            let on = !options.cursor_blink || since < 0.6 || (since * 1.6).fract() < 0.55;
            if focused && on {
                painter.rect_filled(shown, 1.0, fill);
                for other in &other_carets {
                    painter.rect_filled(shape(*other), 1.0, fill);
                }
            } else if !focused {
                painter.rect_stroke(
                    shown.shrink2(vec2(0.5, 0.0)),
                    0.0,
                    Stroke::new(1.0, colors.text_muted),
                    egui::StrokeKind::Inside,
                );
            }
            if focused && options.cursor_blink {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(300));
            }
            if doc.view.scroll_to_caret {
                // Not under the lines that stay at the top.
                // Lines kept in view around it, but not while the mouse
                // selects: the text would run away under the pointer.
                let lines = if ui.input(|i| i.pointer.any_down()) {
                    1
                } else {
                    surrounding_lines(options.cursor_surrounding_lines, viewport.height(), row)
                };
                let mut wanted = caret.expand2(vec2(char_w * 4.0 + gutter, row * lines as f32));
                wanted.min.y -= sticky.len() as f32 * row;
                // Not past the text: at its end, the lines kept below do not
                // exist, and the text would be asked to scroll at each key.
                let wanted = wanted.intersect(rect);
                // As one types, the text follows at once, like the caret: an
                // animation at each key draws frames for a few pixels.
                if typed {
                    ui.scroll_to_rect_animation(wanted, None, egui::style::ScrollAnimation::none());
                } else {
                    ui.scroll_to_rect(wanted, None);
                }
                doc.view.scroll_to_caret = false;
            }
            if focused {
                ui.output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput {
                        purpose: Default::default(),
                        rect,
                        cursor_rect: caret,
                        should_interrupt_composition: false,
                    })
                });
            }
        } else if doc.view.scroll_to_caret {
            // Far from the view: the caret comes to its middle.
            let y = origin.y + folds.row_of(caret_line) as f32 * row;
            ui.scroll_to_rect(
                Rect::from_min_size(pos2(origin.x, y), vec2(1.0, row)),
                Some(egui::Align::Center),
            );
            doc.view.scroll_to_caret = false;
        }

        if !sticky.is_empty() {
            let band = Rect::from_min_max(
                pos2(visible_left, top_y),
                pos2(visible_right, sticky_bottom),
            );
            painter.rect_filled(band, 0.0, colors.background);
            let hovered = response
                .hover_pos()
                .filter(|p| band.contains(*p))
                .map(|p| ((p.y - top_y) / row).floor() as usize);
            let rope = doc.buffer.rope();
            for (k, &line) in sticky.iter().enumerate() {
                let y = top_y + k as f32 * row;
                let cell = Rect::from_min_max(pos2(visible_left, y), pos2(visible_right, y + row));
                let tint = if hovered == Some(k) { 0.08 } else { 0.035 };
                painter.rect_filled(cell, 0.0, mix(colors.background, colors.text, tint));
                let state = doc
                    .view
                    .highlight
                    .start_of(line, language, |i| colorable(rope, i));
                let text = rope.line(line);
                let (spans, _) = highlight::spans(&text, language, state);
                let spans = colored(line, spans);
                let laid = lay_out(ui, &text, tab, &font, colors, &spans, hints_of(line));
                laid.paint(
                    &painter,
                    pos2(origin.x, y + (row - laid.height()) / 2.0),
                    colors.text,
                );
                // Its number, in the margin.
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(visible_left, y),
                        pos2(visible_left + gutter - char_w * 0.5, y + row),
                    ),
                    0.0,
                    mix(colors.background, colors.text, tint),
                );
                if options.line_numbers {
                    painter.text(
                        pos2(visible_left + gutter - char_w * 1.6 - fold_w, y + row / 2.0),
                        Align2::RIGHT_CENTER,
                        (line + 1).to_string(),
                        FontId::monospace(options.font_size * 0.86),
                        colors.gutter_active,
                    );
                }
            }
            // A shade under them.
            for k in 0..5 {
                let alpha = ((5 - k) as f32 * 10.0) as u8;
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(visible_left, sticky_bottom + k as f32),
                        vec2(visible_right - visible_left, 1.0),
                    ),
                    0.0,
                    Color32::from_black_alpha(alpha),
                );
            }
            if hovered.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }

        if let Some(line) = fold_click {
            toggle_fold(doc, tab, line);
            output.folded = true;
            ui.ctx().request_repaint();
        }

        response.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, label));
    });
    VIEW_X.with(|v| v.set(None));
    ui.allocate_rect(full, Sense::hover());
    if crate::swatch::show_picker(ui, doc, colors, id) {
        output.changed = true;
    }

    // A shade under the top edge once the text is scrolled.
    let offset = scrolled.state.clamped_offset();
    doc.view.scroll_y = offset.y;
    if offset.y > 0.5 {
        let painter = ui.painter_at(editor_rect);
        let shade = (offset.y / 40.0).min(1.0);
        for k in 0..6 {
            let alpha = ((6 - k) as f32 * 9.0 * shade) as u8;
            painter.rect_filled(
                Rect::from_min_size(
                    editor_rect.min + vec2(0.0, k as f32),
                    vec2(editor_rect.width(), 1.0),
                ),
                0.0,
                Color32::from_black_alpha(alpha),
            );
        }
    }

    if minimap_width > 0.0 {
        let map = Rect::from_min_max(pos2(editor_rect.max.x, full.min.y), full.max);
        minimap(
            ui,
            doc,
            map,
            Scroll {
                pane: options.pane,
                offset: offset.y,
                view: scrolled.inner_rect.height(),
                content: scrolled.content_size.y,
                row,
                folds: &folds,
            },
            colors,
        );
    }
    // The whole file in one strip, at the right edge: what changed, what
    // is found, what is wrong, and where the carets are.
    let strip_right = if minimap_width > 0.0 {
        full.max.x
    } else {
        editor_rect.max.x
    };
    let strip = Rect::from_min_max(
        pos2(strip_right - OVERVIEW, full.min.y),
        pos2(strip_right, full.max.y),
    );
    overview(ui, doc, strip, &folds, colors);
    // A click on the strip brings that part of the file to the middle; a
    // drag still goes to the scroll bar under it.
    let hit = ui.interact(strip, id.with("overview"), Sense::click());
    if hit.clicked()
        && let Some(pos) = hit.interact_pointer_pos()
    {
        let lines = doc.buffer.rope().len_lines();
        let fraction = ((pos.y - strip.top()) / strip.height()).clamp(0.0, 1.0);
        let target = fraction * folds.rows(lines) as f32;
        let view = scrolled.inner_rect.height();
        let most = (scrolled.content_size.y - view).max(0.0);
        doc.view.scroll_to = Some((target * row - view / 2.0).clamp(0.0, most));
        ui.ctx().request_repaint();
    }
    output
}

/// The width of the strip of the whole file.
const OVERVIEW: f32 = 7.0;

/// Where the marks of the whole file go in the strip, in three lanes: the
/// changes since the last commit, the matches of the search, the problems.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tick {
    /// From the top of the strip, 0 to 1, and how far down it goes.
    from: f32,
    to: f32,
    /// 0: changes, 1: matches, 2: problems, 3: a caret (all the width).
    lane: u8,
    color: Color32,
}

/// The marks of the strip of the whole file.
fn ticks(doc: &Document, rows: &Rows, colors: &Palette) -> Vec<Tick> {
    let rope = doc.buffer.rope();
    let lines = rope.len_lines();
    let total = rows.rows(lines).max(1) as f32;
    let at = |line: usize| rows.row_of(line.min(lines - 1)) as f32 / total;
    let span = |first: usize, last: usize| {
        let to = (rows.row_of(last.min(lines - 1)) + rows.count(last.min(lines - 1))) as f32;
        (at(first), to / total)
    };
    let mut out = Vec::new();
    for h in doc.git.hunks.iter() {
        let (color, (from, to)) = match h.kind {
            vyron_git::HunkKind::Added => (
                colors.success,
                span(h.new.start, h.new.end.max(h.new.start + 1) - 1),
            ),
            vyron_git::HunkKind::Modified => (
                colors.info,
                span(h.new.start, h.new.end.max(h.new.start + 1) - 1),
            ),
            vyron_git::HunkKind::Deleted => (colors.error, (at(h.new.start), at(h.new.start))),
        };
        out.push(Tick {
            from,
            to,
            lane: 0,
            color,
        });
    }
    // Many matches: one mark a line is enough.
    let mut last = usize::MAX;
    for m in doc.view.found.iter().take(20_000) {
        let line = rope.char_to_line(m.start.min(rope.len_chars()));
        if line != last {
            last = line;
            let (from, to) = span(line, line);
            out.push(Tick {
                from,
                to,
                lane: 1,
                color: colors.warning,
            });
        }
    }
    // The errors over the warnings.
    let mut marks: Vec<&crate::lsp::Mark> = doc.view.marks.iter().collect();
    marks.sort_by_key(|m| std::cmp::Reverse(m.severity));
    for m in marks {
        if m.severity > vyron_lsp::proto::Severity::Warning {
            continue;
        }
        let line = rope.char_to_line(m.range.start.min(rope.len_chars()));
        let (from, to) = span(line, line);
        out.push(Tick {
            from,
            to,
            lane: 2,
            color: crate::lsp::severity_color(m.severity, colors),
        });
    }
    for s in doc.buffer.selections() {
        let line = rope.char_to_line(s.head);
        let (from, _) = span(line, line);
        out.push(Tick {
            from,
            to: from,
            lane: 3,
            color: colors.text,
        });
    }
    out
}

/// Draws the strip of the whole file.
fn overview(ui: &Ui, doc: &Document, strip: Rect, rows: &Rows, colors: &Palette) {
    let ticks = ticks(doc, rows, colors);
    if ticks.is_empty() {
        return;
    }
    let painter = ui.painter_at(strip);
    let lane = strip.width() / 3.0;
    for t in ticks {
        let y0 = strip.top() + t.from * strip.height();
        let y1 = (strip.top() + t.to * strip.height()).max(y0 + 2.0);
        let (x0, x1) = if t.lane == 3 {
            (strip.left(), strip.right())
        } else {
            let x = strip.left() + f32::from(t.lane) * lane;
            (x, x + lane - 0.5)
        };
        let (y0, y1) = if t.lane == 3 {
            (y0, y0 + 1.5)
        } else {
            (y0, y1)
        };
        painter.rect_filled(
            Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)),
            0.0,
            t.color.gamma_multiply(if t.lane == 3 { 0.7 } else { 0.85 }),
        );
    }
}

/// What the minimap was drawn for.
#[derive(Debug, Clone, PartialEq)]
pub struct MinimapKey {
    version: u64,
    language: vyron_core::Language,
    first: usize,
    last: usize,
    size: egui::Vec2,
    colors: [Color32; 3],
}

/// The minimap as last drawn: it is drawn again only when something changed.
#[derive(Debug, Clone)]
pub struct Minimap {
    key: MinimapKey,
    mesh: egui::Mesh,
    regions: Vec<(f32, String)>,
}

/// Where the editor is scrolled to.
struct Scroll<'a> {
    pane: usize,
    offset: f32,
    view: f32,
    content: f32,
    row: f32,
    /// The rows: the minimap shows every line, folded or not, on one row.
    folds: &'a Rows,
}

/// The whole file in small: the code as strokes in its colors, the names
/// of its sections, and the part on screen. A click or a drag scrolls there.
fn minimap(ui: &mut Ui, doc: &mut Document, map: Rect, scroll: Scroll<'_>, colors: &Palette) {
    const LINE: f32 = 2.0;
    const CHAR: f32 = 1.1;
    let lines = doc.buffer.rope().len_lines();
    let painter = ui.painter_at(map);
    painter.line_segment(
        [map.left_top(), map.left_bottom()],
        Stroke::new(1.0, mix(colors.background, colors.border, 0.6)),
    );
    let fits = (map.height() / LINE).floor() as usize;
    let max_offset = (scroll.content - scroll.view).max(1.0);
    let fraction = (scroll.offset / max_offset).clamp(0.0, 1.0);
    let first = if lines > fits {
        ((lines - fits) as f32 * fraction).round() as usize
    } else {
        0
    };
    let last = (first + fits).min(lines);
    let key = MinimapKey {
        version: doc.buffer.version(),
        language: doc.language,
        first,
        last,
        size: map.size(),
        colors: [colors.text, colors.accent, colors.background],
    };
    if doc.view.minimap.as_ref().is_none_or(|m| m.key != key) {
        let mut mesh = egui::Mesh::default();
        let tab = doc.buffer.indent.tab_size.max(1);
        let language = doc.language;
        let rope = doc.buffer.rope();
        let mut state = doc
            .view
            .highlight
            .start_of(first.min(lines - 1), language, |i| colorable(rope, i));
        let left = 8.0;
        let right = map.width() - 4.0;
        let mut regions = Vec::new();
        // The columns the map has room for.
        let room = ((right - left) / CHAR).max(0.0) as usize + 1;
        for line in first..last {
            // A long line: its start only, not coloured.
            let (text, spans) = match colorable(rope, line) {
                Some(text) => {
                    let (spans, next) = highlight::spans(&text, language, state);
                    doc.view.highlight.note(line + 1, next);
                    state = next;
                    (text, spans)
                }
                None => {
                    doc.view.highlight.note(line + 1, state);
                    let start = rope.line_to_char(line);
                    (rope.slice(start, start + room), Vec::new())
                }
            };
            let y = (line - first) as f32 * LINE;
            if let Some(name) = highlight::region(&text) {
                regions.push((y, name));
            }
            // Runs of characters that are not spaces, in the color of their piece.
            let mut col = 0usize;
            let mut run: Option<(usize, Kind)> = None;
            let mut s = 0;
            let chars: Vec<char> = text.chars().collect();
            let mut draw = |from: usize, to: usize, kind: Kind| {
                let x0 = left + from as f32 * CHAR;
                if x0 >= right {
                    return;
                }
                let x1 = (left + to as f32 * CHAR).min(right);
                let color = colors.syntax(kind).gamma_multiply(0.62);
                mesh.add_colored_rect(
                    Rect::from_min_max(pos2(x0, y), pos2(x1, y + LINE - 0.6)),
                    color,
                );
            };
            for (i, &c) in chars.iter().enumerate() {
                while s < spans.len() && spans[s].end <= i {
                    s += 1;
                }
                let kind = match spans.get(s) {
                    Some(span) if span.start <= i => span.kind,
                    _ => Kind::Text,
                };
                let width = if c == '\t' { tab - col % tab } else { 1 };
                if c.is_whitespace() {
                    if let Some((from, k)) = run.take() {
                        draw(from, col, k);
                    }
                } else {
                    match run {
                        Some((_, k)) if k == kind => {}
                        Some((from, k)) => {
                            draw(from, col, k);
                            run = Some((col, kind));
                        }
                        None => run = Some((col, kind)),
                    }
                }
                col += width;
            }
            if let Some((from, k)) = run {
                draw(from, col, k);
            }
        }
        doc.view.minimap = Some(Minimap { key, mesh, regions });
    }
    let Some(cached) = doc.view.minimap.as_ref() else {
        return;
    };
    let mut mesh = cached.mesh.clone();
    mesh.translate(map.min.to_vec2());
    painter.add(egui::Shape::mesh(mesh));
    let regions: Vec<(f32, String)> = cached
        .regions
        .iter()
        .map(|(y, name)| (map.top() + y, name.clone()))
        .collect();

    // The part on screen.
    let top_row = scroll.offset / scroll.row;
    let top_line = scroll.folds.line_of(top_row as usize) as f32 + top_row.fract();
    let bottom_row = ((scroll.offset + scroll.view) / scroll.row) as usize;
    let shown_lines = (scroll.folds.line_of(bottom_row) as f32 - top_line).max(1.0);
    let slider = Rect::from_min_size(
        pos2(
            map.left() + 1.0,
            map.top() + (top_line - first as f32) * LINE,
        ),
        vec2(map.width() - 1.0, shown_lines * LINE),
    );
    let id = Id::unique(("vyron-minimap", doc.id, scroll.pane));
    let r = ui.interact(map, id, Sense::click_and_drag());
    let hot = r.hovered() || r.dragged();
    painter.rect_filled(
        slider,
        0.0,
        if hot {
            mix(colors.background, colors.text, 0.12).gamma_multiply(0.7)
        } else {
            mix(colors.background, colors.text, 0.07).gamma_multiply(0.6)
        },
    );

    // The names of the sections.
    let font = FontId::proportional(10.0);
    let mut last_y = f32::NEG_INFINITY;
    for (y, name) in regions {
        if y < last_y + 14.0 {
            continue;
        }
        last_y = y;
        let galley = painter.layout_no_wrap(name, font.clone(), colors.text);
        let at = pos2(map.left() + 6.0, (y - 1.0).min(map.bottom() - 14.0));
        let back = Rect::from_min_size(at - vec2(2.0, 1.0), galley.size() + vec2(4.0, 2.0));
        painter.rect_filled(back, 3.0, colors.background.gamma_multiply(0.85));
        painter.galley(at, galley, colors.text);
    }

    if let Some(pos) = r.interact_pointer_pos()
        && (r.clicked() || r.dragged())
    {
        let line = first as f32 + (pos.y - map.top()) / LINE;
        let line = (line.max(0.0) as usize).min(lines.saturating_sub(1));
        let row = scroll.folds.row_of(line) as f32;
        let half = scroll.view / scroll.row / 2.0;
        let offset = ((row - half) * scroll.row).clamp(0.0, max_offset);
        doc.view.scroll_to = Some(offset);
        ui.ctx().request_repaint();
    }
    r.on_hover_cursor(egui::CursorIcon::Default);
}

/// One input event, while the editor has the keyboard.
fn handle(
    ui: &Ui,
    doc: &mut Document,
    event: &Event,
    page: usize,
    auto_close: bool,
    folds: &Rows,
    wrap: Option<usize>,
) {
    // Up and down go through the rows of the wrapped lines.
    if let (
        Event::Key {
            key: key @ (Key::ArrowUp | Key::ArrowDown),
            pressed: true,
            modifiers,
            ..
        },
        Some(cols),
    ) = (event, wrap)
        && !modifiers.alt
        && !modifiers.ctrl
        && !modifiers.command
        && doc.buffer.caret_count() == 1
        && move_wrapped(doc, folds, cols, modifiers.shift, *key == Key::ArrowDown)
    {
        return;
    }
    // Home and End go first to the ends of the row of a wrapped line.
    if let (
        Event::Key {
            key: key @ (Key::Home | Key::End),
            pressed: true,
            modifiers,
            ..
        },
        Some(cols),
    ) = (event, wrap)
        && !modifiers.alt
        && !modifiers.ctrl
        && !modifiers.command
        && doc.buffer.caret_count() == 1
        && row_edge(doc, cols, modifiers.shift, *key == Key::End)
    {
        return;
    }
    doc.view.wrap_goal = None;
    let markdown = doc.language == vyron_core::Language::Markdown;
    if let Event::PasteImage(image) = event {
        // Saved beside the document by the workbench, a link put here.
        if markdown {
            doc.view.pasted_images.push(image.clone());
        }
        return;
    }
    let b = &mut doc.buffer;
    b.lists = markdown;
    match event {
        Event::Text(text) => {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if auto_close => b.type_char(c),
                _ if !text.is_empty() => b.insert(&text),
                _ => {}
            }
        }
        Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => b.insert(text),
        Event::Paste(text) => {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let link = markdown
                .then(|| crate::markdown_tools::paste_link(&b.selected_text(), &text))
                .flatten();
            if let Some(link) = link
                && b.caret_count() == 1
            {
                b.insert(&link);
            } else if !text.is_empty() {
                b.paste(&text);
            }
        }
        Event::Copy => {
            let text = b.copy();
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        Event::Cut => {
            let text = b.cut();
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => key_pressed(b, *key, *modifiers, page, folds),
        _ => {}
    }
}

fn key_pressed(b: &mut vyron_editor::Buffer, key: Key, m: Modifiers, page: usize, folds: &Folds) {
    let extend = m.shift;
    // Words: Alt on macOS, Control elsewhere. Lines: Command on macOS.
    let word = if cfg!(target_os = "macos") {
        m.alt
    } else {
        m.ctrl
    };
    let mac_line = cfg!(target_os = "macos") && m.mac_cmd;
    match key {
        Key::ArrowLeft if mac_line => b.move_line_start(extend),
        Key::ArrowRight if mac_line => b.move_line_end(extend),
        Key::ArrowUp if mac_line => b.move_doc_start(extend),
        Key::ArrowDown if mac_line => b.move_doc_end(extend),
        Key::ArrowLeft => b.move_left(extend, word),
        Key::ArrowRight => b.move_right(extend, word),
        Key::ArrowUp => move_rows(b, folds, extend, -1),
        Key::ArrowDown => move_rows(b, folds, extend, 1),
        Key::PageUp => move_rows(b, folds, extend, -(page as isize)),
        Key::PageDown => move_rows(b, folds, extend, page as isize),
        Key::Home if m.command => b.move_doc_start(extend),
        Key::End if m.command => b.move_doc_end(extend),
        Key::Home => b.move_line_start(extend),
        Key::End => b.move_line_end(extend),
        Key::Enter if !m.command => b.newline(),
        // Ctrl+T on macOS, as in the text fields of the system.
        Key::T if cfg!(target_os = "macos") && m.ctrl && !m.mac_cmd => b.transpose_characters(),
        Key::Backspace if mac_line => b.delete_to_line_start(),
        Key::Delete if mac_line => b.delete_to_line_end(),
        Key::Backspace if word => b.backspace_word(),
        Key::Delete if word => b.delete_word(),
        Key::Backspace => b.backspace(),
        Key::Delete => b.delete(),
        Key::Tab if m.shift => b.outdent(),
        Key::Tab if !m.ctrl && !m.command => b.indent(),
        // Escape: first back to one caret, then nothing selected.
        Key::Escape if !b.single() => {
            let at = b.selection().head;
            b.set_caret(at, false);
        }
        _ => {}
    }
}

/// The column on screen of each character of a line, and one past its end.
fn screen_columns(chars: &[char], tab: usize) -> Vec<usize> {
    let mut out = Vec::with_capacity(chars.len() + 1);
    let mut col = 0;
    for &c in chars {
        out.push(col);
        col += if c == '\t' { tab - col % tab } else { 1 };
    }
    out.push(col);
    out
}

/// Moves the one caret a row up or down where a line is wrapped, keeping to
/// its column on screen. Returns false where no wrapped line is involved:
/// the usual move does then.
fn move_wrapped(doc: &mut Document, rows: &Rows, cols: usize, extend: bool, down: bool) -> bool {
    let tab = doc.buffer.indent.tab_size.max(1);
    let rope = doc.buffer.rope();
    let head = doc.buffer.selection().head;
    let (line, col) = doc.buffer.caret_position();
    // A line: its characters, where its rows start, their indent.
    let cut = |l: usize| {
        let chars: Vec<char> = rope.line(l).chars().collect();
        let (breaks, indent) = crate::wrap::breaks(&chars, tab, cols);
        let starts: Vec<usize> = std::iter::once(0).chain(breaks).collect();
        let screen = screen_columns(&chars, tab);
        (chars.len(), starts, indent, screen)
    };
    // The column on screen of a character on row `k`.
    let x_of = |starts: &[usize], indent: usize, screen: &[usize], k: usize, c: usize| {
        screen[c] - screen[starts[k]] + if k == 0 { 0 } else { indent }
    };
    let (_, starts, indent, screen) = cut(line);
    let k = starts.partition_point(|s| *s <= col) - 1;
    let goal = match doc.view.wrap_goal {
        Some((at, goal)) if at == head => goal,
        _ => x_of(&starts, indent, &screen, k, col),
    };
    let (to_line, to_row) = if down && k + 1 < starts.len() {
        (line, k + 1)
    } else if !down && k > 0 {
        (line, k - 1)
    } else {
        let row = rows.row_of(line);
        let next = if down {
            let next = row + rows.count(line);
            if next >= rows.rows(rope.len_lines()) {
                return false;
            }
            rows.line_of(next)
        } else if row == 0 {
            return false;
        } else {
            rows.line_of(row - 1)
        };
        let n = rope.line_len(next);
        // Neither line is wrapped: the usual move, which keeps its column.
        if starts.len() == 1 && n <= cols {
            return false;
        }
        let rows_of_next = if n > cols { cut(next).1.len() } else { 1 };
        (next, if down { 0 } else { rows_of_next - 1 })
    };
    let (len, starts, indent, screen) = cut(to_line);
    let from = starts[to_row];
    // Up to the last character of the row, or the end of the last row.
    let until = starts
        .get(to_row + 1)
        .map_or(len, |s| s.saturating_sub(1).max(from));
    let mut c = from;
    while c < until && x_of(&starts, indent, &screen, to_row, c + 1) <= goal {
        c += 1;
    }
    let at = rope.line_to_char(to_line) + c;
    doc.buffer.set_caret(at, extend);
    doc.view.wrap_goal = Some((doc.buffer.selection().head, goal));
    true
}

/// Moves the one caret to the start or the end of its row, on a wrapped
/// line, unless it is there already: the usual Home and End do then.
fn row_edge(doc: &mut Document, cols: usize, extend: bool, end: bool) -> bool {
    let tab = doc.buffer.indent.tab_size.max(1);
    let (line, col) = doc.buffer.caret_position();
    let rope = doc.buffer.rope();
    if rope.line_len(line) <= cols {
        return false;
    }
    let chars: Vec<char> = rope.line(line).chars().collect();
    let (breaks, _) = crate::wrap::breaks(&chars, tab, cols);
    let k = breaks.partition_point(|b| *b <= col);
    let to = if end {
        // The last character of the row: the next one starts the next row.
        match breaks.get(k) {
            Some(next) => next - 1,
            None => return false,
        }
    } else if k > 0 {
        breaks[k - 1]
    } else {
        return false;
    };
    if to == col {
        return false;
    }
    let at = rope.line_to_char(line) + to;
    doc.buffer.set_caret(at, extend);
    true
}

/// The rows of the editor: the folds, and the long lines cut to `cols`
/// columns.
fn rows_for(doc: &mut Document, cols: Option<usize>, tab: usize) -> Rows {
    let version = doc.buffer.version();
    doc.view.wrap.update(doc.buffer.rope(), version, cols, tab);
    Rows::new(
        doc.view.folds.clone(),
        doc.view.wrap.clone(),
        doc.buffer.rope().len_lines(),
    )
}

/// Moves up or down by rows: the lines of a folded block are stepped over.
fn move_rows(b: &mut vyron_editor::Buffer, folds: &Folds, extend: bool, by: isize) {
    if folds.is_empty() {
        if by < 0 {
            b.move_up(extend, by.unsigned_abs());
        } else {
            b.move_down(extend, by.unsigned_abs());
        }
        return;
    }
    let lines = b.rope().len_lines();
    let line = b.caret_position().0;
    let row = folds.row_of(line);
    let last_row = folds.rows(lines) - 1;
    if by < 0 {
        let target = folds.line_of(row.saturating_sub(by.unsigned_abs()));
        b.move_up(extend, (line - target).max(1));
    } else if row == last_row {
        b.move_line_end(extend);
    } else {
        let target = folds.line_of((row + by as usize).min(last_row));
        b.move_down(extend, target - line);
    }
}

/// Opens the folds that hide a caret, once the folds followed the text.
pub fn reveal_carets(doc: &mut Document, tab: usize) {
    let version = doc.buffer.version();
    let rope = doc.buffer.rope().clone();
    doc.view.folds.follow(&rope, version, tab);
    if doc.view.folds.is_empty() {
        return;
    }
    for s in doc.buffer.selections() {
        let line = rope.char_to_line(s.head);
        doc.view.folds.reveal(&rope, version, tab, line);
    }
}

/// Folds or opens the block a line starts.
pub fn toggle_fold(doc: &mut Document, tab: usize, line: usize) {
    let version = doc.buffer.version();
    let rope = doc.buffer.rope().clone();
    doc.view.folds.toggle(&rope, version, tab, line);
    carets_out_of_folds(doc);
}

/// The carets a fold now hides come out: one caret, on the first line of
/// the block, at its end.
pub fn carets_out_of_folds(doc: &mut Document) {
    let folds = &doc.view.folds;
    let rope = doc.buffer.rope();
    let hidden = |at: usize| folds.hidden_range(rope.char_to_line(at));
    if !doc
        .buffer
        .selections()
        .iter()
        .any(|s| hidden(s.head).is_some())
    {
        return;
    }
    let main = doc.buffer.selection().head;
    let at = match hidden(main) {
        Some((first, _)) => rope.line_to_char(first - 1) + rope.line_len(first - 1),
        None => main,
    };
    doc.buffer.set_caret(at, false);
    doc.view.scroll_to_caret = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caret_takes_its_shape() {
        use vyron_settings::CursorStyle;
        let line = Rect::from_min_max(pos2(9.0, 20.0), pos2(11.0, 40.0));
        assert_eq!(caret_shape(line, CursorStyle::Line, 8.0), line);
        let block = caret_shape(line, CursorStyle::Block, 8.0);
        assert_eq!((block.min.x, block.max.x), (10.0, 18.0));
        assert_eq!((block.min.y, block.max.y), (21.0, 39.0));
        let under = caret_shape(line, CursorStyle::Underline, 8.0);
        assert_eq!((under.min.y, under.max.y), (37.0, 39.0));
        assert_eq!(under.width(), 8.0);
    }

    #[test]
    fn the_lines_around_the_caret_fit_the_view() {
        assert_eq!(surrounding_lines(3, 400.0, 20.0), 3);
        assert_eq!(surrounding_lines(50, 4000.0, 20.0), 20);
        // Seven rows: three above, three below, the caret in the middle.
        assert_eq!(surrounding_lines(10, 140.0, 20.0), 3);
        assert_eq!(surrounding_lines(3, 0.0, 20.0), 0);
        assert_eq!(surrounding_lines(3, 400.0, 0.0), 0);
    }

    #[test]
    fn the_line_height_stays_within_reason() {
        assert_eq!(line_spacing(1.5), 1.5);
        assert_eq!(line_spacing(9.0), 2.5);
        assert_eq!(line_spacing(0.5), 1.0);
        assert_eq!(line_spacing(0.0), 1.12);
        assert_eq!(line_spacing(f32::NAN), 1.12);
    }

    #[test]
    fn relative_numbers_count_from_the_caret() {
        assert_eq!(gutter_number(9, 4, false), 10);
        assert_eq!(gutter_number(4, 4, true), 5, "the caret's keeps its own");
        assert_eq!(gutter_number(9, 4, true), 5);
        assert_eq!(gutter_number(1, 4, true), 3);
    }

    #[test]
    fn a_long_line_is_neither_copied_nor_coloured() {
        let long = "a".repeat(highlight::LONG_LINE + 1);
        let rope = vyron_editor::Rope::from(format!("/* x\n{long}\n*/ y\n").as_str());
        assert_eq!(colorable(&rope, 0).as_deref(), Some("/* x"));
        assert_eq!(colorable(&rope, 1), None);
        // The comment opened before it goes on after it, as before.
        let mut cache = highlight::Cache::default();
        let after = cache.start_of(2, vyron_core::Language::Rust, |i| colorable(&rope, i));
        assert_ne!(after, highlight::State::NORMAL);
    }

    #[test]
    fn a_long_line_is_laid_out_around_the_view() {
        VIEW_X.with(|v| v.set(Some((80_000.0, 80_800.0))));
        let around = long_window(8.0, 1_000_000);
        let at_the_end = long_window(8.0, 10_050);
        VIEW_X.with(|v| v.set(None));
        assert_eq!(around, (10_000 - PIECE, 10_100 + PIECE));
        assert_eq!(at_the_end, (10_000 - PIECE, 10_050));
        assert_eq!(long_window(8.0, 500), (0, 500));
    }

    #[test]
    fn a_long_line_is_laid_out_in_pieces_and_only_near_the_view() {
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(&themes.all()[0]);
        let font = FontId::monospace(14.0);
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let text = "ab".repeat(10 * PIECE);
            // A line of usual length: one piece.
            let short = lay_out(ui, "let x = 1;", 4, &font, &colors, &[], &[]);
            assert_eq!(short.pieces.len(), 1);
            // All of a long line laid out: pieces side by side, the same
            // places as one piece would give.
            let all = lay_out(ui, &text, 4, &font, &colors, &[], &[]);
            assert_eq!(all.pieces.len(), 20);
            assert!(all.pieces.iter().all(|p| p.galley.is_some()));
            // The width of a column, measured on the first piece.
            let w = all.x_of(PIECE) / PIECE as f32;
            for c in [0, 1, PIECE - 1, PIECE, PIECE + 1, 7 * PIECE + 3, 20 * PIECE] {
                assert!((all.x_of(c) - c as f32 * w).abs() < 2.0, "column {c}");
                assert_eq!(all.column_at(all.x_of(c) + w * 0.2), c, "column {c}");
            }
            assert!((all.width() - 20.0 * PIECE as f32 * w).abs() < 2.0);
            // In view, only the part around the view is laid out; the
            // places do not move.
            let left = 9.0 * PIECE as f32 * w;
            VIEW_X.with(|v| v.set(Some((left, left + 800.0))));
            let near = lay_out(ui, &text, 4, &font, &colors, &[], &[]);
            VIEW_X.with(|v| v.set(None));
            let laid = near.pieces.iter().filter(|p| p.galley.is_some()).count();
            assert!((1..=4).contains(&laid), "{laid} pieces laid out");
            assert!(near.pieces[0].galley.is_none());
            assert!(near.pieces[9].galley.is_some());
            for c in [0, PIECE, 9 * PIECE + 5, 19 * PIECE] {
                assert!((near.x_of(c) - all.x_of(c)).abs() < 1.0, "column {c}");
                assert_eq!(near.column_at(near.x_of(c) + w * 0.2), c, "column {c}");
            }
            assert!(near.height() > 0.0);
            // A long line (a minified file): only the part in view is
            // laid out, each character one column.
            let huge = "x,\t".repeat(100_000);
            let len = huge.chars().count();
            let left = 150_000.0 * w;
            VIEW_X.with(|v| v.set(Some((left, left + 800.0))));
            let laid = lay_out_rows(ui, &huge, 4, &font, &colors, &[], &[], &[], 0, (20.0, w));
            VIEW_X.with(|v| v.set(None));
            assert_eq!(laid.len, len);
            let line = &laid.parts[0].1;
            assert_eq!(line.plain, Some(len));
            assert!(line.columns.is_empty());
            let shown: usize = line
                .pieces
                .iter()
                .filter_map(|p| p.galley.as_ref())
                .map(|g| g.job.text.chars().count())
                .sum();
            assert!(shown < 4 * PIECE, "{shown} characters laid out");
            for c in [0, 1000, 150_000, 150_050, len] {
                assert!((laid.pos(c).x - c as f32 * w).abs() < 2.0, "column {c}");
            }
            assert_eq!(laid.column_at(0, laid.pos(150_050).x + w * 0.2), 150_050);
            assert!((laid.width() - len as f32 * w).abs() < 2.0);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn hints_move_the_text_on_screen_not_the_columns() {
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(&themes.all()[0]);
        let font = FontId::monospace(14.0);
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            {
                let hint = crate::inlay::Hint {
                    line: 0,
                    column: 5,
                    text: ": i32".into(),
                    swatch: None,
                };
                let plain = lay_out(ui, "let x = 1;", 4, &font, &colors, &[], &[]);
                let hinted = lay_out(
                    ui,
                    "let x = 1;",
                    4,
                    &font,
                    &colors,
                    &[],
                    std::slice::from_ref(&hint),
                );
                // Ten characters, one past the end, in both.
                assert_eq!(plain.columns.len(), 11);
                assert_eq!(hinted.columns.len(), 11);
                // Before the hint, nothing moves; the caret after `x` stays
                // before the hint; what follows is pushed by its width.
                assert_eq!(plain.x_of(4), hinted.x_of(4));
                assert_eq!(plain.x_of(5), hinted.x_of(5));
                assert!(hinted.x_of(6) > plain.x_of(6) + 10.0);
                // A click on the hint lands on its column, one after it on
                // the next character.
                let on_hint = (hinted.x_of(5) + hinted.x_of(6)) / 2.0 - 4.0;
                assert_eq!(hinted.column_at(on_hint), 5);
                assert_eq!(hinted.column_at(hinted.x_of(6) + 1.0), 6);
                // A tab after a hint keeps its stop.
                let tabbed = lay_out(ui, "a\tb", 4, &font, &colors, &[], &[]);
                let tab_hint = crate::inlay::Hint {
                    line: 0,
                    column: 1,
                    text: "xx".into(),
                    swatch: None,
                };
                let both = lay_out(ui, "a\tb", 4, &font, &colors, &[], &[tab_hint]);
                assert_eq!(tabbed.columns, [0, 1, 4, 5]);
                assert_eq!(both.columns, [0, 1, 6, 7]);
                // At the end of the line.
                let end = crate::inlay::Hint {
                    line: 0,
                    column: 10,
                    text: " // 3".into(),
                    swatch: None,
                };
                let ended = lay_out(ui, "let x = 1;", 4, &font, &colors, &[], &[end]);
                assert!((ended.x_of(10) - plain.x_of(10)).abs() < 1.0);
                assert!(ended.width() > plain.width());
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_wrapped_line_is_laid_out_on_its_rows() {
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(&themes.all()[0]);
        let font = FontId::monospace(14.0);
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
            let text = "    let total = first + second + third;";
            let chars: Vec<char> = text.chars().collect();
            let (breaks, indent) = crate::wrap::breaks(&chars, 4, 24);
            assert_eq!((breaks.as_slice(), indent), (&[24][..], 4));
            let row = 20.0;
            let laid = lay_out_rows(
                ui,
                text,
                4,
                &font,
                &colors,
                &[],
                &[],
                &breaks,
                indent,
                (row, char_w),
            );
            assert_eq!(laid.rows(), 2);
            // `second` starts the second row, under the indent.
            assert_eq!(laid.pos(0), vec2(0.0, 0.0));
            let second = laid.pos(24);
            assert_eq!(second.y, row);
            assert!((second.x - 4.0 * char_w).abs() < 0.5);
            assert!(laid.pos(25).x > second.x);
            // A range over the cut is on both rows.
            let pieces = laid.pieces(20, 30);
            assert_eq!(pieces.len(), 2);
            assert_eq!((pieces[0].2, pieces[1].2), (0.0, row));
            // Clicks: on the second row, at its start, and past the ends.
            assert_eq!(laid.column_at(1, second.x + 1.0), 24);
            assert_eq!(laid.column_at(0, 1000.0), 23);
            assert_eq!(laid.column_at(1, 1000.0), chars.len());
            assert_eq!(laid.end().y, row);
            assert!(laid.width() < 25.0 * char_w);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn up_and_down_go_through_the_rows_of_a_wrapped_line() {
        let mut doc = Document::untitled(1, "notes".into());
        let long = "Nora Petit wrote the first lines of the guide.";
        doc.buffer = vyron_editor::Buffer::new(&format!("short\n{long}\nend\n"));
        let rows_of = |doc: &mut Document| rows_for(doc, Some(20), 4);
        let rows = rows_of(&mut doc);
        // "Nora Petit wrote the " | "first lines of the " | "guide."
        assert_eq!(rows.count(1), 3);
        let line_1 = doc.buffer.rope().line_to_char(1);
        doc.buffer.set_caret(line_1 + 5, false); // Before `Petit`.
        assert!(move_wrapped(&mut doc, &rows, 20, false, true));
        assert_eq!(doc.buffer.caret_position(), (1, 21 + 5));
        assert!(move_wrapped(&mut doc, &rows, 20, false, true));
        // The last row is shorter: its end.
        assert_eq!(doc.buffer.caret_position(), (1, 40 + 5));
        assert!(move_wrapped(&mut doc, &rows, 20, false, true));
        assert_eq!(doc.buffer.caret_position(), (2, 3));
        // Back up, the column on screen is kept.
        assert!(move_wrapped(&mut doc, &rows, 20, false, false));
        assert!(move_wrapped(&mut doc, &rows, 20, false, false));
        assert_eq!(doc.buffer.caret_position(), (1, 21 + 5));
        // From the first row to the line above.
        assert!(move_wrapped(&mut doc, &rows, 20, false, false));
        assert!(move_wrapped(&mut doc, &rows, 20, false, false));
        assert_eq!(doc.buffer.caret_position(), (0, 5));
        // Between two lines that are not wrapped, the usual move.
        doc.buffer
            .set_caret(doc.buffer.rope().line_to_char(2), false);
        assert!(!move_wrapped(&mut doc, &rows, 20, false, true));
        // Home and End: the ends of the row first, then the usual ones.
        doc.buffer.set_caret(line_1 + 21 + 5, false);
        assert!(row_edge(&mut doc, 20, false, true));
        assert_eq!(doc.buffer.caret_position(), (1, 39));
        assert!(!row_edge(&mut doc, 20, false, true));
        assert!(row_edge(&mut doc, 20, true, false));
        assert_eq!(doc.buffer.caret_position(), (1, 21));
        assert_eq!(doc.buffer.selection().range().len(), 18);
        assert!(!row_edge(&mut doc, 20, false, false));
    }

    #[test]
    fn the_strip_shows_the_whole_file() {
        let themes = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(&themes.all()[0]);
        let mut doc = Document::untitled(1, "notes".into());
        let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        doc.buffer = vyron_editor::Buffer::new(&text);
        let rope = doc.buffer.rope().clone();
        doc.git.hunks = std::sync::Arc::new(vec![vyron_git::Hunk {
            kind: vyron_git::HunkKind::Added,
            old: 0..0,
            new: 10..20,
        }]);
        doc.view.found = std::sync::Arc::new(vec![
            rope.line_to_char(50)..rope.line_to_char(50) + 4,
            rope.line_to_char(50) + 5..rope.line_to_char(50) + 7,
        ]);
        doc.view.marks = std::sync::Arc::new(vec![crate::lsp::Mark {
            range: rope.line_to_char(75)..rope.line_to_char(75) + 1,
            severity: vyron_lsp::proto::Severity::Error,
            message: "Nora Petit was not found".into(),
        }]);
        doc.buffer.set_caret(rope.line_to_char(99), false);
        let rows = rows_for(&mut doc, None, 4);
        let ticks = ticks(&doc, &rows, &colors);
        let total = rows.rows(rope.len_lines()) as f32;
        let lanes: Vec<u8> = ticks.iter().map(|t| t.lane).collect();
        // One mark for the two matches of a line.
        assert_eq!(lanes, [0, 1, 2, 3]);
        assert_eq!((ticks[0].from, ticks[0].to), (10.0 / total, 20.0 / total));
        assert_eq!(ticks[1].from, 50.0 / total);
        assert_eq!(
            (ticks[2].from, ticks[2].color),
            (75.0 / total, colors.error)
        );
        assert_eq!(ticks[3].from, 99.0 / total);
    }
}
