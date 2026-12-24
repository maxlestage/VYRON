//! What is written after a line: the pills of what can be clicked, its
//! problems, the values of its variables, who last changed it; and the
//! waves under its words.

use super::Frame;
use super::line::TextLine;
use super::pills::Pills;
use crate::lens::Lenses;
use crate::memory::PinMark;
use egui::{Align2, Color32, FontId, Galley, Painter, Rect, Stroke, pos2, vec2};
use std::sync::Arc;
use vyron_core::Language;
use vyron_highlight::Span;
use vyron_panel::look::mix;

/// What there is to write at the end of the lines of a frame.
pub(super) struct Notes<'a> {
    pub language: Language,
    /// The lines of the requests of a file of HTTP requests.
    pub http: Vec<usize>,
    /// The code lenses, when they are shown.
    pub lenses: Option<Lenses>,
    /// The entries of Project Memory.
    pub pins: &'a [PinMark],
    /// The problems of the language server.
    pub marks: Arc<Vec<crate::lsp::Mark>>,
    /// The values of the variables of each line, while debugging.
    pub values: &'a [(usize, String)],
    /// The error the program debugged stopped on: its line, and what it is.
    pub error: Option<&'a (usize, String)>,
    /// Who last changed the line of the caret.
    pub blame: Option<(usize, String, String)>,
    /// The line of a suggestion: nothing is written at its end.
    pub ghost: Option<usize>,
}

/// Where what follows a line goes.
struct End<'a> {
    painter: &'a Painter,
    f: &'a Frame<'a>,
    /// The end of what is written, from the left of the text.
    x: f32,
    /// The top of the last row of the line, on the screen.
    y: f32,
}

impl End<'_> {
    /// A pill `gap` after what is written, on a tint of a color.
    fn pill(&mut self, gap: f32, text: Arc<Galley>, tint: Color32, color: Color32) -> Rect {
        let Frame {
            char_w,
            row,
            origin,
            ..
        } = *self.f;
        let pill = Rect::from_min_size(
            pos2(origin.x + self.x + gap, self.y + 2.0),
            vec2(text.size().x + char_w * 1.6, row - 4.0),
        );
        self.painter.rect_filled(pill, 6.0, tint);
        let at = pos2(
            pill.min.x + char_w * 0.8,
            pill.center().y - text.size().y / 2.0,
        );
        self.painter.galley(at, text, color);
        self.x += pill.width() + gap;
        pill
    }

    /// The font of what is written beside the text.
    fn font(&self) -> FontId {
        FontId::proportional(self.f.options.font_size * 0.8)
    }

    /// A folded block: what it hides, in a pill; a click opens it.
    fn fold(&mut self, line: usize, closer: &str, pills: &mut Pills) {
        let (painter, ty) = (self.painter, self.y);
        let Frame {
            options,
            colors,
            char_w,
            row,
            origin,
            ..
        } = *self.f;
        let closer = closer.trim();
        let word = crate::fold::is_end(closer) || crate::fold::shell_end(closer).is_some();
        let shown = if closer.starts_with(['}', ']', ')']) || word {
            format!("⋯ {closer}")
        } else {
            "⋯".to_owned()
        };
        let galley = painter.layout_no_wrap(
            shown,
            FontId::monospace(options.font_size * 0.92),
            colors.text_muted,
        );
        let pill = Rect::from_min_size(
            pos2(origin.x + self.x + char_w * 0.6, ty + 2.0),
            vec2(galley.size().x + char_w * 1.4, row - 4.0),
        );
        painter.rect_filled(pill, 4.0, mix(colors.background, colors.accent, 0.14));
        painter.galley(
            pill.center() - galley.size() / 2.0,
            galley,
            colors.text_muted,
        );
        self.x += pill.width() + char_w * 0.6;
        pills.folds.push((line, pill));
    }

    /// A request of a file of HTTP requests: a pill to send it.
    fn request(&mut self, line: usize, pills: &mut Pills) {
        let Frame {
            options,
            colors,
            char_w,
            ..
        } = *self.f;
        let galley = self.painter.layout_no_wrap(
            format!("{}  {}", vyron_panel::icons::PLAY, options.http_send),
            self.font(),
            colors.success,
        );
        let tint = mix(colors.background, colors.success, 0.14);
        let pill = self.pill(char_w * 2.0, galley, tint, colors.success);
        pills.http.push((line, pill));
    }

    /// The code lenses of the line: run, references, implementations.
    fn lenses(&mut self, line: usize, lenses: &Lenses, pills: &mut Pills) {
        let Frame { colors, char_w, .. } = *self.f;
        let mut gap = char_w * 2.0;
        for (at, lens) in lenses.of_line(line) {
            let Some(command) = &lens.command else {
                continue;
            };
            let run = command.command.ends_with("runSingle");
            let (color, tint) = if run {
                (colors.success, colors.success)
            } else {
                (colors.text_muted, colors.accent)
            };
            let title = command.title.trim().to_owned();
            let galley = self
                .painter
                .layout_no_wrap(title.clone(), self.font(), color);
            let pill = self.pill(gap, galley, mix(colors.background, tint, 0.1), color);
            gap = char_w * 0.6;
            pills.lens.push((at, pill, title));
        }
    }

    /// The entries of Project Memory pinned to the line, in pills.
    fn pins(&mut self, line: usize, pins: &[PinMark], pills: &mut Pills) {
        let Frame { colors, char_w, .. } = *self.f;
        let first_pin = pins.partition_point(|p| p.line < line);
        for p in pins[first_pin..].iter().take_while(|p| p.line == line) {
            let color = crate::memory::kind_color(p.kind, colors);
            let mut shown: String = p.title.chars().take(60).collect();
            if p.title.chars().count() > 60 {
                shown.push('…');
            }
            let galley = self.painter.layout_no_wrap(
                format!("{}  {shown}", crate::memory::kind_icon(p.kind)),
                self.font(),
                mix(colors.background, color, 0.9),
            );
            let tint = mix(colors.background, color, 0.13);
            let pill = self.pill(char_w * 2.0, galley, tint, colors.text);
            pills
                .pins
                .push((p.id, pill, p.title.clone(), p.body.clone()));
        }
    }

    /// The problems of the language server: a wave under their text, and
    /// the first one written at the end of the line, unless something is
    /// (`told`). Gives whether something is written there now.
    fn problems(&self, line: &TextLine<'_>, marks: &[crate::lsp::Mark], mut told: bool) -> bool {
        let (painter, f, tail, ty) = (self.painter, self.f, self.x, self.y);
        let Frame {
            options,
            colors,
            char_w,
            row,
            origin,
            ..
        } = *f;
        let (line_start, line_end) = (line.start, line.start + line.laid.len);
        for m in marks {
            if m.range.start > line_end {
                break;
            }
            let on_line = m.range.end >= line_start
                && (m.range.end > line_start || m.range.start == m.range.end);
            if !on_line {
                continue;
            }
            let color = crate::lsp::severity_color(m.severity, colors);
            let a = m.range.start.max(line_start) - line_start;
            let b = m.range.end.min(line_end) - line_start;
            for [p0, p1] in line.under(f, a, b, 2.5) {
                let (x0, mut x1, base) = (p0.x, p1.x, p0.y);
                if x1 - x0 < char_w {
                    x1 = x0 + char_w;
                }
                if m.severity == vyron_lsp::proto::Severity::Hint {
                    painter.line_segment(
                        [pos2(x0, base + 1.0), pos2(x1, base + 1.0)],
                        Stroke::new(1.0, mix(colors.background, color, 0.6)),
                    );
                } else {
                    let mut points = Vec::new();
                    let mut x = x0;
                    let mut up = true;
                    while x < x1 {
                        points.push(pos2(x, if up { base - 1.2 } else { base + 1.2 }));
                        x += 2.0;
                        up = !up;
                    }
                    points.push(pos2(x1, base));
                    painter.add(egui::Shape::line(points, Stroke::new(1.0, color)));
                }
            }
            if options.inline_problems
                && !told
                && m.severity <= vyron_lsp::proto::Severity::Warning
                && m.range.start >= line_start
            {
                told = true;
                let first = m.message.lines().next().unwrap_or_default();
                let mut shown: String = first.chars().take(120).collect();
                if first.chars().count() > 120 {
                    shown.push('…');
                }
                painter.text(
                    pos2(origin.x + tail + char_w * 3.0, ty + row / 2.0),
                    Align2::LEFT_CENTER,
                    shown,
                    FontId::proportional(options.font_size * 0.82),
                    mix(colors.background, color, 0.75),
                );
            }
        }

        told
    }

    /// The words of prose spelled wrong: a dotted wave.
    fn spelling(&self, line: &TextLine<'_>, spans: &[Span], language: Language) {
        let (painter, f) = (self.painter, self.f);
        if f.options.spell && !line.long {
            for r in crate::spell::mistakes(line.text, spans, language) {
                for [p0, p1] in line.under(f, r.start, r.end, 2.0) {
                    let (x0, x1, base) = (p0.x, p1.x, p0.y);
                    let mut points = Vec::new();
                    let mut x = x0;
                    let mut up = true;
                    while x < x1 {
                        points.push(pos2(x, if up { base - 1.0 } else { base + 1.0 }));
                        x += 2.5;
                        up = !up;
                    }
                    points.push(pos2(x1, base));
                    painter.add(egui::Shape::line(points, Stroke::new(1.0, f.colors.info)));
                }
            }
        }
    }

    /// While debugging: the error the program stopped on, at this line.
    fn error(&mut self, said: &str) {
        let options = self.f.options;
        let color = self.f.colors.error;
        let text = self.painter.layout_no_wrap(
            said.to_owned(),
            FontId::proportional(options.font_size * 0.82),
            color,
        );
        self.pill(self.f.char_w * 2.0, text, color.gamma_multiply(0.14), color);
    }

    /// While debugging: the values of the variables of the line.
    fn values(&self, said: &str) {
        let (painter, tail, ty) = (self.painter, self.x, self.y);
        let Frame {
            options,
            colors,
            char_w,
            row,
            origin,
            ..
        } = *self.f;
        let galley = painter.layout_no_wrap(
            said.to_owned(),
            FontId::monospace(options.font_size * 0.82),
            mix(colors.background, colors.warning, 0.8),
        );
        let pos = pos2(
            origin.x + tail + char_w * 3.0,
            ty + (row - galley.size().y) / 2.0,
        );
        let back = Rect::from_min_size(pos, galley.size()).expand2(vec2(5.0, 1.0));
        painter.rect_filled(back, 4.0, colors.warning.gamma_multiply(0.10));
        painter.galley(pos, galley, colors.text);
    }

    /// Who last changed the line of the caret.
    fn blame(&self, said: &str, details: &str, pills: &mut Pills) {
        let (painter, tail, ty) = (self.painter, self.x, self.y);
        let Frame {
            options,
            colors,
            char_w,
            row,
            origin,
            ..
        } = *self.f;
        let galley = painter.layout_no_wrap(
            said.to_owned(),
            FontId::proportional(options.font_size * 0.8),
            mix(colors.background, colors.text_muted, 0.6),
        );
        let pos = pos2(
            origin.x + tail + char_w * 4.0,
            ty + (row - galley.size().y) / 2.0,
        );
        pills.blame = Some((Rect::from_min_size(pos, galley.size()), details.to_owned()));
        painter.galley(pos, galley, colors.text_muted);
    }
}

/// Writes what follows a line; `closer` is the last line of the block
/// folded on it.
pub(super) fn show(
    painter: &Painter,
    f: &Frame<'_>,
    line: &TextLine<'_>,
    spans: &[Span],
    closer: Option<&str>,
    notes: &Notes<'_>,
    pills: &mut Pills,
) {
    let n = line.number;
    // What follows the line goes after its last row.
    let at = line.laid.end();
    let mut end = End {
        painter,
        f,
        x: at.x,
        y: line.y + at.y,
    };
    if let Some(closer) = closer {
        end.fold(n, closer, pills);
    }
    if notes.http.binary_search(&n).is_ok() {
        end.request(n, pills);
    }
    if let Some(lenses) = &notes.lenses {
        end.lenses(n, lenses, pills);
    }
    end.pins(n, notes.pins, pills);
    let error = notes.error.filter(|(at, _)| *at == n);
    if let Some((_, said)) = error {
        end.error(said);
    }
    // The error of the program comes before what the language server says.
    let silent = notes.ghost == Some(n) || error.is_some();
    let told = end.problems(line, &notes.marks, silent);
    end.spelling(line, spans, notes.language);
    if told && error.is_none() {
        return;
    }
    if let Ok(i) = notes.values.binary_search_by_key(&n, |(l, _)| *l) {
        end.values(&notes.values[i].1);
    } else if let Some((at, said, details)) = &notes.blame
        && *at == n
    {
        // Unless a problem is written there.
        end.blame(said, details, pills);
    }
}
