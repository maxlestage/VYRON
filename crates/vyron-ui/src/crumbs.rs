//! The folders of the breadcrumbs, one click away: a click on a part of
//! the path lists its folder, to go down into another folder or open a
//! file next to the one shown.

use std::path::{Path, PathBuf};

use egui::{
    Align2, Color32, CursorIcon, FontId, Frame, Id, Margin, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, vec2,
};
use vyron_core::Language;
use vyron_core::paths::readable;
use vyron_filesystem::Exclude;

use crate::icons;
use crate::look::{Palette, icon, mix};
use crate::workbench::Workbench;

/// The most names listed.
const MOST: usize = 2000;

/// A name in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// A folder (shown first), or a file.
    pub is_dir: bool,
}

/// The list open under the breadcrumbs.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    /// The folder listed.
    pub folder: PathBuf,
    /// Higher than this, the list does not go (the project).
    pub top: Option<PathBuf>,
    /// The name to light: the part clicked.
    pub current: Option<String>,
    /// What the folder holds.
    pub entries: Vec<Entry>,
    /// Where it opens, under the part clicked.
    pub at: Pos2,
    /// The frame it opened in: that click does not close it.
    pub opened: u64,
}

/// What a folder holds, without the names the explorer hides: folders
/// first, then files, each in the order of people (`file2` before
/// `file10`).
pub fn list(folder: &Path, exclude: &Exclude) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = read
        .flatten()
        .take(MOST)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if exclude.matches(&name) {
                return None;
            }
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir())
                || (e.file_type().is_ok_and(|t| t.is_symlink()) && e.path().is_dir());
            Some(Entry { name, is_dir })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| vyron_editor::buffer::natural_order(&a.name, &b.name))
    });
    entries
}

impl Workbench {
    /// Opens the list of a folder under a part of the breadcrumbs; the
    /// same part again closes it.
    pub fn crumb_open(&mut self, folder: PathBuf, current: Option<String>, at: Pos2, frame: u64) {
        if self
            .navigation
            .crumb_menu
            .as_ref()
            .is_some_and(|m| m.folder == folder)
        {
            self.navigation.crumb_menu = None;
            return;
        }
        let top = self
            .explorer
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())
            .filter(|root| folder.starts_with(root));
        let entries = list(&folder, &self.explorer.exclude);
        self.navigation.crumb_menu = Some(Menu {
            folder,
            top,
            current,
            entries,
            at,
            opened: frame,
        });
    }

    /// Goes into a folder of the list, or up to the one above.
    pub fn crumb_go(&mut self, folder: PathBuf) {
        let entries = list(&folder, &self.explorer.exclude);
        if let Some(menu) = &mut self.navigation.crumb_menu {
            menu.current = None;
            menu.folder = folder;
            menu.entries = entries;
        }
    }
}

/// What a click in the list asks for.
enum Pick {
    Up,
    Into(String),
    Open(String),
}

/// Draws the list, when it is open.
pub fn show(wb: &mut Workbench, ctx: &egui::Context, colors: &Palette) {
    let Some(menu) = wb.navigation.crumb_menu.clone() else {
        return;
    };
    let t = wb.strings();
    let mut pick = None;
    let can_go_up =
        menu.folder.parent().is_some() && menu.top.as_ref().is_none_or(|top| menu.folder != *top);
    let r = egui::Area::new(Id::unique("vyron-crumb-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(menu.at)
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, colors.border))
                .corner_radius(10)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_width(240.0);
                    ui.set_max_width(360.0);
                    let name = menu
                        .folder
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| readable(&menu.folder));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::FOLDER_OPENED)
                                .font(icon(13.0))
                                .color(colors.text_muted),
                        );
                        ui.label(RichText::new(name).strong().size(12.5));
                    });
                    ui.add_space(2.0);
                    ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        if can_go_up
                            && row(
                                ui,
                                colors,
                                icons::CHEVRON_UP,
                                colors.text_muted,
                                "..",
                                false,
                                t.crumb_up,
                            )
                            .clicked()
                        {
                            pick = Some(Pick::Up);
                        }
                        if menu.entries.is_empty() {
                            ui.weak(t.crumb_empty);
                        }
                        for e in &menu.entries {
                            let lit = menu.current.as_deref() == Some(e.name.as_str());
                            let r = if e.is_dir {
                                row(ui, colors, icons::FOLDER, colors.accent, &e.name, lit, "")
                            } else {
                                let language = Language::from_path(Path::new(&e.name));
                                let tint = crate::view::language_color(language, colors);
                                badge_row(
                                    ui,
                                    colors,
                                    crate::view::badge(language),
                                    tint,
                                    &e.name,
                                    lit,
                                )
                            };
                            if r.clicked() {
                                pick = Some(if e.is_dir {
                                    Pick::Into(e.name.clone())
                                } else {
                                    Pick::Open(e.name.clone())
                                });
                            }
                        }
                    });
                });
        });
    let outside = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !r.response.rect.contains(p))
    });
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    match pick {
        Some(Pick::Up) => {
            if let Some(up) = menu.folder.parent() {
                let name = menu
                    .folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                wb.crumb_go(up.to_path_buf());
                if let Some(m) = &mut wb.navigation.crumb_menu {
                    m.current = name;
                }
            }
        }
        Some(Pick::Into(name)) => wb.crumb_go(menu.folder.join(name)),
        Some(Pick::Open(name)) => {
            wb.navigation.crumb_menu = None;
            wb.open_path(menu.folder.join(name));
        }
        None if escape || (outside && ctx.cumulative_frame_nr() != menu.opened) => {
            wb.navigation.crumb_menu = None;
        }
        None => {}
    }
}

/// A line of the list: an icon, a name.
fn row(
    ui: &mut egui::Ui,
    colors: &Palette,
    glyph: &str,
    tint: Color32,
    name: &str,
    lit: bool,
    tip: &str,
) -> egui::Response {
    let (rect, r) = line(ui, colors, name, lit);
    ui.painter().text(
        rect.left_center() + vec2(14.0, 0.0),
        Align2::CENTER_CENTER,
        glyph,
        icon(13.0),
        tint,
    );
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

/// A line of the list for a file: the badge of its language, its name.
fn badge_row(
    ui: &mut egui::Ui,
    colors: &Palette,
    badge: &str,
    tint: Color32,
    name: &str,
    lit: bool,
) -> egui::Response {
    let (rect, r) = line(ui, colors, name, lit);
    let chip = Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(17.0, 13.0));
    let painter = ui.painter();
    painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
    painter.text(
        chip.center() + vec2(0.0, 0.5),
        Align2::CENTER_CENTER,
        badge,
        FontId::monospace(8.0),
        tint,
    );
    r
}

fn line(ui: &mut egui::Ui, colors: &Palette, name: &str, lit: bool) -> (Rect, egui::Response) {
    let width = ui.available_width().max(220.0);
    let (rect, r) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, name));
    let painter = ui.painter();
    if r.hovered() {
        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.08));
    } else if lit {
        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.14));
    }
    painter.text(
        rect.left_center() + vec2(30.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.5),
        if lit {
            colors.text
        } else {
            mix(colors.text_muted, colors.text, 0.5)
        },
    );
    (rect, r.on_hover_cursor(CursorIcon::PointingHand))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_lists_its_folders_first_in_natural_order() {
        let dir = std::env::temp_dir().join(format!("vyron-crumbs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("zeta")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        for f in ["b10.rs", "b2.rs", "A.md"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let names: Vec<(String, bool)> = list(&dir, &Exclude::new(&["target"]))
            .into_iter()
            .map(|e| (e.name, e.is_dir))
            .collect();
        assert_eq!(
            names,
            [
                ("zeta".to_owned(), true),
                ("A.md".to_owned(), false),
                ("b2.rs".to_owned(), false),
                ("b10.rs".to_owned(), false),
            ]
        );
        assert!(list(&dir.join("missing"), &Exclude::new::<&str>(&[])).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
