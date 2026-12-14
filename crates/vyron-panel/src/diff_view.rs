//! A change between two texts, line by line, as the tools show it.

use crate::look::{Palette, mix};
use egui::{FontId, Frame, Margin, RichText, Ui};
use vyron_git::{DiffLine, diff_lines, unified};

/// A line of the change, as shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A line both texts have.
    Same(String),
    /// A line only the old text has.
    Removed(String),
    /// A line only the new text has.
    Added(String),
    /// So many unchanged lines, not shown.
    Skipped(usize),
}

/// The lines of a change: those removed, those added, three around each.
pub fn diff_rows(old: &[&str], new: &[&str]) -> Vec<Row> {
    let hunks = diff_lines(old, new);
    unified(&hunks, old.len(), new.len(), 3)
        .into_iter()
        .map(|l| match l {
            DiffLine::Same(i, _) => Row::Same(old[i].to_owned()),
            DiffLine::Removed(i) => Row::Removed(old[i].to_owned()),
            DiffLine::Added(j) => Row::Added(new[j].to_owned()),
            DiffLine::Skipped(n) => Row::Skipped(n),
        })
        .collect()
}

/// Paints the lines of a change; `whole`, without cutting them into
/// several (in a scroll area that goes sideways).
pub fn paint_rows(ui: &mut Ui, rows: &[Row], whole: bool, colors: &Palette) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let font = FontId::monospace(12.5);
    for row in rows {
        let (sign, text, fill, color) = match row {
            Row::Same(s) => (" ", s.as_str(), None, colors.text_muted),
            Row::Removed(s) => (
                "−",
                s.as_str(),
                Some(mix(colors.surface, colors.error, 0.16)),
                colors.text,
            ),
            Row::Added(s) => (
                "+",
                s.as_str(),
                Some(mix(colors.surface, colors.success, 0.16)),
                colors.text,
            ),
            Row::Skipped(n) => {
                ui.label(
                    RichText::new(format!("  ⋯ {n}"))
                        .font(font.clone())
                        .color(colors.text_muted),
                );
                continue;
            }
        };
        let frame = Frame::new()
            .fill(fill.unwrap_or(egui::Color32::TRANSPARENT))
            .inner_margin(Margin::symmetric(4, 1));
        frame.show(ui, |ui| {
            // In a scroll area that goes sideways, the lines are as long as
            // they are.
            let width = ui.available_width();
            if width.is_finite() {
                ui.set_min_width(width);
            }
            let label = egui::Label::new(
                RichText::new(format!("{sign} {}", text.replace('\t', "    ")))
                    .font(font.clone())
                    .color(color),
            );
            ui.add(if whole { label.extend() } else { label });
        });
    }
}
