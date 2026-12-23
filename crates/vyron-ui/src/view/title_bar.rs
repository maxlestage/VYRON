//! The title bar: menus, command centre, switches of the panels.

use super::*;

/// The width of the buttons on the right of the title bar (the panels and
/// the focus mode), with their margin.
pub(super) const TITLE_BUTTONS: f32 = 150.0;

/// The room between the logo and the menus.
const AFTER_LOGO: f32 = 4.0;

/// The narrowest search of the title bar worth showing.
pub(super) const MIN_COMMAND_CENTER: f32 = 160.0;

pub(super) fn title_bar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    egui::Panel::top("vyron-title")
        .exact_size(44.0)
        .resizable(false)
        .frame(Frame::new().inner_margin(Margin::symmetric(10, 0)))
        .show(ui, |ui| {
            let full = ui.max_rect();
            ui.horizontal_centered(|ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                crate::logo::paint(ui.painter(), r, true);
                resp.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, t.command(CommandId::About))
                });
                if resp.on_hover_text(t.command(CommandId::About)).clicked() {
                    wb.queue.push(CommandId::About);
                }
                ui.add_space(AFTER_LOGO);
                // The menus, side by side when they fit with the search;
                // else gathered in one.
                let font = egui::TextStyle::Button.resolve(ui.style());
                // A menu bar draws its titles with a padding of its own.
                let mut style = (**ui.style()).clone();
                egui::containers::menu::menu_style(&mut style);
                let pad = 2.0 * style.spacing.button_padding.x + style.spacing.item_spacing.x;
                let titles: f32 = menu_titles(t)
                    .iter()
                    .map(|title| {
                        ui.painter()
                            .layout_no_wrap((*title).to_owned(), font.clone(), colors.text)
                            .size()
                            .x
                            + pad
                    })
                    .sum();
                let compact = full.width()
                    < (r.right() - full.left())
                        + AFTER_LOGO
                        + titles
                        + 1.0
                        + 16.0
                        + MIN_COMMAND_CENTER
                        + TITLE_BUTTONS;
                let mut menus_right = full.left();
                ui.scope(|ui| {
                    ui.visuals_mut().override_text_color = Some(colors.text_muted);
                    egui::MenuBar::new().ui(ui, |ui| {
                        // The titles in a row of their own, to know where
                        // they end (the bar itself takes the whole width).
                        let row = ui.horizontal(|ui| {
                            if compact {
                                let all = ui
                                    .menu_button(RichText::new(icons::MENU).size(16.0), |ui| {
                                        menus(wb, ui, t)
                                    });
                                all.response.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, true, t.menu_all)
                                });
                                all.response.on_hover_text(t.menu_all);
                            } else {
                                menus(wb, ui, t);
                            }
                        });
                        menus_right = row.response.rect.right();
                    });
                });

                // The command center: the project, and everything else by
                // typing. Centered in the window, between the menus and the
                // buttons on the right.
                let low = menus_right + 16.0;
                let high = full.right() - TITLE_BUTTONS;
                let width = (full.width() * 0.36).clamp(200.0, 520.0).min(high - low);
                let left = (full.center().x - width / 2.0).clamp(low, (high - width).max(low));
                let center =
                    Rect::from_min_size(pos2(left, full.center().y - 15.0), vec2(width, 30.0));
                if width >= MIN_COMMAND_CENTER {
                    let r = ui.interact(center, Id::unique("vyron-command-center"), Sense::click());
                    let what = wb
                        .project_name()
                        .unwrap_or_else(|| vyron_core::NAME.to_owned());
                    r.widget_info(|| {
                        WidgetInfo::labeled(
                            Role::Button,
                            true,
                            t.command(CommandId::CommandPalette),
                        )
                    });
                    // Nothing goes past its edges, however narrow it is.
                    let painter = ui.painter_at(center.expand(1.0));
                    let fill = if r.hovered() {
                        mix(colors.surface_alt, colors.text, 0.05)
                    } else {
                        mix(colors.base, colors.surface_alt, 0.7)
                    };
                    painter.rect(
                        center,
                        10.0,
                        fill,
                        Stroke::new(
                            1.0,
                            if r.hovered() {
                                mix(colors.border, colors.accent, 0.4)
                            } else {
                                mix(colors.border, colors.base, 0.3)
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        center.left_center() + vec2(14.0, 0.0),
                        Align2::LEFT_CENTER,
                        icons::SEARCH,
                        FontId::proportional(13.0),
                        colors.text_muted,
                    );
                    // A long name stops before the shortcut: the branch of an
                    // online project is part of it.
                    let keys = if width >= 300.0 { 104.0 } else { 0.0 };
                    let color = mix(colors.text_muted, colors.text, 0.45);
                    let mut job =
                        egui::text::LayoutJob::simple_singleline(what, strong(12.5), color);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 46.0 - keys);
                    let name = painter.layout_job(job);
                    let at = center.left_center() + vec2(34.0, -name.size().y / 2.0);
                    painter.galley(at, name, color);
                    if let Some(label) = wb.config.keymap.label(CommandId::CommandPalette)
                        && width >= 300.0
                    {
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(center.shrink2(vec2(7.0, 5.0)))
                                .layout(Layout::right_to_left(Align::Center)),
                        );
                        child.spacing_mut().item_spacing.x = 3.0;
                        for cap in chrome::split_caps(label).into_iter().rev() {
                            chrome::keycap(&mut child, &cap, colors);
                        }
                    }
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        wb.queue.push(CommandId::CommandPalette);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let layout = &wb.config.settings.layout;
                    for (command, icon, on) in [
                        (CommandId::ToggleFocus, icons::SCREEN_FULL, false),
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
                        let label = match wb.config.keymap.label(command) {
                            Some(keys) => format!("{}  ({keys})", t.command(command)),
                            None => t.command(command).to_owned(),
                        };
                        if icon_button(ui, icon, &label, 30.0, on, colors).clicked() {
                            wb.queue.push(command);
                        }
                        if command == CommandId::ToggleFocus {
                            ui.add_space(6.0);
                        }
                    }
                });
            });
        });
}
