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
use vyron_filesystem::{Decoded, DocumentId, ReadError, Stamp};

/// How often the files are looked at, in seconds.
const EVERY: f64 = 2.0;

/// The files as last seen.
#[derive(Default)]
pub(crate) struct DiskState {
    /// The stamp of the file of each document, when it was read or saved.
    pub stamps: HashMap<DocumentId, Stamp>,
    /// The sum of the text each document was read from; none once it is saved.
    pub read: HashMap<DocumentId, u64>,
    /// The documents written to their files, since a request for an agent
    /// last asked for it.
    pub saved: HashSet<DocumentId>,
    /// The documents with changes whose file changed too: they were told
    /// about once.
    pub both: HashSet<DocumentId>,
    /// The documents whose file was said to be gone.
    gone: HashSet<DocumentId>,
    /// When the files were last looked at.
    checked: f64,
    /// Whether the window had the focus at the last frame.
    pub(crate) focused: bool,
}

impl DiskState {
    /// The person was told that the file of this document is gone, and why.
    pub(crate) fn known_gone(&mut self, id: DocumentId) {
        self.gone.insert(id);
    }

    /// Whether the person was told that the file of this document is gone:
    /// only they make it again.
    pub(crate) fn is_gone(&self, id: DocumentId) -> bool {
        self.gone.contains(&id)
    }

    /// The file of a document, as it was when its text was read or saved;
    /// none if it changed since, or is not known.
    pub(crate) fn known(&self, id: DocumentId) -> Option<Stamp> {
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
    pub(crate) fn read_from(&mut self, id: DocumentId, text: &str) {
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
    pub(crate) fn stamp(&mut self, id: DocumentId, stamp: Option<Stamp>) {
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
        let open: HashSet<DocumentId> = self.docs.iter().map(|d| d.id).collect();
        self.guard.disk.stamps.retain(|id, _| open.contains(id));
        self.guard.disk.read.retain(|id, _| open.contains(id));
        self.guard.disk.saved.retain(|id| open.contains(id));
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
        let was_gone = now_on_disk.is_some() && self.guard.disk.gone.remove(&id);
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
                if was_gone && !dirty {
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

    /// Whether the file of a document, that was there, is not any more:
    /// looked at now, and said the first time.
    pub(crate) fn finds_gone(&mut self, index: usize) -> bool {
        let d = &self.docs[index];
        let known = self.guard.disk.stamps.contains_key(&d.id);
        if known && d.path.as_deref().is_some_and(|p| Stamp::of(p).is_none()) {
            self.look_at_file(index);
        }
        self.guard.disk.is_gone(self.docs[index].id)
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
                    // What was offered for the word is of the text before.
                    self.language.lsp.menu.take_if(|menu| menu.doc == id);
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
    use crate::workbench::{Dialogs, Workbench};
    use std::path::{Path, PathBuf};
    use vyron_filesystem::{LineEnding, Response};
    use vyron_lsp::proto;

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

    /// A window with `a.txt` open, `mine ` typed in it, and the answer to its
    /// save, not yet heard.
    fn saving(file: &Path) -> (Workbench, Response) {
        let mut wb = Workbench::new(Options::default());
        wb.open_path(file.to_path_buf());
        wb.wait_until_idle();
        wb.docs[0].buffer.insert("mine ");
        assert!(wb.save(0));
        let written = wb.worker.wait().unwrap();
        (wb, written)
    }

    /// Undone while it is saved, the text is not the one on the disk.
    #[test]
    fn a_text_undone_while_it_is_saved_is_not_saved() {
        let (_place, file) = Place::new("undone");
        let (mut wb, written) = saving(&file);
        wb.docs[0].buffer.undo();
        assert!(wb.docs[0].is_dirty(), "before the answer");
        wb.close(0);
        assert!(wb.app.confirm.take().is_some(), "closed without a word");
        wb.on_response(written);
        assert_eq!(first(&wb).0, "one\n");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine one\n");
        assert!(wb.docs[0].is_dirty(), "after the answer");
        // Done again, it is the text of the disk.
        wb.docs[0].buffer.redo();
        assert!(!wb.docs[0].is_dirty());
        // Undone and saved, the disk follows.
        wb.docs[0].buffer.undo();
        wb.save(0);
        wb.wait_until_idle();
        assert!(!wb.docs[0].is_dirty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");
    }

    /// The line endings chosen while it is saved are not those of the disk.
    #[test]
    fn line_endings_changed_while_it_is_saved_are_still_to_save() {
        let (_place, file) = Place::new("endings");
        let (mut wb, written) = saving(&file);
        wb.docs[0].line_ending = LineEnding::Crlf;
        wb.docs[0].format_changed = true;
        wb.on_response(written);
        assert!(wb.docs[0].is_dirty());
        wb.save(0);
        wb.wait_until_idle();
        assert!(!wb.docs[0].is_dirty());
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "mine one\r\n");
    }

    /// Saved twice in a row, it is being saved until the second answer.
    #[test]
    fn a_second_save_is_waited_for_too() {
        let (_place, file) = Place::new("twice");
        let (mut wb, written) = saving(&file);
        wb.docs[0].buffer.insert("more ");
        wb.save(0);
        wb.on_response(written);
        assert!(wb.docs[0].saving.is_some() && wb.docs[0].is_dirty());
        wb.wait_until_idle();
        assert!(wb.docs[0].saving.is_none() && !wb.docs[0].is_dirty());
    }

    /// Asked to save and quit, then undone: it stays, and a save made later
    /// does not make it quit.
    #[test]
    fn quitting_is_given_up_when_the_text_changes_meanwhile() {
        let (_place, file) = Place::new("quits");
        let (mut wb, written) = saving(&file);
        wb.app.quit_after_save = true;
        wb.docs[0].buffer.undo();
        wb.on_response(written);
        assert!(!wb.app.closing);
        wb.save(0);
        wb.wait_until_idle();
        assert!(!wb.app.closing, "quit long after");
    }

    /// Its file does not move under a save on its way: the save would make the
    /// old one again, and the text read from the new one be of before.
    #[test]
    fn a_file_being_saved_keeps_its_name() {
        let (place, file) = Place::new("moves");
        let (mut wb, written) = saving(&file);
        let to = place.0.join("b.txt");
        let inner = place.0.join("inner");
        std::fs::create_dir(&inner).unwrap();
        for moved in [false, true] {
            let kept = match moved {
                false => !wb.rename_path(&file, &to),
                true => !wb.put_file(&file, &inner, true),
            };
            assert!(kept && file.is_file() && !to.exists());
            assert_eq!(wb.docs[0].path.as_ref(), Some(&file));
            let said = wb.message.take().unwrap().text;
            assert!(said.contains("a.txt is being saved"), "{said}");
        }
        // Nor does its folder, nor does it go to the trash.
        let away = place.0.with_extension("away");
        assert!(!wb.rename_path(&place.0, &away) && !away.exists());
        wb.message = None;
        wb.trash(file.clone());
        assert!(wb.explorer.file_jobs.is_empty());
        assert!(wb.message.is_some());
        // Written, it does.
        wb.on_response(written);
        assert!(wb.rename_path(&file, &to));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "mine one\n");
        assert!(!file.exists() && !wb.docs[0].is_dirty());
    }

    /// The renaming that waited for the servers waits for the save too, before
    /// what names the file changes and after.
    #[test]
    fn a_file_whose_imports_follow_waits_for_its_save() {
        let (place, file) = Place::new("follows");
        let (mut wb, written) = saving(&file);
        let to = place.0.join("b.txt");
        let asked = |from: &Path, to: &Path| crate::lsp::FileRename {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            waiting: 0,
            wanted: Vec::new(),
            since: std::time::Instant::now(),
        };
        wb.language.lsp.file_rename = Some(asked(&file, &to));
        wb.lsp_finish_file_rename();
        wb.lsp_written();
        assert!(wb.language.lsp.file_rename.is_some() && wb.language.writings.is_empty());
        assert!(file.is_file() && !to.exists());
        wb.on_response(written);
        wb.lsp_finish_file_rename();
        wb.lsp_written();
        assert!(!file.exists() && to.is_file());

        // Saved while the file that names it is written.
        let other = place.0.join("other.txt");
        std::fs::write(&other, "b.txt\n").unwrap();
        let at = |character| proto::Position { line: 0, character };
        let edit = proto::TextEdit {
            range: proto::Range {
                start: at(0),
                end: at(1),
            },
            text: "a".into(),
        };
        let mut rename = asked(&to, &file);
        rename.wanted = vec![crate::lsp::Wanted {
            enc: proto::Encoding::Utf16,
            files: vec![proto::FileEdits {
                path: other.clone(),
                version: None,
                edits: vec![edit],
            }],
            read: Default::default(),
        }];
        wb.language.lsp.file_rename = Some(rename);
        wb.lsp_finish_file_rename();
        assert_eq!(wb.language.writings.len(), 1);
        wb.docs[0].buffer.insert("more ");
        wb.save(0);
        let written = wb.worker.wait().unwrap();
        let start = std::time::Instant::now();
        while std::fs::read_to_string(&other).unwrap() != "a.txt\n" {
            assert!(start.elapsed().as_secs() < 20, "never written");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        wb.lsp_written();
        assert!(!file.exists() && to.is_file());
        wb.on_response(written);
        while !wb.language.writings.is_empty() {
            assert!(start.elapsed().as_secs() < 20, "never renamed");
            std::thread::sleep(std::time::Duration::from_millis(2));
            wb.lsp_written();
        }
        assert!(file.is_file() && !to.exists() && !wb.docs[0].is_dirty());
    }

    /// Saved under another name while it is saved under the first: the answer
    /// of the first says nothing of the second.
    #[test]
    fn a_save_under_another_name_waits_for_its_own_answer() {
        struct Chosen(PathBuf);
        impl Dialogs for Chosen {
            fn open_file(&mut self, _: Option<&Path>) -> Option<PathBuf> {
                None
            }
            fn open_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
                None
            }
            fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
                Some(self.0.clone())
            }
        }
        let (place, file) = Place::new("another");
        let (mut wb, written) = saving(&file);
        let to = place.0.join("b.txt");
        wb.dialogs = Box::new(Chosen(to.clone()));
        assert!(wb.save_as(0));
        wb.on_response(written);
        assert!(wb.docs[0].is_dirty(), "saved by the answer of the other");
        assert!(wb.docs[0].saving.is_some());
        wb.wait_until_idle();
        assert!(!wb.docs[0].is_dirty() && wb.docs[0].saving.is_none());
        for file in [file, to] {
            assert_eq!(std::fs::read_to_string(file).unwrap(), "mine one\n");
        }
    }
}
