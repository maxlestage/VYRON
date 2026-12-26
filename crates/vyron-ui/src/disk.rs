//! The files open, watched on the disk: another program (Git, a formatter,
//! another editor) may change or delete them. A document without unsaved
//! changes follows its file; one with changes is warned about.

use crate::document::Document;
use crate::workbench::Workbench;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_filesystem::{Decoded, ReadError, Stamp};

/// How often the files are looked at, in seconds.
const EVERY: f64 = 2.0;

/// The files as last seen.
#[derive(Default)]
pub(crate) struct DiskState {
    /// The stamp of the file of each document, when it was read or saved.
    pub stamps: HashMap<u64, Stamp>,
    /// The sum of the text each document was read from; none once it is saved.
    pub read: HashMap<u64, u64>,
    /// The version of each document that was last written to its file.
    pub saved: HashMap<u64, u64>,
    /// The documents with changes whose file changed too: they were told
    /// about once.
    pub both: HashSet<u64>,
    /// The documents whose file was said to be gone.
    gone: HashSet<u64>,
    /// When the files were last looked at.
    checked: f64,
    /// Whether the window had the focus at the last frame.
    focused: bool,
}

impl DiskState {
    /// The person was told that the file of this document is gone, and why.
    pub(crate) fn known_gone(&mut self, id: u64) {
        self.gone.insert(id);
    }

    /// The file of a document, as it was when its text was read or saved;
    /// none if it changed since, or is not known.
    pub(crate) fn known(&self, id: u64) -> Option<Stamp> {
        let stamp = self.stamps.get(&id).copied();
        stamp.filter(|_| !self.both.contains(&id))
    }
}

/// The sum of a text, to know it again without keeping it.
fn sum(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Workbench {
    /// Notes the text a document was read from.
    pub(crate) fn read_from(&mut self, id: u64, text: &str) {
        self.guard.disk.read.insert(id, sum(text));
    }

    /// Whether the file of a document still holds the text it was read from:
    /// what the person typed since then is over it, and nothing of another is
    /// lost by saving.
    pub(crate) fn holds_what_was_read(&self, index: usize) -> bool {
        let d = &self.docs[index];
        let (Some(read), Some(path)) = (self.guard.disk.read.get(&d.id), &d.path) else {
            return false;
        };
        let now = self.read_file_of(d, path);
        now.is_ok_and(|now| sum(&now.text) == *read)
    }

    /// The text of the file of a document, in the encoding chosen for it.
    fn read_file_of(&self, d: &Document, path: &Path) -> Result<Decoded, ReadError> {
        let limit = self.config.settings.files.large_file_mb * 1024 * 1024;
        if d.encoding_chosen {
            vyron_filesystem::read_text_as(path, limit, d.encoding)
        } else {
            vyron_filesystem::read_text(path, limit)
        }
    }

    /// Notes how the file of a document was on the disk, just before it was
    /// read or just after it was written.
    pub(crate) fn stamp(&mut self, id: u64, stamp: Option<Stamp>) {
        self.guard.disk.both.remove(&id);
        match stamp {
            Some(s) => {
                self.guard.disk.stamps.insert(id, s);
                self.guard.disk.gone.remove(&id);
            }
            None => {
                self.guard.disk.stamps.remove(&id);
            }
        }
    }

    /// Looks at the files again at the next frame: git may have changed
    /// them.
    pub(crate) fn check_disk_soon(&mut self) {
        self.guard.disk.checked = f64::NEG_INFINITY;
    }

    /// Every few seconds, and when the window comes back: what changed.
    pub(crate) fn check_disk(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let back = focused && !self.guard.disk.focused;
        self.guard.disk.focused = focused;
        // No frame of its own: those of the window are enough, and coming
        // back to it is when files changed elsewhere.
        if !back && now - self.guard.disk.checked < EVERY {
            return;
        }
        self.guard.disk.checked = now;
        let open: HashSet<u64> = self.docs.iter().map(|d| d.id).collect();
        self.guard.disk.stamps.retain(|id, _| open.contains(id));
        self.guard.disk.read.retain(|id, _| open.contains(id));
        self.guard.disk.saved.retain(|id, _| open.contains(id));
        self.guard.disk.both.retain(|id| open.contains(id));
        for i in 0..self.docs.len() {
            self.look_at_file(i);
        }
    }

    /// Looks at the file of a document: without changes, it follows it; with
    /// changes, the person is told, and only they save it from then on.
    pub(crate) fn look_at_file(&mut self, i: usize) {
        let t = self.strings();
        let d = &self.docs[i];
        let (id, dirty) = (d.id, d.is_dirty());
        let Some(path) = d.path.clone().filter(|_| d.saving.is_none()) else {
            return;
        };
        let now_on_disk = Stamp::of(&path);
        let before = self.guard.disk.stamps.get(&id).copied();
        match (before, now_on_disk) {
            (_, None) => {
                if self.guard.disk.gone.insert(id) {
                    let name = self.docs[i].title();
                    self.say(Level::Warn, fill(t.disk_deleted, &[&name]));
                }
            }
            (None, Some(s)) => {
                // Not known yet, or back after being gone.
                self.guard.disk.stamps.insert(id, s);
                if dirty {
                    self.guard.disk.both.insert(id);
                }
                if self.guard.disk.gone.remove(&id) && !dirty {
                    self.reload_and_say(i);
                }
            }
            (Some(old), Some(new)) if old != new => {
                self.guard.disk.stamps.insert(id, new);
                if dirty {
                    self.guard.disk.both.insert(id);
                    let name = self.docs[i].title();
                    self.say(Level::Warn, fill(t.disk_changed_dirty, &[&name]));
                } else {
                    self.reload_and_say(i);
                }
            }
            _ => {}
        }
    }

    /// Whether a document can be written to its file now. Not while VYRON
    /// writes that file for an agent; nor, the first time, over what somebody
    /// else wrote since it was read, looked at now and not at the next
    /// [`EVERY`] seconds: the person is told, and saving again keeps theirs.
    pub(crate) fn may_overwrite(&mut self, index: usize) -> bool {
        let Some(d) = self.docs.get(index).filter(|d| d.saving.is_none()) else {
            return true;
        };
        let Some(path) = d.path.clone() else {
            return true;
        };
        let (id, name) = (d.id, d.title());
        if self.agent_writes_to(&path) {
            let t = self.strings();
            self.say(Level::Warn, fill(t.xa_save_later, &[&name]));
            return false;
        }
        if self.guard.disk.both.contains(&id) {
            return true;
        }
        let last = self.guard.disk.stamps.get(&id).copied();
        let now = Stamp::of(&path);
        if last.is_some() && now.is_some() && last != now {
            self.look_at_file(index);
        }
        !self.guard.disk.both.contains(&id)
    }

    /// Reloads a document that follows its file, and says so if its text
    /// changed.
    fn reload_and_say(&mut self, index: usize) {
        if self.reload_document(index) == Some(true) {
            let t = self.strings();
            let name = self.docs[index].title();
            self.say(Level::Info, fill(t.disk_reloaded, &[&name]));
        }
    }

    /// Reads the file of a document again, the caret staying on its line,
    /// even with unsaved changes (Undo brings them back). Whether its text
    /// changed; none if the file could not be read (and that is said).
    pub(crate) fn reload_document(&mut self, index: usize) -> Option<bool> {
        let t = self.strings();
        let d = self.docs.get(index)?;
        let (id, dirty, path) = (d.id, d.is_dirty(), d.path.clone()?);
        if let Some(pointer) = self.online_finds_pointer(&path) {
            // Its content went away. The page takes the place of the document,
            // and never the small text that stands for it.
            self.stamp(id, Stamp::of(&path));
            if dirty {
                // Their text stays, and only the person saves it.
                self.guard.disk.both.insert(id);
                let page = fill(t.ob_page, &[&t.size(pointer.size())]);
                let kept = fill(t.disk_changed_dirty, &[&self.docs[index].title()]);
                self.say(Level::Warn, format!("{page} {kept}"));
                return None;
            }
            return Some(false);
        }
        // Before it is read: what is written meanwhile will be seen.
        let stamp = Stamp::of(&path);
        let read = self.read_file_of(self.docs.get(index)?, &path);
        let d = self.docs.get_mut(index)?;
        match read {
            Ok(decoded) => {
                let changed = decoded.text != d.buffer.text();
                if changed {
                    let (line, column) = d.buffer.caret_position();
                    d.buffer.load(&decoded.text);
                    let at = d.buffer.position_at(line, column);
                    d.buffer.set_caret(at, false);
                }
                d.buffer.mark_saved();
                d.encoding = decoded.encoding;
                d.line_ending = decoded.line_ending;
                d.format_changed = false;
                let id = d.id;
                self.read_from(id, &decoded.text);
                self.stamp(id, stamp);
                self.notebook_read_again(index);
                if changed {
                    self.git_refresh();
                }
                Some(changed)
            }
            Err(e) => {
                let text = fill(t.file_error, &[&self.shown_path(&path), &e]);
                self.say(Level::Error, text);
                None
            }
        }
    }

    /// The command: the shown document as its file is on the disk.
    pub(crate) fn revert_document(&mut self) {
        if let Some(i) = self.active
            && self.docs[i].path.is_some()
            && self.reload_document(i).is_some()
        {
            let t = self.strings();
            let name = self.docs[i].title();
            self.say(Level::Info, fill(t.disk_reverted, &[&name]));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Options;
    use crate::workbench::Workbench;
    use std::path::PathBuf;

    /// A folder with `a.txt`, gone at the end.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> (Place, PathBuf) {
            let name = format!("vyron-disk-{name}-{}", std::process::id());
            let place = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&place);
            std::fs::create_dir_all(&place).unwrap();
            let place = place.canonicalize().unwrap();
            let file = place.join("a.txt");
            std::fs::write(&file, "one\n").unwrap();
            (Place(place), file)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The first tab, its text and whether the person was told of its file.
    fn first(wb: &Workbench) -> (String, bool) {
        let doc = &wb.docs[0];
        let told = wb.guard.disk.both.contains(&doc.id);
        (doc.buffer.text(), told)
    }

    /// Between the reading of a file and the moment it is shown, somebody
    /// writes it: what was read is of before, and saving it would lose theirs.
    #[test]
    fn a_file_written_while_it_opens_is_not_saved_over() {
        let (_place, file) = Place::new("opens");
        let mut wb = Workbench::new(Options::default());
        wb.open_path(file.clone());
        let read = wb.worker.wait().unwrap();
        std::fs::write(&file, "one, and theirs\n").unwrap();
        wb.on_response(read);
        assert_eq!(first(&wb).0, "one\n");
        wb.docs[0].buffer.insert("mine ");
        wb.save(0);
        wb.wait_until_idle();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "one, and theirs\n", "saved over theirs");
        assert!(first(&wb).1, "the person was not told");
    }

    /// The same, just after VYRON wrote it.
    #[test]
    fn a_file_written_just_after_a_save_is_not_saved_over() {
        let (_place, file) = Place::new("saved");
        let mut wb = Workbench::new(Options::default());
        wb.open_path(file.clone());
        wb.wait_until_idle();
        wb.docs[0].buffer.insert("mine ");
        wb.save(0);
        let written = wb.worker.wait().unwrap();
        std::fs::write(&file, "theirs, longer\n").unwrap();
        wb.on_response(written);
        wb.docs[0].buffer.insert("again ");
        wb.save(0);
        wb.wait_until_idle();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "theirs, longer\n", "saved over theirs");
        assert!(first(&wb).1, "the person was not told");
    }
}
