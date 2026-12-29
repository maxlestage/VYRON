//! The pieces the window is made of: the logo, icon buttons, key caps,
//! section titles, cards.

use crate::look::{Palette, mix, strong};
use egui::{
    Align2, Color32, Context, CornerRadius, FocusDirection, FontId, Id, LayerId, Rect, Response,
    Role, Sense, Stroke, StrokeKind, Ui, ViewportState, WidgetInfo, WidgetRect, pos2, vec2,
};

/// Draws a control beside the text that names it. A slider or a field has no
/// name of its own: a screen reader would only say its value.
pub fn named_by(ui: &mut Ui, label: Id, add: impl FnOnce(&mut Ui)) {
    let layer = ui.layer_id();
    let count = |v: &ViewportState| v.this_pass.widgets.get_layer(layer).count();
    let before = ui.ctx().viewport(count);
    add(ui);
    let focusable = |r: &&WidgetRect| r.sense.is_focusable();
    let new: Vec<Id> = ui.ctx().viewport(|v| {
        let new = v.this_pass.widgets.get_layer(layer).skip(before);
        new.filter(focusable).map(|r| r.id).collect()
    });
    for id in new
        .into_iter()
        .filter(|id| ui.ctx().has_accesskit_node(*id))
    {
        ui.ctx().accesskit_node_builder(id, |node| {
            let named = node.label().is_some_and(|l| !l.is_empty());
            if !named && node.labelled_by().is_empty() {
                node.push_labelled_by(label.accesskit_id());
            }
        });
    }
}

/// Taller than this, a place is an area and no longer a button.
const AREA: f32 = 64.0;

/// Says that a place shows by itself that it has the keyboard, by a caret for
/// instance: no ring goes around it.
pub fn shows_keyboard(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.insert_temp(id.with("vyron-shows-keyboard"), true));
}

/// Where a widget was last drawn. Not `Context::read_response`: it answers a
/// click made elsewhere, and takes the keyboard away from the widget.
fn drawn(ctx: &Context, id: Id) -> Option<WidgetRect> {
    ctx.viewport(|v| {
        let now = v.this_pass.widgets.get(id);
        now.or_else(|| v.prev_pass.widgets.get(id)).copied()
    })
}

/// What the keyboard is on and that nothing else shows: where the ring goes,
/// on its layer. An area only has one when the keyboard was moved there with
/// the keyboard: a click has just shown where it is.
pub fn keyboard_on(ctx: &Context) -> Option<(LayerId, Rect)> {
    let (id, via) = ctx.memory(|m| (m.focused(), m.focused_via()));
    let id = id?;
    let itself = ctx.data(|d| d.get_temp(id.with("vyron-shows-keyboard")));
    if ctx.text_edit_focused() || itself == Some(true) {
        return None;
    }
    let r = drawn(ctx, id)?;
    let seen = r.interact_rect;
    let area = r.rect.height() > AREA;
    if !seen.is_positive() || (area && via.is_none_or(|via| via == FocusDirection::None)) {
        return None;
    }
    // Around a button, inside an area or what is cut by its view.
    let whole = !area && seen.expand(0.5).contains_rect(r.rect);
    Some((r.layer_id, if whole { seen.expand(2.0) } else { seen }))
}

/// What the keyboard went to out of sight, and what it was on.
#[derive(Clone, Copy, Default)]
struct Followed {
    on: Option<Id>,
    bring: Option<Id>,
}

/// Brings what the keyboard went to into view. Before anything is drawn: its
/// list scrolls as it does for a screen reader that asks for it.
pub fn follow_keyboard(ctx: &Context) {
    let place = Id::unique("vyron-keyboard-followed");
    let bring = ctx.data_mut(|d| d.get_temp_mut_or_default::<Followed>(place).bring.take());
    if let Some(id) = bring {
        let request = egui::accesskit::ActionRequest {
            action: egui::accesskit::Action::ScrollIntoView,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node: id.accesskit_id(),
            data: None,
        };
        let event = egui::Event::AccessKitActionRequest(request);
        ctx.input_mut(|i| i.events.push(event));
    }
}

/// Notes what the keyboard has just gone to, when it is cut or out of sight.
fn note_keyboard(ctx: &Context) {
    let place = Id::unique("vyron-keyboard-followed");
    let (on, via) = ctx.memory(|m| (m.focused(), m.focused_via()));
    let before = ctx.data(|d| d.get_temp::<Followed>(place).unwrap_or_default());
    if before.on == on {
        return;
    }
    let moved = via.is_some_and(|via| via != FocusDirection::None);
    let cut = |r: WidgetRect| {
        let small = r.rect.height() <= AREA;
        small && !r.interact_rect.expand(0.5).contains_rect(r.rect)
    };
    let bring = on.filter(|id| moved && drawn(ctx, *id).is_some_and(cut));
    ctx.data_mut(|d| d.insert_temp(place, Followed { on, bring }));
    if bring.is_some() {
        ctx.request_repaint();
    }
}

/// The ring around what the keyboard is on. Once a pass, when all is drawn:
/// what is painted by hand needs nothing to have it.
pub fn focus_ring(ctx: &Context, colors: &Palette) {
    note_keyboard(ctx);
    if let Some((layer, rect)) = keyboard_on(ctx) {
        let ring = Stroke::new(1.5, colors.accent);
        let painter = ctx.layer_painter(layer);
        painter.rect_stroke(rect, 6.0, ring, StrokeKind::Inside);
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
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A main button.
pub fn primary(ui: &mut Ui, enabled: bool, text: String, colors: &Palette) -> bool {
    let b =
        egui::Button::new(egui::RichText::new(text).color(colors.accent_text)).fill(colors.accent);
    ui.add_enabled(enabled, b).clicked()
}

/// A small rounded choice, as in a filter; true when clicked.
pub fn filter_chip(ui: &mut Ui, label: &str, selected: bool, colors: &Palette) -> bool {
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
                // As the window does, once all is drawn.
                focus_ring(ui.ctx(), &colors);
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
