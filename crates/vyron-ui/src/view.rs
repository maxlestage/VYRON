//! Drawing the workbench: menus, sidebars, tabs, editor, panels, dialogs.

use crate::editor;
use crate::look::{Palette, mix};
use crate::palette::filter;
use crate::workbench::{Answer, BottomView, Confirm, LeftView, RightView, Workbench};
use egui::{
    Align, Align2, Button, Color32, Frame, Id, Key, Layout, Margin, Modifiers, Order, RichText,
    Role, ScrollArea, Stroke, TextEdit, Ui, WidgetInfo, vec2,
};
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{CommandId, Language, Locale, Strings};
use vyron_filesystem::{FileTree, Folder};
use vyron_settings::Settings;

/// The state of the preferences window while it is open.
#[derive(Debug, Clone)]
pub struct Preferences {
    /// The settings as they were when last applied.
    base: Settings,
    /// The settings being edited.
    draft: Settings,
    /// The excluded names, one per line.
    exclude: String,
}

impl Preferences {
    /// The preferences of the user's settings.
    pub fn new(user: &Settings) -> Preferences {
        Preferences {
            base: user.clone(),
            draft: user.clone(),
            exclude: user.files.exclude.join("\n"),
        }
    }
}

/// Draws the whole window.
pub fn draw(wb: &mut Workbench, ui: &mut Ui) {
    let t = wb.strings();
    let colors = wb.colors();
    menu_bar(wb, ui, t, &colors);
    status_bar(wb, ui, t, &colors);
    activity_bar(wb, ui, t, &colors);
    if wb.settings.layout.left_sidebar {
        left_sidebar(wb, ui, t, &colors);
    }
    if wb.settings.layout.right_sidebar {
        right_sidebar(wb, ui, t, &colors);
    }
    if wb.settings.layout.bottom_panel {
        bottom_panel(wb, ui, t, &colors);
    }
    central(wb, ui, t, &colors);
    let ctx = ui.ctx().clone();
    palette(wb, &ctx, t);
    preferences(wb, &ctx, t);
    about(wb, &ctx, t, &colors);
    confirm(wb, &ctx, t);
}

fn panel_frame(colors: &Palette) -> Frame {
    Frame::new()
        .fill(colors.surface)
        .inner_margin(Margin::symmetric(8, 6))
}

/// A menu item for a command.
fn item(ui: &mut Ui, wb: &mut Workbench, t: &Strings, command: CommandId) {
    let mut button = Button::new(t.command(command));
    if let Some(label) = wb.keymap.label(command) {
        button = button.shortcut_text(label.to_owned());
    }
    if ui.add(button).clicked() {
        wb.queue.push(command);
        ui.close();
    }
}

// ── Menus ──────────────────────────────────────────────────────────────

fn menu_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::top("vyron-menu")
        .frame(panel_frame(colors).inner_margin(Margin::symmetric(8, 3)))
        .show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.label(RichText::new("◆").color(colors.accent).strong());
                ui.menu_button(t.menu_file, |ui| {
                    for c in [
                        CommandId::NewFile,
                        CommandId::OpenFile,
                        CommandId::OpenFolder,
                    ] {
                        item(ui, wb, t, c);
                    }
                    let recent = wb.recent_folders().to_vec();
                    ui.menu_button(t.recent_menu, |ui| {
                        if recent.is_empty() {
                            ui.weak(t.welcome_no_recent);
                        }
                        for folder in recent {
                            if ui.button(folder.display().to_string()).clicked() {
                                wb.open_folder(folder);
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    for c in [CommandId::Save, CommandId::SaveAs, CommandId::SaveAll] {
                        item(ui, wb, t, c);
                    }
                    ui.separator();
                    for c in [CommandId::CloseTab, CommandId::CloseFolder] {
                        item(ui, wb, t, c);
                    }
                    ui.separator();
                    for c in [
                        CommandId::OpenSettings,
                        CommandId::OpenSettingsFile,
                        CommandId::ReloadSettings,
                    ] {
                        item(ui, wb, t, c);
                    }
                    ui.separator();
                    item(ui, wb, t, CommandId::Quit);
                });
                ui.menu_button(t.menu_edit, |ui| {
                    for c in [CommandId::Undo, CommandId::Redo] {
                        item(ui, wb, t, c);
                    }
                    ui.separator();
                    item(ui, wb, t, CommandId::SelectAll);
                });
                ui.menu_button(t.menu_view, |ui| {
                    item(ui, wb, t, CommandId::CommandPalette);
                    ui.separator();
                    for c in [
                        CommandId::ShowExplorer,
                        CommandId::ToggleLeftSidebar,
                        CommandId::ToggleRightSidebar,
                        CommandId::ToggleBottomPanel,
                    ] {
                        item(ui, wb, t, c);
                    }
                    ui.separator();
                    for c in [
                        CommandId::ToggleTheme,
                        CommandId::ZoomIn,
                        CommandId::ZoomOut,
                        CommandId::ZoomReset,
                    ] {
                        item(ui, wb, t, c);
                    }
                    ui.separator();
                    for c in [CommandId::NextTab, CommandId::PreviousTab] {
                        item(ui, wb, t, c);
                    }
                });
                ui.menu_button(t.menu_help, |ui| {
                    item(ui, wb, t, CommandId::CommandPalette);
                    item(ui, wb, t, CommandId::About);
                });
            });
        });
}

// ── Status bar ─────────────────────────────────────────────────────────

fn status_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::bottom("vyron-status")
        .exact_size(24.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(mix(colors.surface, colors.accent, 0.12))
                .inner_margin(Margin::symmetric(10, 2)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let folder = wb.tree.as_ref().map(FileTree::name);
                ui.label(
                    RichText::new(format!(
                        "◆ {}",
                        folder.as_deref().unwrap_or(vyron_core::NAME)
                    ))
                    .small()
                    .strong(),
                );
                ui.label(RichText::new(t.no_branch).small().color(colors.text_muted));
                let n = wb.problems.len();
                let problems = RichText::new(format!("⚠ {n}")).small().color(if n > 0 {
                    colors.warning
                } else {
                    colors.text_muted
                });
                if ui
                    .add(Button::new(problems).frame(false))
                    .on_hover_text(t.problems)
                    .clicked()
                {
                    wb.bottom = BottomView::Problems;
                    if !wb.settings.layout.bottom_panel {
                        wb.queue.push(CommandId::ToggleBottomPanel);
                    }
                }
                match &wb.message {
                    Some(m) => {
                        let color = match m.level {
                            Level::Error => colors.error,
                            Level::Warn => colors.warning,
                            _ => colors.text,
                        };
                        ui.label(RichText::new(&m.text).small().color(color));
                    }
                    None => {
                        ui.label(RichText::new(t.ready).small().color(colors.text_muted));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let Some(doc) = wb.active_document() else {
                        return;
                    };
                    let small = |s: String| RichText::new(s).small();
                    ui.label(small(doc.language.name().to_owned()));
                    ui.label(small(doc.line_ending.to_string()));
                    ui.label(small(doc.encoding.to_string()));
                    let indent = doc.buffer.indent;
                    let indent = if indent.insert_spaces {
                        fill(t.spaces, &[&indent.tab_size])
                    } else {
                        fill(t.tab_size_status, &[&indent.tab_size])
                    };
                    ui.label(small(indent));
                    let selected = doc.buffer.selection().range().len();
                    if selected > 0 {
                        ui.label(small(fill(t.selected, &[&selected])));
                    }
                    let (line, col) = doc.buffer.caret_position();
                    ui.label(small(fill(t.line_col, &[&(line + 1), &(col + 1)])));
                });
            });
        });
}

// ── Activity bar and left sidebar ──────────────────────────────────────

fn activity_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::left("vyron-activity")
        .exact_size(46.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(colors.background)
                .inner_margin(Margin::symmetric(5, 8)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let views = [
                (LeftView::Explorer, "🗀", t.explorer),
                (LeftView::Search, "🔍", t.search),
                (LeftView::Git, "\u{E625}", t.git),
                (LeftView::Extensions, "⊞", t.extensions),
                (LeftView::Projects, "☰", t.projects),
            ];
            for (view, icon, name) in views {
                let selected = wb.left == view && wb.settings.layout.left_sidebar;
                let color = if selected {
                    colors.accent
                } else {
                    colors.text_muted
                };
                let r = ui
                    .add(
                        Button::new(RichText::new(icon).size(19.0).color(color))
                            .selected(selected)
                            .min_size(vec2(36.0, 36.0)),
                    )
                    .on_hover_text(name);
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
                if r.clicked() {
                    if selected {
                        wb.queue.push(CommandId::ToggleLeftSidebar);
                    } else {
                        wb.left = view;
                        if !wb.settings.layout.left_sidebar {
                            wb.queue.push(CommandId::ToggleLeftSidebar);
                        }
                    }
                }
            }
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                let r = ui
                    .add(
                        Button::new(RichText::new("⚙").size(19.0).color(colors.text_muted))
                            .min_size(vec2(36.0, 36.0)),
                    )
                    .on_hover_text(t.settings_title);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t.settings_title));
                if r.clicked() {
                    wb.queue.push(CommandId::OpenSettings);
                }
            });
        });
}

fn heading(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.label(
        RichText::new(text.to_uppercase())
            .small()
            .strong()
            .color(colors.text_muted),
    );
}

fn coming(ui: &mut Ui, t: &Strings, phase: usize, colors: &Palette) {
    ui.add_space(6.0);
    Frame::new()
        .fill(colors.surface_alt)
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.label(RichText::new(t.coming(phase)).color(colors.text_muted));
        });
}

fn left_sidebar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::left("vyron-sidebar")
        .resizable(true)
        .default_size(250.0)
        .min_size(170.0)
        .frame(panel_frame(colors))
        .show(ui, |ui| match wb.left {
            LeftView::Explorer => explorer(wb, ui, t, colors),
            LeftView::Search => {
                heading(ui, t.search, colors);
                coming(ui, t, 2, colors);
            }
            LeftView::Git => {
                heading(ui, t.git, colors);
                coming(ui, t, 5, colors);
            }
            LeftView::Extensions => {
                heading(ui, t.extensions, colors);
                coming(ui, t, 7, colors);
            }
            LeftView::Projects => {
                heading(ui, t.projects, colors);
                recent_list(wb, ui, t);
                coming(ui, t, 4, colors);
            }
        });
}

fn recent_list(wb: &mut Workbench, ui: &mut Ui, t: &Strings) {
    let recent = wb.recent_folders().to_vec();
    if recent.is_empty() {
        ui.weak(t.welcome_no_recent);
    }
    for folder in recent {
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let r = ui
            .add(Button::new(name).frame(false))
            .on_hover_text(folder.display().to_string());
        if r.clicked() {
            wb.open_folder(folder);
        }
    }
}

enum TreeAction {
    Toggle(PathBuf),
    Open(PathBuf),
}

fn explorer(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    ui.horizontal(|ui| {
        heading(ui, t.explorer, colors);
        if wb.tree.is_some() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = ui.small_button("⊟").on_hover_text(t.collapse_all);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t.collapse_all));
                if r.clicked()
                    && let Some(tree) = &mut wb.tree
                {
                    tree.collapse_all();
                }
                let refresh = t.command(CommandId::RefreshExplorer);
                let r = ui.small_button("⟳").on_hover_text(refresh);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, refresh));
                if r.clicked() {
                    wb.queue.push(CommandId::RefreshExplorer);
                }
            });
        }
    });
    ui.add_space(4.0);
    let Some(tree) = &wb.tree else {
        ui.label(RichText::new(t.no_folder).color(colors.text_muted));
        ui.add_space(6.0);
        if ui.button(t.command(CommandId::OpenFolder)).clicked() {
            wb.queue.push(CommandId::OpenFolder);
        }
        ui.add_space(10.0);
        heading(ui, t.welcome_recent, colors);
        recent_list(wb, ui, t);
        return;
    };
    ui.label(RichText::new(tree.name()).strong());
    let active = wb.active_document().and_then(|d| d.path.clone());
    let mut actions = Vec::new();
    ScrollArea::vertical()
        .id_salt("vyron-explorer")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let root = tree.root().to_path_buf();
            folder_rows(
                ui,
                tree,
                &root,
                0,
                active.as_deref(),
                t,
                colors,
                &mut actions,
            );
        });
    for action in actions {
        match action {
            TreeAction::Toggle(dir) => wb.toggle_folder(&dir),
            TreeAction::Open(path) => wb.open_path(path),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn folder_rows(
    ui: &mut Ui,
    tree: &FileTree,
    dir: &Path,
    depth: usize,
    active: Option<&Path>,
    t: &Strings,
    colors: &Palette,
    actions: &mut Vec<TreeAction>,
) {
    let indent = 6.0 + depth as f32 * 14.0;
    match tree.folder(dir) {
        None | Some(Folder::Loading) => {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                ui.weak(t.loading);
            });
        }
        Some(Folder::Failed(e)) => {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                ui.colored_label(colors.error, e);
            });
        }
        Some(Folder::Loaded(entries)) if entries.is_empty() && depth == 0 => {
            ui.weak(t.empty_folder);
        }
        Some(Folder::Loaded(entries)) => {
            for entry in entries {
                let open = entry.is_dir && tree.is_open(&entry.path);
                let selected = active == Some(entry.path.as_path());
                let r = ui
                    .horizontal(|ui| {
                        ui.add_space(indent);
                        let text = if entry.is_dir {
                            RichText::new(format!(
                                "{} {}",
                                if open { "▾" } else { "▸" },
                                entry.name
                            ))
                        } else {
                            let language = Language::from_path(&entry.path);
                            let hue = language.hue() / 360.0;
                            let badge: Color32 =
                                egui::ecolor::Hsva::new(hue, 0.6, 0.85, 1.0).into();
                            ui.label(RichText::new("●").small().color(badge));
                            RichText::new(&entry.name)
                        };
                        ui.add(Button::selectable(selected, text))
                    })
                    .inner;
                if r.clicked() {
                    actions.push(if entry.is_dir {
                        TreeAction::Toggle(entry.path.clone())
                    } else {
                        TreeAction::Open(entry.path.clone())
                    });
                }
                if open {
                    folder_rows(ui, tree, &entry.path, depth + 1, active, t, colors, actions);
                }
            }
        }
    }
}

// ── Right sidebar ──────────────────────────────────────────────────────

fn right_sidebar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::right("vyron-right")
        .resizable(true)
        .default_size(280.0)
        .min_size(200.0)
        .frame(panel_frame(colors))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (view, name) in [
                    (RightView::Ai, t.ai),
                    (RightView::Docs, t.docs),
                    (RightView::Inspector, t.inspector),
                    (RightView::Tools, t.tools),
                ] {
                    ui.selectable_value(&mut wb.right, view, name);
                }
            });
            ui.separator();
            match wb.right {
                RightView::Ai => {
                    ui.label(t.ai_privacy);
                    coming(ui, t, 8, colors);
                }
                RightView::Docs => {
                    ui.label(t.docs_text);
                    coming(ui, t, 3, colors);
                }
                RightView::Tools => {
                    ui.label(t.tools_text);
                    coming(ui, t, 4, colors);
                }
                RightView::Inspector => inspector(wb, ui, t, colors),
            }
        });
}

fn inspector(wb: &Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some(doc) = wb.active_document() else {
        ui.label(RichText::new(t.no_document).color(colors.text_muted));
        return;
    };
    // The path: relative to the project, wrapped, so a long path never
    // widens the panel; the whole path on hover.
    let (shown, full) = match &doc.path {
        Some(p) => {
            let full = p.display().to_string();
            let relative = wb
                .tree
                .as_ref()
                .and_then(|t| p.strip_prefix(t.root()).ok())
                .map(|r| r.display().to_string());
            (relative.unwrap_or_else(|| full.clone()), full)
        }
        None => (doc.title(), doc.title()),
    };
    ui.label(RichText::new(t.path).color(colors.text_muted));
    ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap())
        .on_hover_text(full);
    ui.add_space(8.0);
    egui::Grid::new("vyron-inspector")
        .num_columns(2)
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            let row = |ui: &mut Ui, name: &str, value: String| {
                ui.label(RichText::new(name).color(colors.text_muted));
                ui.label(value);
                ui.end_row();
            };
            row(ui, t.size, human_size(doc.buffer.rope().len_bytes() as u64));
            row(ui, t.lines, doc.buffer.rope().len_lines().to_string());
            row(ui, t.encoding, doc.encoding.to_string());
            row(ui, t.line_ending, doc.line_ending.to_string());
            row(ui, t.language, doc.language.name().to_owned());
        });
}

/// A size in bytes, for people.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

// ── Bottom panel ───────────────────────────────────────────────────────

fn bottom_panel(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::bottom("vyron-bottom")
        .resizable(true)
        .default_size(170.0)
        .min_size(90.0)
        .frame(panel_frame(colors))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let problems = format!("{} ({})", t.problems, wb.problems.len());
                for (view, name) in [
                    (BottomView::Terminal, t.terminal.to_owned()),
                    (BottomView::Problems, problems),
                    (BottomView::Debug, t.debug.to_owned()),
                    (BottomView::Output, t.output.to_owned()),
                ] {
                    ui.selectable_value(&mut wb.bottom, view, name);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let hide = t.command(CommandId::ToggleBottomPanel);
                    let r = ui.small_button("×").on_hover_text(hide);
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, hide));
                    if r.clicked() {
                        wb.queue.push(CommandId::ToggleBottomPanel);
                    }
                    if wb.bottom == BottomView::Output && ui.small_button(t.clear).clicked() {
                        wb.log.clear();
                    }
                });
            });
            ui.separator();
            match wb.bottom {
                BottomView::Terminal => coming(ui, t, 4, colors),
                BottomView::Debug => coming(ui, t, 6, colors),
                BottomView::Problems => {
                    if wb.problems.is_empty() {
                        ui.label(RichText::new(t.no_problems).color(colors.text_muted));
                    }
                    ScrollArea::vertical()
                        .id_salt("vyron-problems")
                        .show(ui, |ui| {
                            for p in &wb.problems {
                                ui.label(RichText::new(format!("⚠ {p}")).color(colors.warning));
                            }
                        });
                }
                BottomView::Output => {
                    let lines = wb.log.lines();
                    let font = egui::FontId::monospace(12.0);
                    ScrollArea::vertical()
                        .id_salt("vyron-output")
                        .auto_shrink(false)
                        .stick_to_bottom(true)
                        .show_rows(ui, 16.0, lines.len(), |ui, range| {
                            for line in &lines[range] {
                                let color = match line.level {
                                    Level::Error => colors.error,
                                    Level::Warn => colors.warning,
                                    Level::Info => colors.text,
                                    _ => colors.text_muted,
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{:<5} {}",
                                        format!("{:?}", line.level).to_uppercase(),
                                        line.message
                                    ))
                                    .font(font.clone())
                                    .color(color),
                                );
                            }
                        });
                }
            }
        });
}

// ── Center: tabs, editor, welcome ──────────────────────────────────────

fn central(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::CentralPanel::default()
        .frame(Frame::new().fill(colors.background))
        .show(ui, |ui| {
            if wb.docs.is_empty() {
                welcome(wb, ui, t, colors);
                return;
            }
            tabs(wb, ui, colors);
            let Some(index) = wb.active else {
                return;
            };
            let settings = &wb.settings;
            let options = editor::Options {
                font_size: settings.appearance.editor_font_size,
                line_numbers: settings.editor.line_numbers,
                highlight_current_line: settings.editor.highlight_current_line,
                cursor_blink: settings.editor.cursor_blink,
            };
            if std::mem::take(&mut wb.focus_editor) {
                let id = Id::unique(("vyron-editor", wb.docs[index].id));
                ui.memory_mut(|m| m.request_focus(id));
            }
            let doc = &mut wb.docs[index];
            let label = doc.title();
            editor::show(ui, doc, options, colors, &label);
        });
}

fn tabs(wb: &mut Workbench, ui: &mut Ui, colors: &Palette) {
    let mut activate = None;
    let mut close = None;
    Frame::new()
        .fill(colors.surface)
        .inner_margin(Margin::symmetric(4, 3))
        .show(ui, |ui| {
            ScrollArea::horizontal()
                .id_salt("vyron-tabs")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, doc) in wb.docs.iter().enumerate() {
                            let selected = wb.active == Some(i);
                            let title = doc.title();
                            let text = if doc.is_dirty() {
                                format!("● {title}")
                            } else {
                                title.clone()
                            };
                            let text = RichText::new(text).color(if selected {
                                colors.text
                            } else {
                                colors.text_muted
                            });
                            let r = ui.add(Button::selectable(selected, text));
                            if r.clicked() {
                                activate = Some(i);
                            }
                            if r.middle_clicked() {
                                close = Some(i);
                            }
                            if selected {
                                let rect = r.rect;
                                ui.painter().hline(
                                    rect.x_range(),
                                    rect.bottom(),
                                    Stroke::new(2.0, colors.accent),
                                );
                            }
                            let x = ui.add(
                                Button::new(RichText::new("×").small().color(colors.text_muted))
                                    .frame(false),
                            );
                            x.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, true, format!("× {title}"))
                            });
                            if x.clicked() {
                                close = Some(i);
                            }
                            ui.add_space(6.0);
                        }
                    });
                });
        });
    if let Some(i) = activate {
        wb.activate(i);
    }
    if let Some(i) = close {
        wb.close(i);
    }
}

fn welcome(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    ScrollArea::vertical()
        .id_salt("vyron-welcome")
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.12).clamp(24.0, 120.0));
                ui.label(
                    RichText::new(vyron_core::NAME)
                        .size(54.0)
                        .strong()
                        .color(colors.accent),
                );
                ui.label(
                    RichText::new(vyron_core::TAGLINE)
                        .size(20.0)
                        .color(colors.text),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(t.welcome_phase).color(colors.text_muted));
                ui.add_space(28.0);
            });
            let width = ui.available_width().min(760.0);
            let margin = ((ui.available_width() - width) / 2.0).max(12.0);
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_max_width(width);
                    ui.columns(3, |cols| {
                        heading(&mut cols[0], t.welcome_start, colors);
                        for c in [
                            CommandId::NewFile,
                            CommandId::OpenFile,
                            CommandId::OpenFolder,
                        ] {
                            let r = cols[0].add(
                                Button::new(RichText::new(t.command(c)).color(colors.accent))
                                    .frame(false),
                            );
                            if r.clicked() {
                                wb.queue.push(c);
                            }
                        }
                        heading(&mut cols[1], t.welcome_recent, colors);
                        recent_list(wb, &mut cols[1], t);
                        heading(&mut cols[2], t.welcome_shortcuts, colors);
                        for c in [
                            CommandId::CommandPalette,
                            CommandId::OpenFolder,
                            CommandId::Save,
                            CommandId::ToggleLeftSidebar,
                            CommandId::ToggleTheme,
                            CommandId::OpenSettings,
                        ] {
                            if let Some(label) = wb.keymap.label(c) {
                                cols[2].horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(label).monospace().color(colors.accent));
                                    ui.label(RichText::new(t.command(c)).color(colors.text_muted));
                                });
                            }
                        }
                    });
                });
            });
        });
}

// ── Command palette ────────────────────────────────────────────────────

fn palette(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(mut state) = wb.palette.take() else {
        return;
    };
    let found: Vec<CommandId> = filter(&state.query, &CommandId::ALL, |c| t.command(*c))
        .into_iter()
        .copied()
        .collect();
    let (down, up, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    if down {
        state.selected = (state.selected + 1).min(found.len().saturating_sub(1));
    }
    if up {
        state.selected = state.selected.saturating_sub(1);
    }
    let mut chosen = None;
    let mut keep = true;
    egui::Area::new(Id::unique("vyron-palette"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 56.0))
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(520.0_f32.min(ctx.content_rect().width() - 40.0));
                    let before = state.query.clone();
                    let r = ui.add(
                        TextEdit::singleline(&mut state.query)
                            .hint_text(t.palette_hint)
                            .desired_width(f32::INFINITY)
                            .id(Id::unique("vyron-palette-query")),
                    );
                    r.request_focus();
                    if state.query != before {
                        state.selected = 0;
                    }
                    ui.add_space(4.0);
                    if found.is_empty() {
                        ui.weak(t.no_results);
                    }
                    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        for (i, command) in found.iter().enumerate() {
                            let selected = i == state.selected;
                            let mut button = Button::selectable(selected, t.command(*command));
                            if let Some(label) = wb.keymap.label(*command) {
                                button = button.right_text(RichText::new(label).weak());
                            }
                            let r = ui.add_sized(vec2(ui.available_width(), 24.0), button);
                            if selected && (up || down) {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                chosen = Some(*command);
                            }
                        }
                    });
                });
        });
    if enter {
        chosen = chosen.or_else(|| found.get(state.selected).copied());
        keep = false;
    }
    if let Some(command) = chosen {
        wb.queue.push(command);
        keep = false;
    }
    if keep && wb.palette.is_none() {
        wb.palette = Some(state);
    } else if !keep {
        wb.focus_editor = wb.active.is_some();
    }
}

// ── Preferences ────────────────────────────────────────────────────────

fn preferences(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(mut prefs) = wb.preferences.take() else {
        return;
    };
    if prefs.base != wb.user {
        prefs = Preferences::new(&wb.user);
    }
    let mut open = true;
    let mut open_file = false;
    let themes: Vec<String> = wb.themes.all().iter().map(|t| t.name.clone()).collect();
    egui::Window::new(t.settings_title)
        .id(Id::unique("vyron-preferences"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(460.0)
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                let d = &mut prefs.draft;
                ui.heading(t.appearance);
                egui::Grid::new("vyron-prefs-appearance")
                    .num_columns(2)
                    .spacing(vec2(16.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(t.theme);
                        egui::ComboBox::from_id_salt("vyron-theme")
                            .selected_text(d.appearance.theme.clone())
                            .show_ui(ui, |ui| {
                                for name in &themes {
                                    ui.selectable_value(
                                        &mut d.appearance.theme,
                                        name.clone(),
                                        name,
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label(t.interface_language);
                        let current = d
                            .appearance
                            .locale
                            .map(Locale::native_name)
                            .unwrap_or(t.system_language);
                        egui::ComboBox::from_id_salt("vyron-locale")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut d.appearance.locale,
                                    None,
                                    t.system_language,
                                );
                                for l in Locale::ALL {
                                    ui.selectable_value(
                                        &mut d.appearance.locale,
                                        Some(l),
                                        l.native_name(),
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label(t.ui_scale);
                        ui.add(
                            egui::Slider::new(&mut d.appearance.ui_scale, 0.5..=3.0).step_by(0.05),
                        );
                        ui.end_row();
                        ui.label(t.font_size);
                        ui.add(
                            egui::Slider::new(&mut d.appearance.editor_font_size, 8.0..=48.0)
                                .step_by(1.0),
                        );
                        ui.end_row();
                    });
                ui.add_space(10.0);
                ui.heading(t.editor_section);
                egui::Grid::new("vyron-prefs-editor")
                    .num_columns(2)
                    .spacing(vec2(16.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(t.tab_size);
                        ui.add(egui::DragValue::new(&mut d.editor.tab_size).range(1..=16));
                        ui.end_row();
                    });
                ui.checkbox(&mut d.editor.insert_spaces, t.insert_spaces);
                ui.checkbox(&mut d.editor.line_numbers, t.line_numbers);
                ui.checkbox(&mut d.editor.highlight_current_line, t.highlight_line);
                ui.add_space(10.0);
                ui.heading(t.files_section);
                egui::Grid::new("vyron-prefs-files")
                    .num_columns(2)
                    .spacing(vec2(16.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(t.large_file_limit);
                        ui.add(
                            egui::DragValue::new(&mut d.files.large_file_mb)
                                .range(1..=4096)
                                .suffix(" MB"),
                        );
                        ui.end_row();
                    });
                ui.checkbox(&mut d.files.insert_final_newline, t.final_newline);
                ui.checkbox(&mut d.files.trim_trailing_whitespace, t.trim_whitespace);
                ui.label(t.excluded);
                if ui
                    .add(
                        TextEdit::multiline(&mut prefs.exclude)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .code_editor(),
                    )
                    .changed()
                {
                    d.files.exclude = prefs
                        .exclude
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.weak(t.settings_file_hint);
                    if wb.paths.is_some() && ui.button(t.open_settings_file).clicked() {
                        open_file = true;
                    }
                });
            });
        });
    if prefs.draft != prefs.base {
        let draft = prefs.draft.clone();
        wb.change_settings(|s| *s = draft);
        prefs.base = wb.user.clone();
        prefs.draft.clone_from(&wb.user);
    }
    if open_file {
        wb.queue.push(CommandId::OpenSettingsFile);
    }
    if open {
        wb.preferences = Some(prefs);
    }
}

// ── About and questions ────────────────────────────────────────────────

fn about(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.about {
        return;
    }
    let mut open = true;
    egui::Window::new(t.command(CommandId::About))
        .id(Id::unique("vyron-about"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(vyron_core::NAME)
                        .size(36.0)
                        .strong()
                        .color(colors.accent),
                );
                ui.label(format!("{} {}", vyron_core::TAGLINE, vyron_core::VERSION));
                ui.add_space(6.0);
                ui.label(t.about_text);
            });
        });
    wb.about = open;
}

fn confirm(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    let Some(question) = wb.confirm else {
        return;
    };
    let text = match question {
        Confirm::Close(id) => {
            let title = wb
                .docs
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.title())
                .unwrap_or_default();
            fill(t.unsaved_text, &[&title])
        }
        Confirm::Quit => {
            let dirty: Vec<String> = wb
                .docs
                .iter()
                .filter(|d| d.is_dirty())
                .map(|d| d.title())
                .collect();
            if dirty.len() == 1 {
                fill(t.unsaved_text, &[&dirty[0]])
            } else {
                fill(t.unsaved_many, &[&dirty.len()])
            }
        }
    };
    let mut answer = None;
    let modal = egui::Modal::new(Id::unique("vyron-confirm")).show(ctx, |ui| {
        ui.set_max_width(380.0);
        ui.heading(t.unsaved_title);
        ui.add_space(6.0);
        ui.label(text);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(t.save).strong()).clicked() {
                answer = Some(Answer::Save);
            }
            if ui.button(t.dont_save).clicked() {
                answer = Some(Answer::DontSave);
            }
            if ui.button(t.cancel).clicked() {
                answer = Some(Answer::Cancel);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(Answer::Cancel);
    }
    if let Some(answer) = answer {
        wb.answer(answer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_for_people() {
        assert_eq!(human_size(12), "12 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024 + 1), "5.0 MB");
    }
}
