//! The hex viewer: a binary file, instead of being refused, is shown byte
//! by byte — the offset, sixteen bytes in hex, the same as text — and read
//! from the disk as it is scrolled, so a file of any size opens at once.
//! A click on a byte shows what it means as numbers of every width; the
//! viewer goes to an offset and finds bytes or text.

use egui::{Color32, FontId, Key, Modifiers, RichText, Sense, TextEdit, pos2, vec2};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::Host;
use vyron_panel::look::{Palette, mix};
use vyron_panel::modal;
use vyron_panel::task::{Ended, Task};
use vyron_panel::tool::Tool;

/// Bytes on a row.
pub const WIDTH: u64 = 16;

/// The height of a row.
const ROW: f32 = 20.0;

/// The bytes read at once around what is shown.
const PAGE: u64 = 64 * 1024;

/// Reads `len` bytes at `offset`, fewer at the end of the file.
pub fn read_at(path: &Path, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut out = Vec::with_capacity(len as usize);
    file.take(len).read_to_end(&mut out)?;
    Ok(out)
}

/// What a search looks for: `DE AD be ef` or `0xDEADBEEF` are bytes,
/// anything else is text.
pub fn needle(query: &str) -> Option<Vec<u8>> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    let body = q.strip_prefix("0x").unwrap_or(q);
    let hex: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let hexish = !hex.is_empty()
        && hex.len().is_multiple_of(2)
        && hex.chars().all(|c| c.is_ascii_hexdigit());
    // Lower case letters alone are a word, unless spaced or marked.
    let marked = q.starts_with("0x")
        || q.contains(char::is_whitespace)
        || !q.chars().any(|c| c.is_ascii_lowercase());
    let is_hex = hexish && marked;
    if is_hex {
        return (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
            .collect();
    }
    Some(q.as_bytes().to_vec())
}

/// Where `needle` is first found in the file at or after `from`, read a
/// piece at a time; around to the start when it is not found after.
pub fn find(path: &Path, needle: &[u8], from: u64) -> std::io::Result<Option<u64>> {
    let size = std::fs::metadata(path)?.len();
    let chunk = 1024 * 1024;
    let overlap = needle.len().saturating_sub(1) as u64;
    for (start, end) in [(from, size), (0, from.min(size) + overlap)] {
        let mut at = start;
        while at < end.min(size) {
            let bytes = read_at(path, at, (chunk + overlap).min(size - at))?;
            if let Some(k) = bytes.windows(needle.len()).position(|w| w == needle) {
                return Ok(Some(at + k as u64));
            }
            at += chunk;
        }
    }
    Ok(None)
}

/// A number written as the user typed it: `0x1F0`, `1f0h` or `496`.
pub fn parse_offset(text: &str) -> Option<u64> {
    let t = text.trim().to_ascii_lowercase().replace('_', "");
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_suffix('h')) {
        return u64::from_str_radix(h, 16).ok();
    }
    t.parse().ok()
}

/// What the bytes at a place mean, as `(name, value)`.
pub fn inspect(bytes: &[u8], t: &Strings) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(&b) = bytes.first() else {
        return out;
    };
    out.push((t.hex_binary.to_owned(), format!("{b:08b}")));
    out.push(("u8".into(), b.to_string()));
    out.push(("i8".into(), (b as i8).to_string()));
    macro_rules! both {
        ($n:literal, $t:ty, $len:literal) => {
            both!($n, $t, $len, |v: $t| v.to_string())
        };
        ($n:literal, $t:ty, $len:literal, $show:expr) => {
            if let Some(chunk) = bytes.get(..$len) {
                let a: [u8; $len] = chunk.try_into().unwrap_or([0; $len]);
                out.push((concat!($n, " LE").to_owned(), $show(<$t>::from_le_bytes(a))));
                out.push((concat!($n, " BE").to_owned(), $show(<$t>::from_be_bytes(a))));
            }
        };
    }
    both!("u16", u16, 2);
    both!("i16", i16, 2);
    both!("u32", u32, 4);
    both!("i32", i32, 4);
    both!("u64", u64, 8);
    both!("i64", i64, 8);
    both!("f32", f32, 4, |v: f32| float(v as f64));
    both!("f64", f64, 8, float);
    let text = match std::str::from_utf8(&bytes[..bytes.len().min(4)]) {
        Ok(s) => s.chars().next(),
        Err(e) if e.valid_up_to() > 0 => std::str::from_utf8(&bytes[..e.valid_up_to()])
            .ok()
            .and_then(|s| s.chars().next()),
        Err(_) => None,
    };
    if let Some(c) = text {
        let shown = if c.is_control() {
            format!("U+{:04X}", c as u32)
        } else {
            format!("{c}  U+{:04X}", c as u32)
        };
        out.push(("UTF-8".into(), shown));
    }
    out
}

/// A float, in scientific notation when it is very small or very large.
pub fn float(v: f64) -> String {
    let a = v.abs();
    if v == 0.0 || !v.is_finite() || (1e-4..1e15).contains(&a) {
        v.to_string()
    } else {
        format!("{v:e}")
    }
}

/// The hex window.
#[derive(Default)]
pub struct HexState {
    /// The file shown.
    pub path: Option<PathBuf>,
    /// Its size.
    pub size: u64,
    /// The bytes read: where they start, and them.
    page: (u64, Vec<u8>),
    /// The byte chosen.
    pub selected: Option<u64>,
    /// The offset typed.
    pub goto: String,
    /// What is searched.
    pub query: String,
    searching: Option<Task<std::io::Result<Option<u64>>>>,
    /// What the last search found, in words.
    pub note: Option<String>,
    /// The row to scroll to.
    scroll_to: Option<u64>,
    /// Why the file cannot be read.
    pub error: Option<String>,
}

impl HexState {
    /// Whether a file is shown.
    pub fn is_open(&self) -> bool {
        self.path.is_some()
    }

    /// Shows a file byte by byte.
    pub fn open(&mut self, path: PathBuf) {
        let size = std::fs::metadata(&path).map(|m| m.len());
        *self = HexState {
            size: *size.as_ref().unwrap_or(&0),
            error: size.err().map(|e| e.to_string()),
            path: Some(path),
            ..Default::default()
        };
    }

    /// The file was written: its bytes are read again, where the person is
    /// in them.
    pub fn read_again(&mut self) {
        let Some(Ok(about)) = self.path.as_deref().map(std::fs::metadata) else {
            return;
        };
        self.size = about.len();
        self.page = Default::default();
        self.error = None;
        // What was found may be elsewhere.
        if !self.searching() {
            self.note = None;
        }
        let last = self.size.checked_sub(1);
        self.selected = self.selected.and_then(|at| Some(at.min(last?)));
    }

    /// Whether a search runs.
    pub fn searching(&self) -> bool {
        self.searching.is_some()
    }

    /// The bytes from `offset`, read from the disk when they are not.
    pub fn bytes(&mut self, offset: u64, len: u64) -> &[u8] {
        let (start, data) = &self.page;
        let end = *start + data.len() as u64;
        // Inside what was read, or at the end of the file, which was read.
        if !(offset >= *start && (offset + len <= end || end == self.size)) {
            let from = offset.saturating_sub(PAGE / 4) / WIDTH * WIDTH;
            let read = self
                .path
                .as_deref()
                .map(|p| read_at(p, from, PAGE.max(len)))
                .unwrap_or_else(|| Ok(Vec::new()));
            match read {
                Ok(data) => self.page = (from, data),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        let (start, data) = &self.page;
        let a = (offset.saturating_sub(*start) as usize).min(data.len());
        let b = (a + len as usize).min(data.len());
        &data[a..b]
    }

    /// Chooses a byte and scrolls to it.
    pub fn select(&mut self, offset: u64) {
        if self.size == 0 {
            return;
        }
        let offset = offset.min(self.size - 1);
        self.selected = Some(offset);
        self.scroll_to = Some(offset / WIDTH);
    }
}

impl HexState {
    /// Opens the file being edited in the hex viewer.
    fn show_hex(&mut self, host: &mut dyn Host) {
        match host.active_path() {
            Some(path) => self.open(path),
            None => {
                let t = host.strings();
                host.say(vyron_core::log::Level::Info, t.cmp_never_saved.to_owned());
            }
        }
    }

    /// Looks for what was typed, after the byte chosen.
    pub fn hex_find(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        let (Some(path), Some(needle)) = (self.path.clone(), needle(&self.query)) else {
            return;
        };
        let from = self.selected.map_or(0, |s| s + 1);
        self.searching = Some(Task::spawn("vyron-hex-find", &host.repaint(), move |_| {
            find(&path, &needle, from)
        }));
        self.note = Some(t.hex_searching.to_owned());
    }

    fn take_found(&mut self, host: &mut dyn Host, ctx: &egui::Context) {
        let Some(job) = &mut self.searching else {
            return;
        };
        let t = host.strings();
        match job.poll() {
            None => {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
            }
            Some(Ended::Lost) => {
                self.searching = None;
                self.note = Some(fill(t.task_lost, &[&t.hex_title]));
            }
            Some(Ended::Done(result)) => {
                self.searching = None;
                match result {
                    Ok(Some(at)) => {
                        self.select(at);
                        self.note = Some(fill(t.hex_found, &[&format!("0x{at:X}")]));
                    }
                    Ok(None) => self.note = Some(t.hex_not_found.to_owned()),
                    Err(e) => self.note = Some(e.to_string()),
                }
            }
        }
    }
}

impl Tool for HexState {
    fn is_open(&self) -> bool {
        self.path.is_some()
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_hex(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        // A file is shown, wherever it is.
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

/// The color of a byte: nothing, letters, spaces, the rest.
fn tint(b: u8, colors: &Palette) -> Color32 {
    match b {
        0 => mix(colors.text_muted, colors.background, 0.45),
        b if b.is_ascii_graphic() => colors.text,
        b if b.is_ascii_whitespace() => colors.success,
        b if b.is_ascii() => colors.warning,
        _ => colors.info,
    }
}

/// The window of the hex viewer.
fn window(
    me: &mut HexState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.is_open() {
        return false;
    }
    let mut closed = false;
    me.take_found(host, ctx);
    let name = me
        .path
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let size = me.size;
    let subtitle = format!("{name}  ·  {}", fill(t.hex_bytes, &[&size.to_string()]));
    let mut find = false;
    // The arrows move the byte chosen, when no field has the keyboard.
    if !ctx.egui_wants_keyboard_input()
        && let Some(sel) = me.selected
    {
        let moved = ctx.input_mut(|i| {
            let mut to = sel as i64;
            for (key, by) in [
                (Key::ArrowLeft, -1),
                (Key::ArrowRight, 1),
                (Key::ArrowUp, -(WIDTH as i64)),
                (Key::ArrowDown, WIDTH as i64),
                (Key::PageUp, -(WIDTH as i64) * 32),
                (Key::PageDown, WIDTH as i64 * 32),
            ] {
                if i.consume_key(Modifiers::NONE, key) {
                    to += by;
                }
            }
            (to != sel as i64).then_some(to.clamp(0, size.saturating_sub(1) as i64) as u64)
        });
        if let Some(to) = moved {
            me.select(to);
        }
    }
    let s = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-hex",
        t,
        colors,
        (vyron_panel::icons::CODE, t.hex_title, &subtitle),
        (1180.0, 820.0),
        None,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t.hex_goto).color(colors.text_muted));
                let r = ui.add(
                    TextEdit::singleline(&mut s.goto)
                        .hint_text("0x1F0")
                        .desired_width(110.0)
                        .font(FontId::monospace(13.0)),
                );
                if r.lost_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && let Some(at) = parse_offset(&s.goto)
                {
                    s.select(at);
                }
                ui.add_space(12.0);
                ui.label(RichText::new(t.hex_find).color(colors.text_muted));
                let r = ui.add(
                    TextEdit::singleline(&mut s.query)
                        .hint_text(t.hex_find_hint)
                        .desired_width(240.0)
                        .font(FontId::monospace(13.0)),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    find = true;
                }
                if ui
                    .add_enabled(
                        !s.searching() && needle(&s.query).is_some(),
                        egui::Button::new(t.hex_find_next),
                    )
                    .clicked()
                {
                    find = true;
                }
                if let Some(note) = &s.note {
                    ui.label(RichText::new(note).size(12.0).color(colors.text_muted));
                }
            });
            ui.add_space(6.0);
            if let Some(e) = &s.error {
                ui.label(RichText::new(e).color(colors.error));
                return;
            }
            let rows = size.div_ceil(WIDTH) as usize;
            let font = FontId::monospace(13.0);
            let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
            ui.horizontal_top(|ui| {
                // The bytes.
                let width = (ui.available_width() - 300.0).max(400.0);
                ui.allocate_ui_with_layout(
                    vec2(width, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let mut area = egui::ScrollArea::vertical()
                            .id_salt("vyron-hex-rows")
                            .auto_shrink(false);
                        if let Some(row) = s.scroll_to.take() {
                            let spacing = ui.spacing().item_spacing.y;
                            let top = row as f32 * (ROW + spacing);
                            area = area.vertical_scroll_offset((top - 200.0).max(0.0));
                        }
                        area.show_rows(ui, ROW, rows, |ui, range| {
                            for row in range {
                                let offset = row as u64 * WIDTH;
                                let bytes = s.bytes(offset, WIDTH).to_vec();
                                let (rect, r) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), ROW),
                                    Sense::click(),
                                );
                                r.widget_info(|| {
                                    let hex: Vec<String> =
                                        bytes.iter().map(|b| format!("{b:02X}")).collect();
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Row,
                                        true,
                                        format!("{offset:08X}  {}", hex.join(" ")),
                                    )
                                });
                                let painter = ui.painter_at(rect);
                                if row % 2 == 1 {
                                    painter.rect_filled(
                                        rect,
                                        0.0,
                                        mix(colors.surface, colors.text, 0.025),
                                    );
                                }
                                let y = rect.center().y;
                                painter.text(
                                    pos2(rect.left() + 6.0, y),
                                    egui::Align2::LEFT_CENTER,
                                    format!("{offset:08X}"),
                                    font.clone(),
                                    colors.text_muted,
                                );
                                let hex_x = rect.left() + 6.0 + char_w * 10.0;
                                let text_x = hex_x + char_w * (WIDTH as f32 * 3.0 + 2.0);
                                let cell = |k: usize| {
                                    hex_x
                                        + char_w * (k as f32 * 3.0 + if k >= 8 { 1.0 } else { 0.0 })
                                };
                                for (k, &b) in bytes.iter().enumerate() {
                                    let at = offset + k as u64;
                                    let x = cell(k);
                                    let chosen = s.selected == Some(at);
                                    if chosen {
                                        for r in [
                                            egui::Rect::from_min_size(
                                                pos2(x - 2.0, rect.top() + 1.0),
                                                vec2(char_w * 2.0 + 4.0, ROW - 2.0),
                                            ),
                                            egui::Rect::from_min_size(
                                                pos2(text_x + char_w * k as f32, rect.top() + 1.0),
                                                vec2(char_w, ROW - 2.0),
                                            ),
                                        ] {
                                            painter.rect_filled(
                                                r,
                                                3.0,
                                                mix(colors.surface, colors.accent, 0.45),
                                            );
                                        }
                                    }
                                    let color = if chosen { colors.text } else { tint(b, colors) };
                                    painter.text(
                                        pos2(x, y),
                                        egui::Align2::LEFT_CENTER,
                                        format!("{b:02X}"),
                                        font.clone(),
                                        color,
                                    );
                                    let c = if b.is_ascii_graphic() || b == b' ' {
                                        b as char
                                    } else {
                                        '·'
                                    };
                                    painter.text(
                                        pos2(text_x + char_w * k as f32, y),
                                        egui::Align2::LEFT_CENTER,
                                        c,
                                        font.clone(),
                                        color,
                                    );
                                }
                                if r.clicked()
                                    && let Some(p) = r.interact_pointer_pos()
                                {
                                    let k = if p.x >= text_x {
                                        ((p.x - text_x) / char_w) as usize
                                    } else {
                                        (0..bytes.len())
                                            .rev()
                                            .find(|&k| p.x >= cell(k) - 2.0)
                                            .unwrap_or(0)
                                    };
                                    if k < bytes.len() {
                                        s.selected = Some(offset + k as u64);
                                    }
                                }
                            }
                        });
                    },
                );
                ui.separator();
                // What the byte chosen means.
                ui.vertical(|ui| {
                    ui.set_width(270.0);
                    ui.label(RichText::new(t.hex_inspector).strong().color(colors.text));
                    ui.add_space(4.0);
                    let Some(at) = s.selected else {
                        ui.label(
                            RichText::new(t.hex_inspector_help)
                                .size(12.0)
                                .color(colors.text_muted),
                        );
                        return;
                    };
                    let bytes = s.bytes(at, 8).to_vec();
                    egui::Grid::new("vyron-hex-inspector")
                        .num_columns(2)
                        .spacing(vec2(12.0, 4.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new(t.hex_offset).color(colors.text_muted));
                            ui.label(
                                RichText::new(format!("0x{at:X}  ({at})"))
                                    .monospace()
                                    .color(colors.text),
                            );
                            ui.end_row();
                            for (name, value) in inspect(&bytes, t) {
                                ui.label(RichText::new(name).color(colors.text_muted));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(value).monospace().color(colors.text),
                                    )
                                    .truncate(),
                                );
                                ui.end_row();
                            }
                        });
                });
            });
        },
    );
    if find {
        me.hex_find(host);
    }
    if header.close {
        *me = HexState::default();
        closed = true;
    }
    closed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    #[test]
    fn a_search_is_bytes_or_text() {
        assert_eq!(needle("DE AD be ef"), Some(vec![0xDE, 0xAD, 0xBE, 0xEF]));
        assert_eq!(needle("0x0a0B"), Some(vec![0x0A, 0x0B]));
        assert_eq!(needle("CAFE"), Some(vec![0xCA, 0xFE]));
        assert_eq!(needle("cafe"), Some(b"cafe".to_vec()));
        assert_eq!(needle("PNG"), Some(b"PNG".to_vec()));
        assert_eq!(needle("  "), None);
    }

    #[test]
    fn offsets_are_read_in_hex_or_decimal() {
        assert_eq!(parse_offset("0x1F0"), Some(0x1F0));
        assert_eq!(parse_offset("1f0h"), Some(0x1F0));
        assert_eq!(parse_offset("496"), Some(496));
        assert_eq!(parse_offset("1_000"), Some(1000));
        assert_eq!(parse_offset("x"), None);
    }

    #[test]
    fn bytes_are_read_as_numbers_of_every_width() {
        let t = vyron_core::Locale::En.strings();
        let found = inspect(&[0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], t);
        let get = |n: &str| found.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        assert_eq!(get("u8").as_deref(), Some("1"));
        assert_eq!(get("u16 LE").as_deref(), Some("513"));
        assert_eq!(get("u16 BE").as_deref(), Some("258"));
        assert_eq!(get("u32 LE").as_deref(), Some("513"));
        let found = inspect(&[0xE2, 0x82, 0xAC], t);
        let euro = found.iter().find(|(k, _)| k == "UTF-8").unwrap();
        assert_eq!(euro.1, "€  U+20AC");
        assert_eq!(
            inspect(&[0xFF], t)
                .iter()
                .find(|(k, _)| k == "i8")
                .unwrap()
                .1,
            "-1"
        );
    }

    #[test]
    fn a_file_is_searched_a_piece_at_a_time() {
        let dir = std::env::temp_dir().join(format!("vyron-hex-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.bin");
        let mut data = vec![0u8; 3 * 1024 * 1024];
        data[1024 * 1024 - 1..1024 * 1024 + 3].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        data[10..14].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        std::fs::write(&path, &data).unwrap();
        let n = [0xDE, 0xAD, 0xBE, 0xEF];
        // Across the end of a piece.
        assert_eq!(find(&path, &n, 11).unwrap(), Some(1024 * 1024 - 1));
        // Around to the start.
        assert_eq!(find(&path, &n, 2 * 1024 * 1024).unwrap(), Some(10));
        assert_eq!(find(&path, &[1, 2, 3], 0).unwrap(), None);
        assert_eq!(read_at(&path, 10, 4).unwrap(), n);
        assert_eq!(read_at(&path, data.len() as u64 - 2, 10).unwrap().len(), 2);
        let mut s = HexState {
            path: Some(path.clone()),
            size: data.len() as u64,
            ..Default::default()
        };
        assert_eq!(s.bytes(10, 4), n);
        assert_eq!(s.bytes(1024 * 1024 + 1, 2), [0xBE, 0xEF]);
        assert_eq!(s.bytes(data.len() as u64 - 3, 16).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_binary_file_is_read_byte_by_byte_and_searched() {
        let folder = Folder::with(&[]);
        let path = folder.0.join("save.bin");
        let mut data = vec![0u8; 4096];
        data[..10].copy_from_slice(b"VYRON\0\xDE\xAD\xBE\xEF");
        data[0x800..0x804].copy_from_slice(b"Nora");
        std::fs::write(&path, &data).unwrap();
        let mut host = Fake::on(&folder.0);
        host.active = Some(path);
        let mut stage = Stage::<HexState>::open(host);
        stage.assert_shows(&["save.bin  ·  4096 bytes", "Click a byte"]);
        // The first row: its offset, then each byte in hex and as text.
        let texts = stage.texts();
        let row = texts.iter().position(|t| t == "00000000").unwrap();
        assert_eq!(
            texts[row + 1..row + 15],
            [
                "56", "V", "59", "Y", "52", "R", "4F", "O", "4E", "N", "00", "·", "DE", "·"
            ]
        );
        assert!(texts.iter().any(|t| t == "00000010"));

        // What a byte and those after it mean.
        stage.click("DE");
        stage.assert_shows(&["0x6  (6)", "11011110", "222", "-34", "44510", "3735928559"]);
        stage.assert_hides(&["Click a byte"]);

        // Found far below: the bytes scroll to it.
        stage.assert_hides(&["00000800"]);
        stage.write("DE AD BE EF or text", "Nora");
        stage.click("Next");
        stage.wait(|p| !p.view.searching());
        stage.assert_shows(&["Found at 0x800", "0x800  (2048)", "00000800", "N  U+004E"]);
        stage.write("Nora", "Paul");
        stage.click("Next");
        stage.wait(|p| !p.view.searching());
        stage.assert_shows(&["Not found in the file.", "0x800  (2048)"]);

        // To an offset, then along with the arrows.
        stage.write("0x1F0", "0x1F0");
        stage.key(Key::Enter, Modifiers::NONE);
        stage.assert_shows(&["0x1F0  (496)", "000001F0"]);
        stage.key(Key::ArrowRight, Modifiers::NONE);
        stage.key(Key::ArrowDown, Modifiers::NONE);
        stage.assert_shows(&["0x201  (513)"]);
    }
}
