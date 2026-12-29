//! What is around the editor: activity bar, sidebars, bottom panel.

use super::*;

/// The widest a side panel can be: a share of the window, so that the
/// editor keeps the most of a small screen, both panels open.
pub(super) fn side_panel_max(ui: &Ui, min: f32) -> f32 {
    (ui.ctx().content_rect().width() * SIDE_PANEL_SHARE).max(min)
}

/// The share of the window a side panel can take.
pub(super) const SIDE_PANEL_SHARE: f32 = 0.25;

pub(super) fn activity_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::left("vyron-activity")
        .exact_size(52.0)
        .resizable(false)
        .frame(Frame::new().inner_margin(Margin::symmetric(0, 2)))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let extensions = wb.app.extensions.title(t);
            let updates = extensions != t.extensions;
            let views = [
                (LeftView::Explorer, icons::FILES, t.explorer),
                (LeftView::Search, icons::SEARCH, t.search),
                (LeftView::Git, icons::SOURCE_CONTROL, t.git),
                (LeftView::Extensions, icons::EXTENSIONS, &extensions),
                (LeftView::Projects, icons::PROJECTS, t.projects),
            ];
            let activity = |ui: &mut Ui, icon: &str, name: &str, selected: bool| {
                let (rect, r) = ui.allocate_exact_size(vec2(52.0, 44.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
                let painter = ui.painter();
                let hovered = r.hovered();
                let pill = Rect::from_center_size(rect.center(), vec2(40.0, 38.0));
                if selected {
                    painter.rect_filled(pill, 11.0, mix(colors.base, colors.accent, 0.2));
                } else if hovered {
                    painter.rect_filled(pill, 11.0, mix(colors.base, colors.text, 0.06));
                }
                let color = if selected {
                    mix(colors.accent, colors.text, 0.35)
                } else if hovered {
                    mix(colors.text_muted, colors.text, 0.6)
                } else {
                    mix(colors.text_muted, colors.base, 0.15)
                };
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(20.0),
                    color,
                );
                r.on_hover_text(name)
            };
            for (view, icon, name) in views {
                let selected = wb.layout.left == view && wb.config.settings.layout.left_sidebar;
                let r = activity(ui, icon, name, selected);
                if view == LeftView::Extensions && updates {
                    let at = r.rect.center() + vec2(11.0, -10.0);
                    ui.painter().circle_filled(at, 4.0, colors.accent);
                }
                if r.clicked() {
                    if selected {
                        wb.queue.push(CommandId::ToggleLeftSidebar);
                    } else {
                        wb.layout.left = view;
                        if !wb.config.settings.layout.left_sidebar {
                            wb.queue.push(CommandId::ToggleLeftSidebar);
                        }
                    }
                }
            }
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(4.0);
                let open = wb.config.preferences.is_some();
                if activity(ui, icons::SETTINGS, t.settings_title, open).clicked() {
                    wb.queue.push(CommandId::OpenSettings);
                }
                let label = t.command(CommandId::TakeBreak);
                if activity(ui, icons::COFFEE, label, false).clicked() {
                    wb.queue.push(CommandId::TakeBreak);
                }
            });
        });
}

pub(super) fn sidebar_header(
    ui: &mut Ui,
    title: &str,
    colors: &Palette,
    actions: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.add_space(4.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 2.0);
            actions(ui);
            // The title takes what the buttons leave, cut short if needed.
            ui.add_space(gap);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                section_title(ui, title, colors);
            });
        });
    });
}

pub(super) fn left_sidebar(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    open: &mut bool,
) {
    egui::Panel::left("vyron-sidebar")
        .resizable(true)
        .default_size(276.0)
        .min_size(190.0)
        .max_size(side_panel_max(ui, 190.0))
        .frame(island(colors.surface, colors, Margin::symmetric(8, 8)))
        .show_collapsible(ui, open, |ui| match wb.layout.left {
            LeftView::Explorer => explorer(wb, ui, t, colors),
            LeftView::Search => {
                sidebar_header(ui, t.search, colors, |_| {});
                crate::project::search_view(wb, ui, t, colors);
            }
            LeftView::Git => {
                sidebar_header(ui, t.git, colors, |ui| {
                    crate::git::header_actions(wb, ui, t, colors);
                });
                crate::git::sidebar(wb, ui, t, colors);
            }
            LeftView::Extensions => crate::extensions::sidebar(wb, ui, t, colors),
            LeftView::Projects => {
                sidebar_header(ui, t.projects, colors, |_| {});
                recent_list(wb, ui, t, colors);
            }
        });
}

/// A strip of tabs: icon and name, the selected one underlined. They have
/// `room` for them.
pub(super) fn tab_strip<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    tabs: &[(T, &str, String)],
    room: f32,
    colors: &Palette,
) -> bool {
    let mut changed = false;
    // When the names do not all fit, every tab shows its icon alone, and
    // its name on hover: the tabs stay in place whichever is chosen.
    let width = |text: String| {
        ui.painter()
            .layout_no_wrap(text, FontId::proportional(12.5), colors.text)
            .size()
            .x
            + 18.0
    };
    let full: f32 = tabs
        .iter()
        .map(|(_, icon, name)| width(format!("{icon}  {name}")) + 2.0)
        .sum();
    let compact = full > room;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (value, icon, name) in tabs {
            let selected = *current == *value;
            let short = compact;
            let text = if short {
                (*icon).to_owned()
            } else {
                format!("{icon}  {name}")
            };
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
            let r = if short { r.on_hover_text(name) } else { r };
            if r.clicked() && !selected {
                *current = *value;
                changed = true;
            }
        }
    });
    changed
}

pub(super) fn right_sidebar(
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
        .max_size(side_panel_max(ui, 220.0))
        .frame(island(colors.surface, colors, Margin::symmetric(10, 8)))
        .show_collapsible(ui, open, |ui| {
            // The panel keeps its width whichever view it shows.
            ui.set_min_width(ui.available_width());
            let room = ui.available_width();
            let mut tabs = vec![
                (RightView::Outline, icons::OUTLINE, t.outline.to_owned()),
                (RightView::Ai, icons::SPARKLE, t.ai.to_owned()),
                (RightView::Docs, icons::BOOK, t.docs.to_owned()),
                (RightView::Inspector, icons::INSPECT, t.inspector.to_owned()),
                (RightView::Tools, icons::TOOLS, t.tools.to_owned()),
            ];
            if !wb.app.extensions.shown.is_empty() {
                let name = t.ext_panel.to_owned();
                tabs.push((RightView::Extension, icons::EXTENSIONS, name));
            } else if wb.layout.right == RightView::Extension {
                wb.layout.right = RightView::Outline;
            }
            let changed = tab_strip(ui, &mut wb.layout.right, &tabs, room, colors);
            // Only the assistant takes the keyboard: the code keeps it.
            if changed && wb.layout.right != RightView::Ai {
                wb.focus_editor = wb.active.is_some();
            }
            ui.add_space(8.0);
            match wb.layout.right {
                RightView::Ai => crate::ai::view(wb, ui, t, colors),
                RightView::Docs => {
                    ui.label(RichText::new(t.docs_text).color(colors.text_muted));
                }
                RightView::Tools => {
                    ui.label(RichText::new(t.tools_text).color(colors.text_muted));
                }
                RightView::Inspector => inspector(wb, ui, t, colors),
                RightView::Outline => crate::outline::view(wb, ui, t, colors),
                RightView::Extension => crate::extensions::panel(wb, ui, t, colors),
            }
        });
}

pub(super) fn inspector(wb: &Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some(doc) = wb.active_document() else {
        ui.label(RichText::new(t.no_document).color(colors.text_muted));
        return;
    };
    // The path: relative to the project, wrapped, so a long path never
    // widens the panel; the whole path on hover.
    let (shown, full) = match &doc.path {
        Some(p) => {
            let full = wb.shown_path(p);
            let relative = wb
                .explorer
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
            row(ui, t.size, t.size(doc.buffer.rope().len_bytes() as u64));
            row(ui, t.lines, doc.buffer.rope().len_lines().to_string());
            row(ui, t.encoding, doc.encoding.to_string());
            row(ui, t.line_ending, doc.line_ending.to_string());
            row(ui, t.language, doc.language.name().to_owned());
        });
}

pub(super) fn bottom_panel(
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
        .frame(island(
            colors.surface,
            colors,
            Margin {
                left: 10,
                right: 8,
                top: 4,
                bottom: 6,
            },
        ))
        .show_collapsible(ui, open, |ui| {
            ui.horizontal(|ui| {
                // The names of the tabs leave their room to the buttons, as
                // wide as they were for this view.
                let buttons = ui
                    .scope_id()
                    .with(("vyron-bottom-buttons", wb.layout.bottom));
                let taken: Option<f32> = ui.data(|d| d.get_temp(buttons));
                let whole = ui.available_width();
                // The terminal says what it wants: it gives way when the names
                // of the views are wide, and they would never be cut.
                let room = whole
                    - match wb.layout.bottom {
                        BottomView::Terminal => crate::terminal::head_width(wb, ui, t),
                        _ => taken.unwrap_or(0.0),
                    };
                let (e, w) = wb.language.lsp.counts();
                let problems = format!("{} ({})", t.problems, wb.config.problems.len() + e + w);
                tab_strip(
                    ui,
                    &mut wb.layout.bottom,
                    &[
                        (BottomView::Terminal, icons::TERMINAL, t.terminal.to_owned()),
                        (BottomView::Problems, icons::WARNING, problems),
                        (BottomView::Debug, icons::DEBUG, t.debug.to_owned()),
                        (BottomView::Output, icons::OUTPUT, t.output.to_owned()),
                        (BottomView::Http, icons::GLOBE, t.hc_title.to_owned()),
                    ],
                    room,
                    colors,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let hide = t.command(CommandId::ToggleBottomPanel);
                    if icon_button(ui, icons::CLOSE, hide, 24.0, false, colors).clicked() {
                        wb.queue.push(CommandId::ToggleBottomPanel);
                    }
                    if wb.layout.bottom == BottomView::Output
                        && icon_button(ui, icons::CLEAR, t.clear, 24.0, false, colors).clicked()
                    {
                        wb.log.clear();
                    }
                    if wb.layout.bottom == BottomView::Terminal {
                        crate::terminal::header(wb, ui, whole, t, colors);
                    }
                    let now = ui.min_rect().width() + 8.0;
                    if taken.is_none_or(|was| (was - now).abs() > 0.5) {
                        ui.data_mut(|d| d.insert_temp(buttons, now));
                        ui.ctx().request_discard("the buttons of the bottom panel");
                    }
                });
            });
            ui.add_space(4.0);
            match wb.layout.bottom {
                BottomView::Terminal => crate::terminal::show(wb, ui, t, colors),
                BottomView::Debug => crate::debug::view(wb, ui, t, colors),
                BottomView::Problems => crate::lsp::problems_view(wb, ui, t, colors),
                BottomView::Http => crate::http::view(wb, ui, t, colors),
                BottomView::Output => {
                    let lines = wb.log.lines();
                    let font = egui::FontId::monospace(12.0);
                    ScrollArea::both()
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
