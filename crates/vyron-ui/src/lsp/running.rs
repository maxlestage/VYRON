//! The servers at work: started, given the files as they change, listened to, restarted.

use super::*;

impl Workbench {
    /// The server of a document, started if needed.
    pub(super) fn lsp_server_for(&mut self, index: usize) -> Option<usize> {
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
        if let Some(s) = self.lsp_that_brought(&path, language) {
            self.language.lsp.by_path.insert(path, s);
            return Some(s);
        }
        let found = match self.lsp_there(&path, language) {
            There::Looking => return None,
            There::Found(spec, place) => Some((spec, spec.program.into(), Some(place))),
            There::None => (self.lsp_find(language)).map(|(spec, program)| (spec, program, None)),
        };
        let Some((spec, program, place)) = found else {
            if self.language.lsp.told.insert(language) {
                let t = self.strings();
                tracing::info!("{}", fill(t.log_no_server, &[&language.name()]));
            }
            return None;
        };
        // A file of a folder refused stays open once it is closed: still
        // no server for it.
        if self.is_held(&path) {
            return None;
        }
        // Its own project, in a folder that groups some.
        let top = self
            .project_of(&path)
            .or_else(|| Some(self.explorer.tree.as_ref()?.root().to_path_buf()));
        let root = servers::root_for(&path, spec, top.as_deref());
        // Nor for a folder that groups projects, when one of them is not
        // trusted: the server would find it by itself.
        if let Some(project) = self.beside(&root) {
            self.tell_beside(&project);
            return None;
        }
        let found = self
            .language
            .lsp
            .servers
            .iter()
            .position(|s| s.spec.program == spec.program && s.root == root);
        let s = match found {
            Some(s) => s,
            None => {
                let t = self.strings();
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
                    place: place.clone(),
                    restarts: Vec::new(),
                };
                match start_in_place(spec, &program, place.as_ref(), &root, self.waker_after()) {
                    Ok(mut client) => {
                        server.init =
                            client.request("initialize", proto::initialize(&root, locale));
                        server.client = Some(client);
                        let said = &[
                            &spec.name as &dyn std::fmt::Display,
                            &vyron_core::paths::readable(&root),
                        ];
                        tracing::info!("{}", fill(t.log_server_started, said));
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
    pub(super) fn lsp_sync(
        &mut self,
        index: usize,
        s: usize,
        now: bool,
    ) -> Option<std::time::Duration> {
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
            let id = servers::document_id(doc.language, &path);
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
    pub(super) fn lsp_flush(&mut self, s: usize) {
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
        self.lsp_follow_rooms();
        self.lsp_watch_install(ctx);
        // Back in the window: a server may have been installed outside.
        let focused = ctx.input(|i| i.focused);
        if focused && !self.language.lsp.was_focused {
            let chosen = &self.language.lsp.chosen;
            self.language
                .lsp
                .found
                .retain(|language, s| s.is_some() || chosen.contains(language));
            self.language.lsp.there.found.retain(|_, s| s.is_some());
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
            if r.waiting == 0 || r.since.elapsed() >= WILL_RENAME_WAIT {
                self.lsp_finish_file_rename();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    pub(super) fn lsp_handle(&mut self, s: usize, message: Incoming, ctx: &egui::Context) {
        match message {
            Incoming::Response { id, result } => {
                let t = self.strings();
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
                            tracing::info!("{}", fill(t.log_server_ready, &[&server.spec.name]));
                            if servers::for_language(Language::Shell)
                                .iter()
                                .any(|spec| spec.name == server.spec.name)
                            {
                                self.say_what_shell_needs();
                            }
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
                        Ok(v) if self.lsp_gave_up(s, &p, &v) => self.lsp_ask_again(&p, ctx),
                        Ok(v) => self.lsp_answer(s, p, v, ctx),
                        Err(e) if e == vyron_lsp::TEXT_CHANGED && p.changes_files() => {
                            self.lsp_ask_again(&p, ctx);
                        }
                        Err(e) => {
                            tracing::debug!("{}: {e}", self.language.lsp.servers[s].spec.name);
                            // Formatting failed: the save goes on all the same.
                            match p {
                                Pending::FormatThenSave { doc, .. } => self.lsp_save_formatted(doc),
                                Pending::WillRename(_) => self.lsp_will_rename_answered(None),
                                Pending::ProjectSymbols { query } => {
                                    if let Some(p) = &mut self.language.lsp.project_symbols {
                                        p.list.clear();
                                        p.answered = Some(query);
                                        p.asked = None;
                                    }
                                }
                                Pending::Inlay { doc, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                                        d.view.inlay.refused();
                                    }
                                }
                                Pending::Semantic { doc, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                                        d.view.semantic.refused();
                                    }
                                }
                                Pending::Lens { doc, .. } => {
                                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc) {
                                        d.view.lens.refused();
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
                                // Asked again a little later: the text may
                                // not change for a long time.
                                Pending::Outline { doc, .. } => {
                                    let early = self.language.lsp.servers[s].busy().is_some();
                                    if let Some(o) = &mut self.language.lsp.outline
                                        && o.doc == doc
                                    {
                                        o.pending = false;
                                        o.early = early;
                                        o.refused += 1;
                                        o.unavailable = o.refused < crate::outline::TRIES;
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
                        let root = self.language.lsp.servers[s].root.clone();
                        Some(proto::configuration(&params, || {
                            let top = self.top_of(&root);
                            vyron_core::python::of_project(&root, &top)
                        }))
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
                            d.view.lens.knows_more();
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
                    // Answered once they are made.
                    "workspace/applyEdit" => {
                        let files = proto::workspace_edit(&params["edit"]);
                        self.lsp_change_for(s, files, id);
                        return;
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
    pub(super) fn lsp_server_down(&mut self, s: usize, why: String, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        let locale = locale(self);
        let waker = self.waker_after();
        let t = self.strings();
        let server = &mut self.language.lsp.servers[s];
        let name = server.spec.name;
        tracing::warn!("{}", fill(t.log_server_stopped, &[&name, &why]));
        server.client = None;
        server.progress.clear();
        server.open.clear();
        server.caps = Capabilities::default();
        self.lsp_forget_actions(Some(s));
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
            let place = server.place.as_ref();
            match start_in_place(server.spec, &server.program, place, &root, waker) {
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

    /// Whether the server of the document is starting, or still at work on
    /// the project: what it says may not be all it will know.
    pub(crate) fn lsp_server_preparing(&mut self, index: usize) -> bool {
        self.lsp_server_for(index).is_some_and(|s| {
            let server = &self.language.lsp.servers[s];
            server.state == ServerState::Starting || server.busy().is_some()
        })
    }

    /// The actions that a server offered, or that any did, go with it: another
    /// one takes its place.
    fn lsp_forget_actions(&mut self, s: Option<usize>) {
        if let Some(actions) = &mut self.language.lsp.actions
            && actions.server != crate::markdown_links::LOCAL
            && s.is_none_or(|s| actions.server == s)
        {
            actions.list = Some(Vec::new());
        }
    }

    /// Stops the servers; they start again as files need them.
    pub(crate) fn lsp_restart(&mut self) {
        self.lsp_stop();
        let t = self.strings();
        self.say(Level::Info, t.lsp_restarted.to_owned());
    }

    /// The same, without a word.
    pub(crate) fn lsp_stop(&mut self) {
        self.lsp_forget_actions(None);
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
    }
}

/// The state of the server of the active document, in the status bar, in
/// `room` at most.
pub(crate) fn status_item(
    wb: &mut Workbench,
    ui: &mut Ui,
    t: &Strings,
    colors: &Palette,
    room: f32,
) {
    let Some(doc) = wb.active_document() else {
        return;
    };
    let language = doc.language;
    // Nor is it said for a file of another computer: none can start.
    let here = |path: &PathBuf| !wb.is_ssh_folder(path);
    if servers::for_language(language).is_empty() || !doc.path.as_ref().is_some_and(here) {
        return;
    }
    let server = doc
        .path
        .as_ref()
        .and_then(|p| wb.language.lsp.by_path.get(p))
        .and_then(|&s| wb.language.lsp.servers.get(s));
    let served = server.is_some();
    // Whether the project runs in a container, and its server too.
    let contained = |p: &PathBuf| wb.running.rooms.of(p).is_some();
    let contained = doc.path.as_ref().is_some_and(contained);
    let place = match server {
        Some(s) if s.place.is_some() => Some(t.lsp_there),
        Some(_) if contained => Some(t.lsp_not_there),
        _ => None,
    };
    // Installed or not, it is not what is missing.
    let held = match &doc.path {
        Some(path) if !served && language != Language::Json => wb.unserved(path),
        _ => None,
    };
    let small = |s: String, c: Color32| RichText::new(s).size(11.5).color(c);
    let (text, color, hint) = match server {
        None if language == Language::Json => (
            format!("{}  {}", icons::CHECK, t.json_status),
            colors.text_muted,
            t.json_status_help.to_owned(),
        ),
        None if held.is_some() => (
            format!("{}  {}", icons::SHIELD, t.lsp_status_held),
            colors.warning,
            held.clone().unwrap_or_default(),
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
    let hint = match place {
        Some(place) => format!("{hint}\n{place}"),
        None => hint,
    };
    let mut text = text;
    if text.chars().count() > 60 {
        text = text.chars().take(59).collect::<String>() + "…";
    }
    // It stops with an ellipsis; the icon alone when there is no more room.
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
    if r.clicked() {
        if let Some(why) = held {
            wb.say(vyron_core::log::Level::Info, why);
        } else if served || language != Language::Json {
            wb.language.lsp.help = Some(language);
        }
    }
}
