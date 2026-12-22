//! What VYRON learns about a project by reading it.
//!
//! - [`assist`]: what the AI tools read in the answers of the model: the
//!   shell command proposed and what it could break, the findings of a
//!   review, a commit message (AI Shell, AI Review, AI Translate).

pub mod assist;
pub mod bug_report;
pub mod live;
pub mod notebook;
