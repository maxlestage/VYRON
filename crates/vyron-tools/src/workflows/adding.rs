//! Deliveries ready to be added to the file: the commands of the services
//! that many use, shown before a line of the file changes.
//!
//! Adding one starts nothing and asks nothing to anybody.

use super::view::{back, framed, main_button};
use super::{Page as File, WorkflowsState, text_in};
use egui::{Align, Button, Label, Layout, RichText, ScrollArea, Ui, vec2};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::shown;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_workflow::{FILE, Ready, read, ready};

/// Those that the person looks at.
pub(super) struct Page {
    all: Vec<Ready>,
    /// The one that is shown.
    at: usize,
    note: Option<String>,
}

/// What a click asks for.
pub(super) enum Click {
    Back,
    /// Shows this one.
    See(usize),
    /// Adds the one shown.
    Add,
}

impl WorkflowsState {
    /// Shows the deliveries that the file could have.
    pub(super) fn offers(&mut self, host: &dyn Host) {
        if let (Some(root), File::Read(has)) = (&self.root, &self.page) {
            self.adding = Some(Page {
                all: ready(root, has, host.strings()),
                at: 0,
                note: None,
            });
        }
    }

    /// What was clicked among them.
    pub(super) fn adds(&mut self, host: &mut dyn Host, click: Click) {
        let t = host.strings();
        let (Some(root), Some(mut page)) = (self.root.clone(), self.adding.take()) else {
            return;
        };
        let one = match click {
            Click::Back => return,
            Click::See(at) => {
                (page.at, page.note) = (at, None);
                self.adding = Some(page);
                return;
            }
            Click::Add => &page.all[page.at],
        };
        let old = text_in(&root.join(FILE)).unwrap_or_default();
        let held = |inside: &std::path::Path| host.is_held(inside);
        let tasks = super::for_its_place(host, &root, || super::tasks_of(&root, &held));
        // It was made for the workflows that the person sees.
        let same = read(&old, &tasks).is_ok_and(|all| self.page == File::Read(all));
        if !same {
            return self.moved(host);
        }
        let new = one.after(&old);
        let name = match read(&new, &tasks) {
            Ok(all) => all.into_iter().find(|w| w.id == one.id).map(|w| w.name),
            Err(_) => None,
        };
        let Some(name) = name else {
            page.note = Some(fill(t.dp_no_add, &[&FILE]));
            self.adding = Some(page);
            return;
        };
        match self.puts(host, &root, &old, &new) {
            Some(true) => {
                self.undone.push((old, new));
                self.look(host);
                (self.chosen, self.step) = (Some(one.id.clone()), None);
                self.note = Some((Level::Info, fill(t.dp_added, &[&name, &FILE])));
            }
            Some(false) => self.moved(host),
            None => {
                page.note = Some(fill(t.wf_c_unwritten, &[&FILE]));
                self.adding = Some(page);
            }
        }
    }
}

/// The services on the left, what the one chosen adds on the right.
pub(super) fn page(ui: &mut Ui, page: &Page, t: &Strings, colors: &Palette) -> Option<Click> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        if back(ui, t) {
            clicked = Some(Click::Back);
        }
        let title = RichText::new(t.dp_add_title).size(13.0).strong();
        ui.add(Label::new(title).truncate());
    });
    ui.add_space(6.0);
    let why = RichText::new(fill(t.dp_add_why, &[&FILE])).size(12.5);
    ui.add(Label::new(why.color(colors.text_muted)).wrap());
    ui.add_space(8.0);
    let one = page.all.get(page.at)?;
    let place = ui.available_size();
    ui.horizontal_top(|ui| {
        let left = vec2(place.x * 0.28, place.y);
        ui.allocate_ui_with_layout(left, Layout::top_down_justified(Align::Min), |ui| {
            ui.set_width(left.x);
            let list = ScrollArea::vertical().id_salt("wf-ready");
            list.auto_shrink([false, false]).show(ui, |ui| {
                for (at, one) in page.all.iter().enumerate() {
                    let mut text = RichText::new(one.name).size(13.0);
                    if one.sign.is_some() {
                        text = text.strong();
                    }
                    let row = Button::selectable(at == page.at, text);
                    if ui.add(row.min_size(vec2(0.0, 26.0))).clicked() {
                        clicked = Some(Click::See(at));
                    }
                }
            });
        });
        let right = vec2(ui.available_width(), place.y);
        ui.allocate_ui_with_layout(right, Layout::top_down(Align::Min), |ui| {
            let says = |ui: &mut Ui, text: String, color| {
                let text = RichText::new(text).size(12.5).color(color);
                ui.add(Label::new(text).wrap());
                ui.add_space(4.0);
            };
            if let Some(sign) = &one.sign {
                let said = fill(t.dp_seen, &[&shown(sign, None)]);
                says(ui, said, colors.success);
            }
            if !one.there {
                says(ui, fill(t.dp_absent, &[&one.program]), colors.warning);
            }
            if let Some(note) = &page.note {
                says(ui, note.clone(), colors.error);
            }
            let add = fill(t.dp_add_yes, &[&FILE]);
            if main_button(ui, icons::ADD, &add, colors.accent, colors) {
                clicked = Some(Click::Add);
            }
            ui.add_space(8.0);
            framed(ui, colors, |ui| {
                let text = ScrollArea::both().id_salt("wf-ready-text");
                text.auto_shrink([false, false]).show(ui, |ui| {
                    let text = RichText::new(&one.text).monospace().size(12.0);
                    ui.add(Label::new(text.color(colors.text)).extend());
                });
            });
        });
    });
    clicked
}
