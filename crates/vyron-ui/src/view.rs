//! Drawing the workbench: title bar, activity bar, sidebars, tabs, editor,
//! panels, the command palette, the settings, dialogs.

use crate::chrome::{self, action_row, card, icon_button, logo, pill, section_title};
use crate::editor;
use crate::icons;
use crate::look::{Palette, mix, strong};
use crate::palette::filter;
use crate::workbench::{Answer, BottomView, Confirm, LeftView, RightView, Workbench};
use egui::{
    Align, Align2, Button, Color32, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Order, Rect,
    RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{CommandId, Language, Locale, Strings};
use vyron_filesystem::{Entry, FileTree, Folder};
use vyron_settings::Settings;

/// The parts of the settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// The settings changed the most.
    Common,
    /// Theme, language, sizes.
    Appearance,
    /// The editor.
    Editor,
    /// Files.
    Files,
    /// The explorer and its file nesting.
    Explorer,
    /// Neovim and Neovide.
    Neovim,
    /// Visual Studio Code.
    VsCode,
    /// Which panels are shown.
    Layout,
    /// Shortcuts.
    Shortcuts,
}

impl Category {
    const ALL: [Category; 9] = [
        Category::Common,
        Category::Appearance,
        Category::Editor,
        Category::Files,
        Category::Explorer,
        Category::Neovim,
        Category::VsCode,
        Category::Layout,
        Category::Shortcuts,
    ];

    fn icon(self) -> &'static str {
        match self {
            Category::Common => icons::STAR,
            Category::Appearance => icons::COLOR_MODE,
            Category::Editor => icons::EDIT,
            Category::Files => icons::FILES,
            Category::Explorer => icons::LIST_TREE,
            Category::Neovim => icons::NEOVIM,
            Category::VsCode => icons::CODE,
            Category::Layout => icons::SIDEBAR_LEFT,
            Category::Shortcuts => icons::KEYWORD,
        }
    }

    fn name(self, t: &Strings) -> &'static str {
        match self {
            Category::Common => t.common_section,
            Category::Appearance => t.appearance,
            Category::Editor => t.editor_section,
            Category::Files => t.files_section,
            Category::Explorer => t.explorer,
            Category::Neovim => "Neovim",
            Category::VsCode => "Visual Studio Code",
            Category::Layout => t.layout_section,
            Category::Shortcuts => t.welcome_shortcuts,
        }
    }
}

/// The keys of the settings shown in "Commonly Used".
const COMMON: [&str; 10] = [
    "appearance.theme",
    "appearance.locale",
    "appearance.editor_font_size",
    "appearance.ui_scale",
    "editor.tab_size",
    "editor.minimap",
    "editor.smooth_caret",
    "files.exclude",
    "explorer.file_nesting.enabled",
    "neovim.enabled",
];

/// The state of the settings window while it is open.
#[derive(Debug, Clone)]
pub struct Preferences {
    /// The settings as they were when last applied.
    base: Settings,
    /// The settings being edited.
    draft: Settings,
    /// The excluded names, one per line.
    exclude: String,
    /// The arguments of Neovim, separated by spaces.
    args: String,
    /// The nesting rules, as rows.
    patterns: Vec<(String, String)>,
    /// The shortcut of each command, as typed.
    shortcuts: Vec<String>,
    /// What is searched.
    search: String,
    /// The part shown when nothing is searched.
    category: Category,
}

impl Preferences {
    /// The settings window, for the user's settings.
    pub fn new(user: &Settings) -> Preferences {
        let shortcuts = CommandId::ALL
            .iter()
            .map(|c| match user.keybindings.get(c.id()) {
                Some(s) => s.clone(),
                None => c.default_shortcut().unwrap_or_default().to_owned(),
            })
            .collect();
        Preferences {
            base: user.clone(),
            draft: user.clone(),
            exclude: user.files.exclude.join("\n"),
            args: user.neovim.args.join(" "),
            patterns: user
                .explorer
                .file_nesting
                .patterns
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            shortcuts,
            search: String::new(),
            category: Category::Common,
        }
    }

    /// Opens the window on a part.
    pub fn on(mut self, category: Category) -> Preferences {
        self.category = category;
        self
    }
}

/// Draws the whole window.
pub fn draw(wb: &mut Workbench, ui: &mut Ui) {
    let t = wb.strings();
    let colors = wb.colors();
    title_bar(wb, ui, t, &colors);
    status_bar(wb, ui, t, &colors);
    activity_bar(wb, ui, t, &colors);
    // The panels slide in and out; dragging one closed hides it.
    let layout = wb.settings.layout.clone();
    let mut open = layout.left_sidebar;
    left_sidebar(wb, ui, t, &colors, &mut open);
    if open != layout.left_sidebar {
        wb.queue.push(CommandId::ToggleLeftSidebar);
    }
    let mut open = layout.right_sidebar;
    right_sidebar(wb, ui, t, &colors, &mut open);
    if open != layout.right_sidebar {
        wb.queue.push(CommandId::ToggleRightSidebar);
    }
    let mut open = layout.bottom_panel;
    bottom_panel(wb, ui, t, &colors, &mut open);
    if open != layout.bottom_panel {
        wb.queue.push(CommandId::ToggleBottomPanel);
    }
    central(wb, ui, t, &colors);
    let ctx = ui.ctx().clone();
    palette(wb, &ctx, t, &colors);
    preferences(wb, &ctx, t, &colors);
    about(wb, &ctx, t, &colors);
    confirm(wb, &ctx, t);
}

fn panel_frame(colors: &Palette) -> Frame {
    Frame::new()
        .fill(colors.surface)
        .inner_margin(Margin::symmetric(10, 8))
}

/// A line between two areas.
fn border_line(ui: &Ui, from: egui::Pos2, to: egui::Pos2, colors: &Palette) {
    ui.painter()
        .line_segment([from, to], Stroke::new(1.0, colors.border));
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

// ── Title bar ──────────────────────────────────────────────────────────

fn menus(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings) {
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
        item(ui, wb, t, CommandId::ToggleNeovim);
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
}

fn title_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::top("vyron-title")
        .exact_size(40.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(colors.surface)
                .inner_margin(Margin::symmetric(10, 0)),
        )
        .show(ui, |ui| {
            let full = ui.max_rect();
            border_line(ui, full.left_bottom(), full.right_bottom(), colors);
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                logo(ui.painter(), r.center(), 18.0, colors);
                ui.add_space(2.0);
                egui::MenuBar::new().ui(ui, |ui| menus(wb, ui, t));

                // The command center: what is open, and the palette.
                let width = (full.width() * 0.34).clamp(180.0, 460.0);
                let center = Rect::from_center_size(full.center(), vec2(width, 26.0));
                if center.left() > full.left() + 236.0 {
                    let r = ui.interact(center, Id::unique("vyron-command-center"), Sense::click());
                    let what = wb
                        .tree
                        .as_ref()
                        .map(FileTree::name)
                        .unwrap_or_else(|| vyron_core::NAME.to_owned());
                    r.widget_info(|| {
                        WidgetInfo::labeled(
                            Role::Button,
                            true,
                            t.command(CommandId::CommandPalette),
                        )
                    });
                    let painter = ui.painter();
                    let fill = if r.hovered() {
                        mix(colors.surface_alt, colors.text, 0.06)
                    } else {
                        colors.surface_alt
                    };
                    painter.rect(
                        center,
                        7.0,
                        fill,
                        Stroke::new(1.0, mix(colors.border, colors.surface_alt, 0.3)),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        center.left_center() + vec2(12.0, 0.0),
                        Align2::LEFT_CENTER,
                        icons::SEARCH,
                        FontId::proportional(13.0),
                        colors.text_muted,
                    );
                    painter.text(
                        center.left_center() + vec2(32.0, 0.0),
                        Align2::LEFT_CENTER,
                        &what,
                        FontId::proportional(12.5),
                        colors.text_muted,
                    );
                    if let Some(label) = wb.keymap.label(CommandId::CommandPalette) {
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(center.shrink2(vec2(5.0, 4.0)))
                                .layout(Layout::right_to_left(Align::Center)),
                        );
                        child.spacing_mut().item_spacing.x = 3.0;
                        for cap in chrome::split_caps(label).into_iter().rev() {
                            chrome::keycap(&mut child, &cap, colors);
                        }
                    }
                    if r.clicked() {
                        wb.queue.push(CommandId::CommandPalette);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let layout = &wb.settings.layout;
                    for (command, icon, on) in [
                        (
                            CommandId::ToggleRightSidebar,
                            icons::SIDEBAR_RIGHT,
                            layout.right_sidebar,
                        ),
                        (
                            CommandId::ToggleBottomPanel,
                            icons::PANEL,
                            layout.bottom_panel,
                        ),
                        (
                            CommandId::ToggleLeftSidebar,
                            icons::SIDEBAR_LEFT,
                            layout.left_sidebar,
                        ),
                    ] {
                        if icon_button(ui, icon, t.command(command), 28.0, on, colors).clicked() {
                            wb.queue.push(command);
                        }
                    }
                    ui.add_space(8.0);
                    // Neovim: on or off.
                    let on = wb.neovim_running();
                    let label = t.command(CommandId::ToggleNeovim);
                    let text = RichText::new(format!("{}  NVIM", icons::NEOVIM))
                        .font(strong(11.0))
                        .color(if on {
                            colors.success
                        } else {
                            colors.text_muted
                        });
                    let r = ui
                        .add(
                            Button::new(text)
                                .fill(if on {
                                    mix(colors.surface_alt, colors.success, 0.14)
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if on {
                                        mix(colors.border, colors.success, 0.5)
                                    } else {
                                        colors.border
                                    },
                                ))
                                .corner_radius(12.0)
                                .min_size(vec2(0.0, 24.0)),
                        )
                        .on_hover_text(label);
                    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
                    if r.clicked() {
                        wb.queue.push(CommandId::ToggleNeovim);
                    }
                });
            });
        });
}

// ── Status bar ─────────────────────────────────────────────────────────

/// The color of a Neovim mode: normal, insert, visual, replace, command line.
fn mode_color(mode: &str, colors: &Palette) -> Color32 {
    if mode.starts_with("insert") {
        colors.success
    } else if mode.starts_with("visual") || mode.starts_with("select") {
        colors.warning
    } else if mode.starts_with("replace") {
        colors.error
    } else if mode.starts_with("cmdline") {
        colors.info
    } else {
        colors.accent
    }
}

fn status_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let mut open_editor_settings = false;
    egui::Panel::bottom("vyron-status")
        .exact_size(26.0)
        .resizable(false)
        .frame(Frame::new().fill(colors.surface).inner_margin(Margin {
            left: 0,
            right: 10,
            top: 0,
            bottom: 0,
        }))
        .show(ui, |ui| {
            let full = ui.max_rect();
            border_line(ui, full.left_top(), full.right_top(), colors);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                // The left block: the project, or the mode of Neovim.
                let (text, tint) = match &wb.nvim {
                    Some(view) => {
                        let mode = view.nvim.screen().current_mode().name;
                        let shown = mode.split('_').next().unwrap_or_default().to_uppercase();
                        (
                            format!("{}  {shown}", icons::NEOVIM),
                            mode_color(&mode, colors),
                        )
                    }
                    None => {
                        let folder = wb.tree.as_ref().map(FileTree::name);
                        (
                            format!("◆  {}", folder.as_deref().unwrap_or(vyron_core::NAME)),
                            colors.accent,
                        )
                    }
                };
                let galley = ui
                    .painter()
                    .layout_no_wrap(text, strong(11.5), colors.accent_text);
                let (block, _) = ui.allocate_exact_size(
                    vec2(galley.size().x + 22.0, full.height()),
                    Sense::hover(),
                );
                ui.painter().rect_filled(block, 0.0, tint);
                ui.painter().galley(
                    block.center() - galley.size() / 2.0,
                    galley,
                    colors.accent_text,
                );
                let small = |s: String, c: Color32| RichText::new(s).size(11.5).color(c);
                ui.label(small(
                    format!("{}  {}", icons::BRANCH, t.no_branch),
                    colors.text_muted,
                ));
                let n = wb.problems.len();
                let color = if n > 0 {
                    colors.warning
                } else {
                    colors.text_muted
                };
                let r = ui
                    .add(Button::new(small(format!("{}  {n}", icons::WARNING), color)).frame(false))
                    .on_hover_text(t.problems);
                let label = format!("⚠ {n}");
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                if r.clicked() {
                    wb.bottom = BottomView::Problems;
                    if !wb.settings.layout.bottom_panel {
                        wb.queue.push(CommandId::ToggleBottomPanel);
                    }
                }
                match &wb.message {
                    Some(m) => {
                        let (icon, color) = match m.level {
                            Level::Error => (icons::ERROR, colors.error),
                            Level::Warn => (icons::WARNING, colors.warning),
                            _ => (icons::INFO, colors.text),
                        };
                        ui.label(small(icon.to_owned(), color));
                        ui.add_space(-10.0);
                        ui.label(small(m.text.clone(), color));
                    }
                    None => {
                        ui.label(small(t.ready.to_owned(), colors.text_muted));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let small = |s: String| RichText::new(s).size(11.5).color(colors.text_muted);
                    if let Some(view) = &wb.nvim {
                        let version = view.nvim.version().unwrap_or("…");
                        ui.label(small(format!("Neovim {version}")));
                        if let Some(file) = view.nvim.current_file() {
                            let language = Language::from_path(file);
                            ui.label(
                                RichText::new(format!("● {}", language.name()))
                                    .size(11.5)
                                    .color(language_color(language, colors)),
                            );
                        }
                        return;
                    }
                    let Some(doc) = wb.active_document() else {
                        return;
                    };
                    let language = RichText::new(format!("● {}", doc.language.name()))
                        .size(11.5)
                        .color(language_color(doc.language, colors));
                    let r = ui.label(language);
                    let name = doc.language.name();
                    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
                    let r = ui.label(small(doc.line_ending.to_string()));
                    let eol = doc.line_ending.to_string();
                    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &eol));
                    ui.label(small(doc.encoding.to_string()));
                    let indent = doc.buffer.indent;
                    let indent = if indent.insert_spaces {
                        fill(t.spaces, &[&indent.tab_size])
                    } else {
                        fill(t.tab_size_status, &[&indent.tab_size])
                    };
                    let r = ui
                        .add(egui::Label::new(small(indent)).sense(Sense::click()))
                        .on_hover_text(t.tab_size)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.clicked() {
                        open_editor_settings = true;
                    }
                    let selected = doc.buffer.selection().range().len();
                    if selected > 0 {
                        ui.label(small(fill(t.selected, &[&selected])));
                    }
                    let (line, col) = doc.buffer.caret_position();
                    ui.label(small(fill(t.line_col, &[&(line + 1), &(col + 1)])));
                });
            });
        });
    if open_editor_settings {
        wb.preferences = Some(Preferences::new(&wb.user).on(Category::Editor));
    }
}

// ── Activity bar and left sidebar ──────────────────────────────────────

fn activity_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::left("vyron-activity")
        .exact_size(50.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(mix(colors.background, colors.surface, 0.45))
                .inner_margin(Margin::symmetric(0, 8)),
        )
        .show(ui, |ui| {
            let full = ui.max_rect();
            border_line(ui, full.right_top(), full.right_bottom(), colors);
            ui.spacing_mut().item_spacing.y = 4.0;
            let views = [
                (LeftView::Explorer, icons::FILES, t.explorer),
                (LeftView::Search, icons::SEARCH, t.search),
                (LeftView::Git, icons::SOURCE_CONTROL, t.git),
                (LeftView::Extensions, icons::EXTENSIONS, t.extensions),
                (LeftView::Projects, icons::PROJECTS, t.projects),
            ];
            let activity = |ui: &mut Ui, icon: &str, name: &str, selected: bool| {
                let (rect, r) = ui.allocate_exact_size(vec2(50.0, 44.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
                let painter = ui.painter();
                let hovered = r.hovered();
                if selected {
                    painter.rect_filled(
                        Rect::from_min_size(rect.left_top() + vec2(0.0, 8.0), vec2(2.5, 28.0)),
                        1.5,
                        colors.accent,
                    );
                }
                if selected || hovered {
                    painter.rect_filled(
                        Rect::from_center_size(rect.center(), vec2(38.0, 38.0)),
                        9.0,
                        if selected {
                            mix(colors.surface_alt, colors.accent, 0.14)
                        } else {
                            mix(colors.surface_alt, colors.text, 0.04)
                        },
                    );
                }
                let color = if selected {
                    colors.text
                } else if hovered {
                    mix(colors.text_muted, colors.text, 0.5)
                } else {
                    colors.text_muted
                };
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(21.0),
                    color,
                );
                r.on_hover_text(name)
            };
            for (view, icon, name) in views {
                let selected = wb.left == view && wb.settings.layout.left_sidebar;
                if activity(ui, icon, name, selected).clicked() {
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
                let open = wb.preferences.is_some();
                if activity(ui, icons::SETTINGS, t.settings_title, open).clicked() {
                    wb.queue.push(CommandId::OpenSettings);
                }
                let nvim = wb.neovim_running();
                let label = t.command(CommandId::ToggleNeovim);
                if activity(ui, icons::NEOVIM, label, nvim).clicked() {
                    wb.queue.push(CommandId::ToggleNeovim);
                }
            });
        });
}

fn sidebar_header(ui: &mut Ui, title: &str, colors: &Palette, actions: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        section_title(ui, title, colors);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            actions(ui);
        });
    });
}

fn coming(ui: &mut Ui, t: &Strings, phase: usize, colors: &Palette) {
    ui.add_space(8.0);
    Frame::new()
        .fill(mix(colors.surface_alt, colors.accent, 0.06))
        .stroke(Stroke::new(1.0, mix(colors.border, colors.accent, 0.2)))
        .corner_radius(10)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icons::ROCKET).color(colors.accent));
                ui.label(RichText::new(t.coming(phase)).color(colors.text_muted));
            });
        });
}

fn left_sidebar(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    open: &mut bool,
) {
    egui::Panel::left("vyron-sidebar")
        .resizable(true)
        .default_size(270.0)
        .min_size(180.0)
        .frame(Frame::new().fill(colors.surface).inner_margin(Margin {
            left: 6,
            right: 6,
            top: 6,
            bottom: 6,
        }))
        .show_collapsible(ui, open, |ui| {
            let full = ui.max_rect().expand(6.0);
            border_line(ui, full.right_top(), full.right_bottom(), colors);
            match wb.left {
                LeftView::Explorer => explorer(wb, ui, t, colors),
                LeftView::Search => {
                    sidebar_header(ui, t.search, colors, |_| {});
                    coming(ui, t, 2, colors);
                }
                LeftView::Git => {
                    sidebar_header(ui, t.git, colors, |_| {});
                    coming(ui, t, 5, colors);
                }
                LeftView::Extensions => {
                    sidebar_header(ui, t.extensions, colors, |_| {});
                    coming(ui, t, 7, colors);
                }
                LeftView::Projects => {
                    sidebar_header(ui, t.projects, colors, |_| {});
                    recent_list(wb, ui, t, colors);
                    coming(ui, t, 4, colors);
                }
            }
        });
}

fn recent_list(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let recent = wb.recent_folders().to_vec();
    if recent.is_empty() {
        ui.label(RichText::new(t.welcome_no_recent).color(colors.text_muted));
    }
    for folder in recent.into_iter().take(8) {
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let parent = folder
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let painter = ui.painter();
        if r.hovered() {
            painter.rect_filled(rect, 8.0, mix(colors.surface, colors.text, 0.05));
        }
        painter.text(
            rect.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            icons::FOLDER,
            FontId::proportional(16.0),
            colors.accent,
        );
        painter.text(
            rect.left_top() + vec2(36.0, 4.0),
            Align2::LEFT_TOP,
            &name,
            FontId::proportional(13.0),
            colors.text,
        );
        let clip = Rect::from_min_max(
            rect.left_top() + vec2(36.0, 0.0),
            rect.right_bottom() - vec2(6.0, 0.0),
        );
        painter.with_clip_rect(clip).text(
            rect.left_top() + vec2(36.0, 21.0),
            Align2::LEFT_TOP,
            &parent,
            FontId::proportional(11.0),
            colors.text_muted,
        );
        let r = r
            .on_hover_text(folder.display().to_string())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            wb.open_folder(folder);
        }
    }
}

enum TreeAction {
    Toggle(PathBuf),
    ToggleNest(PathBuf),
    Open(PathBuf),
}

fn explorer(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let has_tree = wb.tree.is_some();
    let mut collapse = false;
    sidebar_header(ui, t.explorer, colors, |ui| {
        if has_tree {
            if icon_button(ui, icons::COLLAPSE_ALL, t.collapse_all, 24.0, false, colors).clicked() {
                collapse = true;
            }
            let refresh = t.command(CommandId::RefreshExplorer);
            if icon_button(ui, icons::REFRESH, refresh, 24.0, false, colors).clicked() {
                wb.queue.push(CommandId::RefreshExplorer);
            }
            let new_file = t.command(CommandId::NewFile);
            if icon_button(ui, icons::NEW_FILE, new_file, 24.0, false, colors).clicked() {
                wb.queue.push(CommandId::NewFile);
            }
        }
    });
    if collapse && let Some(tree) = &mut wb.tree {
        tree.collapse_all();
    }
    if !wb.docs.is_empty() && wb.nvim.is_none() {
        open_editors(wb, ui, t, colors);
    }
    let Some(tree) = &wb.tree else {
        ui.add_space(6.0);
        ui.label(RichText::new(t.no_folder).color(colors.text_muted));
        ui.add_space(8.0);
        let open = t.command(CommandId::OpenFolder);
        if ui
            .add(
                Button::new(
                    RichText::new(format!("{}  {open}", icons::FOLDER_OPENED))
                        .color(colors.accent_text),
                )
                .fill(colors.accent)
                .corner_radius(8.0)
                .min_size(vec2(ui.available_width(), 30.0)),
            )
            .clicked()
        {
            wb.queue.push(CommandId::OpenFolder);
        }
        ui.add_space(16.0);
        section_title(ui, t.welcome_recent, colors);
        ui.add_space(4.0);
        recent_list(wb, ui, t, colors);
        return;
    };
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("{}  {}", icons::FOLDER_OPENED, tree.name()))
                .font(strong(12.5))
                .color(colors.text),
        );
    });
    ui.add_space(2.0);
    let active = match wb.nvim_file() {
        Some(file) => Some(file.to_path_buf()),
        None if wb.neovim_running() => None,
        None => wb.active_document().and_then(|d| d.path.clone()),
    };
    let mut actions = Vec::new();
    ScrollArea::vertical()
        .id_salt("vyron-explorer")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let root = tree.root().to_path_buf();
            let cx = TreeCtx {
                tree,
                active: active.as_deref(),
                expand: wb.settings.explorer.file_nesting.expand,
                t,
                colors,
            };
            folder_rows(ui, &cx, &root, 0, &mut actions);
        });
    for action in actions {
        match action {
            TreeAction::Toggle(dir) => wb.toggle_folder(&dir),
            TreeAction::ToggleNest(file) => {
                if let Some(tree) = &mut wb.tree {
                    tree.toggle_nest(&file);
                }
            }
            TreeAction::Open(path) => wb.open_path(path),
        }
    }
}

/// The open documents, above the tree: a click shows one, the cross closes it.
fn open_editors(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let painter = ui.painter();
    if r.hovered() {
        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.04));
    }
    let shown = wb.open_editors;
    painter.text(
        rect.left_center() + vec2(10.0, 0.0),
        Align2::CENTER_CENTER,
        if shown {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        },
        FontId::proportional(12.0),
        colors.text_muted,
    );
    let title = format!("{}  {}", t.open_editors.to_uppercase(), wb.docs.len());
    painter.text(
        rect.left_center() + vec2(22.0, 0.0),
        Align2::LEFT_CENTER,
        &title,
        strong(10.5),
        colors.text_muted,
    );
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, shown, t.open_editors));
    if r.clicked() {
        wb.open_editors = !shown;
    }
    if !shown {
        ui.add_space(4.0);
        return;
    }
    let root = wb.tree.as_ref().map(|tree| tree.root().to_path_buf());
    let mut activate = None;
    let mut close = None;
    ScrollArea::vertical()
        .id_salt("vyron-open-editors")
        .max_height(26.0 * 7.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, doc) in wb.docs.iter().enumerate() {
                let selected = wb.active == Some(i);
                let title = doc.title();
                let dir = doc
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|p| match &root {
                        Some(root) => p
                            .strip_prefix(root)
                            .map(|r| r.display().to_string())
                            .unwrap_or_else(|_| p.display().to_string()),
                        None => p.display().to_string(),
                    })
                    .unwrap_or_default();
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                let label = format!("{title}, {}", t.open_editors);
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &label));
                let x_rect = Rect::from_center_size(
                    pos2(rect.left() + 18.0, rect.center().y),
                    vec2(18.0, 18.0),
                );
                let x = ui.interact(
                    x_rect,
                    Id::unique(("vyron-open-editor-close", doc.id)),
                    Sense::click(),
                );
                let x_label = format!("× {title}, {}", t.open_editors);
                x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &x_label));
                let painter = ui.painter();
                if selected {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.16));
                } else if r.hovered() || x.hovered() {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.05));
                }
                if x.hovered() {
                    painter.rect_filled(x_rect, 4.0, mix(colors.surface_alt, colors.text, 0.1));
                }
                if r.hovered() || x.hovered() || selected {
                    painter.text(
                        x_rect.center(),
                        Align2::CENTER_CENTER,
                        icons::CLOSE,
                        FontId::proportional(12.0),
                        colors.text_muted,
                    );
                } else if doc.is_dirty() {
                    painter.circle_filled(x_rect.center(), 3.5, colors.text_muted);
                }
                let tint = language_color(doc.language, colors);
                let chip = Rect::from_center_size(
                    pos2(rect.left() + 40.0, rect.center().y),
                    vec2(17.0, 13.0),
                );
                painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
                painter.text(
                    chip.center() + vec2(0.0, 0.5),
                    Align2::CENTER_CENTER,
                    badge(doc.language),
                    FontId::monospace(8.0),
                    tint,
                );
                let name = painter.layout_no_wrap(
                    title.clone(),
                    FontId::proportional(13.0),
                    if selected {
                        colors.text
                    } else {
                        mix(colors.text, colors.text_muted, 0.25)
                    },
                );
                let name_w = name.size().x;
                painter.galley(
                    pos2(rect.left() + 56.0, rect.center().y - name.size().y / 2.0),
                    name,
                    colors.text,
                );
                if !dir.is_empty() {
                    let clip =
                        Rect::from_min_max(rect.left_top(), rect.right_bottom() - vec2(6.0, 0.0));
                    painter.with_clip_rect(clip).text(
                        pos2(rect.left() + 64.0 + name_w, rect.center().y),
                        Align2::LEFT_CENTER,
                        &dir,
                        FontId::proportional(11.0),
                        colors.text_muted,
                    );
                }
                if x.clicked() {
                    close = Some(i);
                } else if r.clicked() {
                    activate = Some(i);
                }
            }
        });
    ui.add_space(6.0);
    let line = ui.available_rect_before_wrap();
    border_line(ui, line.left_top(), line.right_top(), colors);
    ui.add_space(6.0);
    if let Some(i) = activate {
        wb.activate(i);
    }
    if let Some(i) = close {
        wb.close(i);
    }
}

/// What the explorer needs to draw its rows.
struct TreeCtx<'a> {
    tree: &'a FileTree,
    active: Option<&'a Path>,
    expand: bool,
    t: &'a Strings,
    colors: &'a Palette,
}

fn folder_rows(ui: &mut Ui, cx: &TreeCtx, dir: &Path, depth: usize, actions: &mut Vec<TreeAction>) {
    let indent = 12.0 + depth as f32 * 14.0;
    match cx.tree.folder(dir) {
        None | Some(Folder::Loading) => {
            ui.horizontal(|ui| {
                ui.add_space(indent + 16.0);
                ui.weak(cx.t.loading);
            });
        }
        Some(Folder::Failed(e)) => {
            ui.horizontal(|ui| {
                ui.add_space(indent + 16.0);
                ui.colored_label(cx.colors.error, e);
            });
        }
        Some(Folder::Loaded(entries)) if entries.is_empty() && depth == 0 => {
            ui.weak(cx.t.empty_folder);
        }
        Some(Folder::Loaded(entries)) => {
            for entry in entries {
                entry_rows(ui, cx, entry, depth, actions);
            }
        }
    }
}

fn entry_rows(
    ui: &mut Ui,
    cx: &TreeCtx,
    entry: &Entry,
    depth: usize,
    actions: &mut Vec<TreeAction>,
) {
    let open_dir = entry.is_dir && cx.tree.is_open(&entry.path);
    let nested = !entry.children.is_empty();
    let open_nest = nested && cx.tree.nest_is_open(&entry.path, cx.expand);
    let selected = cx.active == Some(entry.path.as_path());
    let row = Row {
        depth,
        name: &entry.name,
        kind: if entry.is_dir {
            RowKind::Folder { open: open_dir }
        } else {
            RowKind::File {
                language: Language::from_path(&entry.path),
                nested: nested.then_some((open_nest, entry.children.len())),
            }
        },
        selected,
    };
    let (r, on_chevron) = tree_row(ui, &row, cx.colors);
    if r.clicked() {
        actions.push(if entry.is_dir {
            TreeAction::Toggle(entry.path.clone())
        } else if nested && on_chevron {
            TreeAction::ToggleNest(entry.path.clone())
        } else {
            TreeAction::Open(entry.path.clone())
        });
    }
    if open_dir {
        folder_rows(ui, cx, &entry.path, depth + 1, actions);
    }
    if open_nest {
        for child in &entry.children {
            entry_rows(ui, cx, child, depth + 1, actions);
        }
    }
}

/// One row of the explorer.
struct Row<'a> {
    depth: usize,
    name: &'a str,
    kind: RowKind,
    selected: bool,
}

enum RowKind {
    Folder {
        open: bool,
    },
    File {
        language: Language,
        nested: Option<(bool, usize)>,
    },
}

/// The short mark of a language, on the badge of its files.
fn badge(language: Language) -> &'static str {
    match language {
        Language::Rust => "RS",
        Language::Python => "PY",
        Language::JavaScript => "JS",
        Language::TypeScript => "TS",
        Language::C => "C",
        Language::Cpp => "C+",
        Language::CSharp => "C#",
        Language::Java => "JV",
        Language::Go => "GO",
        Language::Swift => "SW",
        Language::Kotlin => "KT",
        Language::Dart => "DT",
        Language::Php => "PH",
        Language::Ruby => "RB",
        Language::Html => "<>",
        Language::Css => "#",
        Language::Sql => "SQ",
        Language::Rythme => "RY",
        Language::Toml => "TM",
        Language::Json => "{}",
        Language::Yaml => "YM",
        Language::Markdown => "MD",
        Language::Shell => ">_",
        Language::PlainText => "··",
    }
}

/// The color of a language.
pub(crate) fn language_color(language: Language, colors: &Palette) -> Color32 {
    if language == Language::PlainText {
        return colors.text_muted;
    }
    let hsva = egui::ecolor::Hsva::new(language.hue() / 360.0, 0.55, 0.92, 1.0);
    mix(hsva.into(), colors.text, 0.12)
}

/// A chevron: pointing right when closed, down when open.
fn chevron(painter: &egui::Painter, center: egui::Pos2, open: bool, color: Color32) {
    let s = 3.2;
    let points = if open {
        vec![
            center + vec2(-s, -s * 0.5),
            center + vec2(0.0, s * 0.6),
            center + vec2(s, -s * 0.5),
        ]
    } else {
        vec![
            center + vec2(-s * 0.5, -s),
            center + vec2(s * 0.6, 0.0),
            center + vec2(-s * 0.5, s),
        ]
    };
    painter.add(egui::Shape::line(points, Stroke::new(1.4, color)));
}

/// Draws a row; returns its response, and whether the click was on its chevron.
fn tree_row(ui: &mut Ui, row: &Row, colors: &Palette) -> (egui::Response, bool) {
    let height = 24.0;
    let (rect, r) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
    let label = match row.kind {
        RowKind::Folder { open } => format!("{} {}", if open { "▾" } else { "▸" }, row.name),
        _ => row.name.to_owned(),
    };
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let x0 = rect.left() + 12.0 + row.depth as f32 * 14.0;
    let chevron_rect =
        egui::Rect::from_min_size(egui::pos2(x0 - 2.0, rect.top()), vec2(18.0, height));
    let on_chevron = r
        .interact_pointer_pos()
        .is_some_and(|p| chevron_rect.contains(p));
    if !ui.is_rect_visible(rect) {
        return (r, on_chevron);
    }
    let painter = ui.painter();
    let hovered = r.hovered();
    if row.selected {
        painter.rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            mix(colors.surface, colors.accent, 0.16),
        );
        painter.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + vec2(4.0, 5.0), vec2(2.5, height - 10.0)),
            2.0,
            colors.accent,
        );
    } else if hovered {
        painter.rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            6.0,
            mix(colors.surface, colors.text, 0.06),
        );
    }
    // Indent guides.
    let guide = mix(colors.surface, colors.text_muted, 0.22);
    for d in 0..row.depth {
        let x = rect.left() + 12.0 + d as f32 * 14.0 + 6.5;
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.0, guide),
        );
    }
    let mid = rect.center().y;
    let muted = if hovered {
        colors.text
    } else {
        colors.text_muted
    };
    let icon_x = x0 + 16.0;
    let name_color = if row.selected {
        colors.text
    } else {
        mix(colors.text, colors.text_muted, 0.25)
    };
    let font = egui::FontId::proportional(13.0);
    let mut name_x = icon_x + 22.0;
    match &row.kind {
        RowKind::Folder { open } => {
            chevron(painter, egui::pos2(x0 + 6.5, mid), *open, muted);
            // A folder: a tab and a body.
            let body =
                egui::Rect::from_center_size(egui::pos2(icon_x + 8.0, mid + 1.0), vec2(15.0, 10.5));
            let tint = if *open {
                colors.accent
            } else {
                mix(colors.accent, colors.text_muted, 0.45)
            };
            painter.rect_filled(
                egui::Rect::from_min_size(body.left_top() + vec2(0.0, -2.5), vec2(6.5, 4.0)),
                1.5,
                tint,
            );
            painter.rect_filled(
                body,
                2.5,
                if *open {
                    mix(tint, colors.surface, 0.25)
                } else {
                    tint
                },
            );
        }
        RowKind::File { language, nested } => {
            if let Some((open, _)) = nested {
                chevron(painter, egui::pos2(x0 + 6.5, mid), *open, muted);
            }
            let tint = language_color(*language, colors);
            let chip =
                egui::Rect::from_center_size(egui::pos2(icon_x + 8.0, mid), vec2(17.0, 13.0));
            painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
            painter.text(
                chip.center() + vec2(0.0, 0.5),
                Align2::CENTER_CENTER,
                badge(*language),
                egui::FontId::monospace(8.0),
                tint,
            );
        }
    }
    let galley = painter.layout_no_wrap(row.name.to_owned(), font, name_color);
    let max = rect.right() - 8.0 - name_x;
    painter
        .with_clip_rect(rect.intersect(egui::Rect::from_min_max(
            egui::pos2(name_x, rect.top()),
            egui::pos2(rect.right() - 6.0, rect.bottom()),
        )))
        .galley(
            egui::pos2(name_x, mid - galley.size().y / 2.0),
            galley.clone(),
            name_color,
        );
    name_x += galley.size().x.min(max);
    if let RowKind::File {
        nested: Some((false, count)),
        ..
    } = row.kind
    {
        let text = format!("+{count}");
        let g = painter.layout_no_wrap(text, egui::FontId::proportional(10.5), colors.text_muted);
        let pill = egui::Rect::from_min_size(
            egui::pos2(name_x + 6.0, mid - 7.5),
            vec2(g.size().x + 10.0, 15.0),
        );
        if pill.right() < rect.right() - 4.0 {
            painter.rect_filled(pill, 7.5, mix(colors.surface, colors.text_muted, 0.14));
            painter.galley(pill.center() - g.size() / 2.0, g, colors.text_muted);
        }
    }
    (
        r.on_hover_cursor(egui::CursorIcon::PointingHand),
        on_chevron,
    )
}

// ── Right sidebar ──────────────────────────────────────────────────────

/// A strip of tabs: icon and name, the selected one underlined.
fn tab_strip<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    tabs: &[(T, &str, String)],
    colors: &Palette,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (value, icon, name) in tabs {
            let selected = *current == *value;
            let text = format!("{icon}  {name}");
            let galley = ui.painter().layout_no_wrap(
                text,
                FontId::proportional(12.5),
                if selected {
                    colors.text
                } else {
                    colors.text_muted
                },
            );
            let (rect, r) =
                ui.allocate_exact_size(vec2(galley.size().x + 18.0, 30.0), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, name));
            let painter = ui.painter();
            if r.hovered() && !selected {
                painter.rect_filled(
                    rect.shrink2(vec2(0.0, 3.0)),
                    6.0,
                    mix(colors.surface, colors.text, 0.05),
                );
            }
            painter.galley(rect.center() - galley.size() / 2.0, galley, colors.text);
            if selected {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(rect.left() + 6.0, rect.bottom() - 2.0),
                        pos2(rect.right() - 6.0, rect.bottom()),
                    ),
                    1.0,
                    colors.accent,
                );
            }
            if r.clicked() {
                *current = *value;
            }
        }
    });
}

fn right_sidebar(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    open: &mut bool,
) {
    egui::Panel::right("vyron-right")
        .resizable(true)
        .default_size(300.0)
        .min_size(220.0)
        .frame(panel_frame(colors))
        .show_collapsible(ui, open, |ui| {
            let full = ui.max_rect().expand2(vec2(10.0, 8.0));
            border_line(ui, full.left_top(), full.left_bottom(), colors);
            tab_strip(
                ui,
                &mut wb.right,
                &[
                    (RightView::Ai, icons::SPARKLE, t.ai.to_owned()),
                    (RightView::Docs, icons::BOOK, t.docs.to_owned()),
                    (RightView::Inspector, icons::INSPECT, t.inspector.to_owned()),
                    (RightView::Tools, icons::TOOLS, t.tools.to_owned()),
                ],
                colors,
            );
            ui.add_space(8.0);
            match wb.right {
                RightView::Ai => {
                    ui.label(RichText::new(t.ai_privacy).color(colors.text_muted));
                    coming(ui, t, 8, colors);
                }
                RightView::Docs => {
                    ui.label(RichText::new(t.docs_text).color(colors.text_muted));
                    coming(ui, t, 3, colors);
                }
                RightView::Tools => {
                    ui.label(RichText::new(t.tools_text).color(colors.text_muted));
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

fn bottom_panel(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    open: &mut bool,
) {
    egui::Panel::bottom("vyron-bottom")
        .resizable(true)
        .default_size(190.0)
        .min_size(90.0)
        .frame(Frame::new().fill(colors.surface).inner_margin(Margin {
            left: 10,
            right: 8,
            top: 2,
            bottom: 6,
        }))
        .show_collapsible(ui, open, |ui| {
            let full = ui.max_rect().expand2(vec2(10.0, 2.0));
            border_line(ui, full.left_top(), full.right_top(), colors);
            ui.horizontal(|ui| {
                let problems = format!("{} ({})", t.problems, wb.problems.len());
                tab_strip(
                    ui,
                    &mut wb.bottom,
                    &[
                        (BottomView::Terminal, icons::TERMINAL, t.terminal.to_owned()),
                        (BottomView::Problems, icons::WARNING, problems),
                        (BottomView::Debug, icons::DEBUG, t.debug.to_owned()),
                        (BottomView::Output, icons::OUTPUT, t.output.to_owned()),
                    ],
                    colors,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let hide = t.command(CommandId::ToggleBottomPanel);
                    if icon_button(ui, icons::CLOSE, hide, 24.0, false, colors).clicked() {
                        wb.queue.push(CommandId::ToggleBottomPanel);
                    }
                    if wb.bottom == BottomView::Output
                        && icon_button(ui, icons::CLEAR, t.clear, 24.0, false, colors).clicked()
                    {
                        wb.log.clear();
                    }
                });
            });
            ui.add_space(4.0);
            match wb.bottom {
                BottomView::Terminal => coming(ui, t, 4, colors),
                BottomView::Debug => coming(ui, t, 6, colors),
                BottomView::Problems => {
                    if wb.problems.is_empty() {
                        ui.label(
                            RichText::new(format!("{}  {}", icons::PASS, t.no_problems))
                                .color(colors.success),
                        );
                    }
                    ScrollArea::vertical()
                        .id_salt("vyron-problems")
                        .show(ui, |ui| {
                            for p in &wb.problems {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(icons::WARNING).color(colors.warning));
                                    ui.label(RichText::new(p).color(colors.text));
                                });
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
                        .show_rows(ui, 18.0, lines.len(), |ui, range| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for line in &lines[range] {
                                let (tag, color) = match line.level {
                                    Level::Error => ("ERROR", colors.error),
                                    Level::Warn => ("WARN ", colors.warning),
                                    Level::Info => ("INFO ", colors.info),
                                    _ => ("DEBUG", colors.text_muted),
                                };
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(RichText::new(tag).font(font.clone()).color(color));
                                    ui.label(
                                        RichText::new(&line.message).font(font.clone()).color(
                                            if line.level == Level::Info {
                                                colors.text
                                            } else {
                                                mix(colors.text, color, 0.5)
                                            },
                                        ),
                                    );
                                });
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
            if let Some(view) = &mut wb.nvim {
                let size = wb.nvim_font_size;
                crate::nvim_view::show(ui, view, size);
                return;
            }
            if wb.docs.is_empty() {
                welcome(wb, ui, t, colors);
                return;
            }
            tabs(wb, ui, colors);
            breadcrumbs(wb, ui, colors);
            let Some(index) = wb.active else {
                return;
            };
            let settings = &wb.settings;
            let options = editor::Options {
                font_size: settings.appearance.editor_font_size,
                line_numbers: settings.editor.line_numbers,
                highlight_current_line: settings.editor.highlight_current_line,
                cursor_blink: settings.editor.cursor_blink,
                minimap: settings.editor.minimap,
                indent_guides: settings.editor.indent_guides,
                smooth_caret: settings.editor.smooth_caret,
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
    let height = 38.0;
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(strip, 0.0, colors.surface);
    border_line(ui, strip.left_bottom(), strip.right_bottom(), colors);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(strip)
            .layout(Layout::left_to_right(Align::Center)),
    );
    ScrollArea::horizontal()
        .id_salt("vyron-tabs")
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                for (i, doc) in wb.docs.iter().enumerate() {
                    let selected = wb.active == Some(i);
                    let title = doc.title();
                    let dirty = doc.is_dirty();
                    let font = FontId::proportional(13.0);
                    let galley = ui.painter().layout_no_wrap(
                        title.clone(),
                        font,
                        if selected {
                            colors.text
                        } else {
                            colors.text_muted
                        },
                    );
                    let width = galley.size().x + 70.0;
                    let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                    r.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, &title));
                    let painter = ui.painter();
                    if selected {
                        painter.rect_filled(rect, 0.0, colors.background);
                        painter.rect_filled(
                            Rect::from_min_size(rect.left_top(), vec2(rect.width(), 2.0)),
                            0.0,
                            colors.accent,
                        );
                    } else if r.hovered() {
                        painter.rect_filled(rect, 0.0, mix(colors.surface, colors.text, 0.04));
                    }
                    painter.line_segment(
                        [rect.right_top() + vec2(0.0, 0.0), rect.right_bottom()],
                        Stroke::new(1.0, colors.border),
                    );
                    let tint = language_color(doc.language, colors);
                    let chip = Rect::from_center_size(
                        pos2(rect.left() + 20.0, rect.center().y),
                        vec2(17.0, 13.0),
                    );
                    painter.rect_filled(chip, 3.5, tint.gamma_multiply(0.16));
                    painter.text(
                        chip.center() + vec2(0.0, 0.5),
                        Align2::CENTER_CENTER,
                        badge(doc.language),
                        FontId::monospace(8.0),
                        tint,
                    );
                    painter.galley(
                        pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0),
                        galley,
                        colors.text,
                    );
                    // Close: a dot when there are changes, a cross on hover.
                    let x_rect = Rect::from_center_size(
                        pos2(rect.right() - 18.0, rect.center().y),
                        vec2(20.0, 20.0),
                    );
                    let x = ui.interact(
                        x_rect,
                        Id::unique(("vyron-tab-close", doc.id)),
                        Sense::click(),
                    );
                    let x_label = format!("× {title}");
                    x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &x_label));
                    let painter = ui.painter();
                    if x.hovered() {
                        painter.rect_filled(x_rect, 5.0, mix(colors.surface_alt, colors.text, 0.1));
                    }
                    if dirty && !x.hovered() {
                        painter.circle_filled(x_rect.center(), 4.0, colors.text_muted);
                    } else if selected || r.hovered() || x.hovered() {
                        painter.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::CLOSE,
                            FontId::proportional(13.0),
                            colors.text_muted,
                        );
                    }
                    if x.clicked() {
                        close = Some(i);
                    } else if r.clicked() {
                        activate = Some(i);
                    }
                    if r.middle_clicked() {
                        close = Some(i);
                    }
                }
            });
        });
    if let Some(i) = activate {
        wb.activate(i);
    }
    if let Some(i) = close {
        wb.close(i);
    }
}

/// Where the active document is: project › folders › file.
fn breadcrumbs(wb: &Workbench, ui: &mut Ui, colors: &Palette) {
    let Some(doc) = wb.active_document() else {
        return;
    };
    let mut parts: Vec<String> = Vec::new();
    match (&doc.path, &wb.tree) {
        (Some(path), Some(tree)) if path.starts_with(tree.root()) => {
            parts.push(tree.name());
            if let Ok(rel) = path.strip_prefix(tree.root()) {
                parts.extend(rel.iter().map(|p| p.to_string_lossy().into_owned()));
            }
        }
        (Some(path), _) => {
            parts.extend(
                path.iter()
                    .rev()
                    .take(3)
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev(),
            );
        }
        (None, _) => parts.push(doc.title()),
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let mut x = rect.left() + 14.0;
    let y = rect.center().y;
    let last = parts.len().saturating_sub(1);
    for (i, part) in parts.iter().enumerate() {
        let color = if i == last {
            colors.text
        } else {
            colors.text_muted
        };
        if i == last {
            let tint = language_color(doc.language, colors);
            painter.text(
                pos2(x, y),
                Align2::LEFT_CENTER,
                "●",
                FontId::proportional(9.0),
                tint,
            );
            x += 12.0;
        }
        let g = painter.layout_no_wrap(part.clone(), FontId::proportional(12.0), color);
        painter.galley(pos2(x, y - g.size().y / 2.0), g.clone(), color);
        x += g.size().x;
        if i != last {
            painter.text(
                pos2(x + 8.0, y),
                Align2::CENTER_CENTER,
                icons::CHEVRON_RIGHT,
                FontId::proportional(11.0),
                mix(colors.text_muted, colors.background, 0.3),
            );
            x += 16.0;
        }
    }
}

fn welcome(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    // A glow behind the logo.
    let rect = ui.max_rect();
    let glow_center = pos2(
        rect.center().x,
        rect.top() + (rect.height() * 0.2).clamp(90.0, 170.0),
    );
    for (r, a) in [(280.0, 5u8), (200.0, 7), (130.0, 9), (80.0, 11)] {
        ui.painter().circle_filled(
            glow_center,
            r,
            Color32::from_rgba_unmultiplied(
                colors.accent.r(),
                colors.accent.g(),
                colors.accent.b(),
                a,
            ),
        );
    }
    ScrollArea::vertical()
        .id_salt("vyron-welcome")
        .show(ui, |ui| {
            let width = ui.available_width().min(900.0);
            let margin = ((ui.available_width() - width) / 2.0).max(16.0);
            ui.add_space((ui.available_height() * 0.08).clamp(20.0, 70.0));
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
                logo(ui.painter(), r.center(), 76.0, colors);
                ui.add_space(10.0);
                ui.label(
                    RichText::new(vyron_core::NAME)
                        .font(strong(46.0))
                        .color(colors.text)
                        .extra_letter_spacing(6.0),
                );
                ui.label(
                    RichText::new(vyron_core::TAGLINE)
                        .size(19.0)
                        .color(colors.text_muted),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let text = format!("v{}  ·  {}", vyron_core::VERSION, t.welcome_phase);
                    let galley = ui.painter().layout_no_wrap(
                        text.clone(),
                        FontId::proportional(11.5),
                        colors.text_muted,
                    );
                    let w = galley.size().x + 24.0;
                    ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                    pill(
                        ui,
                        &text,
                        mix(colors.surface_alt, colors.accent, 0.12),
                        mix(colors.text_muted, colors.text, 0.3),
                    );
                });
            });
            ui.add_space(30.0);
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_max_width(width);
                    let wide = width > 640.0;
                    if wide {
                        ui.columns(2, |cols| {
                            start_card(wb, &mut cols[0], t, colors);
                            cols[0].add_space(12.0);
                            tips(&mut cols[0], t, colors);
                            side_cards(wb, &mut cols[1], t, colors);
                        });
                    } else {
                        start_card(wb, ui, t, colors);
                        ui.add_space(12.0);
                        side_cards(wb, ui, t, colors);
                        ui.add_space(12.0);
                        tips(ui, t, colors);
                    }
                });
            });
            ui.add_space(24.0);
        });
}

/// The first steps: new file, open, palette, settings.
fn start_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_start, colors);
        ui.add_space(6.0);
        for (c, icon, tint) in [
            (CommandId::NewFile, icons::NEW_FILE, colors.accent),
            (CommandId::OpenFile, icons::FILES, colors.info),
            (CommandId::OpenFolder, icons::FOLDER_OPENED, colors.success),
            (CommandId::CommandPalette, icons::SEARCH, colors.warning),
            (
                CommandId::OpenSettings,
                icons::SETTINGS,
                mix(colors.accent, colors.info, 0.5),
            ),
        ] {
            let shortcut = wb.keymap.label(c).map(str::to_owned);
            if action_row(ui, icon, tint, t.command(c), shortcut.as_deref(), colors).clicked() {
                wb.queue.push(c);
            }
        }
    });
}

/// The recent folders and the tools found.
fn side_cards(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_recent, colors);
        ui.add_space(6.0);
        recent_list(wb, ui, t, colors);
    });
    ui.add_space(12.0);
    environment_card(wb, ui, t, colors);
}

/// Three tips for a first time.
fn tips(ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_tips, colors);
        ui.add_space(6.0);
        for tip in [t.tip_palette, t.tip_settings, t.tip_neovim] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::LIGHTBULB).color(colors.warning));
                ui.add(
                    egui::Label::new(RichText::new(tip).size(12.5).color(colors.text_muted)).wrap(),
                );
            });
        }
    });
}

/// Neovim and VS Code, as VYRON found them.
fn environment_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_tools, colors);
        ui.add_space(8.0);
        let found = wb.nvim_program().map(Path::to_path_buf);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(icons::NEOVIM)
                    .size(22.0)
                    .color(if found.is_some() {
                        colors.success
                    } else {
                        colors.text_muted
                    }),
            );
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Neovim")
                        .font(strong(13.5))
                        .color(colors.text),
                );
                let text = if found.is_some() {
                    t.welcome_neovim_found
                } else {
                    t.welcome_neovim_missing
                };
                ui.add(
                    egui::Label::new(RichText::new(text).size(12.0).color(colors.text_muted))
                        .wrap(),
                );
            });
        });
        if found.is_some() {
            ui.add_space(6.0);
            let on = wb.neovim_running();
            let text = if on { t.disable } else { t.enable };
            let label = format!("{}  {text}", icons::NEOVIM);
            if ui
                .add(
                    Button::new(RichText::new(label).color(colors.accent_text))
                        .fill(if on {
                            colors.surface_alt
                        } else {
                            colors.success.gamma_multiply(0.8)
                        })
                        .corner_radius(8.0),
                )
                .on_hover_text(t.command(CommandId::ToggleNeovim))
                .clicked()
            {
                wb.queue.push(CommandId::ToggleNeovim);
            }
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        let vscode = wb.vscode_file();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(icons::CODE)
                    .size(20.0)
                    .color(if vscode.is_some() {
                        colors.info
                    } else {
                        colors.text_muted
                    }),
            );
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Visual Studio Code")
                        .font(strong(13.5))
                        .color(colors.text),
                );
                let text = if vscode.is_some() {
                    t.welcome_vscode_found
                } else {
                    t.welcome_vscode_none
                };
                ui.add(
                    egui::Label::new(RichText::new(text).size(12.0).color(colors.text_muted))
                        .wrap(),
                );
            });
        });
    });
}

// ── Command palette ────────────────────────────────────────────────────

/// The menu a command belongs to, shown before its name.
fn category_of(command: CommandId, t: &'static Strings) -> &'static str {
    match command.id().split('.').next().unwrap_or_default() {
        "file" => t.menu_file,
        "edit" => t.menu_edit,
        "view" => t.menu_view,
        "explorer" => t.explorer,
        _ => vyron_core::NAME,
    }
}

fn palette(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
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
    // The rest of the window steps back.
    egui::Area::new(Id::unique("vyron-palette-veil"))
        .order(Order::Middle)
        .fixed_pos(pos2(0.0, 0.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(70));
        });
    egui::Area::new(Id::unique("vyron-palette"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 64.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.2)))
                .corner_radius(14)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(620.0_f32.min(ctx.content_rect().width() - 40.0));
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(icons::SEARCH)
                                .size(16.0)
                                .color(colors.text_muted),
                        );
                        let before = state.query.clone();
                        let r = ui.add(
                            TextEdit::singleline(&mut state.query)
                                .hint_text(t.palette_hint)
                                .font(FontId::proportional(15.5))
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(4, 8))
                                .id(Id::unique("vyron-palette-query")),
                        );
                        r.request_focus();
                        if state.query != before {
                            state.selected = 0;
                        }
                    });
                    let sep = ui.available_rect_before_wrap();
                    border_line(
                        ui,
                        pos2(sep.left() - 8.0, sep.top()),
                        pos2(sep.right() + 8.0, sep.top()),
                        colors,
                    );
                    ui.add_space(6.0);
                    if found.is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new(t.no_results).color(colors.text_muted));
                        ui.add_space(6.0);
                    }
                    ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        for (i, command) in found.iter().enumerate() {
                            let selected = i == state.selected;
                            let name = t.command(*command);
                            let (rect, r) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 32.0),
                                Sense::click(),
                            );
                            r.widget_info(|| {
                                WidgetInfo::selected(Role::Button, true, selected, name)
                            });
                            let painter = ui.painter();
                            if selected {
                                painter.rect_filled(
                                    rect,
                                    8.0,
                                    mix(colors.surface, colors.accent, 0.2),
                                );
                                painter.rect_filled(
                                    Rect::from_min_size(
                                        rect.left_top() + vec2(0.0, 8.0),
                                        vec2(2.5, 16.0),
                                    ),
                                    1.5,
                                    colors.accent,
                                );
                            } else if r.hovered() {
                                painter.rect_filled(
                                    rect,
                                    8.0,
                                    mix(colors.surface, colors.text, 0.05),
                                );
                            }
                            let category = category_of(*command, t);
                            let cat = painter.layout_no_wrap(
                                format!("{category}:"),
                                FontId::proportional(13.0),
                                colors.text_muted,
                            );
                            let x = rect.left() + 14.0;
                            painter.galley(
                                pos2(x, rect.center().y - cat.size().y / 2.0),
                                cat.clone(),
                                colors.text_muted,
                            );
                            painter.text(
                                pos2(x + cat.size().x + 6.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                name,
                                FontId::proportional(13.5),
                                colors.text,
                            );
                            if let Some(label) = wb.keymap.label(*command) {
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink2(vec2(10.0, 7.0)))
                                        .layout(Layout::right_to_left(Align::Center)),
                                );
                                child.spacing_mut().item_spacing.x = 3.0;
                                for cap in chrome::split_caps(label).into_iter().rev() {
                                    chrome::keycap(&mut child, &cap, colors);
                                }
                            }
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

// ── Settings ───────────────────────────────────────────────────────────

/// Lays out the rows of the settings, and filters them by the search.
struct Rows<'a> {
    search: String,
    category: Category,
    colors: &'a Palette,
    shown: usize,
}

impl Rows<'_> {
    fn visible(&self, category: Category, words: &[&str]) -> bool {
        if self.search.is_empty() {
            let key = words.last().copied().unwrap_or_default();
            return category == self.category
                || (self.category == Category::Common && COMMON.contains(&key));
        }
        words
            .iter()
            .any(|w| w.to_lowercase().contains(&self.search))
    }

    /// One setting: its title, what it does, its key, and its control on the right.
    fn row(
        &mut self,
        ui: &mut Ui,
        category: Category,
        title: &str,
        description: &str,
        key: &str,
        control: impl FnOnce(&mut Ui),
    ) {
        if !self.visible(category, &[title, description, key]) {
            return;
        }
        self.shown += 1;
        let colors = self.colors;
        Frame::new()
            .fill(mix(colors.surface, colors.surface_alt, 0.5))
            .stroke(Stroke::new(1.0, mix(colors.border, colors.surface, 0.4)))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let control_width = (ui.available_width() * 0.42).clamp(150.0, 300.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - control_width - 12.0).max(120.0));
                        ui.label(RichText::new(title).font(strong(13.5)).color(colors.text));
                        ui.add(
                            egui::Label::new(
                                RichText::new(description)
                                    .size(12.0)
                                    .color(colors.text_muted),
                            )
                            .wrap(),
                        );
                        ui.label(RichText::new(key).monospace().size(11.0).color(mix(
                            colors.text_muted,
                            colors.accent,
                            0.35,
                        )));
                    });
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.set_width(control_width);
                        control(ui);
                    });
                });
            });
        ui.add_space(6.0);
    }
}

fn preferences(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(mut prefs) = wb.preferences.take() else {
        return;
    };
    if prefs.base != wb.user {
        let (category, search) = (prefs.category, prefs.search.clone());
        prefs = Preferences::new(&wb.user);
        prefs.category = category;
        prefs.search = search;
    }
    let mut open = true;
    let mut open_file = false;
    let mut open_vscode = false;
    let themes: Vec<String> = wb.themes.all().iter().map(|t| t.name.clone()).collect();
    let nvim_program = wb.nvim_program().map(Path::to_path_buf);
    let vscode = wb.vscode_file().map(Path::to_path_buf);
    let sources = wb.sources().to_vec();
    let has_paths = wb.paths.is_some();
    let screen = ctx.content_rect();
    let size = vec2(
        (screen.width() - 80.0).clamp(360.0, 960.0),
        (screen.height() - 150.0).clamp(260.0, 640.0),
    );
    egui::Window::new(t.settings_title)
        .id(Id::unique("vyron-preferences"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .fixed_size(size)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            Frame::window(&ctx.global_style())
                .fill(colors.surface)
                .inner_margin(Margin::same(10)),
        )
        .show(ctx, |ui| {
            let height = size.y;
            ui.horizontal_top(|ui| {
                // Left: search and the parts.
                Frame::new()
                    .fill(mix(colors.surface, colors.background, 0.5))
                    .corner_radius(10)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(196.0);
                        ui.set_min_height(height);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icons::SEARCH).color(colors.text_muted));
                                ui.add(
                                    TextEdit::singleline(&mut prefs.search)
                                        .hint_text(t.settings_search)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                            ui.add_space(10.0);
                            for category in Category::ALL {
                                let selected =
                                    prefs.search.is_empty() && prefs.category == category;
                                let (rect, r) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 32.0),
                                    Sense::click(),
                                );
                                let name = category.name(t);
                                r.widget_info(|| {
                                    WidgetInfo::selected(Role::Tab, true, selected, name)
                                });
                                let painter = ui.painter();
                                if selected {
                                    painter.rect_filled(
                                        rect,
                                        8.0,
                                        mix(colors.surface, colors.accent, 0.18),
                                    );
                                    painter.rect_filled(
                                        Rect::from_min_size(
                                            rect.left_top() + vec2(0.0, 8.0),
                                            vec2(2.5, 16.0),
                                        ),
                                        1.5,
                                        colors.accent,
                                    );
                                } else if r.hovered() {
                                    painter.rect_filled(
                                        rect,
                                        8.0,
                                        mix(colors.surface, colors.text, 0.05),
                                    );
                                }
                                painter.text(
                                    rect.left_center() + vec2(14.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    category.icon(),
                                    FontId::proportional(15.0),
                                    if selected {
                                        colors.accent
                                    } else {
                                        colors.text_muted
                                    },
                                );
                                painter.text(
                                    rect.left_center() + vec2(38.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    name,
                                    FontId::proportional(13.0),
                                    if selected {
                                        colors.text
                                    } else {
                                        mix(colors.text, colors.text_muted, 0.4)
                                    },
                                );
                                if r.clicked() {
                                    prefs.category = category;
                                    prefs.search.clear();
                                }
                            }
                            ui.add_space(14.0);
                            if has_paths && !sources.is_empty() {
                                section_title(ui, t.sources, colors);
                                ui.add_space(2.0);
                                for source in &sources {
                                    let name = source
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    ui.label(
                                        RichText::new(format!("{}  {name}", icons::CHECK))
                                            .size(11.5)
                                            .color(colors.success),
                                    )
                                    .on_hover_text(source.display().to_string());
                                }
                            }
                        });
                    });
                // Right: the settings.
                ui.vertical(|ui| {
                    ui.set_min_height(height);
                    ui.set_max_height(height);
                    ScrollArea::vertical()
                        .id_salt("vyron-settings-rows")
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(18, 14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let search = prefs.search.trim().to_lowercase();
                                    if search.is_empty() {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(prefs.category.icon())
                                                    .size(20.0)
                                                    .color(colors.accent),
                                            );
                                            ui.label(
                                                RichText::new(prefs.category.name(t))
                                                    .font(strong(20.0))
                                                    .color(colors.text),
                                            );
                                        });
                                        ui.add_space(10.0);
                                    }
                                    let mut rows = Rows {
                                        search,
                                        category: prefs.category,
                                        colors,
                                        shown: 0,
                                    };
                                    settings_rows(
                                        ui,
                                        &mut rows,
                                        &mut prefs,
                                        t,
                                        &themes,
                                        nvim_program.as_deref(),
                                        vscode.as_deref(),
                                        &mut open_vscode,
                                    );
                                    if rows.shown == 0 {
                                        ui.label(
                                            RichText::new(t.no_results).color(colors.text_muted),
                                        );
                                    }
                                    ui.add_space(12.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(t.settings_file_hint)
                                                .size(12.0)
                                                .color(colors.text_muted),
                                        );
                                        if has_paths
                                            && ui
                                                .button(format!(
                                                    "{}  {}",
                                                    icons::LINK,
                                                    t.open_settings_file
                                                ))
                                                .clicked()
                                        {
                                            open_file = true;
                                        }
                                    });
                                });
                        });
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
    if open_vscode && let Some(path) = vscode {
        wb.open_path(path);
    }
    if open {
        wb.preferences = Some(prefs);
    }
}

fn toggle(ui: &mut Ui, on: &mut bool, colors: &Palette) {
    chrome::switch(ui, on, colors);
}

#[allow(clippy::too_many_arguments)]
fn settings_rows(
    ui: &mut Ui,
    rows: &mut Rows,
    prefs: &mut Preferences,
    t: &'static Strings,
    themes: &[String],
    nvim_program: Option<&Path>,
    vscode: Option<&Path>,
    open_vscode: &mut bool,
) {
    use Category as C;
    let colors = rows.colors;
    let d = &mut prefs.draft;
    // Appearance.
    rows.row(
        ui,
        C::Appearance,
        t.theme,
        t.d_theme,
        "appearance.theme",
        |ui| {
            egui::ComboBox::from_id_salt("vyron-theme")
                .selected_text(d.appearance.theme.clone())
                .show_ui(ui, |ui| {
                    for name in themes {
                        ui.selectable_value(&mut d.appearance.theme, name.clone(), name);
                    }
                });
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.interface_language,
        t.d_locale,
        "appearance.locale",
        |ui| {
            let current = d
                .appearance
                .locale
                .map(Locale::native_name)
                .unwrap_or(t.system_language);
            egui::ComboBox::from_id_salt("vyron-locale")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.appearance.locale, None, t.system_language);
                    for l in Locale::ALL {
                        ui.selectable_value(&mut d.appearance.locale, Some(l), l.native_name());
                    }
                });
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.ui_scale,
        t.d_ui_scale,
        "appearance.ui_scale",
        |ui| {
            ui.add(egui::Slider::new(&mut d.appearance.ui_scale, 0.5..=3.0).step_by(0.05));
        },
    );
    rows.row(
        ui,
        C::Appearance,
        t.font_size,
        t.d_font_size,
        "appearance.editor_font_size",
        |ui| {
            ui.add(egui::Slider::new(&mut d.appearance.editor_font_size, 8.0..=48.0).step_by(1.0));
        },
    );
    // Editor.
    rows.row(
        ui,
        C::Editor,
        t.tab_size,
        t.d_tab_size,
        "editor.tab_size",
        |ui| {
            ui.add(egui::DragValue::new(&mut d.editor.tab_size).range(1..=16));
        },
    );
    rows.row(
        ui,
        C::Editor,
        t.insert_spaces,
        t.d_insert_spaces,
        "editor.insert_spaces",
        |ui| toggle(ui, &mut d.editor.insert_spaces, colors),
    );
    rows.row(
        ui,
        C::Editor,
        t.line_numbers,
        t.d_line_numbers,
        "editor.line_numbers",
        |ui| toggle(ui, &mut d.editor.line_numbers, colors),
    );
    rows.row(
        ui,
        C::Editor,
        t.highlight_line,
        t.d_highlight,
        "editor.highlight_current_line",
        |ui| toggle(ui, &mut d.editor.highlight_current_line, colors),
    );
    rows.row(
        ui,
        C::Editor,
        t.cursor_blink,
        t.d_cursor_blink,
        "editor.cursor_blink",
        |ui| toggle(ui, &mut d.editor.cursor_blink, colors),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_minimap,
        t.d_minimap,
        "editor.minimap",
        |ui| toggle(ui, &mut d.editor.minimap, colors),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_guides,
        t.d_guides,
        "editor.indent_guides",
        |ui| toggle(ui, &mut d.editor.indent_guides, colors),
    );
    rows.row(
        ui,
        C::Editor,
        t.l_smooth_caret,
        t.d_smooth_caret,
        "editor.smooth_caret",
        |ui| toggle(ui, &mut d.editor.smooth_caret, colors),
    );
    // Files.
    rows.row(
        ui,
        C::Files,
        t.large_file_limit,
        t.d_large_file,
        "files.large_file_mb",
        |ui| {
            ui.add(
                egui::DragValue::new(&mut d.files.large_file_mb)
                    .range(1..=4096)
                    .suffix(" MB"),
            );
        },
    );
    rows.row(
        ui,
        C::Files,
        t.final_newline,
        t.d_final_newline,
        "files.insert_final_newline",
        |ui| toggle(ui, &mut d.files.insert_final_newline, colors),
    );
    rows.row(
        ui,
        C::Files,
        t.trim_whitespace,
        t.d_trim,
        "files.trim_trailing_whitespace",
        |ui| toggle(ui, &mut d.files.trim_trailing_whitespace, colors),
    );
    let exclude = &mut prefs.exclude;
    rows.row(
        ui,
        C::Files,
        t.excluded,
        t.d_exclude,
        "files.exclude",
        |ui| {
            if ui
                .add(
                    TextEdit::multiline(exclude)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .code_editor(),
                )
                .changed()
            {
                d.files.exclude = exclude
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
        },
    );
    // Explorer.
    let nest = &mut d.explorer.file_nesting;
    rows.row(
        ui,
        C::Explorer,
        t.l_nesting,
        t.d_nesting,
        "explorer.file_nesting.enabled",
        |ui| toggle(ui, &mut nest.enabled, colors),
    );
    rows.row(
        ui,
        C::Explorer,
        t.l_nesting_expand,
        t.d_nesting_expand,
        "explorer.file_nesting.expand",
        |ui| toggle(ui, &mut nest.expand, colors),
    );
    if rows.visible(
        C::Explorer,
        &[t.l_patterns, t.d_patterns, "explorer.file_nesting.patterns"],
    ) {
        rows.shown += 1;
        let colors = rows.colors;
        Frame::new()
            .fill(mix(colors.surface, colors.surface_alt, 0.5))
            .stroke(Stroke::new(1.0, mix(colors.border, colors.surface, 0.4)))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(t.l_patterns)
                        .font(strong(13.5))
                        .color(colors.text),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(t.d_patterns)
                            .size(12.0)
                            .color(colors.text_muted),
                    )
                    .wrap(),
                );
                ui.label(
                    RichText::new("explorer.file_nesting.patterns")
                        .monospace()
                        .size(11.0)
                        .color(mix(colors.text_muted, colors.accent, 0.35)),
                );
                ui.add_space(6.0);
                let mut remove = None;
                let mut changed = false;
                let width = ui.available_width();
                for (i, (key, value)) in prefs.patterns.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(
                                TextEdit::singleline(key)
                                    .desired_width((width * 0.28).clamp(90.0, 200.0))
                                    .font(egui::TextStyle::Monospace),
                            )
                            .changed();
                        ui.label(RichText::new(icons::ARROW_RIGHT).color(colors.text_muted));
                        changed |= ui
                            .add(
                                TextEdit::singleline(value)
                                    .desired_width((ui.available_width() - 34.0).max(120.0))
                                    .font(egui::TextStyle::Monospace),
                            )
                            .changed();
                        if icon_button(ui, icons::CLOSE, t.clear, 22.0, false, colors).clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    prefs.patterns.remove(i);
                    changed = true;
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("{}  {}", icons::ADD, t.add_rule))
                        .clicked()
                    {
                        prefs
                            .patterns
                            .push(("*.ext".into(), "${capture}.other".into()));
                        changed = true;
                    }
                    if ui.button(format!("{}  {}", icons::SYNC, t.reset)).clicked() {
                        let defaults = vyron_settings::FileNesting::default().patterns;
                        prefs.patterns = defaults.into_iter().collect();
                        changed = true;
                    }
                });
                if changed {
                    prefs.draft.explorer.file_nesting.patterns = prefs
                        .patterns
                        .iter()
                        .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
                        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                        .collect();
                }
            });
        ui.add_space(6.0);
    }
    let d = &mut prefs.draft;
    // Neovim.
    rows.row(
        ui,
        C::Neovim,
        t.l_nvim_enabled,
        t.d_nvim_enabled,
        "neovim.enabled",
        |ui| toggle(ui, &mut d.neovim.enabled, colors),
    );
    let colors = rows.colors;
    rows.row(
        ui,
        C::Neovim,
        t.l_nvim_path,
        t.d_nvim_path,
        "neovim.path",
        |ui| {
            ui.add(
                TextEdit::singleline(&mut d.neovim.path)
                    .hint_text("nvim")
                    .desired_width(f32::INFINITY),
            );
            let (text, color) = match nvim_program {
                Some(p) => (fill(t.found, &[&p.display()]), colors.success),
                None => (t.not_found.to_owned(), colors.warning),
            };
            ui.add(egui::Label::new(RichText::new(text).size(11.5).color(color)).wrap());
        },
    );
    let args = &mut prefs.args;
    rows.row(
        ui,
        C::Neovim,
        t.l_nvim_args,
        t.d_nvim_args,
        "neovim.args",
        |ui| {
            if ui
                .add(
                    TextEdit::singleline(args)
                        .hint_text("--clean")
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace),
                )
                .changed()
            {
                d.neovim.args = args.split_whitespace().map(str::to_owned).collect();
            }
        },
    );
    rows.row(
        ui,
        C::Neovim,
        t.l_neovide,
        t.d_neovide,
        "neovim.neovide_compatible",
        |ui| toggle(ui, &mut d.neovim.neovide_compatible, colors),
    );
    // VS Code.
    rows.row(
        ui,
        C::VsCode,
        t.l_vscode,
        t.d_vscode,
        "vscode.import",
        |ui| {
            toggle(ui, &mut d.vscode.import, colors);
            let (text, color) = match vscode {
                Some(p) => (fill(t.found, &[&p.display()]), colors.success),
                None => (t.welcome_vscode_none.to_owned(), colors.text_muted),
            };
            ui.add(egui::Label::new(RichText::new(text).size(11.5).color(color)).wrap());
            if vscode.is_some() && ui.button(t.open_vscode_settings).clicked() {
                *open_vscode = true;
            }
        },
    );
    // Layout.
    for (command, key, value) in [
        (
            CommandId::ToggleLeftSidebar,
            "layout.left_sidebar",
            &mut d.layout.left_sidebar,
        ),
        (
            CommandId::ToggleRightSidebar,
            "layout.right_sidebar",
            &mut d.layout.right_sidebar,
        ),
        (
            CommandId::ToggleBottomPanel,
            "layout.bottom_panel",
            &mut d.layout.bottom_panel,
        ),
    ] {
        rows.row(ui, C::Layout, t.command(command), "", key, |ui| {
            toggle(ui, value, colors)
        });
    }
    // Shortcuts.
    for (i, command) in CommandId::ALL.into_iter().enumerate() {
        let key = format!("keybindings.\"{}\"", command.id());
        let text = &mut prefs.shortcuts[i];
        rows.row(
            ui,
            C::Shortcuts,
            t.command(command),
            t.d_shortcuts,
            &key,
            |ui| {
                let valid = text.is_empty() || text.parse::<vyron_core::Shortcut>().is_ok();
                let r = ui.add(
                    TextEdit::singleline(text)
                        .desired_width(160.0)
                        .font(egui::TextStyle::Monospace)
                        .text_color(if valid { colors.text } else { colors.error }),
                );
                if r.changed() && valid {
                    let default = command.default_shortcut().unwrap_or_default();
                    if text.as_str() == default {
                        d.keybindings.remove(command.id());
                    } else {
                        d.keybindings.insert(command.id().to_owned(), text.clone());
                    }
                }
            },
        );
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
            ui.set_width(340.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                logo(ui.painter(), r.center(), 56.0, colors);
                ui.label(
                    RichText::new(vyron_core::NAME)
                        .font(strong(30.0))
                        .color(colors.text)
                        .extra_letter_spacing(4.0),
                );
                ui.label(
                    RichText::new(format!(
                        "{} · v{}",
                        vyron_core::TAGLINE,
                        vyron_core::VERSION
                    ))
                    .color(colors.text_muted),
                );
                ui.add_space(8.0);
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
