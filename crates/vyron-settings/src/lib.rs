//! The settings of VYRON.
//!
//! - [`Settings`]: every setting, read from TOML files in layers: the
//!   defaults, then the file of the user, then the `.vyron/settings.toml` of
//!   the project. A layer only writes what it changes.
//! - [`vscode`]: Visual Studio Code's `settings.json`, read as a layer.
//! - [`theme`]: the themes, the built-in ones and those of the user.
//! - [`State`]: what VYRON remembers between two launches (recent folders).
//!
//! A problem in a file never stops VYRON: the layer that has it is skipped,
//! and the problem is reported.

pub mod settings;
pub mod state;
pub mod theme;
pub mod vscode;

pub use settings::{
    Appearance, EditorSettings, ExplorerSettings, FileNesting, FileSettings, LayoutSettings,
    Loaded, NeovimSettings, Paths, Settings, VsCodeSettings,
};
pub use state::State;
pub use theme::{Color, Theme, ThemeColors, ThemeKind, ThemeSet};
