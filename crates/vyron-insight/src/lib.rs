//! What VYRON learns about a project by reading it.
//!
//! - [`assist`]: what the AI tools read in the answers of the model: the
//!   shell command proposed and what it could break, the findings of a
//!   review, a commit message (AI Shell, AI Review, AI Translate).
//! - [`radar`]: the `TODO`, `FIXME`, `HACK` left in the code, with their
//!   age, and the secrets forgotten in it (Code Radar).
//! - [`hotspots`]: the files that are big and change often (Hotspots).
//! - [`graph`]: which file uses which (Project Graph).
//! - [`memory`]: the notes, decisions and warnings of the team, pinned to
//!   the project or to lines of its code (Project Memory).
//! - [`pipeline`]: the jobs of its continuous integration (Visual Pipeline),
//!   and [`runs`]: how they went the last time they ran on GitHub.
//! - [`http`]: the requests of its `.http` files (HTTP client).
//! - [`tours`]: its guided walks through the code (Code Tours).
//! - [`build_flow`]: how its Rust build went, crate by crate, and its
//!   critical path (Build Flow).
//! - [`observatory`]: what one of its commands costs, every process it
//!   starts measured (Performance Observatory).
//! - [`knowledge`]: who knows which part of its code, the files only one
//!   person knows, those nobody still around knows, and its bus factor
//!   (Knowledge Map).
//! - [`logs`]: its log files made readable: levels, times, stack traces,
//!   similar messages grouped, followed as they grow (Log Lens).
//! - [`data`]: its CSV and JSON files read as tables, with what each
//!   column holds (Data Viewer).
//! - [`env`]: its `.env` files side by side and the variables its code
//!   reads (Env Inspector).
//! - [`journal`]: what was done each day, kept on this computer (Work
//!   Journal).
//! - [`playground`]: a snippet of code run at once, in the language
//!   chosen (Code Playground).
//! - [`unicode`]: the characters of its code that are not what they look
//!   like (Unicode Guard).
//! - [`changelog`]: its commits since the last tag sorted into a
//!   changelog, and its next version (Changelog Writer).
//! - [`colors`]: the colours written in its code, those so close they
//!   should be one, and the text hard to read on its background (Color
//!   Studio).
//! - [`ports`]: the ports listening on this computer, the process behind
//!   each, those of the project, and the ports its files ask for that
//!   something else holds (Port Monitor).
//! - [`repo_weight`]: what makes its Git repository heavy, its whole
//!   history counted, and what to do about it (Repo Weight).
//! - [`decoder`]: what a string holds, layer after layer, the claims of a
//!   JSON Web Token, the kind of a hash, the hashes of a text (Decoder).
//! - [`websec`]: what one of its web sites tells browsers about protecting
//!   its visitors: HTTPS, security headers, cookies, CORS, and the
//!   configuration that fixes what is missing (Web Security Check).
//! - [`game`]: its video game: the engine it runs on, its scenes as
//!   trees, its sprites and sounds and those nothing uses, and new games
//!   made from templates (Game Studio).
//! - [`security`]: the weaknesses of its own code, each with its CWE and
//!   its category of the OWASP Top 10, and a score (Security Scanner).
//! - [`seclab`]: one of its web sites visited inside its origin, every
//!   answer read for what it gives away or forgets, the files that should
//!   never be public asked for, its session tokens measured (Security Lab).
//! - [`models`]: its AI model files read without running them, whether
//!   loading one would run code, the memory a model needs, and new model
//!   projects made from templates (Model Studio).
//! - [`ml_data`]: its training datasets checked: shape, faults, personal
//!   data, examples shared with the validation set (Model Studio).
//! - [`ml_runs`]: the curves of its training runs and what they say
//!   (Model Studio).
//! - [`test_radar`]: its tests run, read as they pass and kept run after
//!   run: what broke, what is slow, what is flaky (Test Radar).

pub mod assist;
pub mod brief;
pub mod bug_report;
pub mod build_flow;
pub mod changelog;
pub mod colors;
pub mod data;
pub mod decoder;
pub mod env;
pub mod game;
pub mod graph;
pub mod health;
pub mod hotspots;
pub mod http;
pub mod journal;
pub mod knowledge;
pub mod live;
pub mod logs;
pub mod memory;
pub mod ml_data;
pub mod ml_runs;
pub mod models;
pub mod notebook;
pub mod observatory;
pub mod pipeline;
pub mod playground;
pub mod ports;
pub mod radar;
pub mod release;
pub mod repo_weight;
pub mod runs;
pub mod seclab;
pub mod secret_history;
pub mod secrets;
pub mod security;
pub mod spell;
pub mod test_radar;
pub mod threat;
pub mod toolkit;
pub mod tours;
pub mod unicode;
pub mod websec;

use std::path::{Path, PathBuf};
use vyron_core::pattern;

/// Where `root` is in the repository at `repo`: `crates/app` for a project
/// opened in a folder of the repository, empty for its root. Links in the
/// paths (`/var` and `/private/var` on macOS) are followed.
pub(crate) fn inside(root: &Path, repo: &Path) -> PathBuf {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(root)
        .strip_prefix(canon(repo))
        .map(Path::to_path_buf)
        .unwrap_or_default()
}
