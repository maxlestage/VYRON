//! The links of Markdown checked as you write, without a language server:
//! a file that is not there, a title the document does not have. They are
//! put with the problems, underlined in the text.

use crate::workbench::Workbench;
use std::collections::HashSet;
use std::ops::Range as Span;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::mpsc::channel;
use std::time::Instant;
use vyron_core::Language;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{readable, real, shown};
pub use vyron_editor_view::markdown_links::*;
use vyron_filesystem::{By, Changes, DocumentId, Door};
use vyron_lsp::Value;
use vyron_lsp::proto::{Diagnostic, Encoding as Places, Location, Position, Range};
use vyron_panel::host::Host;
use vyron_panel::task::{Ended, Task, Writes};
use vyron_panel::unread::Unread;

impl Workbench {
    /// The text of the Markdown title on the line of the caret, when no
    /// server serves the document: what F2 renames.
    pub(crate) fn markdown_title_at_caret(&self) -> Option<String> {
        let doc = &self.docs[self.active?];
        if doc.language != Language::Markdown
            || doc
                .path
                .as_ref()
                .is_some_and(|p| self.language.lsp.serves(p, false))
        {
            return None;
        }
        let rope = doc.buffer.rope();
        let line = rope.char_to_line(doc.buffer.selection().head);
        headings(&doc.buffer.text())
            .iter()
            .find(|h| h.line == line)?;
        let text = rope.line(line).to_string();
        let span = title_span(&text)?;
        Some(text.chars().skip(span.start).take(span.len()).collect())
    }

    /// Renames the Markdown title on the line of a character, and writes
    /// again the links of the project that lead to the titles whose anchors
    /// change; false when there is no such title there.
    pub(crate) fn markdown_rename_title(
        &mut self,
        name: &str,
        doc_id: DocumentId,
        at: usize,
    ) -> bool {
        let Some(index) = self.docs.iter().position(|d| d.id == doc_id) else {
            return false;
        };
        let doc = &self.docs[index];
        if doc.language != Language::Markdown
            || doc
                .path
                .as_ref()
                .is_some_and(|p| self.language.lsp.serves(p, false))
        {
            return false;
        }
        if doc.buffer.is_read_only() {
            let text = fill(self.strings().read_only_refused, &[&doc.title()]);
            self.say(Level::Warn, text);
            return true;
        }
        let rope = doc.buffer.rope();
        let line = rope.char_to_line(at.min(rope.len_chars()));
        let before = doc.buffer.text();
        if !headings(&before).iter().any(|h| h.line == line) {
            return false;
        }
        let name = name.trim();
        let line_text = rope.line(line).to_string();
        let Some(span) = title_span(&line_text) else {
            return false;
        };
        if name.is_empty() {
            return true;
        }
        let start = rope.line_to_char(line);
        let title = start + span.start..start + span.end;
        self.docs[index]
            .buffer
            .apply_edits(&[(title, name.to_owned())]);
        let after = self.docs[index].buffer.text();
        let renamed = renamed_anchors(&before, &after);
        let this = self.docs[index]
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from("untitled.md"));
        let scope = self.docs[index]
            .path
            .as_ref()
            .and_then(|_| self.root().or_else(|| this.parent().map(Path::to_path_buf)));
        let t = self.strings();
        let (mut links, mut files, mut left) = (0, 0, Vec::new());
        let mut open = HashSet::new();
        for (i, doc) in self.docs.iter_mut().enumerate() {
            // Without a file, only this document knows its titles.
            let file = match &doc.path {
                Some(file) => file.clone(),
                None if i == index => this.clone(),
                None => continue,
            };
            let markdown = doc.language == Language::Markdown || is_markdown(&file);
            if !markdown || (scope.is_none() && i != index) {
                continue;
            }
            let edits = rename_anchors(&doc.buffer.text(), &file, &this, &renamed);
            open.insert(file);
            if edits.is_empty() {
                continue;
            }
            if doc.buffer.is_read_only() {
                left.push(fill(t.read_only_refused, &[&doc.title()]));
                continue;
            }
            links += edits.len();
            files += 1;
            doc.buffer.apply_edits(&edits);
        }
        self.editing.md_links.checked.clear();
        let Some(scope) = scope.filter(|_| !renamed.is_empty()) else {
            let text = fill(t.md_title_renamed, &[&links, &files]);
            vyron_tools::say_written(self, Some(text), &left);
            return true;
        };
        // The files that are not open: one gesture, told once.
        let door = self.links_door(&scope);
        let under = scope.clone();
        let work = move |door: &mut Door, looked: &AtomicUsize, _: &AtomicBool| {
            let mut closed = markdown_files(&scope);
            closed.retain(|file| !open.contains(file));
            rename_on_disk(door, &closed, &this, &renamed, looked)
        };
        let project = self.root();
        let follows = (Follows::Titles, under, project);
        self.markdown_follow_on_disk(door, work, (links, files), left, follows);
        true
    }

    /// Writes the links of the files on the disk on a thread of its own, with
    /// what the open documents had already: links, documents, those left; and
    /// what the links follow, in which folder of which project. It starts from
    /// what the one before left.
    fn markdown_follow_on_disk(
        &mut self,
        mut door: Door,
        work: impl FnOnce(&mut Door, &AtomicUsize, &AtomicBool) -> OnDisk + Send + 'static,
        open: (usize, usize),
        left: Vec<String>,
        (what, scope, project): (Follows, PathBuf, Option<PathBuf>),
    ) {
        let looked = Arc::new(AtomicUsize::new(0));
        let count = looked.clone();
        let writes = Writes::begin_in(&scope);
        // Nothing is sent: it is over when the sender goes, lost or not.
        let (over, last) = channel::<()>();
        let before = self.editing.md_links.last.replace(last);
        let job = Task::spawn("vyron-links", &self.repaint, move |worker| {
            let (_writes, _over) = (writes, over);
            if let Some(before) = before {
                let _ = before.recv();
            }
            let done = work(&mut door, &count, worker.stop_flag());
            (done, door.close())
        });
        self.editing.md_links.following.push_back(Following {
            what,
            job,
            looked,
            open,
            left,
            scope,
            project,
        });
    }

    /// Lists the links of the project's Markdown files that lead to the
    /// title on the line of the caret, or else to the document itself;
    /// false when a server serves it (its own answer, then).
    pub(crate) fn markdown_references(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone() else {
            return false;
        };
        if doc.language != Language::Markdown || self.language.lsp.serves(&path, false) {
            return false;
        }
        let rope = doc.buffer.rope();
        let line = rope.char_to_line(doc.buffer.selection().head);
        let text = doc.buffer.text();
        let heading = headings(&text).into_iter().find(|h| h.line == line);
        let name = match &heading {
            Some(_) => rope
                .line(line)
                .trim()
                .trim_start_matches('#')
                .trim()
                .to_owned(),
            None => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let anchor = heading.map(|h| h.anchor);
        let base = match &self.explorer.tree {
            Some(tree) if path.starts_with(tree.root()) => tree.root().to_path_buf(),
            _ => path.parent().map(Path::to_path_buf).unwrap_or_default(),
        };
        let mut files = markdown_files(&base);
        if !files.iter().any(|f| f == &path) {
            files.push(path.clone());
        }
        let mut found = Vec::new();
        for file in files {
            let text = match self.docs.iter().find(|d| d.is_file(&file)) {
                Some(d) => d.buffer.text(),
                None => {
                    let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_READ);
                    match small.then(|| std::fs::read_to_string(&file).ok()).flatten() {
                        Some(text) => text,
                        None => continue,
                    }
                }
            };
            for (line, character) in links_to(&text, &file, &path, anchor.as_deref()) {
                let at = Position { line, character };
                found.push(Location {
                    path: file.clone(),
                    range: Range { start: at, end: at },
                });
            }
        }
        let t = self.strings();
        if found.is_empty() {
            self.markdown_say(t.lsp_no_references.to_owned(), &base);
        } else {
            let title = fill(t.lsp_references_of, &[&name, &found.len()]);
            self.lsp_show_places(title, &found, Places::Utf32);
            let unread = self.markdown_unread(&base).text(t);
            if let Some(places) = &mut self.language.lsp.places {
                places.unread = unread;
            }
        }
        true
    }

    /// The door for the links of the Markdown files of a folder.
    fn links_door(&self, scope: &Path) -> Door {
        self.door(scope).in_batch()
    }

    /// The Markdown files under a folder that are only online: their links
    /// are not read.
    fn markdown_unread(&self, base: &Path) -> Unread {
        match self.unread() {
            Unread::Files(away, _) => {
                let count = away.files_under(base).filter(|f| is_markdown(f)).count();
                Unread::Files(away, count)
            }
            other => other,
        }
    }

    /// Says what was done with the links of the Markdown files under a
    /// folder, and that some were not read.
    fn markdown_say(&mut self, text: String, base: &Path) {
        match self.markdown_unread(base).text(self.strings()) {
            Some(unread) => self.say(Level::Warn, format!("{text} {unread}")),
            None => self.say(Level::Info, text),
        }
    }

    /// The same for a work that is over, with the files whose links could not
    /// be written, and the name of its project if it was left.
    fn markdown_say_left(&mut self, text: Option<String>, left: &[String], of: &Following) {
        let named = |wb: &Workbench, text| match &of.project {
            Some(project) => wb.of_project(project, text),
            None => text,
        };
        if left.is_empty() {
            if let Some(text) = text {
                let text = named(self, text);
                self.markdown_say(text, &of.scope);
            }
            return;
        }
        let unread = self.markdown_unread(&of.scope).text(self.strings());
        let text: Vec<String> = text.into_iter().chain(unread).collect();
        let written = (!text.is_empty()).then(|| text.join(" "));
        if let Some((level, text)) = vyron_tools::written_and_left(self.strings(), written, left) {
            let text = named(self, text);
            self.say(level, text);
        }
    }

    /// Where the Markdown link at a character of a document leads, and
    /// the characters it covers; none outside Markdown.
    pub(crate) fn markdown_follow(
        &self,
        index: usize,
        at: usize,
    ) -> Option<(Span<usize>, Followed)> {
        let doc = self.docs.get(index)?;
        if doc.language != Language::Markdown {
            return None;
        }
        let rope = doc.buffer.rope();
        if rope.len_bytes() > MAX_CHECKED {
            return None;
        }
        let text = rope.text();
        let at = text.char_indices().nth(at).map_or(text.len(), |(b, _)| b);
        let base = doc.path.as_ref().and_then(|p| p.parent());
        let online = |path: &Path| self.online_has(path);
        let (range, followed) = follow_at(&text, at, base, &online)?;
        let start = text[..range.start].chars().count();
        let chars = start..start + text[range].chars().count();
        Some((chars, followed))
    }

    /// Checks the links of the Markdown documents that changed, or not
    /// checked for a while, and puts their problems; takes back those of
    /// the files closed, or that a server took. At each frame.
    pub(crate) fn markdown_links_poll(&mut self) {
        self.markdown_links_followed();
        let t = self.strings();
        let now = Instant::now();
        let mut open: HashSet<PathBuf> = HashSet::new();
        for doc in &self.docs {
            let Some(path) = doc.path.clone() else {
                continue;
            };
            if doc.language != Language::Markdown || self.language.lsp.serves(&path, false) {
                continue;
            }
            open.insert(path.clone());
            let (id, version) = (doc.id, doc.buffer.version());
            if let Some(&(v, when)) = self.editing.md_links.checked.get(&id)
                && v == version
                && now.duration_since(when) < AGAIN
            {
                continue;
            }
            self.editing.md_links.checked.insert(id, (version, now));
            let list: Vec<Diagnostic> = match path.parent() {
                Some(base) if doc.buffer.rope().len_chars() <= MAX_CHECKED => {
                    let text = doc.buffer.rope().text();
                    broken_links(&text, base, &|path| self.online_has(path))
                        .iter()
                        .take(200)
                        .map(|l| diagnostic(doc, t, l))
                        .collect()
                }
                _ => Vec::new(),
            };
            let had = self.editing.md_links.owned.contains(&path);
            if list.is_empty() && !had {
                continue;
            }
            let same = had && self.language.lsp.diagnostics.get(&path) == Some(&list);
            if list.is_empty() {
                self.editing.md_links.owned.remove(&path);
            } else {
                self.editing.md_links.owned.insert(path.clone());
            }
            if !same {
                self.language.lsp.set_diagnostics(path, list);
            }
        }
        let gone: Vec<PathBuf> = self
            .editing
            .md_links
            .owned
            .difference(&open)
            .cloned()
            .collect();
        for path in gone {
            self.editing.md_links.owned.remove(&path);
            self.language.lsp.set_diagnostics(path, Vec::new());
        }
        let ids: HashSet<DocumentId> = self.docs.iter().map(|d| d.id).collect();
        self.editing
            .md_links
            .checked
            .retain(|id, _| ids.contains(id));
    }

    /// `from` was renamed or moved to `to`: the links of the Markdown files
    /// of the project that led to it lead there again, and those of a
    /// Markdown file that moved still lead where they did. The open
    /// documents at once; the files on the disk on a thread of their own,
    /// the whole project being looked at: that of the file, open or not now.
    pub(crate) fn markdown_links_follow(
        &mut self,
        from: &Path,
        to: &Path,
        project: Option<PathBuf>,
    ) {
        let folder = || to.parent().map(Path::to_path_buf);
        let Some(scope) = project.clone().or_else(folder) else {
            return;
        };
        let mut open = HashSet::new();
        let (mut links, mut files, mut left) = (0, 0, Vec::new());
        let t = self.strings();
        for doc in &mut self.docs {
            let Some(file) = doc.path.clone() else {
                continue;
            };
            if doc.language != Language::Markdown {
                continue;
            }
            open.insert(file.clone());
            let before = vyron_filesystem::ops::moved(&file, to, from).unwrap_or(file.clone());
            let (Some(old_dir), Some(new_dir)) = (before.parent(), file.parent()) else {
                continue;
            };
            let edits = follow_move(&doc.buffer.text(), old_dir, new_dir, from, to);
            if edits.is_empty() {
                continue;
            }
            if doc.buffer.is_read_only() {
                left.push(fill(t.read_only_refused, &[&doc.title()]));
                continue;
            }
            links += edits.len();
            files += 1;
            doc.buffer.apply_edits(&edits);
        }
        let door = self.links_door(&scope);
        let under = scope.clone();
        let (from, to) = (from.to_path_buf(), to.to_path_buf());
        let work = move |door: &mut Door, looked: &AtomicUsize, stop: &AtomicBool| {
            follow_on_disk(door, &scope, &open, (&from, &to), looked, stop)
        };
        let follows = (Follows::File, under, project);
        self.markdown_follow_on_disk(door, work, (links, files), left, follows);
    }

    /// Tells and says what the updates of the links that are over changed.
    pub(crate) fn markdown_links_followed(&mut self) {
        // One after another, as they are written.
        while let Some(first) = self.editing.md_links.following.front_mut() {
            let Some(ended) = first.job.poll() else {
                return;
            };
            let Some(mut f) = self.editing.md_links.following.pop_front() else {
                return;
            };
            let t = self.strings();
            let (done, told) = match ended {
                Ended::Done(done) => done,
                // Nobody knows which it wrote before it stopped.
                Ended::Lost => {
                    let folder = f.scope.file_name().unwrap_or(f.scope.as_os_str());
                    let folder = folder.to_string_lossy();
                    self.files_changed(Changes::anything_in(By::Tool, real(&f.scope)));
                    self.say(Level::Error, fill(t.task_lost, &[&folder]));
                    continue;
                }
            };
            self.files_changed(told);
            let (links, files) = (f.open.0 + done.links, f.open.1 + done.files);
            let mut left = std::mem::take(&mut f.left);
            let failed = done.failed.iter();
            left.extend(failed.map(|(file, why)| self.not_written(file, why)));
            // A title has its new name, even without a link.
            let text = match f.what {
                Follows::Titles => Some(t.md_title_renamed),
                Follows::File => (links > 0).then_some(t.md_links_moved),
            };
            if text.is_some() || !left.is_empty() {
                self.editing.md_links.checked.clear();
                let text = text.map(|text| fill(text, &[&links, &files]));
                self.markdown_say_left(text, &left, &f);
            } else if !self.markdown_unread(&f.scope).is_whole() {
                // Those that led to it can all be there.
                self.markdown_say(t.md_links_none_moved.to_owned(), &f.scope);
            }
        }
    }

    /// Lists in the palette the fixes of the broken link at the caret, or
    /// on its line; false if there is none there, or a server serves the
    /// file (its own fixes, then).
    pub(crate) fn markdown_link_actions(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone() else {
            return false;
        };
        if doc.language != Language::Markdown || self.language.lsp.serves(&path, false) {
            return false;
        }
        let Some(base) = path.parent() else {
            return false;
        };
        let text = doc.buffer.text();
        let caret = doc.buffer.selection().head;
        let (line, _) = doc.buffer.caret_position();
        let links = broken_links(&text, base, &|path| self.online_has(path));
        let line_of = |at: usize| text.chars().take(at).filter(|&c| c == '\n').count();
        let Some(link) = links
            .iter()
            .find(|l| l.start <= caret && caret <= l.end)
            .or_else(|| links.iter().find(|l| line_of(l.start) == line))
        else {
            return false;
        };
        let fixes = fixes(&text, base, link);
        let t = self.strings();
        let list = fixes
            .iter()
            .enumerate()
            .map(|(i, f)| vyron_lsp::proto::CodeAction {
                title: match f {
                    Fix::Replace(_, url) => fill(t.md_link_fix_use, &[url]),
                    Fix::Create(file) => fill(t.md_link_fix_create, &[&shown(file, Some(base))]),
                },
                kind: "quickfix".to_owned(),
                preferred: i == 0,
                edit: None,
                command: None,
                raw: Value::Null,
            })
            .collect();
        self.editing.md_links.fixes = Some((doc.at(), fixes));
        self.language.lsp.actions = Some(crate::lsp::Actions {
            doc: doc.id,
            server: LOCAL,
            read: Default::default(),
            list: Some(list),
        });
        self.open_palette(crate::palette::Mode::Actions);
        true
    }

    /// Does a fix of the palette: the address changed in the text, or the
    /// file made.
    pub(crate) fn markdown_link_fix(&mut self, i: usize) {
        let Some((read, fixes)) = &self.editing.md_links.fixes else {
            return;
        };
        let (read, Some(fix)) = (*read, fixes.get(i).cloned()) else {
            return;
        };
        let t = self.strings();
        match fix {
            Fix::Replace(range, url) => {
                let Some(d) = self.still(read) else {
                    return self.say_changed_meanwhile();
                };
                d.buffer.apply_edits(&[(range, url.clone())]);
                self.say(
                    Level::Info,
                    fill(t.action_done, &[&fill(t.md_link_fix_use, &[&url])]),
                );
            }
            Fix::Create(file) => {
                let why = self.online_taken(&file);
                if self.online_says_no(why) {
                    return;
                }
                let stem = file
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let markdown = !file
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
                let first = if markdown {
                    format!("# {stem}\n")
                } else {
                    String::new()
                };
                let made = self.tool_door(&file).and_then(|mut door| {
                    // Another program may have just made it: the link is good.
                    let made = match file.exists() {
                        true => Ok(()),
                        false => door.create(&file, first.as_bytes()),
                    };
                    self.files_changed(door.close());
                    made.map_err(|e| e.to_string())
                });
                match made {
                    Ok(()) => {
                        // Checked again at once: the link is good now.
                        self.editing.md_links.checked.clear();
                        self.say(Level::Info, fill(t.md_link_created, &[&readable(&file)]));
                    }
                    Err(e) => {
                        let text = self.not_written(&file, &e);
                        self.say(Level::Error, text);
                    }
                }
            }
        }
        self.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A note open, with a link that leads nowhere at the caret.
    fn with_broken_link(name: &str) -> (Workbench, PathBuf) {
        let place = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        let place = place.canonicalize().unwrap();
        std::fs::write(place.join("guide.md"), "# Guide\n").unwrap();
        std::fs::write(place.join("notes.md"), "# Notes\n\n[it](guid.md)\n").unwrap();
        let mut wb = Workbench::new(crate::Options {
            folder: Some(place.clone()),
            trust_folders: true,
            ..Default::default()
        });
        wb.open_path(place.join("notes.md"));
        wb.wait_until_idle();
        wb.docs[0].buffer.set_caret("# Notes\n\n[it".len(), false);
        (wb, place)
    }

    /// The fix chosen is for the text it was offered on: another one stays.
    #[test]
    fn a_fix_offered_on_another_text_changes_nothing() {
        let (mut wb, place) = with_broken_link("fix-late");
        assert!(wb.markdown_link_actions());
        let read = wb.docs[0].buffer.text();
        std::fs::write(place.join("notes.md"), format!("New\n\n{read}")).unwrap();
        assert_eq!(wb.reload_document(0), Some(true));
        wb.message = None;
        wb.markdown_link_fix(0);
        assert_eq!(wb.docs[0].buffer.text(), format!("New\n\n{read}"));
        let said = wb.message.take().unwrap().text;
        assert_eq!(said, wb.strings().ai_edit_changed);
        // Offered again on this one, it is done.
        let at = wb.docs[0].buffer.text().find("[it").unwrap() + 1;
        wb.docs[0].buffer.set_caret(at, false);
        assert!(wb.markdown_link_actions());
        wb.markdown_link_fix(0);
        assert!(wb.docs[0].buffer.text().ends_with("[it](guide.md)\n"));
        let _ = std::fs::remove_dir_all(&place);
    }

    /// The box of a new name was opened on a title: it is not for the title
    /// that took its place.
    #[test]
    fn a_name_typed_for_another_text_changes_nothing() {
        let (mut wb, place) = with_broken_link("name-late");
        wb.docs[0].buffer.set_caret(2, false);
        wb.lsp_start_rename();
        let asked = wb.language.lsp.rename.take().unwrap();
        std::fs::write(place.join("notes.md"), "# Other\n\n# Notes\n").unwrap();
        assert_eq!(wb.reload_document(0), Some(true));
        wb.message = None;
        wb.lsp_finish_rename("Ideas".into(), asked.doc, asked.at);
        assert_eq!(wb.docs[0].buffer.text(), "# Other\n\n# Notes\n");
        assert!(wb.message.is_some());
        wb.lsp_start_rename();
        let asked = wb.language.lsp.rename.take().unwrap();
        wb.lsp_finish_rename("Ideas".into(), asked.doc, asked.at);
        assert_eq!(wb.docs[0].buffer.text(), "# Ideas\n\n# Notes\n");
        let _ = std::fs::remove_dir_all(&place);
    }

    /// A title renamed twice, then its file, before anything is written: each
    /// change starts from what the one before left.
    #[test]
    fn changes_close_together_do_not_overwrite_each_other() {
        let place = std::env::temp_dir().join(format!("vyron-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        let place = place.canonicalize().unwrap();
        let guide = place.join("guide.md");
        std::fs::write(&guide, "# Guide\n\n## Setup\n").unwrap();
        let notes: Vec<PathBuf> = (0..200).map(|i| place.join(format!("{i:03}.md"))).collect();
        for note in &notes {
            std::fs::write(note, "[setup](guide.md#setup)\n").unwrap();
        }
        let mut wb = Workbench::new(crate::Options {
            folder: Some(place.clone()),
            trust_folders: true,
            ..Default::default()
        });
        wb.open_path(guide.clone());
        wb.wait_until_idle();
        let doc = wb.docs[0].id;
        let title = "# Guide\n\n## ".len();
        assert!(wb.markdown_rename_title("Instal", doc, title));
        assert!(wb.markdown_rename_title("Install", doc, title));
        assert!(wb.rename_path(&guide, &place.join("manual.md")));
        let start = Instant::now();
        while wb.editing.md_links.following() {
            assert!(start.elapsed().as_secs() < 60, "for ever");
            wb.markdown_links_followed();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let wrong = notes.iter().filter(|note| {
            let text = std::fs::read_to_string(note).unwrap();
            text != "[setup](manual.md#install)\n"
        });
        assert_eq!(wrong.count(), 0, "links that lead nowhere");
        // Told one after the other: the titles twice, the file, its links.
        let told = wb.files_told();
        let counts: Vec<usize> = told.iter().map(|changes| changes.files.len()).collect();
        assert_eq!(counts, [1, 200, 200, 200]);
        let _ = std::fs::remove_dir_all(&place);
    }
}
