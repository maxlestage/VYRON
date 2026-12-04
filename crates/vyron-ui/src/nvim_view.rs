//! Neovim in the window: its screen drawn cell by cell, the keyboard and the
//! mouse sent to it, the way Neovide does.

use egui::{Align2, Color32, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Ui, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use vyron_nvim::{CursorShape, MouseButton, Neovim, Rgb, Screen, Underline};

/// The font family of Neovim's screen.
pub(crate) const FAMILY: &str = "vyron-nvim";

/// A running Neovim and what its view remembers between frames.
pub(crate) struct NvimView {
    pub nvim: Neovim,
    /// Where the cursor is drawn, while it glides to its cell.
    cursor_from: Pos2,
    cursor_to: Pos2,
    cursor_since: f64,
    /// When the cursor last moved, for blinking.
    moved_at: f64,
    /// The button held, and the cell it was last seen on.
    held: Option<(MouseButton, (usize, usize))>,
    /// Wheel movement not yet sent, in rows.
    wheel: egui::Vec2,
    /// When a key was last typed, to hide the mouse.
    typed_at: f64,
    /// Whether the view had the focus once.
    pub focused_once: bool,
}

impl NvimView {
    pub fn new(nvim: Neovim) -> NvimView {
        NvimView {
            nvim,
            cursor_from: Pos2::ZERO,
            cursor_to: Pos2::ZERO,
            cursor_since: 0.0,
            moved_at: 0.0,
            held: None,
            wheel: egui::Vec2::ZERO,
            typed_at: f64::NEG_INFINITY,
            focused_once: false,
        }
    }

    /// The font families and size asked by `guifont`, or else by Neovide's
    /// `config.toml`, or else `fallback`; times `g:neovide_scale_factor`.
    pub fn font(&self, neovide: &vyron_nvim::NeovideConfig, fallback: f32) -> (Vec<String>, f32) {
        let (families, size) = match self.nvim.screen().guifont() {
            Some((families, size)) => (families, size),
            None => (neovide.font.clone(), neovide.font_size),
        };
        let scale = self
            .nvim
            .var_f32("neovide_scale_factor")
            .filter(|s| (0.2..=5.0).contains(s))
            .unwrap_or(1.0);
        (families, size.unwrap_or(fallback) * scale)
    }
}

/// The color of an `0xRRGGBB`.
fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Neovim's name for a key, with its modifiers: `<C-w>`, `<S-Tab>`, `<Esc>`.
/// `None` for keys that come as text (letters without Control…).
pub(crate) fn key_notation(key: egui::Key, m: egui::Modifiers, mac: bool) -> Option<String> {
    use egui::Key;
    let named = match key {
        Key::Escape => Some("Esc"),
        Key::Enter => Some("CR"),
        Key::Tab => Some("Tab"),
        Key::Backspace => Some("BS"),
        Key::Delete => Some("Del"),
        Key::Insert => Some("Insert"),
        Key::Home => Some("Home"),
        Key::End => Some("End"),
        Key::PageUp => Some("PageUp"),
        Key::PageDown => Some("PageDown"),
        Key::ArrowUp => Some("Up"),
        Key::ArrowDown => Some("Down"),
        Key::ArrowLeft => Some("Left"),
        Key::ArrowRight => Some("Right"),
        _ => None,
    };
    let function = {
        let name = key.name();
        name.strip_prefix('F')
            .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            .map(|_| name.to_owned())
    };
    // On macOS, Option makes characters (é, ©…): they come as text.
    let alt = m.alt && !mac;
    let ctrl = m.ctrl;
    let cmd = mac && m.mac_cmd;
    let mut prefix = String::new();
    if ctrl {
        prefix.push_str("C-");
    }
    if alt {
        prefix.push_str("M-");
    }
    if cmd {
        prefix.push_str("D-");
    }
    if let Some(name) = named.map(String::from).or(function) {
        if m.shift {
            prefix.push_str("S-");
        }
        return Some(format!("<{prefix}{name}>"));
    }
    if prefix.is_empty() {
        return None;
    }
    let text = match key {
        Key::Space => "Space".to_owned(),
        Key::Minus => "-".into(),
        Key::Plus => "+".into(),
        Key::Equals => "=".into(),
        Key::Comma => ",".into(),
        Key::Period => ".".into(),
        Key::Slash => "/".into(),
        Key::Backslash => "Bslash".into(),
        Key::Semicolon => ";".into(),
        Key::Colon => ":".into(),
        Key::Quote => "'".into(),
        Key::Backtick => "`".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        Key::OpenCurlyBracket => "{".into(),
        Key::CloseCurlyBracket => "}".into(),
        Key::Pipe => "Bar".into(),
        Key::Questionmark => "?".into(),
        Key::Exclamationmark => "!".into(),
        other => {
            let name = other.name();
            if name.len() == 1 {
                name.to_ascii_lowercase()
            } else {
                name.strip_prefix("Num")
                    .filter(|d| d.len() == 1)?
                    .to_owned()
            }
        }
    };
    let shift = if m.shift { "S-" } else { "" };
    Some(format!("<{prefix}{shift}{text}>"))
}

/// Text as keys: `<` is written `<lt>`.
pub(crate) fn escape(text: &str) -> String {
    text.replace('<', "<lt>")
}

fn mouse_modifiers(m: egui::Modifiers) -> String {
    let mut s = String::new();
    if m.ctrl {
        s.push('C');
    }
    if m.shift {
        s.push('S');
    }
    if m.alt {
        s.push('A');
    }
    if m.mac_cmd {
        s.push('D');
    }
    s
}

/// The font files installed on the computer, by the simplified name of the
/// file: `JetBrainsMonoNerdFont-Regular.ttf` → `jetbrainsmononerdfontregular`.
fn installed_fonts() -> &'static Vec<(String, PathBuf)> {
    static FONTS: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
        if cfg!(windows) {
            if let Ok(w) = std::env::var("WINDIR") {
                dirs.push(PathBuf::from(w).join("Fonts"));
            }
            if let Ok(l) = std::env::var("LOCALAPPDATA") {
                dirs.push(
                    PathBuf::from(l)
                        .join("Microsoft")
                        .join("Windows")
                        .join("Fonts"),
                );
            }
        } else if cfg!(target_os = "macos") {
            if let Some(h) = &home {
                dirs.push(h.join("Library/Fonts"));
            }
            dirs.push("/Library/Fonts".into());
            dirs.push("/System/Library/Fonts".into());
        } else {
            if let Some(h) = &home {
                dirs.push(h.join(".local/share/fonts"));
                dirs.push(h.join(".fonts"));
            }
            dirs.push("/usr/share/fonts".into());
            dirs.push("/usr/local/share/fonts".into());
        }
        let mut found = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> = dirs.into_iter().map(|d| (d, 0)).collect();
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let path = e.path();
                if path.is_dir() {
                    if depth < 5 {
                        stack.push((path, depth + 1));
                    }
                } else if let Some(ext) = path.extension().and_then(|x| x.to_str())
                    && matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    found.push((simplify(stem), path));
                }
            }
        }
        found
    })
}

fn simplify(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The file of the regular face of a font family, among `fonts`.
fn pick_font<'a>(family: &str, fonts: &'a [(String, PathBuf)]) -> Option<&'a Path> {
    let family = simplify(family);
    if family.is_empty() {
        return None;
    }
    const STYLES: [&str; 12] = [
        "bold",
        "italic",
        "light",
        "thin",
        "medium",
        "semibold",
        "extrabold",
        "black",
        "oblique",
        "heavy",
        "condensed",
        "extralight",
    ];
    fonts
        .iter()
        .filter_map(|(name, path)| {
            let rest = name.strip_prefix(&family)?;
            let rest = rest.strip_suffix("regular").unwrap_or(rest);
            if STYLES.iter().any(|s| rest.contains(s)) {
                return None;
            }
            // The plain family first, then its variants (Mono, Propo…).
            Some((rest.len(), path.as_path()))
        })
        .min_by_key(|(len, _)| *len)
        .map(|(_, p)| p)
}

/// The bytes of the first family found on the computer, with its name.
pub(crate) fn load_font(families: &[String]) -> Option<(String, Vec<u8>)> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Vec<u8>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    for family in families {
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = cache
            .entry(family.clone())
            .or_insert_with(|| {
                let path = pick_font(family, installed_fonts())?;
                tracing::info!("font {family}: {}", path.display());
                std::fs::read(path).ok()
            })
            .clone();
        if let Some(bytes) = bytes {
            return Some((family.clone(), bytes));
        }
    }
    None
}

/// The id of Neovim's screen, which takes the keyboard.
pub(crate) fn screen_id() -> egui::Id {
    egui::Id::unique("vyron-nvim-screen")
}

/// Draws Neovim, sends it the keyboard and the mouse.
pub(crate) fn show(ui: &mut Ui, view: &mut NvimView, size: f32) {
    let rect = ui.available_rect_before_wrap();
    let id = screen_id();
    let response = ui.interact(rect, id, Sense::click_and_drag());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, "Neovim"));
    if response.clicked() || response.drag_started() || !view.focused_once {
        response.request_focus();
        view.focused_once = true;
    }
    let focused = response.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
    }
    let font = FontId::new(size, FontFamily::Name(FAMILY.into()));
    let (cell_w, font_h) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
    let screen = view.nvim.screen();
    let row_h = (font_h + screen.linespace()).max(1.0);
    let pad = |name: &str| view.nvim.var_f32(name).unwrap_or(0.0).clamp(0.0, 200.0);
    let (pt, pb, pl, pr) = (
        pad("neovide_padding_top"),
        pad("neovide_padding_bottom"),
        pad("neovide_padding_left"),
        pad("neovide_padding_right"),
    );
    let inner = Rect::from_min_max(rect.min + vec2(pl + 2.0, pt + 2.0), rect.max - vec2(pr, pb));
    let cols = ((inner.width() / cell_w).floor() as usize).max(10);
    let rows = ((inner.height() / row_h).floor() as usize).max(3);
    let now = ui.input(|i| i.time);
    if focused {
        handle_input(ui, view, inner, vec2(cell_w, row_h), now);
    }
    view.nvim.resize(cols, rows);
    paint(
        ui, view, rect, inner, &font, cell_w, row_h, font_h, focused, now,
    );
    if view.nvim.var_bool("neovide_hide_mouse_when_typing") == Some(true)
        && now - view.typed_at < 1.5
        && response.hovered()
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    } else if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
}

fn cell_at(inner: Rect, cell: egui::Vec2, pos: Pos2, screen: &Screen) -> (usize, usize) {
    let col = ((pos.x - inner.left()) / cell.x).floor().max(0.0) as usize;
    let row = ((pos.y - inner.top()) / cell.y).floor().max(0.0) as usize;
    (
        row.min(screen.height.saturating_sub(1)),
        col.min(screen.width.saturating_sub(1)),
    )
}

fn handle_input(ui: &mut Ui, view: &mut NvimView, inner: Rect, cell: egui::Vec2, now: f64) {
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let events = ui.input(|i| i.events.clone());
    let modifiers = ui.input(|i| i.modifiers);
    let mut keys = String::new();
    for event in events {
        match event {
            egui::Event::Text(text) => keys.push_str(&escape(&text)),
            egui::Event::Ime(egui::ImeEvent::Commit(text)) => keys.push_str(&escape(&text)),
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if let Some(k) = key_notation(key, modifiers, mac) {
                    keys.push_str(&k);
                }
            }
            // egui turns these shortcuts into clipboard events: Neovim gets the keys,
            // as in Neovide (`<C-v>` is the visual block).
            egui::Event::Copy => keys.push_str(if mac { "<D-c>" } else { "<C-c>" }),
            egui::Event::Cut => keys.push_str(if mac { "<D-x>" } else { "<C-x>" }),
            egui::Event::Paste(text) => {
                if !mac && modifiers.ctrl {
                    keys.push_str("<C-v>");
                } else {
                    if !keys.is_empty() {
                        view.nvim.input(&std::mem::take(&mut keys));
                    }
                    view.nvim.paste(&text);
                }
            }
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
                ..
            } => {
                let button = match button {
                    egui::PointerButton::Primary => MouseButton::Left,
                    egui::PointerButton::Secondary => MouseButton::Right,
                    egui::PointerButton::Middle => MouseButton::Middle,
                    _ => continue,
                };
                let at = cell_at(inner, cell, pos, view.nvim.screen());
                if pressed && inner.expand(4.0).contains(pos) {
                    view.held = Some((button, at));
                    view.nvim
                        .mouse(button, "press", &mouse_modifiers(modifiers), at.0, at.1);
                } else if !pressed && view.held.is_some_and(|(b, _)| b == button) {
                    view.held = None;
                    view.nvim
                        .mouse(button, "release", &mouse_modifiers(modifiers), at.0, at.1);
                }
            }
            egui::Event::PointerMoved(pos) => {
                if let Some((button, last)) = view.held {
                    let at = cell_at(inner, cell, pos, view.nvim.screen());
                    if at != last {
                        view.held = Some((button, at));
                        view.nvim
                            .mouse(button, "drag", &mouse_modifiers(modifiers), at.0, at.1);
                    }
                }
            }
            egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } => {
                let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
                    continue;
                };
                if !inner.contains(pos) {
                    continue;
                }
                let rows = match unit {
                    egui::MouseWheelUnit::Point => delta / cell,
                    egui::MouseWheelUnit::Line => delta,
                    egui::MouseWheelUnit::Page => delta * 10.0,
                };
                view.wheel += rows;
                let at = cell_at(inner, cell, pos, view.nvim.screen());
                let m = mouse_modifiers(modifiers);
                while view.wheel.y >= 1.0 {
                    view.wheel.y -= 1.0;
                    view.nvim.mouse(MouseButton::Wheel, "up", &m, at.0, at.1);
                }
                while view.wheel.y <= -1.0 {
                    view.wheel.y += 1.0;
                    view.nvim.mouse(MouseButton::Wheel, "down", &m, at.0, at.1);
                }
                while view.wheel.x >= 1.0 {
                    view.wheel.x -= 1.0;
                    view.nvim.mouse(MouseButton::Wheel, "left", &m, at.0, at.1);
                }
                while view.wheel.x <= -1.0 {
                    view.wheel.x += 1.0;
                    view.nvim.mouse(MouseButton::Wheel, "right", &m, at.0, at.1);
                }
            }
            _ => {}
        }
    }
    if !keys.is_empty() {
        view.typed_at = now;
        view.nvim.input(&keys);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint(
    ui: &mut Ui,
    view: &mut NvimView,
    rect: Rect,
    inner: Rect,
    font: &FontId,
    cell_w: f32,
    row_h: f32,
    font_h: f32,
    focused: bool,
    now: f64,
) {
    let painter = ui.painter_at(rect);
    let screen = view.nvim.screen();
    painter.rect_filled(rect, 0.0, rgb(screen.background));
    let text_dy = (row_h - font_h) / 2.0;
    let pos = |row: usize, col: usize| inner.min + vec2(col as f32 * cell_w, row as f32 * row_h);
    let mut styles: HashMap<u64, (Color32, Color32, Color32, vyron_nvim::Style)> = HashMap::new();
    let mut style_of = |id: u64| {
        styles
            .entry(id)
            .or_insert_with(|| {
                let style = screen.style(id);
                let (fg, bg, sp) = screen.colors(&style);
                (rgb(fg), rgb(bg), rgb(sp), style)
            })
            .clone()
    };
    let default_bg = rgb(screen.background);
    for row in 0..screen.height {
        let y = inner.top() + row as f32 * row_h;
        // Backgrounds, in runs.
        let mut col = 0;
        while col < screen.width {
            let id = screen.cell(row, col).map(|c| c.style).unwrap_or(0);
            let (_, bg, _, _) = style_of(id);
            let start = col;
            while col < screen.width && screen.cell(row, col).map(|c| c.style).unwrap_or(0) == id {
                col += 1;
            }
            if bg != default_bg {
                let r = Rect::from_min_max(
                    pos(row, start),
                    egui::pos2(inner.left() + col as f32 * cell_w, y + row_h),
                );
                painter.rect_filled(r.expand2(vec2(0.0, 0.5)), 0.0, bg);
            }
        }
        // Text, in runs of plain characters; others one by one, centred in their cells.
        let mut col = 0;
        while col < screen.width {
            let Some(cell) = screen.cell(row, col) else {
                break;
            };
            let id = cell.style;
            let (fg, _, sp, style) = style_of(id);
            let start = col;
            let mut text = String::new();
            let mut wide = false;
            while col < screen.width {
                let Some(c) = screen.cell(row, col) else {
                    break;
                };
                if c.style != id {
                    break;
                }
                let plain = c.text.len() == 1 && c.text.is_ascii();
                if !plain && !text.is_empty() {
                    break;
                }
                text.push_str(&c.text);
                col += 1;
                if !plain {
                    wide = screen.cell(row, col).is_some_and(|n| n.text.is_empty());
                    if wide {
                        col += 1;
                    }
                    break;
                }
            }
            if col == start {
                col += 1;
                continue;
            }
            let at = pos(row, start) + vec2(0.0, text_dy);
            let span = (col - start) as f32 * cell_w;
            if !text.trim().is_empty() {
                let mut job = egui::text::LayoutJob::single_section(
                    text.clone(),
                    egui::TextFormat {
                        font_id: font.clone(),
                        color: fg,
                        italics: style.italic,
                        ..Default::default()
                    },
                );
                job.wrap.max_rows = 1;
                let galley = painter.layout_job(job);
                let x = if text.is_ascii() {
                    at.x
                } else {
                    at.x + ((span - galley.size().x) / 2.0).max(0.0)
                };
                painter.galley(egui::pos2(x, at.y), galley.clone(), fg);
                if style.bold {
                    painter.galley(egui::pos2(x + 0.6, at.y), galley, fg);
                }
            }
            let base = y + row_h - 1.5;
            let x0 = inner.left() + start as f32 * cell_w;
            let x1 = x0 + span;
            let line = Stroke::new(1.0, sp);
            match style.underline {
                Underline::None => {}
                Underline::Line => {
                    painter.line_segment([egui::pos2(x0, base), egui::pos2(x1, base)], line);
                }
                Underline::Double => {
                    painter.line_segment([egui::pos2(x0, base), egui::pos2(x1, base)], line);
                    painter.line_segment(
                        [egui::pos2(x0, base - 2.0), egui::pos2(x1, base - 2.0)],
                        line,
                    );
                }
                Underline::Dotted | Underline::Dashed => {
                    let step = if style.underline == Underline::Dotted {
                        2.0
                    } else {
                        5.0
                    };
                    let mut x = x0;
                    while x < x1 {
                        painter.line_segment(
                            [
                                egui::pos2(x, base),
                                egui::pos2((x + step / 2.0).min(x1), base),
                            ],
                            line,
                        );
                        x += step;
                    }
                }
                Underline::Curl => {
                    let mut points = Vec::new();
                    let mut x = x0;
                    let mut up = true;
                    while x <= x1 {
                        points.push(egui::pos2(x, if up { base - 1.5 } else { base + 0.5 }));
                        up = !up;
                        x += 2.0;
                    }
                    painter.add(egui::Shape::line(points, line));
                }
            }
            if style.strikethrough {
                let mid = y + row_h / 2.0;
                painter.line_segment(
                    [egui::pos2(x0, mid), egui::pos2(x1, mid)],
                    Stroke::new(1.0, fg),
                );
            }
            let _ = wide;
        }
    }
    // The cursor glides to its cell (`g:neovide_cursor_animation_length`).
    if screen.busy || screen.height == 0 {
        return;
    }
    let (row, col) = screen.cursor;
    let target = pos(row, col);
    if target != view.cursor_to {
        view.cursor_from = if view.cursor_since == 0.0 {
            target
        } else {
            glide(
                view.cursor_from,
                view.cursor_to,
                view.cursor_since,
                now,
                0.08,
            )
        };
        view.cursor_to = target;
        view.cursor_since = now;
        view.moved_at = now;
    }
    let length = view
        .nvim
        .var_f32("neovide_cursor_animation_length")
        .unwrap_or(0.08)
        .clamp(0.0, 2.0) as f64;
    let at = if length <= 0.0 {
        target
    } else {
        glide(
            view.cursor_from,
            view.cursor_to,
            view.cursor_since,
            now,
            length,
        )
    };
    if at != target {
        ui.ctx().request_repaint();
    }
    let mode = screen.current_mode();
    // Blinking, as `guicursor` says.
    let (wait, on, off) = mode.blink;
    if focused && wait > 0 && on > 0 && off > 0 {
        let t = ((now - view.moved_at) * 1000.0) as u64;
        if t >= wait {
            let phase = (t - wait) % (on + off);
            let next = if phase < on {
                on - phase
            } else {
                on + off - phase
            };
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(next.max(16)));
            if phase >= on {
                return;
            }
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(wait - t));
        }
    }
    let cell = screen.cell(row, col).cloned().unwrap_or_default();
    let wide = screen.cell(row, col + 1).is_some_and(|c| c.text.is_empty());
    let width = if wide { cell_w * 2.0 } else { cell_w };
    let (cell_fg, cell_bg, _, _) = style_of(cell.style);
    let (fill, text_color) = if mode.style == 0 {
        (cell_fg, cell_bg)
    } else {
        let (fg, bg, _, _) = style_of(mode.style);
        (bg, fg)
    };
    let full = Rect::from_min_size(at, vec2(width, row_h));
    if !focused {
        painter.rect_stroke(
            full.shrink(0.5),
            0.0,
            Stroke::new(1.0, fill),
            egui::StrokeKind::Inside,
        );
        return;
    }
    let pct = (mode.percentage.max(1) as f32 / 100.0).min(1.0);
    match mode.shape {
        CursorShape::Block => {
            painter.rect_filled(full, 0.0, fill);
            if at == target && !cell.text.trim().is_empty() {
                painter.text(
                    full.left_center() + vec2(0.0, text_dy - (row_h - font_h) / 2.0 + 0.0),
                    Align2::LEFT_CENTER,
                    &cell.text,
                    font.clone(),
                    text_color,
                );
            }
        }
        CursorShape::Vertical => {
            let w = (cell_w * pct).max(1.5);
            painter.rect_filled(Rect::from_min_size(at, vec2(w, row_h)), 0.0, fill);
        }
        CursorShape::Horizontal => {
            let h = (row_h * pct).max(1.5);
            painter.rect_filled(
                Rect::from_min_size(at + vec2(0.0, row_h - h), vec2(width, h)),
                0.0,
                fill,
            );
        }
    }
}

/// Where the cursor is, gliding from `from` to `to` since `since`, eased out.
fn glide(from: Pos2, to: Pos2, since: f64, now: f64, length: f64) -> Pos2 {
    let t = ((now - since) / length).clamp(0.0, 1.0) as f32;
    let e = 1.0 - (1.0 - t).powi(3);
    from.lerp(to, e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    #[test]
    fn keys_get_neovim_names() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CTRL;
        assert_eq!(
            key_notation(Key::Escape, none, false).as_deref(),
            Some("<Esc>")
        );
        assert_eq!(key_notation(Key::A, none, false), None, "comes as text");
        assert_eq!(key_notation(Key::W, ctrl, false).as_deref(), Some("<C-w>"));
        assert_eq!(
            key_notation(Key::Tab, Modifiers::SHIFT, false).as_deref(),
            Some("<S-Tab>")
        );
        assert_eq!(key_notation(Key::F5, none, false).as_deref(), Some("<F5>"));
        assert_eq!(
            key_notation(Key::Space, ctrl, false).as_deref(),
            Some("<C-Space>")
        );
        assert_eq!(
            key_notation(Key::Backslash, ctrl, false).as_deref(),
            Some("<C-Bslash>")
        );
        assert_eq!(
            key_notation(Key::Num6, ctrl, false).as_deref(),
            Some("<C-6>")
        );
        assert_eq!(
            key_notation(Key::X, Modifiers::ALT, false).as_deref(),
            Some("<M-x>")
        );
        assert_eq!(
            key_notation(Key::X, Modifiers::ALT, true),
            None,
            "Option makes text on macOS"
        );
        let cmd = Modifiers {
            mac_cmd: true,
            command: true,
            ..Default::default()
        };
        assert_eq!(key_notation(Key::S, cmd, true).as_deref(), Some("<D-s>"));
        assert_eq!(
            key_notation(Key::ArrowLeft, Modifiers::CTRL | Modifiers::SHIFT, false).as_deref(),
            Some("<C-S-Left>")
        );
        assert_eq!(escape("a<b"), "a<lt>b");
    }

    #[test]
    fn fonts_are_found_by_family() {
        let fonts: Vec<(String, PathBuf)> = [
            "JetBrainsMonoNerdFont-Bold",
            "JetBrainsMonoNerdFontMono-Regular",
            "JetBrainsMonoNerdFont-Regular",
            "JetBrainsMonoNerdFont-Italic",
            "Hack-Regular",
            "FiraCode-Retina",
        ]
        .iter()
        .map(|n| (simplify(n), PathBuf::from(format!("{n}.ttf"))))
        .collect();
        assert_eq!(
            pick_font("JetBrainsMono Nerd Font", &fonts),
            Some(Path::new("JetBrainsMonoNerdFont-Regular.ttf"))
        );
        assert_eq!(
            pick_font("Hack", &fonts),
            Some(Path::new("Hack-Regular.ttf"))
        );
        assert_eq!(
            pick_font("Fira Code", &fonts),
            Some(Path::new("FiraCode-Retina.ttf"))
        );
        assert_eq!(pick_font("Iosevka", &fonts), None);
        assert_eq!(pick_font("", &fonts), None);
    }
}
