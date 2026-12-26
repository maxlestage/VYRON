//! What the servers answer, given to the part of the window that asked, or to the agent.

use super::*;

impl Workbench {
    pub(super) fn lsp_answer(&mut self, s: usize, pending: Pending, v: Value, ctx: &egui::Context) {
        let t = self.strings();
        let enc = self.language.lsp.servers[s].encoding();
        match pending {
            Pending::Completion { doc, start, asked } => {
                let Some(index) = self.active.filter(|&i| self.docs[i].id == doc) else {
                    return;
                };
                let incomplete = v.get("isIncomplete").and_then(Value::as_bool) == Some(true);
                let items = proto::completions(&v);
                let d = &self.docs[index];
                let caret = d.buffer.selection().head;
                // The caret left the word, or the text is another one.
                if caret < start || asked.since(d.buffer.rope(), start).is_none() {
                    self.language.lsp.menu = None;
                    return;
                }
                let anchor = self.language.lsp.menu.as_ref().map(|m| m.anchor);
                self.language.lsp.menu = Some(Menu {
                    doc,
                    server: s,
                    start,
                    items,
                    shown: Vec::new(),
                    selected: 0,
                    anchor: anchor.unwrap_or(self.language.caret_anchor),
                    incomplete,
                    asked: Some(asked),
                });
                self.lsp_filter();
            }
            Pending::Hover { doc, range } => {
                if let Some(card) = &mut self.language.lsp.card
                    && card.doc == doc
                    && card.range == range
                {
                    card.loading = false;
                    card.help = proto::hover(&v).map(|m| proto::markdown(&m));
                    if card.help.is_none() && card.problems.is_empty() {
                        self.language.lsp.card = None;
                    }
                }
            }
            Pending::Definition => {
                let found = proto::locations(&v);
                match found.len() {
                    0 => self.say(Level::Info, t.lsp_no_definition.to_owned()),
                    1 => {
                        let l = &found[0];
                        self.lsp_open_location(&l.path, l.range.start, enc);
                    }
                    _ => {
                        let title = t.lsp_definitions.to_owned();
                        self.lsp_show_places(title, &found, enc);
                    }
                }
            }
            Pending::Peek { doc } => {
                return self.lsp_peek_answered(doc, enc, &v, ctx);
            }
            Pending::OrganizeImports(read) => {
                let actions = proto::code_actions(&v);
                let action = actions
                    .iter()
                    .find(|a| a.kind.starts_with("source.organizeImports"))
                    .or(actions.first())
                    .cloned();
                match action {
                    Some(a) => self.lsp_do_action(s, a, read, true),
                    None => self.say(Level::Info, t.lsp_no_organize.to_owned()),
                }
            }
            Pending::ProjectSymbols { query } => {
                if let Some(p) = &mut self.language.lsp.project_symbols {
                    p.list = proto::project_symbols(&v);
                    let empty = p.list.is_empty() && !query.is_empty();
                    p.answered = Some(query);
                    p.asked = None;
                    ctx.request_repaint();
                    if empty && p.tries < SYMBOLS_TRIES {
                        p.empty_since = Some(std::time::Instant::now());
                        ctx.request_repaint_after(SYMBOLS_AGAIN);
                    }
                }
            }
            Pending::Goto(goto) => {
                let found = proto::locations(&v);
                match found.len() {
                    0 => {
                        let message = match goto {
                            Goto::TypeDefinition => t.lsp_no_type_definition,
                            Goto::Implementation => t.lsp_no_implementation,
                        };
                        self.say(Level::Info, message.to_owned());
                    }
                    1 => {
                        let l = &found[0];
                        self.lsp_open_location(&l.path, l.range.start, enc);
                    }
                    _ => {
                        let title = match goto {
                            Goto::TypeDefinition => t.lsp_definitions,
                            Goto::Implementation => t.lsp_implementations,
                        };
                        self.lsp_show_places(title.to_owned(), &found, enc);
                    }
                }
            }
            Pending::CallItem { incoming } => match proto::call_item(&v) {
                Some((name, item)) => {
                    let method = if incoming {
                        "callHierarchy/incomingCalls"
                    } else {
                        "callHierarchy/outgoingCalls"
                    };
                    self.lsp_request(
                        s,
                        method,
                        proto::calls(&item),
                        Pending::Calls { incoming, name },
                    );
                }
                None => self.say(Level::Info, t.lsp_no_function.to_owned()),
            },
            Pending::Calls { incoming, name } => {
                self.lsp_calls_answered(incoming, &name, enc, &v);
            }
            Pending::TypeItem { supertypes } => match proto::call_item(&v) {
                Some((name, item)) => {
                    let method = if supertypes {
                        "typeHierarchy/supertypes"
                    } else {
                        "typeHierarchy/subtypes"
                    };
                    self.lsp_request(
                        s,
                        method,
                        proto::calls(&item),
                        Pending::Types { supertypes, name },
                    );
                }
                None => self.say(Level::Info, t.lsp_no_type.to_owned()),
            },
            Pending::Types { supertypes, name } => {
                self.lsp_types_answered(supertypes, &name, enc, &v);
            }
            Pending::References { name } => {
                let found = proto::locations(&v);
                if found.is_empty() {
                    self.say(Level::Info, t.lsp_no_references.to_owned());
                } else {
                    let title = fill(t.lsp_references_of, &[&name, &found.len()]);
                    self.lsp_show_places(title, &found, enc);
                }
            }
            Pending::WillRename(read) => {
                let files = proto::workspace_edit(&v);
                self.lsp_will_rename_answered(Some(Wanted { enc, files, read }));
            }
            // Answered before: it goes back to the agent.
            Pending::Agent => {}
            Pending::Rename(read) => {
                let files = proto::workspace_edit(&v);
                if files.is_empty() {
                    self.say(Level::Info, t.lsp_rename_nothing.to_owned());
                    return;
                }
                self.lsp_change(vec![Wanted { enc, files, read }], Then::Renamed);
            }
            Pending::Format { doc, version } => {
                let edits = proto::text_edits(&v);
                if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                    if d.buffer.version() != version {
                        self.say_changed_meanwhile();
                    } else if edits.is_empty() {
                        self.say(Level::Info, t.lsp_formatted_nothing.to_owned());
                    } else {
                        let changes = doc_edits(d, &edits, enc);
                        d.buffer.apply_edits(&changes);
                        d.view.scroll_to_caret = true;
                        self.say(Level::Info, t.lsp_formatted.to_owned());
                    }
                }
            }
            Pending::FormatThenSave { doc, version } => {
                let edits = proto::text_edits(&v);
                if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc)
                    && d.buffer.version() == version
                    && !edits.is_empty()
                {
                    let changes = doc_edits(d, &edits, enc);
                    d.buffer.apply_edits(&changes);
                }
                self.lsp_save_formatted(doc);
                ctx.request_repaint();
            }
            Pending::Actions { doc } => {
                if let Some(actions) = &mut self.language.lsp.actions
                    && actions.doc == doc
                {
                    actions.list = Some(proto::code_actions(&v));
                    ctx.request_repaint();
                }
            }
            Pending::Resolve(read) => {
                if let Some(action) = proto::code_actions(&v).into_iter().next() {
                    self.lsp_do_action(s, action, read, false);
                }
            }
            Pending::Command => {}
            Pending::Symbols { doc } => {
                if let Some(symbols) = &mut self.language.lsp.symbols
                    && symbols.doc == doc
                {
                    symbols.list = Some(proto::symbols(&v));
                    ctx.request_repaint();
                }
            }
            Pending::Inlay {
                doc,
                version,
                enc,
                window,
            } => {
                return self.lsp_inlay_answered(doc, version, enc, window, &v, ctx);
            }
            Pending::Lens { doc, version } => {
                return self.lsp_lens_answered(s, doc, version, &v, ctx);
            }
            Pending::LensResolve { doc, version, at } => {
                if let (Some(d), Some(lens)) = (
                    self.docs.iter_mut().find(|d| d.id == doc),
                    proto::resolved_lens(&v),
                ) {
                    d.view.lens.resolved(version, at, lens);
                    ctx.request_repaint();
                }
            }
            Pending::Semantic {
                doc,
                version,
                enc,
                window,
            } => {
                return self.lsp_semantic_answered(s, (doc, version), enc, window, &v, ctx);
            }
            Pending::Marks {
                doc,
                version,
                caret,
                enc,
            } => {
                return self.lsp_symbol_marks_answered(doc, version, caret, enc, &v, ctx);
            }
            Pending::Outline { doc, version } => {
                let early = self.language.lsp.servers[s].busy().is_some();
                if let Some(o) = &mut self.language.lsp.outline
                    && o.doc == doc
                    && o.version == version
                {
                    o.list = Some(Arc::new(proto::symbols(&v)));
                    o.pending = false;
                    o.early = early;
                    o.refused = 0;
                    ctx.request_repaint();
                }
            }
            Pending::Signature { doc } => {
                let Some(index) = self.active.filter(|&i| self.docs[i].id == doc) else {
                    return;
                };
                let line = self.docs[index]
                    .buffer
                    .rope()
                    .char_to_line(self.docs[index].buffer.selection().head);
                self.language.lsp.signature =
                    proto::signature(&v).map(|(label, param, help)| Signature {
                        doc,
                        label,
                        param,
                        help,
                        at: self.language.caret_top,
                        line,
                    });
            }
        }
        ctx.request_repaint();
    }

    /// Asks a language server what the agent wants to know; tells it at
    /// once when no server can answer.
    pub(crate) fn lsp_agent_ask(
        &mut self,
        ask: vyron_agent::lookup::Ask,
        reply: vyron_agent::lookup::Reply,
    ) {
        use vyron_agent::lookup::Ask;
        let path = match &ask {
            Ask::Symbols(_) => None,
            Ask::References { path, .. } => Some(path.as_path()),
        };
        let language = path.map(Language::from_path);
        let symbols = path.is_none();
        let found = self.language.lsp.servers.iter().position(|server| {
            server.client.is_some()
                && server.state == ServerState::Ready
                && if symbols {
                    server.caps.workspace_symbols
                } else {
                    server.caps.references
                }
                && language.is_none_or(|l| {
                    servers::for_language(l)
                        .iter()
                        .any(|spec| spec.name == server.spec.name)
                })
                && path.is_none_or(|p| p.starts_with(&server.root))
        });
        let Some(s) = found else {
            let _ = reply.send(None);
            return;
        };
        let asked = match ask {
            Ask::Symbols(query) => self.lsp_request(
                s,
                "workspace/symbol",
                json!({ "query": query }),
                Pending::Agent,
            ),
            Ask::References {
                path,
                line,
                character,
            } => {
                let params = proto::references(&path, Position { line, character });
                self.lsp_request(s, "textDocument/references", params, Pending::Agent)
            }
        };
        match asked {
            Some(id) => {
                self.ai.agent_asks.insert((s, id), (reply, symbols));
            }
            None => {
                let _ = reply.send(None);
            }
        }
    }

    /// Gives the agent the answer of a server: None if it failed.
    pub(super) fn lsp_agent_answered(&mut self, s: usize, id: i64, answer: Option<Value>) {
        use vyron_agent::lookup::Place;
        let Some((reply, symbols)) = self.ai.agent_asks.remove(&(s, id)) else {
            return;
        };
        let places = answer.map(|v| {
            if symbols {
                proto::project_symbols(&v)
                    .into_iter()
                    .map(|p| Place {
                        name: p.name,
                        kind: p.kind,
                        path: p.path,
                        line: p.at.line,
                        character: p.at.character,
                    })
                    .collect()
            } else {
                proto::locations(&v)
                    .into_iter()
                    .map(|l| Place {
                        name: String::new(),
                        kind: 0,
                        path: l.path,
                        line: l.range.start.line,
                        character: l.range.start.character,
                    })
                    .collect()
            }
        });
        let _ = reply.send(places);
    }
}
