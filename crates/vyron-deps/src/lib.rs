//! Dependency Guardian: the dependencies of a project, read from its
//! manifests and lock files, and — only when asked — checked online: the
//! latest version of each in its registry (crates.io, npm, PyPI, the Go
//! proxy), and the known vulnerabilities of the version used, from OSV
//! (osv.dev, the open database of Google and the ecosystems).
//!
//! Reading needs no network; checking sends the names and versions of the
//! dependencies, and nothing else, to those services. [`sbom`] writes them
//! as a software bill of materials (CycloneDX).

pub mod licence;
pub mod packages;
pub mod sbom;
pub mod scan;
pub mod version;
pub mod whole;

pub use scan::scan;
pub use version::{Behind, Version, behind};
pub use whole::{Kept, Part, Whole, whole};

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Where a dependency comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Ecosystem {
    /// Rust: crates.io.
    Cargo,
    /// JavaScript: the npm registry.
    Npm,
    /// Python: PyPI.
    PyPI,
    /// Go modules.
    Go,
    /// Packages of Rythme. No database lists their flaws: they are named,
    /// not checked.
    Rythme,
}

impl Ecosystem {
    /// Its name, as people say it.
    pub fn name(self) -> &'static str {
        match self {
            Ecosystem::Cargo => "Cargo",
            Ecosystem::Npm => "npm",
            Ecosystem::PyPI => "PyPI",
            Ecosystem::Go => "Go",
            Ecosystem::Rythme => "Rythme",
        }
    }

    /// Whether its packages can be checked online.
    pub fn is_checked(self) -> bool {
        self.osv().is_some()
    }

    /// Its name in OSV, when OSV knows it.
    fn osv(self) -> Option<&'static str> {
        Some(match self {
            Ecosystem::Cargo => "crates.io",
            Ecosystem::Npm => "npm",
            Ecosystem::PyPI => "PyPI",
            Ecosystem::Go => "Go",
            Ecosystem::Rythme => return None,
        })
    }
}

/// A dependency, as a manifest names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    /// Where it comes from.
    pub ecosystem: Ecosystem,
    /// Its name in the registry.
    pub name: String,
    /// The version asked: `^1.2`, `>=2.0`, `v1.8.0`.
    pub wanted: String,
    /// The version really used, from the lock file, when there is one.
    pub resolved: Option<String>,
    /// Only for development, tests or builds.
    pub dev: bool,
    /// The manifest that names it.
    pub manifest: PathBuf,
    /// The line of the manifest (from 0).
    pub line: usize,
}

impl Dependency {
    /// The version to compare: the one used, else the one asked.
    pub fn version(&self) -> &str {
        self.resolved.as_deref().unwrap_or(&self.wanted)
    }

    /// The version used, when it is known.
    pub fn used(&self) -> Option<Used> {
        Some(used(self.ecosystem, &self.name, self.resolved.as_ref()?))
    }

    /// How it is known online.
    pub fn key(&self) -> (Ecosystem, String) {
        (self.ecosystem, self.name.clone())
    }
}

/// A known vulnerability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advisory {
    /// `GHSA-…`, `RUSTSEC-…`, `PYSEC-…`.
    pub id: String,
    /// What it is, in a sentence.
    pub summary: String,
    /// `CRITICAL`, `HIGH`, `MODERATE`, `LOW`, when said.
    pub severity: Option<String>,
    /// The versions that fix it, from the oldest.
    pub fixed: Vec<String>,
    /// Its other names: the same vulnerability in another database
    /// (`RUSTSEC-…` for `GHSA-…`, `CVE-…`).
    pub aliases: Vec<String>,
}

impl Advisory {
    /// The fix for a version: the first one after it that keeps its API
    /// (`0.8.6` for `0.8.5`, not `0.9.3`), else the first one after it.
    pub fn fix_for(&self, used: &str) -> Option<&str> {
        let used = version::Version::parse(used)?;
        let after: Vec<(&str, version::Version)> = self
            .fixed
            .iter()
            .filter_map(|f| Some((f.as_str(), version::Version::parse(f)?)))
            .filter(|(_, v)| *v > used)
            .collect();
        after
            .iter()
            .filter(|(_, v)| v.breaking_part() == used.breaking_part())
            .min_by(|a, b| a.1.cmp(&b.1))
            .or_else(|| after.iter().min_by(|a, b| a.1.cmp(&b.1)))
            .map(|(f, _)| *f)
    }

    /// The page of the vulnerability.
    pub fn url(&self) -> String {
        format!("https://osv.dev/vulnerability/{}", self.id)
    }
}

/// The addresses of the services (others in the tests).
#[derive(Debug, Clone)]
pub struct Sources {
    /// crates.io's API.
    pub crates: String,
    /// The npm registry.
    pub npm: String,
    /// PyPI's JSON API.
    pub pypi: String,
    /// The Go module proxy.
    pub go: String,
    /// OSV's API.
    pub osv: String,
}

impl Default for Sources {
    fn default() -> Self {
        Sources {
            crates: "https://crates.io/api/v1/crates".into(),
            npm: "https://registry.npmjs.org".into(),
            pypi: "https://pypi.org/pypi".into(),
            go: "https://proxy.golang.org".into(),
            osv: "https://api.osv.dev/v1".into(),
        }
    }
}

/// A version of a package: what OSV is asked about.
pub type Used = (Ecosystem, String, String);

/// A name as its registry compares it: for PyPI, `Web_Kit` is `web-kit`.
pub(crate) fn same_name(ecosystem: Ecosystem, name: &str) -> String {
    match ecosystem {
        Ecosystem::PyPI => scan::normalize(name),
        _ => name.to_owned(),
    }
}

/// A version of a package, whatever the way its name is written.
pub fn used(ecosystem: Ecosystem, name: &str, version: &str) -> Used {
    (ecosystem, same_name(ecosystem, name), version.to_owned())
}

/// The versions used by a project, each once: those of the dependencies its
/// manifests name, then those of the other packages it is made of.
pub fn all_used(deps: &[Dependency], whole: &Whole) -> Vec<Used> {
    let mut seen = HashSet::new();
    deps.iter()
        .filter(|d| d.ecosystem.is_checked())
        .filter_map(Dependency::used)
        .chain(whole.others(deps).filter_map(|i| whole.parts[i].used()))
        .filter(|k| seen.insert(k.clone()))
        .collect()
}

/// What the check found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Findings {
    /// The latest version of each dependency.
    pub latest: HashMap<(Ecosystem, String), String>,
    /// The vulnerabilities of each (ecosystem, name, version used).
    pub advisories: HashMap<(Ecosystem, String, String), Vec<Advisory>>,
    /// What OSV says of the versions used that is no vulnerability: nobody
    /// maintains the package any more.
    pub unmaintained: HashMap<Used, Vec<Advisory>>,
    /// Whether OSV answered about every version used: if not, no advisory
    /// does not mean no vulnerability.
    pub vulnerabilities_checked: bool,
    /// They are only to be asked about again: the check was kept, and it is
    /// old, or was about other versions. Nothing failed.
    pub ask_again: bool,
    /// What could not be checked.
    pub errors: Vec<String>,
}

impl Findings {
    /// The vulnerabilities of a dependency.
    pub fn advisories_of(&self, d: &Dependency) -> &[Advisory] {
        self.of(d.used())
    }

    /// The vulnerabilities of a package the project is made of.
    pub fn advisories_in(&self, part: &Part) -> &[Advisory] {
        self.of(part.used())
    }

    fn of(&self, used: Option<Used>) -> &[Advisory] {
        used.and_then(|k| self.advisories.get(&k))
            .map_or(&[], Vec::as_slice)
    }

    /// What says that nobody maintains a version of a package any more.
    pub fn unmaintained_of(&self, used: Option<Used>) -> &[Advisory] {
        used.and_then(|k| self.unmaintained.get(&k))
            .map_or(&[], Vec::as_slice)
    }

    /// The packages with a known vulnerability that no manifest names, with
    /// their place in the project.
    pub fn flawed_others<'a>(
        &'a self,
        deps: &[Dependency],
        whole: &'a Whole,
    ) -> impl Iterator<Item = (usize, &'a Part)> {
        whole
            .others(deps)
            .map(|i| (i, &whole.parts[i]))
            .filter(|(_, part)| !self.advisories_in(part).is_empty())
    }

    /// The latest version of a dependency, when known.
    pub fn latest_of(&self, d: &Dependency) -> Option<&str> {
        self.latest.get(&d.key()).map(String::as_str)
    }
}

/// Who asks, after `VYRON/<version>`: registries want to know.
const ASKING: &str = "Dependency Guardian (https://github.com/maxlestage/VYRON)";

fn agent() -> ureq::Agent {
    vyron_net::Client::new(vyron_net::Wait::Within(Duration::from_secs(20)))
        .named(ASKING)
        .agent()
}

fn get_json(agent: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    let mut response = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))?;
    if status == 404 {
        return Ok(serde_json::Value::Null);
    }
    if status >= 400 {
        return Err(format!("{url}: HTTP {status}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("{url}: {e}"))
}

/// A module path as the Go proxy wants it: capitals become `!` and the
/// letter.
fn go_escape(module: &str) -> String {
    let mut out = String::with_capacity(module.len());
    for c in module.chars() {
        if c.is_ascii_uppercase() {
            out.push('!');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Escapes a name for a path of a URL (`@scope/name` keeps its `@`).
fn path_part(name: &str) -> String {
    let mut out = String::new();
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The latest version of a package in its registry: stable when there is
/// one.
fn latest(
    agent: &ureq::Agent,
    s: &Sources,
    eco: Ecosystem,
    name: &str,
) -> Result<Option<String>, String> {
    let str_at = |v: &serde_json::Value, path: &[&str]| {
        path.iter()
            .try_fold(v, |v, k| v.get(k))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    Ok(match eco {
        Ecosystem::Cargo => {
            let v = get_json(agent, &format!("{}/{}", s.crates, path_part(name)))?;
            str_at(&v, &["crate", "max_stable_version"])
                .or_else(|| str_at(&v, &["crate", "max_version"]))
        }
        Ecosystem::Npm => {
            let v = get_json(
                agent,
                &format!("{}/{}/latest", s.npm, path_part(name).replace("%2F", "/")),
            )?;
            str_at(&v, &["version"])
        }
        Ecosystem::PyPI => {
            let v = get_json(agent, &format!("{}/{}/json", s.pypi, path_part(name)))?;
            str_at(&v, &["info", "version"])
        }
        Ecosystem::Go => {
            let v = get_json(agent, &format!("{}/{}/@latest", s.go, go_escape(name)))?;
            str_at(&v, &["Version"])
        }
        Ecosystem::Rythme => None,
    })
}

/// Runs `job` on each item, eight at a time, until `cancel` is set.
fn each<T: Sync, R: Send>(
    items: &[T],
    cancel: &AtomicBool,
    job: impl Fn(&T) -> R + Sync,
) -> Vec<Option<R>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<R>>> =
        items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..8.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= items.len() || cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let r = job(&items[i]);
                    if let Ok(mut slot) = results[i].lock() {
                        *slot = Some(r);
                    }
                }
            });
        }
    });
    results
        .into_iter()
        .map(|m| m.into_inner().ok().flatten())
        .collect()
}

/// Whether OSV's entry only tells that a package is not maintained any
/// more, or something as harmless to know: RustSec lists that too.
fn is_a_notice(v: &serde_json::Value) -> bool {
    let affected = v.get("affected").and_then(|a| a.as_array());
    let mut said = affected.into_iter().flatten().map(|a| {
        a.get("database_specific")
            .and_then(|d| d.get("informational"))
            .and_then(|i| i.as_str())
    });
    let first = said.next().flatten();
    matches!(first, Some("unmaintained" | "notice")) && said.all(|s| s == first)
}

/// The details of a vulnerability: its summary, severity and fixes for
/// one package.
fn advisory(v: &serde_json::Value, eco: Ecosystem, name: &str) -> Advisory {
    let id = v
        .get("id")
        .and_then(|i| i.as_str())
        .unwrap_or_default()
        .to_owned();
    let summary = v
        .get("summary")
        .and_then(|s| s.as_str())
        .or_else(|| {
            v.get("details")
                .and_then(|d| d.as_str())
                .and_then(|d| d.lines().find(|l| !l.trim().is_empty()))
        })
        .unwrap_or_default()
        .trim()
        .to_owned();
    let severity = v
        .get("database_specific")
        .and_then(|d| d.get("severity"))
        .and_then(|s| s.as_str())
        .map(|s| s.to_ascii_uppercase());
    let mut fixed = Vec::new();
    for affected in v
        .get("affected")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
    {
        let package = affected.get("package");
        let same = package
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .is_some_and(|n| same_name(eco, n) == same_name(eco, name))
            && package
                .and_then(|p| p.get("ecosystem"))
                .and_then(|e| e.as_str())
                == eco.osv();
        if !same {
            continue;
        }
        for range in affected
            .get("ranges")
            .and_then(|r| r.as_array())
            .into_iter()
            .flatten()
        {
            for event in range
                .get("events")
                .and_then(|e| e.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(f) = event.get("fixed").and_then(|f| f.as_str())
                    && !fixed.iter().any(|x| x == f)
                {
                    fixed.push(f.to_owned());
                }
            }
        }
    }
    sort_versions(&mut fixed);
    let aliases = v
        .get("aliases")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(String::from))
        .collect();
    Advisory {
        id,
        summary,
        severity,
        fixed,
        aliases,
    }
}

/// From the oldest version to the newest.
fn sort_versions(list: &mut [String]) {
    list.sort_by(
        |a, b| match (version::Version::parse(a), version::Version::parse(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => a.cmp(b),
        },
    );
}

/// Each vulnerability once: of the same one under several names, the one
/// that says how serious it is, then the most severe first.
fn merge(mut list: Vec<Advisory>) -> Vec<Advisory> {
    list.sort_by_key(|a| a.severity.is_none());
    let mut kept: Vec<Advisory> = Vec::new();
    for a in list {
        let same = kept.iter_mut().find(|k| {
            k.aliases.contains(&a.id)
                || a.aliases.contains(&k.id)
                || k.aliases.iter().any(|x| a.aliases.contains(x))
        });
        match same {
            Some(k) => {
                for f in a.fixed {
                    if !k.fixed.contains(&f) {
                        k.fixed.push(f);
                    }
                }
                sort_versions(&mut k.fixed);
                if k.summary.is_empty() {
                    k.summary = a.summary;
                }
            }
            None => kept.push(a),
        }
    }
    let rank = |s: Option<&str>| match s {
        Some("CRITICAL") => 0,
        Some("HIGH") => 1,
        Some("MODERATE" | "MEDIUM") => 2,
        Some("LOW") => 3,
        _ => 4,
    };
    kept.sort_by_key(|a| rank(a.severity.as_deref()));
    kept
}

/// Checks the dependencies online: their latest versions, and the known
/// vulnerabilities of the versions used, those of the packages they bring
/// (`whole`) included. Blocks: run it on a thread.
pub fn check(
    deps: &[Dependency],
    whole: &Whole,
    sources: &Sources,
    cancel: &AtomicBool,
) -> Findings {
    let agent = agent();
    let mut findings = Findings::default();
    let used = all_used(deps, whole);
    let deps: Vec<&Dependency> = deps.iter().filter(|d| d.ecosystem.is_checked()).collect();
    // Each package once.
    let mut seen = HashSet::new();
    let packages: Vec<(Ecosystem, String)> = deps
        .iter()
        .map(|d| d.key())
        .filter(|k| seen.insert(k.clone()))
        .collect();
    for (k, r) in packages.iter().zip(each(&packages, cancel, |(eco, name)| {
        latest(&agent, sources, *eco, name)
    })) {
        match r {
            Some(Ok(Some(v))) => {
                findings.latest.insert(k.clone(), v);
            }
            Some(Err(e)) => findings.errors.push(e),
            _ => {}
        }
    }
    // The versions used, each once, asked to OSV in one request.
    if used.is_empty() || cancel.load(Ordering::Relaxed) {
        return findings;
    }
    let mut ids: Vec<Vec<String>> = vec![Vec::new(); used.len()];
    for (chunk_index, chunk) in used.chunks(500).enumerate() {
        let queries: Vec<serde_json::Value> = chunk
            .iter()
            .map(|(eco, name, version)| {
                serde_json::json!({
                    "package": { "name": name, "ecosystem": eco.osv() },
                    "version": version,
                })
            })
            .collect();
        let url = format!("{}/querybatch", sources.osv);
        let answer = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .send(serde_json::json!({ "queries": queries }).to_string());
        let mut response = match answer {
            Ok(r) if r.status().as_u16() < 400 => r,
            Ok(r) => {
                findings
                    .errors
                    .push(format!("{url}: HTTP {}", r.status().as_u16()));
                return findings;
            }
            Err(e) => {
                findings.errors.push(format!("{url}: {e}"));
                return findings;
            }
        };
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        // One result for each version asked; else it is not an answer.
        let Some(results) = json
            .get("results")
            .and_then(|r| r.as_array())
            .filter(|r| r.len() == chunk.len())
        else {
            findings
                .errors
                .push(format!("{url}: not the answer expected"));
            return findings;
        };
        for (i, result) in results.iter().enumerate() {
            for v in result
                .get("vulns")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(id) = v.get("id").and_then(|i| i.as_str()) {
                    ids[chunk_index * 500 + i].push(id.to_owned());
                }
            }
        }
    }
    findings.vulnerabilities_checked = true;
    // The details of each vulnerability, once.
    let mut seen = HashSet::new();
    let all: Vec<String> = ids
        .iter()
        .flatten()
        .filter(|id| seen.insert((*id).clone()))
        .take(200)
        .cloned()
        .collect();
    let details: HashMap<String, serde_json::Value> = all
        .iter()
        .zip(each(&all, cancel, |id| {
            get_json(&agent, &format!("{}/vulns/{}", sources.osv, path_part(id)))
        }))
        .filter_map(|(id, r)| Some((id.clone(), r?.ok()?)))
        .collect();
    for (key, ids) in used.into_iter().zip(ids) {
        if ids.is_empty() {
            continue;
        }
        let (notices, ids): (Vec<_>, Vec<_>) = ids
            .iter()
            .partition(|id| details.get(*id).is_some_and(is_a_notice));
        let read = |ids: Vec<&String>| {
            ids.into_iter()
                .map(|id| match details.get(id) {
                    Some(v) => advisory(v, key.0, &key.1),
                    None => Advisory {
                        id: id.clone(),
                        summary: String::new(),
                        severity: None,
                        fixed: Vec::new(),
                        aliases: Vec::new(),
                    },
                })
                .collect::<Vec<_>>()
        };
        let (notices, flaws) = (merge(read(notices)), merge(read(ids)));
        if !notices.is_empty() {
            findings.unmaintained.insert(key.clone(), notices);
        }
        if !flaws.is_empty() {
            findings.advisories.insert(key, flaws);
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advisory(id: &str, severity: Option<&str>, fixed: &[&str], aliases: &[&str]) -> Advisory {
        Advisory {
            id: id.into(),
            summary: String::new(),
            severity: severity.map(String::from),
            fixed: fixed.iter().map(|f| f.to_string()).collect(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        }
    }

    #[test]
    fn one_vulnerability_under_two_names_is_shown_once() {
        let list = merge(vec![
            advisory(
                "RUSTSEC-2023-0001",
                None,
                &["1.18.4"],
                &["GHSA-7rrj-xr53-82p7"],
            ),
            advisory("GHSA-4q83-7cq4-p6wg", Some("LOW"), &[], &[]),
            advisory(
                "GHSA-7rrj-xr53-82p7",
                Some("MODERATE"),
                &["1.20.3"],
                &["RUSTSEC-2023-0001"],
            ),
        ]);
        let ids: Vec<&str> = list.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["GHSA-7rrj-xr53-82p7", "GHSA-4q83-7cq4-p6wg"]);
        assert_eq!(list[0].fixed, ["1.18.4", "1.20.3"]);
    }

    #[test]
    fn the_fix_is_the_one_that_keeps_the_api() {
        let a = advisory("X", None, &["0.8.6", "0.9.3", "0.10.1"], &[]);
        assert_eq!(a.fix_for("0.8.5"), Some("0.8.6"));
        assert_eq!(a.fix_for("0.9.0"), Some("0.9.3"));
        assert_eq!(a.fix_for("0.9.5"), Some("0.10.1"));
        assert_eq!(a.fix_for("0.10.1"), None);
        let a = advisory("Y", None, &["1.18.5", "1.20.4", "1.24.2"], &[]);
        assert_eq!(a.fix_for("1.20.0"), Some("1.20.4"));
    }
    use std::io::{BufRead, BufReader, Read, Write};

    /// A small server that answers like the registries and OSV.
    fn server() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut first = String::new();
                    reader.read_line(&mut first).unwrap();
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                            length = v.trim().parse().unwrap();
                        }
                        if line == "\r\n" || line.is_empty() {
                            break;
                        }
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let path = first
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .to_owned();
                    log.lock()
                        .unwrap()
                        .push(format!("{path} {}", String::from_utf8_lossy(&body)));
                    let (status, answer) = match path.as_str() {
                        "/crates/serde" => (200, r#"{"crate":{"max_stable_version":"1.0.228","max_version":"1.1.0-rc.1"}}"#.to_owned()),
                        "/npm/@types%2Fnode/latest" | "/npm/@types/node/latest" => (200, r#"{"version":"22.10.1"}"#.into()),
                        "/pypi/requests/json" => (200, r#"{"info":{"version":"2.32.3"}}"#.into()),
                        "/go/github.com/!burnt!sushi/toml/@latest" => (200, r#"{"Version":"v1.4.0"}"#.into()),
                        "/osv/querybatch" => (200, r#"{"results":[{},{"vulns":[{"id":"GHSA-9wx4-h78v-vm56"}]},{}]}"#.into()),
                        "/osv/vulns/GHSA-9wx4-h78v-vm56" => (200, r#"{"id":"GHSA-9wx4-h78v-vm56","summary":"Requests leaks Proxy-Authorization","database_specific":{"severity":"moderate"},"affected":[{"package":{"name":"requests","ecosystem":"PyPI"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"2.32.0"}]}]}]}"#.into()),
                        _ => (404, "{}".into()),
                    };
                    let mut stream = stream;
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                        answer.len()
                    );
                });
            }
        });
        (address, seen)
    }

    fn dep(eco: Ecosystem, name: &str, resolved: Option<&str>) -> Dependency {
        Dependency {
            ecosystem: eco,
            name: name.into(),
            wanted: "1".into(),
            resolved: resolved.map(String::from),
            dev: false,
            manifest: PathBuf::new(),
            line: 0,
        }
    }

    #[test]
    fn checks_versions_and_vulnerabilities_online() {
        let (address, seen) = server();
        let sources = Sources {
            crates: format!("{address}/crates"),
            npm: format!("{address}/npm"),
            pypi: format!("{address}/pypi"),
            go: format!("{address}/go"),
            osv: format!("{address}/osv"),
        };
        let deps = [
            dep(Ecosystem::Cargo, "serde", Some("1.0.200")),
            dep(Ecosystem::PyPI, "requests", Some("2.31.0")),
            dep(Ecosystem::Npm, "@types/node", None),
            dep(Ecosystem::Go, "github.com/BurntSushi/toml", Some("v1.3.2")),
            dep(Ecosystem::Cargo, "serde", Some("1.0.200")),
            dep(Ecosystem::Cargo, "nowhere", None),
        ];
        let f = check(&deps, &Whole::default(), &sources, &AtomicBool::new(false));
        assert_eq!(f.latest_of(&deps[0]), Some("1.0.228"));
        assert_eq!(f.latest_of(&deps[1]), Some("2.32.3"));
        assert_eq!(f.latest_of(&deps[2]), Some("22.10.1"));
        assert_eq!(f.latest_of(&deps[3]), Some("v1.4.0"));
        assert_eq!(f.latest_of(&deps[5]), None);
        assert!(f.errors.is_empty(), "{:?}", f.errors);
        assert!(f.vulnerabilities_checked);
        assert!(f.advisories_of(&deps[0]).is_empty());
        let a = f.advisories_of(&deps[1]);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].summary, "Requests leaks Proxy-Authorization");
        assert_eq!(a[0].severity.as_deref(), Some("MODERATE"));
        assert_eq!(a[0].fixed, ["2.32.0"]);
        assert_eq!(
            a[0].url(),
            "https://osv.dev/vulnerability/GHSA-9wx4-h78v-vm56"
        );
        // Only the names and versions went out: serde once, the three used
        // versions in one batch.
        let seen = seen.lock().unwrap();
        assert_eq!(
            seen.iter()
                .filter(|s| s.starts_with("/crates/serde "))
                .count(),
            1
        );
        let batch = seen
            .iter()
            .find(|s| s.starts_with("/osv/querybatch"))
            .unwrap();
        assert!(
            batch.contains(r#""ecosystem":"crates.io""#) && batch.contains(r#""version":"2.31.0""#),
            "{batch}"
        );
        assert!(!batch.contains("@types/node"), "no version used, no query");
    }

    /// The packages the dependencies bring are asked about too, not those
    /// taken from an address: their names may be private.
    #[test]
    fn what_the_dependencies_bring_is_checked_too() {
        let (address, seen) = server();
        let sources = Sources {
            pypi: format!("{address}/pypi"),
            osv: format!("{address}/osv"),
            ..Sources::default()
        };
        let part = |name: &str, version: &str, origin: Option<&str>| Part {
            ecosystem: Ecosystem::PyPI,
            name: name.into(),
            version: Some(version.into()),
            wanted: None,
            dev: false,
            file: PathBuf::new(),
            licence: None,
            digest: None,
            origin: origin.map(str::to_owned),
            brings: Vec::new(),
        };
        let deps = [dep(Ecosystem::PyPI, "Web_Kit", Some("1.0"))];
        let whole = Whole {
            parts: vec![
                part("web-kit", "1.0", None),
                part("requests", "2.31.0", None),
                part("leaf", "3.0", None),
                part("ours", "0.1", Some("https://example.com/ours")),
            ],
            short: Vec::new(),
        };
        let f = check(&deps, &whole, &sources, &AtomicBool::new(false));
        assert!(f.vulnerabilities_checked, "{:?}", f.errors);
        let flawed: Vec<usize> = f.flawed_others(&deps, &whole).map(|(i, _)| i).collect();
        assert_eq!(flawed, [1]);
        assert_eq!(f.advisories_in(&whole.parts[1])[0].fixed, ["2.32.0"]);
        assert!(f.advisories_of(&deps[0]).is_empty());
        let seen = seen.lock().unwrap();
        let batch = seen
            .iter()
            .find(|s| s.starts_with("/osv/querybatch"))
            .unwrap();
        assert_eq!(batch.matches("web-kit").count(), 1, "{batch}");
        assert!(!batch.contains("ours"), "{batch}");
        // Only the packages named are looked for in their registry.
        assert!(!seen.iter().any(|s| s.starts_with("/pypi/leaf")));
    }

    /// RustSec lists the packages nobody maintains with the flaws: it is
    /// good to know, and no flaw.
    #[test]
    fn a_package_nobody_maintains_is_no_vulnerability() {
        let entry = |said: &[serde_json::Value]| {
            let affected: Vec<_> = said
                .iter()
                .map(|s| serde_json::json!({ "database_specific": { "informational": s } }))
                .collect();
            serde_json::json!({ "id": "RUSTSEC-0000-0001", "affected": affected })
        };
        let none = serde_json::Value::Null;
        assert!(is_a_notice(&entry(&["unmaintained".into()])));
        assert!(is_a_notice(&entry(&["notice".into(), "notice".into()])));
        assert!(!is_a_notice(&entry(&["unsound".into()])));
        assert!(!is_a_notice(&entry(std::slice::from_ref(&none))));
        assert!(!is_a_notice(&entry(&["unmaintained".into(), none])));
        assert!(!is_a_notice(&entry(&[])));
        assert!(!is_a_notice(&serde_json::json!({})));
    }

    #[test]
    fn vulnerabilities_nobody_answered_about_are_not_said_checked() {
        let (address, _) = server();
        // OSV cannot be found; then it answers about three versions, not one.
        for osv in ["nowhere", "osv"] {
            let sources = Sources {
                crates: format!("{address}/crates"),
                osv: format!("{address}/{osv}"),
                ..Sources::default()
            };
            let deps = [dep(Ecosystem::Cargo, "serde", Some("1.0.200"))];
            let f = check(&deps, &Whole::default(), &sources, &AtomicBool::new(false));
            assert_eq!(f.latest_of(&deps[0]), Some("1.0.228"));
            assert!(!f.vulnerabilities_checked, "{osv}");
            assert_eq!(f.errors.len(), 1, "{osv}: {:?}", f.errors);
            // Without a version used, there is nothing to ask.
            let deps = [dep(Ecosystem::Cargo, "serde", None)];
            let f = check(&deps, &Whole::default(), &sources, &AtomicBool::new(false));
            assert!(!f.vulnerabilities_checked && f.errors.is_empty());
        }
    }

    #[test]
    fn cancelled_checks_stop() {
        let deps = [dep(Ecosystem::Cargo, "serde", Some("1.0.0"))];
        let sources = Sources {
            crates: "http://127.0.0.1:9/never".into(),
            ..Sources::default()
        };
        let f = check(&deps, &Whole::default(), &sources, &AtomicBool::new(true));
        assert!(f.latest.is_empty() && f.advisories.is_empty());
        assert_eq!(
            go_escape("github.com/BurntSushi/toml"),
            "github.com/!burnt!sushi/toml"
        );
        assert_eq!(path_part("@types/node"), "@types%2Fnode");
    }
}
