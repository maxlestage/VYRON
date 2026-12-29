//! What the panels of VYRON keep and work out without the workbench: the
//! changes and branches of Git and its history, the tabs of the terminal,
//! the sessions of the debugger; and what some windows of the workbench
//! read or run: the cells of a notebook ([`ipynb`]), the requests of a
//! `.http` file sent ([`http`]), the answers of the model read by the AI
//! tools ([`assist`]), a bug report made ready ([`bug_report`]), the server
//! of the live preview ([`live`]), what the search by meaning finds
//! ([`meaning`]), what the person accepts of the changes of the agent,
//! written in the background ([`writing`]). The workbench drives them and draws
//! them in its window.

pub mod agent;
pub mod ai;
pub mod ai_context;
pub mod assist;
pub mod brought;
pub mod bug_report;
pub mod changes;
mod copying;
pub mod debug;
pub mod debug_launch;
pub mod extensions;
pub mod external;
pub mod git;
pub mod git_history;
pub mod health;
pub mod http;
pub mod ipynb;
pub mod live;
pub mod meaning;
pub mod mission;
pub mod models_compare;
pub mod notebook;
pub mod noted;
pub mod ollama;
pub mod own;
pub mod sent;
pub mod solutions;
pub mod talk;
pub mod team;
pub mod terminal;
pub mod terminal_look;
pub mod verdict;
pub mod workspaces;
pub mod writing;

#[cfg(test)]
#[path = "../../vyron-panel/tests/stage/mod.rs"]
mod stage;
