//! The extensions in the window: their view in the left sidebar, the
//! question before one is installed, their commands in the palette, and
//! running them on the document.

pub mod alone;
pub mod service;
pub mod shown;

use egui::{RichText, Ui};
use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use vyron_core::i18n::{Locale, Strings, fill};
use vyron_extensions::{
    BadSignature, Entry, Index, InstallError, Library, Manifest, OnlineError, Package, Permission,
    Reply, RunError, Service, Signer,
};
use vyron_filesystem::project::Job;
use vyron_filesystem::{DocumentId, TextVersion};
use vyron_panel::chrome;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::task::Task;

/// The most text an extension is given: past it, the document is not.
pub const MOST_TEXT: usize = 4 << 20;

/// The most lines kept of the log of an extension.
pub const MOST_LOG_LINES: usize = 200;

/// The extensions of the window.
#[derive(Default)]
pub struct Extensions {
    /// Those installed; none without a data folder.
    pub library: Option<Library>,
    /// The catalog, read the first time it is shown.
    pub catalog: Option<Vec<Package>>,
    /// Its modules being compiled, beside the interface.
    pub catalog_job: Option<Job<Vec<Package>>>,
    /// An extension of a folder being read and compiled, beside the
    /// interface, before it is offered.
    pub checking: Option<Job<Result<Package, InstallError>>>,
    /// An extension waiting for its permissions to be granted.
    pub asking: Option<Package>,
    /// An extension that was refused, for the one installed is from another.
    pub refused: Option<Refused>,
    /// An extension whose data the person asked to erase, by its id, and
    /// whether it is uninstalled with them: asked before.
    pub erasing: Option<(String, bool)>,
    /// Where the catalog online is read.
    pub online_url: String,
    /// The catalog online, once asked for: its index, or why it could not
    /// be read.
    pub online: Option<Result<Index, String>>,
    /// The catalog online being read, beside the interface.
    pub online_job: Option<Job<Result<Index, String>>>,
    /// An extension of the catalog online being downloaded and checked,
    /// beside the interface: its id.
    pub downloading: Option<(String, Job<Result<Package, OnlineError>>)>,
    /// A command running.
    pub running: Option<Running>,
    /// What they do by themselves, when a file is opened or saved.
    pub alone: alone::Alone,
    /// The panels they show beside the code.
    pub shown: shown::Shown,
    /// How they talk to their services.
    pub services: service::Services,
    /// What each extension logged, by its id, the last lines: shown in its
    /// card, whatever came of its commands.
    pub logs: HashMap<String, VecDeque<String>>,
}

/// An extension refused: whoever made it is not who made the one installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// Its name.
    pub name: String,
    /// Who answers for the one installed.
    pub there: Signer,
    /// Who answers for the one refused.
    pub new: Signer,
}

/// A command of an extension that runs.
pub struct Running {
    /// The extension, by its id.
    pub id: String,
    /// The command, by its name.
    pub name: String,
    /// The document it was run on, its version then, and what its answer
    /// replaces.
    pub target: Option<(DocumentId, TextVersion, Range<usize>)>,
    /// Whether it was run from the panel of the extension.
    pub from_panel: bool,
    /// Whether it only describes the panel again, for another language.
    pub again: bool,
    /// The project open when it was asked for: its panel speaks of it.
    pub root: Option<std::path::PathBuf>,
    /// When it was asked for.
    pub since: std::time::Instant,
    /// Its answer and what it logged, once it ends.
    pub answer: Task<(Result<Reply, RunError>, Vec<String>)>,
}

/// A command an extension adds, for the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtCommand {
    /// The extension.
    pub extension: String,
    /// The command, by its id in the manifest.
    pub command: String,
    /// The name of the extension.
    pub name: String,
    /// The title of the command.
    pub title: String,
}

impl Extensions {
    /// The extensions installed under a data folder.
    pub fn open(folder: Option<&std::path::Path>) -> Extensions {
        Extensions {
            library: folder.map(Library::open),
            ..Extensions::default()
        }
    }

    /// Whether a command runs.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Whether a command of this extension runs, asked for or by itself.
    pub fn runs(&self, id: &str) -> bool {
        let alone = self.alone.now.as_ref().map(|now| &now.running);
        let mut running = self.running.iter().chain(alone);
        running.any(|running| running.id == id)
    }

    /// Whether modules are being compiled, or downloaded: the catalog, an
    /// extension of a folder, the catalog online or one of its extensions.
    pub fn compiling(&self) -> bool {
        self.catalog_job.is_some()
            || self.checking.is_some()
            || self.online_job.is_some()
            || self.downloading.is_some()
    }

    /// The commands of the extensions turned on, in a language.
    pub fn commands(&self, locale: Locale) -> Vec<ExtCommand> {
        let Some(library) = &self.library else {
            return Vec::new();
        };
        library
            .list
            .iter()
            .filter(|e| e.enabled)
            .flat_map(|e| {
                let seen = e.manifest.commands.iter().filter(|c| c.palette);
                seen.map(|c| ExtCommand {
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
pub fn code(locale: Locale) -> &'static str {
    match locale {
        Locale::Fr => "fr",
        Locale::En => "en",
        Locale::Es => "es",
    }
}

/// Why a command failed, for people.
pub fn reason(error: &RunError, t: &Strings) -> String {
    match error {
        RunError::TooLong => t.ext_too_long.to_owned(),
        RunError::TooMuchMemory => t.ext_too_much_memory.to_owned(),
        RunError::Refused(p) => fill(t.ext_refused, &[&t.ext_permissions[p.index()]]),
        RunError::Invalid(e) => fill(t.ext_invalid, &[e]),
        RunError::Crashed(e) | RunError::Program(e) => fill(t.ext_crashed, &[e]),
        RunError::Kept(e) => fill(t.ext_run_kept, &[e]),
        RunError::Panel(e) => fill(t.ext_run_panel, &[e]),
        RunError::Secret => t.ext_run_secret.to_owned(),
        RunError::Modified => t.ext_modified.to_owned(),
        RunError::Api { .. } => fill(t.ext_invalid, &[&error.to_string()]),
    }
}

/// Why an extension cannot be installed, for people.
pub fn install_reason(error: &InstallError, t: &Strings) -> String {
    match error {
        InstallError::Signature(BadSignature::Changed) => t.ext_sign_changed.to_owned(),
        InstallError::Signature(BadSignature::Format(_)) => t.ext_sign_format.to_owned(),
        InstallError::Signature(BadSignature::Unreadable(why)) => fill(t.ext_sign_unread, &[why]),
        other => other.to_string(),
    }
}

/// Who answers for an extension, in a few words.
pub fn signed_by(signer: &Signer, t: &Strings) -> String {
    match signer {
        Signer::Nobody => t.ext_sign_none.to_owned(),
        Signer::Vyron => t.ext_sign_vyron.to_owned(),
        Signer::Author(key) => fill(t.ext_sign_key, &[key]),
    }
}

/// Who answers for an extension about to be installed, and what it is worth.
pub fn origin(ui: &mut Ui, package: &Package, colors: &Palette, t: &Strings) {
    let nobody = package.signer == Signer::Nobody;
    let (icon, color) = match nobody {
        true => (icons::WARNING, colors.warning),
        false => (icons::PASS, colors.text),
    };
    let who = format!("{icon} {}", signed_by(&package.signer, t));
    ui.label(RichText::new(who).color(color));
    // VYRON answers for what is in its catalog, whoever signed it.
    let lead = match nobody {
        true => t.ext_sign_none_lead,
        false if package.vouched => return,
        false => t.ext_sign_key_lead,
    };
    ui.label(RichText::new(lead).color(colors.text_muted).small());
}

/// That an extension was refused, for the one installed is from another;
/// whether it was closed.
pub fn refused(ui: &mut Ui, refused: &Refused, colors: &Palette, t: &Strings) -> bool {
    ui.label(t.ext_other_lead);
    ui.add_space(6.0);
    for (line, signer) in [
        (t.ext_other_there, &refused.there),
        (t.ext_other_new, &refused.new),
    ] {
        ui.label(fill(line, &[&signed_by(signer, t)]));
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t.ext_other_how).color(colors.text_muted));
    ui.add_space(12.0);
    ui.button(t.close).clicked()
}

/// What a click in the view asks for.
pub enum Act {
    /// Install this extension of the catalog.
    Install(Box<Package>),
    /// Uninstall this extension, by its id.
    Uninstall(String),
    /// Turn this extension on or off.
    Enable(String, bool),
    /// Install an extension from a folder.
    FromFolder,
    /// Erase what this extension keeps.
    Erase(String),
    /// Let this extension run by itself again.
    Resume(String),
    /// Give, change or forget the key of the service of this extension.
    Key(String),
    /// Show the panel of this extension.
    Show(String),
    /// Clear what this extension logged.
    ClearLog(String),
    /// Read the catalog online.
    LookOnline,
    /// Download this extension of the catalog online, and offer it.
    Download(Box<Entry>),
}

/// What an extension logged, folded under its count, the last line last;
/// whether it was asked to be cleared.
pub fn log(ui: &mut Ui, id: &str, lines: &VecDeque<String>, colors: &Palette, t: &Strings) -> bool {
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

/// What an extension keeps, by its size; whether it was asked to be erased.
pub fn kept(ui: &mut Ui, size: u64, may_erase: bool, colors: &Palette, t: &Strings) -> bool {
    let text = fill(t.ext_kept, &[&t.size(size)]);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text).color(colors.text_muted).small());
        may_erase && ui.small_button(t.ext_kept_erase).clicked()
    })
    .inner
}

/// That an extension no longer runs by itself, and why; whether it was asked
/// to be taken back.
pub fn aside(ui: &mut Ui, why: &str, colors: &Palette, t: &Strings) -> bool {
    let text = format!("{} {}", icons::WARNING, fill(t.ext_aside, &[&why]));
    ui.add(egui::Label::new(RichText::new(text).color(colors.warning).small()).wrap());
    ui.small_button(t.ext_aside_resume).clicked()
}

/// A line that says something is being done, with a spinner.
pub fn busy(ui: &mut Ui, text: &str, colors: &Palette) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0).color(colors.accent));
        ui.label(RichText::new(text).color(colors.text_muted));
    });
}

/// A framed card holding `body`, one per extension.
pub fn card(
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
pub fn header(ui: &mut Ui, m: &Manifest, locale: &str, colors: &Palette, t: &Strings) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(icons::EXTENSIONS).color(colors.accent));
        ui.label(RichText::new(m.name_in(locale)).strong().color(colors.text));
        ui.label(
            RichText::new(format!("{} · API {}", m.version, m.api))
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

/// The host of an address: what is shown of where the catalog online is.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// An extension of the catalog online, before it is downloaded: its name,
/// its version, who made it and what it does.
pub fn entry(ui: &mut Ui, e: &Entry, locale: &str, colors: &Palette, t: &Strings) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(icons::EXTENSIONS).color(colors.accent));
        ui.label(RichText::new(e.name_in(locale)).strong().color(colors.text));
        ui.label(
            RichText::new(format!("{} · API {}", e.version, e.api))
                .color(colors.text_muted)
                .small(),
        );
    });
    if !e.author.is_empty() {
        ui.label(
            RichText::new(fill(t.ext_by, &[&e.author]))
                .color(colors.text_muted)
                .small(),
        );
    }
    let description = e.description_in(locale);
    if !description.is_empty() {
        ui.label(RichText::new(description).color(colors.text));
    }
}

/// What it does, what it may do, its commands.
pub fn describe(ui: &mut Ui, m: &Manifest, locale: &str, colors: &Palette, t: &Strings) {
    let description = m.description_in(locale);
    if !description.is_empty() {
        ui.label(RichText::new(description).color(colors.text));
    }
    ui.add_space(4.0);
    let service = m.service.as_ref();
    permissions(ui, &m.permissions_sorted(), service, colors, t);
    ui.label(
        RichText::new(match m.commands.iter().filter(|c| c.palette).count() {
            1 => t.ext_command_one.to_owned(),
            n => fill(t.ext_commands, &[&n]),
        })
        .color(colors.text_muted)
        .small(),
    );
}

/// The permissions, one a line, or that it has none; and the address of the
/// service it talks to.
pub fn permissions(
    ui: &mut Ui,
    list: &[Permission],
    service: Option<&Service>,
    colors: &Palette,
    t: &Strings,
) {
    if list.is_empty() {
        ui.label(
            RichText::new(format!("{} {}", icons::PASS, t.ext_no_permission))
                .color(colors.success)
                .small(),
        );
    }
    for p in list {
        let sign = match p {
            Permission::EditorWrite
            | Permission::ProjectRead
            | Permission::OnOpen
            | Permission::OnSave
            | Permission::Service => colors.warning,
            _ => colors.text_muted,
        };
        ui.label(
            RichText::new(format!("{} {}", icons::DOT, t.ext_permissions[p.index()]))
                .color(sign)
                .small(),
        );
    }
    // All of the address, and not its server alone: it is what is agreed to.
    if let Some(service) = service {
        ui.add(egui::Label::new(RichText::new(service.address.to_string()).monospace()).wrap());
        ui.label(
            RichText::new(t.ext_service_leaves)
                .color(colors.text_muted)
                .small(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use std::path::Path;
    use vyron_extensions::Sandbox;
    use vyron_panel::fake::Fake;

    #[test]
    fn a_card_says_what_an_extension_is_may_do_and_logged() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/stats");
        let package = Package::from_folder(&Sandbox::new(), &source).expect("the extension");
        let data = Folder::with(&[]);
        let mut view = Extensions::open(Some(&data.0));
        let library = view.library.as_mut().expect("a library");
        library.install(&package).expect("installed");
        let id = package.manifest.id.clone();
        let lines = ["12 words", "3 lines"].map(str::to_owned);
        view.logs.insert(id.clone(), lines.into());
        view.online = Some(Ok(Index::of(&[package])));

        let mut stage = Stage::with(Fake::default(), view, |ui, v, _, t, colors| {
            let mut act = None;
            let locale = code(Locale::En);
            for e in &v.library.as_ref().expect("a library").list {
                let id = &e.manifest.id;
                card(ui, colors, id, |ui| {
                    header(ui, &e.manifest, locale, colors, t);
                    describe(ui, &e.manifest, locale, colors, t);
                    let mut on = e.enabled;
                    if ui.checkbox(&mut on, t.ext_enabled).changed() {
                        act = Some(Act::Enable(id.clone(), on));
                    }
                    if let Some(lines) = v.logs.get(id)
                        && log(ui, id, lines, colors, t)
                    {
                        act = Some(Act::ClearLog(id.clone()));
                    }
                });
            }
            for c in v.commands(Locale::Fr) {
                ui.label(format!("> {} · {}", c.name, c.title));
            }
            match act {
                Some(Act::Enable(id, on)) => {
                    let library = v.library.as_mut().expect("a library");
                    library.set_enabled(&id, on).expect("kept");
                }
                Some(Act::ClearLog(id)) => drop(v.logs.remove(&id)),
                _ => {}
            }
            false
        });
        stage.assert_shows(&[
            "Text statistics",
            "1.0.0 · API 1.0",
            "by VYRON",
            "Counts the words, lines and characters",
            "Read the text of the editor",
            "Show messages",
            "One command in the palette",
            "Log · 2 lines",
            "> Statistiques du texte · Compter les mots",
        ]);
        // Only what it asks for.
        stage.assert_hides(&["Change the text of the editor", "No permission", "12 words"]);

        stage.click("Log · 2 lines");
        stage.assert_shows(&["12 words", "3 lines"]);
        stage.click("Clear the log");
        assert!(stage.view().logs.is_empty());
        stage.assert_hides(&["Log ·", "12 words"]);

        // Turned off, its command leaves the palette, for good.
        stage.click("Enabled");
        stage.assert_hides(&["Compter les mots"]);
        assert!(!Library::open(&data.0).list[0].enabled);
    }

    #[test]
    fn the_catalog_online_and_the_failures_are_told_in_words() {
        let text = r#"{
            "id": "nora.sort", "version": "2.1.0", "api": "1.0", "name": "Sort",
            "names": {"es": "Ordenar"}, "description": "Sorts the lines.",
            "descriptions": {"es": "Ordena las líneas."}, "author": "Nora Petit",
            "manifest": {"path": "m", "sha256": "", "size": 1},
            "module": {"path": "w", "sha256": "", "size": 1}
        }"#;
        let e: Entry = serde_json::from_str(text).expect("an entry");
        let mut stage = Stage::with(Fake::default(), Locale::En, move |ui, l, _, _, colors| {
            let t = l.strings();
            entry(ui, &e, code(*l), colors, t);
            permissions(ui, &[], None, colors, t);
            for error in [
                RunError::Refused(Permission::ProjectRead),
                RunError::Crashed("unreachable".into()),
                RunError::Program("main.ry:3:7: division by zero".into()),
            ] {
                ui.label(reason(&error, t));
            }
            false
        });
        stage.assert_shows(&[
            "Sort",
            "2.1.0 · API 1.0",
            "by Nora Petit",
            "Sorts the lines.",
            "No permission: it sees nothing of your files.",
            "it has no permission to “Read the files of the project”.",
            "it stopped on an error (unreachable).",
            "it stopped on an error (main.ry:3:7: division by zero).",
        ]);
        *stage.view() = Locale::Es;
        stage.draw();
        stage.assert_shows(&["Ordenar", "Ordena las líneas.", "unreachable"]);
        stage.assert_hides(&["Sorts", "No permission", "it stopped"]);
    }
}
