//! The panels extensions show, in the right sidebar.
//!
//! One comes into view only when the person ran a command that shows it. A
//! command that runs by itself, when a file is saved, only describes again the
//! one that is there.

use super::code;
use crate::workbench::{RightView, Workbench};
use egui::Ui;
use vyron_core::i18n::{Strings, fill};
use vyron_core::log::Level;
use vyron_extensions::Panel;
use vyron_extensions::panel::clean;
use vyron_extensions::sandbox::inside;
use vyron_panel::look::Palette;
use vyron_panels::extensions::Running;
use vyron_panels::extensions::shown::{self, Asked, Who};

impl Workbench {
    /// Shows the panel a command described, if the project is still the one it
    /// was asked in; in view when the person `asked` for the command.
    pub(super) fn show_extension_panel(&mut self, running: &Running, panel: Panel, asked: bool) {
        let locale = self.config.settings.locale();
        let same = self.root_open() == running.root;
        let shown = &mut self.app.extensions.shown;
        if !same || (!asked && shown.of(&running.id).is_none()) {
            return;
        }
        shown.show(&running.id, panel, locale, running.from_panel);
        // What was run again for the language brings nothing in view.
        if asked && !running.again {
            shown.see(&running.id);
            self.layout.right = RightView::Extension;
            if !self.config.settings.layout.right_sidebar {
                self.change_settings(|s| s.layout.right_sidebar = true);
            }
        }
    }

    /// Runs the command that describes the panel of an extension.
    pub(super) fn describe_extension_panel(&mut self, id: &str) {
        let library = self.app.extensions.library.as_ref();
        let command = library
            .and_then(|l| l.get(id))
            .and_then(|e| e.manifest.panel.clone());
        if let Some(command) = command {
            self.run_extension(id, &command);
        }
    }
}

/// The panels extensions show, in the right sidebar.
pub(crate) fn panel(wb: &mut Workbench, ui: &mut Ui, t: &'static Strings, colors: &Palette) {
    let locale = wb.config.settings.locale();
    let runs = wb.app.extensions.is_running();
    if !runs && let Some(id) = wb.app.extensions.shown.in_another_language(locale) {
        wb.describe_extension_panel(&id);
        if let Some(running) = &mut wb.app.extensions.running {
            running.again = true;
        }
    }
    let library = wb.app.extensions.library.iter();
    let who: Vec<Who> = library
        .flat_map(|l| &l.list)
        .map(|e| Who {
            id: e.manifest.id.clone(),
            name: e.manifest.name_in(code(locale)).to_owned(),
            author: e.manifest.author.clone(),
        })
        .collect();
    let shown = &mut wb.app.extensions.shown;
    match shown::view(shown, &who, runs, ui, colors, t) {
        Some(Asked::Run {
            extension,
            command,
            pressed,
        }) => wb.run_extension_from(&extension, &command, Some(pressed)),
        Some(Asked::Open(path, line)) => {
            // As what it reads: nothing outside the project.
            let file = wb.root_open().and_then(|root| inside(&root, &path));
            match file.filter(|file| file.is_file()) {
                Some(file) => wb.open_at(file, line - 1, 0),
                None => wb.say(
                    Level::Warn,
                    fill(t.ext_panel_no_file, &[&clean(&path, false)]),
                ),
            }
        }
        Some(Asked::Close(id)) => shown.close(&id),
        None => {}
    }
}
