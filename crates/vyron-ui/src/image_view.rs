//! The image viewer: a picture opened from the explorer, the palette or the
//! File menu is shown in a window instead of being refused as binary. It
//! fits the window, zooms with the wheel around the pointer, moves when
//! dragged, and says the color of the pixel under the pointer — a click
//! copies it. The arrows go to the other pictures of the folder.

use crate::chrome::icon_button;
use crate::look::{Palette, mix};
use crate::modal;
use crate::workbench::Workbench;
use egui::{Color32, Key, Modifiers, Rect, RichText, Sense, TextureHandle, Vec2, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;
use vyron_filesystem::Changes;
use vyron_panel::task::{Ended, Task};

/// The extensions of the pictures VYRON shows.
const EXTENSIONS: [&str; 10] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tga", "qoi", "jfif",
];

/// The zoom, as a factor, between these.
const ZOOM: (f32, f32) = (0.02, 64.0);

/// Whether a file is a picture VYRON shows.
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub use vyron_markdown::picture::{Decoded, decode};

/// The pictures of a folder, by name.
pub fn neighbors(path: &Path) -> Vec<PathBuf> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_image(p))
        .collect();
    found.sort_by_key(|p| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    found
}

/// A color as `#RRGGBB`, or `#RRGGBBAA` when it is not opaque.
pub fn hex(p: [u8; 4]) -> String {
    if p[3] == 255 {
        format!("#{:02X}{:02X}{:02X}", p[0], p[1], p[2])
    } else {
        format!("#{:02X}{:02X}{:02X}{:02X}", p[0], p[1], p[2], p[3])
    }
}

/// What is behind a picture, seen through its transparent pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backdrop {
    /// A checkerboard.
    #[default]
    Checker,
    /// Dark.
    Dark,
    /// Light.
    Light,
}

/// The image window.
#[derive(Default)]
pub struct ImageState {
    /// The picture shown.
    pub path: Option<PathBuf>,
    loading: Option<Task<Result<Decoded, String>>>,
    /// The picture, once read.
    pub image: Option<Decoded>,
    texture: Option<TextureHandle>,
    /// Why it could not be read.
    pub error: Option<String>,
    /// The zoom; none to fit the window.
    pub zoom: Option<f32>,
    /// Where the center of the picture is, from the center of the window.
    pan: Vec2,
    /// What is behind it.
    pub backdrop: Backdrop,
    /// The pixel under the pointer, and its color.
    pub hovered: Option<(u32, u32, [u8; 4])>,
    /// The zoom used in the last frame.
    pub shown_zoom: f32,
    /// The pictures of the folder, and when the folder last changed: read
    /// again only when it changes, not at each frame.
    neighbors: Option<(PathBuf, Option<std::time::SystemTime>, Arc<Vec<PathBuf>>)>,
}

impl ImageState {
    /// The pictures of the folder of `path`, by name; the folder is read
    /// again only when it changed.
    pub(crate) fn neighbors_of(&mut self, path: &Path) -> Arc<Vec<PathBuf>> {
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let changed = std::fs::metadata(&dir).and_then(|m| m.modified()).ok();
        if let Some((d, c, all)) = &self.neighbors
            && *d == dir
            && changed.is_some()
            && *c == changed
        {
            return all.clone();
        }
        let all = Arc::new(neighbors(path));
        self.neighbors = Some((dir, changed, all.clone()));
        all
    }

    /// Whether a picture is being read.
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Whether the window is open.
    pub fn is_open(&self) -> bool {
        self.path.is_some()
    }

    /// Closes it.
    pub(crate) fn close(&mut self) {
        *self = ImageState {
            backdrop: self.backdrop,
            ..Default::default()
        };
    }
}

/// The zoom that fits a picture of `size` in `room`, never above 1.
pub fn fit(size: Vec2, room: Vec2) -> f32 {
    (room.x / size.x).min(room.y / size.y).min(1.0)
}

/// Where the center of a picture goes when it is zoomed from `from` to `to`
/// around `pointer`, so the same pixel stays under it.
pub fn zoom_around(center: egui::Pos2, pointer: egui::Pos2, from: f32, to: f32) -> egui::Pos2 {
    pointer + (center - pointer) * (to / from)
}

impl Workbench {
    /// Shows a picture.
    pub fn image_open(&mut self, path: PathBuf) {
        let loading = self.image_read(&path);
        let backdrop = self.files.image.backdrop;
        let neighbors = self.files.image.neighbors.take();
        self.files.image = ImageState {
            path: Some(path),
            loading: Some(loading),
            backdrop,
            neighbors,
            ..Default::default()
        };
    }

    fn image_read(&self, path: &Path) -> Task<Result<Decoded, String>> {
        let largest = self.files.image_largest;
        let read = path.to_path_buf();
        let t = self.strings();
        Task::spawn("vyron-image", &self.repaint, move |_| {
            decode(&read, largest, t)
        })
    }

    /// The picture shown is read again if it may have changed, where it is
    /// and at its zoom. Gone, it stays in view.
    pub(crate) fn image_follows(&mut self, changes: &Changes) {
        let Some(path) = &self.files.image.path else {
            return;
        };
        let reached = |path: &Path| changes.names(path) || changes.may_reach(path);
        if path.is_file() && (reached(path) || reached(&real(path))) {
            self.files.image.loading = Some(self.image_read(path));
        }
    }

    /// Takes the picture once it is read.
    pub(crate) fn image_poll(&mut self, ctx: &egui::Context) {
        let Some(loading) = &mut self.files.image.loading else {
            return;
        };
        let result = match loading.poll() {
            Some(Ended::Done(result)) => result,
            None => {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
                return;
            }
            // Its reading stopped before the end.
            Some(Ended::Lost) => Err(fill(self.strings().task_lost, &[&self.image_name()])),
        };
        self.files.image.loading = None;
        match result {
            Ok(decoded) => {
                let picture = decoded.texture_image();
                let options = egui::TextureOptions {
                    magnification: egui::TextureFilter::Nearest,
                    minification: egui::TextureFilter::Linear,
                    ..Default::default()
                };
                self.files.image.texture = Some(ctx.load_texture("vyron-image", picture, options));
                self.files.image.image = Some(decoded);
                self.files.image.error = None;
            }
            Err(e) => {
                let t = self.strings();
                let name = self.image_name();
                self.files.image.error = Some(e.clone());
                self.say(Level::Warn, fill(t.img_unreadable, &[&name, &e]));
            }
        }
    }

    fn image_name(&self) -> String {
        self.files
            .image
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Goes to the next picture of the folder, or the one before.
    pub fn image_step(&mut self, forward: bool) {
        let Some(path) = self.files.image.path.clone() else {
            return;
        };
        let all = self.files.image.neighbors_of(&path);
        if all.len() < 2 {
            return;
        }
        let at = all.iter().position(|p| *p == path).unwrap_or(0);
        let next = if forward {
            (at + 1) % all.len()
        } else {
            (at + all.len() - 1) % all.len()
        };
        let next = all[next].clone();
        if !self.online_large_gate(&next) {
            self.image_open(next);
        }
    }
}

/// The window of the image viewer.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    wb.files.image_largest = ctx.input(|i| i.max_texture_side);
    if !wb.files.image.is_open() {
        return;
    }
    wb.image_poll(ctx);
    let name = wb.image_name();
    let path = wb.files.image.path.clone().unwrap_or_default();
    let all = wb.files.image.neighbors_of(&path);
    let at = all.iter().position(|p| *p == path);
    let (left, right) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowLeft),
            i.consume_key(Modifiers::NONE, Key::ArrowRight),
        )
    });
    let mut step = None;
    if left {
        step = Some(false);
    }
    if right {
        step = Some(true);
    }
    let mut copied = None;
    let s = &mut wb.files.image;
    let subtitle = match at {
        Some(k) if all.len() > 1 => format!("{name}  ·  {} / {}", k + 1, all.len()),
        _ => name.clone(),
    };
    let header = modal::show(
        ctx,
        "vyron-image",
        t,
        colors,
        (crate::icons::MEDIA, t.img_title, &subtitle),
        (1200.0, 860.0),
        None,
        |ui| {
            // The bar: what the picture is, then the tools.
            ui.horizontal(|ui| {
                if let Some(d) = &s.image {
                    ui.label(
                        RichText::new(format!("{} × {}", d.width, d.height))
                            .strong()
                            .color(colors.text),
                    );
                    ui.label(
                        RichText::new(format!("{}  ·  {}", d.format, t.size(d.bytes)))
                            .color(colors.text_muted),
                    );
                    ui.label(
                        RichText::new(format!("{:.0} %", s.shown_zoom * 100.0))
                            .monospace()
                            .color(colors.text_muted),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if all.len() > 1 {
                        if icon_button(
                            ui,
                            crate::icons::CHEVRON_RIGHT,
                            t.img_next,
                            26.0,
                            false,
                            colors,
                        )
                        .clicked()
                        {
                            step = Some(true);
                        }
                        if icon_button(
                            ui,
                            crate::icons::CHEVRON_LEFT,
                            t.img_previous,
                            26.0,
                            false,
                            colors,
                        )
                        .clicked()
                        {
                            step = Some(false);
                        }
                        ui.separator();
                    }
                    for (backdrop, label) in [
                        (Backdrop::Light, t.img_light),
                        (Backdrop::Dark, t.img_dark),
                        (Backdrop::Checker, t.img_checker),
                    ] {
                        if ui.selectable_label(s.backdrop == backdrop, label).clicked() {
                            s.backdrop = backdrop;
                        }
                    }
                    ui.separator();
                    if ui
                        .selectable_label(s.zoom == Some(1.0), "1:1")
                        .on_hover_text(t.img_actual)
                        .clicked()
                    {
                        s.zoom = Some(1.0);
                        s.pan = Vec2::ZERO;
                    }
                    if ui
                        .selectable_label(s.zoom.is_none(), t.img_fit)
                        .on_hover_text(t.img_fit_help)
                        .clicked()
                    {
                        s.zoom = None;
                        s.pan = Vec2::ZERO;
                    }
                    if icon_button(
                        ui,
                        crate::icons::ZOOM_IN,
                        t.img_zoom_in,
                        26.0,
                        false,
                        colors,
                    )
                    .clicked()
                    {
                        s.zoom = Some((s.shown_zoom * 1.25).clamp(ZOOM.0, ZOOM.1));
                    }
                    if icon_button(
                        ui,
                        crate::icons::ZOOM_OUT,
                        t.img_zoom_out,
                        26.0,
                        false,
                        colors,
                    )
                    .clicked()
                    {
                        s.zoom = Some((s.shown_zoom / 1.25).clamp(ZOOM.0, ZOOM.1));
                    }
                });
            });
            ui.add_space(6.0);
            // The pixel under the pointer, at the bottom.
            let foot = 26.0;
            let room = ui.available_size() - vec2(0.0, foot);
            let (canvas, r) =
                ui.allocate_exact_size(room.max(vec2(10.0, 10.0)), Sense::click_and_drag());
            let painter = ui.painter_at(canvas);
            painter.rect_filled(canvas, 8.0, mix(colors.background, colors.base, 0.5));
            s.hovered = None;
            if let (Some(d), Some(texture)) = (&s.image, &s.texture) {
                let picture = vec2(d.width as f32, d.height as f32);
                let zoom = s
                    .zoom
                    .unwrap_or_else(|| fit(picture, canvas.size() - vec2(24.0, 24.0)));
                // The wheel and the pinch zoom around the pointer.
                if let Some(pointer) = r.hover_pos() {
                    let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                    let factor = (wheel / 240.0).exp() * pinch;
                    if (factor - 1.0).abs() > 1e-4 {
                        let to = (zoom * factor).clamp(ZOOM.0, ZOOM.1);
                        let center = canvas.center() + s.pan;
                        s.pan = zoom_around(center, pointer, zoom, to) - canvas.center();
                        s.zoom = Some(to);
                    }
                }
                if r.dragged() {
                    s.pan += r.drag_delta();
                    if s.zoom.is_none() {
                        s.zoom = Some(zoom);
                    }
                }
                let zoom = s.zoom.unwrap_or(zoom);
                s.shown_zoom = zoom;
                let rect = Rect::from_center_size(canvas.center() + s.pan, picture * zoom);
                backdrop(&painter, rect.intersect(canvas), s.backdrop, colors);
                painter.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                if let Some(p) = r.hover_pos().filter(|p| rect.contains(*p)) {
                    let at = (p - rect.min) / zoom;
                    let (x, y) = (at.x as u32, at.y as u32);
                    if let Some(color) = d.pixel(x, y) {
                        s.hovered = Some((x, y, color));
                        if r.clicked() {
                            copied = Some(hex(color));
                        }
                        // The pixel, framed, when it is large enough.
                        if zoom >= 8.0 {
                            let cell = Rect::from_min_size(
                                rect.min + vec2(x as f32, y as f32) * zoom,
                                Vec2::splat(zoom),
                            );
                            painter.rect_stroke(
                                cell,
                                0.0,
                                egui::Stroke::new(1.0, colors.accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                }
            } else if let Some(e) = &s.error {
                painter.text(
                    canvas.center(),
                    egui::Align2::CENTER_CENTER,
                    fill(t.img_unreadable, &[&name, e]),
                    egui::FontId::proportional(14.0),
                    colors.error,
                );
            } else {
                painter.text(
                    canvas.center(),
                    egui::Align2::CENTER_CENTER,
                    t.img_loading,
                    egui::FontId::proportional(14.0),
                    colors.text_muted,
                );
            }
            ui.horizontal(|ui| {
                ui.set_height(foot);
                match s.hovered {
                    Some((x, y, color)) => {
                        let (swatch, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        ui.painter().rect_filled(
                            swatch,
                            4.0,
                            Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]),
                        );
                        ui.painter().rect_stroke(
                            swatch,
                            4.0,
                            egui::Stroke::new(1.0, colors.border),
                            egui::StrokeKind::Inside,
                        );
                        ui.label(
                            RichText::new(hex(color))
                                .monospace()
                                .strong()
                                .color(colors.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "rgba({}, {}, {}, {:.2})   x {x}, y {y}",
                                color[0],
                                color[1],
                                color[2],
                                color[3] as f32 / 255.0
                            ))
                            .monospace()
                            .color(colors.text_muted),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(t.img_help)
                                .size(12.0)
                                .color(colors.text_muted),
                        );
                    }
                }
            });
        },
    );
    if let Some(color) = copied {
        ctx.copy_text(color.clone());
        wb.editing.clipboard.push(&color);
        wb.say(Level::Info, fill(t.img_copied, &[&color]));
    }
    if let Some(forward) = step {
        wb.image_step(forward);
    }
    if header.close {
        wb.files.image.close();
        wb.focus_editor = true;
    }
}

/// Paints what is behind the picture, in `area`.
fn backdrop(painter: &egui::Painter, area: Rect, backdrop: Backdrop, colors: &Palette) {
    if !area.is_positive() {
        return;
    }
    match backdrop {
        Backdrop::Dark => {
            painter.rect_filled(area, 0.0, Color32::from_gray(24));
        }
        Backdrop::Light => {
            painter.rect_filled(area, 0.0, Color32::from_gray(245));
        }
        Backdrop::Checker => {
            let (a, b) = (
                mix(colors.surface, Color32::from_gray(128), 0.35),
                mix(colors.surface, Color32::from_gray(128), 0.55),
            );
            painter.rect_filled(area, 0.0, a);
            let cell = 10.0;
            let mut y = area.top();
            let mut row = 0;
            while y < area.bottom() {
                let mut x = area.left() + if row % 2 == 0 { 0.0 } else { cell };
                while x < area.right() {
                    let square = Rect::from_min_size(pos2(x, y), Vec2::splat(cell)).intersect(area);
                    painter.rect_filled(square, 0.0, b);
                    x += cell * 2.0;
                }
                y += cell;
                row += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_known_by_their_extension() {
        assert!(is_image(Path::new("a/logo.PNG")));
        assert!(is_image(Path::new("photo.jpeg")));
        assert!(!is_image(Path::new("icon.svg")));
        assert!(!is_image(Path::new("main.rs")));
    }

    #[test]
    fn colors_are_written_in_hex() {
        assert_eq!(hex([255, 0, 16, 255]), "#FF0010");
        assert_eq!(hex([255, 0, 16, 128]), "#FF001080");
    }

    #[test]
    fn the_pixel_under_the_pointer_stays_there_when_zooming() {
        let center = pos2(100.0, 100.0);
        let pointer = pos2(150.0, 80.0);
        // The pixel under the pointer, at zoom 2.
        let at = (pointer - center) / 2.0;
        let moved = zoom_around(center, pointer, 2.0, 5.0);
        assert!(((pointer - moved) / 5.0 - at).length() < 1e-4);
        assert_eq!(fit(vec2(400.0, 200.0), vec2(200.0, 200.0)), 0.5);
        assert_eq!(fit(vec2(10.0, 10.0), vec2(200.0, 200.0)), 1.0);
    }

    #[test]
    fn a_picture_is_read_with_its_pixels() {
        let dir = std::env::temp_dir().join(format!("vyron-image-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.png");
        let mut picture = image::RgbaImage::new(4, 3);
        picture.put_pixel(2, 1, image::Rgba([10, 20, 30, 255]));
        picture.save(&path).unwrap();
        std::fs::write(dir.join("a.png"), std::fs::read(&path).unwrap()).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let d = decode(&path, 4096, &vyron_core::i18n::EN).unwrap();
        assert_eq!((d.width, d.height), (4, 3));
        assert_eq!(d.format, "PNG");
        assert_eq!(d.pixel(2, 1), Some([10, 20, 30, 255]));
        assert_eq!(d.pixel(4, 0), None);
        // Larger than a texture: shown smaller, read whole.
        let d = decode(&path, 2, &vyron_core::i18n::EN).unwrap();
        assert_eq!(d.texture_image().resolution(), [2, 1]);
        assert_eq!(d.pixel(2, 1), Some([10, 20, 30, 255]));
        let names: Vec<String> = neighbors(&path)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.png", "b.png"]);
        // Read once while the folder stays the same, again when it changes.
        let mut state = ImageState::default();
        let first = state.neighbors_of(&path);
        assert!(Arc::ptr_eq(&first, &state.neighbors_of(&path)));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("c.png"), std::fs::read(&path).unwrap()).unwrap();
        let again = state.neighbors_of(&path);
        assert!(!Arc::ptr_eq(&first, &again));
        assert_eq!(again.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
