//! A workflow drawn: its steps on cards, in columns, each linked to those it
//! waits for. A card says in words what its colour says.

use super::learning::usual;
use super::view;
use super::{Going, Shown};
use egui::epaint::CubicBezierShape;
use egui::{Color32, Pos2, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui};
use egui::{UiBuilder, pos2, vec2};
use std::collections::BTreeSet;
use vyron_core::Strings;
use vyron_panel::look::{Palette, mix};
use vyron_workflow::{How, Learnt, Step, Usual, When, Workflow};

/// The width of a card.
const CARD_W: f32 = 236.0;
/// Its height: a name, what it does, and where it stands, on two lines.
const CARD_H: f32 = 78.0;
/// Between two columns, where the links bend.
const GAP_X: f32 = 56.0;
/// Between two cards of a column.
const GAP_Y: f32 = 14.0;
/// The height the links of a step take in a column they only go through.
const LANE: f32 = 12.0;
/// Around the drawing.
const PAD: f32 = 12.0;

/// What a column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// This step.
    Card(usize),
    /// The links of this step, on their way to columns further on.
    Lane(usize),
}

/// A link, from what is waited for to what waits.
#[derive(Debug, Clone, PartialEq)]
struct Link {
    from: usize,
    to: usize,
    /// Where it goes, from a card to the other, the lanes in between.
    way: Vec<Pos2>,
}

/// Where everything is.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Drawing {
    cards: Vec<Rect>,
    links: Vec<Link>,
    /// Its size.
    size: egui::Vec2,
}

/// How many steps come before each at least: its column. A step is always
/// after those it needs in [`Workflow::steps`].
fn columns(steps: &[Step]) -> Vec<usize> {
    let mut depth: Vec<usize> = Vec::new();
    for step in steps {
        let needs = step.needs.iter().map(|need| depth[*need] + 1);
        depth.push(needs.max().unwrap_or_default());
    }
    depth
}

/// The links worth drawing: `a → c` says nothing more once `a → b → c` is
/// there.
fn links(steps: &[Step]) -> Vec<(usize, usize)> {
    let mut before: Vec<BTreeSet<usize>> = Vec::new();
    for step in steps {
        let mut its: BTreeSet<usize> = step.needs.iter().copied().collect();
        for need in &step.needs {
            its.extend(&before[*need]);
        }
        before.push(its);
    }
    let mut all = Vec::new();
    for (to, step) in steps.iter().enumerate() {
        for from in &step.needs {
            let through = |other: &usize| other != from && before[*other].contains(from);
            if !step.needs.iter().any(through) {
                all.push((*from, to));
            }
        }
    }
    all
}

impl Drawing {
    pub(super) fn of(steps: &[Step]) -> Drawing {
        let depth = columns(steps);
        let links = links(steps);
        let mut held: Vec<Vec<Slot>> = Vec::new();
        held.resize(depth.iter().max().map_or(0, |last| last + 1), Vec::new());
        for (at, column) in depth.iter().enumerate() {
            held[*column].push(Slot::Card(at));
        }
        // Those of a step go together as long as they can.
        for from in 0..steps.len() {
            let its = links.iter().filter(|link| link.0 == from);
            if let Some(last) = its.map(|link| depth[link.1]).max() {
                for column in &mut held[depth[from] + 1..last] {
                    column.push(Slot::Lane(from));
                }
            }
        }
        let mut cards = vec![Rect::ZERO; steps.len()];
        // The height of the lanes of each step, column after column.
        let mut lanes: Vec<Vec<f32>> = vec![Vec::new(); steps.len()];
        let mut bottom = PAD;
        for (column, slots) in held.iter().enumerate() {
            let left = PAD + column as f32 * (CARD_W + GAP_X);
            // As close as can be to what they wait for: their links are
            // straight, and seldom cross.
            let leaves = |from: usize| {
                let through = column - depth[from] - 1;
                let lane = through.checked_sub(1).map(|last| lanes[from][last]);
                lane.unwrap_or(cards[from].center().y)
            };
            let middle = |slot: &Slot| match slot {
                Slot::Lane(from) => Some(leaves(*from)),
                Slot::Card(at) => {
                    let its = links.iter().filter(|link| link.1 == *at);
                    let all: Vec<f32> = its.map(|link| leaves(link.0)).collect();
                    (!all.is_empty()).then(|| all.iter().sum::<f32>() / all.len() as f32)
                }
            };
            let mut placed: Vec<(Option<f32>, Slot)> =
                slots.iter().map(|slot| (middle(slot), *slot)).collect();
            placed.sort_by(|a, b| {
                let of = |middle: Option<f32>| middle.unwrap_or(f32::MAX);
                of(a.0).total_cmp(&of(b.0))
            });
            let mut top = PAD;
            for (middle, slot) in placed {
                let height = match slot {
                    Slot::Card(_) => CARD_H,
                    Slot::Lane(_) => LANE,
                };
                let y = middle.map_or(top, |middle| (middle - height / 2.0).max(top));
                match slot {
                    Slot::Card(at) => {
                        cards[at] = Rect::from_min_size(pos2(left, y), vec2(CARD_W, CARD_H));
                    }
                    Slot::Lane(from) => lanes[from].push(y + LANE / 2.0),
                }
                top = y + height + GAP_Y;
                bottom = bottom.max(y + height);
            }
        }
        let whole = |(from, to): (usize, usize)| {
            let mut way = vec![cards[from].right_center()];
            for (lane, column) in lanes[from].iter().zip(depth[from] + 1..depth[to]) {
                let left = PAD + column as f32 * (CARD_W + GAP_X);
                way.extend([pos2(left, *lane), pos2(left + CARD_W, *lane)]);
            }
            way.push(cards[to].left_center() - vec2(5.0, 0.0));
            Link { from, to, way }
        };
        let links = links.into_iter().map(whole).collect();
        let width = held.len() as f32 * (CARD_W + GAP_X) - GAP_X;
        Drawing {
            cards,
            links,
            size: vec2(width.max(0.0) + 2.0 * PAD, bottom + PAD),
        }
    }

    /// The height it wants, at most `most`: the bar that moves it sideways
    /// is counted when it is wider than `width`.
    pub(super) fn height(&self, width: f32, most: f32) -> f32 {
        let bar = if self.size.x > width { 14.0 } else { 0.0 };
        (self.size.y + bar).min(most)
    }
}

/// Where a link stands.
fn color_of(from: Option<&Shown>, to: Option<&Shown>, colors: &Palette) -> Color32 {
    let left = |shown: Option<&Shown>| shown.is_some_and(|s| s.left.is_some());
    let goes = to.is_some_and(|s| s.asks || (s.started.is_some() && s.left.is_none()));
    let ran = to
        .and_then(|s| s.left.as_ref())
        .is_some_and(|left| !matches!(left.how, How::Skipped(_) | How::Aside(_)));
    if goes {
        colors.accent
    } else if left(from) && ran {
        mix(colors.border, colors.success, 0.7)
    } else {
        mix(colors.border, colors.text_muted, 0.45)
    }
}

/// Draws the steps; the one that was clicked.
pub(super) fn show(
    ui: &mut Ui,
    workflow: &Workflow,
    (going, learnt): (Option<&Going>, Option<&Learnt>),
    looked: usize,
    t: &Strings,
    colors: &Palette,
) -> Option<usize> {
    let drawing = Drawing::of(&workflow.steps);
    let shown = |at: usize| going.and_then(|g| g.steps.get(at));
    let mut clicked = None;
    ScrollArea::both()
        .id_salt(("wf-drawing", &workflow.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (area, _) = ui.allocate_exact_size(drawing.size, Sense::hover());
            let away = area.min.to_vec2();
            // The step shown stays in sight, whoever chose it.
            let last = ui.scope_id().with("wf-looked");
            let before = ui.data_mut(|d| d.get_temp::<(usize, Option<Rect>)>(last));
            // Even when it goes elsewhere, linked in another way.
            let now = (looked, drawing.cards.get(looked).copied());
            if before != Some(now) {
                ui.data_mut(|d| d.insert_temp(last, now));
                if let Some(card) = now.1 {
                    ui.scroll_to_rect(card.translate(away).expand(PAD), None);
                }
            }
            // Those of the step shown over the others.
            let on = |link: &&Link| link.from == looked || link.to == looked;
            let (over, under): (Vec<_>, Vec<_>) = drawing.links.iter().partition(on);
            for link in under.into_iter().chain(over) {
                let on = on(&link);
                let color = color_of(shown(link.from), shown(link.to), colors);
                let stroke = Stroke::new(if on { 2.2 } else { 1.4 }, color);
                let when = workflow.steps[link.to].when;
                draw(ui, link, away, stroke, when != When::Passed);
            }
            for (at, step) in workflow.steps.iter().enumerate() {
                let rect = drawing.cards[at].translate(away);
                let its = (shown(at), usual(learnt, at));
                if card(ui, rect, step, its, at == looked, t, colors) {
                    clicked = Some(at);
                }
            }
        });
    clicked
}

/// A link, and its arrow. Dashed towards a step that does not only run when
/// all went well.
fn draw(ui: &Ui, link: &Link, away: egui::Vec2, stroke: Stroke, dashed: bool) {
    let painter = ui.painter();
    let mut points = Vec::new();
    for pair in link.way.chunks(2).map(|pair| [pair[0], pair[1]]) {
        let [from, to] = pair.map(|point| point + away);
        if let Some(last) = points.last().copied() {
            // Through a column, straight.
            points.push(from);
            debug_assert!(last != from);
        }
        let bend = vec2((to.x - from.x) * 0.5, 0.0);
        let curve = CubicBezierShape::from_points_stroke(
            [from, from + bend, to - bend, to],
            false,
            Color32::TRANSPARENT,
            stroke,
        );
        points.extend(curve.flatten(Some(0.5)));
    }
    let Some(end) = points.last().copied() else {
        return;
    };
    if dashed {
        painter.extend(Shape::dashed_line(&points, stroke, 6.0, 4.0));
    } else {
        painter.add(Shape::line(points, stroke));
    }
    painter.add(Shape::convex_polygon(
        vec![
            end + vec2(5.0, 0.0),
            end + vec2(-3.0, -4.0),
            end + vec2(-3.0, 4.0),
        ],
        stroke.color,
        Stroke::NONE,
    ));
}

/// A step on its card; whether it was clicked.
fn card(
    ui: &mut Ui,
    rect: Rect,
    step: &Step,
    (shown, usual): (Option<&Shown>, Option<Usual>),
    looked: bool,
    t: &Strings,
    colors: &Palette,
) -> bool {
    let (sign, state) = view::stands(shown, usual, t, colors);
    let edge = match (&state, looked) {
        (_, true) => colors.accent,
        (Some((_, color)), false) => mix(colors.border, *color, 0.55),
        (None, false) => mix(colors.border, colors.text_muted, 0.2),
    };
    let ground = match looked {
        true => mix(colors.surface, colors.accent, 0.14),
        false => colors.surface_alt,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 9.0, ground);
    let edge = Stroke::new(if looked { 1.8 } else { 1.0 }, edge);
    painter.rect_stroke(rect, 9.0, edge, StrokeKind::Inside);
    let inside = rect.shrink2(vec2(9.0, 7.0));
    let place = UiBuilder::new()
        .id_salt(("wf-card", &step.id))
        .max_rect(inside);
    ui.scope_builder(place, |ui| {
        ui.shrink_clip_rect(rect);
        view::summary(ui, step, &sign, state.as_ref(), t, colors);
    });
    let id = ui.scope_id().with(("wf-step", &step.id));
    view::clicked(ui, rect, id, &step.name, looked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(lines: &str) -> Vec<Step> {
        let mut text = String::from("format = 1\n[[workflow]]\nid = \"w\"\n");
        for line in lines.lines() {
            let (id, needs) = line.split_once(':').unwrap();
            let needs: Vec<String> = needs.split_whitespace().map(|n| format!("{n:?}")).collect();
            text.push_str(&format!(
                "[[workflow.step]]\nid = \"{id}\"\nrun = \"echo {id}\"\nneeds = [{}]\n",
                needs.join(", ")
            ));
        }
        vyron_workflow::read(&text, &[]).unwrap().remove(0).steps
    }

    #[test]
    fn a_step_comes_after_all_it_waits_for_wherever_it_is_written() {
        let steps = steps("last: a b\na:\nb: a\nalone:");
        let names: Vec<&str> = steps.iter().map(|step| &*step.id).collect();
        assert_eq!(names, ["a", "b", "last", "alone"]);
        assert_eq!(columns(&steps), [0, 1, 2, 0]);
        let drawing = Drawing::of(&steps);
        let left = |at: usize| drawing.cards[at].min.x;
        assert!(left(0) < left(1) && left(1) < left(2));
        assert_eq!(left(0), left(3));
        // `a → last` goes without saying.
        let links: Vec<_> = drawing.links.iter().map(|l| (l.from, l.to)).collect();
        assert_eq!(links, [(0, 1), (1, 2)]);
    }

    #[test]
    fn nothing_covers_anything() {
        for text in [
            "a:\nb: a\nc: b\nd: a c",
            "a:\nb:\nc:\nd: a b c\ne: a\nf: e\ng: f b\nh: d g",
            "x:\na: x\nb: x\nc: x\nd: x\ne: a\nf: e\ng: b c d f",
        ] {
            let steps = steps(text);
            let drawing = Drawing::of(&steps);
            let whole = Rect::from_min_size(Pos2::ZERO, drawing.size);
            for (at, card) in drawing.cards.iter().enumerate() {
                assert!(whole.contains_rect(*card), "{text}: {at}");
                for other in &drawing.cards[at + 1..] {
                    assert!(!card.intersects(*other), "{text}: {at}");
                }
                // A link goes under no card.
                for link in &drawing.links {
                    for pair in link.way[1..link.way.len() - 1].chunks(2) {
                        let lane = Rect::from_two_pos(pair[0], pair[1]);
                        assert!(!card.intersects(lane), "{text}: {link:?} under {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_links_of_a_step_go_together_as_long_as_they_can() {
        let drawing = Drawing::of(&steps("a:\nfar:\nb: a\nc: b\nd: c far\ne: c far"));
        let ways = drawing.links.iter().filter(|link| link.from == 1);
        let ways: Vec<&[Pos2]> = ways.map(|link| &link.way[..link.way.len() - 1]).collect();
        assert_eq!(ways.len(), 2);
        assert_eq!(
            ways[0].len(),
            5,
            "out of its card, then through two columns"
        );
        assert_eq!(ways[0], ways[1]);
    }

    #[test]
    fn what_is_in_a_line_is_drawn_in_a_line() {
        let drawing = Drawing::of(&steps("a:\nb: a\nc: b"));
        let tops: Vec<f32> = drawing.cards.iter().map(|card| card.min.y).collect();
        assert_eq!(tops, [PAD; 3]);
        assert_eq!(drawing.height(10_000.0, 400.0), CARD_H + 2.0 * PAD);
        assert!(drawing.height(300.0, 400.0) > CARD_H + 2.0 * PAD, "its bar");
        assert_eq!(drawing.height(300.0, 60.0), 60.0);
    }
}
