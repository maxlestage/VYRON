//! Going somewhere: definitions, references, calls, types, symbols, and the list of places found.

use super::*;
use vyron_core::paths::shown;
use vyron_filesystem::DocumentId;

impl Workbench {
    pub(super) fn lsp_open_location(&mut self, path: &Path, p: Position, enc: Encoding) {
        // The column needs the text of the line.
        let line_text = self
            .docs
            .iter()
            .find(|d| d.is_file(path))
            .map(|d| {
                d.buffer
                    .rope()
                    .line(p.line.min(d.buffer.rope().len_lines() - 1))
            })
            .or_else(|| {
                std::fs::read_to_string(path)
                    .ok()
                    .and_then(|t| t.lines().nth(p.line).map(str::to_owned))
            })
            .unwrap_or_default();
        let column = enc.from_server(&line_text, p.character);
        self.open_at(path.to_path_buf(), p.line, column);
    }

    pub(crate) fn lsp_show_places(
        &mut self,
        title: String,
        found: &[proto::Location],
        enc: Encoding,
    ) {
        let found: Vec<(&proto::Location, Option<&str>)> =
            found.iter().map(|l| (l, None)).collect();
        self.lsp_show_named_places(title, &found, enc);
    }

    /// Shows places in the panel, each with the name of what is there
    /// before its line when it has one.
    pub(super) fn lsp_show_named_places(
        &mut self,
        title: String,
        found: &[(&proto::Location, Option<&str>)],
        enc: Encoding,
    ) {
        let mut cache: HashMap<PathBuf, Vec<String>> = HashMap::new();
        let mut items = Vec::new();
        for &(l, name) in found {
            let lines = cache.entry(l.path.clone()).or_insert_with(|| {
                self.docs
                    .iter()
                    .find(|d| d.is_file(&l.path))
                    .map(|d| d.buffer.text())
                    .or_else(|| std::fs::read_to_string(&l.path).ok())
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect()
            });
            let text = lines.get(l.range.start.line).cloned().unwrap_or_default();
            let column = enc.from_server(&text, l.range.start.character);
            let text = match name {
                Some(name) => format!("{name} — {}", text.trim()),
                None => text.trim().to_owned(),
            };
            items.push((l.path.clone(), l.range.start.line, column, text));
        }
        items.sort_by(|a, b| (&a.0, a.1, a.2).cmp(&(&b.0, b.1, b.2)));
        items.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1 && a.2 == b.2);
        self.language.lsp.places = Some(Places {
            title,
            items,
            unread: None,
        });
    }

    /// Goes to the definition of what is at `at` (the caret when `None`).
    pub(crate) fn lsp_definition(&mut self, at: Option<usize>) {
        // In Markdown, a link leads to its title, its note, its file.
        if let Some(index) = self.active {
            let at = at.unwrap_or(self.docs[index].buffer.selection().head);
            if self.markdown_follow(index, at).is_some() && self.follow_link(index, at) {
                return;
            }
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let at = at.unwrap_or(doc.buffer.selection().head);
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::at(&path, to_lsp(doc, at, enc));
        self.lsp_request(s, "textDocument/definition", params, Pending::Definition);
    }

    /// Shows the definition of the name at the caret in a card.
    pub(crate) fn lsp_peek(&mut self) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::at(&path, to_lsp(doc, at, enc));
        let pending = Pending::Peek { doc: doc.id };
        self.lsp_request(s, "textDocument/definition", params, pending);
    }

    /// Goes to the type of the name at the caret, or to the
    /// implementations of what it names.
    pub(crate) fn lsp_goto(&mut self, goto: Goto) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        let caps = &self.language.lsp.servers[s].caps;
        let (offered, method) = match goto {
            Goto::TypeDefinition => (caps.type_definition, "textDocument/typeDefinition"),
            Goto::Implementation => (caps.implementation, "textDocument/implementation"),
        };
        if !offered {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_go, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::at(&path, to_lsp(doc, at, enc));
        self.lsp_request(s, method, params, Pending::Goto(goto));
    }

    /// Lists the calls of the function at the caret (`incoming`), or what
    /// it calls.
    pub(crate) fn lsp_calls(&mut self, incoming: bool) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.call_hierarchy {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_call, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::at(&path, to_lsp(doc, at, enc));
        self.lsp_request(
            s,
            "textDocument/prepareCallHierarchy",
            params,
            Pending::CallItem { incoming },
        );
    }

    /// Lists the types the type at the caret extends or implements
    /// (`supertypes`), or those that extend or implement it.
    pub(crate) fn lsp_types(&mut self, supertypes: bool) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.type_hierarchy {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_types, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::at(&path, to_lsp(doc, at, enc));
        self.lsp_request(
            s,
            "textDocument/prepareTypeHierarchy",
            params,
            Pending::TypeItem { supertypes },
        );
    }

    /// Lists the uses of the name at the caret.
    pub(crate) fn lsp_references(&mut self) {
        // The links that lead to a title of Markdown, without a server.
        if self.markdown_references() {
            return;
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let word = word_around(doc, at);
        let name = doc.buffer.rope().slice(word.start, word.end);
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::references(&path, to_lsp(doc, at, enc));
        self.lsp_request(
            s,
            "textDocument/references",
            params,
            Pending::References { name },
        );
    }

    /// Formats the active document.
    /// Lists the symbols of the document in the palette.
    pub(crate) fn lsp_symbols(&mut self) {
        use crate::palette::Mode;
        if self
            .app
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Symbols)
        {
            self.app.palette = None;
            return;
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.symbols {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_list_symbols, &[&name]));
            return;
        }
        let doc = &self.docs[index];
        let id = doc.id;
        let params = proto::document(&doc.path.clone().unwrap_or_default());
        self.language.lsp.symbols = Some(Symbols {
            doc: id,
            enc: self.language.lsp.servers[s].encoding(),
            list: None,
        });
        self.lsp_request(
            s,
            "textDocument/documentSymbol",
            params,
            Pending::Symbols { doc: id },
        );
        self.open_palette(Mode::Symbols);
    }

    /// Opens the palette that searches the symbols of the whole project.
    pub(crate) fn lsp_project_symbols(&mut self) {
        use crate::palette::Mode;
        if self
            .app
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::ProjectSymbols)
        {
            self.app.palette = None;
            return;
        }
        let Some((_, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.workspace_symbols {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_search_symbols, &[&name]));
            return;
        }
        self.language.lsp.project_symbols = Some(ProjectSymbols {
            server: s,
            enc: self.language.lsp.servers[s].encoding(),
            answered: None,
            asked: None,
            list: Vec::new(),
            empty_since: None,
            tries: 0,
        });
        self.open_palette(Mode::ProjectSymbols);
    }

    /// Asks the server for the symbols named like `query`, unless that is
    /// what the list answers already or an answer is awaited (the next
    /// question goes once it comes).
    pub(crate) fn lsp_project_symbols_ask(&mut self, query: &str) {
        let Some(p) = &self.language.lsp.project_symbols else {
            return;
        };
        let again = p.answered.as_deref() == Some(query)
            && p.list.is_empty()
            && p.tries < SYMBOLS_TRIES
            && p.empty_since.is_some_and(|t| t.elapsed() >= SYMBOLS_AGAIN);
        if p.asked.is_some() || (p.answered.as_deref() == Some(query) && !again) {
            return;
        }
        let s = p.server;
        if s >= self.language.lsp.servers.len() || self.language.lsp.servers[s].client.is_none() {
            return;
        }
        if let Some(p) = &mut self.language.lsp.project_symbols {
            p.asked = Some(query.to_owned());
            p.empty_since = None;
            p.tries = if again { p.tries + 1 } else { 0 };
        }
        let params = serde_json::json!({ "query": query });
        let pending = Pending::ProjectSymbols {
            query: query.to_owned(),
        };
        self.lsp_request(s, "workspace/symbol", params, pending);
    }

    /// Goes to a symbol of the project found in the palette.
    pub(crate) fn lsp_go_to_project_symbol(&mut self, i: usize) {
        let Some(p) = &self.language.lsp.project_symbols else {
            return;
        };
        let Some(symbol) = p.list.get(i).cloned() else {
            return;
        };
        let enc = p.enc;
        self.lsp_open_location(&symbol.path, symbol.at, enc);
    }

    pub(crate) fn lsp_go_to_symbol(&mut self, i: usize) {
        let Some(symbols) = &self.language.lsp.symbols else {
            return;
        };
        let Some(symbol) = symbols.list.as_ref().and_then(|l| l.get(i)) else {
            return;
        };
        let (doc, at, enc) = (symbols.doc, symbol.at, symbols.enc);
        let Some(index) = self.index_of(doc) else {
            return;
        };
        self.activate(index);
        let d = &mut self.docs[index];
        let at = from_lsp(d, at, enc);
        d.buffer.set_caret(at, false);
        d.view.scroll_to_caret = true;
    }

    /// Shows the definition under the line, without leaving it.
    pub(super) fn lsp_peek_answered(
        &mut self,
        doc: DocumentId,
        enc: Encoding,
        v: &Value,
        ctx: &egui::Context,
    ) {
        let t = self.strings();
        let found = proto::locations(v);
        let Some(l) = found.first() else {
            self.say(Level::Info, t.lsp_no_definition.to_owned());
            return;
        };
        let text = self
            .docs
            .iter()
            .find(|d| d.is_file(&l.path))
            .map(|d| d.buffer.text())
            .or_else(|| {
                std::fs::metadata(&l.path)
                    .ok()
                    .filter(|m| m.len() < 8 << 20)
                    .and_then(|_| std::fs::read_to_string(&l.path).ok())
            })
            .unwrap_or_default();
        let line = l.range.start.line;
        let first = line.saturating_sub(PEEK_BEFORE);
        let shown: Vec<&str> = text
            .lines()
            .skip(first)
            .take(PEEK_BEFORE + PEEK_AFTER)
            .collect();
        let from_line = self
            .active
            .filter(|&i| self.docs[i].id == doc)
            .map(|i| self.docs[i].buffer.caret_position().0);
        if let Some(from_line) = from_line
            && !shown.is_empty()
        {
            self.language.lsp.peek = Some(Peek {
                doc,
                from_line,
                at: self.language.caret_anchor,
                path: l.path.clone(),
                position: l.range.start,
                first,
                text: shown.join("\n"),
                language: Language::from_path(&l.path),
                others: found.len() - 1,
                encoding: enc,
            });
        }
        ctx.request_repaint();
    }

    /// Who calls a function, or what it calls.
    pub(super) fn lsp_calls_answered(
        &mut self,
        incoming: bool,
        name: &str,
        enc: Encoding,
        v: &Value,
    ) {
        let t = self.strings();
        let found = proto::call_list(v, incoming);
        if found.is_empty() {
            let text = if incoming {
                t.lsp_no_incoming
            } else {
                t.lsp_no_outgoing
            };
            self.say(Level::Info, fill(text, &[&name]));
        } else {
            let title = if incoming {
                t.lsp_incoming_of
            } else {
                t.lsp_outgoing_of
            };
            let title = fill(title, &[&name, &found.len()]);
            let named: Vec<(&proto::Location, Option<&str>)> = found
                .iter()
                .map(|c| (&c.place, Some(c.name.as_str())))
                .collect();
            self.lsp_show_named_places(title, &named, enc);
        }
    }

    /// The types above or below a type.
    pub(super) fn lsp_types_answered(
        &mut self,
        supertypes: bool,
        name: &str,
        enc: Encoding,
        v: &Value,
    ) {
        let t = self.strings();
        let found = proto::type_list(v);
        if found.is_empty() {
            let text = if supertypes {
                t.lsp_no_supertypes
            } else {
                t.lsp_no_subtypes
            };
            self.say(Level::Info, fill(text, &[&name]));
        } else {
            let title = if supertypes {
                t.lsp_supertypes_of
            } else {
                t.lsp_subtypes_of
            };
            let title = fill(title, &[&name, &found.len()]);
            let named: Vec<(&proto::Location, Option<&str>)> = found
                .iter()
                .map(|c| (&c.place, Some(c.name.as_str())))
                .collect();
            self.lsp_show_named_places(title, &named, enc);
        }
    }
}

/// The card of Alt+F12: the code of the definition, under the line.
pub(super) fn peek_card(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &Strings,
    colors: &Palette,
    font_size: f32,
    screen: Rect,
) {
    let Some(peek) = &wb.language.lsp.peek else {
        return;
    };
    // The card goes with its line: another document or another line, and
    // it is gone.
    let here = wb
        .active_document()
        .filter(|d| d.id == peek.doc)
        .map(|d| d.buffer.caret_position().0);
    if here != Some(peek.from_line) {
        wb.language.lsp.peek = None;
        return;
    }
    let (mut open, mut close) = (false, false);
    let width = (screen.width() * 0.6).clamp(360.0, 760.0);
    let at = egui::pos2(
        peek.at
            .x
            .min(screen.right() - width - 12.0)
            .max(screen.left() + 8.0),
        peek.at.y + 4.0,
    );
    let size = font_size * 0.92;
    let r = egui::Area::new(Id::unique("vyron-peek"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            popup_frame(colors).show(ui, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    let name = peek
                        .path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    ui.label(
                        RichText::new(format!("{name}:{}", peek.position.line + 1))
                            .strong()
                            .color(colors.text),
                    )
                    .on_hover_text(wb.shown_path(&peek.path));
                    if peek.others > 0 {
                        ui.label(
                            RichText::new(fill(t.peek_others, &[&peek.others]))
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new(icons::CLOSE)).frame(false))
                            .on_hover_text(t.close)
                            .clicked()
                        {
                            close = true;
                        }
                        if ui
                            .button(t.peek_open)
                            .on_hover_text(t.peek_open_help)
                            .clicked()
                        {
                            open = true;
                        }
                    });
                });
                ui.add_space(4.0);
                let job = crate::markdown::code_job(&peek.text, Some(peek.language), size, colors);
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let target = peek.position.line - peek.first;
                ScrollArea::both()
                    .max_height(size * 1.45 * 14.0)
                    .show(ui, |ui| {
                        let numbers = (0..galley.rows.len())
                            .map(|i| format!("{:>4}", peek.first + i + 1))
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.horizontal_top(|ui| {
                            ui.label(
                                RichText::new(numbers)
                                    .font(FontId::monospace(size))
                                    .color(colors.text_muted),
                            );
                            let (rect, _) =
                                ui.allocate_exact_size(galley.size(), egui::Sense::hover());
                            if let Some(row) = galley.rows.get(target) {
                                let band = Rect::from_min_size(
                                    egui::pos2(rect.left() - 4.0, rect.top() + row.min_y()),
                                    egui::vec2(width, row.height()),
                                );
                                ui.painter().rect_filled(
                                    band,
                                    3.0,
                                    mix(colors.background, colors.accent, 0.16),
                                );
                            }
                            ui.painter().galley(rect.min, galley.clone(), colors.text);
                        });
                    });
                ui.label(
                    RichText::new(t.peek_keys)
                        .size(11.0)
                        .color(colors.text_muted),
                );
            });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (ctx.input(|i| i.pointer.any_pressed())
            && !crate::modal::is_open(ctx)
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !r.response.rect.contains(p)))
    {
        close = true;
    }
    if open {
        let peek = wb.language.lsp.peek.take();
        if let Some(p) = peek {
            wb.lsp_open_location(&p.path, p.position, p.encoding);
        }
    } else if close {
        wb.language.lsp.peek = None;
    }
}

pub(super) fn places_window(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &Strings,
    colors: &Palette,
) {
    let Some(places) = &wb.language.lsp.places else {
        return;
    };
    let screen = ctx.content_rect();
    let width = (screen.width() * 0.6).clamp(360.0, 760.0);
    let mut go = None;
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    let top = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
    egui::Area::new(Id::unique("vyron-places"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(screen.center().x - width / 2.0, screen.top() + 80.0))
        .show(ctx, |ui| {
            popup_frame(colors)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icons::LIST_TREE).color(colors.accent));
                        ui.label(RichText::new(&places.title).strong().color(colors.text));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 22.0, false, colors).clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    vyron_panel::unread::line(ui, places.unread.as_deref(), colors);
                    ui.add_space(4.0);
                    ScrollArea::vertical()
                        .max_height(screen.height() * 0.55)
                        .show(ui, |ui| {
                            let mut last: Option<&PathBuf> = None;
                            for (k, (path, line, _, text)) in places.items.iter().enumerate() {
                                if last != Some(path) {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  {}",
                                            icons::NEW_FILE,
                                            shown(path, top.as_deref())
                                        ))
                                        .size(12.0)
                                        .color(colors.text_muted),
                                    );
                                    last = Some(path);
                                }
                                let r = ui.add(
                                    egui::Button::new(
                                        RichText::new(format!("{:>5}   {text}", line + 1))
                                            .font(FontId::monospace(12.5))
                                            .color(colors.text),
                                    )
                                    .frame(false),
                                );
                                if r.clicked() {
                                    go = Some(k);
                                }
                            }
                        });
                    ui.label(
                        RichText::new(t.lsp_places_hint)
                            .size(10.5)
                            .color(colors.text_muted),
                    );
                });
        });
    if let Some(k) = go {
        let (path, line, column, _) = places.items[k].clone();
        wb.language.lsp.places = None;
        wb.open_at(path, line, column);
    } else if close {
        wb.language.lsp.places = None;
    }
}
