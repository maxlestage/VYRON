//! The frame of the windows of the exclusive features: over the
//! workbench, which is veiled behind; a title with an icon, a close
//! button, and Escape to close.

use crate::chrome::icon_button;
use crate::look::{Palette, mix};
use egui::{Align2, Color32, Frame, Id, Margin, RichText, Stroke, Ui, pos2, vec2};
use vyron_core::Strings;

/// What happened in the header.
#[derive(Debug, Default, Clone, Copy)]
pub struct Header {
    /// The close button, or Escape.
    pub close: bool,
    /// The refresh button.
    pub refresh: bool,
}

/// A small coloured label.
pub fn chip(ui: &mut Ui, text: &str, color: Color32, colors: &Palette) -> egui::Response {
    Frame::new()
        .fill(mix(colors.surface, color, 0.18))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).size(11.0).color(color)).extend());
        })
        .response
}

/// Where the last frame that drew such a window is kept.
fn last_shown() -> Id {
    Id::unique("vyron-modal-last-shown")
}

/// Whether such a window was drawn in this frame: it covers the bottom of
/// the screen, where the messages of VYRON are.
pub fn is_shown(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(last_shown())) == Some(ctx.cumulative_frame_nr())
}

/// Shows a window: `icon` and `title` on top, then `subtitle` in grey,
/// with a refresh button when `refresh` is given. The contents fill a box
/// of at most `width` × `height`.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &egui::Context,
    id: &str,
    t: &Strings,
    colors: &Palette,
    (icon, title, subtitle): (&str, &str, &str),
    (width, height): (f32, f32),
    refresh: Option<&str>,
    add: impl FnOnce(&mut Ui),
) -> Header {
    let mut header = Header::default();
    // Escape closes an open drop-down list, and not the window behind it.
    let list_open = egui::Popup::is_any_open(ctx);
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(last_shown(), frame));
    let screen = ctx.content_rect();
    let size = vec2(
        width.min(screen.width() - 40.0),
        height.min(screen.height() - 80.0),
    );
    egui::Area::new(Id::unique(id).with("veil"))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(0.0, 0.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(70));
        });
    egui::Area::new(Id::unique(id))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 48.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, mix(colors.border, colors.text_muted, 0.2)))
                .corner_radius(14)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(size.x);
                    ui.set_max_width(size.x);
                    ui.set_height(size.y);
                    ui.set_max_height(size.y);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon).size(16.0).color(colors.accent));
                        ui.label(RichText::new(title).size(15.0).strong());
                        if !subtitle.is_empty() {
                            ui.label(RichText::new(subtitle).size(12.0).color(colors.text_muted));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, crate::icons::CLOSE, t.close, 24.0, false, colors)
                                .clicked()
                            {
                                header.close = true;
                            }
                            if let Some(label) = refresh
                                && icon_button(
                                    ui,
                                    crate::icons::REFRESH,
                                    label,
                                    24.0,
                                    false,
                                    colors,
                                )
                                .clicked()
                            {
                                header.refresh = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    add(ui);
                });
        });
    if !list_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        header.close = true;
    }
    header
}
