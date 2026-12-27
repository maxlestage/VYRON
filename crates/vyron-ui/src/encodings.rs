//! The encoding and the line endings of a file: read again in another
//! encoding, saved in another, its line endings changed. The status bar
//! shows both; a click on either opens the palette to change it.

use crate::palette::Mode;
use crate::workbench::Workbench;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{CommandId, Strings};
use vyron_filesystem::{Encoding, LineEnding};

/// The part of the world an encoding is for, or Unicode.
pub(crate) fn region(encoding: Encoding, t: &'static Strings) -> &'static str {
    let Encoding::Legacy(e) = encoding else {
        return t.enc_unicode;
    };
    match e.name() {
        "windows-1252" | "ISO-8859-15" | "macintosh" => t.enc_western,
        "windows-1250" | "ISO-8859-2" => t.enc_central,
        "windows-1251" | "KOI8-R" | "KOI8-U" | "IBM866" | "ISO-8859-5" => t.enc_cyrillic,
        "windows-1253" | "ISO-8859-7" => t.enc_greek,
        "windows-1254" => t.enc_turkish,
        "windows-1257" | "ISO-8859-4" => t.enc_baltic,
        "windows-1255" => t.enc_hebrew,
        "windows-1256" | "ISO-8859-6" => t.enc_arabic,
        "windows-1258" => t.enc_vietnamese,
        "windows-874" => t.enc_thai,
        "Shift_JIS" | "EUC-JP" => t.enc_japanese,
        "GBK" | "gb18030" => t.enc_chinese_simplified,
        "Big5" => t.enc_chinese_traditional,
        "EUC-KR" => t.enc_korean,
        _ => "",
    }
}

/// What the systems that use a line ending are.
pub(crate) fn systems(line_ending: LineEnding) -> &'static str {
    match line_ending {
        LineEnding::Lf => "Linux, macOS",
        LineEnding::Crlf => "Windows",
    }
}

impl Workbench {
    /// The commands of this module.
    pub(crate) fn encoding_command(&mut self, command: CommandId) {
        match command {
            CommandId::ReopenWithEncoding => {
                // Worked out once, not at each frame of the palette.
                self.files.encoding_guess = self.active.and_then(|i| {
                    let path = self.docs[i].path.as_deref()?;
                    let limit = self.config.settings.files.large_file_mb * 1024 * 1024;
                    let bytes = vyron_filesystem::read_bytes(path, limit).ok()?;
                    Some(vyron_filesystem::text::guess(&bytes))
                });
                if self.active.is_some_and(|i| self.docs[i].path.is_some()) {
                    self.open_palette(Mode::ReopenEncoding);
                }
            }
            CommandId::SaveWithEncoding if self.active.is_some() => {
                self.open_palette(Mode::SaveEncoding);
            }
            CommandId::ChangeLineEnding if self.active.is_some() => {
                self.open_palette(Mode::LineEnding);
            }
            _ => {}
        }
    }

    /// Reads the file of the shown document again, in an encoding. Refused
    /// while it has changes not saved: they would be lost.
    pub(crate) fn reopen_with_encoding(&mut self, encoding: Encoding) {
        let t = self.strings();
        let Some(i) = self.active else {
            return;
        };
        let Some(path) = self.docs[i].path.clone() else {
            return;
        };
        let name = self.docs[i].title();
        if self.docs[i].is_dirty() {
            self.say(Level::Warn, fill(t.enc_dirty, &[&name]));
            return;
        }
        // Its page comes in place of the document.
        if self.online_finds_pointer(&path).is_some() {
            return;
        }
        let limit = self.config.settings.files.large_file_mb * 1024 * 1024;
        match vyron_filesystem::read_text_as(&path, limit, encoding) {
            Ok(decoded) => {
                let d = &mut self.docs[i];
                let (line, column) = d.buffer.caret_position();
                if decoded.text != d.buffer.text() {
                    d.buffer.load(&decoded.text);
                }
                let at = d.buffer.position_at(line, column);
                d.buffer.set_caret(at, false);
                d.buffer.mark_saved();
                d.encoding = encoding;
                d.line_ending = decoded.line_ending;
                d.encoding_chosen = true;
                d.format_changed = false;
                // The last commit is read again as the file is.
                d.git.commit = None;
                let id = d.id;
                self.git_refresh();
                self.read_from(id, &decoded.text);
                self.say(Level::Info, fill(t.enc_reopened, &[&name, &encoding]));
                if decoded.lossy {
                    self.say(Level::Warn, fill(t.file_lossy, &[&name]));
                }
            }
            Err(e) => self.say(
                Level::Error,
                fill(t.file_error, &[&self.shown_path(&path), &e]),
            ),
        }
    }

    /// Saves the shown document in an encoding, unless the encoding cannot
    /// write one of its characters (that is said, and nothing changes).
    pub(crate) fn save_with_encoding(&mut self, encoding: Encoding) {
        let Some(i) = self.active else {
            return;
        };
        if self.cannot_write(i, encoding) {
            return;
        }
        let d = &mut self.docs[i];
        if d.encoding != encoding {
            d.encoding = encoding;
            d.encoding_chosen = true;
        }
        self.save(i);
    }

    /// Whether the encoding cannot write a character of a document; then
    /// it is said.
    pub(crate) fn cannot_write(&mut self, index: usize, encoding: Encoding) -> bool {
        let d = &self.docs[index];
        let Some(c) = vyron_filesystem::text::unwritable(&d.buffer.text(), encoding) else {
            return false;
        };
        let t = self.strings();
        let name = d.title();
        self.say(
            Level::Error,
            fill(t.enc_unwritable, &[&name, &encoding, &c]),
        );
        true
    }

    /// Gives the shown document other line endings, written at its next
    /// save.
    pub(crate) fn set_line_ending(&mut self, line_ending: LineEnding) {
        let t = self.strings();
        let Some(d) = self.active.and_then(|i| self.docs.get_mut(i)) else {
            return;
        };
        if d.line_ending == line_ending {
            return;
        }
        d.line_ending = line_ending;
        d.format_changed = d.path.is_some();
        self.say(Level::Info, fill(t.eol_set, &[&line_ending]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_encoding_has_its_region() {
        let t = vyron_core::Locale::En.strings();
        for e in Encoding::all() {
            assert!(!region(e, t).is_empty(), "{e}");
        }
        assert_eq!(
            region(
                Encoding::Legacy(vyron_filesystem::encoding_rs::SHIFT_JIS),
                t
            ),
            "Japanese"
        );
        assert_eq!(systems(LineEnding::Crlf), "Windows");
    }
}
