//! The HTTP client: the requests of the `.http` and `.rest` files sent
//! from the editor (a pill at the end of each request line, or
//! `Ctrl+Alt+Enter`), their responses in the bottom panel
//! (`vyron_panels::http`).

pub use vyron_editor_view::http::DocHttp;

use crate::look::{Palette, mix};
use crate::modal::chip;
use crate::workbench::{BottomView, Workbench};
use egui::{Color32, ComboBox, FontId, Frame, Margin, RichText, ScrollArea, Ui};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{Language, Strings};
use vyron_filesystem::{DocumentAt, DocumentId};
use vyron_panel::task::{self, Task};
use vyron_panels::http::{self, Context, Ready, Response, System, Unready};
use vyron_platform_core::permission::Why;

/// The most exchanges kept.
const KEPT: usize = 30;

/// A request sent, and its response.
#[derive(Debug, Clone)]
pub struct Exchange {
    /// The file it was written in.
    pub file: Option<PathBuf>,
    /// Its name.
    pub name: Option<String>,
    /// What was sent.
    pub ready: Ready,
    /// The response, or why there is none; None while it is awaited.
    pub result: Option<Result<Response, String>>,
    /// When it was sent.
    pub at: SystemTime,
}

/// What is shown of a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// Its body.
    #[default]
    Body,
    /// Its headers.
    Headers,
    /// The request, as it was sent.
    Request,
}

/// The HTTP client.
#[derive(Default)]
pub struct HttpState {
    /// The requests sent, the last one last.
    pub history: Vec<Exchange>,
    /// The one shown.
    pub shown: usize,
    /// The environment chosen.
    pub env: Option<String>,
    /// The environments of the last file sent from.
    pub envs: Vec<String>,
    /// The folder that names them.
    envs_of: Option<PathBuf>,
    /// The one last chosen in each other folder that names some, until VYRON
    /// is closed.
    chosen: HashMap<PathBuf, String>,
    /// What is shown of the response.
    pub tab: Tab,
    /// The last responses of the named requests, by file.
    pub named: HashMap<Option<PathBuf>, HashMap<String, Response>>,
    /// Why the last request could not be sent, or what is done first.
    pub note: Option<(String, bool)>,
    /// Requests that wait for the response of another: the document as it was
    /// when they were asked for, and the line.
    waiting: Vec<(DocumentAt, usize)>,
    /// A request that takes variables of the system, or a file that is private
    /// or out of the project, shown before it goes.
    pub asking: Option<Asking>,
    /// The variables of the system allowed, each with the host it may go
    /// to, until the project is left.
    allowed: HashSet<(String, String)>,
    /// The files allowed, each with the host it may go to, until the project
    /// is left.
    files: HashSet<(PathBuf, String)>,
    pending: Option<Task<Result<Response, String>>>,
}

/// A request that would send what the person did not agree to yet.
#[derive(Debug, Clone)]
pub struct Asking {
    doc: DocumentId,
    line: usize,
    /// The request, each variable written by its name, and its file not read.
    pub shown: Ready,
    /// The variables not allowed yet for its host.
    pub names: Vec<String>,
    /// The file it sends, not allowed yet for its host, and why it is asked
    /// about. It is asked first, alone: nothing of it is read before.
    pub file: Option<(PathBuf, Why)>,
    /// Where it goes.
    pub host: String,
}

impl HttpState {
    /// A request is on its way.
    pub fn sending(&self) -> bool {
        self.pending.is_some()
    }

    /// The project is left: what the person allowed for its requests is not
    /// allowed for those of another one. The responses stay to be read, with
    /// the environment of their file, and the one awaited comes, with nothing
    /// sent after it.
    pub(crate) fn leave(&mut self) {
        self.allowed.clear();
        self.files.clear();
        self.asking = None;
        self.waiting.clear();
        self.note = None;
    }

    /// The next request goes to one of `envs`, named in the folder `of`: the
    /// one the person chose for it, or else the first.
    fn follow_environment(&mut self, of: Option<&Path>, envs: Vec<String>, root: Option<&Path>) {
        self.envs = envs;
        if self.envs_of.as_deref() != of {
            let before = self.envs_of.take().zip(self.env.take());
            // In a project, the choice goes from a file to another. It never
            // goes to another project: it could be its real server.
            let its = |place: &Path| root.is_some_and(|root| place.starts_with(root));
            let same = |(place, env): &&(PathBuf, String)| {
                its(place) && of.is_some_and(its) && self.envs.contains(env)
            };
            let here = before.as_ref().filter(same).map(|(_, env)| env.clone());
            self.env = here.or_else(|| self.chosen.get(of?).cloned());
            self.chosen.extend(before);
            self.envs_of = of.map(Path::to_path_buf);
        }
        if self.env.as_ref().is_none_or(|e| !self.envs.contains(e)) {
            self.env = self.envs.first().cloned();
        }
    }
}

/// The file a request sends, as the disk names it, and why the person is asked
/// about it, if they are. One on another computer is not looked at: Windows
/// would say there who is asking.
fn to_send(file: &Path, project: Option<&Path>) -> (PathBuf, Option<Why>) {
    use vyron_core::paths::{on_network, real};
    let far = |path: &Path| on_network(&path.to_string_lossy());
    if far(file) && !project.is_some_and(far) {
        let private = vyron_agent::is_private(&file.to_string_lossy());
        let why = crate::rule::asks_on_network(false, private, true);
        return (file.to_path_buf(), why);
    }
    let private = crate::ai_private::is_private(file);
    let file = real(file);
    let outside = !project.is_some_and(|project| file.starts_with(real(project)));
    let why = crate::rule::asks_on_network(false, private, outside);
    (file, why)
}

impl Workbench {
    /// Sends the request at the caret of the document shown.
    pub(crate) fn send_http_at_caret(&mut self) {
        let Some(doc) = self.active_document() else {
            return;
        };
        // Any text could be read as a request: `use std::sync::Arc;` was
        // sent as an address.
        if doc.language != Language::Http {
            let text = self.strings().hc_not_http.to_owned();
            self.say(Level::Warn, text);
            return;
        }
        let line = doc.buffer.rope().char_to_line(doc.buffer.selection().head);
        let id = doc.id;
        self.send_http(id, line);
    }

    /// Sends the request of a document at a line; the one whose response it
    /// uses first, if it was not sent yet.
    pub(crate) fn send_http(&mut self, doc: DocumentId, line: usize) {
        self.http_send(doc, line, None);
    }

    /// As [`Self::send_http`]; `agreed` was shown and allowed: only that one
    /// goes, and not what took its place in the file or the environment.
    fn http_send(&mut self, doc: DocumentId, line: usize, agreed: Option<Asking>) {
        let t = self.strings();
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let Some(d) = self.docs.iter().find(|d| d.id == doc) else {
            return;
        };
        let file = http::parse(&d.buffer.text());
        let (path, at) = (d.path.clone(), d.at());
        self.running.http.note = None;
        self.running.http.asking = None;
        self.layout.bottom = BottomView::Http;
        if !self.config.settings.layout.bottom_panel {
            self.change_settings(|s| s.layout.bottom_panel = true);
        }
        let state = &mut self.running.http;
        let changed = Some((t.ai_edit_changed.to_owned(), true));
        let Some(request) = file.at(line).cloned() else {
            state.note = Some((t.hc_no_request.to_owned(), true));
            return;
        };
        if state.pending.is_some() {
            return;
        }
        let dir = path.as_deref().and_then(|p| p.parent());
        let envs = dir
            .map(|d| http::environments(d, root.as_deref()))
            .unwrap_or_default();
        let names = envs.iter().map(|(n, _)| n.clone()).collect();
        let of = dir.and_then(|d| http::environments_folder(d, root.as_deref()));
        state.follow_environment(of, names, root.as_deref());
        let environment = state
            .env
            .as_ref()
            .and_then(|e| envs.iter().find(|(n, _)| n == e))
            .map(|(_, v)| v);
        let no_responses = HashMap::new();
        let responses = state.named.get(&path).unwrap_or(&no_responses);
        // What it takes with it is shown first, with where it goes: a file can
        // send a secret anywhere.
        let mut hidden = Context {
            variables: &file.variables,
            environment,
            responses,
            dir,
            system: System::Hidden,
            files: false,
        };
        let mut agreed = agreed;
        let body = http::body_file(&request, dir);
        if let (Some(body), Ok(shown)) = (&body, http::resolve(&request, &hidden)) {
            let (body, why) = to_send(body, root.as_deref().or(dir));
            let host = http::host(&shown.url);
            if let Some(yes) = agreed.take_if(|yes| yes.file.is_some()) {
                if yes.shown != shown || yes.file.map(|(path, _)| path) != Some(body.clone()) {
                    state.note = changed;
                    return;
                }
                state.files.insert((body.clone(), yes.host));
            }
            if let Some(why) = why
                && !state.files.contains(&(body.clone(), host.clone()))
            {
                state.waiting.clear();
                state.asking = Some(Asking {
                    doc,
                    line,
                    shown,
                    names: Vec::new(),
                    file: Some((body, why)),
                    host,
                });
                return;
            }
        }
        hidden.files = true;
        let names = match http::resolve(&request, &hidden) {
            Ok(shown) => {
                if let Some(agreed) = agreed {
                    if agreed.shown != shown {
                        state.note = changed;
                        return;
                    }
                    let host = agreed.host;
                    let names = agreed.names.into_iter();
                    state.allowed.extend(names.map(|name| (name, host.clone())));
                }
                let names = http::system_variables(&shown);
                let host = http::host(&shown.url);
                let missing: Vec<String> = names
                    .iter()
                    .filter(|n| !state.allowed.contains(&((*n).clone(), host.clone())))
                    .cloned()
                    .collect();
                if crate::rule::asks_on_network(!missing.is_empty(), false, false).is_some() {
                    state.waiting.clear();
                    state.asking = Some(Asking {
                        doc,
                        line,
                        shown,
                        names: missing,
                        file: None,
                        host,
                    });
                    return;
                }
                names
            }
            Err(_) if agreed.is_some() => {
                state.note = changed;
                return;
            }
            Err(_) => Vec::new(),
        };
        let ctx = Context {
            variables: &file.variables,
            environment,
            responses,
            dir,
            system: System::Only(&names),
            files: true,
        };
        match http::resolve(&request, &ctx) {
            Ok(ready) => {
                let sent = ready.clone();
                state.pending = Some(Task::spawn("vyron-http", &self.repaint, move |_| {
                    http::send(&sent)
                }));
                state.history.push(Exchange {
                    file: path,
                    name: request.handle().map(str::to_owned),
                    ready,
                    result: None,
                    at: SystemTime::now(),
                });
                if state.history.len() > KEPT {
                    state.history.remove(0);
                }
                state.shown = state.history.len() - 1;
            }
            Err(Unready::Needs(name)) => {
                let first = file.named(&name).map(|r| r.line);
                match first {
                    Some(first) if state.waiting.len() < 5 && first != request.line => {
                        state.waiting.push((at, request.line));
                        self.send_http(doc, first);
                        if self.running.http.note.is_none() {
                            self.running.http.note = Some((fill(t.hc_needs, &[&name]), false));
                        }
                    }
                    _ => {
                        state.note =
                            Some((fill(t.hc_unknown, &[&format!("{name}.response")]), true));
                    }
                }
            }
            Err(Unready::Other(what)) => {
                state.waiting.clear();
                state.note = Some((fill(t.hc_unknown, &[&what]), true));
            }
        }
    }

    /// Sends the request shown, with the variables of the system or the file it
    /// takes, now allowed for its host.
    pub(crate) fn http_allow(&mut self) {
        let Some(asking) = self.running.http.asking.take() else {
            return;
        };
        self.http_send(asking.doc, asking.line, Some(asking));
    }

    /// Takes the response, when it came; sends what waited for it.
    pub(crate) fn http_poll(&mut self) {
        let t = self.strings();
        let state = &mut self.running.http;
        let Some(pending) = &mut state.pending else {
            return;
        };
        let Some(ended) = pending.poll() else {
            return;
        };
        state.pending = None;
        let Some(exchange) = state.history.last_mut() else {
            return;
        };
        // A sending that stopped before its end says so, with its address.
        let lost = format!("{} {}", exchange.ready.method, exchange.ready.url);
        let result = task::done_or(ended, &fill(t.task_lost, &[&lost]));
        let ok = result.is_ok();
        if let (Ok(response), Some(name)) = (&result, &exchange.name) {
            state
                .named
                .entry(exchange.file.clone())
                .or_default()
                .insert(name.clone(), response.clone());
        }
        exchange.result = Some(result);
        match state.waiting.pop() {
            Some((at, line)) if ok => match self.still(at) {
                Some(_) => self.send_http(at.id, line),
                // Another request may be at that line now.
                None => {
                    let state = &mut self.running.http;
                    state.waiting.clear();
                    state.note = Some((t.ai_edit_changed.to_owned(), true));
                }
            },
            // Nothing goes after it: why is with its answer.
            Some(_) => {
                state.waiting.clear();
                state.note = None;
            }
            None => {}
        }
    }

    /// Opens the body of the response shown in a new tab.
    fn http_open_body(&mut self) {
        let Some(Some(Ok(response))) = self
            .running
            .http
            .history
            .get(self.running.http.shown)
            .map(|e| e.result.clone())
        else {
            return;
        };
        let text = http::pretty(&response.body)
            .unwrap_or_else(|| String::from_utf8_lossy(&response.body).into_owned());
        let json = response.json().is_some();
        self.new_document();
        if let Some(doc) = self.active_document_mut() {
            doc.buffer.insert(&text);
            doc.buffer.set_caret(0, false);
            if json {
                doc.language = Language::Json;
            }
        }
    }
}

/// The color of a status: green, blue, orange, red.
pub fn status_color(status: u16, colors: &Palette) -> Color32 {
    match status {
        200..=299 => colors.success,
        300..=399 => colors.info,
        400..=499 => colors.warning,
        _ => colors.error,
    }
}

fn mono(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).font(FontId::monospace(12.5)))
            .selectable(true)
            .wrap(),
    );
}

/// The tab of the HTTP client, in the bottom panel.
pub fn view(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    if let Some(asking) = wb.running.http.asking.clone() {
        let root = wb.open_root();
        let mut allow = false;
        let mut cancel = false;
        Frame::new()
            .fill(mix(colors.surface, colors.warning, 0.10))
            .stroke(egui::Stroke::new(
                1.0,
                mix(colors.border, colors.warning, 0.5),
            ))
            .corner_radius(8.0)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (question, send) = match &asking.file {
                    None => {
                        let names = asking.names.join(", ");
                        let question = fill(t.hc_system_ask, &[&names, &asking.host]);
                        (question, t.hc_system_send)
                    }
                    Some((file, why)) => {
                        let file = vyron_core::paths::shown(file, root.as_deref());
                        let text = match why {
                            Why::Outside => t.hc_outside_ask,
                            _ => t.hc_private_ask,
                        };
                        (fill(text, &[&file, &asking.host]), t.hc_file_send)
                    }
                };
                ui.label(RichText::new(question).color(colors.warning));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    chip(ui, &asking.shown.method, colors.accent, colors);
                    mono(ui, &asking.shown.url);
                });
                for (k, v) in &asking.shown.headers {
                    mono(ui, &format!("{k}: {v}"));
                }
                let body = String::from_utf8_lossy(&asking.shown.body);
                if !body.trim().is_empty() {
                    mono(ui, body.trim());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(send).clicked() {
                        allow = true;
                    }
                    if ui.button(t.cancel).clicked() {
                        cancel = true;
                    }
                });
            });
        if allow {
            wb.http_allow();
        } else if cancel {
            wb.running.http.asking = None;
        }
        return;
    }
    let mut open_body = false;
    let mut resend = false;
    let state = &mut wb.running.http;
    if state.sending() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    if let Some((note, error)) = &state.note {
        ui.label(RichText::new(note).color(if *error {
            colors.error
        } else {
            colors.text_muted
        }));
    }
    let Some(exchange) = state.history.get(state.shown).cloned() else {
        if state.note.is_none() {
            ui.label(RichText::new(t.hc_empty).color(colors.text_muted));
        }
        return;
    };
    ui.horizontal(|ui| {
        chip(ui, &exchange.ready.method, colors.accent, colors);
        // A long address leaves its place to what comes after it.
        let most = (ui.available_width() - 220.0).max(80.0);
        ui.scope(|ui| {
            ui.set_max_width(most);
            let url = RichText::new(&exchange.ready.url).font(FontId::monospace(12.5));
            ui.add(egui::Label::new(url).truncate());
        });
        match &exchange.result {
            None => {
                crate::spinner::spinner(ui);
                ui.label(RichText::new(t.hc_sending).color(colors.text_muted));
            }
            Some(Ok(r)) => {
                let color = status_color(r.status, colors);
                chip(ui, &format!("{} {}", r.status, r.reason), color, colors);
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        fill(t.hc_ms, &[&r.elapsed.as_millis()]),
                        t.size(r.body.len() as u64)
                    ))
                    .color(colors.text_muted),
                );
            }
            Some(Err(_)) => {}
        }
    });
    // Why it failed, on lines of its own: it can be long.
    let failed = matches!(exchange.result, Some(Err(_)));
    if let Some(Err(e)) = &exchange.result {
        ui.add(
            egui::Label::new(RichText::new(fill(t.hc_failed, &[&t.plain(e)])).color(colors.error))
                .wrap(),
        );
    }
    // Without a response, only the request can be read.
    let shown = if failed { Tab::Request } else { state.tab };
    // On a second row where there is no room: the panel is often narrow.
    ui.horizontal_wrapped(|ui| {
        let headers = match &exchange.result {
            Some(Ok(r)) => r.headers.len(),
            _ => 0,
        };
        for (tab, label) in [
            (Tab::Body, t.hc_body.to_owned()),
            (Tab::Headers, fill(t.hc_headers, &[&headers])),
            (Tab::Request, t.hc_request.to_owned()),
        ] {
            if failed && tab != Tab::Request {
                continue;
            }
            if ui.selectable_label(shown == tab, label).clicked() {
                state.tab = tab;
            }
        }
        ui.add_space(8.0);
        if let Some(Ok(r)) = &exchange.result
            && !r.body.is_empty()
        {
            if ui
                .small_button(format!("{}  {}", crate::icons::COPY, t.hc_copy_body))
                .clicked()
            {
                ui.ctx()
                    .copy_text(String::from_utf8_lossy(&r.body).into_owned());
            }
            if ui.small_button(t.hc_open).clicked() {
                open_body = true;
            }
        }
        if ui
            .small_button(format!("{}  {}", crate::icons::COPY, t.hc_copy_curl))
            .clicked()
        {
            ui.ctx().copy_text(http::curl(&exchange.ready));
        }
        if ui
            .small_button(format!("{}  {}", crate::icons::REFRESH, t.hc_resend))
            .clicked()
        {
            resend = true;
        }
        if !state.envs.is_empty() {
            let current = state.env.clone().unwrap_or_else(|| t.hc_no_env.to_owned());
            ComboBox::from_id_salt("vyron-http-env")
                .width(90.0)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for env in state.envs.clone() {
                        ui.selectable_value(&mut state.env, Some(env.clone()), env);
                    }
                })
                .response
                .on_hover_text(t.hc_env);
        }
        if state.history.len() > 1 {
            let label = |i: usize, e: &Exchange| {
                let status = match &e.result {
                    Some(Ok(r)) => r.status.to_string(),
                    Some(Err(_)) => "×".into(),
                    None => "…".into(),
                };
                format!("{} · {} {}", i + 1, e.ready.method, status)
            };
            let current = label(state.shown, &exchange);
            ComboBox::from_id_salt("vyron-http-history")
                .width(110.0)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (i, e) in state.history.iter().enumerate().rev() {
                        let text = format!("{}  {}", label(i, e), e.ready.url);
                        ui.selectable_value(&mut state.shown, i, text);
                    }
                })
                .response
                .on_hover_text(t.hc_history);
        }
    });
    ui.add_space(2.0);
    Frame::new()
        .fill(colors.background)
        .corner_radius(6)
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::both()
                .id_salt("vyron-http-response")
                .auto_shrink(false)
                .show(ui, |ui| match shown {
                    Tab::Body => {
                        if let Some(Ok(r)) = &exchange.result {
                            match http::pretty(&r.body) {
                                Some(text) => {
                                    if r.cut {
                                        ui.label(RichText::new(t.hc_cut).color(colors.warning));
                                    }
                                    if r.json().is_some() && text.len() < 256 * 1024 {
                                        let job = crate::markdown::code_job(
                                            &text,
                                            Some(Language::Json),
                                            12.5,
                                            colors,
                                        );
                                        ui.add(egui::Label::new(job).selectable(true));
                                    } else {
                                        mono(ui, &text);
                                    }
                                }
                                None => {
                                    ui.label(
                                        RichText::new(fill(
                                            t.hc_binary,
                                            &[&t.size(r.body.len() as u64)],
                                        ))
                                        .color(colors.text_muted),
                                    );
                                }
                            }
                        }
                    }
                    Tab::Headers => {
                        if let Some(Ok(r)) = &exchange.result {
                            ui.label(
                                RichText::new(format!("{} {} {}", r.version, r.status, r.reason))
                                    .font(FontId::monospace(12.5))
                                    .color(status_color(r.status, colors)),
                            );
                            egui::Grid::new("vyron-http-headers")
                                .num_columns(2)
                                .spacing([16.0, 2.0])
                                .show(ui, |ui| {
                                    for (k, v) in &r.headers {
                                        ui.label(
                                            RichText::new(k)
                                                .font(FontId::monospace(12.5))
                                                .color(mix(colors.text, colors.accent, 0.5)),
                                        );
                                        mono(ui, v);
                                        ui.end_row();
                                    }
                                });
                        }
                    }
                    Tab::Request => {
                        let r = &exchange.ready;
                        let mut text = format!("{} {}\n", r.method, r.url);
                        for (k, v) in &r.headers {
                            text.push_str(&format!("{k}: {v}\n"));
                        }
                        if !r.body.is_empty() {
                            text.push('\n');
                            text.push_str(&String::from_utf8_lossy(&r.body));
                        }
                        mono(ui, &text);
                    }
                });
        });
    if open_body {
        wb.http_open_body();
    }
    if resend {
        let ready = exchange.ready.clone();
        let state = &mut wb.running.http;
        if !state.sending() {
            let sent = ready.clone();
            state.pending = Some(Task::spawn("vyron-http", &wb.repaint, move |_| {
                http::send(&sent)
            }));
            state.history.push(Exchange {
                result: None,
                at: SystemTime::now(),
                ..exchange
            });
            if state.history.len() > KEPT {
                state.history.remove(0);
            }
            state.shown = state.history.len() - 1;
        }
    }
}
