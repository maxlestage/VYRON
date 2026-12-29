//! The workbench: everything open in a VYRON window, and the commands that
//! act on it. Drawing is in [`crate::view`].

use crate::document::Document;
use crate::domains::Domain;
use crate::keys::Keymap;
use crate::look;
use crate::trust::{Refused, Told};
use crate::view::Notice;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::{Level, LogBuffer};
use vyron_core::paths::{readable, real};
use vyron_core::safe_file::Held;
use vyron_core::{CommandId, Strings};
use vyron_editor::Indent;
use vyron_event_bus::Deed;
use vyron_filesystem::{
    DocumentAt, DocumentId, Exclude, FileTree, Nesting, ReadError, Request, Response, Worker,
};
use vyron_settings::state::Loaded as StateRead;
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
    /// Where the keys of the providers go, besides `keys.toml`: the
    /// keychain of the system in the app; none in the tests.
    pub vault: Option<std::sync::Arc<dyn vyron_settings::Vault>>,
    /// Where the catalog online of extensions is read: that of VYRON, or
    /// `VYRON_CATALOG`, when none.
    pub catalog: Option<String>,
    /// What makes the requests of the extensions that talk to a service: the
    /// network when none; a made-up one in the tests.
    pub reach: Option<std::sync::Arc<dyn vyron_extensions::Reach>>,
    /// Where and how VYRON updates itself: the app gives its own; none in
    /// the tests, which then never ask anything of GitHub.
    pub updates: Option<crate::updates::Updates>,
    /// Whether a folder must be trusted before git runs in it and its
    /// language servers start: the app asks it; the tests, which open
    /// folders of their own, do not.
    pub trust_folders: bool,
    /// The program that puts up a wall around the commands the agent runs in
    /// a copy, on a system that has one: the app gives itself; none in the
    /// tests, whose program does not answer to it.
    pub wall: Option<PathBuf>,
    /// What asks the desktop whether it is dark or light, where the system
    /// does not tell the window: the app gives it on Linux.
    pub desktop: Option<crate::AskDesktop>,
    /// What tells the desktop that a long work is over, or that an agent
    /// waits, while the person is in another window: the app gives it on Linux.
    pub tell: Option<crate::TellDesktop>,
    /// The `docker` that runs the development containers: the one of this
    /// computer when none; a made-up one in the tests.
    pub docker: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            paths: None,
            log: LogBuffer::default(),
            dialogs: Box::new(NoDialogs),
            folder: None,
            files: Vec::new(),
            vault: None,
            catalog: None,
            reach: None,
            updates: None,
            trust_folders: false,
            wall: None,
            desktop: None,
            tell: None,
            docker: None,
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
    /// The outline of the document.
    Outline,
    /// The assistant.
    Ai,
    /// Documentation.
    Docs,
    /// The document's details.
    Inspector,
    /// Project tools.
    Tools,
    /// The panels of the extensions, when one is shown.
    Extension,
}

/// The views of the bottom panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BottomView {
    /// The terminal.
    Terminal,
    /// Problems.
    Problems,
    /// The debugger.
    Debug,
    /// The log.
    Output,
    /// The responses of the HTTP client.
    Http,
}

/// A question waiting for an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    /// Closing a document with changes.
    Close(DocumentId),
    /// Quitting with documents with changes.
    Quit,
    /// Losing the work of an external agent: it is still at it, or nobody
    /// looked at its changes.
    LeaveAgent(Leaving),
}

/// What would lose the work of an external agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaving {
    /// Quitting.
    Quit,
    /// Starting another conversation.
    NewConversation,
}

/// Breaks and rest for the eyes: the clock of the work.
///
/// Times are seconds of egui's clock. A stretch of work starts when VYRON
/// opens, after a break, or after five minutes without touching anything.
#[derive(Debug, Clone, Default)]
pub struct Comfort {
    /// When the current stretch of work began.
    pub since: Option<f64>,
    /// The last time the user did something.
    pub last_input: f64,
    /// When the eyes last rested.
    pub eyes: f64,
    /// The card that suggests a break is shown.
    pub ask: bool,
    /// No suggestion before this time.
    pub snooze: f64,
    /// A break runs until this time.
    pub pause_until: Option<f64>,
    /// The reminder to look far away shows until this time.
    pub eye_until: Option<f64>,
}

impl Comfort {
    /// Minutes of work in the current stretch.
    pub fn minutes(&self, now: f64) -> u32 {
        self.since.map_or(0, |s| ((now - s) / 60.0).max(0.0) as u32)
    }
}

/// Without input for this long, the user was taking a break.
const IDLE_IS_A_BREAK: f64 = 300.0;
/// The eyes rest every 20 minutes, for 20 seconds.
const EYE_EVERY: f64 = 20.0 * 60.0;
const EYE_FOR: f64 = 20.0;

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

/// A tab closed, to open again where it was.
#[derive(Clone, Debug)]
pub struct ClosedTab {
    /// Its file.
    pub path: PathBuf,
    /// The line of its caret.
    pub line: usize,
    /// The column of its caret.
    pub column: usize,
    /// Its place in the row of tabs.
    pub place: usize,
    /// Whether it was pinned.
    pub pinned: bool,
    /// The closing it went with: the tabs closed together share it.
    pub group: u64,
}

/// Everything open in a VYRON window.
pub struct Workbench {
    pub(crate) paths: Option<Paths>,
    pub(crate) dialogs: Box<dyn Dialogs>,
    pub(crate) log: LogBuffer,
    /// The settings: the user's and the ones in effect, the themes, the keys,
    /// the preferences window, the fonts in use.
    pub(crate) config: crate::domains::config::Config,
    pub(crate) state: State,
    /// VYRON itself: the extensions, the updates, the palette, the windows
    /// that tell about it, the trust in the folder, its closing.
    pub app: crate::domains::app::App,
    pub(crate) worker: Worker,
    pub(crate) repaint: Arc<OnceLock<egui::Context>>,
    /// What it runs at this moment, for the person and for the agent.
    pub(crate) runs: vyron_core::process::Runs,
    /// The explorer: the tree of the folder, what it hides and nests, the
    /// files being named, copied or trashed, the keyboard in it.
    pub(crate) explorer: crate::domains::explorer::Explorer,
    pub(crate) docs: Vec<Document>,
    pub(crate) active: Option<usize>,
    /// The documents as files: being opened, compared, previewed.
    pub files: crate::domains::documents::Files,
    /// What keeps the work safe: the changes kept aside, the saving without
    /// being asked, the files as last seen on the disk.
    pub(crate) guard: crate::domains::guard::Guard,
    /// The layout: the side bars, the bottom panel, the focus on the code,
    /// the breaks.
    pub layout: crate::domains::layout::Layout,
    /// The AI: the assistant, its changes and suggestions in the editor, the
    /// AI tools, their commands and windows.
    pub ai: crate::domains::ai::Ai,
    /// Editing the text: the copies made, the snippets, what is checked in
    /// it without a server.
    pub editing: crate::domains::editing::Editing,
    /// The security tools: their state, their commands, their windows.
    pub security: crate::domains::security::Security,
    /// The tools of every day: their state, their commands, their windows.
    pub everyday: crate::domains::everyday::Everyday,
    /// The tools that help understand the project: their state, their
    /// commands, their windows.
    pub understand: crate::domains::understand::Understand,
    /// The studios: Database Studio, Model Studio, Game Studio.
    pub studios: crate::domains::studios::Studios,
    /// The project-wide tools: Go to File, the search in the project, Code
    /// Tours, Parallel Workspaces.
    pub project: crate::domains::project::Project,
    /// The tabs: closed, reopened, closed one after the other, `Ctrl+Tab`.
    pub(crate) tabs: crate::domains::tabs::Tabs,
    pub(crate) message: Option<Message>,
    /// What stays on screen until it was read.
    pub(crate) notices: Vec<crate::view::Notice>,
    pub(crate) queue: Vec<CommandId>,
    pub(crate) focus_editor: bool,
    /// The time of the frame being drawn, on egui's clock.
    pub(crate) now: f64,
    /// Control+scroll of a trackpad over the editor, gathered until it
    /// makes one step.
    pub(crate) wheel_points: f32,
    /// The frame the wheel last zoomed the editor in.
    pub(crate) wheel_pass: Option<u64>,
    /// Git: the repository, its history, their commands and windows.
    pub git: crate::domains::git::Git,
    /// What runs: the terminals, the tasks of the project, the debugger.
    pub running: crate::domains::running::Running,
    /// Moving about: the search bar, the macros, the places gone to, the
    /// two sides of the editor.
    pub navigation: crate::domains::navigation::Navigation,
    /// The language servers and the completion.
    pub(crate) language: crate::domains::language::Languages,
    /// The projects opened by their address, without cloning them.
    pub(crate) online: crate::domains::online::Online,
    /// The folders of other computers.
    pub ssh: crate::domains::ssh::Remotes,
    /// What was said of the project open, and to whom.
    pub(crate) heard: crate::heard::Heard,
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
        let (mut state, state_read) = match &options.paths {
            Some(p) => State::open(&p.state),
            None => (State::default(), StateRead::Fine),
        };
        state.forget_missing();
        // Nobody knows whether the person had paused it: nothing is written
        // down until they say so.
        let paused = !matches!(state_read, StateRead::Fine | StateRead::FromPrevious);
        state.journal_paused |= paused;
        let keys = options
            .paths
            .as_ref()
            .map(|p| match &options.vault {
                Some(vault) => vyron_settings::Keys::open(&p.keys, vault.clone()),
                None => vyron_settings::Keys::load(&p.keys),
            })
            .unwrap_or_default();
        let moved = keys.moved();
        let mut extensions = crate::extensions::Extensions::open(
            options.paths.as_ref().map(|p| p.extensions.as_path()),
        );
        if let Some(reach) = &options.reach {
            extensions.services.reach = reach.clone();
        }
        extensions.online_url = options
            .catalog
            .clone()
            .or_else(|| std::env::var("VYRON_CATALOG").ok())
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| vyron_extensions::CATALOG_URL.to_owned());
        let mut config = crate::domains::config::Config::new(themes, keys);
        config.system.ask = options.desktop;
        let tell = options.tell;
        let mut wb = Workbench {
            paths: options.paths,
            dialogs: options.dialogs,
            log: options.log,
            config,
            app: crate::domains::app::App::new(
                extensions,
                crate::updates::UpdatesState::new(options.updates.clone()),
                options.trust_folders,
                options.wall,
            ),
            state,
            worker,
            repaint,
            runs: Default::default(),
            explorer: Default::default(),
            docs: Vec::new(),
            active: None,
            files: Default::default(),
            guard: Default::default(),
            layout: Default::default(),
            ai: Default::default(),
            security: Default::default(),
            studios: Default::default(),
            understand: Default::default(),
            everyday: Default::default(),
            editing: Default::default(),
            project: Default::default(),
            tabs: Default::default(),
            message: None,
            notices: Vec::new(),
            queue: Vec::new(),
            focus_editor: false,
            now: 0.0,
            wheel_points: 0.0,
            wheel_pass: None,
            git: Default::default(),
            running: crate::domains::running::Running {
                rooms: options.docker.map_or_else(Default::default, |docker| {
                    vyron_container::Rooms::of_docker(vyron_container::Docker::at(docker))
                }),
                ..Default::default()
            },
            navigation: Default::default(),
            online: Default::default(),
            ssh: Default::default(),
            language: Default::default(),
            heard: Default::default(),
        };
        wb.app.called.tell = tell;
        // At once: until then, each launch finds it lost and says so.
        if paused && !wb.state.held {
            wb.save_state();
        }
        // Never when what the person had said cannot be read.
        let told = match wb.state.held {
            true => Told::Nothing,
            false => wb.trust_again(),
        };
        // Before any file comes back.
        let refused = wb.refuse_again();
        if let Some(paths) = &wb.paths {
            wb.running.debug.launches = crate::debug::Launches::beside(&paths.state);
        }
        wb.load_settings(theme_problems);
        wb.bring_themes();
        wb.tell_state(state_read);
        let t = wb.strings();
        match told {
            Told::Nothing => {}
            Told::KnownTrusted => wb.notice(Notice::new(t.sf_known_trusted)),
            Told::OlderPassed => wb.notice(Notice::new(t.sf_older_passed)),
        }
        wb.tell_lost(refused);
        if moved > 0 {
            let t = wb.strings();
            wb.say(Level::Info, fill(t.ai_keys_moved, &[&moved]));
        }
        wb.with_tool(|w| &mut w.understand.agent_files, |a, host| a.prune(host));
        wb.nvim_init();
        // Before any folder or file is opened: none of them is trusted yet.
        wb.online_start();
        wb.ssh_start(options.folder.clone());
        wb.external_sweep();
        wb.note_recent_projects();
        if options.folder.is_none() && options.files.is_empty() && wb.paths.is_some() {
            wb.restore_last_session();
        }
        if let Some(folder) = options.folder {
            wb.open_folder(folder);
        }
        for file in options.files {
            wb.open_path(file);
        }
        let restored = wb.restore_unsaved();
        wb.report_crash(restored);
        wb
    }

    // ── Reading ─────────────────────────────────────────────────────────

    /// The texts of the interface, in the language of the settings.
    pub fn strings(&self) -> &'static Strings {
        self.config.settings.locale().strings()
    }

    /// The settings in effect.
    pub fn settings(&self) -> &Settings {
        &self.config.settings
    }

    /// What VYRON remembers between two launches.
    pub fn remembered(&self) -> &State {
        &self.state
    }

    /// The problems found in the settings and themes.
    pub fn problems(&self) -> &[String] {
        &self.config.problems
    }

    /// The errors and warnings the language servers found, in every file.
    pub fn problem_counts(&self) -> (usize, usize) {
        self.language.lsp.counts()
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
        self.explorer.tree.as_ref()
    }

    /// The recent folders.
    pub fn recent_folders(&self) -> &[PathBuf] {
        &self.state.recent_folders
    }

    /// The files opened lately, of every folder.
    pub fn recent_files(&self) -> &[PathBuf] {
        &self.state.recent_files
    }

    /// The commands chosen lately in the palette, the most recent first.
    pub fn used_commands(&self) -> Vec<CommandId> {
        self.state
            .used_commands
            .iter()
            .filter_map(|id| CommandId::ALL.iter().find(|c| c.id() == id).copied())
            .collect()
    }

    /// Puts a command first among those chosen lately.
    pub(crate) fn remember_command(&mut self, command: CommandId) {
        self.state.remember_command(command.id());
        self.save_state();
    }

    /// Forgets the recent folders and files.
    pub(crate) fn forget_recent(&mut self) {
        self.state.recent_folders.clear();
        self.state.recent_files.clear();
        self.save_state();
    }

    /// The question on screen, if any.
    pub fn confirm(&self) -> Option<Confirm> {
        self.app.confirm
    }

    /// The message of the status bar, if any.
    pub fn message(&self) -> Option<&Message> {
        self.message.as_ref()
    }

    /// Whether the editor of the active document is drawn: not when Neovim
    /// or the cells of a notebook are in its place.
    pub(crate) fn text_shown(&self) -> bool {
        self.active.is_some()
            && (self.layout.focus
                || (!self.neovim_running()
                    && (self.navigation.split.is_some() || !self.notebook_shown())))
    }

    /// Whether the command palette is open.
    pub fn palette_is_open(&self) -> bool {
        self.app.palette.is_some()
    }

    /// The names of the terminals, in their order, and the one shown.
    pub fn terminals(&self) -> (Vec<String>, usize) {
        let names = self
            .running
            .terminal
            .tabs
            .iter()
            .map(|t| t.name())
            .collect();
        (names, self.running.terminal.active)
    }

    /// The terminal shown beside the one with the keyboard, when split.
    pub fn terminal_beside(&self) -> Option<usize> {
        self.running.terminal.split
    }

    /// Whether the terminal has the keyboard, and whether its search bar is open.
    pub fn terminal_focus(&self) -> (bool, bool) {
        (
            self.running.terminal.focused,
            self.running.terminal.find.is_some(),
        )
    }

    /// Whether the window is closing.
    pub fn is_closing(&self) -> bool {
        self.app.closing
    }

    /// Whether files are still being read or written.
    pub fn is_busy(&self) -> bool {
        self.busy_with().next().is_some()
    }

    /// What is still being read or written, by name: a test that waits for
    /// ever says for what.
    pub fn busy_with(&self) -> impl Iterator<Item = &'static str> {
        let parts = [
            ("files", self.files_busy()),
            ("a command of yours", self.navigation.own_run.is_some()),
            ("what follows a change", self.heard.is_busy()),
            ("the look of the system", self.config.system.is_busy()),
            ("the desktop", self.app.called.is_busy()),
            ("online projects", self.online.is_busy()),
            ("Git", self.git.state.is_busy()),
            ("the history of Git", self.git.history.reading()),
            ("a change of Git", self.git.change.reading()),
            ("an image", self.files.image.loading()),
            ("a search in bytes", self.everyday.hex.searching()),
            ("a search in the project", self.project.search.is_busy()),
            ("which project it is", self.project.identity.is_busy()),
            ("the timeline", self.understand.timeline.loading()),
            (
                "the files of the agent",
                self.understand.agent_files.is_busy(),
            ),
            (
                "the journal of the AI",
                self.understand.ai_journal.is_busy(),
            ),
            ("the dependencies", self.understand.guardian.checking()),
            ("Code Radar", self.understand.radar.scanning()),
            ("Hotspots", self.understand.hotspots.reading()),
            (
                "the health of the project",
                self.understand.health.is_busy(),
            ),
            ("Project Graph", self.understand.project_graph.is_busy()),
            (
                "the development container",
                self.understand.dev_container.is_busy(),
            ),
            (
                "the secrets of the history",
                self.security.secret_history.reading(),
            ),
            ("the model of threats", self.security.threat_model.reading()),
            ("a file renamed", self.language.lsp.renaming_file()),
            ("what a server writes", !self.language.writings.is_empty()),
            (
                "the palette",
                (self.app.palette.as_ref()).is_some_and(|p| p.scoring.is_some()),
            ),
            ("the explorer", !self.explorer.file_jobs.is_empty()),
            ("the workspaces", self.project.workspaces.working()),
            ("the links of Markdown", self.editing.md_links.following()),
            ("the extensions", self.app.extensions.compiling()),
            ("a command of theirs", self.app.extensions.is_running()),
            ("what they do", self.app.extensions.alone.is_busy()),
            ("their keys", self.app.extensions.services.is_busy()),
            ("the agent", self.agent_writes()),
        ];
        let busy = parts.into_iter().filter(|(_, busy)| *busy);
        busy.map(|(name, _)| name)
    }

    /// Files being read or written by the files thread.
    pub(crate) fn files_busy(&self) -> bool {
        !self.files.opening.is_empty()
            || !self.files.peeking_again.is_empty()
            || self.docs.iter().any(|d| d.saving.is_some())
            || self.explorer.tree.as_ref().is_some_and(|t| t.is_loading())
    }

    /// The theme in effect.
    pub fn theme(&self) -> &Theme {
        let appearance = &self.config.settings.appearance;
        let name = appearance.theme_for(self.config.system.kind);
        self.config.themes.get_or_default(name)
    }

    /// Takes a theme chosen in a list. While VYRON follows the system, one of
    /// the kind shown is for that kind only; another kind ends that.
    pub(crate) fn choose_theme(&mut self, theme: &Theme) {
        let now = self.config.system.kind;
        let (name, kind) = (theme.name.clone(), theme.kind);
        self.change_settings(|s| {
            let a = &mut s.appearance;
            match now.filter(|now| a.follow_system && *now == kind) {
                Some(ThemeKind::Dark) => a.dark_theme = name,
                Some(ThemeKind::Light) => a.light_theme = name,
                None => {
                    a.follow_system = false;
                    a.theme = name;
                }
            }
        });
    }

    /// The colors of the theme in effect.
    pub fn colors(&self) -> look::Palette {
        look::Palette::of(self.theme())
    }

    /// The colour the window is cleared to before each frame: the base of
    /// the window, which is then not painted again.
    pub fn clear_color(&self) -> [f32; 4] {
        self.colors().base.to_normalized_gamma_f32()
    }

    // ── Settings ────────────────────────────────────────────────────────

    fn load_settings(&mut self, mut problems: Vec<String>) {
        let project = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        self.config.stamps = self.settings_stamps();
        match &self.paths {
            Some(paths) => {
                let user = Settings::load(paths, None);
                self.config.user_ok = user.problems.is_empty();
                self.config.user = user.settings;
                let loaded = Settings::load(paths, project.as_deref());
                problems.extend(loaded.problems);
                self.config.settings = loaded.settings;
                self.settings_emptied(user.emptied);
                self.unknown_shortcuts(user.unknown_commands);
            }
            None => {
                let (settings, invalid) = self.config.user.clone().validated();
                problems.extend(invalid);
                self.config.settings = settings;
            }
        }
        for p in &problems {
            tracing::warn!("{p}");
        }
        self.config.problems = problems;
        self.after_settings_change();
    }

    /// Says that the last settings are used in the place of an empty file:
    /// the person may have emptied it to have the defaults.
    fn settings_emptied(&mut self, emptied: bool) {
        let said = std::mem::replace(&mut self.config.settings_emptied, emptied);
        if emptied
            && !said
            && let Some(paths) = &self.paths
        {
            let file = paths.settings.clone();
            self.notice(Notice::with(self.strings().sf_settings_empty, file));
        }
    }

    /// Says which shortcuts are for commands this VYRON does not have: once,
    /// from one launch to the next, until there is another one.
    fn unknown_shortcuts(&mut self, commands: Vec<String>) {
        if self.state.unknown_shortcuts == commands {
            return;
        }
        let said = std::mem::replace(&mut self.state.unknown_shortcuts, commands);
        let now = &self.state.unknown_shortcuts;
        if now.iter().any(|command| !said.contains(command)) {
            let text = fill(self.strings().sf_unknown_shortcut, &[&now.join(", ")]);
            self.notice(Notice::new(&text));
        }
        self.save_state();
    }

    /// The files the person leaves out in the settings.
    pub(crate) fn excluded_files(&self) -> Exclude {
        Exclude::new(&self.config.settings.files.exclude)
    }

    fn after_settings_change(&mut self) {
        let exclude = self.excluded_files();
        let nest = &self.config.settings.explorer.file_nesting;
        let nesting = if nest.enabled {
            Nesting::new(&nest.patterns)
        } else {
            Nesting::default()
        };
        let explorer_changed =
            exclude != *self.explorer.exclude || nesting != *self.explorer.nesting;
        self.explorer.exclude = Arc::new(exclude);
        self.explorer.nesting = Arc::new(nesting);
        if explorer_changed && self.explorer.tree.is_some() {
            self.refresh_explorer();
        }
        for i in 0..self.docs.len() {
            self.set_indent(i);
        }
        self.config.keymap_mac = None;
        self.nvim_find();
    }

    /// Changes the user's settings, saves them, and applies them.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        // Another window, or the person, may have changed the file since: the
        // change is made to what it holds now.
        let mut emptied = false;
        let held = self
            .paths
            .as_ref()
            .filter(|_| self.config.user_ok)
            .map(|p| {
                let held = Held::lock(&p.settings, std::time::Duration::from_millis(200));
                let now = Settings::load(p, None);
                self.config.user_ok = now.problems.is_empty();
                self.config.user = now.settings;
                emptied = now.emptied;
                held
            });
        // Before the file is written again: nobody would know after.
        self.settings_emptied(emptied);
        change(&mut self.config.user);
        if let Some(paths) = &self.paths {
            if self.config.user_ok {
                if let Err(e) = self.config.user.save(paths) {
                    let text = fill(self.strings().save_error, &[&paths.settings.display(), &e]);
                    self.say(Level::Error, text);
                }
            } else {
                // The file has a problem: it is not overwritten; the change
                // applies until VYRON closes.
                tracing::warn!("the settings file has a problem: the change is not saved");
                if !std::mem::replace(&mut self.config.settings_unsaved, true) {
                    self.notice(Notice::new(self.strings().sf_settings_not_saved));
                }
            }
        }
        drop(held);
        if self.paths.is_some() && self.config.user_ok {
            self.load_settings(Vec::new());
        } else {
            self.config.settings = self.config.user.clone();
            self.after_settings_change();
        }
    }

    /// Reads the settings and themes again.
    pub fn reload_settings(&mut self) {
        let theme_problems = match &self.paths {
            Some(paths) => {
                let (themes, problems) = ThemeSet::load(&paths.themes);
                self.config.themes = themes;
                self.bring_themes();
                problems
            }
            None => Vec::new(),
        };
        // Asked for again, it is said again.
        self.config.settings_emptied = false;
        self.state.unknown_shortcuts.clear();
        self.load_settings(theme_problems);
        if self.config.settings_emptied && self.config.problems.is_empty() {
            // The band says what was read, and it is not that file.
            return;
        }
        let text = if self.config.problems.is_empty() {
            self.strings().settings_reloaded.to_owned()
        } else {
            fill(
                self.strings().settings_problem,
                &[&self.config.problems.join(" · ")],
            )
        };
        let level = if self.config.problems.is_empty() {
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
        if let Some(run) = &mut self.navigation.own_run {
            run.hears(level, &text);
        }
        // The log keeps the words of the library, the screen says what they
        // mean.
        let text = match level {
            Level::Error | Level::Warn => self.strings().plain(&text),
            _ => text,
        };
        self.message = Some(Message {
            text,
            level,
            since: None,
        });
    }

    // ── Folders ─────────────────────────────────────────────────────────

    /// Opens a project folder.
    pub fn open_folder(&mut self, folder: PathBuf) {
        if self.keeps_project() {
            return;
        }
        let folder = std::fs::canonicalize(&folder).unwrap_or(folder);
        if !folder.is_dir() {
            let text = fill(
                self.strings().file_error,
                &[&readable(&folder), &"not a folder"],
            );
            self.say(Level::Error, text);
            return;
        }
        // An online project is opened by its own folder, not the one that
        // keeps it, and trusted by its own name.
        let folder = self.online_folder(folder);
        let folder = self.ssh_folder(folder);
        let another = self.open_root().as_ref() != Some(&folder);
        let t = self.strings();
        tracing::info!("{}", fill(t.log_opening, &[&readable(&folder)]));
        // While the window is still in it.
        self.say_left(Some(&folder));
        let online = self.online_enter(&folder);
        let remote = self.ssh_enter(&folder);
        self.leave_opened();
        // Before anything reads the folder: git must not run in it, nor
        // its language servers start, until the person trusts it.
        self.app.restricted = match &online {
            // Of another computer: nothing of it runs here.
            _ if remote => true,
            Some(project) => !self.state.trusts_exactly(project),
            None => self.app.trust_folders && !self.covers(&folder),
        };
        if remote {
            self.nvim_set_aside();
        } else if self.app.restricted {
            tracing::info!("{}", fill(t.log_restricted, &[&readable(&folder)]));
            self.refuse_folder(online.as_ref().unwrap_or(&folder));
            self.nvim_set_aside();
        } else {
            vyron_git::trust::trust(online.as_ref().unwrap_or(&folder));
        }
        self.identify(&folder);
        self.note_opened(&folder);
        self.nvim_cd(&folder);
        if self.explorer.tree.is_some() {
            self.remember_session();
        }
        // The tabs closed belong to the folder left.
        self.tabs.closed.clear();
        self.leave_health();
        let mut tree = FileTree::new(folder.clone());
        let root = tree.needs_reading(&folder);
        self.explorer.tree = Some(tree);
        self.agent_follow_trust();
        if another {
            self.external_leave();
        }
        self.read_dirs(root.into_iter().collect());
        self.state.remember_folder(&folder);
        self.save_state();
        self.load_settings(Vec::new());
        self.layout.left = LeftView::Explorer;
        // A Neovim set aside comes back first: the files open in it.
        self.nvim_settle();
        self.say_opened(&folder);
        self.restore_session(Some(&folder));
    }

    /// Closes the project folder; documents stay open.
    pub fn close_folder(&mut self) {
        if self.keeps_project() {
            return;
        }
        if self.explorer.tree.is_some() {
            self.remember_session();
        }
        self.say_left(None);
        self.leave_health();
        self.leave_project();
        self.online_leave();
        self.ssh_leave();
        self.leave_opened();
        self.explorer.tree = None;
        self.app.restricted = false;
        self.agent_follow_trust();
        self.external_leave();
        self.state.reopen = None;
        self.save_state();
        self.load_settings(Vec::new());
        self.tools_without_project();
    }

    /// Trusts the folder open: git runs in it, its language servers
    /// start, and it stays trusted.
    pub fn trust_folder(&mut self) {
        let Some(folder) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            return;
        };
        if self.is_ssh_folder(&folder) {
            let text = self.trust_reason();
            self.say(Level::Info, text);
            return;
        }
        let trusted = self.online_trusts().unwrap_or_else(|| folder.clone());
        self.state.trust(&trusted);
        self.save_state();
        self.no_longer_refuse(&trusted);
        vyron_git::trust::trust(&trusted);
        self.app.restricted = false;
        self.external_trusted();
        self.refuse_apart();
        self.git_refresh();
        self.identify_again(&folder);
        self.say_trusted(&folder);
        let t = self.strings();
        self.say(Level::Info, t.trust_done.to_owned());
    }

    /// Whether the folder open is not trusted yet.
    pub fn is_restricted(&self) -> bool {
        self.app.restricted
    }

    /// The branch of the repository of the folder, once git read it.
    pub fn git_branch(&self) -> Option<String> {
        self.git.state.status.as_ref()?.branch.clone()
    }

    pub(crate) fn save_state(&mut self) {
        let Some(path) = self.paths.as_ref().map(|p| p.state.clone()) else {
            return;
        };
        let Err(e) = self.state.save_but_git(&path) else {
            self.config.state_unsaved = false;
            return;
        };
        tracing::warn!("could not save {}: {e}", path.display());
        // Said once: it is saved often.
        if !std::mem::replace(&mut self.config.state_unsaved, true) {
            let t = self.strings();
            self.notice(match e.kind() {
                std::io::ErrorKind::Unsupported => Notice::new(t.sf_state_newer),
                _ => Notice::with(t.sf_state_not_saved, path),
            });
        }
    }

    /// Says that a newer VYRON wrote a file, which is left as it is: once for
    /// each, until VYRON closes.
    pub(crate) fn tell_newer(&mut self, file: &Path) {
        if self.is_new_newer(file) {
            let text = self.strings().sf_kept_newer;
            self.notice(Notice::with(text, file.to_path_buf()));
        }
    }

    /// Whether the person was not told yet of this file of a newer VYRON:
    /// they are about to be.
    pub(crate) fn is_new_newer(&mut self, file: &Path) -> bool {
        let known = self.config.newer.iter().any(|told| told == file);
        if !known {
            self.config.newer.push(file.to_path_buf());
        }
        !known
    }

    /// At launch: what else was damaged, or is of a newer VYRON: the folders
    /// refused, the keys, the extensions, the arguments of the programs.
    fn tell_lost(&mut self, refused: Refused) {
        let t = self.strings();
        match refused {
            Refused::Read => {}
            Refused::Lost => self.notice(Notice::new(t.sf_refused_lost)),
            Refused::Newer => self.tell_refused_newer(),
        }
        if let Some(file) = self.config.keys.lost().map(Path::to_path_buf) {
            self.notice(Notice::with(t.sf_keys_lost, file));
        }
        let library = self.app.extensions.library.as_ref();
        if library.is_some_and(|l| l.from_previous) {
            self.notice(Notice::new(t.sf_extensions_previous));
        }
        self.extensions_newer();
        let keys = self.config.keys.newer();
        let launches = self.running.debug.launches.newer();
        let newer: Vec<PathBuf> = [keys, launches]
            .into_iter()
            .flatten()
            .map(Path::to_path_buf)
            .collect();
        for file in newer {
            self.tell_newer(&file);
        }
    }

    /// At launch: what the person must know of how the state was read.
    fn tell_state(&mut self, read: StateRead) {
        let Some(path) = self.paths.as_ref().map(|p| p.state.clone()) else {
            return;
        };
        let t = self.strings();
        self.notice(match read {
            StateRead::Fine => return,
            StateRead::FromPrevious => Notice::new(t.sf_state_previous),
            StateRead::Lost(aside) => Notice::with(t.sf_state_lost, aside.unwrap_or(path)),
            StateRead::Newer => Notice::new(t.sf_state_newer),
            StateRead::Unreadable => Notice::new(t.sf_state_closed),
        });
    }

    pub(crate) fn read_dirs(&mut self, dirs: Vec<PathBuf>) {
        let away = self.away().cloned();
        for dir in dirs {
            self.worker.send(Request::ReadDir {
                dir,
                exclude: self.explorer.exclude.clone(),
                nesting: self.explorer.nesting.clone(),
                away: away.clone(),
            });
        }
    }

    /// Opens or closes a folder of the explorer.
    pub fn toggle_folder(&mut self, dir: &Path) {
        if let Some(tree) = &mut self.explorer.tree {
            let read = if self.config.settings.explorer.compact_folders {
                tree.toggle_chain(dir)
            } else {
                tree.toggle(dir).into_iter().collect()
            };
            self.read_dirs(read);
        }
    }

    /// Reads the open folders of the explorer again.
    pub fn refresh_explorer(&mut self) {
        if let Some(tree) = &mut self.explorer.tree {
            let dirs = tree.refresh();
            self.read_dirs(dirs);
        }
    }

    // ── Documents ───────────────────────────────────────────────────────

    pub(crate) fn new_id(&mut self) -> DocumentId {
        self.files.ids.give()
    }

    pub(crate) fn indent(&self) -> Indent {
        Indent {
            tab_size: self.config.settings.editor.tab_size,
            insert_spaces: self.config.settings.editor.insert_spaces,
        }
    }

    /// The indentation of a document: its own, read from its lines, or
    /// that of the settings.
    pub(crate) fn indent_of(&self, doc: &Document) -> Indent {
        let settings = self.indent();
        let config = self.editorconfig_of(doc);
        if config.sets_indent() {
            let tabs = config.indent_with_tabs.unwrap_or(!settings.insert_spaces);
            return Indent {
                insert_spaces: !tabs,
                tab_size: config.width(tabs).unwrap_or(settings.tab_size),
            };
        }
        if !self.config.settings.editor.detect_indentation || doc.path.is_none() {
            return settings;
        }
        let rope = doc.buffer.rope();
        let lines = rope.len_lines().min(2000);
        let head = rope.slice(0, rope.line_to_char(lines)).to_string();
        Indent::detect(&head, settings).unwrap_or_else(|| {
            // Nothing is indented yet. `gofmt` writes tabs, and `make`
            // refuses the spaces.
            let tabs = matches!(
                doc.language,
                vyron_core::Language::Go
                    | vyron_core::Language::GoMod
                    | vyron_core::Language::Makefile
            );
            // `rythme fmt` writes two spaces.
            let two = doc.language == vyron_core::Language::Rythme;
            Indent {
                insert_spaces: settings.insert_spaces && !tabs,
                tab_size: if two { 2 } else { settings.tab_size },
            }
        })
    }

    /// Gives a document its indentation, and remembers where it came from.
    pub(crate) fn set_indent(&mut self, index: usize) {
        let Some(doc) = self.docs.get(index) else {
            return;
        };
        let config = self.editorconfig_of(doc);
        let indent = self.indent_of(doc);
        let doc = &mut self.docs[index];
        doc.buffer.indent = indent;
        doc.indent_from_editorconfig = config.sets_indent();
        doc.editorconfig = config;
    }

    /// What the `.editorconfig` files of the project say of a document:
    /// nothing without a file, or when the settings turn them off.
    pub(crate) fn editorconfig_of(&self, doc: &Document) -> vyron_filesystem::editorconfig::Props {
        match &doc.path {
            Some(path) if self.config.settings.files.editorconfig => {
                vyron_filesystem::editorconfig::for_file(path)
            }
            _ => Default::default(),
        }
    }

    /// Adds the selection, or the line of the caret, to the end of the last
    /// copy, on a line of its own, and puts the whole on the clipboard; with
    /// `cut`, the text leaves the document. Pieces from all over the files
    /// are gathered this way, to paste them at once.
    pub(crate) fn copy_append(&mut self, cut: bool) {
        let t = self.strings();
        let before = self.editing.clipboard.items().next().cloned();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let text = if cut && !d.buffer.is_read_only() {
            d.buffer.cut()
        } else {
            d.buffer.copy()
        };
        if text.is_empty() {
            return;
        }
        d.view.scroll_to_caret = true;
        let joined = match before {
            Some(b) if b.ends_with('\n') => format!("{b}{text}"),
            Some(b) => format!("{b}\n{text}"),
            None => text,
        };
        if let Some(ctx) = self.repaint.get() {
            ctx.copy_text(joined.clone());
        }
        self.editing.clipboard.push(&joined);
        let lines = joined.lines().count();
        self.say(Level::Info, fill(t.copy_appended, &[&lines]));
    }

    /// A new tab holding the selected text, or the line of the caret, in
    /// the language of the document it comes from; with `cut`, the text
    /// leaves that document.
    pub(crate) fn new_file_from_selection(&mut self, cut: bool) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        if d.buffer.rope().len_chars() == 0 {
            self.say(Level::Info, t.new_from_selection_none.to_owned());
            return;
        }
        let language = d.language;
        let text = if cut && !d.buffer.is_read_only() {
            d.buffer.cut()
        } else {
            d.buffer.copy()
        };
        self.new_document();
        if let Some(d) = self.active_document_mut() {
            d.language = language;
            d.buffer.insert(&text);
            d.buffer.set_caret(0, false);
            d.view.scroll_to_caret = true;
        }
    }

    /// A new document without a file.
    pub fn new_document(&mut self) {
        self.files.untitled += 1;
        let id = self.new_id();
        let name = format!("{}-{}", self.strings().untitled, self.files.untitled);
        let mut doc = Document::untitled(id, name);
        doc.buffer.indent = self.indent();
        self.docs.push(doc);
        self.activate(self.docs.len() - 1);
        self.keep_tab_limit();
    }

    /// Opens a file in a preview tab (one click in the explorer): it takes
    /// the place of the preview tab before, if that one was not edited. A
    /// file already open is only shown.
    pub fn open_path_preview(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
            self.activate(i);
            return;
        }
        if !self.config.settings.explorer.preview_tabs || path.is_dir() {
            self.open_path(path);
            return;
        }
        self.files.preview_wanted = Some(path.clone());
        self.open_path(path);
        if self.files.preview_wanted.is_some()
            && !self
                .files
                .opening
                .iter()
                .any(|p| Some(p) == self.files.preview_wanted.as_ref())
        {
            // Opened elsewhere than in a tab (a picture, Neovim).
            self.files.preview_wanted = None;
        }
    }

    /// Opens a file in a tab that stays (a double click in the explorer),
    /// even while the click before still opens it as a preview.
    pub fn open_path_kept(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if self.files.preview_wanted.as_ref() == Some(&path) {
            self.files.preview_wanted = None;
        }
        self.open_path(path);
    }

    /// Makes a preview tab a tab like the others.
    pub fn keep_tab(&mut self, index: usize) {
        if let Some(doc) = self.docs.get_mut(index) {
            doc.preview = false;
        }
    }

    /// A tab opened as a preview: the preview tab before leaves, if it
    /// holds no changes.
    fn became_preview(&mut self, index: usize) {
        let id = self.docs[index].id;
        self.docs[index].preview = true;
        let old: Vec<usize> = (0..self.docs.len())
            .filter(|&i| i != index && self.docs[i].preview && !self.docs[i].is_dirty())
            .collect();
        let place = old.first().copied();
        for i in old.into_iter().rev() {
            self.remove(i);
        }
        self.online_one_preview(self.docs.get(index).and_then(|d| d.path.clone()));
        // In the place of the one it replaces.
        if let (Some(place), Some(from)) = (place, self.index_of(id)) {
            self.move_tab(from, place.min(self.docs.len() - 1));
        }
    }

    /// Opens a file (or a folder): in its tab if it is open already.
    pub fn open_path(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if self.files.preview_wanted.as_ref() != Some(&path) {
            // Asked for in earnest (a double click, a search): kept.
            self.files.preview_wanted = None;
            if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
                self.docs[i].preview = false;
            }
            self.online_keep_page(&path);
        }
        // In place of an empty text, for a file that was not downloaded.
        if self.ssh_gate(&path) || self.online_gate(&path) {
            self.files.preview_wanted = None;
            return;
        }
        if !self.online_large_gate(&path) {
            self.open_here(path);
        }
    }

    /// The same, once it is known that the file is here.
    pub(crate) fn open_here(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.open_folder(path);
            return;
        }
        if crate::image_view::is_image(&path) {
            self.image_open(path);
            return;
        }
        if self.nvim_open(&path) {
            return;
        }
        if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
            self.activate(i);
            return;
        }
        self.files.left_behind.remove(&path);
        if self.files.opening.insert(path.clone()) {
            let limit = self.config.settings.files.large_file_mb * 1024 * 1024;
            let unless = self.online_not_pointer(&path);
            self.worker.send(Request::Open {
                path,
                limit,
                unless,
            });
        }
    }

    /// Shows a document.
    pub fn activate(&mut self, index: usize) {
        if index < self.docs.len() {
            let opening = self.files.opening.iter().cloned();
            self.files.left_behind.extend(opening);
            self.come_forward(index);
        }
    }

    /// Shows a document that comes by itself, asked for before: the files
    /// still being read come after it as they should.
    pub(crate) fn come_forward(&mut self, index: usize) {
        if index < self.docs.len() {
            self.active = Some(index);
            self.online_hide_page();
            self.focus_editor = true;
            if let (Some(tree), Some(path)) =
                (&mut self.explorer.tree, self.docs[index].path.clone())
            {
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
        self.notebook_flush(index);
        let path = self.docs[index].path.clone();
        self.journal_record(vyron_understand::journal::Kind::Save, path.as_deref(), "");
        let id = self.docs[index].id;
        self.guard.auto_save.quiet.remove(&id);
        if self.language.lsp.format_saves.contains_key(&id) {
            return true; // Already formatting, then saving.
        }
        if self.config.settings.editor.format_on_save && self.json_format_before_save(index) {
            return self.write(index, true);
        }
        if self.config.settings.editor.format_on_save
            && (self.lsp_format_before_save(index) || self.ruff_format(index, true))
        {
            return true;
        }
        self.write(index, true)
    }

    /// Saves a document as it is: neither formatted nor trimmed, whatever
    /// the settings say.
    pub fn save_without_formatting(&mut self, index: usize) -> bool {
        if self.docs.get(index).is_none() {
            return false;
        }
        if self.docs[index].path.is_none() {
            return self.save_as(index);
        }
        self.notebook_flush(index);
        let path = self.docs[index].path.clone();
        self.journal_record(vyron_understand::journal::Kind::Save, path.as_deref(), "");
        let id = self.docs[index].id;
        self.guard.auto_save.quiet.remove(&id);
        self.write(index, false)
    }

    /// Writes a document that has a file; `tidy` trims it first as the
    /// settings ask.
    pub(crate) fn write(&mut self, index: usize, tidy: bool) -> bool {
        let Some(path) = self.docs.get(index).and_then(|d| d.path.clone()) else {
            return false;
        };
        if self.online_keeps_from_writing(&path) || !self.may_overwrite(index) {
            return false;
        }
        // It is getting another name there, or going away.
        if self.ssh_is_moving(&path) {
            let text = fill(self.strings().ss_is_moving, &[&self.docs[index].title()]);
            self.say(Level::Warn, text);
            return false;
        }
        // Written before it is gone, it would come back.
        if self.is_being_trashed(&path) {
            let t = self.strings();
            let name = self.docs[index].title();
            self.say(Level::Warn, fill(t.ex_being_trashed, &[&name]));
            return false;
        }
        // Its file is being replaced: this text is that of before.
        if self.online_holds(self.docs[index].id) {
            let t = self.strings();
            self.say(Level::Info, t.ol_writing.to_owned());
            return false;
        }
        let config = self.editorconfig_of(&self.docs[index]);
        let files = &self.config.settings.files;
        let (trim, final_newline) = (
            tidy && config
                .trim_trailing_whitespace
                .unwrap_or(files.trim_trailing_whitespace),
            tidy && config
                .insert_final_newline
                .unwrap_or(files.insert_final_newline),
        );
        let history = self.history_place();
        // An older encoding that cannot write a character: nothing is lost
        // in silence.
        if self.cannot_write(index, self.docs[index].encoding) {
            return false;
        }
        let doc = &mut self.docs[index];
        if let Some(ending) = config.end_of_line {
            doc.line_ending = ending;
        }
        doc.read_language();
        let text = doc.buffer.text();
        let tidy = vyron_filesystem::text::tidy(&text, trim, final_newline);
        if tidy != text {
            doc.buffer.set_text(&tidy);
        }
        let version = doc.buffer.version();
        doc.save_sent();
        // Its file will hold another text than the one it was read from.
        self.guard.disk.read.remove(&doc.id);
        self.worker.send(Request::Save {
            document: doc.id,
            path: doc.path.clone().unwrap_or_default(),
            text: tidy,
            encoding: doc.encoding,
            line_ending: doc.line_ending,
            version,
            history,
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
            .or_else(|| self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()));
        let name = doc.title();
        let Some(path) = self.dialogs.save_file(folder.as_deref(), &name) else {
            return false;
        };
        if self.online_keeps_from_writing(&path) {
            return false;
        }
        // The path it would have if it was opened: it has one tab.
        self.docs[index].set_path(real(&path));
        // What was known is of the other file; for this one, they chose.
        let id = self.docs[index].id;
        self.guard.disk.stamps.remove(&id);
        self.save(index)
    }

    /// Saves every document with changes. Returns false if one was cancelled.
    pub fn save_all(&mut self) -> bool {
        let dirty: Vec<usize> = (0..self.docs.len())
            .filter(|i| self.docs[*i].is_dirty())
            .collect();
        dirty.into_iter().all(|i| self.save(i))
    }

    /// Saves the documents that are files, for what reads them on the disk: a
    /// text that is no file yet is nothing to it, and nothing is asked.
    pub(crate) fn save_files(&mut self) {
        for i in 0..self.docs.len() {
            if self.docs[i].is_dirty() && self.docs[i].path.is_some() {
                self.save(i);
            }
        }
    }

    /// The document something was worked out on, if its text is still that one.
    pub(crate) fn still(&mut self, at: DocumentAt) -> Option<&mut Document> {
        self.docs.iter_mut().find(|d| d.at() == at)
    }

    /// What was asked for is of a text that is no longer there: nothing is
    /// done.
    pub(crate) fn say_changed_meanwhile(&mut self) {
        let t = self.strings();
        self.say(Level::Warn, t.ai_edit_changed.to_owned());
    }

    /// Closes a document; asks first if it has changes.
    pub fn close(&mut self, index: usize) {
        let Some(doc) = self.docs.get(index) else {
            return;
        };
        if doc.is_dirty() {
            self.app.confirm = Some(Confirm::Close(doc.id));
        } else {
            self.remove(index);
        }
    }

    /// Closes several documents: those without changes at once, then asks
    /// about each of the others in turn.
    pub fn close_many(&mut self, ids: Vec<DocumentId>) {
        // The tabs closed here come back together.
        self.tabs.close_group += 1;
        self.tabs.many_group = Some(self.tabs.close_group);
        for id in ids {
            match self.index_of(id) {
                Some(i) if !self.docs[i].is_dirty() => self.remove(i),
                Some(_) => self.tabs.close_queue.push_back(id),
                None => {}
            }
        }
        self.close_next();
    }

    /// Puts a tab at another place; the tab shown stays shown.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.docs.len() || to >= self.docs.len() || from == to {
            return;
        }
        // The pinned tabs stay together, at the left.
        let pinned = self.docs.iter().filter(|d| d.pinned).count();
        let to = if self.docs[from].pinned {
            to.min(pinned - 1)
        } else {
            to.max(pinned)
        };
        if from == to {
            return;
        }
        let active = self.active.map(|a| self.docs[a].id);
        let doc = self.docs.remove(from);
        self.docs.insert(to, doc);
        self.active = active.and_then(|id| self.index_of(id));
    }

    /// Pins a tab at the left, after the others pinned, or unpins it: it
    /// goes back after them.
    pub fn toggle_pin(&mut self, index: usize) {
        let Some(doc) = self.docs.get_mut(index) else {
            return;
        };
        doc.pinned ^= true;
        doc.preview = false;
        let pinned = doc.pinned;
        let before = self.docs.iter().filter(|d| d.pinned).count();
        let to = if pinned { before - 1 } else { before };
        let active = self.active.map(|a| self.docs[a].id);
        let doc = self.docs.remove(index);
        self.docs.insert(to.min(self.docs.len()), doc);
        self.active = active.and_then(|id| self.index_of(id));
        self.remember_session();
    }

    /// Whether a closed tab can be opened again: its file is still there,
    /// and not open already.
    fn can_reopen(&self, tab: &ClosedTab) -> bool {
        (tab.path.is_file() || self.is_away(&tab.path))
            && !self.docs.iter().any(|d| d.is_file(&tab.path))
    }

    /// Opens again the last tab closed that is not open, and still there,
    /// with the tabs closed at the same time as it (Close Others…).
    pub fn reopen_closed(&mut self) {
        while let Some(last) = self.tabs.closed.pop() {
            if !self.can_reopen(&last) {
                continue;
            }
            let mut tabs = vec![last];
            while let Some(next) = self.tabs.closed.pop_if(|t| t.group == tabs[0].group) {
                if self.can_reopen(&next) {
                    tabs.push(next);
                }
            }
            self.reopen(tabs);
            return;
        }
    }

    /// Notes the tab shown as just used.
    fn note_tab_use(&mut self) {
        // The tabs shown while a session comes back, as their files arrive,
        // are not used: which closes under the limit does not depend on the
        // order they arrive in.
        if self.files.restoring.is_some() {
            return;
        }
        let Some(id) = self.active_document().map(|d| d.id) else {
            return;
        };
        if self.tabs.tab_use.get(&id) != Some(&self.tabs.use_clock) {
            self.tabs.use_clock += 1;
            self.tabs.tab_use.insert(id, self.tabs.use_clock);
        }
    }

    /// Past the limit of tabs, closes the tabs used the longest ago: never
    /// the one shown, the one aside, a pinned one or one with changes.
    pub(crate) fn keep_tab_limit(&mut self) {
        let limit = self.config.settings.explorer.tab_limit;
        // While a session comes back, the limit waits for all its tabs.
        if limit == 0 || self.files.restoring.is_some() {
            return;
        }
        self.note_tab_use();
        let aside = self.navigation.split.as_ref().map(|s| s.doc);
        while self.docs.len() > limit {
            let shown = self.active.map(|a| self.docs[a].id);
            let oldest = self
                .docs
                .iter()
                .enumerate()
                .filter(|(_, d)| {
                    !d.pinned && !d.is_dirty() && Some(d.id) != shown && Some(d.id) != aside
                })
                .min_by_key(|(_, d)| self.tabs.tab_use.get(&d.id).copied().unwrap_or(0))
                .map(|(i, _)| i);
            let Some(i) = oldest else {
                return;
            };
            self.remove(i);
        }
        let open: HashSet<DocumentId> = self.docs.iter().map(|d| d.id).collect();
        self.tabs.tab_use.retain(|id, _| open.contains(id));
        self.remember_session();
    }

    /// Orders the tabs by the name of their file (`SortTabsByName`), by its
    /// folder (`SortTabsByFolder`) or by its type (`SortTabsByType`), then
    /// by name; the pinned ones first, and the other way when they already
    /// are. The tab shown stays shown.
    pub fn sort_tabs(&mut self, by: CommandId) {
        use vyron_editor::buffer::natural_order;
        let group = |d: &Document| -> String {
            let path = d.path.as_deref();
            match by {
                CommandId::SortTabsByFolder => path
                    .and_then(Path::parent)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                CommandId::SortTabsByType => path
                    .and_then(Path::extension)
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default(),
                _ => String::new(),
            }
        };
        let rest = |a: &Document, b: &Document| {
            natural_order(&group(a), &group(b)).then_with(|| natural_order(&a.title(), &b.title()))
        };
        let pinned_first = |a: &Document, b: &Document| a.pinned.cmp(&b.pinned).reverse();
        let shown = self.active.map(|a| self.docs[a].id);
        let sorted = self
            .docs
            .is_sorted_by(|a, b| pinned_first(a, b).then_with(|| rest(a, b)).is_le());
        if sorted {
            self.docs
                .sort_by(|a, b| pinned_first(a, b).then_with(|| rest(b, a)));
        } else {
            self.docs
                .sort_by(|a, b| pinned_first(a, b).then_with(|| rest(a, b)));
        }
        self.active = shown.and_then(|id| self.index_of(id));
        self.remember_session();
    }

    /// Opens again every tab closed that is still there, each in its
    /// place: the last one closed first, as many undos would.
    pub fn reopen_all_closed(&mut self) {
        let mut tabs: Vec<ClosedTab> = Vec::new();
        while let Some(tab) = self.tabs.closed.pop() {
            if self.can_reopen(&tab) && !tabs.iter().any(|t| t.path == tab.path) {
                tabs.push(tab);
            }
        }
        if !tabs.is_empty() {
            self.reopen(tabs);
        }
    }

    /// Forgets the tabs closed: none to open again.
    pub fn forget_closed(&mut self) {
        self.tabs.closed.clear();
        self.remember_session();
    }

    /// The tabs closed that can be opened again, the last one first.
    pub fn closed_tabs(&self) -> Vec<&ClosedTab> {
        self.tabs
            .closed
            .iter()
            .rev()
            .filter(|t| self.can_reopen(t))
            .collect()
    }

    /// Opens again one of the tabs closed, chosen by its file.
    pub fn reopen_closed_file(&mut self, path: &Path) {
        if let Some(i) = self.tabs.closed.iter().rposition(|t| t.path == path) {
            let tab = self.tabs.closed.remove(i);
            if self.can_reopen(&tab) {
                self.reopen(vec![tab]);
            }
        }
    }

    /// Opens tabs again, the last one closed first: each goes back to its
    /// place, pinned if it was, its caret where it was.
    fn reopen(&mut self, tabs: Vec<ClosedTab>) {
        self.tabs.reopen_show = tabs.first().map(|t| t.path.clone());
        for tab in tabs {
            let path = tab.path.clone();
            self.tabs.reopen_queue.push_back(tab);
            self.open_path(path);
        }
        self.place_reopened();
    }

    /// Puts the tabs opened again back in their place, in the order they
    /// were closed in, as they open; a file that did not open is passed.
    pub(crate) fn place_reopened(&mut self) {
        while let Some(tab) = self.tabs.reopen_queue.front() {
            let Some(i) = self.docs.iter().position(|d| d.is_file(&tab.path)) else {
                if self.files.opening.contains(&tab.path) {
                    return;
                }
                self.tabs.reopen_queue.pop_front();
                continue;
            };
            let Some(tab) = self.tabs.reopen_queue.pop_front() else {
                return;
            };
            let id = self.docs[i].id;
            if tab.pinned && !self.docs[i].pinned {
                self.toggle_pin(i);
            }
            if let Some(i) = self.index_of(id) {
                self.move_tab(i, tab.place.min(self.docs.len() - 1));
            }
            if let Some(i) = self.index_of(id) {
                let d = &mut self.docs[i];
                let at = d.buffer.position_at(tab.line, tab.column);
                d.buffer.set_caret(at, false);
                d.view.scroll_to_caret = true;
            }
        }
        if let Some(path) = self.tabs.reopen_show.take() {
            if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
                self.come_forward(i);
            }
            self.remember_session();
        }
    }

    /// Asks about the next document waiting to be closed.
    fn close_next(&mut self) {
        while self.app.confirm.is_none()
            && let Some(id) = self.tabs.close_queue.pop_front()
        {
            if let Some(i) = self.index_of(id) {
                self.close(i);
            }
        }
        if self.app.confirm.is_none() {
            self.tabs.many_group = None;
        }
    }

    /// The documents a closing of several tabs concerns.
    pub(crate) fn tabs_to_close(&self, command: CommandId, from: Option<usize>) -> Vec<DocumentId> {
        self.docs
            .iter()
            .enumerate()
            // A pinned tab is closed only one by one.
            .filter(|(_, d)| !d.pinned)
            .filter(|(i, d)| match command {
                CommandId::CloseOtherTabs => Some(*i) != from,
                CommandId::CloseSavedTabs => !d.is_dirty(),
                CommandId::CloseAllTabs => true,
                CommandId::CloseTabsToRight => from.is_some_and(|f| *i > f),
                CommandId::CloseTabsToLeft => from.is_some_and(|f| *i < f),
                _ => false,
            })
            .map(|(_, d)| d.id)
            .collect()
    }

    pub(crate) fn remove(&mut self, index: usize) {
        let doc = self.docs.remove(index);
        self.running.debug.keep(&doc);
        if let Some(path) = doc.path {
            let (line, column) = doc.buffer.caret_position();
            let group = match self.tabs.many_group {
                Some(g) => g,
                None => {
                    self.tabs.close_group += 1;
                    self.tabs.close_group
                }
            };
            self.tabs.closed.retain(|t| t.path != path);
            self.tabs.closed.push(ClosedTab {
                path,
                line,
                column,
                place: index,
                pinned: doc.pinned,
                group,
            });
            if self.tabs.closed.len() > 30 {
                self.tabs.closed.remove(0);
            }
        }
        self.active = match self.active {
            _ if self.docs.is_empty() => None,
            Some(a) if a > index => Some(a - 1),
            Some(a) if a == index => Some(index.min(self.docs.len() - 1)),
            other => other,
        };
        self.focus_editor = self.active.is_some();
        self.online_page_left();
    }

    pub(crate) fn index_of(&self, id: DocumentId) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    /// How many times the open files were read for word completion.
    pub fn words_read(&self) -> usize {
        self.language.words_read
    }

    /// The number of documents with changes.
    pub fn dirty_count(&self) -> usize {
        self.docs.iter().filter(|d| d.is_dirty()).count()
    }

    /// Asks to quit; asks first if an external agent would lose its work, or
    /// if documents have changes.
    pub fn quit(&mut self) {
        if self.holds_closing() {
            return;
        }
        // What was accepted for an earlier wish to quit no longer counts.
        self.app.agent_left = None;
        if !self.external_asks_first(Leaving::Quit) {
            self.quit_now();
        }
    }

    /// Whether the window has to wait before it closes, and says so.
    fn holds_closing(&mut self) -> bool {
        self.online_holds_closing() || self.ssh_holds_closing() || self.writes_hold_closing()
    }

    /// The same for a tool that changes many files of the project: cut
    /// halfway, it would leave some changed and the others not. The window
    /// stays free, and closes by itself after; asked a second time, it goes.
    fn writes_hold_closing(&mut self) -> bool {
        // Nearly all are over before anybody sees that they were waited for.
        const BRIEF: Duration = Duration::from_millis(500);
        if std::mem::take(&mut self.app.closes_after_writes) {
            return false;
        }
        let start = Instant::now();
        while self.project_is_written() {
            if start.elapsed() > BRIEF {
                self.app.closes_after_writes = true;
                self.say(Level::Warn, self.strings().closing_writes.to_owned());
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// Whether files of the project open are being written.
    fn project_is_written(&self) -> bool {
        let Some(root) = self.root() else {
            return false;
        };
        let written = self.folders_written();
        !written.is_empty() && {
            let root = real(&root);
            written.iter().any(|folder| folder.starts_with(&root))
        }
    }

    /// Quits, the work of the agent being looked after.
    pub(crate) fn quit_now(&mut self) {
        if self.nvim_quit_first() {
            // Neovim asks about its buffers, then VYRON goes on.
        } else if self.dirty_count() > 0 && !self.keep_unsaved() {
            self.app.confirm = Some(Confirm::Quit);
        } else {
            if self.dirty_count() == 0 {
                self.forget_unsaved();
            }
            self.app.closing = true;
        }
    }

    /// Answers the question on screen.
    pub fn answer(&mut self, answer: Answer) {
        let Some(question) = self.app.confirm.take() else {
            return;
        };
        match (question, answer) {
            (Confirm::LeaveAgent(leaving), Answer::DontSave) => self.external_give_up(leaving),
            (Confirm::LeaveAgent(_), Answer::Save | Answer::Cancel) => {
                self.app.agent_leave = None;
                self.app.updates.restart = None;
                self.ask_assistant();
            }
            (_, Answer::Cancel) => {
                self.tabs.close_queue.clear();
                self.tabs.many_group = None;
            }
            (Confirm::Close(id), Answer::Save) => {
                if let Some(i) = self.index_of(id)
                    && self.save(i)
                {
                    self.tabs.closing_after_save.insert(id);
                }
            }
            (Confirm::Close(id), Answer::DontSave) => {
                if let Some(i) = self.index_of(id) {
                    self.remove(i);
                }
            }
            (Confirm::Quit, Answer::Save) => {
                if self.save_all() {
                    self.app.quit_after_save = true;
                    self.check_quit();
                }
            }
            (Confirm::Quit, Answer::DontSave) => {
                self.forget_unsaved();
                self.app.closing = true;
            }
        }
        self.close_next();
    }

    fn check_quit(&mut self) {
        if self.app.quit_after_save
            && self.dirty_count() == 0
            && !self.docs.iter().any(|d| d.saving.is_some())
            && self.language.lsp.format_saves.is_empty()
        {
            self.forget_unsaved();
            self.app.closing = true;
        }
    }

    // ── The worker's answers ────────────────────────────────────────────

    /// Takes the answers of the files thread.
    pub fn poll(&mut self) {
        self.heard_poll();
        self.project_poll();
        self.git_poll();
        self.online_poll();
        self.ssh_poll();
        self.change_poll();
        self.git_history_poll();
        self.ai_poll();
        self.debug_poll();
        self.programs_poll();
        self.kits_poll();
        self.lens_poll();
        self.lsp_written();
        self.extensions_poll();
        self.http_poll();
        self.journal_tick();
        self.understand_poll();
        self.everyday_poll();
        self.security_poll();
        self.spell_sync();
        self.studios_poll();
        self.read_only_poll();
        for response in self.worker.answers() {
            self.on_response(response);
        }
        // An edit keeps a preview tab.
        for doc in &mut self.docs {
            if doc.preview && doc.is_dirty() {
                doc.preview = false;
            }
        }
    }

    /// Waits for the files thread to finish what it was asked (tests, scripts).
    pub fn wait_until_idle(&mut self) {
        while self.files_busy() {
            match self.worker.wait() {
                Some(response) => self.on_response(response),
                None => break,
            }
        }
    }

    pub(crate) fn on_response(&mut self, response: Response) {
        let t = self.strings();
        match response {
            Response::Dir { dir, result } => {
                if let Some(tree) = &mut self.explorer.tree
                    && dir.starts_with(tree.root())
                {
                    if let Err(e) = &result {
                        tracing::warn!("{}: {e}", dir.display());
                    }
                    tree.set_folder(dir.clone(), result);
                    let read = tree.after_read(&dir);
                    self.read_dirs(read);
                }
            }
            Response::Opened {
                path,
                stamp,
                result,
            } => {
                self.files.opening.remove(&path);
                let again = self.files.open_again.remove(&path);
                if result.is_err() {
                    self.restored(None);
                    self.place_reopened();
                }
                let name = self.shown_path(&path);
                match result {
                    Ok(decoded) => {
                        if decoded.lossy {
                            self.say(Level::Warn, fill(t.file_lossy, &[&name]));
                        }
                        let id = self.new_id();
                        self.read_from(id, &decoded.text);
                        self.state.remember_file(&path);
                        let mut doc = Document::from_file(id, path.clone(), decoded);
                        doc.breakpoints = self.running.debug.restore(&path);
                        self.docs.push(doc);
                        self.set_indent(self.docs.len() - 1);
                        let comes_back = self.comes_back(&path);
                        if self.files.preview_wanted.as_ref() == Some(&path) {
                            self.files.preview_wanted = None;
                            self.became_preview(self.docs.len() - 1);
                        }
                        self.stamp(id, stamp);
                        // Written since it was read, and that was told already.
                        if again && let Some(i) = self.index_of(id) {
                            self.reload_document(i);
                        }
                        let left = self.files.left_behind.contains(&path);
                        if let Some(i) = self.index_of(id)
                            && !(left && self.active.is_some())
                        {
                            self.come_forward(i);
                        }
                        self.keep_tab_limit();
                        self.unsaved_read(&path);
                        if self.opens_read_only(&path)
                            && let Some(i) = self.index_of(id)
                        {
                            self.docs[i].buffer.set_read_only(true);
                        }
                        self.restored(Some(&path));
                        self.apply_goto();
                        self.place_reopened();
                        self.tell_apart(&path);
                        self.git_refresh();
                        if !comes_back {
                            self.say_done(Deed::Opened(path.clone()));
                        }
                    }
                    Err(ReadError::TooLarge { size }) => {
                        let text = fill(
                            t.file_too_large,
                            &[
                                &name,
                                &t.size(size),
                                &self.config.settings.files.large_file_mb,
                            ],
                        );
                        self.say(Level::Warn, text);
                    }
                    Err(ReadError::Binary) if self.guard.unsaved.contains_key(&path) => {}
                    Err(ReadError::Binary) => self.everyday.hex.open(path.clone()),
                    Err(ReadError::Io(e)) => {
                        self.say(Level::Error, fill(t.file_error, &[&name, &e]))
                    }
                }
                self.files.left_behind.remove(&path);
                // Its file could not be read: the text comes back without it.
                if !self.docs.iter().any(|d| d.is_file(&path))
                    && let Some(kept) = self.guard.unsaved.remove(&path)
                {
                    self.bring_alone(kept);
                }
                self.online_came(&path);
            }
            Response::Peeked { path, start } => self.online_peeked(path, start),
            Response::Saved {
                document,
                path,
                version,
                stamp,
                mut changes,
                result,
            } => {
                let Some(i) = self.index_of(document) else {
                    // Closed meanwhile: the file is written all the same.
                    self.files_changed(changes);
                    return;
                };
                let last = self.docs[i].save_answered();
                // What an extension changed since the person saved.
                let for_them = self.app.extensions.alone.saving.remove(&document);
                if !self.language.writings.is_empty() || self.language.lsp.file_rename.is_some() {
                    // The renaming of its file may wait for this.
                    self.waker()();
                }
                match result {
                    // Saved under another name since: this file is written, and
                    // nothing is known of the other one.
                    Ok(()) if !self.docs[i].is_file(&path) => self.files_changed(changes),
                    Ok(()) => {
                        self.guard.disk.saved.insert(document);
                        let doc = &mut self.docs[i];
                        doc.buffer.mark_saved_at(version);
                        if last.is_some_and(|sent| {
                            (sent.encoding, sent.line_ending) == (doc.encoding, doc.line_ending)
                        }) {
                            doc.format_changed = false;
                        }
                        if doc.buffer.version() == version {
                            self.guard.aside.saved(document);
                            // Written as typed: the pages read the file again.
                            self.live_saved(i);
                        }
                        self.stamp(document, stamp);
                        for memory in self.memory_saved(i).files {
                            changes.note(memory.path, memory.what);
                        }
                        let by_hand = !self.guard.auto_save.quiet.remove(&document);
                        if by_hand {
                            let title = self.docs[i].title();
                            // Of an online project: here, and nowhere else.
                            let saved = match self.online_trusts() {
                                Some(folder) if path.starts_with(&folder) => t.ol_saved,
                                _ => t.saved,
                            };
                            let there = self.ssh_saved(&path, &title);
                            let text = there.unwrap_or_else(|| fill(saved, &[&title]));
                            if !for_them {
                                self.say(Level::Info, text);
                            }
                        }
                        self.files_changed(changes);
                        if by_hand && !for_them {
                            self.say_done(Deed::Saved(real(&path)));
                        }
                        if last.is_some() {
                            let changed = self.docs[i].is_dirty();
                            if changed {
                                // It stays, and a save made later must not
                                // close the window.
                                self.app.quit_after_save = false;
                            }
                            if self.tabs.closing_after_save.remove(&document) && !changed {
                                self.remove(i);
                            }
                        }
                        self.check_quit();
                    }
                    Err(e) => {
                        self.tabs.closing_after_save.remove(&document);
                        self.app.quit_after_save = false;
                        self.language.lsp.lens_run = None;
                        self.say(
                            Level::Error,
                            fill(t.save_error, &[&self.shown_path(&path), &e]),
                        );
                    }
                }
            }
        }
    }

    // ── Commands ────────────────────────────────────────────────────────

    /// Runs a command.
    pub fn run(&mut self, command: CommandId) {
        tracing::debug!("command {command}");
        if command.is_security() && !self.config.settings.layout.security_tools {
            let t = self.strings();
            self.say(Level::Info, t.sl_disabled.to_owned());
            return;
        }
        // Each command goes to its domain.
        let done = match Domain::of(command) {
            Domain::Ai => self.run_ai(command),
            Domain::App => self.run_app(command),
            Domain::Config => self.run_config(command),
            Domain::Documents => self.run_documents(command),
            Domain::Editing => self.run_editing(command),
            Domain::Everyday => self.run_everyday(command),
            Domain::Explorer => self.run_explorer(command),
            Domain::Git => self.run_git(command),
            Domain::Guard => self.run_guard(command),
            Domain::Language => self.run_language(command),
            Domain::Layout => self.run_layout(command),
            Domain::Navigation => self.run_navigation(command),
            Domain::Online => self.run_online(command),
            Domain::Ssh => self.run_ssh(command),
            Domain::Project => self.run_project(command),
            Domain::Running => self.run_running(command),
            Domain::Security => self.run_security(command),
            Domain::Studios => self.run_studios(command),
            Domain::Tabs => self.run_tabs(command),
            Domain::Understand => self.run_understand(command),
        };
        debug_assert!(done, "{command:?} is not run by its domain");
        self.tell_brought();
    }

    // ── Comfort ─────────────────────────────────────────────────────────

    /// Starts a break now.
    pub fn start_break(&mut self) {
        let minutes = f64::from(self.config.settings.comfort.break_length.max(1));
        self.layout.comfort.pause_until = Some(self.now + minutes * 60.0);
        self.layout.comfort.ask = false;
        self.layout.comfort.eye_until = None;
    }

    /// Asks again for a break in 10 minutes.
    pub fn snooze_break(&mut self) {
        self.layout.comfort.ask = false;
        self.layout.comfort.snooze = self.now + 600.0;
    }

    /// Ends the break: a new stretch of work starts.
    pub fn end_break(&mut self) {
        self.layout.comfort.pause_until = None;
        self.layout.comfort.since = Some(self.now);
        self.layout.comfort.eyes = self.now;
        self.layout.comfort.snooze = 0.0;
        let text = self.strings().break_over.to_owned();
        self.say(Level::Info, text);
    }

    /// Counts the time of work, and says when to rest.
    fn comfort_tick(&mut self, ctx: &egui::Context) {
        let (now, active) = ctx.input(|i| {
            let active = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::MouseWheel { .. }
                )
            });
            (i.time, active)
        });
        self.now = now;
        let c = &mut self.layout.comfort;
        if c.since.is_none() {
            c.since = Some(now);
            c.eyes = now;
            c.last_input = now;
        }
        if let Some(until) = c.pause_until {
            if now >= until {
                self.end_break();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            return;
        }
        if active {
            if now - c.last_input > IDLE_IS_A_BREAK {
                c.since = Some(now);
                c.eyes = now;
                c.ask = false;
            }
            c.last_input = now;
        }
        let settings = self.config.settings.comfort.clone();
        let mut next = f64::INFINITY;
        if settings.break_every > 0 && !c.ask {
            let due =
                (c.since.unwrap_or(now) + f64::from(settings.break_every) * 60.0).max(c.snooze);
            if now >= due {
                c.ask = true;
            } else {
                next = next.min(due);
            }
        }
        if settings.eye_rest {
            match c.eye_until {
                Some(until) if now >= until => c.eye_until = None,
                Some(until) => next = next.min(until),
                None => {
                    let due = c.eyes + EYE_EVERY;
                    if now >= due {
                        c.eye_until = Some(now + EYE_FOR);
                        c.eyes = now;
                        next = next.min(now + 1.0);
                    } else {
                        next = next.min(due);
                    }
                }
            }
        } else {
            c.eye_until = None;
        }
        // The minutes shown in the status bar change once a minute.
        let minute = c.since.unwrap_or(now) + f64::from(c.minutes(now) + 1) * 60.0;
        next = next.min(minute);
        if c.eye_until.is_some() {
            next = next.min(now + 1.0);
        }
        if next.is_finite() {
            let wait = (next - now).max(0.25);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
    }

    // ── The frame ───────────────────────────────────────────────────────

    /// The processor time of the frame before, drawing included, as the
    /// window tells it: counted with `layout.frame_times`.
    pub fn frame_took(&mut self, seconds: Option<f32>) {
        self.app.frame_cpu = seconds;
    }

    /// Counts the frame before (`layout.frame_times`), and writes each
    /// second that had frames in the log.
    fn count_frame(&mut self, ctx: &egui::Context) {
        let Some(cpu) = self.app.frame_cpu.take() else {
            return;
        };
        if !self.config.settings.layout.frame_times {
            self.app.frames = crate::frames::FrameTimes::default();
            return;
        }
        let now = ctx.input(|i| i.time);
        if let Some(s) = self.app.frames.note(now, cpu) {
            tracing::debug!(
                target: "vyron::frames",
                "frames {} p50 {:.1} ms p95 {:.1} ms max {:.1} ms",
                s.frames,
                s.p50,
                s.p95,
                s.max
            );
        }
    }

    /// Draws the window, and handles what happened.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let _ = self.repaint.set(ctx.clone());
        self.drawn(&ctx);
        self.count_frame(&ctx);
        self.poll();
        self.updates_poll();
        self.extensions_look();
        self.nvim_poll();
        self.terminal_poll(&ctx);
        self.called_poll(&ctx);
        self.afar_poll(&ctx);
        self.lsp_tick(&ctx);
        self.notebook_tick(&ctx);
        self.live_tick(&ctx);
        self.apply_look(&ctx);
        self.handle_window(&ctx);
        self.macro_tick(&ctx);
        self.own_tick(&ctx);
        self.own_hears(&ctx);
        self.explorer_keys(&ctx);
        self.handle_shortcuts(&ctx);
        self.comfort_tick(&ctx);
        let focused = ctx.input(|i| i.focused);
        self.git_tick(focused);
        self.online_tick(focused);
        self.health_tick(focused);
        crate::view::draw(self, ui);
        for command in std::mem::take(&mut self.queue) {
            self.run(command);
        }
        self.note_tab_use();
        // Every copy of the frame goes to the history.
        let copied: Vec<String> = ctx.output(|o| {
            o.commands
                .iter()
                .filter_map(|c| match c {
                    egui::OutputCommand::CopyText(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        });
        for text in copied {
            self.editing.clipboard.push(&text);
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
        // What VYRON wrote is told before the disk is looked at: it would say
        // that another program did it.
        self.markdown_links_poll();
        self.tell_brought();
        self.auto_save(&ctx);
        self.keep_unsaved_tick(&ctx);
        self.check_disk(&ctx);
        self.ruff_poll();
        self.lsp_format_timeouts(&ctx);
        self.json_poll();
        self.outline_tick(&ctx);
        self.inlay_tick(&ctx);
        self.lens_tick(&ctx);
        self.symbol_marks_tick(&ctx);
        self.semantic_tick(&ctx);
        if let Some(url) = self.app.open_url.take() {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        self.track_navigation();
        self.update_title(&ctx);
        self.close_window(&ctx);
    }

    /// Closes the window once nothing holds it any more.
    pub(crate) fn close_window(&mut self, ctx: &egui::Context) {
        if self.app.closes_after_writes {
            if self.project_is_written() {
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                self.app.closes_after_writes = false;
                // What was typed since is looked after as usual.
                self.quit();
            }
        }
        // The only place all the ways to close go through.
        if self.app.closing && !self.app.close_sent && self.online_holds_closing() {
            self.app.closing = false;
        }
        if self.app.closing && !self.app.close_sent {
            self.app.close_sent = true;
            // First: a file renamed is one of the session.
            let most = std::time::Duration::from_secs(10);
            self.lsp_finish_writings(most);
            // What is being typed for the program to debug.
            self.keep_debug_arguments();
            // The mission at work is one to resume.
            self.talk_close();
            self.external_close();
            if self.paths.is_some() {
                self.remember_session();
            }
            // Before the new program, which looks for them.
            self.release_unsaved();
            // What the person accepted of the agent, or undid, and what a tool
            // changes in many files.
            vyron_panel::task::wait_for_writes(most);
            self.ai_journal_settle(most);
            self.understand.agent_files.finish(most);
            // After an update: the new program, which reopens the session.
            if let Some(program) = self.app.updates.restart.take()
                && let Err(e) = std::process::Command::new(&program).spawn()
            {
                tracing::warn!(target: "updates", "{}: {e}", program.display());
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn apply_look(&mut self, ctx: &egui::Context) {
        self.nvim_fonts(&ctx.clone(), !self.config.fonts_set);
        self.config.fonts_set = true;
        self.system_look_poll(ctx);
        let theme = self.theme().clone();
        let scale = self.config.settings.appearance.ui_scale;
        let still = self.config.settings.appearance.reduce_motion;
        let key = (theme.name.clone(), scale, still);
        if self.config.applied.as_ref() != Some(&key) {
            let which = if theme.kind == ThemeKind::Dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            };
            ctx.set_theme(which);
            ctx.set_visuals_of(which, look::visuals(&theme));
            ctx.all_styles_mut(look::style);
            if still {
                ctx.all_styles_mut(look::without_motion);
            }
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            if (ctx.zoom_factor() - scale).abs() > f32::EPSILON {
                ctx.set_zoom_factor(scale);
            }
            self.config.applied = Some(key);
        }
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        if self.config.keymap_mac != Some(mac) {
            self.config.keymap = Keymap::new(&self.config.settings.shortcuts(), mac);
            self.config.keymap_mac = Some(mac);
        }
    }

    /// The window is asked to close: it does, or something holds it, or a
    /// question comes first. Whether it was asked at this image.
    pub(crate) fn close_asked(&mut self, ctx: &egui::Context) -> bool {
        if !ctx.input(|i| i.viewport().close_requested()) || self.app.closing {
            return false;
        }
        self.app.agent_left = None;
        if self.holds_closing() || self.external_asks_first(Leaving::Quit) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        } else if self.nvim_quit_first() {
            // As in Neovide: Neovim asks about its unsaved buffers first.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        } else if self.dirty_count() > 0 && !self.keep_unsaved() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.app.confirm = Some(Confirm::Quit);
        } else {
            if self.dirty_count() == 0 {
                self.forget_unsaved();
            }
            self.app.closing = true;
        }
        true
    }

    fn handle_window(&mut self, ctx: &egui::Context) {
        self.close_asked(ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // Pictures dropped on a Markdown document: links to them.
        let dropped = self.markdown_drop(dropped);
        for path in dropped {
            self.open_path(path);
        }
        self.markdown_pasted_images();
    }

    /// Plays the next key of a macro, or records the keys of the frame
    /// while the editor has the keyboard.
    fn macro_tick(&mut self, ctx: &egui::Context) {
        if let Some(step) = self.navigation.macros.next_step() {
            ctx.input_mut(|i| i.events.extend(step));
            ctx.request_repaint();
            return;
        }
        if !self.navigation.macros.is_recording() {
            return;
        }
        let editor = self
            .active_document()
            .map(|d| crate::editor::id(d.id, self.navigation.pane));
        if editor.is_none() || ctx.memory(|m| m.focused()) != editor {
            return;
        }
        let skip: Vec<egui::KeyboardShortcut> = self
            .config
            .keymap
            .bindings()
            .iter()
            .filter(|(c, _)| matches!(c, CommandId::ToggleMacroRecording | CommandId::PlayMacro))
            .map(|(_, s)| *s)
            .collect();
        let events = ctx.input(|i| i.events.clone());
        self.navigation.macros.record(&events, &skip);
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.app.confirm.is_some() {
            return;
        }
        let editor = self
            .active_document()
            .map(|d| crate::editor::id(d.id, self.navigation.pane));
        let focused = ctx.memory(|m| m.focused());
        let text_field_focused = focused.is_some() && focused != editor;
        let in_terminal = focused == Some(crate::terminal::focus_id());
        // Nothing hears the keys any more in one that ended.
        let ended = in_terminal && self.running.terminal.shows_the_end();
        let in_nvim = self.neovim_running() && focused == Some(crate::nvim_view::screen_id());
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let free = (!in_terminal || ended) && !in_nvim && !crate::modal::is_open(ctx);
        self.own_shortcuts(ctx, free);
        let bindings = self.config.keymap.bindings().to_vec();
        for (command, shortcut) in bindings {
            // Find, in the terminal or its search bar: the search of the terminal.
            if command == CommandId::Find
                && (in_terminal || focused == Some(crate::terminal::find_id()))
            {
                if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) {
                    self.terminal_find();
                }
                continue;
            }
            // In the terminal, the keys go to the shell, except those of
            // the window (and, on a Mac, every Command shortcut).
            if in_terminal
                && !(mac && shortcut.modifiers.mac_cmd)
                && !window_command(command)
                && !(ended && !of_the_text(command))
            {
                continue;
            }
            // Neovim gets every key, as in Neovide, but these.
            if in_nvim
                && !matches!(
                    command,
                    CommandId::CommandPalette | CommandId::ToggleNeovim | CommandId::OpenSettings
                )
            {
                continue;
            }
            // Commands of the text: a field that has the keyboard keeps them.
            let local = matches!(
                command,
                CommandId::Undo
                    | CommandId::Redo
                    | CommandId::SelectAll
                    | CommandId::SelectNextOccurrence
                    | CommandId::CursorUndo
                    | CommandId::CursorRedo
                    | CommandId::SubwordLeft
                    | CommandId::SubwordRight
                    | CommandId::SelectSubwordLeft
                    | CommandId::SelectSubwordRight
                    | CommandId::DeleteSubwordLeft
                    | CommandId::DeleteSubwordRight
                    | CommandId::SelectAllOccurrences
                    | CommandId::ExpandSelection
                    | CommandId::ShrinkSelection
                    | CommandId::AddCaretAbove
                    | CommandId::AddCaretBelow
                    | CommandId::ColumnSelectUp
                    | CommandId::ColumnSelectDown
                    | CommandId::ColumnSelectLeft
                    | CommandId::ColumnSelectRight
                    | CommandId::CaretsAtLineEnds
                    | CommandId::IncrementNumber
                    | CommandId::DecrementNumber
                    | CommandId::ToggleComment
                    | CommandId::DuplicateLine
                    | CommandId::MoveLineUp
                    | CommandId::MoveLineDown
                    | CommandId::MoveParagraphUp
                    | CommandId::MoveParagraphDown
                    | CommandId::SelectParagraph
                    | CommandId::PreviousParagraph
                    | CommandId::NextParagraph
                    | CommandId::SelectToPreviousParagraph
                    | CommandId::SelectToNextParagraph
                    | CommandId::ScrollHalfPageUp
                    | CommandId::ScrollHalfPageDown
                    | CommandId::ScrollLineUp
                    | CommandId::ScrollLineDown
                    | CommandId::RecenterCaret
                    | CommandId::CaretInView
                    | CommandId::DeleteLine
                    | CommandId::CopyLineUp
                    | CommandId::CopyLineDown
                    | CommandId::InsertLineBelow
                    | CommandId::InsertLineAbove
                    | CommandId::ToggleBlockComment
                    | CommandId::GoToBracket
                    | CommandId::GoBack
                    | CommandId::GoForward
                    | CommandId::GoLastEdit
            );
            if local && text_field_focused {
                continue;
            }
            // Mod+Enter is also how the windows run their code and how an
            // edit of the assistant is taken: a new line only in the editor
            // that has the keyboard, and with no edit to take.
            if matches!(
                command,
                CommandId::InsertLineBelow | CommandId::InsertLineAbove
            ) && (focused != editor
                || focused.is_none()
                || self.ai.edit.is_some()
                || self.everyday.playground.open
                || self.studios.database.open)
            {
                continue;
            }
            // A sign changes with Shift (`[` becomes `{`) and is not on
            // the same key on every keyboard (AZERTY): its place is enough.
            let hit = ctx.input_mut(|i| i.consume_shortcut(&shortcut))
                || (by_place(shortcut.logical_key)
                    && ctx.input_mut(|i| consume_physical(i, &shortcut)));
            if !hit {
                continue;
            }
            ctx.input_mut(|i| drop_alt_text(i, &shortcut));
            let m = shortcut.modifiers;
            if matches!(command, CommandId::NextTab | CommandId::PreviousTab)
                && (m.ctrl || m.command || m.alt || m.mac_cmd)
            {
                // Held, the keys show the tabs by use (`Ctrl+Tab`).
                self.step_tabs(command == CommandId::NextTab);
            } else {
                self.queue.push(command);
            }
        }
        // The side buttons of the mouse, except over a window.
        let page = !crate::modal::is_open(ctx);
        let (back, forward) = ctx.input(|i| {
            (
                page && i.pointer.button_pressed(egui::PointerButton::Extra1),
                page && i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        if back {
            self.queue.push(CommandId::GoBack);
        }
        if forward {
            self.queue.push(CommandId::GoForward);
        }
        // Escape closes the palette, but not from under another window.
        let palette = self.app.palette.as_ref().map(|p| p.window());
        if palette.is_some_and(|window| crate::modal::is_front(ctx, window))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.app.palette = None;
            // The keyboard goes back to the text.
            self.focus_editor = self.active.is_some();
        }
    }

    pub(crate) fn update_title(&mut self, ctx: &egui::Context) {
        let mut parts = Vec::new();
        parts.extend(self.calls_for().map(str::to_owned));
        if let Some(page) = self.online_page() {
            parts.push(page.title());
        } else if self.neovim_running()
            && let Some(view) = &self.app.nvim.view
        {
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
        parts.extend(self.project_title());
        parts.push(vyron_core::NAME.to_owned());
        let title = parts.join(" — ");
        if title != self.app.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.app.title = title;
        }
    }

    /// The title of the window.
    pub fn title(&self) -> &str {
        &self.app.title
    }
}

/// The commands that still work while the terminal has the keyboard.
fn window_command(command: CommandId) -> bool {
    matches!(
        command,
        CommandId::CommandPalette
            | CommandId::GoToFile
            | CommandId::FindInProject
            | CommandId::ReplaceInProject
            | CommandId::ToggleBottomPanel
            | CommandId::ToggleTerminal
            | CommandId::NewTerminal
            | CommandId::SplitTerminal
            | CommandId::ChooseTerminalTheme
            | CommandId::RunTask
            | CommandId::RunBuildTask
            | CommandId::RunTestTask
            | CommandId::RerunLastTask
            | CommandId::ShowProjectTools
            | CommandId::ToggleLeftSidebar
            | CommandId::ToggleRightSidebar
            | CommandId::ShowExplorer
            | CommandId::ShowGit
            | CommandId::ZoomIn
            | CommandId::ZoomOut
            | CommandId::ZoomReset
            | CommandId::EditorZoomIn
            | CommandId::EditorZoomOut
            | CommandId::EditorZoomReset
            | CommandId::OpenSettings
            | CommandId::NextTab
            | CommandId::PreviousTab
            | CommandId::ToggleFocus
            | CommandId::NextArea
            | CommandId::PreviousArea
            | CommandId::SaveAll
            | CommandId::Quit
    )
}

/// Whether a command moves in the document in front, or changes its text.
fn of_the_text(command: CommandId) -> bool {
    use crate::domains::Domain;
    matches!(
        Domain::of(command),
        Domain::Editing | Domain::Navigation | Domain::Language
    )
}

/// A shortcut matched by the place of its key rather than by its letter.
/// The keys of a shortcut that can be found by their place on the keyboard.
pub(crate) fn by_place(key: egui::Key) -> bool {
    use egui::Key as K;
    matches!(
        key,
        K::Backtick
            | K::OpenBracket
            | K::CloseBracket
            | K::Minus
            | K::Equals
            | K::Backslash
            | K::Slash
            | K::Semicolon
            | K::Quote
            | K::Comma
            | K::Period
    )
}

/// Alt and a key also write a character (the letter, or on macOS a sign):
/// once the shortcut is taken, it is not typed too.
fn drop_alt_text(i: &mut egui::InputState, shortcut: &egui::KeyboardShortcut) {
    let m = shortcut.modifiers;
    if m.alt && !m.command && !m.ctrl && !m.mac_cmd {
        i.events
            .retain(|e| !matches!(e, egui::Event::Text(t) if t.chars().count() == 1));
    }
}

fn consume_physical(i: &mut egui::InputState, shortcut: &egui::KeyboardShortcut) -> bool {
    let mut found = false;
    i.events.retain(|e| {
        let hit = matches!(
            e,
            egui::Event::Key {
                physical_key: Some(k),
                pressed: true,
                modifiers,
                ..
            } if *k == shortcut.logical_key && modifiers.matches_exact(shortcut.modifiers)
        );
        found |= hit;
        !hit
    });
    found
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
