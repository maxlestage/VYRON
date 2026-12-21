//! The workbench: everything open in a VYRON window, and the commands that
//! act on it. Drawing is in [`crate::view`].

use crate::document::Document;
use crate::keys::Keymap;
use crate::look;
use crate::palette::PaletteState;
use std::collections::{HashMap, HashSet};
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
    /// Where the keys of the providers go, besides `keys.toml`: the
    /// keychain of the system in the app; none in the tests.
    pub vault: Option<std::sync::Arc<dyn vyron_settings::Vault>>,
    /// Where the catalog online of extensions is read: that of VYRON, or
    /// `VYRON_CATALOG`, when none.
    pub catalog: Option<String>,
    /// Where and how VYRON updates itself: the app gives its own; none in
    /// the tests, which then never ask anything of GitHub.
    pub updates: Option<crate::updates::Updates>,
    /// Whether a folder must be trusted before git runs in it and its
    /// language servers start: the app asks it; the tests, which open
    /// folders of their own, do not.
    pub trust_folders: bool,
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
            updates: None,
            trust_folders: false,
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
    /// The responses of the HTTP client.
    Http,
}

/// A question waiting for an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    /// Closing a document with changes.
    Close(u64),
    /// Quitting with documents with changes.
    Quit,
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
    /// The user's own settings (defaults and their file), edited by the preferences.
    pub(crate) user: Settings,
    /// Whether the user's file could be read: if not, it is never overwritten.
    pub(crate) user_ok: bool,
    /// The settings in effect: the user's, then the project's.
    pub(crate) settings: Settings,
    pub(crate) problems: Vec<String>,
    pub(crate) themes: ThemeSet,
    pub(crate) state: State,
    /// Whether a folder must be trusted before git and its language
    /// servers run.
    pub(crate) trust_folders: bool,
    /// The folder open is not trusted: nothing it holds runs.
    pub(crate) restricted: bool,
    pub(crate) keymap: Keymap,
    keymap_mac: Option<bool>,
    worker: Worker,
    pub(crate) repaint: Arc<OnceLock<egui::Context>>,
    pub(crate) tree: Option<FileTree>,
    pub(crate) exclude: Arc<Exclude>,
    pub(crate) nesting: Arc<Nesting>,
    pub(crate) docs: Vec<Document>,
    pub(crate) active: Option<usize>,
    next_id: u64,
    pub(crate) untitled: usize,
    pub(crate) opening: HashSet<PathBuf>,
    /// The documents with changes last kept aside (`hot_exit::signature`).
    pub(crate) kept: u64,
    /// Since when they differ from what was kept aside.
    pub(crate) keep_since: Option<f64>,
    /// The documents with changes being kept aside, in the background.
    pub(crate) keeping: Option<vyron_panel::task::Task<std::io::Result<()>>>,
    /// Texts kept aside at the last quit, waiting for their file to be read.
    pub(crate) unsaved: HashMap<PathBuf, crate::hot_exit::Backup>,
    /// The file being opened in a preview tab.
    pub(crate) preview_wanted: Option<PathBuf>,
    /// The list of a folder open under the breadcrumbs.
    pub crumb_menu: Option<crate::crumbs::Menu>,
    pub(crate) left: LeftView,
    pub(crate) right: RightView,
    /// The assistant.
    pub(crate) assistant: crate::ai::Assistant,
    /// The keys of the providers of the assistant.
    pub(crate) keys: vyron_settings::Keys,
    /// The debugger.
    pub(crate) debug: crate::debug::Debugger,
    pub(crate) bottom: BottomView,
    pub(crate) palette: Option<PaletteState>,
    /// The last copies made in VYRON, in memory only.
    pub clipboard: crate::clipboard::History,
    /// The keyboard macro: being recorded, the last one, playing.
    pub macros: crate::macros::Macros,
    /// The search bar, while it is open.
    pub(crate) find: Option<crate::find::FindState>,
    /// A change asked of the assistant, in the editor.
    pub(crate) ai_edit: Option<crate::ai_edit::AiEdit>,
    /// A suggestion of the assistant after the caret: waiting, asked or
    /// shown.
    pub(crate) inline: Option<crate::inline::Inline>,
    /// The snippets of the user and of the project, read again now and then.
    pub(crate) snippets: crate::snippets::Cache,
    /// The extensions: those installed, the catalog, a command running.
    pub(crate) extensions: crate::extensions::Extensions,
    /// Neovim as the editor, when the user asks for it.
    pub(crate) nvim: crate::nvim::NvimState,
    /// Code Timeline: the versions of a file.
    pub timeline: crate::timeline::TimelineState,
    /// Dependency Guardian.
    pub guardian: crate::guardian::GuardianState,
    /// Code Radar.
    pub radar: crate::radar::RadarState,
    /// Hotspots.
    pub hotspots: crate::hotspots::HotspotsState,
    /// Project health: what the tools found, in order.
    pub health: crate::health::HealthState,
    /// A bug report for VYRON being written.
    pub bug_report: crate::bug_report::BugReportState,
    /// The updates of VYRON.
    pub updates: crate::updates::UpdatesState,
    /// Project Graph.
    pub project_graph: crate::project_graph::GraphState,
    /// Project Memory.
    pub memory: crate::memory::MemoryState,
    /// Visual Pipeline.
    pub pipeline: crate::pipeline::PipelineState,
    /// Regex Lab.
    pub regex_lab: crate::regex_lab::RegexLabState,
    /// The HTTP client.
    pub http: crate::http::HttpState,
    /// Code Tours.
    pub tours: crate::tours::ToursState,
    /// The Performance Observatory window.
    pub observatory: crate::observatory::ObservatoryState,
    /// The Build Flow window.
    pub build_flow: crate::build_flow::BuildFlowState,
    /// The Parallel Workspaces window.
    pub workspaces: crate::workspaces::WorkspacesState,
    /// The Knowledge Map.
    pub knowledge: crate::knowledge::KnowledgeState,
    /// Log Lens.
    pub log_lens: crate::log_lens::LogLensState,
    /// The Data Viewer.
    pub data_viewer: crate::data_viewer::DataViewerState,
    /// The notebooks open, by document.
    pub(crate) notebooks: std::collections::HashMap<u64, crate::notebook::NotebookView>,
    /// The Live Preview, while it runs.
    pub(crate) live: Option<crate::live::Live>,
    /// The Env Inspector.
    pub env_inspector: crate::env_inspector::EnvInspectorState,
    /// The Work Journal.
    pub work_journal: crate::work_journal::WorkJournalState,
    /// The Code Playground.
    pub playground: crate::code_playground::PlaygroundState,
    /// Unicode Guard.
    pub unicode_guard: crate::unicode_guard::UnicodeGuardState,
    /// Test Radar.
    pub test_radar: crate::test_radar::TestRadarState,
    /// Color Studio.
    pub color_studio: crate::color_studio::ColorStudioState,
    /// Changelog Writer.
    pub changelog: crate::changelog_writer::ChangelogState,
    /// Repo Weight: what makes the Git repository heavy.
    pub repo_weight: crate::repo_weight::RepoWeightState,
    /// Git History: the commits of every branch, as a graph.
    pub git_history: crate::git_history::GitHistoryState,
    /// The Compare window.
    pub compare: crate::compare::CompareState,
    /// The image viewer.
    pub image: crate::image_view::ImageState,
    /// The hex viewer.
    pub hex: crate::hex_view::HexState,
    /// The largest side of a texture.
    pub(crate) image_largest: usize,
    /// The encoding the file of the shown document looks written in, worked
    /// out when "Reopen with Encoding" opens.
    pub(crate) encoding_guess: Option<vyron_filesystem::Encoding>,
    /// Port Monitor: the ports listening and their processes.
    pub port_monitor: crate::port_monitor::PortMonitorState,
    /// Database Studio: the databases of the project.
    pub database: crate::database_studio::DatabaseStudioState,
    /// Security Scanner: the weaknesses of the project's code.
    pub security: crate::security_scanner::SecurityScannerState,
    /// The Decoder.
    pub decoder: crate::decoder::DecoderState,
    /// The Web Security Check.
    pub web_security: crate::web_security::WebSecurityState,
    /// The Security Lab window.
    pub security_lab: crate::security_lab::SecurityLabState,
    /// The Security Toolkit window.
    pub security_toolkit: crate::security_toolkit::ToolkitState,
    /// The languages the spell checker was last set to.
    pub(crate) spell_langs: Vec<vyron_insight::spell::Lang>,
    /// The Model Studio window.
    pub model_studio: crate::model_studio::ModelStudioState,
    /// Secret History: the secrets of the Git history.
    pub secret_history: crate::secret_history::SecretHistoryState,
    /// Threat Model: the STRIDE threat model written by the model.
    pub threat_model: crate::threat_model::ThreatModelState,
    /// Game Studio.
    pub game_studio: crate::game_studio::GameStudioState,
    /// The AI tools: commit message, AI Shell, AI Review, AI Translate.
    pub ai_tools: crate::ai_tools::AiToolsState,
    /// The search bar as it was closed, to open it again as it was.
    pub(crate) find_last: Option<crate::find::FindState>,
    /// The files of the project, for Go to File.
    pub(crate) files: crate::project::ProjectFiles,
    /// The search in the project.
    pub(crate) search: crate::project::ProjectSearch,
    /// A file to show at a line and a column, once it is open.
    pub(crate) goto: Option<(PathBuf, usize, usize)>,
    /// A web address to open in the browser at the next frame.
    pub(crate) open_url: Option<String>,
    /// The files of the session being opened again.
    pub(crate) restoring: Option<crate::session::Restoring>,
    pub(crate) preferences: Option<crate::view::Preferences>,
    pub(crate) about: bool,
    pub(crate) confirm: Option<Confirm>,
    closing_after_save: HashSet<u64>,
    /// Tabs to close one after the other, asking about their changes.
    close_queue: std::collections::VecDeque<u64>,
    /// The tabs closed, the last one last.
    pub(crate) closed: Vec<ClosedTab>,
    /// When each tab was last shown, by its document: the tab used the
    /// longest ago closes first past the limit of tabs.
    tab_use: HashMap<u64, u64>,
    /// The time of the frames, with `layout.frame_times`.
    pub(crate) frames: crate::frames::FrameTimes,
    /// The processor time of the frame before, as the window told it.
    frame_cpu: Option<f32>,
    /// The clock of `tab_use`.
    use_clock: u64,
    /// The number of the last closing: the tabs closed together share it.
    pub(crate) close_group: u64,
    /// The closing of several tabs under way, while it asks about changes.
    many_group: Option<u64>,
    /// The tabs being opened again, to put back in their place in turn.
    reopen_queue: std::collections::VecDeque<ClosedTab>,
    /// The tab to show once they are all back.
    reopen_show: Option<PathBuf>,
    quit_after_save: bool,
    pub(crate) closing: bool,
    close_sent: bool,
    pub(crate) message: Option<Message>,
    pub(crate) queue: Vec<CommandId>,
    applied: Option<(String, f32)>,
    fonts_set: bool,
    /// The font of the editor in use, as the settings name it.
    pub(crate) editor_font: Option<String>,
    title: String,
    pub(crate) focus_editor: bool,
    /// Whether the "Open Editors" part of the explorer is unfolded.
    pub(crate) open_editors: bool,
    /// Only the code is shown.
    pub focus: bool,
    /// Breaks and rest for the eyes.
    pub comfort: Comfort,
    /// The time of the frame being drawn, on egui's clock.
    pub(crate) now: f64,
    /// Control+scroll of a trackpad over the editor, gathered until it
    /// makes one step.
    pub(crate) wheel_points: f32,
    /// The words of the document shown, counted at a version of it.
    pub(crate) word_stats_cache: Option<((u64, u64), crate::word_count::Stats)>,
    /// The frame the wheel last zoomed the editor in.
    pub(crate) wheel_pass: Option<u64>,
    /// Git: the state of the repository.
    pub(crate) git: crate::git::GitState,
    /// The terminals of the bottom panel.
    pub(crate) terminal: crate::terminal::TerminalState,
    /// Saving without being asked.
    pub(crate) auto_save: crate::autosave::AutoSaveState,
    /// The files open, as last seen on the disk.
    pub(crate) disk: crate::disk::DiskState,
    pub(crate) nav: crate::nav::NavState,
    /// The preview of Markdown, beside the text.
    pub(crate) preview: crate::markdown::Preview,
    /// The other side of the editor, when it is split in two.
    pub(crate) split: Option<crate::split::Split>,
    /// The side chosen: 0 the left one, 1 the right one.
    pub(crate) pane: usize,
    /// The window that asks for the name of a new file, a new folder, a rename.
    pub(crate) naming: Option<crate::files::NameBox>,
    /// A file or a folder copied or cut in the explorer.
    pub(crate) file_clip: Option<crate::files::FileClip>,
    /// The explorer at the keyboard: its row, its rows.
    pub(crate) explorer_keys: crate::explorer_keys::ExplorerKeys,
    /// `Ctrl+Tab`: the tabs in the order they were used.
    pub(crate) tab_switcher: crate::tab_switcher::TabSwitcher,
    /// What is about to go to the trash, once confirmed.
    pub(crate) trashing: Option<PathBuf>,
    /// Copies and trashings running on threads of their own.
    pub(crate) file_jobs: Vec<crate::files::FileJob>,
    /// The tasks of the project.
    pub(crate) tasks: crate::tasks::TasksState,
    /// The language servers.
    pub(crate) lsp: crate::lsp::LspState,
    /// The questions of the agent sent to a language server, by server
    /// and request: where the answer goes, and whether they are symbols
    /// (rather than uses).
    pub(crate) agent_asks: HashMap<(usize, i64), (vyron_agent::lookup::Reply, bool)>,
    /// JSON checked and formatted without a server.
    pub(crate) json: crate::json_tools::JsonState,
    /// The links of Markdown checked without a server.
    pub(crate) md_links: crate::markdown_links::LinkCheck,
    /// The guide (F1), while it is open.
    pub(crate) guide: Option<crate::guide::GuideState>,
    /// The first tip shown on the welcome screen.
    pub(crate) tip: usize,
    /// The word being typed that no open file completes, as it was at
    /// the last key: letters added to it find nothing either.
    pub(crate) words_none: Option<crate::lsp::NoWords>,
    /// How many times the open files were read for words.
    pub(crate) words_read: usize,
    /// Below the caret, on the screen, at the last frame.
    pub(crate) lsp_caret_anchor: egui::Pos2,
    /// The top of the caret, on the screen, at the last frame.
    pub(crate) lsp_caret_top: egui::Pos2,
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
        let mut state = options
            .paths
            .as_ref()
            .map(|p| {
                let mut s = State::load(&p.state);
                s.forget_missing();
                s
            })
            .unwrap_or_default();
        let migrated = options.trust_folders && state.trust_known_folders();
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
        extensions.online_url = options
            .catalog
            .clone()
            .or_else(|| std::env::var("VYRON_CATALOG").ok())
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| vyron_extensions::CATALOG_URL.to_owned());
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
            trust_folders: options.trust_folders,
            restricted: false,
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
            unsaved: HashMap::new(),
            kept: crate::hot_exit::signature(&[]),
            keep_since: None,
            keeping: None,
            opening: HashSet::new(),
            preview_wanted: None,
            crumb_menu: None,
            left: LeftView::Explorer,
            right: RightView::Outline,
            assistant: Default::default(),
            ai_edit: None,
            inline: None,
            snippets: Default::default(),
            extensions,
            nvim: Default::default(),
            timeline: Default::default(),
            guardian: Default::default(),
            radar: Default::default(),
            hotspots: Default::default(),
            health: Default::default(),
            bug_report: Default::default(),
            updates: crate::updates::UpdatesState::new(options.updates.clone()),
            project_graph: Default::default(),
            memory: Default::default(),
            pipeline: Default::default(),
            regex_lab: Default::default(),
            http: Default::default(),
            tours: Default::default(),
            observatory: Default::default(),
            build_flow: Default::default(),
            workspaces: crate::workspaces::WorkspacesState {
                open_new: true,
                ..Default::default()
            },
            knowledge: Default::default(),
            log_lens: Default::default(),
            data_viewer: Default::default(),
            notebooks: Default::default(),
            live: None,
            env_inspector: Default::default(),
            work_journal: Default::default(),
            playground: Default::default(),
            unicode_guard: Default::default(),
            test_radar: Default::default(),
            color_studio: Default::default(),
            changelog: Default::default(),
            repo_weight: Default::default(),
            git_history: Default::default(),
            compare: Default::default(),
            image: Default::default(),
            hex: Default::default(),
            image_largest: 2048,
            encoding_guess: None,
            port_monitor: Default::default(),
            database: Default::default(),
            security: Default::default(),
            decoder: Default::default(),
            web_security: Default::default(),
            security_lab: Default::default(),
            security_toolkit: Default::default(),
            spell_langs: Vec::new(),
            model_studio: Default::default(),
            secret_history: Default::default(),
            threat_model: Default::default(),
            game_studio: Default::default(),
            ai_tools: Default::default(),
            keys,
            debug: Default::default(),
            bottom: BottomView::Output,
            palette: None,
            clipboard: crate::clipboard::History::default(),
            macros: crate::macros::Macros::default(),
            find: None,
            find_last: None,
            files: Default::default(),
            search: Default::default(),
            goto: None,
            open_url: None,
            restoring: None,
            preferences: None,
            about: false,
            confirm: None,
            closing_after_save: HashSet::new(),
            close_queue: Default::default(),
            closed: Vec::new(),
            tab_use: HashMap::new(),
            frames: crate::frames::FrameTimes::default(),
            frame_cpu: None,
            use_clock: 0,
            close_group: 0,
            many_group: None,
            reopen_queue: Default::default(),
            reopen_show: None,
            quit_after_save: false,
            closing: false,
            close_sent: false,
            message: None,
            queue: Vec::new(),
            applied: None,
            fonts_set: false,
            editor_font: None,
            title: String::new(),
            focus_editor: false,
            split: None,
            pane: 0,
            open_editors: true,
            focus: false,
            comfort: Comfort::default(),
            now: 0.0,
            wheel_points: 0.0,
            word_stats_cache: None,
            wheel_pass: None,
            git: Default::default(),
            terminal: Default::default(),
            auto_save: Default::default(),
            disk: Default::default(),
            nav: Default::default(),
            preview: Default::default(),
            naming: None,
            file_clip: None,
            explorer_keys: Default::default(),
            tab_switcher: Default::default(),
            trashing: None,
            file_jobs: Vec::new(),
            tasks: Default::default(),
            lsp: Default::default(),
            agent_asks: HashMap::new(),
            json: Default::default(),
            md_links: Default::default(),
            guide: None,
            tip: 0,
            words_none: None,
            words_read: 0,
            lsp_caret_anchor: egui::Pos2::ZERO,
            lsp_caret_top: egui::Pos2::ZERO,
        };
        if migrated {
            wb.save_state();
        }
        wb.load_settings(theme_problems);
        if moved > 0 {
            let t = wb.strings();
            wb.say(Level::Info, fill(t.ai_keys_moved, &[&moved]));
        }
        wb.nvim_init();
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
        self.settings.locale().strings()
    }

    /// The settings in effect.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// What VYRON remembers between two launches.
    pub fn remembered(&self) -> &State {
        &self.state
    }

    /// The problems found in the settings and themes.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// The errors and warnings the language servers found, in every file.
    pub fn problem_counts(&self) -> (usize, usize) {
        self.lsp.counts()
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

    /// The names of the terminals, in their order, and the one shown.
    pub fn terminals(&self) -> (Vec<String>, usize) {
        let names = self.terminal.tabs.iter().map(|t| t.name()).collect();
        (names, self.terminal.active)
    }

    /// The terminal shown beside the one with the keyboard, when split.
    pub fn terminal_beside(&self) -> Option<usize> {
        self.terminal.split
    }

    /// Whether the terminal has the keyboard, and whether its search bar is open.
    pub fn terminal_focus(&self) -> (bool, bool) {
        (self.terminal.focused, self.terminal.find.is_some())
    }

    /// Whether the window is closing.
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// Whether files are still being read or written.
    pub fn is_busy(&self) -> bool {
        self.files_busy()
            || self.git.is_busy()
            || self.git_history.reading()
            || self.image.loading()
            || self.hex.searching()
            || self.search.is_busy()
            || self.timeline.loading()
            || self.guardian.checking()
            || self.radar.scanning()
            || self.hotspots.reading()
            || self.health.reading()
            || self.project_graph.reading()
            || self.secret_history.reading()
            || self.threat_model.reading()
            || self.lsp.renaming_file()
            || !self.file_jobs.is_empty()
            || self.workspaces.working()
            || self.md_links.following()
            || self.extensions.compiling()
    }

    /// Files being read or written by the files thread.
    fn files_busy(&self) -> bool {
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

    /// The colour the window is cleared to before each frame: the base of
    /// the window, which is then not painted again.
    pub fn clear_color(&self) -> [f32; 4] {
        self.colors().base.to_normalized_gamma_f32()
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
        for i in 0..self.docs.len() {
            self.set_indent(i);
        }
        self.keymap_mac = None;
        self.nvim_find();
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
        // Before anything reads the folder: git must not run in it, nor
        // its language servers start, until the person trusts it.
        self.restricted = self.trust_folders && !self.state.trusts(&folder);
        if self.restricted {
            tracing::info!("{} is not trusted: restricted mode", folder.display());
            vyron_git::trust::distrust(&folder);
        } else {
            vyron_git::trust::trust(&folder);
        }
        self.nvim_cd(&folder);
        if self.tree.is_some() {
            self.remember_session();
        }
        // The tabs closed belong to the folder left.
        self.closed.clear();
        let mut tree = FileTree::new(folder.clone());
        let root = tree.needs_reading(&folder);
        self.tree = Some(tree);
        self.read_dirs(root.into_iter().collect());
        self.state.remember_folder(&folder);
        self.save_state();
        self.load_settings(Vec::new());
        self.left = LeftView::Explorer;
        self.restore_session(Some(&folder));
    }

    /// Closes the project folder; documents stay open.
    pub fn close_folder(&mut self) {
        if self.tree.is_some() {
            self.remember_session();
        }
        self.tree = None;
        self.restricted = false;
        self.state.reopen = None;
        self.save_state();
        self.load_settings(Vec::new());
    }

    /// Trusts the folder open: git runs in it, its language servers
    /// start, and it stays trusted.
    pub fn trust_folder(&mut self) {
        let Some(folder) = self.tree.as_ref().map(|t| t.root().to_path_buf()) else {
            return;
        };
        self.state.trust(&folder);
        self.save_state();
        vyron_git::trust::trust(&folder);
        self.restricted = false;
        self.git_refresh();
        let t = self.strings();
        self.say(Level::Info, t.trust_done.to_owned());
    }

    /// Whether the folder open is not trusted yet.
    pub fn is_restricted(&self) -> bool {
        self.restricted
    }

    /// The branch of the repository of the folder, once git read it.
    pub fn git_branch(&self) -> Option<String> {
        self.git.status.as_ref()?.branch.clone()
    }

    pub(crate) fn save_state(&mut self) {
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
            let read = if self.settings.explorer.compact_folders {
                tree.toggle_chain(dir)
            } else {
                tree.toggle(dir).into_iter().collect()
            };
            self.read_dirs(read);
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

    pub(crate) fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn indent(&self) -> Indent {
        Indent {
            tab_size: self.settings.editor.tab_size,
            insert_spaces: self.settings.editor.insert_spaces,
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
        if !self.settings.editor.detect_indentation || doc.path.is_none() {
            return settings;
        }
        let rope = doc.buffer.rope();
        let lines = rope.len_lines().min(2000);
        let head = rope.slice(0, rope.line_to_char(lines)).to_string();
        Indent::detect(&head, settings).unwrap_or(settings)
    }

    /// Gives a document its indentation, and remembers where it came from.
    pub(crate) fn set_indent(&mut self, index: usize) {
        let Some(doc) = self.docs.get(index) else {
            return;
        };
        let from_config = self.editorconfig_of(doc).sets_indent();
        let indent = self.indent_of(doc);
        let doc = &mut self.docs[index];
        doc.buffer.indent = indent;
        doc.indent_from_editorconfig = from_config;
    }

    /// What the `.editorconfig` files of the project say of a document:
    /// nothing without a file, or when the settings turn them off.
    pub(crate) fn editorconfig_of(&self, doc: &Document) -> vyron_filesystem::editorconfig::Props {
        match &doc.path {
            Some(path) if self.settings.files.editorconfig => {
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
        let before = self.clipboard.items().next().cloned();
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
        self.clipboard.push(&joined);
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
        self.untitled += 1;
        let id = self.new_id();
        let name = format!("{}-{}", self.strings().untitled, self.untitled);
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
        if !self.settings.explorer.preview_tabs || path.is_dir() {
            self.open_path(path);
            return;
        }
        self.preview_wanted = Some(path.clone());
        self.open_path(path);
        if self.preview_wanted.is_some()
            && !self
                .opening
                .iter()
                .any(|p| Some(p) == self.preview_wanted.as_ref())
        {
            // Opened elsewhere than in a tab (a picture, Neovim).
            self.preview_wanted = None;
        }
    }

    /// Opens a file in a tab that stays (a double click in the explorer),
    /// even while the click before still opens it as a preview.
    pub fn open_path_kept(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if self.preview_wanted.as_ref() == Some(&path) {
            self.preview_wanted = None;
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
        // In the place of the one it replaces.
        if let (Some(place), Some(from)) = (place, self.index_of(id)) {
            self.move_tab(from, place.min(self.docs.len() - 1));
        }
    }

    /// Opens a file (or a folder): in its tab if it is open already.
    pub fn open_path(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if self.preview_wanted.as_ref() != Some(&path) {
            // Asked for in earnest (a double click, a search): kept.
            self.preview_wanted = None;
            if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
                self.docs[i].preview = false;
            }
        }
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
        self.notebook_flush(index);
        let path = self.docs[index].path.clone();
        self.journal_record(vyron_insight::journal::Kind::Save, path.as_deref(), "");
        let id = self.docs[index].id;
        self.auto_save.quiet.remove(&id);
        if self.lsp.format_saves.contains_key(&id) {
            return true; // Already formatting, then saving.
        }
        if self.settings.editor.format_on_save && self.json_format_before_save(index) {
            return self.write(index, true);
        }
        if self.settings.editor.format_on_save && self.lsp_format_before_save(index) {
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
        self.journal_record(vyron_insight::journal::Kind::Save, path.as_deref(), "");
        let id = self.docs[index].id;
        self.auto_save.quiet.remove(&id);
        self.write(index, false)
    }

    /// Writes a document that has a file; `tidy` trims it first as the
    /// settings ask.
    pub(crate) fn write(&mut self, index: usize, tidy: bool) -> bool {
        if self.docs.get(index).is_none_or(|d| d.path.is_none()) {
            return false;
        }
        let config = self.editorconfig_of(&self.docs[index]);
        let files = &self.settings.files;
        let (trim, final_newline) = (
            tidy && config
                .trim_trailing_whitespace
                .unwrap_or(files.trim_trailing_whitespace),
            tidy && config
                .insert_final_newline
                .unwrap_or(files.insert_final_newline),
        );
        let history = self
            .paths
            .as_ref()
            .filter(|_| self.settings.files.local_history)
            .map(|p| p.history.clone());
        // An older encoding that cannot write a character: nothing is lost
        // in silence.
        if self.cannot_write(index, self.docs[index].encoding) {
            return false;
        }
        let doc = &mut self.docs[index];
        if let Some(ending) = config.end_of_line {
            doc.line_ending = ending;
        }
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

    /// Closes several documents: those without changes at once, then asks
    /// about each of the others in turn.
    pub fn close_many(&mut self, ids: Vec<u64>) {
        // The tabs closed here come back together.
        self.close_group += 1;
        self.many_group = Some(self.close_group);
        for id in ids {
            match self.index_of(id) {
                Some(i) if !self.docs[i].is_dirty() => self.remove(i),
                Some(_) => self.close_queue.push_back(id),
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
        tab.path.is_file() && !self.docs.iter().any(|d| d.is_file(&tab.path))
    }

    /// Opens again the last tab closed that is not open, and still there,
    /// with the tabs closed at the same time as it (Close Others…).
    pub fn reopen_closed(&mut self) {
        while let Some(last) = self.closed.pop() {
            if !self.can_reopen(&last) {
                continue;
            }
            let mut tabs = vec![last];
            while let Some(next) = self.closed.pop_if(|t| t.group == tabs[0].group) {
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
        if self.restoring.is_some() {
            return;
        }
        let Some(id) = self.active_document().map(|d| d.id) else {
            return;
        };
        if self.tab_use.get(&id) != Some(&self.use_clock) {
            self.use_clock += 1;
            self.tab_use.insert(id, self.use_clock);
        }
    }

    /// Past the limit of tabs, closes the tabs used the longest ago: never
    /// the one shown, the one aside, a pinned one or one with changes.
    pub(crate) fn keep_tab_limit(&mut self) {
        let limit = self.settings.explorer.tab_limit;
        // While a session comes back, the limit waits for all its tabs.
        if limit == 0 || self.restoring.is_some() {
            return;
        }
        self.note_tab_use();
        let aside = self.split.as_ref().map(|s| s.doc);
        while self.docs.len() > limit {
            let shown = self.active.map(|a| self.docs[a].id);
            let oldest = self
                .docs
                .iter()
                .enumerate()
                .filter(|(_, d)| {
                    !d.pinned && !d.is_dirty() && Some(d.id) != shown && Some(d.id) != aside
                })
                .min_by_key(|(_, d)| self.tab_use.get(&d.id).copied().unwrap_or(0))
                .map(|(i, _)| i);
            let Some(i) = oldest else {
                return;
            };
            self.remove(i);
        }
        let open: HashSet<u64> = self.docs.iter().map(|d| d.id).collect();
        self.tab_use.retain(|id, _| open.contains(id));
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
        while let Some(tab) = self.closed.pop() {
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
        self.closed.clear();
        self.remember_session();
    }

    /// The tabs closed that can be opened again, the last one first.
    pub fn closed_tabs(&self) -> Vec<&ClosedTab> {
        self.closed
            .iter()
            .rev()
            .filter(|t| self.can_reopen(t))
            .collect()
    }

    /// Opens again one of the tabs closed, chosen by its file.
    pub fn reopen_closed_file(&mut self, path: &Path) {
        if let Some(i) = self.closed.iter().rposition(|t| t.path == path) {
            let tab = self.closed.remove(i);
            if self.can_reopen(&tab) {
                self.reopen(vec![tab]);
            }
        }
    }

    /// Opens tabs again, the last one closed first: each goes back to its
    /// place, pinned if it was, its caret where it was.
    fn reopen(&mut self, tabs: Vec<ClosedTab>) {
        self.reopen_show = tabs.first().map(|t| t.path.clone());
        for tab in tabs {
            let path = tab.path.clone();
            self.reopen_queue.push_back(tab);
            self.open_path(path);
        }
        self.place_reopened();
    }

    /// Puts the tabs opened again back in their place, in the order they
    /// were closed in, as they open; a file that did not open is passed.
    fn place_reopened(&mut self) {
        while let Some(tab) = self.reopen_queue.front() {
            let Some(i) = self.docs.iter().position(|d| d.is_file(&tab.path)) else {
                if self.opening.contains(&tab.path) {
                    return;
                }
                self.reopen_queue.pop_front();
                continue;
            };
            let Some(tab) = self.reopen_queue.pop_front() else {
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
        if let Some(path) = self.reopen_show.take() {
            if let Some(i) = self.docs.iter().position(|d| d.is_file(&path)) {
                self.activate(i);
            }
            self.remember_session();
        }
    }

    /// Asks about the next document waiting to be closed.
    fn close_next(&mut self) {
        while self.confirm.is_none()
            && let Some(id) = self.close_queue.pop_front()
        {
            if let Some(i) = self.index_of(id) {
                self.close(i);
            }
        }
        if self.confirm.is_none() {
            self.many_group = None;
        }
    }

    /// The documents a closing of several tabs concerns.
    pub(crate) fn tabs_to_close(&self, command: CommandId, from: Option<usize>) -> Vec<u64> {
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

    fn remove(&mut self, index: usize) {
        let doc = self.docs.remove(index);
        self.debug.keep(&doc);
        if let Some(path) = doc.path {
            let (line, column) = doc.buffer.caret_position();
            let group = match self.many_group {
                Some(g) => g,
                None => {
                    self.close_group += 1;
                    self.close_group
                }
            };
            self.closed.retain(|t| t.path != path);
            self.closed.push(ClosedTab {
                path,
                line,
                column,
                place: index,
                pinned: doc.pinned,
                group,
            });
            if self.closed.len() > 30 {
                self.closed.remove(0);
            }
        }
        self.active = match self.active {
            _ if self.docs.is_empty() => None,
            Some(a) if a > index => Some(a - 1),
            Some(a) if a == index => Some(index.min(self.docs.len() - 1)),
            other => other,
        };
        self.focus_editor = self.active.is_some();
    }

    pub(crate) fn index_of(&self, id: u64) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    /// How many times the open files were read for word completion.
    pub fn words_read(&self) -> usize {
        self.words_read
    }

    /// The number of documents with changes.
    pub fn dirty_count(&self) -> usize {
        self.docs.iter().filter(|d| d.is_dirty()).count()
    }

    /// Asks to quit; asks first if documents have changes.
    pub fn quit(&mut self) {
        if self.nvim_quit_first() {
            // Neovim asks about its buffers, then VYRON goes on.
        } else if self.dirty_count() > 0 && !self.keep_unsaved() {
            self.confirm = Some(Confirm::Quit);
        } else {
            if self.dirty_count() == 0 {
                self.forget_unsaved();
            }
            self.closing = true;
        }
    }

    /// Answers the question on screen.
    pub fn answer(&mut self, answer: Answer) {
        let Some(question) = self.confirm.take() else {
            return;
        };
        match (question, answer) {
            (_, Answer::Cancel) => {
                self.close_queue.clear();
                self.many_group = None;
            }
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
            (Confirm::Quit, Answer::DontSave) => {
                self.forget_unsaved();
                self.closing = true;
            }
        }
        self.close_next();
    }

    fn check_quit(&mut self) {
        if self.quit_after_save
            && self.dirty_count() == 0
            && !self.docs.iter().any(|d| d.saving.is_some())
            && self.lsp.format_saves.is_empty()
        {
            self.forget_unsaved();
            self.closing = true;
        }
    }

    // ── The worker's answers ────────────────────────────────────────────

    /// Takes the answers of the files thread.
    pub fn poll(&mut self) {
        self.poll_project();
        self.git_poll();
        self.assistant_poll();
        self.ai_edit_poll();
        self.debug_poll();
        self.extensions_poll();
        self.http_poll();
        self.poll_tool(|w| &mut w.observatory);
        self.poll_tool(|w| &mut w.build_flow);
        self.workspaces_poll();
        self.poll_tool(|w| &mut w.knowledge);
        self.poll_tool(|w| &mut w.log_lens);
        self.poll_tool(|w| &mut w.data_viewer);
        self.poll_tool(|w| &mut w.env_inspector);
        self.poll_tool(|w| &mut w.work_journal);
        self.journal_tick();
        self.poll_tool(|w| &mut w.playground);
        self.poll_tool(|w| &mut w.unicode_guard);
        self.poll_tool(|w| &mut w.test_radar);
        self.poll_tool(|w| &mut w.color_studio);
        self.poll_tool(|w| &mut w.changelog);
        self.poll_tool(|w| &mut w.repo_weight);
        self.git_history_poll();
        self.poll_tool(|w| &mut w.port_monitor);
        let mut database = std::mem::take(&mut self.database);
        database.poll(self);
        self.database = database;
        self.poll_tool(|w| &mut w.security);
        self.poll_tool(|w| &mut w.decoder);
        self.poll_tool(|w| &mut w.web_security);
        self.poll_tool(|w| &mut w.security_lab);
        self.security_toolkit_poll();
        self.spell_sync();
        self.model_studio.poll(self.strings());
        self.poll_tool(|w| &mut w.secret_history);
        self.poll_tool(|w| &mut w.threat_model);
        let mut game_studio = std::mem::take(&mut self.game_studio);
        game_studio.poll(self);
        self.game_studio = game_studio;
        self.ai_tools_poll();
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
                    tree.set_folder(dir.clone(), result);
                    let read = tree.after_read(&dir);
                    self.read_dirs(read);
                }
            }
            Response::Opened { path, result } => {
                self.opening.remove(&path);
                if result.is_err() {
                    self.restored(None);
                    self.place_reopened();
                }
                let name = path.display().to_string();
                match result {
                    Ok(decoded) => {
                        if decoded.lossy {
                            self.say(Level::Warn, fill(t.file_lossy, &[&name]));
                        }
                        let id = self.new_id();
                        self.state.remember_file(&path);
                        let mut doc = Document::from_file(id, path.clone(), decoded);
                        doc.breakpoints = self.debug.restore(&path);
                        self.docs.push(doc);
                        self.set_indent(self.docs.len() - 1);
                        if self.preview_wanted.as_ref() == Some(&path) {
                            self.preview_wanted = None;
                            self.became_preview(self.docs.len() - 1);
                        }
                        self.stamp(id, &path);
                        if let Some(i) = self.index_of(id) {
                            self.activate(i);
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
                        self.git_refresh();
                    }
                    Err(ReadError::TooLarge { size }) => {
                        let mb = format!("{:.1}", size as f64 / 1_048_576.0);
                        let text = fill(
                            t.file_too_large,
                            &[&name, &mb, &self.settings.files.large_file_mb],
                        );
                        self.say(Level::Warn, text);
                    }
                    Err(ReadError::Binary) => self.hex.open(path.clone()),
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
                            self.docs[i].format_changed = false;
                            // Written as typed: the pages read the file again.
                            self.live_saved(i);
                        }
                        self.stamp(document, &path);
                        self.memory_saved(i);
                        if !self.auto_save.quiet.remove(&document) {
                            let title = self.docs[i].title();
                            self.say(Level::Info, fill(t.saved, &[&title]));
                        }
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
                        self.git_refresh();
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

    /// Reads a file again into its open document, if it has no unsaved
    /// changes (after Git put back its content).
    pub(crate) fn reload_from_disk(&mut self, path: &Path) {
        if let Some(i) = self
            .docs
            .iter()
            .position(|d| d.path.as_deref() == Some(path) && !d.buffer.is_dirty())
        {
            self.reload_document(i);
        }
    }

    // ── Commands ────────────────────────────────────────────────────────

    /// Runs a command.
    pub fn run(&mut self, command: CommandId) {
        tracing::debug!("command {command}");
        if command.is_security() && !self.settings.layout.security_tools {
            let t = self.strings();
            self.say(Level::Info, t.sl_disabled.to_owned());
            return;
        }
        let active = self.active;
        match command {
            CommandId::NewFile => self.new_document(),
            CommandId::NewFileFromSelection => self.new_file_from_selection(false),
            CommandId::MoveSelectionToNewFile => self.new_file_from_selection(true),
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
            CommandId::SaveWithoutFormatting => {
                if let Some(i) = active {
                    self.save_without_formatting(i);
                }
            }
            CommandId::RecenterCaret | CommandId::CaretInView => {
                if let Some(i) = active {
                    let d = &mut self.docs[i];
                    let now = (d.buffer.selection().head, d.buffer.version());
                    let center = command == CommandId::RecenterCaret;
                    let last = if center {
                        d.view.recenter_last
                    } else {
                        d.view.caret_in_view_last
                    };
                    // Again at once: the next place; else the middle.
                    let step = match last {
                        Some((head, version, step)) if (head, version) == now => (step + 1) % 3,
                        _ => 0,
                    };
                    if center {
                        d.view.recenter_last = Some((now.0, now.1, step));
                        d.view.recenter = Some(step);
                    } else {
                        d.view.caret_in_view = Some(step);
                    }
                }
            }
            CommandId::PreviousParagraph
            | CommandId::NextParagraph
            | CommandId::SelectToPreviousParagraph
            | CommandId::SelectToNextParagraph => {
                if let Some(d) = self.active_document_mut() {
                    let forward = matches!(
                        command,
                        CommandId::NextParagraph | CommandId::SelectToNextParagraph
                    );
                    let extend = matches!(
                        command,
                        CommandId::SelectToPreviousParagraph | CommandId::SelectToNextParagraph
                    );
                    d.buffer.move_paragraph(forward, extend);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ScrollHalfPageUp | CommandId::ScrollHalfPageDown => {
                if let Some(i) = active {
                    let by = if command == CommandId::ScrollHalfPageUp {
                        -1
                    } else {
                        1
                    };
                    self.docs[i].view.half_pages += by;
                }
            }
            CommandId::ScrollLineUp | CommandId::ScrollLineDown => {
                if let Some(i) = active {
                    let by = if command == CommandId::ScrollLineUp {
                        -1
                    } else {
                        1
                    };
                    self.docs[i].view.scroll_lines += by;
                }
            }
            CommandId::CloseTab => {
                if let Some(i) = active {
                    self.close(i);
                }
            }
            CommandId::CloseOtherTabs
            | CommandId::CloseSavedTabs
            | CommandId::CloseAllTabs
            | CommandId::CloseTabsToRight
            | CommandId::CloseTabsToLeft => {
                let ids = self.tabs_to_close(command, active);
                self.close_many(ids);
            }
            CommandId::TogglePinTab => {
                if let Some(i) = active {
                    self.toggle_pin(i);
                }
            }
            CommandId::MoveTabLeft | CommandId::MoveTabRight => {
                if let Some(i) = active {
                    let to = if command == CommandId::MoveTabLeft {
                        i.checked_sub(1)
                    } else {
                        Some(i + 1)
                    };
                    if let Some(to) = to {
                        self.move_tab(i, to);
                        self.remember_session();
                    }
                }
            }
            CommandId::GoToTab1
            | CommandId::GoToTab2
            | CommandId::GoToTab3
            | CommandId::GoToTab4
            | CommandId::GoToTab5
            | CommandId::GoToTab6
            | CommandId::GoToTab7
            | CommandId::GoToTab8
            | CommandId::GoToLastTab => {
                let tabs = self.docs.len();
                let place = match command {
                    CommandId::GoToTab1 => 0,
                    CommandId::GoToTab2 => 1,
                    CommandId::GoToTab3 => 2,
                    CommandId::GoToTab4 => 3,
                    CommandId::GoToTab5 => 4,
                    CommandId::GoToTab6 => 5,
                    CommandId::GoToTab7 => 6,
                    CommandId::GoToTab8 => 7,
                    _ => tabs.saturating_sub(1),
                };
                if place < tabs {
                    self.activate(place);
                }
            }
            CommandId::ReopenClosedTab => self.reopen_closed(),
            CommandId::ReopenAllClosedTabs => self.reopen_all_closed(),
            CommandId::SortTabsByName | CommandId::SortTabsByFolder | CommandId::SortTabsByType => {
                self.sort_tabs(command)
            }
            CommandId::ForgetClosedTabs => self.forget_closed(),
            CommandId::ReopenClosedTabFrom => self.open_palette(crate::palette::Mode::Closed),
            CommandId::CloseFolder => self.close_folder(),
            CommandId::TrustFolder => self.trust_folder(),
            CommandId::Quit => self.quit(),
            CommandId::DeleteToLineStart | CommandId::DeleteToLineEnd => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::DeleteToLineStart {
                        d.buffer.delete_to_line_start();
                    } else {
                        d.buffer.delete_to_line_end();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DeleteSubwordLeft | CommandId::DeleteSubwordRight => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::DeleteSubwordLeft {
                        d.buffer.backspace_subword();
                    } else {
                        d.buffer.delete_subword();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SubwordLeft
            | CommandId::SubwordRight
            | CommandId::SelectSubwordLeft
            | CommandId::SelectSubwordRight => {
                if let Some(d) = self.active_document_mut() {
                    let extend = matches!(
                        command,
                        CommandId::SelectSubwordLeft | CommandId::SelectSubwordRight
                    );
                    if matches!(
                        command,
                        CommandId::SubwordLeft | CommandId::SelectSubwordLeft
                    ) {
                        d.buffer.move_subword_left(extend);
                    } else {
                        d.buffer.move_subword_right(extend);
                    }
                    d.view.scroll_to_caret = true;
                }
            }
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
            CommandId::Find => self.open_find(false),
            CommandId::Replace => self.open_find(true),
            CommandId::FindNext => self.find_step(true),
            CommandId::FindPrevious => self.find_step(false),
            CommandId::SelectNextOccurrence => self.select_next_occurrence(),
            CommandId::CursorUndo | CommandId::CursorRedo => {
                if let Some(d) = self.active.and_then(|i| self.docs.get_mut(i)) {
                    let moved = if command == CommandId::CursorUndo {
                        d.view.carets.undo(&mut d.buffer)
                    } else {
                        d.view.carets.redo(&mut d.buffer)
                    };
                    d.view.scroll_to_caret |= moved;
                }
            }
            CommandId::SelectAllOccurrences => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_all_occurrences();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ExpandSelection | CommandId::ShrinkSelection => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::ExpandSelection {
                        d.buffer.expand_selection();
                    } else {
                        d.buffer.shrink_selection();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::AddCaretAbove | CommandId::AddCaretBelow => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.add_caret_line(command == CommandId::AddCaretAbove);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ColumnSelectUp
            | CommandId::ColumnSelectDown
            | CommandId::ColumnSelectLeft
            | CommandId::ColumnSelectRight => {
                let (lines, columns) = match command {
                    CommandId::ColumnSelectUp => (-1, 0),
                    CommandId::ColumnSelectDown => (1, 0),
                    CommandId::ColumnSelectLeft => (0, -1),
                    _ => (0, 1),
                };
                if let Some(d) = self.active_document_mut() {
                    d.buffer.column_select(lines, columns);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::CaretsAtLineEnds => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.carets_at_line_ends();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ToggleMacroRecording => {
                let keys = |c| self.keymap.label(c).unwrap_or_default().to_owned();
                if self.macros.is_recording() {
                    let n = self.macros.stop();
                    let text = fill(
                        self.strings().macro_saved,
                        &[&n, &keys(CommandId::PlayMacro)],
                    );
                    self.say(Level::Info, text);
                } else {
                    // The light of the status bar says it, and how to stop.
                    self.macros.start();
                    self.message = None;
                }
            }
            CommandId::PlayMacro => {
                if self.active.is_some() && self.macros.play() {
                    self.focus_editor = true;
                } else if !self.macros.is_recording() {
                    let keys = self
                        .keymap
                        .label(CommandId::ToggleMacroRecording)
                        .unwrap_or_default()
                        .to_owned();
                    let text = fill(self.strings().macro_none, &[&keys]);
                    self.say(Level::Info, text);
                }
            }
            CommandId::OpenRecent => self.open_palette(crate::palette::Mode::Recent),
            CommandId::CopyWithColors => crate::rich_copy::copy(self),
            CommandId::CopyAsMarkdown => self.copy_as_markdown(),
            CommandId::CopyLineLink => self.copy_line_link(),
            CommandId::OpenLineLink => self.open_line_link(),
            CommandId::EncodeSelection => self.encode_selection_pick(),
            CommandId::DecodeSelection => self.decode_selection(),
            CommandId::EscapeString => self.escape_string(true),
            CommandId::UnescapeString => self.escape_string(false),
            CommandId::InsertValue => self.insert_value_pick(),
            CommandId::Rewrap => self.rewrap(),
            CommandId::Calculate => self.calculate(),
            CommandId::SumSelection => self.sum_selection(),
            CommandId::StraightenQuotes => self.straighten_quotes(),
            CommandId::RemoveBrackets => self.remove_brackets(),
            CommandId::WrapWithTag => self.wrap_with_tag(),
            CommandId::RemoveTag => self.remove_tag(),
            CommandId::GoToMatchingTag => self.go_to_matching_tag(),
            CommandId::CopyRelativePath => self.copy_path(false),
            CommandId::CopyPathAndLine => self.copy_path(true),
            CommandId::AlignLines => self.align_lines(),
            CommandId::ToggleValue => self.toggle_value(),
            CommandId::ConvertNumberBase => self.convert_number_base(),
            CommandId::KeepMatchingLines => self.filter_lines(true),
            CommandId::DeleteMatchingLines => self.filter_lines(false),
            CommandId::ToggleQuotes => self.toggle_quotes(),
            CommandId::CopyAppend => self.copy_append(false),
            CommandId::CutAppend => self.copy_append(true),
            CommandId::PasteFromHistory => {
                if self.active.is_some() {
                    self.open_palette(crate::palette::Mode::Clipboard);
                }
            }
            CommandId::IncrementNumber | CommandId::DecrementNumber => {
                let by = if command == CommandId::IncrementNumber {
                    1
                } else {
                    -1
                };
                if let Some(d) = self.active_document_mut()
                    && d.buffer.step_numbers(by)
                {
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ShowGit => {
                crate::git::show_view(self);
                if !self.settings.layout.left_sidebar {
                    self.change_settings(|s| s.layout.left_sidebar = true);
                }
            }
            CommandId::ShowExtensions => self.show_extensions(),
            CommandId::ToggleNeovim => self.toggle_neovim(),
            CommandId::InstallExtension => {
                self.show_extensions();
                self.install_extension_from_folder();
            }
            CommandId::GitCommit => self.git_commit(),
            CommandId::GitStageAll => self.git_stage_all(),
            CommandId::GitRefresh => self.git_refresh(),
            CommandId::GitSwitchBranch => self.git_branches(),
            CommandId::GitStash => self.git_stash_ask(),
            CommandId::GitStashes => self.git_stash_list(),
            CommandId::ShowGitHistory => self.show_git_history(),
            CommandId::CompareWithSaved => self.compare_with_saved(),
            CommandId::CompareWithClipboard => self.compare_with_clipboard(),
            CommandId::ReopenWithEncoding
            | CommandId::SaveWithEncoding
            | CommandId::ChangeLineEnding => self.encoding_command(command),
            CommandId::CompareWithFile => self.compare_with_file(),
            CommandId::OpenInHexViewer => self.show_tool(|w| &mut w.hex),
            CommandId::MarkdownBold
            | CommandId::MarkdownItalic
            | CommandId::MarkdownStrikethrough
            | CommandId::MarkdownCode
            | CommandId::MarkdownLink
            | CommandId::MarkdownHeading
            | CommandId::MarkdownBulletList
            | CommandId::MarkdownNumberedList
            | CommandId::MarkdownTaskList
            | CommandId::MarkdownToggleTask
            | CommandId::MarkdownRenumberList
            | CommandId::MarkdownPromoteHeading
            | CommandId::MarkdownDemoteHeading
            | CommandId::MarkdownInsertFootnote
            | CommandId::MarkdownQuote
            | CommandId::MarkdownTable
            | CommandId::MarkdownTableInsertRow
            | CommandId::MarkdownTableInsertColumn
            | CommandId::MarkdownTableDeleteColumn
            | CommandId::MarkdownTableAlignColumn
            | CommandId::MarkdownTableMoveColumnLeft
            | CommandId::MarkdownTableMoveColumnRight
            | CommandId::MarkdownTableSortByColumn
            | CommandId::MarkdownTableOfContents => self.markdown_tool(command),
            CommandId::GitCreateBranch => self.git_new_branch(),
            CommandId::GitFetch | CommandId::GitPull | CommandId::GitPush => self.git_sync(command),
            CommandId::ToggleTerminal => self.terminal_toggle(),
            CommandId::NewTerminal => self.terminal_new(),
            CommandId::KillTerminal => {
                let i = self.terminal.active;
                self.terminal_close(i);
            }
            CommandId::ClearTerminal => self.terminal_clear(),
            CommandId::SplitTerminal => self.terminal_split(),
            CommandId::TerminalOutputToEditor => self.terminal_output_to_editor(),
            CommandId::RenameTerminal => {
                self.show_terminal();
                self.terminal_rename(self.terminal.active);
            }
            CommandId::RunSelectionInTerminal => self.terminal_run_selection(),
            CommandId::RunTask => self.open_tasks(),
            CommandId::RunBuildTask => self.run_task_of(vyron_filesystem::tasks::Group::Build),
            CommandId::RunTestTask => self.run_task_of(vyron_filesystem::tasks::Group::Test),
            CommandId::RerunLastTask => self.rerun_task(),
            CommandId::TriggerSuggest => {
                self.lsp.menu = None;
                self.lsp_complete(None, true);
            }
            CommandId::GoToDefinition => self.lsp_definition(None),
            CommandId::PeekDefinition => self.lsp_peek(),
            CommandId::GoToSymbolInProject => self.lsp_project_symbols(),
            CommandId::GoToTypeDefinition => self.lsp_goto(crate::lsp::Goto::TypeDefinition),
            CommandId::GoToImplementation => self.lsp_goto(crate::lsp::Goto::Implementation),
            CommandId::ShowIncomingCalls => self.lsp_calls(true),
            CommandId::ShowOutgoingCalls => self.lsp_calls(false),
            CommandId::ShowSupertypes => self.lsp_types(true),
            CommandId::ShowSubtypes => self.lsp_types(false),
            CommandId::OpenLink => {
                if let Some(index) = self.active {
                    let at = self.docs[index].buffer.selection().head;
                    if !self.follow_link(index, at) {
                        let t = self.strings();
                        self.say(Level::Info, t.no_link.to_owned());
                    }
                }
            }
            CommandId::SnakeCase
            | CommandId::CamelCase
            | CommandId::PascalCase
            | CommandId::KebabCase
            | CommandId::ConstantCase => {
                use vyron_editor::Case;
                let case = match command {
                    CommandId::SnakeCase => Case::Snake,
                    CommandId::CamelCase => Case::Camel,
                    CommandId::PascalCase => Case::Pascal,
                    CommandId::KebabCase => Case::Kebab,
                    _ => Case::Constant,
                };
                if let Some(d) = self.active_document_mut() {
                    d.buffer.code_case(case);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::IndentWithSpaces | CommandId::IndentWithTabs => {
                let spaces = command == CommandId::IndentWithSpaces;
                if let Some(d) = self.active_document_mut() {
                    let n = d.buffer.convert_indentation(spaces);
                    let t = self.strings();
                    self.say(Level::Info, fill(t.indent_converted, &[&n.to_string()]));
                }
            }
            CommandId::ToggleReadOnly => self.toggle_read_only(),
            CommandId::ToggleWordWrap => {
                let on = !self.settings.editor.word_wrap;
                self.change_settings(|s| s.editor.word_wrap = on);
            }
            CommandId::FindReferences => self.lsp_references(),
            CommandId::RenameSymbol => self.lsp_start_rename(),
            CommandId::CodeAction => self.lsp_code_actions(),
            CommandId::FormatDocument => {
                if !self.json_format() {
                    self.lsp_format();
                }
            }
            CommandId::FormatSelection => self.lsp_format_selection(),
            CommandId::OrganizeImports => self.lsp_organize_imports(),
            CommandId::JsonMinify => self.json_minify(),
            CommandId::CopyJsonPath => self.json_copy_path(),
            CommandId::JsonSortKeys => self.json_sort_keys(),
            CommandId::ShowHover => self.lsp_hover_at_caret(),
            CommandId::NextProblem => self.lsp_next_problem(true),
            CommandId::PreviousProblem => self.lsp_next_problem(false),
            CommandId::ShowProblems => crate::lsp::show_problems(self),
            CommandId::LanguageServerInfo => {
                if let Some(d) = self.active_document() {
                    self.lsp.help = Some(d.language);
                }
            }
            CommandId::RestartLanguageServer => self.lsp_restart(),
            CommandId::GitDiff => {
                if let Some(path) = self.active_document().and_then(|d| d.path.clone()) {
                    self.show_diff(path);
                }
            }
            CommandId::ShowTimeline => self.show_tool(|w| &mut w.timeline),
            CommandId::ShowDependencies => self.show_tool(|w| &mut w.guardian),
            CommandId::ExportSbom => {
                self.with_tool(|w| &mut w.guardian, |g, host| g.export_sbom(host))
            }
            CommandId::ShowRadar => self.show_tool(|w| &mut w.radar),
            CommandId::ShowHotspots => self.show_tool(|w| &mut w.hotspots),
            CommandId::ShowProjectHealth => self.show_health(),
            CommandId::ShowGraph => self.show_tool(|w| &mut w.project_graph),
            CommandId::ShowMemory => self.show_memory(None),
            CommandId::PinNote => self.pin_note(),
            CommandId::ShowPipeline => self.show_tool(|w| &mut w.pipeline),
            CommandId::ShowRegexLab => self.show_tool(|w| &mut w.regex_lab),
            CommandId::SendHttpRequest => self.send_http_at_caret(),
            CommandId::ShowTours => self.show_tours(),
            CommandId::ShowObservatory => self.show_tool(|w| &mut w.observatory),
            CommandId::ShowBuildFlow => self.show_tool(|w| &mut w.build_flow),
            CommandId::ShowWorkspaces => self.show_workspaces(),
            CommandId::ShowKnowledgeMap => self.show_tool(|w| &mut w.knowledge),
            CommandId::ShowLogLens => self.show_tool(|w| &mut w.log_lens),
            CommandId::ShowDataViewer => self.show_tool(|w| &mut w.data_viewer),
            CommandId::ShowEnvInspector => self.show_tool(|w| &mut w.env_inspector),
            CommandId::ShowWorkJournal => self.show_tool(|w| &mut w.work_journal),
            CommandId::ShowCodePlayground => self.show_tool(|w| &mut w.playground),
            CommandId::ShowUnicodeGuard => self.show_tool(|w| &mut w.unicode_guard),
            CommandId::ShowTestRadar => self.show_tool(|w| &mut w.test_radar),
            CommandId::ShowColorStudio => self.show_tool(|w| &mut w.color_studio),
            CommandId::ShowChangelogWriter => self.show_tool(|w| &mut w.changelog),
            CommandId::ShowRepoWeight => self.show_tool(|w| &mut w.repo_weight),
            CommandId::ShowPortMonitor => self.show_tool(|w| &mut w.port_monitor),
            CommandId::ShowDatabaseStudio => self.show_database_studio(),
            CommandId::ShowSecurityScanner => self.show_tool(|w| &mut w.security),
            CommandId::ShowDecoder => self.show_tool(|w| &mut w.decoder),
            CommandId::ShowWebSecurity => self.show_tool(|w| &mut w.web_security),
            CommandId::ShowSecretHistory => self.show_tool(|w| &mut w.secret_history),
            CommandId::ShowThreatModel => self.show_tool(|w| &mut w.threat_model),
            CommandId::ShowGameStudio => self.show_game_studio(),
            CommandId::ShowSecurityLab => {
                // The address checked in Web Security, when none was typed.
                let web = self.web_security.url.trim();
                if self.security_lab.url.is_empty() && !web.is_empty() {
                    self.security_lab.url = web.to_owned();
                }
                self.show_tool(|w| &mut w.security_lab)
            }
            CommandId::ShowModelStudio => self.show_model_studio(),
            CommandId::ExplainWithAi => self.ai_code_action(crate::ai_tools::CodeAction::Explain),
            CommandId::DocumentWithAi => self.ai_code_action(crate::ai_tools::CodeAction::Document),
            CommandId::TestsWithAi => self.ai_code_action(crate::ai_tools::CodeAction::Tests),
            CommandId::OptimizeWithAi => self.ai_code_action(crate::ai_tools::CodeAction::Optimize),
            CommandId::SimplifyWithAi => self.ai_code_action(crate::ai_tools::CodeAction::Simplify),
            CommandId::ProofreadWithAi => {
                self.ai_code_action(crate::ai_tools::CodeAction::Proofread)
            }
            CommandId::ToggleSpellCheck => self.toggle_spell_check(),
            CommandId::ShowSecurityToolkit => self.show_security_toolkit(),
            CommandId::WriteCommitMessage => self.ai_commit_message(),
            CommandId::ShowAiShell => self.show_ai_shell(),
            CommandId::ShowAiReview => self.show_ai_review(),
            CommandId::ShowAiTranslate => self.show_ai_translate(),
            CommandId::CompareModels => self.show_compare_models(),
            CommandId::AddTourStep => self.tour_add_step(),
            CommandId::NextChange => self.go_to_change(true),
            CommandId::PreviousChange => self.go_to_change(false),
            CommandId::ToggleBookmark => self.toggle_bookmark(),
            CommandId::NextBookmark => self.go_to_bookmark(true),
            CommandId::PreviousBookmark => self.go_to_bookmark(false),
            CommandId::ClearBookmarks => self.clear_bookmarks(),
            CommandId::RevertChange => {
                if let Some(d) = self.active_document_mut() {
                    crate::git::update_hunks(d);
                    let (line, _) = d.buffer.caret_position();
                    let hit = d.git.hunks.iter().position(|h| {
                        h.new.contains(&line) || h.new.is_empty() && h.new.start == line
                    });
                    if let Some(i) = hit {
                        crate::git::revert_hunk(d, i);
                    }
                }
            }
            CommandId::StageChange => {
                let hit = self.active_document_mut().and_then(|d| {
                    crate::git::update_hunks(d);
                    let (line, _) = d.buffer.caret_position();
                    d.git.hunks.iter().position(|h| {
                        h.new.contains(&line) || h.new.is_empty() && h.new.start == line
                    })
                });
                if let Some(i) = hit {
                    self.stage_hunk(i);
                }
            }
            CommandId::SingleCaret => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.single();
                }
            }
            CommandId::ToggleComment => {
                if let Some(d) = self.active_document_mut()
                    && let Some(prefix) = d.language.line_comment()
                {
                    d.buffer.toggle_comment(prefix);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DuplicateLine => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.duplicate_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DuplicateSelection => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.duplicate_selection();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::MoveLineUp | CommandId::MoveLineDown => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.move_lines(command == CommandId::MoveLineUp);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::MoveParagraphUp | CommandId::MoveParagraphDown => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer
                        .swap_paragraph(command == CommandId::MoveParagraphUp);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DuplicateParagraph | CommandId::DeleteParagraph => {
                if let Some(d) = self.active_document_mut() {
                    if command == CommandId::DuplicateParagraph {
                        d.buffer.duplicate_paragraph();
                    } else {
                        d.buffer.delete_paragraph();
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SortParagraphs
            | CommandId::SortParagraphsByLength
            | CommandId::ReverseParagraphs
            | CommandId::ShuffleParagraphs
            | CommandId::MergeParagraphs => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::SortParagraphs => d.buffer.sort_paragraphs(),
                        CommandId::SortParagraphsByLength => d.buffer.sort_paragraphs_by_length(),
                        CommandId::ReverseParagraphs => d.buffer.reverse_paragraphs(),
                        CommandId::ShuffleParagraphs => {
                            d.buffer.shuffle_paragraphs(crate::snippets::random())
                        }
                        _ => d.buffer.merge_paragraphs(),
                    };
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectParagraph => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_paragraph();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectLines => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.select_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::DeleteLine => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.delete_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::CopyLineUp
            | CommandId::CopyLineDown
            | CommandId::InsertLineBelow
            | CommandId::InsertLineAbove
            | CommandId::TitleCase
            | CommandId::SentenceCase => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::CopyLineUp => d.buffer.copy_lines(true),
                        CommandId::CopyLineDown => d.buffer.copy_lines(false),
                        CommandId::InsertLineBelow => d.buffer.insert_line(false),
                        CommandId::InsertLineAbove => d.buffer.insert_line(true),
                        CommandId::SentenceCase => d.buffer.sentence_case(),
                        _ => d.buffer.title_case(),
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::ToggleBlockComment => {
                if let Some(d) = self.active_document_mut()
                    && let Some((open, close)) = d.language.block_comment()
                {
                    d.buffer.toggle_block_comment(open, close);
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::GoToBracket => {
                if let Some(d) = self.active_document_mut() {
                    let text: Vec<char> = d.buffer.text().chars().collect();
                    let caret = d.buffer.selection().head;
                    if let Some((here, there)) = crate::matching::matching_bracket(&text, caret) {
                        // Before an opening bracket, after a closing one:
                        // the caret lands on the other side of the pair.
                        let at = if there > here { there + 1 } else { there };
                        d.buffer.set_caret(at, false);
                        d.view.scroll_to_caret = true;
                    }
                }
            }
            CommandId::SortLinesAscending
            | CommandId::SortLinesDescending
            | CommandId::UniqueLines
            | CommandId::SortLinesByLength
            | CommandId::SortLinesByNumber
            | CommandId::SortWords
            | CommandId::ReverseLines
            | CommandId::JoinLines
            | CommandId::ShuffleLines
            | CommandId::Uppercase
            | CommandId::Lowercase => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::SortLinesAscending => d.buffer.sort_lines(false),
                        CommandId::SortLinesDescending => d.buffer.sort_lines(true),
                        CommandId::UniqueLines => d.buffer.unique_lines(),
                        CommandId::SortLinesByLength => d.buffer.sort_lines_by_length(false),
                        CommandId::SortLinesByNumber => d.buffer.sort_lines_by_number(),
                        CommandId::SortWords => d.buffer.sort_words(),
                        CommandId::ReverseLines => d.buffer.reverse_lines(),
                        CommandId::JoinLines => d.buffer.join_lines(),
                        CommandId::ShuffleLines => {
                            d.buffer.shuffle_lines(crate::snippets::random())
                        }
                        CommandId::Uppercase => d.buffer.change_case(true),
                        _ => d.buffer.change_case(false),
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SplitIntoLines => self.split_into_lines(),
            CommandId::SortLinesByColumn => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let read_only = d.buffer.is_read_only();
                    let moved = d.buffer.sort_by_column();
                    d.view.scroll_to_caret = true;
                    if !moved && !read_only {
                        self.say(Level::Info, t.sort_column_same.to_owned());
                    }
                }
            }
            CommandId::AlignColumns | CommandId::ShrinkColumns => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let read_only = d.buffer.is_read_only();
                    let found = d.buffer.columns(command == CommandId::AlignColumns);
                    d.view.scroll_to_caret = true;
                    if !found && !read_only {
                        self.say(Level::Info, t.columns_nothing.to_owned());
                    }
                }
            }
            CommandId::ToMarkdownTable | CommandId::MarkdownTableToCsv => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let read_only = d.buffer.is_read_only();
                    let to_markdown = command == CommandId::ToMarkdownTable;
                    let found = d.buffer.convert_table(to_markdown);
                    d.view.scroll_to_caret = true;
                    if !found && !read_only {
                        let why = if to_markdown {
                            t.columns_nothing
                        } else {
                            t.markdown_table_nothing
                        };
                        self.say(Level::Info, why.to_owned());
                    }
                }
            }
            CommandId::NumberLines => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.number_lines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SwapCase => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.swap_case();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::RemoveAccents
            | CommandId::ReverseText
            | CommandId::TransposeCharacters
            | CommandId::TransposeWords => {
                if let Some(d) = self.active_document_mut() {
                    match command {
                        CommandId::RemoveAccents => d.buffer.remove_accents(),
                        CommandId::ReverseText => d.buffer.reverse_text(),
                        CommandId::TransposeWords => d.buffer.transpose_words(),
                        _ => d.buffer.transpose_characters(),
                    }
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::SelectInsideBrackets => {
                if let Some(d) = self.active_document_mut() {
                    let text: Vec<char> = d.buffer.text().chars().collect();
                    let sel = d.buffer.selection().range();
                    if let Some((open, close)) =
                        crate::matching::enclosing_brackets(&text, sel.start, sel.end)
                    {
                        // What is inside the pair, then the pair itself, then
                        // the inside of the next pair out.
                        let (anchor, head) = if sel.start == open && sel.end == close + 1 {
                            match crate::matching::enclosing_brackets(&text, open, close + 1) {
                                Some((o, c)) => (o + 1, c),
                                None => (open, close + 1),
                            }
                        } else if sel.start == open + 1 && sel.end == close {
                            (open, close + 1)
                        } else {
                            (open + 1, close)
                        };
                        d.buffer.select(anchor, head);
                        d.view.scroll_to_caret = true;
                    }
                }
            }
            CommandId::TrimFinalNewlines => {
                if let Some(d) = self.active_document_mut() {
                    d.buffer.trim_final_newlines();
                    d.view.scroll_to_caret = true;
                }
            }
            CommandId::RemoveBlankLines => {
                let t = self.strings();
                if let Some(d) = self.active_document_mut() {
                    let before = d.buffer.rope().len_lines();
                    d.buffer.remove_blank_lines();
                    let removed = before - d.buffer.rope().len_lines();
                    d.view.scroll_to_caret = true;
                    let text = if removed == 0 {
                        t.blank_none.to_owned()
                    } else {
                        fill(t.blank_removed, &[&removed])
                    };
                    self.say(Level::Info, text);
                }
            }
            CommandId::TrimTrailingWhitespace => {
                if let Some(d) = self.active_document_mut() {
                    let n = d.buffer.trim_trailing_whitespace();
                    let text = fill(self.strings().trimmed_lines, &[&n]);
                    self.say(Level::Info, text);
                }
            }
            CommandId::Fold | CommandId::Unfold | CommandId::FoldAll | CommandId::UnfoldAll => {
                self.fold_command(command)
            }
            CommandId::FoldLevel1
            | CommandId::FoldLevel2
            | CommandId::FoldLevel3
            | CommandId::FoldLevel4
            | CommandId::FoldLevel5
            | CommandId::FoldLevel6
            | CommandId::FoldLevel7 => self.fold_command(command),
            CommandId::SplitEditor => self.split_editor(false),
            CommandId::SplitEditorDown => self.split_editor(true),
            CommandId::ToggleSplitOrientation => self.turn_split(),
            CommandId::FocusLeftSide => self.choose_side(0),
            CommandId::FocusRightSide => self.choose_side(1),
            CommandId::GoBack => self.navigate(true),
            CommandId::GoForward => self.navigate(false),
            CommandId::GoLastEdit => self.go_last_edit(),
            CommandId::GoToFile => self.open_palette(crate::palette::Mode::Files),
            CommandId::GoToLine => {
                if self.active.is_some() {
                    self.open_palette(crate::palette::Mode::Line);
                }
            }
            CommandId::FindInProject => self.open_project_search(),
            CommandId::ReplaceInProject => {
                self.open_project_search();
                self.search.replacing = true;
            }
            CommandId::ToggleAutoSave => self.toggle_auto_save(),
            CommandId::RevertFile => self.revert_document(),
            CommandId::GoToSymbol => self.lsp_symbols(),
            CommandId::CommandPalette => self.open_palette(crate::palette::Mode::Commands),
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
            CommandId::EditorZoomIn => self.editor_zoom(1.0),
            CommandId::EditorZoomOut => self.editor_zoom(-1.0),
            CommandId::EditorZoomReset => self.editor_zoom(0.0),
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
                // The keyboard goes there, on the file being edited.
                if self.tree.is_some()
                    && let Some(ctx) = self.repaint.get().cloned()
                {
                    let here = self.active_document().and_then(|d| d.path.clone());
                    self.focus_explorer(&ctx, here.or(self.explorer_keys.cursor.clone()));
                }
            }
            CommandId::AskAssistant => self.ask_assistant(),
            CommandId::EditWithAssistant => self.edit_with_assistant(),
            CommandId::FixWithAssistant => self.fix_with_assistant(),
            CommandId::AskAgent => {
                self.assistant.agent = true;
                self.ask_assistant();
            }
            CommandId::ToggleInlineSuggestions => self.toggle_inline(),
            CommandId::SuggestCode => self.suggest_now(),
            CommandId::StartDebugging
            | CommandId::StopDebugging
            | CommandId::RestartDebugging
            | CommandId::PauseDebugging
            | CommandId::StepOver
            | CommandId::StepInto
            | CommandId::StepOut
            | CommandId::ToggleBreakpoint
            | CommandId::RemoveAllBreakpoints
            | CommandId::ShowDebugger => self.debug_command(command),
            CommandId::ShowOutline => {
                self.right = RightView::Outline;
                if !self.settings.layout.right_sidebar {
                    self.change_settings(|s| s.layout.right_sidebar = true);
                }
            }
            CommandId::RefreshExplorer => self.refresh_explorer(),
            CommandId::ToggleFocus => self.focus = !self.focus,
            CommandId::MarkdownPreview => {
                let markdown = self
                    .active_document()
                    .is_some_and(|d| d.language == vyron_core::Language::Markdown);
                if self.preview.open || markdown {
                    self.preview.open = !self.preview.open;
                } else {
                    let t = self.strings();
                    self.say(Level::Info, t.preview_markdown_only.to_owned());
                }
            }
            CommandId::LivePreview => self.live_preview(),
            CommandId::StopLivePreview => self.live_stop(),
            CommandId::TakeBreak => self.start_break(),
            CommandId::About => self.about = true,
            CommandId::ShowGuide => {
                self.guide = match self.guide.take() {
                    // F1 again closes it.
                    Some(_) => None,
                    None => Some(Default::default()),
                }
            }
            CommandId::ReportBug => self.show_bug_report(),
            CommandId::CheckForUpdates => self.check_for_updates(),
            CommandId::ShowShortcuts => {
                self.guide = Some(crate::guide::GuideState {
                    topic: crate::guide::ALL,
                    focus: true,
                    ..Default::default()
                })
            }
        }
    }

    // ── Comfort ─────────────────────────────────────────────────────────

    /// Starts a break now.
    pub fn start_break(&mut self) {
        let minutes = f64::from(self.settings.comfort.break_length.max(1));
        self.comfort.pause_until = Some(self.now + minutes * 60.0);
        self.comfort.ask = false;
        self.comfort.eye_until = None;
    }

    /// Asks again for a break in 10 minutes.
    pub fn snooze_break(&mut self) {
        self.comfort.ask = false;
        self.comfort.snooze = self.now + 600.0;
    }

    /// Ends the break: a new stretch of work starts.
    pub fn end_break(&mut self) {
        self.comfort.pause_until = None;
        self.comfort.since = Some(self.now);
        self.comfort.eyes = self.now;
        self.comfort.snooze = 0.0;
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
        let c = &mut self.comfort;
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
        let settings = self.settings.comfort.clone();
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
        self.frame_cpu = seconds;
    }

    /// Counts the frame before (`layout.frame_times`), and writes each
    /// second that had frames in the log.
    fn count_frame(&mut self, ctx: &egui::Context) {
        let Some(cpu) = self.frame_cpu.take() else {
            return;
        };
        if !self.settings.layout.frame_times {
            self.frames = crate::frames::FrameTimes::default();
            return;
        }
        let now = ctx.input(|i| i.time);
        if let Some(s) = self.frames.note(now, cpu) {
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
        self.count_frame(&ctx);
        self.poll();
        self.updates_poll();
        self.nvim_poll();
        self.poll_tool(|w| &mut w.timeline);
        self.poll_tool(|w| &mut w.guardian);
        self.poll_tool(|w| &mut w.radar);
        self.poll_tool(|w| &mut w.hotspots);
        self.health_poll();
        self.poll_tool(|w| &mut w.project_graph);
        self.memory_poll();
        self.poll_tool(|w| &mut w.pipeline);
        self.terminal_poll(&ctx);
        self.lsp_tick(&ctx);
        self.notebook_tick(&ctx);
        self.live_tick(&ctx);
        self.apply_look(&ctx);
        self.handle_window(&ctx);
        self.macro_tick(&ctx);
        self.explorer_keys(&ctx);
        self.handle_shortcuts(&ctx);
        self.comfort_tick(&ctx);
        let focused = ctx.input(|i| i.focused);
        self.git_tick(focused);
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
            self.clipboard.push(&text);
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
        self.auto_save(&ctx);
        self.keep_unsaved_tick(&ctx);
        self.check_disk(&ctx);
        self.lsp_format_timeouts(&ctx);
        self.json_poll();
        self.markdown_links_poll();
        self.outline_tick(&ctx);
        self.inlay_tick(&ctx);
        self.lens_tick(&ctx);
        self.symbol_marks_tick(&ctx);
        self.semantic_tick(&ctx);
        if let Some(url) = self.open_url.take() {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        self.track_navigation();
        self.update_title(&ctx);
        if self.closing && !self.close_sent {
            self.close_sent = true;
            if self.paths.is_some() {
                self.remember_session();
            }
            // After an update: the new program, which reopens the session.
            if let Some(program) = self.updates.restart.take()
                && let Err(e) = std::process::Command::new(&program).spawn()
            {
                tracing::warn!(target: "updates", "{}: {e}", program.display());
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn apply_look(&mut self, ctx: &egui::Context) {
        self.nvim_fonts(&ctx.clone(), !self.fonts_set);
        self.fonts_set = true;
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
            if self.nvim_quit_first() {
                // As in Neovide: Neovim asks about its unsaved buffers first.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if self.dirty_count() > 0 && !self.keep_unsaved() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm = Some(Confirm::Quit);
            } else {
                if self.dirty_count() == 0 {
                    self.forget_unsaved();
                }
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
        if let Some(step) = self.macros.next_step() {
            ctx.input_mut(|i| i.events.extend(step));
            ctx.request_repaint();
            return;
        }
        if !self.macros.is_recording() {
            return;
        }
        let editor = self
            .active_document()
            .map(|d| crate::editor::id(d.id, self.pane));
        if editor.is_none() || ctx.memory(|m| m.focused()) != editor {
            return;
        }
        let skip: Vec<egui::KeyboardShortcut> = self
            .keymap
            .bindings()
            .iter()
            .filter(|(c, _)| matches!(c, CommandId::ToggleMacroRecording | CommandId::PlayMacro))
            .map(|(_, s)| *s)
            .collect();
        let events = ctx.input(|i| i.events.clone());
        self.macros.record(&events, &skip);
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            return;
        }
        let editor = self
            .active_document()
            .map(|d| crate::editor::id(d.id, self.pane));
        let focused = ctx.memory(|m| m.focused());
        let text_field_focused = focused.is_some() && focused != editor;
        let in_terminal = focused == Some(crate::terminal::focus_id());
        let in_nvim = self.nvim.view.is_some() && focused == Some(crate::nvim_view::screen_id());
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let bindings = self.keymap.bindings().to_vec();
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
            if in_terminal && !(mac && shortcut.modifiers.mac_cmd) && !window_command(command) {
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
                || self.ai_edit.is_some()
                || self.playground.open
                || self.database.open)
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
        // The side buttons of the mouse.
        let (back, forward) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Extra1),
                i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        if back {
            self.queue.push(CommandId::GoBack);
        }
        if forward {
            self.queue.push(CommandId::GoForward);
        }
        if self.palette.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.palette = None;
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let mut parts = Vec::new();
        if let Some(view) = &self.nvim.view {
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
            | CommandId::RunTask
            | CommandId::RunBuildTask
            | CommandId::RunTestTask
            | CommandId::RerunLastTask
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
            | CommandId::SaveAll
            | CommandId::Quit
    )
}

/// A shortcut matched by the place of its key rather than by its letter.
/// The keys of a shortcut that can be found by their place on the keyboard.
fn by_place(key: egui::Key) -> bool {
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
