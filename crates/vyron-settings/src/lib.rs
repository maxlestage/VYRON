//! The settings of VYRON.
//!
//! - [`Settings`]: every setting, read from TOML files in layers: the
//!   defaults, then the file of the user, then the `.vyron/settings.toml` of
//!   the project. A layer only writes what it changes.
//! - [`theme`]: the themes, the built-in ones and those of the user.
//! - [`TerminalTheme`]: the palettes of the terminal.
//! - [`State`]: what VYRON remembers between two launches (recent folders).
//! - [`Keys`]: the keys of the providers of the assistant, in the keychain
//!   of the system ([`Vault`]), or else in a file of their own that only the
//!   user can read.
//!
//! A problem in a file never stops VYRON: the layer that has it is skipped,
//! and the problem is reported.

mod by_hand;
pub mod keys;
pub mod settings;
pub mod state;
mod team;
pub mod terminal_theme;
pub mod theme;

pub use keys::{Drawer, Keys, MemoryVault, NotKept, Place, Safe, SystemVault, Vault, git_id};
pub use settings::{
    AI_LEVELS, AiSettings, Appearance, AutoSave, ClipboardWrite, ComfortSettings, CursorStyle,
    EditorSettings, ExplorerSettings, ExternalAgent, FileNesting, FileSettings, LayoutSettings,
    Loaded, MissionSettings, NeovimSettings, OwnCommand, Paths, Settings, TerminalSettings,
    ToolServer, UpdateChannel, UpdateSettings,
};
pub use state::{
    Agreed, ClosedFile, GitAccount, OpenFile, OpenSplit, OpenTerminal, Session, State, TrustBefore,
    Unknown,
};
pub use team::{SharedProject, TEAM, TeamPlace, keep_put_together, put_together};
pub use terminal_theme::TerminalTheme;
pub use theme::{Color, SYNTAX_NAMES, Theme, ThemeColors, ThemeFile, ThemeKind, ThemeSet};
