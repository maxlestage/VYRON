//! What VYRON understands of a project by reading it: its code, its
//! history, its team, and what was done on it.
//!
//! - [`health`]: what weighs on the health of the project, brought
//!   together and ranked, and its score (Project Health).
//! - [`change`]: a change before its commit or its merge: the hot spots
//!   and the code nobody knows any more it touches, its tests, and what the
//!   score would become.
//! - [`hotspots`]: the files that are big and change often (Hotspots).
//! - [`knowledge`]: who knows which part of its code, the files only one
//!   person knows, those nobody still around knows, and its bus factor
//!   (Knowledge Map).
//! - [`graph`]: which file uses which (Project Graph).
//! - [`architecture`]: its parts, what would make them simpler, and what a
//!   change would give.
//! - [`symbols`]: where each function, type and constant is defined.
//! - [`code`]: which function uses which, and which test tries it.
//! - [`radar`]: the `TODO`, `FIXME`, `HACK` left in the code, with their
//!   age, and the secrets forgotten in it (Code Radar).
//! - [`test_radar`]: its tests run, read as they pass and kept run after
//!   run: what broke, what is slow, what is flaky (Test Radar).
//! - [`bats`]: the tests of the scripts of a shell, which Test Radar and the
//!   agent run.
//! - [`brief`]: the project summed up for the model: its facts, each with
//!   where it comes from.
//! - [`memory`]: the notes, decisions and warnings of the team, pinned to
//!   the project or to lines of its code (Project Memory).
//! - [`tours`]: its guided walks through the code (Code Tours).
//! - [`journal`]: what was done each day, kept on this computer (Work
//!   Journal).
//! - [`pipeline`]: the jobs of its continuous integration (Visual Pipeline),
//!   and [`pipeline::log`]: what one of them said on its server.
//! - [`ci`]: the files of every service of continuous integration, in one
//!   list: those Visual Pipeline reads, those the agent asks about.
//! - [`builds`]: its builds in any language: what each one said is wrong and
//!   where, how long it took, what changed since (Build Center).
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

pub mod architecture;
pub mod aside;
pub mod bats;
pub mod brief;
pub mod build_flow;
pub mod builds;
pub mod change;
pub mod changelog;
pub mod ci;
pub mod code;
pub mod costs;
pub mod covered;
mod go;
pub mod graph;
pub mod habits;
pub mod health;
pub mod health_days;
pub mod hotspots;
pub mod journal;
pub mod knowledge;
pub mod last_check;
mod lines;
pub mod makers;
pub mod memory;
pub mod next_version;
pub mod observatory;
pub mod past;
pub mod pipeline;
pub mod publishing;
pub mod radar;
pub mod release;
pub mod repo_weight;
pub mod rules;
pub mod signing;
pub mod speeds;
pub mod symbols;
pub mod test_radar;
pub mod tours;
pub mod versions;

/// The name an older VYRON gave to the file that keeps something of the
/// project at `root`. Those of today are named after its identity
/// ([`vyron_filesystem::projects`]).
fn kept_name(root: &std::path::Path, extension: &str) -> String {
    let id = test_radar::fnv(root.as_os_str().as_encoded_bytes());
    format!("{id:016x}.{extension}")
}

use std::path::{Path, PathBuf};
use vyron_core::pattern;

/// Where `root` is in the repository at `repo`: `crates/app` for a project
/// opened in a folder of the repository, empty for its root. Links in the
/// paths (`/var` and `/private/var` on macOS) are followed.
pub fn inside(root: &Path, repo: &Path) -> PathBuf {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(root)
        .strip_prefix(canon(repo))
        .map(Path::to_path_buf)
        .unwrap_or_default()
}
