//! The workbench: everything open in a VYRON window, and the commands that
//! act on it. Drawing is in [`crate::view`].

use crate::document::Document;
use crate::keys::Keymap;
use crate::look;
use crate::palette::PaletteState;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use vyron_core::i18n::fill;
use vyron_core::log::{Level, LogBuffer};
use vyron_core::{CommandId, Strings};
use vyron_editor::Indent;
use vyron_filesystem::{Exclude, FileTree, Nesting, ReadError, Request, Response, Worker};
use vyron_settings::{Paths, Settings, State, Theme, ThemeKind, ThemeSet};

/// The windows the system shows: open a file, open a folder, save as.
///
/// The application gives the real ones; tests give scripted answers.
pub trait Dialogs {
    /// Picks a file to open.
    fn open_file(&mut self, folder: Option<&Path>) -> Option<PathBuf>;
    /// Picks a folder to open.
    fn open_folder(&mut self, folder: Option<&Path>) -> Option<PathBuf>;
    /// Picks where to save a document.
    fn save_file(&mut self, folder: Option<&Path>, name: &str) -> Option<PathBuf>;
}

/// No dialogs: every question is cancelled.
#[derive(Debug, Default)]
pub struct NoDialogs;

impl Dialogs for NoDialogs {
    fn open_file(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        None
    }
    fn open_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        None
    }
    fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        None
    }
}

/// What a workbench starts with.
pub struct Options {
    /// Where the settings live; `None` keeps everything in memory (tests).
    pub paths: Option<Paths>,
    /// Where the log goes, shown in the Output panel.
    pub log: LogBuffer,
    /// The dialogs of the system.
    pub dialogs: Box<dyn Dialogs>,
    /// A folder to open at start.
    pub folder: Option<PathBuf>,
    /// Files to open at start.
    pub files: Vec<PathBuf>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            paths: None,
            log: LogBuffer::default(),
            dialogs: Box::new(NoDialogs),
            folder: None,
            files: Vec::new(),
        }
    }
}

/// The views of the left sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftView {
    /// The files of the project.
    Explorer,
    /// Search in the project.
    Search,
    /// Git.
    Git,
    /// Extensions.
    Extensions,
    /// Recent projects.
    Projects,
}

/// The views of the right sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightView {
    /// The assistant.
    Ai,
    /// Documentation.
    Docs,
    /// The document's details.
    Inspector,
    /// Project tools.
    Tools,
}

/// The views of the bottom panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomView {
    /// The terminal.
    Terminal,
    /// Problems.
    Problems,
    /// The debugger.
    Debug,
    /// The log.
    Output,
}

/// A question waiting for an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    /// Closing a document with changes.
    Close(u64),
    /// Quitting with documents with changes.
    Quit,
}

/// A message in the status bar.
#[derive(Debug, Clone)]
pub struct Message {
    /// The text.
    pub text: String,
    /// How serious it is.
    pub level: Level,
    /// When it appeared (egui time), to hide it later.
    pub since: Option<f64>,
}

/// Everything open in a VYRON window.
pub struct Workbench {
    pub(crate) paths: Option<Paths>,
    pub(crate) dialogs: Box<dyn Dialogs>,
    pub(crate) log: LogBuffer,
    /// The user's own settings (defaults and their file), edited by the preferences.
    pub(crate) user: Settings,
    /// Whether the user's file could be read: if not, it is never overwritten.
    pub(crate) user_ok: bool,
    /// The settings in effect: the user's, then the project's.
    pub(crate) settings: Settings,
    pub(crate) problems: Vec<String>,
    pub(crate) themes: ThemeSet,
    pub(crate) state: State,
    pub(crate) keymap: Keymap,
    keymap_mac: Option<bool>,
    worker: Worker,
    repaint: Arc<OnceLock<egui::Context>>,
    pub(crate) tree: Option<FileTree>,
    pub(crate) exclude: Arc<Exclude>,
    pub(crate) nesting: Arc<Nesting>,
    pub(crate) docs: Vec<Document>,
    pub(crate) active: Option<usize>,
    next_id: u64,
    untitled: usize,
    pub(crate) opening: HashSet<PathBuf>,
    pub(crate) left: LeftView,
    pub(crate) right: RightView,
    pub(crate) bottom: BottomView,
    pub(crate) palette: Option<PaletteState>,
    pub(crate) preferences: Option<crate::view::Preferences>,
    pub(crate) about: bool,
    pub(crate) confirm: Option<Confirm>,
    closing_after_save: HashSet<u64>,
    quit_after_save: bool,
    pub(crate) closing: bool,
    close_sent: bool,
    pub(crate) message: Option<Message>,
    pub(crate) queue: Vec<CommandId>,
    applied: Option<(String, f32)>,
    fonts_set: bool,
    /// The fonts asked for Neovim's screen, as they were last applied.
    nvim_fonts: Option<Vec<String>>,
    pub(crate) nvim_font_size: f32,
    pub(crate) nvim: Option<crate::nvim_view::NvimView>,
    nvim_pending: bool,
    nvim_announced: bool,
    nvim_followed: Option<PathBuf>,
    quit_after_nvim: bool,
    pub(crate) neovide: vyron_nvim::NeovideConfig,
    /// Where Neovim was found, with the settings in effect.
    nvim_found: Option<PathBuf>,
    /// The settings files that were read, in order.
    sources: Vec<PathBuf>,
    title: String,
    pub(crate) focus_editor: bool,
    /// Whether the "Open Editors" part of the explorer is unfolded.
    pub(crate) open_editors: bool,
}

impl Workbench {
    /// A workbench: reads the settings, the themes and the recent folders,
    /// and opens what was asked.
    pub fn new(options: Options) -> Workbench {
        let repaint: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
        let slot = repaint.clone();
        let worker = Worker::start(move || {
            if let Some(ctx) = slot.get() {
                ctx.request_repaint();
            }
        });
        let (themes, theme_problems) = match &options.paths {
            Some(paths) => ThemeSet::load(&paths.themes),
            None => (ThemeSet::built_in(), Vec::new()),
        };
        let state = options
            .paths
            .as_ref()
            .map(|p| {
                let mut s = State::load(&p.state);
                s.forget_missing();
                s
            })
            .unwrap_or_default();
        let mut wb = Workbench {
            paths: options.paths,
            dialogs: options.dialogs,
            log: options.log,
            user: Settings::default(),
            user_ok: true,
            settings: Settings::default(),
            problems: Vec::new(),
            themes,
            state,
            keymap: Keymap::default(),
            keymap_mac: None,
            worker,
            repaint,
            tree: None,
            exclude: Arc::new(Exclude::default()),
            nesting: Arc::new(Nesting::default()),
            docs: Vec::new(),
            active: None,
            next_id: 1,
            untitled: 0,
            opening: HashSet::new(),
            left: LeftView::Explorer,
            right: RightView::Inspector,
            bottom: BottomView::Output,
            palette: None,
            preferences: None,
            about: false,
            confirm: None,
            closing_after_save: HashSet::new(),
            quit_after_save: false,
            closing: false,
            close_sent: false,
            message: None,
            queue: Vec::new(),
            applied: None,
            fonts_set: false,
            nvim_fonts: None,
            nvim_font_size: 14.0,
            nvim: None,
            nvim_pending: false,
            nvim_announced: false,
            nvim_followed: None,
            quit_after_nvim: false,
            neovide: vyron_nvim::NeovideConfig::default(),
            nvim_found: None,
            sources: Vec::new(),
            title: String::new(),
            focus_editor: false,
            open_editors: true,
        };
        wb.load_settings(theme_problems);
        if wb.paths.is_some() {
            wb.neovide = vyron_nvim::neovide_config_file()
                .map(|p| vyron_nvim::NeovideConfig::read(&p))
                .unwrap_or_default();
            wb.nvim_found = vyron_nvim::find_program(&wb.settings.neovim.path, &wb.neovide);
        }
        wb.nvim_pending = wb.settings.neovim.enabled;
        if let Some(folder) = options.folder {
            wb.open_folder(folder);
        }
        for file in options.files {
            wb.open_path(file);
        }
        wb
    }

    // ── Reading ─────────────────────────────────────────────────────────

    /// The texts of the interface, in the language of the settings.
    pub fn strings(&self) -> &'static Strings {
        self.settings.locale().strings()
    }

    /// The settings in effect.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The problems found in the settings and themes.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// The open documents, in the order of their tabs.
    pub fn documents(&self) -> &[Document] {
        &self.docs
    }

    /// The document shown in the editor.
    pub fn active_document(&self) -> Option<&Document> {
        self.active.and_then(|i| self.docs.get(i))
    }

    /// The document shown in the editor.
    pub fn active_document_mut(&mut self) -> Option<&mut Document> {
        self.active.and_then(|i| self.docs.get_mut(i))
    }

    /// The open project.
    pub fn tree(&self) -> Option<&FileTree> {
        self.tree.as_ref()
    }

    /// The recent folders.
    pub fn recent_folders(&self) -> &[PathBuf] {
        &self.state.recent_folders
    }

    /// The question on screen, if any.
    pub fn confirm(&self) -> Option<Confirm> {
        self.confirm
    }

    /// The message of the status bar, if any.
    pub fn message(&self) -> Option<&Message> {
        self.message.as_ref()
    }

    /// Whether the command palette is open.
    pub fn palette_is_open(&self) -> bool {
        self.palette.is_some()
    }

    /// Whether the window is closing.
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// Whether files are still being read or written.
    pub fn is_busy(&self) -> bool {
        !self.opening.is_empty()
            || self.docs.iter().any(|d| d.saving.is_some())
            || self.tree.as_ref().is_some_and(|t| t.is_loading())
    }

    /// The theme in effect.
    pub fn theme(&self) -> &Theme {
        self.themes.get_or_default(&self.settings.appearance.theme)
    }

    /// The colors of the theme in effect.
    pub fn colors(&self) -> look::Palette {
        look::Palette::of(self.theme())
    }

    // ── Settings ────────────────────────────────────────────────────────

    fn load_settings(&mut self, mut problems: Vec<String>) {
        let project = self.tree.as_ref().map(|t| t.root().to_path_buf());
        match &self.paths {
            Some(paths) => {
                let user = Settings::load(paths, None);
                self.user_ok = user.problems.is_empty();
                self.user = user.settings;
                let loaded = Settings::load(paths, project.as_deref());
                problems.extend(loaded.problems);
                self.settings = loaded.settings;
                self.sources = loaded.sources;
            }
            None => self.settings = self.user.clone(),
        }
        let (settings, invalid) = self.settings.clone().validated();
        problems.extend(invalid);
        self.settings = settings;
        for p in &problems {
            tracing::warn!("{p}");
        }
        self.problems = problems;
        self.after_settings_change();
    }

    fn after_settings_change(&mut self) {
        let exclude = Exclude::new(&self.settings.files.exclude);
        let nest = &self.settings.explorer.file_nesting;
        let nesting = if nest.enabled {
            Nesting::new(&nest.patterns)
        } else {
            Nesting::default()
        };
        let explorer_changed = exclude != *self.exclude || nesting != *self.nesting;
        self.exclude = Arc::new(exclude);
        self.nesting = Arc::new(nesting);
        if explorer_changed && self.tree.is_some() {
            self.refresh_explorer();
        }
        let indent = Indent {
            tab_size: self.settings.editor.tab_size,
            insert_spaces: self.settings.editor.insert_spaces,
        };
        for doc in &mut self.docs {
            doc.buffer.indent = indent;
        }
        self.keymap_mac = None;
        if self.paths.is_some() {
            self.nvim_found = vyron_nvim::find_program(&self.settings.neovim.path, &self.neovide);
        }
    }

    /// Where Neovim is, if it was found.
    pub(crate) fn nvim_program(&self) -> Option<&Path> {
        self.nvim_found.as_deref()
    }

    /// The settings of Visual Studio Code, if there are some.
    pub(crate) fn vscode_file(&self) -> Option<&Path> {
        self.paths.as_ref().and_then(|p| p.vscode.as_deref())
    }

    /// The settings files that were read, in order.
    pub(crate) fn sources(&self) -> &[PathBuf] {
        &self.sources
    }

    /// Changes the user's settings, saves them, and applies them.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.user);
        if let Some(paths) = &self.paths {
            if self.user_ok {
                if let Err(e) = self.user.save(paths) {
                    let text = fill(self.strings().save_error, &[&paths.settings.display(), &e]);
                    self.say(Level::Error, text);
                }
            } else {
                // The file has a problem: it is not overwritten; the change
                // applies until VYRON closes.
                tracing::warn!("the settings file has a problem: the change is not saved");
            }
        }
        if self.paths.is_some() && self.user_ok {
            self.load_settings(Vec::new());
        } else {
            self.settings = self.user.clone();
            self.after_settings_change();
        }
    }

    /// Reads the settings and themes again.
    pub fn reload_settings(&mut self) {
        let theme_problems = match &self.paths {
            Some(paths) => {
                let (themes, problems) = ThemeSet::load(&paths.themes);
                self.themes = themes;
                problems
            }
            None => Vec::new(),
        };
        self.load_settings(theme_problems);
        let text = if self.problems.is_empty() {
            self.strings().settings_reloaded.to_owned()
        } else {
            fill(
                self.strings().settings_problem,
                &[&self.problems.join(" · ")],
            )
        };
        let level = if self.problems.is_empty() {
            Level::Info
        } else {
            Level::Warn
        };
        self.say(level, text);
    }

    // ── Messages ────────────────────────────────────────────────────────

    /// Shows a message in the status bar, and writes it to the log.
    pub fn say(&mut self, level: Level, text: String) {
        match level {
            Level::Error => tracing::error!("{text}"),
            Level::Warn => tracing::warn!("{text}"),
            _ => tracing::info!("{text}"),
        }
        self.message = Some(Message {
            text,
            level,
            since: None,
        });
    }

    // ── Folders ─────────────────────────────────────────────────────────

    /// Opens a project folder.
    pub fn open_folder(&mut self, folder: PathBuf) {
        let folder = std::fs::canonicalize(&folder).unwrap_or(folder);
        if !folder.is_dir() {
            let text = fill(
                self.strings().file_error,
                &[&folder.display(), &"not a folder"],
            );
            self.say(Level::Error, text);
            return;
        }
        tracing::info!("opening the folder {}", folder.display());
        if let Some(view) = &self.nvim {
            view.nvim.cd(&folder);
        }
        let mut tree = FileTree::new(folder.clone());
        let root = tree.needs_reading(&folder);
        self.tree = Some(tree);
        self.read_dirs(root.into_iter().collect());
        self.state.remember_folder(&folder);
        self.save_state();
        self.load_settings(Vec::new());
        self.left = LeftView::Explorer;
    }

    /// Closes the project folder; documents stay open.
    pub fn close_folder(&mut self) {
        self.tree = None;
        self.load_settings(Vec::new());
    }

    fn save_state(&mut self) {
        if let Some(paths) = &self.paths
            && let Err(e) = self.state.save(&paths.state)
        {
            tracing::warn!("could not save {}: {e}", paths.state.display());
        }
    }

    pub(crate) fn read_dirs(&mut self, dirs: Vec<PathBuf>) {
        for dir in dirs {
            self.worker.send(Request::ReadDir {
                dir,
                exclude: self.exclude.clone(),
                nesting: self.nesting.clone(),
            });
        }
    }

    /// Opens or closes a folder of the explorer.
    pub fn toggle_folder(&mut self, dir: &Path) {
        if let Some(tree) = &mut self.tree {
            let read = tree.toggle(dir);
            self.read_dirs(read.into_iter().collect());
        }
    }

    /// Reads the open folders of the explorer again.
    pub fn refresh_explorer(&mut self) {
        if let Some(tree) = &mut self.tree {
            let dirs = tree.refresh();
            self.read_dirs(dirs);
        }
    }

    // ── Documents ───────────────────────────────────────────────────────

    fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn indent(&self) -> Indent {
        Indent {
            tab_size: self.settings.editor.tab_size,
            insert_spaces: self.settings.editor.insert_spaces,
        }
    }

    /// A new document without a file.
    pub fn new_document(&mut self) {
        self.untitled += 1;
        let id = self.new_id();
        let name = format!("{}-{}", self.strings().untitled, self.untitled);
        let mut doc = Document::untitled(id, name);
        doc.buffer.indent = self.indent();
        self.docs.push(doc);
        self.activate(self.docs.len() - 1);
    }

    /// Opens a file (or a folder): in its tab if it is open already.
    pub fn open_path(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if path.is_dir() {
            self.open_folder(path);
            return;
        }
        if let Some(view) = &mut self.nvim {
            view.nvim.open(&path);
            view.focused_once = false;
            return;
        }
        if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
            self.activate(i);
            return;
        }
        if self.opening.insert(path.clone()) {
            let limit = self.settings.files.large_file_mb * 1024 * 1024;
            self.worker.send(Request::Open { path, limit });
        }
    }

    /// Shows a document.
    pub fn activate(&mut self, index: usize) {
        if index < self.docs.len() {
            self.active = Some(index);
            self.focus_editor = true;
            if let (Some(tree), Some(path)) = (&mut self.tree, self.docs[index].path.clone()) {
                let read = tree.reveal(&path);
                self.read_dirs(read);
            }
        }
    }

    /// Saves a document; asks where if it has no file. Returns false if cancelled.
    pub fn save(&mut self, index: usize) -> bool {
        if self.docs.get(index).is_none() {
            return false;
        }
        if self.docs[index].path.is_none() {
            return self.save_as(index);
        }
        let files = &self.settings.files;
        let (trim, final_newline) = (files.trim_trailing_whitespace, files.insert_final_newline);
        let doc = &mut self.docs[index];
        let text = doc.buffer.text();
        let tidy = vyron_filesystem::text::tidy(&text, trim, final_newline);
        if tidy != text {
            doc.buffer.set_text(&tidy);
        }
        let version = doc.buffer.version();
        doc.saving = Some(version);
        self.worker.send(Request::Save {
            document: doc.id,
            path: doc.path.clone().unwrap_or_default(),
            text: tidy,
            encoding: doc.encoding,
            line_ending: doc.line_ending,
            version,
        });
        true
    }

    /// Asks where to save a document, then saves it. Returns false if cancelled.
    pub fn save_as(&mut self, index: usize) -> bool {
        let Some(doc) = self.docs.get(index) else {
            return false;
        };
        let folder = doc
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.tree.as_ref().map(|t| t.root().to_path_buf()));
        let name = doc.title();
        let Some(path) = self.dialogs.save_file(folder.as_deref(), &name) else {
            return false;
        };
        self.docs[index].set_path(path);
        self.save(index)
    }

    /// Saves every document with changes. Returns false if one was cancelled.
    pub fn save_all(&mut self) -> bool {
        let dirty: Vec<usize> = (0..self.docs.len())
            .filter(|i| self.docs[*i].is_dirty())
            .collect();
        dirty.into_iter().all(|i| self.save(i))
    }

    /// Closes a document; asks first if it has changes.
    pub fn close(&mut self, index: usize) {
        let Some(doc) = self.docs.get(index) else {
            return;
        };
        if doc.is_dirty() {
            self.confirm = Some(Confirm::Close(doc.id));
        } else {
            self.remove(index);
        }
    }

    fn remove(&mut self, index: usize) {
        self.docs.remove(index);
        self.active = match self.active {
            _ if self.docs.is_empty() => None,
            Some(a) if a > index => Some(a - 1),
            Some(a) if a == index => Some(index.min(self.docs.len() - 1)),
            other => other,
        };
        self.focus_editor = self.active.is_some();
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    /// The number of documents with changes.
    pub fn dirty_count(&self) -> usize {
        self.docs.iter().filter(|d| d.is_dirty()).count()
    }

    /// Asks to quit; asks first if documents have changes.
    pub fn quit(&mut self) {
        if let Some(view) = &self.nvim {
            view.nvim.quit();
            self.quit_after_nvim = true;
        } else if self.dirty_count() > 0 {
            self.confirm = Some(Confirm::Quit);
        } else {
            self.closing = true;
        }
    }

    /// Answers the question on screen.
    pub fn answer(&mut self, answer: Answer) {
        let Some(question) = self.confirm.take() else {
            return;
        };
        match (question, answer) {
            (_, Answer::Cancel) => {}
            (Confirm::Close(id), Answer::Save) => {
                if let Some(i) = self.index_of(id)
                    && self.save(i)
                {
                    self.closing_after_save.insert(id);
                }
            }
            (Confirm::Close(id), Answer::DontSave) => {
                if let Some(i) = self.index_of(id) {
                    self.remove(i);
                }
            }
            (Confirm::Quit, Answer::Save) => {
                if self.save_all() {
                    self.quit_after_save = true;
                    self.check_quit();
                }
            }
            (Confirm::Quit, Answer::DontSave) => self.closing = true,
        }
    }

    fn check_quit(&mut self) {
        if self.quit_after_save
            && self.dirty_count() == 0
            && !self.docs.iter().any(|d| d.saving.is_some())
        {
            self.closing = true;
        }
    }

    // ── The worker's answers ────────────────────────────────────────────

    /// Takes the answers of the files thread.
    pub fn poll(&mut self) {
        for response in self.worker.answers() {
            self.on_response(response);
        }
    }

    /// Waits for the files thread to finish what it was asked (tests, scripts).
    pub fn wait_until_idle(&mut self) {
        while self.is_busy() {
            match self.worker.wait() {
                Some(response) => self.on_response(response),
                None => break,
            }
        }
    }

    fn on_response(&mut self, response: Response) {
        let t = self.strings();
        match response {
            Response::Dir { dir, result } => {
                if let Some(tree) = &mut self.tree
                    && dir.starts_with(tree.root())
                {
                    if let Err(e) = &result {
                        tracing::warn!("{}: {e}", dir.display());
                    }
                    tree.set_folder(dir, result);
                }
            }
            Response::Opened { path, result } => {
                self.opening.remove(&path);
                let name = path.display().to_string();
                match result {
                    Ok(decoded) => {
                        if decoded.lossy {
                            self.say(Level::Warn, fill(t.file_lossy, &[&name]));
                        }
                        let id = self.new_id();
                        let mut doc = Document::from_file(id, path, decoded);
                        doc.buffer.indent = self.indent();
                        self.docs.push(doc);
                        self.activate(self.docs.len() - 1);
                    }
                    Err(ReadError::TooLarge { size }) => {
                        let mb = format!("{:.1}", size as f64 / 1_048_576.0);
                        let text = fill(
                            t.file_too_large,
                            &[&name, &mb, &self.settings.files.large_file_mb],
                        );
                        self.say(Level::Warn, text);
                    }
                    Err(ReadError::Binary) => self.say(Level::Warn, fill(t.file_binary, &[&name])),
                    Err(ReadError::Io(e)) => {
                        self.say(Level::Error, fill(t.file_error, &[&name, &e]))
                    }
                }
            }
            Response::Saved {
                document,
                path,
                version,
                result,
            } => {
                let Some(i) = self.index_of(document) else {
                    return;
                };
                self.docs[i].saving = None;
                match result {
                    Ok(()) => {
                        if self.docs[i].buffer.version() == version {
                            self.docs[i].buffer.mark_saved();
                        }
                        let title = self.docs[i].title();
                        self.say(Level::Info, fill(t.saved, &[&title]));
                        if self.paths.as_ref().is_some_and(|p| p.settings == path)
                            || path.ends_with(".vyron/settings.toml")
                            || self
                                .paths
                                .as_ref()
                                .is_some_and(|p| path.starts_with(&p.themes))
                        {
                            self.reload_settings();
                        }
                        let changed = match (&mut self.tree, path.parent()) {
                            (Some(tree), Some(parent)) => tree.reload(parent),
                            _ => None,
                        };
                        self.read_dirs(changed.into_iter().collect());
                        if self.closing_after_save.remove(&document) && !self.docs[i].is_dirty() {
                            self.remove(i);
                        }
                        self.check_quit();
                    }
                    Err(e) => {
                        self.closing_after_save.remove(&document);
                        self.quit_after_save = false;
                        self.say(Level::Error, fill(t.save_error, &[&path.display(), &e]));
                    }
                }
            }
        }
    }

    // ── Commands ────────────────────────────────────────────────────────

    /// Runs a command.
    pub fn run(&mut self, command: CommandId) {
        tracing::debug!("command {command}");
        let active = self.active;
        match command {
            CommandId::NewFile => self.new_document(),
            CommandId::OpenFile => {
                let folder = self.tree.as_ref().map(|t| t.root().to_path_buf());
                if let Some(path) = self.dialogs.open_file(folder.as_deref()) {
                    self.open_path(path);
                }
            }
            CommandId::OpenFolder => {
                let folder = self.tree.as_ref().map(|t| t.root().to_path_buf());
                if let Some(path) = self.dialogs.open_folder(folder.as_deref()) {
                    self.open_folder(path);
                }
            }
            CommandId::Save => {
                if let Some(i) = active {
                    self.save(i);
                }
            }
            CommandId::SaveAs => {
                if let Some(i) = active {
                    self.save_as(i);
                }
            }
            CommandId::SaveAll => {
                self.save_all();
            }
            CommandId::CloseTab => {
                if let Some(i) = active {
                    self.close(i);
                }
            }
            CommandId::CloseFolder => self.close_folder(),
            CommandId::Quit => self.quit(),
            CommandId::Undo => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.undo();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::Redo => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.redo();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectAll => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_all();
                }
            }
            CommandId::CommandPalette => {
                self.palette = match self.palette {
                    Some(_) => None,
                    None => Some(PaletteState::default()),
                };
            }
            CommandId::ToggleLeftSidebar => self.change_settings(|s| s.layout.left_sidebar ^= true),
            CommandId::ToggleRightSidebar => {
                self.change_settings(|s| s.layout.right_sidebar ^= true)
            }
            CommandId::ToggleBottomPanel => self.change_settings(|s| s.layout.bottom_panel ^= true),
            CommandId::ToggleTheme => {
                let dark = self.theme().kind == ThemeKind::Dark;
                self.change_settings(|s| {
                    s.appearance.theme = if dark {
                        s.appearance.light_theme.clone()
                    } else {
                        s.appearance.dark_theme.clone()
                    };
                });
            }
            CommandId::ZoomIn => self.change_settings(|s| {
                s.appearance.ui_scale = ((s.appearance.ui_scale + 0.1) * 10.0).round() / 10.0
            }),
            CommandId::ZoomOut => self.change_settings(|s| {
                s.appearance.ui_scale =
                    ((s.appearance.ui_scale - 0.1).max(0.5) * 10.0).round() / 10.0
            }),
            CommandId::ZoomReset => self.change_settings(|s| s.appearance.ui_scale = 1.0),
            CommandId::NextTab | CommandId::PreviousTab => {
                if let Some(i) = active {
                    let n = self.docs.len();
                    let next = if command == CommandId::NextTab {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    };
                    self.activate(next);
                }
            }
            CommandId::OpenSettings => {
                if self.preferences.is_none() {
                    self.preferences = Some(crate::view::Preferences::new(&self.user));
                }
            }
            CommandId::OpenSettingsFile => {
                if let Some(paths) = self.paths.clone() {
                    if let Err(e) = Settings::create_if_missing(&paths) {
                        let text =
                            fill(self.strings().file_error, &[&paths.settings.display(), &e]);
                        self.say(Level::Error, text);
                    } else {
                        self.open_path(paths.settings);
                    }
                }
            }
            CommandId::ReloadSettings => self.reload_settings(),
            CommandId::ShowExplorer => {
                self.left = LeftView::Explorer;
                if !self.settings.layout.left_sidebar {
                    self.change_settings(|s| s.layout.left_sidebar = true);
                }
            }
            CommandId::RefreshExplorer => self.refresh_explorer(),
            CommandId::ToggleNeovim => {
                if let Some(view) = &self.nvim {
                    // Neovim asks about its unsaved buffers, then exits.
                    view.nvim.quit();
                    self.change_settings(|s| s.neovim.enabled = false);
                } else {
                    self.change_settings(|s| s.neovim.enabled = true);
                    self.nvim_pending = true;
                }
            }
            CommandId::About => self.about = true,
        }
    }

    // ── Neovim ──────────────────────────────────────────────────────────

    /// Whether the editor is a real Neovim.
    pub fn neovim_running(&self) -> bool {
        self.nvim.is_some()
    }

    /// Starts Neovim with the configuration of the user.
    fn start_nvim(&mut self) {
        self.nvim_pending = false;
        let t = self.strings();
        let Some(program) = vyron_nvim::find_program(&self.settings.neovim.path, &self.neovide)
        else {
            self.say(Level::Error, t.nvim_not_found.to_owned());
            return;
        };
        let files = self
            .active_document()
            .and_then(|d| d.path.clone())
            .into_iter()
            .collect();
        let repaint = self.repaint.clone();
        let config = vyron_nvim::Config {
            program,
            args: self.settings.neovim.args.clone(),
            cwd: self.tree.as_ref().map(|t| t.root().to_path_buf()),
            files,
            neovide: self.settings.neovim.neovide_compatible,
            size: (120, 40),
        };
        match vyron_nvim::Neovim::start(config, move || {
            if let Some(ctx) = repaint.get() {
                ctx.request_repaint();
            }
        }) {
            Ok(nvim) => {
                tracing::info!("neovim: {}", nvim.program().display());
                self.nvim = Some(crate::nvim_view::NvimView::new(nvim));
                self.nvim_announced = false;
            }
            Err(e) => self.say(Level::Error, fill(t.nvim_error, &[&e])),
        }
    }

    /// Takes what Neovim sent; notices when it exits.
    fn poll_nvim(&mut self) {
        if self.nvim_pending && self.repaint.get().is_some() {
            self.start_nvim();
        }
        let Some(view) = &mut self.nvim else {
            return;
        };
        view.nvim.poll();
        let version = view.nvim.version().map(String::from);
        let error = view.nvim.error().map(String::from);
        let current = view.nvim.current_file().map(Path::to_path_buf);
        if view.nvim.exited() {
            self.nvim = None;
            self.nvim_fonts = None;
            self.say(Level::Info, self.strings().nvim_exited.to_owned());
            if self.quit_after_nvim {
                self.quit_after_nvim = false;
                self.quit();
            }
            return;
        }
        if !self.nvim_announced
            && let Some(version) = version
        {
            self.nvim_announced = true;
            let t = self.strings();
            match error {
                Some(e) => self.say(Level::Error, fill(t.nvim_error, &[&e])),
                None => self.say(Level::Info, fill(t.nvim_started, &[&version])),
            }
        }
        if current != self.nvim_followed {
            if let (Some(tree), Some(file)) = (&mut self.tree, &current)
                && file.starts_with(tree.root())
            {
                let read = tree.reveal(file);
                self.read_dirs(read);
            }
            self.nvim_followed = current;
        }
    }

    /// The screen of Neovim, as text (for tests and scripts).
    pub fn neovim_screen(&self) -> Option<String> {
        Some(self.nvim.as_ref()?.nvim.screen().text())
    }

    /// The file of the current buffer of Neovim.
    pub(crate) fn nvim_file(&self) -> Option<&Path> {
        self.nvim.as_ref()?.nvim.current_file()
    }

    // ── The frame ───────────────────────────────────────────────────────

    /// Draws the window, and handles what happened.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let _ = self.repaint.set(ctx.clone());
        self.poll();
        self.poll_nvim();
        self.apply_look(&ctx);
        self.handle_window(&ctx);
        self.handle_shortcuts(&ctx);
        crate::view::draw(self, ui);
        for command in std::mem::take(&mut self.queue) {
            self.run(command);
        }
        if let Some(m) = &mut self.message {
            let now = ctx.input(|i| i.time);
            let since = *m.since.get_or_insert(now);
            if now - since > 8.0 {
                self.message = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        self.update_title(&ctx);
        if self.closing && !self.close_sent {
            self.close_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn apply_look(&mut self, ctx: &egui::Context) {
        let wanted = self.nvim.as_ref().map(|view| {
            let (families, size) =
                view.font(&self.neovide, self.settings.appearance.editor_font_size);
            self.nvim_font_size = size.clamp(4.0, 96.0);
            families
        });
        if !self.fonts_set || (wanted.is_some() && wanted != self.nvim_fonts) {
            let loaded = wanted.as_deref().and_then(crate::nvim_view::load_font);
            ctx.set_fonts(look::fonts_with(loaded));
            self.fonts_set = true;
            self.nvim_fonts = wanted;
        }
        let theme = self.theme().clone();
        let scale = self.settings.appearance.ui_scale;
        let key = (theme.name.clone(), scale);
        if self.applied.as_ref() != Some(&key) {
            let which = if theme.kind == ThemeKind::Dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            };
            ctx.set_theme(which);
            ctx.set_visuals_of(which, look::visuals(&theme));
            ctx.all_styles_mut(look::style);
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            if (ctx.zoom_factor() - scale).abs() > f32::EPSILON {
                ctx.set_zoom_factor(scale);
            }
            self.applied = Some(key);
        }
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        if self.keymap_mac != Some(mac) {
            self.keymap = Keymap::new(&self.settings.shortcuts(), mac);
            self.keymap_mac = Some(mac);
        }
    }

    fn handle_window(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            if let Some(view) = &self.nvim {
                // As in Neovide: Neovim asks about its unsaved buffers first.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                view.nvim.quit();
                self.quit_after_nvim = true;
            } else if self.dirty_count() > 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm = Some(Confirm::Quit);
            } else {
                self.closing = true;
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            self.open_path(path);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            return;
        }
        let editor = self
            .active_document()
            .map(|d| egui::Id::unique(("vyron-editor", d.id)));
        let focused = ctx.memory(|m| m.focused());
        let text_field_focused = focused.is_some() && focused != editor;
        let nvim_focused = self.nvim.is_some() && focused == Some(crate::nvim_view::screen_id());
        let bindings = self.keymap.bindings().to_vec();
        for (command, shortcut) in bindings {
            // Neovim gets every key, as in Neovide, but these.
            if nvim_focused
                && !matches!(command, CommandId::CommandPalette | CommandId::ToggleNeovim)
            {
                continue;
            }
            let local = matches!(
                command,
                CommandId::Undo | CommandId::Redo | CommandId::SelectAll
            );
            if local && text_field_focused {
                continue;
            }
            if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) {
                self.queue.push(command);
            }
        }
        if self.palette.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.palette = None;
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let mut parts = Vec::new();
        if let Some(view) = &self.nvim {
            let title = &view.nvim.screen().title;
            if !title.is_empty() {
                parts.push(title.clone());
            } else if let Some(file) = view.nvim.current_file().and_then(|f| f.file_name()) {
                parts.push(file.to_string_lossy().into_owned());
            }
        } else if let Some(doc) = self.active_document() {
            let dirty = if doc.is_dirty() { "● " } else { "" };
            parts.push(format!("{dirty}{}", doc.title()));
        }
        if let Some(tree) = &self.tree {
            parts.push(tree.name());
        }
        parts.push(vyron_core::NAME.to_owned());
        let title = parts.join(" — ");
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// The title of the window.
    pub fn title(&self) -> &str {
        &self.title
    }
}

/// An answer to a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Save, then go on.
    Save,
    /// Go on without saving.
    DontSave,
    /// Do nothing.
    Cancel,
}
