//! The editor: VYRON's own text widget, drawn line by line.
//!
//! Only the visible lines are laid out and painted, so a file of a million
//! lines costs no more than one of fifty. The text lives in the rope of the
//! buffer; this widget turns input into buffer operations, and paints.

use self::layout::{Layout, Sizes};
use self::lines::Lines;
use self::minimap::Scroll;
use self::mouse::Mouse;
use crate::document::Document;
use crate::wrap::Rows;
use egui::text::{CCursor, LayoutJob, TextFormat};
use egui::{
    Color32, FontFamily, FontId, Galley, Id, Pos2, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo,
    pos2, vec2,
};
use std::sync::Arc;
use vyron_filesystem::DocumentId;
use vyron_highlight::{self as highlight, Kind, Span};
use vyron_panel::look::{MONO_ITALIC_FAMILY, Palette};

mod caret;
mod keys;
mod layout;
mod line;
mod lines;
mod lit;
mod margin;
mod menu;
mod minimap;
mod mouse;
mod overview;
mod pills;
mod scroll;
mod spoken;
mod sticky;
mod tail;
mod under;

pub use self::minimap::Minimap;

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
    /// The tip of a line that no test ran.
    pub never_help: &'static str,
    /// The tip of a line that a test ran.
    pub tried_help: &'static str,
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
pub fn id(doc: DocumentId, pane: usize) -> Id {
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

/// The places and the looks shared by all that is drawn in a frame.
struct Frame<'a> {
    options: &'a Options,
    colors: &'a Palette,
    /// The id of the editor, for those of its parts.
    id: Id,
    /// The height of a row, and the width of a character.
    row: f32,
    char_w: f32,
    /// The margin, and in it the columns of the folds and the breakpoints.
    gutter: f32,
    fold_w: f32,
    point_w: f32,
    tab: usize,
    /// The whole text, and the part of it in view.
    rect: Rect,
    viewport: Rect,
    /// Where the first character of the first line goes.
    origin: Pos2,
    /// The sides of what is in view, on the screen.
    visible_left: f32,
    visible_right: f32,
}

impl Frame<'_> {
    /// Whether `x`, on the screen, is in the column of the breakpoints.
    fn is_on_points(&self, x: f32) -> bool {
        let start = self.visible_left + 11.0;
        x >= start && x < start + self.point_w
    }

    /// The row at `y` on the screen, among `rows`.
    fn row_at(&self, y: f32, rows: usize) -> usize {
        (((y - self.origin.y) / self.row).floor().max(0.0) as usize).min(rows - 1)
    }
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
    let lines = doc.buffer.rope().len_lines();
    let font = FontId::monospace(options.font_size);
    let sizes = Sizes::of(ui, &options, &font, lines);
    let Sizes {
        row,
        char_w,
        fold_w,
        point_w,
        gutter,
    } = sizes;
    let tab = doc.buffer.indent.tab_size.max(1);
    let id = id(doc.id, options.pane);
    let mut output = Output::default();

    // The folds and the breakpoints follow the text; a caret never stays
    // in a hidden line.
    doc.breakpoints
        .follow(doc.buffer.rope(), doc.buffer.version());
    doc.bookmarks
        .follow(doc.buffer.rope(), doc.buffer.version());
    doc.pins.follow(doc.buffer.rope(), doc.buffer.version());
    reveal_carets(doc, tab);
    // Drawn on its card, of `colors.background`: the text area is not
    // painted again in the same colour.
    let full = ui.available_rect_before_wrap();
    let want_cols = sizes.columns(&options, full.width());
    let mut folds = rows_for(doc, want_cols, tab);
    let rows = folds.rows(lines);
    let layout = Layout::of(doc, &options, colors, font, (row, char_w), tab);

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
    if let Some(y) = scroll::asked(doc, &folds, rows, row) {
        area = area.vertical_scroll_offset(y);
    }
    let scrolled = area.show_viewport(&mut child, |ui, viewport| {
        VIEW_X.with(|v| v.set(Some((viewport.min.x - gutter, viewport.max.x - gutter))));
        let width = if layout.wrap_cols.is_some() {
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
        let origin = pos2(rect.min.x + gutter, rect.min.y);
        let geometry = Frame {
            options: &options,
            colors,
            id,
            row,
            char_w,
            gutter,
            fold_w,
            point_w,
            tab,
            rect,
            viewport,
            origin,
            visible_left: rect.min.x + viewport.min.x,
            visible_right: rect.min.x + viewport.max.x,
        };
        mouse::spelling(ui, doc, &geometry, &layout, &folds, &response, rows);
        // A right click there is for the breakpoint of the line.
        if !(response.secondary_clicked() && mouse::on_points(&geometry, &response)) {
            menu::show(&response, doc, &options, &mut output);
        }
        doc.view.page_height = viewport.height();
        let row_at = |y: f32| geometry.row_at(y, rows);

        // ── Sticky scroll: the first lines of the blocks the top of the
        // view is in stay there, over the text.
        let sticky = if options.sticky_scroll && viewport.min.y > 0.5 && rows > 1 {
            sticky::lines(
                doc,
                &folds,
                (viewport.min.y / row).floor() as usize,
                rows,
                tab,
            )
        } else {
            doc.view.sticky = None;
            Vec::new()
        };

        let mouse::Done {
            fold: mut fold_click,
            file_held,
        } = Mouse {
            f: &geometry,
            layout: &layout,
            folds: &folds,
            response: &response,
            sticky: &sticky,
            rows,
        }
        .show(ui, doc, &mut output);

        // ── Keyboard ──────────────────────────────────────────────
        let focused = response.has_focus();
        output.focused = focused;
        if focused {
            vyron_panel::chrome::shows_keyboard(ui.ctx(), id);
            keys::show(
                ui,
                doc,
                &geometry,
                &layout,
                &mut folds,
                want_cols,
                &mut output,
            );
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
        let mut caret_lines: Vec<usize> = doc
            .buffer
            .selections()
            .iter()
            .map(|s| doc.buffer.rope().char_to_line(s.head))
            .collect();
        caret_lines.dedup();
        under::show(&painter, &geometry, doc, &folds, first..last, &caret_lines);
        let drawn = Lines {
            f: &geometry,
            layout: &layout,
            folds: &folds,
            rows: first_row..last_row,
            file_held,
        }
        .show(ui, &painter, doc);
        if let Some(line) = drawn.pills.show(ui, &geometry, &mut output) {
            fold_click = Some(line);
        }

        margin::numbers(
            ui,
            &painter,
            &geometry,
            doc,
            &folds,
            first_row..last_row,
            &caret_lines,
            &response,
        );
        margin::points(
            ui,
            &painter,
            &geometry,
            doc,
            &folds,
            first_row..last_row,
            &response,
            row_at,
        );
        margin::changes(&painter, &geometry, doc, &folds, first..last);
        margin::tried(
            ui,
            &painter,
            &geometry,
            doc,
            &folds,
            first_row..last_row,
            &response,
            row_at,
        );

        caret::show(
            ui,
            &painter,
            &geometry,
            doc,
            &folds,
            caret::Carets {
                main: drawn.caret,
                line: doc.buffer.caret_position().0,
                others: drawn.others,
                focused,
                sticky: sticky.len(),
            },
            &mut output,
        );

        if !sticky.is_empty() {
            sticky::show(
                ui,
                &painter,
                &geometry,
                doc,
                &sticky,
                &response,
                |line, text, spans| {
                    lay_out(
                        ui,
                        text,
                        tab,
                        &layout.font,
                        colors,
                        &layout.colored(line, spans),
                        layout.hints_of(line),
                    )
                },
            );
        }

        if let Some(line) = fold_click {
            toggle_fold(doc, tab, line);
            output.folded = true;
            ui.ctx().request_repaint();
        }

        response.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, label));
        spoken::show(ui, &geometry, doc, &folds);
    });
    VIEW_X.with(|v| v.set(None));
    ui.allocate_rect(full, Sense::hover());
    if crate::swatch::show_picker(ui, doc, colors, id) {
        output.changed = true;
    }

    // A shade under the top edge once the text is scrolled.
    let offset = scrolled.state.clamped_offset();
    doc.view.scroll_y = offset.y;
    scroll::shade(ui, editor_rect, offset.y);

    let scroll = Scroll {
        pane: options.pane,
        offset: offset.y,
        view: scrolled.inner_rect.height(),
        content: scrolled.content_size.y,
        row,
        folds: &folds,
    };
    if minimap_width > 0.0 {
        let map = Rect::from_min_max(pos2(editor_rect.max.x, full.min.y), full.max);
        minimap::show(ui, doc, map, &scroll, colors);
    }
    // The whole file in one strip, at the right edge: what changed, what
    // is found, what is wrong, and where the carets are.
    let strip_right = if minimap_width > 0.0 {
        full.max.x
    } else {
        editor_rect.max.x
    };
    let strip = Rect::from_min_max(
        pos2(strip_right - overview::WIDTH, full.min.y),
        pos2(strip_right, full.max.y),
    );
    overview::show(ui, doc, strip, id, &scroll, colors);
    output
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
    use super::keys::{move_wrapped, row_edge};
    use super::overview::ticks;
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
        let mut doc = Document::untitled(
            vyron_filesystem::DocumentIds::default().give(),
            "notes".into(),
        );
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
        let mut doc = Document::untitled(
            vyron_filesystem::DocumentIds::default().give(),
            "notes".into(),
        );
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
