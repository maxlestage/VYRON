//! The names the parts of the VYRON platform share.
//!
//! - [`ProjectId`]: which project it is, wherever its folder goes.
//! - [`ArtifactId`]: which files a project made they are.
//! - [`Changes`]: what a work did to the files, and who did it.
//! - [`DocumentId`]: which open document it is, in a window.
//! - [`TaskId`]: which run of a program it is.
//! - [`PersonId`], [`DeviceId`], [`TeamId`], [`WorkspaceId`], [`ServerId`]: who,
//!   with whom and on what, when several people work through a server.
//! - [`permission`]: what an agent or a tool may do, and when the person is
//!   asked.
//!
//! A name is added here with the first part that needs it, never in advance.
//! No identity is a right: the trust in a folder is asked, and kept, by its
//! path alone.

mod artifact_id;
mod changes;
mod document_id;
mod people;
pub mod permission;
mod project_id;
mod task_id;

pub use artifact_id::ArtifactId;
pub use changes::{By, Change, Changes, What};
pub use document_id::{DocumentId, DocumentIds};
pub use people::{DeviceId, JobId, PersonId, ServerId, TeamId, WorkspaceId};
pub use project_id::{NotAnId, ProjectId};
pub use task_id::TaskId;
