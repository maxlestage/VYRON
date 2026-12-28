//! The screen of Neovim, from its redraw events, window by window.
//!
//! See `:help ui-linegrid` and `:help ui-multigrid`. With `ext_multigrid`,
//! each window of Neovim has its own grid, and VYRON places them: the
//! global grid (1) holds the tab line, the status lines and the separators;
//! the windows sit on it; the message area and the floating windows
//! (completion, pickers, hover, notifications of the plugins) come above,
//! in the order of their `zindex`. This is what lets VYRON, like Neovide,
//! scroll each window smoothly, move windows with an animation, and give
//! floating windows a shadow.

use rmpv::Value;
use std::collections::HashMap;

/// A color, `0xRRGGBB`.
pub type Rgb = u32;

/// The global grid.
pub const ROOT: u64 = 1;

/// The cells of a grid, at most.
const MOST_CELLS: usize = 4_000_000;

/// How a piece of text looks (`:help ui-event-hl_attr_define`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Style {
    /// The text color; the default one when absent.
    pub foreground: Option<Rgb>,
    /// The background color.
    pub background: Option<Rgb>,
    /// The color of underlines and undercurls.
    pub special: Option<Rgb>,
    /// Swaps the text and background colors.
    pub reverse: bool,
    /// Italic.
    pub italic: bool,
    /// Bold.
    pub bold: bool,
    /// Struck through.
    pub strikethrough: bool,
    /// Underline, of one of the kinds.
    pub underline: Underline,
    /// How much of what is below shows through, 0–100 (`winblend`, `pumblend`).
    pub blend: u8,
}

/// The kinds of underline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Underline {
    /// None.
    #[default]
    None,
    /// A line.
    Line,
    /// A wave: for errors.
    Curl,
    /// Two lines.
    Double,
    /// Dots.
    Dotted,
    /// Dashes.
    Dashed,
}

/// One cell of a grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// Its text: one character, or a character and its combining marks; empty
    /// for the right half of a wide character.
    pub text: String,
    /// Its style (an index in [`Screen::styles`]).
    pub style: u64,
}

impl Default for Cell {
    fn default() -> Cell {
        Cell {
            text: " ".into(),
            style: 0,
        }
    }
}

/// A grid of cells: the global grid, or a window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grid {
    /// Columns.
    pub width: usize,
    /// Rows.
    pub height: usize,
    /// The cells, row after row.
    pub cells: Vec<Cell>,
}

impl Grid {
    /// The cell at a row and a column.
    pub fn cell(&self, row: usize, col: usize) -> Option<&Cell> {
        if row < self.height && col < self.width {
            self.cells.get(row * self.width + col)
        } else {
            None
        }
    }

    /// The text of a row, without its trailing spaces.
    pub fn row_text(&self, row: usize) -> String {
        let mut s: String = (0..self.width)
            .filter_map(|c| self.cell(row, c))
            .map(|c| c.text.as_str())
            .collect();
        s.truncate(s.trim_end().len());
        s
    }

    /// The whole grid as text.
    pub fn text(&self) -> String {
        (0..self.height)
            .map(|r| self.row_text(r))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn resize(&mut self, width: usize, height: usize) {
        let mut cells = vec![Cell::default(); width * height];
        for r in 0..height.min(self.height) {
            for c in 0..width.min(self.width) {
                cells[r * width + c] = self.cells[r * self.width + c].clone();
            }
        }
        self.cells = cells;
        self.width = width;
        self.height = height;
    }

    fn line(&mut self, row: usize, mut col: usize, cells: &[Value]) {
        if row >= self.height {
            return;
        }
        let mut style = 0;
        for cell in cells {
            let Some(cell) = cell.as_array() else {
                continue;
            };
            let text = cell.first().and_then(Value::as_str).unwrap_or(" ");
            if let Some(s) = cell.get(1).and_then(Value::as_u64) {
                style = s;
            }
            let repeat = cell.get(2).and_then(Value::as_u64).unwrap_or(1);
            for _ in 0..repeat {
                if col >= self.width {
                    break;
                }
                let c = &mut self.cells[row * self.width + col];
                c.text.clear();
                c.text.push_str(text);
                c.style = style;
                col += 1;
            }
        }
    }

    /// Moves a region up (`rows > 0`) or down (`rows < 0`); the rows left
    /// behind are redrawn by Neovim.
    fn scroll(&mut self, top: usize, bottom: usize, left: usize, right: usize, rows: i64) {
        let (bottom, right) = (bottom.min(self.height), right.min(self.width));
        let w = self.width;
        let copy_row = |cells: &mut Vec<Cell>, from: usize, to: usize| {
            for c in left..right {
                cells[to * w + c] = cells[from * w + c].clone();
            }
        };
        if rows > 0 {
            let n = rows as usize;
            for r in top..bottom.saturating_sub(n) {
                copy_row(&mut self.cells, r + n, r);
            }
        } else if rows < 0 {
            let n = rows.unsigned_abs() as usize;
            for r in (top + n..bottom).rev() {
                copy_row(&mut self.cells, r - n, r);
            }
        }
    }
}

/// The corner of a floating window that is placed (`:help nvim_open_win`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anchor {
    /// The top left corner.
    #[default]
    NW,
    /// The top right corner.
    NE,
    /// The bottom left corner.
    SW,
    /// The bottom right corner.
    SE,
}

/// Where a grid goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Placement {
    /// A window of the layout, at a row and a column of the global grid.
    Window {
        /// The row.
        row: usize,
        /// The column.
        col: usize,
    },
    /// A floating window, placed against another grid.
    Float {
        /// The corner that is placed.
        anchor: Anchor,
        /// The grid it is placed against.
        anchor_grid: u64,
        /// The row on that grid (may be fractional).
        row: f32,
        /// The column on that grid.
        col: f32,
        /// Whether it can take the focus.
        focusable: bool,
        /// Above the windows of a lower `zindex`.
        zindex: u64,
    },
    /// The message area and the command line, at a row of the global grid.
    Message {
        /// The row.
        row: usize,
        /// Above the windows of a lower `zindex`.
        zindex: u64,
    },
}

/// What Neovim shows of a buffer in a window (`:help ui-event-win_viewport`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Viewport {
    /// The first line shown, from 0.
    pub topline: u64,
    /// The line after the last one shown.
    pub botline: u64,
    /// The line of the cursor.
    pub curline: u64,
    /// The column of the cursor.
    pub curcol: u64,
    /// The lines of the buffer.
    pub line_count: u64,
}

/// A window: a grid and where it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// Where it goes.
    pub placement: Placement,
    /// Hidden by Neovim (another tab page…).
    pub hidden: bool,
    /// What it shows of its buffer.
    pub viewport: Option<Viewport>,
    /// The order in which windows appeared, for those of the same `zindex`.
    order: u64,
}

/// A grid to draw, where it goes on the global grid, in cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// The grid.
    pub grid: u64,
    /// The row of its top.
    pub row: f32,
    /// The column of its left side.
    pub col: f32,
    /// What it is.
    pub kind: LayerKind,
}

/// The kinds of [`Layer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// The global grid.
    Root,
    /// A window of the layout.
    Window,
    /// The message area.
    Message,
    /// A floating window.
    Float,
}

/// A window scrolled: the view slides its text instead of jumping.
#[derive(Debug, Clone, PartialEq)]
pub struct Scroll {
    /// The grid.
    pub grid: u64,
    /// The rows the text moved up (down when negative).
    pub rows: i64,
    /// The rows of the grid that scrolled, `top..bottom`.
    pub top: usize,
    /// See `top`.
    pub bottom: usize,
    /// The grid before it scrolled: what slides out.
    pub before: Grid,
}

/// The shape of the cursor in a mode (`:help 'guicursor'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    /// A block over the cell.
    #[default]
    Block,
    /// A bar on the left of the cell.
    Vertical,
    /// A bar at the bottom of the cell.
    Horizontal,
}

/// The cursor in a mode.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mode {
    /// The name of the mode: `normal`, `insert`, `visual`, `cmdline_normal`…
    pub name: String,
    /// Its shape.
    pub shape: CursorShape,
    /// The part of the cell it covers, in percent (bars only).
    pub percentage: u8,
    /// Its style; 0 swaps the colors of the cell.
    pub style: u64,
    /// Blinking times, in milliseconds: wait, on, off (0: no blinking).
    pub blink: (u64, u64, u64),
}

/// Everything Neovim shows.
#[derive(Debug, Clone, Default)]
pub struct Screen {
    /// The grids, by number; 1 is the global grid.
    pub grids: HashMap<u64, Grid>,
    /// The windows, by the number of their grid.
    pub windows: HashMap<u64, Window>,
    /// The styles, by index; 0 is the default style.
    pub styles: HashMap<u64, Style>,
    /// The default text color.
    pub foreground: Rgb,
    /// The default background color.
    pub background: Rgb,
    /// The default color of underlines.
    pub special: Rgb,
    /// The grid of the cursor.
    pub cursor_grid: u64,
    /// The cursor, on its grid: row and column.
    pub cursor: (usize, usize),
    /// The cursor of each mode.
    pub modes: Vec<Mode>,
    /// The current mode (an index in `modes`).
    pub mode: usize,
    /// Whether Neovim wants the cursor styled by mode.
    pub cursor_style: bool,
    /// Whether Neovim is busy: the cursor is hidden.
    pub busy: bool,
    /// Whether Neovim takes the mouse.
    pub mouse: bool,
    /// The title of the window (`'title'`, `'titlestring'`).
    pub title: String,
    /// The options sent with `option_set`: `guifont`, `linespace`…
    pub options: HashMap<String, Value>,
    /// Grows at each flush: the screen changed.
    pub version: u64,
    /// The scrolls not taken yet by the view.
    pub scrolls: Vec<Scroll>,
    next_order: u64,
}

fn int(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_i64).unwrap_or_default()
}

fn uint(v: Option<&Value>) -> usize {
    usize::try_from(int(v)).unwrap_or_default()
}

fn float(v: Option<&Value>) -> f32 {
    v.and_then(|v| v.as_f64().or_else(|| v.as_i64().map(|i| i as f64)))
        .unwrap_or_default() as f32
}

fn get<'a>(map: &'a Value, key: &str) -> Option<&'a Value> {
    map.as_map()?
        .iter()
        .find(|(k, _)| k.as_str() == Some(key))
        .map(|(_, v)| v)
}

fn color(v: Option<&Value>) -> Option<Rgb> {
    v.and_then(Value::as_i64)
        .filter(|c| *c >= 0)
        .map(|c| c as Rgb)
}

fn flag(map: &Value, key: &str) -> bool {
    get(map, key).and_then(Value::as_bool).unwrap_or(false)
}

/// What a batch tells of a scroll, before it is applied.
fn scroll_hint(name: &str, a: &[Value]) -> Option<u64> {
    match name {
        "grid_scroll" => {
            let grid = int(a.first()) as u64;
            (grid != ROOT && int(a.get(3)) == 0).then_some(grid)
        }
        // Since Neovim 0.10: the lines scrolled, also for long jumps.
        "win_viewport" => {
            let grid = int(a.first()) as u64;
            (grid != ROOT && int(a.get(7)) != 0).then_some(grid)
        }
        _ => None,
    }
}

impl Screen {
    /// The global grid.
    pub fn root(&self) -> Option<&Grid> {
        self.grids.get(&ROOT)
    }

    /// Columns of the whole screen.
    pub fn width(&self) -> usize {
        self.root().map_or(0, |g| g.width)
    }

    /// Rows of the whole screen.
    pub fn height(&self) -> usize {
        self.root().map_or(0, |g| g.height)
    }

    /// The cursor of the current mode.
    pub fn current_mode(&self) -> Mode {
        self.modes.get(self.mode).cloned().unwrap_or_default()
    }

    /// The style of an index; the default style when unknown.
    pub fn style(&self, id: u64) -> Style {
        self.styles.get(&id).cloned().unwrap_or_default()
    }

    /// The colors of a style: text, background, special; with `reverse` applied.
    pub fn colors(&self, style: &Style) -> (Rgb, Rgb, Rgb) {
        let fg = style.foreground.unwrap_or(self.foreground);
        let bg = style.background.unwrap_or(self.background);
        let sp = style.special.unwrap_or(fg);
        if style.reverse {
            (bg, fg, sp)
        } else {
            (fg, bg, sp)
        }
    }

    /// Where the top left corner of a grid goes on the global grid, in cells.
    pub fn origin(&self, grid: u64) -> Option<(f32, f32)> {
        self.origin_at(grid, 0)
    }

    fn origin_at(&self, grid: u64, depth: usize) -> Option<(f32, f32)> {
        if grid == ROOT {
            return Some((0.0, 0.0));
        }
        let window = self.windows.get(&grid)?;
        match &window.placement {
            Placement::Window { row, col } => Some((*row as f32, *col as f32)),
            Placement::Message { row, .. } => Some((*row as f32, 0.0)),
            Placement::Float {
                anchor,
                anchor_grid,
                row,
                col,
                ..
            } => {
                if depth > 8 {
                    return None;
                }
                let (base_row, base_col) = self.origin_at(*anchor_grid, depth + 1)?;
                let size = self.grids.get(&grid);
                let (w, h) = size.map_or((0.0, 0.0), |g| (g.width as f32, g.height as f32));
                let mut top = base_row + row;
                let mut left = base_col + col;
                if matches!(anchor, Anchor::SW | Anchor::SE) {
                    top -= h;
                }
                if matches!(anchor, Anchor::NE | Anchor::SE) {
                    left -= w;
                }
                // Kept on the screen, as Neovim does without ext_multigrid.
                let (sw, sh) = (self.width() as f32, self.height() as f32);
                if sw > 0.0 && sh > 0.0 {
                    left = left.min(sw - w).max(0.0);
                    top = top.min(sh - h).max(0.0);
                }
                Some((top, left))
            }
        }
    }

    /// The grids to draw, from the bottom to the top.
    pub fn layers(&self) -> Vec<Layer> {
        let mut layers = Vec::new();
        if self.grids.contains_key(&ROOT) {
            layers.push((
                (0, 0),
                Layer {
                    grid: ROOT,
                    row: 0.0,
                    col: 0.0,
                    kind: LayerKind::Root,
                },
            ));
        }
        for (&grid, window) in &self.windows {
            if window.hidden || grid == ROOT || !self.grids.contains_key(&grid) {
                continue;
            }
            let Some((row, col)) = self.origin(grid) else {
                continue;
            };
            let (z, kind) = match &window.placement {
                Placement::Window { .. } => (1, LayerKind::Window),
                Placement::Float { zindex, .. } => (*zindex + 1, LayerKind::Float),
                Placement::Message { zindex, .. } => (*zindex + 1, LayerKind::Message),
            };
            layers.push((
                (z, window.order),
                Layer {
                    grid,
                    row,
                    col,
                    kind,
                },
            ));
        }
        layers.sort_by_key(|(key, _)| *key);
        layers.into_iter().map(|(_, l)| l).collect()
    }

    /// The grid under a cell of the screen, and the cell on that grid: where
    /// a click goes.
    pub fn grid_at(&self, row: usize, col: usize) -> (u64, usize, usize) {
        let (r, c) = (row as f32 + 0.5, col as f32 + 0.5);
        for layer in self.layers().iter().rev() {
            let Some(grid) = self.grids.get(&layer.grid) else {
                continue;
            };
            if let Some(Window {
                placement:
                    Placement::Float {
                        focusable: false, ..
                    },
                ..
            }) = self.windows.get(&layer.grid)
            {
                continue;
            }
            let (dr, dc) = (r - layer.row, c - layer.col);
            if dr >= 0.0 && dc >= 0.0 && dr < grid.height as f32 && dc < grid.width as f32 {
                return (layer.grid, dr as usize, dc as usize);
            }
        }
        (ROOT, row, col)
    }

    /// The whole screen as text, windows and floating windows included.
    pub fn text(&self) -> String {
        let (w, h) = (self.width(), self.height());
        let mut rows: Vec<Vec<&str>> = vec![vec![" "; w]; h];
        for layer in self.layers() {
            let Some(grid) = self.grids.get(&layer.grid) else {
                continue;
            };
            let (top, left) = (layer.row.round() as isize, layer.col.round() as isize);
            for r in 0..grid.height {
                for c in 0..grid.width {
                    let (y, x) = (top + r as isize, left + c as isize);
                    if y < 0 || x < 0 || y as usize >= h || x as usize >= w {
                        continue;
                    }
                    rows[y as usize][x as usize] = &grid.cells[r * grid.width + c].text;
                }
            }
        }
        rows.iter()
            .map(|r| r.concat().trim_end().to_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A row of the whole screen, without its trailing spaces.
    pub fn row_text(&self, row: usize) -> String {
        self.text().lines().nth(row).unwrap_or_default().to_owned()
    }

    /// The cursor on the whole screen, in cells: row and column.
    pub fn cursor_on_screen(&self) -> (f32, f32) {
        let (r, c) = self.origin(self.cursor_grid).unwrap_or_default();
        (r + self.cursor.0 as f32, c + self.cursor.1 as f32)
    }

    /// The cell under the cursor, on its grid.
    pub fn cursor_cell(&self) -> Option<&Cell> {
        self.grids
            .get(&self.cursor_grid)?
            .cell(self.cursor.0, self.cursor.1)
    }

    /// Takes the scrolls not taken yet.
    pub fn take_scrolls(&mut self) -> Vec<Scroll> {
        std::mem::take(&mut self.scrolls)
    }

    /// Applies a batch of redraw events (`:help ui-events`).
    pub fn apply(&mut self, events: &[Value]) {
        // The grids that scroll in this batch, as they are before it.
        let mut before: HashMap<u64, Grid> = HashMap::new();
        for (name, args) in Self::each(events) {
            if let Some(grid) = scroll_hint(name, args)
                && !before.contains_key(&grid)
                && let Some(g) = self.grids.get(&grid)
            {
                before.insert(grid, g.clone());
            }
        }
        let mut scrolled: HashMap<u64, (i64, usize, usize)> = HashMap::new();
        let mut delta: HashMap<u64, i64> = HashMap::new();
        for (name, args) in Self::each(events) {
            match name {
                "grid_scroll" if before.contains_key(&(int(args.first()) as u64)) => {
                    let grid = int(args.first()) as u64;
                    let entry =
                        scrolled
                            .entry(grid)
                            .or_insert((0, uint(args.get(1)), uint(args.get(2))));
                    entry.0 += int(args.get(5));
                }
                "win_viewport" => {
                    let d = int(args.get(7));
                    if d != 0 {
                        *delta.entry(int(args.first()) as u64).or_default() += d;
                    }
                }
                _ => {}
            }
            self.event(name, args);
        }
        for (grid, old) in before {
            let Some(now) = self.grids.get(&grid) else {
                continue;
            };
            if now.width != old.width || now.height != old.height {
                continue;
            }
            let (rows, top, bottom) = match scrolled.get(&grid) {
                Some(&(rows, top, bottom)) => (rows, top, bottom.min(now.height)),
                None => {
                    let d = delta.get(&grid).copied().unwrap_or(0);
                    (d, 0, now.height)
                }
            };
            let span = bottom.saturating_sub(top) as i64;
            let rows = rows.clamp(-span, span);
            if rows != 0 && span > 0 {
                self.scrolls.push(Scroll {
                    grid,
                    rows,
                    top,
                    bottom,
                    before: old,
                });
            }
        }
        // A view that does not take them keeps only the last ones.
        if self.scrolls.len() > 64 {
            let extra = self.scrolls.len() - 64;
            self.scrolls.drain(..extra);
        }
    }

    fn each(events: &[Value]) -> impl Iterator<Item = (&str, &[Value])> {
        events.iter().flat_map(|event| {
            let parts = event.as_array().map(Vec::as_slice).unwrap_or_default();
            let name = parts.first().and_then(Value::as_str).unwrap_or_default();
            parts
                .iter()
                .skip(1)
                .map(move |args| (name, args.as_array().map(Vec::as_slice).unwrap_or_default()))
        })
    }

    fn place(&mut self, grid: u64, placement: Placement) {
        let order = self.next_order;
        match self.windows.get_mut(&grid) {
            Some(window) => {
                // A window that becomes a float goes above those of its zindex.
                if std::mem::discriminant(&window.placement) != std::mem::discriminant(&placement) {
                    window.order = order;
                    self.next_order += 1;
                }
                window.placement = placement;
                window.hidden = false;
            }
            None => {
                self.windows.insert(
                    grid,
                    Window {
                        placement,
                        hidden: false,
                        viewport: None,
                        order,
                    },
                );
                self.next_order += 1;
            }
        }
    }

    fn event(&mut self, name: &str, a: &[Value]) {
        let grid = int(a.first()) as u64;
        match name {
            "grid_resize" => {
                let (w, h) = (uint(a.get(1)), uint(a.get(2)));
                // No screen is that large: a Neovim elsewhere can say
                // anything, and the memory of this computer is not its own.
                if w.checked_mul(h).is_none_or(|cells| cells > MOST_CELLS) {
                    return;
                }
                self.grids.entry(grid).or_default().resize(w, h);
                if self.cursor_grid == grid {
                    self.cursor.0 = self.cursor.0.min(h.saturating_sub(1));
                    self.cursor.1 = self.cursor.1.min(w.saturating_sub(1));
                }
            }
            "default_colors_set" => {
                self.foreground = color(a.first()).unwrap_or(0xffffff);
                self.background = color(a.get(1)).unwrap_or(0x000000);
                self.special = color(a.get(2)).unwrap_or(0xff0000);
            }
            "hl_attr_define" => {
                let id = int(a.first()) as u64;
                let Some(attrs) = a.get(1) else { return };
                let underline = if flag(attrs, "undercurl") {
                    Underline::Curl
                } else if flag(attrs, "underdouble") {
                    Underline::Double
                } else if flag(attrs, "underdotted") {
                    Underline::Dotted
                } else if flag(attrs, "underdashed") {
                    Underline::Dashed
                } else if flag(attrs, "underline") {
                    Underline::Line
                } else {
                    Underline::None
                };
                self.styles.insert(
                    id,
                    Style {
                        foreground: color(get(attrs, "foreground")),
                        background: color(get(attrs, "background")),
                        special: color(get(attrs, "special")),
                        reverse: flag(attrs, "reverse"),
                        italic: flag(attrs, "italic"),
                        bold: flag(attrs, "bold"),
                        strikethrough: flag(attrs, "strikethrough"),
                        underline,
                        blend: int(get(attrs, "blend")).clamp(0, 100) as u8,
                    },
                );
            }
            "grid_line" => {
                if let (Some(g), Some(cells)) = (
                    self.grids.get_mut(&grid),
                    a.get(3).and_then(Value::as_array),
                ) {
                    g.line(uint(a.get(1)), uint(a.get(2)), cells);
                }
            }
            "grid_clear" => {
                if let Some(g) = self.grids.get_mut(&grid) {
                    g.cells.fill(Cell::default());
                }
            }
            "grid_destroy" => {
                self.grids.remove(&grid);
                self.windows.remove(&grid);
            }
            "grid_cursor_goto" => {
                self.cursor_grid = grid;
                self.cursor = (uint(a.get(1)), uint(a.get(2)));
            }
            "grid_scroll" => {
                if let Some(g) = self.grids.get_mut(&grid) {
                    g.scroll(
                        uint(a.get(1)),
                        uint(a.get(2)),
                        uint(a.get(3)),
                        uint(a.get(4)),
                        int(a.get(5)),
                    );
                }
            }
            "win_pos" => {
                let placement = Placement::Window {
                    row: uint(a.get(2)),
                    col: uint(a.get(3)),
                };
                self.place(grid, placement);
            }
            "win_float_pos" => {
                let anchor = match a.get(2).and_then(Value::as_str) {
                    Some("NE") => Anchor::NE,
                    Some("SW") => Anchor::SW,
                    Some("SE") => Anchor::SE,
                    _ => Anchor::NW,
                };
                let placement = Placement::Float {
                    anchor,
                    anchor_grid: int(a.get(3)).max(1) as u64,
                    row: float(a.get(4)),
                    col: float(a.get(5)),
                    focusable: a.get(6).and_then(Value::as_bool).unwrap_or(true),
                    zindex: a
                        .get(7)
                        .and_then(Value::as_u64)
                        .filter(|z| *z > 0)
                        .unwrap_or(50),
                };
                self.place(grid, placement);
            }
            "msg_set_pos" => {
                let placement = Placement::Message {
                    row: uint(a.get(1)),
                    zindex: a
                        .get(4)
                        .and_then(Value::as_u64)
                        .filter(|z| *z > 0)
                        .unwrap_or(200),
                };
                self.place(grid, placement);
            }
            "win_hide" | "win_external_pos" => {
                if let Some(w) = self.windows.get_mut(&grid) {
                    w.hidden = true;
                }
            }
            "win_close" => {
                self.windows.remove(&grid);
            }
            "win_viewport" => {
                if let Some(w) = self.windows.get_mut(&grid) {
                    let n = |i: usize| a.get(i).and_then(Value::as_u64).unwrap_or_default();
                    w.viewport = Some(Viewport {
                        topline: n(2),
                        botline: n(3),
                        curline: n(4),
                        curcol: n(5),
                        line_count: n(6),
                    });
                }
            }
            "mode_info_set" => {
                self.cursor_style = a.first().and_then(Value::as_bool).unwrap_or(true);
                let infos = a
                    .get(1)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.modes = infos
                    .iter()
                    .map(|m| Mode {
                        name: get(m, "name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        shape: match get(m, "cursor_shape").and_then(Value::as_str) {
                            Some("vertical") => CursorShape::Vertical,
                            Some("horizontal") => CursorShape::Horizontal,
                            _ => CursorShape::Block,
                        },
                        percentage: int(get(m, "cell_percentage")).clamp(0, 100) as u8,
                        style: int(get(m, "attr_id")).max(0) as u64,
                        blink: (
                            int(get(m, "blinkwait")).max(0) as u64,
                            int(get(m, "blinkon")).max(0) as u64,
                            int(get(m, "blinkoff")).max(0) as u64,
                        ),
                    })
                    .collect();
            }
            "mode_change" => self.mode = uint(a.get(1)),
            "busy_start" => self.busy = true,
            "busy_stop" => self.busy = false,
            "mouse_on" => self.mouse = true,
            "mouse_off" => self.mouse = false,
            "set_title" => {
                self.title = a
                    .first()
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
            }
            "option_set" => {
                if let (Some(name), Some(value)) = (a.first().and_then(Value::as_str), a.get(1)) {
                    self.options.insert(name.to_owned(), value.clone());
                }
            }
            "flush" => self.version += 1,
            _ => {}
        }
    }

    /// The font of `guifont`: its families, and its size in points.
    pub fn guifont(&self) -> Option<(Vec<String>, Option<f32>)> {
        let text = self.options.get("guifont")?.as_str()?;
        parse_guifont(text)
    }

    /// The space added between rows (`linespace`), in pixels.
    pub fn linespace(&self) -> f32 {
        self.options
            .get("linespace")
            .and_then(Value::as_i64)
            .unwrap_or(0) as f32
    }
}

/// Reads `guifont`: `"JetBrains Mono,Symbols Nerd Font:h14:b"` gives the
/// families and the size. `None` when it is empty.
pub fn parse_guifont(text: &str) -> Option<(Vec<String>, Option<f32>)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut parts = text.split(':');
    let families = parts
        .next()
        .unwrap_or_default()
        .split(',')
        .map(|f| f.trim().replace('_', " ").replace("\\ ", " "))
        .filter(|f| !f.is_empty() && f != "*")
        .collect();
    let size = parts
        .filter_map(|p| p.strip_prefix('h'))
        .find_map(|n| n.parse::<f32>().ok())
        .filter(|s| (4.0..=96.0).contains(s));
    Some((families, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(name: &str, args: Vec<Vec<Value>>) -> Value {
        let mut v = vec![Value::from(name)];
        v.extend(args.into_iter().map(Value::Array));
        Value::Array(v)
    }

    fn line(grid: i64, row: i64, col: i64, cells: Vec<Value>) -> Vec<Value> {
        vec![
            grid.into(),
            row.into(),
            col.into(),
            Value::Array(cells),
            false.into(),
        ]
    }

    fn cell(text: &str, rest: &[i64]) -> Value {
        let mut v = vec![Value::from(text)];
        v.extend(rest.iter().map(|&n| Value::from(n)));
        Value::Array(v)
    }

    fn args(values: &[i64]) -> Vec<Value> {
        values.iter().map(|&v| Value::from(v)).collect()
    }

    /// A Neovim elsewhere can send anything: nothing of it stops VYRON.
    #[test]
    fn events_that_make_no_sense_change_nothing() {
        let mut s = Screen::default();
        let huge = i64::MAX;
        s.apply(&[
            ev("grid_resize", vec![args(&[1, 10, 3])]),
            ev(
                "grid_resize",
                vec![args(&[1, huge, huge]), args(&[2, huge, 1])],
            ),
            ev(
                "grid_line",
                vec![line(1, huge, huge, vec![cell("a", &[1, huge])])],
            ),
            ev(
                "grid_line",
                vec![line(1, 0, 8, vec![cell("a", &[1, huge])])],
            ),
            ev(
                "grid_scroll",
                vec![
                    args(&[1, 0, huge, 0, huge, huge, 0]),
                    args(&[1, 0, huge, 0, huge, i64::MIN, 0]),
                    args(&[1, 2, 1, 5, 2, 1, 0]),
                    args(&[1, -5, -1, -1, -1, -1, 0]),
                ],
            ),
            ev("grid_cursor_goto", vec![args(&[9, huge, huge])]),
            ev("win_pos", vec![args(&[7, 0, huge, huge])]),
            ev("mode_change", vec![vec!["normal".into(), huge.into()]]),
            Value::from("no event"),
            Value::Array(vec![]),
            ev("flush", vec![vec![]]),
        ]);
        assert_eq!((s.width(), s.height()), (10, 3));
        assert_eq!(s.row_text(0), "        aa");
        assert!(!s.grids.contains_key(&2));
        assert_eq!(s.cursor_cell(), None);
        assert_eq!(s.current_mode(), Mode::default());
        let _ = (s.layers(), s.cursor_on_screen(), s.grid_at(2, 9));
    }

    #[test]
    fn lines_styles_and_repeats() {
        let mut s = Screen::default();
        s.apply(&[
            ev("grid_resize", vec![args(&[1, 10, 3])]),
            ev(
                "default_colors_set",
                vec![vec![0xddddddi64.into(), 0x101010i64.into(), (-1i64).into()]],
            ),
            ev(
                "hl_attr_define",
                vec![vec![
                    7.into(),
                    Value::Map(vec![
                        ("foreground".into(), 0xff0000i64.into()),
                        ("bold".into(), true.into()),
                        ("undercurl".into(), true.into()),
                    ]),
                    Value::Map(vec![]),
                    Value::Array(vec![]),
                ]],
            ),
            ev(
                "grid_line",
                vec![
                    line(
                        1,
                        0,
                        0,
                        vec![cell("h", &[7]), cell("i", &[]), cell("!", &[0, 3])],
                    ),
                    line(
                        1,
                        1,
                        2,
                        vec![cell("世", &[0]), cell("", &[]), cell("x", &[])],
                    ),
                ],
            ),
            ev("grid_cursor_goto", vec![args(&[1, 1, 4])]),
            ev("flush", vec![vec![]]),
        ]);
        assert_eq!(s.text(), "hi!!!\n  世x\n");
        let root = s.root().unwrap();
        assert_eq!(root.cell(0, 1).unwrap().style, 7, "the style carries on");
        assert_eq!(root.cell(0, 2).unwrap().style, 0);
        let style = s.style(7);
        assert!(style.bold && style.underline == Underline::Curl);
        assert_eq!(s.colors(&style), (0xff0000, 0x101010, 0xff0000));
        assert_eq!(s.special, 0xff0000, "-1 is the default");
        assert_eq!(s.cursor_on_screen(), (1.0, 4.0));
        assert_eq!(s.version, 1);
    }

    #[test]
    fn windows_floats_and_messages_are_stacked() {
        let mut s = Screen::default();
        let fill = |grid: i64, rows: i64, text: &str| {
            (0..rows)
                .map(|r| line(grid, r, 0, vec![cell(text, &[0, 4])]))
                .collect::<Vec<_>>()
        };
        s.apply(&[
            ev(
                "grid_resize",
                vec![
                    args(&[1, 10, 6]),
                    args(&[2, 4, 3]),
                    args(&[4, 4, 2]),
                    args(&[5, 3, 2]),
                    args(&[6, 10, 1]),
                ],
            ),
            ev("grid_line", fill(2, 3, "a")),
            ev("grid_line", fill(4, 2, "b")),
            ev("grid_line", fill(5, 2, "f")),
            ev("grid_line", fill(6, 1, ":")),
            ev("win_pos", vec![args(&[2, 1000, 0, 0, 4, 3])]),
            ev("win_pos", vec![args(&[4, 1001, 0, 5, 4, 2])]),
            // A float below the cursor of window 2, then one past the edge.
            ev(
                "win_float_pos",
                vec![vec![
                    5.into(),
                    1002.into(),
                    "NW".into(),
                    2.into(),
                    1.into(),
                    1.into(),
                    false.into(),
                    50.into(),
                ]],
            ),
            ev(
                "msg_set_pos",
                vec![vec![6.into(), 5.into(), false.into(), "".into()]],
            ),
            ev("grid_cursor_goto", vec![args(&[4, 1, 2])]),
        ]);
        assert_eq!(
            s.text(),
            "aaaa bbbb\nafff bbbb\nafff\n\n\n::::",
            "floats above windows"
        );
        let kinds: Vec<_> = s.layers().iter().map(|l| (l.grid, l.kind)).collect();
        assert_eq!(
            kinds,
            [
                (1, LayerKind::Root),
                (2, LayerKind::Window),
                (4, LayerKind::Window),
                (5, LayerKind::Float),
                (6, LayerKind::Message),
            ]
        );
        assert_eq!(s.cursor_on_screen(), (1.0, 7.0));
        assert_eq!(s.grid_at(1, 6), (4, 1, 1));
        assert_eq!(s.grid_at(1, 2), (2, 1, 2), "a float that takes no focus");
        assert_eq!(s.grid_at(5, 3), (6, 0, 3));

        // Anchored at its bottom right corner, against the edge: kept inside.
        s.apply(&[ev(
            "win_float_pos",
            vec![vec![
                5.into(),
                1002.into(),
                "SE".into(),
                1.into(),
                1.into(),
                12.into(),
                true.into(),
                300.into(),
            ]],
        )]);
        assert_eq!(s.origin(5), Some((0.0, 7.0)));
        assert_eq!(s.layers().last().unwrap().grid, 5, "a higher zindex");
        assert_eq!(s.grid_at(0, 8), (5, 0, 1));

        s.apply(&[ev("win_hide", vec![args(&[4])])]);
        assert!(!s.layers().iter().any(|l| l.grid == 4));
        s.apply(&[
            ev("win_close", vec![args(&[5])]),
            ev("grid_destroy", vec![args(&[2])]),
        ]);
        assert_eq!(s.layers().len(), 2);
    }

    #[test]
    fn a_window_that_scrolls_gives_what_slides_out() {
        let mut s = Screen::default();
        let rows: Vec<Vec<Value>> = (0..4)
            .map(|r| line(2, r, 0, vec![cell(&r.to_string(), &[0, 3])]))
            .collect();
        s.apply(&[
            ev("grid_resize", vec![args(&[1, 3, 5]), args(&[2, 3, 4])]),
            ev("win_pos", vec![args(&[2, 1000, 0, 0, 3, 4])]),
            ev("grid_line", rows),
        ]);
        assert!(s.take_scrolls().is_empty());
        s.apply(&[
            ev("grid_scroll", vec![args(&[2, 0, 4, 0, 3, 1, 0])]),
            ev("grid_line", vec![line(2, 3, 0, vec![cell("4", &[0, 3])])]),
            ev("flush", vec![vec![]]),
        ]);
        assert_eq!(s.grids[&2].text(), "111\n222\n333\n444");
        let scrolls = s.take_scrolls();
        assert_eq!(scrolls.len(), 1);
        assert_eq!(
            (
                scrolls[0].grid,
                scrolls[0].rows,
                scrolls[0].top,
                scrolls[0].bottom
            ),
            (2, 1, 0, 4)
        );
        assert_eq!(scrolls[0].before.text(), "000\n111\n222\n333");

        // A long jump, told by win_viewport (Neovim 0.10): no grid_scroll.
        s.apply(&[ev(
            "win_viewport",
            vec![args(&[2, 1000, 40, 44, 41, 0, 100, -30])],
        )]);
        let scrolls = s.take_scrolls();
        assert_eq!(scrolls[0].rows, -4, "no more than the window");
        assert_eq!(s.windows[&2].viewport.unwrap().line_count, 100);

        // Down, in part of the window.
        s.apply(&[ev("grid_scroll", vec![args(&[2, 1, 4, 0, 3, -2, 0])])]);
        assert_eq!(s.grids[&2].text(), "111\n222\n333\n222");
        let scrolls = s.take_scrolls();
        assert_eq!((scrolls[0].rows, scrolls[0].top), (-2, 1));
        s.apply(&[ev("grid_resize", vec![args(&[2, 2, 2])])]);
        assert_eq!(s.grids[&2].text(), "11\n22");
        s.apply(&[ev("grid_clear", vec![args(&[2])])]);
        assert_eq!(s.grids[&2].text(), "\n");
    }

    #[test]
    fn modes_options_and_title() {
        let mut s = Screen::default();
        s.apply(&[
            ev(
                "mode_info_set",
                vec![vec![
                    true.into(),
                    Value::Array(vec![
                        Value::Map(vec![
                            ("name".into(), "normal".into()),
                            ("cursor_shape".into(), "block".into()),
                        ]),
                        Value::Map(vec![
                            ("name".into(), "insert".into()),
                            ("cursor_shape".into(), "vertical".into()),
                            ("cell_percentage".into(), 25.into()),
                            ("blinkon".into(), 400.into()),
                        ]),
                    ]),
                ]],
            ),
            ev("mode_change", vec![vec!["insert".into(), 1.into()]]),
            ev(
                "option_set",
                vec![
                    vec!["guifont".into(), "FiraCode Nerd Font,Hack:h13.5:b".into()],
                    vec!["linespace".into(), 2.into()],
                ],
            ),
            ev("set_title", vec![vec!["main.rs - NVIM".into()]]),
        ]);
        let m = s.current_mode();
        assert_eq!(
            (m.shape, m.percentage, m.blink.1),
            (CursorShape::Vertical, 25, 400)
        );
        assert_eq!(
            s.guifont(),
            Some((vec!["FiraCode Nerd Font".into(), "Hack".into()], Some(13.5)))
        );
        assert_eq!(s.linespace(), 2.0);
        assert_eq!(s.title, "main.rs - NVIM");
        assert_eq!(parse_guifont(""), None);
        assert_eq!(
            parse_guifont("Iosevka_Term:h99"),
            Some((vec!["Iosevka Term".into()], None))
        );
    }
}
