//! The colours written in the code: a square of each before it, and a
//! click on the square picks another, written back the same way (`#hex`,
//! `rgb()`, `hsl()`, `Color32::from_rgb()`).

use crate::colors::{self, Color, Form};
use crate::document::Document;
use crate::inlay::Hint;
use egui::{Color32, Pos2};
use vyron_editor::TextVersion;
use vyron_panel::look::Palette;

/// The size of the square, against the text.
pub const SCALE: f32 = 0.72;

/// What the square of a hint is written with: two characters on the
/// colour, and a gap.
const SQUARE: &str = "   ";

/// A colour written in a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its first character in the line.
    pub column: usize,
    /// How many characters it is written with.
    pub len: usize,
    /// The colour.
    pub color: Color32,
    /// How it is written.
    pub form: Form,
    /// As written.
    pub text: String,
}

/// The colours written in a line; `style` for a style sheet.
pub fn found(line: &str, style: bool) -> Vec<Found> {
    // Most lines have no colour: no need to look closely.
    if !line.contains(['#', '(']) {
        return Vec::new();
    }
    let mut out: Vec<Found> = colors::colors_in(line, style)
        .into_iter()
        .map(|(start, text, color, form)| Found {
            column: line[..start].chars().count(),
            len: text.chars().count(),
            color: to_egui(color),
            form,
            text,
        })
        .collect();
    out.sort_by_key(|f| f.column);
    // `rgb(…)` inside `from_rgb(…)` is one colour.
    out.dedup_by(|b, a| b.column < a.column + a.len);
    out
}

/// The colour for egui.
pub fn to_egui(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, (c.a * 255.0).round() as u8)
}

/// The colour of egui, for the code.
fn from_egui(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color {
        r,
        g,
        b,
        a: f32::from(a) / 255.0,
    }
}

/// The hints of a line with a square before each colour, in the order of
/// the text.
pub fn with_hints(hints: &[Hint], found: &[Found]) -> Vec<Hint> {
    let mut out = hints.to_vec();
    out.extend(found.iter().map(|f| Hint {
        line: hints.first().map_or(0, |h| h.line),
        column: f.column,
        text: SQUARE.into(),
        swatch: Some(f.color),
    }));
    out.sort_by_key(|h| h.column);
    out
}

/// A colour being picked.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    /// Where it is written in the text.
    pub start: usize,
    /// How many characters.
    pub len: usize,
    /// How it is written.
    pub form: Form,
    /// As it was first written, for the way to write it.
    pub was: String,
    /// The colour now.
    pub color: Color32,
    /// The version of the text with it.
    pub version: TextVersion,
    /// Where the picker shows.
    pub at: Pos2,
    /// When it opened: the click that opened it does not close it.
    pub opened: f64,
}

impl Pick {
    /// A colour found in a line that starts at `line_start`.
    pub fn new(f: &Found, line_start: usize, version: TextVersion, at: Pos2, now: f64) -> Pick {
        Pick {
            start: line_start + f.column,
            len: f.len,
            form: f.form,
            was: f.text.clone(),
            color: f.color,
            version,
            at,
            opened: now,
        }
    }

    /// Writes a new colour in the text, in place of the one there; one
    /// step of the history however many times it changes.
    pub fn write(&mut self, doc: &mut Document, color: Color32) {
        let text = colors::write_color(self.form, &self.was, from_egui(color));
        doc.buffer.retouch(self.start..self.start + self.len, &text);
        self.len = text.chars().count();
        self.color = color;
        self.version = doc.buffer.version();
    }
}

/// Shows the picker of the colour being picked, if any. Returns whether
/// the text changed.
pub fn show_picker(ui: &mut egui::Ui, doc: &mut Document, colors: &Palette, id: egui::Id) -> bool {
    let Some(mut pick) = doc.view.color_pick.take() else {
        return false;
    };
    // The text changed otherwise (undone, typed): the picker closes.
    if pick.version != doc.buffer.version() {
        return false;
    }
    let ctx = ui.ctx().clone();
    let mut color = pick.color;
    let mut changed = false;
    let area = egui::Area::new(id.with("color-pick"))
        .order(egui::Order::Foreground)
        .fixed_pos(pick.at)
        .constrain(true)
        .show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                changed = egui::color_picker::color_picker_color32(
                    ui,
                    &mut color,
                    egui::color_picker::Alpha::OnlyBlend,
                );
                let written = colors::write_color(pick.form, &pick.was, from_egui(color));
                ui.label(
                    egui::RichText::new(written)
                        .monospace()
                        .color(colors.text_muted),
                );
            });
        });
    if changed && color != pick.color {
        pick.write(doc, color);
    }
    let (escape, pressed, now) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Escape),
            i.pointer.primary_pressed(),
            i.time,
        )
    });
    let outside = pressed
        && now > pick.opened + 0.05
        && !ctx
            .pointer_interact_pos()
            .is_some_and(|p| area.response.rect.contains(p));
    if !escape && !outside {
        doc.view.color_pick = Some(pick);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_of_a_line_and_their_squares() {
        let line = "let accent = Color32::from_rgb(30, 144, 255); // #1e90ff";
        let f = found(line, false);
        assert_eq!(f.len(), 2);
        assert_eq!((f[0].column, f[0].form), (22, Form::Code));
        assert_eq!(f[0].color, Color32::from_rgb(30, 144, 255));
        assert_eq!(f[1].text, "#1e90ff");
        // In a style sheet, the short forms too; selectors are not colours.
        let css = found("a { color: #fff; background: rgb(0 0 0 / 50%); }", true);
        assert_eq!(css.len(), 2);
        assert!(found("#main { margin: 0 }", true).is_empty());
        assert!(found("no colour here", false).is_empty());
        // The squares go among the hints, in the order of the text.
        let hint = Hint {
            line: 4,
            column: 20,
            text: ": u8".into(),
            swatch: None,
        };
        let hints = with_hints(&[hint], &f);
        let columns: Vec<usize> = hints.iter().map(|h| h.column).collect();
        assert_eq!(columns, [20, 22, f[1].column]);
        assert_eq!(hints[1].swatch, Some(f[0].color));
        assert_eq!(hints[1].line, 4);
    }

    #[test]
    fn a_colour_picked_is_written_back_the_same_way() {
        let mut doc = Document::untitled(
            vyron_filesystem::DocumentIds::default().give(),
            "style".into(),
        );
        doc.buffer =
            vyron_editor::Buffer::new("a {\n  color: #1E90FF;\n  b: hsl(210, 40%, 12%);\n}\n");
        let rope = doc.buffer.rope().clone();
        let line = rope.line(1);
        let f = &found(&line, true)[0];
        let mut pick = Pick::new(
            f,
            rope.line_to_char(1),
            doc.buffer.version(),
            Pos2::ZERO,
            0.0,
        );
        pick.write(&mut doc, Color32::from_rgb(255, 0, 128));
        pick.write(&mut doc, Color32::from_rgb(255, 16, 128));
        // Capitals kept; the rest of the line untouched.
        assert_eq!(doc.buffer.rope().line(1), "  color: #FF1080;");
        assert_eq!(pick.version, doc.buffer.version());
        let line = doc.buffer.rope().line(2);
        let f = &found(&line, true)[0];
        let start = doc.buffer.rope().line_to_char(2);
        let mut hsl = Pick::new(f, start, doc.buffer.version(), Pos2::ZERO, 0.0);
        hsl.write(&mut doc, Color32::from_rgb(0, 0, 0));
        assert!(doc.buffer.rope().line(2).starts_with("  b: hsl(0, 0%, 0%)"));
        // Each colour is one step of the history.
        doc.buffer.undo();
        doc.buffer.undo();
        assert_eq!(doc.buffer.rope().line(1), "  color: #1E90FF;");
    }
}
