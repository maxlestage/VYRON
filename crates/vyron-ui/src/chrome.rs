//! The pieces the window is made of: the logo, icon buttons, key caps,
//! section titles, cards.

use crate::look::{Palette, mix, strong};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo, pos2, vec2,
};

/// The diamond of VYRON, in the colors of the theme, from violet to cyan.
pub fn logo(painter: &egui::Painter, center: Pos2, size: f32, colors: &Palette) {
    let h = size / 2.0;
    let top = center + vec2(0.0, -h);
    let right = center + vec2(h * 0.82, 0.0);
    let bottom = center + vec2(0.0, h);
    let left = center + vec2(-h * 0.82, 0.0);
    let a = colors.accent;
    let b = colors.info;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(top, mix(a, b, 0.75));
    mesh.colored_vertex(right, b);
    mesh.colored_vertex(bottom, mix(a, b, 0.15));
    mesh.colored_vertex(left, a);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
    // A facet of light.
    let inner = 0.42;
    painter.add(egui::Shape::convex_polygon(
        vec![
            center + (top - center) * inner,
            center + (right - center) * inner,
            center + (bottom - center) * inner,
            center + (left - center) * inner,
        ],
        Color32::from_white_alpha(46),
        Stroke::NONE,
    ));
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

/// A row that acts as a big button: icon in a tinted square, title, and
/// what is on its right (a shortcut). Its label is its title.
pub fn action_row(
    ui: &mut Ui,
    icon: &str,
    tint: Color32,
    title: &str,
    shortcut: Option<&str>,
    colors: &Palette,
) -> Response {
    let height = 40.0;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if r.hovered() {
            painter.rect_filled(rect, 9.0, mix(colors.surface, colors.text, 0.05));
        }
        let chip =
            Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(28.0, 28.0));
        painter.rect_filled(chip, 7.0, tint.gamma_multiply(0.16));
        painter.text(
            chip.center(),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(15.0),
            tint,
        );
        painter.text(
            pos2(chip.right() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(13.5),
            colors.text,
        );
        if let Some(shortcut) = shortcut {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink2(vec2(10.0, 11.0)))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            child.spacing_mut().item_spacing.x = 3.0;
            for cap in split_caps(shortcut).into_iter().rev() {
                keycap(&mut child, &cap, colors);
            }
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The caps of a shortcut label, in order.
pub fn split_caps(label: &str) -> Vec<String> {
    if !label.contains('+') && label.chars().count() <= 4 {
        label.chars().map(String::from).collect()
    } else {
        label.split('+').map(String::from).collect()
    }
}

/// A small rounded label: `Neovim 0.11`, `INSERT`.
pub fn pill(ui: &mut Ui, text: &str, fill: Color32, color: Color32) -> Response {
    let font = strong(10.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let size = vec2(galley.size().x + 14.0, 17.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 8.5, fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
    r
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
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_caps() {
        assert_eq!(split_caps("Ctrl+Shift+P"), ["Ctrl", "Shift", "P"]);
        assert_eq!(split_caps("⌘⇧P"), ["⌘", "⇧", "P"]);
    }
}
