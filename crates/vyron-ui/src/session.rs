//! The session: the folder and the tabs left open, with their carets, found
//! again at the next launch; each folder keeps its own tabs.

use crate::workbench::Workbench;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vyron_settings::{OpenFile, Session};

/// The files of a session still being opened.
#[derive(Debug, Default)]
pub(crate) struct Restoring {
    /// Where to put the caret of each file, once read, its bookmarks, and
    /// whether its tab is pinned.
    carets: HashMap<PathBuf, (usize, usize, Vec<usize>, bool)>,
    /// The tab to show once they are all there.
    active: Option<PathBuf>,
    /// The editor split in two, once they are all there: the file of the
    /// other side, and how.
    split: Option<(PathBuf, vyron_settings::OpenSplit)>,
}

impl Workbench {
    /// The tabs as they are now.
    fn current_session(&self) -> Session {
        let mut files = Vec::new();
        let mut active = None;
        let other = self.navigation.split.as_ref().map(|s| s.doc);
        let mut split = None;
        for (i, doc) in self.docs.iter().enumerate() {
            let Some(path) = &doc.path else {
                continue;
            };
            if self.active == Some(i) {
                active = Some(files.len());
            }
            if other == Some(doc.id)
                && let Some(s) = &self.navigation.split
            {
                split = Some(vyron_settings::OpenSplit {
                    file: files.len(),
                    down: s.down,
                    share: s.share,
                    chosen: self.navigation.pane.min(1),
                    ..Default::default()
                });
            }
            let (line, column) = doc.buffer.caret_position();
            files.push(OpenFile {
                path: path.clone(),
                line,
                column,
                bookmarks: doc.bookmarks.lines(),
                pinned: doc.pinned,
                ..OpenFile::default()
            });
        }
        let folder = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        // Those of an online project that are pages, not being here.
        let (pages, shown) = folder
            .as_deref()
            .map(|folder| self.online_session(folder))
            .unwrap_or_default();
        for page in pages {
            if files.iter().any(|f| f.path == page.path) {
                continue;
            }
            if shown.as_ref() == Some(&page.path) {
                active = Some(files.len());
            }
            files.push(page);
        }
        // Closed before the tabs of last time were all read: they stay.
        if let Some(restoring) = &self.files.restoring
            && let Some(last) = self.state.session(folder.as_deref())
        {
            for file in &last.files {
                let path = std::fs::canonicalize(&file.path).unwrap_or(file.path.clone());
                if restoring.carets.contains_key(&path) && !files.iter().any(|f| f.path == path) {
                    files.push(file.clone());
                }
                if restoring.active.as_ref() == Some(&path) {
                    active = files
                        .iter()
                        .position(|f| f.path == file.path || f.path == path);
                }
            }
        }
        Session {
            folder,
            files,
            active,
            terminals: self.terminal_session(),
            split,
            closed: self
                .tabs
                .closed
                .iter()
                .map(|t| vyron_settings::ClosedFile {
                    path: t.path.clone(),
                    line: t.line,
                    column: t.column,
                    place: t.place,
                    pinned: t.pinned,
                    group: t.group,
                    ..Default::default()
                })
                .collect(),
            // What this VYRON does not know follows from the session before.
            ..Session::default()
        }
    }

    /// Keeps the tabs of the folder open, and which folder it is.
    pub(crate) fn remember_session(&mut self) {
        let session = self.current_session();
        self.state.reopen = session.folder.clone();
        self.state.remember_session(session);
        self.save_state();
    }

    /// At launch, with nothing asked: the folder and the files of last time.
    pub(crate) fn restore_last_session(&mut self) {
        if !self.config.settings.files.restore_session {
            return;
        }
        match self.state.reopen.clone().filter(|f| f.is_dir()) {
            Some(folder) => self.open_folder(folder),
            None => self.restore_session(None),
        }
    }

    /// Opens again the tabs of a folder, or of the files opened alone.
    pub(crate) fn restore_session(&mut self, folder: Option<&Path>) {
        if !self.config.settings.files.restore_session {
            return;
        }
        let Some(session) = self.state.session(folder).cloned() else {
            return;
        };
        // The tabs closed last time can be opened again.
        self.tabs.closed = session
            .closed
            .iter()
            .map(|c| crate::workbench::ClosedTab {
                path: c.path.clone(),
                line: c.line,
                column: c.column,
                place: c.place,
                pinned: c.pinned,
                group: c.group,
            })
            .collect();
        self.tabs.close_group = self.tabs.closed.iter().map(|t| t.group).max().unwrap_or(0);
        self.restore_terminals(&session.terminals);
        let mut restoring = Restoring::default();
        let mut paths = Vec::new();
        for (i, file) in session.files.iter().enumerate() {
            if !file.path.is_file() {
                if self.online_page_back(file) && session.active == Some(i) {
                    restoring.active = Some(file.path.clone());
                }
                continue;
            }
            let path = std::fs::canonicalize(&file.path).unwrap_or(file.path.clone());
            if session.active == Some(i) {
                restoring.active = Some(path.clone());
            }
            if let Some(split) = &session.split
                && split.file == i
            {
                restoring.split = Some((path.clone(), split.clone()));
            }
            restoring.carets.insert(
                path.clone(),
                (file.line, file.column, file.bookmarks.clone(), file.pinned),
            );
            paths.push(path);
        }
        if paths.is_empty() {
            match restoring.active {
                Some(path) => self.online_show_page(&path),
                None => self.online_page_left(),
            }
            return;
        }
        self.files.restoring = Some(restoring);
        for path in paths {
            self.open_path(path);
        }
        self.restored(None);
    }

    /// A file of the session that is not read as a document: its caret, its
    /// bookmarks and its pin, for what is shown in its place.
    pub(crate) fn kept_of_session(&mut self, path: &Path) -> OpenFile {
        let restoring = self.files.restoring.as_mut();
        let kept = restoring.and_then(|r| r.carets.remove(path));
        let (line, column, bookmarks, pinned) = kept.unwrap_or_default();
        OpenFile {
            path: path.to_path_buf(),
            line,
            column,
            bookmarks,
            pinned,
            ..OpenFile::default()
        }
    }

    /// Whether a file being read is one of the session, and not one the
    /// person opens now.
    pub(crate) fn comes_back(&self, path: &Path) -> bool {
        let restoring = self.files.restoring.as_ref();
        restoring.is_some_and(|restoring| restoring.carets.contains_key(path))
    }

    /// A file of the session was read (or could not be): puts its caret
    /// back; once they are all there, shows the tab that was shown.
    pub(crate) fn restored(&mut self, path: Option<&Path>) {
        let Some(restoring) = &mut self.files.restoring else {
            return;
        };
        if let Some(path) = path
            && let Some((line, column, bookmarks, pinned)) = restoring.carets.remove(path)
            && let Some(d) = self.docs.iter_mut().find(|d| d.is_file(path))
        {
            d.bookmarks = crate::debug::Breakpoints::at(&bookmarks);
            d.pinned = pinned;
            let at = d.buffer.position_at(line, column);
            d.buffer.set_caret(at, false);
            d.view.scroll_to_caret = true;
        }
        // Those already open before need no reading.
        let docs = &self.docs;
        let opening = &self.files.opening;
        restoring
            .carets
            .retain(|p, _| opening.contains(p) && !docs.iter().any(|d| d.is_file(p)));
        if !restoring.carets.is_empty() {
            return;
        }
        let active = restoring.active.take();
        let split = restoring.split.take();
        self.files.restoring = None;
        if let Some(path) = active {
            match self.docs.iter().position(|d| d.is_file(&path)) {
                Some(i) => self.come_forward(i),
                None => self.online_show_page(&path),
            }
        }
        // The other side of the split editor, as it was.
        if let Some((path, how)) = split
            && self.active.is_some()
            && let Some(doc) = self.docs.iter().find(|d| d.is_file(&path))
        {
            let (main, extra) = doc.buffer.carets();
            self.navigation.split = Some(crate::split::Split {
                doc: doc.id,
                view: doc.view.clone(),
                main,
                extra,
                text: doc.buffer.rope().clone(),
                down: how.down,
                share: how
                    .share
                    .clamp(crate::split::SHARE_LEAST, 1.0 - crate::split::SHARE_LEAST),
            });
            self.navigation.pane = how.chosen.min(1);
        }
        // The limit of tabs, once the tab shown is known.
        self.keep_tab_limit();
    }
}
