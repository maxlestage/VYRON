//! The files of VYRON.
//!
//! - [`text`]: from bytes to text and back: UTF-8 (with or without BOM),
//!   UTF-16, line endings, binary files.
//! - [`io`]: reading a text file within a size limit, saving atomically.
//! - [`copies`]: what the agent changes or deletes, kept to be found again.
//! - [`door`]: the one way to write in a project, that gives what was done.
//! - [`inside`]: whether a path stays in the project.
//! - [`away`]: the files of an online project that were not downloaded.
//! - [`tree`]: the folders of a project, as the explorer shows them.
//! - [`exclude`]: the names hidden from the explorer.
//! - [`nesting`]: files shown under others (`Cargo.lock` under `Cargo.toml`).
//! - [`ops`]: create, rename, put in the trash, for the explorer.
//! - [`projects`]: which project a folder is, once it was moved too.
//! - [`stamp`]: what the disk said of a file, to know that it changed.
//! - [`tasks`]: what a project knows how to do (build, test, run), to run
//!   in the terminal.
//! - [`worker`]: a thread that does all of this away from the interface,
//!   which never waits for the disk.

pub mod away;
pub mod copies;
mod document_at;
pub mod door;
pub mod editorconfig;
pub mod exclude;
pub mod history;
pub mod inside;
pub mod io;
pub mod made_of;
pub mod nesting;
pub mod ops;
pub mod path_filter;
mod private;
pub mod project;
pub mod projects;
pub mod stamp;
pub mod tasks;
pub mod text;

pub mod toolchain;
pub mod tree;
pub mod worker;

pub use away::Away;
pub use document_at::DocumentAt;
pub use door::{Door, is_protected};
pub use encoding_rs;
pub use exclude::Exclude;
pub use io::{ReadError, read_bytes, read_text, read_text_as, write_atomic};
pub use nesting::Nesting;
pub use path_filter::PathFilter;
pub use private::is_private;
pub use stamp::Stamp;
pub use text::{Decoded, Encoding, LineEnding};
pub use tree::{Entry, FileTree, Folder};
pub use vyron_editor::TextVersion;
pub use vyron_platform_core::{By, Change, Changes, DocumentId, DocumentIds, What};
pub use worker::{Request, Response, Worker};
