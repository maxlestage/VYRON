//! Language servers in the window: each open file is given to the server
//! of its language, which answers with completion, errors as you type,
//! definitions, references, renaming, formatting and help on hover. When a
//! language has no server on the computer, VYRON says which one to install,
//! and how.

use crate::chrome::icon_button;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{BottomView, Workbench};
use egui::{
    Align2, Color32, Event, FontId, Frame, Id, Key, Margin, Modifiers, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{Language, Strings};
pub use vyron_editor_view::lsp::*;
pub use vyron_editor_view::lsp::{Mark, from_lsp, severity_color, to_lsp};
use vyron_lsp::proto::{
    self, Block, Capabilities, Completion, Diagnostic, Encoding, Position, Severity, Sync, TextEdit,
};
use vyron_lsp::servers::{self, Server as Spec};
use vyron_lsp::{Client, Incoming, Value, json};
use vyron_panel::task::{self, Task};

fn locale(wb: &Workbench) -> &'static str {
    match wb.settings().locale() {
        vyron_core::i18n::Locale::Fr => "fr",
        vyron_core::i18n::Locale::Es => "es",
        vyron_core::i18n::Locale::En => "en",
    }
}

/// A word being typed that no open file completes.
#[derive(Debug, Clone)]
pub(crate) struct NoWords {
    doc: u64,
    start: usize,
    typed: String,
    len: usize,
    version: u64,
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
            && now.version > self.version
            && now.version - self.version <= added as u64
    }
}

impl Workbench {
    /// The server installed for a language, looked for once.
    fn lsp_find(&mut self, language: Language) -> Option<(&'static Spec, PathBuf)> {
        self.language
            .lsp
            .found
            .entry(language)
            .or_insert_with(|| {
                servers::for_language(language)
                    .iter()
                    .find_map(|s| vyron_core::process::which(s.program).map(|p| (s, p)))
            })
            .clone()
    }

    /// The offer of a server for the language of the active document,
    /// when it has none on the computer and the offer was not put off.
    pub(crate) fn lsp_offer(&mut self) -> Option<(Language, Offer)> {
        let doc = self.active_document()?;
        doc.path.as_ref()?;
        let language = doc.language;
        if servers::for_language(language).is_empty()
            || self.language.lsp.later.contains(&language)
            || self.language.lsp.help == Some(language)
        {
            return None;
        }
        if let Some((server, missing)) = self.lsp_missing_component() {
            let offer = Offer {
                spec: server.spec,
                toolchain: Some(missing.version().to_owned()),
                command: Some(missing.command),
                missing_tool: None,
            };
            return Some((language, offer));
        }
        if self.lsp_find(language).is_some() {
            return None;
        }
        if let Some(offer) = self.language.lsp.offers.get(&language) {
            return Some((language, offer.clone()));
        }
        let offer = offer_for(language)?;
        self.language.lsp.offers.insert(language, offer.clone());
        Some((language, offer))
    }

    /// Installs a server in the terminal, and looks for it until it is
    /// there.
    pub(crate) fn lsp_install(&mut self, language: Language, name: &'static str, cmd: String) {
        let try_in = self
            .lsp_missing_component()
            .map(|(s, _)| (s.program.clone(), s.root.clone()));
        self.terminal_run(cmd);
        let now = self.repaint.get().map_or(0.0, |c| c.input(|i| i.time));
        self.language.lsp.installing = Some(Installing {
            language,
            name,
            since: now,
            looked: now,
            try_in,
        });
        self.language.lsp.trying = None;
        self.language.lsp.help = None;
    }

    /// The server of the active document, when the version of Rust of its
    /// project came without it.
    fn lsp_missing_component(&self) -> Option<(&Server, servers::MissingComponent)> {
        let path = self.active_document()?.path.as_ref()?;
        let s = *self.language.lsp.by_path.get(path)?;
        let server = self.language.lsp.servers.get(s)?;
        let ServerState::Failed(why) = &server.state else {
            return None;
        };
        servers::missing_component(server.spec.program, why).map(|m| (server, m))
    }

    /// While a server installs: is it there yet?
    fn lsp_watch_install(&mut self, ctx: &egui::Context) {
        let Some(i) = self.language.lsp.installing.clone() else {
            return;
        };
        let now = ctx.input(|x| x.time);
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        // Its program is there already: does it start now?
        if let Some((program, root)) = i.try_in.clone() {
            let lsp = &mut self.language.lsp;
            match lsp.trying.as_mut().map(Task::poll) {
                Some(None) => {}
                Some(Some(task::Ended::Done(true))) => {
                    lsp.trying = None;
                    lsp.installing = None;
                    self.lsp_restart();
                    let t = self.strings();
                    self.say(Level::Info, fill(t.lsp_installed, &[&i.name]));
                }
                Some(Some(_)) => {
                    lsp.trying = None;
                    if let Some(i) = &mut lsp.installing {
                        i.looked = now;
                    }
                }
                None if now - i.since > 30.0 * 60.0 => lsp.installing = None,
                None if now - i.looked >= 2.0 => {
                    lsp.trying = Some(Task::spawn("vyron-lsp-try", &self.repaint, move |_| {
                        vyron_lsp::starts(&program, &root)
                    }));
                }
                None => {}
            }
            return;
        }
        if now - i.looked < 2.0 {
            return;
        }
        self.language.lsp.found.remove(&i.language);
        self.language.lsp.told.remove(&i.language);
        if self.lsp_find(i.language).is_some() {
            self.language.lsp.installing = None;
            self.language.lsp.offers.remove(&i.language);
            let t = self.strings();
            self.say(Level::Info, fill(t.lsp_installed, &[&i.name]));
        } else if now - i.since > 30.0 * 60.0 {
            self.language.lsp.installing = None;
        } else if let Some(i) = &mut self.language.lsp.installing {
            i.looked = now;
        }
    }

    /// The server of a document, started if needed.
    fn lsp_server_for(&mut self, index: usize) -> Option<usize> {
        // A folder not trusted starts no server: one can run its code
        // (build scripts, macros, plugins of the project).
        if self.app.restricted {
            return None;
        }
        let doc = &self.docs[index];
        let path = doc.path.clone()?;
        if let Some(&s) = self.language.lsp.by_path.get(&path) {
            return Some(s);
        }
        let language = doc.language;
        if servers::for_language(language).is_empty() {
            return None;
        }
        let Some((spec, program)) = self.lsp_find(language) else {
            if self.language.lsp.told.insert(language) {
                tracing::info!("no language server for {}", language.name());
            }
            return None;
        };
        let top = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let root = servers::root_for(&path, spec, top.as_deref());
        let found = self
            .language
            .lsp
            .servers
            .iter()
            .position(|s| s.spec.program == spec.program && s.root == root);
        let s = match found {
            Some(s) => s,
            None => {
                let locale = locale(self);
                let mut server = Server {
                    spec,
                    root: root.clone(),
                    client: None,
                    state: ServerState::Starting,
                    caps: Capabilities::default(),
                    init: 0,
                    open: HashMap::new(),
                    progress: HashMap::new(),
                    program: program.clone(),
                    restarts: Vec::new(),
                };
                match Client::start(&program, spec.args, &root, self.waker_after()) {
                    Ok(mut client) => {
                        server.init =
                            client.request("initialize", proto::initialize(&root, locale));
                        server.client = Some(client);
                        tracing::info!("{} started in {}", spec.name, root.display());
                    }
                    Err(e) => server.state = ServerState::Failed(e.to_string()),
                }
                self.language.lsp.servers.push(server);
                self.language.lsp.servers.len() - 1
            }
        };
        self.language.lsp.by_path.insert(path, s);
        Some(s)
    }

    /// Tells the server the text of a document, if it changed: only the
    /// range that changed when the server takes it, else the whole text at
    /// most every [`FULL_SYNC_EVERY`] unless `now`. The text is copied and
    /// turned into JSON on the thread that writes. Gives how long to wait
    /// for changes put off.
    fn lsp_sync(&mut self, index: usize, s: usize, now: bool) -> Option<std::time::Duration> {
        let doc = &self.docs[index];
        let path = doc.path.clone()?;
        let server = &mut self.language.lsp.servers[s];
        if server.state != ServerState::Ready {
            return None;
        }
        let client = server.client.as_ref()?;
        let version = doc.buffer.version();
        let dirty = doc.is_dirty();
        let rope = doc.buffer.rope().clone();
        let Some(o) = server.open.get_mut(&path) else {
            let id = servers::language_id(doc.language);
            let text = rope.clone();
            let at = path.clone();
            client.notify_with("textDocument/didOpen", move || {
                proto::did_open(&at, id, 1, text.text())
            });
            server.open.insert(
                path,
                Opened {
                    version: 1,
                    buffer: version,
                    dirty,
                    text: rope,
                    sent: std::time::Instant::now(),
                },
            );
            return None;
        };
        if o.buffer != version {
            let since = o.sent.elapsed();
            let sync = server.caps.sync;
            if !now && client.backlog() > MAX_BACKLOG {
                // The server does not read: the changes go together later.
                return Some(std::time::Duration::from_millis(50));
            }
            if !now && sync == Sync::Full && since < FULL_SYNC_EVERY {
                return Some(FULL_SYNC_EVERY - since);
            }
            o.version += 1;
            let number = o.version;
            match sync {
                Sync::None => {}
                Sync::Full => {
                    let text = rope.clone();
                    let at = path.clone();
                    client.notify_with("textDocument/didChange", move || {
                        proto::did_change(&at, number, text.text())
                    });
                }
                Sync::Incremental => {
                    let (range, from, to) = changed_range(&o.text, &rope, server.caps.encoding);
                    let text = rope.clone();
                    let at = path.clone();
                    client.notify_with("textDocument/didChange", move || {
                        proto::did_change_range(&at, number, range, &text.slice(from, to))
                    });
                }
            }
            o.buffer = version;
            o.text = rope;
            o.sent = std::time::Instant::now();
        }
        if o.dirty && !dirty {
            // Saved: some servers check the project only then.
            client.notify("textDocument/didSave", proto::document(&path));
        }
        o.dirty = dirty;
        None
    }

    /// Sends now the changes put off of the documents of a server: what it
    /// is asked must be about the text as it is.
    fn lsp_flush(&mut self, s: usize) {
        let docs: Vec<usize> = (0..self.docs.len())
            .filter(|&i| {
                self.docs[i]
                    .path
                    .as_ref()
                    .is_some_and(|p| self.language.lsp.by_path.get(p) == Some(&s))
            })
            .collect();
        for i in docs {
            self.lsp_sync(i, s, true);
        }
    }

    /// Each frame: servers for the open files, their texts, their answers.
    pub(crate) fn lsp_tick(&mut self, ctx: &egui::Context) {
        self.lsp_watch_install(ctx);
        // Back in the window: a server may have been installed outside.
        let focused = ctx.input(|i| i.focused);
        if focused && !self.language.lsp.was_focused {
            let chosen = &self.language.lsp.chosen;
            self.language
                .lsp
                .found
                .retain(|language, s| s.is_some() || chosen.contains(language));
            self.language.lsp.offers.clear();
            self.language.lsp.told.clear();
        }
        self.language.lsp.was_focused = focused;
        let mut wait: Option<std::time::Duration> = None;
        for i in 0..self.docs.len() {
            if let Some(s) = self.lsp_server_for(i)
                && let Some(w) = self.lsp_sync(i, s, false)
            {
                wait = Some(wait.map_or(w, |v| v.min(w)));
            }
        }
        if let Some(w) = wait {
            ctx.request_repaint_after(w);
        }
        // Files closed.
        let open: HashSet<PathBuf> = self.docs.iter().filter_map(|d| d.path.clone()).collect();
        for server in &mut self.language.lsp.servers {
            let gone: Vec<PathBuf> = server
                .open
                .keys()
                .filter(|p| !open.contains(*p))
                .cloned()
                .collect();
            for p in gone {
                if let Some(c) = &server.client {
                    c.notify("textDocument/didClose", proto::document(&p));
                }
                server.open.remove(&p);
            }
        }
        self.language.lsp.by_path.retain(|p, _| open.contains(p));
        for s in 0..self.language.lsp.servers.len() {
            let messages = match &mut self.language.lsp.servers[s].client {
                Some(c) => c.poll(),
                None => continue,
            };
            for m in messages {
                self.lsp_handle(s, m, ctx);
            }
        }
        if self
            .language
            .lsp
            .servers
            .iter()
            .any(|s| !s.progress.is_empty())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        // A request that runs out of time is answered with an error then.
        let deadline = self
            .language
            .lsp
            .servers
            .iter()
            .filter_map(|s| s.client.as_ref()?.next_deadline())
            .min();
        if let Some(d) = deadline {
            ctx.request_repaint_after(d.saturating_duration_since(std::time::Instant::now()));
        }
        // A server that does not answer does not keep the file from moving.
        if let Some(r) = &self.language.lsp.file_rename {
            if r.since.elapsed() >= WILL_RENAME_WAIT {
                self.lsp_finish_file_rename();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    fn lsp_handle(&mut self, s: usize, message: Incoming, ctx: &egui::Context) {
        match message {
            Incoming::Response { id, result } => {
                let server = &mut self.language.lsp.servers[s];
                if id == server.init {
                    match result {
                        Ok(v) => {
                            server.caps = proto::capabilities(&v);
                            server.state = ServerState::Ready;
                            self.language.lsp.ready += 1;
                            if let Some(c) = &server.client {
                                c.notify("initialized", json!({}));
                            }
                            tracing::info!("{} is ready", server.spec.name);
                        }
                        // No answer: the server is stuck, as if it had stopped.
                        Err(e) if e.starts_with(vyron_lsp::TIMED_OUT) => {
                            self.lsp_server_down(s, e, ctx);
                        }
                        Err(e) => server.state = ServerState::Failed(e),
                    }
                    ctx.request_repaint();
                    return;
                }
                if let Some(p) = self.language.lsp.pending.remove(&(s, id)) {
                    if matches!(p, Pending::Agent) {
                        self.lsp_agent_answered(s, id, result.ok());
                        return;
                    }
                    if matches!(p, Pending::Completion { .. })
                        && self.language.lsp.last_completion != Some((s, id))
                    {
                        return;
                    }
                    match result {
                        Ok(v) => self.lsp_answer(s, p, v, ctx),
                        Err(e) => {
                            tracing::debug!("{}: {e}", self.language.lsp.servers[s].spec.name);
                            // Formatting failed: the save goes on all the same.
                            match p {
                                Pending::FormatThenSave { doc, .. } => self.lsp_save_formatted(doc),
                                Pending::WillRename => self.lsp_will_rename_answered(None),
                                Pending::ProjectSymbols { query } => {
                                    if let Some(p) = &mut self.language.lsp.project_symbols {
                                        p.list.clear();
                                        p.answered = Some(query);
                                        p.asked = None;
                                    }
                                }
                                Pending::Inlay { doc, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                                        d.view.inlay.waiting = false;
                                    }
                                }
                                Pending::Semantic { doc, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                                        d.view.semantic.waiting = false;
                                    }
                                }
                                Pending::Lens { doc, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                                        d.view.lens.waiting = false;
                                    }
                                }
                                // Asked again a little later, not left
                                // without a title.
                                Pending::LensResolve { doc, version, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc)
                                        && d.view.lens.version == Some(version)
                                    {
                                        d.view.lens.resolve_failed();
                                    }
                                }
                                // The words spelled the same stay shown.
                                Pending::Marks { doc, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                                        d.view.symbol_marks.waiting = false;
                                    }
                                }
                                // Asked again at the next pause.
                                Pending::Outline { doc, .. } => {
                                    if let Some(o) = &mut self.language.lsp.outline
                                        && o.doc == doc
                                    {
                                        o.pending = false;
                                    }
                                }
                                // The palette stops waiting: nothing to offer.
                                Pending::Actions { doc } => {
                                    if let Some(actions) = &mut self.language.lsp.actions
                                        && actions.doc == doc
                                    {
                                        actions.list = Some(Vec::new());
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            Incoming::Notification { method, params } => match method.as_str() {
                "textDocument/publishDiagnostics" => {
                    if let Some((path, list)) = proto::diagnostics(&params) {
                        let path = std::fs::canonicalize(&path).unwrap_or(path);
                        self.language.lsp.generation += 1;
                        self.language
                            .lsp
                            .changed
                            .insert(path.clone(), self.language.lsp.generation);
                        if list.is_empty() {
                            self.language.lsp.diagnostics.remove(&path);
                        } else {
                            self.language.lsp.diagnostics.insert(path, list);
                        }
                    }
                }
                "$/progress" => {
                    if let Some(p) = proto::progress(&params) {
                        let server = &mut self.language.lsp.servers[s];
                        if p.done {
                            server.progress.remove(&p.token);
                        } else {
                            let entry = server.progress.entry(p.token.clone()).or_insert(p.clone());
                            if p.title.is_some() {
                                entry.title = p.title;
                            }
                            entry.message = p.message.or(entry.message.take());
                            entry.percentage = p.percentage.or(entry.percentage);
                        }
                    }
                }
                "window/showMessage" => {
                    let text = params["message"].as_str().unwrap_or_default();
                    let level = match params["type"].as_u64() {
                        Some(1) => Level::Error,
                        Some(2) => Level::Warn,
                        _ => Level::Info,
                    };
                    let name = self.language.lsp.servers[s].spec.name;
                    self.say(level, format!("{name} : {text}"));
                }
                "window/logMessage" => {
                    tracing::debug!(
                        "{}: {}",
                        self.language.lsp.servers[s].spec.name,
                        params["message"].as_str().unwrap_or_default()
                    );
                }
                _ => {}
            },
            Incoming::Request { id, method, params } => {
                let answer = match method.as_str() {
                    "workspace/configuration" => {
                        let n = params["items"].as_array().map_or(0, Vec::len);
                        Some(Value::Array(vec![Value::Null; n]))
                    }
                    "client/registerCapability"
                    | "client/unregisterCapability"
                    | "window/workDoneProgress/create"
                    | "window/showMessageRequest"
                    | "workspace/diagnostic/refresh" => Some(Value::Null),
                    // The server knows more now (it has read the project):
                    // asked again.
                    "workspace/semanticTokens/refresh" => {
                        for d in &mut self.docs {
                            d.view.semantic.refresh = true;
                        }
                        Some(Value::Null)
                    }
                    "workspace/codeLens/refresh" => {
                        for d in &mut self.docs {
                            d.view.lens.refresh = true;
                        }
                        Some(Value::Null)
                    }
                    "workspace/inlayHint/refresh" => {
                        for d in &mut self.docs {
                            d.view.inlay.refresh = true;
                        }
                        Some(Value::Null)
                    }
                    "workspace/workspaceFolders" => {
                        let root = &self.language.lsp.servers[s].root;
                        Some(
                            json!([{ "uri": proto::uri(root), "name": root.file_name().map(|n| n.to_string_lossy().into_owned()) }]),
                        )
                    }
                    "workspace/applyEdit" => {
                        let enc = self.language.lsp.servers[s].encoding();
                        let edits = proto::workspace_edit(&params["edit"]);
                        self.lsp_apply_workspace(&edits, enc);
                        Some(json!({ "applied": true }))
                    }
                    _ => None,
                };
                if let Some(c) = &self.language.lsp.servers[s].client {
                    match answer {
                        Some(v) => c.respond(id, v),
                        None => c.respond_error(id, -32601, "not supported by VYRON"),
                    }
                }
            }
            Incoming::Closed(last) => {
                // The line that says what went wrong, rather than the end of a trace.
                let why = last
                    .lines()
                    .find(|l| l.trim_start().to_lowercase().starts_with("error"))
                    .or_else(|| last.lines().rfind(|l| !l.trim().is_empty()))
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                self.lsp_server_down(s, why, ctx);
            }
        }
    }

    /// A server stopped, or stopped answering: its problems go, and it
    /// starts again, at most [`RESTARTS`] times in [`RESTARTS_WITHIN`].
    fn lsp_server_down(&mut self, s: usize, why: String, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        let locale = locale(self);
        let waker = self.waker_after();
        let server = &mut self.language.lsp.servers[s];
        let name = server.spec.name;
        tracing::warn!("{name} stopped: {why}");
        server.client = None;
        server.progress.clear();
        server.open.clear();
        server.caps = Capabilities::default();
        // Its problems are not true any more.
        let files: Vec<PathBuf> = self
            .language
            .lsp
            .by_path
            .iter()
            .filter(|(_, at)| **at == s)
            .map(|(p, _)| p.clone())
            .collect();
        for path in files {
            if self.language.lsp.diagnostics.remove(&path).is_some() {
                self.language.lsp.generation += 1;
                self.language
                    .lsp
                    .changed
                    .insert(path, self.language.lsp.generation);
            }
        }
        let server = &mut self.language.lsp.servers[s];
        server
            .restarts
            .retain(|t| now.duration_since(*t) < RESTARTS_WITHIN);
        let shown = if why.is_empty() { "—" } else { why.as_str() };
        let t = self.config.settings.locale().strings();
        if let Some(missing) = servers::missing_component(server.spec.program, &why) {
            // Started again, it would only say the same.
            let text = fill(t.lsp_missing_component, &[&name, &missing.version()]);
            server.state = ServerState::Failed(why);
            self.say(Level::Warn, text);
        } else if server.restarts.len() >= RESTARTS {
            let text = fill(t.lsp_stopped_given_up, &[&name, &shown, &RESTARTS]);
            server.state = ServerState::Failed(why);
            self.say(Level::Error, text);
        } else {
            server.restarts.push(now);
            let n = server.restarts.len();
            let root = server.root.clone();
            match Client::start(&server.program, server.spec.args, &root, waker) {
                Ok(mut client) => {
                    server.init = client.request("initialize", proto::initialize(&root, locale));
                    server.client = Some(client);
                    server.state = ServerState::Starting;
                }
                Err(e) => server.state = ServerState::Failed(e.to_string()),
            }
            let text = fill(t.lsp_stopped_restarting, &[&name, &shown, &n, &RESTARTS]);
            self.say(Level::Warn, text);
        }
        ctx.request_repaint();
    }

    /// Uses `program` as the language server of `language`, for the tests.
    #[doc(hidden)]
    pub fn use_language_server(&mut self, language: Language, program: PathBuf) {
        let spec = servers::for_language(language).first();
        self.language
            .lsp
            .found
            .insert(language, spec.map(|s| (s, program)));
        self.language.lsp.chosen.insert(language);
    }

    /// Uses no language server for `language`, whatever is installed, for
    /// the tests: what a server on the computer says (or how it fails) does
    /// not come into them.
    #[doc(hidden)]
    pub fn use_no_language_server(&mut self, language: Language) {
        self.language.lsp.found.insert(language, None);
        self.language.lsp.chosen.insert(language);
    }

    fn lsp_answer(&mut self, s: usize, pending: Pending, v: Value, ctx: &egui::Context) {
        let t = self.strings();
        let enc = self.language.lsp.servers[s].encoding();
        match pending {
            Pending::Completion { doc, start } => {
                let Some(index) = self.active.filter(|&i| self.docs[i].id == doc) else {
                    return;
                };
                let incomplete = v.get("isIncomplete").and_then(Value::as_bool) == Some(true);
                let items = proto::completions(&v);
                let d = &self.docs[index];
                let caret = d.buffer.selection().head;
                if caret < start {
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
                let found = proto::locations(&v);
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
            }
            Pending::OrganizeImports => {
                let actions = proto::code_actions(&v);
                let action = actions
                    .iter()
                    .find(|a| a.kind.starts_with("source.organizeImports"))
                    .or(actions.first())
                    .cloned();
                match action {
                    Some(a) => self.lsp_do_action(s, a, true),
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
                let found = proto::call_list(&v, incoming);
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
                let found = proto::type_list(&v);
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
            Pending::References { name } => {
                let found = proto::locations(&v);
                if found.is_empty() {
                    self.say(Level::Info, t.lsp_no_references.to_owned());
                } else {
                    let title = fill(t.lsp_references_of, &[&name, &found.len()]);
                    self.lsp_show_places(title, &found, enc);
                }
            }
            Pending::WillRename => {
                let edits = proto::workspace_edit(&v);
                self.lsp_will_rename_answered(Some((enc, edits)));
            }
            // Answered before: it goes back to the agent.
            Pending::Agent => {}
            Pending::Rename => {
                let edits = proto::workspace_edit(&v);
                if edits.is_empty() {
                    self.say(Level::Info, t.lsp_rename_nothing.to_owned());
                    return;
                }
                let (changes, files) = self.lsp_apply_workspace(&edits, enc);
                let text = if files == 1 {
                    fill(t.lsp_renamed_one, &[&changes])
                } else {
                    fill(t.lsp_renamed, &[&changes, &files])
                };
                self.say(Level::Info, text);
            }
            Pending::Format { doc, version } => {
                let edits = proto::text_edits(&v);
                if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc)
                    && d.buffer.version() == version
                {
                    if edits.is_empty() {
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
            Pending::Resolve => {
                if let Some(action) = proto::code_actions(&v).into_iter().next() {
                    self.lsp_do_action(s, action, false);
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
                let list = proto::inlay_hint_list(&v)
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
            Pending::Lens { doc, version } => {
                let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) else {
                    return;
                };
                if d.buffer.version() != version {
                    d.view.lens.waiting = false;
                    return;
                }
                let lines = d.buffer.rope().len_lines();
                let list = proto::code_lenses(&v)
                    .into_iter()
                    .filter(|l| l.range.start.line < lines)
                    .collect();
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
                for tok in proto::semantic_tokens(&v, &legend) {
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
            Pending::Marks {
                doc,
                version,
                caret,
                enc,
            } => {
                let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) else {
                    return;
                };
                if d.buffer.version() != version {
                    d.view.symbol_marks.waiting = false;
                    return;
                }
                let rope = d.buffer.rope();
                let lines = rope.len_lines();
                let list = proto::document_highlights(&v)
                    .into_iter()
                    .filter(|h| {
                        h.range.start.line == h.range.end.line && h.range.start.line < lines
                    })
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
            Pending::Outline { doc, version } => {
                if let Some(o) = &mut self.language.lsp.outline
                    && o.doc == doc
                    && o.version == version
                {
                    o.list = Some(Arc::new(proto::symbols(&v)));
                    o.pending = false;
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

    /// Before `from` is renamed `to`: asks the servers that care what
    /// refers to it (imports, `mod`), to change it with the name. False
    /// when none does: rename at once.
    pub(crate) fn lsp_will_rename(&mut self, from: &Path, to: &Path) -> bool {
        if self.language.lsp.file_rename.is_some() {
            return false;
        }
        let folder = from.is_dir();
        let asked: Vec<usize> = (0..self.language.lsp.servers.len())
            .filter(|&s| {
                let server = &self.language.lsp.servers[s];
                matches!(server.state, ServerState::Ready)
                    && server.client.is_some()
                    && proto::filters_match(&server.caps.will_rename, from, folder)
            })
            .collect();
        if asked.is_empty() {
            return false;
        }
        let params = proto::rename_files(&[(from.to_path_buf(), to.to_path_buf())]);
        for &s in &asked {
            self.lsp_request(
                s,
                "workspace/willRenameFiles",
                params.clone(),
                Pending::WillRename,
            );
        }
        self.language.lsp.file_rename = Some(FileRename {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            waiting: asked.len(),
            edits: Vec::new(),
            since: std::time::Instant::now(),
        });
        let t = self.strings();
        self.say(Level::Info, t.lsp_file_rename_asking.to_owned());
        true
    }

    fn lsp_will_rename_answered(&mut self, edits: Option<(Encoding, WorkspaceEdits)>) {
        let Some(r) = &mut self.language.lsp.file_rename else {
            return;
        };
        r.edits.extend(edits);
        r.waiting = r.waiting.saturating_sub(1);
        if r.waiting == 0 {
            self.lsp_finish_file_rename();
        }
    }

    /// The servers answered (or took too long): what refers to the file
    /// changes, then the file is renamed.
    fn lsp_finish_file_rename(&mut self) {
        let Some(r) = self.language.lsp.file_rename.take() else {
            return;
        };
        // Answers coming later are too late.
        self.language
            .lsp
            .pending
            .retain(|_, p| !matches!(p, Pending::WillRename));
        let mut changes = 0;
        let mut files = 0;
        for (enc, edits) in &r.edits {
            let (c, f) = self.lsp_apply_workspace(edits, *enc);
            changes += c;
            files += f;
        }
        if self.rename_path(&r.from, &r.to) && changes > 0 {
            let t = self.strings();
            let name =
                r.to.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let text = if files == 1 {
                fill(t.lsp_file_renamed_one, &[&name, &changes])
            } else {
                fill(t.lsp_file_renamed, &[&name, &changes, &files])
            };
            self.say(Level::Info, text);
        }
    }

    /// `from` was renamed `to`: the servers that care hear of it.
    pub(crate) fn lsp_did_rename(&mut self, from: &Path, to: &Path) {
        let folder = to.is_dir();
        let params = proto::rename_files(&[(from.to_path_buf(), to.to_path_buf())]);
        for server in &self.language.lsp.servers {
            if matches!(server.state, ServerState::Ready)
                && proto::filters_match(&server.caps.did_rename, to, folder)
                && let Some(c) = &server.client
            {
                c.notify("workspace/didRenameFiles", params.clone());
            }
        }
    }

    /// Applies a `WorkspaceEdit`: in the open documents, or in the files.
    /// Returns how many changes, in how many files.
    fn lsp_apply_workspace(
        &mut self,
        edits: &[(PathBuf, Vec<TextEdit>)],
        enc: Encoding,
    ) -> (usize, usize) {
        let mut changes = 0;
        let mut files = 0;
        for (path, list) in edits {
            if list.is_empty() {
                continue;
            }
            let path = std::fs::canonicalize(path).unwrap_or(path.clone());
            files += 1;
            changes += list.len();
            if let Some(doc) = self.docs.iter_mut().find(|d| d.is_file(&path)) {
                let e = doc_edits(doc, list, enc);
                doc.buffer.apply_edits(&e);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let new = apply_to_text(&text, list, enc);
                if let Err(e) = std::fs::write(&path, new) {
                    self.say(Level::Error, format!("{}: {e}", path.display()));
                }
            }
        }
        (changes, files)
    }

    fn lsp_open_location(&mut self, path: &Path, p: Position, enc: Encoding) {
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
    fn lsp_show_named_places(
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
        self.language.lsp.places = Some(Places { title, items });
    }

    /// The server of the active document, ready, with its encoding. Says
    /// why when there is none. The text is not sent here but by
    /// [`Self::lsp_request`], before a request: asked about after each key
    /// (completion, outline), a server that has nothing to say would get
    /// the whole text each time.
    /// Whether a server of the document is starting: what it could not
    /// answer is worth asking again soon. With no server on its way, VYRON
    /// is not woken up for it: the next frame that comes asks again.
    pub(crate) fn lsp_server_starting(&mut self, index: usize) -> bool {
        self.lsp_server_for(index)
            .is_some_and(|s| self.language.lsp.servers[s].state == ServerState::Starting)
    }

    fn lsp_active(&mut self, tell: bool) -> Option<(usize, usize)> {
        let index = self.active?;
        let Some(s) = self.lsp_server_for(index) else {
            if tell {
                let language = self.docs[index].language;
                if servers::for_language(language).is_empty() {
                    let t = self.strings();
                    self.say(Level::Info, fill(t.lsp_unsupported, &[&language.name()]));
                } else {
                    self.language.lsp.help = Some(language);
                }
            }
            return None;
        };
        match &self.language.lsp.servers[s].state {
            ServerState::Ready => Some((index, s)),
            ServerState::Starting => {
                if tell {
                    let t = self.strings();
                    let name = self.language.lsp.servers[s].spec.name;
                    self.say(Level::Info, fill(t.lsp_starting, &[&name]));
                }
                None
            }
            ServerState::Failed(_) => {
                if tell {
                    self.language.lsp.help = Some(self.docs[index].language);
                }
                None
            }
        }
    }

    fn lsp_request(
        &mut self,
        s: usize,
        method: &str,
        params: Value,
        pending: Pending,
    ) -> Option<i64> {
        self.lsp_flush(s);
        let mut asked = None;
        if let Some(c) = &mut self.language.lsp.servers[s].client {
            let id = c.request(method, params);
            if matches!(pending, Pending::Completion { .. }) {
                if let Some((old_s, old)) = self.language.lsp.last_completion
                    && old_s == s
                    && self.language.lsp.pending.remove(&(s, old)).is_some()
                {
                    c.cancel(old);
                }
                self.language.lsp.last_completion = Some((s, id));
            }
            self.language.lsp.pending.insert((s, id), pending);
            asked = Some(id);
        }
        asked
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
    fn lsp_agent_answered(&mut self, s: usize, id: i64, answer: Option<Value>) {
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
        let pending = Pending::Completion { doc: doc.id, start };
        self.lsp_request(s, "textDocument/completion", params, pending);
    }

    /// Offers the words of the open files that start like the one at the
    /// caret (two letters typed at least, one when asked); whether there
    /// were some.
    fn words_complete(&mut self, asked: bool) -> bool {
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
        let items = found
            .into_iter()
            .enumerate()
            .map(|(rank, (is_dir, n, len))| {
                let text = if is_dir { format!("{n}/") } else { n.clone() };
                proto::Completion {
                    label: text.clone(),
                    kind: if is_dir { 19 } else { 17 },
                    detail: (!is_dir).then(|| crate::image_view::size(len)),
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
        });
        self.lsp_filter();
        true
    }

    /// Filters and orders the list for the word typed so far.
    fn lsp_filter(&mut self) {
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
    fn lsp_accept(&mut self) {
        let Some(menu) = self.language.lsp.menu.take() else {
            return;
        };
        let Some(&i) = menu.shown.get(menu.selected) else {
            return;
        };
        let item = menu.items[i].clone();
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
        let (start, end) = match &item.edit {
            Some(e) => {
                let a = from_lsp(doc, e.range.start, enc);
                let b = from_lsp(doc, e.range.end, enc);
                (a.min(caret), b.max(caret))
            }
            None => (menu.start.min(caret), caret),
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
        if !item.more.is_empty() {
            let more = doc_edits(doc, &item.more, enc);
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

    /// Opens the field of the new name of the symbol at the caret.
    pub(crate) fn lsp_start_rename(&mut self) {
        // A title of Markdown, without a server: its text, and its links.
        if let Some(text) = self.markdown_title_at_caret() {
            let doc = &self.docs[self.active.unwrap_or_default()];
            self.language.lsp.rename = Some(RenameBox {
                doc: doc.id,
                at: doc.buffer.selection().head,
                text,
                pos: self.language.caret_anchor,
                focus: true,
            });
            return;
        }
        let Some((index, _)) = self.lsp_active(true) else {
            return;
        };
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let word = word_around(doc, at);
        if word.is_empty() {
            return;
        }
        let text = doc.buffer.rope().slice(word.start, word.end);
        self.language.lsp.rename = Some(RenameBox {
            doc: doc.id,
            at,
            text,
            pos: self.language.caret_anchor,
            focus: true,
        });
    }

    fn lsp_finish_rename(&mut self, name: String, doc_id: u64, at: usize) {
        if self.markdown_rename_title(&name, doc_id, at) {
            return;
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        let doc = &self.docs[index];
        if doc.id != doc_id || name.trim().is_empty() {
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::rename(&path, to_lsp(doc, at, enc), name.trim());
        self.lsp_request(s, "textDocument/rename", params, Pending::Rename);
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
    pub(crate) fn lsp_lens_run(&mut self, doc: u64, at: usize) {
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
        let t = self.strings();
        let title = command.title.trim().to_owned();
        if let Some((folder, words)) = proto::cargo_runnable(&command.arguments) {
            let label = command
                .arguments
                .first()
                .and_then(|a| a["label"].as_str())
                .map_or_else(|| title.clone(), str::to_owned);
            let folder = folder
                .filter(|f| Some(f.as_path()) != self.explorer.tree.as_ref().map(|t| t.root()));
            self.lens_start(label, crate::lens::shell_line(folder.as_deref(), &words));
            return;
        }
        if let Some(words) = proto::rythme_runnable(&command.command, &command.arguments) {
            let root = self.explorer.tree.as_ref().map(|t| t.root());
            // The folders its installer uses may not be in the `PATH` of
            // the terminal.
            let hidden = |program: &str| match vyron_core::process::find(program) {
                Some(_) => None,
                None => vyron_core::process::which(program),
            };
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
    fn lens_start(&mut self, label: String, line: String) {
        let dirty: Vec<usize> = (0..self.docs.len())
            .filter(|i| self.docs[*i].is_dirty() && self.docs[*i].path.is_some())
            .collect();
        self.language.lsp.lens_run = Some((label, line));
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
        if let Some((label, line)) = self.language.lsp.lens_run.take() {
            self.terminal_task(label, line);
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

    /// Puts the caret on a symbol of the list.
    /// Lists in the palette what the server offers to do at the caret, or
    /// for the selection: the fixes of the problems there first.
    pub(crate) fn lsp_code_actions(&mut self) {
        use crate::palette::Mode;
        if self
            .app
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Actions)
        {
            self.app.palette = None;
            return;
        }
        // A broken link of Markdown without a server: its own fixes.
        if self.markdown_link_actions() {
            return;
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.code_actions {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_act, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let id = doc.id;
        let path = doc.path.clone().unwrap_or_default();
        let r = doc.buffer.selection().range();
        let range = proto::Range {
            start: to_lsp(doc, r.start, enc),
            end: to_lsp(doc, r.end, enc),
        };
        // The problems on the lines of the selection.
        let problems: Vec<Value> = self
            .language
            .lsp
            .diagnostics
            .get(&path)
            .into_iter()
            .flatten()
            .filter(|d| {
                d.range.start.line <= range.end.line && d.range.end.line >= range.start.line
            })
            .map(|d| d.raw.clone())
            .collect();
        let params = proto::code_action(&path, range, &problems);
        self.language.lsp.actions = Some(Actions {
            doc: id,
            server: s,
            list: None,
        });
        self.lsp_request(
            s,
            "textDocument/codeAction",
            params,
            Pending::Actions { doc: id },
        );
        self.open_palette(Mode::Actions);
    }

    /// Does an action of the list: its changes, then its command.
    pub(crate) fn lsp_run_action(&mut self, i: usize) {
        let Some(actions) = &self.language.lsp.actions else {
            return;
        };
        let s = actions.server;
        if s == crate::markdown_links::LOCAL {
            self.markdown_link_fix(i);
            return;
        }
        let Some(action) = actions.list.as_ref().and_then(|l| l.get(i)).cloned() else {
            return;
        };
        if s < self.language.lsp.servers.len() {
            self.lsp_do_action(s, action, true);
        }
    }

    /// Applies the changes of an action and runs its command; asks the
    /// server for its changes first when they are not there yet.
    fn lsp_do_action(&mut self, s: usize, action: proto::CodeAction, may_resolve: bool) {
        let enc = self.language.lsp.servers[s].encoding();
        if action.edit.is_none() && may_resolve && self.language.lsp.servers[s].caps.resolve_actions
        {
            self.lsp_request(s, "codeAction/resolve", action.raw, Pending::Resolve);
            return;
        }
        if let Some(edit) = &action.edit {
            let edits = proto::workspace_edit(edit);
            self.lsp_apply_workspace(&edits, enc);
            let t = self.strings();
            self.say(Level::Info, fill(t.action_done, &[&action.title]));
        }
        if let Some((command, arguments)) = &action.command {
            let params = proto::execute_command(command, arguments);
            self.lsp_request(s, "workspace/executeCommand", params, Pending::Command);
        }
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

    /// Asks the server of a document to format it before it is saved;
    /// false if it cannot (no server ready, no formatting), and the save
    /// goes on at once.
    pub(crate) fn lsp_format_before_save(&mut self, index: usize) -> bool {
        let Some(s) = self.lsp_server_for(index) else {
            return false;
        };
        self.lsp_sync(index, s, true);
        let server = &self.language.lsp.servers[s];
        if !matches!(server.state, ServerState::Ready) || !server.caps.formatting {
            return false;
        }
        let doc = &self.docs[index];
        let path = doc.path.clone().unwrap_or_default();
        let indent = doc.buffer.indent;
        let params = proto::formatting(&path, indent.tab_size, indent.insert_spaces);
        let (id, version) = (doc.id, doc.buffer.version());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        self.language.lsp.format_saves.insert(id, deadline);
        let pending = Pending::FormatThenSave { doc: id, version };
        self.lsp_request(s, "textDocument/formatting", params, pending);
        true
    }

    /// The formatting before a save came (or failed): the save.
    fn lsp_save_formatted(&mut self, doc: u64) {
        if self.language.lsp.format_saves.remove(&doc).is_some()
            && let Some(i) = self.index_of(doc)
        {
            self.write(i, true);
        }
    }

    /// Saves the documents whose server took too long to format them.
    pub(crate) fn lsp_format_timeouts(&mut self, ctx: &egui::Context) {
        if self.language.lsp.format_saves.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        let late: Vec<u64> = self
            .language
            .lsp
            .format_saves
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        for doc in late {
            tracing::warn!("formatting before saving took too long: saved as it is");
            self.lsp_save_formatted(doc);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    pub(crate) fn lsp_format(&mut self) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.formatting {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_format, &[&name]));
            return;
        }
        let doc = &self.docs[index];
        let path = doc.path.clone().unwrap_or_default();
        let indent = doc.buffer.indent;
        let params = proto::formatting(&path, indent.tab_size, indent.insert_spaces);
        let pending = Pending::Format {
            doc: doc.id,
            version: doc.buffer.version(),
        };
        self.lsp_request(s, "textDocument/formatting", params, pending);
    }

    /// Formats the lines of the selection, or the line of the caret.
    pub(crate) fn lsp_format_selection(&mut self) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.range_formatting {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_format_range, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let rope = doc.buffer.rope();
        let r = doc.buffer.selection().range();
        // Whole lines: from the start of the first to the end of the last.
        let first = rope.char_to_line(r.start);
        let mut last = rope.char_to_line(r.end);
        if last > first && rope.line_to_char(last) == r.end {
            last -= 1;
        }
        let start = rope.line_to_char(first);
        let end = rope.line_to_char(last) + rope.line(last).chars().count();
        let range = proto::Range {
            start: to_lsp(doc, start, enc),
            end: to_lsp(doc, end, enc),
        };
        let path = doc.path.clone().unwrap_or_default();
        let indent = doc.buffer.indent;
        let params = proto::range_formatting(&path, range, indent.tab_size, indent.insert_spaces);
        let pending = Pending::Format {
            doc: doc.id,
            version: doc.buffer.version(),
        };
        self.lsp_request(s, "textDocument/rangeFormatting", params, pending);
    }

    /// Sorts the imports of the document and removes those not used, with
    /// the action of its server.
    pub(crate) fn lsp_organize_imports(&mut self) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.code_actions {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_act, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let rope = doc.buffer.rope();
        let range = proto::Range {
            start: proto::Position::default(),
            end: to_lsp(doc, rope.len_chars(), enc),
        };
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::code_action_only(&path, range, "source.organizeImports");
        self.lsp_request(
            s,
            "textDocument/codeAction",
            params,
            Pending::OrganizeImports,
        );
    }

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

    fn lsp_open_card(&mut self, index: usize, at: usize, pos: Pos2, keyboard: bool) {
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
                let read = crate::image_view::decode(&path, CARD_IMAGE);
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
                    let name = base.and_then(|b| path.strip_prefix(b).ok()).unwrap_or(path);
                    format!("{}:{}", name.display(), followed.line + 1)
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

    /// Goes to the next problem of the active document (or the previous).
    pub(crate) fn lsp_next_problem(&mut self, forward: bool) {
        let Some(index) = self.active else {
            return;
        };
        let doc = &self.docs[index];
        let caret = doc.buffer.selection().head;
        let marks: Vec<usize> = doc
            .view
            .marks
            .iter()
            .filter(|m| m.severity <= Severity::Warning)
            .map(|m| m.range.start)
            .collect();
        if marks.is_empty() {
            let t = self.strings();
            self.say(Level::Info, t.lsp_no_problem_here.to_owned());
            return;
        }
        let target = if forward {
            marks
                .iter()
                .copied()
                .find(|&m| m > caret)
                .unwrap_or(marks[0])
        } else {
            marks
                .iter()
                .copied()
                .rev()
                .find(|&m| m < caret)
                .or_else(|| marks.last().copied())
                .unwrap_or(caret)
        };
        let doc = &mut self.docs[index];
        doc.buffer.set_caret(target, false);
        doc.view.scroll_to_caret = true;
        self.language.lsp.pending_card = true;
    }

    /// Stops the servers; they start again as files need them.
    pub(crate) fn lsp_restart(&mut self) {
        self.language.lsp.servers.clear();
        self.language.lsp.by_path.clear();
        self.language.lsp.pending.clear();
        let chosen = &self.language.lsp.chosen;
        self.language
            .lsp
            .found
            .retain(|language, _| chosen.contains(language));
        self.language.lsp.told.clear();
        self.language.lsp.diagnostics.clear();
        self.language.lsp.changed.clear();
        self.language.lsp.generation += 1;
        self.language.lsp.menu = None;
        self.language.lsp.card = None;
        let t = self.strings();
        self.say(Level::Info, t.lsp_restarted.to_owned());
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

fn over_card_now(wb: &Workbench, ui: &Ui) -> bool {
    wb.language
        .lsp
        .card_rect
        .zip(ui.input(|i| i.pointer.hover_pos()))
        .is_some_and(|(r, p)| r.expand(6.0).contains(p))
}

/// The lists and cards over the editor.
pub(crate) fn draw(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let font_size = wb.settings().appearance.editor_font_size;
    let screen = ctx.content_rect();
    completion_menu(wb, ctx, t, colors, font_size, screen);
    hover_card(wb, ctx, t, colors, font_size, screen);
    signature_card(wb, ctx, colors, font_size);
    peek_card(wb, ctx, t, colors, font_size, screen);
    rename_box(wb, ctx, t, colors);
    places_window(wb, ctx, t, colors);
    install_window(wb, ctx, t, colors);
}

fn completion_menu(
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

fn hover_card(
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

fn signature_card(wb: &mut Workbench, ctx: &egui::Context, colors: &Palette, font_size: f32) {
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

/// The card of Alt+F12: the code of the definition, under the line.
fn peek_card(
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
                    .on_hover_text(peek.path.display().to_string());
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

fn rename_box(wb: &mut Workbench, ctx: &egui::Context, t: &Strings, colors: &Palette) {
    let Some(rb) = &mut wb.language.lsp.rename else {
        return;
    };
    let mut done = None;
    let mut cancel = false;
    egui::Area::new(Id::unique("vyron-rename"))
        .order(egui::Order::Foreground)
        .fixed_pos(rb.pos)
        .show(ctx, |ui| {
            popup_frame(colors).show(ui, |ui| {
                let title = ui.label(
                    RichText::new(t.lsp_rename_title)
                        .size(12.0)
                        .color(colors.text_muted),
                );
                let r = ui
                    .add(
                        egui::TextEdit::singleline(&mut rb.text)
                            .desired_width(260.0)
                            .font(FontId::monospace(13.0)),
                    )
                    .labelled_by(title.id);
                if rb.focus {
                    r.request_focus();
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                        let all = egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(rb.text.chars().count()),
                        );
                        state.cursor.set_char_range(Some(all));
                        state.store(ui.ctx(), r.id);
                    }
                    rb.focus = false;
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = Some((rb.text.clone(), rb.doc, rb.at));
                } else if ui.input(|i| i.key_pressed(Key::Escape)) || r.lost_focus() {
                    cancel = true;
                }
                ui.label(
                    RichText::new(t.lsp_rename_hint)
                        .size(10.5)
                        .color(colors.text_muted),
                );
            });
        });
    if let Some((name, doc, at)) = done {
        wb.language.lsp.rename = None;
        wb.lsp_finish_rename(name, doc, at);
        wb.focus_editor = true;
    } else if cancel {
        wb.language.lsp.rename = None;
        wb.focus_editor = true;
    }
}

fn places_window(wb: &mut Workbench, ctx: &egui::Context, t: &Strings, colors: &Palette) {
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
                    ui.add_space(4.0);
                    ScrollArea::vertical()
                        .max_height(screen.height() * 0.55)
                        .show(ui, |ui| {
                            let mut last: Option<&PathBuf> = None;
                            for (k, (path, line, _, text)) in places.items.iter().enumerate() {
                                if last != Some(path) {
                                    let shown = top
                                        .as_ref()
                                        .and_then(|r| path.strip_prefix(r).ok())
                                        .unwrap_or(path);
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  {}",
                                            icons::NEW_FILE,
                                            shown.display()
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

fn install_window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(language) = wb.language.lsp.help else {
        return;
    };
    let screen = ctx.content_rect();
    let width = 520.0_f32.min(screen.width() - 40.0);
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut run = None;
    let mut retry = false;
    let mut restart = false;
    let server = wb
        .active_document()
        .and_then(|d| d.path.as_ref())
        .and_then(|p| wb.language.lsp.by_path.get(p))
        .and_then(|&s| wb.language.lsp.servers.get(s));
    let state = server.map(|s| {
        (
            s.spec.name,
            s.state.clone(),
            s.caps.server.clone(),
            s.root.clone(),
        )
    });
    let missing = wb.lsp_missing_component().map(|(_, m)| m);
    egui::Area::new(Id::unique("vyron-lsp-help"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(screen.center().x - width / 2.0, screen.top() + 90.0))
        .show(ctx, |ui| {
            popup_frame(colors)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::SPARKLE)
                                .size(18.0)
                                .color(colors.accent),
                        );
                        let title = match &state {
                            Some((name, _, _, _)) => {
                                fill(t.lsp_server_of, &[name, &language.name()])
                            }
                            None => fill(t.lsp_missing_title, &[&language.name()]),
                        };
                        ui.label(RichText::new(title).strong().size(15.0).color(colors.text));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, icons::CLOSE, t.close, 22.0, false, colors).clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t.lsp_what)
                            .size(12.5)
                            .color(colors.text_muted),
                    );
                    ui.add_space(8.0);
                    match &state {
                        Some((_, ServerState::Ready, version, root)) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icons::PASS).color(colors.success));
                                ui.label(
                                    RichText::new(version.clone().unwrap_or_default())
                                        .color(colors.text),
                                );
                            });
                            ui.label(
                                RichText::new(fill(t.lsp_root, &[&root.display()]))
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(t.lsp_keys)
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                        }
                        Some((_, ServerState::Starting, _, _)) => {
                            ui.horizontal(|ui| {
                                crate::spinner::spinner(ui);
                                ui.label(RichText::new(t.lsp_loading).color(colors.text_muted));
                            });
                        }
                        Some((name, ServerState::Failed(_), _, _)) if missing.is_some() => {
                            if let Some(m) = &missing {
                                ui.label(
                                    RichText::new(fill(
                                        t.lsp_missing_component,
                                        &[name, &m.version()],
                                    ))
                                    .color(colors.text),
                                );
                                ui.label(
                                    RichText::new(t.lsp_missing_component_help)
                                        .size(12.0)
                                        .color(colors.text_muted),
                                );
                                ui.label(
                                    RichText::new(&m.command)
                                        .font(FontId::monospace(12.0))
                                        .color(colors.accent),
                                );
                                ui.horizontal(|ui| {
                                    if ui.button(t.lsp_install).clicked() {
                                        run = Some((*name, m.command.clone()));
                                    }
                                    if ui.button(t.lsp_copy).clicked() {
                                        ui.ctx().copy_text(m.command.clone());
                                    }
                                });
                            }
                        }
                        Some((_, ServerState::Failed(why), _, _)) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icons::ERROR).color(colors.error));
                                ui.label(RichText::new(t.lsp_failed).color(colors.text));
                            });
                            if !why.is_empty() {
                                ui.label(
                                    RichText::new(t.plain(why))
                                        .font(FontId::monospace(11.5))
                                        .color(colors.text_muted),
                                );
                            }
                        }
                        None => {
                            for spec in servers::for_language(language) {
                                Frame::new()
                                    .fill(mix(colors.surface_alt, colors.background, 0.5))
                                    .corner_radius(6)
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_width(width - 16.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(spec.name)
                                                    .strong()
                                                    .color(colors.text),
                                            );
                                            ui.hyperlink_to(
                                                RichText::new(t.lsp_page).size(11.5),
                                                spec.install.url,
                                            );
                                        });
                                        match spec.install.command_here() {
                                            Some(cmd) => {
                                                ui.label(
                                                    RichText::new(&cmd)
                                                        .font(FontId::monospace(12.0))
                                                        .color(colors.accent),
                                                );
                                                let tool = servers::tool_of(&cmd);
                                                if vyron_core::process::which(tool).is_none() {
                                                    tool_needed(ui, t, colors, tool);
                                                }
                                                ui.horizontal(|ui| {
                                                    if ui.button(t.lsp_copy).clicked() {
                                                        ui.ctx().copy_text(cmd.clone());
                                                    }
                                                    if ui.button(t.lsp_run_in_terminal).clicked() {
                                                        run = Some((spec.name, cmd.clone()));
                                                    }
                                                });
                                            }
                                            None => {
                                                ui.label(
                                                    RichText::new(t.lsp_see_page)
                                                        .size(12.0)
                                                        .color(colors.text_muted),
                                                );
                                            }
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if state.is_none() {
                            if ui.button(t.lsp_retry).clicked() {
                                retry = true;
                            }
                        } else if ui.button(t.lsp_restart).clicked() {
                            restart = true;
                        }
                    });
                });
        });
    if let Some((name, cmd)) = run {
        wb.lsp_install(language, name, cmd);
    }
    if retry {
        wb.language.lsp.found.remove(&language);
        wb.language.lsp.told.remove(&language);
        wb.language.lsp.help = None;
        if wb.lsp_find(language).is_none() {
            let t = wb.strings();
            wb.say(Level::Warn, fill(t.lsp_still_missing, &[&language.name()]));
        }
    }
    if restart {
        wb.language.lsp.help = None;
        wb.lsp_restart();
    }
    if close {
        wb.language.lsp.help = None;
    }
}

/// The banner over a file whose language has no server on the computer:
/// install it from here, or later. While it installs, it says so.
pub(crate) fn install_banner(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let language = wb.active_document().map(|d| d.language);
    let installing = wb
        .language
        .lsp
        .installing
        .as_ref()
        .filter(|i| Some(i.language) == language)
        .map(|i| i.name);
    let offer = if installing.is_some() {
        None
    } else {
        match wb.lsp_offer() {
            Some(o) => Some(o),
            None => return,
        }
    };
    let (mut install, mut how, mut later) = (None, false, false);
    egui::Frame::new()
        .fill(mix(colors.background, colors.accent, 0.10))
        .inner_margin(Margin::symmetric(16, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(name) = installing {
                ui.horizontal_wrapped(|ui| {
                    crate::spinner::spinner(ui);
                    ui.label(
                        RichText::new(fill(t.lsp_installing, &[&name]))
                            .size(12.5)
                            .color(colors.text),
                    );
                });
                return;
            }
            let Some((language, offer)) = &offer else {
                return;
            };
            // The sentence on its own lines, the actions under it: a long
            // sentence never squeezes them.
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{}  {}",
                        icons::SPARKLE,
                        match &offer.toolchain {
                            Some(version) => {
                                fill(t.lsp_missing_component, &[&offer.spec.name, version])
                            }
                            None => fill(t.lsp_offer, &[&language.name(), &offer.spec.name]),
                        }
                    ))
                    .size(12.5)
                    .color(colors.text),
                )
                .wrap(),
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                match (&offer.command, &offer.missing_tool) {
                    (Some(cmd), None) => {
                        if ui.button(t.lsp_install).on_hover_text(cmd).clicked() {
                            install = Some((*language, offer.spec.name, cmd.clone()));
                        }
                    }
                    (Some(_), Some(tool)) => {
                        tool_needed(ui, t, colors, tool);
                        // Or without the tool: the server's own page.
                        ui.hyperlink_to(
                            RichText::new(t.lsp_page).size(12.0),
                            offer.spec.install.url,
                        );
                    }
                    (None, _) => {
                        ui.hyperlink_to(
                            RichText::new(t.lsp_page).size(12.0),
                            offer.spec.install.url,
                        );
                    }
                }
                if ui.button(t.lsp_how).clicked() {
                    how = true;
                }
                if ui
                    .add(egui::Button::new(t.lsp_later).frame(false))
                    .clicked()
                {
                    later = true;
                }
            });
        });
    if let Some((language, name, cmd)) = install {
        wb.lsp_install(language, name, cmd);
    }
    if let Some(language) = language {
        if how {
            wb.language.lsp.help = Some(language);
        }
        if later {
            wb.language.lsp.later.insert(language);
        }
    }
}

/// The state of the server of the active document, in the status bar.
pub(crate) fn status_item(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let Some(doc) = wb.active_document() else {
        return;
    };
    let language = doc.language;
    if servers::for_language(language).is_empty() || doc.path.is_none() {
        return;
    }
    let server = doc
        .path
        .as_ref()
        .and_then(|p| wb.language.lsp.by_path.get(p))
        .and_then(|&s| wb.language.lsp.servers.get(s));
    let served = server.is_some();
    let small = |s: String, c: Color32| RichText::new(s).size(11.5).color(c);
    let (text, color, hint) = match server {
        None if language == Language::Json => (
            format!("{}  {}", icons::CHECK, t.json_status),
            colors.text_muted,
            t.json_status_help.to_owned(),
        ),
        None => (
            format!(
                "{}  {}",
                icons::WARNING,
                fill(t.lsp_status_missing, &[&language.name()])
            ),
            colors.warning,
            t.lsp_status_missing_help.to_owned(),
        ),
        Some(s) => match &s.state {
            ServerState::Ready => match s.busy() {
                Some(work) => (
                    // The words of the server are its own, in English: they are
                    // for who asks.
                    format!("{}  {} · {}", icons::SYNC, s.spec.name, t.lsp_working),
                    colors.text_muted,
                    format!("{}\n{work}", t.lsp_status_busy),
                ),
                None => (
                    format!("{}  {}", icons::CHECK, s.spec.name),
                    colors.text_muted,
                    t.lsp_status_ready.to_owned(),
                ),
            },
            ServerState::Starting => (
                format!("{}  {}", icons::SYNC, s.spec.name),
                colors.text_muted,
                t.lsp_loading.to_owned(),
            ),
            ServerState::Failed(why) => match servers::missing_component(s.spec.program, why) {
                Some(m) => (
                    format!("{}  {}", icons::WARNING, s.spec.name),
                    colors.warning,
                    fill(t.lsp_missing_component, &[&s.spec.name, &m.version()]),
                ),
                None => (
                    format!("{}  {}", icons::ERROR, s.spec.name),
                    colors.error,
                    t.lsp_failed.to_owned(),
                ),
            },
        },
    };
    let mut text = text;
    if text.chars().count() > 60 {
        text = text.chars().take(59).collect::<String>() + "…";
    }
    // It stops before the right of the bar (as wide as at the last frame),
    // with an ellipsis; the icon alone when there is no more room.
    let right = ui
        .data(|d| d.get_temp::<f32>(crate::view::status_right_id()))
        .unwrap_or(420.0);
    let room = ui.available_width() - right - 24.0;
    if room < 60.0 {
        text = text.split("  ").next().unwrap_or_default().to_owned();
    }
    let r = ui
        .allocate_ui(egui::vec2(room.max(16.0), ui.available_height()), |ui| {
            ui.add(
                egui::Label::new(small(text, color))
                    .truncate()
                    .sense(egui::Sense::click()),
            )
        })
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint);
    if r.clicked() && (served || language != Language::Json) {
        wb.language.lsp.help = Some(language);
    }
}

/// The problems of the files, in the bottom panel.
pub(crate) fn problems_view(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    let top = wb.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
    let mut files: Vec<(&PathBuf, &Vec<Diagnostic>)> = wb.language.lsp.diagnostics.iter().collect();
    files.sort_by_key(|(p, list)| {
        (
            list.iter()
                .map(|d| d.severity)
                .min()
                .unwrap_or(Severity::Hint),
            (*p).clone(),
        )
    });
    let mut go = None;
    let mut fix_it = false;
    let settings_problems = wb.problems().to_vec();
    if files.is_empty() && settings_problems.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(icons::PASS).color(colors.success));
            ui.label(RichText::new(t.no_problems).color(colors.success));
        });
        ui.label(
            RichText::new(t.lsp_problems_help)
                .size(12.0)
                .color(colors.text_muted),
        );
        return;
    }
    ScrollArea::vertical()
        .id_salt("vyron-problems")
        .auto_shrink(false)
        .show(ui, |ui| {
            for p in &settings_problems {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(icons::WARNING).color(colors.warning));
                    ui.label(RichText::new(p).color(colors.text));
                });
            }
            for (path, list) in files {
                let shown = top
                    .as_ref()
                    .and_then(|r| path.strip_prefix(r).ok())
                    .unwrap_or(path);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{}  {}  ({})",
                        icons::NEW_FILE,
                        shown.display(),
                        list.len()
                    ))
                    .size(12.0)
                    .strong()
                    .color(colors.text_muted),
                );
                let mut sorted: Vec<&Diagnostic> = list.iter().collect();
                sorted.sort_by_key(|d| (d.severity, d.range.start));
                for d in sorted {
                    let first = d.message.lines().next().unwrap_or_default();
                    let mut text = format!("{}  {first}", severity_icon(d.severity));
                    if let Some(src) = &d.source {
                        text.push_str(&format!("   {src}"));
                    }
                    let place = format!(
                        "  [{}:{}]",
                        d.range.start.line + 1,
                        d.range.start.character + 1
                    );
                    ui.horizontal(|ui| {
                        // The assistant fixes it: the file opens there first.
                        let fix = crate::chrome::icon_button(
                            ui,
                            icons::SPARKLE,
                            t.command(vyron_core::CommandId::FixWithAssistant),
                            20.0,
                            false,
                            colors,
                        );
                        if fix.clicked() {
                            go = Some((path.clone(), d.range.start));
                            fix_it = true;
                        }
                        let r = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(text + &place)
                                        .size(12.5)
                                        .color(severity_color(d.severity, colors)),
                                )
                                .frame(false),
                            )
                            .on_hover_text(&d.message);
                        if r.clicked() {
                            go = Some((path.clone(), d.range.start));
                        }
                    });
                }
            }
        });
    if let Some((path, p)) = go {
        let enc = wb
            .language
            .lsp
            .by_path
            .get(&path)
            .and_then(|&s| wb.language.lsp.servers.get(s))
            .map(Server::encoding)
            .unwrap_or_default();
        wb.lsp_open_location(&path, p, enc);
        if fix_it {
            wb.fix_with_assistant();
        }
    }
}

/// The bottom panel shows the problems.
pub(crate) fn show_problems(wb: &mut Workbench) {
    wb.layout.bottom = BottomView::Problems;
    if !wb.settings().layout.bottom_panel {
        wb.queue.push(vyron_core::CommandId::ToggleBottomPanel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a lens runs reads the files on the disk: it starts after the
    /// changes of the editor are there, and not at all if they are not.
    #[test]
    fn a_lens_runs_once_the_files_are_saved() {
        let dir = std::env::temp_dir().join(format!("vyron-lens-save-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("sub/a_test.ry");
        std::fs::write(&file, "x = 1\n").unwrap();
        let mut wb = Workbench::new(crate::Options {
            folder: Some(dir.clone()),
            files: vec![file.clone()],
            ..Default::default()
        });
        wb.wait_until_idle();
        let ran = |wb: &Workbench| {
            let tabs = wb.running.terminal.tabs.iter();
            tabs.filter_map(|t| t.task.clone()).collect::<Vec<_>>()
        };
        wb.docs[0].buffer.insert("y = 2\n");
        assert!(wb.docs[0].is_dirty());
        wb.lens_start("first".into(), "echo first".into());
        assert!(ran(&wb).is_empty(), "started before the file was saved");
        wb.wait_until_idle();
        wb.lens_poll();
        assert_eq!(ran(&wb), ["first"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "y = 2\nx = 1\n");
        // Nothing to save: at once.
        wb.lens_start("second".into(), "echo second".into());
        assert_eq!(ran(&wb), ["first", "second"]);
        // The folder is a file now: it can't be saved, so nothing runs.
        std::fs::remove_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub"), "").unwrap();
        wb.docs[0].buffer.insert("z = 3\n");
        wb.lens_start("third".into(), "echo third".into());
        wb.wait_until_idle();
        wb.lens_poll();
        assert_eq!(ran(&wb), ["first", "second"]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
