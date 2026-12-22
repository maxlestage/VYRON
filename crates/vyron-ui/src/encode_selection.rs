//! Encode or decode the selection, in the editor: Base64, URL,
//! hexadecimal, HTML or Unicode escapes, with the engine of the Decoder.

use crate::workbench::Workbench;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_security::decoder::{self, Step};

/// The text decoded once, its spaces around kept; None when it does not
/// look encoded, or holds bytes that are not text.
pub fn decoded(text: &str) -> Option<(Step, String)> {
    let layer = decoder::decode_once(text)?;
    if layer.binary {
        return None;
    }
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len();
    let (before, after) = (&text[..start], &text[end.max(start)..]);
    Some((layer.step, format!("{before}{}{after}", layer.text)))
}

impl Workbench {
    /// Whether something is selected in the document shown; if not, says
    /// so.
    fn has_selection(&mut self) -> bool {
        let some = self
            .active_document()
            .is_some_and(|d| d.buffer.selections().iter().any(|s| !s.is_empty()));
        if !some && self.active_document().is_some() {
            let t = self.strings();
            self.say(Level::Info, t.enc_select_first.to_owned());
        }
        some
    }

    /// Opens the list of the ways to encode the selection.
    pub(crate) fn encode_selection_pick(&mut self) {
        if self.has_selection() {
            self.open_palette(crate::palette::Mode::EncodeAs);
        }
    }

    /// Writes each selection again in a way.
    pub(crate) fn encode_selection(&mut self, step: Step) {
        if !self.has_selection() {
            return;
        }
        let t = self.strings();
        let n = self.rewrite_selections(&|text| Some(decoder::encode(step, text)));
        if n > 0 {
            self.say(Level::Info, fill(t.enc_done, &[&step.name()]));
        }
    }

    /// Takes a layer of encoding off each selection.
    pub(crate) fn decode_selection(&mut self) {
        if !self.has_selection() {
            return;
        }
        let t = self.strings();
        let found = std::cell::Cell::new(None);
        let n = self.rewrite_selections(&|text| {
            let (step, out) = decoded(text)?;
            found.set(Some(step));
            Some(out)
        });
        match found.get() {
            Some(step) if n > 0 => self.say(Level::Info, fill(t.dec_done, &[&step.name()])),
            _ => self.say(Level::Warn, t.dec_nothing.to_owned()),
        }
    }

    /// Each selection of the document shown written again through `f`;
    /// how many changed.
    fn rewrite_selections(&mut self, f: &dyn Fn(&str) -> Option<String>) -> usize {
        let Some(d) = self.active_document_mut() else {
            return 0;
        };
        let n = d.buffer.rewrite_selections(f);
        if n > 0 {
            d.view.scroll_to_caret = true;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_keeps_the_spaces_and_refuses_what_is_not_encoded() {
        let (step, text) = decoded("  Tm9yYSBQZXRpdA==\n").unwrap();
        assert_eq!(step, Step::Base64);
        assert_eq!(text, "  Nora Petit\n");
        let (step, text) = decoded("nora%40example.com").unwrap();
        assert_eq!(step, Step::Url);
        assert_eq!(text, "nora@example.com");
        let (step, text) = decoded("&lt;p&gt;").unwrap();
        assert_eq!(step, Step::Html);
        assert_eq!(text, "<p>");
        assert_eq!(decoded("Bonjour, Nora !"), None);
        assert_eq!(decoded("   "), None);
    }

    #[test]
    fn encoding_then_decoding_gives_the_text_back() {
        for step in Step::ALL {
            let text = "Nora Petit <nora@example.com> & été";
            let encoded = decoder::encode(step, text);
            assert_ne!(encoded, text, "{step:?}");
            let (_, back) = decoded(&encoded).unwrap_or_else(|| panic!("{step:?}: {encoded}"));
            assert_eq!(back, text, "{step:?}");
        }
    }
}
