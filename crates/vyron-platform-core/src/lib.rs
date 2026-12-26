//! The names the parts of the VYRON platform share.
//!
//! - [`ProjectId`]: which project it is, wherever its folder goes.
//! - [`Changes`]: what a work did to the files, and who did it.
//! - [`DocumentId`]: which open document it is, in a window.
//! - [`TaskId`]: which run of a program it is.
//!
//! A name is added here with the first part that needs it, never in advance.
//! None of them is a right: the trust in a folder is asked, and kept, by its
//! path alone.

mod changes;
mod document_id;
mod project_id;
mod task_id;

pub use changes::{By, Change, Changes, What};
pub use document_id::{DocumentId, DocumentIds};
pub use project_id::{NotAnId, ProjectId};
pub use task_id::TaskId;
