//! The text engine of VYRON, written for VYRON.
//!
//! - [`Rope`]: the text, as a balanced and persistent tree: every edit and
//!   every lookup of a line costs `O(log n)`, even on huge files.
//! - [`Buffer`]: a document being edited: its selection, the editing commands
//!   (typing, smart indentation, words, lines…) and its history (undo, redo).
//!
//! The buffer also edits whole lines (comment, duplicate, move, delete) and
//! replaces many ranges in one step, for search and replace.

pub mod buffer;
pub mod columns;
pub mod grow;
pub mod lists;
pub mod rope;

pub use buffer::{Buffer, Case, Indent, Selection, TextVersion};
pub use rope::Rope;
