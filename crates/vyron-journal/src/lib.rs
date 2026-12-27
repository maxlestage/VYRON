//! What the AI did in the projects of the person, and what they answered.
//!
//! One [`Book`] keeps the lines in a SQLite file, one after the other. Each
//! has a number and a seal, made of its words and of the seal of the line
//! before: a line changed, taken out or added later no longer fits, and
//! [`Book::check`] says which. The number and the seal of the last one are
//! kept beside the file: lines cut at the end show too.
//!
//! What it does not stop: a program with the rights of the person, written to
//! make the whole chain again. Nothing on their own computer could.
//!
//! The lines stay until the person erases them, all at once, and the erasure
//! is the first line of what follows. Secrets are masked here, before they
//! are written: no caller can forget it.

mod book;
mod entry;
mod scribe;
mod writer;

pub use book::{Book, Check, Erased, Fault, Search, Trouble};
pub use entry::{Entry, Line, What, Who, now};
pub use scribe::Scribe;
pub use writer::{Told, Writer};
