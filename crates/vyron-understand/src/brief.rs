//! What the tools of the project tell the AI: the hot spots, who knows the
//! code, what uses what, the tests, the dependencies, the history. Short
//! plain text, for a model, about the whole project or about one file.
//!
//! The summaries are made from what each tool already finds; [`gather`]
//! runs the tools, and blocks: Git can take seconds on a long history.

use crate::graph::Graph;
use crate::health::{Health, Kind};
use crate::hotspots::Hotspots;
use crate::knowledge::Knowledge;
use crate::test_radar::{Outcome, Run};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_deps::{Advisory, Dependency, Ecosystem, Findings, Whole};
use vyron_filesystem::exclude::Exclude;
use vyron_filesystem::{Away, PathFilter};

/// The most files, people, tests or commits a summary lists.
pub const MOST: usize = 15;

/// The runs of the tests read to tell the unstable ones.
pub const RUNS_READ: usize = 20;

/// What a summary is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fact {
    /// The files that change often and are big (Hotspots).
    Hotspots,
    /// Who knows the code (Knowledge Map).
    Experts,
    /// What uses what (Project Graph).
    Graph,
    /// The tests, the failing and the unstable ones (Test Radar).
    Tests,
    /// The dependencies, and what the Dependency Guardian found.
    Dependencies,
    /// The commits (Git).
    History,
}

/// The path with `/`, as the model reads it.
fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// A date of seconds since 1970, as `2026-12-14`.
fn day(seconds: i64) -> String {
    jiff::Timestamp::from_second(seconds)
        .map(|t| t.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// The hot spots: the files that change most, weighted by their size; for
/// a file, its place among them.
pub fn hotspots(h: &Hotspots, focus: Option<&Path>) -> String {
    if !h.in_git {
        return "The project is not in Git: no history of changes.".into();
    }
    let ranked = h.top(usize::MAX);
    let mut out = String::new();
    if let Some(f) = focus {
        match ranked.iter().position(|x| x.file == f) {
            Some(i) => {
                let x = ranked[i];
                out.push_str(&format!(
                    "{} is hot spot {} of {}: {} commits in {} days, {} lines.{}\n",
                    shown(f),
                    i + 1,
                    ranked.len(),
                    x.commits,
                    h.days,
                    x.lines,
                    if i < MOST {
                        " It changes often: a change there needs care and tests."
                    } else {
                        ""
                    }
                ));
            }
            None => out.push_str(&format!(
                "{} did not change in the last {} days.\n",
                shown(f),
                h.days
            )),
        }
    }
    if ranked.is_empty() {
        out.push_str(&format!(
            "No file of code changed in the last {} days.",
            h.days
        ));
        return out;
    }
    out.push_str(&format!(
        "The files that change most, weighted by their size (last {} days):\n",
        h.days
    ));
    for (i, x) in ranked.iter().take(MOST).enumerate() {
        out.push_str(&format!(
            "{}. {} — {} commits, {} lines\n",
            i + 1,
            shown(&x.file),
            x.commits,
            x.lines
        ));
    }
    out.trim_end().to_owned()
}

/// Who knows the code: for a file, the people and their share of it; for
/// the project, who knows the most, the bus factor and the files only one
/// person knows.
pub fn experts(k: &Knowledge, focus: Option<&Path>) -> String {
    if !k.in_git {
        return "The project is not in Git: nobody is known to have written it.".into();
    }
    if k.no_history {
        return "Git gave no history of the project here: who knows the code is not known.".into();
    }
    let person = |i: usize| {
        let p = &k.people[i];
        let active = if k.active(i) {
            ""
        } else {
            ", no longer active"
        };
        format!("{} (last commit {}{active})", p.name, day(p.last))
    };
    let mut out = String::new();
    if let Some(f) = focus {
        match k.file(f) {
            Some(file) if !file.shares.is_empty() => {
                out.push_str(&format!("Who knows {}:\n", shown(f)));
                for &(p, share) in file.shares.iter().take(MOST) {
                    out.push_str(&format!("- {} — {:.0} %\n", person(p), share * 100.0));
                }
                if file.shares.len() == 1 || file.top() >= crate::knowledge::ALONE {
                    out.push_str(
                        "Mostly one person knows it: ask them, or explain the change well.\n",
                    );
                }
                if k.lost(file) {
                    out.push_str(
                        "Those who knew it are no longer active: its knowledge is lost.\n",
                    );
                }
            }
            _ => out.push_str(&format!("Git knows no author of {}.\n", shown(f))),
        }
    }
    let (bus, leaving) = k.bus_factor();
    out.push_str(&format!(
        "The project: {} people, {} active. Bus factor {bus}{}.\n",
        k.people.len(),
        k.active_count(),
        if leaving.is_empty() {
            String::new()
        } else {
            format!(
                " (if {} left, half the code would be known by nobody)",
                leaving
                    .iter()
                    .map(|&p| k.people[p].name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    ));
    out.push_str("Who knows the most:\n");
    for (i, p) in k.people.iter().enumerate().take(MOST) {
        out.push_str(&format!(
            "- {} — {:.0} % of the code, {} commits\n",
            person(i),
            p.share * 100.0,
            p.commits
        ));
    }
    let islands = k.islands();
    if !islands.is_empty() {
        out.push_str("Files only one person knows:\n");
        for f in islands.iter().take(MOST) {
            if let Some(o) = f.owner() {
                out.push_str(&format!("- {} — {}\n", shown(&f.file), k.people[o].name));
            }
        }
    }
    out.trim_end().to_owned()
}

/// What uses what: for a file, what it uses and what uses it; for the
/// project, the files used most and the circles of imports.
pub fn graph(g: &Graph, focus: Option<&Path>) -> String {
    let name = |i: usize| shown(&g.nodes[i].file);
    let mut used_by: Vec<Vec<usize>> = vec![Vec::new(); g.nodes.len()];
    let mut uses: Vec<Vec<usize>> = vec![Vec::new(); g.nodes.len()];
    for &(a, b) in &g.edges {
        uses[a].push(b);
        used_by[b].push(a);
    }
    let list = |v: &[usize]| {
        let mut names: Vec<String> = v.iter().map(|&i| name(i)).collect();
        names.sort();
        let more = names.len().saturating_sub(MOST);
        names.truncate(MOST);
        let mut s = names.join(", ");
        if more > 0 {
            s.push_str(&format!(" and {more} more"));
        }
        s
    };
    let mut out = String::new();
    if let Some(f) = focus {
        match g.nodes.iter().position(|n| n.file == f) {
            Some(i) => {
                out.push_str(&format!(
                    "{} uses {} file(s){}\n",
                    shown(f),
                    uses[i].len(),
                    if uses[i].is_empty() {
                        ".".to_owned()
                    } else {
                        format!(": {}", list(&uses[i]))
                    }
                ));
                out.push_str(&format!(
                    "{} file(s) use it{}\n",
                    used_by[i].len(),
                    if used_by[i].is_empty() {
                        ".".to_owned()
                    } else {
                        format!(": {}", list(&used_by[i]))
                    }
                ));
                if used_by[i].len() >= 5 {
                    out.push_str(
                        "Many files depend on it: a change of its interface reaches them all.\n",
                    );
                }
            }
            None => out.push_str(&format!("{} is not in the graph of imports.\n", shown(f))),
        }
    }
    out.push_str(&format!(
        "The project: {} files, {} imports between them.\n",
        g.nodes.len(),
        g.edges.len()
    ));
    let mut most: Vec<usize> = (0..g.nodes.len())
        .filter(|&i| !used_by[i].is_empty())
        .collect();
    most.sort_by(|&a, &b| used_by[b].len().cmp(&used_by[a].len()).then(a.cmp(&b)));
    if !most.is_empty() {
        out.push_str("The files used most:\n");
        for &i in most.iter().take(MOST) {
            out.push_str(&format!("- {} — used by {}\n", name(i), used_by[i].len()));
        }
    }
    let cycles = g.cycles();
    if !cycles.is_empty() {
        out.push_str("Circles of imports (a change in one can break the others):\n");
        for c in cycles.iter().take(MOST) {
            out.push_str(&format!("- {}\n", list(c)));
        }
    }
    out.trim_end().to_owned()
}

/// Whether a test is about a file: its suite or its name holds the name of
/// the file without its extension.
fn about(suite: &str, name: &str, focus: &Path) -> bool {
    let Some(stem) = focus.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let stem = stem.to_lowercase();
    if stem.len() < 3 || matches!(stem.as_str(), "lib" | "mod" | "main" | "index") {
        return suite.to_lowercase().contains(&shown(focus).to_lowercase());
    }
    suite.to_lowercase().contains(&stem) || name.to_lowercase().contains(&stem)
}

/// The tests, from the runs kept by Test Radar (oldest first): the last
/// run, the tests failing now, and the unstable ones (passed and failed
/// in the last runs, on the same code or not).
pub fn tests(runs: &[Run], focus: Option<&Path>) -> String {
    let Some(last) = crate::test_radar::now(runs) else {
        return "The tests were never run with Test Radar: nothing is known of them.".into();
    };
    let keep = |suite: &str, name: &str| focus.is_none_or(|f| about(suite, name, f));
    let mut out = format!(
        "Last run {} (`{}`): {} passed, {} failed, {} skipped.\n",
        day(last.at),
        last.command,
        last.count(Outcome::Passed),
        last.count(Outcome::Failed),
        last.count(Outcome::Skipped)
    );
    if let Some(f) = focus {
        out.push_str(&format!("The tests about {}:\n", shown(f)));
    }
    let failing: Vec<_> = last
        .results
        .iter()
        .filter(|r| r.outcome == Outcome::Failed && keep(&r.suite, &r.name))
        .collect();
    if !failing.is_empty() {
        out.push_str("Failing:\n");
        for r in failing.iter().take(MOST) {
            let message = r.message.lines().next().unwrap_or_default();
            out.push_str(&format!("- {} ({}) {message}\n", r.name, r.suite));
        }
    }
    // Passed and failed in the last runs: unstable.
    let recent = &runs[runs.len().saturating_sub(RUNS_READ)..];
    let mut seen: BTreeMap<String, (String, String, usize, usize)> = BTreeMap::new();
    for run in recent {
        for r in &run.results {
            if !keep(&r.suite, &r.name) {
                continue;
            }
            let e = seen
                .entry(r.key())
                .or_insert_with(|| (r.name.clone(), r.suite.clone(), 0, 0));
            match r.outcome {
                Outcome::Passed => e.2 += 1,
                Outcome::Failed => e.3 += 1,
                Outcome::Skipped => {}
            }
        }
    }
    let mut unstable: Vec<_> = seen.values().filter(|e| e.2 > 0 && e.3 > 0).collect();
    unstable.sort_by(|a, b| b.3.cmp(&a.3).then(a.0.cmp(&b.0)));
    if !unstable.is_empty() {
        out.push_str(&format!("Unstable (in the last {} runs):\n", recent.len()));
        for (name, suite, passed, failed) in unstable.iter().take(MOST) {
            out.push_str(&format!(
                "- {name} ({suite}) — passed {passed} times, failed {failed} times\n"
            ));
        }
    }
    let known = seen.len();
    if focus.is_some() && known == 0 {
        out.push_str("No test seems to be about it.\n");
    } else if failing.is_empty() && unstable.is_empty() {
        out.push_str("No test failing, none unstable.\n");
    }
    out.trim_end().to_owned()
}

/// The dependencies the manifests name and, when the Dependency Guardian
/// checked them, those behind or with known vulnerabilities.
/// `whole` is the project with the packages these bring.
pub fn dependencies(
    deps: &[Dependency],
    whole: &Whole,
    findings: Option<&Findings>,
    root: &Path,
) -> String {
    if deps.is_empty() {
        return "No manifest of dependencies (Cargo, npm, Python, Go, Rythme) was found.".into();
    }
    let mut out = String::new();
    let mut by: BTreeMap<String, Vec<&Dependency>> = BTreeMap::new();
    for d in deps {
        let manifest = d.manifest.strip_prefix(root).unwrap_or(&d.manifest);
        by.entry(shown(manifest)).or_default().push(d);
    }
    for (manifest, list) in &by {
        out.push_str(&format!("{manifest} ({}):\n", list[0].ecosystem.name()));
        let mut names: Vec<String> = list
            .iter()
            .map(|d| {
                format!(
                    "{} {}{}",
                    d.name,
                    d.version(),
                    if d.dev { " (dev)" } else { "" }
                )
            })
            .collect();
        names.sort();
        names.dedup();
        out.push_str(&names.join(", "));
        out.push('\n');
    }
    if deps.iter().any(|d| !d.ecosystem.is_checked()) {
        out.push_str(
            "The packages of Rythme are not checked: no database lists their known flaws.\n",
        );
    }
    match findings {
        None => out.push_str(
            "Updates and vulnerabilities not checked: the Dependency Guardian has not run.\n",
        ),
        Some(f) => {
            let mut weak = Vec::new();
            let mut behind = Vec::new();
            let flaw = |package: &str, version: &str, a: &Advisory| {
                format!(
                    "- {package} — {} {}{}{}",
                    a.id,
                    a.severity.as_deref().unwrap_or_default(),
                    if a.summary.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", a.summary)
                    },
                    a.fix_for(version)
                        .map(|v| format!(" (fixed in {v})"))
                        .unwrap_or_default()
                )
            };
            for (i, part) in f.flawed_others(deps, whole) {
                let version = part.version.as_deref().unwrap_or_default();
                let way = whole.brought_by(i).join(" → ");
                let package = if way.is_empty() {
                    format!("{} {version}", part.name)
                } else {
                    format!("{} {version} (brought by {way})", part.name)
                };
                let found = f.advisories_in(part);
                weak.extend(found.iter().map(|a| flaw(&package, version, a)));
            }
            for d in deps {
                let package = format!("{} {}", d.name, d.version());
                let found = f.advisories_of(d);
                weak.extend(found.iter().map(|a| flaw(&package, d.version(), a)));
                if let Some(latest) = f.latest_of(d)
                    && latest != d.version()
                    && vyron_deps::version::Version::parse(latest)
                        > vyron_deps::version::Version::parse(d.version())
                {
                    behind.push(format!("- {} {} → {latest}", d.name, d.version()));
                }
            }
            weak.sort();
            weak.dedup();
            behind.sort();
            behind.dedup();
            if f.ask_again {
                out.push_str(
                    "Vulnerabilities to check again: the last check is old, or versions changed since.\n",
                );
            } else if !f.vulnerabilities_checked {
                out.push_str("Vulnerabilities not checked: the service gave no answer.\n");
            } else if weak.is_empty() {
                out.push_str("No known vulnerability.\n");
            }
            if !weak.is_empty() {
                out.push_str("Known vulnerabilities:\n");
                out.push_str(&weak.join("\n"));
                out.push('\n');
            }
            if !behind.is_empty() {
                out.push_str(&format!("{} behind their latest version:\n", behind.len()));
                for b in behind.iter().take(MOST) {
                    out.push_str(b);
                    out.push('\n');
                }
            }
        }
    }
    out.trim_end().to_owned()
}

/// The health of the project: what to do first, and what it is about.
pub fn health(health: &Health) -> String {
    let mut out = format!(
        "Health: {} out of 100 ({}), {} files read.\n",
        health.score,
        health.grade(),
        health.files
    );
    if !health.in_git {
        out.push_str("The history is not known: this says nothing of it.\n");
    }
    if health.steps.is_empty() {
        out.push_str("Nothing to do first.");
        return out;
    }
    for (i, step) in health.steps.iter().enumerate() {
        let what = match step.kind {
            Kind::Secrets => "Secrets left in the code",
            Kind::Vulnerable => "Dependencies with known flaws",
            Kind::Failing => "Tests that failed in the last run",
            Kind::Lost => "Files that nobody still around knows",
            Kind::Flaky => "Tests that pass and fail on the same code",
            Kind::MaybeSecrets => "Values that may be secrets",
            Kind::Islands => "Files that change often and that one person knows",
            Kind::Hot => "Files that change the most, and are large",
            Kind::Behind => "Dependencies with a newer version",
            Kind::Unchecked => "Dependencies not checked for known flaws",
            Kind::Untested => "The tests were never run by VYRON",
        };
        // What a secret looks like stays with the person.
        let secret = matches!(step.kind, Kind::Secrets | Kind::MaybeSecrets);
        let mut named: Vec<String> = Vec::new();
        for item in &step.items {
            let known: Vec<&str> = item.values.iter().map(String::as_str).collect();
            let known: Vec<&str> = known.into_iter().filter(|v| !v.is_empty()).collect();
            named.push(match secret || known.is_empty() {
                true => item.label.clone(),
                false => format!("{} ({})", item.label, known.join(", ")),
            });
        }
        let more = step.count.saturating_sub(named.len());
        if more > 0 && !named.is_empty() {
            named.push(format!("{more} more"));
        }
        out.push_str(&format!("{}. {what}", i + 1));
        if step.kind != Kind::Untested {
            out.push_str(&format!(" ({})", step.count));
        }
        if !named.is_empty() {
            out.push_str(&format!(": {}", named.join("; ")));
        }
        out.push('\n');
    }
    out.trim_end().to_owned()
}

/// A commit, as [`history`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Its short hash.
    pub short: String,
    /// Who wrote it.
    pub author: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// The first line of its message.
    pub subject: String,
}

/// The last commits, of a file or of the project.
pub fn history(changes: &[Change], focus: Option<&Path>, in_git: bool) -> String {
    if !in_git {
        return "The project is not in Git: no history.".into();
    }
    let what = focus.map_or("the project".to_owned(), shown);
    if changes.is_empty() {
        return format!("No commit of {what}.");
    }
    let mut out = format!("The last commits of {what}, the newest first:\n");
    for c in changes.iter().take(MOST) {
        out.push_str(&format!(
            "- {} {} {} — {}\n",
            day(c.at),
            c.short,
            c.author,
            c.subject
        ));
    }
    let mut authors: Vec<&str> = changes.iter().map(|c| c.author.as_str()).collect();
    authors.sort();
    authors.dedup();
    out.push_str(&format!("{} author(s) in these commits.", authors.len()));
    out
}

/// Where the data of a summary comes from, besides the project.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    /// The runs of the tests kept by Test Radar, oldest first.
    pub runs: Vec<Run>,
    /// What the Dependency Guardian found, when it ran.
    pub findings: Option<Findings>,
    /// Where Test Radar keeps its runs: those of the agent go there too.
    pub history: Option<crate::test_radar::History>,
    /// The files of the project that are only online.
    pub away: Option<Arc<Away>>,
    /// The project is on another computer: this folder is a copy of it.
    pub elsewhere: bool,
    /// The files the person keeps from being changed, by the patterns of their
    /// settings.
    pub read_only: Option<PathFilter>,
}

/// [`Findings`], as a file has them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Found {
    latest: Vec<(Ecosystem, String, String)>,
    advisories: Vec<(Ecosystem, String, String, Vec<Advisory>)>,
    checked: bool,
    again: bool,
}

impl Found {
    /// As a file has them.
    pub fn of(found: &Findings) -> Found {
        let latest = found.latest.iter();
        let advisories = found.advisories.iter();
        Found {
            latest: latest
                .map(|((of, name), version)| (*of, name.clone(), version.clone()))
                .collect(),
            advisories: advisories
                .map(|((of, name, version), all)| (*of, name.clone(), version.clone(), all.clone()))
                .collect(),
            checked: found.vulnerabilities_checked,
            again: found.ask_again,
        }
    }

    /// As the tools read them. What could not be checked is not kept.
    pub fn findings(self) -> Findings {
        let latest = self.latest.into_iter();
        let advisories = self.advisories.into_iter();
        Findings {
            latest: latest.map(|(of, name, v)| ((of, name), v)).collect(),
            advisories: advisories
                .map(|(of, name, version, all)| ((of, name, version), all))
                .collect(),
            vulnerabilities_checked: self.checked,
            ask_again: self.again,
            ..Findings::default()
        }
    }
}

/// Runs the tool of a fact on the project at `root` and sums it up, about
/// the file `focus` (relative to the root) if given. Blocks.
pub fn gather(
    fact: Fact,
    root: &Path,
    exclude: &Exclude,
    focus: Option<&Path>,
    sources: &Sources,
    cancel: &AtomicBool,
) -> String {
    let away = sources.away.as_ref();
    let missing = away.map_or(0, |away| away.missing_from(root));
    if missing == 0 || fact == Fact::Tests {
        return gathered(fact, root, exclude, focus, sources, cancel);
    }
    // Of a file that was not read, "nothing uses it" would be a guess.
    if let Some(f) = focus
        && fact != Fact::Dependencies
        && root.join(f).symlink_metadata().is_err()
        && away.is_some_and(|away| {
            let place = away.folder(root).map(|root| root.join(f));
            place.is_some_and(|place| away.contains(&place))
        })
    {
        return format!(
            "{} is in the project but not on this computer: nothing is known of it here.",
            shown(f)
        );
    }
    let text = gathered(fact, root, exclude, focus, sources, cancel);
    if fact == Fact::History {
        // Git follows a file by its past versions, that may be online only.
        return match text.strip_prefix("No commit of ") {
            Some(what) => format!("The commits are not known on this computer: {what}"),
            None => text,
        };
    }
    let files = match missing {
        1 => "1 file of the project is".to_owned(),
        n => format!("{n} files of the project are"),
    };
    format!("{text}\n{files} not on this computer: this says nothing of them.")
}

/// The same, of the files that are here.
fn gathered(
    fact: Fact,
    root: &Path,
    exclude: &Exclude,
    focus: Option<&Path>,
    sources: &Sources,
    cancel: &AtomicBool,
) -> String {
    match fact {
        Fact::Hotspots => hotspots(&crate::hotspots::scan(root, exclude, 365, cancel), focus),
        Fact::Experts => experts(&crate::knowledge::scan(root, exclude, cancel), focus),
        Fact::Graph => graph(&crate::graph::build(root, exclude, cancel), focus),
        Fact::Tests => tests(&sources.runs, focus),
        Fact::Dependencies => {
            let deps = vyron_deps::scan::scan(root);
            let whole = crate::last_check::made_of(root, &deps);
            dependencies(&deps, &whole, sources.findings.as_ref(), root)
        }
        Fact::History => {
            let Some(repo) = vyron_git::Repo::discover(root) else {
                return history(&[], focus, false);
            };
            let changes: Vec<Change> = match focus {
                Some(f) => repo
                    .file_log(&root.join(f), MOST)
                    .into_iter()
                    .map(|c| Change {
                        short: c.commit.hash.chars().take(8).collect(),
                        author: c.commit.author,
                        at: c.commit.time,
                        subject: c.commit.summary,
                    })
                    .collect(),
                None => repo
                    .log_since(None, MOST)
                    .into_iter()
                    .map(|c| Change {
                        short: c.short,
                        author: c.author,
                        at: c.at,
                        subject: c.subject,
                    })
                    .collect(),
            };
            history(&changes, focus, true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotspots::FileHeat;
    use crate::test_radar::TestResult;
    use std::path::PathBuf;
    use vyron_git::authorship::Contribution;

    const NOW: i64 = 1_797_000_000;
    const DAY: i64 = 86_400;

    fn heat(file: &str, lines: usize, commits: usize) -> FileHeat {
        FileHeat {
            file: PathBuf::from(file),
            lines,
            commits,
        }
    }

    #[test]
    fn the_health_says_what_to_do_first_and_shows_no_secret() {
        let item = |label: &str, values: &[&str]| crate::health::Item {
            label: label.into(),
            values: values.iter().map(|v| (*v).to_owned()).collect(),
            ..Default::default()
        };
        let step = |kind, count, items| crate::health::Step { kind, count, items };
        let mut health = Health {
            steps: vec![
                step(
                    Kind::Secrets,
                    1,
                    vec![item("src/config.rs:12", &["ghp_aB…"])],
                ),
                step(Kind::Failing, 7, vec![item("shop › cart::empty", &[""])]),
                step(Kind::Lost, 1, vec![item("src/old.rs", &["Nora Petit"])]),
                step(Kind::Untested, 1, Vec::new()),
            ],
            score: 72,
            files: 8,
            in_git: true,
            ..Health::default()
        };
        let expected = "Health: 72 out of 100 (C), 8 files read.\n\
            1. Secrets left in the code (1): src/config.rs:12\n\
            2. Tests that failed in the last run (7): shop › cart::empty; 6 more\n\
            3. Files that nobody still around knows (1): src/old.rs (Nora Petit)\n\
            4. The tests were never run by VYRON";
        assert_eq!(super::health(&health), expected);
        (health.steps, health.in_git) = (Vec::new(), false);
        let text = super::health(&health);
        assert!(text.contains("The history is not known"), "{text}");
        assert!(text.ends_with("Nothing to do first."), "{text}");
    }

    #[test]
    fn what_was_found_comes_back_from_a_file_as_it_was() {
        let of = (Ecosystem::Cargo, "serde".to_owned());
        let flaw = Advisory {
            id: "RUSTSEC-0000-0002".into(),
            summary: "A cart may be read by others".into(),
            severity: Some("HIGH".into()),
            fixed: vec!["1.0.2".into()],
            aliases: Vec::new(),
        };
        let found = Findings {
            latest: [(of.clone(), "2.0.0".to_owned())].into(),
            advisories: [((of.0, of.1, "1.0.0".to_owned()), vec![flaw])].into(),
            vulnerabilities_checked: true,
            ask_again: true,
            ..Findings::default()
        };
        let text = serde_json::to_string(&Found::of(&found)).unwrap();
        let back: Found = serde_json::from_str(&text).unwrap();
        assert_eq!(back.findings(), found);
    }

    #[test]
    fn the_hot_spots_and_the_place_of_a_file_among_them() {
        let h = Hotspots {
            files: vec![
                heat("src/cart.rs", 900, 40),
                heat("src/shop.rs", 120, 3),
                heat("src/quiet.rs", 2000, 0),
            ],
            in_git: true,
            days: 365,
        };
        let text = hotspots(&h, Some(Path::new("src/cart.rs")));
        assert!(text.starts_with("src/cart.rs is hot spot 1 of 2: 40 commits in 365 days, 900 lines. It changes often"), "{text}");
        assert!(
            text.contains(
                "1. src/cart.rs — 40 commits, 900 lines\n2. src/shop.rs — 3 commits, 120 lines"
            ),
            "{text}"
        );
        assert!(!text.contains("quiet"), "{text}");
        let text = hotspots(&h, Some(Path::new("src/quiet.rs")));
        assert!(
            text.starts_with("src/quiet.rs did not change in the last 365 days."),
            "{text}"
        );
        let none = Hotspots::default();
        assert!(hotspots(&none, None).contains("not in Git"));
    }

    fn knowledge() -> Knowledge {
        let c = |name: &str, email: &str, ago: i64, file: &str, lines: usize| Contribution {
            name: name.into(),
            email: email.into(),
            when: NOW - ago * DAY,
            files: vec![(PathBuf::from(file), lines, 0)],
        };
        crate::knowledge::build(
            &[
                c("Nora Petit", "nora@example.com", 3, "src/cart.rs", 300),
                c("Nora Petit", "nora@example.com", 10, "src/cart.rs", 200),
                c("Nora Petit", "nora@example.com", 10, "src/shop.rs", 50),
                c("Léo Martin", "leo@example.com", 400, "src/shop.rs", 60),
            ],
            vec![
                (PathBuf::from("src/cart.rs"), 500),
                (PathBuf::from("src/shop.rs"), 110),
            ],
            Path::new(""),
            NOW,
        )
    }

    #[test]
    fn a_brief_says_what_is_not_on_this_computer() {
        let dir = std::env::temp_dir().join(format!("vyron-brief-away-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.py"), "import b\n").unwrap();
        let root = dir.canonicalize().unwrap();
        let files = ["src/b.py", "docs/c.py"].map(std::path::PathBuf::from);
        let list = Away::new(&root, &files, false, |s| std::borrow::Cow::Borrowed(s));
        let sources = Sources {
            away: Some(Arc::new(list)),
            ..Sources::default()
        };
        let told = |fact, focus: Option<&str>, sources: &Sources| {
            let focus = focus.map(Path::new);
            let stop = AtomicBool::new(false);
            gather(fact, &root, &Exclude::default(), focus, sources, &stop)
        };
        let line = "2 files of the project are not on this computer: this says nothing of them.";
        assert!(told(Fact::Graph, None, &sources).ends_with(line));
        assert!(told(Fact::Dependencies, None, &sources).ends_with(line));
        // "Nothing uses it" would be a guess.
        assert_eq!(
            told(Fact::Graph, Some("src/b.py"), &sources),
            "src/b.py is in the project but not on this computer: nothing is known of it here."
        );
        assert!(told(Fact::Graph, Some("src/a.py"), &sources).starts_with("src/a.py uses"));
        assert!(!told(Fact::Graph, None, &Sources::default()).contains("not on this computer"));
        // A history that Git could not read is not one without authors.
        let unread = Knowledge {
            in_git: true,
            no_history: true,
            ..Knowledge::default()
        };
        assert!(experts(&unread, None).contains("is not known"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn who_knows_a_file_and_the_project() {
        let k = knowledge();
        let text = experts(&k, Some(Path::new("src/cart.rs")));
        assert!(
            text.starts_with("Who knows src/cart.rs:\n- Nora Petit (last commit "),
            "{text}"
        );
        assert!(
            text.contains("— 100 %\nMostly one person knows it"),
            "{text}"
        );
        assert!(
            text.contains(
                "The project: 2 people, 1 active. Bus factor 2 (if Nora Petit, Léo Martin left"
            ),
            "{text}"
        );
        assert!(text.contains("- Léo Martin (last commit "), "{text}");
        assert!(text.contains(", no longer active)"), "{text}");
        assert!(
            text.contains("Files only one person knows:\n- src/cart.rs — Nora Petit"),
            "{text}"
        );
        let text = experts(&k, Some(Path::new("src/none.rs")));
        assert!(
            text.starts_with("Git knows no author of src/none.rs."),
            "{text}"
        );
    }

    #[test]
    fn what_uses_a_file_and_the_circles() {
        let node = |f: &str| crate::graph::Node {
            file: PathBuf::from(f),
            lines: 10,
        };
        let g = Graph {
            left_out: 0,
            nodes: vec![node("a.ts"), node("b.ts"), node("c.ts"), node("util.ts")],
            edges: vec![(0, 3), (1, 3), (2, 3), (0, 1), (1, 0)],
        };
        let text = graph(&g, Some(Path::new("util.ts")));
        assert!(
            text.starts_with("util.ts uses 0 file(s).\n3 file(s) use it: a.ts, b.ts, c.ts\n"),
            "{text}"
        );
        assert!(
            text.contains("The project: 4 files, 5 imports between them."),
            "{text}"
        );
        assert!(
            text.contains("The files used most:\n- util.ts — used by 3\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "Circles of imports (a change in one can break the others):\n- a.ts, b.ts"
            ),
            "{text}"
        );
        let text = graph(&g, Some(Path::new("a.ts")));
        assert!(
            text.starts_with("a.ts uses 2 file(s): b.ts, util.ts\n1 file(s) use it: b.ts"),
            "{text}"
        );
    }

    fn run(at: i64, results: &[(&str, &str, Outcome)]) -> Run {
        Run {
            at,
            command: "cargo test".into(),
            results: results
                .iter()
                .map(|(suite, name, outcome)| TestResult {
                    suite: (*suite).into(),
                    name: (*name).into(),
                    outcome: *outcome,
                    ms: None,
                    message: if *outcome == Outcome::Failed {
                        "assertion failed: total == 3\nmore".into()
                    } else {
                        String::new()
                    },
                    shots: Vec::new(),
                })
                .collect(),
            ..Run::default()
        }
    }

    #[test]
    fn the_failing_and_the_unstable_tests() {
        use Outcome::{Failed, Passed};
        let runs = vec![
            run(
                NOW - 2 * DAY,
                &[
                    ("cart", "cart::total_sums", Passed),
                    ("shop", "shop::pays", Passed),
                ],
            ),
            run(
                NOW - DAY,
                &[
                    ("cart", "cart::total_sums", Failed),
                    ("shop", "shop::pays", Passed),
                ],
            ),
            run(
                NOW,
                &[
                    ("cart", "cart::total_sums", Passed),
                    ("shop", "shop::pays", Failed),
                ],
            ),
        ];
        let text = tests(&runs, None);
        assert!(
            text.contains("(`cargo test`): 1 passed, 1 failed, 0 skipped."),
            "{text}"
        );
        assert!(
            text.contains("Failing:\n- shop::pays (shop) assertion failed: total == 3\n"),
            "{text}"
        );
        assert!(text.contains("Unstable (in the last 3 runs):\n- cart::total_sums (cart) — passed 2 times, failed 1 times\n- shop::pays (shop) — passed 2 times, failed 1 times"), "{text}");
        let text = tests(&runs, Some(Path::new("src/cart.rs")));
        assert!(
            text.contains("The tests about src/cart.rs:\nUnstable"),
            "{text}"
        );
        assert!(!text.contains("shop::pays"), "{text}");
        let text = tests(&runs, Some(Path::new("src/other.rs")));
        assert!(text.ends_with("No test seems to be about it."), "{text}");
        assert!(tests(&[], None).contains("never run"));
    }

    #[test]
    fn the_dependencies_and_what_the_guardian_found() {
        let dep = |name: &str, resolved: &str, dev: bool| Dependency {
            ecosystem: vyron_deps::Ecosystem::Cargo,
            name: name.into(),
            wanted: "1".into(),
            resolved: Some(resolved.into()),
            dev,
            manifest: PathBuf::from("/p/Cargo.toml"),
            line: 0,
        };
        let deps = vec![
            dep("serde", "1.0.100", false),
            dep("tempfile", "3.1.0", true),
        ];
        let text = dependencies(&deps, &Whole::default(), None, Path::new("/p"));
        assert_eq!(
            text,
            "Cargo.toml (Cargo):\nserde 1.0.100, tempfile 3.1.0 (dev)\nUpdates and vulnerabilities not checked: the Dependency Guardian has not run."
        );
        // Without an answer about the flaws, nothing is said to be safe.
        let mut f = Findings::default();
        let text = dependencies(&deps, &Whole::default(), Some(&f), Path::new("/p"));
        assert!(text.contains("Vulnerabilities not checked"), "{text}");
        assert!(!text.contains("No known vulnerability"), "{text}");
        // The check kept is old: nothing failed, it is to be done again.
        f.ask_again = true;
        let text = dependencies(&deps, &Whole::default(), Some(&f), Path::new("/p"));
        assert!(text.contains("to check again"), "{text}");
        assert!(!text.contains("gave no answer"), "{text}");
        f.ask_again = false;
        f.vulnerabilities_checked = true;
        let text = dependencies(&deps, &Whole::default(), Some(&f), Path::new("/p"));
        assert!(text.contains("No known vulnerability."), "{text}");
        f.latest.insert(
            (vyron_deps::Ecosystem::Cargo, "serde".into()),
            "1.0.229".into(),
        );
        f.latest.insert(
            (vyron_deps::Ecosystem::Cargo, "tempfile".into()),
            "3.1.0".into(),
        );
        f.advisories.insert(
            (
                vyron_deps::Ecosystem::Cargo,
                "tempfile".into(),
                "3.1.0".into(),
            ),
            vec![vyron_deps::Advisory {
                id: "RUSTSEC-0000-0001".into(),
                summary: "A file may be read by others".into(),
                severity: Some("HIGH".into()),
                fixed: vec!["3.1.1".into()],
                aliases: Vec::new(),
            }],
        );
        let text = dependencies(&deps, &Whole::default(), Some(&f), Path::new("/p"));
        assert!(text.contains("Known vulnerabilities:\n- tempfile 3.1.0 — RUSTSEC-0000-0001 HIGH: A file may be read by others (fixed in 3.1.1)\n"), "{text}");
        assert!(
            text.ends_with("1 behind their latest version:\n- serde 1.0.100 → 1.0.229"),
            "{text}"
        );
        // The same, brought by another.
        let part = |name: &str, version: &str, wanted: Option<&str>, brings| vyron_deps::Part {
            ecosystem: vyron_deps::Ecosystem::Cargo,
            name: name.into(),
            version: Some(version.into()),
            wanted: wanted.map(str::to_owned),
            dev: false,
            file: PathBuf::from("/p/Cargo.lock"),
            licence: None,
            digest: None,
            origin: None,
            brings,
        };
        let whole = Whole {
            parts: vec![
                part("serde", "1.0.100", Some("1"), vec![1]),
                part("tempfile", "3.1.0", None, Vec::new()),
            ],
            short: Vec::new(),
        };
        let text = dependencies(&deps[..1], &whole, Some(&f), Path::new("/p"));
        assert!(
            text.contains("- tempfile 3.1.0 (brought by serde) — RUSTSEC-0000-0001 HIGH"),
            "{text}"
        );
        assert!(
            dependencies(&[], &Whole::default(), None, Path::new("/p")).starts_with("No manifest")
        );
    }

    #[test]
    fn the_last_commits() {
        let c = |short: &str, author: &str, ago: i64, subject: &str| Change {
            short: short.into(),
            author: author.into(),
            at: NOW - ago * DAY,
            subject: subject.into(),
        };
        let changes = [
            c("a1b2c3d4", "Nora Petit", 1, "Le total compte les remises"),
            c("e5f6a7b8", "Nora Petit", 9, "Le panier"),
        ];
        let text = history(&changes, Some(Path::new("src/cart.rs")), true);
        assert!(
            text.starts_with("The last commits of src/cart.rs, the newest first:\n- "),
            "{text}"
        );
        assert!(
            text.contains(" a1b2c3d4 Nora Petit — Le total compte les remises\n"),
            "{text}"
        );
        assert!(text.ends_with("1 author(s) in these commits."), "{text}");
        assert_eq!(history(&[], None, true), "No commit of the project.");
        assert!(history(&[], None, false).contains("not in Git"));
    }

    #[test]
    fn a_fact_is_gathered_from_a_real_repository() {
        let dir = std::env::temp_dir().join(format!("vyron-brief-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/cart.rs"), "pub fn total() -> u32 { 3 }\n").unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_AUTHOR_NAME", "Nora Petit")
                .env("GIT_AUTHOR_EMAIL", "nora@example.com")
                .env("GIT_COMMITTER_NAME", "Nora Petit")
                .env("GIT_COMMITTER_EMAIL", "nora@example.com")
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "Le panier",
        ]);
        let ex = Exclude::new(&[".git"]);
        let cancel = AtomicBool::new(false);
        let focus = Some(Path::new("src/cart.rs"));
        let s = Sources::default();
        let text = gather(Fact::History, &dir, &ex, focus, &s, &cancel);
        assert!(text.contains(" Nora Petit — Le panier"), "{text}");
        let text = gather(Fact::Experts, &dir, &ex, focus, &s, &cancel);
        assert!(
            text.starts_with("Who knows src/cart.rs:\n- Nora Petit"),
            "{text}"
        );
        let text = gather(Fact::Hotspots, &dir, &ex, focus, &s, &cancel);
        assert!(text.starts_with("src/cart.rs is hot spot 1 of 1"), "{text}");
        let text = gather(Fact::Tests, &dir, &ex, focus, &s, &cancel);
        assert!(text.contains("never run"), "{text}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
