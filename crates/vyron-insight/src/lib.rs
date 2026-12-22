//! What VYRON learns about a project by reading it.
//!
//! - [`assist`]: what the AI tools read in the answers of the model: the
//!   shell command proposed and what it could break, the findings of a
//!   review, a commit message (AI Shell, AI Review, AI Translate).
//! - [`http`]: the requests of its `.http` files (HTTP client).
//! - [`logs`]: its log files made readable: levels, times, stack traces,
//!   similar messages grouped, followed as they grow (Log Lens).
//! - [`data`]: its CSV and JSON files read as tables, with what each
//!   column holds (Data Viewer).
//! - [`env`]: its `.env` files side by side and the variables its code
//!   reads (Env Inspector).
//! - [`playground`]: a snippet of code run at once, in the language
//!   chosen (Code Playground).
//! - [`colors`]: the colours written in its code, those so close they
//!   should be one, and the text hard to read on its background (Color
//!   Studio).
//! - [`ports`]: the ports listening on this computer, the process behind
//!   each, those of the project, and the ports its files ask for that
//!   something else holds (Port Monitor).

pub mod assist;
pub mod bug_report;
pub mod colors;
pub mod data;
pub mod env;
pub mod http;
pub mod live;
pub mod logs;
pub mod notebook;
pub mod playground;
pub mod ports;
pub mod spell;

use vyron_core::pattern;
