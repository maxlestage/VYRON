//! What goes around a text: the brackets or quotes taken away, a tag put
//! around it.

use vyron_core::log::Level;

use crate::workbench::Workbench;

impl Workbench {
    /// Takes away the closest brackets or quotes around each caret.
    pub(crate) fn remove_brackets(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        if d.buffer.is_read_only() {
            return;
        }
        if d.buffer.remove_brackets() > 0 {
            d.view.scroll_to_caret = true;
        } else {
            self.say(Level::Info, t.brackets_nothing.to_owned());
        }
    }

    /// Wraps each selection, or the line of each caret, in a `div` whose
    /// two names are selected, to type the one wanted.
    pub(crate) fn wrap_with_tag(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        if d.buffer.wrap_with_tag("div") > 0 {
            d.view.scroll_to_caret = true;
            self.say(Level::Info, t.tag_wrapped.to_owned());
        }
    }
}
