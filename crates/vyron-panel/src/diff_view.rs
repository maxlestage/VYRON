//! A change between two texts, line by line, as the tools show it.

use crate::host::Host;
use crate::look::{Palette, mix};
use egui::{Align2, Color32, FontId, Frame, Margin, RichText, ScrollArea, Sense, Ui, vec2};
use std::path::Path;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::{DocumentId, TextVersion};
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

/// The lines of a text, as the editor counts them.
pub fn split_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
        .collect()
}

/// What the text of a file is now: a version of its open document, or the
/// file on the disk as it was when last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stamp {
    /// The open document: its id and the version of its text.
    Document(DocumentId, TextVersion),
    /// The file: when it was written, and its size.
    Disk(Option<std::time::SystemTime>, u64),
}

impl Stamp {
    /// The stamp of the text of `path` now, without reading it.
    pub fn of(host: &dyn Host, path: &Path) -> Stamp {
        match host.document_version(path) {
            Some((id, version)) => Stamp::Document(id, version),
            None => {
                let meta = std::fs::metadata(path).ok();
                Stamp::Disk(
                    meta.as_ref().and_then(|m| m.modified().ok()),
                    meta.map_or(0, |m| m.len()),
                )
            }
        }
    }
}

/// The lines of differences, numbered on both sides: what was removed in
/// red, what was added in green, what did not change between them.
pub fn numbered(
    ui: &mut Ui,
    salt: &str,
    old_lines: &[String],
    new_lines: &[String],
    lines: &[DiffLine],
    t: &'static Strings,
    colors: &Palette,
) {
    let font = FontId::monospace(13.0);
    let row = 19.0;
    ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .show_rows(ui, row, lines.len(), |ui, range| {
            for line in &lines[range] {
                let (bg, sign, a, b, text, color) = match line {
                    DiffLine::Same(i, j) => (
                        Color32::TRANSPARENT,
                        " ",
                        Some(*i),
                        Some(*j),
                        new_lines.get(*j).cloned().unwrap_or_default(),
                        colors.text,
                    ),
                    DiffLine::Removed(i) => (
                        mix(colors.background, colors.error, 0.16),
                        "−",
                        Some(*i),
                        None,
                        old_lines.get(*i).cloned().unwrap_or_default(),
                        colors.text,
                    ),
                    DiffLine::Added(j) => (
                        mix(colors.background, colors.success, 0.16),
                        "+",
                        None,
                        Some(*j),
                        new_lines.get(*j).cloned().unwrap_or_default(),
                        colors.text,
                    ),
                    DiffLine::Skipped(n) => (
                        mix(colors.background, colors.text_muted, 0.08),
                        "",
                        None,
                        None,
                        fill(t.diff_skipped, &[n]),
                        colors.text_muted,
                    ),
                };
                let width = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 0.0, bg);
                let num = |n: Option<usize>| n.map(|n| (n + 1).to_string()).unwrap_or_default();
                p.text(
                    rect.left_center() + vec2(34.0, 0.0),
                    Align2::RIGHT_CENTER,
                    num(a),
                    font.clone(),
                    colors.gutter,
                );
                p.text(
                    rect.left_center() + vec2(74.0, 0.0),
                    Align2::RIGHT_CENTER,
                    num(b),
                    font.clone(),
                    colors.gutter,
                );
                p.text(
                    rect.left_center() + vec2(86.0, 0.0),
                    Align2::LEFT_CENTER,
                    sign,
                    font.clone(),
                    color,
                );
                p.text(
                    rect.left_center() + vec2(102.0, 0.0),
                    Align2::LEFT_CENTER,
                    text.replace('\t', "    "),
                    font.clone(),
                    color,
                );
            }
        });
}
