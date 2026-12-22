//! The domains of the workbench (B-03 of the roadmap 3.0): each keeps the
//! state of its part of VYRON, runs its commands, takes what its work found
//! and draws its windows, so that the workbench assembles domains instead
//! of holding everything itself.

pub mod ai;
pub mod app;
pub mod config;
pub mod documents;
pub mod editing;
pub mod everyday;
pub mod explorer;
pub mod git;
pub mod guard;
pub mod language;
pub mod layout;
pub mod navigation;
pub mod project;
pub mod running;
pub mod security;
pub mod studios;
pub mod tabs;
pub mod understand;
