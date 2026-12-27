//! What can be clicked at the end of the lines: a fold, a request to send,
//! a code lens, an entry of Project Memory; and who changed the line.

use super::{Frame, Output};
use egui::{Rect, Role, Sense, Ui, WidgetInfo};

/// The pills drawn with the lines, each with the place it takes.
#[derive(Default)]
pub(super) struct Pills {
    /// Who last changed the line of the caret: the details on hover.
    pub blame: Option<(Rect, String)>,
    /// The mark after a suggestion: what went to the model on hover.
    pub ghost: Option<(Rect, String)>,
    /// The line of a request.
    pub http: Vec<(usize, Rect)>,
    /// The place of a code lens in the list, and its title.
    pub lens: Vec<(usize, Rect, String)>,
    /// An entry of Project Memory: its id, its title, its body.
    pub pins: Vec<(u64, Rect, String, String)>,
    /// The line of a folded block.
    pub folds: Vec<(usize, Rect)>,
}

impl Pills {
    /// Takes the clicks on the pills; gives the line of a fold to open.
    pub(super) fn show(self, ui: &Ui, f: &Frame<'_>, output: &mut Output) -> Option<usize> {
        let Frame { options, id, .. } = *f;
        let Pills {
            blame: blame_hover,
            ghost,
            http: http_pills,
            lens: lens_pills,
            pins: pin_pills,
            folds: fold_pills,
        } = self;
        let mut fold_click = None;
        if let Some((area, details)) = blame_hover {
            ui.interact(area, id.with("blame"), Sense::hover())
                .on_hover_text(details);
        }
        if let Some((area, note)) = ghost {
            ui.interact(area, id.with("ghost"), Sense::hover())
                .on_hover_text(note);
        }
        for (line, pill) in http_pills {
            let r = ui
                .interact(pill, id.with(("http-pill", line)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, options.http_send));
            if r.clicked() {
                output.http = Some(line);
            }
        }
        for (at, pill, title) in lens_pills {
            let r = ui
                .interact(pill, id.with(("lens-pill", at)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
            if r.clicked() {
                output.lens = Some(at);
            }
        }
        for (pin, pill, title, body) in pin_pills {
            let mut r = ui
                .interact(pill, id.with(("pin-pill", pin)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
            r = if body.is_empty() {
                r.on_hover_text(options.pin_hint)
            } else {
                r.on_hover_ui(|ui| {
                    ui.set_max_width(420.0);
                    ui.label(body);
                    ui.label(egui::RichText::new(options.pin_hint).small().weak());
                })
            };
            if r.clicked() {
                output.pin = Some(pin);
            }
        }
        for (line, pill) in fold_pills {
            let r = ui
                .interact(pill, id.with(("fold-pill", line)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                fold_click = Some(line);
            }
        }

        fold_click
    }
}
