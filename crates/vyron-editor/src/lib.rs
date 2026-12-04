//! The text engine of VYRON, written for VYRON.
//!
//! - [`Rope`]: the text, as a balanced and persistent tree: every edit and
//!   every lookup of a line costs `O(log n)`, even on huge files.
//! - [`Buffer`]: a document being edited: its selection, the editing commands
//!   (typing, smart indentation, words, lines…) and its history (undo, redo).
//!
//! Phase 1 lays these foundations; phase 2 brings syntax highlighting, several
//! carets, search and replace, and folding.

pub mod buffer;
pub mod rope;

pub use buffer::{Buffer, Indent, Selection};
pub use rope::Rope;
