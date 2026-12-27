//! From one area of the window to the next with the keyboard: in the editor
//! and in the terminal, Tab writes, and does not leave.

use crate::explorer_keys;
use crate::workbench::{BottomView, LeftView, Workbench};
use egui::{Context, Id, LayerId, Rect, Ui};
use vyron_panels::terminal;

/// The areas, in the order they are gone through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Area {
    Title,
    Activity,
    Left,
    Center,
    Bottom,
    Right,
    Status,
}

const AREAS: [Area; 7] = [
    Area::Title,
    Area::Activity,
    Area::Left,
    Area::Center,
    Area::Bottom,
    Area::Right,
    Area::Status,
];

/// Where the areas are drawn, but the center: it is what the others leave.
pub(super) struct Places(Vec<(Area, Rect)>);

impl Places {
    pub(super) fn new() -> Places {
        Places(Vec::new())
    }

    /// Draws an area on a side of what is left of the page, and notes where.
    pub(super) fn note(&mut self, ui: &mut Ui, area: Area, draw: impl FnOnce(&mut Ui)) {
        let before = ui.available_rect_before_wrap();
        draw(ui);
        let after = ui.available_rect_before_wrap();
        let mut place = before;
        if after.top() > before.top() {
            place.max.y = after.top();
        } else if after.bottom() < before.bottom() {
            place.min.y = after.bottom();
        } else if after.left() > before.left() {
            place.max.x = after.left();
        } else if after.right() < before.right() {
            place.min.x = after.right();
        } else {
            return;
        }
        self.0.push((area, place));
    }

    fn of(&self, rect: Rect) -> Area {
        let mut around = self.0.iter().filter(|(_, p)| p.contains(rect.center()));
        around.next().map_or(Area::Center, |(area, _)| *area)
    }
}

/// What the keyboard can be put on, in the page: what is pressed or typed in,
/// not the edge that sizes a panel.
fn stops(ctx: &Context, page: LayerId) -> Vec<(Id, Rect)> {
    ctx.viewport(|v| {
        let page = v.this_pass.widgets.get_layer(page);
        page.filter(|w| w.enabled && w.sense.is_focusable() && w.sense.senses_click())
            .filter(|w| w.interact_rect.is_positive())
            .map(|w| (w.id, w.interact_rect))
            .collect()
    })
}

/// Goes to the next area, or the previous one, that has something for the
/// keyboard. To call once the page is drawn.
pub(super) fn step(wb: &mut Workbench, ctx: &Context, page: LayerId, places: &Places) {
    let Some(next) = std::mem::take(&mut wb.layout.step) else {
        return;
    };
    if crate::modal::is_open(ctx) || wb.layout.focus {
        return;
    }
    let of = |rect: Rect| places.of(rect);
    let stops = stops(ctx, page);
    let focused = ctx.memory(|m| m.focused());
    let now = focused
        .and_then(|id| ctx.viewport(|v| v.this_pass.widgets.get(id).map(|w| w.rect)))
        .map_or(Area::Center, of);
    let from = AREAS.iter().position(|a| *a == now).unwrap_or(0);
    let count = AREAS.len();
    for k in 1..count {
        let to = if next { from + k } else { from + count - k };
        let area = AREAS[to % count];
        let first = stops.iter().find(|(_, rect)| of(*rect) == area);
        let id = match area {
            Area::Center if wb.text_shown() => {
                // The editor asks for the keyboard when it is drawn.
                wb.focus_editor = true;
                if let Some(id) = focused {
                    ctx.memory_mut(|m| m.surrender_focus(id));
                }
                ctx.request_repaint();
                return;
            }
            Area::Center if wb.neovim_running() => Some(crate::nvim_view::screen_id()),
            Area::Left if !wb.config.settings.layout.left_sidebar => None,
            Area::Left if wb.layout.left == LeftView::Explorer && wb.explorer.tree.is_some() => {
                Some(explorer_keys::focus_id())
            }
            Area::Bottom if !wb.config.settings.layout.bottom_panel => None,
            Area::Bottom if wb.layout.bottom == BottomView::Terminal => {
                let screen = terminal::focus_id();
                let drawn = stops.iter().any(|(id, _)| *id == screen);
                drawn.then_some(screen).or(first.map(|(id, _)| *id))
            }
            _ => first.map(|(id, _)| *id),
        };
        if let Some(id) = id {
            ctx.memory_mut(|m| m.request_focus(id));
            return;
        }
    }
}
