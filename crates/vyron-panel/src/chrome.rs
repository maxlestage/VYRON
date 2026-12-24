//! The pieces the window is made of: the logo, icon buttons, key caps,
//! section titles, cards.

use crate::look::{Palette, mix, strong};
use egui::{
    Align2, Color32, CornerRadius, FontId, Response, Role, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};

/// The ring around what the keyboard is on, for what is painted here: the
/// buttons of egui have theirs.
pub fn focus_ring(ui: &Ui, r: &Response, radius: f32, colors: &Palette) {
    if r.has_focus() {
        let ring = Stroke::new(1.5, colors.accent);
        let painter = ui.painter();
        painter.rect_stroke(r.rect, radius, ring, StrokeKind::Inside);
    }
}

/// A square button with an icon, without a frame until it is hovered.
pub fn icon_button(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    size: f32,
    active: bool,
    colors: &Palette,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if active {
            painter.rect_filled(rect, 6.0, mix(colors.surface_alt, colors.accent, 0.22));
        } else if r.hovered() {
            painter.rect_filled(rect, 6.0, mix(colors.surface_alt, colors.text, 0.06));
        }
        let color = if active {
            colors.text
        } else if r.hovered() {
            mix(colors.text_muted, colors.text, 0.6)
        } else {
            colors.text_muted
        };
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional((size * 0.55).round()),
            color,
        );
        focus_ring(ui, &r, 6.0, colors);
    }
    r.on_hover_text(label)
}

/// One key cap.
pub fn keycap(ui: &mut Ui, text: &str, colors: &Palette) {
    let font = FontId::proportional(11.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, colors.text_muted);
    let size = vec2((galley.size().x + 10.0).max(18.0), 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        4.0,
        mix(colors.surface_alt, colors.background, 0.3),
        Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.15)),
        StrokeKind::Inside,
    );
    painter.galley(
        rect.center() - galley.size() / 2.0,
        galley,
        colors.text_muted,
    );
}

/// The title of a section, small and in capitals.
pub fn section_title(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .font(strong(10.5))
            .color(colors.text_muted)
            .extra_letter_spacing(0.8),
    );
}

/// A card: a rounded frame on the surface color.
pub fn card(colors: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
}

/// The caps of a shortcut label, in order.
pub fn split_caps(label: &str) -> Vec<String> {
    if !label.contains('+') && label.chars().count() <= 4 {
        label.chars().map(String::from).collect()
    } else {
        label.split('+').map(String::from).collect()
    }
}

/// An on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool, colors: &Palette) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let value = *on;
    r.widget_info(|| WidgetInfo::selected(Role::Switch, true, value, ""));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(r.id, value);
        let off = mix(colors.surface_alt, colors.text_muted, 0.35);
        let track = mix(off, colors.accent, t);
        let painter = ui.painter();
        painter.rect_filled(rect, 10.0, track);
        if r.hovered() {
            painter.rect_stroke(
                rect,
                10.0,
                Stroke::new(1.0, mix(track, colors.text, 0.25)),
                StrokeKind::Inside,
            );
        }
        let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
        painter.circle_filled(pos2(x, rect.center().y), 7.0, Color32::WHITE);
        if r.has_focus() {
            // Outside: on, the switch has the colour of the ring.
            let ring = Stroke::new(1.5, colors.accent);
            painter.rect_stroke(rect.expand(1.0), 11.0, ring, StrokeKind::Outside);
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A main button.
pub fn primary(ui: &mut Ui, enabled: bool, text: String, colors: &Palette) -> bool {
    let b =
        egui::Button::new(egui::RichText::new(text).color(colors.accent_text)).fill(colors.accent);
    ui.add_enabled(enabled, b).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_the_keyboard_is_on_has_a_ring() {
        let theme = vyron_settings::ThemeSet::built_in();
        let colors = Palette::of(&theme.all()[0]);
        let ctx = egui::Context::default();
        let mut on = false;
        let mut rings = |focus: Option<usize>| {
            let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
                let close = icon_button(ui, "x", "Close", 24.0, false, &colors);
                let switch = switch(ui, &mut on, &colors);
                if let Some(i) = focus {
                    [&close, &switch][i].request_focus();
                }
            });
            // Nothing paints them here.
            drawn.textures_delta.clear();
            let ring = |s: &&egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Rect(r) => r.stroke.color == colors.accent && r.stroke.width > 0.0,
                _ => false,
            };
            drawn.shapes.iter().filter(ring).count()
        };
        assert_eq!(rings(None), 0);
        for i in 0..2 {
            rings(Some(i));
            assert_eq!(rings(None), 1, "{i}");
        }
    }

    #[test]
    fn shortcut_caps() {
        assert_eq!(split_caps("Ctrl+Shift+P"), ["Ctrl", "Shift", "P"]);
        assert_eq!(split_caps("⌘⇧P"), ["⌘", "⇧", "P"]);
    }
}
