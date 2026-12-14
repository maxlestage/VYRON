//! The extensions in the window: their view in the left sidebar, the
//! question before one is installed, their commands in the palette, and
//! running them on the document.

use crate::chrome::{self, icon_button, section_title};
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{LeftView, Workbench};
use egui::{Id, RichText, Ui, WidgetInfo};
use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;
use vyron_core::i18n::{Locale, Strings, fill};
use vyron_core::log::Level;
use vyron_extensions::{
    Change, InstallError, Library, Manifest, Package, Permission, Reply, Request, RunError, catalog,
};
use vyron_filesystem::project::Job;

/// The most text an extension is given: past it, the document is not.
const MOST_TEXT: usize = 4 << 20;
/// The most lines kept of the log of an extension.
const MOST_LOG_LINES: usize = 200;

/// The extensions of the window.
#[derive(Default)]
pub(crate) struct Extensions {
    /// Those installed; none without a data folder.
    pub(crate) library: Option<Library>,
    /// The catalog, read the first time it is shown.
    catalog: Option<Vec<Package>>,
    /// Its modules being compiled, beside the interface.
    catalog_job: Option<Job<Vec<Package>>>,
    /// An extension of a folder being read and compiled, beside the
    /// interface, before it is offered.
    checking: Option<Job<Result<Package, InstallError>>>,
    /// An extension waiting for its permissions to be granted.
    pub(crate) asking: Option<Package>,
    /// A command running.
    running: Option<Running>,
    /// What each extension logged, by its id, the last lines: shown in its
    /// card, whatever came of its commands.
    logs: HashMap<String, VecDeque<String>>,
}

/// A command of an extension that runs.
struct Running {
    /// The extension, by its id.
    id: String,
    name: String,
    /// The document it was run on, its version then, and what its answer
    /// replaces.
    target: Option<(u64, u64, Range<usize>)>,
    answer: Receiver<(Result<Reply, RunError>, Vec<String>)>,
}

/// A command an extension adds, for the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtCommand {
    /// The extension.
    pub(crate) extension: String,
    /// The command, by its id in the manifest.
    pub(crate) command: String,
    /// The name of the extension.
    pub(crate) name: String,
    /// The title of the command.
    pub(crate) title: String,
}

impl Extensions {
    /// The extensions installed under a data folder.
    pub(crate) fn open(folder: Option<&std::path::Path>) -> Extensions {
        Extensions {
            library: folder.map(Library::open),
            ..Extensions::default()
        }
    }

    /// Whether a command runs.
    pub(crate) fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Whether modules are being compiled: the catalog, or an extension of
    /// a folder.
    pub(crate) fn compiling(&self) -> bool {
        self.catalog_job.is_some() || self.checking.is_some()
    }

    /// The commands of the extensions turned on, in a language.
    pub(crate) fn commands(&self, locale: Locale) -> Vec<ExtCommand> {
        let Some(library) = &self.library else {
            return Vec::new();
        };
        library
            .list
            .iter()
            .filter(|e| e.enabled)
            .flat_map(|e| {
                e.manifest.commands.iter().map(|c| ExtCommand {
                    extension: e.manifest.id.clone(),
                    command: c.id.clone(),
                    name: e.manifest.name_in(code(locale)).to_owned(),
                    title: c.title_in(code(locale)).to_owned(),
                })
            })
            .collect()
    }
}

/// The code of a language, as extensions read it.
fn code(locale: Locale) -> &'static str {
    match locale {
        Locale::Fr => "fr",
        Locale::En => "en",
        Locale::Es => "es",
    }
}

/// Why a command failed, for people.
fn reason(error: &RunError, t: &Strings) -> String {
    match error {
        RunError::TooLong => t.ext_too_long.to_owned(),
        RunError::TooMuchMemory => t.ext_too_much_memory.to_owned(),
        RunError::Refused(p) => fill(t.ext_refused, &[&t.ext_permissions[p.index()]]),
        RunError::Invalid(e) => fill(t.ext_invalid, &[e]),
        RunError::Crashed(e) => fill(t.ext_crashed, &[e]),
        RunError::Modified => t.ext_modified.to_owned(),
    }
}

impl Workbench {
    /// Shows the extensions in the left sidebar.
    pub(crate) fn show_extensions(&mut self) {
        self.left = LeftView::Extensions;
        if !self.settings.layout.left_sidebar {
            self.change_settings(|s| s.layout.left_sidebar = true);
        }
    }

    /// Asks for a folder and offers to install the extension in it.
    pub(crate) fn install_extension_from_folder(&mut self) {
        let t = self.strings();
        let Some(library) = &self.extensions.library else {
            self.say(Level::Warn, t.ext_no_place.to_owned());
            return;
        };
        let sandbox = library.sandbox.clone();
        let Some(folder) = self.dialogs.open_folder(None) else {
            return;
        };
        // Compiling a module takes a while: it is done beside the
        // interface, and offered once checked.
        self.extensions.checking = Some(Job::start(
            move |_| Package::from_folder(&sandbox, &folder),
            self.waker(),
        ));
    }

    /// Reads the catalog beside the interface, the first time it is shown.
    fn read_catalog(&mut self) {
        if self.extensions.catalog.is_some() || self.extensions.catalog_job.is_some() {
            return;
        }
        let Some(library) = &self.extensions.library else {
            return;
        };
        let sandbox = library.sandbox.clone();
        self.extensions.catalog_job = Some(Job::start(
            move |_| {
                catalog(&sandbox)
                    .into_iter()
                    .filter_map(|p| p.map_err(|e| tracing::error!("catalog: {e}")).ok())
                    .collect()
            },
            self.waker(),
        ));
    }

    /// Takes the modules compiled beside the interface, if they are.
    fn extensions_compiled(&mut self) {
        if let Some(list) = self.extensions.catalog_job.as_ref().and_then(Job::answer) {
            self.extensions.catalog = Some(list);
            self.extensions.catalog_job = None;
        }
        if let Some(checked) = self.extensions.checking.as_ref().and_then(Job::answer) {
            self.extensions.checking = None;
            match checked {
                Ok(package) => self.offer_extension(package),
                Err(e) => {
                    let t = self.strings();
                    self.say(Level::Error, fill(t.ext_install_error, &[&e]));
                }
            }
        }
    }

    /// Installs an extension, once its permissions are granted: asked
    /// for when it wants one it was not given before, or when what is
    /// installed was modified.
    pub(crate) fn offer_extension(&mut self, package: Package) {
        let granted = self
            .extensions
            .library
            .as_ref()
            .and_then(|l| l.get(&package.manifest.id))
            // What a modified extension says it was given is not believed.
            .filter(|e| !e.modified)
            .map(|e| e.manifest.permissions_sorted())
            .unwrap_or_default();
        let asks_more = package
            .manifest
            .permissions_sorted()
            .iter()
            .any(|p| !granted.contains(p));
        if asks_more {
            self.extensions.asking = Some(package);
        } else {
            self.install_extension(&package);
        }
    }

    /// Installs an extension now.
    pub(crate) fn install_extension(&mut self, package: &Package) {
        let t = self.strings();
        let Some(library) = &mut self.extensions.library else {
            self.say(Level::Warn, t.ext_no_place.to_owned());
            return;
        };
        let m = &package.manifest;
        let name = m.name_in(code(self.settings.locale()));
        match library.install(package) {
            Ok(Change::Updated(from)) => {
                let text = fill(
                    t.ext_done_updated,
                    &[&name, &from.to_string(), &m.version.to_string()],
                );
                self.say(Level::Info, text);
            }
            Ok(_) => {
                let text = fill(t.ext_done_installed, &[&name, &m.version.to_string()]);
                self.say(Level::Info, text);
            }
            Err(e) => self.say(Level::Error, fill(t.ext_install_error, &[&e])),
        }
    }

    /// Removes an extension.
    pub(crate) fn uninstall_extension(&mut self, id: &str) {
        let t = self.strings();
        let Some(library) = &mut self.extensions.library else {
            return;
        };
        let name = library
            .get(id)
            .map(|e| e.manifest.name_in(code(self.settings.locale())).to_owned())
            .unwrap_or_default();
        match library.uninstall(id) {
            Ok(()) => self.say(Level::Info, fill(t.ext_done_removed, &[&name])),
            Err(e) => self.say(Level::Error, e.to_string()),
        }
    }

    /// Turns an extension on or off.
    pub(crate) fn enable_extension(&mut self, id: &str, enabled: bool) {
        if let Some(library) = &mut self.extensions.library
            && let Err(e) = library.set_enabled(id, enabled)
        {
            self.say(Level::Error, e.to_string());
        }
    }

    /// Runs a command of an extension on the active document: its
    /// selection, or, for one that changes it, the word at the caret when
    /// nothing is selected.
    pub(crate) fn run_extension(&mut self, id: &str, command: &str) {
        let t = self.strings();
        let Some(installed) = self
            .extensions
            .library
            .as_ref()
            .and_then(|l| l.get(id))
            .filter(|e| e.enabled)
        else {
            return;
        };
        if let Some(running) = &self.extensions.running {
            self.say(Level::Info, fill(t.ext_busy, &[&running.name]));
            return;
        }
        let Some(library) = self.extensions.library.as_ref() else {
            return;
        };
        let runner = installed.runner(&library.sandbox);
        let name = installed
            .manifest
            .name_in(code(self.settings.locale()))
            .to_owned();
        let writes = installed.manifest.may(Permission::EditorWrite);
        let project = self.tree.as_ref().map(|tree| tree.root().to_path_buf());
        let mut request = Request {
            command: command.to_owned(),
            locale: code(self.settings.locale()).into(),
            ..Request::default()
        };
        let mut target = None;
        if let Some(doc) = self.active_document() {
            let buffer = &doc.buffer;
            let mut range = buffer.selection().range();
            // What it changes is the word at the caret, when nothing is
            // selected; what only reads is given the whole document.
            if range.is_empty() && writes {
                let (line, column) = buffer.caret_position();
                let chars: Vec<char> = buffer.rope().line(line).chars().collect();
                if let Some((start, end)) = crate::matching::word_at(&chars, column) {
                    let first = buffer.rope().line_to_char(line);
                    range = first + start..first + end;
                }
            }
            request.language = doc.language.name().to_lowercase();
            request.selection = Some(buffer.rope().slice(range.start, range.end));
            if buffer.rope().len_chars() <= MOST_TEXT {
                request.text = Some(buffer.text());
            }
            request.path = doc.path.as_ref().map(|path| {
                project
                    .as_deref()
                    .and_then(|root| path.strip_prefix(root).ok())
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/")
            });
            target = Some((doc.id, buffer.version(), range));
        }
        let (tx, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(runner.run_logged(project.as_deref(), request));
        });
        self.extensions.running = Some(Running {
            id: id.to_owned(),
            name,
            target,
            answer,
        });
    }

    /// Takes the answer of the command running, if it came.
    pub(crate) fn extensions_poll(&mut self) {
        self.extensions_compiled();
        let Some(running) = &self.extensions.running else {
            return;
        };
        let (result, logs) = match running.answer.try_recv() {
            Ok(answer) => answer,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                (Err(RunError::Crashed("panic".into())), Vec::new())
            }
        };
        let Some(running) = self.extensions.running.take() else {
            return;
        };
        // What it logged is kept, whatever came of it: when it fails, that
        // is what tells why.
        if !logs.is_empty() {
            let kept = self.extensions.logs.entry(running.id.clone()).or_default();
            for line in logs {
                tracing::info!("{}: {line}", running.name);
                kept.push_back(line);
            }
            while kept.len() > MOST_LOG_LINES {
                kept.pop_front();
            }
        }
        let t = self.strings();
        let reply = match result {
            Ok(reply) => reply,
            Err(e) => {
                let text = fill(t.ext_run_error, &[&running.name, &reason(&e, t)]);
                self.say(Level::Error, text);
                return;
            }
        };
        if let Some(text) = reply.replace_selection {
            let doc = running.target.as_ref().and_then(|(id, version, _)| {
                self.docs
                    .iter_mut()
                    .find(|d| d.id == *id && d.buffer.version() == *version)
            });
            match (doc, running.target.clone()) {
                (Some(doc), Some((_, _, range))) => {
                    let start = range.start;
                    doc.buffer.apply_edits(&[(range, text.clone())]);
                    doc.buffer.select(start, start + text.chars().count());
                    doc.view.scroll_to_caret = true;
                }
                _ => {
                    self.say(Level::Warn, fill(t.ext_changed, &[&running.name]));
                    return;
                }
            }
        }
        if let Some(message) = reply.notify {
            self.say(Level::Info, format!("{} · {message}", running.name));
        }
    }
}

/// What a click in the view asks for.
enum Act {
    Install(Box<Package>),
    Uninstall(String),
    Enable(String, bool),
    FromFolder,
    ClearLog(String),
}

/// The extensions, in the left sidebar: those installed, then the catalog.
pub(crate) fn sidebar(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let mut act = None;
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.add_space(4.0);
        section_title(ui, t.extensions, colors);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(
                ui,
                icons::FOLDER_OPENED,
                t.ext_install_folder,
                24.0,
                false,
                colors,
            )
            .clicked()
            {
                act = Some(Act::FromFolder);
            }
        });
    });
    let locale = code(wb.settings.locale());
    if wb.extensions.library.is_none() {
        ui.label(RichText::new(t.ext_no_place).color(colors.text_muted));
        return;
    }
    wb.read_catalog();
    let Some(library) = wb.extensions.library.as_ref() else {
        return;
    };
    let checking = wb.extensions.checking.is_some();
    let reading = wb.extensions.catalog_job.is_some();
    egui::ScrollArea::vertical()
        .id_salt("vyron-extensions")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if checking {
                busy(ui, t.ext_checking, colors);
            }
            ui.add_space(4.0);
            section_title(ui, &fill(t.ext_installed, &[&library.list.len()]), colors);
            ui.add_space(4.0);
            if library.list.is_empty() {
                ui.label(RichText::new(t.ext_none).color(colors.text_muted));
            }
            for e in &library.list {
                let id = &e.manifest.id;
                card(ui, colors, ("vyron-ext", id), |ui| {
                    header(ui, &e.manifest, locale, colors, t);
                    describe(ui, &e.manifest, locale, colors, t);
                    if let Some(lines) = wb.extensions.logs.get(id).filter(|l| !l.is_empty())
                        && log(ui, id, lines, colors, t)
                    {
                        act = Some(Act::ClearLog(id.clone()));
                    }
                    ui.add_space(6.0);
                    if e.modified {
                        ui.label(
                            RichText::new(format!("{} {}", icons::WARNING, t.ext_modified_card))
                                .color(colors.warning),
                        );
                        ui.add_space(4.0);
                    }
                    ui.horizontal(|ui| {
                        if e.modified {
                            // From the catalog, it is installed again as it
                            // came; from elsewhere, from its folder.
                            let from_catalog = wb
                                .extensions
                                .catalog
                                .iter()
                                .flatten()
                                .find(|p| &p.manifest.id == id);
                            if let Some(p) = from_catalog
                                && ui.button(RichText::new(t.ext_reinstall).strong()).clicked()
                            {
                                act = Some(Act::Install(Box::new(p.clone())));
                            }
                            if ui.small_button(t.ext_uninstall).clicked() {
                                act = Some(Act::Uninstall(id.clone()));
                            }
                            return;
                        }
                        let mut on = e.enabled;
                        let value = on;
                        chrome::switch(ui, &mut on, colors).widget_info(|| {
                            WidgetInfo::selected(
                                egui::Role::Switch,
                                true,
                                value,
                                format!("{} {}", t.ext_enabled, e.manifest.name_in(locale)),
                            )
                        });
                        ui.label(RichText::new(t.ext_enabled).color(colors.text_muted));
                        if on != e.enabled {
                            act = Some(Act::Enable(id.clone(), on));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(t.ext_uninstall).clicked() {
                                act = Some(Act::Uninstall(id.clone()));
                            }
                        });
                    });
                });
            }
            for (name, why) in &library.broken {
                ui.label(
                    RichText::new(format!(
                        "{} {name} · {}",
                        icons::WARNING,
                        fill(t.ext_broken, &[why])
                    ))
                    .color(colors.warning)
                    .small(),
                );
            }
            ui.add_space(12.0);
            section_title(ui, t.ext_catalog, colors);
            ui.add_space(4.0);
            let mut offered = 0;
            for p in wb.extensions.catalog.iter().flatten() {
                let installed = library.get(&p.manifest.id);
                if installed.is_some_and(|e| e.manifest.version >= p.manifest.version) {
                    continue;
                }
                offered += 1;
                card(ui, colors, ("vyron-ext-cat", &p.manifest.id), |ui| {
                    header(ui, &p.manifest, locale, colors, t);
                    describe(ui, &p.manifest, locale, colors, t);
                    ui.add_space(6.0);
                    let label = match installed {
                        Some(_) => fill(t.ext_update, &[&p.manifest.version]),
                        None => t.ext_install.to_owned(),
                    };
                    let button = egui::Button::new(RichText::new(label).strong()).fill(mix(
                        colors.surface_alt,
                        colors.accent,
                        0.35,
                    ));
                    if ui
                        .add(button)
                        .on_hover_text(p.manifest.name_in(locale))
                        .clicked()
                    {
                        act = Some(Act::Install(Box::new(p.clone())));
                    }
                });
            }
            if reading {
                busy(ui, t.ext_catalog_reading, colors);
            } else if offered == 0 {
                ui.label(RichText::new(t.ext_all_installed).color(colors.text_muted));
            }
            ui.add_space(12.0);
            ui.label(RichText::new(t.ext_sdk).color(colors.text_muted).small());
        });
    match act {
        Some(Act::Install(p)) => wb.offer_extension(*p),
        Some(Act::Uninstall(id)) => wb.uninstall_extension(&id),
        Some(Act::Enable(id, on)) => wb.enable_extension(&id, on),
        Some(Act::FromFolder) => wb.install_extension_from_folder(),
        Some(Act::ClearLog(id)) => {
            wb.extensions.logs.remove(&id);
        }
        None => {}
    }
}

/// What an extension logged, folded under its count, the last line last;
/// whether it was asked to be cleared.
fn log(ui: &mut Ui, id: &str, lines: &VecDeque<String>, colors: &Palette, t: &Strings) -> bool {
    let mut clear = false;
    ui.add_space(4.0);
    egui::CollapsingHeader::new(
        RichText::new(fill(t.ext_log, &[&lines.len()]))
            .color(colors.text_muted)
            .small(),
    )
    .id_salt(("vyron-ext-log", id))
    .show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt(("vyron-ext-log-lines", id))
            .max_height(160.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in lines {
                    ui.label(RichText::new(line).monospace().small().color(colors.text));
                }
            });
        clear = ui.small_button(t.ext_log_clear).clicked();
    });
    clear
}

/// A line that says something is being done, with a spinner.
fn busy(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0).color(colors.accent));
        ui.label(RichText::new(text).color(colors.text_muted));
    });
}

fn card(
    ui: &mut Ui,
    colors: &Palette,
    id: impl std::hash::Hash + std::fmt::Debug,
    body: impl FnOnce(&mut Ui),
) {
    ui.push_id(id, |ui| {
        chrome::card(colors)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                body(ui);
            });
    });
    ui.add_space(6.0);
}

/// Its name, its version and who made it.
fn header(ui: &mut Ui, m: &Manifest, locale: &str, colors: &Palette, t: &Strings) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(icons::EXTENSIONS).color(colors.accent));
        ui.label(RichText::new(m.name_in(locale)).strong().color(colors.text));
        ui.label(
            RichText::new(m.version.to_string())
                .color(colors.text_muted)
                .small(),
        );
    });
    if !m.author.is_empty() {
        ui.label(
            RichText::new(fill(t.ext_by, &[&m.author]))
                .color(colors.text_muted)
                .small(),
        );
    }
}

/// What it does, what it may do, its commands.
fn describe(ui: &mut Ui, m: &Manifest, locale: &str, colors: &Palette, t: &Strings) {
    let description = m.description_in(locale);
    if !description.is_empty() {
        ui.label(RichText::new(description).color(colors.text));
    }
    ui.add_space(4.0);
    permissions(ui, &m.permissions_sorted(), colors, t);
    ui.label(
        RichText::new(match m.commands.len() {
            1 => t.ext_command_one.to_owned(),
            n => fill(t.ext_commands, &[&n]),
        })
        .color(colors.text_muted)
        .small(),
    );
}

/// The permissions, one a line, or that it has none.
fn permissions(ui: &mut Ui, list: &[Permission], colors: &Palette, t: &Strings) {
    if list.is_empty() {
        ui.label(
            RichText::new(format!("{} {}", icons::PASS, t.ext_no_permission))
                .color(colors.success)
                .small(),
        );
    }
    for p in list {
        let sign = match p {
            Permission::EditorWrite | Permission::ProjectRead => colors.warning,
            _ => colors.text_muted,
        };
        ui.label(
            RichText::new(format!("{} {}", icons::DOT, t.ext_permissions[p.index()]))
                .color(sign)
                .small(),
        );
    }
}

/// The question before an extension that asks for permissions is
/// installed; and a frame now and then while a command runs.
pub(crate) fn windows(
    wb: &mut Workbench,
    ctx: &egui::Context,
    t: &'static Strings,
    colors: &Palette,
) {
    if wb.extensions.is_running() {
        ctx.request_repaint_after(Duration::from_millis(30));
    }
    let Some(package) = &wb.extensions.asking else {
        return;
    };
    let m = &package.manifest;
    let locale = code(wb.settings.locale());
    let mut answer = None;
    let modal = egui::Modal::new(Id::unique("vyron-extension-ask")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.heading(fill(t.ext_ask_title, &[&m.name_in(locale)]));
        ui.label(
            RichText::new(format!("{} · {}", m.id, m.version))
                .color(colors.text_muted)
                .small(),
        );
        ui.add_space(6.0);
        ui.label(m.description_in(locale));
        ui.add_space(8.0);
        ui.label(t.ext_ask_lead);
        ui.add_space(4.0);
        permissions(ui, &m.permissions_sorted(), colors, t);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(t.ext_allow).strong()).clicked() {
                answer = Some(true);
            }
            if ui.button(t.cancel).clicked() {
                answer = Some(false);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    if let Some(yes) = answer {
        let Some(package) = wb.extensions.asking.take() else {
            return;
        };
        if yes {
            wb.install_extension(&package);
        }
    }
}
