//! The welcome screen.

use super::*;

pub(super) fn welcome(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if wb.explorer.tree.is_none() {
        glow(ui, colors);
    }
    ScrollArea::vertical()
        .id_salt("vyron-welcome")
        .show(ui, |ui| {
            // The cards keep a margin on each side, whatever the room.
            let room = ui.available_width();
            let width = (room - 36.0).clamp(0.0, 880.0);
            let margin = ((room - width) / 2.0).max(0.0);
            let project = wb.explorer.tree.is_some();
            if project {
                ui.add_space(22.0);
            } else {
                hero(wb, ui, t, colors);
                ui.add_space(22.0);
            }
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_max_width(width);
                    // A project starts with what understands it.
                    if project {
                        crate::health::welcome_card(wb, ui, t, colors);
                        ui.add_space(16.0);
                        understand_tiles(wb, ui, t, colors, width);
                        ui.add_space(8.0);
                    }
                    start_tiles(wb, ui, t, colors, width);
                    if project {
                        ui.add_space(4.0);
                        language_and_ai(wb, ui, t, colors);
                    }
                    ui.add_space(14.0);
                    if width > 620.0 {
                        ui.columns(2, |cols| {
                            closed_card(wb, &mut cols[0], t, colors);
                            recent_card(wb, &mut cols[0], t, colors);
                            themes_card(wb, &mut cols[1], t, colors);
                            cols[1].add_space(12.0);
                            tips(wb, &mut cols[1], t, colors);
                        });
                    } else {
                        closed_card(wb, ui, t, colors);
                        recent_card(wb, ui, t, colors);
                        ui.add_space(12.0);
                        themes_card(wb, ui, t, colors);
                        ui.add_space(12.0);
                        tips(wb, ui, t, colors);
                    }
                    ui.add_space(14.0);
                    ui.vertical_centered(|ui| {
                        let text = format!("{} {}", vyron_core::NAME, vyron_core::VERSION);
                        ui.label(RichText::new(text).size(11.0).color(colors.text_muted));
                    });
                });
            });
            ui.add_space(24.0);
        });
}

/// A soft light behind the logo.
fn glow(ui: &Ui, colors: &Palette) {
    let rect = ui.max_rect();
    let glow_center = pos2(
        rect.center().x,
        rect.top() + (rect.height() * 0.17).clamp(80.0, 150.0),
    );
    for (r, a) in [(300.0, 4u8), (210.0, 6), (140.0, 8), (90.0, 10)] {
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
}

/// The logo, the name and the guide, while no project is open.
fn hero(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    ui.add_space((ui.available_height() * 0.07).clamp(18.0, 64.0));
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
        crate::logo::paint(ui.painter(), r, true);
        ui.add_space(14.0);
        ui.label(
            RichText::new(vyron_core::NAME)
                .font(strong(40.0))
                .color(colors.text)
                .extra_letter_spacing(8.0),
        );
        ui.label(
            RichText::new(vyron_core::TAGLINE)
                .size(17.0)
                .color(colors.text_muted),
        );
        ui.add_space(6.0);
        let keys = wb.config.keymap.label(CommandId::ShowGuide).unwrap_or("F1");
        let guide = ui.add(
            Button::new(
                RichText::new(format!(
                    "{}  {}",
                    icons::BOOK,
                    fill(t.welcome_guide, &[&keys])
                ))
                .size(13.0)
                .color(colors.accent),
            )
            .frame(false),
        );
        if guide
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            wb.queue.push(CommandId::ShowGuide);
        }
        ui.add_space(8.0);
        language_and_ai(wb, ui, t, colors);
    });
}

/// The language of the interface and the model that helps everywhere, at
/// first sight: one click to change either.
pub(super) fn language_and_ai(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) {
    let current = wb.config.settings.locale();
    let entry = vyron_ai::find(&wb.config.settings.ai.provider);
    let mut ai = fill(t.wl_ai, &[&crate::ai::provider_name(entry, t)]);
    if entry.free {
        ai = format!("{ai} · {}", t.ai_free);
    }
    let ai = format!("{}  {ai}", icons::SPARKLE);
    let width = |ui: &Ui, s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), strong(11.5), colors.text)
            .size()
            .x
    };
    let total: f32 = Locale::ALL
        .iter()
        .map(|l| width(ui, l.native_name()) + 26.0)
        .sum::<f32>()
        + width(ui, &ai)
        + 60.0;
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(icons::GLOBE).color(colors.text_muted))
            .on_hover_text(t.interface_language);
        for l in Locale::ALL {
            if filter_chip(ui, l.native_name(), l == current, colors) && l != current {
                wb.change_settings(|s| s.appearance.locale = Some(l));
            }
        }
        ui.add_space(14.0);
        let r = ui
            .add(Button::new(RichText::new(ai).size(11.5).color(colors.accent)).corner_radius(11.0))
            .on_hover_text(t.wl_ai_hint)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            open_assistant_settings(wb);
        }
    });
}

/// The frame and the icon of a tile.
fn tile(ui: &Ui, rect: Rect, hovered: bool, icon: &str, tint: Color32, colors: &Palette) {
    let (fill, border) = if hovered {
        (
            mix(colors.surface, tint, 0.08),
            mix(colors.border, tint, 0.5),
        )
    } else {
        (colors.surface, mix(colors.border, colors.surface, 0.3))
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        14.0,
        fill,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let badge = Rect::from_min_size(rect.left_top() + vec2(14.0, 14.0), vec2(30.0, 30.0));
    painter.rect_filled(badge, 9.0, tint.gamma_multiply(0.16));
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(16.0),
        tint,
    );
}

/// The narrowest tile that shows the name of a view and what it does.
const UNDERSTAND_TILE: f32 = 196.0;

/// The views that understand the project, one click away, and the topic of
/// the guide that explains them.
fn understand_tiles(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    width: f32,
) {
    let tiles = [
        (
            CommandId::ShowHotspots,
            icons::FLAME,
            colors.error,
            t.hs_title,
            t.un_hotspots,
        ),
        (
            CommandId::ShowKnowledgeMap,
            icons::PEOPLE,
            colors.info,
            t.km_title,
            t.un_knowledge,
        ),
        (
            CommandId::ShowMemory,
            icons::PINNED,
            colors.warning,
            t.pm_title,
            t.un_memory,
        ),
        (
            CommandId::AskAgent,
            icons::ROCKET,
            colors.accent,
            t.agent,
            t.un_agent_hint,
        ),
    ];
    // The first two read the history: an online project can be without it.
    let tiles = if wb.has_history() {
        &tiles[..]
    } else {
        &tiles[2..]
    };
    let guide = format!("{}  {}", icons::BOOK, t.gt_project);
    let link = |ui: &mut Ui| {
        ui.add(Button::new(RichText::new(&guide).size(12.0).color(colors.accent)).frame(false))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    };
    let measure = |ui: &Ui, text: String, font| {
        let galley = ui.painter().layout_no_wrap(text, font, colors.text);
        galley.size().x
    };
    // The title spaces its letters: a little more than what is measured.
    let both = measure(ui, t.menu_understand.to_uppercase(), strong(10.5)) * 1.2
        + measure(ui, guide.clone(), FontId::proportional(12.0))
        + 24.0;
    let clicked = if both <= width {
        ui.horizontal(|ui| {
            ui.set_width(width);
            section_title(ui, t.menu_understand, colors);
            ui.with_layout(Layout::right_to_left(Align::Center), link)
                .inner
        })
        .inner
    } else {
        section_title(ui, t.menu_understand, colors);
        link(ui)
    };
    if clicked {
        wb.app.guide = Some(crate::guide::GuideState {
            topic: crate::guide::PROJECT,
            ..Default::default()
        });
    }
    ui.add_space(4.0);
    let gap = 10.0;
    ask_where(wb, ui, t, colors, width);
    ui.add_space(gap);
    let columns = [4, 2]
        .into_iter()
        .find(|n| (width + gap) / *n as f32 - gap >= UNDERSTAND_TILE)
        .unwrap_or(1);
    let tile_w = (width + gap) / columns as f32 - gap;
    let hint_of = |ui: &Ui, hint: &str| {
        ui.painter().layout(
            hint.to_owned(),
            FontId::proportional(11.5),
            colors.text_muted,
            (tile_w - 28.0).max(1.0),
        )
    };
    // As tall as the longest of what they say, when it is narrow.
    let height = tiles
        .iter()
        .map(|tile| hint_of(ui, tile.4).size().y + 64.0)
        .fold(92.0, f32::max);
    for row in tiles.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(command, icon, tint, title, hint) in row {
                let (rect, r) = ui.allocate_exact_size(vec2(tile_w, height), Sense::click());
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t.command(command)));
                tile(ui, rect, r.hovered(), icon, tint, colors);
                let painter = ui.painter_at(rect.shrink(8.0));
                let mut name = egui::text::LayoutJob::simple_singleline(
                    title.to_owned(),
                    strong(13.5),
                    colors.text,
                );
                name.wrap = egui::text::TextWrapping::truncate_at_width(tile_w - 68.0);
                let name = painter.layout_job(name);
                painter.galley(
                    rect.left_top() + vec2(54.0, 29.0 - name.size().y / 2.0),
                    name,
                    colors.text,
                );
                painter.galley(
                    rect.left_top() + vec2(14.0, 52.0),
                    hint_of(ui, hint),
                    colors.text_muted,
                );
                let keys = wb.config.keymap.label(command);
                let r = match keys {
                    Some(keys) => r.on_hover_text(format!("{}  ({keys})", t.command(command))),
                    None => r.on_hover_text(t.command(command)),
                };
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    wb.queue.push(command);
                }
            }
        });
        ui.add_space(gap);
    }
}

/// The search by meaning, as the field its window opens on.
fn ask_where(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette, width: f32) {
    let command = CommandId::SearchByMeaning;
    let (rect, r) = ui.allocate_exact_size(vec2(width, 42.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t.command(command)));
    let border = if r.hovered() {
        mix(colors.border, colors.accent, 0.6)
    } else {
        colors.border
    };
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        12.0,
        colors.surface,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.left_center() + vec2(22.0, 0.0),
        Align2::CENTER_CENTER,
        icons::SEARCH,
        FontId::proportional(15.0),
        colors.accent,
    );
    let mut hint = egui::text::LayoutJob::simple_singleline(
        t.un_meaning.to_owned(),
        FontId::proportional(13.0),
        colors.text_muted,
    );
    hint.wrap = egui::text::TextWrapping::truncate_at_width((width - 54.0).max(1.0));
    let hint = painter.layout_job(hint);
    painter.galley(
        rect.left_center() + vec2(40.0, -hint.size().y / 2.0),
        hint,
        colors.text_muted,
    );
    let r = r
        .on_hover_text(t.command(command))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        wb.queue.push(command);
    }
}

/// The first steps, as large tiles: new file, open a folder, find anything.
pub(super) fn start_tiles(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
    width: f32,
) {
    let tiles = [
        (CommandId::NewFile, icons::NEW_FILE, colors.accent),
        (CommandId::OpenFolder, icons::FOLDER_OPENED, colors.success),
        (CommandId::OpenOnlineProject, icons::GLOBE, colors.info),
        (CommandId::OpenFile, icons::FILES, colors.accent),
        (CommandId::CommandPalette, icons::SEARCH, colors.warning),
    ];
    let columns = if width > 760.0 {
        5
    } else if width > 380.0 {
        2
    } else {
        1
    };
    let gap = 10.0;
    let tile_w = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    for row in tiles.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(command, icon, tint) in row {
                // Alone on its line, a tile takes all of it.
                let tile_w = if row.len() < columns { width } else { tile_w };
                let (rect, r) = ui.allocate_exact_size(vec2(tile_w, 92.0), Sense::click());
                let title = t.command(command);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
                tile(ui, rect, r.hovered(), icon, tint, colors);
                let painter = ui.painter();
                // On two lines at most: the tiles are narrow.
                let mut name = egui::text::LayoutJob::simple(
                    title.to_owned(),
                    strong(13.0),
                    colors.text,
                    tile_w - 22.0,
                );
                name.wrap.max_rows = 2;
                let name = painter.layout_job(name);
                painter.galley(rect.left_top() + vec2(14.0, 52.0), name, colors.text);
                if let Some(keys) = wb.config.keymap.label(command) {
                    painter.text(
                        rect.right_top() + vec2(-14.0, 22.0),
                        Align2::RIGHT_CENTER,
                        keys,
                        FontId::proportional(11.0),
                        colors.text_muted,
                    );
                }
                let r = if command == CommandId::OpenOnlineProject {
                    r.on_hover_text(t.ol_welcome)
                } else {
                    r
                };
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    wb.queue.push(command);
                }
            }
        });
        ui.add_space(gap);
    }
}

/// The recent folders.
pub(super) fn recent_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_recent, colors);
        ui.add_space(6.0);
        recent_list(wb, ui, t, colors);
    });
}

/// The tabs closed, when there are some: the last ones, to open one again
/// where it was, all of them, or to forget them.
pub(super) fn closed_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let closed: Vec<PathBuf> = wb
        .closed_tabs()
        .into_iter()
        .map(|c| c.path.clone())
        .collect();
    if closed.is_empty() {
        return;
    }
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            section_title(ui, t.welcome_closed, colors);
            ui.label(
                RichText::new(closed.len().to_string())
                    .size(11.0)
                    .color(colors.text_muted),
            );
        });
        ui.add_space(6.0);
        for path in closed.iter().take(6) {
            let (name, parent) = wb.shown_names(path);
            let (rect, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
            let painter = ui.painter();
            if r.hovered() {
                painter.rect_filled(rect, 8.0, mix(colors.surface, colors.text, 0.05));
            }
            painter.text(
                rect.left_center() + vec2(12.0, 0.0),
                Align2::LEFT_CENTER,
                icons::HISTORY,
                FontId::proportional(14.0),
                colors.info,
            );
            let name_w = painter
                .text(
                    rect.left_center() + vec2(36.0, 0.0),
                    Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(13.0),
                    colors.text,
                )
                .width();
            let clip = Rect::from_min_max(
                rect.left_top() + vec2(36.0, 0.0),
                rect.right_bottom() - vec2(6.0, 0.0),
            );
            painter.with_clip_rect(clip).text(
                rect.left_center() + vec2(46.0 + name_w, 0.0),
                Align2::LEFT_CENTER,
                &parent,
                FontId::proportional(11.0),
                colors.text_muted,
            );
            let r = r
                .on_hover_text(wb.shown_path(path))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                wb.reopen_closed_file(path);
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let all = CommandId::ReopenAllClosedTabs;
            let mut button = ui.button(format!("{}  {}", icons::HISTORY, t.command(all)));
            if let Some(keys) = wb.config.keymap.label(all) {
                button = button.on_hover_text(keys);
            }
            if button.clicked() {
                wb.queue.push(all);
            }
            if ui
                .button(t.closed_forget)
                .on_hover_text(t.command(CommandId::ForgetClosedTabs))
                .clicked()
            {
                wb.queue.push(CommandId::ForgetClosedTabs);
            }
        });
    });
    ui.add_space(12.0);
}

/// The themes, to choose one at first sight.
pub(super) fn themes_card(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.theme, colors);
        ui.add_space(6.0);
        // Many themes: a filter by kind, and a list that scrolls.
        let id = Id::unique("vyron-theme-filter");
        let mut filter: u8 = ui.data(|d| d.get_temp(id)).unwrap_or(0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            for (i, label) in [t.themes_all, t.themes_dark, t.themes_light]
                .into_iter()
                .enumerate()
            {
                if filter_chip(ui, label, filter == i as u8, colors) {
                    filter = i as u8;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(id, filter));
        ui.add_space(8.0);
        let current = wb.config.settings.appearance.theme.clone();
        let themes: Vec<_> = wb
            .config
            .themes
            .all()
            .iter()
            .filter(|th| match filter {
                1 => th.kind == vyron_settings::ThemeKind::Dark,
                2 => th.kind == vyron_settings::ThemeKind::Light,
                _ => true,
            })
            .cloned()
            .collect();
        let mut chosen = None;
        let mut reached = false;
        let list = ScrollArea::vertical()
            .id_salt("vyron-theme-tiles")
            .max_height(206.0)
            .min_scrolled_height(206.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                // As many tiles a row as fit, stretched to fill it.
                let width = ui.available_width();
                let per_row = (((width + 8.0) / 96.0).floor() as usize).max(1);
                let tile = (width - 8.0 * (per_row - 1) as f32) / per_row as f32;
                for row in themes.chunks(per_row) {
                    ui.horizontal(|ui| {
                        for theme in row {
                            let p = Palette::of(theme);
                            let selected = theme.name == current;
                            let name = theme.name.trim_start_matches("VYRON ").to_owned();
                            let (rect, r) =
                                ui.allocate_exact_size(vec2(tile, 58.0), Sense::click());
                            r.widget_info(|| {
                                WidgetInfo::selected(Role::Button, true, selected, &theme.name)
                            });
                            reached |= r.gained_focus();
                            let painter = ui.painter();
                            painter.rect(
                                rect,
                                10.0,
                                p.background,
                                Stroke::new(
                                    if selected { 2.0 } else { 1.0 },
                                    if selected {
                                        colors.accent
                                    } else if r.hovered() {
                                        mix(colors.border, colors.accent, 0.5)
                                    } else {
                                        colors.border
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            // Three strokes of code, in the colors of the theme.
                            let left = rect.left() + 10.0;
                            for (i, (kind, w)) in [
                                (crate::highlight::Kind::Keyword, 18.0),
                                (crate::highlight::Kind::Function, 30.0),
                                (crate::highlight::Kind::String, 22.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let y = rect.top() + 11.0 + i as f32 * 7.0;
                                let x = left + (i as f32) * 6.0;
                                painter.rect_filled(
                                    Rect::from_min_size(pos2(x, y), vec2(w, 3.5)),
                                    2.0,
                                    p.syntax(kind),
                                );
                            }
                            painter.text(
                                pos2(left, rect.bottom() - 10.0),
                                Align2::LEFT_BOTTOM,
                                &name,
                                strong(11.5),
                                p.text,
                            );
                            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                chosen = Some(theme.name.clone());
                            }
                        }
                    });
                }
            });
        // The keyboard came in: the list scrolls to the tile, the page to the
        // list.
        if reached {
            ui.scroll_to_rect(list.inner_rect, None);
        }
        if let Some(name) = chosen {
            wb.change_settings(|s| s.appearance.theme = name);
        }
    });
}

/// A small rounded choice, as in a filter; true when clicked.
pub(super) fn filter_chip(ui: &mut Ui, label: &str, selected: bool, colors: &Palette) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        strong(11.5),
        if selected {
            colors.accent_text
        } else {
            colors.text_muted
        },
    );
    let size = vec2(galley.size().x + 20.0, 22.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    let fill = if selected {
        colors.accent
    } else if r.hovered() {
        colors.surface_alt
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected { fill } else { colors.border };
    ui.painter().rect(
        rect,
        11.0,
        fill,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, colors.text);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Three tips for a first time.
pub(super) fn tips(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let all = crate::guide::tips(t);
    card(colors).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, t.welcome_tips, colors);
        ui.add_space(6.0);
        for k in 0..3 {
            let tip = all[(wb.app.tip + k) % all.len()];
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::LIGHTBULB).color(colors.warning));
                ui.add(
                    egui::Label::new(RichText::new(tip).size(12.5).color(colors.text_muted)).wrap(),
                );
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .button(format!("{}  {}", icons::BOOK, t.guide_open))
                .on_hover_text(
                    wb.config
                        .keymap
                        .label(CommandId::ShowGuide)
                        .unwrap_or_default(),
                )
                .clicked()
            {
                wb.queue.push(CommandId::ShowGuide);
            }
            if ui.button(t.guide_more_tips).clicked() {
                wb.app.tip = (wb.app.tip + 3) % all.len();
            }
        });
    });
}
