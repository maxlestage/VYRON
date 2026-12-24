//! The editor and its cards: the keys taken before it, the pointer after it, the help on hover.

use super::*;
use vyron_core::paths::shown;
use vyron_git::online::Pointer;

impl Workbench {
    /// Shows the help of the symbol at the caret.
    pub(crate) fn lsp_hover_at_caret(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let pos = self.language.caret_anchor;
        self.lsp_open_card(index, at, pos, true);
    }

    pub(super) fn lsp_open_card(&mut self, index: usize, at: usize, pos: Pos2, keyboard: bool) {
        let doc = &self.docs[index];
        let mut range = word_around(doc, at);
        if range.is_empty() {
            range = at..at + 1;
        }
        let problems: Vec<(Severity, String)> = doc
            .view
            .marks
            .iter()
            .filter(|m| {
                m.range.start <= at
                    && (at < m.range.end || m.range.is_empty() && at == m.range.start)
            })
            .map(|m| (m.severity, m.message.clone()))
            .collect();
        let doc_id = doc.id;
        // A path to a picture: the picture, read now.
        let image = match self.link_target(index, at) {
            Some((_, _, crate::links::Target::File(path, _, _)))
                if crate::image_view::is_image(&path) =>
            {
                let t = self.strings();
                let read = match Pointer::at(&path) {
                    Some(pointer) => Err(fill(t.ob_page, &[&t.size(pointer.size())])),
                    None => crate::image_view::decode(&path, CARD_IMAGE, t),
                };
                Some(CardImage {
                    path,
                    read,
                    texture: None,
                })
            }
            _ => None,
        };
        // A link of Markdown to a title: the passage it leads to.
        let mut help = None;
        if image.is_none()
            && let Some((span, followed)) = self.markdown_follow(index, at)
            && let Some(passage) = followed.section
        {
            let doc = &self.docs[index];
            let place = match &followed.path {
                Some(path) => {
                    let base = doc.path.as_ref().and_then(|p| p.parent());
                    format!("{}:{}", shown(path, base), followed.line + 1)
                }
                None => format!(":{}", followed.line + 1),
            };
            let mut blocks = proto::markdown(&place);
            blocks.extend(proto::markdown(&passage));
            help = Some(blocks);
            range = span;
        }
        let mut loading = false;
        // The help to install a server would hide the picture.
        if let Some((index, s)) = self.lsp_active(keyboard && image.is_none() && help.is_none())
            && self.language.lsp.servers[s].caps.hover
            && !self.docs[index]
                .buffer
                .rope()
                .slice(range.start, range.end)
                .trim()
                .is_empty()
        {
            let enc = self.language.lsp.servers[s].encoding();
            let doc = &self.docs[index];
            let path = doc.path.clone().unwrap_or_default();
            let params = proto::at(&path, to_lsp(doc, at, enc));
            let pending = Pending::Hover {
                doc: doc_id,
                range: range.clone(),
            };
            self.lsp_request(s, "textDocument/hover", params, pending);
            loading = true;
        }
        if problems.is_empty() && !loading && image.is_none() && help.is_none() {
            self.language.lsp.card = None;
            return;
        }
        self.language.lsp.card = Some(Card {
            doc: doc_id,
            range,
            at: pos,
            problems,
            help,
            loading,
            keyboard,
            caret: at,
            image,
        });
    }
}

/// Before the editor draws: the problems placed in its text, and the keys
/// of the list of completion.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize) {
    let doc = &wb.docs[index];
    let generation = doc
        .path
        .as_ref()
        .and_then(|p| wb.language.lsp.changed.get(p))
        .copied()
        .unwrap_or(0);
    let key = (generation, doc.buffer.version());
    let rope = doc.buffer.rope();
    let (len, caret) = (rope.len_chars(), doc.buffer.selection().range().start);
    if doc.view.marks_key.0 == generation && doc.view.marks_key.1 != key.1 {
        // The text changed, the problems did not come yet: they follow the
        // text, from where it changed (near the caret, most of the time).
        let at = doc.view.marks_caret.min(caret);
        let delta = len as isize - doc.view.marks_len as isize;
        let moved = |x: usize| {
            if x >= at {
                (x as isize + delta).max(at as isize) as usize
            } else {
                x
            }
        };
        let marks: Vec<Mark> = doc
            .view
            .marks
            .iter()
            .map(|m| Mark {
                range: moved(m.range.start)..moved(m.range.end),
                ..m.clone()
            })
            .collect();
        let doc = &mut wb.docs[index];
        doc.view.marks = Arc::new(marks);
        doc.view.marks_key = key;
    } else if doc.view.marks_key != key {
        let enc = doc
            .path
            .as_ref()
            .and_then(|p| wb.language.lsp.by_path.get(p))
            .and_then(|&s| wb.language.lsp.servers.get(s))
            .map(Server::encoding)
            .unwrap_or_default();
        let marks: Vec<Mark> = doc
            .path
            .as_ref()
            .and_then(|p| wb.language.lsp.diagnostics.get(p))
            .map(|list| {
                let mut m: Vec<Mark> = list
                    .iter()
                    .map(|d| {
                        let a = from_lsp(doc, d.range.start, enc);
                        let b = from_lsp(doc, d.range.end, enc);
                        let mut message = d.message.clone();
                        if let Some(code) = &d.code {
                            message.push_str(&format!(" ({code})"));
                        }
                        Mark {
                            range: a.min(b)..b.max(a),
                            severity: d.severity,
                            message,
                        }
                    })
                    .collect();
                m.sort_by_key(|m| (m.range.start, m.severity));
                m
            })
            .unwrap_or_default();
        let doc = &mut wb.docs[index];
        doc.view.marks = Arc::new(marks);
        doc.view.marks_key = key;
    }
    let doc = &mut wb.docs[index];
    doc.view.marks_len = len;
    doc.view.marks_caret = caret;

    // The list of completion takes the arrows, Enter, Tab and Escape.
    let editor = crate::editor::id(wb.docs[index].id, wb.navigation.pane);
    if ui.memory(|m| m.focused()) != Some(editor) {
        return;
    }
    let menu_open = wb
        .language
        .lsp
        .menu
        .as_ref()
        .is_some_and(|m| m.doc == wb.docs[index].id);
    // A list of words leaves Enter to the text: one writes on.
    let of_words = wb.language.lsp.menu.as_ref().is_some_and(Menu::of_words);
    // In a Markdown table, Tab goes to the next cell, past a list of words.
    let in_table = of_words && crate::markdown_tools::caret_in_table(&wb.docs[index]);
    let mut accept = false;
    let mut close_menu = false;
    let mut close_cards = false;
    let mut step: i32 = 0;
    ui.input_mut(|i| {
        i.events.retain(|e| {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            if *modifiers != Modifiers::NONE && *modifiers != Modifiers::SHIFT {
                return true;
            }
            if menu_open {
                match key {
                    Key::ArrowDown => step += 1,
                    Key::ArrowUp => step -= 1,
                    Key::PageDown => step += 8,
                    Key::PageUp => step -= 8,
                    Key::Enter if of_words => {
                        close_menu = true;
                        return true;
                    }
                    Key::Tab if in_table => {
                        close_menu = true;
                        return true;
                    }
                    Key::Enter | Key::Tab if *modifiers == Modifiers::NONE => accept = true,
                    Key::Escape => close_menu = true,
                    _ => return true,
                }
                return false;
            }
            if *key == Key::Escape
                && (wb.language.lsp.card.is_some() || wb.language.lsp.signature.is_some())
            {
                close_cards = true;
                return false;
            }
            true
        });
    });
    if let Some(menu) = &mut wb.language.lsp.menu {
        let n = menu.shown.len() as i32;
        if n > 0 && step != 0 {
            menu.selected = (menu.selected as i32 + step).rem_euclid(n) as usize;
        }
    }
    if close_menu {
        wb.language.lsp.menu = None;
    }
    if close_cards {
        wb.language.lsp.card = None;
        wb.language.lsp.signature = None;
    }
    if accept {
        wb.lsp_accept();
    }
}

/// After the editor drew: what was typed asks for completion, the pointer
/// resting on a word asks for help, Control+click goes to a definition.
pub(crate) fn after_editor(
    wb: &mut Workbench,
    ui: &mut Ui,
    index: usize,
    out: &crate::editor::Output,
) {
    let now = ui.input(|i| i.time);
    if let Some(caret) = out.caret {
        wb.language.caret_anchor = caret.left_bottom() + vec2(0.0, 2.0);
        wb.language.caret_top = caret.left_top();
    }
    let doc_id = wb.docs[index].id;
    let caret = wb.docs[index].buffer.selection().head;

    // Typing.
    if out.changed {
        let typed = out.typed;
        let (triggers, sig_triggers) = wb.docs[index]
            .path
            .as_ref()
            .and_then(|p| wb.language.lsp.by_path.get(p))
            .and_then(|&s| wb.language.lsp.servers.get(s))
            .map(|s| {
                (
                    s.caps.completion_triggers.clone(),
                    s.caps.signature_triggers.clone(),
                )
            })
            .unwrap_or_default();
        let word_char = |c: char| c.is_alphanumeric() || c == '_';
        // A path being typed: the files of its folder.
        let path_typed = match typed {
            Some(c) if c.is_whitespace() => false,
            Some(_) => wb.paths_complete(),
            None => {
                wb.language.lsp.menu.as_ref().is_some_and(Menu::of_paths) && wb.paths_complete()
            }
        };
        match typed {
            _ if path_typed => {}
            Some(c) if triggers.contains(&c) => {
                wb.language.lsp.menu = None;
                wb.lsp_complete(Some(c), false);
            }
            Some(c)
                if word_char(c) && !c.is_ascii_digit()
                    || word_char(c) && wb.language.lsp.menu.is_some() =>
            {
                let refilter = wb
                    .language
                    .lsp
                    .menu
                    .as_ref()
                    .is_some_and(|m| m.doc == doc_id);
                if refilter && !wb.language.lsp.menu.as_ref().is_some_and(|m| m.incomplete) {
                    wb.lsp_filter();
                } else {
                    wb.lsp_complete(None, false);
                }
            }
            Some(_) => wb.language.lsp.menu = None,
            None => {
                // Erased: the list follows, or closes before its word.
                if let Some(m) = &wb.language.lsp.menu {
                    if caret <= m.start {
                        wb.language.lsp.menu = None;
                    } else {
                        wb.lsp_filter();
                    }
                }
            }
        }
        if let Some(c) = typed {
            if sig_triggers.contains(&c) {
                wb.lsp_signature();
            } else if c == ')' {
                wb.language.lsp.signature = None;
            }
        }
        if wb.language.lsp.card.as_ref().is_some_and(|c| c.keyboard) {
            wb.language.lsp.card = None;
        }
    }
    // The caret left the word of the list, or the line of the signature.
    if let Some(m) = &wb.language.lsp.menu
        && (m.doc != doc_id || caret < m.start || {
            let doc = &wb.docs[index];
            let rope = doc.buffer.rope();
            rope.char_to_line(caret) != rope.char_to_line(m.start)
        })
    {
        wb.language.lsp.menu = None;
    }
    if let Some(sig) = &wb.language.lsp.signature {
        let line = wb.docs[index].buffer.rope().char_to_line(caret);
        if sig.doc != doc_id || line != sig.line {
            wb.language.lsp.signature = None;
        }
    }
    if let Some(card) = &wb.language.lsp.card
        && card.keyboard
        && (card.doc != doc_id || card.caret != caret)
    {
        wb.language.lsp.card = None;
    }
    if std::mem::take(&mut wb.language.lsp.pending_card) {
        wb.lsp_hover_at_caret();
    }

    // A click puts the card of the pointer away.
    if ui.input(|i| i.pointer.any_pressed()) && !over_card_now(wb, ui) {
        if wb.language.lsp.card.as_ref().is_some_and(|c| !c.keyboard) {
            wb.language.lsp.card = None;
        }
        wb.language.lsp.resting = None;
        wb.language.lsp.clicked_at = ui.input(|i| i.pointer.hover_pos());
    }
    if let Some(at) = wb.language.lsp.clicked_at
        && ui
            .input(|i| i.pointer.hover_pos())
            .is_none_or(|p| p.distance(at) > 4.0)
    {
        wb.language.lsp.clicked_at = None;
    }

    // Control+click: a link is followed, a name leads to its definition.
    if let Some(at) = out.go_to
        && !wb.follow_link(index, at)
    {
        wb.lsp_definition(Some(at));
    }
    // Control held over a link: it is underlined.
    let link = out
        .link_hover
        .and_then(|at| wb.link_target(index, at))
        .map(|(line, range, _)| (line, range));
    if let Some(doc) = wb.docs.get_mut(index) {
        doc.view.link = link;
    }

    // The pointer resting on a word.
    let over_card = over_card_now(wb, ui);
    match out.hover {
        Some((at, pos))
            if !ui.input(|i| i.pointer.any_down()) && wb.language.lsp.clicked_at.is_none() =>
        {
            let doc = &wb.docs[index];
            let mut range = word_around(doc, at);
            if range.is_empty() {
                range = at..at + 1;
            }
            let same_card =
                wb.language.lsp.card.as_ref().is_some_and(|c| {
                    c.doc == doc_id && (c.range == range || c.range.contains(&at))
                });
            let rested = (doc_id, range.clone(), doc.buffer.version());
            if same_card || over_card {
                wb.language.lsp.resting = None;
            } else if wb.language.lsp.rested.as_ref() == Some(&rested) {
                // Already asked about this word.
                wb.language.lsp.resting = None;
            } else {
                if wb.language.lsp.card.as_ref().is_some_and(|c| !c.keyboard) {
                    wb.language.lsp.card = None;
                }
                match &wb.language.lsp.resting {
                    Some((d, r, since)) if *d == doc_id && *r == range => {
                        if now - since > 0.45 {
                            wb.language.lsp.resting = None;
                            wb.language.lsp.rested = Some(rested);
                            wb.lsp_open_card(index, at, pos + vec2(0.0, 18.0), false);
                        } else {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(120));
                        }
                    }
                    _ => {
                        wb.language.lsp.resting = Some((doc_id, range, now));
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(480));
                    }
                }
            }
        }
        _ => {
            wb.language.lsp.resting = None;
            if !over_card {
                wb.language.lsp.rested = None;
            }
            if !over_card && wb.language.lsp.card.as_ref().is_some_and(|c| !c.keyboard) {
                wb.language.lsp.card = None;
            }
        }
    }
}

pub(super) fn over_card_now(wb: &Workbench, ui: &Ui) -> bool {
    wb.language
        .lsp
        .card_rect
        .zip(ui.input(|i| i.pointer.hover_pos()))
        .is_some_and(|(r, p)| r.expand(6.0).contains(p))
}

pub(super) fn hover_card(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &Strings,
    colors: &Palette,
    font_size: f32,
    screen: Rect,
) {
    let Some(card) = &wb.language.lsp.card else {
        wb.language.lsp.card_rect = None;
        return;
    };
    if wb.language.lsp.menu.is_some()
        || wb.language.lsp.rename.is_some()
        || wb.language.lsp.places.is_some()
        || wb.language.lsp.help.is_some()
    {
        wb.language.lsp.card_rect = None;
        return;
    }
    let width = 460.0;
    let mut at = card.at;
    at.x = at.x.min(screen.right() - width - 20.0).max(screen.left());
    // The texture of its picture, made once.
    if let Some(card) = &mut wb.language.lsp.card
        && let Some(image) = &mut card.image
        && image.texture.is_none()
        && let Ok(read) = &image.read
    {
        image.texture = Some(ctx.load_texture(
            format!("vyron-card-image-{}", image.path.display()),
            read.texture_image(),
            egui::TextureOptions::LINEAR,
        ));
    }
    let Some(card) = &wb.language.lsp.card else {
        return;
    };
    let r = egui::Area::new(Id::unique("vyron-hover"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            popup_frame(colors).show(ui, |ui| {
                ui.set_min_width(280.0);
                ui.set_max_width(width);
                if let Some(image) = &card.image {
                    image_in_card(ui, image, t, colors);
                    if !card.problems.is_empty() || card.help.is_some() || card.loading {
                        ui.separator();
                    }
                }
                for (sev, message) in &card.problems {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(severity_icon(*sev)).color(severity_color(*sev, colors)),
                        );
                        ui.label(RichText::new(message).size(12.5).color(colors.text));
                    });
                }
                if !card.problems.is_empty() && (card.help.is_some() || card.loading) {
                    ui.separator();
                }
                if let Some(blocks) = &card.help {
                    show_blocks(ui, blocks, colors, font_size);
                } else if card.loading {
                    ui.horizontal(|ui| {
                        crate::spinner::spinner(ui);
                        ui.label(
                            RichText::new(t.lsp_loading)
                                .size(12.0)
                                .color(colors.text_muted),
                        );
                    });
                }
                if card.keyboard {
                    ui.label(
                        RichText::new(t.lsp_card_hint)
                            .size(10.5)
                            .color(colors.text_muted),
                    );
                }
            });
        });
    // Below the bottom of the screen: above the word instead.
    let rect = r.response.rect;
    if rect.bottom() > screen.bottom()
        && let Some(card) = &mut wb.language.lsp.card
    {
        card.at.y = (card.at.y - rect.height() - 26.0).max(screen.top());
    }
    // Its size follows its text one frame late: draw again until it settles.
    if wb.language.lsp.card_rect.map(|r| r.size()) != Some(rect.size()) {
        ctx.request_repaint();
    }
    wb.language.lsp.card_rect = Some(rect);
}
