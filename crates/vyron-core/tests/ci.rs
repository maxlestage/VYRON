//! What the CI lets through. Every day it checks the dependencies by itself,
//! and does nothing else: a job that builds, merges or publishes on that day
//! would do it without anyone having pushed. Nothing reaches master before
//! its tests passed on Linux and Windows, no version is made before every
//! check passed on every system, and a commit no macOS machine tried says so.
//! What fails in the crates that still wait on a system is told, and holds
//! nothing.
//! The rehearsal of a version, for its part, can publish nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The only job of the day.
const DAILY: &str = "deny";

/// The jobs that check nothing a merge or a version should wait for. A job
/// that is not here is waited for by both: a new one has to choose.
const NO_CHECK: [&str; 7] = [
    "measures",
    "merge",
    "publish-measures",
    "release",
    "size",
    "systems",
    "unchecked",
];

/// The start of the only step that may fail in silence: it tries the crates
/// that wait, on a system, and tells what fails.
const TOLD: &str = "      - name: The crates that wait are tried\n";

/// Those only a version waits for: they need a macOS machine, which often
/// does not come, or the packages.
const FOR_A_VERSION: [&str; 3] = ["build", "msi", "msi-test"];

/// The crates that have a job of their own on Windows, and the word that asks
/// for them there.
const APART: [(&str, &str); 2] = [("interface", "vyron-ui"), ("git", "vyron-git")];

/// With these in its condition, a job runs even after one it needs failed
/// or was skipped.
const ANYWAY: [&str; 3] = ["cancelled()", "always()", "failure()"];

/// What a job says of when it runs, and all its lines but the comments.
#[derive(Debug, Default)]
struct Job {
    name: String,
    needs: Vec<String>,
    condition: String,
    text: String,
}

/// The jobs of a workflow, read from its lines: a job is two spaces in,
/// what it says four.
fn jobs(workflow: &str) -> BTreeMap<String, Job> {
    let mut jobs: BTreeMap<String, Job> = BTreeMap::new();
    let mut current = String::new();
    let lines = workflow.lines().skip_while(|l| *l != "jobs:").skip(1);
    for line in lines.filter(|l| !l.trim_start().starts_with('#')) {
        let depth = line.len() - line.trim_start().len();
        if depth > 2
            && let Some(job) = jobs.get_mut(&current)
        {
            job.text.push_str(line);
            job.text.push('\n');
        }
        let Some((key, value)) = line.trim().split_once(':') else {
            continue;
        };
        if depth == 2 {
            current = key.to_owned();
            jobs.insert(current.clone(), Job::default());
        }
        let Some(job) = jobs.get_mut(&current).filter(|_| depth == 4) else {
            continue;
        };
        match key {
            "needs" => {
                let names = value.trim().trim_matches(['[', ']']).split(',');
                job.needs = names.map(|n| n.trim().to_owned()).collect();
            }
            "name" => job.name = value.trim().to_owned(),
            "if" => job.condition = value.trim().to_owned(),
            _ => {}
        }
    }
    jobs
}

/// Whether a job never runs on the schedule: it says so, it wants a push or
/// a tag, or it needs a job that never does.
fn kept_out(jobs: &BTreeMap<String, Job>, name: &str) -> bool {
    const SAID: [&str; 3] = [
        "github.event_name != 'schedule'",
        "github.event_name == 'push' &&",
        "startsWith(github.ref, 'refs/tags/v')",
    ];
    let job = &jobs[name];
    // `||` could let it in by another way, but between brackets.
    let first = job.condition.split('(').next().unwrap_or_default();
    if !first.contains("||") && SAID.iter().any(|s| job.condition.contains(s)) {
        return true;
    }
    !ANYWAY.iter().any(|a| job.condition.contains(a))
        && job.needs.iter().any(|needed| kept_out(jobs, needed))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn workflow(name: &str) -> String {
    std::fs::read_to_string(root().join(".github/workflows").join(name)).unwrap()
}

/// The jobs that check something, but for those named.
fn checks<'a>(jobs: &'a BTreeMap<String, Job>, but: &[&str]) -> BTreeSet<&'a str> {
    let all = jobs.keys().map(String::as_str);
    all.filter(|name| !NO_CHECK.contains(name) && !but.contains(name))
        .collect()
}

/// Whether something a job checks may fail in silence. The step that tells
/// what fails in the crates that wait may: it runs that, and nothing else.
fn silent(job: &Job) -> bool {
    let told = |step: &String| {
        let mut runs = step.lines().filter(|l| l.trim_start().starts_with("run:"));
        let run = runs.next().unwrap_or_default();
        step.starts_with(TOLD)
            && ["windows", "macos"].iter().any(|system| {
                run == format!("        run: scripts/tests-of-system.sh {system} waiting")
            })
            && step.lines().last() == Some(run)
    };
    let steps = steps(job);
    let all = job.text.matches("continue-on-error").count();
    let allowed = steps.iter().filter(|step| told(step));
    all != allowed
        .map(|step| step.matches("continue-on-error").count())
        .sum::<usize>()
}

/// What a job waits for, when nothing lets it run without: neither a status
/// function in its condition, nor a job it needs that may fail in silence.
fn waits_for<'a>(jobs: &'a BTreeMap<String, Job>, name: &str) -> BTreeSet<&'a str> {
    let job = &jobs[name];
    if ANYWAY.iter().any(|a| job.condition.contains(a)) {
        return BTreeSet::new();
    }
    let needs = job.needs.iter().map(String::as_str);
    needs.filter(|needed| !silent(&jobs[*needed])).collect()
}

#[test]
fn only_the_dependencies_are_checked_every_day() {
    let text = workflow("ci.yml");
    assert!(text.contains("\n  schedule:\n    - cron: "), "every day");
    let jobs = jobs(&text);
    assert!(jobs.len() >= 11, "{jobs:?}");
    for name in jobs.keys() {
        assert_eq!(kept_out(&jobs, name), name != DAILY, "{name}: {jobs:?}");
    }
    assert!(jobs[DAILY].needs.is_empty());
    // It does not cancel what a push started on master.
    let group = text.lines().find(|l| l.starts_with("  group: ")).unwrap();
    assert!(group.contains("github.event_name == 'schedule'"), "{group}");
}

/// Two trial packages of the same version are of two commits: each
/// artifact of the CI that holds a program says which.
#[test]
fn every_package_is_named_after_its_version_and_commit() {
    let text = workflow("ci.yml");
    let names: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("name: vyron-"))
        .collect();
    // Two sent, two taken back.
    assert_eq!(names.len(), 4, "{names:?}");
    for name in names {
        assert!(
            name.starts_with("${{ steps.packages.outputs.version }}-"),
            "{name}"
        );
    }
}

#[test]
fn a_job_that_would_run_every_day_is_seen() {
    let jobs = jobs(
        "on:\njobs:\n  a:\n    runs-on: x\n  b:\n    if: github.event_name != 'schedule'\n  \
         c:\n    needs: b\n  d:\n    needs: [a, b]\n    if: ${{ !cancelled() }}\n",
    );
    let out: Vec<&str> = jobs.keys().map(String::as_str).collect();
    assert_eq!(out, ["a", "b", "c", "d"]);
    let kept: Vec<bool> = out.iter().map(|name| kept_out(&jobs, name)).collect();
    assert_eq!(kept, [false, true, true, false]);
}

/// A change that is broken on Windows is refused. `merge` waits for the
/// tests there, and nothing makes them pass without having run.
#[test]
fn nothing_reaches_master_before_windows() {
    let jobs = jobs(&workflow("ci.yml"));
    let before = waits_for(&jobs, "merge");
    assert_eq!(before, checks(&jobs, &FOR_A_VERSION));
    for name in ["test", "deny", "rust", "windows"] {
        assert!(before.contains(name), "{name}: {before:?}");
    }

    // The tests are in three jobs, and each says this and nothing else: another
    // shell or folder would make them pass without having run, and a first
    // run cut by a shorter limit would keep nothing for the next one.
    let tests = |job: &str, limit: u32, cache: &str, step: &str, asked: &str| {
        let text = format!(
            "    if: github.event_name != 'schedule'
    runs-on: windows-latest
    timeout-minutes: {limit}
    env:
      CARGO_PROFILE_DEV_DEBUG: 0
    steps:
      - uses: actions/checkout
      - name: Rust (the version of rust-toolchain.toml)
        shell: bash
        run: rustup toolchain install && rustc --version
      - uses: Swatinem/rust-cache
        with:
{cache}
      - name: {step}
        shell: bash
        run: scripts/tests-of-system.sh {asked}"
        );
        // Without its name, that another test knows, and the versions.
        let lines = jobs[job].text.lines().skip(1);
        let lines = lines.map(|l| match l.split_once('@') {
            Some((action, _)) if l.starts_with("      - uses: ") => action,
            _ => l,
        });
        assert_eq!(lines.collect::<Vec<_>>().join("\n"), text, "{job}");
    };
    // Only the first saves its cache, whose key ends with the name of its job
    // and holds the settings of Cargo: a second one could push it out.
    let saves = "          key: tests-windows
          save-if: ${{ !startsWith(github.ref, 'refs/tags/') }}";
    let reads = "          shared-key: tests-windows-windows
          save-if: false";
    let passes = "The tests pass on Windows";
    tests("windows", 120, saves, passes, "windows");
    let passes = "The tests of the interface pass on Windows";
    tests("windows-interface", 90, reads, passes, "windows interface");
    let passes = "The tests of Git pass on Windows";
    tests("windows-git", 120, reads, passes, "windows git");
    // What the first leaves out is in no silence: a job runs it, and is
    // waited for.
    for (word, _) in APART {
        let run = format!("        run: scripts/tests-of-system.sh windows {word}\n");
        let runs = jobs.iter().filter(|(_, job)| job.text.contains(&run));
        let runs: Vec<&str> = runs.map(|(name, _)| name.as_str()).collect();
        assert_eq!(runs, [format!("windows-{word}")]);
        assert!(before.contains(runs[0]), "{word}: {before:?}");
    }
    // Nor does the workflow choose a shell, a folder or a variable for them.
    let text = workflow("ci.yml");
    assert!(!text.contains("\ndefaults:"));
    let env = "\nenv:\n  CARGO_TERM_COLOR: always\n  CARGO_INCREMENTAL: 0\n\njobs:\n";
    assert!(text.contains(env));

    // What a stopped run built so far is not kept: nothing would replace it.
    // The script asks for it, once everything is built.
    for (name, job) in &jobs {
        assert!(!job.text.contains("cache-on-failure"), "{name}");
        assert!(!job.text.contains("CACHE_ON_FAILURE"), "{name}");
    }

    // A branch that is pushed, and never one of wip/.
    assert_eq!(
        jobs["merge"].condition,
        "github.event_name == 'push' && github.ref != 'refs/heads/master' \
         && !startsWith(github.ref, 'refs/heads/wip/') && startsWith(github.ref, 'refs/heads/')"
    );
    // What was tested is what is merged, not what the branch has become.
    let merge = &jobs["merge"].text;
    assert!(merge.contains("git merge --no-edit \"$GITHUB_SHA\" "));
    assert!(!merge.contains("origin/$branch"));
}

/// The search for known flaws included, which a version could do without
/// once: `release` did not wait for `deny`.
#[test]
fn a_version_waits_for_every_check() {
    let jobs = jobs(&workflow("ci.yml"));
    for name in NO_CHECK.iter().chain(&FOR_A_VERSION) {
        assert!(jobs.contains_key(*name), "{name} is no job");
    }
    let before = waits_for(&jobs, "release");
    assert_eq!(before, checks(&jobs, &[]));
    for name in [
        "deny",
        "windows",
        "windows-interface",
        "windows-git",
        "build",
    ] {
        assert!(before.contains(name), "{name}: {before:?}");
    }
    // A condition that is never true would leave them out, and say nothing.
    let run = "        run: scripts/tests-of-system.sh macos\n";
    let macos = steps(&jobs["build"]);
    let macos = macos.iter().find(|step| step.ends_with(run)).unwrap();
    assert!(macos.contains("        if: matrix.name == 'macos'\n"));
    assert!(macos.contains("        shell: bash\n"), "{macos}");
    // Both workspaces: that of VYRON, and that of its extensions.
    let deny = &jobs["deny"].text;
    assert!(deny.contains("run: cargo deny --all-features check\n"));
    assert!(deny.contains("--manifest-path extensions/Cargo.toml --all-features check\n"));
}

/// What only a tag runs has never run before the first version: it is in
/// scripts that are tried at each push, and its notes are those of
/// CHANGELOG.md, looked for in the first minutes, not in the last job.
#[test]
fn a_version_is_put_together_by_what_is_tried() {
    let jobs = jobs(&workflow("ci.yml"));
    let place = |job: &str, line: &str| {
        let text = &jobs[job].text;
        text.find(line)
            .unwrap_or_else(|| panic!("{job}: no {line}\n{text}"))
    };
    let files =
        "        run: scripts/release-files.sh artifacts \"${GITHUB_REF_NAME#v}\" release\n";
    let signed = "target/debug/examples/update_manifest release \"${GITHUB_REF_NAME#v}\"\n";
    assert!(place("release", files) < place("release", signed));
    let notes = "--example release_notes -- \"$GITHUB_REF_NAME\" --from CHANGELOG.md";
    place("release", &format!("{notes} > notes.md\n"));
    // What signs asks first that no file is missing.
    let signs = root().join("crates/vyron-update/examples/update_manifest.rs");
    let signs = std::fs::read_to_string(signs).unwrap();
    assert!(
        signs.find("complete(folder, version)").unwrap()
            < signs.find("write_manifest(folder").unwrap()
    );
    place("rust", &format!("{notes}\n"));

    // Asked of each program right after it is built, before anything keeps it.
    let asked = place("build", "scripts/for-people.sh \"${programs[@]}\"\n");
    assert!(place("build", "cargo build --release") < asked);
    assert!(asked < place("build", "actions/upload-artifact@"));
}

/// The lines of a workflow or of a script, but the comments.
fn said(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.trim_start().starts_with('#'))
}

/// Whether a line has these words: "through " does not have "gh ".
fn has(line: &str, words: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(words).any(|(at, _)| {
        let after = &line[at + words.len()..];
        !line[..at].ends_with(part) && !(words.ends_with(part) && after.starts_with(part))
    })
}

/// The steps of a job.
fn steps(job: &Job) -> Vec<String> {
    let mut steps: Vec<String> = Vec::new();
    for line in job.text.lines() {
        if line.starts_with("      - ") {
            steps.push(String::new());
        }
        if let Some(step) = steps.last_mut() {
            step.push_str(line);
            step.push('\n');
        }
    }
    steps
}

/// What could let a script or a workflow publish something, or receive a key.
fn could_publish(text: &str) -> Vec<String> {
    const NEVER: [&str; 13] = [
        "secrets",
        "environment:",
        "write",
        "id-token",
        "gh ",
        "git push",
        "github.token",
        "GITHUB_TOKEN",
        "VYRON_UPDATE_KEY",
        "curl -F",
        "pull_request",
        "tags:",
        "schedule",
    ];
    said(text)
        .filter(|line| NEVER.iter().any(|words| has(line, words)))
        .map(str::to_owned)
        .collect()
}

/// What is wrong in a workflow that must only read the repository.
fn more_than_reading(text: &str) -> Vec<String> {
    /// The only actions it uses.
    const ACTIONS: [&str; 4] = [
        "actions/checkout",
        "Swatinem/rust-cache",
        "actions/upload-artifact",
        "actions/download-artifact",
    ];
    let mut wrong = could_publish(text);
    let lines: Vec<&str> = said(text).collect();
    let rights: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i].trim_start().starts_with("permissions:"))
        .collect();
    let alone = |at: usize| lines[at..].starts_with(&["permissions:", "  contents: read", ""]);
    if rights.len() != 1 || !alone(rights[0]) {
        wrong.push(format!("permissions: {rights:?}"));
    }
    // Without its branches, `paths` alone lets a tag start it.
    if !lines.contains(&"    branches: [\"**\"]") || !lines.contains(&"    paths:") {
        wrong.push("a tag starts it".to_owned());
    }
    for (name, job) in jobs(text) {
        for step in steps(&job) {
            let Some((_, used)) = step.split_once("uses: ") else {
                continue;
            };
            let used = used.split_whitespace().next().unwrap_or_default();
            let (action, commit) = used.split_once('@').unwrap_or((used, ""));
            let pinned = commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit());
            let line = |wanted: &str| step.lines().any(|l| l.trim() == wanted);
            let right = match action {
                "actions/checkout" => line("persist-credentials: false"),
                "actions/upload-artifact" => line("retention-days: 1"),
                _ => ACTIONS.contains(&action),
            };
            if !pinned || !right {
                wrong.push(format!("{name}: {used}"));
            }
        }
    }
    wrong
}

/// The rehearsal of a release makes programs that trust a trial key. It can
/// neither publish them nor sign anything, even with a script that is wrong.
#[test]
fn the_rehearsal_cannot_publish() {
    let text = workflow("rehearsal.yml");
    assert_eq!(more_than_reading(&text), Vec::<String>::new());
    let script = script("rehearsal.sh");
    assert_eq!(could_publish(&script), Vec::<String>::new());
    // Its copy of the repository has nowhere to send anything, and Git works
    // in that copy (crates/vyron-update/tests/packages.rs tries it).
    let copies = said(&script).filter(|l| has(l, "clone --quiet")).count();
    assert_eq!(copies, 1);
    assert!(said(&script).any(|l| l.trim() == "git remote remove origin"));
    // A path that is renamed would no longer start it.
    let paths: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("      - \"")?.strip_suffix('"'))
        .collect();
    assert!(paths.len() > 10, "{paths:?}");
    // The criteria of a release take an old rehearsal when none of them has
    // changed: other libraries that download and check are a change.
    for wanted in ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml"] {
        assert!(paths.contains(&wanted), "{wanted}: {paths:?}");
    }
    for path in paths {
        let there = root().join(path.trim_end_matches("/**"));
        assert!(there.exists(), "{path}");
    }
}

#[test]
fn a_rehearsal_that_could_publish_is_seen() {
    let text = workflow("rehearsal.yml");
    let commit = "@3d3c42e5aac5ba805825da76410c181273ba90b1";
    for (from, to) in [
        ("contents: read", "contents: write"),
        ("contents: read\n", "contents: read\n  actions: read\n"),
        ("    timeout-minutes: 90", "    permissions: read-all"),
        ("    timeout-minutes: 90", "    environment: release"),
        ("branches: [\"**\"]", "tags: [\"**\"]"),
        ("    branches: [\"**\"]\n", ""),
        ("persist-credentials: false", "persist-credentials: true"),
        ("retention-days: 1", "retention-days: 10"),
        (commit, "@v7"),
        ("Swatinem/rust-cache@", "someone/publish@"),
        ("run: cat sources/A/notes.md", "run: gh release create"),
        ("save-if: false", "key: ${{ secrets.KEY }}"),
    ] {
        assert!(text.contains(from), "{from}");
        let changed = text.replacen(from, to, 1);
        assert!(!more_than_reading(&changed).is_empty(), "{to}");
    }
    assert!(!could_publish("  git push origin HEAD").is_empty());
    // Neither a comment nor the end of another word.
    assert!(could_publish("# git push\necho through it, rewrite").is_empty());
}

/// The key that signs the updates goes to the job of a version and to no
/// other, and no program given to people is built for a rehearsal.
#[test]
fn the_key_of_the_updates_is_only_for_a_release() {
    let text = workflow("ci.yml");
    let jobs = jobs(&text);
    let release = &jobs["release"];
    assert_eq!(release.condition, "startsWith(github.ref, 'refs/tags/v')");
    let secret = |text: &str| said(text).filter(|l| l.contains("secrets")).count();
    assert!(secret(&release.text) > 0);
    assert_eq!(secret(&text), secret(&release.text));
    for file in std::fs::read_dir(root().join(".github/workflows")).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        if name != "ci.yml" {
            let key = workflow(&name).contains("VYRON_UPDATE_KEY");
            assert!(!key, "{name}");
        }
    }
    for line in said(&text) {
        let line = line.trim();
        if line.contains("rehearsal") && !line.starts_with("- name: ") {
            let tried = line.contains("cargo clippy ") || line.contains("cargo test ");
            assert!(tried, "{line}");
        }
        if line.contains("cargo build") {
            assert!(!line.contains("features"), "{line}");
        }
    }
}

/// Without its feature, the tests of the rehearsal program are empty, and
/// pass. On a tag, that feature is refused: a step that asked for it there
/// would stop every version.
#[test]
fn the_rehearsal_program_is_tried_but_never_on_a_tag() {
    let ci = jobs(&workflow("ci.yml"));
    let all = steps(&ci["rust"]);
    let with: Vec<&String> = all.iter().filter(|s| s.contains("--features")).collect();
    assert_eq!(with.len(), 1, "{with:?}");
    assert!(with[0].contains("        if: ${{ !startsWith(github.ref, 'refs/tags/') }}\n"));
    for line in [
        "cargo clippy -p vyron-app --all-targets --features rehearsal --locked -- -D warnings\n",
        "cargo test -p vyron-app --features rehearsal --locked\n",
    ] {
        assert!(with[0].contains(line), "{line}");
    }

    // Every way VYRON is installed, each on its system.
    let jobs = jobs(&workflow("rehearsal.yml"));
    let build = &jobs["build"];
    for system in ["linux-x86_64", "windows-x86_64", "macos"] {
        let row = format!("- {{ name: {system}, os: ");
        assert!(build.text.contains(&row), "{system}");
    }
    assert!(build.text.contains("os: macos-latest,"));
    let tries = |job: &str, line: &str| {
        let steps = steps(&jobs[job]);
        let step = steps.into_iter().find(|s| s.contains(line));
        step.unwrap_or_else(|| panic!("{job}: no {line}"))
    };
    let exe = tries("build", "rehearsal.sh try exe rehearsal ");
    assert!(!exe.contains(" if: "), "on the three systems: {exe}");
    for (way, system) in [
        ("rehearsal.sh try appimage ", "linux-x86_64"),
        ("rehearsal.sh try deb ", "linux-x86_64"),
        ("/rehearsal/driver rpm ", "linux-x86_64"),
        ("rehearsal.sh try dmg ", "macos"),
    ] {
        let only = format!("        if: matrix.name == '{system}'\n");
        assert!(tries("build", way).contains(&only), "{way}");
    }
    tries("msi-rehearsal", "rehearsal/driver.exe msi ");
    // A macOS machine that does not come hides nothing of Windows.
    for name in ["msi", "msi-rehearsal"] {
        assert!(jobs[name].condition.contains("!cancelled()"), "{name}");
    }
    for (name, job) in &jobs {
        assert!(!job.text.contains("continue-on-error"), "{name}");
    }
}

/// What fails in the crates that wait on a system is told by the last step of
/// a job there, which holds nothing. Where none waits, nothing tells: a step
/// that may fail in silence would only hide something.
#[test]
fn what_waits_is_told_and_holds_nothing() {
    let jobs = jobs(&workflow("ci.yml"));
    for (system, crates) in waiting() {
        let line = format!("run: scripts/tests-of-system.sh {system} waiting\n");
        let tells = jobs.values().filter(|job| job.text.contains(&line));
        assert_eq!(tells.count(), usize::from(!crates.is_empty()), "{system}");
    }
    let before = "      - name: The tests pass on macOS\n        id: tests\n";
    assert_eq!(jobs["build"].text.matches(before).count(), 1);
    if waiting()["macos"].is_empty() {
        // The last step is then that of all the tests.
        let last = steps(&jobs["build"]).pop().unwrap();
        assert!(last.starts_with(before), "the last step: {last}");
        let line = "run: scripts/tests-of-system.sh macos\n";
        assert!(last.trim_end().ends_with(line.trim_end()), "{last}");
    } else {
        let line = "run: scripts/tests-of-system.sh macos waiting\n";
        let macos = steps(&jobs["build"]).pop().unwrap();
        assert!(macos.starts_with(TOLD), "the last step: {macos}");
        assert!(macos.ends_with(line), "{macos}");
        assert!(macos.contains("        continue-on-error: true\n"));
        assert!(macos.contains("        timeout-minutes: 20\n"), "{macos}");
        // Even when a test of the step before failed, but not when none ran,
        // and not for a version, which would wait for it.
        let ran = "!cancelled() && matrix.name == 'macos' && steps.tests.outcome != 'skipped'";
        let no_tag = "!startsWith(github.ref, 'refs/tags/')";
        let only = format!("        if: ${{{{ {ran} && {no_tag} }}}}\n");
        assert!(macos.contains(&only), "{macos}");
    }
    for (name, job) in &jobs {
        assert!(!silent(job), "{name}");
    }
}

#[test]
fn a_check_nobody_waits_for_is_seen() {
    let jobs = jobs(
        "jobs:\n  a:\n    name: A\n  b:\n    steps:\n      - run: x\n        \
         continue-on-error: true\n  merge:\n    needs: [a, b]\n  release:\n    needs: a\n    \
         if: ${{ always() }}\n",
    );
    assert_eq!(jobs["a"].name, "A");
    assert_eq!(checks(&jobs, &[]), BTreeSet::from(["a", "b"]));
    // `b` may fail in silence, and `release` runs whatever happened.
    assert_eq!(waits_for(&jobs, "merge"), BTreeSet::from(["a"]));
    assert!(waits_for(&jobs, "release").is_empty());

    // Only the step that tells, and only when it does nothing else.
    let silent = |text: &str| {
        let text = format!("jobs:\n  a:\n    steps:\n{text}");
        silent(&crate::jobs(&text)["a"])
    };
    let quiet = "        continue-on-error: true\n";
    let run = "        run: scripts/tests-of-system.sh macos";
    let told = format!("{TOLD}{quiet}{run} waiting\n");
    assert!(!silent(&told));
    assert!(silent(&format!("{TOLD}{quiet}{run}\n")));
    assert!(silent(&format!(
        "{TOLD}{quiet}{run} waiting && cargo test\n"
    )));
    assert!(silent(&format!(
        "{told}      - name: Tests\n{quiet}{run}\n"
    )));
    assert!(silent(&format!("{told}      - run: cargo test\n{quiet}")));
}

/// The crates that wait, for each system, as the script reads them.
#[test]
fn the_crates_that_wait_exist() {
    /// Their tests run on Windows and macOS: they never wait again.
    const THERE: [&str; 42] = [
        "vyron-acp",
        "vyron-agent",
        "vyron-ai",
        "vyron-app",
        "vyron-artifacts",
        "vyron-container",
        "vyron-core",
        "vyron-dap",
        "vyron-database-studio",
        "vyron-db",
        "vyron-deps",
        "vyron-editor",
        "vyron-editor-view",
        "vyron-event-bus",
        "vyron-extension-sdk",
        "vyron-extensions",
        "vyron-filesystem",
        "vyron-forge",
        "vyron-game-studio",
        "vyron-git",
        "vyron-highlight",
        "vyron-journal",
        "vyron-lsp",
        "vyron-markdown",
        "vyron-model-studio",
        "vyron-net",
        "vyron-nvim",
        "vyron-nvim-view",
        "vyron-panel",
        "vyron-panels",
        "vyron-platform-core",
        "vyron-sandbox",
        "vyron-security",
        "vyron-security-toolkit",
        "vyron-settings",
        "vyron-ssh",
        "vyron-terminal",
        "vyron-tools",
        "vyron-ui",
        "vyron-understand",
        "vyron-update",
        "vyron-workflow",
    ];
    let text = std::fs::read_to_string(root().join(LIST)).unwrap();
    let waiting = waiting();
    let systems: Vec<&str> = waiting.keys().map(String::as_str).collect();
    assert_eq!(systems, ["macos", "windows"]);
    for (system, crates) in &waiting {
        let quoted: Vec<String> = crates.iter().map(|c| format!("\"{c}\"")).collect();
        let line = format!("{system} = [{}]", quoted.join(", "));
        assert!(text.lines().any(|l| l == line), "{system}: on one line");
        assert!(crates.is_sorted(), "{system}: in order");
        for name in crates {
            // `cargo` says nothing of a name it does not know.
            let here = root().join("crates").join(name).join("Cargo.toml");
            assert!(here.is_file(), "{system}: {name} is no crate");
            assert!(
                !THERE.contains(&name.as_str()),
                "{system}: {name} passed there"
            );
        }
    }
}

const LIST: &str = "crates/vyron-core/tests/set_aside.toml";

/// The crates that wait, for each system.
fn waiting() -> BTreeMap<String, Vec<String>> {
    let text = std::fs::read_to_string(root().join(LIST)).unwrap();
    let list: toml::Table = text.parse().unwrap();
    list["waiting"].clone().try_into().unwrap()
}

fn script(name: &str) -> String {
    std::fs::read_to_string(root().join("scripts").join(name)).unwrap()
}

/// What is between quotes in a line.
fn quoted(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

/// A job that is renamed would say "stopped before" for ever, and so would one
/// the systems job does not wait for.
#[test]
fn the_names_in_the_script_are_jobs() {
    let text = workflow("ci.yml");
    let jobs = jobs(&text);
    let mut names = BTreeMap::new();
    for (id, job) in &jobs {
        let Some(start) = job.name.strip_suffix("${{ matrix.name }}") else {
            names.insert(job.name.clone(), id);
            continue;
        };
        let rows = job.text.lines().filter_map(|l| l.split_once("- { name: "));
        let rows = rows.map(|(_, row)| row.split(',').next().unwrap());
        names.extend(rows.map(|row| (format!("{start}{row}"), id)));
    }
    let script = script("system-state.py");
    let table = script.split("\nJOBS = {\n").nth(1).unwrap();
    let mut said = Vec::new();
    for line in table.lines().take_while(|l| *l != "}") {
        for name in line.split_once("[").map_or(vec![], |(_, l)| quoted(l)) {
            let id = names
                .get(name)
                .unwrap_or_else(|| panic!("{name}: {names:?}"));
            assert!(jobs["systems"].needs.contains(id), "{name}: not waited for");
            said.push(name);
        }
    }
    // The installer too: a system where VYRON does not install is not checked.
    let all = [
        "Build macos",
        "Tests on Windows",
        "The interface on Windows",
        "Git on Windows",
        "Build windows-x86_64",
        "Installer for Windows",
        "The .msi installs on Windows",
    ];
    assert_eq!(said, all);
    // It speaks when a job failed too, and after what is said first.
    assert!(jobs["systems"].needs.iter().any(|n| n == "unchecked"));
    assert_eq!(
        jobs["systems"].condition,
        "${{ !cancelled() && github.event_name != 'pull_request' && github.event_name != 'schedule' }}"
    );
}

/// GitHub refuses a longer description, and shows it to everyone.
#[test]
fn the_words_fit_in_a_status() {
    let script = script("system-state.py");
    let words: Vec<&str> = script
        .lines()
        .flat_map(quoted)
        .filter(|w| w.contains(" · "))
        .collect();
    assert_eq!(words.len(), 8);
    for words in words {
        assert_eq!(words.split(" · ").count(), 3, "three languages: {words}");
        assert!(words.replace("{n}", "99").len() <= 140, "{words}");
    }
}

/// The scripts of the CI, run for real. They run on Linux there, but for
/// `tests-of-system.sh`, whose way to answer is the same everywhere.
#[cfg(target_os = "linux")]
mod scripts {
    use super::{APART, LIST, root};
    use serde_json::{Value, json};
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};
    use std::sync::Mutex;

    /// A run GitHub gave no macOS machine to, as it told it.
    const NO_MACHINE: &str = include_str!("ci/no-macos-machine.json");

    /// A program is not written while another test starts one: the new process
    /// would hold its file for a moment, and Linux refuses to run it then.
    static STARTING: Mutex<()> = Mutex::new(());

    fn output(command: &mut Command, input: &str) -> Output {
        let starting = STARTING.lock().unwrap();
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(starting);
        // A script that wants no input may have ended already.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    /// What is said of each system: `macOS no-machine pending`.
    fn said(run: &Value, list: &Path, merged: bool) -> Vec<String> {
        let mut command = Command::new("python3");
        command
            .arg(root().join("scripts/system-state.py"))
            .arg(list);
        if merged {
            command.arg("--merged");
        }
        let out = output(&mut command, &run.to_string());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "python3 3.11 or newer: {error}");
        let text = String::from_utf8(out.stdout).unwrap();
        text.lines()
            .map(|l| l.split('\t').take(3).collect::<Vec<_>>().join(" "))
            .collect()
    }

    /// The same run, with the answer of one job changed, or the job added.
    fn with(run: &Value, name: &str, conclusion: &str, machine: &str) -> Value {
        let mut run = run.clone();
        let jobs = run[0]["jobs"].as_array_mut().unwrap();
        jobs.retain(|j| j["name"] != name);
        jobs.push(json!({ "name": name, "conclusion": conclusion, "runner_name": machine }));
        run
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-ci-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_machine_is_said() {
        let dir = folder("states");
        let none = dir.join("none.toml");
        std::fs::write(&none, "[waiting]\nwindows = []\nmacos = []\n").unwrap();
        let some = dir.join("some.toml");
        std::fs::write(
            &some,
            "[waiting]\nwindows = [\"a\"]\nmacos = [\"a\", \"b\"]\n",
        )
        .unwrap();

        const INTERFACE: &str = "The interface on Windows";
        const GIT: &str = "Git on Windows";
        const MSI: &str = "Installer for Windows";
        const MSI_TEST: &str = "The .msi installs on Windows";
        let old: Value = serde_json::from_str(NO_MACHINE).unwrap();
        // It made no .msi: it would now.
        let old = with(&with(&old, MSI, "success", "l"), MSI_TEST, "success", "w");
        let alone = with(&old, "Tests on Windows", "success", "w");
        let two = with(&alone, INTERFACE, "success", "w");
        let run = with(&two, GIT, "success", "w");
        let missing = "macOS no-machine pending";
        assert_eq!(
            said(&run, &none, false),
            [missing, "Windows checked success"]
        );
        assert_eq!(
            said(&run, &some, false),
            [missing, "Windows partly success"]
        );
        // Nor is it said of the merge.
        assert_eq!(said(&run, &none, true)[0], missing);

        let macos = |conclusion: &str, machine: &str| {
            said(
                &with(&run, "Build macos", conclusion, machine),
                &none,
                false,
            )[0]
            .clone()
        };
        assert_eq!(macos("success", "m"), "macOS checked success");
        assert_eq!(macos("failure", "m"), "macOS failed failure");
        assert_eq!(macos("timed_out", "m"), "macOS failed failure");
        // Stopped on its machine: by its time limit, or by someone.
        assert_eq!(macos("cancelled", "m"), "macOS not-reached pending");
        assert_eq!(macos("skipped", ""), "macOS not-reached pending");

        // All its jobs speak for Windows, the worst is said.
        let red = with(&run, "Build windows-x86_64", "failure", "w");
        assert_eq!(said(&red, &none, false)[1], "Windows failed failure");
        for name in ["Tests on Windows", INTERFACE, GIT] {
            let red = with(&run, name, "failure", "w");
            assert_eq!(said(&red, &none, false)[1], "Windows failed failure");
            let red = with(&run, name, "cancelled", "");
            assert_eq!(said(&red, &none, false)[1], "Windows no-machine pending");
        }
        // No machine for the first of them does not hide what another found.
        for name in [INTERFACE, GIT] {
            let red = with(&run, "Tests on Windows", "cancelled", "");
            let red = with(&red, name, "failure", "w");
            assert_eq!(said(&red, &none, false)[1], "Windows failed failure");
        }
        // An installer that does not install, or that could not be made.
        let red = with(&run, MSI_TEST, "failure", "w");
        assert_eq!(said(&red, &none, false)[1], "Windows failed failure");
        assert_eq!(said(&red, &some, true)[1], "Windows failed failure");
        let red = with(&with(&run, MSI, "failure", "l"), MSI_TEST, "skipped", "");
        assert_eq!(said(&red, &none, false)[1], "Windows failed failure");
        let red = with(&run, MSI_TEST, "cancelled", "");
        assert_eq!(said(&red, &none, false)[1], "Windows no-machine pending");
        // No machine built the program: its installer fails for want of it,
        // which is no defect. A red test still is one.
        let red = with(&red, "Build windows-x86_64", "cancelled", "");
        let red = with(&with(&red, MSI, "failure", "l"), MSI_TEST, "skipped", "");
        assert_eq!(said(&red, &none, false)[1], "Windows no-machine pending");
        let red = with(&red, "Tests on Windows", "failure", "w");
        assert_eq!(said(&red, &none, false)[1], "Windows failed failure");
        // Without one of the three jobs of its tests, it was not checked.
        let other = with(&old, INTERFACE, "success", "w");
        let others = with(&other, GIT, "success", "w");
        let third = with(&alone, GIT, "success", "w");
        for run in [&old, &alone, &two, &other, &others, &third] {
            assert_eq!(said(run, &none, false)[1], "Windows not-reached pending");
        }

        // "Software" failed: GitHub names the jobs of `build` only by their
        // pattern. The answer comes in two pages.
        let stopped = json!([
            { "jobs": [{ "name": "Software", "conclusion": "failure", "runner_name": "l" }] },
            { "jobs": [
                { "name": "Tests on Windows", "conclusion": "success", "runner_name": "w" },
                { "name": "Build ${{ matrix.name }}", "conclusion": "skipped", "runner_name": "" },
                { "name": "Where it was checked", "conclusion": null, "runner_name": "l" },
            ] },
        ]);
        let reached = ["macOS not-reached pending", "Windows not-reached pending"];
        assert_eq!(said(&stopped, &none, false), reached);
        // The list of the repository can be read.
        assert_eq!(said(&stopped, &root().join(LIST), false), reached);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A script of the CI, with a program of `dir` in place of the real one.
    fn script(name: &str, args: &[&str], dir: &Path) -> Output {
        let path = std::env::var("PATH").unwrap();
        let mut command = Command::new(root().join("scripts").join(name));
        command
            .args(args)
            .env("PATH", format!("{}:{path}", dir.display()))
            .env("FAKE", dir)
            .env("GITHUB_REPOSITORY", "nora/shop")
            .env("GITHUB_RUN_ID", "7")
            // Not that of the CI, when it runs this test.
            .env("GITHUB_STEP_SUMMARY", dir.join("summary"))
            .env("GITHUB_ENV", dir.join("env"))
            .env_remove("GITHUB_SERVER_URL");
        output(&mut command, "")
    }

    fn program(dir: &Path, name: &str, text: &str) {
        let _starting = STARTING.lock().unwrap();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// What was written in a file of `dir`, which is then emptied.
    fn take(dir: &Path, name: &str) -> String {
        let text = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let _ = std::fs::remove_file(dir.join(name));
        text
    }

    /// The gate of master is this script: a test that fails, or a crate that
    /// waits and does not build, must come out of it as a failure.
    #[test]
    fn a_red_test_is_red_in_the_script() {
        /// What lets rust-cache save after a failure.
        const KEPT: &str = "CACHE_ON_FAILURE=true\n";
        let dir = folder("tests");
        let ran = |cargo: &str, asked: &str| {
            program(
                &dir,
                "cargo",
                &format!(
                    "#!/bin/sh\necho \"$*\" >> \"$FAKE/log\"\n\
                     echo \"${{HOME-}}${{SHELL-}}\" > \"$FAKE/home\"\ncase $1 in {cargo} esac\n"
                ),
            );
            let asked: Vec<&str> = asked.split(' ').collect();
            let out = script("tests-of-system.sh", &asked, &dir);
            (out.status.code().unwrap(), take(&dir, "log"))
        };
        let ok = "test) echo 'test result: ok. 5 passed; 0 failed';; ";
        let (code, log) = ran(ok, "windows");
        assert_eq!(code, 0);
        let calls: Vec<&str> = log.lines().collect();
        assert_eq!(calls.len(), 3, "{log}");
        assert_eq!(calls[0], "build --workspace --locked");
        let tests = calls[1].strip_suffix(" --no-run").unwrap();
        // Nothing but these is left out, and the other jobs run them.
        let waiting = super::waiting();
        let left = |crates: &[String]| {
            let left: Vec<String> = crates.iter().map(|c| format!(" --exclude {c}")).collect();
            format!("test --workspace --locked{}", left.concat())
        };
        let mut out = waiting["windows"].clone();
        out.extend(APART.map(|(_, name)| name.to_owned()));
        assert_eq!(tests, left(&out));
        assert_eq!(calls[2], format!("{tests} --no-fail-fast"));
        assert_eq!(take(&dir, "env"), KEPT);
        let count = waiting["windows"].len();
        let told = format!(
            "windows: 5 tests passed, {count} crates to come, \
             vyron-ui in its own job, vyron-git in its own job\n"
        );
        assert_eq!(take(&dir, "summary"), told);
        // The tests see no more than a VYRON opened from the menu.
        assert_eq!(take(&dir, "home"), "\n");
        for (word, name) in APART {
            let (code, log) = ran(ok, &format!("windows {word}"));
            let alone = format!("test -p {name} --locked");
            let both = format!("{alone} --no-run\n{alone} --no-fail-fast\n");
            assert_eq!((code, log), (0, both));
            let told = format!("windows: 5 tests passed, {name} alone\n");
            assert_eq!(take(&dir, "summary"), told);
            assert_eq!(take(&dir, "home"), "\n");
        }

        // The packages of macOS were just built from what waits. It has one
        // machine: only what waits is left out.
        let (code, log) = ran(ok, "macos");
        assert_eq!((code, log.lines().count()), (0, 2), "{log}");
        let tests = left(&waiting["macos"]);
        assert!(log.starts_with(&format!("{tests} --no-run\n")), "{log}");
        for (word, _) in APART {
            assert_eq!(ran(ok, &format!("macos {word}")), (2, String::new()));
        }

        // What a red test built is kept for the next push.
        let red = "test) case $* in *--no-run) exit 0;; esac; \
                   echo 'test result: FAILED. 5 passed; 1 failed'; exit 101;; ";
        for system in ["windows", "windows interface", "windows git", "macos"] {
            take(&dir, "env");
            let (code, log) = ran(red, system);
            assert_eq!(code, 101);
            assert!(log.ends_with(" --no-fail-fast\n"), "{log}");
            assert_eq!(take(&dir, "env"), KEPT);
        }
        // What does not build is red too, and a half of it is not kept.
        let (code, log) = ran(&format!("build) exit 101;; {ok}"), "windows");
        assert_eq!((code, log.lines().count()), (101, 1), "{log}");
        for (asked, calls) in [("windows", 2), ("windows interface", 1), ("windows git", 1)] {
            let (code, log) = ran("test) exit 101;; ", asked);
            assert_eq!((code, log.lines().count()), (101, calls), "{log}");
            assert_eq!(take(&dir, "env"), "");
        }
        for asked in ["windows", "windows interface", "windows git"] {
            assert_eq!(ran("test) ;;", asked).0, 1, "no test ran");
        }
        assert_eq!(ran(ok, "linux"), (2, String::new()));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What fails in the crates that wait is told by name, crate after crate,
    /// and never as a failure: a job that is always red is soon not read.
    #[test]
    fn what_waits_is_told_by_the_script() {
        let dir = folder("waiting");
        // Beside a list of its own: the real one gets shorter.
        let list = dir.join(LIST);
        std::fs::create_dir_all(list.parent().unwrap()).unwrap();
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        let text = super::script("tests-of-system.sh");
        program(&dir.join("scripts"), "tests-of-system.sh", &text);
        let set = |crates: &str| {
            let list_text = format!("[waiting]\nwindows = [{crates}]\nmacos = []\n");
            std::fs::write(&list, list_text).unwrap();
        };
        // The first of the list needs the most: it comes last.
        program(
            &dir,
            "cargo",
            r#"#!/bin/sh
echo "$*" >> "$FAKE/log"
case "$*" in
  tree*big) seq 9 ;;
  tree*) seq 3 ;;
  *dies)
    echo 'test keys::kept ... ok'
    echo 'test paths::cut ... FAILED'
    echo 'test result: FAILED. 7 passed; 1 failed; 0 ignored'
    echo 'error: test failed, to rerun pass `-p dies --lib`'
    echo "  process didn't exit successfully: \`deps/a.exe\` (exit code: 0xc0000005)" >&2
    echo 'error: 2 targets failed:'
    exit 101 ;;
  *not-built)
    echo 'error: could not compile `not-built` (lib test)' >&2
    exit 101 ;;
  *)
    echo 'test result: ok. 5 passed; 0 failed; 0 ignored'
    echo 'test result: ok. 2 passed; 0 failed; 1 ignored' ;;
esac
"#,
        );
        let ran = |word: &str| {
            let there = dir.join("scripts/tests-of-system.sh");
            let out = script(there.to_str().unwrap(), &["windows", word], &dir);
            let summary = take(&dir, "summary");
            // Everything is in the log too, among what the tests say.
            let log = String::from_utf8(out.stdout).unwrap();
            assert!(summary.lines().all(|l| log.contains(l)), "{log}");
            (out.status.code().unwrap(), summary, take(&dir, "log"))
        };

        set(r#""big", "dies", "not-built", "small""#);
        let (code, summary, log) = ran("waiting");
        assert_eq!(code, 0, "{summary}");
        let tests = log.lines().filter(|l| !l.starts_with("tree "));
        let wanted = ["dies", "not-built", "small", "big"]
            .map(|name| format!("test --locked --no-fail-fast -p {name}"));
        assert_eq!(tests.collect::<Vec<_>>(), wanted);
        // The time each one took ends its line.
        let lines = summary.lines().skip(2).map(|line| {
            let line = line.strip_suffix(" s").unwrap_or(line);
            line.trim_end_matches(|c: char| c.is_ascii_digit())
        });
        let told = [
            "- dies: 7 passed, 1 failed, ",
            "  - `paths::cut`",
            "  - process didn't exit successfully: deps/a.exe (exit code: 0xc0000005)",
            "- not-built: 0 passed, 0 failed, ",
            "  - error: could not compile not-built (lib test)",
            "- small: 7 passed, 0 failed, ",
            "- big: 7 passed, 0 failed, ",
            "- 2 of 4 crates pass",
        ];
        assert_eq!(lines.collect::<Vec<_>>(), told);

        // Nothing waits: said, and nothing is built.
        set("");
        let nothing = "windows: no crate waits\n".to_owned();
        assert_eq!(ran("waiting"), (0, nothing, String::new()));
        // Another word is no way to pass without a test.
        assert_eq!(ran("wait"), (2, String::new(), String::new()));
        // Nor is the job of a crate apart, if it had to wait again.
        for (word, name) in APART {
            set(&format!("\"{name}\""));
            assert_eq!(ran(word), (1, String::new(), String::new()));
        }

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A run that did not check a system undoes neither what another run of
    /// the same commit checked there, nor the defect it found.
    #[test]
    fn what_is_known_of_a_commit_is_kept() {
        let dir = folder("said");
        program(
            &dir,
            "gh",
            "#!/bin/sh\ncase $2 in\n  */jobs*) cat \"$FAKE/jobs\" ;;\n  \
             */commits/*) cat \"$FAKE/known\" ;;\n  \
             */statuses/*) echo \"$2 $4 $6 $8 ${10}\" >> \"$FAKE/posted\" ;;\nesac\n",
        );
        let ran = |known: Option<&str>, args: &[&str]| {
            let file = dir.join("known");
            match known {
                Some(known) => std::fs::write(file, known).unwrap(),
                None => drop(std::fs::remove_file(file)),
            }
            let out = script("say-systems.sh", args, &dir);
            let posted = take(&dir, "posted");
            let posted: Vec<String> = posted.lines().map(str::to_owned).collect();
            (out.status.success(), posted)
        };
        let of = "target_url=https://github.com/nora/shop/actions/runs/7";
        let line = |commit: &str, state: &str, system: &str, words: &str| {
            let start = format!("repos/nora/shop/statuses/{commit} state={state}");
            format!("{start} context=VYRON / {system} description={words} {of}")
        };

        let words = "pas encore vérifié · not checked yet · aún sin comprobar";
        let both = ["macOS", "Windows"].map(|s| line("abc", "pending", s, words));
        assert_eq!(ran(Some(""), &["not-yet", "abc"]), (true, both.to_vec()));
        assert_eq!(ran(Some("pending"), &["not-yet", "abc"]).1.len(), 2);
        for known in ["success", "failure"] {
            assert_eq!(ran(Some(known), &["not-yet", "abc"]), (true, vec![]));
        }
        // GitHub does not answer: red, and nothing is said.
        assert_eq!(ran(None, &["not-yet", "abc"]), (false, vec![]));
        assert_eq!(ran(Some(""), &["run", "abc"]), (false, vec![]));

        let run = serde_json::from_str(NO_MACHINE).unwrap();
        let run = with(&run, "Tests on Windows", "failure", "w");
        std::fs::write(dir.join("jobs"), run.to_string()).unwrap();
        let machine = "pas vérifié : aucune machine · not checked: no machine came · \
                       sin comprobar: ninguna máquina";
        let failed = "échec, voir l'essai · failed, see the run · fallo, mira la ejecución";
        let missing = line("abc", "pending", "macOS", machine);
        let red = line("abc", "failure", "Windows", failed);
        let merge = [
            line("def", "pending", "macOS", machine),
            line("def", "failure", "Windows", failed),
        ];
        take(&dir, "summary");
        let (ok, posted) = ran(Some(""), &["run", "abc", "def"]);
        assert!(ok);
        assert_eq!(posted[..2], [missing, red.clone()]);
        assert_eq!(posted[2..], merge);
        assert!(take(&dir, "summary").contains("No macOS machine came."));
        // A failure replaces everything, a missing machine nothing.
        assert_eq!(
            ran(Some("success"), &["run", "abc", "abc"]),
            (true, vec![red])
        );
        // Another run checked macOS: this one does not say the contrary.
        assert!(!take(&dir, "summary").contains("No macOS machine came."));

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
