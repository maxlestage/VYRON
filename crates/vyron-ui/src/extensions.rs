//! The extensions in the window: their view in the left sidebar, the
//! question before one is installed, their commands in the palette, and
//! running them on the document.

mod alone;
mod found;
mod key;
mod panel;
pub(crate) mod step;

pub(crate) use panel::panel;

use crate::chrome::{self, icon_button, section_title};
use crate::document::Document;
use crate::icons;
use crate::look::{Palette, mix};
use crate::workbench::{LeftView, Workbench};
use egui::{Id, RichText, Ui, WidgetInfo};
use std::ops::Range;
use std::time::{Duration, Instant};
use vyron_core::i18n::{Strings, fill};
use vyron_core::log::Level;
use vyron_extensions::api::{Api, Side};
use vyron_extensions::{
    API, Change, Entry, Index, InstallError, Installed, Library, Manifest, Moment, OnlineError,
    Package, Permission, Pressed, Reply, Request, RunError, Signer, Unmet, Withdrawn, catalog,
    online,
};
use vyron_filesystem::project::Job;
use vyron_panel::task::{Ended, Task};
pub use vyron_panels::extensions::*;

/// A command at work: its answer, and what it logged.
type Work = Task<(Result<Reply, RunError>, Vec<String>)>;

impl Workbench {
    /// Shows the extensions in the left sidebar.
    pub(crate) fn show_extensions(&mut self) {
        self.layout.left = LeftView::Extensions;
        if !self.config.settings.layout.left_sidebar {
            self.change_settings(|s| s.layout.left_sidebar = true);
        }
    }

    /// Asks for a folder and offers to install the extension in it.
    pub(crate) fn install_extension_from_folder(&mut self) {
        let t = self.strings();
        let Some(library) = &self.app.extensions.library else {
            self.say(Level::Warn, t.ext_no_place.to_owned());
            return;
        };
        let locale = code(self.config.settings.locale());
        let sandbox = library.sandbox.clone().speaking(locale);
        let Some(folder) = self.dialogs.open_folder(None) else {
            return;
        };
        // Compiling a module takes a while: it is done beside the
        // interface, and offered once checked.
        self.app.extensions.checking = Some(Job::start(
            move |_| Package::from_folder(&sandbox, &folder),
            self.waker(),
        ));
    }

    /// Reads the catalog beside the interface, the first time it is shown.
    fn read_catalog(&mut self) {
        if self.app.extensions.catalog.is_some() || self.app.extensions.catalog_job.is_some() {
            return;
        }
        let Some(library) = &self.app.extensions.library else {
            return;
        };
        let sandbox = library.sandbox.clone();
        self.app.extensions.catalog_job = Some(Job::start(
            move |_| {
                catalog(&sandbox)
                    .into_iter()
                    .filter_map(|p| p.map_err(|e| tracing::error!("catalog: {e}")).ok())
                    .collect()
            },
            self.waker(),
        ));
    }

    /// Looks for newer versions of what is installed when VYRON looks for one
    /// of its own, if the settings allow it: nothing is asked for when there
    /// is no extension, and nothing is downloaded without a click.
    pub(crate) fn extensions_look(&mut self) {
        let Some(first) = self.app.updates.first_check() else {
            return;
        };
        let view = &mut self.app.extensions;
        let library = view.library.as_ref();
        let Some(library) = library.filter(|l| l.list.iter().any(|e| !e.modified)) else {
            return;
        };
        if !self.config.settings.updates.check || view.online_job.is_some() {
            return;
        }
        let next = *view.next_look.get_or_insert_with(|| Instant::now() + first);
        let wait = next.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            if let Some(ctx) = self.repaint.get() {
                ctx.request_repaint_after(wait);
            }
            return;
        }
        view.next_look = Some(Instant::now() + crate::updates::EVERY);
        // Those that come with VYRON are made ready only when one is newer.
        let here = vyron_extensions::catalog::is_newer(library);
        view.by_itself = true;
        if here {
            self.read_catalog();
        }
        self.read_online();
    }

    /// Says once that extensions were taken back from the catalog, and why.
    /// They are left as they are: only the person turns one off.
    fn tell_taken_back(&mut self) -> bool {
        let locale = code(self.config.settings.locale());
        let view = &mut self.app.extensions;
        let found: Vec<(String, String, String, String)> = view
            .taken_back()
            .map(|(m, back)| {
                let name = m.name_in(locale).to_owned();
                let why = back.why_in(locale).to_owned();
                (m.id.clone(), m.version.to_string(), name, why)
            })
            .collect();
        let new = |(id, version, ..): &(String, String, String, String)| {
            view.told_back.get(id) != Some(version)
        };
        if !found.iter().any(new) {
            return false;
        }
        view.told_back = found
            .iter()
            .map(|(id, version, ..)| (id.clone(), version.clone()))
            .collect();
        let t = self.strings();
        let text = match found.as_slice() {
            [(_, _, name, why)] => fill(t.ext_back_one, &[name, why]),
            several => fill(t.ext_back_many, &[&several.len()]),
        };
        self.say(Level::Warn, text);
        true
    }

    /// Says once that extensions have a newer version.
    fn tell_newer_extensions(&mut self) {
        let locale = code(self.config.settings.locale());
        let view = &mut self.app.extensions;
        let found: Vec<(String, String, String)> = view
            .updates()
            .map(|(e, version)| {
                let name = e.manifest.name_in(locale).to_owned();
                (e.manifest.id.clone(), name, version)
            })
            .collect();
        let new = |(id, _, version): &(String, String, String)| view.told.get(id) != Some(version);
        if !found.iter().any(new) {
            return;
        }
        view.told = found
            .iter()
            .map(|(id, _, version)| (id.clone(), version.clone()))
            .collect();
        let t = self.strings();
        let text = match found.as_slice() {
            [(_, name, version)] => fill(t.ext_newer_one, &[name, version]),
            several => fill(t.ext_newer_many, &[&several.len()]),
        };
        self.say(Level::Info, text);
    }

    /// Reads the catalog online at the wish of the person.
    pub(crate) fn look_online(&mut self) {
        self.app.extensions.by_itself = false;
        self.read_online();
    }

    /// Reads the catalog online, beside the interface.
    fn read_online(&mut self) {
        if self.app.extensions.online_job.is_some() {
            return;
        }
        let url = self.app.extensions.online_url.clone();
        self.app.extensions.online_job = Some(Job::start(
            move |_| Index::fetch(&url, &online::http_get).map_err(|e| e.to_string()),
            self.waker(),
        ));
    }

    /// Downloads an extension of the catalog online beside the interface,
    /// checks it, then offers it as one of a folder.
    pub(crate) fn download_extension(&mut self, entry: Entry) {
        if self.app.extensions.downloading.is_some() {
            return;
        }
        let Some(library) = &self.app.extensions.library else {
            return;
        };
        let locale = code(self.config.settings.locale());
        let sandbox = library.sandbox.clone().speaking(locale);
        let url = self.app.extensions.online_url.clone();
        let id = entry.id.clone();
        let job = Job::start(
            move |_| entry.download(&sandbox, &url, &online::http_get),
            self.waker(),
        );
        self.app.extensions.downloading = Some((id, job));
    }

    /// Takes the modules compiled beside the interface, if they are.
    fn extensions_compiled(&mut self) {
        if let Some(index) = self
            .app
            .extensions
            .online_job
            .as_ref()
            .and_then(Job::answer)
        {
            self.app.extensions.online_job = None;
            if let Err(e) = &index {
                tracing::warn!("catalog online: {e}");
            }
            // Looked for by itself, a network that fails says nothing.
            if index.is_ok() || !self.app.extensions.by_itself {
                self.app.extensions.online = Some(index);
            }
            // What was taken back first: a newer version is seen in its card.
            if self.app.extensions.by_itself && !self.tell_taken_back() {
                self.tell_newer_extensions();
            }
        }
        if let Some(downloaded) = self
            .app
            .extensions
            .downloading
            .as_ref()
            .and_then(|(id, job)| Some((id.clone(), job.answer()?)))
        {
            self.app.extensions.downloading = None;
            let (id, downloaded) = downloaded;
            match downloaded {
                Ok(package) => self.offer_extension(package),
                Err(OnlineError::Install(e)) => self.not_installed(Some(&id), &e),
                Err(e) => self.not_brought(Some(&id), &e.to_string()),
            }
        }
        if let Some(list) = self
            .app
            .extensions
            .catalog_job
            .as_ref()
            .and_then(Job::answer)
        {
            self.app.extensions.catalog = Some(list);
            self.app.extensions.catalog_job = None;
            if self.app.extensions.by_itself {
                self.tell_newer_extensions();
            }
        }
        if let Some(checked) = self.app.extensions.checking.as_ref().and_then(Job::answer) {
            self.app.extensions.checking = None;
            match checked {
                Ok(package) => self.offer_extension(package),
                Err(e) => self.not_installed(None, &e),
            }
        }
    }

    /// Says why an extension was not installed: which, if it is known.
    fn not_installed(&mut self, id: Option<&str>, why: &InstallError) {
        let why = install_reason(why, self.strings());
        self.not_brought(id, &why);
    }

    /// Says it with the reason in words; and, when another version of it is
    /// there, that this one stays.
    fn not_brought(&mut self, id: Option<&str>, why: &str) {
        let t = self.strings();
        let locale = code(self.config.settings.locale());
        let library = self.app.extensions.library.as_ref();
        let there = library.zip(id).and_then(|(library, id)| library.get(id));
        let text = match there {
            Some(e) => {
                let (name, version) = (e.manifest.name_in(locale), &e.manifest.version);
                let why = why.trim_end_matches('.');
                fill(t.ext_update_error, &[&name, &why, version])
            }
            None => fill(t.ext_install_error, &[&why]),
        };
        self.say(Level::Error, text);
    }

    /// Says that an extension was refused, for the one installed is from
    /// another, in a window of its own: it may be an attack.
    fn refuse_extension(&mut self, package: &Package, there: Signer, new: Signer) {
        let locale = code(self.config.settings.locale());
        let name = package.manifest.name_in(locale).to_owned();
        let title = fill(self.strings().ext_other_title, &[&name]);
        self.say(Level::Warn, title);
        self.app.extensions.refused = Some(Refused { name, there, new });
    }

    /// What was not done with an extension that misses others.
    fn need_title(&self, package: &Package) -> &'static str {
        let library = self.app.extensions.library.as_ref();
        let there = library.and_then(|library| library.get(&package.manifest.id));
        match there {
            Some(_) => self.strings().ext_need_update,
            None => self.strings().ext_need_title,
        }
    }

    /// Says what an extension misses of the others, in a window that installs
    /// what a catalog has of it.
    fn misses(&mut self, package: Package, list: Vec<Unmet>) {
        let locale = code(self.config.settings.locale());
        let title = self.need_title(&package);
        let title = fill(title, &[&package.manifest.name_in(locale)]);
        self.say(Level::Warn, title);
        self.app.extensions.missing = Some(Missing { package, list });
    }

    /// Installs an extension, once its permissions are granted: asked
    /// for when it wants one it was not given before, or when what is
    /// installed was modified.
    pub(crate) fn offer_extension(&mut self, package: Package) {
        let library = self.app.extensions.library.as_ref();
        if let Some(Err(InstallError::Another { there, new })) =
            library.map(|library| library.may_install(&package))
        {
            return self.refuse_extension(&package, there, new);
        }
        let offered = self.app.extensions.catalog.iter().flatten();
        let offered: Vec<&Manifest> = offered.map(|p| &p.manifest).collect();
        let unmet = library.map(|library| library.unmet(&package.manifest, &offered));
        if let Some(list) = unmet.filter(|list| !list.is_empty()) {
            return self.misses(package, list);
        }
        let there = library
            .and_then(|l| l.get(&package.manifest.id))
            // What a modified extension says it was given is not believed.
            .filter(|e| !e.modified);
        let granted = there
            .map(|e| e.manifest.permissions_sorted())
            .unwrap_or_default();
        // Another address, or another way to send the key, is agreed to again.
        let service = there.and_then(|e| e.manifest.service.as_ref());
        let elsewhere =
            package.manifest.service.is_some() && package.manifest.service.as_ref() != service;
        let asks_more = package
            .manifest
            .permissions_sorted()
            .iter()
            .any(|p| !granted.contains(p));
        // Whose it is, is told once: when it comes, then when it changes.
        let unknown = !package.vouched
            && there.is_none_or(|there| {
                there.signer == Signer::Nobody && package.signer != Signer::Nobody
            });
        let back = self.app.extensions.withdrawn(&package.manifest).is_some();
        if asks_more || elsewhere || unknown || back {
            self.app.extensions.asking = Some(package);
        } else {
            self.install_extension(&package);
        }
    }

    /// Installs an extension now.
    pub(crate) fn install_extension(&mut self, package: &Package) {
        let t = self.strings();
        let Some(library) = &mut self.app.extensions.library else {
            self.say(Level::Warn, t.ext_no_place.to_owned());
            return;
        };
        let m = &package.manifest;
        let name = m.name_in(code(self.config.settings.locale()));
        let before = library.get(&m.id).map(|e| e.manifest.clone());
        let done = library.install(package);
        self.app.extensions.alone.resume(&m.id);
        self.app.extensions.shown.close(&m.id);
        self.forget_found_by(Some(&m.id));
        self.bring_themes();
        match done {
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
            Err(InstallError::Newer) => return self.extensions_newer(),
            Err(InstallError::Another { there, new }) => {
                return self.refuse_extension(package, there, new);
            }
            Err(InstallError::Needs(list)) => return self.misses(package.clone(), list),
            Err(e) => return self.not_installed(Some(&m.id), &e),
        }
        self.key_of_installed(before.as_ref(), m);
        // The one that was waiting for it, unless it was not this one.
        let next = self.app.extensions.next.take();
        if let Some(next) = next.filter(|next| next.manifest.needs.contains_key(&m.id)) {
            self.offer_extension(next);
        }
    }

    /// Says that a newer VYRON wrote the list of the extensions, if it did.
    pub(crate) fn extensions_newer(&mut self) {
        let library = self.app.extensions.library.as_ref();
        if let Some(file) = library.and_then(|l| l.newer.clone()) {
            self.tell_newer(&file);
        }
    }

    /// Removes an extension, once it is agreed to: asked when it keeps
    /// something, or when others need it.
    pub(crate) fn ask_to_uninstall(&mut self, id: &str) {
        let library = self.app.extensions.library.as_ref();
        let asks =
            |l: &Library| l.get(id).is_some_and(|e| e.kept > 0) || l.needed_by(id).next().is_some();
        if library.is_some_and(asks) {
            self.app.extensions.erasing = Some((id.to_owned(), true));
        } else {
            self.uninstall_extension(id);
        }
    }

    /// Erases what an extension keeps: it was agreed to.
    fn erase_kept(&mut self, id: &str) {
        let t = self.strings();
        let locale = code(self.config.settings.locale());
        let Some(library) = &mut self.app.extensions.library else {
            return;
        };
        let name = library.get(id).map(|e| e.manifest.name_in(locale));
        let name = name.unwrap_or(id).to_owned();
        match library.erase_kept(id) {
            Ok(()) => self.say(Level::Info, fill(t.ext_erased, &[&name])),
            Err(e) => self.say(Level::Error, e.to_string()),
        }
    }

    /// Removes an extension.
    pub(crate) fn uninstall_extension(&mut self, id: &str) {
        let t = self.strings();
        let Some(library) = &mut self.app.extensions.library else {
            return;
        };
        let name = library
            .get(id)
            .map(|e| {
                e.manifest
                    .name_in(code(self.config.settings.locale()))
                    .to_owned()
            })
            .unwrap_or_default();
        let manifest = library.get(id).map(|e| e.manifest.clone());
        match library.uninstall(id) {
            Ok(()) => {
                if let Some(manifest) = manifest {
                    self.forget_extension_key(&manifest);
                }
                self.app.extensions.shown.close(id);
                self.forget_found_by(Some(id));
                self.bring_themes();
                self.say(Level::Info, fill(t.ext_done_removed, &[&name]));
            }
            Err(InstallError::Newer) => self.extensions_newer(),
            Err(e) => self.say(Level::Error, e.to_string()),
        }
    }

    /// Turns an extension on or off.
    pub(crate) fn enable_extension(&mut self, id: &str, enabled: bool) {
        self.forget_found_by(Some(id));
        self.app.extensions.alone.resume(id);
        self.app.extensions.shown.close(id);
        if let Some(library) = &mut self.app.extensions.library
            && let Err(e) = library.set_enabled(id, enabled)
        {
            match e {
                InstallError::Newer => self.extensions_newer(),
                e => self.say(Level::Error, e.to_string()),
            }
        }
        self.bring_themes();
    }

    /// Puts the themes of the extensions that are turned on beside those of
    /// VYRON and of the person, and takes away those of the others. The theme
    /// chosen stays written in the settings: it comes back with its extension.
    pub(crate) fn bring_themes(&mut self) {
        let themes = &mut self.config.themes;
        themes.leave_brought();
        let locale = code(self.config.settings.locale());
        let library = self.app.extensions.library.iter();
        let all = library.flat_map(|library| &library.list);
        for extension in all.filter(|e| e.enabled && !e.modified) {
            let name = extension.manifest.name_in(locale);
            if let Err((theme, why)) = themes.bring(&extension.manifest.themes, name) {
                tracing::debug!("the theme {theme:?} of {name}: {why}");
            }
        }
    }

    /// Runs a command of an extension on the active document: its
    /// selection, or, for one that changes it, the word at the caret when
    /// nothing is selected.
    pub(crate) fn run_extension(&mut self, id: &str, command: &str) {
        self.run_extension_from(id, command, None);
    }

    /// Runs a command of an extension as [`Workbench::run_extension`] does,
    /// with what was `pressed` when it is run from its panel.
    fn run_extension_from(&mut self, id: &str, command: &str, pressed: Option<Pressed>) {
        let t = self.strings();
        let Some(installed) = self
            .app
            .extensions
            .library
            .as_ref()
            .and_then(|l| l.get(id))
            .filter(|e| e.enabled)
        else {
            return;
        };
        if let Some(running) = &self.app.extensions.running {
            self.say(Level::Info, fill(t.ext_busy, &[&running.name]));
            return;
        }
        let writes = installed.manifest.may(Permission::EditorWrite);
        let mut target = None;
        let mut given = None;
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
            target = Some((doc.id, buffer.version(), range.clone()));
            given = Some((doc, range));
        }
        let mut request = self.extension_request(command, given);
        let from_panel = pressed.is_some();
        request.pressed = pressed;
        let Some((name, answer)) = self.start_extension(id, request, None) else {
            return;
        };
        self.app.extensions.running = Some(Running {
            from_panel,
            again: false,
            root: self.root_open(),
            id: id.to_owned(),
            command: command.to_owned(),
            name,
            target,
            since: Instant::now(),
            answer,
        });
    }

    /// The folder of the project open.
    fn root_open(&self) -> Option<std::path::PathBuf> {
        let tree = self.explorer.tree.as_ref();
        tree.map(|tree| tree.root().to_path_buf())
    }

    /// What a command is sent: a document, and the part of it to work on.
    fn extension_request(
        &self,
        command: &str,
        given: Option<(&Document, Range<usize>)>,
    ) -> Request {
        let mut request = Request {
            command: command.to_owned(),
            locale: code(self.config.settings.locale()).into(),
            ..Request::default()
        };
        if let Some((doc, range)) = given {
            let rope = doc.buffer.rope();
            request.language = doc.language.name().to_lowercase();
            request.selection = Some(rope.slice(range.start, range.end));
            if rope.len_chars() <= MOST_TEXT {
                request.text = Some(doc.buffer.text());
            }
            let root = self.explorer.tree.as_ref().map(|tree| tree.root());
            request.path = doc
                .path
                .as_ref()
                .map(|path| vyron_core::paths::shown(path, root).replace('\\', "/"));
        }
        request
    }

    /// Starts a command of an extension beside the interface, if it is
    /// installed and turned on: its name, and the work. Nothing leaves from one
    /// that runs by itself.
    fn start_extension(
        &mut self,
        id: &str,
        request: Request,
        alone: Option<Moment>,
    ) -> Option<(String, Work)> {
        let library = self.app.extensions.library.as_ref()?;
        let installed = library.get(id).filter(|e| e.enabled)?;
        let runner = installed.runner(&library.sandbox);
        let runner = runner.leaving_out(self.excluded_files());
        let services = &self.app.extensions.services;
        let runner = match alone {
            Some(moment) => runner.alone(moment),
            None => runner,
        };
        let caller = alone
            .is_none()
            .then_some(&installed.manifest)
            .and_then(|m| services.caller(m, || self.extension_keys()));
        let name = installed
            .manifest
            .name_in(code(self.config.settings.locale()))
            .to_owned();
        let keeps = installed.manifest.may(Permission::Storage);
        let project = self
            .explorer
            .tree
            .as_ref()
            .map(|tree| tree.root().to_path_buf());
        // What it keeps of a project follows it where it is moved.
        let known = project
            .as_deref()
            .filter(|_| keeps)
            .map(|root| self.identity_now(root));
        let work = Task::spawn("vyron-extension", &self.repaint, move |_| {
            let known = known.and_then(|known| known.wait());
            let runner = match caller {
                Some(caller) => runner.talking(caller.talk()),
                None => runner,
            };
            runner
                .in_project(known.map(|project| project.id.to_string()))
                .run_logged(project.as_deref(), request)
        });
        Some((name, work))
    }

    /// A command of an extension ended: what it logged is kept, whatever came
    /// of it. When it fails, that is what tells why.
    fn extension_ended(&mut self, running: &Running, logs: Vec<String>) {
        let extensions = &mut self.app.extensions;
        if let Some(library) = &mut extensions.library {
            library.look_at_kept(&running.id);
        }
        if logs.is_empty() {
            return;
        }
        let kept = extensions.logs.entry(running.id.clone()).or_default();
        for line in logs {
            tracing::info!("{}: {line}", running.name);
            kept.push_back(line);
        }
        while kept.len() > MOST_LOG_LINES {
            kept.pop_front();
        }
    }

    /// Takes the answer of the command running, if it came.
    pub(crate) fn extensions_poll(&mut self) {
        let root = self.root_open();
        if self.app.extensions.shown.stay_in(root.as_deref()) {
            self.forget_found_by(None);
        }
        self.found_poll();
        self.extensions_compiled();
        self.extensions_alone();
        self.extension_key_poll();
        let Some(running) = &mut self.app.extensions.running else {
            return;
        };
        let (result, logs) = match running.answer.poll() {
            Some(Ended::Done(answer)) => answer,
            None => return,
            Some(Ended::Lost) => (Err(RunError::Crashed("panic".into())), Vec::new()),
        };
        let Some(running) = self.app.extensions.running.take() else {
            return;
        };
        self.extension_ended(&running, logs);
        let t = self.strings();
        let reply = match result {
            Ok(reply) => reply,
            Err(e) => {
                let text = fill(t.ext_run_error, &[&running.name, &reason(&e, t)]);
                self.say(Level::Error, text);
                return;
            }
        };
        if let Some(panel) = reply.panel {
            self.show_extension_panel(&running, panel, true);
        }
        // Before the text changes: its lines are those of the text it read.
        self.show_found(&running, &reply.problems);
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
        self.say_found(&running.name, &reply.problems);
        if let Some(message) = reply.notify {
            self.say(Level::Info, format!("{} · {message}", running.name));
        }
    }
}

/// How long a command works before the status bar says so: most end sooner,
/// and a word that only blinks says nothing.
const SAID_AFTER: Duration = Duration::from_millis(400);

/// What the status bar says of the command running: the first one of an
/// extension written in Rythme takes seconds, once.
pub(crate) fn working(wb: &Workbench, ctx: &egui::Context, t: &Strings) -> Option<String> {
    let running = wb.app.extensions.running.as_ref()?;
    match SAID_AFTER.checked_sub(running.since.elapsed()) {
        Some(left) if !left.is_zero() => {
            ctx.request_repaint_after(left);
            None
        }
        _ => Some(fill(t.ext_working, &[&running.name])),
    }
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
    let locale = code(wb.config.settings.locale());
    if wb.app.extensions.library.is_none() {
        ui.label(RichText::new(t.ext_no_place).color(colors.text_muted));
        return;
    }
    wb.read_catalog();
    wb.app.extensions.look(ui.ctx().cumulative_frame_nr());
    let Some(library) = wb.app.extensions.library.as_ref() else {
        return;
    };
    let now = vyron_extensions::used::now();
    let checking = wb.app.extensions.checking.is_some();
    let reading = wb.app.extensions.catalog_job.is_some();
    egui::ScrollArea::vertical()
        .id_salt("vyron-extensions")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if checking {
                busy(ui, t.ext_checking, colors);
            }
            if let Some(file) = &library.newer {
                let why = fill(t.sf_kept_newer, &[&crate::trust::readable(file)]);
                let why = RichText::new(format!("{} {why}", icons::WARNING));
                ui.add(egui::Label::new(why.color(colors.warning)).wrap());
            }
            ui.add_space(4.0);
            section_title(ui, &fill(t.ext_installed, &[&library.list.len()]), colors);
            ui.add_space(4.0);
            if library.list.is_empty() {
                ui.label(RichText::new(t.ext_none).color(colors.text_muted));
            }
            // Those to update first: one does not look for them.
            let mut list: Vec<&Installed> = library.list.iter().collect();
            // Those taken back before them.
            list.sort_by_key(|e| {
                let view = &wb.app.extensions;
                (
                    view.withdrawn(&e.manifest).is_none(),
                    view.newer(e).is_none(),
                )
            });
            for e in list {
                let id = &e.manifest.id;
                card(ui, colors, ("vyron-ext", id), |ui| {
                    header(ui, &e.manifest, locale, colors, t);
                    let who = RichText::new(signed_by(&e.signer, t)).small();
                    ui.label(who.color(colors.text_muted));
                    describe(ui, &e.manifest, locale, colors, t);
                    used(ui, e, now, colors, t);
                    if let Some(lines) = wb.app.extensions.logs.get(id).filter(|l| !l.is_empty())
                        && log(ui, id, lines, colors, t)
                    {
                        act = Some(Act::ClearLog(id.clone()));
                    }
                    if let Some(why) = wb.app.extensions.alone.aside(id)
                        && aside(ui, why, colors, t)
                    {
                        act = Some(Act::Resume(id.clone()));
                    }
                    let runs = wb.app.extensions.runs(id);
                    if e.enabled && e.manifest.panel.is_some() {
                        ui.add_space(4.0);
                        let show = egui::Button::new(t.ext_panel_show);
                        if ui.add_enabled(!runs, show).clicked() {
                            act = Some(Act::Show(id.clone()));
                        }
                    }
                    let service = e.manifest.service.as_ref();
                    if service.is_some_and(|service| service.key.is_some()) && !e.modified {
                        ui.add_space(4.0);
                        if ui.button(t.ext_key).clicked() {
                            act = Some(Act::Key(id.clone()));
                        }
                    }
                    // Not while it runs: it would write it again.
                    if e.kept > 0 && kept(ui, e.kept, !runs, colors, t) {
                        act = Some(Act::Erase(id.clone()));
                    }
                    for unmet in library.unmet(&e.manifest, &[]) {
                        let text = wb.app.extensions.told(&unmet, locale, t);
                        let text = format!("{} {text}", icons::WARNING);
                        ui.label(RichText::new(text).color(colors.warning).small());
                    }
                    if let Some(back) = wb.app.extensions.withdrawn(&e.manifest) {
                        taken_back(ui, back, locale, colors, t);
                    }
                    if library.newer.is_none()
                        && let Some(new) = wb.app.extensions.newer(e)
                    {
                        ui.add_space(6.0);
                        let get = Get {
                            id,
                            name: e.manifest.name_in(locale),
                            label: fill(t.ext_update, &[&new.version()]),
                            waits: new.waits(),
                            // Not under a command that runs.
                            may: !runs,
                        };
                        if get.button(ui, wb, colors, t) {
                            act = Some(new.act());
                        }
                    }
                    let newer = library.newer.is_some();
                    if newer && !e.enabled {
                        // Nothing says what it is, and it cannot be changed.
                        return;
                    }
                    ui.add_space(6.0);
                    if e.modified {
                        ui.label(
                            RichText::new(format!("{} {}", icons::WARNING, t.ext_modified_card))
                                .color(colors.warning),
                        );
                        ui.add_space(4.0);
                    }
                    // On a line of its own when there is no room beside the switch.
                    let button = egui::TextStyle::Button;
                    let wide = |text: &str, ui: &mut Ui| {
                        let text = egui::WidgetText::from(text);
                        let endless = Some(egui::TextWrapMode::Extend);
                        let text = text.into_galley(ui, endless, f32::INFINITY, button.clone());
                        text.size().x + 2.0 * ui.spacing().button_padding.x
                    };
                    let wide = wide(t.ext_enabled, ui) + wide(t.ext_uninstall, ui) + 56.0;
                    let beside = wide <= ui.available_width();
                    let uninstall = |ui: &mut Ui| {
                        let uninstall = egui::Button::new(t.ext_uninstall).small();
                        ui.add_enabled(!runs, uninstall).clicked()
                    };
                    ui.horizontal(|ui| {
                        if e.modified {
                            // From the catalog, it is installed again as it
                            // came; from elsewhere, from its folder.
                            let from_catalog = wb
                                .app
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
                        if newer {
                            // On since before: it can only be turned off.
                            return;
                        }
                        if beside {
                            let end = egui::Layout::right_to_left(egui::Align::Center);
                            if ui.with_layout(end, |ui| uninstall(ui)).inner {
                                act = Some(Act::Uninstall(id.clone()));
                            }
                        }
                    });
                    if !beside && !newer && !e.modified && uninstall(ui) {
                        act = Some(Act::Uninstall(id.clone()));
                    }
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
            let mut catalog: Vec<&Package> = wb.app.extensions.catalog.iter().flatten().collect();
            // As they come, in each category.
            catalog.sort_by_key(|p| p.manifest.category());
            let mut last = None;
            for p in catalog {
                if wb.app.extensions.withdrawn(&p.manifest).is_some() {
                    continue;
                }
                let installed = library.get(&p.manifest.id);
                // A newer version of one that is there is offered in its card.
                if installed
                    .is_some_and(|e| !e.modified || e.manifest.version >= p.manifest.version)
                {
                    continue;
                }
                offered += 1;
                category(ui, &mut last, p.manifest.category(), colors, t);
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
            if let Some(online) = online_section(wb, ui, locale, colors, t) {
                act = Some(online);
            }
            ui.add_space(12.0);
            ui.label(RichText::new(t.ext_sdk).color(colors.text_muted).small());
        });
    match act {
        Some(Act::Install(p)) => {
            wb.app.extensions.next = None;
            wb.offer_extension(*p);
        }
        Some(Act::Uninstall(id)) => wb.ask_to_uninstall(&id),
        Some(Act::Erase(id)) => wb.app.extensions.erasing = Some((id, false)),
        Some(Act::Resume(id)) => wb.app.extensions.alone.resume(&id),
        Some(Act::Key(id)) => wb.ask_extension_key(&id),
        Some(Act::Show(id)) => wb.describe_extension_panel(&id),
        Some(Act::Enable(id, on)) => wb.enable_extension(&id, on),
        Some(Act::FromFolder) => {
            wb.app.extensions.next = None;
            wb.install_extension_from_folder();
        }
        Some(Act::ClearLog(id)) => {
            wb.app.extensions.logs.remove(&id);
        }
        Some(Act::LookOnline) => wb.look_online(),
        Some(Act::Download(entry)) => {
            wb.app.extensions.next = None;
            wb.download_extension(*entry);
        }
        Some(Act::Close) | None => {}
    }
}

/// The catalog online: a button until it is asked for, then what it has
/// that is not here yet.
fn online_section(
    wb: &Workbench,
    ui: &mut Ui,
    locale: &str,
    colors: &Palette,
    t: &Strings,
) -> Option<Act> {
    let mut act = None;
    ui.add_space(12.0);
    section_title(ui, t.ext_online, colors);
    ui.add_space(4.0);
    let look = |ui: &mut Ui, act: &mut Option<Act>| {
        ui.label(
            RichText::new(fill(
                t.ext_online_hint,
                &[&host(&wb.app.extensions.online_url)],
            ))
            .color(colors.text_muted)
            .small(),
        );
        ui.add_space(4.0);
        if ui
            .button(RichText::new(t.ext_online_look).strong())
            .clicked()
        {
            *act = Some(Act::LookOnline);
        }
    };
    if wb.app.extensions.online_job.is_some() {
        busy(ui, t.ext_online_reading, colors);
        return None;
    }
    let index = match &wb.app.extensions.online {
        None => {
            look(ui, &mut act);
            return act;
        }
        Some(Err(e)) => {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    icons::WARNING,
                    fill(t.ext_online_error, &[&t.plain(e)])
                ))
                .color(colors.warning)
                .small(),
            );
            ui.add_space(4.0);
            look(ui, &mut act);
            return act;
        }
        Some(Ok(index)) => index,
    };
    let library = wb.app.extensions.library.as_ref();
    let mut offered = 0;
    let mut entries: Vec<&Entry> = index.offered().collect();
    entries.sort_by_key(|e| e.category);
    let mut last = None;
    for e in entries {
        let Some(version) = e.semver() else {
            continue;
        };
        let installed = library.and_then(|l| l.get(&e.id));
        // What is installed is updated from its card; what comes with VYRON,
        // at this version or a later one, is not offered again.
        let here = installed.is_some_and(|i| !i.modified || i.manifest.version >= version)
            || wb
                .app
                .extensions
                .catalog
                .iter()
                .flatten()
                .any(|p| p.manifest.id == e.id && p.manifest.version >= version);
        if here {
            continue;
        }
        offered += 1;
        category(ui, &mut last, e.category, colors, t);
        card(ui, colors, ("vyron-ext-online", &e.id), |ui| {
            entry(ui, e, locale, colors, t);
            ui.add_space(6.0);
            let get = Get {
                id: &e.id,
                name: e.name_in(locale),
                label: match installed {
                    Some(_) => fill(t.ext_update, &[&e.version]),
                    None => t.ext_install.to_owned(),
                },
                waits: e.api.to_update(API).map(|side| (side, e.api)),
                may: true,
            };
            if get.button(ui, wb, colors, t) {
                act = Some(Act::Download(Box::new(e.clone())));
            }
        });
    }
    if offered == 0 {
        ui.label(RichText::new(t.ext_online_none).color(colors.text_muted));
    }
    act
}

/// That an extension was taken back from the catalog, and why.
fn taken_back(ui: &mut Ui, back: &Withdrawn, locale: &str, colors: &Palette, t: &Strings) {
    let text = fill(t.ext_back_card, &[&back.why_in(locale)]);
    let text = RichText::new(format!("{} {text}", icons::WARNING));
    ui.add(egui::Label::new(text.color(colors.warning)).wrap());
}

/// What brings an extension from a catalog.
struct Get<'a> {
    id: &'a str,
    name: &'a str,
    /// What the button says.
    label: String,
    /// What must be updated first, and the interface it was made for.
    waits: Option<(Side, Api)>,
    /// Whether it can be done now.
    may: bool,
}

impl Get<'_> {
    /// Its button, or what it waits for; whether it was clicked.
    fn button(&self, ui: &mut Ui, wb: &Workbench, colors: &Palette, t: &Strings) -> bool {
        if let Some((side, api)) = &self.waits {
            let text = match side {
                Side::Vyron => t.ext_online_update_vyron,
                Side::Extension => t.ext_online_too_old,
            };
            let text = format!("{} {}", icons::WARNING, fill(text, &[api]));
            ui.label(RichText::new(text).color(colors.warning).small());
            return false;
        }
        let downloading = wb.app.extensions.downloading.as_ref();
        if downloading.is_some_and(|(id, _)| id == self.id) {
            busy(ui, t.ext_online_downloading, colors);
            return false;
        }
        let text = RichText::new(&self.label).strong();
        let button = egui::Button::new(text).fill(mix(colors.surface_alt, colors.accent, 0.35));
        let r = ui.add_enabled(self.may && downloading.is_none(), button);
        r.on_hover_text(self.name).clicked()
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
    if wb.app.extensions.is_running() {
        ctx.request_repaint_after(Duration::from_millis(30));
    }
    ask_to_erase(wb, ctx, t, colors);
    key::window(wb, ctx, t, colors);
    tell_refused(wb, ctx, t, colors);
    tell_missing(wb, ctx, t, colors);
    let Some(package) = &wb.app.extensions.asking else {
        return;
    };
    let m = &package.manifest;
    let locale = code(wb.config.settings.locale());
    // The one it takes the place of; one modified is not believed.
    let library = wb.app.extensions.library.as_ref();
    let there = library.and_then(|l| l.get(&m.id)).filter(|e| !e.modified);
    let there = there.map(|e| &e.manifest);
    let all = m.permissions_sorted();
    // Another address is agreed to again.
    let same = there.is_some_and(|there| there.service == m.service);
    let (had, more): (Vec<Permission>, Vec<Permission>) = all.iter().partition(|p| {
        there.is_some_and(|there| there.may(**p)) && (same || **p != Permission::Service)
    });
    let mut answer = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-extension-ask"), |ui| {
        ui.set_max_width(420.0);
        let update = there.filter(|there| there.version < m.version);
        let title = update.map_or(t.ext_ask_title, |_| t.ext_ask_update);
        crate::modal::is_title(&ui.heading(fill(title, &[&m.name_in(locale)])));
        let version = match update {
            Some(there) => fill(t.ext_ask_versions, &[&there.version, &m.version]),
            None => m.version.to_string(),
        };
        let who = format!("{} · {version}", m.id);
        ui.label(RichText::new(who).color(colors.text_muted).small());
        ui.add_space(6.0);
        if !m.description_in(locale).is_empty() {
            ui.label(m.description_in(locale));
        }
        ui.add_space(8.0);
        origin(ui, package, colors, t);
        if let Some(back) = wb.app.extensions.withdrawn(m) {
            ui.add_space(4.0);
            taken_back(ui, back, locale, colors, t);
        }
        ui.add_space(8.0);
        ui.label(match m.service {
            _ if !m.runs() => t.ext_ask_lead_themes,
            Some(_) => t.ext_ask_lead_service,
            None => t.ext_ask_lead,
        });
        ui.add_space(4.0);
        themes(ui, m, colors, t);
        // What is new first, apart from what was agreed to already.
        if !had.is_empty() && !more.is_empty() {
            ui.label(RichText::new(t.ext_ask_more).strong());
            let service = m.service.as_ref().filter(|_| !same);
            permissions(ui, &more, service, colors, t);
            ui.add_space(4.0);
            ui.label(t.ext_ask_had);
            permissions(ui, &had, None, colors, t);
        } else {
            ui.label(t.ext_ask_all);
            permissions(ui, &all, m.service.as_ref(), colors, t);
        }
        if m.may(Permission::OnSave) && m.may(Permission::EditorWrite) {
            ui.add_space(4.0);
            ui.label(RichText::new(t.ext_saves_alone).color(colors.text));
        }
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
        let Some(package) = wb.app.extensions.asking.take() else {
            return;
        };
        if yes {
            wb.install_extension(&package);
        } else {
            wb.app.extensions.next = None;
        }
    }
}

/// That an extension was refused, for the one installed is from another.
fn tell_refused(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some(why) = &wb.app.extensions.refused else {
        return;
    };
    let mut closed = false;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-extension-refused"), |ui| {
        ui.set_max_width(420.0);
        crate::modal::is_title(&ui.heading(fill(t.ext_other_title, &[&why.name])));
        ui.add_space(6.0);
        closed = refused(ui, why, colors, t);
    });
    if closed || modal.should_close() {
        wb.app.extensions.refused = None;
    }
}

/// That an extension was not installed, for it misses others.
fn tell_missing(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let locale = code(wb.config.settings.locale());
    let view = &wb.app.extensions;
    let Some(why) = &view.missing else {
        return;
    };
    let mut act = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-extension-missing"), |ui| {
        ui.set_max_width(420.0);
        let name = why.package.manifest.name_in(locale);
        crate::modal::is_title(&ui.heading(fill(wb.need_title(&why.package), &[&name])));
        ui.add_space(6.0);
        act = missing(ui, view, why, locale, colors, t);
    });
    if act.is_none() && !modal.should_close() {
        return;
    }
    let waiting = wb.app.extensions.missing.take().map(|why| why.package);
    match act {
        Some(Act::Install(package)) => {
            wb.app.extensions.next = waiting;
            wb.offer_extension(*package);
        }
        Some(Act::Download(entry)) => {
            wb.app.extensions.next = waiting;
            wb.download_extension(*entry);
        }
        _ => {}
    }
}

/// The question before what an extension keeps is erased, with it or not.
fn ask_to_erase(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings, colors: &Palette) {
    let Some((id, with_it)) = wb.app.extensions.erasing.clone() else {
        return;
    };
    let library = wb.app.extensions.library.as_ref();
    let Some(e) = library.and_then(|library| library.get(&id)) else {
        wb.app.extensions.erasing = None;
        return;
    };
    let locale = code(wb.config.settings.locale());
    let name = e.manifest.name_in(locale);
    let needed = library.iter().flat_map(|library| library.needed_by(&id));
    let needed = needed.map(|e| e.manifest.name_in(locale).to_owned());
    let needed: Vec<String> = needed.collect();
    let (title, lead, yes) = if with_it {
        (t.ext_uninstall_title, t.ext_uninstall_lead, t.ext_uninstall)
    } else {
        (t.ext_erase_title, t.ext_erase_lead, t.ext_erase_yes)
    };
    let mut answer = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-extension-erase"), |ui| {
        ui.set_max_width(420.0);
        crate::modal::is_title(&ui.heading(fill(title, &[&name])));
        ui.add_space(6.0);
        if e.kept > 0 {
            ui.label(RichText::new(fill(lead, &[&t.size(e.kept)])).color(colors.text));
        }
        if with_it && !needed.is_empty() {
            ui.add_space(4.0);
            let needed = fill(t.ext_uninstall_needed, &[&needed.join(", ")]);
            ui.label(RichText::new(needed).color(colors.warning));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button(t.cancel).clicked() {
                answer = Some(false);
            }
            if ui.button(RichText::new(yes).color(colors.error)).clicked() {
                answer = Some(true);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    let Some(agreed) = answer else {
        return;
    };
    wb.app.extensions.erasing = None;
    match (agreed, with_it) {
        (true, true) => wb.uninstall_extension(&id),
        (true, false) => wb.erase_kept(&id),
        (false, _) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first command of an extension in Rythme takes seconds: the bar
    /// says who works, then no more. One that ends at once is not told.
    #[test]
    fn a_command_that_lasts_is_told() {
        let mut wb = Workbench::new(crate::Options::default());
        let ctx = egui::Context::default();
        let t = wb.strings();
        assert_eq!(working(&wb, &ctx, t), None);
        let (end, ended) = std::sync::mpsc::channel::<()>();
        wb.app.extensions.running = Some(Running {
            id: "nora.words".into(),
            command: "count".into(),
            name: "Words".into(),
            target: None,
            from_panel: false,
            again: false,
            root: None,
            since: Instant::now() + Duration::from_secs(60),
            answer: Task::spawn("vyron-extension", &wb.repaint, move |_| {
                let _ = ended.recv();
                (Ok(vyron_extensions::Reply::default()), Vec::new())
            }),
        });
        assert_eq!(working(&wb, &ctx, t), None, "it has just begun");
        if let Some(running) = &mut wb.app.extensions.running {
            running.since = Instant::now();
        }
        std::thread::sleep(SAID_AFTER);
        assert_eq!(
            working(&wb, &ctx, t),
            Some(fill(t.ext_working, &[&"Words"]))
        );
        end.send(()).unwrap();
        while wb.app.extensions.is_running() {
            wb.extensions_poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(working(&wb, &ctx, t), None);
    }
}
