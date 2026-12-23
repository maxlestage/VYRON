//! What the CI lets through. Every day it checks the dependencies by itself,
//! and does nothing else: a job that builds, merges or publishes on that day
//! would do it without anyone having pushed. Nothing reaches master before
//! its tests passed on Linux and Windows, no version is made before every
//! check passed on every system, and a commit no macOS machine tried says so.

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

/// Those only a version waits for: they need a macOS machine, which often
/// does not come, or the packages.
const FOR_A_VERSION: [&str; 3] = ["build", "msi", "msi-test"];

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

/// What a job waits for, when nothing lets it run without: neither a status
/// function in its condition, nor a job it needs that may fail in silence.
fn waits_for<'a>(jobs: &'a BTreeMap<String, Job>, name: &str) -> BTreeSet<&'a str> {
    let job = &jobs[name];
    if ANYWAY.iter().any(|a| job.condition.contains(a)) {
        return BTreeSet::new();
    }
    let needs = job.needs.iter().map(String::as_str);
    needs
        .filter(|needed| !jobs[*needed].text.contains("continue-on-error"))
        .collect()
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

    let windows = &jobs["windows"];
    assert_eq!(windows.condition, "github.event_name != 'schedule'");
    assert!(windows.text.contains("    runs-on: windows-latest\n"));
    // The whole line: no `|| true` after it.
    let run = "        run: scripts/tests-of-system.sh windows\n";
    assert!(windows.text.contains(run), "{}", windows.text);
    let mut steps = windows.text.lines().filter(|l| l.starts_with("      "));
    assert!(!steps.any(|l| l.trim_start().trim_start_matches("- ").starts_with("if:")));
    // What a stopped run built so far is not kept: nothing would replace it.
    // The script asks for it, once everything is built.
    for (name, job) in &jobs {
        assert!(!job.text.contains("cache-on-failure"), "{name}");
        assert!(!job.text.contains("CACHE_ON_FAILURE"), "{name}");
    }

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
    for name in ["deny", "windows", "build"] {
        assert!(before.contains(name), "{name}: {before:?}");
    }
    let run = "        run: scripts/tests-of-system.sh macos\n";
    assert!(jobs["build"].text.contains(run));
    // Both workspaces: that of VYRON, and that of its extensions.
    let deny = &jobs["deny"].text;
    assert!(deny.contains("run: cargo deny --all-features check\n"));
    assert!(deny.contains("--manifest-path extensions/Cargo.toml --all-features check\n"));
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
}

/// The crates that wait, for each system, as the script reads them.
#[test]
fn the_crates_that_wait_exist() {
    /// Their tests run on Windows and macOS: they never wait again.
    const THERE: [&str; 10] = [
        "vyron-acp",
        "vyron-agent",
        "vyron-core",
        "vyron-dap",
        "vyron-deps",
        "vyron-filesystem",
        "vyron-forge",
        "vyron-lsp",
        "vyron-nvim",
        "vyron-update",
    ];
    let text = std::fs::read_to_string(root().join(LIST)).unwrap();
    let list: toml::Table = text.parse().unwrap();
    let waiting = list["waiting"].as_table().unwrap();
    let systems: Vec<&str> = waiting.keys().map(String::as_str).collect();
    assert_eq!(systems, ["macos", "windows"]);
    for (system, crates) in waiting {
        let crates: Vec<&str> = crates
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap())
            .collect();
        let quoted: Vec<String> = crates.iter().map(|c| format!("\"{c}\"")).collect();
        let line = format!("{system} = [{}]", quoted.join(", "));
        assert!(text.lines().any(|l| l == line), "{system}: on one line");
        assert!(crates.is_sorted(), "{system}: in order");
        for name in crates {
            // `cargo` says nothing of a name it does not know.
            let here = root().join("crates").join(name).join("Cargo.toml");
            assert!(here.is_file(), "{system}: {name} is no crate");
            assert!(!THERE.contains(&name), "{system}: {name} passed there");
        }
    }
}

const LIST: &str = "crates/vyron-core/tests/set_aside.toml";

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
        "Build windows-x86_64",
        "Installer for Windows",
        "The .msi installs on Windows",
    ];
    assert_eq!(said, all);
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
    use super::{LIST, root};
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

        const MSI: &str = "Installer for Windows";
        const MSI_TEST: &str = "The .msi installs on Windows";
        let old: Value = serde_json::from_str(NO_MACHINE).unwrap();
        // It made no .msi: it would now.
        let old = with(&with(&old, MSI, "success", "l"), MSI_TEST, "success", "w");
        let run = with(&old, "Tests on Windows", "success", "w");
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
        let red = with(&run, "Tests on Windows", "failure", "w");
        assert_eq!(said(&red, &none, false)[1], "Windows failed failure");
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
        // Without the job of its tests, nothing was checked there.
        assert_eq!(said(&old, &none, false)[1], "Windows not-reached pending");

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
        let ran = |cargo: &str, system: &str| {
            program(
                &dir,
                "cargo",
                &format!("#!/bin/sh\necho \"$*\" >> \"$FAKE/log\"\ncase $1 in {cargo} esac\n"),
            );
            let out = script("tests-of-system.sh", &[system], &dir);
            (out.status.code().unwrap(), take(&dir, "log"))
        };
        let ok = "test) echo 'test result: ok. 5 passed; 0 failed';; ";
        let (code, log) = ran(ok, "windows");
        assert_eq!(code, 0);
        let calls: Vec<&str> = log.lines().collect();
        assert_eq!(calls.len(), 3, "{log}");
        assert_eq!(calls[0], "build --workspace --locked");
        let tests = calls[1].strip_suffix(" --no-run").unwrap();
        assert!(tests.starts_with("test --workspace --locked "));
        assert!(tests.contains(" --exclude vyron-ui"));
        assert!(!tests.contains(" --exclude vyron-core"));
        assert_eq!(calls[2], format!("{tests} --no-fail-fast"));
        assert_eq!(take(&dir, "env"), KEPT);
        assert!(take(&dir, "summary").starts_with("windows: 5 tests passed, "));

        // The packages of macOS were just built from what waits.
        let (code, log) = ran(ok, "macos");
        assert_eq!((code, log.lines().count()), (0, 2), "{log}");

        // What a red test built is kept for the next push.
        let red = "test) case $* in *--no-run) exit 0;; esac; \
                   echo 'test result: FAILED. 5 passed; 1 failed'; exit 101;; ";
        for system in ["windows", "macos"] {
            take(&dir, "env");
            let (code, log) = ran(red, system);
            assert_eq!(code, 101);
            assert!(log.ends_with(" --no-fail-fast\n"), "{log}");
            assert_eq!(take(&dir, "env"), KEPT);
        }
        // What does not build is red too, and a half of it is not kept.
        let (code, log) = ran(&format!("build) exit 101;; {ok}"), "windows");
        assert_eq!((code, log.lines().count()), (101, 1), "{log}");
        let (code, log) = ran("test) exit 101;; ", "windows");
        assert_eq!((code, log.lines().count()), (101, 2), "{log}");
        assert_eq!(take(&dir, "env"), "");
        assert_eq!(ran("test) ;;", "windows").0, 1, "no test ran");
        assert_eq!(ran(ok, "linux"), (2, String::new()));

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
