//! The shared foundations of VYRON.
//!
//! Every other crate builds on these pieces:
//!
//! - [`checks`]: what a step of a workflow asks of an extension;
//! - [`command`]: the commands of the application and their identifiers;
//! - [`shortcut`]: keyboard shortcuts, parsed from text such as `Mod+Shift+P`;
//! - [`i18n`]: the languages of the interface (French, English, Spanish);
//! - [`language`]: the programming language of a file, from its name;
//! - [`log`]: the log of the application, shown in the Output panel;
//! - [`pattern`]: the regular expressions written in VYRON's code, compiled;
//! - [`severity`]: how much a finding matters (review, threat model, health
//!   of the project);
//! - [`short`]: a long text cut to be shown;
//! - [`process`]: where a program of the computer is, and how to stop one
//!   with all it started;
//! - [`go`]: what a file of Go says of itself, for the debugger and the
//!   terminal;
//! - [`python`]: the Python of a project, for the notebooks and the debugger;
//! - [`messages`]: the messages of language servers and debuggers, framed;
//! - [`csv`]: CSV read as rows of cells;
//! - [`crash`]: the report written when VYRON panics;
//! - [`safe_file`]: the files VYRON keeps for itself, written so that a cut
//!   never loses them.

pub mod checks;
pub mod command;
pub mod crash;
pub mod csv;
pub mod emmet;
pub mod facile;
mod folded;
pub mod go;
pub mod i18n;
pub mod json;
pub mod language;
pub mod links;
pub mod log;
pub mod messages;
pub mod origin;
pub mod paths;
pub mod pattern;
mod plain;
pub mod process;
pub mod python;
pub mod regex_lab;
pub mod ruff;
pub mod rust;
pub mod rythme;
pub mod safe_file;
pub mod script;
pub mod search;
pub mod severity;
pub mod shfmt;
pub mod short;
pub mod shortcut;
pub mod snippet;
pub mod steps;
pub mod tags;

pub use command::CommandId;
pub use folded::folded;
pub use i18n::{Locale, Strings};
pub use language::Language;
pub use shortcut::Shortcut;

/// The name of the application.
pub const NAME: &str = "VYRON";

/// The motto of the application.
pub const TAGLINE: &str = "The IDE that understands your code.";

/// The version of the application, from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
