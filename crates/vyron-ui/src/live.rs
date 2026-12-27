//! Live Preview: the project served on this computer, its pages opened in
//! the browser and reloaded as they are written (the server is in
//! `vyron_panels::live`).

use crate::workbench::Workbench;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_editor::TextVersion;
use vyron_filesystem::DocumentId;
use vyron_panels::live::{LiveServer, Online};

/// How long the text rests before the page follows it.
const SETTLE: f64 = 0.3;

/// How many of the files its pages miss are named.
const MOST_NAMED: usize = 12;

/// A document followed by the Live Preview.
struct Followed {
    path: PathBuf,
    /// Whether the server serves it (in its folder).
    served: bool,
    /// The version of its text, and since when.
    version: TextVersion,
    since: f64,
    /// The version the pages have.
    sent: Option<TextVersion>,
}

/// The Live Preview running.
pub(crate) struct Live {
    pub(crate) server: LiveServer,
    followed: HashMap<DocumentId, Followed>,
}

/// A file the browser shows as a page.
fn is_page(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["html", "htm", "svg", "xhtml"]
            .iter()
            .any(|p| e.eq_ignore_ascii_case(p))
    })
}

impl Workbench {
    /// Opens the page of the active file (or of the project) in the browser,
    /// served live.
    pub(crate) fn live_preview(&mut self) {
        let t = self.strings();
        let file = self.active_document().and_then(|d| d.path.clone());
        let folder = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let root = match (&file, &folder) {
            (Some(f), Some(dir)) if f.starts_with(dir) => dir.clone(),
            (Some(f), _) => match f.parent() {
                Some(dir) => dir.to_path_buf(),
                None => {
                    self.say(Level::Warn, t.live_no_folder.to_owned());
                    return;
                }
            },
            (None, Some(dir)) => dir.clone(),
            (None, None) => {
                self.say(Level::Warn, t.live_no_folder.to_owned());
                return;
            }
        };
        // The scripts of its pages would run in the browser. The page may be
        // of another project than the folder open.
        if file.as_ref().is_some_and(|f| !self.may_run_in(f)) || !self.may_run_in(&root) {
            return;
        }
        // The one running is kept when it already serves this page.
        let keep = self.files.live.as_ref().is_some_and(|l| match &file {
            Some(f) => l.server.serves(f),
            None => std::fs::canonicalize(&root).is_ok_and(|r| r == l.server.root()),
        });
        if !keep {
            self.files.live = None;
            match LiveServer::start(&root) {
                Ok(server) => {
                    self.files.live = Some(Live {
                        server,
                        followed: HashMap::new(),
                    });
                }
                Err(e) => {
                    self.say(Level::Error, fill(t.live_failed, &[&e]));
                    return;
                }
            }
        }
        self.live_online();
        // What is typed and not saved yet is in the page from the start.
        self.live_tick_at(f64::INFINITY);
        let Some(live) = &self.files.live else {
            return;
        };
        let url = file
            .filter(|f| is_page(f))
            .and_then(|f| live.server.url_for(&f))
            .unwrap_or_else(|| live.server.url());
        self.app.open_url = Some(url.clone());
        self.say(Level::Info, fill(t.live_started, &[&url]));
    }

    /// Stops the Live Preview.
    pub(crate) fn live_stop(&mut self) {
        let t = self.strings();
        match self.files.live.take() {
            Some(_) => self.say(Level::Info, t.live_stopped.to_owned()),
            None => self.say(Level::Info, t.live_not_running.to_owned()),
        }
    }

    /// Each frame: the texts that rested go to the pages.
    pub(crate) fn live_tick(&mut self, ctx: &egui::Context) {
        if self.files.live.is_none() {
            return;
        }
        self.live_online();
        let now = ctx.input(|i| i.time);
        if self.live_tick_at(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(SETTLE));
        }
    }

    /// Tells the server which files are only online: its pages say so.
    fn live_online(&self) {
        let Some(live) = &self.files.live else {
            return;
        };
        let online = self.away().filter(|away| !away.is_empty()).map(|away| {
            let wake = self.waker();
            Online {
                away: away.clone(),
                words: match self.is_ssh() {
                    true => self.strings().ss_live.to_owned(),
                    false => self.strings().live_online.to_owned(),
                },
                wake: Arc::new(wake),
            }
        });
        live.server.set_online(online);
    }

    /// Sends the texts that rested since `now - SETTLE`; true while some
    /// wait.
    fn live_tick_at(&mut self, now: f64) -> bool {
        let Some(live) = &mut self.files.live else {
            return false;
        };
        let mut waiting = false;
        for d in &self.docs {
            let Some(path) = &d.path else {
                continue;
            };
            let version = d.buffer.version();
            let dirty = d.is_dirty();
            let f = match live.followed.get_mut(&d.id) {
                Some(f) => f,
                None if !dirty => continue,
                None => live.followed.entry(d.id).or_insert_with(|| Followed {
                    served: live.server.serves(path),
                    path: path.clone(),
                    version,
                    since: now,
                    sent: None,
                }),
            };
            if !f.served {
                continue;
            }
            if !dirty {
                // Back to its file (undone to the saved text).
                if f.sent.is_some() {
                    live.server.forget(&f.path);
                    f.sent = None;
                }
                continue;
            }
            if f.version != version {
                f.version = version;
                f.since = now;
            }
            if f.sent != Some(version) {
                if now - f.since >= SETTLE || now.is_infinite() {
                    live.server.set_text(&f.path, d.buffer.text());
                    f.sent = Some(version);
                } else {
                    waiting = true;
                }
            }
        }
        // Closed documents: their files again.
        let open: Vec<DocumentId> = self.docs.iter().map(|d| d.id).collect();
        live.followed.retain(|id, f| {
            let keep = open.contains(id);
            if !keep && f.sent.is_some() {
                live.server.forget(&f.path);
            }
            keep
        });
        waiting
    }

    /// The document `index` is saved: the pages see the file.
    pub(crate) fn live_saved(&mut self, index: usize) {
        let Some(live) = &mut self.files.live else {
            return;
        };
        let Some(d) = self.docs.get(index) else {
            return;
        };
        let Some(path) = &d.path else {
            return;
        };
        if live.followed.remove(&d.id).is_none_or(|f| f.served) && live.server.serves(path) {
            live.server.saved(path, &d.buffer.text());
        }
    }
}

/// The item of the status bar while the Live Preview runs.
pub(crate) fn status_item(
    wb: &mut Workbench,
    ui: &mut egui::Ui,
    t: &'static vyron_core::i18n::Strings,
    colors: &crate::look::Palette,
    room: f32,
) {
    let Some(live) = &wb.files.live else {
        return;
    };
    let folder = live.server.root().file_name().map_or_else(
        || vyron_core::paths::readable(live.server.root()),
        |n| n.to_string_lossy().into_owned(),
    );
    let url = live.server.url();
    let help = fill(t.live_status_help, &[&folder, &url, &live.server.pages()]);
    let text = format!(
        "{}  {}",
        crate::icons::GLOBE,
        fill(t.live_status, &[&live.server.port()])
    );
    let icon = crate::icons::GLOBE;
    let r = crate::view::fitted(ui, room, icon, &text, colors.success).on_hover_text(help);
    if r.clicked() {
        wb.app.open_url = Some(url);
    }
    if r.secondary_clicked() {
        wb.queue.push(vyron_core::CommandId::StopLivePreview);
    }
    missing(wb, ui, t, colors);
}

/// The files its pages asked for that are only online, beside it: a click
/// downloads them, and the pages show them then.
fn missing(
    wb: &mut Workbench,
    ui: &mut egui::Ui,
    t: &'static vyron_core::i18n::Strings,
    colors: &crate::look::Palette,
) {
    let Some(live) = &wb.files.live else {
        return;
    };
    let files = live.server.missing();
    if files.is_empty() {
        return;
    }
    let root = live.server.root().to_path_buf();
    let text = format!("{}  {}", crate::icons::CLOUD, files.len());
    let shown = files.iter().take(MOST_NAMED).map(String::as_str);
    let mut names = shown.collect::<Vec<_>>().join(", ");
    if files.len() > MOST_NAMED {
        names.push_str(", …");
    }
    let help = fill(t.live_missing, &[&names]);
    let button =
        egui::Button::new(egui::RichText::new(text).size(11.5).color(colors.warning)).frame(false);
    let r = ui.add(button);
    r.widget_info(|| {
        let label = format!("{help} — {}", t.oa_download);
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, label)
    });
    let mut hover = format!("{help}\n{}", t.oa_download);
    if let Some(ends_undo) = wb.online_download_ends_undo() {
        hover = format!("{hover}\n{ends_undo}");
    }
    if r.on_hover_text(hover).clicked() {
        wb.online_download_from(&root, &files);
    }
}
