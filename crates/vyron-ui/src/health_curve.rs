//! The score of the project over the last days, as a curve.

use crate::look::{Palette, mix};
use egui::{Align2, FontId, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_tools::work_journal::day_name;
use vyron_understand::health::{GRADES, Kind, grade};
use vyron_understand::health_days::{Day, SHOWN_DAYS, before, days_between};

/// Its height.
const HEIGHT: f32 = 132.0;
/// The room of the grades, on the left, and of the score, on the right.
const SIDES: (f32, f32) = (20.0, 34.0);
/// The room of the dates, under it.
const UNDER: f32 = 16.0;
/// The fewest days it spans: two days side by side are not a trend.
const LEAST_DAYS: i32 = 14;
/// With more days than that, only the first and the last have a dot.
const MOST_DOTS: usize = 31;

/// The change of a score, with its sign: `+12`, `−3`, `±0`.
pub(crate) fn signed(change: i32) -> String {
    match change {
        0 => "±0".to_owned(),
        1.. => format!("+{change}"),
        _ => format!("−{}", change.unsigned_abs()),
    }
}

/// A day in words: its score, and what took points.
fn told(day: &Day, t: &'static Strings, title: impl Fn(Kind, usize) -> String) -> String {
    let mut out = format!(
        "{}  ·  {}  {}",
        day_name(t, day.day),
        grade(day.score),
        fill(t.ph_score, &[&day.score])
    );
    for &(kind, count) in &day.steps {
        out.push_str(&format!("\n−{}  {}", kind.points(), title(kind, count)));
    }
    out
}

/// Draws the curve of `days` (oldest first, two at least).
pub(crate) fn show(
    ui: &mut Ui,
    days: &[Day],
    t: &'static Strings,
    colors: &Palette,
    title: impl Fn(Kind, usize) -> String,
) {
    let (Some(first), Some(last)) = (days.first(), days.last()) else {
        return;
    };
    // The last day read is on the right: today, or the last day kept of a
    // folder that is not trusted any more.
    let span = days_between(first.day, last.day).clamp(LEAST_DAYS, SHOWN_DAYS);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let summary = fill(
        t.ph_curve_words,
        &[
            &days.len(),
            &day_name(t, first.day),
            &first.score,
            &day_name(t, last.day),
            &last.score,
        ],
    );
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &summary));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, colors.background);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + SIDES.0, rect.top() + 8.0),
        pos2(rect.right() - SIDES.1, rect.bottom() - UNDER - 4.0),
    );
    let y = |score: f32| plot.bottom() - plot.height() * score / 100.0;
    let small = FontId::proportional(9.5);
    // The grades: a line where each begins, its letter in the middle.
    let mut floor = 0u8;
    for top in GRADES.into_iter().chain([100]) {
        if floor > 0 {
            painter.hline(
                plot.x_range(),
                y(f32::from(floor)),
                Stroke::new(1.0, mix(colors.background, colors.border, 0.6)),
            );
        }
        painter.text(
            pos2(
                rect.left() + SIDES.0 / 2.0,
                y((f32::from(floor) + f32::from(top)) / 2.0),
            ),
            Align2::CENTER_CENTER,
            grade(floor),
            small.clone(),
            colors.text_muted,
        );
        floor = top;
    }
    let under = rect.bottom() - UNDER / 2.0 - 2.0;
    for (x, align, day) in [
        (plot.left(), Align2::LEFT_CENTER, before(last.day, span)),
        (plot.right(), Align2::RIGHT_CENTER, last.day),
    ] {
        painter.text(
            pos2(x, under),
            align,
            day_name(t, day),
            small.clone(),
            colors.text_muted,
        );
    }
    let point = |d: &Day| {
        let ago = days_between(d.day, last.day) as f32 / span as f32;
        pos2(
            plot.right() - plot.width() * ago.clamp(0.0, 1.0),
            y(f32::from(d.score.min(100))),
        )
    };
    let line: Vec<_> = days.iter().map(point).collect();
    painter.add(Shape::line(line.clone(), Stroke::new(2.0, colors.accent)));
    let dot = |at| {
        painter.circle_filled(at, 6.0, colors.background);
        painter.circle_filled(at, 4.0, colors.accent);
    };
    if line.len() <= MOST_DOTS {
        line.iter().copied().for_each(dot);
    } else {
        dot(line[0]);
        dot(line[line.len() - 1]);
    }
    painter.text(
        point(last) + vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        last.score,
        FontId::proportional(12.0),
        colors.text,
    );
    // The day at the pointer.
    if let Some(at) = response.hover_pos()
        && let Some(d) = days.iter().min_by(|a, b| {
            let far = |d: &Day| (point(d).x - at.x).abs();
            far(a).total_cmp(&far(b))
        })
    {
        let p = point(d);
        painter.vline(p.x, plot.y_range(), Stroke::new(1.0, colors.text_muted));
        dot(p);
        response.on_hover_text_at_pointer(told(d, t, title));
    }
}
