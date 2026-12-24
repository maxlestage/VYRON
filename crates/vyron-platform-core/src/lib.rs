//! The names the parts of the VYRON platform share.
//!
//! - [`ProjectId`]: which project it is, wherever its folder goes.
//!
//! A name is added here with the first part that needs it, never in advance.
//! None of them is a right: the trust in a folder is asked, and kept, by its
//! path alone.

mod project_id;

pub use project_id::{NotAnId, ProjectId};
