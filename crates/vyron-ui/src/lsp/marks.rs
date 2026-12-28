//! What the servers draw in the text: outline, hints, lenses, colours, marks of a symbol.

use super::*;
use vyron_core::process::unmarked;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;

impl Workbench {
    /// Asks the symbols of a document for its outline, quietly; the way its
    /// server counts columns, or `None` if no server can answer now.
    pub(crate) fn lsp_outline_request(&mut self, index: usize) -> Option<Encoding> {
        if self.active != Some(index) {
            return None;
        }
        let (index, s) = self.lsp_active(false)?;
        if !self.language.lsp.servers[s].caps.symbols {
            return None;
        }
        let doc = &self.docs[index];
        let pending = Pending::Outline {
            doc: doc.id,
            version: doc.buffer.version(),
        };
        let params = proto::document(&doc.path.clone().unwrap_or_default());
        self.lsp_request(s, "textDocument/documentSymbol", params, pending);
        Some(self.language.lsp.servers[s].encoding())
    }

    /// Asks the inlay hints of a document, quietly. Returns false if no
    /// server can answer now.
    pub(crate) fn lsp_inlay_request(&mut self, index: usize) -> bool {
        if self.active != Some(index) {
            return false;
        }
        let Some((index, s)) = self.lsp_active(false) else {
            return false;
        };
        if !self.language.lsp.servers[s].caps.inlay_hints {
            return false;
        }
        let doc = &self.docs[index];
        let enc = self.language.lsp.servers[s].encoding();
        let window = window(doc);
        let lines = window.clone().unwrap_or(0..usize::MAX);
        let params = proto::inlay_hints(
            &doc.path.clone().unwrap_or_default(),
            lines_range(doc.buffer.rope(), lines, enc),
        );
        let pending = Pending::Inlay {
            doc: doc.id,
            version: doc.buffer.version(),
            enc,
            window,
        };
        self.lsp_request(s, "textDocument/inlayHint", params, pending);
        true
    }

    /// Asks the code lenses of a document, quietly. Returns false if no
    /// server can answer now.
    pub(crate) fn lsp_lens_request(&mut self, index: usize) -> bool {
        if self.active != Some(index) {
            return false;
        }
        let Some((index, s)) = self.lsp_active(false) else {
            return false;
        };
        if !self.language.lsp.servers[s].caps.code_lens {
            return false;
        }
        let doc = &self.docs[index];
        let params = proto::code_lens_params(&doc.path.clone().unwrap_or_default());
        let pending = Pending::Lens {
            doc: doc.id,
            version: doc.buffer.version(),
        };
        self.lsp_request(s, "textDocument/codeLens", params, pending);
        true
    }

    /// Does what a code lens says: runs the program or the test in a
    /// terminal, shows the places it counts, or asks the server.
    pub(crate) fn lsp_lens_run(&mut self, doc: DocumentId, at: usize) {
        let Some(index) = self.docs.iter().position(|d| d.id == doc) else {
            return;
        };
        let Some(command) = self.docs[index]
            .view
            .lens
            .list
            .get(at)
            .and_then(|l| l.command.clone())
        else {
            return;
        };
        if self.own_lens_run(index, &command) {
            return;
        }
        let t = self.strings();
        let title = command.title.trim().to_owned();
        if let Some((folder, words)) = proto::cargo_runnable(&command.arguments) {
            let label = command
                .arguments
                .first()
                .and_then(|a| a["label"].as_str())
                .map_or_else(|| title.clone(), str::to_owned);
            // The terminal opens there, whatever way the server writes it.
            let root = self.explorer.tree.as_ref().map(|t| unmarked(t.root()));
            let folder = folder.filter(|f| Some(unmarked(f)) != root);
            self.lens_start(label, crate::lens::shell_line(folder.as_deref(), &words));
            return;
        }
        if let Some(words) = proto::rythme_runnable(&command.command, &command.arguments) {
            let root = self.explorer.tree.as_ref().map(|t| t.root());
            let hidden = vyron_core::script::hidden;
            if let Some((label, line)) = crate::lens::rythme_line(&words, root, hidden) {
                self.lens_start(label, line);
            }
            return;
        }
        let server = self.lsp_server_for(index);
        let enc = server.map_or(Encoding::Utf16, |s| self.language.lsp.servers[s].encoding());
        match command.command.as_str() {
            "rust-analyzer.showReferences" | "editor.action.showReferences" => {
                let places = proto::lens_locations(&command.arguments);
                match places.as_slice() {
                    [] => self.say(Level::Info, fill(t.lens_nothing, &[&title])),
                    [one] => self.lsp_open_location(&one.path, one.range.start, enc),
                    _ => self.lsp_show_places(title, &places, enc),
                }
            }
            "rust-analyzer.gotoLocation" => {
                if let Some(place) = command
                    .arguments
                    .first()
                    .map(proto::locations)
                    .and_then(|l| l.into_iter().next())
                {
                    self.lsp_open_location(&place.path, place.range.start, enc);
                }
            }
            name => match server {
                Some(s)
                    if self.language.lsp.servers[s]
                        .caps
                        .commands
                        .iter()
                        .any(|c| c == name) =>
                {
                    let params = proto::execute_command(name, &Value::Array(command.arguments));
                    self.lsp_request(s, "workspace/executeCommand", params, Pending::Command);
                }
                _ => self.say(Level::Info, fill(t.lens_unsupported, &[&title])),
            },
        }
    }

    /// Runs the command line of a lens once the files are saved: what runs
    /// is what the person sees.
    pub(crate) fn lens_start(&mut self, label: String, line: String) {
        self.start_once_saved(Starts::Terminal(label, line));
    }

    /// Starts this once the files changed are saved, if they are.
    pub(crate) fn start_once_saved(&mut self, starts: Starts) {
        let path = self.active_document().and_then(|d| d.path.clone());
        if path.is_some_and(|p| !self.may_run_in(&p)) {
            return;
        }
        let dirty: Vec<usize> = (0..self.docs.len())
            .filter(|i| self.docs[*i].is_dirty() && self.docs[*i].path.is_some())
            .collect();
        self.language.lsp.lens_run = Some(starts);
        if !dirty.into_iter().all(|i| self.save(i)) {
            self.language.lsp.lens_run = None;
        }
        self.lens_poll();
    }

    /// Starts what a lens runs when nothing is being saved any more.
    pub(crate) fn lens_poll(&mut self) {
        if self.language.lsp.lens_run.is_none()
            || self.docs.iter().any(|d| d.saving.is_some())
            || !self.language.lsp.format_saves.is_empty()
        {
            return;
        }
        match self.language.lsp.lens_run.take() {
            Some(Starts::Terminal(label, line)) => {
                self.terminal_task(label, line);
            }
            Some(Starts::Test { file, suite, name }) => self.with_tool(
                |w| &mut w.understand.test_radar,
                |radar, host| radar.run_one(host, &file, &suite, &name),
            ),
            None => {}
        }
    }

    /// Asks the colors of the names of a document shown; false when no
    /// server can answer.
    pub(crate) fn lsp_semantic_request(&mut self, index: usize) -> Option<bool> {
        if self.active != Some(index) {
            return Some(false);
        }
        let Some((index, s)) = self.lsp_active(false) else {
            return Some(false);
        };
        let Some(legend) = &self.language.lsp.servers[s].caps.semantic_tokens else {
            return Some(false);
        };
        let doc = &self.docs[index];
        let path = doc.path.clone().unwrap_or_default();
        let enc = self.language.lsp.servers[s].encoding();
        let window = window(doc);
        let (method, params) = match &window {
            None => ("textDocument/semanticTokens/full", proto::document(&path)),
            Some(lines) if legend.range => (
                "textDocument/semanticTokens/range",
                proto::document_range(&path, lines_range(doc.buffer.rope(), lines.clone(), enc)),
            ),
            // A big file, and a server that only answers for all of it:
            // the colors of the syntax are enough.
            Some(_) => return None,
        };
        let pending = Pending::Semantic {
            doc: doc.id,
            version: doc.buffer.version(),
            enc,
            window,
        };
        self.lsp_request(s, method, params, pending);
        Some(true)
    }

    /// Asks the places of the symbol under the caret of a document shown;
    /// false when no server can answer.
    pub(crate) fn lsp_symbol_marks_request(&mut self, index: usize) -> bool {
        if self.active != Some(index) {
            return false;
        }
        let Some((index, s)) = self.lsp_active(false) else {
            return false;
        };
        if !self.language.lsp.servers[s].caps.document_highlight {
            return false;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let caret = doc.buffer.selection().head;
        let params = proto::at(
            &doc.path.clone().unwrap_or_default(),
            to_lsp(doc, caret, enc),
        );
        let pending = Pending::Marks {
            doc: doc.id,
            version: doc.buffer.version(),
            caret,
            enc,
        };
        self.lsp_request(s, "textDocument/documentHighlight", params, pending);
        true
    }

    /// The hints of the server, kept if the text is still the one asked about.
    pub(super) fn lsp_inlay_answered(
        &mut self,
        doc: DocumentId,
        version: TextVersion,
        enc: Encoding,
        window: Option<std::ops::Range<usize>>,
        v: &Value,
        ctx: &egui::Context,
    ) {
        let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        if d.buffer.version() != version {
            // The text changed: asked again at the next pause.
            d.view.inlay.waiting = false;
            return;
        }
        let rope = d.buffer.rope();
        let lines = rope.len_lines();
        let list = proto::inlay_hint_list(v)
            .into_iter()
            .filter(|h| h.position.line < lines)
            .map(|h| {
                let line = h.position.line;
                let text = rope.line(line);
                let column = enc
                    .from_server(&text, h.position.character)
                    .min(text.chars().count());
                crate::inlay::Hint {
                    line,
                    column,
                    text: crate::inlay::text(&h.label, h.padding_left, h.padding_right),
                    swatch: None,
                }
            })
            .collect();
        d.view.inlay.answered(version, list, window);
        ctx.request_repaint();
    }

    /// The lenses of the server; the first of those without a title are asked again.
    pub(super) fn lsp_lens_answered(
        &mut self,
        s: usize,
        doc: DocumentId,
        version: TextVersion,
        v: &Value,
        ctx: &egui::Context,
    ) {
        let t = self.strings();
        let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        if d.buffer.version() != version {
            d.view.lens.waiting = false;
            return;
        }
        let lines = d.buffer.rope().len_lines();
        let mut list: Vec<_> = proto::code_lenses(v)
            .into_iter()
            .filter(|l| l.range.start.line < lines)
            .collect();
        // Those of a server that offers the same take the place of ours, but
        // for one that has nothing to say yet: it reads the project.
        let same = vyron_editor_view::runnable::offered_by_server(d.language);
        if (!same || list.is_empty())
            && let Some(own) = crate::lens::own_lenses(d, t)
        {
            list.extend(own);
            list.sort_by_key(|l| l.range.start.line);
        }
        let unresolved = d.view.lens.answered(version, list);
        if self.language.lsp.servers[s].caps.code_lens_resolve {
            let lenses = d.view.lens.list.clone();
            for at in unresolved.into_iter().take(LENSES_RESOLVED) {
                let pending = Pending::LensResolve { doc, version, at };
                self.lsp_request(s, "codeLens/resolve", lenses[at].raw.clone(), pending);
            }
        }
        ctx.request_repaint();
    }

    /// The colours of the server, for a document at one of its versions.
    pub(super) fn lsp_semantic_answered(
        &mut self,
        s: usize,
        (doc, version): (DocumentId, TextVersion),
        enc: Encoding,
        window: Option<std::ops::Range<usize>>,
        v: &Value,
        ctx: &egui::Context,
    ) {
        let Some(legend) = self.language.lsp.servers[s].caps.semantic_tokens.clone() else {
            return;
        };
        let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        if d.buffer.version() != version {
            d.view.semantic.waiting = false;
            return;
        }
        let rope = d.buffer.rope();
        let lines = rope.len_lines();
        let mut list = Vec::new();
        let mut line_text: Option<(usize, String, usize)> = None;
        for tok in proto::semantic_tokens(v, &legend) {
            if tok.line >= lines {
                break;
            }
            let mutable = crate::semantic::is_mutable(&tok.kind, &tok.modifiers);
            let kind = match crate::semantic::kind_of(&tok.kind, &tok.modifiers) {
                Some(kind) => kind,
                // A plain name that can change: underlined only.
                None if mutable => crate::highlight::Kind::Text,
                None => continue,
            };
            if line_text.as_ref().is_none_or(|(l, _, _)| *l != tok.line) {
                let text = rope.line(tok.line).to_string();
                let len = text.trim_end_matches(['\n', '\r']).chars().count();
                line_text = Some((tok.line, text, len));
            }
            let Some((_, text, len)) = line_text.as_ref() else {
                continue;
            };
            let start = enc.from_server(text, tok.start).min(*len);
            let end = enc.from_server(text, tok.start + tok.length).min(*len);
            if start < end {
                list.push(crate::semantic::Token {
                    line: tok.line,
                    span: crate::highlight::Span { start, end, kind },
                    mutable,
                });
            }
        }
        d.view.semantic.answered(version, lines, list, window);
        ctx.request_repaint();
    }

    /// Where the symbol at the caret is used in the file.
    pub(super) fn lsp_symbol_marks_answered(
        &mut self,
        doc: DocumentId,
        version: TextVersion,
        caret: usize,
        enc: Encoding,
        v: &Value,
        ctx: &egui::Context,
    ) {
        let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        if d.buffer.version() != version {
            d.view.symbol_marks.waiting = false;
            return;
        }
        let rope = d.buffer.rope();
        let lines = rope.len_lines();
        let list = proto::document_highlights(v)
            .into_iter()
            .filter(|h| h.range.start.line == h.range.end.line && h.range.start.line < lines)
            .filter_map(|h| {
                let line = h.range.start.line;
                let text = rope.line(line);
                let len = text.chars().count();
                let start = enc.from_server(&text, h.range.start.character).min(len);
                let end = enc.from_server(&text, h.range.end.character).min(len);
                (start < end).then_some(crate::symbol_marks::Mark {
                    line,
                    start,
                    end,
                    write: h.write,
                })
            })
            .collect();
        d.view.symbol_marks.answered(version, caret, list);
        ctx.request_repaint();
    }
}
