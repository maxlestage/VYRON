//! The screen of Neovim, from its `ext_linegrid` redraw events.
//!
//! See `:help ui-linegrid`. Only the global grid is used (no
//! `ext_multigrid`): it holds the windows, the status lines, the command
//! line and the floating windows, exactly as Neovim lays them out.

use rmpv::Value;
use std::collections::HashMap;

/// A color, `0xRRGGBB`.
pub type Rgb = u32;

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
    /// How much of the background shows through a floating window, 0–100.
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

/// One cell of the grid.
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
    /// Columns.
    pub width: usize,
    /// Rows.
    pub height: usize,
    /// The cells, row after row.
    pub cells: Vec<Cell>,
    /// The styles, by index; 0 is the default style.
    pub styles: HashMap<u64, Style>,
    /// The default text color.
    pub foreground: Rgb,
    /// The default background color.
    pub background: Rgb,
    /// The default color of underlines.
    pub special: Rgb,
    /// The cursor: row and column.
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
}

fn int(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_i64).unwrap_or_default()
}

fn uint(v: Option<&Value>) -> usize {
    usize::try_from(int(v)).unwrap_or_default()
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

impl Screen {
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

    /// The whole screen as text, for tests.
    pub fn text(&self) -> String {
        (0..self.height)
            .map(|r| self.row_text(r))
            .collect::<Vec<_>>()
            .join("\n")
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

    /// Applies a batch of redraw events (`:help ui-events`).
    pub fn apply(&mut self, events: &[Value]) {
        for event in events {
            let Some(parts) = event.as_array() else {
                continue;
            };
            let Some(name) = parts.first().and_then(Value::as_str) else {
                continue;
            };
            for args in &parts[1..] {
                let args = args.as_array().map(Vec::as_slice).unwrap_or_default();
                self.event(name, args);
            }
        }
    }

    fn event(&mut self, name: &str, a: &[Value]) {
        match name {
            "grid_resize" => self.resize(uint(a.get(1)), uint(a.get(2))),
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
                let row = uint(a.get(1));
                let mut col = uint(a.get(2));
                let Some(cells) = a.get(3).and_then(Value::as_array) else {
                    return;
                };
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
            "grid_clear" => self.cells.fill(Cell::default()),
            "grid_cursor_goto" => self.cursor = (uint(a.get(1)), uint(a.get(2))),
            "grid_scroll" => {
                let (top, bottom) = (uint(a.get(1)), uint(a.get(2)));
                let (left, right) = (uint(a.get(3)), uint(a.get(4)));
                let rows = int(a.get(5));
                self.scroll(
                    top,
                    bottom.min(self.height),
                    left,
                    right.min(self.width),
                    rows,
                );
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
        self.cursor.0 = self.cursor.0.min(height.saturating_sub(1));
        self.cursor.1 = self.cursor.1.min(width.saturating_sub(1));
    }

    /// Moves a region up (`rows > 0`) or down (`rows < 0`); the rows left
    /// behind are redrawn by Neovim.
    fn scroll(&mut self, top: usize, bottom: usize, left: usize, right: usize, rows: i64) {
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

    fn line(row: i64, col: i64, cells: Vec<Value>) -> Vec<Value> {
        vec![
            1.into(),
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

    #[test]
    fn lines_styles_and_repeats() {
        let mut s = Screen::default();
        s.apply(&[
            ev("grid_resize", vec![vec![1.into(), 10.into(), 3.into()]]),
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
                        0,
                        0,
                        vec![cell("h", &[7]), cell("i", &[]), cell("!", &[0, 3])],
                    ),
                    line(1, 2, vec![cell("世", &[0]), cell("", &[]), cell("x", &[])]),
                ],
            ),
            ev("grid_cursor_goto", vec![vec![1.into(), 1.into(), 4.into()]]),
            ev("flush", vec![vec![]]),
        ]);
        assert_eq!(s.text(), "hi!!!\n  世x\n");
        assert_eq!(s.cell(0, 1).unwrap().style, 7, "the style carries on");
        assert_eq!(s.cell(0, 2).unwrap().style, 0);
        let style = s.style(7);
        assert!(style.bold && style.underline == Underline::Curl);
        assert_eq!(s.colors(&style), (0xff0000, 0x101010, 0xff0000));
        assert_eq!(s.special, 0xff0000, "-1 is the default");
        assert_eq!(s.cursor, (1, 4));
        assert_eq!(s.version, 1);
    }

    #[test]
    fn scrolling_and_resizing() {
        let mut s = Screen::default();
        let rows: Vec<Vec<Value>> = (0..4)
            .map(|r| line(r, 0, vec![cell(&r.to_string(), &[0, 3])]))
            .collect();
        s.apply(&[
            ev("grid_resize", vec![vec![1.into(), 3.into(), 4.into()]]),
            ev("grid_line", rows),
        ]);
        assert_eq!(s.text(), "000\n111\n222\n333");
        s.apply(&[ev(
            "grid_scroll",
            vec![vec![
                1.into(),
                0.into(),
                3.into(),
                0.into(),
                3.into(),
                1.into(),
                0.into(),
            ]],
        )]);
        assert_eq!(
            s.text(),
            "111\n222\n222\n333",
            "up: row 2 is left to redraw"
        );
        s.apply(&[ev(
            "grid_scroll",
            vec![vec![
                1.into(),
                0.into(),
                4.into(),
                0.into(),
                2.into(),
                (-2i64).into(),
                0.into(),
            ]],
        )]);
        assert_eq!(s.text(), "111\n222\n112\n223");
        s.apply(&[ev("grid_resize", vec![vec![1.into(), 2.into(), 2.into()]])]);
        assert_eq!(s.text(), "11\n22");
        s.apply(&[ev("grid_clear", vec![vec![1.into()]])]);
        assert_eq!(s.text(), "\n");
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
