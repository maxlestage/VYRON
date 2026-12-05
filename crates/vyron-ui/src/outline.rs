//! The outline of a document: its functions, types, fields… as its
//! language server lists them, in the order of the text. The panel shows
//! them as a tree, lights the one of the caret, and goes to one on a click;
//! the breadcrumbs end with the symbols the caret is in.

use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Align2, FontId, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo, pos2, vec2};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_lsp::proto::{Position, Symbol};

/// How long the typing must pause before the outline is asked again.
const PAUSE: f64 = 0.6;
/// How long to wait before asking again a server that is not ready.
const RETRY: f64 = 2.0;
/// How long an answer is awaited before asking again.
const PATIENCE: f64 = 10.0;

/// The outline of the active document.
pub(crate) struct Outline {
    /// The document.
    pub doc: u64,
    /// The version of its text the symbols were asked for.
    pub version: u64,
    /// How its server counts columns.
    pub enc: vyron_lsp::proto::Encoding,
    /// The symbols, once known (the old ones while new ones are asked).
    pub list: Option<Arc<Vec<Symbol>>>,
    /// An answer is awaited.
    pub pending: bool,
    /// No server can give them, for now.
    pub unavailable: bool,
    /// When they were last asked.
    pub asked: f64,
    /// The symbol of the caret the panel last brought into view.
    shown: Option<usize>,
}

impl Outline {
    /// The outline of a document, not asked yet.
    pub(crate) fn new(doc: u64, version: u64, now: f64) -> Outline {
        Outline {
            doc,
            version,
            enc: Default::default(),
            list: None,
            pending: false,
            unavailable: false,
            asked: now,
            shown: None,
        }
    }
}

/// The symbols a position is in, from the outside in: indices in `list`.
pub fn around(list: &[Symbol], at: Position) -> Vec<usize> {
    let mut chain: Vec<usize> = Vec::new();
    for (i, s) in list.iter().enumerate() {
        if s.span.start <= at && at <= s.span.end && s.span.start != s.span.end {
            // A symbol is in the last of the chain only if it is deeper.
            while chain.last().is_some_and(|&c| list[c].depth >= s.depth) {
                chain.pop();
            }
            chain.push(i);
        }
    }
    chain
}

/// The icon of a kind of symbol, and its color.
pub fn kind_icon(kind: u64, colors: &Palette) -> (&'static str, egui::Color32) {
    let purple = mix(colors.accent, colors.text, 0.15);
    let (icon, color) = match kind {
        1 => ("\u{EB60}", colors.text_muted),       // file
        2..=4 => ("\u{EA8B}", colors.text_muted),   // module, namespace, package
        5 => ("\u{EB5B}", colors.warning),          // class
        6 | 9 | 12 => ("\u{EA8C}", purple),         // method, constructor, function
        7 => ("\u{EB65}", colors.info),             // property
        8 => ("\u{EB5F}", colors.info),             // field
        10 => ("\u{EA95}", colors.warning),         // enum
        11 => ("\u{EB61}", colors.info),            // interface
        13 => ("\u{EA88}", colors.info),            // variable
        14 => ("\u{EB5D}", colors.success),         // constant
        15 => ("\u{EB8D}", colors.success),         // string
        16 => ("\u{EA90}", colors.success),         // number
        17 => ("\u{EA8F}", colors.success),         // boolean
        18 => ("\u{EA8A}", colors.success),         // array
        19 | 20 => ("\u{EA93}", colors.text_muted), // object, key
        21 => ("\u{EB63}", colors.text_muted),      // null
        22 => ("\u{EB5E}", colors.info),            // enum member
        23 => ("\u{EA91}", colors.warning),         // struct
        24 => ("\u{EA86}", colors.warning),         // event
        25 => ("\u{EB64}", colors.text_muted),      // operator
        26 => ("\u{EA92}", colors.text_muted),      // type parameter
        _ => ("\u{EB63}", colors.text_muted),
    };
    (icon, color)
}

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
        if let Some(o) = &self.lsp.outline
            && o.doc == id
        {
            let since = self.now - o.asked;
            let wait = if o.unavailable { RETRY } else { PAUSE };
            if o.version == version && !o.unavailable || o.pending && since < PATIENCE {
                return;
            }
            if since < wait {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait - since + 0.05));
                return;
            }
        }
        let old = self
            .lsp
            .outline
            .take()
            .filter(|o| o.doc == id)
            .and_then(|o| o.list);
        let mut outline = Outline::new(id, version, self.now);
        outline.list = old;
        match self.lsp_outline_request(index) {
            Some(enc) => {
                outline.enc = enc;
                outline.pending = true;
            }
            None => outline.unavailable = true,
        }
        self.lsp.outline = Some(outline);
    }

    /// The symbols the caret is in, from the outside in, if the outline of
    /// the active document is known.
    pub(crate) fn caret_symbols(&self) -> Vec<usize> {
        let (Some(doc), Some(o)) = (self.active_document(), self.lsp.outline.as_ref()) else {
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
        let Some(o) = &self.lsp.outline else {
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
    let Some(outline) = wb.lsp.outline.as_ref().filter(|o| o.doc == id) else {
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
    if let Some(o) = wb.lsp.outline.as_mut() {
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
    use vyron_lsp::proto::Range;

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
