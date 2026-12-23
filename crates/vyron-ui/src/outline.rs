//! The outline of a document: its functions, types, fields… as its
//! language server lists them, in the order of the text. The panel shows
//! them as a tree, lights the one of the caret, and goes to one on a click;
//! the breadcrumbs end with the symbols the caret is in.

use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Align2, FontId, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo, pos2, vec2};
use vyron_core::Strings;
pub use vyron_editor_view::outline::*;

impl Workbench {
    /// Asks the outline of the active document again when its text has
    /// changed and the typing paused.
    pub(crate) fn outline_tick(&mut self, ctx: &egui::Context) {
        let Some(index) = self.active else {
            return;
        };
        let doc = &self.docs[index];
        if doc.path.is_none() {
            return;
        }
        let (id, version) = (doc.id, doc.buffer.version());
        let early = |o: &Outline| o.doc == id && o.early;
        let again = self.language.lsp.outline.as_ref().is_some_and(early)
            && !self.lsp_server_preparing(index);
        if let Some(o) = &self.language.lsp.outline
            && o.doc == id
        {
            let since = self.now - o.asked;
            let wait = if o.unavailable { RETRY } else { PAUSE };
            if o.version == version && !o.unavailable && !again || o.pending && since < PATIENCE {
                return;
            }
            // Refused, it is asked again without waiting for anything to
            // happen: a few times only.
            let soon = !o.unavailable || o.refused > 0;
            if since < wait {
                if soon || self.lsp_server_starting(index) {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        wait - since + 0.05,
                    ));
                }
                return;
            }
        }
        let old = self.language.lsp.outline.take().filter(|o| o.doc == id);
        let mut outline = Outline::new(id, version, self.now);
        if let Some(old) = old {
            outline.list = old.list;
            if old.version == version {
                outline.refused = old.refused;
            }
        }
        match self.lsp_outline_request(index) {
            Some(enc) => {
                outline.enc = enc;
                outline.pending = true;
            }
            None => outline.unavailable = true,
        }
        self.language.lsp.outline = Some(outline);
    }

    /// The symbols the caret is in, from the outside in, if the outline of
    /// the active document is known.
    pub(crate) fn caret_symbols(&self) -> Vec<usize> {
        let (Some(doc), Some(o)) = (self.active_document(), self.language.lsp.outline.as_ref())
        else {
            return Vec::new();
        };
        let Some(list) = o.list.as_ref().filter(|_| o.doc == doc.id) else {
            return Vec::new();
        };
        let at = crate::lsp::to_lsp(doc, doc.buffer.selection().head, o.enc);
        around(list, at)
    }

    /// Puts the caret on a symbol of the outline.
    pub(crate) fn outline_go(&mut self, i: usize) {
        let Some(o) = &self.language.lsp.outline else {
            return;
        };
        let Some(symbol) = o.list.as_ref().and_then(|l| l.get(i)) else {
            return;
        };
        let (doc, at, enc) = (o.doc, symbol.at, o.enc);
        let Some(index) = self.index_of(doc) else {
            return;
        };
        self.activate(index);
        let d = &mut self.docs[index];
        let at = crate::lsp::from_lsp(d, at, enc);
        d.buffer.set_caret(at, false);
        d.view.scroll_to_caret = true;
    }
}

/// The panel of the outline.
pub fn view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let muted = |ui: &mut Ui, text: &str| {
        ui.add(egui::Label::new(egui::RichText::new(text).color(colors.text_muted)).wrap());
    };
    let Some(doc) = wb.active_document() else {
        muted(ui, t.no_document);
        return;
    };
    let id = doc.id;
    let Some(outline) = wb.language.lsp.outline.as_ref().filter(|o| o.doc == id) else {
        muted(ui, t.outline_unavailable);
        return;
    };
    let Some(list) = outline.list.clone() else {
        let text = if outline.unavailable {
            t.outline_unavailable
        } else {
            t.symbols_loading
        };
        muted(ui, text);
        return;
    };
    if list.is_empty() {
        muted(ui, t.symbols_none);
        return;
    }
    let current = wb.caret_symbols().last().copied();
    let reveal = current.filter(|c| outline.shown != Some(*c));
    let mut go = None;
    ScrollArea::vertical()
        .id_salt("vyron-outline")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, s) in list.iter().enumerate() {
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                let here = current == Some(i);
                r.widget_info(|| WidgetInfo::selected(Role::TreeItem, true, here, &s.name));
                if reveal == Some(i) {
                    ui.scroll_to_rect(rect, None);
                }
                if r.clicked() {
                    go = Some(i);
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let painter = ui.painter();
                if here {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.accent, 0.18));
                } else if r.hovered() {
                    painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.05));
                }
                let x = rect.left() + 10.0 + s.depth as f32 * 14.0;
                let (icon, tint) = kind_icon(s.kind, colors);
                painter.text(
                    pos2(x + 6.0, rect.center().y),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(13.0),
                    tint,
                );
                let line = (s.at.line + 1).to_string();
                let number = painter.layout_no_wrap(
                    line,
                    FontId::monospace(10.5),
                    mix(colors.text_muted, colors.surface, 0.25),
                );
                let number_x = rect.right() - 6.0 - number.size().x;
                let name_clip = Rect::from_min_max(
                    pos2(x + 16.0, rect.top()),
                    pos2(number_x - 6.0, rect.bottom()),
                );
                painter.with_clip_rect(name_clip).text(
                    pos2(x + 18.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &s.name,
                    FontId::proportional(13.0),
                    if here {
                        colors.text
                    } else {
                        mix(colors.text_muted, colors.text, 0.6)
                    },
                );
                painter.galley(
                    pos2(number_x, rect.center().y - number.size().y / 2.0),
                    number,
                    colors.text_muted,
                );
            }
        });
    if let Some(o) = wb.language.lsp.outline.as_mut() {
        o.shown = current;
    }
    if let Some(i) = go {
        wb.outline_go(i);
        wb.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_lsp::proto::{Position, Range, Symbol};

    fn symbol(name: &str, depth: usize, from: (usize, usize), to: (usize, usize)) -> Symbol {
        let p = |(line, character)| Position { line, character };
        Symbol {
            name: name.into(),
            kind: 12,
            container: String::new(),
            depth,
            at: p(from),
            span: Range {
                start: p(from),
                end: p(to),
            },
        }
    }

    #[test]
    fn the_symbols_around_the_caret() {
        let list = [
            symbol("main", 0, (0, 0), (2, 1)),
            symbol("Workbench", 0, (4, 0), (20, 1)),
            symbol("new", 1, (5, 4), (9, 5)),
            symbol("inner", 2, (6, 8), (7, 9)),
            symbol("run", 1, (11, 4), (19, 5)),
        ];
        let at = |line, character| around(&list, Position { line, character });
        assert_eq!(at(1, 0), [0]);
        assert_eq!(at(3, 0), Vec::<usize>::new());
        assert_eq!(at(6, 10), [1, 2, 3]);
        assert_eq!(at(8, 0), [1, 2]);
        assert_eq!(at(12, 0), [1, 4], "a sibling replaces the one before");
        assert_eq!(at(20, 0), [1]);
    }
}
