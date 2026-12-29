//! The health of the project: what Code Radar, Hotspots, Knowledge Map,
//! the Dependency Guardian and Test Radar found, put in the order in which
//! it is best dealt with. A secret left in the code comes first, then the
//! known flaws of the dependencies, the tests failing, the code nobody
//! around knows any more, the unstable tests…
//!
//! [`assess`] puts in order what the tools found; [`scan`] runs them, and
//! blocks: Git can take seconds on a long history.

use crate::health_days::{MOST_SPOTS, Spot};
use crate::hotspots::Hotspots;
use crate::knowledge::Knowledge;
use crate::last_check::{LastCheck, made_of};
use crate::radar::Radar;
use crate::test_radar::{Outcome, Run};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_core::severity::Severity;
use vyron_deps::version::{Behind, behind};
use vyron_deps::{Advisory, Dependency, Findings, Whole};
use vyron_filesystem::exclude::Exclude;

/// The most items a step lists.
pub const MOST: usize = 5;
/// The period of the hot spots, in days.
pub const DAYS: u32 = 90;
/// The commits in [`DAYS`] that make a file hot.
pub const HOT_COMMITS: usize = 5;
/// A hot spot worth a step: this many commits in [`DAYS`]…
const HOTTEST_COMMITS: usize = 10;
/// … and this many lines.
const HOTTEST_LINES: usize = 300;

/// What a step is about, in the order in which it is best dealt with.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Kind {
    /// Secrets surely left in the code.
    Secrets,
    /// Dependencies with known vulnerabilities.
    Vulnerable,
    /// Tests failing in the last run.
    Failing,
    /// Files nobody still around knows.
    Lost,
    /// Tests that pass and fail on the same code.
    Flaky,
    /// What may be a secret (a password in clear).
    MaybeSecrets,
    /// Files that change often and that only one person knows.
    Islands,
    /// The files that change most, and are big.
    Hot,
    /// Dependencies with a newer version.
    Behind,
    /// Dependencies not checked for known flaws: never, or without answer.
    Unchecked,
    /// The tests never run in Test Radar.
    Untested,
}

/// The tool that shows a step whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Code Radar.
    CodeRadar,
    /// The Dependency Guardian.
    Guardian,
    /// Test Radar.
    TestRadar,
    /// Knowledge Map.
    Knowledge,
    /// Hotspots.
    Hotspots,
}

impl Kind {
    /// How much it matters.
    pub fn severity(self) -> Severity {
        match self {
            Kind::Secrets | Kind::Vulnerable | Kind::Failing => Severity::High,
            Kind::Lost | Kind::Flaky | Kind::MaybeSecrets | Kind::Islands => Severity::Medium,
            Kind::Hot | Kind::Behind | Kind::Unchecked | Kind::Untested => Severity::Low,
        }
    }

    /// The points it takes from the score.
    pub fn points(self) -> u32 {
        match self.severity() {
            Severity::High => 25,
            Severity::Medium => 10,
            Severity::Low => 3,
        }
    }

    /// The tool that shows it whole.
    pub fn tool(self) -> Tool {
        match self {
            Kind::Secrets | Kind::MaybeSecrets => Tool::CodeRadar,
            Kind::Vulnerable | Kind::Behind | Kind::Unchecked => Tool::Guardian,
            Kind::Failing | Kind::Flaky | Kind::Untested => Tool::TestRadar,
            Kind::Lost | Kind::Islands => Tool::Knowledge,
            Kind::Hot => Tool::Hotspots,
        }
    }
}

/// One thing a step names: a file, a test, a dependency.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    /// What it is: `src/config.rs:12`, `cart::total`, `serde 1.0.1`.
    pub label: String,
    /// What is known of it, to put in the sentence of its kind: the
    /// preview of a secret; the vulnerabilities and the version that fixes
    /// them; the people who knew a file; its commits and lines.
    pub values: Vec<String>,
    /// The file to open, relative to the root.
    pub file: Option<PathBuf>,
    /// Its line, from 0.
    pub line: usize,
}

/// One thing to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// What it is about.
    pub kind: Kind,
    /// How many things it is about.
    pub count: usize,
    /// The first of them, at most [`MOST`].
    pub items: Vec<Item>,
}

/// What the tools found, in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Health {
    /// What to do, the first first.
    pub steps: Vec<Step>,
    /// From 0 to 100.
    pub score: u8,
    /// How many files Code Radar read.
    pub files: usize,
    /// Whether the project is in Git.
    pub in_git: bool,
    /// How many runs of the tests Test Radar kept.
    pub runs: usize,
    /// How many dependencies the manifests name.
    pub dependencies: usize,
    /// The files that change most, for the days to come
    /// ([`crate::health_days`]).
    pub spots: Vec<Spot>,
}

/// The scores where a grade begins, from the worst: `D`, `C`, `B`, `A`.
pub const GRADES: [u8; 4] = [40, 60, 75, 90];

/// The grade of a score: `A` (≥ 90) to `E` (< 40).
pub fn grade(score: u8) -> char {
    let passed = GRADES.iter().filter(|g| score >= **g).count();
    ['E', 'D', 'C', 'B', 'A'][passed]
}

impl Health {
    /// The grade: `A` (≥ 90) to `E` (< 40).
    pub fn grade(&self) -> char {
        grade(self.score)
    }
}

/// What the tools found.
#[derive(Debug, Clone, Default)]
pub struct Found {
    /// Code Radar.
    pub radar: Radar,
    /// Hotspots, over [`DAYS`].
    pub hotspots: Hotspots,
    /// Knowledge Map.
    pub knowledge: Knowledge,
    /// The dependencies the manifests name.
    pub dependencies: Vec<Dependency>,
    /// The project whole, with the packages these bring.
    pub whole: Whole,
    /// What the Dependency Guardian found, when it ran.
    pub findings: Option<Findings>,
    /// The runs of the tests kept by Test Radar, oldest first.
    pub runs: Vec<Run>,
}

/// The path with `/`.
fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn step(kind: Kind, items: Vec<Item>) -> Option<Step> {
    (!items.is_empty()).then(|| {
        let count = items.len();
        Step {
            kind,
            count,
            items: items.into_iter().take(MOST).collect(),
        }
    })
}

fn at(file: &Path, line: usize, values: Vec<String>) -> Item {
    Item {
        label: format!("{}:{}", slash(file), line + 1),
        values,
        file: Some(file.to_path_buf()),
        line,
    }
}

fn file(file: &Path, values: Vec<String>) -> Item {
    Item {
        label: slash(file),
        values,
        file: Some(file.to_path_buf()),
        line: 0,
    }
}

fn named(label: String, values: Vec<String>) -> Item {
    Item {
        label,
        values,
        file: None,
        line: 0,
    }
}

/// Puts in order what the tools found.
pub fn assess(found: &Found) -> Health {
    let mut steps: Vec<Step> = Vec::new();

    // Secrets: sure ones first, those in Git (to revoke) before the others.
    // Those of tests are shown by Code Radar, not counted here.
    let counted = || found.radar.secrets.iter().filter(|s| !s.in_test);
    let mut sure: Vec<_> = counted().filter(|s| s.sure).collect();
    sure.sort_by_key(|s| (!s.in_git, s.file.clone(), s.line));
    steps.extend(step(
        Kind::Secrets,
        sure.iter()
            .map(|s| at(&s.file, s.line, vec![s.preview.clone()]))
            .collect(),
    ));
    let maybe: Vec<Item> = counted()
        .filter(|s| !s.sure)
        .map(|s| at(&s.file, s.line, vec![s.preview.clone()]))
        .collect();

    // Dependencies.
    let mut vulnerable = Vec::new();
    let mut late = Vec::new();
    if let Some(f) = &found.findings {
        let flawed = |name: String, used: &str, advisories: &[Advisory]| {
            let ids: Vec<&str> = advisories.iter().map(|a| a.id.as_str()).collect();
            let fix = advisories
                .iter()
                .filter_map(|a| a.fix_for(used))
                .max_by(|a, b| cmp_versions(a, b))
                .unwrap_or_default()
                .to_owned();
            named(format!("{name} {used}"), vec![ids.join(", "), fix])
        };
        for d in &found.dependencies {
            let used = d.version().to_owned();
            let advisories = f.advisories_of(d);
            if !advisories.is_empty() {
                vulnerable.push(flawed(d.name.clone(), &used, advisories));
            } else if let Some(latest) = f.latest.get(&d.key())
                && behind(&used, latest) != Behind::No
            {
                late.push(named(format!("{} {used} → {latest}", d.name), Vec::new()));
            }
        }
        // Then those they bring, with who brings them.
        for (i, part) in f.flawed_others(&found.dependencies, &found.whole) {
            let mut way = found.whole.brought_by(i);
            way.push(&part.name);
            let used = part.version.as_deref().unwrap_or_default();
            vulnerable.push(flawed(way.join(" → "), used, f.advisories_in(part)));
        }
    }
    steps.extend(step(Kind::Vulnerable, vulnerable));

    // Tests.
    let stats = crate::test_radar::analyse(&found.runs);
    let test = |s: &crate::test_radar::Stats| {
        if s.suite.is_empty() {
            s.name.clone()
        } else {
            format!("{} › {}", s.suite, s.name)
        }
    };
    // In the last run, and in those of some of its tests since.
    let now = crate::test_radar::now(&found.runs);
    let failed = now.iter().flat_map(|now| &now.results);
    let failed: BTreeSet<String> = failed
        .filter(|r| r.outcome == Outcome::Failed)
        .map(|r| r.key())
        .collect();
    let failed_last = |s: &crate::test_radar::Stats| failed.contains(&s.key());
    let failing: Vec<Item> = stats
        .iter()
        .filter(|s| failed_last(s))
        .map(|s| {
            named(
                test(s),
                vec![s.message.lines().next().unwrap_or("").to_owned()],
            )
        })
        .collect();
    steps.extend(step(Kind::Failing, failing));
    let flaky: Vec<Item> = stats
        .iter()
        .filter(|s| s.flaky && !failed_last(s))
        .map(|s| named(test(s), vec![s.failures.to_string(), s.runs.to_string()]))
        .collect();

    // Knowledge: the files nobody around knows, the hot ones first; the
    // hot files only one person knows, when more than one person works on
    // the project.
    let hot: BTreeSet<&Path> = found
        .hotspots
        .files
        .iter()
        .filter(|f| f.commits >= HOT_COMMITS)
        .map(|f| f.file.as_path())
        .collect();
    let k = &found.knowledge;
    let names = |f: &crate::knowledge::FileKnowledge| -> String {
        f.shares
            .iter()
            .filter_map(|s| k.people.get(s.0).map(|p| p.name.clone()))
            .take(3)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut gone = k.gone();
    gone.sort_by_key(|f| (!hot.contains(f.file.as_path()), std::cmp::Reverse(f.lines)));
    steps.extend(step(
        Kind::Lost,
        gone.iter()
            .map(|f| file(&f.file, vec![f.lines.to_string(), names(f)]))
            .collect(),
    ));
    steps.extend(step(Kind::Flaky, flaky));
    steps.extend(step(Kind::MaybeSecrets, maybe));
    if k.active_count() >= 2 {
        let islands: Vec<Item> = k
            .islands()
            .into_iter()
            .filter(|f| hot.contains(f.file.as_path()))
            // The one who knows it: the others wrote too little of it.
            .map(|f| {
                let owner = f.owner().and_then(|p| k.people.get(p));
                file(
                    &f.file,
                    vec![owner.map_or(String::new(), |p| p.name.clone())],
                )
            })
            .collect();
        steps.extend(step(Kind::Islands, islands));
    }

    // Hot spots.
    let hottest: Vec<Item> = found
        .hotspots
        .top(MOST * 2)
        .into_iter()
        .filter(|f| f.commits >= HOTTEST_COMMITS && f.lines >= HOTTEST_LINES)
        .map(|f| file(&f.file, vec![f.commits.to_string(), f.lines.to_string()]))
        .collect();
    steps.extend(step(Kind::Hot, hottest));

    steps.extend(step(Kind::Behind, late));
    let checked = |f: &Findings| f.vulnerabilities_checked;
    let known = found.dependencies.iter();
    let to_check = known.filter(|d| d.ecosystem.is_checked()).count();
    if !found.findings.as_ref().is_some_and(checked) && to_check > 0 {
        steps.push(Step {
            kind: Kind::Unchecked,
            count: to_check,
            items: Vec::new(),
        });
    }
    if found.runs.is_empty() {
        steps.push(Step {
            kind: Kind::Untested,
            count: 0,
            items: Vec::new(),
        });
    }

    steps.sort_by_key(|s| (s.kind.severity(), s.kind));
    let lost: u32 = steps.iter().map(|s| s.kind.points()).sum();
    let spots = found
        .hotspots
        .top(MOST_SPOTS)
        .into_iter()
        .map(|f| Spot {
            file: slash(&f.file),
            commits: f.commits,
            lines: f.lines,
            authors: k.file(&f.file).map_or(0, |known| {
                known.shares.iter().filter(|s| k.active(s.0)).count()
            }),
        })
        .collect();
    Health {
        score: u8::try_from(100u32.saturating_sub(lost)).unwrap_or(0),
        steps,
        files: found.radar.files,
        in_git: found.hotspots.in_git,
        runs: found.runs.len(),
        dependencies: found.dependencies.len(),
        spots,
    }
}

/// Compares two versions, the ones that do not parse as equal.
fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    match behind(a, b) {
        Behind::No => {
            if behind(b, a) == Behind::No {
                std::cmp::Ordering::Equal
            } else {
                std::cmp::Ordering::Greater
            }
        }
        _ => std::cmp::Ordering::Less,
    }
}

/// Runs the tools on the project at `root`, side by side, and puts in
/// order what they found. The `last` check of the dependencies answered
/// comes first, read against the versions used now; without one, the
/// `findings` of this session are taken. Blocks.
pub fn scan(
    root: &Path,
    exclude: &Exclude,
    findings: Option<Findings>,
    last: Option<&LastCheck>,
    runs: Vec<Run>,
    cancel: &AtomicBool,
) -> Health {
    let (radar, hotspots, knowledge, dependencies) = std::thread::scope(|s| {
        let radar = s.spawn(|| crate::radar::read(root, exclude, cancel));
        let hotspots = s.spawn(|| crate::hotspots::scan(root, exclude, DAYS, cancel));
        let knowledge = s.spawn(|| crate::knowledge::scan(root, exclude, cancel));
        let dependencies = vyron_deps::scan::scan(root);
        (
            radar.join().unwrap_or_default(),
            hotspots.join().unwrap_or_default(),
            knowledge.join().unwrap_or_default(),
            dependencies,
        )
    });
    let now = jiff::Timestamp::now().as_second();
    let whole = made_of(root, &dependencies);
    let findings = last
        .and_then(|l| l.read(&dependencies, &whole, now))
        .map(|(found, _)| found)
        .or(findings);
    assess(&Found {
        radar,
        hotspots,
        knowledge,
        dependencies,
        whole,
        findings,
        runs,
    })
}

/// What the files of a project say of its health by themselves, without its
/// history: enough to tell two states of it apart.
#[derive(Debug, Clone, Default)]
pub struct Files {
    radar: Radar,
    dependencies: Vec<Dependency>,
}

impl Files {
    /// Reads the files in `root`. Blocks.
    pub fn read(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Files {
        Files {
            radar: crate::radar::read(root, exclude, cancel),
            dependencies: vyron_deps::scan::scan(root),
        }
    }

    /// The health they give, with this run of the tests.
    pub fn health(&self, tests: Option<&Run>) -> Health {
        assess(&Found {
            radar: self.radar.clone(),
            dependencies: self.dependencies.clone(),
            runs: tests.cloned().into_iter().collect(),
            ..Found::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotspots::FileHeat;
    use crate::test_radar::TestResult;
    use std::collections::HashMap;
    use vyron_deps::Ecosystem;
    use vyron_git::authorship::Contribution;
    use vyron_security::secrets::{Secret, What};

    /// The findings of a check that was answered.
    fn checked() -> Findings {
        Findings {
            vulnerabilities_checked: true,
            ..Findings::default()
        }
    }

    const NOW: i64 = 1_797_000_000;
    const DAY: i64 = 86_400;

    fn secret(file: &str, line: usize, sure: bool, in_git: bool) -> Secret {
        Secret {
            what: if sure {
                What::Key
            } else {
                What::PasswordInClear
            },
            service: if sure { "AWS" } else { "" },
            file: PathBuf::from(file),
            line,
            column: 0,
            preview: "AKIA…".into(),
            mark: 0,
            in_git,
            sure,
            in_test: false,
        }
    }

    fn run(results: &[(&str, Outcome)]) -> Run {
        Run {
            results: results
                .iter()
                .map(|(name, outcome)| TestResult {
                    suite: "cart".into(),
                    name: (*name).into(),
                    outcome: *outcome,
                    ms: None,
                    message: String::new(),
                    shots: Vec::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    fn dep(name: &str, version: &str) -> Dependency {
        Dependency {
            ecosystem: Ecosystem::Cargo,
            name: name.into(),
            wanted: version.into(),
            resolved: Some(version.into()),
            dev: false,
            manifest: PathBuf::from("Cargo.toml"),
            line: 0,
        }
    }

    fn found() -> Found {
        let c = |name: &str, email: &str, ago: i64, file: &str, lines: usize| Contribution {
            name: name.into(),
            email: email.into(),
            when: NOW - ago * DAY,
            files: vec![(PathBuf::from(file), lines, 0)],
        };
        let knowledge = crate::knowledge::build(
            &[
                c("Nora Petit", "nora@example.com", 3, "src/cart.rs", 600),
                c("Léo Martin", "leo@example.com", 5, "src/shop.rs", 100),
                c("Léo Martin", "leo@example.com", 6, "src/cart.rs", 20),
                c("Ana Ruiz", "ana@example.com", 400, "src/old.rs", 80),
            ],
            vec![
                (PathBuf::from("src/cart.rs"), 620),
                (PathBuf::from("src/shop.rs"), 100),
                (PathBuf::from("src/old.rs"), 80),
            ],
            Path::new(""),
            NOW,
        );
        let heat = |file: &str, lines, commits| FileHeat {
            file: PathBuf::from(file),
            lines,
            commits,
        };
        let mut findings = checked();
        findings.advisories.insert(
            (Ecosystem::Cargo, "time".into(), "0.1.0".into()),
            vec![Advisory {
                id: "RUSTSEC-2020-0071".into(),
                summary: "Segfault".into(),
                severity: None,
                fixed: vec!["0.2.23".into()],
                aliases: Vec::new(),
            }],
        );
        findings.latest = HashMap::from([
            ((Ecosystem::Cargo, "serde".into()), "1.0.300".into()),
            ((Ecosystem::Cargo, "time".into()), "0.3.40".into()),
        ]);
        Found {
            radar: Radar {
                secrets: vec![
                    secret("src/local.rs", 4, true, false),
                    secret("src/config.rs", 11, true, true),
                    secret("tests/fixture.rs", 2, false, true),
                ],
                files: 12,
                ..Default::default()
            },
            hotspots: Hotspots {
                files: vec![heat("src/cart.rs", 620, 24), heat("src/shop.rs", 100, 2)],
                in_git: true,
                days: DAYS,
            },
            knowledge,
            dependencies: vec![dep("time", "0.1.0"), dep("serde", "1.0.200")],
            whole: Whole::default(),
            findings: Some(findings),
            runs: vec![
                run(&[("total", Outcome::Passed), ("shipping", Outcome::Failed)]),
                run(&[("total", Outcome::Failed), ("shipping", Outcome::Passed)]),
                run(&[("total", Outcome::Failed), ("shipping", Outcome::Failed)]),
            ],
        }
    }

    #[test]
    fn a_file_one_person_knows_names_that_person_only() {
        // Léo wrote 20 lines of the 620 of the cart: Nora knows it.
        let h = assess(&found());
        let island = h.steps.iter().find(|s| s.kind == Kind::Islands).unwrap();
        let text = format!("{:?}", island.items);
        assert!(text.contains("Nora Petit"), "{text}");
        assert!(!text.contains("Léo Martin"), "{text}");
    }

    #[test]
    fn the_health_of_a_project_says_what_to_do_first() {
        let h = assess(&found());
        let kinds: Vec<Kind> = h.steps.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Secrets,
                Kind::Vulnerable,
                Kind::Failing,
                Kind::Lost,
                Kind::MaybeSecrets,
                Kind::Islands,
                Kind::Hot,
                Kind::Behind,
            ]
        );
        // The secret in Git (to revoke) before the other.
        let secrets = &h.steps[0];
        assert_eq!(secrets.count, 2);
        assert_eq!(secrets.items[0].label, "src/config.rs:12");
        assert_eq!(
            secrets.items[0].file.as_deref(),
            Some(Path::new("src/config.rs"))
        );
        assert_eq!(secrets.items[0].line, 11);
        assert_eq!(
            h.steps[1].items[0],
            named(
                "time 0.1.0".into(),
                vec!["RUSTSEC-2020-0071".into(), "0.2.23".into()]
            )
        );
        let failing: Vec<&str> = h.steps[2].items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(failing.len(), 2, "{failing:?}");
        assert_eq!(h.steps[3].items[0].label, "src/old.rs");
        assert_eq!(h.steps[3].items[0].values, ["80", "Ana Ruiz"]);
        assert_eq!(h.steps[5].items[0].label, "src/cart.rs");
        assert_eq!(h.steps[6].items[0].values, ["24", "620"]);
        assert_eq!(h.steps[7].items[0].label, "serde 1.0.200 → 1.0.300");
        // 3 high (75), 3 medium (30): nothing is left; then the grade.
        assert_eq!(h.score, 0);
        assert_eq!(h.grade(), 'E');
        assert_eq!(h.runs, 3);
        assert_eq!(h.dependencies, 2);
        assert!(h.in_git);
    }

    #[test]
    fn a_flaw_of_what_a_dependency_brings_counts_with_who_brings_it() {
        let part = |name: &str, version: &str, wanted: Option<&str>, brings| vyron_deps::Part {
            ecosystem: Ecosystem::Cargo,
            name: name.into(),
            version: Some(version.into()),
            wanted: wanted.map(str::to_owned),
            dev: false,
            file: "Cargo.lock".into(),
            licence: None,
            digest: None,
            origin: None,
            brings,
        };
        let mut f = Found {
            dependencies: vec![dep("chrono", "0.4.1")],
            whole: Whole {
                parts: vec![
                    part("chrono", "0.4.1", Some("0.4"), vec![1]),
                    part("time", "0.1.0", None, Vec::new()),
                ],
                short: Vec::new(),
            },
            findings: found().findings,
            ..Default::default()
        };
        let h = assess(&f);
        assert_eq!(h.steps[0].kind, Kind::Vulnerable);
        assert_eq!(h.steps[0].items[0].label, "chrono → time 0.1.0");
        assert_eq!(h.steps[0].items[0].values, ["RUSTSEC-2020-0071", "0.2.23"]);
        // Its version changed: the flaw left with it.
        f.whole.parts[1].version = Some("0.2.27".into());
        let kinds: Vec<Kind> = assess(&f).steps.iter().map(|s| s.kind).collect();
        assert!(!kinds.contains(&Kind::Vulnerable), "{kinds:?}");
    }

    #[test]
    fn a_healthy_project_has_little_to_do() {
        let mut f = Found {
            dependencies: vec![dep("serde", "1.0.300")],
            runs: vec![run(&[("total", Outcome::Passed)])],
            findings: Some(checked()),
            ..Default::default()
        };
        let h = assess(&f);
        assert!(h.steps.is_empty(), "{:?}", h.steps);
        assert_eq!((h.score, h.grade()), (100, 'A'));

        // Asked, but nobody answered about its flaws: not checked.
        f.findings = Some(Findings::default());
        let h = assess(&f);
        assert_eq!(h.steps.len(), 1, "{:?}", h.steps);
        assert_eq!(h.steps[0].kind, Kind::Unchecked);

        // Never checked, never tested: two small steps, still an A.
        f.findings = None;
        f.runs.clear();
        let h = assess(&f);
        let kinds: Vec<Kind> = h.steps.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [Kind::Unchecked, Kind::Untested]);
        assert_eq!(h.steps[0].count, 1);
        assert_eq!((h.score, h.grade()), (94, 'A'));
    }

    #[test]
    fn a_test_that_fails_then_passes_on_the_same_code_is_unstable() {
        // Three runs on the same commit, with the same changes.
        let same = |outcome| Run {
            state: Some("4f2a".into()),
            ..run(&[("total", outcome)])
        };
        let mut f = Found {
            runs: vec![
                same(Outcome::Passed),
                same(Outcome::Failed),
                same(Outcome::Passed),
            ],
            ..Default::default()
        };
        f.findings = Some(checked());
        let h = assess(&f);
        assert_eq!(h.steps.len(), 1, "{:?}", h.steps);
        assert_eq!(h.steps[0].kind, Kind::Flaky);
        assert_eq!(h.steps[0].items[0].label, "cart › total");
        assert_eq!(h.steps[0].items[0].values, ["1", "3"]);
        assert_eq!(h.steps[0].kind.tool(), Tool::TestRadar);
    }

    #[test]
    fn several_files_and_tests_of_a_kind_are_counted_and_the_first_listed() {
        let secrets = (0..8).map(|i| secret("src/a.rs", i, true, false)).collect();
        let f = Found {
            radar: Radar {
                secrets,
                ..Default::default()
            },
            findings: Some(checked()),
            runs: vec![run(&[])],
            ..Default::default()
        };
        let h = assess(&f);
        assert_eq!(h.steps[0].count, 8);
        assert_eq!(h.steps[0].items.len(), MOST);
        assert_eq!(h.steps[0].items[4].label, "src/a.rs:5");
    }
}
