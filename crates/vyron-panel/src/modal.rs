//! The windows over the workbench: the page behind them is darkened, and
//! answers nothing until they close; and the frame of those of the exclusive
//! features: a title with an icon, a close button, and Escape to close.

use crate::chrome::icon_button;
use crate::look::{Palette, mix};
use egui::accesskit::Role;
use egui::{
    Align2, Color32, Context, Frame, Id, LayerId, Margin, Order, RichText, Sense, Stroke, Ui, vec2,
};
use vyron_core::Strings;

/// What happened in the header.
#[derive(Debug, Default, Clone, Copy)]
pub struct Header {
    /// The close button, or Escape.
    pub close: bool,
    /// The refresh button.
    pub refresh: bool,
}

/// A small coloured label. In a row that wraps, it goes to the next line
/// rather than out of the window: a frame does not by itself.
pub fn chip(ui: &mut Ui, text: &str, color: Color32, colors: &Palette) -> egui::Response {
    if ui.layout().main_wrap() && ui.cursor().left() > ui.max_rect().left() + 1.0 {
        let galley = egui::WidgetText::from(RichText::new(text).size(11.0)).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        if galley.size().x + 12.0 > ui.available_size_before_wrap().x {
            ui.end_row();
        }
    }
    Frame::new()
        .fill(mix(colors.surface, color, 0.18))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).size(11.0).color(color)).extend());
        })
        .response
}

/// The keyboard, while windows are open.
#[derive(Debug, Clone, Copy, Default)]
struct Keyboard {
    /// The last pass that drew a window.
    last: Option<u64>,
    /// What had the keyboard before the first of them.
    from: Option<Id>,
}

impl Keyboard {
    fn id() -> Id {
        Id::unique("vyron-modal-keyboard")
    }

    fn of(ctx: &Context) -> Keyboard {
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or_default()
    }
}

/// Whether a window is over the page, which then answers nothing.
pub fn is_open(ctx: &Context) -> bool {
    ctx.memory(|m| m.top_modal_layer().is_some())
}

/// Draws the page, which is behind the windows. While one is open, the page
/// does not see the mouse: some of it reads the mouse directly, and the hint
/// of what was under it would stay over the window.
pub fn page<R>(ctx: &Context, draw: impl FnOnce() -> R) -> R {
    if !is_open(ctx) {
        return draw();
    }
    let pointer = ctx.input_mut(|i| std::mem::take(&mut i.pointer));
    let drawn = draw();
    ctx.input_mut(|i| i.pointer = pointer);
    drawn
}

/// Keeps Tab, the focus of a screen reader and the wheel in this layer and in
/// what opens over it. To call in each frame that draws the window.
pub fn hold(ctx: &Context, layer: LayerId) {
    let now = ctx.cumulative_pass_nr();
    let mut keyboard = Keyboard::of(ctx);
    if keyboard.last.is_none_or(|last| last + 1 < now) {
        keyboard.from = ctx.memory(|m| m.focused());
        // A menu of the page would stay open under the window.
        egui::Popup::close_all(ctx);
    }
    keyboard.last = Some(now);
    ctx.data_mut(|d| d.insert_temp(Keyboard::id(), keyboard));
    ctx.memory_mut(|m| m.set_modal_layer(layer));
}

/// Darkens what is behind the window whose area, in front, has this id. The
/// veil takes the mouse; a click on it does nothing, so that what is being
/// written in the window is not lost.
pub fn veil(ctx: &Context, window: Id) {
    let layer = LayerId::new(Order::Foreground, window);
    hold(ctx, layer);
    let screen = ctx.content_rect();
    let area = egui::Area::new(window.with("veil"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        // The palette does not wait for it (`command_palette.rs`).
        .fade_in(false)
        // Not what Tab goes to.
        .sense(Sense::CLICK | Sense::DRAG);
    // The window stays right above its veil, whichever is clicked, and both
    // go over the windows opened before.
    ctx.set_sublayer(area.layer(), layer);
    area.show(ctx, |ui| {
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_black_alpha(70));
        ui.set_min_size(screen.size());
    });
}

/// Shows a question, which egui veils itself.
pub fn ask<R>(ctx: &Context, id: Id, add: impl FnOnce(&mut Ui) -> R) -> egui::ModalResponse<R> {
    let modal = egui::Modal::new(id);
    hold(ctx, modal.area.layer());
    modal.show(ctx, |ui| {
        is_window(ui);
        add(ui)
    })
}

/// Where the window being drawn is kept, for its title.
fn drawing() -> Id {
    Id::unique("vyron-modal-drawing")
}

/// Says that all there is in `ui` is a window over the page: a screen reader
/// tells it and where it is, and reads nothing of the page. To call first in
/// the window.
pub fn is_window(ui: &Ui) {
    // Its size as it was drawn last: what it holds is not known yet.
    let drawn = ui.memory(|m| m.area_rect(ui.layer_id().id));
    let place = drawn.unwrap_or_else(|| ui.max_rect());
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(Role::Dialog);
        node.set_modal();
        node.set_bounds(egui::accesskit::Rect {
            x0: place.min.x.into(),
            y0: place.min.y.into(),
            x1: place.max.x.into(),
            y1: place.max.y.into(),
        });
    });
    ui.data_mut(|d| d.insert_temp(drawing(), Some(ui.unique_id())));
}

/// Names the window being drawn by this text, its title: a screen reader
/// tells it when the window opens.
pub fn is_title(title: &egui::Response) {
    let window = (title.ctx).data_mut(|d| d.remove_temp::<Option<Id>>(drawing()));
    if let Some(window) = window.flatten() {
        title.ctx.accesskit_node_builder(window, |node| {
            node.push_labelled_by(title.id.accesskit_id());
        });
    }
}

/// Whether no other window is in front of this one: the keys are for the one
/// in front.
pub fn is_front(ctx: &Context, window: Id) -> bool {
    let top = ctx.memory(|m| m.top_modal_layer());
    top.is_none_or(|layer| layer.id == window)
}

/// Whether this window, which asks for the keyboard in each frame, may have
/// it: not when a window in front of it, or just opened over it, has it.
pub fn may_take_keyboard(ctx: &Context, window: Id) -> bool {
    let layer = keyboard_layer(ctx);
    is_front(ctx, window) && layer.is_none_or(|l| l.id == window || l.order == Order::Background)
}

/// Whether the keyboard is on something of this window: a button that Tab
/// reached, for instance.
pub fn has_keyboard(ctx: &Context, window: Id) -> bool {
    keyboard_layer(ctx).is_some_and(|l| l.id == window)
}

/// Where what has the keyboard is drawn.
fn keyboard_layer(ctx: &Context) -> Option<LayerId> {
    let focused = ctx.memory(|m| m.focused())?;
    ctx.viewport(|v| {
        let drawn = v.this_pass.widgets.get(focused);
        drawn
            .or(v.prev_pass.widgets.get(focused))
            .map(|w| w.layer_id)
    })
}

/// Whether Escape closes this window: not when it closes a list opened in it,
/// nor when another window is in front. To ask before the window is drawn.
pub fn escape(ctx: &Context, window: Id) -> bool {
    is_front(ctx, window)
        && !egui::Popup::is_any_open(ctx)
        && ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

/// The same, for a window with fields: Escape leaves the one being typed in
/// first. egui takes the keyboard from it before anything is drawn, so
/// [`note_typing`] says each time whether there was one.
pub fn escape_after_typing(ctx: &Context, window: Id) -> bool {
    let typing: Option<bool> = ctx.data(|d| d.get_temp(window.with("typing")));
    escape(ctx, window) && typing != Some(true)
}

/// To call once such a window is drawn.
pub fn note_typing(ctx: &Context, window: Id) {
    let typing = ctx.text_edit_focused();
    ctx.data_mut(|d| d.insert_temp(window.with("typing"), typing));
}

/// The same when the field that has the keyboard is an empty search, where
/// Escape has nothing to leave: it closes the window.
pub fn note_no_typing(ctx: &Context, window: Id) {
    ctx.data_mut(|d| d.insert_temp(window.with("typing"), false));
}

/// Draws the ring of the cross that egui puts in the title of its own
/// windows, when the keyboard is on it: egui only thickens its lines. To call
/// once the window is drawn.
pub fn ring_on_cross(ctx: &Context, window: Id, colors: &Palette) {
    let focused = ctx.memory(|m| m.focused());
    let widget = focused.and_then(|id| ctx.viewport(|v| v.this_pass.widgets.get(id).copied()));
    let area = ctx.memory(|m| m.area_rect(window));
    let (Some(widget), Some(area)) = (widget, area) else {
        return;
    };
    // Nothing else is so high: the title holds only its text and the cross.
    if widget.layer_id.id != window || widget.rect.top() > area.top() + 24.0 {
        return;
    }
    ctx.layer_painter(widget.layer_id).rect_stroke(
        widget.rect.expand(3.0),
        6.0,
        Stroke::new(1.5, colors.accent),
        egui::StrokeKind::Outside,
    );
}

/// Whether the last window has just closed. To ask once all are drawn.
pub fn just_closed(ctx: &Context) -> bool {
    let last = Keyboard::of(ctx).last;
    last.is_some_and(|last| last + 1 == ctx.cumulative_pass_nr())
}

fn is_drawn(ctx: &Context, id: Id) -> bool {
    ctx.viewport(|v| v.this_pass.widgets.get(id).is_some())
}

/// Whether something drawn in this frame has the keyboard.
pub fn keyboard_is_taken(ctx: &Context) -> bool {
    let focused = ctx.memory(|m| m.focused());
    focused.is_some_and(|id| is_drawn(ctx, id))
}

/// Gives the keyboard back to what had it before the windows. False when that
/// is no longer there.
pub fn give_back_keyboard(ctx: &Context) -> bool {
    let from = Keyboard::of(ctx).from;
    let Some(id) = from.filter(|id| is_drawn(ctx, *id)) else {
        return false;
    };
    ctx.memory_mut(|m| m.request_focus(id));
    true
}

/// Where the last frame that drew a window with this header is kept.
fn last_shown() -> Id {
    Id::unique("vyron-modal-last-shown")
}

/// Whether such a window was drawn in this frame: it covers the bottom of
/// the screen, where the messages of VYRON are.
pub fn is_shown(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(last_shown())) == Some(ctx.cumulative_frame_nr())
}

/// Where what the next window did not read of the project is kept.
fn unread() -> Id {
    Id::unique("vyron-modal-unread")
}

/// Says what the next window did not read of the project: a line under its
/// title. It is for that window only.
pub fn not_read(ctx: &egui::Context, text: Option<String>) {
    ctx.data_mut(|d| {
        d.remove::<String>(unread());
        if let Some(text) = text {
            d.insert_temp(unread(), text);
        }
    });
}

/// Draws that line, once: a window with a frame of its own calls it too.
pub fn not_read_line(ui: &mut Ui, colors: &Palette) {
    let text: Option<String> = ui.data_mut(|d| d.remove_temp(unread()));
    crate::unread::line(ui, text.as_deref(), colors);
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
    let window = Id::unique(id);
    let escape = escape(ctx, window);
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(last_shown(), frame));
    let screen = ctx.content_rect();
    let size = vec2(
        width.min(screen.width() - 40.0),
        height.min(screen.height() - 80.0),
    );
    veil(ctx, window);
    egui::Area::new(window)
        .order(Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 48.0))
        .show(ctx, |ui| {
            is_window(ui);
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
                        is_title(&ui.label(RichText::new(title).size(15.0).strong()));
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
                    not_read_line(ui, colors);
                    ui.add_space(6.0);
                    add(ui);
                });
        });
    header.close |= escape;
    header
}
