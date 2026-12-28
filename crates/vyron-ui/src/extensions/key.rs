//! The key of the service an extension talks to, in the window: asked for when
//! the extension comes, changed or forgotten from its card, and gone with it.

use super::code;
use super::service::{Click, key};
use crate::look::Palette;
use crate::workbench::Workbench;
use egui::Id;
use vyron_core::i18n::Strings;
use vyron_core::log::Level;
use vyron_extensions::Manifest;

impl Workbench {
    /// Where the keys of the services are.
    pub(super) fn extension_keys(&self) -> vyron_settings::Drawer {
        self.config.keys.drawer("extension")
    }

    /// Asks for the key of the service of an extension installed.
    pub(super) fn ask_extension_key(&mut self, id: &str) {
        let library = self.app.extensions.library.as_ref();
        if let Some(e) = library.and_then(|library| library.get(id)) {
            let manifest = e.manifest.clone();
            self.ask_key_of(&manifest);
        }
    }

    fn ask_key_of(&mut self, manifest: &Manifest) {
        let locale = code(self.config.settings.locale());
        let keys = self.extension_keys();
        let services = &mut self.app.extensions.services;
        services.ask(manifest, locale, keys, &self.repaint);
    }

    /// An extension was installed over the one that was there: its key goes
    /// with its address.
    pub(super) fn key_of_installed(&mut self, before: Option<&Manifest>, now: &Manifest) {
        let address = |m: &Manifest| m.service.as_ref().map(|service| service.address.clone());
        if before.and_then(address) == address(now) {
            return;
        }
        if let Some(before) = before {
            self.forget_extension_key(before);
        }
        self.ask_key_of(now);
    }

    /// Forgets the key of an extension that is no longer there.
    pub(super) fn forget_extension_key(&mut self, manifest: &Manifest) {
        let keys = self.extension_keys();
        let services = &mut self.app.extensions.services;
        services.forget(manifest, keys, &self.repaint);
    }

    /// Tells what became of a key.
    pub(super) fn extension_key_poll(&mut self) {
        if let Some(news) = self.app.extensions.services.poll() {
            let (text, wrong) = news.told(self.strings());
            let level = if wrong { Level::Warn } else { Level::Info };
            self.say(level, text);
        }
    }
}

/// The window that asks for a key, when one is asked for.
pub(super) fn window(wb: &mut Workbench, ctx: &egui::Context, t: &Strings, colors: &Palette) {
    let Some(asking) = &mut wb.app.extensions.services.asking else {
        return;
    };
    let mut clicked = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-extension-key"), |ui| {
        ui.set_max_width(420.0);
        crate::modal::is_title(&ui.heading(asking.title(t)));
        ui.add_space(6.0);
        clicked = key(ui, asking, colors, t);
    });
    if modal.should_close() && clicked.is_none() {
        clicked = Some(Click::Cancel);
    }
    if clicked.is_some_and(|click| asking.does(click, &wb.repaint)) {
        wb.app.extensions.services.asking = None;
    }
}
