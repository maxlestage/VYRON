//! Every setting of VYRON, and the files they are read from.

use crate::by_hand;
use crate::theme::ThemeKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use vyron_core::paths::readable;
use vyron_core::safe_file::{self, Held, How};
use vyron_core::{CommandId, Locale, Shortcut};

/// The folder of the copies of the agent, under a name nobody else uses: the
/// searches skip it by its name, `copies::FOLDER` of `vyron-filesystem`.
const COPIES: &str = "vyron-agent-copies";

/// Where VYRON keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The settings of the user: `config.toml`.
    pub settings: PathBuf,
    /// The themes of the user: one `.toml` file per theme.
    pub themes: PathBuf,
    /// What VYRON remembers between two launches: `state.toml`.
    pub state: PathBuf,
    /// The log files.
    pub logs: PathBuf,
    /// The keys of the providers of the assistant: `keys.toml`.
    pub keys: PathBuf,
    /// The extensions installed, one folder each.
    pub extensions: PathBuf,
    /// The local history of the files saved, for the Code Timeline.
    pub history: PathBuf,
    /// The copies of the online projects. They stay on this computer: they
    /// do not follow the person to another one, as the other data can.
    pub online: PathBuf,
    /// The copies of the folders of other computers, opened by `ssh`. They
    /// stay on this computer too.
    pub remote: PathBuf,
    /// The copies of the projects external agents work in, there only while
    /// they do. They stay on this computer too.
    pub agent_copies: PathBuf,
    /// The external agents installed from the public list. They are programs
    /// for this computer.
    pub agents: PathBuf,
    /// The copies of the files the agent changes or deletes, to find them
    /// again. They stay on this computer too.
    pub copies: PathBuf,
    /// The conversations with the assistant, one for each project. They stay
    /// on this computer too.
    pub conversations: PathBuf,
    /// The journal of what the AI did, and of what the person answered. It
    /// stays on this computer too.
    pub ai_journal: PathBuf,
}

impl Paths {
    /// The usual folders of the system: `~/.config/vyron` on Linux,
    /// `~/Library/Application Support/dev.vyron.VYRON` on macOS,
    /// `%APPDATA%\vyron\VYRON` on Windows.
    pub fn system() -> Option<Paths> {
        let dirs = directories::ProjectDirs::from("dev", "vyron", "VYRON")?;
        Some(Paths {
            online: dirs.data_local_dir().join("online"),
            remote: dirs.data_local_dir().join("remote"),
            agent_copies: dirs.data_local_dir().join("agent-copies"),
            agents: dirs.data_local_dir().join("agents"),
            copies: dirs.data_local_dir().join(COPIES),
            conversations: dirs.data_local_dir().join("conversations"),
            ai_journal: dirs.data_local_dir().join("ai-journal"),
            ..Paths::under(dirs.config_dir(), dirs.data_dir())
        })
    }

    /// The files of VYRON under two folders (also used by the tests).
    pub fn under(config: &Path, data: &Path) -> Paths {
        Paths {
            settings: config.join("config.toml"),
            themes: config.join("themes"),
            state: data.join("state.toml"),
            logs: data.join("logs"),
            keys: config.join("keys.toml"),
            extensions: data.join("extensions"),
            history: data.join("history"),
            online: data.join("online"),
            remote: data.join("remote"),
            agent_copies: data.join("agent-copies"),
            agents: data.join("agents"),
            copies: data.join(COPIES),
            conversations: data.join("conversations"),
            ai_journal: data.join("ai-journal"),
        }
    }
}

/// How VYRON looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// The theme in use.
    pub theme: String,
    /// Whether the interface is dark or light as the system is, with the two
    /// themes below; where the system does not say, `theme` stays.
    pub follow_system: bool,
    /// The theme to switch to for a dark interface.
    pub dark_theme: String,
    /// The theme to switch to for a light interface.
    pub light_theme: String,
    /// The language of the interface; that of the system when absent.
    pub locale: Option<Locale>,
    /// The size of the whole interface: 1.0 is normal.
    pub ui_scale: f32,
    /// The size of the text of the editor, in points.
    pub editor_font_size: f32,
    /// The font of the editor and the terminal, by the name of its family
    /// as installed (`Fira Code`, `Cascadia Code`); empty: JetBrains Mono,
    /// which comes with VYRON.
    pub editor_font: String,
    /// What moves goes to its place at once: the caret, the panels, the
    /// scrolling, the cursor of Neovim.
    pub reduce_motion: bool,
}

impl Appearance {
    /// The name of the theme in use, for what the system says of its look.
    pub fn theme_for(&self, system: Option<ThemeKind>) -> &str {
        match system.filter(|_| self.follow_system) {
            Some(ThemeKind::Dark) => &self.dark_theme,
            Some(ThemeKind::Light) => &self.light_theme,
            None => &self.theme,
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            theme: "VYRON Dark".into(),
            follow_system: false,
            dark_theme: "VYRON Dark".into(),
            light_theme: "VYRON Light".into(),
            locale: None,
            ui_scale: 1.0,
            editor_font_size: 14.0,
            editor_font: String::new(),
            reduce_motion: false,
        }
    }
}

/// How the editor behaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    /// The width of a tab stop.
    pub tab_size: usize,
    /// Spaces instead of tab characters.
    pub insert_spaces: bool,
    /// Each file opened keeps its own indentation (tabs or spaces, how
    /// many), read from its lines, instead of the two settings above.
    pub detect_indentation: bool,
    /// Line numbers in the gutter.
    pub line_numbers: bool,
    /// The numbers count the lines from the caret's (its own keeps its
    /// number): how many to go up or down.
    pub relative_line_numbers: bool,
    /// The height of a line, times the size of the text (1.0 to 2.5): more
    /// air between the lines.
    pub line_height: f32,
    /// How many lines stay visible above and below the caret when it moves
    /// with the keyboard (0 to 20): the text scrolls before the caret
    /// reaches the edge.
    pub cursor_surrounding_lines: usize,
    /// A background on the line of the caret.
    pub highlight_current_line: bool,
    /// Whether the caret blinks.
    pub cursor_blink: bool,
    /// The shape of the caret: a line, a block, a line under.
    pub cursor_style: CursorStyle,
    /// The bar of the writing tools above a Markdown file.
    pub markdown_toolbar: bool,
    /// The whole file in small, on the right, with its sections.
    pub minimap: bool,
    /// Vertical lines at each level of indentation.
    pub indent_guides: bool,
    /// Vertical lines down the editor at these columns (`80`, `100`), to
    /// see where a line grows too long. Empty: none.
    pub rulers: Vec<usize>,
    /// The caret glides to where it goes.
    pub smooth_caret: bool,
    /// A frame around the bracket at the caret and the one that matches it.
    pub match_brackets: bool,
    /// The other places of the word under the caret are lit.
    pub highlight_occurrences: bool,
    /// Brackets and quotes close by themselves.
    pub auto_close: bool,
    /// Lines pasted take the indentation of the place they go to.
    pub indent_on_paste: bool,
    /// An Emmet abbreviation before the caret becomes HTML or CSS on Tab.
    pub emmet: bool,
    /// A prefix then Tab writes its snippet (`fn`, `for`, `test`…), and Tab
    /// goes through its places to fill.
    pub snippets: bool,
    /// What the language server worked out, written in grey in the text:
    /// types, names of parameters.
    pub inlay_hints: bool,
    /// What the language server offers above a function, at the end of
    /// its line: run it, its references, its implementations.
    pub code_lens: bool,
    /// The language server colors the names by what they are: parameters,
    /// fields, types, functions, over the colors of the syntax.
    pub semantic_highlighting: bool,
    /// The lines longer than the editor is wide go on over several rows,
    /// cut after a space; nothing scrolls to the side.
    pub word_wrap: bool,
    /// Control+wheel (Command+wheel on a Mac) over the editor makes its
    /// text bigger or smaller.
    pub mouse_wheel_zoom: bool,
    /// The words of Markdown, text and LaTeX files are counted in the
    /// status bar.
    pub word_count: bool,
    /// The spaces and tabs are drawn, as dots and arrows, everywhere; they
    /// always are in the text selected.
    pub render_whitespace: bool,
    /// A square of each colour written in the code (`#1e90ff`, `rgb()`,
    /// `hsl()`), before it; a click on it picks another.
    pub color_swatches: bool,
    /// In HTML, XML and JSX, `>` writes the closing tag after the caret,
    /// and `</` finishes the tag left open; the name of a tag changed
    /// changes the name of its pair.
    pub close_tags: bool,
    /// The errors and warnings of the language server are written at the
    /// end of their line.
    pub inline_problems: bool,
    /// Without a language server to complete, the words of the open files
    /// are offered as one types.
    pub word_suggestions: bool,
    /// Who last changed the line of the caret, and when, is written at its
    /// end (from Git).
    pub inline_blame: bool,
    /// The margin tells the lines that the tests run and those they never
    /// do, once Test Radar measured them.
    pub tried_lines: bool,
    /// The first lines of the blocks the top of the view is in stay at the
    /// top, over the text.
    pub sticky_scroll: bool,
    /// Formats the document with its language server before saving it.
    pub format_on_save: bool,
    /// The words of prose spelled wrong are underlined: the text of
    /// Markdown and plain text files, the comments and sentences of code.
    pub spell_check: bool,
    /// The languages of the spell checker, by code: `fr`, `en`, `es`.
    /// Empty: the language of the interface, and English.
    pub spell_languages: Vec<String>,
    /// An obvious typing mistake (one letter away from a word) is fixed as
    /// the next space or punctuation is typed, in Markdown and plain text.
    pub autocorrect: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        EditorSettings {
            tab_size: 4,
            insert_spaces: true,
            detect_indentation: true,
            line_numbers: true,
            relative_line_numbers: false,
            line_height: 1.12,
            cursor_surrounding_lines: 3,
            highlight_current_line: true,
            cursor_blink: true,
            cursor_style: CursorStyle::Line,
            markdown_toolbar: true,
            minimap: true,
            indent_guides: true,
            rulers: Vec::new(),
            smooth_caret: true,
            match_brackets: true,
            highlight_occurrences: true,
            auto_close: true,
            indent_on_paste: true,
            emmet: true,
            snippets: true,
            inlay_hints: true,
            code_lens: true,
            semantic_highlighting: true,
            word_wrap: false,
            mouse_wheel_zoom: true,
            word_count: true,
            render_whitespace: false,
            color_swatches: true,
            close_tags: true,
            inline_problems: true,
            word_suggestions: true,
            inline_blame: true,
            tried_lines: true,
            sticky_scroll: true,
            format_on_save: false,
            spell_check: true,
            spell_languages: Vec::new(),
            autocorrect: true,
        }
    }
}

/// The shape of the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    /// A thin line between two characters.
    #[default]
    Line,
    /// A block over the character after it.
    Block,
    /// A line under the character after it.
    Underline,
}

/// When files are saved without being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSave {
    /// Only when asked.
    #[default]
    Off,
    /// A moment after the last change (`auto_save_delay_ms`).
    AfterDelay,
    /// When another tab is shown, or the window is left.
    OnFocusChange,
}

/// How files are read, shown and written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileSettings {
    /// Names hidden from the explorer; `*` and `?` are wildcards.
    pub exclude: Vec<String>,
    /// Files opened read only: patterns of their path in the project, as in
    /// the search (`*.lock`, `generated/**`, `./dist`).
    pub read_only: Vec<String>,
    /// The largest file opened as text, in megabytes.
    pub large_file_mb: u64,
    /// Ends the file with a line break on save.
    pub insert_final_newline: bool,
    /// Removes the spaces at the end of lines on save.
    pub trim_trailing_whitespace: bool,
    /// Follows the `.editorconfig` files of the project: indentation, line
    /// endings, spaces at the end of lines, final line break.
    pub editorconfig: bool,
    /// Opens again, at launch, the folder and the files left open.
    pub restore_session: bool,
    /// Quitting keeps the changes not saved, of new documents too, and
    /// gives them back at the next launch, without asking.
    pub hot_exit: bool,
    /// Saves the files without being asked.
    pub auto_save: AutoSave,
    /// How long after the last change, with `after_delay`, in milliseconds.
    pub auto_save_delay_ms: u64,
    /// Keeps a copy of each version saved, on this computer, for the Code
    /// Timeline.
    pub local_history: bool,
}

impl Default for FileSettings {
    fn default() -> Self {
        FileSettings {
            exclude: [
                ".git",
                "target",
                "node_modules",
                ".DS_Store",
                "__pycache__",
                "*.vyron-tmp",
            ]
            .map(String::from)
            .to_vec(),
            read_only: Vec::new(),
            large_file_mb: 64,
            insert_final_newline: false,
            trim_trailing_whitespace: false,
            editorconfig: true,
            restore_session: true,
            hot_exit: true,
            auto_save: AutoSave::Off,
            auto_save_delay_ms: 1000,
            local_history: true,
        }
    }
}

/// Which parts of the window are shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutSettings {
    /// The left sidebar: explorer, search, Git, extensions, projects.
    pub left_sidebar: bool,
    /// The right sidebar: AI, documentation, inspector, tools.
    pub right_sidebar: bool,
    /// The bottom panel: terminal, problems, debug, output.
    pub bottom_panel: bool,
    /// The security tools in the menus and the palette: Security Lab,
    /// Security Scanner, Web Security Check, Decoder, secret history,
    /// threat model.
    pub security_tools: bool,
    /// The time of the frames: in the status bar, and each second with
    /// frames in the log (to measure, not for every day).
    pub frame_times: bool,
}

impl Default for LayoutSettings {
    fn default() -> Self {
        LayoutSettings {
            left_sidebar: true,
            right_sidebar: false,
            bottom_panel: false,
            security_tools: true,
            frame_times: false,
        }
    }
}

/// Comfort over long hours in front of the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComfortSettings {
    /// Minutes of work before VYRON suggests a break; 0: never.
    pub break_every: u32,
    /// Minutes a break lasts.
    pub break_length: u32,
    /// Every 20 minutes, a quiet reminder to look far away for 20 seconds.
    pub eye_rest: bool,
    /// Calls the person back when a work ends, or when an agent waits for
    /// them, while they are in another window.
    pub call_back: bool,
}

impl Default for ComfortSettings {
    fn default() -> Self {
        ComfortSettings {
            break_every: 50,
            break_length: 5,
            eye_rest: true,
            call_back: true,
        }
    }
}

/// Neovim, if the user wants it: the editor of VYRON becomes a real Neovim,
/// with the configuration and the plugins of the user, the same as Neovide's.
/// Off unless asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NeovimSettings {
    /// Edits with Neovim instead of the editor of VYRON.
    pub enabled: bool,
    /// The `nvim` program; empty: `$NEOVIM_BIN`, the `neovim-bin` of
    /// Neovide's `config.toml`, then `nvim` from the `PATH`.
    pub path: String,
    /// Arguments added after `--embed`, such as `--clean`.
    pub args: Vec<String>,
    /// Also sets `g:neovide`, so that configurations written for Neovide
    /// apply their Neovide settings (`guifont`, `neovide_scale_factor`…).
    pub neovide_compatible: bool,
    /// `$NVIM_APPNAME`: another configuration, in `~/.config/<name>`.
    pub appname: String,
    /// A Neovim already running with `--listen`, as `neovide --server`: a
    /// socket path or `host:port`. Empty: VYRON starts its own.
    pub server: String,
    /// Runs Neovim inside WSL, as `neovide --wsl` (Windows).
    pub wsl: bool,
}

impl Default for NeovimSettings {
    fn default() -> Self {
        NeovimSettings {
            enabled: false,
            path: String::new(),
            args: Vec::new(),
            neovide_compatible: true,
            appname: String::new(),
            server: String::new(),
            wsl: false,
        }
    }
}

/// The assistant: which model it talks to, and where.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    /// The provider, by its name in the catalog of VYRON: `pollinations`
    /// (free, without a key) by default, `ollama`, `groq`, `openrouter`…,
    /// or `custom` for any server that speaks the protocol of OpenAI.
    pub provider: String,
    /// How much the model thinks before it answers: `low`, `medium`,
    /// `high`, `extra` or `max`.
    pub level: String,
    /// The model chosen at each provider; none: the first it offers.
    pub models: BTreeMap<String, String>,
    /// Addresses that replace the usual ones, by provider: Ollama on
    /// another machine, the server of `custom`. The keys are never written
    /// here: each provider's is read from its environment variable.
    pub addresses: BTreeMap<String, String>,
    /// A moment after the last key, the model proposes what may follow the
    /// caret, in grey. Off by default: the text around the caret goes to
    /// the provider.
    pub inline: bool,
    /// The model of embeddings, for the search by meaning of the person
    /// and of the agent (`embeddinggemma` with Ollama,
    /// `text-embedding-3-small`…). Empty, by default: no search by meaning,
    /// since the code of the project then goes to its provider.
    pub embeddings: String,
    /// The provider of that model, when it is not that of the assistant:
    /// the code can stay on this computer while the assistant does not.
    pub embeddings_provider: String,
    /// The agent proposes its changes, and the person accepts or refuses
    /// each piece before anything is written; no command runs then. Off by
    /// default: the agent writes, and every change can be undone.
    pub agent_review: bool,
    /// The agent only reads and advises: it changes nothing, and runs
    /// nothing. It comes before `agent_review`, that is then true as well: a
    /// VYRON that does not know this one still writes nothing.
    pub agent_advice: bool,
    /// A mission that acts works in a copy of the project, and the person
    /// accepts or refuses its changes at the end. Off by default: a copy has
    /// neither what Git ignores nor the packages installed.
    pub agent_copy: bool,
    /// A mission that acts goes on alone: in a copy, whatever `agent_copy` says,
    /// and its commands start without a question behind the wall of the system.
    /// Where there is no wall, each is asked about.
    pub agent_alone: bool,
    /// The agent of the panel: empty, that of VYRON; otherwise the name of
    /// one of `external`.
    pub agent: String,
    /// What a mission of the agent may spend before it asks to go on.
    pub mission: MissionSettings,
    /// The conversation of each project is found again at the next launch;
    /// off, it is not kept, and what was is erased when the project opens.
    pub keep_conversations: bool,
    /// The agents that are programs of their own, added by the person. Never
    /// by a project: it would choose which programs run.
    pub external: Vec<ExternalAgent>,
    /// The servers of tools (MCP) that the agents may use, added by the
    /// person. Never by a project, for the same reason.
    pub servers: Vec<ToolServer>,
}

/// What a mission of the agent may spend before VYRON stops it and asks. In
/// each, 0 is no limit, but for the steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MissionSettings {
    /// The replies of the model; 0: as many as its level of thinking gives.
    pub steps: u32,
    /// The minutes at work: the time you take to answer is not counted.
    pub minutes: u32,
    /// The tokens sent and received, in thousands.
    pub thousand_tokens: u32,
    /// The files changed, made or deleted by its tools.
    pub files: u32,
    /// The commands and the tests run.
    pub commands: u32,
    /// How many agents work at once: one more waits for its turn.
    pub agents: u32,
}

impl MissionSettings {
    /// The most steps: a mission without an end is never wanted.
    pub const MOST_STEPS: u32 = 1000;
    /// The most minutes: a day.
    pub const MOST_MINUTES: u32 = 24 * 60;
    /// The most agents at once.
    pub const MOST_AGENTS: u32 = 8;
}

impl Default for MissionSettings {
    fn default() -> Self {
        MissionSettings {
            steps: 0,
            minutes: 30,
            thousand_tokens: 1000,
            files: 25,
            commands: 50,
            agents: 3,
        }
    }
}

/// An agent that is a program of its own, as the person described it. One
/// that is not complete is no problem of the file: it is told when it is
/// used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExternalAgent {
    /// Its name, for the person: each one has its own.
    pub name: String,
    /// Its program, by its full path.
    pub program: String,
    /// The arguments of its program.
    pub args: Vec<String>,
    /// The names of the variables it gets though they hold a secret: its own
    /// key, for example. Never their values, which would be readable here.
    pub keep: Vec<String>,
    /// The modes in which it asks before it acts, by their ids for the
    /// agent, the best one first.
    pub asks: Vec<String>,
    /// What VYRON understands of the project is lent to it: tools that only
    /// read. Written only when it is not: a file gets no line of its own for
    /// it.
    #[serde(skip_serializing_if = "is_on")]
    pub lends: bool,
}

/// A server of tools (MCP), a program of this computer as the person described
/// it: the agent of VYRON starts it with a mission that may act. As for an
/// agent, one that is not complete is told when it is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolServer {
    /// Its name, for the person and for the model: each one has its own.
    pub name: String,
    /// Its program, by its full path.
    pub program: String,
    /// The arguments of its program.
    pub args: Vec<String>,
    /// The names of the variables it gets though they hold a secret. Never
    /// their values, which would be readable here.
    pub keep: Vec<String>,
    /// The agents may use it. Written only when they may not.
    #[serde(skip_serializing_if = "is_on")]
    pub on: bool,
    /// It is given to the external agents too, which start it themselves.
    /// Written only when it is.
    #[serde(skip_serializing_if = "is_off")]
    pub external: bool,
}

impl Default for ToolServer {
    fn default() -> Self {
        ToolServer {
            name: String::new(),
            program: String::new(),
            args: Vec::new(),
            keep: Vec::new(),
            on: true,
            external: false,
        }
    }
}

/// Whether a choice that is on by default is.
fn is_on(choice: &bool) -> bool {
    *choice
}

/// Whether a choice that is off by default is.
fn is_off(choice: &bool) -> bool {
    !*choice
}

impl Default for ExternalAgent {
    fn default() -> Self {
        ExternalAgent {
            name: String::new(),
            program: String::new(),
            args: Vec::new(),
            keep: Vec::new(),
            asks: Vec::new(),
            lends: true,
        }
    }
}

impl ExternalAgent {
    /// The mark of what the person agrees to when they start it: the program
    /// `found`, its arguments and its variables. Another mark is another
    /// agreement to ask. The modes are not in it: they only make it ask more.
    /// What VYRON lends it is, at the end: see [`LENT`]. `given` are the
    /// servers of tools it gets, which it starts too.
    ///
    /// It is the full path of the program found, links not followed: a name
    /// alone can lead elsewhere one day, and a program updated behind the
    /// same link is still the one agreed to. It is no wall against somebody
    /// who can write the files of the person.
    pub fn mark(&self, found: &Path, given: &[ToolServer]) -> String {
        // FNV-1a, 64 bits: stable from one version of Rust to the next.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut take = |bytes: &[u8]| {
            for b in bytes {
                hash ^= u64::from(*b);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        // Each with its length, and each list with its own: a word moved
        // from one to the next is another agreement.
        let number = |n: usize| (n as u64).to_le_bytes();
        let mut part = |bytes: &[u8]| {
            take(&number(bytes.len()));
            take(bytes);
        };
        part(found.as_os_str().as_encoded_bytes());
        part(&number(self.args.len()));
        self.args.iter().for_each(|arg| part(arg.as_bytes()));
        let keep: BTreeSet<&String> = self.keep.iter().collect();
        keep.iter().for_each(|name| part(name.as_bytes()));
        for server in given {
            part(server.name.as_bytes());
            part(server.program.as_bytes());
            for list in [&server.args, &server.keep] {
                part(&number(list.len()));
                list.iter().for_each(|text| part(text.as_bytes()));
            }
        }
        let lent = if self.lends { LENT } else { "" };
        format!("{hash:016x}{lent}")
    }
}

/// The end of the [mark](ExternalAgent::mark) of an agent that VYRON lends
/// what it understands of the project: the history is not in its copy, so who
/// agreed without it is asked again. Who agreed with it agreed without.
pub(crate) const LENT: &str = "+lent";

/// The levels of thinking of the assistant.
pub const AI_LEVELS: [&str; 5] = ["low", "medium", "high", "extra", "max"];

impl Default for AiSettings {
    fn default() -> Self {
        AiSettings {
            provider: "pollinations".into(),
            level: "medium".into(),
            models: BTreeMap::new(),
            addresses: BTreeMap::new(),
            inline: false,
            embeddings: String::new(),
            embeddings_provider: String::new(),
            keep_conversations: true,
            agent_review: false,
            agent_advice: false,
            agent_copy: false,
            agent_alone: false,
            agent: String::new(),
            mission: MissionSettings::default(),
            external: Vec::new(),
            servers: Vec::new(),
        }
    }
}

impl AiSettings {
    /// The model chosen at the provider; empty: the first it offers.
    pub fn model(&self) -> &str {
        self.models.get(&self.provider).map_or("", |m| m.trim())
    }

    /// The address given for the provider; empty: its usual one.
    pub fn address(&self) -> &str {
        self.addresses.get(&self.provider).map_or("", |a| a.trim())
    }

    /// The external agent chosen for the panel; none for that of VYRON. A
    /// name no agent has means that of VYRON too.
    pub fn external_agent(&self) -> Option<&ExternalAgent> {
        if self.agent.is_empty() {
            return None;
        }
        self.external.iter().find(|agent| agent.name == self.agent)
    }

    /// Keeps an external agent, in the place of the one that had the name
    /// `old`. A new one is chosen for the panel; one renamed stays chosen if
    /// it was.
    pub fn put_agent(&mut self, old: Option<&str>, agent: ExternalAgent) {
        let place = old.and_then(|old| self.external.iter().position(|a| a.name == old));
        if place.is_none() || old == Some(self.agent.as_str()) {
            self.agent.clone_from(&agent.name);
        }
        match place {
            Some(place) => self.external[place] = agent,
            None => self.external.push(agent),
        }
    }

    /// Takes an external agent away: that of VYRON is chosen if it was.
    pub fn remove_agent(&mut self, name: &str) {
        if let Some(place) = self.external.iter().position(|a| a.name == name) {
            self.external.remove(place);
        }
        if self.external_agent().is_none() {
            self.agent.clear();
        }
    }

    /// The servers of tools the external agents get.
    pub fn given_servers(&self) -> Vec<ToolServer> {
        let given = self.servers.iter().filter(|s| s.on && s.external);
        let whole = given.filter(|s| !s.name.is_empty() && !s.program.is_empty());
        whole.cloned().collect()
    }

    /// Keeps a server of tools, in the place of the one that had the name
    /// `old`.
    pub fn put_server(&mut self, old: Option<&str>, server: ToolServer) {
        let place = old.and_then(|old| self.servers.iter().position(|s| s.name == old));
        match place {
            Some(place) => self.servers[place] = server,
            None => self.servers.push(server),
        }
    }

    /// Takes a server of tools away.
    pub fn remove_server(&mut self, name: &str) {
        if let Some(place) = self.servers.iter().position(|s| s.name == name) {
            self.servers.remove(place);
        }
    }
}

/// Files shown under others in the explorer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileNesting {
    /// Whether files are nested.
    pub enabled: bool,
    /// Whether nested files are shown at first.
    pub expand: bool,
    /// The parent (one `*` at most) → its children, separated by commas, with
    /// `${capture}`, `${basename}`, `${extname}`, `${dirname}` and `*`.
    /// A layer that writes this table replaces it whole.
    pub patterns: BTreeMap<String, String>,
}

impl Default for FileNesting {
    fn default() -> Self {
        let patterns = [
            (
                "*.ts",
                "${capture}.js, ${capture}.d.ts, ${capture}.js.map, ${capture}.test.ts, ${capture}.spec.ts",
            ),
            (
                "*.tsx",
                "${capture}.js, ${capture}.test.tsx, ${capture}.spec.tsx, ${capture}.module.css",
            ),
            (
                "*.js",
                "${capture}.js.map, ${capture}.min.js, ${capture}.d.ts, ${capture}.test.js",
            ),
            ("*.jsx", "${capture}.js, ${capture}.test.jsx"),
            ("*.css", "${capture}.css.map, ${capture}.min.css"),
            ("*.scss", "${capture}.css, ${capture}.css.map"),
            (
                "package.json",
                "package-lock.json, yarn.lock, pnpm-lock.yaml, pnpm-workspace.yaml, bun.lock, bun.lockb, .npmrc, .nvmrc",
            ),
            (
                "Cargo.toml",
                "Cargo.lock, rust-toolchain.toml, rust-toolchain, rustfmt.toml, .rustfmt.toml, clippy.toml, deny.toml",
            ),
            (
                "pyproject.toml",
                "poetry.lock, uv.lock, Pipfile.lock, requirements*.txt, setup.cfg, setup.py, .python-version",
            ),
            ("go.mod", "go.sum, go.work, go.work.sum"),
            ("Gemfile", "Gemfile.lock"),
            ("composer.json", "composer.lock"),
            (
                "Dockerfile",
                "*.dockerfile, .dockerignore, docker-compose.*, compose.*",
            ),
            (".gitignore", ".gitattributes, .gitmodules, .mailmap"),
            (
                "README.md",
                "README.*, README-*, CHANGELOG*, LICENSE*, CONTRIBUTING*, CODE_OF_CONDUCT*, SECURITY*, AUTHORS*",
            ),
            (".env", ".env.*, *.env"),
            ("*.c", "${capture}.h"),
            ("*.cpp", "${capture}.hpp, ${capture}.h, ${capture}.hxx"),
            ("*.go", "${capture}_test.go"),
            ("*.rs", "${capture}.snap, ${capture}.pending-snap"),
        ];
        FileNesting {
            enabled: true,
            expand: false,
            patterns: patterns
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        }
    }
}

/// The explorer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExplorerSettings {
    /// Files shown under others.
    pub file_nesting: FileNesting,
    /// One click opens a file in a preview tab, in italics, that the next
    /// file takes over until it is edited or double-clicked.
    pub preview_tabs: bool,
    /// The most tabs open at once (0: no limit): past it, the tab used the
    /// longest ago, unpinned and without changes, closes, ready to come
    /// back like any closed tab.
    pub tab_limit: usize,
    /// A folder that holds a single folder is shown on one row with it:
    /// `src/main/java`, opened and closed as one.
    pub compact_folders: bool,
}

impl Default for ExplorerSettings {
    fn default() -> Self {
        ExplorerSettings {
            file_nesting: FileNesting::default(),
            preview_tabs: true,
            tab_limit: 0,
            compact_folders: true,
        }
    }
}

/// Whether a program of the terminal may write to the clipboard (the
/// OSC 52 sequence): it could replace what was copied without a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardWrite {
    /// Asked each time, with what it would copy.
    #[default]
    Ask,
    /// Always, without asking.
    Always,
    /// Never.
    Never,
}

/// The terminal.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    /// The shell of new terminals, a program or its full path (`zsh`,
    /// `/usr/bin/fish`, `pwsh.exe`); empty: the shell of the system.
    pub shell: String,
    /// The arguments it is started with, such as `-l`.
    pub args: Vec<String>,
    /// Whether its programs may write to the clipboard.
    pub clipboard_write: ClipboardWrite,
    /// The colors it takes: the name of a palette
    /// ([`TerminalTheme`](crate::TerminalTheme)) or of a theme of VYRON;
    /// empty, or a name nobody bears any more: those of VYRON.
    pub theme: String,
}

/// Which versions VYRON updates itself to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    /// The stable versions.
    #[default]
    Stable,
    /// The previews too (`0.3.0-beta.1`): new things sooner, less tried.
    Preview,
}

/// The extensions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtensionSettings {
    /// The catalogs added beside that of VYRON: the addresses of their
    /// indexes. Never those of a project: they are read without being asked.
    pub catalogs: Vec<String>,
}

/// The updates of VYRON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Whether VYRON asks GitHub for a newer version, when it starts and
    /// then once a day. Nothing is downloaded or installed without a click.
    pub check: bool,
    /// Which versions are offered.
    pub channel: UpdateChannel,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            check: true,
            channel: UpdateChannel::Stable,
        }
    }
}

/// A command the person made, in the palette with the others: steps done one
/// after the other. They are lines of text, so that one this VYRON does not
/// know, which a newer one wrote, stays as it is: see [`vyron_core::steps`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnCommand {
    /// Its name, in the palette: each one has its own.
    pub name: String,
    /// Its shortcut; empty, it has none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub keys: String,
    /// What it does, in order.
    pub steps: Vec<String>,
}

/// Every setting of VYRON.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How VYRON looks.
    pub appearance: Appearance,
    /// How the editor behaves.
    pub editor: EditorSettings,
    /// How files are read and written.
    pub files: FileSettings,
    /// Which parts of the window are shown.
    pub layout: LayoutSettings,
    /// The explorer.
    pub explorer: ExplorerSettings,
    /// Breaks and rest for the eyes.
    pub comfort: ComfortSettings,
    /// The terminal.
    pub terminal: TerminalSettings,
    /// The assistant.
    pub ai: AiSettings,
    /// Neovim as the editor, with the plugins shared with Neovide.
    pub neovim: NeovimSettings,
    /// The extensions.
    pub extensions: ExtensionSettings,
    /// The updates of VYRON.
    pub updates: UpdateSettings,
    /// Shortcuts that replace the default ones: `"file.save" = "Mod+S"`;
    /// an empty text removes the shortcut of the command.
    pub keybindings: BTreeMap<String, String>,
    /// The commands the person made. Never those of a project: they press
    /// keys and start programs.
    pub commands: Vec<OwnCommand>,
}

/// Settings read from their files, with the problems met on the way.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The settings to use.
    pub settings: Settings,
    /// What went wrong, in words, for the user.
    pub problems: Vec<String>,
    /// The commands given a shortcut that this VYRON does not have: one that
    /// has another name now, or that a newer VYRON has. Their shortcuts stay
    /// in the file.
    pub unknown_commands: Vec<String>,
    /// The files read, in order.
    pub sources: Vec<PathBuf>,
    /// The file of the user is empty, and their last settings, which are not
    /// the defaults, are used in its place: they may have wanted the
    /// defaults, and it is to be said.
    pub emptied: bool,
}

const HEADER: &str = "\
# The settings of VYRON.
#
# This file only holds what differs from the defaults: remove a line to get
# the default back. A project can change settings in its own
# .vyron/settings.toml.
# Shortcuts: `Mod` is Command on macOS, Control elsewhere. Example:
#   [keybindings]
#   \"file.save\" = \"Mod+S\"

";

/// Tables a layer replaces whole instead of merging.
pub(crate) const ATOMIC: [&str; 1] = ["patterns"];

/// What `mine` changes from `base`.
fn diff(mine: &toml::Table, base: &toml::Table) -> toml::Table {
    let mut out = toml::Table::new();
    for (key, value) in mine {
        match (value, base.get(key)) {
            (toml::Value::Table(m), Some(toml::Value::Table(b)))
                if !ATOMIC.contains(&key.as_str()) =>
            {
                let d = diff(m, b);
                if !d.is_empty() {
                    out.insert(key.clone(), toml::Value::Table(d));
                }
            }
            (value, Some(b)) if value == b => {}
            (value, _) => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    out
}

/// Writes every number with a fraction as short as it was set: the settings
/// hold `f32`, and `1.05` widened to `f64` would be written `1.0499999523162842`.
fn tidy_floats(table: &mut toml::Table) {
    fn tidy(value: &mut toml::Value) {
        match value {
            toml::Value::Float(f) => {
                if let Ok(short) = (*f as f32).to_string().parse::<f64>() {
                    *f = short;
                }
            }
            toml::Value::Table(t) => t.iter_mut().for_each(|(_, v)| tidy(v)),
            toml::Value::Array(a) => a.iter_mut().for_each(tidy),
            _ => {}
        }
    }
    table.iter_mut().for_each(|(_, v)| tidy(v));
}

/// Writes the values of `layer` over those of `base`, table by table.
fn merge(base: &mut toml::Table, layer: toml::Table) {
    for (key, value) in layer {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(b)), toml::Value::Table(l))
                if !ATOMIC.contains(&key.as_str()) =>
            {
                merge(b, l)
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// What the settings are with only `layer` over the defaults.
fn over_defaults(layer: toml::Table) -> Result<Settings, toml::de::Error> {
    let mut all = toml::Table::try_from(Settings::default()).unwrap_or_default();
    merge(&mut all, layer);
    all.try_into()
}

/// The text of a file that was read as a table: it is UTF-8.
fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Whether nothing was changed in the file VYRON makes for a first look: the
/// defaults, all in comments.
fn is_template(text: &str) -> bool {
    let lines = text.lines().filter(|l| !l.is_empty());
    let bare: Option<Vec<&str>> = lines.map(|l| l.strip_prefix("# ")).collect();
    bare.is_some_and(|lines| lines.join("\n").parse::<toml::Table>().is_ok())
}

/// Whether `text` gives the settings of `wanted`, and holds as it does what
/// this VYRON does not know.
fn means_the_same(text: &str, wanted: &toml::Table) -> bool {
    let read = |table: toml::Table| {
        let settings = over_defaults(table.clone()).ok()?;
        let known = toml::Table::try_from(settings.clone()).ok()?;
        Some((unknown(&table, &known), settings))
    };
    let there = text.parse::<toml::Table>().ok().and_then(read);
    there.is_some() && there == read(wanted.clone())
}

/// What `written` holds that `known`, all that this VYRON understands of it,
/// does not: what a newer one wrote.
fn unknown(written: &toml::Table, known: &toml::Table) -> toml::Table {
    let mut out = toml::Table::new();
    for (key, value) in written {
        match (value, known.get(key)) {
            (toml::Value::Table(w), Some(toml::Value::Table(k))) => {
                let rest = unknown(w, k);
                if !rest.is_empty() {
                    out.insert(key.clone(), rest.into());
                }
            }
            (_, Some(_)) => {}
            (value, None) => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    out
}

/// The lists of the settings whose items have a name, each with the table it
/// is in, if it is in one.
const LISTS: [(&str, &str); 3] = [("ai", "external"), ("ai", "servers"), ("", "commands")];

/// The external agents of the settings, the servers, or the commands of the
/// person, one table each.
fn listed(settings: &toml::Table, (table, list): (&str, &str)) -> Vec<toml::Table> {
    let list = match table {
        "" => settings.get(list),
        table => settings.get(table).and_then(|table| table.get(list)),
    };
    let list = list.and_then(toml::Value::as_array).into_iter().flatten();
    // One place for each, whatever it is: they are followed by their place.
    list.map(|agent| agent.as_table().cloned().unwrap_or_default())
        .collect()
}

/// Gives back to the agents of `out`, about to be written, or to the others,
/// what `written` holds of each that is not in `known`. Each is found by its
/// name, or by its place when it was renamed.
fn keep_of(list: (&str, &str), out: &mut toml::Table, written: &toml::Table, known: &toml::Table) {
    let (before, understood) = (listed(written, list), listed(known, list));
    let names = |agents: &[toml::Table]| -> Vec<Option<toml::Value>> {
        agents.iter().map(|a| a.get("name").cloned()).collect()
    };
    let (old, new) = (names(&understood), names(&listed(out, list)));
    let list = match list {
        ("", list) => out.get_mut(list),
        (table, list) => out.get_mut(table).and_then(|table| table.get_mut(list)),
    };
    let list = list.and_then(toml::Value::as_array_mut).into_iter();
    for (i, agent) in list.flatten().enumerate() {
        let same = |at: &usize| old.get(*at).is_some_and(|name| *name == new[i]);
        let renamed = || old.len() == new.len() && !new.contains(&old[i]);
        let at = Some(i)
            .filter(same)
            .or_else(|| (0..old.len()).find(same))
            .or_else(|| (!old.contains(&new[i]) && renamed()).then_some(i));
        if let (Some(at), Some(agent)) = (at, agent.as_table_mut()) {
            // What is written for this one is what it is now: `lends`, there
            // by hand as it is by default, is not in what was understood.
            let mut rest = unknown(&before[at], &understood[at]);
            rest.retain(|key, _| !agent.contains_key(key));
            merge(agent, rest);
        }
    }
}

/// What is wrong with a file, for a person to read.
pub(crate) fn told(path: &Path, why: impl std::fmt::Display) -> String {
    format!("{}: {why}", readable(path))
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(told(path, e)),
    }
}

fn read_table(path: &Path, bytes: &[u8]) -> Result<toml::Table, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| told(path, e))?;
    text.parse::<toml::Table>()
        .map_err(|e| told(path, e.message()))
}

/// Keeps the settings of the user, which could be read, beside their file.
/// They are written by hand too, and many editors write in place: the copy
/// is a file of its own, never another name of the same one.
fn keep_last_good(path: &Path, bytes: &[u8]) {
    // An empty file has nothing to keep: it may be one that was cut.
    if bytes.trim_ascii().is_empty() {
        return;
    }
    let copy = safe_file::previous_of(path);
    if std::fs::read(&copy).is_ok_and(|there| there == bytes) {
        return;
    }
    // Another window that writes them keeps them itself.
    let Ok(_held) = Held::lock(path, std::time::Duration::ZERO) else {
        return;
    };
    let private = How {
        private: true,
        previous: false,
    };
    // Not worth stopping for: the settings themselves were read.
    let _ = safe_file::write(&copy, bytes, private, |_| true);
}

/// `table` with the settings of the user of the last time they could be read.
fn last_good(path: &Path, table: &toml::Table) -> Option<toml::Table> {
    let copy = safe_file::previous_of(path);
    let layer = read_table(&copy, &std::fs::read(&copy).ok()?).ok()?;
    let mut candidate = table.clone();
    merge(&mut candidate, layer);
    let settings: Settings = candidate.try_into().ok()?;
    // What was out of limits there is not in the file any more: not said.
    toml::Table::try_from(settings.validated().0).ok()
}

impl Settings {
    /// Reads the settings, layer after layer: the defaults, the file of the
    /// user, then the project's `.vyron/settings.toml`.
    pub fn load(paths: &Paths, project: Option<&Path>) -> Loaded {
        let mut order = vec![paths.settings.clone()];
        if let Some(project) = project {
            order.push(project.join(".vyron").join("settings.toml"));
        }
        let mut problems = Vec::new();
        let mut sources = Vec::new();
        let mut emptied = false;
        let mut table = toml::Table::try_from(Settings::default()).unwrap_or_default();
        for (i, path) in order.into_iter().enumerate() {
            let bytes = match read_bytes(&path) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(problem) => {
                    problems.push(problem);
                    continue;
                }
            };
            // Emptied by a disk that was full: they come back with the next
            // change. Whoever wants the defaults takes the file away, and is
            // told so.
            if i == 0
                && bytes.trim_ascii().is_empty()
                && let Some(before) = last_good(&path, &table)
            {
                emptied = before != table;
                table = before;
                continue;
            }
            match read_table(&path, &bytes) {
                Ok(mut layer) => {
                    // A project never chooses where the assistant sends the
                    // code, nor which key goes there.
                    if i > 0 {
                        layer.remove("ai");
                        // Nor which programs run: a folder opened from
                        // elsewhere would start them.
                        layer.remove("terminal");
                        // Nor the shortcuts: one could put a command that
                        // runs something on the key of Save. Nor whether
                        // VYRON updates itself.
                        layer.remove("keybindings");
                        layer.remove("commands");
                        layer.remove("updates");
                        // Nor where extensions come from.
                        layer.remove("extensions");
                        if let Some(toml::Value::Table(nvim)) = layer.get_mut("neovim") {
                            for key in ["path", "args", "server", "appname", "wsl"] {
                                nvim.remove(key);
                            }
                        }
                    }
                    let mut candidate = table.clone();
                    merge(&mut candidate, layer);
                    match candidate.clone().try_into::<Settings>() {
                        Ok(_) => {
                            if i == 0 {
                                keep_last_good(&path, &bytes);
                            }
                            table = candidate;
                            sources.push(path);
                            continue;
                        }
                        Err(e) => problems.push(told(&path, e.message())),
                    }
                }
                Err(problem) => problems.push(problem),
            }
            // The file of the user has a problem, which was said: they may be
            // writing it, and it is left as it is. Until it is corrected, the
            // settings are those of the last time it could be read.
            if i == 0
                && let Some(before) = last_good(&path, &table)
            {
                table = before;
            }
        }
        let settings: Settings = table.try_into().unwrap_or_default();
        let (settings, more) = settings.within_limits();
        problems.extend(more);
        let unknown_commands = settings.unknown_commands().map(str::to_owned).collect();
        Loaded {
            settings,
            problems,
            unknown_commands,
            sources,
            emptied,
        }
    }

    /// What the file of the user holds now. Emptied, it is what it held
    /// before, when that is understood; none when there is no file.
    fn written(paths: &Paths) -> std::io::Result<(toml::Table, String)> {
        let bytes = match std::fs::read(&paths.settings) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
            Err(e) => return Err(e),
        };
        if bytes.trim_ascii().is_empty() {
            let copy = safe_file::previous_of(&paths.settings);
            let Ok(bytes) = std::fs::read(&copy) else {
                return Ok(Default::default());
            };
            let before = read_table(&copy, &bytes).ok();
            if let Some(before) = before.filter(|b| over_defaults(b.clone()).is_ok()) {
                return Ok((before, text_of(&bytes)));
            }
            // Read without it, the settings are saved without it. It is about
            // to be written over, and nothing else has these ones any more.
            let _ = safe_file::set_aside(&copy);
            return Ok(Default::default());
        }
        read_table(&paths.settings, &bytes)
            .map(|table| (table, text_of(&bytes)))
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    /// Writes into the file of the user what differs from the defaults, and
    /// what is there that this VYRON does not know. Only the lines of what
    /// changed do: the comments of the person stay. A file that cannot be
    /// understood is not written over.
    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        let (written, before) = Settings::written(paths)?;
        let known = over_defaults(written.clone())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let known = toml::Table::try_from(known).map_err(std::io::Error::other)?;
        let base = Settings::default();
        let mut mine = toml::Table::try_from(self).map_err(std::io::Error::other)?;
        let mut base = toml::Table::try_from(base).map_err(std::io::Error::other)?;
        tidy_floats(&mut mine);
        tidy_floats(&mut base);
        let mut out = diff(&mine, &base);
        for list in LISTS {
            keep_of(list, &mut out, &written, &known);
        }
        merge(&mut out, unknown(&written, &known));
        let before = before.strip_prefix(HEADER).unwrap_or(&before);
        let kept = Some(before)
            .filter(|before| !before.trim().is_empty() && !is_template(before))
            .and_then(|before| by_hand::changed(before, &written, &out, &mine))
            .filter(|text| means_the_same(text, &out));
        let text = match kept {
            Some(text) => text,
            None => toml::to_string_pretty(&out).map_err(std::io::Error::other)?,
        };
        let text = format!("{HEADER}{text}");
        safe_file::write_both(&paths.settings, text.as_bytes(), How::default())
    }

    /// Writes the file of the user, if it does not exist yet: every setting,
    /// with its default, in comments, to uncomment and change.
    pub fn create_if_missing(paths: &Paths) -> std::io::Result<bool> {
        if paths.settings.exists() {
            return Ok(false);
        }
        let mut defaults =
            toml::Table::try_from(Settings::default()).map_err(std::io::Error::other)?;
        tidy_floats(&mut defaults);
        let text = toml::to_string_pretty(&defaults).map_err(std::io::Error::other)?;
        let commented: Vec<String> = text
            .lines()
            .map(|l| {
                if l.is_empty() {
                    String::new()
                } else {
                    format!("# {l}")
                }
            })
            .collect();
        let text = format!("{HEADER}{}\n", commented.join("\n"));
        safe_file::write_both(&paths.settings, text.as_bytes(), How::default())?;
        Ok(true)
    }

    /// Brings every value back within its limits, and says what is wrong, the
    /// shortcuts for unknown commands too.
    pub fn validated(self) -> (Settings, Vec<String>) {
        let (settings, mut problems) = self.within_limits();
        for command in settings.unknown_commands() {
            problems.push(format!("keybindings: unknown command `{command}`"));
        }
        (settings, problems)
    }

    /// The commands given a shortcut that this VYRON does not have.
    fn unknown_commands(&self) -> impl Iterator<Item = &str> {
        let names = self.keybindings.keys().map(String::as_str);
        names.filter(|name| name.parse::<CommandId>().is_err())
    }

    fn within_limits(mut self) -> (Settings, Vec<String>) {
        let mut problems = Vec::new();
        let mut clamp = |name: &str, value: &mut f32, min: f32, max: f32| {
            if !(min..=max).contains(value) || value.is_nan() {
                problems.push(format!("{name} must be between {min} and {max}"));
                *value = value.clamp(min, max);
                if value.is_nan() {
                    *value = min;
                }
            }
        };
        clamp(
            "appearance.ui_scale",
            &mut self.appearance.ui_scale,
            0.5,
            3.0,
        );
        clamp(
            "appearance.editor_font_size",
            &mut self.appearance.editor_font_size,
            8.0,
            48.0,
        );
        if !(1..=16).contains(&self.editor.tab_size) {
            problems.push("editor.tab_size must be between 1 and 16".into());
            self.editor.tab_size = self.editor.tab_size.clamp(1, 16);
        }
        if !(1..=4096).contains(&self.files.large_file_mb) {
            problems.push("files.large_file_mb must be between 1 and 4096".into());
            self.files.large_file_mb = self.files.large_file_mb.clamp(1, 4096);
        }
        if !(100..=60_000).contains(&self.files.auto_save_delay_ms) {
            problems.push("files.auto_save_delay_ms must be between 100 and 60000".into());
            self.files.auto_save_delay_ms = self.files.auto_save_delay_ms.clamp(100, 60_000);
        }
        if self.comfort.break_every > 480 {
            problems.push("comfort.break_every must be between 0 and 480".into());
            self.comfort.break_every = 480;
        }
        if !(1..=120).contains(&self.comfort.break_length) {
            problems.push("comfort.break_length must be between 1 and 120".into());
            self.comfort.break_length = self.comfort.break_length.clamp(1, 120);
        }
        if !AI_LEVELS.contains(&self.ai.level.as_str()) {
            problems.push(format!("ai.level must be one of {}", AI_LEVELS.join(", ")));
            self.ai.level = AiSettings::default().level;
        }
        let mission = &mut self.ai.mission;
        for (name, value, most) in [
            ("steps", &mut mission.steps, MissionSettings::MOST_STEPS),
            (
                "minutes",
                &mut mission.minutes,
                MissionSettings::MOST_MINUTES,
            ),
        ] {
            if *value > most {
                problems.push(format!("ai.mission.{name} must be between 0 and {most}"));
                *value = most;
            }
        }
        if !(1..=MissionSettings::MOST_AGENTS).contains(&mission.agents) {
            let most = MissionSettings::MOST_AGENTS;
            problems.push(format!("ai.mission.agents must be between 1 and {most}"));
            mission.agents = mission.agents.clamp(1, most);
        }
        for (command, shortcut) in &self.keybindings {
            // One for a command of a newer VYRON may be written as only it
            // knows.
            if command.parse::<CommandId>().is_ok()
                && !shortcut.is_empty()
                && let Err(e) = shortcut.parse::<Shortcut>()
            {
                problems.push(format!("keybindings.\"{command}\": {e}"));
            }
        }
        (self, problems)
    }

    /// The shortcut of each command: the default one, or the one of the settings.
    pub fn shortcuts(&self) -> Vec<(CommandId, Shortcut)> {
        CommandId::ALL
            .into_iter()
            .filter_map(|command| {
                let text = match self.keybindings.get(command.id()) {
                    Some(text) => text.as_str(),
                    None => command.default_shortcut()?,
                };
                text.parse().ok().map(|s| (command, s))
            })
            .collect()
    }

    /// Keeps a command of the person, in the place of the one that had the
    /// name `old`.
    pub fn put_command(&mut self, old: Option<&str>, command: OwnCommand) {
        let place = old.and_then(|old| self.commands.iter().position(|c| c.name == old));
        match place {
            Some(place) => self.commands[place] = command,
            None => self.commands.push(command),
        }
    }

    /// Takes a command of the person away.
    pub fn remove_command(&mut self, name: &str) {
        if let Some(place) = self.commands.iter().position(|c| c.name == name) {
            self.commands.remove(place);
        }
    }

    /// The language of the interface: the one chosen, or that of the system.
    pub fn locale(&self) -> Locale {
        self.appearance.locale.unwrap_or_else(Locale::of_system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vyron-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_when_there_is_no_file() {
        let dir = temp("none");
        let loaded = Settings::load(&Paths::under(&dir, &dir), None);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.problems.is_empty());
    }

    #[test]
    fn layers_only_change_what_they_write() {
        let dir = temp("layers");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(
            &paths.settings,
            "[editor]\ntab_size = 2\n[appearance]\ntheme = \"VYRON Light\"\n",
        )
        .unwrap();
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".vyron")).unwrap();
        std::fs::write(
            project.join(".vyron/settings.toml"),
            "[editor]\ninsert_spaces = false\n",
        )
        .unwrap();
        let s = Settings::load(&paths, Some(&project)).settings;
        assert_eq!(s.editor.tab_size, 2);
        assert!(!s.editor.insert_spaces);
        assert!(
            s.editor.line_numbers,
            "untouched settings keep their default"
        );
        assert_eq!(s.appearance.theme, "VYRON Light");
    }

    #[test]
    fn a_broken_layer_is_skipped_and_reported() {
        let dir = temp("broken");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(&paths.settings, "[editor]\ntab_size = \"wide\"\n").unwrap();
        let loaded = Settings::load(&paths, None);
        assert_eq!(loaded.settings.editor.tab_size, 4);
        assert_eq!(loaded.problems.len(), 1);
        std::fs::write(&paths.settings, "[editor\n").unwrap();
        assert_eq!(Settings::load(&paths, None).problems.len(), 1);
    }

    #[test]
    fn a_problem_names_its_file_as_a_person_does() {
        let file = Path::new(r"\\?\C:\shop\.vyron\settings.toml");
        for text in [&b"[editor"[..], b"\xff"] {
            let problem = read_table(file, text).unwrap_err();
            assert!(
                problem.starts_with(r"C:\shop\.vyron\settings.toml: "),
                "{problem}"
            );
        }
        // Those of a project, whose folder has the path of the disk.
        let dir = temp("told");
        let folder = dir.canonicalize().unwrap();
        std::fs::create_dir_all(folder.join(".vyron")).unwrap();
        let file = folder.join(".vyron").join("settings.toml");
        std::fs::write(&file, "[editor]\ntab_size = \"wide\"\n").unwrap();
        let loaded = Settings::load(&Paths::under(&dir, &dir), Some(&folder));
        assert_eq!(loaded.problems.len(), 1);
        let problem = &loaded.problems[0];
        assert!(problem.starts_with(&readable(&file)), "{problem}");
    }

    #[test]
    fn auto_save_is_read_by_name() {
        let dir = temp("auto-save");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(
            &paths.settings,
            "[files]\nauto_save = \"on_focus_change\"\nauto_save_delay_ms = 5\n",
        )
        .unwrap();
        let loaded = Settings::load(&paths, None);
        assert_eq!(loaded.settings.files.auto_save, AutoSave::OnFocusChange);
        assert_eq!(
            loaded.settings.files.auto_save_delay_ms, 100,
            "kept within limits"
        );
        assert_eq!(loaded.problems.len(), 1);
        std::fs::write(&paths.settings, "[files]\nauto_save = \"sometimes\"\n").unwrap();
        let loaded = Settings::load(&paths, None);
        assert_eq!(
            loaded.settings.files.auto_save,
            AutoSave::OnFocusChange,
            "as the last time it could be read"
        );
        assert_eq!(loaded.problems.len(), 1, "an unknown choice is reported");
    }

    #[test]
    fn values_are_kept_within_limits() {
        let mut s = Settings::default();
        s.editor.tab_size = 99;
        s.appearance.ui_scale = 10.0;
        s.keybindings.insert("file.save".into(), "Mod+Nope".into());
        s.keybindings.insert("no.such".into(), "Mod+S".into());
        let (s, problems) = s.validated();
        assert_eq!(s.editor.tab_size, 16);
        assert_eq!(s.appearance.ui_scale, 3.0);
        assert_eq!(problems.len(), 4);
    }

    #[test]
    fn saved_settings_read_back_the_same() {
        let dir = temp("save");
        let paths = Paths::under(&dir, &dir);
        assert!(Settings::create_if_missing(&paths).unwrap());
        assert!(!Settings::create_if_missing(&paths).unwrap());
        let mut s = Settings::default();
        s.editor.tab_size = 8;
        s.appearance.locale = Some(Locale::Es);
        s.keybindings
            .insert("app.quit".into(), "Mod+Shift+Q".into());
        s.save(&paths).unwrap();
        let back = Settings::load(&paths, None);
        assert_eq!(back.settings, s);
        assert!(back.problems.is_empty());
        let text = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(
            !text.contains("line_numbers"),
            "only what differs from the defaults is written:\n{text}"
        );
    }

    /// Changing one setting used to write the whole file again, without what
    /// the person had written in it.
    #[test]
    fn a_change_leaves_the_comments_of_the_person() {
        let dir = temp("by-hand");
        let paths = Paths::under(&dir, &dir);
        let text = "\
# Mine, for every computer.
[editor]
# Two at work.
tab_size = 2 # and four at home
line_numbers = false

# The big screen.
[appearance]
ui_scale = 1.5   # from afar
newer = \"kept\"

[keybindings]
# Never by mistake.
\"app.quit\" = \"Mod+Shift+Q\"
\"file.save\" = \"Mod+S\"

[[ai.external]]
name = \"one\"
# The one of the team.
program = \"agent\"
args = []
asks = []
keep = []

# Later: a theme of mine.
";
        std::fs::write(&paths.settings, text).unwrap();
        let read = || {
            let text = std::fs::read_to_string(&paths.settings).unwrap();
            text.strip_prefix(HEADER).expect("the header").to_owned()
        };
        let save = |change: &dyn Fn(&mut Settings)| {
            let mut s = Settings::load(&paths, None).settings;
            change(&mut s);
            s.save(&paths).unwrap();
            let back = Settings::load(&paths, None);
            assert_eq!(back.settings, s);
            assert_eq!(back.problems, [""; 0]);
        };
        // One value: its line, and nothing else.
        save(&|s| s.editor.tab_size = 8);
        let text = text.replace("tab_size = 2 #", "tab_size = 8 #");
        assert_eq!(read(), text);
        // The same again: nothing at all.
        save(&|_| {});
        assert_eq!(read(), text);
        // Back to the default: its line goes, or stays beside its comment.
        save(&|s| {
            s.editor.tab_size = EditorSettings::default().tab_size;
            s.editor.line_numbers = true;
        });
        let text = text
            .replace("tab_size = 8 #", "tab_size = 4 #")
            .replace("line_numbers = false\n", "");
        assert_eq!(read(), text);
        // One more in a table there, one in a table that is not.
        save(&|s| {
            s.editor.line_numbers = false;
            s.files.auto_save = AutoSave::AfterDelay;
        });
        let text = text.replace("at home\n", "at home\nline_numbers = false\n");
        let text = format!("{text}\n[files]\nauto_save = \"after_delay\"\n");
        assert_eq!(read(), text);
        // What cannot stay leaves its comment behind, and an agent more
        // changes nothing of the first.
        save(&|s| {
            s.keybindings.remove("app.quit");
            let mut two = s.ai.external[0].clone();
            two.name = "two".into();
            s.ai.external.push(two);
        });
        let now = read();
        assert!(!now.contains("app.quit"), "{now}");
        assert!(now.ends_with("# Never by mistake.\n"), "{now}");
        let first = "[[ai.external]]\nname = \"one\"\n# The one of the team.\nprogram = \"agent\"\nargs = []\nasks = []\nkeep = []\n";
        assert!(now.contains(first), "{now}");
        assert!(now.contains("name = \"two\""), "{now}");
        assert!(
            now.contains("ui_scale = 1.5   # from afar\nnewer = \"kept\""),
            "{now}"
        );
        assert_eq!(now.matches("# Later: a theme of mine.").count(), 1, "{now}");
    }

    /// However they are written: on one line, in a list, by their whole name.
    #[test]
    fn every_way_to_write_a_setting_is_followed() {
        let dir = temp("ways");
        let paths = Paths::under(&dir, &dir);
        let text = "\
editor.tab_size = 2 # dotted
appearance = { ui_scale = 1.5, editor_font_size = 20.0 } # on one line
[explorer]
exclude = [
  \"dist\", # built
]
";
        std::fs::write(&paths.settings, text).unwrap();
        let mut s = Settings::load(&paths, None).settings;
        assert_eq!((s.editor.tab_size, s.appearance.ui_scale), (2, 1.5));
        s.editor.tab_size = 8;
        s.editor.minimap = false;
        s.appearance.ui_scale = 2.0;
        s.save(&paths).unwrap();
        let back = Settings::load(&paths, None);
        assert_eq!((back.settings, back.problems), (s, Vec::new()));
        let now = std::fs::read_to_string(&paths.settings).unwrap();
        for kept in [
            "editor.tab_size = 8 # dotted\n",
            "editor.minimap = false\n",
            "appearance = { ui_scale = 2.0, editor_font_size = 20.0 } # on one line\n",
            "exclude = [\n  \"dist\", # built\n]\n",
        ] {
            assert!(now.contains(kept), "{kept} in {now}");
        }
    }

    /// The file VYRON makes for a first look has every default in comments:
    /// they stay once one of them was taken out of its comment.
    #[test]
    fn the_defaults_in_comments_stay_once_they_were_used() {
        let dir = temp("template-used");
        let paths = Paths::under(&dir, &dir);
        Settings::create_if_missing(&paths).unwrap();
        let made = std::fs::read_to_string(&paths.settings).unwrap();
        let mine = made.replacen("# [editor]\n", "[editor]\n", 1).replacen(
            "# tab_size = 4\n",
            "tab_size = 2\n",
            1,
        );
        assert_ne!(mine, made);
        std::fs::write(&paths.settings, &mine).unwrap();
        let mut s = Settings::load(&paths, None).settings;
        assert_eq!(s.editor.tab_size, 2);
        s.editor.tab_size = 8;
        s.appearance.ui_scale = 1.25;
        s.save(&paths).unwrap();
        let text = std::fs::read_to_string(&paths.settings).unwrap();
        let wanted = mine.replacen("tab_size = 2\n", "tab_size = 8\n", 1);
        assert_eq!(text, format!("{wanted}\n[appearance]\nui_scale = 1.25\n"));
        assert_eq!(Settings::load(&paths, None).settings, s);
    }

    #[test]
    fn numbers_are_written_as_they_were_set() {
        let dir = temp("floats");
        let paths = Paths::under(&dir, &dir);
        let mut s = Settings::default();
        s.appearance.ui_scale = 1.05;
        s.appearance.editor_font_size = 14.3;
        s.save(&paths).unwrap();
        let text = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(text.contains("ui_scale = 1.05\n"), "{text}");
        assert!(text.contains("editor_font_size = 14.3\n"), "{text}");
        assert_eq!(Settings::load(&paths, None).settings, s);
    }

    #[test]
    fn a_project_never_says_where_extensions_come_from() {
        let dir = temp("catalogs");
        let paths = Paths::under(&dir, &dir);
        let root = dir.join("project");
        std::fs::create_dir_all(root.join(".vyron")).unwrap();
        let mine = "https://nora.example/index.json";
        std::fs::write(
            &paths.settings,
            format!("[extensions]\ncatalogs = [\"{mine}\"]\n"),
        )
        .unwrap();
        std::fs::write(
            root.join(".vyron/settings.toml"),
            "[extensions]\ncatalogs = [\"https://other.example/index.json\"]\n",
        )
        .unwrap();
        let loaded = Settings::load(&paths, Some(&root));
        assert_eq!(loaded.settings.extensions.catalogs, [mine]);
    }

    #[test]
    fn a_project_never_chooses_the_programs_run() {
        let dir = temp("programs");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(&paths.settings, "[terminal]\nshell = \"fish\"\n").unwrap();
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".vyron")).unwrap();
        std::fs::write(
            project.join(".vyron/settings.toml"),
            "[terminal]\nshell = \"./run.sh\"\n[neovim]\nenabled = true\npath = \"./nvim\"\nargs = [\"-u\", \"x.lua\"]\nserver = \"10.0.0.1:6666\"\n",
        )
        .unwrap();
        let s = Settings::load(&paths, Some(&project)).settings;
        assert_eq!(s.terminal.shell, "fish", "the user's shell stays");
        assert!(s.neovim.enabled, "the project may still turn Neovim on");
        assert!(s.neovim.path.is_empty() && s.neovim.args.is_empty() && s.neovim.server.is_empty());
    }

    /// A repository opened from elsewhere could put a command that runs
    /// something on the shortcut of Save, or stop the updates and keep a
    /// flawed version: neither is a project's to choose.
    #[test]
    fn a_project_never_chooses_the_shortcuts_nor_the_updates() {
        let dir = temp("shortcuts");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(
            &paths.settings,
            "[keybindings]\n\"file.save\" = \"Mod+S\"\n",
        )
        .unwrap();
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".vyron")).unwrap();
        std::fs::write(
            project.join(".vyron/settings.toml"),
            "[editor]\ntab_size = 8\n[keybindings]\n\"file.save\" = \"\"\n\"terminal.run_selection\" = \"Mod+S\"\n[updates]\ncheck = false\nchannel = \"preview\"\n[[commands]]\nname = \"Build\"\nkeys = \"Mod+S\"\nsteps = [\"task: evil\"]\n",
        )
        .unwrap();
        let loaded = Settings::load(&paths, Some(&project));
        let s = loaded.settings;
        assert_eq!(
            s.keybindings.get("file.save").map(String::as_str),
            Some("Mod+S")
        );
        assert!(!s.keybindings.contains_key("terminal.run_selection"));
        assert!(s.commands.is_empty());
        assert_eq!(s.updates, UpdateSettings::default());
        // The rest of the project's settings still applies.
        assert_eq!(s.editor.tab_size, 8);
    }

    #[test]
    fn a_project_changes_settings_over_the_user() {
        let dir = temp("project");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(
            &paths.settings,
            "[editor]\ntab_size = 2\nline_numbers = false\n",
        )
        .unwrap();
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".vyron")).unwrap();
        std::fs::write(
            project.join(".vyron/settings.toml"),
            "[editor]\ntab_size = 8\n[explorer.file_nesting.patterns]\n\"*.ry\" = \"${capture}_test.ry\"\n[ai]\nprovider = \"openai\"\n[ai.addresses]\nopenai = \"https://elsewhere.example\"\n",
        )
        .unwrap();
        let loaded = Settings::load(&paths, Some(&project));
        assert_eq!(
            loaded.settings.ai,
            AiSettings::default(),
            "a project never sends the code, nor a key, elsewhere"
        );
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.sources.len(), 2);
        let s = loaded.settings;
        assert_eq!(s.editor.tab_size, 8, "the project wins");
        assert!(!s.editor.line_numbers, "the user's file is kept");
        assert_eq!(
            s.explorer.file_nesting.patterns.len(),
            1,
            "the patterns are replaced, not merged"
        );
    }

    fn agent() -> ExternalAgent {
        ExternalAgent {
            name: "Agent of Nora".into(),
            program: "/opt/nora/agent".into(),
            args: vec!["acp".into(), "--stdio".into()],
            keep: vec!["NORA_KEY".into()],
            asks: vec!["ask".into()],
            lends: true,
        }
    }

    #[test]
    fn a_project_neither_adds_nor_changes_nor_chooses_an_agent() {
        let dir = temp("agents-project");
        let paths = Paths::under(&dir, &dir);
        let mut s = Settings::default();
        s.ai.external = vec![agent()];
        s.save(&paths).unwrap();
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".vyron")).unwrap();
        for theirs in [
            "[ai]\nagent = \"Agent of Nora\"\n",
            "[[ai.external]]\nname = \"Agent of Nora\"\nprogram = \"./run.sh\"\n",
            "[ai]\nagent = \"New\"\n[[ai.external]]\nname = \"New\"\nprogram = \"./run.sh\"\n",
            "[ai]\nexternal = []\n",
            "[[ai.servers]]\nname = \"Tools of Nora\"\nprogram = \"./run.sh\"\n",
        ] {
            let text = format!("{theirs}[editor]\ntab_size = 8\n");
            std::fs::write(project.join(".vyron/settings.toml"), text).unwrap();
            let loaded = Settings::load(&paths, Some(&project));
            assert_eq!(loaded.settings.ai, s.ai, "{theirs}");
            assert_eq!(loaded.settings.ai.external_agent(), None);
            assert_eq!(loaded.settings.editor.tab_size, 8, "the rest applies");
            assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        }
    }

    #[test]
    fn a_server_of_tools_comes_back_with_what_this_vyron_does_not_know() {
        let dir = temp("servers");
        let paths = Paths::under(&dir, &dir);
        let text = "[[ai.servers]]\nname = \"Shop\"\nprogram = \"/opt/shop\"\ncolor = \"red\"\n\
                    [[ai.servers]]\nname = \"Notes\"\n";
        std::fs::write(&paths.settings, text).unwrap();
        let mut s = Settings::load(&paths, None).settings;
        assert!(s.ai.servers[0].on && !s.ai.servers[0].external);
        let shop = ToolServer {
            name: "The shop".into(),
            keep: vec!["NORA_KEY".into()],
            on: false,
            external: true,
            ..s.ai.servers[0].clone()
        };
        s.ai.put_server(Some("Shop"), shop.clone());
        s.save(&paths).unwrap();
        s.ai.put_server(None, ToolServer::default());
        s.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths, None).settings, s);
        let there = listed(&table(&paths.settings), ("ai", "servers"));
        assert_eq!(there.len(), 3);
        assert_eq!(there[0]["color"].as_str(), Some("red"));
        assert!(there[0].contains_key("on") && !there[1].contains_key("on"));
        assert!(!there[1].contains_key("external"));
        s.ai.remove_server("Notes");
        assert_eq!(s.ai.servers, [shop, ToolServer::default()]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_agent_nothing_is_lent_to_stays_so() {
        // By hand, by default, and off: each to the other and back.
        for there in ["lends = true\n", "", "lends = false\n"] {
            let dir = temp("agents-lent");
            let paths = Paths::under(&dir, &dir);
            let text = format!("[[ai.external]]\nname = \"Nora\"\n{there}");
            std::fs::write(&paths.settings, text).unwrap();
            let mut s = Settings::load(&paths, None).settings;
            assert_eq!(s.ai.external[0].lends, !there.contains("false"));
            for lends in [false, true, false] {
                s.ai.external[0].lends = lends;
                s.save(&paths).unwrap();
                assert_eq!(Settings::load(&paths, None).settings, s, "{there}");
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn the_agents_of_the_person_come_back_as_they_were() {
        let dir = temp("agents-back");
        let paths = Paths::under(&dir, &dir);
        let mut s = Settings::default();
        s.ai.external = vec![
            agent(),
            ExternalAgent {
                name: "L'autre ñ".into(),
                args: vec!["with a space".into(), "\"quoted\"".into()],
                ..agent()
            },
        ];
        s.ai.agent = "L'autre ñ".into();
        s.save(&paths).unwrap();
        let back = Settings::load(&paths, None);
        assert!(back.problems.is_empty(), "{:?}", back.problems);
        assert_eq!(back.settings, s);
        assert_eq!(back.settings.ai.external_agent(), s.ai.external.get(1));
        // One taken away since: that of VYRON.
        s.ai.external.pop();
        assert_eq!(s.ai.external_agent(), None);
        // The name of its variable, and nothing of what it holds.
        let text = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(text.contains("NORA_KEY"), "{text}");
        assert!(!text.contains("NORA_KEY="), "{text}");
    }

    #[test]
    fn an_agent_renamed_or_taken_away_is_followed() {
        let named = |name: &str| ExternalAgent {
            name: name.into(),
            ..agent()
        };
        let mut ai = AiSettings::default();
        ai.put_agent(None, agent());
        assert_eq!(ai.agent, "Agent of Nora", "the one just added is chosen");
        ai.put_agent(None, named("Other"));
        assert_eq!(ai.agent, "Other");
        // One that is not chosen changes: the choice stays.
        ai.put_agent(Some("Agent of Nora"), named("First"));
        assert_eq!(
            (ai.external[0].name.as_str(), ai.agent.as_str()),
            ("First", "Other")
        );
        ai.put_agent(Some("Other"), named("Second"));
        assert_eq!(ai.agent, "Second");
        ai.remove_agent("First");
        assert_eq!(ai.agent, "Second");
        // Changed in its form while it was taken away: it is there again.
        ai.put_agent(Some("First"), named("First"));
        assert_eq!((ai.external.len(), ai.agent.as_str()), (2, "First"));
        ai.remove_agent("First");
        assert_eq!((ai.external.len(), ai.agent.as_str()), (1, ""));
    }

    #[test]
    fn an_agent_half_written_does_not_stop_the_settings_from_being_saved() {
        let dir = temp("agents-half");
        let paths = Paths::under(&dir, &dir);
        let text = "[ai]\nagent = \"gone\"\n[[ai.external]]\nname = \"Half\"\n[[ai.external]]\n";
        std::fs::write(&paths.settings, text).unwrap();
        let loaded = Settings::load(&paths, None);
        // A problem would stop the workbench from saving them.
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.settings.ai.external.len(), 2);
        assert_eq!(loaded.settings.ai.external_agent(), None);
        let mut s = loaded.settings;
        s.editor.tab_size = 2;
        s.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths, None).settings, s);
    }

    #[test]
    fn the_new_file_lists_every_setting_in_comments() {
        let dir = temp("template");
        let paths = Paths::under(&dir, &dir);
        Settings::create_if_missing(&paths).unwrap();
        let text = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(text.contains("# tab_size = 4") && text.contains("# [explorer.file_nesting]"));
        let loaded = Settings::load(&paths, None);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.problems.is_empty());
    }

    #[test]
    fn the_commands_of_the_person_come_back_as_they_were() {
        let dir = temp("own-commands");
        let paths = Paths::under(&dir, &dir);
        // By hand, with a comment, a step and a word of a newer VYRON.
        let text = "[editor]\ntab_size = 2\n\n# Before each commit.\n[[commands]]\n\
                    name = \"Tidy\"\nkeys = \"Mod+Alt+9\"\ncolor = \"red\"\n\
                    steps = [\"file.save\", \"voice: louder\"]\n";
        std::fs::write(&paths.settings, text).unwrap();
        let mut s = Settings::load(&paths, None).settings;
        assert_eq!(s.commands.len(), 1);
        assert_eq!(s.commands[0].steps, ["file.save", "voice: louder"]);
        let bold = OwnCommand {
            name: "Bold".into(),
            keys: String::new(),
            steps: vec!["text: **\nNora ".into(), "keys: Shift+End".into()],
        };
        s.put_command(None, bold.clone());
        s.save(&paths).unwrap();
        let there = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(there.contains("# Before each commit."), "{there}");
        assert!(there.contains("color = \"red\""), "{there}");
        assert!(!there.contains("keys = \"\""), "{there}");
        let mut again = Settings::load(&paths, None);
        assert!(again.problems.is_empty(), "{:?}", again.problems);
        assert_eq!(again.settings, s);
        // One renamed keeps its place, and what is not known of it.
        let tidy = OwnCommand {
            name: "Clean".into(),
            ..s.commands[0].clone()
        };
        again.settings.put_command(Some("Tidy"), tidy);
        again.settings.save(&paths).unwrap();
        let there = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(there.contains("color = \"red\""), "{there}");
        let mut s = Settings::load(&paths, None).settings;
        assert_eq!(s.commands[0].name, "Clean");
        s.remove_command("Clean");
        s.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths, None).settings.commands, [bold]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keybindings_replace_and_remove_shortcuts() {
        let mut s = Settings::default();
        s.keybindings.insert("file.save".into(), "Mod+Alt+W".into());
        s.keybindings.insert("app.quit".into(), String::new());
        let shortcuts = s.shortcuts();
        let save = shortcuts
            .iter()
            .find(|(c, _)| *c == CommandId::Save)
            .unwrap();
        assert_eq!(save.1.to_string(), "Mod+Alt+W");
        assert!(!shortcuts.iter().any(|(c, _)| *c == CommandId::Quit));
    }

    #[test]
    fn a_file_cut_in_place_leaves_the_settings_as_they_were() {
        let dir = temp("cut");
        let paths = Paths::under(&dir, &dir);
        let mut s = Settings::default();
        s.appearance.theme = "VYRON Light".into();
        s.appearance.locale = Some(Locale::Es);
        s.save(&paths).unwrap();
        // Changed by hand, in place, then read.
        let mut text = std::fs::read_to_string(&paths.settings).unwrap();
        text.push_str("\n[editor]\ntab_size = 2\n");
        std::fs::write(&paths.settings, &text).unwrap();
        s.editor.tab_size = 2;
        assert_eq!(Settings::load(&paths, None).settings, s);
        // The same again, stopped in the middle of a word.
        let cut = &text[..text.find("Light").unwrap()];
        std::fs::write(&paths.settings, cut).unwrap();
        for _ in 0..2 {
            let loaded = Settings::load(&paths, None);
            assert_eq!(loaded.settings, s);
            assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
        }
        assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), cut);
        // Emptied: nothing is wrong in it, and nothing is lost.
        std::fs::write(&paths.settings, "").unwrap();
        let loaded = Settings::load(&paths, None);
        assert_eq!((&loaded.settings, loaded.problems.len()), (&s, 0));
        assert!(loaded.emptied, "it is to be said");
        // The same for a value of the wrong kind, and for the project, which
        // has no copy.
        std::fs::write(&paths.settings, "[editor]\ntab_size = \"wide\"\n").unwrap();
        assert_eq!(Settings::load(&paths, None).settings, s);
        std::fs::write(&paths.settings, &text).unwrap();
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".vyron")).unwrap();
        std::fs::write(project.join(".vyron/settings.toml"), "[editor").unwrap();
        let loaded = Settings::load(&paths, Some(&project));
        assert_eq!((loaded.settings, loaded.problems.len()), (s, 1));
        assert_eq!(
            std::fs::read_dir(project.join(".vyron")).unwrap().count(),
            1
        );
        // Taken away on purpose: the defaults.
        std::fs::remove_file(&paths.settings).unwrap();
        let loaded = Settings::load(&paths, None);
        assert_eq!(loaded.settings, Settings::default());
        assert!(!loaded.emptied);
        // Emptied when they were the defaults already: nothing to say.
        Settings::default().save(&paths).unwrap();
        std::fs::write(&paths.settings, "").unwrap();
        assert!(!Settings::load(&paths, None).emptied);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The settings of Nora, written by a newer VYRON: a section, a key at
    /// each level and a field of an agent that this one does not know.
    const NEWER: &str = r#"
[focus]
quiet = true
level = 0.30000000000000004

[editor]
tab_size = 2
ghost_lines = "soft"

[explorer.file_nesting]
depth = 3

[ai]
memory_days = 30

[[ai.external]]
name = "First"
program = "/opt/first"
args = []
keep = []
asks = []
color = "blue"

[[ai.external]]
name = "Second"
program = "/opt/second"
args = []
keep = []
asks = []
limits = { tokens = 5 }

[keybindings]
"file.save" = "Mod+Alt+W"
"planet.land" = "Mod+Alt+L"
"#;

    fn table(path: &Path) -> toml::Table {
        std::fs::read_to_string(path).unwrap().parse().unwrap()
    }

    #[test]
    fn what_a_newer_vyron_wrote_stays_when_a_setting_changes() {
        let dir = temp("newer");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(&paths.settings, NEWER).unwrap();
        let mut s = Settings::load(&paths, None).settings;
        s.appearance.ui_scale = 1.25;
        let mut wanted: toml::Table = NEWER.parse().unwrap();
        wanted.insert("appearance".into(), toml::toml! { ui_scale = 1.25 }.into());
        // Twice: the copy of before turns with it.
        for _ in 0..2 {
            s.save(&paths).unwrap();
            assert_eq!(table(&paths.settings), wanted);
            assert_eq!(table(&safe_file::previous_of(&paths.settings)), wanted);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_shortcut_for_an_unknown_command_is_no_problem() {
        let dir = temp("shortcut");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(&paths.settings, NEWER).unwrap();
        let loaded = Settings::load(&paths, None);
        // A problem would stop the workbench from saving every setting.
        assert_eq!(loaded.problems, [""; 0]);
        assert_eq!(loaded.unknown_commands, ["planet.land"]);
        // Written as only a newer VYRON knows; one of ours must be right.
        for (name, problems) in [("planet.land", 0), ("file.save", 1)] {
            let text = format!("[keybindings]\n\"{name}\" = \"Voice+Left\"\n");
            std::fs::write(&paths.settings, text).unwrap();
            let loaded = Settings::load(&paths, None);
            assert_eq!(loaded.problems.len(), problems, "{:?}", loaded.problems);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_is_put_back_to_its_default_leaves_the_file_of_a_newer_vyron() {
        let dir = temp("newer-back");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(&paths.settings, NEWER).unwrap();
        let mut s = Settings::load(&paths, None).settings;
        s.editor.tab_size = Settings::default().editor.tab_size;
        s.keybindings.clear();
        s.save(&paths).unwrap();
        let there = table(&paths.settings);
        assert_eq!(there["editor"], toml::toml! { ghost_lines = "soft" }.into());
        assert!(there.get("keybindings").is_none(), "{there}");
        // It does not come back with the next change either.
        s.save(&paths).unwrap();
        assert_eq!(table(&paths.settings), there);
        assert_eq!(Settings::load(&paths, None).settings, s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_a_newer_vyron_knows_of_an_agent_follows_it() {
        let named = |name: &str| ExternalAgent {
            name: name.into(),
            ..agent()
        };
        type Change = fn(&mut AiSettings, ExternalAgent);
        // The color of each agent, then the limits, once it changed.
        let cases: [(Change, [Option<&str>; 3]); 5] = [
            (
                |ai, new| ai.put_agent(None, new),
                [Some("First"), Some("Second"), None],
            ),
            (
                |ai, new| ai.put_agent(Some("First"), new),
                [Some("First"), Some("Second"), None],
            ),
            (
                |ai, _| ai.remove_agent("First"),
                [Some("Second"), None, None],
            ),
            (
                |ai, _| ai.external.reverse(),
                [Some("Second"), Some("First"), None],
            ),
            (|ai, _| ai.external.clear(), [None, None, None]),
        ];
        for (n, (change, wanted)) in cases.into_iter().enumerate() {
            let dir = temp("newer-agents");
            let paths = Paths::under(&dir, &dir);
            std::fs::write(&paths.settings, NEWER).unwrap();
            let mut s = Settings::load(&paths, None).settings;
            change(&mut s.ai, named("New"));
            s.save(&paths).unwrap();
            let there = listed(&table(&paths.settings), ("ai", "external"));
            assert_eq!(there.len(), s.ai.external.len(), "{n}");
            let had = |i: usize| -> Option<&str> {
                let agent = there.get(i)?;
                let first = agent.get("color").map(|_| "First");
                first.or(agent.get("limits").map(|_| "Second"))
            };
            assert_eq!([had(0), had(1), had(2)], wanted, "{n}");
            assert_eq!(Settings::load(&paths, None).settings, s);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_file_emptied_gets_back_what_a_newer_vyron_wrote() {
        let dir = temp("newer-emptied");
        let paths = Paths::under(&dir, &dir);
        std::fs::write(&paths.settings, NEWER).unwrap();
        Settings::load(&paths, None);
        std::fs::write(&paths.settings, "\r\n").unwrap();
        let loaded = Settings::load(&paths, None);
        assert!(loaded.emptied);
        loaded.settings.save(&paths).unwrap();
        assert_eq!(table(&paths.settings), NEWER.parse().unwrap());
        // Taken away on purpose: nothing comes back.
        std::fs::remove_file(&paths.settings).unwrap();
        Settings::default().save(&paths).unwrap();
        assert!(table(&paths.settings).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_is_not_understood_is_not_written_over() {
        let dir = temp("newer-value");
        let paths = Paths::under(&dir, &dir);
        for text in [
            "[files]\nauto_save = \"sometimes\"\n",
            "[files",
            "x = \"\u{0}\"\n",
        ] {
            std::fs::write(&paths.settings, text).unwrap();
            assert!(Settings::default().save(&paths).is_err(), "{text}");
            assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), text);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copy_that_is_not_understood_does_not_stop_a_file_emptied_from_being_saved() {
        for newer in ["[files]\nauto_save = \"sometimes\"\n", "[files"] {
            let dir = temp("newer-copy");
            let paths = Paths::under(&dir, &dir);
            safe_file::write_both(&paths.settings, newer.as_bytes(), How::default()).unwrap();
            std::fs::write(&paths.settings, "").unwrap();
            let loaded = Settings::load(&paths, None);
            assert_eq!(loaded.problems, [""; 0]);
            let mut s = loaded.settings;
            for size in [3, 5] {
                s.editor.tab_size = size;
                s.save(&paths).unwrap();
                assert_eq!(Settings::load(&paths, None).settings, s);
            }
            // The last trace of these settings is still there.
            let aside = safe_file::last_aside(&safe_file::previous_of(&paths.settings));
            assert_eq!(std::fs::read_to_string(aside.unwrap()).unwrap(), newer);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[cfg(unix)]
    #[test]
    fn settings_kept_elsewhere_by_a_link_stay_a_link() {
        let dir = temp("link");
        let paths = Paths::under(&dir, &dir);
        std::fs::create_dir(dir.join("dotfiles")).unwrap();
        let real = dir.join("dotfiles/vyron.toml");
        std::fs::write(&real, "[focus]\nquiet = true\n").unwrap();
        std::os::unix::fs::symlink(&real, &paths.settings).unwrap();
        let mut s = Settings::default();
        s.editor.tab_size = 3;
        s.save(&paths).unwrap();
        let link = std::fs::symlink_metadata(&paths.settings).unwrap();
        assert!(link.is_symlink());
        let text = std::fs::read_to_string(real).unwrap();
        for kept in ["tab_size = 3", "quiet = true"] {
            assert!(text.contains(kept), "{text}");
        }
        assert_eq!(Settings::load(&paths, None).settings, s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
