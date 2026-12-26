//! Completion as you type (servers, words, paths) and the help on parameters.

use super::*;
use std::ops::Range;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;

/// A word being typed that no open file completes.
#[derive(Debug, Clone)]
pub(crate) struct NoWords {
    pub(super) doc: DocumentId,
    pub(super) start: usize,
    pub(super) typed: String,
    pub(super) len: usize,
    pub(super) version: TextVersion,
}

impl NoWords {
    /// Whether `now` is this word with letters added, and nothing else
    /// changed: the same document and start, the text longer by these
    /// letters, and one change of the text at most for each.
    fn still(&self, now: &NoWords) -> bool {
        let Some(added) = now.typed.strip_prefix(self.typed.as_str()) else {
            return false;
        };
        let added = added.chars().count();
        now.doc == self.doc
            && now.start == self.start
            && added > 0
            && now.len == self.len + added
            && now.version != self.version
            && (now.version.given_since(self.version)).is_some_and(|n| n <= added as u64)
    }
}

impl Workbench {
    /// Asks for completion at the caret.
    /// With no language server ready to complete, the words of the open
    /// files are offered.
    pub(crate) fn lsp_complete(&mut self, trigger: Option<char>, tell: bool) {
        if trigger.is_none() && tell && self.paths_complete() {
            return;
        }
        let ready = self
            .lsp_active(false)
            .filter(|&(_, s)| self.language.lsp.servers[s].caps.completion);
        let Some((index, s)) = ready else {
            if trigger.is_none() && !self.words_complete(tell) && tell {
                self.lsp_active(true);
            }
            return;
        };
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let caret = doc.buffer.selection().head;
        let start = word_start(doc, caret);
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::completion(&path, to_lsp(doc, caret, enc), trigger);
        let pending = Pending::Completion {
            doc: doc.id,
            start,
            asked: Completed {
                text: doc.buffer.rope().clone(),
                caret,
            },
        };
        self.lsp_request(s, "textDocument/completion", params, pending);
    }

    /// Offers the words of the open files that start like the one at the
    /// caret (two letters typed at least, one when asked); whether there
    /// were some.
    pub(super) fn words_complete(&mut self, asked: bool) -> bool {
        if !self.config.settings.editor.word_suggestions {
            return false;
        }
        let Some(index) = self.active else {
            return false;
        };
        let doc = &self.docs[index];
        let caret = doc.buffer.selection().head;
        let start = word_start(doc, caret);
        let typed = doc.buffer.rope().slice(start, caret);
        if typed.chars().count() < if asked { 1 } else { 2 } {
            return false;
        }
        // Letters added to a word no file completes find nothing either:
        // the files are not read again at each key, which costs a million
        // characters on a big file. Only when the text changed by these
        // letters alone.
        let now = NoWords {
            doc: doc.id,
            start,
            typed: typed.clone(),
            len: doc.buffer.rope().len_chars(),
            version: doc.buffer.version(),
        };
        if !asked
            && self
                .language
                .words_none
                .as_ref()
                .is_some_and(|n| n.still(&now))
        {
            self.language.words_none = Some(now);
            self.language.lsp.menu = None;
            return false;
        }
        self.language.words_none = None;
        self.language.words_read += 1;
        let (current, at) = crate::words::around(doc.buffer.rope(), caret);
        let others: Vec<(String, String)> = self
            .docs
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != index)
            .take(20)
            .map(|(_, d)| (d.title(), crate::words::head(d.buffer.rope())))
            .collect();
        let words = crate::words::offer(
            &typed,
            &current,
            at,
            others.iter().map(|(n, t)| (n.as_str(), t.as_str())),
        );
        if words.is_empty() {
            self.language.words_none = Some(now);
            self.language.lsp.menu = None;
            return false;
        }
        let items = words
            .into_iter()
            .enumerate()
            .map(|(rank, w)| proto::Completion {
                label: w.text.clone(),
                kind: 1,
                detail: w.from,
                documentation: None,
                insert: w.text.clone(),
                snippet: false,
                edit: None,
                filter: w.text,
                sort: format!("{rank:05}"),
                more: Vec::new(),
                deprecated: false,
            })
            .collect();
        let doc = self.docs[index].id;
        let anchor = self.language.lsp.menu.as_ref().map(|m| m.anchor);
        self.language.lsp.menu = Some(Menu {
            doc,
            server: usize::MAX,
            start,
            items,
            shown: Vec::new(),
            selected: 0,
            anchor: anchor.unwrap_or(self.language.caret_anchor),
            incomplete: false,
            asked: None,
        });
        self.lsp_filter();
        self.language.lsp.menu.is_some()
    }

    /// In a path being typed (`"./assets/lo`), lists the files of its
    /// folder, the folders first; whether the caret is in one. A path that
    /// starts with `/` starts at the project; the others at the folder of
    /// the file.
    pub(crate) fn paths_complete(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        let doc = &self.docs[index];
        let s = doc.buffer.selection();
        let in_paths = self.language.lsp.menu.as_ref().is_some_and(Menu::of_paths);
        let none = |wb: &mut Workbench| {
            if in_paths {
                wb.language.lsp.menu = None;
            }
            false
        };
        if doc.buffer.caret_count() > 1 || s.anchor != s.head {
            return none(self);
        }
        let caret = s.head;
        let before = line_before(doc.buffer.rope(), caret);
        // In a Markdown link, after `#`: the titles it may lead to.
        if doc.language == vyron_core::Language::Markdown
            && let Some((file, typed)) = crate::markdown_links::typed_anchor(&before)
        {
            let base = doc.path.as_ref().and_then(|p| p.parent());
            let Some(titles) = crate::markdown_links::titles_for(&doc.buffer.text(), base, file)
            else {
                return none(self);
            };
            let items = titles
                .into_iter()
                .enumerate()
                .map(|(rank, (anchor, title))| proto::Completion {
                    label: anchor.clone(),
                    kind: 18,
                    detail: Some(title),
                    documentation: None,
                    insert: anchor.clone(),
                    snippet: false,
                    edit: None,
                    filter: anchor,
                    sort: format!("{rank:05}"),
                    more: Vec::new(),
                    deprecated: false,
                })
                .collect();
            let start = caret - typed.chars().count();
            let doc = self.docs[index].id;
            let anchor = self.language.lsp.menu.as_ref().map(|m| m.anchor);
            self.language.lsp.menu = Some(Menu {
                doc,
                server: PATHS,
                start,
                items,
                shown: Vec::new(),
                selected: 0,
                anchor: anchor.unwrap_or(self.language.caret_anchor),
                incomplete: false,
                asked: None,
            });
            self.lsp_filter();
            return self.language.lsp.menu.is_some();
        }
        let Some(path) = vyron_core::paths::typed(&before) else {
            return none(self);
        };
        let (folder, name) = vyron_core::paths::split(path);
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let here = doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);
        let base = if folder.starts_with('/') {
            root.or(here)
        } else {
            here.or(root)
        };
        let Some(base) = base else {
            return none(self);
        };
        let dir = base.join(folder.trim_start_matches('/'));
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return none(self);
        };
        let hidden = name.starts_with('.');
        let mut found: Vec<(bool, String, u64)> = entries
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                if n == ".git" || n.starts_with('.') && !hidden {
                    return None;
                }
                let meta = std::fs::metadata(e.path()).ok()?;
                Some((meta.is_dir(), n, meta.len()))
            })
            .take(PATHS_MOST)
            .collect();
        found.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| vyron_editor::buffer::natural_order(&a.1, &b.1))
        });
        let strings = self.strings();
        let items = found
            .into_iter()
            .enumerate()
            .map(|(rank, (is_dir, n, len))| {
                let text = if is_dir { format!("{n}/") } else { n.clone() };
                proto::Completion {
                    label: text.clone(),
                    kind: if is_dir { 19 } else { 17 },
                    detail: (!is_dir).then(|| strings.size(len)),
                    documentation: None,
                    insert: text,
                    snippet: false,
                    edit: None,
                    filter: n,
                    sort: format!("{rank:05}"),
                    more: Vec::new(),
                    deprecated: false,
                }
            })
            .collect();
        let start = caret - name.chars().count();
        let doc = self.docs[index].id;
        let anchor = self.language.lsp.menu.as_ref().map(|m| m.anchor);
        self.language.lsp.menu = Some(Menu {
            doc,
            server: PATHS,
            start,
            items,
            shown: Vec::new(),
            selected: 0,
            anchor: anchor.unwrap_or(self.language.caret_anchor),
            incomplete: false,
            asked: None,
        });
        self.lsp_filter();
        true
    }

    /// Filters and orders the list for the word typed so far.
    pub(super) fn lsp_filter(&mut self) {
        let Some(menu) = &mut self.language.lsp.menu else {
            return;
        };
        let Some(doc) = self.docs.iter().find(|d| d.id == menu.doc) else {
            self.language.lsp.menu = None;
            return;
        };
        let caret = doc.buffer.selection().head;
        let typed = doc.buffer.rope().slice(menu.start, caret.max(menu.start));
        let mut shown: Vec<(u32, &str, usize)> = menu
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, c)| score(&c.filter, &typed).map(|sc| (sc, c.sort.as_str(), i)))
            .collect();
        shown.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        menu.shown = shown.into_iter().take(300).map(|(_, _, i)| i).collect();
        menu.selected = 0;
        if menu.shown.is_empty() {
            self.language.lsp.menu = None;
        }
    }

    /// Puts the chosen completion in the text.
    pub(super) fn lsp_accept(&mut self) {
        let Some(menu) = self.language.lsp.menu.take() else {
            return;
        };
        let Some(&i) = menu.shown.get(menu.selected) else {
            return;
        };
        let item = menu.items[i].clone();
        let mut more = Vec::new();
        let enc = self
            .language
            .lsp
            .servers
            .get(menu.server)
            .map(Server::encoding)
            .unwrap_or_default();
        let Some(doc) = self.docs.iter_mut().find(|d| d.id == menu.doc) else {
            return;
        };
        let caret = doc.buffer.selection().head;
        let word = menu.start.min(caret)..caret;
        let Range { start, end } = match &menu.asked {
            // The server gives places in the text it was asked about: more
            // than the word changed, they are those of something else.
            Some(asked) => {
                let Some(moved) = asked.since(doc.buffer.rope(), menu.start) else {
                    return;
                };
                more = moved.edits(&item.more, enc);
                item.edit.as_ref().map_or(word, |e| {
                    let range = moved.range(e.range, enc);
                    range.start.min(caret)..range.end.max(caret)
                })
            }
            None => word,
        };
        let raw = item
            .edit
            .as_ref()
            .map_or(item.insert.as_str(), |e| e.text.as_str());
        // A snippet keeps its places: Tab goes from one to the next.
        let snippet = item
            .snippet
            .then(|| vyron_core::snippet::expand(raw, &|_| None));
        let (text, stop) = match &snippet {
            Some(e) => (e.text.clone(), 0..0),
            None => {
                let n = raw.chars().count();
                (raw.to_owned(), n..n)
            }
        };
        // Other edits (an import at the top) go first; they move the word.
        let mut shift = 0isize;
        if !more.is_empty() {
            for (r, t) in &more {
                if r.end <= start {
                    shift += t.chars().count() as isize - r.len() as isize;
                }
            }
            doc.buffer.apply_edits(&more);
        }
        let start = (start as isize + shift).max(0) as usize;
        let end = (end as isize + shift).max(0) as usize;
        if let Some(e) = snippet {
            let rope = doc.buffer.rope();
            let line_start = rope.line_to_char(rope.char_to_line(start));
            let indent: String = rope
                .slice(line_start, start)
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let e = vyron_core::snippet::indent(e, &indent, &doc.buffer.indent_unit());
            crate::snippets::start(doc, start..end, e);
        } else {
            doc.buffer.replace_with_caret(start..end, &text, stop.end);
        }
        if !stop.is_empty() {
            // The first value to give is selected: typing replaces it.
            doc.buffer.set_caret(start + stop.start, false);
            doc.buffer.set_caret(start + stop.end, true);
        }
        doc.view.scroll_to_caret = true;
        // A folder chosen: its files, at once.
        if menu.of_paths() {
            if text.ends_with('/') {
                self.paths_complete();
            }
            return;
        }
        // Inside parentheses: the signature helps with what comes.
        if text.contains('(') {
            self.lsp_signature();
        }
    }

    /// Asks for the signature of the call at the caret.
    pub(crate) fn lsp_signature(&mut self) {
        let Some((index, s)) = self.lsp_active(false) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.signature {
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::at(&path, to_lsp(doc, doc.buffer.selection().head, enc));
        let pending = Pending::Signature { doc: doc.id };
        self.lsp_request(s, "textDocument/signatureHelp", params, pending);
    }
}

pub(super) fn completion_menu(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &Strings,
    colors: &Palette,
    font_size: f32,
    screen: Rect,
) {
    let Some(menu) = &wb.language.lsp.menu else {
        return;
    };
    let of_words = menu.of_words();
    let of_paths = menu.of_paths();
    let row = 24.0;
    let shown = menu.shown.len();
    let visible = shown.min(10);
    let width = 380.0;
    let list_h = visible as f32 * row + 30.0;
    let mut at = menu.anchor;
    if at.y + list_h > screen.bottom() - 30.0 {
        at.y = (at.y - list_h - 26.0).max(screen.top());
    }
    at.x = at.x.min(screen.right() - width - 20.0).max(screen.left());
    let mut chosen = None;
    let selected = menu.selected;
    let items: Vec<Completion> = menu.shown.iter().map(|&i| menu.items[i].clone()).collect();
    let r = egui::Area::new(Id::unique("vyron-completion"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            popup_frame(colors)
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ScrollArea::vertical()
                        // Each row and the space after it: the last one whole.
                        .max_height(visible as f32 * (row + ui.spacing().item_spacing.y))
                        .auto_shrink([false, true])
                        .show_rows(ui, row, shown, |ui, range| {
                            for k in range {
                                let item = &items[k];
                                let (rect, r) =
                                    ui.allocate_exact_size(vec2(width, row), Sense::click());
                                if k == selected {
                                    ui.painter().rect_filled(
                                        rect,
                                        5.0,
                                        mix(colors.surface_alt, colors.accent, 0.25),
                                    );
                                    r.scroll_to_me(None);
                                } else if r.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        5.0,
                                        mix(colors.surface_alt, colors.text, 0.05),
                                    );
                                }
                                let kind = proto::kind_name(item.kind);
                                let letter = match item.kind {
                                    17 if of_paths => crate::icons::FILE.to_owned(),
                                    19 if of_paths => crate::icons::FOLDER.to_owned(),
                                    _ => kind
                                        .chars()
                                        .next()
                                        .unwrap_or('·')
                                        .to_ascii_uppercase()
                                        .to_string(),
                                };
                                let font = if of_paths {
                                    FontId::proportional(12.5)
                                } else {
                                    FontId::monospace(11.0)
                                };
                                ui.painter().text(
                                    pos2(rect.left() + 12.0, rect.center().y),
                                    Align2::CENTER_CENTER,
                                    letter,
                                    font,
                                    kind_color(item.kind, colors),
                                );
                                let mut label_color = colors.text;
                                if item.deprecated {
                                    label_color = colors.text_muted;
                                }
                                let label = ui.painter().text(
                                    pos2(rect.left() + 26.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    &item.label,
                                    FontId::monospace(font_size * 0.92),
                                    label_color,
                                );
                                if let Some(detail) = &item.detail {
                                    let room = rect.right() - label.right() - 16.0;
                                    if room > 40.0 {
                                        let max = (room / 6.5) as usize;
                                        let mut d: String = detail.chars().take(max).collect();
                                        if detail.chars().count() > max {
                                            d.push('…');
                                        }
                                        ui.painter().text(
                                            pos2(rect.right() - 8.0, rect.center().y),
                                            Align2::RIGHT_CENTER,
                                            d,
                                            FontId::proportional(11.0),
                                            colors.text_muted,
                                        );
                                    }
                                }
                                r.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::ListItem,
                                        true,
                                        &item.label,
                                    )
                                });
                                if r.clicked() {
                                    chosen = Some(k);
                                }
                            }
                        });
                    ui.add_space(2.0);
                    let hint = if of_words {
                        t.words_menu_hint
                    } else if of_paths {
                        t.paths_menu_hint
                    } else {
                        t.lsp_menu_hint
                    };
                    ui.label(RichText::new(hint).size(10.5).color(colors.text_muted));
                });
        });
    let menu_rect = r.response.rect;
    // The documentation of the chosen item, beside the list.
    if let Some(item) = items.get(selected)
        && !of_paths
        && (item.documentation.is_some() || item.detail.is_some())
    {
        let side = 340.0;
        let x = if menu_rect.right() + side + 8.0 < screen.right() {
            menu_rect.right() + 6.0
        } else {
            menu_rect.left() - side - 6.0
        };
        egui::Area::new(Id::unique("vyron-completion-doc"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x.max(screen.left()), menu_rect.top()))
            .interactable(false)
            .show(ctx, |ui| {
                popup_frame(colors).show(ui, |ui| {
                    ui.set_max_width(side);
                    if let Some(d) = &item.detail {
                        ui.label(
                            RichText::new(d)
                                .font(FontId::monospace(font_size * 0.88))
                                .color(colors.text),
                        );
                    }
                    if let Some(doc) = &item.documentation {
                        let blocks = proto::markdown(doc);
                        show_blocks(ui, &blocks, colors, font_size);
                    }
                });
            });
    }
    if let Some(k) = chosen {
        if let Some(m) = &mut wb.language.lsp.menu {
            m.selected = k;
        }
        wb.lsp_accept();
        wb.focus_editor = true;
    }
}

pub(super) fn signature_card(
    wb: &mut Workbench,
    ctx: &egui::Context,
    colors: &Palette,
    font_size: f32,
) {
    let Some(sig) = &wb.language.lsp.signature else {
        return;
    };
    let font = FontId::monospace(font_size * 0.92);
    let r = egui::Area::new(Id::unique("vyron-signature"))
        .order(egui::Order::Foreground)
        .fixed_pos(sig.at - vec2(0.0, 8.0))
        .pivot(Align2::LEFT_BOTTOM)
        .interactable(false)
        .show(ctx, |ui| {
            popup_frame(colors).show(ui, |ui| {
                ui.set_max_width(520.0);
                let mut job = egui::text::LayoutJob::default();
                let chars: Vec<char> = sig.label.chars().collect();
                let (a, b) = sig.param.clone().map_or((0, 0), |r| (r.start, r.end));
                let piece = |s: &[char]| s.iter().collect::<String>();
                let plain = egui::TextFormat::simple(font.clone(), colors.text_muted);
                let strong = egui::TextFormat {
                    font_id: font.clone(),
                    color: colors.text,
                    underline: Stroke::new(1.5, colors.accent),
                    ..Default::default()
                };
                job.append(&piece(&chars[..a.min(chars.len())]), 0.0, plain.clone());
                job.append(
                    &piece(&chars[a.min(chars.len())..b.min(chars.len())]),
                    0.0,
                    strong,
                );
                job.append(&piece(&chars[b.min(chars.len())..]), 0.0, plain);
                ui.label(job);
                if let Some(help) = &sig.help {
                    let first = proto::markdown(help);
                    if let Some(Block::Text(text)) =
                        first.iter().find(|b| matches!(b, Block::Text(_)))
                    {
                        ui.label(RichText::new(text).size(12.0).color(colors.text_muted));
                    }
                }
            });
        });
    let _ = r;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document where `Has` is typed, and the list a server gave for it:
    /// `HashMap`, with its import at the top.
    fn asked() -> Workbench {
        let mut wb = Workbench::new(crate::Options::default());
        wb.new_document();
        let doc = wb.active_document_mut().unwrap();
        doc.buffer.set_text("one();\nlet a = Has;\n");
        doc.buffer.set_caret("one();\nlet a = Has".len(), false);
        let at = |line, character| proto::Position { line, character };
        let edit = |start, end, text: &str| TextEdit {
            range: proto::Range { start, end },
            text: text.into(),
        };
        let item = proto::Completion {
            label: "HashMap".into(),
            kind: 7,
            detail: None,
            documentation: None,
            insert: "HashMap".into(),
            snippet: false,
            edit: Some(edit(at(1, 8), at(1, 11), "HashMap")),
            filter: "HashMap".into(),
            sort: "HashMap".into(),
            more: vec![edit(at(0, 0), at(0, 0), "use HashMap;\n")],
            deprecated: false,
        };
        let menu = Menu {
            doc: doc.id,
            server: 0,
            start: "one();\nlet a = ".len(),
            items: vec![item],
            shown: vec![0],
            selected: 0,
            anchor: Default::default(),
            incomplete: false,
            asked: Some(Completed {
                text: doc.buffer.rope().clone(),
                caret: doc.buffer.selection().head,
            }),
        };
        wb.language.lsp.menu = Some(menu);
        wb
    }

    fn text(wb: &Workbench) -> String {
        wb.active_document().unwrap().buffer.text()
    }

    #[test]
    fn a_completion_goes_with_its_import() {
        let done = "use HashMap;\none();\nlet a = HashMap;\n";
        let mut wb = asked();
        wb.lsp_accept();
        assert_eq!(text(&wb), done);
        // Letters typed and erased since the server was asked.
        for (typed, erased) in [("hMx", 1), ("", 1), ("hM", 0)] {
            let mut wb = asked();
            let doc = wb.active_document_mut().unwrap();
            for c in typed.chars() {
                doc.buffer.insert(&c.to_string());
            }
            for _ in 0..erased {
                doc.buffer.backspace();
            }
            wb.lsp_accept();
            assert_eq!(text(&wb), done, "{typed} -{erased}");
        }
    }

    #[test]
    fn a_completion_for_another_text_writes_nothing() {
        // A line came above, as when the file is read again.
        let mut wb = asked();
        let doc = wb.active_document_mut().unwrap();
        doc.buffer.apply_edits(&[(0..0, "zero();\n".into())]);
        let now = text(&wb);
        wb.lsp_accept();
        assert_eq!(text(&wb), now);
        assert!(wb.language.lsp.menu.is_none());
        // One letter of the same length changed, further down.
        let mut wb = asked();
        let doc = wb.active_document_mut().unwrap();
        let end = doc.buffer.rope().len_chars();
        doc.buffer.apply_edits(&[(end - 2..end - 1, ",".into())]);
        let now = text(&wb);
        wb.lsp_accept();
        assert_eq!(text(&wb), now);
    }

    /// The file is read again under the list: it closes, and Enter is a new
    /// line again.
    #[test]
    fn a_list_closes_when_its_file_is_read_again() {
        let mut wb = asked();
        let name = format!("vyron-list-{}.rs", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, "two();\n").unwrap();
        wb.docs[0].path = Some(file.clone());
        assert_eq!(wb.reload_document(0), Some(true));
        assert!(wb.language.lsp.menu.is_none());
        let _ = std::fs::remove_file(&file);
    }
}
