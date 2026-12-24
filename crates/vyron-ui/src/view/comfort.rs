//! Long hours: the focus view, the comfort of the eyes, the pauses.

use super::*;

/// Focus mode: the code alone, in a column at the middle of the screen.
pub(super) fn focus_view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    notices(wb, ui, t, colors);
    egui::CentralPanel::default()
        .frame(Frame::new().fill(colors.background))
        .show(ui, |ui| {
            let full = ui.max_rect();
            let width = full.width().min(980.0);
            let column = Rect::from_min_max(
                pos2(full.center().x - width / 2.0, full.top() + 40.0),
                pos2(full.center().x + width / 2.0, full.bottom() - 16.0),
            );
            // The name of the file, quietly, and the way out.
            let title = wb
                .active_document()
                .map(|d| format!("{}{}", if d.is_dirty() { "● " } else { "" }, d.title()))
                .unwrap_or_default();
            ui.painter().text(
                pos2(full.center().x, full.top() + 20.0),
                Align2::CENTER_CENTER,
                &title,
                FontId::proportional(12.5),
                colors.text_muted,
            );
            let exit = Rect::from_min_size(full.right_top() + vec2(-44.0, 6.0), vec2(30.0, 30.0));
            let mut exit_ui = ui.new_child(egui::UiBuilder::new().max_rect(exit));
            let label = match wb.config.keymap.label(CommandId::ToggleFocus) {
                Some(keys) => format!("{}  ({keys})", t.focus_exit),
                None => t.focus_exit.to_owned(),
            };
            if icon_button(
                &mut exit_ui,
                icons::SCREEN_NORMAL,
                &label,
                30.0,
                false,
                colors,
            )
            .clicked()
            {
                wb.queue.push(CommandId::ToggleFocus);
            }
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(column));
            if wb.active.is_some() {
                active_editor(wb, &mut inner, t, colors);
            } else {
                inner.vertical_centered(|ui| {
                    ui.add_space(column.height() * 0.3);
                    let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                    crate::logo::paint(ui.painter(), r, true);
                    ui.add_space(12.0);
                    ui.label(RichText::new(t.tip_focus).color(colors.text_muted));
                });
            }
        });
}

/// The suggestion of a break, the break itself, and its end.
pub(super) fn comfort(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if let Some(until) = wb.layout.comfort.pause_until {
        pause_screen(wb, ctx, t, colors, until);
        return;
    }
    if !wb.layout.comfort.ask {
        return;
    }
    let minutes = wb.layout.comfort.minutes(wb.now);
    egui::Area::new(Id::unique("vyron-break"))
        // Over the windows too, and over their veil: it can be answered there.
        .order(Order::Tooltip)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -40.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.accent, 0.4)))
                .corner_radius(14)
                .inner_margin(Margin::same(16))
                .shadow(egui::Shadow {
                    offset: [0, 10],
                    blur: 30,
                    spread: 0,
                    color: Color32::from_black_alpha(90),
                })
                .show(ui, |ui| {
                    ui.set_width(320.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icons::COFFEE).size(22.0).color(colors.accent));
                        ui.label(
                            RichText::new(t.break_title)
                                .font(strong(15.0))
                                .color(colors.text),
                        );
                    });
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(fill(t.break_text, &[&minutes]))
                                .size(12.5)
                                .color(colors.text_muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let start =
                            Button::new(RichText::new(t.break_start).color(colors.accent_text))
                                .fill(colors.accent)
                                .corner_radius(9.0)
                                .min_size(vec2(0.0, 30.0));
                        if ui.add(start).clicked() {
                            wb.queue.push(CommandId::TakeBreak);
                        }
                        let later = Button::new(t.break_later)
                            .corner_radius(9.0)
                            .min_size(vec2(0.0, 30.0));
                        if ui.add(later).clicked() {
                            wb.snooze_break();
                        }
                    });
                });
        });
}

/// The break: the screen goes quiet, a light breathes slowly, the time left
/// counts down.
pub(super) fn pause_screen(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
    until: f64,
) {
    let left = (until - wb.now).max(0.0);
    let screen = ctx.content_rect();
    let window = Id::unique("vyron-pause");
    modal::hold(ctx, egui::LayerId::new(Order::Foreground, window));
    egui::Area::new(window)
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, colors.base.gamma_multiply(0.97));
            let center = rect.center() - vec2(0.0, 60.0);
            // Breathing: in for four seconds, out for four.
            let phase = ((wb.now % 8.0) / 8.0) as f32;
            let breath = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
            let radius = 46.0 + 26.0 * breath;
            for (k, a) in [(1.6, 10u8), (1.3, 18), (1.0, 40)] {
                painter.circle_filled(
                    center,
                    radius * k,
                    Color32::from_rgba_unmultiplied(
                        colors.accent.r(),
                        colors.accent.g(),
                        colors.accent.b(),
                        a,
                    ),
                );
            }
            painter.text(
                center,
                Align2::CENTER_CENTER,
                icons::COFFEE,
                FontId::proportional(30.0),
                colors.text,
            );
            let secs = left.ceil() as u32;
            let time = format!("{}:{:02}", secs / 60, secs % 60);
            painter.text(
                center + vec2(0.0, 118.0),
                Align2::CENTER_CENTER,
                fill(t.break_running, &[&time]),
                strong(26.0),
                colors.text,
            );
            painter.text(
                center + vec2(0.0, 152.0),
                Align2::CENTER_CENTER,
                t.eye_rest,
                FontId::proportional(14.0),
                colors.text_muted,
            );
            let button = Rect::from_center_size(center + vec2(0.0, 200.0), vec2(150.0, 34.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(button).layout(
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
            ));
            let resume =
                Button::new(RichText::new(t.break_resume).color(colors.text)).corner_radius(10.0);
            if child.add(resume).clicked() {
                wb.end_break();
            }
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(40));
}
