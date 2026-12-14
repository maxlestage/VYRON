//! A spinner that turns at 20 frames a second: egui's asks for a frame at
//! every frame, 60 a second or more for as long as it is shown, and some
//! waits are long (a language server busy with a large file).

use egui::{Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Widget, WidgetInfo, emath::lerp, vec2};

/// The time between two frames of a spinner.
pub const STEP: f32 = 1.0 / 20.0;

/// A spinner, the size and colour of egui's.
pub fn spinner(ui: &mut Ui) -> Response {
    ui.add(Spinner)
}

/// See [`spinner`].
pub struct Spinner;

impl Widget for Spinner {
    fn ui(self, ui: &mut Ui) -> Response {
        let size = ui.style().spacing.interact_size.y;
        let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        response.widget_info(|| WidgetInfo::new(egui::Role::ProgressIndicator));
        paint(ui, rect);
        response
    }
}

fn paint(ui: &Ui, rect: Rect) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f32(STEP));
    let color = ui.visuals().strong_text_color();
    let radius = (rect.height().min(rect.width()) * 0.5) - 2.0;
    let n_points = (radius.round() as u32).clamp(8, 128);
    let time = ui.input(|i| i.time);
    let start = time * std::f64::consts::TAU;
    let end = start + 240f64.to_radians() * time.sin();
    let points: Vec<Pos2> = (0..n_points)
        .map(|i| {
            let angle = lerp(start..=end, f64::from(i) / f64::from(n_points));
            let (sin, cos) = angle.sin_cos();
            rect.center() + radius * vec2(cos as f32, sin as f32)
        })
        .collect();
    ui.painter()
        .add(Shape::line(points, Stroke::new(3.0, color)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How soon the frame after one with `add` is asked for.
    fn next_frame(add: impl Fn(&mut Ui)) -> std::time::Duration {
        let ctx = egui::Context::default();
        let mut delay = std::time::Duration::MAX;
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| add(ui));
            out.textures_delta.clear();
            delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        delay
    }

    #[test]
    fn a_spinner_asks_for_twenty_frames_a_second_not_for_every_frame() {
        // egui's asks for the next frame at once.
        assert_eq!(
            next_frame(|ui| {
                ui.add(egui::Spinner::new());
            }),
            std::time::Duration::ZERO
        );
        let delay = next_frame(|ui| {
            spinner(ui);
        });
        assert!(delay.as_secs_f32() > STEP * 0.9, "{delay:?}");
        assert!(delay.as_secs_f32() <= STEP * 1.1, "{delay:?}");
    }
}
