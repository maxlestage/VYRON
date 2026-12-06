//! Build Flow: a Rust build as it went — each crate on a line of time,
//! what it waited for, what it let start, and the critical path: the chain
//! of crates that decided how long the build took. Read from the timing
//! report Cargo writes with `--timings`.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// What a unit of the build is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A library.
    Lib,
    /// A build script, compiled.
    BuildScript,
    /// A build script, run.
    RunBuildScript,
    /// A program, a test, an example, a benchmark.
    Bin,
}

/// A unit of the build: a crate compiled, or a build script.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// Its number in the report.
    pub id: usize,
    /// The name of its package.
    pub name: String,
    /// Its version.
    pub version: String,
    /// What it is, as Cargo says it: empty for a library, `build-script`,
    /// `app "bin"`…
    pub target: String,
    /// What it is.
    pub kind: Kind,
    /// When it started, in seconds from the start of the build.
    pub start: f64,
    /// How long it took.
    pub duration: f64,
    /// When the crates that use it could start, its metadata ready
    /// (pipelining); none when unknown.
    pub frontend: Option<f64>,
    /// The units it let start when it ended.
    pub unblocked: Vec<usize>,
    /// The units it let start when its metadata was ready.
    pub unblocked_rmeta: Vec<usize>,
    /// Its features.
    pub features: Vec<String>,
}

impl Unit {
    /// When it ended.
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }

    /// Its name and what it is: `render (build script)`.
    pub fn label(&self) -> String {
        let target = self.target.trim();
        if target.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({target})", self.name)
        }
    }
}

/// How many units were running and waiting at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Concurrency {
    /// Seconds from the start.
    pub t: f64,
    /// Units compiling.
    pub active: usize,
    /// Units ready, waiting for a free job.
    pub waiting: usize,
    /// Units waiting for their dependencies.
    pub inactive: usize,
}

/// A build, from its report.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    /// Its units, in the order they started.
    pub units: Vec<Unit>,
    /// Units running and waiting along the build.
    pub concurrency: Vec<Concurrency>,
    /// The use of the processor along the build: seconds, percent.
    pub cpu: Vec<(f64, f64)>,
    /// How long it took.
    pub total: f64,
    /// The profile: `dev`, `release`…
    pub profile: String,
    /// How many jobs Cargo ran at once.
    pub jobs: Option<usize>,
    /// The version of the compiler.
    pub rustc: String,
    /// Where the report is.
    pub path: PathBuf,
}

#[derive(Deserialize)]
struct RawUnit {
    i: usize,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    target: String,
    #[serde(default)]
    mode: String,
    start: f64,
    duration: f64,
    #[serde(default)]
    rmeta_time: Option<f64>,
    #[serde(default, alias = "unlocked_units")]
    unblocked_units: Vec<usize>,
    #[serde(default, alias = "unlocked_rmeta_units")]
    unblocked_rmeta_units: Vec<usize>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    sections: Option<Vec<(String, Section)>>,
}

#[derive(Deserialize)]
struct Section {
    end: f64,
}

/// The JSON given to a constant of the script of the report.
fn constant<'a>(html: &'a str, name: &str) -> Option<&'a str> {
    let at = html.find(&format!("const {name} = "))? + name.len() + 9;
    let rest = &html[at..];
    let end = rest.find(";\n").or_else(|| rest.find(';'))?;
    Some(rest[..end].trim())
}

/// A line of the summary table of the report: what follows `label`.
fn summary(text: &str, label: &str) -> Option<String> {
    let at = text.find(label)? + label.len();
    // In the same cell, or the next one.
    text[at..]
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

/// The text of the report without its tags, a line per cell.
fn text_of(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                tag = true;
                out.push('\n');
            }
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// Reads a report of `cargo build --timings`.
pub fn parse(html: &str, path: &Path) -> Result<Report, String> {
    let units = constant(html, "UNIT_DATA").ok_or("UNIT_DATA")?;
    let units: Vec<RawUnit> = serde_json::from_str(units).map_err(|e| e.to_string())?;
    let mut units: Vec<Unit> = units
        .into_iter()
        .map(|u| {
            let target = u.target.trim().to_owned();
            let kind = if u.mode == "run-custom-build" || target.ends_with("(run)") {
                Kind::RunBuildScript
            } else if target.starts_with("build-script") {
                Kind::BuildScript
            } else if target.is_empty() || target == "lib" {
                Kind::Lib
            } else {
                Kind::Bin
            };
            let frontend = u.rmeta_time.or_else(|| {
                u.sections?
                    .iter()
                    .find(|(name, _)| name == "frontend")
                    .map(|(_, s)| s.end)
            });
            Unit {
                id: u.i,
                name: u.name,
                version: u.version,
                target,
                kind,
                start: u.start,
                duration: u.duration,
                frontend,
                unblocked: u.unblocked_units,
                unblocked_rmeta: u.unblocked_rmeta_units,
                features: u.features,
            }
        })
        .collect();
    units.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    let concurrency = constant(html, "CONCURRENCY_DATA")
        .and_then(|j| serde_json::from_str(j).ok())
        .unwrap_or_default();
    let cpu = constant(html, "CPU_USAGE")
        .and_then(|j| serde_json::from_str(j).ok())
        .unwrap_or_default();
    let total = constant(html, "DURATION")
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0)
        .max(units.iter().map(Unit::end).fold(0.0, f64::max));
    let text = text_of(html);
    let jobs = summary(&text, "jobs=").and_then(|j| {
        j.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    });
    Ok(Report {
        units,
        concurrency,
        cpu,
        total,
        profile: summary(&text, "Profile:").unwrap_or_default(),
        jobs,
        rustc: summary(&text, "rustc:").unwrap_or_default(),
        path: path.to_path_buf(),
    })
}

/// Reads the report at `path`.
pub fn load(path: &Path) -> Result<Report, String> {
    let html = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse(&html, path)
}

impl Report {
    /// The unit with this number.
    pub fn unit(&self, id: usize) -> Option<&Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    /// The unit that let `id` start: the last of what it waited for.
    pub fn released_by(&self, id: usize) -> Option<&Unit> {
        // When it let it start: at its end, or when its metadata was ready.
        let at = |u: &Unit| {
            if u.unblocked.contains(&id) {
                Some(u.end())
            } else if u.unblocked_rmeta.contains(&id) {
                Some(u.start + u.frontend.unwrap_or(u.duration))
            } else {
                None
            }
        };
        self.units
            .iter()
            .filter_map(|u| Some((u, at(u)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(u, _)| u)
    }

    /// When `id` could start: when what it waited for let it; from the
    /// start of the build when it waited for nothing.
    pub fn ready_at(&self, id: usize) -> f64 {
        let Some(before) = self.released_by(id) else {
            return 0.0;
        };
        if before.unblocked.contains(&id) {
            before.end()
        } else {
            before.start + before.frontend.unwrap_or(before.duration)
        }
    }

    /// How long `id` waited for a free job once it could start.
    pub fn queued(&self, id: usize) -> f64 {
        self.unit(id)
            .map_or(0.0, |u| (u.start - self.ready_at(id)).max(0.0))
    }

    /// The units `id` let start.
    pub fn unblocks(&self, id: usize) -> Vec<&Unit> {
        let Some(unit) = self.unit(id) else {
            return Vec::new();
        };
        unit.unblocked
            .iter()
            .chain(&unit.unblocked_rmeta)
            .filter_map(|i| self.unit(*i))
            .collect()
    }

    /// The chain that led to `id`, the first one first, `id` last.
    pub fn chain_to(&self, id: usize) -> Vec<usize> {
        let mut chain = vec![id];
        let mut at = id;
        while let Some(before) = self.released_by(at) {
            if chain.contains(&before.id) {
                break;
            }
            chain.push(before.id);
            at = before.id;
        }
        chain.reverse();
        chain
    }

    /// The critical path: the chain that led to the unit that ended last.
    /// Shorten it, and the build is shorter.
    pub fn critical_path(&self) -> Vec<usize> {
        self.units
            .iter()
            .max_by(|a, b| a.end().total_cmp(&b.end()))
            .map(|last| self.chain_to(last.id))
            .unwrap_or_default()
    }

    /// The units that were compiled; the others were up to date.
    pub fn compiled(&self) -> usize {
        self.units.iter().filter(|u| u.duration > 0.0).count()
    }

    /// The most units at once.
    pub fn peak_concurrency(&self) -> usize {
        self.concurrency.iter().map(|c| c.active).max().unwrap_or(0)
    }

    /// On average, how many units were compiling at once.
    pub fn average_concurrency(&self) -> f64 {
        if self.total <= 0.0 {
            return 0.0;
        }
        self.units.iter().map(|u| u.duration).sum::<f64>() / self.total
    }

    /// The units that took the longest, the longest first.
    pub fn slowest(&self, n: usize) -> Vec<&Unit> {
        let mut units: Vec<&Unit> = self.units.iter().filter(|u| u.duration > 0.0).collect();
        units.sort_by(|a, b| b.duration.total_cmp(&a.duration));
        units.truncate(n);
        units
    }

    /// What could make the build shorter.
    pub fn hints(&self) -> Vec<Hint> {
        let mut hints = Vec::new();
        if self.total < 0.5 || self.compiled() == 0 {
            return hints;
        }
        let path = self.critical_path();
        // The heaviest crates of the critical path: split them.
        let mut on_path: Vec<&Unit> = path
            .iter()
            .filter_map(|i| self.unit(*i))
            .filter(|u| u.kind == Kind::Lib && u.duration >= self.total * 0.2)
            .collect();
        on_path.sort_by(|a, b| b.duration.total_cmp(&a.duration));
        for unit in on_path.into_iter().take(2) {
            let waiting = self.waiting_on(unit.id);
            hints.push(Hint::Split {
                unit: unit.id,
                share: unit.duration / self.total,
                waiting,
            });
        }
        // Their code generation, when it is most of their time.
        let codegen: f64 = path
            .iter()
            .filter_map(|i| self.unit(*i))
            .filter_map(|u| u.frontend.map(|f| u.duration - f))
            .sum();
        if codegen > self.total * 0.4 {
            hints.push(Hint::Codegen {
                share: codegen / self.total,
            });
        }
        // Build scripts.
        let scripts: f64 = self
            .units
            .iter()
            .filter(|u| matches!(u.kind, Kind::BuildScript | Kind::RunBuildScript))
            .map(|u| u.duration)
            .sum();
        if scripts > self.total * 0.15 {
            hints.push(Hint::BuildScripts {
                seconds: scripts,
                count: self
                    .units
                    .iter()
                    .filter(|u| u.kind == Kind::RunBuildScript && u.duration > 0.0)
                    .count(),
            });
        }
        // The jobs were not all busy.
        if let Some(jobs) = self.jobs
            && jobs > 1
            && self.compiled() > jobs
        {
            let used = self.average_concurrency() / jobs as f64;
            if used < 0.5 {
                hints.push(Hint::Idle { used, jobs });
            }
        }
        hints
    }

    /// How many units waited for `id`, directly or not.
    pub fn waiting_on(&self, id: usize) -> usize {
        let mut seen = vec![id];
        let mut i = 0;
        while i < seen.len() {
            for next in self.unblocks(seen[i]) {
                if !seen.contains(&next.id) {
                    seen.push(next.id);
                }
            }
            i += 1;
        }
        seen.len() - 1
    }
}

/// A way to make the build shorter.
#[derive(Debug, Clone, PartialEq)]
pub enum Hint {
    /// A crate of the critical path takes a large share of the build:
    /// split, it could be compiled in parallel.
    Split {
        /// The crate.
        unit: usize,
        /// Its share of the build, from 0 to 1.
        share: f64,
        /// How many units waited for it.
        waiting: usize,
    },
    /// Generating the code is most of the critical path.
    Codegen {
        /// Its share of the build, from 0 to 1.
        share: f64,
    },
    /// Build scripts take a large share.
    BuildScripts {
        /// The time they took, in seconds.
        seconds: f64,
        /// How many ran.
        count: usize,
    },
    /// The jobs of Cargo were mostly idle: the crates wait for each other.
    Idle {
        /// How busy they were, from 0 to 1.
        used: f64,
        /// How many there were.
        jobs: usize,
    },
}

/// Where the timing reports of a project are: `target/cargo-timings` of
/// the project or of the workspace above it, or of `CARGO_TARGET_DIR`.
pub fn reports_dir(root: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        let dir = PathBuf::from(dir);
        candidates.push(if dir.is_absolute() {
            dir
        } else {
            root.join(dir)
        });
    }
    candidates.extend(root.ancestors().map(|a| a.join("target")));
    candidates
        .into_iter()
        .map(|d| d.join("cargo-timings"))
        .find(|d| d.is_dir())
}

/// The last report written for the project.
pub fn latest(root: &Path) -> Option<PathBuf> {
    let dir = reports_dir(root)?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("cargo-timing-") && n.ends_with(".html"))
        })
        .max_by_key(|p| {
            p.metadata()
                .and_then(|m| m.modified())
                .ok()
                .map(|t| (t, p.clone()))
        })
}

/// The report a build wrote, from what it said: `Timing report saved to …`.
pub fn saved_to(line: &str) -> Option<PathBuf> {
    let at = line.find("Timing report saved to ")? + 23;
    let path = line[at..].trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Whether a project is built with Cargo.
pub fn is_cargo(root: &Path) -> bool {
    root.ancestors().any(|a| a.join("Cargo.toml").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = r#"<html><body>
<table class="my-table summary-table">
<tr><td>Profile:</td><td>dev</td></tr>
<tr><td>Max concurrency:</td><td>3 (jobs=4 ncpu=4)</td></tr>
<tr><td>rustc:</td><td>rustc 1.97.0 (2d8144b78 2026-07-07)</td></tr>
</table>
<script>
DURATION = 6;
const UNIT_DATA = [
  {"i": 0, "name": "app", "version": "0.1.0", "mode": "todo", "target": " app \"bin\"", "features": [], "start": 5.0, "duration": 1.0, "unblocked_units": [], "unblocked_rmeta_units": [], "sections": null},
  {"i": 1, "name": "geometry", "version": "0.1.0", "mode": "todo", "target": "", "features": ["std"], "start": 0.1, "duration": 2.0, "unblocked_units": [], "unblocked_rmeta_units": [3], "sections": [["frontend", {"start": 0.0, "end": 0.5}], ["codegen", {"start": 0.5, "end": 2.0}]]},
  {"i": 2, "name": "parser", "version": "0.1.0", "mode": "todo", "target": "", "features": [], "start": 0.1, "duration": 1.0, "unblocked_units": [0], "unblocked_rmeta_units": [], "sections": null},
  {"i": 3, "name": "render", "version": "0.1.0", "mode": "todo", "target": "", "features": [], "start": 0.6, "duration": 4.4, "unblocked_units": [0], "unblocked_rmeta_units": [], "sections": [["frontend", {"start": 0.0, "end": 1.0}], ["codegen", {"start": 1.0, "end": 4.4}]]},
  {"i": 4, "name": "render", "version": "0.1.0", "mode": "todo", "target": " build-script", "features": [], "start": 0.0, "duration": 0.1, "unblocked_units": [5], "unblocked_rmeta_units": [], "sections": null},
  {"i": 5, "name": "render", "version": "0.1.0", "mode": "run-custom-build", "target": " build-script (run)", "features": [], "start": 0.1, "duration": 0.0, "unblocked_units": [3], "unblocked_rmeta_units": [], "sections": null}
];
const CONCURRENCY_DATA = [
  {"t": 0.1, "active": 3, "waiting": 0, "inactive": 2},
  {"t": 5.0, "active": 1, "waiting": 0, "inactive": 0}
];
const CPU_USAGE = [[0.5, 75.0], [2.0, 99.0]];
const MARGIN = 5;
</script></body></html>"#;

    fn report() -> Report {
        parse(REPORT, Path::new("cargo-timing.html")).unwrap()
    }

    #[test]
    fn reads_the_report_of_cargo() {
        let r = report();
        assert_eq!(r.units.len(), 6);
        assert_eq!(r.units[0].label(), "render (build-script)");
        assert_eq!(r.units[0].kind, Kind::BuildScript);
        assert_eq!(r.unit(5).unwrap().kind, Kind::RunBuildScript);
        assert_eq!(r.unit(0).unwrap().kind, Kind::Bin);
        assert_eq!(r.unit(1).unwrap().kind, Kind::Lib);
        assert_eq!(r.unit(1).unwrap().frontend, Some(0.5));
        assert_eq!(r.unit(1).unwrap().features, ["std"]);
        assert_eq!(r.unit(2).unwrap().frontend, None);
        assert_eq!(r.total, 6.0);
        assert_eq!(r.profile, "dev");
        assert_eq!(r.jobs, Some(4));
        assert_eq!(r.rustc, "rustc 1.97.0 (2d8144b78 2026-07-07)");
        assert_eq!(r.concurrency.len(), 2);
        assert_eq!(r.cpu, [(0.5, 75.0), (2.0, 99.0)]);
        assert_eq!(r.peak_concurrency(), 3);
        assert_eq!(r.compiled(), 5);
        assert!(parse("<html>", Path::new("x")).is_err());
    }

    #[test]
    fn finds_the_critical_path() {
        let r = report();
        // app waited for render (the last to end of what it needed), which
        // waited for its build script and for the metadata of geometry.
        assert_eq!(r.released_by(0).unwrap().id, 3);
        assert_eq!(r.released_by(3).unwrap().id, 1);
        assert_eq!(r.critical_path(), [1, 3, 0]);
        assert_eq!(r.chain_to(2), [2]);
        // render could start when the metadata of geometry was ready.
        assert_eq!(r.ready_at(3), 0.6);
        assert_eq!(r.ready_at(1), 0.0);
        assert!((r.queued(0) - 0.0).abs() < 1e-9);
        assert!((r.queued(1) - 0.1).abs() < 1e-9);
        let unblocked: Vec<usize> = r.unblocks(1).iter().map(|u| u.id).collect();
        assert_eq!(unblocked, [3]);
        assert_eq!(r.waiting_on(1), 2);
        assert_eq!(r.waiting_on(0), 0);
        let slowest: Vec<usize> = r.slowest(2).iter().map(|u| u.id).collect();
        assert_eq!(slowest, [3, 1]);
    }

    #[test]
    fn says_how_to_build_faster() {
        let hints = report().hints();
        assert!(
            hints.contains(&Hint::Split {
                unit: 3,
                share: 4.4 / 6.0,
                waiting: 1
            }),
            "{hints:?}"
        );
        assert!(
            hints.iter().any(|h| matches!(h, Hint::Codegen { .. })),
            "{hints:?}"
        );
        assert!(!hints.iter().any(|h| matches!(h, Hint::BuildScripts { .. })));
        // Nothing compiled: nothing to say.
        let mut fresh = report();
        fresh.units.iter_mut().for_each(|u| u.duration = 0.0);
        assert!(fresh.hints().is_empty());
    }

    #[test]
    fn finds_the_reports() {
        assert_eq!(
            saved_to("      Timing report saved to /p/target/cargo-timings/cargo-timing-1.html"),
            Some(PathBuf::from("/p/target/cargo-timings/cargo-timing-1.html"))
        );
        assert_eq!(saved_to("   Compiling app"), None);
        let root = std::env::temp_dir().join(format!("vyron-flow-{}", std::process::id()));
        let crate_dir = root.join("crates/app");
        let timings = root.join("target/cargo-timings");
        std::fs::create_dir_all(&crate_dir).unwrap();
        std::fs::create_dir_all(&timings).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[workspace]").unwrap();
        std::fs::write(timings.join("cargo-timing.html"), "").unwrap();
        std::fs::write(timings.join("cargo-timing-20260101.html"), "").unwrap();
        assert!(is_cargo(&crate_dir));
        if std::env::var_os("CARGO_TARGET_DIR").is_none() {
            assert_eq!(reports_dir(&crate_dir), Some(timings.clone()));
            assert_eq!(
                latest(&crate_dir),
                Some(timings.join("cargo-timing-20260101.html"))
            );
        }
        std::fs::remove_dir_all(&root).ok();
    }
}
