//! Changelog Writer: the notes of the next release written from the
//! commits since the last tag (`vyron-insight`).

use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_insight::changelog::{Bump, Entry, Options, Section, Web};
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::modal::{self, chip};
use vyron_panel::tool::Tool;

/// What was read from Git.
#[derive(Debug, Clone, Default)]
pub struct Loaded {
    /// Whether the project is a Git repository.
    pub git: bool,
    /// Its tags, the newest first.
    pub tags: Vec<String>,
    /// The tag the commits start after; `None` for every commit.
    pub since: Option<String>,
    /// The commits, as lines of the changelog.
    pub entries: Vec<Entry>,
    /// Where it lives on the web.
    pub web: Option<Web>,
}

/// The Changelog Writer window.
#[derive(Default)]
pub struct ChangelogState {
    /// Whether it is open.
    pub open: bool,
    /// The project.
    pub root: Option<PathBuf>,
    /// What was read.
    pub data: Option<Loaded>,
    /// The version of the release.
    pub version: String,
    /// What the Markdown holds.
    pub options: Options,
    job: Option<Receiver<Loaded>>,
}

impl ChangelogState {
    /// Whether Git is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The Markdown of the release.
    pub fn markdown(&self, t: &Strings) -> String {
        let Some(data) = &self.data else {
            return String::new();
        };
        vyron_insight::changelog::markdown(
            &self.version,
            &today(),
            &data.entries,
            data.web.as_ref(),
            self.options,
            |s| heading(s, t).to_owned(),
            t.cw_authors,
        )
    }
}

/// What the window asks the workbench to do.
#[derive(Default)]
struct Asked {
    /// Read again from this tag (`Some(None)`: from the first commit).
    since: Option<Option<String>>,
    copy: bool,
    write: bool,
}

/// Today, as `2026-12-06`.
fn today() -> String {
    let d = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date();
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

/// The name of a section.
pub fn heading(s: Section, t: &Strings) -> &'static str {
    match s {
        Section::Breaking => t.cw_breaking,
        Section::Added => t.cw_added,
        Section::Fixed => t.cw_fixed,
        Section::Performance => t.cw_performance,
        Section::Changed => t.cw_changed,
        Section::Removed => t.cw_removed,
        Section::Security => t.cw_security,
        Section::Deprecated => t.cw_deprecated,
        Section::Documentation => t.cw_documentation,
        Section::Dependencies => t.cw_dependencies,
        Section::Maintenance => t.cw_maintenance,
    }
}

/// Reads the tags and the commits after `since` (the last tag when
/// `None`). Blocks.
pub fn load(root: &std::path::Path, since: Option<Option<String>>) -> Loaded {
    let Some(repo) = vyron_git::Repo::discover(root) else {
        return Loaded::default();
    };
    let tags = repo.tags();
    let since = since.unwrap_or_else(|| tags.first().cloned());
    let entries = repo
        .log_since(since.as_deref(), 2000)
        .iter()
        .map(vyron_insight::changelog::entry)
        .collect();
    let web = repo.remote_url("origin").as_deref().and_then(Web::of);
    Loaded {
        git: true,
        tags,
        since,
        entries,
        web,
    }
}

impl ChangelogState {
    /// Opens Changelog Writer and reads Git.
    fn show_changelog_writer(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if root != self.root {
            self.data = None;
        }
        self.root = root;
        self.open = true;
        let since = self.data.as_ref().map(|d| d.since.clone());
        self.read_changelog(host, since);
    }

    fn read_changelog(&mut self, host: &mut dyn Host, since: Option<Option<String>>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let repaint = host.repaint();
        std::thread::Builder::new()
            .name("vyron-changelog".into())
            .spawn(move || {
                let _ = tx.send(load(&root, since));
                if let Some(ctx) = repaint.get() {
                    ctx.request_repaint();
                }
            })
            .ok();
        self.job = Some(rx);
    }

    /// Takes what was read.
    fn changelog_poll(&mut self, _host: &mut dyn Host) {
        if let Some(rx) = &self.job
            && let Ok(data) = rx.try_recv()
        {
            self.job = None;
            self.version =
                vyron_insight::changelog::next_version(data.since.as_deref(), &data.entries);
            self.data = Some(data);
        }
    }

    /// Puts the release on top of CHANGELOG.md.
    fn write_changelog(&mut self, host: &mut dyn Host) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let t = host.strings();
        let path = root.join("CHANGELOG.md");
        let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if host.is_unsaved(&real) {
            host.say(Level::Warn, fill(t.ug_unsaved, &[&"CHANGELOG.md"]));
            return;
        }
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let new = vyron_insight::changelog::insert(&old, &self.markdown(t));
        match std::fs::write(&path, new) {
            Ok(()) => {
                host.reload_from_disk(&real);
                let version = self.version.clone();
                host.say(Level::Info, fill(t.cw_written, &[&version]));
            }
            Err(e) => host.say(Level::Error, e.to_string()),
        }
    }

    fn act_on_changelog(&mut self, host: &mut dyn Host, asked: Asked) {
        if let Some(since) = asked.since {
            self.read_changelog(host, Some(since));
        }
        if asked.copy {
            let text = self.markdown(host.strings());
            if let Some(ctx) = host.repaint().get() {
                ctx.copy_text(text);
            }
            let t = host.strings();
            host.say(Level::Info, t.cw_copied.to_owned());
        }
        if asked.write {
            self.write_changelog(host);
        }
    }
}

impl Tool for ChangelogState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_changelog_writer(host);
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.changelog_poll(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        window(self, host, ctx, t, colors)
    }
}

/// The window of Changelog Writer; `true` when the person closed it.
fn window(
    me: &mut ChangelogState,
    host: &mut dyn Host,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) -> bool {
    if !me.open {
        return false;
    }
    let mut closed = false;
    let code_view = host.code_view();
    let mut asked = Asked::default();
    let subtitle = match &me.data {
        Some(d) if d.git => fill(
            t.cw_summary,
            &[
                &d.entries.len(),
                &d.since.as_deref().unwrap_or(t.cw_beginning),
                &me.version,
            ],
        ),
        _ => String::new(),
    };
    let preview = me.markdown(t);
    let state = &mut *me;
    let header = modal::show(
        ctx,
        "vyron-changelog-writer",
        t,
        colors,
        (vyron_panel::icons::TAG, t.cw_title, &subtitle),
        (1180.0, 760.0),
        Some(t.pw_refresh),
        |ui| {
            if state.root.is_none() {
                ui.label(RichText::new(t.dg_no_project).color(colors.text_muted));
                return;
            }
            ui.label(
                RichText::new(t.cw_intro)
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.add_space(6.0);
            let reading = state.reading();
            let Some(data) = &mut state.data else {
                ui.horizontal(|ui| {
                    vyron_panel::spinner::spinner(ui);
                    ui.label(RichText::new(t.pw_reading).color(colors.text_muted));
                });
                return;
            };
            if !data.git {
                ui.label(RichText::new(t.cw_no_git).color(colors.text_muted));
                return;
            }
            settings(
                ui,
                data,
                &mut state.version,
                &mut state.options,
                reading,
                t,
                colors,
                &mut asked,
            );
            ui.add_space(6.0);
            if data.entries.is_empty() {
                ui.add_space(12.0);
                let since = data.since.as_deref().unwrap_or(t.cw_beginning);
                ui.label(RichText::new(fill(t.cw_none, &[&since])).color(colors.text_muted));
                return;
            }
            let avail = ui.available_size();
            let half = (avail.x - 12.0) / 2.0;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(half);
                    ui.set_max_height(avail.y);
                    commits(ui, &mut data.entries, t, colors);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(half);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t.cw_preview)
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(format!("{}  {}", vyron_panel::icons::SAVE, t.cw_write))
                                .clicked()
                            {
                                asked.write = true;
                            }
                            if ui
                                .button(format!("{}  {}", vyron_panel::icons::COPY, t.cw_copy))
                                .clicked()
                            {
                                asked.copy = true;
                            }
                        });
                    });
                    Frame::new()
                        .fill(colors.background)
                        .corner_radius(8)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ScrollArea::both()
                                .id_salt("vyron-changelog-preview")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let job = code_view(
                                        &preview,
                                        Some(vyron_core::Language::Markdown),
                                        12.5,
                                        colors,
                                    );
                                    ui.add(egui::Label::new(job).extend());
                                });
                        });
                });
            });
        },
    );
    if header.refresh {
        let since = me.data.as_ref().map(|d| d.since.clone());
        me.read_changelog(host, since);
    }
    if header.close {
        me.open = false;
        closed = true;
    }
    me.act_on_changelog(host, asked);
    closed
}

/// Since which tag, which version, what the Markdown holds.
#[allow(clippy::too_many_arguments)]
fn settings(
    ui: &mut Ui,
    data: &Loaded,
    version: &mut String,
    options: &mut Options,
    reading: bool,
    t: &Strings,
    colors: &Palette,
    asked: &mut Asked,
) {
    ui.horizontal(|ui| {
        let since_label = ui.label(RichText::new(t.cw_since).color(colors.text_muted));
        let shown = data.since.as_deref().unwrap_or(t.cw_beginning).to_owned();
        egui::ComboBox::from_id_salt("vyron-changelog-since")
            .selected_text(shown)
            .width(160.0)
            .show_ui(ui, |ui| {
                for tag in data.tags.iter().take(60) {
                    if ui
                        .selectable_label(data.since.as_deref() == Some(tag.as_str()), tag)
                        .clicked()
                    {
                        asked.since = Some(Some(tag.clone()));
                    }
                }
                if ui
                    .selectable_label(data.since.is_none(), t.cw_beginning)
                    .clicked()
                {
                    asked.since = Some(None);
                }
            })
            .response
            .labelled_by(since_label.id);
        ui.add_space(12.0);
        let version_label = ui.label(RichText::new(t.cw_version).color(colors.text_muted));
        ui.add(
            egui::TextEdit::singleline(version)
                .font(egui::TextStyle::Monospace)
                .desired_width(110.0),
        )
        .labelled_by(version_label.id);
        let (why, colour) = match vyron_insight::changelog::bump(&data.entries) {
            Bump::Major
                if data
                    .since
                    .as_deref()
                    .and_then(vyron_insight::changelog::Version::parse)
                    .is_some_and(|v| v.major == 0) =>
            {
                (t.cw_major_early, colors.error)
            }
            Bump::Major => (t.cw_major, colors.error),
            Bump::Minor => (t.cw_minor, colors.accent),
            Bump::Patch => (t.cw_patch, colors.text_muted),
        };
        chip(ui, why, colour, colors);
        if reading {
            vyron_panel::spinner::spinner(ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(&mut options.authors, t.cw_authors);
            ui.checkbox(&mut options.hashes, t.cw_hashes);
        });
    });
}

/// The commits, by section, each ticked when it goes in.
fn commits(ui: &mut Ui, entries: &mut [Entry], t: &Strings, colors: &Palette) {
    ui.label(
        RichText::new(t.cw_commits)
            .size(11.5)
            .color(colors.text_muted),
    );
    ScrollArea::vertical()
        .id_salt("vyron-changelog-commits")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for section in Section::ALL {
                if !entries.iter().any(|e| e.section == section) {
                    continue;
                }
                ui.add_space(4.0);
                let colour = match section {
                    Section::Breaking => colors.error,
                    Section::Added => colors.success,
                    Section::Fixed => colors.warning,
                    Section::Maintenance => colors.text_muted,
                    _ => colors.accent,
                };
                ui.label(RichText::new(heading(section, t)).strong().color(colour));
                for e in entries.iter_mut().filter(|e| e.section == section) {
                    ui.horizontal(|ui| {
                        let mut text = String::new();
                        if let Some(scope) = &e.scope {
                            text.push_str(&format!("{scope}: "));
                        }
                        text.push_str(&e.text);
                        let shown = RichText::new(text).size(12.5).color(if e.include {
                            colors.text
                        } else {
                            colors.text_muted
                        });
                        ui.add(egui::Checkbox::new(&mut e.include, shown));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(&e.short)
                                    .monospace()
                                    .size(11.0)
                                    .color(colors.text_muted),
                            );
                            ui.label(RichText::new(&e.author).size(11.0).color(colors.text_muted));
                        });
                    });
                }
            }
        });
}
