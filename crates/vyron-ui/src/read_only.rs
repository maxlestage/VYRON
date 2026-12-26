//! Files read only: every change refused, the carets still free. A file
//! is opened so when a pattern of `files.read_only` names it or when the
//! disk protects it from writing; a command, or the lock of the status
//! bar, turns it either way.

use std::path::Path;

use vyron_core::i18n::fill;

use vyron_core::log::Level;

use crate::workbench::Workbench;
use vyron_filesystem::PathFilter;

impl Workbench {
    /// Whether a file opens read only: a pattern of the settings names its
    /// path in the project (its name, outside it), or the disk forbids
    /// writing it.
    pub(crate) fn opens_read_only(&self, path: &Path) -> bool {
        if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
            return true;
        }
        let Some(filter) = self.read_only_files() else {
            return false;
        };
        let inside = self
            .explorer
            .tree
            .as_ref()
            .and_then(|t| path.strip_prefix(t.root()).ok());
        let relative = match (inside, path.file_name()) {
            (Some(inside), _) => inside,
            (None, Some(name)) => Path::new(name),
            (None, None) => return false,
        };
        filter.allows(relative)
    }

    /// The files that a pattern of the settings names, if there is one.
    pub(crate) fn read_only_files(&self) -> Option<PathFilter> {
        let patterns = self.config.settings.files.read_only.join(",");
        let files = PathFilter::new(&patterns, "");
        (!files.is_empty()).then_some(files)
    }

    /// The file shown becomes read only, or editable again.
    pub(crate) fn toggle_read_only(&mut self) {
        let t = self.strings();
        let held = |d: &crate::document::Document| self.online_holds(d.id);
        if self.active_document().is_some_and(held) {
            return;
        }
        let Some(doc) = self.active_document_mut() else {
            return;
        };
        let on = !doc.buffer.is_read_only();
        doc.buffer.set_read_only(on);
        let title = doc.title();
        self.focus_editor = true;
        let text = fill(if on { t.read_only_on } else { t.read_only_off }, &[&title]);
        self.say(Level::Info, text);
    }

    /// Says, once, that a change of a read-only file was refused.
    pub(crate) fn read_only_poll(&mut self) {
        let t = self.strings();
        let mut refused = None;
        for doc in &mut self.docs {
            if doc.buffer.take_refused() {
                refused = Some(doc.title());
            }
        }
        let Some(title) = refused else {
            return;
        };
        let text = fill(t.read_only_refused, &[&title]);
        // Said again only once the last time has faded a little.
        let now = self.now;
        let fresh =
            |m: &crate::workbench::Message| m.text == text && m.since.is_none_or(|s| now - s < 2.0);
        if !self.message.as_ref().is_some_and(fresh) {
            self.say(Level::Info, text);
        }
    }
}
