//! The interface of VYRON.
//!
//! A [`Workbench`] holds everything open in a window: the project, the
//! documents, the panels, the settings. [`Workbench::ui`] draws it with egui
//! and handles what happened; the application only gives it a window.

pub mod agent;
pub mod ai;
mod ai_context;
mod ai_edit;
pub mod ai_job;
pub mod ai_tools;
pub(crate) mod autosave;
mod bookmarks;
pub mod build_flow;
pub mod changelog_writer;
pub(crate) mod chrome;
pub mod code_playground;
pub mod color_studio;
mod conflict;
pub mod data_viewer;
pub mod database_studio;
pub mod database_tools;
pub mod debug;
pub mod decoder;
pub(crate) mod disk;
pub mod document;
pub mod editor;
mod emmet;
pub mod env_inspector;
mod extensions;
pub(crate) mod files;
pub mod find;
pub mod fold;
pub mod game_studio;
pub mod git;
pub mod guardian;
pub mod guide;
pub mod highlight;
pub mod hotspots;
pub mod http;
pub mod icons;
pub mod inlay;
pub(crate) mod inline;
mod json_tools;
pub mod keys;
pub mod knowledge;
mod links;
pub mod log_lens;
pub mod logo;
pub mod look;
pub mod lsp;
pub mod markdown;
pub mod matching;
pub mod memory;
pub mod modal;
pub mod model_studio;
pub(crate) mod nav;
pub(crate) mod nvim;
pub(crate) mod nvim_view;
pub mod observatory;
pub(crate) mod ollama;
pub mod outline;
pub mod palette;
pub mod pipeline;
pub mod port_monitor;
pub mod project;
pub mod project_graph;
pub mod radar;
pub mod regex_lab;
pub mod repo_weight;
pub mod secret_history;
pub mod security_lab;
pub mod security_scanner;
pub mod security_toolkit;
pub mod semantic;
pub(crate) mod session;
mod snippets;
pub mod spell;
pub(crate) mod split;
pub mod symbol_marks;
pub(crate) mod tasks;
pub mod terminal;
pub mod test_radar;
pub mod threat_model;
pub mod timeline;
pub mod tours;
pub mod unicode_guard;
pub mod view;
pub mod web_security;
pub mod work_journal;
pub mod workbench;
pub mod workspaces;
pub mod wrap;

pub use document::Document;
pub use workbench::{
    Answer, BottomView, Confirm, Dialogs, LeftView, NoDialogs, Options, RightView, Workbench,
};
