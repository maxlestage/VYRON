//! What the servers change: renaming, code actions, formatting, imports.

use super::*;
use vyron_core::paths::real;
use vyron_filesystem::{Changes, DocumentId, What};
use vyron_lsp::proto::FileChange;

/// How many files a server is told of in one message.
const WATCHED: usize = 500;

/// What a server of the folder `root` is told of files that changed, by the
/// paths it knows. Where nobody knows which files changed, nothing.
pub(crate) fn watched(changes: &Changes, root: &Path) -> Vec<(PathBuf, FileChange)> {
    // They are told as the disk names them, and a server may not.
    let there = real(root);
    let mut files = Vec::new();
    let mut add = |path: &Path, what| {
        if let Ok(inside) = path.strip_prefix(&there) {
            files.push((root.join(inside), what));
        }
    };
    for change in &changes.files {
        match &change.what {
            What::Created => add(&change.path, FileChange::Created),
            What::Written => add(&change.path, FileChange::Changed),
            What::Deleted => add(&change.path, FileChange::Deleted),
            What::Moved { from } => {
                add(from, FileChange::Deleted);
                add(&change.path, FileChange::Created);
            }
        }
    }
    files
}

impl Workbench {
    /// Before `from` is renamed `to`: asks the servers that care what
    /// refers to it (imports, `mod`), to change it with the name. False
    /// when none does: rename at once.
    pub(crate) fn lsp_will_rename(&mut self, from: &Path, to: &Path) -> bool {
        if self.language.lsp.file_rename.is_some() {
            return false;
        }
        let folder = from.is_dir();
        let asked: Vec<usize> = (0..self.language.lsp.servers.len())
            .filter(|&s| {
                let server = &self.language.lsp.servers[s];
                matches!(server.state, ServerState::Ready)
                    && server.client.is_some()
                    && proto::filters_match(&server.caps.will_rename, from, folder)
            })
            .collect();
        if asked.is_empty() {
            return false;
        }
        let params = proto::rename_files(&[(from.to_path_buf(), to.to_path_buf())]);
        for &s in &asked {
            let pending = Pending::WillRename(self.lsp_texts_read(s));
            self.lsp_request(s, "workspace/willRenameFiles", params.clone(), pending);
        }
        self.language.lsp.file_rename = Some(FileRename {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            waiting: asked.len(),
            wanted: Vec::new(),
            since: std::time::Instant::now(),
        });
        let t = self.strings();
        self.say(Level::Info, t.lsp_file_rename_asking.to_owned());
        true
    }

    pub(super) fn lsp_will_rename_answered(&mut self, wanted: Option<Wanted>) {
        let Some(r) = &mut self.language.lsp.file_rename else {
            return;
        };
        r.wanted.extend(wanted);
        r.waiting = r.waiting.saturating_sub(1);
        if r.waiting == 0 {
            self.lsp_finish_file_rename();
        }
    }

    /// Whether the server found nothing to change while one of the texts it
    /// has was changing: some answer that way rather than with an error, and
    /// it does not mean that nothing had to.
    pub(super) fn lsp_gave_up(&self, s: usize, p: &Pending, v: &Value) -> bool {
        let Some(read) = p.read() else {
            return false;
        };
        let has = &self.language.lsp.servers[s].open;
        let moved = self
            .docs
            .iter()
            .any(|d| read.changed(d) && d.path.as_ref().is_some_and(|path| has.contains_key(path)));
        moved
            && match p {
                Pending::Rename(_) | Pending::WillRename(_) => proto::workspace_edit(v).is_empty(),
                _ => proto::code_actions(v).is_empty(),
            }
    }

    /// The text changed while the server worked: nothing is done, the person
    /// asks again.
    pub(super) fn lsp_ask_again(&mut self, p: &Pending, ctx: &egui::Context) {
        if matches!(p, Pending::WillRename(_)) {
            self.lsp_leave_file_rename();
        }
        self.say_changed_meanwhile();
        ctx.request_repaint();
    }

    /// The file keeps its name, and what the servers still answer is too late.
    pub(super) fn lsp_leave_file_rename(&mut self) -> Option<FileRename> {
        let lsp = &mut self.language.lsp;
        lsp.pending
            .retain(|_, p| !matches!(p, Pending::WillRename(_)));
        lsp.file_rename.take()
    }

    /// The servers answered (or took too long): what refers to the file
    /// changes, then the file is renamed.
    pub(crate) fn lsp_finish_file_rename(&mut self) {
        // It waits for its save: what refers to it would change, and not it.
        let from = self.language.lsp.file_rename.as_ref().map(|r| &r.from);
        if from.is_some_and(|from| self.being_saved(from).is_some()) {
            return;
        }
        let Some(r) = self.lsp_leave_file_rename() else {
            return;
        };
        // Before anything: what refers to the file would lead nowhere. A
        // download can have ended since the servers were asked.
        let why = self.online_not_renamed(&r.from, &r.to);
        if self.online_says_no(why) {
            return;
        }
        self.lsp_change(r.wanted, Then::RenameFile(r.from, r.to));
    }

    /// Files changed on the disk, open or not: the servers ready hear of those
    /// of their folder.
    pub(crate) fn lsp_files_changed(&self, changes: &Changes) {
        for server in &self.language.lsp.servers {
            let Some(client) = server.client.as_ref() else {
                continue;
            };
            if !matches!(server.state, ServerState::Ready) {
                continue;
            }
            for part in watched(changes, &server.root).chunks(WATCHED) {
                let params = proto::did_change_watched_files(part);
                client.notify("workspace/didChangeWatchedFiles", params);
            }
        }
    }

    /// `from` was renamed `to`: the servers that care hear of it.
    pub(crate) fn lsp_did_rename(&mut self, from: &Path, to: &Path) {
        let folder = to.is_dir();
        let params = proto::rename_files(&[(from.to_path_buf(), to.to_path_buf())]);
        for server in &self.language.lsp.servers {
            if matches!(server.state, ServerState::Ready)
                && proto::filters_match(&server.caps.did_rename, to, folder)
                && let Some(c) = &server.client
            {
                c.notify("workspace/didRenameFiles", params.clone());
            }
        }
    }

    /// Opens the field of the new name of the symbol at the caret.
    pub(crate) fn lsp_start_rename(&mut self) {
        // A title of Markdown, without a server: its text, and its links.
        if let Some(text) = self.markdown_title_at_caret() {
            let doc = &self.docs[self.active.unwrap_or_default()];
            self.language.lsp.rename = Some(RenameBox {
                doc: doc.at(),
                at: doc.buffer.selection().head,
                text,
                pos: self.language.caret_anchor,
                focus: true,
            });
            return;
        }
        let Some((index, _)) = self.lsp_active(true) else {
            return;
        };
        let doc = &self.docs[index];
        let at = doc.buffer.selection().head;
        let word = word_around(doc, at);
        if word.is_empty() {
            return;
        }
        let text = doc.buffer.rope().slice(word.start, word.end);
        self.language.lsp.rename = Some(RenameBox {
            doc: doc.at(),
            at,
            text,
            pos: self.language.caret_anchor,
            focus: true,
        });
    }

    pub(crate) fn lsp_finish_rename(&mut self, name: String, doc: DocumentAt, at: usize) {
        // What was at that place is no longer there.
        if self.still(doc).is_none() {
            return self.say_changed_meanwhile();
        }
        let doc_id = doc.id;
        if self.markdown_rename_title(&name, doc_id, at) {
            return;
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        let doc = &self.docs[index];
        if doc.id != doc_id || name.trim().is_empty() {
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::rename(&path, to_lsp(doc, at, enc), name.trim());
        let pending = Pending::Rename(self.lsp_texts_read(s));
        self.lsp_request(s, "textDocument/rename", params, pending);
    }

    /// Puts the caret on a symbol of the list.
    /// Lists in the palette what the server offers to do at the caret, or
    /// for the selection: the fixes of the problems there first.
    pub(crate) fn lsp_code_actions(&mut self) {
        use crate::palette::Mode;
        if self
            .app
            .palette
            .as_ref()
            .is_some_and(|p| p.mode == Mode::Actions)
        {
            self.app.palette = None;
            return;
        }
        // A broken link of Markdown without a server: its own fixes.
        if self.markdown_link_actions() {
            return;
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.code_actions {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_act, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let id = doc.id;
        let path = doc.path.clone().unwrap_or_default();
        let r = doc.buffer.selection().range();
        let range = proto::Range {
            start: to_lsp(doc, r.start, enc),
            end: to_lsp(doc, r.end, enc),
        };
        // The problems on the lines of the selection.
        let problems: Vec<Value> = self
            .language
            .lsp
            .diagnostics
            .get(&path)
            .into_iter()
            .flatten()
            .filter(|d| {
                d.by.is_none()
                    && d.range.start.line <= range.end.line
                    && d.range.end.line >= range.start.line
            })
            .map(|d| d.raw.clone())
            .collect();
        let params = proto::code_action(&path, range, &problems);
        self.language.lsp.actions = Some(Actions {
            doc: id,
            server: s,
            read: self.lsp_texts_read(s),
            list: None,
        });
        self.lsp_request(
            s,
            "textDocument/codeAction",
            params,
            Pending::Actions { doc: id },
        );
        self.open_palette(Mode::Actions);
    }

    /// Does an action of the list: its changes, then its command.
    pub(crate) fn lsp_run_action(&mut self, i: usize) {
        let Some(actions) = &self.language.lsp.actions else {
            return;
        };
        let s = actions.server;
        if s == crate::markdown_links::LOCAL {
            self.markdown_link_fix(i);
            return;
        }
        let Some(action) = actions.list.as_ref().and_then(|l| l.get(i)).cloned() else {
            return;
        };
        // Its command too is for the text of the list.
        let read = actions.read.clone();
        let doc = self.docs.iter().find(|d| d.id == actions.doc);
        if !doc.is_some_and(|doc| read.is_still(doc)) {
            return self.say_changed_meanwhile();
        }
        if s < self.language.lsp.servers.len() {
            self.lsp_do_action(s, action, read, true);
        }
    }

    /// Applies the changes of an action and runs its command; asks the
    /// server for its changes first when they are not there yet. `read` is what
    /// the server had when it offered it.
    pub(super) fn lsp_do_action(
        &mut self,
        s: usize,
        action: proto::CodeAction,
        read: TextsRead,
        may_resolve: bool,
    ) {
        let enc = self.language.lsp.servers[s].encoding();
        if action.edit.is_none() && may_resolve && self.language.lsp.servers[s].caps.resolve_actions
        {
            self.lsp_request(s, "codeAction/resolve", action.raw, Pending::Resolve(read));
            return;
        }
        if let Some(edit) = &action.edit {
            let files = proto::workspace_edit(edit);
            let then = Then::Act(action.title, self.lsp_asker(s), action.command);
            self.lsp_change(vec![Wanted { enc, files, read }], then);
        } else if let Some((command, arguments)) = &action.command {
            self.lsp_run_command(s, command, arguments);
        }
    }

    pub(super) fn lsp_run_command(&mut self, s: usize, command: &str, arguments: &Value) {
        let params = proto::execute_command(command, arguments);
        self.lsp_request(s, "workspace/executeCommand", params, Pending::Command);
    }

    /// Asks the server of a document to format it before it is saved;
    /// false if it cannot (no server ready, no formatting), and the save
    /// goes on at once.
    pub(crate) fn lsp_format_before_save(&mut self, index: usize) -> bool {
        // Its server gives it to shfmt: `ruff_format` does, and knows why not.
        if self.docs[index].language == Language::Shell {
            return false;
        }
        let Some(s) = self.lsp_server_for(index) else {
            return false;
        };
        self.lsp_sync(index, s, true);
        let server = &self.language.lsp.servers[s];
        if !matches!(server.state, ServerState::Ready) || !server.caps.formatting {
            return false;
        }
        let doc = &self.docs[index];
        let path = doc.path.clone().unwrap_or_default();
        let indent = doc.buffer.indent;
        let params = proto::formatting(&path, indent.tab_size, indent.insert_spaces);
        let (id, version) = (doc.id, doc.buffer.version());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        self.language.lsp.format_saves.insert(id, deadline);
        let pending = Pending::FormatThenSave { doc: id, version };
        self.lsp_request(s, "textDocument/formatting", params, pending);
        true
    }

    /// The formatting before a save came (or failed): the save.
    pub(super) fn lsp_save_formatted(&mut self, doc: DocumentId) {
        if self.language.lsp.format_saves.remove(&doc).is_some()
            && let Some(i) = self.index_of(doc)
            && !self.write(i, true)
        {
            // What waited for it does not go on.
            self.tabs.closing_after_save.remove(&doc);
            self.app.quit_after_save = false;
            self.language.lsp.lens_run = None;
        }
    }

    /// Saves the documents whose server took too long to format them.
    pub(crate) fn lsp_format_timeouts(&mut self, ctx: &egui::Context) {
        if self.language.lsp.format_saves.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        let late: Vec<DocumentId> = self
            .language
            .lsp
            .format_saves
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        for doc in late {
            tracing::warn!("{}", self.strings().log_format_late);
            self.lsp_save_formatted(doc);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    pub(crate) fn lsp_format(&mut self) {
        if self.active.is_some_and(|i| self.ruff_format(i, false)) {
            return;
        }
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.formatting {
            if self.docs[index].language == Language::Python && !self.is_restricted() {
                self.say_python_needs_ruff();
                return;
            }
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_format, &[&name]));
            return;
        }
        let doc = &self.docs[index];
        let path = doc.path.clone().unwrap_or_default();
        let indent = doc.buffer.indent;
        let params = proto::formatting(&path, indent.tab_size, indent.insert_spaces);
        let pending = Pending::Format {
            doc: doc.id,
            version: doc.buffer.version(),
        };
        self.lsp_request(s, "textDocument/formatting", params, pending);
    }

    /// Formats the lines of the selection, or the line of the caret.
    pub(crate) fn lsp_format_selection(&mut self) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.range_formatting {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_format_range, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let rope = doc.buffer.rope();
        let r = doc.buffer.selection().range();
        // Whole lines: from the start of the first to the end of the last.
        let first = rope.char_to_line(r.start);
        let mut last = rope.char_to_line(r.end);
        if last > first && rope.line_to_char(last) == r.end {
            last -= 1;
        }
        let start = rope.line_to_char(first);
        let end = rope.line_to_char(last) + rope.line(last).chars().count();
        let range = proto::Range {
            start: to_lsp(doc, start, enc),
            end: to_lsp(doc, end, enc),
        };
        let path = doc.path.clone().unwrap_or_default();
        let indent = doc.buffer.indent;
        let params = proto::range_formatting(&path, range, indent.tab_size, indent.insert_spaces);
        let pending = Pending::Format {
            doc: doc.id,
            version: doc.buffer.version(),
        };
        self.lsp_request(s, "textDocument/rangeFormatting", params, pending);
    }

    /// Sorts the imports of the document and removes those not used, with
    /// the action of its server.
    pub(crate) fn lsp_organize_imports(&mut self) {
        let Some((index, s)) = self.lsp_active(true) else {
            return;
        };
        if !self.language.lsp.servers[s].caps.code_actions {
            let t = self.strings();
            let name = self.language.lsp.servers[s].spec.name;
            self.say(Level::Info, fill(t.lsp_cannot_act, &[&name]));
            return;
        }
        let enc = self.language.lsp.servers[s].encoding();
        let doc = &self.docs[index];
        let rope = doc.buffer.rope();
        let range = proto::Range {
            start: proto::Position::default(),
            end: to_lsp(doc, rope.len_chars(), enc),
        };
        let path = doc.path.clone().unwrap_or_default();
        let params = proto::code_action_only(&path, range, "source.organizeImports");
        let pending = Pending::OrganizeImports(self.lsp_texts_read(s));
        self.lsp_request(s, "textDocument/codeAction", params, pending);
    }
}

pub(super) fn rename_box(wb: &mut Workbench, ctx: &egui::Context, t: &Strings, colors: &Palette) {
    let Some(rb) = &mut wb.language.lsp.rename else {
        return;
    };
    let mut done = None;
    let mut cancel = false;
    egui::Area::new(Id::unique("vyron-rename"))
        .order(egui::Order::Foreground)
        .fixed_pos(rb.pos)
        .show(ctx, |ui| {
            popup_frame(colors).show(ui, |ui| {
                let title = ui.label(
                    RichText::new(t.lsp_rename_title)
                        .size(12.0)
                        .color(colors.text_muted),
                );
                let r = ui
                    .add(
                        egui::TextEdit::singleline(&mut rb.text)
                            .desired_width(260.0)
                            .font(FontId::monospace(13.0)),
                    )
                    .labelled_by(title.id);
                if rb.focus {
                    r.request_focus();
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                        let all = egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(rb.text.chars().count()),
                        );
                        state.cursor.set_char_range(Some(all));
                        state.store(ui.ctx(), r.id);
                    }
                    rb.focus = false;
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = Some((rb.text.clone(), rb.doc, rb.at));
                } else if ui.input(|i| i.key_pressed(Key::Escape)) || r.lost_focus() {
                    cancel = true;
                }
                ui.label(
                    RichText::new(t.lsp_rename_hint)
                        .size(10.5)
                        .color(colors.text_muted),
                );
            });
        });
    if let Some((name, doc, at)) = done {
        wb.language.lsp.rename = None;
        wb.lsp_finish_rename(name, doc, at);
        wb.focus_editor = true;
    } else if cancel {
        wb.language.lsp.rename = None;
        wb.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use vyron_git::online::{Access, Address};

    fn git(dir: &Path, args: &[&str]) {
        let mut c = Command::new("git");
        c.args([
            "-c",
            "user.name=Nora Petit",
            "-c",
            "user.email=nora@example.com",
        ]);
        c.args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
        let done = c.current_dir(dir).args(args).output().unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    }

    #[test]
    fn a_rename_that_is_refused_leaves_the_imports_as_they_were() {
        let home = std::env::temp_dir().join(format!("vyron-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (work, bare) = (home.join("work"), home.join("app.git"));
        std::fs::create_dir_all(work.join("docs")).unwrap();
        std::fs::write(work.join("main.py"), "import one\n").unwrap();
        std::fs::write(work.join("one.py"), "1\n").unwrap();
        std::fs::write(work.join("docs/two.py"), "2\n").unwrap();
        git(&work, &["init", "-q", "-b", "main"]);
        git(&work, &["add", "."]);
        git(&work, &["commit", "-q", "-m", "First"]);
        git(&home, &["clone", "-q", "--bare", "work", "app.git"]);
        git(&bare, &["config", "uploadpack.allowFilter", "true"]);
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        let paths = vyron_settings::Paths::under(&home.join("config"), &home.join("data"));
        let mut wb = Workbench::new(crate::Options {
            paths: Some(paths),
            trust_folders: true,
            ..Default::default()
        });
        let address = Address::for_tests(&bare);
        wb.open_online_light(&address, "main", &[], &Access::Own)
            .unwrap();
        let root = wb.online_trusts().unwrap();
        let edit = TextEdit {
            range: proto::Range {
                start: proto::Position {
                    line: 0,
                    character: 7,
                },
                end: proto::Position {
                    line: 0,
                    character: 10,
                },
            },
            text: "docs.two".into(),
        };
        // The server answered; the new name is one that is only online.
        wb.language.lsp.file_rename = Some(FileRename {
            from: root.join("one.py"),
            to: root.join("docs/two.py"),
            waiting: 0,
            wanted: vec![Wanted {
                enc: Encoding::Utf16,
                files: vec![proto::FileEdits {
                    path: root.join("main.py"),
                    version: None,
                    edits: vec![edit],
                }],
                read: TextsRead::default(),
            }],
            since: std::time::Instant::now(),
        });
        wb.lsp_finish_file_rename();
        let main = std::fs::read_to_string(root.join("main.py")).unwrap();
        assert_eq!(main, "import one\n");
        assert!(root.join("one.py").is_file() && !root.join("docs").exists());
        drop(wb);
        let _ = std::fs::remove_dir_all(&home);
    }
}
