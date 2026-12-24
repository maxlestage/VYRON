//! The links of Markdown checked as you write, without a language server:
//! a file that is not there, a title the document does not have. They are
//! put with the problems, underlined in the text.

use crate::workbench::Workbench;
use std::collections::HashSet;
use std::ops::Range as Span;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;
use vyron_core::Language;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{readable, shown};
pub use vyron_editor_view::markdown_links::*;
use vyron_filesystem::project::Job;
use vyron_lsp::Value;
use vyron_lsp::proto::{Diagnostic, Encoding, Location, Position, Range};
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
    pub(crate) fn markdown_rename_title(&mut self, name: &str, doc_id: u64, at: usize) -> bool {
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
        let mut files = vec![this.clone()];
        let scope = self.docs[index]
            .path
            .as_ref()
            .and_then(|_| self.root().or_else(|| this.parent().map(Path::to_path_buf)));
        if let Some(scope) = &scope {
            files.extend(markdown_files(scope).into_iter().filter(|f| *f != this));
            for d in &self.docs {
                if let Some(p) = &d.path
                    && d.language == Language::Markdown
                    && !files.contains(p)
                {
                    files.push(p.clone());
                }
            }
        }
        let mut changes = 0;
        let mut changed = 0;
        for file in files {
            if renamed.is_empty() {
                break;
            }
            let open = if file == this {
                Some(index)
            } else {
                self.docs.iter().position(|d| d.is_file(&file))
            };
            let text = match open {
                Some(i) => self.docs[i].buffer.text(),
                None => {
                    let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_READ);
                    match small.then(|| std::fs::read_to_string(&file).ok()).flatten() {
                        Some(text) => text,
                        None => continue,
                    }
                }
            };
            let edits = rename_anchors(&text, &file, &this, &renamed);
            if edits.is_empty() {
                continue;
            }
            changes += edits.len();
            changed += 1;
            match open {
                Some(i) => self.docs[i].buffer.apply_edits(&edits),
                None => {
                    let mut chars: Vec<char> = text.chars().collect();
                    for (range, new) in edits.iter().rev() {
                        chars.splice(range.clone(), new.chars());
                    }
                    let new: String = chars.into_iter().collect();
                    if let Err(e) = std::fs::write(&file, new) {
                        self.say(Level::Error, format!("{}: {e}", readable(&file)));
                    }
                }
            }
        }
        self.editing.md_links.checked.clear();
        let t = self.strings();
        let text = fill(t.md_title_renamed, &[&changes, &changed]);
        match scope.filter(|_| !renamed.is_empty()) {
            Some(scope) => self.markdown_say(text, &scope),
            None => self.say(Level::Info, text),
        }
        true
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
            self.lsp_show_places(title, &found, Encoding::Utf32);
            let unread = self.markdown_unread(&base).text(t);
            if let Some(places) = &mut self.language.lsp.places {
                places.unread = unread;
            }
        }
        true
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
        let ids: HashSet<u64> = self.docs.iter().map(|d| d.id).collect();
        self.editing
            .md_links
            .checked
            .retain(|id, _| ids.contains(id));
    }

    /// `from` was renamed or moved to `to`: the links of the Markdown files
    /// of the project that led to it lead there again, and those of a
    /// Markdown file that moved still lead where they did. The open
    /// documents at once; the files on the disk on a thread of their own,
    /// the whole project being looked at.
    pub(crate) fn markdown_links_follow(&mut self, from: &Path, to: &Path) {
        let Some(scope) = self.root().or_else(|| to.parent().map(Path::to_path_buf)) else {
            return;
        };
        let mut open = HashSet::new();
        let (mut links, mut files) = (0, 0);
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
            links += edits.len();
            files += 1;
            doc.buffer.apply_edits(&edits);
        }
        let looked = Arc::new(AtomicUsize::new(0));
        let count = looked.clone();
        let under = scope.clone();
        let (from, to) = (from.to_path_buf(), to.to_path_buf());
        let job = Job::start(
            move |cancel| follow_on_disk(&scope, &open, (&from, &to), &count, cancel),
            self.waker(),
        );
        self.editing.md_links.following.push(Following {
            job,
            looked,
            open: (links, files),
            scope: under,
        });
    }

    /// Says what the updates of the links that are over changed.
    pub(crate) fn markdown_links_followed(&mut self) {
        let mut i = 0;
        while i < self.editing.md_links.following.len() {
            let Some(done) = self.editing.md_links.following[i].job.answer() else {
                i += 1;
                continue;
            };
            let f = self.editing.md_links.following.remove(i);
            let (links, files) = (f.open.0 + done.links, f.open.1 + done.files);
            for e in done.failed {
                self.say(Level::Error, e);
            }
            if links > 0 {
                self.editing.md_links.checked.clear();
                let t = self.strings();
                let text = fill(t.md_links_moved, &[&links, &files]);
                self.markdown_say(text, &f.scope);
            } else if !self.markdown_unread(&f.scope).is_whole() {
                // Those that led to it can all be there.
                let t = self.strings();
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
        self.editing.md_links.fixes = fixes;
        self.language.lsp.actions = Some(crate::lsp::Actions {
            doc: doc.id,
            server: LOCAL,
            list: Some(list),
        });
        self.open_palette(crate::palette::Mode::Actions);
        true
    }

    /// Does a fix of the palette: the address changed in the text, or the
    /// file made.
    pub(crate) fn markdown_link_fix(&mut self, i: usize) {
        let Some(fix) = self.editing.md_links.fixes.get(i).cloned() else {
            return;
        };
        let t = self.strings();
        match fix {
            Fix::Replace(range, url) => {
                let Some(d) = self.active_document_mut() else {
                    return;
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
                let made = file
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| {
                        if file.exists() {
                            return Ok(());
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
                        std::fs::write(&file, first)
                    });
                match made {
                    Ok(()) => {
                        // Checked again at once: the link is good now.
                        self.editing.md_links.checked.clear();
                        self.say(Level::Info, fill(t.md_link_created, &[&readable(&file)]));
                    }
                    Err(e) => self.say(Level::Error, format!("{}: {e}", readable(&file))),
                }
            }
        }
        self.focus_editor = true;
    }
}
