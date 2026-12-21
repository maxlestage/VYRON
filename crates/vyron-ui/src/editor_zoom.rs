//! The size of the text of the editor alone: Control+wheel over it (Command
//! on a Mac), or the commands, one point at a time; the rest of the window
//! keeps its size.

use egui::{Event, MouseWheelUnit, Rect, Ui};
use vyron_core::i18n::fill;
use vyron_core::log::Level;

use crate::workbench::Workbench;

/// The smallest and the biggest text of the editor, in points.
const SMALLEST: f32 = 8.0;
const BIGGEST: f32 = 48.0;
/// How far a trackpad scrolls before the text changes by one point.
const POINTS_A_STEP: f32 = 60.0;

impl Workbench {
    /// Control+wheel over this part of the editor: its text grows or
    /// shrinks, one point for each frame a wheel turns (some systems send
    /// a notch twice), or for each stretch a trackpad scrolls.
    pub(crate) fn editor_wheel_zoom(&mut self, ui: &Ui, area: Rect) {
        if !self.config.settings.editor.mouse_wheel_zoom {
            return;
        }
        let (lines, points, over) = ui.input(|i| {
            let over = i.pointer.hover_pos().is_some_and(|p| area.contains(p));
            let (mut lines, mut points) = (0.0, 0.0);
            for e in &i.raw.events {
                if let Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } = e
                    && modifiers.command
                {
                    match unit {
                        MouseWheelUnit::Point => points += delta.y + delta.x,
                        _ => lines += delta.y + delta.x,
                    }
                }
            }
            (lines, points, over)
        });
        if !over || (lines == 0.0 && points == 0.0) {
            return;
        }
        // Once a frame, whichever side of a split editor is pointed at.
        let pass = ui.ctx().cumulative_pass_nr();
        if self.wheel_pass == Some(pass) {
            return;
        }
        self.wheel_pass = Some(pass);
        let mut step = lines.signum();
        if lines == 0.0 {
            self.wheel_points += points;
            step = (self.wheel_points / POINTS_A_STEP).trunc();
            self.wheel_points -= step * POINTS_A_STEP;
        }
        if step != 0.0 {
            self.editor_zoom(step);
        }
    }

    /// The text of the editor some points bigger (or smaller, below 0), or
    /// (0) back to its first size.
    pub(crate) fn editor_zoom(&mut self, step: f32) {
        let first = vyron_settings::Settings::default()
            .appearance
            .editor_font_size;
        let now = self.config.settings.appearance.editor_font_size;
        let size = if step == 0.0 {
            first
        } else {
            (now.round() + step).clamp(SMALLEST, BIGGEST)
        };
        if size != now {
            self.change_settings(|s| s.appearance.editor_font_size = size);
        }
        let t = self.strings();
        self.say(Level::Info, fill(t.editor_font_size_now, &[&size]));
    }
}
