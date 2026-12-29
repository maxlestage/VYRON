//! The updates of VYRON (Help › Check for Updates…): a newer version,
//! signed with the key of VYRON, looked for when VYRON starts and then once
//! a day if the settings allow it; offered in the status bar; downloaded,
//! checked and put in place on a click (`vyron_update`).

use crate::look::{Palette, mix};
use crate::modal;
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, ScrollArea, Stroke};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vyron_core::command::CommandId;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{Locale, Strings};
use vyron_panel::task::{Ended, Task};
use vyron_settings::UpdateChannel;
use vyron_update::{Applied, Install, Update, UpdateError};

pub use vyron_update::clean_after_update;

/// How long after it starts VYRON first looks for a version.
pub const FIRST_CHECK: Duration = Duration::from_secs(8);
/// How often it looks again while it runs.
pub const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Where and how VYRON updates itself: given by the app, none in the
/// tests that do not ask for it.
#[derive(Debug, Clone)]
pub struct Updates {
    /// The list of releases: that of GitHub, or `VYRON_UPDATES`.
    pub url: String,
    /// The version that runs.
    pub current: String,
    /// The public keys whose signatures are trusted.
    pub keys: Vec<String>,
    /// The name of this system in the manifests.
    pub platform: Option<String>,
    /// How VYRON was installed.
    pub install: Install,
    /// Where an installer is saved.
    pub downloads: PathBuf,
    /// How long after it starts VYRON first looks, if the settings allow.
    pub first_check: Duration,
}

impl Updates {
    /// Those of the VYRON that runs.
    pub fn here() -> Updates {
        let downloads = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|home| PathBuf::from(home).join("Downloads"))
            .unwrap_or_else(std::env::temp_dir);
        Updates {
            url: std::env::var("VYRON_UPDATES")
                .ok()
                .filter(|u| !u.trim().is_empty())
                .unwrap_or_else(|| vyron_update::RELEASES_URL.to_owned()),
            current: vyron_core::VERSION.to_owned(),
            keys: vyron_update::TRUSTED_KEYS
                .iter()
                .map(|k| (*k).to_owned())
                .collect(),
            platform: vyron_update::platform().map(str::to_owned),
            install: Install::here(),
            downloads,
            first_check: FIRST_CHECK,
        }
    }
}

/// Where the updates stand.
#[derive(Debug, Clone, Default)]
pub enum Status {
    /// Nothing asked yet.
    #[default]
    Idle,
    /// Looking for a version.
    Checking,
    /// VYRON is the newest of its channel.
    UpToDate,
    /// A newer version, its manifest checked.
    Available(Box<Update>),
    /// Its file being downloaded and checked: which.
    Downloading(Box<Update>, String),
    /// Put in place.
    Done(Box<Update>, Applied),
    /// Why it could not be done.
    Failed(String),
}

enum News {
    Found(Result<Option<Update>, UpdateError>),
    Applied(Result<Applied, UpdateError>),
}

/// The updates of the workbench.
#[derive(Default)]
pub struct UpdatesState {
    /// Where and how, if VYRON can update itself here.
    pub(crate) config: Option<Updates>,
    /// Whether the window is open.
    pub open: bool,
    /// Where they stand.
    pub status: Status,
    /// When to look by itself next.
    next: Option<Instant>,
    /// Whether the person asked: the answer is shown, not only logged.
    asked: bool,
    news: Option<Task<News>>,
    /// The program to start once VYRON has closed.
    pub(crate) restart: Option<PathBuf>,
}

impl std::fmt::Debug for UpdatesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdatesState")
            .field("open", &self.open)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl UpdatesState {
    /// The updates of a workbench, with where and how, if VYRON can
    /// update itself.
    pub fn new(config: Option<Updates>) -> UpdatesState {
        UpdatesState {
            config,
            ..Default::default()
        }
    }

    /// The newer version offered, if any.
    pub fn available(&self) -> Option<&Update> {
        match &self.status {
            Status::Available(u) => Some(u),
            _ => None,
        }
    }

    /// How long after it starts VYRON looks by itself, if it can update itself
    /// here.
    pub(crate) fn first_check(&self) -> Option<Duration> {
        self.config.as_ref().map(|c| c.first_check)
    }

    /// Whether something is being looked for or downloaded.
    pub fn busy(&self) -> bool {
        self.news.is_some()
    }
}

fn channel(c: UpdateChannel) -> vyron_update::Channel {
    match c {
        UpdateChannel::Stable => vyron_update::Channel::Stable,
        UpdateChannel::Preview => vyron_update::Channel::Preview,
    }
}

impl Workbench {
    /// Help › Check for Updates…: looks now, and shows the answer.
    pub(crate) fn check_for_updates(&mut self) {
        self.app.updates.open = true;
        self.app.updates.asked = true;
        self.start_check();
    }

    fn start_check(&mut self) {
        let Some(config) = self.app.updates.config.clone() else {
            self.app.updates.status = Status::Failed(String::new());
            return;
        };
        let Some(platform) = config.platform.clone() else {
            self.app.updates.status = Status::Failed(String::new());
            return;
        };
        if self.app.updates.busy() {
            return;
        }
        let channel = channel(self.config.settings.updates.channel);
        self.app.updates.news = Some(Task::spawn("vyron-updates", &self.repaint, move |_| {
            let keys: Vec<&str> = config.keys.iter().map(String::as_str).collect();
            News::Found(vyron_update::find(
                &config.current,
                channel,
                &platform,
                &config.url,
                &vyron_update::http_get,
                &keys,
            ))
        }));
        self.app.updates.status = Status::Checking;
        self.app.updates.next = Some(Instant::now() + EVERY);
    }

    /// Downloads the update offered, checks it and puts it in place.
    pub(crate) fn install_update(&mut self) {
        let (Some(update), Some(config)) = (
            self.app.updates.available().cloned(),
            self.app.updates.config.clone(),
        ) else {
            return;
        };
        let kind = config.install.kind();
        let Some((file, _)) = update.files.get(&kind).cloned() else {
            self.app.updates.status = Status::Failed(UpdateError::NoFile.to_string());
            return;
        };
        let for_thread = update.clone();
        let download = Task::spawn("vyron-update-download", &self.repaint, move |_| {
            News::Applied(
                vyron_update::download(&for_thread, kind, &vyron_update::http_get).and_then(
                    |bytes| vyron_update::apply(&config.install, &file, &bytes, &config.downloads),
                ),
            )
        });
        self.app.updates.news = Some(download);
        let name = update
            .files
            .get(&kind)
            .map(|(f, _)| f.name.clone())
            .unwrap_or_default();
        self.app.updates.status = Status::Downloading(Box::new(update), name);
    }

    /// Starts VYRON again from the program put in place.
    pub(crate) fn restart_after_update(&mut self) {
        if let Status::Done(_, Applied::Restart(program)) = &self.app.updates.status {
            self.app.updates.restart = Some(program.clone());
            self.quit();
        }
    }

    /// Looks by itself when it is time, and takes what was found.
    pub(crate) fn updates_poll(&mut self) {
        let t = self.strings();
        if self.config.settings.updates.check
            && let Some(first) = self.app.updates.config.as_ref().map(|c| c.first_check)
            && !self.app.updates.busy()
            && matches!(self.app.updates.status, Status::Idle | Status::UpToDate)
        {
            let next = *self
                .app
                .updates
                .next
                .get_or_insert_with(|| Instant::now() + first);
            if Instant::now() >= next {
                self.start_check();
            } else if let Some(ctx) = self.repaint.get() {
                ctx.request_repaint_after(next - Instant::now());
            }
        }
        let Some(news) = &mut self.app.updates.news else {
            return;
        };
        let news = match news.poll() {
            Some(Ended::Done(news)) => news,
            None => return,
            // The work stopped before the end.
            Some(Ended::Lost) => {
                self.app.updates.news = None;
                self.app.updates.status = Status::Failed(fill(t.task_lost, &[&t.up_title]));
                return;
            }
        };
        self.app.updates.news = None;
        match news {
            News::Found(Ok(Some(update))) => {
                let said = fill(t.log_available, &[&update.version]);
                tracing::info!(target: "updates", "{said}");
                if !self.app.updates.asked {
                    self.say(
                        Level::Info,
                        fill(t.up_found, &[&update.version.to_string()]),
                    );
                }
                self.app.updates.status = Status::Available(Box::new(update));
            }
            News::Found(Ok(None)) => {
                tracing::info!(target: "updates", "{}", t.log_up_to_date);
                self.app.updates.status = Status::UpToDate;
            }
            News::Found(Err(e)) => {
                tracing::warn!(target: "updates", "{e}");
                // Looked for by itself, a network that fails says nothing.
                self.app.updates.status = if self.app.updates.asked
                    || matches!(
                        e,
                        UpdateError::BadSignature(_)
                            | UpdateError::WrongVersion(_)
                            | UpdateError::Expired(_)
                    ) {
                    Status::Failed(describe(&e, t))
                } else {
                    Status::Idle
                };
            }
            News::Applied(result) => {
                let Status::Downloading(update, _) = std::mem::take(&mut self.app.updates.status)
                else {
                    return;
                };
                self.app.updates.status = match result {
                    Ok(Applied::Installer(path)) => {
                        if let Err(e) = vyron_update::open_with_system(&path) {
                            tracing::warn!(target: "updates", "{}: {e}", path.display());
                        }
                        Status::Done(update, Applied::Installer(path))
                    }
                    Ok(applied) => Status::Done(update, applied),
                    Err(e) => {
                        tracing::warn!(target: "updates", "{e}");
                        Status::Failed(describe(&e, t))
                    }
                };
            }
        }
    }
}

/// What went wrong, in the words of the person.
fn describe(e: &UpdateError, t: &Strings) -> String {
    match e {
        UpdateError::BadSignature(tag) | UpdateError::WrongVersion(tag) => {
            fill(t.up_bad_signature, &[&tag.trim_start_matches('v')])
        }
        UpdateError::NoFile => t.up_no_file.to_owned(),
        UpdateError::Expired(tag) => fill(t.up_expired, &[&tag.trim_start_matches('v')]),
        UpdateError::Moved { why, program } => {
            fill(t.up_moved, &[&why, &vyron_core::paths::readable(program)])
        }
        other => fill(t.up_failed, &[&other.to_string()]),
    }
}

/// The notes in the language of the person: what is under `### Français`,
/// `### English` or `### Español`, up to the next of the three or to the
/// line `---` that closes the notes. All of them when that language is not
/// there: notes made from the commits have no such heading.
fn notes_in(notes: &str, locale: Locale) -> &str {
    let is = |line: &str, locale: Locale| {
        line.strip_prefix("### ")
            .is_some_and(|name| name.trim() == locale.native_name())
    };
    let mut start = None;
    let mut offset = 0;
    for line in notes.split_inclusive('\n') {
        match start {
            None if is(line, locale) => start = Some(offset + line.len()),
            Some(_) if line.trim_end() == "---" || Locale::ALL.iter().any(|l| is(line, *l)) => {
                break;
            }
            _ => {}
        }
        offset += line.len();
    }
    let said = start.map_or("", |start| notes[start..offset].trim());
    if said.is_empty() { notes.trim() } else { said }
}

/// The item of the status bar, while a version is offered.
pub(crate) fn status_item(wb: &mut Workbench, ui: &mut egui::Ui, t: &Strings, colors: &Palette) {
    let Some(update) = wb.app.updates.available() else {
        return;
    };
    let text = format!(
        "{}  {}",
        crate::icons::SYNC,
        fill(t.up_status, &[&update.version.to_string()])
    );
    let r = ui
        .add(egui::Button::new(RichText::new(text).size(11.5).color(colors.accent)).frame(false))
        .on_hover_text(t.command(CommandId::CheckForUpdates));
    if r.clicked() {
        wb.app.updates.open = true;
    }
}

/// The window.
pub fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    if !wb.app.updates.open {
        return;
    }
    let title = t.up_title;
    let current = wb
        .app
        .updates
        .config
        .as_ref()
        .map_or(vyron_core::VERSION.to_owned(), |c| c.current.clone());
    let kind = wb.app.updates.config.as_ref().map(|c| c.install.kind());
    let mut install = false;
    let mut restart = false;
    let mut close = false;
    let mut later = false;
    let mut page = None;
    let mut clicked = None;
    let status = wb.app.updates.status.clone();
    let locale = wb.config.settings.locale();
    let muted = |s: String| RichText::new(s).size(12.0).color(colors.text_muted);
    let header = modal::show(
        ctx,
        "vyron-updates",
        t,
        colors,
        (crate::icons::SYNC, title, ""),
        (580.0, 440.0),
        None,
        |ui| {
            match &status {
                Status::Idle | Status::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t.up_checking);
                    });
                }
                Status::UpToDate => {
                    ui.label(
                        RichText::new(format!(
                            "{}  {}",
                            crate::icons::CHECK,
                            fill(t.up_current, &[&current])
                        ))
                        .color(colors.success),
                    );
                }
                Status::Failed(why) => {
                    let why = if why.is_empty() {
                        t.up_unavailable.to_owned()
                    } else {
                        why.clone()
                    };
                    ui.label(RichText::new(why).color(colors.warning));
                }
                Status::Available(update) | Status::Downloading(update, _) => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(fill(
                                t.up_available,
                                &[&update.version.to_string(), &current],
                            ))
                            .strong(),
                        );
                        if update.preview {
                            modal::chip(ui, t.up_preview, colors.warning, colors);
                        }
                    });
                    ui.label(muted(format!("{}  {}", crate::icons::SHIELD, t.up_checked)));
                    ui.add_space(6.0);
                    let notes = notes_in(&update.notes, locale);
                    if !notes.is_empty() {
                        ui.label(RichText::new(t.up_notes).strong());
                        Frame::new()
                            .fill(mix(colors.surface, colors.text, 0.04))
                            .stroke(Stroke::new(1.0, colors.border))
                            .corner_radius(6)
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ScrollArea::vertical()
                                    .id_salt("vyron-update-notes")
                                    .max_height((ui.available_height() - 70.0).max(60.0))
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        // The notes of a release are Markdown.
                                        let blocks = crate::markdown::parse(notes);
                                        clicked = crate::markdown::inline(
                                            ui,
                                            &blocks,
                                            colors,
                                            t,
                                            &mut |_, _, _| {},
                                        );
                                    });
                            });
                    }
                    if !update.page.is_empty() && ui.link(t.up_page).clicked() {
                        page = Some(update.page.clone());
                    }
                    ui.add_space(6.0);
                    if let Status::Downloading(_, name) = &status {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(fill(t.up_downloading, &[name]));
                        });
                    } else if kind.is_some_and(|k| update.files.contains_key(&k)) {
                        ui.horizontal(|ui| {
                            let label = match kind {
                                Some(vyron_update::Kind::Exe | vyron_update::Kind::Appimage) => {
                                    t.up_install
                                }
                                _ => t.up_download,
                            };
                            if ui
                                .button(
                                    RichText::new(format!(
                                        "{}  {label}",
                                        crate::icons::ARROW_RIGHT
                                    ))
                                    .strong(),
                                )
                                .clicked()
                            {
                                install = true;
                            }
                            if ui.button(t.up_later).clicked() {
                                later = true;
                            }
                        });
                    } else {
                        ui.label(RichText::new(t.up_no_file).color(colors.warning));
                    }
                }
                Status::Done(update, applied) => match applied {
                    Applied::Restart(_) => {
                        ui.label(
                            RichText::new(format!(
                                "{}  {}",
                                crate::icons::CHECK,
                                fill(t.up_installed, &[&update.version.to_string()])
                            ))
                            .color(colors.success),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new(t.up_restart).strong()).clicked() {
                                restart = true;
                            }
                            if ui.button(t.up_later).clicked() {
                                later = true;
                            }
                        });
                    }
                    Applied::Installer(path) => {
                        let folder = path
                            .parent()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default();
                        ui.label(fill(t.up_installer, &[&folder]));
                        ui.add_space(6.0);
                        // Windows does not replace a program that runs.
                        if ui.button(RichText::new(t.up_close).strong()).clicked() {
                            close = true;
                        }
                    }
                },
            }
            ui.add_space(10.0);
            ui.label(muted(t.up_how.to_owned()));
        },
    );
    // A link of the notes (a commit, a comparison) opens in the browser.
    if let Some(crate::markdown::Action::Link(url)) = clicked
        && vyron_core::links::on_web(&url)
    {
        page = Some(url);
    }
    if let Some(url) = page {
        wb.app.open_url = Some(url);
    }
    if install {
        wb.install_update();
    } else if restart {
        wb.restart_after_update();
    } else if close {
        // Asks about what is not saved, as ever; VYRON does not start again:
        // the person opens it once it is installed.
        wb.quit();
    } else if later || header.close {
        wb.app.updates.open = false;
        wb.app.updates.asked = false;
        wb.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_moved_aside_is_said_where_in_every_language() {
        let e = UpdateError::Moved {
            why: "refused".into(),
            program: PathBuf::from("vyron.old.exe"),
        };
        for locale in vyron_core::Locale::ALL {
            let said = describe(&e, locale.strings());
            assert!(said.contains("(refused)"), "{said}");
            assert!(said.contains("vyron.old.exe"), "{said}");
            assert!(!said.contains("{}"), "{said}");
        }
    }

    #[test]
    fn the_notes_are_shown_in_the_language_of_the_person() {
        let notes = "## VYRON 0.2.0 - 2026-12-23\n\n### Français\n\nPlus rapide.\n\n\
            #### Détails\n\n- Un\n\n### English\r\n\r\nFaster.\r\n\n### Español\n\nMás rápido.\n\n\
            ---\n\nToutes les modifications : https://example.com/compare\n";
        assert_eq!(
            notes_in(notes, Locale::Fr),
            "Plus rapide.\n\n#### Détails\n\n- Un"
        );
        assert_eq!(notes_in(notes, Locale::En), "Faster.");
        assert_eq!(notes_in(notes, Locale::Es), "Más rápido.");
        // A language that is missing, or empty: all of them, not nothing.
        let two = "### Français\n\nPlus rapide.\n\n### Español\n";
        for missing in [Locale::En, Locale::Es] {
            assert_eq!(notes_in(two, missing), two.trim());
        }
        // Made from the commits.
        let commits = "## VYRON 0.2.0 - 2026-12-23\n\n- Faster (abc1234)\n";
        for locale in Locale::ALL {
            assert_eq!(notes_in(commits, locale), commits.trim());
            assert_eq!(notes_in("", locale), "");
        }
    }
}
