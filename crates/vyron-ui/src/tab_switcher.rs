//! `Ctrl+Tab`: the tabs in the order they were last used. Held, `Ctrl`
//! shows the list and each `Tab` goes one further (`Shift` back); let go,
//! the tab picked is shown. A quick `Ctrl+Tab` goes back and forth between
//! the last two.

use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Align2, Event, Frame, Id, Key, Margin, RichText, Sense, Stroke, vec2};
use vyron_filesystem::DocumentId;

/// The tabs, the last used first, and the list while `Ctrl` is held.
#[derive(Default)]
pub(crate) struct TabSwitcher {
    /// The ids of the documents, the last shown first.
    recent: Vec<DocumentId>,
    /// While the keys are held: the documents listed, and the one picked.
    open: Option<(Vec<DocumentId>, usize)>,
}

impl Workbench {
    /// The document shown goes to the head of the list.
    fn note_tab_used(&mut self) {
        let active = self.active_document().map(|d| d.id);
        let docs = &self.docs;
        let recent = &mut self.tabs.switcher.recent;
        if let Some(id) = active
            && recent.first() != Some(&id)
        {
            recent.retain(|x| *x != id);
            recent.insert(0, id);
        }
        recent.retain(|id| docs.iter().any(|d| d.id == *id));
    }

    /// The ids of the documents, the last used first, the others after in
    /// the order of their tabs.
    pub(crate) fn tabs_by_use(&mut self) -> Vec<DocumentId> {
        self.note_tab_used();
        let mut order = self.tabs.switcher.recent.clone();
        for d in &self.docs {
            if !order.contains(&d.id) {
                order.push(d.id);
            }
        }
        order
    }

    /// One step in the list, opening it at the first press.
    pub(crate) fn step_tabs(&mut self, forward: bool) {
        if self.tabs.switcher.open.is_none() {
            let order = self.tabs_by_use();
            if order.is_empty() {
                return;
            }
            self.tabs.switcher.open = Some((order, 0));
        }
        if let Some((order, at)) = &mut self.tabs.switcher.open {
            let n = order.len();
            *at = if forward {
                (*at + 1) % n
            } else {
                (*at + n - 1) % n
            };
        }
    }

    /// Whether the list is shown.
    pub fn tab_switcher_open(&self) -> bool {
        self.tabs.switcher.open.is_some()
    }

    /// Closes the list, showing the document `id` if there is one.
    fn finish_tabs(&mut self, id: Option<DocumentId>) {
        self.tabs.switcher.open = None;
        if let Some(i) = id.and_then(|id| self.docs.iter().position(|d| d.id == id)) {
            self.activate(i);
        }
    }
}

/// Keeps the order of use, and draws the list while the keys are held.
pub(crate) fn show(wb: &mut Workbench, ctx: &egui::Context, colors: &Palette) {
    wb.note_tab_used();
    let Some((order, mut at)) = wb.tabs.switcher.open.clone() else {
        return;
    };
    let mut keys = Vec::new();
    let held = ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Key {
                key: k @ (Key::Escape | Key::Enter | Key::ArrowUp | Key::ArrowDown),
                pressed: true,
                ..
            } => {
                keys.push(*k);
                false
            }
            _ => true,
        });
        let m = i.modifiers;
        m.ctrl || m.command || m.alt || m.mac_cmd
    });
    let n = order.len();
    for k in keys {
        match k {
            Key::Escape => {
                wb.tabs.switcher.open = None;
                return;
            }
            Key::Enter => return wb.finish_tabs(order.get(at).copied()),
            Key::ArrowUp => at = (at + n - 1) % n,
            _ => at = (at + 1) % n,
        }
    }
    if !held {
        return wb.finish_tabs(order.get(at).copied());
    }
    let t = wb.strings();
    let root = wb.tree().map(|t| t.root().to_path_buf());
    let mut picked = None;
    egui::Area::new(Id::unique("vyron-tab-switcher"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 72.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(colors.surface)
                .stroke(Stroke::new(1.0, colors.border))
                .corner_radius(10)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(420.0);
                    ui.label(
                        RichText::new(t.switcher_title)
                            .size(11.5)
                            .strong()
                            .color(colors.text_muted),
                    );
                    ui.add_space(4.0);
                    for (i, id) in order.iter().enumerate() {
                        let Some(doc) = wb.docs.iter().find(|d| d.id == *id) else {
                            continue;
                        };
                        let (rect, r) = ui.allocate_exact_size(vec2(420.0, 26.0), Sense::click());
                        if r.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                            at = i;
                        }
                        if i == at {
                            ui.painter().rect_filled(
                                rect,
                                6.0,
                                mix(colors.surface, colors.accent, 0.25),
                            );
                        }
                        let mut name = doc.title();
                        if doc.is_dirty() {
                            name.push_str("  ●");
                        }
                        let painter = ui.painter();
                        let name_at = rect.left_center() + vec2(10.0, 0.0);
                        let galley = painter.layout_no_wrap(
                            name,
                            egui::FontId::proportional(13.0),
                            colors.text,
                        );
                        let width = galley.size().x;
                        painter.galley(
                            name_at - vec2(0.0, galley.size().y / 2.0),
                            galley,
                            colors.text,
                        );
                        // The folder of the file, relative to the project.
                        let folder =
                            doc.path.as_deref().and_then(|p| p.parent()).map(|p| {
                                match root.as_deref().and_then(|r| p.strip_prefix(r).ok()) {
                                    Some(rel) => rel.display().to_string(),
                                    None => wb.shown_path(p),
                                }
                            });
                        if let Some(folder) = folder.filter(|f| !f.is_empty()) {
                            painter.text(
                                name_at + vec2(width + 12.0, 0.0),
                                Align2::LEFT_CENTER,
                                folder,
                                egui::FontId::proportional(11.5),
                                colors.text_muted,
                            );
                        }
                        let label = doc.title();
                        r.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Button, true, i == at, &label)
                        });
                        if r.clicked() {
                            picked = Some(*id);
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t.switcher_hint)
                            .size(11.0)
                            .color(colors.text_muted),
                    );
                });
        });
    if let Some(id) = picked {
        return wb.finish_tabs(Some(id));
    }
    if let Some((_, a)) = &mut wb.tabs.switcher.open {
        *a = at;
    }
}
