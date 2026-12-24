//! What is shown in place of a file that is only online: a page that says so
//! and downloads it. Never an editor, whose empty text could be saved.
//!
//! The same for a large file kept apart (Git LFS): what is here only stands
//! for it.

use super::online::{explain, notice, working, working_until};
use super::*;
use crate::domains::online::Project;
use crate::domains::online::parts::Doing;
use crate::domains::online::words::{Trouble, doing_text};
use vyron_git::online::{Fault, Pointer};

/// How wide the page is: a short text is read more easily.
const WIDTH: f32 = 520.0;

/// What the page asks for.
enum Act {
    /// The file alone.
    Download,
    /// The content of a large file.
    Large,
    /// Its folder, with all it holds.
    Folder(PathBuf),
    Stop,
    SignIn,
    /// The project could not be read: once more.
    Again,
}

/// Where a download is, in a few words.
fn doing(p: &Project, progress: Option<Doing>, t: &'static Strings) -> String {
    doing_text(progress, &p.address, t)
}

/// The page shown, under the tabs.
pub(super) fn page(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if closed_by_key(wb, ui) {
        return;
    }
    let focus = wb.online_page_focus();
    let (Some(page), Some(p)) = (wb.online_page(), wb.online.project()) else {
        return;
    };
    let path = page.file.path.clone();
    let large = page.large.clone();
    let mut act = None;
    ScrollArea::vertical()
        .id_salt("vyron-online-page")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space((ui.available_height() * 0.16).clamp(12.0, 120.0));
            let room = ui.available_width();
            let side = ((room - WIDTH) / 2.0).max(16.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_max_width((room - 2.0 * side).max(120.0));
                    name(ui, p, &path, colors);
                    match &large {
                        Some(pointer) => {
                            large_content(ui, p, &path, pointer, focus, &mut act, t, colors)
                        }
                        None => content(ui, p, &path, focus, &mut act, t, colors),
                    }
                });
            });
        });
    match act {
        Some(Act::Download) => wb.online_download(&path, false),
        Some(Act::Large) => wb.online_download_large(&path),
        Some(Act::Folder(dir)) => wb.online_download(&dir, true),
        Some(Act::Stop) => wb.online_stop_download(),
        Some(Act::Again) => wb.online_retry(),
        Some(Act::SignIn) => wb.online_project_sign_in(),
        None => {}
    }
}

/// Escape gives Neovim back, when nothing else waits for it.
fn closed_by_key(wb: &mut Workbench, ui: &Ui) -> bool {
    if !wb.neovim_running() || wb.app.palette.is_some() {
        return false;
    }
    let free = ui.memory(|m| m.focused().is_none());
    let path = wb.online_page().map(|page| page.file.path.clone());
    let Some(path) = path.filter(|_| free) else {
        return false;
    };
    let escape = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    if escape {
        wb.online_close_page(&path);
    }
    escape
}

/// The file, and where it is in the project.
fn name(ui: &mut Ui, p: &Project, path: &Path, colors: &Palette) {
    ui.label(
        RichText::new(icons::CLOUD)
            .font(icon(34.0))
            .color(colors.text_muted),
    );
    ui.add_space(6.0);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let title = RichText::new(name).font(strong(18.0)).color(colors.text);
    ui.add(egui::Label::new(title).wrap());
    explain(ui, &p.name_in(path), colors);
    ui.add_space(10.0);
}

/// The button that downloads the file.
fn download_button(ui: &mut Ui, focus: bool, t: &'static Strings, colors: &Palette) -> bool {
    let text = RichText::new(t.oa_download).color(colors.accent_text);
    let button = ui.add(egui::Button::new(text).fill(colors.accent));
    if focus {
        button.request_focus();
    }
    button.clicked()
}

/// What is said of a large file kept apart: its size, and what brings it.
#[allow(clippy::too_many_arguments)]
fn large_content(
    ui: &mut Ui,
    p: &Project,
    path: &Path,
    pointer: &Pointer,
    focus: bool,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let text = fill(t.ob_page, &[&t.size(pointer.size())]);
    ui.add(egui::Label::new(RichText::new(text).color(colors.text)).wrap());
    ui.add_space(12.0);
    if pointer.needs_program() {
        let text = t.ob_needs_program;
        notice(ui, icons::INFO, colors.info, text, colors, |_| {});
        return;
    }
    if let Some((progress, stopping)) = p.downloading(path) {
        let text = doing(p, progress, t);
        if working_until(ui, &text, stopping, t.ob_stop, t, colors) {
            *act = Some(Act::Stop);
        }
        return;
    }
    if download_button(ui, focus, t, colors) {
        *act = Some(Act::Large);
    }
    if let Some(trouble) = p.not_downloaded(path) {
        ui.add_space(12.0);
        went_wrong(ui, trouble, p.address.kind(), act, t, colors);
    }
}

fn content(
    ui: &mut Ui,
    p: &Project,
    path: &Path,
    focus: bool,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let kind = p.address.kind();
    if let Some(text) = p.no_list(t) {
        // It is not known whether there is such a file.
        notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
            ui.add_space(6.0);
            if ui.button(t.ol_try_again).clicked() {
                *act = Some(Act::Again);
            }
        });
        return;
    }
    let Some(away) = p.away() else {
        ui.horizontal(|ui| {
            crate::spinner::spinner(ui);
            ui.label(t.loading);
        });
        return;
    };
    ui.add(egui::Label::new(RichText::new(t.oa_page).color(colors.text)).wrap());
    ui.add_space(12.0);
    if let Some((progress, stopping)) = p.downloading(path) {
        if working(ui, &doing(p, progress, t), stopping, t, colors) {
            *act = Some(Act::Stop);
        }
        return;
    }
    // That of a file at the top is the whole project.
    let folder = path.parent().filter(|dir| *dir != away.root());
    ui.horizontal_wrapped(|ui| {
        if download_button(ui, focus, t, colors) {
            *act = Some(Act::Download);
        }
        if let Some(dir) = folder
            && ui.button(t.oa_download_folder).clicked()
        {
            *act = Some(Act::Folder(dir.to_path_buf()));
        }
    });
    if p.ends_undo() {
        ui.add_space(8.0);
        explain(ui, t.oa_ends_undo, colors);
    }
    if let Some(trouble) = p.not_downloaded(path) {
        ui.add_space(12.0);
        went_wrong(ui, trouble, kind, act, t, colors);
    }
}

/// Why it was not downloaded, and what helps.
fn went_wrong(
    ui: &mut Ui,
    trouble: &Trouble,
    kind: vyron_git::online::Kind,
    act: &mut Option<Act>,
    t: &'static Strings,
    colors: &Palette,
) {
    let text = match trouble {
        // It says the same, and where.
        Trouble::Fault(Fault::SignIn) => t.oh_sign_in.to_owned(),
        trouble => trouble.text_at(kind, t),
    };
    notice(ui, icons::WARNING, colors.warning, &text, colors, |ui| {
        if trouble.is_sign_in() {
            ui.add_space(6.0);
            if ui.button(t.oh_sign_in_go).clicked() {
                *act = Some(Act::SignIn);
            }
        }
    });
}

/// In place of the differences of a file whose online version is not on this
/// computer: why, and what brings that version.
pub(crate) fn to_compare(
    wb: &mut Workbench,
    ui: &mut Ui,
    path: &Path,
    t: &'static Strings,
    colors: &Palette,
) {
    ui.add(egui::Label::new(RichText::new(t.oa_why_unseen).color(colors.text)).wrap());
    let Some(p) = wb.online.project() else {
        return;
    };
    ui.add_space(8.0);
    if let Some((progress, stopping)) = p.downloading(path) {
        if working(ui, &doing(p, progress, t), stopping, t, colors) {
            wb.online_stop_download();
        }
        return;
    }
    let mut act = None;
    if ui.button(t.oa_compare).clicked() {
        act = Some(Act::Download);
    }
    if p.ends_undo() {
        ui.add_space(8.0);
        explain(ui, t.oa_ends_undo, colors);
    }
    if let Some(trouble) = p.not_downloaded(path) {
        ui.add_space(12.0);
        went_wrong(ui, trouble, p.address.kind(), &mut act, t, colors);
    }
    let file = p.in_project(path);
    match act {
        Some(Act::Download) => wb.online_compare(&file),
        Some(Act::SignIn) => wb.online_project_sign_in(),
        _ => {}
    }
}

/// The download asked from the explorer, above its files: the page says it
/// for its own.
pub(super) fn downloading(wb: &Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let Some(p) = wb.online.project() else {
        return;
    };
    let Some((order, progress, stopping)) = p.download() else {
        return;
    };
    let on_page = wb.online_page().map(|page| &page.file.path);
    if on_page.is_some_and(|page| order.has(page)) {
        return;
    }
    let text = format!("{} · {}", p.order_name(order), doing(p, progress, t));
    let button = if order.is_large() {
        t.ob_stop
    } else {
        t.cancel
    };
    if working_until(ui, &text, stopping, button, t, colors) {
        wb.online_stop_download();
    }
}

/// What the tab of a page asks for.
pub(super) enum TabAct {
    Show(PathBuf),
    Close(PathBuf),
    Keep(PathBuf),
}

/// The tabs of the pages, after those of the documents: a cloud in place of
/// the badge of the language, until the file is here.
pub(super) fn page_tabs(
    wb: &Workbench,
    ui: &mut Ui,
    height: f32,
    t: &'static Strings,
    colors: &Palette,
) -> Option<TabAct> {
    let pages = wb.online.project().map(Project::pages)?;
    let shown = wb.online_page().map(|page| page.file.path.as_path());
    let mut act = None;
    for page in pages {
        let path = &page.file.path;
        let selected = shown == Some(path.as_path());
        let title = page.title();
        let (font, color) = if selected {
            (strong(13.0), colors.text)
        } else {
            (FontId::proportional(13.0), colors.text_muted)
        };
        let galley = italic_if(ui.painter(), &title, font, color, page.preview);
        let width = galley.size().x + 66.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let r = ui.interact(rect, Id::unique(("vyron-page-tab", path)), Sense::click());
        let label = match page.here {
            true => title.clone(),
            false => format!("{title} · {}", t.oa_only_online),
        };
        r.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, &label));
        let pill = rect.shrink2(vec2(0.0, 6.0));
        let painter = ui.painter();
        if selected {
            painter.rect_filled(pill, 9.0, mix(colors.background, colors.text, 0.06));
        } else if r.hovered() {
            painter.rect_filled(pill, 9.0, mix(colors.background, colors.text, 0.035));
        }
        let glyph = if page.here { icons::FILE } else { icons::CLOUD };
        painter.text(
            pos2(pill.left() + 18.0, pill.center().y),
            Align2::CENTER_CENTER,
            glyph,
            icon(13.0),
            colors.text_muted,
        );
        let at = pos2(pill.left() + 34.0, pill.center().y - galley.size().y / 2.0);
        painter.galley(at, galley, colors.text);
        let cross =
            Rect::from_center_size(pos2(pill.right() - 15.0, pill.center().y), vec2(20.0, 20.0));
        let x = ui.interact(
            cross,
            Id::unique(("vyron-page-tab-close", path)),
            Sense::click(),
        );
        let name = format!("× {title}");
        x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let painter = ui.painter();
        if x.hovered() {
            painter.rect_filled(cross, 6.0, mix(colors.surface_alt, colors.text, 0.1));
        }
        if selected || r.hovered() || x.hovered() {
            painter.text(
                cross.center(),
                Align2::CENTER_CENTER,
                icons::CLOSE,
                FontId::proportional(13.0),
                colors.text_muted,
            );
        }
        if x.clicked() || r.middle_clicked() {
            act = Some(TabAct::Close(path.clone()));
        } else if r.double_clicked() && page.preview {
            act = Some(TabAct::Keep(path.clone()));
        } else if r.clicked() {
            act = Some(TabAct::Show(path.clone()));
        }
        if r.hovered() && !page.here {
            r.on_hover_text(t.oa_only_online);
        }
    }
    act
}
