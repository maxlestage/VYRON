//! What VYRON understands of a project by reading it: its code, its
//! history, its team, and what was done on it.
//!
//! - [`memory`]: the notes, decisions and warnings of the team, pinned to
//!   the project or to lines of its code (Project Memory).
//! - [`tours`]: its guided walks through the code (Code Tours).
//! - [`journal`]: what was done each day, kept on this computer (Work
//!   Journal).
//! - [`pipeline`]: the jobs of its continuous integration (Visual Pipeline),
//!   and [`runs`]: how they went the last time they ran on GitHub.
//! - [`build_flow`]: how its Rust build went, crate by crate, and its
//!   critical path (Build Flow).
//! - [`observatory`]: what one of its commands costs, every process it
//!   starts measured (Performance Observatory).
//! - [`repo_weight`]: what makes its Git repository heavy, its whole
//!   history counted, and what to do about it (Repo Weight).
//! - [`changelog`]: its commits since the last tag sorted into a
//!   changelog, and its next version (Changelog Writer).
//! - [`release`]: the notes of a release, written from the commits since
//!   the version before it.

pub mod build_flow;
pub mod changelog;
pub mod journal;
pub mod memory;
pub mod observatory;
pub mod pipeline;
pub mod release;
pub mod repo_weight;
pub mod runs;
pub mod tours;

use vyron_core::pattern;
