//! The minimap: the whole file in small, on the right.

use super::colorable;
use crate::document::Document;
use crate::wrap::Rows;
use egui::{Color32, FontId, Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use vyron_editor::TextVersion;
use vyron_highlight::{self as highlight, Kind};
use vyron_panel::look::{Palette, mix};

/// What the minimap was drawn for.
#[derive(Debug, Clone, PartialEq)]
struct MinimapKey {
    version: TextVersion,
    language: vyron_core::Language,
    first: usize,
    last: usize,
    size: egui::Vec2,
    colors: [Color32; 3],
}

/// The minimap as last drawn: it is drawn again only when something changed.
#[derive(Debug, Clone)]
pub struct Minimap {
    key: MinimapKey,
    mesh: egui::Mesh,
    regions: Vec<(f32, String)>,
}

/// Where the editor is scrolled to.
pub(super) struct Scroll<'a> {
    pub pane: usize,
    pub offset: f32,
    pub view: f32,
    pub content: f32,
    pub row: f32,
    /// The rows: the minimap shows every line, folded or not, on one row.
    pub folds: &'a Rows,
}

/// The whole file in small: the code as strokes in its colors, the names
/// of its sections, and the part on screen. A click or a drag scrolls there.
pub(super) fn show(
    ui: &mut Ui,
    doc: &mut Document,
    map: Rect,
    scroll: &Scroll<'_>,
    colors: &Palette,
) {
    const LINE: f32 = 2.0;
    const CHAR: f32 = 1.1;
    let lines = doc.buffer.rope().len_lines();
    let painter = ui.painter_at(map);
    painter.line_segment(
        [map.left_top(), map.left_bottom()],
        Stroke::new(1.0, mix(colors.background, colors.border, 0.6)),
    );
    let fits = (map.height() / LINE).floor() as usize;
    let max_offset = (scroll.content - scroll.view).max(1.0);
    let fraction = (scroll.offset / max_offset).clamp(0.0, 1.0);
    let first = if lines > fits {
        ((lines - fits) as f32 * fraction).round() as usize
    } else {
        0
    };
    let last = (first + fits).min(lines);
    let key = MinimapKey {
        version: doc.buffer.version(),
        language: doc.language,
        first,
        last,
        size: map.size(),
        colors: [colors.text, colors.accent, colors.background],
    };
    if doc.view.minimap.as_ref().is_none_or(|m| m.key != key) {
        let mut mesh = egui::Mesh::default();
        let tab = doc.buffer.indent.tab_size.max(1);
        let language = doc.language;
        let rope = doc.buffer.rope();
        let mut state = doc
            .view
            .highlight
            .start_of(first.min(lines - 1), language, |i| colorable(rope, i));
        let left = 8.0;
        let right = map.width() - 4.0;
        let mut regions = Vec::new();
        // The columns the map has room for.
        let room = ((right - left) / CHAR).max(0.0) as usize + 1;
        for line in first..last {
            // A long line: its start only, not coloured.
            let (text, spans) = match colorable(rope, line) {
                Some(text) => {
                    let (spans, next) = highlight::spans(&text, language, state);
                    doc.view.highlight.note(line + 1, next);
                    state = next;
                    (text, spans)
                }
                None => {
                    doc.view.highlight.note(line + 1, state);
                    let start = rope.line_to_char(line);
                    (rope.slice(start, start + room), Vec::new())
                }
            };
            let y = (line - first) as f32 * LINE;
            if let Some(name) = highlight::region(&text) {
                regions.push((y, name));
            }
            // Runs of characters that are not spaces, in the color of their piece.
            let mut col = 0usize;
            let mut run: Option<(usize, Kind)> = None;
            let mut s = 0;
            let chars: Vec<char> = text.chars().collect();
            let mut draw = |from: usize, to: usize, kind: Kind| {
                let x0 = left + from as f32 * CHAR;
                if x0 >= right {
                    return;
                }
                let x1 = (left + to as f32 * CHAR).min(right);
                let color = colors.syntax(kind).gamma_multiply(0.62);
                mesh.add_colored_rect(
                    Rect::from_min_max(pos2(x0, y), pos2(x1, y + LINE - 0.6)),
                    color,
                );
            };
            for (i, &c) in chars.iter().enumerate() {
                while s < spans.len() && spans[s].end <= i {
                    s += 1;
                }
                let kind = match spans.get(s) {
                    Some(span) if span.start <= i => span.kind,
                    _ => Kind::Text,
                };
                let width = if c == '\t' { tab - col % tab } else { 1 };
                if c.is_whitespace() {
                    if let Some((from, k)) = run.take() {
                        draw(from, col, k);
                    }
                } else {
                    match run {
                        Some((_, k)) if k == kind => {}
                        Some((from, k)) => {
                            draw(from, col, k);
                            run = Some((col, kind));
                        }
                        None => run = Some((col, kind)),
                    }
                }
                col += width;
            }
            if let Some((from, k)) = run {
                draw(from, col, k);
            }
        }
        doc.view.minimap = Some(Minimap { key, mesh, regions });
    }
    let Some(cached) = doc.view.minimap.as_ref() else {
        return;
    };
    let mut mesh = cached.mesh.clone();
    mesh.translate(map.min.to_vec2());
    painter.add(egui::Shape::mesh(mesh));
    let regions: Vec<(f32, String)> = cached
        .regions
        .iter()
        .map(|(y, name)| (map.top() + y, name.clone()))
        .collect();

    // The part on screen.
    let top_row = scroll.offset / scroll.row;
    let top_line = scroll.folds.line_of(top_row as usize) as f32 + top_row.fract();
    let bottom_row = ((scroll.offset + scroll.view) / scroll.row) as usize;
    let shown_lines = (scroll.folds.line_of(bottom_row) as f32 - top_line).max(1.0);
    let slider = Rect::from_min_size(
        pos2(
            map.left() + 1.0,
            map.top() + (top_line - first as f32) * LINE,
        ),
        vec2(map.width() - 1.0, shown_lines * LINE),
    );
    let id = Id::unique(("vyron-minimap", doc.id, scroll.pane));
    let r = ui.interact(map, id, Sense::click_and_drag());
    let hot = r.hovered() || r.dragged();
    painter.rect_filled(
        slider,
        0.0,
        if hot {
            mix(colors.background, colors.text, 0.12).gamma_multiply(0.7)
        } else {
            mix(colors.background, colors.text, 0.07).gamma_multiply(0.6)
        },
    );

    // The names of the sections.
    let font = FontId::proportional(10.0);
    let mut last_y = f32::NEG_INFINITY;
    for (y, name) in regions {
        if y < last_y + 14.0 {
            continue;
        }
        last_y = y;
        let galley = painter.layout_no_wrap(name, font.clone(), colors.text);
        let at = pos2(map.left() + 6.0, (y - 1.0).min(map.bottom() - 14.0));
        let back = Rect::from_min_size(at - vec2(2.0, 1.0), galley.size() + vec2(4.0, 2.0));
        painter.rect_filled(back, 3.0, colors.background.gamma_multiply(0.85));
        painter.galley(at, galley, colors.text);
    }

    if let Some(pos) = r.interact_pointer_pos()
        && (r.clicked() || r.dragged())
    {
        let line = first as f32 + (pos.y - map.top()) / LINE;
        let line = (line.max(0.0) as usize).min(lines.saturating_sub(1));
        let row = scroll.folds.row_of(line) as f32;
        let half = scroll.view / scroll.row / 2.0;
        let offset = ((row - half) * scroll.row).clamp(0.0, max_offset);
        doc.view.scroll_to = Some(offset);
        ui.ctx().request_repaint();
    }
    r.on_hover_cursor(egui::CursorIcon::Default);
}
